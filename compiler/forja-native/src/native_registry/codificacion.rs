use super::*;

impl NativoRegistro {
    pub fn registrar_codificacion(&mut self) {
        // ─── Codificación Base64 ─────────────────────────────────────────
        self.registrar("_base64_codificar", nativo_base64_codificar);
        self.registrar("_base64_decodificar", nativo_base64_decodificar);
        self.registrar("_base64_codificar_hex", nativo_base64_codificar_hex);
    }
}
pub fn nativo_base64_codificar(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.is_empty() {
        return Err(ErrFast::TipoInv(
            "_base64_codificar requiere 1 argumento: texto (texto)".into(),
        ));
    }

    let texto = obtener_texto(vm, args[0])?;
    let codificado = crate::base64::b64_codificar(texto.as_bytes());
    let indice = vm.reservar_texto(Arc::from(codificado.as_str()));
    Ok(ValorFast::texto(indice))
}

/// Decodifica un texto Base64 a texto plano
/// args[0]: texto en Base64 a decodificar
/// Retorna: texto decodificado, o cadena vacía si el Base64 es inválido
pub fn nativo_base64_decodificar(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.is_empty() {
        return Err(ErrFast::TipoInv(
            "_base64_decodificar requiere 1 argumento: texto (texto)".into(),
        ));
    }

    let texto = obtener_texto(vm, args[0])?;
    let resultado = crate::base64::b64_decodificar(&texto);
    match resultado {
        Ok(bytes) => {
            let decodificado = String::from_utf8_lossy(&bytes).to_string();
            let indice = vm.reservar_texto(Arc::from(decodificado.as_str()));
            Ok(ValorFast::texto(indice))
        }
        Err(_) => {
            // Retornar cadena vacía para indicar error (la capa Forja lo maneja)
            let indice = vm.reservar_texto(Arc::from(""));
            Ok(ValorFast::texto(indice))
        }
    }
}

/// Codifica bytes representados como texto HEX a Base64 (sin materializar el
/// binario como UTF-8): base de los estáticos binarios del servidor.
pub fn nativo_base64_codificar_hex(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.is_empty() {
        return Err(ErrFast::TipoInv(
            "_base64_codificar_hex requiere 1 argumento: hex (texto)".into(),
        ));
    }
    let hex = obtener_texto(vm, args[0])?;
    let b = hex.as_bytes();
    if b.len() % 2 != 0 {
        return Err(ErrFast::TipoInv(
            "_base64_codificar_hex: longitud HEX impar".into(),
        ));
    }
    let mut bytes = Vec::with_capacity(b.len() / 2);
    let nibble = |c: u8| -> Result<u8, ErrFast> {
        match c {
            b'0'..=b'9' => Ok(c - b'0'),
            b'a'..=b'f' => Ok(c - b'a' + 10),
            b'A'..=b'F' => Ok(c - b'A' + 10),
            _ => Err(ErrFast::TipoInv(
                "_base64_codificar_hex: carácter HEX inválido".into(),
            )),
        }
    };
    let mut i = 0;
    while i < b.len() {
        bytes.push((nibble(b[i])? << 4) | nibble(b[i + 1])?);
        i += 2;
    }
    let codificado = crate::base64::b64_codificar(&bytes);
    let indice = vm.reservar_texto(Arc::from(codificado.as_str()));
    Ok(ValorFast::texto(indice))
}
