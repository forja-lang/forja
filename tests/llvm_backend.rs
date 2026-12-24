//! El backend LLVM (lowering nuevo) debe generar LLVM IR válido y ejecutable:
//! aritmética, control de flujo, funciones, texto tipado, arreglos, clases y
//! globals. Cuando hay `clang` en PATH, además se compila y se ejecuta.

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

/// Librerías extra del runtime: winsock (`runtime.c`) no está en la libc de
/// Windows y hay que pedirla al linkear.
const LINK_RUNTIME: &[&str] = if cfg!(windows) {
    &["-lws2_32", "-lgdi32", "-luser32"]
} else if cfg!(target_os = "linux") {
    &["-lm", "-l:libX11.so.6", "-pthread", "-ldl"]
} else if cfg!(target_os = "macos") {
    &[
        "-framework",
        "Cocoa",
        "-framework",
        "CoreGraphics",
        "-framework",
        "CoreFoundation",
        "-framework",
        "Security",
    ]
} else {
    &["-lm", "-pthread"]
};

/// En macOS el runtime incluye la ventana Cocoa en Objective-C (`.m`).
fn ruta_runtime(directorio: &std::path::Path) -> PathBuf {
    directorio.join(if cfg!(target_os = "macos") {
        "forja_rt.m"
    } else {
        "forja_rt.c"
    })
}

fn ir(fuente: &str) -> String {
    forja::compilar_a_llvm(fuente).expect("LLVM IR")
}

fn sufijo_unico() -> String {
    static CONTADOR: AtomicU64 = AtomicU64::new(0);
    let n = CONTADOR.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{n}_{nanos}")
}

fn hay_clang() -> bool {
    Command::new("clang")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Compila el fuente a nativo con clang + el runtime de soporte y devuelve la
/// salida estándar. `None` si no hay clang.
fn ejecutar_nativo(fuente: &str) -> Option<String> {
    let (codigo, salida) = ejecutar_nativo_con_codigo(fuente)?;
    assert!(codigo == 0, "el binario salió con {codigo}: {salida}");
    Some(salida)
}

/// Igual que [`ejecutar_nativo`] pero devuelve el código de salida y no falla si
/// el programa aborta (contratos, errores de runtime).
fn ejecutar_nativo_con_codigo(fuente: &str) -> Option<(i32, String)> {
    if !hay_clang() {
        return None;
    }
    let directorio: PathBuf = std::env::temp_dir().join(format!(
        "forja_llvm_test_{}_{}",
        std::process::id(),
        sufijo_unico()
    ));
    std::fs::create_dir_all(&directorio).expect("dir temporal");
    let ll = directorio.join("main.ll");
    let rt = ruta_runtime(&directorio);
    let exe = directorio.join(if cfg!(windows) { "main.exe" } else { "main" });
    std::fs::write(&ll, ir(fuente)).expect("escribir .ll");
    std::fs::write(&rt, forja::backend_llvm::RUNTIME_C).expect("escribir runtime");
    let salida = Command::new("clang")
        .args(["-O1", "-w"])
        .args(LINK_RUNTIME)
        .arg("-o")
        .arg(&exe)
        .arg(&ll)
        .arg(&rt)
        .output()
        .expect("clang");
    assert!(
        salida.status.success(),
        "clang falló:\n{}{}",
        String::from_utf8_lossy(&salida.stdout),
        String::from_utf8_lossy(&salida.stderr)
    );
    let corrida = Command::new(&exe).output().expect("ejecutar");
    let _ = std::fs::remove_dir_all(&directorio);
    let mut salida = String::from_utf8_lossy(&corrida.stdout).to_string();
    // En Windows la CRT traduce \n a \r\n al escribir a stdout; en Unix no.
    #[cfg(windows)]
    {
        salida = salida.replace("\r\n", "\n");
    }
    salida.push_str(&String::from_utf8_lossy(&corrida.stderr));
    Some((corrida.status.code().unwrap_or(-1), salida))
}

#[test]
fn llvm_genera_ir_de_funciones_y_aritmetica() {
    let fuente = r#"
funcion sumar(a: Entero, b: Entero) -> Entero {
    retornar a + b
}
variable x = sumar(2, 3)
escribir(x)
"#;
    let ir = ir(fuente);
    assert!(ir.contains("define"), "falta define:\n{ir}");
    assert!(ir.contains("add"), "falta add:\n{ir}");
    assert!(ir.contains("ret"), "falta ret:\n{ir}");
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida.trim(), "5");
    }
}

#[test]
fn llvm_genera_control_de_flujo() {
    let fuente = r#"
variable x = 3
si (x > 2) {
    escribir("mayor")
} sino {
    escribir("menor")
}
"#;
    let ir = ir(fuente);
    assert!(ir.contains("icmp"), "falta icmp:\n{ir}");
    assert!(ir.contains("br "), "falta branch:\n{ir}");
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida.trim(), "mayor");
    }
}

/// Bug §1 de `plans/BUGS-BACKEND-LLVM.md`: `Texto + Entero` fuera de `escribir`
/// sumaba la dirección del literal. Ahora concatena.
#[test]
fn texto_mas_entero_concatena_en_variables_y_retornos() {
    let fuente = r#"
funcion etiqueta(n: Entero) -> Texto {
    retornar "a" + n + "b"
}
variable s = "x = " + 5
escribir(s)
escribir(etiqueta(7))
"#;
    let ir = ir(fuente);
    assert!(ir.contains("@forja_concat"), "falta forja_concat:\n{ir}");
    assert!(!ir.contains("add i64"), "no debe sumar punteros:\n{ir}");
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida, "x = 5\na7b\n");
    }
}

/// Bug §2: variables de nivel superior sin `main` generaban IR inválido
/// (`store` a nivel de módulo).
#[test]
fn globales_sin_principal_generan_ir_valido() {
    // Bug §2 del plan: los `variable` de nivel superior generaban `store` a
    // nivel de módulo (IR inválido). Ahora viven en `@forja_init`; además, si
    // ninguna función las usa, son `alloca` locales (más rápidas que un global).
    let fuente = r#"
variable a = 5
variable b = a * 2
escribir("r = " + b)
"#;
    let ir_local = ir(fuente);
    assert!(
        ir_local.contains("define internal void @forja_init"),
        "falta forja_init:
{ir_local}"
    );
    assert!(
        ir_local.contains("= alloca i64") && ir_local.contains("%a."),
        "falta alloca de a:
{ir_local}"
    );
    // No hay instrucciones de nivel de módulo (`store` fuera de un define).
    for l in ir_local.lines() {
        let t = l.trim_start();
        if t.contains("store i64 5") {
            assert_ne!(
                l, t,
                "store a nivel de módulo:
{l}"
            );
        }
    }
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida.trim(), "r = 10");
    }

    // Si una función la usa, sí se emite como global real.
    let con_funcion = r#"
variable a = 5
funcion leer() -> Entero { retornar a }
escribir(leer())
"#;
    let ir_global = ir(con_funcion);
    assert!(
        ir_global.contains("@g_a = internal global i64 5")
            || ir_global.contains("@g_a = internal global i64 0"),
        "falta global @g_a:
{ir_global}"
    );
    if let Some(salida) = ejecutar_nativo(con_funcion) {
        assert_eq!(salida.trim(), "5");
    }
}

#[test]
fn arreglos_y_longitud() {
    let fuente = r#"
variable a = [1, 2, 3]
a[1] = 40
variable s = 0
variable i = 0
mientras (i < longitud(a)) {
    s = s + a[i]
    i = i + 1
}
escribir(s)
escribir(longitud(a))
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida, "44\n3\n");
    }
}

#[test]
fn clases_con_constructor_campos_y_metodos() {
    let fuente = r#"
clase Caja {
    variable valor: Entero
    constructor(v: Entero) {
        este.valor = v
    }
    funcion doble() -> Entero {
        retornar este.valor * 2
    }
}
variable c = nuevo Caja(21)
escribir(c.doble())
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida.trim(), "42");
    }
}

#[test]
fn despacho_dinamico_por_rasgo() {
    // Un campo sin anotar guarda objetos de varias clases: el método se resuelve
    // por el tag de la clase en tiempo de ejecución.
    let fuente = r#"
rasgo Saludo {
    funcion saludar() -> Texto
}

clase Formal {
    constructor() {}
}
implementa Saludo para Formal {
    funcion saludar() -> Texto {
        retornar "buenas"
    }
}

clase Informal {
    constructor() {}
}
implementa Saludo para Informal {
    funcion saludar() -> Texto {
        retornar "hola"
    }
}

clase Persona {
    variable saludo
    constructor(s) {
        este.saludo = s
    }
    funcion hablar() -> Texto {
        retornar este.saludo.saludar()
    }
}

escribir(nuevo Persona(nuevo Formal()).hablar())
escribir(nuevo Persona(nuevo Informal()).hablar())
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida.trim(), "buenas\nhola");
    }
}

#[test]
fn arreglos_de_decimal() {
    // La casilla de un arreglo es un i64: un `Decimal` viaja bit-casteado y se
    // lee de vuelta como double (antes se truncaba a entero al guardarlo).
    let fuente = r#"
variable medias = [0, 2.5, 7.5]
escribir(medias[1])
variable i = 1
mientras (i < longitud(medias)) {
    escribir(medias[i])
    i = i + 1
}
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida.trim(), "2.5\n2.5\n7.5");
    }
}

#[test]
fn texto_en_aritmetica_da_nulo_como_la_vm() {
    // Mezclar un Texto con un número no es aritmética ni comparación: la VM
    // devuelve `nulo` y `falso` (antes se convertía el texto a número).
    let fuente = r#"
variable t = "" + 10
escribir(t - 1)
escribir(7 == t)
escribir(7 != t)
escribir(t == t)
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(
            salida.trim(),
            "nulo
falso
verdadero
verdadero"
        );
    }
}

#[test]
fn precondiciones_abortan_con_el_mensaje_de_la_vm() {
    let fuente = r#"
funcion dividir(a: Entero, b: Entero) -> Entero
    requiere b != 0, "No dividir por cero"
{
    retornar a / b
}
escribir(dividir(10, 2))
escribir(dividir(10, 0))
escribir("no se llega")
"#;
    if let Some((codigo, salida)) = ejecutar_nativo_con_codigo(fuente) {
        assert!(
            salida.contains("Error en ejecución: contrato violado: precondición no se cumple: No dividir por cero"),
            "salida inesperada: {salida}"
        );
        assert!(
            !salida.contains("no se llega"),
            "siguió después del contrato"
        );
        assert_ne!(codigo, 0, "debería abortar");
    }
}

#[test]
fn casilla_con_numero_se_comporta_como_la_vm() {
    // La VM decide por el valor: `c.f[0]` guarda un entero, así que `longitud`
    // da 0, `[i]` da `nulo` y `escribir` imprime el número. Antes la ruta nativa
    // lo leía como `%ForjaArreglo` y hacía segfault.
    // shortcut: `nulo` y el entero 0 comparten representación en la casilla, así
    // que `c.f[0][0]` imprime 0 y no "nulo" (la VM sí los distingue). Upgrade:
    // valores con tag, como el `Value` de la VM.
    let fuente = r#"
clase C {
    f
    constructor() { este.f = [] }
}
funcion main() {
    variable c = nuevo C()
    c.f[0] = 1
    escribir("slot=" + c.f[0])
    escribir("long=" + longitud(c.f[0]))
    escribir("sub=" + c.f[0][0])
}
main()
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        let limpio = salida.replace("\r\n", "\n");
        assert_eq!(limpio.trim(), "slot=1\nlong=0\nsub=0");
    }
}

#[test]
fn indice_fuera_de_rango_no_aborta_y_la_casilla_crece() {
    // La VM no aborta por índice fuera de rango: lee la casilla que no está y
    // `a[3] = 9` alarga el arreglo con huecos.
    let fuente = r#"
funcion main() {
    variable a = [1, 2]
    escribir("oob=" + a[5])
    variable b = []
    b[3] = 9
    escribir("huecos=" + b[0] + "," + b[3] + " len=" + longitud(b))
    escribir("bien=" + a[1])
}
main()
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        let limpio = salida.replace("\r\n", "\n");
        assert_eq!(limpio.trim(), "oob=0\nhuecos=0,9 len=4\nbien=2");
    }
}

#[test]
fn payload_de_resultado_anotado() {
    // `funcion f() -> Resultado<Texto, Texto>`: el payload de `Ok`/`Error` se
    // enlaza con esos tipos (el preludio asume Entero/Texto).
    let fuente = r#"
funcion buscar(n) -> Resultado<Texto, Texto> {
    si (n > 0) {
        retornar Ok("encontrado")
    }
    retornar Error("no está")
}
variable r = buscar(1)
coincidir (r) {
    caso Ok(v) -> {
        escribir("ok: " + v)
    }
    caso Error(m) -> {
        escribir("error: " + m)
    }
}
coincidir (buscar(0)) {
    caso Ok(v) -> {
        escribir("ok: " + v)
    }
    caso Error(m) -> {
        escribir("error: " + m)
    }
}
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida.trim(), "ok: encontrado\nerror: no está");
    }
}

#[test]
fn metodo_booleano_por_despacho_dinamico() {
    // `unificar_retorno` trataba `Booleano` como `Entero`: un método booleano
    // llamado a través de un campo sin tipo estático se imprimía `1`.
    let fuente = r#"
rasgo Chequeo {
    funcion esta_bien() -> Booleano
}
clase Bien {
    constructor() {}
}
implementa Chequeo para Bien {
    funcion esta_bien() -> Booleano {
        retornar verdadero
    }
}
clase Mal {
    constructor() {}
}
implementa Chequeo para Mal {
    funcion esta_bien() -> Booleano {
        retornar falso
    }
}
clase Caja {
    chequeo
    constructor(c) {
        este.chequeo = c
    }
}
escribir(nuevo Caja(nuevo Bien()).chequeo.esta_bien())
escribir(nuevo Caja(nuevo Mal()).chequeo.esta_bien())
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida.trim(), "verdadero\nfalso");
    }
}

#[test]
fn derive_igual_compara_campos() {
    // `@derive(Igual)`: `==` compara campo por campo (antes comparaba punteros).
    let fuente = r#"
@derive(Igual)
clase Punto {
    x
    y
    constructor(a, b) {
        este.x = a
        este.y = b
    }
}
escribir(nuevo Punto(1, 2) == nuevo Punto(1, 2))
escribir(nuevo Punto(1, 2) == nuevo Punto(1, 3))
escribir(nuevo Punto(1, 2) != nuevo Punto(1, 3))
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida.trim(), "verdadero\nfalso\nverdadero");
    }
}

