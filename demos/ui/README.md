# Forja UI — widgets inmediatos, AOT nativo, medidos en ms

UI inmediata en el estilo de egui: cada cuadro el programa describe los widgets
en orden y el runtime los dibuja con el estado del cuadro anterior (hover, foco,
arrastre). Sin árbol retenido y sin capa de bindings: el widget es una llamada.

- **AOT nativo**: `forja aot` genera el ejecutable; el runtime de UI
  (`src/backend_llvm/ui.c`) se compila junto con el IR. Cada widget registra
  operaciones (rects redondeados, bordes, líneas, anillos, texto) en una lista;
  al cerrar el cuadro se compara con la anterior y **sólo se repintan los
  rectángulos que cambiaron** (un cuadro sin cambios no toca ningún píxel).
  El rasterizador es propio y con antialiasing sobre un búfer de 32 bits (doble
  buffer); el texto sale de un **atlas de glifos alfa 8 bits** por fuente (en
  Windows GDI sólo se usa una vez por glifo nuevo, nunca en régimen; en
  Linux/macOS lo rasteriza `stb_truetype` la primera vez). No hay intérpretes
  en el medio.
- **Modular y personalizable**: todo widget se re-estiliza con la pila de
  estilo (`ui.empujar_estilo()`, `ui.color_estilo(...)`, `ui.medida(...)`,
  `ui.quitar_estilo()`): colores (fondo, panel, texto, texto suave, acento,
  acento hover, acento activo, borde, campo) y medidas (radio, padding,
  espacio, tamaño de texto).
- **Latencia en ms como métrica de primera clase**: cada `ui.fin_cuadro()` mide
  el cuadro completo (widgets + dibujo + presentación) con QPC/`monotonic` y lo
  expone con `ui.latencia_ms()`, `ui.latencia_promedio_ms()` y `ui.frames()`.
- **Peso**: un ejecutable AOT con `std/ui` mide ~150–260 KB (`mini` 148 KiB,
  `widgets.exe` 260 KiB; incluye `stb_image` + `stb_truetype` para Linux/macOS,
  y `tareas.exe` 215 KiB) y compila en ~3–4 s. `Cargo.lock` tiene 266 paquetes.
- **Capturas de referencia** (generadas con `ui.ps1`/headless, commiteadas):
  `widgets.png` (todos los widgets), `fotos.png` (grilla de fotos cargando) y
  `formulario.png`.
- **Plataforma**: ventana nativa en **Windows** (Win32 + GDI para glifos),
  **Linux** (X11 enlazando `libX11.so.6`, sin `libx11-dev`; fuentes DejaVu o
  `FORJA_UI_FUENTE`) y **macOS** (Cocoa/AppKit en Objective-C, runtime `.m`).
  Imágenes con `stb_image` en las tres (sin GDI+). Headless y capturas BMP
  funcionan en todas; en Linux no hace falta servidor X para headless.
- **Headless para CI**: `FORJA_UI_HEADLESS=1` corre sin ventana (dibuja igual
  en Windows sobre el DIB) y `FORJA_UI_FRAMES=N` corta solo; la entrada se
  guiona con `ui.mover(x, y)`, `ui.pulsar()`, `ui.soltar()` y `ui.tecla(c)`.

## API (`importar "std/ui"`)

```fa
importar "std/ui"

variable contador = 0
variable activo = verdadero
variable volumen = 50.0
variable nombre = "Ana"

si (ui.iniciar("Forja UI", 900, 600)) {
    mientras (ui.abierta()) {
        ui.cuadro()
        ui.titulo_ventana("Forja UI")
        ui.etiqueta("contador: " + a_texto(contador))
        si (ui.boton_clic("+1")) { contador = contador + 1 }
        activo = ui.casilla("activo", activo)
        volumen = ui.deslizador("volumen", volumen, 0.0, 100.0)
        nombre = ui.campo_texto("nombre", nombre)
        ui.progreso(volumen / 100.0)
        ui.separador()
        ui.fin_cuadro()
    }
    ui.cerrar()
}
```

Widgets: `titulo_ventana`, `sub_titulo`, `etiqueta`, `boton_clic` (devuelve si
se soltó el clic adentro), `casilla` (devuelve el nuevo valor), `deslizador`
(devuelve el nuevo valor), `campo_texto` (devuelve el texto editado),
`progreso`, `separador`, contenedores `panel`/`fin_panel`,
`tarjeta`/`fin_tarjeta` y `fila`/`fin_fila`; el catálogo completo está en la
tabla de abajo.

## Layout: columnas, grilla y responsividad

- `ui.limitar_ancho(px)` acota el borde derecho de la columna a `px` desde el
  cursor actual; `ui.centrar_columna(ancho)` centra en la ventana una columna de
  `ancho` px (se reinicia cada cuadro).
