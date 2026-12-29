# forja-gui-rt

Runtime de la UI inmediata nativa de Forja (`std/ui`) para escritorio, Android,
hot reload y API Java/JNI.

- Ejecuta un `.fa` en la VM canónica (`forja-vm`) exponiendo las primitivas
  `_ui_*` sobre **el mismo backend C** que usa `forja aot`
  (`src/backend_llvm/ui.c` + `stb_truetype`/`stb_image`), así una app se ve
  igual ejecutada por el runtime o compilada con `forja aot`.
- `std/ui` queda embebido en la stdlib del compilador (`forja-registry`), así el
  runtime lo resuelve aunque se ejecute desde cualquier directorio.
- La fuente también puede venir embebida como payload FBC en el binario
  (`forja compilar` con fallback a stub `forja-rt-gui`, o `forja-rt --features
  gui`). `forja ejecutar app.fa` usa `forja-rt-gui` automáticamente cuando
  detecta `std/ui`.

## Escritorio

```bash
cargo build -p forja-gui-rt --release
./target/release/forja-rt-gui app.fa

# sin ventana (CI/tests), cortando a los N cuadros:
FORJA_UI_HEADLESS=1 FORJA_UI_FRAMES=3 ./target/release/forja-rt-gui app.fa
```

Incluye scroll con arrastre táctil/rueda (`ui.desplazable()` /
`ui.fin_desplazable()`), escalado por densidad, teclado, imágenes y el mismo
layout/estilos de `std/ui`.

## Hot reload

Servidor TCP en el puerto `7355` (configurable con `FORJA_HOT_RELOAD_PORT`):

- En Android arranca siempre; en escritorio se activa con `FORJA_HOT_RELOAD=1`.
- Protocolo `FHR1` + longitud `u32` big-endian + fuente UTF-8.
- Al recibir un parche, `ui.abierta()` corta el bucle, se cierra la ventana y
  el runtime reejecuta la fuente nueva sin matar el proceso.
- `FORJA_HOT_RELOAD_ADDR` fija el destino por defecto de la CLI.

```bash
# escritorio
FORJA_HOT_RELOAD=1 ./target/release/forja-rt-gui app.fa &
forja ejecutar app.fa
forja transmitir app.fa
# (también acepta `forja hot-reload` y `forja recargar`)

# Android
adb forward tcp:7355 tcp:7355
forja transmitir app.fa 127.0.0.1:7355
```

## Android

Se compila como `cdylib` (`libforja_gui_rt.so`) con `NativeActivity` propio
(`android_main`), lee `assets/main.fa` (copiando recursivamente `assets/` al
directorio interno) y dibuja sobre `ANativeWindow`.

```bash
bash scripts/build-android.sh                # 4 ABIs → dist/android/
bash scripts/build-aar.sh                    # + dist/forja-gui-rt-<version>.aar
# plantilla completa lista para Android Studio: library/gui-rt/android/
```

Incluye:

- Render software en `ANativeWindow` a **resolución nativa** (1080×2400 en el
  teléfono de prueba) con layout en dp: medidas, formas y fuentes se multiplican
  por la densidad en el rasterizado, sin estirar un búfer lógico con
  SurfaceFlinger. Modo inmersivo, pausa/reanudación sin CPU y presentación por
  frame. `FORJA_UI_ESCALA` (p. ej. `2.8`) prueba el escalado en headless/CI.
- Táctil, teclas físicas, teclado virtual al enfocar campos, scroll táctil
  (`ui.desplazable()`) y espera a que la `Activity` esté resumida y con foco
  antes de correr el script (para diálogos del sistema).
- Pantalla de error nativa si `main.fa` no compila o falla al arrancar; salida
  de `escribir` en vivo a logcat (`logcat -s Forja:*`).
- `ForjaActivity` (subclase de `NativeActivity`) + `ForjaPuente.java`: ejecuta
  en el looper principal las APIs sensibles al hilo de UI y bombea el looper de
  `NativeActivity` mientras espera cámara/QR o diálogos, evitando ANR.
- `std/android` operativo vía JNI: toast, vibración/háptica, mantener pantalla,
  orientación, notificaciones/canales, almacenamiento, permisos, compartir,
  abrir URL, portapapeles, batería, sensores (`SensorManager`), GPS
  (`getLastKnownLocation` + `requestSingleUpdate` puntual de 3 s), biometría
  (`BiometricPrompt`, API 28+, con credencial del dispositivo como alternativa)
  y `guardar_seguro`/`leer_seguro` con Android KeyStore AES/GCM.
