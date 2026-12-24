/* HTTP/2 + HPACK para la ruta nativa (`_h2_*` / `_hpack_*`).
 * Portado de `compiler/forja-native/src/native_h2_core.rs` (RFC 7540/7541).
 * Se concatena despues de `runtime.c`: usa sus sockets, su texto y forja_error. */

static const char *const H2_ESTATICA_NOMBRE[61] = {
    ":authority",
    ":method",
    ":method",
    ":path",
    ":path",
    ":scheme",
    ":scheme",
    ":status",
    ":status",
    ":status",
    ":status",
    ":status",
    ":status",
    ":status",
    "accept-charset",
    "accept-encoding",
    "accept-language",
    "accept-ranges",
    "accept",
    "access-control-allow-origin",
    "age",
    "allow",
    "authorization",
    "cache-control",
    "content-disposition",
    "content-encoding",
    "content-language",
    "content-length",
    "content-location",
    "content-range",
    "content-type",
    "cookie",
    "date",
    "etag",
    "expect",
    "expires",
    "from",
    "host",
    "if-match",
    "if-modified-since",
    "if-none-match",
    "if-range",
    "if-unmodified-since",
    "last-modified",
    "link",
    "location",
    "max-forwards",
    "proxy-authenticate",
    "proxy-authorization",
    "range",
    "referer",
    "refresh",
    "retry-after",
    "server",
    "set-cookie",
    "strict-transport-security",
    "transfer-encoding",
    "user-agent",
    "vary",
    "via",
    "www-authenticate",
};
static const char *const H2_ESTATICA_VALOR[61] = {
    "",
    "GET",
    "POST",
    "/",
    "/index.html",
    "http",
    "https",
    "200",
    "204",
    "206",
    "304",
    "400",
    "404",
    "500",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
    "",
};
#define H2_ESTATICA_LARGO 61

