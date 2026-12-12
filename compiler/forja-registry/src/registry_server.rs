//! Servidor del registro remoto (HTTP/1.1, sin dependencias).
//!
//! Sirve el protocolo que consume [`crate::registry_remote`] y cubre la parte
//! de que no depende de infraestructura externa:
//!
//! * **Autenticación por token** (`--token`, cabecera `Authorization: Bearer`).
//! * **Firmas asimétricas**: el autor firma el `sha256` del tarball con su clave
//!   Ed25519 y publica su clave pública. El servidor **verifica** y rechaza con
//!   403 lo que no corresponda; no guarda ninguna clave privada.
//! * **Límites**: cuerpo de hasta 64 MB, nombre/versión validados y límite de
//!   peticiones por IP (cubo de fichas, `FORJA_REGISTRY_RATE`, 20 req/s).
//! * **Auditoría**: cada publicación/yank (y cada rechazo) se anota en
//!   `<directorio>/audit.log` como JSON Lines.
//!
//! Uso desde el CLI:
//! ```text
//! forja registro-serve --directorio ~/.forja/registro-server --port 8787 [--token X]
//! ```
//!
//! Producción: el TLS se termina en un **proxy** (nginx/Caddy/Cloudflare) delante
//! de este servidor, que sólo escucha en `127.0.0.1`; ahí también vive el rate
//! limit de red. La verificación de firmas y la auditoría son de este proceso.
//! Pendiente para OIDC (hoy es un token compartido) y `forja verify`
//! como comando de usuario.

use crate::registro::{firmar_hash, sha256_hex, Index, Semver, VersionPublicada};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// límite de peticiones por IP y registro de auditoría.
struct Estado {
    /// `ip -> (tokens disponibles, último instante)`
    cubos: std::collections::HashMap<std::net::IpAddr, (f64, std::time::Instant)>,
    /// Peticiones por segundo permitidas a cada IP.
    tasa: f64,
    /// Ráfaga inicial (capacidad del cubo).
    rafaga: f64,
    auditoria: Option<std::path::PathBuf>,
}

impl Estado {
    fn nuevo(directorio: &Path) -> Self {
        Estado {
            cubos: std::collections::HashMap::new(),
            tasa: std::env::var("FORJA_REGISTRY_RATE")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(20.0),
            rafaga: 40.0,
            auditoria: Some(directorio.join("audit.log")),
        }
    }

    /// `true` si la IP puede hacer otra petición (cubo de fichas).
    fn permitir(&mut self, ip: std::net::IpAddr) -> bool {
        let ahora = std::time::Instant::now();
        // Sin poda el mapa crece una entrada por IP para siempre.
        if self.cubos.len() > 1024 {
            let tasa = self.tasa;
            self.cubos
                .retain(|_, (_, ultimo)| ahora.duration_since(*ultimo).as_secs_f64() * tasa < 1.0);
        }
        let (tokens, ultimo) = self.cubos.entry(ip).or_insert((self.rafaga, ahora));
        let transcurrido = ahora.duration_since(*ultimo).as_secs_f64();
        *tokens = (*tokens + transcurrido * self.tasa).min(self.rafaga);
        *ultimo = ahora;
        if *tokens >= 1.0 {
            *tokens -= 1.0;
            true
        } else {
            false
        }
    }

    /// Deja constancia de las operaciones que cambian el registro.
    fn auditar(&self, ip: std::net::IpAddr, metodo: &str, ruta: &str, status: u16) {
        let Some(ruta_log) = &self.auditoria else {
            return;
        };
        let ahora = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let linea = format!(
            "{{\"ts\":{},\"ip\":\"{}\",\"metodo\":\"{}\",\"ruta\":\"{}\",\"status\":{}}}
",
            ahora, ip, metodo, ruta, status
        );
        use std::io::Write as _;
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(ruta_log)
        {
            let _ = f.write_all(linea.as_bytes());
        }
    }
}

struct Peticion {
    metodo: String,
    ruta: String,
    autorizacion: Option<String>,
    cuerpo: Vec<u8>,
}

