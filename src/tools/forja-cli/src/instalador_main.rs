//! Binario `forja-instalador`: asistente nativo que la CD publica como
//! `forja-setup-<plataforma>`.

use std::io::IsTerminal;

fn main() {
    if std::env::var_os("NO_COLOR").is_some() || !std::io::stdout().is_terminal() {
        forja::error::establecer_color_mode(false);
    }
    std::process::exit(forja::instalador::ejecutar_cli());
}
