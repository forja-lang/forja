//! Contratos de ejecución del lenguaje: un caso por posibilidad de código.
//!
//! Cada caso corre por las dos rutas que un usuario puede usar y tiene que dar
//! **exactamente** lo esperado en ambas:
//!
//! - `forja ejecutar caso.fa` (VM, el intérprete de referencia),
//! - `forja aot caso.fa` (nativo estricto, sin caer a bytecode) y después el
//!   ejecutable.
//!
//! Los casos que piden datos por teclado (`leer()`) reciben su entrada por
//! stdin; todos corren con timeout para que un cuelgue falle el test en vez de
//! colgar el CI.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

/// Tope por corrida (compilación incluida la del caso aparte).
const TIMEOUT: Duration = Duration::from_secs(90);

struct Caso {
    nombre: &'static str,
    fuente: &'static str,
    /// Lo que se escribe en stdin (vacío si el caso no lee).
    stdin: &'static str,
    /// Salida estándar exacta (con `\n` final).
    esperado: &'static str,
}

fn casos() -> Vec<Caso> {
    vec![
        Caso {
            nombre: "literales_y_aritmetica",
            fuente: r#"
escribir(42)
escribir(-7)
escribir(1.5)
escribir(verdadero)
escribir(nulo)
escribir("hola")
escribir(2 + 3 * 4)
escribir(10 / 4)
escribir(10 % 3)
escribir((2 + 3) * 4)
"#,
            stdin: "",
            esperado: "42\n-7\n1.5\nverdadero\nnulo\nhola\n14\n2\n1\n20\n",
        },
        Caso {
            nombre: "decimales",
            fuente: r#"
variable a = 1.5
variable b = 0.25
escribir(a + b)
escribir(a - b)
escribir(a * b)
escribir(a / b)
escribir(a > b)
escribir(a_texto(a) + "|" + a_texto(b))
"#,
            stdin: "",
            esperado: "1.75\n1.25\n0.375\n6\nverdadero\n1.5|0.25\n",
        },
        Caso {
            nombre: "exacto",
            fuente: r#"
variable precio: Exacto = 1999e-2
escribir(precio)
variable total: Exacto = precio * 3
escribir(total)
escribir(precio + 0.01e0)
escribir(total > precio)
"#,
            stdin: "",
            esperado: "19.99\n59.97\n20.00\nverdadero\n",
        },
        Caso {
            nombre: "textos",
            fuente: r#"
variable t = "La Casa de Papel"
escribir(longitud(t))
escribir(t[0])
escribir(subcadena(t, 3, 4))
escribir(a_mayusculas(t))
escribir(a_minusculas(t))
escribir(contiene(t, "Casa"))
escribir(empieza_con(t, "La"))
escribir(termina_con(t, "Papel"))
escribir(t == "La Casa de Papel")
escribir("x" + "y")
"#,
            stdin: "",
            esperado: "16\nL\nCasa\nLA CASA DE PAPEL\nla casa de papel\nverdadero\nverdadero\nverdadero\nverdadero\nxy\n",
        },
        Caso {
            nombre: "condicionales",
            fuente: r#"
funcion clasificar(n) {
    si (n < 0) { retornar "negativo" }
    sino { si (n == 0) { retornar "cero" } sino { retornar "positivo" } }
}
escribir(clasificar(-3))
escribir(clasificar(0))
escribir(clasificar(5))
escribir(verdadero y falso)
escribir(verdadero o falso)
escribir(no verdadero)
escribir(1 <= 1 y 2 != 3)
"#,
            stdin: "",
            esperado: "negativo\ncero\npositivo\nfalso\nverdadero\nfalso\nverdadero\n",
        },
        Caso {
            nombre: "bucles",
            fuente: r#"
variable suma = 0
mientras (suma < 6) { suma = suma + 2 }
escribir(suma)
para (variable i = 1; i <= 3; i = i + 1) { escribir("i=" + i) }
repetir (2) { escribir("r") }
variable k = 0
mientras (verdadero) {
    k = k + 1
    si (k == 2) { continuar }
    si (k == 4) { romper }
    escribir("k=" + k)
}
"#,
            stdin: "",
            esperado: "6\ni=1\ni=2\ni=3\nr\nr\nk=1\nk=3\n",
        },
        Caso {
            nombre: "funciones_y_recursion",
            fuente: r#"
funcion factorial(n: Entero) -> Entero {
    si (n <= 1) { retornar 1 }
    retornar n * factorial(n - 1)
}
funcion fibonacci(n: Entero) -> Entero {
    si (n < 2) { retornar n }
    retornar fibonacci(n - 1) + fibonacci(n - 2)
}
funcion sumar_todo(a: Entero, b: Entero, c: Entero) -> Entero { retornar a + b + c }
escribir(factorial(6))
escribir(fibonacci(10))
escribir(sumar_todo(1, 2, 3))
"#,
            stdin: "",
            esperado: "720\n55\n6\n",
        },
        Caso {
            nombre: "closures_y_alto_orden",
            fuente: r#"
importar "std/colecciones"
variable base = 10
variable sumar_base = func(x) { retornar x + base }
escribir(sumar_base(5))
variable doblar = func(x) { retornar x * 2 }
escribir(a_texto(mapa([1, 2, 3], doblar)))
escribir(a_texto(filtrar([1, 2, 3, 4], func(x) { retornar x % 2 == 0 })))
escribir(reducir([1, 2, 3, 4], func(acc, x) { retornar acc + x }, 0))
"#,
            stdin: "",
            esperado: "15\n[2,4,6]\n[2,4]\n10\n",
        },
        Caso {
            nombre: "arreglos",
            fuente: r#"
variable a = [1, 2, 3]
a.empujar(4)
escribir(longitud(a))
escribir(a[0])
a[0] = 9
escribir(a)
escribir(a_texto([1, 2, 3]))
variable mix = [1, "dos", verdadero, nulo]
escribir(a_texto(mix))
escribir(a_texto([]))
escribir(a_texto([1, 2] + [3]))
"#,
            stdin: "",
            esperado: "4\n1\n[9,2,3,4]\n[1,2,3]\n[1,dos,verdadero,nulo]\n[]\n[1,2,3]\n",
        },
        Caso {
            nombre: "mapas",
            fuente: r#"
variable m = {"b": 2, "a": 1}
escribir(m["a"])
escribir(m["b"])
importar "std/colecciones"
m["c"] = 3
escribir(longitud(claves(m)))
escribir(m)
escribir(a_texto(m))
escribir(m["falta"] == nulo)
escribir(a_texto(quitar_claves(m, ["b"])))
"#,
            stdin: "",
            esperado: "1\n2\n3\n{\"a\":1,\"b\":2,\"c\":3}\n{\"a\":1,\"b\":2,\"c\":3}\nverdadero\n{\"a\":1,\"c\":3}\n",
        },
        Caso {
            nombre: "clases_objetos_y_estructuras",
            fuente: r#"
clase Persona {
    nombre
    edad
    constructor(nombre, edad) {
        este.nombre = nombre
        este.edad = edad
    }
    funcion saludar() -> Texto {
        retornar "Hola " + este.nombre
    }
}
variable p = nuevo Persona("Ana", 30)
escribir(p.saludar())
escribir(p.nombre + " (" + p.edad + ")")
clase Punto {
    x
    y
}
variable q = nuevo Punto { x: 3, y: 4 }
escribir(q.x + " (" + q.y + ")")
variable config = {"host": "localhost", "puerto": 8080}
escribir(config.host + ":" + config.puerto)
"#,
            stdin: "",
            esperado: "Hola Ana\nAna (30)\n3 (4)\nlocalhost:8080\n",
        },
        Caso {
            nombre: "enums_y_coincidir",
            fuente: r#"
tipo Color = Rojo | Verde | Azul
variable c = Verde
coincidir (c) {
    caso Rojo -> { escribir("rojo") }
    caso Verde -> { escribir("verde") }
    caso Azul -> { escribir("azul") }
}
variable r = Ok(5)
coincidir (r) {
    caso Ok(v) -> { escribir("ok " + v) }
    caso Error(e) -> { escribir("err " + e) }
}
"#,
            stdin: "",
            esperado: "verde\nok 5\n",
        },
        Caso {
            nombre: "resultados_y_opciones",
            fuente: r#"
funcion dividir(a: Entero, b: Entero) {
    si (b == 0) { retornar Error("dividir por cero") }
    retornar Ok(a / b)
}
coincidir (dividir(10, 2)) {
    caso Ok(v) -> { escribir("ok " + v) }
    caso Error(e) -> { escribir("err " + e) }
}
coincidir (dividir(10, 0)) {
    caso Ok(v) -> { escribir("ok " + v) }
    caso Error(e) -> { escribir("err " + e) }
}
variable o: Opcion<Texto> = Algo("dato")
coincidir (o) {
    caso Algo(v) -> { escribir("algo " + v) }
    caso Nada -> { escribir("nada") }
}
"#,
            stdin: "",
            esperado: "ok 5\nerr dividir por cero\nalgo dato\n",
        },
        Caso {
            nombre: "entrada_por_teclado",
            fuente: r#"
variable nombre = leer()
variable apellido = leer()
variable edad = leer()
escribir("Hola " + nombre + " " + apellido)
escribir("Edad: " + edad)
escribir("largo: " + longitud(nombre))
"#,
            stdin: "Ana\nLopez\n30\n",
            esperado: "Hola Ana Lopez\nEdad: 30\nlargo: 3\n",
        },
        Caso {
            nombre: "json",
            fuente: r#"
importar "std/json"
coincidir (json.parsear("{\"a\": 1, \"b\": \"x\", \"c\": [true, null]}")) {
    caso Ok(v) -> {
        escribir(v["a"])
        escribir(v["b"])
        escribir(a_texto(v["c"]))
    }
    caso Error(e) -> { escribir("err " + e.mensaje) }
}
coincidir (json.parsear("{invalido}")) {
    caso Ok(v) -> { escribir("no") }
    caso Error(e) -> { escribir(e.mensaje) }
}
variable m = {"b": 2, "a": [1, "x", verdadero]}
coincidir (json.serializar(m)) {
    caso Ok(t) -> { escribir(t) }
    caso Error(e) -> { escribir("err " + e.mensaje) }
}
"#,
            stdin: "",
            esperado: "1\nx\n[verdadero,nulo]\nkey must be a string at line 1 column 2\n{\"a\":[1,\"x\",true],\"b\":2}\n",
        },
        Caso {
            nombre: "csv_y_toml",
            fuente: r#"
importar "std/csv"
importar "std/toml"
coincidir (csv.parsear("a,b\n1,2\n3,4")) {
    caso Ok(f) -> { escribir(a_texto(f)) }
    caso Error(e) -> { escribir("err " + e.mensaje) }
}
coincidir (toml.parsear("activo = true\nn = 3")) {
    caso Ok(t) -> {
        escribir(t["activo"])
        escribir(t["n"])
    }
    caso Error(e) -> { escribir("err " + e.mensaje) }
}
"#,
            stdin: "",
            esperado: "[[a,b],[1,2],[3,4]]\nverdadero\n3\n",
        },
        Caso {
            nombre: "hash_y_base64",
            fuente: r#"
importar "std/hash"
escribir(_sha256("abc"))
escribir(_sha224("abc"))
escribir(_sha1("abc"))
escribir(_hmac_sha256("clave", "mensaje"))
escribir(_base64_codificar("forja"))
escribir(_base64_decodificar("Zm9yamE="))
"#,
            stdin: "",
            esperado: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad\n\
23097d223405d8228642a477bda255b32aadbce4bda0b3f7e36c9da7\n\
a9993e364706816aba3e25717850c26c9cd0d89d\n\
17e8847a84636888af5a7abe0910e50a0fa28d6f1d3591a175e6e01fcf80b412\n\
Zm9yamE=\n\
forja\n",
        },
        Caso {
            nombre: "url",
            fuente: r#"
importar "std/url"
coincidir (url.parsear("https://ejemplo.com:8080/a/b?x=1&y=2")) {
    caso Ok(u) -> {
        escribir(u["esquema"])
        escribir(u["host"])
        escribir(u["puerto"])
        escribir(u["ruta"])
        escribir(u["query"])
    }
    caso Error(e) -> { escribir("err " + e.mensaje) }
}
escribir(url.construir("https", "ejemplo.com", 0, "/ruta", "a=1"))
escribir(_url_codificar("hola mundo"))
escribir(_url_decodificar("hola+mundo"))
"#,
            stdin: "",
            esperado: "https\nejemplo.com\n8080\n/a/b\nx=1&y=2\nhttps://ejemplo.com/ruta?a=1\nhola+mundo\nhola mundo\n",
        },
        Caso {
            nombre: "fecha_y_hora",
            fuente: r#"
importar "std/fecha"
escribir(fecha.formatear(0, "%Y-%m-%d"))
escribir(fecha.formato_corto(86400))
escribir(fecha.sumar_dias(0, 1))
"#,
            stdin: "",
            esperado: "1970-01-01\n02/01/1970\n86400\n",
        },
        Caso {
            nombre: "aleatorio_con_semilla",
            fuente: r#"
importar "std/aleatorio"
aleatorio.semilla(1234)
escribir(aleatorio.entero(100))
escribir(aleatorio.entero(100))
escribir(aleatorio.entero_entre(5, 7))
"#,
            stdin: "",
            esperado: "31\n93\n5\n",
        },
        Caso {
            nombre: "archivos_y_entorno",
            fuente: r#"
importar "std/archivo"
importar "std/env"
importar "std/sistema"
variable base = sistema.directorio_temporal() + "/forja_contrato_test.txt"
coincidir (archivo.escribir_archivo(base, "hola")) {
    caso Ok(_) -> { escribir("escrito") }
    caso Error(e) -> { escribir("err " + e.mensaje) }
}
escribir(archivo.existe_archivo(base))
coincidir (archivo.leer_archivo(base)) {
    caso Ok(t) -> { escribir(t) }
    caso Error(e) -> { escribir("err " + e.mensaje) }
}
coincidir (archivo.tamano_archivo(base)) {
    caso Ok(n) -> { escribir(n) }
    caso Error(e) -> { escribir("err " + e.mensaje) }
}
coincidir (archivo.eliminar_archivo(base)) {
    caso Ok(_) -> { escribir("borrado") }
    caso Error(e) -> { escribir("err " + e.mensaje) }
}
escribir(archivo.existe_archivo(base))
env.establecer("FORJA_CONTRATO", "1")
coincidir (env.obtener_variable("FORJA_CONTRATO")) {
    caso Algo(v) -> { escribir(v) }
    caso Nada -> { escribir("nada") }
}
env.eliminar("FORJA_CONTRATO")
escribir(env.existe_variable("FORJA_CONTRATO"))
"#,
            stdin: "",
            esperado: "escrito\nverdadero\nhola\n4\nborrado\nfalso\n1\nfalso\n",
        },
        Caso {
            nombre: "proceso_externo",
            fuente: r#"
importar "std/proceso"
variable r = proceso.ejecutar("echo forja")
coincidir (r) {
    caso Ok(s) -> {
        escribir(recortar(s.stdout))
        escribir(s.codigo_salida)
    }
    caso Error(e) -> { escribir("err " + e.mensaje) }
}
"#,
            stdin: "",
            esperado: "forja\n0\n",
        },
        Caso {
            nombre: "hilos_y_canales",
            fuente: r#"
variable tx, rx = canal()
hilo {
    tx.enviar("desde el hilo")
}
escribir(rx.recibir())
"#,
            stdin: "",
            esperado: "desde el hilo\n",
        },
        Caso {
            nombre: "contratos_de_funcion",
            fuente: r#"
funcion doble(x: Entero) -> Entero
    requiere x >= 0, "x debe ser no negativo"
    asegura resultado == x * 2, "el doble no coincide"
{
    retornar x * 2
}
escribir(doble(4))
"#,
            stdin: "",
            esperado: "8\n",
        },
        Caso {
            nombre: "multilinea_y_escapes",
            fuente: r#"
escribir("linea1\nlinea2")
escribir("tab\tfin")
escribir("comilla \" dentro")
escribir("unicode: ñ á é")
escribir("barra \\ invertida")
"#,
            stdin: "",
            esperado: "linea1\nlinea2\ntab\tfin\ncomilla \" dentro\nunicode: ñ á é\nbarra \\ invertida\n",
        },
    ]
}

