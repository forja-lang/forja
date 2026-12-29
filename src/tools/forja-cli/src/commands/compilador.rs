//! Elección del compilador nativo para AOT.
//!
//! Forja emite LLVM IR: sólo sirven herramientas que sepan bajarlo a máquina
//! (clang, zig cc, o `cc` cuando es un alias de clang). `gcc` no entiende `.ll`
//! y se descarta al probarlo. La elección se puede forzar con `compilador:` en
//! `forja.yaml` o con `FORJA_CC`; si no, se prueba la primera candidata
//! instalada que pase un `.ll` real.

use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Herramienta {
    pub etiqueta: &'static str,
    pub programa: String,
    pub prefijo: Vec<String>,
}

impl Herramienta {
    pub(crate) fn comando(&self) -> Command {
        let mut c = Command::new(&self.programa);
        c.args(&self.prefijo);
        c
    }

    pub(crate) fn descripcion(&self) -> String {
        if self.prefijo.is_empty() {
            self.programa.clone()
        } else {
            format!("{} {}", self.programa, self.prefijo.join(" "))
        }
    }

    pub(crate) fn id(&self) -> String {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        "forja-herramienta-v1".hash(&mut h);
        self.etiqueta.hash(&mut h);
        self.programa.hash(&mut h);
        self.prefijo.hash(&mut h);
        if let Ok(md) = std::fs::metadata(&self.programa) {
            md.len().hash(&mut h);
            if let Ok(m) = md.modified() {
                if let Ok(d) = m.duration_since(UNIX_EPOCH) {
                    d.as_secs().hash(&mut h);
                    d.subsec_nanos().hash(&mut h);
                }
            }
        }
        format!("{:016x}", h.finish())
    }

    fn desde_programa(etiqueta: &'static str, nombre: &str, prefijo: &[&str]) -> Self {
        let programa = buscar_en_ruta(nombre)
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| nombre.to_string());
        Self {
            etiqueta,
            programa,
            prefijo: prefijo.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn desde_seleccion(texto: &str) -> Self {
        let s = texto.trim();
        let lower = s.to_lowercase();
        let nombre = lower.replace('\\', "/");
        if lower == "zig" || lower == "zig cc" || lower == "zig-cc" {
            return Self::desde_programa("zig", "zig", &["cc"]);
        }
        if nombre.ends_with("/zig") || nombre.ends_with("/zig.exe") {
            let programa = buscar_en_ruta(s)
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|| s.to_string());
            return Self {
                etiqueta: "zig",
                programa,
                prefijo: vec!["cc".to_string()],
            };
        }
        let es_clang =
            lower == "clang" || nombre.ends_with("/clang") || nombre.ends_with("/clang.exe");
        Self {
            etiqueta: if es_clang { "clang" } else { "personalizado" },
            programa: buscar_en_ruta(s)
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|| s.to_string()),
            prefijo: Vec::new(),
        }
    }
}

fn buscar_en_ruta(nombre: &str) -> Option<PathBuf> {
    let directo = Path::new(nombre);
    if directo.is_file() {
        return Some(directo.to_path_buf());
    }
    if nombre.contains('/') || nombre.contains('\\') {
        return None;
    }
    let paths = std::env::var_os("PATH")?;
    for directorio in std::env::split_paths(&paths) {
        let p = directorio.join(nombre);
        if p.is_file() {
            return Some(p);
        }
        #[cfg(windows)]
        {
            if !nombre.to_lowercase().ends_with(".exe") {
                let pe = directorio.join(format!("{nombre}.exe"));
                if pe.is_file() {
                    return Some(pe);
                }
            }
        }
    }
    None
}

fn clangs_versionados() -> Vec<Herramienta> {
    let mut res = Vec::new();
    let Some(paths) = std::env::var_os("PATH") else {
        return res;
    };
    let mut vistos = std::collections::BTreeSet::new();
    for directorio in std::env::split_paths(&paths) {
        let Ok(entradas) = std::fs::read_dir(&directorio) else {
            continue;
        };
        for entrada in entradas.flatten() {
            let ruta = entrada.path();
            if !ruta.is_file() {
                continue;
            }
            let nombre = entrada.file_name().to_string_lossy().to_lowercase();
            let base = nombre.strip_suffix(".exe").unwrap_or(&nombre);
            let Some(resto) = base.strip_prefix("clang-") else {
                continue;
            };
            if resto.is_empty() || !resto.chars().all(|c| c.is_ascii_digit() || c == '.') {
                continue;
            }
            let texto = ruta.to_string_lossy().to_string();
            if vistos.insert(texto.clone()) {
                res.push(Herramienta {
                    etiqueta: "clang",
                    programa: texto,
                    prefijo: Vec::new(),
                });
            }
        }
    }
    // Clang más nuevos primero dentro de las versiones con nombre.
    res.sort_by(|a, b| b.programa.cmp(&a.programa));
    res
}

fn candidatos_automaticos() -> Vec<Herramienta> {
    let mut v = Vec::new();
    if buscar_en_ruta("clang").is_some() {
        v.push(Herramienta::desde_programa("clang", "clang", &[]));
    }
    v.extend(clangs_versionados());
    if buscar_en_ruta("zig").is_some() {
        v.push(Herramienta::desde_programa("zig", "zig", &["cc"]));
    }
    if buscar_en_ruta("cc").is_some() {
        v.push(Herramienta::desde_programa("cc", "cc", &[]));
    }
    v
}

