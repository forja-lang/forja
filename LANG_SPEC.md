---
name: forja-lang-spec
description: Especificación operativa del lenguaje Forja (fa) y del estado actual del proyecto. Leer antes de crear, modificar, revisar o documentar cualquier archivo Forja, compilador, stdlib o ejemplo.
---

# LANG_SPEC — Forja (fa)

Documento de entrada obligatorio para cualquier agente que tome este desarrollo.
Resume la sintaxis y gramática vigentes, las reglas de uso, las orientaciones
básicas y el estado verificable del proyecto. Si este documento y el código
difieren, **manda el código** (`compiler/forja-syntax`, `tests/`, `CHANGELOG.md`,
`forja.yaml`), y hay que corregir esta especificación en el mismo cambio.

## 1. Reglas para agentes

1. Leer este archivo completo antes de tocar `.fa`, el compilador o la stdlib.
2. Leer también `CONVENCIONES.md` antes de escribir Rust o nombres nuevos, y
   `docs/GARANTIAS.md` antes de prometer comportamiento.
3. No confiar en un único ejemplo viejo: el corpus `ejemplos/`, los tests y el
   parser son la fuente de verdad. Hay documentación con nombres desactualizados
   (por ejemplo `Some` frente al canónico `Alguno`, o recuentos de módulos que
   no coinciden entre README y el árbol).
4. Un cambio de sintaxis o semántica toca, como mínimo, lexer/parser
   (`compiler/forja-syntax`), AST/HIR/tipos, lowering VM y AOT si aplica, tests
   y esta especificación. No dejar rutas a medias.
5. Verificar con `bash scripts/verificar-rapido.sh <crate>` para cambios
   acotados; reservar `scripts/verify.sh` y la suite completa para el final.
   Para el corpus y paridad VM/AOT usar `scripts/paridad-native-vm.sh`.
6. Respetar la regla de oro del repo: un tema por cambio, sin refactors
   oportunistas, y no tocar archivos de otros carriles si hay trabajo paralelo.
7. Los identificadores en el Rust del repo son español ASCII, `snake_case` /
   `PascalCase`, sin `ñ` ni tildes. En programas `.fa` se escribe español
   natural, preferentemente sin tildes en identificadores nuevos.

## 2. Estado actual del proyecto

Forja es un lenguaje de programación educativo con palabras clave en español,
extensiones `.fa`, orientado a enseñanza de sistemas, tipos, diseño por
contrato, concurrencia y programación nativa. No es un juguete de un solo
backend: el mismo programa puede ejecutarse en VM, JIT, AOT y otros destinos,
con límites explícitos de paridad.

### Versión y árbol de trabajo

- Rama habitual: `main`. `Cargo.toml` declara la versión del workspace; al
  escribir esta especificación el árbol marca `0.15.3` y la última release
  publicada es `0.15.2`. El `CHANGELOG.md` es la fuente para hitos y cambios
  recientes; su sección `[Sin publicar]` describe el trabajo en curso.
- El repositorio raíz es un workspace Rust con crates del compilador y
  herramientas. Son submódulos git `compiler/forja-syntax`,
  `compiler/forja-types`, `library/rt`, `library/std`, `library/wasm` y
  `ejemplos`. Se usan en el commit registrado por el repo padre, no en la punta
  de su rama.
- El árbol real contiene unos 59 módulos `.fa` en `library/std` y cerca de 297
  ejemplos `.fa` en `ejemplos/`; cualquier cifra en README/roadmap puede estar
  atrasada. Contar antes de citarla.
- El árbol de trabajo puede tener cambios locales (por ejemplo `version` en
  `Cargo.toml`/`Cargo.lock` o punteros de submódulos). Revisar `git status`
  antes de editar y no asumir que el checkout está limpio.

### Arquitectura del compilador

Las fases viven en crates con dependencias que solo van hacia abajo:

- `forja-syntax`: tokens, lexer, parser, AST.
- `forja-types`: tipos, inferencia, préstamos y borrow checker.
- `forja-hir`: resolución de nombres/DefId, módulos y desugar.
- `forja-ir`: representación intermedia SSA, optimizador y asignación de
  registros.
- `forja-bytecode`: opcodes, uops y contratos.
- `forja-runtime`, `forja-vm`, `forja-native`, `forja-registry`: ejecución,
  GC/heap, primitivas nativas, registro de módulos y paquetes.
