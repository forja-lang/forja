//! Lowering de sentencias y funciones.

use super::*;
use crate::ast::{Declaracion, Expresion, Metodo, Parametro};

impl Lowering {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn funcion(
        &mut self,
        nombre: &str,
        parametros: &[Parametro],
        tipos: &[T],
        ret: T,
        ret_dudoso: bool,
        precondiciones: &[crate::ast::Contrato],
        postcondiciones: &[crate::ast::Contrato],
        cuerpo: &[Declaracion],
    ) -> Result<(), String> {
        let nombre_ir = if nombre == "main" {
            "forja_main_usuario".to_string()
        } else {
            nombre.to_string()
        };
        let ps: Vec<String> = tipos
            .iter()
            .enumerate()
            .map(|(i, t)| format!("{} %p{}", t.llvm().to_llvm_ir(), i))
            .collect();
        let ret_ir = if matches!(ret, T::Nulo) {
            "void".to_string()
        } else {
            ret.llvm().to_llvm_ir()
        };

        let cuerpo_previo = std::mem::take(&mut self.cuerpos);
        // Los globals siguen visibles dentro de las funciones.
        let vars_previas = self.vars.clone();
        let etiquetas_previas = std::mem::take(&mut self.etiquetas);
        let ret_previo = self.ret_actual.clone();
        self.prologo.clear();
        self.termina = false;
        self.ret_actual = ret.clone();
        // Pistas frescas para este cuerpo (nada del cuerpo anterior) con los
        // tipos ya resueltos de los parámetros: `r = r * base` con `base:
        // Decimal` marca `r` como Decimal y no como Entero.
        let mut tipos_pre: HashMap<String, T> = HashMap::new();
        for (i, p) in parametros.iter().enumerate() {
            if let Some(t) = tipos.get(i) {
                if !matches!(t, T::Int | T::Nulo) {
                    tipos_pre.insert(p.nombre.clone(), t.clone());
                }
            }
        }
        self.preescanear_tipos(cuerpo, &mut tipos_pre);
        self.tipos_pre = tipos_pre;

        for (i, p) in parametros.iter().enumerate() {
            let t = tipos.get(i).cloned().unwrap_or(T::Int);
            let dudoso = self.param_dudoso(None, nombre, i, p, cuerpo);
            if dudoso {
                self.inciertos.insert(p.nombre.clone());
            }
            let slot = self.alloca(&t, &p.nombre);
            self.guardar(&slot, valor_param(&t, i), &t);
            self.vars.insert(p.nombre.clone(), Var { slot, t, dudoso });
        }

        self.ret_dinamico = false;
        self.ret_dudoso = ret_dudoso;
        self.marcar_params_texto(nombre, parametros);
        self.verificar_contratos(precondiciones, "precondición")?;
        self.abrir_contratos(postcondiciones, &ret)?;
        for s in cuerpo {
            self.sentencia(s)?;
        }
        // El pre-escaneo es de este cuerpo: no debe filtrarse al siguiente
        // (`main` no ve las locales de la función anterior).
        self.tipos_pre.clear();
        if !self.termina {
            // Retorno implícito: `asegura` también se verifica (como la VM), con
            // `resultado` en el cero del tipo.
            self.cerrar_retorno(&ret, cero(&ret).to_string())?;
            if matches!(ret, T::Nulo) {
                self.linea("ret void");
            } else {
                self.linea(&format!("ret {} {}", ret.llvm().to_llvm_ir(), cero(&ret)));
            }
        }

        let cuerpo_txt = std::mem::take(&mut self.cuerpos);
        let prologo_txt = std::mem::take(&mut self.prologo);
        self.cuerpos = cuerpo_previo;
        self.vars = vars_previas;
        self.etiquetas = etiquetas_previas;
        self.ret_actual = ret_previo;

        let mut f = String::new();
        let _ = writeln!(
            f,
            "define internal {} @{}({}) {{",
            ret_ir,
            nombre_ir,
            ps.join(", ")
        );
        let _ = writeln!(f, "entry:");
        f.push_str(&prologo_txt);
        f.push_str(&cuerpo_txt);
        let _ = writeln!(f, "}}");
        self.cuerpos.push_str(&f);
        Ok(())
    }

