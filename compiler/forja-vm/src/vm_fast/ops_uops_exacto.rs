// Opcodes Exacto (BigDecimal) del pipeline de uops de la VM canónica
// `ForjaFast`. Extraídos de `ejecucion_uops.rs` para mantener los
// archivos por debajo de ~1500 líneas.
//
// Estas ramas del `match uop` son autocontenidas (terminan con `self.ip += 1;`)
// y se delegan a este helper, que devuelve `Ok(true)` si la uop fue manejada y
// `Ok(false)` en caso contrario.

use super::*;

impl ForjaFast {
    #[inline]
    pub fn ejecutar_uops_exacto(&mut self, uop: &Uop) -> Result<bool, ErrFast> {
        match uop {
            // ── Exacto operations (BigDecimal) ─────────────────────────
            Uop::EmpujarExacto(coeff, scale) => {
                let v = self.exacto_valor(*coeff, *scale);
                self.empujar_valor(v);
                self.ip += 1;
            }
            Uop::AddExact => {
                let b = self.desapilar_valor()?;
                let a = self.desapilar_valor()?;
                let val = if a.es_exacto() && b.es_exacto() {
                    let ae = self.obtener_exacto(a.indice_exacto());
                    let be = self.obtener_exacto(b.indice_exacto());
                    let (a_adj, b_adj, escala) = homogeneizar_exacto_fast(
                        ae.coeficiente,
                        ae.escala,
                        be.coeficiente,
                        be.escala,
                    );
                    let r = a_adj.checked_add(b_adj).ok_or(ErrFast::OverflowArit)?;
                    self.exacto_valor(r, escala)
                } else if a.es_entero() && b.es_exacto() {
                    let be = self.obtener_exacto(b.indice_exacto());
                    let (a_adj, b_adj, escala) = homogeneizar_exacto_fast(
                        a.a_entero() as i128,
                        0,
                        be.coeficiente,
                        be.escala,
                    );
                    let r = a_adj.checked_add(b_adj).ok_or(ErrFast::OverflowArit)?;
                    self.exacto_valor(r, escala)
                } else if a.es_exacto() && b.es_entero() {
                    let ae = self.obtener_exacto(a.indice_exacto());
                    let (a_adj, b_adj, escala) = homogeneizar_exacto_fast(
                        ae.coeficiente,
                        ae.escala,
                        b.a_entero() as i128,
                        0,
                    );
                    let r = a_adj.checked_add(b_adj).ok_or(ErrFast::OverflowArit)?;
                    self.exacto_valor(r, escala)
                } else {
                    ValorFast::nulo()
                };
                self.empujar_valor(val);
                self.ip += 1;
            }
            Uop::SubExact => {
                let b = self.desapilar_valor()?;
                let a = self.desapilar_valor()?;
                let val = if a.es_exacto() && b.es_exacto() {
                    let ae = self.obtener_exacto(a.indice_exacto());
                    let be = self.obtener_exacto(b.indice_exacto());
                    let (a_adj, b_adj, escala) = homogeneizar_exacto_fast(
                        ae.coeficiente,
                        ae.escala,
                        be.coeficiente,
                        be.escala,
                    );
                    let r = a_adj.checked_sub(b_adj).ok_or(ErrFast::OverflowArit)?;
                    self.exacto_valor(r, escala)
                } else if a.es_entero() && b.es_exacto() {
                    let be = self.obtener_exacto(b.indice_exacto());
                    let (a_adj, b_adj, escala) = homogeneizar_exacto_fast(
                        a.a_entero() as i128,
                        0,
                        be.coeficiente,
                        be.escala,
                    );
                    let r = a_adj.checked_sub(b_adj).ok_or(ErrFast::OverflowArit)?;
                    self.exacto_valor(r, escala)
                } else if a.es_exacto() && b.es_entero() {
                    let ae = self.obtener_exacto(a.indice_exacto());
                    let (a_adj, b_adj, escala) = homogeneizar_exacto_fast(
                        ae.coeficiente,
                        ae.escala,
                        b.a_entero() as i128,
                        0,
                    );
                    let r = a_adj.checked_sub(b_adj).ok_or(ErrFast::OverflowArit)?;
                    self.exacto_valor(r, escala)
                } else {
                    ValorFast::nulo()
                };
                self.empujar_valor(val);
                self.ip += 1;
            }
            Uop::MulExact => {
                let b = self.desapilar_valor()?;
                let a = self.desapilar_valor()?;
                let val = if a.es_exacto() && b.es_exacto() {
                    let ae = self.obtener_exacto(a.indice_exacto());
                    let be = self.obtener_exacto(b.indice_exacto());
                    let mul = ae
                        .coeficiente
                        .checked_mul(be.coeficiente)
                        .ok_or(ErrFast::OverflowArit)?;
                    self.exacto_valor(mul, ae.escala + be.escala)
                } else if a.es_entero() && b.es_exacto() {
                    let be = self.obtener_exacto(b.indice_exacto());
                    let mul = (a.a_entero() as i128)
                        .checked_mul(be.coeficiente)
                        .ok_or(ErrFast::OverflowArit)?;
                    self.exacto_valor(mul, be.escala)
                } else if a.es_exacto() && b.es_entero() {
                    let ae = self.obtener_exacto(a.indice_exacto());
                    let mul = ae
                        .coeficiente
                        .checked_mul(b.a_entero() as i128)
                        .ok_or(ErrFast::OverflowArit)?;
                    self.exacto_valor(mul, ae.escala)
                } else {
                    ValorFast::nulo()
                };
                self.empujar_valor(val);
                self.ip += 1;
            }
            Uop::DivExact => {
                // Una sola implementación de la división Exacto: la de
                // `ops_exacto` (redondeo mitad afuera + recorte de ceros).
                // Antes esta copia dejaba escala 20 fija y, en el caso
                // `Exacto / Entero`, truncaba la parte fraccionaria.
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
                    // Igual que `Opcode::DividirExacto`: no devolver Nulo en
                    // silencio si el operando no es numérico.
                    return Err(ErrFast::TipoInv(
                        "operación Exacto con un operando que no es Exacto, Entero ni Decimal"
                            .to_string(),
                    ));
                };
                self.empujar_valor(val);
                self.ip += 1;
            }
            Uop::Rem => {
                // Misma implementación que `Opcode::Resto` (ops_exacto).
                let b = self.desapilar_valor()?;
                let a = self.desapilar_valor()?;
                let val = self.resto_binario(a, b)?;
                self.empujar_valor(val);
                self.ip += 1;
            }
            Uop::IgualExact => {
                let b = self.desapilar_valor()?;
                let a = self.desapilar_valor()?;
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
            Uop::MenorExact => {
                let b = self.desapilar_valor()?;
                let a = self.desapilar_valor()?;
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
            Uop::MayorExact => {
                let b = self.desapilar_valor()?;
                let a = self.desapilar_valor()?;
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
            Uop::EnteroAExacto => {
                let val = self.desapilar_valor()?;
                if val.es_entero() {
                    let v = self.exacto_valor(val.a_entero() as i128, 0);
                    self.empujar_valor(v);
                } else {
                    self.empujar_valor(val);
                }
                self.ip += 1;
            }
            Uop::DecimalAExacto => {
                let val = self.desapilar_valor()?;
                if val.es_flotante() {
                    let d = val.a_flotante();
                    let escala = 10u32;
                    let coeff = (d * 10_f64.powi(escala as i32)) as i128;
                    let exact = self.exacto_valor(coeff, escala);
                    self.empujar_valor(exact);
                } else {
                    self.empujar_valor(val);
                }
                self.ip += 1;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}