- `forja-errors`, `forja-span`, `forja-session`, `forja-driver`, `forja-fmt`,
  `forja-lint`: diagnóstico, sesión, conducción, formato y lint.
- `src/`: API pública del crate `forja`, backends (LLVM/AOT, transpilador,
  ASM), LSP/DAP y herramientas (`forja-cli`, `forja-repl`, `forja-lsp`,
  `forja-dap`). `src/bootstrap` es el xtask.

El entrypoint canónico de compilación a bytecode es
`compilar_pipeline_completa()` (con imports,
`compilar_pipeline_completa_desde()`), que delega en
`compilar_pipeline_nucleo()`. Las variantes `..._desde_ir()` y
`..._desde_ast()` solo fuerzan el motor de emisión. La transpilación a Rust es
una ruta independiente (`transpilar_a_rust()`).

### Motores y salidas

- **ForjaFast**: intérprete de bytecode canónico (NaN tagging, stack caching,
  GC), motor por defecto.
- **JIT tiered**: compilación dinámica x86-64 por niveles (Interpret →
  JitSimple → JitOptimized) con OSR, deoptimización y fallback seguro a VM.
  Floats, strings y funciones completas están en progreso/parciales.
- **AOT LLVM**: `forja aot` genera IR y compila con clang/zig. Es exclusivo
  para AOT nativo; no es el camino de `forja ejecutar`.
- **ASM**: código x86-64/ARM64 + `gcc`, con fallback a VM cuando corresponde.
- **Transpilador Rust**, **WASM playground** y ejecución AOT con UI nativa.

`forja ejecutar` (y alias `run`, `correr`) no invoca LLVM; usa el motor de
`forja.yaml` (`rapido`/`vm` por defecto, `jit` opcional). `forja compilar`
empaqueta bytecode en un ejecutable autónomo; `forja aot` es la ruta nativa.
La CLI **no usa flags** estilo `--x` para el uso normal: el comportamiento se
configura editando `forja.yaml`, que se autogenera con todas las claves y
valores por defecto. Excepciones acotadas: `forja aot --target <triple>` y el
uso de `compilador:`/`FORJA_CC` para elegir el compilador AOT. En el resto, si
aparece un flag, la CLI lo avisa y sale con error. Claves relevantes:
`motor`, `destino`, `estricto`, `contratos`, `pila`, `verificar_rangos`,
`matematica_rapida`, `memoria`, `perfil`, `memoizacion`, `recarga`,
`permitir_red`, `permitir_puertos`, `max_archivo_mb`, `arquitectura`,
`consola`, `verificar_formato`, `lint_estricto`, `nivel`, `json`, `color`.

### Ecosistema y estado funcional

- **Librería estándar**: decenas de módulos `library/std/*.fa` (más de 50)
  para I/O, texto, matemática, colecciones, JSON/CSV/TOML, archivos, entorno,
  proceso, redes, HTTP/1.1/2/3, TLS, WebSocket, Redis, SQLite, crypto/hash,
  concurrencia, plantillas, sesiones y pruebas. Funciones nativas de sistema,
  red, crypto y UI viven en Rust; los módulos `.fa` son la fachada en español y
  no pueden saltarse el sandbox.
- **UI**: la GUI vieja (`importar gui`, Xilem/masonry) fue eliminada. La UI
  vigente es **`std/ui`**, una UI inmediata nativa estilo egui sobre un
  rasterizador software propio, con ventana Win32 (Windows), X11 (Linux) o
  Cocoa (macOS). Se compila con `forja aot`; también existe `forja-gui-rt`
  (`forja-rt-gui`) para ejecutar bytecode con UI fuera de AOT, hot reload TCP
  puerto 7355 (protocolo `FHR1`) y soporte Android (`std/android`, AAR,
  `NativeActivity`, API Java/JNI `com.forja.*`). `forja ejecutar` detecta
  `std/ui` y lanza `forja-rt-gui`; la VM pura no implementa primitivas `_ui_*`.
- **Android**: `library/gui-rt`, scripts `build-android.sh` / `build-aar.sh` y
  plantilla en `library/gui-rt/android/`. `std/android` cubre toast, háptica,
  notificaciones, almacenamiento, permisos, sensores, GPS, biometría, cámara/QR
  y KeyStore. Quedan pruebas en hardware físico para GPS con fix, QR impreso y
  biometría real.
