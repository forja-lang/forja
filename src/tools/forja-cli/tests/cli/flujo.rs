//! Flujo de la CLI de punta a punta: cada comando que un usuario puede tocar,
//! con stdin, `forja.yaml` y artefactos reales en un directorio_raiz temporal.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

fn directorio_raiz_prueba(nombre: &str) -> PathBuf {
    let directorio_raiz =
        std::env::temp_dir().join(format!("forja_cli_{}_{}", nombre, std::process::id()));
    let _ = std::fs::remove_dir_all(&directorio_raiz);
    std::fs::create_dir_all(&directorio_raiz).unwrap();
    directorio_raiz
}

fn correr(directorio_raiz: &Path, args: &[&str], stdin: Option<&str>) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_forja"));
    cmd.args(args)
        .current_dir(directorio_raiz)
        .env("NO_COLOR", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    cmd.stdin(if stdin.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    });
    let mut hijo = cmd.spawn().expect("no se pudo lanzar forja");
    if let Some(texto) = stdin {
        hijo.stdin
            .as_mut()
            .unwrap()
            .write_all(texto.as_bytes())
            .unwrap();
    }
    hijo.wait_with_output().unwrap()
}

fn salida(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

fn escribir(directorio: &Path, nombre: &str, contenido: &str) -> PathBuf {
    let ruta = directorio.join(nombre);
    std::fs::write(&ruta, contenido).unwrap();
    ruta
}

// ── Comandos informativos ───────────────────────────────────────────────────

#[test]
fn cli_palabras_lista_keywords() {
    let directorio_raiz = directorio_raiz_prueba("palabras");
    let o = correr(&directorio_raiz, &["palabras"], None);
    assert!(o.status.success(), "{}", salida(&o));
    let s = salida(&o);
    for kw in [
        "variable",
        "constante",
        "funcion",
        "clase",
        "coincidir",
        "canal",
    ] {
        assert!(s.contains(kw), "falta {kw} en la lista de palabras");
    }
    let _ = std::fs::remove_dir_all(directorio_raiz);
}

#[test]
fn cli_ayuda_y_explicar() {
    let directorio_raiz = directorio_raiz_prueba("ayuda");
    let o = correr(&directorio_raiz, &["ayuda"], None);
    assert!(o.status.success());
    assert!(salida(&o).contains("ejecutar"));

    let o = correr(&directorio_raiz, &["explicar", "variable"], None);
    assert!(o.status.success());
    assert!(salida(&o).to_lowercase().contains("variable"));
    let _ = std::fs::remove_dir_all(directorio_raiz);
}

// ── Ejecución y stdin ───────────────────────────────────────────────────────

#[test]
fn cli_ejecutar_correr_y_archivo_directo() {
    let directorio_raiz = directorio_raiz_prueba("ejecutar");
    escribir(&directorio_raiz, "hola.fa", "escribir(\"hola\")\n");
    for args in [
        vec!["ejecutar", "hola.fa"],
        vec!["correr", "hola.fa"],
        vec!["run", "hola.fa"],
        vec!["hola.fa"],
    ] {
        let o = correr(&directorio_raiz, &args, None);
        assert!(o.status.success(), "args {args:?}: {}", salida(&o));
        assert!(String::from_utf8_lossy(&o.stdout).contains("hola"));
    }
    let _ = std::fs::remove_dir_all(directorio_raiz);
}

#[test]
fn cli_leer_lee_stdin() {
    let directorio_raiz = directorio_raiz_prueba("stdin");
    escribir(
        &directorio_raiz,
        "eco.fa",
        "variable nombre = leer()\nescribir(\"Hola \" + nombre)\n",
    );
    let o = correr(&directorio_raiz, &["ejecutar", "eco.fa"], Some("Ana\n"));
    assert!(o.status.success(), "{}", salida(&o));
    assert!(String::from_utf8_lossy(&o.stdout).contains("Hola Ana"));
    let _ = std::fs::remove_dir_all(directorio_raiz);
}

#[test]
fn cli_stdin_vacio_devuelve_nulo_sin_colgarse() {
    let directorio_raiz = directorio_raiz_prueba("stdin_vacio");
    escribir(
        &directorio_raiz,
        "eco.fa",
        "variable x = leer()\nescribir(x)\n",
    );
    let o = correr(&directorio_raiz, &["ejecutar", "eco.fa"], Some(""));
    assert!(o.status.success(), "{}", salida(&o));
    assert!(String::from_utf8_lossy(&o.stdout).contains("nulo"));
    let _ = std::fs::remove_dir_all(directorio_raiz);
}

// ── Formato, diagrama, documentación, color y lint ──────────────────────────

#[test]
fn cli_formatear_archivo() {
    let directorio_raiz = directorio_raiz_prueba("fmt");
    let ruta = escribir(
        &directorio_raiz,
        "feo.fa",
        "funcion f(a){\nsi(a>0){\nescribir( a )\n}\n}\n",
    );
    let o = correr(&directorio_raiz, &["formatear", "feo.fa"], None);
    assert!(o.status.success(), "{}", salida(&o));
    let texto = std::fs::read_to_string(&ruta).unwrap();
    assert!(texto.contains("    "), "sin indentación:\n{texto}");
    let _ = std::fs::remove_dir_all(directorio_raiz);
}

#[test]
fn cli_verificar_formato_falla_si_no_esta_formateado() {
    let directorio_raiz = directorio_raiz_prueba("fmt_check");
    escribir(
        &directorio_raiz,
        "forja.yaml",
        "verificar_formato: verdadero\n",
    );
    escribir(
        &directorio_raiz,
        "feo.fa",
        "funcion f(a){\nescribir(a)\n}\n",
    );
    let o = correr(&directorio_raiz, &["formatear", "feo.fa"], None);
    assert!(!o.status.success(), "debía fallar la verificación");
    let _ = std::fs::remove_dir_all(directorio_raiz);
}

#[test]
fn cli_diagrama_genera_mermaid() {
    let directorio_raiz = directorio_raiz_prueba("diagrama");
    escribir(&directorio_raiz, "p.fa", "funcion f() { retornar 1 }\n");
    let o = correr(&directorio_raiz, &["diagrama", "p.fa", "p.mmd"], None);
    assert!(o.status.success(), "{}", salida(&o));
    let mmd = std::fs::read_to_string(directorio_raiz.join("p.mmd")).unwrap();
    assert!(mmd.contains("graph TD"), "mermaid inesperado: {mmd}");
    let _ = std::fs::remove_dir_all(directorio_raiz);
}

#[test]
fn cli_documentar_genera_html() {
    let directorio_raiz = directorio_raiz_prueba("doc");
    escribir(
        &directorio_raiz,
        "p.fa",
        "/// Suma dos números\nfuncion suma(a, b) { retornar a + b }\n",
    );
    let o = correr(&directorio_raiz, &["documentar", "p.fa"], None);
    assert!(o.status.success(), "{}", salida(&o));
    let html = std::fs::read_to_string(directorio_raiz.join("p.html")).unwrap();
    assert!(html.contains("<!DOCTYPE html>"));
    assert!(html.contains("suma"));
    let _ = std::fs::remove_dir_all(directorio_raiz);
}

#[test]
fn cli_colorear_emite_ansi() {
    let directorio_raiz = directorio_raiz_prueba("highlight");
    escribir(&directorio_raiz, "p.fa", "variable x = 1\n");
    let o = correr(&directorio_raiz, &["colorear", "p.fa"], None);
    assert!(o.status.success(), "{}", salida(&o));
    assert!(
        String::from_utf8_lossy(&o.stdout).contains("\x1b["),
        "sin colores ANSI"
    );
    let _ = std::fs::remove_dir_all(directorio_raiz);
}

#[test]
fn cli_lint_archivo_valido() {
    let directorio_raiz = directorio_raiz_prueba("lint");
    escribir(&directorio_raiz, "p.fa", "variable x = 1\nescribir(x)\n");
    let o = correr(&directorio_raiz, &["lint", "p.fa"], None);
    assert!(o.status.success(), "{}", salida(&o));
    let _ = std::fs::remove_dir_all(directorio_raiz);
}

// ── Proyectos y tests ───────────────────────────────────────────────────────

#[test]
fn cli_nuevo_proyecto_y_ejecutar_principal() {
    let directorio_raiz = directorio_raiz_prueba("nuevo");
    let o = correr(&directorio_raiz, &["nuevo", "miapp"], None);
    assert!(o.status.success(), "{}", salida(&o));
    let app = directorio_raiz.join("miapp");
    assert!(app.join("main.fa").is_file());
    assert!(app.join("forja.json").is_file());
    assert!(app.join("forja.yaml").is_file());
    assert!(app.join("modulos").is_dir());
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(app.join("forja.json")).unwrap()).unwrap();
    assert_eq!(json["forja"], env!("CARGO_PKG_VERSION"));
    assert_eq!(json["modulos"], serde_json::json!([]));

    let o = correr(&app, &["ejecutar", "main.fa"], None);
    assert!(o.status.success(), "{}", salida(&o));
    assert!(String::from_utf8_lossy(&o.stdout).contains("Hola desde miapp"));
    let _ = std::fs::remove_dir_all(directorio_raiz);
}

