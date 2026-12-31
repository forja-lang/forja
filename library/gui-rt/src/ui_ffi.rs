//! Puente entre la VM de Forja y el backend C de `std/ui` (el mismo de `forja aot`).

use forja::native_registry::NativoRegistro;
use forja::vm_fast::{ErrFast, ForjaFast, ValorFast};
use forja::Anfitrion;
use std::ffi::{c_char, CString};

extern "C" {
    fn forja_ui_iniciar(titulo: *const c_char, ancho: i64, alto: i64) -> i64;
    fn forja_ui_abierta() -> i64;
    fn forja_ui_cerrar();
    fn forja_ui_salir();
    fn forja_ui_cuadro();
    fn forja_ui_fin_cuadro();
    fn forja_ui_etiqueta(texto: *const c_char);
    fn forja_ui_titulo(texto: *const c_char);
    fn forja_ui_subtitulo(texto: *const c_char);
    fn forja_ui_boton(texto: *const c_char) -> i64;
    fn forja_ui_casilla(texto: *const c_char, valor: i64) -> i64;
    fn forja_ui_interruptor(texto: *const c_char, valor: i64) -> i64;
    fn forja_ui_radio(texto: *const c_char, seleccionado: i64) -> i64;
    fn forja_ui_deslizador(etiqueta: *const c_char, valor: f64, minimo: f64, maximo: f64) -> f64;
    fn forja_ui_entrada_numero(
        etiqueta: *const c_char,
        valor: f64,
        paso: f64,
        minimo: f64,
        maximo: f64,
    ) -> f64;
    fn forja_ui_campo(etiqueta: *const c_char, valor: *const c_char) -> *const c_char;
    fn forja_ui_password(etiqueta: *const c_char, valor: *const c_char) -> *const c_char;
    fn forja_ui_area_texto(etiqueta: *const c_char, valor: *const c_char) -> *const c_char;
    fn forja_ui_area_texto_alto(
        etiqueta: *const c_char,
        valor: *const c_char,
        lineas: i64,
    ) -> *const c_char;
    fn forja_ui_area_texto_codigo(
        etiqueta: *const c_char,
        valor: *const c_char,
        lineas: i64,
    ) -> *const c_char;
    fn forja_ui_area_texto_codigo_clave(
        etiqueta: *const c_char,
        clave: *const c_char,
        valor: *const c_char,
        lineas: i64,
    ) -> *const c_char;
    fn forja_ui_atajo() -> i64;
    fn forja_ui_atras() -> i64;
    fn forja_ui_usar_fuente_codigo(activo: i64);
    fn forja_ui_boton_icono(tipo: i64) -> i64;
    fn forja_ui_boton_imagen(ruta: *const c_char) -> i64;
    fn forja_ui_progreso(valor: f64);
    fn forja_ui_progreso_circular(valor: f64, tam: i64);
    fn forja_ui_insignia(texto: *const c_char, tipo: i64);
    fn forja_ui_alerta(texto: *const c_char, tipo: i64);
    fn forja_ui_tarjeta(titulo: *const c_char, alto: i64);
    fn forja_ui_fin_tarjeta();
    fn forja_ui_modal_abrir(titulo: *const c_char) -> i64;
    fn forja_ui_modal_cerrar();
    fn forja_ui_barra_abrir();
    fn forja_ui_barra_cerrar();
    fn forja_ui_separador();
    fn forja_ui_espacio(px: f64);
    fn forja_ui_panel();
    fn forja_ui_fin_panel();
    fn forja_ui_fila();
    fn forja_ui_fin_fila();
    fn forja_ui_desplazable();
    fn forja_ui_fin_desplazable();
    fn forja_ui_fila_celdas(n: i64);
    fn forja_ui_fila_responsiva(minimo: f64);
    fn forja_ui_color(ranura: i64, r: i64, g: i64, b: i64);
    fn forja_ui_medida(ranura: i64, valor: i64);
    fn forja_ui_empujar_estilo();
    fn forja_ui_quitar_estilo();
    fn forja_ui_latencia_ms() -> f64;
    fn forja_ui_latencia_promedio_ms() -> f64;
    fn forja_ui_frames() -> i64;
    fn forja_ui_ancho() -> i64;
    fn forja_ui_ancho_texto(s: *const c_char, tam: i64, peso: i64, mono: i64) -> f64;
    fn forja_ui_alto() -> i64;
    fn forja_ui_raton_x() -> f64;
    fn forja_ui_raton_y() -> f64;
    fn forja_ui_pulsado() -> i64;
    fn forja_ui_mover(x: f64, y: f64);
    fn forja_ui_pulsar();
    fn forja_ui_soltar();
    fn forja_ui_tecla(codigo: i64);
    fn forja_ui_limitar_ancho(px: f64);
    fn forja_ui_centrar(ancho: f64);
    fn forja_ui_imagen(ruta: *const c_char, ancho: f64, alto: f64) -> i64;
    fn forja_ui_desplegable_abierto() -> i64;

    fn forja_ui_selector_rs(
        etiqueta: *const c_char,
        opciones: *const *const c_char,
        n: i64,
        indice: i64,
    ) -> i64;
    fn forja_ui_pestanas_rs(etiquetas: *const *const c_char, n: i64, seleccionada: i64) -> i64;
    fn forja_ui_barra_nav_rs(etiquetas: *const *const c_char, n: i64, seleccionada: i64) -> i64;
    fn forja_ui_reservar_inferior(px: f64);
    fn forja_ui_parrafo_rico(texto: *const c_char, ancho: f64);
    fn forja_ui_parrafo_rico_titulo(texto: *const c_char, ancho: f64);
    fn forja_ui_inset_superior() -> f64;
    fn forja_ui_inset_inferior() -> f64;
    fn forja_ui_inset_teclado() -> f64;
    fn forja_ui_mantener_activo(activo: i64);
    fn forja_ui_campo_copiar() -> *const c_char;
    fn forja_ui_campo_cortar() -> *const c_char;
    fn forja_ui_campo_pegar(texto: *const c_char);
    fn forja_ui_campo_seleccionar_todo();
    fn forja_ui_tema_sistema_oscuro() -> i64;
    fn forja_ui_desplazamiento() -> f64;
    fn forja_ui_desplazable_al_final();
    fn forja_ui_desplazable_clave(clave: i64);
    fn forja_ui_fin_panel_clic() -> i64;
    fn forja_ui_grafico_barras_rs(valores: *const f64, n: i64, maximo: f64);
}

