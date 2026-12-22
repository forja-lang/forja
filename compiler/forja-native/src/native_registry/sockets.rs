use super::*;

impl NativoRegistro {
    pub fn registrar_sockets(&mut self) {
        // ─── TCP Cliente ─────────────────────────────────────────────────
        self.registrar("_socket_tcp_conectar", nativo_socket_tcp_conectar);
        self.registrar("_socket_enviar", nativo_socket_enviar);
        self.registrar("_socket_enviar_b64", nativo_socket_enviar_b64);
        self.registrar("_socket_recibir", nativo_socket_recibir);
        self.registrar("_socket_recibir_binario", nativo_socket_recibir_binario);
        self.registrar("_socket_cerrar", nativo_socket_cerrar);
        self.registrar("_socket_activo", nativo_socket_activo);
        self.registrar("_socket_fijar_timeout", nativo_socket_fijar_timeout);
        self.registrar("_socket_direccion_local", nativo_socket_direccion_local);
        self.registrar("_socket_direccion_remota", nativo_socket_direccion_remota);

        // ─── TCP Servidor ─────────────────────────────────────────────────
        self.registrar("_socket_tcp_escuchar", nativo_socket_tcp_escuchar);
        self.registrar("_socket_aceptar", nativo_socket_aceptar);
        self.registrar("_socket_aceptar_timeout", nativo_socket_aceptar_timeout);

        // ─── UDP ─────────────────────────────────────────────────────────
        self.registrar("_socket_udp_escuchar", nativo_socket_udp_escuchar);
        self.registrar("_socket_udp_enviar", nativo_socket_udp_enviar);
        self.registrar("_socket_udp_recibir", nativo_socket_udp_recibir);
        self.registrar(
            "_socket_udp_enviar_binario",
            nativo_socket_udp_enviar_binario,
        );
        self.registrar(
            "_socket_udp_recibir_binario",
            nativo_socket_udp_recibir_binario,
        );

        // ─── BitTorrent P2P ──────────────────────────────────────────────
        self.registrar("_bt_handshake", nativo_bt_handshake);
        self.registrar("_bt_recibir_mensaje", nativo_bt_recibir_mensaje);
        self.registrar("_bt_enviar_mensaje", nativo_bt_enviar_mensaje);
    }
}

/// Verifica el sandbox de red antes de una conexión.
/// Si el sandbox bloquea la operación, retorna un error con mensaje claro.
pub fn verificar_sandbox_red(
    vm: &mut dyn Anfitrion,
    anfitrion: &str,
    puerto: u16,
) -> Result<(), ErrFast> {
    vm.sandbox()
        .verificar_conexion(anfitrion, puerto)
        .map_err(|mensaje| ErrFast::TipoInv(format!("sandbox_red: {}", mensaje)))
}

/// Verifica el sandbox de red mirando solo el host (sin puerto).
///
/// Para resolver DNS, ping y DoH: no abren un puerto de la lista en la
/// conexión, así que aplicar la restricción de puertos ahí bloqueaba hosts
/// permitidos.
pub fn verificar_sandbox_anfitrion(vm: &mut dyn Anfitrion, anfitrion: &str) -> Result<(), ErrFast> {
    vm.sandbox()
        .verificar_anfitrion(anfitrion)
        .map_err(|mensaje| ErrFast::TipoInv(format!("sandbox_red: {}", mensaje)))
}