- **Paquetes**: `forja new` crea `forja.json`; `forja add/remove/install`
  gestionan dependencias en `~/.forja/paquetes` y fijan `forja.lock` con
  versión y SHA-256. `forja publish`, `forja yank` y `forja registro-server`
  completan el registry local/HTTP.
- **Tooling**: LSP, DAP para VS Code (`docs/DEBUGGING.md`), REPL, formateador,
  linter, documentador, instalador nativo (`forja instalador`), actualizador,
  benchmarks y CI con jobs de paridad, Android y AAR.

### Garantías, límites y deuda vigente

Según `docs/GARANTIAS.md`, la sintaxis, el AST, la inferencia/chequeo de tipos
y el borrow checker son compilación; los contratos `requiere`/`asegura` y los
invariantes **se comprueban en runtime** cuando `contratos: verdadero` (hay
además `forja contratos` como evidencia acotada, no prueba formal). La VM y el
AOT usan GC conservador; `memoria: sin_gc` y `arena` tienen semánticas
distintas. La paridad VM/JIT/AOT está verificada sobre el corpus, no para todo
programa posible. No hay garantía de terminación, ausencia de pánicos, cotas
de memoria/pila ni corrección formal del backend.

Límites conocidos que un agente debe recordar:

- `await` es azúcar sobre `.unir()` en la VM actual; las funciones
  `funcion asincrona` se ejecutan con hilos/thread pool. No asumir paralelismo
  no bloqueante tipo async Rust.
- `funcion asincrona` se declara con el modificador **después** de `funcion`:
  `funcion asincrona nombre(...)`.
- `seleccionar` y varias primitivas nativas no bajan a la ruta LLVM/AOT; fallan
  con error explícito o quedan en VM. Verificar con `forja llvm`/`forja aot`.
- El tipo `Exacto` (BigDecimal con coeficiente `i128` y escala `u32`) existe,
  pero algunas operaciones compuestas todavía tienen límites de lowering;
  los literales exactos sí conservan los dígitos del fuente.
- `verificar_rangos: falso` desactiva chequeos de índice AOT y convierte un
  índice inválido en comportamiento indefinido; no usarlo para código normal.
- Modo `estricto`: rechaza coerciones implícitas, errores de ownership, move
  de clases/`Opcion`/`Resultado` y algunos valores constantes fuera de rango.
  Fuera de estricto, el modelo es más permisivo y dinámico.
- La documentación del sitio (`docs/src/pages/roadmap.astro`) puede mostrar una
  versión y cifras viejas; el estado verificable es el del repo.

## 3. Léxico y gramática

Programa `.fa`: texto UTF-8. No hay indentación significativa. El punto y coma
es opcional en sentencias y bloques (se ignoran `;` sueltos), salvo en las
declaraciones `funcion externa ...;`, que **requieren** `;`. Las llaves `{}`
delimitan bloques; los paréntesis agrupan condiciones y llamadas.

Comentarios: `//` hasta fin de línea, `/* ... */` de bloque, y `///` de
documentación asociada a la declaración siguiente. `//!` se usa para comentarios
de módulo en el código Rust del proyecto.

Tokens y palabras reservadas principales:

- Declaración/control: `variable`, `var`, `constante`, `const`, `mut`, `si`,
  `sino`, `mientras`, `para`, `repetir`, `romper`/`break`,
  `continuar`/`continue`, `retornar`, `funcion`/`fun`/`func`, `clase`,
  `constructor`, `este`, `nuevo`, `tipo`, `coincidir`, `caso`, `importar`,
  `externo`/`externa`, `prestado`, `asincrona`, `await`, `cuando`.
- Tipos/valores: `verdadero`, `falso`, `nulo`, `Texto`, `Entero`, `Decimal`,
  `Booleano`, `Exacto` (estos últimos son soft keywords: nombres de tipo en
  contexto de tipo, identificadores normales en expresiones).
- Interfaz: `rasgo`, `implementa`, `donde`.
- Contratos: `requiere`, `asegura`, `siempre`, `resultado`, `anterior`.
- Concurrencia: `hilo`, `canal`, `enviar`, `recibir`, `unir`, `seleccionar`,
  `tiempo`, `otro`.
- Builtins reservados: `escribir`, `leer`, `BD`.
- Booleanos cortos `v` y `f` se aceptan como alias de `verdadero`/`falso` solo
  si no existe una variable/parámetro/campo con ese nombre; no son keywords.
- `y` y `o` se reconocen como operadores lógicos en posición de operador, no
  son keywords, así que pueden usarse como nombres de variable.
