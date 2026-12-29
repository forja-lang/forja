# Tareas · Material 3 Compose (Forja UI + SQLite)

App de tareas completa escrita **íntegramente en Forja** sobre la UI inmediata
nueva (`std/ui`) y `std/sqlite` nativo. El theme (`m3.fa`) replica el sistema
visual de **Material 3 / Jetpack Compose** de Android: paleta baseline M3,
superficies tonales, tipografía display/headline/title/body/label, tarjetas
redondeadas 16 dp, botones pill (`FilledButton`, `FilledTonalButton`,
`TextButton`), `ExtendedFAB`, `FilterChip`, `OutlinedTextField`,
`NavigationBar`, `LinearProgressIndicator` y `Snackbar`.

## Uso

Desde la raíz del repo:

```bash
forja ejecutar apps/tareas/main.fa
# o con el runtime de UI directo:
./target/debug/forja-rt-gui apps/tareas/main.fa
```

La base SQLite se crea junto al directorio de ejecución (`tareas.db`), o en la
ruta de `FORJA_TAREAS_DB`. En Android se usa el directorio interno de la app
(`files/tareas.db`) y el AAR `forja-gui-rt` ya trae `std/sqlite`.

### Android (plantilla/AAR)

Copiá `main.fa`, `m3.fa` y `db.fa` a `assets/` de la app Android (el runtime
necesita `main.fa` en la raíz de assets y resuelve `importar "m3"` / `"db"`
relativos):

```bash
cp apps/tareas/{main,m3,db}.fa library/gui-rt/android/app/src/main/assets/
cd library/gui-rt/android && ./gradlew assembleDebug
```

O usá el AAR `dist/forja-gui-rt-<version>.aar` en tu propio proyecto Android
con `com.forja.gui.ForjaActivity`.

## Funcionalidad

- Login y registro con contraseña SHA-256 + sal por correo (cuenta local).
- Crear tareas (título, detalle y prioridad alta/media/baja).
- Filtrar por todas / pendientes / hechas con `FilterChip`.
- Marcar como hechas, eliminar y scroll táctil/rueda de la lista.
- Estadísticas (pendientes, hechas, total) en tarjetas tonales y progreso.
- Perfil con resumen, borrar completadas y cerrar sesión.
- Cuenta demo: **demo@forja.dev / demo1234** (se crea con tareas de ejemplo).

Variables de entorno para capturas/pruebas:

| Variable | Uso |
|---|---|
| `FORJA_TAREAS_PANTALLA=registro` | Abre Crear cuenta |
| `FORJA_TAREAS_PANTALLA=app` | Sesión demo en Mis tareas |
| `FORJA_TAREAS_PANTALLA=nueva` | Sesión demo en Nueva tarea |
| `FORJA_TAREAS_PANTALLA=perfil` | Sesión demo en Perfil |
| `FORJA_TAREAS_DB=ruta.db` | Ruta alternativa de SQLite |
| `FORJA_UI_HEADLESS=1` `FORJA_UI_FRAMES=N` `FORJA_UI_CAPTURA=salida.bmp` | Captura sin ventana |

## Arquitectura

| Archivo | Rol |
|---|---|
| `main.fa` | App: login/registro/sesión, navegación Tareas/Nueva/Perfil, lista con scroll y acciones |
| `m3.fa` | Theme Material 3 Compose sobre `std/ui`: paleta, tipografía y componentes |
| `db.fa` | Cliente SQLite con `std/sqlite` (clases `Usuario`/`Tarea`, hash y validaciones) |
| `prueba_db.fa` | Prueba automática de la capa de datos (18 comprobaciones) |
| `capturas/` | Capturas headless de las 5 pantallas |

### Prueba de datos

```bash
FORJA_TAREAS_DB=/tmp/tareas_prueba.db ./target/debug/forja-rt-gui apps/tareas/prueba_db.fa
# prueba_db: 18 ok, 0 fallos
# TODO OK
```

## Notas de diseño

- Sin `dbhelper.exe` ni dependencias C/Windows: la persistencia es SQLite nativo
  de la VM (`std/sqlite`), por lo que la app corre en escritorio y Android con
  el nuevo runtime `forja-gui-rt`.
- El tema no agrega primitivas al runtime: todo se compone con la pila de
  estilos y los widgets de `std/ui` (`empujar_estilo`, `quitar_estilo`,
  `tarjeta`, `panel`, `fila_celdas`, `desplazable`, `boton_clic`, etc.).
- Las contraseñas usan SHA-256 con sal fija por correo; es una app de ejemplo
  local, no un KDF de producción (para producción usar Argon2/bcrypt).
