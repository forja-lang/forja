// Forja build script
//
// Incrusta el ícono y la metadata del .exe (Windows).

include!("build_recurso.rs");

fn main() {
    incrustar_recurso_windows();
}
