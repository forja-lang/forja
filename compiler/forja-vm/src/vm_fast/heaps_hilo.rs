//! Copia compacta del montículo para un `hilo`.
//!
//! Al lanzar un hilo, la VM hija necesita los valores capturados y todo lo que
//! cuelga de ellos. Antes se clonaban los cinco heaps **enteros**: un programa
//! con un arreglo de 10 millones de elementos pagaba una copia de 80 MB por
//! hilo, y N hilos sostenían N copias. Ahora se copia solo el cierre alcanzable
//! desde los argumentos, con los índices remapeados.
//!
//! Las raíces son los valores capturados y nada más: la VM hija nunca recibió
//! las globales (`global_var_persist` arranca vacío), así que esto no cambia
//! ninguna semántica observable.
//!
//! Los canales, los descriptores de clase y el registro de formas se siguen
//! clonando aparte en `CrearHilo`: son metadatos o se comparten a propósito.

use super::*;
use forja_runtime::shape::IdForma;
use forja_runtime::tipos::{ExactoVal, ObjVal};
use std::collections::HashMap;

/// Heaps del hilo, ya compactados y con índices propios (`0..n`).
pub struct HeapsHilo {
    pub objetos: Vec<ObjVal>,
    /// Paralelo a `objetos`: la forma de cada objeto.
    pub formas: Vec<IdForma>,
    pub textos: Vec<Arc<str>>,
    pub arreglos: Vec<Vec<ValorFast>>,
    pub mapas: Vec<HashMap<String, ValorFast>>,
    pub exactos: Vec<ExactoVal>,
}

#[derive(Default)]
struct Remapeo {
    objetos: HashMap<u32, u32>,
    textos: HashMap<u32, u32>,
    arreglos: HashMap<u32, u32>,
    mapas: HashMap<u32, u32>,
    exactos: HashMap<u32, u32>,
}

impl Remapeo {
    /// Reescribe un valor con los índices nuevos. Lo que no está mapeado no
    /// colgaba de las raíces, así que no debería aparecer; se deja igual.
    fn valor(&self, v: ValorFast) -> ValorFast {
        if v.es_texto() {
            if let Some(&n) = self.textos.get(&v.indice_texto()) {
                return ValorFast::texto(n);
            }
        } else if v.es_arreglo() {
            if let Some(&n) = self.arreglos.get(&v.indice_arreglo()) {
                return ValorFast::arreglo(n);
            }
        } else if v.es_mapa() {
            if let Some(&n) = self.mapas.get(&v.indice_mapa()) {
                return ValorFast::mapa(n);
            }
        } else if v.es_exacto() {
            if let Some(&n) = self.exactos.get(&v.indice_exacto()) {
                return ValorFast::from_bits(
                    (ValorFast::QNAN | ValorFast::TAG_OBJ | ValorFast::BIT_EXACTO) | n as u64,
                );
            }
        } else if v.es_objeto() {
            if let Some(&n) = self.objetos.get(&v.indice_objeto()) {
                return ValorFast::objeto(n);
            }
        }
        v
    }
}

impl ForjaFast {
    /// Copia al montículo del hilo solo lo alcanzable desde `raices`.
    ///
    /// Devuelve los heaps nuevos y las raíces con los índices reescritos.
    pub(crate) fn monticulo_para_hilo(&self, raices: &[ValorFast]) -> (HeapsHilo, Vec<ValorFast>) {
        let mut heaps = HeapsHilo {
            objetos: Vec::new(),
            formas: Vec::new(),
            textos: Vec::new(),
            arreglos: Vec::new(),
            mapas: Vec::new(),
            exactos: Vec::new(),
        };
        let mut remapeo = Remapeo::default();

        // Fase 1: copiar cada nodo alcanzable y asignarle índice nuevo. El
        // contenido se guarda todavía con índices viejos.
        let mut cola: Vec<ValorFast> = raices.to_vec();
        let mut i = 0;
        while i < cola.len() {
            let valor = cola[i];
            i += 1;
            self.copiar_nodo(valor, &mut heaps, &mut remapeo, &mut cola);
        }

        // Fase 2: reescribir los índices guardados con el remapeo final.
        for arreglo in &mut heaps.arreglos {
            for v in arreglo.iter_mut() {
                *v = remapeo.valor(*v);
            }
        }
        for mapa in &mut heaps.mapas {
            for v in mapa.values_mut() {
                *v = remapeo.valor(*v);
            }
        }
        for objeto in &mut heaps.objetos {
            for v in objeto.campos_vec.iter_mut() {
                *v = remapeo.valor(*v);
            }
        }
        let raices_nuevas = raices.iter().map(|v| remapeo.valor(*v)).collect();
        (heaps, raices_nuevas)
    }

