use crate::ast::*;
use crate::error::{ErrorForja, ErrorTipo};
use std::collections::HashMap;

/// Profundidad máxima de recursión para la transpilación.
/// Previene stack overflow al recorrer ASTs con expresiones muy anidadas.
const MAX_AST_PROFUNDIDAD: u32 = 10000;

/// Analiza si una variable es realmente mutable (se reasigna) dentro de un conjunto de declaraciones.
/// Busca declaraciones `Asignacion` o `AsignacionIndex` que modifiquen la variable,
/// respetando límites de ámbito (no cruza fronteras de función).
fn es_variable_mutable(nombre: &str, declaraciones: &[Declaracion], _ambito_actual: usize) -> bool {
    for decl in declaraciones {
        match decl {
            Declaracion::Asignacion { nombre: var, .. } if var == nombre => return true,
            Declaracion::AsignacionIndex { nombre: var, .. } if var == nombre => return true,
            // Buscar en ámbitos anidados (bloques si, mientras, para, repetir)
            Declaracion::Si {
                bloque_verdadero,
                bloque_falso,
                ..
            } => {
                if es_variable_mutable(nombre, bloque_verdadero, _ambito_actual + 1) {
                    return true;
                }
                if let Some(bf) = bloque_falso {
                    if es_variable_mutable(nombre, bf, _ambito_actual + 1) {
                        return true;
                    }
                }
            }
            Declaracion::Mientras { bloque, .. } => {
                if es_variable_mutable(nombre, bloque, _ambito_actual + 1) {
                    return true;
                }
            }
            Declaracion::Cuando { cuerpo, .. } => {
                if es_variable_mutable(nombre, cuerpo, _ambito_actual + 1) {
                    return true;
                }
            }
            Declaracion::Para {
                bloque, incremento, ..
            } => {
                // El incremento del bucle `para` también es una asignación
                if let Some(inc) = incremento {
                    if es_variable_mutable(nombre, &[inc.as_ref().clone()], _ambito_actual + 1) {
                        return true;
                    }
                }
                if es_variable_mutable(nombre, bloque, _ambito_actual + 1) {
                    return true;
                }
            }
            Declaracion::Repetir { bloque, .. } => {
                if es_variable_mutable(nombre, bloque, _ambito_actual + 1) {
                    return true;
                }
            }
            // No cruzar fronteras de función: las funciones tienen su propio ámbito
            Declaracion::Funcion { .. } => {}
            _ => {}
        }
    }
    false
}

fn existe_variable_resultado(declaraciones: &[Declaracion]) -> bool {
    for decl in declaraciones {
        match decl {
            Declaracion::Variable { nombre, .. } if nombre == "resultado" => return true,
            Declaracion::Si {
                bloque_verdadero,
                bloque_falso,
                ..
            } => {
                if existe_variable_resultado(bloque_verdadero) {
                    return true;
                }
                if let Some(bf) = bloque_falso {
                    if existe_variable_resultado(bf) {
                        return true;
                    }
                }
            }
            Declaracion::Mientras { bloque, .. } => {
                if existe_variable_resultado(bloque) {
                    return true;
                }
            }
            Declaracion::Cuando { cuerpo, .. } => {
                if existe_variable_resultado(cuerpo) {
                    return true;
                }
            }
            Declaracion::Para { bloque, .. } => {
                if existe_variable_resultado(bloque) {
                    return true;
                }
            }
            Declaracion::Repetir { bloque, .. } if existe_variable_resultado(bloque) => {
                return true;
            }
            _ => {}
        }
    }
    false
}

/// Generador de código Rust a partir del AST de Forja
pub struct Transpiler {
    salida: String,
    sangria_level: usize,
    #[allow(dead_code)]
    errores: Vec<ErrorForja>,
    /// Conteo de variables temporales para el bucle `para`
    temporal_counter: usize,
    /// Si es true, no genera el fn main() automático
    pub saltar_principal: bool,
    /// Clases declaradas (para generar impls)
    clases: HashMap<String, ClaseInformacion>,
    /// Declaraciones globales del programa (para análisis de mutabilidad)
    declaraciones_globales: Vec<Declaracion>,
    /// Nombres de funciones externas (FFI)
    funciones_externas: Vec<String>,
    /// Postcondiciones de la función actual (para transformar retornar)
    postcondiciones_actuales: Vec<Contrato>,
    /// Si la función actual tiene postcondiciones activas
    modo_postcondiciones: bool,
    /// Si la función/método actual tiene un parámetro o variable local "resultado"
    tiene_resultado_var: bool,
    /// Profundidad actual de recursión al transpilar expresiones.
    /// Previene stack overflow en ASTs con expresiones muy anidadas.
    profundidad_expresion: u32,
}

struct ClaseInformacion {
    #[allow(dead_code)]
    campos: Vec<(String, String)>, // (nombre_campo, tipo)
    #[allow(dead_code)]
    metodos: Vec<String>, // nombres de métodos
    /// Mapa campo -> tipo inferido desde constructor
    tipos_campos: HashMap<String, String>,
    /// Invariantes de clase (Design by Contract)
    invariantes: Vec<Contrato>,
}

/// Determina si una expresión hija necesita paréntesis según el operador padre.
/// Las reglas de precedencia (de menor a mayor) son:
///   Nivel 1: O (or lógico)
///   Nivel 2: Y (and lógico)
///   Nivel 3: Igual, Distinto
///   Nivel 4: Mayor, Menor, MayorIgual, MenorIgual
///   Nivel 5: Suma, Resta
///   Nivel 6: Multiplicacion, Division, Modulo
///   Nivel 7: Unario/primario
fn necesita_parentesis(expr: &Expresion, op_padre: &Operador) -> bool {
    let prec_hijo = match expr {
        Expresion::Binaria { operador, .. } => match operador {
            Operador::O => 1,
            Operador::Y => 2,
            Operador::IgualIgual | Operador::Diferente => 3,
            Operador::Mayor | Operador::Menor | Operador::MayorIgual | Operador::MenorIgual => 4,
            Operador::Suma | Operador::Resta => 5,
            Operador::Multiplicacion | Operador::Division | Operador::Modulo => 6,
        },
        _ => 7, // Unario/primario: máxima precedencia
    };
    let prec_padre = match op_padre {
        Operador::O => 1,
        Operador::Y => 2,
        Operador::IgualIgual | Operador::Diferente => 3,
        Operador::Mayor | Operador::Menor | Operador::MayorIgual | Operador::MenorIgual => 4,
        Operador::Suma | Operador::Resta => 5,
        Operador::Multiplicacion | Operador::Division | Operador::Modulo => 6,
    };
    // El hijo necesita paréntesis si tiene menor precedencia que el padre
    prec_hijo < prec_padre
}

impl Default for Transpiler {
    fn default() -> Self {
        Self::nuevo()
    }
}

impl Transpiler {
    pub fn nuevo() -> Self {
        Transpiler {
            salida: String::new(),
            sangria_level: 0,
            errores: Vec::new(),
            temporal_counter: 0,
            clases: HashMap::new(),
            declaraciones_globales: Vec::new(),
            funciones_externas: Vec::new(),
            saltar_principal: false,
            postcondiciones_actuales: Vec::new(),
            modo_postcondiciones: false,
            tiene_resultado_var: false,
            profundidad_expresion: 0,
        }
    }

    fn inferir_tipo_expresion(&self, expr: &Expresion) -> String {
        match expr {
            Expresion::LiteralNumero(_) => "i64".to_string(),
            Expresion::LiteralDecimal(_) => "f64".to_string(),
            Expresion::LiteralTexto(_) => "String".to_string(),
            Expresion::LiteralBooleano(_) => "bool".to_string(),
            Expresion::Arreglo(_) => "Vec<serde_json::Value>".to_string(),
            Expresion::Mapa(_) => "HashMap<String, serde_json::Value>".to_string(),
            Expresion::LiteralNulo => "serde_json::Value".to_string(),
            _ => "String".to_string(),
        }
    }

    /// Verifica si un nombre es una variable global
    /// Exporta un programa Forja a código Rust (opcional, Forja ya ejecuta directo con VM)
    pub fn transpilar(&mut self, programa: &Programa) -> Result<String, Vec<ErrorForja>> {
        // Almacenar declaraciones globales para análisis de mutabilidad
        self.declaraciones_globales = programa.declaraciones.clone();

        // Primera pasada: recolectar clases
        self.recolectar_clases(&programa.declaraciones);

        // Segunda pasada: generar código
        self.emitir_linea(
            "// Código exportado desde Forja (fa) — https://github.com/forja-lang/forja",
        );
        self.emitir_linea(
            "// Podés ejecutarlo directo con 'forja ejecutar' sin necesidad de compilar Rust",
        );
        self.emitir_linea("");

        // Detectar si hay concurrencia para añadir imports
        let tiene_concurrencia = self.detectar_concurrencia(&programa.declaraciones);
        if tiene_concurrencia {
            self.emitir_linea("use std::thread;");
            self.emitir_linea("use std::sync::mpsc;");
            self.emitir_linea("");
        }

        // Recolectar funciones externas
        self.funciones_externas = programa
            .declaraciones
            .iter()
            .filter(|d| matches!(d, Declaracion::Funcion { externa: true, .. }))
            .filter_map(|d| {
                if let Declaracion::Funcion { nombre, .. } = d {
                    Some(nombre.clone())
                } else {
                    None
                }
            })
            .collect();

        // Generar bloque extern "C" para funciones externas
        if !self.funciones_externas.is_empty() {
            self.emitir_linea("extern \"C\" {");
            self.sangria();
            for decl in &programa.declaraciones {
                if let Declaracion::Funcion {
                    nombre,
                    parametros,
                    tipo_retorno,
                    externa: true,
                    ..
                } = decl
                {
                    let params_str: Vec<String> = parametros
                        .iter()
                        .map(|p| {
                            format!(
                                "{}: {}",
                                p.nombre,
                                self.tipo_a_rust(p.tipo.as_ref().unwrap_or(&Tipo::Entero))
                            )
                        })
                        .collect();
                    let ret = tipo_retorno
                        .as_ref()
                        .map(|t| self.tipo_a_rust(t))
                        .unwrap_or_else(|| "()".to_string());
                    self.emitir_linea(&format!(
                        "fn {}({}) -> {};",
                        nombre,
                        params_str.join(", "),
                        ret
                    ));
                }
            }
            self.dedent();
            self.emitir_linea("}");
            self.emitir_linea("");
        }

        // Detectar si hay función main o clases para generar el fn main()
        let tiene_principal = programa
            .declaraciones
            .iter()
            .any(|d| matches!(d, Declaracion::Funcion { nombre, .. } if nombre == "main"));
        let _tiene_clases = !self.clases.is_empty();

        // Generar clases como struct + impl
        self.generar_clases(&programa.declaraciones);

        // Generar funciones globales (saltar externas ya declaradas)
        for decl in &programa.declaraciones {
            match decl {
                Declaracion::Funcion { externa: true, .. } => {} // ya declaradas en extern "C"
                Declaracion::Funcion { .. } => {
                    self.transpilar_declaracion(decl);
                    self.emitir_linea("");
                }
                _ => {}
            }
        }

        // Generar rasgos e implementaciones después de las funciones
        for decl in &programa.declaraciones {
            match decl {
                Declaracion::Rasgo { .. } | Declaracion::Implementacion { .. } => {
                    self.transpilar_declaracion(decl);
                    self.emitir_linea("");
                }
                _ => {}
            }
        }

        // Generar main con código global
        if !tiene_principal && !self.saltar_principal {
            self.emitir_linea("fn main() {");
            self.sangria();

            for decl in &programa.declaraciones {
                match decl {
                    Declaracion::Funcion { .. } | Declaracion::Clase { .. } => {}
                    _ => {
                        self.transpilar_declaracion(decl);
                    }
                }
            }

            self.dedent();
            self.emitir_linea("}");
        }

        Ok(self.salida.clone())
    }

