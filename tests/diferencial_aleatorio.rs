//! Paridad diferencial con programas generados por PRNG determinista.
//!
//! Compara las rutas de emisión de bytecode (AST canónico vs AST forzado vs IR
//! forzado cuando lo soporta) ejecutando en la VM canónica. Cualquier
//! divergencia de salida es un bug de una de las rutas. Es la versión barata y
//! sin dependencias de la idea de "fuzzing diferencial" de Rattle.

use forja::bytecode::Opcode;

struct Azar(u64);

impl Azar {
    fn nuevo(semilla: u64) -> Self {
        Azar(semilla | 1)
    }
    fn siguiente(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn rango(&mut self, n: u64) -> u64 {
        self.siguiente() % n
    }
}

fn generar_expresion(r: &mut Azar, prof: u32, vars: &[&str]) -> String {
    if prof >= 2 && r.rango(7) == 0 {
        return format!(
            "({} ? {} : {})",
            generar_condicion(r, vars),
            generar_expresion(r, prof - 1, vars),
            generar_expresion(r, prof - 1, vars)
        );
    }
    if prof == 0 || r.rango(4) == 0 {
        if !vars.is_empty() && r.rango(5) == 0 {
            return format!("g({})", vars[r.rango(vars.len() as u64) as usize]);
        }
        if !vars.is_empty() && r.rango(2) == 0 {
            vars[r.rango(vars.len() as u64) as usize].to_string()
        } else {
            (r.rango(21) as i64 - 10).to_string()
        }
    } else {
        let op = ["+", "-", "*"][r.rango(3) as usize];
        format!(
            "({} {} {})",
            generar_expresion(r, prof - 1, vars),
            op,
            generar_expresion(r, prof - 1, vars)
        )
    }
}

fn generar_condicion_simple(r: &mut Azar, vars: &[&str]) -> String {
    let op = ["<", ">", "<=", ">=", "==", "!="][r.rango(6) as usize];
    format!(
        "{} {} {}",
        generar_expresion(r, 1, vars),
        op,
        generar_expresion(r, 1, vars)
    )
}

fn generar_condicion(r: &mut Azar, vars: &[&str]) -> String {
    if r.rango(3) == 0 {
        let op = ["y", "o"][r.rango(2) as usize];
        return format!(
            "({} {} {})",
            generar_condicion_simple(r, vars),
            op,
            generar_condicion_simple(r, vars)
        );
    }
    generar_condicion_simple(r, vars)
}

fn generar_programa(r: &mut Azar) -> String {
    let vars = ["a", "b", "k"];
    let vueltas = 2 + r.rango(4);
    format!(
        "funcion g(v: Entero) -> Entero {{ retornar v * 2 + 1 }}\nfuncion f(a: Entero, b: Entero) -> Entero\n{{\n    variable r = {}\n    si ({}) {{ r = {} }} sino {{ r = {} }}\n    variable k = 0\n    mientras (k < {vueltas}) {{ r = r + {}; k = k + 1 }}\n    retornar r\n}}\nvariable k1 = {}\nvariable k2 = {}\nvariable arr = [k1, k2, f(k1, k2)]\nescribir(f(k1, k2))\nescribir(arr[2])\nescribir(g(k1))\nvariable s1 = \"a\"\nvariable s2 = \"b\"\nescribir(s1 + s2)\nescribir(s1 + s2 == \"ab\")\nvariable m = {{\"x\": k1, \"y\": f(k1, k2)}}\nescribir(m[\"x\"] + m[\"y\"])\n",
        generar_expresion(r, 2, &["a", "b"]),
        generar_condicion(r, &["a", "b"]),
        generar_expresion(r, 2, &["a", "b"]),
        generar_expresion(r, 2, &["a", "b"]),
        generar_expresion(r, 1, &vars),
        r.rango(11) as i64 - 5,
        r.rango(11) as i64 - 5
    )
}

fn ejecutar_bytecode(mut bytecode: Vec<Opcode>) -> Result<Vec<String>, String> {
    let mut vm = forja::vm_fast::ForjaFast::nuevo();
    vm.cargar_bytecode(std::mem::take(&mut bytecode));
    vm.ejecutar().map_err(|e| format!("{e}"))?;
    Ok(vm.obtener_salida().to_vec())
}

fn variable_entorno(nombre: &str) -> Option<String> {
    std::env::var(nombre).ok().filter(|v| !v.trim().is_empty())
}

/// Compila y ejecuta por la ruta AOT (LLVM + clang) si `clang` está en PATH.
/// Devuelve `None` si no hay clang o el programa no baja a nativo.
fn ejecutar_aot(fuente: &str, caso: usize) -> Option<Result<Vec<String>, String>> {
    let clang = std::process::Command::new("clang")
        .arg("--version")
        .output()
        .ok()?;
    if !clang.status.success() {
        return None;
    }
    let ir = forja::compilar_a_llvm(fuente).ok()?;
    let directorio_temporal =
        std::env::temp_dir().join(format!("forja_dif_aot_{}_{caso}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directorio_temporal);
    std::fs::create_dir_all(&directorio_temporal).unwrap();
    let ll = directorio_temporal.join("main.ll");
    let rt = directorio_temporal.join("rt.c");
    std::fs::write(&ll, ir).unwrap();
    std::fs::write(&rt, forja::backend_llvm::RUNTIME_BASE_C).unwrap();
    let exe = directorio_temporal.join(if cfg!(windows) { "p.exe" } else { "p" });
    let compilacion = std::process::Command::new("clang")
        .args(["-O1", "-Wno-override-module", "-DFORJA_RT_MIN", "-o"])
        .arg(&exe)
        .arg(&ll)
        .arg(&rt)
        .output()
        .ok()?;
    if !compilacion.status.success() {
        let _ = std::fs::remove_dir_all(&directorio_temporal);
        return None;
    }
    let ejecucion = std::process::Command::new(&exe).output().ok();
    let _ = std::fs::remove_dir_all(&directorio_temporal);
    let salida = ejecucion?;
    if !salida.status.success() {
        return Some(Err(String::from_utf8_lossy(&salida.stderr).into_owned()));
    }
    Some(Ok(String::from_utf8_lossy(&salida.stdout)
        .lines()
        .map(str::to_string)
        .collect()))
}

#[test]
fn programas_aleatorios_dan_la_misma_salida_en_cada_ruta() {
    let raiz = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let semilla = variable_entorno("FORJA_DIFERENCIAL_SEMILLA")
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0x5eed_1234_abcd_0001);
    let casos = variable_entorno("FORJA_DIFERENCIAL_CASOS")
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(150);
    let con_aot = variable_entorno("FORJA_DIFERENCIAL_AOT").as_deref() == Some("1");
    let mut r = Azar::nuevo(semilla);
    let mut comparados_ir = 0usize;
    for caso in 0..casos {
        let fuente = generar_programa(&mut r);
        let auto = forja::compilar_pipeline_completa(&fuente)
            .unwrap_or_else(|e| panic!("caso {caso}: auto no compila: {e}\n{fuente}"));
        let salida_auto = ejecutar_bytecode(auto.0)
            .unwrap_or_else(|e| panic!("caso {caso}: auto falla al ejecutar: {e}\n{fuente}"));

        let ast = forja::compilar_pipeline_completa_desde_ast(&fuente, raiz)
            .unwrap_or_else(|e| panic!("caso {caso}: AST no compila: {e}\n{fuente}"));
        let salida_ast = ejecutar_bytecode(ast.0)
            .unwrap_or_else(|e| panic!("caso {caso}: AST falla al ejecutar: {e}\n{fuente}"));
        assert_eq!(
            salida_auto, salida_ast,
            "caso {caso}: auto vs AST difieren\n{fuente}"
        );

        if let Ok(ir) = forja::compilar_pipeline_completa_desde_ir(&fuente, raiz) {
            let salida_ir = ejecutar_bytecode(ir.0)
                .unwrap_or_else(|e| panic!("caso {caso}: IR falla al ejecutar: {e}\n{fuente}"));
            assert_eq!(
                salida_auto, salida_ir,
                "caso {caso}: auto vs IR difieren\n{fuente}"
            );
            comparados_ir += 1;
        }

        if con_aot {
            if let Some(resultado_aot) = ejecutar_aot(&fuente, caso) {
                let salida_aot = resultado_aot.unwrap_or_else(|e| {
                    panic!("caso {caso}: AOT falla al ejecutar: {e}\n{fuente}")
                });
                assert_eq!(
                    salida_auto, salida_aot,
                    "caso {caso}: VM vs AOT difieren\n{fuente}"
                );
            }
        }
    }
    assert!(
        comparados_ir > 0,
        "la ruta IR nunca compiló ningún caso; el diferencial no sirvió"
    );
}