    pub(super) fn metodo(
        &mut self,
        clase: &str,
        campos: &[(String, T)],
        m: &Metodo,
    ) -> Result<(), String> {
        let es_ctor = m.nombre == "constructor";
        let ret = if es_ctor {
            T::Nulo
        } else {
            self.retorno_metodo(clase, m)
        };
        let clave = if m.nombre == "constructor" || m.nombre == "nuevo" {
            format!("constructor@{clase}")
        } else {
            m.nombre.clone()
        };
        let tipos: Vec<T> = self.tipos_params(Some(clase), &clave, &m.parametros, &m.cuerpo);
        let mut ps = vec!["ptr %este".to_string()];
        for (i, t) in tipos.iter().enumerate() {
            ps.push(format!("{} %p{}", t.llvm().to_llvm_ir(), i));
        }
        let ret_ir = if matches!(ret, T::Nulo) {
            "void".to_string()
        } else {
            ret.llvm().to_llvm_ir()
        };

        let cuerpo_previo = std::mem::take(&mut self.cuerpos);
        let vars_previas = self.vars.clone();
        let etiquetas_previas = std::mem::take(&mut self.etiquetas);
        let ret_previo = self.ret_actual.clone();
        self.prologo.clear();
        self.termina = false;
        self.ret_actual = ret.clone();
        self.ret_dinamico = matches!(m.tipo_retorno, Some(Tipo::Parametro(_)));
        // Igual que en `funcion`: pistas frescas con los tipos de los parámetros.
        let mut tipos_pre: HashMap<String, T> = HashMap::new();
        for (i, p) in m.parametros.iter().enumerate() {
            if let Some(t) = tipos.get(i) {
                if !matches!(t, T::Int | T::Nulo) {
                    tipos_pre.insert(p.nombre.clone(), t.clone());
                }
            }
        }
        self.preescanear_tipos(&m.cuerpo, &mut tipos_pre);
        self.tipos_pre = tipos_pre;
        // `-> T`: el `retornar` devuelve los bits tal cual (sin convertir).
        self.ret_dinamico = matches!(m.tipo_retorno, Some(Tipo::Parametro(_)));
        // Sin anotación el retorno es el comodín `Entero`.
        self.ret_dudoso = m.tipo_retorno.is_none() && ret == T::Int;

        let slot_este = self.alloca(&T::Clase(clase.to_string()), "este");
        self.guardar(
            &slot_este,
            V::Clase("%este".into(), clase.to_string()),
            &T::Clase(clase.to_string()),
        );
        self.vars.insert(
            "este".to_string(),
            Var {
                slot: slot_este,
                t: T::Clase(clase.to_string()),
                dudoso: false,
            },
        );
        self.vars.insert(
            "self".to_string(),
            Var {
                slot: format!("%este.{}", self.lc),
                t: T::Clase(clase.to_string()),
                dudoso: false,
            },
        );
        let _ = campos;
        for (i, p) in m.parametros.iter().enumerate() {
            let t = tipos.get(i).cloned().unwrap_or(T::Int);
            let dudoso = self.param_dudoso(Some(clase), &clave, i, p, &m.cuerpo);
            if dudoso {
                self.inciertos.insert(p.nombre.clone());
            }
            let slot = self.alloca(&t, &p.nombre);
            self.guardar(&slot, valor_param(&t, i), &t);
            self.vars.insert(p.nombre.clone(), Var { slot, t, dudoso });
        }

        self.marcar_params_texto(&m.nombre, &m.parametros);
        self.verificar_contratos(&m.precondiciones, "precondición")?;
        self.abrir_contratos(&m.postcondiciones, &ret)?;
        for s in &m.cuerpo {
            self.sentencia(s)?;
        }
        // Igual que en `funcion`: el pre-escaneo no se filtra al método siguiente.
        self.tipos_pre.clear();
        if !self.termina {
            self.cerrar_retorno(&ret, cero(&ret).to_string())?;
            if matches!(ret, T::Nulo) {
                self.linea("ret void");
            } else {
                self.linea(&format!("ret {} {}", ret.llvm().to_llvm_ir(), cero(&ret)));
            }
        }

        let cuerpo_txt = std::mem::take(&mut self.cuerpos);
        let prologo_txt = std::mem::take(&mut self.prologo);
        self.cuerpos = cuerpo_previo;
        self.vars = vars_previas;
        self.etiquetas = etiquetas_previas;
        self.ret_actual = ret_previo;

        let mut f = String::new();
        let _ = writeln!(
            f,
            "define internal {} @{}_{}({}) {{",
            ret_ir,
            clase,
            m.nombre,
            ps.join(", ")
        );
        let _ = writeln!(f, "entry:");
        f.push_str(&prologo_txt);
        f.push_str(&cuerpo_txt);
        let _ = writeln!(f, "}}");
        self.cuerpos.push_str(&f);
        Ok(())
    }

