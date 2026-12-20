//! Estado compartido entre hilos.
//!
//! Cada `hilo { }` de Forja crea una **VM nueva** y clona el montículo: una
//! variable del hilo principal no se ve desde el hilo y sus cambios no vuelven.
//! Eso impide lo básico de un servidor (contadores de request, caché de sesión,
//! un `Atomic` de apagado).
//!
//! Acá se expone una tabla global de valores **escalares** (entero, decimal,
//! booleano, nulo) protegida por un `Mutex`. Sólo escalares: los textos,
//! arreglos y objetos viven en el montículo de cada VM y compartirlos sería
//! inseguro. Para estructuras, guardar JSON y parsearlo en cada extremo.
//!
//! `shortcut:` un único `Mutex<Vec<ValorFast>>` para todos los compartidos; con
//! mucha contención habría que pasar a un mapa por handle. Suficiente para
//! contadores y flags, que es el caso de uso real.

use super::*;
use std::collections::HashMap;
use std::sync::Mutex;

static COMPARTIDOS: Mutex<Vec<ValorFast>> = Mutex::new(Vec::new());
static TEXTOS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static MAPAS: Mutex<Vec<HashMap<String, String>>> = Mutex::new(Vec::new());

fn indice_de(args: &[ValorFast], nombre: &str) -> Result<usize, ErrFast> {
    let valor = args
        .first()
        .copied()
        .ok_or_else(|| ErrFast::TipoInv(format!("{nombre} requiere un handle (entero)")))?;
    let idx = obtener_entero(valor)?;
    if idx < 0 {
        return Err(ErrFast::TipoInv(format!(
            "{nombre}: handle inválido ({idx})"
        )));
    }
    Ok(idx as usize)
}

fn es_escalar(v: &ValorFast) -> bool {
    v.es_entero() || v.es_flotante() || v.es_booleano() || v.es_nulo()
}

/// `_compartido_nuevo(valor)` → handle (entero) de una celda compartida.
pub fn nativo_compartido_nuevo(
    _vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    let inicial = args.first().copied().unwrap_or_else(ValorFast::nulo);
    if !es_escalar(&inicial) {
        return Err(ErrFast::TipoInv(
            "_compartido_nuevo: sólo se comparten escalares (entero, decimal, booleano o nulo); \
             para estructuras guardá JSON"
                .into(),
        ));
    }
    let mut celdas = COMPARTIDOS
        .lock()
        .map_err(|e| ErrFast::TipoInv(format!("compartido_error_interno: {e}")))?;
    let handle = celdas.len();
    celdas.push(inicial);
    Ok(ValorFast::entero(handle as i64))
}

/// `_compartido_obtener(handle)` → valor actual.
pub fn nativo_compartido_obtener(
    _vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    let idx = indice_de(args, "_compartido_obtener")?;
    let celdas = COMPARTIDOS
        .lock()
        .map_err(|e| ErrFast::TipoInv(format!("compartido_error_interno: {e}")))?;
    celdas
        .get(idx)
        .copied()
        .ok_or_else(|| ErrFast::TipoInv(format!("_compartido_obtener: handle inexistente ({idx})")))
}

/// `_compartido_fijar(handle, valor)` → valor anterior.
pub fn nativo_compartido_fijar(
    _vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.len() < 2 {
        return Err(ErrFast::TipoInv(
            "_compartido_fijar requiere 2 argumentos: handle, valor".into(),
        ));
    }
    let idx = indice_de(&args[..1], "_compartido_fijar")?;
    let nuevo = args[1];
    if !es_escalar(&nuevo) {
        return Err(ErrFast::TipoInv(
            "_compartido_fijar: sólo se comparten escalares".into(),
        ));
    }
    let mut celdas = COMPARTIDOS
        .lock()
        .map_err(|e| ErrFast::TipoInv(format!("compartido_error_interno: {e}")))?;
    let celda = celdas.get_mut(idx).ok_or_else(|| {
        ErrFast::TipoInv(format!("_compartido_fijar: handle inexistente ({idx})"))
    })?;
    let anterior = *celda;
    *celda = nuevo;
    Ok(anterior)
}

/// `_compartido_sumar(handle, delta)` → valor nuevo. Atómico bajo el `Mutex`:
/// es el caso de uso del contador de requests.
pub fn nativo_compartido_sumar(
    _vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.len() < 2 {
        return Err(ErrFast::TipoInv(
            "_compartido_sumar requiere 2 argumentos: handle, delta".into(),
        ));
    }
    let idx = indice_de(&args[..1], "_compartido_sumar")?;
    let delta = args[1];
    let mut celdas = COMPARTIDOS
        .lock()
        .map_err(|e| ErrFast::TipoInv(format!("compartido_error_interno: {e}")))?;
    let celda = celdas.get_mut(idx).ok_or_else(|| {
        ErrFast::TipoInv(format!("_compartido_sumar: handle inexistente ({idx})"))
    })?;
    let nuevo = if celda.es_flotante() || delta.es_flotante() {
        ValorFast::flotante(
            if celda.es_flotante() {
                celda.a_flotante()
            } else {
                celda.a_entero() as f64
            } + if delta.es_flotante() {
                delta.a_flotante()
            } else {
                delta.a_entero() as f64
            },
        )
    } else {
        ValorFast::entero(celda.a_entero() + obtener_entero(delta)?)
    };
    *celda = nuevo;
    Ok(nuevo)
}

