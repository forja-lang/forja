# forja-lang/homebrew-tap (scaffold local)

Estructura del tap de Homebrew de Forja, la que se publica en el repositorio
`forja-lang/homebrew-tap`.

`Formula/forja.rb` **es generado**: no se edita a mano.

| Cuándo | Comando |
|---|---|
| Después de publicar el release | `scripts/update-homebrew.sh` |

La versión no se copia a mano: `scripts/update-homebrew.sh` la lee de la
fuente única del repo (`[workspace.package] version`, ver
`scripts/version.sh`). Por eso `scripts/bump-version.sh` ya no regenera la
fórmula: el scaffold queda en la versión del último release generado hasta
que se vuelve a correr el script después de publicar, que es cuando además se
pueden rellenar los `sha256` reales (con placeholders `brew install` falla).

## Publicación

1. Generar un release firmado (`v<version>`) con `SHA256SUMS` y los tarballs
   `forja-<version>-{macos,linux}-{arm64,x64}.tar.gz`.
2. `scripts/update-homebrew.sh` → rellena los `sha256` reales.
3. Copiar `Formula/forja.rb` al tap `forja-lang/homebrew-tap` y hacer commit.
4. Probar en macOS Intel/ARM64 y Linux:

   ```bash
   brew tap forja-lang/tap
   brew install forja
   forja --version
   ```

## Layout del tarball

El `install` de la fórmula depende del paso "Empaquetar (Unix)" de
`.github/workflows/cd.yml`: un directorio `forja-<version>-<plataforma>/` con
`forja`, `forja-lsp`, `forja-dap`, `forja-rt`, `forja-rt-gui`, `stdlib/` y los
`.md`. Si ese empaquetado cambia, hay que actualizar
`scripts/update-homebrew.sh`, no la fórmula.
