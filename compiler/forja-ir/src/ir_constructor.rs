//! # Constructor IR desde AST
//!
//! Convierte el AST de Forja a IR SSA intermedio. Implementa un **subconjunto
//! verificable** del lenguaje: código de nivel superior y funciones de usuario
//! (variables locales/globales, aritmética/comparación/lógica, `si`/`sino`,
//! `mientras`, `para`, `escribir`, arreglos y mapas). Cuando encuentra un
//! constructo no soportado marca `soportado = false` para que la emisión IR
//! haga *fallback* a la ruta AST.
//!
//! La emisión sigue naciendo del AST por defecto; este constructor alimenta la
//! ruta IR experimental ([`crate::compilar_desde_ir`]).

use crate::ir::*;
use forja_syntax::ast::*;
use std::collections::{HashMap, HashSet};

/// `tipo` (campo `tipo` del objeto) de los constructores built-in de
/// `Resultado`/`Opcion`. Misma tabla que `bytecode.rs`.
fn tipo_de_constructor_builtin(nombre: &str) -> Option<&'static str> {
    match nombre {
        "Some" | "Alguno" | "Algo" => Some("some"),
        "None" | "Ninguno" => Some("none"),
        "Ok" => Some("ok"),
        "Error" | "Err" => Some("error"),
        _ => None,
    }
}

fn describir_declaracion(d: &Declaracion) -> &'static str {
    match d {
        Declaracion::Variable { .. } => "variable",
        Declaracion::Asignacion { .. } => "asignación",
        Declaracion::AsignacionMiembro { .. } => "acceso a miembro como sentencia",
        Declaracion::AsignacionIndex { .. } => "asignación por índice",
        Declaracion::Funcion { .. } => "función",
        Declaracion::Clase { .. } => "clase",
        Declaracion::Si { .. } => "si",
        Declaracion::Mientras { .. } => "mientras",
        Declaracion::Para { .. } => "para",
        Declaracion::Repetir { .. } => "repetir",
        Declaracion::Cuando { .. } => "cuando",
        Declaracion::LlamadaFuncion { .. } => "llamada a función",
        Declaracion::AccesoMiembro { .. } => "acceso a miembro como sentencia",
        Declaracion::Retornar { .. } => "retornar",
        Declaracion::Romper => "romper",
        Declaracion::Continuar => "continuar",
        Declaracion::Importar(_) => "importar",
        Declaracion::ImportarExterna(_) => "importar externa",
        Declaracion::Enum { .. } => "enum",
        Declaracion::AsignacionMultiple { .. } => "asignación múltiple",
        Declaracion::Rasgo { .. } => "rasgo",
        Declaracion::Implementacion { .. } => "implementación",
        Declaracion::Expresion(_) => "expresión como sentencia",
    }
}

/// Tipo numérico aproximado de una expresión, para coercer a `Exacto` cuando el
/// destino lo exige. `TipoEstatico` no distingue numéricos, así que se infiere del AST
/// (los literales exactos ya vienen resueltos por el parser).
#[derive(Clone, Copy, PartialEq)]
enum TipoNumerico {
    Entero,
    Decimal,
    Exacto,
}

pub struct ConstructorDesdeAst {
    pub simbolos: TablaSimbolosIr,
    mapa_variables: HashMap<String, IdxMemoria>,
    mapa_globales: HashMap<String, IdxMemoria>,
    next_mem: IdxMemoria,
    next_local: IdxMemoria,
    in_funcion: bool,
    /// etapa 3: tipo estático mínimo para elegir `ArrayGet` vs `MapGet`.
    tipos_valor: HashMap<IdValor, TipoEstatico>,
    tipos_var: HashMap<String, TipoEstatico>,
    /// Tipo numérico de cada variable (`Exacto`/`Decimal`/`Entero`), para
    /// convertir en la asignación igual que en la declaración.
    num_var: HashMap<String, TipoNumerico>,
    /// `false` si se encontró un constructo que el constructor IR no soporta.
    pub soportado: bool,
    /// primer constructo no soportado encontrado, con la forma del AST
    /// que lo disparó. Alimenta el diagnóstico del fallback a AST.
    pub motivo_no_soportado: Option<String>,
    /// clases que declaran constructor (`nuevo`).
    clases_con_constructor: HashSet<String>,
    /// variante → (enum, tag, tiene_datos).
    variantes_enum: HashMap<String, (String, usize, bool)>,
    /// contador para nombrar las funciones anónimas (`__closure_N`).
    closure_counter: usize,
    /// nombres de funciones declaradas, para tratarlas como valor
    /// (`&funcion`, callbacks por nombre).
    funciones_definidas: HashSet<String>,
    /// Globales que ya se asignaron al menos una vez. Los globales se
    /// pre-reservan (en nulo) para que las funciones los vean, así que sin esto
    /// una llamada `nombre(...)` donde `nombre` es un global *y* una función se
    /// resolvía como llamada indirecta al global vacío.
    globales_asignados: HashSet<String>,
    /// contador para nombrar las funciones de hilo (`__hilo_N`).
    hilo_counter: usize,
    /// pila de ciclos activos `(salida, continuación)` para traducir
    /// `romper` y `continuar` a saltos.
    ciclos: Vec<(IdBloque, IdBloque)>,
    /// Contador de temporales internos (`__ac_N`) de asignación compuesta.
    siguiente_temporal: usize,
}

/// Base de índices de memoria local (los globales empiezan en 0).
pub const LOCAL_BASE: IdxMemoria = IdxMemoria(1_000_000);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TipoEstatico {
    Arreglo,
    Mapa,
    Otro,
}

impl ConstructorDesdeAst {
    /// Tipo numérico aproximado de una expresión. Se usa para decidir la
    /// conversión a `Exacto` en declaraciones y asignaciones.
    fn tipo_numerico_de(&self, e: &Expresion) -> Option<TipoNumerico> {
        match e {
            Expresion::LiteralNumero(_) => Some(TipoNumerico::Entero),
            Expresion::LiteralDecimal(_) => Some(TipoNumerico::Decimal),
            Expresion::LiteralExacto(..) => Some(TipoNumerico::Exacto),
            Expresion::Grupo(inner) => self.tipo_numerico_de(inner),
            Expresion::Unaria { expr, .. } => self.tipo_numerico_de(expr),
            Expresion::Binaria {
                izquierda,
                operador,
                derecha,
            } => {
                use Operador::*;
                if !matches!(operador, Suma | Resta | Multiplicacion | Division | Modulo) {
                    return None;
                }
                match (
                    self.tipo_numerico_de(izquierda),
                    self.tipo_numerico_de(derecha),
                ) {
                    (Some(TipoNumerico::Exacto), _) | (_, Some(TipoNumerico::Exacto)) => {
                        Some(TipoNumerico::Exacto)
                    }
                    (Some(TipoNumerico::Decimal), _) | (_, Some(TipoNumerico::Decimal)) => {
                        Some(TipoNumerico::Decimal)
                    }
                    (Some(TipoNumerico::Entero), Some(TipoNumerico::Entero)) => {
                        Some(TipoNumerico::Entero)
                    }
                    _ => None,
                }
            }
            Expresion::Identificador { nombre, .. } => self.num_var.get(nombre).copied(),
            _ => None,
        }
    }

    /// Crea un traductor AST → IR sin funciones ni símbolos.
    pub fn nuevo() -> Self {
        ConstructorDesdeAst {
            simbolos: TablaSimbolosIr::nuevo(),
            mapa_variables: HashMap::new(),
            mapa_globales: HashMap::new(),
            next_mem: IdxMemoria(0),
            next_local: IdxMemoria(0),
            in_funcion: false,
            tipos_valor: HashMap::new(),
            tipos_var: HashMap::new(),
            num_var: HashMap::new(),
            soportado: true,
            motivo_no_soportado: None,
            clases_con_constructor: HashSet::new(),
            variantes_enum: HashMap::new(),
            closure_counter: 0,
            funciones_definidas: HashSet::new(),
            globales_asignados: HashSet::new(),
            hilo_counter: 0,
            ciclos: Vec::new(),
            siguiente_temporal: 0,
        }
    }

    fn marcar_no_soportado(&mut self, motivo: impl Into<String>) -> IdValor {
        self.soportado = false;
        // Sólo interesa el primer motivo: es el que aborta la emisión IR.
        if self.motivo_no_soportado.is_none() {
            self.motivo_no_soportado = Some(motivo.into());
        }
        IdValor(0)
    }

    fn reservar_memoria(&mut self, nombre: &str) -> IdxMemoria {
        // las variables de una función viven en el marco local; las de
        // nivel superior son globales.
        if let Some(&idx) = self.mapa_variables.get(nombre) {
            return idx;
        }
        if let Some(&idx) = self.mapa_globales.get(nombre) {
            return idx;
        }
        if self.in_funcion {
            let idx = LOCAL_BASE + self.next_local;
            self.mapa_variables.insert(nombre.to_string(), idx);
            self.next_local += 1;
            idx
        } else {
            let idx = self.next_mem;
            self.mapa_globales.insert(nombre.to_string(), idx);
            self.next_mem += 1;
            idx
        }
    }

    /// Los tipos por nombre también se filtran entre cuerpos: dos funciones
    /// pueden usar el mismo nombre con tipos distintos (`variable m = {...}` en
    /// una, parámetro `m` arreglo en otra) y `Index` elegiría la instrucción de
    /// mapa. Sólo los globales son del programa entero.
    fn reiniciar_tipos_de_variables(&mut self) {
        let globales = self.mapa_globales.clone();
        self.tipos_var
            .retain(|nombre, _| globales.contains_key(nombre));
    }

    fn obtener_memoria(&self, nombre: &str) -> Option<IdxMemoria> {
        self.mapa_variables
            .get(nombre)
            .or_else(|| self.mapa_globales.get(nombre))
            .copied()
    }

    /// Traduce un tipo del lenguaje al tipo correspondiente del IR.
    pub fn tipo_a_ir(tipo: &Tipo) -> TipoIr {
        match tipo {
            Tipo::Entero => TipoIr::Entero,
            Tipo::Decimal => TipoIr::Decimal,
            Tipo::Booleano => TipoIr::Booleano,
            _ => TipoIr::Puntero,
        }
    }

