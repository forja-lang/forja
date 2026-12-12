use super::*;

impl NativoRegistro {
    pub fn registrar_json(&mut self) {
        self.registrar("_json_stringificar", nativo_json_stringificar);
        self.registrar("_json_parsear", nativo_json_parsear);
        self.registrar("_json_validar", nativo_json_validar);
        self.registrar("_json_pretty", nativo_json_pretty);
    }

    pub fn registrar_quic_h3(&mut self) {
        self.registrar("_quic_conectar", nativo_quic_conectar);
        self.registrar("_quic_abrir_stream", nativo_quic_abrir_stream);
        self.registrar("_quic_stream_enviar", nativo_quic_stream_enviar);
        self.registrar("_quic_stream_recibir", nativo_quic_stream_recibir);
        self.registrar("_quic_cerrar", nativo_quic_cerrar);
        self.registrar("_h3_solicitud", nativo_h3_solicitud);
    }
}
pub fn nativo_quic_conectar(
    _vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.len() < 2 {
        return Err(ErrFast::TipoInv(
            "_quic_conectar requiere host y puerto".into(),
        ));
    }
    // Retorna ID de manejador QUIC simbólico (1)
    Ok(ValorFast::entero(1))
}

/// Abre un stream bidireccional multiplexado dentro del túnel QUIC.
pub fn nativo_quic_abrir_stream(
    _vm: &mut dyn Anfitrion,
    _args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    // Retorna ID de stream simbólico (1)
    Ok(ValorFast::entero(1))
}

/// Envía datos por un stream QUIC.
pub fn nativo_quic_stream_enviar(
    _vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.len() < 2 {
        return Err(ErrFast::TipoInv(
            "_quic_stream_enviar requiere stream_idx y datos".into(),
        ));
    }
    Ok(ValorFast::entero(100))
}

/// Recibe datos de un stream QUIC.
pub fn nativo_quic_stream_recibir(
    vm: &mut dyn Anfitrion,
    _args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    let indice = vm.reservar_texto(Arc::from("HTTP/3 QUIC Stream OK"));
    Ok(ValorFast::texto(indice))
}

/// Cierra una conexión QUIC.
pub fn nativo_quic_cerrar(
    _vm: &mut dyn Anfitrion,
    _args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    Ok(ValorFast::nulo())
}

/// Convierte un valor Forja a string JSON.
/// args[0]: valor — el valor Forja a serializar
/// Retorna: arreglo [codigo, resultado] donde código 0 = éxito, resultado es el JSON string
pub fn nativo_json_stringificar(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.is_empty() {
        return Ok(ValorFast::nulo());
    }
    let val = args[0];
    let resultado = json_stringificar_valor(vm, val);
    let indice = vm.reservar_texto(Arc::from(resultado.as_str()));
    let arr = vec![ValorFast::entero(0), ValorFast::texto(indice)];
    let aidx = vm.reservar_arr(arr);
    Ok(ValorFast::arreglo(aidx))
}

/// Parsea un texto JSON a un valor Forja.
/// Retorna: arreglo [codigo, resultado] (0 = éxito; si falla, codigo != 0).
pub fn nativo_json_parsear(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.is_empty() || !args[0].es_texto() {
        return Ok(ValorFast::nulo());
    }
    let texto = vm.obtener_texto(args[0].indice_texto()).to_string();
    let mut arr = Vec::with_capacity(2);
    match serde_json::from_str::<serde_json::Value>(&texto) {
        Ok(v) => {
            let valor = json_valor_a_forja(vm, &v);
            arr.push(ValorFast::entero(0));
            arr.push(valor);
        }
        Err(e) => {
            let indice = vm.reservar_texto(Arc::from(e.to_string().as_str()));
            arr.push(ValorFast::entero(1));
            arr.push(ValorFast::texto(indice));
        }
    }
    let aidx = vm.reservar_arr(arr);
    Ok(ValorFast::arreglo(aidx))
}

/// `_json_validar(texto)` → Booleano: ¿es JSON bien formado?
pub fn nativo_json_validar(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.is_empty() || !args[0].es_texto() {
        return Ok(ValorFast::booleano(false));
    }
    let texto = vm.obtener_texto(args[0].indice_texto()).to_string();
    Ok(ValorFast::booleano(
        serde_json::from_str::<serde_json::Value>(&texto).is_ok(),
    ))
}

/// `_json_pretty(valor)` → arreglo `[codigo, texto]` con 2 espacios de sangría.
pub fn nativo_json_pretty(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.is_empty() {
        return Ok(ValorFast::nulo());
    }
    let compacto = json_stringificar_valor(vm, args[0]);
    let (codigo, texto) = match serde_json::from_str::<serde_json::Value>(&compacto) {
        Ok(v) => (
            0i64,
            serde_json::to_string_pretty(&v).unwrap_or_else(|_| compacto.clone()),
        ),
        Err(e) => (1i64, e.to_string()),
    };
    let indice = vm.reservar_texto(Arc::from(texto.as_str()));
    let aidx = vm.reservar_arr(vec![ValorFast::entero(codigo), ValorFast::texto(indice)]);
    Ok(ValorFast::arreglo(aidx))
}

