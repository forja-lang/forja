// Fibonacci recursivo ingenuo (sin memoización): mismo algoritmo que fib.fa.
use std::time::Instant;

fn fib(n: i64) -> i64 {
    if n < 2 {
        return n;
    }
    fib(n - 1) + fib(n - 2)
}

fn main() {
    let inicio = Instant::now();
    let r = fib(40);
    let ms = inicio.elapsed().as_secs_f64() * 1000.0;
    println!("resultado={}", r);
    println!("tiempo interno={:.3}", ms);
}
