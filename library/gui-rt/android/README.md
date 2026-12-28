# Plantilla Android (`forja-gui-rt`)

App nativa que ejecuta `app/src/main/assets/main.fa` con la UI inmediata
(`std/ui`) sobre `ForjaActivity` (subclase de `NativeActivity`).

## Compilar

Desde la raíz del repo:

```bash
bash scripts/build-android.sh                 # las 4 ABIs → dist/android/
bash scripts/build-aar.sh                     # además empaqueta el AAR
bash scripts/build-android.sh x86_64-linux-android
bash scripts/build-android.sh aarch64-linux-android
```

Después abrí esta carpeta en Android Studio (o generá el wrapper con
`gradle wrapper`) y compilá/instalá la app. `app/build.gradle.kts` apunta
`jniLibs` a `dist/android/`; si copiás la plantilla fuera del repo, copiá
`dist/android/<abi>/libforja_gui_rt.so` a `app/src/main/jniLibs/<abi>/` o usá
`dist/forja-gui-rt-<version>.aar` (declara `com.forja.gui.ForjaActivity`).
La dependencia `com.google.zxing:core` es sólo para decodificar QR desde foto;
el AAR no la incluye (si no está, intenta el Barcode Scanner instalado).

## Qué incluye

- Render software en `ANativeWindow`, escalado por densidad (dp lógicos), modo
  inmersivo, pausa/reanudación sin CPU y reproducción de cuadros por frame.
- Táctil, teclas físicas y teclado virtual al enfocar un campo.
- Copia recursiva de `assets/` al directorio interno: `importar "util.fa"`,
  `forja.yaml` e `ui.imagen("ruta")` relativa funcionan.
- Pantalla de error nativa si `main.fa` no compila o falla al arrancar.
- Salida de `escribir` en vivo a logcat.
- `ui.desplazable()` / `ui.fin_desplazable()` para scroll táctil.
- Nativas `std/android` (vía `ForjaPuente.java`): toast, vibración/háptica,
  mantener pantalla, orientación, notificaciones/canales, almacenamiento,
  permisos, compartir, abrir URL, portapapeles, batería, sensores
  (`SensorManager`), GPS (`getLastKnownLocation` + `requestSingleUpdate` puntual),
  biometría (`BiometricPrompt`, API 28+, con credencial del dispositivo como
  alternativa) y `guardar_seguro` con Android KeyStore AES/GCM. El manifiesto
  del AAR y de la plantilla declara `USE_BIOMETRIC`, ubicación, `VIBRATE`,
  `POST_NOTIFICATIONS` e `INTERNET`.
- Cámara/QR vía `ForjaActivity`: `camara_tomar_foto()` (MediaStore/Intent) y
  `camara_escanear_qr()` (Barcode Scanner o ZXing por reflexión sobre la foto).
- API Java `com.forja.ForjaRuntime` / `ForjaSession`: sesiones con **VM
  persistente real** (globales/funciones/heaps), `ejecutar`, `evaluar`,
  `compilarABytecode`, `ejecutarBytecode`, `reset`, `destruir` y callbacks
  `setOutputCallback(Consumer<String>)` / `setInputCallback(Supplier<String>)`.
- Hot reload TCP en el puerto `7355`: `FHR1` + `u32` BE con largo + fuente UTF-8;
  reinicia la app sin matar el proceso (en escritorio con `FORJA_HOT_RELOAD=1`).
  Enviar con `forja transmitir app.fa` (con `adb forward tcp:7355 tcp:7355`).
- `FORJA_HOT_RELOAD_PORT` permite cambiar el puerto de hot reload.

## Escribir la app

Editá `app/src/main/assets/main.fa`. Es código Forja normal que importa
`std/ui` (y opcionalmente `std/android`).

## Limitaciones conocidas

- Cámara: probada en emulador API 30 con cámara2 (foto guardada en
  `files/fotos/`). QR: el flujo abre cámara y decodifica con ZXing por reflexión
  (requiere ZXing en el classpath o Barcode Scanner); no se probó con un QR
  real impreso/en pantalla.
- `ForjaPuente` bombea el looper de NativeActivity mientras espera resultados
  de Activity (cámara/QR) para evitar ANR del hilo principal.
- GPS devuelve la última ubicación conocida o pide un fix puntual de 3 s; el
  emulador API 30 registró el request pero no entregó fix, así que falta probar
  en un teléfono real. Sensores esperan hasta 700 ms y caen a valores por
  defecto. Biometría usa `BiometricPrompt` con credencial del dispositivo como
  alternativa: validada en emulador con PIN (`bio=verdadero`), pero no con
  huella/rostro real. El script espera a que la `Activity` esté resumida y con
  foco antes de ejecutarse para que los diálogos del sistema funcionen.
- En emulador arm64 API 30 (Tinydroid) se validaron `guardar_seguro`/`leer_seguro`
  (Android KeyStore AES/GCM, persiste entre reinicios), `almacenamiento_*`,
  `clipboard_*`, batería, `permiso_verificar`, y las llamadas de toast/vibración/
  orientación/notificación sin excepciones; estos efectos visuales no se
  inspeccionaron en pantalla.
- El escalado por densidad dibuja en resolución lógica y deja que
  SurfaceFlinger escale (texto levemente suavizado en densidad muy alta).
- En el dispositivo Android 11 de prueba, las llamadas al `Handler` principal
  agotaron timeout y cayeron al fallback; validar en un teléfono real.
