---
name: forja-gui-spec
description: Especificación operativa de la GUI inmediata de Forja (`std/ui` + `forja-gui-rt` + apps Android). Leer antes de tocar `ui.c`, `ui_runtime.c`, `ui_ffi.rs`, `library/std/ui.fa`, `lowering` de `_ui_*` o cualquier app `.fa`.
---

# GUI_SPEC — GUI inmediata de Forja

Documento de entrada obligatorio para cualquier cambio en la UI nativa de Forja.
Si este documento y el código difieren, **manda el código** y hay que actualizar
esta especificación en el mismo cambio.

## 1. Reglas para agentes

1. Leer también `LANG_SPEC.md` antes de tocar `.fa`, y `CONVENCIONES.md` si se
   toca Rust. `docs/GARANTIAS.md` antes de prometer comportamiento.
2. Un widget nuevo del runtime **no** termina en `ui.c`: hay que tocar todas las
   capas (ver §8) o falla en VM, en AOT o en Android.
3. Probar siempre en headless antes de compilar Android. Para verificar layout
   en teléfono simular `FORJA_UI_ESCALA` y ancho lógico (ver §10).
4. No calibrar a ojo ni dejar constantes mágicas repetidas: medir texto con
   `ui.ancho_texto` / `forja_ui_ancho_logico`, y centralizar el cálculo.
5. No usar topes fijos chicos para colecciones de UI (`tarjetas_h`, listas de
   lecciones). Usar `realloc` o tope explícito grande y probado.
6. No romper scroll ni foco táctil: probar arrastre empezando sobre tarjetas,
   texto y bloques de código.
7. Cuidado con el bug de tipos de Forja: `variable w: Entero = expresionDecimal`
   puede dejar un Decimal en una variable estática Entero y comparar mal.
   Convertir explícitamente con `a_entero(...)` y hacer la cuenta en Enteros.
8. Documentar en `GUI_SPEC.md` cualquier widget, límite o trampa nueva.

## 2. Arquitectura

La UI es **inmediata** (estilo egui): cada cuadro se describe entero y el
runtime lo dibuja y devuelve el estado/click. No hay árbol retenido.

Capas:

| Capa | Archivo | Rol |
|---|---|---|
| Backend C | `src/backend_llvm/ui.c` | Estilos, layout, widgets, ops diferidas, texto, imágenes, render software, input/estado. **Fuente de verdad del comportamiento.** |
| Puente VM/Rust | `library/gui-rt/src/ui_ffi.rs` | Declara las funciones C y las registra como `_ui_*` para la VM. |
| Puente arrays VM | `library/gui-rt/c/ui_runtime.c` | Incluye `ui.c`; adapta arreglos de la VM con `ForjaArreglo` (`forja_ui_*_rs`) y contiene NativeActivity/Android. |
| Entrypoints | `library/gui-rt/src/lib.rs`, `src/main.rs` | `forja-rt-gui` escritorio/Android y ejecución de `main.fa`. |
| AOT LLVM | `src/backend_llvm/lowering/expresiones.rs`, `lowering.rs` | Mapea `_ui_*` → símbolo C y declara la firma para `forja aot`. |
| Fachada Forja | `library/std/ui.fa` | API pública `ui.*` en español. |
| App Android | `app/src/main/assets/*.fa`, `app/src/main/jniLibs/*` | UI y lógica en Forja; `m3.fa` theme, `main.fa` pantallas, `datos.fa` curso. |
| Render Android | `library/gui-rt/c/ui_runtime.c` | NativeActivity, ANativeWindow, assets → `internalDataPath`, densidad, IME, blit. |

Reglas de arquitectura:

- La app y el runtime VM usan **el mismo** `ui.c` que AOT.
- La VM pura no implementa `_ui_*`; `forja ejecutar`/`forja-rt-gui` usa
  `gui-rt`. Un `.fa` con `std/ui` se ejecuta con `forja-rt-gui` o se compila AOT.