- `ui.fila()` / `ui.fin_fila()`: fila de flujo natural. Los widgets naturales
  (botones, radios, casillas, insignias…) van a su ancho y **envuelven solos**
  cuando ya no entran; los widgets anchos (campos, selector, texto largo,
  deslizador, progreso, gráfico, alerta, separador) ocupan lo que queda de la
  fila.
- `ui.fila_celdas(n)` / `ui.fin_fila()`: grilla de `n` columnas iguales.
- `ui.fila_responsiva(minimo)` / `ui.fin_fila()`: grilla responsiva; las
  columnas miden al menos `minimo` px y la fila se reacomoda sola (2, 3… o 1
  columna según el ancho de la ventana) y envuelve a la fila siguiente.
- `ui.espacio(px)` agrega aire horizontal dentro de una fila (vertical fuera).
- Los widgets con etiqueta (`campo_texto`, `contrasena`, `texto_largo`,
  `selector`, `deslizador`, `numero`) dibujan la etiqueta arriba del control y
  se pueden poner en celdas sin desalinear la fila.

Estilo: `color_estilo(ranura, r, g, b)` y `medida(ranura, valor)` sobre el estilo
actual; `empujar_estilo()`/`quitar_estilo()` apilan un estilo para una región.

Métricas: `latencia_ms()`, `latencia_promedio_ms()`, `frames()`, `ancho()`,
`alto()`, `raton_x()`, `raton_y()`, `pulsado()`. Entrada guionada (tests y
headless): `mover(x, y)`, `pulsar()`, `soltar()`, `tecla(c)`.

## Catálogo de widgets

| categoría | widgets |
|---|---|
| texto | `titulo_ventana`, `sub_titulo`, `etiqueta` |
| botones | `boton_clic` (devuelve si se soltó el clic adentro) |
| selección | `casilla`, `interruptor`, `radio` + `grupo_radio(opciones, i)`, `selector(etiqueta, opciones, i)` (desplegable), `pestanas(etiquetas, i)`, `desplegable_abierto()` |
| entrada | `campo_texto`, `contrasena`, `texto_largo` (multilínea), `deslizador`, `numero(etq, v, paso, min, max)` |
| datos | `progreso`, `progreso_circular(v, tam)`, `grafico_barras(valores, max)`, `insignia(texto, tipo)` |
| feedback | `alerta(texto, tipo)` e `insignia` con los mismos tipos: 0 info, 1 éxito, 2 aviso, 3 error, 4 neutro |
| contenedores | `fila`/`fin_fila`, `fila_celdas(n)`/`fin_fila`, `fila_responsiva(min)`/`fin_fila`, `panel`/`fin_panel`, `tarjeta(titulo, alto)`/`fin_tarjeta` (`alto` 0 = auto), `espacio(px)` (las tarjetas y paneles se pueden poner dentro de celdas) |
| imágenes | `imagen(ruta, ancho, alto)` — jpg/png/bmp decodificada con `stb_image` (cacheada por ruta) y escalada bilineal; `ancho` 0 = ancho de celda/columna, `alto` 0 = proporcional; devuelve falso si falla |
| layout | `centrar_columna(ancho)`, `limitar_ancho(px)` |

Estilo: `color_estilo(ranura, r, g, b)` (0 fondo, 1 panel, 2 texto, 3 texto
suave, 4 acento, 5 acento hover, 6 acento activo, 7 borde, 8 campo),
`medida(ranura, v)` (0 radio, 1 padding, 2 espacio, 3 tamaño de texto),
`empujar_estilo()`/`quitar_estilo()` para re-estilizar una región, y temas
prearmados con `tema("oscuro" | "claro" | "violeta" | "verde" | "ambar")`.

`demos/ui/widgets.fa` tiene dos pestañas:

- **Todos los widgets**: todo el catálogo en una sola pantalla (1240x1020,
  columna centrada de 1180) repartido en tres tarjetas en columnas (Controles,
  Entrada, Datos y avisos), sin sub-pestañas.
- **Fotos**: grilla responsiva (`fila_responsiva(260)`) con carga progresiva
  de una fotografía por cuadro; la cabecera muestra los ms del cuadro (la
  decodificación `stb_image` + el escalado bilineal de la foto nueva incluidos). Las
  fotos salen de `demos/ui/fotos/` (o `fotos/` si se corre desde ahí): se puede
  soltar cualquier `.jpg/.jpeg/.png/.bmp` ahí. Botones Reiniciar / Cargar todas
  y casilla para repetir la carga. `FORJA_UI_TAB=1` arranca en esta pestaña.

## Medir latencia y ver el formulario

