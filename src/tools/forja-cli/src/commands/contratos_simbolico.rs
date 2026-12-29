//! Verificador simbólico acotado para `forja contratos` (ítem 3b del plan).
//!
//! Subconjunto: funciones con parámetros `Entero`, cuerpo recto con
//! variables/asignaciones/`si`/`retornar` y expresiones **lineales** (sumas,
//! restas, multiplicación por constante). Las precondiciones y condiciones de
//! `si` se vuelven intervalos por parámetro; las postcondiciones se evalúan
//! sobre cada camino de retorno con aritmética de intervalos.
//!
//! Es **sound pero incompleto**: sólo responde "demostrado" o "falso" cuando
//! puede calcularlo con certeza; en cualquier otro caso devuelve
//! `Desconocido`/`NoAplica` y el chequeo de runtime sigue siendo la fuente de
//! verdad.

use super::*;
use std::collections::BTreeMap;

/// Forma lineal `Σ coef_i * param_i + cte` sobre los parámetros de la función.
#[derive(Clone, Debug, Default, PartialEq)]
struct FormaLineal {
    coefs: BTreeMap<String, i128>,
    cte: i128,
}

impl FormaLineal {
    fn constante(n: i128) -> Self {
        FormaLineal {
            coefs: BTreeMap::new(),
            cte: n,
        }
    }
    fn variable(nombre: &str) -> Self {
        let mut coefs = BTreeMap::new();
        coefs.insert(nombre.to_string(), 1);
        FormaLineal { coefs, cte: 0 }
    }
    fn es_constante(&self) -> bool {
        self.coefs.is_empty()
    }
    fn sumar(&self, otra: &Self) -> Self {
        let mut r = self.clone();
        for (k, v) in &otra.coefs {
            *r.coefs.entry(k.clone()).or_insert(0) += v;
            if r.coefs[&k.clone()] == 0 {
                r.coefs.remove(k);
            }
        }
        r.cte += otra.cte;
        r
    }
    fn restar(&self, otra: &Self) -> Self {
        let mut r = self.clone();
        for (k, v) in &otra.coefs {
            *r.coefs.entry(k.clone()).or_insert(0) -= v;
            if r.coefs[&k.clone()] == 0 {
                r.coefs.remove(k);
            }
        }
        r.cte -= otra.cte;
        r
    }
    fn escalar(&self, factor: i128) -> Self {
        let mut r = self.clone();
        for v in r.coefs.values_mut() {
            *v *= factor;
        }
        r.cte *= factor;
        r
    }
    fn negar(&self) -> Self {
        self.escalar(-1)
    }
}

#[derive(Clone, Default)]
struct Limites {
    /// Parámetro → (mínimo, máximo) inclusivos; `None` = sin cota.
    cotas: BTreeMap<String, (Option<i128>, Option<i128>)>,
    /// Valores puntuales excluidos por `param != k`.
    excluidos: BTreeMap<String, Vec<i128>>,
}

impl Limites {
    fn intervalo(&self, nombre: &str) -> (Option<i128>, Option<i128>) {
        self.cotas.get(nombre).copied().unwrap_or((None, None))
    }

    /// Restringe `nombre op constante` (entero). Si no es una cota simple, no
    /// hace nada: ampliar de más sólo pierde precisión, no suena falsamente.
    fn restringir(&mut self, nombre: &str, op: &ast::Operador, k: i128) {
        let entrada = self.cotas.entry(nombre.to_string()).or_insert((None, None));
        match op {
            ast::Operador::Mayor => {
                entrada.0 = Some(entrada.0.map_or(k + 1, |v| v.max(k + 1)));
            }
            ast::Operador::MayorIgual => {
                entrada.0 = Some(entrada.0.map_or(k, |v| v.max(k)));
            }
            ast::Operador::Menor => {
                entrada.1 = Some(entrada.1.map_or(k - 1, |v| v.min(k - 1)));
            }
            ast::Operador::MenorIgual => {
                entrada.1 = Some(entrada.1.map_or(k, |v| v.min(k)));
            }
            ast::Operador::IgualIgual => {
                entrada.0 = Some(entrada.0.map_or(k, |v| v.max(k)));
                entrada.1 = Some(entrada.1.map_or(k, |v| v.min(k)));
            }
            ast::Operador::Diferente => {
                let lista = self.excluidos.entry(nombre.to_string()).or_default();
                if !lista.contains(&k) {
                    lista.push(k);
                }
            }
            _ => {}
        }
    }

