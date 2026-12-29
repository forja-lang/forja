# Forja — Referencia Completa de Comandos

> Qué garantiza cada chequeo (tipos, contratos, paridad VM/AOT) y qué no:
> [`docs/GARANTIAS.md`](docs/GARANTIAS.md).

## Compilar el compilador

```bash
# Debug
cargo build

# Release (recomendado para benchmarks y uso diario)
cargo build --release

# En Windows con LLVM MinGW
cargo build --target x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
```

## Ejecutar tests

```bash
# Todos los tests
cargo test

# Tests por módulo
cargo test -- lexer
cargo test -- parser
cargo test -- semantics
cargo test -- transpiler
cargo test -- bytecode
cargo test -- vm
```

---

## Comandos del CLI

Siempre usar `cargo run --release --bin forja -- <comando>` para ejecución optimizada.

### `forja <archivo.fa>` — Ejecutar en ForjaFast (default)

Si el primer argumento termina en `.fa`, ejecuta automáticamente en **ForjaFast** 🏆:

```bash
cargo run --release --bin forja -- ejemplos/fundamentos/01_hola.fa
cargo run --release --bin forja -- ejemplos/algoritmos/40_fibonacci.fa
```

### `forja run|ejecutar|correr <archivo>`

Compila y ejecuta con el motor y el destino elegidos en `forja.yaml` (la CLI no usa flags):

| Clave | Valores | Qué hace |
|---|---|---|
| `motor` | `rapido` (default) \| `jit` | Motor de ejecución |
| `destino` | `maquina` (default) \| `ensamblador` \| `auto` | VM o ASM nativo (con fallback a VM). El AOT LLVM es solo `forja aot` |
| `matematica_rapida` | `verdadero` \| `falso` | Aritmética sin checks (sólo benchmarks) |
| `perfil` | `''` \| `recoger` \| `usar` | PGO en VM; en AOT, `usar` habilita memoización guiada por `.forjaprof` para funciones puras calientes |
| `memoria` | `''`/`gc` \| `sin_gc` \| `arena` | AOT: GC conservador, sin recolección, o GC completo al final de cada solicitud HTTP (`std/servidor_web`) |
| `memoria` | `''`/`gc` \| `sin_gc` | AOT: GC conservador o sin recolección (RSS crece) |

```bash
cargo run --release --bin forja -- run ejemplos/fundamentos/01_hola.fa

# Motor JIT: `motor: jit` en forja.yaml
cargo run --release --bin forja -- run ejemplos/fundamentos/07_funciones.fa

# Assembly nativo (requiere gcc): `destino: ensamblador` en forja.yaml
cargo run --release --bin forja -- run ejemplos/fundamentos/01_hola.fa
```

> La **GUI anterior** (`importar gui` / xilem-masonry y `destino: nativo`/`gui`)
> fue eliminada. La interfaz gráfica actual es **`std/ui`** (UI inmediata nativa):
> se compila con `forja aot` y corre con rasterizador software sin GPU sobre
> Win32 (Windows), X11 (Linux) o Cocoa (macOS). Ver la sección `std/ui`.

### `forja build|compilar|construir <archivo> [salida]` — Ejecutable autónomo

Genera un `.exe` autónomo: runtime `forja-rt` + **bytecode** de la VM
incrustado (el AOT nativo con LLVM va por `forja aot` y, con `std/ui`, incluye
la ventana nativa).

```bash
cargo run --release --bin forja -- compilar ejemplos/fundamentos/01_hola.fa hola.exe
# ✅ ⚡ Ejecutable generado: hola.exe (1234 bytes de bytecode)
./hola.exe
# → ¡Hola, mundo desde Forja!
```

### `forja build-asm|compilar-asm|asm <archivo> [salida]` — Assembly nativo (⚡ más rápido)

Compila directamente a assembly x86-64 o ARM64 + `gcc -O2`. Velocidad nativa.
La arquitectura destino sale de `arquitectura` en `forja.yaml`.