fn cstring(s: String) -> CString {
    CString::new(s).unwrap_or_else(|e| {
        let mut bytes = e.into_vec();
        if let Some(pos) = bytes.iter().position(|b| *b == 0) {
            bytes.truncate(pos);
        }
        CString::new(bytes).unwrap_or_default()
    })
}

fn arg(args: &[ValorFast], i: usize) -> Result<ValorFast, ErrFast> {
    args.get(i).copied().ok_or_else(|| {
        ErrFast::TipoInv(format!(
            "primitiva de UI: falta el argumento {} (recibidos {})",
            i + 1,
            args.len()
        ))
    })
}

fn texto(vm: &dyn Anfitrion, v: ValorFast) -> Result<CString, ErrFast> {
    if v.es_texto() {
        Ok(cstring(vm.obtener_texto(v.indice_texto()).to_string()))
    } else if v.es_nulo() {
        Ok(CString::default())
    } else {
        Err(ErrFast::TipoInv("se esperaba Texto".into()))
    }
}

fn texto_arg(vm: &dyn Anfitrion, args: &[ValorFast], i: usize) -> Result<CString, ErrFast> {
    texto(vm, arg(args, i)?)
}

fn entero(v: ValorFast) -> Result<i64, ErrFast> {
    if v.es_entero() {
        Ok(v.a_entero())
    } else if v.es_booleano() {
        Ok(v.a_booleano() as i64)
    } else if v.es_flotante() {
        Ok(v.a_flotante() as i64)
    } else {
        Err(ErrFast::TipoInv("se esperaba Entero".into()))
    }
}

fn entero_arg(args: &[ValorFast], i: usize) -> Result<i64, ErrFast> {
    entero(arg(args, i)?)
}

fn decimal(v: ValorFast) -> Result<f64, ErrFast> {
    if v.es_flotante() {
        Ok(v.a_flotante())
    } else if v.es_entero() {
        Ok(v.a_entero() as f64)
    } else {
        Err(ErrFast::TipoInv("se esperaba Decimal".into()))
    }
}

fn decimal_arg(args: &[ValorFast], i: usize) -> Result<f64, ErrFast> {
    decimal(arg(args, i)?)
}