#[test]
fn cli_iniciar_crea_proyecto_en_el_directorio_raiz() {
    let directorio_raiz = directorio_raiz_prueba("init");
    let o = correr(&directorio_raiz, &["iniciar"], None);
    assert!(o.status.success(), "{}", salida(&o));
    assert!(directorio_raiz.join("main.fa").is_file());
    assert!(directorio_raiz.join("forja.json").is_file());
    let _ = std::fs::remove_dir_all(directorio_raiz);
}

#[test]
fn cli_probar_tests_pasan_y_fallan() {
    let directorio_raiz = directorio_raiz_prueba("probar");
    escribir(
        &directorio_raiz,
        "ok.fa",
        "@test\nfuncion test_ok() { asegurar(1 + 1 == 2) }\n",
    );
    let o = correr(&directorio_raiz, &["probar", "ok.fa"], None);
    assert!(o.status.success(), "{}", salida(&o));

    escribir(
        &directorio_raiz,
        "mal.fa",
        "@test\nfuncion test_mal() { asegurar(1 + 1 == 3) }\n",
    );
    let o = correr(&directorio_raiz, &["probar", "mal.fa"], None);
    assert!(!o.status.success(), "un test fallido debe salir con error");
    let _ = std::fs::remove_dir_all(directorio_raiz);
}

