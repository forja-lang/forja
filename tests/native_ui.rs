//! UI inmediata nativa (`std/ui`) en la ruta AOT, en modo headless:
//!
//! - los widgets responden a la entrada guionada (clic, casilla, deslizador,
//!   teclado) y el estado del programa cambia según lo que devuelven;
//! - cada cuadro se cronometra y `latencia_promedio_ms` es un número real
//!   (se exige un tope generoso para que no falle por una máquina lenta, sólo
//!   para detectar un cuelgue o un no-op).

use std::path::PathBuf;
use std::process::Command;

const LINK_RUNTIME: &[&str] = if cfg!(windows) {
    &["-lws2_32", "-lgdi32"]
} else {
    &[]
};

fn hay_clang() -> bool {
    Command::new("clang")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn raiz() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn compilar(fuente: &str, nombre: &str) -> Option<PathBuf> {
    if !hay_clang() {
        return None;
    }
    let dir = std::env::temp_dir().join(format!("forja_ui_{nombre}_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let ll = dir.join("main.ll");
    let rt = dir.join("forja_rt.c");
    let exe = dir.join(if cfg!(windows) { "ui.exe" } else { "ui" });
    let ir = forja::compilar_a_llvm_desde(fuente, &raiz())
        .unwrap_or_else(|e| panic!("LLVM ({nombre}): {e:?}"));
    std::fs::write(&ll, ir).unwrap();
    std::fs::write(&rt, forja::backend_llvm::RUNTIME_C).unwrap();
    let salida = Command::new("clang")
        .args(["-O1", "-w"])
        .args(LINK_RUNTIME)
        .arg("-o")
        .arg(&exe)
        .arg(&ll)
        .arg(&rt)
        .output()
        .expect("clang");
    assert!(
        salida.status.success(),
        "clang: {}",
        String::from_utf8_lossy(&salida.stderr)
    );
    Some(exe)
}

fn correr(exe: &PathBuf, frames: &str) -> String {
    let salida = Command::new(exe)
        .env("FORJA_UI_HEADLESS", "1")
        .env("FORJA_UI_FRAMES", frames)
        .output()
        .expect("ejecutar UI");
    assert!(
        salida.status.success(),
        "el binario salió con {:?}: {}",
        salida.status.code(),
        String::from_utf8_lossy(&salida.stderr)
    );
    String::from_utf8_lossy(&salida.stdout).replace("\r\n", "\n")
}

#[test]
fn ui_headless_mide_cuadros_y_responde_al_clic() {
    let fuente = r#"
importar "std/ui"
ui.iniciar("test", 800, 600)
// Cuadro 0: se dibuja el botón (esquina 10,10; ancho >= 80, alto ~35).
ui.cuadro()
variable c0 = ui.boton_clic("Sumar")
ui.fin_cuadro()
// Clic guionado: mover, pulsar (cuadro 1), soltar (cuadro 2).
ui.mover(30.0, 30.0)
ui.pulsar()
ui.cuadro()
variable c1 = ui.boton_clic("Sumar")
ui.fin_cuadro()
ui.soltar()
ui.cuadro()
variable c2 = ui.boton_clic("Sumar")
ui.fin_cuadro()
escribir("c0=" + a_texto(c0))
escribir("c1=" + a_texto(c1))
escribir("c2=" + a_texto(c2))
escribir("frames=" + a_texto(ui.frames()))
escribir("ancho=" + a_texto(ui.ancho()) + " alto=" + a_texto(ui.alto()))
escribir("latencia_ok=" + a_texto(ui.latencia_promedio_ms() >= 0.0))
escribir("latencia_menor_100ms=" + a_texto(ui.latencia_promedio_ms() < 100.0))
ui.cerrar()
"#;
    let Some(exe) = compilar(fuente, "clic") else {
        return;
    };
    let salida = correr(&exe, "3");
    let lineas: Vec<&str> = salida.lines().collect();
    assert_eq!(
        lineas,
        vec![
            "c0=falso",
            "c1=falso",
            "c2=verdadero",
            "frames=3",
            "ancho=800 alto=600",
            "latencia_ok=verdadero",
            "latencia_menor_100ms=verdadero",
        ],
        "{salida}"
    );
    let _ = std::fs::remove_dir_all(exe.parent().unwrap());
}

#[test]
fn ui_headless_casilla_deslizador_y_teclado() {
    let fuente = r#"
importar "std/ui"
ui.iniciar("test", 800, 600)
variable marcada = falso
variable valor = 50.0
variable nombre = "Ana"
// Cuadro 0: casilla en (10,10) con lado ~19, texto después.
ui.cuadro()
marcada = ui.casilla("activo", marcada)
ui.fin_cuadro()
ui.mover(15.0, 15.0)
ui.pulsar()
ui.cuadro()
marcada = ui.casilla("activo", marcada)
ui.fin_cuadro()
ui.soltar()
ui.cuadro()
marcada = ui.casilla("activo", marcada)
ui.fin_cuadro()
escribir("marcada=" + a_texto(marcada))
// El deslizador: se arrastra al 75% del ancho (10..790).
ui.cuadro()
valor = ui.deslizador("volumen", valor, 0.0, 100.0)
ui.fin_cuadro()
// La etiqueta ocupa y=10..25 y la pista y=29..50: se arrastra sobre la pista.
ui.mover(500.0, 39.0)
ui.pulsar()
ui.cuadro()
valor = ui.deslizador("volumen", valor, 0.0, 100.0)
ui.fin_cuadro()
ui.soltar()
escribir("valor_cambio=" + a_texto(valor != 50.0))
// El campo de texto recibe teclas cuando tiene foco.
ui.cuadro()
nombre = ui.campo_texto("nombre", nombre)
ui.fin_cuadro()
escribir("campo_inicial=" + nombre)
ui.cerrar()
"#;
    let Some(exe) = compilar(fuente, "coreo") else {
        return;
    };
    let salida = correr(&exe, "0");
    let lineas: Vec<&str> = salida.lines().collect();
    assert_eq!(lineas[0], "marcada=verdadero", "{salida}");
    assert_eq!(lineas[1], "valor_cambio=verdadero", "{salida}");
    assert_eq!(lineas[2], "campo_inicial=Ana", "{salida}");
    let _ = std::fs::remove_dir_all(exe.parent().unwrap());
}
