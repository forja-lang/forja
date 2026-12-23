//! `memoria: sin_gc` en AOT: el IR llama a `forja_memoria_sin_gc` sólo con esa
//! opción; sin ella el binario sigue usando el GC conservador.

#[test]
fn sin_gc_se_emite_en_el_ir_solo_cuando_se_pide() {
    let fuente = "escribir(1)\n";
    forja::config::fijar(forja::config::Config::default());
    let con_gc = forja::compilar_a_llvm(fuente).unwrap();
    assert!(
        !con_gc.contains("call void @forja_memoria_sin_gc()"),
        "sin la opción no debe apagar el GC"
    );

    let mut cfg = forja::config::Config::default();
    cfg.memoria = "sin_gc".to_string();
    forja::config::fijar(cfg);
    let sin_gc = forja::compilar_a_llvm(fuente).unwrap();
    assert!(
        sin_gc.contains("call void @forja_memoria_sin_gc()"),
        "con memoria: sin_gc el main debe llamar al apagado del GC"
    );
    let mut cfg = forja::config::Config::default();
    cfg.memoria = "arena".to_string();
    forja::config::fijar(cfg);
    let arena = forja::compilar_a_llvm(fuente).unwrap();
    assert!(
        arena.contains("call void @forja_memoria_arena()"),
        "con memoria: arena el main debe activar el modo arena"
    );
    assert!(
        !arena.contains("call void @forja_memoria_sin_gc()"),
        "arena y sin_gc son excluyentes en el main"
    );
    forja::config::fijar(forja::config::Config::default());
}