static const uint32_t H2_HUFF_CODIGO[257] = {
    0x1ff8u, 0x7fffd8u, 0xfffffe2u, 0xfffffe3u, 0xfffffe4u, 0xfffffe5u, 0xfffffe6u, 0xfffffe7u,
    0xfffffe8u, 0xffffeau, 0x3ffffffcu, 0xfffffe9u, 0xfffffeau, 0x3ffffffdu, 0xfffffebu, 0xfffffecu,
    0xfffffedu, 0xfffffeeu, 0xfffffefu, 0xffffff0u, 0xffffff1u, 0xffffff2u, 0x3ffffffeu, 0xffffff3u,
    0xffffff4u, 0xffffff5u, 0xffffff6u, 0xffffff7u, 0xffffff8u, 0xffffff9u, 0xffffffau, 0xffffffbu,
    0x14u, 0x3f8u, 0x3f9u, 0xffau, 0x1ff9u, 0x15u, 0xf8u, 0x7fau,
    0x3fau, 0x3fbu, 0xf9u, 0x7fbu, 0xfau, 0x16u, 0x17u, 0x18u,
    0x0u, 0x1u, 0x2u, 0x19u, 0x1au, 0x1bu, 0x1cu, 0x1du,
    0x1eu, 0x1fu, 0x5cu, 0xfbu, 0x7ffcu, 0x20u, 0xffbu, 0x3fcu,
    0x1ffau, 0x21u, 0x5du, 0x5eu, 0x5fu, 0x60u, 0x61u, 0x62u,
    0x63u, 0x64u, 0x65u, 0x66u, 0x67u, 0x68u, 0x69u, 0x6au,
    0x6bu, 0x6cu, 0x6du, 0x6eu, 0x6fu, 0x70u, 0x71u, 0x72u,
    0xfcu, 0x73u, 0xfdu, 0x1ffbu, 0x7fff0u, 0x1ffcu, 0x3ffcu, 0x22u,
    0x7ffdu, 0x3u, 0x23u, 0x4u, 0x24u, 0x5u, 0x25u, 0x26u,
    0x27u, 0x6u, 0x74u, 0x75u, 0x28u, 0x29u, 0x2au, 0x7u,
    0x2bu, 0x76u, 0x2cu, 0x8u, 0x9u, 0x2du, 0x77u, 0x78u,
    0x79u, 0x7au, 0x7bu, 0x7ffeu, 0x7fcu, 0x3ffdu, 0x1ffdu, 0xffffffcu,
    0xfffe6u, 0x3fffd2u, 0xfffe7u, 0xfffe8u, 0x3fffd3u, 0x3fffd4u, 0x3fffd5u, 0x7fffd9u,
    0x3fffd6u, 0x7fffdau, 0x7fffdbu, 0x7fffdcu, 0x7fffddu, 0x7fffdeu, 0xffffebu, 0x7fffdfu,
    0xffffecu, 0xffffedu, 0x3fffd7u, 0x7fffe0u, 0xffffeeu, 0x7fffe1u, 0x7fffe2u, 0x7fffe3u,
    0x7fffe4u, 0x1fffdcu, 0x3fffd8u, 0x7fffe5u, 0x3fffd9u, 0x7fffe6u, 0x7fffe7u, 0xffffefu,
    0x3fffdau, 0x1fffddu, 0xfffe9u, 0x3fffdbu, 0x3fffdcu, 0x7fffe8u, 0x7fffe9u, 0x1fffdeu,
    0x7fffeau, 0x3fffddu, 0x3fffdeu, 0xfffff0u, 0x1fffdfu, 0x3fffdfu, 0x7fffebu, 0x7fffecu,
    0x1fffe0u, 0x1fffe1u, 0x3fffe0u, 0x1fffe2u, 0x7fffedu, 0x3fffe1u, 0x7fffeeu, 0x7fffefu,
    0xfffeau, 0x3fffe2u, 0x3fffe3u, 0x3fffe4u, 0x7ffff0u, 0x3fffe5u, 0x3fffe6u, 0x7ffff1u,
    0x3ffffe0u, 0x3ffffe1u, 0xfffebu, 0x7fff1u, 0x3fffe7u, 0x7ffff2u, 0x3fffe8u, 0x1ffffecu,
    0x3ffffe2u, 0x3ffffe3u, 0x3ffffe4u, 0x7ffffdeu, 0x7ffffdfu, 0x3ffffe5u, 0xfffff1u, 0x1ffffedu,
    0x7fff2u, 0x1fffe3u, 0x3ffffe6u, 0x7ffffe0u, 0x7ffffe1u, 0x3ffffe7u, 0x7ffffe2u, 0xfffff2u,
    0x1fffe4u, 0x1fffe5u, 0x3ffffe8u, 0x3ffffe9u, 0xffffffdu, 0x7ffffe3u, 0x7ffffe4u, 0x7ffffe5u,
    0xfffecu, 0xfffff3u, 0xfffedu, 0x1fffe6u, 0x3fffe9u, 0x1fffe7u, 0x1fffe8u, 0x7ffff3u,
    0x3fffeau, 0x3fffebu, 0x1ffffeeu, 0x1ffffefu, 0xfffff4u, 0xfffff5u, 0x3ffffeau, 0x7ffff4u,
    0x3ffffebu, 0x7ffffe6u, 0x3ffffecu, 0x3ffffedu, 0x7ffffe7u, 0x7ffffe8u, 0x7ffffe9u, 0x7ffffeau,
    0x7ffffebu, 0xffffffeu, 0x7ffffecu, 0x7ffffedu, 0x7ffffeeu, 0x7ffffefu, 0x7fffff0u, 0x3ffffeeu,
    0x3fffffffu,
};
#define H2_HUFF_LARGO_N 257
static const unsigned char H2_HUFF_LARGO[257] = {
    13, 23, 28, 28, 28, 28, 28, 28, 28, 24, 30, 28, 28, 30, 28, 28,
    28, 28, 28, 28, 28, 28, 30, 28, 28, 28, 28, 28, 28, 28, 28, 28,
    6, 10, 10, 12, 13, 6, 8, 11, 10, 10, 8, 11, 8, 6, 6, 6,
    5, 5, 5, 6, 6, 6, 6, 6, 6, 6, 7, 8, 15, 6, 12, 10,
    13, 6, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7,
    7, 7, 7, 7, 7, 7, 7, 7, 8, 7, 8, 13, 19, 13, 14, 6,
    15, 5, 6, 5, 6, 5, 6, 6, 6, 5, 7, 7, 6, 6, 6, 5,
    6, 7, 6, 5, 5, 6, 7, 7, 7, 7, 7, 15, 11, 14, 13, 28,
    20, 22, 20, 20, 22, 22, 22, 23, 22, 23, 23, 23, 23, 23, 24, 23,
    24, 24, 22, 23, 24, 23, 23, 23, 23, 21, 22, 23, 22, 23, 23, 24,
    22, 21, 20, 22, 22, 23, 23, 21, 23, 22, 22, 24, 21, 22, 23, 23,
    21, 21, 22, 21, 23, 22, 23, 23, 20, 22, 22, 22, 23, 22, 22, 23,
    26, 26, 20, 19, 22, 23, 22, 25, 26, 26, 26, 27, 27, 26, 24, 25,
    19, 21, 26, 27, 27, 26, 27, 24, 21, 21, 26, 26, 28, 27, 27, 27,
    20, 24, 20, 21, 22, 21, 21, 23, 22, 22, 25, 25, 24, 24, 26, 23,
    26, 27, 26, 26, 27, 27, 27, 27, 27, 28, 27, 27, 27, 27, 27, 26,
    30,
};


typedef struct {
    uint8_t *d;
    size_t n, cap;
} H2Buf;

static void h2_buf_reservar(H2Buf *b, size_t extra) {
    if (b->n + extra <= b->cap) return;
    size_t cap = b->cap ? b->cap : 64;
    while (cap < b->n + extra) cap *= 2;
    uint8_t *d = (uint8_t *)realloc(b->d, cap);
    if (!d) forja_error("h2: sin memoria");
    b->d = d;
    b->cap = cap;
}

static void h2_buf_bytes(H2Buf *b, const void *p, size_t n) {
    if (!n) return;
    h2_buf_reservar(b, n);
    memcpy(b->d + b->n, p, n);
    b->n += n;
}

static void h2_buf_byte(H2Buf *b, uint8_t v) { h2_buf_bytes(b, &v, 1); }