    /// Convierte una expresión a IR. Devuelve el `IdValor` del resultado.
    pub fn expresion_a_ir(
        &mut self,
        constructor_ir: &mut ConstructorIr,
        expr: &Expresion,
    ) -> IdValor {
        match expr {
            Expresion::LiteralNumero(n) => {
                // El `Entero` de la VM es de 48 bits: el literal fuera de rango
                // no se puede emitir. Se marca el programa como no soportado con
                // el motivo, que es el canal de error que ya usa el IR.
                if forja_bytecode::entero_representable(*n) {
                    constructor_ir.emitir_const_entero(*n)
                } else {
                    self.soportado = false;
                    if self.motivo_no_soportado.is_none() {
                        self.motivo_no_soportado = Some(format!(
                            "Entero fuera de rango: el máximo es {} y el mínimo {}. Usá `Exacto` o `Decimal`.",
                            forja_bytecode::ENTERO_MAX,
                            forja_bytecode::ENTERO_MIN
                        ));
                    }
                    constructor_ir.emitir_const_entero(0)
                }
            }
            Expresion::LiteralDecimal(d) => constructor_ir.emitir_const_decimal(*d),
            // `exacto` (BigDecimal) se emite como constante de precisión
            // arbitraria; la VM ya tiene `PushExacto`.
            Expresion::LiteralExacto(coeficiente, escala) => {
                constructor_ir.emitir_const_exacto(*coeficiente, *escala)
            }
            Expresion::LiteralBooleano(b) => constructor_ir.emitir_const_booleano(*b),
            Expresion::LiteralTexto(s) => constructor_ir.emitir_const_texto(s),
            Expresion::LiteralNulo => constructor_ir.emitir_const_nulo(),

            // `si` como elemento de layout: fuera del subconjunto IR (es GUI).
            Expresion::Si { .. } => {
                self.marcar_no_soportado("si como elemento de argumentos (layout condicional)")
            }

            Expresion::Identificador { nombre, .. } => {
                // función usada como valor (callback por nombre o
                // `&funcion`): el valor es el nombre de la función, igual que
                // en el backend AST.
                if !self.mapa_variables.contains_key(nombre)
                    && !self.mapa_globales.contains_key(nombre)
                    && self.funciones_definidas.contains(nombre)
                {
                    return constructor_ir.emitir_const_texto(nombre);
                }
                // variante unitaria.
                // las variantes vacías built-in de `Resultado`/`Opcion`
                // (`Ninguno`, `Nada`, `None`) se representan como objetos con
                // campo `tipo` — igual que `Ninguno()` —, no con tag posicional:
                // `Opcode::Intentar` y el pattern matching las distinguen por nombre.
                if let Some((enum_nombre, tag, false)) = self.variantes_enum.get(nombre).cloned() {
                    if let Some(tipo_str) = tipo_de_constructor_builtin(nombre) {
                        let clase = constructor_ir.simbolos.internar(&enum_nombre);
                        let tipo = constructor_ir.simbolos.internar(tipo_str);
                        return constructor_ir.emitir_objeto_de_enum(clase, None, tipo);
                    }
                    return self.crear_variante(constructor_ir, &enum_nombre, tag, Vec::new());
                }
                if let Some(mem) = self.obtener_memoria(nombre) {
                    let v = constructor_ir.emitir_carga(mem);
                    if let Some(t) = self.tipos_var.get(nombre).copied() {
                        self.tipos_valor.insert(v, t);
                    }
                    v
                } else {
                    // Variable no declarada: el TypeChecker ya la habría
                    // rechazado. La tratamos como no soportada.
                    self.marcar_no_soportado(format!("identificador `{nombre}` no declarado"))
                }
            }

            Expresion::Grupo(e) => self.expresion_a_ir(constructor_ir, e),

            Expresion::Binaria {
                izquierda,
                operador,
                derecha,
            } => {
                let mut l = self.expresion_a_ir(constructor_ir, izquierda);
                let mut r = self.expresion_a_ir(constructor_ir, derecha);
                // Mezcla de `Exacto` con `Entero`/`Decimal`: el operando que no es
                // Exacto se convierte antes de operar. Las operaciones genéricas
                // de la VM combinan Exacto con Exacto y con Entero, pero no con
                // Decimal, y en ese caso devolvían Nulo (`Exacto * 0.21` se
                // imprimía como `nulo`). Es la misma coerción que aplica el
                // backend AST, así que ambos caminos producen el mismo valor.
                if matches!(
                    operador,
                    Operador::Suma
                        | Operador::Resta
                        | Operador::Multiplicacion
                        | Operador::Division
                        | Operador::IgualIgual
                        | Operador::Diferente
                        | Operador::Menor
                        | Operador::Mayor
                        | Operador::MenorIgual
                        | Operador::MayorIgual
                ) {
                    match (
                        self.tipo_numerico_de(izquierda),
                        self.tipo_numerico_de(derecha),
                    ) {
                        (Some(TipoNumerico::Exacto), Some(TipoNumerico::Entero)) => {
                            r = constructor_ir.emitir_a_exacto(r, true)
                        }
                        (Some(TipoNumerico::Exacto), Some(TipoNumerico::Decimal)) => {
                            r = constructor_ir.emitir_a_exacto(r, false)
                        }
                        (Some(TipoNumerico::Entero), Some(TipoNumerico::Exacto)) => {
                            l = constructor_ir.emitir_a_exacto(l, true)
                        }
                        (Some(TipoNumerico::Decimal), Some(TipoNumerico::Exacto)) => {
                            l = constructor_ir.emitir_a_exacto(l, false)
                        }
                        _ => {}
                    }
                }
                match operador {
                    Operador::Suma => constructor_ir.emitir_suma(l, r),
                    Operador::Resta => constructor_ir.emitir_resta(l, r),
                    Operador::Multiplicacion => constructor_ir.emitir_multiplicacion(l, r),
                    Operador::Division => constructor_ir.emitir_division(l, r),
                    Operador::Modulo => constructor_ir.emitir_modulo(l, r),
                    Operador::IgualIgual => constructor_ir.emitir_igualdad(l, r),
                    Operador::Diferente => constructor_ir.emitir_desigualdad(l, r),
                    Operador::Menor => constructor_ir.emitir_menor(l, r),
                    Operador::Mayor => constructor_ir.emitir_mayor(l, r),
                    Operador::MenorIgual => constructor_ir.emitir_menor_o_igual(l, r),
                    Operador::MayorIgual => constructor_ir.emitir_mayor_o_igual(l, r),
                    Operador::Y => constructor_ir.emitir_y(l, r),
                    Operador::O => constructor_ir.emitir_o(l, r),
                }
            }

            Expresion::Unaria { operador, expr } => {
                let val = self.expresion_a_ir(constructor_ir, expr);
                match operador {
                    OperadorUnario::Negar => {
                        let zero = constructor_ir.emitir_const_entero(0);
                        constructor_ir.emitir_resta(zero, val)
                    }
                    OperadorUnario::No => constructor_ir.emitir_no(val),
                }
            }

            Expresion::Arreglo(elementos) => {
                let valores: Vec<IdValor> = elementos
                    .iter()
                    .map(|e| self.expresion_a_ir(constructor_ir, e))
                    .collect();
                let v = constructor_ir.emitir_nuevo_arreglo(valores);
                self.tipos_valor.insert(v, TipoEstatico::Arreglo);
                v
            }

            Expresion::Mapa(pares) => {
                let pares_ir: Vec<(IdValor, IdValor)> = pares
                    .iter()
                    .map(|(k, v)| {
                        let kv = self.expresion_a_ir(constructor_ir, k);
                        let vv = self.expresion_a_ir(constructor_ir, v);
                        (kv, vv)
                    })
                    .collect();
                let v = constructor_ir.emitir_nuevo_mapa(pares_ir);
                self.tipos_valor.insert(v, TipoEstatico::Mapa);
                v
            }

            Expresion::Index { objeto, indice } => {
                let obj = self.expresion_a_ir(constructor_ir, objeto);
                let idx = self.expresion_a_ir(constructor_ir, indice);
                // sólo se distingue el mapa cuando el tipo es conocido.
                // En el resto de los casos se usa `ArrayGet`, que en la VM
                // discrimina arreglo/mapa en runtime (igual que el backend AST).
                if self.tipos_valor.get(&obj).copied() == Some(TipoEstatico::Mapa) {
                    let v = constructor_ir.emitir_obtener_valor_de_mapa(obj, idx);
                    self.tipos_valor.insert(v, TipoEstatico::Otro);
                    v
                } else {
                    let v = constructor_ir.emitir_obtener_elemento(obj, idx);
                    self.tipos_valor.insert(v, TipoEstatico::Otro);
                    v
                }
            }

            Expresion::LlamadaFuncion { nombre, argumentos } => {
                // `imprimir` y `escribir_linea` son alias de `escribir` que usan
                // varios ejemplos del curso (el backend AST los trata igual:
                // `Imprimir` ya cierra la línea, así que no hace falta el "\n").
                if matches!(nombre.as_str(), "imprimir" | "escribir_linea") {
                    let escribir = constructor_ir.simbolos.internar("escribir");
                    for arg in argumentos {
                        let v = self.expresion_a_ir(constructor_ir, arg);
                        constructor_ir.emitir_llamada(escribir, vec![v]);
                    }
                    return constructor_ir.emitir_const_nulo();
                }
                // builtins de stdlib que el backend AST ya resolvía y el
                // IR no cubría (`a_numero`, `tiempo_actual`, `pedir_numero`):
                // sin esto los ejemplos fallaban con "función no definida".
                if nombre == "a_numero" && argumentos.len() == 1 {
                    let texto = self.expresion_a_ir(constructor_ir, &argumentos[0]);
                    return constructor_ir.emitir_parseo_entero(texto);
                }
                if nombre == "tiempo_actual" && argumentos.is_empty() {
                    return constructor_ir.emitir_tiempo_actual();
                }
                if nombre == "pedir_numero" {
                    let escribir = constructor_ir.simbolos.internar("escribir");
                    for arg in argumentos {
                        let v = self.expresion_a_ir(constructor_ir, arg);
                        constructor_ir.emitir_llamada(escribir, vec![v]);
                    }
                    let linea = constructor_ir.emitir_lectura_linea();
                    return constructor_ir.emitir_parseo_entero(linea);
                }
                // `Ninguno()` / `Nada()` con paréntesis llegan como
                // llamada; son la variante vacía de `Opcion`.
                if argumentos.is_empty() && matches!(nombre.as_str(), "Ninguno" | "Nada" | "None") {
                    let clase = constructor_ir.simbolos.internar("Opcion");
                    let tipo = constructor_ir.simbolos.internar("none");
                    return constructor_ir.emitir_objeto_de_enum(clase, None, tipo);
                }
                // el parser representa `objeto.metodo(args)` como una
                // llamada con nombre punteado cuando aparece como sentencia.
                // el objeto puede ser una cadena de campos
                // (`self.encapsulado.enviar(...)`).
                if let Some((objeto, metodo)) = nombre.rsplit_once('.') {
                    // `modulo.fn(args)` como sentencia: el módulo no es un valor
                    // y sus funciones viven planas, así que es una llamada
                    // directa a `fn` (mismo criterio que la ruta canónica).
                    let es_alias = objeto.chars().all(|c| c.is_alphanumeric() || c == '_')
                        && self.objeto_de_nombre(constructor_ir, objeto).is_none()
                        && !self.funciones_definidas.contains(objeto);
                    if es_alias {
                        let args: Vec<IdValor> = argumentos
                            .iter()
                            .map(|a| self.expresion_a_ir(constructor_ir, a))
                            .collect();
                        let f = constructor_ir.simbolos.internar(metodo);
                        return constructor_ir.emitir_llamada(f, args);
                    }
                    if let Some(obj) = self.objeto_de_nombre(constructor_ir, objeto) {
                        let args: Vec<IdValor> = argumentos
                            .iter()
                            .map(|a| self.expresion_a_ir(constructor_ir, a))
                            .collect();
                        let met = constructor_ir.simbolos.internar(metodo);
                        return constructor_ir.emitir_llamada_metodo(obj, met, args);
                    }
                }
                // constructor de variante de enum con datos.
                if let Some((enum_nombre, tag, _)) = self.variantes_enum.get(nombre).cloned() {
                    let args: Vec<IdValor> = argumentos
                        .iter()
                        .map(|a| self.expresion_a_ir(constructor_ir, a))
                        .collect();
                    return self.crear_variante(constructor_ir, &enum_nombre, tag, args);
                }
                // si el nombre es una variable (closure guardado en una
                // variable local o global, o callback recibido por parámetro),
                // la llamada es indirecta.
                if let Some(mem) = self.mem_de_variable(nombre) {
                    // Un global pre-reservado existe (en nulo) desde el arranque.
                    // Si todavía no se asignó y el nombre es una función, la
                    // llamada es a la función: `variable componentes =
                    // fecha.componentes(ts)` tiene que llamar a la función.
                    let es_local = self.mapa_variables.contains_key(nombre);
                    let global_con_valor = self.globales_asignados.contains(nombre);
                    let es_funcion = self.funciones_definidas.contains(nombre);
                    if es_local || global_con_valor || !es_funcion {
                        let callee = constructor_ir.emitir_carga(mem);
                        let args: Vec<IdValor> = argumentos
                            .iter()
                            .map(|a| self.expresion_a_ir(constructor_ir, a))
                            .collect();
                        return constructor_ir.emitir_llamada_clausura(callee, args);
                    }
                }
                // `leer()` es el builtin de lectura, pero una variable
                // con ese nombre (un closure) tiene prioridad, igual que en el
                // backend AST.
                if nombre == "leer" && argumentos.is_empty() {
                    return constructor_ir.emitir_lectura_linea();
                }
                // llamadas a funciones de usuario y builtins.
                let args: Vec<IdValor> = argumentos
                    .iter()
                    .map(|a| self.expresion_a_ir(constructor_ir, a))
                    .collect();
                let sym = constructor_ir.simbolos.internar(nombre);
                constructor_ir.emitir_llamada(sym, args)
            }

            Expresion::Closure { parametros, cuerpo } => {
                let (funcion, capturadas) =
                    self.compilar_closure(constructor_ir, parametros, cuerpo);
                // los valores capturados se leen del ámbito envolvente en
                // el punto de creación (captura por valor).
                let mut valores = Vec::with_capacity(capturadas.len());
                for cap in &capturadas {
                    valores.push(match self.mem_de_variable(cap) {
                        Some(mem) => constructor_ir.emitir_carga(mem),
                        None => constructor_ir.emitir_const_nulo(),
                    });
                }
                constructor_ir.emitir_crear_clausura(funcion, valores)
            }

            // `hilo {... }`. Las variables capturadas se pasan como
            // argumentos (copia) a la función del hilo.
            Expresion::Hilo { cuerpo } => {
                let (funcion, capturadas) = self.compilar_hilo(constructor_ir, cuerpo);
                let mut valores = Vec::with_capacity(capturadas.len());
                for cap in &capturadas {
                    valores.push(match self.mem_de_variable(cap) {
                        Some(mem) => constructor_ir.emitir_carga(mem),
                        None => constructor_ir.emitir_const_nulo(),
                    });
                }
                constructor_ir.emitir_crear_hilo(funcion, valores)
            }

            Expresion::CanalNuevo(capacidad) => match capacidad {
                Some(c) => {
                    let cap = self.expresion_a_ir(constructor_ir, c);
                    constructor_ir.emitir_nuevo_canal_con_capacidad(cap)
                }
                None => constructor_ir.emitir_nuevo_canal(),
            },

            // `Resultado` y `Opcion` se representan como objetos con
            // campos `valor` y `tipo`, igual que en el backend AST (lo consume
            // `Opcode::Intentar` y el pattern matching por campo).
            Expresion::Ok(e) => {
                let valor = self.expresion_a_ir(constructor_ir, e);
                let clase = constructor_ir.simbolos.internar("Resultado");
                let tipo = constructor_ir.simbolos.internar("ok");
                constructor_ir.emitir_objeto_de_enum(clase, Some(valor), tipo)
            }
            Expresion::Error(e) => {
                let valor = self.expresion_a_ir(constructor_ir, e);
                let clase = constructor_ir.simbolos.internar("Resultado");
                let tipo = constructor_ir.simbolos.internar("error");
                constructor_ir.emitir_objeto_de_enum(clase, Some(valor), tipo)
            }
            Expresion::Algo(e) => {
                let valor = self.expresion_a_ir(constructor_ir, e);
                let clase = constructor_ir.simbolos.internar("Opcion");
                let tipo = constructor_ir.simbolos.internar("some");
                constructor_ir.emitir_objeto_de_enum(clase, Some(valor), tipo)
            }
            Expresion::Nada | Expresion::Ninguno => {
                let clase = constructor_ir.simbolos.internar("Opcion");
                let tipo = constructor_ir.simbolos.internar("none");
                constructor_ir.emitir_objeto_de_enum(clase, None, tipo)
            }
            // `?` — la VM desenvuelve el valor o propaga el error
            // desenrollando el frame (`Opcode::Intentar`).
            Expresion::Try(e) => {
                let valor = self.expresion_a_ir(constructor_ir, e);
                constructor_ir.emitir_intento(valor)
            }

            // `seleccionar` no está implementado en la VM: se compilan
            // los cuerpos (igual que el backend AST) y la expresión vale Nulo.
            // el backend AST no liga la variable de recepción, así que
            // se declara con Nulo para que el cuerpo pueda referenciarla.
            Expresion::Seleccionar { brazos } => {
                for brazo in brazos {
                    if let Some((variable, _)) = &brazo.recepcion {
                        let mem = self.reservar_memoria(variable);
                        constructor_ir.emitir_reserva(mem);
                        let nulo = constructor_ir.emitir_const_nulo();
                        constructor_ir.emitir_guardado(mem, nulo);
                    }
                    for d in &brazo.cuerpo {
                        self.declaracion_a_ir(constructor_ir, d);
                    }
                }
                constructor_ir.emitir_const_nulo()
            }

            Expresion::Instanciacion { clase, argumentos } => {
                // crear objeto y, si existe, invocar el constructor.
                let clase_sym = constructor_ir.simbolos.internar(clase);
                // Struct-literal: nuevo Clase { campo: valor }.
                if argumentos.len() == 1 {
                    if let Expresion::Mapa(pares) = &argumentos[0] {
                        let mut campos = Vec::new();
                        for (k, v) in pares {
                            if let Expresion::LiteralTexto(nombre_campo) = k {
                                let val = self.expresion_a_ir(constructor_ir, v);
                                let sym = constructor_ir.simbolos.internar(nombre_campo);
                                campos.push((sym, val));
                            }
                        }
                        return constructor_ir.emitir_nuevo_objeto(clase_sym, campos);
                    }
                }
                let objeto = constructor_ir.emitir_nuevo_objeto(clase_sym, Vec::new());
                if self.clases_con_constructor.contains(clase) {
                    let mut args = vec![objeto];
                    for a in argumentos {
                        args.push(self.expresion_a_ir(constructor_ir, a));
                    }
                    let simbolo_constructor = constructor_ir
                        .simbolos
                        .internar(&format!("{}.nuevo", clase));
                    constructor_ir.emitir_llamada(simbolo_constructor, args);
                }
                objeto
            }

            Expresion::AccesoMiembro { objeto, miembro } => {
                let obj = self.expresion_a_ir(constructor_ir, objeto);
                let campo = constructor_ir.simbolos.internar(miembro);
                constructor_ir.emitir_obtener_campo(obj, campo)
            }

            Expresion::LlamadaMetodo {
                objeto,
                metodo,
                argumentos,
            } => {
                // `modulo.fn(args)` / `modulo.metodo(obj, args)`: el módulo no
                // es un valor. Se resuelve como llamada plana a `fn`, o como
                // método del primer argumento (así expone la stdlib
                // `websocket.enviar_texto(ws, "hola")`).
                if let Expresion::Identificador { nombre, .. } = objeto.as_ref() {
                    let es_valor = self.obtener_memoria(nombre).is_some()
                        || self.funciones_definidas.contains(nombre.as_str());
                    if !es_valor {
                        let args: Vec<IdValor> = argumentos
                            .iter()
                            .map(|a| self.expresion_a_ir(constructor_ir, a))
                            .collect();
                        if self.funciones_definidas.contains(metodo.as_str()) {
                            let f = constructor_ir.simbolos.internar(metodo);
                            return constructor_ir.emitir_llamada(f, args);
                        }
                        if let Some((primero, resto)) = args.split_first() {
                            let met = constructor_ir.simbolos.internar(metodo);
                            return constructor_ir.emitir_llamada_metodo(
                                *primero,
                                met,
                                resto.to_vec(),
                            );
                        }
                    }
                }
                let obj = self.expresion_a_ir(constructor_ir, objeto);
                let args: Vec<IdValor> = argumentos
                    .iter()
                    .map(|a| self.expresion_a_ir(constructor_ir, a))
                    .collect();
                let met = constructor_ir.simbolos.internar(metodo);
                constructor_ir.emitir_llamada_metodo(obj, met, args)
            }

            // `m["k"](args)`: llamada indirecta al valor guardado.
            Expresion::Invocar {
                destinatario,
                argumentos,
            } => {
                // `modulo.fn(args)`: el módulo no es un valor; sus funciones
                // viven planas (el loader las inlinea). Se compila como llamada
                // directa a `fn`, igual que la ruta canónica.
                if let Expresion::AccesoMiembro { objeto, miembro } = destinatario.as_ref() {
                    if let Expresion::Identificador { nombre, .. } = objeto.as_ref() {
                        // Un identificador desnudo que no es variable ni
                        // función es un alias de módulo (el TypeChecker lo
                        // valida): sus funciones viven planas, sin receptor.
                        let es_valor = self.obtener_memoria(nombre).is_some()
                            || self.funciones_definidas.contains(nombre.as_str());
                        if !es_valor {
                            let args: Vec<IdValor> = argumentos
                                .iter()
                                .map(|a| self.expresion_a_ir(constructor_ir, a))
                                .collect();
                            let f = constructor_ir.simbolos.internar(miembro);
                            return constructor_ir.emitir_llamada(f, args);
                        }
                    }
                }
                let callee = self.expresion_a_ir(constructor_ir, destinatario);
                let args: Vec<IdValor> = argumentos
                    .iter()
                    .map(|a| self.expresion_a_ir(constructor_ir, a))
                    .collect();
                constructor_ir.emitir_llamada_clausura(callee, args)
            }

            Expresion::AsignacionCampo {
                objeto,
                campo,
                valor,
            } => {
                let obj = self.expresion_a_ir(constructor_ir, objeto);
                let val = self.expresion_a_ir(constructor_ir, valor);
                let campo = constructor_ir.simbolos.internar(campo);
                constructor_ir.emitir_fijar_campo(obj, campo, val);
                val
            }

            Expresion::Coincidir { expr, brazos } => {
                self.compilar_match(constructor_ir, expr, brazos);
                constructor_ir.emitir_const_nulo()
            }

            // `&expr` no cambia el valor (no hay referencias en la VM):
            // el backend AST emite la expresión tal cual.
            Expresion::Referencia { expr, .. } => self.expresion_a_ir(constructor_ir, expr),

            // ternario como expresión. Sin `Phi` disponible, el valor se
            // materializa en un slot temporal y se recarga en el bloque de unión.
            Expresion::Ternario {
                condicion,
                si_verdadero,
                si_falso,
            } => {
                let cond = self.expresion_a_ir(constructor_ir, condicion);
                let mem = self.reservar_memoria(&format!("__ternario_{}", self.next_local));
                constructor_ir.emitir_reserva(mem);

                let then_bb = constructor_ir.reservar_id_bloque();
                let else_bb = constructor_ir.reservar_id_bloque();
                let end_bb = constructor_ir.reservar_id_bloque();
                constructor_ir.terminar_con_rama(cond, then_bb, else_bb);

                constructor_ir.iniciar_bloque(then_bb);
                let v = self.expresion_a_ir(constructor_ir, si_verdadero);
                constructor_ir.emitir_guardado(mem, v);
                constructor_ir.terminar_con_salto(end_bb);

                constructor_ir.iniciar_bloque(else_bb);
                let f = self.expresion_a_ir(constructor_ir, si_falso);
                constructor_ir.emitir_guardado(mem, f);
                constructor_ir.terminar_con_salto(end_bb);

                constructor_ir.iniciar_bloque(end_bb);
                constructor_ir.emitir_carga(mem)
            }

            // asignación como expresión (`variable y = (x = 5)`): el
            // valor de la expresión es el valor asignado.
            Expresion::Asignacion { variable, valor } => {
                let mem = self.reservar_memoria(variable);
                let val = self.expresion_a_ir(constructor_ir, valor);
                constructor_ir.emitir_guardado(mem, val);
                val
            }

            // `arr[i] = v` / `mapa[k] = v` como expresión evalúa al
            // valor asignado (el backend AST lo deja en la pila).
            Expresion::ArregloFijar { array, valor } => {
                let val = self.expresion_a_ir(constructor_ir, valor);
                if let Expresion::Index { objeto, indice } = array.as_ref() {
                    let obj = self.expresion_a_ir(constructor_ir, objeto);
                    let idx = self.expresion_a_ir(constructor_ir, indice);
                    self.emitir_asignacion_coleccion(constructor_ir, obj, idx, val);
                } else {
                    // Forma no reconocida: se evalúa por sus efectos.
                    self.expresion_a_ir(constructor_ir, array);
                }
                val
            }

            // Asignación compuesta: el objetivo (incluido índice/objeto) se
            // evalúa una sola vez; el valor viejo se guarda en un temporal.
            Expresion::AsignacionCompuesta {
                objetivo,
                operador,
                valor,
            } => match objetivo.as_ref() {
                Expresion::Identificador { nombre, .. } => {
                    let mem = match self.obtener_memoria(nombre) {
                        Some(m) => m,
                        None => {
                            return self.marcar_no_soportado(format!(
                                "identificador `{nombre}` no declarado"
                            ))
                        }
                    };
                    let old = constructor_ir.emitir_carga(mem);
                    let num = self.num_var.get(nombre.as_str()).copied();
                    let newv = self.emitir_compuesta_ir(constructor_ir, old, operador, valor, num);
                    constructor_ir.emitir_guardado(mem, newv);
                    newv
                }
                Expresion::AccesoMiembro { objeto, miembro } => {
                    let obj = self.expresion_a_ir(constructor_ir, objeto);
                    let campo = constructor_ir.simbolos.internar(miembro);
                    let old = constructor_ir.emitir_obtener_campo(obj, campo);
                    let newv = self.emitir_compuesta_ir(constructor_ir, old, operador, valor, None);
                    constructor_ir.emitir_fijar_campo(obj, campo, newv);
                    newv
                }
                Expresion::Index { objeto, indice } => {
                    let obj = self.expresion_a_ir(constructor_ir, objeto);
                    let idx = self.expresion_a_ir(constructor_ir, indice);
                    let old = if self.tipos_valor.get(&obj).copied() == Some(TipoEstatico::Mapa) {
                        constructor_ir.emitir_obtener_valor_de_mapa(obj, idx)
                    } else {
                        constructor_ir.emitir_obtener_elemento(obj, idx)
                    };
                    let newv = self.emitir_compuesta_ir(constructor_ir, old, operador, valor, None);
                    self.emitir_asignacion_coleccion(constructor_ir, obj, idx, newv);
                    newv
                }
                _ => self.marcar_no_soportado("objetivo de asignación compuesta no soportado"),
            },

            // `resultado` es a la vez la variable de retorno de las
            // postcondiciones y un nombre de variable corriente en la práctica.
            // El backend AST la resuelve como variable si existe y, si no, Nulo.
            Expresion::Resultado => match self.mem_de_variable("resultado") {
                Some(mem) => constructor_ir.emitir_carga(mem),
                None => constructor_ir.emitir_const_nulo(),
            },

            // `anterior(expr)` sólo tiene sentido en contratos, que no
            // forman parte del cuerpo IR: se evalúa la expresión interna.
            Expresion::Anterior(expr) => self.expresion_a_ir(constructor_ir, expr),
        }
    }

