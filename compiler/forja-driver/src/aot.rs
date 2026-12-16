//! Generación de ejecutables AOT (stub + payload + footer FBC).
//!
//! El payload es siempre el **bytecode** de la VM, con footer `FBC`
//! (`stub forja-rt.exe` + bytecode + [tamaño u32 LE] + `FBC\0`).

use std::fs;

const FBC_MAGIC: &[u8; 4] = b"FBC\0";

/// Arma el ejecutable: `stub` + `payload` + [tamaño u32 LE] + magic `FBC`.
pub fn generar_ejecutable(payload: &[u8], salida: &str) -> Result<(), String> {
    // 1. Obtener la ruta del compilador original (antes de shadow copy)
    let ruta_propia = std::env::var("FORJA_ORIGINAL_EXE")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::env::current_exe().unwrap_or_default());

    if ruta_propia.as_os_str().is_empty() {
        return Err("No se pudo obtener la ruta del ejecutable compilador".to_string());
    }

    // 2. Buscar el stub runtime en el mismo directorio: `forja-rt(.exe)` (VM).
    let rt_name = if cfg!(target_os = "windows") {
        "forja-rt.exe"
    } else {
        "forja-rt"
    };
    let ruta_rt = ruta_propia.with_file_name(rt_name);

    let stub = if ruta_rt.exists() {
        fs::read(&ruta_rt)
            .map_err(|e| format!("Error leyendo stub runtime '{}': {}", ruta_rt.display(), e))?
    } else {
        // Fallback en desarrollo: usar el ejecutable en ejecución como stub
        fs::read(&ruta_propia).map_err(|e| {
            format!(
                "Error leyendo stub de desarrollo '{}': {}",
                ruta_propia.display(),
                e
            )
        })?
    };

    // 3. Escribir stub + payload + footer
    let mut binario = Vec::with_capacity(stub.len() + payload.len() + 8);
    binario.extend_from_slice(&stub);
    binario.extend_from_slice(payload);

    // Footer: [4 bytes: size u32 LE][4 bytes: magic]
    let tamano_bytes = (payload.len() as u32).to_le_bytes();
    binario.extend_from_slice(&tamano_bytes);
    binario.extend_from_slice(FBC_MAGIC);

    // 4. Escribir archivo de salida
    fs::write(salida, &binario).map_err(|e| format!("Error escribiendo '{}': {}", salida, e))?;

    // El stub tiene que quedar ejecutable: `fs::write` crea el archivo con
    // 0644 y en Linux/macOS `./programa` falla con "Permission denied".
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let modo = fs::metadata(salida)
            .map(|m| m.permissions().mode())
            .unwrap_or(0o755);
        fs::set_permissions(salida, fs::Permissions::from_mode(modo | 0o111))
            .map_err(|e| format!("Error dando permisos a '{}': {}", salida, e))?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::FBC_MAGIC;

    #[test]
    fn magic_del_footer_es_fbc() {
        assert_eq!(FBC_MAGIC, b"FBC\0");
    }
}
