#![allow(unused_variables)]

use crate::ast::*;
use crate::bytecode::Opcode;
use crate::error::ErrorForja;
use crate::lexer::Lexer;
use crate::paquete_resolver::PaqueteResolver;
use crate::parser::Parser;
use crate::tabla_simbolos::IdSimbolo;
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;

/// Identificador único de módulo = IdSimbolo de su ruta canónica
pub type IdModulo = IdSimbolo;

/// Metadatos de un módulo cargado
#[derive(Debug, Clone)]
pub struct ModuloInformacion {
    pub ruta_fuente: String,
    pub fuente_hash: u64,
    pub funciones: Vec<IdSimbolo>,
    pub variables_globales: Vec<(String, bool)>, // (nombre, mutable)
    pub imports: Vec<IdModulo>,
    pub dependents: Vec<IdModulo>,
    pub bytecode: Vec<Opcode>,
    pub version: u32,
}

/// Caché central de módulos
#[derive(Debug, Clone)]
pub struct ModuloCache {
    pub por_ruta: HashMap<String, IdModulo>,
    pub por_id: HashMap<IdModulo, ModuloInformacion>,
    pub grafo_importaciones: HashMap<IdModulo, Vec<IdModulo>>,
    pub grafo_dependientes: HashMap<IdModulo, Vec<IdModulo>>,
}

impl Default for ModuloCache {
    fn default() -> Self {
        Self::nuevo()
    }
}

impl ModuloCache {
    pub fn nuevo() -> Self {
        ModuloCache {
            por_ruta: HashMap::new(),
            por_id: HashMap::new(),
            grafo_importaciones: HashMap::new(),
            grafo_dependientes: HashMap::new(),
        }
    }
}

pub struct ModuloResolver {
    raiz_directorio: PathBuf,
    cache: HashMap<String, Programa>,
    /// Dependencias transitivas (archivo, hash de fuente) por archivo resuelto.
    dependencias_por_archivo: HashMap<String, Vec<(String, u64)>>,
    /// Ruta solicitada (`importar "..."`) → archivo real resuelto.
    archivos_resueltos: HashMap<String, String>,
    pub paquete_resolver: Option<PaqueteResolver>,
    /// Caché de módulos enriquecido con metadatos (Fase 2)
    pub cache_modulos: ModuloCache,
    /// Nombres que exporta **cada módulo por sí mismo** (sin los que trae de sus
    /// propios imports). Hace falta para detectar nombres ambiguos entre dos
    /// módulos importados: el programa inlineado ya no distingue de dónde viene
    /// cada función.
    pub nombres_propios: std::collections::HashMap<String, Vec<String>>,
}

/// Versión del formato de la caché persistente de módulos.
const VERSION_CACHE_MODULO: u32 = 1;

#[derive(serde::Serialize, serde::Deserialize)]
struct EntradaCacheModulo {
    version: u32,
    propios: Vec<String>,
    /// (archivo, hash de fuente) propios y de todos los imports transitivos.
    deps: Vec<(String, u64)>,
    programa: Programa,
}

fn hash_texto(texto: &str) -> u64 {
    let mut h = DefaultHasher::new();
    texto.hash(&mut h);
    h.finish()
}

/// Directorio de caché de módulos (se puede cambiar con `FORJA_MODULO_CACHE`;
/// `FORJA_SIN_CACHE_MODULOS` la desactiva).
fn directorio_cache_modulos() -> Option<PathBuf> {
    if std::env::var_os("FORJA_SIN_CACHE_MODULOS").is_some() {
        return None;
    }
    Some(
        std::env::var_os("FORJA_MODULO_CACHE")
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("forja-module-cache")),
    )
}

fn clave_cache_modulo(archivo: &str, fuente_hash: u64) -> String {
    let mut h = DefaultHasher::new();
    env!("CARGO_PKG_VERSION").hash(&mut h);
    VERSION_CACHE_MODULO.hash(&mut h);
    archivo.hash(&mut h);
    fuente_hash.hash(&mut h);
    format!("{:016x}", h.finish())
}

fn leer_entrada_modulo(clave: &str) -> Option<EntradaCacheModulo> {
    let directorio = directorio_cache_modulos()?;
    let texto = std::fs::read_to_string(directorio.join(format!("{clave}.json"))).ok()?;
    let entrada: EntradaCacheModulo = serde_json::from_str(&texto).ok()?;
    (entrada.version == VERSION_CACHE_MODULO).then_some(entrada)
}

