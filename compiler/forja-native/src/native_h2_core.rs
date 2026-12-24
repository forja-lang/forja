// native_h2_core.rs — Núcleo HTTP/2 para Forja
// Frames binarios, HPACK (Huffman + tabla dinámica), detección de protocolo
// Sin dependencias externas — solo std
#![allow(unused_variables)]
#![allow(unused_imports)]

use forja_runtime::Anfitrion;

use crate::native_registry::*;
use forja_runtime::*;
use std::collections::HashMap;

// ═══════════════════════════════════════════════════════════════════════
// Constantes HTTP/2
//
// Estas constantes documentan el protocolo HTTP/2 (RFC 7540) y HPACK
// (RFC 7541). Algunas no se referencian aún en el código porque el
// servidor implementa un subconjunto del protocolo; se conservan como
// referencia normativa y para futuras extensiones (PUSH_PROMISE,
// PRIORITY, CONTINUATION, códigos de error completos, etc.).
// ═══════════════════════════════════════════════════════════════════════

/// Preface mágico para conexión HTTP/2 directa (Prior Knowledge)
const H2_PREFACE: &[u8] = b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n";

/// Tipos de frame
const FRAME_DATA: u8 = 0x00;
const FRAME_HEADERS: u8 = 0x01;
#[allow(dead_code)]
const FRAME_PRIORITY: u8 = 0x02;
const FRAME_RST_STREAM: u8 = 0x03;
const FRAME_SETTINGS: u8 = 0x04;
#[allow(dead_code)]
const FRAME_PUSH_PROMISE: u8 = 0x05;
const FRAME_PING: u8 = 0x06;
const FRAME_GOAWAY: u8 = 0x07;
const FRAME_WINDOW_UPDATE: u8 = 0x08;
#[allow(dead_code)]
const FRAME_CONTINUATION: u8 = 0x09;

/// Flags de frame
const FLAG_END_STREAM: u8 = 0x01;
const FLAG_END_HEADERS: u8 = 0x04;
#[allow(dead_code)]
const FLAG_PADDED: u8 = 0x08;
#[allow(dead_code)]
const FLAG_PRIORITY: u8 = 0x20;
const FLAG_ACK: u8 = 0x01;

/// Settings IDs
#[allow(dead_code)]
const SETTINGS_HEADER_TABLE_SIZE: u16 = 1;
#[allow(dead_code)]
const SETTINGS_ENABLE_PUSH: u16 = 2;
const SETTINGS_MAX_CONCURRENT_STREAMS: u16 = 3;
const SETTINGS_INITIAL_WINDOW_SIZE: u16 = 4;
const SETTINGS_MAX_FRAME_SIZE: u16 = 5;
#[allow(dead_code)]
const SETTINGS_MAX_HEADER_LIST_SIZE: u16 = 6;

/// Códigos de error HTTP/2
#[allow(dead_code)]
const ERROR_NO_ERROR: u32 = 0;
#[allow(dead_code)]
const ERROR_PROTOCOL_ERROR: u32 = 1;
#[allow(dead_code)]
const ERROR_INTERNAL_ERROR: u32 = 2;
#[allow(dead_code)]
const ERROR_FLOW_CONTROL_ERROR: u32 = 3;
#[allow(dead_code)]
const ERROR_SETTINGS_TIMEOUT: u32 = 4;
#[allow(dead_code)]
const ERROR_STREAM_CLOSED: u32 = 5;
#[allow(dead_code)]
const ERROR_FRAME_SIZE_ERROR: u32 = 6;
#[allow(dead_code)]
const ERROR_REFUSED_STREAM: u32 = 7;
#[allow(dead_code)]
const ERROR_CANCEL: u32 = 8;
#[allow(dead_code)]
const ERROR_COMPRESSION_ERROR: u32 = 9;
#[allow(dead_code)]
const ERROR_CONNECT_ERROR: u32 = 10;
#[allow(dead_code)]
const ERROR_ENHANCE_YOUR_CALM: u32 = 11;
#[allow(dead_code)]
const ERROR_INADEQUATE_SECURITY: u32 = 12;
#[allow(dead_code)]
const ERROR_HTTP_1_1_REQUIRED: u32 = 13;

/// Tamaño de ventana de flow control por defecto
#[allow(dead_code)]
const DEFAULT_WINDOW_SIZE: u32 = 65535;
/// Tamaño máximo de frame por defecto
#[allow(dead_code)]
const DEFAULT_MAX_FRAME_SIZE: u32 = 16384;

// ═══════════════════════════════════════════════════════════════════════
// HPACK — Tabla estática (RFC 7541 §2.3.1, Apéndice A)
// 61 entradas: (nombre, valor)
// ═══════════════════════════════════════════════════════════════════════

const TABLA_ESTATICA: &[(&str, &str)] = &[
    (":authority", ""),
    (":method", "GET"),
    (":method", "POST"),
    (":path", "/"),
    (":path", "/index.html"),
    (":scheme", "http"),
    (":scheme", "https"),
    (":status", "200"),
    (":status", "204"),
    (":status", "206"),
    (":status", "304"),
    (":status", "400"),
    (":status", "404"),
    (":status", "500"),
    ("accept-charset", ""),
    ("accept-encoding", ""),
    ("accept-language", ""),
    ("accept-ranges", ""),
    ("accept", ""),
    ("access-control-allow-origin", ""),
    ("age", ""),
    ("allow", ""),
    ("authorization", ""),
    ("cache-control", ""),
    ("content-disposition", ""),
    ("content-encoding", ""),
    ("content-language", ""),
    ("content-length", ""),
    ("content-location", ""),
    ("content-range", ""),
    ("content-type", ""),
    ("cookie", ""),
    ("date", ""),
    ("etag", ""),
    ("expect", ""),
    ("expires", ""),
    ("from", ""),
    ("host", ""),
    ("if-match", ""),
    ("if-modified-since", ""),
    ("if-none-match", ""),
    ("if-range", ""),
    ("if-unmodified-since", ""),
    ("last-modified", ""),
    ("link", ""),
    ("location", ""),
    ("max-forwards", ""),
    ("proxy-authenticate", ""),
    ("proxy-authorization", ""),
    ("range", ""),
    ("referer", ""),
    ("refresh", ""),
    ("retry-after", ""),
    ("server", ""),
    ("set-cookie", ""),
    ("strict-transport-security", ""),
    ("transfer-encoding", ""),
    ("user-agent", ""),
    ("vary", ""),
    ("via", ""),
    ("www-authenticate", ""),
];

/// Retorna entrada de la tabla estática por índice (1-based como en RFC)
fn static_tabla_entrada(idx: usize) -> Option<(&'static str, &'static str)> {
    if idx >= 1 && idx <= TABLA_ESTATICA.len() {
        Some(TABLA_ESTATICA[idx - 1])
    } else {
        None
    }
}

fn static_tabla_indice(name: &str, valor: &str) -> Option<usize> {
    for (i, (n, v)) in TABLA_ESTATICA.iter().enumerate() {
        if *n == name && *v == valor {
            return Some(i + 1);
        }
    }
    None
}

fn static_tabla_indice_name(name: &str) -> Option<usize> {
    for (i, (n, _)) in TABLA_ESTATICA.iter().enumerate() {
        if *n == name {
            return Some(i + 1);
        }
    }
    None
}

// ═══════════════════════════════════════════════════════════════════════
// HPACK — Tabla Dinámica
// ═══════════════════════════════════════════════════════════════════════