fn directorio_cache_probe() -> PathBuf {
    std::env::var_os("FORJA_RUNTIME_CACHE")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("forja-runtime-cache"))
        .join("probes")
}

fn resumen_error(stderr: &[u8], stdout: &[u8]) -> String {
    let texto = if stderr.is_empty() { stdout } else { stderr };
    let s = String::from_utf8_lossy(texto);
    let linea = s
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("falló la compilación de prueba");
    let mut recorte: String = linea.chars().take(240).collect();
    if linea.chars().count() > 240 {
        recorte.push('…');
    }
    recorte
}

/// Compila un `.ll` mínimo a ejecutable. Esto descarta gcc (no entiende LLVM
/// IR), `cc` que apunta a gcc y toolchains clang sin linker/utilidades.
fn probar(h: &Herramienta) -> Result<(), String> {
    let marcador = directorio_cache_probe().join(format!("{}-{}.ok", h.etiqueta, h.id()));
    if marcador.is_file() {
        return Ok(());
    }

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let directorio =
        std::env::temp_dir().join(format!("forja_cc_probe_{}_{}", std::process::id(), nanos));
    std::fs::create_dir_all(&directorio).map_err(|e| format!("no pude crear temporal: {e}"))?;

    let ll = directorio.join("prueba.ll");
    let exe = directorio.join(if cfg!(windows) {
        "prueba.exe"
    } else {
        "prueba"
    });
    let ir = "define i32 @main() {\nentry:\n  ret i32 0\n}\n";
    if let Err(e) = std::fs::write(&ll, ir) {
        let _ = std::fs::remove_dir_all(&directorio);
        return Err(format!("no pude escribir la prueba: {e}"));
    }

    let mut cmd = h.comando();
    cmd.arg("-O0");
    if cfg!(windows) && h.etiqueta != "zig" {
        cmd.arg("-fuse-ld=lld");
    }
    cmd.arg("-o").arg(&exe).arg(&ll);
    let salida = cmd.output();
    let _ = std::fs::remove_dir_all(&directorio);

    match salida {
        Err(e) => Err(format!("no se pudo ejecutar: {e}")),
        Ok(o) if o.status.success() => {
            if let Some(p) = marcador.parent() {
                let _ = std::fs::create_dir_all(p);
            }
            let _ = std::fs::write(&marcador, "ok\n");
            Ok(())
        }
        Ok(o) => Err(resumen_error(&o.stderr, &o.stdout)),
    }
}

fn explicar_fallos(intentos: &[(Herramienta, String)], elegido: bool) -> String {
    let mut s = String::new();
    if elegido {
        s.push_str("El compilador elegido no pasó la prueba con LLVM IR:\n");
    } else {
        s.push_str("No encontré un compilador compatible con LLVM IR (clang o zig):\n");
    }
    for (h, error) in intentos {
        s.push_str(&format!("  - {}: {}\n", h.descripcion(), error));
    }
    s.push_str(
        "Sugerencias (deben compilar LLVM IR; gcc no sirve para AOT actual):\n\
         \x20 - clang + lld: Linux `sudo apt install clang lld`; macOS `xcode-select --install`;\n\
         \x20   Windows `winget install LLVM.LLVM`\n\
         \x20 - Zig portable (trae clang + lld + libc): https://ziglang.org/download/\n\
         Para elegir uno, poné `compilador: clang` o `compilador: zig` en forja.yaml\n\
         (o usá FORJA_CC con el nombre/ruta del ejecutable).",
    );
    s
}

/// Devuelve la herramienta a usar. Prioridad: `FORJA_CC`, `compilador:` en
/// `forja.yaml`, y si están vacíos busca automáticamente entre las permitidas.
pub(crate) fn elegir_compilador() -> Result<Herramienta, String> {
    let env = std::env::var("FORJA_CC")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let cfg = forja::config::actual().compilador;
    let elegido = env.or_else(|| {
        let c = cfg.trim();
        if c.is_empty() {
            None
        } else {
            Some(c.to_string())
        }
    });

    if let Some(texto) = elegido {
        let h = Herramienta::desde_seleccion(&texto);
        return match probar(&h) {
            Ok(()) => Ok(h),
            Err(e) => Err(explicar_fallos(&[(h, e)], true)),
        };
    }

    let candidatos = candidatos_automaticos();
    if candidatos.is_empty() {
        return Err(explicar_fallos(
            &[(
                Herramienta {
                    etiqueta: "auto",
                    programa: "clang / zig / cc".to_string(),
                    prefijo: Vec::new(),
                },
                "ninguna instalada en PATH".to_string(),
            )],
            false,
        ));
    }

    let mut intentos = Vec::new();
    for h in candidatos {
        match probar(&h) {
            Ok(()) => return Ok(h),
            Err(e) => intentos.push((h, e)),
        }
    }
    Err(explicar_fallos(&intentos, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seleccion_zig_agrega_cc() {
        let h = Herramienta::desde_programa("zig", "zig", &["cc"]);
        assert_eq!(h.etiqueta, "zig");
        assert_eq!(h.prefijo, vec!["cc"]);
        let h2 = Herramienta::desde_seleccion("zig");
        assert_eq!(h2.prefijo, vec!["cc".to_string()]);
    }

    #[test]
    fn probar_rechaza_no_compilador() {
        let h = Herramienta {
            etiqueta: "falso",
            programa: if cfg!(windows) {
                "no_existe_forja_cc".to_string()
            } else {
                "no_existe_forja_cc".to_string()
            },
            prefijo: Vec::new(),
        };
        assert!(probar(&h).is_err());
    }
}