    pub(super) fn sentencia(&mut self, d: &Declaracion) -> Result<(), String> {
        if self.termina {
            return Ok(());
        }
        match d {
            Declaracion::Variable {
                nombre,
                valor,
                tipo,
                ..
            } => {
                let v = match valor {
                    Some(e) => Some(self.expr(e)?),
                    None => None,
                };
                // El tipo del valor evaluado manda sobre el pre-escaneo: el
                // pre-escaneo corre antes de emitir el cuerpo, así que no sabe
                // que `partes[0]` de un arreglo de textos es Texto.
                let t = self
                    .tipo_declarado(tipo)
                    .or_else(|| {
                        let del_valor = v.as_ref().map(|v| v.t()).filter(|t| *t != T::Nulo);
                        let del_pre = self.tipos_pre.get(nombre).cloned();
                        // Si arranca en un literal entero (`variable suma = 0`) y
                        // después recibe un tipo más específico, gana ese tipo. Si
                        // el inicial es una variable/llamada, su tipo manda (la VM
                        // no cambia el tipo de la casilla a mitad de camino).
                        let inicial_literal = valor
                            .as_ref()
                            .map(|e| {
                                matches!(
                                    e,
                                    Expresion::LiteralNumero(_) | Expresion::LiteralBooleano(_)
                                )
                            })
                            .unwrap_or(false);
                        match (del_valor, del_pre) {
                            (Some(a), Some(b)) if a == T::Int && b != T::Int && inicial_literal => {
                                Some(b)
                            }
                            (a, b) => a.or(b),
                        }
                    })
                    .unwrap_or(T::Int);
                let slot = self.alloca(&t, nombre);
                // Un inicializador que sale de una casilla dudosa (`variable f =
                // este.matriz[i]`) deja la variable marcada: sus accesos van por
                // el tag del runtime, como en la VM.
                if let Some(e) = valor {
                    if self.incierto(e) {
                        self.inciertos.insert(nombre.clone());
                    }
                }
                // recordar si el arreglo guarda textos (para leer sus casillas)
                if let Some(e) = valor {
                    if self.arreglo_de_texto(e) {
                        self.arreglos_texto.insert(nombre.clone(), true);
                    }
                    if self.arreglo_de_dec(e) {
                        self.arreglos_dec.insert(nombre.clone(), true);
                    }
                    if self.arreglo_de_funcion(e) {
                        self.arreglos_funcion.insert(nombre.clone(), true);
                    }
                }
                // `variable op = sumar`: la firma de la función viaja con la
                // variable para que la llamada indirecta `op(1, 2)` no adivine.
                if let Some(Expresion::Identificador { nombre: f, .. }) = valor {
                    if let Some(firma) = self.firmas.get(f).cloned() {
                        self.firmas_closure.insert(slot.clone(), firma);
                    }
                }
                // `variable r = f()` con `f() -> Resultado<Texto, Texto>`: se
                // recuerdan los tipos del payload para el `coincidir`.
                let productor = match valor {
                    Some(Expresion::LlamadaFuncion { nombre: f, .. }) => Some(f.as_str()),
                    // `variable ops = [f(x), g(y)]` con `f -> Resultado<T, E>`:
                    // las casillas del arreglo guardan el mismo payload.
                    Some(Expresion::Arreglo(items)) => match items.first() {
                        Some(Expresion::LlamadaFuncion { nombre: f, .. }) => Some(f.as_str()),
                        _ => None,
                    },
                    _ => None,
                };
                if let Some(f) = productor {
                    if let Some(tipos) = self.resultado_fn.get(f).cloned() {
                        self.resultado_var.insert(nombre.clone(), tipos);
                    }
                }
                let inicial = v.unwrap_or(V::Nulo);
                self.propagar_firma_closure(&inicial, &slot);
                self.guardar(&slot, inicial, &t);
                self.vars.insert(
                    nombre.clone(),
                    Var {
                        slot,
                        t,
                        dudoso: false,
                    },
                );
            }
            Declaracion::Asignacion { nombre, valor, .. } => {
                if self.incierto(valor) {
                    self.inciertos.insert(nombre.clone());
                }
                let v = self.expr(valor)?;
                let (slot, t, dudoso) = match self.vars.get(nombre) {
                    Some(var) => (var.slot.clone(), var.t.clone(), var.dudoso),
                    None => return Err(format!("asignación a `{nombre}` no declarada")),
                };
                self.propagar_firma_closure(&v, &slot);
                self.guardar_var(&slot, v, &t, dudoso);
            }
            Declaracion::AsignacionMiembro {
                objeto,
                miembro,
                valor,
                ..
            } => {
                let e = Expresion::AsignacionCampo {
                    objeto: objeto.clone(),
                    campo: miembro.clone(),
                    valor: valor.clone(),
                };
                self.expr(&e)?;
            }
            Declaracion::AsignacionIndex {
                nombre,
                indice,
                valor,
                ..
            } => {
                let cont = self.identificador(nombre)?;
                let iv = self.expr(indice)?;
                let v = self.expr(valor)?;
                let tag = super::expresiones::tag_de_casilla(&v);
                let x_slot = self.como_casilla(&v, v.t() == T::Dec);

                if cont.t() == T::Mapa {
                    let m = self.como(&cont, T::Mapa);
                    if iv.t() == T::Texto {
                        let ks = self.como(&iv, T::Texto);
                        self.linea(&format!(
                            "call void @forja_mapa_fijar_texto(ptr {}, ptr {}, i64 {}, i64 {})",
                            m, ks, x_slot, tag
                        ));
                    } else {
                        // Clave que no es Texto estático: puede serlo en runtime
                        // (`res[pares(m)[i][0]] = v`), así que decide el tag.
                        let ki = self.como_slot(&iv);
                        self.linea(&format!(
                            "call void @forja_mapa_fijar_dinamico(ptr {}, i64 {}, i64 {}, i64 {})",
                            m, ki, x_slot, tag
                        ));
                    }
                } else if cont.t() == T::Arreglo {
                    let a = self.como(&cont, T::Arreglo);
                    let i = self.como(&iv, T::Int);
                    let rec = Expresion::Identificador {
                        nombre: nombre.clone(),
                        linea: 0,
                        columna: 0,
                    };
                    self.marcar_arreglo_texto(&rec, &a, valor);
                    self.marcar_arreglo_arreglo(&rec, valor);
                    let tag = super::expresiones::tag_casilla(&v, self.arreglo_de_dec(&rec));
                    self.linea(&format!(
                        "call void @forja_arreglo_fijar(ptr {}, i64 {}, i64 {}, i64 {})",
                        a, i, x_slot, tag
                    ));
                } else {
                    // Contenedor sin tipo estático (`registro[k] = v` con
                    // `registro` salido de una casilla): lo decide el tag en
                    // runtime. Antes bajaba siempre a `forja_arreglo_fijar` y un
                    // mapa como contenedor corrompía la memoria.
                    let c = self.como_slot(&cont);
                    let p = self.r();
                    self.linea(&format!("{} = inttoptr i64 {} to ptr", p, c));
                    let i = self.como_slot(&iv);
                    self.linea(&format!(
                        "call void @forja_contenedor_fijar(ptr {}, i64 {}, i64 {}, i64 {})",
                        p, i, x_slot, tag
                    ));
                }
            }
            Declaracion::Si {
                condicion,
                bloque_verdadero,
                bloque_falso,
            } => {
                let c = self.expr(condicion)?;
                let c = self.cond(&c);
                let vb = self.bloque("si.verdadero");
                let fb = self.bloque("si.falso");
                let fin = self.bloque("si.fin");
                // Sólo sesgamos a falso cuando hay evidencia estática de que
                // el caso verdadero es raro: `x > constante grande` (umbral de
                // acumulador) o un booleano de guarda simple. Así se evita que
                // LLVM convierta el `si` en `cmov` alargando la dependencia en
                // bucles (concurrencia/overflowpanic), sin penalizar ramas
                // balanceadas o calientes (`val != nulo`, `pos >= 0`, etc.).
                let rara = match condicion.as_ref() {
                    Expresion::Binaria {
                        operador: Operador::Mayor | Operador::MayorIgual,
                        derecha,
                        ..
                    } => matches!(
                        derecha.as_ref(),
                        Expresion::LiteralNumero(n) if *n >= 1000
                    ),
                    Expresion::Identificador { .. } => self.tipo_estatico(condicion) == T::Bool,
                    _ => false,
                };
                if rara {
                    self.linea(&format!(
                        "br i1 {}, label %{}, label %{}, !prof !998877",
                        c, vb, fb
                    ));
                } else {
                    self.linea(&format!("br i1 {}, label %{}, label %{}", c, vb, fb));
                }
                self.etiqueta(&vb);
                for s in bloque_verdadero {
                    self.sentencia(s)?;
                }
                if !self.termina {
                    self.linea(&format!("br label %{}", fin));
                }
                self.etiqueta(&fb);
                if let Some(bloque) = bloque_falso {
                    for s in bloque {
                        self.sentencia(s)?;
                    }
                }
                if !self.termina {
                    self.linea(&format!("br label %{}", fin));
                }
                self.etiqueta(&fin);
            }
            Declaracion::Mientras { condicion, bloque } => {
                let cond_bb = self.bloque("mientras.cond");
                let cuerpo_bb = self.bloque("mientras.cuerpo");
                let fin_bb = self.bloque("mientras.fin");
                self.linea(&format!("br label %{}", cond_bb));
                self.etiqueta(&cond_bb);
                let c = self.expr(condicion)?;
                let c = self.cond(&c);
                self.linea(&format!(
                    "br i1 {}, label %{}, label %{}",
                    c, cuerpo_bb, fin_bb
                ));
                self.etiqueta(&cuerpo_bb);
                self.etiquetas.push((fin_bb.clone(), cond_bb.clone()));
                // `mientras (i < longitud(arr))`: `arr[i]` está en rango por
                // construcción, así que no hace falta chequearlo (y el bucle
                // puede vectorizarse).
                let rango = patron_rango(condicion);
                if let Some((var, arr)) = &rango {
                    self.sin_chequeo.push((var.clone(), arr.clone()));
                }
                for s in bloque {
                    self.sentencia(s)?;
                }
                if rango.is_some() {
                    self.sin_chequeo.pop();
                }
                self.etiquetas.pop();
                if !self.termina {
                    self.linea(&format!("br label %{}", cond_bb));
                }
                self.etiqueta(&fin_bb);
            }
            Declaracion::Para {
                inicializacion,
                condicion,
                incremento,
                bloque,
            } => {
                if let Some(init) = inicializacion {
                    self.sentencia(init)?;
                }
                let cond_bb = self.bloque("para.cond");
                let cuerpo_bb = self.bloque("para.cuerpo");
                let incr_bb = self.bloque("para.incr");
                let fin_bb = self.bloque("para.fin");
                self.linea(&format!("br label %{}", cond_bb));
                self.etiqueta(&cond_bb);
                if let Some(c) = condicion {
                    let v = self.expr(c)?;
                    let c = self.cond(&v);
                    self.linea(&format!(
                        "br i1 {}, label %{}, label %{}",
                        c, cuerpo_bb, fin_bb
                    ));
                } else {
                    self.linea(&format!("br label %{}", cuerpo_bb));
                }
                self.etiqueta(&cuerpo_bb);
                self.etiquetas.push((fin_bb.clone(), incr_bb.clone()));
                for s in bloque {
                    self.sentencia(s)?;
                }
                self.etiquetas.pop();
                if !self.termina {
                    self.linea(&format!("br label %{}", incr_bb));
                }
                self.etiqueta(&incr_bb);
                if let Some(inc) = incremento {
                    self.sentencia(inc)?;
                }
                if !self.termina {
                    self.linea(&format!("br label %{}", cond_bb));
                }
                self.etiqueta(&fin_bb);
            }
            Declaracion::Repetir { cantidad, bloque } => {
                let n = self.expr(cantidad)?;
                let n_r = self.como(&n, T::Int);
                let contador = self.alloca(&T::Int, "repeticiones");
                let cero_r = self.r();
                self.linea(&format!("{} = add i64 0, 0", cero_r));
                self.guardar(&contador, V::Int(cero_r), &T::Int);
                let cond_bb = self.bloque("repetir.cond");
                let cuerpo_bb = self.bloque("repetir.cuerpo");
                let incr_bb = self.bloque("repetir.incr");
                let fin_bb = self.bloque("repetir.fin");
                self.linea(&format!("br label %{}", cond_bb));
                self.etiqueta(&cond_bb);
                let actual = self.cargar(&contador, &T::Int);
                let c = self.r();
                self.linea(&format!("{} = icmp slt i64 {}, {}", c, actual.r(), n_r));
                self.linea(&format!(
                    "br i1 {}, label %{}, label %{}",
                    c, cuerpo_bb, fin_bb
                ));
                self.etiqueta(&cuerpo_bb);
                self.etiquetas.push((fin_bb.clone(), incr_bb.clone()));
                for s in bloque {
                    self.sentencia(s)?;
                }
                self.etiquetas.pop();
                if !self.termina {
                    self.linea(&format!("br label %{}", incr_bb));
                }
                self.etiqueta(&incr_bb);
                let a2 = self.cargar(&contador, &T::Int);
                let s2 = self.r();
                self.linea(&format!("{} = add i64 {}, 1", s2, a2.r()));
                self.guardar(&contador, V::Int(s2), &T::Int);
                self.linea(&format!("br label %{}", cond_bb));
                self.etiqueta(&fin_bb);
            }
            Declaracion::Romper => {
                let destino = self
                    .etiquetas
                    .last()
                    .map(|(romper, _)| romper.clone())
                    .ok_or_else(|| "`romper` fuera de un bucle".to_string())?;
                self.linea(&format!("br label %{}", destino));
                self.termina = true;
            }
            Declaracion::Continuar => {
                let destino = self
                    .etiquetas
                    .last()
                    .map(|(_, continuar)| continuar.clone())
                    .ok_or_else(|| "`continuar` fuera de un bucle".to_string())?;
                self.linea(&format!("br label %{}", destino));
                self.termina = true;
            }
            Declaracion::Retornar { valor } => {
                let ret_actual = self.ret_actual.clone();
                match (&valor, &ret_actual) {
                    (None, T::Nulo) => self.linea("ret void"),
                    (None, ret) => {
                        self.linea(&format!("ret {} {}", ret.llvm().to_llvm_ir(), cero(ret)))
                    }
                    (Some(e), ret) => {
                        let v = self.expr(e)?;
                        // `-> T`: la casilla devuelve lo que haya (puntero o
                        // número), sin convertir al tipo del slot. En un retorno sin
                        // anotación `nulo` va con centinela (el 0 es el entero 0).
                        let r = if self.ret_dinamico {
                            self.como_slot(&v)
                        } else if matches!(v, V::Nulo)
                            && matches!(
                                ret,
                                T::Texto
                                    | T::Arreglo
                                    | T::Mapa
                                    | T::Clase(_)
                                    | T::Enum(_)
                                    | T::Canal
                                    | T::Closure
                                    | T::Funcion
                            )
                        {
                            // `retornar nulo` de algo con puntero: `null`, no el
                            // texto "nulo". `forja_texto_nulo()` servía para
                            // imprimir, pero rompía `f() == nulo` (el texto no es
                            // nulo). La impresión y la concatenación ya tratan el
                            // puntero nulo como "nulo" (como la VM).
                            "null".to_string()
                        } else if self.ret_dudoso && matches!(v, V::Nulo) {
                            self.como_dudoso(&v)
                        } else {
                            self.como(&v, ret.clone())
                        };
                        // `asegura` se verifica antes de salir, con `resultado`
                        // ya en la casilla (igual que la VM).
                        self.cerrar_retorno(ret, r.clone())?;
                        if matches!(ret, T::Nulo) {
                            // `retornar nulo` en una función sin retorno: `r` es
                            // el 0 del centinela y no vale como valor.
                            self.linea("ret void");
                        } else {
                            self.linea(&format!("ret {} {}", ret.llvm().to_llvm_ir(), r));
                        }
                    }
                }
                self.termina = true;
            }
            Declaracion::LlamadaFuncion { nombre, argumentos } => {
                self.llamada(nombre, argumentos)?;
            }
            Declaracion::Expresion(e) => {
                self.expr(e)?;
            }
            Declaracion::AccesoMiembro { objeto, miembro } => {
                let e = Expresion::AccesoMiembro {
                    objeto: objeto.clone(),
                    miembro: miembro.clone(),
                };
                self.expr(&e)?;
            }
            Declaracion::Funcion { .. }
            | Declaracion::Clase { .. }
            | Declaracion::Rasgo { .. }
            | Declaracion::Implementacion { .. }
            | Declaracion::Importar(_)
            | Declaracion::ImportarExterna(_)
            | Declaracion::Enum { .. } => {}
            Declaracion::Cuando {
                condicion, cuerpo, ..
            } => {
                // Igual que la VM: el bloque corre UNA vez, en la declaración,
                // si la condición es verdadera (no se re-ejecuta al cambiar).
                let c = self.expr(condicion)?;
                let c = self.cond(&c);
                let cuerpo_bb = self.bloque("cuando.cuerpo");
                let fin = self.bloque("cuando.fin");
                self.linea(&format!(
                    "br i1 {}, label %{}, label %{}",
                    c, cuerpo_bb, fin
                ));
                self.etiqueta(&cuerpo_bb);
                for s in cuerpo {
                    self.sentencia(s)?;
                }
                if !self.termina {
                    self.linea(&format!("br label %{}", fin));
                }
                self.etiqueta(&fin);
            }
            Declaracion::AsignacionMultiple {
                variables, valor, ..
            } => {
                let v = self.expr(valor)?;
                if v.t() == T::Canal {
                    // `variable e, r = canal()`: el canal nativo es simétrico, así
                    // que ambos nombres apuntan al mismo handle.
                    for nombre in variables {
                        let slot = self.alloca(&T::Canal, nombre);
                        self.guardar(&slot, V::Canal(v.r().to_string()), &T::Canal);
                        self.vars.insert(
                            nombre.clone(),
                            Var {
                                slot,
                                t: T::Canal,
                                dudoso: false,
                            },
                        );
                    }
                } else if matches!(v.t(), T::Arreglo | T::Int) {
                    // `variable x, y = f()` con `-> auto`: `f` devuelve los bits
                    // del arreglo y el tipo por casilla. Cada nombre queda
                    // incierto y, si la casilla no es un escalar (booleano,
                    // decimal, texto, nulo), se lee como caja para no perder el
                    // tag al imprimir (`intercambiar("Activo", falso)`).
                    let incierto = v.t() == T::Int;
                    let arr = if incierto {
                        let bits = self.como_slot(&v);
                        let p = self.r();
                        self.linea(&format!("{} = inttoptr i64 {} to ptr", p, bits));
                        p
                    } else {
                        self.como(&v, T::Arreglo)
                    };
                    let t_elemento = if !incierto && self.arreglo_de_texto(valor) {
                        T::Texto
                    } else {
                        T::Int
                    };
                    for (i, nombre) in variables.iter().enumerate() {
                        let el = self.r();
                        if incierto {
                            let caja = self.r();
                            self.linea(&format!(
                                "{} = call ptr @forja_arreglo_caja(ptr {}, i64 {})",
                                caja, arr, i
                            ));
                            let hay = self.r();
                            self.linea(&format!("{} = icmp ne ptr {}, null", hay, caja));
                            let bits_caja = self.r();
                            self.linea(&format!("{} = ptrtoint ptr {} to i64", bits_caja, caja));
                            let crudo = self.r();
                            self.linea(&format!(
                                "{} = call i64 @forja_arreglo_obtener(ptr {}, i64 {})",
                                crudo, arr, i
                            ));
                            self.linea(&format!(
                                "{} = select i1 {}, i64 {}, i64 {}",
                                el, hay, bits_caja, crudo
                            ));
                        } else {
                            self.linea(&format!(
                                "{} = call i64 @forja_arreglo_obtener(ptr {}, i64 {})",
                                el, arr, i
                            ));
                        }
                        let slot = self.alloca(&t_elemento, nombre);
                        let valor_el = self.desde_slot(&el, &t_elemento);
                        self.guardar(&slot, valor_el, &t_elemento);
                        self.vars.insert(
                            nombre.clone(),
                            Var {
                                slot,
                                t: t_elemento.clone(),
                                dudoso: incierto,
                            },
                        );
                        if incierto {
                            self.inciertos.insert(nombre.clone());
                        }
                    }
                } else {
                    return Err(
                        "`variable a, b = ...` espera `canal()` o un arreglo de tipo conocido en la ruta LLVM"
                            .into(),
                    );
                }
            }
        }
        Ok(())
    }
    /// Si una llamada pasa un arreglo de textos a este parámetro, sus casillas se
    /// leen como punteros dentro del cuerpo (`campos[i]` de `["nombre", …]`).
    fn marcar_params_texto(&mut self, nombre: &str, parametros: &[Parametro]) {
        for (i, p) in parametros.iter().enumerate() {
            if self.evidencia_texto.contains(&(nombre.to_string(), i)) {
                self.arreglos_texto.insert(p.nombre.clone(), true);
            }
        }
    }

