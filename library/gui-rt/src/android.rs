//! Primitivas nativas de `std/android` (`_android_*`) para la VM de `forja-gui-rt`.
//!
//! En Android delegan en el puente C/JNI de `c/ui_runtime.c`; fuera de Android
//! mantienen un comportamiento mínimo (sin fallar) para que un programa que
//! importe `std/android` también compile/pruebe en escritorio.

use forja::native_registry::NativoRegistro;
use forja::vm_fast::{ErrFast, ValorFast};
use forja::Anfitrion;
#[cfg(target_os = "android")]
use std::ffi::{c_char, c_int, c_long, CString};
#[cfg(not(target_os = "android"))]
use std::io::Write;

#[cfg(target_os = "android")]
fn cstring(s: &str) -> CString {
    CString::new(s).unwrap_or_else(|e| {
        let mut b = e.into_vec();
        if let Some(p) = b.iter().position(|x| *x == 0) {
            b.truncate(p);
        }
        CString::new(b).unwrap_or_default()
    })
}

fn arg(args: &[ValorFast], i: usize) -> Option<ValorFast> {
    args.get(i).copied()
}

fn texto(vm: &dyn Anfitrion, v: Option<ValorFast>) -> String {
    match v {
        Some(x) if x.es_texto() => vm.obtener_texto(x.indice_texto()).to_string(),
        Some(x) if x.es_nulo() => String::new(),
        _ => String::new(),
    }
}

fn entero(v: Option<ValorFast>, defecto: i64) -> i64 {
    match v {
        Some(x) if x.es_entero() => x.a_entero(),
        Some(x) if x.es_flotante() => x.a_flotante() as i64,
        Some(x) if x.es_booleano() => x.a_booleano() as i64,
        _ => defecto,
    }
}

fn booleano(v: Option<ValorFast>, defecto: bool) -> bool {
    match v {
        Some(x) if x.es_booleano() => x.a_booleano(),
        Some(x) if x.es_entero() => x.a_entero() != 0,
        _ => defecto,
    }
}

fn texto_val(vm: &mut dyn Anfitrion, s: &str) -> ValorFast {
    let idx = vm.reservar_texto(std::sync::Arc::from(s));
    ValorFast::texto(idx)
}

fn arreglo_dec(vm: &mut dyn Anfitrion, vals: &[f64]) -> ValorFast {
    let items = vals.iter().map(|x| ValorFast::flotante(*x)).collect();
    ValorFast::arreglo(vm.reservar_arr(items))
}

// ── puente C (sólo Android) ─────────────────────────────────────────────
#[cfg(target_os = "android")]
mod puente {
    use super::*;
    extern "C" {
        pub fn forja_android_toast(mensaje: *const c_char, largo: c_int);
        pub fn forja_android_vibrar(ms: c_long);
        pub fn forja_android_orientacion(modo: *const c_char);
        pub fn forja_android_mantener_pantalla(activo: c_int);
        pub fn forja_android_compartir_texto(texto: *const c_char);
        pub fn forja_android_abrir_url(url: *const c_char);
        pub fn forja_android_clipboard_copiar(texto: *const c_char);
        pub fn forja_android_clipboard_pegar() -> *mut c_char;
        pub fn forja_android_notif_canal(
            id: *const c_char,
            nombre: *const c_char,
            importancia: *const c_char,
        );
        pub fn forja_android_notif_enviar(
            id: c_int,
            canal: *const c_char,
            titulo: *const c_char,
            mensaje: *const c_char,
        );
        pub fn forja_android_notif_cancelar(id: c_int);
        pub fn forja_android_permiso_verificar(permiso: *const c_char) -> c_int;
        pub fn forja_android_permiso_solicitar(permiso: *const c_char);
        pub fn forja_android_guardar_seguro(clave: *const c_char, secreto: *const c_char);
        pub fn forja_android_leer_seguro(clave: *const c_char) -> *mut c_char;
        pub fn forja_android_sensores(tipo: *const c_char, out: *mut f64) -> c_int;
        pub fn forja_android_ubicacion(out: *mut f64) -> c_int;
        pub fn forja_android_biometria(titulo: *const c_char) -> c_int;
        pub fn forja_android_camara_foto() -> *mut c_char;
        pub fn forja_android_camara_qr() -> *mut c_char;
        pub fn forja_android_elegir_carpeta() -> *mut c_char;
        pub fn forja_android_carpeta_listar(carpeta: *const c_char) -> *mut c_char;
        pub fn forja_android_carpeta_ruta(carpeta: *const c_char) -> *mut c_char;
        pub fn forja_android_carpeta_leer(
            carpeta: *const c_char,
            archivo: *const c_char,
        ) -> *mut c_char;
        pub fn forja_android_carpeta_escribir(
            carpeta: *const c_char,
            archivo: *const c_char,
            contenido: *const c_char,
        ) -> *mut c_char;
        pub fn forja_android_carpeta_renombrar(
            carpeta: *const c_char,
            viejo: *const c_char,
            nuevo: *const c_char,
        ) -> *mut c_char;
    }
    extern "C" {
        #[link_name = "free"]
        pub fn liberar_libc(p: *mut std::ffi::c_void);
    }
}