pub fn nativo_socket_tcp_conectar(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.len() < 2 {
        return Err(ErrFast::TipoInv(
            "_socket_tcp_conectar requiere 2 argumentos: direccion (texto), puerto (entero)".into(),
        ));
    }

    let direccion = obtener_texto(vm, args[0])?;
    let puerto = obtener_entero(args[1])?;

    if !(1..=65535).contains(&puerto) {
        return Err(ErrFast::TipoInv(format!(
            "direccion_invalida: puerto {} fuera de rango (1-65535)",
            puerto
        )));
    }

    // Verificar sandbox con el hostname ANTES de DNS
    verificar_sandbox_red(vm, &direccion, puerto as u16)?;

    let addr = match resolver_direccion(&direccion, puerto as u16) {
        Ok(a) => a,
        Err(mensaje) => return Err(ErrFast::TipoInv(format!("direccion_invalida: {}", mensaje))),
    };

    // Verificar sandbox con la IP resuelta DESPUÉS de DNS (evita DNS rebinding)
    let ip_resuelta = addr.ip().to_string();
    verificar_sandbox_red(vm, &ip_resuelta, puerto as u16)?;

    match std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_secs(3)) {
        Ok(stream) => {
            let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(3)));
            let _ = stream.set_write_timeout(Some(std::time::Duration::from_secs(3)));

            let socket_idx = vm.socket_reservar(SocketState::nuevo_tcp_stream(stream));
            let val = crear_valor_socket(vm, socket_idx);
            Ok(val)
        }
        Err(e) => {
            let error_tipo = match e.kind() {
                std::io::ErrorKind::ConnectionRefused => "conexion_rechazada",
                std::io::ErrorKind::TimedOut => "tiempo_agotado",
                std::io::ErrorKind::AddrNotAvailable => "direccion_invalida",
                std::io::ErrorKind::PermissionDenied => "permiso_denegado",
                std::io::ErrorKind::InvalidInput => "direccion_invalida",
                _ => "error_interno",
            };
            Err(ErrFast::TipoInv(format!("{}: {}", error_tipo, e)))
        }
    }
}

pub fn nativo_socket_enviar(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.len() < 2 {
        return Err(ErrFast::TipoInv(
            "_socket_enviar requiere 2 argumentos: socket, datos (texto)".into(),
        ));
    }

    let socket_idx = extraer_indice_socket(vm, args[0])?;
    let datos = obtener_texto(vm, args[1])?;
    #[cfg(feature = "h2-tls")]
    if let Some(r) = crate::native_h2_tls::tls_socket_escribir(socket_idx, datos.as_bytes()) {
        return match r {
            Ok(n) => Ok(ValorFast::entero(n as i64)),
            Err(e) => Err(ErrFast::TipoInv(format!("tls_error: {}", e))),
        };
    }

    if !vm.socket_obtener(socket_idx).connected {
        return Err(ErrFast::TipoInv(
            "socket_cerrado: el socket no está conectado".into(),
        ));
    }

    let stream_arc = match &vm.socket_obtener(socket_idx).tcp_stream {
        Some(arc) => Arc::clone(arc),
        None => {
            return Err(ErrFast::TipoInv(
                "error_interno: el socket no es TCP".into(),
            ))
        }
    };

    let mut stream = stream_arc.lock().unwrap();
    match stream.write_all(datos.as_bytes()) {
        Ok(()) => Ok(ValorFast::entero(datos.len() as i64)),
        Err(e) => Err(ErrFast::TipoInv(format!("error_interno: {}", e))),
    }
}

/// Escribe bytes binarios decodificados de Base64 por el socket TCP.
pub fn nativo_socket_enviar_b64(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.len() < 2 {
        return Err(ErrFast::TipoInv(
            "_socket_enviar_b64 requiere 2 argumentos: socket, datos_b64 (texto)".into(),
        ));
    }
    let socket_idx = extraer_indice_socket(vm, args[0])?;
    let texto = obtener_texto(vm, args[1])?;
    let datos = crate::base64::b64_decodificar(&texto)
        .map_err(|_| ErrFast::TipoInv("base64_invalido: datos para _socket_enviar_b64".into()))?;
    #[cfg(feature = "h2-tls")]
    if let Some(r) = crate::native_h2_tls::tls_socket_escribir(socket_idx, &datos) {
        return match r {
            Ok(n) => Ok(ValorFast::entero(n as i64)),
            Err(e) => Err(ErrFast::TipoInv(format!("tls_error: {}", e))),
        };
    }
    if !vm.socket_obtener(socket_idx).connected {
        return Err(ErrFast::TipoInv(
            "socket_cerrado: el socket no está conectado".into(),
        ));
    }
    let stream_arc = match &vm.socket_obtener(socket_idx).tcp_stream {
        Some(arc) => Arc::clone(arc),
        None => {
            return Err(ErrFast::TipoInv(
                "error_interno: el socket no es TCP".into(),
            ))
        }
    };
    let mut stream = stream_arc.lock().unwrap();
    match stream.write_all(&datos) {
        Ok(()) => Ok(ValorFast::entero(datos.len() as i64)),
        Err(e) => Err(ErrFast::TipoInv(format!("error_interno: {}", e))),
    }
}