    /// Verifica las precondiciones (`requiere`) al entrar: si alguna no se
    /// cumple, imprime el mensaje que da la VM y aborta.
    ///
    /// shortcut: sólo precondiciones; las `asegura` habría que inyectarlas antes
    /// de cada `retornar`. Upgrade: cuando algún ejemplo lo necesite.
    /// Si el valor es una closure recién creada (`%vN`), su firma pasa a la
    /// variable que la guarda: la llamada `f(1)` la consulta por el slot.
    pub(super) fn propagar_firma_closure(&mut self, v: &V, slot: &str) {
        if let V::Closure(reg) = v {
            if let Some(firma) = self.firmas_closure.get(reg).cloned() {
                self.firmas_closure.insert(slot.to_string(), firma);
            }
        }
    }

    /// Abre el bloque de postcondiciones de un cuerpo: vincula `resultado`,
    /// captura `anterior(expr)` y las deja activas para los `retornar`.
    fn abrir_contratos(
        &mut self,
        contratos: &[crate::ast::Contrato],
        ret: &T,
    ) -> Result<(), String> {
        self.postcondiciones = contratos.to_vec();
        self.anteriores.clear();
        if contratos.is_empty() {
            return Ok(());
        }
        // `resultado` es una local más: `Expresion::Resultado` ya la busca en
        // `vars`, así que basta con declararla y escribirla antes de cada salida.
        if !matches!(ret, T::Nulo) {
            let slot = self.alloca(ret, "resultado");
            self.guardar(&slot, valor_de(ret, cero(ret).to_string()), ret);
            self.vars.insert(
                "resultado".to_string(),
                Var {
                    slot,
                    t: ret.clone(),
                    dudoso: false,
                },
            );
        }
        let contratos = contratos.to_vec();
        for c in &contratos {
            let mut pendientes = Vec::new();
            recoger_anteriores(&c.condicion, &mut pendientes);
            for inner in pendientes {
                let clave = format!("{inner:?}");
                if self.anteriores.contains_key(&clave) {
                    continue;
                }
                let v = self.expr(inner)?;
                let t = v.t();
                let slot = self.alloca(&t, "anterior");
                self.guardar(&slot, v, &t);
                self.anteriores.insert(clave, (slot, t));
            }
        }
        Ok(())
    }