fn correr(mut cmd: Command, stdin: &str) -> Output {
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("NO_COLOR", "1");
    let mut hijo = cmd.spawn().expect("no se pudo lanzar el proceso");
    if let Some(mut entrada) = hijo.stdin.take() {
        let _ = entrada.write_all(stdin.as_bytes());
    }
    let inicio = Instant::now();
    loop {
        match hijo.try_wait().expect("try_wait") {
            Some(_) => break,
            None if inicio.elapsed() > TIMEOUT => {
                let _ = hijo.kill();
                let salida = hijo.wait_with_output().expect("wait");
                let mut stderr = salida.stderr;
                stderr.extend_from_slice(
                    format!(
                        "TIMEOUT ({:?}) tras {}s\n",
                        cmd.get_program(),
                        TIMEOUT.as_secs()
                    )
                    .as_bytes(),
                );
                return Output {
                    status: salida.status,
                    stdout: salida.stdout,
                    stderr,
                };
            }
            None => std::thread::sleep(Duration::from_millis(20)),
        }
    }
    hijo.wait_with_output().expect("wait_with_output")
}

fn normalizar(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

fn hay_clang() -> bool {
    Command::new("clang").arg("--version").output().is_ok()
}

fn raiz_repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

/// Cada caso del lenguaje corre en la VM y en el AOT nativo y tiene que dar lo
/// esperado en las dos (no alcanza con que den lo mismo entre sí: si las dos
/// rutas mienten igual, esto falla).
#[test]
fn contratos_del_lenguaje() {
    let repo = raiz_repo();
    let forja = env!("CARGO_BIN_EXE_forja");
    let nativo = hay_clang();
    let mut fallos: Vec<String> = Vec::new();
    let directorio = std::env::temp_dir().join(format!("forja_contratos_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directorio);
    std::fs::create_dir_all(&directorio).unwrap();

    for caso in casos() {
        let fa = directorio.join(format!("{}.fa", caso.nombre));
        std::fs::write(&fa, caso.fuente).unwrap();

        // Ruta VM (`forja ejecutar`).
        let mut cmd = Command::new(forja);
        cmd.arg("ejecutar").arg(&fa).current_dir(&repo);
        let vm = correr(cmd, caso.stdin);
        let salida_vm = normalizar(&vm.stdout);
        if !vm.status.success() || salida_vm != caso.esperado {
            fallos.push(format!(
                "[{}] VM{}\n  esperado: {:?}\n  obtenido: {:?}\n  stderr: {}",
                caso.nombre,
                if vm.status.success() {
                    ""
                } else {
                    " (código != 0)"
                },
                caso.esperado,
                salida_vm,
                normalizar(&vm.stderr).trim()
            ));
        }

        // Ruta AOT nativa (sin fallback a bytecode).
        if nativo {
            let exe = directorio.join(if cfg!(windows) {
                format!("{}.exe", caso.nombre)
            } else {
                caso.nombre.to_string()
            });
            let mut cmd = Command::new(forja);
            cmd.arg("aot").arg(&fa).arg(&exe).current_dir(&repo);
            let aot = correr(cmd, "");
            if !aot.status.success() || !exe.is_file() {
                fallos.push(format!(
                    "[{}] AOT no compiló{}\n  {}",
                    caso.nombre,
                    if aot.status.success() {
                        ""
                    } else {
                        " (código != 0)"
                    },
                    normalizar(&aot.stderr).trim()
                ));
            } else {
                let mut cmd = Command::new(&exe);
                cmd.current_dir(&directorio);
                let nat = correr(cmd, caso.stdin);
                let salida_nat = normalizar(&nat.stdout);
                if !nat.status.success() || salida_nat != caso.esperado {
                    fallos.push(format!(
                        "[{}] AOT{}\n  esperado: {:?}\n  obtenido: {:?}\n  stderr: {}",
                        caso.nombre,
                        if nat.status.success() {
                            ""
                        } else {
                            " (código != 0)"
                        },
                        caso.esperado,
                        salida_nat,
                        normalizar(&nat.stderr).trim()
                    ));
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&directorio);
    assert!(
        fallos.is_empty(),
        "{} caso(s) de contrato fallaron:\n\n{}",
        fallos.len(),
        fallos.join("\n")
    );
}