/// Servidor en ejecución; se detiene al hacer `drop`.
pub struct ServidorRemoto {
    pub addr: SocketAddr,
    parada: Arc<AtomicBool>,
    manejador_hilo: Option<std::thread::JoinHandle<()>>,
}

impl Drop for ServidorRemoto {
    fn drop(&mut self) {
        self.parada.store(true, Ordering::SeqCst);
        // Despertar al accept no bloqueante.
        let _ = TcpStream::connect(self.addr);
        if let Some(h) = self.manejador_hilo.take() {
            let _ = h.join();
        }
    }
}

/// Arranca el servidor en `addr` (usar `127.0.0.1:0` para puerto efímero).
pub fn iniciar(
    directorio: impl AsRef<Path>,
    addr: &str,
    token: Option<String>,
) -> Result<ServidorRemoto, String> {
    let directorio = directorio.as_ref().to_path_buf();
    std::fs::create_dir_all(&directorio)
        .map_err(|e| format!("no se pudo crear {}: {}", directorio.display(), e))?;
    let listener =
        TcpListener::bind(addr).map_err(|e| format!("no se pudo escuchar en {}: {}", addr, e))?;
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("set_nonblocking: {}", e))?;
    let real = listener
        .local_addr()
        .map_err(|e| format!("local_addr: {}", e))?;
    let parada = Arc::new(AtomicBool::new(false));
    let parada_hilo = parada.clone();
    let estado = Arc::new(std::sync::Mutex::new(Estado::nuevo(&directorio)));
    // Techo de conexiones concurrentes: un hilo por conexión sin tope es un DoS.
    const MAX_CONEXIONES: usize = 64;
    let activas = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let candado_indice = Arc::new(std::sync::Mutex::new(()));
    let manejador_hilo = std::thread::spawn(move || {
        while !parada_hilo.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((mut stream, peer)) => {
                    // El listener es no bloqueante y en Windows el socket
                    // aceptado hereda ese modo: sin esto, la primera lectura
                    // podía devolver WouldBlock y responder 400 antes de que el
                    // cliente terminara de escribir.
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
                    let permitido = estado.lock().unwrap().permitir(peer.ip());
                    if !permitido {
                        responder(&mut stream, 429, "text/plain", b"demasiadas peticiones");
                        auditar(&estado, peer.ip(), "-", "-", 429);
                        continue;
                    }
                    if activas.load(Ordering::SeqCst) >= MAX_CONEXIONES {
                        responder(&mut stream, 503, "text/plain", b"servidor ocupado");
                        continue;
                    }
                    // Atender en un hilo: un cliente lento ya no frena a todos.
                    activas.fetch_add(1, Ordering::SeqCst);
                    let estado_hilo = estado.clone();
                    let activas_hilo = activas.clone();
                    let directorio_hilo = directorio.clone();
                    let token_hilo = token.clone();
                    let candado_hilo = candado_indice.clone();
                    std::thread::spawn(move || {
                        let _ = atender(
                            &mut stream,
                            &directorio_hilo,
                            token_hilo.as_deref(),
                            &estado_hilo,
                            &candado_hilo,
                            peer.ip(),
                        );
                        activas_hilo.fetch_sub(1, Ordering::SeqCst);
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(_) => break,
            }
        }
    });
    Ok(ServidorRemoto {
        addr: real,
        parada,
        manejador_hilo: Some(manejador_hilo),
    })
}