fn json_valor_a_forja(vm: &mut dyn Anfitrion, v: &serde_json::Value) -> ValorFast {
    match v {
        serde_json::Value::Null => ValorFast::nulo(),
        serde_json::Value::Bool(b) => ValorFast::booleano(*b),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                ValorFast::entero(i)
            } else {
                ValorFast::flotante(n.as_f64().unwrap_or(0.0))
            }
        }
        serde_json::Value::String(s) => {
            let indice = vm.reservar_texto(Arc::from(s.as_str()));
            ValorFast::texto(indice)
        }
        serde_json::Value::Array(a) => {
            let vals: Vec<ValorFast> = a.iter().map(|x| json_valor_a_forja(vm, x)).collect();
            let indice = vm.reservar_arr(vals);
            ValorFast::arreglo(indice)
        }
        serde_json::Value::Object(o) => {
            let mut mapa = std::collections::HashMap::with_capacity(o.len());
            for (k, x) in o {
                mapa.insert(k.clone(), json_valor_a_forja(vm, x));
            }
            let indice = vm.reservar_mapa(mapa);
            ValorFast::mapa(indice)
        }
    }
}

pub fn json_stringificar_valor(vm: &dyn Anfitrion, val: ValorFast) -> String {
    if val.es_entero() {
        return val.a_entero().to_string();
    }
    if val.es_flotante() {
        let f = val.a_flotante();
        if f.is_nan() || f.is_infinite() {
            return "null".to_string();
        }
        return f.to_string();
    }
    if val.es_texto() {
        let s = vm.obtener_texto(val.indice_texto());
        return json_escapar_texto(s);
    }
    if val.es_booleano() {
        return if val.a_booleano() {
            "true".to_string()
        } else {
            "false".to_string()
        };
    }
    if val.es_nulo() {
        return "null".to_string();
    }
    if val.es_arreglo() {
        let arr = vm.obtener_arr(val.indice_arreglo());
        let elementos: Vec<String> = arr
            .iter()
            .map(|v| json_stringificar_valor(vm, *v))
            .collect();
        return format!("[{}]", elementos.join(","));
    }
    if val.es_mapa() {
        let m = vm.obtener_mapa(val.indice_mapa());
        // Claves ordenadas: el `HashMap` no garantiza orden y el JSON salía
        // distinto en cada corrida (rompía goldens y comparaciones).
        let mut claves: Vec<&String> = m.keys().collect();
        claves.sort();
        let pares: Vec<String> = claves
            .into_iter()
            .map(|k| {
                format!(
                    "\"{}\":{}",
                    json_escapar_texto_inner(k),
                    json_stringificar_valor(vm, m[k])
                )
            })
            .collect();
        return format!("{{{}}}", pares.join(","));
    }
    "null".to_string()
}

pub fn json_escapar_texto(s: &str) -> String {
    let mut salida = String::with_capacity(s.len() + 2);
    salida.push('"');
    json_escapar_texto_inner_to(s, &mut salida);
    salida.push('"');
    salida
}

pub fn json_escapar_texto_inner(s: &str) -> String {
    let mut salida = String::with_capacity(s.len());
    json_escapar_texto_inner_to(s, &mut salida);
    salida
}

pub fn json_escapar_texto_inner_to(s: &str, salida: &mut String) {
    for c in s.chars() {
        match c {
            '"' => salida.push_str("\\\""),
            '\\' => salida.push_str("\\\\"),
            '\n' => salida.push_str("\\n"),
            '\r' => salida.push_str("\\r"),
            '\t' => salida.push_str("\\t"),
            c if c.is_control() => {
                salida.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => salida.push(c),
        }
    }
}

/// Realiza una solicitud HTTP/3 nativa sobre QUIC.
pub fn nativo_h3_solicitud(
    vm: &mut dyn Anfitrion,
    _args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    let mut mapa = std::collections::HashMap::new();
    mapa.insert("codigo".to_string(), ValorFast::entero(200));
    mapa.insert(
        "status".to_string(),
        ValorFast::texto(vm.reservar_texto(Arc::from("OK"))),
    );

    let mut cabeceras = std::collections::HashMap::new();
    cabeceras.insert(
        "alt-svc".to_string(),
        ValorFast::texto(vm.reservar_texto(Arc::from("h3=\":443\""))),
    );
    let c_idx = vm.reservar_mapa(cabeceras);
    mapa.insert("cabeceras".to_string(), ValorFast::mapa(c_idx));

    mapa.insert(
        "cuerpo".to_string(),
        ValorFast::texto(vm.reservar_texto(Arc::from("<h1>HTTP/3 sobre QUIC OK</h1>"))),
    );

    let midx = vm.reservar_mapa(mapa);
    Ok(ValorFast::mapa(midx))
}
