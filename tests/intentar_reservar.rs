//! `arreglo.intentar_reservar(n)`: reserva fallible (no aborta si no hay
//! memoria) y `std/colecciones.reservar_seguro` que la envuelve en `Resultado`.

#[test]
fn intentar_reservar_en_vm() {
    let fuente = "variable a = []\nescribir(a.intentar_reservar(8))\na.empujar(5)\nescribir(a[0])\nescribir(a.intentar_reservar(-1))\nescribir(a.intentar_empujar(9))\nescribir(a[1])\nescribir(a.intentar_fijar(3, 7))\nescribir(a[3])\nescribir(longitud(a))\nvariable m = {\"a\": 1}\nescribir(m.intentar_fijar(\"b\", 5))\nescribir(m[\"b\"])\nescribir(m.intentar_fijar(2, 7))\nescribir(m[2])\nfuncion agregar_sin_tipo(a) {\n    a.intentar_reservar(4)\n    a.intentar_empujar(11)\n}\nvariable u = []\nagregar_sin_tipo(u)\nescribir(u[0])\n";
    forja::config::fijar(forja::config::Config::default());
    let salida = forja::ejecutar(fuente).unwrap();
    assert_eq!(
        salida,
        vec![
            "verdadero",
            "5",
            "falso",
            "verdadero",
            "9",
            "verdadero",
            "7",
            "4",
            "verdadero",
            "5",
            "verdadero",
            "7",
            "11"
        ]
    );
}

#[test]
fn aot_emite_la_llamada_fallible() {
    forja::config::fijar(forja::config::Config::default());
    let ir = forja::compilar_a_llvm(
        "variable a = []\nescribir(a.intentar_reservar(8))\na.intentar_empujar(3)\na.intentar_fijar(0, 1)\nvariable m = {\"a\": 1}\nm.intentar_fijar(\"b\", 5)\n",
    )
    .unwrap();
    assert!(
        ir.contains("call i64 @forja_intentar_reservar")
            && ir.contains("call i64 @forja_intentar_empujar")
            && ir.contains("call i64 @forja_intentar_fijar")
            && ir.contains("call i64 @forja_intentar_fijar_mapa_texto"),
        "el IR debe usar las primitivas fallibles:\n{ir}"
    );
}

/// Ejecuta la ruta AOT real (clang) si está disponible; si no hay clang se salta.
#[test]
fn aot_ejecuta_intentar_reservar_si_hay_clang() {
    let Ok(version) = std::process::Command::new("clang")
        .arg("--version")
        .output()
    else {
        return;
    };
    if !version.status.success() {
        return;
    }
    forja::config::fijar(forja::config::Config::default());
    let fuente = "variable a = []\nescribir(a.intentar_reservar(8))\na.empujar(5)\nescribir(a[0])\nescribir(a.intentar_reservar(-1))\nescribir(a.intentar_empujar(9))\nescribir(a[1])\nescribir(a.intentar_fijar(3, 7))\nescribir(a[3])\nescribir(longitud(a))\nvariable m = {\"a\": 1}\nescribir(m.intentar_fijar(\"b\", 5))\nescribir(m[\"b\"])\nescribir(m.intentar_fijar(2, 7))\nescribir(m[2])\nfuncion agregar_sin_tipo(a) {\n    a.intentar_reservar(4)\n    a.intentar_empujar(11)\n}\nvariable u = []\nagregar_sin_tipo(u)\nescribir(u[0])\n";
    let ir = forja::compilar_a_llvm(fuente).unwrap();
    let directorio_temporal =
        std::env::temp_dir().join(format!("forja_intentar_reservar_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directorio_temporal);
    std::fs::create_dir_all(&directorio_temporal).unwrap();
    let ll = directorio_temporal.join("main.ll");
    let rt = directorio_temporal.join("rt.c");
    std::fs::write(&ll, ir).unwrap();
    std::fs::write(&rt, forja::backend_llvm::RUNTIME_CORE_C).unwrap();
    let exe = directorio_temporal.join(if cfg!(windows) { "p.exe" } else { "p" });
    let mut compilacion_cmd = std::process::Command::new("clang");
    compilacion_cmd
        .args(["-O1", "-Wno-override-module", "-o"])
        .arg(&exe)
        .arg(&ll)
        .arg(&rt);
    if cfg!(windows) {
        compilacion_cmd.arg("-lws2_32");
    } else {
        compilacion_cmd.args(["-lm", "-pthread"]);
    }
    let compilacion = compilacion_cmd.output().unwrap();
    assert!(
        compilacion.status.success(),
        "clang falló: {}",
        String::from_utf8_lossy(&compilacion.stderr)
    );
    let salida = std::process::Command::new(&exe).output().unwrap();
    let _ = std::fs::remove_dir_all(&directorio_temporal);
    assert!(salida.status.success());
    let lineas: Vec<String> = String::from_utf8_lossy(&salida.stdout)
        .lines()
        .map(str::to_string)
        .collect();
    assert_eq!(
        lineas,
        vec![
            "verdadero",
            "5",
            "falso",
            "verdadero",
            "9",
            "verdadero",
            "7",
            "4",
            "verdadero",
            "5",
            "verdadero",
            "7",
            "11"
        ]
    );
}

#[test]
fn intentar_fijar_en_parametro_sin_tipo_elige_contenedor() {
    forja::config::fijar(forja::config::Config::default());
    let fuente = "funcion poner(m) {\n    m.intentar_fijar(\"k\", 5)\n}\nvariable m = {\"a\": 1}\nponer(m)\nescribir(m[\"k\"])\n";
    let salida = forja::ejecutar(fuente).unwrap();
    assert_eq!(salida, vec!["5"]);
}
