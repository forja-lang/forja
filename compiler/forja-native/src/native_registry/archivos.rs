use super::*;

impl NativoRegistro {
    pub fn registrar_archivos(&mut self) {
        // ─── Archivos ────────────────────────────────────────────────────
        self.registrar("_archivo_leer", nativo_archivo_leer);
        self.registrar("_archivo_escribir", nativo_archivo_escribir);
        self.registrar("_archivo_agregar", nativo_archivo_agregar);
        self.registrar("_archivo_existe", nativo_archivo_existe);
        self.registrar("_archivo_eliminar", nativo_archivo_eliminar);
        self.registrar("_archivo_copiar", nativo_archivo_copiar);
        self.registrar("_archivo_mover", nativo_archivo_mover);
        self.registrar("_archivo_tamano", nativo_archivo_tamano);
        self.registrar("_archivo_info", nativo_archivo_informacion);
        // ─── Archivos Binarios ───────────────────────────────────────────
        self.registrar("_archivo_leer_binario", nativo_archivo_leer_binario);
        self.registrar("_archivo_escribir_binario", nativo_archivo_escribir_binario);

        // ─── Directorios ─────────────────────────────────────────────────
        self.registrar("_directorio_crear", nativo_directorio_crear);
        self.registrar("_directorio_eliminar", nativo_directorio_eliminar);
        self.registrar("_directorio_listar", nativo_directorio_listar);
    }
}
pub fn nativo_archivo_leer(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.is_empty() {
        return Err(ErrFast::TipoInv(
            "_archivo_leer requiere 1 argumento: ruta (texto)".into(),
        ));
    }
    let ruta = obtener_texto(vm, args[0])?;
    if ruta.trim().is_empty() {
        return Err(ErrFast::TipoInv(
            "ruta_invalida: la ruta no puede estar vacía".into(),
        ));
    }
    // Verificar sandbox de filesystem (lectura)
    if let Err(e) = vm.sandbox_fs().verificar_lectura(&ruta) {
        return Err(ErrFast::TipoInv(format!("Sandbox: {}", e)));
    }
    match std::fs::read_to_string(&ruta) {
        Ok(contenido) => {
            let indice = vm.reservar_texto(Arc::from(contenido.as_str()));
            Ok(ValorFast::texto(indice))
        }
        // Los módulos de std/archivo esperan el centinela -1 para devolver
        // un `Error(...)`. Un `Err` acá aborta el programa, así que un archivo
        // inexistente mataba el proceso en vez de poder manejarse.
        Err(e) => {
            eprintln!("[archivo] {}: {}", codigo_error_archivo(&e), e);
            Ok(ValorFast::entero(-1))
        }
    }
}

/// `_archivo_agregar(ruta, contenido)` → 0 si agregó, -1 si falló.
///
/// Crea el archivo si no existe. Es lo que hace falta para logs: escribir
/// siempre trunca, así que sin esto no había forma de apilar líneas.
pub fn nativo_archivo_agregar(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.len() < 2 {
        return Err(ErrFast::TipoInv(
            "_archivo_agregar requiere 2 argumentos: ruta (texto), contenido (texto)".into(),
        ));
    }
    let ruta = obtener_texto(vm, args[0])?;
    let contenido = obtener_texto(vm, args[1])?;
    if ruta.trim().is_empty() {
        return Err(ErrFast::TipoInv(
            "ruta_invalida: la ruta no puede estar vacía".into(),
        ));
    }
    if let Err(e) = vm.sandbox_fs().verificar_escritura(&ruta) {
        return Err(ErrFast::TipoInv(format!("Sandbox: {}", e)));
    }
    match std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&ruta)
    {
        Ok(mut archivo) => {
            use std::io::Write;
            match archivo.write_all(contenido.as_bytes()) {
                Ok(_) => Ok(ValorFast::entero(0)),
                Err(_) => Ok(ValorFast::entero(-1)),
            }
        }
        Err(_) => Ok(ValorFast::entero(-1)),
    }
}