pub fn nativo_socket_recibir(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.len() < 2 {
        return Err(ErrFast::TipoInv(
            "_socket_recibir requiere 2 argumentos: socket, buffer_tamano (entero)".into(),
        ));
    }

    let socket_idx = extraer_indice_socket(vm, args[0])?;
    let buffer_tamano = obtener_entero(args[1])?;
    let buffer_tamano = buffer_tamano.clamp(1, 65536) as usize;
    #[cfg(feature = "h2-tls")]
    if let Some(r) = crate::native_h2_tls::tls_socket_leer(socket_idx, buffer_tamano) {
        let buf = r.map_err(|e| ErrFast::TipoInv(format!("tls_error: {}", e)))?;
        let datos = String::from_utf8_lossy(&buf).to_string();
        return Ok(ValorFast::texto(vm.reservar_texto(datos.into())));
    }

    if !vm.socket_obtener(socket_idx).connected {
        return Err(ErrFast::TipoInv(
            "socket_cerrado: el socket no está conectado".into(),
        ));
    }

    let stream_arc = match &vm.socket_obtener(socket_idx).tcp_stream {
        Some(arc) => Arc::clone(arc),
        None => {
            return Err(ErrFast::TipoInv(
                "error_interno: el socket no es TCP".into(),
            ))
        }
    };

    let mut stream = stream_arc.lock().unwrap();
    let mut buffer = vec![0u8; buffer_tamano];
    match stream.read(&mut buffer) {
        Ok(0) => {
            drop(stream);
            vm.socket_obtener_mut(socket_idx).connected = false;
            let indice = vm.reservar_texto(Arc::from(""));
            Ok(ValorFast::texto(indice))
        }
        Ok(n) => {
            let datos = String::from_utf8_lossy(&buffer[..n]).to_string();
            let indice = vm.reservar_texto(Arc::from(datos.as_str()));
            Ok(ValorFast::texto(indice))
        }
        Err(e)
            if e.kind() == std::io::ErrorKind::WouldBlock
                || e.kind() == std::io::ErrorKind::TimedOut
                || e.kind() == std::io::ErrorKind::ConnectionReset
                || e.kind() == std::io::ErrorKind::BrokenPipe =>
        {
            drop(stream);
            let indice = vm.reservar_texto(Arc::from(""));
            Ok(ValorFast::texto(indice))
        }
        Err(e) => Err(ErrFast::TipoInv(format!("error_interno: {}", e))),
    }
}

