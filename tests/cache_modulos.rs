//! Caché persistente de módulos AST (`ModuloResolver`).
//!
//! Verifica tres cosas: que el segundo run reutiliza la caché sin reescribirla,
//! que editar un módulo importado invalida su entrada, y que editar un módulo
//! transitivamente importado invalida a sus dependientes.

use std::path::{Path, PathBuf};

fn directorio_temporal(nombre: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("forja_cache_mod_{nombre}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn archivos_json(directorio: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(directorio)
        .map(|it| {
            it.filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.extension().map(|x| x == "json").unwrap_or(false))
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

#[test]
fn cache_de_modulos_reutiliza_e_invalida_transitivamente() {
    let proyecto = directorio_temporal("proy");
    let cache = directorio_temporal("cache");
    std::env::set_var("FORJA_MODULO_CACHE", &cache);
    std::env::remove_var("FORJA_SIN_CACHE_MODULOS");

    std::fs::write(
        proyecto.join("base.fa"),
        "funcion factor() -> Entero { retornar 2 }\n",
    )
    .unwrap();
    std::fs::write(
        proyecto.join("util.fa"),
        "importar \"base\"\nfuncion doble(x: Entero) -> Entero { retornar x * base.factor() }\n",
    )
    .unwrap();
    let main = "importar \"util\"\nescribir(util.doble(21))\n";

    let primera = forja::ejecutar_desde(main, &proyecto).unwrap();
    assert_eq!(primera, vec!["42"]);
    let antes = archivos_json(&cache);
    assert_eq!(antes.len(), 2, "deben cachearse base y util: {antes:?}");
    let mtime_antes: Vec<_> = antes
        .iter()
        .map(|p| std::fs::metadata(p).unwrap().modified().unwrap())
        .collect();

    // Mismo fuente: no debe reescribir la caché (hit).
    std::thread::sleep(std::time::Duration::from_millis(30));
    let segunda = forja::ejecutar_desde(main, &proyecto).unwrap();
    assert_eq!(segunda, vec!["42"]);
    let despues = archivos_json(&cache);
    let mtime_despues: Vec<_> = despues
        .iter()
        .map(|p| std::fs::metadata(p).unwrap().modified().unwrap())
        .collect();
    assert_eq!(
        mtime_antes, mtime_despues,
        "un cache hit no debe reescribir archivos"
    );

    // Cambiar el módulo transitivamente importado: `util` debe invalidarse.
    std::thread::sleep(std::time::Duration::from_millis(30));
    std::fs::write(
        proyecto.join("base.fa"),
        "funcion factor() -> Entero { retornar 3 }\n",
    )
    .unwrap();
    let tercera = forja::ejecutar_desde(main, &proyecto).unwrap();
    assert_eq!(tercera, vec!["63"], "base cambió y util debe recalcularse");
    let finales = archivos_json(&cache);
    assert!(
        finales.len() >= 3,
        "la entrada vieja de base/util quedó obsoleta y se agregó una nueva: {finales:?}"
    );

    std::env::remove_var("FORJA_MODULO_CACHE");
    let _ = std::fs::remove_dir_all(&proyecto);
    let _ = std::fs::remove_dir_all(&cache);
}