> **Alcance:** resuelve los `importar` y poda lo inalcanzable igual que `forja aot`,
> así que los módulos de la stdlib escritos **sólo en Forja** (por ejemplo
> `matematica.mcd`) funcionan. Las funciones de la stdlib que dependen de una
> **primitiva nativa** (`_env`, `_json_parsear`, `_socket_*`, …) no tienen
> equivalente en este backend: la compilación se rechaza con el nombre de la
> primitiva y la alternativa a usar. Para programas con stdlib completa, usá
> `forja compilar` (ejecutable autónomo con bytecode).

```bash
# Detecta la plataforma actual automáticamente
cargo run --release --bin forja -- asm ejemplos/fundamentos/01_hola.fa

# Con nombre de salida (segundo argumento posicional)
cargo run --release --bin forja -- asm ejemplos/fundamentos/01_hola.fa programa.exe

# Arquitectura destino: `arquitectura: arm64` en forja.yaml
cargo run --release --bin forja -- asm ejemplos/fundamentos/01_hola.fa programa
```

Targets disponibles (clave `arquitectura`):

| Valor | Arquitectura | Convención |
|------|-------------|------------|
| `''` | Detección automática | Según SO y CPU |
| `x86_64-windows` | x86-64 | Microsoft x64 (RCX, RDX, R8, R9) |
| `x86_64-linux` | x86-64 | System V (RDI, RSI, RDX, RCX) |
| `arm64` | ARM64 AArch64 | X0..X7, stp/ldp, cbz |
| `riscv64` | RISC-V 64 (RV64GC) | A0..A7, sd/ld, beqz/bnez, ecall |

### Variables de entorno útiles (caché y perfil)

| Variable | Efecto |
|---|---|
| `FORJA_MODULO_CACHE` | Directorio de la caché persistente de módulos AST (por defecto `<temp>/forja-module-cache`) |
| `FORJA_SIN_CACHE_MODULOS` | Desactiva la caché persistente de módulos (si está definida) |
| `FORJA_PERFIL_ARCHIVO` | Ruta al `.forjaprof` que usa la memoización guiada por `perfil: usar` en AOT |
| `FORJA_SIN_CACHE_EXE` / `FORJA_EXE_CACHE` | Desactiva / cambia la caché de ejecutables AOT |
| `FORJA_RUNTIME_CACHE` | Directorio de la caché de objetos del runtime |

### `forja aot|llvm <archivo>` — LLVM IR + ejecutable nativo

Para bajar el LLVM IR y enlazar el ejecutable, Forja busca una herramienta
compatible con LLVM IR (no `gcc`): primero `clang`, después `zig cc` y al final
`cc` si es un alias de clang. Cada candidata instalada se prueba compilando un
`.ll` mínimo; si ninguna pasa, el error explica cuál falló y sugiere instalar
`clang + lld` o `zig`.

Se puede forzar la elección con `compilador:` en `forja.yaml`
(`clang`, `zig`, `cc` o una ruta) o con la variable `FORJA_CC` (tiene prioridad).


Baja el programa a LLVM IR (`runtime.c` + `clang -O3`) o deja el `.ll`. No hay
intérprete ni bytecode embebido: cada primitiva de la stdlib que usa el programa
tiene su equivalente en `runtime.c`, con el contrato de la VM (`-1`/`nulo` en vez
de abortar). `forja aot` es **estricto**: cuando falta una primitiva o el
programa no baja a nativo, la compilación falla con código ≠ 0, dice cuál es el
motivo y **no genera ningún ejecutable** (no hay fallback silencioso a bytecode).
Si necesitás bytecode, usá `forja compilar` o `forja ejecutar`.

Cubierto hoy (medido con `bash scripts/paridad-native-vm.sh`): Forja puro,
`archivo`, `env`, `sistema`, `ruta`, `texto`, `csv`, `toml`, `xhb`, `json`
(serializar y parsear), `hash` (SHA-1/224/256/384/512 + HMAC), `url`, `fecha`,
`aleatorio`, `compartido`, `atomicos`, `perfilado`, `log`, `timer`, `redes`
(TCP, UDP, TLS, HTTP cliente, websocket, **HTTP/2** con frames y HPACK),
`proceso`, `hilos`, `canales` (incluido `seleccionar` y `cuando`), `exacto`
(con `%` y `y`/`o`), escritura de arreglos/mapas/objetos y `a_texto` dinámico.

