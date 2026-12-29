//! Instalador nativo de Forja para la terminal.
//!
//! Reemplaza a los instaladores MSI/GUI y a la lógica de `scripts/install.*`:
//! descarga el paquete de la release, verifica SHA-256 (y cosign si está),
//! copia los componentes elegidos, actualiza PATH y escribe `install.json`.
//!
//! Se usa desde `forja instalador` y desde el binario `forja-instalador`
//! (publicado como `forja-setup-<plataforma>`).

use crate::error::color;
use serde_json::Value;
use std::fs;
use std::io::{self, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const REPO: &str = "forja-lang/forja";
const BINARIOS: [&str; 5] = [
    "forja",
    "forja-lsp",
    "forja-dap",
    "forja-rt",
    "forja-rt-gui",
];
const DOCS: [&str; 4] = ["README.md", "COMANDOS.md", "INSTRUCCIONES.md", "LICENSE.md"];

#[derive(Debug, Clone)]
pub struct Asset {
    pub nombre: String,
    pub url: String,
    pub digest: Option<String>,
    pub tamano: Option<u64>,
}

#[derive(Debug, Clone)]
struct Release {
    version: String,
    tag: String,
    asset: Asset,
}

#[derive(Debug, Clone)]
pub struct Opciones {
    pub version: String,
    pub directorio: PathBuf,
    pub directorio_bin: Option<PathBuf>,
    pub features: Vec<String>,
    pub agregar_a_ruta: bool,
    pub asociar_fa: bool,
}

// ── Colores y entrada ─────────────────────────────────────────────────────

fn color_activo() -> bool {
    crate::error::color_mode()
        && std::env::var_os("NO_COLOR").is_none()
        && io::stdout().is_terminal()
}

fn pintar(codigo: &str, texto: &str) -> String {
    if color_activo() {
        format!("{codigo}{texto}{}", color::REINICIO)
    } else {
        texto.to_string()
    }
}

fn paso_correcto(mensaje: &str) {
    println!("  {} {}", pintar(color::VERDE, "✔"), mensaje);
}

fn paso_informacion(mensaje: &str) {
    println!("  {} {}", pintar(color::CYAN, "›"), mensaje);
}

fn paso_aviso(mensaje: &str) {
    println!("  {} {}", pintar(color::AMARILLO, "!"), mensaje);
}

fn env_no_vacio(nombre: &str) -> Option<String> {
    std::env::var(nombre)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn env_booleano(nombre: &str) -> Option<bool> {
    let v = env_no_vacio(nombre)?.to_lowercase();
    match v.as_str() {
        "1" | "si" | "sí" | "true" | "verdadero" | "on" => Some(true),
        "0" | "no" | "false" | "falso" | "off" => Some(false),
        _ => None,
    }
}

fn pregunta(texto: &str, defecto: &str) -> String {
    print!(
        "{} {} {}: ",
        pintar(color::CYAN, "?"),
        texto,
        pintar(color::GRIS, &format!("[{defecto}]"))
    );
    let _ = io::stdout().flush();
    let mut linea = String::new();
    if io::stdin().read_line(&mut linea).is_err() {
        return defecto.to_string();
    }
    let t = linea.trim();
    if t.is_empty() {
        defecto.to_string()
    } else {
        t.to_string()
    }
}

fn confirmar(texto: &str, defecto: bool) -> bool {
    let resp = pregunta(texto, if defecto { "S" } else { "n" }).to_lowercase();
    matches!(resp.as_str(), "s" | "si" | "sí" | "y" | "yes" | "1")
}

fn expandir_usuario(texto: &str) -> PathBuf {
    let t = texto.trim();
    if let Some(resto) = t.strip_prefix("~/").or_else(|| t.strip_prefix("~\\")) {
        if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
            return PathBuf::from(home).join(resto);
        }
    }
    PathBuf::from(t)
}

// ── Plataforma ────────────────────────────────────────────────────────────

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
pub(crate) fn plataforma_nombre() -> Result<&'static str, String> {
    Ok("windows-x64")
}
#[cfg(all(target_os = "windows", target_arch = "aarch64"))]
pub(crate) fn plataforma_nombre() -> Result<&'static str, String> {
    Ok("windows-arm64")
}
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(crate) fn plataforma_nombre() -> Result<&'static str, String> {
    Ok("linux-x64")
}
#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
pub(crate) fn plataforma_nombre() -> Result<&'static str, String> {
    Ok("linux-arm64")
}
#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
pub(crate) fn plataforma_nombre() -> Result<&'static str, String> {
    Ok("macos-x64")
}
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub(crate) fn plataforma_nombre() -> Result<&'static str, String> {
    Ok("macos-arm64")
}
#[cfg(not(any(
    all(
        target_os = "windows",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ),
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ),
    all(
        target_os = "macos",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ),
)))]
pub(crate) fn plataforma_nombre() -> Result<&'static str, String> {
    Err(format!(
        "Plataforma no soportada: {} / {}",
        std::env::consts::OS,
        std::env::consts::ARCH
    ))
}

pub(crate) fn extension_paquete() -> &'static str {
    if cfg!(windows) {
        "zip"
    } else {
        "tar.gz"
    }
}

fn nombre_binario(nombre: &str) -> String {
    if cfg!(windows) {
        format!("{nombre}.exe")
    } else {
        nombre.to_string()
    }
}

pub(crate) fn directorio_por_defecto() -> PathBuf {
    if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
            .join("Programs")
            .join("Forja")
    } else {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".forja")
    }
}

pub(crate) fn directorio_bin_por_defecto() -> Option<PathBuf> {
    if cfg!(windows) {
        None
    } else {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/bin"))
    }
}