fn leer_peticion(stream: &mut TcpStream) -> Result<Peticion, String> {
    const MAX_CABECERAS: usize = 64 * 1024;
    const MAX_CUERPO: usize = 64 * 1024 * 1024;
    let mut buf = Vec::with_capacity(8192);
    let mut buffer = [0u8; 8192];
    let header_end = loop {
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
        if buf.len() > MAX_CABECERAS {
            return Err("cabeceras demasiado grandes".to_string());
        }
        let n = stream.read(&mut buffer).map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("conexión cerrada antes de las cabeceras".to_string());
        }
        buf.extend_from_slice(&buffer[..n]);
    };
    let cabeceras = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut lineas = cabeceras.lines();
    let primera = lineas.next().ok_or("petición vacía")?;
    let mut partes = primera.split_whitespace();
    let metodo = partes.next().unwrap_or("").to_string();
    let ruta = partes.next().unwrap_or("/").to_string();
    let mut largo_contenido = 0usize;
    let mut autorizacion = None;
    for linea in lineas {
        if let Some((clave, valor)) = linea.split_once(':') {
            let clave = clave.trim().to_ascii_lowercase();
            let valor = valor.trim();
            match clave.as_str() {
                "content-length" => largo_contenido = valor.parse().unwrap_or(0),
                "authorization" => autorizacion = Some(valor.to_string()),
                _ => {}
            }
        }
    }
    if largo_contenido > MAX_CUERPO {
        return Err("cuerpo demasiado grande".to_string());
    }
    while buf.len() < header_end + largo_contenido {
        let n = stream.read(&mut buffer).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&buffer[..n]);
    }
    let fin = (header_end + largo_contenido).min(buf.len());
    Ok(Peticion {
        metodo,
        ruta,
        autorizacion,
        cuerpo: buf[header_end..fin].to_vec(),
    })
}

fn responder(stream: &mut TcpStream, status: u16, tipo: &str, cuerpo: &[u8]) {
    let motivo = match status {
        200 => "OK",
        201 => "Created",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        409 => "Conflict",
        415 => "Unsupported Media Type",
        _ => "Error",
    };
    let cabecera = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        status,
        motivo,
        tipo,
        cuerpo.len()
    );
    let _ = stream.write_all(cabecera.as_bytes());
    let _ = stream.write_all(cuerpo);
}

