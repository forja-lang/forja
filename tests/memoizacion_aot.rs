//! Memoización AOT: correcta (compara argumentos, no un hash) y guiada por
//! perfil para funciones puras calientes no recursivas (`perfil: usar`).

use std::path::PathBuf;

fn directorio_temporal(nombre: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("forja_memo_{nombre}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn memoizacion_exacta_y_guiada_por_perfil() {
    let directorio = directorio_temporal("todo");
    let perfil = directorio.join(".forjaprof");
    std::fs::write(&perfil, r#"{"frecuencia_funcion":{"doble":1000}}"#).unwrap();

    let fuente = "funcion doble(x: Entero) -> Entero { retornar x + x }\nescribir(doble(21))\n";
    let mut cfg = forja::config::Config::default();
    cfg.memoizacion = true;
    cfg.perfil = "usar".to_string();

    // Sin perfil: una función pura no recursiva no se memoiza.
    std::env::remove_var("FORJA_PERFIL_ARCHIVO");
    forja::config::fijar(cfg.clone());
    let sin = forja::compilar_a_llvm(fuente).unwrap();
    assert!(
        !sin.contains("@forja_cache_valido_doble"),
        "sin perfil no debería memoizarse:\n{sin}"
    );

    // Con perfil caliente: se agrega la caché exacta (validez + argumentos).
    std::env::set_var("FORJA_PERFIL_ARCHIVO", &perfil);
    forja::config::fijar(cfg);
    let con = forja::compilar_a_llvm(fuente).unwrap();
    assert!(
        con.contains("@forja_cache_valido_doble")
            && con.contains("@forja_cache_arg0_doble")
            && con.contains("@forja_cache_valor_doble"),
        "faltan los globals de caché:\n{con}"
    );

    // Una función recursiva pura se memoiza sin perfil, y compara el argumento
    // real (no usa un hash como clave).
    forja::config::fijar(forja::config::Config::default());
    let fuente_fib = "funcion fib(n: Entero) -> Entero {\n    si (n < 2) { retornar n }\n    retornar fib(n - 1) + fib(n - 2)\n}\nescribir(fib(10))\n";
    let ir = forja::compilar_a_llvm(fuente_fib).unwrap();
    assert!(
        ir.contains("@forja_cache_arg0_fib"),
        "falta el array de argumentos:\n{ir}"
    );
    assert!(
        ir.contains("icmp eq i64 %cache_av0_fib, %p0"),
        "debe comparar el argumento real:\n{ir}"
    );

    std::env::remove_var("FORJA_PERFIL_ARCHIVO");
    forja::config::fijar(forja::config::Config::default());
    let _ = std::fs::remove_dir_all(directorio);
}
