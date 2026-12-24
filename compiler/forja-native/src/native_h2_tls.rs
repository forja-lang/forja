// native_h2_tls.rs — Wrapper TLS para HTTP/2 (feature flag "h2-tls")
// Usa rustls para conexiones TLS 1.2/1.3 sobre TCP.
// Almacena conexiones en un monticulo global con bloqueo Mutex.
// La VM Forja es single-threaded para ejecución de scripts,
// por lo que el Mutex nunca tiene contención real.

use crate::native_registry::{
    crear_valor_socket, extraer_indice_socket, obtener_entero, obtener_texto, resolver_direccion,
    NativoRegistro, SocketState,
};
use forja_runtime::{Anfitrion, ErrFast, ValorFast};
use rustls::pki_types::ServerName;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex};

type ServidorTls = Arc<Mutex<rustls::StreamOwned<rustls::ServerConnection, TcpStream>>>;
type ClienteTls = Arc<Mutex<rustls::StreamOwned<rustls::ClientConnection, TcpStream>>>;

/// Conexiones TLS de servidor, indexadas por el socket TCP ya aceptado.
static SOCKET_TLS: Mutex<Option<HashMap<u32, ServidorTls>>> = Mutex::new(None);
/// Conexiones TLS de cliente, indexadas por el socket TCP conectado.
static SOCKET_TLS_CLIENTE: Mutex<Option<HashMap<u32, ClienteTls>>> = Mutex::new(None);

fn servidor_de_socket(idx: u32) -> Option<ServidorTls> {
    let g = SOCKET_TLS.lock().ok()?;
    g.as_ref().and_then(|m| m.get(&idx).cloned())
}

fn cliente_de_socket(idx: u32) -> Option<ClienteTls> {
    let g = SOCKET_TLS_CLIENTE.lock().ok()?;
    g.as_ref().and_then(|m| m.get(&idx).cloned())
}

/// Normaliza un pin SHA-256 (`AA:BB:...`, con guiones o hex plano) a hex minúscula.
fn normalizar_pin(pin: &str) -> Option<String> {
    let limpio: String = pin
        .chars()
        .filter(|c| !matches!(c, ':' | '-' | ' '))
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if limpio.len() == 64 && limpio.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(limpio)
    } else {
        None
    }
}

// ═══════════════════════════════════════════════════════════════════════
// API interna (usada desde native_registry para registrar)
// ═══════════════════════════════════════════════════════════════════════

pub fn registrar_tls(reg: &mut NativoRegistro) {
    reg.registrar("_tls_aceptar", nativo_tls_aceptar);
    reg.registrar("_tls_cliente_conectar", nativo_tls_cliente_conectar);
    reg.registrar("_tls_enviar", nativo_tls_enviar);
    reg.registrar("_tls_recibir", nativo_tls_recibir);
    reg.registrar("_tls_cerrar", nativo_tls_cerrar);
    reg.registrar("_tls_activo", nativo_tls_activo);
}

// ═══════════════════════════════════════════════════════════════════════
// Funciones nativas
// ═══════════════════════════════════════════════════════════════════════

