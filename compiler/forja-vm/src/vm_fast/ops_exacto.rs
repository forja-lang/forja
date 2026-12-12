// Operaciones Exacto (BigDecimal) de la VM canónica ForjaFast.
//
// Extraído de ejecucion.rs durante el refactor. Estas ramas del match op
// son autocontenidas (no usan continue/break/patch_op), por lo que se delegan
// a este helper que devuelve Ok(true) si la operación fue manejada.
use super::*;

impl ForjaFast {
    /// Divide dos `Exacto` (coeficiente, escala).
    ///
    /// Antes truncaba en 20 dígitos y dejaba siempre escala 20, así que
    /// `10.0 / 4.0` daba `2.50000000000000000000` y repartir plata perdía
    /// centavos. Ahora redondea a la mitad hacia arriba y recorta los ceros de
    /// cola hasta la escala de los operandos.
    pub(crate) fn dividir_exacto(
        &mut self,
        a_coef: i128,
        a_escala: u32,
        b_coef: i128,
        b_escala: u32,
    ) -> Result<ValorFast, ErrFast> {
        if b_coef == 0 {
            return Ok(ValorFast::nulo());
        }
        const EXTRA: u32 = 20;
        let (a_adj, b_adj, _) = homogeneizar_exacto_fast(a_coef, a_escala, b_coef, b_escala);
        let factor = 10_i128.wrapping_pow(EXTRA);
        let dividendo = a_adj.checked_mul(factor).ok_or(ErrFast::OverflowArit)?;
        // Mitad del divisor, con el signo del cociente: redondeo mitad afuera.
        let ajuste = b_adj.abs() / 2;
        let ajuste = if (dividendo < 0) != (b_adj < 0) {
            -ajuste
        } else {
            ajuste
        };
        let numerador = dividendo.checked_add(ajuste).ok_or(ErrFast::OverflowArit)?;
        let mut coef = numerador.checked_div(b_adj).ok_or(ErrFast::OverflowArit)?;
        let mut escala = EXTRA;
        let minimo = a_escala.max(b_escala);
        while escala > minimo && coef % 10 == 0 {
            coef /= 10;
            escala -= 1;
        }
        Ok(self.exacto_valor(coef, escala))
    }

    /// Resto de dos `Exacto` (coeficiente, escala): `a - trunc(a/b)*b`.
    ///
    /// La escala es la del mayor de los operandos y el signo sigue al dividendo,
    /// como `%` de enteros y `fmod` en C. El desazucarado viejo (`a - (a/b)*b`
    /// con división real) daba 0 siempre: `7.0 % 2.0` daba `0.00`.
    pub(crate) fn resto_exacto(
        &mut self,
        a_coef: i128,
        a_escala: u32,
        b_coef: i128,
        b_escala: u32,
    ) -> Result<ValorFast, ErrFast> {
        if b_coef == 0 {
            return Ok(ValorFast::nulo());
        }
        let (a_adj, b_adj, escala) = homogeneizar_exacto_fast(a_coef, a_escala, b_coef, b_escala);
        // `rem` trunca hacia cero; el único caso que desborda (mínimo / -1) da 0.
        let resto = a_adj.checked_rem(b_adj).unwrap_or(0);
        Ok(self.exacto_valor(resto, escala))
    }