- El workspace puede tener el submódulo `library/std` editado; los cambios en
  `library/std/ui.fa` se ven en runtime y AOT, pero **no** actualizan solo los
  `.so` de Android: hay que recompilarlos y copiarlos a `jniLibs`.

## 3. Ciclo de vida y bucle

```forja
importar "std/ui"

funcion main() {
    si (!ui.iniciar("Demo", 420, 900)) { retornar }
    mientras (ui.abierta()) {
        ui.cuadro()
        // ... dibujar todo el cuadro en orden ...
        ui.fin_cuadro()
    }
    ui.cerrar()
}
main()
```

- `ui.cuadro()` reinicia cursor de layout, contador de IDs, clips y limpia
  listas; `ui.fin_cuadro()` dibuja el diff, presenta y limpia eventos de un
  cuadro (`recien_pulsado`, `recien_soltado`, teclas).
- Un mismo widget debe aparecer en el **mismo orden** cada cuadro para que su
  ID estable coincida entre frames (clicks, foco, scroll, hover).
- Los eventos se consumen en el cuadro en que se llaman; llamar `ui.mover/
  pulsar/soltar` en headless **antes** de `ui.cuadro()` del cuadro que se quiere
  simular.
- No cortar el bucle con `retornar` dentro de un `dibujar_*` sin cerrar los
  contenedores abiertos (`fin_fila`, `fin_panel`, `fin_desplazable`).

## 4. Estilos (apilables por región)

`ui.empujar_estilo()` / `ui.quitar_estilo()` copian y restauran toda la pila.
Siempre balancear, incluso dentro de `si`/`sino` (usar push antes del if).

Ranuras de color (`ui.color_estilo`):

| Ranura | Uso por defecto |
|---|---|
| 0 | fondo de ventana |
| 1 | panel / tarjeta |
| 2 | texto |
| 3 | texto suave / secundario |
| 4 | acento |
| 5 | acento hover |
| 6 | acento activo |
| 7 | borde |
| 8 | campo |

Ranuras de medida (`ui.medida`):

| Ranura | Significado | Default |
|---|---|---|
| 0 | radio de esquinas | 8 |
| 1 | padding interno | 12 |
| 2 | espacio entre widgets / wrap de fila | 10 |
| 3 | tamaño de texto base | 14 |

Trampa importante: `ui.fila()` suma **automáticamente** `estilo.espacio` entre
widgets; además de los `ui.espacio(px)` explícitos. Para filas de iconos
centradas con separación fija, poner `ui.medida(2, 0)` dentro de la fila y
usar solo `ui.espacio(6.0)`:

```forja
funcion abrir_fila_iconos(n: Entero) {
    ui.empujar_estilo()
    ui.medida(2, 0)
    ui.fila()
    ui.espacio(centrar_iconos(n))
}
```

`m3_boton_icono` / `boton_imagen` calcula alto `tam_texto + 2*padding`. Si se
busca alinear con un logo de 34 px, ajustar padding/tamaño del botón (no sumar
padding debajo del row).

## 5. Layout

- Columna: `lx`/`borde_der`; `ui.limitar_ancho(px)` y
  `ui.centrar_columna(px)` (se reinician cada cuadro).
- `ui.fila()`: flujo natural con wrap; los widgets naturales se ubican con
  `forja_ui_natural_x(w)`; si no entra, pasa a la siguiente línea.
- `ui.fila_celdas(n)`: grilla de N columnas iguales; `fin_fila()`.
- `ui.fila_responsiva(min)`: grilla que envuelve según ancho.
- `ui.espacio(px)`: horizontal dentro de fila, vertical en columna.
- Cajas: `ui.panel()/fin_panel()`, `ui.tarjeta(titulo, alto)/fin_tarjeta()`.
  - La altura real se guarda por índice de tarjeta y se usa al cuadro
    siguiente; `tarjetas_h` es **dinámico** (`realloc`), no volver a topes fijos.
  - `ui.fin_panel_clic()` cierra el panel y devuelve verdadero si se soltó un
    clic dentro (la tarjeta entera actúa de botón). Usar cuando la card tiene
    contenido propio (no meter un `boton_clic` adentro).