/// `_tls_cliente_conectar(host, puerto, hostname, pin?, alpn?)`
/// Abre TCP + TLS cliente con validación de certificado (webpki roots). El pin
/// SHA-256 es opcional; `alpn` (p. ej. `"h2"`) es opcional. Devuelve el socket
/// TLS (objeto Socket en la VM), o `nulo` si no pudo conectar/validar.
fn nativo_tls_cliente_conectar(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.len() < 3 {
        return Err(ErrFast::TipoInv(
            "_tls_cliente_conectar requiere al menos 3 args: host, puerto, hostname".into(),
        ));
    }
    let anfitrion = obtener_texto(vm, args[0])?;
    let puerto = obtener_entero(args[1])?;
    let hostname = obtener_texto(vm, args[2])?;
    let pin = if args.len() > 3 {
        obtener_texto(vm, args[3])?
    } else {
        String::new()
    };
    let alpn = if args.len() > 4 {
        obtener_texto(vm, args[4])?
    } else {
        String::new()
    };
    if !(1..=65535).contains(&puerto) {
        return Ok(ValorFast::nulo());
    }
    let puerto_u16 = puerto as u16;
    if vm
        .sandbox()
        .verificar_conexion(&anfitrion, puerto_u16)
        .is_err()
    {
        return Ok(ValorFast::nulo());
    }
    let addr = match resolver_direccion(&anfitrion, puerto_u16) {
        Ok(a) => a,
        Err(_) => return Ok(ValorFast::nulo()),
    };
    if vm
        .sandbox()
        .verificar_conexion(&addr.ip().to_string(), puerto_u16)
        .is_err()
    {
        return Ok(ValorFast::nulo());
    }
    let pin_norm = if pin.trim().is_empty() {
        None
    } else {
        match normalizar_pin(&pin) {
            Some(p) => Some(p),
            None => return Ok(ValorFast::nulo()),
        }
    };

    let tcp = match TcpStream::connect_timeout(&addr, std::time::Duration::from_secs(3)) {
        Ok(s) => s,
        Err(_) => return Ok(ValorFast::nulo()),
    };
    let _ = tcp.set_read_timeout(Some(std::time::Duration::from_secs(3)));
    let _ = tcp.set_write_timeout(Some(std::time::Duration::from_secs(3)));

    let mut raiz_almacen = rustls::RootCertStore::empty();
    raiz_almacen.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let mut config = rustls::ClientConfig::builder()
        .with_root_certificates(raiz_almacen)
        .with_no_client_auth();
    if !alpn.is_empty() {
        config.alpn_protocols.push(alpn.as_bytes().to_vec());
    }
    let servidor_name = match ServerName::try_from(hostname) {
        Ok(n) => n,
        Err(_) => return Ok(ValorFast::nulo()),
    };
    let conn = match rustls::ClientConnection::new(Arc::new(config), servidor_name) {
        Ok(c) => c,
        Err(_) => return Ok(ValorFast::nulo()),
    };
    let mut stream = rustls::StreamOwned::new(conn, tcp);
    if stream.conn.complete_io(&mut stream.sock).is_err() {
        return Ok(ValorFast::nulo());
    }
    if let Some(esperado) = pin_norm {
        let certs = stream.conn.peer_certificates().unwrap_or(&[]);
        let Some(follaje) = certs.first() else {
            return Ok(ValorFast::nulo());
        };
        let hash = crate::hash::Sha256::digest(follaje.as_ref());
        if crate::hash::hex_codificar(&hash) != esperado {
            return Ok(ValorFast::nulo());
        }
    }
    let tcp_clon = match stream.sock.try_clone() {
        Ok(s) => s,
        Err(_) => return Ok(ValorFast::nulo()),
    };
    let socket_idx = vm.socket_reservar(SocketState::nuevo_tcp_stream(tcp_clon));
    let mut g = SOCKET_TLS_CLIENTE.lock().unwrap();
    g.get_or_insert_with(HashMap::new)
        .insert(socket_idx, Arc::new(Mutex::new(stream)));
    Ok(crear_valor_socket(vm, socket_idx))
}

/// `_tls_enviar(socket, datos)` → bytes escritos o `-1`.
fn nativo_tls_enviar(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    if args.len() < 2 {
        return Err(ErrFast::TipoInv(
            "_tls_enviar requiere 2 args: socket, datos".into(),
        ));
    }
    let Ok(socket_idx) = extraer_indice_socket(vm, args[0]) else {
        return Ok(ValorFast::entero(-1));
    };
    let datos = obtener_texto(vm, args[1])?;
    match tls_socket_escribir(socket_idx, datos.as_bytes()) {
        Some(Ok(n)) => Ok(ValorFast::entero(n as i64)),
        _ => Ok(ValorFast::entero(-1)),
    }
}