/// Recibe datos raw de un socket TCP y retorna como hexadecimal (sin pérdida UTF-8)
/// args[0]: socket
/// args[1]: buffer_tamano (entero)
/// Retorna: datos en hexadecimal (Texto), cadena vacía si conexión cerrada
pub fn nativo_socket_recibir_binario(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.len() < 2 {
        return Err(ErrFast::TipoInv(
            "_socket_recibir_binario requiere 2 argumentos: socket, buffer_tamano (entero)".into(),
        ));
    }

    let socket_idx = extraer_indice_socket(vm, args[0])?;
    let buffer_tamano = obtener_entero(args[1])?;
    let buffer_tamano = buffer_tamano.clamp(1, 65536) as usize;

    if !vm.socket_obtener(socket_idx).connected {
        return Err(ErrFast::TipoInv(
            "socket_cerrado: el socket no está conectado".into(),
        ));
    }

    let stream_arc = match &vm.socket_obtener(socket_idx).tcp_stream {
        Some(arc) => Arc::clone(arc),
        None => {
            return Err(ErrFast::TipoInv(
                "error_interno: el socket no es TCP".into(),
            ))
        }
    };

    let mut stream = stream_arc.lock().unwrap();
    let mut buffer = vec![0u8; buffer_tamano];
    match stream.read(&mut buffer) {
        Ok(0) => {
            drop(stream);
            vm.socket_obtener_mut(socket_idx).connected = false;
            let indice = vm.reservar_texto(Arc::from(""));
            Ok(ValorFast::texto(indice))
        }
        Ok(n) => {
            let hex_texto = buffer[..n]
                .iter()
                .map(|b| format!("{:02x}", b))
                .collect::<String>();
            let indice = vm.reservar_texto(Arc::from(hex_texto.as_str()));
            Ok(ValorFast::texto(indice))
        }
        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
            drop(stream);
            let indice = vm.reservar_texto(Arc::from(""));
            Ok(ValorFast::texto(indice))
        }
        Err(e) => Err(ErrFast::TipoInv(format!("error_interno: {}", e))),
    }
}

pub fn nativo_socket_cerrar(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.is_empty() {
        return Err(ErrFast::TipoInv(
            "_socket_cerrar requiere 1 argumento: socket".into(),
        ));
    }
    let socket_idx = extraer_indice_socket(vm, args[0])?;
    #[cfg(feature = "h2-tls")]
    crate::native_h2_tls::tls_socket_cerrar(socket_idx);
    vm.socket_cerrar(socket_idx);
    Ok(ValorFast::nulo())
}

pub fn nativo_socket_activo(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.is_empty() {
        return Err(ErrFast::TipoInv(
            "_socket_activo requiere 1 argumento: socket".into(),
        ));
    }
    let socket_idx = extraer_indice_socket(vm, args[0])?;
    #[cfg(feature = "h2-tls")]
    if let Some(a) = crate::native_h2_tls::tls_socket_activo(socket_idx) {
        return Ok(ValorFast::booleano(a));
    }
    let state = vm.socket_obtener(socket_idx);
    Ok(ValorFast::booleano(state.connected))
}

pub fn nativo_socket_fijar_timeout(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.len() < 2 {
        return Err(ErrFast::TipoInv(
            "_socket_fijar_timeout requiere 2 argumentos: socket, tiempo_ms (entero)".into(),
        ));
    }

    let socket_idx = extraer_indice_socket(vm, args[0])?;
    let tiempo_ms = obtener_entero(args[1])?;
    let timeout = if tiempo_ms > 0 {
        Some(std::time::Duration::from_millis(tiempo_ms as u64))
    } else {
        None
    };

    // Aplicar timeout al stream o socket UDP subyacente
    let state = vm.socket_obtener(socket_idx);
    if let Some(arc) = &state.tcp_stream {
        let stream = arc.clone();
        let stream_guard = stream.lock().unwrap();
        let _ = stream_guard.set_read_timeout(timeout);
        let _ = stream_guard.set_write_timeout(timeout);
    } else if let Some(arc) = &state.udp_socket {
        let udp = arc.clone();
        let udp_guard = udp.lock().unwrap();
        let _ = udp_guard.set_read_timeout(timeout);
        let _ = udp_guard.set_write_timeout(timeout);
    }
    vm.socket_obtener_mut(socket_idx).timeout_ms = if tiempo_ms > 0 {
        Some(tiempo_ms as u64)
    } else {
        None
    };
    Ok(ValorFast::nulo())
}

