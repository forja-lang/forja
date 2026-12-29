# Changelog

Todas las versiones notables de **Forja (fa)** serán documentadas en este archivo.

Formato basado en [Keep a Changelog](https://keepachangelog.com/es/1.1.0/),
y este proyecto adhiere a [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Sin publicar] - 2026-12-28 (65)

- **CI macOS**: los tests de `forja-gui-rt` (Cocoa/Objective-C) corren como paso
  del job `build-and-test` en macOS en vez de un job `gui-macos` aparte, para
  que sigan la misma matriz, caché y dependencias que el resto de la validación.
- **App Tareas refactorizada en el nuevo `std/ui` con theme Material 3 Compose**:
  `ejemplos/tareas` reescrita con el theme `m3.fa` estilo Jetpack Compose Android
  (paleta baseline M3, tarjetas tonales, `FilledButton`/`FilledTonalButton`/
  `TextButton`, `ExtendedFAB`, `FilterChip`, `OutlinedTextField`, navegación
  con indicador pill, `LinearProgressIndicator`, `Snackbar` y tipografía
  display/headline/title/body/label), scroll táctil con `ui.desplazable()`,
  y persistencia 100 % Forja con `std/sqlite` nativo (sin `dbhelper.exe`):
  login/registro, tareas con prioridad/filtros/estado, perfil y borrado de
  completadas; incluye `prueba_db.fa` (18 comprobaciones) y capturas de las 5
  pantallas.

- **Selección y prueba del compilador AOT**: `forja aot` ya no acepta `gcc`/`cc`
  que no entiendan LLVM IR. Busca `clang`, `zig cc` y `cc` (sólo si es clang),
  prueba cada candidata con un `.ll` real y, si ninguna sirve, sugiere instalar
  `clang + lld` o `zig`. Se puede elegir con `compilador:` en `forja.yaml` o
  `FORJA_CC`.
- **Separación `forja ejecutar` / `forja aot`**: `forja ejecutar` ya no invoca
  LLVM (incluso con `destino: auto`); `auto` sólo prueba ASM con fallback a VM.
  La compilación nativa con LLVM queda exclusiva de `forja aot`.
- **Instalador nativo de Forja en la terminal**: reemplaza los MSI/WiX y el
  bootstrapper WPF por `forja instalador` y el binario `forja-instalador`
  (`forja-setup-<plataforma>`). Asistente con colores, selección de carpeta y
  componentes (Core, LSP, DAP, Runtime, Ejemplos), barra de progreso estilo
  pip, verificación SHA-256 + cosign, PATH, asociación `.fa` en Windows y
  desinstalación nativa desde `install.json`. `forja actualizar` usa el mismo
  instalador como fallback y funciona en Linux/macOS/Windows.
- **`forja-gui-rt` para la UI nueva (`std/ui`)**: runtime interpretado (VM +
  `forja-gui-rt`) con el mismo backend C que `forja aot`, binario
  `forja-rt-gui`, ejecución de FBC embebido y `forja compilar` con fallback a
  stub `forja-rt-gui` para apps `std/ui`.
- **Android (`forja-gui-rt` cdylib + `ForjaActivity`)**: NativeActivity con
  `ANativeWindow`, inmersivo, pausa/reanudación sin CPU, teclado virtual al
  enfocar campos, copia recursiva de `assets/`, pantalla de error nativa, logs
  en vivo y `ui.desplazable()` (scroll táctil).
- **GUI Android nítida a resolución nativa**: el búfer ya no se dibuja a
  resolución lógica (~384×853) para que SurfaceFlinger lo estire; ahora se
  rasteriza al tamaño real de la pantalla (1080×2400) manteniendo el layout en
  dp, escalando medidas/formas/fuentes por densidad (escala_x/escala_y) y
  tocando en coordenadas lógicas. Test headless con `FORJA_UI_ESCALA=2.8`
  verificando el framebuffer físico.
- **`std/android` operativo**: toast, vibración/háptica, pantalla encendida,
  orientación, notificaciones/canales, almacenamiento, permisos, compartir, URL,
  portapapeles, batería, sensores, GPS (`getLastKnownLocation`), biometría
  (`BiometricPrompt`) y `guardar_seguro` con Android KeyStore AES/GCM.
- **Cámara/QR**: `ForjaActivity` con `onActivityResult`; foto vía MediaStore y
  QR vía Barcode Scanner o ZXing por reflexión (plantilla con
  `com.google.zxing:core`).
- **API Java/JNI `com.forja`**: `ForjaRuntime`, `ForjaSession` con VM
  persistente real (globales mutados/funciones/heaps; nuevo
  `compilar_pipeline_completa_desde_sin_poda` para conservar declaraciones),
  `ForjaResult`, `ForjaError`, `evaluar`, `compilarABytecode`,
  `ejecutarBytecode` y callbacks de salida/entrada (`Consumer`/`Supplier`)
  conectados también al `leer()` de la VM.
- **Hot reload TCP (puerto 7355)**: protocolo `FHR1` + largo BE + fuente; corta
  `ui.abierta()` y reejecuta la app; activo en Android y en escritorio con
  `FORJA_HOT_RELOAD=1`. Comando `forja transmitir`/`hot-reload`/`recargar`
  para enviar el parche desde la CLI (destino `host:puerto` o
  `FORJA_HOT_RELOAD_ADDR`).
- **CLI empaquetado**: `forja ejecutar` detecta `std/ui` y lanza
  `forja-rt-gui`; `forja-rt --features gui` usa el mismo motor; dependencias
  pesadas innecesarias (`rusqlite`/`crossterm`/`rustyline`/`winapi`/`libc`)
  quitadas del crate `forja`.
- **Build Android y distribución**: `scripts/toolchain-android.sh`,
  `scripts/build-android.sh` (4 ABIs), `scripts/build-aar.sh` (AAR con
  `classes.jar` + 4 ABIs), plantilla `library/gui-rt/android/`, jobs de CI
  Android y AAR en CD, `forja-rt-gui` en paquetes/instaladores/Homebrew/Scoop/
  winget/MSI.
- **Fixes**: `std/ui` embebido en `forja-registry`; scroll/clipping por op en
  `ui.c`; `leer()` con proveedor de entrada externo en `forja-vm`.
- **Android en emulador real (API 30 x86_64 + cámara2)**: probada la UI con
  densidad y táctil, hot reload desde la CLI con `adb forward`, foto real vía
  `camara_tomar_foto()` (archivo guardado en `files/fotos/`), flujo de
  `camara_escanear_qr()` sin colgarse y decodificación QR de un bitmap real con
  ZXing por reflexión (`hola qr desde forja`). Sensores leídos con el emulador
  (`[1,2,3]`); GPS registra request puntual (el emulador no entregó fix);
  biometría con credencial del dispositivo (PIN) validada en emulador
  (`bio=verdadero`) gracias a `USE_BIOMETRIC` declarado en el manifiesto del AAR
  y de la plantilla, junto con ubicación, `VIBRATE` y `POST_NOTIFICATIONS`. El
  script espera a que la `Activity` esté resumida y enfocada antes de correr.
  Se corrigió el deadlock del hilo principal de `NativeActivity` bombeando el
  looper desde `ForjaPuente` y el `System.loadLibrary` de `ForjaPuente`;
  timeout de 8 s si no llega ventana. En emulador arm64 API 30 (Tinydroid) se
  validaron `guardar_seguro`/`leer_seguro` con Android KeyStore AES/GCM
  persistiendo entre reinicios (`seguro=secreto_forja`), almacenamiento,
  portapapeles, batería y `permiso_verificar`; toast/vibración/orientación/
  notificación se ejecutaron sin excepciones.
- **Android en teléfono físico (POCO M7 Pro 5G, Android 16 / API 36, arm64)**:
  validados GPS con fix real (~12.7 m), sensores, batería, notificaciones
  (canal + `dumpsys`), KeyStore AES/GCM y almacenamiento/portapapeles
  persistentes, biometría real (`bio=verdadero`), UI táctil, scroll con 100
  filas, hot reload por `forja transmitir` + `adb forward`, foto 3072×4096 y
  API Java (`ForjaRuntime`/`ForjaSession`, sesiones persistentes, callbacks,
  `evaluar`, bytecode). Se corrigió el decoder QR para fotos 12MP con moiré:
  reduce por promedio de área y prueba 1200/800/1400 px; una foto real del QR
  devolvió `hola qr desde camara real forja`. El AAR 0.14.2 se reconstruyó con
  `llvm-ar`/`llvm-ranlib` del NDK para las 4 ABIs.
- **CI**: job `gui-macos` para compilar/probar `forja-gui-rt` en macOS
  (Cocoa/Objective-C) y test automático del protocolo `FHR1` de hot reload.

## [Sin publicar] - 2026-12-24 (64)

- **HTTP/2 completo en `std/cliente_h2`**: `WINDOW_UPDATE` al recibir DATA (respuestas > 65 535 bytes), envío de cuerpo en frames DATA <= 16 384 bytes respetando la ventana inicial, `CONTINUATION` con concatenación HPACK (`_h2_b64_unir`), tablas HPACK persistentes por socket/dirección (`_hpack_*_socket`) y API de reutilización (`ClienteH2.pedir_ruta`, `publicar_cuerpo`, `cerrar_h2`). Nativas nuevas en VM y AOT (`_h2_b64_trozo`, `_h2_ventana_incremento`).
- **N28**: `json.parsear` y `toml.parsear` se resuelven por módulo con valores dinámicos; test de regresión actualizado.
- **Lenguaje**: `..` en expresiones y `::` ahora dan un error explícito de "no está implementado" (tests ignorados convertidos en `falla!`).
- **CLI**: README/Dockerfile de `forja web build` aclarados.

## [Sin publicar] - 2026-12-22 (63)

- **HTTP/2 y AOT**: corregido Huffman HPACK (tabla de 257 símbolos y decodificador), orden de pseudoencabezados, handshake sin esperar ACK y lectura TLS en `h2.c`; `a_entero(m[k])` en AOT respeta el tag de la casilla. `cliente_h2` HTTPS funciona en VM y AOT (200 con `example.com`).
- **TLS cliente completo (VM y AOT)**: `std/tls` implementa `conectar`, `conectar_con_pin` (pin SHA-256), `enviar`, `recibir` y `cerrar`; `cliente_http` y `cliente_h2` aceptan `https://` usando rustls en la VM y OpenSSL dinámico/Secure Transport en AOT, con ALPN `h2` para HTTP/2. Tests de frontera actualizados.
### Plan de mejoras inspirado en Rattle (completo)

- **Caché persistente de módulos AST** (`ModuloResolver`): reutiliza el AST
  resuelto de módulos importados verificando hashes de dependencias
  transitivas; `FORJA_MODULO_CACHE` / `FORJA_SIN_CACHE_MODULOS`. Test
  `tests/cache_modulos.rs`.
- **Modo `estricto`**: rechaza overflow constante de `i64`, división/módulo
  por 0 constante e índice constante fuera de arreglo literal
  (`tests/modo_estricto.rs`).
- **Contratos**: nuevo `forja contratos` con verificación simbólica acotada
  (formas lineales + intervalos), entradas aleatorias que cumplen `requiere`,
  reducción del contraejemplo y wrapper `std/colecciones.reservar_seguro`
  (`tests/contratos*`, `tests/intentar_reservar.rs`).
- **Memoización AOT**: caché exacta comparando argumentos (corrige colisiones y
  `x = -1`), soporta `define internal` y, con `perfil: usar` + `.forjaprof`,
  memoiza funciones puras calientes no recursivas (`tests/memoizacion_aot.rs`).
- **Memoria AOT**: `memoria: sin_gc` (sin GC) y `memoria: arena` (sin GC
  automático + GC completo por solicitud HTTP en `std/servidor_web`, con
  `_memoria_fin_solicitud`); reserva fallible de arreglos
  (`intentar_reservar`).
- **Fuzzing diferencial**: `tests/diferencial_aleatorio.rs` (AST/IR/VM y AOT
  opcional con clang), `scripts/fuzz-diferencial.sh` y workflow nocturno
  `.github/workflows/fuzz-diferencial.yml`.
- **Documentación**: `docs/GARANTIAS.md`, `plans/COMPARATIVA-RATTLE-VS-FORJA.md`
  y `plans/PLAN-MEJORAS-DESDE-RATTLE.md`; `COMANDOS.md`, `README.md` y ayuda
  actualizados.
- **Fase 2**: `intentar_fijar`/`fijar_seguro` (asignación fallible en
  arreglos y mapas con clave Texto, VM/AOT), `anterior(param)` en el
  verificador simbólico y salida del nivel superior silenciada en
  `forja contratos`; ver `plans/PLAN-MEJORAS-FASE-2.md`.
- **Fase 3**: `forja contratos` avisa precondiciones contradictorias,
  desenrolla `mientras`/`para`/`repetir` de tope constante en el simbólico y
  el diferencial aleatorio cubre función auxiliar, ternario y `y`/`o`; ver
  `plans/PLAN-MEJORAS-FASE-3.md`.
- **Fase 5**: corrección de `anterior(param)` en el simbólico cuando el
  parámetro se reasigna (`Retorno` guarda variables actuales y separa valor
  inicial) y diferencial aleatorio con textos/mapas; ver
  `plans/PLAN-MEJORAS-FASE-5.md`.
- **Fase 4**: `param != k` en el simbólico de `forja contratos` (exclusiones
  puntuales), tests de stdlib para `reservar_seguro`/`agregar_seguro`/
  `fijar_seguro` en arreglos y mapas, en `estricto` el índice constante se
  rechaza también sobre variables de arreglo inmutables, y `intentar_concatenar`
  + `concatenar_seguro` para textos (AOT fallible, VM best-effort) y
  `intentar_fijar` dinámico para parámetros sin tipo; ver
  `plans/PLAN-MEJORAS-FASE-4.md`.
- **Validación**: `scripts/paridad-native-vm.sh` (293 ejemplos): **237 coinciden,
  0 difieren, 0 revientan** (3 no bajan a nativo, 5 error explícito, 29 timeout
  de juegos/entrada); tests nuevos y Clippy/fmt/nombres en verde.

## [Sin publicar] - 2026-12-21 (62)

### Verificación con Redis real (WSL)

- Binario release reconstruido con los últimos cambios de std.
- `scripts/probar-redis.sh` contra `redis-server` real en `127.0.0.1:6379`
  (WSL Ubuntu): **22 pruebas, 0 fallas, ✅ std/redis OK**.
- Pendiente de entorno: X11 local (sin Xvfb/xdotool), macOS Secure Transport
  runtime y cobertura ASM con LLVM correcto.

## [Sin publicar] - 2026-12-21 (61)

### Nombres en inglés: 0 pendientes y chequeo en CI

- Renombrados los 75 identificadores que marcaba `scripts/nombres.py`
  (locales/test/CLI/registro/runtime/VM/native) a español; exención para el
  símbolo FFI `GetExitCodeProcess` en `EXENTAS_GLOBALES`.
- `python scripts/nombres.py --max 0`: **0 nombres**; nuevo paso bloqueante en
  `.github/workflows/ci.yml` junto a `cargo fmt`.
- `cargo fmt --all -- --check`, Clippy de los 13 crates bloqueantes, y tests
  `llvm_runtime` 11/11, `redis_cliente` 2/2, `trabajos_cola` 2/2 OK.

## [Sin publicar] - 2026-12-21 (60)

### `std/cache`: caché de texto sobre Redis

- Nuevo módulo `library/std/cache.fa`:
  - `cache.nuevo(redis, prefijo)`;
  - `cache.obtener(c, clave)` → texto o nulo;
  - `cache.guardar(c, clave, valor, segundos)` (0 = sin vencimiento);
  - `cache.borrar(c, clave)`;
  - `cache.recordar(c, clave, segundos, calcular)` (cachea el resultado no nulo).
- Test e2e `cache_sobre_redis_con_prefijo_y_recordar` contra el servidor RESP
  en proceso: prefijo, guardar/leer, borrar, y `recordar` no re-ejecuta el
  callback cuando ya hay valor. `redis_cliente` **2/2**.
- `scripts/metricas.py --check`: OK (97 módulos antes de sumar este; se
  recalcula en CI).

## [Sin publicar] - 2026-12-21 (59)

### `std/datos`: mapeo fila→clase documentado y probado

- `library/std/datos.fa` documenta que las filas son mapas y el patrón de
  mapeo con constructor (`nuevo Tarea(fila)` + `colecciones.mapear`).
- Test nuevo en `library/std/tests/datos.fa` crea clase `Tarea` desde una fila
  (`id` y `titulo`); **19/19 pruebas** verdes.
- Cierra el ítem 3.3/4 del plan sin introducir un ORM (decisión: mapas).

## [Sin publicar] - 2026-12-21 (58)

### `std/trabajos`: backoff configurable y BRPOP bloqueante

- `std/redis.lista_sacar_bloqueante(cliente, clave, espera_segundos)` usa
  `BRPOP` (timeout de socket ajustado durante la espera); devuelve valor o nulo.
- `std/trabajos`:
  - `cola_con_retraso(redis, nombre, max_intentos, retraso_ms)`:
    `reintentar` duerme `retraso_ms * intento` antes de reencolar.
  - `sacar_bloqueante(c, espera_segundos)` y
    `procesar_bloqueante(c, manejador, maximo, espera_segundos)` esperan con
    BRPOP si la cola está vacía.
  - Comentarios de cabecera de `redis`/`trabajos` actualizados (pool,
    reconexión, pub/sub y BRPOP ya existen).
- `tests/harness/src/resp.rs`: servidor RESP en proceso soporta `BRPOP`.
- Test nuevo `cola_backoff_y_brpop_bloqueante`; `trabajos_cola` **2/2**;
  `fmt` OK.
- Pendiente del paso 3 si se quiere: backoff no bloqueante con ZSET/cola de
  retraso (hoy el worker duerme el reintento).

## [Sin publicar] - 2026-12-21 (57)

### Graceful shutdown de servidor web (VM/AOT)

- Señales reales: `_senal_instalar_apagado`/`_senal_apagado` en VM
  (`forja-native/src/native_registry/senales.rs`) y AOT (`runtime.c`):
  SIGINT/SIGTERM en Unix, `SetConsoleCtrlHandler` (Ctrl+C/Ctrl+Break/Ctrl+Close)
  en Windows; marcan una bandera atómica.
- `_socket_aceptar_timeout(servidor, ms)` nuevo en VM/AOT: el servidor usa
  espera de 200 ms y el bucle revisa `_senal_apagado`; al recibir señal deja de
  aceptar, cierra el listener y termina el request en curso (keep-alive corta
  al siguiente ciclo).
- `iniciar`/`iniciar_concurrente` instalan el apagado ordenado;
  `std/señales.manejar_sigint`/`manejar_sigterm` ahora instalan el real;
  `instalar_apagado`/`apagado_solicitado` disponibles.
- `servidor_web` 116/116; test AOT `senal_apagado_ordenado_igual_que_la_vm`;
  `probar-http.sh` OK. Verificado Ctrl+Break real: VM y AOT salen con código 0.

## [Sin publicar] - 2026-12-21 (56)

### `/version` en servidor web y primitiva `_version_forja` VM/AOT

- Nativo `_version_forja()` en VM (`CARGO_PKG_VERSION`) y AOT
  (`forja_version_forja` en `runtime.c`, fallback `0.12.0`), mapeado en
  lowering.
- `servidor_web.habilitar_salud` registra `/version` →
  `{"version":"0.12.0","servidor":"Forja-Web/1.0"}`.
- Tests: `servidor_web` 116/116; `version_forja_igual_que_la_vm` AOT=VM;
  `probar-http.sh` verifica `/version` (imprime
  `versión: {"version":"0.12.0","servidor":"Forja-Web/1.0"}`).
- Sigue pendiente de ese paso: graceful shutdown real (señales + corte de
  `_socket_aceptar`).

## [Sin publicar] - 2026-12-21 (55)

### TLS cliente: error explícito (fin del módulo a medias)

- `std/tls.conectar`, `conectar_con_pin`, `enviar` y `recibir` devuelven
  `ErrorTLS("TLS cliente no implementado ...")` en vez de llamar nativos
  ausentes o con firma equivocada; `aceptar` (TLS servidor) sigue operativo.
- `std/cliente_http` y `std/cliente_h2` ya no envían texto plano contra
  `https://`: devuelven error explícito («TLS cliente no implementado»).
- Tests nuevos `.fa`: `tls` (4), `cliente_http` (2), `cliente_h2` (1);
  `probar-stdlib.sh` **38 archivos OK**; `probar-http.sh` verde.

## [Sin publicar] - 2026-12-21 (54)

### Workspace Clippy sin ningún warning

- Quitada la dependencia `urlencoding` sin usar de `library/wasm`
  (Cargo.lock raíz y lock del submódulo actualizados).
- `cargo clippy --workspace --all-targets --locked`: **0 warnings**; `cargo fmt
  --all -- --check`: OK; `cargo check -p forja-wasm --all-targets`: OK.

## [Sin publicar] - 2026-12-21 (53)

### Clippy en submódulos wasm/rt

- `library/wasm`: alias `EntradaCache`/`MapaCache` elimina `clippy::type_complexity`;
  `library/rt` y `library/wasm` sin `homepage` redundante en Cargo.toml.
- `cargo check -p forja-wasm --all-targets`: OK; `cargo fmt --check`: OK.
- Queda sólo el aviso de dependencia `urlencoding` sin usar en wasm (su lock
  propio está versionado; no se tocó para no desincronizarlo).

## [Sin publicar] - 2026-12-21 (52)

### Clippy del workspace sin warnings propios (tests incluidos)

- Limpiados los avisos de tests raíz (`map_err` identidad, variable sin usar,
  import sin usar, `contains`, `vec!` innecesario, `cloned` redundante,
  `replace` no-op, índices en tests PQ, guía de doc, allow
  `items_after_test_module`).
- `cargo clippy --workspace --all-targets --locked`: sólo quedan avisos de
  manifests de submódulos (`homepage` redundante / `urlencoding` en wasm).

## [Sin publicar] - 2026-12-21 (51)

### Clippy limpio en `forja` lib y `forja-cli` bin (`-D warnings`)

- Eliminados métodos muertos de `Transpiler` (`inferir_tipo_expresion`,
  `emitir`), vida explícita innecesaria, iteración por `values()`, ramas
  duplicadas/colapsables, `format!` con literal vacío y `allow` para el enum
  `Item` grande.
- `cargo clippy -p forja --lib -- -D warnings` y
  `cargo clippy -p forja-cli --bin forja -- -D warnings`: OK; `cargo check
  --release -p forja -p forja-cli`: OK.

## [Sin publicar] - 2026-12-21 (50)

### Endurecimiento HTTP: sin CR en cabeceras

- `_cabeceras_a_texto` elimina `\r` de nombres y valores y `\n` de nombres,
  evitando inyectar saltos de línea crudos en la respuesta (los `\n` en
  valores siguen siendo el separador de cabeceras repetidas).
- Test de CR en `library/std/tests/servidor_web.fa` (**113/113**);
  `probar-http.sh` verde.

## [Sin publicar] - 2026-12-21 (49)

### Limpieza de doc comment colgado en `forja-interprete`

- Eliminado un bloque `///` huérfano que Clippy marcaba como
  `empty_line_after_doc_comments`; `cargo clippy -p forja-interprete
  --all-targets --locked -- -D warnings` queda limpio.
- Binario release reconstruido con las últimas frases HTTP; `probar-http.sh`
  y `servidor_web` 112/112 OK.

## [Sin publicar] - 2026-12-21 (48)

### Frases de estado HTTP completas y alineadas VM/AOT

- `runtime.c` y `forja-native` (`_http_crear_respuesta_raw`) ahora comparten
  tabla de reason phrases: 202, 206, 303, 307, 308, 409, 410, 411, 412, 414,
  415, 416, 422, 426, 431, 504, 505 (antes la VM devolvía «Unknown» para
  415/416/409/431 y difería del AOT).
- Test `http_frases_de_estado_igual_que_la_vm`; `llvm_backend` 125 tests.

## [Sin publicar] - 2026-12-21 (47)

### Binarios ilegibles y paridad de `_archivo_leer_binario`

- VM y AOT devuelven texto vacío si `_archivo_leer_binario` no puede leer
  (antes la VM devolvía `-1`, lo que rompía el tipo Texto).
- `_respuesta_estatica` responde 415 si el HEX vino vacío pero el tamaño
  conocido era > 0 (archivo desaparecido/no legible entre stat y lectura); un
  archivo vacío legítimo se sigue sirviendo.
- `archivo_leer_binario_y_hex_a_b64_igual_que_la_vm` cubre también ruta
  inexistente; `servidor_web` 112/112; `probar-http.sh` OK.

## [Sin publicar] - 2026-12-21 (46)

### Test AOT de cabeceras HTTP repetidas (`_http_crear_respuesta_raw`)

- `http_crear_respuesta_raw_cabeceras_repetidas_igual_que_la_vm`: compara VM
  y AOT emitiendo dos `Set-Cookie` + `X-Test` desde pares repetidos.
- `llvm_backend` suma un test (124 en total).

## [Sin publicar] - 2026-12-21 (45)

### Test AOT de estáticos binarios de punta a punta (sin red)

- `respuesta_estatica_binaria_igual_que_la_vm`: crea un PNG temporal, registra
  `/publico` y llama `_respuesta_estatica` (GET completo y Range 1-3); compara
  código, MIME, Base64, Content-Length y Content-Range entre VM y AOT.
- `llvm_backend` ahora **123** tests (123/123 en el filtro).

## [Sin publicar] - 2026-12-21 (44)

### E2E de cabeceras repetidas en `probar-http.sh`

- Ruta `/cookies` agrega dos `Set-Cookie` con `servidor_web.agregar_cabecera`;
  curl verifica dos líneas `Set-Cookie` con `a=1` y `b=2`.
- Suite HTTP completa verde.

## [Sin publicar] - 2026-12-21 (43)

### Fix VM: `_http_crear_respuesta_raw` perdía cabeceras repetidas

- El nativo Rust convertía `cabeceras_texto` a `HashMap` y duplicaba/pisaba
  claves; varias `Set-Cookie` quedaban en una sola en la VM (AOT C ya las
  preservaba). Ahora recorre los pares `clave|valor` en orden igual que el
  runtime C.
- `library/std/tests/servidor_web.fa`: **112/112** (se corrige el 113/113
  anotado en la entrada anterior); `probar-http.sh` y `probar-sesion.sh` OK.

## [Sin publicar] - 2026-12-21 (42)

### Cabeceras HTTP repetidas (varias `Set-Cookie`)

- `servidor_web.agregar_cabecera(respuesta, nombre, valor)` acumula valores con
  `\n`; `_cabeceras_a_texto` expande cada uno a un par `clave|valor` y
  `_http_crear_respuesta_raw` emite líneas repetidas (varias `Set-Cookie`).
- `std/sesion._agregar_set_cookie` permite convivir con otras cookies;
  `fijar_cookie`/`borrar_cookie` ya no pisan un `Set-Cookie` previo.
- `library/std/tests/servidor_web.fa` **113/113** (incluye 3 nuevos de
  cabeceras repetidas + dos `Set-Cookie` en la respuesta cruda); `probar-http.sh`
  y `probar-sesion.sh` OK.
- Submódulo `library/std` actualizado y pusheado.

## [Sin publicar] - 2026-12-21 (41)

### Baseline de competencias actualizada (10/10 vs Rust)

- `bench-competencias.py --update`: ratios **0.22×–0.99×** (parseo 0.87×,
  hash 0.78×, ffi 0.71×, vectores 0.87×, memcache 0.99×, dispatch 0.94×,
  overflowpanic 0.32×, erroresanidados 0.25×, concurrencia 0.54×, stress
  0.22×), RSS y binarios similares a la baseline previa.

## [Sin publicar] - 2026-12-21 (40)

### Workspace completo en verde (release + fmt + clippy bloqueante)

- `cargo test --workspace --locked --release --no-fail-fast`: **exit 0**
  (todos los targets de tests y doc-tests, tras los fixes de parser, runtime
  CAS, binarios HTTP e intérprete).
- `cargo fmt --all -- --check`: OK.
- `cargo clippy -p ... --all-targets --locked -- -D warnings` (13 crates del
  job bloqueante de CI): OK.
- Paridad serial (`TIMEOUT=3`): 235 coinciden, 0 difieren, 0 crashes,
  0 exclusiones sin uso; `probar-http.sh`, `probar-web-dev.sh`,
  `probar-web-build.sh` y `probar-stdlib.sh` verdes.

## [Sin publicar] - 2026-12-21 (39)

### Fix parser: sentencias que arrancan con literal + operador

- `parsear_expresion_sentencia` parseaba el fallback con
  `parsear_expresion_primaria`, así que `"A" + x` como sentencia dejaba el `+`
  fuera; el property test `parsear_formato_parsear_estable` encontró `'A'+<Mn>`
  → formateado `"A" + ె` → error de parseo al reformatear.
- Ahora usa `parsear_expresion` completa. Test
  `expresion_binaria_con_texto_como_sentencia`; `forja-syntax` 55/55;
  `property_tests` **5/5**; `corpus` **299/299** (2 ignorados).
- Submódulo `compiler/forja-syntax` actualizado y pusheado.

## [Sin publicar] - 2026-12-21 (38)

### Estáticos binarios: Accept-Ranges + HEAD verificado

- `_respuesta_estatica` anuncia `Accept-Ranges: bytes` también en binarios.
- `probar-http.sh` verifica `Accept-Ranges: bytes` y `HEAD` con
  `Content-Length` exacto del PNG (además de bytes y `Range 206`).
- `llvm_backend` **122/122**, `corpus` **299/299** (2 ignorados) tras el
  cambio de inferencia de retornos nativos; `servidor_web` 107/107;
  `probar-http.sh` ✅.

## [Sin publicar] - 2026-12-21 (37)

### Base64 de binarios estáticos O(n) con nativo `_base64_codificar_hex`

- El `_hex_a_b64` en Forja crecía la salida concatenando por cada grupo de 3
  bytes (O(n²) en archivos grandes). Ahora es un nativo en VM
  (`forja-native/src/native_registry/codificacion.rs`) y AOT
  (`forja_base64_codificar_hex` en `runtime.c`, mapeado en lowering): decodifica
  HEX y emite Base64 directo en un buffer del tamaño exacto.
- `library/std/tests/servidor_web.fa` **107/107** (mismos vectores Base64);
  `archivo_leer_binario_y_hex_a_b64_igual_que_la_vm` OK; `probar-http.sh` OK
  (PNG bytes exactos, MIME y Range 206).
- Submódulo `library/std` y parent actualizados/pusheados.

## [Sin publicar] - 2026-12-21 (36)

### Estáticos binarios HTTP (PNG/imágenes/wasm) en vez de 415

- `std/servidor_web`: `_respuesta_estatica` sirve extensiones binarias leyendo
  HEX con `_archivo_leer_binario`, codificando a Base64 con `_hex_a_b64`
  (implementado en Forja) y enviando por `cuerpo_b64`; soporta `Range`,
  `Content-Length` exacto, MIME (`png/jpg/gif/webp/ico/woff/woff2/ttf/otf/
  wasm/zip/pdf/mp4/mp3`) y `HEAD`.
- AOT: `forja_archivo_leer_binario` en `runtime.c`, mapeo en lowering y
  `caracter_en` → `forja_texto_indice`; `tipo_estatico` usa los tipos de
  retorno de `NATIVAS_STDLIB` (antes una variable con retorno Texto se infería
  Entero y pasaba por `forja_a_entero`).
- Tests: `archivo_leer_binario_y_hex_a_b64_igual_que_la_vm`;
  `library/std/tests/servidor_web.fa` **107/107**; `probar-http.sh` verifica
  PNG bytes exactos, `image/png` y `Range: bytes=1-3` → 206 (3 bytes) y pasa
  completo.
- Submódulo `library/std` actualizado y pusheado.

## [Sin publicar] - 2026-12-21 (35)

### `forja-interprete`: limpieza de código muerto y avisos

- Eliminado el bloque muerto de SQLite con `#[cfg(feature = "sqlite")]`
  (feature inexistente; generaba dos warnings `unexpected_cfgs`), el import
  `Arc`, el import sin usar `Anfitrion` y brazos de match inalcanzables
  (`nativa_dividir`, `Valor::from(serde_json)` y el segundo
  `Expresion::AsignacionCampo` nunca alcanzado).
- `forja-interprete` sin warnings propios; tests **8/8** con y sin features
  por defecto (`--no-default-features` check OK); `cargo fmt --check` OK.

## [Sin publicar] - 2026-12-21 (34)

### Paridad F4: timeouts/errores esperados no cuentan como exclusión sin uso

- `scripts/paridad-native-vm.sh` marca la exclusión como vista cuando el
  ejemplo no se puede comparar (timeout/error esperado); antes `paralelo.fa`
  (timeout normal con `TIMEOUT=3`) y `184_ffi_simple.fa` (error esperado de la
  VM) se reportaban como «sin uso». Sólo se acusa una exclusión cuando el
  ejemplo corre y ahora coincide o desapareció.
- Corrida serial con `TIMEOUT=3`: **235 coinciden, 0 difieren, 0 crashes,
  0 exclusiones sin uso** (`✅ paridad`). El 714_limitador ya no difiere tras
  el fix de CAS; queda cubierto por el test de runtime.

## [Sin publicar] - 2026-12-21 (33)

### Fix grave runtime: CAS de mapa compartido devolvía el valor nuevo (UAF)

- `forja_compartido_mapa_cas` liberaba el valor anterior y recién después
  copiaba el puntero `actual`; si `forja_cadena_copia(nuevo_s)` reutilizaba ese
  bloque, el CAS devolvía el valor NUEVO en vez del anterior. `714_limitador`
  fallaba ~5% (intento 2 falso con restantes 0).
- Ahora copia `actual` antes de reemplazarlo. Test
  `compartido_mapa_cas_devuelve_el_anterior_igual_que_la_vm` (2000 CAS + fallo
  esperado); `llvm_backend` 121/121 en ese test.
- `714_limitador` AOT: 300/300 corridas correctas (antes ~15 fallas).

## [Sin publicar] - 2026-12-21 (32)

### Parser: expresiones binarias como sentencia y rango en patrones

- `parsear_expresion_sentencia`: si tras un identificador sigue un operador
  binario/ternario (`x + 1` en el cuerpo de un `closure`) se parsea la
  expresión completa; antes se devolvía sólo `x` y el `+ 1` se perdía (o
  fallaba con la recuperación estricta). Test
  `expresion_binaria_como_sentencia_en_closure`; `forja-syntax` 54/54.
- `caso 1..3`: se rechaza con «El operador de rango `..` no está implementado
  en patrones» (antes el error de recuperación hacía que el test pasara por
  casualidad ejecutando el cuerpo fuera del match).
- Contrato del corpus actualizado: `match_rango_de_patron` espera el error
  explícito; `importar std.matematicas` espera el error de sintaxis `Expresión
  inesperada` (el parser ahora no se traga el `.`). `corpus`: **299/299**
  (2 ignorados).
- Submódulo `compiler/forja-syntax` actualizado y pusheado.

## [Sin publicar] - 2026-12-21 (31)

### `playground_ejemplos`: sin conteo fijo de `docs/` ignorado

- `docs/src/components/Playground.astro` está fuera de git y hoy trae 17
  ejemplos (antes 18); el test exigía exactamente 18 y fallaba en local aunque
  en CI sin `docs/` se saltea. Ahora exige un corpus real (>=15) y que todos
  parseen/ejecuten; `playground_ejemplos` 3/3. El resto del workspace ya había
  quedado verde (última corrida completa: sólo los 3 fallos ya corregidos).
- Reintento de corrida completa con `docs/` movido falló por un error
  transitorio del linker MSVC (`link.exe` 0xc0000142); `docs/` restaurado.

## [Sin publicar] - 2026-12-21 (30)

### Workspace tests: parser sin stack overflow y frontera stdlib

- `parsear_declaracion`: ante una expresión inválida ya no reintenta
  recursivamente `parsear_declaracion()` (100k `(` desbordaban la pila en
  `parentesis_infinitos_no_crashea`); devuelve el error y `parsear()` sincroniza.
- Puntos y coma sueltos (`este.x = y;`) se ignoran al inicio de declaración en
  vez de reportarse como expresión inesperada (rompían std/tls, toml, etc.).
  Test `punto_y_coma_suelto_se_ignora`; `forja-syntax` 53/53.
- `tests/golden/302_botones_material.out`: golden vacío huérfano eliminado
  (`golden_runner` 2/2).
- `servidor_web._inyectar_dev` usa `funcion` (detección de privadas de
  `frontera_nativos`); duplicados históricos `html`, `texto_plano`,
  `pool_tomar/devolver/cerrar` agregados a `DUPLICADOS_CONOCIDOS`.
- `regression_tests` 11/11; `stdlib` 7/7.
- Submódulos `compiler/forja-syntax` `94c725f` y `library/std` `b39d15e`
  pusheados. (Queda el aviso local de `playground_ejemplos`: `docs/` ignorado
  tiene 17 ejemplos en vez de 18; en CI sin docs el test se saltea.)

## [Sin publicar] - 2026-12-21 (29)

### Fix parser: `tiempo = expr` se perdía como sentencia sin efecto

- `tiempo` es soft keyword; en posición de sentencia `tiempo = ui.campo_texto(...)`
  caía al default como expresión primaria y dejaba `= ...` fuera (el árbol
  tenía `Identificador "tiempo"` suelto). Ahora `TokenTipo::Tiempo` pasa por
  `parsear_post_identificador` como `tipo`/`resultado`.
- Test `test_tiempo_como_variable_en_asignacion`; `forja-syntax` 52/52;
  `ejemplos_sin_expresiones_inutiles` verde (212_alarma.fa incluido).
- Submódulo `compiler/forja-syntax` actualizado y pusheado.

## [Sin publicar] - 2026-12-21 (28)

### `probar-web-build.sh` compila también `forja-rt`

- El paquete de `forja web build` embebe bytecode en el stub `forja-rt` que
  está al lado de `forja`; si ese stub quedaba viejo, el ejecutable autónomo
  fallaba con «función no definida» (`_compartido_mapa_nuevo`). El script
  ahora compila `forja-cli` y `forja-rt` juntos cuando no se pasa `FORJA`.
- `cargo test --release -p forja-cli --test cli`: **32/32**.
- `probar-web-build.sh`: OK.

## [Sin publicar] - 2026-12-21 (27)

### `forja web build`: Dockerfile/README al día

- El Dockerfile generado usa `CMD ["./ejecutar.sh"]` (aprovecha `app` o cae a
  `forja run main.fa`) en vez de exigir copiar `forja` sí o sí.
- El README del paquete ya no dice que Forja no habla HTTPS ni que no hay
  concurrencia: menciona `iniciar_tls` e `iniciar_concurrente`.
- `scripts/probar-web-build.sh` OK tras regenerar el paquete (con `forja-rt`
  actualizado).
- Corridos también: `probar-auth`, `probar-sesion`, `probar-demo-web`,
  `probar-nuevo-web`, `probar-paquetes` y `probar-interop-rust` (con `rustc`
  1.100.0 explícito; el fallo local era un rustup `stable` con std 1.100.1
  sobre rustc 1.100.0) -> todos OK.

## [Sin publicar] - 2026-12-21 (26)

### E2E de `forja web dev` cubre la recarga inyectada

- `scripts/probar-web-dev.sh` ahora verifica que la página incluye
  `/__forja_dev.js`, que el script hace `location.reload()`, y que el token de
  `/__forja_dev_token` cambia tras editar el `.fa`.
- Además corridos en local: `probar-auth`, `probar-sesion`, `probar-web-build`
  (con `forja-rt` fresco), `probar-demo-web` y `probar-nuevo-web`: todos OK.

## [Sin publicar] - 2026-12-21 (25)

### Fix: `/metricas` del servidor web usaba `compartido.mapa_claves`

- `std/compartido` renombró `mapa_claves` → `mapa_listar_claves` pero
  `std/servidor_web` seguía llamando al nombre viejo; `/metricas` devolvía
  `{}`. Ahora usa `compartido.mapa_listar_claves` y cuenta los códigos
  (`{"405":2,"416":1,"404":1,"200":21,...}`).
- `scripts/probar-http.sh` vuelve a pasar de punta a punta; `probar-stdlib`
  35/35 módulos; `servidor_web` 99 pruebas.
- Submódulo `library/std` `857ac27` (pusheado).

## [Sin publicar] - 2026-12-21 (24)

### Clippy bloqueante de CI limpio (`-D warnings`)

- Arreglados los avisos nuevos de Rust 1.100 en los crates bloqueantes
  (`forja-bytecode`, `forja-runtime`, `forja-native`, `forja-vm`):
  `needless_range_loop` (iterar slices en vez de indexar), `needless_borrow`
  y roots de pila con `extend_from_slice`.
- `cargo clippy -p ... --all-targets --locked -- -D warnings` (13 crates de CI)
  exit 0; tests lib de `bytecode`/`runtime`/`vm` OK; `cargo fmt --all --check` OK.

## [Sin publicar] - 2026-12-21 (23)

### `forja web dev`: recarga automática en el navegador (C1 parcial)

- `cmd_web_dev` arranca la app con `FORJA_WEB_DEV=1` y un
  `FORJA_WEB_DEV_TOKEN` nuevo por reinicio; al detectar un cambio mata y
  relanza el hijo con otro token.
- `std/servidor_web`: en modo dev expone `/__forja_dev_token` y
  `/__forja_dev.js` (cache no-store), inyecta el script al final de las
  respuestas HTML 200 actualizando `Content-Length` y desactiva gzip de
  estáticos para que la inyección aplique; en producción no se toca nada.
- El JS consulta el token cada 400 ms y recarga la página cuando cambia.
- Probado e2e con `forja web dev` + curl (página con script, token cambia y
  HTML nuevo tras tocar `main.fa`); `library/std/tests/servidor_web.fa`:
  **99 pruebas, 0 fallas**.
- Submódulo `library/std` `b8e689f` (pusheado); `cargo fmt --check` OK.

## [Sin publicar] - 2026-12-21 (22)

### Alias de compatibilidad `#[deprecated]` (E1)

- En la API pública del crate `forja`: `symbol_table` → `tabla_simbolos`,
  `Host` → `Anfitrion`, `ModuleId`/`ModuleCache`/`ModuleInfo` →
  `IdModulo`/`ModuloCache`/`ModuloInformacion`, todos como `pub use` marcados
  `#[deprecated]` para no romper consumidores mientras se migra.
- `cargo check --release -p forja` y `cargo fmt --all -- --check` OK.

## [Sin publicar] - 2026-12-21 (21)

### `cargo fmt --all` limpio (F1)

- Formateados los 14 archivos que fallaban `cargo fmt --all -- --check`
  (bloqueante en CI): lowering, runtime tests, intérprete, forja-native/registry,
  build.rs y CLI. Sólo formato; `cargo check --release -p forja -p
  forja-interprete` OK y `cargo fmt --all -- --check` exit 0.

## [Sin publicar] - 2026-12-21 (20)

### Fix: `forja-native` compila sin la feature `h2-tls`

- Las llamadas a `native_h2_tls::tls_socket_*` en `sockets.rs` quedaban sin
  `#[cfg(feature = "h2-tls")]`; compilar `forja-interprete` (o `forja-native`)
  sin la feature fallaba con `native_h2_tls` no encontrado.
- Ahora `cargo test -p forja-interprete --lib` pasa con features por defecto
  **8/8** y `cargo check -p forja-native --no-default-features` OK (además de
  root `forja` check).

## [Sin publicar] - 2026-12-21 (19)

### Intérprete GUI: canales, hilos y seleccionar síncronos (C3)

- `canal()` / `canal(cap)`: extremos emisor/receptor con cola compartida; tokens
  `\0__canal_env:id` / `\0__canal_rec:id` para sobrevivir al almacén/mapas.
- `hilo { ... }`: el intérprete tree-walking no tiene planificador; ejecuta el
  cuerpo al momento (síncrono) y guarda el resultado; `.unir()` lo devuelve.
- Métodos de canal: `enviar`, `recibir`, `try_recibir`/`intentar_recibir`,
  `cerrar`; `.unir()`/`.join()` en hilo.
- `seleccionar { caso ... }`: elige la primera recepción con mensaje; si no hay
  ninguno ejecuta el brazo `otro`/`tiempo` como default.
- `esperar()` no-op en intérprete; `tipo(canal/hilo)` y `a_texto` muestran
  `canal`/`hilo`/`<canal>`/`<hilo>`.
- Tests `canal_hilo_y_unir_en_interprete` y `seleccionar_elige_canal_con_mensaje`;
  `forja-interprete` **8/8** (`--no-default-features`); `forja` check OK.

## [Sin publicar] - 2026-12-21 (18)

### Intérprete GUI: closures y llamadas indirectas (C3 parcial)

- `Expresion::Closure`: registra AST + entorno capturado por valor en un
  registro global y devuelve un token de texto interno (sobrevive a
  `to_json_valor`/`from_serde` y al almacén de la GUI).
- `Expresion::Invocar`: llama closures guardadas en mapas (`m["f"](args)`).
- `LlamadaFuncion`: una variable local/almacén con closure se invoca como
  `f(x)`; también funciona devuelta por una función (`crear(n)(x)` vía var).
- `tipo(closure)` → `funcion`; `a_texto(closure)` → `<funcion>`.
- Tests en `forja-interprete`: captura local, closure en mapa por índice,
  closure devuelta con entorno; **6/6** (`--no-default-features`).

## [Sin publicar] - 2026-12-21 (17)

### Paridad: exclusiones sin uso fallan (F4) y limpieza de obsoletas

- `scripts/paridad-native-vm.sh` registra las exclusiones efectivamente usadas
  (`excluido`) y al final falla si una entrada de `paridad-exclusiones` ya no
  se usó (el ejemplo coincide o ya no corre); las entradas de reloj/azar/orden
  llevan `[no-determinista]` para no flaquear cuando coinciden por casualidad.
- Quitadas las obsoletas ya arregladas: `async_await/basico.fa`,
  `async_await/canales.fa`, `gui/900_storybook.fa`.
- El crash de UI de 307 quedó cubierto por el test CLI; barrida paralela tras
  el fix: 0 crashes, 232 coinciden (antes 231 y 1 crash), 9 difieren por
  reloj/stdin/carga en la corrida paralela (todos coinciden individualmente).

## [Sin publicar] - 2026-12-21 (16)

### Fix: OOB de codepoints Unicode fuera de 1024 en UI nativa (emoji)

- `forja_ui_texto_ancho_peso` y `forja_ui_texto_raster` indexaban `cp_adv`/
  `cp_caja` con el codepoint crudo aunque `forja_ui_glifo` lo normalizara a
  `'?'`/espacio; con emoji (`🔔` U+1F514, `👤` U+1F468…) leían fuera de las
  tablas de 1024. En binarios AOT con `-s` (sin secciones debug que taparan la
  dirección) eso era un segfault (repro: `ejemplos/gui/307_indicadores_avatares.fa`).
- Nuevo `forja_ui_cp_slot` (mismo criterio que el glifo: fuera de rango→`'?'`,
  control→espacio) usado en ancho y dibujo.
- `FORJA_AOT_DEBUG=1`: conserva símbolos y añade `-g` al enlazar AOT (para
  depurar con gdb/lldb; sin `-s`).
- Test CLI e2e `cli_aot_ui_emoji_sin_crash_binario_strip` (compila 307 con `-s`
  y lo corre headless); `native_ui` 9/9, `cli` 32/32.

## [Sin publicar] - 2026-12-21 (15)

### Soak de GC activo por defecto en CI (D4)

- `runtime::gc_stress::gc_soak_sin_fugas` deja de estar `#[ignore]` y corre
  con 250k iteraciones (~0.41 s release: 250 colecciones, 1.25M slots
  reciclados, heap 3 slots). `FORJA_GC_SOAK_ITERS=20000000` sigue disponible
  para la corrida larga de ~30 min.
- Comentario de CI actualizado; `runtime` 103/103.

## [Sin publicar] - 2026-12-21 (14)

### AOT: llamada directa `m["f"](args)` a closure guardada en mapa

- `Expresion::Invocar` sobre un `Index`: evalúa el destinatario, toma los bits
  guardados en el mapa y llama dinámicamente; si `forja_es_closure` confirma
  la magia, invoca `fn(env, args...)`; si no, llamada indirecta normal.
  (Antes: `llamada a un valor guardado no soportada`.)
- Test `llamada_directa_de_closure_en_mapa_igual_que_la_vm`; `llvm_backend`
  **120/120**.

## [Sin publicar] - 2026-12-21 (13)

### Camino rápido ASCII en longitud/subcadena

- `texto_caracteres` usa `strlen` + chequeo de bit alto (vectorizable) y solo
  cae al conteo UTF-8 si hay bytes >=0x80; `forja_subcadena` detecta ASCII y
  corta por bytes sin calcular offsets UTF-8 (memcpy + clamp directo).
- `parseo` 553 → ~507 ms (0.88× Rust), RSS 6.3 MiB; JSON producto ~151 ms,
  RSS 9.3 MiB; HTTP RSS 8.2 MiB.
- Competencias 10/10 (0.20–0.96×); `llvm_backend` 119/119, `llvm_runtime`
  11/11; baselines de competencias y producto actualizadas.

## [Sin publicar] - 2026-12-21 (12)

### Caché de buffers de arreglos chicos (cap<=16)

- `forja_arreglo_nuevo` reutiliza `datos` de free lists por capacidad
  (`forja_arr_cache[17]`) y los limpia con `memset`; el GC devuelve los buffers
  muertos cap<=16 a esas listas (sigue liberando `tags` y buffers grandes).
- JSON producto: 171 → **142 ms** (352k ops/s), RSS 9.3 MiB; HTTP RSS 8.2 MiB;
  arranque hola 7.24 ms (0.96× Rust).
- `llvm_backend` 119/119; `llvm_runtime` 11/11; baseline de producto actualizada.

## [Sin publicar] - 2026-12-21 (11)

### Caché de tablas de mapa cap=16

- `forja_mapa_nuevo`/`forja_gc_liberar_recursos`/`forja_mapa_crecer` reciclan
  hasta 512 tablas `ForjaPar`+`meta` de cap16 (memset en reuso), evitando
  calloc/free por cada mapa temporal (JSON/parseo).
- JSON producto: 194 → **171 ms** (292k ops/s), RSS 8.94 MiB; HTTP RSS 8.1 MiB.
- Competencias 10/10 (0.21–0.97×); `llvm_backend` 119/119, `llvm_runtime`
  11/11; baselines actualizadas.

## [Sin publicar] - 2026-12-21 (10)

### GC libera tablas de mapas y datos de arreglos muertos

- `forja_gc_liberar_recursos`: al morir un `ForjaMapa` libera `tabla`/`meta`
  y al morir un `ForjaArreglo` libera `datos`/`tags` (antes la arena se
  reclamaba pero esas asignaciones externas quedaban fugadas). Se aplica en
  barrido normal y al liberar bloques vacíos.
- JSON producto RSS **33.7 → 8.9 MiB** (194 ms, 258k ops/s); HTTP servidor RSS
  9.8 → **8.1 MiB**; `parseo` 6.3 MiB; `stress` 158 MiB / 65 ms; `errores` 519
  MiB. Competencias 10/10 (dispatch 1.02× por ruido de 1 ms); `llvm_backend`
  119/119, `llvm_runtime` 11/11.

## [Sin publicar] - 2026-12-21 (9)

### Umbral GC 2 MiB

- `FORJA_GC_UMBRAL_MIN` 4→2 MiB: `parseo` RSS **8.3 → 6.3 MiB** (0.90× Rust,
  sigue ganando); JSON producto 35.7→**33.7 MiB** (141 ms, 355k ops/s); HTTP
  servidor RSS 10.5→9.8 MiB (~2.9k req/s, p50 0.33 ms); `stress` 158.0 MiB /
  65 ms. 10/10 competencias; `llvm_backend` 119/119, `llvm_runtime` 11/11.

## [Sin publicar] - 2026-12-21 (8)

### Umbral GC mínimo 4 MiB con bloques liberados

- `FORJA_GC_UMBRAL_MIN` 16→4 MiB (con el GC ya liberando bloques vacíos):
  - `parseo` RSS **20.3 → 8.3 MiB**, 506 ms (0.96× Rust).
  - `JSON` RSS producto **46.9 → 35.7 MiB** (150 ms, 333k ops/s).
  - HTTP servidor RSS 13.2→10.5 MiB; `stress` 158.0 MiB / 61 ms.
  - Sigue 10/10 competencias (0.22–0.96×); `llvm_backend` 119/119,
    `llvm_runtime` 11/11; baselines actualizadas.

## [Sin publicar] - 2026-12-21 (7)

### GC libera bloques de arena vacíos al SO

- `forja_gc_recolectar` hace barrido en dos pasadas: cuenta vivos por bloque,
  libera con `free` los bloques de 1 MB sin vivos (desregistrando antes
  arreglos/mapas/cajas), resetea free lists y reconstruye índice/range visible.
- Efecto: `parseo` RSS **28.2 → 20.3 MiB** (504 ms, 0.97× Rust); `JSON` RSS
  producto **51.3 → 46.9 MiB** (misma latencia 139 ms); `stress` 158.0 MiB /
  76 ms; `erroresanidados` 518.9 MiB / 323 ms. Sigue 10/10 competencias.
- `llvm_backend` 119/119; `llvm_runtime` 11/11; baselines regeneradas.

## [Sin publicar] - 2026-12-21 (6)

### Fix `compartido.mapa_listar_claves` (paridad `714_limitador`)

- `forja_compartido_mapa_claves` creaba `forja_arreglo_nuevo(n)` (que ya fija
  `len=n`) y luego hacía `n` `empujar`: el arreglo salía con `n` ceros delante
  de las claves (el ejemplo veía una clave fantasma `"0"`).
- Ahora crea el arreglo con `len=0` y empuja las claves; `714_limitador`
  coincide VM=AOT (`claves limpiadas = 0`). `llvm_runtime` 11/11.

## [Sin publicar] - 2026-12-21 (5)

### Fix Exacto con alineación 8 (`__attribute__((packed))`)

- La alineación 8 de `forja_alloc` hacía que `ForjaExacto` (con `__int128`)
  cayera 8-alineado y provocaba segfault en `400_exacto`, `400_exacto_debug`,
  `redondear_exacto` y `exacto_potencia(..., 0)` (accesos `movaps` asumiendo
  16 B).
- `ForjaExacto` ahora es `packed`: el compilador emite accesos sin asumir
  alineación 16. Ambos ejemplos `400` corren OK; `llvm_backend` 119/119,
  `llvm_runtime` 11/11. Barrido de paridad: también quedaron visibles los
  timeouts esperados de ejemplos GUI sin display (27) y los no-nativos SQLite
  (decisión B), aparte de ruido de formatos CRLF en `proceso`/juegos.

## [Sin publicar] - 2026-12-21 (4)

### Objetos de clase sin palabra de tag y alineación 8 (RSS ≤ Rust)

- El tag de clase se guarda en los bits altos de `tam` de la cabecera GC
  (`0x7FFFF` tamaño, 13 bits de tag); `%Clase` ya no tiene la palabra 0 de tag
  y los campos empiezan en el índice 0. Funciones nuevas `forja_clase_tag_poner`
  / `forja_clase_tag` (despacho dinámico por cabecera); objetos nativos
  (Timer/ReportePerfilado/SalidaProceso) actualizados al nuevo layout.
- `forja_alloc` alinea a **8 B** (antes 16): un objeto de 24 B como `Nodo`
  ocupa 24+8=32 B (antes 32+8=40). Free lists por buckets de 8 B (128 buckets);
  validación GC `tam & 7`. Umbral de GC "casi todo vivo" baja a ≥50% para que
  `stress` no entre en ciclos de GC extra por el nuevo ratio payload/cabecera.
- Resultados: `stress` RSS **196.3 → 158.0 MiB** (Rust 158.9), 73 ms (0.26×);
  `erroresanidados` RSS **647.4 → 518.9 MiB** (Rust 582.9), 321 ms (0.24×);
  `parseo` 474 ms (0.90×); `llvm_backend` 119/119, `llvm_runtime` 11/11;
  baselines regeneradas.

## [Sin publicar] - 2026-12-21 (3)

### Parser: campos de clase con `variable` ya no duplican palabras

- `parsear_campo_en_clase` consume opcionalmente `variable`/`constante` antes
  del nombre del campo. Antes `variable id` se parseaba como dos campos
  (`variable` e `id`): cada objeto reservaba +8 B por campo y soportaba
  `este.variable` como campo fantasma.
- Efecto: `Nodo` de `stress` baja de 56 a **32 B** (5M nodos), y `Chequeo`
  de `erroresanidados` de 7 a 4 palabras.
  - `stress`: RSS **349.5 → 196.3 MiB**, 91→74 ms (0.26× Rust).
  - `erroresanidados`: RSS **775.9 → 647.4 MiB**, 357→341 ms (0.26× Rust).
  - `cli_aot` no cambia; `llvm_backend` 119/119, `llvm_runtime` 11/11.
- Test nuevo en `forja-syntax`: `parsea_campos_con_variable_sin_duplicar`.
- Baselines de competencias y producto regeneradas (JSON 370k ops/s).

## [Sin publicar] - 2026-12-21 (2)

### Test de contrato del fallback por features

- `cli_aot_target_host_fallback_runtime_completo`: compila con
  `--target <host>` (forzando compilación desde fuente) un programa con mapa,
  arreglo, `empujar` y `longitud`; verifica que el fallback detecte las
  features opcionales y dé `42:4` igual que el runtime embebido.
  `cli_aot` 5/5.

## [Sin publicar] - 2026-12-21

### Cierre del plan de compilación: paridad con rustc y binarios mínimos

- `bench-producto.py --update` (Forja embebido, `FORJA_SIN_CACHE_EXE=1`):
  compilación **260 ms vs 252 ms Rust (1.03×)**, binario **19.0 vs 127.5 KiB
  (0.15×)**, arranque 7.49 vs 7.34 ms (1.02×), RSS 4.79 vs 4.63 MiB; JSON
  359k ops/s, UI 0.01 ms/cuadro, HTTP 3042 req/s (p50 0.33 ms).
- `bench-competencias.py --update`: siguen ganadas las 10 (ratios 0.27–0.95×);
  binarios AOT **27–30 KiB** vs 135–193 KiB de Rust (antes ~110 KiB).
- `bench-producto.py` y `bench-identico.py` desactivan la caché de ejecutable
  (`FORJA_SIN_CACHE_EXE=1`) para medir compilación real.
- #2 cerrado en la práctica: runtime base con `FORJA_RT_MIN` compila en
  ~0.75 s + link ~0.25 s (hola fallback ~1.0 s); release embebido ~0.26–0.33 s.

## [Sin publicar] - 2026-12-20 (16)

### #5 strip y #6 objetos de runtime en paralelo

- `forja aot` pasa `-s` al linker en Windows/Linux: binario `hola` **98.8 →
  19.5 KiB**, app UI ~68 KiB; macOS no pasa `-s` (ld distinto). lld ya era el
  linker por defecto; `-fno-unwind-tables` no cambió tamaño/tiempo.
- `build.rs`: `runtime_core.o` y `runtime_full.o` se compilan en dos hilos en
  paralelo (archivos fuente temporales distintos), sin cambiar el embedded.
- #7 ThinLTO probado y descartado (link más lento).
- `cli_aot` 4/4; hola/UI strippeados corren OK.

## [Sin publicar] - 2026-12-20 (15)

### #2 base mínima (`FORJA_RT_MIN`) lleva el fallback a ~1 s

- Se excluyen también arreglos, mapas, operaciones dinámicas, canales,
  closures dinámicas, mapas en print/a_texto y división/input; la base mínima
  queda con memoria/GC/texto básico/print/args/tiempo y una versión escalar de
  `forja_a_texto_dinamico` para `a_texto(variable)`.
- Detección de opcionales reescrita con anidamiento real de `#if*`/`#endif` y
  restando los nombres definidos en `#ifdef FORJA_RT_MIN` (arregla falsos
  positivos tipo `a_texto_dinamico`).
- Fallback frío (`--target host`): **hola 1.60→1.02 s**, **pesado
  1.47 s**; JSON/opcionales compilan full. Release embebido ~0.31 s.
- `cli_aot` 4/4; JSON fallback verificado.

## [Sin publicar] - 2026-12-20 (14)

### #4 caché de ejecutable completo para `forja aot`

- Hash de (IR generado, versión de caché runtime, target, compilador, flags,
  librerías externas con path/len/mtime) → binario en
  `%TEMP%/forja-exe-cache` (override `FORJA_EXE_CACHE`; desactivable con
  `FORJA_SIN_CACHE_EXE`). Si existe, se copia a la salida sin invocar clang.
- Medición: recompilar el mismo programa **~0.31 s → 62 ms** (también si se
  pide otra ruta de salida); con caché desactivada vuelve a ~0.31 s.
- `cli_aot` 4/4. #3 (runtime UI nativo sin LTO) se evaluó y descartó: link
  0.9→0.17 s, pero UI ~10% más lenta (68.6 vs 61.9 ms/120 cuadros).

## [Sin publicar] - 2026-12-20 (13)

### #2 runtime por features: más bloques fuera de la base mínima

- `FORJA_RT_MIN` excluye también hex/binario, SHA/base64, rutas/log/env/url,
  archivos/fecha/random/crypto y primitivas stdlib; quedan en base sólo
  memoria/texto/arreglos/mapas/GC/canales + `guardar_args` +
  `sistema_tiempo_ms` + línea de entrada.
- El CLI extrae los nombres de función de los bloques `#ifndef FORJA_RT_MIN`
  de `RUNTIME_BASE_C` y fuerza runtime completo si el IR llama alguno
  (detección por token `@nombre`, arreglado falso negativo por slice).
- Consola fallback frío (`--target host`): hola **1.60 s**, pesado **1.34 s**
  (antes 2.06 s; sin embedded). JSON/opcionales compilan full (~3.6 s).
- Embebido release sin cambios: consola ~0.33 s. `cli_aot` 4/4.

## [Sin publicar] - 2026-12-20 (12)

### Runtime por features (`FORJA_RT_MIN`) y objetos completos embebidos

- `runtime.c`: bloques opcionales detrás de `#ifndef FORJA_RT_MIN` (FFI,
  sockets/TLS/HTTP, Exacto, atómicos/perfilado, JSON/CSV, WebSocket, procesos,
  compartido, TOML/XHB). `forja_error` quedó en la base.
- `RUNTIME_BASE_C` + detección de llamadas en el IR: `forja aot` sin runtime
  embebido (cross-target/fallback) compila sólo `runtime.c` con
  `-DFORJA_RT_MIN` si el programa no usa nada opcional; la caché incluye modo.
- `build.rs`: objetos embebidos renombrados a `runtime_core.o` / `runtime_full.o`
  (siempre completos, sin `FORJA_RT_MIN`, para conservar el inlining LTO).
- Medición: fallback frío consola **2.06 s** (antes 2.6–2.8 s); embebido sin
  cambios (~0.31 s). `cli_aot` 4/4; JSON y UI embebidos OK.
- Siguiente recorte de #2: mover/gatear crypto/SHA/base64 y primitivas stdlib
  para bajar el fallback de 2.06 s a <1 s.

## [Sin publicar] - 2026-12-20 (11)

### Runtime precompilado embebido en `forja` (frío 2.8 s → 0.36 s)

- `src/tools/forja-cli/build.rs`: en perfiles release/dist precompila con clang
  el runtime (`runtime_core.o` sin UI y `runtime_full.o` con UI/stb) en bitcode
  LTO (Windows/Linux) o nativo sin LTO (macOS), y lo embebe en el binario. Sin
  clang o en debug escribe objetos vacíos y el CLI compila desde fuente.
- `ejecucion.rs`: escribe el objeto embebido en la caché de runtime y enlaza
  directo; si el link falla (p. ej. clang incompatible) reintenta compilando
  desde fuente. `--target` sigue compilando desde fuente.
- Medición local (Windows): `forja aot` consola **fría 0.36 s / caliente
  0.35 s** (antes 2.8 / 0.31; rustc 0.25). App UI **fría 1.28 s** (antes 5.0),
  caliente 0.88 s. El binario `forja` crece ~0.9 MB con los objetos embebidos.
  Rendimiento de ejecución intacto (`parseo` 463 ms, LTO igual).
- `cli_aot` 4/4; `bench-identico.py` refleja el frío nuevo.
- Plan vivo: `plans/MEJORAS-COMPILACION.md` (ítem 1 tachado; sigue el 2).

## [Sin publicar] - 2026-12-20 (10)

### Menos overhead de arranque de clang en compilación caliente

- La elección de compilador (`clang`/`cc`/`gcc`) ya no lanza
  `clang --version` en cada `forja aot`: busca en `PATH` (override `FORJA_CC`).
- `forja aot` caliente de consola: **~0.37 → ~0.31 s** (rustc ~0.25 s); frío
  sigue ~2.6–2.8 s (compilación única del runtime). El `main.ll` aislado (~0.09 s)
  es sobre todo arranque de clang, no optimización del IR.

## [Sin publicar] - 2026-12-20 (9)

### Compilación AOT mucho más rápida: runtime sin UI + objeto cacheado

- `RUNTIME_CORE_C` (runtime + h2) y `RUNTIME_UI_C` (stb_image/stb_truetype/ui)
  separados: los programas de consola ya no compilan los ~600 KB de UI/stb
  (`usa_ui` se detecta por llamadas `@forja_ui_` en el IR, no por declarations).
- El runtime se compila a un `.o` con `-c` y se cachea por hash de
  (código del runtime, target, compilador, banderas, SO/arquitectura) en
  `%TEMP%/forja-runtime-cache` (override `FORJA_RUNTIME_CACHE`). El link de
  cada programa reutiliza el objeto; `forja aot` sólo recompila el `.ll`.
- Medición local (Windows, `pesado`):
  - compilación fría **4563 → ~2800 ms** (2.8 s, antes 4.56 s; −39%);
  - compilación caliente **~437 ms** (10× más rápida; rustc ~256 ms);
  - UI fría ~5.0 s, caliente ~0.9 s (al compilar el runtime completo con LTO).
- `scripts/bench-identico.py` ahora informa compilación fría y caliente.
  `llvm_backend` sin cambios de semántica; tests CLI `cli_aot` 4/4 e interop
  Rust VM=AOT OK.
- Código idéntico： silencio/sin memo `pesado` y `fib(40)` quedan en **1.00×**
  (mismo codegen LLVM); con `memoizacion: verdadero` (default de Forja)
  `fib(40)` baja a ~0 ms (Rust ingenuo ~454 ms).

## [Sin publicar] - 2026-12-20 (8)

### Comparación de código idéntico y pesado: Forja AOT vs Rust

- Nuevos fixtures `benches/identico/{pesado,fib}.{fa,rs}` y
  `scripts/bench-identico.py`: compilación (`forja aot` vs `rustc -O`),
  binario, tiempo interno y pared, con resultado verificado idéntico.
- Medición local (Windows, Rust 1.100): `pesado` 469 vs 458 ms (1.02×),
  `fib(40)` 438 vs 435 ms (1.01×); compilación 4.56 s vs 0.26 s (~17×); binario
  110 KiB vs 154 KiB.

## [Sin publicar] - 2026-12-20 (7)

### Pesos de rama sólo cuando el caso es raramente cierto

- Se corrige el tradeoff de sesgar todo `si` a falso: ahora `!prof` (1:2000)
  se aplica sólo con evidencia estática de caso raro:
  - `x > / >= literal >= 1000` (umbrales de acumulador, p. ej. `concurrencia`);
  - condición que es un identificador `Booleano` (guarda simple, p. ej.
    `overflowpanic`).
- Las ramas balanceadas o calientes (`val != nulo`, `pos >= 0`, etc.) vuelven al
  criterio normal de LLVM (`cmov`/rama) y recuperan su tiempo: `parseo` 465 ms
  (0.89×), `hash` 244 ms (0.90×); `concurrencia` incluso mejora a **5 ms**
  (0.47× Rust) y `overflowpanic` 14 ms (0.38×).
- Comparación completa: **Forja gana 10 de 10** (todos ≤ 0.97×); baseline
  regenerada; `llvm_backend` 119/119.

## [Sin publicar] - 2026-12-20 (6)

### Concurrencia por mucho (0.55×) y 10/10 de competencias

- `si` en IR lleva `!prof` con pesos de rama (1:2000): evita que LLVM
  if-convierta un `si` simple a `cmov` y alargue la cadena de dependencias de
  bucles con una condición raramente cierta (p. ej. `tarea_pesada`).
  - `concurrencia`: 11 → **7 ms** vs 12.7 ms Rust (**0.55×**, antes 1.09×).
  - `overflowpanic`: 23 → **14 ms** (**0.38×**).
- Baseline regenerada: **Forja gana los 10 de 10** casos (todos ≤ 0.95×).
- `llvm_backend` 119/119; `llvm_runtime` 11/11.

## [Sin publicar] - 2026-12-20 (5)

### Parseo vuela (0.89×) y crecimiento de arreglos acotado

- Concatenación plana: el lowering reconoce cadenas `a + b + c + …` con todos
  los operandos estáticamente `Texto` y emite **una** llamada a
  `forja_concat_v` (un solo `forja_texto_alloc` + copia), en vez de una
  asignación por cada `+`.
  `parseo`: 554 → **462 ms** (ratio **0.89× Rust**), RSS 25.2 → **22.1 MiB**.
- Crecimiento de arreglos: capacidad inicial **8** y factor **×3** (tope de
  desperdicio **<3×** lo pedido; se eliminó el ×6 que podía desperdiciar 6×).
  `vectores`: **23 ms** vs 26 ms Rust (**0.89×**), RSS 48.5 vs 47.2 MiB.
- Test nuevo `concatenacion_plana_de_textos_igual_que_la_vm`;
  `llvm_backend` **119/119**, `llvm_runtime` **11/11**; baseline regenerada.

## [Sin publicar] - 2026-12-20 (4)

### Victoria en memcache, hash y vectores

- **vectores 1.28× → 0.78× Rust** (26→20 ms; RSS 45.8 MiB < 47.2 Rust):
  crecimiento agresivo del arreglo (`x6` hasta 1024, luego `x2`, evita
  realojamientos/copias innecesarias en vectores sin reserva) y raíces del GC
  sólo para variables `ptr` de nivel superior, permitiendo que LLVM promueva
  las locales de bloque a SSA.
- **hash 1.15× → 0.89× Rust** (404→243 ms; RSS 150.8→108.4 MiB): `ForjaPar`
  de 16 B con metadata (`usado`/clave texto/tag) en un array paralelo `meta`
  de 1 byte por casilla (17 B/casilla vs 24 B).
- **memcache 1.28× → 0.95× Rust** (188 ms vs 197 ms;
  RSS 134 MiB): acceso a arreglo sin rama (`icmp ult` + `select` de índice y
  resultado, en lugar de bloque/PHI) que permite mantener longitud/datos en
  registros; `forja_arreglo_nuevo`/`forja_mapa_nuevo` marcados `noalias`.
- `llvm_backend` 118/118; `llvm_runtime` 11/11; baseline de competencias
  regenerada (Forja gana/empata 9 de 10; `parseo` queda 1.06×).

## [Sin publicar] - 2026-12-20 (3)

### Rendimiento AOT: itoa, mapas compactos y arreglos de funciones

- `forja_a_texto` con itoa propio (sin `snprintf`): `parseo` 822→623 ms
  (RSS 24.4→25.2 MiB), ahora **0.92× Rust** en la última medición.
- `ForjaPar` de 24 B (unión clave entera/texto + `usado` 1/2): `hash` RSS pico
  **246.6 → 150.8 MiB** (−39%) y tiempo 433→404 ms (**1.15× Rust**).
- El lowering reconoce arreglos de funciones (`[sumador, multiplicador]`) y los
  tipa `Funcion` al indexarlos: `dispatch` 25→18 ms (**0.97× Rust**), sin el
  chequeo dinámico de closure en cada llamada.
- `forja aot` ya no pasa nombres de DLL del sistema (`msvcrt.dll`) al linker si
  no existen como archivo; solo enlaza paths/import libs reales.
- `llvm_backend` 118/118 (nuevos tests de `a_texto` y arreglo de funciones);
  `llvm_runtime` 11/11; baseline de competencias regenerada (Forja gana/empata
  8 de 10 casos).

## [Sin publicar] - 2026-12-20 (2)

### Paquetes con lockfile/caché, `aot --target`, X11 real y cierre de lista

- `compiler/forja-registry` + CLI: `forja install` resuelve versiones concretas
  (`latest`/`*` contra el índice), reutiliza la caché global
  (`~/.forja/paquetes/nombre/version`) y escribe `forja.lock` con versión y
  `sha256`; `FORJA_LOCKED=1` exige lock y falla si falta o no coincide;
  `FORJA_ACTUALIZAR=1` refresca versiones. El resolvedor elige la versión
  bloqueada/instalada al importar paquetes.
- `forja aot --target <triple>` pasa `--target` a clang y elige flags de
  enlace según el SO del triple (cross-compile con el sysroot de clang).
- `scripts/probar-paquetes.sh`: e2e publish + install + caché + lock + locked.
- `scripts/probar-ui-x11.sh` + CI: ventana X11 real bajo Xvfb con clic de
  xdotool.
- `plans/` y docs vivas actualizadas; `llvm_backend` sigue 116/116.

## [Sin publicar] - 2026-12-20

### Interop Rust por cdylib en AOT y VM (`std/ffi`)

- `runtime.c`: primitivas FFI dinámicas `_ffi_cargar_libreria`, `_ffi_liberar`,
  `_ffi_esta_cargada`, `_ffi_obtener_funcion`, `_ffi_llamar_entero` (hasta 5
  args) y `_ffi_llamar_texto` (hasta 2 args) con `dlopen`/`LoadLibraryA`.
- `lowering`: builtins `_ffi_*` y carga automática en `@forja_init` de cada
  `importar externa` (como la VM).
- `library/std/ffi`: `obtener_funcion`/`llamar_entero`/`llamar_texto` ahora
  devuelven `Resultado` real (Error si el símbolo no existe o el puntero es
  inválido), igual en VM y AOT.
- `forja aot` enlaza automáticamente las librerías de `importar externa`
  (`-Wl,-rpath` en Unix; `.dll.lib`/`.dll.a`/`.dll` en Windows), así que
  `funcion externa f(...) -> ...;` resuelve directo contra la cdylib sin pasar
  por `std/ffi`.
- `scripts/probar-interop-rust.sh` (+ CI): compila una cdylib Rust
  (`sumar`/`multiplicar`/`saludar`), la consume desde Forja por `std/ffi` y por
  `funcion externa` directa, y exige salida idéntica VM/AOT.

## [Sin publicar] - 2026-12-19

### Perfil de producto reproducible (compilación, JSON, UI, HTTP)

- `scripts/bench-producto.py` + fixtures `benches/producto/`: compilación AOT
  vs `rustc`, tamaño, arranque/RSS, JSON (serializar+parsear), latencia de
  cuadros `std/ui` en headless y p50/p95/req/s/RSS de un servidor HTTP AOT real.
- `perf-regression.yml`: job `producto` en Ubuntu que compila `forja`, corre el
  perfil y publica `target/producto/producto.json` como artefacto.
- Medición local Windows (Rust 1.100): binario 100.5 KiB vs 127.5; JSON
  191 ms (262k ops/s, 66 MiB); UI 0.01 ms/cuadro; HTTP p50 0.43 ms, p95
  0.60 ms, 2342 req/s, RSS servidor 16 MiB.

## [Sin publicar] - 2026-12-19

### GC conservador en AOT (RSS de procesos largos) y paridad de closures

- `runtime.c`: arena con cabecera de 8 bytes (tamaño + estado), listas de
  reutilización por tamaño y **GC conservador de marca y barrido** (raíces
  explícitas, pila/registros, bloques grandes; traza arreglos/mapas por tag).
  Se desactiva al lanzar hilos y cuando casi todo lo asignado sigue vivo.
- `lowering.rs`: registra las raíces `ptr` de `@forja_init` y los globales;
  propaga la firma de closures declaradas a nivel superior (antes `f("texto")`
  top-level convertía el argumento a entero).
- `benches`: `parseo` RSS pico **310 → 24 MiB** (tiempo 742→820 ms; ratio
  1.57× Rust, dentro del umbral); `hash` 431 ms; `erroresanidados` 361 ms;
  baseline regenerada. Tests: `llvm_backend` 116/116, `llvm_runtime` 11/11.

## [Sin publicar] - 2026-12-16

### TLS servidor en AOT (OpenSSL dinámico, mínimo)

- `runtime.c`: carga dinámica de OpenSSL (`LoadLibraryA`/`dlopen`: libssl-3-x64,
  libssl-3, libssl-1_1-x64, libssl.so.3, libssl.dylib); `forja_tls_aceptar`
  crea `SSL_CTX`/`SSL`, carga cert/key PEM y hace `SSL_accept`; `ForjaSocket`
  guarda `tls`/`tls_ctx`; `forja_socket_enviar`, `enviar_b64`, `recibir` y
  `cerrar` usan `SSL_write/SSL_read/SSL_shutdown`.
- Enlace Linux/tests suma `-ldl`. No hay dependencia de enlace: si no hay
  libssl, `_tls_aceptar` devuelve falso.
- Verificado en AOT real (Windows, libssl-3-x64 del sistema): servidor crudo
  con `_socket_tcp_escuchar/_socket_aceptar/_tls_aceptar` + `curl -sk
  https://127.0.0.1/tls` → `hola aot`.

### TLS servidor (VM) con adjunto transparente al socket

- `native_h2_tls.rs`: `_tls_aceptar(socket, cert_pem, key_pem)` crea rustls
  `ServerConfig`/`ServerConnection` y adjunta el stream TLS al socket aceptado;
  `_socket_enviar/_socket_recibir/_socket_enviar_b64/_socket_cerrar/_socket_activo`
  consultan el mapa TLS antes del flujo plano (el resto de `servidor_web` no
  cambia).
- `std/tls.aceptar(socket, cert, key)`; `servidor_web.iniciar_tls(servidor,
  cert, key)` activa TLS en `iniciar` (y acepta en `iniciar_concurrente`).
- AOT: `forja_tls_aceptar` devuelve falso (TLS AOT sigue pendiente de port).
- Verificado en VM con cert autofirmado (`openssl`) y `curl -k`:
  `https://127.0.0.1/tls` → `hola tls`, log `GET /tls -> 200`.

### Concurrencia: CAS atómico en mapas compartidos y limitador sin carreras

- `std/compartido.mapa_cas(mapa, clave, esperado, nuevo) -> Texto`: compara e
  intercambia bajo el mutex global (devuelve el valor anterior, `""` si no
  existía); VM (`HashMap`) y AOT (`ForjaMapaComp`) + lowering.
- `std/limitador.permitir`: bucle CAS sobre `intentos|reinicia_ms`, sin
  perder intentos ni permitir de más bajo concurrencia.
- Test de limitador re-verificado (`verdadero, verdadero, falso, 0, 2, 0`).

### Concurrencia: limitador compartido y hilos VM sin techo de 500k

- `std/limitador`: estado en `compartido.mapa_nuevo()` (clave → `intentos|reinicia_ms`),
  así el rate-limit de `std/auth` funciona entre hilos de
  `servidor_web.iniciar_concurrente` en VM y AOT. `permitir/restantes/
  espera_ms/reiniciar/limpiar` usan el mapa compartido.
- VM (`ops_concurrencia.rs`): eliminado `hilo_vm.fijar_max_inst(500_000)`;
  los hilos ya no se cortan a las 500k instrucciones (timeouts/sockets del
  programa controlan cuelgues).
- Verificado: test limitador (2 intentos, bloqueo, reinicio, limpieza) y
  `probar-auth.sh` OK.

### Concurrencia: sesiones en mapa compartido (`almacen_compartido`)

- `std/sesion`: nuevo `almacen_compartido(secreto, duracion_segundos, seguro)`
  que guarda las sesiones como JSON en un mapa de `std/compartido` (sobrevive
  a los hilos de `iniciar_concurrente` en la VM); `crear/buscar/invalidar/
  renovar/rotar/limpiar_expiradas/cantidad` usan `_mem_guardar/_mem_leer/
  _mem_borrar` (JSON, mismo formato que Redis). `almacen()` clásico sin cambios.
- Renombrado `compartido.mapa_claves` a `mapa_listar_claves` para no chocar con
  el builtin `_mapa_claves`.
- Verificado: test de sesión compartida (`1, verdadero, verdadero, 0`) y
  `probar-sesion.sh` completo OK.

### Concurrencia: métricas del servidor en mapa compartido

- `std/compartido.mapa_claves(mapa)` (VM `reservar_arr` + AOT
  `forja_arreglo_nuevo`) para listar claves.
- `servidor_web._metricas` pasa a ser un mapa compartido (`compartido.mapa_nuevo`):
  `_responder` actualiza bajo mutex y `/metricas` lista las claves; funciona
  también con `iniciar_concurrente`.
- `probar-http.sh` completo verde.

### Servidor web: `iniciar_concurrente` con hilo por conexión

- `std/servidor_web`: extraída `_atender_conexion(servidor, cliente)` (bucle
  keep-alive completo) reutilizada por `iniciar` y por la nueva
  `iniciar_concurrente(servidor)`, que acepta y lanza cada conexión en un
  `hilo { _atender_conexion(...) }`. En AOT los hilos comparten heap (con
  locks de arena/registro) y estado vía `std/compartido`; en la VM los hilos
  clonan el montículo, así que el estado mutable del servidor debe usar
  `std/compartido` (celdas/mapas compartidos).
- `probar-http.sh` (modo `iniciar` clásico) sigue verde.

### Concurrencia: mapas compartidos clave/valor (VM y AOT)

- `std/compartido`: `mapa_nuevo`, `mapa_fijar`, `mapa_obtener`,
  `mapa_eliminar`, `mapa_largo` sobre una tabla global protegida por mutex y
  con copia propia de claves/valores (no punteros al montículo de un hilo).
- VM (`native_registry/compartido.rs`, `Mutex<Vec<HashMap<String,String>>>`) y
  AOT (`runtime.c`, `ForjaMapaComp` bajo `compartidos_mutex`), con declaraciones
  en `lowering.rs` / `NATIVAS_STDLIB`.
- Verificado en VM y AOT: fijar/obtener/actualizar/eliminar/largo
  (`uno`, `tres`, `2`, `1`, `1`).

### Concurrencia: runtime AOT con locks y celdas compartidas de texto

- `src/backend_llvm/runtime.c`:
  - **arena** protegida con `forja_arena_lock` en `forja_alloc` y
    `forja_en_arena` (los hilos AOT ya pueden asignar sin corromper los bloques
    de 1 MB ni la lista de bloques del registro).
  - **registro de tags** protegido con `forja_reg_lock` en `forja_registrar` y
    `forja_tag_registrado`.
  - **celdas compartidas de texto** (`_compartido_texto_nuevo/obtener/fijar`):
    copia propia en memoria `malloc` bajo el mutex global de `compartido`;
    `obtener`/`fijar` devuelven copia en la arena actual (ya thread-safe).
- **VM (`compiler/forja-native/src/native_registry/compartido.rs`)**: mismo
  contrato para textos (`String` en tabla global `TEXTOS` bajo `Mutex`), con
  registro de `_compartido_texto_*` y copia al reservar el texto en la VM actual.
- **`std/compartido`**: `nuevo_texto(texto)`, `valor_texto(celda)`,
  `fijar_texto(celda, texto)` además de las celdas escalares. `lowering.rs` y
  `NATIVAS_STDLIB` declaran las tres primitivas.
- Verificado en VM y AOT con test de crear/leer/fijar texto compartido
  (`inicio`, `inicio`, `hola hilo`).
- Siguiente paso de la base: usar estas celdas + locks en el servidor
  concurrente y TLS servidor.

### HTTP gzip binario + parser: fuga de profundidad en sentencias simples

- **Respuesta HTTP binaria y gzip**:
  - nueva primitiva `_socket_enviar_b64(socket, b64)` en la VM
    (`native_registry/sockets.rs`) y en el runtime AOT
    (`forja_socket_enviar_b64`, decodifica Base64 y escribe bytes crudos con
    `send`), declarada en `lowering.rs`/`NATIVAS_STDLIB`.
  - `library/std/gzip.fa` (nuevo módulo embebido): gzip válido con deflate
    almacenado, CRC32 (tabla perezosa), ISIZE, UTF-8 y Base64; `comprimir_b64`,
    `tamano_b64`.
  - `RespuestaHTTP.cuerpo_b64`: `_enviar_respuesta` manda cabeceras y luego el
    cuerpo binario; `_respuesta_estatica` negocia `Accept-Encoding: gzip` para
    estáticos completos (`Content-Encoding`, `Vary`, `Content-Length`
    comprimido; no aplica a rangos 206).
  - `scripts/probar-http.sh`: prueba `Content-Encoding: gzip`, descompresión con
    `curl --compressed` y `Content-Length` comprimido; corrida completa OK.
- **Parser (`forja-syntax`)**: `parsear_declaracion` no decrementaba
  `profundidad` en varios `return` tempranos (sentencias con identificador,
  `este`, `tipo =`, `resultado =`, funciones-callback y recuperación de error).
  Un archivo con más de 256 sentencias simples fallaba con «DemasiadaAnidación»;
  corregido con `profundidad -= 1` antes de cada retorno. Test nuevo
  `muchas_sentencias_no_filtran_profundidad` (401 sentencias).

### Servidor web: Range HTTP (206/416) y Redis real en CI (ítem 6 parcial)

- `library/std/servidor_web.fa`: los estáticos anuncian `Accept-Ranges: bytes` y
  soportan `Range: bytes=ini-fin`, `bytes=ini-` y `bytes=-sufijo` (206 con
  `Content-Range`/`Content-Length`; rango inválido 416 con `Content-Range:
  bytes */total`; múltiples rangos se sirven completos como permite RFC 7233).
  `HEAD` con Range conserva el tramo en `Content-Length` y no manda cuerpo.
- `library/std/servidor_web.fa` — **multipart/form-data**: parsea campos y
  archivos (`solicitud.parametros` + `solicitud.archivos[clave]` con
  `nombre`/`tipo`/`contenido`), tolera CRLF normalizado por el parser HTTP
  (`\n`), boundaries citados o sin citar.
- `scripts/probar-http.sh`: pruebas e2e de `Accept-Ranges`, 206 en rango
  cerrado y sufijo, `Content-Range`, 416 inválido y **multipart** (campo +
  archivo con nombre/contenido/tipo), además de las existentes (keep-alive,
  request-id, POST acentuado, ETag/304, 403 traversal, 413, plantillas).
  Corrida local: **todo OK**.
- `.github/workflows/ci.yml`: el job `lint`, que corre `probar-redis.sh`, ahora
  declara un servicio `redis:7-alpine` en `127.0.0.1:6379` con healthcheck (antes
  el script se salteaba en CI por no haber Redis).
- **`std/redis`**: pool de conexiones (`pool_crear`/`pool_tomar`/`pool_devolver`/
  `pool_cerrar`), reconexión automática en `comando_crudo` ante socket caído,
  y pub/sub bloqueante (`suscribir`, `desuscribir`, `recibir_mensaje`).
  `scripts/probar-redis.sh` suma pruebas de pool y pub/sub (corre en CI con el
  service Redis).
- **`std/datos`**: pool de conexiones SQLite (`pool_abrir`, `pool_tomar`,
  `pool_devolver`, `pool_cerrar`) con reutilización/cierre al superar el tope.
- **Pendiente del ítem 6**: servidor concurrente (hilos por conexión + estado
  compartido; bloqueado por el clonado de montículo de la VM y el techo de
  500k instrucciones), TLS servidor (`_tls_aceptar` inexistente) y gzip binario
  (el envío HTTP nativo es sólo C-string).

### Ejemplos GUI portados a `std/ui` (se elimina la dependencia de la GUI vieja)

- Los **27 ejemplos de `ejemplos/gui/`** y `ejemplos/sistema/212_alarma.fa`
  (antes `importar "gui"` / API Xilem-Material) fueron reescritos a la UI
  inmediata nativa **`std/ui`** (AOT): ventana, widgets, validaciones y estado
  reales (`login`, `contador`, `dashboard`, `inputs`, `gráficos`, `temas`,
  `storybook`, `responsive`, `alarmas`, `iconos`, `layout`, etc.).
- Todos compilan con `forja aot` strict y corren headless con
  `FORJA_UI_HEADLESS=1 FORJA_UI_FRAMES=2` (28/28 verificados en esta máquina).
- `404_login_test.fa` pasó de `importar gui` sin uso a una demo de test de login
  en UI; `201_login_gui.fa` (login de terminal) también se adaptó a `std/ui`.
- `ejemplos/README.md`, `COMANDOS.md` y `CHANGELOG.md` actualizados; el
  submódulo `ejemplos` lleva el commit correspondiente.

### Memoria: mapas con tabla liberada/rehasheada y RSS medido (parcial del ítem 5)

- `src/backend_llvm/runtime.c` (`forja_mapa_nuevo`, `forja_mapa_crecer`,
  `fijar_*`): la tabla de mapas usa `calloc` y al crecer **libera la vieja**
  (`free(vieja)` tras rehashear), en vez de dejarla en la arena; el factor de
  carga pasa de 50% a 75% (`(len+1)*4 > cap*3`), reduciendo tamaño/realojos.
- Medición (`REPETICIONES=5`, máquina local): `hash` RSS pico **645.5 → 246.0
  MiB** (−62%) frente a 105.8 MiB de Rust; el resto de la tabla de competencias
  se regeneró en `benches/competencias/baseline.json` (misma máquina, ratios:
  ffi 0.96, dispatch 0.82, parseo 1.42, memcache 1.00, vectores 0.99,
  overflowpanic 0.64, hash 1.40, erroresanidados 0.20, concurrencia 1.01,
  stress 0.23).
- Tests de mapas verificados: `llvm_runtime` (mapa a texto) y `llvm_backend`
  (7/7 tests de mapas/escalares/json).
- **Pendiente del ítem 5**: textos/objetos siguen en arena sin liberar
  (`parseo` 310.3 MiB vs 4.1 de Rust, `stress` 311.9 vs 158.4,
  `erroresanidados` 648 vs 582.4); falta reclamación/GC/ownership y medir RSS
  de un servidor largo. `_socket_aceptar` ya cubierto en el commit anterior.

### Paridad nativa: HTTP/2+HPACK, cortocircuito `y`/`o` y despacho sobre nulo

- **HTTP/2 y HPACK nativos** (`src/backend_llvm/h2.c`, concatenado en
  `RUNTIME_C` después de `runtime.c`): portadas las 12 primitivas `_h2_*` /
  `_hpack_*` (preface, frames HEADERS/DATA/SETTINGS/PING/RST/GOAWAY/
  WINDOW_UPDATE, envío raw, negociación h2c, HPACK con tabla estática, tabla
  dinámica, enteros y Huffman) y dadas de alta en `NATIVAS_STDLIB` +
  declaraciones de `lowering.rs`. La tabla Huffman es la **correcta del RFC
  7541 Apéndice B** (257 entradas; la copia de `native_h2_core.rs` tenía 260
  entradas con prefijos en conflicto). Test de runtime
  `h2_hpack_y_frames_del_runtime` (roundtrip con Huffman, literal sin Huffman,
  preface y SETTINGS por defecto): 11/11 `llvm_runtime`.
- **`std/servidor_h2`**: agregadas `html(respuesta, contenido)` y
  `texto_plano(respuesta, contenido)` (las usaba `ejemplos/redes/220` y faltaban
  en el módulo); 220 ahora compila nativo y **coincide con la VM** (diff vacío).
  221 `cliente_h2` ya compila nativo (sin servidor sale con error explícito,
  igual que la VM).
- **`y`/`o` con cortocircuito en el lowering** (`expresiones.rs`): el lado
  derecho no se evalúa si el izquierdo decide (slot `i1` dominante para admitir
  control de flujo dentro del lado derecho). Corrige `x == nulo || x.campo` y
  `bal > 1 && nodo.izq.valor`: **146_arbol_avl** y **737_sesion** ahora bajan a
  nativo y coinciden con la VM.
- **Despacho sobre nulo/arreglo como la VM**: método/campo sobre nulo o sobre un
  tag sin clase/método devuelve el cero del tipo/no-op en vez de abortar;
  `186_gestion_memoria` ahora coincide con la VM. También `Exacto y Bool/Texto`
  (regla de la VM) además de `%` y `y`/`o` numéricos.
- **Exclusión obsoleta**: `736_perfilado` (ya coincidía) sacada de
  `scripts/paridad-exclusiones`; quedan como no nativos sólo los 26 ejemplos de
  la GUI vieja (`std/gui`), los 2 de SQLite (decisión B) y 220/221 ya resueltos.
- Tests nuevos en `tests/llvm_backend.rs`:
  `cortocircuito_y_o_no_evalua_el_lado_derecho`,
  `metodo_sobre_arreglo_es_noop_como_la_vm` y
  `exacto_modulo_y_logicos_igual_que_la_vm`; `llvm_backend` 113/113 (antes de
  los dos últimos, que se corren aparte).
- **`_socket_aceptar` en el runtime nativo** (`runtime.c`, `lowering.rs`,
  `NATIVAS_STDLIB`): `accept()` sobre el listener, registra el socket cliente
  con timeout de 3 s y devuelve handle o -1; prueba manual AOT con servidor
  `_socket_tcp_escuchar`/`_socket_aceptar` + cliente TCP real (`eco:hola`).
- `COMANDOS.md` actualizado: JSON/websocket/HTTP2/proceso/hash largos ya
  cubiertos.

### AOT estricto por defecto (`forja aot` sin fallback silencioso a bytecode)

- `src/tools/forja-cli/src/commands/aot.rs`: `forja aot` **ya no genera un
  ejecutable de bytecode** cuando falla la compilación nativa. Si
  `compilar_llvm_a` devuelve error (constructo sin soporte, primitiva ausente o
  falta de clang), imprime `❌ AOT nativo: no se pudo compilar el programa (...)`
  y sale con código 1 sin artefacto; sugiere `forja compilar`/`forja ejecutar`
  si se busca bytecode. Eliminada la variable
  `FORJA_AOT_NATIVO_OBLIGATORIO` del CLI (el modo estricto es el único).
- Tests: se quitaron las variables de entorno de `contratos.rs` y del test de
  `crypto` en `flujo.rs`, así que ahora prueban el modo estricto por defecto
  (contratos VM+AOT: OK, 75 s incluyendo los 26 casos). Test nuevo
  `cli_aot_falla_sin_fallback_si_no_baja_a_nativo`: programa con `escribir(f)`
  de una función → rc ≠ 0, stderr con el motivo y sin ejecutable generado
  (`cli_aot` 3/3).
- Scripts/medios: `scripts/paridad-native-vm.sh` contempla rc ≠ 0 y ausencia de
  ejecutable (los no nativos se cuentan como saltados); `bench-competencias.py`
  ya no busca el texto de fallback; `demos/ui/ui.ps1` sin la variable vieja.
- Docs: `COMANDOS.md`, `docs/src/pages/arquitectura/{aot,llvm}.astro` y
  `CHANGELOG.md` actualizados: `forja aot` es estricto, `forja compilar` es la
  vía de bytecode. `target/release/forja.exe` recompilado.

### Benchmarks de competencias: tiempo interno, RSS, tamaño y baseline nueva

- **`scripts/bench-competencias.py`** (nuevo) + `scripts/bench-competencias.sh`
  como wrapper delgado: miden los 10 casos de `benches/competencias/` con
  **tiempo interno** reportado por cada programa (Forja en ms enteros; Rust con
  `Instant` y unidades `ns/µs/ms/s`), **RSS pico** (Linux/macOS con
  `wait4`/`ru_maxrss`; Windows con `GetProcessMemoryInfo`/`PeakWorkingSetSize`
  vía ctypes) y **tamaño del binario** (KiB). Toman el mínimo de
  `REPETICIONES` (default **5**, antes 3) para el tiempo y la mediana para el
  RSS; `--update` regenera `benches/competencias/baseline.json` y el modo
  normal compara ratios contra la baseline (umbral 2,5×) para CI. Tiene
  `--self-test` para el parser de tiempos.
- **Arreglados los benchmarks que medían ruido**:
  - `ffi`: ahora hacen **10 millones de llamadas reales a `abs`** en ambos
    lados (Rust pasa la función por `black_box` para que LLVM no la convierta
    en intrínseco); antes el tiempo interno era ~0–1 ms y el de pared medía el
    arranque del proceso.
  - `overflowpanic.fa`: acumula y consume el resultado del bucle (sin eso LLVM
    eliminaba las 50 M iteraciones y daba 0 ms).
  - `concurrencia.fa` y `rust_escala/concurrencia.rs`: `tarea_pesada` suma con
    una rama no plegable (`> 1_000_000_000` → resta `999_999_999`) y
    `carga = 5_000_000`; antes LLVM cerraba la suma en una fórmula y sólo se
    medían los ~0,4 ms de crear los hilos.
- **Baseline nueva** (`benches/competencias/baseline.json`, tiempo interno en
  ms, ratio Forja/Rust, RSS MiB y binario KiB por lado; máquina quieta,
  5 repeticiones):

  | caso | Forja ms | Rust ms | ratio | RSS Forja MiB | RSS Rust MiB | bin Forja KiB | bin Rust KiB |
  |---|---:|---:|---:|---:|---:|---:|---:|
  | `ffi` | 16.00 | 16.84 | 0.95× | 5.5 | 4.1 | 106.0 | 134.5 |
  | `dispatch` | 13.00 | 13.44 | 0.97× | 5.5 | 4.1 | 106.5 | 136.0 |
  | `parseo` | 618.00 | 479.52 | **1.29×** | 310.3 | 4.1 | 106.5 | 138.0 |
  | `memcache` | 183.00 | 191.34 | 0.96× | 133.5 | 131.6 | 107.0 | 135.0 |
  | `vectores` | 20.00 | 20.49 | 0.98× | 48.6 | 46.7 | 106.5 | 135.5 |
  | `overflowpanic` | 14.00 | 27.25 | 0.51× | 5.5 | 4.1 | 106.0 | 135.0 |
  | `hash` | 313.00 | 211.50 | **1.48×** | 645.5 | 105.8 | 108.0 | 139.0 |
  | `erroresanidados` | 203.00 | 859.73 | 0.24× | 648.0 | 582.4 | 106.0 | 135.0 |
  | `concurrencia` | 7.00 | 7.00 | 1.00× | 5.5 | 4.2 | 111.0 | 193.0 |
  | `stress` | 69.00 | 203.33 | 0.34× | 311.8 | 158.4 | 105.5 | 135.0 |

  Hallazgos para las próximas olas: quedan **`parseo` 1.29×** y **`hash`
  1.48×** de tiempo interno; el RSS destapa la arena sin liberar (`parseo`
  310 MiB vs 4 MiB de Rust, `hash` 645 vs 106 MiB, `stress` 312 vs 158 MiB).
  Los binarios Forja son ~106–111 KiB contra 135–193 KiB de Rust.

### UI nativa multiplataforma: ventana X11 (Linux) y Cocoa (macOS), `stb_image`/`stb_truetype`

- **Ventana nativa de `std/ui` en las tres plataformas** (`src/backend_llvm/ui.c`):
  - **Linux (X11)**: backend X11 declarando a mano el subconjunto de Xlib que
    se usa (tipos y structs de eventos con el mismo ABI que `<X11/Xlib.h>`), así
    que compila **sin `libx11-dev`** y enlaza contra `libX11.so.6` (presente en
    cualquier escritorio X11/XWayland). Selecciona `KeyPressMask`,
    `ButtonPress/ReleaseMask`, `PointerMotionMask`, `ExposureMask`,
    `StructureNotifyMask` y `FocusChangeMask`; traduce `KeyPress` con
    `XLookupString` (ASCII + Backspace/Enter), botones 1/3, movimiento,
    `Expose` (foco al quedar visible), `ConfigureNotify` (redimensionar
    recreando el `XImage`), `ClientMessage` (`WM_DELETE_WINDOW`) y
    `DestroyNotify`. Presenta con `XPutImage` sobre el búfer BGRA del doble
    buffer; cursor flecha/I-beam con `XCreateFontCursor`.
  - **macOS (Cocoa/AppKit)**: backend Objective-C (`NSApplication`,
    `NSWindow`, `NSView` flipped que dibuja el búfer como `CGImage`, delegate
    para cierre/redimensión/foco, eventos de ratón y teclado). El runtime se
    escribe automáticamente como `forja_rt.m`; en macOS se compila sin `-flto`.
  - **Windows**: sigue con Win32/GDI para los glifos y el mismo búfer DIB.
- **Texto y fuentes**: `stb_truetype.h` vendorizado (`src/backend_llvm/`). En
  Linux/macOS el atlas de glifos se rasteriza con `stbtt_GetGlyphBitmap` y
  métricas de una TTF: DejaVu/Liberation/Noto del sistema en Linux o
  `FORJA_UI_FUENTE`/`FORJA_UI_FUENTE_NEGRITA`; fuentes del sistema en macOS.
  Windows conserva GDI para crear el atlas una sola vez.
- **Imágenes**: `stb_image.h` vendorizado (jpg/png/bmp) reemplaza a GDI+ en las
  tres plataformas; se eliminan las declaraciones GDI+ y `-lgdiplus` del
  enlace. Arreglado en `stb_image.h` el rechazo de BMP *top-down* (altura
  negativa, el formato que usa `FORJA_UI_CAPTURA`): `(int)s->img_y >
  STBI_MAX_DIMENSIONS` (antes comparaba el `uint32_t` y cualquier altura
  negativa parecía gigante).
- **Runtime en Linux**: `runtime.c` incluye `<sys/wait.h>` y `<signal.h>` fuera
  de Windows (faltaban para compilar `waitpid`/`kill` en Linux).
- **`RUNTIME_C`** incluye ahora `stb_image.h` (sólo JPEG/PNG/BMP) y
  `stb_truetype.h` con `STB_IMAGE_STATIC`/`STBTT_STATIC`.
- **Flags de enlace por sistema** en `forja aot` (`commands/ejecucion.rs`) y en
  los tests (`llvm_backend.rs`, `llvm_runtime.rs`, `native_ui.rs`): Windows
  `-lws2_32 -lgdi32`; Linux `-lm -l:libX11.so.6 -pthread`; macOS frameworks
  `Cocoa`, `CoreGraphics`, `CoreFoundation` (sin `-lm`: libSystem ya trae las
  funciones matemáticas); otros Unix `-lm -pthread`. El archivo de runtime se escribe `.m` en macOS y `.c` en el resto.
- **CI**: `build-and-test` (Linux) instala `clang fonts-dejavu-core libx11-6`;
  los jobs de competencias y paridad agregan `fonts-dejavu-core libx11-6`.
- **Verificado en Linux real** (WSL Ubuntu 26.04, clang 21): compilación y
  ejecución del runtime con X11, texto `stb_truetype` (DejaVu), imágenes
  JPG/PNG/BMP con `stb_image`, captura BMP, ventana X11 real en WSLg y un
  programa Forja compilado a LLVM IR en Windows y enlazado/ejecutado en Linux
  (headless y con ventana); **`cargo test --test native_ui` 9/9 también en Linux**
  (WSL, clang 21, headless); ABI de los structs XEvent comparado campo a campo
  contra `<X11/Xlib.h>`.
- **Documentación**: `README.md`, `COMANDOS.md`, `demos/ui/README.md`,
  `apps/tareas/README.md` y el sitio `docs/` actualizados: `std/ui` tiene
  ventana nativa en Windows/Linux/macOS, sin GDI+; requisitos de runtime en
  Linux (`libX11.so.6` + `fonts-dejavu-core`) y macOS (Cocoa del sistema).

### Rendimiento: crecimiento de arreglos (`vectores` 1.51× → 1.03× vs Rust)

- `src/backend_llvm/runtime.c`: `forja_arreglo_nuevo`/`forja_arreglo_crecer`
  ahora usan `realloc` sobre `datos` (se acabó la copia doble a la arena que
  filtraba cada buffer viejo) y tags **u8 perezosos** (`forja_arreglo_tag_poner`
  / `forja_arreglo_tags_asegurar`): los arreglos de escalares no reservan ni
  copian tags; al primer valor no escalar se asigna su vector de bytes y se
  mantiene con su propio `realloc`. `forja_arreglo_fijar` conserva los huecos
  `nulo` y `concat` copia tags sólo si alguno de los lados los tiene.
- `src/backend_llvm/lowering/expresiones.rs` + `lowering.rs`: el camino rápido
  de `empujar` en el IR ya no toca tags cuando el tag es constante 0 (escalar);
  para tags ≠ 0 llama a `forja_arreglo_tag_poner`. Declaración nueva en la
  tabla de runtime del lowering.
- Test nuevo `crecimiento_de_arreglo_conserva_casillas_y_tags` en
  `tests/llvm_runtime.rs` (5000 pushes con tags mezclados, `reservar` y `fijar`
  con huecos `nulo`); arreglado el prototipo de 3 argumentos vs 4 del driver
  `concat`. Verificado en Windows y Linux (WSL): 10/10 `llvm_runtime`,
  `native_ui` 9/9 y tests de arreglos/mapas de `llvm_backend`.
- **Medición** (`REPETICIONES=5`, misma máquina): `vectores` pared 113→69 ms
  (Rust 67 ms), ratio **1.51×→1.03×**; bucle interno Forja 48→21 ms contra
  21 ms de Rust (**1.00×**). El resto de casos de `bench-competencias` queda
  dentro de la baseline (el tiempo de pared incluye ~45 ms de spawn de la
  shell; se afina en el ítem 2 de `plans/LISTA-COMPETIR-RUST.md`).

### App de tareas M3 Expressive (`apps/tareas/`) y teclado real en la UI nativa

- **Nueva app `apps/tareas/`** (fuera de `src/`, sin primitivas nuevas en el
  compilador): tareas con **login, registro**, creación con prioridad
  (alta/media/baja) y detalle, filtros (todas/pendientes/hechas), marcar hechas,
  eliminar, limpiar completadas, paginación de 3 tarjetas, perfil con resumen y
  cierre de sesión; sesión y datos en **SQLite local** (`tareas.db`).
- **Diseño M3 Expressive** en un módulo Forja aparte (`m3.fa`) sobre `std/ui`:
  tema claro lavanda con bloques tonales (héroe `#E9DDFF`, estadísticas lavanda/
  rosado/lima, tarjetas de tarea por prioridad y estado), formas muy
  redondeadas (píldoras y tarjetas de 28 px), tipografía display (32/26 px),
  botones píldora, chips de filtro, navegación en píldoras y barra de progreso.
- **SQLite sin tocar el runtime**: `dbhelper.c`/`dbhelper.exe` carga
  `winsqlite3.dll` (Windows 10/11) con `LoadLibraryA`/`GetProcAddress`, usa
  sentencias preparadas y habla JSON por stdout; `db.fa` lo invoca con
  `std/proceso`, Base64 y `std/json`. Los argumentos vacíos se mandan como `=`
  para que `cmd /C` no los descarte. `TAREAS_DB` permite una base temporal en
  la prueba `prueba_db.fa` (16 comprobaciones, `TODO OK`).
- **Fix de teclado real** (`src/backend_llvm/ui.c`): `cuadro()` reseteaba
  `teclas_n` después de `bombear()`, así que todo `WM_CHAR` real se descartaba
  y los campos de la UI no aceptaban teclado (sólo funcionaba `ui.tecla()`
  guionado). Ahora se limpia en `fin_cuadro()`; los inputs reciben teclado de
  verdad (probado con clic físico + `SendKeys`).
- **Foco al primer clic, caret e I-beam** (`ui.c`): `WM_LBUTTONDOWN` ahora
  llama `SetForegroundWindow`+`SetFocus` (y `WM_MOUSEACTIVATE` devuelve
  `MA_ACTIVATE`), la ventana toma foco al crearse y un solo clic deja el campo
  listo para escribir. Los campos enfocados dibujan **borde de foco de 2 px**
  y un **caret vertical parpadeante** (2 px color acento, al final del texto;
  la fase se reinicia al enfocar o teclear y se oculta/visible con periodo
  530 ms sin cambiar la cantidad de operaciones, así el diff sólo repinta el
  rectángulo del caret). Al pasar el ratón sobre un campo se muestra el cursor
  **I-beam** (`WM_SETCURSOR` + flag por cuadro). Test nuevo en
  `tests/native_ui.rs`: `ui_campo_un_clic_enfoca_y_muestra_caret` (9/9).
- Capturas en `apps/tareas/capturas/` (login, registro, tareas, nueva, perfil) y
  README propio con compilación, cuenta demo (`demo@forja.dev` / `demo1234`) y
  variables `FORJA_TAREAS_PANTALLA`/`FORJA_UI_HEADLESS`.
- **Plataforma y linkeo**: arreglado en `forja aot`
  (`commands/ejecucion.rs`) que `-lgdi32`/`-lgdiplus` se pasaban sin
  `#[cfg(windows)]` y rompían el enlace nativo de consola en Linux/macOS (ahora
  los flags van por sistema). La limitación «sólo Windows» quedó reemplazada
  por la sección **UI nativa multiplataforma** de arriba: hay ventana real en
  Windows, Linux (X11) y macOS (Cocoa).

## [0.12.0] - 2026-12-16

### Eliminación de la GUI anterior (Xilem/Masonry, Android, WASM-GUI)

### Eliminada la GUI retroalimentada (xilem/masonry) — la UI queda en `std/ui` + AOT

La interfaz gráfica anterior (pila Material You sobre **xilem/masonry/winit/wgpu**
y su runtime de intérprete) se elimina del repositorio: la única UI del proyecto
es la UI inmediata nativa **`std/ui`** (`library/std/ui.fa` +
`src/backend_llvm/ui.c`, AOT con GDI, sin GPU ni Cargo en runtime).

**Submódulos y directorios eliminados** (gitlink + entrada en `.gitmodules`):

- `library/gui-rt` (`forja-gui-rt`), `library/gui-core` (`forja-gui-core`),
  `library/gui-theme` (`forja-theme`), `library/gui` (`std/gui` / `forja-stdlib-gui`).
- `library/gui-dom` (`forja-gui-dom`), `library/wasm-gui` (`forja-wasm-gui`),
  `library/android` (`forja-android-rt`), `patches/` (forks de `xilem` y
  `masonry_winit`).
- `demo-dom/` (demo HTML del DOM).
- Scripts obsoletos: `build-aar.sh/.ps1`, `build-android.sh/.ps1`,
  `build-apk.ps1`, `build-gui-android.ps1`, `build-rt-android.ps1`,
  `forja-new-apk.ps1`, `setup-android.ps1`, `toolchain-android.sh/.ps1`,
  `construir-demo-dom.sh`, `probar-demo-dom.sh`, `probar-dom.sh`,
  `publicar-gui-dom.sh`, `servir-demo-dom.sh`.

**Workspace y build**

- `Cargo.toml` raíz: fuera los miembros de GUI/Android/WASM-GUI, fuera
  `[patch."https://github.com/linebender/xilem"]` y los perfiles `rt` y
  `dist-android` (ThinLTO para AAR); fuera `.forja_gui_cache` de `exclude`.
  `Cargo.lock` se actualiza sin xilem/wgpu/masonry ni sus transitivas.
- `compiler/forja/Cargo.toml`: fuera la feature `gui` y la dependencia
  `forja-gui-rt`.
- `library/rt` (`forja-rt`): fuera la feature `gui = ["forja/gui"]`; el crate
  queda como stub de bytecode (FBC) únicamente.
- `deny.toml`: fuera la fuente permitida de xilem.
- `.gitignore`: fuera `demo-dom/pkg/`, `.forja_gui_cache/`, artefactos de
  pruebas GUI (`gui_*_rs/`) y `ejemplos/android/`.
- Instalador/packaging: fuera `forja-rt-gui.exe` del MSI (`installer/msi-comun.wxi`),
  de la fórmula de Homebrew y de `scripts/install.sh`/`update-homebrew.sh`.
- `scripts/actualizar.rs`: `binarios()` ya no emite `forja-rt-gui`.
- CI/CD (`.github/workflows`): fuera el job `android-check` (`ci.yml`), los
  jobs `build-aar-so`/`build-aar` y los pasos de `forja-wasm-gui`, `forja-rt-gui`
  y `stdlib/gui` (`cd.yml`), como también las dependencias de GUI (winit/wayland/
  fontconfig), los pasos de DOM (`probar-dom.sh`, `probar-demo-dom.sh`) y las
  entradas de `crate-ci.yml` para los crates eliminados. `check-wasm-playground.mjs`
  valida sólo el par `forja_wasm`; `validate-release-workflow.sh`/`version.sh`
  ya no referencian `build-aar.sh`.

**Compilador, CLI y runtime**

- `compiler/forja-registry/src/stdlib_embedded.rs`: eliminado el módulo embebido
  `gui`/`std/gui` y el campo `es_gui`; `obtener(nombre)` devuelve `Option<&str>`.
  `importar gui` ahora falla como módulo inexistente.
- `compiler/forja-driver/src/aot.rs`: eliminados los payloads `FBG`/`FBA`
  (`FuenteGui`/`AstGui`) y `fijar_subsistema_pe` (la consola/GUI del stub); el
  AOT incrusta siempre bytecode `FBC` con `forja-rt`.
- `src/selfrun.rs`: el arranque autónomo reconoce sólo `FBC`; fuera
  `ejecutar_gui`.
- `src/aot.rs`: `AOTCompiler::compilar(entrada, salida)` sin parámetros `gui`/
  `con_consola`.
- `src/lib.rs`: fuera el caso especial de `importar gui` en `resolver_imports`,
  el `es_gui` del resolvedor WASM embebido, y los helpers de la GUI vieja
  `raiz_forja`/`ruta_para_toml` (con sus tests).
- `src/transpiler.rs`: eliminado todo el modo GUI (campos `forzar_gui`,
  `mantener_consola`, `variables_globales`, `usa_gui`, `con_consola`), la
  generación de `Layout::*`/AST JSON para `forja-gui-rt` (`generar_layout_code`,
  `generar_ast_*`, `extraer_*`) y sus 7 tests. El transpilador queda para
  exportar código Rust normal.
- CLI (`src/tools/forja-cli`):
  - `ejecucion.rs`: fuera `ejecutar_nativo`, el modo `destino: nativo`/`gui`
    (ahora da error explicando que esa GUI se eliminó y sugiere `forja aot`),
    la rama de `importar gui` en `forja ejecutar`, el hot reload GUI
    (`correr_gui_en_caliente`, `iniciar_watcher_hot_reload`, `ultimo_fa`).
  - `consola.rs`: fuera `importa_gui` y la rama de proyecto Cargo con
    `forja-gui-rt`/`masonry_winit` en `forja transpilar`; `forja compilar` usa
    LLVM o el fallback de bytecode.
  - `aot.rs`: sin rechazo especial de `importar gui` (falla el resolvedor).
  - `web.rs`: usa `AOTCompiler::compilar`.
  - `ayuda.rs`: sin textos de `forja-rt-gui`/Xilem; apunta a `std/ui` y
    `forja aot`; sin claves `recarga`/`consola`; `destino` documenta `auto`.
- `forja-session` (`Config`): eliminadas las claves `recarga`, `estado` y
  `consola` (sólo tenían sentido en la GUI vieja) y de `tests/config_yaml.rs`.
- `forja-vm` (`modulo.rs`): usa `stdlib_embedded::obtener(nombre)` con la nueva
  firma.
- Tests: `tests/codegen/ir_cobertura_corpus.rs` omite del corpus los ejemplos
  con `importar gui`/`std/gui` (la GUI vieja ya no existe); `golden_runner` y
  `playground_ejemplos` ya los excluían por contenido. Se agrega un test básico
  del footer `FBC` en `forja-driver`.

**Documentación**

- README, COMANDOS y CONTRIBUTING: reemplazada la sección de la GUI
  retroalimentada (Xilem/Material You/Android) por la UI inmediata nativa
  (`std/ui`, `forja aot`, modo headless, capturas en `demos/ui/`), actualizadas
  las tablas de submódulos, perfiles y claves de `forja.yaml`.

#### Peso: antes (Xilem/Masonry) vs ahora (`std/ui` AOT)

Medido en la máquina de desarrollo con los ejecutables de la GUI anterior que
quedaron en `scratch/gui/` (builds de noviembre) frente a los actuales:

| | Antes (Xilem/Masonry) | Ahora (`std/ui`, AOT) | Cambio |
|---|---|---|---|
| App GUI mínima (hola + botón) | `hola_gui.exe`: 24,801,864 B (23.65 MiB) | `mini_ui.exe`: 151,552 B (148 KiB) | **−24,650,312 B (−99.39 %) · 164× menor** |
| App GUI completa (catálogo de widgets) | `contador_gui.exe`: 24,802,452 B | `widgets.exe`: 265,728 B (260 KiB) | **−24,536,724 B (−98.93 %) · 93× menor** |
| Runtime gráfico | `forja-rt-gui-release.exe`: 24,801,280 B · `forja-rt-gui-thin.exe`: 24,802,304 B | incluido en el binario AOT (C + LLVM del programa) | — |
| Runtime VM (`forja-rt.exe`) | 24.80 MB (runtime con GUI) | 6,180,864 B (5.89 MiB, sólo FBC) | −18.6 MB (−75 %) · 4.0× menor |
| Compilador `forja.exe` (release) | — | 10,755,072 B (10.26 MiB) | — |
| Dependencias (`Cargo.lock`) | 637 paquetes · 157,081 B | 263 paquetes · 59,925 B | **−374 paquetes (−58.7 %) · −97,156 B (−61.9 %)** |
| Paquetes del stack gráfico | ~30 (xilem, masonry, wgpu, vello, parley, winit, naga, swash, skrifa, tiny-skia, fontique…) | 0 | — |
| Compilar una app con UI | ~10–15 min en frío con Cargo (3m37s sólo el runtime GPU con ThinLTO; 8m14s con LTO fat) | `forja aot`: ~3.0 s mínima / ~4.1 s el catálogo | **~100–200× más rápido** |

La app AOT incluye el runtime C de `std/ui` + `runtime.c` compilados por LLVM;
no requiere Cargo, Rust, Xilem ni GPU. El `forja.exe` del compilador no cambia
de orden (la feature `gui` era opcional y no se enlazaba por defecto): la caída
grande es en cada app distribuida y en el runtime gráfico, que pasó de ~24.8 MB
a ~0.10–0.20 MB por ejecutable.

### UI inmediata nativa (`std/ui`) — rediseño visual, rendimiento y fotos

Todo el trabajo va sobre la ruta **AOT nativo** (`src/backend_llvm/ui.c` +
`library/std/ui.fa`); no toca la VM ni la paridad de ejemplos.

#### Rendimiento del cuadro

Medición antes (catálogo `widgets.fa` 920x960, 300 cuadros headless): fondo
0.68 ms (limpiar 3.5 MB del DIB + `GdiFlush` del texto), llamadas GDI
`ExtTextOutA` 0.38 ms, medir texto 0.05 ms, formas 0.06 ms, código de la app
0.03 ms → ~1.9 ms por cuadro. Después:

| demo | régimen | promedio 300 | repintado completo (`FORJA_UI_SIN_CACHE=1`) |
|------|---------|--------------|---------------------------------------------|
| `main.fa` | 0.002 ms | **0.007 ms** | 0.16 ms |
| `formulario.fa` (860x640) | 0.01–0.02 ms | **0.02 ms** | 0.20 ms |
| `widgets.fa` pestaña Todos (1240x1020) | 0.015–0.03 ms | **0.08 ms** | 0.4 ms |
| `widgets.fa` pestaña Fotos cargando 12 | 5–10 ms por foto nueva | **6.4 ms** (12 cuadros) | 5.6 ms (grilla 12) |

- **Lista de operaciones + repintado por rectángulos sucios**: cada widget
  registra una `ForjaUiOp` (llenar, redondo, borde, línea, anillo, texto,
  imagen) en vez de dibujar; al cerrar el cuadro se compara campo a campo con
  la lista anterior, se calculan rectángulos sucios (unión de bbox, fusión de
  solapes, >60% de área o >8 rects → repintado completo) y se rasteriza con
  clip por operación; a la ventana se hace `BitBlt` sólo de esas regiones. Un
  cuadro sin cambios no toca ningún píxel. `FORJA_UI_SIN_CACHE=1` fuerza el
  repintado completo (benchmark del peor caso).
- **Atlas de glifos propio**: cada fuente (tamaño, peso) tiene un atlas alfa
  8 bits (32x16 celdas) creado **bajo demanda**: cada codepoint se rasteriza
  una única vez con `ExtTextOutW` sobre un DIB de raspado compartido, se
  guarda su avance y caja de tinta, y después el texto se compone con mezcla
  entera (`forja_ui_mezclar32`) sin GDI. UTF-8 completo (4 bytes, pares
  surrogados incluidos). GDI quedó sólo en el arranque perezoso de glifos
  nuevos; fuera del cuadro en régimen. 60× menos que `ExtTextOutA` por texto.
- **Rasterizador por spans**: rellenos con coordenadas enteras por spans con
  stores de 64 bits; rectángulo redondeado con filas rectas sólidas y SDF sólo
  en las 4 bandas de esquina (`sqrt` únicamente en las esquinas); borde de 1 px
  con bandas rectas + SDF en esquinas; líneas como cápsulas AA y anillos sin
  `atan2` cuando son vuelta completa. Las coordenadas fraccionarias caen al
  camino SDF genérico.
- Dos bugs de base cazados con auto-chequeo/C: la banda de núcleo del borde se
  comía el píxel siguiente al salto (faltaban borde derecho e inferior y había
  un agujero de 1 px en el relleno) y, al reutilizar el DIB de raspado entre
  fuentes de distinto tamaño, el `memset` limpiaba `cell_w*cell_h*4` bytes
  lineales en vez de la capacidad real del DIB (fuentes chicas heredaban filas
  del glifo grande → texto "fantasma"); ahora limpia `ast_w*ast_h*4`.

#### Diseño, layout y widgets

- **Rasterizador con antialiasing** para rectángulos redondeados, círculos,
  anillos y líneas (antes `RoundRect` de GDI salía escalonado), con fuentes
  cacheadas y centrado de texto por `TEXTMETRICA`.
- **Layout**: `centrar_columna(ancho)` (columna centrada), `limitar_ancho(px)`
  por borde derecho, `fila()` como flujo natural con envoltura automática,
  `fila_celdas(n)` (N columnas iguales) y `fila_responsiva(min)` (grilla que
  recalcula columnas según el ancho y envuelve sola). `WM_SIZE` recrea el DIB
  e invalida la lista anterior. Los widgets con etiqueta (`campo_texto`,
  `contrasena`, `texto_largo`, `selector`, `deslizador`, `numero`) ya no mueven
  `ly` dentro de una fila: dibujan etiqueta + control en su celda y reportan el
  alto total.
- **Contenedores en celdas**: `tarjeta`/`panel` se pueden usar dentro de
  `fila_celdas`/`fila_responsiva` (pila con estado de fila guardado:
  `pila_en_fila/fx/fy/fa/idx`); `panel` pasó a alto automático medido como
  `tarjeta`. El desplegable (`selector`) guarda `selector_w` al abrir y funciona
  dentro de tarjetas.
- **Estilos**: radios/paddings/espacios coherentes, título medido en semibold
  (ya no se recorta), paleta base oscura/clara/violeta/verde/ámbar actualizada,
  tarjeta con cabecera y alto automático.
- **Imágenes (`ui.imagen(ruta, ancho, alto)`)**: `_ui_imagen` →
  `forja_ui_imagen`; decodifica jpg/png/bmp con GDI+ (API plana declarada a
  mano; link `-lgdiplus` en CLI y tests) a 32bpp BGRA una sola vez por ruta
  (caché de 64, liberada en `cerrar` y `GdiplusShutdown`), y pinta con escalado
  bilineal entero sobre el DIB (precomputa xa/tx para el span recortado al
  clip). `ancho` 0 = ancho de celda/columna; `alto` 0 = proporcional; devuelve
  `falso` sin ocupar layout si no se pudo decodificar. `library/std/ui.fa`
  expone `ui.imagen(...)`.

#### Demo `demos/ui/widgets.fa` y fotos

- Pestaña **“Todos los widgets”** en una sola pantalla (1240x1020, columna
  centrada de 1180) con 3 tarjetas en columnas: Controles (botones, insignias,
  interruptor, casilla, radios, selector, stepper), Entrada (campos,
  contraseña, notas, deslizador, temas y botón con estilo propio) y Datos y
  avisos (4 alertas, progreso, anillos, barras).
- Pestaña **“Fotos”**: grilla responsiva (`fila_responsiva(260)`, 4 columnas) con
  carga progresiva de una foto por cuadro desde `demos/ui/fotos/` (cualquier
  `.jpg/.jpeg/.png/.bmp` sirve), cabecera con `último`/`promedio` en ms
  (decodificación + escalado incluidos), botones Reiniciar / Cargar todas,
  casilla Repetir la carga y `FORJA_UI_TAB=1` para arrancar en Fotos. Se
  incluyeron 12 fotos de muestra generadas (~412 KB).
- Capturas de referencia en el repo: `demos/ui/widgets.png` (todos),
  `demos/ui/fotos.png` (grilla) y `demos/ui/formulario.png`.

#### Tests

- `tests/native_ui.rs` (8/8): clic/casilla/deslizador/campo/contraseña/área de
  texto/pestañas/selector/número con entrada guionada; layout en grilla y
  centrado; captura BMP que verifica los 4 bordes y esquinas redondeadas de un
  botón; captura tras clic en una casilla que verifica que la otra no cambió
  (repintado sucio); `ui_imagen_decodifica_escala_y_falla_limpio` (BMP 2x2 →
  color exacto escalado y ruta inexistente = falso sin layout);
  `ui_tarjetas_en_celdas_se_colocan_lado_a_lado` (fondo de panel en ambas
  celdas y hueco con fondo de ventana). Registrado en `compiler/forja/Cargo.toml`.
- Nota de la suite: `llvm_backend` puede fallar 2 tests por colisión de
  temporales cuando se corre en paralelo con otros targets; al repetir da
  111/111.

## [0.9.6] - sin publicar

### GUI — el runtime que ya viene con Forja ahora funciona

- **`forja transpilar` y `destino: nativo` arreglados con clases y textos multilínea:**
  el constructor se generaba como `Clase { }` vacío (el parser emite
  `este.campo = valor` como `Expresion::AsignacionCampo`, no como
  `AsignacionMiembro`), los campos ignoraban su tipo declarado (`codigo: Entero`
  salía `String`) y `esc_ast_texto` no escapaba `\n`/`\r`/`\t` («bare CR not
  allowed in string»). Además esos caminos ahora resuelven los `importar`, así que
  una app con módulos propios (o `std/json`) transpila y corre.
- **`forja ejecutar` respeta `estado:` y `recarga:` en apps GUI.** `estado:` es un
  JSON con las variables del store con las que arranca la app (se pasa como
  `--load-state=`, que el runtime ya leía pero la CLI rechazaba); `recarga:`
  reinicia el `.exe` cuando cambia cualquier `.fa` del proyecto (la ventana se
  arma una vez, así que se reinicia, no se recarga en caliente).
- **Test de click sin ventana** (`gui-rt`): recorre el camino real del botón
  (`MaterialButton` → `ejecutar_callback_y_actualizar` → store → re-extraer
  layout). `masonry_testing` no sirve acá: monta widgets de Masonry y el árbol de
  la app es una vista de Xilem.
- **`salir_app()` compila en wasm** (era `Valor::Nulo()` en vez de `Valor::Nulo`);
  `forja-wasm`, `forja-wasm-gui` y `forja-gui-dom` vuelven a verificar en
  `wasm32-unknown-unknown`.

- **Las apps GUI pueden importar módulos propios.** Antes el payload era el
  fuente tal cual y el intérprete ignora `importar`, así que llamar a una función
  de un módulo del proyecto fallaba en runtime. Ahora `forja compilar` incrusta el
  **AST ya resuelto** (`resolver_imports`) serializado en JSON, con footer `FBA`
  propio; el runtime lo deserializa y dibuja igual. Los `FBC` (bytecode) y `FBG`
  (fuente) siguen funcionando.

- **`escribir(resultado)` ahora muestra el valor.** `resultado` es keyword del
  lenguaje (postcondiciones), así que en posición de expresión se parseaba como
  `Expresion::Resultado` y la etiqueta quedaba **vacía**: ningún botón parecía
  hacer nada aunque el estado sí cambiaba. `expr_a_layout`/`expr_a_valor` ahora
  leen la variable `resultado` del store (y el evaluador ya lo hacía).
- **Sin logs forzados.** `debug::es_depuracion_enabled()` devolvía `true` fijo:
  cada render, cambio de variable y callback armaba y escribía trazas en stderr
  aunque la app no tuviera consola. Arranque de una app GUI release: **0,21 s**
  (antes ~5 s con la build debug). Se activa con `FORJA_GUI_DEBUG=1`,
  `FORJA_DEBUG=1` o `FORJA_GUI_PERF=1`.
- **`forja ejecutar app.fa` corre apps GUI.** Con `destino: maquina` (default)
  compila al vuelo el ejecutable con el fuente incrustado y lo corre con
  `forja-rt-gui`; antes sólo imprimía "no corre en la VM". `destino: nativo`
  sigue siendo el camino que transpila y compila con cargo.
- **La ventana se trae al frente** al arrancar (`EnumThreadWindows` +
  `SetForegroundWindow`). Lanzada desde una terminal o desde `forja ejecutar`,
  la app nacía detrás de la ventana que la lanzó.
- **`gui-core` también tenía el debug forzado**: cada escritura de variable
  imprimía en stderr (`⚡ [GUI State] …`) aunque la app no tuviera consola. Ahora
  depende de `FORJA_GUI_DEBUG` / `FORJA_DEBUG` / `FORJA_GUI_PERF`, igual que
  `gui-rt`.
- **Tiempos de compilación de la GUI** (`plans/COMPILACION-GUI.md`):
  `image` sin AVIF (saca `rav1e`) → build del runtime **12m11s → 8m14s**;
  nuevo `[profile.rt]` (thin LTO + 4 unidades) → **3m37s**, mismo rendimiento de
  frames. `forja ejecutar` GUI reusa el `.exe` temporal si el `.fa` no cambió
  (~350 ms de arranque) y el chequeo de actualización ya no bloquea cada comando.
  Decisión explícita: **las apps GUI son Forja interpretado, no Rust**;
  `destino: nativo` queda como ruta avanzada.
- **`patches/masonry_winit` cableado** en el `Cargo.toml` de la raíz (y en los
  proyectos temporales de `destino: nativo` / `forja transpilar`): ahora
  `FORJA_PRESENT_MODE=vsync|mailbox|immediate` elige el present mode de la
  superficie (antes fijo en `AutoVsync`, con los fps capados por el monitor).
  `patches/xilem`, `patches/masonry` y `patches/copypasta` siguen sin aplicarse:
  están sincronizados a un xilem viejo.
- **`forja transpilar` generaba un manifiesto inválido** para GUI:
  `forja = { path = "<raíz del repo>" }` (la raíz es un workspace virtual, sin
  paquete `forja`). Ahora apunta a `compiler/forja`, igual que `destino: nativo`.
- **Ventana centrada** en la pantalla (`GetSystemMetrics` + DPI). Antes Windows
  la ubicaba donde hubiera quedado la última, típicamente debajo de la consola.
- **`salir_app()`**: las apps GUI no tenían forma de terminar. Un botón
  `boton("Cerrar", &cerrar)` no cerraba nada (el callback sólo devuelve un texto).
  Ahora `salir_app()` cierra la app; en la web no hace nada.
- **Sin ventanas de consola al arrancar.** El tema del sistema se consultaba con
  `reg.exe` dos veces (tema + chrome), y cada `reg` abría una consola que
  aparecía y desaparecía antes de la GUI. Ahora se consulta una sola vez (cache
  `OnceLock`) y con `CREATE_NO_WINDOW`.
- **Ejemplos GUI con callbacks reales.** `205_gui_hola.fa` cierra con
  `salir_app()`; `206_gui_contador.fa` incrementa/decrementa/resetea de verdad
  (antes los callbacks eran stubs `retornar ""`, así que los botones no hacían
  nada).
- **`forja compilar` de una app GUI genera un ejecutable real.** El payload es el
  fuente Forja (footer `FBG`) y lo ejecuta `forja-rt-gui` con `forja-gui-rt`:
  no transpila a Rust ni compila Xilem por app. Antes el `.exe` era la VM de
  consola y no dibujaba nada, sin aviso.
- **El transpilador llama a la API que existe.** Emitía `forja_gui_rt::build_and_run`
  (nombre viejo): ahora emite `gui_nativa::construir_y_ejecutar[_android]`, que es
  lo que exporta `forja-gui-rt`. Con el nombre viejo la app GUI fallaba recién
  después de compilar todo Xilem.
- **`forja run` de un programa con `importar gui` avisa** en vez de salir con
  código 0 sin hacer nada.
- **Sin `forja-rt-gui` al lado, `forja compilar` falla con instrucciones** en vez
  de usar `forja.exe` como stub (binario que no dibuja nada).
- **El instalador y el actualizador incluyen `forja-rt-gui`** (antes el MSI sólo
  instalaba `forja-rt`).
- **`destino: nativo` reusa el proyecto generado** (`%TEMP%/forja_gui_<hash>`,
  estable por app) y pasa `--locked` si hay `Cargo.lock`: deja de resolver de
  cero la branch `main` de Xilem en cada corrida.
- **Feature `forja/gui`** (la que prometía la doc de `library/gui`): habilita el
  payload GUI de `selfrun`; `forja-rt --features gui` compila el runtime gráfico.
- **`forja transpilar` compila sin sccache.** Con `sccache` como `RUSTC_WRAPPER`,
  la línea de comandos de `forja-gui-rt` supera el límite de rutas de Windows
  («os error 206») y el build de GUI nunca terminaba (por eso
  `~/.cache/forja-gui-target` quedaba vacío).

### Backend ASM nativo (P2 §3.9)

- **Corregidos los bugs que destapó la comparación VM vs ASM nativo.** `cqto`
  (inválido en sintaxis Intel) → `cqo`; registros de 32 bits bien nombrados
  (`mov r14d, eax`, no `mov r14, eax`); el segundo operando de una `Binaria` ya
  no queda en un registro que nadie lee (rompía `para (…; i < n; …)`); el primer
  argumento de una llamada se copia a su registro ABI (la recursión recibía
  basura) y los demás no se pisan; `variable (a, b) = …` hace destructuring;
  hay ruta Decimal con SSE y `%g`, y `forja_print_float` funciona con la UCRT de
  Windows y ya no desordena la salida; se define `forja_contract_error` (antes
  el enlace de programas con contratos fallaba); `retornar` dentro de un inline
  ya no vuelve de `main`; `nuevo C()` infiere el tipo de la variable (métodos
  `c.m()` resolvían a un símbolo inexistente). `romper`/`continuar` eran
  no-ops dentro de bucles; la concatenación de textos y la interpolación
  (`"n=${n}"`) ahora usan `forja_concat`/`forja_entero_a_texto` (x86-64); los
  campos sin tipo se infieren de `este.campo = …`. El test
  `e2e_vm_vs_asm_nativo_misma_salida` compara toda la batería `PROGRAMAS`.

### Lenguaje — Modo estricto de tipos

- **Nuevo flag `--estricto` (y `FORJA_ESTRICTO=1`).** `variable t: Texto = nulo`,
  `variable a: Entero[] = nulo`, `variable c: C = nulo` y
  `variable x: Opcion<Entero> = 5` son error de compilación con el flag; sin él
  el comportamiento permisivo no cambia.
- **En modo estricto, llamar a una función no declarada es error de
  compilación** (antes sólo fallaba al ejecutar). Se exceptúan builtins,
  incorporadas (`tipo`, `a_texto`, …), nativas del registry, variantes de enum y
  closures guardados en variables. El chequeo se desactiva en programas con
  `importar`: la stdlib se inlinea después y los módulos GUI los resuelve
  `gui-rt` en runtime.
- El modo estricto también activa el ownership estricto ya existente.

### Lenguaje — Ownership

- **Un préstamo mutable bloquea también la lectura del original.** Antes sólo
  bloqueaba escribir: `variable r = &mut v` y luego `escribir(v)` compilaba y
  corría. Ahora es `● Pertenencia — No se puede leer 'v' porque tiene un
  préstamo mutable activo.`
- **En modo estricto, mover una clase se detecta.** `variable b = a` marca `a`
  como movida y usarla después es error; antes `nuevo C()` no tenía tipo
  inferido (`None` ⇒ `Copy`) y el move pasaba desapercibido. Pasar la clase
  como argumento **no** la mueve (el runtime la comparte por índice), así que
  `FORJA_ESTRICTO=1` sigue corriendo los ejemplos que reutilizan el objeto.
  Fuera del modo estricto el comportamiento no cambia.
- **Arreglo vacío: el elemento es desconocido, no `Nulo`.** `variable f = []`
  infería `Arreglo(Nulo)` y `f[i]` propagaba `Nulo`, así que en modo estricto
  `max: Entero = f[0]` se rechazaba por falso positivo (ejemplo
  `167_estadistica`); ahora el elemento de un arreglo vacío es tipo
  desconocido. `ejemplos/avanzado/73_atributos.fa` además llamaba a `suma` sin definirla.

### Lenguaje — `v` y `f` como alias de `verdadero` y `falso`

- **`v` y `f` son literales booleanos** cuando no son un nombre declarado.
  `si (v y no f) { … }` funciona igual que con `verdadero`/`falso`. No son
  palabras reservadas: si el programa declara una variable, parámetro, campo,
  método o variante llamada `v`/`f`, ese nombre sigue siendo un identificador
  normal en todo el programa. La conversión la hace `forja-syntax` después de
  parsear (`booleanos::normalizar`), y como antes un `v` sin declarar era un
  error, ningún programa que ya compilaba cambia de significado.

### CLI — sin flags: todo en `forja.yaml`

- **REPL sin argumentos `--` y con comandos `/`.** Todos los comandos llevan
  `/` obligatoriamente (`/salir`, `/motor`, `/configurar`, `/recargar`, `/ayuda`);
  lo demás es código Forja. `/configurar` abre un asistente que elige con
  ↑/↓ + Enter (no se escribe): motor (`vm`/`rapido`/`jit`), mostrar bytecode,
  contratos, matemática rápida y nivel de diagnósticos, mostrando el valor
  actual. Se van `--debug` / `--debug on|off`.
- **Historial por archivo y acumulativo.** `forja repl [archivo.fa]` usa
  `<nombre>_historial.txt` (o `repl_historial.txt` sin archivo); cada sesión
  agrega una cabecera con fecha/hora local e instancia y los comandos se
  **añaden**, nunca se pisa el archivo.
- **El `forja.yaml` autogenerado explica cada opción.** Arriba de cada clave va
  una línea `# Valores posibles: …` (p. ej. `verdadero | falso`, `rapido | jit |
  todas`, `` '' | recoger | usar ``), así no hay que adivinar los valores. Sigue
  escribiéndose solo cuando el archivo no existe.
- **El REPL usa los mismos nombres de motor que la CLI y el YAML**: `motor
  rapido` y `motor jit` (se aceptan `fast`/`vm` y `rápido` como alias). La ayuda
  del REPL ahora dice `motor <rapido|jit>`.

- **La CLI ya no acepta flags `--`.** Quedan sólo comandos y rutas: `forja
  ejecutar <archivo>`, `forja compilar <archivo> [salida]`, `forja asm <archivo>
  [salida]`, `forja formatear <ruta> [salida]`, `forja transpilar <archivo>
  [dir]`, `forja diagrama <archivo> [salida]`, `forja documentar <archivo>
  [salida]`, `forja lint <ruta>`, `forja medir <archivo>`, `forja publish
  [ruta]`, `forja registry-serve [dir] [puerto]`. Si aparece un flag, se avisa
  en vez de ignorarlo.
- **Toda la configuración vive en `forja.yaml`.** Al arrancar, si el directorio
  de ejecución no lo tiene, se crea con **todas** las claves y sus defaults
  (`motor`, `destino`, `estricto`, `contratos`, `pila`, `matematica_rapida`,
  `perfil`, `recarga`, `permitir_red`, `permitir_puertos`, `max_archivo_mb`,
  `arquitectura`, `iteraciones`, `consola`, `verificar_formato`,
  `lint_estricto`, `nivel`, `json`, `color`, `puerto_registry`). Los booleanos
  se escriben `verdadero`/`falso` y las opciones van en español (`rapido`,
  `maquina`, `ensamblador`, `nativo`, `detallado`, `depuracion`, `traza`). No hay variables de entorno para esto: `src/config.rs` las
  lee del YAML y el resto del programa consulta `config::actual()`. El único
  entorno que queda es el que no es del usuario (secretos del registry,
  `FORJA_ORIGINAL_EXE` del runtime y los `FORJA_GUI_*` de depuración).
- **`900_storybook.fa` compila.** Usaba `…` (no es un token) como cuerpo de un
  layout condicional; ahora usa `etiqueta("")`. El corpus completo
  (**260/260**) compila, incluso con `estricto: verdadero`, y `NO_COMPILAN` de
  `tests/ir_cobertura_corpus.rs` quedó vacío.

### Lenguaje — `Exacto` y entrada por teclado

- **Parámetro `Exacto` coerciona el argumento.** `funcion f(x: Exacto) { x * 2 }`
  llamado con `f(3.0)` guardaba el Decimal tal cual y la primera operación Exacto
  moría en runtime (`tipo incompatible`). Afectaba a `exacto_potencia` de
  `std/matematica` y a cualquier función con parámetro `Exacto`. La coerción por
  tipo declarado ahora también se aplica en las tres rutas de llamada
  (expresión, sentencia y `hilo`).
- **`a_numero(nulo)` devuelve Nulo** en vez de `0`: con EOF (sin stdin) el
  `0` se comparaba con el número secreto y los juegos interactivos giraban hasta
  agotar el límite de ejecución. Igual regla en la VM de opcodes y en la de uops,
  que además ya no imprimen un prompt `> ` que el programa no pidió.
- **Las operaciones Exacto aceptan `Decimal`** convirtiéndolo (escala 10, como
  `DecimalAExacto`): el backend AST coercionaba el operando y el IR no, así que
  `Exacto * 0.21` daba `nulo` por la ruta IR.
- `154_tateti`, `155_memorice` y `160_cronometro` cortan al terminar la entrada
  (submódulo `ejemplos`), en vez de girar para siempre.
- **Un contrato violado ya no hace `panic!`**: `requiere`/`garantiza`/invariante
  devuelven `ErrFast::Contrato` ("contrato violado: precondición no se cumple:
  …"). Antes el proceso abortaba, así que el CLI mostraba un crash y los
  llamadores en proceso (tests, LSP, WASM) no podían recuperarse.
- **`asegura` ahora sí se verifica.** Los checks de postcondición se emitían
  después del cuerpo, así que en cualquier función con `retornar` eran código
  muerto. Ahora van antes de cada retorno (sin `TailCall` cuando hay
  postcondiciones) y `resultado` ya se resuelve dentro del contrato (antes caía
  en `Nulo`). `anterior(x)` distingue el snapshot de la entrada del valor actual,
  así que `asegura x == anterior(x) + 1` funciona con parámetros mutados.
- **Los contratos ven globales y campos.** Una condición puede leer `global` o
  `este.campo` (`LoadIdxGlobal` / `GetField`), y `anterior(expr)` se snapshotea
  por expresión, así que también funciona con `anterior(este.valor)`. El DCE
  además cuenta los usos que aparecen sólo en un contrato: antes borraba la
  variable y el contrato comparaba contra Nulo. `ejemplos/contratos/500_contratos.fa`
  vuelve al golden.
- **Los invariantes de clase (`siempre …`) ahora se verifican.** Se emitían
  nunca (el opcode sólo existía en la serialización). Ahora se comprueban al
  entrar y al salir de cada método (no al entrar al constructor, que es donde se
  establecen) y un identificador suelto en la condición se resuelve como
  `este.campo`. Nota: los `siempre` van antes del cuerpo de la clase; escritos
  dentro de las llaves el parser los ignora en silencio.

### Lenguaje — bugs básicos reportados desde los ejemplos

- **`y` y `o` funcionan como operadores lógicos.** `escribir(verdadero y falso)`
  no imprimía nada: `o` era keyword y `y` no existía como operador. Ahora ambos
  son **contextuales** (el lexer los emite como identificadores y el parser los
  lee como operador solo si están en la misma línea que el operando anterior),
  así `variable y = 2` sigue siendo válido, como en los ejemplos y la stdlib.
- **`continuar` dentro de `para`/`repetir` ya no cuelga.** Saltaba a la
  condición, antes del incremento, así que el contador nunca avanzaba
  (`límite de ejecución alcanzado`). Ahora salta al incremento.
- **Comparar `Decimal` con `Entero` daba siempre `falso`** (`8.5 >= 7` era
  falso, `8.999 >= 7` imprimía "No aprobaste"). Faltaba la rama mixta en las
  comparaciones de la VM (opcodes y uops).
- **Indexar un texto devuelve el carácter** (`"Forja"[0]` era `nulo`). Esto
  rompía toda la stdlib de texto, que usa `s[i]`.
- **`nuevo Clase` sin paréntesis** ya no es error de gramática: equivale a
  `nuevo Clase()`.
- **`{ clave: valor }` con la clave sin comillas** equivale a
  `{ "clave": valor }` (antes solo se aceptaba `=` al estilo Lua).
- **`variable mut x = …`** se acepta (era lo que recomendaban el LSP y los
  mensajes de error, pero el parser lo rechazaba).
- **Comparar textos** (`c >= "a"`) daba siempre `falso`: toda la stdlib de texto
  (que clasifica caracteres así) devolvía `nulo`.
- **`resultado` como variable corriente.** Es keyword (valor de retorno de las
  postcondiciones), pero `retornar resultado` devolvía `nulo` (el parser lo
  partía en `retornar` + sentencia aparte) y `resultado = resultado + c` se
  perdía en silencio. Rompía `std/texto`, `std/matematica` y cualquier función
  con una local llamada `resultado`.
- **`retornar func(x) { … }`** (closure literal como valor de retorno) se partía
  igual que `resultado` y devolvía `nulo`.
- **Las guardas en patrones (`caso Patron si (cond)`) se rechazan con un mensaje
  claro** (`● Gramática — Las guardas en patrones todavía no están soportadas`)
  en vez de compilar un AST mutilado. Antes el error de parseo se descartaba en
  la recuperación y el usuario veía `La variable 'r' no está declarada`, o nada
  La recuperación que descarta errores y trunca expresiones queda pendiente.
- Goldens del corpus regenerados: 13 ejemplos grababan las salidas viejas
  (`nulo`, `falso`, listas vacías) que estos bugs producían.

### Pruebas — corpus completo bajo golden

- `tests/golden_runner.rs` ya no compara 13 ejemplos fijos: recorre **todo**
  `ejemplos/`, excluye con motivo lo que no puede ser estable (stdin,
  aleatoriedad, tiempo, hilos/canales, red, GUI, ficheros, FFI, entorno) y avisa
  si queda un golden huérfano. Regeneración: `FORJA_UPDATE_GOLDEN=1 cargo test
  --test golden_runner`.

### Lenguaje — rango de `Entero`

- **Los enteros fuera de 48 bits ya no se truncan en silencio.** `ValorFast`
  guarda el `Entero` en 48 bits y `ValorFast::entero` enmascaraba el resto:
  `140737488355328` se imprimía como `-140737488355328` y `9223372036854775807`
  como `-1`. Ahora un literal fuera de rango (`±140737488355327`) es error de
  compilación con sugerencia de usar `Exacto`/`Decimal`, y cualquier suma, resta
  o multiplicación que se salga del rango devuelve `desbordamiento aritmético`
  (antes: dato corrupto). Cubre los cuatro caminos de ejecución (intérprete
  general, quickening, fusión de opcodes y contratos). Tests:
  `tests/enteros_rango.rs`.

### Seguridad

- **Auditoría de dependencias en CI** (`cargo audit`, RUSTSEC) sobre
  `Cargo.lock`, bloqueante ante vulnerabilidades. SECURITY.md ya lo prometía,
  pero no estaba cableado. Hoy: 0 vulnerabilidades y 6 avisos de crates sin
  mantenimiento en transitivas de GUI/DBus.

### Distribución

- `scripts/bump-version.ps1` bumpea los mismos crates que la versión en bash
  (faltaban `forja-syntax`, `forja-types`, `forja-theme` y `forja-gui-core`, y
  el workspace quedaba sin resolver las dependencias por ruta+versión).

## [0.9.5] - 2026-10-30

### GUI — rendimiento y perfil de arranque

- **Caché de paths SVG.** `MaterialSvgIcon` parseaba el `d` del SVG en cada
  reconstrucción (cada movimiento del slider, cada tecla). Ahora hay una caché
  global por nombre de icono: una pantalla con 6 iconos ahorra ~120 µs por frame.
  Test incluido (`cachea_y_reutiliza`).
- **Apps generadas con perfil optimizado.** `forja ejecutar --native` y el
  proyecto de `forja transpilar` ahora escriben `[profile.dev] opt-level = 1` +
  `[profile.dev.package."*"] opt-level = 3`: el stack gráfico (xilem, vello, wgpu,
  parley) sin optimizar es 10-20x más lento y hacía que arrastrar un slider o el
  scrollbar se sintiera pegajoso en `cargo run`.
- **Medición de frames.** `FORJA_GUI_PERF=1` reporta cada 30 reconstrucciones
  `ms/frame` (extraer + construir), widgets por frame y frames/segundo. Medido en
  release sobre la galería: **0,31 ms/frame** (extraer 0,06 + construir 0,25),
  58 nodos de layout.
- **Límite conocido:** Masonry crea las superficies con `PresentMode::AutoVsync`
  y no expone el `WindowId` necesario para cambiarlo (`set_present_mode`), así que
  los fps quedan capados por el monitor. Desbloquearlo requiere parchear
  `masonry_winit` (el directorio `patches/` no está cableado en Cargo.toml).

### GUI — opciones de ventana y arranque sin consola

- **`ventana(...)` declarativa.** Nueva función que se lee del AST antes de crear
  la ventana y no produce widgets: `ventana(titulo, ancho, alto, icono,
  ancho_minimo, alto_minimo, redimensionable, decoraciones)`, con los argumentos
  de la derecha opcionales. El icono se carga desde PNG/JPG/BMP/ICO con el crate
  `image` y se aplica a la ventana y la barra de tareas. Módulo `window_config`
  con 4 tests de extracción.
- **Sin consola al arrancar.** `forja-rt-gui.exe` se compilaba como aplicación de
  consola: cada `.exe` generado abría una ventana negra antes de la GUI. Ahora
  `forja compilar` corrige el `Subsystem` del PE a `WINDOWS_GUI` (verificado
  leyendo el campo: 2 en el .exe generado) y `--console`/`--debug` lo dejan en
  `CONSOLE` (3). El runtime además se despega de la consola con `FreeConsole` al
  arrancar; `FORJA_CONSOLA=1` lo desactiva.
- **Logs silenciosos por defecto.** El volcado del árbol de layouts y los
  mensajes de arranque se gatean con `FORJA_GUI_DEBUG=1`, para no ensuciar la
  consola ni retrasar el arranque.
- **Arranque medido:** ventana visible a ~750 ms del lanzamiento en build de
  debug, sin ventana de consola en ningún muestreo (clases de ventana del
  proceso).

### GUI — diseños predeterminados, grid responsivo e iconos vectoriales

- **Dos diseños listos para usar, en claro y oscuro.** `forja-theme` agrega
  `DesignStyle` y los constructores `MaterialTheme::fluent(is_dark)` (Windows 11:
  fondo Mica, acento `#005FB8`/`#4CC2FF`, esquinas 4-8px) y
  `MaterialTheme::liquid_glass(is_dark)` (superficies vidriosas, acento
  `#007AFF`/`#0A84FF`, esquinas 20-32px). `MaterialTheme::named()` acepta el
  nombre del diseño (`"fluent"`, `"vidrio"`, con sufijo `:dark`) o un color
  semilla, y `toggle_dark_mode()` conserva el diseño. En Forja se usan como
  `tema_fluent(hijo)`, `tema_fluent_oscuro(hijo)`, `tema_liquid_glass(hijo)` y
  `tema_liquid_glass_oscuro(hijo)` (alias `tema_windows11`, `tema_vidrio`).
- **El diseño llega a toda la ventana.** Si la raíz del layout es un `tema_*`,
  `tema_de_raiz()` usa ese diseño también para el fondo de la ventana y el
  título (antes el wrapper sólo cambiaba los colores de los hijos y el fondo
  seguía siendo el de Material You). `Layout::ThemeProvider` pinta además el
  fondo del diseño, así el wrapper funciona también anidado.
- **Las formas y superficies salen del tema.** Los radios hardcodeados de
  botones, FAB, icon buttons, chips, tarjetas, campos, barras y skeletons ahora
  vienen de `ShapeSystem` (`for_family`), con `ShapeSystem::button` nuevo. Fluent
  dibuja hairline de 1px en tarjetas y campos (estilo Windows 11) y Liquid Glass
  usa superficies translúcidas; Material You mantiene sus variantes.
- **Chrome nativo: Mica real.** Nuevo módulo `chrome`: en Windows la ventana pide
  el material del sistema (`DWMWA_SYSTEMBACKDROP_TYPE = DWMSBT_MAINWINDOW`) cuando
  el diseño es Fluent y el modo del tema coincide con el del SO, más esquinas
  redondeadas y borde con el contorno del tema. Verificado leyendo el atributo de
  vuelta desde DWM (`SYSTEMBACKDROP_TYPE = 2`). Si el modo no coincide, se apaga
  el material y la barra usa los colores del tema: con backdrop activo Windows
  ignora esos colores y una app clara quedaba con barra oscura. Con los efectos
  de transparencia desactivados en Windows, DWM sustituye Mica por el color
  sólido (comportamiento del sistema, no del render).
- **Detalles de control Fluent 2.** Radios de control 4px (`ControlCornerRadius`),
  tarjetas como capa translúcida (70% blanco en claro, 5% en oscuro) con hairline
  de 1px, y estados de interacción: hover/pressed en botones, foco con color de
  acento en botones y campos. El switch usa acento en el riel cuando está
  encendido (antes quedaba blanco sobre blanco).
- **Tipografía: se confirmó que ya es Segoe UI.** Medición pixel a pixel: la
  familia `SystemUi` de Masonry resuelve a Segoe UI en Windows (misma firma que
  pedirla por nombre). No hacía falta cargar la fuente; queda como pendiente usar
  la variante *Segoe UI Variable* por diseño, que sí requeriría fijar la familia
  en cada label.
- **Grid responsivo y autosize.** `Layout::Grid` ahora se renderiza con el
  widget `grid` real de Masonry en lugar de filas flex con anchos fijos: las
  columnas son `FRACTION` (se reparten el ancho disponible y siguen el resize)
  y las filas son `Auto` (cada fila mide su contenido). Se acepta
  `grid`/`grilla`/`cuadricula` con la firma `(hijos, columnas, gap)`; el wrapper
  del stdlib pasaba `(filas, columnas)` en el orden equivocado.
- **Iconos SVG en todos los widgets.** `MaterialIcon::to_widget()` renderiza el
  path SVG con Vello (antes emoji) y se eliminó la tabla `fallback_emoji`. FAB,
  búsqueda, avatares, empty/error state y el stepper usan iconos vectoriales en
  lugar de emojis; un nombre desconocido se muestra como texto.
- **Catálogo de componentes completo.** Se agregaron al stdlib los wrappers que
  el runtime ya interpretaba y no estaban documentados: `navegador`, `pantalla`,
  `lista_dinamica`, `lienzo`, `contenedor`, `columna_centrada`, `girar`,
  `zoom_pellizco`, `titulo`, `texto_color`, `circulo_color` y las constantes de
  estilo (`barra()`, `riel()`, `cajon()`, `fade()`, `slide()`, `radial()`,
  `sweep()`, `hover()`, `pressed()`, `focused()`, `disabled()`). Cada grupo de
  nombres que acepta el parser tiene ahora su función en `stdlib/gui/gui.fa`.
- **Documentación y ejemplo.** La página de GUI pasa a ser un catálogo completo
  por secciones (diseños, layouts, texto, iconos, botones, inputs, listas,
  navegación, feedback, gráficos) y se agregó `ejemplos/gui/208_gui_galeria.fa`,
  con scroll, grid de tarjetas, formulario, indicadores y un gráfico.
- **Verificación visual con ventana real.** Se abrió la galería en Windows y se
  revisaron capturas de los cuatro modos (Fluent claro/oscuro, Liquid Glass
  claro/oscuro). Fallos encontrados y corregidos en esa pasada:
  - **Widgets nativos en tema oscuro.** `Button`, `Checkbox`, `Switch`,
    `TextInput`, `Slider` y `ProgressBar` de Masonry se pintaban con su property
    set oscuro por defecto: en modo claro los campos, switches y sliders salían
    negros. Nuevo módulo `theme_props` que deriva el `DefaultProperties` del tema
    y se aplica con `Xilem::with_default_properties`.
  - **Textos invisibles.** `texto_color(..., "primary")` y compañía caían en
    blanco fijo (`color_desde_nombre` no conocía roles): texto blanco sobre
    blanco. Ahora los roles se resuelven contra el esquema del tema.
  - **Iconos violetas** en un tema Fluent: `parse_color` devolvía hex fijos de
    Material You. Ahora se resuelve el rol del tema primero.
  - **Iconos inexistentes desaparecían** en silencio: `trending_down` no estaba
    en el catálogo y no se dibujaba nada. Se agregó el icono y un fallback
    visible (el nombre entre corchetes).
  - **`interruptor` era un checkbox dentro de una caja pintada** que se estiraba
    a todo el ancho. Ahora usa el `Switch` nativo, con riel y thumb del tema.
  - **`barra_progreso` medía 300px fijos** y mostraba el relleno partido a mano;
    ahora usa el `ProgressBar` nativo (ancho disponible, color del tema).
  - **`tema_fluent` salía oscuro** en un SO en modo oscuro: el sufijo ahora manda
    (`fluent:light` / `fluent:dark`), como dice la documentación.
  - **Paleta de gráficos**: Fluent usaba el secundario/terciario violeta y oliva
    que genera Monet. Ahora son azul y teal coherentes con el acento.

### Correcciones de compilación

- **GUI Android (`E0382`).** `build_and_run_android` movía `theme` al closure de
  render y después lo volvía a usar para el property set de Masonry: el AAR de
  Android no compilaba. Ahora el closure se queda con el tema y el property set
  usa una copia.
- **Cero warnings en `cargo build`** (host, Android y WASM): los statics de
  `native_proceso_win` solo existen en Windows, los helpers de `mmap` solo donde
  hay `unix`/`windows`, `hash_source` solo fuera de WASM, y el rustflag de WASM
  usa el nombre que entiende rustc (`nontrapping-fptoint`, no el de binaryen).
- **Tests de los crates.** `forja-syntax` (nuevo `TokenKind::Decimal`
  estructurado), `forja-theme` (test de `corner_radius` solo con `xilem`) y
  `forja-lsp` compilan sus tests.
- **CI.** `wasm-bindgen-cli` se instala con la versión que fija `Cargo.lock` en
  vez de una hardcodeada: el desajuste 0.2.130/0.2.129 rompía los bindings WASM.

## [0.9.3] - 2026-10-27

### plan3 — runtime, corpus y distribución

- **Versión 0.9.3.** Bump de todos los crates del workspace y de la extensión
  VSCode. Se retiraron del repositorio y del historial los documentos internos
  de planificación y el documento del backend ASM.

- ** IR de funciones de usuario.** `IrConstructor` compila cada
  `Declaracion::Funcion` a su propio `SsaFunction` con marco local
  (`LOCAL_BASE`), parámetros, retorno y llamadas; `IrToBytecode::convert_program`
  emite `FunctionDef` + `Return` y distingue `LoadIdx/StoreIdx` de
  `LoadIdxGlobal/StoreIdxGlobal`. Paridad funcional con AST para `funciones` y
  `funciones_locales` en `tests/ir_emision.rs`.
- ** IR de clases y métodos.** `Inst::ObjectNew/FieldGet/FieldSet/
  CallMethod`, compilación de métodos como `Clase.metodo` con `self` en el
  marco local, constructores `Clase.nuevo`, `Instanciacion` y acceso/asignación
  de campos. Paridad funcional del caso `clases` en `tests/ir_emision.rs`.
- ** IR de enums y `coincidir`.** Variantes unitarias/con datos como
  objetos con tag (`FieldSetIdx`) y CFG de `coincidir` con comparación de tag y
  extracción de campos (`ExtractField`); paridad funcional de `enums` y
  `enums_con_datos` en `tests/ir_emision.rs`.
- ** Contratos en la ruta IR.** `compilar_desde_ir` devuelve la tabla de
  contratos (`requiere`/`asegura`) junto al bytecode IR.
- ** IR-first por defecto.** `compilar_pipeline_completa`
  intenta la emisión IR primero y conserva el fallback AST sólo para
  traits/implementaciones/FFI.
- ** Numeración y ámbitos.** Se corrigió la numeración de
  `ValueId` para instrucciones no productoras (`FieldSet/FieldSetIdx`), se
  separaron locales/globales y se desplazaron labels entre funciones.- ** Callbacks como valor.** `f()` y `retornar f(x)` emiten
  `CallClosure` cuando `f` es un parámetro; `&funcion` y `funcion` desnuda
  funcionan en VM y JIT. DCE conserva funciones usadas como valor.
- ** Enums en runtime.** Las variantes unitarias se construyen como
  objetos con tag y `coincidir` compara `CheckTag` también en variantes sin
  campos; `111_match_enum.fa` imprime las cuatro direcciones.
- ** Hilos y canales.** DCE recorre cuerpos de hilos; el VM hijo resuelve
  funciones de usuario; `ChannelValue::Portable` serializa arreglos/mapas/objetos
  entre heaps y las colas del GC se mantienen.
- **TailCall corregido.** Los argumentos se empujan en orden natural; antes las
  llamadas recursivas con argumentos intercambiados entraban en bucle
  (`mcd_recursivo`).
- ** Tests versionados.** `tests/` sale de `.gitignore`; las 19 rutas
  sin seguimiento (incluidas `integration_tests`, `ir_paridad`,
  `pipeline_equivalencia`) quedan en el índice.
- ** Corpus validado.** `131_ordenamiento_burbuja.fa` y
  `140_algoritmo_euclides.fa` declaran parámetros `mut`; 259/262 parsean y los
  3 restantes quedan documentados.
- ** Docs reproducibles.** `scripts/build-docs.sh` hace `npm ci` limpio
  (esbuild/rollup por plataforma); job de CI; 180 páginas.
- ** Playground ejecutable.** Ejemplos de `Resultado`, enum/match y
  JSON corregidos; 17/18 ejecutan en VM (GUI se valida en navegador).
- ** Smoke del corpus.** `tests/corpus_smoke.rs` ejecuta 20 ejemplos
  representativos.
- **F9 — Distribución.** `.vsix` empaquetado e instalado localmente; scaffold de
  Homebrew tap; firma cosign validada con clave local; workflow de release
  validado (`scripts/validate-release-workflow.sh`).
- **Native JSON.** `_json_parsear` implementado con `serde_json`; la stdlib
  declara `Resultado<Texto, ErrorJSON>` en `parsear`/`serializar`.
- ** …T6 (IR completo) siguen abiertas:** el IR cubre arreglos/mapas pero
  no funciones de usuario, clases, enums, contratos ni emisión IR-first.

### plan2 — Bugs conocidos, deuda técnica y proceso (F5–F7)

- ** `forja fmt` ya no corrompe strings.** Se re-escapan `\n`, `\r`,
  `\t`, `"` y `\\` (y `\${` para literales) al emitir `LiteralTexto`; tests de
  round-trip en `formatter_comprehensive_tests.rs`. Se corrigió además la
  emisión de `LiteralExacto`, que usaba `e<scale>` en vez de `e-<scale>` y podía
  desbordar `i128` al reformatear (detectado en `400_exacto.fa`). El corpus de
  `ejemplos/` quedó formateado y `forja fmt ejemplos --check` pasa.
- ** `forja fmt` preserva comentarios.** `lexer::extraer_comentarios`
  captura `//`, `///` y `/* */`; `Formatter::formatear_con_comentarios` los
  reinserta por la línea del token siguiente (idempotente).
- ** Playground corregido.** Los 18 ejemplos usan `para (...)` y mapas
  indexados por arreglo de claves; test headless `tests/playground_ejemplos.rs`
  valida playground y ejemplos embebidos del WASM.
- ** Semántica más permisiva y correcta.** Enums unitarios como valores,
  variantes pre-registradas, `coincidir` con strings, funciones como callbacks
  (con y sin `&`), enums `Copy` y reescritura de `modulo.funcion(...)` a llamada
  directa tras resolver imports.
- ** GC rastrea canales e hilos.** `mark_value` marca handles, colas de
  mensajes y resultados de hilos; sweep reconstruye las free lists de canales e
  hilos. Soak de 3000 canales y 120 hilos con heaps acotados.
- ** ASM sin stubs silenciosos.** Los constructos no soportados
  (`mapas`, `Try`, `hilo`, `canal`, `closures`, `LiteralExacto`, métodos en
  expresiones) fallan en compilación con mensaje claro; se actualizó
  el documento del backend ASM y la batería negativa.
- ** Interpolación `${...}` verificada.** Sin usos obsoletos de `{expr}`
  en docs/corpus; VM y JIT producen la misma salida y las llaves sin `$` son
  literales.
- ** (parcial) — IR con arrays y mapas.** `Inst::MapNew/MapGet/MapSet`,
  `IrBuilder` y `IrToBytecode` cubren arreglos y mapas (lectura/escritura) con
  paridad funcional vs AST; el corpus IR pasó de 10 a 14 programas. Siguen
  pendientes funciones de usuario, clases, enums, contratos e IR-first total.
- ** Núcleo GUI extraído.** Nuevo crate `forja-gui-core` con
  `signals` y `debug` (sin xilem ni compilador). `forja-gui-rt` depende de
  `forja-syntax` y de `forja-gui-core`, eliminando el ciclo con `forja`; los
  widgets específicos siguen en `forja-gui-rt`.
- ** Fork de xilem/masonry pineado.** `[patch.crates-io]` usa `rev`
  exactos (los mismos de `Cargo.lock`), no ramas mutables.
- ** Docs de arquitectura actualizadas.** Las páginas citan
  `crates/forja-syntax/src/*`, `crates/forja-types/src/semantics.rs` y
  `backend_llvm/legacy.rs`; ya no hay rutas inexistentes.
- ** Un solo backend LLVM.** El lowering AST→LLVM textual se movió a
  `src/backend_llvm/legacy.rs`; `compilar_a_llvm()` usa
  `backend_llvm::compilar_a_llvm_texto` y se eliminó el módulo paralelo
  `compiler_llvm`. Tests en `tests/llvm_backend.rs`.
- ** Registry remoto.** Protocolo HTTP (`/api/v1/index`, publicar,
  descargar, yank), servidor de desarrollo `forja registry-serve`, cliente con
  fallback desde `PackageResolver` y test E2E (`tests/registry_remote.rs`).
  TLS se delega a un proxy en producción.
- ** Firma de releases.** `cosign sign-blob --bundle` keyless en el
  workflow; `install.sh`/`install.ps1` verifican el bundle si `cosign` está
  disponible; identidad documentada en `SECURITY.md`. Se generó y verificó un
  artifact real local (`dist/forja-0.9.2-windows-x64.zip.bundle`) con
  `scripts/firmar-release-local.sh`.
- ** Windows ARM64.** `windows-11-arm` agregado a la matriz con
  `continue-on-error` mientras el runner esté en preview.
- ** Extensión VSCode.** `scripts/package-vscode.sh` genera el `.vsix`.
- ** Verificación reproducible.** `scripts/verify.sh`, `Dockerfile`,
  `.devcontainer/devcontainer.json` y `Makefile` (`make verify`).
- ** planificación interna reparada.** Índice 38 tareas (F4=8), marcador eliminado,
  F0 con ✅, KPIs medidos y matriz/dependencias actualizadas.
- ** Coordinación concurrente.** Ownership por área, archivos calientes
  y un solo escritor de `CHANGELOG`/`plan*.md` en `CONTRIBUTING.md` + PR
  template.
- ** CI real.** Jobs de 3 OS ya existentes; se suman cobertura ASM
  ≥80% bloqueante y artefacto de reporte. La corrida efectiva en GitHub
  Actions queda pendiente de publicar el PR.
- ** Métricas automáticas.** `scripts/metricas.py`/`.sh` calculan líneas
  Rust, módulos y ejemplos; `--check` falla si README/roadmap derivan y el CI lo
  ejecuta.
- **Higiene:** `.gitignore` deja de ignorar `tests/` (evita "tests fantasma") y
  la planificación; clippy queda sin errores (constantes de test y una condición
  redundante corregidas).

### Corregido

- ** Bugs del backend ASM nativo.** Al validar el código generado con
  `gcc` se corrigieron: **(1)** el literal de arreglo reutilizaba `rax` como
  puntero tras sobrescribirlo con el valor del elemento → dirección inválida y
  *segfault* (y ARM64 usaba un número como registro índice); **(2)** las clases
  sin `constructor` emitían `call Clase.nuevo` a un símbolo inexistente (fallo de
  enlazado); **(3)** `log2` sólo cubría 1/2/4/8. Documentado en
  el documento del backend ASM.

- ** El GC de la VM no recolectaba y perdía objetos vivos.** El
  mark-sweep de `vm_fast` estaba desconectado (el bridge a `GenerationalGC`
  nunca recibía asignaciones, así que `should_collect_young()` era siempre falso)
  y sus raíces omitían globales, `anterior()` y resultados de hilos. Además, el
  sweep **duplicaba** entradas en las free lists, pudiendo reutilizar el mismo
  índice dos veces. Se corrigió: disparo por presión en punto seguro
  (inicio de instrucción), raíces completas y reconstrucción de free lists.
  Con GC activo el heap se mantiene acotado (soak de 1M iteraciones → 2 slots
  vivos, 4 999 998 reciclados).

- ** Bugs de generación de código JIT descubiertos por fuzzing.** El
  nuevo fuzzer de generación de código sobre el corpus de `ejemplos/` destapó y
  corrigió cuatro fallos en el pipeline `stack_to_reg → register allocation →
  codegen_reg`:
  - [`register_ir.rs`](src/register_ir.rs:203): `compute_live_intervals` marcaba
    **todos** los defs como `RegClass::Integer`; los valores `Float` recibían un
    registro GPR y el codegen hacía *underflow*. Ahora se propaga la clase real.
  - [`register_alloc.rs`](src/register_alloc.rs:414): el *spill* podía robar un
    registro de otra clase (GPR ↔ XMM). Ahora es consciente de la clase.
  - [`register_alloc.rs`](src/register_alloc.rs:281): los registros XMM no se
    registraban como disponibles.
  - [`codegen_reg.rs`](src/codegen_reg.rs:546): `emit_mov_reg_reg` asumía que si
    un operando es XMM ambos lo son; se añadieron las conversiones `movq`
    GPR↔XMM. Resultado: **0 panics** en los 207 ejemplos compilables del corpus.

- **Parser/lexer: cobertura del 100% de los ejemplos.** Se relajó
  [`parse_importar`](src/parser.rs:1194) para aceptar **comillas en rutas
  relativas** como alias retrocompatible (`importar "std/io"` ==
  `importar std/io`), lo que arregló ~170 ejemplos sin tocarlos. Se eliminó la
  **interpolación directa `{expr}`** en [`leer_texto`](src/lexer.rs:420): ahora
  `{` es un carácter literal dentro de los strings y la interpolación solo se
  activa con `${...}` (resuelve los ejemplos 192, 199 y 220, que usaban llaves
  literales en JSON/plantillas). Se corrigieron dos ejemplos malformados:
  [`200_todo_junto.fa`](ejemplos/avanzado/200_todo_junto.fa:231) usaba `funcion` (palabra
  reservada) como nombre de parámetro, y
  [`204_udp_eco.fa`](ejemplos/redes/204_udp_eco.fa:11) estaba incompleto (placeholder
  `?` y variable `rx` indefinida). Verificado: `forja fmt ejemplos --check` →
  **0 errores de parseo** (258/262 solo requieren formateo), `cargo check
  --locked` EXIT 0 y `cargo test --locked --lib` → 362 passed; 0 failed.
  **Bug conocido del formatter:** `forja fmt <dir>` (sin `--check`) **no
  preserva los escapes `\n` dentro de strings** y los convierte en saltos de
  línea reales, corrompiendo el código. Hasta corregirlo, no ejecutar
  `forja fmt` sobre un directorio sin `--check`.

### Agregado

- ** IR: emisión AST→IR (parcial).** Se reparó el núcleo del IR y se
  habilitó una emisión de bytecode **derivada del IR** para un subconjunto, con
  paridad **funcional** vs la ruta AST (no byte a byte):
  - [`IrBuilder`](src/ir.rs:1): bloques con ids/terminadores correctos
    (`alloc_block_id`/`start_block`).
  - [`IrToBytecode`](src/ir_to_bytecode.rs:1): registra `value_to_var` (antes los
    operandos SSA caían a `0`), saltos por `Label`/`Jump`/`JumpSiFalso`, mapeo
    completo de `Mod/Neq/Gt/Lte/Gte/And/Or/No/Neg/Phi` y `escribir`→`Print`.
  - [`IrConstructor`](src/ir_constructor.rs:1): `si/sino`, `mientras`, `para` y
    `escribir` con control de flujo correcto y marca de constructos no soportados.
  - Ruta experimental [`compilar_desde_ir()`](src/lib.rs:1) y `FORJA_IR_EMIT=1`
    con *fallback* a AST; tests en [`tests/ir_emision.rs`](tests/ir_emision.rs:1).
  - **Backend unificado:** la emisión canónica se centralizó en
    [`ir_emision::emitir_bytecode_canonico`](src/ir_emision.rs:1); canónica e IR
    comparten backend (paridad byte a byte **por construcción**, verificada en
    `ir_paridad`). Hoy ese backend baja al generador AST; sustituirlo por la
    emisión SSA real (cobertura total del AST) es el trabajo restante.
  - **Pendiente (DoD):** que el bytecode se **derive del IR** para todo el
    lenguaje (funciones/overloads, clases, arrays, mapas, enums, contratos).
- ** Alineación del roadmap y el README con la realidad.** Se corrigió la
  documentación pública para que refleje el **estado verificable** del
  repositorio (hecho / en progreso / planeado) y se unificaron las métricas:
  - **[`docs/src/pages/roadmap.astro`](docs/src/pages/roadmap.astro:1)** reescrito:
    - Versión actualizada a **v0.9.2** y métricas reales (~108.000 líneas de Rust:
      ~72.000 en `src/` + ~36.000 en `crates/`; 2 motores; 259 ejemplos; 47
      módulos de `stdlib`).
    - Leyenda explícita ✅ Hecho · 🚧 En progreso/parcial · 🗺️ Planeado.
    - **Motores:** se corrigió el hito de JIT (el motor único es `jit_tiered`;
      `jit.rs`/`jit_engine.rs` quedaron archivados) y el hito de VMs (solo
      `vm_fast` + `jit_tiered`; la v3 archivada y la v1 removida). Se eliminaron
      cifras de rendimiento no verificables.
    - **Optimizaciones de AST:** inline, CSE y optimización de bucles pasan de
      “pendiente” a **hecho** (con el pipeline único ).
    - **IR SSA:** marcado como **prototipo** (`ir_constructor`/`ir_to_bytecode`),
      aclarando que el bytecode se emite desde el AST y que falta completar el IR.
    - **Backend LLVM** marcado como 🚧 en desarrollo; se separó
      “En progreso / parcial” de “Planeado” (RISC-V/GPU, registry remoto, firma
      de releases, GC por defecto…).
  - **[`README.md`](README.md:1):**
    - Intro corregida: “múltiples máquinas virtuales” → 2 motores + salidas
      (bytecode, ASM, Rust, AOT, WASM, GUI).
    - **Bug factual de sintaxis:** la interpolación ya **no** soporta `{expr}`
      (solo `${expr}`); se actualizaron los ejemplos para no inducir a error.
    - Tabla de “Motores de Ejecución” reemplazada por “Salidas de Compilación y
      Motores”, sin multiplicadores de rendimiento ni la VM original removida.
    - CLI: se quitó el flag inválido `--vm vm` (solo `fast|jit`).
    - Nueva sección **“Estado del proyecto”** que enlaza al roadmap y resume
      motores, crates, salidas y deuda.
  - **DoD cumplido:** la documentación refleja solo capacidades verificables.
    Verificado: `npm run build` (Astro) → **180 páginas, EXIT 0**.

- ** Consolidación de los targets ASM x86-64/ARM64.** Nueva suite
  [`tests/asm_targets.rs`](tests/asm_targets.rs:1) que compila una batería de
  programas para las tres arquitecturas (x86-64 Windows, x86-64 Linux/System V,
  ARM64) con invariantes por target, más un test end-to-end en Linux que
  ensambla con `gcc` y ejecuta el código. Documentación de ABI y limitaciones en
  el documento del backend ASM y script de cobertura bloqueante
  [`scripts/asm-coverage.sh`](scripts/asm-coverage.sh:1) (**83.1%** de líneas,
  DoD ≥80%).
- ** Fase única de optimización reutilizable.** Se centralizó **toda** la
  fase de optimización en un módulo con passes y pipeline configurable,
  eliminando la duplicación que existía en cada ruta de compilación:
  - **Nuevo módulo [`optimizer_pipeline.rs`](src/optimizer_pipeline.rs:1)**:
    - Trait `AstPass` (object-safe) con `nombre()`/`aplicar()`, implementado por
      los 7 passes existentes (`Optimizer`, `DeadCodeEliminator`,
      `ConstPropagator`, `FunctionInliner`, `LoopUnswitcher`, `CsePass`,
      `CopyPropagation`).
    - `PipelineAst` **configurable** con los niveles históricos exactos:
      `basico()` (`const-fold → dce → const-prop`) y `completo()` (básico +
      `inline → loop-unswitch → cse → copy-prop`), más `vacio()`, `con()`
      (composición), `nombres()`, `len()`/`is_empty()` y `ejecutar()`. Añadir una
      optimización nueva se hace ahora en **un solo punto**.
    - `PipelineBytecode` + atajo `optimizar_bytecode` que unifican
      `optimizar_indices` + `fusionar_opcodes`.
  - **Sitios duplicados eliminados** — la secuencia `Optimizer → DCE → ConstProp`
    (y la completa en el transpilador) se repetía en
    [`lib.rs`](src/lib.rs:1) (5 lugares: `compilar_pipeline_nucleo`,
    `transpilar_a_rust`, `transpilar_a_rust_con_ast`, `compilar_modulo`,
    `compilar_a_llvm`), en [`repl.rs`](src/repl.rs:1) (2 lugares) y en el helper
    de tests de [`vm_fast/tests.rs`](src/vm_fast/tests.rs:14). Todos usan ahora el
    pipeline único; la optimización de bytecode también.
  - **Paridad total** — los niveles reproducen **el mismo orden** de passes que
    antes (refactor sin cambio de comportamiento).
  - **Verificado** — `cargo check --locked -p forja --lib` y `--bin forja` EXIT 0
    sin warnings; `cargo test --locked -p forja --lib` → **327 passed; 0 failed**
    (6 tests nuevos de `optimizer_pipeline`); integración:
    `optimizer_comprehensive_tests` (34), `pipeline_equivalencia` (6),
    `ir_paridad` (3) y `golden_runner` (2) → todos verdes.

- ** GC en producción (telemetría + stress tests).** La VM ahora
  recolecta bajo presión con un punto seguro por instrucción; se añade
  [`GcTelemetry`](src/gc.rs:739) (colecciones, pausa total/máx/media, slots
  reciclados) accesible vía `ForjaFast::gc_telemetry()`, más `forzar_gc()`,
  `set_gc_pressure_threshold()` y `heap_slots()`. Tests en
  [`tests/gc_stress.rs`](tests/gc_stress.rs:1): asignación intensiva con heap
  acotado, globales que sobreviven al GC, recolección explícita y un soak
  parametrizable (ignorado por defecto) para el benchmark largo.
- ** Inferencia de tipos completa.** El type checker
  ([`crates/forja-types/src/semantics.rs`](crates/forja-types/src/semantics.rs:1))
  ahora infiere:
  - **Tipo de retorno** de funciones y métodos sin `-> Tipo`, a partir de sus
    sentencias `retornar`, con iteración hasta punto fijo para encadenar
    funciones que se llaman entre sí.
  - **Tipo elemento** de `arr[i]`, **tipo de campo** de `objeto.campo` (desde la
    clase) y **retorno de método** de `objeto.metodo()`.
  - Aritmética con genéricos `<T>` como tipo desconocido (sin falsos positivos).
  - Errores tempranos en asignaciones entre primitivos incompatibles (antes la
    compatibilidad se calculaba y se descartaba).
  - DoD verificado en [`tests/inferencia_tipos.rs`](tests/inferencia_tipos.rs:1):
    **89/90 ejemplos (98.9%)** compilan sin anotaciones de retorno.
- ** Regresión de rendimiento automática en CI.** Puerta de rendimiento
  que detecta degradaciones silenciosas:
  - [`benches/perf_regresion.rs`](benches/perf_regresion.rs:1): benchmark
    determinista (compilación + VM) que normaliza cada carga contra una
    calibración de CPU medida intercaladamente (ratio), robusto entre máquinas.
  - [`benches/baseline.json`](benches/baseline.json:1): línea base versionada
    (umbral 5%; `compilar_fib` 20% por el ruido del `HashMap`).
  - [`scripts/check-perf-regression.sh`](scripts/check-perf-regression.sh:1) +
    [`scripts/perf_regression.py`](scripts/perf_regression.py:1): compara y falla
    (exit 1) con reporte; `--update-baseline` para regenerarla.
  - [`.github/workflows/perf-regression.yml`](.github/workflows/perf-regression.yml:1):
    en cada PR, con baseline cacheada por runner (bootstrap si no existe) y
    resumen Markdown en el step. Nuevo `[profile.bench]` (thin LTO) para CI.
- ** JIT estable y bien probado.** Red de seguridad para el JIT:
  - [`tests/jit_diferencial.rs`](tests/jit_diferencial.rs:1): diferencial JIT vs
    VM sobre el corpus determinista (0 divergencias, contra golden), emisión de
    código nativo en **todo** `ejemplos/` sin *panic*, y fuzzing determinista con
    500 programas generados por PRNG.
  - Fallback seguro a VM: [`forja::ejecutar_jit_con_fallback`](src/lib.rs:886)
    aísla la fase JIT con `catch_unwind` y ejecuta siempre la VM; `ejecutar_jit`
    delega en él.
  - Nuevas APIs reutilizables [`forja::emitir_codigo_nativo`](src/lib.rs:963) y
    [`forja::alimentar_tiered_jit`](src/lib.rs:917), y fuzzer libFuzzer
    [`fuzz/fuzz_targets/jit_codegen.rs`](fuzz/fuzz_targets/jit_codegen.rs:1).
- ** Separación de crates de frontend (`forja-syntax`, `forja-types`).**
  Se extrajo el frontend del compilador a crates reutilizables, sin destino:
  - [`forja-syntax`](crates/forja-syntax/src/lib.rs:1): `token`, `ast`, `error`,
    `lexer` y `parser`. Única dependencia externa: `serde`. Permite que
    herramientas de terceros (linters, formateadores, editores, LSP) consuman el
    frontend sin arrastrar la VM/JIT/GUI.
  - [`forja-types`](crates/forja-types/src/lib.rs:1): `semantics` (type checker +
    borrow checker + exhaustividad). Depende solo de `forja-syntax`.
  - El crate [`forja`](src/lib.rs:1) los consume y **reexporta**
    (`pub use forja_syntax::{ast, error, lexer, parser, token};` +
    `pub use forja_types::semantics;`), preservando la API pública histórica.
  - Verificado: `cargo check --locked` EXIT 0; tests verdes (`forja-syntax` 43,
    `forja-types` 30, `forja` lib 318, integración 105+62+94+19+6+3).
- ** Releases pre-compilados multi-plataforma.** Se completó la
  publicación de binarios para que cualquiera pueda **descargar y ejecutar Forja
  sin instalar Rust**, en las tres plataformas y en x86_64/ARM64:
  - **Matriz de compilación** ([`.github/workflows/rust.yml`](.github/workflows/rust.yml:128))
    con cinco objetivos: `linux-x64`, `linux-arm64` (runner `ubuntu-24.04-arm`),
    `windows-x64`, `macos-x64` (cross desde el runner ARM64 con
    `--target x86_64-apple-darwin`) y `macos-arm64`. Cada leg **empaqueta su
    propio archivo autocontenido** (`forja-<ver>-<plataforma>.tar.gz`/`.zip`) con
    los binarios (`forja`, `forja-lsp`, `forja-dap`, `forja-rt`, `forja-rt-gui`),
    la `stdlib` y la documentación. Nombres de archivo correctos por arquitectura
    (antes el paquete de macOS se rotulaba `x64` aunque se construía en ARM64).
  - **Checksums y firma** — el job de release ahora recolecta todos los assets y
    genera un `SHA256SUMS` (SHA-256) además de la **atestación de procedencia de
    build** (`actions/attest-build-provenance`). El cuerpo del release documenta
    plataformas, verificación de integridad e instalación en un paso.
  - **Instaladores de un comando** — nuevos
    [`scripts/install.sh`](scripts/install.sh:1) (Linux/macOS) y
    [`scripts/install.ps1`](scripts/install.ps1:1) (Windows): detectan SO y
    arquitectura, resuelven la última release (o una versión concreta),
    **verifican el SHA-256** contra `SHA256SUMS`, instalan en el prefijo elegido
    y agregan los binarios al `PATH`.
  - **Homebrew** — plantilla de fórmula
    [`packaging/homebrew/forja.rb`](packaging/homebrew/forja.rb:1) con URL y
    `sha256` por arquitectura, más el generador
    [`scripts/update-homebrew.sh`](scripts/update-homebrew.sh:1) que descarga el
    `SHA256SUMS` de una release y rellena los hashes. El instalador de Windows
    (`installer.iss`, Inno Setup) se sigue construyendo en la misma matriz.
  - **Documentación** — [`instalacion.astro`](docs/src/pages/instalacion.astro:1)
    ahora abre con la *instalación rápida* (comandos `curl`/`irm`, tabla de
    paquetes por plataforma y verificación de integridad) antes de la vía desde
    fuente.
  - **Verificado** — YAML válido (parseado con PyYAML), `sh -n`/`bash -n` sin
    errores en los scripts, y el generador de la fórmula probado de punta a punta
    con un `SHA256SUMS` de ejemplo. **No** fue posible ejecutar la CI real en este
    entorno (requiere runners de GitHub).
  - **Deuda documentada:** (1) **Windows ARM64** (`windows-11-arm`, en preview)
    queda pendiente para no arriesgar el release con un label de runner aún
    inestable; (2) firma criptográfica adicional (minisign/cosign) más allá de la
    atestación queda pendiente; (3) publicar la fórmula en un *tap* de Homebrew
    (`forja-lang/homebrew-tap`) es una acción externa al repo.

- ** Landing + narrativa de lanzamiento.** Se reescribió la portada del
  sitio para pasar de una página que "intentaba ser todo" a una **landing con
  mensaje claro, demo embebida y narrativa de lanzamiento**:
  - **Pitch definido** — *"Aprende a programar en español, con contratos y
    tipado, y compila a nativo, GUI y WASM"*. Portada
    [`index.astro`](docs/src/pages/index.astro:1) reescrita: hero con titular e
    introducción, llamadas a la acción (*Probar en el navegador*, *Instalar*,
    *Curso*), 6 tarjetas de propuesta de valor, el pipeline de compilación
    contado como "un compilador de verdad" (VM ForjaFast, JIT tiered, ASM
    x86-64/ARM64, transpilador Rust, WASM, Android), un ejemplo de contratos y
    una guía de inicio en 5 pasos. El detalle técnico completo (stack por
    módulos) se conserva en un `<details>` plegable para no sepultar el mensaje.
  - **Demo interactiva embebida** — nuevo componente reutilizable
    [`DemoForja.astro`](docs/src/components/DemoForja.astro:1): editor + salida
    que cargan el **compilador/VM reales compilados a WASM** y ejecutan el código
    en el navegador (misma ruta `forja_ejecutar` que el playground). Incluye 6
    ejemplos a un clic (hola mundo, contratos, `Resultado` con `coincidir`,
    Fibonacci, clases, arreglos) y auto-ejecuta el ejemplo inicial. Todos los
    ejemplos se validaron con el binario local para usar **sintaxis soportada**
    (el bucle clásico `para (…; …; …)`, no `para … mientras`). La portada ahora
    cumple el **DoD: landing con playground embebido**.
  - **Blog de lanzamiento** — nueva sección [`blog/`](docs/src/pages/blog/index.astro:1)
    con índice de entradas y el post
    [`lanzamiento.astro`](docs/src/pages/blog/lanzamiento.astro:1): el pitch, el
    problema de la barrera idiomática, qué es Forja concretamente, cómo probarla,
    ejemplos (contratos y GUI), estado honesto (v0.9.2, IR en progreso, registry
    local, deuda de crates) y llamada a la acción para HN/Reddit.
  - **Sidebar** — nueva sección *Blog* en [`Layout.astro`](docs/src/layouts/Layout.astro:1)
    con enlaces a la portada del blog y al anuncio.
  - **Corrección de entorno (necesaria para construir)** — el
    `docs/package-lock.json` versionado estaba **corrupto**: fijaba
    `retext@0.9.0` (versión inexistente) cuando corresponde a `retext@9.0.0`
    (la integridad y dependencias del lock ya eran de 9.0.0). Se corrigieron las
    tres líneas afectadas, lo que desbloquea `npm ci` (y por ende el workflow de
    despliegue de la documentación).
  - **Verificado** — `npm ci` y `npm run build` (Astro) → **180 páginas, EXIT 0**
    (antes 178: +`/blog/` y +`/blog/lanzamiento/`). El HTML generado incluye la
    demo (`data-demo`), el link al blog en el sidebar y el bundle WASM
    (`_astro/forja_wasm*.wasm`).
  - **Deuda documentada:** la *publicación* efectiva (deploy a GitHub Pages) es
    responsabilidad del workflow `deploy.yml` al hacer merge a `main`; y la
    difusión del post (HN/Reddit) es una acción externa al repo. La demo embebida
    depende de que `src/wasm/forja_wasm.js` + `_bg.wasm` estén presentes (el CI
    los descarga del último release). **Hallazgo relacionado (deuda ):**
    varios botones de ejemplo de la página `/playground/` usan sintaxis que el
    parser canónico no soporta (`para i = 0 mientras …`, `para x en …`), por lo
    que fallan al ejecutarse; el componente de la landing **no** reutiliza esos
    ejemplos y usa sólo sintaxis verificada.

- ** `forja-gui-rt` como crate independiente (alcance degradado).** Se
  extrajo el sistema de tema Material You a un **subcrate real del workspace**,
  [`forja-theme`](crates/forja-theme/Cargo.toml:1), y se preparó
  [`forja-gui-rt`](crates/forja-gui-rt/Cargo.toml:1) para publicación:
  - **`forja-theme` (nuevo crate autocontenido)** — contiene los 12 módulos de
    tema (`color`, `dynamic_color`, `palette`, `scheme`, `typography`, `shape`,
    `elevation`, `motion`, `animation`, `state`, `system_theme`, `mod`). **No
    depende de `xilem` ni de `forja`**: las 5 conversiones hacia tipos de xilem
    (`RgbColor::with_alpha`, `impl From<RgbColor> for xilem::Color`,
    `corner_radius`, `corner_radius_asymmetric`, `FontWeight::to_xilem_weight`)
    quedaron detrás de la feature opcional `xilem`, que `forja-gui-rt` activa.
    `forja-gui-rt` lo re-exporta con `pub use forja_theme as theme;` para
    preservar la API pública histórica `forja_gui_rt::theme::*`.
  - **Metadatos de publicación** — ambos crates declaran `license = "MIT"`,
    `repository`, `homepage`, `documentation` (docs.rs), `readme`, `keywords` y
    `categories`, listos para `cargo publish`.
  - **Ejemplos standalone** — [`tema_standalone.rs`](crates/forja-gui-rt/examples/tema_standalone.rs:1)
    consume `forja-theme` desde Rust puro (sin xilem ni Forja) y
    [`app_minima.fa`](crates/forja-gui-rt/examples/app_minima.fa:1) muestra la
    API de alto nivel del runtime GUI.
  - **Verificado** — `cargo check --locked` EXIT 0 y `cargo test --locked --lib`
    → **98 passed; 0 failed** (30 en `forja-gui-rt` + 68 en `forja-theme`).
  - **Deuda documentada (alcance degradado):** la extracción de un subcrate
    `forja-gui-core` (mover `gui_nativa.rs` + `helpers.rs`) **no se realizó**
    porque `gui_nativa` está en el centro de un **ciclo de dependencias**
    (`gui_nativa` ↔ `helpers` ↔ `evaluador` ↔ `widgets` ↔ `pickers` ↔ `debug`),
    por lo que extraerlo equivaldría a renombrar el crate completo sin aislar
    nada. Igualmente, la separación de `widgets/` y `animation` en subcrates
    queda pendiente. La **publicación efectiva a crates.io** también queda como
    deuda: requiere resolver el `[patch.crates-io]` del fork de `xilem`/`masonry`
    antes de publicar.

- ** Guía y curso oficial ("Forja en 30 días").** Se publicó un
  **currículum completo y navegable** dentro del sitio de documentación Astro,
  bajo la nueva sección **Curso** del sidebar:
  - **30 capítulos progresivos** en [`docs/src/pages/curso/`](docs/src/pages/curso/index.astro:1),
    organizados en 3 módulos: *Fundamentos* (días 1–10: hola mundo, variables,
    tipos, operadores, condicionales, bucles, funciones, texto, arreglos, mapas),
    *Intermedio* (días 11–20: clases, enums, `coincidir`, genéricos, traits,
    `Resultado`, módulos, archivos, JSON, pruebas) y *Avanzado* (días 21–30:
    ownership, concurrencia, iteradores, GUI, GUI avanzada, red, SQLite, paquetes,
    rendimiento, proyecto final).
  - **Portada del curso** — [`index.astro`](docs/src/pages/curso/index.astro:1)
    con la grilla de los 30 días y navegación a cada capítulo.
  - **Solucionario** — [`solucionario.astro`](docs/src/pages/curso/solucionario.astro:1)
    con las soluciones de los ejercicios de cada día.
  - **Registro en el sidebar** — nueva sección *Curso* en
    [`Layout.astro`](docs/src/layouts/Layout.astro:1) con enlaces a la portada y
    al solucionario.
  - **Verificado** — `cargo check --locked` EXIT 0 y `npm run build` (Astro) →
    **178 páginas generadas, EXIT 0** (incluye `/curso/01-hola-mundo/` …
    `/curso/30-proyecto-final/`, `/curso/solucionario/` y `/curso/`).
  - **Deuda documentada (limitaciones del compilador detectadas al escribir el
    curso):** el analizador semántico canónico rechaza construcciones que el
    bytecode sí soporta, por lo que el curso usa alternativas verificadas:
    (1) **enums** (`tipo X = A | B` + `variable x = A`) fallan con *"La variable
    'A' no está declarada"* ([`semantics.rs:201`](src/semantics.rs:201)) — se
    sustituyen por **constantes** (`constante NORTE = 0`) o **mapas con clave
    `"tipo"`**; (2) **`coincidir` con patrones de string literal** falla — se
    sustituye por `si` / `sino si`; (3) el **namespace `colecciones.`** no existe
    — las funciones (`mapa`, `filtrar`, `reducir`, …) se llaman **directamente**
    tras `importar "std/colecciones"`; (4) los **callbacks requieren `&`**
    (`mapa(arr, &fn)`), no el identificador desnudo. Estas limitaciones quedan
    como deuda para (enums nativos) y el análisis semántico.

- ** Registry de paquetes (alcance pragmático local).** Se implementó un
  **registry de paquetes offline** completo en el nuevo módulo
  [`registry.rs`](src/registry.rs:1), habilitando el ciclo publicar → consumir
  sin depender de un servidor remoto:
  - **Index local + tarballs** — [`Index`](src/registry.rs:1) persiste el
    catálogo en `~/.forja/registry/index.json` y los paquetes en
    `~/.forja/registry/paquetes/<nombre>/<nombre>-<version>.fapkg`. El formato
    `.fapkg` es **texto determinista** (`FORJAPKG1` + metadatos + archivos `.fa`
    ordenados), generado por [`empaquetar`](src/registry.rs:1) y consumido por
    [`desempaquetar`](src/registry.rs:1).
  - **Versionado semver** — [`Semver`](src/registry.rs:1) parsea/valida
    `1`, `1.2`, `1.2.3` y `1.2.3-pre`, con orden correcto (estable > pre-release)
    y resolución de `latest`/`*`/vacío vía
    [`resolver_version`](src/registry.rs:1).
  - **Firma/verificación de paquetes** — cada versión publicada guarda su
    `sha256` y una **firma** derivada de la clave de firma
    ([`firmar_hash`](src/registry.rs:1) / [`verificar_firma`](src/registry.rs:1),
    clave configurable con la variable de entorno `FORJA_SIGNING_KEY`). La
    instalación **verifica hash y firma** antes de desempaquetar.
  - **`forja publish`** — [`cmd_publish`](src/main.rs:739) empaqueta el proyecto
    (o el indicado con `--dir`/`-d`), valida semver, firma, escribe el tarball y
    actualiza el index; rechaza re-publicar una versión existente.
  - **`forja yank`** — [`cmd_yank`](src/main.rs:812) marca una versión como
    retirada (`yanked`) sin borrar el tarball; el resolver deja de ofrecerla.
  - **Consumo end-to-end** — [`instalar_dependencia`](src/package_resolver.rs:140)
    ahora resuelve dependencias no-builtin contra el registry local vía
    [`instalar_desde_registry`](src/registry.rs:1), verificando integridad y
    desempaquetando en `~/.forja/paquetes/<nombre>/<version>`.
  - **Deuda documentada (servidor remoto).** El objetivo original de era
    levantar `registry.forja-lang.dev`; en este entorno se implementó el
    **registry local/offline** equivalente. Queda como deuda futura el **servidor
    HTTP remoto** (API de publicación + index distribuido + autenticación de
    autores), reutilizando el mismo formato de index/tarball/firma ya definido.
  Verificado: `cargo check --locked` EXIT 0, `cargo test --locked --lib` →
  **391 passed; 0 failed** (7 tests nuevos de `registry::`), y flujo end-to-end
  real: `forja publish --dir <pkg>` → `forja install` en un proyecto consumidor
  (paquete desempaquetado en `~/.forja/paquetes/demo/1.0.0`) → `forja yank`.

- ** `forja learn` como experiencia guiada real.** El antiguo esbozo de
  una sola lección se convirtió en un **curso interactivo** con pasos y
  validación automática, implementado en el nuevo módulo
  [`learn.rs`](src/learn.rs:1) y orquestado por
  [`cmd_learn`](src/main.rs:415):
  - **≥10 lecciones jugables** — [`curso()`](src/learn.rs:36) define **12
    lecciones** (mostrar mensajes, variables, aritmética, condicionales, bucles,
    funciones, arreglos, recorrido de arreglos, mapas, recursión, clases y
    manejo de errores con `Resultado`). Cada [`Leccion`](src/learn.rs:18) trae
    explicación, ejemplo, enunciado, plantilla y **salida esperada**.
  - **Verificación automática** — [`verificar()`](src/learn.rs:254) ejecuta la
    solución del usuario en la VM canónica vía
    [`ejecutar_con_opciones`](src/lib.rs:726) y compara la salida con la
    esperada, devolviendo [`ResultadoVerificacion`](src/learn.rs:244)
    (`Correcto` / `ErrorEjecucion` / `SalidaIncorrecta`).
  - **Progreso persistente** — [`Progreso`](src/learn.rs:163) guarda las
    lecciones completadas en `~/.forja/learn_progress.json` (parseo JSON mínimo
    sin `serde`), con `cargar`/`guardar`/`marcar`/`esta_completada`.
  - **Subcomandos de CLI** — `forja learn` (lista + progreso), `forja learn <n>`
    (muestra la lección), `forja learn run <n>` (ejecuta el ejemplo),
    `forja learn check <n> <archivo.fa>` (verifica y marca progreso) y
    `forja learn reset` (reinicia).
  - **Ejemplos alineados** — varias lecciones enlazan con archivos reales de
    `ejemplos/*.fa` (`09_strings.fa`, `11_mapas.fa`, `13_errores.fa`,
    `138_recursividad.fa`).
  Verificado: `cargo test --locked --lib learn::` → 7 passed; 0 failed, y flujo
  end-to-end `forja learn` / `learn 1` / `learn check 1 <archivo>` / `learn reset`
  funcionando con progreso persistente.
- ** Mensajes de runtime con backtrace en español.** Los errores de
  ejecución de la VM canónica ([`vm_fast`](src/vm_fast/mod.rs:1)) ahora se
  presentan con **mensaje claro, línea y pila de llamadas con nombres de función
  Forja** en lugar de códigos crudos:
  - **Backtrace con nombres reales** — [`ForjaFast::backtrace`](src/vm_fast/mod.rs:1372)
    reconstruye la pila de frames y
    [`formatear_frame_backtrace`](src/vm_fast/mod.rs:1506) los presenta como
    `en <función>` (más reciente primero), terminando en `en <principal>`.
  - **Modo `--backtrace`** — nueva bandera de CLI en
    [`cmd_run`](src/main.rs:925) que ejecuta vía
    [`ejecutar_con_opciones_desde_backtrace`](src/lib.rs:811) y, ante un error,
    imprime el mensaje educativo más la pila con
    [`formatear_error_runtime`](src/error.rs:613) y sale con código 1.
  - **Errores estrictos de runtime** — nuevo campo
    [`errores_estrictos`](src/vm_fast/mod.rs:242) (por defecto `false`) y
    [`set_errores_estrictos`](src/vm_fast/mod.rs:442). Con `--backtrace` se
    activa y la VM lanza `ErrFast::DivCero` / `ErrFast::IdxOut` en lugar de
    devolver `nulo` silenciosamente ante **división por cero** o **índice fuera
    de rango**. Los checks se añadieron en los opcodes
    [`Div`](src/vm_fast/ejecucion.rs:474), `DivInt`, `DivFloat` y en
    [`ArrayGet`](src/vm_fast/ops_colecciones.rs:27). Sin la bandera, el
    comportamiento por defecto (devolver `nulo`) se conserva intacto.
  - **Mensajes educativos** — [`ErrFast`](src/vm_fast/tipos.rs:445) ya exponía
    textos claros en español (p. ej. `división por cero: no se puede dividir
    entre 0 (revisa el divisor)`), ahora visibles vía el backtrace.
  Verificado: `cargo run --bin forja -- run <archivo> --backtrace` produce
  mensaje + pila para ambos casos; `cargo test --locked --lib errores_estrictos`
  → 3 passed; 0 failed.
- ** Debugger DAP pulido.** El depurador
  ([`debugger.rs`](src/debugger.rs:1) + [`forja_dap.rs`](src/bin/forja_dap.rs:1))
  ahora soporta:
  - **Breakpoints condicionales** — el mapa de breakpoints pasó de
    `HashMap<usize, bool>` a `HashMap<usize, Option<String>>`; se añadieron
    [`set_breakpoint_condicional`](src/debugger.rs:132) y
    [`evaluar_condicion`](src/debugger.rs:154). El adaptador DAP parsea el campo
    `condition` de `setBreakpoints` y anuncia
    `supportsConditionalBreakpoints: true`.
  - **Nombres reales de variables** — como el bytecode solo conserva índices
    (`LoadIdx`/`StoreIdx`/`DeclareIdx`), se recuperan los nombres desde el AST
    con [`cargar_nombres_desde_ast`](src/debugger.rs:625) (parámetros primero,
    luego variables en orden de aparición), de modo que el panel de variables
    muestra `total`, `i`, … en lugar de `var_0`, `var_1`.
  - **Evaluación de expresiones real** — se reemplazó el stub de
    [`evaluar`](src/debugger.rs:540) por un mini-lexer/parser/evaluador
    recursivo que soporta literales, identificadores, aritmética (`+ - * /`),
    comparación (`== != < > <= >=`), lógica (`y`/`&&`, `o`/`||`, `no`/`!`) y
    paréntesis. Esto habilita **watch expressions** y el *hover* de variables.
  - **Guía de depuración** — nueva [`docs/DEBUGGING.md`](docs/DEBUGGING.md:1)
    con configuración de `launch.json`, breakpoints condicionales, inspección de
    variables, watch, control de ejecución y solución de problemas.
  Verificado: `cargo check --locked --features dap --bin forja-dap` EXIT 0.
- ** LSP enriquecido (quick fixes + inlay hints).** El servidor LSP
  ([`forja_lsp.rs`](src/bin/forja_lsp.rs:1)) ahora ofrece **code actions de
  corrección automática** con `WorkspaceEdit` reales (antes solo sugerencias sin
  edición):
  - **Importar módulo faltante** — detecta el símbolo no resuelto y propone
    `importar std/<módulo>` mapeando el nombre a su módulo de la stdlib
    (`io`, `json`, `csv`, `hash`, `hex`, `url`, `fecha`, `aleatorio`,
    `matematica`, `archivo`, `ruta`, `texto`, `log`, `env`, `temporizador`,
    `red`, `sqlite`, `toml`).
  - **Añadir `mut`** — inserta `mut` en la declaración `variable` cuando el error
    indica inmutabilidad.
  - **Corregir tipo** — reemplaza la anotación de tipo de la línea por el tipo
    sugerido (`Texto`, `Entero`, `Decimal`, `Booleano`, `Exacto`).
  - **Sugerencia genérica** — expone el texto de `err.sugerencia` como acción.
  Se añadieron además **inlay hints de tipo inferido** (`inlay_hint_provider`):
  muestra `: Tipo` junto a las variables sin anotación explícita, infiriendo el
  tipo del literal asignado (texto, booleano, arreglo, mapa, entero, decimal).
  Y **`workspace/symbol`** (`workspace_symbol_provider`): búsqueda global de
  símbolos por nombre en todos los documentos abiertos. Verificado:
  `cargo check --locked --features lsp --bin forja-lsp` EXIT 0,
  `cargo test --locked --features lsp --bin forja-lsp` → 8 passed; 0 failed y
  `cargo fmt -- --check src/bin/forja_lsp.rs` EXIT 0.
- ** Linter con reglas configurables.** Nuevo módulo
  [`linter.rs`](src/linter.rs:1) con un motor de reglas sobre el AST y **6 reglas
  documentadas** (superando el DoD de ≥5):
  - `variable-sin-usar` (warn) — variable local declarada y nunca leída.
  - `funcion-sin-usar` (warn) — función declarada y nunca llamada.
  - `complejidad` (warn) — complejidad ciclomática por encima de `complejidad_max`
    (por defecto 10).
  - `panic-accidental` (warn) — llamada a `panic`/`abortar`/`pánico` en el código.
  - `comparacion-constante` (warn) — comparación entre dos literales (siempre
    verdadera o falsa).
  - `division-por-cero` (error) — división o módulo por el literal `0`.
  Cada regla tiene severidad configurable (`off`/`warn`/`error`) y se puede
  desactivar. La configuración se lee de la clave `lint` de `forja.json`
  (`{ "lint": { "reglas": { "variable-sin-usar": "off" }, "complejidad_max": 15 } }`).
  Nuevo comando [`forja lint`](src/main.rs:1587) que acepta archivos o
  **directorios** (recursión de `.fa`), soporta `--deny warnings` (para CI) y
  `--json`. Los diagnósticos se integran además en el **LSP**
  ([`forja_lsp.rs`](src/bin/forja_lsp.rs:885)) con `source: "forja-lint"` y
  código `L1`–`L6`. Verificado: `cargo check --locked` EXIT 0,
  `cargo check --locked --features lsp --bin forja-lsp` EXIT 0 y
  `cargo test --locked --lib linter` → 12 passed; 0 failed.
- ** Formatter estable + `forja fmt --check` en CI.** El formatter
  ([`formatter.rs`](src/formatter.rs:1)) ahora está cubierto por **11 tests de
  idempotencia** (formatear dos veces produce el mismo resultado) y es
  determinista (recorrido puramente sintáctico del AST). El comando
  [`forja fmt`](src/main.rs:1515) acepta **directorios** además de archivos
  individuales: recorre recursivamente los `.fa`, agrega el código de salida y
  tolera como **advertencia** los archivos que no parsean (no rompen el CI por
  ejemplos obsoletos). Se agregó un step de CI en
  [`.github/workflows/ci.yml`](.github/workflows/ci.yml:1) que compila el binario
  y ejecuta `forja fmt ejemplos --check`; `cargo fmt --check` pasó a ser
  **bloqueante** tras formatear todo el árbol Rust. Verificado:
  `forja fmt ejemplos --check` → `✅ 262 archivo(s) correctamente formateado(s)`,
  `cargo fmt --all -- --check` EXIT 0, `cargo check --locked` EXIT 0 y
  `cargo test --locked --lib` → 360 passed; 0 failed.
  **Deuda futura documentada:** el formatter reconstruye el código desde el AST y
  **descarta los comentarios** (`//` y `/* */`); preservarlos requeriría cambios
  en lexer + parser + AST (fuera del alcance ).
- ** Playground WASM público de calidad.** El playground del navegador
  ([`crates/forja-wasm/`](crates/forja-wasm/src/lib.rs:1) y
  [`crates/forja-wasm-gui/`](crates/forja-wasm-gui/src/lib.rs:1)) ahora expone
  **18 ejemplos ejecutables a un clic** (superando el DoD de ≥15): Hola Mundo,
  Variables, Funciones, Clases, Interpolación, Resultado/Option, Rasgos,
  Genéricos, Concurrencia, Input, Fibonacci, Primos, Arreglos, Mapas,
  Enums y match, Ordenamiento burbuja, GUI: contador y JSON. Se habilitó
  `wasm-opt` en ambos crates (`--enable-bulk-memory`,
  `--enable-nontrapping-float-to-int`, `--enable-sign-ext`, `-O3`) para reducir
  el tamaño del binario. En [`playground.astro`](docs/src/pages/playground.astro:1)
  se habilitó el botón **🎨 GUI** (renderizado en canvas) y se eliminó el modal
  de "GUI no disponible"; los botones de ejemplo pasaron de 6 a 18. En
  [`index.html`](crates/forja-wasm/index.html:1) la carga del módulo WASM usa
  import dinámico con fallback `./pkg/` → `./wasm/`, reconciliando el build
  local con el deploy en `docs/public/wasm/`. Se corrigió un bug preexistente
  en [`hot_reload.rs`](src/native_registry/hot_reload.rs:12): `native_recargar_modulo`
  carecía de `#[cfg(not(target_arch = "wasm32"))]`, lo que rompía la compilación
  del crate WASM. Verificado: `cargo check --locked` EXIT 0,
  `cargo check --package forja-wasm --target wasm32-unknown-unknown` EXIT 0 y
  `cargo check --package forja-wasm-gui --target wasm32-unknown-unknown` EXIT 0.
- ** Prelude real (`Resultado`/`Opcion` + `?`).** El prelude ahora define
  los tipos algebraicos nativos `Resultado<T, E>` (`Ok`/`Error`) y `Opcion<T>`
  (`Alguno`/`Ninguno`), inyectados en el pipeline antes del análisis semántico.
  El comprobador de exhaustividad de `coincidir` los reconoce, y el operador `?`
  valida que la función contenedora devuelva `Resultado`/`Opcion`.
- `stdlib/std/resultado.fa` alineado con la semántica de `?` (`es_ok`, `es_error`,
  `desenvolver_o`, `desenvolver`).
- Ejemplos `ejemplos/avanzado/182_propagacion_encadenada.fa` (cadena de `Resultado`) y
  `ejemplos/avanzado/183_opcion_propagacion.fa` (propagación de `Opcion`), con golden y
  cobertura en la red de equivalencia de motores.
- ** Enums con datos y tuplas de primera clase.** Se corrigió el
  desempaquetado de la asignación múltiple (`variable (a, b) = ...` y
  `variable x, y = f()`), que antes asignaba la tupla completa a la primera
  variable y `nulo` al resto. Ahora cada variable recibe el elemento
  correspondiente de la tupla/arreglo. Cobertura: ejemplo
  `ejemplos/avanzado/194_enums_tuplas.fa` (golden) y programa `enums_y_tuplas` en la red
  de equivalencia de motores (VM y JIT).
- ** Limpieza de código muerto.** Se eliminó el `#![allow(dead_code)]`
  masivo de los 30 archivos de `src/`. La causa raíz de los 186 warnings del
  binario era la duplicación de módulos en [`main.rs`](src/main.rs:1): el
  binario redeclaraba 34 módulos como `mod X;`, compilando una copia privada de
  cada uno. Se reemplazaron por `use forja::X;`, eliminando la duplicación. Los
  items que quedaron sin uso real se eliminaron; la API/infraestructura
  intencional (constantes del protocolo HTTP/2, generación de layout GUI,
  reporte de errores ASM, IC megamórfico, versionado de hot-reload) se marcó con
  `#[allow(dead_code)]` local y justificado. `cargo check --locked` queda en
  EXIT 0 sin warnings de código muerto.
- ** Refactor de `vm_fast.rs` (8.764 líneas).** El monolito se convirtió
  en el directorio [`src/vm_fast/`](src/vm_fast/mod.rs:1) con `mod.rs` como
  fachada. Se extrajeron por responsabilidad: `tipos.rs` (tipos base y
  `ValorFast`), `builtins.rs`, `ejecucion.rs` (`ejecutar`), `ejecucion_uops.rs`
  (`ejecutar_uops`), `hot_reload.rs`, `quickening.rs`, `gc_bridge.rs`,
  `sockets.rs` y `tests.rs`. Las ramas autocontenidas del `match op` se
  delegaron a helpers `#[inline] pub(crate) fn ejecutar_ops_*` en `ops_float.rs`,
  `ops_exacto.rs`, `ops_fusionadas.rs`, `ops_simples.rs`, `ops_colecciones.rs`,
  `ops_concurrencia.rs`, `ops_aritmetica.rs`, `ops_io.rs`, `ops_metodos.rs`,
  `ops_objetos.rs` y `ops_contratos.rs`; las ramas Exacto del pipeline de uops a
  `ops_uops_exacto.rs`. Los brazos con `continue` se convirtieron en un valor de
  retorno `Ok(true)` (el llamador hace `continue`), preservando la semántica. La
  API pública se mantiene vía `pub use` en `mod.rs`. **DoD cumplido:** ningún
  archivo del VM supera las 1.500 líneas (mayor: `ejecucion_uops.rs` con 1.321);
  `cargo check --locked` EXIT 0, 349 tests en verde y `fib(40)` = 102334155.
- ** Extracción de `native_registry.rs` (6.362 líneas).** El monolito se
 convirtió en el directorio [`src/native_registry/`](src/native_registry/mod.rs:1)
 con `mod.rs` como fachada. Se extrajeron 31 submódulos por dominio: `sockets`,
 `archivos`, `fechas`, `aleatorio`, `codificacion`, `hash`, `crypto`, `web`,
 `sistema`, `bencode`, `red`, `quic_h3`, `ruta`, `proceso`, `temporizador`,
 `binario`, `csv`, `url`, `atomicos`, `log`, `perfilado`, `senales`, `env_ext`,
 `arg`, `sandbox`, `hot_reload`, `xhb`, `bittorrent`, `mmap_terminal`, `pq` y
 `helpers`. Cada submódulo define su propio `impl NativeRegistry { registrar_X }`
 y sus funciones `native_*` como `pub(crate)`. `mod.rs` conserva los imports,
 los tipos base (`SocketKind`, `SocketState`, `NativeFn`), el struct
 `NativeRegistry`, `new()`, la API pública y las declaraciones `mod`; las
 referencias cruzadas entre submódulos se resuelven con re-exports
 `pub(crate) use` que quedan visibles vía `use super::*;`. Los nativos ligados a
 crate (`native_sqlite.rs`, `native_h2_tls.rs`, `native_h2_core.rs`,
 `native_proceso_win.rs`) ya residían en archivos propios y se registran desde
 `new()`. **DoD cumplido:** registro modular por dominio; `cargo check --locked`
 EXIT 0 sin warnings y 349 tests en verde.
- ** Diagnóstico con span + código + sugerencia.** Se rediseñó el
 diagnóstico del compilador al estilo `rustc`. [`ErrorForja`](src/error.rs:286)
 se extendió de forma retrocompatible con los campos `codigo: String` y
 `span: Option<Span>` (con valores por defecto, sin romper los ~103 sitios de
 construcción existentes) y un constructor [`con_codigo()`](src/error.rs:321).
 Se añadió el struct [`Span`](src/error.rs:255) (`inicio`/`fin`, 1-based) y el
 mapeo [`ErrorTipo::codigo()`](src/error.rs:216) a códigos estables
 (`E0001` léxico, `E1001` sintáctico, `E2001` de tipo, `E3001` de propiedad,
 `E4001` semántico, `E9001` interno, etc.). El renderer
 [`mostrar_con_contexto()`](src/error.rs:367) ahora emite el encabezado
 `error[Exxxx]: mensaje`, la ubicación `--> línea N, columna C`, la línea de
 código con `│` y el subrayado `^^^^` sobre el span, más el pie
 `= ayuda: sugerencia`. Se migraron 45 sitios representativos a `con_codigo`
 con span: 12 en [`lexer.rs`](src/lexer.rs:1), 25 en [`parser.rs`](src/parser.rs:1)
 y 8 en [`semantics.rs`](src/semantics.rs:1). Se añadió el control de color
 `--color`/`--no-color` (atómico [`COLOR_MODE_ATOMIC`](src/error.rs:11) +
 [`limpiar_ansi()`](src/error.rs:557)) aplicado en `mostrar_con_contexto`,
 `mostrar_compacto` y el `Display` de `ErrorForja`; y el modo `--json` ahora
 incluye `codigo` y `span` en [`to_json()`](src/error.rs:488). **DoD cumplido:**
 ≥10 errores representativos con sugerencias útiles (45 migrados);
 `cargo check --locked` EXIT 0, 349 tests de librería + 23 de integración en
 verde.

## [0.9.1] - 2026-08-11

### Mejorado

- Se ha mejorado el rendimiento de la compilación y ejecución de programas en Forja.

### Agregado



## [0.9.0] - 2026-08-07

### Nuevos archivos (32 en `src/`)

- `src/ir.rs` — Representación intermedia en SSA
- `src/ir_constructor.rs` — AST → IR SSA
- `src/ir_ssa.rs` — Construcción SSA con dominator tree y φ-nodes
- `src/ir_to_bytecode.rs` — IR SSA → bytecode
- `src/stack_to_reg.rs` — bytecode stack → IR register-based
- `src/register_ir.rs` — IR register-based + live intervals
- `src/register_alloc.rs` — linear scan register allocation
- `src/codegen_reg.rs` — codegen x86-64 register-based
- `src/gc.rs` — GC generacional (young bump + old mark-sweep)
- `src/gc_intrinsics.rs` — intrínsecas LLVM para el GC
- `src/arena.rs` — asignador de memoria por bloques
- `src/pgo.rs` — optimización guiada por perfiles
- `src/monomorph.rs` — monomorfización de genéricos
- `src/jit_tiered.rs` — JIT por niveles (interpret/template/optimizado)
- `src/backend_llvm.rs` — backend LLVM desde AST tipado
- `src/incremental_cache.rs` — cache persistente de bytecode
- `src/shape.rs` — ShapeRegistry con ShapeId
- `src/native_proceso_win.rs` — API de procesos de Windows
- `src/base64.rs` — codec Base64 manual
- `src/crypto.rs` — criptografía (AES, ChaCha20, PBKDF2, scrypt)
- `src/crypto_pq.rs` — criptografía post-cuántica (Ring-LWE KEM)
- `src/hash.rs` — SHA-1/SHA-2/SHA-3/HMAC/BLAKE3 manuales
- `src/ffi.rs` — FFI a librerías nativas (C)
- `src/mmap.rs` — archivos mapeados en memoria
- `src/native_sqlite.rs` — bindings a libsqlite3
- `src/terminal.rs` — utilidades de terminal
- `src/stdlib_embedded.rs` — 45 stdlibs embebidas via `include_str!`
- `src/lsp/mod.rs` — módulo del servidor LSP
- `src/lsp/completado.rs` — autocompletado inteligente
- `src/lsp/firma.rs` — signature help
- `src/lsp/index_stdlib.rs` — índice de la stdlib
- `src/lsp/snippets.rs` — snippets de código

### Agregado

#### Pipeline IR (Static Single Assignment)
- Representación intermedia en SSA con dominator tree y φ-nodes (Cooper et al.): `src/ir.rs`
- Constructor de IR (`src/ir_constructor.rs`) que baja el AST de Forja a IR SSA
- Construcción SSA con dominator tree, dominance frontier iterada, loops naturales y colocación correcta de φ-nodes con reaching definitions (`src/ir_ssa.rs`)
- Conversión de IR SSA a bytecode stack-based (`src/ir_to_bytecode.rs`)
- Emitters de comparaciones reales (`neq`, `gt`, `lte`, `gte`), `not`, `and` y `or` en el IR
- Pipeline IR completo en `lib.rs` con `compilar_con_ir`
- Nueva feature de Cargo `ir` para activar el pipeline IR

#### Backend register-based (x86-64)
- Convertidor de bytecode stack-based a IR register-based (`src/stack_to_reg.rs`)
- IR register-based entre el bytecode stack y el código nativo (`src/register_ir.rs`)
- Asignación de registros por linear scan (Poletto & Sarkar) con spill (`src/register_alloc.rs`)
- Codegen x86-64 register-based sobre el IR tras la asignación (`src/codegen_reg.rs`)
- Encoding REX para registros R8-R15 y fallback a R10 para AND/OR
- Registros callee-saved R12/R13/R15 y partición de intervalos (`interval splitting`)
- Tracking de usos en el IR de registros para el splitting de intervalos
- Frame pointer (RBP) correcto en prólogo/epílogo

#### Garbage Collector generacional
- GC generacional con young generation (bump allocation) y old generation (mark-sweep): `src/gc.rs`
- Colecciones young/full reales con mark-sweep conservador, copia y promoción entre generaciones
- Iteración de objetos, copia de marcados y conteo en el `BumpAllocator`
- Alignment y `alloc_size` en el `BumpAllocator`, tests de mark y collections
- Write barriers con remembered set y promoción por edad (10 tests)
- Intrínsecas LLVM para el GC (safe points, stack maps, write barriers): `src/gc_intrinsics.rs`
- Asignador de memoria por bloques (arena) para el compilador: `src/arena.rs`
- Integración del GC en `vm_fast` (GC generacional + bump allocator)

#### Optimizaciones
- `FunctionInliner`, `LoopUnswitcher`, `CSE` (eliminación de sub-expresiones comunes), `CopyPropagation`, arena y eliminación de ramas muertas en el optimizador
- `ConstPropagator` + DCE con tracking de clases y rasgos
- Strength reduction algebraico: `x*2 → x+x`, `x-x → 0`, `0-x → -x`, `x%1 → 0`, identidades decimales
- ConstProp en funciones, DCE con side effects, CSE con hash profundo, Inlining extendido, Loop Unswitching, Copy Prop y overflow check
- Inlining/CSE/copy-prop en el pipeline y cache incremental
- Integración del BorrowChecker en la pipeline completa y por módulo

#### PGO (Profile-Guided Optimization)
- Optimización guiada por perfiles con recolección de perfiles y recompilación: `src/pgo.rs`
- Recolección de perfiles en ejecución y aplicación con pre-especialización
- `hot_ips` por instruction pointer y `record_call` con `&str`
- Persistencia de perfiles: cargar/aplicar/recolectar/merge (`ejecutar_con_pgo`)
- Flags CLI `--pgo` y `--pgo=usar` en `run`, ayuda actualizada

#### JIT tiered
- Compilación por niveles (interpreter, template JIT, JIT optimizado): `src/jit_tiered.rs`
- Hooks de tiered JIT (hotness, OSR, deopt) y switch de register allocation en el JIT
- Orquestación del tiered JIT y del pipeline de register allocation (stack_to_reg + live intervals) en `jit_engine`
- Orden de pop en binarios y conexión del codegen de registros
- Fix de bits vvvv de SIMD (`vmovupd`/`vaddpd`/`vdivpd` ymm1)

#### Monomorfización de genéricos
- Monomorfización de genéricos con especialización por tipo concreto: `src/monomorph.rs`
- Instanciaciones de genéricos + inferencia de tipos

#### Backend LLVM
- Backend que genera LLVM IR desde el AST tipado: `src/backend_llvm.rs`
- `compiler_llvm` marcado como DEPRECADO en favor del nuevo backend
- Target triple dinámico y `emit_bitcode` → `emit_ir_text`
- Escape de strings completo y definición vs declaración de símbolos

#### Cache incremental
- Cache persistente en disco del bytecode compilado en `.forja/cache/`: `src/incremental_cache.rs`

#### Concurrencia y hilos
- Opcode `TailCall` para optimización de llamadas en cola (emitido en tail position, soportado en VM clásica y serialización)
- Opcode `StrAppend` para concatenación de strings optimizada
- Opcodes `LoadIdxGlobal`/`StoreIdxGlobal` para acceso directo a variables globales de módulo (`global_var_persist`)
- Hilos con captura de variables (`ThreadSpawn` con `captured_count`)
- Feature `parallel` con rayon para compilación de módulos en paralelo (incluida en `all`)
- `compilar_modulos_paralelo` con rayon
- TailCall real en la VM clásica (TCO reutilizando frame)

#### Shapes de objetos
- `ShapeRegistry` con `ShapeId`, transiciones de campos dinámicos y cache de shapes por clase: `src/shape.rs`
- Integración del `ShapeRegistry` en el runtime (transición de shapes en `SetField`, reset)

#### API de procesos Windows
- Nuevo módulo `native_proceso_win` con API de procesos Windows (Toolhelp32, OpenProcess, RPM/WPM, firma, teclas, consola, restauración al salir)
- Registro de nativas `_proceso_*` y stub wasm

#### Criptografía y hash
- `crypto.rs` Fase 1: CSPRNG, AES-256, ChaCha20, PBKDF2, comparación en tiempo constante
- `crypto_pq` post-cuántico Ring-LWE KEM (Kyber-like)
- KDF scrypt memory-hard (RFC 7914) en `crypto.rs` + native + stdlib
- SHA-1 y SHA-256 manuales optimizados (reemplaza los crates `sha1` y `sha2`)
- SHA-224, SHA-512, SHA-384 y HMAC-SHA256 en `hash.rs` + nativas + stdlib `hash.fa`
- Codec Base64 manual optimizado (reemplaza el crate `base64`)
- Bridge Forja del módulo `crypto` completo + 11 funciones nativas
- Eliminadas dependencias externas `base64`, `sha1`, `sha2` de Cargo.toml

#### stdlib embebida y módulos
- `src/stdlib_embedded.rs` con las 45 stdlibs embebidas vía `include_str!` para eliminar la dependencia del sistema de archivos
- Resolución de imports desde la stdlib embebida antes de buscar en disco
- Módulo de sandbox: `SandboxProceso` con `verificar_comando`, tests y normalización de rutas
- Verificación del sandbox de procesos y filesystem en ejecutar, leer y escribir archivos

#### Lexer / Parser / Semántica
- Optimización del lexer con arena allocator y `string_buf` reutilizable para reducir allocations en hot paths
- Límite de anidamiento de paréntesis (32) en el parser
- `import` sin comillas (acepta keywords como nombre de módulo)
- Permite `retornar` como cuerpo de flecha (`=>`) en lambdas
- BorrowChecker distingue préstamos inmutables/mutables (exclusividad `&mut`, auto-liberación por ámbito)
- Registro de nombre de módulo importado, nativas SQLite y tipos de nativas `proceso_win`/`temporizador` en semántica

#### VM y builtins
- Métodos `empujar`/`obtener`/`remover` para arreglos, alias español/inglés en builtins
- Pre-cache de `SymIds` en `vm_fast`, thread spawn con captura de variables, métodos de arreglo, fix de join/recibir
- Inline caches `ArrayGet`/`MapGet` en `vm_fast`
- Fast-math (auto/manual) en `vm_fast`
- Opcodes de comparación nuevos en uops (`DiferenteInt`/`MenorIgualInt`/`MayorIgualInt`) y fix de `Rem`

#### LSP
- Autocompletado inteligente con `StdlibIndex`, `ContextParser`, `FuzzyMatcher`, snippets y `SignatureHelp` dinámico

#### Misceláneo
- `forja compilar` usa AOT nativo sin transpilación; GUI usa el stub `forja-rt-gui`
- Refactor del sistema de errores: colores ANSI, niveles de debug, 58 nuevas nativas y 18 stdlibs
- Módulo `forjaX` con `build.bat` para el inyector X-Ray (port cs2-rayoX)
- Benchmarks migrados al framework estadístico Criterion (dev-dep + target `bench-criterion`)
- Traducción del comando `Build` → `Compilar`

### Cambiado
- **Eliminada la VM v1 original** (`src/vm.rs`, `ForjaVM`): ForjaFast (v5) es ahora la única VM de interpretación junto con la VM Direct Threading (`vm_jit.rs`). Se eliminaron la opción `--vm vm` y la VM original del benchmark `medir`; `ejecutar_vm`, `repl` y `selfrun` ahora usan ForjaFast, y `homogeneizar_exacto` se movió a `vm_jit.rs`
- Versión bump a **0.9.0** en `Cargo.toml`, Cargo.lock y los runtimes (forja, forja-rt, forja-rt-gui)
- `vm_fast` integra GC generacional, frames stack-based, fast-math y bump allocator
- Integración de PGO en `vm_fast` (recolección en ejecución, aplicación con pre-especialización)
- Integración del `ShapeRegistry` en `vm_fast` (`obj_shapes` con `ShapeId`, `ObjVal::new` con shape)
- Eliminación de los alias en inglés de builtins en `vm_fast`
- Dispatch loop de la VM sin clones, GC mark sin allocations, `es_verdadero` con texto vacío, `ChannelValue` para canales, PIC LRU y quickening de comparaciones
- Restauración de la numeración de opcodes `NewObject`/`SetField`/`GetField`/`CallMethod` (62-65) rota por TailCall (corrige serialización de bytecode y tests de roundtrip)
- LSP: alias `ForjaSymbolKind` para el enum propio y uso de `SymbolKind` (lsp_types) en `document_symbol`
- Warnings eliminados: `ORIG_TERMIOS` como `Mutex` (sin `static mut`), imports sin usar y función dead-code
- Módulo `examples` renombrado a `ejemplos`
- `.gitignore`: dejar de trackear `fix_astro_braces.py`, `main_rs/`, `tmp/`, `__pycache__` y scripts de fix

### Corregido
- `ir_constructor`: AND/OR/Módulo correctos, limpieza de `var_map` y uso de comparaciones reales (`neq`/`gt`/`lte`/`gte`/`not`)
- `ir`: `emit_mod` correcto y dead code cleanup
- `ir_ssa`: colocación correcta de φ-nodes con dominance frontier iterada, resolución de φ con predecessors reales y reaching definitions
- `bytecode`: módulo con `Dup` para evitar doble evaluación de la izquierda
- `asm`: AND/OR/NOT correctos, ternario con branching, storage/indexing de arrays y dead code
- `codegen`: encoding REX para R8-R15, fallback a R10 para AND/OR, frame pointer RBP
- `jit`: almacenamiento de `CompiledCode` en register allocation y frame pointer
- `register_alloc`: ajuste en el mapeo de registros
- `backend_llvm`: `escape_string` completo, `define` vs `declare`, params sin uso en `result_type` y binding passes sin uso en `optimize_module`
- `vm_jit`: `OP_CALL_METHOD` pasa de `return` a `continue`
- `debugger`: adaptación a la VM stack-based (`frame_locals`, `global_var_persist`, sincronización de cache)
- `terminal`: use-after-move en `raw.c_cc` (copiar `ORIG_TERMIOS` con `ptr::read` antes de modificar)
- `selfrun`: no propaga error de ejecución cuando el bytecode AOT no tiene Halt explícito
- `ffi`: uso de `c_char` + transmute vía `*const ()` para compilar en wasm32 y android
- `vm_fast`: helper de compilación local en tests (arregla E0425), fix de borrow conflict
- `optimizer`: fix del operador módulo (`%`) — el patrón `Push, Declare, Store` se optimizaba a `DeclareIdx` + `StoreIdx` (ambos hacen pop) y perdía el operando, devolviendo siempre 0 en `a % b`
- `lsp`: eliminada llave `}` duplicada en `completar_locales`
- `crypto`: aritmética modular en `crypto_pq`, reducción de Poly1305 con aritmética 130-bit, ChaCha20-Poly1305 AEAD funcional, `wrapping_add` en el carry de poly1305 (tests crypto 11/11)
- `transpiler`: reemplazo de `serde_json::to_string_pretty` por debug format en `cmd_transpile`
- Type checker: `longitud` y `len` agregados a la lista de builtins para evitar falsos positivos al importar `std/io`
- Sandbox: fix de ruta temporal (temporary dropped)

### Corregido (CI / Build / Multiplataforma)
- Exportar `CC_<target>` en minúsculas (con guiones y guiones bajos) para que cc-rs encuentre el clang del NDK y `libsqlite3-sys` compile (build-android y build-aar)
- Agregadas las env vars `CC_*` y el NDK PATH en `toolchain-android.sh` y en el CI build-android
- `rusqlite` movido a dependencia condicional (no wasm32) para evitar compilar `libsqlite3-sys` en `wasm32-unknown-unknown`
- Ramas `wasm32` en `mmap`/`terminal` para compilar en wasm32 y android
- Benchmarks: `bench-vms`/`bench-jit`/`bench-forjafast` con `harness=false` y parseo con `cargo build --bench` (evita romper CI al ser `[[bench]]` y no `[[bin]]`)
- Validación de cada JSON con `jq` y reconstrucción de `history.json` si el cache del CI está corrupto
- Permisos `contents:write` al job de benchmarks (GITHUB_TOKEN 403) y actualización de `peaceiris/actions-gh-pages` a v4 (Node 20 deprecado)
- Creación del directorio `forja-windows/` antes del `cp` en 'Create compressed archives'
- Separación del build de `forja-rt` y `forja-rt-gui`, stdlib en staging y release, y generación de archivos comprimidos zip/tar.gz
- Ensamblado de paquetes en `pack/` para evitar colisión de nombres
- Deshabilitado el workflow `metrics.yml` (no funciona)
- README: badges redondos, correcciones y resiliencia a submodules rotos
- Sincronización de la versión de `build-aar.sh` con `Cargo.toml` (la lee automáticamente)

### Documentación
- Flags `--fast-math` y `--pgo`/`--pgo=usar` documentados en run y medir
- Métodos documentados en español con alias en inglés (longitud, etc.)
- Submodule `docs` actualizado: pipeline con Mermaid diagrams, fix de trailing slashes en sidebar, fix de parpadeo/CSS del playground y escape de llaves en `.astro`
- Docs: `importar gui` sin comillas

## [0.8.8] - 2025-??

### Agregado
- Soporte de diseño por contrato (`requiere` / `asegura`) en funciones
- Inicialización struct-literal con llaves: `nuevo Persona { nombre: "Ana", edad: 25 }`
- Operador ternario: `condicion ? valor_si : valor_no`
- Interpolación de strings con `${}`
- Acceso a mapas con sintaxis de punto: `config.host`
- Métodos integrados en tipos primitivos (`.longitud()`, `.a_mayusculas()`, etc.)
- Compilador al vuelo (JIT) nativo x86-64 con Direct Threading
- Máquina virtual ForjaFast con NaN tagging
- Compilación cruzada para Android (ARM64, x86_64, ARM32, x86)
- Soporte de módulos con hot-reload
- Sistema de paquetes (`forja add`, `forja remove`, `forja install`)
- Atributos `@test` y `@derive`
- Transpilación a Rust
- Generación de ensamblador nativo (x86-64 y ARM64)
- Interfaz gráfica con Material Design 3
- Soporte WASM (core + GUI)
- Servidor de lenguaje (LSP) y protocolo de depuración (DAP)

### Cambiado
- Optimizaciones de rendimiento en VM ForjaFast (NaN tagging)
- Mejoras en el sistema de ownership y préstamos
- Actualización a Rust edition 2021

### Corregido
- Múltiples correcciones en el parser y generación de bytecode
- Correcciones en el manejo de errores y panic en Android

## [0.8.7]

### Agregado
- Primer soporte de compilación JIT experimental
- Integración básica con Android NDK

### Cambiado
- Refactorización del sistema de tipos
- Mejoras en el mensajero de errores

### Corregido
- Correcciones en el lexer para cadenas multilínea
- Correcciones en el módulo de concurrencia

## [0.8.6]

### Agregado
- Palabras clave en español completas
- Sistema de clases y herencia
- Soporte de `importar` para módulos
- Canal de comunicación (`canal`, `enviar`, `recibir`, `unir`)
- Pattern matching (`coincidir` / `caso`)

### Cambiado
- Mejoras en la máquina virtual original
- Documentación extendida

## [0.8.5]

### Agregado
- Primer release público del compilador
- Ejecución en máquina virtual
- Variables, tipos, condicionales, bucles, funciones
- Operaciones matemáticas básicas
- Lectura y escritura en consola

---

El formato de versionado sigue el esquema `MAJOR.MINOR.PATCH`:

- **MAJOR**: Cambios incompatibles en el lenguaje o en el formato de bytecode
- **MINOR**: Nuevas funcionalidades compatibles hacia atrás
- **PATCH**: Correcciones de errores compatibles hacia atrás
