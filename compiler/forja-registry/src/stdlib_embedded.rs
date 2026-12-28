// Forja — stdlib embebida en el binario del compilador
//
// Todas las librerías estándar (stdlib/std/*.fa)
// se compilan dentro del ejecutable mediante include_str!().
// Esto elimina la dependencia del sistema de archivos en tiempo de ejecución.
//
// El PaqueteResolver busca aquí primero antes de ir a disco.

// ═════════════════════════════════════════════════════════════════════════
// stdlib/std/
// ═════════════════════════════════════════════════════════════════════════
pub const ALEATORIO: &str = include_str!("../../../library/std/aleatorio.fa");
pub const ANDROID: &str = include_str!("../../../library/std/android.fa");
pub const ANSI: &str = include_str!("../../../library/std/ansi.fa");
pub const ARCHIVO: &str = include_str!("../../../library/std/archivo.fa");
pub const ARG: &str = include_str!("../../../library/std/arg.fa");
pub const ATOMICOS: &str = include_str!("../../../library/std/atomicos.fa");
pub const AUTH: &str = include_str!("../../../library/std/auth.fa");
pub const BINARIO: &str = include_str!("../../../library/std/binario.fa");
pub const CLIENTE_H2: &str = include_str!("../../../library/std/cliente_h2.fa");
pub const CLIENTE_H3: &str = include_str!("../../../library/std/cliente_h3.fa");
pub const CLIENTE_HTTP: &str = include_str!("../../../library/std/cliente_http.fa");
pub const CODIFICACION: &str = include_str!("../../../library/std/codificacion.fa");
pub const COLECCIONES: &str = include_str!("../../../library/std/colecciones.fa");
pub const CONCURRENCIA: &str = include_str!("../../../library/std/concurrencia.fa");
pub const CRYPTO: &str = include_str!("../../../library/std/crypto.fa");
pub const COMPARTIDO: &str = include_str!("../../../library/std/compartido.fa");
pub const CSV: &str = include_str!("../../../library/std/csv.fa");
pub const DATOS: &str = include_str!("../../../library/std/datos.fa");
pub const ENV: &str = include_str!("../../../library/std/env.fa");
pub const FECHA: &str = include_str!("../../../library/std/fecha.fa");
pub const FFI: &str = include_str!("../../../library/std/ffi.fa");
pub const GZIP: &str = include_str!("../../../library/std/gzip.fa");
pub const HASH: &str = include_str!("../../../library/std/hash.fa");
pub const HEX: &str = include_str!("../../../library/std/hex.fa");
pub const IO: &str = include_str!("../../../library/std/io.fa");
pub const JSON: &str = include_str!("../../../library/std/json.fa");
pub const LIMITADOR: &str = include_str!("../../../library/std/limitador.fa");
pub const LOG: &str = include_str!("../../../library/std/log.fa");
pub const MATEMATICA: &str = include_str!("../../../library/std/matematica.fa");
pub const MMAP: &str = include_str!("../../../library/std/mmap.fa");
pub const PERFILADO: &str = include_str!("../../../library/std/perfilado.fa");
pub const PLANTILLAS: &str = include_str!("../../../library/std/plantillas.fa");
pub const PROCESO: &str = include_str!("../../../library/std/proceso.fa");
pub const PRUEBA: &str = include_str!("../../../library/std/prueba.fa");
pub const QUIC: &str = include_str!("../../../library/std/quic.fa");
pub const SANDBOX: &str = include_str!("../../../library/std/sandbox.fa");
pub const RED: &str = include_str!("../../../library/std/red.fa");
pub const REDIS: &str = include_str!("../../../library/std/redis.fa");
pub const RESULTADO: &str = include_str!("../../../library/std/resultado.fa");
pub const RUTA: &str = include_str!("../../../library/std/ruta.fa");
pub const SENALES: &str = include_str!("../../../library/std/señales.fa");
pub const SERVIDOR_H2: &str = include_str!("../../../library/std/servidor_h2.fa");
pub const SESION: &str = include_str!("../../../library/std/sesion.fa");
pub const SERVIDOR_WEB: &str = include_str!("../../../library/std/servidor_web.fa");
pub const SISTEMA: &str = include_str!("../../../library/std/sistema.fa");
pub const SOCKETS: &str = include_str!("../../../library/std/sockets.fa");
pub const SQLITE: &str = include_str!("../../../library/std/sqlite.fa");
pub const TEMPORIZADOR: &str = include_str!("../../../library/std/temporizador.fa");
pub const TEXTO: &str = include_str!("../../../library/std/texto.fa");
pub const TLS: &str = include_str!("../../../library/std/tls.fa");
pub const TRABAJOS: &str = include_str!("../../../library/std/trabajos.fa");
pub const TOML: &str = include_str!("../../../library/std/toml.fa");
pub const TUI: &str = include_str!("../../../library/std/tui.fa");
pub const UI: &str = include_str!("../../../library/std/ui.fa");
pub const URL: &str = include_str!("../../../library/std/url.fa");
pub const VISTA: &str = include_str!("../../../library/std/vista.fa");
pub const WEBSOCKET: &str = include_str!("../../../library/std/websocket.fa");
pub const XHB: &str = include_str!("../../../library/std/xhb.fa");

