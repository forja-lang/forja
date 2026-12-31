//! Runtime de la UI inmediata nativa de Forja (`std/ui`).
//!
//! Ejecuta un programa Forja en la VM canónica (`forja-vm`) y expone las
//! primitivas `_ui_*` sobre el mismo backend C que usa `forja aot`
//! (`src/backend_llvm/ui.c`), así el resultado visual es idéntico en escritorio
//! y Android. En Android se compila como `cdylib` con un `NativeActivity`
//! (`android_main`) que lee `assets/main.fa`.

mod android;
pub mod hot_reload;
mod ui_ffi;

use forja::bytecode::Opcode;
use forja::Anfitrion;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

pub use ui_ffi::{nuevo_vm, registrar_ui};

const FBC_MAGIC: &[u8; 4] = b"FBC\0";

fn vm_con_bytecode(
    bytecode: Vec<Opcode>,
    contratos: Vec<forja::bytecode::ContratoBytecode>,
) -> forja::vm_fast::ForjaFast {
    let mut vm = ui_ffi::nuevo_vm();
    vm.contratos = contratos;
    vm.verificar_contratos = true;
    #[cfg(target_pointer_width = "64")]
    vm.fijar_max_inst(10_000_000_000);
    #[cfg(not(target_pointer_width = "64"))]
    vm.fijar_max_inst(2_000_000_000);
    vm.cargar_bytecode(bytecode);
    vm
}

/// Compila y ejecuta un programa Forja que use `std/ui` (u otro módulo).
///
/// Devuelve las líneas de salida al terminar (útil para tests). Para apps con
/// bucle de UI usar [`ejecutar_fuente_stream`], que va volcando la salida en
/// vivo sin acumularla indefinidamente.
///
/// `raiz` es el directorio del proyecto (donde se resuelven los `importar`
/// relativos); los módulos de la stdlib van embebidos.
pub fn ejecutar_fuente(fuente: &str, raiz: &Path) -> Result<Vec<String>, String> {
    let (bytecode, contratos) = forja::compilar_pipeline_completa_desde(fuente, raiz)?;
    let mut vm = vm_con_bytecode(bytecode, contratos);
    if let Err(e) = vm.ejecutar() {
        vm.volcar_salida();
        return Err(format!("{e}"));
    }
    Ok(vm.obtener_salida().to_vec())
}

/// Compila y ejecuta con un límite de instrucciones (para el IDE integrado).
pub fn ejecutar_fuente_limite(
    fuente: &str,
    raiz: &Path,
    max_inst: usize,
) -> Result<Vec<String>, String> {
    let (bytecode, contratos) = forja::compilar_pipeline_completa_desde(fuente, raiz)?;
    let mut vm = vm_con_bytecode(bytecode, contratos);
    vm.fijar_max_inst(max_inst);
    if let Err(e) = vm.ejecutar() {
        vm.volcar_salida();
        return Err(format!("{e}"));
    }
    Ok(vm.obtener_salida().to_vec())
}

/// Ejecuta bytecode ya compilado y devuelve las líneas de salida.
pub fn ejecutar_bytecode_normal(
    bytecode: Vec<Opcode>,
    contratos: Vec<forja::bytecode::ContratoBytecode>,
) -> Result<Vec<String>, String> {
    let mut vm = vm_con_bytecode(bytecode, contratos);
    if let Err(e) = vm.ejecutar() {
        vm.volcar_salida();
        return Err(format!("{e}"));
    }
    Ok(vm.obtener_salida().to_vec())
}

/// Como [`ejecutar_fuente`], pero entrega cada línea de `escribir` en vivo al
/// callback (stdout en escritorio, logcat en Android).
pub fn ejecutar_fuente_stream<F>(fuente: &str, raiz: &Path, sink: F) -> Result<(), String>
where
    F: Fn(&str) + Send + 'static,
{
    let (bytecode, contratos) = forja::compilar_pipeline_completa_desde(fuente, raiz)?;
    ejecutar_bytecode_stream(bytecode, contratos, sink)
}