    /// `%` con despacho por tipo en runtime.
    ///
    /// El desazucarado `a - (a/b)*b` sólo es válido para enteros: con división
    /// real da 0 siempre. Por eso el bytecode emite `Opcode::Resto` cuando los
    /// tipos no son dos `Entero` conocidos, y acá se decide por el valor, como
    /// el resto de la VM.
    pub(crate) fn resto_binario(
        &mut self,
        a: ValorFast,
        b: ValorFast,
    ) -> Result<ValorFast, ErrFast> {
        if a.es_exacto() || b.es_exacto() {
            let a = self.normalizar_a_exacto(a);
            let b = self.normalizar_a_exacto(b);
            return if a.es_exacto() && b.es_exacto() {
                let ae = self.obtener_exacto(a.indice_exacto());
                let be = self.obtener_exacto(b.indice_exacto());
                self.resto_exacto(ae.coeficiente, ae.escala, be.coeficiente, be.escala)
            } else if a.es_entero() && b.es_exacto() {
                let be = self.obtener_exacto(b.indice_exacto());
                self.resto_exacto(a.a_entero() as i128, 0, be.coeficiente, be.escala)
            } else if a.es_exacto() && b.es_entero() {
                let ae = self.obtener_exacto(a.indice_exacto());
                self.resto_exacto(ae.coeficiente, ae.escala, b.a_entero() as i128, 0)
            } else {
                Err(ErrFast::TipoInv(
                    "operación Exacto con un operando que no es Exacto, Entero ni Decimal"
                        .to_string(),
                ))
            };
        }
        if a.es_entero() && b.es_entero() {
            return Ok(if b.a_entero() == 0 {
                ValorFast::nulo()
            } else {
                obtener_small_entero_fast(a.a_entero().wrapping_rem(b.a_entero()))
            });
        }
        if a.es_flotante() || b.es_flotante() {
            let x = if a.es_flotante() {
                a.a_flotante()
            } else {
                a.a_entero() as f64
            };
            let y = if b.es_flotante() {
                b.a_flotante()
            } else {
                b.a_entero() as f64
            };
            return Ok(if y == 0.0 {
                ValorFast::nulo()
            } else {
                ValorFast::flotante(x % y)
            });
        }
        // Sin Exacto de por medio, un operando no numérico da `nulo`, que es lo
        // que hacía el desazucarado viejo (`texto / n` → nulo). No convertir esto
        // en error: hay programas que hacen `%` sobre un valor sin tipo.
        Ok(ValorFast::nulo())
    }

    /// Convierte un `Decimal` a `Exacto` para las operaciones Exacto (escala 10,
    /// la misma que `DecimalAExacto`).
    ///
    /// El backend AST coerciona los argumentos al tipo del parámetro, pero el IR
    /// no: sin esto `Exacto * Decimal` funcionaba por una ruta y fallaba por la
    /// otra (divergencia AST/IR en `400_exacto`).
    pub(crate) fn normalizar_a_exacto(&mut self, v: ValorFast) -> ValorFast {
        if v.es_flotante() {
            let escala = 10u32;
            let coeff = (v.a_flotante() * 10_f64.powi(escala as i32)) as i128;
            self.exacto_valor(coeff, escala)
        } else {
            v
        }
    }

