//! `texto.intentar_concatenar(otro)`: concatenación fallible (AOT devuelve nulo
//! si el SO niega memoria; VM best-effort) y `std/colecciones.concatenar_seguro`.

#[test]
fn intentar_concatenar_en_vm() {
    forja::config::fijar(forja::config::Config::default());
    let fuente = "variable a = \"ho\"\nvariable b = \"la\"\nescribir(a.intentar_concatenar(b))\nescribir(a.intentar_concatenar(1))\n";
    let salida = forja::ejecutar(fuente).unwrap();
    assert_eq!(salida, vec!["hola", "nulo"]);
}

#[test]
fn aot_emite_y_ejecuta_concatenar_fallible() {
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
    let fuente = "variable a = \"ho\"\nvariable b = \"la\"\nescribir(a.intentar_concatenar(b))\n";
    let ir = forja::compilar_a_llvm(fuente).unwrap();
    assert!(
        ir.contains("call ptr @forja_intentar_concatenar"),
        "el IR debe usar la primitiva fallible:\n{ir}"
    );
    let directorio_temporal =
        std::env::temp_dir().join(format!("forja_intentar_concat_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directorio_temporal);
    std::fs::create_dir_all(&directorio_temporal).unwrap();
    let ll = directorio_temporal.join("main.ll");
    let rt = directorio_temporal.join("rt.c");
    std::fs::write(&ll, ir).unwrap();
    std::fs::write(&rt, forja::backend_llvm::RUNTIME_CORE_C).unwrap();
    let exe = directorio_temporal.join(if cfg!(windows) { "p.exe" } else { "p" });
    let mut cmd = std::process::Command::new("clang");
    cmd.args(["-O1", "-Wno-override-module", "-o"])
        .arg(&exe)
        .arg(&ll)
        .arg(&rt);
    if cfg!(windows) {
        cmd.arg("-lws2_32");
    } else if cfg!(target_os = "macos") {
        cmd.args([
            "-lm",
            "-pthread",
            "-framework",
            "Security",
            "-framework",
            "CoreFoundation",
        ]);
    } else {
        cmd.args(["-lm", "-pthread"]);
    }
    let compilacion = cmd.output().unwrap();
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
    assert_eq!(lineas, vec!["hola"]);
}