fn escribir_entrada_modulo(clave: &str, entrada: &EntradaCacheModulo) {
    let Some(directorio) = directorio_cache_modulos() else {
        return;
    };
    if std::fs::create_dir_all(&directorio).is_err() {
        return;
    }
    let Ok(texto) = serde_json::to_string(entrada) else {
        return;
    };
    let temporal = directorio.join(format!("{clave}.tmp{}", std::process::id()));
    if std::fs::write(&temporal, texto).is_ok() {
        let _ = std::fs::rename(&temporal, directorio.join(format!("{clave}.json")));
        let _ = std::fs::remove_file(&temporal);
    }
}

fn deps_coinciden(deps: &[(String, u64)]) -> bool {
    deps.iter().all(|(ruta, hash)| {
        std::fs::read_to_string(ruta)
            .map(|texto| hash_texto(&texto) == *hash)
            .unwrap_or(false)
    })
}

fn juntar_deps(destino: &mut Vec<(String, u64)>, nuevas: &[(String, u64)]) {
    for (ruta, hash) in nuevas {
        if !destino.iter().any(|(r, _)| r == ruta) {
            destino.push((ruta.clone(), *hash));
        }
    }
}

fn nombre_declaracion(decl: &Declaracion) -> Option<&String> {
    match decl {
        Declaracion::Funcion { nombre, .. }
        | Declaracion::Clase { nombre, .. }
        | Declaracion::Enum { nombre, .. }
        | Declaracion::Rasgo { nombre, .. } => Some(nombre),
        _ => None,
    }
}

fn nombre_declaracion_mut(decl: &mut Declaracion) -> Option<&mut String> {
    match decl {
        Declaracion::Funcion { nombre, .. }
        | Declaracion::Clase { nombre, .. }
        | Declaracion::Enum { nombre, .. }
        | Declaracion::Rasgo { nombre, .. } => Some(nombre),
        _ => None,
    }
}

/// Si un módulo importado declara una función/clase con el mismo nombre que
/// el módulo actual, se prefija el importado (`alias__nombre`) para que ambos
/// coexistan y una llamada calificada `alias.nombre` vaya al correcto.
fn renombrar_colisiones_importadas(
    alias: &str,
    sub: &mut Programa,
    propios: &[String],
    mangle: &mut std::collections::HashMap<(String, String), String>,
) {
    let mut renames: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    for decl in &sub.declaraciones {
        if let Some(nombre) = nombre_declaracion(decl) {
            if propios.iter().any(|p| p == nombre) {
                renames.insert(nombre.clone(), format!("{alias}__{nombre}"));
            }
        }
    }
    if renames.is_empty() {
        return;
    }
    for decl in &mut sub.declaraciones {
        forja_hir::imports::renombrar_llamadas(decl, &renames);
        if let Some(nombre) = nombre_declaracion_mut(decl) {
            if let Some(nuevo) = renames.get(nombre) {
                *nombre = nuevo.clone();
            }
        }
    }
    for (nombre, nuevo) in renames {
        mangle.insert((alias.to_string(), nombre), nuevo);
    }
}

impl ModuloResolver {
    pub fn nuevo(raiz_directorio: &str) -> Self {
        ModuloResolver {
            raiz_directorio: PathBuf::from(raiz_directorio),
            cache: HashMap::new(),
            dependencias_por_archivo: HashMap::new(),
            archivos_resueltos: HashMap::new(),
            paquete_resolver: None,
            cache_modulos: ModuloCache::nuevo(),
            nombres_propios: std::collections::HashMap::new(),
        }
    }

    /// Calcula el hash de un archivo fuente usando DefaultHasher (SipHash)
    pub fn hash_fuente(ruta: &str) -> u64 {
        match std::fs::read(ruta) {
            Ok(data) => {
                let mut hasher = DefaultHasher::new();
                data.hash(&mut hasher);
                hasher.finish()
            }
            Err(_) => 0,
        }
    }

