#!/usr/bin/env bash
# scripts/probar-http.sh — prueba de punta a punta del stack HTTP de la stdlib.
#
# Levanta `std/servidor_web` en un puerto libre, espera a que anuncie que está
# escuchando y lo consulta con `std/cliente_http` (GET, parámetros de ruta,
# 404 y POST). Falla si alguna respuesta no coincide. También verifica
# keep-alive y que cada pedido lleve su `X-Request-Id` (en la respuesta y en
# el log).
#
# Uso:
#   bash scripts/probar-http.sh
#   FORJA=/ruta/al/binario bash scripts/probar-http.sh   # reusar un binario
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

FORJA="${FORJA:-}"
if [ -z "$FORJA" ]; then
    echo "▶ compilando forja-cli…"
    cargo build -q -p forja-cli --bin forja || exit 1
    FORJA="target/debug/forja"
fi

PUERTO=$(( 18800 + ($$ % 500) ))
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"; [ -n "${SERVIDOR_PID:-}" ] && kill "$SERVIDOR_PID" 2>/dev/null' EXIT

mkdir -p "$TMP/estaticos"
cat > "$TMP/estaticos/index.html" <<'EOF'
<h1>hola estático</h1>
EOF
cat > "$TMP/estaticos/app.css" <<'EOF'
body { color: red }
EOF

cat > "$TMP/servidor.fa" <<EOF
importar "std/servidor_web"
importar "std/plantillas"

funcion main() {
    variable s = nuevo ServidorWeb($PUERTO)
    servidor_web.servir_estaticos(s, "/publico", "ESTATICOS_PLACEHOLDER")
    servidor_web.habilitar_salud(s)
    servidor_web.habilitar_seguridad(s, falso)
    servidor_web.fijar_max_cuerpo(s, 2048)
    servidor_web.registrar_obtener(s, "/texto", func(peticion, respuesta) {
        retornar servidor_web.texto_plano(respuesta, "hola")
    })
    servidor_web.registrar_obtener(s, "/json", func(peticion, respuesta) {
        variable r = servidor_web.texto_plano(respuesta, "{\"ok\":true}")
        r.cabeceras["Content-Type"] = "application/json"
        retornar r
    })
    servidor_web.registrar_obtener(s, "/cookies", func(peticion, respuesta) {
        variable r = servidor_web.texto_plano(respuesta, "ok")
        servidor_web.agregar_cabecera(r, "Set-Cookie", "a=1; Path=/")
        servidor_web.agregar_cabecera(r, "Set-Cookie", "b=2; Path=/")
        retornar r
    })
    servidor_web.registrar_obtener(s, "/param/:id", func(peticion, respuesta) {
        retornar servidor_web.texto_plano(respuesta, peticion.params_ruta["id"])
    })
    servidor_web.registrar_obtener(s, "/pagina", func(peticion, respuesta) {
        variable pagina = plantillas.interpolar(
            "<h1>{{t}}</h1><ul>{% para x en xs %}<li>{{x}}</li>{% fin %}</ul>",
            {"t": peticion.parametros["t"], "xs": ["uno", "dos"]}
        )
        retornar servidor_web.html(respuesta, pagina)
    })
    servidor_web.enviar(s, "/eco", func(peticion, respuesta) {
        retornar servidor_web.texto_plano(respuesta, "eco:" + peticion.cuerpo)
    })
    servidor_web.enviar(s, "/subir", func(peticion, respuesta) {
        variable f = peticion.archivos["archivo"]
        variable nom = "sin-archivo"
        variable cont = ""
        variable tip = ""
        si (f != nulo) {
            nom = f["nombre"]
            cont = f["contenido"]
            tip = f["tipo"]
        }
        retornar servidor_web.texto_plano(respuesta, "campo=" + peticion.parametros["nombre"] + "|" + nom + "|" + cont + "|" + tip)
    })
    servidor_web.iniciar(s)
}
main()
EOF