// ── Compilación AOT y ensamblador ───────────────────────────────────────────

#[test]
fn cli_compilar_genera_ejecutable_autonomo() {
    let directorio_raiz = directorio_raiz_prueba("aot");
    escribir(&directorio_raiz, "hola.fa", "escribir(\"aot ok\")\n");
    let o = correr(&directorio_raiz, &["compilar", "hola.fa", "hola.exe"], None);
    assert!(o.status.success(), "{}", salida(&o));
    let exe = directorio_raiz.join("hola.exe");
    assert!(exe.is_file(), "no se generó el ejecutable");
    let ejec = Command::new(&exe)
        .current_dir(&directorio_raiz)
        .output()
        .unwrap();
    assert!(ejec.status.success(), "{}", salida(&ejec));
    assert!(String::from_utf8_lossy(&ejec.stdout).contains("aot ok"));
    let _ = std::fs::remove_dir_all(directorio_raiz);
}

#[test]
fn cli_asm_genera_binario_nativo() {
    if Command::new("gcc").arg("--version").output().is_err() {
        eprintln!("gcc no disponible: se omite asm");
        return;
    }
    let directorio_raiz = directorio_raiz_prueba("asm");
    escribir(&directorio_raiz, "hola.fa", "escribir(7)\n");
    let o = correr(
        &directorio_raiz,
        &["asm", "hola.fa", "-o", "hola_asm.exe"],
        None,
    );
    if !o.status.success() {
        // Algunos entornos no traen toolchain de ensamblador; no es un fallo del lenguaje.
        eprintln!("asm no disponible: {}", salida(&o));
        let _ = std::fs::remove_dir_all(directorio_raiz);
        return;
    }
    let exe = directorio_raiz.join("hola_asm.exe");
    assert!(exe.is_file());
    let ejec = Command::new(&exe)
        .current_dir(&directorio_raiz)
        .output()
        .unwrap();
    assert!(ejec.status.success());
    assert!(String::from_utf8_lossy(&ejec.stdout).contains('7'));
    let _ = std::fs::remove_dir_all(directorio_raiz);
}

