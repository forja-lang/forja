//! Comandos de paquetes.

use super::*;

/// Plantilla web: app SSR mínima con `servidor_web` + `plantillas`.
///
/// Se elige por entorno (`FORJA_PLANTILLA=web`) porque la CLI no usa flags.
/// La app completa (SQLite + sesión + CSRF + login) está en `demos/tareas-web`.
fn escribir_plantilla_web(directorio: &std::path::Path, nombre: &str) {
    let principal = r#"// main.fa — app web SSR mínima
// Creado con 'forja new' — Forja vVERSION_DE_FORJA
//
//   forja run main.fa        (FORJA_WEB_PUERTO=8080 por defecto)
//
// Página real, sin JavaScript: el HTML se arma en el servidor con
// `std/plantillas` (escape automático incluido). Para login, sesiones, CSRF y
// base de datos, mirá `demos/tareas-web` del repo de Forja.

importar "std/servidor_web"
importar "std/plantillas"
importar "std/env"

variable puerto = env.obtener_entero("FORJA_WEB_PUERTO", 8080)

variable LAYOUT = "<!doctype html><html lang=\"es\"><head><meta charset=\"utf-8\">" +
    "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">" +
    "<title>{{titulo}}</title>" +
    "<link rel=\"stylesheet\" href=\"/publico/estilo.css\"></head><body>" +
    "{{{contenido}}}</body></html>"

variable PAGINA = "<h1>Hola desde {{nombre}}!</h1>" +
    "<p>Esta página la generó Forja en el servidor.</p>" +
    "<ul>{% para tarea en tareas %}<li>{{tarea}}</li>{% fin %}</ul>"

funcion inicio(peticion, respuesta) {
    variable contenido = plantillas.interpolar(PAGINA, {
        "nombre": "NOMBRE_APP",
        "tareas": ["editar main.fa", "agregar una ruta", "deployar"]
    })
    variable html_pagina = plantillas.interpolar(LAYOUT, {
        "titulo": "NOMBRE_APP",
        "contenido": contenido
    })
    retornar servidor_web.html(respuesta, html_pagina)
}

variable servidor = nuevo ServidorWeb(puerto)
servidor_web.servir_estaticos(servidor, "/publico", "publico")
servidor_web.habilitar_seguridad(servidor, falso)
servidor_web.habilitar_salud(servidor)
servidor_web.registrar_obtener(servidor, "/", inicio)
servidor_web.iniciar(servidor)
"#
    .replace("NOMBRE_APP", nombre)
    .replace("VERSION_DE_FORJA", env!("CARGO_PKG_VERSION"));

    let css = r#":root { --tinta: #1c1c1e; --papel: #fbfbf8; }
* { box-sizing: border-box; }
body {
  margin: 0 auto;
  max-width: 42rem;
  padding: 2rem 1.25rem;
  background: var(--papel);
  color: var(--tinta);
  font: 16px/1.55 system-ui, -apple-system, "Segoe UI", sans-serif;
}
h1 { font-size: 1.5rem; }
ul { padding-left: 1.1rem; }
li { margin: .2rem 0; }
"#;

    let readme = r#"# NOMBRE_APP

App web con [Forja](https://github.com/forja-lang/forja): HTML generado en el
servidor (SSR) con `std/plantillas`, sin JavaScript.

```bash
forja run main.fa
# http://127.0.0.1:8080/
```

## Configuración por entorno

| Variable | Por defecto | Qué hace |
|---|---|---|
| `FORJA_WEB_PUERTO` | `8080` | puerto |

## Qué trae

- `GET /` — página SSR con escape de HTML automático
- `GET /salud` y `GET /metricas` — healthcheck y contadores por código
- `/publico/*` — estáticos con `ETag` y `304`
- cabeceras de seguridad (`nosniff`, `X-Frame-Options`, CSP)

## Siguiente paso

- Formularios y sesiones: `importar "std/sesion"` (cookie firmada + CSRF) y
  `importar "std/auth"` (registro/login con rate limit).
- Base de datos: `importar "std/datos"` y `datos.migrar(bd, "migraciones")`.
- App completa de referencia: `demos/tareas-web` en el repo de Forja.
"#
    .replace("NOMBRE_APP", nombre);

    std::fs::create_dir_all(directorio.join("publico")).unwrap_or_else(|e| {
        eprintln!("Error creando publico/: {}", e);
        process::exit(1);
    });
    std::fs::create_dir_all(directorio.join("migraciones")).unwrap_or_else(|e| {
        eprintln!("Error creando migraciones/: {}", e);
        process::exit(1);
    });
    for (ruta, contenido) in [
        ("main.fa", principal),
        ("publico/estilo.css", css.to_string()),
        ("README.md", readme),
    ] {
        std::fs::write(directorio.join(ruta), contenido).unwrap_or_else(|e| {
            eprintln!("Error escribiendo {}: {}", ruta, e);
            process::exit(1);
        });
    }
    println!("   plantilla web: main.fa + publico/estilo.css + README.md");
    println!("   forja run main.fa  →  http://127.0.0.1:8080/");
}

/// forja new <nombre>
pub(crate) fn cmd_nuevo(args: &[String]) {
    if args.is_empty() {
        eprintln!("Uso: forja new|nuevo|crear <nombre>");
        process::exit(1);
    }
    let nombre = &args[0];
    let directorio = std::path::Path::new(nombre);
    // El paquete se llama como el último tramo de la ruta: `forja new /tmp/x`
    // no tiene que generar `nombre: "/tmp/x"`. `forja iniciar` ("") usa el
    // nombre del directorio actual.
    let nombre_app = directorio
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty() && *n != "." && *n != "..")
        .map(str::to_string)
        .or_else(|| {
            std::env::current_dir()
                .ok()
                .and_then(|d| d.file_name().map(|n| n.to_string_lossy().to_string()))
        })
        .unwrap_or_else(|| "app".to_string());
    let nombre_app = nombre_app.as_str();
    // `forja iniciar` usa ".": el directorio actual ya existe y debe poder
    // inicializarse (antes fallaba siempre con "El directorio '.' ya existe").
    if directorio.exists() && nombre != "." {
        eprintln!("El directorio '{}' ya existe", nombre);
        process::exit(1);
    }
    std::fs::create_dir_all(directorio.join("modulos")).unwrap_or_else(|e| {
        eprintln!("Error creando directorio: {}", e);
        process::exit(1);
    });
    // La CLI no usa flags: la plantilla se elige por entorno.
    let plantilla_web = std::env::var("FORJA_PLANTILLA")
        .map(|valor| valor.eq_ignore_ascii_case("web"))
        .unwrap_or(false);
    if plantilla_web {
        escribir_plantilla_web(directorio, nombre_app);
    } else {
        let principal_fa = format!(
            "// {} — Programa en Forja (fa)
// Creado con 'forja new' — Forja v{}

escribir(\"Hola desde {}!\")
",
            nombre_app,
            env!("CARGO_PKG_VERSION"),
            nombre_app
        );
        std::fs::write(directorio.join("main.fa"), &principal_fa).unwrap_or_else(|e| {
            eprintln!("Error escribiendo main.fa: {}", e);
            process::exit(1);
        });
    }
    // `forja.yaml` es la configuración real de la CLI (la del directorio actual
    // se crea sola en cada arranque); se escribe acá para que el proyecto
    // arranque con sus valores a la vista.
    if let Err(e) = forja::config::escribir(
        &directorio.join(forja::config::NOMBRE_ARCHIVO),
        &forja::config::Config::default(),
    ) {
        eprintln!("Error escribiendo {}: {}", forja::config::NOMBRE_ARCHIVO, e);
        process::exit(1);
    }
    // `forja.json` es el manifiesto del paquete (nombre, versión, módulos,
    // dependencias): lo leen `forja add|remove|install|publish`.
    let config = ForjaConfig::nuevo(nombre_app, "0.1.0");
    if let Err(e) = config.guardar(&directorio.join("forja.json")) {
        eprintln!("Error escribiendo forja.json: {}", e);
        process::exit(1);
    }
    println!("✅ Proyecto '{}' creado", nombre_app);
    println!(
        "   {} + forja.json + modulos/",
        forja::config::NOMBRE_ARCHIVO
    );
    println!("   cd {} && forja run main.fa", nombre);
}

/// forja add|agregar|añadir <paquete> [version]
pub(crate) fn cmd_add() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("Uso: forja add|agregar|añadir <paquete> [version]");
        return;
    }
    let nombre = &args[2];
    let version = args.get(3).map(|s| s.as_str()).unwrap_or("latest");

    let ruta_config = Path::new("forja.json");
    let mut config = if ruta_config.exists() {
        ForjaConfig::cargar(ruta_config).unwrap_or_else(|_| ForjaConfig::nuevo("app", "0.1.0"))
    } else {
        ForjaConfig::nuevo("app", "0.1.0")
    };

    config
        .dependencias
        .insert(nombre.to_string(), version.to_string());
    if let Err(e) = config.guardar(ruta_config) {
        eprintln!("Error guardando forja.json: {}", e);
        return;
    }
    println!("✅ Dependencia '{}@{}' añadida", nombre, version);
}

