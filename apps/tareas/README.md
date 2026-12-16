# Tareas · M3 Expressive (Forja UI + SQLite local)

App de tareas completa escrita en Forja, **fuera de `src/`**: usa la UI
inmediata nativa (`std/ui`), un módulo de diseño propio con estética
**Material 3 Expressive** (`m3.fa`) y una base **SQLite local** (`tareas.db`)
operada por un helper C que carga `winsqlite3.dll` de Windows.

- Login y registro de cuentas (contraseña con SHA-256 + sal por correo).
- Tras iniciar sesión: crear tareas (título, detalle y prioridad alta/media/baja),
  filtrar (todas / pendientes / hechas), marcar como hechas, eliminar, paginar
  (3 por página) y borrar las completadas desde Perfil.
- Estética M3 Expressive: tema claro lavanda, bloques tonales de color, formas
  muy redondeadas (píldoras y tarjetas 28 px), tipografía display y chips/paneles
  de estadísticas (pendientes / hechas / totales) con barra de progreso.
- Todo en AOT nativo (`forja aot`), sin GPU ni Cargo en tiempo de ejecución.

## Compilar y ejecutar

Requisitos: `clang` (para `dbhelper.exe`) y `forja` (release del repo). Windows
10/11 trae `winsqlite3.dll` en `System32`.

```powershell
cd apps\tareas
clang -O2 -o dbhelper.exe dbhelper.c

# desde la raíz del repo:
forja aot apps\tareas\main.fa apps\tareas\tareas.exe

cd apps\tareas
.\tareas.exe           # arranca en Login (con botón "Probar demo")
```

Cuenta demo (se crea sola con "Probar demo" o `FORJA_TAREAS_PANTALLA=app`):
**demo@forja.dev / demo1234**. También podés crear tu propia cuenta en
"Crear cuenta"; los datos quedan en `apps/tareas/tareas.db` (junto a
`dbhelper.exe`).

Capturas de referencia: [`capturas/login.png`](capturas/login.png),
[`registro.png`](capturas/registro.png), [`tareas.png`](capturas/tareas.png),
[`nueva.png`](capturas/nueva.png), [`perfil.png`](capturas/perfil.png).

Variables de entorno:

| Variable | Uso |
|---|---|
| `FORJA_TAREAS_PANTALLA=registro` | Abre directo en Crear cuenta |
| `FORJA_TAREAS_PANTALLA=app` | Inicia sesión con la cuenta demo (crea tareas de ejemplo si faltan) |
| `FORJA_TAREAS_PANTALLA=nueva` | Cuenta demo + vista Nueva tarea |
| `FORJA_TAREAS_PANTALLA=perfil` | Cuenta demo + vista Perfil |
| `FORJA_UI_HEADLESS=1` `FORJA_UI_FRAMES=N` `FORJA_UI_CAPTURA=salida.bmp` | Correr sin ventana y volcar el cuadro (capturas/CI) |

## Arquitectura

| Archivo | Rol |
|---|---|
| `main.fa` | App: estados login/registro/app, navegación Tareas/Nueva/Perfil, formularios, lista paginada y acciones |
| `m3.fa` | Módulo de diseño M3 Expressive sobre `std/ui`: paleta y medidas, tipografía display, contenedores tonales (héroe, tarjetas, estadísticas, tarjetas de tarea por prioridad/estado), botones píldora, chips, navegación y progreso |
| `db.fa` | Cliente SQLite para Forja: clases `Usuario`/`Tarea`, hash de contraseña, validaciones y operaciones (registrar, login, listar, crear, marcar, eliminar, limpiar hechas) |
| `dbhelper.c` / `dbhelper.exe` | Helper C que carga `winsqlite3.dll` con `LoadLibraryA`/`GetProcAddress`, abre `tareas.db` junto al exe y ejecuta operaciones con sentencias preparadas; protocolo: `dbhelper.exe <op> <arg_base64>...` → una línea JSON |
| `prueba_db.fa` | Prueba automática de la capa de datos (16 comprobaciones, usa `TAREAS_DB` para una base temporal) |
| `capturas/` | Capturas headless de las 5 pantallas |

La base se comunica desde Forja con `std/proceso` (`proceso.ejecutar`) y
`std/json`/`std/codificacion` (Base64 para argumentos sin problemas de comillas
o espacios). Esquema SQLite:

```sql
CREATE TABLE usuarios (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  nombre TEXT NOT NULL,
  email TEXT NOT NULL UNIQUE COLLATE NOCASE,
  clave_hash TEXT NOT NULL
);
CREATE TABLE tareas (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  usuario_id INTEGER NOT NULL REFERENCES usuarios(id) ON DELETE CASCADE,
  titulo TEXT NOT NULL,
  detalle TEXT NOT NULL DEFAULT '',
  prioridad INTEGER NOT NULL DEFAULT 1,  -- 0 alta, 1 media, 2 baja
  hecha INTEGER NOT NULL DEFAULT 0
);
```

### Prueba de la capa de datos

```powershell
forja aot apps\tareas\prueba_db.fa apps\tareas\prueba_db.exe
cd apps\tareas
.\prueba_db.exe    # 16 ok ... TODO OK
```

## Notas de diseño y límites

- La UI se compone **sin agregar primitivas ni widgets al runtime**; `m3.fa`
  usa la pila de estilos y los widgets que ya expone `std/ui`. En
  `src/backend_llvm/ui.c` sólo se corrigió el manejo de entrada/indicadores de
  los campos: el teclado real (`WM_CHAR` se descartaba al limpiar `teclas_n`
  después de `bombear()`), el foco al primer clic (`SetForegroundWindow` +
  `SetFocus` en `WM_LBUTTONDOWN`), el **caret parpadeante** con borde de foco
  de 2 px en el campo enfocado y el cursor **I-beam** sobre los inputs.
- Un solo clic enfoca un input (borde violeta de 2 px + caret parpadeante al
  final del texto + cursor I-beam al pasar por encima).
- Sin scroll en `std/ui`: la lista de tareas se pagina de a 3 tarjetas.
- Las contraseñas usan SHA-256 con sal fija por correo (`std/hash`); alcanza
  para una app local de ejemplo, no es un KDF de producción (Argon2/bcrypt).
- `dbhelper.exe` y `winsqlite3.dll` son Windows-específicos: la UI de
  `std/ui` ya es multiplataforma (Win32/X11/Cocoa), pero esta app usa SQLite
  local vía `winsqlite3.dll`, así que la app completa corre hoy en Windows.
- Un argumento vacío se codifica como `=` para que no desaparezca de la línea
  de comandos de `cmd /C`.