fn ruta_almacen() -> std::path::PathBuf {
    #[cfg(target_os = "android")]
    let base = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
    #[cfg(not(target_os = "android"))]
    let base = std::env::temp_dir().join("forja-android-almacen");
    let directorio = base.join(".forja_almacen");
    let _ = std::fs::create_dir_all(&directorio);
    directorio
}

fn nombre_clave(clave: &str) -> String {
    let mut out = String::new();
    for b in clave.as_bytes() {
        out.push_str(&format!("{:02x}", b));
    }
    if out.is_empty() {
        out.push_str("vacia");
    }
    out
}

fn almacen_guardar(clave: &str, valor: &str) -> bool {
    let ruta = ruta_almacen().join(nombre_clave(clave));
    std::fs::write(ruta, valor.as_bytes()).is_ok()
}

fn almacen_leer(clave: &str) -> Option<String> {
    let ruta = ruta_almacen().join(nombre_clave(clave));
    std::fs::read_to_string(ruta).ok()
}

fn almacen_eliminar(clave: &str) {
    let _ = std::fs::remove_file(ruta_almacen().join(nombre_clave(clave)));
}

// XOR simple para no guardar texto plano en `guardar_seguro`; no es Keystore.
// shortcut: sustituir por Android KeyStore cuando se requiera seguridad real.
#[cfg(not(target_os = "android"))]
fn xor_datos(datos: &[u8]) -> Vec<u8> {
    const CLAVE: &[u8] = b"forja-android-seguro-v1";
    datos
        .iter()
        .enumerate()
        .map(|(i, b)| b ^ CLAVE[i % CLAVE.len()])
        .collect()
}

#[cfg(not(target_os = "android"))]
fn a_hex(datos: &[u8]) -> String {
    let mut s = String::with_capacity(datos.len() * 2);
    for b in datos {
        s.push_str(&format!("{:02x}", b));
    }
    s
}

#[cfg(not(target_os = "android"))]
fn de_hex(texto: &str) -> Option<Vec<u8>> {
    if !texto.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(texto.len() / 2);
    let bytes = texto.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let par = std::str::from_utf8(&bytes[i..i + 2]).ok()?;
        out.push(u8::from_str_radix(par, 16).ok()?);
        i += 2;
    }
    Some(out)
}

// ── nativas ─────────────────────────────────────────────────────────────

fn android_toast(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let mensaje = texto(vm, arg(args, 0));
    let largo = booleano(arg(args, 1), false);
    #[cfg(target_os = "android")]
    unsafe {
        let c = cstring(&mensaje);
        puente::forja_android_toast(c.as_ptr(), largo as c_int);
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (mensaje, largo);
    }
    Ok(ValorFast::nulo())
}

fn android_vibrar(_vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let ms = entero(arg(args, 0), 100);
    #[cfg(target_os = "android")]
    unsafe {
        puente::forja_android_vibrar(ms as c_long);
    }
    #[cfg(not(target_os = "android"))]
    let _ = ms;
    Ok(ValorFast::nulo())
}