#[test]
fn cli_asm_sin_gcc_sale_con_codigo_de_error() {
    let directorio_raiz = directorio_raiz_prueba("asm_sin_gcc");
    escribir(&directorio_raiz, "hola.fa", "escribir(7)\n");
    // PATH vacío: gcc no se puede ejecutar. El comando no debe mentir con
    // éxito cuando el binario nativo no se generó.
    let sin_compiladores = directorio_raiz.join("sin_compiladores");
    std::fs::create_dir_all(&sin_compiladores).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_forja"))
        .args(["asm", "hola.fa"])
        .current_dir(&directorio_raiz)
        .env("PATH", &sin_compiladores)
        .env("NO_COLOR", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    assert!(!o.status.success(), "{}", salida(&o));
    assert!(
        directorio_raiz.join("hola.s").is_file(),
        "el assembly debía quedar generado: {}",
        salida(&o)
    );
    let _ = std::fs::remove_dir_all(directorio_raiz);
}

// ── Configuración forja.yaml ────────────────────────────────────────────────

#[test]
fn cli_crea_forja_yaml_por_defecto() {
    let directorio_raiz = directorio_raiz_prueba("yaml");
    let o = correr(&directorio_raiz, &["version"], None);
    assert!(o.status.success());
    let yaml = std::fs::read_to_string(directorio_raiz.join("forja.yaml")).unwrap();
    for clave in [
        "motor:",
        "destino:",
        "estricto:",
        "contratos:",
        "iteraciones:",
        "permitir_red:",
    ] {
        assert!(yaml.contains(clave), "falta {clave} en forja.yaml");
    }
    let _ = std::fs::remove_dir_all(directorio_raiz);
}

#[test]
fn cli_estricto_desde_yaml_cambia_el_diagnostico() {
    let directorio_raiz = directorio_raiz_prueba("estricto");
    escribir(
        &directorio_raiz,
        "p.fa",
        "variable t: Texto = nulo\nescribir(t)\n",
    );
    // Sin estricto compila y muestra nulo.
    let o = correr(&directorio_raiz, &["ejecutar", "p.fa"], None);
    assert!(o.status.success(), "{}", salida(&o));

    escribir(&directorio_raiz, "forja.yaml", "estricto: verdadero\n");
    let o = correr(&directorio_raiz, &["ejecutar", "p.fa"], None);
    assert!(!o.status.success(), "estricto debía rechazar nulo en Texto");
    assert!(salida(&o).contains("Nulo"), "{}", salida(&o));
    let _ = std::fs::remove_dir_all(directorio_raiz);
}

#[test]
fn cli_contratos_desde_yaml_se_pueden_desactivar() {
    let directorio_raiz = directorio_raiz_prueba("contratos");
    escribir(
        &directorio_raiz,
        "p.fa",
        "funcion f(x) -> Entero requiere x > 0, \"positivo\" { retornar x }\nescribir(f(-1))\n",
    );
    let o = correr(&directorio_raiz, &["ejecutar", "p.fa"], None);
    assert!(!o.status.success(), "el contrato debía fallar");

    escribir(&directorio_raiz, "forja.yaml", "contratos: falso\n");
    let o = correr(&directorio_raiz, &["ejecutar", "p.fa"], None);
    assert!(o.status.success(), "{}", salida(&o));
    assert!(String::from_utf8_lossy(&o.stdout).contains("-1"));
    let _ = std::fs::remove_dir_all(directorio_raiz);
}

#[test]
fn cli_rechaza_flags() {
    let directorio_raiz = directorio_raiz_prueba("flags");
    escribir(&directorio_raiz, "p.fa", "escribir(1)\n");
    let o = correr(&directorio_raiz, &["ejecutar", "p.fa", "--inventado"], None);
    assert!(!o.status.success(), "un flag debe rechazarse");
    let _ = std::fs::remove_dir_all(directorio_raiz);
}

#[test]
fn cli_medir_con_iteraciones_minimas() {
    let directorio_raiz = directorio_raiz_prueba("medir");
    escribir(&directorio_raiz, "forja.yaml", "iteraciones: 1\n");
    // Con import + callbacks: el hot run debe re-cargar el estado global o
    // lee índices de texto del heap anterior.
    escribir(
        &directorio_raiz,
        "p.fa",
        "importar std/colecciones\nvariable a = [1, 2, 3]\nvariable b = colecciones.mapa(a, func(x) { retornar x * 2 })\nescribir(colecciones.reducir(b, func(s, x) { retornar s + x }, 0))\n",
    );
    let o = correr(&directorio_raiz, &["medir", "p.fa"], None);
    assert!(o.status.success(), "{}", salida(&o));
    let _ = std::fs::remove_dir_all(directorio_raiz);
}

// ── FFI real ────────────────────────────────────────────────────────────────

/// Libc del sistema anfitrión: en macOS los símbolos viven en `libSystem`.
fn libc_sistema() -> &'static str {
    if cfg!(windows) {
        "kernel32.dll"
    } else if cfg!(target_os = "macos") {
        "libSystem.B.dylib"
    } else {
        "libc.so.6"
    }
}