static char *h2_strdup(const char *s) {
    size_t n = strlen(s ? s : "") + 1;
    char *r = (char *)malloc(n);
    if (!r) forja_error("h2: sin memoria");
    memcpy(r, s ? s : "", n);
    return r;
}

/* ── base64 binario (el de runtime.c es para C-strings) ─────────────── */
static char *h2_b64_codificar_alloc(const uint8_t *in, size_t n) {
    size_t cap = ((n + 2) / 3) * 4;
    char *r = forja_texto_alloc((int64_t)cap + 1);
    char *o = r;
    size_t i = 0;
    while (i + 3 <= n) {
        unsigned v = ((unsigned)in[i] << 16) | ((unsigned)in[i + 1] << 8) | in[i + 2];
        *o++ = FORJA_B64[(v >> 18) & 63];
        *o++ = FORJA_B64[(v >> 12) & 63];
        *o++ = FORJA_B64[(v >> 6) & 63];
        *o++ = FORJA_B64[v & 63];
        i += 3;
    }
    if (i < n) {
        unsigned v = (unsigned)in[i] << 16;
        if (i + 1 < n) v |= (unsigned)in[i + 1] << 8;
        *o++ = FORJA_B64[(v >> 18) & 63];
        *o++ = FORJA_B64[(v >> 12) & 63];
        *o++ = (i + 1 < n) ? FORJA_B64[(v >> 6) & 63] : '=';
        *o++ = '=';
    }
    *o = '\0';
    return r;
}

static int h2_b64_decodificar_alloc(const char *s, uint8_t **out, size_t *outn) {
    *out = NULL;
    *outn = 0;
    if (!s || !s[0]) return 0;
    size_t n = strlen(s);
    if (n % 4 != 0) return -1;
    size_t relleno = 0;
    if (s[n - 1] == '=') relleno = (s[n - 2] == '=') ? 2 : 1;
    size_t cap = (n / 4) * 3;
    uint8_t *r = (uint8_t *)malloc(cap ? cap : 1);
    if (!r) forja_error("h2: sin memoria");
    size_t o = 0;
    for (size_t i = 0; i < n; i += 4) {
        int c0 = forja_b64_valor((unsigned char)s[i]);
        int c1 = forja_b64_valor((unsigned char)s[i + 1]);
        int c2 = forja_b64_valor((unsigned char)s[i + 2]);
        int c3 = forja_b64_valor((unsigned char)s[i + 3]);
        if (c0 < 0 || c1 < 0 || c2 < 0 || c3 < 0) { free(r); return -1; }
        unsigned v = ((unsigned)c0 << 18) | ((unsigned)c1 << 12) |
                     ((unsigned)c2 << 6) | (unsigned)c3;
        if (o < cap) r[o++] = (uint8_t)(v >> 16);
        if (i + 4 < n || relleno < 2) { if (o < cap) r[o++] = (uint8_t)(v >> 8); }
        if (i + 4 < n || relleno == 0) { if (o < cap) r[o++] = (uint8_t)v; }
    }
    *out = r;
    *outn = o;
    return 0;
}

/* ── sockets binarios ────────────────────────────────────────────────── */
static ForjaSocket *h2_socket(int64_t handle) {
    ForjaSocket *s = forja_socket_de(handle);
    if (!s || !s->conectado) forja_error("h2: socket invalido");
    return s;
}

static void h2_socket_enviar_bytes(int64_t handle, const uint8_t *d, size_t n) {
    ForjaSocket *s = h2_socket(handle);
    if (forja_socket_escribir_crudo(s, d, n) != (int64_t)n)
        forja_error("h2: error de escritura en socket");
}

static int h2_socket_leer_bytes(int64_t handle, uint8_t *d, size_t n) {
    ForjaSocket *s = h2_socket(handle);
    return forja_socket_leer_crudo(s, d, n) == (int64_t)n ? 0 : -1;
}

/* ── HPACK: enteros y Huffman ────────────────────────────────────────── */
static void h2_enc_entero(uint64_t v, unsigned prefix, H2Buf *b) {
    uint64_t max = (1ull << prefix) - 1;
    if (v < max) { h2_buf_byte(b, (uint8_t)v); return; }
    h2_buf_byte(b, (uint8_t)max);
    v -= max;
    while (v >= 128) {
        h2_buf_byte(b, (uint8_t)((v & 0x7F) | 0x80));
        v >>= 7;
    }
    h2_buf_byte(b, (uint8_t)v);
}

static int h2_dec_entero(const uint8_t *d, size_t n, size_t *off, unsigned prefix,
                         uint64_t *out) {
    if (*off >= n) return -1;
    uint64_t max = (1ull << prefix) - 1;
    uint64_t v = d[*off] & max;
    (*off)++;
    if (v < max) { *out = v; return 0; }
    unsigned m = 0;
    for (;;) {
        if (*off >= n || m > 56) return -1;
        uint8_t byte = d[*off];
        (*off)++;
        v += (uint64_t)(byte & 0x7F) << m;
        m += 7;
        if (!(byte & 0x80)) break;
    }
    *out = v;
    return 0;
}