- Scroll: `ui.empujar_estilo(); ui.medida(1,0); ui.desplazable(); ... contenido ...
  ui.fin_desplazable(); ui.quitar_estilo()`.
  - **Nunca** anidar dos `desplazable()` en el mismo árbol de pantalla: el
    interno come el gesto y parece que no scrollea (pasó en Juegos).
  - `ui.desplazable_clave(clave)` **no dibuja el contenedor**: es un setter que
    debe ir seguido de `ui.desplazable()` (misma llamada). Sirve para recordar
    offset por clave durante la sesión (se guarda en memoria del runtime, no en
    disco).
  - `ui.reservar_inferior(px)` agrega padding al final del contenido del
    scroll (no recorta el viewport): el contenido pasa por detrás de una barra
    flotante y al final queda por encima de ella.
  - El viewport de scroll termina en `alto - padding`; las barras flotantes se
    dibujan al final del cuadro con coordenadas absolutas y no deben modificar
    `ly` (no avanzar layout).
- Input táctil vs foco: los campos (`campo_texto`, `area_texto`, `area_texto_
  codigo`) se enfocan recién al **soltar** si no hubo arrastre
  (`scroll_hubo_arrastre`). No volver a enfocar en `recien_pulsado` o scrollear
  sobre código abrirá el teclado.

## 6. Texto, medición y justificación

- Herramientas reales: `ui.ancho_texto(texto)` y
  `ui.ancho_texto_peso(texto, tam, peso, mono)` devuelven ancho lógico real
  (incluye redondeo de glifos por densidad Android). En C usar
  `forja_ui_ancho_logico` para el mismo resultado.
- **No** envolver ni justificar por cantidad de caracteres ni calibrar
  divisorios por densidad: en Android la densidad y el hinting cambian el ancho
  real. El layout de párrafos `std/ui` ya lo hace en píxeles.
- `ui.parrafo_rico(texto, ancho)` dibuja un párrafo justificado con detección
  de snippets inline: keywords/tipos Forja, tokens con `()`, `.`, `/`, `<>`,
  `&`, `@`, etc. Cada snippet va en mini code block redondeado, fondo oscuro,
  borde sutil, fuente monoespaciada y resaltado de sintaxis.
  - Puntuación final (`,.;:?`) y paréntesis/llaves de cierre desbalanceados
    quedan **fuera** del chip.
  - Declaraciones simples (`variable/constante/var/const` + identificador +
    operador + valor) se agrupan en un solo chip.
  - `ui.parrafo_rico_titulo(texto, ancho)` usa peso semibold y tamaño de
    título; para títulos de preguntas/enunciados (antes usaban `m3_title`).
- Formularios/etiquetas comunes:
  - `ui.etiqueta`, `ui.titulo_ventana` (+8 px, semibold), `ui.sub_titulo`
    (-1 px, texto suave).
  - `ui.boton_clic`, `ui.casilla`, `ui.interruptor`, `ui.radio`,
    `ui.deslizador`, `ui.numero`, `ui.campo_texto`, `ui.contrasena`,
    `ui.texto_largo`, `ui.texto_codigo_lineas`, `ui.texto_codigo_clave`.
  - Caches en la app: no re-envolver texto en cada cuadro; en el runtime C el
    layout de `parrafo_rico` es por cuadro y barato.
- Área de código/editor: `texto_codigo_clave(etiqueta, clave, valor, lineas)`
  guarda el buffer en el campo cacheado del runtime por `id` + `clave`. La clave
  debe ser estable entre vistas/sesiones para no perder contenido.

## 7. Catálogo de widgets `std/ui`

