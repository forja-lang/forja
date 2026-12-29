//! Puerta de contratos en código Forja.
//!
//! Garantiza que:
//! * cada archivo de `pruebas/contratos/` tenga contratos/aseguraciones reales;
//! * cada `@test` del repo tenga `asegurar(...)` y al menos un contrato
//!   (`requiere`/`asegura`) en su archivo;
//! * los tests de la stdlib usen el arnés con contratos;
//! * la suite de contratos cubra toda la sintaxis principal del lenguaje.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

fn raiz() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap_or_else(|_| Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
}

fn archivos_fa(directorio: &Path, salida: &mut Vec<PathBuf>) {
    let Ok(entradas) = std::fs::read_dir(directorio) else {
        return;
    };
    for entrada in entradas.filter_map(|e| e.ok()) {
        let ruta = entrada.path();
        if ruta.is_dir() {
            archivos_fa(&ruta, salida);
        } else if ruta.extension().and_then(|e| e.to_str()) == Some("fa") {
            salida.push(ruta);
        }
    }
}

fn leer(ruta: &Path) -> String {
    std::fs::read_to_string(ruta)
        .unwrap_or_else(|e| panic!("no se pudo leer {}: {e}", ruta.display()))
}

fn tiene_contrato(fuente: &str) -> bool {
    fuente.contains("requiere ") || fuente.contains("asegura ") || fuente.contains("asegurar(")
}

#[test]
fn suite_de_contratos_tiene_contratos_reales() {
    let directorio = raiz().join("pruebas/contratos");
    let mut archivos = Vec::new();
    archivos_fa(&directorio, &mut archivos);
    assert!(
        archivos.len() >= 13,
        "faltan archivos de contrato en pruebas/contratos (hay {})",
        archivos.len()
    );

    let mut fallos = Vec::new();
    for ruta in &archivos {
        let nombre = ruta.file_name().unwrap().to_string_lossy().to_string();
        if nombre == "ayuda_modulo.fa" || nombre.contains("_debe_fallar") {
            continue;
        }
        let fuente = leer(ruta);
        if !tiene_contrato(&fuente) {
            fallos.push(format!("{nombre}: sin requiere/asegura/asegurar"));
        }
        if fuente.contains("@test") && !fuente.contains("asegurar(") {
            fallos.push(format!("{nombre}: tiene @test pero le falta asegurar(...)"));
        }
    }
    assert!(
        fallos.is_empty(),
        "contratos incompletos:\n{}",
        fallos.join("\n")
    );

    // El archivo de fallo esperado debe tener una postcondición y no ser un @test.
    let fallo = leer(&directorio.join("07_contrato_debe_fallar.fa"));
    assert!(
        fallo.contains("asegura "),
        "el caso negativo debe declarar asegura"
    );
    assert!(
        !fallo.contains("@test"),
        "el caso negativo se ejecuta como script"
    );
}

#[test]
fn suite_de_contratos_cubre_la_sintaxis() {
    let directorio = raiz().join("pruebas/contratos");
    let mut archivos = Vec::new();
    archivos_fa(&directorio, &mut archivos);
    let mut todo = String::new();
    for ruta in archivos {
        todo.push_str(&leer(&ruta));
        todo.push('\n');
    }

    let requeridos = [
        "variable ",
        "constante ",
        "si (",
        "sino",
        "mientras (",
        "para (",
        "repetir (",
        "romper",
        "continuar",
        "cuando (",
        "funcion ",
        "retornar ",
        "clase ",
        "constructor(",
        "este.",
        "nuevo ",
        "tipo ",
        "coincidir (",
        "caso ",
        "rasgo ",
        "implementa ",
        "importar ",
        "requiere ",
        "asegura ",
        "siempre ",
        "hilo {",
        "canal(",
        "seleccionar {",
        "asegurar(",
        "@test",
        "@derive(",
        "prestado ",
        "&mut ",
        "<T>",
        "Resultado<",
        "Opcion<",
        "asincrona ",
        "variable (",
        "variable [",
        "Exacto",
    ];
    let faltan: Vec<&str> = requeridos
        .iter()
        .copied()
        .filter(|token| !todo.contains(token))
        .collect();
    assert!(
        faltan.is_empty(),
        "la suite de contratos no cubre estos elementos de sintaxis: {faltan:?}"
    );
}