#[test]
fn clase_generica_que_crea_otra_instanciacion() {
    // El cuerpo de un método especializado puede instanciar el genérico con
    // otros tipos (`intercambiar` devuelve `Par<Texto, Entero>`): la
    // monomorfización recorre esos cuerpos hasta el punto fijo.
    let fuente = r#"
clase Par<A, B> {
    primero
    segundo
    constructor(a: A, b: B) {
        este.primero = a
        este.segundo = b
    }
    funcion obtener_primero() -> A {
        retornar este.primero
    }
    funcion intercambiar() -> Par {
        retornar nuevo Par(este.segundo, este.primero)
    }
}
variable par = nuevo Par(1, "uno")
variable cambiado = par.intercambiar()
escribir(cambiado.obtener_primero())
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida.trim(), "uno");
    }
}

#[test]
fn generico_especializado_conserva_el_tipo_del_valor() {
    // La misma clase genérica usada con tipos distintos: cada especialización
    // lleva el tipo concreto del campo, del parámetro y del `-> T`. Antes el
    // `constructor(a: T)` y el `-> T` del `Caja<T>` genérico marcaban como
    // «dinámicos» los de `Caja_Texto`/`Caja_Booleano` (IR inválido: i64 pasado
    // donde va `ptr`) y `obtener()` se imprimía por bits (`1` vs `verdadero`).
    let fuente = r#"
clase Caja<T> {
    contenido
    constructor(valor: T) {
        este.contenido = valor
    }
    funcion obtener() -> T {
        retornar este.contenido
    }
}
variable b = nuevo Caja(verdadero)
variable t = nuevo Caja("hola")
escribir("b: " + b.obtener())
escribir("t: " + t.obtener())
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida.trim(), "b: verdadero\nt: hola");
    }
}

#[test]
fn derive_mostrar_formatea_la_clase() {
    // `@derive(Mostrar)`: `escribir(obj)` y la concatenación dan
    // `Clase { campo: valor, … }`, como la VM (antes salía la dirección).
    let fuente = r#"
@derive(Mostrar)
clase Punto {
    x
    y: Decimal
    constructor(a, b) {
        este.x = a
        este.y = b
    }
}
variable p = nuevo Punto(1, 2.5)
escribir(p)
escribir("p = " + p)
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(
            salida.trim(),
            "Punto { x: 1, y: 2.5 }\np = Punto { x: 1, y: 2.5 }"
        );
    }
}

#[test]
fn indexar_un_texto() {
    // `s[i]` da un texto de un carácter (nulo si se pasa), como la VM.
    let fuente = r#"
variable s = "hola"
escribir(s[0])
escribir(s[3])
escribir(s[9])
escribir(s[0] == "h")
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(
            salida.trim(),
            "h
a
nulo
verdadero"
        );
    }
}

#[test]
fn builtins_de_entrada_y_de_introspeccion() {
    // `leer()` al final de la entrada devuelve nulo (y concatena como "nulo"),
    // `unir_elementos` une por el tag de cada casilla y `tipo` pregunta al tag
    // del runtime cuando el tipo estático no alcanza (`arr[i]` de un anidado).
    let fuente = r#"
variable a = [1, 2, 3]
escribir(unir_elementos(a, "-"))
escribir(tipo(a))
escribir(tipo(a[0]))
escribir(tipo("x"))
escribir(tipo(verdadero))
variable anidado = [[1, 2], [3], 5]
variable i = 0
mientras (i < longitud(anidado)) {
    escribir(tipo(anidado[i]))
    i = i + 1
}
variable linea = leer()
escribir("leido: " + linea)
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(
            salida.trim(),
            "1-2-3\narreglo\nentero\ntexto\nbooleano\narreglo\narreglo\nentero\nleido: nulo"
        );
    }
}

#[test]
fn mapas_con_valores_de_texto() {
    // La casilla del mapa guarda un i64 con su tag: `escribir(m[clave])` usa el
    // tag y muestra el texto (antes convertía con `a_entero` y daba 0).
    let fuente = r#"
variable p = {"nombre": "Ana", "edad": 25}
escribir(p["nombre"])
escribir(p["edad"])
variable m = {}
m["ciudad"] = "Lima"
escribir(m["ciudad"])
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida.trim(), "Ana\n25\nLima");
    }
}

#[test]
fn campos_tipados_por_el_constructor() {
    // Un campo que el constructor llena desde un parámetro toma el tipo del
    // parámetro (antes quedaba `Entero` y el texto se imprimía `0`).
    let fuente = r#"
clase Nodo {
    clave
    valor
    constructor(c, v) {
        este.clave = c
        este.valor = v
    }
}
variable n = nuevo Nodo("a", "b")
escribir(n.clave + "-" + n.valor)
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida.trim(), "a-b");
    }
}

#[test]
fn arreglo_que_arranca_vacio_y_se_llena_de_textos() {
    // El literal `[]` no dice el tipo de las casillas: lo marca el `empujar` de
    // un texto (y su `tipo` en el runtime, para imprimirlo).
    let fuente = r#"
variable nombres = []
nombres.empujar("Ana")
nombres.empujar("Luis")
escribir(nombres)
escribir(nombres[1])
escribir("primero: " + nombres[0])
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida.trim(), "[Ana,Luis]\nLuis\nprimero: Ana");
    }
}

#[test]
fn resultado_y_opcion_se_imprimen_como_la_vm() {
    let fuente = r#"
funcion f() {
    retornar Ok(1)
}
funcion g() {
    retornar Algo("x")
}
variable r = f()
variable o = g()
escribir(r)
escribir("r: " + r)
escribir(o)
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida.trim(), "<Resultado>\nr: <Resultado>\n<Opcion>");
    }
}

#[test]
fn booleanos_como_la_vm() {
    // `Booleano` se imprime `verdadero`/`falso` (y al concatenar), no 1/0.
    let fuente = r#"
variable activo = verdadero
variable negativo = 1 > 2
escribir(activo)
escribir(negativo)
escribir("es: " + activo)
escribir(activo == verdadero)
funcion es_par(n) -> Booleano {
    retornar n % 2 == 0
}
escribir(es_par(4))
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(
            salida.trim(),
            "verdadero\nfalso\nes: verdadero\nverdadero\nverdadero"
        );
    }
}

#[test]
fn campos_de_receptor_sin_tipo_estatico() {
    // `nodo.siguiente` sobre una variable sin anotar: el offset del campo sale
    // del tag de la clase (cada clase ubica sus campos distinto).
    let fuente = r#"
clase Nodo {
    variable nombre: Texto
    siguiente
    constructor(n: Texto, s) {
        este.nombre = n
        este.siguiente = s
    }
}

funcion largo(mut nodo) {
    variable n = 0
    mientras (nodo != nulo) {
        n = n + 1
        nodo = nodo.siguiente
    }
    retornar n
}

variable c = nuevo Nodo("c", nulo)
variable b = nuevo Nodo("b", c)
variable a = nuevo Nodo("a", b)
escribir(largo(a))
escribir(a.siguiente.nombre)
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida.trim(), "3\nb");
    }
}

#[test]
fn escribe_en_el_indice_y_crece_al_final() {
    // `arr[i] = v` escribe en `i` (antes escribía en 0) y `arr[longitud(arr)] = v`
    // crece, como en la VM.
    let fuente = r#"
variable a = [0, 0, 0]
a[1] = 7
escribir(a)
variable b = []
b[longitud(b)] = 5
b[longitud(b)] = 6
escribir(b)
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida.trim(), "[0,7,0]\n[5,6]");
    }
}

#[test]
fn llamada_a_metodo_como_sentencia() {
    // `p.metodo(x)` como sentencia llega del parser como la función "p.metodo".
    let fuente = r#"
clase Caja {
    variable n: Entero
    constructor() {
        este.n = 0
    }
    funcion sumar(x) {
        este.n = este.n + x
    }
}
variable c = nuevo Caja()
c.sumar(2)
c.sumar(3)
escribir(c.n)
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida.trim(), "5");
    }
}

#[test]
fn texto_mas_arreglo_usa_la_repr() {
    // Concatenar un arreglo con Texto da `[1,2,3]`, igual que `escribir(arreglo)`
    // y que la VM (antes salía la dirección).
    let fuente = r#"
variable a = [1, 2, 3]
escribir("a = " + a)
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida.trim(), "a = [1,2,3]");
    }
}

#[test]
fn constructos_no_soportados_fallan_con_mensaje() {
    // Lo que la ruta nativa todavía no baja devuelve error, nunca IR que miente.
    for (fuente, esperado) in [
        (
            "variable e, r = canal()
escribir(e)
",
            "no está soportado",
        ),
        (
            "funcion doble(x) { retornar x * 2 }
funcion main() {
    variable g = doble
    escribir(g)
}
main()
",
            "no está soportado",
        ),
    ] {
        let err = forja::compilar_a_llvm(fuente).expect_err("debía fallar");
        let texto = format!("{err:?}");
        assert!(
            texto.contains(esperado),
            "se esperaba `{esperado}` en: {}",
            &texto[..texto.len().min(300)]
        );
    }
}

#[test]
fn resultado_y_operador_try() {
    let fuente = r#"
funcion dividir(a: Entero, b: Entero) -> Resultado<Entero, Texto> {
    si (b == 0) { retornar Error("division por cero") }
    retornar Ok(a / b)
}
funcion calcular(x: Entero) -> Resultado<Entero, Texto> {
    variable r = dividir(100, x)?
    retornar Ok(r + 1)
}
variable bueno = calcular(4)
coincidir (bueno) {
    caso Ok(n) { escribir("ok: " + a_texto(n)) }
    caso Error(e) { escribir("error: " + e) }
}
variable malo = calcular(0)
coincidir (malo) {
    caso Ok(n) { escribir("ok: " + a_texto(n)) }
    caso Error(e) { escribir("error: " + e) }
}
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(
            salida,
            "ok: 26
error: division por cero
"
        );
    }
}

#[test]
fn enums_con_payload_de_texto() {
    let fuente = r#"
tipo Forma = Circulo(Entero) | Etiqueta(Texto)
funcion describir(f: Forma) -> Texto {
    coincidir (f) {
        caso Circulo(r) { retornar "circulo de " + a_texto(r) }
        caso Etiqueta(e) { retornar "etiqueta: " + e }
    }
}
escribir(describir(Etiqueta("hola")))
escribir(describir(Circulo(3)))
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(
            salida,
            "etiqueta: hola
circulo de 3
"
        );
    }
}

#[test]
fn exacto_decimal_de_precision_arbitraria() {
    // Misma semantica que la VM: coeficiente i128 + escala, con el formato
    // `1.50` (punto decimal, sin recortar ceros).
    let fuente = r#"
variable p: Exacto = 1999e-2
escribir(p)
variable t: Exacto = p * 3
escribir(t)
variable pi: Exacto = 314159265358979323846e-20
escribir(pi)
variable r: Exacto = 1 - 0.9
escribir(r)
variable cien: Exacto = 1000
variable frac: Exacto = 456
escribir(frac / cien)
// split + índice de arreglo de textos (lo usa std/matematica)
variable partes = "123.456".dividir(".")
escribir(partes[0])
escribir(partes[1])
escribir(a_numero(partes[0]))
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(
            salida,
            "19.99
59.97
3.14159265358979323846
0.1
0.456
123
456
123
"
        );
    }
}

#[test]
fn resto_y_logicos_de_exacto_en_nativo() {
    // `%` sobre Exacto devolvía error en la ruta LLVM (el programa caía a
    // bytecode, donde el resto se desazucaraba con división real y daba 0).
    // La VM trata cualquier Exacto (aunque sea 0.0) como verdadero: el
    // lowering nativo devuelve `verdadero` para `y`/`o` sobre Exacto.
    let fuente = r#"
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
escribir(a y medio)
escribir(cero o medio)
escribir(cero y medio)
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(
            salida,
            "1.0\n1.5\n-1.5\n3.0\n0.0\nverdadero\nverdadero\nverdadero\n"
        );
    }
}

#[test]
fn reservar_capacidad_de_arreglo() {
    let fuente = r#"
variable v = []
reservar(v, 100)
variable j = 0
mientras (j < 100) { empujar(v, j)
 j = j + 1 }
escribir(longitud(v))
escribir(v[99])
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(
            salida,
            "100
99
"
        );
    }
}

#[test]
fn imprimir_agregados_y_repetir_arreglo() {
    let fuente = r#"
variable a = [1, 2, 3]
escribir(a)
variable textos = ["uno", "dos"]
escribir(textos)
variable m = {}
m[7] = 70
m["k"] = 3
escribir(m)
variable r = repetir_arreglo(9, 5)
escribir(r)
escribir(longitud(r))
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(
            salida,
            "[1,2,3]
[uno,dos]
{\"7\":70,\"k\":3}
[9,9,9,9,9]
5
"
        );
    }
}

#[test]
fn closures_con_captura() {
    let fuente = r#"
variable base = 100
variable sumar_base = func(n) { retornar n + base }
variable doble = func(n) { retornar n * 2 }
escribir(doble(21))
escribir(sumar_base(5))
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(
            salida,
            "42
105
"
        );
    }
}

#[test]
fn mapas_con_clave_entera_y_texto() {
    let fuente = r#"
variable m = {}
m[1] = 10
m[2] = 32
m["nombre"] = 7
escribir(m[1] + m[2] + m["nombre"])
escribir(longitud(m))
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(
            salida,
            "49
3
"
        );
    }
}

#[test]
fn enums_y_coincidir() {
    let fuente = r#"
tipo Forma = Circulo(Entero) | Rectangulo(Entero, Entero)
funcion area(f: Forma) -> Entero {
    coincidir (f) {
        caso Circulo(r) {
            retornar 3 * r * r
        }
        caso Rectangulo(a, b) {
            retornar a * b
        }
    }
}
escribir(area(Circulo(2)))
escribir(area(Rectangulo(3, 4)))
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(
            salida,
            "12
12
"
        );
    }
}