pub fn nativo_archivo_escribir(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.len() < 2 {
        return Err(ErrFast::TipoInv(
            "_archivo_escribir requiere 2 argumentos: ruta (texto), contenido (texto)".into(),
        ));
    }
    let ruta = obtener_texto(vm, args[0])?;
    let contenido = obtener_texto(vm, args[1])?;
    if ruta.trim().is_empty() {
        return Err(ErrFast::TipoInv(
            "ruta_invalida: la ruta no puede estar vacía".into(),
        ));
    }
    // Verificar sandbox de filesystem (escritura)
    if let Err(e) = vm.sandbox_fs().verificar_escritura(&ruta) {
        return Err(ErrFast::TipoInv(format!("Sandbox: {}", e)));
    }
    match std::fs::write(&ruta, contenido.as_bytes()) {
        Ok(()) => Ok(ValorFast::entero(0i64)),
        // Los módulos de std/archivo esperan el centinela -1 para devolver
        // un `Error(...)`. Un `Err` acá aborta el programa, así que un archivo
        // inexistente mataba el proceso en vez de poder manejarse.
        Err(e) => {
            eprintln!("[archivo] {}: {}", codigo_error_archivo(&e), e);
            Ok(ValorFast::entero(-1))
        }
    }
}

pub fn nativo_archivo_existe(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.is_empty() {
        return Err(ErrFast::TipoInv(
            "_archivo_existe requiere 1 argumento: ruta (texto)".into(),
        ));
    }
    let ruta = obtener_texto(vm, args[0])?;
    if vm.sandbox_fs().verificar_lectura(&ruta).is_err() {
        return Ok(ValorFast::booleano(false));
    }
    Ok(ValorFast::booleano(std::path::Path::new(&ruta).exists()))
}

pub fn nativo_archivo_eliminar(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.is_empty() {
        return Err(ErrFast::TipoInv(
            "_archivo_eliminar requiere 1 argumento: ruta (texto)".into(),
        ));
    }
    let ruta = obtener_texto(vm, args[0])?;
    if ruta.trim().is_empty() {
        return Err(ErrFast::TipoInv(
            "ruta_invalida: la ruta no puede estar vacía".into(),
        ));
    }
    if let Err(e) = vm.sandbox_fs().verificar_escritura(&ruta) {
        return Err(ErrFast::TipoInv(format!("Sandbox: {}", e)));
    }
    match std::fs::remove_file(&ruta) {
        Ok(()) => Ok(ValorFast::entero(0i64)),
        // Los módulos de std/archivo esperan el centinela -1 para devolver
        // un `Error(...)`. Un `Err` acá aborta el programa, así que un archivo
        // inexistente mataba el proceso en vez de poder manejarse.
        Err(e) => {
            eprintln!("[archivo] {}: {}", codigo_error_archivo(&e), e);
            Ok(ValorFast::entero(-1))
        }
    }
}

pub fn nativo_archivo_copiar(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.len() < 2 {
        return Err(ErrFast::TipoInv(
            "_archivo_copiar requiere 2 argumentos: origen (texto), destino (texto)".into(),
        ));
    }
    let origen = obtener_texto(vm, args[0])?;
    let destino = obtener_texto(vm, args[1])?;
    if origen.trim().is_empty() || destino.trim().is_empty() {
        return Err(ErrFast::TipoInv(
            "ruta_invalida: las rutas no pueden estar vacías".into(),
        ));
    }
    if let Err(e) = vm.sandbox_fs().verificar_lectura(&origen) {
        return Err(ErrFast::TipoInv(format!("Sandbox: {}", e)));
    }
    if let Err(e) = vm.sandbox_fs().verificar_escritura(&destino) {
        return Err(ErrFast::TipoInv(format!("Sandbox: {}", e)));
    }
    match std::fs::copy(&origen, &destino) {
        Ok(_) => Ok(ValorFast::entero(0i64)),
        // Los módulos de std/archivo esperan el centinela -1 para devolver
        // un `Error(...)`. Un `Err` acá aborta el programa, así que un archivo
        // inexistente mataba el proceso en vez de poder manejarse.
        Err(e) => {
            eprintln!("[archivo] {}: {}", codigo_error_archivo(&e), e);
            Ok(ValorFast::entero(-1))
        }
    }
}