pub fn nativo_socket_direccion_local(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.is_empty() {
        return Err(ErrFast::TipoInv(
            "_socket_direccion_local requiere 1 argumento: socket".into(),
        ));
    }
    let socket_idx = extraer_indice_socket(vm, args[0])?;
    let state = vm.socket_obtener(socket_idx);
    match &state.local_addr {
        Some(addr) => {
            let indice = vm.reservar_texto(Arc::from(addr.as_str()));
            Ok(ValorFast::texto(indice))
        }
        None => Err(ErrFast::TipoInv(
            "error_interno: no se pudo obtener la dirección local".into(),
        )),
    }
}

pub fn nativo_socket_direccion_remota(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.is_empty() {
        return Err(ErrFast::TipoInv(
            "_socket_direccion_remota requiere 1 argumento: socket".into(),
        ));
    }
    let socket_idx = extraer_indice_socket(vm, args[0])?;
    let state = vm.socket_obtener(socket_idx);
    match &state.peer_addr {
        Some(addr) => {
            let indice = vm.reservar_texto(Arc::from(addr.as_str()));
            Ok(ValorFast::texto(indice))
        }
        None => Err(ErrFast::TipoInv(
            "error_interno: el socket no tiene dirección remota".into(),
        )),
    }
}

// ═════════════════════════════════════════════════════════════════════════
// Funciones Nativas - TCP Servidor
// ═════════════════════════════════════════════════════════════════════════

/// Crea un socket TCP a la escucha (servidor) en el puerto especificado.
/// args[0]: puerto (Entero)
/// args[1]: backlog (Entero, opcional, default 128)
/// Retorna: el índice del socket (Entero) encapsulado en objeto @Socket
pub fn nativo_socket_tcp_escuchar(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.is_empty() {
        return Err(ErrFast::TipoInv(
            "_socket_tcp_escuchar requiere al menos 1 argumento: puerto (entero)".into(),
        ));
    }

    let puerto = obtener_entero(args[0])?;
    if !(1..=65535).contains(&puerto) {
        return Err(ErrFast::TipoInv(format!(
            "direccion_invalida: puerto {} fuera de rango (1-65535)",
            puerto
        )));
    }

    // Verificar sandbox antes de escuchar (bind en 0.0.0.0)
    verificar_sandbox_red(vm, "0.0.0.0", puerto as u16)?;

    let addr: std::net::SocketAddr = match format!("0.0.0.0:{}", puerto).parse() {
        Ok(a) => a,
        Err(e) => return Err(ErrFast::TipoInv(format!("direccion_invalida: {}", e))),
    };

    match std::net::TcpListener::bind(addr) {
        Ok(listener) => {
            // Listener en modo bloqueante para que _socket_aceptar
            // espere hasta que llegue una conexión real
            let _ = listener.set_nonblocking(false);

            let socket_idx = vm.socket_reservar(SocketState::nuevo_tcp_listener(listener));
            let val = crear_valor_socket(vm, socket_idx);
            Ok(val)
        }
        Err(e) => {
            let error_tipo = match e.kind() {
                std::io::ErrorKind::AddrInUse => "direccion_en_uso",
                std::io::ErrorKind::PermissionDenied => "permiso_denegado",
                _ => "error_interno",
            };
            Err(ErrFast::TipoInv(format!("{}: {}", error_tipo, e)))
        }
    }
}