Básicos: `iniciar`, `abierta`, `cerrar`, `salir`, `cuadro`, `fin_cuadro`,
`titulo_ventana`, `etiqueta`, `sub_titulo`, `boton_clic`, `casilla`,
`interruptor`, `radio`, `grupo_radio`, `deslizador`, `numero`, `selector`,
`campo_texto`, `contrasena`, `texto_largo`, `texto_largo_lineas`,
`texto_codigo_lineas`, `texto_codigo_clave`, `atajo`, `progreso`,
`progreso_circular`, `grafico_barras`, `insignia`, `alerta`, `separador`.

Contenedores y navegación: `panel`, `fin_panel`, `fin_panel_clic`, `tarjeta`,
`fin_tarjeta`, `fila`, `fin_fila`, `fila_celdas`, `fila_responsiva`,
`desplazable`, `fin_desplazable`, `desplazable_clave`,
`reservar_inferior`, `pestanas`, `barra_nav`.

Texto y métricas: `parrafo_rico`, `parrafo_rico_titulo`, `ancho`, `alto`,
`ancho_texto`, `ancho_texto_peso`, `latencia_ms`, `latencia_promedio_ms`,
`frames`, `raton_x`, `raton_y`, `pulsado`, `mover`, `pulsar`, `soltar`,
`tecla`, `atras`, `desplegable_abierto`.

Estilo y assets: `color_estilo`, `medida`, `empujar_estilo`, `quitar_estilo`,
`usar_fuente_codigo`, `limitar_ancho`, `centrar_columna`, `tema`, `imagen`,
`boton_icono`, `boton_imagen`, `espacio`.

Datos de lista: `pestanas(etiquetas, sel) -> Entero`,
`barra_nav(etiquetas, sel) -> Entero` (píldora flotante, animación M3 de
expansión/colapso; soporta hasta 16 ítems), `selector(etiqueta, opciones, idx)`.

## 8. Receta para agregar un widget/primitiva

Un widget nuevo tocando las imágenes tiene que actualizar **todas** estas capas:

1. **`src/backend_llvm/ui.c`**
   - Implementar `forja_ui_<nombre>(...)` con su `forja_ui_<nombre>_rs` si recibe
     arreglos (en `ui_runtime.c`), y helpers estáticos.
   - Medir con `forja_ui_ancho_logico` / `forja_ui_texto_ancho_peso`; dibujar
     con helpers de ops (`forja_ui_redondo`, `forja_ui_borde`, `forja_ui_llenar`,
     `forja_ui_linea_grosor`, `forja_ui_texto_peso`, `forja_ui_imagen_r`,
     `forja_ui_imagen_tinte`). Las ops se difieren al cierre del cuadro.
   - Estado persistente entre cuadros va en el struct `forja_ui` (no `static`
     suelto si afecta `iniciar`/limpieza). `forja_ui_iniciar` hace `memset`; si
     se reserva memoria propia (p. ej. `tarjetas_h` con `realloc`), liberarla
     antes del `memset`.
   - Animaciones: usar `forja_ui_ahora_ms()` y guardar instante/valores inicio;
     no asumir 60 fps fijos. M3 espacial: `cubic-bezier(0.2, 0, 0, 1)` ~420 ms
     (ver `forja_ui_bezier`).
2. **`library/gui-rt/c/ui_runtime.c`**: si recibe arreglos, agregar wrapper
   `_rs` que arma `ForjaUiVistaC` con cadenas duplicadas y llama al widget C.
3. **`library/gui-rt/src/ui_ffi.rs`**: declarar `extern "C"` (`_rs` si aplica),
   implementar `n_<nombre>` con `texto_arg`/`entero_arg`/`decimal_arg` y
   registrar `("_ui_<nombre>", n_... )` en `registrar_ui`.
4. **`library/std/ui.fa`**: exponer la función pública `ui.<nombre>` con
   comentario de uso y restricciones.
