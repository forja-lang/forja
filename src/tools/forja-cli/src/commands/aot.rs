//! Comando `forja aot`: compilación nativa real con LLVM, **estricta**.
//!
//! Si el programa no baja a nativo (constructo sin soporte, primitiva ausente o
//! error de clang), falla con código 1 y no genera ningún ejecutable. El
//! fallback a bytecode es explícito con `forja compilar` / `forja ejecutar`.

use super::*;

/// forja aot <archivo.fa> [salida]
pub(crate) fn cmd_aot(args: &[String]) {
    let mut entrada: Option<String> = None;
    let mut salida_arg: Option<String> = None;
    let mut objetivo: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--target" => {
                i += 1;
                let Some(t) = args.get(i) else {
                    eprintln!("Falta el triple después de --target");
                    process::exit(1);
                };
                objetivo = Some(t.clone());
            }
            "-h" | "--help" => {
                println!("Uso: forja aot [--target <triple>] <archivo.fa> [salida]");
                return;
            }
            a if a.starts_with('-') => {
                eprintln!("Opción desconocida para aot: {a}");
                process::exit(1);
            }
            a => {
                if entrada.is_none() {
                    entrada = Some(a.to_string());
                } else if salida_arg.is_none() {
                    salida_arg = Some(a.to_string());
                } else {
                    eprintln!("Argumento inesperado: {a}");
                    process::exit(1);
                }
            }
        }
        i += 1;
    }
    let Some(entrada) = entrada else {
        eprintln!("Uso: forja aot [--target <triple>] <archivo.fa> [salida]");
        process::exit(1);
    };
    let salida = salida_arg.unwrap_or_else(|| {
        Path::new(&entrada)
            .with_extension("exe")
            .to_string_lossy()
            .to_string()
    });
    let fuente = match forja::leer_archivo_con_limite(&entrada, forja::MAX_ARCHIVO_DEFAULT_MB) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{e}");
            process::exit(1);
        }
    };
    let ruta_salida = Path::new(&salida);
    match compilar_llvm_a_objetivo(&fuente, ruta_salida, objetivo.as_deref()) {
        Ok(()) => println!("✅ AOT nativo: {salida}"),
        Err(e) => {
            eprintln!("❌ AOT nativo: no se pudo compilar el programa ({e})");
            eprintln!(
                "   No se generó ningún ejecutable. Para bytecode (sin nativo) usá \
                 `forja compilar` o `forja ejecutar`."
            );
            process::exit(1);
        }
    }
}
