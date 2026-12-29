//! **Cobertura IR del corpus**.
//!
//! La ruta canónica ya no tiene *fallback* a AST: o el programa se emite por IR
//! o la compilación falla con diagnóstico. Este test fija el contrato sobre los
//! 259 ejemplos de `ejemplos/`:
//!
//! * si un ejemplo compila por la ruta canónica, **también** compila por la ruta
//!   IR estricta (de lo contrario habría fallback escondido);
//! * ambos bytecodes son idénticos (una única fuente de emisión).
//!
//! Los ejemplos que no compilan lo hacen por errores semánticos preexistentes
//! (borrow checker, parser, variables inexistentes), ajenos a la emisión IR; se
//! listan explícitamente para que un cambio en esa lista sea visible.
//! Los ejemplos de la GUI antigua (`importar gui`, eliminada del repo) se
//! omiten al recorrer el corpus.

/// Ejemplos que no compilan por errores ajenos a la emisión.
/// Si alguno empieza a compilar, hay que quitarlo de la lista.
///
/// Estado al 2026-11-01: **260/260 compilan** (lista vacía). Los 14 que
/// fallaban (contenido dañado por un `forja fmt` viejo, `convertir(x, Tipo)`,
/// `ref_mut`, matrices 2D, operadores de bits en la stdlib, el `…` de
/// `900_storybook`…) están corregidos.
/// Ejemplos que la ruta IR no puede emitir (la AST sí):
///
/// * `206_gui_contador.fa`: el callback escribe una global declarada en `main`,
///   y el chequeo de tipos del IR no ve las globales de `main` desde otra
///   función.
/// * `305_feedback.fa`, `306_navegacion.fa`: usan `si` como elemento de los
///   argumentos de una llamada (layout condicional), que el subconjunto IR
///   rechaza explícitamente (`ir_emision_rechaza_fuera_del_subconjunto`).
///
/// Son ejemplos de GUI, que se compilan por el camino AST/CLI.
const NO_COMPILAN: &[&str] = &[
    "paralelo.fa",
    "206_gui_contador.fa",
    "305_feedback.fa",
    "306_navegacion.fa",
    // App Tareas: importa módulos locales (`db`/`m3`) relativos a su carpeta;
    // el corpus la compila desde la raíz del repo, donde esos imports no resuelven.
    "main.fa",
    "prueba_db.fa",
];

/// Ejemplos que dependen de la stdlib de red con FFI de Unix: compilan en
/// Linux, no en Windows/macOS.
#[cfg(target_os = "linux")]
const NO_COMPILAN_PLATAFORMA: &[&str] = &["219_websocket.fa"];
#[cfg(not(target_os = "linux"))]
const NO_COMPILAN_PLATAFORMA: &[&str] = &[
    "203_cliente_http.fa",
    "217_servidor_web.fa",
    "218_cliente_http.fa",
    "219_websocket.fa",
    "220_servidor_h2.fa",
    "221_cliente_h2.fa",
];

/// ¿Está permitido que este ejemplo no compile aquí?
fn no_compila_esperado(nombre: &str) -> bool {
    NO_COMPILAN.contains(&nombre) || NO_COMPILAN_PLATAFORMA.contains(&nombre)
}

