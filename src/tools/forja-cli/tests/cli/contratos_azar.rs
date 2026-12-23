//! `forja contratos`: contraejemplos deterministas a `asegura`.

use std::process::Command;

fn correr_contratos(fuente: &str) -> std::process::Output {
    let forja = env!("CARGO_BIN_EXE_forja");
    let directorio = std::env::temp_dir().join(format!(
        "forja_contratos_azar_{}_{}",
        std::process::id(),
        fuente.len()
    ));
    let _ = std::fs::remove_dir_all(&directorio);
    std::fs::create_dir_all(&directorio).unwrap();
    let fa = directorio.join("caso.fa");
    std::fs::write(&fa, fuente).unwrap();
    Command::new(forja)
        .arg("contratos")
        .arg(&fa)
        .current_dir(&directorio)
        .output()
        .unwrap()
}

#[test]
fn detecta_postcondicion_violada() {
    let out = correr_contratos(
        "funcion f(x: Entero) -> Entero\n    asegura resultado > 0, \"positivo\"\n{\n    retornar x - 1\n}\n",
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(!out.status.success());
    assert!(stdout.contains("viola un contrato"), "salida: {stdout}");
    assert!(stdout.contains("f("), "salida: {stdout}");
}

#[test]
fn postcondicion_verdadera_pasa() {
    let out = correr_contratos(
        "funcion f(x: Entero) -> Entero\n    asegura resultado >= 0, \"no negativo\"\n{\n    si (x < 0) { retornar -x }\n    retornar x\n}\n",
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "stdout: {stdout}");
    assert!(
        stdout.contains("sin violar asegura") || stdout.contains("demostrado simbólicamente"),
        "salida: {stdout}"
    );
}

#[test]
fn demuestra_postcondicion_valida_simbolicamente() {
    let out = correr_contratos(
        "funcion abs2(x: Entero) -> Entero\n    asegura resultado >= 0, \"no negativo\"\n{\n    si (x < 0) { retornar -x }\n    retornar x\n}\n",
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "stdout: {stdout}");
    assert!(
        stdout.contains("demostrado simbólicamente"),
        "salida: {stdout}"
    );
}

#[test]
fn demuestra_postcondicion_falsa_simbolicamente() {
    let out = correr_contratos(
        "funcion malo(x: Entero) -> Entero\n    requiere x > 0, \"positivo\"\n    asegura resultado < 0, \"imposible\"\n{\n    retornar x + 1\n}\n",
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(!out.status.success());
    assert!(
        stdout.contains("demostrado falso simbólicamente"),
        "salida: {stdout}"
    );
}

#[test]
fn reduce_el_contraejemplo_hacia_cero() {
    let out = correr_contratos(
        "funcion f(x: Entero) -> Entero\n    asegura resultado >= 0, \"no negativo\"\n{\n    retornar x - 5\n}\n",
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(!out.status.success());
    assert!(stdout.contains("f(0)"), "debe achicar a f(0): {stdout}");
}

#[test]
fn resuelve_imports_locales() {
    let forja = env!("CARGO_BIN_EXE_forja");
    let directorio =
        std::env::temp_dir().join(format!("forja_contratos_import_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directorio);
    std::fs::create_dir_all(&directorio).unwrap();
    std::fs::write(
        directorio.join("util.fa"),
        "funcion factor() -> Entero { retornar 2 }\n",
    )
    .unwrap();
    let fa = directorio.join("caso.fa");
    std::fs::write(
        &fa,
        "importar \"util\"\nfuncion doble(x: Entero) -> Entero\n    asegura resultado == x + x, \"doble\"\n{\n    retornar x * 2\n}\n",
    )
    .unwrap();
    let out = Command::new(forja)
        .arg("contratos")
        .arg(&fa)
        .current_dir(&directorio)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "salida: {stdout}");
    assert!(
        stdout.contains("demostrado simbólicamente") || stdout.contains("sin violar asegura"),
        "salida: {stdout}"
    );
}

#[test]
fn resuelve_std_desde_el_directorio_actual_si_el_archivo_es_temporal() {
    let forja = env!("CARGO_BIN_EXE_forja");
    let directorio_temporal =
        std::env::temp_dir().join(format!("forja_contratos_std_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directorio_temporal);
    std::fs::create_dir_all(&directorio_temporal).unwrap();
    let fa = directorio_temporal.join("caso.fa");
    std::fs::write(
        &fa,
        "importar \"std/colecciones\"\nfuncion doble(x: Entero) -> Entero\n    asegura resultado == x + x, \"doble\"\n{\n    retornar x * 2\n}\n",
    )
    .unwrap();
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let out = Command::new(forja)
        .arg("contratos")
        .arg(&fa)
        .current_dir(&repo)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "stdout: {stdout}\nstderr: {stderr}");
    assert!(
        stdout.contains("demostrado simbólicamente") || stdout.contains("sin violar asegura"),
        "salida: {stdout}"
    );
}

#[test]
fn demuestra_postcondicion_con_anterior() {
    let out = correr_contratos(
        "funcion duplicar(x: Entero) -> Entero\n    requiere x > 0\n    asegura resultado == anterior(x) * 2, \"el doble\"\n{\n    retornar x * 2\n}\n",
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "salida: {stdout}");
    assert!(
        stdout.contains("demostrado simbólicamente"),
        "salida: {stdout}"
    );
}

#[test]
fn no_ensucia_la_salida_con_el_nivel_superior_del_archivo() {
    let out = correr_contratos(
        "funcion f(x: Entero) -> Entero\n    asegura resultado > 0, \"positivo\"\n{\n    retornar x - 1\n}\nimprimir(\"RUIDO_DE_NIVEL_SUPERIOR\")\n",
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(!out.status.success());
    assert!(stdout.contains("viola un contrato"), "salida: {stdout}");
    assert!(
        !stdout.contains("RUIDO_DE_NIVEL_SUPERIOR"),
        "no debe volcar la salida del nivel superior: {stdout}"
    );
}

#[test]
fn avisa_precondicion_contradictoria() {
    let out = correr_contratos(
        "funcion f(x: Entero) -> Entero\n    requiere x > 5\n    requiere x < 3\n    asegura resultado == x\n{\n    retornar x\n}\n",
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("precondición contradictoria"),
        "salida: {stdout}"
    );
}

#[test]
fn demuestra_con_mientras_de_tope_constante() {
    let out = correr_contratos(
        "funcion suma5(n: Entero) -> Entero\n    requiere n >= 0\n    asegura resultado >= 0, \"no negativo\"\n{\n    variable s = 0\n    variable i = 0\n    mientras (i < 5) { s = s + n; i = i + 1 }\n    retornar s\n}\n",
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "salida: {stdout}");
    assert!(
        stdout.contains("demostrado simbólicamente"),
        "salida: {stdout}"
    );
}

#[test]
fn demuestra_con_para_y_repetir_constantes() {
    let out = correr_contratos(
        "funcion suma_para(n: Entero) -> Entero\n    requiere n >= 0\n    asegura resultado >= 0, \"no negativo\"\n{\n    variable s = 0\n    para (variable i = 0; i < 5; i = i + 1) { s = s + n }\n    retornar s\n}\n\nfuncion suma_repetir(n: Entero) -> Entero\n    requiere n >= 0\n    asegura resultado >= 0, \"no negativo\"\n{\n    variable s = 0\n    repetir (4) { s = s + n }\n    retornar s\n}\n",
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "salida: {stdout}");
    assert!(
        stdout.matches("demostrado simbólicamente").count() >= 2,
        "salida: {stdout}"
    );
}

#[test]
fn demuestra_desigualdad_con_precondicion() {
    let out = correr_contratos(
        "funcion identidad(x: Entero) -> Entero\n    requiere x != 0, \"distinto de cero\"\n    asegura resultado != 0, \"sigue distinto de cero\"\n{\n    retornar x\n}\n",
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "salida: {stdout}");
    assert!(
        stdout.contains("demostrado simbólicamente"),
        "salida: {stdout}"
    );
}

#[test]
fn anterior_sobre_parametro_reasignado_no_se_demuestra() {
    let out = correr_contratos(
        "funcion f(x: Entero) -> Entero\n    requiere x > 0\n    asegura resultado == anterior(x), \"igual al original\"\n{\n    x = x + 1\n    retornar x\n}\n",
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(!out.status.success(), "salida: {stdout}");
    assert!(
        stdout.contains("viola") || stdout.contains("demostrado falso"),
        "salida: {stdout}"
    );
}

#[test]
fn demuestra_postcondicion_con_parametro_mutado_y_anterior() {
    let out = correr_contratos(
        "funcion inc(x: Entero) -> Entero\n    requiere x > 0\n    asegura x == anterior(x) + 1, \"crece uno\"\n    asegura resultado == x, \"devuelve x\"\n{\n    x = x + 1\n    retornar x\n}\n",
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "salida: {stdout}");
    assert!(
        stdout.contains("demostrado simbólicamente"),
        "salida: {stdout}"
    );
}