    fn es_funcion_externa(&self, nombre: &str) -> bool {
        self.funciones_externas.contains(&nombre.to_string())
    }

    fn detectar_concurrencia(&self, declaraciones: &[Declaracion]) -> bool {
        for decl in declaraciones {
            match decl {
                Declaracion::Expresion(Expresion::Seleccionar { .. }) => return true,
                Declaracion::Expresion(Expresion::Hilo { .. }) => return true,
                Declaracion::Expresion(Expresion::CanalNuevo(_)) => return true,
                Declaracion::Variable {
                    valor: Some(val), ..
                } => {
                    if self.expr_tiene_concurrencia(val) {
                        return true;
                    }
                }
                Declaracion::AsignacionMultiple { valor, .. } => {
                    if self.expr_tiene_concurrencia(valor) {
                        return true;
                    }
                }
                Declaracion::LlamadaFuncion { nombre, .. } => {
                    if nombre.contains("enviar")
                        || nombre.contains("recibir")
                        || nombre.contains("unir")
                    {
                        return true;
                    }
                }
                Declaracion::Si {
                    bloque_verdadero,
                    bloque_falso,
                    ..
                } => {
                    if self.detectar_concurrencia(bloque_verdadero) {
                        return true;
                    }
                    if let Some(bf) = bloque_falso {
                        if self.detectar_concurrencia(bf) {
                            return true;
                        }
                    }
                }
                Declaracion::Mientras { bloque, .. } => {
                    if self.detectar_concurrencia(bloque) {
                        return true;
                    }
                }
                Declaracion::Cuando { cuerpo, .. } => {
                    if self.detectar_concurrencia(cuerpo) {
                        return true;
                    }
                }
                Declaracion::Para { bloque, .. } => {
                    if self.detectar_concurrencia(bloque) {
                        return true;
                    }
                }
                Declaracion::Repetir { bloque, .. } => {
                    if self.detectar_concurrencia(bloque) {
                        return true;
                    }
                }
                Declaracion::Funcion { cuerpo, .. } if self.detectar_concurrencia(cuerpo) => {
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    fn expr_tiene_concurrencia(&self, expr: &Expresion) -> bool {
        match expr {
            Expresion::Seleccionar { .. } => true,
            Expresion::Hilo { .. } => true,
            Expresion::CanalNuevo(_) => true,
            Expresion::LlamadaFuncion { nombre, .. } => {
                nombre.contains("enviar") || nombre.contains("recibir") || nombre.contains("unir")
            }
            _ => false,
        }
    }

    fn recolectar_clases(&mut self, declaraciones: &[Declaracion]) {
        for decl in declaraciones {
            if let Declaracion::Clase {
                nombre,
                campos,
                metodos,
                invariantes,
                ..
            } = decl
            {
                let mut tipos_campos: HashMap<String, String> = HashMap::new();

                // Escanear constructores para inferir tipos de campos
                for metodo in metodos {
                    if metodo.nombre == "nuevo" {
                        for decl_cuerpo in &metodo.cuerpo {
                            // este.campo = expr → inferir tipo
                            if let Some((campo, valor)) = Self::asignacion_a_este(decl_cuerpo) {
                                let tipo_inferido =
                                    self.inferir_tipo_expr(valor, &metodo.parametros);
                                tipos_campos.insert(campo, tipo_inferido);
                            }
                        }
                    }
                }

                let campos_informacion: Vec<(String, String)> = campos
                    .iter()
                    .map(|c| {
                        let tipo = tipos_campos
                            .get(&c.nombre)
                            .cloned()
                            .unwrap_or_else(|| "String".to_string());
                        (c.nombre.clone(), tipo)
                    })
                    .collect();

                let metodos_informacion: Vec<String> =
                    metodos.iter().map(|m| m.nombre.clone()).collect();

                self.clases.insert(
                    nombre.clone(),
                    ClaseInformacion {
                        campos: campos_informacion,
                        metodos: metodos_informacion,
                        tipos_campos,
                        invariantes: invariantes.clone(),
                    },
                );
            }
        }
    }

    /// Infiere el tipo Rust de una expresión usada como valor de campo
    fn inferir_tipo_expr(&self, expr: &Expresion, params: &[Parametro]) -> String {
        match expr {
            Expresion::LiteralNumero(_) => "i64".to_string(),
            Expresion::LiteralDecimal(_) => "f64".to_string(),
            Expresion::LiteralTexto(_) => "String".to_string(),
            Expresion::LiteralBooleano(_) => "bool".to_string(),
            Expresion::LiteralExacto(_, _) => "f64".to_string(),
            Expresion::LiteralNulo => "()".to_string(),
            Expresion::Identificador { nombre, .. } => {
                // Buscar si el identificador es un parámetro con tipo conocido
                for p in params {
                    if p.nombre == *nombre {
                        if let Some(ref tipo) = p.tipo {
                            return match tipo {
                                Tipo::Entero => "i64".to_string(),
                                Tipo::Decimal => "f64".to_string(),
                                Tipo::Texto => {
                                    if p.prestado {
                                        "&str".to_string()
                                    } else {
                                        "String".to_string()
                                    }
                                }
                                Tipo::Booleano => "bool".to_string(),
                                Tipo::Nulo => "()".to_string(),
                                Tipo::Exacto => "f64".to_string(),
                                Tipo::Clase(n) => n.clone(),
                                Tipo::Arreglo(t) => format!("Vec<{}>", self.tipo_a_rust(t)),
                                Tipo::Funcion(_, _) => "fn".to_string(),
                                Tipo::Resultado(_, _) => "Result<...>".to_string(),
                                Tipo::Opcion(_) => "Option<...>".to_string(),
                                Tipo::RasgoObjeto(n) => format!("Box<dyn {}>", n),
                                Tipo::Parametro(n) => n.clone(),
                            };
                        }
                    }
                }
                // Si es un literal conocido (verdadero/falso)
                match nombre.as_str() {
                    "verdadero" | "falso" => "bool".to_string(),
                    _ => "String".to_string(), // default
                }
            }
            Expresion::Binaria { izquierda, .. } => {
                // Para expresiones como a + b, inferir del lado izquierdo
                self.inferir_tipo_expr(izquierda, params)
            }
            Expresion::Unaria { expr: e, .. } => self.inferir_tipo_expr(e, params),
            _ => "String".to_string(),
        }
    }

    /// `este.campo = valor` como `(campo, valor)`.
    ///
    /// El parser emite estas asignaciones como
    /// `Declaracion::Expresion(Expresion::AsignacionCampo { .. })`; la variante
    /// `AsignacionMiembro` quedó vieja y no la produce nadie, pero se acepta por las
    /// dudas. Sin esto el constructor se generaba con `Clase { }` vacío y Rust
    /// fallaba con «missing fields in initializer».
    fn asignacion_a_este<'a>(decl: &'a Declaracion) -> Option<(String, &'a Expresion)> {
        let es_este = |objeto: &Expresion| matches!(objeto, Expresion::Identificador { nombre, .. } if nombre == "este" || nombre == "self");
        match decl {
            Declaracion::Expresion(Expresion::AsignacionCampo {
                objeto,
                campo,
                valor,
            }) if es_este(objeto) => Some((campo.clone(), valor)),
            Declaracion::AsignacionMiembro {
                objeto,
                miembro,
                valor,
                ..
            } if es_este(objeto) => Some((miembro.clone(), valor)),
            _ => None,
        }
    }

    fn generar_clases(&mut self, declaraciones: &[Declaracion]) {
        for decl in declaraciones {
            if let Declaracion::Clase {
                nombre,
                parametros_tipo,
                campos,
                metodos,
                atributos,
                ..
            } = decl
            {
                // Generar parámetros genéricos si existen
                let gen_params_str = if parametros_tipo.is_empty() {
                    String::new()
                } else {
                    let gen_names: Vec<String> =
                        parametros_tipo.iter().map(|p| p.nombre.clone()).collect();
                    format!("<{}>", gen_names.join(", "))
                };

                // Generar #[derive(...)] desde @derive(Mostrar, Igual, ...)
                self.emitir_derive_from_atributos(atributos);

                // Generar struct
                self.emitir_linea("#[derive(Debug)]");
                self.emitir_linea(&format!("struct {}{} {{", nombre, gen_params_str));
                self.sangria();

                for campo in campos {
                    if campo.nombre.is_empty() || campo.nombre == ":" {
                        self.errores.push(ErrorForja::nuevo(
                            ErrorTipo::ErrorSemantico,
                            0,
                            0,
                            &format!("Campo de clase sin nombre válido en '{}'.", nombre),
                            "Revisa la sintaxis de los campos: cada campo debe tener un nombre.",
                        ));
                        continue;
                    }
                    let tipo = self.inferir_tipo_campo(campo);
                    self.emitir_linea(&format!("{}: {},", campo.nombre, tipo));
                }

                // Si no hay campos, agregar un placeholder
                if campos.is_empty() {
                    self.emitir_linea("// Campos de la clase");
                }

                self.dedent();
                self.emitir_linea("}");
                self.emitir_linea("");

                // Generar impl con genéricos
                if parametros_tipo.is_empty() {
                    self.emitir_linea(&format!("impl {} {{", nombre));
                } else {
                    let gen_names: Vec<String> =
                        parametros_tipo.iter().map(|p| p.nombre.clone()).collect();
                    let gen_params = format!("<{}>", gen_names.join(", "));
                    self.emitir_linea(&format!("impl{} {}{} {{", gen_params, nombre, gen_params));
                }
                self.sangria();

                for metodo in metodos {
                    self.generar_metodo(metodo, nombre);
                    self.emitir_linea("");
                }

                self.dedent();
                self.emitir_linea("}");
                self.emitir_linea("");
            }
        }
    }

    fn inferir_tipo_campo(&self, campo: &VariableClase) -> String {
        // El tipo declarado manda: `codigo: Entero` es `i64`, no `String`. Antes
        // se ignoraba y todo caía al fallback.
        if let Some(ref tipo) = campo.tipo {
            return self.tipo_a_rust(tipo);
        }
        // Sin tipo declarado: el inferido desde el constructor (recolectar_clases)
        for informacion in self.clases.values() {
            if let Some(tipo) = informacion.tipos_campos.get(&campo.nombre) {
                return tipo.clone();
            }
        }
        // Fallback: String
        "String".to_string()
    }

    fn generar_metodo(&mut self, metodo: &Metodo, nombre_clase: &str) {
        if metodo.nombre == "nuevo" {
            // Constructor: fn nuevo(...) -> Self
            let params: Vec<String> = metodo
                .parametros
                .iter()
                .map(|p| {
                    let mut param_str = String::new();
                    if p.prestado {
                        param_str.push('&');
                    }
                    if p.mutable {
                        param_str.push_str("mut ");
                    }
                    param_str.push_str(&p.nombre);
                    param_str.push_str(": ");
                    param_str.push_str(&self.inferir_tipo_parametro(p));
                    param_str
                })
                .collect();

            self.emitir_linea(&format!("fn nuevo({}) -> Self {{", params.join(", ")));
            self.sangria();

            // Generar inicialización de campos basada en el cuerpo del constructor
            // Busca patrones: este.campo = param → Self { campo: param }
            let campos_inicializar: Vec<(String, String)> = metodo
                .cuerpo
                .iter()
                .filter_map(|decl| {
                    let (campo, valor) = Self::asignacion_a_este(decl)?;
                    // El valor puede ser un identificador (param) o una expresión
                    let val_str = match valor {
                        Expresion::Identificador { nombre: id, .. } => id.clone(),
                        other => self.transpilar_expresion(other),
                    };
                    Some((campo, val_str))
                })
                .collect();

            if campos_inicializar.is_empty() {
                self.emitir_linea(&format!("{} {{ }}", nombre_clase));
            } else {
                self.emitir_linea(&format!("{} {{", nombre_clase));
                self.sangria();
                for (campo, valor) in &campos_inicializar {
                    self.emitir_linea(&format!("{}: {},", campo, valor));
                }
                self.dedent();
                self.emitir_linea("}");
            }

            self.dedent();
            self.emitir_linea("}");
        } else {
            // Método normal: fn nombre(&self, ...)
            let params: Vec<String> = metodo
                .parametros
                .iter()
                .map(|p| {
                    let mut param_str = String::new();
                    if p.prestado {
                        param_str.push('&');
                    }
                    if p.mutable {
                        param_str.push_str("mut ");
                    }
                    param_str.push_str(&p.nombre);
                    param_str.push_str(": ");
                    param_str.push_str(&self.inferir_tipo_parametro(p));
                    param_str
                })
                .collect();

            let mut sig = format!("fn {}(", metodo.nombre);

            // Verificar si el primer parámetro ya es self
            let tiene_self = metodo
                .parametros
                .first()
                .is_some_and(|p| p.nombre == "self");
            if !tiene_self {
                sig.push_str("&self");
                if !params.is_empty() {
                    sig.push_str(", ");
                }
            }

            sig.push_str(&params.join(", "));
            sig.push(')');

            // Tipo de retorno opcional explícito
            if let Some(ref t) = metodo.tipo_retorno {
                sig.push_str(&format!(" -> {}", self.tipo_a_rust(t)));
            }

            sig.push_str(" {");

            self.emitir_linea(&sig);
            self.sangria();

            // ─── Invariantes de clase (al inicio del método) ─────────
            let invariantes = self
                .clases
                .get(nombre_clase)
                .map(|informacion| informacion.invariantes.clone())
                .unwrap_or_default();
            if !invariantes.is_empty() {
                self.emitir_linea("// ═══ Invariantes ═══");
                for c in &invariantes {
                    let cond = self.transpilar_expresion(&c.condicion);
                    let mensaje = c
                        .mensaje
                        .clone()
                        .unwrap_or_else(|| "Invariante falló".to_string());
                    self.emitir_linea(&format!("debug_assert!({}, \"{}\");", cond, mensaje));
                }
            }

            // ─── Precondiciones del método ───────────────────────────
            if !metodo.precondiciones.is_empty() {
                self.emitir_linea("// ═══ Precondiciones ═══");
                for c in &metodo.precondiciones {
                    let cond = self.transpilar_expresion(&c.condicion);
                    let mensaje = c
                        .mensaje
                        .clone()
                        .unwrap_or_else(|| "Precondición falló".to_string());
                    self.emitir_linea(&format!("debug_assert!({}, \"{}\");", cond, mensaje));
                }
            }

            // ─── Snapshots para anterior() en postcondiciones ─────────
            let mut vars_anterior: Vec<String> = Vec::new();
            for c in &metodo.postcondiciones {
                self.recolectar_vars_anterior(&c.condicion, &mut vars_anterior);
            }
            for var in &vars_anterior {
                self.emitir_linea(&format!("let _anterior_{} = {}.clone();", var, var));
            }

            // ─── Guardar estado de postcondiciones ────────────────────
            let anterior_postcondiciones = std::mem::take(&mut self.postcondiciones_actuales);
            let anterior_modo = self.modo_postcondiciones;
            if !metodo.postcondiciones.is_empty() {
                self.postcondiciones_actuales = metodo.postcondiciones.clone();
                self.modo_postcondiciones = true;
            }
            let anterior_tiene_resultado = self.tiene_resultado_var;
            self.tiene_resultado_var = metodo.parametros.iter().any(|p| p.nombre == "resultado")
                || existe_variable_resultado(&metodo.cuerpo);

            for decl in &metodo.cuerpo {
                self.transpilar_declaracion(decl);
            }

            self.tiene_resultado_var = anterior_tiene_resultado;

            // ─── Invariantes al final del método ──────────────────────
            if !invariantes.is_empty() {
                self.emitir_linea("// ═══ Invariantes ═══");
                for c in &invariantes {
                    let cond = self.transpilar_expresion(&c.condicion);
                    let mensaje = c
                        .mensaje
                        .clone()
                        .unwrap_or_else(|| "Invariante falló".to_string());
                    self.emitir_linea(&format!("debug_assert!({}, \"{}\");", cond, mensaje));
                }
            }

            // Restaurar estado de postcondiciones
            self.postcondiciones_actuales = anterior_postcondiciones;
            self.modo_postcondiciones = anterior_modo;

            self.dedent();
            self.emitir_linea("}");
        }
    }

    /// Infiere el tipo Rust de un parámetro, analizando cómo se usa en el cuerpo de la función.
    /// Si tiene anotación explícita de tipo, la usa. Si no, infiere por contexto.
    fn inferir_tipo_parametro(&self, param: &Parametro) -> String {
        if let Some(ref tipo) = param.tipo {
            return match tipo {
                Tipo::Entero => "i64".to_string(),
                Tipo::Decimal => "f64".to_string(),
                Tipo::Texto => {
                    if param.prestado {
                        "&str".to_string()
                    } else {
                        "String".to_string()
                    }
                }
                Tipo::Booleano => "bool".to_string(),
                Tipo::Nulo => "()".to_string(),
                Tipo::Exacto => "f64".to_string(),
                Tipo::Clase(nombre) => nombre.clone(),
                Tipo::Arreglo(_) => "Vec<...>".to_string(),
                Tipo::Funcion(_, _) => "fn".to_string(),
                Tipo::Resultado(_, _) => "Result<...>".to_string(),
                Tipo::Opcion(_) => "Option<...>".to_string(),
                Tipo::RasgoObjeto(nombre) => format!("Box<dyn {}>", nombre),
                Tipo::Parametro(nombre) => nombre.clone(),
            };
        }

        if param.prestado {
            return "&str".to_string();
        }

        // Si no hay tipo explícito, usar i64 por defecto (es el caso más común
        // en programas educativos: parámetros numéricos sin anotación)
        "i64".to_string()
    }

    /// Escanea el cuerpo de una función para inferir tipos de parámetros no anotados.
    /// Retorna un mapa: nombre_del_parametro -> tipo_rust_inferido
    /// Infiere el tipo de retorno de una función analizando su cuerpo.
    /// Retorna Some(Tipo) si encuentra una declaración `retornar` con valor.
    fn inferir_tipo_retorno(&self, cuerpo: &[Declaracion]) -> Option<Tipo> {
        for decl in cuerpo {
            if let Declaracion::Retornar {
                valor: Some(val), ..
            } = decl
            {
                // Inferir tipo del valor retornado
                let tipo = match val {
                    Expresion::LiteralNumero(_) => Some(Tipo::Entero),
                    Expresion::LiteralDecimal(_) => Some(Tipo::Decimal),
                    Expresion::LiteralTexto(_) => Some(Tipo::Texto),
                    Expresion::LiteralBooleano(_) => Some(Tipo::Booleano),
                    Expresion::LiteralNulo => Some(Tipo::Nulo),
                    Expresion::Identificador { nombre, .. } => {
                        // Buscar si la variable tiene tipo conocido
                        match nombre.as_str() {
                            "verdadero" | "falso" => Some(Tipo::Booleano),
                            _ => Some(Tipo::Entero), // asumir Entero por defecto
                        }
                    }
                    Expresion::Binaria { izquierda, .. } => {
                        // Inferir del lado izquierdo de la operación
                        if let Expresion::LiteralDecimal(_) = izquierda.as_ref() {
                            Some(Tipo::Decimal)
                        } else {
                            Some(Tipo::Entero)
                        }
                    }
                    _ => Some(Tipo::Entero), // default
                };
                return tipo;
            }
            // Buscar recursivamente en bloques
            if let Declaracion::Si {
                bloque_verdadero,
                bloque_falso,
                ..
            } = decl
            {
                if let Some(t) = self.inferir_tipo_retorno(bloque_verdadero) {
                    return Some(t);
                }
                if let Some(bf) = bloque_falso {
                    if let Some(t) = self.inferir_tipo_retorno(bf) {
                        return Some(t);
                    }
                }
            }
            if let Declaracion::Mientras { bloque, .. } = decl {
                if let Some(t) = self.inferir_tipo_retorno(bloque) {
                    return Some(t);
                }
            }
            if let Declaracion::Cuando { cuerpo, .. } = decl {
                if let Some(t) = self.inferir_tipo_retorno(cuerpo) {
                    return Some(t);
                }
            }
        }
        None
    }

    /// Escanea el cuerpo de una función para inferir tipos de parámetros no anotados.
    /// Retorna un mapa: nombre_del_parametro -> tipo_rust_inferido
    fn inferir_tipos_desde_cuerpo(
        &self,
        cuerpo: &[Declaracion],
        params: &[Parametro],
    ) -> std::collections::HashMap<String, String> {
        let mut tipos: std::collections::HashMap<String, String> = std::collections::HashMap::new();

        // Inicializar con i64 por defecto para parámetros sin tipo
        for p in params {
            if p.tipo.is_none() && !tipos.contains_key(&p.nombre) {
                tipos.insert(p.nombre.clone(), "i64".to_string());
            }
        }

        for decl in cuerpo {
            self.analizar_declaracion_para_tipos(decl, &mut tipos);
        }

        tipos
    }

    fn analizar_declaracion_para_tipos(
        &self,
        decl: &Declaracion,
        tipos: &mut std::collections::HashMap<String, String>,
    ) {
        match decl {
            Declaracion::Variable {
                valor: Some(val), ..
            } => {
                self.analizar_expr_para_tipos(val, tipos);
            }
            Declaracion::Asignacion { valor, .. } => {
                self.analizar_expr_para_tipos(valor, tipos);
            }
            Declaracion::Si {
                condicion,
                bloque_verdadero,
                bloque_falso,
            } => {
                self.analizar_expr_para_tipos(condicion, tipos);
                for d in bloque_verdadero {
                    self.analizar_declaracion_para_tipos(d, tipos);
                }
                if let Some(bf) = bloque_falso {
                    for d in bf {
                        self.analizar_declaracion_para_tipos(d, tipos);
                    }
                }
            }
            Declaracion::Mientras { condicion, bloque } => {
                self.analizar_expr_para_tipos(condicion, tipos);
                for d in bloque {
                    self.analizar_declaracion_para_tipos(d, tipos);
                }
            }
            Declaracion::Cuando {
                condicion, cuerpo, ..
            } => {
                self.analizar_expr_para_tipos(condicion, tipos);
                for d in cuerpo {
                    self.analizar_declaracion_para_tipos(d, tipos);
                }
            }
            Declaracion::Para {
                inicializacion,
                condicion,
                incremento,
                bloque,
            } => {
                if let Some(init) = inicializacion {
                    self.analizar_declaracion_para_tipos(init, tipos);
                }
                if let Some(cond) = condicion {
                    self.analizar_expr_para_tipos(cond, tipos);
                }
                if let Some(inc) = incremento {
                    self.analizar_declaracion_para_tipos(inc, tipos);
                }
                for d in bloque {
                    self.analizar_declaracion_para_tipos(d, tipos);
                }
            }
            Declaracion::Repetir { cantidad, bloque } => {
                self.analizar_expr_para_tipos(cantidad, tipos);
                for d in bloque {
                    self.analizar_declaracion_para_tipos(d, tipos);
                }
            }
            Declaracion::Retornar {
                valor: Some(val), ..
            } => {
                self.analizar_expr_para_tipos(val, tipos);
            }
            Declaracion::Expresion(expr) => {
                self.analizar_expr_para_tipos(expr, tipos);
            }
            Declaracion::LlamadaFuncion { argumentos, .. } => {
                for arg in argumentos {
                    self.analizar_expr_para_tipos(arg, tipos);
                }
            }
            _ => {}
        }
    }

    fn analizar_expr_para_tipos(
        &self,
        expr: &Expresion,
        tipos: &mut std::collections::HashMap<String, String>,
    ) {
        match expr {
            Expresion::Identificador { nombre, .. } => {
                // Si el parámetro se usa con literales numéricos, es Entero
                if !tipos.contains_key(nombre) {
                    tipos.insert(nombre.clone(), "i64".to_string());
                }
            }
            Expresion::Binaria {
                izquierda,
                derecha,
                operador,
            } => {
                use Operador::*;
                match operador {
                    Suma => {
                        // Si alguno es Texto, el otro se convierte
                        if let Expresion::LiteralTexto(_) = izquierda.as_ref() {
                            self.asignar_tipo_si_parametro(izquierda, tipos, "String");
                            self.asignar_tipo_si_parametro(derecha, tipos, "String");
                        } else if let Expresion::LiteralTexto(_) = derecha.as_ref() {
                            self.asignar_tipo_si_parametro(izquierda, tipos, "String");
                            self.asignar_tipo_si_parametro(derecha, tipos, "String");
                        } else {
                            self.analizar_expr_para_tipos(izquierda, tipos);
                            self.analizar_expr_para_tipos(derecha, tipos);
                        }
                    }
                    _ => {
                        self.analizar_expr_para_tipos(izquierda, tipos);
                        self.analizar_expr_para_tipos(derecha, tipos);
                    }
                }
            }
            Expresion::LiteralNumero(_) => {}
            Expresion::LiteralDecimal(_) => {}
            Expresion::LiteralTexto(_) => {}
            Expresion::LiteralBooleano(_) => {}
            Expresion::Unaria { expr: e, .. } => self.analizar_expr_para_tipos(e, tipos),
            Expresion::LlamadaFuncion { argumentos, .. } => {
                for arg in argumentos {
                    self.analizar_expr_para_tipos(arg, tipos);
                }
            }
            Expresion::Arreglo(elementos) => {
                for e in elementos {
                    self.analizar_expr_para_tipos(e, tipos);
                }
            }
            Expresion::Grupo(expr) => self.analizar_expr_para_tipos(expr, tipos),
            _ => {}
        }
    }

    fn asignar_tipo_si_parametro(
        &self,
        expr: &Expresion,
        tipos: &mut std::collections::HashMap<String, String>,
        tipo: &str,
    ) {
        if let Expresion::Identificador { nombre, .. } = expr {
            tipos.insert(nombre.clone(), tipo.to_string());
        }
    }

    // ============================================================
    // Transpilación de declaraciones
    // ============================================================

    fn transpilar_declaracion(&mut self, decl: &Declaracion) {
        match decl {
            Declaracion::Variable {
                mutable,
                nombre,
                tipo,
                valor,
                ..
            } => {
                // Analizar si la variable es realmente mutable (se reasigna en el código)
                let realmente_mutable =
                    *mutable && es_variable_mutable(nombre, &self.declaraciones_globales, 0);
                let mut decl_str = if realmente_mutable {
                    format!("let mut {}", nombre)
                } else {
                    format!("let {}", nombre)
                };

                // Anotación de tipo explícita si se declaró (ej: variable x: Entero = 5)
                if let Some(t) = tipo {
                    let tipo_rust = self.tipo_a_rust(t);
                    decl_str.push_str(&format!(": {}", tipo_rust));
                }

                if let Some(val) = valor {
                    decl_str.push_str(" = ");
                    decl_str.push_str(&self.transpilar_expresion(val));
                }

                self.emitir_linea(&format!("{};", decl_str));
            }

            Declaracion::Asignacion { nombre, valor, .. } => {
                let val_str = self.transpilar_expresion(valor);
                self.emitir_linea(&format!("{} = {};", nombre, val_str));
            }

            Declaracion::AsignacionMiembro {
                objeto,
                miembro,
                valor,
                ..
            } => {
                let obj_str = self.transpilar_expresion(objeto);
                let val_str = self.transpilar_expresion(valor);
                self.emitir_linea(&format!("{}.{} = {};", obj_str, miembro, val_str));
            }

            Declaracion::AsignacionIndex {
                nombre,
                indice,
                valor,
                ..
            } => {
                let idx_str = self.transpilar_expresion(indice);
                let val_str = self.transpilar_expresion(valor);
                self.emitir_linea(&format!("{}[{}] = {};", nombre, idx_str, val_str));
            }

            Declaracion::Funcion {
                nombre,
                parametros_tipo,
                parametros,
                tipo_retorno,
                cuerpo,
                atributos,
                doc,
                precondiciones,
                postcondiciones,
                ..
            } => {
                // Emitir doc comment si existe
                if let Some(doc_text) = doc {
                    for line in doc_text.lines() {
                        self.emitir_linea(&format!("/// {}", line));
                    }
                }
                // Emitir #[test] si la función tiene @test
                if atributos.iter().any(|a| a.nombre == "test") {
                    self.emitir_linea("#[test]");
                }
                // Inferir tipos de parámetros desde el cuerpo de la función
                let tipos_inferidos = self.inferir_tipos_desde_cuerpo(cuerpo, parametros);

                // Inferir tipo de retorno desde el cuerpo si no está anotado
                let inferred_ret = tipo_retorno
                    .clone()
                    .or_else(|| self.inferir_tipo_retorno(cuerpo));

                // Generar parámetros de tipo genérico <T, U> si existen
                let gen_params_str = if parametros_tipo.is_empty() {
                    String::new()
                } else {
                    let gen_names: Vec<String> =
                        parametros_tipo.iter().map(|p| p.nombre.clone()).collect();
                    format!("<{}> ", gen_names.join(", "))
                };

                let params: Vec<String> = parametros
                    .iter()
                    .map(|p| {
                        let mut s = String::new();
                        if p.prestado {
                            s.push('&');
                        }
                        if p.mutable {
                            s.push_str("mut ");
                        }
                        s.push_str(&p.nombre);
                        s.push_str(": ");
                        // Usar tipo inferido si no tiene anotación explícita
                        let tipo = if p.tipo.is_some() {
                            self.inferir_tipo_parametro(p)
                        } else {
                            tipos_inferidos
                                .get(&p.nombre)
                                .cloned()
                                .unwrap_or_else(|| "i64".to_string())
                        };
                        s.push_str(&tipo);
                        s
                    })
                    .collect();

                let ret_str = if let Some(ref tipo) = inferred_ret {
                    format!(" -> {}", self.tipo_a_rust(tipo))
                } else {
                    String::new()
                };

                self.emitir_linea(&format!(
                    "fn {}{}({}){} {{",
                    nombre,
                    gen_params_str,
                    params.join(", "),
                    ret_str
                ));
                self.sangria();

                // ─── Precondiciones ───────────────────────────────────────
                if !precondiciones.is_empty() {
                    self.emitir_linea("// ═══ Precondiciones ═══");
                    for c in precondiciones {
                        let cond = self.transpilar_expresion(&c.condicion);
                        let mensaje = c
                            .mensaje
                            .clone()
                            .unwrap_or_else(|| "Precondición falló".to_string());
                        self.emitir_linea(&format!("debug_assert!({}, \"{}\");", cond, mensaje));
                    }
                }

                // ─── Snapshots para anterior() en postcondiciones ─────────
                let mut vars_anterior: Vec<String> = Vec::new();
                for c in postcondiciones {
                    self.recolectar_vars_anterior(&c.condicion, &mut vars_anterior);
                }
                for var in &vars_anterior {
                    self.emitir_linea(&format!("let _anterior_{} = {}.clone();", var, var));
                }

                // ─── Guardar estado de postcondiciones ────────────────────
                let anterior_postcondiciones = std::mem::take(&mut self.postcondiciones_actuales);
                let anterior_modo = self.modo_postcondiciones;
                if !postcondiciones.is_empty() {
                    self.postcondiciones_actuales = postcondiciones.clone();
                    self.modo_postcondiciones = true;
                }

                // Guardar contexto actual y poner el cuerpo de la función como ámbito de búsqueda
                // para que las variables locales también sean analizadas por es_variable_mutable
                let declaraciones_previas = std::mem::take(&mut self.declaraciones_globales);
                self.declaraciones_globales = cuerpo.clone();

                let anterior_tiene_resultado = self.tiene_resultado_var;
                self.tiene_resultado_var = parametros.iter().any(|p| p.nombre == "resultado")
                    || existe_variable_resultado(cuerpo);

                for d in cuerpo {
                    self.transpilar_declaracion(d);
                }

                self.tiene_resultado_var = anterior_tiene_resultado;

                // Restaurar contexto anterior
                self.declaraciones_globales = declaraciones_previas;
                self.postcondiciones_actuales = anterior_postcondiciones;
                self.modo_postcondiciones = anterior_modo;

                self.dedent();
                self.emitir_linea("}");
            }

            Declaracion::Rasgo { nombre, metodos } => {
                self.emitir_linea(&format!("trait {} {{", nombre));
                self.sangria();
                for metodo in metodos {
                    let params: Vec<String> = metodo
                        .parametros
                        .iter()
                        .map(|p| {
                            let mut s = String::new();
                            if p.prestado {
                                s.push('&');
                            }
                            if p.mutable {
                                s.push_str("mut ");
                            }
                            s.push_str(&p.nombre);
                            s.push_str(": ");
                            s.push_str(&self.inferir_tipo_parametro(p));
                            s
                        })
                        .collect();
                    let ret = match &metodo.tipo_retorno {
                        Some(t) => format!(" -> {}", self.tipo_a_rust(t)),
                        None => String::new(),
                    };
                    self.emitir_linea(&format!(
                        "fn {}({}){};",
                        metodo.nombre,
                        params.join(", "),
                        ret
                    ));
                }
                self.dedent();
                self.emitir_linea("}");
                self.emitir_linea("");
            }

            Declaracion::Implementacion {
                rasgo_nombre,
                clase_nombre,
                metodos,
            } => {
                self.emitir_linea(&format!("impl {} for {} {{", rasgo_nombre, clase_nombre));
                self.sangria();
                for metodo in metodos {
                    self.generar_metodo(metodo, clase_nombre);
                    self.emitir_linea("");
                }
                self.dedent();
                self.emitir_linea("}");
                self.emitir_linea("");
            }

            Declaracion::Clase { .. } => {
                // Las clases ya se generaron antes
            }

            Declaracion::Importar(ruta) => {
                self.emitir_linea(&format!("// importar \"{}\"", ruta));
            }

            Declaracion::Enum {
                nombre,
                variantes,
                atributos,
            } => {
                // Generar #[derive(...)] desde @derive(Mostrar, Igual, ...)
                self.emitir_derive_from_atributos(atributos);
                let vars: Vec<String> = variantes
                    .iter()
                    .map(|v| {
                        let tipos: Vec<String> =
                            v.tipos.iter().map(|t| self.tipo_a_rust(t)).collect();
                        if tipos.is_empty() {
                            v.nombre.clone()
                        } else {
                            format!("{}({})", v.nombre, tipos.join(", "))
                        }
                    })
                    .collect();
                self.emitir_linea(&format!("enum {} {{", nombre));
                self.sangria();
                for v in &vars {
                    self.emitir_linea(&format!("{},", v));
                }
                self.dedent();
                self.emitir_linea("}");
                self.emitir_linea("");
            }

            Declaracion::Si {
                condicion,
                bloque_verdadero,
                bloque_falso,
            } => {
                let cond_str = self.transpilar_expresion(condicion);
                self.emitir_linea(&format!("if {} {{", cond_str));
                self.sangria();

                for d in bloque_verdadero {
                    self.transpilar_declaracion(d);
                }

                self.dedent();

                if let Some(bloque_falso) = bloque_falso {
                    self.emitir_linea("} else {");
                    self.sangria();

                    for d in bloque_falso {
                        self.transpilar_declaracion(d);
                    }

                    self.dedent();
                    self.emitir_linea("}");
                } else {
                    self.emitir_linea("}");
                }
            }

            Declaracion::Mientras { condicion, bloque } => {
                let cond_str = self.transpilar_expresion(condicion);
                self.emitir_linea(&format!("while {} {{", cond_str));
                self.sangria();

                for d in bloque {
                    self.transpilar_declaracion(d);
                }

                self.dedent();
                self.emitir_linea("}");
            }

            Declaracion::Cuando {
                condicion, cuerpo, ..
            } => {
                let cond_str = self.transpilar_expresion(condicion);
                self.emitir_linea(&format!("if {} {{", cond_str));
                self.sangria();

                for d in cuerpo {
                    self.transpilar_declaracion(d);
                }

                self.dedent();
                self.emitir_linea("}");
            }

            Declaracion::Para {
                inicializacion,
                condicion,
                incremento,
                bloque,
            } => {
                // Forja: para (i = 0; i < N; i = i + 1) { ... }
                // Rust: for i in 0..N { ... }
                //
                // Si es el patrón estándar (i = 0; i < N; i = i + 1), optimizamos a range
                // De lo contrario, usamos while

                if let Some(cond) = condicion {
                    if let Expresion::Binaria {
                        izquierda,
                        operador: Operador::Menor,
                        derecha,
                    } = cond.as_ref()
                    {
                        if let Expresion::Identificador {
                            nombre: ref var_name,
                            ..
                        } = izquierda.as_ref()
                        {
                            // Patrón detectado: for x in 0..N
                            let range_end = self.transpilar_expresion(derecha);
                            self.emitir_linea(&format!("for {} in 0..{} {{", var_name, range_end));
                            self.sangria();

                            for d in bloque {
                                self.transpilar_declaracion(d);
                            }

                            self.dedent();
                            self.emitir_linea("}");
                            return;
                        }
                    }
                }

                // Fallback: generar como while
                let _temporal_name = format!("__para_{}", self.temporal_counter);
                self.temporal_counter += 1;

                if let Some(init) = inicializacion {
                    self.transpilar_declaracion(init);
                }

                let cond_str = if let Some(cond) = condicion {
                    self.transpilar_expresion(cond)
                } else {
                    "true".to_string()
                };

                self.emitir_linea(&format!("while {} {{", cond_str));
                self.sangria();

                // Generar el bloque encerrado en una lambda o scope para el continue
                // Por simplicidad genera el bloque directamente
                for d in bloque {
                    self.transpilar_declaracion(d);
                }

                if let Some(inc) = incremento {
                    self.transpilar_declaracion(inc);
                }

                self.dedent();
                self.emitir_linea("}");
            }

            Declaracion::Repetir { cantidad, bloque } => {
                let cantidad_str = self.transpilar_expresion(cantidad);
                self.emitir_linea(&format!("for _ in 0..{} {{", cantidad_str));
                self.sangria();

                for d in bloque {
                    self.transpilar_declaracion(d);
                }

                self.dedent();
                self.emitir_linea("}");
            }

            Declaracion::LlamadaFuncion { nombre, argumentos } => {
                if nombre == "escribir" {
                    // escribir() -> println!()
                    let args: Vec<String> = argumentos
                        .iter()
                        .map(|a| self.transpilar_expresion(a))
                        .collect();
                    self.emitir_linea(&format!("println!(\"{}\", {});", "{}", args.join(", ")));
                } else if nombre == "longitud" {
                    let args: Vec<String> = argumentos
                        .iter()
                        .map(|a| self.transpilar_expresion(a))
                        .collect();
                    if args.len() == 1 {
                        self.emitir_linea(&format!("{}.len();", args[0]));
                    }
                } else if nombre == "BD" {
                    // BD(especificación) → abrir conexión SQLite.
                    // "sqlite:memoria" usa open_in_memory(); el resto como archivo.
                    let args: Vec<String> = argumentos
                        .iter()
                        .map(|a| self.transpilar_expresion(a))
                        .collect();
                    if let Some(spec) = args.first() {
                        self.emitir_linea(&format!(
                            "let _conexion_bd: rusqlite::Connection = {{ let espec = {}; if espec == \"sqlite:memoria\" {{ rusqlite::Connection::open_in_memory().expect(\"BD: no se pudo abrir la BD en memoria\") }} else {{ rusqlite::Connection::open(espec).expect(\"BD: no se pudo abrir la BD\") }} }};",
                            spec
                        ));
                    }
                } else if self.es_funcion_externa(nombre) {
                    let args: Vec<String> = argumentos
                        .iter()
                        .map(|a| self.transpilar_expresion(a))
                        .collect();
                    self.emitir_linea(&format!("unsafe {{ {}({}); }}", nombre, args.join(", ")));
                } else if nombre.ends_with(".enviar") {
                    let obj = nombre.trim_end_matches(".enviar");
                    let args: Vec<String> = argumentos
                        .iter()
                        .map(|a| self.transpilar_expresion(a))
                        .collect();
                    self.emitir_linea(&format!("{}.send({}).unwrap();", obj, args.join(", ")));
                } else if nombre.ends_with(".recibir") {
                    let obj = nombre.trim_end_matches(".recibir");
                    self.emitir_linea(&format!("{}.recv().unwrap();", obj));
                } else if nombre.ends_with(".unir") {
                    let obj = nombre.trim_end_matches(".unir");
                    self.emitir_linea(&format!("{}.join().unwrap();", obj));
                } else if nombre == "asegurar" || nombre.ends_with(".asegurar") {
                    let args: Vec<String> = argumentos
                        .iter()
                        .map(|a| self.transpilar_expresion(a))
                        .collect();
                    if !args.is_empty() {
                        self.emitir_linea(&format!("assert!({}, \"Aserción falló\");", args[0]));
                    }
                } else {
                    let args: Vec<String> = argumentos
                        .iter()
                        .map(|a| self.transpilar_expresion(a))
                        .collect();
                    self.emitir_linea(&format!("{}({});", nombre, args.join(", ")));
                }
            }

            Declaracion::AccesoMiembro { objeto, miembro } => {
                let obj_str = self.transpilar_expresion(objeto);
                self.emitir_linea(&format!("{}.{};", obj_str, miembro));
            }

            Declaracion::Retornar { valor, .. } => {
                if self.modo_postcondiciones {
                    let postconds = self.postcondiciones_actuales.clone();
                    if let Some(val) = valor {
                        let val_str = self.transpilar_expresion(val);
                        self.emitir_linea(&format!("let _return_value = {};", val_str));
                        // Emitir postcondiciones
                        for c in &postconds {
                            let cond = self.transpilar_expresion(&c.condicion);
                            let mensaje = c
                                .mensaje
                                .clone()
                                .unwrap_or_else(|| "Postcondición falló".to_string());
                            self.emitir_linea(&format!(
                                "debug_assert!({}, \"{}\");",
                                cond, mensaje
                            ));
                        }
                        self.emitir_linea("return _return_value;");
                    } else {
                        // Sin valor de retorno: emitir postcondiciones y retornar
                        for c in &postconds {
                            let cond = self.transpilar_expresion(&c.condicion);
                            let mensaje = c
                                .mensaje
                                .clone()
                                .unwrap_or_else(|| "Postcondición falló".to_string());
                            self.emitir_linea(&format!(
                                "debug_assert!({}, \"{}\");",
                                cond, mensaje
                            ));
                        }
                        self.emitir_linea("return;");
                    }
                } else {
                    if let Some(val) = valor {
                        let val_str = self.transpilar_expresion(val);
                        self.emitir_linea(&format!("return {};", val_str));
                    } else {
                        self.emitir_linea("return;");
                    }
                }
            }

            Declaracion::Romper => {
                self.emitir_linea("break;");
            }
            Declaracion::Continuar => {
                self.emitir_linea("continue;");
            }

            Declaracion::AsignacionMultiple {
                variables,
                mutable,
                valor,
            } => {
                let valor_str = self.transpilar_expresion(valor);
                if *mutable {
                    self.emitir_linea(&format!(
                        "let mut ({}) = {};",
                        variables.join(", "),
                        valor_str
                    ));
                } else {
                    self.emitir_linea(&format!("let ({}) = {};", variables.join(", "), valor_str));
                }
            }

            Declaracion::Expresion(expr) => {
                let expr_str = self.transpilar_expresion(expr);
                self.emitir_linea(&format!("{};", expr_str));
            }
            Declaracion::ImportarExterna(_) => {}
        }
    }

    // ============================================================
    // Transpilación de expresiones
    // ============================================================

    fn transpilar_expresion(&mut self, expr: &Expresion) -> String {
        // Verificar profundidad para prevenir stack overflow
        self.profundidad_expresion += 1;
        if self.profundidad_expresion > MAX_AST_PROFUNDIDAD {
            self.profundidad_expresion -= 1;
            self.errores.push(ErrorForja::nuevo(
                crate::error::ErrorTipo::ErrorSintactico,
                0,
                0,
                "Expresión demasiado grande: se excedió la profundidad máxima en transpilación.",
                "Simplificá la expresión dividiéndola en partes más pequeñas.",
            ));
            return String::from("/* expresión demasiado grande */ 0");
        }
        let resultado = self.transpilar_expresion_inner(expr);
        self.profundidad_expresion -= 1;
        resultado
    }

    /// Implementación interna de transpilar_expresion (sin control de profundidad).
    fn transpilar_expresion_inner(&mut self, expr: &Expresion) -> String {
        match expr {
            Expresion::LiteralNumero(n) => n.to_string(),
            Expresion::LiteralDecimal(d) => d.to_string(),
            Expresion::LiteralExacto(coeff, scale) => {
                format!("({} as f64) * 10f64.powi({})", coeff, -(*scale as i32))
            }
            Expresion::LiteralTexto(s) => {
                let mut escaped = String::new();
                for c in s.chars() {
                    match c {
                        '\\' => escaped.push_str("\\\\"),
                        '"' => escaped.push_str("\\\""),
                        '\n' => escaped.push_str("\\n"),
                        '\r' => escaped.push_str("\\r"),
                        '\t' => escaped.push_str("\\t"),
                        '\0' => escaped.push_str("\\0"),
                        _ if c.is_control() => {
                            escaped.push_str(&format!("\\u{{{:x}}}", c as u32));
                        }
                        _ => escaped.push(c),
                    }
                }
                format!("String::from(\"{}\")", escaped)
            }
            Expresion::LiteralBooleano(b) => b.to_string(),
            Expresion::LiteralNulo => "()".to_string(),
            Expresion::Si { .. } => {
                "panic!(\"`si` no se puede usar como expresión en Rust transpilado\")".to_string()
            }

            Expresion::Identificador { nombre, .. } => {
                if nombre == "self" {
                    "self".to_string()
                } else if nombre == "verdadero" {
                    "true".to_string()
                } else if nombre == "falso" {
                    "false".to_string()
                } else {
                    nombre.clone()
                }
            }

            Expresion::Binaria {
                izquierda,
                operador,
                derecha,
            } => {
                // Detectar concatenación de strings:
                // Si ALGÚN operando es un literal de texto, usamos format!("{}{}", ...)
                // en vez de String + String (que no compila si el otro operando es String).
                if let Operador::Suma = operador {
                    let es_texto_izq = matches!(izquierda.as_ref(), Expresion::LiteralTexto(_));
                    let es_texto_der = matches!(derecha.as_ref(), Expresion::LiteralTexto(_));

                    if es_texto_izq || es_texto_der {
                        let izq = self.transpilar_expresion(izquierda);
                        let der = self.transpilar_expresion(derecha);
                        return format!("format!(\"{{}}{{}}\", {}, {})", izq, der);
                    }
                }
                let izq_str = self.transpilar_expresion(izquierda);
                let der_str = self.transpilar_expresion(derecha);
                let op_str = match operador {
                    Operador::Suma => " + ",
                    Operador::Resta => " - ",
                    Operador::Multiplicacion => " * ",
                    Operador::Division => " / ",
                    Operador::Modulo => " % ",
                    Operador::Mayor => " > ",
                    Operador::Menor => " < ",
                    Operador::MayorIgual => " >= ",
                    Operador::MenorIgual => " <= ",
                    Operador::IgualIgual => " == ",
                    Operador::Diferente => " != ",
                    Operador::Y => " && ",
                    Operador::O => " || ",
                };
                // Solo añadir paréntesis donde sea necesario por precedencia
                let izq_final = if necesita_parentesis(izquierda, operador) {
                    format!("({})", izq_str)
                } else {
                    izq_str
                };
                let der_final = if necesita_parentesis(derecha, operador) {
                    format!("({})", der_str)
                } else {
                    der_str
                };
                format!("{}{}{}", izq_final, op_str, der_final)
            }

            Expresion::Unaria { operador, expr: e } => {
                let e_str = self.transpilar_expresion(e);
                let op_str = match operador {
                    OperadorUnario::Negar => "-",
                    OperadorUnario::No => "!",
                };
                format!("{}{}", op_str, e_str)
            }

            Expresion::Ternario {
                condicion,
                si_verdadero,
                si_falso,
            } => {
                let cond = self.transpilar_expresion(condicion);
                let v = self.transpilar_expresion(si_verdadero);
                let f = self.transpilar_expresion(si_falso);
                format!("(if {} {{ {} }} else {{ {} }})", cond, v, f)
            }

            Expresion::LlamadaFuncion { nombre, argumentos } => {
                let args: Vec<String> = argumentos
                    .iter()
                    .map(|a| self.transpilar_expresion(a))
                    .collect();

                if nombre == "escribir" {
                    format!("println!(\"{}\", {})", "{}", args.join(", "))
                } else if nombre == "BD" {
                    "// BD()".to_string()
                } else if nombre == "longitud" {
                    if args.len() == 1 {
                        format!("{}.len()", args[0])
                    } else {
                        "0usize".to_string()
                    }
                } else if self.es_funcion_externa(nombre) {
                    format!("unsafe {{ {}({}) }}", nombre, args.join(", "))
                } else if nombre.ends_with(".enviar") {
                    let obj = nombre.trim_end_matches(".enviar");
                    format!("{}.send({}).unwrap()", obj, args.join(", "))
                } else if nombre.ends_with(".recibir") {
                    let obj = nombre.trim_end_matches(".recibir");
                    format!("{}.recv().unwrap()", obj)
                } else if nombre.ends_with(".unir") {
                    let obj = nombre.trim_end_matches(".unir");
                    format!("{}.join().unwrap()", obj)
                } else if nombre == "asegurar" || nombre.ends_with(".asegurar") {
                    if !args.is_empty() {
                        format!("assert!({}, \"Aserción falló\")", args[0])
                    } else {
                        "assert!(false, \"asegurar() sin argumentos\")".to_string()
                    }
                } else {
                    format!("{}({})", nombre, args.join(", "))
                }
            }

            Expresion::LlamadaMetodo {
                objeto,
                metodo,
                argumentos,
            } => {
                let obj_str = self.transpilar_expresion(objeto);
                let args: Vec<String> = argumentos
                    .iter()
                    .map(|a| self.transpilar_expresion(a))
                    .collect();
                let metodo_lower = metodo.to_lowercase();
                match metodo_lower.as_str() {
                    "enviar" => {
                        format!("{}.send({}).unwrap()", obj_str, args.join(", "))
                    }
                    "recibir" => {
                        format!("{}.recv().unwrap()", obj_str)
                    }
                    "unir" => {
                        format!("{}.join().unwrap()", obj_str)
                    }
                    _ => {
                        format!("{}.{}({})", obj_str, metodo, args.join(", "))
                    }
                }
            }

            Expresion::AccesoMiembro { objeto, miembro } => {
                let obj_str = self.transpilar_expresion(objeto);
                format!("{}.{}", obj_str, miembro)
            }

            Expresion::Instanciacion { clase, argumentos } => {
                let args: Vec<String> = argumentos
                    .iter()
                    .map(|a| self.transpilar_expresion(a))
                    .collect();
                format!("{}::nuevo({})", clase, args.join(", "))
            }

            Expresion::Referencia { expr: e, mutable } => {
                let e_str = self.transpilar_expresion(e);
                if *mutable {
                    format!("&mut {}", e_str)
                } else {
                    format!("&{}", e_str)
                }
            }

            Expresion::Arreglo(elementos) => {
                let elems: Vec<String> = elementos
                    .iter()
                    .map(|e| self.transpilar_expresion(e))
                    .collect();
                format!("vec![{}]", elems.join(", "))
            }

            Expresion::Grupo(expr) => {
                let inner = self.transpilar_expresion(expr);
                format!("({})", inner)
            }

            Expresion::Index { objeto, indice } => {
                let obj_str = self.transpilar_expresion(objeto);
                let idx_str = self.transpilar_expresion(indice);
                format!("{}[{}]", obj_str, idx_str)
            }

            // Llamada a un valor guardado (`m["k"](args)`): el transpilado
            // invoca la expresión que produce el valor.
            Expresion::Invocar {
                destinatario,
                argumentos,
            } => {
                let callee = self.transpilar_expresion(destinatario);
                let args: Vec<String> = argumentos
                    .iter()
                    .map(|a| self.transpilar_expresion(a))
                    .collect();
                format!("({})({})", callee, args.join(", "))
            }

            Expresion::Mapa(pares) => {
                let entries: Vec<String> = pares
                    .iter()
                    .map(|(k, v)| {
                        format!(
                            "({}, {})",
                            self.transpilar_expresion(k),
                            self.transpilar_expresion(v)
                        )
                    })
                    .collect();
                format!("std::collections::HashMap::from([{}])", entries.join(", "))
            }

            Expresion::Coincidir { expr, brazos } => {
                let expr_str = self.transpilar_expresion(expr);
                let mut resultado = format!("match {} {{\n", expr_str);
                for brazo in brazos {
                    let patron_str = self.patron_a_rust(&brazo.patron);
                    resultado.push_str(&format!("    {} => {{\n", patron_str));
                    // Save current output state and redirect to capture body
                    let saved_salida = std::mem::take(&mut self.salida);
                    let saved_sangria = self.sangria_level;
                    self.sangria_level += 2;
                    for decl in &brazo.cuerpo {
                        self.transpilar_declaracion(decl);
                    }
                    resultado.push_str(&self.salida);
                    // Restore state
                    self.salida = saved_salida;
                    self.sangria_level = saved_sangria;
                    resultado.push_str("    },\n");
                }
                resultado.push('}');
                resultado
            }

            Expresion::Closure { parametros, cuerpo } => {
                let params: Vec<String> = parametros
                    .iter()
                    .map(|p| format!("{}: {}", p.nombre, self.inferir_tipo_parametro(p)))
                    .collect();
                let _ = cuerpo;
                format!("|{}| {{}}", params.join(", "))
            }

            Expresion::Hilo { cuerpo } => {
                // Generar: thread::spawn(move || { ... })
                let mut body_parts = Vec::new();
                let anterior_decls = std::mem::take(&mut self.declaraciones_globales);
                self.declaraciones_globales = cuerpo.clone();
                let anterior_salida = std::mem::take(&mut self.salida);
                let anterior_sangria = self.sangria_level;

                for d in cuerpo {
                    self.transpilar_declaracion(d);
                }

                body_parts.push(self.salida.clone());
                self.salida = anterior_salida;
                self.sangria_level = anterior_sangria;
                self.declaraciones_globales = anterior_decls;

                let body = body_parts.join("").trim().to_string();
                format!("thread::spawn(move || {{\n{}    \n}})", body)
            }

            Expresion::Try(expr) => {
                let inner = self.transpilar_expresion(expr);
                format!("{}.into()?", inner)
            }
            Expresion::CanalNuevo(capacidad) => match capacidad {
                Some(c) => format!("mpsc::sync_channel({})", self.transpilar_expresion(c)),
                None => "mpsc::channel()".to_string(),
            },
            Expresion::Seleccionar { brazos } => {
                // Transpilar a crossbeam::select! macro
                // Usamos un enfoque similar a Hilo: guardar/restaurar output state
                let mut arms = Vec::new();
                for brazo in brazos {
                    let anterior_salida = std::mem::take(&mut self.salida);
                    let anterior_sangria = self.sangria_level;

                    for d in &brazo.cuerpo {
                        self.transpilar_declaracion(d);
                    }

                    let cuerpo_str = self.salida.trim().to_string();
                    self.salida = anterior_salida;
                    self.sangria_level = anterior_sangria;

                    if let Some((var, expr_recv)) = &brazo.recepcion {
                        // caso valor = rx.recibir() { ... }
                        let canal_str = self.transpilar_expresion(expr_recv);
                        arms.push(format!(
                            "    recv({}) -> {} => {{\n        {}\n    }},",
                            canal_str, var, cuerpo_str
                        ));
                    } else if brazo.timeout_ms > 0 {
                        // tiempo ms { ... } -> default con Duration
                        arms.push(format!("    default(std::time::Duration::from_millis({})) => {{\n        {}\n    }},", brazo.timeout_ms, cuerpo_str));
                    } else {
                        // otro { ... } -> default (sin timeout)
                        arms.push(format!(
                            "    default => {{\n        {}\n    }},",
                            cuerpo_str
                        ));
                    }
                }
                format!("crossbeam::select!{{\n{}\n}}", arms.join("\n"))
            }
            Expresion::Asignacion { variable, valor } => {
                let val_str = self.transpilar_expresion(valor);
                format!("{{ let __tmp = {}; {} = __tmp; __tmp }}", val_str, variable)
            }
            Expresion::AsignacionCampo {
                objeto,
                campo,
                valor,
            } => {
                let obj_str = self.transpilar_expresion(objeto);
                let val_str = self.transpilar_expresion(valor);
                format!(
                    "{{ let __tmp = {}; {}.{} = __tmp; __tmp }}",
                    val_str, obj_str, campo
                )
            }
            Expresion::ArregloFijar { array, valor } => {
                // arr[i] = val como expresión → tmp = val; array = tmp; tmp
                let arr_str = self.transpilar_expresion(array);
                let val_str = self.transpilar_expresion(valor);
                format!("{{ let __tmp = {}; {} = __tmp; __tmp }}", val_str, arr_str)
            }
            Expresion::AsignacionCompuesta {
                objetivo,
                operador,
                valor,
            } => {
                let obj_str = self.transpilar_expresion(objetivo);
                let val_str = self.transpilar_expresion(valor);
                let op = match operador {
                    Operador::Suma => "+=",
                    Operador::Resta => "-=",
                    Operador::Multiplicacion => "*=",
                    Operador::Division => "/=",
                    Operador::Modulo => "%=",
                    _ => "?=",
                };
                // En Rust, `x += y` es una sentencia; se envuelve para usarla
                // como expresión (el resultado es la unidad, no el valor nuevo).
                format!("{{ {} {} {}; }}", obj_str, op, val_str)
            }
            Expresion::Ok(expr) => {
                format!("Ok({})", self.transpilar_expresion(expr))
            }
            Expresion::Error(expr) => {
                format!("Err({})", self.transpilar_expresion(expr))
            }
            Expresion::Algo(expr) => {
                format!("Some({})", self.transpilar_expresion(expr))
            }
            Expresion::Nada => "None".to_string(),
            Expresion::Ninguno => "None".to_string(),
            Expresion::Resultado => {
                if self.tiene_resultado_var {
                    "resultado".to_string()
                } else {
                    "_return_value".to_string()
                }
            }
            Expresion::Anterior(expr) => {
                if let Expresion::Identificador { nombre: var, .. } = expr.as_ref() {
                    format!("_anterior_{}", var)
                } else {
                    // para anterior(este.campo) usar el valor actual como fallback
                    self.transpilar_expresion(expr)
                }
            }
        }
    }

    fn patron_a_rust(&mut self, patron: &Patron) -> String {
        match patron {
            Patron::Variable(n) => n.clone(),
            Patron::Constructor(n, ps) => {
                let sub: Vec<String> = ps.iter().map(|p| self.patron_a_rust(p)).collect();
                // Forja usa "Ok" y "Error" como constructores de Resultado,
                // Rust usa "Ok" y "Err"
                let rust_name = if n == "Error" { "Err" } else { n };
                format!("{}({})", rust_name, sub.join(", "))
            }
            Patron::Ignorar => "_".to_string(),
            Patron::Literal(lit) => self.transpilar_expresion(lit),
        }
    }

    fn tipo_a_rust(&self, tipo: &Tipo) -> String {
        match tipo {
            Tipo::Entero => "i64".to_string(),
            Tipo::Decimal => "f64".to_string(),
            Tipo::Texto => "String".to_string(),
            Tipo::Booleano => "bool".to_string(),
            Tipo::Nulo => "()".to_string(),
            // Se usa f64 con pérdida de precisión para Exacto/BigDecimal (no hay dependencia externa)
            Tipo::Exacto => "f64".to_string(),
            Tipo::Clase(nombre) => nombre.clone(),
            Tipo::Arreglo(t) => format!("Vec<{}>", self.tipo_a_rust(t)),
            Tipo::Funcion(params, ret) => {
                let p: Vec<String> = params.iter().map(|t| self.tipo_a_rust(t)).collect();
                format!("fn({}) -> {}", p.join(", "), self.tipo_a_rust(ret))
            }
            Tipo::Resultado(correcto, err) => format!(
                "Result<{}, {}>",
                self.tipo_a_rust(correcto),
                self.tipo_a_rust(err)
            ),
            Tipo::Opcion(inner) => format!("Option<{}>", self.tipo_a_rust(inner)),
            Tipo::RasgoObjeto(nombre) => format!("Box<dyn {}>", nombre),
            Tipo::Parametro(nombre) => nombre.clone(),
        }
    }

    /// Recorre recursivamente una expresión buscando `Anterior(Identificador)` para
    /// generar las variables snapshot necesarias en Design by Contract.
    fn recolectar_vars_anterior(&self, expr: &Expresion, vars: &mut Vec<String>) {
        match expr {
            Expresion::Anterior(inner) => {
                if let Expresion::Identificador { nombre: var, .. } = inner.as_ref() {
                    if !vars.contains(var) {
                        vars.push(var.clone());
                    }
                }
            }
            Expresion::Binaria {
                izquierda, derecha, ..
            } => {
                self.recolectar_vars_anterior(izquierda, vars);
                self.recolectar_vars_anterior(derecha, vars);
            }
            Expresion::Unaria { expr: e, .. } => {
                self.recolectar_vars_anterior(e, vars);
            }
            Expresion::LlamadaFuncion { argumentos, .. } => {
                for arg in argumentos {
                    self.recolectar_vars_anterior(arg, vars);
                }
            }
            Expresion::LlamadaMetodo {
                objeto, argumentos, ..
            } => {
                self.recolectar_vars_anterior(objeto, vars);
                for arg in argumentos {
                    self.recolectar_vars_anterior(arg, vars);
                }
            }
            Expresion::AccesoMiembro { objeto, .. } => {
                self.recolectar_vars_anterior(objeto, vars);
            }
            Expresion::Grupo(inner) => {
                self.recolectar_vars_anterior(inner, vars);
            }
            Expresion::Index { objeto, indice } => {
                self.recolectar_vars_anterior(objeto, vars);
                self.recolectar_vars_anterior(indice, vars);
            }
            Expresion::Arreglo(elementos) => {
                for e in elementos {
                    self.recolectar_vars_anterior(e, vars);
                }
            }
            Expresion::Mapa(pares) => {
                for (k, v) in pares {
                    self.recolectar_vars_anterior(k, vars);
                    self.recolectar_vars_anterior(v, vars);
                }
            }
            Expresion::Referencia { expr: e, .. } => {
                self.recolectar_vars_anterior(e, vars);
            }
            Expresion::Ok(inner) => self.recolectar_vars_anterior(inner, vars),
            Expresion::Error(inner) => self.recolectar_vars_anterior(inner, vars),
            Expresion::Algo(inner) => self.recolectar_vars_anterior(inner, vars),
            Expresion::Try(inner) => self.recolectar_vars_anterior(inner, vars),
            _ => {}
        }
    }

    // ============================================================
    // Helpers de salida
    // ============================================================

    /// Emite #[derive(...)] a partir de atributos @derive(Mostrar, Igual, ...)
    fn emitir_derive_from_atributos(&mut self, atributos: &[Atributo]) {
        if let Some(derive_attr) = atributos.iter().find(|a| a.nombre == "derive") {
            let rasgos: Vec<&String> = derive_attr
                .argumentos
                .iter()
                .filter(|a| {
                    matches!(
                        a.as_str(),
                        "Mostrar" | "Igual" | "Debug" | "Clone" | "Copiar"
                    )
                })
                .collect();
            if !rasgos.is_empty() {
                let rust_traits: Vec<String> = rasgos
                    .iter()
                    .map(|t| match t.as_str() {
                        "Mostrar" => "Display".to_string(),
                        "Igual" => "PartialEq".to_string(),
                        "Debug" => "Debug".to_string(),
                        "Clone" => "Clone".to_string(),
                        "Copiar" => "Copy".to_string(),
                        _ => t.to_string(),
                    })
                    .collect();
                self.emitir_linea(&format!("#[derive({})]", rust_traits.join(", ")));
            }
        }
    }

    // ============================================================
    // Generacion de AST como codigo Rust (para delegar al runtime)
    // ============================================================

    /// Genera codigo Rust que reconstruye el `Programa` completo como datos estaticos.
    fn emitir(&mut self, texto: &str) {
        self.salida.push_str(texto);
    }

    fn emitir_linea(&mut self, texto: &str) {
        let sangria = "    ".repeat(self.sangria_level);
        self.salida.push_str(&sangria);
        self.salida.push_str(texto);
        self.salida.push('\n');
    }

    fn sangria(&mut self) {
        self.sangria_level += 1;
    }

    fn dedent(&mut self) {
        if self.sangria_level > 0 {
            self.sangria_level -= 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::Lexer;
    use crate::parser::Parser;
    use crate::semantics::PrestamoChecker;

    fn transpilar_fuente(fuente: &str) -> Result<String, Vec<ErrorForja>> {
        let mut lexer = Lexer::nuevo(fuente);
        let tokens = lexer.tokenize()?;
        let mut parser = Parser::nuevo(tokens);
        let programa = parser.parsear()?;

        let mut checker = PrestamoChecker::nuevo();
        checker.analizar(&programa)?;

        let mut transpiler = Transpiler::nuevo();
        transpiler.transpilar(&programa)
    }

    #[test]
    fn test_transpilar_variable() {
        let resultado = transpilar_fuente("variable x = 5").unwrap();
        // 'variable' sin reasignación -> let (sin mut innecesario)
        assert!(resultado.contains("let x = 5;"));
        assert!(!resultado.contains("let mut x = 5;"));
    }

    #[test]
    fn test_transpilar_constante() {
        let resultado = transpilar_fuente("constante x = 10").unwrap();
        // 'constante' es inmutable -> let
        assert!(resultado.contains("let x = 10;"));
    }

    #[test]
    fn test_transpilar_escribir() {
        let resultado = transpilar_fuente("escribir(\"Hola mundo\")").unwrap();
        assert!(resultado.contains("println!"));
        assert!(resultado.contains("Hola mundo"));
    }

    #[test]
    fn test_transpilar_si_sino() {
        let fuente = "variable x = 5\nsi (x > 0) { variable y = 1 } sino { variable z = 2 }";
        let resultado = transpilar_fuente(fuente).unwrap();
        assert!(resultado.contains("if"));
        assert!(resultado.contains("else"));
    }

    #[test]
    fn test_transpilar_mientras() {
        let fuente = "variable x = 0\nmientras (x < 10) { x = x + 1 }";
        let resultado = transpilar_fuente(fuente).unwrap();
        assert!(resultado.contains("while"));
    }

    #[test]
    fn test_transpilar_repetir() {
        let fuente = "repetir (5) { escribir(\"hola\") }";
        let resultado = transpilar_fuente(fuente).unwrap();
        assert!(resultado.contains("for _ in 0..5"));
    }

    #[test]
    fn test_transpilar_para() {
        let fuente = "para (variable i = 0; i < 10; i = i + 1) { escribir(i) }";
        let resultado = transpilar_fuente(fuente).unwrap();
        // Debe optimizar a for i in 0..10
        assert!(resultado.contains("for i in 0..10") || resultado.contains("while"));
    }

    #[test]
    fn test_transpilar_clase() {
        let fuente = "clase Persona { nombre constructor(n) { este.nombre = n } }";
        let resultado = transpilar_fuente(fuente).unwrap();
        assert!(resultado.contains("struct Persona"));
        assert!(resultado.contains("impl Persona"));
        assert!(resultado.contains("fn nuevo"));
    }

    #[test]
    fn test_transpilar_instanciacion() {
        let fuente = "clase Persona { nombre constructor(n) { este.nombre = n } } variable p = nuevo Persona(\"Ana\")";
        let resultado = transpilar_fuente(fuente).unwrap();
        assert!(resultado.contains("Persona::nuevo"));
    }

    #[test]
    fn test_transpilar_referencia() {
        let fuente = "variable x = 5\nvariable y = &x";
        let resultado = transpilar_fuente(fuente).unwrap();
        assert!(resultado.contains("&x"));
    }

    #[test]
    fn test_transpilar_principal_generado() {
        let fuente = "variable x = 5\nescribir(x)";
        let resultado = transpilar_fuente(fuente).unwrap();
        assert!(resultado.contains("fn main()"));
        // x no se reasigna, solo se lee -> let sin mut
        assert!(resultado.contains("let x = 5;"));
        assert!(!resultado.contains("let mut x = 5;"));
    }

    #[test]
    fn test_transpilar_variable_con_reasignacion() {
        let fuente = "variable x = 5\nx = 10";
        let resultado = transpilar_fuente(fuente).unwrap();
        // x se reasigna -> debe ser let mut
        assert!(resultado.contains("let mut x = 5;"));
    }

    #[test]
    fn test_transpilar_variable_reasignada_en_si() {
        let fuente = "variable x = 5\nsi (verdadero) { x = 10 }";
        let resultado = transpilar_fuente(fuente).unwrap();
        // x se reasigna dentro de un bloque si -> debe ser let mut
        assert!(resultado.contains("let mut x = 5;"));
    }

    #[test]
    fn test_transpilar_variable_reasignada_en_mientras() {
        let fuente = "variable x = 0\nmientras (x < 10) { x = x + 1 }";
        let resultado = transpilar_fuente(fuente).unwrap();
        // x se reasigna dentro del bucle -> debe ser let mut
        assert!(resultado.contains("let mut x = 0;"));
    }

    #[test]
    fn test_transpilar_variable_sin_uso() {
        let fuente = "variable x = 5\nvariable y = 10";
        let resultado = transpilar_fuente(fuente).unwrap();
        // Ninguna se reasigna -> let sin mut
        assert!(resultado.contains("let x = 5;"));
        assert!(resultado.contains("let y = 10;"));
        assert!(!resultado.contains("let mut"));
    }
}