impl NativoRegistro {
    /// Registra las celdas compartidas entre hilos.
    pub(crate) fn registrar_compartido(&mut self) {
        self.registrar("_compartido_nuevo", nativo_compartido_nuevo);
        self.registrar("_compartido_obtener", nativo_compartido_obtener);
        self.registrar("_compartido_fijar", nativo_compartido_fijar);
        self.registrar("_compartido_sumar", nativo_compartido_sumar);
        self.registrar("_compartido_texto_nuevo", nativo_compartido_texto_nuevo);
        self.registrar("_compartido_texto_obtener", nativo_compartido_texto_obtener);
        self.registrar("_compartido_texto_fijar", nativo_compartido_texto_fijar);
        self.registrar("_compartido_mapa_nuevo", nativo_compartido_mapa_nuevo);
        self.registrar("_compartido_mapa_fijar", nativo_compartido_mapa_fijar);
        self.registrar("_compartido_mapa_obtener", nativo_compartido_mapa_obtener);
        self.registrar("_compartido_mapa_eliminar", nativo_compartido_mapa_eliminar);
        self.registrar("_compartido_mapa_largo", nativo_compartido_mapa_largo);
        self.registrar("_compartido_mapa_claves", nativo_compartido_mapa_claves);
        self.registrar("_compartido_mapa_cas", nativo_compartido_mapa_cas);
    }
}

/// `_compartido_texto_nuevo(texto)` -> handle de celda compartida de texto.
pub fn nativo_compartido_texto_nuevo(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    let inicial = match args.first() {
        Some(v) => obtener_texto(vm, *v)?,
        None => String::new(),
    };
    let mut celdas = TEXTOS
        .lock()
        .map_err(|e| ErrFast::TipoInv(format!("compartido_error_interno: {e}")))?;
    let handle = celdas.len();
    celdas.push(inicial);
    Ok(ValorFast::entero(handle as i64))
}

/// `_compartido_texto_obtener(handle)` -> texto actual (copia en la VM actual).
pub fn nativo_compartido_texto_obtener(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    let idx = indice_de(args, "_compartido_texto_obtener")?;
    let celdas = TEXTOS
        .lock()
        .map_err(|e| ErrFast::TipoInv(format!("compartido_error_interno: {e}")))?;
    let valor = celdas.get(idx).cloned().ok_or_else(|| {
        ErrFast::TipoInv(format!(
            "_compartido_texto_obtener: handle inexistente ({idx})"
        ))
    })?;
    let indice = vm.reservar_texto(Arc::from(valor.as_str()));
    Ok(ValorFast::texto(indice))
}

/// `_compartido_texto_fijar(handle, texto)` -> texto anterior.
pub fn nativo_compartido_texto_fijar(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.len() < 2 {
        return Err(ErrFast::TipoInv(
            "_compartido_texto_fijar requiere 2 argumentos: handle, texto".into(),
        ));
    }
    let idx = indice_de(&args[..1], "_compartido_texto_fijar")?;
    let nuevo = obtener_texto(vm, args[1])?;
    let mut celdas = TEXTOS
        .lock()
        .map_err(|e| ErrFast::TipoInv(format!("compartido_error_interno: {e}")))?;
    let celda = celdas.get_mut(idx).ok_or_else(|| {
        ErrFast::TipoInv(format!(
            "_compartido_texto_fijar: handle inexistente ({idx})"
        ))
    })?;
    let anterior = std::mem::replace(celda, nuevo);
    let indice = vm.reservar_texto(Arc::from(anterior.as_str()));
    Ok(ValorFast::texto(indice))
}

fn mapa_idx(args: &[ValorFast], nombre: &str) -> Result<usize, ErrFast> {
    indice_de(args, nombre)
}

pub fn nativo_compartido_mapa_nuevo(
    _vm: &mut dyn Anfitrion,
    _args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    let mut m = MAPAS
        .lock()
        .map_err(|e| ErrFast::TipoInv(format!("compartido_error_interno: {e}")))?;
    let h = m.len();
    m.push(HashMap::new());
    Ok(ValorFast::entero(h as i64))
}