fn textos_de(vm: &dyn Anfitrion, v: ValorFast) -> Result<Vec<CString>, ErrFast> {
    if !v.es_arreglo() {
        return Err(ErrFast::TipoInv("se esperaba un Arreglo de Texto".into()));
    }
    let items = vm.obtener_arr(v.indice_arreglo()).clone();
    items.into_iter().map(|x| texto(vm, x)).collect()
}

fn decimales_de(vm: &dyn Anfitrion, v: ValorFast) -> Result<Vec<f64>, ErrFast> {
    if !v.es_arreglo() {
        return Err(ErrFast::TipoInv("se esperaba un Arreglo de números".into()));
    }
    let items = vm.obtener_arr(v.indice_arreglo()).clone();
    items.into_iter().map(decimal).collect()
}

fn bool_valor(v: bool) -> ValorFast {
    ValorFast::booleano(v)
}

fn ptrs_de(cadenas: &[CString]) -> Vec<*const c_char> {
    cadenas.iter().map(|s| s.as_ptr()).collect()
}

// ── primitivas expuestas a la VM ─────────────────────────────────────────

fn n_iniciar(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let titulo = texto_arg(vm, args, 0)?;
    let ancho = entero_arg(args, 1)?;
    let alto = entero_arg(args, 2)?;
    Ok(bool_valor(
        unsafe { forja_ui_iniciar(titulo.as_ptr(), ancho, alto) } != 0,
    ))
}

fn n_abierta(_: &mut dyn Anfitrion, _: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    if crate::hot_reload::debe_interrumpir() {
        return Ok(ValorFast::booleano(false));
    }
    Ok(bool_valor(unsafe { forja_ui_abierta() } != 0))
}

fn n_cerrar(_: &mut dyn Anfitrion, _: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    unsafe { forja_ui_cerrar() };
    Ok(ValorFast::nulo())
}

fn n_salir(_: &mut dyn Anfitrion, _: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    unsafe { forja_ui_salir() };
    Ok(ValorFast::nulo())
}

fn n_cuadro(_: &mut dyn Anfitrion, _: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    unsafe { forja_ui_cuadro() };
    Ok(ValorFast::nulo())
}

fn n_fin_cuadro(_: &mut dyn Anfitrion, _: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    unsafe { forja_ui_fin_cuadro() };
    Ok(ValorFast::nulo())
}

fn n_etiqueta(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let s = texto_arg(vm, args, 0)?;
    unsafe { forja_ui_etiqueta(s.as_ptr()) };
    Ok(ValorFast::nulo())
}

fn n_titulo(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let s = texto_arg(vm, args, 0)?;
    unsafe { forja_ui_titulo(s.as_ptr()) };
    Ok(ValorFast::nulo())
}

fn n_subtitulo(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let s = texto_arg(vm, args, 0)?;
    unsafe { forja_ui_subtitulo(s.as_ptr()) };
    Ok(ValorFast::nulo())
}

fn n_boton(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let s = texto_arg(vm, args, 0)?;
    Ok(bool_valor(unsafe { forja_ui_boton(s.as_ptr()) } != 0))
}

fn n_casilla(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let s = texto_arg(vm, args, 0)?;
    let v = entero_arg(args, 1)?;
    Ok(bool_valor(unsafe { forja_ui_casilla(s.as_ptr(), v) } != 0))
}

fn n_interruptor(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let s = texto_arg(vm, args, 0)?;
    let v = entero_arg(args, 1)?;
    Ok(bool_valor(
        unsafe { forja_ui_interruptor(s.as_ptr(), v) } != 0,
    ))
}

fn n_radio(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let s = texto_arg(vm, args, 0)?;
    let v = entero_arg(args, 1)?;
    Ok(bool_valor(unsafe { forja_ui_radio(s.as_ptr(), v) } != 0))
}

fn n_deslizador(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let s = texto_arg(vm, args, 0)?;
    let valor = decimal_arg(args, 1)?;
    let min = decimal_arg(args, 2)?;
    let max = decimal_arg(args, 3)?;
    Ok(ValorFast::flotante(unsafe {
        forja_ui_deslizador(s.as_ptr(), valor, min, max)
    }))
}

fn n_entrada_numero(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let s = texto_arg(vm, args, 0)?;
    let valor = decimal_arg(args, 1)?;
    let paso = decimal_arg(args, 2)?;
    let min = decimal_arg(args, 3)?;
    let max = decimal_arg(args, 4)?;
    Ok(ValorFast::flotante(unsafe {
        forja_ui_entrada_numero(s.as_ptr(), valor, paso, min, max)
    }))
}