/// Acepta una conexión entrante de un TcpListener.
/// args[0]: socket (objeto Socket, debe ser TcpListener)
/// Retorna: nuevo índice de socket TcpStream (Entero) o -1 si WouldBlock
pub fn nativo_socket_aceptar(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.is_empty() {
        return Err(ErrFast::TipoInv(
            "_socket_aceptar requiere 1 argumento: socket".into(),
        ));
    }

    let socket_idx = extraer_indice_socket(vm, args[0])?;

    // Verificar que sea un TcpListener
    let listener_arc = match &vm.socket_obtener(socket_idx).tcp_listener {
        Some(arc) => Arc::clone(arc),
        None => {
            return Err(ErrFast::TipoInv(
                "error_interno: el socket no es un TcpListener".into(),
            ))
        }
    };

    let listener = listener_arc.lock().unwrap();
    match listener.accept() {
        Ok((stream, _peer_addr)) => {
            let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(30)));
            let _ = stream.set_write_timeout(Some(std::time::Duration::from_secs(30)));

            let nuevo_idx = vm.socket_reservar(SocketState::nuevo_tcp_stream(stream));
            let val = crear_valor_socket(vm, nuevo_idx);
            Ok(val)
        }
        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => Ok(ValorFast::entero(-1i64)),
        Err(e) => Err(ErrFast::TipoInv(format!("error_interno: {}", e))),
    }
}

/// Acepta con espera máxima `ms`; devuelve -1 si venció sin conexión.
/// Permite que el bucle del servidor revise apagado/señales sin bloquearse.
pub fn nativo_socket_aceptar_timeout(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.len() < 2 {
        return Err(ErrFast::TipoInv(
            "_socket_aceptar_timeout requiere 2 argumentos: socket, ms".into(),
        ));
    }
    let socket_idx = extraer_indice_socket(vm, args[0])?;
    let ms = obtener_entero(args[1])?.max(0) as u64;
    let listener_arc = match &vm.socket_obtener(socket_idx).tcp_listener {
        Some(arc) => Arc::clone(arc),
        None => {
            return Err(ErrFast::TipoInv(
                "error_interno: el socket no es un TcpListener".into(),
            ))
        }
    };
    let listener = listener_arc.lock().unwrap();
    let _ = listener.set_nonblocking(true);
    let limite = std::time::Instant::now() + std::time::Duration::from_millis(ms);
    loop {
        match listener.accept() {
            Ok((stream, _peer_addr)) => {
                let _ = listener.set_nonblocking(false);
                // En Windows el stream aceptado hereda el modo no bloqueante
                // del listener; sin esto el keep-alive leía WouldBlock y cerraba.
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(30)));
                let _ = stream.set_write_timeout(Some(std::time::Duration::from_secs(30)));
                let nuevo_idx = vm.socket_reservar(SocketState::nuevo_tcp_stream(stream));
                let val = crear_valor_socket(vm, nuevo_idx);
                return Ok(val);
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                if std::time::Instant::now() >= limite {
                    let _ = listener.set_nonblocking(false);
                    return Ok(ValorFast::entero(-1i64));
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(e) => {
                let _ = listener.set_nonblocking(false);
                return Err(ErrFast::TipoInv(format!("error_interno: {}", e)));
            }
        }
    }
}

// ═════════════════════════════════════════════════════════════════════════
// Funciones Nativas - UDP
// ═════════════════════════════════════════════════════════════════════════

/// Crea un socket UDP a la escucha (bind) en el puerto especificado.
pub fn nativo_socket_udp_escuchar(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.is_empty() {
        return Err(ErrFast::TipoInv(
            "_socket_udp_escuchar requiere al menos 1 argumento: puerto (entero)".into(),
        ));
    }

    let puerto = obtener_entero(args[0])?;
    if !(0..=65535).contains(&puerto) {
        return Err(ErrFast::TipoInv(format!(
            "direccion_invalida: puerto {} fuera de rango (0-65535)",
            puerto
        )));
    }

    // Verificar sandbox antes de escuchar (bind UDP en 0.0.0.0)
    verificar_sandbox_red(vm, "0.0.0.0", puerto as u16)?;

    let addr: std::net::SocketAddr = match format!("0.0.0.0:{}", puerto).parse() {
        Ok(a) => a,
        Err(e) => return Err(ErrFast::TipoInv(format!("direccion_invalida: {}", e))),
    };

    match std::net::UdpSocket::bind(addr) {
        Ok(socket) => {
            let _ = socket.set_nonblocking(false);
            let _ = socket.set_read_timeout(Some(std::time::Duration::from_secs(2)));

            let socket_idx = vm.socket_reservar(SocketState::nuevo_udp_socket(socket));
            let val = crear_valor_socket(vm, socket_idx);
            Ok(val)
        }
        Err(e) => {
            let error_tipo = match e.kind() {
                std::io::ErrorKind::AddrInUse => "direccion_en_uso",
                std::io::ErrorKind::PermissionDenied => "permiso_denegado",
                _ => "error_interno",
            };
            Err(ErrFast::TipoInv(format!("{}: {}", error_tipo, e)))
        }
    }
}