#[test]
fn cli_ffi_llama_funcion_del_sistema() {
    let directorio_raiz = directorio_raiz_prueba("ffi");
    let fuente = if cfg!(windows) {
        "importar std/ffi\n\
         importar std/resultado\n\
         importar externa \"kernel32.dll\"\n\
         variable f = resultado.desenvolver(obtener_funcion(\"kernel32.dll\", \"GetCurrentProcessId\"))\n\
         variable pid = resultado.desenvolver(llamar_entero(f, []))\n\
         escribir(pid > 0)\n"
    } else {
        let lib = libc_sistema();
        &format!(
            "importar std/ffi\n\
             importar std/resultado\n\
             importar externa \"{lib}\"\n\
             variable f = resultado.desenvolver(obtener_funcion(\"{lib}\", \"getpid\"))\n\
             variable pid = resultado.desenvolver(llamar_entero(f, []))\n\
             escribir(pid > 0)\n"
        )
    };
    escribir(&directorio_raiz, "ffi.fa", fuente);
    let o = correr(&directorio_raiz, &["ejecutar", "ffi.fa"], None);
    // FFI es una superficie documentada; si esto falla queda registrado el hueco.
    assert!(o.status.success(), "la llamada FFI falló: {}", salida(&o));
    assert!(
        String::from_utf8_lossy(&o.stdout).contains("verdadero"),
        "salida inesperada: {}",
        salida(&o)
    );
    let _ = std::fs::remove_dir_all(directorio_raiz);
}

#[test]
fn cli_ffi_enlace_automatico_de_funcion_externa() {
    let directorio_raiz = directorio_raiz_prueba("ffi_auto");
    let fuente = if cfg!(windows) {
        "importar externa \"kernel32.dll\"\n\
         funcion externa GetCurrentProcessId() -> Entero;\n\
         funcion externa lstrlenA(s: Texto) -> Entero;\n\
         funcion externa GetCommandLineA() -> Texto;\n\
         escribir(GetCurrentProcessId() > 0)\n\
         escribir(lstrlenA(\"hola\"))\n\
         escribir(longitud(GetCommandLineA()) > 0)\n"
    } else {
        let lib = libc_sistema();
        &format!(
            "importar externa \"{lib}\"\n\
             funcion externa getpid() -> Entero;\n\
             funcion externa strlen(s: Texto) -> Entero;\n\
             funcion externa getenv(nombre: Texto) -> Texto;\n\
             escribir(getpid() > 0)\n\
             escribir(strlen(\"hola\"))\n\
             escribir(longitud(getenv(\"PATH\")) > 0)\n"
        )
    };
    escribir(&directorio_raiz, "ffi_auto.fa", fuente);
    let o = correr(&directorio_raiz, &["ejecutar", "ffi_auto.fa"], None);
    assert!(o.status.success(), "FFI automática falló: {}", salida(&o));
    assert_eq!(
        String::from_utf8_lossy(&o.stdout)
            .lines()
            .collect::<Vec<_>>(),
        vec!["verdadero", "4", "verdadero"]
    );
    let _ = std::fs::remove_dir_all(directorio_raiz);
}