- Cámara/QR: `camara_tomar_foto()` vía MediaStore/Intent y
  `camara_escanear_qr()` vía Barcode Scanner si está instalado o ZXing por
  reflexión sobre la foto (la plantilla agrega `com.google.zxing:core`; el AAR
  no la incluye).
- Manifiesto del AAR y de la plantilla con `INTERNET`, `USE_BIOMETRIC`,
  ubicación fina/gruesa, `VIBRATE` y `POST_NOTIFICATIONS`.

## API Java/JNI

Clases `com.forja.ForjaRuntime`, `ForjaSession`, `ForjaResult`,
`ForjaError` (además de `com.forja.gui.ForjaActivity`/`ForjaPuente`):

- `ForjaRuntime.version()`, `ejecutar(fuente)`, `crearSession()`,
  `nativeSetInput`/`nativeSetOutputCallback` y variantes JNI.
- `ForjaSession` mantiene una **VM persistente real** (globales, funciones y
  heaps sobreviven entre llamadas; usa `compilar_pipeline_completa_desde_sin_poda`
  para conservar índices): `ejecutar`, `evaluar`, `compilarABytecode`,
  `ejecutarBytecode`, `reset`, `destruir`, callbacks `Consumer<String>` y
  `Supplier<String>` conectados al `leer()` de la VM.
- 13 símbolos JNI exportados por ABI (`Java_com_forja_*`).

## Tests y validación

- `cargo test -p forja-gui-rt --locked` (headless): widgets, texto, arreglos,
  `ui.desplazable()`/scroll, protocolo `FHR1` de hot reload y framebuffer
  escalado 2.8× (1120×560 para 400×200 lógicos); en Linux/WSL también pasa con
  rustc `1.100.1`.
- Android emulador API 30 x86_64: UI con densidad/táctil, hot reload con
  `forja transmitir` + `adb forward`, foto real guardada en `files/fotos/`,
  decodificación QR con bitmap real (`hola qr desde camara real forja`),
  sensores (`acel=[1,2,3]`), biometría con PIN (`bio=verdadero`) y cámara
  abriendo sin colgarse.
- Android emulador arm64 API 30 (Tinydroid): `guardar_seguro`/`leer_seguro`
  persistentes entre reinicios (`seguro=secreto_forja`), almacenamiento,
  portapapeles, batería, `permiso_verificar`, y toast/vibración/orientación/
  notificación sin excepciones.
- **Teléfono físico POCO M7 Pro 5G (Android 16 / API 36, arm64)**: validados
  GPS con fix real (~12.7 m de precisión), sensores reales, batería,
  notificaciones (canal + `dumpsys`), KeyStore AES/GCM y almacenamiento/
  portapapeles persistentes entre reinicios, biometría real (`bio=verdadero`),
  UI táctil con botones, scroll táctil con 100 filas, hot reload por
  `forja transmitir` + `adb forward`, foto de cámara 3072×4096 y decodificación
  de una foto real de QR (`hola qr desde camara real forja`) con reducción por
  promedio de área (fotos 12MP con moiré fallaban con `createScaledBitmap`).
- CI: job `android-check` (4 ABIs) y tests de `forja-gui-rt` en macOS dentro de
  `build-and-test`; `build-android-aar` en CD;
  `scripts/validate-release-workflow.sh` valida los workflows.

## Limitaciones conocidas

- `ui.imagen()` lee rutas del filesystem (los assets se copian al directorio
  interno, así que una ruta relativa al asset copiado sí funciona).
- El emulador API 30 no entregó fix GPS y su cámara `virtualscene` se cuelga al
  capturar (`Camera3-Stream timestamp ... is not increasing`), aunque el preview
  muestra el QR; en el teléfono físico GPS, cámara, biometría y QR ya se
  validaron. El escaneo QR en pantalla depende del enfoque/moiré: el
  decodificador prueba varios tamaños con promedio de área y requiere que la
  foto capture el QR enfocado.
- macOS/Cocoa está cubierto por los tests de `build-and-test` en macOS y por la
  compilación Objective-C en `build.rs` (`Cocoa`, `CoreGraphics`,
  `CoreFoundation`), pero no se ejecutó en un host macOS local.