fn android_efecto_haptico(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    let tipo = texto(vm, arg(args, 0));
    let ms = match tipo.as_str() {
        "doble_clic" | "seleccion" | "selección" => 30,
        "error" => 120,
        "exito" | "éxito" => 50,
        _ => 15,
    };
    #[cfg(target_os = "android")]
    unsafe {
        puente::forja_android_vibrar(ms);
    }
    #[cfg(not(target_os = "android"))]
    let _ = ms;
    Ok(ValorFast::nulo())
}

fn android_pantalla_encendida(
    _vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    let activo = booleano(arg(args, 0), true);
    #[cfg(target_os = "android")]
    unsafe {
        puente::forja_android_mantener_pantalla(activo as c_int);
    }
    #[cfg(not(target_os = "android"))]
    let _ = activo;
    Ok(ValorFast::nulo())
}

fn android_pantalla_orientacion(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    let modo = texto(vm, arg(args, 0));
    let modo = if modo.is_empty() {
        "auto".to_string()
    } else {
        modo
    };
    #[cfg(target_os = "android")]
    unsafe {
        let c = cstring(&modo);
        puente::forja_android_orientacion(c.as_ptr());
    }
    #[cfg(not(target_os = "android"))]
    let _ = modo;
    Ok(ValorFast::nulo())
}

fn android_notif_canal_crear(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    let id = texto(vm, arg(args, 0));
    let nombre = texto(vm, arg(args, 1));
    let imp = texto(vm, arg(args, 2));
    #[cfg(target_os = "android")]
    unsafe {
        let ci = cstring(&id);
        let cn = cstring(&nombre);
        let cp = cstring(&imp);
        puente::forja_android_notif_canal(ci.as_ptr(), cn.as_ptr(), cp.as_ptr());
    }
    #[cfg(not(target_os = "android"))]
    let _ = (id, nombre, imp);
    Ok(ValorFast::nulo())
}

fn android_notificacion(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let id = entero(arg(args, 0), 1);
    let canal = texto(vm, arg(args, 1));
    let titulo = texto(vm, arg(args, 2));
    let mensaje = texto(vm, arg(args, 3));
    #[cfg(target_os = "android")]
    unsafe {
        let cc = cstring(&canal);
        let ct = cstring(&titulo);
        let cm = cstring(&mensaje);
        puente::forja_android_notif_enviar(id as c_int, cc.as_ptr(), ct.as_ptr(), cm.as_ptr());
    }
    #[cfg(not(target_os = "android"))]
    let _ = (id, canal, titulo, mensaje);
    Ok(ValorFast::nulo())
}

fn android_notificacion_cancelar(
    _vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    let id = entero(arg(args, 0), 0);
    #[cfg(target_os = "android")]
    unsafe {
        puente::forja_android_notif_cancelar(id as c_int);
    }
    #[cfg(not(target_os = "android"))]
    let _ = id;
    Ok(ValorFast::nulo())
}

fn android_almacenamiento_guardar(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    let clave = texto(vm, arg(args, 0));
    let valor = texto(vm, arg(args, 1));
    almacen_guardar(&clave, &valor);
    Ok(ValorFast::nulo())
}

fn android_almacenamiento_leer(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    let clave = texto(vm, arg(args, 0));
    let defecto = texto(vm, arg(args, 1));
    let v = almacen_leer(&clave).unwrap_or(defecto);
    Ok(texto_val(vm, &v))
}

fn android_almacenamiento_eliminar(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    let clave = texto(vm, arg(args, 0));
    almacen_eliminar(&clave);
    Ok(ValorFast::nulo())
}

fn android_guardar_seguro(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    let clave = texto(vm, arg(args, 0));
    let secreto = texto(vm, arg(args, 1));
    #[cfg(target_os = "android")]
    unsafe {
        let ck = cstring(&clave);
        let cs = cstring(&secreto);
        puente::forja_android_guardar_seguro(ck.as_ptr(), cs.as_ptr());
    }
    #[cfg(not(target_os = "android"))]
    {
        let cifrado = a_hex(&xor_datos(secreto.as_bytes()));
        almacen_guardar(&format!("seguro_{}", clave), &cifrado);
    }
    Ok(ValorFast::nulo())
}