    fn negar_condicion_restriccion(&mut self, nombre: &str, op: &ast::Operador, k: i128) -> bool {
        let op_negado = match op {
            ast::Operador::Mayor => ast::Operador::MenorIgual,
            ast::Operador::MayorIgual => ast::Operador::Menor,
            ast::Operador::Menor => ast::Operador::MayorIgual,
            ast::Operador::MenorIgual => ast::Operador::Mayor,
            ast::Operador::IgualIgual => ast::Operador::Diferente,
            ast::Operador::Diferente => ast::Operador::IgualIgual,
            _ => return false,
        };
        self.restringir(nombre, &op_negado, k);
        true
    }

    fn es_vacio(&self) -> bool {
        if self
            .cotas
            .values()
            .any(|(a, b)| matches!((a, b), (Some(x), Some(y)) if x > y))
        {
            return true;
        }
        self.cotas.iter().any(|(nombre, (a, b))| {
            matches!((a, b), (Some(x), Some(y)) if x == y && {
                self.excluidos
                    .get(nombre)
                    .is_some_and(|lista| lista.contains(x))
            })
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum ValorBool {
    Cierto,
    Falso,
    Desconocido,
}

impl ValorBool {
    fn negar(self) -> Self {
        match self {
            ValorBool::Cierto => ValorBool::Falso,
            ValorBool::Falso => ValorBool::Cierto,
            ValorBool::Desconocido => ValorBool::Desconocido,
        }
    }
}

fn a_forma(expr: &ast::Expresion, vars: &BTreeMap<String, FormaLineal>) -> Option<FormaLineal> {
    match expr {
        ast::Expresion::LiteralNumero(n) => Some(FormaLineal::constante(*n as i128)),
        ast::Expresion::Resultado => Some(
            vars.get("resultado")
                .cloned()
                .unwrap_or_else(|| FormaLineal::variable("resultado")),
        ),
        // `anterior(param)` es el valor del parámetro al entrar a la función.
        // En las postcondiciones `vars` trae el valor inicial de cada parámetro
        // bajo `@ini:<nombre>`, aunque el parámetro se haya reasignado.
        ast::Expresion::Anterior(inner) => {
            let interior = match inner.as_ref() {
                ast::Expresion::Grupo(e) => e.as_ref(),
                otra => otra,
            };
            match interior {
                ast::Expresion::Identificador { nombre, .. } => {
                    vars.get(&format!("@ini:{nombre}")).cloned()
                }
                _ => None,
            }
        }
        ast::Expresion::Identificador { nombre, .. } => {
            if let Some(f) = vars.get(nombre) {
                Some(f.clone())
            } else {
                Some(FormaLineal::variable(nombre))
            }
        }
        ast::Expresion::Grupo(e) => a_forma(e, vars),
        ast::Expresion::Unaria {
            operador: ast::OperadorUnario::Negar,
            expr,
        } => Some(a_forma(expr, vars)?.negar()),
        ast::Expresion::Binaria {
            izquierda,
            operador,
            derecha,
        } => {
            let a = a_forma(izquierda, vars)?;
            let b = a_forma(derecha, vars)?;
            match operador {
                ast::Operador::Suma => Some(a.sumar(&b)),
                ast::Operador::Resta => Some(a.restar(&b)),
                ast::Operador::Multiplicacion => {
                    if b.es_constante() {
                        Some(a.escalar(b.cte))
                    } else if a.es_constante() {
                        Some(b.escalar(a.cte))
                    } else {
                        None
                    }
                }
                ast::Operador::Division if b.es_constante() && b.cte != 0 => {
                    if a.es_constante() {
                        Some(FormaLineal::constante(a.cte / b.cte))
                    } else {
                        None
                    }
                }
                ast::Operador::Modulo if b.es_constante() && b.cte != 0 => {
                    if a.es_constante() {
                        Some(FormaLineal::constante(a.cte % b.cte))
                    } else {
                        None
                    }
                }
                _ => None,
            }
        }
        _ => None,
    }
}

fn multiplicar_cota(v: Option<i128>, c: i128) -> Option<i128> {
    match v {
        None => None,
        Some(x) => x.checked_mul(c),
    }
}

fn sumar_cota(a: Option<i128>, b: Option<i128>) -> Option<i128> {
    match (a, b) {
        (Some(x), Some(y)) => x.checked_add(y),
        _ => None,
    }
}

fn intervalo_forma(forma: &FormaLineal, limites: &Limites) -> Option<(Option<i128>, Option<i128>)> {
    let mut min: Option<i128> = Some(forma.cte);
    let mut max: Option<i128> = Some(forma.cte);
    for (nombre, coef) in &forma.coefs {
        let (lo, hi) = limites.intervalo(nombre);
        let (a, b) = if *coef >= 0 {
            (multiplicar_cota(lo, *coef), multiplicar_cota(hi, *coef))
        } else {
            (multiplicar_cota(hi, *coef), multiplicar_cota(lo, *coef))
        };
        // Si una cota era `Some` y el producto desbordó i128, no se puede
        // concluir nada.
        if (lo.is_some() && a.is_none() && *coef >= 0)
            || (hi.is_some() && b.is_none() && *coef >= 0)
            || (hi.is_some() && a.is_none() && *coef < 0)
            || (lo.is_some() && b.is_none() && *coef < 0)
        {
            return None;
        }
        min = sumar_cota(min, a);
        max = sumar_cota(max, b);
    }
    Some((min, max))
}

fn evaluar_comparacion(
    izquierda: &ast::Expresion,
    operador: &ast::Operador,
    derecha: &ast::Expresion,
    vars: &BTreeMap<String, FormaLineal>,
    limites: &Limites,
) -> ValorBool {
    let (Some(a), Some(b)) = (a_forma(izquierda, vars), a_forma(derecha, vars)) else {
        return ValorBool::Desconocido;
    };
    let diff = a.restar(&b);
    // `x != k` (o su negación) permite decidir igualdad/desigualdad cuando la
    // diferencia es un único parámetro con coeficiente no nulo.
    if matches!(
        operador,
        ast::Operador::IgualIgual | ast::Operador::Diferente
    ) && diff.coefs.len() == 1
    {
        let (nombre, coef) = diff.coefs.iter().next().unwrap();
        if *coef != 0 && (-diff.cte) % *coef == 0 {
            let valor = (-diff.cte) / *coef;
            if limites
                .excluidos
                .get(nombre)
                .is_some_and(|lista| lista.contains(&valor))
            {
                return if matches!(operador, ast::Operador::Diferente) {
                    ValorBool::Cierto
                } else {
                    ValorBool::Falso
                };
            }
        }
    }
    let Some((min, max)) = intervalo_forma(&diff, limites) else {
        return ValorBool::Desconocido;
    };
    let resultado = match operador {
        ast::Operador::Mayor => {
            if min.is_some_and(|m| m > 0) {
                Some(true)
            } else if max.is_some_and(|m| m <= 0) {
                Some(false)
            } else {
                None
            }
        }
        ast::Operador::Menor => {
            if max.is_some_and(|m| m < 0) {
                Some(true)
            } else if min.is_some_and(|m| m >= 0) {
                Some(false)
            } else {
                None
            }
        }
        ast::Operador::MayorIgual => {
            if min.is_some_and(|m| m >= 0) {
                Some(true)
            } else if max.is_some_and(|m| m < 0) {
                Some(false)
            } else {
                None
            }
        }
        ast::Operador::MenorIgual => {
            if max.is_some_and(|m| m <= 0) {
                Some(true)
            } else if min.is_some_and(|m| m > 0) {
                Some(false)
            } else {
                None
            }
        }
        ast::Operador::IgualIgual => {
            if min == Some(0) && max == Some(0) {
                Some(true)
            } else if max.is_some_and(|m| m < 0) || min.is_some_and(|m| m > 0) {
                Some(false)
            } else {
                None
            }
        }
        ast::Operador::Diferente => {
            if max.is_some_and(|m| m < 0) || min.is_some_and(|m| m > 0) {
                Some(true)
            } else if min == Some(0) && max == Some(0) {
                Some(false)
            } else {
                None
            }
        }
        _ => None,
    };
    match resultado {
        Some(true) => ValorBool::Cierto,
        Some(false) => ValorBool::Falso,
        None => ValorBool::Desconocido,
    }
}

fn evaluar_condicion(
    expr: &ast::Expresion,
    vars: &BTreeMap<String, FormaLineal>,
    limites: &Limites,
) -> ValorBool {
    match expr {
        ast::Expresion::LiteralBooleano(b) => {
            if *b {
                ValorBool::Cierto
            } else {
                ValorBool::Falso
            }
        }
        ast::Expresion::Grupo(e) => evaluar_condicion(e, vars, limites),
        ast::Expresion::Unaria {
            operador: ast::OperadorUnario::No,
            expr,
        } => evaluar_condicion(expr, vars, limites).negar(),
        ast::Expresion::Binaria {
            izquierda,
            operador: ast::Operador::Y,
            derecha,
        } => match evaluar_condicion(izquierda, vars, limites) {
            ValorBool::Falso => ValorBool::Falso,
            ValorBool::Cierto => evaluar_condicion(derecha, vars, limites),
            ValorBool::Desconocido => match evaluar_condicion(derecha, vars, limites) {
                ValorBool::Falso => ValorBool::Falso,
                _ => ValorBool::Desconocido,
            },
        },
        ast::Expresion::Binaria {
            izquierda,
            operador: ast::Operador::O,
            derecha,
        } => match evaluar_condicion(izquierda, vars, limites) {
            ValorBool::Cierto => ValorBool::Cierto,
            ValorBool::Falso => evaluar_condicion(derecha, vars, limites),
            ValorBool::Desconocido => match evaluar_condicion(derecha, vars, limites) {
                ValorBool::Cierto => ValorBool::Cierto,
                _ => ValorBool::Desconocido,
            },
        },
        ast::Expresion::Binaria {
            izquierda,
            operador,
            derecha,
        } => evaluar_comparacion(izquierda, operador, derecha, vars, limites),
        _ => ValorBool::Desconocido,
    }
}

/// Intenta extraer `param op constante` de una condición para acotar el intervalo.
fn restriccion_simple(
    expr: &ast::Expresion,
    vars: &BTreeMap<String, FormaLineal>,
    limites: &Limites,
) -> Option<(String, ast::Operador, i128)> {
    let ast::Expresion::Binaria {
        izquierda,
        operador,
        derecha,
    } = expr
    else {
        return None;
    };
    let op = match operador {
        ast::Operador::Mayor
        | ast::Operador::Menor
        | ast::Operador::MayorIgual
        | ast::Operador::MenorIgual
        | ast::Operador::IgualIgual
        | ast::Operador::Diferente => operador.clone(),
        _ => return None,
    };
    let (a, b) = (a_forma(izquierda, vars)?, a_forma(derecha, vars)?);
    let (forma_var, forma_cte, invertir) = if a.es_constante() && b.coefs.len() == 1 {
        (b, a, true)
    } else if b.es_constante() && a.coefs.len() == 1 {
        (a, b, false)
    } else {
        return None;
    };
    let (nombre, coef) = forma_var.coefs.iter().next()?;
    if *coef != 1 || !forma_cte.coefs.is_empty() {
        return None;
    }
    let _ = limites;
    let op_final = if invertir {
        match op {
            ast::Operador::Mayor => ast::Operador::Menor,
            ast::Operador::Menor => ast::Operador::Mayor,
            ast::Operador::MayorIgual => ast::Operador::MenorIgual,
            ast::Operador::MenorIgual => ast::Operador::MayorIgual,
            otro => otro,
        }
    } else {
        op
    };
    // a_forma de un parámetro deja cte=0; la constante buscada es la del otro lado.
    let k = forma_cte.cte - forma_var.cte;
    Some((nombre.clone(), op_final, k))
}

fn aplicar_restricciones(
    expr: &ast::Expresion,
    vars: &BTreeMap<String, FormaLineal>,
    limites: &mut Limites,
) {
    match expr {
        ast::Expresion::Grupo(e) => aplicar_restricciones(e, vars, limites),
        ast::Expresion::Binaria {
            izquierda,
            operador: ast::Operador::Y,
            derecha,
        } => {
            aplicar_restricciones(izquierda, vars, limites);
            aplicar_restricciones(derecha, vars, limites);
        }
        otra => {
            if let Some((nombre, op, k)) = restriccion_simple(otra, vars, limites) {
                limites.restringir(&nombre, &op, k);
            }
        }
    }
}

fn aplicar_restriccion_negada(
    expr: &ast::Expresion,
    vars: &BTreeMap<String, FormaLineal>,
    limites: &mut Limites,
) {
    match expr {
        ast::Expresion::Grupo(e) => aplicar_restriccion_negada(e, vars, limites),
        ast::Expresion::Unaria {
            operador: ast::OperadorUnario::No,
            expr,
        } => aplicar_restricciones(expr, vars, limites),
        ast::Expresion::Binaria {
            izquierda,
            operador: ast::Operador::O,
            derecha,
        } => {
            aplicar_restriccion_negada(izquierda, vars, limites);
            aplicar_restriccion_negada(derecha, vars, limites);
        }
        otra => {
            if let Some((nombre, op, k)) = restriccion_simple(otra, vars, limites) {
                limites.negar_condicion_restriccion(&nombre, &op, k);
            }
        }
    }
}

#[derive(Clone)]
struct Estado {
    vars: BTreeMap<String, FormaLineal>,
    limites: Limites,
}

/// Camino de retorno: valor de `resultado`, estado de variables y cotas.
type Retorno = (FormaLineal, BTreeMap<String, FormaLineal>, Limites);

/// Aplica una sentencia del subconjunto recto (variables/asignaciones) al
/// estado simbólico. Devuelve `false` si no es del subconjunto.
fn aplicar_sentencia_simple(stmt: &ast::Declaracion, estado: &mut Estado) -> bool {
    match stmt {
        ast::Declaracion::Variable { nombre, valor, .. } => {
            if let Some(e) = valor {
                let Some(f) = a_forma(e, &estado.vars) else {
                    return false;
                };
                estado.vars.insert(nombre.clone(), f);
            }
            true
        }
        ast::Declaracion::Asignacion { nombre, valor, .. } => {
            let Some(f) = a_forma(valor, &estado.vars) else {
                return false;
            };
            estado.vars.insert(nombre.clone(), f);
            true
        }
        ast::Declaracion::Expresion(_) => true,
        _ => false,
    }
}

/// Desenrolla un `mientras` con cuerpo recto y condición constante (por
/// ejemplo `mientras (i < 5)` con `i` inicializado en una constante). Si el
/// cuerpo tiene `si`/`retornar`/llamadas o la condición no se resuelve, no
/// aplica. Devuelve `false` si no se puede garantizar la terminación o el
/// cuerpo no es del subconjunto.
fn ejecutar_mientras_simple(
    condicion: &ast::Expresion,
    bloque: &[ast::Declaracion],
    estado: &mut Estado,
) -> bool {
    if !bloque.iter().all(|s| {
        matches!(
            s,
            ast::Declaracion::Variable { .. }
                | ast::Declaracion::Asignacion { .. }
                | ast::Declaracion::Expresion(_)
        )
    }) {
        return false;
    }
    for _ in 0..1024 {
        match evaluar_condicion(condicion, &estado.vars, &estado.limites) {
            ValorBool::Falso => return true,
            ValorBool::Desconocido => return false,
            ValorBool::Cierto => {
                for stmt in bloque {
                    if !aplicar_sentencia_simple(stmt, estado) {
                        return false;
                    }
                }
            }
        }
    }
    false
}

fn ejecutar_cuerpo(
    cuerpo: &[ast::Declaracion],
    estado: Estado,
    retornos: &mut Vec<Retorno>,
    caminos: &mut usize,
) -> bool {
    if *caminos > 32 {
        return false;
    }
    let mut estado = estado;
    let mut i = 0usize;
    while i < cuerpo.len() {
        match &cuerpo[i] {
            ast::Declaracion::Variable { nombre, valor, .. } => {
                if let Some(e) = valor {
                    let Some(f) = a_forma(e, &estado.vars) else {
                        return false;
                    };
                    estado.vars.insert(nombre.clone(), f);
                }
            }
            ast::Declaracion::Asignacion { nombre, valor, .. } => {
                let Some(f) = a_forma(valor, &estado.vars) else {
                    return false;
                };
                estado.vars.insert(nombre.clone(), f);
            }
            ast::Declaracion::Si {
                condicion,
                bloque_verdadero,
                bloque_falso,
            } => {
                let valor = evaluar_condicion(condicion, &estado.vars, &estado.limites);
                let resto = &cuerpo[i + 1..];
                let mut ramas: Vec<(Vec<ast::Declaracion>, Estado)> = Vec::new();
                match valor {
                    ValorBool::Cierto => {
                        let mut declaraciones = bloque_verdadero.clone();
                        declaraciones.extend_from_slice(resto);
                        ramas.push((declaraciones, estado.clone()));
                    }
                    ValorBool::Falso => {
                        let mut declaraciones = bloque_falso.clone().unwrap_or_default();
                        declaraciones.extend_from_slice(resto);
                        ramas.push((declaraciones, estado.clone()));
                    }
                    ValorBool::Desconocido => {
                        *caminos += 1;
                        let mut limite_c = estado.limites.clone();
                        aplicar_restricciones(condicion, &estado.vars, &mut limite_c);
                        if !limite_c.es_vacio() {
                            let mut declaraciones = bloque_verdadero.clone();
                            declaraciones.extend_from_slice(resto);
                            let mut e_c = estado.clone();
                            e_c.limites = limite_c;
                            ramas.push((declaraciones, e_c));
                        }
                        let mut limite_f = estado.limites.clone();
                        aplicar_restriccion_negada(condicion, &estado.vars, &mut limite_f);
                        if !limite_f.es_vacio() {
                            let mut declaraciones = bloque_falso.clone().unwrap_or_default();
                            declaraciones.extend_from_slice(resto);
                            let mut e_f = estado.clone();
                            e_f.limites = limite_f;
                            ramas.push((declaraciones, e_f));
                        }
                    }
                }
                if ramas.is_empty() {
                    return false;
                }
                for (declaraciones, estado_rama) in ramas {
                    if !ejecutar_cuerpo(&declaraciones, estado_rama, retornos, caminos) {
                        return false;
                    }
                }
                return true;
            }
            ast::Declaracion::Mientras { condicion, bloque } => {
                if !ejecutar_mientras_simple(condicion, bloque, &mut estado) {
                    return false;
                }
            }
            ast::Declaracion::Para {
                inicializacion,
                condicion,
                incremento,
                bloque,
            } => {
                if let Some(inicio) = inicializacion {
                    if !aplicar_sentencia_simple(inicio, &mut estado) {
                        return false;
                    }
                }
                let Some(condicion_loop) = condicion.as_deref() else {
                    return false;
                };
                let mut cuerpo_bucle = bloque.clone();
                match incremento {
                    Some(inc) => cuerpo_bucle.push(inc.as_ref().clone()),
                    None => return false,
                }
                if !ejecutar_mientras_simple(condicion_loop, &cuerpo_bucle, &mut estado) {
                    return false;
                }
            }
            ast::Declaracion::Repetir { cantidad, bloque } => {
                let Some(forma) = a_forma(cantidad, &estado.vars) else {
                    return false;
                };
                if !forma.es_constante() || forma.cte < 0 || forma.cte > 1024 {
                    return false;
                }
                for _ in 0..forma.cte {
                    for stmt in bloque {
                        if !aplicar_sentencia_simple(stmt, &mut estado) {
                            return false;
                        }
                    }
                }
            }
            ast::Declaracion::Retornar { valor } => {
                let Some(e) = valor else {
                    return false;
                };
                let Some(f) = a_forma(e, &estado.vars) else {
                    return false;
                };
                retornos.push((f, estado.vars.clone(), estado.limites.clone()));
                return true;
            }
            ast::Declaracion::Expresion(_) => {}
            _ => return false,
        }
        i += 1;
    }
    // Camino que cae al final del cuerpo sin `retornar`: no lo cubrimos.
    false
}

pub(crate) enum VeredictoSimbolico {
    Demostrado { caminos: usize },
    Falso { mensaje: String, camino: String },
    PrecondicionImposible,
    NoAplica,
}

/// Verifica simbólicamente `postcondiciones` para funciones del subconjunto.
pub(crate) fn verificar_simbolico(
    nombre: &str,
    parametros: &[ast::Parametro],
    precondiciones: &[ast::Contrato],
    postcondiciones: &[ast::Contrato],
    cuerpo: &[ast::Declaracion],
) -> VeredictoSimbolico {
    let mut vars_iniciales: BTreeMap<String, FormaLineal> = BTreeMap::new();
    for p in parametros {
        vars_iniciales.insert(p.nombre.clone(), FormaLineal::variable(&p.nombre));
    }
    let mut limites = Limites::default();
    for pre in precondiciones {
        aplicar_restricciones(&pre.condicion, &vars_iniciales, &mut limites);
    }
    if limites.es_vacio() {
        // Precondiciones contradictorias: no hay entrada válida que probar.
        return VeredictoSimbolico::PrecondicionImposible;
    }
    let estado = Estado {
        vars: vars_iniciales.clone(),
        limites: limites.clone(),
    };
    let mut retornos: Vec<Retorno> = Vec::new();
    let mut caminos = 1usize;
    let correcto = ejecutar_cuerpo(cuerpo, estado, &mut retornos, &mut caminos);
    if !correcto || retornos.is_empty() {
        return VeredictoSimbolico::NoAplica;
    }
    let mut todos_ciertos = true;
    for (resultado, vars_ret, limites_ret) in &retornos {
        let mut vars = vars_ret.clone();
        vars.insert("resultado".to_string(), resultado.clone());
        for (nombre, inicial) in &vars_iniciales {
            vars.insert(format!("@ini:{nombre}"), inicial.clone());
        }
        for post in postcondiciones {
            match evaluar_condicion(&post.condicion, &vars, limites_ret) {
                ValorBool::Cierto => {}
                ValorBool::Falso => {
                    let descripcion = post
                        .mensaje
                        .clone()
                        .unwrap_or_else(|| "postcondición falsa".to_string());
                    let camino = format!("{nombre}: resultado = {}", describir_forma(resultado));
                    return VeredictoSimbolico::Falso {
                        mensaje: descripcion,
                        camino,
                    };
                }
                ValorBool::Desconocido => todos_ciertos = false,
            }
        }
    }
    if todos_ciertos {
        VeredictoSimbolico::Demostrado { caminos }
    } else {
        VeredictoSimbolico::NoAplica
    }
}

fn describir_forma(f: &FormaLineal) -> String {
    let mut partes: Vec<String> = Vec::new();
    for (nombre, coef) in &f.coefs {
        if *coef == 1 {
            partes.push(nombre.clone());
        } else if *coef == -1 {
            partes.push(format!("-{nombre}"));
        } else {
            partes.push(format!("{coef}*{nombre}"));
        }
    }
    if f.cte != 0 || partes.is_empty() {
        if f.cte >= 0 && !partes.is_empty() {
            partes.push(format!("+ {}", f.cte));
        } else {
            partes.push(format!("{}", f.cte));
        }
    }
    partes.join(" ")
}