#[derive(Clone)]
pub struct TablaDinamica {
    entries: Vec<(String, String)>,
    max_tamano: usize,
    actual_tamano: usize,
}

impl TablaDinamica {
    pub fn nuevo(max_tamano: usize) -> Self {
        Self {
            entries: Vec::new(),
            max_tamano,
            actual_tamano: 0,
        }
    }

    fn entrada_tamano(name: &str, valor: &str) -> usize {
        name.len() + valor.len() + 32
    }

    pub fn obtener(&self, idx: usize) -> Option<(&str, &str)> {
        let static_longitud = TABLA_ESTATICA.len();
        if idx >= 1 && idx <= static_longitud {
            return static_tabla_entrada(idx);
        }
        let dyn_idx = idx - static_longitud - 1;
        if dyn_idx < self.entries.len() {
            let (n, v) = &self.entries[dyn_idx];
            Some((n.as_str(), v.as_str()))
        } else {
            None
        }
    }

    pub fn add(&mut self, name: &str, valor: &str) {
        let tamano = Self::entrada_tamano(name, valor);
        self.entries
            .insert(0, (name.to_string(), valor.to_string()));
        self.actual_tamano += tamano;
        self.evict();
    }

    fn evict(&mut self) {
        while self.actual_tamano > self.max_tamano && !self.entries.is_empty() {
            if let Some(ultimo) = self.entries.pop() {
                self.actual_tamano -= Self::entrada_tamano(&ultimo.0, &ultimo.1);
            }
        }
    }

    pub fn fijar_max_tamano(&mut self, new_max: usize) {
        self.max_tamano = new_max;
        self.evict();
    }

    pub fn longitud(&self) -> usize {
        self.entries.len()
    }

    pub fn es_vacio(&self) -> bool {
        self.longitud() == 0
    }

    pub fn buscar(&self, name: &str, valor: &str) -> Option<usize> {
        // Buscar en tabla estática primero
        if let Some(idx) = static_tabla_indice(name, valor) {
            return Some(idx);
        }
        // Buscar en dinámica
        for (i, (n, v)) in self.entries.iter().enumerate() {
            if n == name && v == valor {
                return Some(TABLA_ESTATICA.len() + 1 + i);
            }
        }
        None
    }

    pub fn buscar_nombre(&self, name: &str) -> Option<usize> {
        if let Some(idx) = static_tabla_indice_name(name) {
            return Some(idx);
        }
        for (i, (n, _)) in self.entries.iter().enumerate() {
            if n == name {
                return Some(TABLA_ESTATICA.len() + 1 + i);
            }
        }
        None
    }
}

// ═══════════════════════════════════════════════════════════════════════
// HPACK — Huffman Coding (RFC 7541 Apéndice B)
// 256 caracteres, cada uno con (code, length_in_bits)
// ═══════════════════════════════════════════════════════════════════════

const TABLA_HUFFMAN: &[(u32, u8)] = &[
    (0x1ff8, 13),
    (0x7fffd8, 23),
    (0xfffffe2, 28),
    (0xfffffe3, 28),
    (0xfffffe4, 28),
    (0xfffffe5, 28),
    (0xfffffe6, 28),
    (0xfffffe7, 28),
    (0xfffffe8, 28),
    (0xffffea, 24),
    (0x3ffffffc, 30),
    (0xfffffe9, 28),
    (0xfffffea, 28),
    (0x3ffffffd, 30),
    (0xfffffeb, 28),
    (0xfffffec, 28),
    (0xfffffed, 28),
    (0xfffffee, 28),
    (0xfffffef, 28),
    (0xffffff0, 28),
    (0xffffff1, 28),
    (0xffffff2, 28),
    (0x3ffffffe, 30),
    (0xffffff3, 28),
    (0xffffff4, 28),
    (0xffffff5, 28),
    (0xffffff6, 28),
    (0xffffff7, 28),
    (0xffffff8, 28),
    (0xffffff9, 28),
    (0xffffffa, 28),
    (0xffffffb, 28),
    (0x14, 6),
    (0x3f8, 10),
    (0x3f9, 10),
    (0xffa, 12),
    (0x1ff9, 13),
    (0x15, 6),
    (0xf8, 8),
    (0x7fa, 11),
    (0x3fa, 10),
    (0x3fb, 10),
    (0xf9, 8),
    (0x7fb, 11),
    (0xfa, 8),
    (0x16, 6),
    (0x17, 6),
    (0x18, 6),
    (0x0, 5),
    (0x1, 5),
    (0x2, 5),
    (0x19, 6),
    (0x1a, 6),
    (0x1b, 6),
    (0x1c, 6),
    (0x1d, 6),
    (0x1e, 6),
    (0x1f, 6),
    (0x5c, 7),
    (0xfb, 8),
    (0x7ffc, 15),
    (0x20, 6),
    (0xffb, 12),
    (0x3fc, 10),
    (0x1ffa, 13),
    (0x21, 6),
    (0x5d, 7),
    (0x5e, 7),
    (0x5f, 7),
    (0x60, 7),
    (0x61, 7),
    (0x62, 7),
    (0x63, 7),
    (0x64, 7),
    (0x65, 7),
    (0x66, 7),
    (0x67, 7),
    (0x68, 7),
    (0x69, 7),
    (0x6a, 7),
    (0x6b, 7),
    (0x6c, 7),
    (0x6d, 7),
    (0x6e, 7),
    (0x6f, 7),
    (0x70, 7),
    (0x71, 7),
    (0x72, 7),
    (0xfc, 8),
    (0x73, 7),
    (0xfd, 8),
    (0x1ffb, 13),
    (0x7fff0, 19),
    (0x1ffc, 13),
    (0x3ffc, 14),
    (0x22, 6),
    (0x7ffd, 15),
    (0x3, 5),
    (0x23, 6),
    (0x4, 5),
    (0x24, 6),
    (0x5, 5),
    (0x25, 6),
    (0x26, 6),
    (0x27, 6),
    (0x6, 5),
    (0x74, 7),
    (0x75, 7),
    (0x28, 6),
    (0x29, 6),
    (0x2a, 6),
    (0x7, 5),
    (0x2b, 6),
    (0x76, 7),
    (0x2c, 6),
    (0x8, 5),
    (0x9, 5),
    (0x2d, 6),
    (0x77, 7),
    (0x78, 7),
    (0x79, 7),
    (0x7a, 7),
    (0x7b, 7),
    (0x7ffe, 15),
    (0x7fc, 11),
    (0x3ffd, 14),
    (0x1ffd, 13),
    (0xffffffc, 28),
    (0xfffe6, 20),
    (0x3fffd2, 22),
    (0xfffe7, 20),
    (0xfffe8, 20),
    (0x3fffd3, 22),
    (0x3fffd4, 22),
    (0x3fffd5, 22),
    (0x7fffd9, 23),
    (0x3fffd6, 22),
    (0x7fffda, 23),
    (0x7fffdb, 23),
    (0x7fffdc, 23),
    (0x7fffdd, 23),
    (0x7fffde, 23),
    (0xffffeb, 24),
    (0x7fffdf, 23),
    (0xffffec, 24),
    (0xffffed, 24),
    (0x3fffd7, 22),
    (0x7fffe0, 23),
    (0xffffee, 24),
    (0x7fffe1, 23),
    (0x7fffe2, 23),
    (0x7fffe3, 23),
    (0x7fffe4, 23),
    (0x1fffdc, 21),
    (0x3fffd8, 22),
    (0x7fffe5, 23),
    (0x3fffd9, 22),
    (0x7fffe6, 23),
    (0x7fffe7, 23),
    (0xffffef, 24),
    (0x3fffda, 22),
    (0x1fffdd, 21),
    (0xfffe9, 20),
    (0x3fffdb, 22),
    (0x3fffdc, 22),
    (0x7fffe8, 23),
    (0x7fffe9, 23),
    (0x1fffde, 21),
    (0x7fffea, 23),
    (0x3fffdd, 22),
    (0x3fffde, 22),
    (0xfffff0, 24),
    (0x1fffdf, 21),
    (0x3fffdf, 22),
    (0x7fffeb, 23),
    (0x7fffec, 23),
    (0x1fffe0, 21),
    (0x1fffe1, 21),
    (0x3fffe0, 22),
    (0x1fffe2, 21),
    (0x7fffed, 23),
    (0x3fffe1, 22),
    (0x7fffee, 23),
    (0x7fffef, 23),
    (0xfffea, 20),
    (0x3fffe2, 22),
    (0x3fffe3, 22),
    (0x3fffe4, 22),
    (0x7ffff0, 23),
    (0x3fffe5, 22),
    (0x3fffe6, 22),
    (0x7ffff1, 23),
    (0x3ffffe0, 26),
    (0x3ffffe1, 26),
    (0xfffeb, 20),
    (0x7fff1, 19),
    (0x3fffe7, 22),
    (0x7ffff2, 23),
    (0x3fffe8, 22),
    (0x1ffffec, 25),
    (0x3ffffe2, 26),
    (0x3ffffe3, 26),
    (0x3ffffe4, 26),
    (0x7ffffde, 27),
    (0x7ffffdf, 27),
    (0x3ffffe5, 26),
    (0xfffff1, 24),
    (0x1ffffed, 25),
    (0x7fff2, 19),
    (0x1fffe3, 21),
    (0x3ffffe6, 26),
    (0x7ffffe0, 27),
    (0x7ffffe1, 27),
    (0x3ffffe7, 26),
    (0x7ffffe2, 27),
    (0xfffff2, 24),
    (0x1fffe4, 21),
    (0x1fffe5, 21),
    (0x3ffffe8, 26),
    (0x3ffffe9, 26),
    (0xffffffd, 28),
    (0x7ffffe3, 27),
    (0x7ffffe4, 27),
    (0x7ffffe5, 27),
    (0xfffec, 20),
    (0xfffff3, 24),
    (0xfffed, 20),
    (0x1fffe6, 21),
    (0x3fffe9, 22),
    (0x1fffe7, 21),
    (0x1fffe8, 21),
    (0x7ffff3, 23),
    (0x3fffea, 22),
    (0x3fffeb, 22),
    (0x1ffffee, 25),
    (0x1ffffef, 25),
    (0xfffff4, 24),
    (0xfffff5, 24),
    (0x3ffffea, 26),
    (0x7ffff4, 23),
    (0x3ffffeb, 26),
    (0x7ffffe6, 27),
    (0x3ffffec, 26),
    (0x3ffffed, 26),
    (0x7ffffe7, 27),
    (0x7ffffe8, 27),
    (0x7ffffe9, 27),
    (0x7ffffea, 27),
    (0x7ffffeb, 27),
    (0xffffffe, 28),
    (0x7ffffec, 27),
    (0x7ffffed, 27),
    (0x7ffffee, 27),
    (0x7ffffef, 27),
    (0x7fffff0, 27),
    (0x3ffffee, 26),
    (0x3fffffff, 30),
];