/// forja remove|remover|eliminar <paquete>
pub(crate) fn cmd_quitar() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("Uso: forja remove|remover|eliminar <paquete>");
        return;
    }
    let nombre = &args[2];

    let ruta_config = Path::new("forja.json");
    if !ruta_config.exists() {
        eprintln!("No se encontró forja.json en el directorio actual");
        return;
    }

    let mut config = match ForjaConfig::cargar(ruta_config) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{}", e);
            return;
        }
    };

    if config.dependencias.remove(nombre).is_none()
        && config.dev_dependencias.remove(nombre).is_none()
    {
        eprintln!("⚠️ La dependencia '{}' no está en forja.json", nombre);
        return;
    }

    if let Err(e) = config.guardar(ruta_config) {
        eprintln!("Error guardando forja.json: {}", e);
        return;
    }
    println!("✅ Dependencia '{}' eliminada", nombre);
}

/// Carga `forja.lock` (JSON `{version:1, paquetes:{nombre:{version,sha256}}}`).
fn cargar_bloqueo() -> std::collections::BTreeMap<String, (String, String)> {
    let mut res = std::collections::BTreeMap::new();
    let Ok(txt) = std::fs::read_to_string("forja.lock") else {
        return res;
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt) else {
        return res;
    };
    if let Some(pkgs) = v.get("paquetes").and_then(|p| p.as_object()) {
        for (n, d) in pkgs {
            let ver = d
                .get("version")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let sha = d
                .get("sha256")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            if !ver.is_empty() {
                res.insert(n.clone(), (ver, sha));
            }
        }
    }
    res
}