fn texto_retorno(vm: &mut dyn Anfitrion, p: *const c_char) -> ValorFast {
    if p.is_null() {
        let idx = vm.reservar_texto(std::sync::Arc::from(""));
        return ValorFast::texto(idx);
    }
    let s = unsafe { std::ffi::CStr::from_ptr(p) }
        .to_string_lossy()
        .into_owned();
    let idx = vm.reservar_texto(std::sync::Arc::from(s.as_str()));
    ValorFast::texto(idx)
}

fn n_campo(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let etq = texto_arg(vm, args, 0)?;
    let val = texto_arg(vm, args, 1)?;
    let p = unsafe { forja_ui_campo(etq.as_ptr(), val.as_ptr()) };
    Ok(texto_retorno(vm, p))
}

fn n_password(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let etq = texto_arg(vm, args, 0)?;
    let val = texto_arg(vm, args, 1)?;
    let p = unsafe { forja_ui_password(etq.as_ptr(), val.as_ptr()) };
    Ok(texto_retorno(vm, p))
}

fn n_area_texto(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let etq = texto_arg(vm, args, 0)?;
    let val = texto_arg(vm, args, 1)?;
    let p = unsafe { forja_ui_area_texto(etq.as_ptr(), val.as_ptr()) };
    Ok(texto_retorno(vm, p))
}

fn n_area_texto_codigo(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let etq = texto_arg(vm, args, 0)?;
    let val = texto_arg(vm, args, 1)?;
    let lineas = entero_arg(args, 2)?;
    let p = unsafe { forja_ui_area_texto_codigo(etq.as_ptr(), val.as_ptr(), lineas) };
    Ok(texto_retorno(vm, p))
}

fn n_boton_imagen(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let ruta = texto_arg(vm, args, 0)?;
    let r = unsafe { forja_ui_boton_imagen(ruta.as_ptr()) };
    Ok(ValorFast::booleano(r != 0))
}

fn n_boton_icono(_: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let tipo = entero_arg(args, 0)?;
    let r = unsafe { forja_ui_boton_icono(tipo) };
    Ok(ValorFast::booleano(r != 0))
}

fn n_area_texto_codigo_clave(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    let etq = texto_arg(vm, args, 0)?;
    let clave = texto_arg(vm, args, 1)?;
    let val = texto_arg(vm, args, 2)?;
    let lineas = entero_arg(args, 3)?;
    let p = unsafe {
        forja_ui_area_texto_codigo_clave(etq.as_ptr(), clave.as_ptr(), val.as_ptr(), lineas)
    };
    Ok(texto_retorno(vm, p))
}

fn n_atras(_: &mut dyn Anfitrion, _args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    Ok(ValorFast::booleano(unsafe { forja_ui_atras() } != 0))
}

fn n_fuente_codigo(_: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let activo = entero_arg(args, 0)?;
    unsafe { forja_ui_usar_fuente_codigo(activo) };
    Ok(ValorFast::nulo())
}

fn n_atajo(_: &mut dyn Anfitrion, _args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    Ok(ValorFast::entero(unsafe { forja_ui_atajo() }))
}

fn n_area_texto_alto(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let etq = texto_arg(vm, args, 0)?;
    let val = texto_arg(vm, args, 1)?;
    let lineas = entero_arg(args, 2)?;
    let p = unsafe { forja_ui_area_texto_alto(etq.as_ptr(), val.as_ptr(), lineas) };
    Ok(texto_retorno(vm, p))
}

fn n_progreso(_: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    unsafe { forja_ui_progreso(decimal_arg(args, 0)?) };
    Ok(ValorFast::nulo())
}

fn n_progreso_circular(_: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    unsafe { forja_ui_progreso_circular(decimal_arg(args, 0)?, entero_arg(args, 1)?) };
    Ok(ValorFast::nulo())
}

fn n_insignia(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let s = texto_arg(vm, args, 0)?;
    unsafe { forja_ui_insignia(s.as_ptr(), entero_arg(args, 1)?) };
    Ok(ValorFast::nulo())
}

fn n_alerta(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let s = texto_arg(vm, args, 0)?;
    unsafe { forja_ui_alerta(s.as_ptr(), entero_arg(args, 1)?) };
    Ok(ValorFast::nulo())
}