/// Codifica un string usando Huffman HPACK
fn huffman_codificar(entrada: &str) -> Vec<u8> {
    let mut bits: u64 = 0;
    let mut n_bits: u32 = 0;
    let mut salida = Vec::new();

    for &byte in entrada.as_bytes() {
        let (code, longitud) = TABLA_HUFFMAN[byte as usize];
        bits = (bits << longitud) | code as u64;
        n_bits += longitud as u32;

        while n_bits >= 8 {
            n_bits -= 8;
            salida.push((bits >> n_bits) as u8);
            bits &= (1 << n_bits) - 1;
        }
    }

    // Padding con bits 1 (EOS symbol)
    if n_bits > 0 {
        bits = (bits << (8 - n_bits)) | ((1 << (8 - n_bits)) - 1);
        salida.push(bits as u8);
    }

    salida
}

/// Árbol de Huffman para decodificación
struct HuffmanNodo {
    children: [Option<Box<HuffmanNodo>>; 2],
    valor: Option<u16>,
}

impl HuffmanNodo {
    fn nuevo() -> Self {
        Self {
            children: [None, None],
            valor: None,
        }
    }

    fn insertar(&mut self, code: u32, longitud: u8, valor: u8) {
        let mut nodo = self;
        for i in (0..longitud).rev() {
            let bit = ((code >> i) & 1) as usize;
            if nodo.children[bit].is_none() {
                nodo.children[bit] = Some(Box::new(HuffmanNodo::nuevo()));
            }
            nodo = nodo.children[bit].as_mut().unwrap();
        }
        nodo.valor = Some(valor as u16);
    }
}

fn construir_huffman_arbol() -> HuffmanNodo {
    let mut raiz = HuffmanNodo::nuevo();
    for (i, &(code, longitud)) in TABLA_HUFFMAN.iter().enumerate() {
        if longitud > 0 {
            raiz.insertar(code, longitud, i as u8);
        }
    }
    raiz
}

/// Decodifica un string desde Huffman HPACK
fn huffman_decodificar(entrada: &[u8]) -> Result<Vec<u8>, ()> {
    let arbol = construir_huffman_arbol();
    let mut salida = Vec::new();
    let mut nodo = &arbol;
    let mut bits_parcial = 0u32;
    let mut solo_unos = true;

    for &byte in entrada {
        for bit_pos in (0..8).rev() {
            let bit = ((byte >> bit_pos) & 1) as usize;
            let Some(child) = nodo.children[bit].as_ref() else {
                return Err(());
            };
            nodo = child.as_ref();
            bits_parcial += 1;
            if bit == 0 {
                solo_unos = false;
            }
            if let Some(val) = nodo.valor {
                if val == 256 {
                    // EOS no es un símbolo de datos.
                    return Err(());
                }
                salida.push(val as u8);
                nodo = &arbol;
                bits_parcial = 0;
                solo_unos = true;
            }
        }
    }

    // Relleno HPACK: menos de 8 bits, todos en 1.
    if bits_parcial == 0 || (bits_parcial < 8 && solo_unos) {
        Ok(salida)
    } else {
        Err(())
    }
}

// ═══════════════════════════════════════════════════════════════════════
// HPACK — Codificación/Decodificación
// ═══════════════════════════════════════════════════════════════════════

/// Codifica un entero en HPACK (RFC 7541 §5.1)
fn codificar_integer(mut valor: u64, prefix_bits: u8, buf: &mut Vec<u8>) {
    let prefix_max = (1 << prefix_bits) - 1;
    if valor < prefix_max {
        buf.push(valor as u8);
    } else {
        valor -= prefix_max;
        buf.push(prefix_max as u8);
        while valor >= 128 {
            buf.push((valor & 0x7F) as u8 | 0x80);
            valor >>= 7;
        }
        buf.push(valor as u8);
    }
}