fn android_leer_seguro(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let clave = texto(vm, arg(args, 0));
    #[cfg(target_os = "android")]
    let texto = unsafe {
        let ck = cstring(&clave);
        let p = puente::forja_android_leer_seguro(ck.as_ptr());
        if p.is_null() {
            String::new()
        } else {
            let s = std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned();
            puente::liberar_libc(p as *mut std::ffi::c_void);
            s
        }
    };
    #[cfg(not(target_os = "android"))]
    let texto = {
        let leido = almacen_leer(&format!("seguro_{}", clave)).unwrap_or_default();
        de_hex(&leido)
            .map(|b| xor_datos(&b))
            .and_then(|b| String::from_utf8(b).ok())
            .unwrap_or_default()
    };
    Ok(texto_val(vm, &texto))
}

fn android_ubicacion_actual(
    vm: &mut dyn Anfitrion,
    _args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    #[cfg(target_os = "android")]
    let vals = unsafe {
        let mut out = [0.0f64; 4];
        if puente::forja_android_ubicacion(out.as_mut_ptr()) != 0 {
            out
        } else {
            [0.0, 0.0, 0.0, 10.0]
        }
    };
    #[cfg(not(target_os = "android"))]
    let vals = [0.0, 0.0, 0.0, 10.0];
    Ok(arreglo_dec(vm, &vals))
}

fn leer_sysfs(ruta: &str) -> Option<String> {
    std::fs::read_to_string(ruta)
        .ok()
        .map(|s| s.trim().to_string())
}

fn android_bateria_nivel(_vm: &mut dyn Anfitrion, _: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let nivel = ["/sys/class/power_supply/battery/capacity"]
        .iter()
        .find_map(|r| leer_sysfs(r))
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(100)
        .clamp(0, 100);
    Ok(ValorFast::entero(nivel))
}

fn android_bateria_cargando(_: &mut dyn Anfitrion, _: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let cargando = leer_sysfs("/sys/class/power_supply/battery/status")
        .map(|s| s.eq_ignore_ascii_case("charging") || s.eq_ignore_ascii_case("full"))
        .unwrap_or(false);
    Ok(ValorFast::booleano(cargando))
}

fn leer_sensor(
    vm: &mut dyn Anfitrion,
    tipo: &str,
    defecto: [f64; 3],
) -> Result<ValorFast, ErrFast> {
    #[cfg(target_os = "android")]
    let vals = unsafe {
        let ct = cstring(tipo);
        let mut out = [0.0f64; 3];
        if puente::forja_android_sensores(ct.as_ptr(), out.as_mut_ptr()) != 0 {
            out
        } else {
            defecto
        }
    };
    #[cfg(not(target_os = "android"))]
    let vals = {
        let _ = (tipo, defecto);
        defecto
    };
    Ok(arreglo_dec(vm, &vals))
}

fn android_sensor_acelerometro(
    vm: &mut dyn Anfitrion,
    _: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    leer_sensor(vm, "acelerometro", [0.0, 9.81, 0.0])
}

fn android_sensor_giroscopio(
    vm: &mut dyn Anfitrion,
    _: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    leer_sensor(vm, "giroscopio", [0.0, 0.0, 0.0])
}

fn android_camara_tomar_foto(
    vm: &mut dyn Anfitrion,
    _: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    #[cfg(target_os = "android")]
    let texto = unsafe {
        let p = puente::forja_android_camara_foto();
        if p.is_null() {
            String::new()
        } else {
            let s = std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned();
            puente::liberar_libc(p as *mut std::ffi::c_void);
            s
        }
    };
    #[cfg(not(target_os = "android"))]
    let texto = String::new();
    Ok(texto_val(vm, &texto))
}

fn android_camara_escanear_qr(
    vm: &mut dyn Anfitrion,
    _: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    #[cfg(target_os = "android")]
    let texto = unsafe {
        let p = puente::forja_android_camara_qr();
        if p.is_null() {
            String::new()
        } else {
            let s = std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned();
            puente::liberar_libc(p as *mut std::ffi::c_void);
            s
        }
    };
    #[cfg(not(target_os = "android"))]
    let texto = String::new();
    Ok(texto_val(vm, &texto))
}

fn android_permiso_verificar(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    let permiso = texto(vm, arg(args, 0));
    #[cfg(target_os = "android")]
    let es_valido = unsafe {
        let c = cstring(&permiso);
        puente::forja_android_permiso_verificar(c.as_ptr()) != 0
    };
    #[cfg(not(target_os = "android"))]
    let es_valido = {
        let _ = permiso;
        true
    };
    Ok(ValorFast::booleano(es_valido))
}