- `_` es comodín en patrones. `self`, `true`, `false`, `null`, `if`, `else`,
  `while`, `for`, `class`, `fn`, `let` **no** son sintaxis canónica de Forja.

Resumen informal de gramática (no reemplaza al parser):

```text
programa      := declaracion*
declaracion   := [atributos] (variable | constante | funcion | clase | tipo
                 | rasgo | implementa | importar | bloque_control
                 | expresion_sentencia)
variable      := ("variable"|"var") ["mut"] nombre [":" tipo] ["=" expr]
                 | ("variable"|"var") patron "=" expr
constante     := ("constante"|"const") nombre [":" tipo] "=" expr
funcion       := ("funcion"|"fun"|"func") ["asincrona"|"externa"]
                 nombre ["<" tipos ">"] "(" params ")" ["->" tipo]
                 contratos ("{" sentencias "}" | ";")
clase         := "clase" nombre ["<" tipos ">"] invariantes? "{" miembros "}"
tipo          := "tipo" nombre "=" variante ("|" variante)*
rasgo         := "rasgo" nombre ["<" tipos ">"] [":" rasgo_padre] "{" firmas "}"
implementa    := "implementa" rasgo ["<" tipos>] "para" clase "{" metodos "}"
```

Notas de forma: los atributos se escriben con `@` antes de la declaración
(`@test`, `@derive(Mostrar, Igual)`). Las clases admiten campos simples
(`nombre`, `edad`), campos tipados (`variable x: Entero`), métodos con
`funcion`, un `constructor` opcional e invariantes `siempre` antes o dentro del
cuerpo. Los métodos pueden recibir `prestado` / `prestado mut` y los genéricos
se declaran con `<T, U>` (con bounds de rasgo donde el parser/lowering lo
soportan). El `donde` está reservado/limitado: no inventar cláusulas complejas
sin verificar el parser y los tests.

### Literales

- Enteros: `42`, `-10`; se representan como `i64`.
- Decimales: `3.14`, `1e-3`, `1999e-2`; normalmente `f64`, y en contexto
  `Exacto` se conservan coeficiente/escala del texto fuente.
- Texto: comillas dobles con escapes (`\n`, `\t`, `\"`, `\\`, `\{`, `\}`).
  La interpolación es **`${expresion}`**; las llaves sueltas son literales
  (`"JSON: {\"clave\": \"valor\"}"`). Sin `$`, `{nombre}` se imprime tal cual.
- Carácter: comillas simples (`'a'`), tratado como entero en expresiones.
- Booleanos: `verdadero`/`falso` (y `v`/`f` condicionales).
- `nulo`: ausencia de valor, tipo unitario.
- Arreglos: `[1, 2, 3]`, indexables con `[i]`, mutables con `empujar`.
- Mapas: `{"clave": valor}`; las claves se normalizan a texto (una clave
  numérica `1` se accede como `m[1]` o `m["1"]`). `mapa.clave` es azúcar de
  `mapa["clave"]`.
- Constructores de enum: `Variante`, `Variante(expr, ...)`. En el preludio,
  `Ok(v)` / `Error(e)` para `Resultado<T, E>`; `Alguno(v)` / `Ninguno` para
  `Opcion<T>` (se aceptan alias `Some`/`Alguno`/`Algo` y `None`/`Ninguno`/`Nada`
  en el parser, pero el estilo canónico de la stdlib es `Alguno`/`Ninguno`).

## 4. Expresiones y tipos

Precedencia (de mayor a menor): unarios `!`, `no`, `-`, `&`; `* / %`; `+ -`;
relacionales `> < >= <=`; igualdad `== !=`; `&&`/`y`; `||`/`o`; ternario
`cond ? a : b` (asociativo a la derecha). Usar paréntesis ante la duda.

- Aritmética: `+ - * / %`; `/` entre enteros es división entera. `+` concatena
  si hay texto (las conversiones de conveniencia existen en el runtime; en
  código nuevo preferir `a_texto(...)`/`a_entero(...)` explícitos).
- Asignación compuesta: `+= -= *= /= %=`. Asignación simple `=`, indexada
  `a[i] = v` y de campo `obj.campo = v`.
- Lógicos: `&&`/`y`, `||`/`o`, `!`/`no`; cortocircuitan en VM/JIT/AOT según el
  lowering vigente. Evitar confundir `|` (separador de patrones) con `||`.
