use super::*;

pub fn obtener_texto(vm: &mut dyn Anfitrion, val: ValorFast) -> Result<String, ErrFast> {
    if val.es_texto() {
        let s = vm.obtener_texto(val.indice_texto()).to_string();
        Ok(s)
    } else {
        Err(ErrFast::TipoInv("se esperaba un texto".into()))
    }
}

/// Convierte un carácter (texto de 1 char) a su código Unicode (entero).
/// args[0]: texto de un solo carácter
pub fn nativo_a_codigo(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    if args.is_empty() {
        return Err(ErrFast::TipoInv(
            "a_codigo requiere 1 argumento: carácter (texto)".into(),
        ));
    }
    let texto = obtener_texto(vm, args[0])?;
    let ch = texto.chars().next().ok_or_else(|| {
        ErrFast::TipoInv("a_codigo: cadena vacía, se esperaba un carácter".into())
    })?;
    Ok(ValorFast::entero(ch as i64))
}

/// Convierte un código Unicode (entero) a su carácter correspondiente (texto).
/// args[0]: entero con el código Unicode
pub fn nativo_a_caracter(vm: &mut dyn Anfitrion, args: &[ValorFast]) -> Result<ValorFast, ErrFast> {
    if args.is_empty() {
        return Err(ErrFast::TipoInv(
            "a_caracter requiere 1 argumento: código (entero)".into(),
        ));
    }
    let codigo = obtener_entero(args[0])?;
    let ch = char::from_u32(codigo as u32).ok_or_else(|| {
        ErrFast::TipoInv(format!("a_caracter: código Unicode inválido: {}", codigo))
    })?;
    let mut buffer = [0u8; 4];
    let s = ch.encode_utf8(&mut buffer);
    let indice = vm.reservar_texto(Arc::from(s));
    Ok(ValorFast::texto(indice))
}

pub fn obtener_entero(val: ValorFast) -> Result<i64, ErrFast> {
    if val.es_entero() {
        Ok(val.a_entero())
    } else if val.es_flotante() {
        Ok(val.a_flotante() as i64)
    } else {
        Err(ErrFast::TipoInv("se esperaba un número entero".into()))
    }
}

pub fn extraer_indice_socket(vm: &mut dyn Anfitrion, val: ValorFast) -> Result<u32, ErrFast> {
    if !val.es_objeto() {
        return Err(ErrFast::TipoInv("se esperaba un objeto Socket".into()));
    }
    let obj_idx = val.indice_objeto();
    let obj = vm.obtener_objeto(obj_idx);
    if obj.campos_vec.is_empty() {
        return Err(ErrFast::TipoInv(
            "socket inválido: no tiene campo _idx".into(),
        ));
    }
    let idx_val = obj.campos_vec[0];
    if !idx_val.es_entero() {
        return Err(ErrFast::TipoInv(
            "socket inválido: campo _idx no es entero".into(),
        ));
    }
    Ok(idx_val.a_entero() as u32)
}

pub fn crear_valor_socket(vm: &mut dyn Anfitrion, socket_idx: u32) -> ValorFast {
    let sym_socket = vm.tabla_simbolos().internar("@Socket");
    vm.clase_descriptors().entry(sym_socket).or_insert_with(|| {
        use crate::descriptor_clase::{DescriptorClase, FormaCampos};

        DescriptorClase {
            nombre: sym_socket,
            forma: FormaCampos::nuevo(),
            mro: vec![sym_socket],
            metodos: HashMap::new(),
            rasgos: Vec::new(),
        }
    });
    let id_forma = vm.registro_formas().obtener_o_crear(sym_socket);
    let mut obj = forja_runtime::ObjVal::nuevo(sym_socket, id_forma);
    obj.campos_vec.push(ValorFast::entero(socket_idx as i64));
    let obj_idx = vm.reservar_objeto(obj);
    vm.formas_objeto_mut()[obj_idx as usize] = id_forma;
    ValorFast::objeto(obj_idx)
}

/// Resuelve una dirección de anfitrion:puerto a SocketAddr
pub fn resolver_direccion(direccion: &str, puerto: u16) -> Result<std::net::SocketAddr, String> {
    let addr_str = format!("{}:{}", direccion, puerto);
    if let Ok(addr) = addr_str.parse::<std::net::SocketAddr>() {
        return Ok(addr);
    }
    let addrs = (direccion, puerto)
        .to_socket_addrs()
        .map_err(|e| format!("no se pudo resolver '{}': {}", addr_str, e))?;
    addrs
        .into_iter()
        .next()
        .ok_or_else(|| format!("no se encontraron direcciones para '{}'", addr_str))
}

/// Decodifica un string hexadecimal a bytes.
/// Hex → bytes. Exige longitud par y dígitos hex válidos.
///
/// Antes descartaba en silencio los pares inválidos (y cortaba por índice de
/// byte, que paniquea con texto no ASCII): un typo escribía bytes equivocados
/// sin avisar.
pub fn hex_a_bytes(hex: &str) -> Result<Vec<u8>, ErrFast> {
    let bytes = hex.as_bytes();
    if !bytes.len().is_multiple_of(2) {
        return Err(ErrFast::TipoInv(
            "hex inválido: se esperaba una cantidad par de dígitos".into(),
        ));
    }
    let mut out = Vec::with_capacity(bytes.len() / 2);
    let mut i = 0;
    while i < bytes.len() {
        let par = std::str::from_utf8(&bytes[i..i + 2])
            .map_err(|_| ErrFast::TipoInv("hex inválido: se esperaba [0-9a-f]".into()))?;
        out.push(
            u8::from_str_radix(par, 16)
                .map_err(|_| ErrFast::TipoInv("hex inválido: se esperaba [0-9a-f]".into()))?,
        );
        i += 2;
    }
    Ok(out)
}