fn guardar_bloqueo(
    entradas: &std::collections::BTreeMap<String, (String, String)>,
) -> Result<(), String> {
    let mut out = String::from("{\n  \"version\": 1,\n  \"paquetes\": {");
    let mut primero = true;
    for (nombre, (ver, sha)) in entradas {
        if !primero {
            out.push(',');
        }
        primero = false;
        let n = serde_json::to_string(nombre).map_err(|e| e.to_string())?;
        let v = serde_json::to_string(ver).map_err(|e| e.to_string())?;
        let s = serde_json::to_string(sha).map_err(|e| e.to_string())?;
        out.push_str(&format!(
            "\n    {n}: {{ \"version\": {v}, \"sha256\": {s} }}"
        ));
    }
    if !entradas.is_empty() {
        out.push_str("\n  ");
    }
    out.push_str("}\n}\n");
    std::fs::write("forja.lock", out).map_err(|e| format!("Error escribiendo forja.lock: {e}"))
}

fn peticion_acepta_bloqueo(req: &str, locked: &str) -> bool {
    req.is_empty() || req == "latest" || req == "*" || req == locked
}

/// forja install|instalar
pub(crate) fn cmd_install() {
    let ruta_config = Path::new("forja.json");
    if !ruta_config.exists() {
        eprintln!("No se encontró forja.json en el directorio actual");
        eprintln!("Usá 'forja new <nombre>' o 'forja init' para crear un proyecto");
        return;
    }

    let config = match ForjaConfig::cargar(ruta_config) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{}", e);
            return;
        }
    };

    if config.dependencias.is_empty() && config.dev_dependencias.is_empty() {
        println!("📦 No hay dependencias que instalar");
        return;
    }

    let bloqueado = matches!(
        std::env::var("FORJA_LOCKED").as_deref(),
        Ok("1") | Ok("true") | Ok("si") | Ok("sí")
    );
    let actualizar = matches!(
        std::env::var("FORJA_ACTUALIZAR").as_deref(),
        Ok("1") | Ok("true") | Ok("si") | Ok("sí")
    );
    let anteriores = cargar_bloqueo();
    let mut nuevas: std::collections::BTreeMap<String, (String, String)> =
        std::collections::BTreeMap::new();

    let directorio_proyecto =
        std::env::current_dir().unwrap_or_else(|_| Path::new(".").to_path_buf());
    let mut resolver = PaqueteResolver::nuevo(&directorio_proyecto);
    let mut fallo = false;

    println!("📦 Instalando dependencias...");
    let mut todas: Vec<(String, String)> = Vec::new();
    todas.extend(
        config
            .dependencias
            .iter()
            .map(|(n, v)| (n.clone(), v.clone())),
    );
    todas.extend(
        config
            .dev_dependencias
            .iter()
            .map(|(n, v)| (n.clone(), v.clone())),
    );

    for (nombre, req) in &todas {
        let mut objetivo = req.clone();
        let previo = anteriores.get(nombre).cloned();
        if let Some((lv, _)) = &previo {
            if peticion_acepta_bloqueo(req, lv) && !actualizar {
                objetivo = lv.clone();
            } else if bloqueado {
                eprintln!(
                    "❌ forja.lock fija '{}@{}' y forja.json pide '{}' (FORJA_LOCKED)",
                    nombre, lv, req
                );
                fallo = true;
                continue;
            }
        } else if bloqueado {
            eprintln!("❌ '{}' no está en forja.lock (FORJA_LOCKED)", nombre);
            fallo = true;
            continue;
        }
        print!("   {}@{} ... ", nombre, objetivo);
        match resolver.instalar_dependencia(nombre, &objetivo) {
            Ok((ver, sha)) => {
                let sha_final = if sha.is_empty() {
                    previo
                        .as_ref()
                        .filter(|(pv, _)| *pv == ver)
                        .map(|(_, ps)| ps.clone())
                        .unwrap_or_default()
                } else {
                    sha
                };
                nuevas.insert(nombre.clone(), (ver.clone(), sha_final));
                println!("✅ {}", ver);
            }
            Err(e) => {
                println!("❌ {}", e);
                fallo = true;
            }
        }
    }

    if fallo {
        eprintln!("❌ Instalación incompleta; no se actualizó forja.lock");
        process::exit(1);
    }
    if let Err(e) = guardar_bloqueo(&nuevas) {
        eprintln!("❌ {}", e);
        process::exit(1);
    }
    println!("🔒 forja.lock actualizado ({} paquetes)", nuevas.len());
    println!("✅ Instalación completada");
}