    /// emite `coleccion[clave] = valor` eligiendo `ArregloFijar`/`MapSet`
    /// según el tipo estático (o `ArregloFijar`, que discrimina en runtime).
    fn emitir_asignacion_coleccion(
        &mut self,
        constructor_ir: &mut ConstructorIr,
        coleccion: IdValor,
        indice: IdValor,
        valor: IdValor,
    ) {
        if self.tipos_valor.get(&coleccion).copied() == Some(TipoEstatico::Mapa) {
            constructor_ir.emitir_fijar_valor_de_mapa(coleccion, indice, valor);
        } else {
            constructor_ir.emitir_fijar_elemento(coleccion, indice, valor);
        }
    }

    /// Emite `viejo <op> valor` reutilizando el camino normal de `Binaria`:
    /// guarda el valor viejo en un temporal y lo lee como identificador.
    fn emitir_compuesta_ir(
        &mut self,
        constructor_ir: &mut ConstructorIr,
        old: IdValor,
        operador: &Operador,
        valor: &Expresion,
        num: Option<TipoNumerico>,
    ) -> IdValor {
        let temporal = format!("__ac_{}", self.siguiente_temporal);
        self.siguiente_temporal += 1;
        let mem = self.reservar_memoria(&temporal);
        constructor_ir.emitir_reserva(mem);
        constructor_ir.emitir_guardado(mem, old);
        if let Some(n) = num {
            self.num_var.insert(temporal.clone(), n);
        }
        let sintetica = Expresion::Binaria {
            izquierda: Box::new(Expresion::Identificador {
                nombre: temporal,
                linea: 0,
                columna: 0,
            }),
            operador: operador.clone(),
            derecha: Box::new(valor.clone()),
        };
        self.expresion_a_ir(constructor_ir, &sintetica)
    }

