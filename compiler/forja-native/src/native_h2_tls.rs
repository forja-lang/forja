// native_h2_tls.rs — Wrapper TLS para HTTP/2 (feature flag "h2-tls")
// Usa rustls para conexiones TLS 1.2/1.3 sobre TCP.
// Almacena conexiones en un monticulo global con bloqueo Mutex.
// La VM Forja es single-threaded para ejecución de scripts,
// por lo que el Mutex nunca tiene contención real.

use crate::native_registry::{
    extraer_indice_socket, obtener_entero, obtener_texto, NativoRegistro,
};
use forja_runtime::{Anfitrion, ErrFast, ValorFast};
use rustls::pki_types::ServerName;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::Mutex;

/// Conexión TLS envuelta: stream TLS sobre TCP.
pub struct ConexionTls {
    pub stream: rustls::StreamOwned<rustls::ClientConnection, std::net::TcpStream>,
}

/// Heap global de conexiones TLS.
/// Índices enteros (como socket_monticulo) para acceso desde Forja.
static MONTICULO_TLS: Mutex<MonticuloTls> = Mutex::new(MonticuloTls {
    conexiones: Vec::new(),
    generaciones: Vec::new(),
    libres: Vec::new(),
});

/// Conexiones TLS vivas + slots liberados, para reusar índices.
///
/// Cada slot lleva su generación, que viaja dentro del handle. Sin eso un
/// handle viejo (slot ya reusado por otra conexión) cerraba o escribía en la
/// conexión nueva: ABA.
struct MonticuloTls {
    conexiones: Vec<Option<ConexionTls>>,
    generaciones: Vec<u32>,
    libres: Vec<u32>,
}

/// Handle TLS: `(generación << 32) | índice`.
fn componer_handle(indice: u32, generacion: u32) -> i64 {
    ((generacion as i64) << 32) | indice as i64
}

fn descomponer_handle(handle: i64) -> Option<(usize, u32)> {
    if handle < 0 {
        return None;
    }
    Some((
        (handle as u64 & 0xFFFF_FFFF) as usize,
        (handle >> 32) as u32,
    ))
}

impl MonticuloTls {
    fn asignar(&mut self, conn: ConexionTls) -> i64 {
        match self.libres.pop() {
            Some(indice) => {
                let generacion = self.generaciones[indice as usize].wrapping_add(1);
                self.generaciones[indice as usize] = generacion;
                self.conexiones[indice as usize] = Some(conn);
                componer_handle(indice, generacion)
            }
            None => {
                let indice = self.conexiones.len() as u32;
                self.conexiones.push(Some(conn));
                self.generaciones.push(1);
                componer_handle(indice, 1)
            }
        }
    }

    fn obtener_mut(&mut self, handle: i64) -> Result<&mut ConexionTls, String> {
        let (indice, generacion) = match descomponer_handle(handle) {
            Some(v) => v,
            None => return Err("tls_error: handle TLS inválido".into()),
        };
        if self.generaciones.get(indice) != Some(&generacion) {
            return Err(format!(
                "tls_error: handle TLS obsoleto: la conexión {} ya se cerró",
                indice
            ));
        }
        match self.conexiones.get_mut(indice) {
            Some(Some(conn)) => Ok(conn),
            _ => Err("tls_error: conexión cerrada".into()),
        }
    }

    /// Cierra el slot si el handle sigue siendo el vigente. Un handle viejo es
    /// no-op: así no cierra la conexión nueva que reusó el índice.
    fn cerrar(&mut self, handle: i64) {
        let (indice, generacion) = match descomponer_handle(handle) {
            Some(v) => v,
            None => return,
        };
        if self.generaciones.get(indice) != Some(&generacion) {
            return;
        }
        if let Some(conn) = self.conexiones.get_mut(indice).and_then(|slot| slot.take()) {
            let _ = conn.stream.sock.shutdown(std::net::Shutdown::Both);
            drop(conn);
            let indice = indice as u32;
            if !self.libres.contains(&indice) {
                self.libres.push(indice);
            }
        }
    }

    fn activo(&self, handle: i64) -> bool {
        let (indice, generacion) = match descomponer_handle(handle) {
            Some(v) => v,
            None => return false,
        };
        if self.generaciones.get(indice) != Some(&generacion) {
            return false;
        }
        self.conexiones
            .get(indice)
            .and_then(|c| c.as_ref())
            .map(|conn| conn.stream.sock.peer_addr().is_ok())
            .unwrap_or(false)
    }
}

// ═══════════════════════════════════════════════════════════════════════
// API interna (usada desde native_registry para registrar)
// ═══════════════════════════════════════════════════════════════════════

pub fn registrar_tls(reg: &mut NativoRegistro) {
    reg.registrar("_tls_aceptar", nativo_tls_aceptar);
    reg.registrar("_tls_conectar", nativo_tls_conectar);
    reg.registrar("_tls_enviar", nativo_tls_enviar);
    reg.registrar("_tls_recibir", nativo_tls_recibir);
    reg.registrar("_tls_cerrar", nativo_tls_cerrar);
    reg.registrar("_tls_activo", nativo_tls_activo);
}