/// forja publish|publicar [--dir <ruta>]
///
/// Empaqueta el proyecto actual (o el indicado con --dir) en un tarball
/// `.fapkg`, lo firma y lo publica en el registro local (~/.forja/registro).
/// Lee nombre/version/autor/descripcion de `forja.json`.
pub(crate) fn cmd_publish(args: &[String]) {
    rechazar_flags(args);
    let directorio = match args.first() {
        Some(ruta) => Path::new(ruta).to_path_buf(),
        None => std::env::current_dir().unwrap_or_else(|_| Path::new(".").to_path_buf()),
    };

    let ruta_config = directorio.join("forja.json");
    if !ruta_config.exists() {
        eprintln!(
            "No se encontró forja.json en {}. Usá 'forja new <nombre>' o 'forja init'.",
            directorio.display()
        );
        process::exit(1);
    }
    let config = match ForjaConfig::cargar(&ruta_config) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{}", e);
            process::exit(1);
        }
    };

    if !forja::registro::Semver::es_valida(&config.version) {
        eprintln!(
            "❌ La versión '{}' de forja.json no es semver válido (usa mayor.menor.parche)",
            config.version
        );
        process::exit(1);
    }

    println!(
        "📦 Publicando {}@{} en el registry local...",
        config.nombre, config.version
    );
    match forja::registro::publicar(
        &directorio,
        &config.nombre,
        &config.version,
        &config.autor,
        &config.descripcion,
    ) {
        Ok(hash) => {
            println!("✅ Publicado {}@{}", config.nombre, config.version);
            println!("   sha256: {}", hash);
            println!("   index:  {}", forja::registro::ruta_index().display());
            println!(
                "   tarball: {}",
                forja::registro::ruta_tarball(&config.nombre, &config.version).display()
            );
            match forja::registry_remote::publicar_si_configurado(
                &config.nombre,
                &config.version,
                &config.autor,
                &config.descripcion,
            ) {
                Ok(Some(())) => println!(
                    "   remoto: publicada en {}",
                    forja::registry_remote::url_base().unwrap_or_default()
                ),
                Ok(None) => {}
                Err(e) => eprintln!(
                    "⚠️  publicada localmente, pero falló el registry remoto: {}",
                    e
                ),
            }
        }
        Err(e) => {
            eprintln!("❌ {}", e);
            process::exit(1);
        }
    }
}

