//! El sandbox tiene que aplicarse de verdad, no solo existir como struct.
//!
//! Regresiones cubiertas (las tres se podían explotar antes de estos tests):
//!   - borrar/copiar/mover ignoraban el sandbox de filesystem,
//!   - `_ejecutar` ignoraba el sandbox de procesos,
//!   - `_net_dns_resolver` ignoraba el sandbox de red,
//!   - el sandbox comparaba rutas por prefijo de texto (`/tmp` admitía `/tmp-x`).
//!
//! Se llaman los nativos directo (`_sandbox_*`, `_archivo_*`) y no el módulo
//! `std/sandbox`: así el test mide el sandbox del host, no la resolución de
//! imports.

use forja_test_support::ejecutar;
use std::path::{Path, PathBuf};

fn ruta(p: &Path) -> String {
    // Forja acepta `/` en Windows y así el fuente no necesita escapar `\`.
    p.to_string_lossy().replace('\\', "/")
}

fn directorio_prueba(nombre: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("forja_sandbox_{}_{}", nombre, std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn ejecutar_error(fuente: &str) -> String {
    match ejecutar(fuente) {
        Ok(salida) => panic!("debía fallar y devolvió: {salida:?}\n{fuente}"),
        Err(e) => e,
    }
}

#[test]
fn borrar_fuera_del_directorio_permitido_falla() {
    let permitido = directorio_prueba("permitido");
    let victima =
        std::env::temp_dir().join(format!("forja_sandbox_victima_{}.txt", std::process::id()));
    std::fs::write(&victima, "no me borres").unwrap();

    let fuente = format!(
        "_sandbox_restringir_directorio(\"{}\")\nvariable r = _archivo_eliminar(\"{}\")\nescribir(r)\n",
        ruta(&permitido),
        ruta(&victima)
    );
    let e = ejecutar_error(&fuente);
    assert!(e.contains("Sandbox"), "mensaje: {e}");
    assert!(victima.exists(), "el archivo de afuera se borró igual");

    let _ = std::fs::remove_file(&victima);
    let _ = std::fs::remove_dir_all(&permitido);
}

#[test]
fn directorio_vecino_con_prefijo_comun_falla() {
    // `<base>/permitido-x` no está dentro de `<base>/permitido`.
    let base = directorio_prueba("prefijo");
    let permitido = base.join("permitido");
    let vecino = base.join("permitido-x");
    std::fs::create_dir_all(&permitido).unwrap();
    std::fs::create_dir_all(&vecino).unwrap();
    let victima = vecino.join("victima.txt");
    std::fs::write(&victima, "no me borres").unwrap();

    let fuente = format!(
        "_sandbox_restringir_directorio(\"{}\")\nvariable r = _archivo_eliminar(\"{}\")\nescribir(r)\n",
        ruta(&permitido),
        ruta(&victima)
    );
    let e = ejecutar_error(&fuente);
    assert!(e.contains("Sandbox"), "mensaje: {e}");
    assert!(
        victima.exists(),
        "se borró un archivo de una carpeta vecina"
    );

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn dentro_del_directorio_permitido_si_funciona() {
    // Contraparte: el guard no puede romper el caso legítimo.
    let permitido = directorio_prueba("legitimo");
    let archivo = permitido.join("ok.txt");
    std::fs::write(&archivo, "borrame").unwrap();

    let fuente = format!(
        "_sandbox_restringir_directorio(\"{}\")\nvariable r = _archivo_eliminar(\"{}\")\nescribir(r)\n",
        ruta(&permitido),
        ruta(&archivo)
    );
    let salida = ejecutar(&fuente).expect("debía poder borrar adentro");
    assert_eq!(salida, vec!["0"], "salida: {salida:?}");
    assert!(!archivo.exists());

    let _ = std::fs::remove_dir_all(&permitido);
}

#[test]
fn ejecutar_shell_fuera_del_sandbox_de_procesos_falla() {
    let fuente = "_sandbox_restringir_comando(\"ls\")\nvariable r = _ejecutar(\"echo hola-desde-shell\")\nescribir(r)\n";
    let e = ejecutar_error(fuente);
    assert!(e.contains("Sandbox"), "mensaje: {e}");
}

#[test]
fn resolver_un_anfitrion_no_permitido_falla() {
    let fuente =
        "_sandbox_restringir_host(\"example.com\")\nvariable r = _net_dns_resolver(\"otro.invalid\", \"A\")\nescribir(r)\n";
    let e = ejecutar_error(fuente);
    assert!(e.contains("sandbox_red"), "mensaje: {e}");
}

#[test]
fn resolver_un_anfitrion_permitido_ignora_los_puertos_restringidos() {
    // Regresión: `_net_dns_resolver` chequeaba el sandbox con el puerto 53, así
    // que con `permitir_puertos=[80,443]` un host permitido quedaba bloqueado.
    let fuente = "_sandbox_restringir_host(\"localhost\")\n_sandbox_restringir_puerto(80)\n_sandbox_restringir_puerto(443)\nvariable ips = _net_dns_resolver(\"localhost\", \"A\")\nescribir(longitud(ips))\n";
    let salida = ejecutar(fuente)
        .expect("un host permitido debía resolver aunque los puertos estén restringidos");
    assert_ne!(salida, vec!["0"], "no resolvió localhost: {salida:?}");
}

#[test]
fn resolver_otro_anfitrion_con_puertos_restringidos_falla() {
    let fuente = "_sandbox_restringir_host(\"localhost\")\n_sandbox_restringir_puerto(80)\n_sandbox_restringir_puerto(443)\nvariable r = _net_dns_resolver(\"otro.invalid\", \"A\")\nescribir(r)\n";
    let e = ejecutar_error(fuente);
    assert!(e.contains("sandbox_red"), "mensaje: {e}");
}

#[test]
fn hex_invalido_da_error_y_no_paniquea() {
    // `"aá"` cortaba un string UTF-8 por índice de byte y paniqueaba.
    let base = directorio_prueba("hex");
    let destino = base.join("x.bin");
    let fuente = format!(
        "variable r = _archivo_escribir_binario(\"{}\", \"aá\")\nescribir(r)\n",
        ruta(&destino)
    );
    let e = ejecutar_error(&fuente);
    assert!(e.contains("hex"), "mensaje: {e}");
    assert!(!destino.exists(), "no debía escribir nada");

    let _ = std::fs::remove_dir_all(&base);
}
