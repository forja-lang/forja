//! Comandos de run.

use super::*;

/// Compila LLVM nativo de Forja a un ejecutable con clang (target del host).
pub(crate) fn compilar_llvm_a(fuente: &str, salida: &std::path::Path) -> Result<(), String> {
    compilar_llvm_a_objetivo(fuente, salida, None)
}

/// ¿El fuente usa la UI inmediata (`std/ui`)?
pub(crate) fn usa_ui_inmediata(fuente: &str) -> bool {
    fuente.contains("std/ui") || fuente.contains("importar \"std/ui\"")
}

/// Busca `forja-rt-gui(.exe)` junto al ejecutable actual (o `FORJA_GUI_RT`).
pub(crate) fn ruta_runtime_gui() -> Option<std::path::PathBuf> {
    if let Ok(p) = std::env::var("FORJA_GUI_RT") {
        let p = std::path::PathBuf::from(p);
        if p.is_file() {
            return Some(p);
        }
    }
    let ruta_propia = std::env::var("FORJA_ORIGINAL_EXE")
        .map(std::path::PathBuf::from)
        .ok()
        .or_else(|| std::env::current_exe().ok())?;
    let nombre = if cfg!(windows) {
        "forja-rt-gui.exe"
    } else {
        "forja-rt-gui"
    };
    let p = ruta_propia.with_file_name(nombre);
    p.is_file().then_some(p)
}