/// Ejecuta bytecode ya compilado con la UI y las nativas Android registradas.
pub fn ejecutar_bytecode_stream<F>(
    bytecode: Vec<Opcode>,
    contratos: Vec<forja::bytecode::ContratoBytecode>,
    sink: F,
) -> Result<(), String>
where
    F: Fn(&str) + Send + 'static,
{
    let mut vm = vm_con_bytecode(bytecode, contratos);
    let salida = vm.salida.clone();
    let terminado = Arc::new(AtomicBool::new(false));
    let term = Arc::clone(&terminado);
    let hilo = std::thread::spawn(move || loop {
        {
            let mut guard = match salida.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            if !guard.is_empty() {
                let lineas = std::mem::take(&mut *guard);
                drop(guard);
                for l in lineas {
                    sink(&l);
                }
            }
        }
        if term.load(Ordering::Relaxed) {
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    });
    let res = vm.ejecutar();
    terminado.store(true, Ordering::Relaxed);
    let _ = hilo.join();
    match res {
        Ok(()) => Ok(()),
        Err(e) => Err(format!("{e}")),
    }
}

/// Lee un `.fa` de disco y lo ejecuta (la raíz de imports es su carpeta).
pub fn ejecutar_archivo(ruta: &str) -> Result<Vec<String>, String> {
    let fuente =
        std::fs::read_to_string(ruta).map_err(|e| format!("no se pudo leer '{ruta}': {e}"))?;
    let raiz = Path::new(ruta)
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    ejecutar_fuente(&fuente, raiz)
}

/// Lee el payload FBC incrustado al final del ejecutable actual (stub +
/// bytecode + tamaño u32 LE + magic `FBC\0`).
pub fn leer_payload_fbc() -> Option<Vec<u8>> {
    let exe = std::env::current_exe().ok()?;
    let mut f = std::fs::File::open(exe).ok()?;
    let largo = f.metadata().ok()?.len();
    if largo < 8 {
        return None;
    }
    f.seek(SeekFrom::End(-8)).ok()?;
    let mut pie = [0u8; 8];
    f.read_exact(&mut pie).ok()?;
    if &pie[4..8] != FBC_MAGIC {
        return None;
    }
    let tam = u32::from_le_bytes([pie[0], pie[1], pie[2], pie[3]]) as u64;
    if tam == 0 || tam > largo - 8 {
        return None;
    }
    f.seek(SeekFrom::Start(largo - 8 - tam)).ok()?;
    let mut datos = vec![0u8; tam as usize];
    f.read_exact(&mut datos).ok()?;
    Some(datos)
}

/// Ejecuta un payload FBC embebido si el binario lo tiene. Devuelve `None` si
/// no hay payload; `Some(Err)` si el payload está corrupto o falla al correr.
pub fn ejecutar_payload_embebido_stream<F>(sink: F) -> Option<Result<(), String>>
where
    F: Fn(&str) + Send + 'static,
{
    let datos = leer_payload_fbc()?;
    let Some(bytecode) = forja::bytecode::deserializar_bytecode(&datos) else {
        return Some(Err(
            "el bytecode incrustado está corrupto o tiene CRC inválido".into(),
        ));
    };
    Some(ejecutar_bytecode_stream(bytecode, Vec::new(), sink))
}

/// Ejecuta `main.fa` embebido en los assets de la app Android.
#[cfg(target_os = "android")]
mod android_runtime {
    use std::ffi::{c_char, c_int, c_void, CStr, CString};
    use std::path::Path;

    extern "C" {
        fn forja_android_copiar_activos() -> c_int;
        fn forja_android_procesar_inicio();
        fn forja_android_ruta_datos() -> *const c_char;
        fn forja_android_registrar_texto(texto: *const c_char);
        fn forja_native_onCreate(activity: *mut c_void, saved: *mut c_void, tamano: usize);
        fn forja_android_atras_impl();
        fn forja_android_margen_inferior_impl(px: c_int);
        fn forja_android_insets_impl(sup: c_int, inf: c_int, teclado: c_int);
        fn forja_android_tema_sistema_impl(oscuro: c_int);
        fn forja_android_native_texto_impl(env: *mut c_void, jstr: *mut c_void);
        fn forja_android_native_borrar_impl(n: c_int);
    }

    #[no_mangle]
    pub extern "C" fn Java_com_forja_gui_ForjaActivity_nativeAtras(
        _env: *mut c_void,
        _cls: *mut c_void,
    ) {
        unsafe { forja_android_atras_impl() };
    }

    #[no_mangle]
    pub extern "C" fn Java_com_forja_gui_ForjaActivity_nativeMargenInferior(
        _env: *mut c_void,
        _cls: *mut c_void,
        px: c_int,
    ) {
        unsafe { forja_android_margen_inferior_impl(px) };
    }

    #[no_mangle]
    pub extern "C" fn Java_com_forja_gui_ForjaActivity_nativeTexto(
        env: *mut c_void,
        _cls: *mut c_void,
        texto: *mut c_void,
    ) {
        unsafe { forja_android_native_texto_impl(env, texto) };
    }

    #[no_mangle]
    pub extern "C" fn Java_com_forja_gui_ForjaActivity_nativeBorrar(
        _env: *mut c_void,
        _cls: *mut c_void,
        n: c_int,
    ) {
        unsafe { forja_android_native_borrar_impl(n) };
    }

    #[no_mangle]
    pub extern "C" fn Java_com_forja_gui_ForjaActivity_nativeTemaSistema(
        _env: *mut c_void,
        _cls: *mut c_void,
        oscuro: c_int,
    ) {
        unsafe { forja_android_tema_sistema_impl(oscuro) };
    }

    #[no_mangle]
    pub extern "C" fn Java_com_forja_gui_ForjaActivity_nativeInsets(
        _env: *mut c_void,
        _cls: *mut c_void,
        sup: c_int,
        inf: c_int,
        teclado: c_int,
    ) {
        unsafe { forja_android_insets_impl(sup, inf, teclado) };
    }

    fn log(texto: &str) {
        let c = CString::new(texto).unwrap_or_default();
        unsafe { forja_android_registrar_texto(c.as_ptr()) };
    }

    #[no_mangle]
    pub extern "C" fn ANativeActivity_onCreate(
        activity: *mut c_void,
        saved: *mut c_void,
        tamano: usize,
    ) {
        unsafe { forja_native_onCreate(activity, saved, tamano) };
    }

    #[no_mangle]
    pub extern "C" fn forja_gui_rt_android_ejecutar() {
        unsafe { forja_android_procesar_inicio() };
        unsafe { forja_android_copiar_activos() };
        let ruta = unsafe {
            let p = forja_android_ruta_datos();
            if p.is_null() {
                String::new()
            } else {
                CStr::from_ptr(p).to_string_lossy().into_owned()
            }
        };
        if !ruta.is_empty() {
            let _ = std::env::set_current_dir(&ruta);
        }
        let mut fuente = match std::fs::read_to_string("main.fa") {
            Ok(s) => s,
            Err(e) => {
                let mensaje = format!("No se pudo leer assets/main.fa: {e}");
                log(&mensaje);
                super::ui_ffi::mostrar_pantalla_error("Forja no pudo iniciar", &mensaje);
                return;
            }
        };
        super::hot_reload::iniciar_si_entorno();
        loop {
            super::hot_reload::reiniciar_senal();
            match super::ejecutar_fuente_stream(&fuente, Path::new("."), |l| log(&l)) {
                Ok(()) => {}
                Err(e) => {
                    log(&format!("Error ejecutando main.fa: {e}"));
                    super::ui_ffi::mostrar_pantalla_error("Error en la app Forja", &e);
                }
            }
            if let Some(nuevo) = super::hot_reload::tomar_pendiente() {
                fuente = nuevo;
                log("[Hot-Reload] recargando main.fa");
                continue;
            }
            break;
        }
    }
}

/// Punto de entrada para el binario de escritorio.
#[cfg(feature = "cli")]
pub fn ejecutar_cli() -> i32 {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        if let Some(res) = ejecutar_payload_embebido_stream(|l| println!("{l}")) {
            return match res {
                Ok(()) => 0,
                Err(e) => {
                    eprintln!("❌ Error en la app GUI: {e}");
                    1
                }
            };
        }
        eprintln!("Uso: forja-rt-gui <archivo.fa>");
        return 2;
    }
    let ruta = &args[1];
    if ruta == "-h" || ruta == "--help" {
        println!("Uso: forja-rt-gui <archivo.fa>");
        return 0;
    }
    let ruta_rel = Path::new(ruta);
    let abs = if ruta_rel.is_absolute() {
        ruta_rel.to_path_buf()
    } else {
        std::env::current_dir().unwrap_or_default().join(ruta_rel)
    };
    let raiz = abs
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();
    if let Err(e) = std::env::set_current_dir(&raiz) {
        eprintln!("❌ No se pudo entrar a '{}': {e}", raiz.display());
        return 1;
    }
    let mut fuente = match std::fs::read_to_string(&abs) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("❌ No se pudo leer '{}': {e}", abs.display());
            return 1;
        }
    };
    hot_reload::iniciar_si_entorno();
    loop {
        hot_reload::reiniciar_senal();
        let resultado = ejecutar_fuente_stream(&fuente, &raiz, |l| println!("{l}"));
        if let Some(nuevo) = hot_reload::tomar_pendiente() {
            fuente = nuevo;
            eprintln!("[Hot-Reload] recargando app");
            continue;
        }
        return match resultado {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("❌ Error en la app GUI: {e}");
                1
            }
        };
    }
}