/// Envía datos a través de un socket UDP.
pub fn nativo_socket_udp_enviar(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.len() < 4 {
        return Err(ErrFast::TipoInv(
            "_socket_udp_enviar requiere 4 argumentos: socket, datos, direccion, puerto".into(),
        ));
    }

    let socket_idx = extraer_indice_socket(vm, args[0])?;
    let datos = obtener_texto(vm, args[1])?;
    let direccion = obtener_texto(vm, args[2])?;
    let puerto = obtener_entero(args[3])?;

    if !(1..=65535).contains(&puerto) {
        return Err(ErrFast::TipoInv(format!(
            "direccion_invalida: puerto {} fuera de rango (1-65535)",
            puerto
        )));
    }

    // Verificar sandbox antes de enviar UDP (hostname)
    verificar_sandbox_red(vm, &direccion, puerto as u16)?;

    let socket_arc = match &vm.socket_obtener(socket_idx).udp_socket {
        Some(arc) => Arc::clone(arc),
        None => {
            return Err(ErrFast::TipoInv(
                "error_interno: el socket no es UDP".into(),
            ))
        }
    };

    let destino = match resolver_direccion(&direccion, puerto as u16) {
        Ok(a) => a,
        Err(mensaje) => return Err(ErrFast::TipoInv(format!("direccion_invalida: {}", mensaje))),
    };

    // Verificar sandbox con la IP resuelta (evita DNS rebinding)
    let ip_resuelta = destino.ip().to_string();
    verificar_sandbox_red(vm, &ip_resuelta, puerto as u16)?;

    let socket = socket_arc.lock().unwrap();
    match socket.send_to(datos.as_bytes(), destino) {
        Ok(n) => Ok(ValorFast::entero(n as i64)),
        Err(e) => Err(ErrFast::TipoInv(format!("error_interno: {}", e))),
    }
}

/// Recibe datos de un socket UDP.
pub fn nativo_socket_udp_recibir(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.len() < 2 {
        return Err(ErrFast::TipoInv(
            "_socket_udp_recibir requiere 2 argumentos: socket, buffer_tamano (entero)".into(),
        ));
    }

    let socket_idx = extraer_indice_socket(vm, args[0])?;
    let buffer_tamano = obtener_entero(args[1])?;
    let buffer_tamano = buffer_tamano.clamp(1, 65536) as usize;

    let socket_arc = match &vm.socket_obtener(socket_idx).udp_socket {
        Some(arc) => Arc::clone(arc),
        None => {
            return Err(ErrFast::TipoInv(
                "error_interno: el socket no es UDP".into(),
            ))
        }
    };

    let socket = socket_arc.lock().unwrap();
    let mut buffer = vec![0u8; buffer_tamano];

    match socket.recv_from(&mut buffer) {
        Ok((n, _origen)) => {
            let datos = String::from_utf8_lossy(&buffer[..n]).to_string();
            let indice = vm.reservar_texto(Arc::from(datos.as_str()));
            Ok(ValorFast::texto(indice))
        }
        Err(e)
            if e.kind() == std::io::ErrorKind::WouldBlock
                || e.kind() == std::io::ErrorKind::TimedOut =>
        {
            let indice = vm.reservar_texto(Arc::from(""));
            Ok(ValorFast::texto(indice))
        }
        Err(e) => Err(ErrFast::TipoInv(format!("error_interno: {}", e))),
    }
}