pub fn nativo_compartido_mapa_fijar(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.len() < 3 {
        return Err(ErrFast::TipoInv(
            "_compartido_mapa_fijar requiere 3 args".into(),
        ));
    }
    let idx = mapa_idx(&args[..1], "_compartido_mapa_fijar")?;
    let k = obtener_texto(vm, args[1])?;
    let v = obtener_texto(vm, args[2])?;
    let mut m = MAPAS
        .lock()
        .map_err(|e| ErrFast::TipoInv(format!("compartido_error_interno: {e}")))?;
    let mapa = m
        .get_mut(idx)
        .ok_or_else(|| ErrFast::TipoInv("_compartido_mapa_fijar: handle inexistente".into()))?;
    let ant = mapa.insert(k, v).unwrap_or_default();
    let indice = vm.reservar_texto(Arc::from(ant.as_str()));
    Ok(ValorFast::texto(indice))
}

pub fn nativo_compartido_mapa_obtener(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.len() < 2 {
        return Err(ErrFast::TipoInv(
            "_compartido_mapa_obtener requiere 2 args".into(),
        ));
    }
    let idx = mapa_idx(&args[..1], "_compartido_mapa_obtener")?;
    let k = obtener_texto(vm, args[1])?;
    let m = MAPAS
        .lock()
        .map_err(|e| ErrFast::TipoInv(format!("compartido_error_interno: {e}")))?;
    let mapa = m
        .get(idx)
        .ok_or_else(|| ErrFast::TipoInv("_compartido_mapa_obtener: handle inexistente".into()))?;
    let v = mapa.get(&k).cloned().unwrap_or_default();
    let indice = vm.reservar_texto(Arc::from(v.as_str()));
    Ok(ValorFast::texto(indice))
}

pub fn nativo_compartido_mapa_eliminar(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.len() < 2 {
        return Err(ErrFast::TipoInv(
            "_compartido_mapa_eliminar requiere 2 args".into(),
        ));
    }
    let idx = mapa_idx(&args[..1], "_compartido_mapa_eliminar")?;
    let k = obtener_texto(vm, args[1])?;
    let mut m = MAPAS
        .lock()
        .map_err(|e| ErrFast::TipoInv(format!("compartido_error_interno: {e}")))?;
    let mapa = m
        .get_mut(idx)
        .ok_or_else(|| ErrFast::TipoInv("_compartido_mapa_eliminar: handle inexistente".into()))?;
    Ok(ValorFast::entero(if mapa.remove(&k).is_some() {
        1
    } else {
        0
    }))
}

pub fn nativo_compartido_mapa_largo(
    _vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    let idx = mapa_idx(args, "_compartido_mapa_largo")?;
    let m = MAPAS
        .lock()
        .map_err(|e| ErrFast::TipoInv(format!("compartido_error_interno: {e}")))?;
    let mapa = m
        .get(idx)
        .ok_or_else(|| ErrFast::TipoInv("_compartido_mapa_largo: handle inexistente".into()))?;
    Ok(ValorFast::entero(mapa.len() as i64))
}

pub fn nativo_compartido_mapa_claves(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    let idx = mapa_idx(args, "_compartido_mapa_claves")?;
    let claves: Vec<String> = {
        let m = MAPAS
            .lock()
            .map_err(|e| ErrFast::TipoInv(format!("compartido_error_interno: {e}")))?;
        let mapa = m.get(idx).ok_or_else(|| {
            ErrFast::TipoInv("_compartido_mapa_claves: handle inexistente".into())
        })?;
        mapa.keys().cloned().collect()
    };
    let mut vals = Vec::with_capacity(claves.len());
    for k in claves {
        let i = vm.reservar_texto(Arc::from(k.as_str()));
        vals.push(ValorFast::texto(i));
    }
    let arr = vm.reservar_arr(vals);
    Ok(ValorFast::arreglo(arr))
}

/// `_compartido_mapa_cas(handle, clave, esperado, nuevo)` -> valor anterior.
/// Si el valor actual coincide con `esperado`, lo reemplaza por `nuevo`.
pub fn nativo_compartido_mapa_cas(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.len() < 4 {
        return Err(ErrFast::TipoInv(
            "_compartido_mapa_cas requiere 4 args".into(),
        ));
    }
    let idx = mapa_idx(&args[..1], "_compartido_mapa_cas")?;
    let k = obtener_texto(vm, args[1])?;
    let esperado = obtener_texto(vm, args[2])?;
    let nuevo = obtener_texto(vm, args[3])?;
    let anterior: String = {
        let mut m = MAPAS
            .lock()
            .map_err(|e| ErrFast::TipoInv(format!("compartido_error_interno: {e}")))?;
        let mapa = m
            .get_mut(idx)
            .ok_or_else(|| ErrFast::TipoInv("_compartido_mapa_cas: handle inexistente".into()))?;
        let actual = mapa.get(&k).cloned().unwrap_or_default();
        if actual == esperado {
            mapa.insert(k, nuevo);
        }
        actual
    };
    let i = vm.reservar_texto(Arc::from(anterior.as_str()));
    Ok(ValorFast::texto(i))
}