// ── API C/JNI para `com.forja.ForjaRuntime` (Java/Kotlin en Android) ──────

fn puntero_a_texto(p: *const std::ffi::c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe { std::ffi::CStr::from_ptr(p) }
        .to_string_lossy()
        .into_owned()
}

fn texto_a_puntero(texto: String) -> *mut std::ffi::c_char {
    let mut bytes = texto.into_bytes();
    bytes.retain(|b| *b != 0);
    std::ffi::CString::new(bytes)
        .map(|c| c.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

fn codificar_resultado(r: Result<Vec<String>, String>) -> *mut std::ffi::c_char {
    let s = match r {
        Ok(lineas) => format!("OK\n{}", lineas.join("\n")),
        Err(e) => format!("ERR\n{e}"),
    };
    texto_a_puntero(s)
}

#[no_mangle]
pub extern "C" fn forja_gui_rt_version() -> *mut std::ffi::c_char {
    texto_a_puntero(format!("forja-gui-rt v{}", env!("CARGO_PKG_VERSION")))
}

#[no_mangle]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub extern "C" fn forja_gui_rt_liberar_texto(p: *mut std::ffi::c_char) {
    if !p.is_null() {
        unsafe {
            let _ = std::ffi::CString::from_raw(p);
        }
    }
}

#[no_mangle]
pub extern "C" fn forja_gui_rt_ejecutar_texto(
    fuente: *const std::ffi::c_char,
    raiz: *const std::ffi::c_char,
) -> *mut std::ffi::c_char {
    let fuente = puntero_a_texto(fuente);
    let raiz = puntero_a_texto(raiz);
    let raiz = if raiz.is_empty() {
        ".".to_string()
    } else {
        raiz
    };
    codificar_resultado(ejecutar_fuente(&fuente, Path::new(&raiz)))
}

#[no_mangle]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub extern "C" fn forja_gui_rt_compilar_bytecode(
    fuente: *const std::ffi::c_char,
    raiz: *const std::ffi::c_char,
    largo: *mut usize,
) -> *mut u8 {
    if !largo.is_null() {
        unsafe { *largo = 0 };
    }
    let fuente = puntero_a_texto(fuente);
    let raiz = puntero_a_texto(raiz);
    let raiz = if raiz.is_empty() {
        ".".to_string()
    } else {
        raiz
    };
    let Ok((codigos, _contratos)) =
        forja::compilar_pipeline_completa_desde(&fuente, Path::new(&raiz))
    else {
        return std::ptr::null_mut();
    };
    let codigos = forja::bytecode::sanitizar_para_serializacion(&codigos);
    let datos = forja::bytecode::serializar_bytecode(&codigos);
    let mut boxed = datos.into_boxed_slice();
    let n = boxed.len();
    if !largo.is_null() {
        unsafe { *largo = n };
    }
    let ptr = boxed.as_mut_ptr();
    std::mem::forget(boxed);
    ptr
}