static void h2_huff_codificar(const uint8_t *in, size_t n, H2Buf *out) {
    uint64_t bits = 0;
    unsigned nbits = 0;
    for (size_t i = 0; i < n; i++) {
        uint64_t code = H2_HUFF_CODIGO[in[i]];
        unsigned len = H2_HUFF_LARGO[in[i]];
        bits = (bits << len) | code;
        nbits += len;
        while (nbits >= 8) {
            nbits -= 8;
            h2_buf_byte(out, (uint8_t)(bits >> nbits));
            bits &= (nbits ? ((1ull << nbits) - 1) : 0);
        }
    }
    if (nbits > 0) {
        unsigned pad = 8 - nbits;
        bits = (bits << pad) | ((1ull << pad) - 1);
        h2_buf_byte(out, (uint8_t)bits);
    }
}

static int h2_huff_decodificar(const uint8_t *in, size_t n, H2Buf *out) {
    uint32_t cur = 0;
    unsigned l = 0;
    for (size_t i = 0; i < n; i++) {
        for (int bit = 7; bit >= 0; bit--) {
            cur = (cur << 1) | ((in[i] >> bit) & 1u);
            l++;
            int found = -1;
            for (int k = 0; k < H2_HUFF_LARGO_N; k++) {
                if (H2_HUFF_LARGO[k] == l && H2_HUFF_CODIGO[k] == cur) { found = k; break; }
            }
            if (found >= 0) {
                if (found >= 256) return -1;
                h2_buf_byte(out, (uint8_t)found);
                cur = 0;
                l = 0;
            } else if (l > 30) {
                return -1;
            }
        }
    }
    if (l > 0) {
        uint32_t mask = (1u << l) - 1u;
        if (cur != mask) return -1;
    }
    return 0;
}

static void h2_enc_texto(const char *s, int huff, H2Buf *b) {
    H2Buf tmp = {0};
    const uint8_t *d = (const uint8_t *)(s ? s : "");
    size_t n = strlen(s ? s : "");
    if (huff) {
        h2_huff_codificar(d, n, &tmp);
        d = tmp.d;
        n = tmp.n;
    }
    if (n < 127) {
        h2_buf_byte(b, (uint8_t)((huff ? 0x80 : 0) | n));
    } else {
        size_t pos = b->n;
        h2_enc_entero(n, 7, b);
        if (huff) b->d[pos] |= 0x80;
    }
    h2_buf_bytes(b, d, n);
    free(tmp.d);
}

static char *h2_dec_texto(const uint8_t *d, size_t n, size_t *off) {
    if (*off >= n) return NULL;
    int huff = (d[*off] & 0x80) != 0;
    uint64_t largo = 0;
    if (h2_dec_entero(d, n, off, 7, &largo) != 0) return NULL;
    if (largo > n - *off) return NULL;
    const uint8_t *raw = d + *off;
    *off += (size_t)largo;
    H2Buf out = {0};
    if (huff) {
        if (h2_huff_decodificar(raw, (size_t)largo, &out) != 0) { free(out.d); return NULL; }
    } else {
        h2_buf_bytes(&out, raw, (size_t)largo);
    }
    h2_buf_byte(&out, 0);
    return (char *)out.d;
}

/* ── HPACK: tabla dinamica + estatica ────────────────────────────────── */
#define H2_TABLA_MAX 64
typedef struct {
    char *nombre[H2_TABLA_MAX];
    char *valor[H2_TABLA_MAX];
    size_t n;
    size_t tam;
    size_t max;
} H2Tabla;

static void h2_tabla_init(H2Tabla *t) {
    memset(t, 0, sizeof *t);
    t->max = 4096;
}

static size_t h2_tabla_entrada_tam(const char *n, const char *v) {
    return strlen(n) + strlen(v) + 32;
}

static void h2_tabla_evictar(H2Tabla *t, int ultima) {
    size_t idx = ultima ? t->n - 1 : t->n - 1; /* la mas vieja es la ultima */
    (void)ultima;
    if (!t->n) return;
    t->tam -= h2_tabla_entrada_tam(t->nombre[idx], t->valor[idx]);
    free(t->nombre[idx]);
    free(t->valor[idx]);
    t->n--;
}

static void h2_tabla_add(H2Tabla *t, const char *n, const char *v) {
    size_t extra = h2_tabla_entrada_tam(n, v);
    while (t->n > 0 && (t->tam + extra > t->max || t->n >= H2_TABLA_MAX)) {
        h2_tabla_evictar(t, 1);
    }
    if (extra > t->max) return;
    memmove(&t->nombre[1], &t->nombre[0], t->n * sizeof(char *));
    memmove(&t->valor[1], &t->valor[0], t->n * sizeof(char *));
    t->nombre[0] = h2_strdup(n);
    t->valor[0] = h2_strdup(v);
    t->n++;
    t->tam += extra;
}

static void h2_tabla_max(H2Tabla *t, size_t max) {
    t->max = max;
    while (t->n > 0 && t->tam > t->max) h2_tabla_evictar(t, 1);
}

static void h2_tabla_liberar(H2Tabla *t) {
    while (t->n > 0) h2_tabla_evictar(t, 1);
}

static int h2_tabla_obtener(H2Tabla *t, size_t idx, const char **n, const char **v) {
    if (idx == 0) return -1;
    if (idx <= H2_ESTATICA_LARGO) {
        *n = H2_ESTATICA_NOMBRE[idx - 1];
        *v = H2_ESTATICA_VALOR[idx - 1];
        return 0;
    }
    size_t di = idx - H2_ESTATICA_LARGO - 1;
    if (di >= t->n) return -1;
    *n = t->nombre[di];
    *v = t->valor[di];
    return 0;
}