    /// crea un objeto variante con tag en el campo 0 y datos desde 1.
    fn crear_variante(
        &mut self,
        constructor_ir: &mut ConstructorIr,
        enum_nombre: &str,
        tag: usize,
        args: Vec<IdValor>,
    ) -> IdValor {
        let clase = constructor_ir.simbolos.internar(enum_nombre);
        let obj = constructor_ir.emitir_nuevo_objeto(clase, Vec::new());
        let tag_val = constructor_ir.emitir_const_entero(tag as i64);
        constructor_ir.emitir_fijar_campo_por_indice(obj, 0, tag_val);
        for (i, arg) in args.into_iter().enumerate() {
            constructor_ir.emitir_fijar_campo_por_indice(obj, i + 1, arg);
        }
        obj
    }

    /// `coincidir` como sentencia/CFG. Soporta patrones literales,
    /// comodín, variable y constructor de variante con variables.
    fn compilar_match(
        &mut self,
        constructor_ir: &mut ConstructorIr,
        expr: &Expresion,
        brazos: &[BrazoMatch],
    ) -> IdValor {
        let valor = self.expresion_a_ir(constructor_ir, expr);
        let end = constructor_ir.reservar_id_bloque();
        for brazo in brazos {
            let body = constructor_ir.reservar_id_bloque();
            let next = constructor_ir.reservar_id_bloque();
            let cond = match &brazo.patron {
                Patron::Ignorar | Patron::Variable(_) => {
                    Some(constructor_ir.emitir_const_booleano(true))
                }
                Patron::Literal(e) => {
                    let lit = self.expresion_a_ir(constructor_ir, e);
                    Some(constructor_ir.emitir_igualdad(valor, lit))
                }
                Patron::Constructor(nombre, _) => {
                    // `Ok`/`Error`/`Alguno`/`Ninguno` no usan tag
                    // posicional: son objetos con campos `tipo` (texto) y
                    // `valor`. Se compara el campo `tipo` por nombre, igual que
                    // el backend AST.
                    if let Some(tipo_str) = tipo_de_constructor_builtin(nombre) {
                        let sym_tipo = constructor_ir.simbolos.internar("tipo");
                        let tipo_val = constructor_ir.emitir_obtener_campo(valor, sym_tipo);
                        let lit = constructor_ir.emitir_const_texto(tipo_str);
                        Some(constructor_ir.emitir_igualdad(tipo_val, lit))
                    } else {
                        let tag = self
                            .variantes_enum
                            .get(nombre)
                            .map(|(_, t, _)| *t)
                            .unwrap_or(0);
                        let tag_val = constructor_ir.emitir_extraer_campo_por_indice(valor, 0);
                        let lit = constructor_ir.emitir_const_entero(tag as i64);
                        Some(constructor_ir.emitir_igualdad(tag_val, lit))
                    }
                }
            };
            match cond {
                Some(c) => constructor_ir.terminar_con_rama(c, body, next),
                None => constructor_ir.terminar_con_salto(next),
            }
            constructor_ir.iniciar_bloque(body);
            match &brazo.patron {
                Patron::Variable(nombre) => {
                    let mem = self.reservar_memoria(nombre);
                    constructor_ir.emitir_guardado(mem, valor);
                }
                Patron::Constructor(nombre_ctor, subs) => {
                    if tipo_de_constructor_builtin(nombre_ctor).is_some() {
                        // el valor va en el campo `valor` (por nombre).
                        for sub in subs {
                            if let Patron::Variable(nombre) = sub {
                                let sym_valor = constructor_ir.simbolos.internar("valor");
                                let campo = constructor_ir.emitir_obtener_campo(valor, sym_valor);
                                let mem = self.reservar_memoria(nombre);
                                constructor_ir.emitir_guardado(mem, campo);
                            }
                        }
                    } else {
                        for (i, sub) in subs.iter().enumerate() {
                            if let Patron::Variable(nombre) = sub {
                                let campo =
                                    constructor_ir.emitir_extraer_campo_por_indice(valor, i + 1);
                                let mem = self.reservar_memoria(nombre);
                                constructor_ir.emitir_guardado(mem, campo);
                            }
                        }
                    }
                }
                _ => {}
            }
            for d in &brazo.cuerpo {
                self.declaracion_a_ir(constructor_ir, d);
            }
            if !constructor_ir.esta_terminado() {
                constructor_ir.terminar_con_salto(end);
            }
            constructor_ir.iniciar_bloque(next);
        }
        constructor_ir.terminar_con_salto(end);
        constructor_ir.iniciar_bloque(end);
        constructor_ir.emitir_const_nulo()
    }