#[no_mangle]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub extern "C" fn forja_gui_rt_liberar_bytes(ptr: *mut u8, largo: usize) {
    if !ptr.is_null() && largo > 0 {
        unsafe {
            let _ = Vec::from_raw_parts(ptr, largo, largo);
        }
    }
}

#[no_mangle]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub extern "C" fn forja_gui_rt_ejecutar_bytecode(
    datos: *const u8,
    largo: usize,
) -> *mut std::ffi::c_char {
    if datos.is_null() || largo == 0 {
        return codificar_resultado(Err("bytecode vacío".into()));
    }
    let bytes = unsafe { std::slice::from_raw_parts(datos, largo) };
    let Some(codigos) = forja::bytecode::deserializar_bytecode(bytes) else {
        return codificar_resultado(Err("bytecode inválido o CRC incorrecto".into()));
    };
    codificar_resultado(ejecutar_bytecode_normal(codigos, Vec::new()))
}

// Exportaciones JNI: el version-script del cdylib sólo exporta símbolos Rust,
// así que estos wrappers exponen las funciones C de `ui_runtime.c`.
#[cfg(target_os = "android")]
mod jni_api {
    use std::ffi::c_void;
    extern "C" {
        fn forja_jni_version(env: *mut c_void, cls: *mut c_void) -> *mut c_void;
        fn forja_jni_ejecutar(
            env: *mut c_void,
            cls: *mut c_void,
            fuente: *mut c_void,
            raiz: *mut c_void,
        ) -> *mut c_void;
        fn forja_jni_compilar(
            env: *mut c_void,
            cls: *mut c_void,
            fuente: *mut c_void,
            raiz: *mut c_void,
        ) -> *mut c_void;
        fn forja_jni_ejecutar_bytecode(
            env: *mut c_void,
            cls: *mut c_void,
            datos: *mut c_void,
        ) -> *mut c_void;
    }

    #[no_mangle]
    pub extern "C" fn Java_com_forja_ForjaRuntime_nativeVersion(
        env: *mut c_void,
        cls: *mut c_void,
    ) -> *mut c_void {
        unsafe { forja_jni_version(env, cls) }
    }

    #[no_mangle]
    pub extern "C" fn Java_com_forja_ForjaRuntime_nativeEjecutar(
        env: *mut c_void,
        cls: *mut c_void,
        fuente: *mut c_void,
        raiz: *mut c_void,
    ) -> *mut c_void {
        unsafe { forja_jni_ejecutar(env, cls, fuente, raiz) }
    }

    #[no_mangle]
    pub extern "C" fn Java_com_forja_ForjaRuntime_nativeCompilarABytecode(
        env: *mut c_void,
        cls: *mut c_void,
        fuente: *mut c_void,
        raiz: *mut c_void,
    ) -> *mut c_void {
        unsafe { forja_jni_compilar(env, cls, fuente, raiz) }
    }