    /// Copia el nodo apuntado por `valor` (si aún no está) y encola sus hijos.
    fn copiar_nodo(
        &self,
        valor: ValorFast,
        heaps: &mut HeapsHilo,
        remapeo: &mut Remapeo,
        cola: &mut Vec<ValorFast>,
    ) {
        if valor.es_texto() {
            let viejo = valor.indice_texto();
            if remapeo.textos.contains_key(&viejo) {
                return;
            }
            remapeo.textos.insert(viejo, heaps.textos.len() as u32);
            heaps
                .textos
                .push(Arc::clone(&self.runtime.texto_monticulo[viejo as usize]));
            return;
        }
        if valor.es_arreglo() {
            let viejo = valor.indice_arreglo();
            if remapeo.arreglos.contains_key(&viejo) {
                return;
            }
            remapeo.arreglos.insert(viejo, heaps.arreglos.len() as u32);
            let origen = &self.runtime.arreglo_monticulo[viejo as usize];
            cola.extend(origen.iter().copied());
            heaps.arreglos.push(origen.clone());
            return;
        }
        if valor.es_mapa() {
            let viejo = valor.indice_mapa();
            if remapeo.mapas.contains_key(&viejo) {
                return;
            }
            remapeo.mapas.insert(viejo, heaps.mapas.len() as u32);
            let origen = &self.runtime.mapa_monticulo[viejo as usize];
            cola.extend(origen.values().copied());
            heaps.mapas.push(origen.clone());
            return;
        }
        if valor.es_exacto() {
            let viejo = valor.indice_exacto();
            if remapeo.exactos.contains_key(&viejo) {
                return;
            }
            remapeo.exactos.insert(viejo, heaps.exactos.len() as u32);
            heaps
                .exactos
                .push(self.runtime.exacto_monticulo[viejo as usize].clone());
            return;
        }
        if valor.es_objeto() {
            let viejo = valor.indice_objeto();
            if remapeo.objetos.contains_key(&viejo) {
                return;
            }
            remapeo.objetos.insert(viejo, heaps.objetos.len() as u32);
            let origen = &self.runtime.objeto_monticulo[viejo as usize];
            cola.extend(origen.campos_vec.iter().copied());
            heaps.formas.push(origen.forma_id);
            heaps.objetos.push(origen.clone());
        }
        // Enteros, flotantes, booleanos y nulo no tienen índice.
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vm_con_heaps() -> ForjaFast {
        let mut vm = ForjaFast::nuevo();
        // 1000 textos y 1000 arreglos que nadie captura.
        for i in 0..1000 {
            let idx = vm.reservar_texto(Arc::from(format!("basura-{i}").as_str()));
            let _ = idx;
            vm.reservar_arr(vec![ValorFast::entero(i as i64)]);
        }
        vm
    }

    #[test]
    fn copia_solo_lo_alcanzable() {
        let mut vm = vm_con_heaps();
        // Un objeto con un arreglo que tiene un texto adentro.
        let texto = vm.reservar_texto(Arc::from("hola"));
        let arreglo = vm.reservar_arr(vec![ValorFast::texto(texto), ValorFast::entero(7)]);
        let mut obj = ObjVal::nuevo(IdSimbolo(1), IdForma(0));
        obj.campos_vec.push(ValorFast::arreglo(arreglo));
        let obj_idx = vm.reservar_objeto(obj);

        let raiz = ValorFast::objeto(obj_idx);
        let (heaps, raices) = vm.monticulo_para_hilo(&[raiz]);

        assert_eq!(heaps.objetos.len(), 1, "solo el objeto capturado");
        assert_eq!(heaps.arreglos.len(), 1);
        assert_eq!(heaps.textos.len(), 1);
        assert_eq!(heaps.mapas.len(), 0);
        assert!(raices[0].es_objeto());
        assert_eq!(raices[0].indice_objeto(), 0);

        // El contenido quedó remapeado y apunta a los heaps nuevos.
        let campo = heaps.objetos[0].campos_vec[0];
        assert!(campo.es_arreglo());
        assert_eq!(campo.indice_arreglo(), 0);
        let contenido = &heaps.arreglos[0];
        assert!(contenido[0].es_texto());
        assert_eq!(contenido[0].indice_texto(), 0);
        assert_eq!(&*heaps.textos[0], "hola");
        assert_eq!(contenido[1].a_entero(), 7);
    }

    #[test]
    fn los_valores_simples_no_ocupan_monticulo() {
        let vm = vm_con_heaps();
        let raices = [
            ValorFast::entero(42),
            ValorFast::flotante(1.5),
            ValorFast::nulo(),
        ];
        let (heaps, nuevas) = vm.monticulo_para_hilo(&raices);
        assert!(heaps.objetos.is_empty() && heaps.arreglos.is_empty() && heaps.textos.is_empty());
        assert_eq!(nuevas[0].a_entero(), 42);
        assert_eq!(nuevas[1].a_flotante(), 1.5);
        assert!(nuevas[2].es_nulo());
    }

    #[test]
    fn un_ciclo_no_cuelga() {
        let mut vm = ForjaFast::nuevo();
        let a = vm.reservar_arr(vec![ValorFast::nulo()]);
        vm.runtime.arreglo_monticulo[a as usize] = vec![ValorFast::arreglo(a)];
        let (heaps, _) = vm.monticulo_para_hilo(&[ValorFast::arreglo(a)]);
        assert_eq!(heaps.arreglos.len(), 1);
        assert_eq!(heaps.arreglos[0][0].indice_arreglo(), 0);
    }
}