/// Decodifica un entero HPACK
fn decodificar_integer(data: &[u8], offset: &mut usize, prefix_bits: u8) -> Result<u64, ()> {
    let prefix_max = (1 << prefix_bits) - 1;
    let mut valor = (data[*offset] & prefix_max) as u64;
    if valor < prefix_max as u64 {
        *offset += 1;
        return Ok(valor);
    }
    *offset += 1;
    let mut m: u64 = 0;
    loop {
        if *offset >= data.len() {
            return Err(());
        }
        let byte = data[*offset];
        valor += ((byte & 0x7F) as u64) << m;
        m += 7;
        *offset += 1;
        if byte & 0x80 == 0 {
            break;
        }
    }
    Ok(valor)
}

/// Codifica un string literal HPACK (con o sin Huffman)
fn codificar_texto(entrada: &str, use_huffman: bool, buf: &mut Vec<u8>) {
    if use_huffman {
        let huff = huffman_codificar(entrada);
        let h = (1 << 7) as u8; // flag H
        if huff.len() < 127 {
            buf.push(h | huff.len() as u8);
        } else {
            codificar_integer(huff.len() as u64, 7, buf);
        }
        buf.extend_from_slice(&huff);
    } else {
        if entrada.len() < 127 {
            buf.push(entrada.len() as u8);
        } else {
            codificar_integer(entrada.len() as u64, 7, buf);
        }
        buf.extend_from_slice(entrada.as_bytes());
    }
}

/// Decodifica un string literal HPACK
fn decodificar_texto(data: &[u8], offset: &mut usize) -> Result<String, ()> {
    if *offset >= data.len() {
        return Err(());
    }
    let huff = (data[*offset] & 0x80) != 0;
    let longitud = decodificar_integer(data, offset, 7)? as usize;
    if *offset + longitud > data.len() {
        return Err(());
    }
    let raw = &data[*offset..*offset + longitud];
    *offset += longitud;
    if huff {
        let decoded = huffman_decodificar(raw).map_err(|_| ())?;
        String::from_utf8(decoded).map_err(|_| ())
    } else {
        String::from_utf8(raw.to_vec()).map_err(|_| ())
    }
}

/// Codifica cabeceras Forja (HashMap) a bloque HPACK (RFC 7541)
pub fn hpack_codificar(cabeceras: &HashMap<String, String>, tabla: &mut TablaDinamica) -> Vec<u8> {
    let mut salida = Vec::new();

    let mut ordenadas: Vec<(&String, &String)> = cabeceras.iter().collect();
    ordenadas.sort_by_key(|(nombre, _)| !nombre.starts_with(':'));

    for (name, valor) in ordenadas {
        // ─── Tipo 1: Indexed Header Field (1xxxxxxx) ───
        if let Some(idx) = tabla.buscar(name, valor) {
            let pos = salida.len();
            codificar_integer(idx as u64, 7, &mut salida);
            salida[pos] |= 0x80; // flag de indexed
            continue;
        }

        // ─── Tipo 01: Literal with Incremental Indexing ───
        if let Some(idx) = tabla.buscar_nombre(name) {
            // Nombre indexado, valor literal
            let pos = salida.len();
            codificar_integer(idx as u64, 6, &mut salida);
            salida[pos] |= 0x40; // tipo 01
            codificar_texto(valor, true, &mut salida);
        } else {
            // Nombre literal + valor literal
            salida.push(0x40); // tipo 01, índice 0 (nombre no indexado)
            codificar_texto(name, true, &mut salida);
            codificar_texto(valor, true, &mut salida);
        }
        tabla.add(name, valor);
    }

    salida
}

// ═══════════════════════════════════════════════════════════════════════
// HTTP/2 — Frame Header
// ═══════════════════════════════════════════════════════════════════════

#[derive(Debug, Clone)]
pub struct H2Frame {
    pub tipo_frame: u8,
    pub flags: u8,
    pub stream_id: u32,
    pub payload: Vec<u8>,
}

impl H2Frame {
    /// Serializa un frame a bytes (listo para enviar por socket)
    pub fn serializar(&self) -> Vec<u8> {
        let longitud = self.payload.len();
        let mut buf = Vec::with_capacity(9 + longitud);

        // Length: 24 bits, big-endian
        buf.push((longitud >> 16) as u8);
        buf.push((longitud >> 8) as u8);
        buf.push(longitud as u8);

        // Type
        buf.push(self.tipo_frame);

        // Flags
        buf.push(self.flags);

        // Stream ID: 31 bits, big-endian, R=0
        let sid = self.stream_id & 0x7FFFFFFF;
        buf.push((sid >> 24) as u8);
        buf.push((sid >> 16) as u8);
        buf.push((sid >> 8) as u8);
        buf.push(sid as u8);

        // Payload
        buf.extend_from_slice(&self.payload);
        buf
    }

    /// Parsea un frame desde bytes recibidos (sin payload — solo header de 9 bytes)
    pub fn parsear_header(data: &[u8]) -> Option<(usize, u8, u8, u32)> {
        if data.len() < 9 {
            return None;
        }
        let longitud = ((data[0] as usize) << 16) | ((data[1] as usize) << 8) | (data[2] as usize);
        let tipo_frame = data[3];
        let flags = data[4];
        let stream_id = ((data[5] as u32) << 24)
            | ((data[6] as u32) << 16)
            | ((data[7] as u32) << 8)
            | (data[8] as u32);
        let stream_id = stream_id & 0x7FFFFFFF;
        Some((longitud, tipo_frame, flags, stream_id))
    }

    /// Crea un frame SETTINGS vacío (ACK o con settings)
    pub fn settings(ack: bool, settings: &[(u16, u32)]) -> Self {
        let mut payload = Vec::with_capacity(settings.len() * 6);
        for &(id, valor) in settings {
            payload.push((id >> 8) as u8);
            payload.push(id as u8);
            payload.push((valor >> 24) as u8);
            payload.push((valor >> 16) as u8);
            payload.push((valor >> 8) as u8);
            payload.push(valor as u8);
        }
        Self {
            tipo_frame: FRAME_SETTINGS,
            flags: if ack { FLAG_ACK } else { 0 },
            stream_id: 0,
            payload,
        }
    }

    /// Parsea un frame SETTINGS y retorna los pares (id, valor)
    pub fn parsear_settings(payload: &[u8]) -> Vec<(u16, u32)> {
        let mut settings = Vec::new();
        for chunk in payload.chunks(6) {
            if chunk.len() == 6 {
                let id = ((chunk[0] as u16) << 8) | (chunk[1] as u16);
                let valor = ((chunk[2] as u32) << 24)
                    | ((chunk[3] as u32) << 16)
                    | ((chunk[4] as u32) << 8)
                    | (chunk[5] as u32);
                settings.push((id, valor));
            }
        }
        settings
    }
}

/// Crea un frame HEADERS para respuesta HTTP/2
pub fn crear_frame_headers(
    stream_id: u32,
    cabeceras: &HashMap<String, String>,
    tabla: &mut TablaDinamica,
    end_stream: bool,
) -> Vec<u8> {
    let hpack_block = hpack_codificar(cabeceras, tabla);

    let mut flags: u8 = FLAG_END_HEADERS;
    if end_stream {
        flags |= FLAG_END_STREAM;
    }

    let frame = H2Frame {
        tipo_frame: FRAME_HEADERS,
        flags,
        stream_id,
        payload: hpack_block,
    };
    frame.serializar()
}

