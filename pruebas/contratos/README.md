# Contratos Forja

Suite de pruebas escritas en Forja. Cada archivo verifica resultados esperados con:

* `@test` + `asegurar(...)` (se ejecuta con `forja test`), o
* funciones `caso_*` con `requiere`/`asegura` y postcondiciones que comparan el
  resultado exacto (se ejecutan con `forja ejecutar`).

`07_contrato_debe_fallar.fa` es el caso negativo: la puerta exige que falle.

La puerta de release se ejecuta con:

```bash
bash scripts/probar-contratos.sh
```