static size_t h2_tabla_buscar_exacto(H2Tabla *t, const char *n, const char *v) {
    for (size_t i = 0; i < H2_ESTATICA_LARGO; i++) {
        if (strcmp(H2_ESTATICA_NOMBRE[i], n) == 0 && strcmp(H2_ESTATICA_VALOR[i], v) == 0) {
            return i + 1;
        }
    }
    for (size_t i = 0; i < t->n; i++) {
        if (strcmp(t->nombre[i], n) == 0 && strcmp(t->valor[i], v) == 0) {
            return H2_ESTATICA_LARGO + 1 + i;
        }
    }
    return 0;
}

static size_t h2_tabla_buscar_nombre(H2Tabla *t, const char *n) {
    for (size_t i = 0; i < H2_ESTATICA_LARGO; i++) {
        if (strcmp(H2_ESTATICA_NOMBRE[i], n) == 0) return i + 1;
    }
    for (size_t i = 0; i < t->n; i++) {
        if (strcmp(t->nombre[i], n) == 0) return H2_ESTATICA_LARGO + 1 + i;
    }
    return 0;
}

static void h2_out_par(H2Buf *out, const char *n, const char *v, size_t *pares) {
    if (*pares > 0) h2_buf_byte(out, '|');
    h2_buf_bytes(out, n, strlen(n));
    h2_buf_byte(out, '|');
    h2_buf_bytes(out, v, strlen(v));
    (*pares)++;
}

static void h2_hpack_codificar_bloque(const char *texto, H2Buf *out) {
    H2Tabla t;
    h2_tabla_init(&t);
    const char *p = texto ? texto : "";
    while (*p) {
        const char *sep1 = strchr(p, '|');
        if (!sep1) break;
        size_t nl = (size_t)(sep1 - p);
        const char *v = sep1 + 1;
        const char *sep2 = strchr(v, '|');
        size_t vl = sep2 ? (size_t)(sep2 - v) : strlen(v);
        char *name = (char *)malloc(nl + 1);
        char *val = (char *)malloc(vl + 1);
        if (!name || !val) forja_error("h2: sin memoria");
        memcpy(name, p, nl); name[nl] = '\0';
        memcpy(val, v, vl); val[vl] = '\0';
        size_t idx = h2_tabla_buscar_exacto(&t, name, val);
        if (idx > 0) {
            size_t pos = out->n;
            h2_enc_entero(idx, 7, out);
            out->d[pos] |= 0x80;
        } else {
            size_t nidx = h2_tabla_buscar_nombre(&t, name);
            if (nidx > 0) {
                size_t pos = out->n;
                h2_enc_entero(nidx, 6, out);
                out->d[pos] |= 0x40;
                h2_enc_texto(val, 1, out);
            } else {
                h2_buf_byte(out, 0x40);
                h2_enc_texto(name, 1, out);
                h2_enc_texto(val, 1, out);
            }
            h2_tabla_add(&t, name, val);
        }
        free(name);
        free(val);
        if (!sep2) break;
        p = sep2 + 1;
    }
    h2_tabla_liberar(&t);
}

static int h2_hpack_decodificar_bloque_con_tabla(const uint8_t *d, size_t n,
                                                H2Tabla *t, char **salida) {
    H2Buf out = {0};
    size_t pares = 0;
    size_t off = 0;
    while (off < n) {
        uint8_t byte = d[off];
        if (byte & 0x80) {
            uint64_t idx = 0;
            if (h2_dec_entero(d, n, &off, 7, &idx) != 0 || idx == 0) goto error;
            const char *nm, *val;
            if (h2_tabla_obtener(t, (size_t)idx, &nm, &val) != 0) goto error;
            h2_out_par(&out, nm, val, &pares);
        } else if ((byte & 0xE0) == 0x20) {
            uint64_t max = 0;
            if (h2_dec_entero(d, n, &off, 5, &max) != 0) goto error;
            h2_tabla_max(t, (size_t)max);
        } else if ((byte & 0xC0) == 0x40) {
            uint64_t idx = 0;
            if (h2_dec_entero(d, n, &off, 6, &idx) != 0) goto error;
            char *name = NULL;
            if (idx > 0) {
                const char *nm, *val;
                if (h2_tabla_obtener(t, (size_t)idx, &nm, &val) != 0) goto error;
                name = h2_strdup(nm);
            } else {
                name = h2_dec_texto(d, n, &off);
                if (!name) goto error;
            }
            char *val = h2_dec_texto(d, n, &off);
            if (!val) { free(name); goto error; }
            h2_out_par(&out, name, val, &pares);
            h2_tabla_add(t, name, val);
            free(name);
            free(val);
        } else {
            uint64_t idx = 0;
            if (h2_dec_entero(d, n, &off, 4, &idx) != 0) goto error;
            char *name = NULL;
            if (idx > 0) {
                const char *nm, *val;
                if (h2_tabla_obtener(t, (size_t)idx, &nm, &val) != 0) goto error;
                name = h2_strdup(nm);
            } else {
                name = h2_dec_texto(d, n, &off);
                if (!name) goto error;
            }
            char *val = h2_dec_texto(d, n, &off);
            if (!val) { free(name); goto error; }
            h2_out_par(&out, name, val, &pares);
            free(name);
            free(val);
        }
    }
    char *r = (char *)malloc(out.n + 1);
    if (!r) forja_error("h2: sin memoria");
    if (out.n) memcpy(r, out.d, out.n);
    r[out.n] = '\0';
    free(out.d);
    *salida = r;
    return 0;
error:
    free(out.d);
    return -1;
}