    /// Resuelve un módulo y retorna su IdModulo junto con el Programa
    pub fn resolver_con_id(&mut self, ruta: &str) -> Result<(Programa, IdModulo), Vec<ErrorForja>> {
        let ruta_limpia = ruta.replace('\\', "/");
        if ruta_limpia.contains("..") {
            return Err(vec![ErrorForja::nuevo(
                crate::error::ErrorTipo::ErrorSemantico,
                0,
                0,
                &format!("Ruta de módulo inválida: '{}'", ruta),
                "Las rutas de módulo no pueden contener '..'.",
            )]);
        }

        let es_absoluta = ruta_limpia.starts_with('/')
            || (ruta_limpia.len() >= 3
                && ruta_limpia.as_bytes()[0].is_ascii_alphabetic()
                && ruta_limpia.as_bytes()[1] == b':'
                && (ruta_limpia.as_bytes()[2] == b'/' || ruta_limpia.as_bytes()[2] == b'\\'));

        let (ruta_key, path) = if es_absoluta {
            (ruta_limpia.clone(), std::path::PathBuf::from(&ruta_limpia))
        } else {
            let clean = ruta_limpia.trim_start_matches('/');
            let p = self.raiz_directorio.join(format!("{}.fa", clean));
            (clean.to_string(), p)
        };

        // Intentar obtener del cache primero
        if let Some(prog) = self.cache.get(&ruta_key) {
            let modulo_id = self
                .cache_modulos
                .por_ruta
                .get(&ruta_key)
                .copied()
                .unwrap_or(IdSimbolo(0));
            return Ok((prog.clone(), modulo_id));
        }

        // Intentar resolver la ruta localmente
        if let Ok(canonical) = path.canonicalize() {
            let canonical_str = canonical.to_str().unwrap_or("").to_string();
            let modulo_id = IdSimbolo(
                canonical_str
                    .bytes()
                    .fold(0u32, |acc, b| acc.wrapping_mul(31).wrapping_add(b as u32)),
            );

            if es_absoluta
                || canonical.starts_with(
                    self.raiz_directorio
                        .canonicalize()
                        .unwrap_or(self.raiz_directorio.clone()),
                )
            {
                // Verificar límite de tamaño antes de leer
                let meta = std::fs::metadata(&canonical).map_err(|e| {
                    vec![ErrorForja::nuevo(
                        crate::error::ErrorTipo::ErrorSemantico,
                        0,
                        0,
                        &format!("No se pudo leer el módulo '{}': {}", ruta, e),
                        "Verificá que el archivo exista.",
                    )]
                })?;
                let tamano = meta.len();
                let max_bytes = crate::MAX_ARCHIVO_DEFAULT_MB * 1024 * 1024;
                if tamano > max_bytes {
                    return Err(vec![ErrorForja::nuevo(
                        crate::error::ErrorTipo::LimiteArchivo {
                            ruta: canonical.to_string_lossy().into(),
                            max: crate::MAX_ARCHIVO_DEFAULT_MB,
                            actual: tamano,
                        },
                        0, 0,
                        &format!("El módulo importado '{}' excede el límite de tamaño de {} MB (tamaño actual: {:.2} MB)",
                            ruta, crate::MAX_ARCHIVO_DEFAULT_MB, tamano as f64 / (1024.0 * 1024.0)),
                        "Aumentá `max_archivo_mb` en forja.yaml para subir el límite al compilar el archivo principal.",
                    )]);
                }
                let fuente = std::fs::read_to_string(&canonical).map_err(|e| {
                    vec![ErrorForja::nuevo(
                        crate::error::ErrorTipo::ErrorSemantico,
                        0,
                        0,
                        &format!("No se pudo leer el módulo '{}': {}", ruta, e),
                        "Verificá que el archivo exista.",
                    )]
                })?;
                let fuente_hash = hash_texto(&fuente);
                let clave_cache = clave_cache_modulo(&canonical_str, fuente_hash);
                if let Some(entrada) = leer_entrada_modulo(&clave_cache) {
                    if deps_coinciden(&entrada.deps) {
                        self.nombres_propios
                            .insert(ruta_key.clone(), entrada.propios.clone());
                        self.dependencias_por_archivo
                            .insert(canonical_str.clone(), entrada.deps.clone());
                        self.archivos_resueltos
                            .insert(ruta.to_string(), canonical_str.clone());
                        self.cache
                            .insert(ruta_key.clone(), entrada.programa.clone());
                        self.cache_modulos.por_ruta.insert(ruta_key, modulo_id);
                        return Ok((entrada.programa, modulo_id));
                    }
                }
                let mut lexer = Lexer::nuevo(&fuente);
                let tokens = lexer.tokenize()?;
                let mut parser = Parser::nuevo(tokens);
                let mut programa = parser.parsear()?;

                let propios = nombres_declarados(&programa);
                self.nombres_propios
                    .insert(ruta_key.clone(), propios.clone());
                let mut deps: Vec<(String, u64)> = vec![(canonical_str.clone(), fuente_hash)];
                // Resolver imports anidados
                let mut final_decls = Vec::new();
                let mut alias_modulos: std::collections::HashMap<
                    String,
                    std::collections::HashSet<String>,
                > = std::collections::HashMap::new();
                let mut mangle: std::collections::HashMap<(String, String), String> =
                    std::collections::HashMap::new();
                for decl in programa.declaraciones {
                    if let Declaracion::Importar(ref sub_ruta) = decl {
                        let (mut sub, _sub_id) = self.resolver_con_id(sub_ruta)?;
                        if let Some(sub_archivo) = self.archivos_resueltos.get(sub_ruta).cloned() {
                            if let Some(sub_deps) =
                                self.dependencias_por_archivo.get(&sub_archivo).cloned()
                            {
                                juntar_deps(&mut deps, &sub_deps);
                            }
                        }
                        let alias = sub_ruta.rsplit('/').next().unwrap_or(sub_ruta).to_string();
                        renombrar_colisiones_importadas(&alias, &mut sub, &propios, &mut mangle);
                        registrar_alias(&self.nombres_propios, &mut alias_modulos, sub_ruta, &sub);
                        final_decls.extend(sub.declaraciones);
                    } else if let Declaracion::ImportarExterna(ref ruta) = decl {
                        // Cargar la librería externa en el registro FFI
                        let ruta_clone = ruta.clone();
                        crate::ffi::cargar_libreria(&ruta_clone).map_err(|e| {
                            vec![ErrorForja::nuevo(
                                crate::error::ErrorTipo::ErrorSemantico,
                                0,
                                0,
                                &format!("Error cargando librería externa '{}': {}", ruta, e),
                                "Verificá que la ruta sea correcta y que la librería exista.",
                            )]
                        })?;
                        final_decls.push(decl);
                    } else {
                        final_decls.push(decl);
                    }
                }
                verificar_ambiguedad_modulo(&fuente, &alias_modulos, ruta)?;
                let mapa = forja_hir::imports::MapaModulos {
                    alias: alias_modulos,
                    mangle,
                };
                for decl in &mut final_decls {
                    forja_hir::imports::reescribir_llamadas_de_modulo(decl, &mapa);
                }
                programa.declaraciones = dedup_declaraciones(final_decls);
                self.cache.insert(ruta_key.clone(), programa.clone());
                self.archivos_resueltos
                    .insert(ruta.to_string(), canonical_str.clone());
                self.dependencias_por_archivo
                    .insert(canonical_str.clone(), deps.clone());
                escribir_entrada_modulo(
                    &clave_cache,
                    &EntradaCacheModulo {
                        version: VERSION_CACHE_MODULO,
                        propios,
                        deps,
                        programa: programa.clone(),
                    },
                );

                // Registrar en cache_modulos
                self.cache_modulos.por_ruta.insert(ruta_key, modulo_id);

                return Ok((programa, modulo_id));
            }
            if !es_absoluta {
                return Err(vec![ErrorForja::nuevo(
                    crate::error::ErrorTipo::ErrorSemantico,
                    0,
                    0,
                    "Intento de path traversal detectado",
                    "Los módulos deben estar dentro del directorio del proyecto.",
                )]);
            }
        }

        // Si no se encuentra localmente, preguntar al package_resolver
        if let Some(ref resolver) = self.paquete_resolver {
            if let Some(ruta_resuelta) = resolver.resolver_modulo(ruta) {
                let ruta_str = ruta_resuelta.to_string_lossy().to_string();

                // Detectar módulo embebido (prefijo "embedded://")
                if ruta_str.starts_with("embedded://") {
                    return self.resolver_con_id_embebido(&ruta_str);
                }

                // Verificar límite de tamaño antes de leer
                let meta = std::fs::metadata(&ruta_resuelta).map_err(|e| {
                    vec![ErrorForja::nuevo(
                        crate::error::ErrorTipo::ErrorSemantico,
                        0,
                        0,
                        &format!("No se pudo leer el módulo desde paquete '{}': {}", ruta, e),
                        "Verificá que el paquete esté instalado.",
                    )]
                })?;
                let tamano = meta.len();
                let max_bytes = crate::MAX_ARCHIVO_DEFAULT_MB * 1024 * 1024;
                if tamano > max_bytes {
                    return Err(vec![ErrorForja::nuevo(
                        crate::error::ErrorTipo::LimiteArchivo {
                            ruta: ruta_str.into(),
                            max: crate::MAX_ARCHIVO_DEFAULT_MB,
                            actual: tamano,
                        },
                        0, 0,
                        &format!("El módulo importado '{}' excede el límite de tamaño de {} MB (tamaño actual: {:.2} MB)",
                            ruta, crate::MAX_ARCHIVO_DEFAULT_MB, tamano as f64 / (1024.0 * 1024.0)),
                        "Aumentá `max_archivo_mb` en forja.yaml para subir el límite al compilar el archivo principal.",
                    )]);
                }
                let fuente = std::fs::read_to_string(&ruta_resuelta).map_err(|e| {
                    vec![ErrorForja::nuevo(
                        crate::error::ErrorTipo::ErrorSemantico,
                        0,
                        0,
                        &format!("No se pudo leer el módulo desde paquete '{}': {}", ruta, e),
                        "Verificá que el paquete esté instalado.",
                    )]
                })?;
                let modulo_id = IdSimbolo(
                    ruta_str
                        .bytes()
                        .fold(0u32, |acc, b| acc.wrapping_mul(31).wrapping_add(b as u32)),
                );

                let fuente_hash = hash_texto(&fuente);
                let clave_cache = clave_cache_modulo(&ruta_str, fuente_hash);
                if let Some(entrada) = leer_entrada_modulo(&clave_cache) {
                    if deps_coinciden(&entrada.deps) {
                        self.nombres_propios
                            .insert(ruta.to_string(), entrada.propios.clone());
                        self.nombres_propios
                            .insert(ruta_str.clone(), entrada.propios.clone());
                        self.dependencias_por_archivo
                            .insert(ruta_str.clone(), entrada.deps.clone());
                        self.archivos_resueltos
                            .insert(ruta.to_string(), ruta_str.clone());
                        self.cache
                            .insert(ruta_key.clone(), entrada.programa.clone());
                        self.cache_modulos.por_ruta.insert(ruta_key, modulo_id);
                        return Ok((entrada.programa, modulo_id));
                    }
                }

                let mut lexer = Lexer::nuevo(&fuente);
                let tokens = lexer.tokenize()?;
                let mut parser = Parser::nuevo(tokens);
                let mut programa = parser.parsear()?;

                // Nombres propios (para detectar ambigüedad entre módulos) bajo
                // las dos claves posibles: la ruta pedida y la resuelta.
                let propios = nombres_declarados(&programa);
                self.nombres_propios
                    .insert(ruta.to_string(), propios.clone());
                self.nombres_propios
                    .insert(ruta_str.clone(), propios.clone());
                let mut deps: Vec<(String, u64)> = vec![(ruta_str.clone(), fuente_hash)];

                // Resolver imports anidados
                let mut final_decls = Vec::new();
                let mut alias_modulos: std::collections::HashMap<
                    String,
                    std::collections::HashSet<String>,
                > = std::collections::HashMap::new();
                let mut mangle: std::collections::HashMap<(String, String), String> =
                    std::collections::HashMap::new();
                for decl in programa.declaraciones {
                    if let Declaracion::Importar(ref sub_ruta) = decl {
                        let (mut sub, _) = self.resolver_con_id(sub_ruta)?;
                        if let Some(sub_archivo) = self.archivos_resueltos.get(sub_ruta).cloned() {
                            if let Some(sub_deps) =
                                self.dependencias_por_archivo.get(&sub_archivo).cloned()
                            {
                                juntar_deps(&mut deps, &sub_deps);
                            }
                        }
                        let alias = sub_ruta.rsplit('/').next().unwrap_or(sub_ruta).to_string();
                        renombrar_colisiones_importadas(&alias, &mut sub, &propios, &mut mangle);
                        registrar_alias(&self.nombres_propios, &mut alias_modulos, sub_ruta, &sub);
                        final_decls.extend(sub.declaraciones);
                    } else if let Declaracion::ImportarExterna(ref ruta) = decl {
                        // Cargar la librería externa en el registro FFI
                        let ruta_clone = ruta.clone();
                        crate::ffi::cargar_libreria(&ruta_clone).map_err(|e| {
                            vec![ErrorForja::nuevo(
                                crate::error::ErrorTipo::ErrorSemantico,
                                0,
                                0,
                                &format!("Error cargando librería externa '{}': {}", ruta, e),
                                "Verificá que la ruta sea correcta y que la librería exista.",
                            )]
                        })?;
                        final_decls.push(decl);
                    } else {
                        final_decls.push(decl);
                    }
                }
                verificar_ambiguedad_modulo(&fuente, &alias_modulos, ruta)?;
                let mapa = forja_hir::imports::MapaModulos {
                    alias: alias_modulos,
                    mangle,
                };
                for decl in &mut final_decls {
                    forja_hir::imports::reescribir_llamadas_de_modulo(decl, &mapa);
                }
                programa.declaraciones = dedup_declaraciones(final_decls);
                self.cache.insert(ruta_key.clone(), programa.clone());
                self.archivos_resueltos
                    .insert(ruta.to_string(), ruta_str.clone());
                self.dependencias_por_archivo
                    .insert(ruta_str.clone(), deps.clone());
                escribir_entrada_modulo(
                    &clave_cache,
                    &EntradaCacheModulo {
                        version: VERSION_CACHE_MODULO,
                        propios,
                        deps,
                        programa: programa.clone(),
                    },
                );
                self.cache_modulos.por_ruta.insert(ruta_key, modulo_id);

                return Ok((programa, modulo_id));
            }
        }

        Err(vec![ErrorForja::nuevo(
            crate::error::ErrorTipo::ErrorSemantico,
            0,
            0,
            &format!("No se pudo resolver la ruta del módulo '{}'", ruta),
            "Verificá que el archivo exista o que el paquete esté instalado.",
        )])
    }

