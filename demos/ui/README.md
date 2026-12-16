# Forja UI — widgets inmediatos, AOT nativo, medidos en ms

UI inmediata en el estilo de egui: cada cuadro el programa describe los widgets
en orden y el runtime los dibuja con el estado del cuadro anterior (hover, foco,
arrastre). Sin árbol retenido y sin capa de bindings: el widget es una llamada.

- **AOT nativo**: `forja aot` genera el ejecutable; el runtime de UI
  (`src/backend_llvm/ui.c`) se compila junto con el IR con GDI sobre un DIB de
  32 bits (doble buffer). No hay intérpretes en el medio.
- **Modular y personalizable**: todo widget se re-estiliza con la pila de
  estilo (`ui.empujar_estilo()`, `ui.color_estilo(...)`, `ui.medida(...)`,
  `ui.quitar_estilo()`): colores (fondo, panel, texto, texto suave, acento,
  acento hover, acento activo, borde, campo) y medidas (radio, padding,
  espacio, tamaño de texto).
- **Latencia en ms como métrica de primera clase**: cada `ui.fin_cuadro()` mide
  el cuadro completo (widgets + dibujo + presentación) con QPC/`monotonic` y lo
  expone con `ui.latencia_ms()`, `ui.latencia_promedio_ms()` y `ui.frames()`.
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

Widgets: `titulo`, `etiqueta`, `boton` (devuelve si se soltó el clic adentro),
`casilla` (devuelve el nuevo valor), `deslizador` (devuelve el nuevo valor),
`campo` (devuelve el texto editado), `progreso`, `separador`, contenedores
`panel`/`fin_panel` y `fila`/`fin_fila`.

Estilo: `color(ranura, r, g, b)` y `medida(ranura, valor)` sobre el estilo
actual; `empujar_estilo()`/`quitar_estilo()` apilan un estilo para una región.

Métricas: `latencia_ms()`, `latencia_promedio_ms()`, `frames()`, `ancho()`,
`alto()`, `raton_x()`, `raton_y()`, `pulsado()`.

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

Medición en una máquina de desarrollo (headless, GDI incluido): el primer cuadro
~3 ms (creación de la fuente) y después ~0.36–0.43 ms por cuadro; 600 cuadros
promedian ~0.38 ms.

## Cómo está hecho

- `src/backend_llvm/ui.c` — estado de la UI, layout en columna/fila, widgets
  inmediatos, pila de estilo, cronómetro y dibujo GDI (`CreateDIBSection`,
  `RoundRect`, `FillRect`, `TextOutA`, `BitBlt`). En Linux sólo corre headless
  (la lógica y el cronómetro, sin dibujo).
- `library/std/ui.fa` — API pública en Forja sobre las primitivas `_ui_*`.
- `tests/native_ui.rs` — clic, casilla, deslizador y campo con entrada guionada
  en headless, más el tope de latencia.
