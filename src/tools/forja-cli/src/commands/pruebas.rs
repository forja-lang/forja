//! Comandos de pruebas.

use super::contratos_simbolico::{verificar_simbolico, VeredictoSimbolico};
use super::*;

/// forja test [archivo.fa] — Ejecuta tests (funciones marcadas con @test)
/// Si no se especifica archivo, busca todos los .fa en ejemplos/
pub(crate) fn cmd_test(args: &[String]) {
    rechazar_flags(args);
    let archivos: Vec<String> = if args.is_empty() {
        // Buscar todos los .fa en ejemplos/
        let directorio = Path::new("ejemplos");
        if directorio.is_dir() {
            match std::fs::read_dir(directorio) {
                Ok(entries) => entries
                    .filter_map(|e| e.ok())
                    .filter(|e| e.path().extension().map(|ext| ext == "fa").unwrap_or(false))
                    .map(|e| e.path().to_string_lossy().to_string())
                    .collect(),
                Err(_) => {
                    eprintln!("No se pudo leer el directorio ejemplos/");
                    process::exit(1);
                }
            }
        } else {
            eprintln!("No se encontró el directorio ejemplos/");
            process::exit(1);
        }
    } else {
        vec![args[0].clone()]
    };

    if let Err(e) = cmd_test_ejecutar(archivos) {
        eprintln!("{}", e);
        process::exit(1);
    }
}

pub(crate) fn cmd_test_ejecutar(archivos: Vec<String>) -> Result<(), String> {
    let mut total_pasados = 0;
    let mut total_fallidos = 0;
    let inicio = std::time::Instant::now();

    for archivo in &archivos {
        let codigo = forja::leer_archivo_con_limite(archivo, forja::MAX_ARCHIVO_DEFAULT_MB)?;

        // FASE 1: Lexer (inline como los demás cmd_*)
        let mut lexer = lexer::Lexer::nuevo(&codigo);
        let tokens = match lexer.tokenize() {
            Ok(t) => t,
            Err(errores) => {
                for err in &errores {
                    eprintln!("{}", err);
                }
                total_fallidos += 1;
                continue;
            }
        };

        // FASE 2-3: Parser
        let mut parser = parser::Parser::nuevo(tokens);
        let programa = match parser.parsear() {
            Ok(p) => p,
            Err(errores) => {
                for err in &errores {
                    eprintln!("{}", err);
                }
                total_fallidos += 1;
                continue;
            }
        };

        // FASE 4: Type Checker
        let mut verificador = semantics::TipoChecker::nuevo();
        if let Err(errores) = verificador.analizar(&programa) {
            for err in &errores {
                eprintln!("{}", err);
            }
            total_fallidos += 1;
            continue;
        }

        // FASE 5: Borrow Checker
        let mut checker =
            semantics::PrestamoChecker::con_estricto(forja::config::actual().estricto);
        if let Err(errores) = checker.analizar(&programa) {
            for err in &errores {
                eprintln!("{}", err);
            }
            total_fallidos += 1;
            continue;
        }

        // FASE 6: Transpilador a Rust (sin fn main automático para tests)
        let mut transpiler = transpiler::Transpiler::nuevo();
        transpiler.saltar_principal = true;
        let rust_code = match transpiler.transpilar(&programa) {
            Ok(codigo) => codigo,
            Err(errores) => {
                for err in &errores {
                    eprintln!("{}", err);
                }
                total_fallidos += 1;
                continue;
            }
        };

        // Recolectar funciones con @test
        let tests: Vec<&Declaracion> = programa
            .declaraciones
            .iter()
            .filter(|d| {
                if let Declaracion::Funcion { atributos, .. } = d {
                    atributos.iter().any(|a| a.nombre == "test")
                } else {
                    false
                }
            })
            .collect();

        if tests.is_empty() {
            println!("  ⚠️  No se encontraron funciones con @test en {}", archivo);
            continue;
        }

        println!("\n🔬 Ejecutando tests en {} ...", archivo);
        for test in &tests {
            if let Declaracion::Funcion { nombre, .. } = test {
                print!("  🧪 {} ... ", nombre);
                // Forzar flush para ver el progreso
                use std::io::Write;
                let _ = std::io::stdout().flush();

                match ejecutar_test(test, &rust_code) {
                    Ok(()) => {
                        println!("{}✅ ok{}", color::VERDE, color::REINICIO);
                        total_pasados += 1;
                    }
                    Err(mensaje) => {
                        println!("{}❌ FAILED{}", color::ROJO, color::REINICIO);
                        println!("    {}", mensaje);
                        total_fallidos += 1;
                    }
                }
            }
        }
    }

    let duracion = inicio.elapsed();
    let total = total_pasados + total_fallidos;
    println!("\n{}", "=".repeat(50));
    println!(
        "  📊 Resultados: {} pasados, {} fallidos (de {} totales)",
        total_pasados, total_fallidos, total
    );
    println!("  ⏱  Tiempo total: {:?}", duracion);
    println!("{}", "=".repeat(50));

    if total_fallidos > 0 {
        Err("Algunos tests fallaron".to_string())
    } else {
        Ok(())
    }
}

