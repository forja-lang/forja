use super::*;

impl NativoRegistro {
    pub fn registrar_senales(&mut self) {
        self.registrar("_senal_manejar", nativo_senal_manejar);
        self.registrar("_senal_ignorar", nativo_senal_ignorar);
        self.registrar("_senal_enviar", nativo_senal_enviar);
        self.registrar("_senal_instalar_apagado", nativo_senal_instalar_apagado);
        self.registrar("_senal_apagado", nativo_senal_apagado);
    }
}
pub fn nativo_senal_manejar(
    _vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    let senal = obtener_texto(_vm, args[0])?;
    // En versiones actuales de Rust, signal_hook no está disponible.
    // Implementación mínima: solo registrar la intención.
    eprintln!("[señales] Handler registrado para {} (simulado)", senal);
    Ok(ValorFast::nulo())
}

pub fn nativo_senal_ignorar(
    _vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    let _senal = obtener_texto(_vm, args[0])?;
    Ok(ValorFast::nulo())
}

pub fn nativo_senal_enviar(
    _vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    let _pid = obtener_entero(args[0])?;
    let _senal = obtener_texto(_vm, args[1])?;
    Ok(ValorFast::nulo())
}

// ─── Apagado ordenado (SIGINT/SIGTERM o Ctrl+C/Ctrl+Break) ───────────
use std::sync::atomic::{AtomicBool, Ordering};

static APAGADO_SOLICITADO: AtomicBool = AtomicBool::new(false);
static APAGADO_INSTALADO: AtomicBool = AtomicBool::new(false);

#[cfg(unix)]
extern "C" fn manejador_apagado(_senal: i32) {
    APAGADO_SOLICITADO.store(true, Ordering::SeqCst);
}

#[cfg(windows)]
unsafe extern "system" fn manejador_apagado_consola(evento: u32) -> i32 {
    // CTRL_C_EVENT(0), CTRL_BREAK_EVENT(1), CTRL_CLOSE_EVENT(2),
    // CTRL_LOGOFF_EVENT(5), CTRL_SHUTDOWN_EVENT(6)
    if matches!(evento, 0 | 1 | 2 | 5 | 6) {
        APAGADO_SOLICITADO.store(true, Ordering::SeqCst);
        1
    } else {
        0
    }
}

#[cfg(windows)]
extern "system" {
    fn SetConsoleCtrlHandler(
        manejador: Option<unsafe extern "system" fn(u32) -> i32>,
        agregar: i32,
    ) -> i32;
}

pub fn nativo_senal_instalar_apagado(
    _vm: &mut dyn Anfitrion,
    _args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    APAGADO_SOLICITADO.store(false, Ordering::SeqCst);
    if !APAGADO_INSTALADO.swap(true, Ordering::SeqCst) {
        #[cfg(unix)]
        unsafe {
            libc::signal(
                libc::SIGINT,
                manejador_apagado as *const () as libc::sighandler_t,
            );
            libc::signal(
                libc::SIGTERM,
                manejador_apagado as *const () as libc::sighandler_t,
            );
        }
        #[cfg(windows)]
        unsafe {
            SetConsoleCtrlHandler(Some(manejador_apagado_consola), 1);
        }
    }
    Ok(ValorFast::nulo())
}

pub fn nativo_senal_apagado(
    _vm: &mut dyn Anfitrion,
    _args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    Ok(ValorFast::entero(
        if APAGADO_SOLICITADO.load(Ordering::SeqCst) {
            1
        } else {
            0
        },
    ))
}