    #[no_mangle]
    pub extern "C" fn Java_com_forja_ForjaRuntime_nativeEjecutarBytecode(
        env: *mut c_void,
        cls: *mut c_void,
        datos: *mut c_void,
    ) -> *mut c_void {
        unsafe { forja_jni_ejecutar_bytecode(env, cls, datos) }
    }

    extern "C" {
        fn forja_jni_bombear_nativo();
        fn forja_jni_nuevo_string(env: *mut c_void, s: *const std::ffi::c_char) -> *mut c_void;
        fn forja_gui_rt_liberar_texto(p: *mut std::ffi::c_char);
        fn forja_jni_crear_sesion(env: *mut c_void) -> i64;
        fn forja_jni_destruir_sesion(h: i64);
        fn forja_jni_reset_sesion(h: i64);
        fn forja_jni_set_input_callback(env: *mut c_void, obj: *mut c_void);
        fn forja_jni_set_output_callback(env: *mut c_void, obj: *mut c_void);
        fn forja_jni_ejecutar_sesion(
            env: *mut c_void,
            h: i64,
            fuente: *mut c_void,
            raiz: *mut c_void,
        ) -> *mut std::ffi::c_char;
        fn forja_jni_evaluar_sesion(
            env: *mut c_void,
            h: i64,
            expr: *mut c_void,
        ) -> *mut std::ffi::c_char;
        fn forja_jni_compilar_sesion(
            env: *mut c_void,
            h: i64,
            fuente: *mut c_void,
            raiz: *mut c_void,
        ) -> *mut c_void;
        fn forja_jni_ejecutar_bytecode_sesion(
            env: *mut c_void,
            h: i64,
            datos: *mut c_void,
        ) -> *mut std::ffi::c_char;
    }

    fn cstring_a_jstring(env: *mut c_void, p: *mut std::ffi::c_char) -> *mut c_void {
        if p.is_null() {
            return unsafe { forja_jni_nuevo_string(env, std::ptr::null()) };
        }
        let js = unsafe { forja_jni_nuevo_string(env, p) };
        unsafe { forja_gui_rt_liberar_texto(p) };
        js
    }

    #[no_mangle]
    pub extern "C" fn Java_com_forja_ForjaRuntime_nativeSetInputCallback(
        env: *mut c_void,
        _cls: *mut c_void,
        supplier: *mut c_void,
    ) {
        unsafe { forja_jni_set_input_callback(env, supplier) };
    }

    #[no_mangle]
    pub extern "C" fn Java_com_forja_ForjaRuntime_nativeSetOutputCallback(
        env: *mut c_void,
        _cls: *mut c_void,
        consumer: *mut c_void,
    ) {
        unsafe { forja_jni_set_output_callback(env, consumer) };
    }

    #[no_mangle]
    pub extern "C" fn Java_com_forja_ForjaRuntime_nativeCrearSession(
        env: *mut c_void,
        _cls: *mut c_void,
        _max_inst: i64,
    ) -> i64 {
        unsafe { forja_jni_crear_sesion(env) }
    }

    #[no_mangle]
    pub extern "C" fn Java_com_forja_ForjaRuntime_nativeDestruirSession(
        _env: *mut c_void,
        _cls: *mut c_void,
        h: i64,
    ) {
        unsafe { forja_jni_destruir_sesion(h) };
    }

    #[no_mangle]
    pub extern "C" fn Java_com_forja_ForjaRuntime_nativeResetSession(
        _env: *mut c_void,
        _cls: *mut c_void,
        h: i64,
    ) {
        unsafe { forja_jni_reset_sesion(h) };
    }

    #[no_mangle]
    pub extern "C" fn Java_com_forja_ForjaRuntime_nativeEjecutarSesion(
        env: *mut c_void,
        _cls: *mut c_void,
        h: i64,
        fuente: *mut c_void,
        raiz: *mut c_void,
    ) -> *mut c_void {
        let p = unsafe { forja_jni_ejecutar_sesion(env, h, fuente, raiz) };
        cstring_a_jstring(env, p)
    }

    #[no_mangle]
    pub extern "C" fn Java_com_forja_ForjaRuntime_nativeEvaluarSesion(
        env: *mut c_void,
        _cls: *mut c_void,
        h: i64,
        expr: *mut c_void,
    ) -> *mut c_void {
        let p = unsafe { forja_jni_evaluar_sesion(env, h, expr) };
        cstring_a_jstring(env, p)
    }

    #[no_mangle]
    pub extern "C" fn Java_com_forja_ForjaRuntime_nativeCompilarSesion(
        env: *mut c_void,
        _cls: *mut c_void,
        h: i64,
        fuente: *mut c_void,
        raiz: *mut c_void,
    ) -> *mut c_void {
        unsafe { forja_jni_compilar_sesion(env, h, fuente, raiz) }
    }

