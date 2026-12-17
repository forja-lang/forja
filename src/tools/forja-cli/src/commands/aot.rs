//! Comando `forja aot`: compilación nativa real con LLVM, **estricta**.
//!
//! Si el programa no baja a nativo (constructo sin soporte, primitiva ausente o
//! error de clang), falla con código 1 y no genera ningún ejecutable. El
//! fallback a bytecode es explícito con `forja compilar` / `forja ejecutar`.

use super::*;

/// forja aot <archivo.fa> [salida]
pub(crate) fn cmd_aot(args: &[String]) {
    let Some(entrada) = args.first() else {
        eprintln!("Uso: forja aot <archivo.fa> [salida]");
        process::exit(1);
    };
    let salida = args.get(1).cloned().unwrap_or_else(|| {
        Path::new(entrada)
            .with_extension("exe")
            .to_string_lossy()
            .to_string()
    });
    let fuente = match forja::leer_archivo_con_limite(entrada, forja::MAX_ARCHIVO_DEFAULT_MB) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{e}");
            process::exit(1);
        }
    };
    let ruta_salida = Path::new(&salida);
    match compilar_llvm_a(&fuente, ruta_salida) {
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