#[test]
fn todos_los_test_de_forja_tienen_asegurar_y_contrato() {
    let mut archivos = Vec::new();
    archivos_fa(&raiz().join("ejemplos"), &mut archivos);
    archivos_fa(&raiz().join("pruebas/contratos"), &mut archivos);

    let mut con_test = BTreeSet::new();
    let mut fallos = Vec::new();
    for ruta in archivos {
        let fuente = leer(&ruta);
        if !fuente.contains("@test") {
            continue;
        }
        let nombre = ruta
            .strip_prefix(raiz())
            .unwrap_or(&ruta)
            .display()
            .to_string();
        con_test.insert(nombre.clone());
        if !fuente.contains("asegurar(") {
            fallos.push(format!("{nombre}: @test sin asegurar(...)"));
        }
        if !fuente.contains("requiere ") && !fuente.contains("asegura ") {
            fallos.push(format!("{nombre}: @test sin contrato requiere/asegura"));
        }
    }
    assert!(!con_test.is_empty(), "no se encontraron archivos con @test");
    assert!(
        fallos.is_empty(),
        "archivos @test sin contrato:\n{}",
        fallos.join("\n")
    );
}

#[test]
fn tests_de_stdlib_usan_arnes_con_contratos() {
    let directorio = raiz().join("library/std/tests");
    let arnes = leer(&directorio.join("arnes.fa"));
    assert!(
        arnes.contains("requiere ") && arnes.contains("asegura "),
        "el arnés de la stdlib debe declarar contratos"
    );

    let mut archivos = Vec::new();
    archivos_fa(&directorio, &mut archivos);
    let mut fallos = Vec::new();
    for ruta in archivos {
        let nombre = ruta.file_name().unwrap().to_string_lossy().to_string();
        if nombre == "arnes.fa" {
            continue;
        }
        let fuente = leer(&ruta);
        if !fuente.contains("std/tests/arnes") {
            fallos.push(format!("{nombre}: no importa std/tests/arnes"));
        }
        if !fuente.contains("resumen()") {
            fallos.push(format!("{nombre}: no llama resumen()"));
        }
        if !fuente.contains("comprobar") && !fuente.contains("asegurar(") {
            fallos.push(format!("{nombre}: sin aserciones"));
        }
    }
    assert!(
        fallos.is_empty(),
        "tests stdlib sin arnés/contrato:\n{}",
        fallos.join("\n")
    );
}

fn escapar_literal_forja(s: &str) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '$' => out.push_str("\\$"),
            otro => out.push(otro),
        }
    }
    out
}

#[test]
fn todos_los_ejemplos_con_golden_tienen_contrato_de_salida() {
    let goldens: Vec<PathBuf> = std::fs::read_dir(raiz().join("tests/golden"))
        .expect("leer tests/golden")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("out"))
        .collect();
    let mut ejemplos = Vec::new();
    archivos_fa(&raiz().join("ejemplos"), &mut ejemplos);
    let por_stem: std::collections::HashMap<String, PathBuf> = ejemplos
        .into_iter()
        .filter_map(|p| Some((p.file_stem()?.to_string_lossy().to_string(), p)))
        .collect();

    let mut fallos = Vec::new();
    let mut revisados = 0;
    for golden in goldens {
        let stem = golden.file_stem().unwrap().to_string_lossy().to_string();
        let Some(ejemplo) = por_stem.get(&stem) else {
            continue;
        };
        revisados += 1;
        let fuente = leer(ejemplo);
        let esperado = leer(&golden);
        let literal = format!("asegurar_salida(\"{}\")", escapar_literal_forja(&esperado));
        if !fuente.contains(&literal) {
            fallos.push(format!(
                "{}: no contiene el contrato de salida exacto del golden {}",
                ejemplo.display(),
                golden.display()
            ));
        }
    }
    assert!(
        revisados >= 190,
        "se esperaban 190+ ejemplos con golden, hay {revisados}"
    );
    assert!(
        fallos.is_empty(),
        "ejemplos sin contrato de salida:\n{}",
        fallos.join("\n")
    );
}

#[test]
fn todos_los_ejemplos_tienen_contrato_de_salida() {
    let mut ejemplos = Vec::new();
    archivos_fa(&raiz().join("ejemplos"), &mut ejemplos);
    let mut faltan = Vec::new();
    for ruta in &ejemplos {
        let rel = ruta.strip_prefix(raiz()).unwrap_or(ruta);
        // La app Tareas es un proyecto aparte con módulos y pruebas propios
        // (`prueba_db.fa`); no es un ejemplo de contrato de salida único.
        if rel.starts_with("ejemplos/tareas") {
            continue;
        }
        let fuente = leer(ruta);
        // Los ejemplos con hilos/canales tienen orden de salida no determinista;
        // se validan por ejecución sin contrato exacto (como en golden_runner).
        if fuente.contains("hilo {") || fuente.contains("canal(") {
            continue;
        }
        if !fuente.contains("asegurar_salida(") {
            faltan.push(
                ruta.strip_prefix(raiz())
                    .unwrap_or(ruta)
                    .display()
                    .to_string(),
            );
        }
    }
    assert!(!ejemplos.is_empty(), "no se encontraron ejemplos");
    assert!(
        faltan.is_empty(),
        "ejemplos sin contrato de salida ({}):\n{}",
        faltan.len(),
        faltan.join("\n")
    );
}