- Referencias: `&x` préstamo inmutable, `&mut x` préstamo mutable. Un parámetro
  `prestado` no toma ownership; `prestado mut` permite modificarlo y se llama
  con `&mut x`. Regla: varios `&` o un único `&mut`, nunca ambos a la vez.
- Acceso: `obj.campo`, `obj.metodo(args)`, `arr[i]`, `mapa["k"]`,
  `mapa.k`, llamada `f(args)`, y operador de propagación `?` para `Resultado`/
  `Opcion` (desenvuelve `Ok`/`Alguno` o retorna `Error`/`Ninguno`).
- Ternario: `cond ? valor_si : valor_no`.
- Funciones anónimas: `func(x) { retornar expr }` o `funcion(x) { ... }` como
  expresión; se pueden guardar en variables y pasar a funciones de orden
  superior. También se pasa una función nombrada por referencia con
  `&nombre` (patrón usado por `std/colecciones`).
- Llamadas a builtins globales frecuentes: `escribir(...)`, `leer()`,
  `longitud(x)`, `a_mayusculas`, `a_minusculas`, `contiene`, `dividir`,
  `recortar`, `invertir`, `obtener`, `empujar`, `remover`, `empieza_con`,
  `termina_con`, `caracter_en`, `indice_de`, `subcadena`, `reemplazar`,
  `a_entero`, `a_flotante`, `repetir`, `repetir_arreglo`, `unir_elementos`,
  `esperar(...)`. Los métodos equivalentes con punto (`texto.longitud()`,
  `arr.empujar(v)`) son la forma idiomática cuando el receptor es un valor.
  En stdlib, `imprimir`/`imprimir_linea`/`mostrar_error` vienen de `std/io`.
- Métodos fallibles de arreglo: `intentar_reservar(n)`, `intentar_empujar(v)`,
  `intentar_fijar(i, v)` devuelven booleano sin abortar; `intentar_concatenar`
  existe en texto. `std/colecciones` expone variantes `*_seguro` con
  `Resultado`. No confundir con las operaciones normales, que abortan si el SO
  niega memoria.
- Utilidades de test/contrato de salida usadas por el corpus:
  `asegurar_salida("...")`, `proveer_entrada("...")`, `fijar_tiempo(ms)`.
  `asegurar(...)` y `asegurar_igual(...)` vienen de `std/prueba`.

Tipos: `Entero` (i64), `Decimal` (f64), `Texto`, `Booleano`, `Exacto`
(BigDecimal), `nulo`, `Arreglo<T>`, `Mapa<K, V>`, `Resultado<T, E>`,
`Opcion<T>`, `Funcion` para callbacks y cualquier `clase`/`tipo` de usuario.
Las anotaciones son opcionales cuando hay inicializador (`variable x = 1`);
son obligatorias o muy recomendables cuando no lo hay, en firmas públicas y en
fronteras entre módulos. Sin `estricto`, la inferencia es flexible; con
`estricto: verdadero` se vuelve exigente.

## 5. Declaraciones y unidades de programa

### Variables y constantes

```forja
variable edad = 18           // mutable
variable contador: Entero = 0
constante PI = 3.14159       // inmutable
variable mut i = 0           // `mut` se acepta pero es redundante
```

Formas múltiples/destructuring: `variable a, b = [1, 2]`,
`variable (a, b) = par()` o `variable [a, b] = par()`. Un acceso a variable no
declarada o la reasignación de una constante es error de compilación
(`ErrorDePropiedad` en constantes). Los ámbitos son por bloque; el parser
rechaza redeclarar la misma variable en el mismo ámbito.

### Funciones

```forja
funcion dividir(a: Entero, b: Entero) -> Entero
    requiere b != 0, "No se puede dividir por cero"
    asegura resultado <= a, "El resultado excede al dividendo"
{
    retornar a / b
}
```

- Firma: `funcion nombre<T: Rasgo>(params) -> Tipo`, con `prestado` y
  `prestado mut` en parámetros; `fun`/`func` son alias. Sin `->`, el retorno
  se infiere o es `nulo`.
- `retornar expr` devuelve de la función; dentro de un `si` se puede escribir
  `} retornar expr` como abreviatura de `else { retornar expr }`, y
  `} retornar si (cond) { ... }` encadena else-if.
- Funciones recursivas y de orden superior están soportadas. La sobrecarga por
  tipos de parámetros está permitida en el parser; no abusar de ella.
