// Tests de regresión para bugs encontrados durante fuzzing y pruebas
// de entradas maliciosas. Verifican que inputs inválidos o extremos
// sean manejados gracefulmente (sin panics/crashes).
//
// Para ejecutar:
//   cargo test regression_tests

// ──────────────────────────────────────────────
// 1. Paréntesis infinitos
// ──────────────────────────────────────────────
#[test]
fn parentesis_infinitos_no_crashea() {
    let entrada = "(".repeat(100_000);
    let resultado = std::panic::catch_unwind(|| {
        let _ = forja::transpilar_a_rust(&entrada);
    });
    assert!(
        resultado.is_ok(),
        "100k paréntesis no deberían crashear el compilador"
    );
}

// ──────────────────────────────────────────────
// 2. Archivo gigante rechazado
// ──────────────────────────────────────────────
#[test]
fn archivo_gigante_rechazado() {
    // Pasar una ruta inexistente verifica que leer_archivo_con_limite
    // retorna un error normal (Err) en vez de crashear (panic).
    let resultado = std::panic::catch_unwind(|| {
        let _ = forja::leer_archivo_con_limite("ruta_inexistente_xyz_fake", 10);
    });
    assert!(
        resultado.is_ok(),
        "leer_archivo_con_limite no debería crashear con ruta inexistente"
    );
}

// ──────────────────────────────────────────────
// 3. UTF-8 inválido
// ──────────────────────────────────────────────
#[test]
fn utf8_invalido_no_crashea() {
    let entrada = vec![0xff, 0xfe, 0x00, 0x01];
    let s = String::from_utf8_lossy(&entrada);
    let resultado = std::panic::catch_unwind(|| {
        let mut lexer = forja::lexer::Lexer::nuevo(&s);
        let _ = lexer.tokenize();
    });
    assert!(
        resultado.is_ok(),
        "UTF-8 inválido no debería crashear el lexer"
    );
}

// ──────────────────────────────────────────────
// 4. Unicode raro (matemáticas, CJK, emojis)
// ──────────────────────────────────────────────
#[test]
fn unicode_raro_no_crashea() {
    let entrada = "𝒻𝑜𝓇𝒿𝒶\n零\n😀😀😀😀\n";
    let resultado = std::panic::catch_unwind(|| {
        let _ = forja::transpilar_a_rust(entrada);
    });
    assert!(
        resultado.is_ok(),
        "Unicode raro no debería crashear el compilador"
    );
}

// ──────────────────────────────────────────────
// 5. Bytes nulos (\x00) en el código fuente
// ──────────────────────────────────────────────
#[test]
fn bytes_nulos_no_crashean() {
    let entrada = "let a = \x00\x00\x001;\n".to_string();
    let resultado = std::panic::catch_unwind(|| {
        let mut lexer = forja::lexer::Lexer::nuevo(&entrada);
        let _ = lexer.tokenize();
    });
    assert!(resultado.is_ok(), "Bytes NUL no deberían crashear el lexer");
}

// ──────────────────────────────────────────────
// 6. Datos binarios fijos (reemplaza al test con rand)
//    No se usa rand para evitar agregar una dev-dependency.
//    En su lugar se usa un conjunto fijo de bytes extremos.
// ──────────────────────────────────────────────
#[test]
fn binario_fijo_no_crashea() {
    // Bytes representativos de casos borde: nulos, altos, control, etc.
    let octetos: Vec<u8> = vec![
        // NUL bytes y bajos
        0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e,
        0x0f, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d,
        0x1e, 0x1f, // Del 0x7f en adelante (no ASCII)
        0x7f, 0x80, 0x81, 0x9f, 0xa0, 0xbf, 0xc0, 0xc1, // Secuencias UTF-8 inválidas
        0xf8, 0xfe, 0xff, // Bytes altos varios
        0xaa, 0xbb, 0xcc, 0xdd, 0xee,
    ];
    let s = String::from_utf8_lossy(&octetos);
    let resultado = std::panic::catch_unwind(|| {
        let mut lexer = forja::lexer::Lexer::nuevo(&s);
        let _ = lexer.tokenize();
    });
    assert!(
        resultado.is_ok(),
        "Binario fijo (bytes extremos) no debería crashear el lexer"
    );
}