fn android_permiso_solicitar(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    let permiso = texto(vm, arg(args, 0));
    #[cfg(target_os = "android")]
    unsafe {
        let c = cstring(&permiso);
        puente::forja_android_permiso_solicitar(c.as_ptr());
    }
    #[cfg(not(target_os = "android"))]
    let _ = permiso;
    Ok(ValorFast::nulo())
}

fn android_biometria_autenticar(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    let titulo = texto(vm, arg(args, 0));
    #[cfg(target_os = "android")]
    let es_valido = unsafe {
        let ct = cstring(&titulo);
        puente::forja_android_biometria(ct.as_ptr()) != 0
    };
    #[cfg(not(target_os = "android"))]
    let es_valido = {
        let _ = titulo;
        false
    };
    Ok(ValorFast::booleano(es_valido))
}

fn android_compartir_texto(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    let texto = texto(vm, arg(args, 0));
    #[cfg(target_os = "android")]
    unsafe {
        let c = cstring(&texto);
        puente::forja_android_compartir_texto(c.as_ptr());
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = writeln!(std::io::stderr(), "[android.compartir_texto] {texto}");
    }
    Ok(ValorFast::nulo())
}

fn android_abrir_url(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let url = texto(vm, arg(args, 0));
    #[cfg(target_os = "android")]
    unsafe {
        let c = cstring(&url);
        puente::forja_android_abrir_url(c.as_ptr());
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = writeln!(std::io::stderr(), "[android.abrir_url] {url}");
    }
    Ok(ValorFast::nulo())
}

fn android_clipboard_copiar(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    let texto = texto(vm, arg(args, 0));
    #[cfg(target_os = "android")]
    unsafe {
        let c = cstring(&texto);
        puente::forja_android_clipboard_copiar(c.as_ptr());
    }
    #[cfg(not(target_os = "android"))]
    let _ = texto;
    Ok(ValorFast::nulo())
}

fn android_clipboard_pegar(vm: &mut dyn Anfitrion, _: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    #[cfg(target_os = "android")]
    let texto = unsafe {
        let p = puente::forja_android_clipboard_pegar();
        if p.is_null() {
            String::new()
        } else {
            let s = std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned();
            puente::liberar_libc(p as *mut std::ffi::c_void);
            s
        }
    };
    #[cfg(not(target_os = "android"))]
    let texto = String::new();
    Ok(texto_val(vm, &texto))
}

fn sin_ansi(texto: &str) -> String {
    let mut out = String::new();
    let mut chars = texto.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for x in chars.by_ref() {
                    if ('@'..='~').contains(&x) {
                        break;
                    }
                }
            }
        } else {
            match c {
                '●' | '•' => out.push_str("* "),
                '—' | '–' => out.push('-'),
                '→' => out.push_str("->"),
                '…' => out.push_str("..."),
                '“' | '”' => out.push('"'),
                '‘' | '’' => out.push('\''),
                '✓' => out.push_str("[OK]"),
                '✗' | '✘' => out.push_str("[X]"),
                '×' => out.push('x'),
                '\t' => out.push_str("    "),
                _ => out.push(c),
            }
        }
    }
    out
}

static EJEC_ASYNC: std::sync::Mutex<(bool, String)> = std::sync::Mutex::new((false, String::new()));

fn android_ejecutar_codigo_async(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    let fuente = texto(vm, arg(args, 0));
    {
        let mut e = match EJEC_ASYNC.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        if e.0 {
            return Ok(ValorFast::nulo());
        }
        e.0 = true;
        e.1.clear();
    }
    std::thread::spawn(move || {
        let raiz = std::path::Path::new(".");
        let res = match crate::ejecutar_fuente_limite(&fuente, raiz, 2_000_000) {
            Ok(lineas) => {
                let mut out = String::from("OK");
                for l in lineas {
                    out.push('\n');
                    out.push_str(&sin_ansi(&l));
                }
                out
            }
            Err(e) => format!("ERR\n{}", sin_ansi(&e)),
        };
        let mut e = match EJEC_ASYNC.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        e.1 = res;
        e.0 = false;
    });
    Ok(ValorFast::nulo())
}