- `funcion externa nombre(args: Tipo) -> Tipo;` declara FFI y **termina en
  `;`**. `externo nombre(...) -> Tipo;` es alias. `importar externa "ruta.dll"`
  (o `.so`) carga la biblioteca; la llamada usa convención C. Para punteros y
  casos avanzados usar `std/ffi`.
- `funcion asincrona nombre(...) -> Tipo { ... }` se invoca y devuelve un
  future; se espera con `future.unir()` o `await future` (en la VM actual
  `await` equivale a `.unir()`). El cuerpo corre en hilos/thread pool reales.
- Contratos: `requiere cond [, "mensaje"]` antes del cuerpo y
  `asegura cond [, "mensaje"]` después; en `asegura` la variable `resultado`
  es el valor de retorno y `anterior(expr)` captura el valor al entrar. Son
  runtime, no demostración estática.

### Clases, objetos y POO

```forja
clase Persona
    // invariantes opcionales: siempre edad >= 0, "Edad inválida"
{
    nombre
    variable edad: Entero

    constructor(nombre, edad) {
        este.nombre = nombre
        este.edad = edad
    }

    funcion saludar() -> Texto {
        retornar "Hola, soy " + este.nombre
    }
}

variable p = nuevo Persona("Ana", 25)
variable q = nuevo Persona { nombre: "Luis", edad: 30 }
```

`nuevo Clase(args)` usa el constructor posicional; `nuevo Clase { campo: valor }`
es la inicialización struct-literal (sin constructor manual, los campos faltan
con `nulo`). `este` referencia la instancia; `siempre` declara invariantes que
se comprueban antes y después de cada método cuando los contratos están activos.
Los campos sin constructor pueden quedar en `nulo`: inicializarlos siempre que
se lean. `@derive(Mostrar, Igual)` genera impresión `Clase { campo: valor }` y
comparación campo por campo (en enums, variante + datos); sin `Igual`, dos
objetos distintos no son `==`.

### Tipos algebraicos y pattern matching

```forja
tipo ResultadoOperacion = Ok(Entero) | Error(Texto)
tipo Color = Rojo | Verde | Azul

variable r = Ok(5)
coincidir (r) {
    caso Ok(v) -> escribir("ok: " + a_texto(v))
    caso Error(msg) -> escribir("error: " + msg)
    caso _ -> escribir("otro")
}
```

`coincidir` admite valores literales, variantes con extracción, patrones
múltiples con `|`, comodín `_` y `otro` como default. La flecha `->` antes del
bloque es opcional según la forma (`caso 1 -> { ... }` o `caso 1 { ... }`);
en un brazo de una sola expresión también se usa `-> expr`. El matching de
rangos (`..`) no está implementado en patrones. `Opcion` se maneja con
`Alguno(v)`/`Ninguno`; `Resultado` con `Ok(v)`/`Error(e)`.

### Rasgos, implementaciones y genéricos

```forja
rasgo Volador {
    funcion volar() -> Texto
}

clase Pajaro {
    nombre
    constructor(n) { este.nombre = n }
}

implementa Volador para Pajaro {
    funcion volar() -> Texto {
        retornar este.nombre + " vuela"
    }
}

funcion identidad<T>(valor: T) -> T { retornar valor }
```

`rasgo` define la interfaz; puede incluir firmas y métodos con cuerpo por
defecto. `implementa Rasgo para Clase { ... }` implementa los métodos. Los
genéricos se declaran con `<T>` en funciones, clases, rasgos e
implementaciones; el parser registra parámetros de tipo y el lowering los
monomorfiza. Existe sintaxis de bounds (`<T: Rasgo>`) y `donde`, pero no asumir
que toda combinación compleja esté soportada sin probarla.

### Módulos e imports

- `importar "modulos/matematica"` (ruta relativa al proyecto, sin `.fa`; se
  acepta sin comillas, pero las comillas son seguras y obligatorias para rutas
  absolutas). La extensión `.fa` se añade al resolver.
- `importar "std/io"`, `importar "std/colecciones"`, etc. cargan módulos de la
  stdlib; `importar "std/ui"` habilita la UI nativa.
- `importar externa "libreria.dll"` carga una biblioteca para FFI.
- Los imports se inlinan en un espacio de nombres común. Si dos módulos
  importados exportan el mismo nombre, la llamada sin calificar es error: usar
  `modulo.funcion(...)`. Cada módulo conserva su propia versión del nombre. Dos
  módulos no pueden declarar la misma clase distinta ni constantes distintas
  con el mismo nombre; las constantes con igual valor sí conviven.