/// `_tls_recibir(socket, tamano)` → texto (vacío al cerrar o si falla).
fn nativo_tls_recibir(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    if args.is_empty() {
        return Err(ErrFast::TipoInv(
            "_tls_recibir requiere al menos 1 argumento: socket".into(),
        ));
    }
    let Ok(socket_idx) = extraer_indice_socket(vm, args[0]) else {
        return Ok(ValorFast::texto(vm.reservar_texto("".into())));
    };
    let tamano = if args.len() > 1 {
        obtener_entero(args[1])?
    } else {
        4096
    };
    let tamano = tamano.clamp(1, 65536) as usize;
    let s = match tls_socket_leer(socket_idx, tamano) {
        Some(Ok(buf)) => String::from_utf8_lossy(&buf).to_string(),
        _ => String::new(),
    };
    Ok(ValorFast::texto(vm.reservar_texto(Arc::from(s.as_str()))))
}

/// `_tls_cerrar(socket)` → cierra TLS y el socket subyacente.
fn nativo_tls_cerrar(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    if args.is_empty() {
        return Err(ErrFast::TipoInv(
            "_tls_cerrar requiere 1 argumento: socket".into(),
        ));
    }
    let Ok(socket_idx) = extraer_indice_socket(vm, args[0]) else {
        return Ok(ValorFast::nulo());
    };
    tls_socket_cerrar(socket_idx);
    vm.socket_cerrar(socket_idx);
    Ok(ValorFast::nulo())
}

/// `_tls_activo(socket)` → verdadero si la conexión TLS sigue viva.
fn nativo_tls_activo(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    if args.is_empty() {
        return Err(ErrFast::TipoInv(
            "_tls_activo requiere 1 argumento: socket".into(),
        ));
    }
    let Ok(socket_idx) = extraer_indice_socket(vm, args[0]) else {
        return Ok(ValorFast::booleano(false));
    };
    let activo = match tls_socket_activo(socket_idx) {
        Some(a) => a,
        None => vm.socket_obtener(socket_idx).connected,
    };
    Ok(ValorFast::booleano(activo))
}

// ─── Servidor TLS sobre un socket aceptado ─────────────────────────────
// Adjunta un `ServerConnection` rustls al socket TCP aceptado; las funciones
// `_socket_enviar/_socket_recibir/_socket_cerrar` consultan este mapa antes
// del flujo plano, así `servidor_web` usa TLS sin cambiar su código de red.
pub fn tls_socket_escribir(idx: u32, datos: &[u8]) -> Option<Result<usize, String>> {
    if let Some(arc) = cliente_de_socket(idx) {
        let mut st = arc.lock().ok()?;
        return Some(
            st.write_all(datos)
                .map(|_| datos.len())
                .map_err(|e| e.to_string()),
        );
    }
    let arc = servidor_de_socket(idx)?;
    let mut st = arc.lock().ok()?;
    Some(
        st.write_all(datos)
            .map(|_| datos.len())
            .map_err(|e| e.to_string()),
    )
}
pub fn tls_socket_leer(idx: u32, max: usize) -> Option<Result<Vec<u8>, String>> {
    let mut buf = vec![0u8; max.min(65536)];
    if let Some(arc) = cliente_de_socket(idx) {
        let mut st = arc.lock().ok()?;
        return Some(
            st.read(&mut buf)
                .map(|n| {
                    buf.truncate(n);
                    buf
                })
                .map_err(|e| e.to_string()),
        );
    }
    let arc = servidor_de_socket(idx)?;
    let mut st = arc.lock().ok()?;
    Some(
        st.read(&mut buf)
            .map(|n| {
                buf.truncate(n);
                buf
            })
            .map_err(|e| e.to_string()),
    )
}
/// Lee exactamente `buf.len()` bytes por TLS (para marcos HTTP/2 y HTTP/1.1).
pub fn tls_socket_leer_exacto(idx: u32, buf: &mut [u8]) -> Option<Result<usize, String>> {
    let mut leer = |st: &mut dyn Read| -> Result<usize, String> {
        let mut total = 0;
        while total < buf.len() {
            match st.read(&mut buf[total..]) {
                Ok(0) => break,
                Ok(n) => total += n,
                Err(e) => return Err(e.to_string()),
            }
        }
        Ok(total)
    };
    if let Some(arc) = cliente_de_socket(idx) {
        let mut st = arc.lock().ok()?;
        return Some(leer(&mut *st));
    }
    let arc = servidor_de_socket(idx)?;
    let mut st = arc.lock().ok()?;
    Some(leer(&mut *st))
}
pub fn tls_socket_cerrar(idx: u32) {
    if let Ok(mut g) = SOCKET_TLS_CLIENTE.lock() {
        if let Some(m) = g.as_mut() {
            m.remove(&idx);
        }
    }
    if let Ok(mut g) = SOCKET_TLS.lock() {
        if let Some(m) = g.as_mut() {
            m.remove(&idx);
        }
    }
}
pub fn tls_socket_activo(idx: u32) -> Option<bool> {
    if let Some(arc) = cliente_de_socket(idx) {
        let st = arc.lock().ok()?;
        return Some(st.sock.peer_addr().is_ok());
    }
    Some(servidor_de_socket(idx).is_some())
}

