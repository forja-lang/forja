# Contribuir a Forja (fa)

¡Gracias por tu interés en Forja! Este documento describe cómo preparar el
entorno, las convenciones del repositorio y cómo enviar cambios.

> Esta guía consolida las decisiones de higiene del repositorio
> (`.gitignore`, `Cargo.lock`, perfiles de build, licencia y CI).

---

## 1. Requisitos

- [Rust **stable**](https://rustup.rs/) (vía `rustup`).
- Git (con soporte de submódulos).
- Opcional: Node.js 20+ para construir la documentación (`docs/`).

## 2. Clonar el repositorio (con submódulos)

El proyecto usa **submódulos git**. Clónalo recursivamente:

```bash
git clone --recurse-submodules https://github.com/forja-lang/forja.git
cd forja
```

Si ya lo clonaste sin submódulos:

```bash
git submodule update --init --recursive
```

Los submódulos se usan **en el commit que registra este repositorio**, no en la
punta de su rama. El `branch = main` de `.gitmodules` es sólo una anotación:
no uses `git submodule update --remote` para compilar o publicar. Actualizar un
submódulo es un cambio deliberado: se commitea el submódulo y después el puntero.

## 3. Compilar, probar y verificar

Comandos base (equivalentes a lo que corre el CI):

```bash
bash scripts/verify.sh     # fmt + clippy + check + test (recomendado)
cargo build                  # compila en modo debug
cargo test --workspace       # tests del paquete raíz y de los crates
cargo fmt --all -- --check   # verifica el formato
cargo clippy --workspace --all-targets   # análisis estático (incluye crates)
python scripts/nombres.py    # nombres en inglés pendientes (ver CONVENCIONES.md)
bash scripts/verificar-rapido.sh forja-repl forja-cli   # sólo las crates que tocaste
```

> **No uses `cargo test -p forja` ni `cargo check --workspace --all-targets` para verificar un
> cambio de una crate**: compilan los ~60 binarios de test del compilador, el corpus, los goldens
> y las crates de GUI (decenas de minutos). `verificar-rapido.sh` chequea y testea sólo la lib de
> las crates que nombrás, en segundos. `--todo` queda para antes de mezclar.

Los nombres de tipos, funciones, campos y módulos siguen
[`CONVENCIONES.md`](CONVENCIONES.md): identificadores en español, ASCII, una sola palabra por
concepto. `scripts/nombres.py --max N` es la puerta que usará el CI para que la deuda no crezca.

Compilaciones optimizadas:

```bash
cargo build --release         # perfil release (prioriza VELOCIDAD — ver §6)
cargo build --profile dist    # perfil dist (prioriza TAMAÑO, para distribución)
cargo build --profile dist-android -p forja-android-rt   # AAR (ThinLTO)
```

## 4. Estructura del repositorio y submódulos

El repositorio raíz es un **workspace de Cargo** que contiene el compilador
(`forja`) y todos sus crates. Además, hay **submódulos git** con lo que se
consume o publica por separado:

| Submódulo | Rol |
|---|---|
| `compiler/forja-syntax` | Frontend reutilizable (lexer, parser, AST); lo consume `forja-gui-rt` |
| `library/gui-theme`, `library/gui-core`, `library/gui-rt` | Stack GUI (Material You sobre xilem) |
| `library/rt`, `library/android`, `library/wasm`, `library/wasm-gui` | Runtimes (escritorio, Android, WASM) |
| `library/std`, `library/gui` | Librería estándar (`.fa`) |
| `ejemplos` | Ejemplos del lenguaje |

El resto de `compiler/` (`forja`, `forja-types`, `forja-errors`, `forja-span`,
`forja-session`, `forja-hir`, `forja-ir`, `forja-bytecode`, `forja-driver`,
`forja-runtime`, `forja-vm`, `forja-native`, `forja-registry`, `forja-fmt`,
`forja-lint`) vive **en el árbol**: cambia junto al compilador y no se publica de
forma independiente. El código del crate `forja` está en `src/`;
`compiler/forja/Cargo.toml` es sólo su manifiesto.

Los directorios ignorados (`docs/`, `dist/`, `scratch/`) **no** son
submódulos: son contenido local del checkout.

## 5. Estrategia de `Cargo.lock` y submódulos

Decisión adoptada:

1. **El workspace de la raíz es la fuente de verdad.** El archivo
   [`Cargo.lock`](Cargo.lock) de la raíz bloquea las dependencias del crate
   `forja` y de **todos** los crates del workspace —los de `compiler/` y los de
   `library/`—, estén en el árbol o en submódulos.
2. **El CI usa `--locked`.** Los workflows construyen con `cargo build --locked`
   y `cargo test --locked` para garantizar que el lock versionado coincide con
   el manifiesto y que las builds no resuelven dependencias nuevas por sorpresa.
3. **Locks de submódulos = builds independientes.** `library/wasm/Cargo.lock`
   y `library/gui-rt/Cargo.lock` pertenecen a **submódulos git** (repos
   propios). Se conservan porque esos repos pueden construirse de forma
   independiente (p. ej. publicación como crate suelto o builds WASM aislados).
   **No se borran** sin verificar antes que el crate ya no se construye por
   separado.
4. **Miembros excluidos del workspace.** `fuzz/` y `patches/masonry`,
   `patches/masonry_winit`, `patches/xilem` están en `[workspace].exclude`; son
   builds **independientes** y mantienen su propio `Cargo.lock` a propósito.

> Resumen: para el código del workspace, el lock relevante es el de la raíz.
> Todo cambio de dependencias debe reflejarse en `Cargo.lock` y validarse con
> `cargo build --locked` antes de enviar el PR.

## 6. Perfiles de build

[`Cargo.toml`](Cargo.toml) define tres perfiles diferenciados:

| Perfil | Opt. nivel | `panic` | `strip` | Uso |
|---|---|---|---|---|
| `release` | `3` (velocidad) | unwind (por defecto) | no | Desarrollo y benchmarks |
| `dist` | `"z"` (tamaño) | `abort` | `symbols` | Artefactos de distribución |
| `dist-android` | `"z"` (tamaño) | `abort` | `symbols` | `.so` / AAR Android (ThinLTO) |

- El perfil **`release` prioriza velocidad** (compilador/VM) y **retira
  `panic = "abort"`** para preservar backtraces y permitir que los tests
  capturen panics.
- El perfil **`dist`** hereda de `release` y prioriza **tamaño**: úsalo para
  releases de escritorio (`cargo build --profile dist`).
- El perfil **`dist-android`** mantiene el tamaño de `dist` pero usa
  **ThinLTO**, para no pagar LTO `fat` en cada uno de los 4 ABIs Android.
  [`scripts/build-aar.sh`](scripts/build-aar.sh) lo usa por defecto
  (`FORJA_AAR_PROFILE` permite cambiarlo).

## 7. Política de archivos ignorados

El [`.gitignore`](.gitignore) **no** usa wildcards amplios:

- ❌ No se ignoran `*test*` / `*tests*` (ignoraban archivos legítimos como
  `leibniz_test.fa` o `contest.rs`). Solo se ignora el directorio `tests/`.
- ❌ No se ignora `*.md` globalmente (ocultaba documentación en subcarpetas).
  Solo se excluyen artefactos generados explícitos (p. ej. `dist/*.md`).

Al añadir reglas, **prefiere patrones específicos** sobre wildcards amplios.

## 8. Enviar un Pull Request

1. Crea una rama descriptiva (`feat/...`, `fix/...`, `docs/...`).
2. Asegúrate de que pasan `cargo build`, `cargo test`, `cargo fmt --check` y
   `cargo clippy`.
3. Rellena la plantilla de PR ([`.github/pull_request_template.md`](.github/pull_request_template.md)).
4. Espera a que el CI quede en verde.

### Trabajo concurrente y ownership

Para evitar ediciones cruzadas entre sesiones/agentes:

1. **Una sesión por área.** Definí un owner por área (`syntax`, `types`,
   `bytecode`/IR, `VM`/GC, `docs`, `CI`) antes de empezar. Si dos tareas tocan
   el mismo archivo, se serializan.
2. **Archivos calientes.** `src/lib.rs`, `compiler/forja-bytecode/src/**`,
   `compiler/forja-ir/src/ir*.rs`, `Cargo.toml` y `CHANGELOG.md` tienen **un
   solo escritor** por ciclo. Anunciá el cambio en el PR/issue antes de editar.
3. **PRs pequeños.** Un PR = una tarea. No mezcles arreglos "ajenos a la tarea";
   si un cambio de otra área es necesario, registralo en `CHANGELOG.md`
   (§"Deudas ajenas tocadas") y enlazá la tarea correspondiente en el CHANGELOG.
4. **`CHANGELOG.md`:** lo actualiza únicamente quien cierra la tarea (o el
   coordinador), no cada PR.
5. **Verificación antes de mezclar:** `bash scripts/verify.sh` y, si tocaste
   `tests/`, `git add -f tests/<archivo>.rs` (ver §11).

### CI vs CD

Los workflows están separados por responsabilidad:

- **CI** — valida, no escribe ni publica: [`ci.yml`](.github/workflows/ci.yml)
  (fmt, clippy, tests en 3 SO, tests del workspace, cobertura ASM, docs, build
  de Android para validar, auditoría de dependencias RUSTSEC),
  [`perf-regression.yml`](.github/workflows/perf-regression.yml) y
  [`crate-ci.yml`](.github/workflows/crate-ci.yml) (reutilizable por los repos
  de los submódulos).
- **CD** — entrega, sólo en push a `main`/`master`:
  [`cd.yml`](.github/workflows/cd.yml) (binarios multiplataforma, AAR de
  Android, WASM y release firmado con cosign). No se dispara en pull requests.

Cada activación automática tiene sus límites escritos en la cabecera del
workflow. Los que importan:

- **`cd.yml`** no corre en PRs y el job `version` corta la cadena si el tag
  `v<version>` ya existe (cada merge a main recompilaba las 8 plataformas para
  reintentar publicar la misma versión). `build-wasm` y `build-aar-so`
  dependen de `gate`: nada se publica si build+test falla. Para republicar a
  mano: `workflow_dispatch` con `forzar: true`.
- **`metricas.yml`** es el único workflow de CI que escribe en el repo
  (commitea el `README.md`). En PRs sólo comprueba y avisa; no se re-dispara a
  sí mismo (si el último commit es el suyo, no corre).
- **`ci.yml`** y **`perf-regression.yml`** cancelan la corrida anterior cuando
  llega un push/PR nuevo a la misma rama (en main se encola, para no dejar el
  commit sin veredicto).
- **`submodules.yml`** mueve punteros de submódulos y commitea en main: sólo
  corre en `forja-lang/forja`, una vez al día o a mano, y no cancela corridas.
  Si el commit deja CI rojo, el puntero se revierte a mano.
- **`forja-assistant.yml`** responde issues nuevos (de humanos) y comentarios
  en issues etiquetados `pregunta`/`question`, nunca a comentarios de un bot
  (su propia respuesta lo re-disparaba en bucle).

Las cifras de documentación no se mantienen a mano: [`metricas.yml`](.github/workflows/metricas.yml)
recalcula las del `README.md` y las commitea cuando cambian. El sitio de
documentación vive en su propio repo (`forja-lang.github.io`), así que este
repositorio no lo publica.

### Versión: una sola fuente

La versión de Forja se declara **una vez**: `[workspace.package] version` en el
`Cargo.toml` de la raíz. Nadie la copia a otro archivo.

| Consumidor | Cómo la lee |
|---|---|
| Crates de este repo | `version.workspace = true` en su `Cargo.toml` (heredan) |
| Código Rust | `env!("CARGO_PKG_VERSION")` |
| Scripts y workflows | `bash scripts/version.sh` (`--tag` para `vX.Y.Z`) |
| Instalador .NET | `dotnet build -p:Version=$(bash scripts/version.sh)` (lo hace `cd.yml`) |
| Instaladores WiX | `-d Version=$(bash scripts/version.sh)` (lo hace `cd.yml`) |

Un bump es `scripts/bump-version.sh 0.12.0`: escribe esa línea y regenera
`Cargo.lock`. Toca **dos archivos**, no treinta. `scripts/bump-version.ps1` es
sólo un envoltorio del script en bash (antes era una copia paralela y se
desincronizaba).

Con `--submodulos` el script también bumpea los crates de los submódulos
(`library/*`, `compiler/forja-syntax|types`): escribe su `Cargo.toml` y, según
el modo git, commitea y pushea **cada repo antes** del commit del padre (si el
padre apunta a un commit que no está en el remoto, el CI clona y falla). Aborta
si un submódulo está en HEAD detached o con su `Cargo.toml` sucio.

`scripts/bump-version.sh --check` corre en `ci.yml` y falla si alguien vuelve a
hardcodear la versión: un crate de este repo declarándola, un `Cargo.toml`
exigiendo una `forja-*` que ya no resuelve (rompe el workspace), o un workflow
con `tag_name: v0.1.2`. Sin `--submodulos`, un bump se detiene *antes de
escribir nada* si un submódulo todavía exige la versión vieja (hoy: las cuatro
dependencias `forja-*` de `forja-gui-rt`).

### Runners: self-hosted primero

Los jobs de Linux y Windows piden el runner propio si hay uno **en línea** y
caen al de GitHub si no. GitHub no sabe hacer ese fallback solo (un job con
`runs-on: self-hosted` sin runner disponible queda en cola hasta el timeout),
así que cada workflow arranca con el job `elige-runner`, que consulta los
runners del repo y publica el `runs-on` que usan los demás jobs
([`scripts/elegir-runner.py`](scripts/elegir-runner.py)).

- Se usan las etiquetas que el propio runner reporta, así que no hay que
  hardcodear ninguna (y agregarle etiquetas propias no rompe nada).
- Runners registrados a nivel **organización**: la API del repo no los lista, así
  que se fuerzan con la variable de repositorio `RUNNER_LINUX` /
  `RUNNER_WINDOWS` (JSON con las etiquetas, p. ej.
  `["self-hosted","linux","x64"]`), o con `gh variable set`.
- Los jobs de macOS siguen en los runners hospedados.

### Regresión de rendimiento

El CI ejecuta una puerta de rendimiento (`.github/workflows/perf-regression.yml`)
que mide cargas deterministas del compilador/VM con
[`benches/perf_regresion.rs`](benches/perf_regresion.rs) y las compara contra una
línea base. Cada carga se **normaliza contra una calibración de CPU** (ratio), de
modo que la comparación sea robusta entre máquinas. Si alguna métrica empeora más
que su umbral (5%, salvo `compilar_fib` con 20% por el ruido del `HashMap` del
compilador), el PR **falla** con un reporte en el resumen del workflow.

Para ejecutarlo en local:

```bash
# Verificar (falla con exit 1 si hay regresión)
bash scripts/check-perf-regression.sh

# Regenerar la línea base versionada tras un cambio intencional
bash scripts/check-perf-regression.sh --update-baseline
```

La línea base versionada es [`benches/baseline.json`](benches/baseline.json); la
de CI se genera y cachea **en el propio runner** (`benches/baseline-ci.json`,
ignorada por git) para no comparar entre máquinas distintas.

## 9. Licencia y gobernanza

Forja se distribuye bajo **GPL-3.0-or-later**. Al enviar una contribución,
aceptas que se licencie bajo esos mismos términos. Consulta
[`GOVERNANCE.md`](GOVERNANCE.md) para el modelo de gobernanza y el uso de marca.

## 10. Código de conducta

Al participar, aceptas el [`CODE_OF_CONDUCT.md`](CODE_OF_CONDUCT.md).