- Las rutas con `..` son rechazadas por el resolvedor (anti path traversal).
- Un archivo `.fa` es un programa de arriba hacia abajo: las sentencias
  sueltas se ejecutan en orden. No hay invocación automática de `main()`. La
  convención de apps es definir `funcion main()` y llamar `main()` al final;
  los scripts simples pueden ejecutar directo sin `main`.

## 6. Control de flujo y concurrencia

- `si (cond) { ... } sino { ... }`, con `sino si` u `o si` para cadenas.
  Las condiciones compuestas usan `&&`/`y`, `||`/`o`, `!`/`no`.
- `mientras (cond) { ... }`.
- `para (variable i = 0; i < n; i = i + 1) { ... }` (estilo C; el patrón
  `i = 0; i < N; i = i + 1` se optimiza a rango en algunos backends).
- `repetir (n) { ... }` repite un bloque una cantidad fija.
- `romper`/`break` y `continuar`/`continue` dentro de bucles.
- `coincidir (expr) { caso patron -> { ... } ... }`.
- `cuando (cond) { ... }` es un bloque observador/reactivo; verificar en el
  backend destino antes de usarlo en código crítico.
- Hilos y canales (CSP, estilo Go):
  ```forja
  variable tx, rx = canal()        // capacidad por defecto (1024)
  variable acotado = canal(64)     // backpressure; canal(0) rendezvous
  variable h = hilo { tx.enviar(42); retornar "listo" }
  variable msg = rx.recibir()      // bloquea
  variable intento = rx.try_recibir() // no bloquea; nulo si vacío
  h.unir()                         // espera y devuelve el resultado
  ```
  `enviar`/`recibir`/`unir` se usan también como métodos (`tx.enviar(v)`,
  `h.unir()`). `seleccionar` multiplexa canales con la sintaxis vigente
  `caso variable = expr { ... }` o `caso canal -> variable -> { ... }`,
  además de `tiempo(ms) { ... }`/`tiempo ms { ... }` y `otro { ... }`.
  Ojo: `seleccionar` no está soportado en la ruta LLVM/AOT según los límites
  conocidos; compilar con `forja aot` solo si se verificó.
- `funcion asincrona` + `.unir()`/`await` y `hilo` comparten el thread pool;
  no hay runtime de futuros no bloqueante completo.
- `BD()` es un builtin de base de datos histórica; en código nuevo preferir
  `std/sqlite` (nativo, sin helper externo) o los módulos de datos de stdlib.

## 7. Orientaciones de estilo y uso

1. **Escribir en español claro** para API, mensajes y nombres de dominio.
   Números, protocolos y formatos externos conservan su nombre canónico
   (`bytecode`, `json`, `http`, `sqlite`, `socket`, `hash`, `token`, etc.).
2. **Preferir `constante` a `variable`** cuando el valor no cambia; usar
   anotaciones de tipo en firmas públicas y en datos que cruzan módulos.
3. **Preferir `Opcion`/`Resultado` a `nulo`** para valores ausentes y errores
   esperables. Usar `?` en cadenas fallibles y `coincidir` para manejar ambos
   casos; no ignorar `Error` silenciosamente.
4. **Contratos como documentación ejecutable**: `requiere` para precondiciones
   del llamador, `asegura` con `resultado`/`anterior(expr)` para invariantes de
   salida, `siempre` en clases. Recordar que son runtime y que pueden fallar en
   producción si se ejecuta con contratos activos.
5. **Ownership explícito en APIs**: usar `prestado` para no mover valores no
   copy y `prestado mut` solo cuando se necesita mutar; documentar si una
   función transfiere ownership. En código común, arreglos y mapas son
   referencias compartidas y no se marcan como movidos.
6. **Estilo de código**: indentación de 4 espacios, una sentencia por línea,
   `snake_case` para funciones/variables, `PascalCase` para clases/tipos/
   variantes, MAYÚSCULAS para constantes globales. `forja formatear` aplica la
   indentación estándar; `forja lint` detecta problemas.
7. **Pruebas**: marcar funciones con `@test` y usar `asegurar`/
   `asegurar_igual` de `std/prueba`; ejecutar `forja probar archivo.fa`. Para
   ejemplos/goldens, usar los contratos de salida del corpus
   (`asegurar_salida`, `fijar_tiempo`, `proveer_entrada`) respetando el formato
   exacto. Un cambio de salida exige actualizar el golden correspondiente de
   forma deliberada, no silenciar la diferencia.
