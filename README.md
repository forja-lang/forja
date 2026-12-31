<div align="center">

<img src="https://raw.githubusercontent.com/forja-lang/forja-design/main/forge.png" alt="Logo de Forja" width="128">

# Forja (fa)

[![CI](https://img.shields.io/github/actions/workflow/status/forja-lang/forja/ci.yml?style=flat-square&logo=github&label=CI)](https://github.com/forja-lang/forja/actions/workflows/ci.yml)
[![CD](https://img.shields.io/github/actions/workflow/status/forja-lang/forja/cd.yml?style=flat-square&logo=github&label=CD)](https://github.com/forja-lang/forja/actions/workflows/cd.yml)
[![Documentación](https://img.shields.io/badge/docs-forja--lang.github.io-blue?style=flat-square&logo=readthedocs)](https://forja-lang.github.io)

</div>

Forja es un lenguaje de programación educativo moderno con sintaxis y palabras clave completamente en español. Está diseñado para enseñar conceptos de sistemas, teoría de lenguajes de programación y diseño por contrato sin la complejidad sintáctica de Rust. Incluye un compilador nativo (AOT y ensamblador x86-64/ARM64), un compilador al vuelo (JIT *tiered*) para x86-64, un intérprete de bytecode (*ForjaFast*), transpilación a Rust y a WASM, y soporte de interfaces gráficas nativas.

**[Leé la documentación oficial aquí](https://forja-lang.github.io)**

---

## Arquitectura del Compilador e Intérprete

El compilador está partido en **crates por fase**, con dependencias que sólo van hacia abajo
(`tests/frontera_crates.rs` lo verifica). El siguiente diagrama muestra el camino del código
fuente hasta cada entorno de ejecución:

```mermaid
graph LR
    A["Código Fuente (.fa)"] --> B["forja-syntax\ntokens · lexer · parser · AST"]
    B --> C["forja-types\ntipos · préstamos · inferencia"]
    C --> D["forja-hir\nDefId · módulos · desugar"]
    D --> E["forja-ir\nSSA · optimizador · registros"]
    E --> F["forja-bytecode\nopcodes · uops · contratos"]
    F --> G{"Generador de salida"}

    G -->|ForjaFast| H["forja-vm\nintérprete de bytecode"]
    G -->|JIT tiered| I["forja-vm\nJIT x86-64 en caliente"]
    G -->|Ensamblador| K["src/compiler_asm.rs\nx86-64 / ARM64 + gcc"]
    G -->|LLVM IR| L["src/backend_llvm.rs\n.ll + llc"]
    G -->|Transpilador| J["src/transpiler.rs\nRust + rustc"]

    H --> M["forja-runtime + forja-native\nGC · heap · sistema"]
    I --> M
```

> **Entrypoint canónico:** hay una sola ruta de bytecode,
> `compilar_pipeline_completa()` (con imports: `compilar_pipeline_completa_desde()`), que
> delega en el núcleo `compilar_pipeline_nucleo()`; las variantes `…_desde_ir()` y
> `…_desde_ast()` sólo fuerzan el motor de emisión (IR o AST). La transpilación a Rust es
> una ruta independiente que no genera bytecode: `transpilar_a_rust()` y
> `transpilar_a_rust_con_ast()`.
>
> La documentación de arquitectura tiene **una página por crate**
> ([forja-lang.github.io](https://forja-lang.github.io/arquitectura/pipeline/)), no una por
> archivo: el detalle de cada fase vive en el `lib.rs` de su crate.

---

## Sintaxis del Lenguaje por Ejemplo

### 1. Variables, Constantes y Tipos Básicos
```forja
// Las variables son mutables por defecto usando 'variable' o 'var'
variable edad = 18
edad = 19 // Permitido

// Las constantes son inmutables usando 'constante' o 'const'
constante pi = 3.14159
// pi = 3.2 // Error en tiempo de compilación
```

### 2. Control de Flujo (Condicionales y Bucles)
```forja
// Condicional clásico
si (edad >= 18) {
    escribir("Sos mayor de edad")
} sino {
    escribir("Sos menor de edad")
}

// Bucle condicional
variable contador = 0
mientras (contador < 3) {
    escribir("Contador: " + contador)
    contador = contador + 1
}

// Bucle determinado
para (variable i = 0; i < 5; i = i + 1) {
    escribir("Iteración: " + i)
}
```

### 3. Interpolación de Cadenas
Forja interpola expresiones con `${...}`. Las llaves sueltas son caracteres literales:
```forja
variable nombre = "Mundo"
variable edad = 25

// Interpolación con dólar-llave
escribir("Hola ${nombre}, tenés ${edad} años")
escribir("Resultado: ${2 + 3}")

// Las llaves sueltas se imprimen literalmente (útil para JSON/plantillas)
escribir("JSON: {\"clave\": \"valor\"}")
```

### 4. Acceso a Mapas con Sintaxis de Punto
```forja
variable config = {"host": "localhost", "puerto": 8080}

// Acceso con punto (equivale a config["host"])
escribir(config.host)    // → "localhost"
escribir(config.puerto)  // → 8080
```

### 5. Métodos Integrados en Tipos Primitivos
```forja
// Métodos de Texto
variable txt = "hola mundo"
escribir(txt.longitud())       // → 10
escribir(txt.a_mayusculas())   // → "HOLA MUNDO"
escribir(txt.a_minusculas())   // → "hola mundo"
escribir(txt.contiene("mundo"))// → verdadero

// Métodos de Arreglo
variable nums = [1, 2, 3]
nums.empujar(4)
escribir(nums.longitud())      // → 4
```

### 6. Inicialización Struct-Literal
```forja
clase Persona {
    nombre
    edad
}

// Inicialización con llaves (sin constructor manual)
variable p = nuevo Persona { nombre: "Ana", edad: 25 }
escribir(p.nombre) // → "Ana"

// También funciona la forma clásica con constructor
variable q = nuevo Persona("Juan", 30)
```

### 7. Operador Ternario
```forja
variable edad = 20
variable mensaje = edad >= 18 ? "Mayor" : "Menor"
escribir(mensaje) // → "Mayor"
```

### 8. Funciones y Diseño por Contrato (Design by Contract)
Forja implementa el paradigma de diseño por contrato directamente en la firma de las funciones:
```forja
funcion dividir(a: Entero, b: Entero) -> Entero
    requiere b != 0, "No se puede dividir por cero (Precondición)"
    asegura resultado <= a, "El resultado es menor o igual al dividendo (Postcondición)"
{
    retornar a / b
}
```

---

## Consola de Comandos (CLI)

Todos los comandos de la herramienta de consola de Forja aceptan términos y argumentos en español.

### Detección y Configuración Inicial

Para utilizar la herramienta de consola en cualquier directorio, podés configurar un alias o compilar el binario directamente en la carpeta del compilador:

```powershell
# Compilar todas las herramientas en modo optimizado (compilador, depurador, interfaz gráfica y servidor de lenguaje)
PS C:\forja> cargo build --release --features all
```

---

### Referencia de Comandos en Español

| Comando en Consola | Comando Alternativo | Propósito |
| :--- | :--- | :--- |
| **`ejecutar <archivo.fa>`** | `correr` | Compila y ejecuta el script en la máquina virtual *ForjaFast* (por defecto). |
| **`compilar <archivo.fa>`** | `construir` | Genera un ejecutable autónomo nativo: AOT LLVM (`forja aot`) o bytecode de la VM incrustado. Sin transpilación a Rust ni Cargo. |
| **`interactivo`** | `repl` | Inicia la consola de lectura e interpretación línea por línea. |
| **`probar [archivo.fa]`** | `test` | Corre los módulos de prueba unitaria marcados con `@test`. |
| **`medir [iteraciones] <archivo.fa>`** | `benchmark` | Analiza el rendimiento del código (mediciones en frío y en caliente). |
| **`diagrama <archivo.fa>`** | `grafico` | Genera un diagrama en formato Mermaid (.mmd) con la representación del AST. |
| **`formatear <archivo.fa>`** | `fmt` | Aplica una indentación estándar de 4 espacios al código fuente. |
| **`compilar-asm <archivo.fa>`**| `asm` | Genera código de ensamblador nativo para Windows o Linux. |
| **`transpilar <archivo.fa>`** | `transpilador` | Traduce el código de Forja a un proyecto estructurado en Rust. |
| **`documentar <archivo.fa>`** | `doc` | Lee comentarios documentales (`///`) y exporta páginas de ayuda HTML. |
| **`colorear <archivo.fa>`** | `highlight` | Imprime el código fuente con colores ANSI en la terminal. |
| **`nuevo <nombre>`** | `crear` | Crea un nuevo proyecto con estructura estándar y archivos de configuración. |
| **`iniciar`** | `init` | Inicializa un proyecto de Forja en el directorio actual. |
| **`aprender`** | `learn` | Ejecuta el curso y tutorial interactivo del lenguaje. |
| **`explicar <concepto>`** | `explain` | Busca y describe la sintaxis o palabras clave en el glosario. |
| **`palabras`** | `keywords` | Muestra la lista completa de palabras reservadas del lenguaje. |
| **`ayuda`** | `help` | Imprime el manual general de la consola de comandos. |
| **`transmitir <archivo.fa> [host:puerto]`** | `hot-reload`, `recargar` | Envía un parche de hot reload (`FHR1`) al runtime de UI por TCP 7355. |

### Instalador nativo

El instalador es la propia CLI: `forja instalador` (o `forja-setup-<plataforma>`
en las releases) muestra un asistente en la terminal con colores, selección de
componentes y barra de progreso estilo pip. Verifica SHA-256 y cosign, configura
el PATH (y `.fa` en Windows) y se desinstala con `forja desinstalar`.

```powershell
# Windows (el script verifica y ejecuta forja-setup-x64.exe)
irm https://raw.githubusercontent.com/forja-lang/forja/main/scripts/install.ps1 | iex
```

```sh
# Linux (el script verifica y ejecuta forja-setup-linux-x64)
curl -fsSL https://raw.githubusercontent.com/forja-lang/forja/main/scripts/install.sh | sh
```

Con Forja ya instalado:

```bash
forja instalador
```

---

### Configuración: `forja.yaml` (sin flags)

La CLI **no usa flags** (`--x`). Al arrancar, si el directorio de ejecución no tiene `forja.yaml`, se crea con **todas** las claves y sus valores por defecto. Es un lenguaje en español: los booleanos son `verdadero`/`falso` y las opciones también (`rapido`, `maquina`, `ensamblador`, `nativo`).

```yaml
motor: rapido              # rapido | vm | jit | todas
destino: maquina           # maquina | ensamblador | auto (ASM con fallback VM; AOT: forja aot)
estricto: falso            # modo estricto de tipos y ownership
contratos: verdadero       # requiere/asegura/invariantes
pila: falso                # pila de llamadas en errores
matematica_rapida: falso   # aritmética rápida
memoria: ''                # '' | gc | sin_gc | arena (AOT)
memoria: ''                # '' | gc | sin_gc (AOT)
perfil: ''                 # '' | recoger | usar
permitir_red: ''           # hosts del sandbox de red (coma)
permitir_puertos: ''       # puertos del sandbox de red (coma)
max_archivo_mb: 10         # límite del archivo fuente
arquitectura: ''           # '' | x86_64-windows | x86_64-linux | arm64 | riscv64
verificar_formato: falso   # `formatear` sólo verifica
lint_estricto: falso       # `lint`: advertencias = errores
nivel: ''                  # '' | detallado | depuracion | traza
json: falso                # diagnósticos JSON
color: verdadero           # color en la salida
puerto_registry: 8787      # servidor del registry
```

Cambiar el comportamiento = editar ese archivo. Si aparece un flag, la CLI lo avisa y sale con error.

---

### Ejemplos Prácticos de Consola

Aquí se ilustra cómo interactuar con el compilador en un entorno de comandos típico:

#### 1. Ejecutar un Script en la Máquina Virtual
```powershell
# Ejecución estándar (usa la máquina virtual optimizada ForjaFast por defecto)
PS C:\forja> forja ejecutar ejemplos/fundamentos/01_hola.fa

# Ejecutar con el compilador al vuelo (JIT tiered) nativo
# motor: jit  en forja.yaml
PS C:\forja> forja ejecutar ejemplos/fundamentos/01_hola.fa

# (La VM original v1 fue removida en 0.9.0: solo quedan ForjaFast y el JIT.)
```

#### 2. Compilar a un Ejecutable Autónomo Ligero
```powershell
# Compilar script de consola
PS C:\forja> forja compilar ejemplos/fundamentos/05_condicionales.fa condicionales.exe
Ejecutable generado: condicionales.exe

# Ejecutar de forma directa e instantánea sin dependencias
PS C:\forja> .\condicionales.exe
Sos mayor de edad
Buen trabajo!
```

#### 3. Realizar una Medición de Rendimiento (Benchmark)
```powershell
# Comparar el script en los dos motores (ForjaFast y JIT)
# sin número de iteraciones usa 1
PS C:\forja> forja medir 100 ejemplos/algoritmos/40_fibonacci.fa
```

#### 4. Modo Interactivo (Consola de Lectura y Ejecución Directa)
```powershell
PS C:\forja> forja interactivo
Forja v<versión> — Escribí 'salir' para terminar
> variable x = 10
> x = x + 5
> escribir(x)
15
> salir
¡Hasta luego!
```

---

## Salidas de Compilación y Motores de Ejecución

Forja genera distintos destinos a partir del mismo programa. Los dos **motores de ejecución** son el intérprete *ForjaFast* y el JIT *tiered*; el resto son backends de traducción:

| Salida / Motor | Tipo | Notas |
| :--- | :--- | :--- |
| **Transpilado a Rust** | Forja → `.rs` + `rustc` | Rendimiento nativo (mismo backend LLVM de Rust) |
| **Ensamblador Nativo** | `.s` x86-64/ARM64 + `gcc -O2` | Multi-arquitectura |
| **Backend LLVM** | LLVM IR + `llc` | En desarrollo |
| **JIT tiered** | Código máquina x86-64 en caliente | Con fallback seguro a la VM |
| **ForjaFast (VM)** | Intérprete de bytecode | Motor por defecto (NaN tagging + GC) |
| **AOT (`forja compilar`)** | Ejecutable con bytecode incrustado | Autónomo, sin dependencias |

---

## Interfaz gráfica — UI inmediata nativa (`std/ui`)

La GUI de Forja es una **UI inmediata nativa** en `library/std/ui.fa` sobre
primitivas C (`src/backend_llvm/ui.c`) que se compilan junto al programa con
`forja aot`: ventana nativa **multiplataforma** (Win32 en Windows, X11 en Linux,
Cocoa en macOS), doble buffer de 32 bits, rasterizador propio con antialiasing,
atlas de glifos, estilos apilables, imágenes jpg/png/bmp y latencia medida en
ms por cuadro. No necesita Rust, Cargo ni GPU en tiempo de ejecución.

La misma UI se puede ejecutar sin compilar con **`forja-rt-gui`**
(`cargo build -p forja-gui-rt`, crate `library/gui-rt`) y compilar para
**Android** como cdylib `NativeActivity` con `bash scripts/build-android.sh`
(4 ABIs → `dist/android/`), `bash scripts/build-aar.sh` (AAR
`dist/forja-gui-rt-<version>.aar`) y la plantilla `library/gui-rt/android/`.

El runtime incluye:

- `std/ui` embebido en `forja-registry`; scroll táctil/rueda con
  `ui.desplazable()`/`ui.fin_desplazable()`, render Android a **resolución
  nativa** con layout en dp (medidas, formas y fuentes escaladas por densidad,
  sin estirar un búfer lógico), pausa sin CPU, teclado virtual, copia recursiva
  de `assets/`, pantalla de error nativa y logs en vivo.
- **CLI**: `forja ejecutar app.fa` detecta `std/ui` y lanza `forja-rt-gui`;
  `forja compilar` puede empaquetar un stub `forja-rt-gui` + bytecode FBC como
  fallback; `forja-rt --features gui` ejecuta el FBC embebido con el runtime de
  UI.
- **Hot reload TCP 7355**: protocolo `FHR1` + largo `u32` BE + fuente UTF-8;
  corta `ui.abierta()` y reejecuta sin matar el proceso. En Android arranca
  siempre y en escritorio con `FORJA_HOT_RELOAD=1`; se envía con
  `forja transmitir app.fa` (o `hot-reload`/`recargar`, `FORJA_HOT_RELOAD_ADDR`;
  en Android con `adb forward tcp:7355 tcp:7355`).
- **Android**: `ForjaActivity` (`NativeActivity`) + `ForjaPuente.java` (looper
  principal, bombeo del looper de NativeActivity para evitar ANR y espera a que
  la Activity esté resumida/enfocada). El AAR y la plantilla declaran
  `INTERNET`, `USE_BIOMETRIC`, ubicación, `VIBRATE` y `POST_NOTIFICATIONS`.
  `std/android` cubre toast, vibración/háptica, mantener pantalla, orientación,
  notificaciones/canales, almacenamiento, permisos, compartir, abrir URL,
  portapapeles, batería, sensores, GPS (`getLastKnownLocation` +
  `requestSingleUpdate` puntual), biometría (`BiometricPrompt` 28+ con
  credencial del dispositivo como alternativa), cámara/QR (Barcode Scanner o
  ZXing por reflexión) y `guardar_seguro`/`leer_seguro` con Android KeyStore
  AES/GCM.
- **API Java/JNI**: `com.forja.ForjaRuntime`, `ForjaSession`, `ForjaResult` y
  `ForjaError` con sesiones de **VM persistente real** (globales/funciones/heaps
  se conservan), `ejecutar`, `evaluar`, `compilarABytecode`, `ejecutarBytecode`,
  `reset`, `destruir` y callbacks de salida/entrada conectados al `leer()` de la
  VM; 13 símbolos JNI por ABI.
- **Validación**: headless tests de widgets/texto/arreglos/scroll/hot reload
  (`cargo test -p forja-gui-rt`); en Android API 30 se probaron UI táctil,
  hot reload vía CLI + `adb forward`, foto real, decodificación QR con bitmap
  real, sensores, biometría con PIN y KeyStore/almacenamiento/portapapeles
  persistentes (arm64 Tinydroid). Quedan para hardware físico GPS con fix, QR
  impreso y biometría real. CI incluye `android-check` (4 ABIs) y tests de
  `forja-gui-rt` en macOS dentro de `build-and-test`; CD empaqueta el AAR
  (`build-android-aar`).

```bash
# Escritorio
cargo build -p forja-gui-rt --release
./target/release/forja-rt-gui app.fa

# Hot reload
FORJA_HOT_RELOAD=1 ./target/release/forja-rt-gui app.fa &
forja transmitir app.fa

# Android (4 ABIs + AAR; plantilla en library/gui-rt/android/)
bash scripts/build-android.sh
bash scripts/build-aar.sh
```

> **Plataforma (multiplataforma de nacimiento):**
> - **Windows**: ventana Win32 + GDI para rasterizar glifos una vez (al atlas);
>   enlace `-lws2_32 -lgdi32`.
> - **Linux**: ventana X11 (Xlib declarada a mano; **no** hace falta
>   `libx11-dev` para compilar) enlazada contra `libX11.so.6`; glifos e
>   imágenes con `stb_truetype` (fuente DejaVu o `FORJA_UI_FUENTE`) y
>   `stb_image`; enlace `-lm -l:libX11.so.6 -pthread -ldl`. En runtime hacen
>   falta `libX11.so.6` y `fonts-dejavu-core` (o indicar la fuente por variable
>   de entorno).
> - **macOS**: ventana Cocoa/AppKit con Objective-C (el runtime se escribe como
>   `forja_rt.m` automáticamente); glifos e imágenes con `stb_truetype` (fuentes
>   del sistema) y `stb_image`; enlace con los frameworks `Cocoa`,
>   `CoreGraphics` y `CoreFoundation`; el job macOS de `build-and-test`
>   compila y prueba el crate en macOS.
> - **Android**: `libforja_gui_rt.so` sobre `ANativeWindow` con
>   `ForjaActivity`/`ForjaPuente`, render software, densidad, inmersivo,
>   pausa/reanudación, táctil/teclado virtual/scroll, `std/android`, cámara/QR,
>   hot reload 7355 y API Java/JNI (`com.forja.*`). Build con
>   `scripts/build-android.sh` (4 ABIs: arm64-v8a, armeabi-v7a, x86, x86_64) y
>   `scripts/build-aar.sh`.
> - **Todas**: `FORJA_UI_HEADLESS=1` corre sin ventana y dibuja sobre el buffer
>   (para capturas BMP y CI); `forja aot` compila programas de consola y de UI
>   en Windows/Linux/macOS. En CI, `scripts/probar-ui-x11.sh` prueba la ventana
>   X11 real bajo Xvfb con entrada de ratón de `xdotool`. Una app con UI nativa pesa **~150–260 KB**
>   (AOT) y el proyecto tiene 266 paquetes en `Cargo.lock`.

```powershell
# Catálogo completo de widgets + grilla de fotos (AOT nativo)
PS C:\forja> cd demos\ui
PS C:\forja\demos\ui> forja aot widgets.fa widgets.exe
PS C:\forja\demos\ui> .\widgets.exe

# Sin ventana (CI / medición): FORJA_UI_HEADLESS=1 FORJA_UI_FRAMES=300
PS C:\forja> $env:FORJA_UI_HEADLESS="1"; $env:FORJA_UI_FRAMES="300"; .\widgets.exe
```

```forja
importar "std/ui"
si (ui.iniciar("Demo", 900, 600)) {
    mientras (ui.abierta()) {
        ui.cuadro()
        ui.centrar_columna(800.0)
        ui.titulo_ventana("Hola")
        si (ui.boton_clic("Sumar")) { /* … */ }
        ui.fin_cuadro()
    }
    ui.cerrar()
}
```

Documentación completa de widgets, layout (`centrar_columna`, `fila`,
`fila_celdas`, `fila_responsiva`), estilos/temas, imágenes (`ui.imagen`) y
medición: [`demos/ui/README.md`](demos/ui/README.md) y
[`COMANDOS.md`](COMANDOS.md#stdui--ui-inmediata-nativa-aot-widgets-y-latencia-en-ms).

App de ejemplo completa (fuera de `src/`): **[`ejemplos/tareas/`](ejemplos/tareas/README.md)** —
gestor de tareas con login, registro, prioridades, filtros, scroll y
**SQLite nativo** (`std/sqlite`, sin helper externo), con theme **Material 3
Compose** en `m3.fa` y ejecución con el nuevo runtime (`forja ejecutar
ejemplos/tareas/main.fa` / `forja-rt-gui` / Android).

---

## Nativo vs módulos

Forja separa **primitivos nativos** (Rust: sistema operativo, red, crypto, UI,
memoria, rendimiento crítico) de **módulos Forja** (composición pura, API en
español y enseñanza). La regla: la seguridad y el acceso al sistema viven en
nativo; el módulo es la fachada pública y nunca puede saltarse el sandbox.

La frontera nativo/módulo está protegida por [`tests/frontera_crates.rs`](tests/frontera_crates.rs)
(solo dependencias hacia abajo entre crates de `compiler/`). La clasificación
(módulo/función → H/M) la genera `scripts/generar-frontera.py` en
`frontera-modulos.generated.md`, que no se versiona: se regenera cuando cambia
la frontera.
## Estructura del repositorio

Workspace de Cargo con el compilador (`forja`) y sus crates. El repositorio raíz
usa submódulos git para lo que también se consume o publica por separado.

```
compiler/            crates del compilador (todos miembros del workspace)
├── forja/           manifiesto del crate `forja` (el código vive en src/)
├── forja-syntax/    submódulo · tokens, AST, lexer, parser
├── forja-types/     type checker, borrow checker, inferencia
├── forja-errors/    forja-span/   forja-session/   forja-hir/
├── forja-ir/        forja-bytecode/   forja-driver/
├── forja-runtime/   forja-vm/   forja-native/   forja-registry/
└── forja-fmt/       forja-lint/
src/                 código del crate `forja`: API pública, backends, AOT, LSP
├── tools/           forja-cli, forja-repl, forja-lsp, forja-dap
└── bootstrap/       xtask (automatización del repo)
library/             runtimes y librería estándar (`std`/`rt`/`wasm` vía submódulos)
├── std/             librería estándar (módulos .fa, incluye `std/ui` y `std/android`)
├── rt/              runtime de ejecución autónoma (stub de bytecode; feature `gui`)
├── gui-rt/          runtime de UI (`forja-gui-rt`/`forja-rt-gui`), hot reload, Android/AAR y API Java
└── wasm/            playground (compilador a WebAssembly)
tests/ benches/ scripts/ packaging/ forja-linters/ docs/
ejemplos/            submódulo · ejemplos del lenguaje
```

- `library/*`, `compiler/forja-syntax` y `ejemplos` son **submódulos** (repos
  `forja-lang/forja-*`): sus crates los consumen el resto del ecosistema y se
  publican por separado.
- El resto de `compiler/` vive **en el árbol**: sus cambios son atómicos con el
  compilador y no se publican de forma independiente.
- Detalle de clonado, locks y submódulos: [`CONTRIBUTING.md`](CONTRIBUTING.md).

---

## Paquetes, `forja.lock` y FFI

- `forja new` crea el proyecto con `forja.json`; `forja add/remove` editan las
  dependencias y `forja install` las resuelve/instala en la caché global
  (`~/.forja/paquetes/<nombre>/<versión>`) y escribe **`forja.lock`** con la
  versión concreta y el `sha256` del paquete.
- `FORJA_LOCKED=1 forja install` exige que todas las dependencias estén fijadas
  en `forja.lock` (falla si falta o no coincide); `FORJA_ACTUALIZAR=1` refresca
  versiones. El resolvedor de imports prefiere la versión bloqueada/instalada.
- `forja publish` empaqueta/firma y publica en el registry local
  (`~/.forja/registro`); `forja registro-server` sirve el protocolo HTTP y
  `forja yank` retira versiones. Configurando el registry remoto se publica e
  instala por HTTP.
- **FFI / Rust**: `std/ffi` y `funcion externa` funcionan en VM y AOT
  (`forja aot` enlaza las librerías de `importar externa`; `importar externa`
  carga la librería en runtime). `scripts/probar-interop-rust.sh` compila una
  `cdylib` Rust y verifica salida idéntica VM/AOT.
- **Cross-compile**: `forja aot --target <triple>` pasa el target a clang y
  elige los flags de enlace del SO destino (requiere sysroot/headers de clang
  para ese target).

---

## Estado del proyecto

Forja está en desarrollo activo (la versión vigente la marca el badge de arriba y la [última release](https://github.com/forja-lang/forja/releases/latest)). El estado verificable de cada
componente —hecho / en progreso / planeado— vive en el
**[roadmap oficial](https://forja-lang.github.io/roadmap/)**.

- **Motores de ejecución (2):** intérprete *ForjaFast* (`compiler/forja-vm/src/vm_fast/`) y JIT *tiered* (`compiler/forja-vm/src/jit_tiered.rs`).
- **Frontend reutilizable:** crates `forja-syntax` y `forja-types` (lexer, parser, AST, tipos).
- **Salidas:** bytecode (VM/JIT), ensamblador x86-64/ARM64, Rust, AOT (LLVM con `std/ui` en Win32/X11/Cocoa), WASM.
- **Ecosistema:** `library/std` (47 módulos), 293 ejemplos, curso de 30 días, LSP + DAP, GC generacional, registro de paquetes local y releases precompilados.
- **En progreso:** IR real (emisión AST→IR), backend LLVM y registry remoto.
- **Garantías y límites:** qué comprueba el compilador y qué queda solo en runtime está en [`docs/GARANTIAS.md`](docs/GARANTIAS.md).

---

## Benchmarks

Los benchmarks canónicos viven en `benches/`:

```bash
cargo bench --bench perf-regresion   # puerta de CI (ratios vs baseline)
cargo bench --bench compilar-vm      # criterion: compilación y VM
```

El detalle histórico por versión se retiró junto con el submódulo de benchmarks;
la referencia actual es `benches/README.md`.

---

## Licencia y Uso de Marca

*   **Compilador y Herramientas**: Licenciado bajo la **Licencia Pública General de GNU v3.0 (GPLv3)**.
*   **Tus Programas**: Escribir software en Forja no restringe su distribución. **Tus aplicaciones son de tu propiedad exclusiva** y podés elegir la licencia comercial o de código abierto que prefieras.