fn android_resultado_ejecucion(
    vm: &mut dyn Anfitrion,
    _: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    let listo = {
        let mut e = match EJEC_ASYNC.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        if e.0 || e.1.is_empty() {
            None
        } else {
            Some(std::mem::take(&mut e.1))
        }
    };
    match listo {
        Some(r) => Ok(texto_val(vm, &r)),
        None => Ok(ValorFast::nulo()),
    }
}

fn forja_compilar(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let fuente = texto(vm, arg(args, 0));
    let raiz = std::path::Path::new(".");
    match forja::compilar_pipeline_completa_desde(&fuente, raiz) {
        Ok((bytecode, _contratos)) => {
            let mensaje = format!("OK\n{} instrucciones", bytecode.len());
            Ok(texto_val(vm, &mensaje))
        }
        Err(e) => Ok(texto_val(vm, &format!("ERR\n{}", sin_ansi(&e)))),
    }
}

fn forja_ejecutar(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let fuente = texto(vm, arg(args, 0));
    let raiz = std::path::Path::new(".");
    match crate::ejecutar_fuente_limite(&fuente, raiz, 2_000_000) {
        Ok(lineas) => {
            let mut out = String::from("OK");
            for l in lineas {
                out.push('\n');
                out.push_str(&l);
            }
            Ok(texto_val(vm, &sin_ansi(&out)))
        }
        Err(e) => Ok(texto_val(vm, &format!("ERR\n{}", sin_ansi(&e)))),
    }
}

#[cfg(windows)]
mod picker_win {
    use std::ffi::c_void;
    #[repr(C)]
    struct DatosCarpeta {
        hwnd_owner: *mut c_void,
        raiz_lista: *const c_void,
        display_name: *mut u16,
        title: *const u16,
        flags: u32,
        callback: *const c_void,
        lparam: isize,
        image: i32,
    }
    #[link(name = "shell32")]
    extern "system" {
        fn SHBrowseForFolderW(bi: *mut DatosCarpeta) -> *mut c_void;
        fn SHGetPathFromIDListW(pidl: *const c_void, ruta: *mut u16) -> i32;
    }
    #[link(name = "ole32")]
    extern "system" {
        fn CoTaskMemFree(p: *mut c_void);
        fn CoInitializeEx(pv: *mut c_void, coinit: u32) -> i32;
    }
    pub fn elegir() -> String {
        unsafe {
            CoInitializeEx(std::ptr::null_mut(), 2);
            let titulo: Vec<u16> = "Elegir carpeta del proyecto\0".encode_utf16().collect();
            let mut display = [0u16; 260];
            let mut bi = DatosCarpeta {
                hwnd_owner: std::ptr::null_mut(),
                raiz_lista: std::ptr::null(),
                display_name: display.as_mut_ptr(),
                title: titulo.as_ptr(),
                flags: 0x0001 | 0x0040 | 0x0010,
                callback: std::ptr::null(),
                lparam: 0,
                image: 0,
            };
            let pidl = SHBrowseForFolderW(&mut bi);
            if pidl.is_null() {
                return String::new();
            }
            let mut ruta = [0u16; 1024];
            let valido = SHGetPathFromIDListW(pidl, ruta.as_mut_ptr()) != 0;
            CoTaskMemFree(pidl);
            if !valido {
                return String::new();
            }
            let longitud = ruta.iter().position(|&c| c == 0).unwrap_or(ruta.len());
            String::from_utf16_lossy(&ruta[..longitud])
        }
    }
}

#[cfg(not(windows))]
fn desktop_elegir_carpeta() -> String {
    std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_else(|_| ".".to_string())
}

fn android_elegir_carpeta(
    _vm: &mut dyn Anfitrion,
    _args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    let vm = _vm;
    #[cfg(target_os = "android")]
    let texto_r = unsafe {
        let p = puente::forja_android_elegir_carpeta();
        if p.is_null() {
            String::new()
        } else {
            let s = std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned();
            puente::liberar_libc(p as *mut std::ffi::c_void);
            s
        }
    };
    #[cfg(not(target_os = "android"))]
    let texto_r = {
        #[cfg(windows)]
        {
            picker_win::elegir()
        }
        #[cfg(not(windows))]
        {
            desktop_elegir_carpeta()
        }
    };
    Ok(texto_val(vm, &texto_r))
}