/// Ejecuta un test individual transpilando a Rust, compilando con rustc y ejecutando
pub(crate) fn ejecutar_test(test_fn: &Declaracion, rust_code: &str) -> Result<(), String> {
    let nombre = if let Declaracion::Funcion { nombre, .. } = test_fn {
        nombre.clone()
    } else {
        return Err("No es una función".to_string());
    };

    // Quitar #[test] porque rustc sin --test no reconoce funciones marcadas
    let rust_clean = rust_code
        .lines()
        .filter(|linea| linea.trim() != "#[test]")
        .collect::<Vec<_>>()
        .join("\n");

    // El transpilador no genera fn main() (saltar_main = true),
    // así que añadimos uno que llame a la función de test.
    let test_program = format!("{}\nfn main() {{\n    {}();\n}}\n", rust_clean, nombre);

    // Escribir a archivo temporal y compilar con rustc
    let directorio_temporal = std::env::temp_dir().join("forja_test");
    std::fs::create_dir_all(&directorio_temporal)
        .map_err(|e| format!("Error creando dir temp: {}", e))?;
    let rs_archivo = directorio_temporal.join("test.rs");
    std::fs::write(&rs_archivo, &test_program)
        .map_err(|e| format!("Error escribiendo test.rs: {}", e))?;

    // Compilar con rustc
    let salida = std::process::Command::new("rustc")
        .arg(&rs_archivo)
        .arg("-o")
        .arg(directorio_temporal.join("test.exe"))
        .output()
        .map_err(|e| format!("Error al ejecutar rustc: {}. ¿Está instalado?", e))?;

    if !salida.status.success() {
        let stderr = String::from_utf8_lossy(&salida.stderr);
        return Err(format!("Error de compilación:\n{}", stderr));
    }

    // Ejecutar el binario de test
    let salida = std::process::Command::new(directorio_temporal.join("test.exe"))
        .output()
        .map_err(|e| format!("Error al ejecutar test: {}", e))?;

    if salida.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&salida.stderr);
        let stdout = String::from_utf8_lossy(&salida.stdout);
        let mut mensaje = String::new();
        if !stdout.is_empty() {
            mensaje.push_str(&stdout);
        }
        if !stderr.is_empty() {
            if !mensaje.is_empty() {
                mensaje.push('\n');
            }
            mensaje.push_str(&stderr);
        }
        if mensaje.is_empty() {
            mensaje = "Test falló (código de salida no cero)".to_string();
        }
        Err(mensaje)
    }
}

// ============================================================================
// `forja contratos <archivo.fa>` — contraejemplos a `asegura` con entradas
// aleatorias deterministas que cumplen `requiere` (subconjunto acotado).
// ============================================================================

/// Valores "interesantes" para generar entradas; incluye bordes típicos.
const VALORES_CONTRATO: [i64; 12] = [-3, -2, -1, 0, 1, 2, 3, 4, 5, 10, 100, 1000];

/// LCG determinista para que los contraejemplos sean reproducibles.
fn siguiente_azar(estado: &mut u64) -> u64 {
    *estado = estado
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    *estado >> 33
}