    /// Resuelve un módulo (versión legacy, retorna solo Programa)
    pub fn resolver(&mut self, ruta: &str) -> Result<Programa, Vec<ErrorForja>> {
        let (programa, _) = self.resolver_con_id(ruta)?;
        Ok(programa)
    }

    /// Recompila un módulo desde disco y retorna el nuevo Programa
    pub fn recargar(&mut self, modulo_id: IdModulo) -> Result<Programa, Vec<ErrorForja>> {
        // Buscar la ruta del módulo por su IdModulo
        let ruta = self
            .cache_modulos
            .por_id
            .get(&modulo_id)
            .map(|informacion| informacion.ruta_fuente.clone());

        let ruta = match ruta {
            Some(r) => r,
            None => {
                // Buscar inversamente en por_ruta
                let ruta_opt = self
                    .cache_modulos
                    .por_ruta
                    .iter()
                    .find(|(_, &id)| id == modulo_id)
                    .map(|(ruta, _)| ruta.clone());
                match ruta_opt {
                    Some(r) => r,
                    None => {
                        return Err(vec![ErrorForja::nuevo(
                            crate::error::ErrorTipo::ErrorSemantico,
                            0,
                            0,
                            "Módulo no encontrado en cache",
                            "El módulo debe estar registrado antes de recargarse.",
                        )])
                    }
                }
            }
        };

        // Limpiar cache para forzar recompilación
        self.cache.remove(&ruta);

        // Volver a resolver (recompilar)
        let (programa, _nuevo_id) = self.resolver_con_id(&ruta)?;
        Ok(programa)
    }

