# forja-gui-rt

Runtime de la UI inmediata nativa de Forja (`std/ui`).

- Ejecuta un `.fa` en la VM canónica (`forja-vm`) exponiendo las primitivas
  `_ui_*` sobre **el mismo backend C** que usa `forja aot`
  (`src/backend_llvm/ui.c` + `stb_truetype`/`stb_image`), así una app se ve
  igual ejecutada por el runtime o compilada con `forja aot`.
- En escritorio provee el binario `forja-rt-gui`:

  ```bash
  cargo build -p forja-gui-rt --release
  ./target/release/forja-rt-gui app.fa
  # sin ventana (CI/tests):
  FORJA_UI_HEADLESS=1 FORJA_UI_FRAMES=3 ./target/release/forja-rt-gui app.fa
  ```

- En Android compila como cdylib (`libforja_gui_rt.so`) con un
  `NativeActivity` propio (`android_main`), lee `assets/main.fa` y dibuja sobre
  `ANativeWindow` (eventos táctiles y teclas físicas incluidos):

  ```bash
  bash scripts/build-android.sh                # 4 ABIs → dist/android/
  # plantilla completa lista para Android Studio: library/gui-rt/android/
  ```

`std/ui` queda embebido en la stdlib del compilador (`forja-registry`), así el
runtime lo resuelve aunque se ejecute desde cualquier directorio.

Incluye: escalado por densidad, modo inmersivo, pausa/reanudación sin CPU,
copia recursiva de `assets/` (imports locales, imágenes, `forja.yaml`), teclado
virtual al enfocar campos, pantalla de error nativa, `ui.desplazable()` (scroll
con arrastre táctil) y las nativas de `std/android` vía `ForjaPuente.java`:
toast, vibración, orientación, notificaciones, almacenamiento, permisos,
compartir, URL, portapapeles, batería, sensores (`SensorManager`), GPS
(`getLastKnownLocation`), biometría (`BiometricPrompt`, API 28+) y
`guardar_seguro` con Android KeyStore AES/GCM.

También expone la API Java `com.forja.ForjaRuntime` / `ForjaSession` /
`ForjaResult` / `ForjaError` con sesiones de **VM persistente** (globales,
funciones y heaps se conservan), callbacks de salida/entrada, evaluar y
compilar/ejecutar bytecode.

Cámara/QR: `ForjaActivity` (subclase de `NativeActivity`) puentea resultados
de Activity; `camara_tomar_foto()` saca la foto vía MediaStore/Intent y
`camara_escanear_qr()` usa Barcode Scanner si está instalado o decodifica la
foto con ZXing por reflexión (la plantilla agrega `com.google.zxing:core`).

Hot-Reload: servidor TCP en el puerto 7355 (`FHR1` + longitud BE + fuente);
en Android arranca siempre y en escritorio con `FORJA_HOT_RELOAD=1`. Al
recibir un parche, `ui.abierta()` corta el bucle, se cierra la ventana y el
runtime reejecuta la fuente nueva. Se envía con
`forja transmitir <archivo.fa> [host:puerto]` (o `FORJA_HOT_RELOAD_ADDR`).

Limitaciones conocidas: `ui.imagen()` lee rutas del filesystem (los assets se
copian al directorio interno, así que una ruta relativa al asset copiado sí
funciona); cámara/QR/GPS/sensores/biometría dependen del dispositivo y no se
probaron con hardware físico real (sí compilan y tienen fallback).
