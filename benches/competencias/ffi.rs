// 3. Test de Interoperabilidad FFI (Foreign Function Interface)
// 10 millones de llamadas reales a `abs` de libc; la función pasa por
// `black_box` para que LLVM no la convierta en intrínseco y mida el salto FFI.

use std::time::Instant;

extern "C" {
    fn puts(s: *const u8) -> i32;
    fn abs(i: i32) -> i32;
}

fn main() {
    println!("Iniciando prueba FFI en Rust...");
    unsafe {
        puts(b"Hola desde C a traves de Rust FFI!\0".as_ptr());
    }

    let inicio = Instant::now();
    let f: unsafe extern "C" fn(i32) -> i32 = std::hint::black_box(abs);
    let mut acumulador: u64 = 0;
    for i in 0..10_000_000_i32 {
        let r = unsafe { f(-i) };
        acumulador = acumulador.wrapping_add(r as u64);
    }
    let duracion = inicio.elapsed();

    println!("Valor absoluto via FFI C: {}", acumulador);
    println!("Tiempo de ejecución: {:.2?}", duracion);
}
