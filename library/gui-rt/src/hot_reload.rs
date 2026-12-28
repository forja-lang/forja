//! Servidor TCP de recarga en caliente (protocolo `FHR1`, puerto 7355).
//!
//! Recibe `[FHR1][u32 BE largo][fuente UTF-8]` y guarda la fuente pendiente.
//! Mientras corre una app con `std/ui`, `ui.abierta()` devuelve falso para
//! cortar el bucle del cuadro y el runtime vuelve a ejecutar la fuente nueva.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

pub const PUERTO_DEFECTO: u16 = 7355;
const MAGIC: &[u8; 4] = b"FHR1";

static PENDIENTE: Mutex<Option<String>> = Mutex::new(None);
static INTERRUMPIR: AtomicBool = AtomicBool::new(false);

fn log(texto: &str) {
    #[cfg(target_os = "android")]
    {
        use std::ffi::CString;
        extern "C" {
            fn forja_android_registrar_texto(texto: *const std::ffi::c_char);
        }
        if let Ok(c) = CString::new(texto) {
            unsafe { forja_android_registrar_texto(c.as_ptr()) };
        }
    }
    #[cfg(not(target_os = "android"))]
    {
        eprintln!("{texto}");
    }
}

fn manejar(stream: &mut TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let mut cab = [0u8; 8];
    if stream.read_exact(&mut cab).is_err() {
        return;
    }
    if &cab[0..4] != MAGIC {
        let _ = stream.write_all(b"ERR_MAGIC");
        return;
    }
    let largo = u32::from_be_bytes([cab[4], cab[5], cab[6], cab[7]]) as usize;
    if largo == 0 || largo > 10_000_000 {
        let _ = stream.write_all(b"ERR_LARGO");
        return;
    }
    let mut datos = vec![0u8; largo];
    if stream.read_exact(&mut datos).is_err() {
        let _ = stream.write_all(b"ERR_LECTURA");
        return;
    }
    match String::from_utf8(datos) {
        Ok(fuente) => {
            if let Ok(mut guard) = PENDIENTE.lock() {
                *guard = Some(fuente);
            }
            INTERRUMPIR.store(true, Ordering::SeqCst);
            let _ = stream.write_all(b"OK");
            log(&format!("[Hot-Reload] parche recibido ({largo} bytes)"));
        }
        Err(_) => {
            let _ = stream.write_all(b"ERR_UTF8");
        }
    }
}

fn serve(puerto: u16) {
    let addr = format!("0.0.0.0:{puerto}");
    let listener = match TcpListener::bind(&addr) {
        Ok(l) => l,
        Err(e) => {
            log(&format!("[Hot-Reload] no se pudo abrir {addr}: {e}"));
            return;
        }
    };
    let _ = listener.set_nonblocking(true);
    log(&format!("[Hot-Reload] escuchando en {addr}"));
    loop {
        match listener.accept() {
            Ok((mut stream, _)) => {
                let _ = stream.set_nonblocking(false);
                manejar(&mut stream);
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(40));
            }
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}

/// Inicia el servidor en un hilo de fondo. Devuelve el puerto usado.
pub fn iniciar(puerto: u16) -> u16 {
    std::thread::spawn(move || serve(puerto));
    puerto
}

/// Inicia según `FORJA_HOT_RELOAD` (en Android siempre en 7355 si no se indica).
pub fn iniciar_si_entorno() -> Option<u16> {
    if cfg!(target_os = "android") {
        let puerto = std::env::var("FORJA_HOT_RELOAD_PORT")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(PUERTO_DEFECTO);
        return Some(iniciar(puerto));
    }
    match std::env::var("FORJA_HOT_RELOAD") {
        Ok(v) if v == "1" || v.is_empty() => Some(iniciar(PUERTO_DEFECTO)),
        Ok(v) => Some(iniciar(v.parse().unwrap_or(PUERTO_DEFECTO))),
        Err(_) => None,
    }
}

pub fn hay_pendiente() -> bool {
    PENDIENTE.lock().map(|g| g.is_some()).unwrap_or(false)
}

/// El bucle de UI consulta esto en `ui.abierta()`.
pub fn debe_interrumpir() -> bool {
    INTERRUMPIR.load(Ordering::SeqCst)
}

pub fn tomar_pendiente() -> Option<String> {
    PENDIENTE.lock().ok().and_then(|mut g| g.take())
}

/// Prepara la señal para una nueva ejecución (descarta interrupciones viejas).
pub fn reiniciar_senal() {
    INTERRUMPIR.store(false, Ordering::SeqCst);
}