    /// Cierra un punto de salida: deja `resultado` con el valor devuelto y
    /// verifica las postcondiciones. Si alguna falla, imprime el mismo mensaje
    /// que la VM y aborta.
    fn cerrar_retorno(&mut self, ret: &T, valor: String) -> Result<(), String> {
        if self.postcondiciones.is_empty() {
            return Ok(());
        }
        if let Some(var) = self.vars.get("resultado").cloned() {
            self.guardar(&var.slot, valor_de(ret, valor), ret);
        }
        let contratos = std::mem::take(&mut self.postcondiciones);
        let r = self.verificar_contratos(&contratos, "postcondición");
        self.postcondiciones = contratos;
        r
    }

    fn verificar_contratos(
        &mut self,
        contratos: &[crate::ast::Contrato],
        clase: &str,
    ) -> Result<(), String> {
        for contrato in contratos {
            let valor = self.expr(&contrato.condicion)?;
            let correcto = self.cond(&valor);
            let falla = self.bloque("contrato.falla");
            let sigue = self.bloque("contrato.ok");
            self.linea(&format!(
                "br i1 {}, label %{}, label %{}",
                correcto, sigue, falla
            ));
            self.etiqueta(&falla);
            let mensaje = contrato.mensaje.clone().unwrap_or_default();
            let texto =
                format!("Error en ejecución: contrato violado: {clase} no se cumple: {mensaje}");
            let texto = self.texto_constante(&texto);
            self.linea(&format!("call void @forja_imprimir_texto(ptr {})", texto));
            self.linea("call void @forja_nueva_linea()");
            self.linea("call void @exit(i32 1)");
            self.linea("unreachable");
            self.etiqueta(&sigue);
        }
        Ok(())
    }
}