    /// Convierte una declaración (sentencia) a IR.
    pub fn declaracion_a_ir(&mut self, constructor_ir: &mut ConstructorIr, decl: &Declaracion) {
        match decl {
            Declaracion::Variable {
                nombre,
                tipo,
                valor,
                ..
            } => {
                // El inicializador se evalúa ANTES de reservar el slot: si no,
                // `variable componentes = fecha.componentes(ts)` ya veía la
                // variable `componentes` (en nulo) y la llamada se resolvía como
                // "llamar al valor de la variable" en vez de a la función.
                let val = match valor {
                    Some(e) => {
                        let mut v = self.expresion_a_ir(constructor_ir, e);
                        // + fase 1 del plan decimal: el destino `Exacto`
                        // convierte el valor según su tipo real, no según la forma
                        // del AST (`0.1 + 0.2` y `f()` también cuentan).
                        let num = self.tipo_numerico_de(e);
                        if matches!(tipo, Some(Tipo::Exacto)) {
                            match num {
                                Some(TipoNumerico::Entero) => {
                                    v = constructor_ir.emitir_a_exacto(v, true)
                                }
                                Some(TipoNumerico::Decimal) => {
                                    v = constructor_ir.emitir_a_exacto(v, false)
                                }
                                _ => {}
                            }
                        }
                        if let Some(t) = self.tipos_valor.get(&v).copied() {
                            self.tipos_var.insert(nombre.clone(), t);
                        }
                        // Solo se registra el tipo numérico cuando se conoce de
                        // verdad. Antes, un inicializador de tipo desconocido se
                        // anotaba como `Exacto` por descarte, y eso hacía que
                        // operaciones entre enteros se tomaran por aritmética
                        // exacta (convertían los operandos y cambiaban el
                        // resultado).
                        if matches!(tipo, Some(Tipo::Exacto)) {
                            self.num_var.insert(nombre.clone(), TipoNumerico::Exacto);
                        } else if let Some(kind) = num {
                            self.num_var.insert(nombre.clone(), kind);
                        }
                        v
                    }
                    None => constructor_ir.emitir_const_nulo(),
                };
                let mem = self.reservar_memoria(nombre);
                constructor_ir.emitir_reserva(mem);
                constructor_ir.emitir_guardado(mem, val);
                if self.mapa_globales.contains_key(nombre) {
                    self.globales_asignados.insert(nombre.clone());
                }
            }

            Declaracion::Asignacion { nombre, valor, .. } => {
                let mem = self.reservar_memoria(nombre);
                let mut val = self.expresion_a_ir(constructor_ir, valor);
                // Misma coerción que en la declaración: asignar a una variable
                // Exacto un Entero/Decimal lo convierte, en vez de dejar un f64
                // disfrazado que después rompe las operaciones.
                if matches!(
                    self.num_var.get(nombre.as_str()),
                    Some(TipoNumerico::Exacto)
                ) {
                    match self.tipo_numerico_de(valor) {
                        Some(TipoNumerico::Entero) => {
                            val = constructor_ir.emitir_a_exacto(val, true)
                        }
                        Some(TipoNumerico::Decimal) => {
                            val = constructor_ir.emitir_a_exacto(val, false)
                        }
                        _ => {}
                    }
                }
                if let Some(t) = self.tipos_valor.get(&val).copied() {
                    self.tipos_var.insert(nombre.clone(), t);
                }
                constructor_ir.emitir_guardado(mem, val);
            }

            Declaracion::AsignacionMiembro {
                objeto,
                miembro,
                valor,
                ..
            } => {
                let obj = self.expresion_a_ir(constructor_ir, objeto);
                let val = self.expresion_a_ir(constructor_ir, valor);
                let campo = constructor_ir.simbolos.internar(miembro);
                constructor_ir.emitir_fijar_campo(obj, campo, val);
            }

            Declaracion::AsignacionIndex {
                nombre,
                indice,
                valor,
                ..
            } => {
                let Some(mem) = self.obtener_memoria(nombre) else {
                    self.marcar_no_soportado(format!(
                        "asignación por índice a `{nombre}`, que no está declarada"
                    ));
                    return;
                };
                let tipo = self.tipos_var.get(nombre).copied();
                let arr = constructor_ir.emitir_carga(mem);
                let idx = self.expresion_a_ir(constructor_ir, indice);
                let val = self.expresion_a_ir(constructor_ir, valor);
                match tipo {
                    Some(TipoEstatico::Mapa) => {
                        let res = constructor_ir.emitir_fijar_valor_de_mapa(arr, idx, val);
                        constructor_ir.emitir_guardado(mem, res);
                    }
                    // Arreglo o tipo desconocido: `ArregloFijar` discrimina en runtime.
                    _ => {
                        let res = constructor_ir.emitir_fijar_elemento(arr, idx, val);
                        constructor_ir.emitir_guardado(mem, res);
                    }
                }
            }

            Declaracion::LlamadaFuncion {
                nombre, argumentos, ..
            } => {
                // Sentencia de llamada: misma ruta que en posición de expresión
                // (cubre `escribir`, funciones de usuario y métodos).
                self.expresion_a_ir(
                    constructor_ir,
                    &Expresion::LlamadaFuncion {
                        nombre: nombre.clone(),
                        argumentos: argumentos.clone(),
                    },
                );
            }

            // `variable tx, rx = canal()` / `variable (, b) =...`.
            // Se evalúa el valor una sola vez y se extrae cada posición.
            Declaracion::AsignacionMultiple {
                variables, valor, ..
            } => {
                let contenedor = self.expresion_a_ir(constructor_ir, valor);
                for (i, nombre) in variables.iter().enumerate() {
                    let indice = constructor_ir.emitir_const_entero(i as i64);
                    let elemento = constructor_ir.emitir_obtener_elemento(contenedor, indice);
                    let mem = self.reservar_memoria(nombre);
                    constructor_ir.emitir_reserva(mem);
                    constructor_ir.emitir_guardado(mem, elemento);
                }
            }

            Declaracion::Expresion(e) => {
                if let Expresion::Coincidir { expr, brazos } = e {
                    self.compilar_match(constructor_ir, expr, brazos);
                    return;
                }
                if let Expresion::AsignacionCampo {
                    objeto,
                    campo,
                    valor,
                } = e
                {
                    let obj = self.expresion_a_ir(constructor_ir, objeto);
                    let val = self.expresion_a_ir(constructor_ir, valor);
                    let campo = constructor_ir.simbolos.internar(campo);
                    constructor_ir.emitir_fijar_campo(obj, campo, val);
                    return;
                }
                // etapa 3: `arr[i] = v` / `mapa[k] = v` llega como
                // Expresion::ArregloFijar; la expresión genérica ya lo resuelve y el
                // valor descartado queda en la pila sin consumidores.
                // Expresión usada como sentencia: se evalúa y el valor se
                // descarta. Cubre llamadas, métodos, `hilo { ... }`, `canal()` y
                // cualquier otra expresión soportada por `expresion_a_ir`.
                self.expresion_a_ir(constructor_ir, e);
            }

            // `cuando` es un `si` sin rama falsa (bloque reactivo).
            Declaracion::Cuando {
                condicion, cuerpo, ..
            } => {
                let cond = self.expresion_a_ir(constructor_ir, condicion);
                let body_bb = constructor_ir.reservar_id_bloque();
                let merge_bb = constructor_ir.reservar_id_bloque();
                constructor_ir.terminar_con_rama(cond, body_bb, merge_bb);
                constructor_ir.iniciar_bloque(body_bb);
                for d in cuerpo {
                    self.declaracion_a_ir(constructor_ir, d);
                }
                constructor_ir.terminar_con_salto(merge_bb);
                constructor_ir.iniciar_bloque(merge_bb);
            }

            // `repetir (n) {... }` con un contador oculto.
            Declaracion::Repetir { cantidad, bloque } => {
                let contador = self.reservar_memoria(&format!("__repetir_{}", self.next_local));
                let cero = constructor_ir.emitir_const_entero(0);
                constructor_ir.emitir_guardado(contador, cero);

                let header_bb = constructor_ir.reservar_id_bloque();
                let body_bb = constructor_ir.reservar_id_bloque();
                let inc_bb = constructor_ir.reservar_id_bloque();
                let exit_bb = constructor_ir.reservar_id_bloque();

                constructor_ir.terminar_con_salto(header_bb);
                constructor_ir.iniciar_bloque(header_bb);
                let actual = constructor_ir.emitir_carga(contador);
                let limite = self.expresion_a_ir(constructor_ir, cantidad);
                let cond = constructor_ir.emitir_menor(actual, limite);
                constructor_ir.terminar_con_rama(cond, body_bb, exit_bb);

                constructor_ir.iniciar_bloque(body_bb);
                self.ciclos.push((exit_bb, inc_bb));
                for d in bloque {
                    self.declaracion_a_ir(constructor_ir, d);
                }
                self.ciclos.pop();
                if !constructor_ir.esta_terminado() {
                    constructor_ir.terminar_con_salto(inc_bb);
                }

                constructor_ir.iniciar_bloque(inc_bb);
                let actual = constructor_ir.emitir_carga(contador);
                let uno = constructor_ir.emitir_const_entero(1);
                let siguiente = constructor_ir.emitir_suma(actual, uno);
                constructor_ir.emitir_guardado(contador, siguiente);
                constructor_ir.terminar_con_salto(header_bb);

                constructor_ir.iniciar_bloque(exit_bb);
            }

            Declaracion::Romper => {
                if let Some((salida, _)) = self.ciclos.last().copied() {
                    constructor_ir.terminar_con_salto(salida);
                    constructor_ir.nuevo_bloque();
                } else {
                    self.marcar_no_soportado("`romper` fuera de un ciclo");
                }
            }

            Declaracion::Continuar => {
                if let Some((_, continuacion)) = self.ciclos.last().copied() {
                    constructor_ir.terminar_con_salto(continuacion);
                    constructor_ir.nuevo_bloque();
                } else {
                    self.marcar_no_soportado("`continuar` fuera de un ciclo");
                }
            }

            Declaracion::Retornar { valor } => {
                // retorno explícito de una función IR.
                let v = valor
                    .as_ref()
                    .map(|e| self.expresion_a_ir(constructor_ir, e));
                constructor_ir.terminar_con_retorno(v);
                constructor_ir.nuevo_bloque();
            }

            Declaracion::Si {
                condicion,
                bloque_verdadero,
                bloque_falso,
            } => {
                let cond = self.expresion_a_ir(constructor_ir, condicion);
                let then_bb = constructor_ir.reservar_id_bloque();
                let merge_bb = constructor_ir.reservar_id_bloque();
                let else_bb = if bloque_falso.is_some() {
                    Some(constructor_ir.reservar_id_bloque())
                } else {
                    None
                };
                let destino_falso = else_bb.unwrap_or(merge_bb);
                constructor_ir.terminar_con_rama(cond, then_bb, destino_falso);

                constructor_ir.iniciar_bloque(then_bb);
                for d in bloque_verdadero {
                    self.declaracion_a_ir(constructor_ir, d);
                }
                constructor_ir.terminar_con_salto(merge_bb);

                if let Some(bf) = bloque_falso {
                    constructor_ir.iniciar_bloque(else_bb.unwrap());
                    for d in bf {
                        self.declaracion_a_ir(constructor_ir, d);
                    }
                    constructor_ir.terminar_con_salto(merge_bb);
                }

                constructor_ir.iniciar_bloque(merge_bb);
            }

            Declaracion::Mientras { condicion, bloque } => {
                let header_bb = constructor_ir.reservar_id_bloque();
                let body_bb = constructor_ir.reservar_id_bloque();
                let exit_bb = constructor_ir.reservar_id_bloque();

                constructor_ir.terminar_con_salto(header_bb);
                constructor_ir.iniciar_bloque(header_bb);
                let cond = self.expresion_a_ir(constructor_ir, condicion);
                constructor_ir.terminar_con_rama(cond, body_bb, exit_bb);

                constructor_ir.iniciar_bloque(body_bb);
                self.ciclos.push((exit_bb, header_bb));
                for d in bloque {
                    self.declaracion_a_ir(constructor_ir, d);
                }
                self.ciclos.pop();
                if !constructor_ir.esta_terminado() {
                    constructor_ir.terminar_con_salto(header_bb);
                }

                constructor_ir.iniciar_bloque(exit_bb);
            }

            Declaracion::Para {
                inicializacion,
                condicion,
                incremento,
                bloque,
            } => {
                if let Some(init) = inicializacion {
                    self.declaracion_a_ir(constructor_ir, init);
                }
                let header_bb = constructor_ir.reservar_id_bloque();
                let body_bb = constructor_ir.reservar_id_bloque();
                let exit_bb = constructor_ir.reservar_id_bloque();

                constructor_ir.terminar_con_salto(header_bb);
                constructor_ir.iniciar_bloque(header_bb);
                let cond = match condicion {
                    Some(c) => self.expresion_a_ir(constructor_ir, c),
                    None => constructor_ir.emitir_const_booleano(true),
                };
                constructor_ir.terminar_con_rama(cond, body_bb, exit_bb);

                let inc_bb = constructor_ir.reservar_id_bloque();
                constructor_ir.iniciar_bloque(body_bb);
                self.ciclos.push((exit_bb, inc_bb));
                for d in bloque {
                    self.declaracion_a_ir(constructor_ir, d);
                }
                self.ciclos.pop();
                if !constructor_ir.esta_terminado() {
                    constructor_ir.terminar_con_salto(inc_bb);
                }

                constructor_ir.iniciar_bloque(inc_bb);
                if let Some(inc) = incremento {
                    self.declaracion_a_ir(constructor_ir, inc);
                }
                constructor_ir.terminar_con_salto(header_bb);

                constructor_ir.iniciar_bloque(exit_bb);
            }

            // Los `importar` anidados (la stdlib los usa dentro de funciones,
            // p. ej. `stdlib/std/json.fa`) ya los resolvió el cargador de
            // módulos: el backend AST los ignora y el IR hace lo mismo.
            Declaracion::Importar(_) | Declaracion::ImportarExterna(_) => {}

            // Fuera del subconjunto IR.
            otra => {
                self.marcar_no_soportado(describir_declaracion(otra));
            }
        }
    }