No cubierto, y por qué:

- **GUI antigua (`std/gui`, xilem/masonry)**: eliminada del repo. La UI actual
  (`std/ui`, inmediata, ventana nativa en Win32/X11/Cocoa) **sí** compila en AOT
  nativo en las tres plataformas; sus ejemplos viven en `demos/ui/` y
  `ejemplos/gui/` (los 27 ejemplos + `sistema/212_alarma` fueron portados).
  `forja ejecutar` (VM) no implementa las primitivas `_ui_*`: correr con
  `forja aot`.
- **SQLite** (`_sqlite_*`): decisión de producto, no se vendoriza el amalgama.
- **Ninguno pendiente de red**: `_socket_aceptar` ya está en el runtime nativo
  (probado con listener TCP + cliente real en AOT). Quedan la GUI vieja y
  SQLite; el servidor H2 nativo ya puede aceptar conexiones.
- **Modelo de valores dinámicos**: `variable a, b = f()` con `-> auto` y tipos
  por casilla necesita que la lectura de una casilla devuelva valor + tag. Hoy
  hay tag por casilla en mapas/arreglos, cajas (`FORJA_T_CAJA`) para valores sin
  tipo y el centinela `INT64_MIN` para `nulo`, pero el tipo se pierde cuando el
  valor pasa por una variable `Entero`.

Diferencias conocidas con la VM (no las ejercita el corpus):

```forja
variable m = {"activo": falso}
variable b = m["activo"]
escribir(a_texto(b))       # VM: falso   nativo: 0  (el tag se pierde al guardar)
escribir(a_texto(0 == falso))  # VM: falso   nativo: verdadero
```

Semánticas que se copian a propósito: `nulo` en una casilla sin tipo viaja como
`INT64_MIN`; `retornar nulo` de una función con puntero devuelve `null` (se
imprime "nulo"); `mapa.campo` lee como `mapa["campo"]`; los mapas se imprimen
con claves ordenadas. Única divergencia deliberada: escribir `mapa.campo = v`
**sí** modifica el mapa, aunque la VM ignore la asignación.

### `std/ui` — UI inmediata nativa (AOT), widgets y latencia en ms

`importar "std/ui"` da una UI inmediata al estilo de egui escrita para la ruta
nativa: cada cuadro el programa describe los widgets, el runtime de C registra
las operaciones y sólo repinta los rectángulos que cambiaron respecto del
cuadro anterior (lista diferencial), sobre un búfer de 32 bits (doble buffer). El
rasterizador es propio y con antialiasing; el texto se compone desde un atlas de
glifos alfa 8 bits por fuente (en Windows GDI sólo se usa una vez por glifo
nuevo; en Linux/macOS lo rasteriza `stb_truetype` la primera vez a partir de una
TTF del sistema). Sin árbol retenido y sin intérpretes: `forja aot` compila la
UI al ejecutable.

```forja
importar "std/ui"
variable contador = 0
si (ui.iniciar("Demo", 900, 600)) {
    mientras (ui.abierta()) {
        ui.cuadro()
        ui.etiqueta("contador: " + a_texto(contador))
        si (ui.boton_clic("+1")) { contador = contador + 1 }
        ui.progreso(contador / 10.0)
        ui.fin_cuadro()
    }
    ui.cerrar()
}
```

- Widgets: `titulo_ventana`, `sub_titulo`, `etiqueta`, `boton_clic`, `casilla`,
  `interruptor`, `radio` + `grupo_radio`, `selector` (desplegable), `pestanas`,
  `campo_texto`, `contrasena`, `texto_largo`, `deslizador`, `numero`,
  `progreso`, `progreso_circular`, `grafico_barras`, `insignia`, `alerta`,
  `separador`, `espacio`, `panel`/`fin_panel`, `tarjeta`/`fin_tarjeta` (alto 0 =
  automático), `fila`/`fin_fila` (flujo natural con envoltura automática),
  `fila_celdas(n)`/`fin_fila` (N columnas iguales), `fila_responsiva(min)`/
  `fin_fila` (columnas de al menos `min` px que se reacomodan solas),
  `centrar_columna(ancho)` (columna centrada), `limitar_ancho(px)` y
  `tema("oscuro" | "claro" | "violeta" | "verde" | "ambar")`.