fn n_tarjeta(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let s = texto_arg(vm, args, 0)?;
    unsafe { forja_ui_tarjeta(s.as_ptr(), entero_arg(args, 1)?) };
    Ok(ValorFast::nulo())
}

macro_rules! nulo0 {
    ($nombre:ident, $c:ident) => {
        fn $nombre(_: &mut dyn Anfitrion, _: &[ValorFast]) -> Result<ValorFast, ErrFast> {
            unsafe { $c() };
            Ok(ValorFast::nulo())
        }
    };
}
nulo0!(n_fin_tarjeta, forja_ui_fin_tarjeta);
nulo0!(n_separador, forja_ui_separador);
nulo0!(n_modal_cerrar, forja_ui_modal_cerrar);
nulo0!(n_barra_abrir, forja_ui_barra_abrir);
nulo0!(n_barra_cerrar, forja_ui_barra_cerrar);

fn n_modal_abrir(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let titulo = texto_arg(vm, args, 0)?;
    Ok(bool_valor(
        unsafe { forja_ui_modal_abrir(titulo.as_ptr()) } != 0,
    ))
}

fn n_espacio(_: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    unsafe { forja_ui_espacio(decimal_arg(args, 0)?) };
    Ok(ValorFast::nulo())
}
nulo0!(n_panel, forja_ui_panel);
nulo0!(n_fin_panel, forja_ui_fin_panel);
nulo0!(n_fila, forja_ui_fila);
nulo0!(n_fin_fila, forja_ui_fin_fila);
nulo0!(n_desplazable, forja_ui_desplazable);
nulo0!(n_fin_desplazable, forja_ui_fin_desplazable);
nulo0!(n_empujar_estilo, forja_ui_empujar_estilo);
nulo0!(n_quitar_estilo, forja_ui_quitar_estilo);
nulo0!(n_pulsar, forja_ui_pulsar);
nulo0!(n_soltar, forja_ui_soltar);

fn n_fila_celdas(_: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    unsafe { forja_ui_fila_celdas(entero_arg(args, 0)?) };
    Ok(ValorFast::nulo())
}

fn n_fila_responsiva(_: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    unsafe { forja_ui_fila_responsiva(decimal_arg(args, 0)?) };
    Ok(ValorFast::nulo())
}

fn n_color(_: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    unsafe {
        forja_ui_color(
            entero_arg(args, 0)?,
            entero_arg(args, 1)?,
            entero_arg(args, 2)?,
            entero_arg(args, 3)?,
        )
    };
    Ok(ValorFast::nulo())
}

fn n_medida(_: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    unsafe { forja_ui_medida(entero_arg(args, 0)?, entero_arg(args, 1)?) };
    Ok(ValorFast::nulo())
}

fn n_latencia_ms(_: &mut dyn Anfitrion, _: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    Ok(ValorFast::flotante(unsafe { forja_ui_latencia_ms() }))
}

fn n_latencia_promedio_ms(_: &mut dyn Anfitrion, _: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    Ok(ValorFast::flotante(unsafe {
        forja_ui_latencia_promedio_ms()
    }))
}

fn n_frames(_: &mut dyn Anfitrion, _: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    Ok(ValorFast::entero(unsafe { forja_ui_frames() }))
}

fn n_ancho(_: &mut dyn Anfitrion, _: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    Ok(ValorFast::entero(unsafe { forja_ui_ancho() }))
}

fn n_ancho_texto(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let s = texto_arg(vm, args, 0)?;
    let tam = entero_arg(args, 1)?;
    let peso = entero_arg(args, 2)?;
    let mono = entero_arg(args, 3)?;
    Ok(ValorFast::flotante(unsafe {
        forja_ui_ancho_texto(s.as_ptr(), tam, peso, mono)
    }))
}

fn n_alto(_: &mut dyn Anfitrion, _: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    Ok(ValorFast::entero(unsafe { forja_ui_alto() }))
}

fn n_raton_x(_: &mut dyn Anfitrion, _: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    Ok(ValorFast::flotante(unsafe { forja_ui_raton_x() }))
}

fn n_raton_y(_: &mut dyn Anfitrion, _: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    Ok(ValorFast::flotante(unsafe { forja_ui_raton_y() }))
}

fn n_pulsado(_: &mut dyn Anfitrion, _: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    Ok(bool_valor(unsafe { forja_ui_pulsado() } != 0))
}