/// Envía datos binarios (hex string) a través de un socket UDP.
pub fn nativo_socket_udp_enviar_binario(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.len() < 4 {
        return Err(ErrFast::TipoInv(
            "_socket_udp_enviar_binario requiere 4 argumentos: socket, hex_datos, direccion, puerto".into(),
        ));
    }

    let socket_idx = extraer_indice_socket(vm, args[0])?;
    let hex_datos = obtener_texto(vm, args[1])?;
    let direccion = obtener_texto(vm, args[2])?;
    let puerto = obtener_entero(args[3])?;

    if !(1..=65535).contains(&puerto) {
        return Err(ErrFast::TipoInv(format!(
            "direccion_invalida: puerto {} fuera de rango (1-65535)",
            puerto
        )));
    }

    verificar_sandbox_red(vm, &direccion, puerto as u16)?;

    let socket_arc = match &vm.socket_obtener(socket_idx).udp_socket {
        Some(arc) => Arc::clone(arc),
        None => {
            return Err(ErrFast::TipoInv(
                "error_interno: el socket no es UDP".into(),
            ))
        }
    };

    let destino = match resolver_direccion(&direccion, puerto as u16) {
        Ok(a) => a,
        Err(mensaje) => {
            eprintln!(
                "[DEBUG] resolver_direccion error for {}:{}: {}",
                direccion, puerto, mensaje
            );
            return Ok(ValorFast::entero(0));
        }
    };

    // Verificar sandbox con la IP resuelta (evita DNS rebinding)
    let ip_resuelta = destino.ip().to_string();
    verificar_sandbox_red(vm, &ip_resuelta, puerto as u16)?;

    let octetos = hex_a_bytes(&hex_datos)?;
    let socket = socket_arc.lock().unwrap();
    match socket.send_to(&octetos, destino) {
        Ok(n) => Ok(ValorFast::entero(n as i64)),
        Err(e) => {
            eprintln!("[DEBUG] send_to error for {}:{}: {}", direccion, puerto, e);
            Ok(ValorFast::entero(0))
        }
    }
}

/// Recibe datos binarios de un socket UDP y los retorna codificados en hex string.
pub fn nativo_socket_udp_recibir_binario(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.len() < 2 {
        return Err(ErrFast::TipoInv(
            "_socket_udp_recibir_binario requiere 2 argumentos: socket, buffer_tamano (entero)"
                .into(),
        ));
    }

    let socket_idx = extraer_indice_socket(vm, args[0])?;
    let buffer_tamano = obtener_entero(args[1])?;
    let buffer_tamano = buffer_tamano.clamp(1, 65536) as usize;

    let socket_arc = match &vm.socket_obtener(socket_idx).udp_socket {
        Some(arc) => Arc::clone(arc),
        None => {
            return Err(ErrFast::TipoInv(
                "error_interno: el socket no es UDP".into(),
            ))
        }
    };

    let socket = socket_arc.lock().unwrap();
    let mut buffer = vec![0u8; buffer_tamano];

    match socket.recv_from(&mut buffer) {
        Ok((n, _origen)) => {
            let texto_hex: String = buffer[..n].iter().map(|b| format!("{:02x}", b)).collect();
            let indice = vm.reservar_texto(Arc::from(texto_hex.as_str()));
            Ok(ValorFast::texto(indice))
        }
        Err(e) => {
            eprintln!(
                "[DEBUG] native_socket_udp_recibir_binario recv_from err: {}",
                e
            );
            let indice = vm.reservar_texto(Arc::from(""));
            Ok(ValorFast::texto(indice))
        }
    }
}