5. **AOT**: agregar el mapeo en
   `src/backend_llvm/lowering/expresiones.rs` (`_ui_<nombre>` → símbolo C con
   tipos `T::Texto/T::Int/T::Dec/T::Arreglo/...` y retorno) y la firma C en
   `src/backend_llvm/lowering.rs`.
6. **Recompilar y probar**:
   - Desktop/VM: `cargo build -p forja-gui-rt --bin forja-rt-gui`.
   - Android: `bash scripts/build-android.sh all`, copiar
     `dist/android/<abi>/libforja_gui_rt.so` a
     `app/src/main/jniLibs/<abi>/`, `./gradlew.bat assembleDebug` (y release).
   - `ui.c` cambia → desktop **y** `.so` Android cambian. `library/std/ui.fa`
     cambia → runtime lee el módulo en la compilación de la app; no olvidar
     reconstruir el APK.

Sin los pasos 3–5, `_ui_<nombre>` falla en VM o AOT con “primitiva no
registrada”/símbolo sin resolver.

## 9. Animaciones e iconos

- Tema (M3): animar paleta interpolando colores entre `m3_paleta(oscuro/claro)`
  con 200 ms smoothstep; no aplicar el cambio de golpe. Guardar el tema en
  storage, pero la transición es estado en memoria.
- Barra de navegación flotante (`forja_ui_barra_nav`):
  - Fondo píldora `surfaceContainerHigh` (`e->panel` = `m_s3`), radio = alto/2,
    borde sutil (`e->borde`), sombra/elevación en capas con color mezclado
    contra `e->fondo`.
  - Ítem seleccionado: ancho expandido icono + etiqueta, pill de acento con
    halo; ítems no seleccionados: ancho uniforme solo icono.
  - Animación de cambio: interpolar **anchos por ítem** (`nav_from_w`→
    `nav_to_w`) con Bezier M3 420 ms; el ítem viejo se contrae y el nuevo se
    estira, ambos con etiqueta recortada por sufijo (se revela desde atrás del
    icono); iconos y posiciones se mueven con los anchos. Si se interrumpe,
    usar los anchos actuales como origen.
  - `barra_nav` se dibuja al final del cuadro; devuelve índice clickeado. No
    avanza layout; el contenido se reserva con `ui.reservar_inferior(84)` y el
    scroll permite ver el final por encima de la barra.
- Iconos: preferir **XML vectoriales nativos** (Material Icons) en `assets/`
  (`ic_nav_*.xml`, `ic_o_*`, `ic_c_*`). El rasterizador los carga con
  `forja_ui_imagen_cargar` y se pueden tintar con `forja_ui_imagen_tinte` /
  `OP_IMAGEN_TINTE` (conserva alpha y usa el color de estilo; evita duplicar
  XML por color). No dibujar iconos complejos con rectángulos ad hoc si hay XML.
- Animaciones visuales (tema, nav) deben ser deterministas y no asignar
  memoria por cuadro.

## 10. Rendimiento y verificación

- Perfil rápido headless (300 cuadros) para comparar pantallas:

```bash
cd app/src/main/assets
FORJA_UI_HEADLESS=1 FORJA_UI_FRAMES=300 FORJA_LAB_VISTA=info \
  FORJA_LAB_RESET=1 /c/Users/gaucho/forja/target/debug/forja-rt-gui.exe main.fa
```

  Medir con `time`/Python; si una tab triplica el tiempo de otra, revisar:
  wrapping/tokenizado por cuadro en Forja, arrays temporales, imágenes
  decodificadas, `parrafo_rico`/tokenizador, etc. En C las imágenes ya se cachean
  por ruta (`forja_ui_imagen_cargar`) y los glifos por fuente/glifo.