pub fn nativo_archivo_mover(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.len() < 2 {
        return Err(ErrFast::TipoInv(
            "_archivo_mover requiere 2 argumentos: origen (texto), destino (texto)".into(),
        ));
    }
    let origen = obtener_texto(vm, args[0])?;
    let destino = obtener_texto(vm, args[1])?;
    if origen.trim().is_empty() || destino.trim().is_empty() {
        return Err(ErrFast::TipoInv(
            "ruta_invalida: las rutas no pueden estar vacías".into(),
        ));
    }
    if let Err(e) = vm.sandbox_fs().verificar_lectura(&origen) {
        return Err(ErrFast::TipoInv(format!("Sandbox: {}", e)));
    }
    if let Err(e) = vm.sandbox_fs().verificar_escritura(&destino) {
        return Err(ErrFast::TipoInv(format!("Sandbox: {}", e)));
    }
    match std::fs::rename(&origen, &destino) {
        Ok(()) => Ok(ValorFast::entero(0i64)),
        // Los módulos de std/archivo esperan el centinela -1 para devolver
        // un `Error(...)`. Un `Err` acá aborta el programa, así que un archivo
        // inexistente mataba el proceso en vez de poder manejarse.
        Err(e) => {
            eprintln!("[archivo] {}: {}", codigo_error_archivo(&e), e);
            Ok(ValorFast::entero(-1))
        }
    }
}

pub fn nativo_archivo_tamano(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.is_empty() {
        return Err(ErrFast::TipoInv(
            "_archivo_tamano requiere 1 argumento: ruta (texto)".into(),
        ));
    }
    let ruta = obtener_texto(vm, args[0])?;
    if ruta.trim().is_empty() {
        return Err(ErrFast::TipoInv(
            "ruta_invalida: la ruta no puede estar vacía".into(),
        ));
    }
    if let Err(e) = vm.sandbox_fs().verificar_lectura(&ruta) {
        return Err(ErrFast::TipoInv(format!("Sandbox: {}", e)));
    }
    match std::fs::metadata(&ruta) {
        Ok(meta) => {
            let tamano = meta.len() as i64;
            Ok(ValorFast::entero(tamano))
        }
        // Los módulos de std/archivo esperan el centinela -1 para devolver
        // un `Error(...)`. Un `Err` acá aborta el programa, así que un archivo
        // inexistente mataba el proceso en vez de poder manejarse.
        Err(e) => {
            eprintln!("[archivo] {}: {}", codigo_error_archivo(&e), e);
            Ok(ValorFast::entero(-1))
        }
    }
}

pub fn nativo_directorio_crear(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.is_empty() {
        return Err(ErrFast::TipoInv(
            "_directorio_crear requiere 1 argumento: ruta (texto)".into(),
        ));
    }
    let ruta = obtener_texto(vm, args[0])?;
    if ruta.trim().is_empty() {
        return Err(ErrFast::TipoInv(
            "ruta_invalida: la ruta no puede estar vacía".into(),
        ));
    }
    if let Err(e) = vm.sandbox_fs().verificar_escritura(&ruta) {
        return Err(ErrFast::TipoInv(format!("Sandbox: {}", e)));
    }
    match std::fs::create_dir_all(&ruta) {
        Ok(()) => Ok(ValorFast::entero(0i64)),
        // Los módulos de std/archivo esperan el centinela -1 para devolver
        // un `Error(...)`. Un `Err` acá aborta el programa, así que un archivo
        // inexistente mataba el proceso en vez de poder manejarse.
        Err(e) => {
            eprintln!("[archivo] {}: {}", codigo_error_archivo(&e), e);
            Ok(ValorFast::entero(-1))
        }
    }
}