#[test]
fn hilos_y_canales() {
    let fuente = r#"
funcion cuadrado(n: Entero) -> Entero {
    retornar n * n
}
variable emisor, receptor = canal()
variable k = 0
mientras (k < 3) {
    hilo { emisor.enviar(cuadrado(k + 10)) }
    k = k + 1
}
variable total = 0
variable i = 0
mientras (i < 3) {
    total = total + receptor.recibir()
    i = i + 1
}
escribir(total)
"#;
    // 100 + 121 + 144
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida.trim(), "365");
    }
}

#[test]
fn el_lowering_vive_en_el_backend_y_no_hay_legacy() {
    let raiz = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    assert!(
        raiz.join("src/backend_llvm/lowering.rs").exists(),
        "el lowering debe vivir en src/backend_llvm/lowering.rs"
    );
    assert!(
        !raiz.join("src/backend_llvm/legacy.rs").exists(),
        "el backend legacy fue eliminado: sus capacidades están migradas"
    );
    assert!(
        !raiz.join("src/compiler_llvm.rs").exists(),
        "src/compiler_llvm.rs no debe existir"
    );
}

#[test]
fn postcondiciones_abortan_con_el_mensaje_de_la_vm() {
    // `asegura` se verificaba sólo en la VM: la ruta nativa ignoraba el contrato
    // y seguía (handoff5 §2, shortcut `sentencias.rs:588`).
    let fuente = r#"
funcion doble(x: Entero) -> Entero
    asegura resultado == x * 3, "tiene que ser el triple"
{
    retornar x * 2
}
escribir("antes")
escribir(doble(5))
escribir("no se llega")
"#;
    if let Some((codigo, salida)) = ejecutar_nativo_con_codigo(fuente) {
        assert!(
            salida.contains("Error en ejecución: contrato violado: postcondición no se cumple: tiene que ser el triple"),
            "salida inesperada: {salida}"
        );
        assert!(!salida.contains("no se llega"), "siguió tras el contrato");
        assert_ne!(codigo, 0, "debería abortar");
    }
}

#[test]
fn postcondiciones_con_anterior_y_resultado() {
    // `anterior(expr)` se captura al entrar; `resultado` es el valor devuelto.
    // Los tres contratos se cumplen, así que el programa termina bien.
    let fuente = r#"
funcion duplicar(x: Entero) -> Entero
    requiere x > 0
    asegura resultado == anterior(x) * 2
{
    retornar x * 2
}
funcion raiz(n: Entero) -> Entero
    asegura resultado >= 0
    asegura resultado * resultado <= n
    asegura (resultado + 1) * (resultado + 1) > n
{
    variable i = 0
    mientras (i * i <= n) {
        i = i + 1
    }
    retornar i - 1
}
escribir(duplicar(7))
escribir(raiz(25))
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida.trim().replace("\r\n", "\n"), "14\n5");
    }
}

#[test]
fn postcondicion_de_metodo_usa_anterior_del_campo() {
    let fuente = r#"
clase Contador {
    variable
    valor: Entero

    constructor() {
        este.valor = 0
    }

    funcion incrementar()
        asegura este.valor == anterior(este.valor) + 1
    {
        este.valor = este.valor + 1
    }
}
variable c = nuevo Contador()
c.incrementar()
c.incrementar()
escribir(c.valor)
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida.trim().replace("\r\n", "\n"), "2");
    }
}

#[test]
fn postcondicion_de_metodo_que_falla_aborta() {
    let fuente = r#"
clase Caja {
    variable
    n: Entero

    constructor(n: Entero) {
        este.n = n
    }

    funcion romper()
        asegura este.n == 99, "el campo tiene que quedar en 99"
    {
        este.n = este.n + 1
    }
}
variable c = nuevo Caja(1)
c.romper()
escribir("no se llega")
"#;
    if let Some((codigo, salida)) = ejecutar_nativo_con_codigo(fuente) {
        assert!(
            salida.contains("postcondición no se cumple: el campo tiene que quedar en 99"),
            "salida inesperada: {salida}"
        );
        assert!(!salida.contains("no se llega"), "siguió tras el contrato");
        assert_ne!(codigo, 0, "debería abortar");
    }
}

#[test]
fn closure_que_devuelve_texto_se_llama_por_su_firma() {
    // Antes la llamada asumía `i64(i64, …)`: una closure que devuelve texto
    // salía por bits y se imprimía un número (handoff5 §2, shortcut 1108).
    let fuente = r#"
funcion main() {
    variable f = func(n: Entero) { retornar "n=" + n }
    escribir(f(7))
    variable g = func(a: Entero, b: Entero) { retornar a * b }
    escribir(g(3, 4))
    variable h = func(x: Texto) { retornar x + "!" }
    escribir(h("hola"))
}
main()
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida.trim().replace("\r\n", "\n"), "n=7\n12\nhola!");
    }
}

#[test]
fn llamada_indirecta_usa_la_firma_de_la_funcion() {
    // `variable op = restar` + `op(9, 4)`: antes se asumía i64(i64, …) y el
    // retorno se tomaba como entero aunque devolviera texto (handoff5 §2, 1134).
    let fuente = r#"
funcion restar(a: Entero, b: Entero) -> Entero {
    retornar a - b
}
funcion nombrar(x: Texto) -> Texto {
    retornar "Hola " + x
}
funcion main() {
    variable op = restar
    escribir(op(9, 4))
    variable saludo = nombrar
    escribir(saludo("Ana"))
}
main()
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida.trim().replace("\r\n", "\n"), "5\nHola Ana");
    }
}

#[test]
fn nulo_vs_cero_en_texto_queda_documentado() {
    // handoff5 §1.4. Lo que **sí** anda: un `Texto` nulo concatena "nulo"
    // (igual que la VM). Lo que no: `variable n = nulo` sin anotación se tipa
    // `Entero`, así que la casilla es el 0 y se imprime "0" donde la VM dice
    // "nulo". Es el mismo agujero que `nulo`/`0` (handoff4 §3.1): se cierra
    // cuando haya valores con tag. Si esto empieza a fallar, es que se arregló:
    // actualizar también el `shortcut:` y este comentario.
    let fuente = r#"
funcion main() {
    variable t: Texto
    variable n = nulo
    escribir("x" + n)
    escribir(t + "y")
    escribir("a" + t)
}
main()
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida.trim().replace("\r\n", "\n"), "x0\nnuloy\nanulo");
    }
}

#[test]
fn etiquetas_depuracion_no_aborta_en_un_programa_normal() {
    // `FORJA_DEBUG_TAGS=1` (handoff5 §1.5) aborta si al registro de objetos
    // entra algo que no sea texto o arreglo. Un programa con textos, arreglos y
    // escalares mezclados tiene que correr igual: los escalares no se registran.
    let fuente = r#"
funcion main() {
    variable nombres = ["ana", "beto"]
    variable i = 0
    mientras (i < longitud(nombres)) {
        escribir(nombres[i] + " " + i)
        i = i + 1
    }
    variable frase = "hola" + 2.5
    escribir(frase)
    escribir(longitud(frase))
}
main()
"#;
    if !hay_clang() {
        return;
    }
    let directorio: PathBuf = std::env::temp_dir().join(format!(
        "forja_llvm_dbg_{}_{}",
        std::process::id(),
        sufijo_unico()
    ));
    std::fs::create_dir_all(&directorio).expect("dir temporal");
    let ll = directorio.join("main.ll");
    let rt = ruta_runtime(&directorio);
    let exe = directorio.join(if cfg!(windows) { "main.exe" } else { "main" });
    std::fs::write(&ll, ir(fuente)).expect("escribir .ll");
    std::fs::write(&rt, forja::backend_llvm::RUNTIME_C).expect("escribir runtime");
    let compilado = Command::new("clang")
        .args(["-O1", "-w"])
        .args(LINK_RUNTIME)
        .arg("-o")
        .arg(&exe)
        .arg(&ll)
        .arg(&rt)
        .output()
        .expect("clang");
    assert!(
        compilado.status.success(),
        "clang falló:\n{}",
        String::from_utf8_lossy(&compilado.stderr)
    );
    let corrida = Command::new(&exe)
        .env("FORJA_DEBUG_TAGS", "1")
        .output()
        .expect("ejecutar");
    let _ = std::fs::remove_dir_all(&directorio);
    let salida = String::from_utf8_lossy(&corrida.stdout).replace("\r\n", "\n");
    assert_eq!(corrida.status.code(), Some(0), "abortó: {salida}");
    assert!(
        !salida.contains("FORJA_DEBUG_TAGS"),
        "el chequeo se disparó: {salida}"
    );
    assert!(salida.starts_with("ana 0"), "salida inesperada: {salida}");
}

#[test]
fn retorno_con_nulo_en_una_rama_no_declara_void() {
    // `retornar nulo` en una rama dejaba el `define` en `void` mientras el
    // cuerpo devolvía un valor (`i64`/`ptr`), y clang rechazaba el módulo
    // (`193_json_basico`, `165_numeros_complejos`, `166_matrices`).
    let fuente = r#"
funcion f(cond) {
    si (cond) { retornar nulo }
    retornar "hola"
}
escribir("v=" + f(falso))
"#;
    let ir = ir(fuente);
    assert!(
        !ir.contains("define void @f("),
        "f quedó `void` con ramas que devuelven valor:\n{ir}"
    );
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida.trim(), "v=hola");
    }
}

#[test]
fn global_que_arranca_en_nulo_se_tipa_por_la_asignacion() {
    // `variable g = nulo` seguido de `g = nuevo C()` dentro de una función: el
    // global era `i64` y el `store` de un puntero no compilaba (`171_singleton`).
    let fuente = r#"
clase C {
    x
    constructor() { este.x = 7 }
    funcion v() -> Entero { retornar este.x }
}
variable g = nulo
funcion usar() {
    si (g == nulo) { g = nuevo C() }
}
usar()
escribir(g.v())
"#;
    let ir = ir(fuente);
    assert!(
        ir.contains("@g_g = internal global ptr null"),
        "el global @g_g no se tipó como puntero:\n{ir}"
    );
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida.trim(), "7");
    }
}

#[test]
fn slots_locales_con_el_mismo_nombre_no_colisionan() {
    // Dos `variable _ = …` en bloques distintos compartían etiqueta y el
    // módulo definía `%_.N` dos veces (`201_login_gui`).
    let fuente = r#"
funcion dame() { retornar 1 }
funcion main() {
    si (verdadero) { variable _ = dame() }
    si (falso) { variable _ = dame() }
    escribir("fin")
}
main()
"#;
    let ir = ir(fuente);
    let mut vistos = std::collections::HashSet::new();
    for l in ir.lines() {
        let t = l.trim();
        if let Some(resto) = t.strip_prefix('%') {
            if let Some(nombre) = resto.split_whitespace().next() {
                if t.contains("= alloca") && !vistos.insert(nombre.to_string()) {
                    panic!("slot `%{nombre}` definido dos veces:\n{ir}");
                }
            }
        }
    }
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida.trim(), "fin");
    }
}

#[test]
fn coincidir_enum_que_llego_por_una_casilla_sin_tipo() {
    // El enum viaja por un parámetro sin anotar (casilla `Entero`): `coincidir`
    // lo reconoce por las variantes de los brazos (`111_match_enum`).
    let fuente = r#"
tipo Direccion = Norte | Sur
funcion describir(d) -> Texto {
    coincidir (d) {
        caso Norte -> { retornar "norte" }
        caso Sur -> { retornar "sur" }
    }
}
variable d = Norte
escribir(describir(d))
d = Sur
escribir(describir(d))
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida.trim(), "norte\nsur");
    }
}

#[test]
fn coincidir_entero_con_patrones_literales() {
    // `coincidir` sobre un entero (no un `tipo`): `caso 0`, `caso x` y `_`
    // (`600_match_completo`).
    let fuente = r#"
funcion par(n) -> Booleano {
    coincidir (n % 2) {
        caso 0 -> { retornar verdadero }
        caso _ -> { retornar falso }
    }
}
escribir(par(4))
escribir(par(5))
variable x = 0
coincidir (42) {
    caso v -> { x = v }
}
escribir(x)
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida.trim(), "verdadero\nfalso\n42");
    }
}

#[test]
fn unir_de_un_hilo_en_una_casilla_sin_tipo() {
    // `variable h = hilo { … }` guarda el handle como `Entero`; `.unir()` lo
    // espera y devuelve lo que el cuerpo retornó. Y `unir()` sobre algo que no
    // es un hilo devuelve el valor tal cual (la VM no tiene concurrencia real).
    let fuente = r#"
variable h = hilo {
    variable suma = 0
    variable i = 1
    mientras (i <= 5) {
        suma = suma + i
        i = i + 1
    }
    retornar suma
}
escribir(h.unir())
funcion suma(a: Entero, b: Entero) -> Entero { retornar a + b }
escribir(suma(10, 20).unir())
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida.trim(), "15\n30");
    }
}

#[test]
fn canal_sin_tipo_estatico_envia_y_recibe_los_bits() {
    // `variable c = canal()` en una variable sin anotar: un texto enviado
    // llegaba como `a_entero(texto)` (0). Ahora viajan los bits del puntero.
    let fuente = r#"
variable c = canal()
variable h = hilo {
    c.enviar("hola")
    retornar 0
}
h.unir()
escribir(c.recibir())
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida.trim(), "hola");
    }
}

#[test]
fn identificadores_con_acento_bajan_a_nativo() {
    // Los símbolos del IR sólo admiten ASCII: un identificador con acento
    // salía como `%año.0 = alloca i64` y clang rechazaba el `.ll`.
    let fuente = r#"
variable año = 2026
funcion saludar_a_peña(nombre: Texto) -> Texto {
    retornar "Hola, " + nombre
}
funcion main() {
    escribir("Año: " + a_texto(año))
    escribir(saludar_a_peña("ñandú"))
}
main()
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida, "Año: 2026\nHola, ñandú\n");
    }
}

#[test]
fn division_exacta_en_nativo_como_la_vm() {
    // La división nativa dejaba escala 20 fija y truncaba: `10.0 / 4.0` daba
    // `2.50000000000000000000` en vez de `2.5`. Ahora redondea mitad afuera y
    // recorta ceros hasta la escala del mayor, como la VM.
    let fuente = r#"
variable diez: Exacto = 10.0
variable cuatro: Exacto = 4.0
escribir(diez / cuatro)
variable dos: Exacto = 2.0
variable tres: Exacto = 3.0
escribir(dos / tres)
variable cero: Exacto = 0.0
escribir(diez % cero)
escribir((diez % cero) == 0.0)
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida, "2.5\n0.66666666666666666667\nnulo\nfalso\n");
    }
}

