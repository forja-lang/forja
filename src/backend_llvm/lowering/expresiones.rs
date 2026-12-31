//! Lowering de expresiones.

use super::*;
use crate::ast::{Expresion, Operador, OperadorUnario};

/// Formato de un `double` para LLVM IR: siempre con exponente o punto.
fn lit_double(d: f64) -> String {
    if d.is_finite() {
        let mut s = format!("{:?}", d);
        if !s.contains('.') && !s.contains('e') && !s.contains("inf") && !s.contains("NaN") {
            s.push_str(".0");
        }
        s
    } else if d.is_nan() {
        "0x7FF8000000000000".into()
    } else if d > 0.0 {
        "0x7FF0000000000000".into()
    } else {
        "0xFFF0000000000000".into()
    }
}

/// Primitivas de la stdlib que implementa `runtime.c` con el mismo contrato que
/// `forja-native` (`_archivo_*` devuelven -1 al fallar, `_env_obtener` devuelve
/// `nulo`). nombre nativo → (función C, tipos de los argumentos, tipo del valor).
pub(super) const NATIVAS_STDLIB: &[(&str, &str, &[T], T)] = &[
    // Base64: misma implementacion RFC 4648 que la VM (`forja-native/src/base64.rs`);
    // `_base64_decodificar` devuelve "" si el texto no es base64 valido.
    (
        "_base64_codificar",
        "forja_base64_codificar",
        &[T::Texto],
        T::Texto,
    ),
    (
        "_base64_decodificar",
        "forja_base64_decodificar",
        &[T::Texto],
        T::Texto,
    ),
    (
        "_base64_codificar_hex",
        "forja_base64_codificar_hex",
        &[T::Texto],
        T::Texto,
    ),
    (
        "_hex_decodificar_nativo",
        "forja_hex_decodificar",
        &[T::Texto],
        T::Texto,
    ),
    // `std/binario`: los datos viajan como hex (2 caracteres por byte) y el
    // formato es el del nativo ('b'/'h'/'i'/'q' con prefijo `le`/`be`).
    (
        "_binario_empaquetar",
        "forja_binario_empaquetar",
        &[T::Texto, T::Arreglo],
        T::Texto,
    ),
    (
        "_binario_desempaquetar",
        "forja_binario_desempaquetar",
        &[T::Texto, T::Texto],
        T::Arreglo,
    ),
    (
        "_binario_a_hex",
        "forja_binario_a_hex",
        &[T::Texto],
        T::Texto,
    ),
    (
        "_binario_desde_hex",
        "forja_binario_desde_hex",
        &[T::Texto],
        T::Texto,
    ),
    (
        "_binario_tamano",
        "forja_binario_tamano",
        &[T::Texto],
        T::Int,
    ),
    (
        "_archivo_copiar",
        "forja_archivo_copiar",
        &[T::Texto, T::Texto],
        T::Int,
    ),
    (
        "_fecha_desde_timestamp",
        "forja_fecha_desde_timestamp",
        &[T::Int],
        T::Texto,
    ),
    (
        "caracter_en",
        "forja_texto_indice",
        &[T::Texto, T::Int],
        T::Texto,
    ),
    ("_sha256", "forja_sha256", &[T::Texto], T::Texto),
    ("_sha224", "forja_sha224", &[T::Texto], T::Texto),
    (
        "_json_parsear",
        "forja_json_parsear",
        &[T::Texto],
        T::Arreglo,
    ),
    ("_sha384", "forja_sha384", &[T::Texto], T::Texto),
    ("_sha512", "forja_sha512", &[T::Texto], T::Texto),
    (
        "_hmac_sha256",
        "forja_hmac_sha256_texto",
        &[T::Texto, T::Texto],
        T::Texto,
    ),
    ("_sistema_argumentos", "forja_argumentos", &[], T::Arreglo),
    ("_version_forja", "forja_version_forja", &[], T::Texto),
    (
        "_memoria_fin_solicitud",
        "forja_memoria_fin_solicitud",
        &[],
        T::Int,
    ),
    ("_archivo_leer", "forja_archivo_leer", &[T::Texto], T::Int),
    (
        "_archivo_leer_binario",
        "forja_archivo_leer_binario",
        &[T::Texto],
        T::Texto,
    ),
    (
        "_archivo_escribir",
        "forja_archivo_escribir",
        &[T::Texto, T::Texto],
        T::Int,
    ),
    (
        "_archivo_agregar",
        "forja_archivo_agregar",
        &[T::Texto, T::Texto],
        T::Int,
    ),
    (
        "_archivo_existe",
        "forja_archivo_existe",
        &[T::Texto],
        T::Bool,
    ),
    (
        "_archivo_eliminar",
        "forja_archivo_eliminar",
        &[T::Texto],
        T::Int,
    ),
    (
        "_archivo_tamano",
        "forja_archivo_tamano",
        &[T::Texto],
        T::Int,
    ),
    ("_env_existe", "forja_env_existe", &[T::Texto], T::Bool),
    (
        "_env_establecer",
        "forja_env_establecer",
        &[T::Texto, T::Texto],
        T::Nulo,
    ),
    ("_env_eliminar", "forja_env_eliminar", &[T::Texto], T::Nulo),
    ("_env", "forja_env_obtener", &[T::Texto], T::Texto),
    (
        "_sistema_variable_entorno",
        "forja_env_obtener",
        &[T::Texto],
        T::Texto,
    ),
    ("_sistema_so", "forja_sistema_so", &[], T::Texto),
    (
        "_sistema_directorio_actual",
        "forja_sistema_directorio_actual",
        &[],
        T::Texto,
    ),
    (
        "_sistema_directorio_temporal",
        "forja_sistema_directorio_temporal",
        &[],
        T::Texto,
    ),
    ("_sistema_hostname", "forja_sistema_hostname", &[], T::Texto),
    ("_sistema_usuario", "forja_sistema_usuario", &[], T::Texto),
    ("_sistema_cpus", "forja_sistema_cpus", &[], T::Int),
    // La VM devuelve ms desde epoch para los dos nombres; el monotónico interno
    // (`forja_tiempo_ms`) se queda para medir duraciones.
    (
        "_sistema_tiempo_actual_ms",
        "forja_sistema_tiempo_ms",
        &[],
        T::Int,
    ),
    ("_sistema_tiempo_ms", "forja_sistema_tiempo_ms", &[], T::Int),
    ("_sistema_salir", "forja_sistema_salir", &[T::Int], T::Nulo),
    // `std/ruta`: mismo criterio que `std::path` (separador `/` en la salida).
    (
        "_ruta_normalizar",
        "forja_ruta_normalizar",
        &[T::Texto],
        T::Texto,
    ),
    (
        "_ruta_unir",
        "forja_ruta_unir",
        &[T::Texto, T::Texto],
        T::Texto,
    ),
    (
        "_ruta_extension",
        "forja_ruta_extension",
        &[T::Texto],
        T::Texto,
    ),
    (
        "_ruta_sin_extension",
        "forja_ruta_sin_extension",
        &[T::Texto],
        T::Texto,
    ),
    (
        "_ruta_nombre_archivo",
        "forja_ruta_nombre_archivo",
        &[T::Texto],
        T::Texto,
    ),
    (
        "_ruta_dir_padre",
        "forja_ruta_dir_padre",
        &[T::Texto],
        T::Texto,
    ),
    (
        "_ruta_absoluta",
        "forja_ruta_absoluta",
        &[T::Texto],
        T::Texto,
    ),
    (
        "_ruta_es_absoluta",
        "forja_ruta_es_absoluta",
        &[T::Texto],
        T::Bool,
    ),
    ("_ruta_separador", "forja_ruta_separador", &[], T::Texto),
    // `std/log`: `[epoch_ms] [NIVEL] mensaje` a stderr o al archivo configurado.
    (
        "_log_configurar",
        "forja_log_configurar",
        &[T::Texto, T::Texto],
        T::Nulo,
    ),
    (
        "_log_escribir",
        "forja_log_escribir",
        &[T::Texto, T::Texto],
        T::Nulo,
    ),
    // `std/env`. `_env_parsear_entero` devuelve el entero como texto y NULL
    // cuando no parsea: `std/env.fa` distingue "no parseable" con `== nulo`.
    (
        "_env_parsear_entero",
        "forja_env_parsear_entero",
        &[T::Texto],
        T::Texto,
    ),
    (
        "_env_parsear_booleano",
        "forja_env_parsear_booleano",
        &[T::Texto],
        T::Bool,
    ),
    ("_env_expandir", "forja_env_expandir", &[T::Texto], T::Texto),
    ("_env_todos", "forja_env_todos", &[], T::Arreglo),
    (
        "_env_cargar_desde_texto",
        "forja_env_cargar_desde_texto",
        &[T::Texto],
        T::Nulo,
    ),
    // `std/url`: mapa con esquema/host/puerto/ruta/query.
    ("_url_parsear", "forja_url_parsear", &[T::Texto], T::Mapa),
    (
        "_url_codificar",
        "forja_url_codificar",
        &[T::Texto],
        T::Texto,
    ),
    // UI inmediata nativa (`std/ui`).
    (
        "_ui_iniciar",
        "forja_ui_iniciar",
        &[T::Texto, T::Int, T::Int],
        T::Bool,
    ),
    ("_ui_abierta", "forja_ui_abierta", &[], T::Bool),
    ("_ui_cerrar", "forja_ui_cerrar", &[], T::Nulo),
    ("_ui_cuadro", "forja_ui_cuadro", &[], T::Nulo),
    ("_ui_fin_cuadro", "forja_ui_fin_cuadro", &[], T::Nulo),
    ("_ui_etiqueta", "forja_ui_etiqueta", &[T::Texto], T::Nulo),
    ("_ui_titulo", "forja_ui_titulo", &[T::Texto], T::Nulo),
    ("_ui_boton", "forja_ui_boton", &[T::Texto], T::Bool),
    (
        "_ui_casilla",
        "forja_ui_casilla",
        &[T::Texto, T::Bool],
        T::Bool,
    ),
    (
        "_ui_deslizador",
        "forja_ui_deslizador",
        &[T::Texto, T::Dec, T::Dec, T::Dec],
        T::Dec,
    ),
    (
        "_ui_campo",
        "forja_ui_campo",
        &[T::Texto, T::Texto],
        T::Texto,
    ),
    ("_ui_progreso", "forja_ui_progreso", &[T::Dec], T::Nulo),
    ("_ui_separador", "forja_ui_separador", &[], T::Nulo),
    ("_ui_panel", "forja_ui_panel", &[], T::Nulo),
    ("_ui_fin_panel", "forja_ui_fin_panel", &[], T::Nulo),
    ("_ui_fila", "forja_ui_fila", &[], T::Nulo),
    ("_ui_fin_fila", "forja_ui_fin_fila", &[], T::Nulo),
    ("_ui_desplazable", "forja_ui_desplazable", &[], T::Nulo),
    (
        "_ui_fin_desplazable",
        "forja_ui_fin_desplazable",
        &[],
        T::Nulo,
    ),
    (
        "_ui_color",
        "forja_ui_color",
        &[T::Int, T::Int, T::Int, T::Int],
        T::Nulo,
    ),
    ("_ui_medida", "forja_ui_medida", &[T::Int, T::Int], T::Nulo),
    (
        "_ui_empujar_estilo",
        "forja_ui_empujar_estilo",
        &[],
        T::Nulo,
    ),
    ("_ui_quitar_estilo", "forja_ui_quitar_estilo", &[], T::Nulo),
    ("_ui_latencia_ms", "forja_ui_latencia_ms", &[], T::Dec),
    (
        "_ui_latencia_promedio_ms",
        "forja_ui_latencia_promedio_ms",
        &[],
        T::Dec,
    ),
    ("_ui_frames", "forja_ui_frames", &[], T::Int),
    ("_ui_ancho", "forja_ui_ancho", &[], T::Int),
    ("_ui_alto", "forja_ui_alto", &[], T::Int),
    ("_ui_raton_x", "forja_ui_raton_x", &[], T::Dec),
    ("_ui_raton_y", "forja_ui_raton_y", &[], T::Dec),
    ("_ui_pulsado", "forja_ui_pulsado", &[], T::Bool),
    ("_ui_mover", "forja_ui_mover", &[T::Dec, T::Dec], T::Nulo),
    ("_ui_pulsar", "forja_ui_pulsar", &[], T::Nulo),
    ("_ui_soltar", "forja_ui_soltar", &[], T::Nulo),
    ("_ui_tecla", "forja_ui_tecla", &[T::Int], T::Nulo),
    ("_ui_subtitulo", "forja_ui_subtitulo", &[T::Texto], T::Nulo),
    ("_ui_espacio", "forja_ui_espacio", &[T::Dec], T::Nulo),
    (
        "_ui_interruptor",
        "forja_ui_interruptor",
        &[T::Texto, T::Bool],
        T::Bool,
    ),
    ("_ui_radio", "forja_ui_radio", &[T::Texto, T::Bool], T::Bool),
    (
        "_ui_selector",
        "forja_ui_selector",
        &[T::Texto, T::Arreglo, T::Int],
        T::Int,
    ),
    (
        "_ui_entrada_numero",
        "forja_ui_entrada_numero",
        &[T::Texto, T::Dec, T::Dec, T::Dec, T::Dec],
        T::Dec,
    ),
    (
        "_ui_password",
        "forja_ui_password",
        &[T::Texto, T::Texto],
        T::Texto,
    ),
    (
        "_ui_area_texto",
        "forja_ui_area_texto",
        &[T::Texto, T::Texto],
        T::Texto,
    ),
    (
        "_ui_insignia",
        "forja_ui_insignia",
        &[T::Texto, T::Int],
        T::Nulo,
    ),
    (
        "_ui_alerta",
        "forja_ui_alerta",
        &[T::Texto, T::Int],
        T::Nulo,
    ),
    (
        "_ui_tarjeta",
        "forja_ui_tarjeta",
        &[T::Texto, T::Int],
        T::Nulo,
    ),
    ("_ui_fin_tarjeta", "forja_ui_fin_tarjeta", &[], T::Nulo),
    (
        "_ui_modal_abrir",
        "forja_ui_modal_abrir",
        &[T::Texto],
        T::Bool,
    ),
    ("_ui_modal_cerrar", "forja_ui_modal_cerrar", &[], T::Nulo),
    ("_ui_barra_abrir", "forja_ui_barra_abrir", &[], T::Nulo),
    ("_ui_barra_cerrar", "forja_ui_barra_cerrar", &[], T::Nulo),
    (
        "_ui_progreso_circular",
        "forja_ui_progreso_circular",
        &[T::Dec, T::Int],
        T::Nulo,
    ),
    (
        "_ui_grafico_barras",
        "forja_ui_grafico_barras",
        &[T::Arreglo, T::Dec],
        T::Nulo,
    ),
    (
        "_ui_pestanas",
        "forja_ui_pestanas",
        &[T::Arreglo, T::Int],
        T::Int,
    ),
    (
        "_ui_barra_nav",
        "forja_ui_barra_nav",
        &[T::Arreglo, T::Int],
        T::Int,
    ),
    (
        "_ui_reservar_inferior",
        "forja_ui_reservar_inferior",
        &[T::Dec],
        T::Nulo,
    ),
    (
        "_ui_parrafo_rico",
        "forja_ui_parrafo_rico",
        &[T::Texto, T::Dec],
        T::Nulo,
    ),
    (
        "_ui_parrafo_rico_titulo",
        "forja_ui_parrafo_rico_titulo",
        &[T::Texto, T::Dec],
        T::Nulo,
    ),
    ("_ui_inset_superior", "forja_ui_inset_superior", &[], T::Dec),
    ("_ui_inset_inferior", "forja_ui_inset_inferior", &[], T::Dec),
    ("_ui_inset_teclado", "forja_ui_inset_teclado", &[], T::Dec),
    (
        "_ui_mantener_activo",
        "forja_ui_mantener_activo",
        &[T::Int],
        T::Nulo,
    ),
    ("_ui_campo_copiar", "forja_ui_campo_copiar", &[], T::Texto),
    ("_ui_campo_cortar", "forja_ui_campo_cortar", &[], T::Texto),
    (
        "_ui_campo_pegar",
        "forja_ui_campo_pegar",
        &[T::Texto],
        T::Nulo,
    ),
    (
        "_ui_campo_seleccionar_todo",
        "forja_ui_campo_seleccionar_todo",
        &[],
        T::Nulo,
    ),
    (
        "_ui_tema_sistema_oscuro",
        "forja_ui_tema_sistema_oscuro",
        &[],
        T::Bool,
    ),
    ("_ui_desplazamiento", "forja_ui_desplazamiento", &[], T::Dec),
    (
        "_ui_desplazable_al_final",
        "forja_ui_desplazable_al_final",
        &[],
        T::Nulo,
    ),
    (
        "_ui_desplazable_clave",
        "forja_ui_desplazable_clave",
        &[T::Int],
        T::Nulo,
    ),
    (
        "_ui_fin_panel_clic",
        "forja_ui_fin_panel_clic",
        &[],
        T::Bool,
    ),
    (
        "_ui_desplegable_abierto",
        "forja_ui_desplegable_abierto",
        &[],
        T::Bool,
    ),
    (
        "_ui_limitar_ancho",
        "forja_ui_limitar_ancho",
        &[T::Dec],
        T::Nulo,
    ),
    ("_ui_centrar", "forja_ui_centrar", &[T::Dec], T::Nulo),
    (
        "_ui_fila_celdas",
        "forja_ui_fila_celdas",
        &[T::Int],
        T::Nulo,
    ),
    (
        "_ui_fila_responsiva",
        "forja_ui_fila_responsiva",
        &[T::Dec],
        T::Nulo,
    ),
    (
        "_ui_imagen",
        "forja_ui_imagen",
        &[T::Texto, T::Dec, T::Dec],
        T::Bool,
    ),
    (
        "_ui_ancho_texto",
        "forja_ui_ancho_texto",
        &[T::Texto, T::Int, T::Int, T::Int],
        T::Dec,
    ),
    (
        "_ws_handshake_aceptar",
        "forja_ws_handshake_aceptar",
        &[T::Texto],
        T::Texto,
    ),
    (
        "_ws_frame_codificar",
        "forja_ws_frame_codificar",
        &[T::Texto, T::Int, T::Bool],
        T::Texto,
    ),
    (
        "_ws_frame_decodificar",
        "forja_ws_frame_decodificar",
        &[T::Texto],
        T::Texto,
    ),
    (
        "_proceso_pid_actual",
        "forja_proceso_pid_actual",
        &[],
        T::Int,
    ),
    (
        "_proceso_esta_ejecutando",
        "forja_proceso_esta_ejecutando",
        &[T::Int],
        T::Bool,
    ),
    (
        "_query_parsear",
        "forja_query_parsear",
        &[T::Texto],
        T::Mapa,
    ),
    (
        "_url_decodificar",
        "forja_url_decodificar",
        &[T::Texto],
        T::Texto,
    ),
    (
        "_url_construir",
        "forja_url_construir",
        &[T::Texto, T::Texto, T::Int, T::Texto, T::Texto],
        T::Texto,
    ),
    // `std/fecha`.
    (
        "_fecha_a_timestamp",
        "forja_fecha_a_timestamp",
        &[T::Int, T::Int, T::Int, T::Int, T::Int, T::Int],
        T::Int,
    ),
    // `std/archivo` y `std/directorio` (centinela -1 al fallar, como la VM).
    (
        "_archivo_mover",
        "forja_archivo_mover",
        &[T::Texto, T::Texto],
        T::Int,
    ),
    ("_archivo_info", "forja_archivo_info", &[T::Texto], T::Int),
    (
        "_directorio_crear",
        "forja_directorio_crear",
        &[T::Texto],
        T::Int,
    ),
    (
        "_directorio_eliminar",
        "forja_directorio_eliminar",
        &[T::Texto],
        T::Int,
    ),
    (
        "_directorio_listar",
        "forja_directorio_listar",
        &[T::Texto],
        T::Int,
    ),
    // `std/aleatorio`: xorshift32 sembrable (misma secuencia que la VM).
    (
        "_aleatorio_semilla",
        "forja_aleatorio_semilla",
        &[T::Int],
        T::Nulo,
    ),
    (
        "_aleatorio_entero",
        "forja_aleatorio_entero",
        &[T::Int],
        T::Int,
    ),
    // `std/crypto`: bytes del CSPRNG del sistema en hexadecimal.
    ("_random_bytes", "forja_random_bytes", &[T::Int], T::Texto),
    ("_sha1", "forja_sha1", &[T::Texto], T::Texto),
    (
        "_constant_time_equal",
        "forja_constant_time_equal",
        &[T::Texto, T::Texto],
        T::Bool,
    ),
    // `std/crypto`: PBKDF2-HMAC-SHA256 y hash de contraseña en hex, y
    // ChaCha20-Poly1305 (cifrado || tag, como la VM).
    (
        "_pbkdf2",
        "forja_pbkdf2",
        &[T::Texto, T::Texto, T::Int, T::Int],
        T::Texto,
    ),
    (
        "_hash_password",
        "forja_hash_password",
        &[T::Texto],
        T::Texto,
    ),
    (
        "_verify_password",
        "forja_verify_password",
        &[T::Texto, T::Texto],
        T::Bool,
    ),
    (
        "_chacha20_poly1305_encrypt",
        "forja_chacha20_poly1305_encrypt",
        &[T::Texto, T::Texto, T::Texto, T::Texto],
        T::Texto,
    ),
    (
        "_chacha20_poly1305_decrypt",
        "forja_chacha20_poly1305_decrypt",
        &[T::Texto, T::Texto, T::Texto, T::Texto],
        T::Texto,
    ),
    // `std/csv`: arreglo de arreglos de texto, como el nativo de la VM (con
    // cabeceras, arreglo de arreglos de pares `[cabecera, valor]`).
    ("_csv_parsear", "forja_csv_parsear", &[T::Texto], T::Arreglo),
    (
        "_csv_parsear_con_cabeceras",
        "forja_csv_parsear_con_cabeceras",
        &[T::Texto],
        T::Arreglo,
    ),
    ("_csv_generar", "forja_csv_generar", &[T::Arreglo], T::Texto),
    // El primer parámetro es `Arreglo<Texto>`, pero el nativo también acepta el
    // texto ya unido: `como` deja pasar el puntero sin convertirlo.
    (
        "_csv_generar_con_cabeceras",
        "forja_csv_generar_con_cabeceras",
        &[T::Arreglo, T::Arreglo],
        T::Texto,
    ),
    // `std/atomicos`.
    (
        "_atomico_entero_nuevo",
        "forja_atomico_entero_nuevo",
        &[T::Int],
        T::Int,
    ),
    ("_atomico_cargar", "forja_atomico_cargar", &[T::Int], T::Int),
    (
        "_atomico_almacenar",
        "forja_atomico_almacenar",
        &[T::Int, T::Int],
        T::Nulo,
    ),
    (
        "_atomico_sumar",
        "forja_atomico_sumar",
        &[T::Int, T::Int],
        T::Int,
    ),
    (
        "_atomico_intercambiar",
        "forja_atomico_intercambiar",
        &[T::Int, T::Int],
        T::Int,
    ),
    (
        "_atomico_cas",
        "forja_atomico_cas",
        &[T::Int, T::Int, T::Int],
        T::Bool,
    ),
    (
        "_atomico_booleano_nuevo",
        "forja_atomico_booleano_nuevo",
        &[T::Int],
        T::Int,
    ),
    (
        "_atomico_booleano_cargar",
        "forja_atomico_booleano_cargar",
        &[T::Int],
        T::Bool,
    ),
    (
        "_atomico_booleano_almacenar",
        "forja_atomico_booleano_almacenar",
        &[T::Int, T::Int],
        T::Nulo,
    ),
    // `std/temporizador` y `std/perfilado`.
    ("_temporizador_dormir", "forja_esperar", &[T::Int], T::Nulo),
    (
        "_perfilado_iniciar",
        "forja_perfilado_iniciar",
        &[T::Texto],
        T::Nulo,
    ),
    // `std/toml`: mapa de mapas/arreglos/textos/números. Un booleano o un
    // decimal anidado viaja como i64 (ver el `shortcut` de `forja_toml_parsear`).
    ("_toml_parsear", "forja_toml_parsear", &[T::Texto], T::Mapa),
    ("_toml_generar", "forja_toml_generar", &[T::Mapa], T::Texto),
    // `std/xhb`: documento = mapas y arreglos de mapas de texto.
    ("_xhb_parsear", "forja_xhb_parsear", &[T::Texto], T::Mapa),
    (
        "_xhb_serializar",
        "forja_xhb_serializar",
        &[T::Mapa],
        T::Texto,
    ),
    // `std/compartido`: celdas globales bajo un mutex, handle = índice (entero).
    (
        "_compartido_nuevo",
        "forja_compartido_nuevo",
        &[T::Int],
        T::Int,
    ),
    (
        "_compartido_obtener",
        "forja_compartido_obtener",
        &[T::Int],
        T::Int,
    ),
    (
        "_compartido_fijar",
        "forja_compartido_fijar",
        &[T::Int, T::Int],
        T::Int,
    ),
    (
        "_compartido_sumar",
        "forja_compartido_sumar",
        &[T::Int, T::Int],
        T::Int,
    ),
    (
        "_compartido_texto_nuevo",
        "forja_compartido_texto_nuevo",
        &[T::Texto],
        T::Int,
    ),
    (
        "_compartido_texto_obtener",
        "forja_compartido_texto_obtener",
        &[T::Int],
        T::Texto,
    ),
    (
        "_compartido_texto_fijar",
        "forja_compartido_texto_fijar",
        &[T::Int, T::Texto],
        T::Texto,
    ),
    (
        "_compartido_mapa_nuevo",
        "forja_compartido_mapa_nuevo",
        &[],
        T::Int,
    ),
    (
        "_compartido_mapa_fijar",
        "forja_compartido_mapa_fijar",
        &[T::Int, T::Texto, T::Texto],
        T::Texto,
    ),
    (
        "_compartido_mapa_obtener",
        "forja_compartido_mapa_obtener",
        &[T::Int, T::Texto],
        T::Texto,
    ),
    (
        "_compartido_mapa_eliminar",
        "forja_compartido_mapa_eliminar",
        &[T::Int, T::Texto],
        T::Int,
    ),
    (
        "_compartido_mapa_largo",
        "forja_compartido_mapa_largo",
        &[T::Int],
        T::Int,
    ),
    (
        "_compartido_mapa_claves",
        "forja_compartido_mapa_claves",
        &[T::Int],
        T::Arreglo,
    ),
    (
        "_compartido_mapa_cas",
        "forja_compartido_mapa_cas",
        &[T::Int, T::Texto, T::Texto, T::Texto],
        T::Texto,
    ),
    // `std/sockets`: TCP cliente y UDP. El socket viaja como handle entero
    // (`forja_socket_*` lo valida); -1 y texto vacío donde la VM lanza error.
    (
        "_socket_tcp_conectar",
        "forja_socket_tcp_conectar",
        &[T::Texto, T::Int],
        T::Int,
    ),
    (
        "_socket_enviar",
        "forja_socket_enviar",
        &[T::Int, T::Texto],
        T::Int,
    ),
    (
        "_socket_enviar_b64",
        "forja_socket_enviar_b64",
        &[T::Int, T::Texto],
        T::Int,
    ),
    (
        "_socket_recibir",
        "forja_socket_recibir",
        &[T::Int, T::Int],
        T::Texto,
    ),
    (
        "_socket_tcp_escuchar",
        "forja_socket_tcp_escuchar",
        &[T::Int, T::Int],
        T::Int,
    ),
    ("_socket_aceptar", "forja_socket_aceptar", &[T::Int], T::Int),
    (
        "_socket_aceptar_timeout",
        "forja_socket_aceptar_timeout",
        &[T::Int, T::Int],
        T::Int,
    ),
    (
        "_senal_instalar_apagado",
        "forja_senal_instalar_apagado",
        &[],
        T::Nulo,
    ),
    ("_senal_apagado", "forja_senal_apagado", &[], T::Int),
    (
        "_tls_aceptar",
        "forja_tls_aceptar",
        &[T::Int, T::Texto, T::Texto],
        T::Bool,
    ),
    (
        "_tls_cliente_conectar",
        "forja_tls_cliente_conectar",
        &[T::Texto, T::Int, T::Texto, T::Texto, T::Texto],
        T::Int,
    ),
    (
        "_tls_enviar",
        "forja_tls_enviar",
        &[T::Int, T::Texto],
        T::Int,
    ),
    (
        "_tls_recibir",
        "forja_tls_recibir",
        &[T::Int, T::Int],
        T::Texto,
    ),
    ("_tls_cerrar", "forja_tls_cerrar", &[T::Int], T::Nulo),
    ("_tls_activo", "forja_tls_activo", &[T::Int], T::Bool),
    ("_socket_cerrar", "forja_socket_cerrar", &[T::Int], T::Nulo),
    // HTTP/2 + HPACK (`std/cliente_h2`, `std/servidor_h2`), ver `h2.c`.
    ("_h2_preface", "forja_h2_preface", &[], T::Texto),
    (
        "_h2_settings_default",
        "forja_h2_settings_default",
        &[],
        T::Texto,
    ),
    (
        "_h2_escribir_frame",
        "forja_h2_escribir_frame",
        &[T::Int, T::Int, T::Int, T::Int, T::Texto],
        T::Nulo,
    ),
    ("_h2_leer_frame", "forja_h2_leer_frame", &[T::Int], T::Texto),
    (
        "_hpack_codificar",
        "forja_hpack_codificar",
        &[T::Texto],
        T::Texto,
    ),
    (
        "_hpack_decodificar",
        "forja_hpack_decodificar",
        &[T::Texto],
        T::Texto,
    ),
    (
        "_hpack_codificar_socket",
        "forja_hpack_codificar_socket",
        &[T::Int, T::Texto],
        T::Texto,
    ),
    (
        "_hpack_decodificar_socket",
        "forja_hpack_decodificar_socket",
        &[T::Int, T::Texto],
        T::Texto,
    ),
    (
        "_h2_enviar_goaway",
        "forja_h2_enviar_goaway",
        &[T::Int, T::Int, T::Int],
        T::Nulo,
    ),
    (
        "_h2_enviar_rst_stream",
        "forja_h2_enviar_rst_stream",
        &[T::Int, T::Int, T::Int],
        T::Nulo,
    ),
    (
        "_h2_enviar_window_update",
        "forja_h2_enviar_window_update",
        &[T::Int, T::Int, T::Int],
        T::Nulo,
    ),
    (
        "_h2_enviar_ping",
        "forja_h2_enviar_ping",
        &[T::Int, T::Texto],
        T::Nulo,
    ),
    (
        "_h2_enviar_bytes_raw",
        "forja_h2_enviar_bytes_raw",
        &[T::Int, T::Texto],
        T::Nulo,
    ),
    (
        "_h2_negociar_h2c",
        "forja_h2_negociar_h2c",
        &[T::Int, T::Texto],
        T::Bool,
    ),
    (
        "_h2_b64_unir",
        "forja_h2_b64_unir",
        &[T::Texto, T::Texto],
        T::Texto,
    ),
    (
        "_h2_b64_trozo",
        "forja_h2_b64_trozo",
        &[T::Texto, T::Int, T::Int],
        T::Texto,
    ),
    (
        "_h2_ventana_incremento",
        "forja_h2_ventana_incremento",
        &[T::Texto],
        T::Int,
    ),
    ("_socket_activo", "forja_socket_activo", &[T::Int], T::Bool),
    (
        "_socket_fijar_timeout",
        "forja_socket_fijar_timeout",
        &[T::Int, T::Int],
        T::Nulo,
    ),
    (
        "_socket_direccion_local",
        "forja_socket_direccion_local",
        &[T::Int],
        T::Texto,
    ),
    (
        "_socket_direccion_remota",
        "forja_socket_direccion_remota",
        &[T::Int],
        T::Texto,
    ),
    (
        "_socket_udp_escuchar",
        "forja_socket_udp_escuchar",
        &[T::Int],
        T::Int,
    ),
    (
        "_socket_udp_enviar",
        "forja_socket_udp_enviar",
        &[T::Int, T::Texto, T::Texto, T::Int],
        T::Int,
    ),
    (
        "_socket_udp_recibir",
        "forja_socket_udp_recibir",
        &[T::Int, T::Int],
        T::Texto,
    ),
    // `std/cliente_http`: la VM arma/parsea el mapa textual "clave|valor|…" en
    // `native_registry/web.rs`; acb el mismo formato.
    (
        "_http_crear_solicitud_raw",
        "forja_http_crear_solicitud_raw",
        &[T::Texto, T::Texto, T::Texto, T::Texto],
        T::Texto,
    ),
    (
        "_http_parsear_respuesta",
        "forja_http_parsear_respuesta",
        &[T::Texto],
        T::Texto,
    ),
    (
        "_http_parsear_cabeceras",
        "forja_http_parsear_cabeceras",
        &[T::Texto],
        T::Texto,
    ),
    (
        "_http_parsear_solicitud",
        "forja_http_parsear_solicitud",
        &[T::Texto],
        T::Texto,
    ),
    (
        "_http_texto_status",
        "forja_http_texto_status",
        &[T::Int],
        T::Texto,
    ),
    ("_http_fecha_texto", "forja_http_fecha_texto", &[], T::Texto),
    (
        "_http_crear_respuesta_raw",
        "forja_http_crear_respuesta_raw",
        &[T::Int, T::Texto, T::Texto],
        T::Texto,
    ),
];