fn n_mover(_: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    unsafe { forja_ui_mover(decimal_arg(args, 0)?, decimal_arg(args, 1)?) };
    Ok(ValorFast::nulo())
}

fn n_tecla(_: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let codigo = entero_arg(args, 0)?;
    if !(0..=127).contains(&codigo) {
        return Err(ErrFast::TipoInv(format!(
            "ui.tecla: código fuera de rango (0..127): {codigo}"
        )));
    }
    unsafe { forja_ui_tecla(codigo) };
    Ok(ValorFast::nulo())
}

fn n_limitar_ancho(_: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    unsafe { forja_ui_limitar_ancho(decimal_arg(args, 0)?) };
    Ok(ValorFast::nulo())
}

fn n_centrar(_: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    unsafe { forja_ui_centrar(decimal_arg(args, 0)?) };
    Ok(ValorFast::nulo())
}

fn n_imagen(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let ruta = texto_arg(vm, args, 0)?;
    let ancho = decimal_arg(args, 1)?;
    let alto = decimal_arg(args, 2)?;
    Ok(bool_valor(
        unsafe { forja_ui_imagen(ruta.as_ptr(), ancho, alto) } != 0,
    ))
}

fn n_desplegable_abierto(_: &mut dyn Anfitrion, _: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    Ok(bool_valor(unsafe { forja_ui_desplegable_abierto() } != 0))
}

fn n_selector(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let etq = texto_arg(vm, args, 0)?;
    let opciones = textos_de(vm, arg(args, 1)?)?;
    let indice = entero_arg(args, 2)?;
    let ptrs = ptrs_de(&opciones);
    let r = unsafe {
        forja_ui_selector_rs(
            etq.as_ptr(),
            if ptrs.is_empty() {
                std::ptr::null()
            } else {
                ptrs.as_ptr()
            },
            ptrs.len() as i64,
            indice,
        )
    };
    Ok(ValorFast::entero(r))
}

fn n_pestanas(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let etiquetas = textos_de(vm, arg(args, 0)?)?;
    let sel = entero_arg(args, 1)?;
    let ptrs = ptrs_de(&etiquetas);
    let r = unsafe {
        forja_ui_pestanas_rs(
            if ptrs.is_empty() {
                std::ptr::null()
            } else {
                ptrs.as_ptr()
            },
            ptrs.len() as i64,
            sel,
        )
    };
    Ok(ValorFast::entero(r))
}

fn n_barra_nav(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let etiquetas = textos_de(vm, arg(args, 0)?)?;
    let sel = entero_arg(args, 1)?;
    let ptrs = ptrs_de(&etiquetas);
    let r = unsafe {
        forja_ui_barra_nav_rs(
            if ptrs.is_empty() {
                std::ptr::null()
            } else {
                ptrs.as_ptr()
            },
            ptrs.len() as i64,
            sel,
        )
    };
    Ok(ValorFast::entero(r))
}

fn n_reservar_inferior(_: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    unsafe { forja_ui_reservar_inferior(decimal_arg(args, 0)?) };
    Ok(ValorFast::nulo())
}

fn n_desplazable_clave(_: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    unsafe { forja_ui_desplazable_clave(entero_arg(args, 0)?) };
    Ok(ValorFast::nulo())
}

fn n_fin_panel_clic(_: &mut dyn Anfitrion, _: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    Ok(bool_valor(unsafe { forja_ui_fin_panel_clic() } != 0))
}

fn n_parrafo_rico(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let s = texto_arg(vm, args, 0)?;
    let ancho = decimal_arg(args, 1)?;
    unsafe { forja_ui_parrafo_rico(s.as_ptr(), ancho) };
    Ok(ValorFast::nulo())
}