/// Como [`compilar_llvm_a`], con `--target <triple>` opcional para clang
/// (cross-compile; requiere que clang tenga sysroot/headers del target).
pub(crate) fn compilar_llvm_a_objetivo(
    fuente: &str,
    salida: &std::path::Path,
    objetivo: Option<&str>,
) -> Result<(), String> {
    let objetivo = objetivo.map(|t| t.trim()).filter(|t| !t.is_empty());
    let t = objetivo.unwrap_or("");
    let es_windows = cfg!(windows) || t.contains("windows") || t.contains("mingw");
    let es_macos = cfg!(target_os = "macos") || t.contains("darwin") || t.contains("apple");
    let es_linux = cfg!(target_os = "linux") || (t.contains("linux") && !es_macos && !es_windows);
    // `compilar_a_llvm_desde` resuelve `importar` y poda lo inalcanzable: la
    // stdlib entera se inlinearía y sus módulos sin usar chocan con el backend
    // (`coincidir` sobre funciones nativas sin tipo declarado). Con la poda,
    // sólo se baja lo que el programa realmente llama.
    let (ir, bibliotecas_externas) =
        forja::compilar_a_llvm_desde_con_bibliotecas(fuente, &raiz_proyecto())
            .map_err(|e| format!("{e:?}"))?;
    let directorio = std::env::temp_dir().join(format!("forja_llvm_{}", std::process::id()));
    std::fs::create_dir_all(&directorio).map_err(|e| e.to_string())?;
    let ll = directorio.join("main.ll");
    std::fs::write(&ll, &ir).map_err(|e| e.to_string())?;
    // Apple Clang con Objective-C + LTO es frágil: en macOS sin -flto.
    let banderas_opt: &[&str] = if es_macos {
        &["-O3", "-Wno-override-module"]
    } else {
        &["-O3", "-flto", "-Wno-override-module"]
    };
    // Elegir compilador sin lanzar `clang --version` en cada compilación
    // (~60 ms de proceso): buscar en PATH, con override FORJA_CC.
    fn ruta_en(nombre: &str) -> bool {
        let Some(paths) = std::env::var_os("PATH") else {
            return false;
        };
        std::env::split_paths(&paths).any(|directorio| {
            let p = directorio.join(nombre);
            p.is_file() || directorio.join(format!("{nombre}.exe")).is_file()
        })
    }
    let override_cc = std::env::var("FORJA_CC")
        .ok()
        .filter(|s| !s.trim().is_empty());
    let compilador_own;
    let compilador: &str = if let Some(c) = override_cc.as_deref() {
        compilador_own = c.to_string();
        &compilador_own
    } else if ruta_en("clang") {
        "clang"
    } else if ruta_en("cc") {
        "cc"
    } else if ruta_en("gcc") {
        "gcc"
    } else {
        return Err("no se encontró clang, cc ni gcc en PATH".into());
    };
    let banderas = banderas_opt.to_vec();
    // Runtime de soporte. Sólo incluye UI/stb cuando el programa usa la UI
    // (la mayoría de los de consola no). Se compila una vez a un objeto y se
    // cachea por (código del runtime, target, banderas, compilador): el primer
    // `forja aot` paga clang -O3, los siguientes enlazan en ~0.25 s.
    use std::hash::{Hash, Hasher};
    // Declaraciones de todas las primitivas están siempre en el IR; mirar
    // sólo llamadas reales evita compilar stb/ui en programas de consola.
    let usa_ui = ir
        .lines()
        .any(|l| !l.trim_start().starts_with("declare") && l.contains("@forja_ui_"));
    // Nombres de funciones dentro de los bloques `#ifndef FORJA_RT_MIN`
    // (se extraen una vez de RUNTIME_BASE_C): si el IR llama alguna, hace
    // falta el runtime completo. Así no hay que mantener una lista a mano.
    let usa_opcional = {
        use std::sync::OnceLock;
        static OPCIONALES: OnceLock<Vec<String>> = OnceLock::new();
        let nombres = OPCIONALES.get_or_init(|| {
            let src = forja::backend_llvm::RUNTIME_BASE_C;
            let mut opt = Vec::new();
            let mut base_min = Vec::new();
            let mut prof_opt = 0usize;
            let mut prof_min = 0usize;
            for line in src.lines() {
                let t = line.trim();
                if prof_opt > 0 {
                    if t.starts_with("#if") {
                        prof_opt += 1;
                        continue;
                    }
                    if t.starts_with("#endif") {
                        prof_opt -= 1;
                        continue;
                    }
                } else if prof_min > 0 {
                    if t.starts_with("#if") {
                        prof_min += 1;
                        continue;
                    }
                    if t.starts_with("#endif") {
                        prof_min -= 1;
                        continue;
                    }
                } else if t.starts_with("#ifndef FORJA_RT_MIN") {
                    prof_opt = 1;
                    continue;
                } else if t.starts_with("#ifdef FORJA_RT_MIN") {
                    prof_min = 1;
                    continue;
                } else if t.starts_with("#if")
                    || t.starts_with("#endif")
                    || t.starts_with("#else")
                    || t.starts_with("#elif")
                {
                    continue;
                }
                if (prof_opt == 0 && prof_min == 0)
                    || line.starts_with(' ')
                    || line.starts_with('\t')
                {
                    continue;
                }
                if let Some(paren) = line.find('(') {
                    if line[..paren].contains('=') {
                        continue;
                    }
                    let pref = &line[..paren];
                    let nombre = pref
                        .rsplit(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                        .next()
                        .unwrap_or("");
                    if (nombre.starts_with("forja_") || nombre.starts_with('_'))
                        && !nombre.is_empty()
                    {
                        if prof_opt > 0 {
                            opt.push(format!("@{nombre}"));
                        } else {
                            base_min.push(format!("@{nombre}"));
                        }
                    }
                }
            }
            opt.retain(|n| !base_min.contains(n));
            opt.sort();
            opt.dedup();
            opt
        });
        ir.lines().any(|l| {
            let t = l.trim_start();
            if t.starts_with("declare") {
                return false;
            }
            nombres.iter().any(|n| {
                t.find(n.as_str()).is_some_and(|pos| {
                    t[pos + n.len()..]
                        .chars()
                        .next()
                        .map(|c| !(c.is_ascii_alphanumeric() || c == '_'))
                        .unwrap_or(true)
                })
            }) || t.contains("@forja_h2_")
                || t.contains("@_hpack_")
        })
    };
    let usa_min = !usa_ui && !usa_opcional;
    let runtime_src: &str = if usa_ui {
        forja::backend_llvm::RUNTIME_C
    } else if usa_min {
        forja::backend_llvm::RUNTIME_BASE_C
    } else {
        forja::backend_llvm::RUNTIME_CORE_C
    };
    let mut h = std::collections::hash_map::DefaultHasher::new();
    "forja-runtime-cache-v1".hash(&mut h);
    runtime_src.hash(&mut h);
    objetivo.unwrap_or("").hash(&mut h);
    compilador.hash(&mut h);
    banderas.join(" ").hash(&mut h);
    std::env::consts::OS.hash(&mut h);
    std::env::consts::ARCH.hash(&mut h);
    usa_min.hash(&mut h);
    let directorio_cache_runtime = std::env::var_os("FORJA_RUNTIME_CACHE")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("forja-runtime-cache"));
    std::fs::create_dir_all(&directorio_cache_runtime).map_err(|e| e.to_string())?;
    let hash_rt = format!("{:016x}", h.finish());
    // Caché del ejecutable completo para `forja aot`: mismo IR+target+flags+
    // runtime+librerías externas → copiar el binario sin invocar clang.
    let exe_cache_off = std::env::var("FORJA_SIN_CACHE_EXE").is_ok();
    let mut exe_cache_dest: Option<std::path::PathBuf> = None;
    if !exe_cache_off {
        let mut eh = std::collections::hash_map::DefaultHasher::new();
        "forja-exe-cache-v1".hash(&mut eh);
        ir.hash(&mut eh);
        hash_rt.hash(&mut eh);
        objetivo.unwrap_or("").hash(&mut eh);
        for ruta in &bibliotecas_externas {
            ruta.hash(&mut eh);
            for extra in [ruta.clone(), format!("{ruta}.lib"), format!("{ruta}.a")] {
                if let Ok(md) = std::fs::metadata(&extra) {
                    md.len().hash(&mut eh);
                    if let Ok(m) = md.modified() {
                        if let Ok(d) = m.duration_since(std::time::UNIX_EPOCH) {
                            d.as_secs().hash(&mut eh);
                            d.subsec_nanos().hash(&mut eh);
                        }
                    }
                }
            }
        }
        let directorio_cache_ejecutable = std::env::var_os("FORJA_EXE_CACHE")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("forja-exe-cache"));
        let exe_cache = directorio_cache_ejecutable.join(format!(
            "aot-{:016x}{}",
            eh.finish(),
            if es_windows { ".exe" } else { ".bin" }
        ));
        exe_cache_dest = Some(exe_cache.clone());
        if exe_cache.exists() {
            if let Some(p) = salida.parent() {
                if !p.as_os_str().is_empty() {
                    let _ = std::fs::create_dir_all(p);
                }
            }
            if std::fs::copy(&exe_cache, salida).is_ok() {
                return Ok(());
            }
        }
    }
    // Runtime precompilado en el build release (mismo source/flags): se escribe
    // directo a la caché y se enlaza sin invocar clang sobre el C.
    let embebido: &[u8] = if objetivo.is_none() {
        if usa_ui {
            include_bytes!(concat!(env!("OUT_DIR"), "/runtime_full.o")).as_slice()
        } else {
            include_bytes!(concat!(env!("OUT_DIR"), "/runtime_core.o")).as_slice()
        }
    } else {
        &[]
    };
    let embed_obj = directorio_cache_runtime.join(format!("runtime-embed-{hash_rt}.o"));
    let src_obj = directorio_cache_runtime.join(format!("runtime-src-{hash_rt}.o"));
    let uso_embed = !embebido.is_empty();
    let rt_obj = if uso_embed {
        embed_obj.clone()
    } else {
        src_obj.clone()
    };

    let compilar_runtime_fuente = || -> Result<(), String> {
        if src_obj.exists() {
            return Ok(());
        }
        let rt = directorio.join(if es_macos { "forja_rt.m" } else { "forja_rt.c" });
        std::fs::write(&rt, runtime_src).map_err(|e| e.to_string())?;
        let objeto_temporal = directorio.join(format!("runtime-{}.o", std::process::id()));
        let mut compilar_rt = std::process::Command::new(compilador);
        if let Some(t) = objetivo {
            compilar_rt.arg(format!("--target={t}"));
        }
        compilar_rt.args(banderas.iter().copied());
        if usa_min {
            compilar_rt.arg("-DFORJA_RT_MIN");
        }
        compilar_rt
            .arg("-c")
            .arg(&rt)
            .arg("-o")
            .arg(&objeto_temporal);
        let out_rt = compilar_rt
            .output()
            .map_err(|e| format!("{compilador} no disponible: {e}"))?;
        if !out_rt.status.success() {
            return Err(String::from_utf8_lossy(&out_rt.stderr).into_owned());
        }
        // Otro proceso pudo escribir la misma caché en paralelo.
        let _ = std::fs::rename(&objeto_temporal, &src_obj);
        if !src_obj.exists() {
            if let Ok(bytes) = std::fs::read(&objeto_temporal) {
                let _ = std::fs::write(&src_obj, bytes);
            }
        }
        let _ = std::fs::remove_file(&objeto_temporal);
        Ok(())
    };

    if uso_embed {
        if !rt_obj.exists() {
            let temporal = directorio.join(format!("embed-{}.o", std::process::id()));
            std::fs::write(&temporal, embebido).map_err(|e| e.to_string())?;
            let _ = std::fs::rename(&temporal, &rt_obj);
            if !rt_obj.exists() {
                std::fs::write(&rt_obj, embebido).map_err(|e| e.to_string())?;
            }
            let _ = std::fs::remove_file(&temporal);
        }
    } else {
        compilar_runtime_fuente()?;
    }

    let mut orden = std::process::Command::new(compilador);
    if let Some(t) = objetivo {
        orden.arg(format!("--target={t}"));
    }
    orden.args(banderas.iter().copied());
    // Strip de símbolos: binarios AOT ~5× más chicos (98→20 KiB consola) sin
    // afectar el runtime (no usa backtraces C). En macOS no se pasa -s al ld.
    // `FORJA_AOT_DEBUG=1` conserva símbolos y añade -g para depurar con gdb/lldb.
    let depuracion_aot = std::env::var_os("FORJA_AOT_DEBUG").is_some();
    if depuracion_aot {
        orden.arg("-g");
    } else if es_windows || es_linux {
        orden.arg("-s");
    }
    orden.arg("-o").arg(salida).arg(&ll).arg(&rt_obj);
    if es_windows {
        // `-flto` con el target MSVC de clang exige el enlazador lld.
        orden.arg("-fuse-ld=lld");
        // winsock (`runtime.c`) y GDI/User32 (`ui.c`) no están en la libc de Windows.
        orden.arg("-lws2_32");
        orden.arg("-lgdi32");
        orden.arg("-luser32");
    } else if es_linux {
        // Ventana X11 (`ui.c`): se enlaza contra el runtime del sistema.
        orden.arg("-lm");
        orden.arg("-l:libX11.so.6");
        orden.arg("-pthread");
        orden.arg("-ldl");
    } else if es_macos {
        orden.arg("-framework").arg("Cocoa");
        orden.arg("-framework").arg("CoreGraphics");
        orden.arg("-framework").arg("CoreFoundation");
        orden.arg("-framework").arg("Security");
    } else {
        orden.arg("-lm");
        orden.arg("-pthread");
    }
    // `importar externa`: pasar las librerías al linker para que las llamadas
    // directas a `funcion externa` resuelvan en AOT (como en la VM).
    for ruta in &bibliotecas_externas {
        let p = std::path::Path::new(ruta);
        if es_windows {
            let biblioteca_importada = std::path::PathBuf::from(format!("{ruta}.lib"));
            let biblioteca_a = std::path::PathBuf::from(format!("{ruta}.a"));
            if p.exists() {
                if biblioteca_importada.exists() {
                    orden.arg(biblioteca_importada);
                } else if biblioteca_a.exists() {
                    orden.arg(biblioteca_a);
                } else {
                    orden.arg(p);
                }
            } else if ruta.contains('/') || ruta.contains('\\') {
                orden.arg(ruta);
            }
        } else if p.exists()
            || ruta.contains('/')
            || ruta.ends_with(".so")
            || ruta.ends_with(".dylib")
        {
            orden.arg(ruta);
            if let Some(directorio) = p.parent() {
                if !directorio.as_os_str().is_empty() {
                    orden.arg(format!("-Wl,-rpath,{}", directorio.display()));
                }
            }
        }
    }
    let out = orden
        .output()
        .map_err(|e| format!("{compilador} no disponible: {e}"))?;
    if out.status.success() {
        if let Some(dest) = &exe_cache_dest {
            if let Some(directorio) = dest.parent() {
                let _ = std::fs::create_dir_all(directorio);
            }
            let temporal = dest.with_extension(format!("tmp{}", std::process::id()));
            if std::fs::copy(salida, &temporal).is_ok() {
                let _ = std::fs::rename(&temporal, dest);
                let _ = std::fs::remove_file(&temporal);
            }
        }
        return Ok(());
    }
    if uso_embed {
        // Bitcode embebido incompatible con este clang / corrupto: reintentar
        // compilando el runtime desde fuente (y limpiar la entrada embebida).
        let _ = std::fs::remove_file(&embed_obj);
        compilar_runtime_fuente()?;
        let mut orden2 = std::process::Command::new(compilador);
        if let Some(t) = objetivo {
            orden2.arg(format!("--target={t}"));
        }
        orden2.args(banderas.iter().copied());
        if depuracion_aot {
            orden2.arg("-g");
        } else if es_windows || es_linux {
            orden2.arg("-s");
        }
        if es_windows {
            orden2.arg("-fuse-ld=lld");
        }
        orden2.arg("-o").arg(salida).arg(&ll).arg(&src_obj);
        let out2 = orden2
            .output()
            .map_err(|e| format!("{compilador} no disponible: {e}"))?;
        if out2.status.success() {
            if let Some(dest) = &exe_cache_dest {
                if let Some(directorio) = dest.parent() {
                    let _ = std::fs::create_dir_all(directorio);
                }
                let temporal = dest.with_extension(format!("tmp{}", std::process::id()));
                if std::fs::copy(salida, &temporal).is_ok() {
                    let _ = std::fs::rename(&temporal, dest);
                    let _ = std::fs::remove_file(&temporal);
                }
            }
            return Ok(());
        }
        return Err(String::from_utf8_lossy(&out2.stderr).into_owned());
    }
    Err(String::from_utf8_lossy(&out.stderr).into_owned())
}