/// Primitivas que devuelven un objeto de Forja (o un arreglo de objetos).
/// nombre nativo → (función C, clase, ¿arreglo?, tipos de los argumentos).
/// `runtime.c` arma el objeto con el layout de la clase —palabra 0 = tag— y por
/// eso recibe el tag de la clase como **último** argumento.
const NATIVAS_OBJETO: &[(&str, &str, &str, bool, &[T])] = &[
    (
        "_temporizador_nuevo",
        "forja_temporizador_nuevo",
        "Timer",
        false,
        &[T::Int],
    ),
    (
        "_proceso_ejecutar",
        "forja_proceso_ejecutar",
        "SalidaProceso",
        false,
        &[T::Texto, T::Texto, T::Texto],
    ),
    (
        "_perfilado_detener",
        "forja_perfilado_detener",
        "ReportePerfilado",
        false,
        &[T::Texto],
    ),
    (
        "_perfilado_reportes",
        "forja_perfilado_reportes",
        "ReportePerfilado",
        true,
        &[],
    ),
];

impl Lowering {
    pub(super) fn identificador(&mut self, nombre: &str) -> Result<V, String> {
        if let Some(v) = self.vars.get(nombre) {
            let slot = v.slot.clone();
            let t = v.t.clone();
            if slot.starts_with('@') {
                return Ok(self.cargar(&slot, &t));
            }
            return Ok(self.cargar(&slot, &t));
        }
        // Variante sin payload (`Rojo`): se construye el enum en el acto.
        if self.variantes.contains_key(nombre) {
            return self.construir_variante(nombre, &[]);
        }
        if self.firmas.contains_key(nombre) || self.externas.contains_key(nombre) {
            return Ok(V::Funcion(format!("@{}", nombre)));
        }
        Err(format!(
            "identificador `{nombre}` sin declaración en esta ruta nativa"
        ))
    }

    pub(super) fn expr(&mut self, e: &Expresion) -> Result<V, String> {
        match e {
            Expresion::LiteralNumero(n) => Ok(V::Int(n.to_string())),
            Expresion::LiteralDecimal(d) => Ok(V::Dec(lit_double(*d))),
            Expresion::LiteralBooleano(b) => Ok(V::Bool(if *b { "1" } else { "0" }.to_string())),
            Expresion::LiteralNulo => Ok(V::Nulo),
            Expresion::LiteralTexto(s) => {
                let g = self.texto_constante(s);
                let r = self.r();
                self.linea(&format!(
                    "{} = getelementptr inbounds [{} x i8], ptr {}, i64 0, i64 0",
                    r,
                    s.len() + 1,
                    g
                ));
                Ok(V::Texto(r))
            }
            // `Exacto` está habilitado en la ruta nativa: literales, + - * / %,
            // comparaciones, `a_texto`, `escribir`, `y`/`o` y división con la
            // misma escala y redondeo que la VM.
            Expresion::LiteralExacto(coef, escala) => {
                let (alto, bajo) = ((*coef >> 64) as i64, *coef as i64);
                let r = self.r();
                self.linea(&format!(
                    "{} = call ptr @forja_exacto_nuevo(i64 {}, i64 {}, i64 {})",
                    r, alto, bajo, escala
                ));
                Ok(V::Exacto(r))
            }
            Expresion::Identificador { nombre, .. } => self.identificador(nombre),
            Expresion::Grupo(g) => self.expr(g),
            Expresion::Binaria {
                izquierda,
                operador,
                derecha,
            } => self.binaria(izquierda, operador, derecha),
            Expresion::Unaria { operador, expr } => match operador {
                OperadorUnario::Negar => {
                    let v = self.expr(expr)?;
                    match v {
                        V::Exacto(r) => {
                            // -e = 0 - e
                            let cero = self.r();
                            self.linea(&format!(
                                "{} = call ptr @forja_exacto_desde_entero(i64 0)",
                                cero
                            ));
                            let res = self.r();
                            self.linea(&format!(
                                "{} = call ptr @forja_exacto_restar(ptr {}, ptr {})",
                                res, cero, r
                            ));
                            Ok(V::Exacto(res))
                        }
                        V::Dec(r) => {
                            let d = self.r();
                            self.linea(&format!("{} = fneg double {}", d, r));
                            Ok(V::Dec(d))
                        }
                        other => {
                            let r = self.como(&other, T::Int);
                            let d = self.r();
                            self.linea(&format!("{} = sub i64 0, {}", d, r));
                            Ok(V::Int(d))
                        }
                    }
                }
                OperadorUnario::No => {
                    let v = self.expr(expr)?;
                    let c = self.cond(&v);
                    let r = self.r();
                    self.linea(&format!("{} = xor i1 {}, true", r, c));
                    let z = self.r();
                    self.linea(&format!("{} = zext i1 {} to i64", z, r));
                    Ok(V::Bool(z))
                }
            },
            Expresion::Ternario {
                condicion,
                si_verdadero,
                si_falso,
            } => {
                let c = self.expr(condicion)?;
                let c = self.cond(&c);
                let vb = self.bloque("ternario.si");
                let fb = self.bloque("ternario.no");
                let fin = self.bloque("ternario.fin");
                self.linea(&format!("br i1 {}, label %{}, label %{}", c, vb, fb));
                self.etiqueta(&vb);
                let a = self.expr(si_verdadero)?;
                let a_r = a.r().to_string();
                let a_t = a.t();
                let hasta_a = !self.termina;
                if hasta_a {
                    self.linea(&format!("br label %{}", fin));
                }
                self.etiqueta(&fb);
                let b = self.expr(si_falso)?;
                let b_r = b.r().to_string();
                let hasta_b = !self.termina;
                if hasta_b {
                    self.linea(&format!("br label %{}", fin));
                }
                self.etiqueta(&fin);
                // Si los tipos difieren, se unifican a texto (concatena nada) o a entero.
                if a_t != b.t() {
                    let x = self.como(&a, T::Texto);
                    let y = self.como(&b, T::Texto);
                    let _ = (x, y);
                    let r = self.r();
                    self.linea(&format!(
                        "{} = phi ptr [{}, %{}], [{}, %{}]",
                        r, a_r, vb, b_r, fb
                    ));
                    Ok(V::Texto(r))
                } else {
                    let r = self.r();
                    let ty = a_t.llvm().to_llvm_ir();
                    self.linea(&format!(
                        "{} = phi {} [{}, %{}], [{}, %{}]",
                        r, ty, a_r, vb, b_r, fb
                    ));
                    match a_t {
                        T::Bool => Ok(V::Bool(r)),
                        T::Dec => Ok(V::Dec(r)),
                        T::Texto => Ok(V::Texto(r)),
                        T::Arreglo => Ok(V::Arreglo(r)),
                        T::Mapa => Ok(V::Mapa(r)),
                        T::Exacto => Ok(V::Exacto(r)),
                        T::Enum(c) => Ok(V::Enum(r, c)),
                        T::Canal => Ok(V::Canal(r)),
                        T::Closure => Ok(V::Closure(r)),
                        T::Clase(c) => Ok(V::Clase(r, c)),
                        T::Funcion => Ok(V::Funcion(r)),
                        T::Nulo => Ok(V::Nulo),
                        T::Int => Ok(V::Int(r)),
                    }
                }
            }
            Expresion::LlamadaFuncion { nombre, argumentos } => self.llamada(nombre, argumentos),
            Expresion::LlamadaMetodo {
                objeto,
                metodo,
                argumentos,
            } => self.llamada_metodo(objeto, metodo, argumentos),
            // Llamada a un valor guardado (`m["k"](args)`): el backend nativo
            // sólo llama por nombre.
            // `modulo.fn(x)` / `obj.metodo(x)`: el parser lo entrega como
            // `Invocar` sobre un `AccesoMiembro` (no como `LlamadaMetodo`), así
            // que acá se resuelve igual: módulo (función plana, sin receptor) o
            // método real.
            Expresion::Invocar {
                destinatario,
                argumentos,
            } => {
                if let Expresion::AccesoMiembro { objeto, miembro } = destinatario.as_ref() {
                    let es_modulo = match objeto.as_ref() {
                        Expresion::Identificador { nombre, .. } => {
                            !self.vars.contains_key(nombre)
                                && !self.firmas.contains_key(nombre)
                                && !self.clases.contains_key(nombre)
                                && !self.variantes.contains_key(nombre)
                        }
                        _ => false,
                    };
                    if es_modulo && (self.firmas.contains_key(miembro) || es_builtin(miembro)) {
                        return self.llamada(miembro, argumentos);
                    }
                    return self.llamada_metodo(objeto, miembro, argumentos);
                }
                // `m["k"](args)`: el índice devuelve los bits guardados en el
                // mapa; si son una closure `{fn, env, magia}`, se llama como
                // en la VM. Sin firma conocida se asume `i64(i64, …)`.
                if matches!(destinatario.as_ref(), Expresion::Index { .. }) {
                    let v = self.expr(destinatario)?;
                    let raw = self.como_slot(&v);
                    let callee = self.r();
                    self.linea(&format!("{} = inttoptr i64 {} to ptr", callee, raw));
                    let mut lista = Vec::new();
                    for a in argumentos {
                        let av = self.expr(a)?;
                        let x = self.como(&av, T::Int);
                        lista.push(format!("i64 {}", x));
                    }
                    let es = self.r();
                    self.linea(&format!(
                        "{} = call i64 @forja_es_closure(ptr {})",
                        es, callee
                    ));
                    let cond = self.r();
                    self.linea(&format!("{} = icmp ne i64 {}, 0", cond, es));
                    let cl = self.bloque("closure.dinamica");
                    let fno = self.bloque("closure.funcion");
                    let fin = self.bloque("closure.fin");
                    self.linea(&format!("br i1 {}, label %{}, label %{}", cond, cl, fno));
                    self.etiqueta(&cl);
                    let pfn = self.r();
                    self.linea(&format!(
                        "{} = getelementptr inbounds [2 x ptr], ptr {}, i64 0, i64 0",
                        pfn, callee
                    ));
                    let fp = self.r();
                    self.linea(&format!("{} = load ptr, ptr {}", fp, pfn));
                    let pen = self.r();
                    self.linea(&format!(
                        "{} = getelementptr inbounds [2 x ptr], ptr {}, i64 0, i64 1",
                        pen, callee
                    ));
                    let eprev = self.r();
                    self.linea(&format!("{} = load ptr, ptr {}", eprev, pen));
                    let lista_cl = if lista.is_empty() {
                        format!("ptr {}", eprev)
                    } else {
                        format!("ptr {}, {}", eprev, lista.join(", "))
                    };
                    let rc = self.r();
                    self.linea(&format!("{} = call i64 {}({})", rc, fp, lista_cl));
                    self.linea(&format!("br label %{}", fin));
                    self.etiqueta(&fno);
                    let rf = self.r();
                    self.linea(&format!(
                        "{} = call i64 {}({})",
                        rf,
                        callee,
                        lista.join(", ")
                    ));
                    self.linea(&format!("br label %{}", fin));
                    self.etiqueta(&fin);
                    let r = self.r();
                    self.linea(&format!(
                        "{} = phi i64 [ {}, %{} ], [ {}, %{} ]",
                        r, rc, cl, rf, fno
                    ));
                    return Ok(V::Int(r));
                }
                Err("llamada a un valor guardado no soportada en el backend nativo".to_string())
            }
            Expresion::AccesoMiembro { objeto, miembro } => {
                // `r.valor` / `r.error` sobre un `Resultado` guardado en una variable:
                // la VM los resuelve por el valor del momento (`nulo` si la variante no
                // es esa). El tipo del payload sale de la firma de la función.
                if matches!(miembro.as_str(), "valor" | "error") {
                    if let Expresion::Identificador {
                        nombre: variable, ..
                    } = objeto.as_ref()
                    {
                        if let Some((t_correcto, t_err)) = self.resultado_var.get(variable).cloned()
                        {
                            let (t, caso) = if miembro == "valor" {
                                (t_correcto, "Ok")
                            } else {
                                (t_err, "Error")
                            };
                            let esperado = self
                                .variantes
                                .get(caso)
                                .map(|v| v.1)
                                .unwrap_or(if miembro == "valor" { 0 } else { 1 });
                            let valor = self.expr(objeto)?;
                            let p = self.como(&valor, T::Enum("Resultado".to_string()));
                            let pt = self.r();
                            self.linea(&format!(
                                "{} = getelementptr inbounds %Enum.Resultado, ptr {}, i32 0, i32 0",
                                pt, p
                            ));
                            let tag = self.r();
                            self.linea(&format!("{} = load i64, ptr {}", tag, pt));
                            let pp = self.r();
                            self.linea(&format!(
                                "{} = getelementptr inbounds %Enum.Resultado, ptr {}, i32 0, i32 1",
                                pp, p
                            ));
                            let payload = self.r();
                            self.linea(&format!("{} = load i64, ptr {}", payload, pp));
                            let es = self.r();
                            self.linea(&format!("{} = icmp eq i64 {}, {}", es, tag, esperado));
                            let sel = self.r();
                            self.linea(&format!(
                                "{} = select i1 {}, i64 {}, i64 0",
                                sel, es, payload
                            ));
                            return Ok(self.desde_slot(&sel, &t));
                        }
                    }
                }
                // `mapa.campo` es azúcar de `mapa["campo"]` (la VM lo trata así).
                if self.tipo_estatico(objeto) == T::Mapa {
                    let indice = Expresion::LiteralTexto(miembro.clone());
                    return self.expr(&Expresion::Index {
                        objeto: objeto.clone(),
                        indice: Box::new(indice),
                    });
                }
                match self.expr(objeto)? {
                    V::Clase(obj, clase) => self.campo_obtener(&obj, &clase, miembro),
                    V::Mapa(m) => {
                        let ks = self.texto_constante(miembro);
                        let r = self.r();
                        self.linea(&format!(
                            "{} = call i64 @forja_mapa_obtener_texto(ptr {}, ptr {})",
                            r, m, ks
                        ));
                        Ok(V::Int(r))
                    }
                    otro => self.despacho_campo_obtener(&otro, miembro),
                }
            }
            Expresion::Instanciacion { clase, argumentos } => self.instanciar(clase, argumentos),
            Expresion::Arreglo(items) => {
                let n = items.len().to_string();
                // tag: 1 si los elementos son texto (para `escribir`), 0 si no.
                let con_texto = items.iter().any(|e| self.tipo_estatico(e) == T::Texto);
                // Arreglo heterogéneo (`[1, "tres", verdadero, nulo]`): cada
                // casilla viaja con su tag (ver `como_casilla`/`tag_casilla`), así
                // que se puede guardar mezclado. El `tipo` del arreglo queda en 0
                // (casillas crudas) y la variable se marca incierta para que las
                // lecturas vayan por `forja_indice_dinamico`.
                let heterogeneo =
                    con_texto && items.iter().any(|e| self.tipo_estatico(e) != T::Texto);
                let tag = if con_texto && !heterogeneo { "1" } else { "0" };
                let decimales = items.iter().any(|e| self.tipo_estatico(e) == T::Dec);
                let r = self.r();
                self.linea(&format!(
                    "{} = call ptr @forja_arreglo_nuevo(i64 {}, i64 {})",
                    r, n, tag
                ));
                for (i, item) in items.iter().enumerate() {
                    let v = self.expr(item)?;
                    let x = self.como_casilla(&v, decimales);
                    let tag = tag_casilla(&v, decimales);
                    self.linea(&format!(
                        "  call void @forja_arreglo_fijar(ptr {}, i64 {}, i64 {}, i64 {})",
                        r, i, x, tag
                    ));
                }
                Ok(V::Arreglo(r))
            }
            Expresion::Index { objeto, indice } => {
                // `obj["clave"]` con `obj` tipado Texto por la firma: el valor
                // real puede ser un mapa (el payload de `Ok(...)` de
                // `json.parsear`, que declara `Resultado<Texto, ErrorJSON>`). Un
                // índice de texto no existe en un texto, así que decide el tag.
                if self.tipo_estatico(objeto) == T::Texto && self.tipo_estatico(indice) == T::Texto
                {
                    let txt = self.expr(objeto)?;
                    let p = self.como_slot(&txt);
                    let ptr = self.r();
                    self.linea(&format!("{} = inttoptr i64 {} to ptr", ptr, p));
                    let kv = self.expr(indice)?;
                    let k = self.como_slot(&kv);
                    let r = self.r();
                    self.linea(&format!(
                        "{} = call i64 @forja_indice_dinamico(ptr {}, i64 {})",
                        r, ptr, k
                    ));
                    return Ok(self.casilla_a_valor(&r, objeto));
                }
                if self.tipo_estatico(objeto) == T::Texto {
                    // `s[i]`: un texto de un carácter (nulo si se pasa).
                    let txt = self.expr(objeto)?;
                    let s = self.como(&txt, T::Texto);
                    let iv = self.expr(indice)?;
                    let i = self.como(&iv, T::Int);
                    let r = self.r();
                    self.linea(&format!(
                        "{} = call ptr @forja_texto_indice(ptr {}, i64 {})",
                        r, s, i
                    ));
                    return Ok(V::Texto(r));
                }
                let arr = self.expr(objeto)?;
                if arr.t() == T::Mapa {
                    let m = self.como(&arr, T::Mapa);
                    let kv = self.expr(indice)?;
                    let r = self.r();
                    if kv.t() == T::Texto {
                        let ks = self.como(&kv, T::Texto);
                        self.linea(&format!(
                            "{} = call i64 @forja_mapa_obtener_texto(ptr {}, ptr {})",
                            r, m, ks
                        ));
                    } else {
                        // Los bits tal cual: la clave puede ser un Texto que
                        // llegó por un slot Entero (el runtime decide por tag).
                        let ki = self.como_slot(&kv);
                        self.linea(&format!(
                            "{} = call i64 @forja_mapa_obtener_dinamico(ptr {}, i64 {})",
                            r, m, ki
                        ));
                    }
                    return Ok(V::Int(r));
                }
                let a = self.como(&arr, T::Arreglo);
                let iv = self.expr(indice)?;
                // La clave viaja con sus bits: puede ser un Texto que llega por
                // un slot sin tipo (`datos["clave"]` sobre un mapa que devolvió
                // un nativo).
                let i = self.como_slot(&iv);
                if self.incierto(objeto) || !matches!(arr.t(), T::Arreglo) {
                    // Sin tipo estático (un campo, o el payload de un `Ok`): el
                    // runtime decide con el registro de tags. Antes se leía como
                    // `ForjaArreglo` y un mapa reventaba al desreferenciar.
                    let r = self.r();
                    self.linea(&format!(
                        "{} = call i64 @forja_indice_dinamico(ptr {}, i64 {})",
                        r, a, i
                    ));
                    return Ok(self.casilla_a_valor(&r, objeto));
                }
                let demostrado = match (objeto.as_ref(), indice.as_ref()) {
                    (
                        Expresion::Identificador { nombre: arr, .. },
                        Expresion::Identificador { nombre: var, .. },
                    ) => self.sin_chequeo.contains(&(var.clone(), arr.clone())),
                    _ => false,
                };
                if self.sin_rangos || demostrado {
                    // FORJA_SIN_RANGOS=1: sin chequeo de rango (UB si se pasa,
                    // equivalente a `get_unchecked`). Permite vectorizar al -O3.
                    let datos = self.r();
                    self.linea(&format!(
                        "{} = getelementptr inbounds %ForjaArreglo, ptr {}, i32 0, i32 3",
                        datos, a
                    ));
                    let base = self.r();
                    self.linea(&format!("{} = load ptr, ptr {}", base, datos));
                    let p = self.r();
                    self.linea(&format!(
                        "{} = getelementptr inbounds i64, ptr {}, i64 {}",
                        p, base, i
                    ));
                    let v = self.r();
                    self.linea(&format!("{} = load i64, ptr {}", v, p));
                    return Ok(self.casilla_a_valor(&v, objeto));
                }
                // Acceso directo sin rama: un solo `icmp ult` (cubre negativos)
                // y `select` de índice/resultado. Fuera de rango la VM devuelve
                // `nulo` (0); el `select` evita el bloque/PHI que impedía
                // mantener la longitud y el puntero `datos` en registros.
                let longitud = self.r();
                self.linea(&format!("{} = load i64, ptr {}", longitud, a));
                let okc = self.r();
                self.linea(&format!("{} = icmp ult i64 {}, {}", okc, i, longitud));
                let idx_seguro = self.r();
                self.linea(&format!(
                    "{} = select i1 {}, i64 {}, i64 0",
                    idx_seguro, okc, i
                ));
                let datos = self.r();
                self.linea(&format!(
                    "{} = getelementptr inbounds %ForjaArreglo, ptr {}, i32 0, i32 3",
                    datos, a
                ));
                let base = self.r();
                self.linea(&format!("{} = load ptr, ptr {}", base, datos));
                let p = self.r();
                self.linea(&format!(
                    "{} = getelementptr inbounds i64, ptr {}, i64 {}",
                    p, base, idx_seguro
                ));
                let v = self.r();
                self.linea(&format!("{} = load i64, ptr {}", v, p));
                let resultado = self.r();
                self.linea(&format!(
                    "{} = select i1 {}, i64 {}, i64 0",
                    resultado, okc, v
                ));
                Ok(self.casilla_a_valor(&resultado, objeto))
            }
            Expresion::Asignacion { variable, valor } => {
                let v = self.expr(valor)?;
                let (slot, t) = match self.vars.get(variable) {
                    Some(var) => (var.slot.clone(), var.t.clone()),
                    None => {
                        return Err(format!("asignación a `{variable}` no declarada"));
                    }
                };
                self.guardar(&slot, v.clone(), &t);
                Ok(v)
            }
            Expresion::AsignacionCampo {
                objeto,
                campo,
                valor,
            } => {
                let receptor = self.expr(objeto)?;
                let v = self.expr(valor)?;
                self.fijar_campo(&receptor, campo, &v)?;
                Ok(v)
            }
            Expresion::ArregloFijar { array, valor } => {
                // El parser entrega `arr[i] = v` como `ArregloFijar` sobre el
                // `Index` completo: hay que escribir en `i`, no leer `arr[i]`.
                let (objeto, indice) = match array.as_ref() {
                    Expresion::Index { objeto, indice } => (objeto.as_ref(), indice.as_ref()),
                    _ => return Err("asignación a un índice con receptor no soportado".into()),
                };
                let arr = self.expr(objeto)?;
                let es_mapa = self.tipo_estatico(objeto) == T::Mapa;
                // Sin tipo estático de contenedor (`c[k] = v` con `c` sin
                // anotar): lo resuelve el runtime por el tag.
                let dudoso = !es_mapa && self.tipo_estatico(objeto) != T::Arreglo;
                let a = if es_mapa {
                    self.como(&arr, T::Mapa)
                } else {
                    self.como(&arr, T::Arreglo)
                };
                let iv = self.expr(indice)?;
                let v = self.expr(valor)?;
                if es_mapa {
                    let x = self.como_casilla(&v, v.t() == T::Dec);
                    let tag = tag_de_casilla(&v);
                    let m = a;
                    if iv.t() == T::Texto {
                        let ks = self.como(&iv, T::Texto);
                        self.linea(&format!(
                            "call void @forja_mapa_fijar_texto(ptr {}, ptr {}, i64 {}, i64 {})",
                            m, ks, x, tag
                        ));
                    } else {
                        let ki = self.como_slot(&iv);
                        self.linea(&format!(
                            "call void @forja_mapa_fijar_dinamico(ptr {}, i64 {}, i64 {}, i64 {})",
                            m, ki, x, tag
                        ));
                    }
                } else if dudoso {
                    let i = self.como_slot(&iv);
                    let x = self.como_casilla(&v, v.t() == T::Dec);
                    let tag = tag_de_casilla(&v);
                    self.linea(&format!(
                        "call void @forja_contenedor_fijar(ptr {}, i64 {}, i64 {}, i64 {})",
                        a, i, x, tag
                    ));
                } else {
                    let i = self.como(&iv, T::Int);
                    self.marcar_arreglo_texto(objeto, &a, valor);
                    self.marcar_arreglo_arreglo(objeto, valor);
                    let dec = self.arreglo_de_dec(objeto);
                    let x = self.como_casilla(&v, dec);
                    let tag = tag_casilla(&v, dec);
                    self.linea(&format!(
                        "call void @forja_arreglo_fijar(ptr {}, i64 {}, i64 {}, i64 {})",
                        a, i, x, tag
                    ));
                }
                Ok(v)
            }
            Expresion::AsignacionCompuesta {
                objetivo,
                operador,
                valor,
            } => {
                // `x += 1` → x = x + 1 (el objetivo se evalúa dos veces; es una
                // simplificación aceptada mientras no haya efectos secundarios).
                let actual = self.expr(objetivo)?;
                let nuevo = self.binaria_valores(actual, operador, valor)?;
                match objetivo.as_ref() {
                    Expresion::Identificador { nombre, .. } => {
                        let (slot, t) = match self.vars.get(nombre) {
                            Some(var) => (var.slot.clone(), var.t.clone()),
                            None => return Err(format!("`{nombre}` no declarada")),
                        };
                        self.guardar(&slot, nuevo.clone(), &t);
                    }
                    Expresion::AccesoMiembro { objeto, miembro } => {
                        let receptor = self.expr(objeto)?;
                        self.fijar_campo(&receptor, miembro, &nuevo)?;
                    }
                    _ => return Err("asignación compuesta sobre un objetivo no soportado".into()),
                }
                Ok(nuevo)
            }
            Expresion::Ok(v) => {
                let val = self.expr(v)?;
                self.construir_variante_con("Ok", &[val])
            }
            Expresion::Error(v) => {
                let val = self.expr(v)?;
                self.construir_variante_con("Error", &[val])
            }
            Expresion::Algo(v) => {
                let val = self.expr(v)?;
                self.construir_variante_con("Algo", &[val])
            }
            Expresion::Nada | Expresion::Ninguno => self.construir_variante("Ninguno", &[]),
            Expresion::Referencia { expr, .. } => self.expr(expr),
            Expresion::Mapa(pares) => {
                let m = self.r();
                self.linea(&format!("{} = call ptr @forja_mapa_nuevo()", m));
                for (k, v) in pares {
                    let kv = self.expr(k)?;
                    let vv = self.expr(v)?;
                    // El valor se guarda como i64 con su tag: un Texto viaja como
                    // puntero (antes se convertía con `a_entero` y daba 0).
                    let tag = tag_de_casilla(&vv);
                    let x = self.como_casilla(&vv, vv.t() == T::Dec);
                    if kv.t() == T::Texto {
                        let ks = self.como(&kv, T::Texto);
                        self.linea(&format!(
                            "call void @forja_mapa_fijar_texto(ptr {}, ptr {}, i64 {}, i64 {})",
                            m, ks, x, tag
                        ));
                    } else {
                        let ki = self.como_slot(&kv);
                        self.linea(&format!(
                            "call void @forja_mapa_fijar_dinamico(ptr {}, i64 {}, i64 {}, i64 {})",
                            m, ki, x, tag
                        ));
                    }
                }
                Ok(V::Mapa(m))
            }
            Expresion::Closure { parametros, cuerpo } => self.crear_closure(parametros, cuerpo),
            Expresion::Hilo { cuerpo } => self.lanzar_hilo(cuerpo),
            Expresion::CanalNuevo(_) => {
                let r = self.r();
                self.linea(&format!("{} = call ptr @forja_canal_nuevo()", r));
                Ok(V::Canal(r))
            }
            Expresion::Coincidir { expr, brazos } => self.coincidir(expr, brazos),
            Expresion::Seleccionar { brazos } => self.seleccionar(brazos),
            Expresion::Try(expr) => {
                let v = self.expr(expr)?;
                let (obj, en) = match v {
                    V::Enum(r, e) => (r, e),
                    otro => {
                        return Err(format!(
                            "`?` espera un `Resultado`/`Opcion`, no un {}",
                            otro.t().nombre()
                        ))
                    }
                };
                // Un `Resultado`/`Opcion` guardado en una casilla sin anotar
                // puede ser nulo (`variable x = nulo`): no se desreferencia, se
                // trata como el caso de error y se propaga (la VM hace lo mismo
                // con `coincidir`, que es lo que desazucara `?`).
                let err_bb = self.bloque("try.error");
                let bloque_correcto = self.bloque("try.ok");
                let con_tag = self.bloque("try.tag");
                let es_nulo = self.r();
                self.linea(&format!("{} = icmp eq ptr {}, null", es_nulo, obj));
                self.linea(&format!(
                    "br i1 {}, label %{}, label %{}",
                    es_nulo, err_bb, con_tag
                ));
                self.etiqueta(&con_tag);
                let ptag = self.r();
                self.linea(&format!(
                    "{} = getelementptr inbounds %Enum.{}, ptr {}, i32 0, i32 0",
                    ptag, en, obj
                ));
                let tag = self.r();
                self.linea(&format!("{} = load i64, ptr {}", tag, ptag));
                // Error = 1 en Resultado/Opcion; si vino Error, se propaga tal cual.
                let es_error = self.r();
                self.linea(&format!("{} = icmp ne i64 {}, 0", es_error, tag));
                self.linea(&format!(
                    "br i1 {}, label %{}, label %{}",
                    es_error, err_bb, bloque_correcto
                ));
                self.etiqueta(&err_bb);
                if matches!(self.ret_actual, T::Nulo) {
                    self.linea("ret void");
                } else {
                    self.linea(&format!(
                        "ret {} {}",
                        self.ret_actual.llvm().to_llvm_ir(),
                        obj
                    ));
                }
                self.etiqueta(&bloque_correcto);
                let pp = self.r();
                self.linea(&format!(
                    "{} = getelementptr inbounds %Enum.{}, ptr {}, i32 0, i32 1",
                    pp, en, obj
                ));
                let payload = self.r();
                self.linea(&format!("{} = load i64, ptr {}", payload, pp));
                // El payload viaja como i64; los contextos de texto lo convierten.
                Ok(V::Int(payload))
            }
            Expresion::Si { .. } => {
                Err("`si` usado como expresión de UI no tiene sentido fuera de la GUI".into())
            }
            // `resultado` también es un nombre de variable común cuando no hay
            // postcondiciones: si está declarada, se usa como identificador.
            Expresion::Resultado => {
                if self.vars.contains_key("resultado") {
                    self.identificador("resultado")
                } else {
                    Err("`resultado` sólo existe dentro de una postcondición (`asegura`)".into())
                }
            }
            // `anterior(expr)`: el valor que la expresión tenía al entrar al
            // cuerpo. Los snapshots los toma `tomar_anteriores` al principio;
            // acá sólo se lee el que corresponde a esta expresión.
            Expresion::Anterior(inner) => {
                let clave = format!("{inner:?}");
                match self.anteriores.get(&clave).cloned() {
                    Some((slot, t)) => Ok(self.cargar(&slot, &t)),
                    None => Err(format!(
                        "`anterior({inner:?})` no se pudo capturar al entrar al cuerpo"
                    )),
                }
            }
        }
    }