- Imágenes: `imagen(ruta, ancho, alto)` decodifica jpg/png/bmp con `stb_image`
  en todas las plataformas (cacheada por ruta, 32bpp; sin GDI+) y la escala
  bilineal; `ancho` 0 usa la celda o
  columna y `alto` 0 conserva la proporción. `tarjeta`/`panel` se pueden poner
  dentro de `fila_celdas`/`fila_responsiva`. `demos/ui/widgets.fa` muestra todo
  el catálogo en una pantalla y una pestaña de fotos con grilla responsiva y
  carga progresiva (`FORJA_UI_TAB=1` arranca en Fotos; fotos en
  `demos/ui/fotos/`).
- Estilo apilable: `color_estilo(ranura, r, g, b)` (0 fondo, 1 panel, 2 texto,
  3 texto suave, 4 acento, 5 acento hover, 6 acento activo, 7 borde, 8 campo),
  `medida(ranura, valor)` (0 radio, 1 padding, 2 espacio, 3 tamaño de texto),
  `empujar_estilo()`/`quitar_estilo()`.
- Latencia: `latencia_ms()`, `latencia_promedio_ms()`, `frames()`. Cada
  `fin_cuadro()` mide el cuadro completo (widgets + dibujo + presentación) con
  `QueryPerformanceCounter` o `clock_gettime`.
- Sin display / CI: `FORJA_UI_HEADLESS=1` (sin ventana; dibuja igual sobre el
  búfer en las tres plataformas y permite capturas BMP) y `FORJA_UI_FRAMES=N`
  para cortar solo; `FORJA_UI_SIN_CACHE=1` desactiva el repintado diferencial
  (mide el peor caso, p. ej. cambio de pestaña). La entrada se guiona con
  `mover(x, y)`, `pulsar()`, `soltar()` y `tecla(c)`.
- **Plataforma (multiplataforma)**: ventana nativa en **Windows** (Win32, GDI
  para glifos), **Linux** (X11 enlazando `libX11.so.6`, sin necesitar
  `libx11-dev`) y **macOS** (Cocoa/AppKit en Objective-C: el runtime se escribe
  como `forja_rt.m`). Texto: GDI en Windows, `stb_truetype` con DejaVu o
  `FORJA_UI_FUENTE`/`FORJA_UI_FUENTE_NEGRITA` en Linux, y fuentes del sistema en
  macOS. Imágenes: `stb_image` en todas (jpg/png/bmp), sin GDI+.
  `forja aot` agrega los flags por sistema: `-lws2_32 -lgdi32` (Windows),
  `-lm -l:libX11.so.6 -pthread` (Linux), frameworks `Cocoa`,
  `CoreGraphics`, `CoreFoundation` (macOS). En Linux, para la ventana en
  runtime hacen falta `libX11.so.6` y `fonts-dejavu-core` (o la variable de
  fuente); headless no necesita servidor X.
- Demo y medición: `demos/ui/` (`forja aot demos/ui/main.fa demo.exe` y
  `FORJA_UI_HEADLESS=1 FORJA_UI_FRAMES=300 ./demo.exe`). Tests:
  `tests/native_ui.rs`.
- Peso: un ejecutable AOT con `std/ui` mide ~150–260 KB (~3–4 s de
  compilación; incluye `stb_image`/`stb_truetype` vendorizados), frente a
  ~24,8 MB de la GUI Xilem/Masonry eliminada; `Cargo.lock` bajó de 637 a 263
  paquetes (−58,7 %).

Los ejemplos que difieren por diseño (azar sin semilla, marcas de tiempo, orden
de hilos) están en `scripts/paridad-exclusiones`, cada uno con su motivo.

### `forja-rt-gui <archivo.fa>` — Runtime interpretado de `std/ui` y Android

`forja-rt-gui` ejecuta una app `std/ui` sobre la VM con el mismo backend C que
`forja aot` (sin clang). En escritorio sale del crate `forja-gui-rt`
(`cargo build -p forja-gui-rt`); `forja ejecutar app.fa` lo usa automáticamente
si el fuente importa `std/ui`, y `forja compilar app.fa` cae a un ejecutable
con stub `forja-rt-gui` + bytecode FBC si falla el AOT.