// ═══════════════════════════════════════════════════════════════════════
// Funciones nativas
// ═══════════════════════════════════════════════════════════════════════

/// _tls_conectar(socket_idx, hostname) -> tls_idx
/// Envuelve un TcpStream ya conectado en TLS usando el hostname dado.
fn nativo_tls_conectar(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    if args.len() < 2 {
        return Err(ErrFast::TipoInv(
            "_tls_conectar requiere 2 args: socket, hostname".into(),
        ));
    }
    let socket_idx = extraer_indice_socket(vm, args[0])?;
    let hostname = obtener_texto(vm, args[1])?;

    // Obtener el TcpStream del socket (lo clonamos para tener ownership)
    let stream = {
        let state = vm.socket_obtener(socket_idx);
        match &state.tcp_stream {
            Some(arc) => {
                let guard = arc.lock().unwrap();
                guard.try_clone().map_err(|e| {
                    ErrFast::TipoInv(format!("error_io: no se pudo clonar stream: {}", e))
                })?
            }
            None => return Err(ErrFast::TipoInv("error_interno: socket no es TCP".into())),
        }
    };

    // Configurar cliente TLS con root certs de webpki
    let mut raiz_almacen = rustls::RootCertStore::empty();
    raiz_almacen.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let config = rustls::ClientConfig::builder()
        .with_root_certificates(raiz_almacen)
        .with_no_client_auth();
    let config = std::sync::Arc::new(config);

    let servidor_name = ServerName::try_from(hostname)
        .map_err(|_| ErrFast::TipoInv("tls_error: hostname inválido".into()))?;

    let conn = rustls::ClientConnection::new(config, servidor_name)
        .map_err(|e| ErrFast::TipoInv(format!("tls_error: {}", e)))?;

    let stream_tls = rustls::StreamOwned::new(conn, stream);

    // Almacenar en monticulo global, reusando slots cerrados (si no, un
    // servidor que abre una conexión por pedido hacía crecer el Vec sin techo).
    let mut monticulo = MONTICULO_TLS.lock().unwrap();
    let handle = monticulo.asignar(ConexionTls { stream: stream_tls });

    Ok(ValorFast::entero(handle))
}

/// _tls_enviar(handle, datos) -> bool
fn nativo_tls_enviar(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    if args.len() < 2 {
        return Err(ErrFast::TipoInv(
            "_tls_enviar requiere 2 args: tls_idx, datos".into(),
        ));
    }
    let handle = obtener_entero(args[0])?;
    let datos = obtener_texto(vm, args[1])?;

    let mut monticulo = MONTICULO_TLS.lock().unwrap();
    let conn = monticulo.obtener_mut(handle).map_err(ErrFast::TipoInv)?;

    conn.stream
        .write_all(datos.as_bytes())
        .map_err(|e| ErrFast::TipoInv(format!("tls_error: {}", e)))?;

    Ok(ValorFast::booleano(true))
}

/// _tls_recibir(handle) -> texto
fn nativo_tls_recibir(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    if args.is_empty() {
        return Err(ErrFast::TipoInv(
            "_tls_recibir requiere 1 argumento: tls_idx".into(),
        ));
    }
    let handle = obtener_entero(args[0])?;

    let mut monticulo = MONTICULO_TLS.lock().unwrap();
    let conn = monticulo.obtener_mut(handle).map_err(ErrFast::TipoInv)?;

    let mut buf = vec![0u8; 65536];
    let n = conn
        .stream
        .read(&mut buf)
        .map_err(|e| ErrFast::TipoInv(format!("tls_error: {}", e)))?;

    if n == 0 {
        return Ok(ValorFast::texto(vm.reservar_texto("".into())));
    }
    buf.truncate(n);
    let s = String::from_utf8(buf)
        .map_err(|_| ErrFast::TipoInv("tls_error: datos no son UTF-8".into()))?;
    Ok(ValorFast::texto(vm.reservar_texto(s.into())))
}

/// _tls_cerrar(handle) -> nulo
fn nativo_tls_cerrar(_vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    if args.is_empty() {
        return Err(ErrFast::TipoInv(
            "_tls_cerrar requiere 1 argumento: tls_idx".into(),
        ));
    }
    let handle = obtener_entero(args[0])?;

    MONTICULO_TLS.lock().unwrap().cerrar(handle);

    Ok(ValorFast::nulo())
}

/// _tls_activo(handle) -> bool
fn nativo_tls_activo(_vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    if args.is_empty() {
        return Err(ErrFast::TipoInv(
            "_tls_activo requiere 1 argumento: tls_idx".into(),
        ));
    }
    let handle = obtener_entero(args[0])?;

    let activo = MONTICULO_TLS.lock().unwrap().activo(handle);

    Ok(ValorFast::booleano(activo))
}