/// Crea un frame DATA
pub fn crear_frame_data(stream_id: u32, datos: &[u8], end_stream: bool) -> Vec<u8> {
    let frame = H2Frame {
        tipo_frame: FRAME_DATA,
        flags: if end_stream { FLAG_END_STREAM } else { 0 },
        stream_id,
        payload: datos.to_vec(),
    };
    frame.serializar()
}

/// Crea un frame RST_STREAM
pub fn crear_frame_rst_stream(stream_id: u32, error_code: u32) -> Vec<u8> {
    let payload = vec![
        (error_code >> 24) as u8,
        (error_code >> 16) as u8,
        (error_code >> 8) as u8,
        error_code as u8,
    ];
    let frame = H2Frame {
        tipo_frame: FRAME_RST_STREAM,
        flags: 0,
        stream_id,
        payload,
    };
    frame.serializar()
}

/// Crea un frame GOAWAY
pub fn crear_frame_goaway(last_stream_id: u32, error_code: u32, debug: &str) -> Vec<u8> {
    let mut payload = Vec::with_capacity(8 + debug.len());
    let ultimo = last_stream_id & 0x7FFFFFFF;
    payload.push((ultimo >> 24) as u8);
    payload.push((ultimo >> 16) as u8);
    payload.push((ultimo >> 8) as u8);
    payload.push(ultimo as u8);
    payload.push((error_code >> 24) as u8);
    payload.push((error_code >> 16) as u8);
    payload.push((error_code >> 8) as u8);
    payload.push(error_code as u8);
    payload.extend_from_slice(debug.as_bytes());
    let frame = H2Frame {
        tipo_frame: FRAME_GOAWAY,
        flags: 0,
        stream_id: 0,
        payload,
    };
    frame.serializar()
}

/// Crea un frame WINDOW_UPDATE
pub fn crear_frame_ventana_actualizar(stream_id: u32, increment: u32) -> Vec<u8> {
    let inc = increment & 0x7FFFFFFF;
    let payload = vec![
        (inc >> 24) as u8,
        (inc >> 16) as u8,
        (inc >> 8) as u8,
        inc as u8,
    ];
    let frame = H2Frame {
        tipo_frame: FRAME_WINDOW_UPDATE,
        flags: 0,
        stream_id,
        payload,
    };
    frame.serializar()
}

/// Crea un frame PING
pub fn crear_frame_ping(payload: &[u8; 8], ack: bool) -> Vec<u8> {
    let frame = H2Frame {
        tipo_frame: FRAME_PING,
        flags: if ack { FLAG_ACK } else { 0 },
        stream_id: 0,
        payload: payload.to_vec(),
    };
    frame.serializar()
}

/// Crea el preface mágico de cliente HTTP/2
pub fn crear_preface_cliente() -> Vec<u8> {
    H2_PREFACE.to_vec()
}

/// Detecta si un buffer de datos entrantes es HTTP/2 (Prior Knowledge)
pub fn detectar_h2(data: &[u8]) -> bool {
    data.len() >= 24 && &data[..24] == H2_PREFACE
}

/// Detecta si un buffer es upgrade h2c desde HTTP/1.1
pub fn detectar_h2c_upgrade(data: &str) -> Option<String> {
    let lower = data.to_lowercase();
    if lower.contains("upgrade: h2c") || lower.contains("upgrade: h2") {
        // Extraer HTTP2-Settings si existe
        for linea in data.lines() {
            let l = linea.to_lowercase();
            if l.starts_with("http2-settings:") {
                let settings = linea.split(':').nth(1).unwrap_or("").trim().to_string();
                return Some(settings);
            }
        }
        Some(String::new())
    } else {
        None
    }
}

/// Concatena cabeceras Forja (HashMap) a string con formato clave: valor
pub fn cabeceras_a_texto(cabeceras: &HashMap<String, String>) -> String {
    let mut partes = Vec::new();
    for (k, v) in cabeceras {
        partes.push(k.as_str());
        partes.push(v.as_str());
    }
    partes.join("|")
}

/// Parsea texto "clave|valor|..." a HashMap
pub fn texto_a_cabeceras(texto: &str) -> HashMap<String, String> {
    let mut mapa = HashMap::new();
    let partes: Vec<&str> = texto.split('|').collect();
    let mut i = 0;
    while i + 1 < partes.len() {
        mapa.insert(partes[i].to_string(), partes[i + 1].to_string());
        i += 2;
    }
    mapa
}

// ═══════════════════════════════════════════════════════════════════════
// HPACK — Decodificación (RFC 7541 §5)
// ═══════════════════════════════════════════════════════════════════════

pub fn hpack_decodificar(
    data: &[u8],
    tabla: &mut TablaDinamica,
) -> Option<HashMap<String, String>> {
    let mut cabeceras = HashMap::new();
    let mut offset = 0;

    while offset < data.len() {
        let byte = data[offset];

        if byte >= 0x80 {
            // ─── Indexed Header Field (1xxxxxxx) ───
            let idx = decodificar_integer(data, &mut offset, 7).ok()?;
            if idx == 0 {
                return None;
            }
            if let Some((name, valor)) = tabla.obtener(idx as usize) {
                cabeceras.insert(name.to_string(), valor.to_string());
            } else {
                return None;
            }
        } else if byte >= 0x40 {
            // ─── Literal with Incremental Indexing (01xxxxxx) ───
            let use_name_index = (byte & 0x3F) != 0;
            if use_name_index {
                let idx = decodificar_integer(data, &mut offset, 6).ok()?;
                let valor = decodificar_texto(data, &mut offset).ok()?;
                let entrada = tabla
                    .obtener(idx as usize)
                    .map(|(n, _)| (n.to_string(), valor.clone()));
                if let Some((name, val)) = entrada {
                    cabeceras.insert(name.clone(), val.clone());
                    tabla.add(&name, &val);
                } else {
                    return None;
                }
            } else {
                // decodificar nombre como string
                // El primer byte ya tiene 01, pero el integer encoding usa prefix 6
                // Si prefix == 0, entonces literal sin índice de nombre
                if byte & 0x3F == 0 {
                    offset += 1; // consumir el 0x40
                    let name = decodificar_texto(data, &mut offset).ok()?;
                    let valor = decodificar_texto(data, &mut offset).ok()?;
                    cabeceras.insert(name.clone(), valor.clone());
                    tabla.add(&name, &valor);
                } else {
                    let idx = decodificar_integer(data, &mut offset, 6).ok()?;
                    let valor = decodificar_texto(data, &mut offset).ok()?;
                    let entrada = tabla
                        .obtener(idx as usize)
                        .map(|(n, _)| (n.to_string(), valor.clone()));
                    if let Some((name, val)) = entrada {
                        cabeceras.insert(name.clone(), val.clone());
                        tabla.add(&name, &val);
                    } else {
                        return None;
                    }
                }
            }
        } else if byte >= 0x20 {
            // ─── Table Size Update (001xxxxx) ───
            let nuevo_tamano = decodificar_integer(data, &mut offset, 5).ok()? as usize;
            tabla.fijar_max_tamano(nuevo_tamano);
        } else {
            // ─── Literal without Indexing / Never Indexed (0000xxxx / 0001xxxx) ───
            let never_indexed = (byte & 0x10) != 0;
            let _ = never_indexed;
            let use_name_index = (byte & 0x0F) != 0;
            if use_name_index {
                let idx = decodificar_integer(data, &mut offset, 4).ok()?;
                let valor = decodificar_texto(data, &mut offset).ok()?;
                if let Some((name, _)) = tabla.obtener(idx as usize) {
                    cabeceras.insert(name.to_string(), valor);
                } else {
                    return None;
                }
            } else {
                let name = decodificar_texto(data, &mut offset).ok()?;
                let valor = decodificar_texto(data, &mut offset).ok()?;
                cabeceras.insert(name, valor);
            }
        }
    }

    Some(cabeceras)
}

