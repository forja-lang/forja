// Runtime de soporte del backend LLVM de Forja.
//
// Se compila junto al `.ll` generado (clang -O3 main.ll forja_rt.c). Expone
// primitivas de texto (NUL-terminated, `char*`), arreglos, mapas, tiempo, red,
// UI y un GC conservador.
//
// Modelo de memoria:
//   - `forja_alloc` reparte desde bloques de 1 MB con cabecera de 8 bytes
//     (tamaño + estado) y reutiliza objetos liberados por listas por tamaño;
//     los pedidos grandes van directo a `calloc`. Los bloques se encadenan en
//     `arena_bloques` para decidir si un i64 apunta al heap sin desreferenciarlo.
//   - GC conservador (marca y barrido) sobre la arena: raíces explícitas
//     (globales y allocas de @forja_init registradas por el lowering), pila
//     activa + registros (setjmp) y bloques grandes. Arreglos y mapas se trazan
//     por su tag, no por bytes. Se desactiva al lanzar hilos. Si tras un ciclo
//     casi todo sigue vivo (AST/listas masivas), se desactiva para no pagar
//     O(n²); si hay basura, el umbral crece con lo vivo.
//   - arreglos, mapas y cajas se registran en `registro` (hash `ptr -> tag`
//     con linear probing, crece por duplicado); los textos chicos se reconocen
//     por rango de arena. El registro es la forma de distinguir un objeto de un
//     escalar: los dos viajan en un i64.
//   - `registro` usa `calloc`/`malloc`, no la arena: es infraestructura del
//     runtime, no memoria del programa Forja.
//   - los mapas (`forja_mapa_*`) usan tabla `calloc` fuera de la arena y la
//     liberan al crecer (el GC traza sus claves/valores por tag).
//   - `FORJA_DEBUG_TAGS=1` aborta si al registro entra algo que no sea texto o
//     arreglo (ver `forja_registrar`).
/* `_random_bytes` usa `rand_s` (RtlGenRandom por debajo) en Windows; la macro
 * tiene que estar antes de `<stdlib.h>`. */
#ifdef _WIN32
#define _CRT_RAND_S 1
#endif
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <ctype.h>
#include <errno.h>
#include <string.h>
#include <time.h>
#include <math.h>
#include <sys/stat.h>
#include <setjmp.h>
#ifndef _WIN32
#include <dlfcn.h>
#endif

#ifdef _WIN32
/* `winsock2.h` va antes de `<windows.h>`: si entra después, `windows.h` ya
 * incluyó `winsock.h` y las dos cabeceras chocan. Necesita `-lws2_32`. */
#include <winsock2.h>
#include <ws2tcpip.h>
#include <windows.h>
#include <direct.h>
#define getcwd _getcwd
#else
#include <dirent.h>
#include <unistd.h>
#include <fcntl.h>
#include <sys/select.h>
#include <sys/socket.h>
#include <netinet/in.h>
#include <netdb.h>
#include <sys/wait.h>
#include <signal.h>
#endif

/* ── memoria ──────────────────────────────────────────────────────────── */

/* Arena: la memoria de un programa Forja no se libera durante la corrida (la
 * ruta nativa no tiene GC), así que en vez de un `calloc` por objeto se reparte
 * desde bloques de 1 MB, alineado a 16 bytes (ABI). Los pedidos grandes van
 * directo a `calloc`. */
#define FORJA_ARENA_BLOQUE (1024 * 1024)
#define FORJA_GC_MAGIA 0x004A4141U
#define FORJA_GC_MARCA (1U << 31)
#define FORJA_GC_REGISTRADO (1U << 30)
#define FORJA_GC_TEXTO (1U << 29)
#define FORJA_GC_LIBRE (1U << 28)
#define FORJA_GC_GRANDE (1U << 27)
#define FORJA_GC_FLAGS (FORJA_GC_MARCA | FORJA_GC_REGISTRADO | FORJA_GC_TEXTO | FORJA_GC_LIBRE | FORJA_GC_GRANDE)
#define FORJA_GC_MAGIA_BITS (FORJA_GC_MAGIA & ~FORJA_GC_FLAGS)
/* En objetos chicos, los bits altos de `tam` guardan el tag de clase
 * (13 bits: shift 19) y los bajos el tamaño en bytes (hasta 512 KiB). */
#define FORJA_GC_TAM_MASK 0x0007FFFFU
#define FORJA_GC_TAG_SHIFT 19
#define FORJA_GC_TAG_MASK 0x1FFFU
#define FORJA_GC_UMBRAL_MIN (2 * 1024 * 1024)
static int64_t forja_gc_umbral = FORJA_GC_UMBRAL_MIN;
#define FORJA_GC_BUCKETS 128
/* Cabecera de 8 bytes: tam (payload, múltiplo de 16) y estado (magia +
 * flags). El payload va en cabecera+8 y queda alineado a 16 si el bloque
 * arranca alineado. */
#define FORJA_GC_CAB 8
typedef struct ForjaObjCab {
    uint32_t tam;
    uint32_t estado;
} ForjaObjCab;
static ForjaObjCab *forja_gc_libres_chico[FORJA_GC_BUCKETS];
static ForjaObjCab *forja_gc_libres_grande = NULL;
static int64_t forja_gc_pendiente = 0;
static int forja_gc_activo = 0;
static int forja_gc_bloqueado = 0;
/* `memoria: sin_gc` / `arena` en forja.yaml. */
static int forja_gc_apagado = 0;
/* `memoria: arena`: sin GC automático; `forja_memoria_fin_solicitud` hace un
 * GC completo al terminar cada solicitud HTTP y libera bloques vacíos al SO. */
static int forja_gc_modo_arena = 0;
static int forja_gc_listo = 0;
static uintptr_t forja_gc_fondo_pila = 0;
static void **forja_gc_raices = NULL;
static size_t forja_gc_raices_n = 0, forja_gc_raices_cap = 0;
static void forja_gc_recolectar(void);
static void forja_gc_paso(void);

/* Locks de infraestructura: la arena y el registro de tags pueden ser
 * tocados por varios hilos AOT a la vez. */
/* Los locks sólo se toman cuando el programa ya lanzó algún hilo. En un
 * programa de un hilo (los benchmarks de parseo/hash) un mutex por cada
 * asignación costaba ~2x. Se activa antes de crear el primer hilo. */
static int forja_multihilo = 0;
#ifdef _WIN32
static SRWLOCK forja_arena_lock = SRWLOCK_INIT;
static SRWLOCK forja_reg_lock = SRWLOCK_INIT;
static void forja_arena_entrar(void) { if (forja_multihilo) AcquireSRWLockExclusive(&forja_arena_lock); }
static void forja_arena_salir(void) { if (forja_multihilo) ReleaseSRWLockExclusive(&forja_arena_lock); }
static void forja_reg_entrar(void) { if (forja_multihilo) AcquireSRWLockExclusive(&forja_reg_lock); }
static void forja_reg_salir(void) { if (forja_multihilo) ReleaseSRWLockExclusive(&forja_reg_lock); }
#else
#include <pthread.h>
static pthread_mutex_t forja_arena_lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_mutex_t forja_reg_lock = PTHREAD_MUTEX_INITIALIZER;
static void forja_arena_entrar(void) { if (forja_multihilo) pthread_mutex_lock(&forja_arena_lock); }
static void forja_arena_salir(void) { if (forja_multihilo) pthread_mutex_unlock(&forja_arena_lock); }
static void forja_reg_entrar(void) { if (forja_multihilo) pthread_mutex_lock(&forja_reg_lock); }
static void forja_reg_salir(void) { if (forja_multihilo) pthread_mutex_unlock(&forja_reg_lock); }
#endif
static char *arena_actual = NULL;
static int64_t arena_restante = 0;

/* Bloques repartidos por la arena: sirven para saber si un i64 es un puntero a
 * memoria del programa sin desreferenciarlo (`forja_en_arena`). `es_arena`
 * distingue los bloques de 1 MB (textos y arreglos chicos) de los pedidos
 * grandes, que van directos a `calloc`. `usado` = bytes ocupados (cabeceras
 * incluidas) para que el GC recorra sólo lo asignado. */
typedef struct ForjaBloque {
    char *inicio;
    char *fin;
    int es_arena;
    int64_t usado;
    int64_t vivos;
    struct ForjaBloque *sig;
} ForjaBloque;
static ForjaBloque *arena_bloques = NULL;
static ForjaBloque *arena_bloque_actual = NULL;
static ForjaBloque **forja_bloques_orden = NULL;
static size_t forja_bloques_n = 0, forja_bloques_cap = 0;
static int forja_bloques_sucios = 0;
/* Rango de los bloques de arena, y último bloque acertado: los textos se
 * reparten en orden, así que el bloque anterior casi siempre sirve. */
static uintptr_t arena_min = 0;
static uintptr_t arena_max = 0;
static volatile uintptr_t forja_arena_min_visible = 0;
static volatile uintptr_t forja_arena_max_visible = 0;
static const ForjaBloque *arena_ultimo = NULL;
/* Cache de textos de un caracter: raices permanentes del GC. */
static char *forja_texto_cache[256];

static ForjaBloque *registrar_bloque(char *inicio, int64_t bytes, int es_arena) {
    ForjaBloque *b = (ForjaBloque *)malloc(sizeof(ForjaBloque));
    if (!b) {
        fputs("forja: sin memoria\n", stderr);
        exit(1);
    }
    b->inicio = inicio;
    b->fin = inicio + bytes;
    b->es_arena = es_arena;
    b->usado = es_arena ? 0 : bytes;
    b->vivos = 0;
    b->sig = arena_bloques;
    arena_bloques = b;
    if (forja_bloques_n == forja_bloques_cap) {
        size_t cap = forja_bloques_cap ? forja_bloques_cap * 2 : 64;
        ForjaBloque **na = (ForjaBloque **)realloc(forja_bloques_orden, cap * sizeof(ForjaBloque *));
        if (!na) {
            fputs("forja: sin memoria\n", stderr);
            exit(1);
        }
        forja_bloques_orden = na;
        forja_bloques_cap = cap;
    }
    forja_bloques_orden[forja_bloques_n++] = b;
    forja_bloques_sucios = 1;
    if (es_arena) {
        uintptr_t ini = (uintptr_t)inicio, fin = (uintptr_t)(inicio + bytes);
        if (!arena_min || ini < arena_min) arena_min = ini;
        if (fin > arena_max) arena_max = fin;
        forja_arena_min_visible = arena_min;
        forja_arena_max_visible = arena_max;
    }
    return b;
}

/* ¿Es memoria de la arena? Es el test que distingue un texto de un escalar: los
 * textos chicos no se registran uno por uno (eran 12 M de altas en `parseo`). */
static int forja_en_arena(const void *p) {
    uintptr_t x = (uintptr_t)p;
    forja_arena_entrar();
    int r = 0;
    if (arena_min && x >= arena_min && x < arena_max) {
        if (arena_ultimo && x >= (uintptr_t)arena_ultimo->inicio &&
            x < (uintptr_t)arena_ultimo->fin) {
            r = 1;
        } else {
            for (const ForjaBloque *b = arena_bloques; b; b = b->sig) {
                if (!b->es_arena) continue;
                if (x >= (uintptr_t)b->inicio && x < (uintptr_t)b->fin) {
                    arena_ultimo = b;
                    r = 1;
                    break;
                }
            }
        }
    }
    forja_arena_salir();
    return r;
}

void forja_clase_tag_poner(void *obj, int64_t tag) {
    if (!obj) return;
    ForjaObjCab *h = (ForjaObjCab *)((char *)obj - FORJA_GC_CAB);
    uint32_t t = (uint32_t)tag & FORJA_GC_TAG_MASK;
    h->tam = (h->tam & FORJA_GC_TAM_MASK) | (t << FORJA_GC_TAG_SHIFT);
}

int64_t forja_clase_tag(const void *obj) {
    if (!obj || !forja_en_arena(obj)) return 0;
    const ForjaObjCab *h = (const ForjaObjCab *)((const char *)obj - FORJA_GC_CAB);
    if ((h->estado & FORJA_GC_MAGIA_BITS) != FORJA_GC_MAGIA ||
        (h->estado & FORJA_GC_GRANDE)) return 0;
    return (int64_t)((h->tam >> FORJA_GC_TAG_SHIFT) & FORJA_GC_TAG_MASK);
}

/* Saca una cabecera libre del tamaño pedido (o una mayor para tamaños
 * grandes), o NULL. Devuelve el payload ya en cero. */
static void *forja_gc_tomar_libre(int64_t n) {
    ForjaObjCab *h = NULL;
    if (n <= FORJA_GC_BUCKETS * 8) {
        int b = (int)(n / 8) - 1;
        h = forja_gc_libres_chico[b];
        if (h) forja_gc_libres_chico[b] = *(ForjaObjCab **)((char *)h + FORJA_GC_CAB);
    } else {
        ForjaObjCab **pp = &forja_gc_libres_grande;
        while (*pp) {
            if ((*pp)->tam >= n) {
                h = *pp;
                *pp = *(ForjaObjCab **)((char *)h + FORJA_GC_CAB);
                break;
            }
            pp = (ForjaObjCab **)((char *)*pp + FORJA_GC_CAB);
        }
    }
    if (!h) return NULL;
    int64_t cap = h->tam & FORJA_GC_TAM_MASK;
    h->tam = (uint32_t)cap;
    void *payload = (void *)((char *)h + FORJA_GC_CAB);
    h->estado = FORJA_GC_MAGIA;
    memset(payload, 0, (size_t)cap);
    return payload;
}

static void forja_gc_marcar(void *p, uint32_t flag) {
    ForjaObjCab *h = (ForjaObjCab *)((char *)p - FORJA_GC_CAB);
    h->estado |= flag;
}

static void forja_gc_guardar_libre(ForjaObjCab *h, void *payload) {
    int64_t tam = h->tam & FORJA_GC_TAM_MASK;
    h->tam = (uint32_t)tam;
    h->estado = FORJA_GC_MAGIA | FORJA_GC_LIBRE;
    if (tam <= FORJA_GC_BUCKETS * 8) {
        int b = (int)(tam / 8) - 1;
        *(ForjaObjCab **)payload = forja_gc_libres_chico[b];
        forja_gc_libres_chico[b] = h;
    } else {
        *(ForjaObjCab **)payload = forja_gc_libres_grande;
        forja_gc_libres_grande = h;
    }
}

void forja_gc_fondo(void *p) {
    forja_gc_fondo_pila = (uintptr_t)p;
    forja_gc_listo = 1;
}

void forja_gc_global(void *addr) {
    if (forja_gc_raices_n == forja_gc_raices_cap) {
        size_t cap = forja_gc_raices_cap ? forja_gc_raices_cap * 2 : 64;
        void **nr = (void **)realloc(forja_gc_raices, cap * sizeof(void *));
        if (!nr) {
            fputs("forja: sin memoria\n", stderr);
            exit(1);
        }
        forja_gc_raices = nr;
        forja_gc_raices_cap = cap;
    }
    forja_gc_raices[forja_gc_raices_n++] = addr;
}

void *forja_alloc(int64_t bytes) {
    int64_t n = bytes > 0 ? bytes : 1;
    /* Alineación 8 (todos los campos Forja son i64/ptr/double): antes 16
     * redondeaba objetos de 24 B a 32 B (+8 B por objeto, p. ej. Nodo). */
    n = (n + 7) & ~(int64_t)7;
    if (forja_gc_listo && !forja_gc_activo && !forja_gc_bloqueado &&
        forja_gc_pendiente >= forja_gc_umbral) {
        forja_gc_paso();
    }
    int64_t total = FORJA_GC_CAB + n;
    forja_arena_entrar();
    if (n > FORJA_ARENA_BLOQUE / 4) {
        char *base = (char *)calloc(1, (size_t)(total + 8));
        if (!base) {
            forja_arena_salir();
            fputs("forja: sin memoria\n", stderr);
            exit(1);
        }
        ForjaObjCab *h = (ForjaObjCab *)(base + 8);
        h->tam = (uint32_t)n;
        h->estado = FORJA_GC_MAGIA | FORJA_GC_GRANDE;
        registrar_bloque(base, total + 8, 0);
        forja_arena_salir();
        return base + 16;
    }
    void *libre = forja_gc_tomar_libre(n);
    if (libre) {
        forja_gc_pendiente += total;
        forja_arena_salir();
        return libre;
    }
    if (total > arena_restante) {
        char *bloque = (char *)calloc(1, FORJA_ARENA_BLOQUE);
        if (!bloque) {
            forja_arena_salir();
            fputs("forja: sin memoria\n", stderr);
            exit(1);
        }
        arena_bloque_actual = registrar_bloque(bloque, FORJA_ARENA_BLOQUE, 1);
        arena_actual = bloque + 8;
        arena_restante = FORJA_ARENA_BLOQUE - 8;
        arena_bloque_actual->usado = 8;
    }
    ForjaObjCab *h = (ForjaObjCab *)arena_actual;
    h->tam = (uint32_t)n;
    h->estado = FORJA_GC_MAGIA;
    void *payload = (void *)(arena_actual + FORJA_GC_CAB);
    arena_actual += total;
    arena_restante -= total;
    if (arena_bloque_actual) arena_bloque_actual->usado += total;
    forja_gc_pendiente += total;
    forja_arena_salir();
    return payload;
}

/* ── identidad de los valores (tag por objeto) ─────────────────────────── */
/* La VM decide el tipo por el **valor** del momento (`6[i]` es `nulo`,
 * `longitud(6)` es 0, `escribir(6)` imprime 6), el backend lo fija por el slot.
 * Para que un slot tipado «arreglo»/«texto» que guarda otra cosa se comporte
 * como la VM, cada objeto de heap se registra con su tag (y los literales de
 * texto se registran al arrancar, ver `forja_registrar_texto`). Lo no
 * registrado es un escalar. */
enum {
    FORJA_T_TEXTO = 1,
    FORJA_T_ARREGLO = 2,
    FORJA_T_MAPA = 3,
    FORJA_T_CANAL = 4,
    FORJA_T_NULO = 5,
    /* Caja `{tag, bits}` de un valor que viaja por un slot sin tipo: el i64
     * solo no distingue `verdadero` de 1 ni un decimal de sus bits (A6). */
    FORJA_T_CAJA = 6
};

/* Centinela de `nulo` en una casilla sin tipo (`INT64_MIN`): el 0 no sirve
 * porque es el entero 0 y el puntero nulo de un texto a la vez. No es un
 * puntero: se reconoce por igualdad, sin consultar el registro. */
#define FORJA_NULO INT64_MIN

/* Magia en la cabecera de un canal: un texto Forja (UTF-8) nunca empieza por
 * 0xFF, asi que no puede colisionar. */
#define FORJA_CANAL_MAGIA 0xFF43414E414C0001ULL

typedef struct {
    void **claves;
    int64_t *tags;
    int64_t cap;
    int64_t n;
} ForjaRegistro;
static ForjaRegistro registro = {NULL, NULL, 0, 0};

static size_t forja_hash_p(const void *p) {
    uint64_t x = (uint64_t)(uintptr_t)p;
    x ^= x >> 33;
    x *= 0xff51afd7ed558ccdULL;
    x ^= x >> 29;
    return (size_t)x;
}

/* Chequeo opt-in (`FORJA_DEBUG_TAGS=1`). El resto del runtime asume que en el
 * registro **solo** hay objetos de heap (textos y arreglos): un i64 que cae en
 * el registro se trata como objeto (`forja_indice_dinamico`,
 * `forja_a_texto_dinamico`, ...). Si alguien empieza a registrar escalares
 * (decimales, booleanos) esas operaciones mienten en silencio, asi que aca se
 * aborta con el motivo. */
static int forja_debug_tags = -1;
static int forja_debug_tags_activo(void) {
    if (forja_debug_tags < 0) {
        const char *v = getenv("FORJA_DEBUG_TAGS");
        forja_debug_tags = (v && *v && strcmp(v, "0") != 0) ? 1 : 0;
    }
    return forja_debug_tags;
}

static void forja_registrar(void *p, int64_t tag) {
    if (!p) return;
    forja_reg_entrar();
    if (forja_debug_tags_activo() && tag != FORJA_T_TEXTO && tag != FORJA_T_ARREGLO) {
        fprintf(stderr,
                "forja: FORJA_DEBUG_TAGS=1: se registro como objeto un valor con tag %lld "
                "(ptr %p). El registro solo admite textos (1) y arreglos (2): los escalares "
                "no se registran.\n",
                (long long)tag, p);
        abort();
    }
    if ((registro.n + 1) * 2 > registro.cap) {
        int64_t cap = registro.cap ? registro.cap * 2 : 256;
        void **claves = (void **)calloc((size_t)cap, sizeof(void *));
        int64_t *tags = (int64_t *)calloc((size_t)cap, sizeof(int64_t));
        if (!claves || !tags) {
            fputs("forja: sin memoria\n", stderr);
            exit(1);
        }
        for (int64_t i = 0; i < registro.cap; i++) {
            if (!registro.claves[i]) continue;
            size_t j = forja_hash_p(registro.claves[i]) & (size_t)(cap - 1);
            while (claves[j]) j = (j + 1) & (size_t)(cap - 1);
            claves[j] = registro.claves[i];
            tags[j] = registro.tags[i];
        }
        free(registro.claves);
        free(registro.tags);
        registro.claves = claves;
        registro.tags = tags;
        registro.cap = cap;
    }
    size_t j = forja_hash_p(p) & (size_t)(registro.cap - 1);
    while (registro.claves[j] && registro.claves[j] != p) {
        j = (j + 1) & (size_t)(registro.cap - 1);
    }
    if (!registro.claves[j]) {
        registro.claves[j] = p;
        registro.n++;
    } else if (registro.tags[j] != tag && forja_debug_tags_activo()) {
        fprintf(stderr,
                "forja: FORJA_DEBUG_TAGS=1: el ptr %p estaba registrado con tag %lld y se "
                "registra como %lld\n",
                p, (long long)registro.tags[j], (long long)tag);
        abort();
    }
    registro.tags[j] = tag;
    forja_reg_salir();
}

/* Quita un objeto del registro (al liberarlo el GC): borra la casilla y
 * reinserta el resto del cluster para no romper el linear probing. */
static void forja_reg_quitar(const void *p) {
    if (!p) return;
    forja_reg_entrar();
    if (registro.cap) {
        size_t mask = (size_t)(registro.cap - 1);
        size_t i = forja_hash_p(p) & mask;
        while (registro.claves[i] && registro.claves[i] != p) i = (i + 1) & mask;
        if (registro.claves[i] == p) {
            registro.claves[i] = NULL;
            registro.tags[i] = 0;
            registro.n--;
            size_t j = (i + 1) & mask;
            while (registro.claves[j]) {
                void *k = registro.claves[j];
                int64_t t = registro.tags[j];
                registro.claves[j] = NULL;
                registro.tags[j] = 0;
                registro.n--;
                size_t pos = forja_hash_p(k) & mask;
                while (registro.claves[pos]) pos = (pos + 1) & mask;
                registro.claves[pos] = k;
                registro.tags[pos] = t;
                registro.n++;
                j = (j + 1) & mask;
            }
        }
    }
    forja_reg_salir();
}

/* Tag de un valor: 0 si es un escalar (entero, decimal, booleano o nulo). */
static int64_t forja_tag_registrado(const void *p) {
    if (!p) return 0;
    forja_reg_entrar();
    int64_t r = 0;
    if (registro.cap) {
        size_t mask = (size_t)(registro.cap - 1);
        for (size_t j = forja_hash_p(p) & mask; registro.claves[j]; j = (j + 1) & mask) {
            if (registro.claves[j] == p) { r = registro.tags[j]; break; }
        }
    }
    forja_reg_salir();
    return r;
}

/* Canal por su cabecera (ver `forja_canal_nuevo`). Solo se lee si el
 * puntero esta en la arena: la cabecera es parte de la misma asignacion. */
static int forja_es_canal(const void *p) {
    if (!forja_en_arena(p)) return 0;
    uint64_t magia = 0;
    memcpy(&magia, (const char *)p - 16, sizeof magia);
    return magia == FORJA_CANAL_MAGIA;
}

static int64_t forja_tag_de(const void *p) {
    if ((int64_t)(intptr_t)p == FORJA_NULO) return FORJA_T_NULO;
    int64_t tag = forja_tag_registrado(p);
    if (tag) return tag;
    if (forja_es_canal(p)) return FORJA_T_CANAL;
    /* Un texto de la arena no está en el registro (serían millones de altas):
     * se reconoce por rango. Lo no registrado y fuera de la arena es escalar. */
    return forja_en_arena(p) ? FORJA_T_TEXTO : 0;
}

int64_t forja_tag(void *p) { return forja_tag_de(p); }

/* Los literales de texto viven en el segmento de datos; el programa los
 * registra en `forja_init`. */
void forja_registrar_texto(void *p) { forja_registrar(p, FORJA_T_TEXTO); }

/* Texto nuevo en el heap: los de la arena se reconocen por rango (ver
 * `forja_en_arena`) y no se registran; sólo los grandes van al registro, como
 * los literales (`forja_registrar_texto`). */
static char *forja_texto_alloc(int64_t bytes) {
    char *r = (char *)forja_alloc(bytes);
    forja_gc_marcar(r, FORJA_GC_TEXTO);
    if (bytes > FORJA_ARENA_BLOQUE / 4) {
        forja_gc_marcar(r, FORJA_GC_REGISTRADO);
        forja_registrar(r, FORJA_T_TEXTO);
    }
    return r;
}

/* Asignación fallible (misma arena/GC que `forja_alloc`, pero devuelve NULL
 * si el SO niega memoria en vez de abortar). La usan las operaciones
 * `intentar_*` de textos. */
static void *forja_alloc_intentar(int64_t bytes) {
    int64_t n = bytes > 0 ? bytes : 1;
    n = (n + 7) & ~(int64_t)7;
    int64_t total = FORJA_GC_CAB + n;
    forja_arena_entrar();
    if (n > FORJA_ARENA_BLOQUE / 4) {
        char *base = (char *)calloc(1, (size_t)(total + 8));
        if (!base) {
            forja_arena_salir();
            return NULL;
        }
        ForjaObjCab *h = (ForjaObjCab *)(base + 8);
        h->tam = (uint32_t)n;
        h->estado = FORJA_GC_MAGIA | FORJA_GC_GRANDE;
        registrar_bloque(base, total + 8, 0);
        forja_arena_salir();
        return base + 16;
    }
    void *libre = forja_gc_tomar_libre(n);
    if (libre) {
        forja_gc_pendiente += total;
        forja_arena_salir();
        return libre;
    }
    if (total > arena_restante) {
        char *bloque = (char *)calloc(1, FORJA_ARENA_BLOQUE);
        if (!bloque) {
            forja_arena_salir();
            return NULL;
        }
        arena_bloque_actual = registrar_bloque(bloque, FORJA_ARENA_BLOQUE, 1);
        arena_actual = bloque + 8;
        arena_restante = FORJA_ARENA_BLOQUE - 8;
        arena_bloque_actual->usado = 8;
    }
    ForjaObjCab *h = (ForjaObjCab *)arena_actual;
    h->tam = (uint32_t)n;
    h->estado = FORJA_GC_MAGIA;
    void *payload = (void *)(arena_actual + FORJA_GC_CAB);
    arena_actual += total;
    arena_restante -= total;
    if (arena_bloque_actual) arena_bloque_actual->usado += total;
    forja_gc_pendiente += total;
    forja_arena_salir();
    return payload;
}

static char *forja_texto_alloc_intentar(int64_t bytes) {
    char *r = (char *)forja_alloc_intentar(bytes);
    if (!r) return NULL;
    forja_gc_marcar(r, FORJA_GC_TEXTO);
    if (bytes > FORJA_ARENA_BLOQUE / 4) {
        forja_gc_marcar(r, FORJA_GC_REGISTRADO);
        forja_registrar(r, FORJA_T_TEXTO);
    }
    return r;
}

/* ── tiempo ───────────────────────────────────────────────────────────── */

/* Alta resolución: `GetTickCount64` tiene ~15 ms de granularidad, inservible
 * para medir bucles cortos. */
int64_t forja_tiempo_ms(void) {
#ifdef _WIN32
    static LARGE_INTEGER frecuencia = {0};
    LARGE_INTEGER ahora;
    if (frecuencia.QuadPart == 0) {
        QueryPerformanceFrequency(&frecuencia);
    }
    QueryPerformanceCounter(&ahora);
    return (int64_t)((ahora.QuadPart * 1000) / frecuencia.QuadPart);
#else
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (int64_t)ts.tv_sec * 1000 + ts.tv_nsec / 1000000;
#endif
}

/* `fijar_tiempo(segundos)` / `tiempo_actual()`: reloj de pared simulado, igual
 * que `tiempo_simulado` de la VM (en segundos desde epoch). */
static int64_t forja_tiempo_simulado = -1;

void forja_fijar_tiempo(int64_t segundos) { forja_tiempo_simulado = segundos; }

int64_t forja_tiempo_actual(void) {
    if (forja_tiempo_simulado >= 0) return forja_tiempo_simulado;
    return (int64_t)time(NULL);
}

/* ── texto ────────────────────────────────────────────────────────────── */

static char *forja_dup(const char *s) {
    size_t n = strlen(s) + 1;
    char *r = forja_texto_alloc((int64_t)n);
    memcpy(r, s, n);
    return r;
}

char *forja_concat(const char *a, const char *b) {
    /* Un `Texto` nulo (p. ej. `leer()` al final de la entrada) concatena como
     * "nulo", igual que la VM: "Hola, " + nulo -> "Hola, nulo". */
    const char *x = a ? a : "nulo";
    const char *y = b ? b : "nulo";
    size_t la = strlen(x), lb = strlen(y);
    char *r = forja_texto_alloc((int64_t)(la + lb + 1));
    memcpy(r, x, la);
    memcpy(r + la, y, lb + 1);
    return r;
}

/* Concatenación de N partes en una sola asignación (cadenas planas del
 * lowering): evita los temporales intermedios de `a + b + c + …`. */
/* `texto.intentar_concatenar(otro)`: como `a + b`, pero devuelve NULL (nulo)
 * si el SO niega la memoria en vez de abortar. */
char *forja_intentar_concatenar(const char *a, const char *b) {
    const char *x = a ? a : "nulo";
    const char *y = b ? b : "nulo";
    size_t la = strlen(x), lb = strlen(y);
    char *r = forja_texto_alloc_intentar((int64_t)(la + lb + 1));
    if (!r) return NULL;
    memcpy(r, x, la);
    memcpy(r + la, y, lb + 1);
    return r;
}

char *forja_concat_v(const char *const *partes, int64_t n) {
    size_t total = 0;
    for (int64_t i = 0; i < n; i++) {
        const char *s = partes[i] ? partes[i] : "nulo";
        total += strlen(s);
    }
    char *r = forja_texto_alloc((int64_t)total + 1);
    char *o = r;
    for (int64_t i = 0; i < n; i++) {
        const char *s = partes[i] ? partes[i] : "nulo";
        size_t l = strlen(s);
        memcpy(o, s, l);
        o += l;
    }
    *o = '\0';
    return r;
}

char *forja_a_texto(int64_t v) {
    /* itoa propio: snprintf era ~1/3 del tiempo de `parseo` (4M llamadas). */
    char buf[24];
    char *p = buf + sizeof buf;
    uint64_t u = v < 0 ? (uint64_t)(-(v + 1)) + 1 : (uint64_t)v;
    do {
        *--p = (char)('0' + (int)(u % 10));
        u /= 10;
    } while (u);
    if (v < 0) *--p = '-';
    size_t n = (size_t)(buf + sizeof buf - p);
    char *r = forja_texto_alloc((int64_t)n + 1);
    memcpy(r, p, n);
    r[n] = '\0';
    return r;
}

char *forja_decimal_a_texto(double v) {
    /* Como el `Display` de `f64` de la VM: la representación más corta que
     * vuelve al mismo double y **siempre en notación decimal** (Rust no usa
     * exponente: 2.7e-08 se imprime como 0.0000000273…). */
    if (v != v) return forja_dup("NaN");
    if (v > 1.7976931348623157e308) return forja_dup("inf");
    if (v < -1.7976931348623157e308) return forja_dup("-inf");
    if (v == 0.0) {
        return forja_dup(signbit(v) ? "-0" : "0");
    }
    // Dígitos significativos mínimos que round-tripean.
    char exp_buf[64];
    int p = 1;
    for (; p < 17; p++) {
        snprintf(exp_buf, sizeof exp_buf, "%.*e", p - 1, v);
        if (strtod(exp_buf, NULL) == v) break;
    }
    int exp10 = 0;
    snprintf(exp_buf, sizeof exp_buf, "%.*e", p - 1, v);
    const char *marca = strchr(exp_buf, 'e');
    if (marca) exp10 = (int)strtol(marca + 1, NULL, 10);
    // Posición del último dígito significativo tras la coma.
    int decimales = p - 1 - exp10;
    if (decimales < 0) decimales = 0;
    // Un double puede necesitar ~1080 caracteres en fijo (desnormales).
    int64_t tam = (int64_t)decimales + 32 + (exp10 > 0 ? exp10 : 0);
    char *r = forja_texto_alloc(tam);
    snprintf(r, (size_t)tam, "%.*f", decimales, v);
    return r;
}

char *forja_texto_nulo(void) { return forja_dup("nulo"); }

#ifndef FORJA_RT_MIN
/* Los índices y longitudes de texto son en caracteres UTF-8, como la VM. */

/* ¿Todo ASCII? Camino rápido para `longitud`/`subcadena` (la mayoría de
 * textos de parseo/JSON): `strlen` vectoriza y el chequeo de bit alto es simple. */
static int texto_ascii(const char *s) {
    for (const unsigned char *p = (const unsigned char *)s; *p; p++)
        if (*p >= 0x80) return 0;
    return 1;
}

/* Cantidad de caracteres: bytes que no son de continuación (0b10xxxxxx). */
static int64_t texto_caracteres(const char *s) {
    size_t n = strlen(s);
    for (size_t i = 0; i < n; i++) {
        if ((unsigned char)s[i] & 0x80) {
            int64_t c = 0;
            for (const char *p = s; *p; p++)
                if (((unsigned char)*p & 0xC0) != 0x80) c++;
            return c;
        }
    }
    return (int64_t)n;
}

/* Offset en bytes del carácter `i` (o el final del texto si se pasa). */
static size_t texto_offset(const char *s, int64_t i) {
    size_t off = 0;
    while (s[off] && i > 0) {
        off++;
        while (((unsigned char)s[off] & 0xC0) == 0x80) off++;
        i--;
    }
    return off;
}

/* `s[i]`: un texto de un carácter (nulo si el índice se pasa), como la VM. */
void *forja_texto_indice(const char *s, int64_t i) {
    if (!s || i < 0) return NULL;
    size_t off = texto_offset(s, i);
    if (!s[off]) return NULL;
    unsigned char c = (unsigned char)s[off];
    size_t largo = c >= 0xF0 ? 4 : c >= 0xE0 ? 3 : c >= 0xC0 ? 2 : 1;
    /* Un texto puede venir de un archivo con UTF-8 truncado: no leer de más. */
    {
        size_t disp = strlen(s + off);
        if (largo > disp) largo = disp;
    }
    /* Los textos ASCII de un carácter se cachean por byte: un recorrido
     * `texto[i]` en un bucle alocaba uno por vuelta (el matcher de 194 tardaba
     * 37 s). Nadie muta un texto, así que compartirlos es seguro. */
    if (largo == 1) {
        char *r = forja_texto_cache[c];
        if (!r) {
            r = forja_texto_alloc(2);
            r[0] = (char)c;
            r[1] = '\0';
            forja_texto_cache[c] = r;
        }
        return r;
    }
    char *r = forja_texto_alloc((int64_t)largo + 1);
    memcpy(r, s + off, largo);
    r[largo] = '\0';
    return r;
}

int64_t forja_a_entero(const char *s) {
    if (!s) return 0;
    char *fin = NULL;
    long long v = strtoll(s, &fin, 10);
    if (fin == s) return 0;
    return (int64_t)v;
}

double forja_a_decimal(const char *s) {
    if (!s) return 0.0;
    return strtod(s, NULL);
}

int64_t forja_longitud(const char *s) { return s ? texto_caracteres(s) : 0; }

int64_t forja_indice_de(const char *s, const char *sub) {
    if (!s || !sub) return -1;
    const char *p = strstr(s, sub);
    if (!p) return -1;
    /* El índice es en caracteres, no en bytes. */
    int64_t n = 0;
    for (const char *q = s; q < p; q++)
        if (((unsigned char)*q & 0xC0) != 0x80) n++;
    return n;
}

/* El 3er argumento es la LONGITUD (como la VM), no el índice final:
   `subcadena("hola mundo", 1, 9)` = "ola mundo". */
char *forja_subcadena(const char *s, int64_t ini, int64_t cant) {
    if (!s) return forja_dup("");
    if (texto_ascii(s)) {
        int64_t n = (int64_t)strlen(s);
        if (ini < 0) ini = 0;
        if (ini > n) ini = n;
        if (cant < 0) cant = 0;
        if (ini + cant > n) cant = n - ini;
        char *r = forja_texto_alloc(cant + 1);
        memcpy(r, s + ini, (size_t)cant);
        r[cant] = '\0';
        return r;
    }
    int64_t n = texto_caracteres(s);
    if (ini < 0) ini = 0;
    if (ini > n) ini = n;
    if (cant < 0) cant = 0;
    if (ini + cant > n) cant = n - ini;
    size_t desde = texto_offset(s, ini);
    size_t hasta = texto_offset(s, ini + cant);
    size_t len = hasta - desde;
    char *r = forja_texto_alloc((int64_t)len + 1);
    memcpy(r, s + desde, len);
    r[len] = '\0';
    return r;
}

int64_t forja_texto_igual(const char *a, const char *b) {
    if (!a || !b) return a == b;
    return strcmp(a, b) == 0;
}

int64_t forja_texto_orden(const char *a, const char *b) {
    if (!a || !b) return a ? 1 : (b ? -1 : 0);
    return (int64_t)strcmp(a, b);
}

int64_t forja_contiene(const char *s, const char *sub) {
    return (s && sub && strstr(s, sub)) ? 1 : 0;
}

int64_t forja_empieza_con(const char *s, const char *pre) {
    if (!s || !pre) return 0;
    return strncmp(s, pre, strlen(pre)) == 0;
}

int64_t forja_termina_con(const char *s, const char *suf) {
    if (!s || !suf) return 0;
    size_t ls = strlen(s), lf = strlen(suf);
    if (lf > ls) return 0;
    return strcmp(s + ls - lf, suf) == 0;
}

char *forja_a_mayusculas(const char *s) {
    char *r = forja_dup(s ? s : "");
    for (char *p = r; *p; p++)
        if (*p >= 'a' && *p <= 'z') *p = (char)(*p - 32);
    return r;
}

char *forja_a_minusculas(const char *s) {
    char *r = forja_dup(s ? s : "");
    for (char *p = r; *p; p++)
        if (*p >= 'A' && *p <= 'Z') *p = (char)(*p + 32);
    return r;
}

#endif

/* ── impresión ────────────────────────────────────────────────────────── */

void forja_imprimir_texto(const char *s) { fputs(s ? s : "nulo", stdout); }
void forja_imprimir_entero(int64_t v) { printf("%lld", (long long)v); }
void forja_imprimir_decimal(double v) { fputs(forja_decimal_a_texto(v), stdout); }
void forja_imprimir_booleano(int64_t v) { fputs(v ? "verdadero" : "falso", stdout); }

char *forja_booleano_a_texto(int64_t v) {
    return forja_dup(v ? "verdadero" : "falso");
}
void forja_imprimir_nulo(void) { fputs("nulo", stdout); }
void forja_nueva_linea(void) { fputc('\n', stdout); }

/* Caja de un valor sin tipo: `[tag FORJA_VALOR_*, bits]`. La usa el lowering
 * sólo al pasar un booleano o un decimal a un parámetro sin tipo. */
void *forja_caja_nueva(int64_t tag, int64_t bits) {
    int64_t *c = (int64_t *)forja_alloc(2 * (int64_t)sizeof(int64_t));
    c[0] = tag;
    c[1] = bits;
    forja_gc_marcar(c, FORJA_GC_REGISTRADO);
    forja_registrar(c, FORJA_T_CAJA);
    return c;
}

#ifndef FORJA_RT_MIN
/* ── arreglos ─────────────────────────────────────────────────────────── */
/* Tag del valor de una casilla de contenedor (mapa y arreglo): el i64 no dice
 * si lleva un texto, un nulo, un booleano o un decimal. */
enum {
    FORJA_VALOR_ESCALAR = 0,
    FORJA_VALOR_TEXTO = 1,
    FORJA_VALOR_NULO = 2,
    FORJA_VALOR_BOOL = 3,
    FORJA_VALOR_DEC = 4
};

/* Los arreglos de Forja son heterogéneos: cada casilla guarda un i64 (los
 * textos viajan como puntero convertido con ptrtoint). */
typedef struct {
    int64_t len;
    int64_t cap;
    int64_t tipo; /* 0 = elementos enteros, 1 = elementos texto (puntero) */
    int64_t *datos;
    /* Al final, para no mover el índice de `datos` en el IR. Lo usa
     * `forja_arreglo_validar` para distinguir un arreglo de otra cosa que
     * apunte a la arena (un texto, un objeto). */
    int64_t magia;
    /* Qué es `datos[i]` (ver `FORJA_VALOR_*`). 0 = decidir por el valor.
     * Un byte por casilla (0..4); se reserva perezosamente al primer tag
     * distinto de 0 (arreglos de escalares no pagan memoria ni copias). */
    uint8_t *tags;
} ForjaArreglo;

#define FORJA_ARREGLO_MAGIA 0x466F726A61417272LL /* "ForjaArr" */
/* Free lists por capacidad (<=16) para los buffers `datos` de arreglos
 * temporales (JSON/parseo): evita calloc/free por cada arreglo corto. */
#define FORJA_ARREGLO_CACHE_CAP 16
static int64_t *forja_arr_cache[FORJA_ARREGLO_CACHE_CAP + 1];

void *forja_arreglo_nuevo(int64_t n, int64_t tipo) {
    ForjaArreglo *a = (ForjaArreglo *)forja_alloc((int64_t)sizeof(ForjaArreglo));
    a->len = n;
    a->cap = n > 8 ? n : 8;
    a->tipo = tipo;
    a->magia = FORJA_ARREGLO_MAGIA;
    int64_t *base = NULL;
    if (a->cap <= FORJA_ARREGLO_CACHE_CAP && forja_arr_cache[a->cap]) {
        base = forja_arr_cache[a->cap];
        forja_arr_cache[a->cap] = *(int64_t **)base;
        memset(base, 0, (size_t)a->cap * sizeof(int64_t));
    } else {
        base = (int64_t *)calloc((size_t)a->cap, sizeof(int64_t));
        if (!base) {
            fputs("forja: sin memoria\n", stderr);
            exit(1);
        }
    }
    a->datos = base;
    a->tags = NULL;
    forja_gc_marcar(a, FORJA_GC_REGISTRADO);
    forja_registrar(a, FORJA_T_ARREGLO);
    return a;
}

/* `a + b` sobre arreglos: concatenación (`[v] + este.elementos`). Antes el
 * lowering lo trataba como suma de enteros —ptrtoint + add— y reventaba al
 * desreferenciar la suma de dos punteros. Las casillas viajan como i64. */
static void forja_arreglo_tags_asegurar(ForjaArreglo *a);

void *forja_arreglo_concat(void *pa, void *pb) {
    ForjaArreglo *a = (ForjaArreglo *)pa;
    ForjaArreglo *b = (ForjaArreglo *)pb;
    if (!a) return b ? pb : forja_arreglo_nuevo(0, 0);
    if (!b) return pa;
    /* El 1 dicen que las casillas son textos (punteros) aunque estén vacíos. */
    int64_t tipo = a->len ? a->tipo : b->tipo;
    ForjaArreglo *r = (ForjaArreglo *)forja_arreglo_nuevo(a->len + b->len, tipo);
    for (int64_t i = 0; i < a->len; i++) r->datos[i] = a->datos[i];
    for (int64_t i = 0; i < b->len; i++) r->datos[a->len + i] = b->datos[i];
    if (a->tags || b->tags) {
        forja_arreglo_tags_asegurar(r);
        if (a->tags) memcpy(r->tags, a->tags, (size_t)a->len);
        if (b->tags) memcpy(r->tags + a->len, b->tags, (size_t)b->len);
    }
    return r;
}

/* Casilla de un arreglo que guarda arreglos (`este.matriz[i]`, `adyacencia[i]`).
 * La VM indexa cualquier cosa y devuelve `nulo`; acá la casilla se lee con el
 * registro de objetos: si no es un arreglo, es `nulo`. Nunca se desreferencia un
 * número (esa era la causa de los segfaults). */
void *forja_arreglo_validar(int64_t casilla) {
    void *p = (void *)(intptr_t)casilla;
    return forja_tag_de(p) == FORJA_T_ARREGLO ? p : NULL;
}

#ifndef FORJA_RT_MIN
/* ── FFI en runtime (AOT): std/ffi sobre cdylib/C ABI ─────────────────── */
typedef struct {
    char *ruta;
    void *manejar;
} ForjaFfiLib;
static ForjaFfiLib *forja_ffi_libs = NULL;
static size_t forja_ffi_n = 0, forja_ffi_cap = 0;

static void *forja_ffi_buscar(const char *ruta) {
    if (!ruta) return NULL;
    for (size_t i = 0; i < forja_ffi_n; i++) {
        if (strcmp(forja_ffi_libs[i].ruta, ruta) == 0) return forja_ffi_libs[i].manejar;
    }
    return NULL;
}

static void *forja_ffi_abrir(const char *ruta) {
#ifdef _WIN32
    return (void *)LoadLibraryA(ruta);
#else
    return dlopen(ruta, RTLD_LAZY | RTLD_LOCAL);
#endif
}

static void *forja_ffi_simbolo(void *manejar, const char *nombre) {
#ifdef _WIN32
    return (void *)GetProcAddress((HMODULE)manejar, nombre);
#else
    return dlsym(manejar, nombre);
#endif
}

static void forja_ffi_cerrar(void *manejar) {
#ifdef _WIN32
    FreeLibrary((HMODULE)manejar);
#else
    dlclose(manejar);
#endif
}

int64_t _ffi_cargar_libreria(const char *ruta) {
    if (!ruta || !*ruta) return 0;
    if (forja_ffi_buscar(ruta)) return 1;
    void *h = forja_ffi_abrir(ruta);
    if (!h) return 0;
    if (forja_ffi_n == forja_ffi_cap) {
        size_t cap = forja_ffi_cap ? forja_ffi_cap * 2 : 16;
        ForjaFfiLib *nl = (ForjaFfiLib *)realloc(forja_ffi_libs, cap * sizeof(ForjaFfiLib));
        if (!nl) {
            forja_ffi_cerrar(h);
            return 0;
        }
        forja_ffi_libs = nl;
        forja_ffi_cap = cap;
    }
    forja_ffi_libs[forja_ffi_n].ruta = (char *)malloc(strlen(ruta) + 1);
    if (!forja_ffi_libs[forja_ffi_n].ruta) {
        forja_ffi_cerrar(h);
        return 0;
    }
    strcpy(forja_ffi_libs[forja_ffi_n].ruta, ruta);
    forja_ffi_libs[forja_ffi_n].manejar = h;
    forja_ffi_n++;
    return 1;
}

int64_t _ffi_liberar(const char *ruta) {
    if (!ruta) return 0;
    for (size_t i = 0; i < forja_ffi_n; i++) {
        if (strcmp(forja_ffi_libs[i].ruta, ruta) == 0) {
            forja_ffi_cerrar(forja_ffi_libs[i].manejar);
            free(forja_ffi_libs[i].ruta);
            forja_ffi_libs[i] = forja_ffi_libs[forja_ffi_n - 1];
            forja_ffi_n--;
            return 1;
        }
    }
    return 0;
}

int64_t _ffi_esta_cargada(const char *ruta) {
    return forja_ffi_buscar(ruta) ? 1 : 0;
}

int64_t _ffi_obtener_funcion(const char *ruta, const char *nombre) {
    void *h = forja_ffi_buscar(ruta);
    if (!h || !nombre) return -1;
    void *f = forja_ffi_simbolo(h, nombre);
    return f ? (int64_t)(intptr_t)f : -1;
}

int64_t _ffi_llamar_entero(int64_t fn, void *pargs) {
    ForjaArreglo *a = (ForjaArreglo *)pargs;
    if (!fn || !a || a->len < 0 || a->len > 5 || !a->datos) return 0;
    void *f = (void *)(intptr_t)fn;
    int64_t *v = a->datos;
    switch (a->len) {
        case 0: return ((int64_t (*)(void))f)();
        case 1: return ((int64_t (*)(int64_t))f)(v[0]);
        case 2: return ((int64_t (*)(int64_t, int64_t))f)(v[0], v[1]);
        case 3: return ((int64_t (*)(int64_t, int64_t, int64_t))f)(v[0], v[1], v[2]);
        case 4: return ((int64_t (*)(int64_t, int64_t, int64_t, int64_t))f)(v[0], v[1], v[2], v[3]);
        default: return ((int64_t (*)(int64_t, int64_t, int64_t, int64_t, int64_t))f)(v[0], v[1], v[2], v[3], v[4]);
    }
}

char *_ffi_llamar_texto(int64_t fn, void *pargs) {
    ForjaArreglo *a = (ForjaArreglo *)pargs;
    if (!fn || !a || a->len < 0 || a->len > 2 || !a->datos) return forja_dup("");
    void *f = (void *)(intptr_t)fn;
    const char *x0 = a->len >= 1 ? (const char *)(intptr_t)a->datos[0] : "";
    const char *x1 = a->len >= 2 ? (const char *)(intptr_t)a->datos[1] : "";
    const char *r;
    if (a->len == 0) r = ((const char *(*)(void))f)();
    else if (a->len == 1) r = ((const char *(*)(const char *))f)(x0);
    else r = ((const char *(*)(const char *, const char *))f)(x0, x1);
    return forja_dup(r ? r : "");
}

#endif

/* `repetir_arreglo(valor, n)`: n copias de `valor` en un solo recorrido. */
void *forja_arreglo_rellenar(int64_t valor, int64_t n, int64_t tipo) {
    ForjaArreglo *a = (ForjaArreglo *)forja_arreglo_nuevo(n, tipo);
    for (int64_t i = 0; i < n; i++) {
        a->datos[i] = valor;
    }
    return a;
}

int64_t forja_arreglo_longitud(void *pv) {
    ForjaArreglo *a = (ForjaArreglo *)pv;
    return a ? a->len : 0;
}

static void forja_arreglo_tags_asegurar(ForjaArreglo *a) {
    if (a->tags) return;
    uint8_t *t = (uint8_t *)calloc((size_t)(a->cap > 0 ? a->cap : 4), 1);
    if (!t) {
        fputs("forja: sin memoria\n", stderr);
        exit(1);
    }
    a->tags = t;
}

/* La usa el camino rápido de `empujar` en el IR cuando el tag no es 0. */
void forja_arreglo_tag_poner(void *pv, int64_t i, int64_t tag) {
    ForjaArreglo *a = (ForjaArreglo *)pv;
    if (!a || i < 0) return;
    if (!a->tags) {
        if (tag == 0) return;
        forja_arreglo_tags_asegurar(a);
    }
    if (i < a->cap) a->tags[i] = (uint8_t)tag;
}

static void forja_arreglo_crecer(ForjaArreglo *a, int64_t necesarios) {
    if (necesarios <= a->cap) return;
    int64_t vieja = a->cap;
    int64_t cap = vieja ? vieja : 4;
    /* Crecimiento agresivo al principio (x6) y x2 desde 1024: reduce
     * realojamientos/copias en vectores que crecen sin reserva (5000 elementos:
     * 4→24→144→864→5184). shortcut: gasto de hasta 6x en arreglos chicos;
     * Upgrade: bajar a x3 si la memoria de muchos arreglos chicos importa. */
    /* x3: tope de desperdicio <3× y pocos realojamientos con capacidad
     * inicial 8 (5000 elementos: 8→24→72→216→648→1944→5832). */
    while (cap < necesarios) {
        int64_t siguiente = cap * 3;
        cap = siguiente > cap ? siguiente : necesarios;
    }
    int64_t *d = (int64_t *)realloc((void *)a->datos,
                                     (size_t)cap * sizeof(int64_t));
    if (!d) {
        fputs("forja: sin memoria\n", stderr);
        exit(1);
    }
    a->datos = d;
    if (a->tags) {
        uint8_t *t = (uint8_t *)realloc((void *)a->tags, (size_t)cap);
        if (!t) {
            fputs("forja: sin memoria\n", stderr);
            exit(1);
        }
        memset(t + vieja, 0, (size_t)(cap - vieja));
        a->tags = t;
    }
    a->cap = cap;
}

void forja_empujar(void *pv, int64_t v);
void forja_empujar_tag(void *pv, int64_t v, int64_t tag);

#endif

#ifdef FORJA_RT_MIN
/* Versión mínima para programas sin arreglos/mapas (el IR de `a_texto(variable)`
 * llama a esta primitiva dinámica). Si el programa usa contenedores, sus
 * llamadas a arreglo/mapa fuerzan el runtime completo. */
char *forja_a_texto_dinamico(void *v) {
    int64_t tag = forja_tag_de(v);
    if (tag == FORJA_T_NULO) return forja_dup("nulo");
    if (tag == FORJA_T_TEXTO) return forja_dup((const char *)v);
    if (tag == FORJA_T_CANAL) return forja_dup("[<CanalEmisor>,<CanalReceptor>]");
    return forja_a_texto((int64_t)(intptr_t)v);
}
#endif

#ifndef FORJA_RT_MIN
/* ── operaciones por valor (como la VM) ────────────────────────────────── */
/* La VM indexa, mide e imprime cualquier valor según su tipo del momento; acá
 * se pregunta el tag del objeto (ver `forja_tag_de`). Un slot tipado «arreglo»
 * que guarda un entero da longitud 0, índice `nulo` y se imprime como 1. */

int64_t forja_arreglo_obtener(void *pv, int64_t i) {
    ForjaArreglo *a = (ForjaArreglo *)pv;
    /* Fuera de rango es `nulo` en la VM, no un error. */
    if (!a || i < 0 || i >= a->len) return 0;
    return a->datos[i];
}

void forja_arreglo_fijar(void *pv, int64_t i, int64_t v, int64_t tag) {
    ForjaArreglo *a = (ForjaArreglo *)pv;
    if (!a || i < 0) return;
    /* `arr[i] = v` más allá del final crece y deja huecos `nulo`, como la VM. */
    if (i >= a->len) {
        int64_t habia = a->len;
        forja_arreglo_crecer(a, i + 1);
        if (a->tags || i > habia) {
            forja_arreglo_tags_asegurar(a);
            for (int64_t k = habia; k < i; k++) {
                a->datos[k] = 0;
                a->tags[k] = (uint8_t)FORJA_VALOR_NULO;
            }
        }
        a->len = i + 1;
        a->datos[i] = v;
        forja_arreglo_tag_poner(a, i, tag);
        return;
    }
    a->datos[i] = v;
    forja_arreglo_tag_poner(a, i, tag);
}

/* `forja_mapa_obtener_dinamico` se define más abajo: la clave de un mapa llega
 * aquí como un i64 y el registro de tags dice si es un Texto. */
int64_t forja_mapa_obtener_dinamico(void *pm, int64_t clave);

/* `v[i]`: arreglo → su casilla, mapa → su entrada, texto → el carácter, otra
 * cosa → `nulo`. La clave viaja en el i64: el registro de tags dice si es un
 * Texto (un mapa que devuelve un nativo se indexa con `datos["clave"]`). */
/* Caja `{tag, bits}` de la casilla `i` de un arreglo, o NULL si la casilla es un
 * escalar (así el llamador usa los bits crudos y la aritmética sigue andando).
 * Lo usa `variable a, b = f()` cuando `f` devuelve `-> auto`. */
void *forja_arreglo_caja(void *pv, int64_t i) {
    ForjaArreglo *a = (ForjaArreglo *)pv;
    if (!a || i < 0 || i >= a->len) return NULL;
    int64_t tag = a->tags ? a->tags[i] : 0;
    if (tag == FORJA_VALOR_ESCALAR) return NULL;
    return forja_caja_nueva(tag, a->datos[i]);
}

int64_t forja_indice_dinamico(void *v, int64_t i) {
    switch (forja_tag_de(v)) {
        case FORJA_T_ARREGLO:
            return forja_arreglo_obtener(v, i);
        case FORJA_T_MAPA:
            return forja_mapa_obtener_dinamico(v, i);
        case FORJA_T_TEXTO:
            return (int64_t)(intptr_t)forja_texto_indice((const char *)v, i);
        default:
            return 0;
    }
}

/* `longitud(v)`: arreglo → longitud, texto → strlen, otra cosa → 0. */
int64_t forja_longitud_dinamica(void *v) {
    switch (forja_tag_de(v)) {
        case FORJA_T_ARREGLO:
            return forja_arreglo_longitud(v);
        case FORJA_T_TEXTO:
            return forja_longitud((const char *)v);
        default:
            return 0;
    }
}

void forja_imprimir_arreglo(void *pv);
void forja_imprimir_mapa(void *pm);
char *forja_arreglo_a_texto(void *pv);
static void forja_imprimir_valor(int64_t valor, int64_t tag);
static char *forja_valor_a_texto(int64_t valor, int64_t tag);

/* `escribir(v)` cuando el tipo del slot es una suposición. */
void forja_imprimir_dinamico(void *v) {
    switch (forja_tag_de(v)) {
        case FORJA_T_NULO:
            forja_imprimir_nulo();
            return;
        case FORJA_T_CANAL:
            forja_imprimir_texto("[<CanalEmisor>,<CanalReceptor>]");
            return;
        case FORJA_T_ARREGLO:
            forja_imprimir_arreglo(v);
            return;
        case FORJA_T_MAPA:
            forja_imprimir_mapa(v);
            return;
        case FORJA_T_CAJA: {
            const int64_t *c = (const int64_t *)v;
            forja_imprimir_valor(c[1], c[0]);
            return;
        }
        case FORJA_T_TEXTO:
            forja_imprimir_texto((const char *)v);
            return;
        default:
            forja_imprimir_entero((int64_t)(intptr_t)v);
    }
}

/* `"" + v` cuando el tipo del slot es una suposición. */
/* `a_codigo(c)`: codigo Unicode del primer caracter de `s` (0 si esta vacio).
 * `a_caracter(n)`: el texto UTF-8 de ese codigo. */
int64_t forja_a_codigo(const char *s) {
    if (!s || !*s) return 0;
    const unsigned char *p = (const unsigned char *)s;
    if (p[0] < 0x80) return p[0];
    if ((p[0] & 0xE0) == 0xC0) return ((p[0] & 0x1F) << 6) | (p[1] & 0x3F);
    if ((p[0] & 0xF0) == 0xE0)
        return ((p[0] & 0x0F) << 12) | ((p[1] & 0x3F) << 6) | (p[2] & 0x3F);
    if ((p[0] & 0xF8) == 0xF0)
        return ((p[0] & 0x07) << 18) | ((p[1] & 0x3F) << 12) | ((p[2] & 0x3F) << 6) |
               (p[3] & 0x3F);
    return 0;
}

char *forja_a_caracter(int64_t codigo) {
    char *r = forja_texto_alloc(8);
    uint32_t c = (uint32_t)codigo;
    if (c < 0x80) {
        r[0] = (char)c;
        r[1] = 0;
    } else if (c < 0x800) {
        r[0] = (char)(0xC0 | (c >> 6));
        r[1] = (char)(0x80 | (c & 0x3F));
        r[2] = 0;
    } else if (c < 0x10000) {
        r[0] = (char)(0xE0 | (c >> 12));
        r[1] = (char)(0x80 | ((c >> 6) & 0x3F));
        r[2] = (char)(0x80 | (c & 0x3F));
        r[3] = 0;
    } else {
        r[0] = (char)(0xF0 | (c >> 18));
        r[1] = (char)(0x80 | ((c >> 12) & 0x3F));
        r[2] = (char)(0x80 | ((c >> 6) & 0x3F));
        r[3] = (char)(0x80 | (c & 0x3F));
        r[4] = 0;
    }
    return r;
}

/* `reemplazar(texto, viejo, nuevo)`: todas las apariciones, como el `replace`
 * de Rust que usa la VM. */
char *forja_reemplazar(const char *s, const char *viejo, const char *nuevo) {
    if (!s) return forja_dup("nulo");
    if (!viejo || !*viejo) return forja_dup(s);
    if (!nuevo) nuevo = "";
    size_t ls = strlen(s), lv = strlen(viejo), ln = strlen(nuevo);
    size_t apariciones = 0;
    const char *p = s;
    while ((p = strstr(p, viejo)) != NULL) {
        apariciones++;
        p += lv;
    }
    if (!apariciones) return forja_dup(s);
    char *r = forja_texto_alloc((int64_t)(ls - apariciones * lv + apariciones * ln + 1));
    char *o = r;
    const char *i = s;
    const char *encontrado;
    while ((encontrado = strstr(i, viejo)) != NULL) {
        size_t tramo = (size_t)(encontrado - i);
        memcpy(o, i, tramo);
        o += tramo;
        memcpy(o, nuevo, ln);
        o += ln;
        i = encontrado + lv;
    }
    strcpy(o, i);
    return r;
}

char *forja_mapa_a_texto(void *pm);

char *forja_a_texto_dinamico(void *v) {
    switch (forja_tag_de(v)) {
        case FORJA_T_NULO:
            return forja_dup("nulo");
        case FORJA_T_CANAL:
            return forja_dup("[<CanalEmisor>,<CanalReceptor>]");
        case FORJA_T_ARREGLO:
            return forja_arreglo_a_texto(v);
        case FORJA_T_MAPA:
            return forja_mapa_a_texto(v);
        case FORJA_T_CAJA: {
            const int64_t *c = (const int64_t *)v;
            return forja_valor_a_texto(c[1], c[0]);
        }
        case FORJA_T_TEXTO:
            return forja_dup((const char *)v);
        default:
            return forja_a_texto((int64_t)(intptr_t)v);
    }
}

/* Imprime un arreglo como `[1,2,3]` / `[a,b]`. Cada casilla se imprime por su
 * tag: un arreglo es heterogéneo y el `tipo` declarado puede no describirlo
 * (`mapa(numeros, f)` que devuelve textos, casillas con `nulo`). */
void forja_imprimir_dinamico(void *v);

void forja_imprimir_arreglo(void *pv) {
    ForjaArreglo *a = (ForjaArreglo *)pv;
    fputc('[', stdout);
    if (a) {
        for (int64_t i = 0; i < a->len; i++) {
            if (i) fputc(',', stdout);
            forja_imprimir_valor(a->datos[i], a->tags ? a->tags[i] : 0);
        }
    }
    fputc(']', stdout);
}

/* Repr de un arreglo como Texto (para concatenar): mismo formato que la
 * impresión y que la VM — `[64,34,90]` / `[a,b]` / `[{"k":v}]`. Cada casilla va
 * por su tag, como en `forja_imprimir_arreglo`. */
char *forja_arreglo_a_texto(void *pv) {
    ForjaArreglo *a = (ForjaArreglo *)pv;
    if (!a) return forja_dup("nulo");
    char **partes = (char **)forja_alloc((a->len > 0 ? a->len : 1) * (int64_t)sizeof(char *));
    int64_t n = 3; /* corchetes y NUL, más una coma de más */
    for (int64_t i = 0; i < a->len; i++) {
        partes[i] = forja_valor_a_texto(a->datos[i], a->tags ? a->tags[i] : 0);
        n += (int64_t)strlen(partes[i]) + 1;
    }
    char *r = forja_texto_alloc(n);
    char *p = r;
    *p++ = '[';
    for (int64_t i = 0; i < a->len; i++) {
        if (i) *p++ = ',';
        size_t l = strlen(partes[i]);
        memcpy(p, partes[i], l);
        p += l;
    }
    *p++ = ']';
    *p = '\0';
    return r;
}

/* Reserva capacidad para `n` elementos (no cambia la longitud). */
void forja_reservar(void *pv, int64_t n) {
    ForjaArreglo *a = (ForjaArreglo *)pv;
    if (!a) return;
    forja_arreglo_crecer(a, n);
}

/* Crecimiento fallible compartido por `intentar_reservar`/`intentar_empujar`. */
static int forja_intentar_asegurar_cap(ForjaArreglo *a, int64_t n) {
    if (n <= a->cap) return 1;
    int64_t vieja = a->cap;
    int64_t cap = vieja ? vieja : 4;
    while (cap < n) {
        int64_t siguiente = cap * 3;
        cap = siguiente > cap ? siguiente : n;
    }
    int64_t *d = (int64_t *)realloc((void *)a->datos, (size_t)cap * sizeof(int64_t));
    if (!d) return 0;
    a->datos = d;
    if (a->tags) {
        uint8_t *t = (uint8_t *)realloc((void *)a->tags, (size_t)cap);
        if (!t) return 0;
        memset(t + vieja, 0, (size_t)(cap - vieja));
        a->tags = t;
    }
    a->cap = cap;
    return 1;
}

/* `arreglo.intentar_reservar(n)`: como `reservar`, pero devuelve 0 si el SO
 * niega la memoria (no aborta). Lo usa `std/colecciones.reservar_seguro`. */
int64_t forja_intentar_reservar(void *pv, int64_t n) {
    ForjaArreglo *a = (ForjaArreglo *)pv;
    if (!a || n < 0) return 0;
    return forja_intentar_asegurar_cap(a, n);
}

/* `arreglo.intentar_empujar(valor)`: como `empujar`, pero devuelve 0 si el SO
 * niega la memoria (no aborta). Lo usa `std/colecciones.agregar_seguro`. */
int64_t forja_intentar_empujar(void *pv, int64_t v, int64_t tag) {
    ForjaArreglo *a = (ForjaArreglo *)pv;
    if (!a) return 0;
    if (a->len >= a->cap && !forja_intentar_asegurar_cap(a, a->len + 1)) return 0;
    if (tag != 0 && !a->tags) {
        uint8_t *t = (uint8_t *)calloc((size_t)(a->cap > 0 ? a->cap : 4), 1);
        if (!t) return 0;
        a->tags = t;
    }
    a->datos[a->len] = v;
    if (a->tags) a->tags[a->len] = (uint8_t)tag;
    a->len++;
    return 1;
}

/* `arreglo.intentar_fijar(i, valor)`: como `arr[i] = valor`, pero devuelve 0
 * si el SO niega la memoria (no aborta). Lo usa `std/colecciones.fijar_seguro`. */
int64_t forja_intentar_fijar(void *pv, int64_t i, int64_t v, int64_t tag) {
    ForjaArreglo *a = (ForjaArreglo *)pv;
    if (!a || i < 0) return 0;
    if (i >= a->len) {
        int64_t habia = a->len;
        if (i >= a->cap && !forja_intentar_asegurar_cap(a, i + 1)) return 0;
        if (a->tags || i > habia) {
            if (!a->tags) {
                uint8_t *t = (uint8_t *)calloc((size_t)(a->cap > 0 ? a->cap : 4), 1);
                if (!t) return 0;
                a->tags = t;
            }
            for (int64_t k = habia; k < i; k++) {
                a->datos[k] = 0;
                a->tags[k] = (uint8_t)FORJA_VALOR_NULO;
            }
        }
        a->len = i + 1;
        a->datos[i] = v;
        if (tag != 0 && !a->tags) {
            uint8_t *t = (uint8_t *)calloc((size_t)(a->cap > 0 ? a->cap : 4), 1);
            if (!t) return 0;
            a->tags = t;
        }
        if (a->tags) a->tags[i] = (uint8_t)tag;
        return 1;
    }
    a->datos[i] = v;
    if (tag != 0 && !a->tags) {
        uint8_t *t = (uint8_t *)calloc((size_t)(a->cap > 0 ? a->cap : 4), 1);
        if (!t) return 0;
        a->tags = t;
    }
    if (a->tags) a->tags[i] = (uint8_t)tag;
    return 1;
}

/* Las casillas internas del runtime (pares, campos, filas) no llevan tag: se
 * deciden por el valor, como antes de los tags por casilla. */
void forja_empujar(void *pv, int64_t v) { forja_empujar_tag(pv, v, 0); }

void forja_empujar_tag(void *pv, int64_t v, int64_t tag) {
    ForjaArreglo *a = (ForjaArreglo *)pv;
    if (!a) return;
    forja_arreglo_crecer(a, a->len + 1);
    a->datos[a->len] = v;
    forja_arreglo_tag_poner(a, a->len, tag);
    a->len++;
}

/* ── mapas ────────────────────────────────────────────────────────────── */
/* Tabla abierta (linear probing) con dos espacios de claves: enteras y texto.
 * `m[1]` y `m["1"]` son claves distintas (en la VM son la misma porque la clave
 * siempre es String). Las claves de texto se guardan por puntero (el texto vive
 * en el heap del programa, que no se libera). */
typedef struct {
    union {
        int64_t clave;
        const char *clave_texto;
    };
    int64_t valor;
} ForjaPar;

#define PAR_META_USADO 1u
#define PAR_META_TEXTO 2u
static inline uint8_t par_meta(int texto, int64_t tag) {
    return (uint8_t)(PAR_META_USADO | (texto ? PAR_META_TEXTO : 0u) |
                     (((uint32_t)tag & 7u) << 2));
}
static inline int64_t par_tag(uint8_t m) { return (int64_t)((m >> 2) & 7u); }
static inline uint8_t par_meta_tag(uint8_t m, int64_t tag) {
    return (uint8_t)((m & 3u) | (((uint32_t)tag & 7u) << 2));
}

typedef struct {
    ForjaPar *tabla;
    uint8_t *meta;
    int64_t cap;
    int64_t len;
} ForjaMapa;
/* Caché chica de tablas cap=16 (mapas JSON/parseo cortos): evita calloc/free
 * por cada documento temporalmente vivo. */
typedef struct {
    ForjaPar *tabla;
    uint8_t *meta;
} ForjaMapaBuf;
#define FORJA_MAPA_CACHE_N 512
static ForjaMapaBuf forja_mapa_cache[FORJA_MAPA_CACHE_N];
static int64_t forja_mapa_cache_usados = 0;

static int64_t forja_hash_i64(int64_t x) {
    uint64_t h = (uint64_t)x * 0x9E3779B97F4A7C15ull;
    h ^= h >> 29;
    return (int64_t)h;
}

static int64_t forja_hash_texto(const char *s) {
    uint64_t h = 1469598103934665603ull;
    for (; s && *s; s++) {
        h ^= (unsigned char)*s;
        h *= 1099511628211ull;
    }
    return (int64_t)h;
}

void *forja_mapa_nuevo(void) {
    ForjaMapa *m = (ForjaMapa *)forja_alloc((int64_t)sizeof(ForjaMapa));
    m->cap = 16;
    m->len = 0;
    if (forja_mapa_cache_usados > 0) {
        ForjaMapaBuf b = forja_mapa_cache[--forja_mapa_cache_usados];
        m->tabla = b.tabla;
        m->meta = b.meta;
        memset(m->tabla, 0, 16 * sizeof(ForjaPar));
        memset(m->meta, 0, 16);
    } else {
        m->tabla = (ForjaPar *)calloc(16, sizeof(ForjaPar));
        m->meta = (uint8_t *)calloc(16, 1);
        if (!m->tabla || !m->meta) {
            fputs("forja: sin memoria\n", stderr);
            exit(1);
        }
    }
    forja_gc_marcar(m, FORJA_GC_REGISTRADO);
    forja_registrar(m, FORJA_T_MAPA);
    return m;
}

int64_t forja_mapa_longitud(void *pm) {
    ForjaMapa *m = (ForjaMapa *)pm;
    return m ? m->len : 0;
}

static int64_t forja_mapa_slot(ForjaMapa *m, int64_t hash, int64_t clave, const char *texto) {
    int64_t i = (int64_t)((uint64_t)hash & (uint64_t)(m->cap - 1));
    for (;;) {
        uint8_t meta = m->meta[i];
        if (!(meta & PAR_META_USADO)) return i;
        ForjaPar *p = &m->tabla[i];
        if (clave >= 0 && !(meta & PAR_META_TEXTO) && p->clave == clave) return i;
        if (texto && (meta & PAR_META_TEXTO) && strcmp(p->clave_texto, texto) == 0) return i;
        i = (i + 1) & (m->cap - 1);
    }
}

static void forja_mapa_crecer(ForjaMapa *m) {
    ForjaPar *vieja = m->tabla;
    uint8_t *vieja_meta = m->meta;
    int64_t vieja_cap = m->cap;
    m->cap *= 2;
    m->tabla = (ForjaPar *)calloc((size_t)m->cap, sizeof(ForjaPar));
    m->meta = (uint8_t *)calloc((size_t)m->cap, 1);
    if (!m->tabla || !m->meta) {
        fputs("forja: sin memoria\n", stderr);
        exit(1);
    }
    m->len = 0;
    for (int64_t i = 0; i < vieja_cap; i++) {
        uint8_t meta = vieja_meta[i];
        if (!(meta & PAR_META_USADO)) continue;
        const char *kt = (meta & PAR_META_TEXTO) ? vieja[i].clave_texto : NULL;
        int64_t d = forja_mapa_slot(m, kt ? forja_hash_texto(kt)
                                          : forja_hash_i64(vieja[i].clave),
                                   kt ? -1 : vieja[i].clave, kt);
        m->tabla[d] = vieja[i];
        m->meta[d] = meta;
        m->len++;
    }
    if (vieja_cap == 16 && forja_mapa_cache_usados < FORJA_MAPA_CACHE_N) {
        forja_mapa_cache[forja_mapa_cache_usados].tabla = vieja;
        forja_mapa_cache[forja_mapa_cache_usados].meta = vieja_meta;
        forja_mapa_cache_usados++;
    } else {
        free(vieja);
        free(vieja_meta);
    }
}

void forja_mapa_fijar_i64(void *pm, int64_t clave, int64_t valor, int64_t tag) {
    ForjaMapa *m = (ForjaMapa *)pm;
    if (!m) return;
    if ((m->len + 1) * 4 > m->cap * 3) forja_mapa_crecer(m);
    int64_t d = forja_mapa_slot(m, forja_hash_i64(clave), clave, NULL);
    if (!(m->meta[d] & PAR_META_USADO)) {
        m->meta[d] = par_meta(0, 0);
        m->tabla[d].clave = clave;
        m->len++;
    }
    m->tabla[d].valor = valor;
    m->meta[d] = par_meta_tag(m->meta[d], tag);
}

int64_t forja_mapa_obtener_i64(void *pm, int64_t clave) {
    ForjaMapa *m = (ForjaMapa *)pm;
    if (!m || m->len == 0) return 0;
    int64_t d = forja_mapa_slot(m, forja_hash_i64(clave), clave, NULL);
    return (m->meta[d] & PAR_META_USADO) ? m->tabla[d].valor : 0;
}

void forja_mapa_fijar_texto(void *pm, const char *clave, int64_t valor, int64_t tag) {
    ForjaMapa *m = (ForjaMapa *)pm;
    if (!m) return;
    if ((m->len + 1) * 4 > m->cap * 3) forja_mapa_crecer(m);
    int64_t d = forja_mapa_slot(m, forja_hash_texto(clave), -1, clave);
    if (!(m->meta[d] & PAR_META_USADO)) {
        m->meta[d] = par_meta(1, 0);
        m->tabla[d].clave_texto = clave;
        m->len++;
    }
    m->tabla[d].valor = valor;
    m->meta[d] = par_meta_tag(m->meta[d], tag);
}

/* Crecimiento fallible de mapa: no muta el mapa si falla la asignación. */
static int forja_mapa_intentar_crecer(ForjaMapa *m) {
    int64_t nueva_cap = m->cap * 2;
    ForjaPar *nueva = (ForjaPar *)calloc((size_t)nueva_cap, sizeof(ForjaPar));
    uint8_t *nueva_meta = (uint8_t *)calloc((size_t)nueva_cap, 1);
    if (!nueva || !nueva_meta) {
        free(nueva);
        free(nueva_meta);
        return 0;
    }
    ForjaPar *vieja = m->tabla;
    uint8_t *vieja_meta = m->meta;
    int64_t vieja_cap = m->cap;
    m->tabla = nueva;
    m->meta = nueva_meta;
    m->cap = nueva_cap;
    m->len = 0;
    for (int64_t i = 0; i < vieja_cap; i++) {
        uint8_t meta = vieja_meta[i];
        if (!(meta & PAR_META_USADO)) continue;
        const char *kt = (meta & PAR_META_TEXTO) ? vieja[i].clave_texto : NULL;
        int64_t d = forja_mapa_slot(m, kt ? forja_hash_texto(kt) : forja_hash_i64(vieja[i].clave),
                                   kt ? -1 : vieja[i].clave, kt);
        m->tabla[d] = vieja[i];
        m->meta[d] = meta;
        m->len++;
    }
    if (vieja_cap == 16 && forja_mapa_cache_usados < FORJA_MAPA_CACHE_N) {
        forja_mapa_cache[forja_mapa_cache_usados].tabla = vieja;
        forja_mapa_cache[forja_mapa_cache_usados].meta = vieja_meta;
        forja_mapa_cache_usados++;
    } else {
        free(vieja);
        free(vieja_meta);
    }
    return 1;
}

static int64_t forja_mapa_intentar_poner(ForjaMapa *m, int64_t clave, int64_t valor,
                                         int64_t tag, int es_texto) {
    if (!m) return 0;
    const char *ks = es_texto ? (const char *)(intptr_t)clave : NULL;
    int64_t hash = es_texto ? forja_hash_texto(ks) : forja_hash_i64(clave);
    int64_t d = forja_mapa_slot(m, hash, es_texto ? -1 : clave, ks);
    if (!(m->meta[d] & PAR_META_USADO) && (m->len + 1) * 4 > m->cap * 3) {
        if (!forja_mapa_intentar_crecer(m)) return 0;
        d = forja_mapa_slot(m, hash, es_texto ? -1 : clave, ks);
    }
    if (!(m->meta[d] & PAR_META_USADO)) {
        m->meta[d] = par_meta(es_texto ? 1 : 0, 0);
        if (es_texto) {
            m->tabla[d].clave_texto = ks;
        } else {
            m->tabla[d].clave = clave;
        }
        m->len++;
    }
    m->tabla[d].valor = valor;
    m->meta[d] = par_meta_tag(m->meta[d], tag);
    return 1;
}

/* `mapa.intentar_fijar(clave, valor)`: como `mapa[clave] = valor`, pero
 * devuelve 0 si el SO niega memoria (no aborta). Clave entera o Texto. */
int64_t forja_intentar_fijar_mapa(void *pm, int64_t clave, int64_t valor, int64_t tag) {
    return forja_mapa_intentar_poner((ForjaMapa *)pm, clave, valor, tag, 0);
}

int64_t forja_intentar_fijar_mapa_texto(void *pm, const char *clave, int64_t valor, int64_t tag) {
    return forja_mapa_intentar_poner((ForjaMapa *)pm, (int64_t)(intptr_t)clave, valor, tag, 1);
}

/* Versión dinámica para contenedores sin tipo estático (parámetro sin anotar):
 * decide mapa vs arreglo por el tag del objeto y texto vs entero por el tag de
 * la clave. */
int64_t forja_intentar_fijar_contenedor(void *p, int64_t clave, int64_t valor, int64_t tag) {
    if (forja_tag_de(p) == FORJA_T_MAPA) {
        int es_texto = forja_tag_de((void *)(intptr_t)clave) == FORJA_T_TEXTO;
        return forja_mapa_intentar_poner((ForjaMapa *)p, clave, valor, tag, es_texto);
    }
    return forja_intentar_fijar(p, clave, valor, tag);
}

int64_t forja_mapa_obtener_texto(void *pm, const char *clave) {
    ForjaMapa *m = (ForjaMapa *)pm;
    if (!m || m->len == 0) return 0;
    int64_t d = forja_mapa_slot(m, forja_hash_texto(clave), -1, clave);
    return (m->meta[d] & PAR_META_USADO) ? m->tabla[d].valor : 0;
}

#endif

/* ── GC conservador de la arena ──────────────────────────────────────── */
/* Reclama textos, arreglos, mapas y objetos de la arena que ya no son
 * alcanzables desde la pila, los registros, los globales del programa o los
 * bloques grandes. Se desactiva en cuanto se lanza un hilo: escanear pilas de
 * otros hilos exige suspenderlos y para los programas de un hilo el beneficio
 * es el mismo. */
static void **forja_gc_pila = NULL;
static size_t forja_gc_pila_n = 0, forja_gc_pila_cap = 0;

static ForjaObjCab *forja_gc_cabecera(const void *p) {
    uintptr_t x = (uintptr_t)p;
    if (!forja_bloques_n) return NULL;
    size_t lo = 0, hi = forja_bloques_n;
    while (lo < hi) {
        size_t mid = lo + (hi - lo) / 2;
        if ((uintptr_t)forja_bloques_orden[mid]->inicio <= x) lo = mid + 1;
        else hi = mid;
    }
    if (lo == 0) return NULL;
    ForjaBloque *b = forja_bloques_orden[lo - 1];
    uintptr_t ini = (uintptr_t)b->inicio;
    uintptr_t fin = ini + (uintptr_t)b->usado;
    if (x <= ini + 15 || x >= fin) return NULL;
    ForjaObjCab *h = (ForjaObjCab *)(x - FORJA_GC_CAB);
    if ((h->estado & FORJA_GC_MAGIA_BITS) != FORJA_GC_MAGIA) return NULL;
    uint32_t tam = (h->estado & FORJA_GC_GRANDE) ? h->tam : (h->tam & FORJA_GC_TAM_MASK);
    if (tam == 0 || (tam & 7U) != 0 || x + (uintptr_t)tam > fin) return NULL;
    return h;
}

static void forja_gc_empujar(void *p) {
    if (!p || (int64_t)(intptr_t)p == FORJA_NULO) return;
    uintptr_t x = (uintptr_t)p;
    if (x < forja_arena_min_visible || x >= forja_arena_max_visible) return;
    ForjaObjCab *h = forja_gc_cabecera(p);
    if (!h || (h->estado & FORJA_GC_LIBRE) || (h->estado & FORJA_GC_MARCA)) return;
    h->estado |= FORJA_GC_MARCA;
    if (forja_gc_pila_n == forja_gc_pila_cap) {
        size_t cap = forja_gc_pila_cap ? forja_gc_pila_cap * 2 : 256;
        void **np = (void **)realloc(forja_gc_pila, cap * sizeof(void *));
        if (!np) {
            fputs("forja: sin memoria\n", stderr);
            exit(1);
        }
        forja_gc_pila = np;
        forja_gc_pila_cap = cap;
    }
    forja_gc_pila[forja_gc_pila_n++] = p;
}

static void forja_gc_marcar_palabras(const char *inicio, int64_t bytes) {
    for (int64_t off = 0; off + 8 <= bytes; off += 8) {
        uintptr_t w = 0;
        memcpy(&w, inicio + off, sizeof w);
        forja_gc_empujar((void *)w);
    }
}

static void forja_gc_escanear_pila(const char *desde, const char *hasta) {
    uintptr_t a = (uintptr_t)desde, b = (uintptr_t)hasta;
    if (a > b) { uintptr_t t = a; a = b; b = t; }
    a &= ~(uintptr_t)7;
    for (uintptr_t q = a; q + 8 <= b; q += 8) {
        uintptr_t w = 0;
        memcpy(&w, (const void *)q, sizeof w);
        forja_gc_empujar((void *)w);
    }
}

static void forja_gc_procesar(void) {
    while (forja_gc_pila_n) {
        char *p = (char *)forja_gc_pila[--forja_gc_pila_n];
        ForjaObjCab *h = forja_gc_cabecera(p);
        if (!h) continue;
        if (h->estado & FORJA_GC_TEXTO) continue;
        int64_t tag = (h->estado & FORJA_GC_REGISTRADO) ? forja_tag_registrado(p) : 0;
        if (tag == FORJA_T_TEXTO) continue;
#ifndef FORJA_RT_MIN
        if (tag == FORJA_T_ARREGLO) {
            ForjaArreglo *a = (ForjaArreglo *)p;
            if (a->datos) {
                for (int64_t i = 0; i < a->len; i++) {
                    forja_gc_empujar((void *)(intptr_t)a->datos[i]);
                }
            }
            continue;
        }
        if (tag == FORJA_T_MAPA) {
            ForjaMapa *m = (ForjaMapa *)p;
            if (m->tabla) {
                for (int64_t i = 0; i < m->cap; i++) {
                    uint8_t meta = m->meta[i];
                    if (!(meta & PAR_META_USADO)) continue;
                    if (meta & PAR_META_TEXTO) {
                        forja_gc_empujar((void *)m->tabla[i].clave_texto);
                    }
                    forja_gc_empujar((void *)(intptr_t)m->tabla[i].valor);
                }
            }
            continue;
        }
#endif
        uint32_t tam = (h->estado & FORJA_GC_GRANDE) ? h->tam : (h->tam & FORJA_GC_TAM_MASK);
        forja_gc_marcar_palabras(p, (int64_t)tam);
    }
}

/* Libera memoria externa a la arena que posee un arreglo/mapa muerto. */
static void forja_gc_liberar_recursos(void *payload, int64_t tag) {
#ifdef FORJA_RT_MIN
    (void)payload;
    (void)tag;
#else
    if (tag == FORJA_T_MAPA) {
        ForjaMapa *m = (ForjaMapa *)payload;
        if (m->cap == 16 && m->tabla && m->meta && forja_mapa_cache_usados < FORJA_MAPA_CACHE_N) {
            forja_mapa_cache[forja_mapa_cache_usados].tabla = m->tabla;
            forja_mapa_cache[forja_mapa_cache_usados].meta = m->meta;
            forja_mapa_cache_usados++;
        } else {
            free(m->tabla);
            free(m->meta);
        }
        m->tabla = NULL;
        m->meta = NULL;
    } else if (tag == FORJA_T_ARREGLO) {
        ForjaArreglo *a = (ForjaArreglo *)payload;
        if (a->datos && a->cap <= FORJA_ARREGLO_CACHE_CAP) {
            *(int64_t **)a->datos = forja_arr_cache[a->cap];
            forja_arr_cache[a->cap] = a->datos;
        } else {
            free(a->datos);
        }
        free(a->tags);
        a->datos = NULL;
        a->tags = NULL;
    }
#endif
}

static int forja_gc_cmp_bloque(const void *a, const void *b) {
    const ForjaBloque *ba = *(const ForjaBloque *const *)a;
    const ForjaBloque *bb = *(const ForjaBloque *const *)b;
    uintptr_t ia = (uintptr_t)ba->inicio, ib = (uintptr_t)bb->inicio;
    return ia < ib ? -1 : (ia > ib ? 1 : 0);
}

static void forja_gc_recolectar(void) {
    if (forja_gc_activo) return;
    forja_gc_activo = 1;
    if (forja_bloques_sucios) {
        qsort(forja_bloques_orden, forja_bloques_n, sizeof(ForjaBloque *), forja_gc_cmp_bloque);
        forja_bloques_sucios = 0;
    }
    forja_gc_pila_n = 0;
    /* registros de la CPU que setjmp guarda en el frame actual */
#ifdef _WIN32
    CONTEXT regs;
    RtlCaptureContext(&regs);
#else
    jmp_buf regs;
    setjmp(regs);
#endif
    forja_gc_escanear_pila((const char *)&regs, (const char *)&regs + sizeof regs);
    /* pila activa: desde este frame hasta el fondo de @forja_init */
    char marca;
    /* En Windows se escanea hasta el tope real de la pila (TEB.StackBase):
     * el alloca de `@main` puede quedar por debajo de otros locales vivos. */
#if defined(_WIN32) && (defined(_M_X64) || defined(__x86_64__))
    {
        uintptr_t base = (uintptr_t)__readgsqword(8);
        if (base > (uintptr_t)&marca) forja_gc_escanear_pila(&marca, (const char *)base);
    }
#else
    if (forja_gc_fondo_pila) {
        forja_gc_escanear_pila(&marca, (const char *)forja_gc_fondo_pila);
    }
#endif
    for (int i = 0; i < 256; i++) forja_gc_empujar((void *)forja_texto_cache[i]);
    /* globales del programa (punteros a variables de nivel superior) */
    for (size_t i = 0; i < forja_gc_raices_n; i++) {
        uintptr_t w = 0;
        memcpy(&w, forja_gc_raices[i], sizeof w);
        forja_gc_empujar((void *)w);
    }
    /* bloques grandes: nunca se liberan, pero sus hijos deben sobrevivir */
    for (ForjaBloque *b = arena_bloques; b; b = b->sig) {
        if (b->es_arena) continue;
        if (b->usado <= 16) continue;
        forja_gc_marcar_palabras(b->inicio + 16, b->usado - 16);
    }
    forja_gc_procesar();
    /* Barrido en dos pasadas: contar vivos por bloque, liberar bloques de
     * arena completamente muertos al SO, y reconstruir free lists sólo con
     * los bloques que quedan. */
    int64_t vivos_bytes = 0, total_arena = 0;
    for (ForjaBloque *b = arena_bloques; b; b = b->sig) {
        if (!b->es_arena) {
            if (b->usado >= 16) {
                ForjaObjCab *h = (ForjaObjCab *)(b->inicio + 8);
                if ((h->estado & FORJA_GC_MAGIA_BITS) == FORJA_GC_MAGIA) {
                    h->estado &= ~FORJA_GC_MARCA;
                }
            }
            continue;
        }
        total_arena += b->usado;
        b->vivos = 0;
        int64_t off = 8;
        while (off + 8 <= b->usado) {
            ForjaObjCab *h = (ForjaObjCab *)(b->inicio + off);
            if ((h->estado & FORJA_GC_MAGIA_BITS) != FORJA_GC_MAGIA) break;
            int64_t tam = (int64_t)(h->tam & FORJA_GC_TAM_MASK);
            int64_t paso = FORJA_GC_CAB + tam;
            if (tam == 0 || off + paso > b->usado) break;
            if (!(h->estado & FORJA_GC_LIBRE) && (h->estado & FORJA_GC_MARCA)) {
                b->vivos++;
                vivos_bytes += tam;
            }
            off += paso;
        }
    }
    memset(forja_gc_libres_chico, 0, sizeof forja_gc_libres_chico);
    forja_gc_libres_grande = NULL;
    ForjaBloque **pp = &arena_bloques;
    while (*pp) {
        ForjaBloque *b = *pp;
        if (b->es_arena && b->vivos == 0) {
            // Desregistrar arreglos/mapas/cajas del bloque antes de liberarlo.
            int64_t off = 8;
            while (off + 8 <= b->usado) {
                ForjaObjCab *h = (ForjaObjCab *)(b->inicio + off);
                if ((h->estado & FORJA_GC_MAGIA_BITS) != FORJA_GC_MAGIA) break;
                int64_t tam = (int64_t)(h->tam & FORJA_GC_TAM_MASK);
                int64_t paso = FORJA_GC_CAB + tam;
                if (tam == 0 || off + paso > b->usado) break;
                if (!(h->estado & FORJA_GC_LIBRE) && (h->estado & FORJA_GC_REGISTRADO)) {
                    char *payload = b->inicio + off + FORJA_GC_CAB;
                    int64_t tag = forja_tag_registrado(payload);
                    if (tag) {
                        forja_gc_liberar_recursos(payload, tag);
                        forja_reg_quitar(payload);
                    }
                }
                off += paso;
            }
            if (arena_actual && arena_actual >= b->inicio && arena_actual < b->fin) {
                arena_actual = NULL;
                arena_restante = 0;
                arena_bloque_actual = NULL;
            }
            *pp = b->sig;
            free(b->inicio);
            free(b);
            continue;
        }
        if (b->es_arena) {
            int64_t off = 8;
            while (off + 8 <= b->usado) {
                ForjaObjCab *h = (ForjaObjCab *)(b->inicio + off);
                if ((h->estado & FORJA_GC_MAGIA_BITS) != FORJA_GC_MAGIA) break;
                int64_t tam = (int64_t)(h->tam & FORJA_GC_TAM_MASK);
                int64_t paso = FORJA_GC_CAB + tam;
                if (tam == 0 || off + paso > b->usado) break;
                if (!(h->estado & FORJA_GC_LIBRE)) {
                    if (h->estado & FORJA_GC_MARCA) {
                        h->estado &= ~FORJA_GC_MARCA;
                    } else {
                        char *payload = b->inicio + off + FORJA_GC_CAB;
                        if (h->estado & FORJA_GC_REGISTRADO) {
                            int64_t tag = forja_tag_registrado(payload);
                            if (tag) {
                                forja_gc_liberar_recursos(payload, tag);
                                forja_reg_quitar(payload);
                            }
                        }
                        forja_gc_guardar_libre(h, payload);
                    }
                }
                off += paso;
            }
        }
        pp = &b->sig;
    }
    /* Reconstruir el índice ordenado y el rango visible de la arena. */
    forja_bloques_n = 0;
    arena_min = 0;
    arena_max = 0;
    arena_ultimo = NULL;
    for (ForjaBloque *b = arena_bloques; b; b = b->sig) {
        if (forja_bloques_n == forja_bloques_cap) {
            size_t cap = forja_bloques_cap ? forja_bloques_cap * 2 : 64;
            ForjaBloque **na = (ForjaBloque **)realloc(forja_bloques_orden, cap * sizeof(ForjaBloque *));
            if (!na) {
                fputs("forja: sin memoria\n", stderr);
                exit(1);
            }
            forja_bloques_orden = na;
            forja_bloques_cap = cap;
        }
        forja_bloques_orden[forja_bloques_n++] = b;
        if (b->es_arena) {
            uintptr_t ini = (uintptr_t)b->inicio, fin = (uintptr_t)b->fin;
            if (!arena_min || ini < arena_min) arena_min = ini;
            if (fin > arena_max) arena_max = fin;
        }
    }
    forja_bloques_sucios = 1;
    forja_arena_min_visible = arena_min;
    forja_arena_max_visible = arena_max;
    /* Si casi todo lo asignado sigue vivo (listas/AST masivos), desactivar
     * evita reescanear cientos de MB (O(n²)); si hay basura, el umbral crece
     * con lo vivo para que el costo amortizado sea lineal. */
    if (total_arena > 0 && vivos_bytes * 2 >= total_arena) {
        forja_gc_umbral = INT64_MAX;
    } else {
        int64_t siguiente = vivos_bytes > (INT64_MAX / 8) ? INT64_MAX : vivos_bytes * 8;
        forja_gc_umbral = siguiente > FORJA_GC_UMBRAL_MIN ? siguiente : FORJA_GC_UMBRAL_MIN;
    }
    forja_gc_activo = 0;
}

/* Lo llama el `main` generado cuando `memoria: sin_gc`. */
void forja_memoria_sin_gc(void) { forja_gc_apagado = 1; }

/* Lo llama el `main` generado cuando `memoria: arena`. */
void forja_memoria_arena(void) {
    forja_gc_modo_arena = 1;
    forja_gc_apagado = 1;
}

/* `_memoria_fin_solicitud()`: con `memoria: arena`, hace un GC completo y
 * devuelve al SO los bloques de arena que quedaron vacíos. En los demás modos
 * no hace nada (devuelve 0), así el servidor HTTP puede llamarla siempre. */
int64_t forja_memoria_fin_solicitud(void) {
    if (!forja_gc_modo_arena) return 0;
    int antes = forja_gc_apagado;
    forja_gc_apagado = 0;
    forja_gc_pendiente = 0;
    forja_gc_recolectar();
    forja_gc_apagado = antes;
    return 1;
}

static void forja_gc_paso(void) {
    if (forja_gc_apagado || !forja_gc_listo || forja_gc_activo || forja_gc_bloqueado) return;
    forja_gc_pendiente = 0;
    forja_gc_recolectar();
}


#ifndef FORJA_RT_MIN
/* Clave de mapa decidida por el **valor**, no por el slot: la VM indexa con el
 * valor del momento. `m[partes[i][0]] = v` llega como los bits de un Texto en
 * un slot Entero; guardarlo con `fijar_i64` dejaba la clave como número y la
 * entrada se perdía (`fusionar` de std/colecciones, ejemplo `732`). */
void forja_mapa_fijar_dinamico(void *pm, int64_t clave, int64_t valor, int64_t tag) {
    if (forja_tag_de((void *)(intptr_t)clave) == FORJA_T_TEXTO)
        forja_mapa_fijar_texto(pm, (const char *)(intptr_t)clave, valor, tag);
    else
        forja_mapa_fijar_i64(pm, clave, valor, tag);
}

/* ¿`v` es de verdad un texto? El tag de una casilla puede decir TEXTO por una
 * inferencia estática (arreglo marcado «de textos» que guarda enteros): se cree
 * al registro, que es quien sabe qué punteros son textos. */
static int forja_valor_es_texto(int64_t v) {
    return v && forja_tag_de((void *)(intptr_t)v) == FORJA_T_TEXTO;
}

/* Texto de un valor de casilla segun su tag (es lo que imprime la VM). */
static char *forja_valor_a_texto(int64_t valor, int64_t tag) {
    switch (tag) {
        case FORJA_VALOR_TEXTO:
            if (forja_valor_es_texto(valor)) return forja_dup((const char *)(intptr_t)valor);
            return forja_a_texto_dinamico((void *)(intptr_t)valor);
        case FORJA_VALOR_NULO:
            return forja_dup("nulo");
        case FORJA_VALOR_BOOL:
            return forja_booleano_a_texto(valor);
        case FORJA_VALOR_DEC: {
            double d;
            memcpy(&d, &valor, sizeof d);
            return forja_decimal_a_texto(d);
        }
        default:
            return forja_a_texto_dinamico((void *)(intptr_t)valor);
    }
}

/* Imprime una casilla de mapa segun su tag (la VM imprime `verdadero`, `1.5`
 * y `nulo`; los bits de un double no valen como i64 para `forja_tag_de`). */
static void forja_imprimir_valor(int64_t valor, int64_t tag) {
    switch (tag) {
        case FORJA_VALOR_TEXTO:
            if (!forja_valor_es_texto(valor)) {
                forja_imprimir_dinamico((void *)(intptr_t)valor);
                return;
            }
            fputs((const char *)(intptr_t)valor, stdout);
            return;
        case FORJA_VALOR_NULO:
            fputs("nulo", stdout);
            return;
        case FORJA_VALOR_BOOL:
            fputs(valor ? "verdadero" : "falso", stdout);
            return;
        case FORJA_VALOR_DEC: {
            double d;
            memcpy(&d, &valor, sizeof d);
            fputs(forja_decimal_a_texto(d), stdout);
            return;
        }
        default:
            forja_imprimir_dinamico((void *)(intptr_t)valor);
    }
}

/* `c[k] = v` sin saber si `c` es mapa o arreglo (receptor sin tipo estático):
 * lo decide el tag del contenedor. */
/* `a == b` cuando uno de los lados no tiene tipo estático: en runtime puede ser
 * un texto (la casilla de un mapa) o un número. Texto contra texto compara el
 * contenido; texto contra número da falso, como la VM. */
int64_t forja_igual_dinamico(int64_t a, int64_t b) {
    int texto_a = forja_tag_de((void *)(intptr_t)a) == FORJA_T_TEXTO;
    int texto_b = forja_tag_de((void *)(intptr_t)b) == FORJA_T_TEXTO;
    if (texto_a && texto_b) {
        return forja_texto_igual((const char *)(intptr_t)a, (const char *)(intptr_t)b);
    }
    if (!texto_a && !texto_b) return a == b;
    return 0;
}

/* `a < b` cuando un lado no tiene tipo estático: -1/0/1 si son comparables
 * (dos textos, o dos números); 2 si no (texto contra número: la VM da falso). */
int64_t forja_comparar_dinamico(int64_t a, int64_t b) {
    int texto_a = forja_tag_de((void *)(intptr_t)a) == FORJA_T_TEXTO;
    int texto_b = forja_tag_de((void *)(intptr_t)b) == FORJA_T_TEXTO;
    if (texto_a && texto_b) {
        /* -1/0/1: el valor 2 es el centinela de "no comparable" que espera el IR. */
        int64_t r = forja_texto_orden((const char *)(intptr_t)a, (const char *)(intptr_t)b);
        return r < 0 ? -1 : (r > 0 ? 1 : 0);
    }
    if (!texto_a && !texto_b) return a < b ? -1 : (a > b ? 1 : 0);
    return 2;
}

void forja_contenedor_fijar(void *c, int64_t clave, int64_t valor, int64_t tag) {
    if (forja_tag_de(c) == FORJA_T_MAPA) {
        forja_mapa_fijar_dinamico(c, clave, valor, tag);
    } else {
        forja_arreglo_fijar(c, clave, valor, tag);
    }
}

int64_t forja_mapa_obtener_dinamico(void *pm, int64_t clave) {
    if (forja_tag_de((void *)(intptr_t)clave) == FORJA_T_TEXTO)
        return forja_mapa_obtener_texto(pm, (const char *)(intptr_t)clave);
    return forja_mapa_obtener_i64(pm, clave);
}

#ifndef FORJA_RT_MIN
/* `m[clave]` como texto: si la casilla guarda un Texto se devuelve tal cual, si
 * guarda un número se formatea. Es lo que imprime la VM. */
char *forja_mapa_valor_a_texto_i64(void *pm, int64_t clave) {
    ForjaMapa *m = (ForjaMapa *)pm;
    if (!m || !m->len) return forja_dup("nulo");
    int64_t d = forja_mapa_slot(m, forja_hash_i64(clave), clave, NULL);
    if (!(m->meta[d] & PAR_META_USADO)) return forja_dup("nulo");
    return forja_valor_a_texto(m->tabla[d].valor, par_tag(m->meta[d]));
}

char *forja_mapa_valor_a_texto_texto(void *pm, const char *clave) {
    ForjaMapa *m = (ForjaMapa *)pm;
    if (!m || !m->len) return forja_dup("nulo");
    int64_t d = forja_mapa_slot(m, forja_hash_texto(clave), -1, clave);
    if (!(m->meta[d] & PAR_META_USADO)) return forja_dup("nulo");
    return forja_valor_a_texto(m->tabla[d].valor, par_tag(m->meta[d]));
}

/* `c[k]` como texto cuando el contenedor no tiene tipo estático (mapa por
 * tag, arreglo, texto): es lo que imprime la VM, con el tag de la casilla. */
char *forja_indice_a_texto_dinamico(void *v, int64_t i) {
    switch (forja_tag_de(v)) {
        case FORJA_T_MAPA:
            if (forja_tag_de((void *)(intptr_t)i) == FORJA_T_TEXTO) {
                return forja_mapa_valor_a_texto_texto(v, (const char *)(intptr_t)i);
            }
            return forja_mapa_valor_a_texto_i64(v, i);
        case FORJA_T_ARREGLO: {
            ForjaArreglo *a = (ForjaArreglo *)v;
            if (!a || i < 0 || i >= a->len) return forja_dup("nulo");
            return forja_valor_a_texto(a->datos[i], a->tags ? a->tags[i] : 0);
        }
        case FORJA_T_TEXTO:
            return forja_dup(forja_texto_indice((const char *)v, i));
        default:
            return forja_dup("nulo");
    }
}

#endif

/* Entero de un valor de casilla segun su tag (`a_entero(m[k])`). */
static int64_t forja_valor_a_entero(int64_t valor, int64_t tag) {
    switch (tag) {
        case FORJA_VALOR_TEXTO:
            return forja_a_entero((const char *)(intptr_t)valor);
        case FORJA_VALOR_NULO:
            return 0;
        case FORJA_VALOR_BOOL:
            return valor ? 1 : 0;
        case FORJA_VALOR_DEC: {
            double d;
            memcpy(&d, &valor, sizeof d);
            return (int64_t)d;
        }
        default:
            return valor;
    }
}

int64_t forja_mapa_valor_a_entero_i64(void *pm, int64_t clave) {
    ForjaMapa *m = (ForjaMapa *)pm;
    if (!m || !m->len) return 0;
    int64_t d = forja_mapa_slot(m, forja_hash_i64(clave), clave, NULL);
    if (!(m->meta[d] & PAR_META_USADO)) return 0;
    return forja_valor_a_entero(m->tabla[d].valor, par_tag(m->meta[d]));
}

int64_t forja_mapa_valor_a_entero_texto(void *pm, const char *clave) {
    ForjaMapa *m = (ForjaMapa *)pm;
    if (!m || !m->len) return 0;
    int64_t d = forja_mapa_slot(m, forja_hash_texto(clave), -1, clave);
    if (!(m->meta[d] & PAR_META_USADO)) return 0;
    return forja_valor_a_entero(m->tabla[d].valor, par_tag(m->meta[d]));
}

int64_t forja_indice_a_entero_dinamico(void *v, int64_t i) {
    switch (forja_tag_de(v)) {
        case FORJA_T_MAPA:
            if (forja_tag_de((void *)(intptr_t)i) == FORJA_T_TEXTO) {
                return forja_mapa_valor_a_entero_texto(v, (const char *)(intptr_t)i);
            }
            return forja_mapa_valor_a_entero_i64(v, i);
        case FORJA_T_ARREGLO: {
            ForjaArreglo *a = (ForjaArreglo *)v;
            if (!a || i < 0 || i >= a->len) return 0;
            return forja_valor_a_entero(a->datos[i], a->tags ? a->tags[i] : 0);
        }
        default:
            return 0;
    }
}

#ifndef FORJA_RT_MIN
#endif

/* ── closures dinámicas ──────────────────────────────────────────────── */
#define FORJA_CLOSURE_MAGIA 0x464F524A41434C4FULL /* "FORJACLO" */
int64_t forja_es_closure(void *p) {
    uintptr_t x = (uintptr_t)p;
    if (!p || x < forja_arena_min_visible || x >= forja_arena_max_visible) return 0;
    if (!forja_en_arena(p)) return 0;
    uint64_t m = 0;
    memcpy(&m, (const char *)p + 16, sizeof m);
    return m == FORJA_CLOSURE_MAGIA ? 1 : 0;
}

/* ── canales e hilos ──────────────────────────────────────────────────── */
/* Canal MPSC simétrico: una cola FIFO con mutex + condición. El emisor y el
 * receptor son el mismo puntero (lo que simplifica `variable e, r = canal()`). */
#ifdef _WIN32
typedef CRITICAL_SECTION ForjaMutex;
typedef CONDITION_VARIABLE ForjaCond;
static void forja_mutex_init(ForjaMutex *m) { InitializeCriticalSection(m); }
static void forja_mutex_lock(ForjaMutex *m) { EnterCriticalSection(m); }
static void forja_mutex_unlock(ForjaMutex *m) { LeaveCriticalSection(m); }
static void forja_cond_init(ForjaCond *c) { InitializeConditionVariable(c); }
static void forja_cond_wait(ForjaCond *c, ForjaMutex *m) { SleepConditionVariableCS(c, m, INFINITE); }
static void forja_cond_signal(ForjaCond *c) { WakeConditionVariable(c); }
#else
#include <pthread.h>
typedef pthread_mutex_t ForjaMutex;
typedef pthread_cond_t ForjaCond;
static void forja_mutex_init(ForjaMutex *m) { pthread_mutex_init(m, NULL); }
static void forja_mutex_lock(ForjaMutex *m) { pthread_mutex_lock(m); }
static void forja_mutex_unlock(ForjaMutex *m) { pthread_mutex_unlock(m); }
static void forja_cond_init(ForjaCond *c) { pthread_cond_init(c, NULL); }
static void forja_cond_wait(ForjaCond *c, ForjaMutex *m) { pthread_cond_wait(c, m); }
static void forja_cond_signal(ForjaCond *c) { pthread_cond_signal(c); }
#endif

typedef struct ForjaNodo {
    int64_t valor;
    struct ForjaNodo *sig;
} ForjaNodo;

typedef struct {
    ForjaMutex mutex;
    ForjaCond cond;
    ForjaNodo *cabeza;
    ForjaNodo *cola;
} ForjaCanal;

/* Los canales llevan una cabecera con una magia que no puede salir de un
 * texto Forja (UTF-8 valido nunca empieza con 0xFF): asi `forja_tag_de`
 * distingue un canal de un texto sin una tabla por instancia. */
void *forja_canal_nuevo(void) {
    char *base = (char *)forja_alloc((int64_t)(16 + sizeof(ForjaCanal)));
    uint64_t magia = FORJA_CANAL_MAGIA;
    memcpy(base, &magia, sizeof magia);
    ForjaCanal *c = (ForjaCanal *)(base + 16);
    forja_mutex_init(&c->mutex);
    forja_cond_init(&c->cond);
    c->cabeza = NULL;
    c->cola = NULL;
    return c;
}

void forja_canal_enviar(void *pc, int64_t valor) {
    ForjaCanal *c = (ForjaCanal *)pc;
    if (!c) return;
    ForjaNodo *n = (ForjaNodo *)forja_alloc((int64_t)sizeof(ForjaNodo));
    n->valor = valor;
    n->sig = NULL;
    forja_mutex_lock(&c->mutex);
    if (c->cola) {
        c->cola->sig = n;
    } else {
        c->cabeza = n;
    }
    c->cola = n;
    forja_cond_signal(&c->cond);
    forja_mutex_unlock(&c->mutex);
}

int64_t forja_canal_recibir(void *pc) {
    ForjaCanal *c = (ForjaCanal *)pc;
    if (!c) return 0;
    forja_mutex_lock(&c->mutex);
    while (!c->cabeza) {
        forja_cond_wait(&c->cond, &c->mutex);
    }
    ForjaNodo *n = c->cabeza;
    c->cabeza = n->sig;
    if (!c->cabeza) c->cola = NULL;
    forja_mutex_unlock(&c->mutex);
    return n->valor;
}

/* Saca un valor del canal sin bloquear: 1 si habia algo, 0 si no. Es el cuerpo
 * de `forja_canal_intentar`, que lo necesita sin la ambiguedad «0 = vacio». */
static int forja_canal_sacar(ForjaCanal *c, int64_t *valor) {
    if (!c) return 0;
    int sacado = 0;
    forja_mutex_lock(&c->mutex);
    ForjaNodo *n = c->cabeza;
    if (n) {
        c->cabeza = n->sig;
        if (!c->cabeza) c->cola = NULL;
        if (valor) *valor = n->valor;
        sacado = 1;
    }
    forja_mutex_unlock(&c->mutex);
    return sacado;
}

/* Intenta recibir sin bloquear: 0 si no hay nada (la VM devuelve nulo). */
int64_t forja_canal_intentar(void *pc) {
    int64_t valor = 0;
    forja_canal_sacar((ForjaCanal *)pc, &valor);
    return valor;
}

/* `esperar(ms)` esta definida mas abajo: se adelanta el prototipo. */
void forja_esperar(int64_t ms);

/* `seleccionar`: sondea los canales en orden cada 1 ms y devuelve el indice del
 * primero que tenga un valor (0-based), o -1 si no hubo ninguno. El valor ya
 * extraido se deja en `*valor`: sacarlo aca y no en un `recibir` posterior evita
 * que otro hilo se lo lleve entre el sondeo y la recepcion (con tres
 * trabajadores sobre el mismo `rx`, ese `recibir` se colgaria para siempre).
 * `espera_ms`: -1 no esperar (`otro`), 0 esperar siempre, >0 esperar como
 * maximo esos ms (`tiempo`). Mismo contrato que la nativa de la VM
 * (`_seleccionar_canales`). */
int64_t forja_seleccionar(void **canales, int64_t n, int64_t espera_ms,
                          int64_t *valor) {
    if (!canales || n <= 0) return -1;
    int64_t inicio = forja_tiempo_ms();
    for (;;) {
        for (int64_t i = 0; i < n; i++) {
            if (forja_canal_sacar((ForjaCanal *)canales[i], valor)) return i;
        }
        if (espera_ms < 0) return -1;
        if (espera_ms > 0 && forja_tiempo_ms() - inicio >= espera_ms) return -1;
        forja_esperar(1);
    }
}

/* Lanza `fn(entorno, indice)` en un hilo del sistema y devuelve un handle para
 * `forja_hilo_unir`. El cuerpo del hilo devuelve sus bits como `int64_t`
 * (`retornar x` dentro de `hilo { … }`). */
typedef int64_t (*ForjaHiloFn)(void *entorno, int64_t indice);

typedef struct {
#ifdef _WIN32
    HANDLE hilo;
#else
    pthread_t hilo;
    int lanzado;
#endif
    ForjaHiloFn fn;
    void *entorno;
    int64_t valor;
} ForjaHilo;

/* Registro de handles vivos: `unir(x)` sobre algo que no es un hilo (la VM no
 * tiene concurrencia real y devuelve el valor tal cual) no debe desreferenciar
 * un puntero cualquiera (`async_await/basico`: `suma(1, 2).unir()`). */
#define FORJA_MAX_HILOS 4096
static ForjaHilo *forja_hilos_reg[FORJA_MAX_HILOS];
static int forja_hilos_n = 0;
static ForjaMutex forja_hilos_mutex;
static int forja_hilos_mutex_listo = 0;

static void forja_hilo_registrar(ForjaHilo *h) {
    if (!forja_hilos_mutex_listo) {
        forja_mutex_init(&forja_hilos_mutex);
        forja_hilos_mutex_listo = 1;
    }
    forja_mutex_lock(&forja_hilos_mutex);
    if (forja_hilos_n < FORJA_MAX_HILOS) forja_hilos_reg[forja_hilos_n++] = h;
    forja_mutex_unlock(&forja_hilos_mutex);
}

static ForjaHilo *forja_hilo_buscar(void *hilo) {
    ForjaHilo *encontrado = NULL;
    if (!forja_hilos_mutex_listo) return NULL;
    forja_mutex_lock(&forja_hilos_mutex);
    for (int i = 0; i < forja_hilos_n; i++) {
        if ((void *)forja_hilos_reg[i] == hilo) {
            encontrado = forja_hilos_reg[i];
            break;
        }
    }
    forja_mutex_unlock(&forja_hilos_mutex);
    return encontrado;
}

#ifdef _WIN32
static DWORD WINAPI forja_hilo_trampoline(LPVOID p) {
    ForjaHilo *h = (ForjaHilo *)p;
    h->valor = h->fn(h->entorno, 0);
    return 0;
}
void *forja_hilo_lanzar(void *fn, void *entorno) {
    forja_gc_bloqueado = 1;
    forja_multihilo = 1;
    /* Fuera de la arena: un handle no es un texto ni un arreglo, y el registro
     * de tags lo clasificaria como texto por caer en un bloque de la arena. */
    ForjaHilo *h = (ForjaHilo *)malloc(sizeof(ForjaHilo));
    if (!h) return NULL;
    h->fn = (ForjaHiloFn)fn;
    h->entorno = entorno;
    h->valor = 0;
    h->hilo = CreateThread(NULL, 0, forja_hilo_trampoline, h, 0, NULL);
    forja_hilo_registrar(h);
    return h;
}
int64_t forja_hilo_unir(void *hilo) {
    ForjaHilo *h = forja_hilo_buscar(hilo);
    if (!h) return (int64_t)(intptr_t)hilo;
    if (h->hilo) {
        WaitForSingleObject(h->hilo, INFINITE);
        CloseHandle(h->hilo);
        h->hilo = NULL;
    }
    return h->valor;
}
#else
static void *forja_hilo_trampoline_posix(void *p) {
    ForjaHilo *h = (ForjaHilo *)p;
    h->valor = h->fn(h->entorno, 0);
    return NULL;
}
void *forja_hilo_lanzar(void *fn, void *entorno) {
    forja_gc_bloqueado = 1;
    forja_multihilo = 1;
    /* Fuera de la arena: un handle no es un texto ni un arreglo, y el registro
     * de tags lo clasificaria como texto por caer en un bloque de la arena. */
    ForjaHilo *h = (ForjaHilo *)malloc(sizeof(ForjaHilo));
    if (!h) return NULL;
    h->fn = (ForjaHiloFn)fn;
    h->entorno = entorno;
    h->valor = 0;
    h->lanzado = pthread_create(&h->hilo, NULL, forja_hilo_trampoline_posix, h) == 0;
    forja_hilo_registrar(h);
    return h;
}
int64_t forja_hilo_unir(void *hilo) {
    ForjaHilo *h = forja_hilo_buscar(hilo);
    if (!h) return (int64_t)(intptr_t)hilo;
    if (h->lanzado) {
        pthread_join(h->hilo, NULL);
        h->lanzado = 0;
    }
    return h->valor;
}
#endif

#ifndef FORJA_RT_MIN
#endif

/* ── sockets (TCP cliente y UDP) ──────────────────────────────────────── */
/* Contrato de `forja-native` (`native_registry/sockets.rs`), traducido a lo que
 * se puede hacer sin excepciones: -1 donde la VM lanza error y texto vacío al
 * cerrar el peer o al vencer el timeout. El handle es un índice a la tabla de
 * abajo, igual que `socket_reservar` en la VM, y **no** vive en la arena: un
 * socket no es un texto ni un arreglo y el registro de tags lo clasificaric
 * mal (mismo motivo que `forja_hilo_lanzar`). */
#define FORJA_MAX_SOCKETS 128
static int forja_b64_valor(unsigned char c);

#ifdef _WIN32
typedef SOCKET ForjaDescriptor;
typedef int ForjaSockLen;
#define FORJA_DESCRIPTOR_INVALIDO INVALID_SOCKET
#else
typedef int ForjaDescriptor;
typedef socklen_t ForjaSockLen;
#define FORJA_DESCRIPTOR_INVALIDO (-1)
#endif

typedef struct {
    ForjaDescriptor fd;
    int64_t conectado;
    char local[64];
    char remota[64];
    void *tls;      /* SSL* de OpenSSL cargado dinámicamente */
    void *tls_ctx;  /* SSL_CTX* */
} ForjaSocket;

static ForjaSocket forja_sockets[FORJA_MAX_SOCKETS];
static int forja_sockets_listos = 0;

/* `WSAStartup` una sola vez (`sockets_listos`). Si dos hilos llegan juntos en
 * la primera conexión, ambos lo llaman: es una llamada con cuenta de
 * referencias, así que repetirla no hace daño. */
static void forja_socket_init(void) {
    if (forja_sockets_listos) return;
    for (int64_t i = 0; i < FORJA_MAX_SOCKETS; i++) {
        forja_sockets[i].fd = FORJA_DESCRIPTOR_INVALIDO;
        forja_sockets[i].conectado = 0;
    }
#ifdef _WIN32
    WSADATA datos;
    WSAStartup(MAKEWORD(2, 2), &datos);
#endif
    forja_sockets_listos = 1;
}

/* Handle → socket; NULL si no es un handle vivo. */
static ForjaSocket *forja_socket_de(int64_t handle) {
    forja_socket_init();
    if (handle < 1 || handle > FORJA_MAX_SOCKETS) return NULL;
    ForjaSocket *s = &forja_sockets[handle - 1];
    return s->fd == FORJA_DESCRIPTOR_INVALIDO ? NULL : s;
}

/* Slot libre (handle = índice + 1) o -1 si la tabla está llena. */
static int64_t forja_socket_libre(void) {
    forja_socket_init();
    for (int64_t i = 0; i < FORJA_MAX_SOCKETS; i++) {
        if (forja_sockets[i].fd == FORJA_DESCRIPTOR_INVALIDO) return i + 1;
    }
    return -1;
}

static int forja_socket_ultimo_error(void) {
#ifdef _WIN32
    return WSAGetLastError();
#else
    return errno;
#endif
}

/* Errores que la VM trata como «no hay datos»: `_socket_recibir` devuelve "". */
static int forja_socket_error_benigno(int error) {
#ifdef _WIN32
    return error == WSAEWOULDBLOCK || error == WSAETIMEDOUT ||
           error == WSAECONNRESET || error == WSAECONNABORTED;
#else
    return error == EAGAIN || error == EWOULDBLOCK || error == ETIMEDOUT ||
           error == ECONNRESET || error == ECONNABORTED || error == EPIPE;
#endif
}

static int forja_socket_en_progreso(int error) {
#ifdef _WIN32
    return error == WSAEWOULDBLOCK;
#else
    return error == EINPROGRESS || error == EWOULDBLOCK || error == EAGAIN;
#endif
}

static void forja_socket_cerrar_fd(ForjaDescriptor fd) {
#ifdef _WIN32
    closesocket(fd);
#else
    close(fd);
#endif
}

/* `ms` <= 0 = sin límite, como `_socket_fijar_timeout(x, 0)` en la VM. */
static void forja_socket_timeout(ForjaDescriptor fd, int64_t ms) {
#ifdef _WIN32
    DWORD espera = (DWORD)(ms > 0 ? ms : 0);
    setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, (const char *)&espera, (int)sizeof espera);
    setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, (const char *)&espera, (int)sizeof espera);
#else
    struct timeval espera;
    espera.tv_sec = (time_t)(ms > 0 ? ms / 1000 : 0);
    espera.tv_usec = (suseconds_t)(ms > 0 ? (ms % 1000) * 1000 : 0);
    setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &espera, sizeof espera);
    setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &espera, sizeof espera);
#endif
}

/* `connect` no respeta `SO_SNDTIMEO` en Windows: se conecta sin bloquear y se
 * espera con `select`, así una IP que no contesta no cuelga el programa (la VM
 * usa `connect_timeout` de 3 s). 0 si conectó. */
static int forja_socket_conectar(ForjaDescriptor fd, const struct sockaddr *dir,
                                 int largo, int64_t ms) {
    if (ms > 0) {
#ifdef _WIN32
        u_long modo = 1;
        if (ioctlsocket(fd, FIONBIO, &modo) != 0) return -1;
#else
        int banderas = fcntl(fd, F_GETFL, 0);
        if (banderas < 0 || fcntl(fd, F_SETFL, banderas | O_NONBLOCK) < 0) return -1;
#endif
    }
    int conectado = connect(fd, dir, largo) == 0;
    if (!conectado && ms > 0 && forja_socket_en_progreso(forja_socket_ultimo_error())) {
        fd_set escritura;
        FD_ZERO(&escritura);
        FD_SET(fd, &escritura);
        struct timeval espera;
        espera.tv_sec = (long)(ms / 1000);
        espera.tv_usec = (long)((ms % 1000) * 1000);
#ifdef _WIN32
        int listos = select(0, NULL, &escritura, NULL, &espera);
#else
        int listos = select(fd + 1, NULL, &escritura, NULL, &espera);
#endif
        int error = 0;
        ForjaSockLen largo_error = (ForjaSockLen)sizeof error;
        if (listos > 0 &&
            getsockopt(fd, SOL_SOCKET, SO_ERROR, (char *)&error, &largo_error) == 0 &&
            error == 0) {
            conectado = 1;
        }
    }
    if (ms > 0) {
#ifdef _WIN32
        u_long modo = 0;
        ioctlsocket(fd, FIONBIO, &modo);
#else
        int banderas = fcntl(fd, F_GETFL, 0);
        if (banderas >= 0) fcntl(fd, F_SETFL, banderas & ~O_NONBLOCK);
#endif
    }
    return conectado ? 0 : -1;
}

/* `ip:puerto` como el `Display` de `SocketAddr` de la VM (`[::1]:80`). */
static void forja_socket_direccion(ForjaDescriptor fd, int remota, char *salida) {
    struct sockaddr_storage dir;
    ForjaSockLen largo = (ForjaSockLen)sizeof dir;
    salida[0] = '\0';
    int ok = remota ? getpeername(fd, (struct sockaddr *)&dir, &largo)
                    : getsockname(fd, (struct sockaddr *)&dir, &largo);
    if (ok != 0) return;
    char host[48];
    char puerto[16];
    if (getnameinfo((struct sockaddr *)&dir, largo, host, (ForjaSockLen)sizeof host,
                    puerto, (ForjaSockLen)sizeof puerto,
                    NI_NUMERICHOST | NI_NUMERICSERV) != 0) {
        return;
    }
    if (strchr(host, ':')) {
        snprintf(salida, 64, "[%s]:%s", host, puerto);
    } else {
        snprintf(salida, 64, "%s:%s", host, puerto);
    }
}

/* `_socket_tcp_conectar(direccion, puerto)`: handle o -1. */
int64_t forja_socket_tcp_conectar(const char *direccion, int64_t puerto) {
    forja_socket_init();
    if (!direccion || puerto < 1 || puerto > 65535) return -1;
    char servicio[16];
    snprintf(servicio, sizeof servicio, "%lld", (long long)puerto);
    struct addrinfo pistas;
    memset(&pistas, 0, sizeof pistas);
    pistas.ai_family = AF_UNSPEC;
    pistas.ai_socktype = SOCK_STREAM;
    struct addrinfo *res = NULL;
    if (getaddrinfo(direccion, servicio, &pistas, &res) != 0) return -1;
    int64_t handle = -1;
    for (struct addrinfo *a = res; a && handle < 0; a = a->ai_next) {
        ForjaDescriptor fd = socket(a->ai_family, a->ai_socktype, a->ai_protocol);
        if (fd == FORJA_DESCRIPTOR_INVALIDO) continue;
        if (forja_socket_conectar(fd, a->ai_addr, (int)a->ai_addrlen, 3000) != 0) {
            forja_socket_cerrar_fd(fd);
            continue;
        }
        int64_t libre = forja_socket_libre();
        if (libre < 0) {
            forja_socket_cerrar_fd(fd);
            break;
        }
        ForjaSocket *s = &forja_sockets[libre - 1];
        s->fd = fd;
        s->conectado = 1;
        /* La VM deja 3 s de lectura/escritura al conectar. */
        forja_socket_timeout(fd, 3000);
        forja_socket_direccion(fd, 0, s->local);
        forja_socket_direccion(fd, 1, s->remota);
        handle = libre;
    }
    freeaddrinfo(res);
    return handle;
}

/* `_socket_tcp_escuchar(puerto, backlog)`: listener en 0.0.0.0. Devuelve el
 * handle (>=1) o -1 si el puerto está ocupado o no se puede abrir. */
int64_t forja_socket_tcp_escuchar(int64_t puerto, int64_t backlog) {
    forja_socket_init();
    if (puerto < 1 || puerto > 65535) return -1;
    ForjaDescriptor fd = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
    if (fd == FORJA_DESCRIPTOR_INVALIDO) return -1;
    /* Sin SO_REUSEADDR: la VM (TcpListener::bind de Rust) tampoco lo pone en
     * Windows, así que un puerto ocupado falla igual en las dos rutas. */
    struct sockaddr_in dir;
    memset(&dir, 0, sizeof dir);
    dir.sin_family = AF_INET;
    dir.sin_addr.s_addr = htonl(INADDR_ANY);
    dir.sin_port = htons((unsigned short)puerto);
    if (bind(fd, (struct sockaddr *)&dir, (int)sizeof dir) != 0) {
        forja_socket_cerrar_fd(fd);
        return -1;
    }
    if (listen(fd, (int)(backlog > 0 ? backlog : 128)) != 0) {
        forja_socket_cerrar_fd(fd);
        return -1;
    }
    int64_t libre = forja_socket_libre();
    if (libre < 0) {
        forja_socket_cerrar_fd(fd);
        return -1;
    }
    ForjaSocket *s = &forja_sockets[libre - 1];
    s->fd = fd;
    /* Un listener cuenta como «activo» para `cerrar`/`activo`; `enviar` sobre
     * él falla con error de socket, como en la VM. */
    s->conectado = 1;
    forja_socket_direccion(fd, 0, s->local);
    s->remota[0] = '\0';
    return libre;
}

/* `_socket_aceptar(servidor)`: acepta una conexion del listener y devuelve su
 * handle (>=1) o -1 si falla / no hay conexiones. Timeout de 3 s como la VM. */
int64_t forja_socket_aceptar(int64_t handle) {
    ForjaSocket *s = forja_socket_de(handle);
    if (!s || !s->conectado) return -1;
    struct sockaddr_storage dir;
    ForjaSockLen largo = (ForjaSockLen)sizeof dir;
    ForjaDescriptor fd = accept(s->fd, (struct sockaddr *)&dir, &largo);
    if (fd == FORJA_DESCRIPTOR_INVALIDO) return -1;
    int64_t libre = forja_socket_libre();
    if (libre < 0) {
        forja_socket_cerrar_fd(fd);
        return -1;
    }
    ForjaSocket *c = &forja_sockets[libre - 1];
    c->fd = fd;
    c->conectado = 1;
    forja_socket_timeout(fd, 3000);
    forja_socket_direccion(fd, 0, c->local);
    forja_socket_direccion(fd, 1, c->remota);
    return libre;
}

/* `_socket_aceptar_timeout(servidor, ms)`: espera hasta `ms` con select y
 * acepta; devuelve -1 si no hubo conexión (el servidor revisa apagado). */
int64_t forja_socket_aceptar_timeout(int64_t handle, int64_t ms) {
    ForjaSocket *s = forja_socket_de(handle);
    if (!s || !s->conectado) return -1;
    if (ms > 0) {
        fd_set lectura;
        FD_ZERO(&lectura);
        FD_SET(s->fd, &lectura);
        struct timeval espera;
        espera.tv_sec = (time_t)(ms / 1000);
        espera.tv_usec = (long)((ms % 1000) * 1000);
#ifdef _WIN32
        int listos = select(0, &lectura, NULL, NULL, &espera);
#else
        int listos = select(s->fd + 1, &lectura, NULL, NULL, &espera);
#endif
        if (listos <= 0) return -1;
    }
    return forja_socket_aceptar(handle);
}

/* Apagado ordenado: Ctrl+C/SIGINT/SIGTERM marcan la bandera; el servidor
 * sale de `_socket_aceptar_timeout` en <=200 ms y cierra el listener. */
static volatile int forja_apagado_solicitado = 0;
#ifdef _WIN32
static BOOL WINAPI forja_manejador_apagado_consola(DWORD tipo) {
    if (tipo == CTRL_C_EVENT || tipo == CTRL_BREAK_EVENT ||
        tipo == CTRL_CLOSE_EVENT || tipo == CTRL_LOGOFF_EVENT ||
        tipo == CTRL_SHUTDOWN_EVENT) {
        forja_apagado_solicitado = 1;
        return TRUE;
    }
    return FALSE;
}
#else
static void forja_manejador_apagado(int senal) {
    (void)senal;
    forja_apagado_solicitado = 1;
}
#endif
void forja_senal_instalar_apagado(void) {
    forja_apagado_solicitado = 0;
#ifdef _WIN32
    SetConsoleCtrlHandler(forja_manejador_apagado_consola, TRUE);
#else
    signal(SIGINT, forja_manejador_apagado);
    signal(SIGTERM, forja_manejador_apagado);
#endif
}
int64_t forja_senal_apagado(void) { return forja_apagado_solicitado ? 1 : 0; }

/* ── TLS mínimo (AOT): OpenSSL cargado en runtime (dlopen/LoadLibrary).
 * En macOS se usa Secure Transport del sistema (sin OpenSSL): la identidad
 * (certificado + clave PEM) se importa a un keychain temporal por proceso. */
static int forja_pin_coincide(const char *pin, const unsigned char *md, unsigned len);
#ifdef __APPLE__
#include <Security/SecureTransport.h>
#include <Security/Security.h>
#include <CoreFoundation/CoreFoundation.h>
#include <CommonCrypto/CommonDigest.h>
static SecIdentityRef forja_st_identidad = NULL;
static char forja_st_cert_ruta[1024] = "";
static char forja_st_key_ruta[1024] = "";
static int forja_st_keychains = 0;

static CFDataRef forja_st_leer_archivo(const char *ruta) {
    FILE *f = fopen(ruta, "rb");
    if (!f) return NULL;
    if (fseek(f, 0, SEEK_END) != 0) { fclose(f); return NULL; }
    long n = ftell(f);
    if (n < 0 || fseek(f, 0, SEEK_SET) != 0) { fclose(f); return NULL; }
    unsigned char *buf = (unsigned char *)malloc((size_t)n + 1);
    if (!buf) { fclose(f); return NULL; }
    size_t leidos = fread(buf, 1, (size_t)n, f);
    fclose(f);
    if (leidos != (size_t)n) { free(buf); return NULL; }
    CFDataRef d = CFDataCreate(NULL, buf, (CFIndex)n);
    free(buf);
    return d;
}

static int forja_tls_cargar_st(const char *cert, const char *key) {
    if (forja_st_identidad && strcmp(forja_st_cert_ruta, cert) == 0 &&
        strcmp(forja_st_key_ruta, key) == 0) return 1;
    if (forja_st_identidad) {
        CFRelease(forja_st_identidad);
        forja_st_identidad = NULL;
    }
    CFDataRef dcert = forja_st_leer_archivo(cert);
    CFDataRef dkey = forja_st_leer_archivo(key);
    if (!dcert || !dkey) {
        if (dcert) CFRelease(dcert);
        if (dkey) CFRelease(dkey);
        return 0;
    }
    char ruta[256];
    snprintf(ruta, sizeof ruta, "/tmp/forja_tls_%ld_%d.keychain",
             (long)getpid(), ++forja_st_keychains);
    SecKeychainRef kc = NULL;
    OSStatus st = SecKeychainCreate(ruta, 0, "", false, NULL, &kc);
    if (st != noErr || !kc) {
        CFRelease(dcert);
        CFRelease(dkey);
        return 0;
    }
    SecKeychainUnlock(kc, 0, "", true);
    SecCertificateRef cert_ref = NULL;
    SecExternalFormat formato = kSecFormatPEMSequence;
    SecExternalItemType tipo = kSecItemTypeCertificate;
    CFArrayRef items = NULL;
    st = SecItemImport(dcert, NULL, &formato, &tipo, 0, NULL, kc, &items);
    if (st == noErr && items && CFArrayGetCount(items) > 0) {
        CFTypeRef it = CFArrayGetValueAtIndex(items, 0);
        if (CFGetTypeID(it) == SecCertificateGetTypeID()) {
            cert_ref = (SecCertificateRef)CFRetain(it);
        }
    }
    if (items) CFRelease(items);
    items = NULL;
    formato = kSecFormatPEMSequence;
    tipo = kSecItemTypePrivateKey;
    st = SecItemImport(dkey, NULL, &formato, &tipo, 0, NULL, kc, &items);
    if (items) CFRelease(items);
    CFRelease(dcert);
    CFRelease(dkey);
    SecIdentityRef ident = NULL;
    if (cert_ref && st == noErr) {
        st = SecIdentityCreateWithCertificate((CFTypeRef)kc, cert_ref, &ident);
    }
    if (cert_ref) CFRelease(cert_ref);
    CFRelease(kc);
    if (!ident || st != noErr) {
        if (ident) CFRelease(ident);
        return 0;
    }
    forja_st_identidad = ident;
    snprintf(forja_st_cert_ruta, sizeof forja_st_cert_ruta, "%s", cert);
    snprintf(forja_st_key_ruta, sizeof forja_st_key_ruta, "%s", key);
    return 1;
}

static OSStatus forja_st_leer_cb(SSLConnectionRef conn, void *data, size_t *len) {
    ForjaSocket *s = (ForjaSocket *)conn;
    ssize_t r = recv(s->fd, data, *len, 0);
    if (r > 0) {
        *len = (size_t)r;
        return noErr;
    }
    *len = 0;
    if (r == 0) return errSSLClosedNoNotify;
    if (errno == EINTR) return errSSLWouldBlock;
    if (errno == EAGAIN || errno == EWOULDBLOCK) return errSSLWouldBlock;
    return errSSLClosedAbort;
}

static OSStatus forja_st_escribir_cb(SSLConnectionRef conn, const void *data, size_t *len) {
    ForjaSocket *s = (ForjaSocket *)conn;
    ssize_t r = send(s->fd, (const char *)data, *len, 0);
    if (r > 0) {
        *len = (size_t)r;
        return noErr;
    }
    *len = 0;
    if (r < 0 && errno == EINTR) return errSSLWouldBlock;
    if (r < 0 && (errno == EAGAIN || errno == EWOULDBLOCK)) return errSSLWouldBlock;
    return errSSLClosedAbort;
}

static int forja_tls_aceptar_st(ForjaSocket *s, const char *cert, const char *key) {
    if (!forja_tls_cargar_st(cert, key)) return 0;
    SSLContextRef ctx = SSLCreateContext(NULL, kSSLServerSide, kSSLStreamType);
    if (!ctx) {
        return 0;
    }
    if (SSLSetIOFuncs(ctx, forja_st_leer_cb, forja_st_escribir_cb) != noErr ||
        SSLSetConnection(ctx, (SSLConnectionRef)s) != noErr) {
        CFRelease(ctx);
        return 0;
    }
    CFArrayRef cadena = CFArrayCreate(NULL, (const void **)(&forja_st_identidad), 1,
                                      &kCFTypeArrayCallBacks);
    if (!cadena) {
        CFRelease(ctx);
        return 0;
    }
    OSStatus st = SSLSetCertificate(ctx, cadena);
    CFRelease(cadena);
    if (st != noErr) {
        CFRelease(ctx);
        return 0;
    }
    do {
        st = SSLHandshake(ctx);
    } while (st == errSSLWouldBlock);
    if (st != noErr) {
        CFRelease(ctx);
        return 0;
    }
    s->tls = (void *)ctx;
    return 1;
}

static int forja_tls_escribir_st(void *tls, const unsigned char *buf, size_t n) {
    SSLContextRef ctx = (SSLContextRef)tls;
    size_t hecho = 0;
    while (hecho < n) {
        size_t escrito = 0;
        OSStatus st = SSLWrite(ctx, buf + hecho, n - hecho, &escrito);
        hecho += escrito;
        if (st == noErr) continue;
        if (st == errSSLWouldBlock && escrito > 0) continue;
        return -1;
    }
    return (int)hecho;
}

static int forja_tls_leer_st(void *tls, void *buf, int n) {
    SSLContextRef ctx = (SSLContextRef)tls;
    size_t procesado = 0;
    OSStatus st = SSLRead(ctx, buf, (size_t)n, &procesado);
    if (procesado > 0) return (int)procesado;
    if (st == errSSLWouldBlock) return 0;
    return 0;
}

static void forja_tls_cerrar_st(void *tls) {
    if (!tls) return;
    SSLClose((SSLContextRef)tls);
    CFRelease((SSLContextRef)tls);
}

static int forja_tls_cliente_st(ForjaSocket *s, const char *hostname,
                                const char *pin, const char *alpn) {
    SSLContextRef ctx = SSLCreateContext(NULL, kSSLClientSide, kSSLStreamType);
    if (!ctx) return 0;
    if (SSLSetIOFuncs(ctx, forja_st_leer_cb, forja_st_escribir_cb) != noErr ||
        SSLSetConnection(ctx, (SSLConnectionRef)s) != noErr ||
        SSLSetPeerDomainName(ctx, hostname, strlen(hostname)) != noErr) {
        CFRelease(ctx);
        return 0;
    }
    if (alpn && alpn[0]) {
        CFStringRef proto = CFStringCreateWithCString(kCFAllocatorDefault, alpn,
                                                       kCFStringEncodingUTF8);
        CFArrayRef protocols = proto
            ? CFArrayCreate(NULL, (const void **)&proto, 1, &kCFTypeArrayCallBacks)
            : NULL;
        if (proto) CFRelease(proto);
        if (!protocols || SSLSetALPNProtocols(ctx, protocols) != noErr) {
            if (protocols) CFRelease(protocols);
            CFRelease(ctx);
            return 0;
        }
        CFRelease(protocols);
    }
    OSStatus st;
    do {
        st = SSLHandshake(ctx);
    } while (st == errSSLWouldBlock);
    if (st != noErr) {
        CFRelease(ctx);
        return 0;
    }
    SecTrustRef trust = NULL;
    if (SSLCopyPeerTrust(ctx, &trust) != noErr || !trust) {
        CFRelease(ctx);
        return 0;
    }
    SecTrustResultType res = kSecTrustResultInvalid;
    if (SecTrustEvaluate(trust, &res) != noErr ||
        (res != kSecTrustResultProceed && res != kSecTrustResultUnspecified)) {
        CFRelease(trust);
        CFRelease(ctx);
        return 0;
    }
    if (pin && pin[0]) {
        SecCertificateRef cert = SecTrustGetCertificateAtIndex(trust, 0);
        CFDataRef der = cert ? SecCertificateCopyData(cert) : NULL;
        unsigned char md[CC_SHA256_DIGEST_LENGTH];
        int ok = der && CC_SHA256(CFDataGetBytePtr(der), (CC_LONG)CFDataGetLength(der), md);
        if (der) CFRelease(der);
        if (!ok || !forja_pin_coincide(pin, md, CC_SHA256_DIGEST_LENGTH)) {
            CFRelease(trust);
            CFRelease(ctx);
            return 0;
        }
    }
    CFRelease(trust);
    s->tls = ctx;
    return 1;
}
#define FORJA_TLS_APPLE 1
#elif defined(_WIN32)
typedef void *(*ForjaTlsFn0)(void);
typedef void *(*ForjaTlsCtxNew)(const void *);
typedef int (*ForjaTlsCtxFile)(void *, const char *, int);
typedef void *(*ForjaTlsNew)(void *);
typedef int (*ForjaTlsSetFd)(void *, int);
typedef int (*ForjaTlsAccept)(void *);
typedef int (*ForjaTlsRead)(void *, void *, int);
typedef int (*ForjaTlsWrite)(void *, const void *, int);
typedef int (*ForjaTlsShutdown)(void *);
typedef void (*ForjaTlsFree)(void *);
typedef void (*ForjaTlsCtxFree)(void *);
typedef void (*ForjaTlsVerifyCtx)(void *, int, void *);
typedef int (*ForjaTlsCtxPaths)(void *);
typedef int (*ForjaTlsSetHost)(void *, const char *);
typedef long (*ForjaTlsCtrl)(void *, int, long, void *);
typedef int (*ForjaTlsConnect)(void *);
typedef long (*ForjaTlsVerifyRes)(const void *);
typedef void *(*ForjaTlsGetPeer)(const void *);
typedef int (*ForjaTlsAlpn)(void *, const unsigned char *, unsigned int);
typedef void (*ForjaTlsGetAlpn)(const void *, const unsigned char **, unsigned int *);
typedef void *(*ForjaEvpSha256)(void);
typedef int (*ForjaX509Digest)(const void *, const void *, unsigned char *, unsigned int *);
typedef void (*ForjaX509Free)(void *);
static struct {
    int intento;
    int listo;
    ForjaTlsFn0 server_method;
    ForjaTlsFn0 client_method;
    ForjaTlsCtxNew ctx_new;
    ForjaTlsVerifyCtx ctx_set_verify;
    ForjaTlsCtxPaths ctx_default_paths;
    ForjaTlsSetHost set1_host;
    ForjaTlsCtrl ctrl;
    ForjaTlsConnect connect;
    ForjaTlsVerifyRes verify_result;
    ForjaTlsGetPeer get_peer_cert;
    ForjaTlsAlpn set_alpn;
    ForjaTlsGetAlpn get_alpn;
    ForjaTlsCtxFile use_cert;
    ForjaTlsCtxFile use_key;
    ForjaTlsNew ssl_new;
    ForjaTlsSetFd set_fd;
    ForjaTlsAccept accept;
    ForjaTlsRead read;
    ForjaTlsWrite write;
    ForjaTlsShutdown shutdown;
    ForjaTlsFree ssl_free;
    ForjaTlsCtxFree ctx_free;
} forja_tls_api;
static int forja_tls_cargar(void) {
    if (forja_tls_api.intento) return forja_tls_api.listo;
    forja_tls_api.intento = 1;
    const char *nombres[] = {"libssl-3-x64.dll", "libssl-3.dll", "libssl-1_1-x64.dll", "libssl.dll", "ssleay32.dll", NULL};
    HMODULE h = NULL;
    for (int i = 0; nombres[i] && !h; i++) h = LoadLibraryA(nombres[i]);
    if (!h) return 0;
#define FORJA_TLS_SYM(campo, nombre) \
    *(void **)(&forja_tls_api.campo) = (void *)GetProcAddress(h, nombre); \
    if (!forja_tls_api.campo) return 0;
    FORJA_TLS_SYM(server_method, "TLS_server_method")
    FORJA_TLS_SYM(client_method, "TLS_client_method")
    FORJA_TLS_SYM(ctx_new, "SSL_CTX_new")
    FORJA_TLS_SYM(ctx_set_verify, "SSL_CTX_set_verify")
    FORJA_TLS_SYM(ctx_default_paths, "SSL_CTX_set_default_verify_paths")
    FORJA_TLS_SYM(set1_host, "SSL_set1_host")
    FORJA_TLS_SYM(ctrl, "SSL_ctrl")
    FORJA_TLS_SYM(connect, "SSL_connect")
    FORJA_TLS_SYM(verify_result, "SSL_get_verify_result")
    FORJA_TLS_SYM(set_alpn, "SSL_set_alpn_protos")
    FORJA_TLS_SYM(get_alpn, "SSL_get0_alpn_selected")

    FORJA_TLS_SYM(use_cert, "SSL_CTX_use_certificate_file")
    FORJA_TLS_SYM(use_key, "SSL_CTX_use_PrivateKey_file")
    FORJA_TLS_SYM(ssl_new, "SSL_new")
    FORJA_TLS_SYM(set_fd, "SSL_set_fd")
    FORJA_TLS_SYM(accept, "SSL_accept")
    FORJA_TLS_SYM(read, "SSL_read")
    FORJA_TLS_SYM(write, "SSL_write")
    FORJA_TLS_SYM(shutdown, "SSL_shutdown")
    FORJA_TLS_SYM(ssl_free, "SSL_free")
    FORJA_TLS_SYM(ctx_free, "SSL_CTX_free")
#undef FORJA_TLS_SYM
    /* OpenSSL 3 usa get1; 1.1 sólo tiene get_peer_certificate. */
#ifdef _WIN32
    *(void **)(&forja_tls_api.get_peer_cert) = (void *)GetProcAddress(h, "SSL_get1_peer_certificate");
    if (!forja_tls_api.get_peer_cert)
        *(void **)(&forja_tls_api.get_peer_cert) = (void *)GetProcAddress(h, "SSL_get_peer_certificate");
#else
    *(void **)(&forja_tls_api.get_peer_cert) = dlsym(h, "SSL_get1_peer_certificate");
    if (!forja_tls_api.get_peer_cert)
        *(void **)(&forja_tls_api.get_peer_cert) = dlsym(h, "SSL_get_peer_certificate");
#endif
    if (!forja_tls_api.get_peer_cert) return 0;
    forja_tls_api.listo = 1;
    return 1;
}
#else
#include <dlfcn.h>
typedef void *(*ForjaTlsFn0)(void);
typedef void *(*ForjaTlsCtxNew)(const void *);
typedef int (*ForjaTlsCtxFile)(void *, const char *, int);
typedef void *(*ForjaTlsNew)(void *);
typedef int (*ForjaTlsSetFd)(void *, int);
typedef int (*ForjaTlsAccept)(void *);
typedef int (*ForjaTlsRead)(void *, void *, int);
typedef int (*ForjaTlsWrite)(void *, const void *, int);
typedef int (*ForjaTlsShutdown)(void *);
typedef void (*ForjaTlsFree)(void *);
typedef void (*ForjaTlsCtxFree)(void *);
typedef void (*ForjaTlsVerifyCtx)(void *, int, void *);
typedef int (*ForjaTlsCtxPaths)(void *);
typedef int (*ForjaTlsSetHost)(void *, const char *);
typedef long (*ForjaTlsCtrl)(void *, int, long, void *);
typedef int (*ForjaTlsConnect)(void *);
typedef long (*ForjaTlsVerifyRes)(const void *);
typedef void *(*ForjaTlsGetPeer)(const void *);
typedef int (*ForjaTlsAlpn)(void *, const unsigned char *, unsigned int);
typedef void (*ForjaTlsGetAlpn)(const void *, const unsigned char **, unsigned int *);
typedef void *(*ForjaEvpSha256)(void);
typedef int (*ForjaX509Digest)(const void *, const void *, unsigned char *, unsigned int *);
typedef void (*ForjaX509Free)(void *);
static struct {
    int intento;
    int listo;
    ForjaTlsFn0 server_method;
    ForjaTlsFn0 client_method;
    ForjaTlsCtxNew ctx_new;
    ForjaTlsVerifyCtx ctx_set_verify;
    ForjaTlsCtxPaths ctx_default_paths;
    ForjaTlsSetHost set1_host;
    ForjaTlsCtrl ctrl;
    ForjaTlsConnect connect;
    ForjaTlsVerifyRes verify_result;
    ForjaTlsGetPeer get_peer_cert;
    ForjaTlsAlpn set_alpn;
    ForjaTlsGetAlpn get_alpn;
    ForjaTlsCtxFile use_cert;
    ForjaTlsCtxFile use_key;
    ForjaTlsNew ssl_new;
    ForjaTlsSetFd set_fd;
    ForjaTlsAccept accept;
    ForjaTlsRead read;
    ForjaTlsWrite write;
    ForjaTlsShutdown shutdown;
    ForjaTlsFree ssl_free;
    ForjaTlsCtxFree ctx_free;
} forja_tls_api;
static int forja_tls_cargar(void) {
    if (forja_tls_api.intento) return forja_tls_api.listo;
    forja_tls_api.intento = 1;
    const char *nombres[] = {"libssl.so.3", "libssl.so.1.1", "libssl.so", "libssl.3.dylib", "libssl.dylib",
        "/opt/homebrew/opt/openssl@3/lib/libssl.3.dylib", "/usr/local/opt/openssl@3/lib/libssl.3.dylib",
        "/opt/homebrew/lib/libssl.3.dylib", "/usr/local/lib/libssl.3.dylib", NULL};
    void *h = NULL;
    for (int i = 0; nombres[i] && !h; i++) h = dlopen(nombres[i], RTLD_NOW | RTLD_LOCAL);
    if (!h) return 0;
#define FORJA_TLS_SYM(campo, nombre) \
    *(void **)(&forja_tls_api.campo) = dlsym(h, nombre); \
    if (!forja_tls_api.campo) return 0;
    FORJA_TLS_SYM(server_method, "TLS_server_method")
    FORJA_TLS_SYM(client_method, "TLS_client_method")
    FORJA_TLS_SYM(ctx_new, "SSL_CTX_new")
    FORJA_TLS_SYM(ctx_set_verify, "SSL_CTX_set_verify")
    FORJA_TLS_SYM(ctx_default_paths, "SSL_CTX_set_default_verify_paths")
    FORJA_TLS_SYM(set1_host, "SSL_set1_host")
    FORJA_TLS_SYM(ctrl, "SSL_ctrl")
    FORJA_TLS_SYM(connect, "SSL_connect")
    FORJA_TLS_SYM(verify_result, "SSL_get_verify_result")
    FORJA_TLS_SYM(set_alpn, "SSL_set_alpn_protos")
    FORJA_TLS_SYM(get_alpn, "SSL_get0_alpn_selected")

    FORJA_TLS_SYM(use_cert, "SSL_CTX_use_certificate_file")
    FORJA_TLS_SYM(use_key, "SSL_CTX_use_PrivateKey_file")
    FORJA_TLS_SYM(ssl_new, "SSL_new")
    FORJA_TLS_SYM(set_fd, "SSL_set_fd")
    FORJA_TLS_SYM(accept, "SSL_accept")
    FORJA_TLS_SYM(read, "SSL_read")
    FORJA_TLS_SYM(write, "SSL_write")
    FORJA_TLS_SYM(shutdown, "SSL_shutdown")
    FORJA_TLS_SYM(ssl_free, "SSL_free")
    FORJA_TLS_SYM(ctx_free, "SSL_CTX_free")
#undef FORJA_TLS_SYM
    /* OpenSSL 3 usa get1; 1.1 sólo tiene get_peer_certificate. */
#ifdef _WIN32
    *(void **)(&forja_tls_api.get_peer_cert) = (void *)GetProcAddress(h, "SSL_get1_peer_certificate");
    if (!forja_tls_api.get_peer_cert)
        *(void **)(&forja_tls_api.get_peer_cert) = (void *)GetProcAddress(h, "SSL_get_peer_certificate");
#else
    *(void **)(&forja_tls_api.get_peer_cert) = dlsym(h, "SSL_get1_peer_certificate");
    if (!forja_tls_api.get_peer_cert)
        *(void **)(&forja_tls_api.get_peer_cert) = dlsym(h, "SSL_get_peer_certificate");
#endif
    if (!forja_tls_api.get_peer_cert) return 0;
    forja_tls_api.listo = 1;
    return 1;
}
#endif

#ifndef FORJA_TLS_APPLE
/* libcrypto para verificar el pin SHA-256 del certificado del servidor. */
static struct {
    int intento;
    int listo;
    ForjaEvpSha256 evp_sha256;
    ForjaX509Digest x509_digest;
    ForjaX509Free x509_free;
} forja_crypto_api;
static int forja_crypto_cargar(void) {
    if (forja_crypto_api.intento) return forja_crypto_api.listo;
    forja_crypto_api.intento = 1;
#ifdef _WIN32
    const char *nombres[] = {"libcrypto-3-x64.dll", "libcrypto-3.dll", "libcrypto-1_1-x64.dll", "libcrypto.dll", NULL};
    HMODULE h = NULL;
    for (int i = 0; nombres[i] && !h; i++) h = LoadLibraryA(nombres[i]);
    if (!h) return 0;
#define FORJA_CRYPTO_SYM(campo, nombre) \
    *(void **)(&forja_crypto_api.campo) = (void *)GetProcAddress(h, nombre); \
    if (!forja_crypto_api.campo) return 0;
#else
    const char *nombres[] = {"libcrypto.so.3", "libcrypto.so.1.1", "libcrypto.so", "libcrypto.3.dylib", "libcrypto.dylib",
        "/opt/homebrew/opt/openssl@3/lib/libcrypto.3.dylib", "/usr/local/opt/openssl@3/lib/libcrypto.3.dylib",
        "/opt/homebrew/lib/libcrypto.3.dylib", "/usr/local/lib/libcrypto.3.dylib", NULL};
    void *h = NULL;
    for (int i = 0; nombres[i] && !h; i++) h = dlopen(nombres[i], RTLD_NOW | RTLD_LOCAL);
    if (!h) return 0;
#define FORJA_CRYPTO_SYM(campo, nombre) \
    *(void **)(&forja_crypto_api.campo) = dlsym(h, nombre); \
    if (!forja_crypto_api.campo) return 0;
#endif
    FORJA_CRYPTO_SYM(evp_sha256, "EVP_sha256")
    FORJA_CRYPTO_SYM(x509_digest, "X509_digest")
    FORJA_CRYPTO_SYM(x509_free, "X509_free")
#undef FORJA_CRYPTO_SYM
    forja_crypto_api.listo = 1;
    return 1;
}
#endif

static int64_t forja_socket_escribir_crudo(ForjaSocket *s, const unsigned char *buf, size_t n) {
    if (s->tls) {
#ifdef FORJA_TLS_APPLE
        if (forja_tls_escribir_st(s->tls, buf, n) < 0) return -1;
        return (int64_t)n;
#else
        size_t hecho = 0;
        while (hecho < n) {
            int r = forja_tls_api.write(s->tls, buf + hecho, (int)(n - hecho));
            if (r <= 0) return -1;
            hecho += (size_t)r;
        }
        return (int64_t)hecho;
#endif
    }
    size_t hecho = 0;
    while (hecho < n) {
        int r = (int)send(s->fd, (const char *)(buf + hecho), (int)(n - hecho), 0);
        if (r <= 0) return -1;
        hecho += (size_t)r;
    }
    return (int64_t)hecho;
}

/* Lectura exacta por TLS o TCP (para HTTP/2 y helpers de lectura). */
static int64_t forja_socket_leer_crudo(ForjaSocket *s, unsigned char *buf, size_t n) {
    if (s->tls) {
#ifdef FORJA_TLS_APPLE
        size_t total = 0;
        while (total < n) {
            int r = forja_tls_leer_st(s->tls, buf + total, (int)(n - total));
            if (r <= 0) break;
            total += (size_t)r;
        }
        return (int64_t)total;
#else
        if (!forja_tls_api.listo && !forja_tls_cargar()) return -1;
        size_t total = 0;
        while (total < n) {
            int r = forja_tls_api.read(s->tls, buf + total, (int)(n - total));
            if (r <= 0) break;
            total += (size_t)r;
        }
        return (int64_t)total;
#endif
    }
    size_t total = 0;
    while (total < n) {
        int r = (int)recv(s->fd, (char *)(buf + total), (int)(n - total), 0);
        if (r <= 0) break;
        total += (size_t)r;
    }
    return (int64_t)total;
}

/* `_socket_enviar`: bytes escritos, -1 si falla. Escribe todo (`write_all`). */
int64_t forja_socket_enviar(int64_t handle, const char *datos) {
    ForjaSocket *s = forja_socket_de(handle);
    if (!s || !s->conectado || !datos) return -1;
    return forja_socket_escribir_crudo(s, (const unsigned char *)datos, strlen(datos));
}

/* `_tls_aceptar(socket, cert, key)`: handshake TLS servidor con OpenSSL
 * cargado dinámicamente; devuelve 1 si quedó cifrado. */
int64_t forja_tls_aceptar(int64_t handle, const char *cert, const char *key) {
    ForjaSocket *s = forja_socket_de(handle);
    if (!s || !s->conectado || !cert || !key) return 0;
    if (s->tls) return 1;
#ifdef FORJA_TLS_APPLE
    return forja_tls_aceptar_st(s, cert, key);
#else
    if (!forja_tls_cargar()) return 0;
    void *ctx = forja_tls_api.ctx_new(forja_tls_api.server_method());
    if (!ctx) return 0;
    if (forja_tls_api.use_cert(ctx, cert, 1) <= 0 || forja_tls_api.use_key(ctx, key, 1) <= 0) {
        forja_tls_api.ctx_free(ctx);
        return 0;
    }
    void *ssl = forja_tls_api.ssl_new(ctx);
    if (!ssl) { forja_tls_api.ctx_free(ctx); return 0; }
    if (forja_tls_api.set_fd(ssl, (int)s->fd) <= 0 || forja_tls_api.accept(ssl) <= 0) {
        forja_tls_api.ssl_free(ssl);
        forja_tls_api.ctx_free(ctx);
        return 0;
    }
    s->tls = ssl;
    s->tls_ctx = ctx;
    return 1;
#endif
}

/* `_socket_enviar_b64(handle, b64)`: decodifica Base64 y escribe bytes
 * crudos (`NUL` incluidos), p. ej. respuestas gzip. Devuelve bytes escritos
 * o -1 si falla. */
int64_t forja_socket_enviar_b64(int64_t handle, const char *b64) {
    ForjaSocket *s = forja_socket_de(handle);
    if (!s || !s->conectado || !b64) return -1;
    size_t n = strlen(b64);
    if (n % 4 != 0) return -1;
    size_t cap = (n / 4) * 3;
    unsigned char *buf = (unsigned char *)malloc(cap ? cap : 1);
    if (!buf) return -1;
    size_t o = 0;
    size_t relleno = 0;
    if (n >= 1 && b64[n - 1] == '=') relleno = (n >= 2 && b64[n - 2] == '=') ? 2 : 1;
    for (size_t i = 0; i < n; i += 4) {
        int c0 = forja_b64_valor((unsigned char)b64[i]);
        int c1 = forja_b64_valor((unsigned char)b64[i + 1]);
        int c2 = forja_b64_valor((unsigned char)b64[i + 2]);
        int c3 = forja_b64_valor((unsigned char)b64[i + 3]);
        if (c0 < 0 || c1 < 0 || c2 < 0 || c3 < 0) { free(buf); return -1; }
        unsigned v = ((unsigned)c0 << 18) | ((unsigned)c1 << 12) |
                     ((unsigned)c2 << 6) | (unsigned)c3;
        if (o < cap) buf[o++] = (unsigned char)(v >> 16);
        if (i + 4 < n || relleno < 2) { if (o < cap) buf[o++] = (unsigned char)(v >> 8); }
        if (i + 4 < n || relleno == 0) { if (o < cap) buf[o++] = (unsigned char)v; }
    }
    int64_t hecho = forja_socket_escribir_crudo(s, buf, o);
    free(buf);
    return hecho;
}

/* `_socket_recibir`: lo leído; "" al cerrar el peer o al vencer el timeout
 * (la VM hace lo mismo). shortcut: los bytes van crudos, así que un NUL los
 * corta (los protocolos de texto no lo usan; para binario está
 * `_socket_recibir_binario`). */
char *forja_socket_recibir(int64_t handle, int64_t tamano) {
    ForjaSocket *s = forja_socket_de(handle);
    if (!s || !s->conectado) return forja_dup("");
    int64_t n = tamano < 1 ? 1 : (tamano > 65536 ? 65536 : tamano);
    char *buffer = forja_texto_alloc(n + 1);
#ifdef FORJA_TLS_APPLE
    int leidos = s->tls ? forja_tls_leer_st(s->tls, buffer, (int)n)
                        : (int)recv(s->fd, buffer, (int)n, 0);
#else
    int leidos = s->tls ? forja_tls_api.read(s->tls, buffer, (int)n)
                        : (int)recv(s->fd, buffer, (int)n, 0);
#endif
    if (leidos <= 0) {
        if (leidos == 0) s->conectado = 0;
        else if (!forja_socket_error_benigno(forja_socket_ultimo_error())) s->conectado = 0;
        return forja_dup("");
    }
    buffer[leidos] = '\0';
    return buffer;
}

void forja_socket_cerrar(int64_t handle) {
    ForjaSocket *s = forja_socket_de(handle);
    if (!s) return;
    if (s->tls) {
#ifdef FORJA_TLS_APPLE
        forja_tls_cerrar_st(s->tls);
#else
        forja_tls_api.shutdown(s->tls);
        forja_tls_api.ssl_free(s->tls);
#endif
        s->tls = NULL;
    }
#ifndef FORJA_TLS_APPLE
    if (s->tls_ctx) { forja_tls_api.ctx_free(s->tls_ctx); s->tls_ctx = NULL; }
#endif
    forja_socket_cerrar_fd(s->fd);
    s->fd = FORJA_DESCRIPTOR_INVALIDO;
    s->conectado = 0;
    s->local[0] = '\0';
    s->remota[0] = '\0';
}

/* Verifica un pin SHA-256 (hex con o sin ":"/guiones) contra el digest. */
static int forja_pin_coincide(const char *pin, const unsigned char *md, unsigned len) {
    if (!pin || len != 32) return 0;
    char limpio[65];
    size_t n = 0;
    for (const unsigned char *p = (const unsigned char *)pin; *p; p++) {
        unsigned char c = *p;
        if (c == ':' || c == '-' || c == ' ') continue;
        if (c >= 'A' && c <= 'F') c = (unsigned char)(c - 'A' + 'a');
        if (!((c >= '0' && c <= '9') || (c >= 'a' && c <= 'f'))) return 0;
        if (n >= 64) return 0;
        limpio[n++] = (char)c;
    }
    if (n != 64) return 0;
    static const char HEX[] = "0123456789abcdef";
    for (unsigned i = 0; i < 32; i++) {
        if (limpio[i * 2] != HEX[md[i] >> 4] || limpio[i * 2 + 1] != HEX[md[i] & 0x0f])
            return 0;
    }
    return 1;
}

/* `_tls_cliente_conectar(host, puerto, hostname, pin, alpn)`:
 * TCP + handshake TLS cliente, validando la cadena y el hostname. Devuelve el
 * handle del socket (con TLS adjunto) o -1 si falla. */
int64_t forja_tls_cliente_conectar(const char *host, int64_t puerto,
                                   const char *hostname, const char *pin,
                                   const char *alpn) {
    if (!host || !hostname || puerto < 1 || puerto > 65535) return -1;
    int64_t handle = forja_socket_tcp_conectar(host, puerto);
    if (handle < 1) return -1;
    ForjaSocket *s = forja_socket_de(handle);
    if (!s || !s->conectado || s->tls) {
        forja_socket_cerrar(handle);
        return -1;
    }
#ifdef FORJA_TLS_APPLE
    if (!forja_tls_cliente_st(s, hostname, pin, alpn)) {
        forja_socket_cerrar(handle);
        return -1;
    }
    return handle;
#else
    if (!forja_tls_cargar()) {
        forja_socket_cerrar(handle);
        return -1;
    }
    void *ctx = forja_tls_api.ctx_new(forja_tls_api.client_method());
    void *ssl = NULL;
    if (!ctx) goto fallo;
    if (forja_tls_api.ctx_default_paths(ctx) <= 0) goto fallo;
    forja_tls_api.ctx_set_verify(ctx, 1, NULL);
    ssl = forja_tls_api.ssl_new(ctx);
    if (!ssl) goto fallo;
    if (forja_tls_api.set1_host(ssl, hostname) <= 0) goto fallo;
    if (forja_tls_api.ctrl(ssl, 55 /* SSL_CTRL_SET_TLSEXT_HOSTNAME */, 0,
                           (void *)hostname) <= 0)
        goto fallo;
    if (alpn && alpn[0]) {
        size_t l = strlen(alpn);
        if (l > 62) goto fallo;
        unsigned char wire[64];
        wire[0] = (unsigned char)l;
        memcpy(wire + 1, alpn, l);
        if (forja_tls_api.set_alpn(ssl, wire, (unsigned int)(l + 1)) != 0) goto fallo;
    }
    if (forja_tls_api.set_fd(ssl, (int)s->fd) <= 0) goto fallo;
    if (forja_tls_api.connect(ssl) <= 0) goto fallo;
    if (forja_tls_api.verify_result(ssl) != 0) goto fallo;
    if (alpn && alpn[0]) {
        const unsigned char *sel = NULL;
        unsigned int sellen = 0;
        forja_tls_api.get_alpn(ssl, &sel, &sellen);
        if (!sel || sellen != strlen(alpn) || memcmp(sel, alpn, sellen) != 0) goto fallo;
    }
    if (pin && pin[0]) {
        if (!forja_crypto_cargar()) goto fallo;
        void *cert = forja_tls_api.get_peer_cert(ssl);
        if (!cert) goto fallo;
        unsigned char md[64];
        unsigned int mdlen = 0;
        int ok = forja_crypto_api.x509_digest(
                     cert, forja_crypto_api.evp_sha256(), md, &mdlen) == 1 &&
                 mdlen == 32;
        forja_crypto_api.x509_free(cert);
        if (!ok || !forja_pin_coincide(pin, md, 32)) goto fallo;
    }
    s->tls = ssl;
    s->tls_ctx = ctx;
    return handle;
fallo:
    if (ssl) forja_tls_api.ssl_free(ssl);
    if (ctx) forja_tls_api.ctx_free(ctx);
    forja_socket_cerrar(handle);
    return -1;
#endif
}

int64_t forja_tls_enviar(int64_t handle, const char *datos) {
    ForjaSocket *s = forja_socket_de(handle);
    if (!s || !s->tls || !datos) return -1;
    return forja_socket_escribir_crudo(s, (const unsigned char *)datos, strlen(datos));
}

char *forja_tls_recibir(int64_t handle, int64_t tamano) {
    ForjaSocket *s = forja_socket_de(handle);
    if (!s || !s->tls) return forja_dup("");
    return forja_socket_recibir(handle, tamano);
}

void forja_tls_cerrar(int64_t handle) {
    ForjaSocket *s = forja_socket_de(handle);
    if (s && s->tls) forja_socket_cerrar(handle);
}

int64_t forja_tls_activo(int64_t handle) {
    ForjaSocket *s = forja_socket_de(handle);
    return s && s->tls && s->conectado ? 1 : 0;
}

int64_t forja_socket_activo(int64_t handle) {
    ForjaSocket *s = forja_socket_de(handle);
    return s && s->conectado ? 1 : 0;
}

void forja_socket_fijar_timeout(int64_t handle, int64_t ms) {
    ForjaSocket *s = forja_socket_de(handle);
    if (s) forja_socket_timeout(s->fd, ms);
}

char *forja_socket_direccion_local(int64_t handle) {
    ForjaSocket *s = forja_socket_de(handle);
    return forja_dup(s && s->local[0] ? s->local : "");
}

char *forja_socket_direccion_remota(int64_t handle) {
    ForjaSocket *s = forja_socket_de(handle);
    return forja_dup(s && s->remota[0] ? s->remota : "");
}

/* ── UDP ──────────────────────────────────────────────────────────────── */

/* `_socket_udp_escuchar(puerto)`: bind en 0.0.0.0 (puerto 0 = lo elige el SO). */
int64_t forja_socket_udp_escuchar(int64_t puerto) {
    forja_socket_init();
    if (puerto < 0 || puerto > 65535) return -1;
    ForjaDescriptor fd = socket(AF_INET, SOCK_DGRAM, IPPROTO_UDP);
    if (fd == FORJA_DESCRIPTOR_INVALIDO) return -1;
    struct sockaddr_in dir;
    memset(&dir, 0, sizeof dir);
    dir.sin_family = AF_INET;
    dir.sin_addr.s_addr = htonl(INADDR_ANY);
    dir.sin_port = htons((unsigned short)puerto);
    if (bind(fd, (struct sockaddr *)&dir, (int)sizeof dir) != 0) {
        forja_socket_cerrar_fd(fd);
        return -1;
    }
    int64_t libre = forja_socket_libre();
    if (libre < 0) {
        forja_socket_cerrar_fd(fd);
        return -1;
    }
    ForjaSocket *s = &forja_sockets[libre - 1];
    s->fd = fd;
    s->conectado = 1;
    /* La VM deja 2 s de lectura a un socket UDP. */
    forja_socket_timeout(fd, 2000);
    forja_socket_direccion(fd, 0, s->local);
    return libre;
}

/* `_socket_udp_enviar(socket, datos, direccion, puerto)`: bytes o -1. */
int64_t forja_socket_udp_enviar(int64_t handle, const char *datos, const char *direccion,
                                int64_t puerto) {
    ForjaSocket *s = forja_socket_de(handle);
    if (!s || !direccion || puerto < 1 || puerto > 65535) return -1;
    char servicio[16];
    snprintf(servicio, sizeof servicio, "%lld", (long long)puerto);
    struct addrinfo pistas;
    memset(&pistas, 0, sizeof pistas);
    pistas.ai_family = AF_UNSPEC;
    pistas.ai_socktype = SOCK_DGRAM;
    struct addrinfo *res = NULL;
    if (getaddrinfo(direccion, servicio, &pistas, &res) != 0) return -1;
    int64_t enviados = -1;
    for (struct addrinfo *a = res; a && enviados < 0; a = a->ai_next) {
        int n = (int)sendto(s->fd, datos, (int)strlen(datos), 0, a->ai_addr,
                            (int)a->ai_addrlen);
        if (n > 0) enviados = n;
    }
    freeaddrinfo(res);
    return enviados;
}

/* `_socket_udp_recibir(socket, tamano)`: datagrama como texto, "" si no hay. */
char *forja_socket_udp_recibir(int64_t handle, int64_t tamano) {
    ForjaSocket *s = forja_socket_de(handle);
    if (!s) return forja_dup("");
    int64_t n = tamano < 1 ? 1 : (tamano > 65536 ? 65536 : tamano);
    char *buffer = forja_texto_alloc(n + 1);
    int leidos = (int)recvfrom(s->fd, buffer, (int)n, 0, NULL, NULL);
    if (leidos <= 0) return forja_dup("");
    buffer[leidos] = '\0';
    return buffer;
}

/* ── HTTP (`std/cliente_http`) ─────────────────────────────────────────── */
/* Mismas funciones que `native_registry/web.rs`. El mapa viaja como
 * "clave|valor|clave|valor" (`construir_mapa_texto`) y las líneas se separan
 * como `str::lines` de Rust: por '\n', sin el '\r' final, sin línea vacía al
 * final. Los largos son BYTES, no caracteres. */

/* Largo de una línea `[ini, fin)`, descontando el '\r' final. */
static int64_t forja_linea_fin(const char *texto, int64_t largo, int64_t ini) {
    int64_t fin = ini;
    while (fin < largo && texto[fin] != '\n') fin++;
    if (fin > ini && texto[fin - 1] == '\r') fin--;
    return fin;
}

/* Inicio de la línea siguiente a la que empieza en `ini` (o `largo`). */
static int64_t forja_linea_siguiente(const char *texto, int64_t largo, int64_t ini) {
    int64_t i = ini;
    while (i < largo && texto[i] != '\n') i++;
    return i < largo ? i + 1 : largo;
}

/* `{clave}|{valor}|…` de cabeceras `clave: valor` (clave en minúsculas). */
const char *forja_http_texto_status(int64_t codigo) {
    switch (codigo) {
        case 100: return "Continue"; case 101: return "Switching Protocols";
        case 200: return "OK"; case 201: return "Created"; case 202: return "Accepted";
        case 204: return "No Content"; case 206: return "Partial Content";
        case 301: return "Moved Permanently"; case 302: return "Found";
        case 303: return "See Other"; case 304: return "Not Modified";
        case 307: return "Temporary Redirect"; case 308: return "Permanent Redirect";
        case 400: return "Bad Request"; case 401: return "Unauthorized"; case 403: return "Forbidden";
        case 404: return "Not Found"; case 405: return "Method Not Allowed"; case 408: return "Request Timeout";
        case 409: return "Conflict"; case 410: return "Gone"; case 411: return "Length Required";
        case 412: return "Precondition Failed"; case 413: return "Payload Too Large";
        case 414: return "URI Too Long"; case 415: return "Unsupported Media Type";
        case 416: return "Range Not Satisfiable"; case 422: return "Unprocessable Entity";
        case 426: return "Upgrade Required"; case 429: return "Too Many Requests";
        case 431: return "Request Header Fields Too Large";
        case 500: return "Internal Server Error"; case 501: return "Not Implemented";
        case 502: return "Bad Gateway"; case 503: return "Service Unavailable";
        case 504: return "Gateway Timeout"; case 505: return "HTTP Version Not Supported";
        default: return "Unknown";
    }
}

char *forja_http_fecha_texto(void) {
    time_t t = time(NULL);
    struct tm tmv;
#ifdef _WIN32
    gmtime_s(&tmv, &t);
#else
    gmtime_r(&t, &tmv);
#endif
    static const char *dias[] = {"Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"};
    static const char *meses[] = {"Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"};
    char *r = forja_texto_alloc(64);
    snprintf(r, 64, "%s, %02d %s %04d %02d:%02d:%02d GMT",
             dias[tmv.tm_wday % 7], tmv.tm_mday, meses[tmv.tm_mon % 12], tmv.tm_year + 1900,
             tmv.tm_hour, tmv.tm_min, tmv.tm_sec);
    return r;
}

char *forja_http_parsear_solicitud(const char *texto) {
    if (!texto) texto = "";
    const char *fin = texto + strlen(texto);
    const char *p = texto;
    while (p < fin && (*p == '\r' || *p == '\n')) p++;
    const char *m0 = p;
    while (p < fin && *p != ' ' && *p != '\r' && *p != '\n') p++;
    const char *m1 = p;
    while (p < fin && *p == ' ') p++;
    const char *r0 = p;
    while (p < fin && *p != ' ' && *p != '\r' && *p != '\n') p++;
    const char *r1 = p;
    while (p < fin && *p != '\n') p++;
    if (p < fin) p++;
    const char *cab0 = p;
    const char *cab1 = fin;
    const char *cuerpo0 = fin;
    while (p < fin) {
        const char *ls = p;
        while (p < fin && *p != '\r' && *p != '\n') p++;
        const char *le = p;
        while (p < fin && (*p == '\r' || *p == '\n')) {
            if (*p == '\n' && p + 1 < fin && p[1] == '\n') { p += 2; break; }
            if (*p == '\n' && p + 1 < fin && p[1] == '\r' && p + 2 < fin && p[2] == '\n') { p += 3; break; }
            p++;
        }
        if (le == ls) { cuerpo0 = p; break; }
        cab1 = le;
    }
    if (cuerpo0 == fin) {
        const char *q = texto;
        while (q + 3 < fin) {
            if (q[0] == '\n' && q[1] == '\r' && q[2] == '\n') { cuerpo0 = q + 3; break; }
            if (q[0] == '\n' && q[1] == '\n') { cuerpo0 = q + 2; break; }
            q++;
        }
    }
    while (cab1 > cab0 && (cab1[-1] == '\r' || cab1[-1] == '\n')) cab1--;
    size_t lm = (size_t)(m1 - m0), lr = (size_t)(r1 - r0), lc = (size_t)(cab1 - cab0);
    size_t lb = (size_t)(fin - cuerpo0);
    size_t cap = 64 + lm + lr + lc + lb;
    char *out = forja_texto_alloc((int64_t)cap);
    char *o = out;
    memcpy(o, "metodo|", 7); o += 7; memcpy(o, m0, lm); o += lm;
    memcpy(o, "|ruta|", 6); o += 6; memcpy(o, r0, lr); o += lr;
    memcpy(o, "|cabeceras|", 11); o += 11; memcpy(o, cab0, lc); o += lc;
    memcpy(o, "|cuerpo|", 8); o += 8; memcpy(o, cuerpo0, lb); o += lb;
    *o = '\0';
    return out;
}

char *forja_http_crear_respuesta_raw(int64_t codigo, const char *cabeceras_texto, const char *cuerpo) {
    if (!cabeceras_texto) cabeceras_texto = "";
    if (!cuerpo) cuerpo = "";
    int64_t lb = (int64_t)strlen(cuerpo);
    size_t cap = 128 + strlen(cabeceras_texto) * 2 + (size_t)lb;
    char *out = forja_texto_alloc((int64_t)cap);
    char *o = out;
    int n = snprintf(o, cap, "HTTP/1.1 %lld %s\r\n", (long long)codigo,
                     forja_http_texto_status(codigo));
    if (n < 0) n = 0;
    o += n;
    /* cabeceras "k|v|..." */
    const char *p = cabeceras_texto;
    int tiene_len = 0;
    while (*p) {
        const char *s1 = strchr(p, '|'); if (!s1) break;
        const char *v = s1 + 1;
        const char *s2 = strchr(v, '|');
        size_t lk = (size_t)(s1 - p);
        size_t lv = s2 ? (size_t)(s2 - v) : strlen(v);
        if (lk == 14 && (strncmp(p, "Content-Length", 14) == 0 || strncmp(p, "content-length", 14) == 0)) tiene_len = 1;
        memcpy(o, p, lk); o += lk; memcpy(o, ": ", 2); o += 2;
        memcpy(o, v, lv); o += lv; memcpy(o, "\r\n", 2); o += 2;
        if (!s2) break;
        p = s2 + 1;
    }
    if (!tiene_len && lb > 0) {
        o += snprintf(o, 64, "Content-Length: %lld\r\n", (long long)lb);
    }
    memcpy(o, "\r\n", 2); o += 2;
    if (lb > 0) { memcpy(o, cuerpo, (size_t)lb); o += lb; }
    *o = '\0';
    return out;
}

char *forja_http_parsear_cabeceras(const char *texto) {
    if (!texto) return forja_dup("");
    int64_t largo = (int64_t)strlen(texto);
    char *salida = forja_texto_alloc(largo + 8);
    char *o = salida;
    int primero = 1;
    int64_t i = 0;
    while (i <= largo) {
        int64_t ini = i;
        int64_t fin = forja_linea_fin(texto, largo, ini);
        i = fin;
        while (i < largo && texto[i] != '\n') i++;
        if (i < largo) i++;
        const char *dos_puntos = memchr(texto + ini, ':', (size_t)(fin - ini));
        if (fin <= ini || !dos_puntos) {
            if (ini >= largo) break;
            continue;
        }
        int64_t corte = (int64_t)(dos_puntos - texto);
        int64_t clave_ini = ini;
        int64_t clave_fin = corte;
        while (clave_ini < clave_fin && (unsigned char)texto[clave_ini] <= ' ') clave_ini++;
        while (clave_fin > clave_ini && (unsigned char)texto[clave_fin - 1] <= ' ') clave_fin--;
        int64_t valor_ini = corte + 1;
        int64_t valor_fin = fin;
        while (valor_ini < valor_fin && (unsigned char)texto[valor_ini] <= ' ') valor_ini++;
        while (valor_fin > valor_ini && (unsigned char)texto[valor_fin - 1] <= ' ') valor_fin--;
        if (!primero) *o++ = '|';
        primero = 0;
        for (int64_t k = clave_ini; k < clave_fin; k++) {
            *o++ = (char)tolower((unsigned char)texto[k]);
        }
        *o++ = '|';
        memcpy(o, texto + valor_ini, (size_t)(valor_fin - valor_ini));
        o += valor_fin - valor_ini;
        if (ini >= largo) break;
    }
    *o = '\0';
    return salida;
}

/* Respuesta HTTP cruda → `codigo|…|status|…|cabeceras|…|cuerpo|…`. */
char *forja_http_parsear_respuesta(const char *texto) {
    if (!texto) return forja_dup("");
    int64_t largo = (int64_t)strlen(texto);
    char *salida = forja_texto_alloc(largo + 96);
    /* `HTTP/1.1 200 OK` → código y status (`splitn(3, ' ')`). */
    int64_t fin_primera = forja_linea_fin(texto, largo, 0);
    int64_t p1 = 0;
    while (p1 < fin_primera && texto[p1] != ' ') p1++;
    if (p1 >= fin_primera) return forja_dup("");
    int64_t codigo_ini = p1 + 1;
    int64_t codigo_fin = codigo_ini;
    while (codigo_fin < fin_primera && texto[codigo_fin] != ' ') codigo_fin++;
    int64_t status_ini = codigo_fin < fin_primera ? codigo_fin + 1 : codigo_fin;
    /* La línea vacía separa cabeceras de cuerpo. */
    int64_t sep = -1;
    int64_t cuerpo_ini = largo;
    int64_t i = forja_linea_siguiente(texto, largo, 0);
    while (i < largo) {
        int64_t fin = forja_linea_fin(texto, largo, i);
        if (fin == i) {
            sep = i;
            int64_t j = i;
            while (j < largo && texto[j] != '\n') j++;
            cuerpo_ini = j < largo ? j + 1 : largo;
            break;
        }
        i = fin;
        while (i < largo && texto[i] != '\n') i++;
        if (i < largo) i++;
    }
    char *o = salida;
    memcpy(o, "codigo|", 7);
    o += 7;
    memcpy(o, texto + codigo_ini, (size_t)(codigo_fin - codigo_ini));
    o += codigo_fin - codigo_ini;
    memcpy(o, "|status|", 8);
    o += 8;
    memcpy(o, texto + status_ini, (size_t)(fin_primera - status_ini));
    o += fin_primera - status_ini;
    memcpy(o, "|cabeceras|", 11);
    o += 11;
    /* Cabeceras: cada línea + '\n', con `trim_end` al cerrar la sección. */
    char *cabeceras_ini = o;
    int64_t limite_cabeceras = sep < 0 ? largo : sep;
    for (i = forja_linea_siguiente(texto, largo, 0); i < limite_cabeceras;) {
        int64_t fin = forja_linea_fin(texto, largo, i);
        memcpy(o, texto + i, (size_t)(fin - i));
        o += fin - i;
        *o++ = '\n';
        i = fin;
        while (i < largo && texto[i] != '\n') i++;
        if (i < largo) i++;
    }
    while (o > cabeceras_ini && (unsigned char)o[-1] <= ' ') o--;
    memcpy(o, "|cuerpo|", 8);
    o += 8;
    char *cuerpo_salida = o;
    for (i = cuerpo_ini; i < largo;) {
        int64_t fin = forja_linea_fin(texto, largo, i);
        memcpy(o, texto + i, (size_t)(fin - i));
        o += fin - i;
        *o++ = '\n';
        i = fin;
        while (i < largo && texto[i] != '\n') i++;
        if (i < largo) i++;
    }
    while (o > cuerpo_salida && (unsigned char)o[-1] <= ' ') o--;
    *o = '\0';
    return salida;
}

/* Arma el request: método, ruta, cabeceras y cuerpo (`Content-Length` en
 * BYTES si el cuerpo no está vacío y no vino ya). */
char *forja_http_crear_solicitud_raw(const char *metodo, const char *ruta,
                                     const char *cabeceras_texto, const char *cuerpo) {
    if (!metodo) metodo = "";
    if (!ruta) ruta = "";
    if (!cabeceras_texto) cabeceras_texto = "";
    if (!cuerpo) cuerpo = "";
    int64_t largo_cuerpo = (int64_t)strlen(cuerpo);
    int64_t cantidad_cabeceras = 1;
    for (const char *c = cabeceras_texto; *c; c++) {
        if (*c == '|') cantidad_cabeceras++;
    }
    int64_t capacidad = (int64_t)strlen(metodo) + (int64_t)strlen(ruta) +
                        (int64_t)strlen(cabeceras_texto) + largo_cuerpo +
                        4 * cantidad_cabeceras + 64;
    char *salida = forja_texto_alloc(capacidad);
    char *o = salida;
    o += sprintf(o, "%s %s HTTP/1.1\r\n", metodo, ruta);
    int tiene_content_length = 0;
    const char *p = cabeceras_texto;
    while (*p) {
        const char *barra = strchr(p, '|');
        if (!barra) break;
        const char *siguiente = strchr(barra + 1, '|');
        int64_t largo_clave = (int64_t)(barra - p);
        int64_t largo_valor = siguiente ? (int64_t)(siguiente - (barra + 1))
                                        : (int64_t)strlen(barra + 1);
        if (largo_clave == 14 && strncmp(p, "content-length", 14) == 0) {
            tiene_content_length = 1;
        }
        memcpy(o, p, (size_t)largo_clave);
        o += largo_clave;
        memcpy(o, ": ", 2);
        o += 2;
        memcpy(o, barra + 1, (size_t)largo_valor);
        o += largo_valor;
        memcpy(o, "\r\n", 2);
        o += 2;
        if (!siguiente) break;
        p = siguiente + 1;
    }
    if (largo_cuerpo > 0) {
        if (!tiene_content_length) {
            o += sprintf(o, "Content-Length: %lld\r\n", (long long)largo_cuerpo);
        }
        memcpy(o, "\r\n", 2);
        o += 2;
        memcpy(o, cuerpo, (size_t)largo_cuerpo);
        o += largo_cuerpo;
    } else {
        memcpy(o, "\r\n", 2);
        o += 2;
    }
    *o = '\0';
    return salida;
}

#endif

#ifndef FORJA_RT_MIN
/* Imprime un mapa como `{"clave":valor,…}`, el formato de la VM
 * (`mostrar_valor`): clave entre comillas y el valor por su tag. */
/* Clave de un par como texto (las claves de la VM son `String`). */
typedef struct {
    ForjaPar par;
    uint8_t meta;
} ForjaParOrd;

static const char *forja_clave_de(const ForjaPar *p, uint8_t meta, char *buf, size_t n) {
    if (meta & PAR_META_TEXTO) return p->clave_texto;
    snprintf(buf, n, "%lld", (long long)p->clave);
    return buf;
}

static int forja_par_cmp(const void *a, const void *b) {
    const ForjaParOrd *p = *(const ForjaParOrd *const *)a;
    const ForjaParOrd *q = *(const ForjaParOrd *const *)b;
    char ba[32], bb[32];
    return strcmp(forja_clave_de(&p->par, p->meta, ba, sizeof ba),
                  forja_clave_de(&q->par, q->meta, bb, sizeof bb));
}

static ForjaParOrd **forja_mapa_ordenado(ForjaMapa *m, int64_t *n) {
    *n = 0;
    if (!m) return NULL;
    ForjaParOrd **v = (ForjaParOrd **)forja_alloc(
        (m->len > 0 ? m->len : 1) * (int64_t)sizeof(ForjaParOrd *));
    int64_t k = 0;
    for (int64_t i = 0; i < m->cap; i++) {
        if (!(m->meta[i] & PAR_META_USADO)) continue;
        ForjaParOrd *o = (ForjaParOrd *)forja_alloc((int64_t)sizeof(ForjaParOrd));
        o->par = m->tabla[i];
        o->meta = m->meta[i];
        v[k++] = o;
    }
    if (k > 1) qsort(v, (size_t)k, sizeof(ForjaParOrd *), forja_par_cmp);
    *n = k;
    return v;
}

void forja_imprimir_mapa(void *pm) {
    ForjaMapa *m = (ForjaMapa *)pm;
    fputc('{', stdout);
    int64_t impresos = 0;
    if (m) {
        int64_t n_orden = 0;
        ForjaParOrd **orden = forja_mapa_ordenado(m, &n_orden);
        for (int64_t i = 0; i < n_orden; i++) {
            ForjaParOrd *o = orden[i];
            ForjaPar *p = &o->par;
            if (impresos++) fputc(',', stdout);
            fputc('"', stdout);
            if (o->meta & PAR_META_TEXTO) {
                fputs(p->clave_texto, stdout);
            } else {
                printf("%lld", (long long)p->clave);
            }
            fputs("\":", stdout);
            forja_imprimir_valor(p->valor, par_tag(o->meta));
        }
    }
    fputc('}', stdout);
}

char *forja_mapa_a_texto(void *pm) {
    ForjaMapa *m = (ForjaMapa *)pm;
    if (!m) return forja_dup("nulo");
    char **valores = (char **)forja_alloc((m->len > 0 ? m->len : 1) * (int64_t)sizeof(char *));
    int64_t orden_n = 0;
    ForjaParOrd **orden = forja_mapa_ordenado(m, &orden_n);
    int64_t n = 3;
    int64_t usados = 0;
    for (int64_t i = 0; i < orden_n; i++) {
        ForjaParOrd *o = orden[i];
        ForjaPar *p = &o->par;
        valores[usados] = forja_valor_a_texto(p->valor, par_tag(o->meta));
        n += (int64_t)strlen(valores[usados]) + 4;
        n += (o->meta & PAR_META_TEXTO) ? (int64_t)strlen(p->clave_texto) : 24;
        usados++;
    }
    char *r = forja_texto_alloc(n);
    char *p = r;
    *p++ = '{';
    usados = 0;
    for (int64_t i = 0; i < orden_n; i++) {
        ForjaParOrd *o = orden[i];
        ForjaPar *par = &o->par;
        if (usados) *p++ = ',';
        *p++ = '"';
        if (o->meta & PAR_META_TEXTO) {
            size_t l = strlen(par->clave_texto);
            memcpy(p, par->clave_texto, l);
            p += l;
        } else {
            p += sprintf(p, "%lld", (long long)par->clave);
        }
        *p++ = '"';
        *p++ = ':';
        size_t l = strlen(valores[usados]);
        memcpy(p, valores[usados], l);
        p += l;
        usados++;
    }
    *p++ = '}';
    *p = '\0';
    return r;
}

static void forja_error(const char *msg) {
    fprintf(stderr, "forja: %s\n", msg);
    exit(1);
}

#endif

#ifndef FORJA_RT_MIN
/* ── Exacto (decimal de precisión arbitraria) ─────────────────────────── */
/* Mismo modelo que la VM: coeficiente entero de 128 bits y escala decimal.
 * valor = coef / 10^escala. Las operaciones replican la semántica de
 * `compiler/forja-runtime/src/tipos.rs` (homogeneizar, mul con suma de escalas,
 * div con 20 dígitos extra) para que un programa dé lo mismo en la VM y nativo. */
/* packed: con alineación 8 del allocator, `__int128` no siempre cae 16-alineado;
 * el compilador debe emitir accesos sin asumir alineación 16 (movaps crasheaba). */
typedef struct __attribute__((packed)) {
    __int128 coef;
    uint32_t escala;
} ForjaExacto;

typedef struct {
    __int128 coef;
    uint32_t escala;
} ParExacto;

/* El coeficiente viaja como dos i64: en la ABI de Windows un `__int128` como
 * parámetro se pasa por referencia y el IR no siempre coincide. */
void *forja_exacto_nuevo(int64_t alto, int64_t bajo, int64_t escala) {
    ForjaExacto *e = (ForjaExacto *)forja_alloc((int64_t)sizeof(ForjaExacto));
    unsigned __int128 u = ((unsigned __int128)(uint64_t)alto << 64) | (uint64_t)bajo;
    e->coef = (__int128)u;
    e->escala = (uint32_t)escala;
    return e;
}

static void homogeneizar2(__int128 *a, uint32_t *sa, __int128 *b, uint32_t *sb) {
    if (*sa == *sb) return;
    if (*sa < *sb) {
        __int128 f = 1;
        for (uint32_t i = 0; i < *sb - *sa; i++) {
            if (f > 0 && f > (__int128)0x7fffffffffffffffLL / 10) { /* se deja envolver como la VM */
            }
            f *= 10;
        }
        *a *= f;
        *sa = *sb;
    } else {
        __int128 f = 1;
        for (uint32_t i = 0; i < *sa - *sb; i++) f *= 10;
        *b *= f;
        *sb = *sa;
    }
}

static __int128 pow10_exacto(uint32_t n) {
    __int128 f = 1;
    for (uint32_t i = 0; i < n; i++) f *= 10;
    return f;
}

/* División/módulo de 128 bits sin libcalls de compiler-rt (`__divti3` etc.
 * no está enlazado en el target MSVC de clang). */
static unsigned __int128 forja_udiv128(unsigned __int128 n, unsigned __int128 d) {
    if (d == 0) return 0;
    unsigned __int128 q = 0, r = 0;
    for (int i = 127; i >= 0; i--) {
        unsigned __int128 acarreo = r >> 127;
        r = (r << 1) | ((n >> i) & 1);
        if (acarreo || r >= d) {
            r -= d;
            q |= (unsigned __int128)1 << i;
        }
    }
    return q;
}
static unsigned __int128 forja_umod128(unsigned __int128 n, unsigned __int128 d) {
    if (d == 0) return 0;
    unsigned __int128 r = 0;
    for (int i = 127; i >= 0; i--) {
        unsigned __int128 acarreo = r >> 127;
        r = (r << 1) | ((n >> i) & 1);
        if (acarreo || r >= d) r -= d;
    }
    return r;
}
static __int128 forja_div128(__int128 a, __int128 b) {
    int negativo = (a < 0) != (b < 0);
    unsigned __int128 ua = a < 0 ? (unsigned __int128)(-(a + 1)) + 1 : (unsigned __int128)a;
    unsigned __int128 ub = b < 0 ? (unsigned __int128)(-(b + 1)) + 1 : (unsigned __int128)b;
    unsigned __int128 q = forja_udiv128(ua, ub);
    return negativo ? -(__int128)q : (__int128)q;
}
static __int128 forja_mod128(__int128 a, __int128 b) {
    int negativo = a < 0;
    unsigned __int128 ua = a < 0 ? (unsigned __int128)(-(a + 1)) + 1 : (unsigned __int128)a;
    unsigned __int128 ub = b < 0 ? (unsigned __int128)(-(b + 1)) + 1 : (unsigned __int128)b;
    unsigned __int128 r = forja_umod128(ua, ub);
    return negativo ? -(__int128)r : (__int128)r;
}

void *forja_exacto_desde_entero(int64_t v) {
    return forja_exacto_nuevo(v < 0 ? -1 : 0, v, 0);
}

void *forja_exacto_sumar(void *pa, void *pb) {
    if (!pa || !pb) return NULL; /* nulo de una operación previa */
    ForjaExacto a = *(ForjaExacto *)pa;
    ForjaExacto b = *(ForjaExacto *)pb;
    homogeneizar2(&a.coef, &a.escala, &b.coef, &b.escala);
    __int128 r = a.coef + b.coef;
    return forja_exacto_nuevo((int64_t)(r >> 64), (int64_t)r, a.escala);
}

void *forja_exacto_restar(void *pa, void *pb) {
    if (!pa || !pb) return NULL;
    ForjaExacto a = *(ForjaExacto *)pa;
    ForjaExacto b = *(ForjaExacto *)pb;
    homogeneizar2(&a.coef, &a.escala, &b.coef, &b.escala);
    __int128 r = a.coef - b.coef;
    return forja_exacto_nuevo((int64_t)(r >> 64), (int64_t)r, a.escala);
}

void *forja_exacto_multiplicar(void *pa, void *pb) {
    if (!pa || !pb) return NULL;
    ForjaExacto a = *(ForjaExacto *)pa;
    ForjaExacto b = *(ForjaExacto *)pb;
    __int128 r = a.coef * b.coef;
    return forja_exacto_nuevo((int64_t)(r >> 64), (int64_t)r, (int64_t)a.escala + b.escala);
}

void *forja_exacto_dividir(void *pa, void *pb) {
    if (!pa || !pb) return NULL;
    ForjaExacto a = *(ForjaExacto *)pa;
    ForjaExacto b = *(ForjaExacto *)pb;
    if (b.coef == 0) return NULL; /* la VM devuelve nulo */
    homogeneizar2(&a.coef, &a.escala, &b.coef, &b.escala);
    /* Misma semántica que `dividir_exacto` de la VM: 20 dígitos extra,
     * redondeo mitad afuera y recorte de ceros hasta la escala del mayor. */
    const uint32_t extra = 20;
    __int128 factor = pow10_exacto(extra);
    /* La VM usa checked_mul y devuelve error de desborde: acá, nulo. */
    __int128 dividendo;
    if (__builtin_mul_overflow(a.coef, factor, &dividendo)) return NULL;
    __int128 ajuste = forja_div128(b.coef < 0 ? -b.coef : b.coef, 2);
    if ((dividendo < 0) != (b.coef < 0)) ajuste = -ajuste;
    __int128 r = forja_div128(dividendo + ajuste, b.coef);
    uint32_t escala = extra;
    while (escala > a.escala && forja_mod128(r, 10) == 0) {
        r = forja_div128(r, 10);
        escala--;
    }
    return forja_exacto_nuevo((int64_t)(r >> 64), (int64_t)r, escala);
}

/* Resto real: `a - trunc(a/b)*b`. Misma semántica que `resto_exacto` de la VM:
 * escala del mayor de los operandos y signo del dividendo (como `%` en C). */
void *forja_exacto_resto(void *pa, void *pb) {
    if (!pa || !pb) return NULL;
    ForjaExacto a = *(ForjaExacto *)pa;
    ForjaExacto b = *(ForjaExacto *)pb;
    if (b.coef == 0) return NULL; /* la VM devuelve nulo */
    homogeneizar2(&a.coef, &a.escala, &b.coef, &b.escala);
    /* `%` con -1 da siempre 0 y evita el desborde de INT128_MIN / -1. */
    __int128 r = (b.coef == -1 || b.coef == 1) ? 0 : forja_mod128(a.coef, b.coef);
    return forja_exacto_nuevo((int64_t)(r >> 64), (int64_t)r, a.escala);
}

int64_t forja_exacto_comparar(void *pa, void *pb) {
    /* Un Exacto nulo (divisor cero) no debe desreferenciarse: igual a nulo y
     * distinto de todo lo demás, como en la VM. */
    if (!pa || !pb) return (!pa && !pb) ? 0 : (pa ? 1 : -1);
    ForjaExacto a = *(ForjaExacto *)pa;
    ForjaExacto b = *(ForjaExacto *)pb;
    homogeneizar2(&a.coef, &a.escala, &b.coef, &b.escala);
    if (a.coef < b.coef) return -1;
    if (a.coef > b.coef) return 1;
    return 0;
}

int64_t forja_exacto_a_entero(void *pe) {
    if (!pe) return 0;
    ForjaExacto e = *(ForjaExacto *)pe;
    return (int64_t)forja_div128(e.coef, pow10_exacto(e.escala));
}

/* Convierte un entero de 128 bits a double sin depender de __floattidf (no
 * está en el runtime MSVC de clang). */
static double forja_u128_a_double(unsigned __int128 u) {
    double r = 0.0;
    for (int i = 3; i >= 0; i--) {
        uint32_t parte = (uint32_t)(u >> (i * 32));
        r = r * 4294967296.0 + (double)parte;
    }
    return r;
}

double forja_exacto_a_decimal(void *pe) {
    if (!pe) return 0.0;
    ForjaExacto e = *(ForjaExacto *)pe;
    int negativo = e.coef < 0;
    unsigned __int128 abs_coef = negativo
        ? (unsigned __int128)(-(e.coef + 1)) + 1
        : (unsigned __int128)e.coef;
    double numerador = forja_u128_a_double(abs_coef);
    if (negativo) numerador = -numerador;
    double denominador = forja_u128_a_double((unsigned __int128)pow10_exacto(e.escala));
    return numerador / denominador;
}

/* Formato idéntico a `mostrar_exacto` de la VM: punto decimal, sin recortar
 * ceros (150 con escala 2 → "1.50"). */
char *forja_exacto_a_texto(void *pe) {
    if (!pe) return forja_dup("nulo");
    ForjaExacto e = *(ForjaExacto *)pe;
    char crudo[64];
    int n = 0;
    __int128 v = e.coef;
    int negativo = v < 0;
    /* se toma el valor absoluto sin desbordar con el mínimo */
    unsigned __int128 abs_v = negativo ? (unsigned __int128)(-(v + 1)) + 1 : (unsigned __int128)v;
    char digitos[64];
    do {
        digitos[n++] = (char)('0' + (int)forja_umod128(abs_v, 10));
        abs_v = forja_udiv128(abs_v, 10);
    } while (abs_v > 0);
    int total = n + (negativo ? 1 : 0);
    if (e.escala == 0) {
        int k = 0;
        if (negativo) crudo[k++] = '-';
        for (int i = n - 1; i >= 0; i--) crudo[k++] = digitos[i];
        crudo[k] = '\0';
        return forja_dup(crudo);
    }
    /* insertar el punto: (digitos - escala) dígitos enteros */
    int escala = (int)e.escala;
    int k = 0;
    if (negativo) crudo[k++] = '-';
    int enteros = n - escala;
    if (enteros <= 0) {
        crudo[k++] = '0';
        crudo[k++] = '.';
        for (int i = 0; i < -enteros; i++) crudo[k++] = '0';
        for (int i = n - 1; i >= 0; i--) crudo[k++] = digitos[i];
    } else {
        for (int i = n - 1; i >= escala; i--) crudo[k++] = digitos[i];
        crudo[k++] = '.';
        for (int i = escala - 1; i >= 0; i--) crudo[k++] = digitos[i];
    }
    crudo[k] = '\0';
    (void)total;
    return forja_dup(crudo);
}

#endif

#ifndef FORJA_RT_MIN
/* Divide `s` por `sep` y devuelve un arreglo de textos (no incluye el separador). */
void *forja_dividir(const char *s, const char *sep) {
    ForjaArreglo *a = (ForjaArreglo *)forja_arreglo_nuevo(0, 1);
    if (!s || !sep || !*sep) {
        forja_empujar(a, (int64_t)(size_t)forja_dup(s ? s : ""));
        return a;
    }
    size_t lsep = strlen(sep);
    const char *ini = s;
    for (;;) {
        const char *p = strstr(ini, sep);
        size_t n = p ? (size_t)(p - ini) : strlen(ini);
        char *trozo = forja_texto_alloc((int64_t)n + 1);
        memcpy(trozo, ini, n);
        trozo[n] = '\0';
        forja_empujar(a, (int64_t)(size_t)trozo);
        if (!p) break;
        ini = p + lsep;
    }
    return a;
}

/* Recorta espacios (y \t\r\n) de ambos extremos. */
char *forja_recortar(const char *s) {
    if (!s) return forja_dup("");
    while (*s == ' ' || *s == '\t' || *s == '\n' || *s == '\r') s++;
    size_t n = strlen(s);
    while (n > 0) {
        char c = s[n - 1];
        if (c != ' ' && c != '\t' && c != '\n' && c != '\r') break;
        n--;
    }
    char *r = forja_texto_alloc((int64_t)n + 1);
    memcpy(r, s, n);
    r[n] = '\0';
    return r;
}

/* `esperar(ms)`: duerme el hilo actual. */
void forja_esperar(int64_t ms) {
#ifdef _WIN32
    Sleep((DWORD)(ms > 0 ? ms : 0));
#else
    struct timespec ts;
    ts.tv_sec = ms / 1000;
    ts.tv_nsec = (ms % 1000) * 1000000;
    nanosleep(&ts, NULL);
#endif
}

/* ── entrada/salida de línea ──────────────────────────────────────────── */
/* `proveer_entrada(texto)`: cola de líneas que consume `leer()` antes de stdin,
 * con la misma semántica que la VM (separa por \n y recorta cada línea). */
static char **forja_entrada_simulada = NULL;
static size_t forja_entrada_n = 0;
static size_t forja_entrada_pos = 0;

static void forja_entrada_simulada_limpiar(void) {
    if (forja_entrada_simulada) {
        for (size_t k = 0; k < forja_entrada_n; k++) free(forja_entrada_simulada[k]);
        free(forja_entrada_simulada);
    }
    forja_entrada_simulada = NULL;
    forja_entrada_n = 0;
    forja_entrada_pos = 0;
}

void forja_proveer_entrada(const char *s) {
    forja_entrada_simulada_limpiar();
    if (!s || !*s) return;
    size_t lineas = 1;
    for (const char *q = s; *q; q++) {
        if (*q == '\n') lineas++;
    }
    forja_entrada_simulada = (char **)calloc(lineas, sizeof(char *));
    if (!forja_entrada_simulada) return;
    const char *ini = s;
    for (;;) {
        const char *nl = strchr(ini, '\n');
        size_t n = nl ? (size_t)(nl - ini) : strlen(ini);
        while (n > 0 && isspace((unsigned char)*ini)) { ini++; n--; }
        while (n > 0 && isspace((unsigned char)ini[n - 1])) n--;
        char *linea = (char *)malloc(n + 1);
        if (linea) {
            memcpy(linea, ini, n);
            linea[n] = '\0';
            forja_entrada_simulada[forja_entrada_n++] = linea;
        }
        if (!nl) break;
        ini = nl + 1;
    }
}

/* `leer()`: una línea de stdin sin el `\n`; al final de la entrada, `nulo`
 * (NULL), como la VM. */
char *forja_leer_linea(void) {
    if (forja_entrada_pos < forja_entrada_n) {
        const char *linea = forja_entrada_simulada[forja_entrada_pos++];
        size_t n = strlen(linea);
        char *r = forja_texto_alloc((int64_t)n + 1);
        memcpy(r, linea, n + 1);
        return r;
    }
    size_t cap = 128, n = 0;
    char *buf = (char *)malloc(cap);
    if (!buf) return NULL;
    int c;
    while ((c = fgetc(stdin)) != EOF && c != '\n') {
        if (n + 1 >= cap) {
            cap *= 2;
            char *nuevo = (char *)realloc(buf, cap);
            if (!nuevo) {
                free(buf);
                return NULL;
            }
            buf = nuevo;
        }
        buf[n++] = (char)c;
    }
    if (c == EOF && n == 0) {
        free(buf);
        return NULL;
    }
    if (n > 0 && buf[n - 1] == '\r') n--;
    buf[n] = '\0';
    /* Como la VM (`texto_de_lectura`): recorta los espacios de los extremos.
     * Una linea en blanco es texto vacio; solo el fin de entrada es `nulo`. */
    size_t ini = 0, fin = n;
    while (ini < fin && isspace((unsigned char)buf[ini])) ini++;
    while (fin > ini && isspace((unsigned char)buf[fin - 1])) fin--;
    char *r = forja_texto_alloc((int64_t)(fin - ini) + 1);
    memcpy(r, buf + ini, fin - ini);
    r[fin - ini] = '\0';
    free(buf);
    return r;
}

#endif

/* Reloj de pared en milisegundos desde epoch, como
 * `SystemTime::now().duration_since(UNIX_EPOCH)`: lo usan log y perfilado. */
static int64_t forja_epoch_ms(void);

/* `_sistema_tiempo_ms`/`_sistema_tiempo_actual_ms` de la VM devuelven ms desde
 * epoch (SystemTime), no el reloj monótono del proceso. El monotónico
 * (`forja_tiempo_ms`) queda para medir duraciones y uptime. */
int64_t forja_sistema_tiempo_ms(void) { return forja_epoch_ms(); }

static int64_t forja_epoch_ms(void) {
#ifdef _WIN32
    FILETIME ft;
    ULARGE_INTEGER u;
    /* `GetSystemTimePreciseAsFileTime` (100 ns) en vez de
     * `GetSystemTimeAsFileTime` (~1 ms): un `espera_ms` de una ventana recién
     * creada daba 59999 por el redondeo del reloj. */
    GetSystemTimePreciseAsFileTime(&ft);
    u.LowPart = ft.dwLowDateTime;
    u.HighPart = ft.dwHighDateTime;
    return (int64_t)((u.QuadPart - 116444736000000000ULL) / 10000ULL);
#else
    struct timespec ts;
    clock_gettime(CLOCK_REALTIME, &ts);
    return (int64_t)ts.tv_sec * 1000 + ts.tv_nsec / 1000000;
#endif
}

#ifndef FORJA_RT_MIN
/* ── hexadecimal ─────────────────────────────────────────────────────── */
static int forja_hex_valor(unsigned char c) {
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'A' && c <= 'F') return c - 'A' + 10;
    if (c >= 'a' && c <= 'f') return c - 'a' + 10;
    return -1;
}

/* `_hex_decodificar_nativo`: bytes hex → texto (UTF-8 best effort, como
 * `String::from_utf8_lossy` de la VM); "" si el hex es inválido. */
char *forja_hex_decodificar(const char *s) {
    if (!s) return forja_dup("");
    size_t n = strlen(s);
    if (n < 2 || n % 2 != 0) return forja_dup("");
    char *r = forja_texto_alloc((int64_t)(n / 2) + 1);
    for (size_t i = 0; i < n / 2; i++) {
        int alto = forja_hex_valor((unsigned char)s[i * 2]);
        int bajo = forja_hex_valor((unsigned char)s[i * 2 + 1]);
        if (alto < 0 || bajo < 0) {
            return forja_dup("");
        }
        r[i] = (char)((alto << 4) | bajo);
    }
    r[n / 2] = '\0';
    return r;
}

static char *forja_hex_codificar_bytes(const unsigned char *b, size_t n) {
    static const char *const HEX = "0123456789abcdef";
    char *r = forja_texto_alloc((int64_t)(n * 2) + 1);
    for (size_t i = 0; i < n; i++) {
        r[i * 2] = HEX[b[i] >> 4];
        r[i * 2 + 1] = HEX[b[i] & 15];
    }
    r[n * 2] = '\0';
    return r;
}

/* Trozo `[ini, fin)` de un texto como bytes hex (NULL si no es hex par). */
static unsigned char *forja_hex_a_bytes(const char *ini, const char *fin, size_t *n) {
    *n = 0;
    size_t largo = (size_t)(fin - ini);
    if (largo % 2 != 0) return NULL;
    unsigned char *r = (unsigned char *)malloc(largo / 2 + 1);
    if (!r) forja_error("crypto: sin memoria");
    for (size_t i = 0; i < largo / 2; i++) {
        int alto = forja_hex_valor((unsigned char)ini[i * 2]);
        int bajo = forja_hex_valor((unsigned char)ini[i * 2 + 1]);
        if (alto < 0 || bajo < 0) {
            free(r);
            return NULL;
        }
        r[i] = (unsigned char)((alto << 4) | bajo);
    }
    *n = largo / 2;
    return r;
}

/* ── std/binario: datos binarios como hex ─────────────────────────────── */
/* Mismo contrato que `native_registry/binario.rs`: los datos viajan como hex
 * (2 caracteres por byte) y el formato es 'b'/'h'/'i'/'q' con prefijo `le`/`be`
 * por campo; sin prefijo se empaqueta en little endian. */

/* `_binario_empaquetar(formato, valores)`: valores empaquetados, en hex. Una
 * casilla que no existe vale 0 (el `a_entero` de la VM). */
char *forja_binario_empaquetar(const char *formato, void *pv) {
    const ForjaArreglo *a = (const ForjaArreglo *)pv;
    const char *fmt = formato ? formato : "";
    size_t n = strlen(fmt), len = 0, pos = 0;
    unsigned char *buf = (unsigned char *)forja_alloc((int64_t)n * 8 + 8);
    for (size_t i = 0; i < n;) {
        int little = 1;
        size_t salto = 1;
        char ch = fmt[i];
        if (i + 2 < n && fmt[i + 1] == 'e' && (fmt[i] == 'l' || fmt[i] == 'b')) {
            little = fmt[i] == 'l';
            ch = fmt[i + 2];
            salto = 3;
        }
        int64_t val = (a && pos < (size_t)a->len) ? a->datos[pos] : 0;
        size_t ancho = ch == 'b' ? 1 : ch == 'h' ? 2 : ch == 'i' ? 4 : ch == 'q' ? 8 : 0;
        for (size_t k = 0; k < ancho; k++) buf[len++] = (unsigned char)((uint64_t)val >> (8 * k));
        if (!little) {
            for (size_t k = 0; k < ancho / 2; k++) {
                unsigned char t = buf[len - 1 - k];
                buf[len - 1 - k] = buf[len - ancho + k];
                buf[len - ancho + k] = t;
            }
        }
        pos++;
        i += salto;
    }
    return forja_hex_codificar_bytes(buf, len);
}

/* `_binario_desempaquetar(formato, datos)`: los enteros del hex. Un hex
 * inválido devuelve un arreglo vacío (la VM devuelve `Error`). */
void *forja_binario_desempaquetar(const char *formato, const char *datos) {
    const char *fmt = formato ? formato : "";
    const char *hex = datos ? datos : "";
    size_t n = strlen(fmt), noctetos = 0;
    unsigned char *octetos = forja_hex_a_bytes(hex, hex + strlen(hex), &noctetos);
    void *arr = forja_arreglo_nuevo(0, 0);
    if (!octetos) return arr;
    size_t byte_pos = 0;
    int64_t casilla = 0;
    for (size_t i = 0; i < n && byte_pos < noctetos;) {
        int little = 1;
        size_t salto = 1;
        char ch = fmt[i];
        if (i + 2 < n && fmt[i + 1] == 'e' && (fmt[i] == 'l' || fmt[i] == 'b')) {
            little = fmt[i] == 'l';
            ch = fmt[i + 2];
            salto = 3;
        }
        size_t ancho = ch == 'b' ? 1 : ch == 'h' ? 2 : ch == 'i' ? 4 : ch == 'q' ? 8 : 0;
        if (ancho) {
            uint64_t v = 0;
            for (size_t j = 0; j < ancho; j++) {
                /* Los bytes que faltan al final se leen como 0, como la VM. */
                unsigned char b = byte_pos + j < noctetos ? octetos[byte_pos + j] : 0;
                v |= (uint64_t)b << (8 * (little ? j : ancho - 1 - j));
            }
            /* 'b' no se signa y 'h'/'i' sí, igual que el nativo de la VM. */
            int64_t val = ch == 'b' ? (int64_t)octetos[byte_pos]
                         : ch == 'h' ? (int16_t)v
                         : ch == 'i' ? (int32_t)v
                                     : (int64_t)v;
            forja_arreglo_fijar(arr, casilla++, val, 0);
            byte_pos += ancho;
        }
        i += salto;
    }
    free(octetos);
    return arr;
}

/* `_binario_a_hex` y `_binario_desde_hex`: los datos ya son hex, así que son
 * identidad (como los nativos de la VM). */
char *forja_binario_a_hex(const char *datos) { return forja_dup(datos ? datos : ""); }
char *forja_binario_desde_hex(const char *datos) { return forja_dup(datos ? datos : ""); }

/* `_binario_tamano(formato)`: bytes que ocupa el formato. */
int64_t forja_binario_tamano(const char *formato) {
    int64_t total = 0;
    for (const char *p = formato ? formato : ""; *p; p++) {
        if (*p == 'b') total += 1;
        else if (*p == 'h') total += 2;
        else if (*p == 'i') total += 4;
        else if (*p == 'q') total += 8;
    }
    return total;
}

#endif

/* ── argumentos del proceso ───────────────────────────────────────────── */
/* `main` recibe `argc`/`argv` y los guarda acá; `_sistema_argumentos()` los
 * devuelve como arreglo de textos (el primero es la ruta del ejecutable). */
static int32_t forja_argc = 0;
static char **forja_argv = NULL;

void forja_guardar_args(int32_t argc, void *argv) {
    forja_argc = argc;
    forja_argv = (char **)argv;
}

#ifndef FORJA_RT_MIN
void *forja_argumentos(void) {
    int64_t n = forja_argc > 0 ? forja_argc : 0;
    ForjaArreglo *a = (ForjaArreglo *)forja_arreglo_nuevo(n, 1);
    for (int64_t i = 0; i < n; i++) {
        const char *arg = forja_argv ? forja_argv[i] : "";
        a->datos[i] = (int64_t)(intptr_t)forja_dup(arg ? arg : "");
    }
    return a;
}

#endif

#ifndef FORJA_RT_MIN
/* ── archivos: copiar ─────────────────────────────────────────────────── */
/* `_archivo_copiar(origen, destino)`: 0 si copió, -1 si no (como la VM). */
int64_t forja_archivo_copiar(const char *origen, const char *destino) {
    if (!origen || !destino || !*origen || !*destino) return -1;
    FILE *in = fopen(origen, "rb");
    if (!in) return -1;
    FILE *out = fopen(destino, "wb");
    if (!out) {
        fclose(in);
        return -1;
    }
    char buf[65536];
    size_t n;
    int64_t rc = 0;
    while ((n = fread(buf, 1, sizeof buf, in)) > 0) {
        if (fwrite(buf, 1, n, out) != n) {
            rc = -1;
            break;
        }
    }
    if (ferror(in)) rc = -1;
    fclose(in);
    if (fclose(out) != 0) rc = -1;
    return rc;
}

/* ── fechas ───────────────────────────────────────────────────────────── */
static const char *const FORJA_DIAS[] = {"domingo", "lunes", "martes", "miercoles",
                                         "jueves", "viernes", "sabado"};
static const char *const FORJA_MESES[] = {"enero",     "febrero", "marzo",     "abril",
                                          "mayo",      "junio",   "julio",     "agosto",
                                          "septiembre", "octubre", "noviembre", "diciembre"};

/* `_fecha_desde_timestamp(ts)`: "año|mes|dia|hora|minuto|segundo|dia_semana|mes_nombre",
 * con el algoritmo civil (el mismo de `forja-native`). */
char *forja_fecha_desde_timestamp(int64_t ts) {
    int64_t dias = ts / 86400;
    if (ts % 86400 < 0) dias -= 1; /* división euclidiana */
    int64_t resto = ts - dias * 86400;
    int64_t hora = resto / 3600, minuto = (resto % 3600) / 60, segundo = resto % 60;

    int64_t z = dias + 719468;
    int64_t era = (z >= 0 ? z : z - 146096) / 146097;
    int64_t doe = z - era * 146097;
    int64_t yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    int64_t y = yoe + era * 400;
    int64_t doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    int64_t mp = (5 * doy + 2) / 153;
    int64_t d = doy - (153 * mp + 2) / 5 + 1;
    int64_t m = mp < 10 ? mp + 3 : mp - 9;
    if (m <= 2) y += 1;

    static const int t[] = {0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4};
    int64_t ya = m < 3 ? y - 1 : y;
    int64_t dow = (ya + ya / 4 - ya / 100 + ya / 400 + t[m - 1] + d) % 7;

    char *r = forja_texto_alloc(160);
    snprintf(r, 160, "%lld|%lld|%lld|%lld|%lld|%lld|%s|%s", (long long)y, (long long)m,
             (long long)d, (long long)hora, (long long)minuto, (long long)segundo,
             FORJA_DIAS[dow], FORJA_MESES[m - 1]);
    return r;
}

/* ── sha256 (FIPS 180-4) ──────────────────────────────────────────────── */
static uint32_t forja_rotr(uint32_t x, int n) { return (x >> n) | (x << (32 - n)); }

static void forja_sha256_bloque(uint32_t h[8], const unsigned char *p) {
    static const uint32_t K[64] = {
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2};
    uint32_t w[64];
    for (int i = 0; i < 16; i++) {
        w[i] = ((uint32_t)p[i * 4] << 24) | ((uint32_t)p[i * 4 + 1] << 16) |
               ((uint32_t)p[i * 4 + 2] << 8) | (uint32_t)p[i * 4 + 3];
    }
    for (int i = 16; i < 64; i++) {
        uint32_t s0 = forja_rotr(w[i - 15], 7) ^ forja_rotr(w[i - 15], 18) ^ (w[i - 15] >> 3);
        uint32_t s1 = forja_rotr(w[i - 2], 17) ^ forja_rotr(w[i - 2], 19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16] + s0 + w[i - 7] + s1;
    }
    uint32_t a = h[0], b = h[1], c = h[2], d = h[3], e = h[4], f = h[5], g = h[6], hh = h[7];
    for (int i = 0; i < 64; i++) {
        uint32_t S1 = forja_rotr(e, 6) ^ forja_rotr(e, 11) ^ forja_rotr(e, 25);
        uint32_t ch = (e & f) ^ (~e & g);
        uint32_t t1 = hh + S1 + ch + K[i] + w[i];
        uint32_t S0 = forja_rotr(a, 2) ^ forja_rotr(a, 13) ^ forja_rotr(a, 22);
        uint32_t maj = (a & b) ^ (a & c) ^ (b & c);
        uint32_t t2 = S0 + maj;
        hh = g;
        g = f;
        f = e;
        e = d + t1;
        d = c;
        c = b;
        b = a;
        a = t1 + t2;
    }
    h[0] += a;
    h[1] += b;
    h[2] += c;
    h[3] += d;
    h[4] += e;
    h[5] += f;
    h[6] += g;
    h[7] += hh;
}

/* SHA-256 de bytes arbitrarios (FIPS 180-4): lo usan `_sha256` y HMAC. */
static void forja_sha256_bytes_iv(const unsigned char *datos, size_t n,
                                  const uint32_t iv[8], unsigned char salida[32]) {
    uint32_t h[8];
    for (int i = 0; i < 8; i++) h[i] = iv[i];
    size_t bloques = n / 64;
    for (size_t i = 0; i < bloques; i++) forja_sha256_bloque(h, datos + i * 64);
    /* Relleno: 0x80, ceros y la longitud en bits (big endian), en 1 o 2 bloques. */
    unsigned char resto[128];
    size_t sobra = n - bloques * 64;
    if (sobra) memcpy(resto, datos + bloques * 64, sobra);
    resto[sobra] = 0x80;
    size_t total = sobra + 1 + 8 <= 64 ? 64 : 128;
    memset(resto + sobra + 1, 0, total - sobra - 1);
    uint64_t bits = (uint64_t)n * 8;
    for (int i = 0; i < 8; i++) resto[total - 1 - (size_t)i] = (unsigned char)(bits >> (8 * i));
    forja_sha256_bloque(h, resto);
    if (total == 128) forja_sha256_bloque(h, resto + 64);
    for (int i = 0; i < 8; i++) {
        for (int j = 0; j < 4; j++) salida[i * 4 + j] = (unsigned char)(h[i] >> (24 - 8 * j));
    }
}

static void forja_sha256_bytes(const unsigned char *datos, size_t n, unsigned char salida[32]) {
    static const uint32_t IV256[8] = {0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
                                      0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19};
    forja_sha256_bytes_iv(datos, n, IV256, salida);
}

/* `_sha256(texto)`: el hash en hexadecimal minúsculas (64 caracteres). */
char *forja_sha256(const char *s) {
    unsigned char d[32];
    forja_sha256_bytes((const unsigned char *)(s ? s : ""), s ? strlen(s) : 0, d);
    char *r = forja_texto_alloc(65);
    for (int i = 0; i < 32; i++) sprintf(r + i * 2, "%02x", d[i]);
    r[64] = '\0';
    return r;
}

/* ── SHA-512 / SHA-384 / SHA-224 (FIPS 180-4) ──────────────────────────── */
/* Mismas constantes que `forja-native/src/hash.rs`. */
static const uint64_t FORJA_K512[80] = {
    0x428a2f98d728ae22ULL, 0x7137449123ef65cdULL, 0xb5c0fbcfec4d3b2fULL, 0xe9b5dba58189dbbcULL,
    0x3956c25bf348b538ULL, 0x59f111f1b605d019ULL, 0x923f82a4af194f9bULL, 0xab1c5ed5da6d8118ULL,
    0xd807aa98a3030242ULL, 0x12835b0145706fbeULL, 0x243185be4ee4b28cULL, 0x550c7dc3d5ffb4e2ULL,
    0x72be5d74f27b896fULL, 0x80deb1fe3b1696b1ULL, 0x9bdc06a725c71235ULL, 0xc19bf174cf692694ULL,
    0xe49b69c19ef14ad2ULL, 0xefbe4786384f25e3ULL, 0x0fc19dc68b8cd5b5ULL, 0x240ca1cc77ac9c65ULL,
    0x2de92c6f592b0275ULL, 0x4a7484aa6ea6e483ULL, 0x5cb0a9dcbd41fbd4ULL, 0x76f988da831153b5ULL,
    0x983e5152ee66dfabULL, 0xa831c66d2db43210ULL, 0xb00327c898fb213fULL, 0xbf597fc7beef0ee4ULL,
    0xc6e00bf33da88fc2ULL, 0xd5a79147930aa725ULL, 0x06ca6351e003826fULL, 0x142929670a0e6e70ULL,
    0x27b70a8546d22ffcULL, 0x2e1b21385c26c926ULL, 0x4d2c6dfc5ac42aedULL, 0x53380d139d95b3dfULL,
    0x650a73548baf63deULL, 0x766a0abb3c77b2a8ULL, 0x81c2c92e47edaee6ULL, 0x92722c851482353bULL,
    0xa2bfe8a14cf10364ULL, 0xa81a664bbc423001ULL, 0xc24b8b70d0f89791ULL, 0xc76c51a30654be30ULL,
    0xd192e819d6ef5218ULL, 0xd69906245565a910ULL, 0xf40e35855771202aULL, 0x106aa07032bbd1b8ULL,
    0x19a4c116b8d2d0c8ULL, 0x1e376c085141ab53ULL, 0x2748774cdf8eeb99ULL, 0x34b0bcb5e19b48a8ULL,
    0x391c0cb3c5c95a63ULL, 0x4ed8aa4ae3418acbULL, 0x5b9cca4f7763e373ULL, 0x682e6ff3d6b2b8a3ULL,
    0x748f82ee5defb2fcULL, 0x78a5636f43172f60ULL, 0x84c87814a1f0ab72ULL, 0x8cc702081a6439ecULL,
    0x90befffa23631e28ULL, 0xa4506cebde82bde9ULL, 0xbef9a3f7b2c67915ULL, 0xc67178f2e372532bULL,
    0xca273eceea26619cULL, 0xd186b8c721c0c207ULL, 0xeada7dd6cde0eb1eULL, 0xf57d4f7fee6ed178ULL,
    0x06f067aa72176fbaULL, 0x0a637dc5a2c898a6ULL, 0x113f9804bef90daeULL, 0x1b710b35131c471bULL,
    0x28db77f523047d84ULL, 0x32caab7b40c72493ULL, 0x3c9ebe0a15c9bebcULL, 0x431d67c49c100d4cULL,
    0x4cc5d4becb3e42b6ULL, 0x597f299cfc657e2aULL, 0x5fcb6fab3ad6faecULL, 0x6c44198c4a475817ULL
};

static uint64_t forja_ror64(uint64_t x, int n) { return (x >> n) | (x << (64 - n)); }

static void forja_sha512_bloque(uint64_t h[8], const unsigned char *b) {
    uint64_t w[80];
    for (int i = 0; i < 16; i++) {
        w[i] = ((uint64_t)b[i * 8] << 56) | ((uint64_t)b[i * 8 + 1] << 48)
             | ((uint64_t)b[i * 8 + 2] << 40) | ((uint64_t)b[i * 8 + 3] << 32)
             | ((uint64_t)b[i * 8 + 4] << 24) | ((uint64_t)b[i * 8 + 5] << 16)
             | ((uint64_t)b[i * 8 + 6] << 8) | (uint64_t)b[i * 8 + 7];
    }
    for (int i = 16; i < 80; i++) {
        uint64_t s0 = forja_ror64(w[i - 15], 1) ^ forja_ror64(w[i - 15], 8) ^ (w[i - 15] >> 7);
        uint64_t s1 = forja_ror64(w[i - 2], 19) ^ forja_ror64(w[i - 2], 61) ^ (w[i - 2] >> 6);
        w[i] = w[i - 16] + s0 + w[i - 7] + s1;
    }
    uint64_t a = h[0], bb = h[1], c = h[2], d = h[3], e = h[4], f = h[5], g = h[6], hh = h[7];
    for (int i = 0; i < 80; i++) {
        uint64_t S1 = forja_ror64(e, 14) ^ forja_ror64(e, 18) ^ forja_ror64(e, 41);
        uint64_t ch = (e & f) ^ (~e & g);
        uint64_t t1 = hh + S1 + ch + FORJA_K512[i] + w[i];
        uint64_t S0 = forja_ror64(a, 28) ^ forja_ror64(a, 34) ^ forja_ror64(a, 39);
        uint64_t maj = (a & bb) ^ (a & c) ^ (bb & c);
        uint64_t t2 = S0 + maj;
        hh = g; g = f; f = e; e = d + t1;
        d = c; c = bb; bb = a; a = t1 + t2;
    }
    h[0] += a; h[1] += bb; h[2] += c; h[3] += d;
    h[4] += e; h[5] += f; h[6] += g; h[7] += hh;
}

/* SHA-512/384 de bytes arbitrarios. `iv384` elige el IV de SHA-384. */
static void forja_sha512_bytes(const unsigned char *datos, size_t n, int iv384,
                               unsigned char salida[64]) {
    static const uint64_t IV512[8] = {
        0x6a09e667f3bcc908ULL, 0xbb67ae8584caa73bULL, 0x3c6ef372fe94f82bULL,
        0xa54ff53a5f1d36f1ULL, 0x510e527fade682d1ULL, 0x9b05688c2b3e6c1fULL,
        0x1f83d9abfb41bd6bULL, 0x5be0cd19137e2179ULL};
    static const uint64_t IV384[8] = {
        0xcbbb9d5dc1059ed8ULL, 0x629a292a367cd507ULL, 0x9159015a3070dd17ULL,
        0x152fecd8f70e5939ULL, 0x67332667ffc00b31ULL, 0x8eb44a8768581511ULL,
        0xdb0c2e0d64f98fa7ULL, 0x47b5481dbefa4fa4ULL};
    uint64_t h[8];
    for (int i = 0; i < 8; i++) h[i] = iv384 ? IV384[i] : IV512[i];
    size_t bloques = n / 128;
    for (size_t i = 0; i < bloques; i++) forja_sha512_bloque(h, datos + i * 128);
    /* Relleno: 0x80, ceros y la longitud en bits en 128 bits (16 bytes BE). */
    unsigned char resto[256];
    size_t sobra = n - bloques * 128;
    memset(resto, 0, sizeof resto);
    if (sobra) memcpy(resto, datos + bloques * 128, sobra);
    resto[sobra] = 0x80;
    size_t total = (sobra + 1 + 16 <= 128) ? 128 : 256;
    uint64_t bits_altos = (uint64_t)n >> 61;
    uint64_t bits = (uint64_t)n * 8;
    for (int i = 0; i < 8; i++) {
        resto[total - 1 - (size_t)i] = (unsigned char)(bits >> (8 * i));
        resto[total - 9 - (size_t)i] = (unsigned char)(bits_altos >> (8 * i));
    }
    forja_sha512_bloque(h, resto);
    if (total == 256) forja_sha512_bloque(h, resto + 128);
    for (int i = 0; i < 8; i++) {
        for (int j = 0; j < 8; j++) salida[i * 8 + j] = (unsigned char)(h[i] >> (56 - 8 * j));
    }
}

static char *forja_hex_de(const unsigned char *d, size_t n) {
    char *r = forja_texto_alloc((int64_t)(n * 2 + 1));
    for (size_t i = 0; i < n; i++) sprintf(r + i * 2, "%02x", d[i]);
    r[n * 2] = '\0';
    return r;
}

/* `_sha224`: SHA-256 con el IV de SHA-224, truncado a 28 bytes. */
char *forja_sha224(const char *s) {
    static const uint32_t IV224[8] = {
        0xc1059ed8, 0x367cd507, 0x3070dd17, 0xf70e5939,
        0xffc00b31, 0x68581511, 0x64f98fa7, 0xbefa4fa4};
    unsigned char d[32];
    forja_sha256_bytes_iv((const unsigned char *)(s ? s : ""), s ? strlen(s) : 0, IV224, d);
    return forja_hex_de(d, 28);
}

/* `_sha384` / `_sha512`: hex de 96 / 128 caracteres. */
char *forja_sha384(const char *s) {
    unsigned char d[64];
    forja_sha512_bytes((const unsigned char *)(s ? s : ""), s ? strlen(s) : 0, 1, d);
    return forja_hex_de(d, 48);
}

char *forja_sha512(const char *s) {
    unsigned char d[64];
    forja_sha512_bytes((const unsigned char *)(s ? s : ""), s ? strlen(s) : 0, 0, d);
    return forja_hex_de(d, 64);
}

/* ── base64 (RFC 4648, igual que `forja-native/src/base64.rs`) ────────── */
static const char FORJA_B64[] =
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

char *forja_base64_codificar(const char *s) {
    if (!s) s = "";
    size_t n = strlen(s);
    size_t bloques = n / 3, resto = n % 3;
    size_t cap = bloques * 4 + (resto ? 4 : 0);
    char *r = forja_texto_alloc((int64_t)cap + 1);
    char *o = r;
    for (size_t i = 0; i < bloques; i++) {
        unsigned b0 = (unsigned char)s[i * 3];
        unsigned b1 = (unsigned char)s[i * 3 + 1];
        unsigned b2 = (unsigned char)s[i * 3 + 2];
        unsigned v = (b0 << 16) | (b1 << 8) | b2;
        *o++ = FORJA_B64[(v >> 18) & 0x3F];
        *o++ = FORJA_B64[(v >> 12) & 0x3F];
        *o++ = FORJA_B64[(v >> 6) & 0x3F];
        *o++ = FORJA_B64[v & 0x3F];
    }
    if (resto == 1) {
        unsigned v = ((unsigned char)s[n - 1]) << 16;
        *o++ = FORJA_B64[(v >> 18) & 0x3F];
        *o++ = FORJA_B64[(v >> 12) & 0x3F];
        *o++ = '=';
        *o++ = '=';
    } else if (resto == 2) {
        unsigned v = (((unsigned char)s[n - 2]) << 16) | (((unsigned char)s[n - 1]) << 8);
        *o++ = FORJA_B64[(v >> 18) & 0x3F];
        *o++ = FORJA_B64[(v >> 12) & 0x3F];
        *o++ = FORJA_B64[(v >> 6) & 0x3F];
        *o++ = '=';
    }
    *o = '\0';
    return r;
}

static int forja_b64_valor(unsigned char c) {
    if (c == '=') return 0;
    const char *p = strchr(FORJA_B64, (char)c);
    return p ? (int)(p - FORJA_B64) : -1;
}

/* Devuelve "" si el texto no es base64 valido (la capa Forja arma el `Error`). */
char *forja_base64_decodificar(const char *s) {
    if (!s || !*s) return forja_dup("");
    size_t n = strlen(s);
    if (n % 4 != 0) return forja_dup("");
    size_t relleno = 0;
    if (s[n - 1] == '=') relleno = (s[n - 2] == '=') ? 2 : 1;
    size_t bloques = n / 4;
    char *r = forja_texto_alloc((int64_t)(bloques * 3) + 1);
    size_t o = 0;
    for (size_t i = 0; i < bloques; i++) {
        int c0 = forja_b64_valor((unsigned char)s[i * 4]);
        int c1 = forja_b64_valor((unsigned char)s[i * 4 + 1]);
        int c2 = forja_b64_valor((unsigned char)s[i * 4 + 2]);
        int c3 = forja_b64_valor((unsigned char)s[i * 4 + 3]);
        if (c0 < 0 || c1 < 0 || c2 < 0 || c3 < 0) {
            return forja_dup("");
        }
        unsigned v = ((unsigned)c0 << 18) | ((unsigned)c1 << 12) | ((unsigned)c2 << 6) |
                     (unsigned)c3;
        r[o++] = (char)(v >> 16);
        if (relleno < 2 || i + 1 < bloques) r[o++] = (char)(v >> 8);
        if (relleno == 0 || i + 1 < bloques) r[o++] = (char)v;
    }
    r[o] = '\0';
    return r;
}

/* `escribir_linea(s)`: como `escribir` pero con salto de línea. */
void forja_escribir_linea(const char *s) {
    fputs(s ? s : "nulo", stdout);
    fputc('\n', stdout);
}

/* `unir_elementos(arreglo, separador)`: une las casillas como texto, por tag. */
char *forja_unir_elementos(void *pv, const char *sep) {
    ForjaArreglo *a = (ForjaArreglo *)pv;
    const char *s = sep ? sep : "";
    if (!a) return forja_dup("nulo");
    int64_t n = 1;
    for (int64_t i = 0; i < a->len; i++) {
        void *dato = (void *)(intptr_t)a->datos[i];
        switch (forja_tag_de(dato)) {
            case FORJA_T_ARREGLO:
            case FORJA_T_TEXTO:
                n += (int64_t)strlen(forja_tag_de(dato) == FORJA_T_ARREGLO
                                         ? forja_arreglo_a_texto(dato)
                                         : (const char *)dato);
                break;
            default:
                n += 24;
        }
        if (i) n += (int64_t)strlen(s);
    }
    char *r = forja_texto_alloc(n + 1);
    char *p = r;
    for (int64_t i = 0; i < a->len; i++) {
        if (i) {
            size_t l = strlen(s);
            memcpy(p, s, l);
            p += l;
        }
        void *dato = (void *)(intptr_t)a->datos[i];
        int64_t tag = forja_tag_de(dato);
        if (tag == FORJA_T_ARREGLO) {
            const char *t = forja_arreglo_a_texto(dato);
            size_t l = strlen(t);
            memcpy(p, t, l);
            p += l;
        } else if (tag == FORJA_T_TEXTO) {
            const char *t = (const char *)dato;
            size_t l = strlen(t);
            memcpy(p, t, l);
            p += l;
        } else {
            p += sprintf(p, "%lld", (long long)a->datos[i]);
        }
    }
    *p = '\0';
    return r;
}

/* `tipo(v)` cuando el tipo estático no alcanza: los objetos se distinguen por su
 * tag; un escalar sin tag es un entero. */
char *forja_tipo_de(void *v) {
    if (!v) return forja_dup("nulo");
    switch (forja_tag_de(v)) {
        case FORJA_T_TEXTO:
            return forja_dup("texto");
        case FORJA_T_ARREGLO:
            return forja_dup("arreglo");
        case FORJA_T_MAPA:
            return forja_dup("mapa");
        case FORJA_T_NULO:
            return forja_dup("nulo");
        case FORJA_T_CAJA: {
            const int64_t *c = (const int64_t *)v;
            switch (c[0]) {
                case FORJA_VALOR_TEXTO: return forja_dup("texto");
                case FORJA_VALOR_BOOL: return forja_dup("booleano");
                case FORJA_VALOR_DEC: return forja_dup("flotante");
                case FORJA_VALOR_NULO: return forja_dup("nulo");
                default: return forja_dup("entero");
            }
        }
        case FORJA_T_CANAL:
            /* La VM modela el canal como `[emisor, receptor]`: `tipo()` dice
             * "objeto". */
            return forja_dup("objeto");
        default:
            return forja_dup("entero");
    }
}

/* ── introspección de mapas (claves/valores/pares) ────────────────────── */
/* Claves en orden estable: primero las de texto (alfabético) y después las
 * enteras. `_mapa_valores` sigue el mismo orden y `_mapa_pares` devuelve
 * `[clave, valor]`. */
/* Índices de las casillas usadas, con las claves de texto primero. */
static int64_t mapa_indices(ForjaMapa *m, int64_t **out) {
    int64_t *idx = (int64_t *)forja_alloc(m->len > 0 ? m->len * 8 : 8);
    int64_t n = 0;
    for (int64_t i = 0; i < m->cap; i++) {
        if (m->meta[i] & PAR_META_USADO) idx[n++] = i;
    }
    /* selección por clave: texto antes que enteras, cada grupo ordenado */
    for (int64_t i = 0; i < n; i++) {
        for (int64_t j = i + 1; j < n; j++) {
            ForjaPar *a = &m->tabla[idx[i]], *b = &m->tabla[idx[j]];
            int texto_a = (m->meta[idx[i]] & PAR_META_TEXTO) != 0;
            int texto_b = (m->meta[idx[j]] & PAR_META_TEXTO) != 0;
            int intercambiar = 0;
            if (!texto_a && texto_b) {
                intercambiar = 1;
            } else if (texto_a && texto_b) {
                intercambiar = strcmp(a->clave_texto, b->clave_texto) > 0;
            } else if (!texto_a && !texto_b) {
                intercambiar = a->clave > b->clave;
            }
            if (intercambiar) {
                int64_t t = idx[i];
                idx[i] = idx[j];
                idx[j] = t;
            }
        }
    }
    *out = idx;
    return n;
}

void *forja_mapa_claves(void *pm) {
    ForjaMapa *m = (ForjaMapa *)pm;
    if (!m) return forja_arreglo_nuevo(0, 1);
    int64_t *idx;
    int64_t n = mapa_indices(m, &idx);
    ForjaArreglo *r = (ForjaArreglo *)forja_arreglo_nuevo(n, 1);
    for (int64_t i = 0; i < n; i++) {
        ForjaPar *p = &m->tabla[idx[i]];
        if (m->meta[idx[i]] & PAR_META_TEXTO) {
            r->datos[i] = (int64_t)(intptr_t)forja_dup(p->clave_texto);
        } else {
            char *t = forja_a_texto(p->clave);
            r->datos[i] = (int64_t)(intptr_t)t;
        }
    }
    return r;
}

void *forja_mapa_valores(void *pm) {
    ForjaMapa *m = (ForjaMapa *)pm;
    if (!m) return forja_arreglo_nuevo(0, 0);
    int64_t *idx;
    int64_t n = mapa_indices(m, &idx);
    ForjaArreglo *r = (ForjaArreglo *)forja_arreglo_nuevo(n, 0);
    for (int64_t i = 0; i < n; i++) {
        r->datos[i] = m->tabla[idx[i]].valor;
    }
    return r;
}

void *forja_mapa_pares(void *pm) {
    ForjaMapa *m = (ForjaMapa *)pm;
    if (!m) return forja_arreglo_nuevo(0, 0);
    int64_t *idx;
    int64_t n = mapa_indices(m, &idx);
    ForjaArreglo *r = (ForjaArreglo *)forja_arreglo_nuevo(n, 0);
    for (int64_t i = 0; i < n; i++) {
        ForjaPar *p = &m->tabla[idx[i]];
        ForjaArreglo *fila = (ForjaArreglo *)forja_arreglo_nuevo(2, 0);
        if (m->meta[idx[i]] & PAR_META_TEXTO) {
            fila->datos[0] = (int64_t)(intptr_t)forja_dup(p->clave_texto);
        } else {
            fila->datos[0] = p->clave;
        }
        fila->datos[1] = p->valor;
        r->datos[i] = (int64_t)(intptr_t)fila;
    }
    return r;
}

/* ── primitivas de la stdlib (mismas que `forja-native`) ──────────────── */
/* Los módulos `std/archivo`, `std/env` y `std/sistema` llaman a estas
 * primitivas y esperan el **centinela -1** en vez de un aborto: un archivo
 * inexistente es un `Error(...)` manejable, como en la VM. */

/* `_archivo_leer(ruta)`: contenido, o -1. Devuelve el texto como i64 (los bits
 * del puntero) porque el resultado puede ser `texto` o el entero -1. */
int64_t forja_archivo_leer(const char *ruta) {
    if (!ruta || !*ruta) return -1;
    FILE *f = fopen(ruta, "rb");
    if (!f) return -1;
    if (fseek(f, 0, SEEK_END) != 0) {
        fclose(f);
        return -1;
    }
    long n = ftell(f);
    if (n < 0) {
        fclose(f);
        return -1;
    }
    rewind(f);
    char *buf = forja_texto_alloc((int64_t)n + 1);
    size_t leido = fread(buf, 1, (size_t)n, f);
    fclose(f);
    buf[leido] = '\0';
    return (int64_t)(intptr_t)buf;
}

/* `_archivo_leer_binario(ruta)`: bytes del archivo como texto HEX (2 chars
 * por byte), igual que `forja-native`; "" si no se pudo leer. */
char *forja_archivo_leer_binario(const char *ruta) {
    if (!ruta || !*ruta) return forja_dup("");
    FILE *f = fopen(ruta, "rb");
    if (!f) return forja_dup("");
    if (fseek(f, 0, SEEK_END) != 0) { fclose(f); return forja_dup(""); }
    long n = ftell(f);
    if (n < 0) { fclose(f); return forja_dup(""); }
    rewind(f);
    char *out = forja_texto_alloc((int64_t)n * 2 + 1);
    static const char hexd[] = "0123456789abcdef";
    unsigned char buf[4096];
    size_t total = 0, o = 0;
    while (total < (size_t)n) {
        size_t quiero = (size_t)n - total;
        if (quiero > sizeof buf) quiero = sizeof buf;
        size_t leido = fread(buf, 1, quiero, f);
        if (leido == 0) break;
        for (size_t i = 0; i < leido; i++) {
            out[o++] = hexd[(buf[i] >> 4) & 15];
            out[o++] = hexd[buf[i] & 15];
        }
        total += leido;
        if (leido < quiero) break;
    }
    fclose(f);
    out[o] = '\0';
    return out;
}

/* `_base64_codificar_hex(hex)`: decodifica bytes en HEX y los codifica a
 * Base64 directo al buffer de salida (sin materializar el binario). */
static unsigned forja_hex_nibble(unsigned char c) {
    if (c >= '0' && c <= '9') return (unsigned)(c - '0');
    if (c >= 'a' && c <= 'f') return (unsigned)(c - 'a' + 10);
    if (c >= 'A' && c <= 'F') return (unsigned)(c - 'A' + 10);
    return 0;
}
char *forja_base64_codificar_hex(const char *hex) {
    static const char b64[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    size_t lh = hex ? strlen(hex) : 0;
    size_t n = lh / 2;
    size_t outn = ((n + 2) / 3) * 4;
    char *out = forja_texto_alloc((int64_t)outn + 1);
    size_t o = 0, i = 0;
    while (i < n) {
        unsigned b0 = (forja_hex_nibble((unsigned char)hex[i * 2]) << 4)
                    | forja_hex_nibble((unsigned char)hex[i * 2 + 1]);
        unsigned b1 = 0, b2 = 0;
        if (i + 1 < n)
            b1 = (forja_hex_nibble((unsigned char)hex[(i + 1) * 2]) << 4)
               | forja_hex_nibble((unsigned char)hex[(i + 1) * 2 + 1]);
        if (i + 2 < n)
            b2 = (forja_hex_nibble((unsigned char)hex[(i + 2) * 2]) << 4)
               | forja_hex_nibble((unsigned char)hex[(i + 2) * 2 + 1]);
        out[o++] = b64[b0 >> 2];
        out[o++] = b64[((b0 & 3) << 4) | (b1 >> 4)];
        out[o++] = (i + 1 < n) ? b64[((b1 & 15) << 2) | (b2 >> 6)] : '=';
        out[o++] = (i + 2 < n) ? b64[b2 & 63] : '=';
        i += 3;
    }
    out[o] = '\0';
    return out;
}

/* `_archivo_escribir(ruta, contenido)` → 0, o -1. */
int64_t forja_archivo_escribir(const char *ruta, const char *contenido) {
    if (!ruta || !*ruta) return -1;
    FILE *f = fopen(ruta, "wb");
    if (!f) return -1;
    size_t n = contenido ? strlen(contenido) : 0;
    size_t escrito = n ? fwrite(contenido, 1, n, f) : 0;
    fclose(f);
    return escrito == n ? 0 : -1;
}

/* `_archivo_agregar(ruta, contenido)` → 0, o -1. Crea el archivo si no existe. */
int64_t forja_archivo_agregar(const char *ruta, const char *contenido) {
    if (!ruta || !*ruta) return -1;
    FILE *f = fopen(ruta, "ab");
    if (!f) return -1;
    size_t n = contenido ? strlen(contenido) : 0;
    size_t escrito = n ? fwrite(contenido, 1, n, f) : 0;
    fclose(f);
    return escrito == n ? 0 : -1;
}

/* `stat` y no `fopen`: la VM (`Path::exists`) dice que existe para directorios. */
int64_t forja_archivo_existe(const char *ruta) {
    struct stat st;
    if (!ruta || !*ruta) return 0;
    return stat(ruta, &st) == 0 ? 1 : 0;
}

/* `_archivo_eliminar(ruta)` → 0, o -1. */
int64_t forja_archivo_eliminar(const char *ruta) {
    if (!ruta || !*ruta) return -1;
    return remove(ruta) == 0 ? 0 : -1;
}

/* `_archivo_tamano(ruta)` → bytes, o -1 (como `std::fs::metadata().len()`). */
int64_t forja_archivo_tamano(const char *ruta) {
    struct stat st;
    if (!ruta || !*ruta) return -1;
    if (stat(ruta, &st) != 0) return -1;
    return (int64_t)st.st_size;
}

/* `_sistema_variable_entorno(nombre)` → texto, o `nulo` (NULL). */
char *forja_env_obtener(const char *nombre) {
    if (!nombre) return NULL;
    const char *v = getenv(nombre);
    return v ? forja_dup(v) : NULL;
}

int64_t forja_env_existe(const char *nombre) {
    return nombre && getenv(nombre) ? 1 : 0;
}

void forja_env_establecer(const char *nombre, const char *valor) {
    if (!nombre) return;
#ifdef _WIN32
    _putenv_s(nombre, valor ? valor : "");
#else
    setenv(nombre, valor ? valor : "", 1);
#endif
}

/* En Windows `_putenv_s(nombre, "")` deja la variable *vacía* (definida), no
 * ausente: `shortcut:` a diferencia de la VM, `existe_variable` da verdadero
 * después de `eliminar`; alinear cuando Windows exponga `unsetenv`. */
void forja_env_eliminar(const char *nombre) {
    if (!nombre) return;
#ifdef _WIN32
    _putenv_s(nombre, "");
#else
    unsetenv(nombre);
#endif
}

/* `_sistema_so()`: el mismo nombre que `std::env::consts::OS`. */
char *forja_sistema_so(void) {
#ifdef _WIN32
    return forja_dup("windows");
#elif defined(__APPLE__)
    return forja_dup("macos");
#else
    return forja_dup("linux");
#endif
}

char *forja_sistema_directorio_actual(void) {
    char buf[4096];
    if (!getcwd(buf, sizeof buf)) return forja_dup("");
    return forja_dup(buf);
}

/* Directorio temporal sin separador final (la VM lo recorta igual). */
char *forja_sistema_directorio_temporal(void) {
    const char *t = getenv("TEMP");
    if (!t || !*t) t = getenv("TMP");
    if (!t || !*t) t = getenv("TMPDIR");
#ifndef _WIN32
    if (!t || !*t) t = "/tmp";
#endif
    if (!t || !*t) t = ".";
    size_t n = strlen(t);
        while (n > 1 && (t[n - 1] == '/' || t[n - 1] == (char)92)) n--;
    char *r = forja_texto_alloc((int64_t)n + 1);
    memcpy(r, t, n);
    r[n] = '\0';
    return r;
}

char *forja_sistema_hostname(void) {
    const char *h = getenv("COMPUTERNAME");
    if (!h || !*h) h = getenv("HOSTNAME");
    return forja_dup(h && *h ? h : "desconocido");
}

char *forja_sistema_usuario(void) {
    const char *u = getenv("USERNAME");
    if (!u || !*u) u = getenv("USER");
    return forja_dup(u ? u : "");
}

#ifndef FORJA_VERSION
#define FORJA_VERSION "desconocida"
#endif
char *forja_version_forja(void) { return forja_dup(FORJA_VERSION); }

int64_t forja_sistema_cpus(void) {
#ifdef _WIN32
    SYSTEM_INFO si;
    GetSystemInfo(&si);
    return (int64_t)si.dwNumberOfProcessors;
#else
    long n = sysconf(_SC_NPROCESSORS_ONLN);
    return n > 0 ? (int64_t)n : 1;
#endif
}

/* `_sistema_salir(codigo)`: volcar la salida antes de salir, como la VM. */
void forja_sistema_salir(int64_t codigo) {
    fflush(NULL);
    exit((int)codigo);
}

/* ═══════════════════════════════════════════════════════════════════════
 * Primitivas de la stdlib que no tenían equivalente nativo.
 *
 * Cada función copia la semántica de su gemela de la VM
 * (`compiler/forja-native/src/native_registry/*.rs`): el mismo `Texto` de
 * entrada da el mismo `Texto`/`i64`. Los objetos de Forja (Timer,
 * ReportePerfilado) se arman acá con el layout de la clase —palabra 0 = tag de
 * la clase, después los campos en orden de declaración— porque las palabras del
 * objeto son i64/ptr y la memoria es la misma que escribiría el lowering.
 * ═══════════════════════════════════════════════════════════════════════ */

/* ── rutas (`std/ruta`) ───────────────────────────────────────────────── */
/* Mismo criterio que `std::path`: separadores `/` y `\` y se devuelve siempre
 * `/` (la VM hace `to_string_lossy().replace('\\', "/")`). */

static int forja_es_sep(char c) { return c == '/' || c == (char)92; }

/* `Path::is_absolute`: en Windows hace falta unidad y raíz, o UNC. */
static int forja_ruta_es_abs(const char *s) {
    if (!s || !*s) return 0;
#ifdef _WIN32
    if (forja_es_sep(s[0]) && forja_es_sep(s[1])) return 1;
    return ((s[0] >= 'A' && s[0] <= 'Z') || (s[0] >= 'a' && s[0] <= 'z')) && s[1] == ':' &&
           forja_es_sep(s[2]);
#else
    return s[0] == '/';
#endif
}

/* Copia `s` cambiando los separadores por `/`. */
static char *forja_ruta_barras(const char *s) {
    if (!s) return forja_dup("");
    char *r = forja_texto_alloc((int64_t)strlen(s) + 1);
    size_t i = 0;
    for (const char *p = s; *p; p++) r[i++] = forja_es_sep(*p) ? '/' : *p;
    r[i] = '\0';
    return r;
}

/* `Path::components()`: descarta los componentes vacíos y `.`, conserva `..`. */
char *forja_ruta_normalizar(const char *s) {
    if (!s) return forja_dup("");
    size_t n = strlen(s);
    char *r = forja_texto_alloc((int64_t)n + 3);
    size_t o = 0;
    const char *p = s;
    /* Prefijo de unidad (`C:`) y raíz. */
    if (n >= 2 && ((p[0] >= 'A' && p[0] <= 'Z') || (p[0] >= 'a' && p[0] <= 'z')) && p[1] == ':') {
        r[o++] = p[0];
        r[o++] = ':';
        p += 2;
        if (forja_es_sep(*p)) {
            r[o++] = '/';
            p++;
        }
    } else if (forja_es_sep(*p)) {
        r[o++] = '/';
        p++;
    }
    while (*p) {
        const char *ini = p;
        while (*p && !forja_es_sep(*p)) p++;
        size_t largo = (size_t)(p - ini);
        while (forja_es_sep(*p)) p++;
        if (largo == 0 || (largo == 1 && ini[0] == '.')) continue;
        if (o && r[o - 1] != '/') r[o++] = '/';
        memcpy(r + o, ini, largo);
        o += largo;
    }
    r[o] = '\0';
    return r;
}

/* `Path::join`: si la parte es absoluta gana ella; si la base ya termina en
 * separador no se agrega otro. */
char *forja_ruta_unir(const char *base, const char *parte) {
    if (!base) base = "";
    if (!parte) parte = "";
    size_t lb = strlen(base), lp = strlen(parte);
    if (!*parte || forja_ruta_es_abs(parte)) return forja_ruta_barras(parte);
    if (!*base) return forja_ruta_barras(parte);
    int pegado = forja_es_sep(base[lb - 1]);
    char *completa = forja_texto_alloc((int64_t)(lb + lp + 2));
    memcpy(completa, base, lb);
    memcpy(completa + lb + (pegado ? 0 : 1), parte, lp);
    if (!pegado) completa[lb] = '/';
    completa[lb + lp + (pegado ? 0 : 1)] = '\0';
    return forja_ruta_barras(completa);
}

/* Último componente (`Path::file_name`): NULL si la ruta termina en `..` o no
 * tiene componentes. */
static const char *forja_ruta_ultimo(const char *s, size_t *largo) {
    if (!s) return NULL;
    size_t n = strlen(s);
    while (n > 0 && forja_es_sep(s[n - 1])) n--;
    if (n == 0) return NULL;
    size_t ini = n;
    while (ini > 0 && !forja_es_sep(s[ini - 1])) ini--;
    if (n - ini == 2 && s[ini] == '.' && s[ini + 1] == '.') return NULL;
    *largo = n - ini;
    return s + ini;
}

/* `Path::extension`: sin extensión → "", y `.oculto` no tiene. */
char *forja_ruta_extension(const char *s) {
    size_t l = 0;
    const char *nombre = forja_ruta_ultimo(s, &l);
    if (!nombre) return forja_dup("");
    size_t punto = l;
    while (punto > 0 && nombre[punto - 1] != '.') punto--;
    if (punto <= 1) return forja_dup("");
    return forja_dup(nombre + punto);
}

/* `Path::with_extension("")`: corta en el punto de la extensión. */
char *forja_ruta_sin_extension(const char *s) {
    size_t l = 0;
    const char *nombre = forja_ruta_ultimo(s, &l);
    if (!nombre) return forja_ruta_barras(s);
    size_t punto = l;
    while (punto > 0 && nombre[punto - 1] != '.') punto--;
    if (punto <= 1) return forja_ruta_barras(s);
    size_t corte = (size_t)(nombre - s) + punto - 1;
    char *r = forja_texto_alloc((int64_t)corte + 1);
    size_t i = 0;
    for (size_t k = 0; k < corte; k++) r[i++] = forja_es_sep(s[k]) ? '/' : s[k];
    r[i] = '\0';
    return r;
}

char *forja_ruta_nombre_archivo(const char *s) {
    size_t l = 0;
    const char *nombre = forja_ruta_ultimo(s, &l);
    if (!nombre) return forja_dup("");
    char *r = forja_texto_alloc((int64_t)l + 1);
    memcpy(r, nombre, l);
    r[l] = '\0';
    return r;
}

/* `Path::parent`. shortcut: en Windows el prefijo de unidad pierde la raíz
 * (`C:/a` → `C:`, la VM da `C:/`); alinear si aparece un caso real. */
char *forja_ruta_dir_padre(const char *s) {
    size_t l = 0;
    const char *nombre = forja_ruta_ultimo(s, &l);
    if (!nombre) return forja_dup("");
    size_t corte = (size_t)(nombre - s);
    int es_raiz = corte > 0 && forja_es_sep(s[0]);
    while (corte > 0 && forja_es_sep(s[corte - 1])) corte--;
    if (corte == 0) return forja_dup(es_raiz ? "/" : "");
    char *r = forja_texto_alloc((int64_t)corte + 1);
    size_t i = 0;
    for (size_t k = 0; k < corte; k++) r[i++] = forja_es_sep(s[k]) ? '/' : s[k];
    r[i] = '\0';
    return r;
}

/* `Path::is_absolute`. */
int64_t forja_ruta_es_absoluta(const char *s) { return forja_ruta_es_abs(s) ? 1 : 0; }

/* `ruta.absoluta`: la ruta tal cual si ya es absoluta; si no, cwd + ruta. "" si
 * no hay cwd (la VM devuelve `nulo`; `std/ruta` compara contra ""). */
char *forja_ruta_absoluta(const char *s) {
    if (forja_ruta_es_abs(s)) return forja_ruta_barras(s);
    char cwd[4096];
    if (!getcwd(cwd, sizeof cwd)) return forja_dup("");
    return forja_ruta_unir(cwd, s);
}

/* `std::path::MAIN_SEPARATOR`. */
char *forja_ruta_separador(void) {
#ifdef _WIN32
    return forja_dup("\\");
#else
    return forja_dup("/");
#endif
}

/* ── log (`std/log`) ──────────────────────────────────────────────────── */
static int64_t forja_log_nivel = 1; /* INFO, como el OnceLock de la VM */
static char *forja_log_archivo = NULL;

static int64_t forja_log_nivel_num(const char *nivel) {
    if (!nivel) return 1;
    if (strcmp(nivel, "DEBUG") == 0) return 0;
    if (strcmp(nivel, "INFO") == 0) return 1;
    if (strcmp(nivel, "ADVERTENCIA") == 0) return 2;
    if (strcmp(nivel, "ERROR") == 0) return 3;
    if (strcmp(nivel, "CRITICAL") == 0) return 4;
    return 1;
}

void forja_log_configurar(const char *nivel, const char *archivo) {
    forja_log_nivel = forja_log_nivel_num(nivel);
    forja_log_archivo = forja_dup(archivo ? archivo : "");
}

/* `[timestamp_ms] [NIVEL] mensaje`: a stderr, o al archivo si se configuró uno. */
void forja_log_escribir(const char *nivel, const char *mensaje) {
    if (forja_log_nivel_num(nivel) < forja_log_nivel) return;
    const char *n = nivel ? nivel : "";
    const char *m = mensaje ? mensaje : "";
    int64_t ts = forja_epoch_ms();
    FILE *f = stderr;
    int abrir = forja_log_archivo && *forja_log_archivo;
    if (abrir) {
        f = fopen(forja_log_archivo, "a");
        if (!f) return;
    }
    fprintf(f, "[%lld] [%s] %s\n", (long long)ts, n, m);
    if (abrir) fclose(f);
}

/* ── env (`std/env`) ──────────────────────────────────────────────────── */
#ifdef _WIN32
extern char **_environ;
#define FORJA_ENVIRON _environ
#else
extern char **environ;
#define FORJA_ENVIRON environ
#endif

/* `std/env.fa` distingue "no parseable" por `val == nulo` (bits 0), así que
 * NULL es la respuesta correcta para un texto que no es un entero. */
char *forja_env_parsear_entero(const char *s) {
    if (!s) return NULL;
    const char *p = s;
    while (*p && isspace((unsigned char)*p)) p++;
    char *fin = NULL;
    long long v = strtoll(p, &fin, 10);
    if (fin == p) return NULL;
    while (*fin && isspace((unsigned char)*fin)) fin++;
    if (*fin) return NULL;
    return forja_a_texto((int64_t)v);
}

/* Misma lista y en el mismo orden que `nativo_env_parsear_booleano`. */
int64_t forja_env_parsear_booleano(const char *s) {
    if (!s) return 0;
    char bajo[8];
    size_t n = strlen(s);
    if (n >= sizeof bajo) return 0;
    for (size_t i = 0; i <= n; i++) bajo[i] = (char)tolower((unsigned char)s[i]);
    return (strcmp(bajo, "true") == 0 || strcmp(bajo, "1") == 0 || strcmp(bajo, "yes") == 0 ||
            strcmp(bajo, "verdadero") == 0 || strcmp(bajo, "si") == 0)
               ? 1
               : 0;
}

/* `$VAR` / `${VAR}` → valor ("" si no está definida), como `simple_env_expand`. */
char *forja_env_expandir(const char *s) {
    if (!s) return forja_dup("");
    size_t n = strlen(s);
    char *r = forja_texto_alloc((int64_t)n + 1);
    size_t o = 0;
    for (const char *p = s; *p;) {
        if (*p != '$') {
            r[o++] = *p++;
            continue;
        }
        p++;
        char nombre[256];
        size_t k = 0;
        if (*p == '{') {
            p++;
            while (*p && *p != '}' && k + 1 < sizeof nombre) nombre[k++] = *p++;
            if (*p == '}') p++;
        } else {
            while ((isalnum((unsigned char)*p) || *p == '_') && k + 1 < sizeof nombre)
                nombre[k++] = *p++;
        }
        nombre[k] = '\0';
        const char *valor = k ? getenv(nombre) : NULL;
        for (const char *q = valor ? valor : ""; *q; q++) r[o++] = *q;
    }
    r[o] = '\0';
    return r;
}

/* `_env_todos()`: arreglo de pares `[nombre, valor]`. */
void *forja_env_todos(void) {
    int64_t n = 0;
    for (char **e = FORJA_ENVIRON; e && *e; e++) n++;
    ForjaArreglo *todos = (ForjaArreglo *)forja_arreglo_nuevo(n, 1);
    int64_t i = 0;
    for (char **e = FORJA_ENVIRON; e && *e; e++) {
        const char *par = *e;
        const char *igual = strchr(par, '=');
        size_t lk = igual ? (size_t)(igual - par) : strlen(par);
        char *clave = forja_texto_alloc((int64_t)lk + 1);
        memcpy(clave, par, lk);
        clave[lk] = '\0';
        ForjaArreglo *uno = (ForjaArreglo *)forja_arreglo_nuevo(2, 1);
        uno->datos[0] = (int64_t)(intptr_t)clave;
        uno->datos[1] = (int64_t)(intptr_t)forja_dup(igual ? igual + 1 : "");
        todos->datos[i++] = (int64_t)(intptr_t)uno;
    }
    return todos;
}

/* Línea `CLAVE=valor` por renglón; ignora vacías y `#` (como la VM). */
void forja_env_cargar_desde_texto(const char *texto) {
    if (!texto) return;
    const char *p = texto;
    while (*p) {
        const char *fin = strchr(p, '\n');
        size_t largo = fin ? (size_t)(fin - p) : strlen(p);
        char *linea = forja_texto_alloc((int64_t)largo + 1);
        memcpy(linea, p, largo);
        linea[largo] = '\0';
        p = fin ? fin + 1 : p + largo;
        char *ini = linea;
        while (*ini && isspace((unsigned char)*ini)) ini++;
        char *ult = ini + strlen(ini);
        while (ult > ini && isspace((unsigned char)ult[-1])) *--ult = '\0';
        if (!*ini || *ini == '#') continue;
        char *igual = strchr(ini, '=');
        if (!igual) continue;
        *igual = '\0';
        char *clave = ini;
        char *valor = igual + 1;
        while (*valor && isspace((unsigned char)*valor)) valor++;
        forja_env_establecer(clave, valor);
    }
}

/* ── url (`std/url`) ──────────────────────────────────────────────────── */
/* `esquema`, `host`, `puerto`, `ruta`, `query` en un mapa de textos, con el
 * mismo corte que `nativo_url_parsear`. */
void *forja_url_parsear(const char *url) {
    const char *u = url ? url : "";
    const char *sep = strstr(u, "://");
    const char *resto = u;
    size_t l_esq = 0;
    if (sep && !strstr(sep + 3, "://")) {
        l_esq = (size_t)(sep - u);
        resto = sep + 3;
    }
    const char *interrogacion = strchr(resto, '?');
    size_t l_host_ruta = interrogacion ? (size_t)(interrogacion - resto) : strlen(resto);
    const char *query = interrogacion ? interrogacion + 1 : "";
    const char *barra = memchr(resto, '/', l_host_ruta);
    size_t l_anfitrion = barra ? (size_t)(barra - resto) : l_host_ruta;
    const char *ruta = barra ? barra : "/";
    const char *dos_puntos = memchr(resto, ':', l_anfitrion);
    size_t l_host = dos_puntos ? (size_t)(dos_puntos - resto) : l_anfitrion;

    size_t l_ruta = 0;
    while (ruta[l_ruta] && ruta[l_ruta] != '?') l_ruta++;

    void *m = forja_mapa_nuevo();
    struct {
        const char *clave;
        const char *valor;
        size_t largo;
    } partes[5] = {
        {"esquema", u, l_esq},
        {"host", resto, l_host},
        {"puerto", dos_puntos ? dos_puntos + 1 : "", dos_puntos ? l_anfitrion - l_host - 1 : 0},
        {"ruta", ruta, l_ruta},
        {"query", query, strlen(query)},
    };
    for (int i = 0; i < 5; i++) {
        char *clave = forja_dup(partes[i].clave);
        char *valor = forja_texto_alloc((int64_t)partes[i].largo + 1);
        memcpy(valor, partes[i].valor, partes[i].largo);
        valor[partes[i].largo] = '\0';
        forja_mapa_fijar_texto(m, clave, (int64_t)(intptr_t)valor, 1);
    }
    return m;
}

/* `_url_codificar`: percent-encoding con `+` para el espacio y `-._~`
 * reservados, igual que `nativo_url_codificar`. */
char *forja_url_codificar(const char *s) {
    const char *t = s ? s : "";
    size_t n = strlen(t);
    char *r = forja_texto_alloc((int64_t)(n * 3 + 1));
    size_t j = 0;
    for (size_t i = 0; i < n; i++) {
        unsigned char b = (unsigned char)t[i];
        if ((b >= 'A' && b <= 'Z') || (b >= 'a' && b <= 'z') || (b >= '0' && b <= '9')
            || b == '-' || b == '.' || b == '_' || b == '~') {
            r[j++] = (char)b;
        } else if (b == ' ') {
            r[j++] = '+';
        } else {
            r[j++] = '%';
            r[j++] = "0123456789ABCDEF"[b >> 4];
            r[j++] = "0123456789ABCDEF"[b & 0x0F];
        }
    }
    r[j] = '\0';
    return r;
}

/* `_url_decodificar`: `+` es espacio y `%XX` un byte; un `%` suelto queda tal
 * cual, como en `nativo_url_decodificar`. */
char *forja_url_decodificar(const char *s) {
    const char *t = s ? s : "";
    size_t n = strlen(t);
    char *r = forja_texto_alloc((int64_t)(n + 1));
    size_t j = 0;
    for (size_t i = 0; i < n; i++) {
        unsigned char b = (unsigned char)t[i];
        if (b == '+') {
            r[j++] = ' ';
        } else if (b == '%' && i + 2 < n && isxdigit((unsigned char)t[i + 1])
                   && isxdigit((unsigned char)t[i + 2])) {
            char par[3] = {t[i + 1], t[i + 2], '\0'};
            r[j++] = (char)strtol(par, NULL, 16);
            i += 2;
        } else {
            r[j++] = (char)b;
        }
    }
    r[j] = '\0';
    return r;
}

/* `_query_parsear("a=1&b=2")`: mapa clave→valor (clave sin valor → ""). */
void *forja_query_parsear(const char *query) {
    const char *q = query ? query : "";
    void *m = forja_mapa_nuevo();
    const char *inicio = q;
    while (1) {
        const char *fin = strchr(inicio, '&');
        size_t largo = fin ? (size_t)(fin - inicio) : strlen(inicio);
        if (largo > 0) {
            const char *igual = memchr(inicio, '=', largo);
            size_t l_clave = igual ? (size_t)(igual - inicio) : largo;
            size_t l_valor = igual ? largo - l_clave - 1 : 0;
            char *cruda = forja_texto_alloc((int64_t)l_clave + 1);
            memcpy(cruda, inicio, l_clave);
            cruda[l_clave] = '\0';
            char *valor_crudo = forja_texto_alloc((int64_t)l_valor + 1);
            if (l_valor) memcpy(valor_crudo, inicio + l_clave + 1, l_valor);
            valor_crudo[l_valor] = '\0';
            /* Clave y valor se decodifican (`+` es espacio, `%XX` un byte). */
            char *clave = forja_url_decodificar(cruda);
            char *valor = forja_url_decodificar(valor_crudo);
            forja_mapa_fijar_texto(m, clave, (int64_t)(intptr_t)valor, 1);
        }
        if (!fin) break;
        inicio = fin + 1;
    }
    return m;
}

/* `_url_construir(esquema, host, puerto, ruta, query)`: inverso del parser
 * (puerto 0 = sin puerto, query vacía = sin `?`), como `nativo_url_construir`. */
char *forja_url_construir(const char *esq, const char *host, int64_t puerto,
                          const char *ruta, const char *query) {
    const char *e = esq ? esq : "";
    const char *h = host ? host : "";
    const char *r = ruta ? ruta : "";
    const char *q = query ? query : "";
    char puerto_txt[32];
    puerto_txt[0] = '\0';
    if (puerto > 0) snprintf(puerto_txt, sizeof puerto_txt, ":%lld", (long long)puerto);
    size_t n = strlen(e) + 3 + strlen(h) + strlen(puerto_txt) + strlen(r) + strlen(q) + 2;
    char *salida = forja_texto_alloc((int64_t)n);
    snprintf(salida, n, "%s://%s%s%s%s%s", e, h, puerto_txt, r, q[0] ? "?" : "", q);
    return salida;
}

/* ── fechas (`std/fecha`) ─────────────────────────────────────────────── */
/* Días desde 1970-01-01 de una fecha civil (algoritmo de la VM). */
static int64_t forja_dias_desde_civil(int64_t anio, int64_t mes, int64_t dia) {
    int64_t y = mes <= 2 ? anio - 1 : anio;
    int64_t era = (y >= 0 ? y : y - 399) / 400;
    int64_t yoe = y - era * 400;
    int64_t mp = mes > 2 ? mes - 3 : mes + 9;
    int64_t doy = (153 * mp + 2) / 5 + dia - 1;
    int64_t doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    return era * 146097 + doe - 719468;
}

/* `_fecha_a_timestamp(año, mes, dia, hora, minuto, segundo)`: segundos desde
 * epoch. Un componente fuera de rango devuelve -1 (la VM aborta con error). */
int64_t forja_fecha_a_timestamp(int64_t anio, int64_t mes, int64_t dia, int64_t hora, int64_t minuto,
                               int64_t segundo) {
    if (mes < 1 || mes > 12 || dia < 1 || dia > 31 || hora < 0 || hora > 23 || minuto < 0 ||
        minuto > 59 || segundo < 0 || segundo > 59)
        return -1;
    return forja_dias_desde_civil(anio, mes, dia) * 86400 + hora * 3600 + minuto * 60 + segundo;
}

/* ── archivos: mover, info y directorios (`std/archivo`) ──────────────── */
/* `_archivo_mover(origen, destino)`: 0 si movió, -1 si no (como la VM). */
int64_t forja_archivo_mover(const char *origen, const char *destino) {
    if (!origen || !destino || !*origen || !*destino) return -1;
    if (rename(origen, destino) != 0) return -1;
    return 0;
}

/* `_archivo_info(ruta)`: "tamano:N;es_directorio:bool;es_archivo:bool;permisos:
 * texto;modificado:segundos", o -1 si no existe (la VM devuelve -1). */
int64_t forja_archivo_info(const char *ruta) {
    if (!ruta || !*ruta) return -1;
    struct stat st;
    if (stat(ruta, &st) != 0) return -1;
    int es_dir = (st.st_mode & S_IFMT) == S_IFDIR;
    int es_archivo = (st.st_mode & S_IFMT) == S_IFREG;
    int solo_lectura = (st.st_mode & S_IWRITE) == 0;
    char *r = forja_texto_alloc(160);
    snprintf(r, 160, "tamano:%lld;es_directorio:%s;es_archivo:%s;permisos:%s;modificado:%lld",
             (long long)st.st_size, es_dir ? "true" : "false", es_archivo ? "true" : "false",
             solo_lectura ? "solo_lectura" : "lectura_escritura", (long long)st.st_mtime);
    return (int64_t)(intptr_t)r;
}

/* `_directorio_crear`: crea la ruta y los padres (como `create_dir_all`). */
int64_t forja_directorio_crear(const char *ruta) {
    if (!ruta || !*ruta) return -1;
    char *copia = forja_dup(ruta);
    /* En Windows el prefijo `C:` no se puede crear como directorio. */
    char *desde = copia + 1;
    if (((copia[0] >= 'A' && copia[0] <= 'Z') || (copia[0] >= 'a' && copia[0] <= 'z')) &&
        copia[1] == ':' && forja_es_sep(copia[2]))
        desde = copia + 3;
    for (char *p = desde; *p; p++) {
        if (!forja_es_sep(*p)) continue;
        *p = '\0';
#ifdef _WIN32
        if (_mkdir(copia) != 0 && errno != EEXIST) return -1;
#else
        if (mkdir(copia, 0777) != 0 && errno != EEXIST) return -1;
#endif
        *p = '/';
    }
#ifdef _WIN32
    if (_mkdir(copia) != 0 && errno != EEXIST) return -1;
#else
    if (mkdir(copia, 0777) != 0 && errno != EEXIST) return -1;
#endif
    return 0;
}

/* `_directorio_eliminar`. shortcut: sólo directorios vacíos (la VM borra
 * recursivo con `remove_dir_all`); ampliar cuando haga falta. */
/* Borra el directorio y todo su contenido, como `remove_dir_all` de la VM.
 * `rmdir`/`_rmdir` solos fallan si el directorio no está vacío. */
static int forja_borrar_arbol(const char *ruta) {
    size_t n = strlen(ruta);
    char *patron = (char *)malloc(n + 3);
    if (!patron) return -1;
    memcpy(patron, ruta, n);
    if (n && !forja_es_sep(patron[n - 1])) patron[n++] = '/';
    patron[n] = '*';
    patron[n + 1] = '\0';

    int ok = 0;
#ifdef _WIN32
    WIN32_FIND_DATAA datos;
    HANDLE h = FindFirstFileA(patron, &datos);
    if (h != INVALID_HANDLE_VALUE) {
        do {
            const char *nombre = datos.cFileName;
            if (!strcmp(nombre, ".") || !strcmp(nombre, "..")) continue;
            size_t m = n - 1 + strlen(nombre) + 2;
            char *hijo = (char *)malloc(m);
            if (!hijo) { ok = -1; break; }
            snprintf(hijo, m, "%s/%s", ruta, nombre);
            if (datos.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) {
                if (forja_borrar_arbol(hijo) != 0) ok = -1;
            } else if (!DeleteFileA(hijo)) {
                ok = -1;
            }
            free(hijo);
        } while (FindNextFileA(h, &datos));
        FindClose(h);
    }
#else
    DIR *d = opendir(ruta);
    if (d) {
        struct dirent *e;
        while ((e = readdir(d)) != NULL) {
            const char *nombre = e->d_name;
            if (!strcmp(nombre, ".") || !strcmp(nombre, "..")) continue;
            size_t m = n - 1 + strlen(nombre) + 2;
            char *hijo = (char *)malloc(m);
            if (!hijo) { ok = -1; break; }
            snprintf(hijo, m, "%s/%s", ruta, nombre);
            struct stat st;
            if (stat(hijo, &st) == 0 && S_ISDIR(st.st_mode)) {
                if (forja_borrar_arbol(hijo) != 0) ok = -1;
            } else if (remove(hijo) != 0) {
                ok = -1;
            }
            free(hijo);
        }
        closedir(d);
    } else {
        ok = -1;
    }
#endif
    free(patron);
    if (ok != 0) return -1;
#ifdef _WIN32
    return _rmdir(ruta) == 0 ? 0 : -1;
#else
    return rmdir(ruta) == 0 ? 0 : -1;
#endif
}

int64_t forja_directorio_eliminar(const char *ruta) {
    if (!ruta || !*ruta) return -1;
    return forja_borrar_arbol(ruta) == 0 ? 0 : -1;
}

/* `_directorio_listar`: nombres separados por "\n" ("" si está vacío), -1 si no
 * se puede abrir. */
int64_t forja_directorio_listar(const char *ruta) {
    if (!ruta || !*ruta) return -1;
    size_t n = strlen(ruta);
    char *patron = forja_texto_alloc((int64_t)n + 3);
    memcpy(patron, ruta, n);
    if (n && !forja_es_sep(patron[n - 1])) patron[n++] = '/';
    patron[n] = '*';
    patron[n + 1] = '\0';

    char *salida = forja_texto_alloc(1);
    size_t usado = 0, cap = 0;
    int encontrado = 0;
#ifdef _WIN32
    WIN32_FIND_DATAA datos;
    HANDLE h = FindFirstFileA(patron, &datos);
    if (h == INVALID_HANDLE_VALUE) return -1;
    do {
        const char *nombre = datos.cFileName;
        if (strcmp(nombre, ".") == 0 || strcmp(nombre, "..") == 0) continue;
        size_t l = strlen(nombre);
        if (usado + l + 2 > cap) {
            cap = (usado + l + 2) * 2;
            char *nuevo = forja_texto_alloc((int64_t)cap);
            memcpy(nuevo, salida, usado);
            salida = nuevo;
        }
        if (usado) salida[usado++] = '\n';
        memcpy(salida + usado, nombre, l);
        usado += l;
        salida[usado] = '\0';
        encontrado = 1;
    } while (FindNextFileA(h, &datos));
    FindClose(h);
#else
    DIR *d = opendir(ruta);
    if (!d) return -1;
    struct dirent *e;
    while ((e = readdir(d)) != NULL) {
        const char *nombre = e->d_name;
        if (strcmp(nombre, ".") == 0 || strcmp(nombre, "..") == 0) continue;
        size_t l = strlen(nombre);
        if (usado + l + 2 > cap) {
            cap = (usado + l + 2) * 2;
            char *nuevo = forja_texto_alloc((int64_t)cap);
            memcpy(nuevo, salida, usado);
            salida = nuevo;
        }
        if (usado) salida[usado++] = '\n';
        memcpy(salida + usado, nombre, l);
        usado += l;
        salida[usado] = '\0';
        encontrado = 1;
    }
    closedir(d);
#endif
    (void)encontrado;
    return (int64_t)(intptr_t)salida;
}

/* ── aleatoriedad (`std/aleatorio`, `std/crypto`) ────────────────────── */
/* xorshift32 sembrable: la misma secuencia que `nativo_aleatorio_entero`. */
static uint32_t forja_aleatorio_estado = 123456789u;

void forja_aleatorio_semilla(int64_t valor) { forja_aleatorio_estado = (uint32_t)(int32_t)valor; }

int64_t forja_aleatorio_entero(int64_t max) {
    if (max <= 0) return 0; /* la VM aborta con error */
    uint32_t e = forja_aleatorio_estado;
    e ^= e << 13;
    /* La VM usa `i32 >> 17` (aritmético): con el estado negativo el bit de
     * signo entra en el desplazamiento. Con `>>` lógico la secuencia divergía
     * a partir del tercer número (`entero_entre(5, 7)` daba 6 en vez de 5). */
    e ^= (uint32_t)((int32_t)e >> 17);
    e ^= e << 5;
    forja_aleatorio_estado = e;
    int64_t valor = ((int32_t)e) < 0 ? -(int64_t)(int32_t)e : (int64_t)(int32_t)e;
    int64_t modulo = (int32_t)max; /* `max as i32` de la VM */
    if (modulo <= 0) return 0;
    return valor % modulo;
}

/* Bytes del CSPRNG del sistema; `0` si falló. */
static int forja_aleatorio_seguro(unsigned char *buf, size_t n) {
#ifdef _WIN32
    size_t i = 0;
    while (i < n) {
        unsigned int v = 0;
        if (rand_s(&v) != 0) return 0;
        size_t k = (n - i) < sizeof v ? (n - i) : sizeof v;
        memcpy(buf + i, &v, k);
        i += k;
    }
    return 1;
#else
    FILE *f = fopen("/dev/urandom", "rb");
    if (!f) return 0;
    size_t leidos = fread(buf, 1, n, f);
    fclose(f);
    return leidos == n;
#endif
}

/* `_random_bytes(n)`: n bytes aleatorios en HEX (2 caracteres por byte), como
 * la VM. NULL si el CSPRNG no responde. */
char *forja_random_bytes(int64_t n) {
    if (n < 0) n = 0;
    unsigned char *buf = (unsigned char *)forja_alloc(n + 1);
    if (!forja_aleatorio_seguro(buf, (size_t)n)) return NULL;
    static const char *const HEX = "0123456789abcdef";
    char *r = forja_texto_alloc(n * 2 + 1);
    for (int64_t i = 0; i < n; i++) {
        r[i * 2] = HEX[buf[i] >> 4];
        r[i * 2 + 1] = HEX[buf[i] & 15];
    }
    r[n * 2] = '\0';
    return r;
}

/* ── sha1 (`std/hash`) ────────────────────────────────────────────────── */
static uint32_t forja_rotl32(uint32_t x, int n) { return (x << n) | (x >> (32 - n)); }

static void forja_sha1_bloque(uint32_t h[5], const unsigned char *p) {
    uint32_t w[80];
    for (int i = 0; i < 16; i++) {
        w[i] = ((uint32_t)p[i * 4] << 24) | ((uint32_t)p[i * 4 + 1] << 16) |
               ((uint32_t)p[i * 4 + 2] << 8) | (uint32_t)p[i * 4 + 3];
    }
    for (int i = 16; i < 80; i++) {
        w[i] = forja_rotl32(w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16], 1);
    }
    uint32_t a = h[0], b = h[1], c = h[2], d = h[3], e = h[4];
    for (int i = 0; i < 80; i++) {
        uint32_t f, k;
        if (i < 20) {
            f = (b & c) | ((~b) & d);
            k = 0x5A827999u;
        } else if (i < 40) {
            f = b ^ c ^ d;
            k = 0x6ED9EBA1u;
        } else if (i < 60) {
            f = (b & c) | (b & d) | (c & d);
            k = 0x8F1BBCDCu;
        } else {
            f = b ^ c ^ d;
            k = 0xCA62C1D6u;
        }
        uint32_t t = forja_rotl32(a, 5) + f + e + k + w[i];
        e = d;
        d = c;
        c = forja_rotl32(b, 30);
        b = a;
        a = t;
    }
    h[0] += a;
    h[1] += b;
    h[2] += c;
    h[3] += d;
    h[4] += e;
}

/* `_sha1(datos)`: SHA-1 del texto en hexadecimal (40 caracteres). */
/* Igualdad en tiempo constante (como `constant_time_equal` de la VM): si los
 * largos difieren devuelve 0 sin comparar; si no, acumula el XOR de todos los
 * bytes. La usan las comparaciones de tokens/contraseñas. */
int64_t forja_constant_time_equal(const char *a, const char *b) {
    if (!a || !b) return a == b;
    size_t la = strlen(a), lb = strlen(b);
    if (la != lb) return 0;
    unsigned char dif = 0;
    for (size_t i = 0; i < la; i++) dif |= (unsigned char)a[i] ^ (unsigned char)b[i];
    return dif == 0;
}

char *forja_sha1(const char *s) {
    static const uint32_t INICIAL[5] = {0x67452301u, 0xEFCDAB89u, 0x98BADCFEu, 0x10325476u,
                                        0xC3D2E1F0u};
    uint32_t h[5];
    memcpy(h, INICIAL, sizeof h);
    size_t n = s ? strlen(s) : 0;
    size_t bloques = n / 64;
    for (size_t i = 0; i < bloques; i++) forja_sha1_bloque(h, (const unsigned char *)s + i * 64);
    /* Relleno: 0x80, ceros y el largo en bits al final del último bloque. */
    unsigned char resto[128];
    memset(resto, 0, sizeof resto);
    size_t sobra = n % 64;
    if (s) memcpy(resto, s + bloques * 64, sobra);
    resto[sobra] = 0x80;
    size_t usado = sobra + 1 <= 56 ? 64 : 128;
    uint64_t bits = (uint64_t)n * 8;
    for (int i = 0; i < 8; i++) resto[usado - 1 - (size_t)i] = (unsigned char)(bits >> (8 * i));
    forja_sha1_bloque(h, resto);
    if (usado == 128) forja_sha1_bloque(h, resto + 64);
    char *r = forja_texto_alloc(41);
    for (int i = 0; i < 5; i++) snprintf(r + i * 8, 9, "%08x", h[i]);
    r[40] = '\0';
    return r;
}

/* ── cripto: HMAC-SHA256, PBKDF2, contraseñas y ChaCha20-Poly1305 ─────── */
/* `std/crypto` sigue a `compiler/forja-native/src/crypto.rs` al pie de la
 * letra: todo sale en hex minúscula, el hash de contraseña usa el formato
 * `$pbkdf2-sha256$iteraciones$sal$hash` y las comparaciones son en tiempo
 * constante. */

/* Comparación de bytes en tiempo constante (`constant_time_equal` de la VM). */
static int forja_bytes_iguales(const unsigned char *a, const unsigned char *b, size_t n) {
    unsigned char dif = 0;
    for (size_t i = 0; i < n; i++) dif |= (unsigned char)(a[i] ^ b[i]);
    return dif == 0;
}

static void forja_hmac_sha256(const unsigned char *clave, size_t nclave,
                              const unsigned char *datos, size_t ndatos,
                              unsigned char *salida);

/* `_hmac_sha256(clave, datos)` de la stdlib: hex de 64 caracteres, como la VM. */
char *forja_hmac_sha256_texto(const char *clave, const char *datos) {
    unsigned char salida[32];
    forja_hmac_sha256((const unsigned char *)clave, strlen(clave),
                      (const unsigned char *)datos, strlen(datos), salida);
    return forja_hex_codificar_bytes(salida, sizeof salida);
}

/* HMAC-SHA256 (RFC 2104), como `hmac_sha256` de `forja-native/src/hash.rs`. */
static void forja_hmac_sha256(const unsigned char *clave, size_t nclave,
                              const unsigned char *datos, size_t ndatos,
                              unsigned char salida[32]) {
    unsigned char k[64];
    memset(k, 0, sizeof k);
    /* Una clave de más de 64 bytes se reduce a su SHA-256. */
    if (nclave > 64) {
        forja_sha256_bytes(clave, nclave, k);
    } else if (nclave) {
        memcpy(k, clave, nclave);
    }
    unsigned char *interno = (unsigned char *)malloc(64 + ndatos);
    if (!interno) forja_error("crypto: sin memoria");
    for (int i = 0; i < 64; i++) interno[i] = (unsigned char)(k[i] ^ 0x36);
    if (ndatos) memcpy(interno + 64, datos, ndatos);
    unsigned char externo[96];
    for (int i = 0; i < 64; i++) externo[i] = (unsigned char)(k[i] ^ 0x5c);
    forja_sha256_bytes(interno, 64 + ndatos, externo + 64);
    free(interno);
    forja_sha256_bytes(externo, sizeof externo, salida);
}

/* PBKDF2-HMAC-SHA256 (RFC 2898). Con `iteraciones` 0 se hace un solo HMAC,
 * igual que el `1..iterations` de la VM. */
static void forja_pbkdf2_bytes(const unsigned char *password, size_t npassword,
                               const unsigned char *sal, size_t nsal, uint32_t iteraciones,
                               unsigned char *dk, size_t largo_dk) {
    unsigned char *entrada = (unsigned char *)malloc(nsal + 4);
    if (!entrada) forja_error("crypto: sin memoria");
    size_t hecho = 0;
    uint32_t indice = 1;
    while (hecho < largo_dk) {
        if (nsal) memcpy(entrada, sal, nsal);
        for (int i = 0; i < 4; i++) entrada[nsal + i] = (unsigned char)(indice >> (24 - 8 * i));
        unsigned char u[32], t[32];
        forja_hmac_sha256(password, npassword, entrada, nsal + 4, u);
        memcpy(t, u, sizeof t);
        for (uint32_t i = 1; i < iteraciones; i++) {
            unsigned char siguiente[32];
            forja_hmac_sha256(password, npassword, u, sizeof u, siguiente);
            memcpy(u, siguiente, sizeof u);
            for (size_t j = 0; j < sizeof t; j++) t[j] ^= u[j];
        }
        size_t copiar = largo_dk - hecho < sizeof t ? largo_dk - hecho : sizeof t;
        memcpy(dk + hecho, t, copiar);
        hecho += copiar;
        indice++;
    }
    free(entrada);
}

/* `_pbkdf2(password, sal, iteraciones, largo_dk)`: la clave derivada en hex. */
char *forja_pbkdf2(const char *password, const char *sal, int64_t iteraciones, int64_t largo_dk) {
    /* shortcut: la VM hace `largo_dk as usize`, que con un negativo revienta
     * al reservar; acá se devuelve "". La stdlib exige >= 1, así que no llega. */
    if (largo_dk < 0) largo_dk = 0;
    unsigned char *dk = (unsigned char *)malloc(largo_dk ? (size_t)largo_dk : 1);
    if (!dk) forja_error("crypto: sin memoria");
    forja_pbkdf2_bytes((const unsigned char *)(password ? password : ""),
                       password ? strlen(password) : 0, (const unsigned char *)(sal ? sal : ""),
                       sal ? strlen(sal) : 0, (uint32_t)iteraciones, dk, (size_t)largo_dk);
    char *r = forja_hex_codificar_bytes(dk, (size_t)largo_dk);
    free(dk);
    return r;
}

/* `_hash_password(password)`: sal de 16 bytes del CSPRNG, 600.000 iteraciones y
 * 32 bytes de hash, en `$pbkdf2-sha256$iteraciones$sal$hash`. */
#define FORJA_PBKDF2_ITERACIONES 600000u

char *forja_hash_password(const char *password) {
    unsigned char sal[16], hash[32];
    if (!forja_aleatorio_seguro(sal, sizeof sal)) {
        forja_error("crypto: el CSPRNG del sistema no responde");
    }
    forja_pbkdf2_bytes((const unsigned char *)(password ? password : ""),
                       password ? strlen(password) : 0, sal, sizeof sal,
                       FORJA_PBKDF2_ITERACIONES, hash, sizeof hash);
    char *sal_hex = forja_hex_codificar_bytes(sal, sizeof sal);
    char *hash_hex = forja_hex_codificar_bytes(hash, sizeof hash);
    char *r = forja_texto_alloc(128);
    snprintf(r, 128, "$pbkdf2-sha256$%u$%s$%s", FORJA_PBKDF2_ITERACIONES, sal_hex, hash_hex);
    return r;
}

/* `_verify_password(password, hash)`: `split('$')` de la VM (5 partes, la
 * segunda `pbkdf2-sha256`) y comparación en tiempo constante. */
int64_t forja_verify_password(const char *password, const char *hash_str) {
    const char *p = hash_str ? hash_str : "";
    const char *sep[4];
    int nsep = 0;
    for (const char *c = p; *c; c++) {
        if (*c != '$') continue;
        if (nsep == 4) return 0;
        sep[nsep++] = c;
    }
    if (nsep != 4) return 0;
    static const char *const ALGORITMO = "pbkdf2-sha256";
    if ((size_t)(sep[1] - sep[0] - 1) != strlen(ALGORITMO)) return 0;
    if (memcmp(sep[0] + 1, ALGORITMO, strlen(ALGORITMO)) != 0) return 0;
    /* `parts[2].parse().unwrap_or(0)`: sólo dígitos decimales. */
    uint64_t iteraciones = 0;
    int digitos = 0;
    for (const char *c = sep[1] + 1; c < sep[2]; c++) {
        if (*c < '0' || *c > '9') {
            digitos = 0;
            break;
        }
        iteraciones = iteraciones * 10 + (uint64_t)(*c - '0');
        if (iteraciones > 0xFFFFFFFFu) {
            digitos = 0;
            break;
        }
        digitos = 1;
    }
    uint32_t vueltas = digitos ? (uint32_t)iteraciones : 0;
    size_t nsal = 0, nesperado = 0;
    unsigned char *sal = forja_hex_a_bytes(sep[2] + 1, sep[3], &nsal);
    if (!sal) return 0;
    unsigned char *esperado = forja_hex_a_bytes(sep[3] + 1, p + strlen(p), &nesperado);
    if (!esperado) {
        free(sal);
        return 0;
    }
    /* Hash vacío/truncado (`$pbkdf2-sha256$600000$<sal>$`): derivar 0 bytes y
     * comparar dos vacíos daba `true`, así que cualquier contraseña verificaba.
     * Un hash vacío nunca es válido. */
    if (nesperado == 0) {
        free(sal);
        free(esperado);
        return 0;
    }
    unsigned char *calculado = (unsigned char *)malloc(nesperado ? nesperado : 1);
    if (!calculado) forja_error("crypto: sin memoria");
    forja_pbkdf2_bytes((const unsigned char *)(password ? password : ""),
                       password ? strlen(password) : 0, sal, nsal, vueltas, calculado, nesperado);
    int ok = forja_bytes_iguales(calculado, esperado, nesperado);
    free(calculado);
    free(esperado);
    free(sal);
    return ok;
}

/* ── ChaCha20 y Poly1305 (RFC 8439) ──────────────────────────────────── */

static uint32_t forja_le32(const unsigned char *p) {
    return (uint32_t)p[0] | ((uint32_t)p[1] << 8) | ((uint32_t)p[2] << 16) |
           ((uint32_t)p[3] << 24);
}

#define FORJA_CHACHA_QR(a, b, c, d)                                                              \
    do {                                                                                         \
        a += b;                                                                                  \
        d = forja_rotl32(d ^ a, 16);                                                             \
        c += d;                                                                                  \
        b = forja_rotl32(b ^ c, 12);                                                             \
        a += b;                                                                                  \
        d = forja_rotl32(d ^ a, 8);                                                              \
        c += d;                                                                                  \
        b = forja_rotl32(b ^ c, 7);                                                              \
    } while (0)

/* Bloque de keystream: 20 rondas (10 dobles) sobre el estado del RFC 8439 y
 * suma del estado inicial, en little endian. */
static void forja_chacha20_bloque(const unsigned char *clave, const uint32_t nonce[3], uint32_t contador,
                                  unsigned char salida[64]) {
    uint32_t s[16], x[16];
    s[0] = 0x61707865u;
    s[1] = 0x3320646eu;
    s[2] = 0x79622d32u;
    s[3] = 0x6b206574u;
    for (int i = 0; i < 8; i++) s[4 + i] = forja_le32(clave + i * 4);
    s[12] = contador;
    s[13] = nonce[0];
    s[14] = nonce[1];
    s[15] = nonce[2];
    memcpy(x, s, sizeof x);
    for (int r = 0; r < 10; r++) {
        FORJA_CHACHA_QR(x[0], x[4], x[8], x[12]);
        FORJA_CHACHA_QR(x[1], x[5], x[9], x[13]);
        FORJA_CHACHA_QR(x[2], x[6], x[10], x[14]);
        FORJA_CHACHA_QR(x[3], x[7], x[11], x[15]);
        FORJA_CHACHA_QR(x[0], x[5], x[10], x[15]);
        FORJA_CHACHA_QR(x[1], x[6], x[11], x[12]);
        FORJA_CHACHA_QR(x[2], x[7], x[8], x[13]);
        FORJA_CHACHA_QR(x[3], x[4], x[9], x[14]);
    }
    for (int i = 0; i < 16; i++) {
        uint32_t v = x[i] + s[i];
        salida[i * 4] = (unsigned char)v;
        salida[i * 4 + 1] = (unsigned char)(v >> 8);
        salida[i * 4 + 2] = (unsigned char)(v >> 16);
        salida[i * 4 + 3] = (unsigned char)(v >> 24);
    }
}

/* XOR con el keystream desde `contador` (`salida` puede ser más chica que 64
 * bytes por bloque; `datos` y `salida` no se solapan). */
static void forja_chacha20_xor(const unsigned char *clave, const uint32_t nonce[3],
                               uint32_t contador, const unsigned char *datos, size_t n,
                               unsigned char *salida) {
    unsigned char bloque[64];
    for (size_t off = 0; off < n; off += 64) {
        forja_chacha20_bloque(clave, nonce, contador, bloque);
        size_t fin = off + 64 < n ? off + 64 : n;
        for (size_t i = off; i < fin; i++) salida[i] = (unsigned char)(datos[i] ^ bloque[i - off]);
        contador++;
    }
}

/* Poly1305 con 5 limbos de 26 bits, igual que `poly1305_mac` de la VM. */
static void forja_poly1305_carry(uint64_t h[5]) {
    const uint64_t M = (1u << 26) - 1;
    uint64_t c;
    c = h[0] >> 26;
    h[0] &= M;
    h[1] += c;
    c = h[1] >> 26;
    h[1] &= M;
    h[2] += c;
    c = h[2] >> 26;
    h[2] &= M;
    h[3] += c;
    c = h[3] >> 26;
    h[3] &= M;
    h[4] += c;
    c = h[4] >> 26;
    h[4] &= M;
    /* 2^130 ≡ 5: el acarreo del limbo alto vuelve al bajo y hay que
     * re-propagar (suma hasta ~20, cabe en un segundo pase). */
    h[0] += c * 5;
    c = h[0] >> 26;
    h[0] &= M;
    h[1] += c;
    c = h[1] >> 26;
    h[1] &= M;
    h[2] += c;
    c = h[2] >> 26;
    h[2] &= M;
    h[3] += c;
    c = h[3] >> 26;
    h[3] &= M;
    h[4] += c;
    /* Si `h[4] == M` y el acarreo es 1, `h[4] + c` vale 2^26: enmascarar sin
     * reinyectar perdía 2^130 ≡ 5 (mod p). Un pase más lo devuelve. */
    c = h[4] >> 26;
    h[4] &= M;
    h[0] += c * 5;
    c = h[0] >> 26;
    h[0] &= M;
    h[1] += c;
    c = h[1] >> 26;
    h[1] &= M;
    h[2] += c;
    c = h[2] >> 26;
    h[2] &= M;
    h[3] += c;
    c = h[3] >> 26;
    h[3] &= M;
    h[4] += c;
}

/* Bloque de 1 a 16 bytes como 5 limbos de 26 bits, con el bit alto en 8*len
 * (RFC 8439 §2.5). */
static void forja_poly1305_limbos(const unsigned char *b, size_t len, uint64_t h[5]) {
    unsigned char buf[16];
    memset(buf, 0, sizeof buf);
    size_t n = len < 16 ? len : 16;
    if (n) memcpy(buf, b, n);
    unsigned __int128 val = 0;
    for (int i = 15; i >= 0; i--) val = (val << 8) | buf[i];
    h[0] = (uint64_t)val & 0x3ffffffu;
    h[1] = (uint64_t)(val >> 26) & 0x3ffffffu;
    h[2] = (uint64_t)(val >> 52) & 0x3ffffffu;
    h[3] = (uint64_t)(val >> 78) & 0x3ffffffu;
    h[4] = (uint64_t)(val >> 104);
    if (n) {
        size_t pos = n * 8, limbo = pos / 26, bit = pos % 26;
        if (limbo < 5) h[limbo] |= (uint64_t)1 << bit;
    }
}

/* h = h * r mod (2^130 − 5) en limbos de 26 bits (25 productos, 52 bits cada
 * uno: entran en 64). */
static void forja_poly1305_mul(uint64_t h[5], const uint64_t r[5], uint64_t res[5]) {
    uint64_t p[10];
    memset(p, 0, sizeof p);
    for (int i = 0; i < 5; i++) {
        for (int j = 0; j < 5; j++) p[i + j] += h[i] * r[j];
    }
    for (int i = 0; i < 5; i++) res[i] = p[i] + p[i + 5] * 5;
    forja_poly1305_carry(res);
}

/* r con el clamping del RFC 8439 §2.5: r[3], r[7], r[11] y r[15] se quedan con
 * el nibble bajo y r[4], r[8] y r[12] con los 6 bits altos. */
static void forja_poly1305_r(const unsigned char clave[32], uint64_t r[5]) {
    unsigned char buf[16];
    static const unsigned char MASCARA[16] = {0xff, 0xff, 0xff, 0x0f, 0xfc, 0xff, 0xff, 0x0f,
                                              0xfc, 0xff, 0xff, 0x0f, 0xfc, 0xff, 0xff, 0x0f};
    for (int i = 0; i < 16; i++) buf[i] = (unsigned char)(clave[i] & MASCARA[i]);
    unsigned __int128 val = 0;
    for (int i = 15; i >= 0; i--) val = (val << 8) | buf[i];
    r[0] = (uint64_t)val & 0x3ffffffu;
    r[1] = (uint64_t)(val >> 26) & 0x3ffffffu;
    r[2] = (uint64_t)(val >> 52) & 0x3ffffffu;
    r[3] = (uint64_t)(val >> 78) & 0x3ffffffu;
    r[4] = (uint64_t)(val >> 104);
}

static void forja_poly1305_mac(const unsigned char clave[32], const unsigned char *datos, size_t n,
                               unsigned char tag[16]) {
    uint64_t r[5], h[5] = {0, 0, 0, 0, 0};
    forja_poly1305_r(clave, r);
    for (size_t off = 0; off < n; off += 16) {
        uint64_t bloque[5];
        forja_poly1305_limbos(datos + off, n - off < 16 ? n - off : 16, bloque);
        for (int i = 0; i < 5; i++) h[i] += bloque[i];
        forja_poly1305_carry(h);
        uint64_t res[5];
        forja_poly1305_mul(h, r, res);
        memcpy(h, res, sizeof h);
    }
    forja_poly1305_carry(h);
    /* Reducción final: si h >= 2^130 − 5, restarlo. */
    if (h[4] == 0x3ffffffu && h[3] == 0x3ffffffu && h[2] == 0x3ffffffu && h[1] == 0x3ffffffu &&
        h[0] >= 0x3fffffbu) {
        h[0] -= 0x3fffffbu;
        h[1] = h[2] = h[3] = h[4] = 0;
    }
    unsigned __int128 val = (unsigned __int128)h[0] | ((unsigned __int128)h[1] << 26) |
                            ((unsigned __int128)h[2] << 52) | ((unsigned __int128)h[3] << 78) |
                            ((unsigned __int128)h[4] << 104);
    unsigned __int128 s = 0;
    for (int i = 15; i >= 0; i--) s = (s << 8) | clave[16 + i];
    val += s;
    for (int i = 0; i < 16; i++) tag[i] = (unsigned char)(val >> (8 * i));
}

/* Etiqueta del AEAD: A || relleno(A) || C || relleno(C) || len(A) || len(C),
 * con los dos largos en 64 bits little endian (RFC 8439 §2.8). */
static void forja_aead_tag(const unsigned char *clave, const uint32_t nonce[3],
                           const unsigned char *ad, size_t nad, const unsigned char *cifrado,
                           size_t ncifrado, unsigned char tag[16]) {
    unsigned char bloque[64];
    forja_chacha20_bloque(clave, nonce, 0, bloque);
    size_t relleno_ad = (16 - nad % 16) % 16;
    size_t relleno_c = (16 - ncifrado % 16) % 16;
    size_t total = nad + relleno_ad + ncifrado + relleno_c + 16;
    unsigned char *entrada = (unsigned char *)calloc(total, 1);
    if (!entrada) forja_error("crypto: sin memoria");
    unsigned char *p = entrada;
    if (nad) {
        memcpy(p, ad, nad);
        p += nad;
    }
    p += relleno_ad;
    if (ncifrado) {
        memcpy(p, cifrado, ncifrado);
        p += ncifrado;
    }
    p += relleno_c;
    for (int i = 0; i < 8; i++) {
        p[i] = (unsigned char)((uint64_t)nad >> (8 * i));
        p[8 + i] = (unsigned char)((uint64_t)ncifrado >> (8 * i));
    }
    forja_poly1305_mac(bloque, entrada, total, tag);
    free(entrada);
}

/* Valida clave (32 bytes) y nonce (12) como el nativo, y arma las 3 palabras
 * de nonce del estado de ChaCha20. */
static void forja_aead_params(const char *clave, const char *nonce,
                              const unsigned char **clave_bytes, uint32_t palabras[3]) {
    size_t nclave = clave ? strlen(clave) : 0;
    size_t nnonce = nonce ? strlen(nonce) : 0;
    if (nclave != 32) forja_error("ChaCha20: clave debe ser 32 bytes");
    if (nnonce != 12) forja_error("ChaCha20: nonce debe ser 12 bytes");
    *clave_bytes = (const unsigned char *)clave;
    for (int i = 0; i < 3; i++) palabras[i] = forja_le32((const unsigned char *)nonce + i * 4);
}

/* `_chacha20_poly1305_encrypt(clave, nonce, datos, ad)`: cifrado || tag en hex. */
char *forja_chacha20_poly1305_encrypt(const char *clave, const char *nonce, const char *datos,
                                      const char *ad) {
    const unsigned char *clave_bytes;
    uint32_t palabras[3];
    forja_aead_params(clave, nonce, &clave_bytes, palabras);
    size_t ndatos = datos ? strlen(datos) : 0;
    size_t nad = ad ? strlen(ad) : 0;
    unsigned char *salida = (unsigned char *)malloc(ndatos + 16);
    if (!salida) forja_error("crypto: sin memoria");
    /* El contador 0 es para la clave de Poly1305; los datos van desde el 1. */
    forja_chacha20_xor(clave_bytes, palabras, 1, (const unsigned char *)(datos ? datos : ""),
                       ndatos, salida);
    forja_aead_tag(clave_bytes, palabras, (const unsigned char *)(ad ? ad : ""), nad, salida,
                   ndatos, salida + ndatos);
    char *r = forja_hex_codificar_bytes(salida, ndatos + 16);
    free(salida);
    return r;
}

/* `_chacha20_poly1305_decrypt(clave, nonce, cifrado_hex, ad)`: el texto en
 * claro, o el programa aborta (la VM devuelve `ErrFast::TipoInv`). */
char *forja_chacha20_poly1305_decrypt(const char *clave, const char *nonce,
                                      const char *cifrado_hex, const char *ad) {
    const unsigned char *clave_bytes;
    uint32_t palabras[3];
    forja_aead_params(clave, nonce, &clave_bytes, palabras);
    size_t nhex = cifrado_hex ? strlen(cifrado_hex) : 0;
    if (nhex % 2 != 0) forja_error("hex inválido: se esperaba una cantidad par de dígitos");
    size_t n = nhex / 2;
    unsigned char *datos = (unsigned char *)malloc(n ? n : 1);
    if (!datos) forja_error("crypto: sin memoria");
    for (size_t i = 0; i < n; i++) {
        int alto = forja_hex_valor((unsigned char)cifrado_hex[i * 2]);
        int bajo = forja_hex_valor((unsigned char)cifrado_hex[i * 2 + 1]);
        if (alto < 0 || bajo < 0) forja_error("hex inválido: se esperaba [0-9a-f]");
        datos[i] = (unsigned char)((alto << 4) | bajo);
    }
    if (n < 16) forja_error("ChaCha20-Poly1305: datos muy cortos");
    size_t ncifrado = n - 16;
    size_t nad = ad ? strlen(ad) : 0;
    unsigned char tag[16];
    forja_aead_tag(clave_bytes, palabras, (const unsigned char *)(ad ? ad : ""), nad, datos,
                   ncifrado, tag);
    if (!forja_bytes_iguales(tag, datos + ncifrado, 16)) {
        forja_error("ChaCha20-Poly1305: tag inválido — datos alterados");
    }
    unsigned char *claro = (unsigned char *)malloc(ncifrado ? ncifrado : 1);
    if (!claro) forja_error("crypto: sin memoria");
    forja_chacha20_xor(clave_bytes, palabras, 1, datos, ncifrado, claro);
    /* shortcut: los bytes van crudos; la VM hace `from_utf8_lossy`, que sólo
     * difiere con un descifrado que no sea UTF-8 válido. */
    char *r = forja_texto_alloc((int64_t)ncifrado + 1);
    if (ncifrado) memcpy(r, claro, ncifrado);
    r[ncifrado] = '\0';
    free(claro);
    free(datos);
    return r;
}

#ifndef FORJA_RT_MIN
/* ── atómicos (`std/atomicos`) ────────────────────────────────────────── */
/* Las casillas son memoria de la arena; las operaciones usan los builtins
 * atómicos de C con orden relajado, como el `Ordering::Relaxed` de la VM. */
int64_t forja_atomico_entero_nuevo(int64_t valor) {
    /* Fuera de la arena: un puntero de arena sin registrar se clasifica como
     * Texto en `forja_tag_de` (y `forja_a_texto_dinamico` lo leería como
     * C-string). Mismo motivo que el handle de hilo. */
    int64_t *p = (int64_t *)calloc(1, sizeof(int64_t));
    if (!p) forja_error("atomico: sin memoria");
    *p = valor;
    return (int64_t)(intptr_t)p;
}

int64_t forja_atomico_cargar(int64_t ptr) {
    int64_t *p = (int64_t *)(intptr_t)ptr;
    if (!p) return 0;
    return __atomic_load_n(p, __ATOMIC_RELAXED);
}

void forja_atomico_almacenar(int64_t ptr, int64_t valor) {
    int64_t *p = (int64_t *)(intptr_t)ptr;
    if (!p) return;
    __atomic_store_n(p, valor, __ATOMIC_RELAXED);
}

/* Devuelve el valor **anterior** (fetch_add). */
int64_t forja_atomico_sumar(int64_t ptr, int64_t delta) {
    int64_t *p = (int64_t *)(intptr_t)ptr;
    if (!p) return 0;
    return __atomic_fetch_add(p, delta, __ATOMIC_RELAXED);
}

/* Devuelve el valor **anterior** (swap). */
int64_t forja_atomico_intercambiar(int64_t ptr, int64_t valor) {
    int64_t *p = (int64_t *)(intptr_t)ptr;
    if (!p) return 0;
    return __atomic_exchange_n(p, valor, __ATOMIC_RELAXED);
}

/* CAS: 1 si cambió, 0 si el valor actual no era `esperado`. */
int64_t forja_atomico_cas(int64_t ptr, int64_t esperado, int64_t nuevo) {
    int64_t *p = (int64_t *)(intptr_t)ptr;
    if (!p) return 0;
    return __atomic_compare_exchange_n(p, &esperado, nuevo, 0, __ATOMIC_RELAXED, __ATOMIC_RELAXED)
               ? 1
               : 0;
}

int64_t forja_atomico_booleano_nuevo(int64_t valor) {
    return forja_atomico_entero_nuevo(valor ? 1 : 0);
}

int64_t forja_atomico_booleano_cargar(int64_t ptr) { return forja_atomico_cargar(ptr) ? 1 : 0; }

void forja_atomico_booleano_almacenar(int64_t ptr, int64_t valor) {
    forja_atomico_almacenar(ptr, valor ? 1 : 0);
}

/* ── perfilado (`std/perfilado`) ──────────────────────────────────────── */
typedef struct {
    char *etiqueta;
    int64_t inicio_ms;
    int64_t total_ms;
    int64_t iteraciones;
} ForjaPerfil;

static ForjaPerfil *forja_perfiles = NULL;
static int64_t forja_perfiles_n = 0;
static int64_t forja_perfiles_cap = 0;

static ForjaPerfil *forja_perfil_buscar(const char *etiqueta, int crear) {
    const char *e = etiqueta ? etiqueta : "";
    for (int64_t i = 0; i < forja_perfiles_n; i++) {
        if (strcmp(forja_perfiles[i].etiqueta, e) == 0) return &forja_perfiles[i];
    }
    if (!crear) return NULL;
    if (forja_perfiles_n == forja_perfiles_cap) {
        int64_t cap = forja_perfiles_cap ? forja_perfiles_cap * 2 : 8;
        ForjaPerfil *nuevos = (ForjaPerfil *)forja_alloc(cap * (int64_t)sizeof(ForjaPerfil));
        for (int64_t i = 0; i < forja_perfiles_n; i++) nuevos[i] = forja_perfiles[i];
        forja_perfiles = nuevos;
        forja_perfiles_cap = cap;
    }
    ForjaPerfil *nuevo = &forja_perfiles[forja_perfiles_n++];
    nuevo->etiqueta = forja_dup(e);
    nuevo->inicio_ms = 0;
    nuevo->total_ms = 0;
    nuevo->iteraciones = 0;
    return nuevo;
}

/* Objeto `ReportePerfilado { etiqueta, tiempo_total_ms, iteraciones,
 * tiempo_medio_us }` con el tag de la clase en la palabra 0. */
static void *forja_perfil_objeto(const char *etiqueta, int64_t total_ms, int64_t iteraciones,
                                int64_t tag) {
    int64_t *obj = (int64_t *)forja_alloc(4 * 8);
    forja_clase_tag_poner(obj, tag);
    obj[0] = (int64_t)(intptr_t)forja_dup(etiqueta ? etiqueta : "");
    obj[1] = total_ms;
    obj[2] = iteraciones;
    obj[3] = iteraciones > 0 ? total_ms / iteraciones : 0;
    return obj;
}

void forja_perfilado_iniciar(const char *etiqueta) {
    ForjaPerfil *e = forja_perfil_buscar(etiqueta, 1);
    if (e) e->inicio_ms = forja_epoch_ms();
}

/* Cierra la medición abierta: suma el tiempo transcurrido y devuelve el reporte
 * acumulado (la VM reinicia el inicio, así que hace falta otro `iniciar`). */
void *forja_perfilado_detener(const char *etiqueta, int64_t tag) {
    int64_t ahora = forja_epoch_ms();
    ForjaPerfil *e = forja_perfil_buscar(etiqueta, 1);
    if (!e) return NULL;
    int64_t inicio = e->inicio_ms ? e->inicio_ms : ahora;
    e->inicio_ms = 0;
    e->total_ms += ahora - inicio;
    e->iteraciones += 1;
    return forja_perfil_objeto(e->etiqueta, e->total_ms, e->iteraciones, tag);
}

void *forja_perfilado_reportes(int64_t tag) {
    ForjaArreglo *r = (ForjaArreglo *)forja_arreglo_nuevo(forja_perfiles_n, 0);
    for (int64_t i = 0; i < forja_perfiles_n; i++) {
        ForjaPerfil *e = &forja_perfiles[i];
        r->datos[i] = (int64_t)(intptr_t)forja_perfil_objeto(e->etiqueta, e->total_ms,
                                                            e->iteraciones, tag);
    }
    return r;
}

#endif

#ifndef FORJA_RT_MIN
/* ── json (`std/json`) ────────────────────────────────────────────────── */
/* `_json_stringificar(v)` devuelve `[0, texto]`, como el nativo de la VM: el
 * registro de tags distingue texto/arreglo/mapa, pero no booleano (`verdadero`
 * es el i64 1), decimal ni nulo. Por eso el lowering pasa además el tipo
 * estático del **primer nivel** en `tipo`. En las casillas de un arreglo y en
 * las de un mapa manda el tag del registro (un mapa sabe si el valor es Texto),
 * así que un booleano o un decimal anidado sale como entero y un objeto o enum
 * como texto — la misma limitación que `forja_arreglo_a_texto`, que sólo tiene
 * el i64. */
#define FORJA_JSON_TAG 0    /* el tag del registro decide */
#define FORJA_JSON_BOOL 1   /* true/false */
#define FORJA_JSON_NULO 2   /* null */
#define FORJA_JSON_NUMERO 3 /* texto ya formateado con el número crudo (decimal) */

typedef struct {
    char *datos;
    size_t largo;
    size_t cap;
} ForjaTextoBuf;

static void forja_buf_agregar(ForjaTextoBuf *b, const char *s, size_t n) {
    if (b->largo + n + 1 > b->cap) {
        size_t cap = b->cap ? b->cap : 64;
        while (cap < b->largo + n + 1) cap *= 2;
        char *nuevos = (char *)realloc(b->datos, cap);
        if (!nuevos) {
            fputs("forja: sin memoria\n", stderr);
            exit(1);
        }
        b->datos = nuevos;
        b->cap = cap;
    }
    memcpy(b->datos + b->largo, s, n);
    b->largo += n;
    b->datos[b->largo] = '\0';
}

static void forja_buf_texto(ForjaTextoBuf *b, const char *s) {
    forja_buf_agregar(b, s, strlen(s));
}

/* Mismo escape que `json_escapar_texto` de la VM: comillas, barra, \n\r\t y los
 * caracteres de control en `\u00XX` (los bytes UTF-8 de >= 0x80 pasan tal
 * cual, como el char de Rust). */
static void forja_buf_json_texto(ForjaTextoBuf *b, const char *s) {
    forja_buf_agregar(b, "\"", 1);
    for (const unsigned char *p = (const unsigned char *)(s ? s : ""); *p; p++) {
        char esc[8];
        switch (*p) {
            case '"': forja_buf_agregar(b, "\\\"", 2); break;
            case '\\': forja_buf_agregar(b, "\\\\", 2); break;
            case '\n': forja_buf_agregar(b, "\\n", 2); break;
            case '\r': forja_buf_agregar(b, "\\r", 2); break;
            case '\t': forja_buf_agregar(b, "\\t", 2); break;
            default:
                if (*p < 0x20 || *p == 0x7F) {
                    snprintf(esc, sizeof esc, "\\u%04x", (unsigned)*p);
                    forja_buf_texto(b, esc);
                } else {
                    forja_buf_agregar(b, (const char *)p, 1);
                }
        }
    }
    forja_buf_agregar(b, "\"", 1);
}

static void forja_json_valor(ForjaTextoBuf *b, int64_t tipo, int64_t valor);

/* Una casilla de mapa con su tag. `FORJA_JSON_TAG` (escalar/objeto) sigue por
 * `forja_json_valor`. */
static void forja_json_celda(ForjaTextoBuf *b, int64_t valor, int64_t tag) {
    switch (tag) {
        case FORJA_VALOR_TEXTO:
            if (forja_valor_es_texto(valor)) {
                forja_buf_json_texto(b, (const char *)(intptr_t)valor);
                return;
            }
            forja_json_valor(b, FORJA_JSON_TAG, valor);
            return;
        case FORJA_VALOR_NULO:
            forja_buf_texto(b, "null");
            return;
        case FORJA_VALOR_BOOL:
            forja_buf_texto(b, valor ? "true" : "false");
            return;
        case FORJA_VALOR_DEC: {
            double d;
            memcpy(&d, &valor, sizeof d);
            forja_buf_texto(b, forja_decimal_a_texto(d));
            return;
        }
        default:
            forja_json_valor(b, FORJA_JSON_TAG, valor);
    }
}

/* ── JSON (`_json_parsear`), con los errores de serde_json ─────────────── */
typedef struct {
    const char *s;
    size_t n;
    size_t pos;
    int error;
    char mensaje[160];
} ForjaJson;

typedef struct {
    int64_t tag; /* FORJA_VALOR_* */
    int64_t bits;
} ForjaValorJson;

static void forja_json_err(ForjaJson *j, const char *msg, size_t pos) {
    int linea = 1;
    size_t ultimo = 0;
    for (size_t i = 0; i < pos && i < j->n; i++) {
        if (j->s[i] == '\n') { linea++; ultimo = i + 1; }
    }
    int col = (pos >= j->n) ? (int)(j->n - ultimo) : (int)(pos - ultimo + 1);
    snprintf(j->mensaje, sizeof j->mensaje, "%s at line %d column %d", msg, linea, col);
    j->error = 1;
}

static void forja_json_espacios(ForjaJson *j) {
    while (j->pos < j->n) {
        char c = j->s[j->pos];
        if (c == ' ' || c == '\t' || c == '\n' || c == '\r') j->pos++;
        else break;
    }
}

static int forja_json_hex4(ForjaJson *j, unsigned *valor) {
    if (j->pos + 4 > j->n) { forja_json_err(j, "EOF while parsing a string", j->n); return 0; }
    unsigned v = 0;
    for (int i = 0; i < 4; i++) {
        unsigned char c = (unsigned char)j->s[j->pos + (size_t)i];
        int d;
        if (c >= '0' && c <= '9') d = c - '0';
        else if (c >= 'a' && c <= 'f') d = c - 'a' + 10;
        else if (c >= 'A' && c <= 'F') d = c - 'A' + 10;
        else { forja_json_err(j, "invalid escape", j->pos + (size_t)i); return 0; }
        v = v * 16u + (unsigned)d;
    }
    j->pos += 4;
    *valor = v;
    return 1;
}

/* Lee una cadena JSON y la devuelve en la arena (texto Forja). */
static char *forja_json_cadena(ForjaJson *j) {
    size_t ini = j->pos; /* apunta a la comilla */
    j->pos++;
    size_t cap = 32, len = 0;
    char *tmp = (char *)malloc(cap);
    int bien = 1;
    while (bien) {
        if (j->pos >= j->n) { forja_json_err(j, "EOF while parsing a string", j->n); bien = 0; break; }
        unsigned char c = (unsigned char)j->s[j->pos];
        if (c == '"') { j->pos++; break; }
        if (len + 8 > cap) { cap *= 2; tmp = (char *)realloc(tmp, cap); }
        if (c == '\\') {
            j->pos++;
            if (j->pos >= j->n) { forja_json_err(j, "EOF while parsing a string", j->n); bien = 0; break; }
            char e = j->s[j->pos];
            j->pos++;
            switch (e) {
                case '"': tmp[len++] = '"'; break;
                case '\\': tmp[len++] = '\\'; break;
                case '/': tmp[len++] = '/'; break;
                case 'b': tmp[len++] = '\b'; break;
                case 'f': tmp[len++] = '\f'; break;
                case 'n': tmp[len++] = '\n'; break;
                case 'r': tmp[len++] = '\r'; break;
                case 't': tmp[len++] = '\t'; break;
                case 'u': {
                    unsigned u1 = 0;
                    if (!forja_json_hex4(j, &u1)) { bien = 0; break; }
                    unsigned cp = u1;
                    if (u1 >= 0xD800 && u1 <= 0xDBFF) {
                        if (j->pos + 1 < j->n && j->s[j->pos] == '\\' && j->s[j->pos + 1] == 'u') {
                            j->pos += 2;
                            unsigned u2 = 0;
                            if (!forja_json_hex4(j, &u2)) { bien = 0; break; }
                            cp = 0x10000u + ((u1 - 0xD800u) << 10) + (u2 - 0xDC00u);
                        } else {
                            forja_json_err(j, "lone leading surrogate in hex escape", j->pos);
                            bien = 0;
                            break;
                        }
                    }
                    if (cp < 0x80) tmp[len++] = (char)cp;
                    else if (cp < 0x800) {
                        tmp[len++] = (char)(0xC0 | (cp >> 6));
                        tmp[len++] = (char)(0x80 | (cp & 0x3F));
                    } else if (cp < 0x10000) {
                        tmp[len++] = (char)(0xE0 | (cp >> 12));
                        tmp[len++] = (char)(0x80 | ((cp >> 6) & 0x3F));
                        tmp[len++] = (char)(0x80 | (cp & 0x3F));
                    } else {
                        tmp[len++] = (char)(0xF0 | (cp >> 18));
                        tmp[len++] = (char)(0x80 | ((cp >> 12) & 0x3F));
                        tmp[len++] = (char)(0x80 | ((cp >> 6) & 0x3F));
                        tmp[len++] = (char)(0x80 | (cp & 0x3F));
                    }
                    break;
                }
                default:
                    forja_json_err(j, "invalid escape", j->pos - 1);
                    bien = 0;
            }
            continue;
        }
        if (c < 0x20) {
            forja_json_err(j, "control character (\\u0000-\\u001F) found while parsing a string", j->pos);
            bien = 0;
            break;
        }
        tmp[len++] = (char)c;
        j->pos++;
    }
    (void)ini;
    if (!bien) { free(tmp); return NULL; }
    char *out = forja_texto_alloc((int64_t)len + 1);
    memcpy(out, tmp, len);
    out[len] = '\0';
    free(tmp);
    return out;
}

static int forja_json_leer_valor(ForjaJson *j, ForjaValorJson *out);

static int forja_json_ident(ForjaJson *j, const char *lit) {
    size_t largo = strlen(lit);
    for (size_t i = 0; i < largo; i++) {
        if (j->pos >= j->n) {
            forja_json_err(j, "EOF while parsing a value", j->n);
            return 0;
        }
        if (j->s[j->pos] != lit[i]) {
            forja_json_err(j, "expected ident", j->pos);
            return 0;
        }
        j->pos++;
    }
    return 1;
}

static int forja_json_numero(ForjaJson *j, ForjaValorJson *out) {
    size_t ini = j->pos;
    int decimal = 0;
    if (j->s[j->pos] == '-') j->pos++;
    if (j->pos >= j->n) { forja_json_err(j, "EOF while parsing a value", j->n); return 0; }
    if (j->s[j->pos] == '0') {
        j->pos++;
        if (j->pos < j->n && j->s[j->pos] >= '0' && j->s[j->pos] <= '9') {
            forja_json_err(j, "invalid number", j->pos);
            return 0;
        }
    } else if (j->s[j->pos] >= '1' && j->s[j->pos] <= '9') {
        while (j->pos < j->n && j->s[j->pos] >= '0' && j->s[j->pos] <= '9') j->pos++;
    } else {
        forja_json_err(j, "invalid number", j->pos);
        return 0;
    }
    if (j->pos < j->n && j->s[j->pos] == '.') {
        decimal = 1;
        j->pos++;
        if (j->pos >= j->n || j->s[j->pos] < '0' || j->s[j->pos] > '9') {
            forja_json_err(j, j->pos >= j->n ? "EOF while parsing a value" : "invalid number",
                           j->pos >= j->n ? j->n : j->pos);
            return 0;
        }
        while (j->pos < j->n && j->s[j->pos] >= '0' && j->s[j->pos] <= '9') j->pos++;
    }
    if (j->pos < j->n && (j->s[j->pos] == 'e' || j->s[j->pos] == 'E')) {
        decimal = 1;
        j->pos++;
        if (j->pos < j->n && (j->s[j->pos] == '+' || j->s[j->pos] == '-')) j->pos++;
        if (j->pos >= j->n || j->s[j->pos] < '0' || j->s[j->pos] > '9') {
            forja_json_err(j, j->pos >= j->n ? "EOF while parsing a value" : "invalid number",
                           j->pos >= j->n ? j->n : j->pos);
            return 0;
        }
        while (j->pos < j->n && j->s[j->pos] >= '0' && j->s[j->pos] <= '9') j->pos++;
    }
    size_t largo = j->pos - ini;
    char *tok = (char *)malloc(largo + 1);
    memcpy(tok, j->s + ini, largo);
    tok[largo] = '\0';
    if (decimal) {
        double d = strtod(tok, NULL);
        int64_t bits = 0;
        memcpy(&bits, &d, sizeof d);
        out->tag = FORJA_VALOR_DEC;
        out->bits = bits;
    } else {
        errno = 0;
        char *fin = NULL;
        long long v = strtoll(tok, &fin, 10);
        if (errno == ERANGE) {
            double d = strtod(tok, NULL);
            int64_t bits = 0;
            memcpy(&bits, &d, sizeof d);
            out->tag = FORJA_VALOR_DEC;
            out->bits = bits;
        } else {
            out->tag = FORJA_VALOR_ESCALAR;
            out->bits = (int64_t)v;
        }
    }
    free(tok);
    return 1;
}

static int forja_json_leer_valor(ForjaJson *j, ForjaValorJson *out) {
    forja_json_espacios(j);
    if (j->pos >= j->n) {
        forja_json_err(j, "EOF while parsing a value", j->n);
        return 0;
    }
    char c = j->s[j->pos];
    if (c == '{') {
        j->pos++;
        void *m = forja_mapa_nuevo();
        forja_json_espacios(j);
        if (j->pos < j->n && j->s[j->pos] == '}') {
            j->pos++;
            out->tag = FORJA_VALOR_ESCALAR;
            out->bits = (int64_t)(intptr_t)m;
            return 1;
        }
        for (;;) {
            forja_json_espacios(j);
            if (j->pos >= j->n) { forja_json_err(j, "EOF while parsing an object", j->n); return 0; }
            if (j->s[j->pos] != '"') { forja_json_err(j, "key must be a string", j->pos); return 0; }
            char *clave = forja_json_cadena(j);
            if (!clave) return 0;
            forja_json_espacios(j);
            if (j->pos >= j->n) { forja_json_err(j, "EOF while parsing an object", j->n); return 0; }
            if (j->s[j->pos] != ':') { forja_json_err(j, "expected `:`", j->pos); return 0; }
            j->pos++;
            ForjaValorJson v;
            if (!forja_json_leer_valor(j, &v)) return 0;
            forja_mapa_fijar_texto(m, clave, v.bits, v.tag);
            forja_json_espacios(j);
            if (j->pos >= j->n) { forja_json_err(j, "EOF while parsing an object", j->n); return 0; }
            if (j->s[j->pos] == ',') {
                j->pos++;
                forja_json_espacios(j);
                if (j->pos < j->n && j->s[j->pos] == '}') {
                    forja_json_err(j, "trailing comma", j->pos);
                    return 0;
                }
                continue;
            }
            if (j->s[j->pos] == '}') { j->pos++; break; }
            forja_json_err(j, "expected `,` or `}`", j->pos);
            return 0;
        }
        out->tag = FORJA_VALOR_ESCALAR;
        out->bits = (int64_t)(intptr_t)m;
        return 1;
    }
    if (c == '[') {
        j->pos++;
        void *a = forja_arreglo_nuevo(0, 0);
        int64_t i = 0;
        forja_json_espacios(j);
        if (j->pos < j->n && j->s[j->pos] == ']') {
            j->pos++;
            out->tag = FORJA_VALOR_ESCALAR;
            out->bits = (int64_t)(intptr_t)a;
            return 1;
        }
        for (;;) {
            ForjaValorJson v;
            if (!forja_json_leer_valor(j, &v)) return 0;
            forja_arreglo_fijar(a, i++, v.bits, v.tag);
            forja_json_espacios(j);
            if (j->pos >= j->n) { forja_json_err(j, "EOF while parsing a list", j->n); return 0; }
            if (j->s[j->pos] == ',') {
                j->pos++;
                forja_json_espacios(j);
                if (j->pos < j->n && j->s[j->pos] == ']') {
                    forja_json_err(j, "trailing comma", j->pos);
                    return 0;
                }
                continue;
            }
            if (j->s[j->pos] == ']') { j->pos++; break; }
            forja_json_err(j, "expected `,` or `]`", j->pos);
            return 0;
        }
        out->tag = FORJA_VALOR_ESCALAR;
        out->bits = (int64_t)(intptr_t)a;
        return 1;
    }
    if (c == '"') {
        char *t = forja_json_cadena(j);
        if (!t) return 0;
        out->tag = FORJA_VALOR_TEXTO;
        out->bits = (int64_t)(intptr_t)t;
        return 1;
    }
    if (c == 't') {
        if (!forja_json_ident(j, "true")) return 0;
        out->tag = FORJA_VALOR_BOOL;
        out->bits = 1;
        return 1;
    }
    if (c == 'f') {
        if (!forja_json_ident(j, "false")) return 0;
        out->tag = FORJA_VALOR_BOOL;
        out->bits = 0;
        return 1;
    }
    if (c == 'n') {
        if (!forja_json_ident(j, "null")) return 0;
        out->tag = FORJA_VALOR_NULO;
        out->bits = 0;
        return 1;
    }
    if (c == '-' || (c >= '0' && c <= '9')) return forja_json_numero(j, out);
    forja_json_err(j, "expected value", j->pos);
    return 0;
}

/* `_json_parsear(texto)` → `[0, valor]` o `[1, "error"]`. */
void *forja_json_parsear(const char *texto) {
    ForjaJson j;
    j.s = texto ? texto : "";
    j.n = strlen(j.s);
    j.pos = 0;
    j.error = 0;
    j.mensaje[0] = '\0';
    ForjaValorJson v = {0, 0};
    int ok = forja_json_leer_valor(&j, &v);
    if (ok) {
        forja_json_espacios(&j);
        if (j.pos < j.n) {
            forja_json_err(&j, "trailing characters", j.pos);
            ok = 0;
        }
    }
    void *r = forja_arreglo_nuevo(2, 0);
    if (ok) {
        forja_arreglo_fijar(r, 0, 0, FORJA_VALOR_ESCALAR);
        forja_arreglo_fijar(r, 1, v.bits, v.tag);
    } else {
        char *msg = forja_dup(j.mensaje);
        forja_arreglo_fijar(r, 0, 1, FORJA_VALOR_ESCALAR);
        forja_arreglo_fijar(r, 1, (int64_t)(intptr_t)msg, FORJA_VALOR_TEXTO);
    }
    return r;
}

static void forja_json_valor(ForjaTextoBuf *b, int64_t tipo, int64_t valor) {
    /* Caja de un valor sin tipo (`FORJA_VALOR_*`): se despacha por su tag. */
    if (tipo == FORJA_JSON_TAG && valor && forja_tag_de((void *)(intptr_t)valor) == FORJA_T_CAJA) {
        const int64_t *c = (const int64_t *)(intptr_t)valor;
        switch (c[0]) {
            case FORJA_VALOR_BOOL: forja_buf_texto(b, c[1] ? "true" : "false"); return;
            case FORJA_VALOR_NULO: forja_buf_texto(b, "null"); return;
            case FORJA_VALOR_DEC: forja_buf_texto(b, forja_valor_a_texto(c[1], c[0])); return;
            case FORJA_VALOR_TEXTO: forja_buf_json_texto(b, (const char *)(intptr_t)c[1]); return;
            default: break;
        }
    }
    if (tipo == FORJA_JSON_BOOL) {
        forja_buf_texto(b, valor ? "true" : "false");
        return;
    }
    if (tipo == FORJA_JSON_NULO) {
        forja_buf_texto(b, "null");
        return;
    }
    if (tipo == FORJA_JSON_NUMERO) {
        forja_buf_texto(b, (const char *)(intptr_t)valor);
        return;
    }
    void *p = (void *)(intptr_t)valor;
    switch (forja_tag_de(p)) {
        case FORJA_T_TEXTO:
            forja_buf_json_texto(b, (const char *)p);
            return;
        case FORJA_T_ARREGLO: {
            const ForjaArreglo *a = (const ForjaArreglo *)p;
            forja_buf_agregar(b, "[", 1);
            for (int64_t i = 0; a && i < a->len; i++) {
                if (i) forja_buf_agregar(b, ",", 1);
                forja_json_celda(b, a->datos[i], a->tags ? a->tags[i] : 0);
            }
            forja_buf_agregar(b, "]", 1);
            return;
        }
        case FORJA_T_CAJA: {
            const int64_t *c = (const int64_t *)p;
            forja_json_celda(b, c[1], c[0]);
            return;
        }
        case FORJA_T_MAPA: {
            const ForjaMapa *m = (const ForjaMapa *)p;
            forja_buf_agregar(b, "{", 1);
            int64_t escritos = 0;
            /* Claves ordenadas, igual que el `json_stringificar` de la VM:
             * el orden del `HashMap` cambiaría el JSON entre corridas. */
            int64_t orden_n = 0;
            ForjaParOrd **orden = forja_mapa_ordenado((ForjaMapa *)m, &orden_n);
            for (int64_t i = 0; i < orden_n; i++) {
                ForjaParOrd *o = orden[i];
                ForjaPar *par = &o->par;
                if (escritos++) forja_buf_agregar(b, ",", 1);
                if (o->meta & PAR_META_TEXTO) {
                    forja_buf_json_texto(b, par->clave_texto);
                } else {
                    char clave[32];
                    snprintf(clave, sizeof clave, "%lld", (long long)par->clave);
                    forja_buf_json_texto(b, clave);
                }
                forja_buf_agregar(b, ":", 1);
                forja_json_celda(b, par->valor, par_tag(o->meta));
            }
            forja_buf_agregar(b, "}", 1);
            return;
        }
        default: {
            char numero[32];
            snprintf(numero, sizeof numero, "%lld", (long long)valor);
            forja_buf_texto(b, numero);
        }
    }
}

/* `tipo` es el tag estático del primer nivel (ver los `FORJA_JSON_*`). */
void *forja_json_stringificar(int64_t valor, int64_t tipo) {
    ForjaTextoBuf b = {NULL, 0, 0};
    forja_buf_agregar(&b, "", 0);
    forja_json_valor(&b, tipo, valor);
    ForjaArreglo *r = (ForjaArreglo *)forja_arreglo_nuevo(2, 0);
    r->datos[0] = 0;
    r->datos[1] = (int64_t)(intptr_t)forja_dup(b.datos ? b.datos : "");
    free(b.datos);
    return r;
}

/* ── csv (`std/csv`) ──────────────────────────────────────────────────── */
/* `_csv_parsear`, `_csv_parsear_con_cabeceras`, `_csv_generar` y
 * `_csv_generar_con_cabeceras` copian `native_registry/csv.rs`: una fila por
 * línea de `lines()` de Rust (sin la fila vacía del `\n` final y con el `\r`
 * recortado) y un campo por coma, con `trim()`. Las comillas dobles no son
 * especiales: `"a,b"` son dos campos, igual que en la VM.
 *
 * shortcut: el recorte es de espacios ASCII, no el `trim()` Unicode de la VM;
 * subir a UTF-8 completo si aparece un CSV con espacios no ASCII. */
#define FORJA_ESPACIO(c)                                                                            \
    ((c) == ' ' || (c) == '\t' || (c) == '\r' || (c) == '\n' || (c) == '\v' || (c) == '\f')

/* Fin de la línea que empieza en `p`: hasta el `\n` (`nl`, o `NULL`) y sin el
 * `\r` previo que deja un archivo con CRLF. */
static const char *forja_csv_fin_linea(const char *p, const char *nl) {
    const char *fin = nl ? nl : p + strlen(p);
    return (fin > p && fin[-1] == '\r') ? fin - 1 : fin;
}

/* Campos de `[ini, fin)` en un arreglo de textos, recortados con `trim()`. */
static ForjaArreglo *forja_csv_campos(const char *ini, const char *fin) {
    ForjaArreglo *campos = (ForjaArreglo *)forja_arreglo_nuevo(0, 1);
    for (;;) {
        const char *coma = (const char *)memchr(ini, ',', (size_t)(fin - ini));
        const char *fin_campo = coma ? coma : fin;
        const char *c = ini;
        while (c < fin_campo && FORJA_ESPACIO((unsigned char)*c)) c++;
        const char *d = fin_campo;
        while (d > c && FORJA_ESPACIO((unsigned char)d[-1])) d--;
        char *campo = forja_texto_alloc((int64_t)(d - c) + 1);
        memcpy(campo, c, (size_t)(d - c));
        campo[d - c] = '\0';
        forja_empujar(campos, (int64_t)(intptr_t)campo);
        if (!coma) return campos;
        ini = coma + 1;
    }
}

void *forja_csv_parsear(const char *texto) {
    const char *p = texto ? texto : "";
    ForjaArreglo *filas = (ForjaArreglo *)forja_arreglo_nuevo(0, 0);
    while (*p) {
        const char *nl = strchr(p, '\n');
        ForjaArreglo *campos = forja_csv_campos(p, forja_csv_fin_linea(p, nl));
        forja_empujar(filas, (int64_t)(intptr_t)campos);
        if (!nl) break;
        p = nl + 1;
    }
    return filas;
}

/* Una fila por línea de datos; cada fila es un arreglo de pares
 * `[cabecera, valor]`, que es lo que espera `csv.parsear_con_cabeceras` para
 * armar el mapa. Con menos de dos líneas (sólo la cabecera) no hay filas. */
void *forja_csv_parsear_con_cabeceras(const char *texto) {
    const char *p = texto ? texto : "";
    ForjaArreglo *filas = (ForjaArreglo *)forja_arreglo_nuevo(0, 0);
    if (!*p) return filas;
    const char *nl = strchr(p, '\n');
    ForjaArreglo *cabeceras = forja_csv_campos(p, forja_csv_fin_linea(p, nl));
    if (!nl) return filas;
    p = nl + 1;
    while (*p) {
        nl = strchr(p, '\n');
        ForjaArreglo *valores = forja_csv_campos(p, forja_csv_fin_linea(p, nl));
        ForjaArreglo *pares = (ForjaArreglo *)forja_arreglo_nuevo(0, 0);
        for (int64_t i = 0; i < cabeceras->len; i++) {
            ForjaArreglo *par = (ForjaArreglo *)forja_arreglo_nuevo(2, 1);
            par->datos[0] = cabeceras->datos[i];
            par->datos[1] = (i < valores->len) ? valores->datos[i]
                                               : (int64_t)(intptr_t)forja_dup("");
            forja_empujar(pares, (int64_t)(intptr_t)par);
        }
        forja_empujar(filas, (int64_t)(intptr_t)pares);
        if (!nl) break;
        p = nl + 1;
    }
    return filas;
}

/* Filas → `campo,campo\n` por renglón. Los campos van crudos: la VM tampoco
 * entrecomilla, así que una coma o un salto dentro de un campo se pierde al
 * volver a parsear. */
static void forja_csv_escribir_filas(ForjaTextoBuf *b, const void *filas) {
    const ForjaArreglo *fs = (const ForjaArreglo *)filas;
    for (int64_t i = 0; fs && i < fs->len; i++) {
        const ForjaArreglo *campos = (const ForjaArreglo *)(intptr_t)fs->datos[i];
        for (int64_t j = 0; campos && j < campos->len; j++) {
            if (j) forja_buf_agregar(b, ",", 1);
            const char *campo = (const char *)(intptr_t)campos->datos[j];
            forja_buf_texto(b, campo ? campo : "");
        }
        forja_buf_agregar(b, "\n", 1);
    }
}

void *forja_csv_generar(void *filas) {
    ForjaTextoBuf b = {NULL, 0, 0};
    forja_buf_agregar(&b, "", 0);
    forja_csv_escribir_filas(&b, filas);
    char *r = forja_dup(b.datos ? b.datos : "");
    free(b.datos);
    return r;
}

/* `cabeceras` es un arreglo de textos (lo que declara `std/csv`), pero el
 * nativo también acepta un texto ya unido ("a,b"): se decide por el tag. */
void *forja_csv_generar_con_cabeceras(void *cabeceras, void *filas) {
    ForjaTextoBuf b = {NULL, 0, 0};
    forja_buf_agregar(&b, "", 0);
    if (forja_tag_de(cabeceras) == FORJA_T_ARREGLO) {
        const ForjaArreglo *cs = (const ForjaArreglo *)cabeceras;
        for (int64_t i = 0; i < cs->len; i++) {
            if (i) forja_buf_agregar(&b, ",", 1);
            const char *cab = (const char *)(intptr_t)cs->datos[i];
            forja_buf_texto(&b, cab ? cab : "");
        }
    } else {
        /* `nulo` es alcanzable (la stdlib puede pasar un valor sin tipo): sin
         * el chequeo, `strlen(NULL)` revienta. */
        forja_buf_texto(&b, cabeceras ? (const char *)cabeceras : "");
    }
    forja_buf_agregar(&b, "\n", 1);
    forja_csv_escribir_filas(&b, filas);
    char *r = forja_dup(b.datos ? b.datos : "");
    free(b.datos);
    return r;
}

#endif

/* ── temporizador (`std/temporizador`) ────────────────────────────────── */
/* Objeto `Timer { id, duracion_ms, activo }` (los tres campos son Entero). */
void *forja_temporizador_nuevo(int64_t duracion_ms, int64_t tag) {
    static int64_t contador = 0;
    int64_t *obj = (int64_t *)forja_alloc(3 * 8);
    forja_clase_tag_poner(obj, tag);
    obj[0] = contador++;
    obj[1] = duracion_ms;
    obj[2] = 1;
    return obj;
}

#ifndef FORJA_RT_MIN
/* ── WebSocket (`std/websocket`, RFC 6455) ────────────────────────────── */
/* `_ws_handshake_aceptar(key)`: igual que `forja-native` (usa SHA-256 del
 * key recortado + GUID y lo pasa a base64). */
char *forja_ws_handshake_aceptar(const char *clave) {
    static const char *GUID = "258EAFA5-E914-47DA-95CA-5AB9DC11B85B";
    const char *k = clave ? clave : "";
    while (*k == ' ' || *k == '\t' || *k == '\n' || *k == '\r') k++;
    size_t largo = strlen(k);
    while (largo > 0 && (k[largo - 1] == ' ' || k[largo - 1] == '\t' || k[largo - 1] == '\n'
                         || k[largo - 1] == '\r')) {
        largo--;
    }
    size_t largo_guid = strlen(GUID);
    char *concat = (char *)malloc(largo + largo_guid + 1);
    memcpy(concat, k, largo);
    memcpy(concat + largo, GUID, largo_guid + 1);
    unsigned char hash[32];
    forja_sha256_bytes((const unsigned char *)concat, largo + largo_guid, hash);
    free(concat);
    /* base64 de los 32 bytes */
    static const char *B64 = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    char *r = forja_texto_alloc(64);
    char *o = r;
    for (size_t i = 0; i < 32; i += 3) {
        unsigned b0 = hash[i];
        unsigned b1 = i + 1 < 32 ? hash[i + 1] : 0;
        unsigned b2 = i + 2 < 32 ? hash[i + 2] : 0;
        unsigned v = (b0 << 16) | (b1 << 8) | b2;
        *o++ = B64[(v >> 18) & 0x3F];
        *o++ = B64[(v >> 12) & 0x3F];
        *o++ = (i + 1 < 32) ? B64[(v >> 6) & 0x3F] : '=';
        *o++ = (i + 2 < 32) ? B64[v & 0x3F] : '=';
    }
    *o = '\0';
    return r;
}

/* Copia `b` (largo n) a un texto Forja como lo hace `String::from_utf8_lossy`:
 * un byte inválido es U+FFFD (EF BF BD), igual que la referencia en Rust. */
static char *forja_texto_lossy(const unsigned char *b, size_t n) {
    char *r = forja_texto_alloc((int64_t)(n * 3 + 1));
    size_t j = 0;
    size_t i = 0;
    while (i < n) {
        unsigned char c = b[i];
        size_t larg = 0;
        unsigned cp = 0;
        if (c < 0x80) { larg = 1; cp = c; }
        else if ((c & 0xE0) == 0xC0) { larg = 2; cp = c & 0x1F; }
        else if ((c & 0xF0) == 0xE0) { larg = 3; cp = c & 0x0F; }
        else if ((c & 0xF8) == 0xF0) { larg = 4; cp = c & 0x07; }
        int valido = larg > 0 && i + larg <= n;
        for (size_t k = 1; valido && k < larg; k++) {
            if ((b[i + k] & 0xC0) != 0x80) valido = 0;
            else cp = (cp << 6) | (b[i + k] & 0x3F);
        }
        if (valido) {
            if (larg == 2 && (cp < 0x80 || (cp >= 0xD800 && cp <= 0xDFFF))) valido = 0;
            if (larg == 3 && cp < 0x800) valido = 0;
            if (larg == 4 && (cp < 0x10000 || cp > 0x10FFFF)) valido = 0;
        }
        if (!valido) {
            r[j++] = (char)0xEF;
            r[j++] = (char)0xBF;
            r[j++] = (char)0xBD;
            i++;
            continue;
        }
        for (size_t k = 0; k < larg; k++) r[j++] = (char)b[i + k];
        i += larg;
    }
    r[j] = '\0';
    return r;
}

/* `_ws_frame_codificar(datos, opcode, enmascarado)`: frame binario en un texto
 * (con la conversión lossy de la referencia). */
char *forja_ws_frame_codificar(const char *datos, int64_t opcode, int64_t enmascarado) {
    const unsigned char *payload = (const unsigned char *)(datos ? datos : "");
    size_t largo = strlen((const char *)payload);
    unsigned char *frame = (unsigned char *)malloc(largo + 16);
    size_t n = 0;
    frame[n++] = (unsigned char)(0x80 | (opcode & 0x0F));
    if (largo < 126) {
        frame[n++] = (unsigned char)((enmascarado ? 0x80 : 0) | (unsigned)largo);
    } else if (largo <= 65535) {
        frame[n++] = (unsigned char)(enmascarado ? 0xFE : 126);
        frame[n++] = (unsigned char)(largo >> 8);
        frame[n++] = (unsigned char)(largo & 0xFF);
    } else {
        frame[n++] = (unsigned char)(enmascarado ? 0xFF : 127);
        for (int i = 7; i >= 0; i--) frame[n++] = (unsigned char)((uint64_t)largo >> (8 * i));
    }
    unsigned char clave[4] = {0, 0, 0, 0};
    if (enmascarado) {
        /* La referencia usa los nanosegundos actuales en el primer byte. */
#ifdef _WIN32
        FILETIME ft;
        GetSystemTimeAsFileTime(&ft);
        uint64_t ns = ((uint64_t)ft.dwHighDateTime << 32 | ft.dwLowDateTime) * 100ULL;
#else
        struct timespec ts;
        clock_gettime(CLOCK_REALTIME, &ts);
        uint64_t ns = (uint64_t)ts.tv_sec * 1000000000ULL + (uint64_t)ts.tv_nsec;
#endif
        clave[0] = (unsigned char)(ns & 0xFF);
        clave[1] = 0xFA;
        clave[2] = 0x5E;
        clave[3] = 0x2B;
        frame[n++] = clave[0]; frame[n++] = clave[1]; frame[n++] = clave[2]; frame[n++] = clave[3];
    }
    for (size_t i = 0; i < largo; i++) {
        frame[n++] = enmascarado ? (unsigned char)(payload[i] ^ clave[i % 4]) : payload[i];
    }
    char *r = forja_texto_lossy(frame, n);
    free(frame);
    return r;
}

/* `_ws_frame_decodificar(frame)`: texto plano `clave|valor|...` con opcode,
 * datos, fin ("true"/"false") y longitud. `NULL` si el frame es inválido. */
char *forja_ws_frame_decodificar(const char *frame_txt) {
    const unsigned char *f = (const unsigned char *)(frame_txt ? frame_txt : "");
    size_t n = strlen((const char *)f);
    if (n < 2) return NULL;
    int fin = (f[0] & 0x80) != 0;
    int opcode = f[0] & 0x0F;
    int enmascarado = (f[1] & 0x80) != 0;
    size_t off = 2;
    uint64_t largo = f[1] & 0x7F;
    if (largo == 126) {
        if (n < 4) return NULL;
        largo = ((uint64_t)f[2] << 8) | f[3];
        off += 2;
    } else if (largo == 127) {
        if (n < 10) return NULL;
        largo = 0;
        for (int i = 0; i < 8; i++) largo = (largo << 8) | f[2 + i];
        off += 8;
    }
    unsigned char clave[4] = {0, 0, 0, 0};
    if (enmascarado) {
        if (n < off + 4) return NULL;
        for (int i = 0; i < 4; i++) clave[i] = f[off + i];
        off += 4;
    }
    if (n < off + largo) return NULL;
    unsigned char *payload = (unsigned char *)malloc((size_t)largo + 1);
    for (size_t i = 0; i < (size_t)largo; i++) {
        payload[i] = enmascarado ? (unsigned char)(f[off + i] ^ clave[i % 4]) : f[off + i];
    }
    char *datos = forja_texto_lossy(payload, (size_t)largo);
    free(payload);
    char *r = forja_texto_alloc((int64_t)strlen(datos) + 128);
    sprintf(r, "opcode|%d|datos|%s|fin|%s|longitud|%llu", opcode, datos,
            fin ? "true" : "false", (unsigned long long)largo);
    return r;
}

#endif

#ifndef FORJA_RT_MIN
/* ── procesos (`std/proceso`) ─────────────────────────────────────────── */
/* `_proceso_ejecutar(cmd, entrada, dir)` → objeto `SalidaProceso`
 * {stdout, stderr, codigo_salida}. `tag` es el de la clase (lo pasa el
 * lowering). Los pipes se leen uno después del otro: con salidas muy grandes
 * (más que el buffer del pipe) se podría bloquear; `shortcut`, alcanza para
 * comandos cortos. */
#ifdef _WIN32
static void forja_leer_pipe(HANDLE h, char **salida, size_t *largo) {
    size_t cap = 256, n = 0;
    char *buf = (char *)malloc(cap);
    for (;;) {
        DWORD leidos = 0;
        char tmp[1024];
        if (!ReadFile(h, tmp, sizeof tmp, &leidos, NULL) || leidos == 0) break;
        if (n + leidos + 1 > cap) { while (n + leidos + 1 > cap) cap *= 2; buf = (char *)realloc(buf, cap); }
        memcpy(buf + n, tmp, leidos);
        n += leidos;
    }
    buf[n] = '\0';
    *salida = buf;
    *largo = n;
}
void *forja_proceso_ejecutar(const char *cmd, const char *entrada, const char *dir, int64_t tag) {
    const char *comando = cmd ? cmd : "";
    const char *stdin_txt = entrada ? entrada : "";
    const char *directorio = dir ? dir : "";
    SECURITY_ATTRIBUTES sa;
    memset(&sa, 0, sizeof sa);
    sa.nLength = (DWORD)sizeof sa;
    sa.bInheritHandle = TRUE;
    HANDLE out_r = NULL, out_w = NULL, err_r = NULL, err_w = NULL, in_r = NULL, in_w = NULL;
    if (!CreatePipe(&out_r, &out_w, &sa, 0) || !CreatePipe(&err_r, &err_w, &sa, 0)
        || !CreatePipe(&in_r, &in_w, &sa, 0)) {
        if (out_r) CloseHandle(out_r); if (out_w) CloseHandle(out_w);
        if (err_r) CloseHandle(err_r); if (err_w) CloseHandle(err_w);
        if (in_r) CloseHandle(in_r); if (in_w) CloseHandle(in_w);
        int64_t *obj = (int64_t *)forja_alloc(3 * 8);
        forja_clase_tag_poner(obj, tag);
        obj[0] = (int64_t)(intptr_t)forja_dup("");
        obj[1] = (int64_t)(intptr_t)forja_dup("no se pudo crear el proceso");
        obj[2] = -1;
        return obj;
    }
    SetHandleInformation(out_r, HANDLE_FLAG_INHERIT, 0);
    SetHandleInformation(err_r, HANDLE_FLAG_INHERIT, 0);
    SetHandleInformation(in_w, HANDLE_FLAG_INHERIT, 0);
    STARTUPINFOA si;
    memset(&si, 0, sizeof si);
    si.cb = (DWORD)sizeof si;
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdOutput = out_w;
    si.hStdError = err_w;
    si.hStdInput = in_r;
    size_t largo_cmd = strlen(comando) + 16;
    char *linea = (char *)malloc(largo_cmd);
    snprintf(linea, largo_cmd, "cmd /C %s", comando);
    PROCESS_INFORMATION pi;
    memset(&pi, 0, sizeof pi);
    BOOL ok = CreateProcessA(NULL, linea, NULL, NULL, TRUE, 0, NULL,
                             directorio[0] ? directorio : NULL, &si, &pi);
    free(linea);
    CloseHandle(out_w);
    CloseHandle(err_w);
    CloseHandle(in_r);
    int64_t codigo = -1;
    char *salida_out = NULL, *salida_err = NULL;
    size_t n_out = 0, n_err = 0;
    if (ok) {
        if (stdin_txt[0]) {
            DWORD escritos = 0;
            WriteFile(in_w, stdin_txt, (DWORD)strlen(stdin_txt), &escritos, NULL);
        }
        CloseHandle(in_w);
        forja_leer_pipe(out_r, &salida_out, &n_out);
        forja_leer_pipe(err_r, &salida_err, &n_err);
        WaitForSingleObject(pi.hProcess, INFINITE);
        DWORD cod = 0;
        if (GetExitCodeProcess(pi.hProcess, &cod)) codigo = (int64_t)cod;
        CloseHandle(pi.hProcess);
        CloseHandle(pi.hThread);
    } else {
        CloseHandle(in_w);
        salida_out = (char *)malloc(1);
        salida_out[0] = '\0';
        salida_err = (char *)malloc(64);
        snprintf(salida_err, 64, "no se pudo iniciar el proceso");
        n_err = strlen(salida_err);
    }
    CloseHandle(out_r);
    CloseHandle(err_r);
    int64_t *obj = (int64_t *)forja_alloc(3 * 8);
    forja_clase_tag_poner(obj, tag);
    char *t_out = forja_texto_alloc((int64_t)n_out + 1);
    memcpy(t_out, salida_out, n_out + 1);
    char *t_err = forja_texto_alloc((int64_t)n_err + 1);
    memcpy(t_err, salida_err, n_err + 1);
    free(salida_out);
    free(salida_err);
    obj[0] = (int64_t)(intptr_t)t_out;
    obj[1] = (int64_t)(intptr_t)t_err;
    obj[2] = codigo;
    return obj;
}
#else
void *forja_proceso_ejecutar(const char *cmd, const char *entrada, const char *dir, int64_t tag) {
    const char *comando = cmd ? cmd : "";
    const char *stdin_txt = entrada ? entrada : "";
    const char *directorio = dir ? dir : "";
    int out_p[2], err_p[2], in_p[2];
    int64_t codigo = -1;
    char *salida_out = (char *)malloc(1), *salida_err = (char *)malloc(1);
    salida_out[0] = '\0';
    salida_err[0] = '\0';
    if (pipe(out_p) == 0 && pipe(err_p) == 0 && pipe(in_p) == 0) {
        pid_t pid = fork();
        if (pid == 0) {
            dup2(in_p[0], 0);
            dup2(out_p[1], 1);
            dup2(err_p[1], 2);
            close(in_p[0]); close(in_p[1]);
            close(out_p[0]); close(out_p[1]);
            close(err_p[0]); close(err_p[1]);
            if (directorio[0] && chdir(directorio) != 0) _exit(127);
            execl("/bin/sh", "sh", "-c", comando, (char *)NULL);
            _exit(127);
        }
        close(in_p[0]); close(out_p[1]); close(err_p[1]);
        if (stdin_txt[0]) {
            ssize_t _ = write(in_p[1], stdin_txt, strlen(stdin_txt));
            (void)_;
        }
        close(in_p[1]);
        size_t cap = 256, n = 0;
        salida_out = (char *)realloc(salida_out, cap);
        while (1) {
            if (n + 1024 + 1 > cap) { cap *= 2; salida_out = (char *)realloc(salida_out, cap); }
            ssize_t k = read(out_p[0], salida_out + n, 1024);
            if (k <= 0) break;
            n += (size_t)k;
        }
        salida_out[n] = '\0';
        size_t cap2 = 256, n2 = 0;
        salida_err = (char *)realloc(salida_err, cap2);
        while (1) {
            if (n2 + 1024 + 1 > cap2) { cap2 *= 2; salida_err = (char *)realloc(salida_err, cap2); }
            ssize_t k = read(err_p[0], salida_err + n2, 1024);
            if (k <= 0) break;
            n2 += (size_t)k;
        }
        salida_err[n2] = '\0';
        close(out_p[0]);
        close(err_p[0]);
        int estado = 0;
        waitpid(pid, &estado, 0);
        codigo = WIFEXITED(estado) ? WEXITSTATUS(estado) : -1;
        (void)n2;
    }
    int64_t *obj = (int64_t *)forja_alloc(3 * 8);
    forja_clase_tag_poner(obj, tag);
    char *t_out = forja_texto_alloc((int64_t)strlen(salida_out) + 1);
    strcpy(t_out, salida_out);
    char *t_err = forja_texto_alloc((int64_t)strlen(salida_err) + 1);
    strcpy(t_err, salida_err);
    free(salida_out);
    free(salida_err);
    obj[0] = (int64_t)(intptr_t)t_out;
    obj[1] = (int64_t)(intptr_t)t_err;
    obj[2] = codigo;
    return obj;
}
#endif

int64_t forja_proceso_pid_actual(void) {
#ifdef _WIN32
    return (int64_t)GetCurrentProcessId();
#else
    return (int64_t)getpid();
#endif
}

int64_t forja_proceso_esta_ejecutando(int64_t pid) {
    if (pid <= 0) return 0;
#ifdef _WIN32
    HANDLE h = OpenProcess(0x1000 /* PROCESS_QUERY_LIMITED_INFORMATION */, 0, (DWORD)pid);
    if (!h) return 0;
    DWORD cod = 0;
    int ok = GetExitCodeProcess(h, &cod) != 0;
    CloseHandle(h);
    return (ok && cod == 259 /* STILL_ACTIVE */) ? 1 : 0;
#else
    return kill((pid_t)pid, 0) == 0 ? 1 : 0;
#endif
}

#endif

#ifndef FORJA_RT_MIN
/* ── compartido (`std/compartido`) ────────────────────────────────────── */
/* Celdas globales del proceso: cada `hilo { }` corre con una VM nueva y un
 * montículo clonado, así que una variable del hilo principal no se ve desde el
 * hilo. Estas celdas sí. Un mutex para todas —igual que el `Mutex<Vec<_>>` de
 * `compiler/forja-native`—: `shortcut:` con mucha contención pediría un mutex
 * por celda, pero el caso de uso es un contador de requests.
 *
 * shortcut: el valor viaja en un i64, así que el runtime sólo distingue enteros
 * y booleanos (1/0, como la casilla de un mapa): un Decimal se trunca y
 * `tipo()` de la celda dice siempre "entero". Llega exacto con el modelo de
 * valores con tag (A6). */
static ForjaMutex compartidos_mutex;
static int64_t *compartidos = NULL;
static int64_t compartidos_n = 0;
static int64_t compartidos_cap = 0;

/* El mutex necesita inicialización de una sola vez y `_compartido_nuevo` puede
 * llamarse desde un `hilo { }`: `InitOnce`/`pthread_once` evitan la carrera de
 * un flag booleano. */
#ifdef _WIN32
static INIT_ONCE compartidos_once = INIT_ONCE_STATIC_INIT;
static BOOL CALLBACK forja_compartido_iniciar(PINIT_ONCE una, PVOID p, PVOID *c) {
    (void)una;
    (void)p;
    (void)c;
    forja_mutex_init(&compartidos_mutex);
    return TRUE;
}
static void forja_compartido_asegurar(void) {
    InitOnceExecuteOnce(&compartidos_once, forja_compartido_iniciar, NULL, NULL);
}
#else
static pthread_once_t compartidos_once = PTHREAD_ONCE_INIT;
static void forja_compartido_iniciar(void) { forja_mutex_init(&compartidos_mutex); }
static void forja_compartido_asegurar(void) {
    pthread_once(&compartidos_once, forja_compartido_iniciar);
}
#endif

/* Un handle fuera de rango es un error del programa: la VM devuelve ErrFast. */
static void forja_compartido_verificar(int64_t handle, const char *quien) {
    if (handle < 0 || handle >= compartidos_n) {
        fprintf(stderr, "forja: %s: handle inexistente (%lld)\n", quien, (long long)handle);
        exit(1);
    }
}

int64_t forja_compartido_nuevo(int64_t valor) {
    forja_compartido_asegurar();
    forja_mutex_lock(&compartidos_mutex);
    if (compartidos_n == compartidos_cap) {
        int64_t cap = compartidos_cap ? compartidos_cap * 2 : 8;
        int64_t *nuevas = (int64_t *)calloc((size_t)cap, sizeof(int64_t));
        if (!nuevas) forja_error("sin memoria");
        if (compartidos) memcpy(nuevas, compartidos, (size_t)compartidos_n * sizeof(int64_t));
        free(compartidos);
        compartidos = nuevas;
        compartidos_cap = cap;
    }
    int64_t handle = compartidos_n++;
    compartidos[handle] = valor;
    forja_mutex_unlock(&compartidos_mutex);
    return handle;
}

int64_t forja_compartido_obtener(int64_t handle) {
    forja_compartido_asegurar();
    forja_mutex_lock(&compartidos_mutex);
    forja_compartido_verificar(handle, "_compartido_obtener");
    int64_t valor = compartidos[handle];
    forja_mutex_unlock(&compartidos_mutex);
    return valor;
}

/* `shortcut:` el store compartido es i64: un Decimal se trunca (la VM hace
 * aritmética real y acepta decimales). Los usos reales son enteros (contadores
 * de requests); upgrade cuando el modelo de escalares con tag llegue a A6. */
int64_t forja_compartido_fijar(int64_t handle, int64_t valor) {
    forja_compartido_asegurar();
    forja_mutex_lock(&compartidos_mutex);
    forja_compartido_verificar(handle, "_compartido_fijar");
    int64_t anterior = compartidos[handle];
    compartidos[handle] = valor;
    forja_mutex_unlock(&compartidos_mutex);
    return anterior;
}

/* Suma atómica bajo el mutex: es el contador de requests. */
int64_t forja_compartido_sumar(int64_t handle, int64_t delta) {
    forja_compartido_asegurar();
    forja_mutex_lock(&compartidos_mutex);
    forja_compartido_verificar(handle, "_compartido_sumar");
    compartidos[handle] += delta;
    int64_t nuevo = compartidos[handle];
    forja_mutex_unlock(&compartidos_mutex);
    return nuevo;
}

/* Celdas compartidas de texto: copia propia de cada valor bajo el mismo mutex. */
static char **compartidos_texto = NULL;
static int64_t compartidos_texto_n = 0;
static int64_t compartidos_texto_cap = 0;

static char *forja_cadena_copia(const char *s) {
    size_t n = strlen(s ? s : "") + 1;
    char *r = (char *)malloc(n);
    if (!r) forja_error("sin memoria");
    memcpy(r, s ? s : "", n);
    return r;
}

int64_t forja_compartido_texto_nuevo(const char *texto) {
    forja_compartido_asegurar();
    forja_mutex_lock(&compartidos_mutex);
    if (compartidos_texto_n == compartidos_texto_cap) {
        int64_t cap = compartidos_texto_cap ? compartidos_texto_cap * 2 : 8;
        char **nuevas = (char **)calloc((size_t)cap, sizeof(char *));
        if (!nuevas) forja_error("sin memoria");
        if (compartidos_texto) {
            memcpy(nuevas, compartidos_texto, (size_t)compartidos_texto_n * sizeof(char *));
            free(compartidos_texto);
        }
        compartidos_texto = nuevas;
        compartidos_texto_cap = cap;
    }
    int64_t handle = compartidos_texto_n++;
    compartidos_texto[handle] = forja_cadena_copia(texto);
    forja_mutex_unlock(&compartidos_mutex);
    return handle;
}

char *forja_compartido_texto_obtener(int64_t handle) {
    forja_compartido_asegurar();
    forja_mutex_lock(&compartidos_mutex);
    if (handle < 0 || handle >= compartidos_texto_n)
        forja_error("_compartido_texto_obtener: handle inexistente");
    char *copia = forja_cadena_copia(compartidos_texto[handle]);
    forja_mutex_unlock(&compartidos_mutex);
    char *r = forja_dup(copia);
    free(copia);
    return r;
}

char *forja_compartido_texto_fijar(int64_t handle, const char *texto) {
    forja_compartido_asegurar();
    forja_mutex_lock(&compartidos_mutex);
    if (handle < 0 || handle >= compartidos_texto_n)
        forja_error("_compartido_texto_fijar: handle inexistente");
    char *anterior = forja_cadena_copia(compartidos_texto[handle]);
    free(compartidos_texto[handle]);
    compartidos_texto[handle] = forja_cadena_copia(texto);
    forja_mutex_unlock(&compartidos_mutex);
    char *r = forja_dup(anterior);
    free(anterior);
    return r;
}

/* Celdas compartidas de mapa texto->texto bajo el mutex global. */
typedef struct {
    char **claves;
    char **valores;
    int64_t n;
    int64_t cap;
} ForjaMapaComp;
static ForjaMapaComp *compartidos_mapas = NULL;
static int64_t compartidos_mapas_n = 0;
static int64_t compartidos_mapas_cap = 0;

static void forja_mapa_comp_verificar(int64_t h) {
    if (h < 0 || h >= compartidos_mapas_n) forja_error("compartido_mapa: handle inexistente");
}
int64_t forja_compartido_mapa_nuevo(void) {
    forja_compartido_asegurar();
    forja_mutex_lock(&compartidos_mutex);
    if (compartidos_mapas_n == compartidos_mapas_cap) {
        int64_t cap = compartidos_mapas_cap ? compartidos_mapas_cap * 2 : 8;
        ForjaMapaComp *n = (ForjaMapaComp *)calloc((size_t)cap, sizeof(ForjaMapaComp));
        if (!n) forja_error("sin memoria");
        if (compartidos_mapas) {
            memcpy(n, compartidos_mapas, (size_t)compartidos_mapas_n * sizeof(ForjaMapaComp));
            free(compartidos_mapas);
        }
        compartidos_mapas = n;
        compartidos_mapas_cap = cap;
    }
    int64_t h = compartidos_mapas_n++;
    forja_mutex_unlock(&compartidos_mutex);
    return h;
}
static int64_t forja_mapa_comp_buscar(ForjaMapaComp *m, const char *k) {
    for (int64_t i = 0; i < m->n; i++) if (strcmp(m->claves[i], k) == 0) return i;
    return -1;
}
char *forja_compartido_mapa_fijar(int64_t h, const char *clave, const char *valor) {
    forja_compartido_asegurar();
    forja_mutex_lock(&compartidos_mutex);
    forja_mapa_comp_verificar(h);
    ForjaMapaComp *m = &compartidos_mapas[h];
    const char *k = clave ? clave : "";
    const char *v = valor ? valor : "";
    int64_t i = forja_mapa_comp_buscar(m, k);
    char *ant = forja_cadena_copia(i >= 0 ? m->valores[i] : "");
    if (i >= 0) { free(m->valores[i]); m->valores[i] = forja_cadena_copia(v); }
    else {
        if (m->n == m->cap) {
            int64_t cap = m->cap ? m->cap * 2 : 8;
            m->claves = (char **)realloc(m->claves, (size_t)cap * sizeof(char *));
            m->valores = (char **)realloc(m->valores, (size_t)cap * sizeof(char *));
            if (!m->claves || !m->valores) forja_error("sin memoria");
            m->cap = cap;
        }
        m->claves[m->n] = forja_cadena_copia(k);
        m->valores[m->n] = forja_cadena_copia(v);
        m->n++;
    }
    forja_mutex_unlock(&compartidos_mutex);
    char *r = forja_dup(ant);
    free(ant);
    return r;
}
char *forja_compartido_mapa_obtener(int64_t h, const char *clave) {
    forja_compartido_asegurar();
    forja_mutex_lock(&compartidos_mutex);
    forja_mapa_comp_verificar(h);
    ForjaMapaComp *m = &compartidos_mapas[h];
    int64_t i = forja_mapa_comp_buscar(m, clave ? clave : "");
    char *copia = forja_cadena_copia(i >= 0 ? m->valores[i] : "");
    forja_mutex_unlock(&compartidos_mutex);
    char *r = forja_dup(copia);
    free(copia);
    return r;
}
int64_t forja_compartido_mapa_eliminar(int64_t h, const char *clave) {
    forja_compartido_asegurar();
    forja_mutex_lock(&compartidos_mutex);
    forja_mapa_comp_verificar(h);
    ForjaMapaComp *m = &compartidos_mapas[h];
    int64_t i = forja_mapa_comp_buscar(m, clave ? clave : "");
    int64_t borrado = 0;
    if (i >= 0) {
        free(m->claves[i]); free(m->valores[i]);
        m->claves[i] = m->claves[m->n - 1];
        m->valores[i] = m->valores[m->n - 1];
        m->n--; borrado = 1;
    }
    forja_mutex_unlock(&compartidos_mutex);
    return borrado;
}
int64_t forja_compartido_mapa_largo(int64_t h) {
    forja_compartido_asegurar();
    forja_mutex_lock(&compartidos_mutex);
    forja_mapa_comp_verificar(h);
    int64_t n = compartidos_mapas[h].n;
    forja_mutex_unlock(&compartidos_mutex);
    return n;
}

char *forja_compartido_mapa_cas(int64_t h, const char *clave, const char *esperado, const char *nuevo) {
    forja_compartido_asegurar();
    forja_mutex_lock(&compartidos_mutex);
    forja_mapa_comp_verificar(h);
    ForjaMapaComp *m = &compartidos_mapas[h];
    const char *k = clave ? clave : "";
    const char *esp = esperado ? esperado : "";
    const char *nuevo_s = nuevo ? nuevo : "";
    int64_t i = forja_mapa_comp_buscar(m, k);
    const char *actual = i >= 0 ? m->valores[i] : "";
    /* Copiar ANTES de reemplazar/liberar el valor: si se copiaba después,
     * `actual` era un puntero liberado que podía reutilizar `nuevo_s`, y CAS
     * devolvía el valor nuevo en vez del anterior (714_limitador fallaba ~5%). */
    char *copia = forja_cadena_copia(actual);
    if (strcmp(copia, esp) == 0) {
        if (i >= 0) { free(m->valores[i]); m->valores[i] = forja_cadena_copia(nuevo_s); }
        else {
            if (m->n == m->cap) {
                int64_t cap = m->cap ? m->cap * 2 : 8;
                m->claves = (char **)realloc(m->claves, (size_t)cap * sizeof(char *));
                m->valores = (char **)realloc(m->valores, (size_t)cap * sizeof(char *));
                if (!m->claves || !m->valores) forja_error("sin memoria");
                m->cap = cap;
            }
            m->claves[m->n] = forja_cadena_copia(k);
            m->valores[m->n] = forja_cadena_copia(nuevo_s);
            m->n++;
        }
    }
    forja_mutex_unlock(&compartidos_mutex);
    char *r = forja_dup(copia);
    free(copia);
    return r;
}

void *forja_compartido_mapa_claves(int64_t h) {
    forja_compartido_asegurar();
    forja_mutex_lock(&compartidos_mutex);
    forja_mapa_comp_verificar(h);
    ForjaMapaComp *m = &compartidos_mapas[h];
    int64_t n = m->n;
    char **copias = (char **)malloc((size_t)(n ? n : 1) * sizeof(char *));
    if (!copias) forja_error("sin memoria");
    for (int64_t i = 0; i < n; i++) copias[i] = forja_cadena_copia(m->claves[i]);
    forja_mutex_unlock(&compartidos_mutex);
    // `forja_arreglo_nuevo(n)` ya deja len=n; con `empujar` quedaban n ceros
    // delante de las claves (714_limitador veía una clave "0").
    void *arr = forja_arreglo_nuevo(0, 1);
    for (int64_t i = 0; i < n; i++) {
        char *k = forja_dup(copias[i]);
        free(copias[i]);
        forja_empujar(arr, (int64_t)(intptr_t)k);
    }
    free(copias);
    return arr;
}

#endif

#ifndef FORJA_RT_MIN
/* ── toml (`std/toml`) ────────────────────────────────────────────────── */
/* `_toml_parsear(texto)`: pares `clave = valor`, tablas `[a.b]`, textos,
 * enteros, decimales, booleanos y arreglos (sin fechas, multilínea ni tablas
 * inline). Misma semántica que
 * `compiler/forja-native/src/native_registry/toml.rs`; las claves del mapa
 * viajan a la arena para que el registro de tags las reconozca como textos.
 *
 * El booleano se guarda con su tag (`FORJA_VALOR_BOOL`) para que `escribir` lo
 * imprima como `verdadero` y `_toml_generar` como `true`.
 *
 * shortcut: un decimal o un booleano **dentro de un arreglo** viaja como i64 sin
 * tag (las casillas de un arreglo no lo llevan): el decimal se trunca y el
 * booleano queda 1/0. El recorte es de espacios ASCII, no el `trim()` Unicode
 * de la VM. */

static void forja_toml_recortar(const char **ini, const char **fin) {
    while (*ini < *fin && FORJA_ESPACIO((unsigned char)**ini)) (*ini)++;
    while (*fin > *ini && FORJA_ESPACIO((unsigned char)(*fin)[-1])) (*fin)--;
}

static char *forja_texto_rango(const char *ini, const char *fin) {
    int64_t n = (int64_t)(fin - ini);
    char *r = forja_texto_alloc(n + 1);
    memcpy(r, ini, (size_t)n);
    r[n] = '\0';
    return r;
}

static void forja_toml_error(int64_t linea, const char *detalle) {
    char msg[256];
    snprintf(msg, sizeof msg, "toml_invalido: línea %lld: %s", (long long)linea, detalle);
    forja_error(msg);
}

/* Tabla de la ruta `partes`: crea las que falten. Un valor que no era tabla se
 * reemplaza por una, como el `or_insert_with` de la referencia. */
static ForjaMapa *forja_toml_tabla(ForjaMapa *raiz, char *const *partes, int64_t n) {
    ForjaMapa *actual = raiz;
    for (int64_t i = 0; i < n; i++) {
        int64_t d = forja_mapa_slot(actual, forja_hash_texto(partes[i]), -1, partes[i]);
        if (!(actual->meta[d] & PAR_META_USADO)) {
            forja_mapa_fijar_texto(actual, partes[i], (int64_t)(intptr_t)forja_mapa_nuevo(), 0);
            /* `fijar` pudo hacer crecer la tabla: el slot anterior ya no vale. */
            d = forja_mapa_slot(actual, forja_hash_texto(partes[i]), -1, partes[i]);
        } else if (forja_tag_de((void *)(intptr_t)actual->tabla[d].valor) != FORJA_T_MAPA) {
            actual->tabla[d].valor = (int64_t)(intptr_t)forja_mapa_nuevo();
            actual->meta[d] = par_meta_tag(actual->meta[d], FORJA_VALOR_ESCALAR);
        }
        actual = (ForjaMapa *)(intptr_t)actual->tabla[d].valor;
    }
    return actual;
}

/* Trozos de `[s, fin)` separados por comas de primer nivel (las de dentro de
 * un texto o de otro arreglo no cuentan). */
typedef struct {
    const char **datos;
    int64_t cuantos;
    int64_t cap;
} ForjaTomlTrozos;

static void forja_toml_trozo(ForjaTomlTrozos *trozos, const char *ini) {
    if (trozos->cuantos == trozos->cap) {
        trozos->cap = trozos->cap ? trozos->cap * 2 : 4;
        trozos->datos = (const char **)realloc((void *)trozos->datos,
                                               (size_t)trozos->cap * sizeof(char *));
        if (!trozos->datos) forja_error("sin memoria");
    }
    trozos->datos[trozos->cuantos++] = ini;
}

static void forja_toml_trozos(const char *s, const char *fin, ForjaTomlTrozos *trozos) {
    trozos->cuantos = 0;
    const char *ini = s;
    int32_t profundidad = 0;
    char comilla = 0;
    for (const char *p = s; p < fin; p++) {
        if (comilla) {
            if (*p == comilla) comilla = 0;
            continue;
        }
        if (*p == '"' || *p == '\'') {
            comilla = *p;
        } else if (*p == '[') {
            profundidad++;
        } else if (*p == ']') {
            profundidad--;
        } else if (*p == ',' && profundidad == 0) {
            forja_toml_trozo(trozos, ini);
            ini = p + 1;
        }
    }
    forja_toml_trozo(trozos, ini);
}

/* Valor a partir de `[s, fin)`: devuelve la casilla (i64) y si es un Texto. */
static int64_t forja_toml_valor(const char *s, const char *fin, int64_t *tag) {
    if (s >= fin) forja_error("toml_invalido: valor vacío");
    *tag = FORJA_VALOR_TEXTO;
    if (*s == '"' || *s == '\'') {
        char comilla = *s;
        if (fin - s < 2 || fin[-1] != comilla) forja_error("toml_invalido: texto sin comilla de cierre");
        const char *ini = s + 1, *c = ini, *c_fin = fin - 1;
        if (comilla == '\'') return (int64_t)(intptr_t)forja_texto_rango(ini, c_fin);
        /* `unescape` de la referencia: \n \t \r \" \\ y el resto queda igual. */
        int64_t n = (int64_t)(c_fin - ini);
        char *r = forja_texto_alloc(n + 1);
        char *o = r;
        while (c < c_fin) {
            if (*c != '\\') {
                *o++ = *c++;
                continue;
            }
            c++;
            if (c >= c_fin) {
                *o++ = '\\';
                break;
            }
            switch (*c) {
                case 'n': *o++ = '\n'; break;
                case 't': *o++ = '\t'; break;
                case 'r': *o++ = '\r'; break;
                case '"': *o++ = '"'; break;
                case '\\': *o++ = '\\'; break;
                default:
                    *o++ = '\\';
                    *o++ = *c;
            }
            c++;
        }
        *o = '\0';
        return (int64_t)(intptr_t)r;
    }
    if (*s == '[') {
        if (fin[-1] != ']') forja_error("toml_invalido: arreglo sin ']'");
        ForjaTomlTrozos trozos = {NULL, 0, 0};
        forja_toml_trozos(s + 1, fin - 1, &trozos);
        ForjaArreglo *a = (ForjaArreglo *)forja_arreglo_nuevo(0, 0);
        for (int64_t i = 0; i < trozos.cuantos; i++) {
            const char *ti = trozos.datos[i];
            const char *tf = i + 1 < trozos.cuantos ? trozos.datos[i + 1] - 1 : fin - 1;
            forja_toml_recortar(&ti, &tf);
            if (ti >= tf) continue;
            int64_t texto = 0;
            forja_empujar(a, forja_toml_valor(ti, tf, &texto));
        }
        free(trozos.datos);
        *tag = FORJA_VALOR_ESCALAR;
        return (int64_t)(intptr_t)a;
    }
    {
        int64_t n = (int64_t)(fin - s);
        if (n == 4 && memcmp(s, "true", 4) == 0) {
            *tag = FORJA_VALOR_BOOL;
            return 1;
        }
        if (n == 5 && memcmp(s, "false", 5) == 0) {
            *tag = FORJA_VALOR_BOOL;
            return 0;
        }
        /* Los `_` de agrupación (`1_000`) se quitan antes de parsear. */
        char *limpio = (char *)malloc((size_t)n + 1);
        if (!limpio) forja_error("sin memoria");
        size_t k = 0;
        for (const char *p = s; p < fin; p++)
            if (*p != '_') limpio[k++] = *p;
        limpio[k] = '\0';
        char *resto = NULL;
        long long entero = strtoll(limpio, &resto, 10);
        if (resto != limpio && resto && *resto == '\0') {
            free(limpio);
            *tag = FORJA_VALOR_ESCALAR;
            return (int64_t)entero;
        }
        resto = NULL;
        double decimal = strtod(limpio, &resto);
        if (resto != limpio && resto && *resto == '\0') {
            free(limpio);
            *tag = FORJA_VALOR_ESCALAR;
            /* La casilla de un mapa es un i64: el decimal se trunca (ver el
             * `shortcut` de arriba). */
            return (int64_t)decimal;
        }
        char detalle[160];
        snprintf(detalle, sizeof detalle, "valor no soportado: %.*s", (int)n, s);
        free(limpio);
        forja_error(detalle);
    }
    return 0;
}

void *forja_toml_parsear(const char *texto) {
    ForjaMapa *raiz = (ForjaMapa *)forja_mapa_nuevo();
    /* Ruta de la tabla actual (`[a.b]`): textos de la arena, reusados como
     * claves del mapa. */
    char **tabla = NULL;
    int64_t n_tabla = 0, cap_tabla = 0;

    const char *p = texto ? texto : "";
    int64_t linea = 0;
    while (*p) {
        const char *nl = strchr(p, '\n');
        const char *fin = nl ? nl : p + strlen(p);
        const char *ini = p;
        linea++;
        forja_toml_recortar(&ini, &fin);
        if (ini == fin || *ini == '#') {
            if (!nl) break;
            p = nl + 1;
            continue;
        }
        if (*ini == '[') {
            const char *tini = ini + 1, *tfin = fin;
            if (tfin - tini < 1 || tfin[-1] != ']') forja_toml_error(linea, "falta ']'");
            tfin--;
            n_tabla = 0;
            const char *q = tini;
            for (;;) {
                const char *coma = (const char *)memchr(q, '.', (size_t)(tfin - q));
                const char *pf = coma ? coma : tfin;
                const char *pi = q;
                forja_toml_recortar(&pi, &pf);
                while (pi < pf && *pi == '"') pi++;
                while (pf > pi && pf[-1] == '"') pf--;
                if (pf > pi) {
                    if (n_tabla == cap_tabla) {
                        cap_tabla = cap_tabla ? cap_tabla * 2 : 4;
                        tabla = (char **)realloc(tabla, (size_t)cap_tabla * sizeof(char *));
                        if (!tabla) forja_error("sin memoria");
                    }
                    tabla[n_tabla++] = forja_texto_rango(pi, pf);
                }
                if (!coma) break;
                q = coma + 1;
            }
            if (n_tabla == 0) forja_toml_error(linea, "tabla sin nombre");
            if (!nl) break;
            p = nl + 1;
            continue;
        }
        const char *igual = (const char *)memchr(ini, '=', (size_t)(fin - ini));
        if (!igual) forja_toml_error(linea, "se esperaba clave = valor");
        const char *ci = ini, *cf = igual;
        forja_toml_recortar(&ci, &cf);
        while (ci < cf && *ci == '"') ci++;
        while (cf > ci && cf[-1] == '"') cf--;
        if (ci == cf) forja_toml_error(linea, "clave vacía");
        const char *vi = igual + 1, *vf = fin;
        forja_toml_recortar(&vi, &vf);
        int64_t tag = FORJA_VALOR_ESCALAR;
        int64_t valor = forja_toml_valor(vi, vf, &tag);
        forja_mapa_fijar_texto(forja_toml_tabla(raiz, tabla, n_tabla),
                               forja_texto_rango(ci, cf), valor, tag);
        if (!nl) break;
        p = nl + 1;
    }
    free(tabla);
    return raiz;
}

/* Pares de un mapa ordenados por clave, para `_toml_generar` (la referencia
 * recorre un `BTreeMap`). */
typedef struct {
    const char *clave;
    int64_t valor;
    int64_t tag;
} ForjaTomlPar;

static int forja_toml_comparar(const void *a, const void *b) {
    const ForjaTomlPar *x = (const ForjaTomlPar *)a;
    const ForjaTomlPar *y = (const ForjaTomlPar *)b;
    return strcmp(x->clave, y->clave);
}

/* Valor TOML: los textos entre comillas (escapando `\` y `"`), los arreglos
 * entre corchetes, los booleanos como `true`/`false` y los escalares con su
 * número. */
static void forja_toml_texto_valor(ForjaTextoBuf *b, int64_t casilla, int64_t tag) {
    if (tag == FORJA_VALOR_BOOL) {
        forja_buf_texto(b, casilla ? "true" : "false");
        return;
    }
    void *p = (void *)(intptr_t)casilla;
    switch (forja_tag_de(p)) {
        case FORJA_T_TEXTO: {
            forja_buf_agregar(b, "\"", 1);
            for (const char *q = (const char *)p; *q; q++) {
                if (*q == '\\' || *q == '"') forja_buf_agregar(b, "\\", 1);
                forja_buf_agregar(b, q, 1);
            }
            forja_buf_agregar(b, "\"", 1);
            return;
        }
        case FORJA_T_ARREGLO: {
            const ForjaArreglo *a = (const ForjaArreglo *)p;
            forja_buf_agregar(b, "[", 1);
            for (int64_t i = 0; a && i < a->len; i++) {
                if (i) forja_buf_agregar(b, ", ", 2);
                forja_toml_texto_valor(b, a->datos[i], FORJA_VALOR_ESCALAR);
            }
            forja_buf_agregar(b, "]", 1);
            return;
        }
        case FORJA_T_MAPA:
            forja_buf_agregar(b, "\"{}\"", 4);
            return;
        default: {
            char numero[32];
            snprintf(numero, sizeof numero, "%lld", (long long)casilla);
            forja_buf_texto(b, numero);
        }
    }
}

static void forja_toml_escribir_tabla(ForjaMapa *m, const char *prefijo, ForjaTextoBuf *b) {
    if (!m) return;
    ForjaTomlPar *escalares = (ForjaTomlPar *)calloc((size_t)m->len + 1, sizeof(ForjaTomlPar));
    ForjaTomlPar *tablas = (ForjaTomlPar *)calloc((size_t)m->len + 1, sizeof(ForjaTomlPar));
    if (!escalares || !tablas) forja_error("sin memoria");
    int64_t n_esc = 0, n_tab = 0;
    for (int64_t i = 0; i < m->cap; i++) {
        uint8_t meta = m->meta[i];
        if (!(meta & PAR_META_USADO)) continue;
        ForjaPar *p = &m->tabla[i];
        char clave[32];
        const char *nombre = (meta & PAR_META_TEXTO) ? p->clave_texto : NULL;
        if (!nombre) {
            snprintf(clave, sizeof clave, "%lld", (long long)p->clave);
            nombre = clave;
        }
        ForjaTomlPar par = {forja_dup(nombre), p->valor, par_tag(meta)};
        if (forja_tag_de((void *)(intptr_t)p->valor) == FORJA_T_MAPA) {
            tablas[n_tab++] = par;
        } else {
            escalares[n_esc++] = par;
        }
    }
    qsort(escalares, (size_t)n_esc, sizeof(ForjaTomlPar), forja_toml_comparar);
    qsort(tablas, (size_t)n_tab, sizeof(ForjaTomlPar), forja_toml_comparar);
    for (int64_t i = 0; i < n_esc; i++) {
        forja_buf_texto(b, escalares[i].clave);
        forja_buf_agregar(b, " = ", 3);
        forja_toml_texto_valor(b, escalares[i].valor, escalares[i].tag);
        forja_buf_agregar(b, "\n", 1);
    }
    for (int64_t i = 0; i < n_tab; i++) {
        size_t largo = strlen(prefijo) + strlen(tablas[i].clave) + 2;
        char *ruta = (char *)malloc(largo);
        if (!ruta) forja_error("sin memoria");
        if (*prefijo) snprintf(ruta, largo, "%s.%s", prefijo, tablas[i].clave);
        else snprintf(ruta, largo, "%s", tablas[i].clave);
        /* Un renglón en blanco entre tablas, como la referencia. */
        if (b->largo && !(b->largo >= 2 && b->datos[b->largo - 1] == '\n' &&
                          b->datos[b->largo - 2] == '\n'))
            forja_buf_agregar(b, "\n", 1);
        forja_buf_agregar(b, "[", 1);
        forja_buf_texto(b, ruta);
        forja_buf_agregar(b, "]\n", 2);
        forja_toml_escribir_tabla((ForjaMapa *)(intptr_t)tablas[i].valor, ruta, b);
        free(ruta);
    }
    free(escalares);
    free(tablas);
}

void *forja_toml_generar(void *pmapa) {
    ForjaTextoBuf b = {NULL, 0, 0};
    forja_buf_agregar(&b, "", 0);
    forja_toml_escribir_tabla((ForjaMapa *)pmapa, "", &b);
    char *r = forja_dup(b.datos ? b.datos : "");
    free(b.datos);
    return r;
}

/* ── xhb (`std/xhb`) ──────────────────────────────────────────────────── */
/* HomeBank XHB: XML de `<etiqueta atributo="valor"/>`. Misma semántica que
 * `compiler/forja-native/src/native_registry/xhb.rs`: el documento es un mapa
 * con `versiones` y `properties` (mapas) y ocho arreglos de mapas de texto.
 *
 * shortcut: los valores son textos, como en el nativo; un escalar que no sea
 * texto se emite con su número (la referencia deja `""` para nulo y escribe
 * `true`/`false` para un booleano: A6). */

static ForjaPar *forja_mapa_par_texto(ForjaMapa *m, const char *clave) {
    if (!m || m->len == 0) return NULL;
    int64_t d = forja_mapa_slot(m, forja_hash_texto(clave), -1, clave);
    return (m->meta[d] & PAR_META_USADO) ? &m->tabla[d] : NULL;
}

typedef struct {
    char *clave;
    char *valor;
} ForjaXhbAtributo;

typedef struct {
    ForjaXhbAtributo *datos;
    int64_t cuantos;
    int64_t cap;
} ForjaXhbAtributos;

static void forja_xhb_empujar(ForjaXhbAtributos *attrs, char *clave, char *valor) {
    if (attrs->cuantos == attrs->cap) {
        attrs->cap = attrs->cap ? attrs->cap * 2 : 8;
        attrs->datos = (ForjaXhbAtributo *)realloc(
            attrs->datos, (size_t)attrs->cap * sizeof(ForjaXhbAtributo));
        if (!attrs->datos) forja_error("sin memoria");
    }
    attrs->datos[attrs->cuantos].clave = clave;
    attrs->datos[attrs->cuantos].valor = valor;
    attrs->cuantos++;
}

/* Atributos de una etiqueta: `clave = "valor"` (o con comillas simples). Igual
 * que `parsear_xml_attrs` de la referencia: una clave sin comillas no deja par.
 * Los valores se desescapan en el acto. */
static void forja_xhb_atributos(const char *s, size_t n, ForjaXhbAtributos *attrs) {
    size_t i = 0;
    while (i < n) {
        unsigned char c = (unsigned char)s[i];
        /* `is_alphanumeric() || '_' || '-'`: un byte UTF-8 arranca una clave
         * igual que una letra. */
        if (isalnum(c) || c == '_' || c == '-' || c >= 0x80) {
            size_t clave_ini = i;
            while (i < n && s[i] != '=' && !FORJA_ESPACIO((unsigned char)s[i])) i++;
            size_t clave_fin = i;
            while (i < n && (FORJA_ESPACIO((unsigned char)s[i]) || s[i] == '=')) i++;
            if (i < n && (s[i] == '"' || s[i] == '\'')) {
                char comilla = s[i++];
                size_t valor_ini = i;
                size_t valor_fin = i;
                int cerrada = 0;
                while (i < n) {
                    if (s[i] == comilla) {
                        valor_fin = i;
                        i++;
                        cerrada = 1;
                        break;
                    }
                    valor_fin = ++i;
                }
                (void)cerrada; /* sin comilla de cierre el valor llega al final */
                char *valor = forja_texto_rango(s + valor_ini, s + valor_fin);
                valor = forja_reemplazar(valor, "&quot;", "\"");
                valor = forja_reemplazar(valor, "&amp;", "&");
                valor = forja_reemplazar(valor, "&lt;", "<");
                valor = forja_reemplazar(valor, "&gt;", ">");
                valor = forja_reemplazar(valor, "&apos;", "'");
                forja_xhb_empujar(attrs, forja_texto_rango(s + clave_ini, s + clave_fin), valor);
            }
        } else {
            i++;
        }
    }
}

void *forja_xhb_parsear(const char *xml) {
    const char *doc = xml ? xml : "";
    size_t n = strlen(doc);
    char *version = forja_dup("1.3");
    char *fecha = forja_dup("");
    ForjaMapa *properties = (ForjaMapa *)forja_mapa_nuevo();
    ForjaArreglo *cur = (ForjaArreglo *)forja_arreglo_nuevo(0, 0);
    ForjaArreglo *cuentas = (ForjaArreglo *)forja_arreglo_nuevo(0, 0);
    ForjaArreglo *beneficiarios = (ForjaArreglo *)forja_arreglo_nuevo(0, 0);
    ForjaArreglo *categorias = (ForjaArreglo *)forja_arreglo_nuevo(0, 0);
    ForjaArreglo *etiquetas = (ForjaArreglo *)forja_arreglo_nuevo(0, 0);
    ForjaArreglo *operaciones = (ForjaArreglo *)forja_arreglo_nuevo(0, 0);
    ForjaArreglo *archivos = (ForjaArreglo *)forja_arreglo_nuevo(0, 0);
    ForjaArreglo *asignaciones = (ForjaArreglo *)forja_arreglo_nuevo(0, 0);
    size_t pos = 0;
    while (pos < n) {
        const char *abre = (const char *)memchr(doc + pos, '<', n - pos);
        if (!abre) break;
        size_t contenido_ini = (size_t)(abre - doc) + 1;
        const char *cierra = (const char *)memchr(doc + contenido_ini, '>', n - contenido_ini);
        if (!cierra) break;
        size_t contenido_fin = (size_t)(cierra - doc);
        pos = contenido_fin + 1;
        const char *contenido = doc + contenido_ini;
        size_t largo = contenido_fin - contenido_ini;
        if (largo >= 4 && memcmp(contenido, "?xml", 4) == 0) continue;
        if (largo >= 3 && memcmp(contenido, "!--", 3) == 0) continue;
        /* `trim_end_matches('/')` y después `trim()`. */
        while (largo > 0 && contenido[largo - 1] == '/') largo--;
        while (largo > 0 && FORJA_ESPACIO((unsigned char)*contenido)) {
            contenido++;
            largo--;
        }
        while (largo > 0 && FORJA_ESPACIO((unsigned char)contenido[largo - 1])) largo--;
        size_t corte = 0;
        while (corte < largo && !FORJA_ESPACIO((unsigned char)contenido[corte])) corte++;
        const char *nombre = contenido;
        size_t n_nombre = corte;
        ForjaXhbAtributos attrs = {NULL, 0, 0};
        forja_xhb_atributos(contenido + corte, largo - corte, &attrs);
#define FORJA_ETIQUETA(texto) (n_nombre == sizeof(texto) - 1 && memcmp(nombre, texto, sizeof(texto) - 1) == 0)
        if (FORJA_ETIQUETA("homebank")) {
            for (int64_t i = 0; i < attrs.cuantos; i++) {
                if (strcmp(attrs.datos[i].clave, "v") == 0) version = attrs.datos[i].valor;
                if (strcmp(attrs.datos[i].clave, "d") == 0) fecha = attrs.datos[i].valor;
            }
        } else if (FORJA_ETIQUETA("properties")) {
            for (int64_t i = 0; i < attrs.cuantos; i++)
                forja_mapa_fijar_texto(properties, attrs.datos[i].clave,
                                       (int64_t)(intptr_t)attrs.datos[i].valor, 1);
        } else {
            ForjaArreglo *destino = NULL;
            if (FORJA_ETIQUETA("cur")) destino = cur;
            else if (FORJA_ETIQUETA("account")) destino = cuentas;
            else if (FORJA_ETIQUETA("pay")) destino = beneficiarios;
            else if (FORJA_ETIQUETA("cat")) destino = categorias;
            else if (FORJA_ETIQUETA("tag")) destino = etiquetas;
            else if (FORJA_ETIQUETA("ope")) destino = operaciones;
            else if (FORJA_ETIQUETA("archive")) destino = archivos;
            else if (FORJA_ETIQUETA("assign")) destino = asignaciones;
            if (destino) {
                ForjaMapa *item = (ForjaMapa *)forja_mapa_nuevo();
                for (int64_t i = 0; i < attrs.cuantos; i++)
                    forja_mapa_fijar_texto(item, attrs.datos[i].clave,
                                           (int64_t)(intptr_t)attrs.datos[i].valor, 1);
                forja_empujar(destino, (int64_t)(intptr_t)item);
            }
        }
#undef FORJA_ETIQUETA
        free(attrs.datos);
    }

    ForjaMapa *versiones = (ForjaMapa *)forja_mapa_nuevo();
    forja_mapa_fijar_texto(versiones, forja_dup("file"), (int64_t)(intptr_t)version, 1);
    forja_mapa_fijar_texto(versiones, forja_dup("date"), (int64_t)(intptr_t)fecha, 1);
    ForjaMapa *raiz = (ForjaMapa *)forja_mapa_nuevo();
    forja_mapa_fijar_texto(raiz, forja_dup("versiones"), (int64_t)(intptr_t)versiones, 0);
    forja_mapa_fijar_texto(raiz, forja_dup("properties"), (int64_t)(intptr_t)properties, 0);
    forja_mapa_fijar_texto(raiz, forja_dup("currencies"), (int64_t)(intptr_t)cur, 0);
    forja_mapa_fijar_texto(raiz, forja_dup("accounts"), (int64_t)(intptr_t)cuentas, 0);
    forja_mapa_fijar_texto(raiz, forja_dup("payees"), (int64_t)(intptr_t)beneficiarios, 0);
    forja_mapa_fijar_texto(raiz, forja_dup("categories"), (int64_t)(intptr_t)categorias, 0);
    forja_mapa_fijar_texto(raiz, forja_dup("tags"), (int64_t)(intptr_t)etiquetas, 0);
    forja_mapa_fijar_texto(raiz, forja_dup("operations"), (int64_t)(intptr_t)operaciones, 0);
    forja_mapa_fijar_texto(raiz, forja_dup("archives"), (int64_t)(intptr_t)archivos, 0);
    forja_mapa_fijar_texto(raiz, forja_dup("assigns"), (int64_t)(intptr_t)asignaciones, 0);
    return raiz;
}

/* Secciones de `_xhb_serializar` en el orden en que las emite la referencia.
 * El último elemento de `atributos` es NULL. */
static const struct {
    const char *campo;
    const char *etiqueta;
    const char *atributos[13];
} FORJA_XHB_SECCIONES[] = {
    {"properties", "properties",
     {"title", "car_category", "auto_smem", "auto_bmem", "curr", NULL}},
    {"currencies", "cur",
     {"key", "flags", "iso", "name", "symb", "syprf", "dchar", "gchar", "frac", "rate", "mdate",
      NULL}},
    {"accounts", "account",
     {"key", "pos", "type", "curr", "name", "number", "bankname", "initial", "minimum", "cheque1",
      "cheque2", NULL}},
    {"payees", "pay", {"key", "name", "category", "paymode", "notes", NULL}},
    {"categories", "cat", {"key", "parent", "flags", "name", NULL}},
    {"tags", "tag", {"key", "name", NULL}},
    {"assigns", "assign", {"key", "name", NULL}},
    {"archives", "archive", {"key", "name", NULL}},
    {"operations", "ope",
     {"date", "amount", "account", "dst_account", "paymode", "payee", "category", "wording", "tags",
      "flags", "status", "kmo", NULL}},
};

static void forja_xhb_valor(ForjaTextoBuf *b, int64_t casilla) {
    void *p = (void *)(intptr_t)casilla;
    switch (forja_tag_de(p)) {
        case FORJA_T_TEXTO:
            forja_buf_texto(b, (const char *)p);
            return;
        case FORJA_T_ARREGLO:
        case FORJA_T_MAPA:
            return; /* la referencia deja `""` para lo que no es escalar */
        default: {
            char numero[32];
            snprintf(numero, sizeof numero, "%lld", (long long)casilla);
            forja_buf_texto(b, numero);
        }
    }
}

/* `&`, `"`, `<` y `>` escapados, en ese orden (el `&` primero). */
static void forja_xhb_escapar(ForjaTextoBuf *b, int64_t casilla) {
    int64_t ini = (int64_t)b->largo;
    forja_xhb_valor(b, casilla);
    if (b->largo == ini) return;
    size_t n = b->largo - (size_t)ini;
    char *crudo = (char *)malloc(n + 1);
    if (!crudo) forja_error("sin memoria");
    memcpy(crudo, b->datos + ini, n);
    crudo[n] = '\0';
    b->largo = (size_t)ini;
    b->datos[b->largo] = '\0';
    char *escapado = forja_reemplazar(crudo, "&", "&amp;");
    escapado = forja_reemplazar(escapado, "\"", "&quot;");
    escapado = forja_reemplazar(escapado, "<", "&lt;");
    escapado = forja_reemplazar(escapado, ">", "&gt;");
    forja_buf_texto(b, escapado);
    free(crudo);
}

static void forja_xhb_atributo(ForjaTextoBuf *b, const char *clave, int64_t casilla) {
    forja_buf_agregar(b, " ", 1);
    forja_buf_texto(b, clave);
    forja_buf_agregar(b, "=\"", 2);
    forja_xhb_escapar(b, casilla);
    forja_buf_agregar(b, "\"", 1);
}

static void forja_xhb_escribir_atributos(ForjaTextoBuf *b, ForjaMapa *m, const char *const *orden) {
    for (int64_t i = 0; orden[i]; i++) {
        ForjaPar *p = forja_mapa_par_texto(m, orden[i]);
        if (p) forja_xhb_atributo(b, orden[i], p->valor);
    }
    /* Los pares que no están en el orden de la sección van al final. */
    for (int64_t i = 0; i < m->cap; i++) {
        if (!(m->meta[i] & PAR_META_TEXTO)) continue;
        ForjaPar *p = &m->tabla[i];
        int64_t en_orden = 0;
        for (int64_t k = 0; orden[k]; k++)
            if (strcmp(orden[k], p->clave_texto) == 0) en_orden = 1;
        if (!en_orden) forja_xhb_atributo(b, p->clave_texto, p->valor);
    }
}

void *forja_xhb_serializar(void *pdoc) {
    ForjaMapa *doc = (ForjaMapa *)pdoc;
    ForjaTextoBuf b = {NULL, 0, 0};
    forja_buf_agregar(&b, "", 0);
    forja_buf_texto(&b, "<?xml version=\"1.0\"?>\n");
    int64_t version = (int64_t)(intptr_t)forja_dup("1.3");
    int64_t fecha = (int64_t)(intptr_t)forja_dup("");
    ForjaPar *versiones = forja_mapa_par_texto(doc, "versiones");
    if (versiones && forja_tag_de((void *)(intptr_t)versiones->valor) == FORJA_T_MAPA) {
        ForjaMapa *vm = (ForjaMapa *)(intptr_t)versiones->valor;
        ForjaPar *p = forja_mapa_par_texto(vm, "file");
        if (p && forja_tag_de((void *)(intptr_t)p->valor) == FORJA_T_TEXTO) version = p->valor;
        p = forja_mapa_par_texto(vm, "date");
        if (p && forja_tag_de((void *)(intptr_t)p->valor) == FORJA_T_TEXTO) fecha = p->valor;
    }
    forja_buf_texto(&b, "<homebank v=\"");
    forja_xhb_escapar(&b, version);
    if (*(const char *)(intptr_t)fecha) {
        forja_buf_texto(&b, "\" d=\"");
        forja_xhb_escapar(&b, fecha);
    }
    forja_buf_texto(&b, "\">\n");

    for (size_t s = 0; s < sizeof FORJA_XHB_SECCIONES / sizeof FORJA_XHB_SECCIONES[0]; s++) {
        ForjaPar *sec = forja_mapa_par_texto(doc, FORJA_XHB_SECCIONES[s].campo);
        if (!sec) continue;
        void *casilla = (void *)(intptr_t)sec->valor;
        if (forja_tag_de(casilla) == FORJA_T_ARREGLO) {
            const ForjaArreglo *a = (const ForjaArreglo *)casilla;
            for (int64_t i = 0; a && i < a->len; i++) {
                void *item = (void *)(intptr_t)a->datos[i];
                if (forja_tag_de(item) != FORJA_T_MAPA) continue;
                forja_buf_agregar(&b, "<", 1);
                forja_buf_texto(&b, FORJA_XHB_SECCIONES[s].etiqueta);
                forja_xhb_escribir_atributos(&b, (ForjaMapa *)item, FORJA_XHB_SECCIONES[s].atributos);
                forja_buf_texto(&b, "/>\n");
            }
        } else if (strcmp(FORJA_XHB_SECCIONES[s].campo, "properties") == 0 &&
                   forja_tag_de(casilla) == FORJA_T_MAPA) {
            ForjaMapa *pm = (ForjaMapa *)casilla;
            if (pm->len) {
                forja_buf_texto(&b, "<properties");
                forja_xhb_escribir_atributos(&b, pm, FORJA_XHB_SECCIONES[s].atributos);
                forja_buf_texto(&b, "/>\n");
            }
        }
    }
    forja_buf_texto(&b, "</homebank>\n");
    char *r = forja_dup(b.datos ? b.datos : "");
    free(b.datos);
    return r;
}
#endif
#endif