fn n_inset_superior(_: &mut dyn Anfitrion, _: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    Ok(ValorFast::flotante(unsafe { forja_ui_inset_superior() }))
}
fn n_inset_inferior(_: &mut dyn Anfitrion, _: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    Ok(ValorFast::flotante(unsafe { forja_ui_inset_inferior() }))
}
fn n_inset_teclado(_: &mut dyn Anfitrion, _: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    Ok(ValorFast::flotante(unsafe { forja_ui_inset_teclado() }))
}
fn n_mantener_activo(_: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    unsafe { forja_ui_mantener_activo(entero_arg(args, 0)?) };
    Ok(ValorFast::nulo())
}
fn n_campo_copiar(vm: &mut dyn Anfitrion, _: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let p = unsafe { forja_ui_campo_copiar() };
    let s = unsafe { std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned() };
    let idx = vm.reservar_texto(std::sync::Arc::from(s.as_str()));
    Ok(ValorFast::texto(idx))
}
fn n_campo_cortar(vm: &mut dyn Anfitrion, _: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let p = unsafe { forja_ui_campo_cortar() };
    let s = unsafe { std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned() };
    let idx = vm.reservar_texto(std::sync::Arc::from(s.as_str()));
    Ok(ValorFast::texto(idx))
}
fn n_campo_pegar(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let t = texto_arg(vm, args, 0)?;
    unsafe { forja_ui_campo_pegar(t.as_ptr()) };
    Ok(ValorFast::nulo())
}
fn n_desplazamiento(_: &mut dyn Anfitrion, _: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    Ok(ValorFast::flotante(unsafe { forja_ui_desplazamiento() }))
}

fn n_desplazable_al_final(_: &mut dyn Anfitrion, _: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    unsafe { forja_ui_desplazable_al_final() };
    Ok(ValorFast::nulo())
}

fn n_tema_sistema_oscuro(_: &mut dyn Anfitrion, _: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    Ok(bool_valor(unsafe { forja_ui_tema_sistema_oscuro() } != 0))
}

fn n_campo_seleccionar_todo(_: &mut dyn Anfitrion, _: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    unsafe { forja_ui_campo_seleccionar_todo() };
    Ok(ValorFast::nulo())
}

fn n_parrafo_rico_titulo(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let s = texto_arg(vm, args, 0)?;
    let ancho = decimal_arg(args, 1)?;
    unsafe { forja_ui_parrafo_rico_titulo(s.as_ptr(), ancho) };
    Ok(ValorFast::nulo())
}

fn n_grafico_barras(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    let valores = decimales_de(vm, arg(args, 0)?)?;
    let maximo = decimal_arg(args, 1)?;
    unsafe {
        forja_ui_grafico_barras_rs(
            if valores.is_empty() {
                std::ptr::null()
            } else {
                valores.as_ptr()
            },
            valores.len() as i64,
            maximo,
        )
    };
    Ok(ValorFast::nulo())
}