// ── Componentes ───────────────────────────────────────────────────────────

fn componentes_todos() -> Vec<String> {
    vec![
        "Core".to_string(),
        "Ejemplos".to_string(),
        "LanguageServer".to_string(),
        "Debugger".to_string(),
        "Runtime".to_string(),
    ]
}

fn parsear_componentes(texto: &str) -> Vec<String> {
    let t = texto.trim().to_lowercase();
    if t.is_empty() || matches!(t.as_str(), "todo" | "todos" | "all" | "completo") {
        componentes_todos()
    } else {
        crate::actualizar::normalizar_componentes(texto)
    }
}

fn texto_componentes(features: &[String]) -> String {
    let todas = componentes_todos();
    if todas.iter().all(|f| features.iter().any(|x| x == f)) {
        return "todo".to_string();
    }
    let mut partes = Vec::new();
    for (id, corto) in [
        ("LanguageServer", "lsp"),
        ("Debugger", "dap"),
        ("Runtime", "rt"),
        ("Ejemplos", "ejemplos"),
    ] {
        if features.iter().any(|f| f == id) {
            partes.push(corto);
        }
    }
    if partes.is_empty() {
        "core".to_string()
    } else {
        partes.join(", ")
    }
}

fn binarios_seleccionados<'a>(features: &[String]) -> Vec<&'a str> {
    let mut v: Vec<&'static str> = vec!["forja"];
    if features.iter().any(|f| f == "LanguageServer") {
        v.push("forja-lsp");
    }
    if features.iter().any(|f| f == "Debugger") {
        v.push("forja-dap");
    }
    if features.iter().any(|f| f == "Runtime") {
        v.push("forja-rt");
        v.push("forja-rt-gui");
    }
    v
}

// ── Red y descarga ────────────────────────────────────────────────────────

fn curl_bytes(url: &str) -> Result<Vec<u8>, String> {
    let salida = Command::new("curl")
        .args([
            "-fsSL",
            "--connect-timeout",
            "10",
            "--max-time",
            "45",
            "-A",
            "forja-instalador",
            "-H",
            "Accept: application/vnd.github+json",
            url,
        ])
        .output()
        .map_err(|e| format!("No pude ejecutar curl: {e}"))?;

    if salida.status.success() {
        Ok(salida.stdout)
    } else {
        Err(format!(
            "No pude consultar {url}: {}",
            String::from_utf8_lossy(&salida.stderr).trim()
        ))
    }
}

fn curl_a_archivo(url: &str, destino: &Path) -> Result<(), String> {
    let salida = Command::new("curl")
        .args([
            "-fsSL",
            "--connect-timeout",
            "10",
            "--max-time",
            "180",
            "-A",
            "forja-instalador",
            "-o",
        ])
        .arg(destino)
        .arg("--")
        .arg(url)
        .output()
        .map_err(|e| format!("No pude ejecutar curl: {e}"))?;

    if salida.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&salida.stderr).trim().to_string())
    }
}

fn formatear_tamano(bytes: u64) -> String {
    const K: f64 = 1024.0;
    let b = bytes as f64;
    if b >= K * K * K {
        format!("{:.1} GB", b / (K * K * K))
    } else if b >= K * K {
        format!("{:.1} MB", b / (K * K))
    } else if b >= K {
        format!("{:.1} KB", b / K)
    } else {
        format!("{bytes} B")
    }
}

fn dibujar_barra(etiqueta: &str, actual: u64, total: u64, inicio: Instant, con_color: bool) {
    const ANCHO: usize = 28;
    let pct = if total > 0 {
        Some(((actual as f64 / total as f64) * 100.0).min(100.0))
    } else {
        None
    };
    let relleno = match pct {
        Some(p) => ((p / 100.0) * ANCHO as f64).round() as usize,
        None => ((inicio.elapsed().as_millis() / 120) as usize) % ANCHO,
    };
    let lleno = "█".repeat(relleno.min(ANCHO));
    let vacio = "░".repeat(ANCHO.saturating_sub(relleno));
    let barra = if con_color {
        format!(
            "{}{}{}{}{}",
            color::CYAN,
            lleno,
            color::GRIS,
            vacio,
            color::REINICIO
        )
    } else {
        format!("{lleno}{vacio}")
    };

    let mut linea = format!("  {} {} ", pintar(color::NEGRITA, etiqueta), barra);
    if let Some(p) = pct {
        linea.push_str(&format!("{:>3.0}% ", p));
    } else {
        linea.push_str("  …  ");
    }
    linea.push_str(&format!(
        "{} / {}",
        formatear_tamano(actual),
        formatear_tamano(total)
    ));

    let seg = inicio.elapsed().as_secs_f64().max(0.001);
    let vel = actual as f64 / seg;
    if vel >= 1.0 {
        linea.push_str(&format!("  {}/s", formatear_tamano(vel as u64)));
        if total > actual && vel > 0.0 {
            let eta = ((total - actual) as f64 / vel) as u64;
            linea.push_str(&format!("  ETA {:02}:{:02}", eta / 60, eta % 60));
        }
    }

    print!("\r\x1b[2K{linea}");
    let _ = io::stdout().flush();
}