fn android_carpeta_listar(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    let carpeta = texto(vm, arg(args, 0));
    #[cfg(target_os = "android")]
    let out = unsafe {
        let c = cstring(&carpeta);
        let p = puente::forja_android_carpeta_listar(c.as_ptr());
        if p.is_null() {
            String::new()
        } else {
            let s = std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned();
            puente::liberar_libc(p as *mut std::ffi::c_void);
            s
        }
    };
    #[cfg(not(target_os = "android"))]
    let out = {
        let mut nombres: Vec<String> = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&carpeta) {
            for e in rd.flatten() {
                if let Ok(ft) = e.file_type() {
                    if ft.is_file() {
                        if let Some(n) = e.file_name().to_str() {
                            if n.ends_with(".fa") {
                                nombres.push(n.to_string());
                            }
                        }
                    }
                }
            }
        }
        nombres.sort();
        nombres.join("\n")
    };
    Ok(texto_val(vm, &out))
}

fn android_carpeta_ruta(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let carpeta = texto(vm, arg(args, 0));
    #[cfg(target_os = "android")]
    let out = unsafe {
        let c = cstring(&carpeta);
        let p = puente::forja_android_carpeta_ruta(c.as_ptr());
        if p.is_null() {
            String::new()
        } else {
            let s = std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned();
            puente::liberar_libc(p as *mut std::ffi::c_void);
            s
        }
    };
    #[cfg(not(target_os = "android"))]
    let out = {
        let limpio = carpeta.trim_matches(|c| c == '/' || c == '\\');
        if limpio.is_empty() {
            carpeta.clone()
        } else {
            limpio
                .split(|c| c == '/' || c == '\\')
                .filter(|p| !p.is_empty())
                .collect::<Vec<_>>()
                .join(" > ")
        }
    };
    Ok(texto_val(vm, &out))
}

fn android_carpeta_leer(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let carpeta = texto(vm, arg(args, 0));
    let archivo = texto(vm, arg(args, 1));
    #[cfg(target_os = "android")]
    let out = unsafe {
        let c = cstring(&carpeta);
        let a = cstring(&archivo);
        let p = puente::forja_android_carpeta_leer(c.as_ptr(), a.as_ptr());
        if p.is_null() {
            "ERR:no se pudo leer".to_string()
        } else {
            let s = std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned();
            puente::liberar_libc(p as *mut std::ffi::c_void);
            s
        }
    };
    #[cfg(not(target_os = "android"))]
    let out = {
        let ruta = std::path::Path::new(&carpeta).join(&archivo);
        match std::fs::read_to_string(ruta) {
            Ok(c) => c,
            Err(e) => format!("ERR:{e}"),
        }
    };
    Ok(texto_val(vm, &out))
}

fn android_carpeta_escribir(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    let carpeta = texto(vm, arg(args, 0));
    let archivo = texto(vm, arg(args, 1));
    let contenido = texto(vm, arg(args, 2));
    #[cfg(target_os = "android")]
    let out = unsafe {
        let c = cstring(&carpeta);
        let a = cstring(&archivo);
        let d = cstring(&contenido);
        let p = puente::forja_android_carpeta_escribir(c.as_ptr(), a.as_ptr(), d.as_ptr());
        if p.is_null() {
            "ERR:no se pudo escribir".to_string()
        } else {
            let s = std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned();
            puente::liberar_libc(p as *mut std::ffi::c_void);
            s
        }
    };
    #[cfg(not(target_os = "android"))]
    let out = {
        let directorio = std::path::Path::new(&carpeta);
        if let Err(e) = std::fs::create_dir_all(directorio) {
            format!("ERR:{e}")
        } else {
            let ruta = directorio.join(&archivo);
            match std::fs::write(ruta, contenido.as_bytes()) {
                Ok(_) => "OK".to_string(),
                Err(e) => format!("ERR:{e}"),
            }
        }
    };
    Ok(texto_val(vm, &out))
}

