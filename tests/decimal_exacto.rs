//! Exactitud de extremo a extremo de los decimales exactos (`Exacto`).
//!
//! Contexto: el lexer decidía `LiteralExacto` recién con más de 15 decimales, así
//! que `variable x: Exacto = 12.34` entraba como f64 y arrastraba el error
//! binario (el mismo bug clásico de `new BigDecimal(0.1)` en Java). Estos tests
//! fijan el comportamiento ok: los dígitos salen del fuente.

use forja_test_support::ejecutar;

fn salida(fuente: &str) -> Vec<String> {
    ejecutar(fuente).unwrap_or_else(|e| panic!("no ejecutó: {e}\n{fuente}"))
}

#[test]
fn suma_de_centavos_es_exacta() {
    // 0.01 sumado 100 veces debe dar exactamente 1.0000000000000000.
    // Antes daba 1.0000000000000007 y la comparación daba falso.
    let salida = salida(
        r#"
variable cent: Exacto = 0.01
variable acum: Exacto = 0.0
variable i = 0
mientras (i < 100) {
    acum = acum + cent
    i = i + 1
}
variable uno: Exacto = 1.0
escribir(acum)
escribir(acum == uno)
"#,
    );
    assert_eq!(salida, vec!["1.00", "verdadero"], "salida: {salida:?}");
}

#[test]
fn multiplicacion_por_diez_conserva_la_escala() {
    let salida = salida(
        r#"
variable precio: Exacto = 12.34
variable total = precio * 10
variable esperado: Exacto = 123.40
escribir(total == esperado)
"#,
    );
    assert_eq!(salida, vec!["verdadero"], "salida: {salida:?}");
}

#[test]
fn literal_largo_sigue_siendo_exacto() {
    let salida = salida(
        r#"
variable x: Exacto = 1234567890123456789.123456789012345678
escribir(x)
"#,
    );
    assert_eq!(salida, vec!["1234567890123456789.123456789012345678"]);
}

#[test]
fn decimal_binario_conserva_su_comportamiento() {
    // El tipo Decimal es f64 a propósito: no se toca.
    let salida = salida("escribir(0.1 + 0.2)");
    assert_eq!(salida, vec!["0.30000000000000004"]);
}

#[test]
fn exacto_y_decimal_no_se_mezclan_sin_conversion() {
    // Un Exacto sigue siendo Exacto en la aritmética: 0.1 + 0.2 exacto da 0.3.
    let salida = salida(
        r#"
variable a: Exacto = 0.1
variable b: Exacto = 0.2
escribir(a + b)
"#,
    );
    assert_eq!(salida, vec!["0.3"], "salida: {salida:?}");
}

#[test]
fn expresion_entera_en_contexto_exacto_no_pasa_por_f64() {
    // El tipo declarado se propaga a los literales de toda la expresión:
    // 0.1 + 0.2 se suma como Exacto (0.3), no como f64 (0.30000000000000004).
    let salida = salida(
        r#"
variable a: Exacto = 0.1 + 0.2
variable b: Exacto = 0.3
escribir(a)
escribir(a == b)
"#,
    );
    assert_eq!(salida, vec!["0.3", "verdadero"], "salida: {salida:?}");
}

#[test]
fn asignacion_a_variable_exacta_convierte() {
    let salida = salida(
        r#"
variable saldo: Exacto = 0.0
saldo = 12.34
variable esperado: Exacto = 12.34
escribir(saldo == esperado)
"#,
    );
    assert_eq!(salida, vec!["verdadero"], "salida: {salida:?}");
}

#[test]
fn exacto_mas_entero_es_exacto() {
    // El caso mixto ya convertía el operando: se fija para que no vuelva atrás.
    let salida = salida(
        r#"
variable a: Exacto = 1.5
variable b = a + 2
variable c: Exacto = 3.5
escribir(b == c)
"#,
    );
    assert_eq!(salida, vec!["verdadero"], "salida: {salida:?}");
}