    #[no_mangle]
    pub extern "C" fn Java_com_forja_ForjaRuntime_nativeEjecutarBytecodeSesion(
        env: *mut c_void,
        _cls: *mut c_void,
        h: i64,
        datos: *mut c_void,
    ) -> *mut c_void {
        let p = unsafe { forja_jni_ejecutar_bytecode_sesion(env, h, datos) };
        cstring_a_jstring(env, p)
    }

    #[no_mangle]
    pub extern "C" fn Java_com_forja_gui_ForjaPuente_bombearNativo(
        _env: *mut c_void,
        _cls: *mut c_void,
    ) {
        unsafe { forja_jni_bombear_nativo() };
    }
}

// ── Sesiones persistentes + callbacks para la API Java ────────────────────

/// Extrae las declaraciones de nivel superior (funciones, clases, variables,
/// imports, etc.) de un fuente, ignorando sentencias ejecutables. Se usa como
/// contexto acumulado de una sesión persistente.
fn extraer_declaraciones(fuente: &str) -> String {
    use forja::token::TokenTipo;
    let mut lexer = forja::lexer::Lexer::nuevo(fuente);
    let Ok(tokens) = lexer.tokenize() else {
        return String::new();
    };
    let inicia = |t: &TokenTipo| {
        matches!(
            t,
            TokenTipo::Funcion
                | TokenTipo::Clase
                | TokenTipo::Rasgo
                | TokenTipo::Implementa
                | TokenTipo::Importar
                | TokenTipo::Variable
                | TokenTipo::Constante
                | TokenTipo::Tipo
                | TokenTipo::Externo
        )
    };
    let bloque = |t: &TokenTipo| {
        matches!(
            t,
            TokenTipo::Funcion
                | TokenTipo::Clase
                | TokenTipo::Rasgo
                | TokenTipo::Implementa
                | TokenTipo::Tipo
        )
    };
    let continua = |t: &TokenTipo| {
        matches!(
            t,
            TokenTipo::Coma
                | TokenTipo::Mas
                | TokenTipo::Menos
                | TokenTipo::Por
                | TokenTipo::Dividido
                | TokenTipo::Igual
                | TokenTipo::DosPuntos
                | TokenTipo::Amp
                | TokenTipo::Pipe
                | TokenTipo::Y
                | TokenTipo::O
                | TokenTipo::Interrogacion
                | TokenTipo::Punto
        )
    };
    let mut salida = String::new();
    let mut i = 0usize;
    let mut llaves: i32 = 0;
    while i < tokens.len() {
        let tok = &tokens[i];
        if llaves == 0 && inicia(&tok.tipo) {
            let Some(span0) = tok.span else {
                i += 1;
                continue;
            };
            let inicio = span0.inicio as usize;
            let mut fin = span0.fin as usize;
            let mut j = i;
            if bloque(&tok.tipo) {
                let mut depth = 0i32;
                let mut visto_llave = false;
                let mut par = 0i32;
                while j < tokens.len() {
                    let t = &tokens[j];
                    match t.tipo {
                        TokenTipo::LlaveAbrir => {
                            depth += 1;
                            visto_llave = true;
                        }
                        TokenTipo::ParenAbrir | TokenTipo::CorcheteAbrir => par += 1,
                        TokenTipo::ParenCerrar | TokenTipo::CorcheteCerrar => par -= 1,
                        TokenTipo::LlaveCerrar => {
                            depth -= 1;
                            if visto_llave && depth == 0 {
                                if let Some(sp) = t.span {
                                    fin = sp.fin as usize;
                                }
                                j += 1;
                                break;
                            }
                        }
                        TokenTipo::PuntoComa if !visto_llave && par <= 0 => {
                            if let Some(sp) = t.span {
                                fin = sp.fin as usize;
                            }
                            j += 1;
                            break;
                        }
                        TokenTipo::EOF => break,
                        _ => {}
                    }
                    if !visto_llave && par <= 0 && j > i && t.linea > tokens[j - 1].linea {
                        break;
                    }
                    if let Some(sp) = t.span {
                        fin = sp.fin as usize;
                    }
                    j += 1;
                }
            } else {
                let mut par = 0i32;
                while j < tokens.len() {
                    let t = &tokens[j];
                    match t.tipo {
                        TokenTipo::ParenAbrir
                        | TokenTipo::CorcheteAbrir
                        | TokenTipo::LlaveAbrir => par += 1,
                        TokenTipo::ParenCerrar
                        | TokenTipo::CorcheteCerrar
                        | TokenTipo::LlaveCerrar => {
                            if par > 0 {
                                par -= 1;
                            }
                        }
                        TokenTipo::PuntoComa if par <= 0 => {
                            if let Some(sp) = t.span {
                                fin = sp.fin as usize;
                            }
                            j += 1;
                            break;
                        }
                        TokenTipo::EOF => break,
                        _ => {}
                    }
                    if j > i
                        && par <= 0
                        && t.linea > tokens[j - 1].linea
                        && !continua(&tokens[j - 1].tipo)
                    {
                        break;
                    }
                    if let Some(sp) = t.span {
                        fin = sp.fin as usize;
                    }
                    j += 1;
                }
            }
            if fin > inicio && fin <= fuente.len() {
                salida.push_str(&fuente[inicio..fin]);
                salida.push('\n');
            }
            i = j.max(i + 1);
        } else {
            match tok.tipo {
                TokenTipo::LlaveAbrir => llaves += 1,
                TokenTipo::LlaveCerrar => llaves -= 1,
                _ => {}
            }
            i += 1;
        }
    }
    salida
}