fn android_carpeta_renombrar(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    let carpeta = texto(vm, arg(args, 0));
    let viejo = texto(vm, arg(args, 1));
    let nuevo = texto(vm, arg(args, 2));
    #[cfg(target_os = "android")]
    let out = unsafe {
        let c = cstring(&carpeta);
        let v = cstring(&viejo);
        let n = cstring(&nuevo);
        let p = puente::forja_android_carpeta_renombrar(c.as_ptr(), v.as_ptr(), n.as_ptr());
        if p.is_null() {
            "ERR:no se pudo renombrar".to_string()
        } else {
            let s = std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned();
            puente::liberar_libc(p as *mut std::ffi::c_void);
            s
        }
    };
    #[cfg(not(target_os = "android"))]
    let out = {
        let directorio = std::path::Path::new(&carpeta);
        let ruta_v = directorio.join(&viejo);
        let ruta_n = directorio.join(&nuevo);
        if ruta_n.exists() {
            "ERR:ya existe ese archivo".to_string()
        } else {
            match std::fs::rename(ruta_v, ruta_n) {
                Ok(_) => "OK".to_string(),
                Err(e) => format!("ERR:{e}"),
            }
        }
    };
    Ok(texto_val(vm, &out))
}

/// Registra las primitivas `_android_*` que usa `std/android`.
pub fn registrar_android(reg: &mut NativoRegistro) {
    type Nativa = fn(&mut dyn Anfitrion, &[ValorFast]) -> Result<ValorFast, ErrFast>;
    let funciones: &[(&str, Nativa)] = &[
        ("_android_toast", android_toast),
        ("_android_vibrar", android_vibrar),
        ("_android_efecto_haptico", android_efecto_haptico),
        ("_android_pantalla_encendida", android_pantalla_encendida),
        (
            "_android_pantalla_orientacion",
            android_pantalla_orientacion,
        ),
        (
            "_android_notificacion_canal_crear",
            android_notif_canal_crear,
        ),
        ("_android_notificacion", android_notificacion),
        (
            "_android_notificacion_cancelar",
            android_notificacion_cancelar,
        ),
        (
            "_android_almacenamiento_guardar",
            android_almacenamiento_guardar,
        ),
        ("_android_almacenamiento_leer", android_almacenamiento_leer),
        (
            "_android_almacenamiento_eliminar",
            android_almacenamiento_eliminar,
        ),
        ("_android_guardar_seguro", android_guardar_seguro),
        ("_android_leer_seguro", android_leer_seguro),
        ("_android_ubicacion_actual", android_ubicacion_actual),
        ("_android_bateria_nivel", android_bateria_nivel),
        ("_android_bateria_cargando", android_bateria_cargando),
        ("_android_sensor_acelerometro", android_sensor_acelerometro),
        ("_android_sensor_giroscopio", android_sensor_giroscopio),
        ("_android_camara_tomar_foto", android_camara_tomar_foto),
        ("_android_camara_escanear_qr", android_camara_escanear_qr),
        ("_android_permiso_verificar", android_permiso_verificar),
        ("_android_permiso_solicitar", android_permiso_solicitar),
        (
            "_android_biometria_autenticar",
            android_biometria_autenticar,
        ),
        ("_android_compartir_texto", android_compartir_texto),
        ("_android_abrir_url", android_abrir_url),
        ("_android_clipboard_copiar", android_clipboard_copiar),
        ("_android_clipboard_pegar", android_clipboard_pegar),
        ("_forja_compilar", forja_compilar),
        ("_forja_ejecutar", forja_ejecutar),
        ("_android_elegir_carpeta", android_elegir_carpeta),
        ("_android_carpeta_listar", android_carpeta_listar),
        ("_android_carpeta_ruta", android_carpeta_ruta),
        ("_android_carpeta_leer", android_carpeta_leer),
        ("_android_carpeta_escribir", android_carpeta_escribir),
        ("_android_carpeta_renombrar", android_carpeta_renombrar),
        (
            "_android_ejecutar_codigo_async",
            android_ejecutar_codigo_async,
        ),
        ("_android_resultado_ejecucion", android_resultado_ejecucion),
    ];
    for (nombre, f) in funciones {
        reg.registrar(nombre, *f);
    }
}