    /// Construye una función SSA sintética `main` con las declaraciones de
    /// nivel superior (variables, control de flujo y `escribir`).
    pub fn programa_a_ir(&mut self, programa: &Programa) -> ProgramaIr {
        self.programa_a_ir_interno(programa, true)
    }

    /// Igual que [`Self::programa_a_ir`] pero sin conservar el AST; evita el
    /// clon del árbol en la ruta de compilación a bytecode.
    pub fn programa_a_ir_sin_ast(&mut self, programa: &Programa) -> ProgramaIr {
        self.programa_a_ir_interno(programa, false)
    }

    fn programa_a_ir_interno(&mut self, programa: &Programa, guardar_ast: bool) -> ProgramaIr {
        // primero se compilan las funciones (cada una con su propio
        // marco local); el código de nivel superior vive en `main`.
        self.clases_con_constructor.clear();
        self.variantes_enum.clear();
        self.funciones_definidas.clear();
        for decl in &programa.declaraciones {
            if let Declaracion::Funcion { nombre, .. } = decl {
                self.funciones_definidas.insert(nombre.clone());
            }
        }
        for decl in &programa.declaraciones {
            if let Declaracion::Enum {
                nombre, variantes, ..
            } = decl
            {
                for (i, v) in variantes.iter().enumerate() {
                    self.variantes_enum
                        .insert(v.nombre.clone(), (nombre.clone(), i, !v.tipos.is_empty()));
                }
            }
        }
        for decl in &programa.declaraciones {
            if let Declaracion::Clase {
                nombre, metodos, ..
            } = decl
            {
                for m in metodos {
                    if m.nombre.is_empty() || m.nombre == "nuevo" {
                        self.clases_con_constructor.insert(nombre.clone());
                    }
                }
            }
        }

        // las variables de nivel superior son globales visibles desde
        // cualquier función, así que se reservan ANTES de compilar las funciones
        // (que se emiten primero y no pueden depender del orden de `main`).
        self.in_funcion = false;
        for decl in &programa.declaraciones {
            if let Declaracion::Variable { nombre, .. } = decl {
                self.reservar_memoria(nombre);
            }
        }

        let mut funciones_usuario: Vec<FuncionSsa> = Vec::new();
        for decl in &programa.declaraciones {
            match decl {
                Declaracion::Funcion {
                    nombre,
                    parametros,
                    tipo_retorno,
                    cuerpo,
                    ..
                } => funciones_usuario.push(self.compilar_funcion(
                    nombre,
                    parametros,
                    tipo_retorno.as_ref(),
                    cuerpo,
                )),
                Declaracion::Clase {
                    nombre, metodos, ..
                } => {
                    for m in metodos {
                        funciones_usuario.push(self.compilar_metodo(nombre, m));
                    }
                }
                // los métodos de una implementación de rasgo se emiten
                // como funciones `Clase.metodo`, que es lo que resuelve el
                // despacho dinámico (`CallMethod`) por la clase del objeto.
                Declaracion::Implementacion {
                    clase_nombre,
                    metodos,
                    ..
                } => {
                    for m in metodos {
                        funciones_usuario.push(self.compilar_metodo(clase_nombre, m));
                    }
                }
                _ => {}
            }
        }

        let name_sym = self.simbolos.internar("main");
        // Los `IdValor` son locales a cada `ConstructorIr`: los tipos anotados
        // en cuerpos anteriores colisionarían por id. Ver `compilar_funcion`.
        self.tipos_valor.clear();
        let mut constructor_ir = ConstructorIr::nuevo();
        constructor_ir.simbolos = self.simbolos.clone();
        let _entrada = constructor_ir.nuevo_bloque();

        // Marcas @derive: la VM las consulta al comparar/imprimir objetos.
        // Deben emitirse en `main` igual que en el backend AST para que las
        // dos rutas den la misma salida.
        for decl in &programa.declaraciones {
            let (nombre, atributos, es_enum) = match decl {
                Declaracion::Clase {
                    nombre, atributos, ..
                } => (nombre, atributos, false),
                Declaracion::Enum {
                    nombre, atributos, ..
                } => (nombre, atributos, true),
                _ => continue,
            };
            for attr in atributos {
                if !attr.nombre.eq_ignore_ascii_case("derive") {
                    continue;
                }
                for arg in &attr.argumentos {
                    let nativa = match arg.to_lowercase().as_str() {
                        "igual" | "igualdad" | "eq" => "_derive_igual",
                        "mostrar" | "display" | "debug" if !es_enum => "_derive_mostrar",
                        _ => continue,
                    };
                    let llamada = Expresion::LlamadaFuncion {
                        nombre: nativa.to_string(),
                        argumentos: vec![Expresion::LiteralTexto(nombre.clone())],
                    };
                    self.expresion_a_ir(&mut constructor_ir, &llamada);
                }
            }
        }

        for decl in &programa.declaraciones {
            match decl {
                Declaracion::Funcion { .. }
                | Declaracion::Clase { .. }
                | Declaracion::Enum { .. } => {}
                // los rasgos se validan en el análisis semántico y no
                // emiten bytecode (igual que en el backend AST); las
                // implementaciones ya se compilaron arriba como funciones. Los
                // imports ya los resolvió el cargador de módulos y
                // `ImportarExterna` sólo alimenta el registro FFI.
                Declaracion::Rasgo { .. }
                | Declaracion::Implementacion { .. }
                | Declaracion::Importar(_)
                | Declaracion::ImportarExterna(_) => {}
                _ => self.declaracion_a_ir(&mut constructor_ir, decl),
            }
        }

        constructor_ir.terminar_con_retorno(None);
        let funcion = constructor_ir.construir_funcion(name_sym, TipoIr::Vacio, vec![]);
        self.simbolos = constructor_ir.simbolos.clone();

        let mut funciones = Vec::with_capacity(1 + funciones_usuario.len());
        funciones.push(funcion);
        funciones.extend(funciones_usuario);

        ProgramaIr {
            funciones,
            simbolos: self.simbolos.clone(),
            ast: if guardar_ast {
                Some(programa.clone())
            } else {
                None
            },
        }
    }