    /// Verifica si un módulo cambió en disco comparando hashes
    pub fn modulo_cambio(&mut self, ruta: &str) -> bool {
        // Obtener IdModulo
        let modulo_id = match self.cache_modulos.por_ruta.get(ruta) {
            Some(&id) => id,
            None => return false, // No registrado → no hay cambio detectable
        };

        let informacion = match self.cache_modulos.por_id.get(&modulo_id) {
            Some(i) => i,
            None => return false,
        };

        let ruta_fa = self.raiz_directorio.join(format!("{}.fa", ruta));
        let ruta_archivo = ruta_fa.to_str().unwrap_or(ruta);
        let nuevo_hash = Self::hash_fuente(ruta_archivo);
        nuevo_hash != informacion.fuente_hash && nuevo_hash != 0
    }

    /// Lista los módulos cuyo hash cambió en disco
    pub fn modulos_cambiados(&self) -> Vec<(IdModulo, String)> {
        let mut cambiados = Vec::new();
        for (modulo_id, informacion) in &self.cache_modulos.por_id {
            let ruta_archivo = self
                .raiz_directorio
                .join(format!("{}.fa", informacion.ruta_fuente));
            let ruta_str = ruta_archivo.to_str().unwrap_or(&informacion.ruta_fuente);
            let nuevo_hash = Self::hash_fuente(ruta_str);
            if nuevo_hash != informacion.fuente_hash && nuevo_hash != 0 {
                cambiados.push((*modulo_id, informacion.ruta_fuente.clone()));
            }
        }
        cambiados
    }