/// Directorio de caché de ejecutables nativos (`target/forja-cache`).
fn cache_nativa() -> std::path::PathBuf {
    std::env::var_os("CARGO_TARGET_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("target"))
        .join("forja-cache")
}

/// Compila con **caché**: mismo fuente + mismo runtime + mismas banderas →
/// mismo ejecutable. Sin esto, `destino: auto` paga el `clang -O3 -flto` de
/// ~200 ms en cada corrida.
pub(crate) fn compilar_llvm_nativo_cache(
    fuente: &str,
    variante: &str,
) -> Result<std::path::PathBuf, String> {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    // `env!("CARGO_PKG_VERSION")` es el único lugar del repo que declara la
    // versión: sin ella, un `forja actualizar` seguía reusando el ejecutable
    // que dejó el compilador viejo para la misma fuente.
    env!("CARGO_PKG_VERSION").hash(&mut h);
    fuente.hash(&mut h);
    forja::backend_llvm::RUNTIME_C.hash(&mut h);
    variante.hash(&mut h);
    let directorio = cache_nativa().join(format!("{:016x}", h.finish()));
    let exe = directorio.join(if cfg!(windows) { "main.exe" } else { "main" });
    if exe.exists() {
        return Ok(exe);
    }
    std::fs::create_dir_all(&directorio).map_err(|e| e.to_string())?;
    compilar_llvm_a(fuente, &exe)?;
    Ok(exe)
}

pub(crate) fn compilar_llvm_nativo(fuente: &str) -> Result<std::path::PathBuf, String> {
    let directorio = std::env::temp_dir().join(format!("forja_llvm_{}", std::process::id()));
    std::fs::create_dir_all(&directorio).map_err(|e| e.to_string())?;
    let exe = directorio.join(if cfg!(windows) { "main.exe" } else { "main" });
    compilar_llvm_a(fuente, &exe)?;
    Ok(exe)
}

fn ejecutar_llvm_nativo(fuente: &str, path: &str) -> Result<Vec<String>, String> {
    let exe = compilar_llvm_nativo_cache(fuente, "auto")?;
    let padre = std::path::Path::new(path)
        .parent()
        .unwrap_or(std::path::Path::new("."));
    let dirp = if padre.as_os_str().is_empty() {
        std::path::Path::new(".")
    } else {
        padre
    };
    let salida = std::process::Command::new(&exe)
        .current_dir(dirp)
        .output()
        .map_err(|e| e.to_string())?;
    if !salida.status.success() {
        return Err(String::from_utf8_lossy(&salida.stderr).into_owned());
    }
    Ok(String::from_utf8_lossy(&salida.stdout)
        .lines()
        .map(str::to_string)
        .collect())
}

/// `forja transmitir <archivo.fa> [host:puerto]` — envía un parche al servidor
/// de hot reload (`FHR1` + largo u32 BE + fuente UTF-8). Default: 127.0.0.1:7355
/// (o `FORJA_HOT_RELOAD_ADDR`).
pub(crate) fn cmd_transmitir(args: &[String]) {
    rechazar_flags(args);
    let Some(ruta) = args.first() else {
        eprintln!("Uso: forja transmitir <archivo.fa> [host:puerto]");
        process::exit(1);
    };
    let destino = args
        .get(1)
        .cloned()
        .or_else(|| std::env::var("FORJA_HOT_RELOAD_ADDR").ok())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "127.0.0.1:7355".to_string());
    let fuente = match std::fs::read(ruta) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("❌ No se pudo leer '{ruta}': {e}");
            process::exit(1);
        }
    };
    if fuente.is_empty() || fuente.len() > 10_000_000 {
        eprintln!("❌ El archivo debe pesar entre 1 byte y 10 MB");
        process::exit(1);
    }
    use std::io::{Read, Write};
    let mut stream = match std::net::TcpStream::connect(&destino) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("❌ No se pudo conectar a {destino}: {e}");
            process::exit(1);
        }
    };
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(3)));
    let mut paquete = Vec::with_capacity(8 + fuente.len());
    paquete.extend_from_slice(b"FHR1");
    paquete.extend_from_slice(&(fuente.len() as u32).to_be_bytes());
    paquete.extend_from_slice(&fuente);
    if let Err(e) = stream.write_all(&paquete).and_then(|_| stream.flush()) {
        eprintln!("❌ Error enviando a {destino}: {e}");
        process::exit(1);
    }
    let mut resp = [0u8; 64];
    let n = stream.read(&mut resp).unwrap_or(0);
    let resp = String::from_utf8_lossy(&resp[..n]);
    if resp.trim() == "OK" {
        println!("✅ Parche enviado a {destino} ({} bytes)", fuente.len());
    } else if resp.is_empty() {
        println!("⚠️  Parche enviado a {destino}, sin respuesta del servidor");
    } else {
        eprintln!("❌ El servidor rechazó el parche: {}", resp.trim());
        process::exit(1);
    }
}