// ─── Servidor TLS sobre un socket aceptado ─────────────────────────────
// Adjunta un `ServerConnection` rustls al socket TCP aceptado; las funciones
// `_socket_enviar/_socket_recibir/_socket_cerrar` consultan este mapa antes
// del flujo plano, así `servidor_web` usa TLS sin cambiar su código de red.
type SrtTls =
    std::sync::Arc<Mutex<rustls::StreamOwned<rustls::ServerConnection, std::net::TcpStream>>>;
static SOCKET_TLS: Mutex<Option<HashMap<u32, SrtTls>>> = Mutex::new(None);

fn tls_de_socket(idx: u32) -> Option<SrtTls> {
    let g = SOCKET_TLS.lock().ok()?;
    g.as_ref().and_then(|m| m.get(&idx).cloned())
}
pub fn tls_socket_escribir(idx: u32, datos: &[u8]) -> Option<Result<usize, String>> {
    let arc = tls_de_socket(idx)?;
    let mut st = arc.lock().ok()?;
    Some(st.write(datos).map_err(|e| e.to_string()))
}
pub fn tls_socket_leer(idx: u32, max: usize) -> Option<Result<Vec<u8>, String>> {
    let arc = tls_de_socket(idx)?;
    let mut st = arc.lock().ok()?;
    let mut buf = vec![0u8; max.min(65536)];
    Some(
        st.read(&mut buf)
            .map(|n| {
                buf.truncate(n);
                buf
            })
            .map_err(|e| e.to_string()),
    )
}
pub fn tls_socket_cerrar(idx: u32) {
    if let Ok(mut g) = SOCKET_TLS.lock() {
        if let Some(m) = g.as_mut() {
            m.remove(&idx);
        }
    }
}
pub fn tls_socket_activo(idx: u32) -> Option<bool> {
    Some(tls_de_socket(idx).is_some())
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
    let stream_tls: SrtTls =
        std::sync::Arc::new(Mutex::new(rustls::StreamOwned::new(conn, stream)));
    let mut g = SOCKET_TLS.lock().unwrap();
    let mapa = g.get_or_insert_with(HashMap::new);
    mapa.insert(socket_idx, stream_tls);
    Ok(ValorFast::booleano(true))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Conexión TLS sin handshake: alcanza para probar el libro de slots.
    fn conexion_de_prueba(escucha: &std::net::TcpListener) -> ConexionTls {
        let tcp = std::net::TcpStream::connect(escucha.local_addr().unwrap()).unwrap();
        let mut raiz = rustls::RootCertStore::empty();
        raiz.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let config = std::sync::Arc::new(
            rustls::ClientConfig::builder()
                .with_root_certificates(raiz)
                .with_no_client_auth(),
        );
        let conn = rustls::ClientConnection::new(
            config,
            ServerName::try_from("localhost".to_string()).unwrap(),
        )
        .unwrap();
        ConexionTls {
            stream: rustls::StreamOwned::new(conn, tcp),
        }
    }

    fn monticulo_vacio() -> MonticuloTls {
        MonticuloTls {
            conexiones: Vec::new(),
            generaciones: Vec::new(),
            libres: Vec::new(),
        }
    }

    #[test]
    fn handle_viejo_no_cierra_la_conexion_que_reuso_el_indice() {
        let mut monticulo = monticulo_vacio();
        // El listener debe seguir vivo: si se cierra, Linux invalida el peer
        // del TcpStream y `activo` lo considera caído.
        let escucha = std::net::TcpListener::bind("127.0.0.1:0").unwrap();

        let handle_a = monticulo.asignar(conexion_de_prueba(&escucha));
        monticulo.cerrar(handle_a);
        // El índice de `a` se reusa: ABA clásico.
        let handle_b = monticulo.asignar(conexion_de_prueba(&escucha));

        let (idx_a, gen_a) = descomponer_handle(handle_a).unwrap();
        let (idx_b, gen_b) = descomponer_handle(handle_b).unwrap();
        assert_eq!(idx_a, idx_b, "el test necesita que el slot se reuse");
        assert_ne!(gen_a, gen_b, "la generación debe cambiar al reusar el slot");

        // El handle viejo de `a` no debe cerrar `b`.
        monticulo.cerrar(handle_a);
        assert!(
            monticulo.activo(handle_b),
            "cerrar con el handle viejo cerró la conexión nueva"
        );
        assert!(monticulo.obtener_mut(handle_b).is_ok());

        // Tampoco sirve para escribir en `b`: falla claro.
        let error = match monticulo.obtener_mut(handle_a) {
            Ok(_) => panic!("el handle viejo no debía alcanzar la conexión nueva"),
            Err(e) => e,
        };
        assert!(error.contains("obsoleto"), "mensaje: {error}");

        monticulo.cerrar(handle_b);
    }
}