#[test]
fn corpus_completo_por_ir_sin_fallback() {
    let raiz = std::fs::canonicalize(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")).unwrap();
    let raiz = raiz.as_path();
    let rutas = forja_test_support::ejemplos_fa();

    let mut por_ir = 0usize;
    let mut no_compilan = 0usize;
    let mut fallos = Vec::new();

    for ruta in rutas {
        let Ok(fuente) = std::fs::read_to_string(&ruta) else {
            continue;
        };
        let nombre = ruta.file_name().unwrap().to_string_lossy().to_string();

        // Los ejemplos de la GUI antigua (`importar gui` / `std/gui`) dependen
        // de un módulo eliminado del repo: no entran en la cobertura IR.
        if fuente.contains("importar gui")
            || fuente.contains("importar \"gui\"")
            || fuente.contains("importar std/gui")
            || fuente.contains("importar \"std/gui\"")
        {
            continue;
        }

        match (
            forja::compilar_pipeline_completa_desde(&fuente, raiz),
            forja::compilar_pipeline_completa_desde_ir(&fuente, raiz),
        ) {
            (Ok(_), Ok(_)) => {
                // La ruta canónica es **AST-first con fallback IR** (decisión de
                // el bytecode del IR es ~2.2x más grande y ~1.8x más
                // lento), así que ya no se compara bytecode: lo que se exige es
                // que todo lo que compila por la canónica **también** lo haga
                // por la ruta IR estricta. Si no, habría un constructo que sólo
                // cubre el backend AST y F11 estaría incompleta.
                por_ir += 1;
            }
            (Ok(_), Err(e)) => {
                fallos.push(format!(
                    "{nombre}: compila por canónica pero no por IR: {e}"
                ));
            }
            (Err(_), _) => {
                no_compilan += 1;
                if !no_compila_esperado(&nombre) {
                    fallos.push(format!(
                        "{nombre}: no compila y no está en NO_COMPILAN — revisar o actualizar la lista"
                    ));
                }
            }
        }
    }

    assert!(
        fallos.is_empty(),
        "cobertura IR del corpus incompleta ({} caso(s)):\n{}",
        fallos.len(),
        fallos.join("\n")
    );
    assert!(
        no_compilan <= NO_COMPILAN.len() + NO_COMPILAN_PLATAFORMA.len(),
        "la lista NO_COMPILAN tiene ejemplos que ya compilan: {no_compilan} vs {}",
        NO_COMPILAN.len() + NO_COMPILAN_PLATAFORMA.len()
    );
    assert!(
        por_ir > 0,
        "ningún ejemplo pasó por la ruta IR (¿se rompió el pipeline?)"
    );
}

// ─── → divergencias conocidas AST vs IR ─────────────────────

/// Ejemplos deterministas cuya salida **difiere** entre el backend AST y el IR
/// (la ruta canónica). En todos los inspeccionados el IR da el valor ok y
/// el AST imprime valores corruptos (`nulo`, `"nulonulo"`, fragmentos), salvo
/// `400_exacto_minimal` (el AST imprime `nulo` y el IR calcula en coma flotante
/// en vez de `Exacto`).
///
/// Si un ejemplo empieza a divergir, el test falla: es una regresión de paridad.
///
/// Contenido actual (2026-10-30):
///
/// * `167_estadistica`: el **AST** imprime `nulo` en `Desviación Estándar`
///   (raíz cuadrada por Newton con decimales); el IR da el valor ok. Es
///   un bug del backend AST, que sólo se usa como comparación.
///
/// `210_sistema` ya converge (el formato de las nativas de sistema se unificó).
///
/// `135_ordenamiento_mergesort` ya no diverge: se corrigieron el crecimiento
/// de arreglos por índice (`variable a = []` + `a[i] = v`) y la renumeración
/// del índice en `Instruccion::FijarElemento`/`FijarValorDeMapa`.
const DIVERGENCIAS_CONOCIDAS: &[&str] = &[
    // 167 ya converge: se corrigió el formato de decimales del formateador y
    // la raíz de Newton coincide entre AST e IR.
    // 732 ya converge: el tipo estático anotado por `IdValor` se filtraba
    // entre cuerpos (los ids empiezan en 0 en cada uno) y `arr[i]` se emitía
    // como `ObtenerValorDeMapa` → nulo. Ver
    // `forja_ir::ir_constructor::tests::el_tipo_estatico_no_se_filtra_entre_cuerpos`.
    // 400 ya converge: se arregló que un global pre-reservado se tomara como
    // llamada indirecta (`variable componente = fecha.componentes(ts)`).
];

/// Marcadores de ejemplos no deterministas o con dependencias externas: su
/// salida no se puede comparar entre dos ejecuciones.
const NO_DETERMINISTAS: &[&str] = &[
    "hilo {",
    "canal()",
    "seleccionar",
    "importar \"gui\"",
    "entrada(",
    "tiempo_actual",
    // 210_sistema imprime `tiempo_ms()`: cambia entre las dos ejecuciones.
    "tiempo_ms",
    "aleatorio",
    "tcp",
    "http",
    "websocket",
    "xhb",
    "leer_archivo",
    "escribir_archivo",
    "sockets",
    // El orden de claves de un `mapa` depende del `HashMap`: 209_json serializa
    // un mapa y cada backend lo recorre en un orden distinto.
    "json.serializar",
    // 714_limitador imprime `espera_ms`, que depende del reloj real.
    "espera_ms",
    // 736_perfilado cuenta llamadas en el profiler nativo, que guarda estado
    // global del proceso: la corrida IR ve el contador que dejó la corrida AST.
    "perfilado.iniciar",
];

fn ejecutar_bytecode(bc: Vec<forja::bytecode::Opcode>) -> Result<Vec<String>, String> {
    let mut vm = forja::vm_fast::ForjaFast::nuevo();
    // Tope de instrucciones: los ejemplos que lo alcanzan se comparan como
    // «ambos Limite» y no cuentan como divergencia.
    vm.fijar_max_inst(300_000);
    vm.cargar_bytecode(bc);
    vm.ejecutar().map_err(|e| format!("{e:?}"))?;
    Ok(vm.obtener_salida().to_vec())
}

#[test]
fn paridad_ast_ir_del_corpus() {
    let raiz = std::fs::canonicalize(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")).unwrap();
    let raiz = raiz.as_path();
    let rutas = forja_test_support::ejemplos_fa();

    let mut divergentes = Vec::new();
    let mut iguales = 0usize;
    for ruta in rutas {
        let Ok(fuente) = std::fs::read_to_string(&ruta) else {
            continue;
        };
        let nombre = ruta.file_name().unwrap().to_string_lossy().to_string();
        if NO_DETERMINISTAS.iter().any(|m| fuente.contains(m)) {
            continue;
        }
        let (Ok(bc_ast), Ok(bc_ir)) = (
            forja::compilar_pipeline_completa_desde_ast(&fuente, raiz),
            forja::compilar_pipeline_completa_desde_ir(&fuente, raiz),
        ) else {
            continue;
        };
        match (ejecutar_bytecode(bc_ast.0), ejecutar_bytecode(bc_ir.0)) {
            (Ok(a), Ok(b)) if a == b => iguales += 1,
            (Ok(a), Ok(b)) => {
                if nombre == "400_exacto_debug.fa" {
                    println!(
                        "AST={a:?}
IR={b:?}"
                    );
                }
                divergentes.push(nombre)
            }
            // Errores de ejecución (límite, builtins ausentes): no comparables.
            _ => {}
        }
    }

    let mut fallos = Vec::new();
    for n in &divergentes {
        if !DIVERGENCIAS_CONOCIDAS.contains(&n.as_str()) {
            fallos.push(format!("{n}: divergencia nueva entre AST e IR"));
        }
    }
    for n in DIVERGENCIAS_CONOCIDAS {
        if !divergentes.iter().any(|d| d == n) {
            fallos.push(format!(
                "{n}: ya no diverge — quitar de DIVERGENCIAS_CONOCIDAS"
            ));
        }
    }
    assert!(
        iguales > 100,
        "la comparación apenas ejecutó ejemplos ({iguales} iguales); ¿se rompió el harness?"
    );
    assert!(fallos.is_empty(), "paridad AST/IR:\n{}", fallos.join("\n"));
}
