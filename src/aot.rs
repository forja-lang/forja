//! AOT: compila el fuente con el pipeline y delega la generación del .exe
//! a `forja-driver::aot`.

use crate::bytecode;
use std::fs;

pub struct AOTCompiler;

impl AOTCompiler {
    pub fn compilar(entrada: &str, salida: &str) -> Result<(), String> {
        let fuente = fs::read_to_string(entrada)
            .map_err(|e| format!("Error leyendo '{}': {}", entrada, e))?;
        let entrada_ruta = std::path::Path::new(entrada);
        let base_directorio = entrada_ruta.parent().unwrap_or(std::path::Path::new("."));

        let (codigos, _contratos) =
            crate::compilar_pipeline_completa_desde(&fuente, base_directorio)?;
        let codigos = bytecode::sanitizar_para_serializacion(&codigos);
        let fbc_data = bytecode::serializar_bytecode(&codigos);
        forja_driver::aot::generar_ejecutable(&fbc_data, salida)?;
        println!(
            "✅ ⚡ Ejecutable generado: {} ({} bytes de bytecode)",
            salida,
            fbc_data.len()
        );
        Ok(())
    }
}