    /// Agrega un módulo al cache con su información completa
    pub fn registrar_modulo(&mut self, modulo_id: IdModulo, informacion: ModuloInformacion) {
        self.cache_modulos
            .por_ruta
            .insert(informacion.ruta_fuente.clone(), modulo_id);
        self.cache_modulos
            .por_id
            .insert(modulo_id, informacion.clone());
        for import in &informacion.imports {
            self.cache_modulos
                .grafo_importaciones
                .entry(modulo_id)
                .or_default()
                .push(*import);
            self.cache_modulos
                .grafo_dependientes
                .entry(*import)
                .or_default()
                .push(modulo_id);
        }
    }

    /// Retorna los dependientes directos de un módulo
    pub fn dependientes_de(&self, modulo_id: IdModulo) -> Option<&[IdModulo]> {
        self.cache_modulos
            .grafo_dependientes
            .get(&modulo_id)
            .map(|v| v.as_slice())
    }

    /// Retorna las importaciones directas de un módulo
    pub fn importaciones_de(&self, modulo_id: IdModulo) -> Option<&[IdModulo]> {
        self.cache_modulos
            .grafo_importaciones
            .get(&modulo_id)
            .map(|v| v.as_slice())
    }

    /// Resuelve un módulo desde la stdlib embebida (prefijo "embedded://").
    fn resolver_con_id_embebido(
        &mut self,
        ruta_embedded: &str,
    ) -> Result<(Programa, IdModulo), Vec<ErrorForja>> {
        // Extraer el nombre real del módulo: "embedded://std/io" → "std/io"
        let nombre_modulo = ruta_embedded
            .strip_prefix("embedded://")
            .unwrap_or(ruta_embedded);

        // Intentar obtener del cache primero
        if let Some(prog) = self.cache.get(nombre_modulo) {
            let modulo_id = self
                .cache_modulos
                .por_ruta
                .get(nombre_modulo)
                .copied()
                .unwrap_or(IdSimbolo(0));
            return Ok((prog.clone(), modulo_id));
        }

        // Obtener fuente desde stdlib embebida
        let fuente = crate::stdlib_embedded::obtener(nombre_modulo)
            .ok_or_else(|| vec![ErrorForja::nuevo(
                crate::error::ErrorTipo::ErrorSemantico,
                0, 0,
                &format!("Módulo embebido no encontrado: '{}'", nombre_modulo),
                "Esto es un error interno del compilador. Reportalo en https://github.com/forja-lang/forja",
            )])?;

        // Generar IdModulo a partir del nombre
        let modulo_id = IdSimbolo(
            nombre_modulo
                .bytes()
                .fold(0u32, |acc, b| acc.wrapping_mul(31).wrapping_add(b as u32)),
        );

        // Parsear el código fuente
        let mut lexer = crate::lexer::Lexer::nuevo(fuente);
        let tokens = lexer.tokenize()?;
        let mut parser = crate::parser::Parser::nuevo(tokens);
        let mut programa = parser.parsear()?;

        let propios = nombres_declarados(&programa);
        self.nombres_propios
            .insert(nombre_modulo.to_string(), propios.clone());
        // Resolver imports anidados (una stdlib puede importar otra)
        let mut final_decls = Vec::new();
        let mut alias_modulos: std::collections::HashMap<
            String,
            std::collections::HashSet<String>,
        > = std::collections::HashMap::new();
        let mut mangle: std::collections::HashMap<(String, String), String> =
            std::collections::HashMap::new();
        for decl in programa.declaraciones {
            if let crate::ast::Declaracion::Importar(ref sub_ruta) = decl {
                // Los módulos embebidos se resuelven recursivamente
                let (mut sub, _sub_id) = self.resolver_con_id(sub_ruta)?;
                let alias = sub_ruta.rsplit('/').next().unwrap_or(sub_ruta).to_string();
                renombrar_colisiones_importadas(&alias, &mut sub, &propios, &mut mangle);
                registrar_alias(&self.nombres_propios, &mut alias_modulos, sub_ruta, &sub);
                final_decls.extend(sub.declaraciones);
            } else if let crate::ast::Declaracion::ImportarExterna(ref ruta) = decl {
                // Cargar la librería externa en el registro FFI (módulos embebidos)
                let _ = crate::ffi::cargar_libreria(ruta);
                final_decls.push(decl);
            } else {
                final_decls.push(decl);
            }
        }
        verificar_ambiguedad_modulo(fuente, &alias_modulos, nombre_modulo)?;
        let mapa = forja_hir::imports::MapaModulos {
            alias: alias_modulos,
            mangle,
        };
        for decl in &mut final_decls {
            forja_hir::imports::reescribir_llamadas_de_modulo(decl, &mapa);
        }
        programa.declaraciones = dedup_declaraciones(final_decls);

        // Cachear
        self.cache
            .insert(nombre_modulo.to_string(), programa.clone());
        self.cache_modulos
            .por_ruta
            .insert(nombre_modulo.to_string(), modulo_id);

        Ok((programa, modulo_id))
    }
}