#[test]
fn longitud_y_cortes_de_texto_por_caracter() {
    // Los helpers nativos contaban bytes: `longitud("ñandú")` daba 6 en vez de
    // 5 y los índices de `s[i]` partían la letra. La VM cuenta caracteres.
    let fuente = r#"
variable a = "ñandú"
escribir(longitud(a))
variable b = "😀"
escribir(longitud(b))
escribir(a[1])
escribir(subcadena(a, 1, 3))
escribir(indice_de(a, "ú"))
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida, "5\n1\na\nand\n4\n");
    }
}

#[test]
fn cuando_corre_una_vez_si_la_condicion_es_verdadera() {
    // `cuando` no estaba soportado en la ruta nativa (error). La VM lo ejecuta
    // una sola vez, en la declaración, y las mutaciones del bloque se ven
    // después; con la condición falsa no hace nada.
    let fuente = r#"
variable x = 5
cuando (x > 0) {
    escribir("positivo")
    x = 7
}
escribir(x)
cuando (x < 0) {
    escribir("no debe salir")
}
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida, "positivo\n7\n");
    }
}

#[test]
fn esperar_con_decimal_duerme_segundos() {
    // La VM: entero = milisegundos, decimal = segundos. El lowering truncaba el
    // decimal a milisegundos, así que `esperar(0.3)` no esperaba nada.
    let fuente = r#"
variable t0 = _sistema_tiempo_ms()
esperar(0.3)
variable t1 = _sistema_tiempo_ms()
escribir(a_texto(t1 - t0 >= 200))
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida, "verdadero\n");
    }
}

// ── `_json_stringificar` (`std/json`) y `std/csv` ──────────────────────────

/// Salida de la VM canónica con el mismo formato que [`ejecutar_nativo`] (una
/// línea por `escribir`, con su `\n` final).
fn salida_vm(fuente: &str) -> String {
    let lineas = forja::ejecutar_vm(fuente).expect("VM");
    let mut salida = lineas.join("\n");
    if !salida.is_empty() {
        salida.push('\n');
    }
    salida
}

/// `forja aot` y `forja ejecutar` tienen que imprimir exactamente lo mismo.
fn assert_igual_que_la_vm(fuente: &str) {
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida, salida_vm(fuente), "nativo vs VM");
    }
}