- Captura y simulación Android sin emulador:
  - `FORJA_UI_ESCALA=1.5` o `2.8125` escala el framebuffer y reproduce el
    redondeo de glifos de Android; combinar con un `main.fa` temporario cuyo
    `ui.iniciar("Forja", 360, 900)` simula 360 dp (emulador) o `384` (teléfono
    de 1080 px a densidad 450).
  - Para ver listas largas, subir el alto lógico temporalmente (`3000`) o
    hacer `i=16` en una copia para partir de la lección 17.
  - `FORJA_LAB_VISTA`: `leccion_lista`, `leccion` (`FORJA_LAB_LECCION`,
    `FORJA_LAB_PASO`), `practica`, `practicar`, `juego`, `puzzle`, `jugar`,
    `perfil`, `info`, `intro`, `ide`, `ide_editor`, `practica_fin`.
  - `FORJA_LAB_RESET=1` limpia progreso; storage fake de escritorio en
    `%TEMP%/forja-android-almacen/.forja_almacen` (clave hex UTF-8).
- Animaciones headless: usar `ui.mover/pulsar/soltar` antes de `ui.cuadro()`;
  los cuadros corren sin espera real, así que las animaciones por tiempo real
  (ms) pueden requerir esperar o testear en dispositivo.
- Android:
  - `adb -s <serial> install -r app/build/outputs/apk/debug/app-debug.apk`
  - Emulador/Tinydroid puede bloquear `adb shell input`; para layout usar
    headless con escala equivalente.
  - Al cambiar `ui.c`/`std/ui.fa`/`ui_ffi.rs` recompilar las 4 ABIs y copiar a
    `jniLibs`; solo cambiar `app/src/main/assets/*.fa` requiere rebuild del APK.
  - Android renderiza en píxeles reales y layout en dp:
    `escala = densidad/160`, `ancho_lógico = ancho_px / escala`; `ui.ancho()`
    devuelve lógico. Cuidado con notch/cámara: en fullscreen sin header, dejar
    margen superior (≥26 dp) para que la toolbar no quede bajo la cámara.
  - `ui.ancho_texto` mide con `tam_px = round(tam * escala)` y divide por
    escala: usar siempre esa medición para padding/wrap en ambos mundos.

## 11. Trampas conocidas (no repetir)

- **Chip de código con puntuación pegada**: copiar/recortar el núcleo del token
  en un buffer aparte; nunca restaurar el carácter y medir el string con la
  coma adentro. También recortar `)]}` desbalanceados (`var)` → chip `var`,
  `)` afuera).
- **Títulos sin snippets**: `m3_title` no conoce chips; usar
  `ui.parrafo_rico_titulo` para enunciados.
- **Cards de lista unidas**: no atar alturas de panel a `FORJA_UI_MAX_PILAS`
  (16); `tarjetas_h` debe crecer dinámicamente. El panel con altura por defecto
  tapa huecos y fusiona cards.
- **Fila de iconos con X suelto**: `fila()` ya agrega `estilo.espacio`; poner
  `medida(2,0)` y centrar con `centrar_iconos(n)` (40 px por botón + 6 gap).
- **Padding derecho distinto / overflow**: no usar `/ 72` ni estimar px por
  carácter; medir con `ui.ancho_texto*`. El ancho objetivo del cuerpo puede ser
  `ancho_pagina() - 40` (card padding + margen de seguridad).
- **Scroll que no scrollea**: verificar que `ui.desplazable()` esté llamada
  después de `ui.desplazable_clave(clave)`, que no haya doble scroll anidado y
  que el viewport `y1` no quede tapado por `reserva_inferior`.
- **Foco al scrollear**: no enfocar campos en `recien_pulsado`; enfocar en
  release sin arrastre (`forja_ui_foco_clic`).
- **Cards completadas como botones chicos**: si se pide conservar bloque
  grande, dibujar panel/tarjeta con el contenido y usar `fin_panel_clic`; no
  volver a `m3_btn` para filas.