pub(crate) fn descargar_con_progreso(
    url: &str,
    destino: &Path,
    etiqueta: &str,
    total: Option<u64>,
) -> Result<(), String> {
    if let Some(p) = destino.parent() {
        fs::create_dir_all(p).map_err(|e| format!("No pude crear {}: {e}", p.display()))?;
    }
    let _ = fs::remove_file(destino);

    let tty = io::stdout().is_terminal();
    if !tty {
        paso_informacion(&format!(
            "Descargando {etiqueta}{}…",
            total
                .map(|t| format!(" ({})", formatear_tamano(t)))
                .unwrap_or_default()
        ));
    }

    let mut cmd = Command::new("curl");
    cmd.args([
        "-fsSL",
        "--retry",
        "3",
        "--retry-delay",
        "1",
        "--connect-timeout",
        "15",
        "--max-time",
        "900",
        "-A",
        "forja-instalador",
        "-o",
    ])
    .arg(destino)
    .arg("--")
    .arg(url)
    .stdout(Stdio::null());

    let mut hijo = cmd
        .spawn()
        .map_err(|e| format!("No pude ejecutar curl: {e}"))?;

    let inicio = Instant::now();
    let mut ultimo = inicio - Duration::from_secs(1);
    let estado = loop {
        match hijo.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) => {}
            Err(e) => return Err(format!("Esperando a curl: {e}")),
        }
        if tty && ultimo.elapsed() >= Duration::from_millis(70) {
            let actual = fs::metadata(destino).map(|m| m.len()).unwrap_or(0);
            dibujar_barra(etiqueta, actual, total.unwrap_or(0), inicio, color_activo());
            ultimo = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(45));
    };

    if tty {
        let actual = fs::metadata(destino).map(|m| m.len()).unwrap_or(0);
        dibujar_barra(
            etiqueta,
            actual,
            total.unwrap_or(actual),
            inicio,
            color_activo(),
        );
        println!();
    }

    if !estado.success() {
        let _ = fs::remove_file(destino);
        return Err(format!("No pude descargar {url} (curl {estado})"));
    }

    if !tty {
        let n = fs::metadata(destino).map(|m| m.len()).unwrap_or(0);
        println!(
            "  {} {} ({})",
            pintar(color::VERDE, "✔"),
            etiqueta,
            formatear_tamano(n)
        );
    }
    Ok(())
}

fn obtener_release(version_pedida: &str) -> Result<Release, String> {
    let pedida = version_pedida.trim();
    let beta = env_no_vacio("FORJA_CANAL")
        .map(|c| c.eq_ignore_ascii_case("beta"))
        .unwrap_or(false);

    let url = if pedida.is_empty()
        || matches!(
            pedida.to_lowercase().as_str(),
            "latest" | "ultima" | "última"
        ) {
        if beta {
            format!("https://api.github.com/repos/{REPO}/releases?per_page=10")
        } else {
            format!("https://api.github.com/repos/{REPO}/releases/latest")
        }
    } else {
        let tag = if pedida.starts_with('v') {
            pedida.to_string()
        } else {
            format!("v{pedida}")
        };
        format!("https://api.github.com/repos/{REPO}/releases/tags/{tag}")
    };

    let cuerpo = curl_bytes(&url)?;
    let json: Value = serde_json::from_slice(&cuerpo)
        .map_err(|e| format!("Respuesta inválida de GitHub: {e}"))?;

    let rel = if json.is_array() {
        json.as_array()
            .and_then(|a| a.first())
            .ok_or("El release no tiene versiones publicadas")?
    } else {
        &json
    };

    let tag = rel
        .get("tag_name")
        .and_then(Value::as_str)
        .ok_or("El release no trae tag_name")?
        .to_string();
    let version = tag.trim_start_matches('v').to_string();

    let plat = plataforma_nombre()?;
    let extension = extension_paquete();
    let sufijo = format!("-{plat}.{extension}");
    let assets = rel
        .get("assets")
        .and_then(Value::as_array)
        .ok_or("El release no trae assets")?;

    let elegido = assets
        .iter()
        .find(|a| {
            a.get("name")
                .and_then(Value::as_str)
                .map(|n| n.ends_with(&sufijo))
                .unwrap_or(false)
        })
        .ok_or_else(|| {
            format!("La versión {version} no publica el paquete para {plat} ({sufijo})")
        })?;

    let asset = Asset {
        nombre: elegido
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        url: elegido
            .get("browser_download_url")
            .and_then(Value::as_str)
            .ok_or("El asset no trae URL de descarga")?
            .to_string(),
        digest: elegido
            .get("digest")
            .and_then(Value::as_str)
            .map(|d| d.trim_start_matches("sha256:").to_string()),
        tamano: elegido.get("size").and_then(Value::as_u64),
    };

    Ok(Release {
        version,
        tag,
        asset,
    })
}

// ── Integridad, extracción y copia ────────────────────────────────────────

fn sha256_archivo(ruta: &Path) -> Result<String, String> {
    let mut archivo =
        fs::File::open(ruta).map_err(|e| format!("No pude abrir {}: {e}", ruta.display()))?;
    let mut hasher = crate::hash::Sha256::nuevo();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let leidos = archivo
            .read(&mut buffer)
            .map_err(|e| format!("Leyendo {}: {e}", ruta.display()))?;
        if leidos == 0 {
            break;
        }
        hasher.actualizar(&buffer[..leidos]);
    }
    Ok(crate::hash::hex_codificar(&hasher.finalize()))
}