// ═══════════════════════════════════════════════════════════════════════
// Funciones nativas para Forja
// ═══════════════════════════════════════════════════════════════════════
//
// Convenciones:
//   - Todo payload binario (HPACK, DATA, etc.) se pasa como Base64
//   - Las funciones que escriben en la red lo hacen directo al socket TCP
//   - _h2_leer_frame retorna "type|N|flags|N|stream_id|N|payload|B64"
//   - _h2_settings_default retorna en el mismo formato que leer_frame
//   - Las funciones _h2_enviar_* escriben frames completos al socket

/// Helper: decodifica Base64 a Vec<u8>
fn b64_decodificar(texto: &str) -> Result<Vec<u8>, ErrFast> {
    crate::base64::b64_decodificar(texto)
        .map_err(|_| ErrFast::TipoInv("h2_b64_error: base64 inválido".into()))
}

/// Helper: codifica Vec<u8> a Base64 String
fn b64_codificar(datos: &[u8]) -> String {
    crate::base64::b64_codificar(datos)
}

/// Helper: escribe raw bytes a un socket TCP (o TLS si está adjunto).
fn escribir_raw_socket(
    vm: &mut dyn Anfitrion,
    socket_idx: u32,
    datos: &[u8],
) -> Result<(), ErrFast> {
    #[cfg(feature = "h2-tls")]
    if let Some(r) = crate::native_h2_tls::tls_socket_escribir(socket_idx, datos) {
        return r
            .map(|_| ())
            .map_err(|e| ErrFast::TipoInv(format!("tls_error: {}", e)));
    }
    let stream_arc = {
        let state = vm.socket_obtener(socket_idx);
        match &state.tcp_stream {
            Some(arc) => arc.clone(),
            None => return Err(ErrFast::TipoInv("error_interno: socket no es TCP".into())),
        }
    };
    let mut stream = stream_arc.lock().unwrap();
    use std::io::Write;
    stream
        .write_all(datos)
        .map_err(|e| ErrFast::TipoInv(format!("error_io: {}", e)))
}

/// Helper: lee exactamente `buf.len()` bytes del socket TCP (o TLS adjunto).
fn leer_exacto_socket(
    vm: &mut dyn Anfitrion,
    socket_idx: u32,
    buf: &mut [u8],
) -> Result<bool, ErrFast> {
    #[cfg(feature = "h2-tls")]
    if let Some(r) = crate::native_h2_tls::tls_socket_leer_exacto(socket_idx, buf) {
        return match r {
            Ok(n) if n == buf.len() => Ok(true),
            Ok(_) => Ok(false),
            Err(e) => Err(ErrFast::TipoInv(format!("tls_error: {}", e))),
        };
    }
    let stream_arc = {
        let state = vm.socket_obtener(socket_idx);
        match &state.tcp_stream {
            Some(arc) => arc.clone(),
            None => return Err(ErrFast::TipoInv("error_interno: socket no es TCP".into())),
        }
    };
    let mut stream = stream_arc.lock().unwrap();
    use std::io::Read;
    let mut leer = 0;
    while leer < buf.len() {
        match stream.read(&mut buf[leer..]) {
            Ok(0) => return Ok(false),
            Ok(n) => leer += n,
            Err(e) => return Err(ErrFast::TipoInv(format!("error_io: {}", e))),
        }
    }
    Ok(true)
}

// ═══════════════════════════════════════════════════════════════════════
// _h2_preface()
// Retorna el texto del preface HTTP/2 (24 bytes ASCII)
// ═══════════════════════════════════════════════════════════════════════

pub fn nativo_h2_preface(
    vm: &mut dyn Anfitrion,
    _args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    let preface = crear_preface_cliente();
    let s =
        String::from_utf8(preface).map_err(|_| ErrFast::TipoInv("preface no es utf8".into()))?;
    Ok(ValorFast::texto(vm.reservar_texto(s.into())))
}

// ═══════════════════════════════════════════════════════════════════════
// _h2_escribir_frame(socket, type, flags, stream_id, payload_b64)
// Escribe un frame HTTP/2 completo al socket TCP.
// payload_b64: payload del frame codificado en Base64
// ═══════════════════════════════════════════════════════════════════════

pub fn nativo_h2_escribir_frame(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.len() < 5 {
        return Err(ErrFast::TipoInv(
            "_h2_escribir_frame requiere 5 args: socket, type, flags, stream_id, payload_b64"
                .into(),
        ));
    }
    let socket_idx = extraer_indice_socket(vm, args[0])?;
    let tipo_frame = obtener_entero(args[1])? as u8;
    let flags = obtener_entero(args[2])? as u8;
    let stream_id = obtener_entero(args[3])? as u32;
    let payload_b64 = obtener_texto(vm, args[4])?;

    // Decodificar payload de Base64
    let payload = b64_decodificar(&payload_b64)?;

    let frame = H2Frame {
        tipo_frame,
        flags,
        stream_id,
        payload,
    };
    let raw = frame.serializar();

    // Escribir raw al socket TCP
    escribir_raw_socket(vm, socket_idx, &raw)?;

    Ok(ValorFast::nulo())
}

// ═══════════════════════════════════════════════════════════════════════
// _h2_leer_frame(socket)
// Lee un frame HTTP/2 completo del socket TCP.
// Retorna: "type|N|flags|N|stream_id|N|payload|B64"
// ═══════════════════════════════════════════════════════════════════════

pub fn nativo_h2_leer_frame(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.is_empty() {
        return Err(ErrFast::TipoInv(
            "_h2_leer_frame requiere 1 argumento: socket".into(),
        ));
    }
    let socket_idx = extraer_indice_socket(vm, args[0])?;

    // Leer header de 9 bytes
    let mut header = [0u8; 9];
    if !leer_exacto_socket(vm, socket_idx, &mut header)? {
        return Ok(ValorFast::texto(vm.reservar_texto("".into())));
    }

    let (longitud, tipo_frame, flags, stream_id) = H2Frame::parsear_header(&header)
        .ok_or_else(|| ErrFast::TipoInv("h2_frame_invalido: header mal formado".into()))?;

    // Validar tamaño máximo
    if longitud > 16777215 {
        return Err(ErrFast::TipoInv("h2_frame_muy_grande: > 16MB".into()));
    }

    // Leer payload
    let mut payload = vec![0u8; longitud];
    if !leer_exacto_socket(vm, socket_idx, &mut payload)? {
        return Ok(ValorFast::texto(vm.reservar_texto("".into())));
    }

    // Codificar payload como Base64 (es binario: HPACK, DATA, etc.)
    let payload_b64 = b64_codificar(&payload);

    // Retornar como mapa: type|N|flags|N|stream_id|N|payload|B64
    let mapa = format!(
        "type|{}|flags|{}|stream_id|{}|payload|{}",
        tipo_frame, flags, stream_id, payload_b64
    );
    Ok(ValorFast::texto(vm.reservar_texto(mapa.into())))
}

