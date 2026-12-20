// Mismo algoritmo que pesado.fa: recurrencia lineal con módulo constante.
use std::time::Instant;

fn pesado(n: i64) -> i64 {
    let mut a = 1i64;
    let mut b = 1i64;
    let mut i = 0i64;
    while i < n {
        let t = (a * 3 + b) % 1_000_000_007;
        a = b;
        b = t;
        i += 1;
    }
    b
}

fn main() {
    let inicio = Instant::now();
    let r = pesado(80_000_000);
    let ms = inicio.elapsed().as_secs_f64() * 1000.0;
    println!("resultado={}", r);
    println!("tiempo interno={:.3}", ms);
}