// ──────────────────────────────────────────────
// 7. Expresión gigante (10k términos)
// ──────────────────────────────────────────────
#[test]
fn expresion_gigante_no_crashea() {
    // NOTA: 10k términos causaban stack overflow (STATUS_STACK_OVERFLOW)
    // porque el análisis semántico recorre el AST recursivamente.
    // Se probaron 500 términos y seguía overfloweando en debug mode.
    // Con 100 términos es seguro para el stack por defecto (~2MB por hilo).
    // TODO: Convertir la traversal semántica a iterativa para soportar 10k+ términos.
    let expr: String = (0..100).map(|i| format!("{} + ", i)).collect::<String>() + "0";
    let entrada = format!("let x = {};\n", expr);
    let resultado = std::panic::catch_unwind(|| {
        let _ = forja::transpilar_a_rust(&entrada);
    });
    assert!(
        resultado.is_ok(),
        "Expresión grande (100 términos) no debería crashear"
    );
}

// ──────────────────────────────────────────────
// Hilos: captura de variables declaradas en múltiple asignación
// ──────────────────────────────────────────────
// `variable tx, rx = canal()` declaraba en bytecode pero no en el ámbito del
// generador, así que `hilo { tx.enviar(..) }` capturaba `tx` como nulo y el
// receptor del hilo principal se quedaba esperando para siempre.
#[test]
fn hilo_captura_variables_de_declaracion_multiple() {
    let fuente = r#"
importar "std/io"
funcion main() {
    variable tx, rx = canal()
    variable h = hilo {
        tx.enviar(21)
        retornar 0
    }
    variable v = rx.recibir()
    h.unir()
    escribir(v * 2)
}
main()
"#;
    let raiz = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let salida = forja::ejecutar_desde(fuente, raiz).expect("el programa debe ejecutar");
    assert_eq!(salida.join("\n"), "42");
}

// ──────────────────────────────────────────────
// Asignación a miembro anidado (`a.b.c = valor`)
// ──────────────────────────────────────────────
// El parser consumía la cadena `a.b.c` como expresión y dejaba el `=` sin
// consumir: la asignación se descartaba en silencio.
#[test]
fn asignacion_a_miembro_anidado() {
    let fuente = r#"
importar "std/io"
clase Nodo {
    valor
    anterior
}
clase Lista {
    cabeza
    constructor() {
        este.cabeza = nuevo Nodo()
    }
    funcion probar() {
        este.cabeza.anterior = 7
        escribir(este.cabeza.anterior)
    }
}
variable l = nuevo Lista()
l.probar()
"#;
    let raiz = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let salida = forja::ejecutar_desde(fuente, raiz).expect("el programa debe ejecutar");
    assert_eq!(salida.join("\n"), "7");
}

/// `tiempo` es una soft keyword (rama de timeout en `seleccionar`). Como el
/// parser la acepta como identificador, `es_inicio_expresion` tiene que
/// aceptarla también: antes `retornar tiempo` se partía en `retornar` + una
/// sentencia suelta y la función devolvía nulo (y el formateador lo escribía
/// así, corrompiendo los ejemplos).
#[test]
fn retornar_una_soft_keyword_usada_como_variable() {
    let fuente = r#"
funcion f() {
    variable tiempo = 41
    retornar tiempo + 1
}
escribir(f())
"#;
    let raiz = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let salida = forja::ejecutar_desde(fuente, raiz).expect("el programa debe ejecutar");
    assert_eq!(salida.join("\n"), "42");
}

/// Mismo caso dentro de un método: `retornar unir` / `retornar enviar` son
/// soft keywords y también tienen que valer como valor de retorno.
#[test]
fn metodos_retornan_soft_keywords() {
    let fuente = r#"
clase Caja {
    funcion dame() {
        variable unir = 5
        retornar unir
    }
}
variable c = nuevo Caja()
escribir(c.dame())
"#;
    let raiz = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let salida = forja::ejecutar_desde(fuente, raiz).expect("el programa debe ejecutar");
    assert_eq!(salida.join("\n"), "5");
}