fn valor_param(t: &T, i: usize) -> V {
    valor_de(t, format!("%p{}", i))
}

/// Junta los interiores de todos los `anterior(expr)` de una condición (en
/// cualquier posición). La clave de cada snapshot es su forma, así que el orden
/// no importa.
fn recoger_anteriores<'a>(e: &'a Expresion, out: &mut Vec<&'a Expresion>) {
    match e {
        Expresion::Anterior(inner) => out.push(inner),
        Expresion::Grupo(x)
        | Expresion::Unaria { expr: x, .. }
        | Expresion::Referencia { expr: x, .. } => recoger_anteriores(x, out),
        Expresion::Try(x) | Expresion::Ok(x) | Expresion::Error(x) | Expresion::Algo(x) => {
            recoger_anteriores(x, out)
        }
        Expresion::Binaria {
            izquierda, derecha, ..
        } => {
            recoger_anteriores(izquierda, out);
            recoger_anteriores(derecha, out);
        }
        Expresion::Ternario {
            condicion,
            si_verdadero,
            si_falso,
        } => {
            recoger_anteriores(condicion, out);
            recoger_anteriores(si_verdadero, out);
            recoger_anteriores(si_falso, out);
        }
        Expresion::LlamadaFuncion { argumentos, .. }
        | Expresion::Instanciacion { argumentos, .. } => {
            for a in argumentos {
                recoger_anteriores(a, out);
            }
        }
        Expresion::LlamadaMetodo {
            objeto, argumentos, ..
        } => {
            recoger_anteriores(objeto, out);
            for a in argumentos {
                recoger_anteriores(a, out);
            }
        }
        Expresion::AccesoMiembro { objeto, .. } => recoger_anteriores(objeto, out),
        Expresion::Index { objeto, indice } => {
            recoger_anteriores(objeto, out);
            recoger_anteriores(indice, out);
        }
        Expresion::Arreglo(items) => {
            for i in items {
                recoger_anteriores(i, out);
            }
        }
        Expresion::Mapa(pares) => {
            for (k, v) in pares {
                recoger_anteriores(k, out);
                recoger_anteriores(v, out);
            }
        }
        Expresion::Asignacion { valor, .. } => recoger_anteriores(valor, out),
        Expresion::AsignacionCampo { valor, objeto, .. } => {
            recoger_anteriores(objeto, out);
            recoger_anteriores(valor, out);
        }
        Expresion::ArregloFijar { array, valor } => {
            recoger_anteriores(array, out);
            recoger_anteriores(valor, out);
        }
        Expresion::AsignacionCompuesta {
            objetivo, valor, ..
        } => {
            recoger_anteriores(objetivo, out);
            recoger_anteriores(valor, out);
        }
        _ => {}
    }
}

/// Reconoce `i < longitud(arr)` (o `len`), con `i` y `arr` identificadores.
fn patron_rango(cond: &Expresion) -> Option<(String, String)> {
    if let Expresion::Binaria {
        izquierda,
        operador: crate::ast::Operador::Menor,
        derecha,
    } = cond
    {
        if let (
            Expresion::Identificador { nombre: var, .. },
            Expresion::LlamadaFuncion {
                nombre: f,
                argumentos,
            },
        ) = (izquierda.as_ref(), derecha.as_ref())
        {
            if (f == "longitud" || f == "len") && argumentos.len() == 1 {
                if let Expresion::Identificador { nombre: arr, .. } = &argumentos[0] {
                    return Some((var.clone(), arr.clone()));
                }
            }
        }
    }
    None
}