/// `forja contratos <archivo.fa>`: busca violaciones de `asegura` ejecutando
/// la función con entradas aleatorias que cumplen `requiere`.
pub(crate) fn cmd_contratos(args: &[String]) {
    rechazar_flags(args);
    let Some(ruta) = args.first() else {
        eprintln!("Uso: forja contratos <archivo.fa>");
        process::exit(1);
    };
    let codigo = match forja::leer_archivo_con_limite(ruta, forja::MAX_ARCHIVO_DEFAULT_MB) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}");
            process::exit(1);
        }
    };
    // Para archivos con `importar`, resolver módulos desde la raíz del proyecto
    // (o el directorio del archivo) en cada ejecución del candidato.
    let directorio_raiz = if codigo.contains("importar") {
        let directorio_archivo = std::path::Path::new(ruta)
            .parent()
            .unwrap_or(std::path::Path::new("."))
            .to_path_buf();
        let mut raiz = None;
        for ancestro in directorio_archivo.ancestors() {
            if ancestro.join("library").exists() || ancestro.join("stdlib").exists() {
                raiz = Some(ancestro.to_path_buf());
                break;
            }
        }
        // Si el archivo está fuera del repo (p. ej. un temporal), probar desde
        // el directorio actual, que es donde suele estar la raíz del proyecto.
        if raiz.is_none() {
            if let Ok(actual) = std::env::current_dir() {
                for ancestro in actual.ancestors() {
                    if ancestro.join("library").exists() || ancestro.join("stdlib").exists() {
                        raiz = Some(ancestro.to_path_buf());
                        break;
                    }
                }
            }
        }
        Some(raiz.unwrap_or(directorio_archivo))
    } else {
        None
    };
    let mut lexer = lexer::Lexer::nuevo(&codigo);
    let tokens = match lexer.tokenize() {
        Ok(t) => t,
        Err(errores) => {
            for e in &errores {
                eprintln!("{e}");
            }
            process::exit(1);
        }
    };
    let mut parser = parser::Parser::nuevo(tokens);
    let programa = match parser.parsear() {
        Ok(p) => p,
        Err(errores) => {
            for e in &errores {
                eprintln!("{e}");
            }
            process::exit(1);
        }
    };

    let mut funciones_probadas = 0usize;
    let mut demostradas = 0usize;
    let mut total_casos = 0usize;
    let mut fallos = 0usize;
    for decl in &programa.declaraciones {
        let Declaracion::Funcion {
            nombre,
            parametros,
            tipo_retorno,
            cuerpo,
            precondiciones,
            postcondiciones,
            ..
        } = decl
        else {
            continue;
        };
        if postcondiciones.is_empty() {
            continue;
        }
        if !matches!(tipo_retorno, None | Some(ast::Tipo::Entero)) {
            continue;
        }
        if !parametros
            .iter()
            .all(|p| matches!(p.tipo, Some(ast::Tipo::Entero)))
        {
            continue;
        }
        let nombres_param: Vec<String> = parametros.iter().map(|p| p.nombre.clone()).collect();
        let precondiciones_validas = precondiciones
            .iter()
            .all(|c| expresion_condicion_soportada(&c.condicion, &nombres_param));
        if !precondiciones_validas {
            continue;
        }
        match verificar_simbolico(nombre, parametros, precondiciones, postcondiciones, cuerpo) {
            VeredictoSimbolico::Demostrado { caminos } => {
                println!("✅ {nombre}: demostrado simbólicamente ({caminos} camino(s))");
                demostradas += 1;
                continue;
            }
            VeredictoSimbolico::Falso { mensaje, camino } => {
                println!("❌ {nombre}: demostrado falso simbólicamente ({camino}): {mensaje}");
                fallos += 1;
                continue;
            }
            VeredictoSimbolico::PrecondicionImposible => {
                println!("⚠️  {nombre}: precondición contradictoria (no hay entradas válidas)");
                continue;
            }
            VeredictoSimbolico::NoAplica => {}
        }
        if !cuerpo_sin_efectos(cuerpo) {
            continue;
        }
        let semilla = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            nombre.hash(&mut h);
            h.finish()
        };
        let casos =
            candidatos_contrato(nombres_param.len(), semilla, precondiciones, &nombres_param);
        if casos.is_empty() {
            continue;
        }
        funciones_probadas += 1;
        let mut fallo_encontrado = false;
        let mut ejecutados = 0usize;
        for args in &casos {
            let llamada = format!(
                "{nombre}({})",
                args.iter()
                    .map(i64::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            ejecutados += 1;
            total_casos += 1;
            match ejecutar_candidato(&codigo, &llamada, directorio_raiz.as_deref()) {
                Ok(_) => {}
                Err(e) if e.contains("contrato violado") => {
                    let (minimos, error_min) = reducir_contraejemplo(
                        &codigo,
                        nombre,
                        &nombres_param,
                        precondiciones,
                        args,
                        &e,
                        directorio_raiz.as_deref(),
                    );
                    println!(
                        "❌ {nombre}({}) viola un contrato: {error_min}",
                        minimos
                            .iter()
                            .map(i64::to_string)
                            .collect::<Vec<_>>()
                            .join(", ")
                    );
                    fallos += 1;
                    fallo_encontrado = true;
                    break;
                }
                Err(_) => {
                    // Error de ejecución que no es del contrato (p. ej. overflow):
                    // no es un contraejemplo de `asegura`.
                }
            }
        }
        if !fallo_encontrado {
            println!("✅ {nombre}: {ejecutados} casos sin violar asegura");
        }
    }
    println!(
        "\nContratos: {funciones_probadas} funciones probadas, {demostradas} demostradas simbólicamente, {total_casos} casos, {fallos} contraejemplos"
    );
    if fallos > 0 {
        process::exit(1);
    }
}