#[test]
fn comparacion_decimal_contra_exacto_no_da_falso_silencioso() {
    // `Exacto == Entero` antes devolvía falso siempre (IgualExact sólo comparaba
    // exacto-exacto); el generador convierte el operando.
    let salida = salida(
        r#"
variable a: Exacto = 2.0
escribir(a == 2)
escribir(a > 1)
"#,
    );
    assert_eq!(salida, vec!["verdadero", "verdadero"], "salida: {salida:?}");
}

#[test]
fn parametro_exacto_convierte_el_argumento() {
    // Repro: un parámetro `Exacto` se quedaba con el Decimal/Entero recibido y la
    // primera operación Exacto moría en runtime ("tipo incompatible: operación
    // Exacto con un operando que no es Exacto ni Entero). La coerción
    // por tipo declarado existía para `variable r: Exacto = …` pero no para los
    // argumentos de una llamada.
    let salida = salida(
        r#"
funcion duplicar(x: Exacto) -> Exacto {
    retornar x * 2
}
variable esperado: Exacto = 6.0
escribir(duplicar(3.0) == esperado)
escribir(duplicar(3) == esperado)
escribir(duplicar(esperado / 2) == esperado)
"#,
    );
    assert_eq!(
        salida,
        vec!["verdadero", "verdadero", "verdadero"],
        "salida: {salida:?}"
    );
}

#[test]
fn decimal_con_enteros_divide_en_punto_flotante() {
    // Repro: `Decimal` acepta enteros (promoción), pero las operaciones
    // Decimal especializadas no los convertían: `var d: Decimal = 1; d / 2700`
    // daba división entera (0) y `d + 1` daba nulo.
    let salida = salida(
        r#"
funcion dividir(a: Decimal, b: Decimal) -> Decimal {
    retornar a / b
}
variable d: Decimal = 1
escribir(dividir(1, 4))
escribir(d / 4)
escribir(d + 1)
escribir(d * 3)
"#,
    );
    assert_eq!(salida, vec!["0.25", "0.25", "2", "3"], "salida: {salida:?}");
}

#[test]
fn resto_de_exactos_es_resto_real() {
    // Repro: `%` se desazucaraba como `a - (a/b)*b` con la división real, así
    // que `7.0 % 2.0` daba `0.00`. Ahora hay opcode de resto: trunca el
    // cociente y el signo sigue al dividendo, como `%` de enteros.
    let salida = salida(
        r#"
variable a: Exacto = 7.0
variable b: Exacto = 2.0
escribir(a % b)
variable medio: Exacto = 7.5
escribir(medio % b)
variable negativo: Exacto = -7.5
escribir(negativo % b)
escribir(a % 4)
escribir(4 % b)
variable cero: Exacto = 0.0
escribir(cero % b)
"#,
    );
    assert_eq!(
        salida,
        vec!["1.0", "1.5", "-1.5", "3.0", "0.0", "0.0"],
        "salida: {salida:?}"
    );
}

#[test]
fn logicos_sobre_exacto_siguen_la_verdad_de_la_vm() {
    // La VM trata cualquier Exacto (aunque sea 0) como verdadero; queda fijado
    // para que el opcode de resto no cambie esa regla por el camino.
    let salida = salida(
        r#"
variable cero: Exacto = 0.0
variable cinco: Exacto = 5.0
escribir(cero y cinco)
escribir(cero o cinco)
escribir(cinco y cinco)
"#,
    );
    assert_eq!(
        salida,
        vec!["verdadero", "verdadero", "verdadero"],
        "salida: {salida:?}"
    );
}

#[test]
fn division_de_exactos_redondea_y_recorta_ceros() {
    // `10.0 / 4.0` daba 20 decimales fijos y `2.0 / 3.0` truncaba: la división
    // ahora redondea mitad afuera y recorta ceros hasta la escala del mayor.
    let salida = salida(
        r#"
variable diez: Exacto = 10.0
variable cuatro: Exacto = 4.0
escribir(diez / cuatro)
variable dos: Exacto = 2.0
variable tres: Exacto = 3.0
escribir(dos / tres)
variable cero: Exacto = 0.0
escribir(diez % cero)
"#,
    );
    assert_eq!(
        salida,
        vec!["2.5", "0.66666666666666666667", "nulo"],
        "salida: {salida:?}"
    );
}