    /// Ejecuta las ramas autocontenidas del `match op` correspondientes a las
    /// operaciones Exacto (BigDecimal): aritmética, comparaciones y conversiones.
    ///
    /// Devuelve `Ok(true)` si `op` fue manejada por este helper, `Ok(false)` en
    /// caso contrario (para que el `match` principal de `ejecutar` la procese).
    #[inline]
    pub fn ejecutar_ops_exacto(&mut self, op: &Opcode) -> Result<bool, ErrFast> {
        match op {
            // ── Exacto operations (BigDecimal) ─────────────────────────
            Opcode::EmpujarExacto(coeff, scale) => {
                let v = self.exacto_valor(*coeff, *scale);
                self.empujar_valor(v);
                self.ip += 1;
            }
            Opcode::SumarExacto => {
                let b = self.desapilar_valor()?;
                let a = self.desapilar_valor()?;
                let a = self.normalizar_a_exacto(a);
                let b = self.normalizar_a_exacto(b);
                let val = if a.es_exacto() && b.es_exacto() {
                    let ae = self.obtener_exacto(a.indice_exacto());
                    let be = self.obtener_exacto(b.indice_exacto());
                    let (a_adj, b_adj, escala) = homogeneizar_exacto_fast(
                        ae.coeficiente,
                        ae.escala,
                        be.coeficiente,
                        be.escala,
                    );
                    let resultado = a_adj.checked_add(b_adj).ok_or(ErrFast::OverflowArit)?;
                    self.exacto_valor(resultado, escala)
                } else if a.es_entero() && b.es_exacto() {
                    let be = self.obtener_exacto(b.indice_exacto());
                    let (a_adj, b_adj, escala) = homogeneizar_exacto_fast(
                        a.a_entero() as i128,
                        0,
                        be.coeficiente,
                        be.escala,
                    );
                    let resultado = a_adj.checked_add(b_adj).ok_or(ErrFast::OverflowArit)?;
                    self.exacto_valor(resultado, escala)
                } else if a.es_exacto() && b.es_entero() {
                    let ae = self.obtener_exacto(a.indice_exacto());
                    let (a_adj, b_adj, escala) = homogeneizar_exacto_fast(
                        ae.coeficiente,
                        ae.escala,
                        b.a_entero() as i128,
                        0,
                    );
                    let resultado = a_adj.checked_add(b_adj).ok_or(ErrFast::OverflowArit)?;
                    self.exacto_valor(resultado, escala)
                } else {
                    // Un exacto con un operando que no lo es (p. ej. un literal
                    // Decimal asignado a una variable Exacto) no debe dar Nulo en
                    // silencio: eso corrompía cuentas sin avisar.
                    return Err(ErrFast::TipoInv(
                        "operación Exacto con un operando que no es Exacto, Entero ni Decimal"
                            .to_string(),
                    ));
                };
                self.empujar_valor(val);
                self.ip += 1;
            }
            Opcode::RestarExacto => {
                let b = self.desapilar_valor()?;
                let a = self.desapilar_valor()?;
                let a = self.normalizar_a_exacto(a);
                let b = self.normalizar_a_exacto(b);
                let val = if a.es_exacto() && b.es_exacto() {
                    let ae = self.obtener_exacto(a.indice_exacto());
                    let be = self.obtener_exacto(b.indice_exacto());
                    let (a_adj, b_adj, escala) = homogeneizar_exacto_fast(
                        ae.coeficiente,
                        ae.escala,
                        be.coeficiente,
                        be.escala,
                    );
                    let resultado = a_adj.checked_sub(b_adj).ok_or(ErrFast::OverflowArit)?;
                    self.exacto_valor(resultado, escala)
                } else if a.es_entero() && b.es_exacto() {
                    let be = self.obtener_exacto(b.indice_exacto());
                    let (a_adj, b_adj, escala) = homogeneizar_exacto_fast(
                        a.a_entero() as i128,
                        0,
                        be.coeficiente,
                        be.escala,
                    );
                    let resultado = a_adj.checked_sub(b_adj).ok_or(ErrFast::OverflowArit)?;
                    self.exacto_valor(resultado, escala)
                } else if a.es_exacto() && b.es_entero() {
                    let ae = self.obtener_exacto(a.indice_exacto());
                    let (a_adj, b_adj, escala) = homogeneizar_exacto_fast(
                        ae.coeficiente,
                        ae.escala,
                        b.a_entero() as i128,
                        0,
                    );
                    let resultado = a_adj.checked_sub(b_adj).ok_or(ErrFast::OverflowArit)?;
                    self.exacto_valor(resultado, escala)
                } else {
                    // Un exacto con un operando que no lo es (p. ej. un literal
                    // Decimal asignado a una variable Exacto) no debe dar Nulo en
                    // silencio: eso corrompía cuentas sin avisar.
                    return Err(ErrFast::TipoInv(
                        "operación Exacto con un operando que no es Exacto, Entero ni Decimal"
                            .to_string(),
                    ));
                };
                self.empujar_valor(val);
                self.ip += 1;
            }
            Opcode::MultiplicarExacto => {
                let b = self.desapilar_valor()?;
                let a = self.desapilar_valor()?;
                let a = self.normalizar_a_exacto(a);
                let b = self.normalizar_a_exacto(b);
                let val = if a.es_exacto() && b.es_exacto() {
                    let ae = self.obtener_exacto(a.indice_exacto());
                    let be = self.obtener_exacto(b.indice_exacto());
                    let resultado = ae
                        .coeficiente
                        .checked_mul(be.coeficiente)
                        .ok_or(ErrFast::OverflowArit)?;
                    let escala = ae.escala + be.escala;
                    self.exacto_valor(resultado, escala)
                } else if a.es_entero() && b.es_exacto() {
                    let be = self.obtener_exacto(b.indice_exacto());
                    let resultado = (a.a_entero() as i128)
                        .checked_mul(be.coeficiente)
                        .ok_or(ErrFast::OverflowArit)?;
                    self.exacto_valor(resultado, be.escala)
                } else if a.es_exacto() && b.es_entero() {
                    let ae = self.obtener_exacto(a.indice_exacto());
                    let resultado = ae
                        .coeficiente
                        .checked_mul(b.a_entero() as i128)
                        .ok_or(ErrFast::OverflowArit)?;
                    self.exacto_valor(resultado, ae.escala)
                } else {
                    // Un exacto con un operando que no lo es (p. ej. un literal
                    // Decimal asignado a una variable Exacto) no debe dar Nulo en
                    // silencio: eso corrompía cuentas sin avisar.
                    return Err(ErrFast::TipoInv(
                        "operación Exacto con un operando que no es Exacto, Entero ni Decimal"
                            .to_string(),
                    ));
                };
                self.empujar_valor(val);
                self.ip += 1;
            }
            Opcode::DividirExacto => {
                let b = self.desapilar_valor()?;
                let a = self.desapilar_valor()?;
                let a = self.normalizar_a_exacto(a);
                let b = self.normalizar_a_exacto(b);
                let val = if a.es_exacto() && b.es_exacto() {
                    let ae = self.obtener_exacto(a.indice_exacto());
                    let be = self.obtener_exacto(b.indice_exacto());
                    self.dividir_exacto(ae.coeficiente, ae.escala, be.coeficiente, be.escala)?
                } else if a.es_entero() && b.es_exacto() {
                    let be = self.obtener_exacto(b.indice_exacto());
                    self.dividir_exacto(a.a_entero() as i128, 0, be.coeficiente, be.escala)?
                } else if a.es_exacto() && b.es_entero() {
                    let ae = self.obtener_exacto(a.indice_exacto());
                    self.dividir_exacto(ae.coeficiente, ae.escala, b.a_entero() as i128, 0)?
                } else {
                    // Un exacto con un operando que no lo es (p. ej. un literal
                    // Decimal asignado a una variable Exacto) no debe dar Nulo en
                    // silencio: eso corrompía cuentas sin avisar.
                    return Err(ErrFast::TipoInv(
                        "operación Exacto con un operando que no es Exacto, Entero ni Decimal"
                            .to_string(),
                    ));
                };
                self.empujar_valor(val);
                self.ip += 1;
            }
            Opcode::Resto => {
                let b = self.desapilar_valor()?;
                let a = self.desapilar_valor()?;
                let val = self.resto_binario(a, b)?;
                self.empujar_valor(val);
                self.ip += 1;
            }
            Opcode::IgualExacto => {
                let b = self.desapilar_valor()?;
                let a = self.desapilar_valor()?;
                let a = self.normalizar_a_exacto(a);
                let b = self.normalizar_a_exacto(b);
                let igual = if a.es_exacto() && b.es_exacto() {
                    let ae = self.obtener_exacto(a.indice_exacto());
                    let be = self.obtener_exacto(b.indice_exacto());
                    let (a_adj, b_adj, _) = homogeneizar_exacto_fast(
                        ae.coeficiente,
                        ae.escala,
                        be.coeficiente,
                        be.escala,
                    );
                    a_adj == b_adj
                } else {
                    false
                };
                self.empujar_valor(ValorFast::booleano(igual));
                self.ip += 1;
            }
            Opcode::MenorExacto => {
                let b = self.desapilar_valor()?;
                let a = self.desapilar_valor()?;
                let a = self.normalizar_a_exacto(a);
                let b = self.normalizar_a_exacto(b);
                let menor = if a.es_exacto() && b.es_exacto() {
                    let ae = self.obtener_exacto(a.indice_exacto());
                    let be = self.obtener_exacto(b.indice_exacto());
                    let (a_adj, b_adj, _) = homogeneizar_exacto_fast(
                        ae.coeficiente,
                        ae.escala,
                        be.coeficiente,
                        be.escala,
                    );
                    a_adj < b_adj
                } else {
                    false
                };
                self.empujar_valor(ValorFast::booleano(menor));
                self.ip += 1;
            }
            Opcode::MayorExacto => {
                let b = self.desapilar_valor()?;
                let a = self.desapilar_valor()?;
                let a = self.normalizar_a_exacto(a);
                let b = self.normalizar_a_exacto(b);
                let mayor = if a.es_exacto() && b.es_exacto() {
                    let ae = self.obtener_exacto(a.indice_exacto());
                    let be = self.obtener_exacto(b.indice_exacto());
                    let (a_adj, b_adj, _) = homogeneizar_exacto_fast(
                        ae.coeficiente,
                        ae.escala,
                        be.coeficiente,
                        be.escala,
                    );
                    a_adj > b_adj
                } else {
                    false
                };
                self.empujar_valor(ValorFast::booleano(mayor));
                self.ip += 1;
            }
            Opcode::EnteroAExacto => {
                let val = self.desapilar_valor()?;
                if val.es_entero() {
                    let v = self.exacto_valor(val.a_entero() as i128, 0);
                    self.empujar_valor(v);
                } else {
                    self.empujar_valor(val);
                }
                self.ip += 1;
            }
            Opcode::DecimalAExacto => {
                let val = self.desapilar_valor()?;
                if val.es_flotante() {
                    let d = val.a_flotante();
                    // Convertir f64 a Exacto con escala 10 (10 dígitos decimales)
                    let escala = 10u32;
                    let coeff = (d * 10_f64.powi(escala as i32)) as i128;
                    let v = self.exacto_valor(coeff, escala);
                    self.empujar_valor(v);
                } else {
                    self.empujar_valor(val);
                }
                self.ip += 1;
            }
            Opcode::DeclararOperacionExacto(idx, coeff, scale) => {
                // Declarar variable con valor Exacto literal
                let v = self.exacto_valor(*coeff, *scale);
                self.almacen_local(*idx, v);
                self.empujar_valor(v);
                self.ip += 1;
            }
            Opcode::SumarGuardarExacto(idx) => {
                // Pop valor, sumar a variable en idx (acumulador Exacto)
                let b = self.desapilar_valor()?;
                let var_val = self.cargar_local(*idx);
                if var_val.es_exacto() {
                    let ae = self.obtener_exacto(var_val.indice_exacto());
                    if b.es_exacto() {
                        let be = self.obtener_exacto(b.indice_exacto());
                        let (a_adj, b_adj, escala) = homogeneizar_exacto_fast(
                            ae.coeficiente,
                            ae.escala,
                            be.coeficiente,
                            be.escala,
                        );
                        let resultado = a_adj.checked_add(b_adj).ok_or(ErrFast::OverflowArit)?;
                        let v = self.exacto_valor(resultado, escala);
                        self.almacen_local(*idx, v);
                    } else if b.es_entero() {
                        let (a_adj, b_adj, escala) = homogeneizar_exacto_fast(
                            ae.coeficiente,
                            ae.escala,
                            b.a_entero() as i128,
                            0,
                        );
                        let resultado = a_adj.checked_add(b_adj).ok_or(ErrFast::OverflowArit)?;
                        let v = self.exacto_valor(resultado, escala);
                        self.almacen_local(*idx, v);
                    }
                }
                self.empujar_valor(ValorFast::nulo());
                self.ip += 1;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}