/// Registra todas las primitivas `_ui_*` que usa `std/ui`.
pub fn registrar_ui(reg: &mut NativoRegistro) {
    type NativaUi = fn(&mut dyn Anfitrion, &[ValorFast]) -> Result<ValorFast, ErrFast>;
    let funciones: &[(&str, NativaUi)] = &[
        ("_ui_iniciar", n_iniciar),
        ("_ui_abierta", n_abierta),
        ("_ui_cerrar", n_cerrar),
        ("_ui_salir", n_salir),
        ("_ui_cuadro", n_cuadro),
        ("_ui_fin_cuadro", n_fin_cuadro),
        ("_ui_etiqueta", n_etiqueta),
        ("_ui_titulo", n_titulo),
        ("_ui_subtitulo", n_subtitulo),
        ("_ui_boton", n_boton),
        ("_ui_casilla", n_casilla),
        ("_ui_interruptor", n_interruptor),
        ("_ui_radio", n_radio),
        ("_ui_deslizador", n_deslizador),
        ("_ui_entrada_numero", n_entrada_numero),
        ("_ui_campo", n_campo),
        ("_ui_password", n_password),
        ("_ui_area_texto", n_area_texto),
        ("_ui_area_texto_alto", n_area_texto_alto),
        ("_ui_area_texto_codigo", n_area_texto_codigo),
        ("_ui_area_texto_codigo_clave", n_area_texto_codigo_clave),
        ("_ui_atajo", n_atajo),
        ("_ui_atras", n_atras),
        ("_ui_fuente_codigo", n_fuente_codigo),
        ("_ui_boton_icono", n_boton_icono),
        ("_ui_boton_imagen", n_boton_imagen),
        ("_ui_progreso", n_progreso),
        ("_ui_progreso_circular", n_progreso_circular),
        ("_ui_insignia", n_insignia),
        ("_ui_alerta", n_alerta),
        ("_ui_tarjeta", n_tarjeta),
        ("_ui_fin_tarjeta", n_fin_tarjeta),
        ("_ui_modal_abrir", n_modal_abrir),
        ("_ui_modal_cerrar", n_modal_cerrar),
        ("_ui_barra_abrir", n_barra_abrir),
        ("_ui_barra_cerrar", n_barra_cerrar),
        ("_ui_separador", n_separador),
        ("_ui_espacio", n_espacio),
        ("_ui_panel", n_panel),
        ("_ui_fin_panel", n_fin_panel),
        ("_ui_fila", n_fila),
        ("_ui_fin_fila", n_fin_fila),
        ("_ui_desplazable", n_desplazable),
        ("_ui_fin_desplazable", n_fin_desplazable),
        ("_ui_fila_celdas", n_fila_celdas),
        ("_ui_fila_responsiva", n_fila_responsiva),
        ("_ui_color", n_color),
        ("_ui_medida", n_medida),
        ("_ui_empujar_estilo", n_empujar_estilo),
        ("_ui_quitar_estilo", n_quitar_estilo),
        ("_ui_latencia_ms", n_latencia_ms),
        ("_ui_latencia_promedio_ms", n_latencia_promedio_ms),
        ("_ui_frames", n_frames),
        ("_ui_ancho", n_ancho),
        ("_ui_ancho_texto", n_ancho_texto),
        ("_ui_alto", n_alto),
        ("_ui_raton_x", n_raton_x),
        ("_ui_raton_y", n_raton_y),
        ("_ui_pulsado", n_pulsado),
        ("_ui_mover", n_mover),
        ("_ui_pulsar", n_pulsar),
        ("_ui_soltar", n_soltar),
        ("_ui_tecla", n_tecla),
        ("_ui_limitar_ancho", n_limitar_ancho),
        ("_ui_centrar", n_centrar),
        ("_ui_imagen", n_imagen),
        ("_ui_desplegable_abierto", n_desplegable_abierto),
        ("_ui_selector", n_selector),
        ("_ui_pestanas", n_pestanas),
        ("_ui_barra_nav", n_barra_nav),
        ("_ui_reservar_inferior", n_reservar_inferior),
        ("_ui_parrafo_rico", n_parrafo_rico),
        ("_ui_parrafo_rico_titulo", n_parrafo_rico_titulo),
        ("_ui_inset_superior", n_inset_superior),
        ("_ui_inset_inferior", n_inset_inferior),
        ("_ui_inset_teclado", n_inset_teclado),
        ("_ui_mantener_activo", n_mantener_activo),
        ("_ui_campo_copiar", n_campo_copiar),
        ("_ui_campo_cortar", n_campo_cortar),
        ("_ui_campo_pegar", n_campo_pegar),
        ("_ui_campo_seleccionar_todo", n_campo_seleccionar_todo),
        ("_ui_tema_sistema_oscuro", n_tema_sistema_oscuro),
        ("_ui_desplazamiento", n_desplazamiento),
        ("_ui_desplazable_al_final", n_desplazable_al_final),
        ("_ui_desplazable_clave", n_desplazable_clave),
        ("_ui_fin_panel_clic", n_fin_panel_clic),
        ("_ui_grafico_barras", n_grafico_barras),
    ];
    for (nombre, f) in funciones {
        reg.registrar(nombre, *f);
    }
}

pub fn nuevo_vm() -> ForjaFast {
    let mut vm = ForjaFast::nuevo();
    registrar_ui(&mut vm.native_registry);
    crate::android::registrar_android(&mut vm.native_registry);
    vm
}

/// Muestra una pantalla de error nativa (para Android cuando el `.fa` no
/// compila o falla al arrancar). Corre hasta que el usuario cierra/atrás.
#[cfg(target_os = "android")]
pub fn mostrar_pantalla_error(titulo: &str, mensaje: &str) {
    let t = cstring(titulo.to_string());
    let m = cstring(mensaje.to_string());
    let pie = cstring("Tocá atrás para cerrar".to_string());
    unsafe {
        if forja_ui_iniciar(t.as_ptr(), 480, 360) == 0 {
            return;
        }
        while forja_ui_abierta() != 0 {
            forja_ui_cuadro();
            forja_ui_centrar(420.0);
            forja_ui_titulo(t.as_ptr());
            forja_ui_alerta(m.as_ptr(), 3);
            forja_ui_etiqueta(pie.as_ptr());
            forja_ui_fin_cuadro();
        }
        forja_ui_cerrar();
    }
}