/// Sesión con VM persistente: conserva globales (valores y heaps) entre
/// ejecuciones; para compilar el código nuevo acumula sólo las declaraciones
/// anteriores como contexto.
pub struct SesionForja {
    vm: forja::vm_fast::ForjaFast,
    contexto: String,
}

impl Default for SesionForja {
    fn default() -> Self {
        Self::nueva()
    }
}

impl SesionForja {
    pub fn nueva() -> Self {
        let mut vm = ui_ffi::nuevo_vm();
        vm.verificar_contratos = true;
        #[cfg(target_pointer_width = "64")]
        vm.fijar_max_inst(10_000_000_000);
        #[cfg(not(target_pointer_width = "64"))]
        vm.fijar_max_inst(2_000_000_000);
        Self {
            vm,
            contexto: String::new(),
        }
    }

    fn ejecutar_interno(
        &mut self,
        fuente: &str,
        raiz: &str,
        emitir_salida: bool,
    ) -> Result<Vec<String>, String> {
        let base = if raiz.is_empty() { "." } else { raiz };
        let completo = if self.contexto.is_empty() {
            fuente.to_string()
        } else {
            format!("{}\n{}", self.contexto, fuente)
        };
        let (bytecode, contratos) =
            forja::compilar_pipeline_completa_desde_sin_poda(&completo, Path::new(base))?;
        self.vm.contratos = contratos;
        self.vm.reiniciar_ejecucion();
        self.vm.cargar_bytecode(bytecode);
        let res = self.vm.ejecutar();
        let salida = {
            let mut g = match self.vm.salida.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            std::mem::take(&mut *g)
        };
        if emitir_salida {
            #[cfg(target_os = "android")]
            for linea in &salida {
                if let Ok(c) = std::ffi::CString::new(linea.as_str()) {
                    extern "C" {
                        fn forja_jni_emitir_salida(linea: *const std::ffi::c_char);
                    }
                    unsafe { forja_jni_emitir_salida(c.as_ptr()) };
                }
            }
        }
        if let Err(e) = res {
            return Err(format!("{e}"));
        }
        let decls = extraer_declaraciones(fuente);
        if !decls.trim().is_empty() {
            self.contexto.push('\n');
            self.contexto.push_str(&decls);
        }
        Ok(salida)
    }

    pub fn ejecutar(&mut self, fuente: &str, raiz: &str) -> Result<Vec<String>, String> {
        self.ejecutar_interno(fuente, raiz, true)
    }

    pub fn evaluar(&mut self, expresion: &str) -> Result<String, String> {
        let sonda = format!("escribir(a_texto({expresion}))");
        let salida = self.ejecutar_interno(&sonda, "", false)?;
        Ok(salida.last().cloned().unwrap_or_default())
    }

    pub fn compilar_bytecode(&self, fuente: &str, raiz: &str) -> Option<Vec<u8>> {
        let base = if raiz.is_empty() { "." } else { raiz };
        let completo = if self.contexto.is_empty() {
            fuente.to_string()
        } else {
            format!("{}\n{}", self.contexto, fuente)
        };
        let (codigos, _) =
            forja::compilar_pipeline_completa_desde_sin_poda(&completo, Path::new(base)).ok()?;
        let codigos = forja::bytecode::sanitizar_para_serializacion(&codigos);
        Some(forja::bytecode::serializar_bytecode(&codigos))
    }

    pub fn ejecutar_bytecode(&mut self, bytes: &[u8]) -> Result<Vec<String>, String> {
        let Some(codigos) = forja::bytecode::deserializar_bytecode(bytes) else {
            return Err("bytecode inválido o CRC incorrecto".into());
        };
        self.vm.contratos = Vec::new();
        self.vm.reiniciar_ejecucion();
        self.vm.cargar_bytecode(codigos);
        let res = self.vm.ejecutar();
        let salida = {
            let mut g = match self.vm.salida.lock() {
                Ok(g) => g,
                Err(p) => p.into_inner(),
            };
            std::mem::take(&mut *g)
        };
        if let Err(e) = res {
            return Err(format!("{e}"));
        }
        Ok(salida)
    }

    pub fn reiniciar(&mut self) {
        self.contexto.clear();
        self.vm = ui_ffi::nuevo_vm();
        self.vm.verificar_contratos = true;
        #[cfg(target_pointer_width = "64")]
        self.vm.fijar_max_inst(10_000_000_000);
        #[cfg(not(target_pointer_width = "64"))]
        self.vm.fijar_max_inst(2_000_000_000);
    }
}