cat > "$TMP/cliente.fa" <<'EOF'
importar "std/cliente_http"
importar "std/tests/arnes"

variable base = "http://127.0.0.1:" + a_texto(PUERTO_PLACEHOLDER)

variable r1 = cliente_http.obtener_recurso(base + "/texto")
comprobar_igual("GET /texto: código", r1.codigo, 200)
comprobar_texto("GET /texto: cuerpo", r1.cuerpo, "hola")

variable r2 = cliente_http.obtener_recurso(base + "/param/42")
comprobar_texto("GET /param/:id: captura el parámetro", r2.cuerpo, "42")

variable r3 = cliente_http.obtener_recurso(base + "/json")
comprobar("GET /json: cuerpo", contiene(r3.cuerpo, "\"ok\""))
comprobar("GET /json: Content-Type", contiene(a_texto(r3.cabeceras), "json") || contiene(a_texto(r3.cabeceras), "JSON"))

variable r4 = cliente_http.obtener_recurso(base + "/no-existe")
comprobar_igual("GET inexistente: 404", r4.codigo, 404)

variable r5 = cliente_http.enviar(base + "/eco", "abc=1")
comprobar_igual("POST /eco: código", r5.codigo, 200)
comprobar("POST /eco: el cuerpo viaja", contiene(r5.cuerpo, "abc=1"))

resumen()
EOF

# El path del directorio va DENTRO del .fa, así que en Windows/mingw hay que
# pasarlo en formato nativo (la conversión automática de argumentos no aplica).
EST_DIR="$TMP/estaticos"
if command -v cygpath >/dev/null 2>&1; then
    EST_DIR="$(cygpath -m "$EST_DIR")"
fi
sed -i "s#ESTATICOS_PLACEHOLDER#$EST_DIR#" "$TMP/servidor.fa"
sed -i "s/PUERTO_PLACEHOLDER/$PUERTO/" "$TMP/cliente.fa"

echo "▶ arrancando servidor en 127.0.0.1:$PUERTO"
"$FORJA" run "$TMP/servidor.fa" > "$TMP/servidor.log" 2>&1 &
SERVIDOR_PID=$!

# Esperar a que anuncie que escucha (máximo 20 s).
for _ in $(seq 1 200); do
    if grep -q "iniciado en http" "$TMP/servidor.log" 2>/dev/null; then
        break
    fi
    if ! kill -0 "$SERVIDOR_PID" 2>/dev/null; then
        echo "❌ el servidor terminó antes de escuchar:"
        sed 's/^/   /' "$TMP/servidor.log"
        exit 1
    fi
    sleep 0.1
done

if ! grep -q "iniciado en http" "$TMP/servidor.log" 2>/dev/null; then
    echo "❌ el servidor no llegó a escuchar en 20 s:"
    sed 's/^/   /' "$TMP/servidor.log"
    exit 1
fi

echo "▶ consultando con std/cliente_http"
salida="$("$FORJA" run "$TMP/cliente.fa" 2>&1)"
estado=$?

if [ $estado -ne 0 ]; then
    echo "❌ el cliente falló (exit $estado)"
    echo "$salida" | sed 's/^/   /'
    echo "--- log del servidor:"
    tail -n 20 "$TMP/servidor.log" | sed 's/^/   /'
    exit 1
fi

echo "$salida" | sed 's/^/   /'

