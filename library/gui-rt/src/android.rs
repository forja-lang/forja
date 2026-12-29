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
    ];
    for (nombre, f) in funciones {
        reg.registrar(nombre, *f);
    }
}