/// Ejecuta una llamada con contratos activos; resuelve `importar` si hace falta.
fn ejecutar_candidato(
    codigo: &str,
    llamada: &str,
    directorio_raiz: Option<&std::path::Path>,
) -> Result<(), String> {
    let programa = format!("{codigo}\n{llamada}\n");
    let mut cfg = forja::config::actual();
    cfg.contratos = true;
    let sesion = forja::config::Sesion::nueva(cfg);
    let (bytecode, contratos) = if let Some(raiz) = directorio_raiz {
        forja::compilar_pipeline_completa_desde_con_sesion(&programa, raiz, &sesion)?
    } else {
        forja::compilar_pipeline_completa_con_sesion(&programa, &sesion)?
    };
    let mut vm = forja::vm_fast::ForjaFast::nuevo();
    vm.contratos = contratos;
    vm.verificar_contratos = sesion.contratos();
    vm.fijar_max_inst(10_000_000_000);
    vm.cargar_bytecode(bytecode);
    // Sin `volcar_salida` en error: la salida del código de nivel superior
    // del archivo no debe ensuciar el informe de contraejemplos.
    vm.ejecutar().map_err(|e| format!("{e}"))
}

/// Ejecuta `nombre(args)` con contratos activos y devuelve el error si viola.
fn viola_contrato(
    codigo: &str,
    nombre: &str,
    args: &[i64],
    directorio_raiz: Option<&std::path::Path>,
) -> Option<String> {
    let llamada = format!(
        "{nombre}({})",
        args.iter()
            .map(i64::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    );
    match ejecutar_candidato(codigo, &llamada, directorio_raiz) {
        Ok(_) => None,
        Err(e) if e.contains("contrato violado") => Some(e),
        Err(_) => None,
    }
}

fn cumple_precondiciones(
    precondiciones: &[ast::Contrato],
    nombres: &[String],
    args: &[i64],
) -> bool {
    let mut valores = std::collections::HashMap::new();
    for (n, a) in nombres.iter().zip(args.iter()) {
        valores.insert(n.clone(), *a);
    }
    precondiciones
        .iter()
        .all(|c| evaluar_condicion_contrato(&c.condicion, &valores).unwrap_or(false))
}

/// Achica un contraejemplo hacia valores más chicos (mismo signo o cero),
/// manteniendo la precondición y la violación de contrato (ítem 6c).
fn reducir_contraejemplo(
    codigo: &str,
    nombre: &str,
    nombres: &[String],
    precondiciones: &[ast::Contrato],
    args: &[i64],
    error_inicial: &str,
    directorio_raiz: Option<&std::path::Path>,
) -> (Vec<i64>, String) {
    let mut actual = args.to_vec();
    let mut error = error_inicial.to_string();
    for _ in 0..8 {
        let mut cambio = false;
        for i in 0..actual.len() {
            let valor = actual[i];
            if valor == 0 {
                continue;
            }
            let mut candidatos = vec![0i64, valor / 2, valor - valor.signum()];
            candidatos.sort_by_key(|v| v.unsigned_abs());
            candidatos.dedup();
            for candidato in candidatos {
                if candidato == valor || candidato.unsigned_abs() >= valor.unsigned_abs() {
                    continue;
                }
                let mut prueba = actual.clone();
                prueba[i] = candidato;
                if !cumple_precondiciones(precondiciones, nombres, &prueba) {
                    continue;
                }
                if let Some(e) = viola_contrato(codigo, nombre, &prueba, directorio_raiz) {
                    actual = prueba;
                    error = e;
                    cambio = true;
                    break;
                }
            }
            if cambio {
                break;
            }
        }
        if !cambio {
            break;
        }
    }
    (actual, error)
}

/// ¿La condición usa solo el subconjunto evaluable (parámetros Entero,
/// literales, aritmética, comparaciones y lógica)?
fn expresion_condicion_soportada(expr: &ast::Expresion, params: &[String]) -> bool {
    match expr {
        ast::Expresion::LiteralBooleano(_) => true,
        ast::Expresion::Grupo(e) => expresion_condicion_soportada(e, params),
        ast::Expresion::Unaria {
            operador: ast::OperadorUnario::No,
            expr,
        } => expresion_condicion_soportada(expr, params),
        ast::Expresion::Binaria {
            izquierda,
            operador,
            derecha,
        } => match operador {
            ast::Operador::Y | ast::Operador::O => {
                expresion_condicion_soportada(izquierda, params)
                    && expresion_condicion_soportada(derecha, params)
            }
            ast::Operador::Mayor
            | ast::Operador::Menor
            | ast::Operador::MayorIgual
            | ast::Operador::MenorIgual
            | ast::Operador::IgualIgual
            | ast::Operador::Diferente => {
                expresion_entera_soportada(izquierda, params)
                    && expresion_entera_soportada(derecha, params)
            }
            _ => false,
        },
        _ => false,
    }
}

fn expresion_entera_soportada(expr: &ast::Expresion, params: &[String]) -> bool {
    match expr {
        ast::Expresion::LiteralNumero(_) => true,
        ast::Expresion::Identificador { nombre, .. } => params.iter().any(|p| p == nombre),
        ast::Expresion::Grupo(e) => expresion_entera_soportada(e, params),
        ast::Expresion::Unaria {
            operador: ast::OperadorUnario::Negar,
            expr,
        } => expresion_entera_soportada(expr, params),
        ast::Expresion::Binaria {
            izquierda,
            operador,
            derecha,
        } => {
            matches!(
                operador,
                ast::Operador::Suma
                    | ast::Operador::Resta
                    | ast::Operador::Multiplicacion
                    | ast::Operador::Division
                    | ast::Operador::Modulo
            ) && expresion_entera_soportada(izquierda, params)
                && expresion_entera_soportada(derecha, params)
        }
        _ => false,
    }
}

fn evaluar_entero_contrato(
    expr: &ast::Expresion,
    valores: &std::collections::HashMap<String, i64>,
) -> Option<i64> {
    match expr {
        ast::Expresion::LiteralNumero(n) => Some(*n),
        ast::Expresion::Identificador { nombre, .. } => valores.get(nombre).copied(),
        ast::Expresion::Grupo(e) => evaluar_entero_contrato(e, valores),
        ast::Expresion::Unaria {
            operador: ast::OperadorUnario::Negar,
            expr,
        } => evaluar_entero_contrato(expr, valores)?.checked_neg(),
        ast::Expresion::Binaria {
            izquierda,
            operador,
            derecha,
        } => {
            let a = evaluar_entero_contrato(izquierda, valores)?;
            let b = evaluar_entero_contrato(derecha, valores)?;
            match operador {
                ast::Operador::Suma => a.checked_add(b),
                ast::Operador::Resta => a.checked_sub(b),
                ast::Operador::Multiplicacion => a.checked_mul(b),
                ast::Operador::Division => a.checked_div(b),
                ast::Operador::Modulo => a.checked_rem(b),
                _ => None,
            }
        }
        _ => None,
    }
}

fn evaluar_condicion_contrato(
    expr: &ast::Expresion,
    valores: &std::collections::HashMap<String, i64>,
) -> Option<bool> {
    match expr {
        ast::Expresion::LiteralBooleano(b) => Some(*b),
        ast::Expresion::Grupo(e) => evaluar_condicion_contrato(e, valores),
        ast::Expresion::Unaria {
            operador: ast::OperadorUnario::No,
            expr,
        } => Some(!evaluar_condicion_contrato(expr, valores)?),
        ast::Expresion::Binaria {
            izquierda,
            operador,
            derecha,
        } => match operador {
            ast::Operador::Y => {
                let a = evaluar_condicion_contrato(izquierda, valores)?;
                if !a {
                    Some(false)
                } else {
                    evaluar_condicion_contrato(derecha, valores)
                }
            }
            ast::Operador::O => {
                let a = evaluar_condicion_contrato(izquierda, valores)?;
                if a {
                    Some(true)
                } else {
                    evaluar_condicion_contrato(derecha, valores)
                }
            }
            _ => {
                let a = evaluar_entero_contrato(izquierda, valores)?;
                let b = evaluar_entero_contrato(derecha, valores)?;
                match operador {
                    ast::Operador::Mayor => Some(a > b),
                    ast::Operador::Menor => Some(a < b),
                    ast::Operador::MayorIgual => Some(a >= b),
                    ast::Operador::MenorIgual => Some(a <= b),
                    ast::Operador::IgualIgual => Some(a == b),
                    ast::Operador::Diferente => Some(a != b),
                    _ => None,
                }
            }
        },
        _ => None,
    }
}

/// Cuerpo sin llamadas, métodos, bucles, I/O ni construcción de datos:
/// así la única forma de fallar es violar un contrato.
fn cuerpo_sin_efectos(cuerpo: &[Declaracion]) -> bool {
    cuerpo.iter().all(declaracion_sin_efectos)
}

fn declaracion_sin_efectos(d: &Declaracion) -> bool {
    match d {
        Declaracion::Variable { valor, .. } => valor.as_ref().is_none_or(expresion_sin_efectos),
        Declaracion::Asignacion { valor, .. } => expresion_sin_efectos(valor),
        Declaracion::Retornar { valor } => valor.as_ref().is_none_or(expresion_sin_efectos),
        Declaracion::Si {
            condicion,
            bloque_verdadero,
            bloque_falso,
        } => {
            expresion_sin_efectos(condicion)
                && cuerpo_sin_efectos(bloque_verdadero)
                && bloque_falso.as_ref().is_none_or(|b| cuerpo_sin_efectos(b))
        }
        Declaracion::Expresion(e) => expresion_sin_efectos(e),
        _ => false,
    }
}

fn expresion_sin_efectos(e: &ast::Expresion) -> bool {
    match e {
        ast::Expresion::LiteralNumero(_)
        | ast::Expresion::LiteralDecimal(_)
        | ast::Expresion::LiteralTexto(_)
        | ast::Expresion::LiteralBooleano(_)
        | ast::Expresion::LiteralNulo
        | ast::Expresion::Identificador { .. } => true,
        ast::Expresion::Grupo(x) => expresion_sin_efectos(x),
        ast::Expresion::Unaria { expr, .. } => expresion_sin_efectos(expr),
        ast::Expresion::Binaria {
            izquierda, derecha, ..
        } => expresion_sin_efectos(izquierda) && expresion_sin_efectos(derecha),
        ast::Expresion::Ternario {
            condicion,
            si_verdadero,
            si_falso,
        } => {
            expresion_sin_efectos(condicion)
                && expresion_sin_efectos(si_verdadero)
                && expresion_sin_efectos(si_falso)
        }
        _ => false,
    }
}

/// Genera hasta 24 combinaciones deterministas que cumplen todas las precondiciones.
fn candidatos_contrato(
    aridad: usize,
    semilla: u64,
    precondiciones: &[ast::Contrato],
    nombres: &[String],
) -> Vec<Vec<i64>> {
    let mut estado = semilla | 1;
    let mut out: Vec<Vec<i64>> = Vec::new();
    for intento in 0..512usize {
        let mut args = Vec::with_capacity(aridad);
        for k in 0..aridad {
            let idx = if intento < VALORES_CONTRATO.len() {
                // Primeras vueltas: cubre los valores interesantes en un
                // parámetro por vez y todos iguales.
                (intento / (k + 1)) % VALORES_CONTRATO.len()
            } else {
                (siguiente_azar(&mut estado) as usize) % VALORES_CONTRATO.len()
            };
            args.push(VALORES_CONTRATO[idx]);
        }
        let mut valores = std::collections::HashMap::new();
        for (n, a) in nombres.iter().zip(args.iter()) {
            valores.insert(n.clone(), *a);
        }
        let cumple = precondiciones
            .iter()
            .all(|c| evaluar_condicion_contrato(&c.condicion, &valores).unwrap_or(false));
        if cumple && !out.contains(&args) {
            out.push(args);
            if out.len() >= 24 {
                break;
            }
        }
    }
    out
}