# ─── Keep-alive ────────────────────────────────────────────────────
# Dos requests en la misma invocación de curl: la segunda debe reutilizar la
# conexión (`num_connects` = 0). Se saltea si no hay curl.
if comando_curl="$(command -v curl)" && [ -n "$comando_curl" ]; then
    echo "▶ keep-alive con curl"
    conexiones="$(curl -s -o /dev/null -o /dev/null -w '%{num_connects}\n' \
        "http://127.0.0.1:$PUERTO/texto" "http://127.0.0.1:$PUERTO/texto" 2>/dev/null | tr -d '\r')"
    segunda="$(echo "$conexiones" | sed -n 2p)"
    if [ "$segunda" != "0" ]; then
        echo "❌ keep-alive: la segunda request abrió otra conexión (num_connects=$segunda)"
        echo "   salida de curl: $(echo "$conexiones" | tr '\n' ' ')"
        exit 1
    fi
    echo "   segunda request reutilizó la conexión"

    # ─── Request-id ───────────────────────────────────────────────
    # Dos pedidos en la misma invocación de curl (una sola conexión): el id
    # tiene que ser distinto porque es por pedido, no por conexión, y el mismo
    # id tiene que aparecer en el log del pedido.
    ids="$(curl -s -D - -o /dev/null "http://127.0.0.1:$PUERTO/texto" "http://127.0.0.1:$PUERTO/texto" \
        | tr -d '\r' | awk -F': ' 'tolower($1) == "x-request-id" { print $2 }')"
    if [ "$(echo "$ids" | grep -c .)" != "2" ]; then
        echo "❌ request-id: faltan cabeceras X-Request-Id ($(echo "$ids" | tr '\n' ' '))"
        exit 1
    fi
    id1="$(echo "$ids" | sed -n 1p)"
    id2="$(echo "$ids" | sed -n 2p)"
    if [ "$id1" = "$id2" ]; then
        echo "❌ request-id: dos pedidos compartieron id ($id1)"
        exit 1
    fi
    if ! grep -q " id=$id2" "$TMP/servidor.log"; then
        echo "❌ request-id: el log del pedido no incluye id=$id2"
        tail -n 5 "$TMP/servidor.log" | sed 's/^/   /'
        exit 1
    fi
    echo "   request-id: $id1 y $id2 (uno por pedido, en cabecera y log)"

    # ─── POST acentuado en keep-alive ─────────────────────────────
    # `Content-Length` cuenta BYTES, pero los índices del parser contaban
    # caracteres: con un cuerpo acentuado el primer pedido no se completaba
    # (esperaba el timeout de 10 s) y el segundo llegaba cortado.
    cuerpo_acentuado='{"n":"ñ"}'
    t_inicio_post=$(date +%s)
    salida_post="$(curl -s --max-time 20 -D - --data-binary "$cuerpo_acentuado" \
        -H 'Content-Type: application/json' \
        "http://127.0.0.1:$PUERTO/eco" "http://127.0.0.1:$PUERTO/eco" | tr -d '\r')"
    estado_post=$?
    t_post=$(( $(date +%s) - t_inicio_post ))
    if [ $estado_post -ne 0 ]; then
        echo "❌ POST acentuado en keep-alive: curl falló (exit $estado_post)"
        echo "$salida_post" | sed 's/^/   /'
        exit 1
    fi
    if [ "$t_post" -gt 5 ]; then
        echo "❌ POST acentuado: tardó ${t_post}s; el cuerpo no se reconoció y esperó el timeout de 10 s"
        exit 1
    fi
    # El segundo status puede quedar pegado al cuerpo anterior (el cuerpo no
    # lleva salto de línea final), así que se cuentan ocurrencias, no líneas.
    ok_post="$(echo "$salida_post" | grep -oF 'HTTP/1.1 200' | wc -l | tr -d ' ')"
    if [ "$ok_post" != "2" ]; then
        echo "❌ POST acentuado: se esperaban dos 200 en la misma conexión ($ok_post de 2)"
        echo "$salida_post" | sed 's/^/   /'
        exit 1
    fi
    ecos="$(echo "$salida_post" | grep -oF "eco:$cuerpo_acentuado" | wc -l | tr -d ' ')"
    if [ "$ecos" != "2" ]; then
        echo "❌ POST acentuado: el cuerpo no volvió entero las dos veces ($ecos de 2)"
        echo "$salida_post" | sed 's/^/   /'
        exit 1
    fi
    ids_post="$(echo "$salida_post" | awk -F': ' 'tolower($1) == "x-request-id" { print $2 }')"
    id_post1="$(echo "$ids_post" | sed -n 1p)"
    id_post2="$(echo "$ids_post" | sed -n 2p)"
    if [ "$(echo "$ids_post" | grep -c .)" != "2" ] || [ "$id_post1" = "$id_post2" ]; then
        echo "❌ POST acentuado: X-Request-Id repetido o faltante ($(echo "$ids_post" | tr '\n' ' '))"
        exit 1
    fi
    echo "   POST acentuado: dos 200 en la misma conexión, ids $id_post1 y $id_post2"

    # ─── multipart/form-data ──────────────────────────────────────
    printf 'contenido archivo' > "$TMP/subida.txt"
    SUBIDA_CURL="$TMP/subida.txt"
    if command -v cygpath >/dev/null 2>&1; then
        SUBIDA_CURL="$(cygpath -m "$SUBIDA_CURL")"
    fi
    salida_up="$(curl -s --max-time 10 -F 'nombre=Ana' -F "archivo=@$SUBIDA_CURL;filename=prueba.txt;type=text/plain" "http://127.0.0.1:$PUERTO/subir")"
    if [ "$salida_up" != "campo=Ana|prueba.txt|contenido archivo|text/plain" ]; then
        echo "❌ multipart: respuesta inesperada: '$salida_up'"
        exit 1
    fi
    echo "   multipart: campo y archivo (nombre/contenido/tipo) OK"

    cabecera_conexion="$(curl -s -D - -o /dev/null "http://127.0.0.1:$PUERTO/texto" | tr -d '\r' | grep -i '^connection:' | head -n 1 || true)"
    if ! echo "$cabecera_conexion" | grep -qi 'keep-alive'; then
        echo "❌ keep-alive: la respuesta HTTP/1.1 no anuncia keep-alive ($cabecera_conexion)"
        exit 1
    fi
    echo "   respuesta anuncia: $cabecera_conexion"

    # 405: la ruta existe pero con otro método, y la respuesta dice cuáles.
    codigo_405="$(curl -s -o /dev/null -w '%{http_code}' -X DELETE "http://127.0.0.1:$PUERTO/texto")"
    if [ "$codigo_405" != "405" ]; then
        echo "❌ 405: DELETE /texto devolvió $codigo_405 (se esperaba 405)"
        exit 1
    fi
    allow="$(curl -s -D - -o /dev/null -X DELETE "http://127.0.0.1:$PUERTO/texto" | tr -d '\r' | grep -i '^allow:' | head -n 1)"
    if ! echo "$allow" | grep -qi 'GET'; then
        echo "❌ 405: la respuesta no anuncia Allow con GET ($allow)"
        exit 1
    fi
    echo "   405 con: $allow"

    # ─── Cabeceras repetidas (varias Set-Cookie) ─────────────────
    cab_ck="$(curl -s -D - -o /dev/null "http://127.0.0.1:$PUERTO/cookies" | tr -d '\r' | grep -i '^set-cookie:' || true)"
    n_ck="$(echo "$cab_ck" | grep -c 'Set-Cookie:' || true)"
    if [ "$n_ck" != "2" ] || ! echo "$cab_ck" | grep -q 'a=1; Path=/' || ! echo "$cab_ck" | grep -q 'b=2; Path=/'; then
        echo "❌ cabeceras repetidas: se esperaban dos Set-Cookie ($n_ck): $cab_ck"
        exit 1
    fi
    echo "   cabeceras repetidas: dos Set-Cookie OK"

    # ─── Estáticos ────────────────────────────────────────────────
    cuerpo_est="$(curl -s "http://127.0.0.1:$PUERTO/publico/")"
    if ! echo "$cuerpo_est" | grep -q 'hola estático'; then
        echo "❌ estáticos: /publico/ no devolvió index.html ($cuerpo_est)"
        exit 1
    fi
    etag="$(curl -s -D - -o /dev/null "http://127.0.0.1:$PUERTO/publico/app.css" | tr -d '\r' | grep -i '^etag:' | cut -d' ' -f2-)"
    if [ -z "$etag" ]; then
        echo "❌ estáticos: la respuesta no trae ETag"
        exit 1
    fi
    codigo_304="$(curl -s -o /dev/null -w '%{http_code}' -H "If-None-Match: $etag" "http://127.0.0.1:$PUERTO/publico/app.css")"
    if [ "$codigo_304" != "304" ]; then
        echo "❌ estáticos: If-None-Match devolvió $codigo_304 (se esperaba 304)"
        exit 1
    fi
    mime_css="$(curl -s -D - -o /dev/null "http://127.0.0.1:$PUERTO/publico/app.css" | tr -d '\r' | grep -i '^content-type:' | head -n 1)"
    if ! echo "$mime_css" | grep -qi 'text/css'; then
        echo "❌ estáticos: Content-Type incorrecto ($mime_css)"
        exit 1
    fi
    codigo_traversal="$(curl --path-as-is -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:$PUERTO/publico/../servidor.fa")"
    if [ "$codigo_traversal" != "403" ]; then
        echo "❌ estáticos: traversal devolvió $codigo_traversal (se esperaba 403)"
        exit 1
    fi
    largo_head="$(curl -sI "http://127.0.0.1:$PUERTO/publico/app.css" | tr -d '\r' | grep -i '^content-length:' | cut -d' ' -f2-)"
    largo_real="$(wc -c < "$TMP/estaticos/app.css" | tr -d ' ')"
    if [ "$largo_head" != "$largo_real" ]; then
        echo "❌ estáticos: HEAD devolvió Content-Length=$largo_head (se esperaba $largo_real)"
        exit 1
    fi
    echo "   estáticos: 200/ETag/304/403/HEAD OK"

    # ─── Estáticos binarios (PNG): bytes exactos, MIME y Range ────
    printf '\211PNG\r\n\032\n\000\001\002\377' > "$TMP/estaticos/logo.png"
    codigo_png="$(curl -s -o "$TMP/logo.out" -w '%{http_code}' "http://127.0.0.1:$PUERTO/publico/logo.png")"
    if [ "$codigo_png" != "200" ] || ! cmp -s "$TMP/estaticos/logo.png" "$TMP/logo.out"; then
        echo "❌ estáticos binarios: PNG 200/bytes ($codigo_png)"
        exit 1
    fi
    mime_png="$(curl -s -D - -o /dev/null "http://127.0.0.1:$PUERTO/publico/logo.png" | tr -d '\r' | grep -i '^content-type:' | head -n 1)"
    if ! echo "$mime_png" | grep -qi 'image/png'; then
        echo "❌ estáticos binarios: Content-Type ($mime_png)"
        exit 1
    fi
    acepta_png="$(curl -s -D - -o /dev/null "http://127.0.0.1:$PUERTO/publico/logo.png" | tr -d '\r' | grep -i '^accept-ranges:' | cut -d' ' -f2-)"
    if [ "$acepta_png" != "bytes" ]; then
        echo "❌ estáticos binarios: falta Accept-Ranges: bytes ($acepta_png)"
        exit 1
    fi
    largo_png="$(wc -c < "$TMP/estaticos/logo.png" | tr -d ' ')"
    largo_png_head="$(curl -sI "http://127.0.0.1:$PUERTO/publico/logo.png" | tr -d '\r' | grep -i '^content-length:' | cut -d' ' -f2-)"
    if [ "$largo_png_head" != "$largo_png" ]; then
        echo "❌ estáticos binarios: HEAD Content-Length=$largo_png_head (esperado $largo_png)"
        exit 1
    fi
    codigo_png_rango="$(curl -s -o "$TMP/logo_rango.out" -w '%{http_code}' -H 'Range: bytes=1-3' "http://127.0.0.1:$PUERTO/publico/logo.png")"
    if [ "$codigo_png_rango" != "206" ] || [ "$(wc -c < "$TMP/logo_rango.out" | tr -d ' ')" != "3" ]; then
        echo "❌ estáticos binarios: Range bytes=1-3 ($codigo_png_rango)"
        exit 1
    fi
    echo "   estáticos binarios: PNG bytes exactos, MIME image/png, Range 206 OK"

    # ─── Range (206 / 416) ────────────────────────────────────────
    printf '0123456789' > "$TMP/estaticos/rango.txt"
    acepta_rangos="$(curl -s -D - -o /dev/null "http://127.0.0.1:$PUERTO/publico/rango.txt" | tr -d '\r' | grep -i '^accept-ranges:' | cut -d' ' -f2-)"
    if [ "$acepta_rangos" != "bytes" ]; then
        echo "❌ Range: falta Accept-Ranges: bytes ($acepta_rangos)"
        exit 1
    fi
    codigo_rango="$(curl -s -o "$TMP/rango.out" -w '%{http_code}' -H 'Range: bytes=2-5' "http://127.0.0.1:$PUERTO/publico/rango.txt")"
    if [ "$codigo_rango" != "206" ] || [ "$(cat "$TMP/rango.out")" != "2345" ]; then
        echo "❌ Range bytes=2-5: código $codigo_rango, cuerpo '$(cat "$TMP/rango.out")'"
        exit 1
    fi
    crango="$(curl -s -D - -o /dev/null -H 'Range: bytes=2-5' "http://127.0.0.1:$PUERTO/publico/rango.txt" | tr -d '\r' | grep -i '^content-range:' | cut -d' ' -f2-)"
    if [ "$crango" != "bytes 2-5/10" ]; then
        echo "❌ Range bytes=2-5: Content-Range='$crango' (se esperaba 'bytes 2-5/10')"
        exit 1
    fi
    codigo_sufijo="$(curl -s -o "$TMP/rango.out" -w '%{http_code}' -H 'Range: bytes=-3' "http://127.0.0.1:$PUERTO/publico/rango.txt")"
    if [ "$codigo_sufijo" != "206" ] || [ "$(cat "$TMP/rango.out")" != "789" ]; then
        echo "❌ Range bytes=-3: código $codigo_sufijo, cuerpo '$(cat "$TMP/rango.out")'"
        exit 1
    fi
    codigo_rango_inv="$(curl -s -o /dev/null -w '%{http_code}' -H 'Range: bytes=50-60' "http://127.0.0.1:$PUERTO/publico/rango.txt")"
    if [ "$codigo_rango_inv" != "416" ]; then
        echo "❌ Range inválido: código $codigo_rango_inv (se esperaba 416)"
        exit 1
    fi
    echo "   Range: 206/Content-Range/Accept-Ranges/416 OK"

    # ─── gzip (Content-Encoding + respuesta binaria) ───────────────
    enc_gzip="$(curl -s -D - -o "$TMP/gz.bin" -H 'Accept-Encoding: gzip' "http://127.0.0.1:$PUERTO/publico/rango.txt" | tr -d '\r' | grep -i '^content-encoding:' | cut -d' ' -f2-)"
    if [ "$enc_gzip" != "gzip" ]; then
        echo "❌ gzip: falta Content-Encoding: gzip ($enc_gzip)"
        exit 1
    fi
    cuerpo_gz="$(curl -s --compressed -H 'Accept-Encoding: gzip' "http://127.0.0.1:$PUERTO/publico/rango.txt")"
    if [ "$cuerpo_gz" != "0123456789" ]; then
        echo "❌ gzip: curl --compressed devolvió '$cuerpo_gz'"
        exit 1
    fi
    cabecera_gz_len="$(curl -s -D - -o /dev/null -H 'Accept-Encoding: gzip' "http://127.0.0.1:$PUERTO/publico/rango.txt" | tr -d '\r' | grep -i '^content-length:' | cut -d' ' -f2-)"
    if [ "$cabecera_gz_len" = "$largo_real" ]; then
        echo "❌ gzip: Content-Length ($cabecera_gz_len) es el original, no el comprimido"
        exit 1
    fi
    echo "   gzip: Content-Encoding, descompresión y Content-Length OK"

    # ─── Salud y métricas ────────────────────────────────────────
    salud="$(curl -s "http://127.0.0.1:$PUERTO/salud")"
    if ! echo "$salud" | grep -q '"estado":"ok"'; then
        echo "❌ /salud no devolvió estado ok ($salud)"
        exit 1
    fi
    metricas="$(curl -s "http://127.0.0.1:$PUERTO/metricas")"
    if ! echo "$metricas" | grep -q '"200"'; then
        echo "❌ /metricas no cuenta los 200 ($metricas)"
        exit 1
    fi
    version="$(curl -s "http://127.0.0.1:$PUERTO/version")"
    if ! echo "$version" | grep -q '"version":"' || ! echo "$version" | grep -q 'Forja-Web/1.0'; then
        echo "❌ /version no devolvió versión/servidor ($version)"
        exit 1
    fi
    if ! grep -q ' ms, #' "$TMP/servidor.log"; then
        echo "❌ el log por request no incluye latencia en ms"
        tail -n 5 "$TMP/servidor.log" | sed 's/^/   /'
        exit 1
    fi
    echo "   salud: $salud"
    echo "   métricas: $metricas"
    echo "   versión: $version"

    # ─── Cabeceras de seguridad ─────────────────────────────────
    seguridad="$(curl -s -D - -o /dev/null "http://127.0.0.1:$PUERTO/texto" | tr -d '\r')"
    if ! echo "$seguridad" | grep -qi '^x-content-type-options: nosniff'; then
        echo "❌ faltan cabeceras de seguridad en la respuesta"
        echo "$seguridad" | sed 's/^/   /'
        exit 1
    fi
    if ! echo "$seguridad" | grep -qi '^content-security-policy:'; then
        echo "❌ falta Content-Security-Policy"
        exit 1
    fi
    echo "   seguridad: nosniff + CSP"

    # ─── Límite de cuerpo: 413 en vez de cerrar en silencio ────
    grande="$(head -c 5000 /dev/zero | tr '\0' 'a')"
    codigo_413="$(curl -s -o /dev/null -w '%{http_code}' -X POST --data-binary "$grande" "http://127.0.0.1:$PUERTO/eco")"
    if [ "$codigo_413" != "413" ]; then
        echo "❌ cuerpo de 5000 bytes con límite 2048 devolvió $codigo_413 (se esperaba 413)"
        exit 1
    fi
    echo "   413 cuando el cuerpo supera el límite"

    # ─── Plantillas / SSR ───────────────────────────────────────
    pagina="$(curl -s "http://127.0.0.1:$PUERTO/pagina?t=%3Cscript%3Ealert(1)%3C/script%3E")"
    if ! echo "$pagina" | grep -q '&lt;script&gt;'; then
        echo "❌ la plantilla no escapó el HTML del parámetro ($pagina)"
        exit 1
    fi
    if echo "$pagina" | grep -q '<script>'; then
        echo "❌ XSS: el parámetro salió sin escapar"
        exit 1
    fi
    if ! echo "$pagina" | grep -q '<li>uno</li><li>dos</li>'; then
        echo "❌ la plantilla no recorrió la lista ($pagina)"
        exit 1
    fi
    echo "   plantillas: HTML escapado (sin XSS) y bucle {% para %} OK"
else
    echo "· sin curl: se saltea la prueba de keep-alive"
fi

echo "✅ stack HTTP de punta a punta OK"