fn verificar_digest(asset: &Asset, archivo: &Path, tag: &str) -> Result<(), String> {
    let mut esperado = asset.digest.clone();

    if esperado.is_none() {
        let url = format!("https://github.com/{REPO}/releases/download/{tag}/SHA256SUMS");
        if let Ok(sums) = curl_bytes(&url) {
            let texto = String::from_utf8_lossy(&sums);
            for linea in texto.lines() {
                let mut partes = linea.split_whitespace();
                if let (Some(hash), Some(nombre)) = (partes.next(), partes.next()) {
                    if nombre.trim_start_matches('*') == asset.nombre {
                        esperado = Some(hash.to_lowercase());
                        break;
                    }
                }
            }
        }
    }

    let Some(esperado) = esperado else {
        paso_aviso("El release no publica SHA-256; se omite la verificación de integridad.");
        return Ok(());
    };

    let real = sha256_archivo(archivo)?;
    if !real.eq_ignore_ascii_case(&esperado) {
        return Err(format!(
            "Checksum inválido para {}.\nesperado: {esperado}\nobtenido: {real}",
            asset.nombre
        ));
    }
    paso_correcto("Integridad verificada (SHA-256)");
    Ok(())
}

fn verificar_cosign(asset: &Asset, archivo: &Path, tag: &str) -> Result<(), String> {
    if Command::new("cosign").arg("version").output().is_err() {
        paso_informacion(
            "cosign no instalado; se omite la verificación de firma (ver SECURITY.md).",
        );
        return Ok(());
    }

    let bundle = PathBuf::from(format!("{}.bundle", archivo.display()));
    let url = format!(
        "https://github.com/{REPO}/releases/download/{tag}/{}.bundle",
        asset.nombre
    );

    if curl_a_archivo(&url, &bundle).is_err() {
        paso_aviso("El release no publica bundle de cosign; se omite la firma.");
        return Ok(());
    }

    let identidad = format!(
        "https://github.com/{REPO}/.github/workflows/(rust|cd).yml@refs/heads/(main|master)"
    );
    let estado = Command::new("cosign")
        .args([
            "verify-blob",
            "--bundle",
            &bundle.to_string_lossy(),
            "--certificate-identity-regexp",
            &identidad,
            "--certificate-oidc-issuer",
            "https://token.actions.githubusercontent.com",
        ])
        .arg(archivo)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = fs::remove_file(&bundle);

    match estado {
        Ok(s) if s.success() => {
            paso_correcto("Firma cosign verificada");
            Ok(())
        }
        _ => Err(format!("Firma cosign inválida para {}", asset.nombre)),
    }
}