    /// IdxMemoria de una variable visible (local primero, luego global).
    fn mem_de_variable(&self, nombre: &str) -> Option<IdxMemoria> {
        self.mapa_variables
            .get(nombre)
            .copied()
            .or_else(|| self.mapa_globales.get(nombre).copied())
    }

    /// resuelve un nombre punteado `.b.c` a un valor: la variable raíz
    /// y un `FieldGet` por cada nivel.
    fn objeto_de_nombre(
        &mut self,
        constructor_ir: &mut ConstructorIr,
        nombre: &str,
    ) -> Option<IdValor> {
        let mut partes = nombre.split('.');
        let raiz = partes.next()?;
        let mut objeto = constructor_ir.emitir_carga(self.mem_de_variable(raiz)?);
        for campo in partes {
            let sym = constructor_ir.simbolos.internar(campo);
            objeto = constructor_ir.emitir_obtener_campo(objeto, sym);
        }
        Some(objeto)
    }

    /// Compila el cuerpo de un closure como función anónima con marco propio.
    ///
    /// El closure no captura el entorno (el runtime representa un closure como
    /// el nombre de su función, sin entorno): eso llega después, en la llamada.
    fn compilar_closure(
        &mut self,
        anfitrion: &mut ConstructorIr,
        parametros: &[Parametro],
        cuerpo: &[Declaracion],
    ) -> (FuncionSsa, Vec<String>) {
        let nombre = format!("__closure_{}", self.closure_counter);
        self.closure_counter += 1;

        // variables libres del cuerpo que son **locales** del ámbito
        // envolvente (los globales se siguen leyendo en tiempo de llamada). Se
        // capturan por valor en el momento de crear el closure.
        let capturadas = self.variables_libres_locales(parametros, cuerpo);

        // Marco propio: guardar y restaurar el del host.
        let vars_previas = std::mem::take(&mut self.mapa_variables);
        let tipos_previos = std::mem::take(&mut self.tipos_valor);
        let tipos_var_previos = std::mem::take(&mut self.tipos_var);
        let next_local_previo = self.next_local;
        let in_funcion_previo = self.in_funcion;
        self.next_local = IdxMemoria(0);

        let mut constructor_ir = ConstructorIr::nuevo();
        // La tabla del host es la fuente de verdad de los `IdSimboloIr`: el closure la
        // clona y el resultado se devuelve al host, para que los ids del nombre
        // del closure y de sus parámetros signifiquen lo mismo en ambos.
        constructor_ir.simbolos = anfitrion.simbolos.clone();
        let name_sym = constructor_ir.simbolos.internar(&nombre);
        let _entrada = constructor_ir.nuevo_bloque();

        // La firma es `(__entorno, p1, ..., pn)`: el entorno viaja como primer
        // argumento para que una llamada indirecta lo pase siempre.
        let entorno_sym = constructor_ir.simbolos.internar("__entorno");
        let mut params_ir = Vec::with_capacity(1 + parametros.len());
        params_ir.push((entorno_sym, TipoIr::Puntero));
        for (i, p) in parametros.iter().enumerate() {
            let mem = LOCAL_BASE + 1 + i;
            self.mapa_variables.insert(p.nombre.clone(), mem);
            let tipo = p
                .tipo
                .as_ref()
                .map(Self::tipo_a_ir)
                .unwrap_or(TipoIr::Puntero);
            params_ir.push((constructor_ir.simbolos.internar(&p.nombre), tipo));
        }
        self.next_local = IdxMemoria(1 + parametros.len());

        // Prólogo: cada capturada se materializa en un slot propio como
        // `entorno[k]`. `mem2reg` las convierte en valores SSA como al resto.
        for (k, capturada) in capturadas.iter().enumerate() {
            let mem = self.reservar_memoria(capturada);
            constructor_ir.emitir_reserva(mem);
            let entorno = constructor_ir.emitir_carga(LOCAL_BASE);
            let indice = constructor_ir.emitir_const_entero(k as i64);
            let valor = constructor_ir.emitir_obtener_elemento(entorno, indice);
            constructor_ir.emitir_guardado(mem, valor);
        }

        for decl in cuerpo {
            self.declaracion_a_ir(&mut constructor_ir, decl);
        }
        constructor_ir.terminar_con_retorno(None);
        let funcion = constructor_ir.construir_funcion(name_sym, TipoIr::Puntero, params_ir);
        anfitrion.simbolos = constructor_ir.simbolos.clone();
        self.simbolos = constructor_ir.simbolos.clone();

        self.mapa_variables = vars_previas;
        self.tipos_valor = tipos_previos;
        self.tipos_var = tipos_var_previos;
        self.next_local = next_local_previo;
        self.in_funcion = in_funcion_previo;
        (funcion, capturadas)
    }

    /// Nombres usados en `cuerpo` que no se declaran dentro (parámetros +
    /// locales) y que son variables **locales** del ámbito envolvente. Es la
    /// lista de variables que un closure captura por valor.
    fn variables_libres_locales(
        &self,
        parametros: &[Parametro],
        cuerpo: &[Declaracion],
    ) -> Vec<String> {
        let mut declaradas: HashSet<String> = parametros.iter().map(|p| p.nombre.clone()).collect();
        let mut usadas: HashSet<String> = HashSet::new();
        for d in cuerpo {
            forja_bytecode::GeneradorBytecode::extraer_ids_decl(d, &mut declaradas, &mut usadas);
        }
        let mut libres: Vec<String> = usadas
            .difference(&declaradas)
            .filter(|nombre| self.mapa_variables.contains_key(*nombre))
            .cloned()
            .collect();
        libres.sort();
        libres
    }

    /// Compila el cuerpo de un `hilo { ... }` como función anónima cuyos
    /// parámetros son las variables que captura del entorno.
    fn compilar_hilo(
        &mut self,
        anfitrion: &mut ConstructorIr,
        cuerpo: &[Declaracion],
    ) -> (FuncionSsa, Vec<String>) {
        // Capturadas = usadas - declaradas dentro del cuerpo (misma regla que
        // el backend AST, reutilizando su recorrido).
        let mut declaradas: HashSet<String> = HashSet::new();
        let mut usadas: HashSet<String> = HashSet::new();
        for d in cuerpo {
            forja_bytecode::GeneradorBytecode::extraer_ids_decl(d, &mut declaradas, &mut usadas);
        }
        let mut capturadas: Vec<String> = usadas.difference(&declaradas).cloned().collect();
        capturadas.sort();

        let nombre = format!("__hilo_{}", self.hilo_counter);
        self.hilo_counter += 1;

        let vars_previas = std::mem::take(&mut self.mapa_variables);
        let tipos_previos = std::mem::take(&mut self.tipos_valor);
        let tipos_var_previos = std::mem::take(&mut self.tipos_var);
        let next_local_previo = self.next_local;
        let in_funcion_previo = self.in_funcion;
        self.next_local = IdxMemoria(0);

        let mut constructor_ir = ConstructorIr::nuevo();
        constructor_ir.simbolos = anfitrion.simbolos.clone();
        let name_sym = constructor_ir.simbolos.internar(&nombre);
        let _entrada = constructor_ir.nuevo_bloque();

        let mut params_ir = Vec::with_capacity(capturadas.len());
        for (i, cap) in capturadas.iter().enumerate() {
            let mem = LOCAL_BASE + i;
            self.mapa_variables.insert(cap.clone(), mem);
            params_ir.push((constructor_ir.simbolos.internar(cap), TipoIr::Puntero));
        }
        self.next_local = IdxMemoria(capturadas.len());

        for d in cuerpo {
            self.declaracion_a_ir(&mut constructor_ir, d);
        }
        constructor_ir.terminar_con_retorno(None);
        let funcion = constructor_ir.construir_funcion(name_sym, TipoIr::Puntero, params_ir);
        anfitrion.simbolos = constructor_ir.simbolos.clone();
        self.simbolos = constructor_ir.simbolos.clone();

        self.mapa_variables = vars_previas;
        self.tipos_valor = tipos_previos;
        self.tipos_var = tipos_var_previos;
        self.next_local = next_local_previo;
        self.in_funcion = in_funcion_previo;
        (funcion, capturadas)
    }