#[test]
fn json_stringificar_emite_el_ir_de_la_nativa() {
    let ir = ir(r#"
variable res = _json_stringificar({"a": 1})
escribir(res[1])
"#);
    assert!(ir.contains("call ptr @forja_json_stringificar"), "{ir}");
}

#[test]
fn json_stringificar_igual_que_la_vm() {
    // Mismos casos que `json_stringificar_valor` de `forja-native`: enteros,
    // textos (con escape), booleanos, nulo, decimales, arreglos y mapas.
    let fuente = r#"
escribir(_json_stringificar(42)[1])
escribir(_json_stringificar("Hola \"mundo\"\n\tfin")[1])
escribir(_json_stringificar(verdadero)[1])
escribir(_json_stringificar(falso)[1])
escribir(_json_stringificar(nulo)[1])
escribir(_json_stringificar(1.5)[1])
escribir(_json_stringificar(["dos", "tres"])[1])
escribir(_json_stringificar([1, 2, 3])[1])
escribir(_json_stringificar({"solo": "texto"})[1])
escribir(_json_stringificar({"n": 7})[1])
"#;
    assert_igual_que_la_vm(fuente);
}

#[test]
fn csv_parsear_emite_el_ir_de_la_nativa() {
    let ir = ir(r#"
variable filas = _csv_parsear("a,b\nc,d\n")
escribir(longitud(filas))
"#);
    assert!(ir.contains("call ptr @forja_csv_parsear"), "{ir}");
}

#[test]
fn csv_parsear_igual_que_la_vm() {
    // `lines()` de Rust: sin la fila vacía del `\n` final, con el `\r`
    // recortado, y cada campo con `trim()`. Un texto vacío no da filas.
    let fuente = r#"
variable filas = _csv_parsear("nombre,edad\nana,30\nluis,25\n")
escribir(longitud(filas))
variable i = 0
mientras (i < longitud(filas)) {
    escribir(unir_elementos(filas[i], " | "))
    i = i + 1
}
variable crudas = _csv_parsear("a , b\r\n\nc")
escribir(longitud(crudas))
escribir(unir_elementos(crudas[0], "-"))
escribir(longitud(crudas[1]))
escribir(unir_elementos(crudas[2], "-"))
escribir(longitud(_csv_parsear("")))
"#;
    assert_igual_que_la_vm(fuente);
}

/// Fragmento de `ejemplos/stdlib/701_csv.fa`: la sección de `csv.parsear`.
/// El ejemplo entero, con cabeceras y generación, va en
/// [`csv_ejemplo_701_igual_que_la_vm`].
#[test]
fn csv_parsear_como_el_ejemplo_701() {
    let fuente = r#"
variable crudo = _csv_parsear("nombre,edad\nana,30\nluis,25\n")
escribir("Filas: " + longitud(crudo))
variable i = 0
mientras (i < longitud(crudo)) {
    escribir("  " + unir_elementos(crudo[i], " | "))
    i = i + 1
}
"#;
    assert_igual_que_la_vm(fuente);
}

#[test]
fn csv_cabeceras_y_generar_emiten_el_ir_de_las_nativas() {
    let ir = ir(r#"
variable filas = _csv_parsear_con_cabeceras("a,b\n1,2\n")
escribir(_csv_generar(filas))
escribir(_csv_generar_con_cabeceras(["a"], [["1"]]))
"#);
    assert!(
        ir.contains("call ptr @forja_csv_parsear_con_cabeceras"),
        "{ir}"
    );
    assert!(ir.contains("call ptr @forja_csv_generar("), "{ir}");
    assert!(
        ir.contains("call ptr @forja_csv_generar_con_cabeceras("),
        "{ir}"
    );
}

#[test]
fn csv_con_cabeceras_y_generar_igual_que_la_vm() {
    // Comillas dobles, comas, salto de línea dentro de un campo y acentos. El
    // nativo copia la VM al pie de la letra: no interpreta comillas (son texto
    // literal), así que `"ana,perez"` son dos campos y la fila partida en dos
    // líneas da dos filas. `_csv_generar*` tampoco entrecomilla al escribir.
    let fuente = r#"
variable crudo = "\"nombre\",ciudad\n\"ana,perez\",\"Buenos\nAires\"\njosé,Córdoba\r\n"
variable filas = _csv_parsear_con_cabeceras(crudo)
escribir("filas: " + a_texto(longitud(filas)))
variable i = 0
mientras (i < longitud(filas)) {
    variable pares = filas[i]
    variable linea = ""
    variable j = 0
    mientras (j < longitud(pares)) {
        linea = linea + pares[j][0] + "=" + pares[j][1] + " | "
        j = j + 1
    }
    escribir(linea)
    i = i + 1
}
escribir(_csv_generar([["a", "b c"], ["d", "e"], []]))
escribir(_csv_generar_con_cabeceras(["id", "nombre"], [["1", "Ana"], ["2", "José"]]))
escribir(_csv_generar_con_cabeceras("x,y", []))
escribir(_csv_generar([]))
"#;
    assert_igual_que_la_vm(fuente);
}

/// Criterio de aceptación de `std/csv`: el ejemplo 701 entero compila nativo
/// (nativo estricto, sin fallback) y su salida es la de la VM.
#[test]
fn csv_ejemplo_701_igual_que_la_vm() {
    assert_ejemplo_igual_que_la_vm("ejemplos/stdlib/701_csv.fa");
}

/// Mapa que `std/sesion` serializa en `_guardar_en_redis` (lo que usa
/// `ejemplos/stdlib/737_sesion.fa`). El orden de claves de un mapa no está
/// definido (la VM usa un `HashMap`), así que se comparan las claves presentes.
#[test]
fn json_stringificar_el_mapa_de_sesion() {
    let fuente = r#"
variable texto = _json_stringificar({
    "id": "abc",
    "datos": "x",
    "creada_ms": 10,
    "expira_ms": 20
})[1]
variable todo = verdadero
todo = todo && contiene(texto, "\"id\":\"abc\"")
todo = todo && contiene(texto, "\"datos\":\"x\"")
todo = todo && contiene(texto, "\"creada_ms\":10")
todo = todo && contiene(texto, "\"expira_ms\":20")
todo = todo && longitud(texto) > 40
si (todo) {
    escribir("ok")
} sino {
    escribir(texto)
}
"#;
    assert_igual_que_la_vm(fuente);
}

// ── `std/toml`, `std/xhb` y `std/compartido` ───────────────────────────────

const TOPE_BINARIO: std::time::Duration = std::time::Duration::from_secs(120);

/// Raíz del repo: donde viven `library/` (la stdlib) y `ejemplos/`.
fn raiz_repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Compila un fuente **con los `importar` resueltos** por la misma ruta que
/// `forja aot` (`compilar_a_llvm_desde` + clang + `runtime.c`) y devuelve el
/// ejecutable. `None` si no hay clang. No hay fallback a bytecode: si falta una
/// primitiva nativa, `compilar_a_llvm_desde` devuelve `Err` y el test falla, así
/// que un verde prueba que el programa bajó a nativo de verdad.
fn compilar_nativo_desde(fuente: &str, nombre: &str) -> Option<PathBuf> {
    if !hay_clang() {
        return None;
    }
    let directorio = std::env::temp_dir().join(format!(
        "forja_llvm_{nombre}_{}_{}",
        std::process::id(),
        sufijo_unico()
    ));
    std::fs::create_dir_all(&directorio).expect("dir temporal");
    let ll = directorio.join("main.ll");
    let rt = ruta_runtime(&directorio);
    let exe = directorio.join(if cfg!(windows) { "main.exe" } else { "main" });
    let ir = forja::compilar_a_llvm_desde(fuente, &raiz_repo())
        .unwrap_or_else(|e| panic!("LLVM ({nombre}): {e:?}"));
    std::fs::write(&ll, ir).expect("escribir .ll");
    std::fs::write(&rt, forja::backend_llvm::RUNTIME_C).expect("escribir runtime");
    let compilacion = Command::new("clang")
        .args(["-O1", "-w"])
        .args(LINK_RUNTIME)
        .arg("-o")
        .arg(&exe)
        .arg(&ll)
        .arg(&rt)
        .output()
        .expect("clang");
    assert!(
        compilacion.status.success(),
        "clang falló:\n{}{}",
        String::from_utf8_lossy(&compilacion.stdout),
        String::from_utf8_lossy(&compilacion.stderr)
    );
    Some(exe)
}

/// Corre un ejecutable con tope de tiempo y devuelve `(código, salida)`. La
/// salida va a un archivo (un pipe lleno colgaría al hijo) y se normaliza el
/// `\r\n` que agrega stdout en Windows, como [`ejecutar_nativo_con_codigo`].
fn correr_con_tope(exe: &std::path::Path, entorno: &[(&str, &str)]) -> (i32, String) {
    let registro = exe.with_extension("salida");
    let archivo = std::fs::File::create(&registro).expect("log de salida");
    let mut hijo = Command::new(exe)
        .envs(entorno.iter().copied())
        .stdout(std::process::Stdio::from(
            archivo.try_clone().expect("clonar log"),
        ))
        .stderr(std::process::Stdio::from(archivo))
        .spawn()
        .expect("ejecutar");
    let limite = std::time::Instant::now() + TOPE_BINARIO;
    let codigo = loop {
        match hijo.try_wait().expect("estado del hijo") {
            Some(estado) => break estado.code().unwrap_or(-1),
            None if std::time::Instant::now() >= limite => {
                let _ = hijo.kill();
                panic!("el binario no terminó en {TOPE_BINARIO:?}");
            }
            None => std::thread::sleep(std::time::Duration::from_millis(20)),
        }
    };
    let crudo = std::fs::read(&registro).expect("leer log de salida");
    (
        codigo,
        String::from_utf8_lossy(&crudo).replace("\r\n", "\n"),
    )
}

/// `forja aot` de un fuente: compila, corre (con tope) y limpia el temporal.
fn salida_nativa_desde(fuente: &str, nombre: &str) -> Option<String> {
    salida_nativa_con_entorno(fuente, nombre, &[])
}

/// Igual que [`salida_nativa_desde`] pero con variables de entorno para el
/// binario (y el mismo tope).
fn salida_nativa_con_entorno(
    fuente: &str,
    nombre: &str,
    entorno: &[(&str, &str)],
) -> Option<String> {
    let exe = compilar_nativo_desde(fuente, nombre)?;
    let (codigo, salida) = correr_con_tope(&exe, entorno);
    if let Some(directorio) = exe.parent() {
        let _ = std::fs::remove_dir_all(directorio);
    }
    assert_eq!(codigo, 0, "el binario salió con {codigo}: {salida}");
    Some(salida)
}

/// `forja ejecutar` (la VM) con el mismo formato que [`salida_nativa_desde`].
fn salida_vm_desde(fuente: &str) -> String {
    let lineas = forja::ejecutar_desde(fuente, &raiz_repo()).expect("VM");
    let mut salida = lineas.join("\n");
    if !salida.is_empty() {
        salida.push('\n');
    }
    salida
}

/// `forja aot` vs `forja ejecutar` de un ejemplo entero (imports incluidos).
fn assert_ejemplo_igual_que_la_vm(ruta: &str) {
    let fuente = std::fs::read_to_string(raiz_repo().join(ruta)).expect("leer ejemplo");
    let Some(nativo) = salida_nativa_desde(&fuente, "ejemplo") else {
        return;
    };
    assert_eq!(nativo, salida_vm_desde(&fuente), "{ruta}: nativo vs VM");
}

/// Fragmento del ejemplo XHB: parseo + serialización (ida y vuelta).
const XHB_FUENTE: &str = r#"
variable xml = "<?xml version=\"1.0\"?>\n<homebank v=\"1.3\" d=\"050204\">\n<properties title=\"Casa\" curr=\"1\"/>\n<cur key=\"1\" iso=\"ARS\" name=\"Peso\" symb=\"$\"/>\n<account key=\"1\" pos=\"1\" curr=\"1\" name=\"Caja\"/>\n<pay key=\"2\" name=\"Ana\"/>\n<cat key=\"3\" flags=\"1\" name=\"Comida\"/>\n<tag key=\"4\" name=\"hogar\"/>\n<ope date=\"737000\" amount=\"-12.5\" account=\"1\" wording=\"Compra\"/>\n</homebank>\n"
variable doc = _xhb_parsear(xml)
escribir("version = " + doc["versiones"]["file"])
escribir("fecha   = " + doc["versiones"]["date"])
escribir("titulo  = " + doc["properties"]["title"])
escribir("moneda  = " + doc["currencies"][0]["name"])
escribir("cuenta  = " + doc["accounts"][0]["name"])
escribir("pago    = " + doc["payees"][0]["name"])
escribir("cat     = " + doc["categories"][0]["name"])
escribir("tag     = " + doc["tags"][0]["name"])
escribir("concepto= " + doc["operations"][0]["wording"])
escribir("monto   = " + doc["operations"][0]["amount"])
variable vuelta = _xhb_serializar(doc)
escribir(vuelta)
escribir("ida y vuelta = " + a_texto(vuelta == xml))
"#;

#[test]
fn n28_nombres_repetidos_entre_modulos_se_resuelven_en_aot() {
    let fuente = r#"
importar "std/json"
importar "std/toml"
variable tj = "{\"a\": 1}"
variable tt = "nombre = \"forja\"\nversion = 3"
coincidir (json.parsear(tj)) {
    caso Ok(m) -> { escribir("json:" + a_texto(m["a"])) }
    caso Error(e) -> { escribir("json-error") }
}
coincidir (toml.parsear(tt)) {
    caso Ok(m) -> { escribir("toml:" + a_texto(m["nombre"]) + ":" + a_texto(m["version"])) }
    caso Error(e) -> { escribir("toml-error") }
}
"#;
    let Some(nativo) = salida_nativa_desde(fuente, "n28") else {
        return;
    };
    assert_eq!(nativo, salida_vm_desde(fuente));
}

#[test]
fn mapa_de_una_nativa_se_indexa_por_el_registro_de_tags() {
    // El payload de un `Ok` es un slot sin tipo: `datos["clave"]` (y un índice
    // anidado) se resuelve en el runtime por el registro de tags, como la VM.
    // Antes el slot se leía como `%ForjaArreglo` y un mapa reventaba al
    // desreferenciar; `tipo` y `longitud` también salen del registro.
    let fuente = r#"
funcion dame() {
    retornar Ok({"nombre": "forja", "arr": ["x", "y"], "sub": {"k": "v"}})
}
coincidir (dame()) {
    caso Ok(datos) -> {
        escribir("nombre = " + datos["nombre"])
        escribir("arr0   = " + datos["arr"][0])
        escribir("sub    = " + datos["sub"]["k"])
        escribir("long   = " + a_texto(longitud(datos)))
        escribir("tipo   = " + tipo(datos))
    }
    caso Error(e) -> escribir("error")
}
"#;
    if let Some(nativo) = salida_nativa_desde(fuente, "mapa_tag") {
        assert_eq!(nativo, salida_vm_desde(fuente));
    }
}

#[test]
fn toml_emite_el_ir_de_las_nativas() {
    let ir = ir(r#"
variable tabla = _toml_parsear("a = 1")
escribir(_toml_generar(tabla))
"#);
    assert!(ir.contains("call ptr @forja_toml_parsear"), "{ir}");
    assert!(ir.contains("call ptr @forja_toml_generar"), "{ir}");
}

#[test]
fn toml_parsear_y_generar_igual_que_la_vm() {
    // Tablas anidadas (`[autor]`), arreglos y el orden alfabético de claves que
    // usa `_toml_generar`.
    let fuente = r#"
variable tabla = _toml_parsear("nombre = \"forja\"\nversion = 3\ntags = [\"a\", \"b\"]\n[autor]\nnombre = \"ana\"\n")
escribir("nombre  = " + tabla["nombre"])
escribir("version = " + tabla["version"])
escribir("tag[1]  = " + tabla["tags"][1])
escribir("autor   = " + tabla["autor"]["nombre"])
escribir(_toml_generar({"nombre": "forja", "version": 4, "autor": {"nombre": "ana"}}))
"#;
    if let Some(nativo) = salida_nativa_desde(fuente, "toml") {
        assert_eq!(nativo, salida_vm_desde(fuente));
    }
}

#[test]
fn a6_escalares_en_mapas_y_arreglos_igual_que_la_vm() {
    // A6: la casilla de un mapa/arreglo guarda un tag (texto, nulo, booleano,
    // decimal) porque el i64 no lo dice. Antes, `verdadero` salía como 1 y
    // `1.5` como los bits del double.
    let fuente =
        "variable m = {\"b\": verdadero, \"d\": 1.5, \"n\": nulo, \"t\": \"x\", \"i\": 7}\n\
                  escribir(m)\n\
                  escribir(a_texto(m))\n\
                  variable a = [verdadero, 1.5, nulo, 3]\n\
                  escribir(a)\n\
                  escribir(a_texto(a))\n";
    let Some(nativo) = salida_nativa_desde(fuente, "a6") else {
        return;
    };
    let vm = salida_vm_desde(fuente);
    assert_eq!(nativo, vm, "nativo:\n{nativo}\nVM:\n{vm}");
}

#[test]
fn a6_funcion_sin_anotacion_conserva_el_nulo_del_parametro() {
    // `f(nulo)` pasaba `nulo` como 0 al parámetro sin tipo y el nativo imprimía
    // `0` donde la VM dice `nulo`. Ahora el argumento viaja con el centinela.
    let fuente = "funcion f(x) { retornar x }\nescribir(f(nulo))\n";
    let Some(nativo) = salida_nativa_desde(fuente, "a6_nulo") else {
        return;
    };
    assert_eq!(nativo.trim(), "nulo");
    assert_eq!(nativo, salida_vm_desde(fuente));
}

#[test]
fn a6_parametro_sin_tipo_conserva_booleano_y_decimal() {
    // Un parámetro sin tipo guarda el valor en una caja `{tag, bits}`: el i64
    // solo no distingue `verdadero` de 1 ni un decimal de sus bits.
    let fuente = "funcion f(x) { retornar x }\n\
                  funcion g(y) { escribir(y) }\n\
                  escribir(f(verdadero))\n\
                  escribir(f(1.5))\n\
                  escribir(f(nulo))\n\
                  escribir(tipo(f(1.5)))\n\
                  g(verdadero)\n\
                  g(1.5)\n\
                  variable m = {\"k\": f(2.5)}\n\
                  escribir(m)\n";
    let Some(nativo) = salida_nativa_desde(fuente, "a6_caja") else {
        return;
    };
    let vm = salida_vm_desde(fuente);
    assert_eq!(nativo, vm, "nativo:\n{nativo}\nVM:\n{vm}");
}

#[test]
fn a6_azucar_de_punto_y_struct_literal_igual_que_la_vm() {
    // `mapa.campo` (azúcar de `mapa["campo"]`) y `nuevo Clase { campo: valor }`
    // (el parser lo entrega como un mapa): 721_azucar_sintactica.
    let fuente = "clase Persona {\n\
                      nombre\n\
                      edad\n\
                  }\n\
                  variable config = {\"host\": \"localhost\", \"puerto\": 8080}\n\
                  escribir(config.host + \":\" + config.puerto)\n\
                  variable p = nuevo Persona { nombre: \"Ana\", edad: 25 }\n\
                  escribir(p.nombre + \" (\" + p.edad + \")\")\n";
    let Some(nativo) = salida_nativa_desde(fuente, "a6_azucar") else {
        return;
    };
    let vm = salida_vm_desde(fuente);
    assert_eq!(nativo, vm, "nativo:\n{nativo}\nVM:\n{vm}");
}

#[test]
fn a6_retorno_de_nulo_compara_y_concatena_igual_que_la_vm() {
    // `retornar nulo` en una función con puntero devuelve `null` (no el texto
    // "nulo"): `f() == nulo` era falso en nativo. Imprimir y concatenar siguen
    // dando "nulo", como la VM.
    let fuente = "funcion f() -> Texto { retornar nulo }\n\
                  escribir(a_texto(f() == nulo))\n\
                  escribir(\"[\" + f() + \"]\")\n\
                  escribir(a_texto(longitud(nulo)))\n";
    let Some(nativo) = salida_nativa_desde(fuente, "a6_nulo_ret") else {
        return;
    };
    let vm = salida_vm_desde(fuente);
    assert_eq!(nativo, vm, "nativo:\n{nativo}\nVM:\n{vm}");
}

#[test]
fn a6_plantillas_comparan_texto_dinamico_igual_que_la_vm() {
    // `variable tipo = nodo["tipo"]` (casilla sin tipo) + `tipo == "texto"`:
    // antes la comparación se plegaba a una constante falsa y el motor de
    // plantillas rendía vacío (708).
    let fuente = "importar \"std/plantillas\"\n\
                  escribir(plantillas.interpolar(\"hola {{nombre}}\", {\"nombre\": \"Ana\"}))\n\
                  escribir(plantillas.interpolar(\"{% si activo %}si{% sino %}no{% fin %}\", {\"activo\": falso}))\n\
                  escribir(plantillas.interpolar(\"{% si activo %}si{% sino %}no{% fin %}\", {\"activo\": verdadero}))\n";
    let Some(nativo) = salida_nativa_desde(fuente, "a6_plantillas") else {
        return;
    };
    let vm = salida_vm_desde(fuente);
    assert_eq!(nativo, vm, "nativo:\n{nativo}\nVM:\n{vm}");
}

#[test]
fn a6_mapa_en_campo_de_receptor_sin_tipo_igual_que_la_vm() {
    // `c._datos[k] = v` con `c` sin tipo estático: la lectura distinguía Mapa de
    // Arreglo, pero la escritura bajaba siempre a `forja_arreglo_fijar` y un
    // mapa como contenedor corrompía la memoria (714_limitador, SIGSEGV).
    let fuente = "clase Caja {\n\
                      _datos\n\
                      constructor() {\n\
                          este._datos = {}\n\
                      }\n\
                  }\n\
                  funcion fijar(c, k: Texto, v) {\n\
                      c._datos[k] = v\n\
                  }\n\
                  variable c = nuevo Caja()\n\
                  fijar(c, \"a\", 1)\n\
                  fijar(c, \"b\", \"texto\")\n\
                  fijar(c, \"c\", 2.5)\n\
                  c._datos[\"d\"] = verdadero\n\
                  escribir(c._datos)\n";
    let Some(nativo) = salida_nativa_desde(fuente, "a6_mapa_campo") else {
        return;
    };
    let vm = salida_vm_desde(fuente);
    assert_eq!(nativo, vm, "nativo:\n{nativo}\nVM:\n{vm}");
}

#[test]
fn a6_arreglo_marcado_texto_con_enteros_no_revienta() {
    // `std/aleatorio.mezclar` arma el resultado con `empujar` sobre `res = []` y
    // la inferencia marcaba el arreglo «de textos»: con el tag TEXTO sobre un
    // entero se hacía `strlen(4)` y el binario caía con SIGSEGV. El runtime
    // ahora cree al registro de textos, no al tag.
    let fuente = "importar \"std/aleatorio\"\naleatorio.semilla(1234)\nescribir(a_texto(aleatorio.mezclar([1, 2, 3, 4, 5])))\n";
    let Some(salida) = salida_nativa_desde(fuente, "a6_texto") else {
        return;
    };
    let linea = salida.trim();
    assert!(
        linea.starts_with('[') && linea.ends_with(']'),
        "salida inesperada: {linea}"
    );
    let elementos: Vec<i64> = linea[1..linea.len() - 1]
        .split(',')
        .map(|p| p.trim().parse().expect("elemento entero"))
        .collect();
    assert_eq!(elementos.len(), 5, "{linea}");
}

#[test]
fn toml_ejemplo_702_igual_que_la_vm() {
    // Antes `activo = true` salía del mapa como el i64 1 (el registro de tags no
    // distinguía booleano). Con el tag por casilla de A6 el ejemplo coincide
    // entero, `verdadero` incluido; este test fija la paridad completa.
    let fuente = std::fs::read_to_string(raiz_repo().join("ejemplos/stdlib/702_toml.fa"))
        .expect("leer ejemplo");
    let Some(nativo) = salida_nativa_desde(&fuente, "702") else {
        return;
    };
    let vm = salida_vm_desde(&fuente);
    let obtenidas: Vec<&str> = nativo.lines().collect();
    let esperadas: Vec<&str> = vm.lines().collect();
    assert_eq!(
        obtenidas.len(),
        esperadas.len(),
        "nativo:\n{nativo}\nVM:\n{vm}"
    );
    for (obtenida, esperada) in obtenidas.iter().zip(esperadas.iter()) {
        assert_eq!(obtenida, esperada, "nativo:\n{nativo}\nVM:\n{vm}");
    }
}

#[test]
fn xhb_emite_el_ir_de_las_nativas() {
    let ir = ir(r#"
variable doc = _xhb_parsear("<homebank/>")
escribir(_xhb_serializar(doc))
"#);
    assert!(ir.contains("call ptr @forja_xhb_parsear"), "{ir}");
    assert!(ir.contains("call ptr @forja_xhb_serializar"), "{ir}");
}

#[test]
fn xhb_ejemplo_igual_que_la_vm() {
    // `ejemplos/otros/ejemplo_xhb.fa`: parseo y serialización de un XML en el
    // propio fuente, byte por byte.
    assert_ejemplo_igual_que_la_vm("ejemplos/otros/ejemplo_xhb.fa");
}

#[test]
fn xhb_parsear_y_serializar_igual_que_la_vm() {
    // Lo que hace `ejemplos/otros/ejemplo_xhb_dinamico.fa` sin el archivo en
    // disco: parseo y serialización del XML del propio ejemplo.
    if let Some(nativo) = salida_nativa_desde(XHB_FUENTE, "xhb") {
        assert_eq!(nativo, salida_vm_desde(XHB_FUENTE));
    }
}

/// XHB mínimo para los ejemplos que leen el archivo de `ARCHIVO_XHB`.
const XHB_DEMO: &str = "<?xml version=\"1.0\"?>\n<homebank v=\"1.3\" d=\"050204\">\n<properties title=\"Mi Presupuesto Familiar\" curr=\"1\"/>\n<cur key=\"1\" flags=\"0\" iso=\"ARS\" name=\"Peso Argentino\" symb=\"$\" syprf=\"1\" dchar=\",\" gchar=\".\" frac=\"2\" rate=\"0\" mdate=\"0\"/>\n<account key=\"1\" pos=\"1\" type=\"1\" curr=\"1\" name=\"Cuenta Corriente BNA\" number=\"00481295\" bankname=\"Banco Nación\" initial=\"150000.00\" minimum=\"0.00\"/>\n<pay key=\"1\" name=\"Supermercado Coto\"/>\n<cat key=\"1\" flags=\"1\" name=\"Alimentos y Víveres\"/>\n<tag key=\"1\" name=\"hogar\"/>\n<ope date=\"737000\" amount=\"-12500.50\" account=\"1\" paymode=\"6\" payee=\"1\" category=\"1\" wording=\"Compra semanal de alimentos\" tags=\"hogar\"/>\n</homebank>\n";

#[test]
fn obtener_de_un_argumento_lee_la_variable_de_entorno() {
    // `obtener(nombre)` (la forma de un argumento del builtin) devuelve una
    // `Opcion<Texto>`, que es lo que esperan los `coincidir` de
    // `ejemplo_xhb_dinamico.fa`. La VM sólo implementa la forma de dos
    // argumentos y devuelve nulo, así que no se compara con ella: acá se fija
    // el contrato de la ruta nativa.
    let fuente = r#"
variable env_opt = obtener("FORJA_TEST_OBTENER_AUSENTE")
coincidir (env_opt) {
    caso Algo(ruta) -> { escribir("hay: " + ruta) }
    caso Ninguno -> { escribir("no hay") }
}
variable otra = obtener("FORJA_TEST_OBTENER")
coincidir (otra) {
    caso Algo(ruta) -> { escribir("hay: " + ruta) }
    caso Ninguno -> { escribir("no hay") }
}
"#;
    let Some(salida) = salida_nativa_con_entorno(
        fuente,
        "obtener_env",
        &[("FORJA_TEST_OBTENER", "C:/ruta/x.xhb")],
    ) else {
        return;
    };
    assert_eq!(salida, "no hay\nhay: C:/ruta/x.xhb\n");
}

#[test]
fn coincidir_sobre_nulo_cae_al_brazo_por_defecto() {
    // Un `coincidir` sobre un valor que puede ser nulo leía el tag del enum
    // desreferenciando el puntero nulo (segfault): `_env`/`obtener` de una
    // variable que no existe devuelven nulo. Un nulo no coincide con ninguna
    // variante, así que decide el brazo por defecto y el programa sigue.
    let fuente = r#"
variable crudo = _env("FORJA_TEST_OBTENER_AUSENTE")
coincidir (crudo) {
    caso Algo(ruta) -> { escribir("hay: " + ruta) }
    caso _ -> { escribir("defecto") }
}
variable env_opt = obtener("FORJA_TEST_OBTENER_AUSENTE")
coincidir (env_opt) {
    caso Algo(ruta) -> { escribir("hay: " + ruta) }
    caso Ninguno -> { escribir("ninguno") }
}
escribir("fin")
"#;
    if let Some(nativo) = salida_nativa_desde(fuente, "coincidir_nulo") {
        assert_eq!(nativo, salida_vm_desde(fuente));
        assert_eq!(nativo, "defecto\nninguno\nfin\n");
    }
}

#[test]
fn ejemplos_xhb_dinamicos_bajan_a_nativo() {
    // Los dos ejemplos que empiezan con `obtener("ARCHIVO_XHB")` bajan a nativo
    // y terminan. Se apunta la variable a un XHB temporal para no escribir en
    // la ruta por defecto que traen los ejemplos.
    let directorio = std::env::temp_dir().join(format!(
        "forja_xhb_ejemplo_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    std::fs::create_dir_all(&directorio).expect("dir temporal");
    let xhb = directorio.join("demo.xhb");
    std::fs::write(&xhb, XHB_DEMO).expect("escribir xhb");
    let ruta = xhb.to_string_lossy().replace('\\', "/");
    for (ejemplo, esperado) in [
        (
            "ejemplos/otros/ejemplo_xhb_dinamico.fa",
            "¡ARCHIVO PARSEADO EXITOSAMENTE!",
        ),
        (
            "ejemplos/otros/ejemplo_xhb_a_json.fa",
            "¡ARCHIVO XHB CONVERTIDO A JSON EXITOSAMENTE!",
        ),
    ] {
        let fuente = std::fs::read_to_string(raiz_repo().join(ejemplo)).expect("leer ejemplo");
        let Some(salida) =
            salida_nativa_con_entorno(&fuente, "xhb_ejemplo", &[("ARCHIVO_XHB", &ruta)])
        else {
            return;
        };
        assert!(salida.contains(esperado), "{ejemplo}:\n{salida}");
    }
    let _ = std::fs::remove_dir_all(&directorio);
}

#[test]
fn xhb_a_json_igual_que_la_vm() {
    // Lo que hace `ejemplos/otros/ejemplo_xhb_a_json.fa`. El JSON no se compara
    // carácter a carácter: el orden de las claves de un mapa es el de su tabla
    // hash (aleatorio por proceso en la VM), así que se fija el largo del texto
    // y que estén todas las claves y valores.
    let fuente = r#"
variable xml = "<?xml version=\"1.0\"?>\n<homebank v=\"1.3\" d=\"050204\">\n<properties title=\"Casa\" curr=\"1\"/>\n<cur key=\"1\" iso=\"ARS\" name=\"Peso\" symb=\"$\"/>\n<account key=\"1\" pos=\"1\" curr=\"1\" name=\"Caja\"/>\n<pay key=\"2\" name=\"Ana\"/>\n<ope date=\"737000\" amount=\"-12.5\" account=\"1\" wording=\"Compra\"/>\n</homebank>\n"
variable doc = _xhb_parsear(xml)
variable texto = _json_stringificar(doc)[1]
escribir("largo = " + longitud(texto))
variable todo = verdadero
todo = todo && contiene(texto, "\"versiones\"")
todo = todo && contiene(texto, "\"file\":\"1.3\"")
todo = todo && contiene(texto, "\"properties\"")
todo = todo && contiene(texto, "\"title\":\"Casa\"")
todo = todo && contiene(texto, "\"currencies\"")
todo = todo && contiene(texto, "\"iso\":\"ARS\"")
todo = todo && contiene(texto, "\"accounts\"")
todo = todo && contiene(texto, "\"name\":\"Caja\"")
todo = todo && contiene(texto, "\"operations\"")
todo = todo && contiene(texto, "\"wording\":\"Compra\"")
todo = todo && contiene(texto, "\"amount\":\"-12.5\"")
si (todo) { escribir("json ok") } sino { escribir("json inesperado") }
"#;
    if let Some(nativo) = salida_nativa_desde(fuente, "xhb_json") {
        assert_eq!(nativo, salida_vm_desde(fuente));
    }
}

#[test]
fn compartido_emite_el_ir_de_las_nativas() {
    let ir = ir(r#"
variable celda = _compartido_nuevo(0)
_compartido_sumar(celda, 2)
_compartido_fijar(celda, 5)
escribir(a_texto(_compartido_obtener(celda)))
"#);
    assert!(ir.contains("call i64 @forja_compartido_nuevo"), "{ir}");
    assert!(ir.contains("call i64 @forja_compartido_sumar"), "{ir}");
    assert!(ir.contains("call i64 @forja_compartido_fijar"), "{ir}");
    assert!(ir.contains("call i64 @forja_compartido_obtener"), "{ir}");
}

/// Señal de apagado ordenado: arranca en 0 y las primitivas están en VM/AOT.
#[test]
fn senal_apagado_ordenado_igual_que_la_vm() {
    let fuente = r#"
_senal_instalar_apagado()
escribir(a_texto(_senal_apagado()))
"#;
    assert_igual_que_la_vm(fuente);
}

/// `_version_forja` coincide entre VM (env Cargo) y AOT (runtime C).
#[test]
fn version_forja_igual_que_la_vm() {
    assert_igual_que_la_vm("escribir(_version_forja())\n");
}

/// `_archivo_leer_binario` + `_hex_a_b64` en AOT (bytes no UTF-8 incluidos).
#[test]
fn archivo_leer_binario_y_hex_a_b64_igual_que_la_vm() {
    let ruta = std::env::temp_dir().join(format!("forja_bin_{}.bin", std::process::id()));
    std::fs::write(&ruta, [0u8, 1, 2, 255, 65, 128]).unwrap();
    let fuente = format!(
        "importar \"std/servidor_web\"\nvariable h = _archivo_leer_binario(\"{}\")\nescribir(a_texto(longitud(h)))\nescribir(h)\nescribir(servidor_web._hex_a_b64(h))\nvariable falta = _archivo_leer_binario(\"{}\no-existe.bin\")\nescribir(a_texto(longitud(falta)))\n",
        ruta.to_string_lossy().replace('\\', "/"),
        ruta.to_string_lossy().replace('\\', "/")
    );
    let nativo = salida_nativa_desde(&fuente, "binario_hex");
    let vm = salida_vm_desde(&fuente);
    let _ = std::fs::remove_file(&ruta);
    if let Some(nativo) = nativo {
        assert_eq!(nativo, vm, "nativo vs VM");
    }
}

/// Frases de estado HTTP (incluidas 415/416/409/431) iguales en VM y AOT.
#[test]
fn http_frases_de_estado_igual_que_la_vm() {
    let fuente = r#"
para (variable c = 0; c < 1; c = c + 1) { }
escribir(subcadena(_http_crear_respuesta_raw(206, "", ""), 0, 26))
escribir(subcadena(_http_crear_respuesta_raw(409, "", ""), 0, 24))
escribir(subcadena(_http_crear_respuesta_raw(415, "", ""), 0, 38))
escribir(subcadena(_http_crear_respuesta_raw(416, "", ""), 0, 37))
escribir(subcadena(_http_crear_respuesta_raw(422, "", ""), 0, 33))
escribir(subcadena(_http_crear_respuesta_raw(431, "", ""), 0, 46))
"#;
    assert_igual_que_la_vm(fuente);
}

/// `_http_crear_respuesta_raw` con pares repetidos (varias `Set-Cookie`):
/// la VM y el runtime C de AOT deben emitir una línea por cada uno.
#[test]
fn http_crear_respuesta_raw_cabeceras_repetidas_igual_que_la_vm() {
    let fuente = r#"
variable raw = _http_crear_respuesta_raw(200, "Set-Cookie|a=1|Set-Cookie|b=2|X-Test|ok", "")
escribir(a_texto(contiene(raw, "Set-Cookie: a=1")))
escribir(a_texto(contiene(raw, "Set-Cookie: b=2")))
escribir(a_texto(contiene(raw, "X-Test: ok")))
"#;
    assert_igual_que_la_vm(fuente);
}

/// Estático binario servido por `std/servidor_web` en AOT: Base64 + MIME +
/// Content-Length + Range coinciden con la VM.
#[test]
fn respuesta_estatica_binaria_igual_que_la_vm() {
    let directorio = std::env::temp_dir().join(format!("forja_static_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directorio);
    std::fs::create_dir_all(&directorio).unwrap();
    std::fs::write(
        directorio.join("logo.png"),
        [0x89, b'P', b'N', b'G', 0, 255, 65],
    )
    .unwrap();
    let ruta = directorio.to_string_lossy().replace('\\', "/");
    let fuente = format!(
        r#"importar "std/servidor_web"
variable s = nuevo ServidorWeb(0)
servidor_web.servir_estaticos(s, "/publico", "{ruta}")
variable r = servidor_web._respuesta_estatica(s, "/publico/logo.png", {{}}, "GET")
escribir(a_texto(r.codigo) + "|" + r.tipo_contenido + "|" + r.cuerpo_b64 + "|" + r.cabeceras["Content-Length"])
variable cab = {{"range": "bytes=1-3"}}
variable r2 = servidor_web._respuesta_estatica(s, "/publico/logo.png", cab, "GET")
escribir(a_texto(r2.codigo) + "|" + r2.cuerpo_b64 + "|" + r2.cabeceras["Content-Length"] + "|" + r2.cabeceras["Content-Range"])
"#
    );
    let nativo = salida_nativa_desde(&fuente, "static_bin");
    let vm = salida_vm_desde(&fuente);
    let _ = std::fs::remove_dir_all(&directorio);
    if let Some(nativo) = nativo {
        assert_eq!(nativo, vm, "nativo vs VM");
    }
}

/// CAS de mapa compartido devuelve el valor ANTERIOR (no el nuevo): antes
/// copiaba `actual` después de liberarlo y devolvía el nuevo con frecuencia.
#[test]
fn compartido_mapa_cas_devuelve_el_anterior_igual_que_la_vm() {
    let fuente = r#"
importar "std/compartido"
variable m = compartido.mapa_nuevo()
variable malos = 0
variable i = 0
mientras (i < 2000) {
    variable esperado = a_texto(i)
    variable nuevo = a_texto(i + 1)
    variable antes = compartido.mapa_cas(m, "k", esperado, nuevo)
    si (antes != esperado) { malos = malos + 1 }
    i = i + 1
}
variable fallo = compartido.mapa_cas(m, "k", "otro", "x")
escribir("malos=" + a_texto(malos))
escribir("fallo=" + fallo)
escribir("actual=" + compartido.mapa_obtener(m, "k"))
"#;
    if let Some(nativo) = salida_nativa_desde(fuente, "cas_compartido") {
        assert_eq!(nativo, salida_vm_desde(fuente), "nativo vs VM");
    }
}

#[test]
fn compartido_ejemplo_713_igual_que_la_vm() {
    // Cuatro hilos suman sobre la misma celda y el resultado es 4000 (el mutex
    // del runtime, no una copia por VM).
    assert_ejemplo_igual_que_la_vm("ejemplos/stdlib/713_compartido.fa");
}

// ── `escribir`/`a_texto` de tipos compuestos ───────────────────────────────
// El texto tiene que ser el de la VM (`mostrar_valor`): `[1,2,3]`, `{"a":1}`,
// `Clase { campo: valor }`, `<Tipo>`. Los mapas de estos tests tienen una sola
// clave: el orden de claves de la VM es el de su `HashMap` (aleatorio por
// proceso), así que con dos o más no hay un texto único que comparar.

#[test]
fn escribir_y_a_texto_de_arreglos_y_mapas_igual_que_la_vm() {
    let fuente = r#"
variable arr = [1, 2, 3]
variable textos = ["a", "b"]
variable mapa = {"a": 1}
variable anidado = {"m": {"x": 2}}
variable de_mapas = [{"a": 1}, {"b": 2}]
variable vacio = {}
escribir(arr)
escribir(textos)
escribir(mapa)
escribir(anidado)
escribir(de_mapas)
escribir(vacio)
escribir(a_texto(arr))
escribir(a_texto(textos))
escribir(a_texto(mapa))
escribir(a_texto(anidado))
escribir(a_texto(de_mapas))
escribir("arr = " + arr)
escribir("mapa = " + mapa)
escribir("de_mapas = " + de_mapas)
escribir(anidado["m"])
escribir(mapa["a"])
"#;
    assert_igual_que_la_vm(fuente);
}

#[test]
fn escribir_y_a_texto_de_objetos_enums_y_closures_igual_que_la_vm() {
    // Un objeto sin `@derive(Mostrar)` es `<Clase>`; con derivar, sus campos.
    // Un `tipo` (enum) es siempre `<Nombre>`, aun con `@derive(Mostrar)`.
    let fuente = r#"
clase Punto {
    x: Entero
    y: Entero
}
@derive(Mostrar)
clase Persona {
    nombre: Texto
    edad: Entero
    notas: Arreglo<Entero>
    constructor(n: Texto, e: Entero) {
        este.nombre = n
        este.edad = e
        este.notas = [10, 20]
    }
}
tipo Color = Rojo | Verde
tipo Forma = Circulo(Decimal) | Cuadrado(Decimal)
@derive(Mostrar)
tipo Nivel = Bajo | Alto
funcion main() {
    variable p = nuevo Punto()
    p.x = 1
    p.y = 2
    escribir(p)
    escribir(a_texto(p))
    escribir("p = " + p)
    variable per = nuevo Persona("ana", 30)
    escribir(per)
    escribir(a_texto(per))
    escribir("per = " + per)
    escribir(Rojo)
    escribir(a_texto(Rojo))
    escribir(Circulo(2.5))
    escribir(a_texto(Circulo(2.5)))
    escribir("nivel = " + Alto)
    variable f = func(x) { retornar x + 1 }
    escribir(f)
    escribir(a_texto(f))
}
main()
"#;
    assert_igual_que_la_vm(fuente);
}

/// El canal nativo es simétrico (emisor y receptor son el mismo puntero):
/// `escribir(e)` no puede decidir entre `<CanalEmisor>` y `<CanalReceptor>`,
/// así que baja a error explícito en vez de imprimir una dirección.
#[test]
fn escribir_de_canal_es_un_error_explicito() {
    let canal = forja::compilar_a_llvm(
        r#"
funcion main() {
    variable e, r = canal()
    escribir(e)
}
main()
"#,
    )
    .expect_err("`escribir(canal)` no puede ser exacto");
    let texto = format!("{canal:?}");
    assert!(texto.contains("canal"), "{texto}");
    assert!(texto.contains("no distingue emisor de receptor"), "{texto}");
}

/// Un `coincidir` no deja sus enlaces (`caso Ok(r)`) en el entorno: si los
/// dejara, un closure posterior los captura y lee slots sin inicializar
/// (segfault; `ejemplos/stdlib/736_perfilado.fa` se cortaba a la mitad).
#[test]
fn closure_despues_de_un_coincidir_igual_que_la_vm() {
    let fuente = r#"
funcion da() { retornar Ok("a") }
funcion llamar(bloque) {
    bloque()
    bloque()
    retornar 5
}
funcion main() {
    coincidir (da()) {
        caso Ok(rep) -> escribir("ok")
        caso Error(err) -> escribir("e")
    }
    escribir("tras")
    variable x = llamar(func() { })
    escribir("fin " + x)
}
main()
"#;
    assert_igual_que_la_vm(fuente);
}

#[test]
fn perfilado_ejemplo_736_igual_que_la_vm() {
    assert_ejemplo_igual_que_la_vm("ejemplos/stdlib/736_perfilado.fa");
}

// ── `std/sockets` (TCP cliente y UDP) ─────────────────────────────────────

/// Servidor TCP de loopback que atiende **una** conexión: lee una línea,
/// responde `respuesta` y cierra. Evita depender de la red real.
fn servidor_tcp_de_una_vez(respuesta: &'static str) -> u16 {
    let escucha = std::net::TcpListener::bind("127.0.0.1:0").expect("escuchar en loopback");
    let puerto = escucha.local_addr().expect("dirección").port();
    std::thread::spawn(move || {
        use std::io::{BufRead, BufReader, Write};
        if let Ok((conexion, _)) = escucha.accept() {
            let mut lector = BufReader::new(conexion.try_clone().expect("clon"));
            let mut linea = String::new();
            let _ = lector.read_line(&mut linea);
            let mut salida = conexion;
            let _ = salida.write_all(respuesta.as_bytes());
        }
    });
    puerto
}

/// Las primitivas de socket de punta a punta: conectar, enviar, recibir (con el
/// cierre del peer devolviendo texto vacío), direcciones y cerrar.
#[test]
fn socket_tcp_cliente_contra_loopback() {
    let puerto = servidor_tcp_de_una_vez("adios\n");
    let fuente = format!(
        r#"
variable socket = _socket_tcp_conectar("127.0.0.1", {puerto})
escribir("activo " + a_texto(_socket_activo(socket)))
escribir("enviados " + a_texto(_socket_enviar(socket, "hola\n")))
variable datos = _socket_recibir(socket, 64)
escribir("leo [" + recortar(datos) + "]")
escribir("remota " + a_texto(longitud(_socket_direccion_remota(socket)) > 0))
variable fin = _socket_recibir(socket, 64)
escribir("fin [" + fin + "]")
_socket_cerrar(socket)
escribir("cerrado " + a_texto(no _socket_activo(socket)))
"#
    );
    let Some(salida) = salida_nativa_desde(&fuente, "socket_tcp") else {
        return;
    };
    assert_eq!(
        salida,
        "activo verdadero\nenviados 5\nleo [adios]\nremota verdadero\nfin []\ncerrado verdadero\n"
    );
}

/// `_socket_recibir` contra un servidor cerrado: texto vacío, sin colgarse (el
/// handle viejo devuelve "" y `-1` en vez de desreferenciar memoria).
#[test]
fn socket_con_handle_invalido_no_cuelga() {
    let fuente = r#"
escribir("enviar " + a_texto(_socket_enviar(999, "x")))
escribir("recibir [" + _socket_recibir(999, 16) + "]")
escribir("activo " + a_texto(_socket_activo(999)))
_socket_cerrar(999)
escribir("listo")
"#;
    let Some(salida) = salida_nativa_desde(fuente, "socket_invalido") else {
        return;
    };
    assert_eq!(salida, "enviar -1\nrecibir []\nactivo falso\nlisto\n");
}

/// UDP: escuchar en un puerto efímero, enviar a un eco de loopback y recibir la
/// respuesta.
#[test]
fn socket_udp_ida_y_vuelta() {
    let eco = std::net::UdpSocket::bind("127.0.0.1:0").expect("udp");
    let puerto = eco.local_addr().expect("dirección").port();
    std::thread::spawn(move || {
        let mut buffer = [0u8; 64];
        if let Ok((n, origen)) = eco.recv_from(&mut buffer) {
            let _ = eco.send_to(&buffer[..n], origen);
        }
    });
    let fuente = format!(
        r#"
variable socket = _socket_udp_escuchar(0)
escribir("handle " + a_texto(socket >= 1))
escribir("enviados " + a_texto(_socket_udp_enviar(socket, "ping", "127.0.0.1", {puerto})))
escribir("leo " + _socket_udp_recibir(socket, 64))
_socket_cerrar(socket)
"#
    );
    let Some(salida) = salida_nativa_desde(&fuente, "socket_udp") else {
        return;
    };
    assert_eq!(salida, "handle verdadero\nenviados 4\nleo ping\n");
}

/// `ejemplos/redes/200_socket_cliente.fa` baja a nativo. No se ejecuta: usa
/// `httpbin.org` y la red no está disponible en el test.
#[test]
fn ejemplo_200_socket_cliente_baja_a_nativo() {
    let ruta = raiz_repo().join("ejemplos/redes/200_socket_cliente.fa");
    let fuente = std::fs::read_to_string(&ruta).expect("leer ejemplo");
    let ir = forja::compilar_a_llvm_desde(&fuente, &raiz_repo())
        .unwrap_or_else(|e| panic!("200 no baja a nativo: {e:?}"));
    assert!(ir.contains("@forja_socket_tcp_conectar"), "{ir}");
    assert!(ir.contains("@forja_socket_recibir"), "{ir}");
}

// ── `std/cliente_http` (`_http_*`) ────────────────────────────────────────

/// Servidor HTTP de loopback que atiende **una** petición: responde con
/// cabeceras (una con mayúsculas, para probar el `to_lowercase` del parseo) y un
/// cuerpo, y cierra para que el cliente termine de leer.
fn servidor_http_de_una_vez(codigo: u16, status: &'static str, cuerpo: &'static str) -> u16 {
    let escucha = std::net::TcpListener::bind("127.0.0.1:0").expect("escuchar en loopback");
    let puerto = escucha.local_addr().expect("dirección").port();
    std::thread::spawn(move || {
        use std::io::{BufRead, BufReader, Write};
        if let Ok((conexion, _)) = escucha.accept() {
            let mut lector = BufReader::new(conexion.try_clone().expect("clon"));
            // Consumir el request hasta la línea en blanco (dejar datos sin leer
            // haría que el cierre mande RST y se pierda la respuesta).
            loop {
                let mut linea = String::new();
                match lector.read_line(&mut linea) {
                    Ok(0) => break,
                    Ok(_) if linea == "\r\n" || linea == "\n" => break,
                    Ok(_) => {}
                    Err(_) => break,
                }
            }
            let respuesta = format!(
                "HTTP/1.1 {codigo} {status}\r\nContent-Type: text/plain\r\nX-Servidor: forja\r\nContent-Length: {}\r\n\r\n{cuerpo}",
                cuerpo.len()
            );
            let mut salida = conexion;
            let _ = salida.write_all(respuesta.as_bytes());
        }
    });
    puerto
}

fn fuente_cliente_http(puerto: u16) -> String {
    format!(
        r#"
importar "std/cliente_http"

funcion main() {{
    variable r = obtener_recurso("http://127.0.0.1:{puerto}/saludo")
    escribir("exito " + a_texto(r.exito))
    escribir("codigo " + a_texto(r.codigo))
    escribir("status " + r.status)
    escribir("cuerpo " + r.cuerpo)
    escribir("tipo " + r.cabeceras["content-type"])
    escribir("servidor " + r.cabeceras["x-servidor"])
}}
main()
"#
    )
}

/// `forja aot` y `forja ejecutar` de `std/cliente_http` contra un servidor local:
/// mismo parseo de la respuesta (código, status, cabeceras en minúsculas y
/// cuerpo) en los dos caminos.
#[test]
fn cliente_http_nativo_igual_que_la_vm() {
    let puerto_nativo = servidor_http_de_una_vez(201, "Created", "hola http");
    let Some(nativo) = salida_nativa_desde(&fuente_cliente_http(puerto_nativo), "cliente_http")
    else {
        return;
    };
    let puerto_vm = servidor_http_de_una_vez(201, "Created", "hola http");
    let vm = salida_vm_desde(&fuente_cliente_http(puerto_vm));
    assert_eq!(nativo, vm, "nativo vs VM");
}

/// `ejemplos/redes/218_cliente_http.fa` baja a nativo (usa `httpbin.org`: no se
/// ejecuta, sólo se compila).
#[test]
fn ejemplo_218_cliente_http_baja_a_nativo() {
    let ruta = raiz_repo().join("ejemplos/redes/218_cliente_http.fa");
    let fuente = std::fs::read_to_string(&ruta).expect("leer ejemplo");
    let ir = forja::compilar_a_llvm_desde(&fuente, &raiz_repo())
        .unwrap_or_else(|e| panic!("218 no baja a nativo: {e:?}"));
    assert!(ir.contains("@forja_socket_tcp_conectar"), "{ir}");
    assert!(ir.contains("@forja_http_parsear_respuesta"), "{ir}");
}

/// `ejemplos/redes/203_cliente_http.fa` baja a nativo.
#[test]
fn ejemplo_203_cliente_http_baja_a_nativo() {
    let ruta = raiz_repo().join("ejemplos/redes/203_cliente_http.fa");
    let fuente = std::fs::read_to_string(&ruta).expect("leer ejemplo");
    let ir = forja::compilar_a_llvm_desde(&fuente, &raiz_repo())
        .unwrap_or_else(|e| panic!("203 no baja a nativo: {e:?}"));
    assert!(ir.contains("@forja_http_crear_solicitud_raw"), "{ir}");
}

/// `_socket_fijar_timeout` corta la espera de `recibir`: un servidor que acepta
/// y no contesta devuelve texto vacío enseguida, no cuelga el programa.
#[test]
fn socket_recibir_respeta_el_timeout() {
    let escucha = std::net::TcpListener::bind("127.0.0.1:0").expect("escuchar en loopback");
    let puerto = escucha.local_addr().expect("dirección").port();
    std::thread::spawn(move || {
        // Acepta y se queda muda; cierra recién a los 3 s.
        let _conexion = escucha.accept();
        std::thread::sleep(std::time::Duration::from_secs(3));
    });
    let fuente = format!(
        r#"
variable socket = _socket_tcp_conectar("127.0.0.1", {puerto})
_socket_fijar_timeout(socket, 200)
variable t0 = _sistema_tiempo_ms()
variable datos = _socket_recibir(socket, 64)
variable t1 = _sistema_tiempo_ms()
escribir("leo [" + datos + "]")
escribir("corto " + a_texto(t1 - t0 < 2000))
_socket_cerrar(socket)
"#
    );
    let Some(salida) = salida_nativa_desde(&fuente, "socket_timeout") else {
        return;
    };
    assert_eq!(salida, "leo []\ncorto verdadero\n");
}

#[test]
fn obtener_de_dos_argumentos_indexa_el_arreglo() {
    // `obtener(arreglo, indice)` es el builtin de la VM (`BuiltinFast::Obtener`);
    // el lowering nativo sólo conocía la forma de un argumento (variable de
    // entorno) y cualquier otra llamada fallaba con "no declarada".
    assert_igual_que_la_vm(
        r#"
variable a = [10, 20, 30]
escribir(obtener(a, 1))
escribir(obtener([4, 5], 0))
"#,
    );
}

#[test]
fn coincidir_sobre_un_nulo_ejecuta_el_ultimo_brazo_por_defecto() {
    // La VM trata el ÚLTIMO brazo sin payload llamado `Ninguno`/`Error` como
    // fallthrough: con un nulo real el tag no matchea ninguna variante y, sin
    // esto, el `coincidir` del aot no ejecutaba nada (antes era segfault).
    assert_igual_que_la_vm(
        r#"
variable c = _env("FORJA_NO_EXISTE_ZZ_123")
coincidir (c) {
    caso Algo(v) -> escribir("hay: " + v)
    caso Ninguno -> escribir("ninguno")
}
escribir("fin")
"#,
    );
}

#[test]
fn try_sobre_una_opcion_nula_no_revienta() {
    // `variable y: Opcion<Texto> = nulo` deja la casilla en cero: `y?` hacía
    // `load` del tag sobre un puntero nulo (segfault). Ahora se propaga sin
    // desreferenciar. Residuo conocido: `tipo()` de ese nulo sale `objeto`
    // porque el tipo estático es el enum (modelo de valores, A6).
    let fuente = r#"
funcion f() -> Opcion<Texto> {
    variable y: Opcion<Texto> = nulo
    variable z = y?
    retornar z
}
variable r = f()
escribir("no revienta")
"#;
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida, "no revienta\n");
    }
}

// ── `std/crypto`: PBKDF2, contraseñas y ChaCha20-Poly1305 ──────────────────

/// Cifrado de "mensaje secreto" con clave y nonce de texto, AAD "contexto": la
/// clave del RFC 8439 §2.8.2 lleva bytes NUL y no viaja en un `Texto`, así que
/// el valor sale de una referencia Python de ChaCha20-Poly1305. El AOT y la VM
/// tienen que dar este mismo hex.
const CRYPTO_CIFRADO: &str = "543b9ed7f6dbf903aa2eb3d009b29cd06ed9e4c83d900beaaabe04e6f18e96";

#[test]
fn crypto_emite_el_ir_de_las_nativas() {
    let ir = ir(r#"
variable k = _pbkdf2("password", "salt", 1, 32)
escribir(k)
escribir(_hash_password("x"))
escribir(a_texto(_verify_password("x", k)))
variable c = _chacha20_poly1305_encrypt("clave-de-32-bytes-para-ejemplo!!", "nonce-12byte", "hola", "")
escribir(c)
escribir(_chacha20_poly1305_decrypt("clave-de-32-bytes-para-ejemplo!!", "nonce-12byte", c, ""))
"#);
    for nativa in [
        "call ptr @forja_pbkdf2(",
        "call ptr @forja_hash_password(",
        "call i64 @forja_verify_password(",
        "call ptr @forja_chacha20_poly1305_encrypt(",
        "call ptr @forja_chacha20_poly1305_decrypt(",
    ] {
        assert!(ir.contains(nativa), "falta {nativa}:\n{ir}");
    }
}

#[test]
fn crypto_pbkdf2_y_aead_como_el_rfc() {
    // `_hash_password` no se puede clavar a un valor (la sal es aleatoria), así
    // que se comparan largo, formato y verificación.
    let fuente = r#"
escribir(_pbkdf2("password", "salt", 1, 32))
escribir(_pbkdf2("password", "salt", 2, 32))
escribir(_pbkdf2("string", "salt", 4096, 32))
escribir(_pbkdf2("passwordPASSWORDpassword", "saltSALTsaltSALTsaltSALTsaltSALTsalt", 4096, 40))
escribir("contraseña: " + _pbkdf2("contraseña", "sal-de-ejemplo", 1000, 32))
escribir(_chacha20_poly1305_encrypt("clave-de-32-bytes-para-ejemplo!!", "nonce-12byte", "mensaje secreto", "contexto"))
escribir("vuelta: " + _chacha20_poly1305_decrypt("clave-de-32-bytes-para-ejemplo!!", "nonce-12byte", "543b9ed7f6dbf903aa2eb3d009b29cd06ed9e4c83d900beaaabe04e6f18e96", "contexto"))
escribir("ad distinto: " + _chacha20_poly1305_encrypt("clave-de-32-bytes-para-ejemplo!!", "nonce-12byte", "mensaje secreto", ""))
variable hash = _hash_password("secreto-123")
escribir("formato " + a_texto(subcadena(hash, 0, 22) == "$pbkdf2-sha256$600000$"))
escribir("largo " + a_texto(longitud(hash) == 119))
escribir("verifica " + a_texto(_verify_password("secreto-123", hash)))
escribir("rechaza " + a_texto(_verify_password("otra", hash)))
escribir("roto " + a_texto(_verify_password("secreto-123", "$pbkdf2-sha256$1$00$00")))
escribir("sin formato " + a_texto(_verify_password("secreto-123", "no-es-un-hash")))
"#;
    let esperado = format!(
        "120fb6cffcf8b32c43e7225256c4f837a86548c92ccc35480805987cb70be17b\n\
         ae4d0c95af6b46d32d0adff928f06dd02a303f8ef3c251dfd6e2d85a95474c43\n\
         6941a3bc2fd7bdbda8ae7b42a8fdf649ac9956626809be1b28bfd71adb697211\n\
         348c89dbcbd32b2f32d814b8116e84cf2b17347ebc1800181c4e2a1fb8dd53e1c635518c7dac47e9\n\
         contraseña: 0b90cad787625e0355138ded6a3dbc55065408813f248d6c6a0c240d783c8874\n\
         {CRYPTO_CIFRADO}\n\
         vuelta: mensaje secreto\n\
         ad distinto: {}\n\
         formato verdadero\n\
         largo verdadero\n\
         verifica verdadero\n\
         rechaza falso\n\
         roto falso\n\
         sin formato falso\n",
        // Sin datos asociados el cifrado es el mismo y cambia el tag.
        "543b9ed7f6dbf903aa2eb3d009b29cd577daa234155d0c7adf33be660ccd16"
    );
    assert_eq!(salida_vm(fuente), esperado, "la VM no sigue el RFC");
    if let Some(salida) = ejecutar_nativo(fuente) {
        assert_eq!(salida, esperado, "nativo vs RFC");
    }
}

#[test]
fn crypto_un_tag_alterado_aborta_como_la_vm() {
    // La VM devuelve `ErrFast::TipoInv` (el programa se corta) cuando el tag no
    // cierra; el nativo tiene que cortarse igual y no devolver texto.
    let fuente = r#"
variable cifrado = _chacha20_poly1305_encrypt("clave-de-32-bytes-para-ejemplo!!", "nonce-12byte", "mensaje secreto", "contexto")
variable roto = subcadena(cifrado, 0, longitud(cifrado) - 2) + "00"
escribir("antes")
escribir(_chacha20_poly1305_decrypt("clave-de-32-bytes-para-ejemplo!!", "nonce-12byte", roto, "contexto"))
"#;
    let Some((codigo, salida)) = ejecutar_nativo_con_codigo(fuente) else {
        return;
    };
    assert_ne!(codigo, 0, "un tag inválido no puede seguir: {salida}");
    // El `\r\n` de stderr en Windows no lo normaliza `ejecutar_nativo_con_codigo`.
    assert_eq!(
        salida.replace("\r\n", "\n"),
        "antes\nforja: ChaCha20-Poly1305: tag inválido — datos alterados\n"
    );
}

/// Criterio de aceptación de `std/crypto`: el ejemplo 730 entero compila nativo
/// (la misma ruta que `forja aot`, sin fallback a bytecode: si falta una nativa,
/// `compilar_a_llvm_desde` falla y el test revienta) y su salida es la de la VM.
#[test]
fn crypto_ejemplo_730_igual_que_la_vm() {
    let fuente = std::fs::read_to_string(raiz_repo().join("ejemplos/stdlib/730_crypto.fa"))
        .expect("leer ejemplo");
    // PBKDF2 con sal fija: el hex tiene que ser el del RFC/referencia.
    let vm = salida_vm_desde(&fuente);
    assert!(
        vm.contains(
            "PBKDF2 (hex): 0b90cad787625e0355138ded6a3dbc55065408813f248d6c6a0c240d783c8874"
        ),
        "el ejemplo cambió:\n{vm}"
    );
    assert!(
        vm.contains(&format!("AEAD cifrado (hex): {CRYPTO_CIFRADO}")),
        "{vm}"
    );
    if let Some(nativo) = salida_nativa_desde(&fuente, "730_crypto") {
        assert_eq!(nativo, vm, "nativo vs VM");
    }
}

/// `y`/`o` con cortocircuito: el lado derecho no se evalúa si no hace falta, y
/// un acceso a campo sobre nulo en esa rama no revienta (como la VM).
#[test]
fn cortocircuito_y_o_no_evalua_el_lado_derecho() {
    let fuente = r#"
clase Caja {
    variable valor
    constructor(v) { este.valor = v }
}
funcion positivo(x) -> Entero {
    si (x == nulo || x.valor > 0) {
        retornar 1
    }
    retornar 0
}
funcion negativo(x) -> Entero {
    si (x != nulo && x.valor > 0) {
        retornar 1
    }
    retornar 0
}
escribir(positivo(nulo))
escribir(positivo(nuevo Caja(5)))
escribir(positivo(nuevo Caja(-1)))
escribir(negativo(nulo))
escribir(negativo(nuevo Caja(7)))
"#;
    assert_igual_que_la_vm(fuente);
}

/// Igual que la VM: método desconocido sobre un arreglo es un no-op (186).
#[test]
fn metodo_sobre_arreglo_es_noop_como_la_vm() {
    let fuente = r#"
clase C {
    variable v
    constructor() { este.v = 1 }
    funcion tocar(x) { escribir("toco " + x) }
}
variable c = nuevo C()
escribir(c.v)
variable a = [1, 2]
a.tocar(3)
escribir("fin")
"#;
    assert_igual_que_la_vm(fuente);
}

/// `Exacto` con `%` y con `y`/`o` (incluido el otro operando booleano) como la VM.
#[test]
fn exacto_modulo_y_logicos_igual_que_la_vm() {
    let fuente = r#"
variable a: Exacto = 7
variable b: Exacto = 4
variable c: Exacto = 0
escribir(a % b)
escribir(a y verdadero)
escribir(a y falso)
escribir(c o verdadero)
escribir(c o falso)
escribir(a o falso)
"#;
    assert_igual_que_la_vm(fuente);
}

/// Una closure guardada en un mapa y extraída como variable sin tipo declarado
/// se llama por su objeto `{fn, entorno}`, no como puntero a código crudo.
#[test]
fn closure_en_mapa_se_llama_igual_que_la_vm() {
    let fuente = r#"
variable m = {}
m["h"] = func(a, b) { escribir("cl " + a_texto(a) + " " + a_texto(b)); retornar 7 }
variable h = m["h"]
escribir(h(1, 2))
"#;
    assert_igual_que_la_vm(fuente);
}

/// Llamada directa `m["f"](args)` sobre una closure guardada en un mapa.
#[test]
fn llamada_directa_de_closure_en_mapa_igual_que_la_vm() {
    let fuente = r#"
variable m = {}
m["f"] = func(x) { retornar x * 2 }
escribir(m["f"](21))
variable g = {"h": func(x) { retornar x + 1 }}
escribir(g["h"](41))
"#;
    assert_igual_que_la_vm(fuente);
}

/// El GC conservador no debe tocar textos vivos en mapas, arreglos, closures
/// ni objetos mientras reclama basura de un bucle largo (más de 16 MB).
#[test]
fn gc_conserva_vivos_y_reclama_textos_muertos() {
    let fuente = r#"
clase Nodo {
    variable texto: Texto
    variable siguiente
    constructor(t) { este.texto = t }
}
variable mapa = {}
variable arreglo = ["a", "b", "c"]
variable cerrado = func(x) { retornar "f_" + x }
variable cadena = nuevo Nodo("fin")
variable i = 0
mientras (i < 300000) {
    variable basura = "item_" + a_texto(i) + ":val_" + a_texto(i * 2) + "xxxxxxxxxxxxxxxx"
    si (i % 50000 == 0) {
        mapa["k" + a_texto(i)] = "v" + a_texto(i)
    }
    i = i + 1
}
variable j = nuevo Nodo("penultimo")
j.siguiente = cadena
escribir(arreglo[1] + "|" + cerrado("ok") + "|" + j.siguiente.texto)
variable k = 0
mientras (k < 10) {
    escribir(mapa["k" + a_texto(k * 50000)])
    k = k + 1
}
"#;
    assert_igual_que_la_vm(fuente);
}

/// `a_texto` con enteros negativos y grandes (itoa propio en el runtime).
#[test]
fn a_texto_enteros_positivos_y_negativos_como_la_vm() {
    let fuente = r#"
escribir(a_texto(0))
escribir(a_texto(7))
escribir(a_texto(-123456789))
escribir(a_texto(140737488355327))
escribir(a_texto(-140737488355328))
"#;
    assert_igual_que_la_vm(fuente);
}

/// Arreglo de funciones (`[f, g]`) indexado y llamado como en `dispatch`.
#[test]
fn arreglo_de_funciones_se_llama_sin_chequeo_de_closure() {
    let fuente = r#"
funcion sumar5(x) { retornar x + 5 }
funcion doblar(x) { retornar x * 2 }
variable ops = [sumar5, doblar]
variable acc = 0
variable i = 0
mientras (i < 100) {
    variable op = ops[i - (i / 2) * 2]
    acc = acc + op(i)
    i = i + 1
}
escribir(acc)
"#;
    assert_igual_que_la_vm(fuente);
}

/// Concatenación plana (`a + b + c + d`): una sola asignación con
/// `forja_concat_v`, incluyendo textos vacíos y variables.
#[test]
fn concatenacion_plana_de_textos_igual_que_la_vm() {
    let fuente = r#"
variable a = "item_"
variable b = "val_"
variable vacio = ""
variable i = 42
escribir(a + a_texto(i) + ":" + b + a_texto(i * 2))
escribir(vacio + a + vacio + b)
escribir("x" + "y" + "z")
"#;
    assert_igual_que_la_vm(fuente);
}