```bash
forja aot demos/ui/formulario.fa formulario.exe
./formulario.exe                       # ventana con la latencia en vivo
FORJA_UI_HEADLESS=1 FORJA_UI_FRAMES=300 FORJA_UI_CAPTURA=captura.bmp ./formulario.exe
```

`demos/ui/main.fa` es la demo mínima y `demos/ui/formulario.fa` el formulario
completo (nombre, correo, edad, casillas, botones con estilo propio, barra de
progreso, estado). La cabecera muestra en vivo `cuadro N · último: X ms ·
promedio: Y ms`.

Con `FORJA_UI_HEADLESS=1` imprime al final `cuadros`, `latencia promedio (ms)` y
`último cuadro (ms)`; `FORJA_UI_CAPTURA=<ruta.bmp>` vuelca el cuadro dibujado a
un BMP (32 bits) para verlo sin ventana.

Revisar el diseño sin ventana (compila, captura y convierte a PNG):

```powershell
.\ui.ps1                       # widgets.fa -> widgets.png
.\ui.ps1 .\formulario.fa       # formulario.fa -> formulario.png
```

`ui.limitar_ancho(620.0)` acota el ancho de la columna del cuadro (un formulario
de 560–620 px dentro de una ventana más ancha queda alineado; se reinicia cada
cuadro) y `ui.centrar_columna(760.0)` la centra.

Medición en una máquina de desarrollo (headless, 300 cuadros; el primer cuadro
crea el atlas de glifos y cuesta ~1.6–4.2 ms):

| demo | cuadro en régimen (sin cambios / con el texto de ms cambiando) | promedio 300 cuadros | repintado completo (`FORJA_UI_SIN_CACHE=1`) |
|---|---|---|---|
| `main.fa` | ~0.002 ms (los widgets no cambian) | **0.007 ms** | 0.16 ms |
| `formulario.fa` (860x640) | ~0.01–0.02 ms | **0.02 ms** | 0.20 ms |
| `widgets.fa` pestaña Todos (1240x1020, 3 columnas de tarjetas) | ~0.015–0.03 ms | **0.08 ms** | 0.4 ms |
| `widgets.fa` pestaña Fotos cargando 12 fotos | 6–10 ms por foto nueva (decodificar + escalar) | **6.4 ms** (12 cuadros) | 5.6 ms (grilla completa) |

`FORJA_UI_SIN_CACHE=1` desactiva la lista diferencial y repinta todo el cuadro
cada vez: sirve para medir el peor caso (un cambio de pestaña o un tema nuevo).
Histórico: GDI con `RoundRect`/pluma por widget costaba ~2 ms de formas y 12 ms
al pasar a rasterizado software con `DrawTextA`; el atlas de glifos, el
rasterizado por spans y el repintado por rectángulos sucios lo bajaron ~60×.

## Cómo está hecho

- Imágenes: `ui.imagen` decodifica con `stb_image` (jpg/png/bmp) a 32bpp y
  guarda el buffer en una caché por ruta (hasta 64 imágenes); pintar es un
  escalado bilineal entero; un cuadro donde no cambia ninguna imagen no se
  repinta. `stb_image`/`stb_truetype` van vendorizados en `src/backend_llvm/`
  y se incluyen en `RUNTIME_C`.
- `src/backend_llvm/ui.c` — estado de la UI, layout en columna/fila/celdas con
  `fila_responsiva`, widgets inmediatos, pila de estilo, cronómetro y dibujo:
  lista de operaciones con comparación contra el cuadro anterior y repintado
  por rectángulos sucios (clip por operación), rasterizador software con
  cobertura fraccional (SDF de rect redondeado con `sqrt` sólo en esquinas,
  relleno por spans con stores de 64 bits, bordes con banda de esquinas, líneas
  y anillos) y texto con atlas de glifos alfa 8 bits por (tamaño, peso) creado
  bajo demanda con un búfer de raspado compartido (GDI en Windows;
  `stb_truetype` en Linux/macOS). `WM_SIZE`/`ConfigureNotify`/`windowDidResize`
  recrean el backbuffer e invalidan la lista anterior. La ventana es Win32 en
  Windows, X11 en Linux y Cocoa en macOS; sin servidor gráfico queda
  `FORJA_UI_HEADLESS=1`.
- `library/std/ui.fa` — API pública en Forja sobre las primitivas `_ui_*`.
- `tests/native_ui.rs` — clic, casilla, deslizador, campo, contraseña, área de
  texto, pestañas, selector y número con entrada guionada en headless, layout
  en grilla/centrado, el tope de latencia, una captura BMP que verifica que
  los rectángulos redondeados pintan los 4 bordes y dejan la esquina fuera del
  radio, y otra que tras un clic sólo cambia la casilla pulsada (repintado
  sucio).