- **Estado perdido entre pestañas**: globals `.fa` duran la sesión; scroll usa
  `desplazable_clave` en memoria; IDE persiste con `android.almacenamiento_*`
  (código/archivo/vista al editar/abrir/guardar).
- **Mapa tipado/arreglo global**: en la VM hay limitaciones al asignar índices
  a mapas tipados o globales; usar mapa local sin anotación o reasignar el
  arreglo completo (`trabajo[i]` sobre una copia local). Evitar
  `variable w: Entero = decimal` (ver §1.7).
- **`tipos de datos` bug**: `si (w < 30)` con `w` Decimal almacenado en var
  Entero puede dar verdadero para 37/40; convertir con `a_entero` antes de
  comparar.
- **Imágenes/iconos en Android**: assets se copian a `internalDataPath` al
  arrancar; rutas relativas (`ic_nav_x.xml`, `logo.png`) funcionan desde cwd.
  Los XML vectoriales con `fillColor` blanco se tiñen en runtime; si se crea
  un icono nuevo, dejarlo con `#FFFFFFFF` y tintar, o respetar pares `_o/_c`.

## 12. Insets, edición y render bajo demanda

- **Insets automáticos:** Android envía `systemBars | displayCutout` e `ime`
  por `ForjaActivity.nativeInsets(top, bottom, ime)`. El tope `top` se suma
  automáticamente al inicio de `ly` en `forja_ui_cuadro`; `bottom/ime` reduce el
  alto lógico usable (`forja_ui_margen_inferior_px = max(bottom, ime)`). Exponer
  con `ui.inset_superior/inferior/teclado()`. El scroll con campo enfocado
  autoajusta el offset para mantener visible el widget (`foco_ry/rh`).
- **Edición:** `ForjaUiCampo` tiene `cursor/ancla/multilinea`; tap coloca el
  cursor, arrastre selecciona, doble tap selecciona palabra; `ui.campo_copiar/
  cortar/pegar/seleccionar_todo()` operan sobre el campo enfocado y usan buffer
  interno de portapapeles (la app lo sincroniza con `android.clipboard_*`).
- **Render bajo demanda:** `forja_ui_timeout_ms()` devuelve 0 con input,
  animación, scroll o `ui.mantener_activo(verdadero)`, 120 ms con foco (caret) y
  250 ms en reposo. Android lo usa en `ALooper_pollOnce(timeout)` y despierta con
  input; escritorio duerme 16 ms si está ocioso. Las animaciones propias de la
  app (tema M3) deben llamar `ui.mantener_activo(verdadero)` mientras duran.

## 13. Extras del sprint 2

- Scroll: `fin_desplazable()` dibuja indicador vertical cuando el contenido
  excede el viewport; el offset se mantiene por clave de sesión.
- Texto rico: además de la heurística, acepta backticks explícitos
  (`` `texto con espacios` ``) que fuerzan un chip de código completo; los
  espacios internos se preservan como parte del snippet.
- Tema: `ui.tema_sistema_oscuro()` y Java `nativeTemaSistema` informan el modo
  oscuro del sistema; la app guarda `forja_tema_modo` (`auto`/`oscuro`/`claro`)
  y expone selector en Perfil. El botón de tema del header pasa a modo manual.

## 14. Panel sin salto de altura y pacing

- El fondo y borde de `panel()`/`tarjeta()` se emiten al abrir con la altura
  cacheada, pero al cerrar (`fin_panel`/`fin_tarjeta`) se **actualiza la altura
  de esas mismas operaciones** con el alto real del contenido antes de pintar.
  Así una card nueva o con contenido distinto (feedback de respuesta, etc.)
  cubre todo el texto en el primer cuadro, sin el salto de "card chica y al
  medio segundo crece".
- `fin_cuadro` hace frame pacing a ~120 fps (objetivo 8 ms) en Android/desktop;
  el render bajo demanda duerme en reposo. En Android hay logcat `ForjaPerf`
  cada 120 cuadros con fps, `avg`, `max`, `app`, `paint`, `present` para medir
  en dispositivo real (`adb logcat -s ForjaPerf`).
