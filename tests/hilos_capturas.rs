//! Un `hilo` recibe una copia **compacta** del montículo: solo lo alcanzable
//! desde los valores capturados.
//!
//! Antes `CrearHilo` clonaba los cinco heaps enteros, así que cada hilo costaba
//! O(montículo) en tiempo y memoria. Con la compactación (`heaps_hilo.rs`) hay
//! que garantizar dos cosas: que el hijo **vea** lo capturado (arreglos, mapas,
//! textos, objetos, Exacto) y que sus mutaciones **no** toquen al padre.

use forja_test_support::ejecutar_desde;
use std::path::Path;

fn raiz() -> std::path::PathBuf {
    std::fs::canonicalize(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")).unwrap()
}

fn correr(fuente: &str) -> Vec<String> {
    ejecutar_desde(fuente, raiz().as_path()).unwrap_or_else(|e| panic!("no ejecutó: {e}\n{fuente}"))
}

#[test]
fn el_hilo_ve_un_arreglo_capturado() {
    let salida = correr(
        r#"
funcion suma(arr) {
    retornar arr[0] + arr[1]
}
variable a = [10, 20]
variable h = hilo { retornar suma(a) }
escribir(h.unir())
"#,
    );
    assert_eq!(salida, vec!["30"], "salida: {salida:?}");
}

#[test]
fn el_hilo_ve_mapa_y_texto_capturados() {
    let salida = correr(
        r#"
funcion junto(m, s) {
    retornar m["k"] + ":" + s
}
variable m = {"k": "v"}
variable h = hilo { retornar junto(m, "fin") }
escribir(h.unir())
"#,
    );
    assert_eq!(salida, vec!["v:fin"], "salida: {salida:?}");
}

#[test]
fn el_hilo_ve_un_objeto_capturado() {
    let salida = correr(
        r#"
clase Caja { valor: Entero constructor(v: Entero) { este.valor = v } }
funcion doble(c) {
    retornar c.valor * 2
}
variable c = nuevo Caja(21)
variable h = hilo { retornar doble(c) }
escribir(h.unir())
"#,
    );
    assert_eq!(salida, vec!["42"], "salida: {salida:?}");
}

#[test]
fn el_hilo_ve_un_exacto_capturado() {
    let salida = correr(
        r#"
funcion mitad(x: Exacto) -> Exacto {
    retornar x / 2
}
variable v: Exacto = 2.5
variable h = hilo { retornar mitad(v) }
escribir(h.unir())
"#,
    );
    assert_eq!(salida, vec!["1.25"], "salida: {salida:?}");
}

#[test]
fn mutar_dentro_del_hilo_no_toca_al_padre() {
    let salida = correr(
        r#"
funcion tocar(mut arr) {
    arr[0] = 99
    retornar arr[0]
}
variable a = [10, 20]
variable h = hilo { retornar tocar(a) }
escribir(h.unir())
escribir(a[0])
"#,
    );
    assert_eq!(salida, vec!["99", "10"], "salida: {salida:?}");
}

#[test]
fn el_hilo_funciona_con_un_monticulo_grande_no_capturado() {
    // Prueba de humo del costo: hay 20.000 arreglos vivos y el hilo no captura
    // ninguno. Antes se copiaban todos; ahora el hijo arranca vacío.
    let salida = correr(
        r#"
funcion solo(n) {
    retornar n + 1
}
variable basura = []
variable i = 0
mientras (i < 20000) {
    variable inner = [i]
    basura[i] = inner
    i = i + 1
}
variable h = hilo { retornar solo(41) }
escribir(h.unir())
"#,
    );
    assert_eq!(salida, vec!["42"], "salida: {salida:?}");
}

#[allow(dead_code)]
fn _path_marker(_: &Path) {}
