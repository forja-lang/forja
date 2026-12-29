use std::env;
use std::path::PathBuf;

fn ndk_prebuilt() -> Option<PathBuf> {
    if let Ok(p) = env::var("ANDROID_NDK_HOME") {
        let p = PathBuf::from(p);
        if p.is_dir() {
            return Some(p);
        }
    }
    if let Ok(p) = env::var("ANDROID_NDK_ROOT") {
        let p = PathBuf::from(p);
        if p.is_dir() {
            return Some(p);
        }
    }
    let mut bases = Vec::new();
    if let Ok(p) = env::var("ANDROID_HOME") {
        bases.push(PathBuf::from(p).join("ndk"));
    }
    if let Ok(p) = env::var("ANDROID_SDK_ROOT") {
        bases.push(PathBuf::from(p).join("ndk"));
    }
    if let Ok(p) = env::var("LOCALAPPDATA") {
        bases.push(PathBuf::from(p).join("Android").join("Sdk").join("ndk"));
    }
    if let Ok(home) = env::var("HOME") {
        bases.push(PathBuf::from(&home).join("Android/Sdk/ndk"));
        bases.push(PathBuf::from(&home).join("Library/Android/Sdk/ndk"));
    }
    for base in bases {
        let Ok(rd) = std::fs::read_dir(&base) else {
            continue;
        };
        let dirs: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        if let Some(max) = dirs.into_iter().max() {
            return Some(max);
        }
    }
    None
}

fn main() {
    println!("cargo:rerun-if-changed=src");
    println!("cargo:rerun-if-changed=c");
    println!("cargo:rerun-if-changed=../../../src/backend_llvm/ui.c");
    println!("cargo:rerun-if-changed=../../../src/backend_llvm/stb_image.h");
    println!("cargo:rerun-if-changed=../../../src/backend_llvm/stb_truetype.h");
    println!("cargo:rerun-if-env-changed=ANDROID_NDK_HOME");
    println!("cargo:rerun-if-env-changed=ANDROID_HOME");

    let objetivo = env::var("TARGET").unwrap_or_default();
    let android = objetivo.contains("android");
    let macos = objetivo.contains("apple-darwin");

    let mut build = cc::Build::new();
    build.warnings(false);
    build.file("c/ui_runtime.c");
    if android {
        let ndk = ndk_prebuilt().expect(
            "Android NDK no encontrado: definí ANDROID_NDK_HOME o instalalo con Android Studio",
        );
        let glue = ndk.join("sources/android/native_app_glue");
        build.include(&glue);
        // El glue define ANativeActivity_onCreate; se renombra y la Rust
        // cdylib exporta el símbolo real (sin él Android no carga la .so).
        build.define("ANativeActivity_onCreate", Some("forja_native_onCreate"));
        build.file(glue.join("android_native_app_glue.c"));
        // Si no vino CC_<objetivo> por entorno, usar el clang del NDK.
        let objetivo_clang = match objetivo.as_str() {
            "aarch64-linux-android" => "aarch64-linux-android23-clang",
            "armv7-linux-androideabi" => "armv7a-linux-androideabi23-clang",
            "i686-linux-android" => "i686-linux-android23-clang",
            "x86_64-linux-android" => "x86_64-linux-android23-clang",
            _ => "",
        };
        let etiqueta_anfitrion = if cfg!(target_os = "windows") {
            "windows-x86_64"
        } else if cfg!(target_os = "macos") {
            "darwin-x86_64"
        } else {
            "linux-x86_64"
        };
        let bin = ndk
            .join("toolchains/llvm/prebuilt")
            .join(etiqueta_anfitrion)
            .join("bin");
        let exe = if cfg!(target_os = "windows") {
            ".exe"
        } else {
            ""
        };
        let ar = bin.join(format!("llvm-ar{exe}"));
        let ranlib = bin.join(format!("llvm-ranlib{exe}"));
        if ar.is_file() {
            build.archiver(ar);
        }
        if ranlib.is_file() {
            build.ranlib(ranlib);
        }
        let cc_name = format!("CC_{}", objetivo.replace(['-', '.'], "_"));
        let cc_lower = cc_name.to_lowercase();
        if env::var(&cc_name).is_err() && env::var(&cc_lower).is_err() && !objetivo_clang.is_empty()
        {
            let exe = if cfg!(target_os = "windows") {
                bin.join(format!("{objetivo_clang}.cmd"))
            } else {
                bin.join(objetivo_clang)
            };
            if exe.is_file() {
                build.compiler(exe);
            }
        }
    } else if macos {
        build.flag("-x").flag("objective-c");
    }
    build.compile("forja_ui_rt");

    if android {
        println!("cargo:rustc-link-lib=android");
        println!("cargo:rustc-link-lib=log");
        println!("cargo:rustc-link-lib=m");
    } else if objetivo.contains("windows") {
        println!("cargo:rustc-link-lib=user32");
        println!("cargo:rustc-link-lib=gdi32");
    } else if objetivo.contains("linux") {
        println!("cargo:rustc-link-arg=-l:libX11.so.6");
        println!("cargo:rustc-link-lib=m");
    } else if macos {
        for fw in ["Cocoa", "CoreGraphics", "CoreFoundation"] {
            println!("cargo:rustc-link-lib=framework={fw}");
        }
    }
}