    // ── binarias ─────────────────────────────────────────────────────────

    pub(super) fn binaria(
        &mut self,
        izquierda: &Expresion,
        operador: &Operador,
        derecha: &Expresion,
    ) -> Result<V, String> {
        // `y`/`o` con cortocircuito: el lado derecho no se evalúa si el izquierdo
        // ya decide (evita `x == nulo || x.campo > 0` sobre nulo). El caso con
        // `Exacto` conserva su regla propia de más abajo.
        if matches!(operador, Operador::Y | Operador::O)
            && self.tipo_estatico(izquierda) != T::Exacto
            && self.tipo_estatico(derecha) != T::Exacto
        {
            // Slot dominante en vez de phi: el lado derecho puede tener su
            // propio control de flujo (despacho dinamico, llamadas, etc.).
            let slot = self.alloca(&T::Bool, "logico.res");
            let a = self.expr(izquierda)?;
            let cond_a = self.cond(&a);
            let es_y = matches!(operador, Operador::Y);
            let b_der = self.bloque("logico.der");
            let b_corto = self.bloque("logico.corto");
            let b_fin = self.bloque("logico.fin");
            if es_y {
                self.linea(&format!(
                    "br i1 {}, label %{}, label %{}",
                    cond_a, b_der, b_corto
                ));
            } else {
                self.linea(&format!(
                    "br i1 {}, label %{}, label %{}",
                    cond_a, b_corto, b_der
                ));
            }
            self.etiqueta(&b_der);
            let b = self.expr(derecha)?;
            let cond_b = self.cond(&b);
            self.linea(&format!("store i1 {}, ptr {}", cond_b, slot));
            self.linea(&format!("br label %{}", b_fin));
            self.etiqueta(&b_corto);
            let corto = if es_y { "false" } else { "true" };
            self.linea(&format!("store i1 {}, ptr {}", corto, slot));
            self.linea(&format!("br label %{}", b_fin));
            self.etiqueta(&b_fin);
            let v = self.r();
            self.linea(&format!("{} = load i1, ptr {}", v, slot));
            let z = self.r();
            self.linea(&format!("{} = zext i1 {} to i64", z, v));
            return Ok(V::Bool(z));
        }
        // `x == nulo`: el 0 de un número no es nulo (la VM da falso). Sólo los
        // punteros nulos (o el centinela de un slot sin tipo) cuentan.
        if matches!(operador, Operador::IgualIgual | Operador::Diferente) {
            let es_nulo = |e: &Expresion| matches!(e, Expresion::LiteralNulo);
            if es_nulo(izquierda) || es_nulo(derecha) {
                let otra = if es_nulo(izquierda) {
                    derecha
                } else {
                    izquierda
                };
                let v = self.expr(otra)?;
                let bits = self.como_slot(&v);
                // El 0 es a la vez el entero 0 y el puntero nulo (una casilla de
                // mapa sin clave, `leer()` en EOF): se aceptan los dos, más el
                // centinela de un slot sin tipo. Ser estricto rompía
                // `grupo = res[clave]` + `grupo == nulo` (732, 141).
                let puntero = matches!(
                    v.t(),
                    T::Texto
                        | T::Arreglo
                        | T::Mapa
                        | T::Clase(_)
                        | T::Enum(_)
                        | T::Closure
                        | T::Canal
                        | T::Funcion
                        | T::Int
                );
                // `nulo == nulo` es verdadero (los dos literales).
                if matches!(v, V::Nulo) {
                    let z = self.r();
                    let uno = matches!(operador, Operador::IgualIgual);
                    self.linea(&format!("{} = add i64 0, {}", z, if uno { 1 } else { 0 }));
                    return Ok(V::Bool(z));
                }
                let centinela = self.r();
                self.linea(&format!(
                    "{} = icmp eq i64 {}, {}",
                    centinela, bits, NULO_CENTINELA
                ));
                let igual = if puntero {
                    let cero = self.r();
                    self.linea(&format!("{} = icmp eq i64 {}, 0", cero, bits));
                    let o = self.r();
                    self.linea(&format!("{} = or i1 {}, {}", o, cero, centinela));
                    o
                } else {
                    centinela
                };
                let neg = if matches!(operador, Operador::Diferente) {
                    let n = self.r();
                    self.linea(&format!("{} = xor i1 {}, true", n, igual));
                    n
                } else {
                    igual
                };
                let z = self.r();
                self.linea(&format!("{} = zext i1 {} to i64", z, neg));
                return Ok(V::Bool(z));
            }
        }
        // `a == b` con un lado sin tipo estático: en runtime puede ser un texto
        // (`c_pat != c_text`, dos textos de un carácter) y comparar los bits
        // daba falso siempre. Lo decide el tag.
        if matches!(operador, Operador::IgualIgual | Operador::Diferente)
            && (self.incierto(izquierda) || self.incierto(derecha))
        {
            let a = self.expr(izquierda)?;
            let b = self.expr(derecha)?;
            let x = self.como_slot(&a);
            let y = self.como_slot(&b);
            let eq = self.r();
            self.linea(&format!(
                "{} = call i64 @forja_igual_dinamico(i64 {}, i64 {})",
                eq, x, y
            ));
            if matches!(operador, Operador::Diferente) {
                let neg = self.r();
                self.linea(&format!("{} = xor i64 {}, 1", neg, eq));
                return Ok(V::Bool(neg));
            }
            return Ok(V::Bool(eq));
        }
        // `a < b` con un lado sin tipo: `c >= "0"` sobre un carácter de un texto
        // se plegaba a una constante falsa (la regla "texto contra número").
        if matches!(
            operador,
            Operador::Mayor | Operador::Menor | Operador::MayorIgual | Operador::MenorIgual
        ) && (self.incierto(izquierda) || self.incierto(derecha))
        {
            let a = self.expr(izquierda)?;
            let b = self.expr(derecha)?;
            let x = self.como_slot(&a);
            let y = self.como_slot(&b);
            let c = self.r();
            self.linea(&format!(
                "{} = call i64 @forja_comparar_dinamico(i64 {}, i64 {})",
                c, x, y
            ));
            let comparable = self.r();
            self.linea(&format!("{} = icmp ne i64 {}, 2", comparable, c));
            let cmp = self.r();
            let op = match operador {
                Operador::Mayor => "sgt",
                Operador::Menor => "slt",
                Operador::MayorIgual => "sge",
                _ => "sle",
            };
            self.linea(&format!("{} = icmp {} i64 {}, 0", cmp, op, c));
            let r = self.r();
            self.linea(&format!("{} = and i1 {}, {}", r, comparable, cmp));
            let z = self.r();
            self.linea(&format!("{} = zext i1 {} to i64", z, r));
            return Ok(V::Bool(z));
        }
        // `"x" + m[clave]`: la casilla del mapa lleva su tag (booleano, decimal,
        // nulo o texto) y el slot del índice dice Entero, así que el texto lo
        // arma el runtime. Se resuelve antes de evaluar para no repetir efectos.
        if matches!(operador, Operador::Suma) {
            let par = [
                (izquierda, derecha),
                (derecha, izquierda),
            ]
            .into_iter()
            .find(|(indice, otro)| {
                self.tipo_estatico(otro) == T::Texto
                    && matches!(
                        indice,
                        Expresion::Index { objeto, .. }
                            if self.tipo_estatico(objeto) == T::Mapa
                                && matches!(
                                    objeto.as_ref(),
                                    Expresion::Identificador { .. } | Expresion::AccesoMiembro { .. }
                                )
                    )
            });
            if let Some((indice, otro)) = par {
                let primero = matches!(indice, e if std::ptr::eq(e, izquierda));
                let x = self.mapa_index_a_texto(indice)?.unwrap_or_default();
                let v = self.expr(otro)?;
                let y = self.como(&v, T::Texto);
                let (x, y) = if primero { (x, y) } else { (y, x) };
                let r = self.r();
                self.linea(&format!(
                    "{} = call ptr @forja_concat(ptr {}, ptr {})",
                    r, x, y
                ));
                return Ok(V::Texto(r));
            }
        }
        // Cadena plana de concatenaciones `a + b + c + …` con todos los
        // operandos estáticamente Texto: una sola asignación y un solo
        // `forja_concat_v` en vez de una por cada `+`.
        if matches!(operador, Operador::Suma)
            && self.es_cadena_plana(izquierda)
            && self.es_cadena_plana(derecha)
        {
            let mut partes: Vec<&Expresion> = Vec::new();
            self.recolectar_cadena(izquierda, &mut partes);
            self.recolectar_cadena(derecha, &mut partes);
            if partes.len() >= 3 {
                self.lc += 1;
                let buf = format!("%concat.{}", self.lc);
                let _ = writeln!(
                    self.prologo,
                    "  {} = alloca [{} x ptr], align 8",
                    buf,
                    partes.len()
                );
                for (i, parte) in partes.iter().enumerate() {
                    let v = self.expr(parte)?;
                    let x = self.como(&v, T::Texto);
                    let p = self.r();
                    self.linea(&format!(
                        "{} = getelementptr inbounds [{} x ptr], ptr {}, i64 0, i64 {}",
                        p,
                        partes.len(),
                        buf,
                        i
                    ));
                    self.linea(&format!("store ptr {}, ptr {}", x, p));
                }
                let r = self.r();
                self.linea(&format!(
                    "{} = call ptr @forja_concat_v(ptr {}, i64 {})",
                    r,
                    buf,
                    partes.len()
                ));
                return Ok(V::Texto(r));
            }
        }
        let a = self.expr(izquierda)?;
        let b = self.expr(derecha)?;
        // `"" + este.matriz[i]`: un lado sale de una casilla dudosa, así que lo
        // convierte el runtime según el tag (la VM decide por el valor).
        if matches!(operador, Operador::Suma)
            && (a.t() == T::Texto || b.t() == T::Texto)
            && (self.incierto(izquierda) || self.incierto(derecha))
        {
            // Un valor de tipo estático puntero (Texto) no necesita el tag: si es
            // nulo, `forja_concat` lo imprime como "nulo" (`leer()` en EOF).
            let x = if self.incierto(izquierda) && a.t() != T::Texto {
                self.a_texto_dinamico(&a)
            } else {
                self.como(&a, T::Texto)
            };
            let y = if self.incierto(derecha) && b.t() != T::Texto {
                self.a_texto_dinamico(&b)
            } else {
                self.como(&b, T::Texto)
            };
            let r = self.r();
            self.linea(&format!(
                "{} = call ptr @forja_concat(ptr {}, ptr {})",
                r, x, y
            ));
            return Ok(V::Texto(r));
        }
        self.binaria_valores_con(a, b, operador)
    }

    /// ¿La expresión es una concatenación de textos puros (todos los operandos
    /// estáticamente `Texto`)? Habilita `forja_concat_v`.
    fn es_cadena_plana(&self, e: &Expresion) -> bool {
        match e {
            Expresion::Binaria {
                izquierda,
                operador: Operador::Suma,
                derecha,
            } => self.es_cadena_plana(izquierda) && self.es_cadena_plana(derecha),
            Expresion::Grupo(g) => self.es_cadena_plana(g),
            _ => self.tipo_estatico(e) == T::Texto,
        }
    }