// ═══════════════════════════════════════════════════════════════════════
// _hpack_codificar(cabeceras_texto) → Base64
// Codifica HPACK: recibe "clave|valor|clave|valor|..."
// Retorna: bloque HPACK codificado en Base64
// ═══════════════════════════════════════════════════════════════════════

pub fn nativo_hpack_codificar(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.is_empty() {
        return Err(ErrFast::TipoInv(
            "_hpack_codificar requiere 1 argumento: cabeceras_texto".into(),
        ));
    }
    let cabeceras_texto = obtener_texto(vm, args[0])?;
    let cabeceras = texto_a_cabeceras(&cabeceras_texto);
    let mut tabla = TablaDinamica::nuevo(4096);
    let bloque = hpack_codificar(&cabeceras, &mut tabla);
    let resultado_b64 = b64_codificar(&bloque);
    Ok(ValorFast::texto(vm.reservar_texto(resultado_b64.into())))
}

// ═══════════════════════════════════════════════════════════════════════
// _hpack_decodificar(hpack_b64) → cabeceras_texto
// Decodifica HPACK: recibe bloque HPACK en Base64
// Retorna: "clave|valor|clave|valor|..."
// ═══════════════════════════════════════════════════════════════════════

pub fn nativo_hpack_decodificar(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.is_empty() {
        return Err(ErrFast::TipoInv(
            "_hpack_decodificar requiere 1 argumento: hpack_b64".into(),
        ));
    }
    let hpack_b64 = obtener_texto(vm, args[0])?;
    let bloque = b64_decodificar(&hpack_b64)?;
    let mut tabla = TablaDinamica::nuevo(4096);
    let cabeceras = hpack_decodificar(&bloque, &mut tabla)
        .ok_or_else(|| ErrFast::TipoInv("hpack_error: fallo al decodificar".into()))?;
    let resultado = cabeceras_a_texto(&cabeceras);
    Ok(ValorFast::texto(vm.reservar_texto(resultado.into())))
}

fn tablas_hpack_socket(
) -> &'static std::sync::Mutex<std::collections::HashMap<(u32, bool), TablaDinamica>> {
    static TABLAS: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<(u32, bool), TablaDinamica>>,
    > = std::sync::OnceLock::new();
    TABLAS.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

pub fn nativo_hpack_codificar_socket(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.len() < 2 {
        return Err(ErrFast::TipoInv(
            "_hpack_codificar_socket requiere 2 args: socket, cabeceras_texto".into(),
        ));
    }
    let socket_idx = extraer_indice_socket(vm, args[0])?;
    let cabeceras_texto = obtener_texto(vm, args[1])?;
    let cabeceras = texto_a_cabeceras(&cabeceras_texto);
    let mut tablas = tablas_hpack_socket().lock().unwrap();
    let tabla = tablas
        .entry((socket_idx, true))
        .or_insert_with(|| TablaDinamica::nuevo(4096));
    let bloque = hpack_codificar(&cabeceras, tabla);
    let resultado_b64 = b64_codificar(&bloque);
    Ok(ValorFast::texto(vm.reservar_texto(resultado_b64.into())))
}

pub fn nativo_hpack_decodificar_socket(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.len() < 2 {
        return Err(ErrFast::TipoInv(
            "_hpack_decodificar_socket requiere 2 args: socket, hpack_b64".into(),
        ));
    }
    let socket_idx = extraer_indice_socket(vm, args[0])?;
    let hpack_b64 = obtener_texto(vm, args[1])?;
    let bloque = b64_decodificar(&hpack_b64)?;
    let mut tablas = tablas_hpack_socket().lock().unwrap();
    let tabla = tablas
        .entry((socket_idx, false))
        .or_insert_with(|| TablaDinamica::nuevo(4096));
    let cabeceras = hpack_decodificar(&bloque, tabla)
        .ok_or_else(|| ErrFast::TipoInv("hpack_error: fallo al decodificar".into()))?;
    let resultado = cabeceras_a_texto(&cabeceras);
    Ok(ValorFast::texto(vm.reservar_texto(resultado.into())))
}

// ═══════════════════════════════════════════════════════════════════════
// _h2_settings_default()
// Retorna un frame SETTINGS por defecto en formato leer_frame:
// "type|4|flags|0|stream_id|0|payload|B64"
// ═══════════════════════════════════════════════════════════════════════

pub fn nativo_h2_settings_predeterminado(
    vm: &mut dyn Anfitrion,
    _args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    let settings = H2Frame::settings(
        false,
        &[
            (SETTINGS_MAX_CONCURRENT_STREAMS, 100),
            (SETTINGS_INITIAL_WINDOW_SIZE, 65535),
            (SETTINGS_MAX_FRAME_SIZE, 16384),
        ],
    );
    let raw = settings.serializar();

    // Parsear el frame serializado para extraer payload
    let (longitud, _frame_type, flags, stream_id) = H2Frame::parsear_header(&raw[..9])
        .ok_or_else(|| ErrFast::TipoInv("h2_settings_invalido".into()))?;
    let payload = &raw[9..9 + longitud];
    let payload_b64 = b64_codificar(payload);

    let mapa = format!(
        "type|4|flags|{}|stream_id|{}|payload|{}",
        flags, stream_id, payload_b64
    );
    Ok(ValorFast::texto(vm.reservar_texto(mapa.into())))
}

// ═══════════════════════════════════════════════════════════════════════
// _h2_enviar_goaway(socket, last_stream_id, error_code)
// Envia un frame GOAWAY al socket.
// ═══════════════════════════════════════════════════════════════════════

pub fn nativo_h2_enviar_goaway(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.len() < 3 {
        return Err(ErrFast::TipoInv(
            "_h2_enviar_goaway requiere 3 args: socket, last_stream_id, error_code".into(),
        ));
    }
    let socket_idx = extraer_indice_socket(vm, args[0])?;
    let ultimo_id = obtener_entero(args[1])? as u32;
    let err_code = obtener_entero(args[2])? as u32;
    let raw = crear_frame_goaway(ultimo_id, err_code, "");
    escribir_raw_socket(vm, socket_idx, &raw)?;
    Ok(ValorFast::nulo())
}

// ═══════════════════════════════════════════════════════════════════════
// _h2_enviar_rst_stream(socket, stream_id, error_code)
// Envia un frame RST_STREAM al socket.
// ═══════════════════════════════════════════════════════════════════════

pub fn nativo_h2_enviar_rst_stream(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.len() < 3 {
        return Err(ErrFast::TipoInv(
            "_h2_enviar_rst_stream requiere 3 args: socket, stream_id, error_code".into(),
        ));
    }
    let socket_idx = extraer_indice_socket(vm, args[0])?;
    let stream_id = obtener_entero(args[1])? as u32;
    let err_code = obtener_entero(args[2])? as u32;
    let raw = crear_frame_rst_stream(stream_id, err_code);
    escribir_raw_socket(vm, socket_idx, &raw)?;
    Ok(ValorFast::nulo())
}

// ═══════════════════════════════════════════════════════════════════════
// _h2_enviar_window_update(socket, stream_id, increment)
// Envia un frame WINDOW_UPDATE al socket.
// ═══════════════════════════════════════════════════════════════════════

