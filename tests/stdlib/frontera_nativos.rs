//! Auditoría de la frontera nativo ↔ módulo Forja.
//!
//! 1. Toda llamada `_nativa(...)` de `library/std` debe existir en el
//!    `NativoRegistro` (una función huérfana es un módulo roto en runtime).
//! 2. Ningún módulo puede exportar una función con nombre de builtin o keyword:
//!    al resolverse los imports se inlinean y pisarían el nombre del usuario.

use std::collections::HashSet;
use std::path::Path;

fn modulos() -> Vec<(String, String)> {
    let raiz = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
        .join("library")
        .join("std");
    let mut mods: Vec<(String, String)> = std::fs::read_dir(&raiz)
        .expect("no existe library/std")
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) == Some("fa") {
                let nombre = p.file_stem()?.to_string_lossy().to_string();
                let texto = std::fs::read_to_string(&p).ok()?;
                Some((nombre, texto))
            } else {
                None
            }
        })
        .collect();
    mods.sort();
    mods
}

/// Nombres de funciones nativas invocadas en un fuente: `_foo(`.
fn llamadas_nativas(fuente: &str) -> HashSet<String> {
    let octetos = fuente.as_bytes();
    let mut salida = HashSet::new();
    let mut i = 0;
    while i < octetos.len() {
        let empieza = octetos[i] == b'_' && (i == 0 || !es_ident(octetos[i - 1]));
        if !empieza {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < octetos.len() && es_ident(octetos[j]) {
            j += 1;
        }
        let mut k = j;
        while k < octetos.len() && octetos[k].is_ascii_whitespace() {
            k += 1;
        }
        if k < octetos.len() && octetos[k] == b'(' {
            salida.insert(fuente[i..j].to_string());
        }
        i = j;
    }
    salida
}

fn es_ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

#[test]
fn toda_llamada_nativa_existe_en_el_registro() {
    let registro: HashSet<String> = forja::native_registry::NativoRegistro::nuevo()
        .nombres()
        .into_iter()
        .collect();

    // Funciones privadas de Forja (`funcion _helper(...)`) no son nativas.
    let mods = modulos();
    let privadas: HashSet<String> = mods
        .iter()
        .flat_map(|(_, fuente)| {
            fuente.lines().filter_map(|l| {
                let l = l.trim_start();
                let resto = l.strip_prefix("funcion _")?;
                let nombre: String = resto
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                Some(format!("_{nombre}"))
            })
        })
        .collect();

    let mut huerfanas = Vec::new();
    for (modulo, fuente) in &mods {
        for nativa in llamadas_nativas(fuente) {
            if privadas.contains(&nativa) || registro.contains(&nativa) {
                continue;
            }
            // Nativas de plataforma/fuera del registro del core.
            if nativa.starts_with("_android_") {
                continue;
            }
            // `std/ui` es la UI inmediata del AOT nativo (`src/backend_llvm/ui.c`):
            // la VM no tiene esas primitivas.
            if nativa.starts_with("_ui_") {
                continue;
            }
            #[cfg(not(feature = "h2-tls"))]
            if nativa.starts_with("_tls_") {
                continue;
            }
            huerfanas.push(format!("{modulo}: {nativa}"));
        }
    }
    huerfanas.sort();
    huerfanas.dedup();
    assert!(
        huerfanas.is_empty(),
        "módulos que llaman nativas inexistentes:\n{}",
        huerfanas.join("\n")
    );
}

#[test]
fn modulos_no_definen_funciones_con_nombre_de_nativa() {
    let registro: HashSet<String> = forja::native_registry::NativoRegistro::nuevo()
        .nombres()
        .into_iter()
        .collect();
    let mut colisiones = Vec::new();
    for (modulo, fuente) in modulos() {
        for linea in fuente.lines() {
            let linea = linea.trim_start();
            let Some(resto) = linea.strip_prefix("funcion ") else {
                continue;
            };
            let nombre: String = resto
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            if registro.contains(&nombre) {
                colisiones.push(format!("{modulo}: {nombre}"));
            }
        }
    }
    colisiones.sort();
    colisiones.dedup();
    assert!(
        colisiones.is_empty(),
        "módulos std que duplican una nativa registrada:\n{}",
        colisiones.join("\n")
    );
}

#[test]
fn modulos_no_exportan_builtins_ni_keywords() {
    // Builtins globales que un import inlineado pisaría. Las keywords que
    // también se usan como nombres de API (`enviar`, `recibir`, `unir`) se
    // resuelven con namespacing de módulos, no renombrando: ver plan.
    const PROHIBIDOS: &[&str] = &[
        "escribir",
        "leer",
        "longitud",
        "a_mayusculas",
        "a_minusculas",
        "contiene",
        "dividir",
        "recortar",
        "invertir",
        "obtener",
        "empujar",
        "remover",
        "empieza_con",
        "termina_con",
        "caracter_en",
        "indice_de",
        "subcadena",
        "reemplazar",
        "a_entero",
        "a_flotante",
        "repetir",
        "unir_elementos",
        "esperar",
        "a_codigo",
        "a_caracter",
        "reservar_capacidad",
        "intentar_reservar",
        "intentar_empujar",
        "intentar_fijar",
        "intentar_concatenar",
        "repetir_arreglo",
        "arreglo_relleno",
    ];

    let mut colisiones = Vec::new();
    for (modulo, fuente) in modulos() {
        for linea in fuente.lines() {
            let linea = linea.trim_start();
            let resto = if let Some(r) = linea.strip_prefix("funcion ") {
                r
            } else if let Some(r) = linea.strip_prefix("clase ") {
                r
            } else {
                continue;
            };
            let nombre: String = resto
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            if PROHIBIDOS.contains(&nombre.as_str()) {
                colisiones.push(format!("{modulo}: {nombre}"));
            }
        }
    }
    assert!(
        colisiones.is_empty(),
        "nombres públicos que pisan builtins/keywords:\n{}",
        colisiones.join("\n")
    );
}

/// N28: los nombres repetidos entre módulos ya no son deuda pendiente.
///
/// `forja_hir::imports::alias_manglados` duplica cada función ambigua como
/// `modulo__nombre` y reescribe las llamadas calificadas (también dentro de
/// los módulos importados), tanto en VM como en AOT. Esta regresión fija que
/// `json.parsear` y `toml.parsear` sigan despachando a su módulo aunque se
/// llamen con valores dinámicos y compartan nombre.
#[test]
fn nombres_repetidos_entre_modulos_se_resuelven_por_modulo() {
    let fuente = r#"
importar "std/json"
importar "std/toml"
variable tj = "{\"a\": 1}"
variable tt = "nombre = \"forja\"\nversion = 3"
coincidir (json.parsear(tj)) {
    caso Ok(m) -> { escribir("json:" + a_texto(m["a"])) }
    caso Error(e) -> { escribir("json-error") }
}
coincidir (toml.parsear(tt)) {
    caso Ok(m) -> { escribir("toml:" + a_texto(m["nombre"]) + ":" + a_texto(m["version"])) }
    caso Error(e) -> { escribir("toml-error") }
}
"#;
    let raiz = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let salida = forja_test_support::ejecutar_desde(fuente, raiz).expect("falló la ejecución");
    assert_eq!(salida, vec!["json:1", "toml:forja:3"]);
}