/// forja ejecutar <archivo.fa>
/// Ejecuta un archivo .fa en la VM seleccionada (default: ForjaFast)
/// Motor y destino: `motor` (rapido|vm|jit) y `destino` (maquina|ensamblador|nativo).
/// --asm            : compila a ASM nativo y ejecuta (requiere gcc)
pub(crate) fn cmd_ejecutar(args: &[String]) {
    rechazar_flags(args);
    let Some(path) = args.first() else {
        eprintln!("Uso: forja ejecutar <archivo.fa>");
        process::exit(1);
    };

    // Comportamiento desde `forja.yaml` (ver `mostrar_ayuda()` y `config`).
    let cfg = forja::config::actual();
    let vm_mode = cfg.motor.to_lowercase();
    let destino = cfg.destino.to_lowercase();
    let asm_mode = destino == "ensamblador" || destino == "asm";
    let nativo_mode = matches!(destino.as_str(), "nativo" | "native" | "gui");
    let fast_math_flag = cfg.matematica_rapida; //
    let backtrace_flag = cfg.pila; // pila de llamadas
    let verificar_contratos = cfg.contratos;
    let max_archivo = cfg.max_archivo_mb;
    let allow_net = opcion(&cfg.permitir_red);
    let allow_port = opcion(&cfg.permitir_puertos);
    let pgo_modo = opcion(&cfg.perfil);

    // Construir SandboxRed a partir del entorno
    let sandbox = construir_sandbox(allow_net, allow_port);

    let fuente = match forja::leer_archivo_con_limite(path, max_archivo) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{}", e);
            process::exit(1);
        }
    };

    if nativo_mode {
        eprintln!(
            "❌ `destino: nativo`/`gui` era la GUI anterior (transpilada a Rust) y ya no existe.\n\
             Dejá `destino: maquina` para la VM, `forja aot <archivo.fa>` para AOT nativo, \
             o `forja-rt-gui <archivo.fa>` para ejecutar apps `std/ui`."
        );
        process::exit(1);
    }

    // Apps de la UI inmediata: usar el runtime gráfico (misma UI que AOT, sin
    // depender de clang). Si no está instalado, avisar claro.
    if usa_ui_inmediata(&fuente) {
        if let Some(rt) = ruta_runtime_gui() {
            let estado = std::process::Command::new(&rt)
                .arg(path)
                .status()
                .map_err(|e| format!("no se pudo ejecutar '{}': {e}", rt.display()));
            match estado {
                Ok(s) => process::exit(s.code().unwrap_or(1)),
                Err(e) => {
                    eprintln!("❌ {e}");
                    process::exit(1);
                }
            }
        }
        eprintln!(
            "❌ Esta app usa `std/ui` y falta el runtime gráfico `forja-rt-gui`.\n\
             Compilalo con: cargo build -p forja-gui-rt --bin forja-rt-gui"
        );
        process::exit(1);
    }

    // Compilar con clang en cada `forja ejecutar` cuesta ~200 ms (y sólo se
    // intentaba si el fuente no contiene "importar", un heurístico por
    // substring). Ahora es opt-in explícito: `destino: auto` en forja.yaml.
    // Por defecto (`maquina`) se usa la VM, que compila en <1 ms.
    let auto_asm = destino == "auto"
        && !asm_mode
        && !nativo_mode
        && !cfg.estricto
        && !fuente.contains("requiere")
        && !fuente.contains("asegura")
        && !fuente.contains("importar")
        && !fuente.contains("entrada(");
    if auto_asm {
        if let Ok(salida) = ejecutar_llvm_nativo(&fuente, path) {
            for linea in salida {
                println!("{}", linea);
            }
            return;
        }
        if let Ok(salida) = ejecutar_asm(&fuente, path) {
            for linea in salida {
                println!("{}", linea);
            }
            return;
        }
    }

    if asm_mode {
        match ejecutar_asm(&fuente, path) {
            Ok(salida) => {
                for linea in salida {
                    println!("{}", linea);
                }
                return;
            }
            // Fallback: si el programa usa construcciones que ASM no cubre,
            // seguir con la VM en vez de abortar.
            Err(e) => eprintln!("⚠️  ASM no disponible ({e}); usando VM"),
        }
    }

    // Determinar directorio raíz del proyecto (busca hacia arriba hasta encontrar stdlib/)
    fn encontrar_raiz_proyecto(path: &std::path::Path) -> std::path::PathBuf {
        let directorio = if path.is_file() {
            path.parent().unwrap_or(std::path::Path::new("."))
        } else {
            path
        };
        for ancestor in directorio.ancestors() {
            if ancestor.join("library").exists() || ancestor.join("stdlib").exists() {
                return ancestor.to_path_buf();
            }
        }
        directorio.to_path_buf()
    }
    let directorio_raiz = encontrar_raiz_proyecto(std::path::Path::new(path));

    // con `backtrace: true` usamos la variante que preserva la pila de
    // llamadas. Solo aplica a la VM rápida (`rapido`/`vm`); los demás modos
    // caen al flujo normal.
    if backtrace_flag && matches!(vm_mode.as_str(), "rapido" | "vm") && pgo_modo.is_none() {
        let resultado = forja::ejecutar_con_opciones_desde_backtrace(
            &fuente,
            &directorio_raiz,
            verificar_contratos,
            Some(sandbox),
        );
        match resultado {
            Ok(salida) => {
                for linea in salida {
                    println!("{}", linea);
                }
            }
            Err((mensaje, backtrace)) => {
                eprintln!(
                    "{}",
                    forja::error::formatear_error_runtime(&mensaje, &backtrace)
                );
                process::exit(1);
            }
        }
        return;
    }

    let resultado = match vm_mode.as_str() {
        "rapido" | "vm" => {
            if let Some(modo) = &pgo_modo {
                if modo == "usar" {
                    forja::ejecutar_con_pgo_usar(&fuente, &directorio_raiz)
                } else {
                    forja::ejecutar_con_pgo_desde(&fuente, &directorio_raiz)
                }
            } else if fast_math_flag {
                forja::ejecutar_con_opciones_desde_fast_math(
                    &fuente,
                    &directorio_raiz,
                    verificar_contratos,
                    Some(sandbox),
                )
            } else {
                forja::ejecutar_con_opciones_desde(
                    &fuente,
                    &directorio_raiz,
                    verificar_contratos,
                    Some(sandbox),
                )
            }
        }
        "jit" => forja::ejecutar_jit(&fuente),
        _ => forja::ejecutar_vm(&fuente), // Default: ForjaFast
    };

    match resultado {
        Ok(salida) => {
            for linea in salida {
                println!("{}", linea);
            }
        }
        Err(e) => {
            eprintln!("Error en ejecución: {}", e);
            process::exit(1);
        }
    }
}