pub use crate::dedup::dedup_declaraciones;

/// Nombres de nivel superior declarados en el programa (sin contar imports).
/// Rechaza las llamadas **sin calificar** a nombres que exportan dos de los
/// imports de un módulo.
///
/// Al inlinear los imports todo comparte un espacio de nombres y gana la
/// primera definición, así que `tres` (que importa `uno` y `dos`, los dos con
/// `comun`) llamaría a `uno.comun` sin avisar. Se detecta con el mismo criterio
/// que en el programa principal (`llamadas_ambiguas`, que ignora textos y
/// comentarios).
fn verificar_ambiguedad_modulo(
    fuente: &str,
    alias_modulos: &std::collections::HashMap<String, std::collections::HashSet<String>>,
    ruta: &str,
) -> Result<(), Vec<ErrorForja>> {
    let ambiguos = forja_hir::imports::nombres_ambiguos(alias_modulos);
    if ambiguos.is_empty() {
        return Ok(());
    }
    let Some((nombre, duenos)) = forja_hir::imports::llamadas_ambiguas(fuente, &ambiguos)
        .first()
        .cloned()
    else {
        return Ok(());
    };
    Err(vec![ErrorForja::nuevo(
        crate::error::ErrorTipo::ErrorSemantico,
        0,
        0,
        &format!(
            "el módulo '{}' llama '{}' sin calificar y lo exportan {}: usá el módulo adelante (ej: '{}.{}')",
            ruta,
            nombre,
            duenos.join(", "),
            duenos[0],
            nombre
        ),
        "Cada módulo importado conserva su propio nombre: calificá la llamada.",
    )])
}