pub fn nativo_h2_enviar_ventana_actualizar(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.len() < 3 {
        return Err(ErrFast::TipoInv(
            "_h2_enviar_window_update requiere 3 args: socket, stream_id, increment".into(),
        ));
    }
    let socket_idx = extraer_indice_socket(vm, args[0])?;
    let stream_id = obtener_entero(args[1])? as u32;
    let increment = obtener_entero(args[2])? as u32;
    let raw = crear_frame_ventana_actualizar(stream_id, increment);
    escribir_raw_socket(vm, socket_idx, &raw)?;
    Ok(ValorFast::nulo())
}

// ═══════════════════════════════════════════════════════════════════════
// _h2_enviar_ping(socket, payload_8b64)
// Envia un frame PING al socket. payload_8b64: 8 bytes en Base64.
// ═══════════════════════════════════════════════════════════════════════

pub fn nativo_h2_enviar_ping(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.len() < 2 {
        return Err(ErrFast::TipoInv(
            "_h2_enviar_ping requiere 2 args: socket, payload_8b64".into(),
        ));
    }
    let socket_idx = extraer_indice_socket(vm, args[0])?;
    let payload_b64 = obtener_texto(vm, args[1])?;
    let payload_bytes = b64_decodificar(&payload_b64)?;
    let mut ping_payload = [0u8; 8];
    for (i, &b) in payload_bytes.iter().take(8).enumerate() {
        ping_payload[i] = b;
    }
    let raw = crear_frame_ping(&ping_payload, false);
    escribir_raw_socket(vm, socket_idx, &raw)?;
    Ok(ValorFast::nulo())
}

// ═══════════════════════════════════════════════════════════════════════
// _h2_enviar_bytes_raw(socket, data_b64)
// Escribe datos binarios raw (decodificados de Base64) a un socket TCP.
// Util para enviar el preface HTTP/2 manualmente.
// ═══════════════════════════════════════════════════════════════════════

pub fn nativo_h2_enviar_bytes_raw(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.len() < 2 {
        return Err(ErrFast::TipoInv(
            "_h2_enviar_bytes_raw requiere 2 args: socket, data_b64".into(),
        ));
    }
    let socket_idx = extraer_indice_socket(vm, args[0])?;
    let data_b64 = obtener_texto(vm, args[1])?;
    let data = b64_decodificar(&data_b64)?;
    escribir_raw_socket(vm, socket_idx, &data)?;
    Ok(ValorFast::nulo())
}

// ═══════════════════════════════════════════════════════════════════════
// _h2_b64_unir(a_b64, b_b64)
// Concatena dos payloads binarios codificados en Base64 (CONTINUATION).
// ═══════════════════════════════════════════════════════════════════════

pub fn nativo_h2_b64_unir(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.len() < 2 {
        return Err(ErrFast::TipoInv(
            "_h2_b64_unir requiere 2 args: a_b64, b_b64".into(),
        ));
    }
    let a = obtener_texto(vm, args[0])?;
    let b = obtener_texto(vm, args[1])?;
    let mut datos = b64_decodificar(&a)?;
    datos.extend_from_slice(&b64_decodificar(&b)?);
    Ok(ValorFast::texto(
        vm.reservar_texto(b64_codificar(&datos).into()),
    ))
}

// ═══════════════════════════════════════════════════════════════════════
// _h2_b64_trozo(b64, inicio, largo)
// Corta bytes de un payload Base64 sin romper UTF-8 (DATA fragmentado).
// ═══════════════════════════════════════════════════════════════════════

pub fn nativo_h2_b64_trozo(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.len() < 3 {
        return Err(ErrFast::TipoInv(
            "_h2_b64_trozo requiere 3 args: b64, inicio, largo".into(),
        ));
    }
    let b64 = obtener_texto(vm, args[0])?;
    let inicio = obtener_entero(args[1])?.max(0) as usize;
    let largo = obtener_entero(args[2])?.max(0) as usize;
    let datos = b64_decodificar(&b64)?;
    let trozo: &[u8] = if inicio >= datos.len() {
        &[]
    } else {
        let fin = inicio.saturating_add(largo).min(datos.len());
        &datos[inicio..fin]
    };
    Ok(ValorFast::texto(
        vm.reservar_texto(b64_codificar(trozo).into()),
    ))
}

// ═══════════════════════════════════════════════════════════════════════
// _h2_ventana_incremento(payload_b64) -> entero
// Lee el incremento de 31 bits de un frame WINDOW_UPDATE.
// ═══════════════════════════════════════════════════════════════════════

pub fn nativo_h2_ventana_incremento(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.is_empty() {
        return Err(ErrFast::TipoInv(
            "_h2_ventana_incremento requiere 1 argumento: payload_b64".into(),
        ));
    }
    let b64 = obtener_texto(vm, args[0])?;
    let datos = b64_decodificar(&b64)?;
    if datos.len() < 4 {
        return Err(ErrFast::TipoInv(
            "h2_window_update_invalido: payload menor a 4 bytes".into(),
        ));
    }
    let incremento = (((datos[0] & 0x7f) as i64) << 24)
        | ((datos[1] as i64) << 16)
        | ((datos[2] as i64) << 8)
        | (datos[3] as i64);
    Ok(ValorFast::entero(incremento))
}

// ═══════════════════════════════════════════════════════════════════════
// _h2_negociar_h2c(socket, cabeceras_h1)
// Detecta upgrade h2c en cabeceras HTTP/1.1 y completa la negociación.
// Retorna bool: verdadero si el upgrade fue exitoso.
// ═══════════════════════════════════════════════════════════════════════

pub fn nativo_h2_negociar_h2c(
    vm: &mut dyn Anfitrion,
    args: &[ValorFast],
) -> Result<ValorFast, ErrFast> {
    if args.len() < 2 {
        return Err(ErrFast::TipoInv(
            "_h2_negociar_h2c requiere 2 args: socket, cabeceras_h1".into(),
        ));
    }
    let socket_idx = extraer_indice_socket(vm, args[0])?;
    let cabeceras_h1 = obtener_texto(vm, args[1])?;

    // Detectar si es upgrade h2c
    let _settings_val = match detectar_h2c_upgrade(&cabeceras_h1) {
        Some(s) => s,
        None => return Ok(ValorFast::booleano(false)),
    };

    // Enviar respuesta 101 Switching Protocols
    let respuesta =
        "HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: h2c\r\n\r\n";
    escribir_raw_socket(vm, socket_idx, respuesta.as_bytes())?;

    // Enviar SETTINGS inicial
    let settings = H2Frame::settings(
        false,
        &[
            (SETTINGS_MAX_CONCURRENT_STREAMS, 100),
            (SETTINGS_INITIAL_WINDOW_SIZE, 65535),
        ],
    );
    let raw = settings.serializar();
    escribir_raw_socket(vm, socket_idx, &raw)?;

    Ok(ValorFast::booleano(true))
}

#[cfg(test)]
mod huffman_tests {
    use super::*;

    #[test]
    fn huffman_ida_y_vuelta() {
        let texto = ":authority\nwww.example.com 0123456789 ~!@";
        let codificado = huffman_codificar(texto);
        let decodificado = huffman_decodificar(&codificado).expect("decodificar huffman");
        assert_eq!(decodificado, texto.as_bytes());
    }

    #[test]
    fn huffman_ejemplo_rfc7541() {
        let codificado = huffman_codificar("www.example.com");
        assert_eq!(
            codificado,
            vec![0xf1, 0xe3, 0xc2, 0xe5, 0xf2, 0x3a, 0x6b, 0xa0, 0xab, 0x90, 0xf4, 0xff]
        );
    }
}