fn nativo_tls_aceptar(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    if args.len() < 3 {
        return Err(ErrFast::TipoInv(
            "_tls_aceptar requiere 3 args: socket, cert, key".into(),
        ));
    }
    let socket_idx = extraer_indice_socket(vm, args[0])?;
    let ruta_certificado = obtener_texto(vm, args[1])?;
    let ruta_clave = obtener_texto(vm, args[2])?;
    let stream = {
        let state = vm.socket_obtener(socket_idx);
        match &state.tcp_stream {
            Some(arc) => {
                let guard = arc.lock().unwrap();
                guard
                    .try_clone()
                    .map_err(|e| ErrFast::TipoInv(format!("error_io: {}", e)))?
            }
            None => return Err(ErrFast::TipoInv("error_interno: socket no es TCP".into())),
        }
    };
    use rustls_pki_types::pem::PemObject;
    let certs: Vec<rustls_pki_types::CertificateDer> =
        rustls_pki_types::CertificateDer::pem_file_iter(&ruta_certificado)
            .map_err(|e| ErrFast::TipoInv(format!("tls_cert: {}", e)))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| ErrFast::TipoInv(format!("tls_cert: {}", e)))?;
    let clave = rustls_pki_types::PrivateKeyDer::from_pem_file(&ruta_clave)
        .map_err(|e| ErrFast::TipoInv(format!("tls_key: {}", e)))?;
    let config = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(certs, clave)
        .map_err(|e| ErrFast::TipoInv(format!("tls_config: {}", e)))?;
    let conn = rustls::ServerConnection::new(std::sync::Arc::new(config))
        .map_err(|e| ErrFast::TipoInv(format!("tls_config: {}", e)))?;
    let stream_tls: ServidorTls = Arc::new(Mutex::new(rustls::StreamOwned::new(conn, stream)));
    let mut g = SOCKET_TLS.lock().unwrap();
    let mapa = g.get_or_insert_with(HashMap::new);
    mapa.insert(socket_idx, stream_tls);
    Ok(ValorFast::booleano(true))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normaliza_pin_sha256() {
        let pin = "AA:bb:CC:dd:EE:ff:00:11:22:33:44:55:66:77:88:99:AA:bb:CC:dd:EE:ff:00:11:22:33:44:55:66:77:88:99";
        assert_eq!(
            normalizar_pin(pin).as_deref(),
            Some("aabbccddeeff00112233445566778899aabbccddeeff00112233445566778899")
        );
        assert_eq!(normalizar_pin("no-es-un-pin"), None);
    }
}