/// Mapa descriptor: asocia cada nombre de importación (ej: "std/io") con el
/// contenido fuente del módulo embebido.
///
/// Los nombres son exactamente como se usan en `importar` (sin comillas):
///   importar std/io         → nombre = "std/io"
#[derive(Debug, Clone, Copy)]
pub struct ModuloEmbebido {
    /// Nombre usado en `importar` (ej: "std/io")
    pub nombre: &'static str,
    /// Contenido fuente del módulo
    pub fuente: &'static str,
}

/// Lista completa de todos los módulos embebidos.
pub const MODULOS: &[ModuloEmbebido] = &[
    ModuloEmbebido {
        nombre: "std/android",
        fuente: ANDROID,
    },
    ModuloEmbebido {
        nombre: "std/aleatorio",
        fuente: ALEATORIO,
    },
    ModuloEmbebido {
        nombre: "std/ansi",
        fuente: ANSI,
    },
    ModuloEmbebido {
        nombre: "std/archivo",
        fuente: ARCHIVO,
    },
    ModuloEmbebido {
        nombre: "std/arg",
        fuente: ARG,
    },
    ModuloEmbebido {
        nombre: "std/auth",
        fuente: AUTH,
    },
    ModuloEmbebido {
        nombre: "std/atomicos",
        fuente: ATOMICOS,
    },
    ModuloEmbebido {
        nombre: "std/binario",
        fuente: BINARIO,
    },
    ModuloEmbebido {
        nombre: "std/cliente_h2",
        fuente: CLIENTE_H2,
    },
    ModuloEmbebido {
        nombre: "std/cliente_h3",
        fuente: CLIENTE_H3,
    },
    ModuloEmbebido {
        nombre: "std/cliente_http",
        fuente: CLIENTE_HTTP,
    },
    ModuloEmbebido {
        nombre: "std/codificacion",
        fuente: CODIFICACION,
    },
    ModuloEmbebido {
        nombre: "std/colecciones",
        fuente: COLECCIONES,
    },
    ModuloEmbebido {
        nombre: "std/concurrencia",
        fuente: CONCURRENCIA,
    },
    ModuloEmbebido {
        nombre: "std/crypto",
        fuente: CRYPTO,
    },
    ModuloEmbebido {
        nombre: "std/compartido",
        fuente: COMPARTIDO,
    },
    ModuloEmbebido {
        nombre: "std/csv",
        fuente: CSV,
    },
    ModuloEmbebido {
        nombre: "std/datos",
        fuente: DATOS,
    },
    ModuloEmbebido {
        nombre: "std/env",
        fuente: ENV,
    },
    ModuloEmbebido {
        nombre: "std/fecha",
        fuente: FECHA,
    },
    ModuloEmbebido {
        nombre: "std/ffi",
        fuente: FFI,
    },
    ModuloEmbebido {
        nombre: "std/gzip",
        fuente: GZIP,
    },
    ModuloEmbebido {
        nombre: "std/hash",
        fuente: HASH,
    },
    ModuloEmbebido {
        nombre: "std/hex",
        fuente: HEX,
    },
    ModuloEmbebido {
        nombre: "std/io",
        fuente: IO,
    },
    ModuloEmbebido {
        nombre: "std/json",
        fuente: JSON,
    },
    ModuloEmbebido {
        nombre: "std/limitador",
        fuente: LIMITADOR,
    },
    ModuloEmbebido {
        nombre: "std/log",
        fuente: LOG,
    },
    ModuloEmbebido {
        nombre: "std/matematica",
        fuente: MATEMATICA,
    },
    ModuloEmbebido {
        nombre: "std/mmap",
        fuente: MMAP,
    },
    ModuloEmbebido {
        nombre: "std/perfilado",
        fuente: PERFILADO,
    },
    ModuloEmbebido {
        nombre: "std/proceso",
        fuente: PROCESO,
    },
    ModuloEmbebido {
        nombre: "std/plantillas",
        fuente: PLANTILLAS,
    },
    ModuloEmbebido {
        nombre: "std/prueba",
        fuente: PRUEBA,
    },
    ModuloEmbebido {
        nombre: "std/quic",
        fuente: QUIC,
    },
    ModuloEmbebido {
        nombre: "std/redis",
        fuente: REDIS,
    },
    ModuloEmbebido {
        nombre: "std/sandbox",
        fuente: SANDBOX,
    },
    ModuloEmbebido {
        nombre: "std/red",
        fuente: RED,
    },
    ModuloEmbebido {
        nombre: "std/resultado",
        fuente: RESULTADO,
    },
    ModuloEmbebido {
        nombre: "std/ruta",
        fuente: RUTA,
    },
    ModuloEmbebido {
        nombre: "std/señales",
        fuente: SENALES,
    },
    ModuloEmbebido {
        nombre: "std/servidor_h2",
        fuente: SERVIDOR_H2,
    },
    ModuloEmbebido {
        nombre: "std/servidor_web",
        fuente: SERVIDOR_WEB,
    },
    ModuloEmbebido {
        nombre: "std/sesion",
        fuente: SESION,
    },
    ModuloEmbebido {
        nombre: "std/sistema",
        fuente: SISTEMA,
    },
    ModuloEmbebido {
        nombre: "std/sockets",
        fuente: SOCKETS,
    },
    ModuloEmbebido {
        nombre: "std/sqlite",
        fuente: SQLITE,
    },
    ModuloEmbebido {
        nombre: "std/temporizador",
        fuente: TEMPORIZADOR,
    },
    ModuloEmbebido {
        nombre: "std/texto",
        fuente: TEXTO,
    },
    ModuloEmbebido {
        nombre: "std/tls",
        fuente: TLS,
    },
    ModuloEmbebido {
        nombre: "std/toml",
        fuente: TOML,
    },
    ModuloEmbebido {
        nombre: "std/trabajos",
        fuente: TRABAJOS,
    },
    ModuloEmbebido {
        nombre: "std/tui",
        fuente: TUI,
    },
    ModuloEmbebido {
        nombre: "std/ui",
        fuente: UI,
    },
    ModuloEmbebido {
        nombre: "std/url",
        fuente: URL,
    },
    ModuloEmbebido {
        nombre: "std/vista",
        fuente: VISTA,
    },
    ModuloEmbebido {
        nombre: "std/websocket",
        fuente: WEBSOCKET,
    },
    ModuloEmbebido {
        nombre: "std/xhb",
        fuente: XHB,
    },
];

/// Busca un módulo embebido por nombre (exactamente como se usa en `importar`).
/// Retorna `Some(fuente)` si existe.
pub fn obtener(nombre: &str) -> Option<&'static str> {
    MODULOS
        .iter()
        .find(|m| m.nombre == nombre)
        .map(|m| m.fuente)
}

/// Retorna true si el nombre corresponde a un módulo de stdlib embebido.
pub fn existe(nombre: &str) -> bool {
    MODULOS.iter().any(|m| m.nombre == nombre)
}