- Scroll táctil: `ui.desplazable()` / `ui.fin_desplazable()`.
- Hot reload TCP 7355 (en Android siempre; en escritorio con
  `FORJA_HOT_RELOAD=1`): `FHR1` + longitud `u32` BE + fuente UTF-8; al recibir
  un parche se corta `ui.abierta()` y se reejecuta la app.
- Android: `bash scripts/build-android.sh` genera las 4 ABIs en
  `dist/android/`; `bash scripts/build-aar.sh` empaqueta
  `dist/forja-gui-rt-<version>.aar`; la plantilla está en
  `library/gui-rt/android/`. Incluye `std/android` (KeyStore AES/GCM,
  sensores, GPS, biometría, cámara/QR, notificaciones, permisos, etc.),
  `ForjaActivity` y la API Java `com.forja.ForjaRuntime`/`ForjaSession`
  (sesiones persistentes, callbacks de salida/entrada, bytecode).

```bash
# Escritorio
cargo build -p forja-gui-rt --release
./target/release/forja-rt-gui app.fa
FORJA_UI_HEADLESS=1 FORJA_UI_FRAMES=3 ./target/release/forja-rt-gui app.fa

# Android (requiere Android NDK; ver scripts/toolchain-android.sh)
bash scripts/build-android.sh
bash scripts/build-aar.sh
# abrir library/gui-rt/android/ en Android Studio
```

### `forja transmitir|hot-reload|recargar <archivo.fa> [host:puerto]`

Envía un parche de código al servidor de hot reload de `forja-rt-gui` (TCP
7355, protocolo `FHR1` + largo `u32` BE + fuente UTF-8). Requiere que la app
esté corriendo con hot reload activo (Android siempre; escritorio con
`FORJA_HOT_RELOAD=1`). El destino por defecto es `127.0.0.1:7355` o
`FORJA_HOT_RELOAD_ADDR`.

```bash
FORJA_HOT_RELOAD=1 ./target/debug/forja-rt-gui mi_app.fa &
forja transmitir mi_app.fa
# ✅ Parche enviado a 127.0.0.1:7355 (1234 bytes)
# adb: forja transmitir mi_app.fa 127.0.0.1:7355
```

### `forja transpile|t|transpilar|transpilador <archivo> [directorio]` — Transpilar a Rust

```bash
cargo run --release --bin forja -- transpilar ejemplos/fundamentos/01_hola.fa
cargo run --release --bin forja -- t ejemplos/clases.fa salida_rs
```

### `forja repl|interactivo [archivo.fa]` — Modo interactivo

Intérprete línea por línea. Las variables persisten entre líneas. El motor sale de
`motor` en `forja.yaml`.

```bash
cargo run --release --bin forja -- repl
# Forja — Escribí 'salir' para terminar
# > variable x = 5
# > x = x + 10
# > escribir(x)
# 15
# > /ayuda      (lista de comandos: /motor, /configurar, /variables, /recargar, /salir)
```

### `forja medir|bench|medicion|benchmark [iteraciones] <archivo.fa>`

Mide tiempos de ejecución: cold (primera ejecución) + hot (promedio de N iteraciones).
El primer argumento numérico son las iteraciones (por defecto 1). Sin flags: el motor
(`motor`), el backend ASM (`destino: ensamblador`) y `matematica_rapida` salen de `forja.yaml`.

```bash
# Medir en el motor configurado, 100 iteraciones
cargo run --release --bin forja -- medir 100 ejemplos/fundamentos/01_hola.fa

# Una sola iteración
cargo run --release --bin forja -- medir ejemplos/fundamentos/01_hola.fa

# Todas las VMs: poner `motor: todas` en forja.yaml
cargo run --release --bin forja -- medir 50 ejemplos/fundamentos/06_bucles.fa

# ASM nativo (requiere gcc): `destino: ensamblador` en forja.yaml
cargo run --release --bin forja -- medir 10 ejemplos/fundamentos/06_bucles.fa

# ForjaFast con fast-math: `matematica_rapida: verdadero` en forja.yaml
cargo run --release --bin forja -- medir 50 ejemplos/algoritmos/40_fibonacci.fa
```