    fn compilar_funcion(
        &mut self,
        nombre: &str,
        parametros: &[Parametro],
        tipo_retorno: Option<&Tipo>,
        cuerpo: &[Declaracion],
    ) -> FuncionSsa {
        self.in_funcion = true;
        self.mapa_variables.clear();
        // Los `IdValor` de cada cuerpo empiezan en 0: si no se limpia, un valor
        // de este cuerpo hereda el tipo estático que otro cuerpo anotó para el
        // mismo id (p. ej. `arr` tomado por mapa y `arr[i]` emitido como
        // `ObtenerValorDeMapa`, que devuelve nulo sobre un arreglo).
        self.tipos_valor.clear();
        self.reiniciar_tipos_de_variables();
        self.next_local = IdxMemoria(0);

        let mut constructor_ir = ConstructorIr::nuevo();
        constructor_ir.simbolos = self.simbolos.clone();
        let name_sym = constructor_ir.simbolos.internar(nombre);
        let _entrada = constructor_ir.nuevo_bloque();

        let mut params_ir = Vec::with_capacity(parametros.len());
        for (i, p) in parametros.iter().enumerate() {
            let mem = LOCAL_BASE + i;
            self.mapa_variables.insert(p.nombre.clone(), mem);
            let tipo = p
                .tipo
                .as_ref()
                .map(Self::tipo_a_ir)
                .unwrap_or(TipoIr::Puntero);
            params_ir.push((constructor_ir.simbolos.internar(&p.nombre), tipo));
        }
        self.next_local = IdxMemoria(parametros.len());

        for decl in cuerpo {
            self.declaracion_a_ir(&mut constructor_ir, decl);
        }
        constructor_ir.terminar_con_retorno(None);
        let ret = tipo_retorno.map(Self::tipo_a_ir).unwrap_or(TipoIr::Vacio);
        let funcion = constructor_ir.construir_funcion(name_sym, ret, params_ir);
        self.simbolos = constructor_ir.simbolos.clone();

        self.in_funcion = false;
        self.mapa_variables.clear();
        self.next_local = IdxMemoria(0);
        funcion
    }

    /// compila un método como función `Clase.metodo`, con `este` en el
    /// índice local 0 y los parámetros a continuación.
    fn compilar_metodo(&mut self, clase: &str, metodo: &Metodo) -> FuncionSsa {
        self.in_funcion = true;
        self.mapa_variables.clear();
        self.tipos_valor.clear();
        self.reiniciar_tipos_de_variables();
        self.next_local = IdxMemoria(0);

        let mut constructor_ir = ConstructorIr::nuevo();
        constructor_ir.simbolos = self.simbolos.clone();
        let nombre_metodo = if metodo.nombre.is_empty() {
            "nuevo"
        } else {
            &metodo.nombre
        };
        let nombre_completo = format!("{}.{}", clase, nombre_metodo);
        let name_sym = constructor_ir.simbolos.internar(&nombre_completo);
        let _entrada = constructor_ir.nuevo_bloque();

        self.mapa_variables.insert("self".to_string(), LOCAL_BASE);
        let mut params_ir = vec![(constructor_ir.simbolos.internar("self"), TipoIr::Puntero)];
        for (i, p) in metodo.parametros.iter().enumerate() {
            let mem = LOCAL_BASE + 1 + i;
            self.mapa_variables.insert(p.nombre.clone(), mem);
            let tipo = p
                .tipo
                .as_ref()
                .map(Self::tipo_a_ir)
                .unwrap_or(TipoIr::Puntero);
            params_ir.push((constructor_ir.simbolos.internar(&p.nombre), tipo));
        }
        self.next_local = IdxMemoria(1 + metodo.parametros.len());

        for decl in &metodo.cuerpo {
            self.declaracion_a_ir(&mut constructor_ir, decl);
        }
        constructor_ir.terminar_con_retorno(None);
        let ret = metodo
            .tipo_retorno
            .as_ref()
            .map(Self::tipo_a_ir)
            .unwrap_or(TipoIr::Vacio);
        let funcion = constructor_ir.construir_funcion(name_sym, ret, params_ir);
        self.simbolos = constructor_ir.simbolos.clone();

        self.in_funcion = false;
        self.mapa_variables.clear();
        self.next_local = IdxMemoria(0);
        funcion
    }
}

impl Default for ConstructorDesdeAst {
    fn default() -> Self {
        Self::nuevo()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsear_fuente(fuente: &str) -> Programa {
        let mut lexer = forja_syntax::lexer::Lexer::nuevo(fuente);
        let tokens = lexer.tokenize().unwrap();
        let mut parser = forja_syntax::parser::Parser::nuevo(tokens);
        parser.parsear().unwrap()
    }

    #[test]
    fn test_simple_programa() {
        let prog = parsear_fuente("variable a = 1\nescribir(a + 2)");
        let mut constructor_ir = ConstructorDesdeAst::nuevo();
        let ir = constructor_ir.programa_a_ir(&prog);
        assert!(constructor_ir.soportado);
        assert_eq!(ir.funciones.len(), 1);
        assert!(!ir.funciones[0].bloques.is_empty());
    }

    #[test]
    fn test_if_genera_bloques() {
        let prog =
            parsear_fuente("variable x = 1\nsi (x > 0) { escribir(1) } sino { escribir(0) }");
        let mut constructor_ir = ConstructorDesdeAst::nuevo();
        let ir = constructor_ir.programa_a_ir(&prog);
        assert!(constructor_ir.soportado);
        // entrada + then + else + merge
        assert!(ir.funciones[0].bloques.len() >= 3);
    }

    #[test]
    fn test_mientras_genera_bloques() {
        let prog = parsear_fuente("variable i = 0\nmientras (i < 3) { i = i + 1 }\nescribir(i)");
        let mut constructor_ir = ConstructorDesdeAst::nuevo();
        let ir = constructor_ir.programa_a_ir(&prog);
        assert!(constructor_ir.soportado);
        assert!(ir.funciones[0].bloques.len() >= 3);
    }

    #[test]
    fn test_funciones_de_usuario_soportadas() {
        let prog = parsear_fuente("funcion f() { retornar 1 }\nescribir(f())");
        let mut constructor_ir = ConstructorDesdeAst::nuevo();
        let ir = constructor_ir.programa_a_ir(&prog);
        assert!(constructor_ir.soportado, "las funciones ya están en el IR");
        assert_eq!(ir.funciones.len(), 2, "main + f");
        assert_eq!(ir.funciones[0].parametros.len(), 0);
        assert_eq!(ir.funciones[1].parametros.len(), 0);
    }

    #[test]
    fn el_tipo_estatico_no_se_filtra_entre_cuerpos() {
        // Cada cuerpo reinicia los `IdValor`. El mapa de `a` anota su id 2 como
        // `Mapa`; en `b` ese mismo id es la carga de `arr`. Sin aislamiento,
        // `arr[0]` se emite como `ObtenerValorDeMapa` (nulo sobre un arreglo)
        // en vez de `ObtenerElemento`.
        let prog = parsear_fuente(
            "funcion a() {\n    variable m = {\"a\": 1}\n    retornar m[\"a\"]\n}\nfuncion b(arr) {\n    variable z = 0\n    retornar arr[0]\n}\nescribir(b([7]))",
        );
        let mut constructor_ir = ConstructorDesdeAst::nuevo();
        let ir = constructor_ir.programa_a_ir(&prog);
        assert!(constructor_ir.soportado);
        let b = ir
            .funciones
            .iter()
            .find(|f| ir.simbolos.nombre_de(f.nombre) == "b")
            .expect("función b en el IR");
        let mapa_gets = b
            .bloques
            .iter()
            .flat_map(|bl| &bl.instrucciones)
            .filter(|i| matches!(i, Instruccion::ObtenerValorDeMapa(..)))
            .count();
        assert_eq!(
            mapa_gets, 0,
            "un arreglo no debe compilarse como acceso a mapa"
        );
    }

    #[test]
    fn el_tipo_por_nombre_no_se_filtra_entre_cuerpos() {
        // `a` declara `m` como mapa; en `c` el mismo nombre es un parámetro
        // arreglo. El tipo por nombre no debe cruzar de un cuerpo a otro.
        let prog = parsear_fuente(
            "funcion a() {
    variable m = {\"a\": 1}
    retornar m[\"a\"]
}
funcion c(m) {
    retornar m[0]
}
escribir(c([7]))",
        );
        let mut constructor_ir = ConstructorDesdeAst::nuevo();
        let ir = constructor_ir.programa_a_ir(&prog);
        assert!(constructor_ir.soportado);
        let c = ir
            .funciones
            .iter()
            .find(|f| ir.simbolos.nombre_de(f.nombre) == "c")
            .expect("función c en el IR");
        let mapa_gets = c
            .bloques
            .iter()
            .flat_map(|bl| &bl.instrucciones)
            .filter(|i| matches!(i, Instruccion::ObtenerValorDeMapa(..)))
            .count();
        assert_eq!(
            mapa_gets, 0,
            "un arreglo no debe compilarse como acceso a mapa"
        );
    }
}