fn sesion_mut<'a>(ptr: *mut std::ffi::c_void) -> Option<&'a mut SesionForja> {
    if ptr.is_null() {
        None
    } else {
        Some(unsafe { &mut *(ptr as *mut SesionForja) })
    }
}

#[no_mangle]
pub extern "C" fn forja_gui_rt_sesion_crear() -> *mut std::ffi::c_void {
    Box::into_raw(Box::new(SesionForja::nueva())) as *mut std::ffi::c_void
}

#[no_mangle]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub extern "C" fn forja_gui_rt_sesion_destruir(ptr: *mut std::ffi::c_void) {
    if !ptr.is_null() {
        unsafe {
            drop(Box::from_raw(ptr as *mut SesionForja));
        }
    }
}

#[no_mangle]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub extern "C" fn forja_gui_rt_sesion_reset(ptr: *mut std::ffi::c_void) {
    if let Some(s) = sesion_mut(ptr) {
        s.reiniciar();
    }
}

#[no_mangle]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub extern "C" fn forja_gui_rt_sesion_ejecutar(
    ptr: *mut std::ffi::c_void,
    fuente: *const std::ffi::c_char,
    raiz: *const std::ffi::c_char,
) -> *mut std::ffi::c_char {
    let Some(s) = sesion_mut(ptr) else {
        return texto_a_puntero("ERR\nsesión inválida".into());
    };
    let fuente = puntero_a_texto(fuente);
    let raiz = puntero_a_texto(raiz);
    codificar_resultado(s.ejecutar(&fuente, &raiz))
}

#[no_mangle]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub extern "C" fn forja_gui_rt_sesion_evaluar(
    ptr: *mut std::ffi::c_void,
    expr: *const std::ffi::c_char,
) -> *mut std::ffi::c_char {
    let Some(s) = sesion_mut(ptr) else {
        return texto_a_puntero("ERR\nsesión inválida".into());
    };
    let expr = puntero_a_texto(expr);
    codificar_resultado(s.evaluar(&expr).map(|v| vec![v]))
}

#[no_mangle]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub extern "C" fn forja_gui_rt_sesion_compilar(
    ptr: *mut std::ffi::c_void,
    fuente: *const std::ffi::c_char,
    raiz: *const std::ffi::c_char,
    largo: *mut usize,
) -> *mut u8 {
    if !largo.is_null() {
        unsafe { *largo = 0 };
    }
    let Some(s) = sesion_mut(ptr) else {
        return std::ptr::null_mut();
    };
    let fuente = puntero_a_texto(fuente);
    let raiz = puntero_a_texto(raiz);
    let Some(datos) = s.compilar_bytecode(&fuente, &raiz) else {
        return std::ptr::null_mut();
    };
    let mut boxed = datos.into_boxed_slice();
    let n = boxed.len();
    if !largo.is_null() {
        unsafe { *largo = n };
    }
    let p = boxed.as_mut_ptr();
    std::mem::forget(boxed);
    p
}

#[no_mangle]
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub extern "C" fn forja_gui_rt_sesion_ejecutar_bytecode(
    ptr: *mut std::ffi::c_void,
    datos: *const u8,
    largo: usize,
) -> *mut std::ffi::c_char {
    let Some(s) = sesion_mut(ptr) else {
        return texto_a_puntero("ERR\nsesión inválida".into());
    };
    if datos.is_null() || largo == 0 {
        return texto_a_puntero("ERR\nbytecode vacío".into());
    }
    let bytes = unsafe { std::slice::from_raw_parts(datos, largo) };
    codificar_resultado(s.ejecutar_bytecode(bytes))
}

/// Instala/quita el proveedor de `leer()` conectado al `Supplier<String>` de
/// Java (Android).
pub fn configurar_entrada_externa(activa: bool) {
    #[cfg(target_os = "android")]
    {
        if activa {
            forja::vm_entrada::fijar_proveedor(Some(Box::new(|| {
                extern "C" {
                    fn forja_jni_leer_entrada() -> *mut std::ffi::c_char;
                    fn forja_android_liberar_cadena(p: *mut std::ffi::c_char);
                }
                let p = unsafe { forja_jni_leer_entrada() };
                if p.is_null() {
                    return None;
                }
                let s = unsafe { std::ffi::CStr::from_ptr(p) }
                    .to_string_lossy()
                    .into_owned();
                unsafe { forja_android_liberar_cadena(p) };
                Some(s)
            })));
        } else {
            forja::vm_entrada::fijar_proveedor(None);
        }
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = activa;
        forja::vm_entrada::fijar_proveedor(None);
    }
}

#[no_mangle]
pub extern "C" fn forja_gui_rt_configurar_entrada(activa: i32) {
    configurar_entrada_externa(activa != 0);
}
