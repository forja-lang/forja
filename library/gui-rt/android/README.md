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
`std/ui` (y opcionalmente `std/android`):

```fa
importar "std/ui"
importar "std/android"

si (ui.iniciar("Hola Android", 900, 600)) {
    mientras (ui.abierta()) {
        ui.cuadro()
        ui.titulo_ventana("Forja en Android")
        si (ui.boton_clic("Saludar")) {
            android.toast("Hola desde Forja", falso)
        }
        ui.fin_cuadro()
    }
    ui.cerrar()
}
```

## Probar y depurar

```bash
adb install -r app/build/outputs/apk/debug/app-debug.apk
adb shell am start -n com.forja.gui/com.forja.gui.ForjaActivity
adb logcat -s Forja:* AndroidRuntime:E

# hot reload: el servidor escucha en 7355 dentro del dispositivo
adb forward tcp:7355 tcp:7355
forja transmitir app/src/main/assets/main.fa
```

La consola de `ForjaPuente` ejecuta las APIs sensibles al hilo principal en el
looper de Android y espera a que la `Activity` esté resumida y con foco antes
de ejecutar `main.fa`. El manifiesto del AAR y de la plantilla ya declara
`INTERNET`, `USE_BIOMETRIC`, `ACCESS_FINE_LOCATION`, `ACCESS_COARSE_LOCATION`,
`VIBRATE` y `POST_NOTIFICATIONS`. Los permisos runtime (ubicación,
notificaciones en Android 13+) se piden desde el script con
`android.permiso_solicitar(...)`.

## API Java

El AAR expone `com.forja.ForjaRuntime`, `ForjaSession`, `ForjaResult` y
`ForjaError`:

```java
String ver = ForjaRuntime.version();
ForjaResult r = ForjaRuntime.ejecutar("escribir(1 + 2)");
ForjaSession s = ForjaRuntime.crearSession();
s.ejecutar("variable x = 40");
s.ejecutar("x = x + 2");
String eval = s.evaluar("a_texto(x)"); // "42"
byte[] fbc = s.compilarABytecode("escribir("hola")");
ForjaResult br = s.ejecutarBytecode(fbc);
s.destruir();
```

`ForjaSession` conserva globales, funciones y heaps entre llamadas (VM
persistente real) y permite callbacks `setOutputCallback(Consumer<String>)` /
`setInputCallback(Supplier<String>)`, conectados también al `leer()` de la VM.

## Validación realizada

- Emulador API 30 x86_64: UI con densidad/táctil/scroll, hot reload con
  `forja transmitir` + `adb forward`, foto real guardada en `files/fotos/`,
  flujo de `camara_escanear_qr()` sin cuelgues, decodificación de un QR real con
  ZXing (`hola qr desde forja`), sensores (`acel=[1,2,3]`) y biometría con
  PIN/credencial del dispositivo (`bio=verdadero`).
- Emulador arm64 API 30 (Tinydroid): `guardar_seguro`/`leer_seguro` con
  Android KeyStore AES/GCM persistiendo tras reinicio (`seguro=secreto_forja`),
  `almacenamiento_*`, `clipboard_*`, batería, `permiso_verificar` y llamadas de
  toast/vibración/orientación/notificación sin excepciones.
- `cargo test -p forja-gui-rt --locked` en Windows y Linux/WSL (headless, scroll
  y protocolo FHR1); job de CI `android-check` (4 ABIs) y tests de
  `forja-gui-rt` en macOS dentro de `build-and-test`; `build-android-aar` en CD.
- **Teléfono físico POCO M7 Pro 5G (Android 16 / API 36, arm64)**: GPS con fix
  real (~12.7 m), sensores, batería, notificaciones, KeyStore AES/GCM y
  almacenamiento/portapapeles persistentes, biometría real (`bio=verdadero`),
  UI táctil, scroll con 100 filas, hot reload por `forja transmitir`, foto de
  cámara 3072×4096 y decodificación de la foto real del QR
  (`hola qr desde camara real forja`). El decoder ahora reduce por promedio de
  área y prueba 1200/800/1400 px porque las fotos 12MP de pantalla fallaban con
  `createScaledBitmap` (moiré).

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
- El render usa la resolución nativa de la pantalla (p. ej. 1080×2400) y
  mantiene el layout en dp multiplicando medidas, formas y fuentes por la
  densidad; ya no se dibuja a ~384×853 para que SurfaceFlinger estire (eso
  causaba el texto borroso). `FORJA_UI_ESCALA` permite probar ese escalado en
  headless/CI.
- En emulador API 30 con cámara `virtualscene`, el preview muestra un QR
  generado en la escena, pero Camera2 se cuelga al capturar
  (`Camera3-Stream: timestamp ... is not increasing`). En teléfono físico la
  foto real del QR se decodifica correctamente (ZXing con reducción por promedio
  de área); para QR en pantalla conviene mantener el foco y evitar demasiado
  moiré.