static int h2_hpack_decodificar_bloque(const uint8_t *d, size_t n, char **salida) {
    H2Tabla t;
    h2_tabla_init(&t);
    int rc = h2_hpack_decodificar_bloque_con_tabla(d, n, &t, salida);
    h2_tabla_liberar(&t);
    return rc;
}

/* ── frames HTTP/2 ───────────────────────────────────────────────────── */
static void h2_poner_u32(uint8_t *p, uint32_t v) {
    p[0] = (uint8_t)(v >> 24); p[1] = (uint8_t)(v >> 16);
    p[2] = (uint8_t)(v >> 8);  p[3] = (uint8_t)v;
}

static void h2_enc_frame(H2Buf *out, uint8_t tipo, uint8_t flags, uint32_t stream,
                         const uint8_t *payload, size_t plen) {
    uint8_t h[9];
    h[0] = (uint8_t)((plen >> 16) & 0xFF);
    h[1] = (uint8_t)((plen >> 8) & 0xFF);
    h[2] = (uint8_t)(plen & 0xFF);
    h[3] = tipo;
    h[4] = flags;
    h2_poner_u32(h + 5, stream & 0x7FFFFFFFu);
    h2_buf_bytes(out, h, 9);
    h2_buf_bytes(out, payload, plen);
}

static void h2_payload_settings(const uint16_t *ids, const uint32_t *vals, size_t n,
                                H2Buf *out) {
    for (size_t i = 0; i < n; i++) {
        uint8_t e[6];
        e[0] = (uint8_t)(ids[i] >> 8);
        e[1] = (uint8_t)ids[i];
        h2_poner_u32(e + 2, vals[i]);
        h2_buf_bytes(out, e, 6);
    }
}

static int64_t h2_handle_de(int64_t h) { return h; }

char *forja_h2_preface(void) {
    return forja_dup("PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n");
}

char *forja_h2_settings_default(void) {
    H2Buf payload = {0};
    static const uint16_t ids[3] = {3, 4, 5};
    static const uint32_t vals[3] = {100, 65535, 16384};
    h2_payload_settings(ids, vals, 3, &payload);
    char *pb64 = h2_b64_codificar_alloc(payload.d, payload.n);
    size_t cap = strlen(pb64) + 64;
    char *r = forja_texto_alloc((int64_t)cap);
    snprintf(r, cap, "type|4|flags|0|stream_id|0|payload|%s", pb64);
    free(payload.d);
    return r;
}

void forja_h2_escribir_frame(int64_t handle, int64_t tipo, int64_t flags,
                             int64_t stream, const char *payload_b64) {
    uint8_t *payload = NULL;
    size_t plen = 0;
    if (h2_b64_decodificar_alloc(payload_b64, &payload, &plen) != 0)
        forja_error("h2: base64 invalido en payload");
    H2Buf frame = {0};
    h2_enc_frame(&frame, (uint8_t)tipo, (uint8_t)flags, (uint32_t)stream, payload, plen);
    h2_socket_enviar_bytes(handle, frame.d, frame.n);
    free(payload);
    free(frame.d);
}

char *forja_h2_leer_frame(int64_t handle) {
    uint8_t h[9];
    if (h2_socket_leer_bytes(handle, h, 9) != 0) return forja_dup("");
    size_t largo = ((size_t)h[0] << 16) | ((size_t)h[1] << 8) | h[2];
    uint8_t tipo = h[3];
    uint8_t flags = h[4];
    uint32_t stream = ((uint32_t)h[5] << 24) | ((uint32_t)h[6] << 16) |
                      ((uint32_t)h[7] << 8) | h[8];
    stream &= 0x7FFFFFFFu;
    if (largo > 16777215u) forja_error("h2_frame_muy_grande: > 16MB");
    uint8_t *payload = largo ? (uint8_t *)malloc(largo) : NULL;
    if (largo && !payload) forja_error("h2: sin memoria");
    if (largo && h2_socket_leer_bytes(handle, payload, largo) != 0) {
        free(payload);
        return forja_dup("");
    }
    char *pb64 = h2_b64_codificar_alloc(payload, largo);
    free(payload);
    size_t cap = strlen(pb64) + 80;
    char *r = forja_texto_alloc((int64_t)cap);
    snprintf(r, cap, "type|%u|flags|%u|stream_id|%u|payload|%s",
             (unsigned)tipo, (unsigned)flags, (unsigned)stream, pb64);
    return r;
}

/* Tabla HPACK persistente por conexión (el cliente reutiliza socket). */
#define H2_HPACK_SOCKETS 32
typedef struct {
    int64_t handle;
    int dir;
    int usado;
    H2Tabla tabla;
} H2HpackSocket;
static H2HpackSocket h2_hpack_sockets[H2_HPACK_SOCKETS];