8. **Elegir el motor correcto**: para desarrollo y depuración usar
   `forja ejecutar` (ForjaFast); para medir JIT editar `forja.yaml` con
   `motor: jit`; para binario nativo con UI usar `forja aot`; para bytecode
   autónomo `forja compilar`; para ASM `forja compilar-asm` con
   `arquitectura` en `forja.yaml`. `forja ejecutar` no invoca LLVM.
9. **UI**: escribir apps con `std/ui` en el patrón inmediato:
   `ui.iniciar(...)` → `mientras (ui.abierta()) { ui.cuadro(); widgets...;
   ui.fin_cuadro() }` → `ui.cerrar()`. Respetar `ui.fin_*` de cada contenedor y
   usar `FORJA_UI_HEADLESS=1`, `FORJA_UI_FRAMES`, `FORJA_UI_CAPTURA` para CI.
   No reintroducir la GUI vieja (`importar gui`).
10. **No añadir sintaxis o azúcar sin necesidad**: el lenguaje ya cubre clases,
    genéricos, rasgos, enums, contratos, concurrencia y FFI. Antes de proponer
    una construcción nueva, revisar tokens/AST/parser y tests; si se agrega,
    documentar la forma canónica aquí y en `INSTRUCCIONES.md`.
11. **Respetar la frontera nativo/módulo**: primitivas de sistema/red/crypto/UI
    en Rust (`src/backend_llvm`, `forja-native`, `forja-runtime`), fachadas en
    `library/std/*.fa`. Un módulo `.fa` no puede saltarse el sandbox de red ni
    duplicar seguridad crítica en código interpretado.
12. **CI y submódulos**: cambios en `compiler/forja-syntax`,
    `compiler/forja-types`, `library/*` o `ejemplos` se registran también como
    puntero de submódulo; no usar `git submodule update --remote` porque el
    repo consume commits registrados, no puntas de rama.

## 8. Mapa rápido de archivos

- Lenguaje y parser: `compiler/forja-syntax/src/{token.rs,lexer.rs,parser/,ast.rs}`.
- Tipos y ownership: `compiler/forja-types/`.
- Bytecode/VM/JIT: `compiler/forja-bytecode/`, `compiler/forja-vm/src/vm_fast/`,
  `compiler/forja-vm/src/jit_tiered.rs`.
- Runtime y primitivas: `compiler/forja-runtime/`, `compiler/forja-native/`,
  `src/backend_llvm/runtime.c`.
- Backends: `src/backend_llvm/`, `src/compiler_asm.rs`, `src/transpiler.rs`.
- API y CLI: `src/lib.rs`, `src/tools/forja-cli/`, `src/tools/forja-lsp/`,
  `src/tools/forja-dap/`, `src/tools/forja-repl/`.
- Librería estándar: `library/std/*.fa` (índice en `library/std/README.md`).
- UI y runtimes: `library/gui-rt/`, `scripts/build-android.sh`,
  `scripts/build-aar.sh`.
- Ejemplos por tema y app completa: `ejemplos/` y `ejemplos/tareas/`.
- Documentación de usuario: `README.md`, `COMANDOS.md`, `INSTRUCCIONES.md`,
  `docs/` (sitio Astro), `docs/GARANTIAS.md`, `docs/DEBUGGING.md`.
- Planes y handoffs internos: `plans/` (contexto histórico; no es norma).
- Pruebas: `tests/` (léxico, parser, tipos, ownership, contratos, runtime,
  goldens, paridad, UI, AOT, etc.), `pruebas/`, `benches/`.

## 9. Lista de verificación antes de entregar

- [ ] Leí `LANG_SPEC.md`, `CONVENCIONES.md` y, si aplica, `docs/GARANTIAS.md`.
- [ ] El cambio respeta la sintaxis canónica y no introduce palabras clave o
      formas contradictorias con el lexer/parser.
- [ ] Actualicé tests/goldens y, si cambia la superficie del lenguaje, esta
      especificación y `INSTRUCCIONES.md`.
- [ ] Evalué impacto VM, JIT, AOT y, si toca UI/Android, los scripts/runtimes
      correspondientes.
- [ ] Verifiqué con el comando acotado correspondiente y dejé constancia de lo
      que no pude ejecutar (sin afirmar garantías no comprobadas).
- [ ] No dejé archivos generados, `target/` ni cambios ajenos en el diff.