- Los snippets de título/prosa agrupan bloques completos (`funcion ... { ... }`)
  y `forja_ui_linea_codigo` mide avances por token sin el +1 px extra para no
  recortar el último carácter; los títulos no se justifican.

## 15. Teclado Android e insets sin saltos

- `ForjaPuente.teclado` crea un `EditText` invisible (1×1, alpha 0, sin
  sugerencias) con un centinela `\u200B`; cada cambio avisa por JNI
  `nativeTexto(String)` / `nativeBorrar(n)` y el runtime lo encola con mutex
  (`forja_ui_entrada_texto/borrar`) para que el campo enfocado lo consuma.
- El scroll solo autoajusta hacia arriba si el campo enfocado queda debajo del
  viewport (nunca hacia abajo), evitando el sube/baja al escribir.
- La barra de scroll lateral se dibuja solo en escritorio (`#ifndef __ANDROID__`);
  en Android no se muestra.
- `forja_ui_redimensionar_android` no reasigna el framebuffer cuando solo cambia
  el alto lógico por insets/IME; evita jank durante la animación del teclado.

## 16. Teclado Android (símbolos JNI) y estado de UI

- Las funciones JNI `Java_com_forja_gui_ForjaActivity_nativeTexto/nativeBorrar`
  deben definirse en Rust (`#[no_mangle]`, módulo `android_runtime` de
  `library/gui-rt/src/lib.rs`) porque el cdylib no exporta símbolos C sueltos;
  el wrapper Rust llama a helpers C `forja_android_native_texto_impl/borrar_impl`.
  Si se definen solo en C, el linker las descarta o duplica y Android falla con
  `UnsatisfiedLinkError`.
- El campo enfocado debe consumir la cola de entrada (`forja_ui_campo_consumir_entrada`)
  **siempre** que esté enfocado, no solo cuando `teclas_n > 0` (el `EditText`
  oculto no usa el array de teclas).
- En VM, asignar directamente a un global el `Texto` devuelto por un widget
  nativo (`g_ide_codigo = nuevo`) puede quedar como valor no-Texto en el cuadro
  siguiente (`tipo incompatible: se esperaba Texto`). Forzar copia con
  `nuevo + ""` (o subcadena) al asignar textos nativos a globales de larga vida.
- La cabecera se oculta al scrollear hacia abajo (`g_cabecera_oculta` según
  `ui.desplazamiento()`) y reaparece al scrollear hacia arriba; en fullscreen
  IDE también se oculta. El inset superior del sistema se sigue respetando.
- La barra de scroll lateral no se dibuja en Android; en Perfil no hay selector
  de tema (se maneja desde el botón del topbar).

## 17. Lista de verificación antes de entregar un cambio de GUI

- [ ] Leí `LANG_SPEC.md`, `GUI_SPEC.md`, y `CONVENCIONES.md` si toqué Rust.
- [ ] Si agregué `_ui_*`: `ui.c` → `ui_runtime.c` (`_rs` si aplica) →
      `ui_ffi.rs` → `std/ui.fa` → AOT (`expresiones.rs`, `lowering.rs`).
- [ ] Sin topes fijos nuevos; si hay array dinámico, inicializar/liberar en
      `forja_ui_iniciar`.
- [ ] Probé headless a 420 px y simulado 360/384 dp con escalas 1.5/2.8125.
- [ ] No hay overflow de texto, chips con puntuación, scroll roto, foco al
      arrastrar ni filas desalineadas.
- [ ] Recompilé `forja-rt-gui` y, si toqué runtime/std, las 4 ABIs Android,
      copié los `.so` a `jniLibs` y regeneré debug/release.
- [ ] Verifiqué al menos una captura real o headless de la pantalla afectada y
      anoté cualquier prueba no ejecutada.