fn descomprimir(archivo: &Path, directorio: &Path) -> Result<PathBuf, String> {
    fs::create_dir_all(directorio)
        .map_err(|e| format!("No pude crear {}: {e}", directorio.display()))?;
    let mut cmd = Command::new("tar");
    if cfg!(windows) {
        cmd.arg("-xf");
    } else {
        cmd.arg("-xzf");
    }
    let salida = cmd
        .arg(archivo)
        .arg("-C")
        .arg(directorio)
        .output()
        .map_err(|e| format!("No pude ejecutar tar: {e}"))?;
    if !salida.status.success() {
        return Err(format!(
            "No pude descomprimir {}: {}",
            archivo.display(),
            String::from_utf8_lossy(&salida.stderr).trim()
        ));
    }

    let forja = directorio.join(nombre_binario("forja"));
    if forja.exists() {
        return Ok(directorio.to_path_buf());
    }

    let mut subdirs = fs::read_dir(directorio)
        .map_err(|e| format!("Leyendo {}: {e}", directorio.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_dir());
    subdirs
        .next()
        .ok_or_else(|| "El paquete no tiene la estructura esperada.".to_string())
}

fn copiar_archivo(origen: &Path, destino: &Path, ejecutable: bool) -> Result<(), String> {
    if let Some(p) = destino.parent() {
        fs::create_dir_all(p).map_err(|e| format!("No pude crear {}: {e}", p.display()))?;
    }
    if destino.exists() {
        let _ = fs::remove_file(destino);
    }
    fs::copy(origen, destino).map_err(|e| {
        format!(
            "No pude copiar {} a {}: {e}",
            origen.display(),
            destino.display()
        )
    })?;
    #[cfg(unix)]
    if ejecutable {
        use std::os::unix::fs::PermissionsExt;
        let mut permisos = fs::metadata(destino)
            .map_err(|e| e.to_string())?
            .permissions();
        permisos.set_mode(0o755);
        fs::set_permissions(destino, permisos).map_err(|e| e.to_string())?;
    }
    #[cfg(not(unix))]
    let _ = ejecutable;
    Ok(())
}

fn copiar_directorio(origen: &Path, destino: &Path) -> Result<usize, String> {
    fs::create_dir_all(destino).map_err(|e| format!("No pude crear {}: {e}", destino.display()))?;
    let mut copiados = 0usize;
    let entradas =
        fs::read_dir(origen).map_err(|e| format!("Leyendo {}: {e}", origen.display()))?;
    for entrada in entradas.flatten() {
        let desde = entrada.path();
        let hacia = destino.join(entrada.file_name());
        if desde.is_dir() {
            copiados += copiar_directorio(&desde, &hacia)?;
        } else {
            copiar_archivo(&desde, &hacia, false)?;
            copiados += 1;
        }
    }
    Ok(copiados)
}

struct LimpiarDirectorio(PathBuf);
impl Drop for LimpiarDirectorio {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn directorio_temporal() -> Result<PathBuf, String> {
    let base = std::env::var_os("TMPDIR")
        .or_else(|| std::env::var_os("TEMP"))
        .or_else(|| std::env::var_os("TMP"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let directorio = base.join(format!("forja-instalador-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&directorio)
        .map_err(|e| format!("No pude crear {}: {e}", directorio.display()))?;
    Ok(directorio)
}

// ── PATH y asociación .fa ─────────────────────────────────────────────────

#[cfg(windows)]
fn agregar_a_ruta_windows(directorio: &Path) -> Result<bool, String> {
    let guion = r#"
$directorio = $env:FORJA_DIR.TrimEnd('\')
$old = [Environment]::GetEnvironmentVariable('Path', 'User')
if ($null -eq $old) { $old = '' }
$parts = @($old -split ';' | Where-Object { $_ -ne '' -and $_.TrimEnd('\') -ne $directorio })
$ya = (@($old -split ';' | ForEach-Object { $_.TrimEnd('\') }) -contains $directorio)
if (-not $ya) {
  $nuevo = (@($parts) + $directorio) -join ';'
  [Environment]::SetEnvironmentVariable('Path', $nuevo, 'User')
  Write-Output 'cambiado'
} else {
  Write-Output 'igual'
}
"#;
    let salida = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", guion])
        .env("FORJA_DIR", directorio.as_os_str())
        .output()
        .map_err(|e| format!("No pude actualizar el PATH con PowerShell: {e}"))?;
    if !salida.status.success() {
        return Err(format!(
            "PowerShell no pudo actualizar el PATH: {}",
            String::from_utf8_lossy(&salida.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&salida.stdout).contains("cambiado"))
}

#[cfg(windows)]
fn quitar_de_ruta_windows(directorio: &Path) -> Result<(), String> {
    let guion = r#"
$directorio = $env:FORJA_DIR.TrimEnd('\')
$old = [Environment]::GetEnvironmentVariable('Path', 'User')
if ($null -eq $old) { $old = '' }
$parts = @($old -split ';' | Where-Object { $_ -ne '' -and $_.TrimEnd('\') -ne $directorio })
$nuevo = $parts -join ';'
[Environment]::SetEnvironmentVariable('Path', $nuevo, 'User')
"#;
    let salida = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", guion])
        .env("FORJA_DIR", directorio.as_os_str())
        .output()
        .map_err(|e| format!("No pude actualizar el PATH con PowerShell: {e}"))?;
    if !salida.status.success() {
        return Err(format!(
            "PowerShell no pudo actualizar el PATH: {}",
            String::from_utf8_lossy(&salida.stderr).trim()
        ));
    }
    Ok(())
}

#[cfg(unix)]
fn archivos_de_perfil() -> Vec<PathBuf> {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return Vec::new();
    };
    let mut archivos = vec![home.join(".profile")];
    for rc in [".bashrc", ".zshrc"] {
        let p = home.join(rc);
        if p.exists() {
            archivos.push(p);
        }
    }
    archivos
}

#[cfg(unix)]
fn agregar_a_ruta_unix(directorio: &Path) -> Result<bool, String> {
    let directorio_txt = directorio.to_string_lossy().to_string();
    let mut cambiado = false;
    for archivo in archivos_de_perfil() {
        let contenido = fs::read_to_string(&archivo).unwrap_or_default();
        if contenido.lines().any(|l| l.contains(&directorio_txt)) {
            continue;
        }
        let mut f = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&archivo)
            .map_err(|e| format!("No pude abrir {}: {e}", archivo.display()))?;
        if !contenido.is_empty() && !contenido.ends_with('\n') {
            writeln!(f).map_err(|e| e.to_string())?;
        }
        writeln!(f, "\n# Forja (instalador)").map_err(|e| e.to_string())?;
        writeln!(f, "export PATH=\"{directorio_txt}:$PATH\"").map_err(|e| e.to_string())?;
        cambiado = true;
    }
    Ok(cambiado)
}

#[cfg(unix)]
fn quitar_de_ruta_unix(directorio: &Path) -> Result<(), String> {
    let directorio_txt = directorio.to_string_lossy().to_string();
    for archivo in archivos_de_perfil() {
        let Ok(contenido) = fs::read_to_string(&archivo) else {
            continue;
        };
        let mut nuevas = Vec::new();
        let mut saltar_siguiente = false;
        for linea in contenido.lines() {
            if saltar_siguiente {
                saltar_siguiente = false;
                if linea.contains(&directorio_txt) {
                    continue;
                }
            }
            if linea.trim() == "# Forja (instalador)" {
                saltar_siguiente = true;
                continue;
            }
            if linea.contains(&directorio_txt) && linea.trim_start().starts_with("export PATH=") {
                continue;
            }
            nuevas.push(linea);
        }
        let texto = if contenido.ends_with('\n') {
            format!("{}\n", nuevas.join("\n"))
        } else {
            nuevas.join("\n")
        };
        let _ = fs::write(&archivo, texto);
    }
    Ok(())
}

#[cfg(windows)]
fn asociar_fa(directorio: &Path) -> Result<(), String> {
    let exe = directorio.join("forja.exe");
    let exe_txt = exe.to_string_lossy();
    let icono = format!("\"{exe_txt}\",0");
    let comando = format!("\"{exe_txt}\" \"%1\"");
    let ordenes: Vec<Vec<&str>> = vec![
        vec![
            "add",
            r"HKCU\Software\Classes\.fa",
            "/ve",
            "/d",
            "ForjaSourceFile",
            "/f",
        ],
        vec![
            "add",
            r"HKCU\Software\Classes\.fa",
            "/v",
            "Content Type",
            "/d",
            "text/plain",
            "/f",
        ],
        vec![
            "add",
            r"HKCU\Software\Classes\ForjaSourceFile",
            "/ve",
            "/d",
            "Archivo de codigo fuente Forja",
            "/f",
        ],
        vec![
            "add",
            r"HKCU\Software\Classes\ForjaSourceFile\DefaultIcon",
            "/ve",
            "/d",
            icono.as_str(),
            "/f",
        ],
        vec![
            "add",
            r"HKCU\Software\Classes\ForjaSourceFile\shell\open\command",
            "/ve",
            "/d",
            comando.as_str(),
            "/f",
        ],
    ];
    for args in ordenes {
        let salida = Command::new("reg")
            .args(&args)
            .output()
            .map_err(|e| e.to_string())?;
        if !salida.status.success() {
            return Err(format!(
                "reg falló: {}",
                String::from_utf8_lossy(&salida.stderr).trim()
            ));
        }
    }
    Ok(())
}

#[cfg(windows)]
fn quitar_asociacion_fa() {
    for clave in [
        r"HKCU\Software\Classes\.fa",
        r"HKCU\Software\Classes\ForjaSourceFile",
    ] {
        let _ = Command::new("reg")
            .args(["delete", clave, "/f"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

// ── Instalación ───────────────────────────────────────────────────────────

pub fn instalar(opciones: &Opciones) -> Result<String, String> {
    let release = obtener_release(&opciones.version)?;
    instalar_con_release(&release, opciones)
}

fn instalar_con_release(release: &Release, opciones: &Opciones) -> Result<String, String> {
    let plat = plataforma_nombre()?;
    paso_informacion(&format!(
        "Forja {} · {} · {}",
        release.version, plat, release.asset.nombre
    ));

    let temporal = directorio_temporal()?;
    let _limpiar = LimpiarDirectorio(temporal.clone());

    let archivo = temporal.join(&release.asset.nombre);
    descargar_con_progreso(
        &release.asset.url,
        &archivo,
        &release.asset.nombre,
        release.asset.tamano,
    )?;
    verificar_digest(&release.asset, &archivo, &release.tag)?;
    verificar_cosign(&release.asset, &archivo, &release.tag)?;

    let extraido = temporal.join("extraido");
    let raiz = descomprimir(&archivo, &extraido)?;
    paso_correcto("Paquete descomprimido");

    fs::create_dir_all(&opciones.directorio)
        .map_err(|e| format!("No pude crear {}: {e}", opciones.directorio.display()))?;

    let seleccionados = binarios_seleccionados(&opciones.features);
    let mut instalados = 0usize;
    for bin in BINARIOS {
        let nombre = nombre_binario(bin);
        let origen = raiz.join(&nombre);
        let destino = opciones.directorio.join(&nombre);
        if seleccionados.contains(&bin) {
            if origen.exists() {
                copiar_archivo(&origen, &destino, true)?;
                instalados += 1;
            } else if bin == "forja" {
                return Err("El paquete no trae el binario forja.".to_string());
            } else {
                paso_aviso(&format!("El paquete no trae {nombre}; se omite."));
            }
        } else if destino.exists() {
            let _ = fs::remove_file(&destino);
        }
    }

    // Núcleo: biblioteca estándar y documentación.
    let std_origen = raiz.join("stdlib");
    if std_origen.is_dir() {
        let std_destino = opciones.directorio.join("stdlib");
        let _ = fs::remove_dir_all(&std_destino);
        instalados += copiar_directorio(&std_origen, &std_destino)?;
    }

    for doc in DOCS {
        let origen = raiz.join(doc);
        if origen.exists() {
            copiar_archivo(&origen, &opciones.directorio.join(doc), false)?;
            instalados += 1;
        }
    }

    let quiere_ejemplos = opciones.features.iter().any(|f| f == "Ejemplos");
    let ejemplos_origen = raiz.join("ejemplos");
    let ejemplos_destino = opciones.directorio.join("ejemplos");
    if quiere_ejemplos && ejemplos_origen.is_dir() {
        let _ = fs::remove_dir_all(&ejemplos_destino);
        instalados += copiar_directorio(&ejemplos_origen, &ejemplos_destino)?;
    } else if !quiere_ejemplos && ejemplos_destino.exists() {
        let _ = fs::remove_dir_all(&ejemplos_destino);
    }

    paso_correcto(&format!(
        "{instalados} archivo(s) copiados a {}",
        opciones.directorio.display()
    ));

    // Enlaces en ~/.local/bin (Unix) o PATH directo (Windows).
    #[cfg(unix)]
    {
        if let Some(directorio_bin) = &opciones.directorio_bin {
            fs::create_dir_all(directorio_bin)
                .map_err(|e| format!("No pude crear {}: {e}", directorio_bin.display()))?;
            for bin in BINARIOS {
                let enlace = directorio_bin.join(bin);
                let objetivo = opciones.directorio.join(bin);
                if seleccionados.contains(&bin) && objetivo.exists() {
                    if fs::symlink_metadata(&enlace).is_ok() {
                        let _ = fs::remove_file(&enlace);
                    }
                    std::os::unix::fs::symlink(&objetivo, &enlace)
                        .map_err(|e| format!("No pude crear enlace {}: {e}", enlace.display()))?;
                } else if let Ok(actual) = fs::read_link(&enlace) {
                    if actual == objetivo {
                        let _ = fs::remove_file(&enlace);
                    }
                }
            }
            paso_correcto(&format!("Enlaces creados en {}", directorio_bin.display()));
        }
    }

    let mut ruta_cambiada = false;
    if opciones.agregar_a_ruta {
        #[cfg(windows)]
        {
            ruta_cambiada = agregar_a_ruta_windows(&opciones.directorio)?;
            if !ruta_cambiada {
                paso_informacion("La carpeta ya estaba en el PATH del usuario.");
            } else {
                paso_correcto("Carpeta agregada al PATH del usuario");
            }
        }
        #[cfg(unix)]
        {
            let directorio_de_ruta = opciones
                .directorio_bin
                .clone()
                .unwrap_or_else(|| opciones.directorio.clone());
            ruta_cambiada = agregar_a_ruta_unix(&directorio_de_ruta)?;
            if ruta_cambiada {
                paso_correcto(&format!(
                    "{} agregado al PATH",
                    directorio_de_ruta.display()
                ));
            } else {
                paso_informacion("El PATH ya estaba configurado.");
            }
        }
    }

    if opciones.asociar_fa {
        #[cfg(windows)]
        match asociar_fa(&opciones.directorio) {
            Ok(()) => paso_correcto("Archivos .fa asociados con Forja"),
            Err(e) => paso_aviso(&format!("No se pudo asociar .fa: {e}")),
        }
        #[cfg(unix)]
        let _ = &opciones.asociar_fa;
    }

    let manifiesto = crate::actualizar::Manifiesto {
        version: release.version.clone(),
        ruta: opciones.directorio.to_string_lossy().to_string(),
        features: opciones.features.clone(),
    };
    crate::actualizar::guardar_manifiesto(&manifiesto);
    paso_correcto("Instalación registrada");

    if ruta_cambiada {
        println!(
            "  {} Abrí una terminal nueva para que tome el PATH (o reiniciá la consola).",
            pintar(color::AMARILLO, "!")
        );
    }

    Ok(release.version.clone())
}

// ── Desinstalación ────────────────────────────────────────────────────────

fn quitar_archivo(ruta: &Path, fallos: &mut Vec<String>) {
    if ruta.exists() {
        if let Err(e) = fs::remove_file(ruta) {
            fallos.push(format!("{}: {e}", ruta.display()));
        }
    }
}

fn quitar_directorio(ruta: &Path, fallos: &mut Vec<String>) {
    if ruta.exists() {
        if let Err(e) = fs::remove_dir_all(ruta) {
            fallos.push(format!("{}: {e}", ruta.display()));
        }
    }
}

pub fn desinstalar() -> i32 {
    match desinstalar_interno() {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("\n  {} {}", pintar(color::ROJO, "✖"), e);
            1
        }
    }
}

fn desinstalar_interno() -> Result<(), String> {
    let manifiesto = crate::actualizar::leer_manifiesto()
        .ok_or("No encontré una instalación de Forja registrada (falta install.json).")?;

    let directorio = PathBuf::from(&manifiesto.ruta);
    let interactivo = io::stdin().is_terminal()
        && io::stdout().is_terminal()
        && !env_booleano("FORJA_NO_INTERACTIVO").unwrap_or(false);

    if interactivo {
        println!(
            "  {} v{} en {}",
            pintar(color::NEGRITA, "Forja"),
            manifiesto.version,
            directorio.display()
        );
        if !confirmar("¿Desinstalar Forja y sus componentes?", false) {
            println!("  Desinstalación cancelada.");
            return Ok(());
        }
    }

    let mut fallos = Vec::new();
    let seleccionados = binarios_seleccionados(&manifiesto.features);

    for bin in BINARIOS {
        let nombre = nombre_binario(bin);
        if seleccionados.contains(&bin) || bin == "forja" {
            quitar_archivo(&directorio.join(&nombre), &mut fallos);
        }
    }
    for doc in DOCS {
        quitar_archivo(&directorio.join(doc), &mut fallos);
    }
    quitar_directorio(&directorio.join("stdlib"), &mut fallos);
    if manifiesto.features.iter().any(|f| f == "Ejemplos") {
        quitar_directorio(&directorio.join("ejemplos"), &mut fallos);
    }

    #[cfg(unix)]
    {
        if let Some(directorio_bin) = env_no_vacio("FORJA_BIN_DIR")
            .map(PathBuf::from)
            .or_else(directorio_bin_por_defecto)
        {
            for bin in BINARIOS {
                let enlace = directorio_bin.join(bin);
                if let Ok(actual) = fs::read_link(&enlace) {
                    if actual.starts_with(&directorio) {
                        let _ = fs::remove_file(&enlace);
                    }
                }
            }
            quitar_de_ruta_unix(&directorio_bin)?;
        }
    }

    #[cfg(windows)]
    {
        let _ = quitar_de_ruta_windows(&directorio);
        if !env_booleano("FORJA_SIN_ASOCIAR").unwrap_or(false) {
            quitar_asociacion_fa();
        }
    }

    let _ = fs::remove_dir(&directorio);

    // Estado de la instalación (sin borrar una carpeta portable que puede
    // contener archivos del usuario).
    if let Some(directorio_datos) = crate::actualizar::directorio_datos() {
        let manifiesto_ruta = directorio_datos.join("install.json");
        quitar_archivo(&manifiesto_ruta, &mut fallos);
        if directorio_datos != directorio && !crate::actualizar::modo_portable() {
            quitar_directorio(&directorio_datos, &mut fallos);
        }
    }

    if !fallos.is_empty() {
        return Err(format!(
            "No se pudieron borrar algunos archivos:\n  {}",
            fallos.join("\n  ")
        ));
    }

    println!(
        "  {} Forja se desinstaló de {}",
        pintar(color::VERDE, "✔"),
        directorio.display()
    );
    Ok(())
}

// ── Entrada CLI ───────────────────────────────────────────────────────────

pub fn ejecutar_cli() -> i32 {
    match ejecutar_cli_interno() {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("\n  {} {}", pintar(color::ROJO, "✖"), e);
            1
        }
    }
}

fn ejecutar_cli_interno() -> Result<(), String> {
    let interactivo = io::stdin().is_terminal()
        && io::stdout().is_terminal()
        && !env_booleano("FORJA_NO_INTERACTIVO").unwrap_or(false);

    println!();
    println!(
        "  {} {}",
        pintar(color::NEGRITA, "🔥 Forja"),
        pintar(color::GRIS, "· instalador nativo")
    );

    let version_pedida = env_no_vacio("FORJA_VERSION").unwrap_or_else(|| "latest".to_string());
    let release = obtener_release(&version_pedida)?;
    let plat = plataforma_nombre()?;
    println!(
        "  {} Forja {} para {}",
        pintar(color::CYAN, "›"),
        pintar(color::NEGRITA, &release.version),
        plat
    );

    let manifiesto = crate::actualizar::leer_manifiesto();
    let mut directorio = env_no_vacio("FORJA_INSTALAR_DIR")
        .or_else(|| env_no_vacio("FORJA_PREFIX"))
        .map(|d| expandir_usuario(&d))
        .or_else(|| manifiesto.as_ref().map(|m| PathBuf::from(&m.ruta)))
        .unwrap_or_else(directorio_por_defecto);
    let mut features = manifiesto
        .as_ref()
        .map(|m| m.features.clone())
        .unwrap_or_else(componentes_todos);
    if let Some(comp) = env_no_vacio("FORJA_COMPONENTES") {
        features = parsear_componentes(&comp);
    }
    let directorio_bin = env_no_vacio("FORJA_BIN_DIR")
        .map(PathBuf::from)
        .or_else(directorio_bin_por_defecto);
    let mut agregar_a_ruta = !env_booleano("FORJA_SIN_PATH").unwrap_or(false);
    let mut asociar_fa = if cfg!(windows) {
        !env_booleano("FORJA_SIN_ASOCIAR").unwrap_or(false)
    } else {
        false
    };

    if interactivo {
        println!();
        let directorio_txt = pregunta("Carpeta de instalación", &directorio.to_string_lossy());
        directorio = expandir_usuario(&directorio_txt);

        println!("  Componentes:");
        println!(
            "    {} Core       — forja + biblioteca estándar",
            pintar(color::VERDE, "●")
        );
        println!("    {} LSP        — forja-lsp", pintar(color::VERDE, "●"));
        println!("    {} Depurador  — forja-dap", pintar(color::VERDE, "●"));
        println!(
            "    {} Runtime    — forja-rt + forja-rt-gui",
            pintar(color::VERDE, "●")
        );
        println!("    {} Ejemplos", pintar(color::VERDE, "●"));
        let defecto_comp = texto_componentes(&features);
        let entrada = pregunta(
            "Componentes (todo, o lista: core,lsp,dap,rt,ejemplos)",
            &defecto_comp,
        );
        features = parsear_componentes(&entrada);

        if cfg!(windows) {
            agregar_a_ruta = confirmar("¿Agregar Forja al PATH del usuario?", agregar_a_ruta);
            asociar_fa = confirmar("¿Asociar archivos .fa con Forja?", asociar_fa);
        } else {
            let destino = directorio_bin
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| directorio.display().to_string());
            agregar_a_ruta = confirmar(&format!("¿Agregar {destino} al PATH?"), agregar_a_ruta);
        }

        println!();
        println!(
            "  {} {:>10}: {}",
            pintar(color::GRIS, "Versión"),
            "",
            release.version
        );
        println!(
            "  {} {:>10}: {}",
            pintar(color::GRIS, "Carpeta"),
            "",
            directorio.display()
        );
        println!(
            "  {} {:>10}: {}",
            pintar(color::GRIS, "Componentes"),
            "",
            features.join(", ")
        );
        if !confirmar("¿Instalar Forja ahora?", true) {
            println!("  Instalación cancelada.");
            return Ok(());
        }
        println!();
    } else {
        paso_informacion(&format!(
            "Instalando Forja {} en {} ({})",
            release.version,
            directorio.display(),
            features.join(", ")
        ));
    }

    let opciones = Opciones {
        version: version_pedida,
        directorio: directorio.clone(),
        directorio_bin,
        features,
        agregar_a_ruta,
        asociar_fa,
    };
    let version = instalar_con_release(&release, &opciones)?;

    println!();
    println!(
        "  {} {} v{version} en {}",
        pintar(color::VERDE, "🎉"),
        pintar(color::NEGRITA, "Forja instalado:"),
        directorio.display()
    );
    println!(
        "  {} Probá: {}",
        pintar(color::GRIS, "→"),
        pintar(color::CYAN, "forja ayuda")
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn componentes_a_binarios() {
        let core = vec!["Core".to_string()];
        assert_eq!(binarios_seleccionados(&core), vec!["forja"]);
        let todo = parsear_componentes("todo");
        assert_eq!(
            binarios_seleccionados(&todo),
            vec![
                "forja",
                "forja-lsp",
                "forja-dap",
                "forja-rt",
                "forja-rt-gui"
            ]
        );
        let lsp = parsear_componentes("lsp");
        assert_eq!(binarios_seleccionados(&lsp), vec!["forja", "forja-lsp"]);
    }

    #[test]
    fn componentes_texto_y_parseo() {
        assert_eq!(texto_componentes(&componentes_todos()), "todo");
        assert_eq!(
            parsear_componentes("lsp,dap"),
            vec!["Core", "LanguageServer", "Debugger"]
        );
        assert_eq!(parsear_componentes(""), componentes_todos());
    }

    #[test]
    fn tamano_legible() {
        assert_eq!(formatear_tamano(512), "512 B");
        assert_eq!(formatear_tamano(2048), "2.0 KB");
        assert_eq!(formatear_tamano(5 * 1024 * 1024), "5.0 MB");
    }
}
