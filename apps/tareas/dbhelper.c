/* dbhelper.exe — puente SQLite local para la app de tareas de Forja.
 *
 * Se compila sin dependencias: carga `winsqlite3.dll` (incluida en Windows
 * 10/11) con LoadLibraryA/GetProcAddress. Lee de stdin:
 *   linea 1: operacion (init, registrar, login, listar, crear, marcar,
 *            eliminar, limpiar_hechas)
 *   resto:   argumentos, uno por linea, en Base64 (UTF-8)
 * Escribe en stdout una linea JSON: {"ok":1,...} o {"ok":0,"error":"..."}.
 * La base `tareas.db` vive junto a este ejecutable.
 */
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
#include <io.h>
#include <fcntl.h>

typedef struct sqlite3 sqlite3;
typedef struct sqlite3_stmt sqlite3_stmt;

static int (*p_open)(const char *, sqlite3 **);
static int (*p_close)(sqlite3 *);
static int (*p_prepare)(sqlite3 *, const char *, int, sqlite3_stmt **, const char **);
static int (*p_bind_text)(sqlite3_stmt *, int, const char *, int, void (*)(void *));
static int (*p_bind_int)(sqlite3_stmt *, int, int);
static int (*p_step)(sqlite3_stmt *);
static int (*p_finalize)(sqlite3_stmt *);
static const unsigned char *(*p_col_text)(sqlite3_stmt *, int);
static int (*p_col_int)(sqlite3_stmt *, int);
static const char *(*p_errmsg)(sqlite3 *);
static int64_t (*p_last_id)(sqlite3 *);
static int (*p_changes)(sqlite3 *);

typedef struct { char *d; size_t n, cap; } Buf;

static void b_init(Buf *b) { b->d = NULL; b->n = b->cap = 0; }
static void b_res(Buf *b, size_t extra) {
    if (b->n + extra + 1 > b->cap) {
        size_t c = b->cap ? b->cap * 2 : 256;
        while (c < b->n + extra + 1) c *= 2;
        b->d = (char *)realloc(b->d, c);
        b->cap = c;
    }
}
static void b_addn(Buf *b, const char *s, size_t n) {
    b_res(b, n);
    memcpy(b->d + b->n, s, n);
    b->n += n;
    b->d[b->n] = '\0';
}
static void b_add(Buf *b, const char *s) { b_addn(b, s, strlen(s)); }
static void b_addf(Buf *b, const char *fmt, long long v) {
    char t[64];
    snprintf(t, sizeof t, fmt, v);
    b_add(b, t);
}
/* Escapa una cadena como literal JSON (UTF-8 pasa tal cual). */
static void b_json(Buf *b, const char *s) {
    b_add(b, "\"");
    for (const unsigned char *p = (const unsigned char *)s; *p; p++) {
        if (*p == '"') b_add(b, "\\\"");
        else if (*p == '\\') b_add(b, "\\\\");
        else if (*p == '\n') b_add(b, "\\n");
        else if (*p == '\r') b_add(b, "\\r");
        else if (*p == '\t') b_add(b, "\\t");
        else if (*p < 0x20) {
            char t[8];
            snprintf(t, sizeof t, "\\u%04x", *p);
            b_add(b, t);
        } else {
            char c = (char)*p;
            b_addn(b, &c, 1);
        }
    }
    b_add(b, "\"");
}