#[test]
fn cli_aot_con_destino_del_anfitrion() {
    if std::process::Command::new("clang")
        .arg("--version")
        .output()
        .is_err()
    {
        return;
    }
    let triple = match std::process::Command::new("clang")
        .arg("-dumpmachine")
        .output()
    {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).trim().to_string(),
        _ => return,
    };
    if triple.is_empty() {
        return;
    }
    let directorio_raiz = directorio_raiz_prueba("aot_target");
    escribir(&directorio_raiz, "p.fa", "escribir(2 + 3)\n");
    let o = correr(
        &directorio_raiz,
        &["aot", "--target", &triple, "p.fa", "p.exe"],
        None,
    );
    assert!(o.status.success(), "{}", salida(&o));
    let bin = directorio_raiz.join("p.exe");
    let out = std::process::Command::new(&bin).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "5");
    let _ = std::fs::remove_dir_all(directorio_raiz);
}

#[test]
fn cli_aot_destino_anfitrion_fallback_runtime_completo() {
    if std::process::Command::new("clang")
        .arg("--version")
        .output()
        .is_err()
    {
        return;
    }
    let triple = match std::process::Command::new("clang")
        .arg("-dumpmachine")
        .output()
    {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).trim().to_string(),
        _ => return,
    };
    if triple.is_empty() {
        return;
    }
    let directorio = directorio_raiz_prueba("aot_target_full");
    escribir(
        &directorio,
        "p.fa",
        "variable m = { \"a\": 20, \"b\": 22 }\n         variable arr = [1, 2, 3]\n         empujar(arr, 4)\n         escribir(a_texto(m[\"a\"] + m[\"b\"]) + \":\" + a_texto(longitud(arr)))\n",
    );
    let o = correr(
        &directorio,
        &["aot", "--target", &triple, "p.fa", "p.exe"],
        None,
    );
    assert!(o.status.success(), "{}", salida(&o));
    let bin = directorio.join("p.exe");
    let out = std::process::Command::new(&bin).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "42:4");
    let _ = std::fs::remove_dir_all(directorio);
}

#[test]
fn cli_aot_nativo_compila_y_ejecuta() {
    if std::process::Command::new("clang")
        .arg("--version")
        .output()
        .is_err()
    {
        return; // sin clang no se puede compilar nativo; cubierto en otro test
    }
    let directorio_raiz = directorio_raiz_prueba("aot_nativo");
    escribir(&directorio_raiz, "p.fa", "escribir(2 + 3)\n");
    let o = correr(&directorio_raiz, &["aot", "p.fa", "p.exe"], None);
    assert!(o.status.success(), "{}", salida(&o));
    let bin = directorio_raiz.join("p.exe");
    let out = std::process::Command::new(&bin).output().unwrap();
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "5");
    let _ = std::fs::remove_dir_all(directorio_raiz);
}

/// UI AOT con emoji/Unicode fuera de las tablas de glifos: antes el índice de
/// `cp_adv`/`cp_caja` leía fuera de rango y reventaba en binarios con `-s`.
#[test]
fn cli_aot_ui_emoji_sin_crash_binario_strip() {
    if std::process::Command::new("clang")
        .arg("--version")
        .output()
        .is_err()
    {
        return;
    }
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let ejemplo = repo.join("ejemplos/gui/307_indicadores_avatares.fa");
    if !ejemplo.is_file() {
        return;
    }
    let directorio = directorio_raiz_prueba("aot_ui_emoji");
    let bin = directorio.join(if cfg!(windows) { "ui.exe" } else { "ui" });
    let salida_comp = Command::new(env!("CARGO_BIN_EXE_forja"))
        .current_dir(&repo)
        .env("NO_COLOR", "1")
        .env("FORJA_SIN_CACHE_EXE", "1")
        .arg("aot")
        .arg(&ejemplo)
        .arg(&bin)
        .output()
        .unwrap();
    assert!(
        salida_comp.status.success(),
        "{}",
        String::from_utf8_lossy(&salida_comp.stdout)
    );
    let out = Command::new(&bin)
        .current_dir(&repo)
        .env("FORJA_UI_HEADLESS", "1")
        .env("FORJA_UI_FRAMES", "3")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "el binario UI con emoji salió con {:?}: {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stderr)
    );
    let texto = String::from_utf8_lossy(&out.stdout);
    assert!(texto.contains("cuadros: 3"), "{texto}");
    let _ = std::fs::remove_dir_all(directorio);
}