pub fn nativo_directorio_eliminar(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.is_empty() {
        return Err(ErrFast::TipoInv(
            "_directorio_eliminar requiere 1 argumento: ruta (texto)".into(),
        ));
    }
    let ruta = obtener_texto(vm, args[0])?;
    if ruta.trim().is_empty() {
        return Err(ErrFast::TipoInv(
            "ruta_invalida: la ruta no puede estar vacía".into(),
        ));
    }
    if let Err(e) = vm.sandbox_fs().verificar_escritura(&ruta) {
        return Err(ErrFast::TipoInv(format!("Sandbox: {}", e)));
    }
    match std::fs::remove_dir_all(&ruta) {
        Ok(()) => Ok(ValorFast::entero(0i64)),
        // Los módulos de std/archivo esperan el centinela -1 para devolver
        // un `Error(...)`. Un `Err` acá aborta el programa, así que un archivo
        // inexistente mataba el proceso en vez de poder manejarse.
        Err(e) => {
            eprintln!("[archivo] {}: {}", codigo_error_archivo(&e), e);
            Ok(ValorFast::entero(-1))
        }
    }
}

pub fn nativo_directorio_listar(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.is_empty() {
        return Err(ErrFast::TipoInv(
            "_directorio_listar requiere 1 argumento: ruta (texto)".into(),
        ));
    }
    let ruta = obtener_texto(vm, args[0])?;
    if ruta.trim().is_empty() {
        return Err(ErrFast::TipoInv(
            "ruta_invalida: la ruta no puede estar vacía".into(),
        ));
    }
    if let Err(e) = vm.sandbox_fs().verificar_lectura(&ruta) {
        return Err(ErrFast::TipoInv(format!("Sandbox: {}", e)));
    }
    match std::fs::read_dir(&ruta) {
        Ok(entradas) => {
            let mut nombres = Vec::new();
            for entrada in entradas.flatten() {
                if let Some(nombre) = entrada.file_name().to_str() {
                    nombres.push(nombre.to_string());
                }
            }
            let resultado = nombres.join("\n");
            let indice = vm.reservar_texto(Arc::from(resultado.as_str()));
            Ok(ValorFast::texto(indice))
        }
        // Los módulos de std/archivo esperan el centinela -1 para devolver
        // un `Error(...)`. Un `Err` acá aborta el programa, así que un archivo
        // inexistente mataba el proceso en vez de poder manejarse.
        Err(e) => {
            eprintln!("[archivo] {}: {}", codigo_error_archivo(&e), e);
            Ok(ValorFast::entero(-1))
        }
    }
}

pub fn nativo_archivo_informacion(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.is_empty() {
        return Err(ErrFast::TipoInv(
            "_archivo_info requiere 1 argumento: ruta (texto)".into(),
        ));
    }
    let ruta = obtener_texto(vm, args[0])?;
    if ruta.trim().is_empty() {
        return Err(ErrFast::TipoInv(
            "ruta_invalida: la ruta no puede estar vacía".into(),
        ));
    }
    if let Err(e) = vm.sandbox_fs().verificar_lectura(&ruta) {
        return Err(ErrFast::TipoInv(format!("Sandbox: {}", e)));
    }
    match std::fs::metadata(&ruta) {
        Ok(meta) => {
            let modificado = meta
                .modified()
                .map(|t| {
                    t.duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_secs().to_string())
                        .unwrap_or_else(|_| "0".to_string())
                })
                .unwrap_or_else(|_| "0".to_string());
            let informacion = format!(
                "tamano:{};es_directorio:{};es_archivo:{};permisos:{};modificado:{}",
                meta.len(),
                meta.is_dir(),
                meta.is_file(),
                if meta.permissions().readonly() {
                    "solo_lectura"
                } else {
                    "lectura_escritura"
                },
                modificado
            );
            let indice = vm.reservar_texto(Arc::from(informacion.as_str()));
            Ok(ValorFast::texto(indice))
        }
        // Los módulos de std/archivo esperan el centinela -1 para devolver
        // un `Error(...)`. Un `Err` acá aborta el programa, así que un archivo
        // inexistente mataba el proceso en vez de poder manejarse.
        Err(e) => {
            eprintln!("[archivo] {}: {}", codigo_error_archivo(&e), e);
            Ok(ValorFast::entero(-1))
        }
    }
}