### `forja diagrama|grafico|diagram <archivo>` — Generar diagrama HTML

Genera un HTML interactivo con el árbol AST del código:

```bash
cargo run --release --bin forja -- diagrama ejemplos/fundamentos/01_hola.fa
# Genera: ejemplos/hola_mundo.html
```

### `forja fmt|formatear|format <archivo>` — Formatear código

Aplica formato consistente al código Forja (indentación 4 espacios):

```bash
cargo run --release --bin forja -- fmt ejemplos/fundamentos/01_hola.fa
```

### `forja contratos <archivo.fa>` — Contraejemplos a `asegura`

Busca violaciones de `asegura` por dos vías:
1. **Simbólica acotada:** para funciones lineales sin llamadas (y bucles
   `mientras`/`para`/`repetir` de tope constante desenrollables), propaga
   intervalos desde `requiere` y las condiciones de `si`, y demuestra
   `asegura` (o la refuta) sin ejecutar. Si puede refutarla, falla.
2. **Entradas aleatorias deterministas** (24 como máximo) que cumplen
   `requiere`; si encuentra un contraejemplo lo **reduce** hacia valores más
   chicos.

Subconjunto actual: parámetros `Entero`, cuerpo con variables/asignaciones/
`si`/`retornar` y aritmética lineal (la parte simbólica) o expresiones
soportadas (la aleatoria); el precondicionante debe usar literales,
parámetros, aritmética, comparaciones o lógica. Los `importar` se resuelven
desde la raíz del proyecto (o el directorio del archivo) al ejecutar cada caso;
sólo se estudian las funciones declaradas en el archivo principal. Su código de
nivel superior se ejecuta por candidato (puede tener efectos), pero su salida
no se vuelca al informe.

```bash
forja contratos ejemplos/mi_archivo.fa
```

Salida: `✅ f: N casos sin violar asegura` o
`❌ f(1, 2) viola un contrato: ...`; código de salida 1 si encontró alguno.

### `forja new|nuevo|crear <nombre>` — Crear nuevo proyecto

```bash
cargo run --release --bin forja -- nuevo mi_programa
# ✅ Proyecto 'mi_programa' creado
# cd mi_programa && forja run main.fa

# Estructura generada:
#   mi_programa/
#     main.fa
#     forja.json    (manifiesto: nombre, versión, módulos, dependencias)
#     forja.yaml    (configuración de la CLI)
#     modulos/
```

### `forja init|iniciar` — Inicializar proyecto en directorio actual

```bash
cargo run --release --bin forja -- init
# Crea main.fa, forja.json, forja.yaml y modulos/ en el directorio actual
```

### `forja learn|aprender` — Tutorial interactivo

```bash
cargo run --release --bin forja -- learn
# 🎓 Forja — Aprendé a programar
# Lección 1: Mostrar mensajes
# ...
```

### `forja explain|explicar <palabra>` — Explicar un concepto

```bash
cargo run --release --bin forja -- explicar escribir
cargo run --release --bin forja -- explain funcion
cargo run --release --bin forja -- explicar clase
```

### `forja keywords|palabras|lista` — Listar palabras clave

```bash
cargo run --release --bin forja -- keywords
# 📚 Palabras clave de Forja
#
#   PALABRA         QUÉ HACE
#   ─────────────── ───────────────────────────────
#   escribir        Muestra mensajes en pantalla
#   variable/var    Declara una variable (mutable)
#   ...
```

### `forja highlight|color|colorear <archivo>` — Colorear código en terminal

```bash
cargo run --release --bin forja -- highlight ejemplos/fundamentos/01_hola.fa
# Muestra el código con resaltado de sintaxis ANSI
```

### `forja doc|documentar <archivo>` — Generar documentación desde AST

```bash
cargo run --release --bin forja -- doc ejemplos/fundamentos/10_clases.fa
```

### `forja help|ayuda|--help|-h [tema]` — Ayuda

```bash
cargo run --release --bin forja -- ayuda
cargo run --release --bin forja -- help si
cargo run --release --bin forja -- --help
```