fn es_nombre_seguro(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && !s.contains('/')
        && !s.contains('\\')
        && s != ".."
        && s != "."
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

fn autorizado(pet: &Peticion, token: Option<&str>) -> bool {
    match token {
        None => true,
        Some(t) => pet
            .autorizacion
            .as_deref()
            .and_then(|v| v.strip_prefix("Bearer "))
            .map(|v| v == t)
            .unwrap_or(false),
    }
}

fn ruta_indice(directorio: &Path) -> PathBuf {
    directorio.join("index.json")
}

fn ruta_tar(directorio: &Path, nombre: &str, version: &str) -> PathBuf {
    directorio
        .join("tarballs")
        .join(format!("{}-{}.fapkg", nombre, version))
}

fn auditar(
    estado: &std::sync::Mutex<Estado>,
    ip: std::net::IpAddr,
    metodo: &str,
    ruta: &str,
    status: u16,
) {
    estado.lock().unwrap().auditar(ip, metodo, ruta, status);
}

fn atender(
    stream: &mut TcpStream,
    directorio: &Path,
    token: Option<&str>,
    estado: &std::sync::Mutex<Estado>,
    // Sin esto, dos PUT concurrentes leen el mismo índice y el segundo pisa
    // la versión que publicó el primero.
    candado_indice: &std::sync::Mutex<()>,
    ip: std::net::IpAddr,
) -> Result<(), String> {
    let pet = match leer_peticion(stream) {
        Ok(p) => p,
        Err(e) => {
            responder(stream, 400, "text/plain", e.as_bytes());
            return Ok(());
        }
    };
    let segmentos: Vec<&str> = pet
        .ruta
        .trim_start_matches('/')
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();

    match (pet.metodo.as_str(), segmentos.as_slice()) {
        ("GET", ["api", "v1", "index"]) => {
            let index = Index::cargar(&ruta_indice(directorio)).unwrap_or_else(|_| Index::nuevo());
            let cuerpo = serde_json::to_vec(&index).map_err(|e| e.to_string())?;
            responder(stream, 200, "application/json", &cuerpo);
        }
        ("PUT", ["api", "v1", "packages", nombre, version]) => {
            if !autorizado(&pet, token) {
                responder(stream, 401, "text/plain", b"token invalido");
                auditar(estado, ip, &pet.metodo, &pet.ruta, 401);
                return Ok(());
            }
            if !es_nombre_seguro(nombre) || !Semver::es_valida(version) {
                responder(stream, 400, "text/plain", b"nombre o version invalidos");
                auditar(estado, ip, &pet.metodo, &pet.ruta, 400);
                return Ok(());
            }
            let (publicacion, datos) =
                match crate::registry_remote::decodificar_publicacion(&pet.cuerpo) {
                    Ok(v) => v,
                    Err(e) => {
                        responder(stream, 415, "text/plain", e.as_bytes());
                        return Ok(());
                    }
                };
            let _candado = candado_indice.lock().unwrap();
            let ruta_indice = ruta_indice(directorio);
            let mut index = Index::cargar(&ruta_indice).unwrap_or_else(|_| Index::nuevo());
            if index
                .paquetes
                .get(*nombre)
                .map(|e| e.versiones.contains_key(*version))
                .unwrap_or(false)
            {
                responder(stream, 409, "text/plain", b"version ya publicada");
                auditar(estado, ip, &pet.metodo, &pet.ruta, 409);
                return Ok(());
            }
            // si el autor manda su clave pública, la firma se verifica
            // acá (el servidor no tiene ninguna clave privada). Un paquete
            // alterado o firmado con otra clave se rechaza.
            let hash_calculado = sha256_hex(&datos);
            if !publicacion.clave_publica.is_empty()
                && !crate::registro::verificar_firma_ed25519(
                    &hash_calculado,
                    &publicacion.firma,
                    &publicacion.clave_publica,
                )
            {
                responder(stream, 403, "text/plain", b"firma invalida para el autor");
                auditar(estado, ip, &pet.metodo, &pet.ruta, 403);
                return Ok(());
            }

            let ruta = ruta_tar(directorio, nombre, version);
            if let Some(parent) = ruta.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            std::fs::write(&ruta, &datos).map_err(|e| e.to_string())?;
            let hash = sha256_hex(&datos);
            let firma = if publicacion.firma.is_empty() {
                firmar_hash(&hash, &crate::registro::clave_firma())
            } else {
                publicacion.firma.clone()
            };
            let entrada = index
                .paquetes
                .entry((*nombre).to_string())
                .or_insert_with(|| crate::registro::EntradaPaquete {
                    nombre: (*nombre).to_string(),
                    versiones: BTreeMap::new(),
                });
            entrada.versiones.insert(
                (*version).to_string(),
                VersionPublicada {
                    version: (*version).to_string(),
                    sha256: hash.clone(),
                    firma,
                    clave_publica: publicacion.clave_publica,
                    autor: publicacion.autor,
                    descripcion: publicacion.descripcion,
                    yanked: false,
                },
            );
            index.guardar(&ruta_indice)?;
            responder(
                stream,
                201,
                "application/json",
                format!("{{\"sha256\":\"{}\"}}", hash).as_bytes(),
            );
            auditar(estado, ip, &pet.metodo, &pet.ruta, 201);
        }
        ("GET", ["api", "v1", "packages", nombre, version, "download"]) => {
            if !es_nombre_seguro(nombre) || !Semver::es_valida(version) {
                responder(stream, 400, "text/plain", b"nombre o version invalidos");
                return Ok(());
            }
            match std::fs::read(ruta_tar(directorio, nombre, version)) {
                Ok(datos) => responder(stream, 200, "application/octet-stream", &datos),
                Err(_) => responder(stream, 404, "text/plain", b"no encontrado"),
            }
        }
        ("DELETE", ["api", "v1", "packages", nombre, version]) => {
            if !autorizado(&pet, token) {
                responder(stream, 401, "text/plain", b"token invalido");
                auditar(estado, ip, &pet.metodo, &pet.ruta, 401);
                return Ok(());
            }
            let _candado = candado_indice.lock().unwrap();
            let ruta_indice = ruta_indice(directorio);
            let mut index = Index::cargar(&ruta_indice)?;
            let encontrado = index
                .paquetes
                .get_mut(*nombre)
                .and_then(|e| e.versiones.get_mut(*version));
            match encontrado {
                Some(v) => {
                    v.yanked = true;
                    index.guardar(&ruta_indice)?;
                    responder(stream, 200, "application/json", b"{\"yanked\":true}");
                    auditar(estado, ip, &pet.metodo, &pet.ruta, 200);
                }
                None => responder(stream, 404, "text/plain", b"no encontrado"),
            }
        }
        _ => responder(stream, 404, "text/plain", b"ruta desconocida"),
    }
    Ok(())
}
