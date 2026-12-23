//! Precompila el runtime C de Forja para embeberlo en el binario `forja`
//! (perfil release/dist). En debug/tests o si no hay clang se escribe un
//! marcador vacío y el CLI compila desde la fuente como antes.

use std::path::{Path, PathBuf};
use std::process::Command;

include!("../../../build_recurso.rs");

fn main() {
    incrustar_recurso_windows();
    let directorio_salida = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    for ruta in [
        "src/backend_llvm/runtime.c",
        "src/backend_llvm/h2.c",
        "src/backend_llvm/ui.c",
        "src/backend_llvm/stb_image.h",
        "src/backend_llvm/stb_truetype.h",
    ] {
        println!("cargo:rerun-if-changed=../../../{ruta}");
    }
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=FORJA_PRECOMPILAR_RUNTIME");
    println!("cargo:rerun-if-env-changed=FORJA_CC");

    let core_out = directorio_salida.join("runtime_core.o");
    let full_out = directorio_salida.join("runtime_full.o");
    let perfil = std::env::var("PROFILE").unwrap_or_default();
    let forzar = std::env::var("FORJA_PRECOMPILAR_RUNTIME").ok().as_deref() == Some("1");
    let quiero = forzar || perfil == "release" || perfil == "dist";

    let raiz = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap())
        .join("../../..")
        .canonicalize()
        .unwrap_or_else(|_| PathBuf::from("../../.."));
    let b = raiz.join("src/backend_llvm");

    let limpiar = || {
        let _ = std::fs::write(&core_out, []);
        let _ = std::fs::write(&full_out, []);
    };
    if !quiero {
        limpiar();
        return;
    }
    let compilador = std::env::var("FORJA_CC").unwrap_or_else(|_| "clang".to_string());
    if !Command::new(&compilador)
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
    {
        limpiar();
        return;
    }
    let es_macos = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos");

    let core_src = match std::fs::read_to_string(b.join("runtime.c")) {
        Ok(c) => format!(
            "{c}\n{}",
            std::fs::read_to_string(b.join("h2.c")).unwrap_or_default()
        ),
        Err(_) => {
            limpiar();
            return;
        }
    };
    let ui_src = format!(
        "\n#define STB_IMAGE_STATIC\n#define STB_IMAGE_IMPLEMENTATION\n#define STBI_ONLY_JPEG\n#define STBI_ONLY_PNG\n#define STBI_ONLY_BMP\n#define STBTT_STATIC\n#define STB_TRUETYPE_IMPLEMENTATION\n{}\n{}\n{}",
        std::fs::read_to_string(b.join("stb_image.h")).unwrap_or_default(),
        std::fs::read_to_string(b.join("stb_truetype.h")).unwrap_or_default(),
        std::fs::read_to_string(b.join("ui.c")).unwrap_or_default(),
    );

    let compilar = |src: &str, nombre: &str, ext: &str, salida: &Path| -> bool {
        let fuente = directorio_salida.join(format!("{nombre}{ext}"));
        if std::fs::write(&fuente, src).is_err() {
            return false;
        }
        let mut cmd = Command::new(&compilador);
        cmd.arg("-O3");
        if es_macos {
            cmd.arg("-Wno-override-module");
        } else {
            cmd.args(["-flto", "-Wno-override-module"]);
        }
        cmd.arg(format!(
            "-DFORJA_VERSION=\"{}\"",
            std::env::var("CARGO_PKG_VERSION").unwrap_or_default()
        ));
        cmd.arg("-c").arg(&fuente).arg("-o").arg(salida);
        cmd.status().map(|s| s.success()).unwrap_or(false)
    };

    // UI depende de headers/tipos de runtime.c: se compila el runtime completo
    // (core + ui) como un solo objeto para los programas con UI. Ambos
    // objetos se compilan en paralelo para no sumar el tiempo de clang.
    let full_src = format!("{core_src}{ui_src}");
    let ext_full = if es_macos { ".m" } else { ".c" };
    let (ok_core, ok_full) = std::thread::scope(|scope| {
        let t_core = scope.spawn(|| compilar(&core_src, "rt_core", ".c", &core_out));
        let t_full = scope.spawn(|| compilar(&full_src, "rt_full", ext_full, &full_out));
        (
            t_core.join().unwrap_or(false),
            t_full.join().unwrap_or(false),
        )
    });
    if !ok_core || !ok_full {
        println!("cargo:warning=no se pudo precompilar el runtime AOT; se compilará desde fuente");
        if !ok_core {
            let _ = std::fs::write(&core_out, []);
        }
        if !ok_full {
            let _ = std::fs::write(&full_out, []);
        }
    }
}