/// forja registro-serve [--dir <ruta>] [--port <puerto>] [--token <token>]
///
/// Servidor HTTP mínimo del registro remoto. Pensado para desarrollo y
/// pruebas; en producción va detrás de un proxy TLS.
pub(crate) fn cmd_registro_serve(args: &[String]) {
    rechazar_flags(args);
    let directorio = args
        .first()
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| forja::registro::directorio_registro().join("server"));
    let puerto: u16 = args
        .get(1)
        .and_then(|p| p.parse().ok())
        .unwrap_or_else(|| forja::config::actual().puerto_registry);
    // El token es un secreto: no vive en el YAML, se pasa por entorno.
    let token = std::env::var("FORJA_REGISTRY_TOKEN").ok();
    let addr = format!("127.0.0.1:{}", puerto);
    let tiene_token = token.is_some();
    match forja::registry_server::iniciar(&directorio, &addr, token) {
        Ok(servidor) => {
            println!("📦 Registry remoto escuchando en http://{}", servidor.addr);
            println!("   dir:   {}", directorio.display());
            println!(
                "   token: {}",
                if tiene_token {
                    "configurado"
                } else {
                    "sin auth (solo desarrollo)"
                }
            );
            println!("   Ctrl+C para detener.");
            loop {
                std::thread::park();
            }
        }
        Err(e) => {
            eprintln!("❌ {}", e);
            process::exit(1);
        }
    }
}

/// forja yank|retirar <paquete> <version>
///
/// Marca una versión como retirada en el index del registro local. No borra
/// el tarball; simplemente deja de resolverse con `latest` ni por versión.
pub(crate) fn cmd_yank(args: &[String]) {
    if args.len() < 2 {
        eprintln!("Uso: forja yank|retirar <paquete> <version>");
        process::exit(1);
    }
    let nombre = &args[0];
    let version = &args[1];
    match forja::registro::yank(nombre, version) {
        Ok(_) => {
            println!("✅ Versión '{}' de '{}' retirada (yanked)", version, nombre);
            if forja::registry_remote::configurado() {
                match forja::registry_remote::yank_remoto(nombre, version) {
                    Ok(_) => println!("   remoto: retirada en el registry remoto"),
                    Err(e) => eprintln!("⚠️  yank local OK, remoto falló: {}", e),
                }
            }
        }
        Err(e) => {
            eprintln!("❌ {}", e);
            process::exit(1);
        }
    }
}

/// forja init
pub(crate) fn cmd_inicializar() {
    cmd_nuevo(&[".".to_string()]);
}