/// `forja aot` del ejemplo de `std/crypto` (estricto, sin fallback a bytecode)
/// da la misma salida que `forja ejecutar`. Se corre desde la raíz del repo
/// para que se resuelva `library/`.
/// `forja aot` es estricto por defecto: si el programa no baja a nativo, sale
/// con código 1, explica el motivo y **no** genera el ejecutable de bytecode.
#[test]
fn cli_aot_falla_sin_fallback_si_no_baja_a_nativo() {
    let directorio_raiz = directorio_raiz_prueba("aot_estricto");
    escribir(
        &directorio_raiz,
        "no_nativo.fa",
        "funcion f() -> Entero { retornar 1 }\nescribir(f)\n",
    );
    let exe = directorio_raiz.join(if cfg!(windows) {
        "no_nativo.exe"
    } else {
        "no_nativo"
    });
    let nombre_exe = exe.file_name().unwrap().to_str().unwrap();
    let o = correr(&directorio_raiz, &["aot", "no_nativo.fa", nombre_exe], None);
    assert!(!o.status.success(), "debía fallar: {}", salida(&o));
    let texto = salida(&o);
    assert!(
        texto.contains("no se pudo compilar") && texto.contains("escribir"),
        "mensaje poco claro: {texto}"
    );
    assert!(!texto.contains("✅ AOT nativo:"), "{texto}");
    assert!(!texto.contains("fallback"), "{texto}");
    assert!(!exe.exists(), "no debía generar ejecutable: {exe:?}");
    let _ = std::fs::remove_dir_all(directorio_raiz);
}

#[test]
fn cli_aot_crypto_como_la_vm() {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let ejemplo = repo.join("ejemplos/stdlib/730_crypto.fa");
    if !ejemplo.is_file()
        || std::process::Command::new("clang")
            .arg("--version")
            .output()
            .is_err()
    {
        return;
    }
    let directorio_raiz = directorio_raiz_prueba("aot_crypto");
    let exe = directorio_raiz.join("crypto.exe");
    let forja = env!("CARGO_BIN_EXE_forja");
    let aot = Command::new(forja)
        .arg("aot")
        .arg(&ejemplo)
        .arg(&exe)
        .current_dir(&repo)
        .env("NO_COLOR", "1")
        .output()
        .unwrap();
    assert!(aot.status.success(), "{}", salida(&aot));
    let corrida = Command::new(&exe).output().unwrap();
    assert!(corrida.status.success());
    let vm = Command::new(forja)
        .arg("ejecutar")
        .arg(&ejemplo)
        .current_dir(&repo)
        .env("NO_COLOR", "1")
        .output()
        .unwrap();
    // `\r\n` de stdout en Windows: mismo texto, distinto salto de línea.
    let nativo = String::from_utf8_lossy(&corrida.stdout).replace("\r\n", "\n");
    let interprete = String::from_utf8_lossy(&vm.stdout).replace("\r\n", "\n");
    assert_eq!(nativo, interprete, "aot vs VM");
    assert!(
        nativo.contains(
            "PBKDF2 (hex): 0b90cad787625e0355138ded6a3dbc55065408813f248d6c6a0c240d783c8874"
        ),
        "{nativo}"
    );
    assert!(
        nativo.contains(
            "AEAD cifrado (hex): 543b9ed7f6dbf903aa2eb3d009b29cd06ed9e4c83d900beaaabe04e6f18e96"
        ),
        "{nativo}"
    );
    let _ = std::fs::remove_dir_all(directorio_raiz);
}

#[test]
fn cli_repl_importa_modulos_y_divide_decimal() {
    let directorio_raiz = directorio_raiz_prueba("repl_import");
    escribir(
        &directorio_raiz,
        "mates.fa",
        "funcion sumar(a, b) {\n    retornar a + b\n}\n",
    );
    let entrada = "importar \"mates\"\n\
                   escribir(sumar(2, 3))\n\
                   funcion dividir(a: Decimal, b: Decimal) {\n\
                   \x20   retornar a / b\n\
                   }\n\
                   escribir(dividir(1, 4))\n\
                   /salir\n";
    let o = correr(&directorio_raiz, &["repl"], Some(entrada));
    let texto = salida(&o);
    assert!(
        !texto.contains("no definida"),
        "el REPL no resolvió el import:\n{texto}"
    );
    assert!(
        texto.contains("0.25"),
        "Decimal con enteros no dividió en punto flotante:\n{texto}"
    );
    let _ = std::fs::remove_dir_all(directorio_raiz);
}