static const char B64[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
static char *b64_decodir(const char *s, size_t n) {
    char *out = (char *)malloc(n + 4);
    size_t o = 0;
    unsigned val = 0;
    int bits = 0;
    for (size_t i = 0; i < n; i++) {
        unsigned char c = (unsigned char)s[i];
        if (c == '=' || c == '\r' || c == '\n' || c == ' ') continue;
        const char *q = strchr(B64, (int)c);
        if (!q) continue;
        val = (val << 6) | (unsigned)(q - B64);
        bits += 6;
        if (bits >= 8) {
            bits -= 8;
            out[o++] = (char)((val >> bits) & 0xFF);
        }
    }
    out[o] = '\0';
    return out;
}

static sqlite3 *db = NULL;

static void error_json(const char *msg) {
    Buf b; b_init(&b);
    b_add(&b, "{\"ok\":0,\"error\":");
    b_json(&b, msg ? msg : "error");
    b_add(&b, "}");
    fwrite(b.d, 1, b.n, stdout);
    fflush(stdout);
    free(b.d);
}

static void ok_json(Buf *b) {
    /* b ya trae contenido desde "{..."; sólo cerrar y emitir */
    fwrite(b->d, 1, b->n, stdout);
    fflush(stdout);
}

static int free_ok(Buf *b) { free(b->d); return 0; }

static int ejecutar(const char *op, char **args, int nargs) {
    Buf b; b_init(&b);
    if (!db) { error_json("no se pudo abrir tareas.db"); return 0; }
    if (strcmp(op, "init") == 0) {
        const char *sqls[] = {
            "CREATE TABLE IF NOT EXISTS usuarios ("
            " id INTEGER PRIMARY KEY AUTOINCREMENT,"
            " nombre TEXT NOT NULL,"
            " email TEXT NOT NULL UNIQUE COLLATE NOCASE,"
            " clave_hash TEXT NOT NULL)",
            "CREATE TABLE IF NOT EXISTS tareas ("
            " id INTEGER PRIMARY KEY AUTOINCREMENT,"
            " usuario_id INTEGER NOT NULL REFERENCES usuarios(id) ON DELETE CASCADE,"
            " titulo TEXT NOT NULL,"
            " detalle TEXT NOT NULL DEFAULT '',"
            " prioridad INTEGER NOT NULL DEFAULT 1,"
            " hecha INTEGER NOT NULL DEFAULT 0)",
            "CREATE INDEX IF NOT EXISTS idx_tareas_usuario ON tareas(usuario_id, hecha)",
            NULL
        };
        for (int i = 0; sqls[i]; i++) {
            sqlite3_stmt *st = NULL;
            if (p_prepare(db, sqls[i], -1, &st, NULL) != 0 || !st) {
                error_json(p_errmsg(db)); return 0;
            }
            int rc = p_step(st);
            p_finalize(st);
            if (rc != 101) { error_json(p_errmsg(db)); return 0; }
        }
        b_add(&b, "{\"ok\":1}");
        ok_json(&b); return free_ok(&b);
    }
    if (strcmp(op, "registrar") == 0) {
        if (nargs < 3) { error_json("faltan argumentos"); return 0; }
        if (!args[0][0] || !args[1][0] || !args[2][0]) { error_json("Completá todos los campos"); return 0; }
        sqlite3_stmt *st = NULL;
        if (p_prepare(db, "INSERT INTO usuarios(nombre,email,clave_hash) VALUES(?1,?2,?3)", -1, &st, NULL) != 0) {
            error_json(p_errmsg(db)); return 0;
        }
        p_bind_text(st, 1, args[0], -1, NULL);
        p_bind_text(st, 2, args[1], -1, NULL);
        p_bind_text(st, 3, args[2], -1, NULL);
        int rc = p_step(st);
        p_finalize(st);
        if (rc != 101) {
            const char *e = p_errmsg(db);
            if (strstr(e, "UNIQUE") || strstr(e, "usuarios.email")) e = "Ese correo ya está registrado";
            error_json(e); return 0;
        }
        long long id = (long long)p_last_id(db);
        b_add(&b, "{\"ok\":1,\"id\":");
        b_addf(&b, "%lld", id);
        b_add(&b, ",\"nombre\":");
        b_json(&b, args[0]);
        b_add(&b, "}");
        ok_json(&b); return free_ok(&b);
    }
    if (strcmp(op, "login") == 0) {
        if (nargs < 2) { error_json("faltan argumentos"); return 0; }
        sqlite3_stmt *st = NULL;
        if (p_prepare(db, "SELECT id,nombre FROM usuarios WHERE email = ?1 COLLATE NOCASE AND clave_hash = ?2", -1, &st, NULL) != 0) {
            error_json(p_errmsg(db)); return 0;
        }
        p_bind_text(st, 1, args[0], -1, NULL);
        p_bind_text(st, 2, args[1], -1, NULL);
        int rc = p_step(st);
        if (rc == 100) {
            long long id = (long long)p_col_int(st, 0);
            const char *nombre = (const char *)p_col_text(st, 1);
            b_add(&b, "{\"ok\":1,\"id\":");
            b_addf(&b, "%lld", id);
            b_add(&b, ",\"nombre\":");
            b_json(&b, nombre ? nombre : "");
            b_add(&b, "}");
            p_finalize(st);
            ok_json(&b); return free_ok(&b);
        }
        p_finalize(st);
        error_json("Correo o contraseña incorrectos"); return 0;
    }
    if (strcmp(op, "listar") == 0) {
        if (nargs < 1) { error_json("faltan argumentos"); return 0; }
        sqlite3_stmt *st = NULL;
        if (p_prepare(db,
            "SELECT id,titulo,detalle,prioridad,hecha FROM tareas WHERE usuario_id=?1"
            " ORDER BY hecha ASC, prioridad ASC, id DESC", -1, &st, NULL) != 0) {
            error_json(p_errmsg(db)); return 0;
        }
        p_bind_int(st, 1, atoi(args[0]));
        b_add(&b, "{\"ok\":1,\"tareas\":[");
        int primera = 1;
        while (p_step(st) == 100) {
            long long id = (long long)p_col_int(st, 0);
            const char *titulo = (const char *)p_col_text(st, 1);
            const char *detalle = (const char *)p_col_text(st, 2);
            long long prio = (long long)p_col_int(st, 3);
            long long hecha = (long long)p_col_int(st, 4);
            if (!primera) b_add(&b, ",");
            primera = 0;
            b_add(&b, "{\"id\":");
            b_addf(&b, "%lld", id);
            b_add(&b, ",\"titulo\":");
            b_json(&b, titulo ? titulo : "");
            b_add(&b, ",\"detalle\":");
            b_json(&b, detalle ? detalle : "");
            b_add(&b, ",\"prioridad\":");
            b_addf(&b, "%lld", prio);
            b_add(&b, ",\"hecha\":");
            b_addf(&b, "%lld", hecha);
            b_add(&b, "}");
        }
        p_finalize(st);
        b_add(&b, "]}");
        ok_json(&b); return free_ok(&b);
    }
    if (strcmp(op, "crear") == 0) {
        if (nargs < 4) { error_json("faltan argumentos"); return 0; }
        if (!args[1][0]) { error_json("El título no puede estar vacío"); return 0; }
        sqlite3_stmt *st = NULL;
        if (p_prepare(db, "INSERT INTO tareas(usuario_id,titulo,detalle,prioridad) VALUES(?1,?2,?3,?4)", -1, &st, NULL) != 0) {
            error_json(p_errmsg(db)); return 0;
        }
        p_bind_int(st, 1, atoi(args[0]));
        p_bind_text(st, 2, args[1], -1, NULL);
        p_bind_text(st, 3, args[2], -1, NULL);
        p_bind_int(st, 4, atoi(args[3]));
        int rc = p_step(st);
        p_finalize(st);
        if (rc != 101) { error_json(p_errmsg(db)); return 0; }
        long long id = (long long)p_last_id(db);
        b_add(&b, "{\"ok\":1,\"id\":");
        b_addf(&b, "%lld", id);
        b_add(&b, "}");
        ok_json(&b); return free_ok(&b);
    }
    if (strcmp(op, "marcar") == 0) {
        if (nargs < 3) { error_json("faltan argumentos"); return 0; }
        sqlite3_stmt *st = NULL;
        if (p_prepare(db, "UPDATE tareas SET hecha=?1 WHERE id=?2 AND usuario_id=?3", -1, &st, NULL) != 0) {
            error_json(p_errmsg(db)); return 0;
        }
        p_bind_int(st, 1, atoi(args[2]));
        p_bind_int(st, 2, atoi(args[0]));
        p_bind_int(st, 3, atoi(args[1]));
        int rc = p_step(st);
        p_finalize(st);
        if (rc != 101) { error_json(p_errmsg(db)); return 0; }
        b_add(&b, "{\"ok\":1}");
        ok_json(&b); return free_ok(&b);
    }
    if (strcmp(op, "eliminar") == 0) {
        if (nargs < 2) { error_json("faltan argumentos"); return 0; }
        sqlite3_stmt *st = NULL;
        if (p_prepare(db, "DELETE FROM tareas WHERE id=?1 AND usuario_id=?2", -1, &st, NULL) != 0) {
            error_json(p_errmsg(db)); return 0;
        }
        p_bind_int(st, 1, atoi(args[0]));
        p_bind_int(st, 2, atoi(args[1]));
        int rc = p_step(st);
        p_finalize(st);
        if (rc != 101) { error_json(p_errmsg(db)); return 0; }
        b_add(&b, "{\"ok\":1}");
        ok_json(&b); return free_ok(&b);
    }
    if (strcmp(op, "limpiar_hechas") == 0) {
        if (nargs < 1) { error_json("faltan argumentos"); return 0; }
        sqlite3_stmt *st = NULL;
        if (p_prepare(db, "DELETE FROM tareas WHERE usuario_id=?1 AND hecha=1", -1, &st, NULL) != 0) {
            error_json(p_errmsg(db)); return 0;
        }
        p_bind_int(st, 1, atoi(args[0]));
        int rc = p_step(st);
        p_finalize(st);
        if (rc != 101) { error_json(p_errmsg(db)); return 0; }
        long long n = (long long)p_changes(db);
        b_add(&b, "{\"ok\":1,\"eliminadas\":");
        b_addf(&b, "%lld", n);
        b_add(&b, "}");
        ok_json(&b); return free_ok(&b);
    }
    error_json("operacion desconocida");
    return 0;
}

int main(int argc, char **argv) {
    _setmode(_fileno(stdout), _O_BINARY);
    HMODULE dll = LoadLibraryA("winsqlite3.dll");
    if (!dll) { error_json("no se encontro winsqlite3.dll"); return 0; }
    p_open = (int (*)(const char *, sqlite3 **))GetProcAddress(dll, "sqlite3_open");
    p_close = (int (*)(sqlite3 *))GetProcAddress(dll, "sqlite3_close");
    p_prepare = (int (*)(sqlite3 *, const char *, int, sqlite3_stmt **, const char **))GetProcAddress(dll, "sqlite3_prepare_v2");
    p_bind_text = (int (*)(sqlite3_stmt *, int, const char *, int, void (*)(void *)))GetProcAddress(dll, "sqlite3_bind_text");
    p_bind_int = (int (*)(sqlite3_stmt *, int, int))GetProcAddress(dll, "sqlite3_bind_int");
    p_step = (int (*)(sqlite3_stmt *))GetProcAddress(dll, "sqlite3_step");
    p_finalize = (int (*)(sqlite3_stmt *))GetProcAddress(dll, "sqlite3_finalize");
    p_col_text = (const unsigned char *(*)(sqlite3_stmt *, int))GetProcAddress(dll, "sqlite3_column_text");
    p_col_int = (int (*)(sqlite3_stmt *, int))GetProcAddress(dll, "sqlite3_column_int");
    p_errmsg = (const char *(*)(sqlite3 *))GetProcAddress(dll, "sqlite3_errmsg");
    p_last_id = (int64_t (*)(sqlite3 *))GetProcAddress(dll, "sqlite3_last_insert_rowid");
    p_changes = (int (*)(sqlite3 *))GetProcAddress(dll, "sqlite3_changes");
    if (!p_open || !p_close || !p_prepare || !p_bind_text || !p_bind_int || !p_step
        || !p_finalize || !p_col_text || !p_col_int || !p_errmsg || !p_last_id || !p_changes) {
        error_json("winsqlite3.dll no exporta la API esperada");
        return 0;
    }
    char exe[MAX_PATH];
    DWORD n = GetModuleFileNameA(NULL, exe, MAX_PATH);
    if (n == 0 || n >= MAX_PATH) { error_json("no se pudo ubicar el ejecutable"); return 0; }
    char *barra = strrchr(exe, '\\');
    if (barra) *barra = '\0';
    char dbpath[MAX_PATH + 32];
    const char *envdb = getenv("TAREAS_DB");
    if (envdb && envdb[0]) snprintf(dbpath, sizeof dbpath, "%s", envdb);
    else snprintf(dbpath, sizeof dbpath, "%s\\tareas.db", exe);
    if (p_open(dbpath, &db) != 0) { error_json(p_errmsg(db)); return 0; }
    sqlite3_stmt *fk = NULL;
    if (p_prepare(db, "PRAGMA foreign_keys=ON", -1, &fk, NULL) == 0 && fk) {
        p_step(fk); p_finalize(fk);
    }
    if (argc < 2 || !argv[1][0]) { error_json("sin operacion"); return 0; }
    const char *op = argv[1];
    char *args[8] = {0};
    int nargs = 0;
    for (int i = 2; i < argc && nargs < 8; i++) {
        args[nargs++] = b64_decodir(argv[i], strlen(argv[i]));
    }
    ejecutar(op, args, nargs);
    for (int i = 0; i < nargs; i++) free(args[i]);
    p_close(db);
    return 0;
}