static H2Tabla *h2_hpack_tabla_socket(int64_t handle, int dir) {
    int libre = -1;
    for (int i = 0; i < H2_HPACK_SOCKETS; i++) {
        if (h2_hpack_sockets[i].usado && h2_hpack_sockets[i].handle == handle &&
            h2_hpack_sockets[i].dir == dir)
            return &h2_hpack_sockets[i].tabla;
        if (!h2_hpack_sockets[i].usado && libre < 0) libre = i;
    }
    int idx = libre >= 0 ? libre : 0;
    if (h2_hpack_sockets[idx].usado) h2_tabla_liberar(&h2_hpack_sockets[idx].tabla);
    h2_hpack_sockets[idx].handle = handle;
    h2_hpack_sockets[idx].dir = dir;
    h2_hpack_sockets[idx].usado = 1;
    h2_tabla_init(&h2_hpack_sockets[idx].tabla);
    return &h2_hpack_sockets[idx].tabla;
}

static void h2_hpack_codificar_con_tabla(const char *texto, H2Tabla *t, H2Buf *out) {
    const char *p = texto ? texto : "";
    while (*p) {
        const char *sep1 = strchr(p, '|');
        if (!sep1) break;
        size_t nl = (size_t)(sep1 - p);
        const char *v = sep1 + 1;
        const char *sep2 = strchr(v, '|');
        size_t vl = sep2 ? (size_t)(sep2 - v) : strlen(v);
        char *name = (char *)malloc(nl + 1);
        char *val = (char *)malloc(vl + 1);
        if (!name || !val) forja_error("h2: sin memoria");
        memcpy(name, p, nl); name[nl] = '\0';
        memcpy(val, v, vl); val[vl] = '\0';
        size_t idx = h2_tabla_buscar_exacto(t, name, val);
        if (idx > 0) {
            size_t pos = out->n;
            h2_enc_entero(idx, 7, out);
            out->d[pos] |= 0x80;
        } else {
            size_t nidx = h2_tabla_buscar_nombre(t, name);
            if (nidx > 0) {
                size_t pos = out->n;
                h2_enc_entero(nidx, 6, out);
                out->d[pos] |= 0x40;
                h2_enc_texto(val, 1, out);
            } else {
                h2_buf_byte(out, 0x40);
                h2_enc_texto(name, 1, out);
                h2_enc_texto(val, 1, out);
            }
            h2_tabla_add(t, name, val);
        }
        free(name);
        free(val);
        if (!sep2) break;
        p = sep2 + 1;
    }
}

char *forja_hpack_codificar_socket(int64_t handle, const char *texto) {
    H2Buf bloque = {0};
    H2Tabla *t = h2_hpack_tabla_socket(handle, 0);
    h2_hpack_codificar_con_tabla(texto, t, &bloque);
    char *r = h2_b64_codificar_alloc(bloque.d, bloque.n);
    free(bloque.d);
    return r;
}

char *forja_hpack_decodificar_socket(int64_t handle, const char *b64) {
    uint8_t *bloque = NULL;
    size_t n = 0;
    if (h2_b64_decodificar_alloc(b64, &bloque, &n) != 0)
        forja_error("h2: base64 invalido en HPACK");
    H2Tabla *t = h2_hpack_tabla_socket(handle, 1);
    char *texto = NULL;
    int rc = h2_hpack_decodificar_bloque_con_tabla(bloque, n, t, &texto);
    free(bloque);
    if (rc != 0) forja_error("hpack_error: fallo al decodificar");
    size_t l = strlen(texto);
    char *r = forja_texto_alloc((int64_t)l + 1);
    memcpy(r, texto, l + 1);
    free(texto);
    return r;
}

char *forja_hpack_codificar(const char *texto) {
    H2Buf bloque = {0};
    h2_hpack_codificar_bloque(texto, &bloque);
    char *r = h2_b64_codificar_alloc(bloque.d, bloque.n);
    free(bloque.d);
    return r;
}

char *forja_hpack_decodificar(const char *b64) {
    uint8_t *bloque = NULL;
    size_t n = 0;
    if (h2_b64_decodificar_alloc(b64, &bloque, &n) != 0)
        forja_error("h2: base64 invalido en HPACK");
    char *texto = NULL;
    int rc = h2_hpack_decodificar_bloque(bloque, n, &texto);
    free(bloque);
    if (rc != 0) forja_error("hpack_error: fallo al decodificar");
    size_t l = strlen(texto);
    char *r = forja_texto_alloc((int64_t)l + 1);
    memcpy(r, texto, l + 1);
    free(texto);
    return r;
}

void forja_h2_enviar_goaway(int64_t handle, int64_t ultimo, int64_t error) {
    uint8_t p[8];
    h2_poner_u32(p, (uint32_t)ultimo & 0x7FFFFFFFu);
    h2_poner_u32(p + 4, (uint32_t)error);
    H2Buf f = {0};
    h2_enc_frame(&f, 7, 0, 0, p, 8);
    h2_socket_enviar_bytes(handle, f.d, f.n);
    free(f.d);
}