    fn recolectar_cadena<'a>(&self, e: &'a Expresion, out: &mut Vec<&'a Expresion>) {
        match e {
            Expresion::Binaria {
                izquierda,
                operador: Operador::Suma,
                derecha,
            } if self.es_cadena_plana(izquierda) && self.es_cadena_plana(derecha) => {
                self.recolectar_cadena(izquierda, out);
                self.recolectar_cadena(derecha, out);
            }
            Expresion::Grupo(g) => self.recolectar_cadena(g, out),
            _ => out.push(e),
        }
    }

    pub(super) fn binaria_valores(
        &mut self,
        a: V,
        operador: &Operador,
        derecha: &Expresion,
    ) -> Result<V, String> {
        let b = self.expr(derecha)?;
        self.binaria_valores_con(a, b, operador)
    }

    fn binaria_valores_con(&mut self, a: V, b: V, operador: &Operador) -> Result<V, String> {
        use Operador::*;
        // `@derive(Igual)`: dos objetos de la misma clase se comparan campo a
        // campo (si no, `==` compara punteros, que siempre da `falso`).
        if matches!(operador, IgualIgual | Diferente) {
            if let (V::Clase(ra, ca), V::Clase(rb, cb)) = (&a, &b) {
                if ca == cb && self.derive_igual.contains(ca) {
                    let iguales = self.clase_igual(ra, rb, ca, 0);
                    if matches!(operador, Diferente) {
                        let neg = self.r();
                        self.linea(&format!("{} = xor i1 {}, true", neg, iguales));
                        let z = self.r();
                        self.linea(&format!("{} = zext i1 {} to i64", z, neg));
                        return Ok(V::Bool(z));
                    }
                    let z = self.r();
                    self.linea(&format!("{} = zext i1 {} to i64", z, iguales));
                    return Ok(V::Bool(z));
                }
            }
        }
        // Dos valores de un mismo `tipo` (enum): se compara el tag y el payload
        // (los punteros de dos variantes iguales son distintos).
        if matches!(operador, IgualIgual | Diferente) {
            if let (V::Enum(ra, ea), V::Enum(rb, eb)) = (&a, &b) {
                if ea == eb {
                    let max = self.enums.get(ea).map(|e| e.max_campos).unwrap_or(0);
                    let mut res: Option<String> = None;
                    for i in 0..=max {
                        let pa = self.r();
                        self.linea(&format!(
                            "{} = getelementptr inbounds %Enum.{}, ptr {}, i32 0, i32 {}",
                            pa, ea, ra, i
                        ));
                        let va = self.r();
                        self.linea(&format!("{} = load i64, ptr {}", va, pa));
                        let pb = self.r();
                        self.linea(&format!(
                            "{} = getelementptr inbounds %Enum.{}, ptr {}, i32 0, i32 {}",
                            pb, eb, rb, i
                        ));
                        let vb = self.r();
                        self.linea(&format!("{} = load i64, ptr {}", vb, pb));
                        let eq = self.r();
                        self.linea(&format!("{} = icmp eq i64 {}, {}", eq, va, vb));
                        res = Some(match res {
                            None => eq,
                            Some(previo) => {
                                let r = self.r();
                                self.linea(&format!("{} = and i1 {}, {}", r, previo, eq));
                                r
                            }
                        });
                    }
                    let mut iguales = res.unwrap_or_else(|| "true".to_string());
                    if matches!(operador, Diferente) {
                        let neg = self.r();
                        self.linea(&format!("{} = xor i1 {}, true", neg, iguales));
                        iguales = neg;
                    }
                    let z = self.r();
                    self.linea(&format!("{} = zext i1 {} to i64", z, iguales));
                    return Ok(V::Bool(z));
                }
            }
        }
        // Arreglos: `[v] + arr` concatena (la VM lo hace; antes caía en la suma
        // de enteros y el `ptrtoint`+`add` de dos arreglos reventaba).
        if matches!(operador, Suma) && a.t() == T::Arreglo && b.t() == T::Arreglo {
            let x = self.como(&a, T::Arreglo);
            let y = self.como(&b, T::Arreglo);
            let r = self.r();
            self.linea(&format!(
                "{} = call ptr @forja_arreglo_concat(ptr {}, ptr {})",
                r, x, y
            ));
            return Ok(V::Arreglo(r));
        }
        // `x == nulo` / `x != nulo`: se comparan los bits con 0 (un texto es un
        // puntero NULL al final de la entrada, un objeto nulo también). Antes caía
        // en la regla "texto contra número" y daba siempre `falso`.
        if matches!(operador, IgualIgual | Diferente)
            && (matches!(a, V::Nulo) || matches!(b, V::Nulo))
        {
            let otro = if matches!(a, V::Nulo) { &b } else { &a };
            let bits = self.como_slot(otro);
            // El nulo de una casilla dudosa es el centinela, no 0 (ver
            // `NULO_CENTINELA`); un puntero nulo sigue siendo 0.
            let cero = self.r();
            self.linea(&format!("{} = icmp eq i64 {}, 0", cero, bits));
            let centinela = self.r();
            self.linea(&format!(
                "{} = icmp eq i64 {}, {}",
                centinela, bits, NULO_CENTINELA
            ));
            let r = self.r();
            self.linea(&format!("{} = or i1 {}, {}", r, cero, centinela));
            let igual = if matches!(operador, IgualIgual) {
                r
            } else {
                let neg = self.r();
                self.linea(&format!("{} = xor i1 {}, true", neg, r));
                neg
            };
            let z = self.r();
            self.linea(&format!("{} = zext i1 {} to i64", z, igual));
            return Ok(V::Bool(z));
        }
        // Texto: concatenación y comparación con el runtime.
        let texto = a.t() == T::Texto || b.t() == T::Texto;
        if texto && matches!(operador, Suma) {
            let x = self.como(&a, T::Texto);
            let y = self.como(&b, T::Texto);
            let r = self.r();
            self.linea(&format!(
                "{} = call ptr @forja_concat(ptr {}, ptr {})",
                r, x, y
            ));
            return Ok(V::Texto(r));
        }
        // Mezclar Texto con un número en una comparación o en una resta no tiene
        // sentido: la VM devuelve `falso` (`!=`: `verdadero`) y `nulo`. Antes se
        // convertía el texto a número (`"abc" == 5` daba igualdad de 0).
        if texto
            && !matches!(
                operador,
                IgualIgual | Diferente | Mayor | Menor | MayorIgual | MenorIgual
            )
        {
            return Ok(V::Nulo);
        }
        if texto
            && matches!(
                operador,
                IgualIgual | Diferente | Mayor | Menor | MayorIgual | MenorIgual
            )
            && !(a.t() == T::Texto && b.t() == T::Texto)
        {
            // El otro lado puede ser el comodín `Entero`, que en runtime es un
            // texto (`variable tipo = nodo["tipo"]` + `tipo == "texto"`): ahí la
            // respuesta constante era un `icmp` de 0 y la comparación mentía.
            let ambiguo = if a.t() == T::Texto {
                b.t() == T::Int
            } else {
                a.t() == T::Int
            };
            if ambiguo && matches!(operador, IgualIgual | Diferente) {
                let x = self.como_slot(&a);
                let y = self.como_slot(&b);
                let eq = self.r();
                self.linea(&format!(
                    "{} = call i64 @forja_igual_dinamico(i64 {}, i64 {})",
                    eq, x, y
                ));
                if matches!(operador, Diferente) {
                    let neg = self.r();
                    self.linea(&format!("{} = xor i64 {}, 1", neg, eq));
                    return Ok(V::Bool(neg));
                }
                return Ok(V::Bool(eq));
            }
            let r = matches!(operador, Diferente);
            return Ok(V::Bool(if r { "1" } else { "0" }.to_string()));
        }
        if texto
            && matches!(
                operador,
                IgualIgual | Diferente | Mayor | Menor | MayorIgual | MenorIgual
            )
        {
            let x = self.como(&a, T::Texto);
            let y = self.como(&b, T::Texto);
            let cmp = self.r();
            match operador {
                IgualIgual => {
                    self.linea(&format!(
                        "{} = call i64 @forja_texto_igual(ptr {}, ptr {})",
                        cmp, x, y
                    ));
                }
                Diferente => {
                    let e = self.r();
                    self.linea(&format!(
                        "{} = call i64 @forja_texto_igual(ptr {}, ptr {})",
                        e, x, y
                    ));
                    self.linea(&format!("{} = xor i64 {}, 1", cmp, e));
                }
                _ => {
                    let o = self.r();
                    self.linea(&format!(
                        "{} = call i64 @forja_texto_orden(ptr {}, ptr {})",
                        o, x, y
                    ));
                    let op = match operador {
                        Mayor => "sgt",
                        Menor => "slt",
                        MayorIgual => "sge",
                        _ => "sle",
                    };
                    self.linea(&format!("{} = icmp {} i64 {}, 0", cmp, op, o));
                    let z = self.r();
                    self.linea(&format!("{} = zext i1 {} to i64", z, cmp));
                    return Ok(V::Bool(z));
                }
            }
            return Ok(V::Bool(cmp));
        }

        // Exacto: si alguno es Exacto, todo se convierte a Exacto (como la VM).
        if a.t() == T::Exacto || b.t() == T::Exacto {
            match operador {
                Y | O => {
                    // Regla de la VM: si el otro operando es numérico
                    // (Entero/Decimal/Exacto) se coacciona a Exacto antes del
                    // `y`/`o`, y cualquier Exacto es verdadero → resultado
                    // verdadero. Con Bool/Texto el otro operando sí manda:
                    // `Exacto y falso` es falso.
                    let otro = if a.t() == T::Exacto { &b } else { &a };
                    let otro_numerico = matches!(otro.t(), T::Int | T::Dec | T::Exacto);
                    if matches!(operador, O) || otro_numerico {
                        return Ok(V::Bool("1".to_string()));
                    }
                    // `Exacto y Bool/Texto`: manda la veracidad del otro operando.
                    let c = self.cond(otro);
                    let z = self.r();
                    self.linea(&format!("{} = zext i1 {} to i64", z, c));
                    return Ok(V::Bool(z));
                }
                _ => {}
            }
            let x = self.a_exacto(&a);
            let y = self.a_exacto(&b);
            let r = self.r();
            match operador {
                Suma | Resta | Multiplicacion | Division => {
                    let f = match operador {
                        Suma => "forja_exacto_sumar",
                        Resta => "forja_exacto_restar",
                        Multiplicacion => "forja_exacto_multiplicar",
                        _ => "forja_exacto_dividir",
                    };
                    self.linea(&format!("{} = call ptr @{}(ptr {}, ptr {})", r, f, x, y));
                    return Ok(V::Exacto(r));
                }
                IgualIgual | Diferente | Mayor | Menor | MayorIgual | MenorIgual => {
                    let c = self.r();
                    self.linea(&format!(
                        "{} = call i64 @forja_exacto_comparar(ptr {}, ptr {})",
                        c, x, y
                    ));
                    let op = match operador {
                        IgualIgual => "eq",
                        Diferente => "ne",
                        Mayor => "sgt",
                        Menor => "slt",
                        MayorIgual => "sge",
                        _ => "sle",
                    };
                    let z = self.r();
                    self.linea(&format!("{} = icmp {} i64 {}, 0", z, op, c));
                    let zb = self.r();
                    self.linea(&format!("{} = zext i1 {} to i64", zb, z));
                    return Ok(V::Bool(zb));
                }
                Modulo => {
                    self.linea(&format!(
                        "{} = call ptr @forja_exacto_resto(ptr {}, ptr {})",
                        r, x, y
                    ));
                    return Ok(V::Exacto(r));
                }
                Y | O => unreachable!("Y|O se resuelve antes de convertir a Exacto"),
            }
        }

        let decimal = a.t() == T::Dec || b.t() == T::Dec;
        if decimal {
            let x = self.como(&a, T::Dec);
            let y = self.como(&b, T::Dec);
            let r = self.r();
            match operador {
                Suma => {
                    self.linea(&format!("{} = fadd double {}, {}", r, x, y));
                    return Ok(V::Dec(r));
                }
                Resta => {
                    self.linea(&format!("{} = fsub double {}, {}", r, x, y));
                    return Ok(V::Dec(r));
                }
                Multiplicacion => {
                    self.linea(&format!("{} = fmul double {}, {}", r, x, y));
                    return Ok(V::Dec(r));
                }
                Division => {
                    self.linea(&format!("{} = fdiv double {}, {}", r, x, y));
                    return Ok(V::Dec(r));
                }
                Modulo => {
                    let f = self.r();
                    self.linea(&format!("{} = fcmp uno double {}, {}", f, x, y));
                    self.linea(&format!("; %{f} descartado"));
                    let q = self.r();
                    self.linea(&format!("{} = fdiv double {}, {}", q, x, y));
                    let t = self.r();
                    self.linea(&format!(
                        "{} = call double @llvm.trunc.f64(double {})",
                        t, q
                    ));
                    let m = self.r();
                    self.linea(&format!("{} = fmul double {}, {}", m, t, y));
                    let res = self.r();
                    self.linea(&format!("{} = fsub double {}, {}", res, x, m));
                    return Ok(V::Dec(res));
                }
                IgualIgual | Diferente | Mayor | Menor | MayorIgual | MenorIgual => {
                    let op = match operador {
                        IgualIgual => "oeq",
                        Diferente => "one",
                        Mayor => "ogt",
                        Menor => "olt",
                        MayorIgual => "oge",
                        _ => "ole",
                    };
                    let c = self.r();
                    self.linea(&format!("{} = fcmp {} double {}, {}", c, op, x, y));
                    let z = self.r();
                    self.linea(&format!("{} = zext i1 {} to i64", z, c));
                    return Ok(V::Bool(z));
                }
                Y | O => {
                    let cx = self.cond(&V::Dec(x));
                    let cy = self.cond(&V::Dec(y));
                    let op = if matches!(operador, Y) { "and" } else { "or" };
                    let c = self.r();
                    self.linea(&format!("{} = {} i1 {}, {}", c, op, cx, cy));
                    let z = self.r();
                    self.linea(&format!("{} = zext i1 {} to i64", z, c));
                    return Ok(V::Bool(z));
                }
            }
        }

        let x = self.como(&a, T::Int);
        let y = self.como(&b, T::Int);
        match operador {
            Y | O => {
                let cx = self.cond(&V::Int(x));
                let cy = self.cond(&V::Int(y));
                let op = if matches!(operador, Y) { "and" } else { "or" };
                let c = self.r();
                self.linea(&format!("{} = {} i1 {}, {}", c, op, cx, cy));
                let z = self.r();
                self.linea(&format!("{} = zext i1 {} to i64", z, c));
                Ok(V::Bool(z))
            }
            Suma | Resta | Multiplicacion => {
                let op = match operador {
                    Suma => "add",
                    Resta => "sub",
                    _ => "mul",
                };
                let r = self.r();
                self.linea(&format!("{} = {} i64 {}, {}", r, op, x, y));
                Ok(V::Int(r))
            }
            Division | Modulo => {
                let op = if matches!(operador, Division) {
                    "sdiv"
                } else {
                    "srem"
                };
                // División por cero: en LLVM es UB; se aborta con mensaje.
                let cero = self.r();
                self.linea(&format!("{} = icmp eq i64 {}, 0", cero, y));
                let err = self.bloque("div.cero");
                let correcto = self.bloque("div.ok");
                self.linea(&format!(
                    "br i1 {}, label %{}, label %{}",
                    cero, err, correcto
                ));
                self.etiqueta(&err);
                let mensaje = self.texto_constante("error: división por cero");
                self.linea(&format!("call void @forja_imprimir_texto(ptr {})", mensaje));
                self.linea("call void @forja_nueva_linea()");
                self.linea("call void @exit(i32 1)");
                self.linea("unreachable");
                self.etiqueta(&correcto);
                let r = self.r();
                self.linea(&format!("{} = {} i64 {}, {}", r, op, x, y));
                Ok(V::Int(r))
            }
            IgualIgual | Diferente | Mayor | Menor | MayorIgual | MenorIgual => {
                let op = match operador {
                    IgualIgual => "eq",
                    Diferente => "ne",
                    Mayor => "sgt",
                    Menor => "slt",
                    MayorIgual => "sge",
                    _ => "sle",
                };
                let c = self.r();
                self.linea(&format!("{} = icmp {} i64 {}, {}", c, op, x, y));
                let z = self.r();
                self.linea(&format!("{} = zext i1 {} to i64", z, c));
                Ok(V::Bool(z))
            }
        }
    }

    // ── llamadas ─────────────────────────────────────────────────────────

    pub(super) fn llamada(&mut self, nombre: &str, argumentos: &[Expresion]) -> Result<V, String> {
        // `imprimir` es un builtin de la VM (imprime el valor y un salto, como
        // `escribir`); la función de `std/io` le agrega su propio salto de línea
        // y no es lo que corre la VM.
        if nombre == "escribir" || nombre == "imprimir" {
            for a in argumentos {
                self.imprimir(a)?;
            }
            self.linea("call void @forja_nueva_linea()");
            return Ok(V::Int("0".into()));
        }
        // Funciones nativas de la stdlib (`_sistema_*`) que tienen equivalente
        // directo en el runtime nativo.
        if let Some(real) = match nombre {
            "_sistema_tiempo_actual_ms" | "_sistema_tiempo_ms" => Some("forja_sistema_tiempo_ms"),
            _ => None,
        } {
            let mut lista = Vec::new();
            for a in argumentos {
                let v = self.expr(a)?;
                let x = self.como(&v, T::Int);
                lista.push(format!("i64 {}", x));
            }
            let r = self.r();
            self.linea(&format!("{} = call i64 @{}({})", r, real, lista.join(", ")));
            return Ok(V::Int(r));
        }
        // `absoluto` de un Exacto se resuelve con el builtin: la versión de la
        // stdlib no está tipada y convertiría el Exacto a entero.
        if nombre == "absoluto"
            && argumentos
                .first()
                .map(|a| self.tipo_estatico(a) == T::Exacto)
                .unwrap_or(false)
        {
            if let Some(v) = self.builtin(nombre, argumentos)? {
                return Ok(v);
            }
        }
        // Las funciones del programa (incluida la stdlib inlineada) tienen
        // prioridad sobre los builtins: `dividir` puede ser del usuario.
        if let Some((params, ret)) = self.firmas.get(nombre).cloned() {
            let mut args = Vec::new();
            for (i, a) in argumentos.iter().enumerate() {
                let v = self.expr(a)?;
                let t = params.get(i).cloned().unwrap_or_else(|| v.t());
                // `funcion f<T>(x: T)`: los bits tal cual (un texto es un puntero).
                let crudo = self.params_dinamicos.contains(&format!("{nombre}:{i}"));
                let dudoso = self.params_dudosos.contains(&format!("{nombre}:{i}"));
                let x = if crudo {
                    // Parámetro genérico (`a: T`): un booleano o un decimal viaja
                    // en caja para que el tipo sobreviva al genérico
                    // (`intercambiar("Activo", falso)` → `[falso, "Activo"]`);
                    // enteros, textos y arreglos van con sus bits.
                    self.caja_dudosa(&v)?
                } else if dudoso
                    && (self.ret_abierto.contains(nombre)
                        || self.params_valor.contains(&format!("{nombre}:{i}")))
                {
                    // Parámetro sin tipo en una función que devuelve lo que le
                    // pasan: el valor tiene que conservar su tipo. `nulo` va
                    // con el centinela; booleano y decimal, en una caja
                    // `{tag, bits}` (el i64 solo no distingue `verdadero` de 1).
                    self.caja_dudosa(&v)?
                } else if dudoso
                    && v.t() == T::Texto
                    && self.params_lectura.contains(&format!("{nombre}:{i}"))
                {
                    // El cuerpo indexa o mide el parámetro como texto: el puntero
                    // viaja tal cual (con `atoi` llegaba 0, `194`).
                    self.como_slot(&v)
                } else {
                    // (`dividir(texto, sep)` comparte nombre con el del usuario:
                    // pasar el puntero por un entero imprimía una dirección.)
                    self.como(&v, t.clone())
                };
                args.push((x, t.llvm().to_llvm_ir()));
            }
            let r = self.r();
            let lista: Vec<String> = args.iter().map(|(v, t)| format!("{} {}", t, v)).collect();
            let destino = if nombre == "main" {
                "forja_main_usuario".to_string()
            } else {
                nombre.to_string()
            };
            if matches!(ret, T::Nulo) {
                self.linea(&format!("call void @{}({})", destino, lista.join(", ")));
                return Ok(V::Nulo);
            }
            self.linea(&format!(
                "{} = call {} @{}({})",
                r,
                ret.llvm().to_llvm_ir(),
                destino,
                lista.join(", ")
            ));
            return Ok(match &ret {
                T::Bool => V::Bool(r),
                T::Dec => V::Dec(r),
                T::Texto => V::Texto(r),
                T::Arreglo => V::Arreglo(r),
                T::Mapa => V::Mapa(r),
                T::Exacto => V::Exacto(r),
                T::Enum(c) => V::Enum(r, c.clone()),
                T::Canal => V::Canal(r),
                T::Closure => V::Closure(r),
                T::Clase(c) => V::Clase(r, c.clone()),
                T::Funcion => V::Funcion(r),
                T::Nulo => V::Nulo,
                T::Int => V::Int(r),
            });
        }
        if let Some(v) = self.builtin(nombre, argumentos)? {
            return Ok(v);
        }
        // `obj.metodo(args)` puede llegar como `LlamadaFuncion` con nombre
        // punteado. Se resuelve para canales y clases.
        if let Some((objeto, metodo)) = nombre.split_once('.') {
            if let Some(var) = self.vars.get(objeto).cloned() {
                let recv = self.cargar(&var.slot, &var.t);
                if var.t == T::Canal {
                    if let V::Canal(c) = recv {
                        match metodo {
                            "enviar" => {
                                let v = match argumentos.first() {
                                    Some(a) => self.expr(a)?,
                                    None => return Err("`enviar` necesita un argumento".into()),
                                };
                                // Los bits tal cual: un texto viaja como puntero.
                                let x = self.como_slot(&v);
                                self.linea(&format!(
                                    "call void @forja_canal_enviar(ptr {}, i64 {})",
                                    c, x
                                ));
                                return Ok(V::Nulo);
                            }
                            // shortcut: por un canal nativo viaja un i64; el
                            // receptor no puede saber si era Texto o Entero
                            // (V es estático), así que `recibir` devuelve Entero
                            // y un texto recibido hay que tratarlo con `a_texto`
                            // no aplica. Upgrade: slot con tag por valor.
                            "recibir" => {
                                let r = self.r();
                                self.linea(&format!(
                                    "{} = call i64 @forja_canal_recibir(ptr {})",
                                    r, c
                                ));
                                return Ok(V::Int(r));
                            }
                            "try_recibir" | "intentar_recibir" => {
                                let r = self.r();
                                self.linea(&format!(
                                    "{} = call i64 @forja_canal_intentar(ptr {})",
                                    r, c
                                ));
                                return Ok(V::Int(r));
                            }
                            _ => return Err(format!("el canal no tiene el método `{metodo}`")),
                        }
                    }
                }
                if let V::Clase(obj, clase) = recv {
                    let e = Expresion::LlamadaMetodo {
                        objeto: Box::new(Expresion::Identificador {
                            nombre: objeto.to_string(),
                            linea: 0,
                            columna: 0,
                        }),
                        metodo: metodo.to_string(),
                        argumentos: argumentos.to_vec(),
                    };
                    let _ = (obj, clase);
                    return self.expr(&e);
                }
            }
        }
        // Constructor de variante de un `tipo` (enum).
        if self.variantes.contains_key(nombre) {
            return self.construir_variante(nombre, argumentos);
        }
        // Llamada a una closure: `variable f = func(x) { ... }; f(1)`.
        if let Some(var) = self.vars.get(nombre).cloned() {
            if var.t == T::Closure {
                let cargado = self.cargar(&var.slot, &T::Closure);
                let obj = self.como(&cargado, T::Closure);
                let pf = self.r();
                self.linea(&format!(
                    "{} = getelementptr inbounds [2 x ptr], ptr {}, i64 0, i64 0",
                    pf, obj
                ));
                let fp = self.r();
                self.linea(&format!("{} = load ptr, ptr {}", fp, pf));
                let pe = self.r();
                self.linea(&format!(
                    "{} = getelementptr inbounds [2 x ptr], ptr {}, i64 0, i64 1",
                    pe, obj
                ));
                let envp = self.r();
                self.linea(&format!("{} = load ptr, ptr {}", envp, pe));
                let firma = self.firmas_closure.get(&var.slot).cloned();
                let mut lista = vec![format!("ptr {}", envp)];
                for (i, a) in argumentos.iter().enumerate() {
                    let v = self.expr(a)?;
                    let t = firma
                        .as_ref()
                        .and_then(|(ps, _)| ps.get(i).cloned())
                        .unwrap_or(T::Int);
                    let x = self.como(&v, t.clone());
                    lista.push(format!("{} {}", t.llvm().to_llvm_ir(), x));
                }
                let ret = firma.as_ref().map(|(_, r)| r.clone()).unwrap_or(T::Int);
                let r = self.r();
                if matches!(ret, T::Nulo) {
                    self.linea(&format!("call void {}({})", fp, lista.join(", ")));
                    return Ok(V::Nulo);
                }
                self.linea(&format!(
                    "{} = call {} {}({})",
                    r,
                    ret.llvm().to_llvm_ir(),
                    fp,
                    lista.join(", ")
                ));
                // shortcut: sin firma registrada (closure que llega por un
                // parámetro o por una casilla) se asume `i64(i64, …)`.
                return Ok(valor_de(&ret, r));
            }
        }
        // Llamada indirecta: `variable op = sumador` o `ops[i]` con función.
        if let Some(var) = self.vars.get(nombre).cloned() {
            {
                let cargado = self.cargar(&var.slot, &var.t);
                let callee = match var.t {
                    T::Funcion => cargado,
                    _ => {
                        let i = self.como(&cargado, T::Int);
                        let p = self.r();
                        self.linea(&format!("{} = inttoptr i64 {} to ptr", p, i));
                        V::Funcion(p)
                    }
                };
                // Si la variable salió de una función conocida (`variable op =
                // sumar`) se usa su firma; si no, `i64(i64, …)`.
                let firma = self.firmas_closure.get(&var.slot).cloned();
                let mut lista = Vec::new();
                for (i, a) in argumentos.iter().enumerate() {
                    let v = self.expr(a)?;
                    let t = firma
                        .as_ref()
                        .and_then(|(ps, _)| ps.get(i).cloned())
                        .unwrap_or(T::Int);
                    let x = self.como(&v, t.clone());
                    lista.push(format!("{} {}", t.llvm().to_llvm_ir(), x));
                }
                let ret = firma.as_ref().map(|(_, r)| r.clone()).unwrap_or(T::Int);
                let r = self.r();
                // shortcut: sin firma (la función llegó por un parámetro o una
                // casilla de arreglo) se asume `i64(i64, …)`.
                if matches!(ret, T::Nulo) {
                    self.linea(&format!("call void {}({})", callee.r(), lista.join(", ")));
                    return Ok(V::Nulo);
                }
                if firma.is_none() && !matches!(var.t, T::Funcion) {
                    // Puede ser una closure extraída de un mapa/arreglo (objeto
                    // {fn, env, magia}): si el runtime confirma la magia, se
                    // llama a fn(env, args...); si no, llamada indirecta normal.
                    let es = self.r();
                    self.linea(&format!(
                        "{} = call i64 @forja_es_closure(ptr {})",
                        es,
                        callee.r()
                    ));
                    let cond = self.r();
                    self.linea(&format!("{} = icmp ne i64 {}, 0", cond, es));
                    let cl = self.bloque("closure.dinamica");
                    let fno = self.bloque("closure.funcion");
                    let fin = self.bloque("closure.fin");
                    self.linea(&format!("br i1 {}, label %{}, label %{}", cond, cl, fno));
                    self.etiqueta(&cl);
                    let pfn = self.r();
                    self.linea(&format!(
                        "{} = getelementptr inbounds [2 x ptr], ptr {}, i64 0, i64 0",
                        pfn,
                        callee.r()
                    ));
                    let fp = self.r();
                    self.linea(&format!("{} = load ptr, ptr {}", fp, pfn));
                    let pen = self.r();
                    self.linea(&format!(
                        "{} = getelementptr inbounds [2 x ptr], ptr {}, i64 0, i64 1",
                        pen,
                        callee.r()
                    ));
                    let eprev = self.r();
                    self.linea(&format!("{} = load ptr, ptr {}", eprev, pen));
                    let lista_cl = if lista.is_empty() {
                        format!("ptr {}", eprev)
                    } else {
                        format!("ptr {}, {}", eprev, lista.join(", "))
                    };
                    let rc = self.r();
                    self.linea(&format!(
                        "{} = call {} {}({})",
                        rc,
                        ret.llvm().to_llvm_ir(),
                        fp,
                        lista_cl
                    ));
                    self.linea(&format!("br label %{}", fin));
                    self.etiqueta(&fno);
                    let rf = self.r();
                    self.linea(&format!(
                        "{} = call {} {}({})",
                        rf,
                        ret.llvm().to_llvm_ir(),
                        callee.r(),
                        lista.join(", ")
                    ));
                    self.linea(&format!("br label %{}", fin));
                    self.etiqueta(&fin);
                    self.linea(&format!(
                        "{} = phi {} [ {}, %{} ], [ {}, %{} ]",
                        r,
                        ret.llvm().to_llvm_ir(),
                        rc,
                        cl,
                        rf,
                        fno
                    ));
                    return Ok(valor_de(&ret, r));
                }
                self.linea(&format!(
                    "{} = call {} {}({})",
                    r,
                    ret.llvm().to_llvm_ir(),
                    callee.r(),
                    lista.join(", ")
                ));
                return Ok(valor_de(&ret, r));
            }
        }
        if let Some((params, ret)) = self.externas.get(nombre).cloned() {
            let real = self
                .nombres_externos
                .get(nombre)
                .cloned()
                .unwrap_or_else(|| nombre.to_string());
            let mut lista = Vec::new();
            for (i, a) in argumentos.iter().enumerate() {
                let v = self.expr(a)?;
                let t = params.get(i).cloned().unwrap_or_else(|| v.t());
                lista.push(format!("{} {}", t.llvm().to_llvm_ir(), self.como(&v, t)));
            }
            let r = self.r();
            if matches!(ret, T::Nulo) {
                self.linea(&format!("call void @{}({})", real, lista.join(", ")));
                return Ok(V::Nulo);
            }
            self.linea(&format!(
                "{} = call {} @{}({})",
                r,
                ret.llvm().to_llvm_ir(),
                real,
                lista.join(", ")
            ));
            return Ok(match &ret {
                T::Dec => V::Dec(r),
                T::Texto => V::Texto(r),
                T::Nulo => V::Nulo,
                T::Bool => V::Bool(r),
                _ => V::Int(r),
            });
        }
        // `a.b(x)` como sentencia llega del parser como la función "a.b" (sólo
        // las expresiones arman `LlamadaMetodo`): se reescribe al método sobre el
        // receptor, que además resuelve el despacho dinámico si hace falta.
        if let Some((prefijo, ultimo)) = nombre.rsplit_once('.') {
            let mut receptor = None;
            for seg in prefijo.split('.') {
                receptor = Some(match receptor {
                    None => Expresion::Identificador {
                        nombre: seg.to_string(),
                        linea: 0,
                        columna: 0,
                    },
                    Some(previo) => Expresion::AccesoMiembro {
                        objeto: Box::new(previo),
                        miembro: seg.to_string(),
                    },
                });
            }
            if let Some(receptor) = receptor {
                return self.llamada_metodo(&receptor, ultimo, argumentos);
            }
        }
        // Nombres `_x` = primitivas de la stdlib: el backend nativo no las
        // implementa. El mensaje dice qué hacer en vez de "no declarada".
        if nombre.starts_with('_') {
            return Err(format!(
                "la primitiva nativa `{nombre}` no tiene equivalente en el backend LLVM/ASM: la usa la stdlib. Compilá con `forja compilar` (ejecutable con bytecode) o `forja run`"
            ));
        }
        Err(format!(
            "función `{nombre}` no declarada (ni builtin, ni `funcion`, ni `funcion externa`); si viene de la stdlib, todavía no tiene equivalente nativo: usá `forja compilar` o `forja run`"
        ))
    }

    /// Evalúa el argumento `i` de un builtin, con mensaje de error claro.
    /// Evalúa el argumento `i` y lo convierte al tipo pedido.
    fn argumento_como(
        &mut self,
        nombre: &str,
        args: &[Expresion],
        i: usize,
        t: T,
    ) -> Result<String, String> {
        let v = self.arg(nombre, args, i)?;
        Ok(self.como(&v, t))
    }

    fn arg(&mut self, nombre: &str, args: &[Expresion], i: usize) -> Result<V, String> {
        match args.get(i) {
            Some(e) => self.expr(e),
            None => Err(format!("`{nombre}` espera más argumentos")),
        }
    }

    fn builtin(&mut self, nombre: &str, args: &[Expresion]) -> Result<Option<V>, String> {
        let v = match nombre {
            // `a_codigo(c)` / `a_caracter(n)`: primitivas del registro nativo
            // (`compiler/forja-native`), sin equivalente en la ruta LLVM (`170`).
            "a_codigo" => {
                let s = self.arg(nombre, args, 0)?;
                let a = self.como(&s, T::Texto);
                let r = self.r();
                self.linea(&format!("{} = call i64 @forja_a_codigo(ptr {})", r, a));
                V::Int(r)
            }
            "a_caracter" => {
                let n = self.arg(nombre, args, 0)?;
                let a = self.como(&n, T::Int);
                let r = self.r();
                self.linea(&format!("{} = call ptr @forja_a_caracter(i64 {})", r, a));
                V::Texto(r)
            }
            // FFI dinámica (`std/ffi`): mismas primitivas que la VM.
            "_ffi_cargar_libreria" => {
                let ruta = self.argumento_como(nombre, args, 0, T::Texto)?;
                let r = self.r();
                self.linea(&format!(
                    "{} = call i64 @_ffi_cargar_libreria(ptr {})",
                    r, ruta
                ));
                V::Bool(r)
            }
            "_ffi_liberar" => {
                let ruta = self.argumento_como(nombre, args, 0, T::Texto)?;
                let r = self.r();
                self.linea(&format!("{} = call i64 @_ffi_liberar(ptr {})", r, ruta));
                V::Bool(r)
            }
            "_ffi_esta_cargada" => {
                let ruta = self.argumento_como(nombre, args, 0, T::Texto)?;
                let r = self.r();
                self.linea(&format!(
                    "{} = call i64 @_ffi_esta_cargada(ptr {})",
                    r, ruta
                ));
                V::Bool(r)
            }
            "_ffi_obtener_funcion" => {
                let ruta = self.argumento_como(nombre, args, 0, T::Texto)?;
                let nombre_fn = self.argumento_como(nombre, args, 1, T::Texto)?;
                let r = self.r();
                self.linea(&format!(
                    "{} = call i64 @_ffi_obtener_funcion(ptr {}, ptr {})",
                    r, ruta, nombre_fn
                ));
                V::Int(r)
            }
            "_ffi_llamar_entero" => {
                let f = self.argumento_como(nombre, args, 0, T::Int)?;
                let a = self.argumento_como(nombre, args, 1, T::Arreglo)?;
                let r = self.r();
                self.linea(&format!(
                    "{} = call i64 @_ffi_llamar_entero(i64 {}, ptr {})",
                    r, f, a
                ));
                V::Int(r)
            }
            "_ffi_llamar_texto" => {
                let f = self.argumento_como(nombre, args, 0, T::Int)?;
                let a = self.argumento_como(nombre, args, 1, T::Arreglo)?;
                let r = self.r();
                self.linea(&format!(
                    "{} = call ptr @_ffi_llamar_texto(i64 {}, ptr {})",
                    r, f, a
                ));
                V::Texto(r)
            }
            // `obtener(nombre)`: la forma de un argumento del builtin es la
            // variable de entorno (`obtener("ARCHIVO_XHB")` de
            // `ejemplos/otros/ejemplo_xhb_*.fa`). La VM no implementa la forma
            // (devuelve nulo) y los `coincidir` de esos ejemplos esperan
            // `Algo`/`Ninguno`: se devuelve la `Opcion`, como `std/env`.
            // `obtener(arreglo, indice)`: el builtin de dos argumentos de la VM
            // (`BuiltinFast::Obtener`), que el lowering nativo no tenía.
            "obtener" if args.len() == 2 => {
                let a = self.arg(nombre, args, 0)?;
                let i = self.arg(nombre, args, 1)?;
                let arr = self.como(&a, T::Arreglo);
                let idx = self.como(&i, T::Int);
                let r = self.r();
                self.linea(&format!(
                    "{} = call i64 @forja_arreglo_obtener(ptr {}, i64 {})",
                    r, arr, idx
                ));
                V::Int(r)
            }
            "obtener" if args.len() == 1 => {
                let n = self.arg(nombre, args, 0)?;
                let p = self.como(&n, T::Texto);
                let valor = self.r();
                self.linea(&format!(
                    "{} = call ptr @forja_env_obtener(ptr {})",
                    valor, p
                ));
                let es_nulo = self.r();
                self.linea(&format!("{} = icmp eq ptr {}, null", es_nulo, valor));
                let sin = self.bloque("obtener.sin");
                let hay = self.bloque("obtener.hay");
                let fin = self.bloque("obtener.fin");
                self.linea(&format!(
                    "br i1 {}, label %{}, label %{}",
                    es_nulo, sin, hay
                ));
                self.etiqueta(&sin);
                let ninguno = self.construir_variante_con("Ninguno", &[])?;
                self.linea(&format!("br label %{}", fin));
                self.etiqueta(&hay);
                let algo = self.construir_variante_con("Algo", &[V::Texto(valor)])?;
                self.linea(&format!("br label %{}", fin));
                self.etiqueta(&fin);
                let r = self.r();
                self.linea(&format!(
                    "{} = phi ptr [{}, %{}], [{}, %{}]",
                    r,
                    ninguno.r(),
                    sin,
                    algo.r(),
                    hay
                ));
                V::Enum(r, "Opcion".into())
            }
            // `s.reemplazar(viejo, nuevo)`: todas las apariciones, como la VM.
            "reemplazar" => {
                let s = self.arg(nombre, args, 0)?;
                let viejo = self.arg(nombre, args, 1)?;
                let nuevo = self.arg(nombre, args, 2)?;
                let a = self.como(&s, T::Texto);
                let b = self.como(&viejo, T::Texto);
                let c = self.como(&nuevo, T::Texto);
                let r = self.r();
                self.linea(&format!(
                    "{} = call ptr @forja_reemplazar(ptr {}, ptr {}, ptr {})",
                    r, a, b, c
                ));
                V::Texto(r)
            }
            "longitud" | "len" | "largo" => {
                let v = self.arg(nombre, args, 0)?;
                // `longitud(nulo)` es 0 en la VM; sin esto se pasaba el 0 como
                // puntero y contaba basura.
                if matches!(v, V::Nulo) {
                    return Ok(Some(V::Int("0".into())));
                }
                let incierto_arg = args.first().map(|a| self.incierto(a)).unwrap_or(false);
                if incierto_arg {
                    // Mismo caso que `Index`: si la casilla no guarda un arreglo,
                    // la VM da 0.
                    let p = self.como(&v, T::Arreglo);
                    let r = self.r();
                    self.linea(&format!(
                        "{} = call i64 @forja_longitud_dinamica(ptr {})",
                        r, p
                    ));
                    return Ok(Some(V::Int(r)));
                }
                match v.t() {
                    T::Texto => {
                        // Por tag: un valor tipado Texto puede ser el payload de
                        // un `Resultado<Texto, E>` que en realidad trae un
                        // arreglo o un mapa (`json.parsear`).
                        let s = self.como(&v, T::Texto);
                        let r = self.r();
                        self.linea(&format!(
                            "{} = call i64 @forja_longitud_dinamica(ptr {})",
                            r, s
                        ));
                        V::Int(r)
                    }
                    T::Mapa => {
                        let m = self.como(&v, T::Mapa);
                        let r = self.r();
                        self.linea(&format!("{} = call i64 @forja_mapa_longitud(ptr {})", r, m));
                        V::Int(r)
                    }
                    // Un `Entero` puede llevar un puntero a texto o a arreglo
                    // (`variable p = partes[i]`): la longitud se decide por el
                    // tag. Leyendo `len` a ciegas, un texto daba su primer
                    // bloque como longitud (`envolver` de std/texto, `709`).
                    T::Int => {
                        // Los bits tal cual: `como(v, Texto)` convertiría un
                        // número a texto en vez de reenviar el puntero.
                        let bits = self.como_slot(&v);
                        let ptr = self.r();
                        self.linea(&format!("{} = inttoptr i64 {} to ptr", ptr, bits));
                        let r = self.r();
                        self.linea(&format!(
                            "{} = call i64 @forja_longitud_dinamica(ptr {})",
                            r, ptr
                        ));
                        V::Int(r)
                    }
                    _ => {
                        let p = self.como(&v, T::Arreglo);
                        let r = self.r();
                        self.linea(&format!("{} = load i64, ptr {}", r, p));
                        V::Int(r)
                    }
                }
            }
            "a_texto" => {
                // `a_texto(m[clave])`: la casilla lleva su tag (booleano, decimal,
                // nulo o texto) y el slot del índice dice Entero, así que el
                // texto lo arma el runtime como en `escribir(m[clave])`.
                if let Some(r) =
                    self.mapa_index_a_texto(args.first().unwrap_or(&Expresion::LiteralNulo))?
                {
                    return Ok(Some(V::Texto(r)));
                }
                let v = self.arg(nombre, args, 0)?;
                if v.t() == T::Exacto {
                    let e = self.como(&v, T::Exacto);
                    let r = self.r();
                    self.linea(&format!(
                        "{} = call ptr @forja_exacto_a_texto(ptr {})",
                        r, e
                    ));
                    return Ok(Some(V::Texto(r)));
                }
                let s = self.como(&v, T::Texto);
                V::Texto(s)
            }
            "a_entero" | "a_numero" => {
                if let Some(r) =
                    self.mapa_index_a_entero(args.first().unwrap_or(&Expresion::LiteralNulo))?
                {
                    return Ok(Some(V::Int(r)));
                }
                let v = self.arg(nombre, args, 0)?;
                if v.t() == T::Exacto {
                    let e = self.como(&v, T::Exacto);
                    let r = self.r();
                    self.linea(&format!(
                        "{} = call i64 @forja_exacto_a_entero(ptr {})",
                        r, e
                    ));
                    return Ok(Some(V::Int(r)));
                }
                let s = self.como(&v, T::Int);
                V::Int(s)
            }
            "a_decimal" | "a_flotante" => {
                let v = self.arg(nombre, args, 0)?;
                if v.t() == T::Exacto {
                    let e = self.como(&v, T::Exacto);
                    let r = self.r();
                    self.linea(&format!(
                        "{} = call double @forja_exacto_a_decimal(ptr {})",
                        r, e
                    ));
                    return Ok(Some(V::Dec(r)));
                }
                let d = self.como(&v, T::Dec);
                V::Dec(d)
            }
            "tiempo_ms" => {
                let r = self.r();
                self.linea(&format!("{} = call i64 @forja_tiempo_ms()", r));
                V::Int(r)
            }
            "tiempo_actual" => {
                let r = self.r();
                self.linea(&format!("{} = call i64 @forja_tiempo_actual()", r));
                V::Int(r)
            }
            "fijar_tiempo" => {
                let v = self.arg(nombre, args, 0)?;
                let segundos = self.como(&v, T::Int);
                self.linea(&format!("call void @forja_fijar_tiempo(i64 {})", segundos));
                V::Bool("1".to_string())
            }
            "proveer_entrada" => {
                let v = self.arg(nombre, args, 0)?;
                let s = self.como(&v, T::Texto);
                self.linea(&format!("call void @forja_proveer_entrada(ptr {})", s));
                V::Bool("1".to_string())
            }
            // `asegurar_salida` es un helper de contrato de la VM; en nativo se
            // acepta como no-op para compilar los ejemplos.
            "asegurar_salida" => {
                for i in 0..args.len() {
                    let _ = self.arg(nombre, args, i)?;
                }
                V::Bool("1".to_string())
            }
            "indice_de" => {
                let v = self.arg(nombre, args, 0)?;
                let s = self.como(&v, T::Texto);
                let arg1 = self.arg(nombre, args, 1)?;
                let sub = self.como(&arg1, T::Texto);
                let r = self.r();
                self.linea(&format!(
                    "{} = call i64 @forja_indice_de(ptr {}, ptr {})",
                    r, s, sub
                ));
                V::Int(r)
            }
            "subcadena" => {
                let v = self.arg(nombre, args, 0)?;
                let s = self.como(&v, T::Texto);
                let arg1 = self.arg(nombre, args, 1)?;
                let i = self.como(&arg1, T::Int);
                let arg2 = self.arg(nombre, args, 2)?;
                let f = self.como(&arg2, T::Int);
                let r = self.r();
                self.linea(&format!(
                    "{} = call ptr @forja_subcadena(ptr {}, i64 {}, i64 {})",
                    r, s, i, f
                ));
                V::Texto(r)
            }
            "a_mayusculas" => {
                let v = self.arg(nombre, args, 0)?;
                let s = self.como(&v, T::Texto);
                let r = self.r();
                self.linea(&format!("{} = call ptr @forja_a_mayusculas(ptr {})", r, s));
                V::Texto(r)
            }
            "a_minusculas" => {
                let v = self.arg(nombre, args, 0)?;
                let s = self.como(&v, T::Texto);
                let r = self.r();
                self.linea(&format!("{} = call ptr @forja_a_minusculas(ptr {})", r, s));
                V::Texto(r)
            }
            "contiene" | "empieza_con" | "termina_con" => {
                let v = self.arg(nombre, args, 0)?;
                let s = self.como(&v, T::Texto);
                let arg1 = self.arg(nombre, args, 1)?;
                let sub = self.como(&arg1, T::Texto);
                let r = self.r();
                self.linea(&format!(
                    "{} = call i64 @forja_{}(ptr {}, ptr {})",
                    r, nombre, s, sub
                ));
                // Devuelven booleano: con `V::Int` un `a_texto` decía "0" donde
                // la VM dice "falso" (`_condicion` de las plantillas).
                V::Bool(r)
            }
            "repetir_arreglo" | "arreglo_relleno" => {
                let v = self.arg(nombre, args, 0)?;
                let x = self.como(&v, T::Int);
                let n = self.arg(nombre, args, 1)?;
                let cant = self.como(&n, T::Int);
                let r = self.r();
                self.linea(&format!(
                    "{} = call ptr @forja_arreglo_rellenar(i64 {}, i64 {}, i64 0)",
                    r, x, cant
                ));
                V::Arreglo(r)
            }
            "esperar" | "dormir" => {
                // Misma regla que la VM: entero = milisegundos, decimal =
                // segundos. Antes todo se truncaba a milisegundos, así que
                // `esperar(0.5)` no esperaba nada y `esperar(3.0)` dormía 3 ms.
                let a0 = self.arg(nombre, args, 0)?;
                match &a0 {
                    V::Dec(r) => {
                        let ms = self.r();
                        self.linea(&format!("{} = fmul double {}, 1000.0", ms, r));
                        let ent = self.r();
                        self.linea(&format!("{} = fptosi double {} to i64", ent, ms));
                        self.linea(&format!("call void @forja_esperar(i64 {})", ent));
                    }
                    _ => {
                        // La VM sólo duerme enteros y decimales: con otra cosa
                        // (un objeto, `t.esperar()` sobre un `Timer` sin ese
                        // método) no espera. Mandar la dirección como milisegundos
                        // colgaba el programa para siempre.
                        if !matches!(
                            a0,
                            V::Texto(_) | V::Arreglo(_) | V::Mapa(_) | V::Clase(..) | V::Nulo
                        ) {
                            let ms = self.como(&a0, T::Int);
                            self.linea(&format!("call void @forja_esperar(i64 {})", ms));
                        }
                    }
                }
                V::Nulo
            }
            "absoluto" => {
                let v = self.arg(nombre, args, 0)?;
                match v {
                    V::Int(r) => {
                        let neg = self.r();
                        self.linea(&format!("{} = icmp slt i64 {}, 0", neg, r));
                        let cero = self.r();
                        self.linea(&format!("{} = sub i64 0, {}", cero, r));
                        let res = self.r();
                        self.linea(&format!(
                            "{} = select i1 {}, i64 {}, i64 {}",
                            res, neg, cero, r
                        ));
                        V::Int(res)
                    }
                    V::Dec(r) => {
                        let neg = self.r();
                        self.linea(&format!("{} = fcmp olt double {}, 0.0", neg, r));
                        let cero = self.r();
                        self.linea(&format!("{} = fneg double {}", cero, r));
                        let res = self.r();
                        self.linea(&format!(
                            "{} = select i1 {}, double {}, double {}",
                            res, neg, cero, r
                        ));
                        V::Dec(res)
                    }
                    V::Exacto(r) => {
                        // |x| = x si x >= 0, si no 0 - x
                        let e = self.como(&V::Exacto(r.clone()), T::Exacto);
                        let cero = self.r();
                        self.linea(&format!(
                            "{} = call ptr @forja_exacto_desde_entero(i64 0)",
                            cero
                        ));
                        let cmp = self.r();
                        self.linea(&format!(
                            "{} = call i64 @forja_exacto_comparar(ptr {}, ptr {})",
                            cmp, e, cero
                        ));
                        let neg = self.r();
                        self.linea(&format!("{} = icmp slt i64 {}, 0", neg, cmp));
                        let rest = self.r();
                        self.linea(&format!(
                            "{} = call ptr @forja_exacto_restar(ptr {}, ptr {})",
                            rest, cero, e
                        ));
                        let res = self.r();
                        self.linea(&format!(
                            "{} = select i1 {}, ptr {}, ptr {}",
                            res, neg, rest, e
                        ));
                        V::Exacto(res)
                    }
                    otro => return Err(format!("`absoluto` no aplica a un {}", otro.t().nombre())),
                }
            }
            "dividir" => {
                let a0 = self.arg(nombre, args, 0)?;
                let s = self.como(&a0, T::Texto);
                let a1 = self.arg(nombre, args, 1)?;
                let sep = self.como(&a1, T::Texto);
                let r = self.r();
                self.linea(&format!(
                    "{} = call ptr @forja_dividir(ptr {}, ptr {})",
                    r, s, sep
                ));
                V::Arreglo(r)
            }
            "intentar_concatenar" => {
                let a0 = self.arg(nombre, args, 0)?;
                let s0 = self.como(&a0, T::Texto);
                let a1 = self.arg(nombre, args, 1)?;
                let s1 = self.como(&a1, T::Texto);
                let r = self.r();
                self.linea(&format!(
                    "{} = call ptr @forja_intentar_concatenar(ptr {}, ptr {})",
                    r, s0, s1
                ));
                V::Texto(r)
            }
            "recortar" => {
                let a0 = self.arg(nombre, args, 0)?;
                let s = self.como(&a0, T::Texto);
                let r = self.r();
                self.linea(&format!("{} = call ptr @forja_recortar(ptr {})", r, s));
                V::Texto(r)
            }
            // `leer()`: una línea de stdin; al final de la entrada, `nulo`.
            "leer" => {
                let r = self.r();
                self.linea(&format!("{} = call ptr @forja_leer_linea()", r));
                V::Texto(r)
            }
            "escribir_linea" => {
                let v = self.arg(nombre, args, 0)?;
                let s = self.como(&v, T::Texto);
                self.linea(&format!("call void @forja_escribir_linea(ptr {})", s));
                V::Nulo
            }
            // `unir_elementos(arreglo, separador)`: cada casilla por su tag.
            "unir_elementos" => {
                let v = self.arg(nombre, args, 0)?;
                let a = self.como(&v, T::Arreglo);
                let sep = match args.get(1) {
                    Some(e) => {
                        let v = self.expr(e)?;
                        self.como(&v, T::Texto)
                    }
                    None => self.texto_constante(""),
                };
                let r = self.r();
                self.linea(&format!(
                    "{} = call ptr @forja_unir_elementos(ptr {}, ptr {})",
                    r, a, sep
                ));
                V::Texto(r)
            }
            // `tipo(v)`: con tipo estático conocido es una constante; si no, el
            // runtime mira el tag del valor.
            // `tipo(v)`: la VM responde por el modelo de objetos (clase/enum →
            // "objeto", canal → "arreglo"); si el valor no trae tipo estático, el
            // runtime mira su tag (texto/arreglo/mapa/entero).
            "tipo" => {
                let v = self.arg(nombre, args, 0)?;
                // Sobre un valor de tipo comodín (salió de una casilla sin tipo) la
                // etiqueta estática miente: la decide el runtime por el valor.
                let comodin = args.first().map(|a| self.incierto(a)).unwrap_or(false);
                let etiqueta = match v.t() {
                    _ if comodin => None,
                    T::Bool => Some("booleano"),
                    T::Dec => Some("flotante"),
                    T::Clase(_) | T::Enum(_) => Some("objeto"),
                    T::Canal => Some("arreglo"),
                    _ => None,
                };
                if let Some(etiqueta) = etiqueta {
                    let r = self.texto_constante(etiqueta);
                    return Ok(Some(V::Texto(r)));
                }
                let dato = self.como_slot(&v);
                let p = self.r();
                self.linea(&format!("{} = inttoptr i64 {} to ptr", p, dato));
                let r = self.r();
                self.linea(&format!("{} = call ptr @forja_tipo_de(ptr {})", r, p));
                V::Texto(r)
            }
            // Introspección de mapas de `std/colecciones` (claves ordenadas).
            "_mapa_claves" | "_mapa_valores" | "_mapa_pares" => {
                let v = self.arg(nombre, args, 0)?;
                let m = self.como(&v, T::Mapa);
                let funcion = match nombre {
                    "_mapa_claves" => "forja_mapa_claves",
                    "_mapa_valores" => "forja_mapa_valores",
                    _ => "forja_mapa_pares",
                };
                let r = self.r();
                self.linea(&format!("{} = call ptr @{}(ptr {})", r, funcion, m));
                V::Arreglo(r)
            }
            "reservar" | "reservar_capacidad" => {
                let arr = self.arg(nombre, args, 0)?;
                let a = self.como(&arr, T::Arreglo);
                let cant = self.arg(nombre, args, 1)?;
                let n = self.como(&cant, T::Int);
                self.linea(&format!("call void @forja_reservar(ptr {}, i64 {})", a, n));
                V::Nulo
            }
            "intentar_reservar" => {
                let arr = self.arg(nombre, args, 0)?;
                let a = self.como(&arr, T::Arreglo);
                let cant = self.arg(nombre, args, 1)?;
                let n = self.como(&cant, T::Int);
                let r = self.r();
                self.linea(&format!(
                    "{} = call i64 @forja_intentar_reservar(ptr {}, i64 {})",
                    r, a, n
                ));
                V::Bool(r)
            }
            "intentar_fijar" => {
                let cont_arg = self.arg(nombre, args, 0)?;
                let tipo_cont = args
                    .first()
                    .map(|e| self.tipo_estatico(e))
                    .unwrap_or(T::Nulo);
                let es_mapa = tipo_cont == T::Mapa;
                let es_arreglo = tipo_cont == T::Arreglo;
                let a = if es_mapa {
                    self.como(&cont_arg, T::Mapa)
                } else {
                    self.como(&cont_arg, T::Arreglo)
                };
                let idx_arg = self.arg(nombre, args, 1)?;
                let val_arg = self.arg(nombre, args, 2)?;
                let dec = args
                    .first()
                    .map(|r| self.arreglo_de_dec(r))
                    .unwrap_or(false);
                let v = self.como_casilla(&val_arg, dec);
                let tag = tag_casilla(&val_arg, dec);
                let r = self.r();
                if !es_mapa && !es_arreglo {
                    let k = self.como_slot(&idx_arg);
                    self.linea(&format!(
                        "{} = call i64 @forja_intentar_fijar_contenedor(ptr {}, i64 {}, i64 {}, i64 {})",
                        r, a, k, v, tag
                    ));
                } else if es_mapa && idx_arg.t() == T::Texto {
                    let k = self.como(&idx_arg, T::Texto);
                    self.linea(&format!(
                        "{} = call i64 @forja_intentar_fijar_mapa_texto(ptr {}, ptr {}, i64 {}, i64 {})",
                        r, a, k, v, tag
                    ));
                } else if es_mapa {
                    let k = self.como_slot(&idx_arg);
                    self.linea(&format!(
                        "{} = call i64 @forja_intentar_fijar_mapa(ptr {}, i64 {}, i64 {}, i64 {})",
                        r, a, k, v, tag
                    ));
                } else {
                    let i = self.como(&idx_arg, T::Int);
                    self.linea(&format!(
                        "{} = call i64 @forja_intentar_fijar(ptr {}, i64 {}, i64 {}, i64 {})",
                        r, a, i, v, tag
                    ));
                }
                V::Bool(r)
            }
            "intentar_empujar" => {
                let arr_arg = self.arg(nombre, args, 0)?;
                let a = self.como(&arr_arg, T::Arreglo);
                let arg1 = self.arg(nombre, args, 1)?;
                let dec = args
                    .first()
                    .map(|r| self.arreglo_de_dec(r))
                    .unwrap_or(false);
                let v = self.como_casilla(&arg1, dec);
                let tag = tag_casilla(&arg1, dec);
                let r = self.r();
                self.linea(&format!(
                    "{} = call i64 @forja_intentar_empujar(ptr {}, i64 {}, i64 {})",
                    r, a, v, tag
                ));
                V::Bool(r)
            }
            "empujar" => {
                let v = self.arg(nombre, args, 0)?;
                let arr = self.como(&v, T::Arreglo);
                if let (Some(rec), Some(val)) = (args.first(), args.get(1)) {
                    self.marcar_arreglo_texto(rec, &arr, val);
                    self.marcar_arreglo_arreglo(rec, val);
                }
                let arg1 = self.arg(nombre, args, 1)?;
                let dec = args
                    .first()
                    .map(|r| self.arreglo_de_dec(r))
                    .unwrap_or(false);
                let v = self.como_casilla(&arg1, dec);
                let tag = tag_casilla(&arg1, dec);
                // Camino rápido inlineado (len < cap → store) y llamada al
                // runtime sólo cuando hay que crecer. Evita una llamada por
                // elemento en los bucles que llenan arreglos.
                let largo_ptr = self.r();
                self.linea(&format!(
                    "{} = getelementptr inbounds %ForjaArreglo, ptr {}, i32 0, i32 0",
                    largo_ptr, arr
                ));
                let largo = self.r();
                self.linea(&format!("{} = load i64, ptr {}", largo, largo_ptr));
                let ptr_cap = self.r();
                self.linea(&format!(
                    "{} = getelementptr inbounds %ForjaArreglo, ptr {}, i32 0, i32 1",
                    ptr_cap, arr
                ));
                let cap = self.r();
                self.linea(&format!("{} = load i64, ptr {}", cap, ptr_cap));
                let hay = self.r();
                self.linea(&format!("{} = icmp slt i64 {}, {}", hay, largo, cap));
                let llenar = self.bloque("empujar.lleno");
                let crecer = self.bloque("empujar.crecer");
                let fin = self.bloque("empujar.fin");
                self.linea(&format!(
                    "br i1 {}, label %{}, label %{}",
                    hay, llenar, crecer
                ));
                self.etiqueta(&crecer);
                self.linea(&format!(
                    "call void @forja_empujar_tag(ptr {}, i64 {}, i64 {})",
                    arr, v, tag
                ));
                self.linea(&format!("br label %{}", fin));
                self.etiqueta(&llenar);
                let ptr_datos = self.r();
                self.linea(&format!(
                    "{} = getelementptr inbounds %ForjaArreglo, ptr {}, i32 0, i32 3",
                    ptr_datos, arr
                ));
                let datos = self.r();
                self.linea(&format!("{} = load ptr, ptr {}", datos, ptr_datos));
                let slot = self.r();
                self.linea(&format!(
                    "{} = getelementptr inbounds i64, ptr {}, i64 {}",
                    slot, datos, largo
                ));
                self.linea(&format!("store i64 {}, ptr {}", v, slot));
                // Si el tag es 0 (escalar) no hay nada que guardar: los tags
                // se reservan perezosamente al primer valor no escalar.
                if tag != "0" {
                    self.linea(&format!(
                        "call void @forja_arreglo_tag_poner(ptr {}, i64 {}, i64 {})",
                        arr, largo, tag
                    ));
                }
                let nuevo = self.r();
                self.linea(&format!("{} = add i64 {}, 1", nuevo, largo));
                self.linea(&format!("store i64 {}, ptr {}", nuevo, largo_ptr));
                self.linea(&format!("br label %{}", fin));
                self.etiqueta(&fin);
                V::Nulo
            }
            // Primitivas que devuelven un objeto de la stdlib (`Timer`,
            // `ReportePerfilado`): el runtime arma las palabras del objeto y
            // recibe el tag de la clase para la palabra 0.
            _ if NATIVAS_OBJETO.iter().any(|(n, ..)| *n == nombre) => {
                let (_, funcion, clase, es_arreglo, params) = NATIVAS_OBJETO
                    .iter()
                    .find(|(n, ..)| *n == nombre)
                    .expect("nativa de objeto en la tabla");
                let mut lista = Vec::with_capacity(params.len() + 1);
                for (i, t) in params.iter().enumerate() {
                    let v = self.arg(nombre, args, i)?;
                    lista.push(format!(
                        "{} {}",
                        t.llvm().to_llvm_ir(),
                        self.como(&v, t.clone())
                    ));
                }
                let tag = self.clases.get(*clase).map(|c| c.tag).unwrap_or(0);
                lista.push(format!("i64 {tag}"));
                let r = self.r();
                self.linea(&format!(
                    "{} = call ptr @{}({})",
                    r,
                    funcion,
                    lista.join(", ")
                ));
                if *es_arreglo {
                    V::Arreglo(r)
                } else {
                    V::Clase(r, clase.to_string())
                }
            }
            // `_json_stringificar(valor)`: `[0, texto JSON]`, como el nativo.
            // No va en `NATIVAS_STDLIB` por dos motivos: el valor viaja por el
            // slot (un Texto en un parámetro `Entero` lo convertiría
            // `forja_a_entero`) y además se pasa el tipo estático del **primer
            // nivel**, porque el registro de tags del runtime no distingue
            // booleano, nulo ni decimal (ver `forja_json_stringificar`).
            "_json_stringificar" => {
                let v = self.arg(nombre, args, 0)?;
                let (valor, tipo) = match v.t() {
                    T::Bool => (self.como_slot(&v), 1),
                    T::Nulo => ("0".to_string(), 2),
                    // El decimal se formatea acá (`forja_decimal_a_texto` es el
                    // `Display` de f64 de la VM) y el runtime lo emite crudo.
                    T::Dec => {
                        let s = self.como(&v, T::Texto);
                        let p = self.r();
                        self.linea(&format!("{} = ptrtoint ptr {} to i64", p, s));
                        (p, 3)
                    }
                    // El resto (objetos, enums, exactos, canales, funciones) es
                    // `null` en la VM: `json_stringificar_valor` no los trata.
                    T::Int | T::Texto | T::Arreglo | T::Mapa => (self.como_slot(&v), 0),
                    _ => ("0".to_string(), 2),
                };
                let r = self.r();
                self.linea(&format!(
                    "{} = call ptr @forja_json_stringificar(i64 {}, i64 {})",
                    r, valor, tipo
                ));
                V::Arreglo(r)
            }
            // Primitivas de la stdlib (`_archivo_*`, `_env_*`, `_sistema_*`)
            // con equivalente en `runtime.c`. Se emite la llamada con los
            // argumentos coercionados al tipo que declara la tabla.
            _ if NATIVAS_STDLIB.iter().any(|(n, ..)| *n == nombre) => {
                let (_, funcion, params, ret) = NATIVAS_STDLIB
                    .iter()
                    .find(|(n, ..)| *n == nombre)
                    .expect("nativa en la tabla");
                let mut lista = Vec::with_capacity(params.len());
                for (i, t) in params.iter().enumerate() {
                    let v = self.arg(nombre, args, i)?;
                    lista.push(format!(
                        "{} {}",
                        t.llvm().to_llvm_ir(),
                        self.como(&v, t.clone())
                    ));
                }
                let lista = lista.join(", ");
                if *ret == T::Nulo {
                    self.linea(&format!("call void @{funcion}({lista})"));
                    V::Nulo
                } else {
                    let r = self.r();
                    let tipo = ret.llvm().to_llvm_ir();
                    self.linea(&format!("{r} = call {tipo} @{funcion}({lista})"));
                    match ret {
                        T::Texto => V::Texto(r),
                        T::Bool => V::Bool(r),
                        T::Dec => V::Dec(r),
                        // `_url_parsear` devuelve un mapa y `_csv_parsear` un
                        // arreglo: el resto de la tabla logra el mismo efecto
                        // por el camino dinámico (`i64`).
                        T::Mapa => V::Mapa(r),
                        T::Arreglo => V::Arreglo(r),
                        _ => V::Int(r),
                    }
                }
            }
            _ => return Ok(None),
        };
        Ok(Some(v))
    }

    /// `func(x) { ... }` → `@closure.N(ptr %entorno, params…)` + objeto de 2
    /// slots `{ fn, entorno }`. Las variables visibles se capturan por valor.
    fn crear_closure(
        &mut self,
        parametros: &[crate::ast::Parametro],
        cuerpo: &[crate::ast::Declaracion],
    ) -> Result<V, String> {
        let capturas: Vec<(String, T)> = {
            let mut v: Vec<(String, T)> = self
                .vars
                .iter()
                .filter(|(_, var)| !var.slot.starts_with('@'))
                .map(|(n, var)| (n.clone(), var.t.clone()))
                .collect();
            v.sort_by(|a, b| a.0.cmp(&b.0));
            v
        };
        let tipos = self.tipos_params(None, "", parametros, cuerpo);
        let ret = self
            .inferir_retorno(cuerpo, parametros, &tipos)
            .unwrap_or(T::Int);
        let id = self.sc;
        self.sc += 1;
        let nombre_fn = format!("closure_{}", id);

        // entorno
        let n = capturas.len().max(1).to_string();
        let env = self.r();
        self.linea(&format!(
            "{} = call ptr @forja_arreglo_nuevo(i64 {}, i64 0)",
            env, n
        ));
        for (i, (nombre, _)) in capturas.iter().enumerate() {
            let val = self.identificador(nombre)?;
            let x = self.como(&val, T::Int);
            self.linea(&format!(
                "call void @forja_arreglo_fijar(ptr {}, i64 {}, i64 {}, i64 0)",
                env, i, x
            ));
        }

        // cuerpo en una función aparte
        let cuerpo_previo = std::mem::take(&mut self.cuerpos);
        let vars_previas = self.vars.clone();
        let prologo_previo = std::mem::take(&mut self.prologo);
        let termina_previo = self.termina;
        let ret_previo = self.ret_actual.clone();
        let etiquetas_previas = std::mem::take(&mut self.etiquetas);
        self.termina = false;
        self.ret_actual = ret.clone();
        let mut tipos_pre = std::mem::take(&mut self.tipos_pre);
        self.preescanear_tipos(cuerpo, &mut tipos_pre);
        self.tipos_pre = tipos_pre;
        for (i, (nombre, t)) in capturas.iter().enumerate() {
            let slot = self.alloca(t, nombre);
            let p = self.r();
            self.linea(&format!(
                "{} = getelementptr inbounds %ForjaArreglo, ptr %entorno, i32 0, i32 3",
                p
            ));
            let base = self.r();
            self.linea(&format!("{} = load ptr, ptr {}", base, p));
            let ep = self.r();
            self.linea(&format!(
                "{} = getelementptr inbounds i64, ptr {}, i64 {}",
                ep, base, i
            ));
            let crudo = self.r();
            self.linea(&format!("{} = load i64, ptr {}", crudo, ep));
            let valor = self.desde_slot(&crudo, t);
            self.guardar(&slot, valor, t);
            self.vars.insert(
                nombre.clone(),
                Var {
                    slot,
                    t: t.clone(),
                    dudoso: false,
                },
            );
        }
        for (i, p) in parametros.iter().enumerate() {
            let t = tipos.get(i).cloned().unwrap_or(T::Int);
            let slot = self.alloca(&t, &p.nombre);
            self.guardar(&slot, valor_desde(&format!("%p{}", i), &t), &t);
            self.vars.insert(
                p.nombre.clone(),
                Var {
                    slot,
                    t,
                    dudoso: false,
                },
            );
        }
        for s in cuerpo {
            self.sentencia(s)?;
        }
        if !self.termina {
            self.linea(&format!("ret {} {}", ret.llvm().to_llvm_ir(), cero(&ret)));
        }
        let cuerpo_txt = std::mem::take(&mut self.cuerpos);
        let prologo_txt = std::mem::take(&mut self.prologo);
        self.cuerpos = cuerpo_previo;
        self.vars = vars_previas;
        self.prologo = prologo_previo;
        self.termina = termina_previo;
        self.ret_actual = ret_previo;
        self.etiquetas = etiquetas_previas;

        let mut f = String::new();
        use std::fmt::Write as _;
        let mut ps = vec!["ptr %entorno".to_string()];
        for (i, t) in tipos.iter().enumerate() {
            ps.push(format!("{} %p{}", t.llvm().to_llvm_ir(), i));
        }
        let _ = writeln!(
            f,
            "define internal {} @{}({}) {{",
            ret.llvm().to_llvm_ir(),
            nombre_fn,
            ps.join(", ")
        );
        let _ = writeln!(f, "entry:");
        f.push_str(&prologo_txt);
        f.push_str(&cuerpo_txt);
        let _ = writeln!(f, "}}");
        self.extra.push_str(&f);

        // objeto { fn, env }
        let obj = self.r();
        self.linea(&format!("{} = call ptr @forja_alloc(i64 24)", obj));
        let pf = self.r();
        self.linea(&format!(
            "{} = getelementptr inbounds [2 x ptr], ptr {}, i64 0, i64 0",
            pf, obj
        ));
        self.linea(&format!("store ptr @{}, ptr {}", nombre_fn, pf));
        let pe = self.r();
        self.linea(&format!(
            "{} = getelementptr inbounds [2 x ptr], ptr {}, i64 0, i64 1",
            pe, obj
        ));
        self.linea(&format!("store ptr {}, ptr {}", env, pe));
        let pm = self.r();
        self.linea(&format!(
            "{} = getelementptr inbounds i8, ptr {}, i64 16",
            pm, obj
        ));
        self.linea(&format!("store i64 5066358584691084367, ptr {}", pm));
        // La firma queda asociada al registro del objeto; al guardarlo en una
        // variable se propaga al slot (`propagar_firma_closure`).
        self.firmas_closure.insert(obj.clone(), (tipos, ret));
        Ok(V::Closure(obj))
    }

    /// `hilo { ... }`: genera `@hilo.N(ptr %entorno)`, copia las variables
    /// visibles al entorno (i64 por valor) y lo lanza con el runtime.
    fn lanzar_hilo(&mut self, cuerpo: &[crate::ast::Declaracion]) -> Result<V, String> {
        let capturas: Vec<(String, T)> = {
            let mut v: Vec<(String, T)> = self
                .vars
                .iter()
                .map(|(n, var)| (n.clone(), var.t.clone()))
                .collect();
            v.sort_by(|a, b| a.0.cmp(&b.0));
            v
        };
        let id = self.sc;
        self.sc += 1;
        let nombre_fn = format!("hilo_{}", id);

        // Entorno: un arreglo de i64 con el valor de cada captura.
        let n = capturas.len().max(1).to_string();
        let env = self.r();
        self.linea(&format!(
            "{} = call ptr @forja_arreglo_nuevo(i64 {}, i64 0)",
            env, n
        ));
        for (i, (nombre, t)) in capturas.iter().enumerate() {
            let val = self.identificador(nombre)?;
            let x = self.como(&val, T::Int);
            self.linea(&format!(
                "call void @forja_arreglo_fijar(ptr {}, i64 {}, i64 {}, i64 0)",
                env, i, x
            ));
            let _ = t;
        }

        // Cuerpo del hilo en una función aparte.
        let cuerpo_previo = std::mem::take(&mut self.cuerpos);
        let vars_previas = self.vars.clone();
        let prologo_previo = std::mem::take(&mut self.prologo);
        let termina_previo = self.termina;
        let ret_previo = self.ret_actual.clone();
        let etiquetas_previas = std::mem::take(&mut self.etiquetas);
        self.termina = false;
        // El cuerpo devuelve los bits de su `retornar` para `unir()`.
        self.ret_actual = T::Int;
        let ret_dinamico_previo = self.ret_dinamico;
        self.ret_dinamico = true;
        for (i, (nombre, t)) in capturas.iter().enumerate() {
            let slot = self.alloca(t, nombre);
            let p = self.r();
            self.linea(&format!(
                "{} = getelementptr inbounds %ForjaArreglo, ptr %entorno, i32 0, i32 3",
                p
            ));
            let base = self.r();
            self.linea(&format!("{} = load ptr, ptr {}", base, p));
            let ep = self.r();
            self.linea(&format!(
                "{} = getelementptr inbounds i64, ptr {}, i64 {}",
                ep, base, i
            ));
            let crudo = self.r();
            self.linea(&format!("{} = load i64, ptr {}", crudo, ep));
            let valor = self.desde_slot(&crudo, t);
            self.guardar(&slot, valor, t);
            self.vars.insert(
                nombre.clone(),
                Var {
                    slot,
                    t: t.clone(),
                    dudoso: false,
                },
            );
        }
        for s in cuerpo {
            self.sentencia(s)?;
        }
        if !self.termina {
            self.linea("ret i64 0");
        }
        let cuerpo_txt = std::mem::take(&mut self.cuerpos);
        let prologo_txt = std::mem::take(&mut self.prologo);
        self.cuerpos = cuerpo_previo;
        self.vars = vars_previas;
        self.prologo = prologo_previo;
        self.termina = termina_previo;
        self.ret_actual = ret_previo;
        self.ret_dinamico = ret_dinamico_previo;
        self.etiquetas = etiquetas_previas;

        let mut f = String::new();
        use std::fmt::Write as _;
        let _ = writeln!(f, "define internal i64 @{}(ptr %entorno) {{", nombre_fn);
        let _ = writeln!(f, "entry:");
        f.push_str(&prologo_txt);
        f.push_str(&cuerpo_txt);
        let _ = writeln!(f, "}}");
        self.extra.push_str(&f);

        let hilo = self.r();
        self.linea(&format!(
            "{} = call ptr @forja_hilo_lanzar(ptr @{}, ptr {})",
            hilo, nombre_fn, env
        ));
        // El handle viaja como `Entero` (bits del puntero): la casilla de
        // `variable h = hilo { ... }` es un slot sin tipo.
        let bits = self.r();
        self.linea(&format!("{} = ptrtoint ptr {} to i64", bits, hilo));
        Ok(V::Int(bits))
    }

    /// `Variante(a, b)` → objeto `%Enum.X` con tag en el slot 0 y payloads en i64.
    fn construir_variante(&mut self, nombre: &str, args: &[Expresion]) -> Result<V, String> {
        let mut evaluados = Vec::with_capacity(args.len());
        for a in args {
            evaluados.push(self.expr(a)?);
        }
        self.construir_variante_con(nombre, &evaluados)
    }

    /// Igual que [`Self::construir_variante`] pero con valores ya evaluados
    /// (lo usan `Ok`/`Error`/`Algo`/`?`, que no tienen una `Expresion`).
    fn construir_variante_con(&mut self, nombre: &str, args: &[V]) -> Result<V, String> {
        let (en, idx, tipos) = self
            .variantes
            .get(nombre)
            .cloned()
            .ok_or_else(|| format!("variante `{nombre}` desconocida"))?;
        let aridad = tipos.len();
        let max = self
            .enums
            .get(&en)
            .map(|e| e.max_campos)
            .unwrap_or(aridad)
            .max(aridad);
        let bytes = ((1 + max) * 8).to_string();
        let r = self.r();
        self.linea(&format!("{} = call ptr @forja_alloc(i64 {})", r, bytes));
        let p0 = self.r();
        self.linea(&format!(
            "{} = getelementptr inbounds %Enum.{}, ptr {}, i32 0, i32 0",
            p0, en, r
        ));
        self.linea(&format!("store i64 {}, ptr {}", idx, p0));
        for (i, v) in args.iter().enumerate() {
            let x = self.como_slot(v);
            let p = self.r();
            self.linea(&format!(
                "{} = getelementptr inbounds %Enum.{}, ptr {}, i32 0, i32 {}",
                p,
                en,
                r,
                i + 1
            ));
            self.linea(&format!("store i64 {}, ptr {}", x, p));
        }
        Ok(V::Enum(r, en))
    }

    /// `coincidir` sobre un enum: cadena de comparaciones de tag con binding de
    /// los payloads. Los brazos que no retornan siguen después del `fin`.
    fn coincidir(
        &mut self,
        scrutinee: &Expresion,
        brazos: &[crate::ast::BrazoMatch],
    ) -> Result<V, String> {
        // `coincidir (r)` con `r` producido por una función `-> Resultado<T, E>`:
        // el payload se enlaza con esos tipos, no con el `Entero` del preludio.
        let payload_anotado = match scrutinee {
            Expresion::Identificador { nombre, .. } => self.resultado_var.get(nombre).cloned(),
            // `coincidir (ops[i])`: las casillas del arreglo salen del mismo
            // productor que se recordó al declararlo.
            Expresion::Index { objeto, .. } => match objeto.as_ref() {
                Expresion::Identificador { nombre, .. } => self.resultado_var.get(nombre).cloned(),
                _ => None,
            },
            _ => None,
        };
        let v = self.expr(scrutinee)?;
        // `coincidir` sobre un entero: `caso 0` y `caso x` (que enlaza el
        // valor). La VM lo acepta sin `tipo` de por medio (`600`).
        let hay_constructores = brazos
            .iter()
            .any(|b| matches!(&b.patron, crate::ast::Patron::Constructor(..)));
        if !hay_constructores {
            if let V::Int(r) = &v {
                let r = r.clone();
                return self.coincidir_entero(r, brazos);
            }
        }
        let (obj, en) = match v {
            V::Enum(r, e) => (r, e),
            other => {
                // Un enum puede llegar por una casilla sin tipo (parámetro sin
                // anotar, `variable x = …`): los bits del puntero están ahí y el
                // `tipo` lo dicen las variantes de los brazos
                // (`111`/`describir_dir(d)`).
                let en = brazos.iter().find_map(|b| match &b.patron {
                    crate::ast::Patron::Constructor(n, _) => {
                        self.variantes.get(n).map(|(en, _, _)| en.clone())
                    }
                    _ => None,
                });
                match en {
                    Some(en) => (self.como(&other, T::Enum(en.clone())), en),
                    None => {
                        return Err(format!(
                            "`coincidir` espera un valor de `tipo` (enum), no un {}",
                            other.t().nombre()
                        ))
                    }
                }
            }
        };
        // El valor puede ser nulo: `obtener(...)`/`_env(...)` devuelven texto o
        // nulo y `variable x = nulo` deja la casilla en cero. La VM lee el tag
        // sólo si el valor es un objeto y, si no, cae al último brazo; acá un
        // nulo tampoco se desreferencia: el tag queda en -1 (ninguna variante)
        // y el brazo que corre es el por defecto (`caso _`/`caso x`).
        let slot_tag = self.alloca(&T::Int, "coincidir.tag");
        let con_tag = self.bloque("coincidir.tag");
        let sin_tag = self.bloque("coincidir.nulo");
        let tag_listo = self.bloque("coincidir.tag.listo");
        let es_nulo = self.r();
        self.linea(&format!("{} = icmp eq ptr {}, null", es_nulo, obj));
        self.linea(&format!(
            "br i1 {}, label %{}, label %{}",
            es_nulo, sin_tag, con_tag
        ));
        self.etiqueta(&con_tag);
        let ptag = self.r();
        self.linea(&format!(
            "{} = getelementptr inbounds %Enum.{}, ptr {}, i32 0, i32 0",
            ptag, en, obj
        ));
        let leido = self.r();
        self.linea(&format!("{} = load i64, ptr {}", leido, ptag));
        self.linea(&format!("store i64 {}, ptr {}", leido, slot_tag));
        self.linea(&format!("br label %{}", tag_listo));
        self.etiqueta(&sin_tag);
        self.linea(&format!("store i64 -1, ptr {}", slot_tag));
        self.linea(&format!("br label %{}", tag_listo));
        self.etiqueta(&tag_listo);
        let tag = self.r();
        self.linea(&format!("{} = load i64, ptr {}", tag, slot_tag));
        // Los enlaces de los patrones (`caso Ok(r)`) viven sólo dentro del
        // brazo: al salir se restaura el entorno. Si no, un closure posterior
        // los captura y lee slots sin inicializar (`736_perfilado`).
        let vars_previas = self.vars.clone();
        let fin = self.bloque("coincidir.fin");
        let ultimo_brazo = brazos.len().saturating_sub(1);
        for (i_brazo, brazo) in brazos.iter().enumerate() {
            let (variante, subs) = match &brazo.patron {
                crate::ast::Patron::Constructor(n, subs)
                    // La VM trata el ÚLTIMO brazo sin payload llamado
                    // `Ninguno`/`Error` como el caso por defecto (fallthrough):
                    // con un nulo, el tag no matchea ninguna variante y sin esto
                    // el `coincidir` no ejecutaba nada.
                    if i_brazo == ultimo_brazo
                        && subs.is_empty()
                        && matches!(n.as_str(), "Ninguno" | "None" | "Nada" | "Error" | "Err") =>
                {
                    for s in &brazo.cuerpo {
                        self.sentencia(s)?;
                    }
                    continue;
                }
                crate::ast::Patron::Constructor(n, subs) => (n.clone(), subs.clone()),
                crate::ast::Patron::Ignorar => {
                    for s in &brazo.cuerpo {
                        self.sentencia(s)?;
                    }
                    continue;
                }
                crate::ast::Patron::Variable(nombre) => {
                    let slot = self.alloca(&T::Enum(en.clone()), nombre);
                    self.guardar(
                        &slot,
                        V::Enum(obj.clone(), en.clone()),
                        &T::Enum(en.clone()),
                    );
                    self.vars.insert(
                        nombre.clone(),
                        Var {
                            slot,
                            t: T::Enum(en.clone()),
                            dudoso: false,
                        },
                    );
                    for s in &brazo.cuerpo {
                        self.sentencia(s)?;
                    }
                    continue;
                }
                crate::ast::Patron::Literal(_) => continue,
            };
            let idx = self
                .variantes
                .get(&variante)
                .map(|(_, i, _)| *i)
                .ok_or_else(|| format!("variante `{variante}` desconocida"))?;
            let cuerpo = self.bloque("caso");
            let sig = self.bloque("caso.siguiente");
            let c = self.r();
            self.linea(&format!("{} = icmp eq i64 {}, {}", c, tag, idx));
            self.linea(&format!("br i1 {}, label %{}, label %{}", c, cuerpo, sig));
            self.etiqueta(&cuerpo);
            let mut tipos_campo = self
                .variantes
                .get(&variante)
                .map(|(_, _, t)| t.clone())
                .unwrap_or_default();
            // El preludio asume `Ok`/`Algo` = Entero y `Error` = Texto; si la
            // firma del productor dice otra cosa, manda la firma.
            if let Some((t_correcto, t_err)) = &payload_anotado {
                let t = match variante.as_str() {
                    "Ok" | "Algo" => Some(t_correcto.clone()),
                    "Error" => Some(t_err.clone()),
                    _ => None,
                };
                if let Some(t) = t {
                    if let Some(slot) = tipos_campo.first_mut() {
                        *slot = t;
                    } else {
                        tipos_campo.push(t);
                    }
                }
            }
            for (k, sub) in subs.iter().enumerate() {
                if let crate::ast::Patron::Variable(nombre) = sub {
                    let t_campo = tipos_campo.get(k).cloned().unwrap_or(T::Int);
                    let slot = self.alloca(&t_campo, nombre);
                    let pp = self.r();
                    self.linea(&format!(
                        "{} = getelementptr inbounds %Enum.{}, ptr {}, i32 0, i32 {}",
                        pp,
                        en,
                        obj,
                        k + 1
                    ));
                    let val = self.r();
                    self.linea(&format!("{} = load i64, ptr {}", val, pp));
                    let enlazado = self.desde_slot(&val, &t_campo);
                    self.guardar(&slot, enlazado, &t_campo);
                    self.vars.insert(
                        nombre.clone(),
                        Var {
                            slot,
                            t: t_campo,
                            dudoso: false,
                        },
                    );
                }
            }
            for s in &brazo.cuerpo {
                self.sentencia(s)?;
            }
            if !self.termina {
                self.linea(&format!("br label %{}", fin));
            }
            self.etiqueta(&sig);
        }
        self.linea(&format!("br label %{}", fin));
        self.etiqueta(&fin);
        self.vars = vars_previas;
        Ok(V::Int("0".into()))
    }

    /// `coincidir` sobre un `Entero` con patrones literales, `_` y variables.
    fn coincidir_entero(
        &mut self,
        valor: String,
        brazos: &[crate::ast::BrazoMatch],
    ) -> Result<V, String> {
        let vars_previas = self.vars.clone();
        let fin = self.bloque("coincidir.fin");
        for brazo in brazos {
            match &brazo.patron {
                crate::ast::Patron::Literal(e) => {
                    let lit = self.expr(e)?;
                    let b = self.como(&lit, T::Int);
                    let cuerpo = self.bloque("caso");
                    let sig = self.bloque("caso.siguiente");
                    let c = self.r();
                    self.linea(&format!("{} = icmp eq i64 {}, {}", c, valor, b));
                    self.linea(&format!("br i1 {}, label %{}, label %{}", c, cuerpo, sig));
                    self.etiqueta(&cuerpo);
                    for s in &brazo.cuerpo {
                        self.sentencia(s)?;
                    }
                    if !self.termina {
                        self.linea(&format!("br label %{}", fin));
                    }
                    self.etiqueta(&sig);
                }
                crate::ast::Patron::Variable(nombre) => {
                    let slot = self.alloca(&T::Int, nombre);
                    self.guardar(&slot, V::Int(valor.clone()), &T::Int);
                    self.vars.insert(
                        nombre.clone(),
                        Var {
                            slot,
                            t: T::Int,
                            dudoso: true,
                        },
                    );
                    for s in &brazo.cuerpo {
                        self.sentencia(s)?;
                    }
                    if !self.termina {
                        self.linea(&format!("br label %{}", fin));
                    }
                }
                crate::ast::Patron::Ignorar => {
                    for s in &brazo.cuerpo {
                        self.sentencia(s)?;
                    }
                    if !self.termina {
                        self.linea(&format!("br label %{}", fin));
                    }
                }
                crate::ast::Patron::Constructor(..) => {}
            }
        }
        if !self.termina {
            self.linea(&format!("br label %{}", fin));
        }
        self.etiqueta(&fin);
        self.vars = vars_previas;
        Ok(V::Int("0".into()))
    }

    /// `seleccionar`: sondea los canales de los brazos de recepción en orden y
    /// corre el cuerpo del primero que tenga un valor; si ninguno lo tiene,
    /// corre el del `otro`/`tiempo`. El valor lo saca el runtime **una sola
    /// vez** (`forja_seleccionar`), así que dos hilos sondeando el mismo canal
    /// no se roban el mensaje y el `recibir` posterior no se cuelga.
    fn seleccionar(&mut self, brazos: &[crate::ast::BrazoSeleccionar]) -> Result<V, String> {
        // Puntero de cada canal, en el orden de los brazos: el índice que
        // devuelve el runtime es la posición en este arreglo.
        let mut canales: Vec<String> = Vec::new();
        for brazo in brazos {
            let Some((_, recepcion)) = &brazo.recepcion else {
                continue;
            };
            let v = self.expr(&canal_del_brazo(recepcion))?;
            let t = v.t();
            let es_canal = match &t {
                T::Canal => true,
                // `T::Int` es el comodín de la inferencia: un parámetro sin anotar
                // sin evidencia (`correr_cronometro(tx, rx)` llamado desde un
                // `hilo`) guarda los bits del puntero del canal en su casilla.
                T::Int => true,
                // `CanalEmisor`/`CanalReceptor` de std/concurrencia: un nombre de
                // clase que no declaramos es un canal (ver `metodo`).
                T::Clase(n) => !self.clases.contains_key(n),
                _ => false,
            };
            if !es_canal {
                return Err(format!(
                    "`seleccionar` espera un canal en cada brazo de recepción, no un {}",
                    t.nombre()
                ));
            }
            canales.push(self.como(&v, T::Canal));
        }
        // Modo del sondeo: manda el `tiempo` más corto; sin `tiempo`, `otro` no
        // espera; sin ninguno de los dos se espera indefinidamente. Mismo
        // criterio que `desugar::desugar_seleccionar` y la nativa de la VM.
        let con_otro = brazos
            .iter()
            .any(|b| b.recepcion.is_none() && b.timeout_ms == 0);
        let tiempo = brazos
            .iter()
            .filter(|b| b.recepcion.is_none() && b.timeout_ms > 0)
            .map(|b| b.timeout_ms)
            .min();
        let modo: i64 = match tiempo {
            Some(ms) => ms as i64,
            None if con_otro => -1,
            None => 0,
        };
        // Cuerpo del `otro`/`tiempo`: corre cuando ningún canal tenía datos (a lo
        // sumo uno corre, el primero sin recepción).
        let resto: &[crate::ast::Declaracion] = brazos
            .iter()
            .find(|b| b.recepcion.is_none())
            .map(|b| &b.cuerpo[..])
            .unwrap_or(&[]);

        // Sin brazos de recepción no hay nada que sondear: sólo el `otro`/`tiempo`.
        if canales.is_empty() {
            for s in resto {
                self.sentencia(s)?;
            }
            return Ok(V::Nulo);
        }

        // El arreglo de punteros y la casilla del valor van al prólogo: un alloca
        // dentro del bucle crecería la pila en cada vuelta.
        let n = canales.len();
        self.lc += 1;
        let arreglo = format!("%selcanales.{}", self.lc);
        let _ = writeln!(self.prologo, "  {} = alloca [{} x ptr]", arreglo, n);
        for (i, p) in canales.iter().enumerate() {
            let g = self.r();
            self.linea(&format!(
                "{} = getelementptr inbounds [{} x ptr], ptr {}, i64 0, i64 {}",
                g, n, arreglo, i
            ));
            self.linea(&format!("store ptr {}, ptr {}", p, g));
        }
        let valor_slot = self.alloca(&T::Int, "selvalor");
        let idx = self.r();
        self.linea(&format!(
            "{} = call i64 @forja_seleccionar(ptr {}, i64 {}, i64 {}, ptr {})",
            idx, arreglo, n, modo, valor_slot
        ));

        // Cadena de comparaciones del índice contra la posición del brazo.
        let fin = self.bloque("seleccionar.fin");
        let mut pos = 0;
        for brazo in brazos {
            let Some((nombre, _)) = &brazo.recepcion else {
                continue;
            };
            let cuerpo = self.bloque("seleccionar.caso");
            let sig = self.bloque("seleccionar.siguiente");
            let c = self.r();
            self.linea(&format!("{} = icmp eq i64 {}, {}", c, idx, pos));
            pos += 1;
            self.linea(&format!("br i1 {}, label %{}, label %{}", c, cuerpo, sig));
            self.etiqueta(&cuerpo);
            if nombre != "_" {
                let slot = self.alloca(&T::Int, nombre);
                let v = self.r();
                self.linea(&format!("{} = load i64, ptr {}", v, valor_slot));
                self.guardar(&slot, V::Int(v), &T::Int);
                self.vars.insert(
                    nombre.clone(),
                    Var {
                        slot,
                        t: T::Int,
                        dudoso: true,
                    },
                );
                // Por un canal nativo viaja un i64 sin tag: la variable del brazo
                // se imprime y se concatena por su tag del runtime (como la VM).
                self.inciertos.insert(nombre.clone());
            }
            for s in &brazo.cuerpo {
                self.sentencia(s)?;
            }
            if !self.termina {
                self.linea(&format!("br label %{}", fin));
            }
            self.etiqueta(&sig);
        }
        // Cae acá cuando el runtime devolvió -1: el `otro`/`tiempo`.
        for s in resto {
            self.sentencia(s)?;
        }
        if !self.termina {
            self.linea(&format!("br label %{}", fin));
        }
        self.etiqueta(&fin);
        Ok(V::Nulo)
    }

    /// Convierte un valor a la casilla `i64` de un arreglo o mapa: los punteros
    /// viajan como `ptrtoint` (no como el número que "parezca" el texto).
    /// Inverso de [`Self::como_slot`]: reconstruye un valor tipado desde la
    /// casilla i64 de un arreglo, entorno o payload de enum.
    /// Convierte un valor numérico a `Exacto` (Entero → escala 0,
    /// Decimal → escala 10, igual que la VM).
    fn a_exacto(&mut self, v: &V) -> String {
        match v {
            V::Exacto(r) => r.clone(),
            V::Dec(r) => {
                let d = self.r();
                self.linea(&format!("{} = fmul double {}, 10000000000.0", d, r));
                let ancho = self.r();
                self.linea(&format!("{} = fptosi double {} to i128", ancho, d));
                let alto = self.r();
                self.linea(&format!("{} = lshr i128 {}, 64", alto, ancho));
                let alto64 = self.r();
                self.linea(&format!("{} = trunc i128 {} to i64", alto64, alto));
                let bajo = self.r();
                self.linea(&format!("{} = trunc i128 {} to i64", bajo, ancho));
                let e = self.r();
                self.linea(&format!(
                    "{} = call ptr @forja_exacto_nuevo(i64 {}, i64 {}, i64 10)",
                    e, alto64, bajo
                ));
                e
            }
            other => {
                let i = self.como(other, T::Int);
                let e = self.r();
                self.linea(&format!(
                    "{} = call ptr @forja_exacto_desde_entero(i64 {})",
                    e, i
                ));
                e
            }
        }
    }

    pub(super) fn desde_slot(&mut self, crudo: &str, t: &T) -> V {
        match t {
            T::Bool => V::Bool(crudo.to_string()),
            T::Texto => {
                let p = self.r();
                self.linea(&format!("{} = inttoptr i64 {} to ptr", p, crudo));
                V::Texto(p)
            }
            T::Arreglo => {
                let p = self.r();
                self.linea(&format!("{} = inttoptr i64 {} to ptr", p, crudo));
                V::Arreglo(p)
            }
            T::Mapa => {
                let p = self.r();
                self.linea(&format!("{} = inttoptr i64 {} to ptr", p, crudo));
                V::Mapa(p)
            }
            T::Canal => {
                let p = self.r();
                self.linea(&format!("{} = inttoptr i64 {} to ptr", p, crudo));
                V::Canal(p)
            }
            T::Closure => {
                let p = self.r();
                self.linea(&format!("{} = inttoptr i64 {} to ptr", p, crudo));
                V::Closure(p)
            }
            T::Exacto => {
                let p = self.r();
                self.linea(&format!("{} = inttoptr i64 {} to ptr", p, crudo));
                V::Exacto(p)
            }
            T::Enum(c) => {
                let p = self.r();
                self.linea(&format!("{} = inttoptr i64 {} to ptr", p, crudo));
                V::Enum(p, c.clone())
            }
            T::Clase(c) => {
                let p = self.r();
                self.linea(&format!("{} = inttoptr i64 {} to ptr", p, crudo));
                V::Clase(p, c.clone())
            }
            T::Funcion => {
                let p = self.r();
                self.linea(&format!("{} = inttoptr i64 {} to ptr", p, crudo));
                V::Funcion(p)
            }
            T::Dec => {
                let d = self.r();
                self.linea(&format!("{} = sitofp i64 {} to double", d, crudo));
                V::Dec(d)
            }
            T::Nulo => V::Nulo,
            T::Int => V::Int(crudo.to_string()),
        }
    }

    pub(super) fn como_slot(&mut self, v: &V) -> String {
        match v.t() {
            T::Texto
            | T::Arreglo
            | T::Mapa
            | T::Enum(_)
            | T::Canal
            | T::Closure
            | T::Clase(_)
            | T::Funcion => {
                let i = self.r();
                self.linea(&format!("{} = ptrtoint ptr {} to i64", i, v.r()));
                i
            }
            _ => self.como(v, T::Int),
        }
    }

    /// ¿El arreglo guarda textos? Se sabe para los literales de textos y para
    /// lo que devuelve `dividir` (split).
    pub(super) fn arreglo_de_texto(&self, e: &Expresion) -> bool {
        match e {
            Expresion::Arreglo(items) => items
                .first()
                .map(|i| self.tipo_estatico(i) == T::Texto)
                .unwrap_or(false),
            Expresion::LlamadaFuncion { nombre, .. } => nombre == "dividir",
            // `texto.dividir(".")` llega como método.
            Expresion::LlamadaMetodo { metodo, .. } => metodo == "dividir",
            // Variables y campos (`este.elementos`) que se llenaron de textos.
            otro => clave_arreglo(otro)
                .and_then(|k| self.arreglos_texto.get(&k).copied())
                .unwrap_or(false),
        }
    }

    /// `i1` que dice si dos objetos de la misma clase tienen los campos iguales
    /// (`@derive(Igual)`). Un campo que es otra clase derivada se compara igual;
    /// si no deriva, por puntero.
    fn clase_igual(&mut self, a: &str, b: &str, clase: &str, nivel: u32) -> String {
        let campos = self
            .clases
            .get(clase)
            .map(|c| c.campos.clone())
            .unwrap_or_default();
        let mut resultado: Option<String> = None;
        for (i, (_, t)) in campos.iter().enumerate() {
            let pa = self.r();
            self.linea(&format!(
                "{} = getelementptr inbounds %{}, ptr {}, i32 0, i32 {}",
                pa, clase, a, i
            ));
            let pb = self.r();
            self.linea(&format!(
                "{} = getelementptr inbounds %{}, ptr {}, i32 0, i32 {}",
                pb, clase, b, i
            ));
            let va = self.cargar(&pa, t);
            let vb = self.cargar(&pb, t);
            let eq = match t {
                T::Texto => {
                    let r = self.r();
                    self.linea(&format!(
                        "{} = call i64 @forja_texto_igual(ptr {}, ptr {})",
                        r,
                        va.r(),
                        vb.r()
                    ));
                    let c = self.r();
                    self.linea(&format!("{} = icmp ne i64 {}, 0", c, r));
                    c
                }
                T::Dec => {
                    let r = self.r();
                    self.linea(&format!("{} = fcmp oeq double {}, {}", r, va.r(), vb.r()));
                    r
                }
                T::Exacto => {
                    let r = self.r();
                    self.linea(&format!(
                        "{} = call i64 @forja_exacto_comparar(ptr {}, ptr {})",
                        r,
                        va.r(),
                        vb.r()
                    ));
                    let c = self.r();
                    self.linea(&format!("{} = icmp eq i64 {}, 0", c, r));
                    c
                }
                T::Clase(otra) if nivel < 4 && self.derive_igual.contains(otra) => {
                    self.clase_igual(va.r(), vb.r(), otra, nivel + 1)
                }
                _ => {
                    let r = self.r();
                    self.linea(&format!("{} = icmp eq i64 {}, {}", r, va.r(), vb.r()));
                    r
                }
            };
            resultado = Some(match resultado {
                None => eq,
                Some(previo) => {
                    let r = self.r();
                    self.linea(&format!("{} = and i1 {}, {}", r, previo, eq));
                    r
                }
            });
        }
        resultado.unwrap_or_else(|| "true".to_string())
    }

    /// Texto `Clase { campo: valor, … }` de un objeto con `@derive(Mostrar)`.
    /// Los campos se formatean según su tipo; un campo que es a su vez una clase
    /// derivada se formatea recursivamente (hasta 4 niveles).
    pub(super) fn clase_a_texto(&mut self, obj: &str, clase: &str, nivel: u32) -> String {
        let campos = self
            .clases
            .get(clase)
            .map(|c| c.campos.clone())
            .unwrap_or_default();
        let mut texto = self.texto_constante(&format!("{clase} {{ "));
        for (i, (nombre, t)) in campos.iter().enumerate() {
            let etiqueta = if i == 0 {
                format!("{nombre}: ")
            } else {
                format!(", {nombre}: ")
            };
            let etiqueta = self.texto_constante(&etiqueta);
            let p = self.r();
            self.linea(&format!(
                "{} = getelementptr inbounds %{}, ptr {}, i32 0, i32 {}",
                p, clase, obj, i
            ));
            let v = self.cargar(&p, t);
            let valor = match t {
                T::Clase(otra) if nivel < 4 && self.derive_mostrar.contains(otra) => {
                    let r = self.como(&v, T::Clase(otra.clone()));
                    self.clase_a_texto(&r, otra, nivel + 1)
                }
                T::Clase(otra) => self.texto_constante(&format!("<{otra}>")),
                T::Enum(nombre_enum) => self.texto_constante(&format!("<{nombre_enum}>")),
                T::Canal | T::Closure | T::Funcion => self.texto_constante("<objeto>"),
                _ => self.como(&v, T::Texto),
            };
            for trozo in [etiqueta, valor] {
                let r = self.r();
                self.linea(&format!(
                    "{} = call ptr @forja_concat(ptr {}, ptr {})",
                    r, texto, trozo
                ));
                texto = r;
            }
        }
        let cierre = self.texto_constante(" }");
        let r = self.r();
        self.linea(&format!(
            "{} = call ptr @forja_concat(ptr {}, ptr {})",
            r, texto, cierre
        ));
        r
    }

    /// Valor de una casilla i64 leída de `arr`: `Decimal` bit-casteado, `Texto`
    /// como puntero, o entero.
    fn casilla_a_valor(&mut self, v: &str, arr: &Expresion) -> V {
        if self.arreglo_de_funcion(arr) {
            let p = self.r();
            self.linea(&format!("{} = inttoptr i64 {} to ptr", p, v));
            return V::Funcion(p);
        }
        if self.arreglo_de_arreglo(arr) {
            let p = self.r();
            self.linea(&format!(
                "{} = call ptr @forja_arreglo_validar(i64 {})",
                p, v
            ));
            return V::Arreglo(p);
        }
        if self.arreglo_de_dec(arr) {
            let d = self.r();
            self.linea(&format!("{} = bitcast i64 {} to double", d, v));
            return V::Dec(d);
        }
        if self.arreglo_de_texto(arr) {
            let p = self.r();
            self.linea(&format!("{} = inttoptr i64 {} to ptr", p, v));
            return V::Texto(p);
        }
        V::Int(v.to_string())
    }

    /// ¿El arreglo guarda punteros a función (`[sumador, multiplicador]`)?
    pub(super) fn arreglo_de_funcion(&self, e: &Expresion) -> bool {
        match e {
            Expresion::Arreglo(items) => {
                !items.is_empty()
                    && items.iter().all(|i| match i {
                        Expresion::Identificador { nombre, .. } => {
                            self.firmas.contains_key(nombre) || self.externas.contains_key(nombre)
                        }
                        _ => false,
                    })
            }
            otro => clave_arreglo(otro)
                .and_then(|k| self.arreglos_funcion.get(&k).copied())
                .unwrap_or(false),
        }
    }

    /// ¿El arreglo guarda `Decimal` (double bit-casteado en la casilla i64)?
    pub(super) fn arreglo_de_dec(&self, e: &Expresion) -> bool {
        match e {
            Expresion::Arreglo(items) => items.iter().any(|i| self.tipo_estatico(i) == T::Dec),
            otro => clave_arreglo(otro)
                .and_then(|k| self.arreglos_dec.get(&k).copied())
                .unwrap_or(false),
        }
    }

    /// Guarda un valor en la casilla i64 de un arreglo: si el arreglo es de
    /// `Decimal`, el double viaja bit-casteado (y los enteros, convertidos).
    pub(super) fn como_casilla(&mut self, v: &V, decimales: bool) -> String {
        if !decimales {
            // Un decimal en una casilla no-decimal guarda sus bits, no el valor
            // truncado: el tag de la casilla dice que es decimal y lo lee así.
            if v.t() == T::Dec {
                let d = self.como(v, T::Dec);
                let r = self.r();
                self.linea(&format!("{} = bitcast double {} to i64", r, d));
                return r;
            }
            return self.como_slot(v);
        }
        let d = self.como(v, T::Dec);
        let r = self.r();
        self.linea(&format!("{} = bitcast double {} to i64", r, d));
        r
    }

    /// Recuerda que el arreglo guarda arreglos: sus casillas se leen como
    /// punteros validados (`forja_arreglo_validar`), no como enteros.
    pub(super) fn marcar_arreglo_arreglo(&mut self, receptor: &Expresion, valor: &Expresion) {
        if self.tipo_estatico(valor) == T::Arreglo {
            if let Some(k) = clave_arreglo(receptor) {
                self.arreglos_arreglo.insert(k, true);
            }
        }
    }

    /// ¿El arreglo guarda arreglos en sus casillas?
    pub(super) fn arreglo_de_arreglo(&self, e: &Expresion) -> bool {
        match e {
            Expresion::Arreglo(items) => items
                .first()
                .map(|i| self.tipo_estatico(i) == T::Arreglo)
                .unwrap_or(false),
            otro => clave_arreglo(otro)
                .and_then(|k| self.arreglos_arreglo.get(&k).copied())
                .unwrap_or(false),
        }
    }

    /// Recuerda que el arreglo guarda textos (para leer sus casillas como
    /// punteros) y marca su `tipo` en el runtime (para imprimirlo/repr).
    pub(super) fn marcar_arreglo_texto(
        &mut self,
        receptor: &Expresion,
        arr: &str,
        valor: &Expresion,
    ) {
        if self.tipo_estatico(valor) != T::Texto {
            return;
        }
        if let Some(k) = clave_arreglo(receptor) {
            self.arreglos_texto.insert(k, true);
        }
        let p = self.r();
        self.linea(&format!(
            "{} = getelementptr inbounds %ForjaArreglo, ptr {}, i32 0, i32 2",
            p, arr
        ));
        self.linea(&format!("store i64 1, ptr {}", p));
    }

    pub(super) fn imprimir(&mut self, arg: &Expresion) -> Result<(), String> {
        // `escribir(m[clave])`: la casilla del mapa puede guardar un Texto o un
        // número (el i64 no lo dice); el runtime elige con el tag de la entrada.
        if let Some(r) = self.mapa_index_a_texto(arg)? {
            self.linea(&format!("call void @forja_imprimir_texto(ptr {})", r));
            return Ok(());
        }
        if self.incierto(arg) {
            // El slot dice «arreglo/texto» pero puede guardar un número: lo
            // resuelve el runtime, igual que la VM.
            let v = self.expr(arg)?;
            let dato = self.como_slot(&v);
            let p = self.r();
            self.linea(&format!("{} = inttoptr i64 {} to ptr", p, dato));
            self.linea(&format!("call void @forja_imprimir_dinamico(ptr {})", p));
            return Ok(());
        }
        let v = self.expr(arg)?;
        match v.t() {
            T::Bool => {
                let r = self.como(&v, T::Bool);
                self.linea(&format!("call void @forja_imprimir_booleano(i64 {})", r));
            }
            T::Dec => {
                let r = self.como(&v, T::Dec);
                self.linea(&format!("call void @forja_imprimir_decimal(double {})", r));
            }
            T::Texto => {
                let r = self.como(&v, T::Texto);
                self.linea(&format!("call void @forja_imprimir_texto(ptr {})", r));
            }
            T::Nulo => self.linea("call void @forja_imprimir_nulo()"),
            // `Resultado`/`Opcion` y los `tipo` del usuario son objetos con el
            // nombre del tipo: la VM imprime `<Nombre>` (ni variante ni payload).
            T::Enum(c) => {
                let texto = self.texto_constante(&format!("<{c}>"));
                self.linea(&format!("call void @forja_imprimir_texto(ptr {})", texto));
            }
            T::Arreglo => {
                let r = self.como(&v, T::Arreglo);
                self.linea(&format!("call void @forja_imprimir_arreglo(ptr {})", r));
            }
            T::Mapa => {
                let r = self.como(&v, T::Mapa);
                self.linea(&format!("call void @forja_imprimir_mapa(ptr {})", r));
            }
            T::Exacto => {
                let e = self.como(&v, T::Exacto);
                let r = self.r();
                self.linea(&format!("{} = call ptr @forja_exacto_a_texto(ptr {})", r, e));
                self.linea(&format!("call void @forja_imprimir_texto(ptr {})", r));
            }
            // `@derive(Mostrar)`: `Clase { campo: valor, … }` como la VM.
            T::Clase(c) if self.derive_mostrar.contains(&c) => {
                let obj = self.como(&v, T::Clase(c.clone()));
                let texto = self.clase_a_texto(&obj, &c, 0);
                self.linea(&format!("call void @forja_imprimir_texto(ptr {})", texto));
            }
            // Un objeto sin `@derive(Mostrar)` es `<Clase>` en la VM.
            T::Clase(c) => {
                let texto = self.texto_constante(&format!("<{c}>"));
                self.linea(&format!("call void @forja_imprimir_texto(ptr {})", texto));
            }
            // Una closure es un objeto de la clase `Closure`.
            T::Closure => {
                let texto = self.texto_constante("<Closure>");
                self.linea(&format!("call void @forja_imprimir_texto(ptr {})", texto));
            }
            // El canal nativo es simétrico (emisor y receptor son el mismo
            // puntero): no se puede distinguir `<CanalEmisor>` de
            // `<CanalReceptor>`. Una `funcion` imprimiría su nombre.
            T::Canal => {
                return Err(
                    "`escribir` de un canal no está soportado en la ruta LLVM: el canal nativo no distingue emisor de receptor"
                        .into(),
                )
            }
            T::Funcion => {
                return Err(
                    "`escribir` de una función no está soportado en la ruta LLVM".into(),
                )
            }
            T::Int => {
                // `T::Int` es el comodín de la inferencia: puede ser un número,
                // un texto o un arreglo. Se imprime por su tag (como la VM).
                let r = self.como(&v, T::Int);
                let p = self.r();
                self.linea(&format!("{} = inttoptr i64 {} to ptr", p, r));
                self.linea(&format!("call void @forja_imprimir_dinamico(ptr {})", p));
            }
        }
        Ok(())
    }

    // ── objetos ──────────────────────────────────────────────────────────

    /// Escribe un campo: directo si el receptor es de una clase conocida,
    /// por tag si no tiene tipo estático.
    fn fijar_campo(&mut self, receptor: &V, campo: &str, valor: &V) -> Result<(), String> {
        match receptor {
            V::Clase(obj, clase) => {
                let obj = obj.clone();
                let clase = clase.clone();
                let idx = self.indice_campo(&clase, campo)?;
                let t = self.tipo_campo(&clase, campo)?;
                // Campo sin tipo cuyo tipo quedó en el comodín `Entero`: guarda los
                // bits del valor, sin coaccionar (`109`: el texto se volvía 0).
                let dudoso = t == T::Int
                    && self
                        .clases
                        .get(&clase)
                        .map(|c| c.dudosos.contains(campo))
                        .unwrap_or(false);
                let r = if dudoso {
                    self.como_dudoso(valor)
                } else {
                    self.como(valor, t.clone())
                };
                let p = self.r();
                self.linea(&format!(
                    "{} = getelementptr inbounds %{}, ptr {}, i32 0, i32 {}",
                    p, clase, obj, idx
                ));
                self.linea(&format!("store {} {}, ptr {}", t.llvm().to_llvm_ir(), r, p));
                Ok(())
            }
            // `mapa.campo = v` es azúcar de `mapa["campo"] = v`.
            V::Mapa(m) => {
                let m = m.clone();
                let ks = self.texto_constante(campo);
                let x = self.como_casilla(valor, valor.t() == T::Dec);
                let tag = tag_de_casilla(valor);
                self.linea(&format!(
                    "call void @forja_mapa_fijar_texto(ptr {}, ptr {}, i64 {}, i64 {})",
                    m, ks, x, tag
                ));
                Ok(())
            }
            otro => self.despacho_campo_fijar(otro, campo, valor),
        }
    }

    fn indice_campo(&self, clase: &str, campo: &str) -> Result<usize, String> {
        let c = self
            .clases
            .get(clase)
            .ok_or_else(|| format!("clase `{clase}` desconocida"))?;
        c.campos
            .iter()
            .position(|(n, _)| n == campo)
            .ok_or_else(|| format!("la clase `{clase}` no tiene el campo `{campo}`"))
    }

    fn tipo_campo(&self, clase: &str, campo: &str) -> Result<T, String> {
        let c = self
            .clases
            .get(clase)
            .ok_or_else(|| format!("clase `{clase}` desconocida"))?;
        c.campos
            .iter()
            .find(|(n, _)| n == campo)
            .map(|(_, t)| t.clone())
            .ok_or_else(|| format!("la clase `{clase}` no tiene el campo `{campo}`"))
    }

    fn campo_obtener(&mut self, obj: &str, clase: &str, campo: &str) -> Result<V, String> {
        let idx = self.indice_campo(clase, campo)?;
        let t = self.tipo_campo(clase, campo)?;
        let p = self.r();
        self.linea(&format!(
            "{} = getelementptr inbounds %{}, ptr {}, i32 0, i32 {}",
            p, clase, obj, idx
        ));
        Ok(self.cargar(&p, &t))
    }

    fn instanciar(&mut self, clase: &str, args: &[Expresion]) -> Result<V, String> {
        let informacion = self
            .clases
            .get(clase)
            .cloned()
            // El parser nombra al constructor `constructor` o `nuevo` según la
            // versión; se aceptan ambos.
            .map(|c| {
                (
                    c.campos.len(),
                    c.metodos
                        .iter()
                        .find(|(n, _, _)| n == "constructor" || n == "nuevo")
                        .map(|(n, params, _)| (n.clone(), params.clone())),
                )
            })
            .ok_or_else(|| format!("clase `{clase}` desconocida"))?;
        let (n, ctor) = informacion;
        let bytes = (n.max(1) * 8).to_string();
        let r = self.r();
        self.linea(&format!("{} = call ptr @forja_alloc(i64 {})", r, bytes));
        // Tag de la clase en la cabecera del objeto (lo consulta despacho).
        let tag = self.clases.get(clase).map(|c| c.tag).unwrap_or(0);
        self.linea(&format!(
            "call void @forja_clase_tag_poner(ptr {}, i64 {})",
            r, tag
        ));
        // `nuevo Caja { campo: valor }`: el parser lo entrega como un mapa con
        // los campos por nombre (sin constructor). Antes se ignoraba y los
        // campos quedaban en cero (`721`: `persona = 0 (0)`).
        if let Some(Expresion::Mapa(pares)) = args.first().filter(|_| args.len() == 1) {
            for (clave, valor) in pares {
                let campo = match clave {
                    Expresion::LiteralTexto(s) => s.clone(),
                    _ => {
                        return Err("`nuevo Clase { … }` necesita nombres de campo literales".into())
                    }
                };
                let idx = self.indice_campo(clase, &campo)?;
                let t = self.tipo_campo(clase, &campo)?;
                let v = self.expr(valor)?;
                let x = self.como(&v, t.clone());
                let p = self.r();
                self.linea(&format!(
                    "{} = getelementptr inbounds %{}, ptr {}, i32 0, i32 {}",
                    p, clase, r, idx
                ));
                self.linea(&format!("store {} {}, ptr {}", t.llvm().to_llvm_ir(), x, p));
            }
            return Ok(V::Clase(r, clase.to_string()));
        }
        if let Some((ctor, params)) = ctor {
            let mut lista = vec![format!("ptr {}", r)];
            for (i, a) in args.iter().enumerate() {
                let v = self.expr(a)?;
                let t = params.get(i).cloned().unwrap_or_else(|| v.t());
                // Constructor de una clase genérica (`constructor(a: A)`).
                let crudo = self
                    .params_dinamicos
                    .contains(&format!("{clase}::{ctor}:{i}"));
                let x = if crudo {
                    self.como_slot(&v)
                } else {
                    self.como(&v, t.clone())
                };
                lista.push(format!("{} {}", t.llvm().to_llvm_ir(), x));
            }
            self.linea(&format!(
                "call void @{}_{}({})",
                clase,
                ctor,
                lista.join(", ")
            ));
        }
        Ok(V::Clase(r, clase.to_string()))
    }

    fn llamada_metodo(
        &mut self,
        objeto: &Expresion,
        metodo: &str,
        argumentos: &[Expresion],
    ) -> Result<V, String> {
        // `modulo.fn(args)`: un módulo no es un valor. Sus funciones viven
        // planas en `firmas` (el loader las inlinea sin prefijo), así que la
        // llamada es a `metodo` con los argumentos tal cual: sin receptor.
        if let Expresion::Identificador { nombre, .. } = objeto {
            let es_valor = self.vars.contains_key(nombre)
                || self.firmas.contains_key(nombre)
                || self.clases.contains_key(nombre)
                || self.variantes.contains_key(nombre);
            if !es_valor {
                if self.firmas.contains_key(metodo) || es_builtin(metodo) {
                    return self.llamada(metodo, argumentos);
                }
                // `modulo.metodo(obj, args)` con el método de una clase (la
                // stdlib expone así `websocket.enviar_texto(ws, "hola")`): el
                // primer argumento es el receptor.
                if let Some((primero, resto)) = argumentos.split_first() {
                    return self.llamada_metodo(primero, metodo, resto);
                }
            }
        }
        // `self.encapsulado.enviar(x)` llega del parser como el método
        // "encapsulado.enviar" sobre `self`: se reescribe como el acceso al
        // campo y la llamada real sobre él.
        if let Some((campo, resto)) = metodo.split_once('.') {
            let acceso = Expresion::AccesoMiembro {
                objeto: Box::new(objeto.clone()),
                miembro: campo.to_string(),
            };
            return self.llamada_metodo(&acceso, resto, argumentos);
        }
        // Un método declarado por la clase del receptor gana sobre el azúcar de
        // primitivos: `arbol.contiene(x)` no es `texto.contiene(x)`.
        let es_metodo_de_clase = match self.tipo_estatico(objeto) {
            T::Clase(c) => self
                .clases
                .get(&c)
                .map(|cl| cl.metodos.iter().any(|(m, _, _)| m == metodo))
                .unwrap_or(false),
            _ => false,
        };
        // Métodos de primitivos: `arr.empujar(x)`, `s.longitud()`, `n.absoluto()`
        // son `empujar(arr, x)`, `longitud(s)`, `absoluto(n)`.
        // `r1.es_ok()` con `es_ok` una `funcion` libre (stdlib incluida).
        let es_funcion_libre = self.firmas.contains_key(metodo);
        if !es_metodo_de_clase && (es_builtin(metodo) || metodo == "absoluto" || es_funcion_libre) {
            let mut args = Vec::with_capacity(argumentos.len() + 1);
            args.push(objeto.clone());
            args.extend(argumentos.iter().cloned());
            return self.llamada(metodo, &args);
        }
        // Canal tipado con un nombre de clase que no declaramos
        // (`CanalEmisor`/`CanalReceptor` de std/concurrencia): es un canal.
        let estatico = self.tipo_estatico(objeto);
        let clase_desconocida = match &estatico {
            T::Clase(n) => !self.clases.contains_key(n),
            _ => false,
        };
        if clase_desconocida
            && matches!(
                metodo,
                "enviar" | "recibir" | "try_recibir" | "intentar_recibir"
            )
        {
            let cargado = self.expr(objeto)?;
            let c = self.como(&cargado, T::Canal);
            if metodo == "enviar" {
                let v = match argumentos.first() {
                    Some(a) => self.expr(a)?,
                    None => return Err("`enviar` necesita un argumento".into()),
                };
                let x = self.como_slot(&v);
                self.linea(&format!(
                    "call void @forja_canal_enviar(ptr {}, i64 {})",
                    c, x
                ));
                return Ok(V::Nulo);
            }
            if metodo == "try_recibir" || metodo == "intentar_recibir" {
                let r = self.r();
                self.linea(&format!(
                    "{} = call i64 @forja_canal_intentar(ptr {})",
                    r, c
                ));
                return Ok(V::Int(r));
            }
            let r = self.r();
            self.linea(&format!("{} = call i64 @forja_canal_recibir(ptr {})", r, c));
            return Ok(V::Int(r));
        }
        let receptor = self.expr(objeto)?;
        // `unir`/`enviar`/`recibir` sin tipo estatico: solo si ninguna clase los
        // declara (un decorador con `enviar(mensaje)` no es un canal).
        let lo_declara_una_clase = self
            .clases
            .values()
            .any(|cl| cl.metodos.iter().any(|(m, _, _)| m == metodo));
        // `h.unir()`: el handle del hilo viaja en una casilla sin tipo (`hilo`
        // devuelve sus bits), asi que no hay clase que lo declare.
        if metodo == "unir"
            && argumentos.is_empty()
            && !lo_declara_una_clase
            && !matches!(receptor, V::Clase(..))
        {
            let h = self.como(&receptor, T::Canal);
            let r = self.r();
            self.linea(&format!("{} = call i64 @forja_hilo_unir(ptr {})", r, h));
            return Ok(V::Int(r));
        }
        // Canal sin tipo estatico: el metodo se resuelve por el nombre.
        let es_metodo_canal = matches!(
            metodo,
            "enviar" | "recibir" | "try_recibir" | "intentar_recibir"
        );
        if es_metodo_canal && !lo_declara_una_clase && !matches!(receptor, V::Clase(..)) {
            let c = match &receptor {
                V::Canal(c) => c.clone(),
                otro => self.como(otro, T::Canal),
            };
            match metodo {
                "enviar" => {
                    let v = match argumentos.first() {
                        Some(a) => self.expr(a)?,
                        None => return Err("`enviar` necesita un argumento".into()),
                    };
                    let x = self.como_slot(&v);
                    self.linea(&format!(
                        "call void @forja_canal_enviar(ptr {}, i64 {})",
                        c, x
                    ));
                    return Ok(V::Nulo);
                }
                "try_recibir" | "intentar_recibir" => {
                    let r = self.r();
                    self.linea(&format!(
                        "{} = call i64 @forja_canal_intentar(ptr {})",
                        r, c
                    ));
                    return Ok(V::Int(r));
                }
                _ => {
                    let r = self.r();
                    self.linea(&format!("{} = call i64 @forja_canal_recibir(ptr {})", r, c));
                    return Ok(V::Int(r));
                }
            }
        }
        // Canal: `e.enviar(v)` / `r.recibir()`.
        if let V::Canal(c) = &receptor {
            let c = c.clone();
            match metodo {
                "enviar" => {
                    let v = match argumentos.first() {
                        Some(a) => self.expr(a)?,
                        None => return Err("`enviar` necesita un argumento".into()),
                    };
                    let x = self.como(&v, T::Int);
                    self.linea(&format!(
                        "call void @forja_canal_enviar(ptr {}, i64 {})",
                        c, x
                    ));
                    return Ok(V::Nulo);
                }
                "recibir" => {
                    let r = self.r();
                    self.linea(&format!("{} = call i64 @forja_canal_recibir(ptr {})", r, c));
                    return Ok(V::Int(r));
                }
                "try_recibir" | "intentar_recibir" => {
                    let r = self.r();
                    self.linea(&format!(
                        "{} = call i64 @forja_canal_intentar(ptr {})",
                        r, c
                    ));
                    return Ok(V::Int(r));
                }
                otro => {
                    return Err(format!(
                        "el canal no tiene el método `{otro}` (sólo enviar/recibir/try_recibir)"
                    ))
                }
            }
        }
        let (obj, clase) = match receptor {
            V::Clase(r, c) => (r, c),
            // Un campo/parámetro sin anotar guarda objetos de cualquier clase:
            // el método se resuelve en tiempo de ejecución por el tag.
            otro => return self.despacho_dinamico(&otro, metodo, argumentos),
        };
        let firmas = self
            .clases
            .get(&clase)
            .map(|c| c.metodos.clone())
            .unwrap_or_default();
        let (params, ret) = firmas
            .iter()
            .find(|(n, _, _)| n == metodo)
            .map(|(_, p, r)| (p.clone(), r.clone()))
            .ok_or_else(|| format!("la clase `{clase}` no tiene el método `{metodo}`"))?;
        let mut lista = vec![format!("ptr {}", obj)];
        for (i, a) in argumentos.iter().enumerate() {
            let v = self.expr(a)?;
            let t = params.get(i).cloned().unwrap_or_else(|| v.t());
            // Parámetro `T` de un método genérico: los bits tal cual.
            let crudo = self
                .params_dinamicos
                .contains(&format!("{clase}::{metodo}:{i}"));
            let x = if crudo {
                self.como_slot(&v)
            } else {
                self.como(&v, t.clone())
            };
            lista.push(format!("{} {}", t.llvm().to_llvm_ir(), x));
        }
        let r = self.r();
        if matches!(ret, T::Nulo) {
            self.linea(&format!(
                "call void @{}_{}({})",
                clase,
                metodo,
                lista.join(", ")
            ));
            return Ok(V::Nulo);
        }
        self.linea(&format!(
            "{} = call {} @{}_{}({})",
            r,
            ret.llvm().to_llvm_ir(),
            clase,
            metodo,
            lista.join(", ")
        ));
        // Mismo mapa que `cargar`: si el metodo devuelve un `tipo`, un mapa o
        // un canal, el valor no es un `Entero` (una casilla `i64` guardaba un
        // puntero y clang rechazaba el modulo, `200_todo_junto`).
        Ok(match &ret {
            T::Dec => V::Dec(r),
            T::Texto => V::Texto(r),
            T::Arreglo => V::Arreglo(r),
            T::Mapa => V::Mapa(r),
            T::Exacto => V::Exacto(r),
            T::Enum(c) => V::Enum(r, c.clone()),
            T::Canal => V::Canal(r),
            T::Closure => V::Closure(r),
            T::Clase(c) => V::Clase(r, c.clone()),
            T::Funcion => V::Funcion(r),
            T::Nulo => V::Nulo,
            T::Bool => V::Bool(r),
            T::Int => V::Int(r),
        })
    }

    /// Despacho dinámico de un método: el receptor no tiene tipo estático (un
    /// campo o parámetro sin anotar que guarda objetos de varias clases), así que
    /// la clase se decide en ejecución por el tag de la palabra 0 del objeto.
    ///
    /// shortcut: el `switch` lista todas las clases que declaran el método y
    /// unifica el tipo de retorno (`Entero` y punteros comparten `i64`); con
    /// muchas implementaciones el código crece. Upgrade: vtable por (rasgo,
    /// clase) con la firma del rasgo.
    fn despacho_dinamico(
        &mut self,
        receptor: &V,
        metodo: &str,
        argumentos: &[Expresion],
    ) -> Result<V, String> {
        let mut candidatas: Vec<(u64, String, Vec<T>, T)> = self
            .clases
            .iter()
            .filter_map(|(n, c)| {
                c.metodos
                    .iter()
                    .find(|(m, _, _)| m == metodo)
                    .map(|(_, p, r)| (c.tag, n.clone(), p.clone(), r.clone()))
            })
            .collect();
        candidatas.sort_by_key(|(tag, ..)| *tag);
        if candidatas.is_empty() {
            return Err(format!(
                "`{metodo}` no es método de ninguna clase y el receptor no tiene tipo estático: anotá el tipo concreto o compilá con la VM"
            ));
        }
        let retornos: Vec<T> = candidatas.iter().map(|(_, _, _, r)| r.clone()).collect();
        let Some(ret) = unificar_retorno(&retornos) else {
            return Err(format!(
                "despacho dinámico de `{metodo}`: las implementaciones devuelven tipos que no comparten representación ({}); anotá el tipo de retorno o compilá con la VM",
                candidatas
                    .iter()
                    .map(|(_, c, _, r)| format!("{c} → {}", r.nombre()))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        };
        // Los argumentos se evalúan una sola vez, antes del `switch`.
        let valores: Vec<V> = argumentos
            .iter()
            .map(|a| self.expr(a))
            .collect::<Result<_, _>>()?;
        let tags: Vec<u64> = candidatas.iter().map(|(t, ..)| *t).collect();
        let mut d = self.abrir_despacho(
            receptor,
            &tags,
            &ret,
            &format!("método `{metodo}` llamado sobre un objeto nulo"),
        );
        let casos = d.casos.clone();
        for ((_, clase, params, ret_c), caso) in candidatas.iter().zip(&casos) {
            self.etiqueta(caso);
            let mut lista = vec![format!("ptr {}", d.obj)];
            for (i, v) in valores.iter().enumerate() {
                let t = params.get(i).cloned().unwrap_or_else(|| v.t());
                lista.push(format!("{} {}", t.llvm().to_llvm_ir(), self.como(v, t)));
            }
            if matches!(ret_c, T::Nulo) {
                self.linea(&format!(
                    "call void @{}_{}({})",
                    clase,
                    metodo,
                    lista.join(", ")
                ));
            } else {
                let r = self.r();
                self.linea(&format!(
                    "{} = call {} @{}_{}({})",
                    r,
                    ret_c.llvm().to_llvm_ir(),
                    clase,
                    metodo,
                    lista.join(", ")
                ));
                // Cada implementación convierte su retorno a la representación
                // común (`Entero` y puntero comparten `i64`).
                let valor = valor_desde(&r, ret_c);
                self.guardar_despacho(&mut d, &valor, &ret);
            }
            self.linea(&format!("br label %{}", d.fin));
        }
        Ok(self.cerrar_despacho(
            d,
            &ret,
            &format!("el objeto no implementa el método `{metodo}`"),
        ))
    }

    /// Despacho dinámico de un **campo** de un receptor sin tipo estático: cada
    /// clase ubica sus campos distinto, así que el índice sale del tag.
    fn despacho_campo_obtener(&mut self, receptor: &V, campo: &str) -> Result<V, String> {
        let mut candidatas = self.campos_candidatos(campo);
        candidatas.sort_by_key(|(t, ..)| *t);
        if candidatas.is_empty() {
            // Ninguna clase declara `campo`: es el azúcar de punto sobre un mapa
            // (`solicitud.tipo_contenido`). Se resuelve por tag en runtime, como
            // `solicitud["tipo_contenido"]`.
            let p = self.como_slot(receptor);
            let ptr = self.r();
            self.linea(&format!("{} = inttoptr i64 {} to ptr", ptr, p));
            let ks = self.texto_constante(campo);
            let k = self.r();
            self.linea(&format!("{} = ptrtoint ptr {} to i64", k, ks));
            let r = self.r();
            self.linea(&format!(
                "{} = call i64 @forja_indice_dinamico(ptr {}, i64 {})",
                r, ptr, k
            ));
            return Ok(V::Int(r));
        }
        let tipos: Vec<T> = candidatas.iter().map(|(_, _, _, t)| t.clone()).collect();
        let Some(ret) = unificar_retorno(&tipos) else {
            return Err(format!(
                "acceso dinámico a `{campo}`: las clases le dan tipos que no comparten representación ({}); anotá el tipo o compilá con la VM",
                candidatas
                    .iter()
                    .map(|(_, c, _, t)| format!("{c} → {}", t.nombre()))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        };
        let tags: Vec<u64> = candidatas.iter().map(|(t, ..)| *t).collect();
        let mut d = self.abrir_despacho(
            receptor,
            &tags,
            &ret,
            &format!("acceso a `{campo}` sobre un objeto nulo"),
        );
        let casos = d.casos.clone();
        for ((_, clase, idx, t), caso) in candidatas.iter().zip(&casos) {
            self.etiqueta(caso);
            let p = self.r();
            self.linea(&format!(
                "{} = getelementptr inbounds %{}, ptr {}, i32 0, i32 {}",
                p, clase, d.obj, idx
            ));
            let v = self.cargar(&p, t);
            self.guardar_despacho(&mut d, &v, &ret);
            self.linea(&format!("br label %{}", d.fin));
        }
        Ok(self.cerrar_despacho(d, &ret, &format!("el objeto no tiene el campo `{campo}`")))
    }

    /// Escritura de un campo sobre un receptor sin tipo estático.
    fn despacho_campo_fijar(&mut self, receptor: &V, campo: &str, valor: &V) -> Result<(), String> {
        let mut candidatas = self.campos_candidatos(campo);
        candidatas.sort_by_key(|(t, ..)| *t);
        if candidatas.is_empty() {
            // Azúcar de punto sobre un mapa: `c[k] = v` por tag.
            let c = self.como_slot(receptor);
            let ptr = self.r();
            self.linea(&format!("{} = inttoptr i64 {} to ptr", ptr, c));
            let ks = self.texto_constante(campo);
            let k = self.r();
            self.linea(&format!("{} = ptrtoint ptr {} to i64", k, ks));
            let x = self.como_casilla(valor, valor.t() == T::Dec);
            let tag = tag_de_casilla(valor);
            self.linea(&format!(
                "call void @forja_contenedor_fijar(ptr {}, i64 {}, i64 {}, i64 {})",
                ptr, k, x, tag
            ));
            return Ok(());
        }
        let tags: Vec<u64> = candidatas.iter().map(|(t, ..)| *t).collect();
        let d = self.abrir_despacho(
            receptor,
            &tags,
            &T::Nulo,
            &format!("escritura de `{campo}` sobre un objeto nulo"),
        );
        for ((_, clase, idx, t), caso) in candidatas.iter().zip(&d.casos) {
            self.etiqueta(caso);
            let x = self.como(valor, t.clone());
            let p = self.r();
            self.linea(&format!(
                "{} = getelementptr inbounds %{}, ptr {}, i32 0, i32 {}",
                p, clase, d.obj, idx
            ));
            self.linea(&format!("store {} {}, ptr {}", t.llvm().to_llvm_ir(), x, p));
            self.linea(&format!("br label %{}", d.fin));
        }
        self.cerrar_despacho(
            d,
            &T::Nulo,
            &format!("el objeto no tiene el campo `{campo}`"),
        );
        Ok(())
    }

    /// (tag, clase, índice en el layout, tipo) de cada clase que declara `campo`.
    fn campos_candidatos(&self, campo: &str) -> Vec<(u64, String, usize, T)> {
        self.clases
            .iter()
            .filter_map(|(n, c)| {
                c.campos
                    .iter()
                    .position(|(cn, _)| cn == campo)
                    .map(|i| (c.tag, n.clone(), i, c.campos[i].1.clone()))
            })
            .collect()
    }

    /// Prólogo del despacho por tag: nulidad, carga del tag y `switch` a una
    /// etiqueta por candidata (más un bloque para el tag desconocido).
    fn abrir_despacho(
        &mut self,
        receptor: &V,
        tags: &[u64],
        ret: &T,
        mensaje_nulo: &str,
    ) -> Despacho {
        // Como la VM: método/campo sobre nulo o sobre un tag sin método/campo
        // es un no-op que devuelve el valor cero del tipo (no aborta).
        let _ = mensaje_nulo;
        let obj = self.como(receptor, T::Arreglo); // puntero opaco al objeto
                                                   // El slot del resultado (en cero) se aloca en el bloque dominante, antes
                                                   // del salto: las ramas de nulo/tag desconocido también llegan a `fin`.
        let slot = if matches!(ret, T::Nulo) {
            None
        } else {
            let s = self.alloca(ret, "despacho.res");
            self.linea(&format!(
                "store {} {}, ptr {}",
                ret.llvm().to_llvm_ir(),
                cero(ret),
                s
            ));
            Some(s)
        };
        let nulo = self.r();
        self.linea(&format!("{} = icmp eq ptr {}, null", nulo, obj));
        let error = self.bloque("despacho.nulo");
        let con_tag = self.bloque("despacho.tag");
        let fin = self.bloque("despacho.fin");
        self.linea(&format!(
            "br i1 {}, label %{}, label %{}",
            nulo, error, con_tag
        ));
        self.etiqueta(&error);
        self.linea(&format!("br label %{}", fin));
        self.etiqueta(&con_tag);
        let tag = self.r();
        self.linea(&format!("{} = call i64 @forja_clase_tag(ptr {})", tag, obj));
        let desconocido = self.bloque("despacho.sin_clase");
        let casos: Vec<String> = tags.iter().map(|_| self.bloque("despacho.caso")).collect();
        let ramas: Vec<String> = tags
            .iter()
            .zip(&casos)
            .map(|(t, c)| format!("i64 {}, label %{}", t, c))
            .collect();
        self.linea(&format!(
            "switch i64 {}, label %{} [ {} ]",
            tag,
            desconocido,
            ramas.join(" ")
        ));
        Despacho {
            obj,
            fin,
            desconocido,
            casos,
            slot,
        }
    }

    /// Guarda el valor de una rama en el slot común del despacho.
    fn guardar_despacho(&mut self, d: &mut Despacho, valor: &V, ret: &T) {
        if let Some(s) = &d.slot {
            let x = self.como(valor, ret.clone());
            self.linea(&format!(
                "store {} {}, ptr {}",
                ret.llvm().to_llvm_ir(),
                x,
                s
            ));
        }
    }

    /// Cierre del despacho: une las ramas, devuelve el valor guardado y deja el
    /// bloque del «tag desconocido» (aborta con mensaje).
    fn cerrar_despacho(&mut self, d: Despacho, ret: &T, mensaje_sin_clase: &str) -> V {
        self.etiqueta(&d.fin);
        let salida = self.bloque("despacho.salida");
        self.linea(&format!("br label %{}", salida));
        self.etiqueta(&d.desconocido);
        let _ = mensaje_sin_clase;
        self.linea(&format!("br label %{}", salida));
        self.etiqueta(&salida);
        // El load va en el bloque de salida (lo dominan todas las ramas; antes
        // estaba en `fin` y `desconocido` también saltaba a `salida`).
        match d.slot {
            Some(ref s) => self.cargar(s, ret),
            None => V::Nulo,
        }
    }
}

/// Estado del despacho por tag entre `abrir_despacho` y `cerrar_despacho`.
struct Despacho {
    /// Puntero al objeto (ya convertido a `ptr`).
    obj: String,
    /// Etiqueta donde se unen las ramas.
    fin: String,
    /// Etiqueta del tag desconocido.
    desconocido: String,
    /// Una etiqueta por candidata, en el mismo orden que los tags del switch.
    casos: Vec<String>,
    /// Alloca del resultado (`None` si el despacho no devuelve valor).
    slot: Option<String>,
}

/// Reconstruye un `V` a partir del valor ya convertido a `t`.
fn valor_desde(r: &str, t: &T) -> V {
    match t {
        T::Bool => V::Bool(r.to_string()),
        T::Dec => V::Dec(r.to_string()),
        T::Texto => V::Texto(r.to_string()),
        T::Arreglo => V::Arreglo(r.to_string()),
        T::Mapa => V::Mapa(r.to_string()),
        T::Exacto => V::Exacto(r.to_string()),
        T::Enum(c) => V::Enum(r.to_string(), c.clone()),
        T::Canal => V::Canal(r.to_string()),
        T::Closure => V::Closure(r.to_string()),
        T::Clase(c) => V::Clase(r.to_string(), c.clone()),
        T::Funcion => V::Funcion(r.to_string()),
        T::Nulo => V::Nulo,
        T::Int => V::Int(r.to_string()),
    }
}

/// Canal de un brazo de `seleccionar`: `rx` o `rx.recibir()` → `rx`. Mismo
/// criterio que `desugar::expr_canal` (la VM ve el mismo canal).
fn canal_del_brazo(e: &Expresion) -> Expresion {
    match e {
        Expresion::LlamadaMetodo { objeto, metodo, .. } if es_recepcion(metodo) => {
            (**objeto).clone()
        }
        Expresion::AccesoMiembro { objeto, miembro } if es_recepcion(miembro) => (**objeto).clone(),
        otra => otra.clone(),
    }
}

fn es_recepcion(nombre: &str) -> bool {
    matches!(
        nombre,
        "recibir" | "recv" | "receive" | "try_recibir" | "intentar_recibir"
    )
}

/// ¿El valor de la expresión es una **suposición** de la inferencia? Pasa con
/// el elemento de un arreglo que vive en un campo (`este.matriz[i]`): el código
/// asume que la casilla guarda un arreglo, pero puede guardar un entero o un
/// texto. La VM decide por el valor del momento; acá esos accesos van al runtime.
fn elemento_de_campo_contenedor(e: &Expresion) -> bool {
    match e {
        Expresion::Index { objeto, .. } => {
            matches!(objeto.as_ref(), Expresion::AccesoMiembro { .. })
        }
        _ => false,
    }
}

impl Lowering {
    /// ¿El valor de `e` hay que tratarlo por su tag del runtime?
    pub(super) fn incierto(&self, e: &Expresion) -> bool {
        match e {
            Expresion::Identificador { nombre, .. } => self.inciertos.contains(nombre),
            // Un literal heterogéneo tiene casillas de tipos distintos: sus
            // lecturas no pueden decidir el tipo por la posición.
            Expresion::Arreglo(items) => {
                let texto = items.iter().any(|i| self.tipo_estatico(i) == T::Texto);
                texto && items.iter().any(|i| self.tipo_estatico(i) != T::Texto)
            }
            Expresion::Grupo(g) => self.incierto(g),
            // Elemento de un arreglo de un campo, o algo que salió de ahí.
            Expresion::Index { objeto, .. } => {
                elemento_de_campo_contenedor(e) || self.incierto(objeto)
            }
            // `-> T` (genérico sin especializar): devuelve los bits, el tipo se
            // resuelve por tag al usarlo. Con la clase del receptor en la clave,
            // una especialización con `-> Booleano` no cae acá.
            Expresion::LlamadaMetodo { objeto, metodo, .. } => match self.tipo_estatico(objeto) {
                T::Clase(c) => self.metodos_param.contains(&format!("{c}::{metodo}")),
                // Receptor sin tipo: puede ser cualquiera, se sigue tratando por tag.
                _ => self
                    .metodos_param
                    .iter()
                    .any(|k| k.ends_with(&format!("::{metodo}"))),
            },
            Expresion::LlamadaFuncion { nombre, .. }
                if self.funciones_param.contains(nombre.as_str()) =>
            {
                true
            }
            // Una closure devuelve un i64 sin tipo declarado: puede ser un
            // número o un puntero a texto/arreglo (ver `crear_closure`).
            Expresion::LlamadaFuncion { nombre, .. } => {
                // `leer()` devuelve `nulo` al final de la entrada.
                nombre == "leer"
                    || self
                        .vars
                        .get(nombre)
                        .map(|v| v.t == T::Closure)
                        .unwrap_or(false)
            }
            _ => false,
        }
    }

    /// `m[clave]` como Texto con el tag de la casilla (booleano, decimal, nulo
    /// o texto): el slot del índice dice `Entero` y no alcanza. `None` si la
    /// expresión no es un índice sobre un mapa.
    fn mapa_index_a_texto(&mut self, e: &Expresion) -> Result<Option<String>, String> {
        let (objeto, indice, dinamico) = match e {
            Expresion::Index { objeto, indice } if self.tipo_estatico(objeto) == T::Mapa => {
                (objeto, indice, false)
            }
            // Contenedor sin tipo estático (el payload de `Ok(...)` de
            // `json.parsear`, que declara `Resultado<Texto, …>`): decide el tag
            // en runtime, con la casilla y su tag.
            Expresion::Index { objeto, indice }
                if matches!(self.tipo_estatico(objeto), T::Texto | T::Int)
                    && self.tipo_estatico(indice) == T::Texto =>
            {
                (objeto, indice, true)
            }
            _ => return Ok(None),
        };
        let mapa = self.expr(objeto)?;
        if dinamico {
            let p = self.como_slot(&mapa);
            let ptr = self.r();
            self.linea(&format!("{} = inttoptr i64 {} to ptr", ptr, p));
            let iv = self.expr(indice)?;
            let k = self.como_slot(&iv);
            let r = self.r();
            self.linea(&format!(
                "{} = call ptr @forja_indice_a_texto_dinamico(ptr {}, i64 {})",
                r, ptr, k
            ));
            return Ok(Some(r));
        }
        let m = self.como(&mapa, T::Mapa);
        let iv = self.expr(indice)?;
        let r = self.r();
        if iv.t() == T::Texto {
            let ks = self.como(&iv, T::Texto);
            self.linea(&format!(
                "{} = call ptr @forja_mapa_valor_a_texto_texto(ptr {}, ptr {})",
                r, m, ks
            ));
        } else {
            let ki = self.como_slot(&iv);
            self.linea(&format!(
                "{} = call ptr @forja_mapa_valor_a_texto_i64(ptr {}, i64 {})",
                r, m, ki
            ));
        }
        Ok(Some(r))
    }

    /// `m[clave]` (o contenedor dinámico) como entero respetando el tag de la
    /// casilla: `a_entero(m["x"])` no puede leer los bits de un Texto como i64.
    fn mapa_index_a_entero(&mut self, e: &Expresion) -> Result<Option<String>, String> {
        let (objeto, indice, dinamico) = match e {
            Expresion::Index { objeto, indice } if self.tipo_estatico(objeto) == T::Mapa => {
                (objeto, indice, false)
            }
            Expresion::Index { objeto, indice }
                if matches!(self.tipo_estatico(objeto), T::Texto | T::Int)
                    && self.tipo_estatico(indice) == T::Texto =>
            {
                (objeto, indice, true)
            }
            _ => return Ok(None),
        };
        let mapa = self.expr(objeto)?;
        if dinamico {
            let p = self.como_slot(&mapa);
            let ptr = self.r();
            self.linea(&format!("{} = inttoptr i64 {} to ptr", ptr, p));
            let iv = self.expr(indice)?;
            let k = self.como_slot(&iv);
            let r = self.r();
            self.linea(&format!(
                "{} = call i64 @forja_indice_a_entero_dinamico(ptr {}, i64 {})",
                r, ptr, k
            ));
            return Ok(Some(r));
        }
        let m = self.como(&mapa, T::Mapa);
        let iv = self.expr(indice)?;
        let r = self.r();
        if iv.t() == T::Texto {
            let ks = self.como(&iv, T::Texto);
            self.linea(&format!(
                "{} = call i64 @forja_mapa_valor_a_entero_texto(ptr {}, ptr {})",
                r, m, ks
            ));
        } else {
            let ki = self.como_slot(&iv);
            self.linea(&format!(
                "{} = call i64 @forja_mapa_valor_a_entero_i64(ptr {}, i64 {})",
                r, m, ki
            ));
        }
        Ok(Some(r))
    }

    /// `"" + v` con el tag del runtime (arreglo → repr, texto → tal cual,
    /// escalar → número), como la VM.
    fn a_texto_dinamico(&mut self, v: &V) -> String {
        let dato = self.como_slot(v);
        let p = self.r();
        self.linea(&format!("{} = inttoptr i64 {} to ptr", p, dato));
        let r = self.r();
        self.linea(&format!(
            "{} = call ptr @forja_a_texto_dinamico(ptr {})",
            r, p
        ));
        r
    }
}

/// Tag del valor guardado en la casilla de un contenedor (`ForjaPar.valor_tag`):
/// 0 escalar, 1 texto, 2 nulo, 3 booleano, 4 decimal (ver `runtime.c`).
/// Tag de la casilla de un arreglo: si el arreglo se guarda en decimal, los
/// bits de la casilla son un `double` (`1`/`0` para booleano, `nulo` para el
/// centinela). Si no, el tag lo dice el valor.
pub(super) fn tag_casilla(v: &V, decimales: bool) -> &'static str {
    if decimales {
        match v.t() {
            T::Nulo => "2",
            T::Bool => "3",
            _ => "4",
        }
    } else {
        tag_de_casilla(v)
    }
}

pub(super) fn tag_de_casilla(v: &V) -> &'static str {
    match v.t() {
        T::Texto => "1",
        T::Nulo => "2",
        T::Bool => "3",
        T::Dec => "4",
        _ => "0",
    }
}

/// Clave con la que se recuerda el tipo de un arreglo: el nombre de la variable
/// o la ruta del campo (`este.elementos`).
fn clave_arreglo(e: &Expresion) -> Option<String> {
    match e {
        Expresion::Identificador { nombre, .. } => Some(nombre.clone()),
        Expresion::AccesoMiembro { objeto, miembro } => {
            Some(format!("{}.{}", clave_arreglo(objeto)?, miembro))
        }
        Expresion::Grupo(g) => clave_arreglo(g),
        _ => None,
    }
}

/// ¿El nombre es un builtin que acepta el receptor como primer argumento?
/// Lo usa el azúcar de métodos (`arr.empujar(x)` → `empujar(arr, x)`).
fn es_builtin(nombre: &str) -> bool {
    matches!(
        nombre,
        "longitud"
            | "len"
            | "largo"
            | "a_texto"
            | "a_entero"
            | "a_numero"
            | "a_decimal"
            | "a_flotante"
            | "tiempo_ms"
            | "tiempo_actual"
            | "fijar_tiempo"
            | "proveer_entrada"
            | "asegurar_salida"
            | "indice_de"
            | "subcadena"
            | "a_mayusculas"
            | "a_minusculas"
            | "contiene"
            | "empieza_con"
            | "termina_con"
            | "reservar"
            | "reservar_capacidad"
            | "intentar_reservar"
            | "repetir_arreglo"
            | "arreglo_relleno"
            | "empujar"
            | "intentar_empujar"
            | "intentar_fijar"
            | "intentar_concatenar"
            | "dividir"
            | "recortar"
            | "reemplazar"
            | "a_codigo"
            | "a_caracter"
            | "unir_elementos"
            | "escribir_linea"
            | "esperar"
            | "dormir"
            | "obtener"
    )
}