---

### `forja instalador|setup` — Instalador nativo interactivo

Reemplaza a los instaladores MSI/GUI y a los scripts de instalación. Muestra un
asistente en la terminal con colores, elección de carpeta y componentes
(`Core`, `LanguageServer`, `Debugger`, `Runtime`, `Ejemplos`), barra de progreso
estilo pip, verificación SHA-256 y firma cosign (si está instalada), PATH y
asociación `.fa` en Windows.

```powershell
# Windows: bootstrap que descarga, verifica y ejecuta el instalador nativo
irm https://raw.githubusercontent.com/forja-lang/forja/main/scripts/install.ps1 | iex
```

```bash
forja instalador                      # asistente interactivo (ya con Forja)
forja-setup-linux-x64                 # binario standalone publicado en releases
forja-setup-x64.exe                   # equivalente Windows (descargado y ejecutado)
forja desinstalar                     # desinstalación nativa (usa install.json)
forja actualizar componentes lsp,dap   # cambia componentes sin MSI
```

Sin terminal interactiva usa valores por defecto; se puede automatizar con
`FORJA_VERSION`, `FORJA_INSTALAR_DIR`, `FORJA_BIN_DIR`, `FORJA_COMPONENTES`,
`FORJA_SIN_PATH=1` y `FORJA_NO_INTERACTIVO=1`.

## Ejemplos disponibles

```bash
# Básicos
cargo run --release --bin forja -- run ejemplos/fundamentos/01_hola.fa
cargo run --release --bin forja -- run ejemplos/fundamentos/02_variables.fa
cargo run --release --bin forja -- run ejemplos/fundamentos/03_tipos.fa
cargo run --release --bin forja -- run ejemplos/fundamentos/04_operaciones.fa
cargo run --release --bin forja -- run ejemplos/fundamentos/05_condicionales.fa
cargo run --release --bin forja -- run ejemplos/fundamentos/06_bucles.fa
cargo run --release --bin forja -- run ejemplos/fundamentos/07_funciones.fa
cargo run --release --bin forja -- run ejemplos/fundamentos/08_arrays.fa
cargo run --release --bin forja -- run ejemplos/fundamentos/09_strings.fa

# Intermedios
cargo run --release --bin forja -- run ejemplos/fundamentos/10_clases.fa         # POO completa
cargo run --release --bin forja -- run ejemplos/fundamentos/11_mapas.fa          # Diccionarios
cargo run --release --bin forja -- run ejemplos/fundamentos/12_input.fa          # Entrada de usuario
cargo run --release --bin forja -- run ejemplos/fundamentos/13_errores.fa        # Manejo de errores

# Avanzados
cargo run --release --bin forja -- run ejemplos/fundamentos/14_adivina.fa        # Juego: adivina el número
cargo run --release --bin forja -- run ejemplos/fundamentos/15_calculadora.fa    # Calculadora interactiva

# Conceptos
cargo run --release --bin forja -- run ejemplos/ownership/181_ownership.fa         # Ownership y préstamos
```

---

## Benchmarks

Los benchmarks propios están en `benches/` y se ejecutan con Cargo:

```bash
# Puerta de rendimiento (ratios normalizados contra benches/baseline.json)
cargo bench --bench perf-regresion

# Tiempos absolutos de compilación y VM (criterion)
cargo bench --bench compilar-vm
```

Para medir un programa concreto:

```bash
cargo run --release --bin forja -- medir 100 ejemplos/fundamentos/06_bucles.fa
cargo run --release --bin forja -- medir 10 ejemplos/algoritmos/40_fibonacci.fa
```

## Proyectos con módulos

```bash
# Ejecutar proyecto con imports desde el directorio raíz
cargo run --release --bin forja -- run main.fa

# El módulo 'importar modulos/matematica' busca:
#   ./modulos/matematica.fa
```

⚠️ **Seguridad:** Las rutas con `..` (path traversal) son rechazadas automáticamente.

---

## Compilar el Rust generado

```bash
# Si usaste transpile, el .rs se compila con rustc
rustc -O ejemplos/hola_mundo.rs
./hola_mundo
```