pub(crate) fn construir_sandbox(
    allow_net: Option<String>,
    allow_port: Option<String>,
) -> forja::sandbox::SandboxRed {
    let mut sandbox = forja::sandbox::SandboxRed::nuevo();

    if let Some(hosts_str) = allow_net {
        let hosts: Vec<String> = hosts_str.split(',').map(|s| s.trim().to_string()).collect();
        sandbox.hosts_permitidos = Some(hosts.clone());
        if hosts.contains(&"*".to_string()) && allow_port.is_none() {
            sandbox.puertos_permitidos = None;
        } else {
            sandbox.puertos_permitidos = Some(vec![]);
        }
    }

    if let Some(puertos_str) = allow_port {
        if puertos_str == "*" || puertos_str.is_empty() {
            sandbox.puertos_permitidos = None;
        } else {
            let puertos: Vec<u16> = puertos_str
                .split(',')
                .filter_map(|s| s.trim().parse().ok())
                .collect();
            sandbox.puertos_permitidos = Some(puertos);
        }
        // Si hay `allow_port` pero no `allow_net`, habilitamos todos los hosts
        if sandbox.hosts_permitidos.is_none() {
            sandbox.hosts_permitidos = Some(vec!["*".to_string()]);
        }
    }

    sandbox
}

/// Compila un programa Forja a ASM nativo, lo ensambla con gcc -O2 y lo ejecuta.
/// Devuelve las líneas de output del programa.
pub(crate) fn ejecutar_asm(fuente: &str, entrada_ruta: &str) -> Result<Vec<String>, String> {
    use std::process::Command;

    // 1. Compilar a ASM con el mismo pipeline que `forja asm`: imports
    // resueltos y lo inalcanzable podado. Sin eso la stdlib no se inlineaba y
    // `modulo.funcion(...)` llegaba como acceso a miembro.
    use forja::compiler_asm;

    let asm_code = forja::compilar_a_asm_desde(
        fuente,
        &raiz_proyecto(),
        compiler_asm::DestinoArch::detect(),
    )
    .map_err(|e| {
        let detalle = e
            .iter()
            .map(|err| err.to_string())
            .collect::<Vec<_>>()
            .join(" | ");
        format!("Error de compilación ASM: {detalle}")
    })?;

    // 2. Escribir ASM a archivo temporal
    let stem = Path::new(entrada_ruta)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("output");
    let ruta_asm = format!("{}_asm.s", stem);
    let exe_ruta = if cfg!(target_os = "windows") {
        format!("{}_asm.exe", stem)
    } else {
        format!("{}_asm", stem)
    };

    std::fs::write(&ruta_asm, &asm_code).map_err(|e| format!("Error escribiendo ASM: {}", e))?;

    // 3. Compilar con gcc -O2
    let salida = Command::new("gcc")
        .args(["-O2", "-o", &exe_ruta, &ruta_asm])
        .output()
        .map_err(|e| format!("Error ejecutando gcc: {}. ¿Está instalado?", e))?;

    if !salida.status.success() {
        let stderr = String::from_utf8_lossy(&salida.stderr);
        let _ = std::fs::remove_file(&ruta_asm);
        return Err(format!("gcc falló:\n{}", stderr));
    }

    // 4. Ejecutar binario
    let ejecutar_salida = Command::new(if cfg!(target_os = "windows") {
        if exe_ruta.starts_with(".\\") {
            exe_ruta.clone()
        } else {
            format!(".\\{}", exe_ruta)
        }
    } else {
        format!("./{}", exe_ruta)
    })
    .output()
    .map_err(|e| format!("Error ejecutando binario: {}", e))?;

    // 5. Limpiar archivos temporales
    let _ = std::fs::remove_file(&ruta_asm);
    let _ = std::fs::remove_file(&exe_ruta);

    let stdout = String::from_utf8_lossy(&ejecutar_salida.stdout);
    Ok(stdout.lines().map(|s| s.to_string()).collect())
}

/// Ejecuta un programa Forja que usa GUI, compilándolo a nativo con cargo
/// y ejecutando el binario resultante.
/// Equivalente a hacer: forja transpile + cd dir + cargo run
/// forja fmt|formatear|format <archivo.fa>
/// Recorre recursivamente un directorio y devuelve todas las rutas `.fa`.
pub(crate) fn recolectar_archivos_fa(directorio: &Path, out: &mut Vec<String>) {
    let entries = match fs::read_dir(directorio) {
        Ok(e) => e,
        Err(_) => return,
    };
    for entrada in entries.filter_map(|e| e.ok()) {
        let ruta_hijo = entrada.path();
        if ruta_hijo.is_dir() {
            recolectar_archivos_fa(&ruta_hijo, out);
        } else if ruta_hijo
            .extension()
            .map(|ext| ext == "fa")
            .unwrap_or(false)
        {
            out.push(ruta_hijo.to_string_lossy().to_string());
        }
    }
}