fn nombres_declarados(programa: &Programa) -> Vec<String> {
    let mut nombres = Vec::new();
    for decl in &programa.declaraciones {
        match decl {
            Declaracion::Funcion { nombre, .. }
            | Declaracion::Clase { nombre, .. }
            | Declaracion::Enum { nombre, .. }
            | Declaracion::Rasgo { nombre, .. } => nombres.push(nombre.clone()),
            _ => {}
        }
    }
    nombres
}

/// Registra qué nombres exporta un módulo importado, para poder reescribir
/// `modulo.funcion(...)` dentro del propio módulo (no sólo en el archivo
/// principal). Ver N14 en plans/PLAN_WEB_Y_GUI.md.
/// Registra qué nombres exporta `ruta` para el alias del módulo.
///
/// Usa los nombres **propios** del módulo (los que declara), no los que trajo
/// de sus propios imports: si no, `log` "exportaría" `claves` (de
/// `colecciones`) y cualquier programa que importe los dos vería una ambigüedad
/// falsa.
fn registrar_alias(
    nombres_propios: &std::collections::HashMap<String, Vec<String>>,
    alias_modulos: &mut std::collections::HashMap<String, std::collections::HashSet<String>>,
    ruta: &str,
    sub: &Programa,
) {
    let alias = ruta.rsplit('/').next().unwrap_or(ruta).to_string();
    let destino = alias_modulos.entry(alias).or_default();
    if let Some(propios) = nombres_propios.get(ruta) {
        for nombre in propios {
            destino.insert(nombre.clone());
        }
        return;
    }
    let mut hir = forja_hir::Hir::nuevo();
    let id = hir.agregar_modulo(ruta, sub);
    for nombre in hir.nombres(id) {
        destino.insert(nombre.to_string());
    }
}