void forja_h2_enviar_rst_stream(int64_t handle, int64_t stream, int64_t error) {
    uint8_t p[4];
    h2_poner_u32(p, (uint32_t)error);
    H2Buf f = {0};
    h2_enc_frame(&f, 3, 0, (uint32_t)stream, p, 4);
    h2_socket_enviar_bytes(handle, f.d, f.n);
    free(f.d);
}

void forja_h2_enviar_window_update(int64_t handle, int64_t stream, int64_t incremento) {
    uint8_t p[4];
    h2_poner_u32(p, (uint32_t)incremento & 0x7FFFFFFFu);
    H2Buf f = {0};
    h2_enc_frame(&f, 8, 0, (uint32_t)stream, p, 4);
    h2_socket_enviar_bytes(handle, f.d, f.n);
    free(f.d);
}

void forja_h2_enviar_ping(int64_t handle, const char *payload_b64) {
    uint8_t *raw = NULL;
    size_t n = 0;
    if (h2_b64_decodificar_alloc(payload_b64, &raw, &n) != 0)
        forja_error("h2: base64 invalido en PING");
    uint8_t p[8] = {0};
    if (raw) memcpy(p, raw, n < 8 ? n : 8);
    free(raw);
    H2Buf f = {0};
    h2_enc_frame(&f, 6, 0, 0, p, 8);
    h2_socket_enviar_bytes(handle, f.d, f.n);
    free(f.d);
}

void forja_h2_enviar_bytes_raw(int64_t handle, const char *data_b64) {
    uint8_t *raw = NULL;
    size_t n = 0;
    if (h2_b64_decodificar_alloc(data_b64, &raw, &n) != 0)
        forja_error("h2: base64 invalido en bytes_raw");
    h2_socket_enviar_bytes(handle, raw, n);
    free(raw);
}

char *forja_h2_b64_unir(const char *a, const char *b) {
    uint8_t *da = NULL, *db = NULL;
    size_t na = 0, nb = 0;
    if (h2_b64_decodificar_alloc(a, &da, &na) != 0)
        forja_error("h2: base64 invalido en b64_unir (a)");
    if (h2_b64_decodificar_alloc(b, &db, &nb) != 0) {
        free(da);
        forja_error("h2: base64 invalido en b64_unir (b)");
    }
    uint8_t *todo = (uint8_t *)malloc(na + nb + 1);
    if (!todo) forja_error("h2: sin memoria");
    if (na) memcpy(todo, da, na);
    if (nb) memcpy(todo + na, db, nb);
    char *r = h2_b64_codificar_alloc(todo, na + nb);
    free(todo);
    free(da);
    free(db);
    return r;
}

char *forja_h2_b64_trozo(const char *b64, int64_t inicio, int64_t largo) {
    uint8_t *d = NULL;
    size_t n = 0;
    if (h2_b64_decodificar_alloc(b64, &d, &n) != 0)
        forja_error("h2: base64 invalido en b64_trozo");
    size_t ini = inicio > 0 ? (size_t)inicio : 0;
    size_t lar = largo > 0 ? (size_t)largo : 0;
    if (ini > n) ini = n;
    if (lar > n - ini) lar = n - ini;
    char *r = h2_b64_codificar_alloc(d + ini, lar);
    free(d);
    return r;
}

int64_t forja_h2_ventana_incremento(const char *payload_b64) {
    uint8_t *d = NULL;
    size_t n = 0;
    if (h2_b64_decodificar_alloc(payload_b64, &d, &n) != 0)
        forja_error("h2: base64 invalido en ventana_incremento");
    if (n < 4) {
        free(d);
        forja_error("h2_window_update_invalido: payload menor a 4 bytes");
    }
    int64_t v = ((int64_t)(d[0] & 0x7f) << 24) | ((int64_t)d[1] << 16) |
                ((int64_t)d[2] << 8) | (int64_t)d[3];
    free(d);
    return v;
}

static int h2_contiene_sin_mayus(const char *s, const char *pat) {
    size_t lp = strlen(pat);
    if (!lp) return 1;
    for (; *s; s++) {
        size_t i = 0;
        while (i < lp && s[i] &&
               tolower((unsigned char)s[i]) == tolower((unsigned char)pat[i])) i++;
        if (i == lp) return 1;
    }
    return 0;
}

int64_t forja_h2_negociar_h2c(int64_t handle, const char *cabeceras_h1) {
    const char *cab = cabeceras_h1 ? cabeceras_h1 : "";
    if (!h2_contiene_sin_mayus(cab, "upgrade: h2c") &&
        !h2_contiene_sin_mayus(cab, "upgrade: h2")) {
        return 0;
    }
    const char *resp = "HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\n"
                       "Upgrade: h2c\r\n\r\n";
    h2_socket_enviar_bytes(handle, (const uint8_t *)resp, strlen(resp));
    H2Buf payload = {0};
    static const uint16_t ids[2] = {3, 4};
    static const uint32_t vals[2] = {100, 65535};
    h2_payload_settings(ids, vals, 2, &payload);
    H2Buf frame = {0};
    h2_enc_frame(&frame, 4, 0, 0, payload.d, payload.n);
    h2_socket_enviar_bytes(handle, frame.d, frame.n);
    free(payload.d);
    free(frame.d);
    return 1;
}