// ─── Archivos Binarios ─────────────────────────────────────────────

/// Lee un archivo como bytes y retorna su contenido como hexadecimal
/// args[0]: ruta (Texto)
/// Retorna: contenido del archivo en hexadecimal (Texto)
pub fn nativo_archivo_leer_binario(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.is_empty() {
        return Err(ErrFast::TipoInv(
            "_archivo_leer_binario requiere 1 argumento: ruta (texto)".into(),
        ));
    }
    let ruta = obtener_texto(vm, args[0])?;
    if ruta.trim().is_empty() {
        return Err(ErrFast::TipoInv(
            "ruta_invalida: la ruta no puede estar vacía".into(),
        ));
    }
    if let Err(e) = vm.sandbox_fs().verificar_lectura(&ruta) {
        return Err(ErrFast::TipoInv(format!("Sandbox: {}", e)));
    }
    match std::fs::read(&ruta) {
        Ok(octetos) => {
            let hex_texto = octetos
                .iter()
                .map(|b| format!("{:02x}", b))
                .collect::<String>();
            let indice = vm.reservar_texto(Arc::from(hex_texto.as_str()));
            Ok(ValorFast::texto(indice))
        }
        // Los módulos de std/archivo esperan el centinela -1 para devolver
        // un `Error(...)`. Un `Err` acá aborta el programa, así que un archivo
        // inexistente mataba el proceso en vez de poder manejarse.
        Err(e) => {
            eprintln!("[archivo] {}: {}", codigo_error_archivo(&e), e);
            Ok(ValorFast::entero(-1))
        }
    }
}

/// Escribe bytes (desde hexadecimal) a un archivo
/// args[0]: ruta (Texto)
/// args[1]: contenido_hex (Texto) - datos en hexadecimal
/// Retorna: 0 si éxito, -1 si error
pub fn nativo_archivo_escribir_binario(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.len() < 2 {
        return Err(ErrFast::TipoInv(
            "_archivo_escribir_binario requiere 2 argumentos: ruta (texto), contenido_hex (texto)"
                .into(),
        ));
    }
    let ruta = obtener_texto(vm, args[0])?;
    let hex_texto = obtener_texto(vm, args[1])?;
    if ruta.trim().is_empty() {
        return Err(ErrFast::TipoInv(
            "ruta_invalida: la ruta no puede estar vacía".into(),
        ));
    }
    if let Err(e) = vm.sandbox_fs().verificar_escritura(&ruta) {
        return Err(ErrFast::TipoInv(format!("Sandbox: {}", e)));
    }
    // Decodificar hex a bytes (error claro si no es hex válido)
    let octetos = hex_a_bytes(&hex_texto)?;
    match std::fs::write(&ruta, &octetos) {
        Ok(()) => Ok(ValorFast::entero(0i64)),
        // Los módulos de std/archivo esperan el centinela -1 para devolver
        // un `Error(...)`. Un `Err` acá aborta el programa, así que un archivo
        // inexistente mataba el proceso en vez de poder manejarse.
        Err(e) => {
            eprintln!("[archivo] {}: {}", codigo_error_archivo(&e), e);
            Ok(ValorFast::entero(-1))
        }
    }
}
