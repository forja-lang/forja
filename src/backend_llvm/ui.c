/* ── UI inmediata nativa (`std/ui`) ────────────────────────────────────── *
 *
 * Modelo inmediato estilo egui: cada cuadro el programa describe los widgets
 * en orden y el runtime los dibuja con el estado del cuadro anterior (hover,
 * foco, arrastre). Sin árbol retenido y sin bindings: el widget es una llamada.
 *
 * Dibujo: rasterizador propio sobre los bits del DIB de 32 bits (doble
 * buffer), con cobertura fraccional (antialiasing por campo de distancia) para
 * rectángulos redondeados, círculos, anillos y líneas. No se crea pluma ni
 * pincel por widget (antes eran ~2 ms por cuadro y el `RoundRect` de GDI salía
 * escalonado). Sólo el texto usa GDI, con fuentes cacheadas por tamaño y peso.
 * Ventanas nativas: Win32/GDI en Windows, X11 en Linux, Cocoa en macOS y
 * `ANativeWindow` en Android (el pegamento de la NativeActivity vive en
 * `library/gui-rt/c/ui_runtime.c`). También corre sin ventana con
 * `FORJA_UI_HEADLESS=1`: la lógica, el layout y el cronómetro funcionan igual.
 *
 * Layout: columna con borde derecho (`_ui_limitar_ancho`, `_ui_centrar`),
 * filas naturales (`fila`), filas de N celdas iguales (`fila_celdas`) y filas
 * responsivas que envuelven solas (`fila_responsiva(min)`).
 *
 * Personalización: un estilo es un paquete de colores + medidas (radio,
 * padding, espacio, tamaño de texto). `_ui_empujar_estilo` / `_ui_quitar_estilo`
 * apilan estilos por región; `_ui_color` y `_ui_medida` cambian el estilo
 * actual, así cualquier widget se re-estiliza sin tocar el runtime.
 *
 * Latencia: cada `_ui_fin_cuadro` mide con QPC (Windows) o
 * `clock_gettime(CLOCK_MONOTONIC)` cuántos ms costó el cuadro completo
 * (widgets + dibujo + presentación) y lo expone con `_ui_latencia_ms`,
 * `_ui_latencia_promedio_ms` y `_ui_frames`.
 */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define FORJA_UI_MAX_ESTILOS 16
#define FORJA_UI_MAX_CAMPOS 48
#define FORJA_UI_MAX_TEXTO 512
#define FORJA_UI_MAX_PILAS 16
#define FORJA_UI_MAX_TECLAS 32
#define FORJA_UI_MAX_FUENTES 32
#ifndef FW_NORMAL
#define FW_NORMAL 400
#endif
#ifndef FW_SEMIBOLD
#define FW_SEMIBOLD 600
#endif
#define FORJA_UI_MAX_IMAGENES 64

static void forja_ui_presentar_rect(int x0, int y0, int x1, int y1);
#ifdef __ANDROID__
/* Lo define el runtime Android (library/gui-rt/c/ui_runtime.c): copia el
 * cuadro completo al ANativeWindow una vez por frame. */
static void forja_android_presentar_impl(int x0, int y0, int x1, int y1);
#endif


typedef struct {
    char ruta[260];
    int ancho, alto;
    uint32_t *px;          /* BGRA opaco (como el DIB) */
} ForjaUiImagen;

typedef struct {
    int r, g, b;
} ForjaUiColor;

/* Ranuras de color (las mismas que `std/ui.fa`). */
enum {
    FORJA_UI_FONDO = 0,
    FORJA_UI_PANEL = 1,
    FORJA_UI_TEXTO = 2,
    FORJA_UI_TEXTO_SUAVE = 3,
    FORJA_UI_ACENTO = 4,
    FORJA_UI_ACENTO_HOVER = 5,
    FORJA_UI_ACENTO_ACTIVO = 6,
    FORJA_UI_BORDE = 7,
    FORJA_UI_CAMPO = 8
};

/* Ranuras de medida. */
enum {
    FORJA_UI_RADIO = 0,
    FORJA_UI_PADDING = 1,
    FORJA_UI_ESPACIO = 2,
    FORJA_UI_TAM_TEXTO = 3
};

typedef struct {
    ForjaUiColor fondo, panel, texto, texto_suave;
    ForjaUiColor acento, acento_hover, acento_activo, borde, campo;
    int64_t radio, padding, espacio, tam_texto;
} ForjaUiEstilo;

typedef struct {
    int64_t id;
    /* Etiqueta del campo: el id es la posición del widget en el cuadro, así que
     * sin la etiqueta dos campos de pestañas distintas en la misma posición
     * compartirían el texto editado. */
    char etiqueta[64];
    char texto[FORJA_UI_MAX_TEXTO];
} ForjaUiCampo;

typedef enum { OP_LLENAR, OP_REDONDO, OP_BORDE, OP_LINEA, OP_ANILLO, OP_TEXTO, OP_IMAGEN } ForjaUiTipoOp;

typedef struct {
    int32_t tipo;
    int32_t alineacion;
    int32_t peso;
    int32_t txt_off;
    int32_t txt_len;
    int64_t tam;
    int32_t cx0, cy0, cx1, cy1; /* recorte (scroll) en píxeles */
    double x, y, w, h;
    double r, grosor;
    double x2, y2;
    double desde, hasta;
    double ancho;          /* ancho real del texto (medido con el atlas) */
    ForjaUiColor c;
} ForjaUiOp;

typedef struct {
    ForjaUiOp *ops;
    int n, cap;
    char *pool;
    int pool_usado, pool_cap;
} ForjaUiLista;

typedef struct {
    int x0, y0, x1, y1;
} ForjaUiRect;

typedef struct {
    int64_t tam;
    int peso;
    void *h;               /* HFONT */
    int alto;
    int cell_w, cell_h;
    int cols, filas;
    int atlas_w, atlas_h;
    int usado;
    unsigned char *mapa;   /* alfa 8 bits: atlas_w x atlas_h */
    int cp_cell[1024];
    int cp_adv[1024];
    unsigned char cp_caja[1024][4]; /* caja de tinta dentro de la celda */
} ForjaUiFuente;

typedef struct {
    int activa;
    int con_ventana;
    int cerrada;
    int headless;
    int64_t ancho, alto;
    double escala_x, escala_y; /* lógico -> píxel (1 escritorio, densidad Android) */
    int64_t ancho_px, alto_px; /* framebuffer real en píxeles */
    /* dibujo */
    void *dc;        /* HDC */
    void *bmp;       /* HBITMAP */
    void *bmp_previo;
    void *datos;     /* bits del DIB */
    void *ast_dc;    /* HDC/DIB de raspado para glifos nuevos */
    void *ast_bmp;
    void *ast_bits;
    int ast_w, ast_h;
    ForjaUiImagen imagenes[FORJA_UI_MAX_IMAGENES];
    int imagenes_n;
    ForjaUiLista lista;   /* operaciones de este cuadro */
    ForjaUiLista prev;    /* las del cuadro anterior (referencia para diffs) */
    int prev_valido;
    int sin_cache;   /* FORJA_UI_SIN_CACHE=1: repintar todo siempre (bench) */
    int clip_x0, clip_y0, clip_x1, clip_y1;
    void *ventana;   /* HWND */
    ForjaUiFuente fuentes[FORJA_UI_MAX_FUENTES];
    int fuentes_n;
    /* puntero y teclado */
    double mx, my;
    int pulsado;
    int recien_pulsado;
    int recien_soltado;
    int cursor_texto;      /* hay un campo de texto bajo el raton */
    int cursor_texto_prev;
    double caret_ms;       /* ultima actividad de teclado/foco (fase del caret) */
    int teclas[FORJA_UI_MAX_TECLAS];
    int teclas_n;
    /* layout */
    double lx, ly, borde_der;
    double fila_x, fila_y, fila_alto;
    int en_fila;
    int64_t fila_columnas;   /* 0 = natural; >0 = N celdas iguales */
    double fila_min;         /* >0 = fila responsiva: ancho mínimo por celda */
    double celda_w;
    double pila_x[FORJA_UI_MAX_PILAS], pila_y[FORJA_UI_MAX_PILAS];
    double pila_h[FORJA_UI_MAX_PILAS], pila_der[FORJA_UI_MAX_PILAS];
    int pila_cols[FORJA_UI_MAX_PILAS];
    double pila_min[FORJA_UI_MAX_PILAS];
    int pila_en_fila[FORJA_UI_MAX_PILAS];
    double pila_fx[FORJA_UI_MAX_PILAS], pila_fy[FORJA_UI_MAX_PILAS];
    double pila_fa[FORJA_UI_MAX_PILAS];
    int pila_idx[FORJA_UI_MAX_PILAS];
    int pila_n;
    int img_xa[8192];
    int img_tx[8192];
    /* recorte de layout (contenedor desplazable) y estado de scroll */
    int clip_layout_activo;
    int clip_layout_x0, clip_layout_y0, clip_layout_x1, clip_layout_y1;
    int64_t scroll_id_prev;
    double scroll_offset;
    double scroll_content_h;
    double scroll_view_x0, scroll_view_y0, scroll_view_x1, scroll_view_y1;
    double scroll_press_y, scroll_press_offset;
    int scroll_candidato, scroll_arrastrando;
    int scroll_n;
    double scroll_stack_ly[4], scroll_stack_offset[4], scroll_stack_view_y1[4];
    int scroll_stack_clip_activo[4];
    int scroll_stack_clip_x0[4], scroll_stack_clip_y0[4];
    int scroll_stack_clip_x1[4], scroll_stack_clip_y1[4];
    int64_t id_siguiente;
    int64_t activo_widget;
    int64_t foco_widget;
    int64_t arrastre_widget;
    ForjaUiCampo campos[FORJA_UI_MAX_CAMPOS];
    int campos_n;
    /* desplegable (`_ui_selector`): se dibuja al final del cuadro, encima del
       resto, y el clic se resuelve en el cuadro siguiente. */
    int64_t selector_abierto;
    double selector_x, selector_y, selector_alto, selector_w;
    int64_t selector_item_h;
    void *selector_opciones;
    int64_t selector_n;
    int64_t selector_pendiente_id;
    int64_t selector_pendiente_indice;
    /* Alto de cada tarjeta medido en el cuadro anterior (auto-alto). */
    double tarjetas_h[FORJA_UI_MAX_PILAS];
    int tarjetas_n;
    int tarjeta_contador;
    ForjaUiEstilo estilos[FORJA_UI_MAX_ESTILOS];
    int estilos_n;
    /* tiempos */
    int64_t frames;
    double ultimo_ms;
    double total_ms;
    double inicio_ms;
    int64_t frames_limite;
} ForjaUi;

static ForjaUi forja_ui;

static double forja_ui_ahora_ms(void) {
#ifdef _WIN32
    LARGE_INTEGER f, t;
    QueryPerformanceFrequency(&f);
    QueryPerformanceCounter(&t);
    return (double)t.QuadPart * 1000.0 / (double)f.QuadPart;
#else
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (double)ts.tv_sec * 1000.0 + (double)ts.tv_nsec / 1000000.0;
#endif
}

static ForjaUiEstilo *forja_ui_estilo(void) {
    return &forja_ui.estilos[forja_ui.estilos_n - 1];
}

static void forja_ui_estilo_base(ForjaUiEstilo *e) {
    e->fondo = (ForjaUiColor){14, 15, 19};
    e->panel = (ForjaUiColor){23, 25, 31};
    e->texto = (ForjaUiColor){236, 238, 243};
    e->texto_suave = (ForjaUiColor){148, 154, 168};
    e->acento = (ForjaUiColor){99, 102, 241};
    e->acento_hover = (ForjaUiColor){129, 132, 250};
    e->acento_activo = (ForjaUiColor){79, 82, 200};
    e->borde = (ForjaUiColor){48, 52, 62};
    e->campo = (ForjaUiColor){17, 19, 24};
    e->radio = 8;
    e->padding = 12;
    e->espacio = 10;
    e->tam_texto = 14;
}

static ForjaUiColor *forja_ui_ranura(int64_t ranura) {
    ForjaUiEstilo *e = forja_ui_estilo();
    switch (ranura) {
        case FORJA_UI_FONDO: return &e->fondo;
        case FORJA_UI_PANEL: return &e->panel;
        case FORJA_UI_TEXTO: return &e->texto;
        case FORJA_UI_TEXTO_SUAVE: return &e->texto_suave;
        case FORJA_UI_ACENTO: return &e->acento;
        case FORJA_UI_ACENTO_HOVER: return &e->acento_hover;
        case FORJA_UI_ACENTO_ACTIVO: return &e->acento_activo;
        case FORJA_UI_BORDE: return &e->borde;
        case FORJA_UI_CAMPO: return &e->campo;
        default: return NULL;
    }
}

static ForjaUiColor forja_ui_mezcla(ForjaUiColor a, ForjaUiColor b, double t) {
    ForjaUiColor r;
    r.r = (int)(a.r * t + b.r * (1.0 - t) + 0.5);
    r.g = (int)(a.g * t + b.g * (1.0 - t) + 0.5);
    r.b = (int)(a.b * t + b.b * (1.0 - t) + 0.5);
    return r;
}

/* ── dibujo: lista de operaciones, rasterizador AA y texto con atlas ───── *
 *
 * Los widgets no dibujan: registran una operación (rect relleno, redondeado,
 * borde, línea, anillo o texto) en la lista del cuadro. Al cerrarlo se compara
 * la lista con la del cuadro anterior y sólo se rasterizan (y se copian a la
 * ventana) los rectángulos donde cambió algo; un cuadro sin cambios no toca
 * ni un píxel.
 *
 * El texto no usa GDI en el cuadro: cada fuente (tamaño, peso) tiene un atlas
 * de alfa 8 bits creado una vez (ASCII se vuelca de una pasada; el resto de
 * codepoints UTF-8 se añaden bajo demanda) y se compone con mezcla entera
 * sobre los bits del DIB.
 *
 * Rasterizado: los rects con coordenadas enteras llenan por spans con stores
 * de 64 bits; el antialiasing (SDF) sólo se evalúa en las bandas de borde y
 * las esquinas. Las coordenadas fraccionarias caen al camino SDF genérico.
 */

static uint32_t *forja_ui_bits(void) { return (uint32_t *)forja_ui.datos; }

static uint32_t forja_ui_color32(ForjaUiColor c) {
    return ((uint32_t)c.r << 16) | ((uint32_t)c.g << 8) | (uint32_t)c.b | 0xFF000000u;
}

/* Mezcla `s` sobre `d` con alfa 0..255 (canales B,G,R en 32 bits). */
static inline uint32_t forja_ui_mezclar32(uint32_t d, uint32_t s, unsigned a) {
    if (a >= 255u) return s;
    unsigned ia = 256u - a;
    uint32_t rb = ((d & 0x00FF00FFu) * ia + (s & 0x00FF00FFu) * a) >> 8;
    uint32_t g = ((d & 0x0000FF00u) * ia + (s & 0x0000FF00u) * a) >> 8;
    return (rb & 0x00FF00FFu) | (g & 0x0000FF00u) | 0xFF000000u;
}

static void forja_ui_span(int x0, int x1, int py, uint32_t s) {
    if (py < forja_ui.clip_y0 || py >= forja_ui.clip_y1) return;
    if (x0 < forja_ui.clip_x0) x0 = forja_ui.clip_x0;
    if (x1 > forja_ui.clip_x1) x1 = forja_ui.clip_x1;
    if (x0 >= x1) return;
    uint32_t *p = forja_ui_bits() + (size_t)py * (size_t)forja_ui.ancho_px + x0;
    int n = x1 - x0;
    if (n >= 8) {
        if ((uintptr_t)p & 4u) { *p++ = s; n--; }
        uint64_t s2 = ((uint64_t)s << 32) | (uint64_t)s;
        uint64_t *q = (uint64_t *)p;
        int m = n >> 1;
        while (m >= 4) { q[0] = s2; q[1] = s2; q[2] = s2; q[3] = s2; q += 4; m -= 4; }
        while (m-- > 0) *q++ = s2;
        p = (uint32_t *)q;
        n &= 1;
    }
    while (n-- > 0) *p++ = s;
}

static void forja_ui_px(int px, int py, uint32_t s, double a) {
    if (px < forja_ui.clip_x0 || px >= forja_ui.clip_x1
        || py < forja_ui.clip_y0 || py >= forja_ui.clip_y1) return;
    if (a <= 0.0) return;
    uint32_t *p = forja_ui_bits() + (size_t)py * (size_t)forja_ui.ancho_px + px;
    if (a >= 0.999) { *p = s; return; }
    unsigned ia = (unsigned)(a * 256.0 + 0.5);
    if (ia == 0) return;
    *p = forja_ui_mezclar32(*p, s, ia > 255u ? 255u : ia);
}

/* Distancia con signo a un rect redondeado (negativa adentro); sqrt sólo en
 * las 4 esquinas. */
static double forja_ui_sdf_rect(double px, double py, double cx, double cy,
                                double hw, double hh, double r) {
    double qx = fabs(px - cx) - (hw - r);
    double qy = fabs(py - cy) - (hh - r);
    if (qx > 0.0 && qy > 0.0) return sqrt(qx * qx + qy * qy) - r;
    double m = qx > qy ? qx : qy;
    return m - r;
}

static void forja_ui_forma_sdf(double x, double y, double w, double h, double r,
                               ForjaUiColor c, double grosor) {
    if (!forja_ui.datos || w <= 0.0 || h <= 0.0) return;
    if (r > w / 2.0) r = w / 2.0;
    if (r > h / 2.0) r = h / 2.0;
    if (r < 0.0) r = 0.0;
    uint32_t s = forja_ui_color32(c);
    int x0 = (int)floor(x) - 1, x1 = (int)ceil(x + w) + 1;
    int y0 = (int)floor(y) - 1, y1 = (int)ceil(y + h) + 1;
    if (x0 < forja_ui.clip_x0) x0 = forja_ui.clip_x0;
    if (y0 < forja_ui.clip_y0) y0 = forja_ui.clip_y0;
    if (x1 > forja_ui.clip_x1) x1 = forja_ui.clip_x1;
    if (y1 > forja_ui.clip_y1) y1 = forja_ui.clip_y1;
    double cx = x + w / 2.0, cy = y + h / 2.0, hw = w / 2.0, hh = h / 2.0;
    for (int py = y0; py < y1; py++) {
        double fy = (double)py + 0.5;
        for (int px = x0; px < x1; px++) {
            double d = forja_ui_sdf_rect((double)px + 0.5, fy, cx, cy, hw, hh, r);
            double cov = 0.5 - d;
            if (cov <= 0.0) continue;
            if (cov > 1.0) cov = 1.0;
            if (grosor > 0.0) {
                double ad = 0.5 - (d + grosor);
                if (ad > 0.0) cov -= ad > 1.0 ? 1.0 : ad;
                if (cov <= 0.0) continue;
            }
            forja_ui_px(px, py, s, cov);
        }
    }
}

static void forja_ui_rect_lleno(double x, double y, double w, double h, ForjaUiColor c) {
    if (!forja_ui.datos || w <= 0.0 || h <= 0.0) return;
    if (x == floor(x) && y == floor(y) && w == floor(w) && h == floor(h)) {
        int ix = (int)x, iy = (int)y, ix1 = ix + (int)w, iy1 = iy + (int)h;
        if (ix < forja_ui.clip_x0) ix = forja_ui.clip_x0;
        if (ix1 > forja_ui.clip_x1) ix1 = forja_ui.clip_x1;
        if (iy < forja_ui.clip_y0) iy = forja_ui.clip_y0;
        if (iy1 > forja_ui.clip_y1) iy1 = forja_ui.clip_y1;
        if (ix >= ix1 || iy >= iy1) return;
        uint32_t s = forja_ui_color32(c);
        for (int py = iy; py < iy1; py++) forja_ui_span(ix, ix1, py, s);
        return;
    }
    forja_ui_forma_sdf(x, y, w, h, 0.0, c, 0.0);
}

static void forja_ui_redondo_r(double x, double y, double w, double h, double r, ForjaUiColor c) {
    if (r <= 0.01) { forja_ui_rect_lleno(x, y, w, h, c); return; }
    if (!forja_ui.datos || w <= 0.0 || h <= 0.0) return;
    if (x != floor(x) || y != floor(y) || w != floor(w) || h != floor(h) || r != floor(r)) {
        forja_ui_forma_sdf(x, y, w, h, r, c, 0.0);
        return;
    }
    int ix = (int)x, iy = (int)y, iw = (int)w, ih = (int)h, ir = (int)r;
    if (ir > iw / 2) ir = iw / 2;
    if (ir > ih / 2) ir = ih / 2;
    uint32_t s = forja_ui_color32(c);
    double cx = x + w / 2.0, cy = y + h / 2.0, hw = w / 2.0, hh = h / 2.0;
    int py0 = iy > forja_ui.clip_y0 ? iy : forja_ui.clip_y0;
    int py1 = iy + ih < forja_ui.clip_y1 ? iy + ih : forja_ui.clip_y1;
    for (int py = py0; py < py1; py++) {
        double fy = (double)py + 0.5;
        double dy = fabs(fy - cy);
        if (dy <= hh - ir) {
            forja_ui_span(ix, ix + iw, py, s);
            continue;
        }
        if (iw > 2 * ir) forja_ui_span(ix + ir, ix + iw - ir, py, s);
        int b0 = ix < forja_ui.clip_x0 ? forja_ui.clip_x0 : ix;
        int b1 = ix + ir > forja_ui.clip_x1 ? forja_ui.clip_x1 : ix + ir;
        for (int px = b0; px < b1; px++) {
            double d = forja_ui_sdf_rect((double)px + 0.5, fy, cx, cy, hw, hh, (double)ir);
            forja_ui_px(px, py, s, 0.5 - d);
        }
        b0 = ix + iw - ir > forja_ui.clip_x0 ? ix + iw - ir : forja_ui.clip_x0;
        b1 = ix + iw < forja_ui.clip_x1 ? ix + iw : forja_ui.clip_x1;
        for (int px = b0; px < b1; px++) {
            double d = forja_ui_sdf_rect((double)px + 0.5, fy, cx, cy, hw, hh, (double)ir);
            forja_ui_px(px, py, s, 0.5 - d);
        }
    }
}

static void forja_ui_borde_px(int px, int py, double cx, double cy, double hw,
                              double hh, double r, uint32_t s) {
    double d = forja_ui_sdf_rect((double)px + 0.5, (double)py + 0.5, cx, cy, hw, hh, r);
    double cov = 0.5 - d;
    if (cov <= 0.0) return;
    if (cov > 1.0) cov = 1.0;
    double ad = 0.5 - (d + 1.0);
    if (ad > 0.0) { cov -= ad > 1.0 ? 1.0 : ad; if (cov <= 0.0) return; }
    forja_ui_px(px, py, s, cov);
}

static void forja_ui_borde_r(double x, double y, double w, double h, double r, ForjaUiColor c, double grosor) {
    if (!forja_ui.datos || w <= 0.0 || h <= 0.0) return;
    if (grosor <= 0.0) grosor = 1.0;
    int entero = grosor == 1.0 && x == floor(x) && y == floor(y)
        && w == floor(w) && h == floor(h) && r == floor(r);
    int ix = (int)x, iy = (int)y, iw = (int)w, ih = (int)h, ir = (int)r;
    if (!entero || iw < 1 || ih < 1) {
        forja_ui_forma_sdf(x, y, w, h, r, c, grosor);
        return;
    }
    if (ir > iw / 2) ir = iw / 2;
    if (ir > ih / 2) ir = ih / 2;
    if (ir == 0) {
        forja_ui_rect_lleno(x, y, w, 1.0, c);
        forja_ui_rect_lleno(x, y + h - 1.0, w, 1.0, c);
        forja_ui_rect_lleno(x, y + 1.0, 1.0, h - 2.0, c);
        forja_ui_rect_lleno(x + w - 1.0, y + 1.0, 1.0, h - 2.0, c);
        return;
    }
    uint32_t s = forja_ui_color32(c);
    double cx = x + w / 2.0, cy = y + h / 2.0, hw = w / 2.0, hh = h / 2.0;
    int py0 = iy > forja_ui.clip_y0 ? iy : forja_ui.clip_y0;
    int py1 = iy + ih < forja_ui.clip_y1 ? iy + ih : forja_ui.clip_y1;
    for (int py = py0; py < py1; py++) {
        double fy = (double)py + 0.5;
        double dy = fabs(fy - cy);
        if (dy <= hh - ir) {
            forja_ui_span(ix, ix + 1, py, s);
            forja_ui_span(ix + iw - 1, ix + iw, py, s);
            continue;
        }
        if (py == iy || py == iy + ih - 1) {
            forja_ui_span(ix + ir, ix + iw - ir, py, s);
        }
        int b0 = ix < forja_ui.clip_x0 ? forja_ui.clip_x0 : ix;
        int b1 = ix + ir > forja_ui.clip_x1 ? forja_ui.clip_x1 : ix + ir;
        for (int px = b0; px < b1; px++) {
            forja_ui_borde_px(px, py, cx, cy, hw, hh, (double)ir, s);
        }
        b0 = ix + iw - ir > forja_ui.clip_x0 ? ix + iw - ir : forja_ui.clip_x0;
        b1 = ix + iw < forja_ui.clip_x1 ? ix + iw : forja_ui.clip_x1;
        for (int px = b0; px < b1; px++) {
            forja_ui_borde_px(px, py, cx, cy, hw, hh, (double)ir, s);
        }
    }
}

static void forja_ui_linea_r(double x1, double y1, double x2, double y2, ForjaUiColor c, double grosor) {
    if (!forja_ui.datos) return;
    uint32_t s = forja_ui_color32(c);
    double dx = x2 - x1, dy = y2 - y1;
    double largo2 = dx * dx + dy * dy;
    double radio = grosor > 0.0 ? grosor : 1.1;
    int x0 = (int)floor(x1 < x2 ? x1 : x2) - 2, x1i = (int)ceil(x1 > x2 ? x1 : x2) + 2;
    int y0 = (int)floor(y1 < y2 ? y1 : y2) - 2, y1i = (int)ceil(y1 > y2 ? y1 : y2) + 2;
    if (x0 < forja_ui.clip_x0) x0 = forja_ui.clip_x0;
    if (y0 < forja_ui.clip_y0) y0 = forja_ui.clip_y0;
    if (x1i > forja_ui.clip_x1) x1i = forja_ui.clip_x1;
    if (y1i > forja_ui.clip_y1) y1i = forja_ui.clip_y1;
    for (int py = y0; py < y1i; py++) {
        for (int px = x0; px < x1i; px++) {
            double fx = (double)px + 0.5 - x1, fy = (double)py + 0.5 - y1;
            double t = largo2 > 0.0 ? (fx * dx + fy * dy) / largo2 : 0.0;
            if (t < 0.0) t = 0.0;
            if (t > 1.0) t = 1.0;
            double ax = fx - t * dx, ay = fy - t * dy;
            double cov = 0.5 + radio - sqrt(ax * ax + ay * ay);
            if (cov > 0.0) forja_ui_px(px, py, s, cov > 1.0 ? 1.0 : cov);
        }
    }
}

static void forja_ui_anillo_r(double cx, double cy, double radio, double grosor,
                              double desde, double hasta, ForjaUiColor c) {
    if (!forja_ui.datos) return;
    uint32_t s = forja_ui_color32(c);
    double medio = radio - grosor / 2.0;
    double r_ext = radio + 1.0;
    int x0 = (int)(cx - r_ext) - 1, x1 = (int)(cx + r_ext) + 2;
    int y0 = (int)(cy - r_ext) - 1, y1 = (int)(cy + r_ext) + 2;
    if (x0 < forja_ui.clip_x0) x0 = forja_ui.clip_x0;
    if (y0 < forja_ui.clip_y0) y0 = forja_ui.clip_y0;
    if (x1 > forja_ui.clip_x1) x1 = forja_ui.clip_x1;
    if (y1 > forja_ui.clip_y1) y1 = forja_ui.clip_y1;
    int completo = (hasta - desde) >= 6.283185307179586 - 0.001;
    for (int py = y0; py < y1; py++) {
        double dy = (double)py + 0.5 - cy;
        for (int px = x0; px < x1; px++) {
            double dx = (double)px + 0.5 - cx;
            double dist = sqrt(dx * dx + dy * dy);
            double ar = fabs(dist - medio);
            double cov = 0.5 + grosor / 2.0 - ar;
            if (cov <= 0.0) continue;
            if (!completo) {
                double ang = atan2(dx, -dy);
                if (ang < 0.0) ang += 6.283185307179586;
                if (ang > hasta || ang < desde) continue;
            }
            if (cov > 1.0) cov = 1.0;
            forja_ui_px(px, py, s, cov);
        }
    }
}

/* ── texto: atlas de glifos y composición propia ───────────────────────── */
static int forja_ui_cp_utf8(const unsigned char *p, int *largo) {
    unsigned char c = p[0];
    if (c < 0x80) { *largo = 1; return (int)c; }
    if ((c & 0xE0) == 0xC0 && (p[1] & 0xC0) == 0x80) {
        *largo = 2;
        return ((int)(c & 0x1F) << 6) | (int)(p[1] & 0x3F);
    }
    if ((c & 0xF0) == 0xE0 && (p[1] & 0xC0) == 0x80 && (p[2] & 0xC0) == 0x80) {
        *largo = 3;
        return ((int)(c & 0x0F) << 12) | ((int)(p[1] & 0x3F) << 6) | (int)(p[2] & 0x3F);
    }
    if ((c & 0xF8) == 0xF0 && (p[1] & 0xC0) == 0x80 && (p[2] & 0xC0) == 0x80 && (p[3] & 0xC0) == 0x80) {
        *largo = 4;
        return ((int)(c & 0x07) << 18) | ((int)(p[1] & 0x3F) << 12)
               | ((int)(p[2] & 0x3F) << 6) | (int)(p[3] & 0x3F);
    }
    *largo = 1;
    return '?';
}

static ForjaUiFuente *forja_ui_fuente(int64_t tam, int peso);
static int forja_ui_glifo(ForjaUiFuente *f, int cp);

/* Ranura de las tablas por codepoint: mismo criterio que `forja_ui_glifo`
 * (fuera de 0..1023 o ausente → '?', controles → espacio). El que llama debe
 * usar SIEMPRE esta ranura para `cp_adv`/`cp_caja`; indexar con el codepoint
 * crudo (emoji U+1F514) leía fuera de las tablas de 1024 y reventaba con los
 * binarios AOT sin secciones de debug. */
static int forja_ui_cp_slot(int cp) {
    if (cp < 0 || cp >= 1024) return '?';
    if (cp < 32) return ' ';
    return cp;
}

static double forja_ui_texto_ancho_peso(const char *s, int64_t tam, int peso) {
    if (!s || !s[0]) return 0.0;
    ForjaUiFuente *f = forja_ui_fuente(tam, peso);
    const unsigned char *p = (const unsigned char *)s;
    int total = 0;
    while (*p) {
        int largo;
        int cp = forja_ui_cp_utf8(p, &largo);
        p += largo;
        int idx = forja_ui_glifo(f, cp);
        if (idx >= 0) total += f->cp_adv[forja_ui_cp_slot(cp)];
    }
    return (double)total + 1.0;
}

static void forja_ui_texto_raster(double x, double y, double w, double h, const char *s,
                                  double ancho, ForjaUiColor c, int64_t tam, int alineacion, int peso) {
    if (!s || !s[0] || !forja_ui.datos) return;
    ForjaUiFuente *f = forja_ui_fuente(tam, peso);
    if (!f->mapa) return;
    int xd;
    if (alineacion == 1) xd = (int)floor(x + (w - ancho) / 2.0 + 0.5);
    else if (alineacion == 2) xd = (int)floor(x + w - ancho + 0.5);
    else xd = (int)floor(x + 0.5);
    int yd = (int)floor(y + (h - (double)f->alto) / 2.0 + 0.5);
    uint32_t s32 = forja_ui_color32(c);
    const unsigned char *p = (const unsigned char *)s;
    int pen = xd;
    uint32_t *bits = forja_ui_bits();
    while (*p) {
        int largo;
        int cp = forja_ui_cp_utf8(p, &largo);
        p += largo;
        int idx = forja_ui_glifo(f, cp);
        if (idx < 0) continue;
        int cs = forja_ui_cp_slot(cp);
        int adv = f->cp_adv[cs];
        int gx = (idx % f->cols) * f->cell_w, gy = (idx / f->cols) * f->cell_h;
        int bx0 = f->cp_caja[cs][0], by0 = f->cp_caja[cs][1];
        int bx1 = f->cp_caja[cs][2], by1 = f->cp_caja[cs][3];
        if (bx1 > bx0 && by1 > by0) {
            int dx0 = pen + bx0 - 1, dx1 = pen + bx1 - 1;
            int oy0 = yd + by0 - 1, oy1 = yd + by1 - 1;
            if (dx0 < forja_ui.clip_x0) dx0 = forja_ui.clip_x0;
            if (dx1 > forja_ui.clip_x1) dx1 = forja_ui.clip_x1;
            if (oy0 < forja_ui.clip_y0) oy0 = forja_ui.clip_y0;
            if (oy1 > forja_ui.clip_y1) oy1 = forja_ui.clip_y1;
            for (int py = oy0; py < oy1; py++) {
                const unsigned char *src = f->mapa
                    + (size_t)(gy + (py - yd + 1)) * (size_t)f->atlas_w + (size_t)gx;
                uint32_t *dst = bits + (size_t)py * (size_t)forja_ui.ancho_px + dx0;
                for (int px = dx0; px < dx1; px++, dst++) {
                    unsigned a = src[px - pen + 1];
                    if (!a) continue;
                    if (a == 255u) { *dst = s32; continue; }
                    *dst = forja_ui_mezclar32(*dst, s32, a);
                }
            }
        }
        pen += adv;
    }
}


#ifdef _WIN32
static void forja_ui_guardar_celda(ForjaUiFuente *f, int idx, int cp, int adv,
                                   const unsigned char *base, int stride) {
    f->cp_cell[cp] = idx;
    f->cp_adv[cp] = adv;
    int gx = (idx % f->cols) * f->cell_w, gy = (idx / f->cols) * f->cell_h;
    unsigned char *dst = f->mapa + (size_t)gy * (size_t)f->atlas_w + gx;
    int x0 = f->cell_w, y0 = f->cell_h, x1 = 0, y1 = 0;
    for (int y = 0; y < f->cell_h; y++) {
        const unsigned char *r = base + (size_t)y * (size_t)stride;
        unsigned char *d = dst + (size_t)y * (size_t)f->atlas_w;
        for (int x = 0; x < f->cell_w; x++) {
            unsigned a = r[x * 4];
            if (r[x * 4 + 1] > a) a = r[x * 4 + 1];
            if (r[x * 4 + 2] > a) a = r[x * 4 + 2];
            d[x] = (unsigned char)a;
            if (a) {
                if (x < x0) x0 = x;
                if (x + 1 > x1) x1 = x + 1;
                if (y < y0) y0 = y;
                if (y + 1 > y1) y1 = y + 1;
            }
        }
    }
    f->cp_caja[cp][0] = (unsigned char)x0;
    f->cp_caja[cp][1] = (unsigned char)y0;
    f->cp_caja[cp][2] = (unsigned char)x1;
    f->cp_caja[cp][3] = (unsigned char)y1;
}

static ForjaUiFuente *forja_ui_fuente(int64_t tam, int peso) {
    for (int i = 0; i < forja_ui.fuentes_n; i++) {
        if (forja_ui.fuentes[i].tam == tam && forja_ui.fuentes[i].peso == peso) {
            return &forja_ui.fuentes[i];
        }
    }
    if (forja_ui.fuentes_n >= FORJA_UI_MAX_FUENTES) return &forja_ui.fuentes[0];
    ForjaUiFuente *f = &forja_ui.fuentes[forja_ui.fuentes_n++];
    memset(f, 0, sizeof *f);
    f->tam = tam;
    f->peso = peso;
    for (int i = 0; i < 1024; i++) f->cp_cell[i] = -1;
    f->h = (void *)CreateFontA(-(int)tam, 0, 0, 0, peso, FALSE, FALSE, FALSE, DEFAULT_CHARSET,
                               OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY,
                               DEFAULT_PITCH | FF_SWISS, "Segoe UI");
    f->alto = (int)tam + 2;
    int maxadv = (int)tam + 4;
    HDC pantalla = GetDC(NULL);
    HDC mdc = pantalla ? CreateCompatibleDC(pantalla) : NULL;
    if (mdc) {
        HGDIOBJ v = SelectObject(mdc, (HGDIOBJ)f->h);
        TEXTMETRICA tm;
        if (GetTextMetricsA(mdc, &tm)) {
            f->alto = (int)tm.tmHeight;
            if ((int)tm.tmMaxCharWidth > maxadv) maxadv = (int)tm.tmMaxCharWidth;
        }
        SelectObject(mdc, v);
        DeleteDC(mdc);
    }
    if (pantalla) ReleaseDC(NULL, pantalla);
    f->cell_w = maxadv + 2;
    if (f->cell_w < 4) f->cell_w = 4;
    f->cell_h = f->alto + 2;
    f->cols = 32;
    f->filas = 16;
    f->atlas_w = f->cols * f->cell_w;
    f->atlas_h = f->filas * f->cell_h;
    f->mapa = (unsigned char *)calloc((size_t)f->atlas_w * (size_t)f->atlas_h, 1);
    return f;
}

static int forja_ui_scratch(int w, int h) {
    if (forja_ui.ast_dc && w <= forja_ui.ast_w && h <= forja_ui.ast_h) return 1;
    if (forja_ui.ast_dc) {
        DeleteDC((HDC)forja_ui.ast_dc);
        if (forja_ui.ast_bmp) DeleteObject((HGDIOBJ)forja_ui.ast_bmp);
        forja_ui.ast_dc = NULL;
        forja_ui.ast_bmp = NULL;
        forja_ui.ast_bits = NULL;
    }
    int aw = w > 16 ? w : 16, ah = h > 16 ? h : 16;
    BITMAPINFO bi;
    memset(&bi, 0, sizeof bi);
    bi.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    bi.bmiHeader.biWidth = aw;
    bi.bmiHeader.biHeight = -ah;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    bi.bmiHeader.biCompression = BI_RGB;
    void *bits = NULL;
    HDC pantalla = GetDC(NULL);
    HBITMAP bmp = pantalla ? CreateDIBSection(pantalla, &bi, DIB_RGB_COLORS, &bits, NULL, 0) : NULL;
    HDC dc = pantalla ? CreateCompatibleDC(pantalla) : NULL;
    if (pantalla) ReleaseDC(NULL, pantalla);
    if (!bmp || !dc || !bits) {
        if (bmp) DeleteObject(bmp);
        if (dc) DeleteDC(dc);
        return 0;
    }
    SelectObject(dc, (HGDIOBJ)bmp);
    forja_ui.ast_w = aw;
    forja_ui.ast_h = ah;
    forja_ui.ast_dc = dc;
    forja_ui.ast_bmp = bmp;
    forja_ui.ast_bits = bits;
    return 1;
}

static int forja_ui_glifo(ForjaUiFuente *f, int cp) {
    if (cp < 0 || cp >= 1024) cp = '?';
    if (f->cp_cell[cp] >= 0) return f->cp_cell[cp];
    if (cp < 32) cp = ' ';
    if (f->cp_cell[cp] >= 0) return f->cp_cell[cp];
    if (!f->mapa || f->usado >= f->cols * f->filas) {
        return f->cp_cell['?'] >= 0 ? f->cp_cell['?'] : -1;
    }
    if (!forja_ui_scratch(f->cell_w, f->cell_h)) return f->cp_cell['?'];
    HDC dc = (HDC)forja_ui.ast_dc;
    unsigned char *bits = (unsigned char *)forja_ui.ast_bits;
    memset(bits, 0, (size_t)forja_ui.ast_w * (size_t)forja_ui.ast_h * 4);
    HGDIOBJ v = SelectObject(dc, (HGDIOBJ)f->h);
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, RGB(255, 255, 255));
    wchar_t wc[2];
    int nwc;
    if (cp < 0x10000) {
        wc[0] = (wchar_t)cp;
        nwc = 1;
    } else {
        int u = cp - 0x10000;
        wc[0] = (wchar_t)(0xD800 + (u >> 10));
        wc[1] = (wchar_t)(0xDC00 + (u & 0x3FF));
        nwc = 2;
    }
    SIZE sz;
    if (!GetTextExtentPoint32W(dc, wc, nwc, &sz)) sz.cx = f->cell_w - 2;
    ExtTextOutW(dc, 1, 1, 0, NULL, wc, (UINT)nwc, NULL);
    GdiFlush();
    int idx = f->usado++;
    forja_ui_guardar_celda(f, idx, cp, sz.cx, bits, forja_ui.ast_w * 4);
    SelectObject(dc, v);
    return idx;
}

#else
/* Fuentes TTF y rasterizado de glifos con stb_truetype (Linux/macOS/BSD). */
typedef struct {
    stbtt_fontinfo info;
    float escala;
    int asc_px;
} ForjaTtfCtx;

static unsigned char *forja_ttf_datos_cache[2];
static long forja_ttf_largo_cache[2];
static int forja_ttf_intentado[2];

static unsigned char *forja_ui_leer_todo(const char *ruta, long *largo) {
    if (!ruta || !ruta[0]) return NULL;
    FILE *f = fopen(ruta, "rb");
    if (!f) return NULL;
    if (fseek(f, 0, SEEK_END) != 0) { fclose(f); return NULL; }
    long n = ftell(f);
    if (n <= 0 || fseek(f, 0, SEEK_SET) != 0) { fclose(f); return NULL; }
    unsigned char *d = (unsigned char *)malloc((size_t)n);
    if (!d) { fclose(f); return NULL; }
    size_t leidos = fread(d, 1, (size_t)n, f);
    fclose(f);
    if (leidos != (size_t)n) { free(d); return NULL; }
    *largo = n;
    return d;
}

static unsigned char *forja_ui_ttf_datos(int peso, long *largo_out) {
    int idx = peso >= 600 ? 1 : 0;
    if (!forja_ttf_intentado[idx]) {
        forja_ttf_intentado[idx] = 1;
        const char *env = getenv(idx ? "FORJA_UI_FUENTE_NEGRITA" : "FORJA_UI_FUENTE");
        static const char *reg[] = {
            "/system/fonts/Roboto-Regular.ttf",
            "/system/fonts/DroidSans.ttf",
            "/system/fonts/NotoSans-Regular.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/TTF/DejaVuSans.ttf",
            "/usr/share/fonts/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
            "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
            "/usr/share/fonts/noto/NotoSans-Regular.ttf",
            "/System/Library/Fonts/Helvetica.ttc",
            "/System/Library/Fonts/Supplemental/Arial.ttf",
            "/Library/Fonts/Arial.ttf",
            NULL
        };
        static const char *neg[] = {
            "/system/fonts/Roboto-Bold.ttf",
            "/system/fonts/DroidSans-Bold.ttf",
            "/system/fonts/NotoSans-Bold.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
            "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
            "/usr/share/fonts/dejavu/DejaVuSans-Bold.ttf",
            "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
            "/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf",
            "/usr/share/fonts/noto/NotoSans-Bold.ttf",
            "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
            "/Library/Fonts/Arial Bold.ttf",
            NULL
        };
        const char **lista = idx ? neg : reg;
        long largo = 0;
        unsigned char *d = NULL;
        if (env && env[0]) d = forja_ui_leer_todo(env, &largo);
        for (int i = 0; !d && lista[i]; i++) d = forja_ui_leer_todo(lista[i], &largo);
        if (!d && idx) {
            /* Sin variante negrita: se usa la normal. */
            long l2 = 0;
            d = forja_ui_ttf_datos(0, &l2);
            largo = l2;
        }
        forja_ttf_datos_cache[idx] = d;
        forja_ttf_largo_cache[idx] = largo;
    }
    *largo_out = forja_ttf_largo_cache[idx];
    return forja_ttf_datos_cache[idx];
}

static ForjaUiFuente *forja_ui_fuente(int64_t tam, int peso) {
    for (int i = 0; i < forja_ui.fuentes_n; i++) {
        if (forja_ui.fuentes[i].tam == tam && forja_ui.fuentes[i].peso == peso) {
            return &forja_ui.fuentes[i];
        }
    }
    if (forja_ui.fuentes_n >= FORJA_UI_MAX_FUENTES) return &forja_ui.fuentes[0];
    ForjaUiFuente *f = &forja_ui.fuentes[forja_ui.fuentes_n++];
    memset(f, 0, sizeof *f);
    f->tam = tam;
    f->peso = peso;
    for (int i = 0; i < 1024; i++) f->cp_cell[i] = -1;
    ForjaTtfCtx *ctx = (ForjaTtfCtx *)calloc(1, sizeof(ForjaTtfCtx));
    f->h = ctx;
    f->alto = (int)tam + 2;
    f->cell_w = (int)tam + 8;
    long largo = 0;
    unsigned char *datos = forja_ui_ttf_datos(peso, &largo);
    if (ctx && datos) {
        int off = stbtt_GetFontOffsetForIndex(datos, 0);
        if (off < 0) off = 0;
        if (stbtt_InitFont(&ctx->info, datos, off)) {
            ctx->escala = stbtt_ScaleForMappingEmToPixels(&ctx->info, (float)tam);
            int ascent = 0, descent = 0, lineGap = 0;
            stbtt_GetFontVMetrics(&ctx->info, &ascent, &descent, &lineGap);
            ctx->asc_px = (int)ceilf((float)ascent * ctx->escala);
            int desc_px = (int)ceilf((float)(-descent) * ctx->escala);
            f->alto = ctx->asc_px + desc_px;
            if (f->alto < 1) f->alto = (int)tam + 2;
            int maxadv = (int)tam;
            for (int c = 32; c < 127; c++) {
                int gi = stbtt_FindGlyphIndex(&ctx->info, c);
                if (gi <= 0) continue;
                int adv = 0, lsb = 0;
                stbtt_GetGlyphHMetrics(&ctx->info, gi, &adv, &lsb);
                int pxadv = (int)ceilf((float)adv * ctx->escala);
                if (pxadv > maxadv) maxadv = pxadv;
            }
            f->cell_w = maxadv + 6;
        }
    }
    if (f->cell_w < 4) f->cell_w = 4;
    f->cell_h = f->alto + 2;
    f->cols = 32;
    f->filas = 16;
    f->atlas_w = f->cols * f->cell_w;
    f->atlas_h = f->filas * f->cell_h;
    f->mapa = (unsigned char *)calloc((size_t)f->atlas_w * (size_t)f->atlas_h, 1);
    return f;
}

static int forja_ui_glifo(ForjaUiFuente *f, int cp) {
    if (cp < 0 || cp >= 1024) cp = '?';
    if (f->cp_cell[cp] >= 0) return f->cp_cell[cp];
    if (cp < 32) cp = ' ';
    if (f->cp_cell[cp] >= 0) return f->cp_cell[cp];
    if (!f->mapa || !f->h || f->usado >= f->cols * f->filas) {
        return f->cp_cell['?'] >= 0 ? f->cp_cell['?'] : -1;
    }
    ForjaTtfCtx *ctx = (ForjaTtfCtx *)f->h;
    int gi = stbtt_FindGlyphIndex(&ctx->info, cp);
    if (gi <= 0) {
        cp = '?';
        if (f->cp_cell[cp] >= 0) return f->cp_cell[cp];
        gi = stbtt_FindGlyphIndex(&ctx->info, '?');
        if (gi <= 0) return -1;
    }
    int adv_u = 0, lsb = 0;
    stbtt_GetGlyphHMetrics(&ctx->info, gi, &adv_u, &lsb);
    int adv = (int)floorf((float)adv_u * ctx->escala + 0.5f);
    int gw = 0, gh = 0, xoff = 0, yoff = 0;
    unsigned char *bmp = stbtt_GetGlyphBitmap(&ctx->info, ctx->escala, ctx->escala, gi,
                                             &gw, &gh, &xoff, &yoff);
    int idx = f->usado++;
    f->cp_cell[cp] = idx;
    f->cp_adv[cp] = adv;
    int gx = (idx % f->cols) * f->cell_w, gy = (idx / f->cols) * f->cell_h;
    unsigned char *dst = f->mapa + (size_t)gy * (size_t)f->atlas_w + gx;
    int x0 = f->cell_w, y0 = f->cell_h, x1 = 0, y1 = 0;
    int base_x = 1 + xoff;
    int base_y = 1 + ctx->asc_px + yoff;
    if (bmp) {
        for (int y = 0; y < gh; y++) {
            int dy = base_y + y;
            if (dy < 0 || dy >= f->cell_h) continue;
            for (int x = 0; x < gw; x++) {
                unsigned char a = bmp[(size_t)y * (size_t)gw + (size_t)x];
                if (!a) continue;
                int dx = base_x + x;
                if (dx < 0 || dx >= f->cell_w) continue;
                dst[(size_t)dy * (size_t)f->atlas_w + (size_t)dx] = a;
                if (dx < x0) x0 = dx;
                if (dx + 1 > x1) x1 = dx + 1;
                if (dy < y0) y0 = dy;
                if (dy + 1 > y1) y1 = dy + 1;
            }
        }
        stbtt_FreeBitmap(bmp, NULL);
    }
    f->cp_caja[cp][0] = (unsigned char)x0;
    f->cp_caja[cp][1] = (unsigned char)y0;
    f->cp_caja[cp][2] = (unsigned char)x1;
    f->cp_caja[cp][3] = (unsigned char)y1;
    return idx;
}
#endif

static ForjaUiImagen *forja_ui_imagen_buscar(const char *ruta) {
    if (!ruta || !ruta[0]) return NULL;
    for (int i = 0; i < forja_ui.imagenes_n; i++) {
        if (strcmp(forja_ui.imagenes[i].ruta, ruta) == 0) return &forja_ui.imagenes[i];
    }
    return NULL;
}

static ForjaUiImagen *forja_ui_imagen_cargar(const char *ruta) {
    if (!ruta || !ruta[0]) return NULL;
    ForjaUiImagen *ya = forja_ui_imagen_buscar(ruta);
    if (ya) return ya;
    if (forja_ui.imagenes_n >= FORJA_UI_MAX_IMAGENES) return NULL;
    int w = 0, h = 0, canales = 0;
    unsigned char *rgba = stbi_load(ruta, &w, &h, &canales, 4);
    if (!rgba || w <= 0 || h <= 0) {
        if (rgba) stbi_image_free(rgba);
        return NULL;
    }
    uint32_t *px = (uint32_t *)malloc((size_t)w * (size_t)h * 4u);
    if (!px) { stbi_image_free(rgba); return NULL; }
    for (size_t i = 0; i < (size_t)w * (size_t)h; i++) {
        px[i] = 0xFF000000u
            | ((uint32_t)rgba[i * 4] << 16)
            | ((uint32_t)rgba[i * 4 + 1] << 8)
            | (uint32_t)rgba[i * 4 + 2];
    }
    stbi_image_free(rgba);
    ForjaUiImagen *im = &forja_ui.imagenes[forja_ui.imagenes_n++];
    memset(im, 0, sizeof *im);
    snprintf(im->ruta, sizeof im->ruta, "%s", ruta);
    im->ancho = w;
    im->alto = h;
    im->px = px;
    return im;
}

/* Escalado bilineal de la imagen al rect (x,y,w,h), recortado al clip. */
static void forja_ui_imagen_r(double x, double y, double w, double h, const char *ruta) {
    if (!forja_ui.datos || w <= 0.0 || h <= 0.0) return;
    ForjaUiImagen *im = forja_ui_imagen_buscar(ruta);
    if (!im || !im->px || im->ancho <= 0 || im->alto <= 0) return;
    int x0 = (int)floor(x), y0 = (int)floor(y);
    int x1 = (int)ceil(x + w), y1 = (int)ceil(y + h);
    if (x0 < forja_ui.clip_x0) x0 = forja_ui.clip_x0;
    if (y0 < forja_ui.clip_y0) y0 = forja_ui.clip_y0;
    if (x1 > forja_ui.clip_x1) x1 = forja_ui.clip_x1;
    if (y1 > forja_ui.clip_y1) y1 = forja_ui.clip_y1;
    if (x0 >= x1 || y0 >= y1) return;
    int ancho_span = x1 - x0;
    if (ancho_span > 8192) { x1 = x0 + 8192; ancho_span = 8192; }
    int iw = im->ancho, ih = im->alto;
    double sx = (double)iw / w, sy = (double)ih / h;
    for (int i = 0; i < ancho_span; i++) {
        double fx = ((double)(x0 + i) + 0.5 - x) * sx - 0.5;
        if (fx < 0.0) fx = 0.0;
        if (fx > (double)(iw - 1)) fx = (double)(iw - 1);
        int xa = (int)fx;
        forja_ui.img_xa[i] = xa;
        forja_ui.img_tx[i] = (int)((fx - (double)xa) * 256.0 + 0.5);
    }
    uint32_t *bits = forja_ui_bits();
    for (int py = y0; py < y1; py++) {
        double fy = ((double)py + 0.5 - y) * sy - 0.5;
        if (fy < 0.0) fy = 0.0;
        if (fy > (double)(ih - 1)) fy = (double)(ih - 1);
        int ya = (int)fy;
        int yb = ya + 1 < ih ? ya + 1 : ya;
        int ty = (int)((fy - (double)ya) * 256.0 + 0.5);
        int ty0 = 256 - ty;
        const uint32_t *f0 = im->px + (size_t)ya * (size_t)iw;
        const uint32_t *f1 = im->px + (size_t)yb * (size_t)iw;
        uint32_t *dst = bits + (size_t)py * (size_t)forja_ui.ancho_px + x0;
        for (int i = 0; i < ancho_span; i++, dst++) {
            int xa = forja_ui.img_xa[i];
            int xb = xa + 1 < iw ? xa + 1 : xa;
            int tx = forja_ui.img_tx[i];
            int tx0 = 256 - tx;
            uint32_t p00 = f0[xa], p10 = f0[xb], p01 = f1[xa], p11 = f1[xb];
            unsigned r00 = (p00 >> 16) & 255u, g00 = (p00 >> 8) & 255u, b00 = p00 & 255u;
            unsigned r10 = (p10 >> 16) & 255u, g10 = (p10 >> 8) & 255u, b10 = p10 & 255u;
            unsigned r01 = (p01 >> 16) & 255u, g01 = (p01 >> 8) & 255u, b01 = p01 & 255u;
            unsigned r11 = (p11 >> 16) & 255u, g11 = (p11 >> 8) & 255u, b11 = p11 & 255u;
            unsigned r0 = r00 * (unsigned)tx0 + r10 * (unsigned)tx;
            unsigned g0 = g00 * (unsigned)tx0 + g10 * (unsigned)tx;
            unsigned b0 = b00 * (unsigned)tx0 + b10 * (unsigned)tx;
            unsigned r1 = r01 * (unsigned)tx0 + r11 * (unsigned)tx;
            unsigned g1 = g01 * (unsigned)tx0 + g11 * (unsigned)tx;
            unsigned b1 = b01 * (unsigned)tx0 + b11 * (unsigned)tx;
            unsigned r = (r0 * (unsigned)ty0 + r1 * (unsigned)ty) >> 16;
            unsigned g = (g0 * (unsigned)ty0 + g1 * (unsigned)ty) >> 16;
            unsigned b = (b0 * (unsigned)ty0 + b1 * (unsigned)ty) >> 16;
            *dst = 0xFF000000u | (r << 16) | (g << 8) | b;
        }
    }
}

static double forja_ui_texto_ancho(const char *s, int64_t tam) {
    return forja_ui_texto_ancho_peso(s, tam, FW_NORMAL);
}

/* ── registro de operaciones ───────────────────────────────────────────── */
static ForjaUiOp *forja_ui_op(int32_t tipo) {
    ForjaUiLista *l = &forja_ui.lista;
    if (l->n >= l->cap) {
        int nc = l->cap ? l->cap * 2 : 128;
        ForjaUiOp *no = (ForjaUiOp *)realloc(l->ops, (size_t)nc * sizeof(ForjaUiOp));
        if (!no) return NULL;
        l->ops = no;
        l->cap = nc;
    }
    ForjaUiOp *op = &l->ops[l->n++];
    memset(op, 0, sizeof *op);
    op->tipo = tipo;
    if (forja_ui.clip_layout_activo) {
        op->cx0 = forja_ui.clip_layout_x0;
        op->cy0 = forja_ui.clip_layout_y0;
        op->cx1 = forja_ui.clip_layout_x1;
        op->cy1 = forja_ui.clip_layout_y1;
    } else {
        op->cx0 = 0;
        op->cy0 = 0;
        op->cx1 = (int)forja_ui.ancho;
        op->cy1 = (int)forja_ui.alto;
    }
    return op;
}

static int forja_ui_guardar_texto(const char *s, int len) {
    ForjaUiLista *l = &forja_ui.lista;
    if (l->pool_usado + len + 1 > l->pool_cap) {
        int nc = l->pool_cap ? l->pool_cap * 2 : 4096;
        while (nc < l->pool_usado + len + 1) nc *= 2;
        char *np = (char *)realloc(l->pool, (size_t)nc);
        if (!np) return -1;
        l->pool = np;
        l->pool_cap = nc;
    }
    int off = l->pool_usado;
    memcpy(l->pool + off, s, (size_t)len);
    l->pool[off + len] = '\0';
    l->pool_usado += len + 1;
    return off;
}

static void forja_ui_llenar(double x, double y, double w, double h, ForjaUiColor c) {
    ForjaUiOp *op = forja_ui_op(OP_LLENAR);
    if (!op) return;
    op->x = x; op->y = y; op->w = w; op->h = h; op->c = c;
}

static void forja_ui_redondo(double x, double y, double w, double h, int64_t radio, ForjaUiColor c) {
    ForjaUiOp *op = forja_ui_op(OP_REDONDO);
    if (!op) return;
    op->x = x; op->y = y; op->w = w; op->h = h; op->r = (double)radio; op->c = c;
}

static void forja_ui_borde(double x, double y, double w, double h, int64_t radio, ForjaUiColor c) {
    ForjaUiOp *op = forja_ui_op(OP_BORDE);
    if (!op) return;
    op->x = x; op->y = y; op->w = w; op->h = h; op->r = (double)radio; op->grosor = 1.0; op->c = c;
}

static void forja_ui_linea(double x1, double y1, double x2, double y2, ForjaUiColor c) {
    ForjaUiOp *op = forja_ui_op(OP_LINEA);
    if (!op) return;
    op->x = x1; op->y = y1; op->x2 = x2; op->y2 = y2; op->c = c;
}

static void forja_ui_anillo(double cx, double cy, double radio, double grosor,
                            double desde, double hasta, ForjaUiColor c) {
    ForjaUiOp *op = forja_ui_op(OP_ANILLO);
    if (!op) return;
    op->x = cx; op->y = cy; op->r = radio; op->grosor = grosor;
    op->desde = desde; op->hasta = hasta; op->c = c;
}

static void forja_ui_texto_peso(double x, double y, double w, double h, const char *s,
                                ForjaUiColor c, int64_t tam, int alineacion, int peso) {
    const char *t = s ? s : "";
    int len = (int)strlen(t);
    double ancho = forja_ui_texto_ancho_peso(t, tam, peso);
    ForjaUiOp *op = forja_ui_op(OP_TEXTO);
    if (!op) return;
    op->x = x; op->y = y; op->w = w; op->h = h; op->c = c;
    op->tam = tam; op->alineacion = alineacion; op->peso = peso; op->ancho = ancho;
    if (len > 0) {
        int off = forja_ui_guardar_texto(t, len);
        if (off < 0) { forja_ui.lista.n--; return; }
        op->txt_off = off;
        op->txt_len = len;
    }
}

static void forja_ui_texto_en(double x, double y, double w, double h, const char *s,
                              ForjaUiColor c, int64_t tam, int alineacion) {
    forja_ui_texto_peso(x, y, w, h, s, c, tam, alineacion, FW_NORMAL);
}

static void forja_ui_texto(double x, double y, const char *s, ForjaUiColor c, int64_t tam) {
    forja_ui_texto_en(x, y, 4000.0, (double)tam + 3.0, s, c, tam, 0);
}

/* ── comparación de listas y repintado por rectángulos sucios ──────────── */
static int forja_ui_op_igual(const ForjaUiLista *a, int i, const ForjaUiLista *b, int j) {
    const ForjaUiOp *p = &a->ops[i];
    const ForjaUiOp *q = &b->ops[j];
    if (p->tipo != q->tipo || p->alineacion != q->alineacion || p->peso != q->peso
        || p->tam != q->tam || p->x != q->x || p->y != q->y || p->w != q->w || p->h != q->h
        || p->r != q->r || p->grosor != q->grosor || p->x2 != q->x2 || p->y2 != q->y2
        || p->desde != q->desde || p->hasta != q->hasta || p->ancho != q->ancho
        || p->c.r != q->c.r || p->c.g != q->c.g || p->c.b != q->c.b
        || p->cx0 != q->cx0 || p->cy0 != q->cy0 || p->cx1 != q->cx1 || p->cy1 != q->cy1
        || p->txt_len != q->txt_len) return 0;
    if (p->txt_len > 0
        && memcmp(a->pool + p->txt_off, b->pool + q->txt_off, (size_t)p->txt_len) != 0) return 0;
    return 1;
}

static void forja_ui_bbox_op(const ForjaUiOp *op, int *x0, int *y0, int *x1, int *y1) {
    double bx0, by0, bx1, by1;
    switch (op->tipo) {
        case OP_LINEA:
            bx0 = op->x < op->x2 ? op->x : op->x2;
            by0 = op->y < op->y2 ? op->y : op->y2;
            bx1 = (op->x > op->x2 ? op->x : op->x2) + 1.0;
            by1 = (op->y > op->y2 ? op->y : op->y2) + 1.0;
            break;
        case OP_ANILLO: {
            double e = op->r + op->grosor / 2.0;
            bx0 = op->x - e; by0 = op->y - e;
            bx1 = op->x + e; by1 = op->y + e;
            break;
        }
        case OP_TEXTO: {
            double xd = op->x;
            if (op->alineacion == 1) xd = op->x + (op->w - op->ancho) / 2.0;
            else if (op->alineacion == 2) xd = op->x + op->w - op->ancho;
            bx0 = xd - 1.0; by0 = op->y;
            bx1 = xd + op->ancho + 1.0; by1 = op->y + op->h;
            break;
        }
        default:
            bx0 = op->x; by0 = op->y;
            bx1 = op->x + op->w; by1 = op->y + op->h;
            break;
    }
    int a = (int)floor(bx0) - 1, b = (int)floor(by0) - 1;
    int c = (int)ceil(bx1) + 1, d = (int)ceil(by1) + 1;
    if (a < 0) a = 0;
    if (b < 0) b = 0;
    if (c > (int)forja_ui.ancho) c = (int)forja_ui.ancho;
    if (d > (int)forja_ui.alto) d = (int)forja_ui.alto;
    if (a < op->cx0) a = op->cx0;
    if (b < op->cy0) b = op->cy0;
    if (c > op->cx1) c = op->cx1;
    if (d > op->cy1) d = op->cy1;
    if (c < a) c = a;
    if (d < b) d = b;
    *x0 = a; *y0 = b; *x1 = c; *y1 = d;
}

static void forja_ui_pintar_op(const ForjaUiLista *l, int i) {
    const ForjaUiOp *op = &l->ops[i];
    double sx = forja_ui.escala_x > 0.0 ? forja_ui.escala_x : 1.0;
    double sy = forja_ui.escala_y > 0.0 ? forja_ui.escala_y : 1.0;
    double avg = (sx + sy) * 0.5;
    int sx0 = forja_ui.clip_x0, sy0 = forja_ui.clip_y0;
    int sx1 = forja_ui.clip_x1, sy1 = forja_ui.clip_y1;
    int ox0 = (int)floor((double)op->cx0 * sx);
    int oy0 = (int)floor((double)op->cy0 * sy);
    int ox1 = (int)ceil((double)op->cx1 * sx);
    int oy1 = (int)ceil((double)op->cy1 * sy);
    if (ox0 > forja_ui.clip_x0) forja_ui.clip_x0 = ox0;
    if (oy0 > forja_ui.clip_y0) forja_ui.clip_y0 = oy0;
    if (ox1 < forja_ui.clip_x1) forja_ui.clip_x1 = ox1;
    if (oy1 < forja_ui.clip_y1) forja_ui.clip_y1 = oy1;
    if (forja_ui.clip_x0 >= forja_ui.clip_x1 || forja_ui.clip_y0 >= forja_ui.clip_y1) {
        forja_ui.clip_x0 = sx0; forja_ui.clip_y0 = sy0;
        forja_ui.clip_x1 = sx1; forja_ui.clip_y1 = sy1;
        return;
    }
    double x = op->x * sx, y = op->y * sy, w = op->w * sx, h = op->h * sy;
    switch (op->tipo) {
        case OP_LLENAR:
            forja_ui_rect_lleno(x, y, w, h, op->c);
            break;
        case OP_REDONDO:
            forja_ui_redondo_r(x, y, w, h, op->r * avg, op->c);
            break;
        case OP_BORDE:
            forja_ui_borde_r(x, y, w, h, op->r * avg, op->c, avg);
            break;
        case OP_LINEA:
            forja_ui_linea_r(x, y, op->x2 * sx, op->y2 * sy, op->c, 1.1 * avg);
            break;
        case OP_ANILLO:
            forja_ui_anillo_r(x, y, op->r * avg, op->grosor * avg,
                              op->desde, op->hasta, op->c);
            break;
        case OP_TEXTO: {
            const char *txt = op->txt_len > 0 ? l->pool + op->txt_off : "";
            int64_t tam_px = (int64_t)((double)op->tam * sy + 0.5);
            if (tam_px < 1) tam_px = 1;
            double ancho_px = forja_ui_texto_ancho_peso(txt, tam_px, op->peso);
            forja_ui_texto_raster(x, y, w, h, txt, ancho_px, op->c,
                                  tam_px, op->alineacion, op->peso);
            break;
        }
        case OP_IMAGEN:
            forja_ui_imagen_r(x, y, w, h,
                              op->txt_len > 0 ? l->pool + op->txt_off : "");
            break;
    }
    forja_ui.clip_x0 = sx0; forja_ui.clip_y0 = sy0;
    forja_ui.clip_x1 = sx1; forja_ui.clip_y1 = sy1;
}

static void forja_ui_pintar_rect(const ForjaUiRect *r) {
    double sx = forja_ui.escala_x > 0.0 ? forja_ui.escala_x : 1.0;
    double sy = forja_ui.escala_y > 0.0 ? forja_ui.escala_y : 1.0;
    int cx0 = (int)floor((double)r->x0 * sx);
    int cy0 = (int)floor((double)r->y0 * sy);
    int cx1 = (int)ceil((double)r->x1 * sx);
    int cy1 = (int)ceil((double)r->y1 * sy);
    if (cx0 < 0) cx0 = 0;
    if (cy0 < 0) cy0 = 0;
    if (cx1 > (int)forja_ui.ancho_px) cx1 = (int)forja_ui.ancho_px;
    if (cy1 > (int)forja_ui.alto_px) cy1 = (int)forja_ui.alto_px;
    forja_ui.clip_x0 = cx0;
    forja_ui.clip_y0 = cy0;
    forja_ui.clip_x1 = cx1;
    forja_ui.clip_y1 = cy1;
    const ForjaUiLista *l = &forja_ui.lista;
    for (int i = 0; i < l->n; i++) {
        int a, b, c, d;
        forja_ui_bbox_op(&l->ops[i], &a, &b, &c, &d);
        if (c <= r->x0 || a >= r->x1 || d <= r->y0 || b >= r->y1) continue;
        forja_ui_pintar_op(l, i);
    }
    forja_ui.clip_x0 = 0;
    forja_ui.clip_y0 = 0;
    forja_ui.clip_x1 = (int)forja_ui.ancho_px;
    forja_ui.clip_y1 = (int)forja_ui.alto_px;
}

static void forja_ui_presentar_cambios(void) {
    ForjaUiRect sucias[32];
    int nd = 0;
    int todo = !forja_ui.prev_valido || forja_ui.sin_cache;
    ForjaUiLista *act = &forja_ui.lista;
    ForjaUiLista *ant = &forja_ui.prev;
    if (!todo) {
        int n = act->n > ant->n ? act->n : ant->n;
        for (int i = 0; i < n; i++) {
            if (i < act->n && i < ant->n && forja_ui_op_igual(act, i, ant, i)) continue;
            int x0 = (int)forja_ui.ancho, y0 = (int)forja_ui.alto, x1 = 0, y1 = 0;
            if (i < act->n) {
                int a, b, c, d;
                forja_ui_bbox_op(&act->ops[i], &a, &b, &c, &d);
                if (a < x0) x0 = a;
                if (b < y0) y0 = b;
                if (c > x1) x1 = c;
                if (d > y1) y1 = d;
            }
            if (i < ant->n) {
                int a, b, c, d;
                forja_ui_bbox_op(&ant->ops[i], &a, &b, &c, &d);
                if (a < x0) x0 = a;
                if (b < y0) y0 = b;
                if (c > x1) x1 = c;
                if (d > y1) y1 = d;
            }
            if (x1 <= x0 || y1 <= y0) continue;
            if (nd >= 32) { todo = 1; break; }
            sucias[nd].x0 = x0; sucias[nd].y0 = y0;
            sucias[nd].x1 = x1; sucias[nd].y1 = y1;
            nd++;
        }
        /* Fusionar rectángulos que se pisan (hasta 8; si no, cuadro completo). */
        for (int i = 0; i < nd && !todo; i++) {
            for (int j = i + 1; j < nd; j++) {
                int x0 = sucias[i].x0 < sucias[j].x0 ? sucias[i].x0 : sucias[j].x0;
                int y0 = sucias[i].y0 < sucias[j].y0 ? sucias[i].y0 : sucias[j].y0;
                int x1 = sucias[i].x1 > sucias[j].x1 ? sucias[i].x1 : sucias[j].x1;
                int y1 = sucias[i].y1 > sucias[j].y1 ? sucias[i].y1 : sucias[j].y1;
                if (x0 < sucias[j].x1 && x1 > sucias[j].x0
                    && y0 < sucias[j].y1 && y1 > sucias[j].y0) {
                    sucias[i].x0 = x0; sucias[i].y0 = y0;
                    sucias[i].x1 = x1; sucias[i].y1 = y1;
                    sucias[j] = sucias[--nd];
                    j = i;
                }
            }
        }
        if (nd > 8) todo = 1;
        if (!todo) {
            long area = 0;
            for (int i = 0; i < nd; i++) {
                area += (long)(sucias[i].x1 - sucias[i].x0) * (long)(sucias[i].y1 - sucias[i].y0);
            }
            if (area * 10 > (long)forja_ui.ancho * (long)forja_ui.alto * 6) todo = 1;
        }
    }
    if (todo) {
        ForjaUiRect todo_r;
        todo_r.x0 = 0; todo_r.y0 = 0;
        todo_r.x1 = (int)forja_ui.ancho; todo_r.y1 = (int)forja_ui.alto;
        forja_ui_pintar_rect(&todo_r);
        forja_ui_presentar_rect(0, 0, (int)forja_ui.ancho, (int)forja_ui.alto);
    } else {
        for (int i = 0; i < nd; i++) {
            forja_ui_pintar_rect(&sucias[i]);
            forja_ui_presentar_rect(sucias[i].x0, sucias[i].y0, sucias[i].x1, sucias[i].y1);
        }
    }
    /* Intercambiar listas: la del cuadro pasa a ser la referencia anterior. */
    ForjaUiLista tmp = forja_ui.prev;
    forja_ui.prev = forja_ui.lista;
    forja_ui.lista = tmp;
    forja_ui.lista.n = 0;
    forja_ui.lista.pool_usado = 0;
    forja_ui.prev_valido = 1;
}

/* ── ventana, eventos y presentación por plataforma ────────────────────── */
#ifdef _WIN32
static int forja_ui_crear_dib(void);
static void forja_ui_redimensionar(int64_t nw, int64_t nh);

static LRESULT CALLBACK forja_ui_wndproc(HWND h, UINT m, WPARAM w, LPARAM l) {
    switch (m) {
        case WM_MOUSEACTIVATE:
            SetFocus(h);
            return MA_ACTIVATE;
        case WM_SETCURSOR:
            if (LOWORD(l) == HTCLIENT) {
                SetCursor(LoadCursorA(NULL, forja_ui.cursor_texto ? (LPCSTR)IDC_IBEAM : (LPCSTR)IDC_ARROW));
                return TRUE;
            }
            break;
        case WM_MOUSEMOVE:
            forja_ui.mx = (double)(short)LOWORD(l);
            forja_ui.my = (double)(short)HIWORD(l);
            return 0;
        case WM_LBUTTONDOWN:
            forja_ui.mx = (double)(short)LOWORD(l);
            forja_ui.my = (double)(short)HIWORD(l);
            forja_ui.pulsado = 1;
            forja_ui.recien_pulsado = 1;
            /* Un solo clic en un campo debe dejar la ventana activa y con foco
               de teclado (antes el primer clic podia quedar solo en activacion). */
            SetForegroundWindow(h);
            SetFocus(h);
            return 0;
        case WM_LBUTTONUP:
            forja_ui.mx = (double)(short)LOWORD(l);
            forja_ui.my = (double)(short)HIWORD(l);
            forja_ui.pulsado = 0;
            forja_ui.recien_soltado = 1;
            return 0;
        case WM_CHAR:
            if (forja_ui.teclas_n < FORJA_UI_MAX_TECLAS) forja_ui.teclas[forja_ui.teclas_n++] = (int)w;
            return 0;
        case WM_SIZE:
            if (w == 0 || w == 1) {
                int64_t nw = (int64_t)(short)LOWORD(l), nh = (int64_t)(short)HIWORD(l);
                if (nw > 0 && nh > 0) forja_ui_redimensionar(nw, nh);
            }
            return 0;
        case WM_CLOSE:
            forja_ui.cerrada = 1;
            return 0;
        case WM_DESTROY:
            forja_ui.cerrada = 1;
            PostQuitMessage(0);
            return 0;
        default:
            break;
    }
    return DefWindowProcA(h, m, w, l);
}

static int forja_ui_crear_ventana(const char *titulo) {
    WNDCLASSEXA wc;
    memset(&wc, 0, sizeof wc);
    wc.cbSize = sizeof wc;
    wc.lpfnWndProc = forja_ui_wndproc;
    wc.hInstance = GetModuleHandleA(NULL);
    wc.hCursor = LoadCursorA(NULL, (LPCSTR)IDC_ARROW);
    wc.lpszClassName = "ForjaUiInmediata";
    if (!RegisterClassExA(&wc) && GetLastError() != ERROR_CLASS_ALREADY_EXISTS) return 0;
    RECT r = {0, 0, (LONG)forja_ui.ancho, (LONG)forja_ui.alto};
    AdjustWindowRect(&r, WS_OVERLAPPEDWINDOW, FALSE);
    forja_ui.ventana = (void *)CreateWindowExA(0, wc.lpszClassName, titulo ? titulo : "Forja UI",
                                               WS_OVERLAPPEDWINDOW, CW_USEDEFAULT, CW_USEDEFAULT,
                                               r.right - r.left, r.bottom - r.top, NULL, NULL,
                                               wc.hInstance, NULL);
    if (!forja_ui.ventana) return 0;
    ShowWindow((HWND)forja_ui.ventana, SW_SHOW);
    UpdateWindow((HWND)forja_ui.ventana);
    SetForegroundWindow((HWND)forja_ui.ventana);
    SetFocus((HWND)forja_ui.ventana);
    forja_ui.con_ventana = 1;
    return 1;
}

static int forja_ui_crear_dib(void) {
    HDC pantalla = GetDC(NULL);
    if (!pantalla) return 0;
    BITMAPINFO bi;
    memset(&bi, 0, sizeof bi);
    bi.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    bi.bmiHeader.biWidth = (LONG)forja_ui.ancho_px;
    bi.bmiHeader.biHeight = -(LONG)forja_ui.alto_px; /* top-down */
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    bi.bmiHeader.biCompression = BI_RGB;
    void *bits = NULL;
    HBITMAP bmp = CreateDIBSection(pantalla, &bi, DIB_RGB_COLORS, &bits, NULL, 0);
    ReleaseDC(NULL, pantalla);
    if (!bmp) return 0;
    HDC dc = CreateCompatibleDC(NULL);
    if (!dc) { DeleteObject(bmp); return 0; }
    forja_ui.bmp = (void *)bmp;
    forja_ui.datos = bits;
    forja_ui.dc = (void *)dc;
    forja_ui.bmp_previo = (void *)SelectObject(dc, bmp);
    return 1;
}

static void forja_ui_redimensionar(int64_t nw, int64_t nh) {
    if (nw == forja_ui.ancho && nh == forja_ui.alto) return;
    forja_ui.ancho = nw;
    forja_ui.alto = nh;
    forja_ui.ancho_px = nw;
    forja_ui.alto_px = nh;
    if (!forja_ui.dc) return;
    HDC dc = (HDC)forja_ui.dc;
    SelectObject(dc, (HGDIOBJ)forja_ui.bmp_previo);
    if (forja_ui.bmp) DeleteObject((HGDIOBJ)forja_ui.bmp);
    DeleteDC(dc);
    forja_ui.dc = NULL;
    forja_ui.bmp = NULL;
    forja_ui.datos = NULL;
    forja_ui_crear_dib();
    forja_ui.prev_valido = 0;
}

static void forja_ui_bombear(void) {
    if (!forja_ui.con_ventana) return;
    MSG msg;
    while (PeekMessageA(&msg, NULL, 0, 0, PM_REMOVE)) {
        if (msg.message == WM_QUIT) { forja_ui.cerrada = 1; break; }
        TranslateMessage(&msg);
        DispatchMessageA(&msg);
    }
}
static void forja_ui_presentar_rect(int x0, int y0, int x1, int y1) {
    if (forja_ui.con_ventana && forja_ui.ventana && forja_ui.dc) {
        if (x1 > (int)forja_ui.ancho) x1 = (int)forja_ui.ancho;
        if (y1 > (int)forja_ui.alto) y1 = (int)forja_ui.alto;
        if (x0 < 0) x0 = 0;
        if (y0 < 0) y0 = 0;
        if (x0 >= x1 || y0 >= y1) return;
        HDC pantalla = GetDC((HWND)forja_ui.ventana);
        BitBlt(pantalla, x0, y0, x1 - x0, y1 - y0, (HDC)forja_ui.dc, x0, y0, SRCCOPY);
        ReleaseDC((HWND)forja_ui.ventana, pantalla);
    }
}

#elif defined(__ANDROID__)
/* Android: el búfer se dibuja igual que en las otras plataformas y se copia a
 * un ANativeWindow (NativeActivity). El pegamento de eventos y el ciclo de
 * vida viven en `c/ui_runtime.c`, que incluye este archivo y define las
 * funciones `_impl` (necesitan el struct android_app del NDK). */
static int forja_android_crear_ventana_impl(void);
static void forja_android_bombear_impl(void);
static void forja_android_presentar_impl(int x0, int y0, int x1, int y1);
static void forja_android_redimensionar_impl(int64_t nw, int64_t nh);
static void forja_android_cerrar_impl(void);

static int forja_ui_crear_dib(void) {
    if (!forja_ui.datos) {
        forja_ui.datos = calloc((size_t)forja_ui.ancho_px * (size_t)forja_ui.alto_px * 4u, 1);
    }
    return forja_ui.datos ? 1 : 0;
}

static int forja_ui_crear_ventana(const char *titulo) {
    (void)titulo;
    return forja_android_crear_ventana_impl();
}

/* Ajusta el búfer al tamaño real de la superficie (pw x ph) manteniendo el
 * layout en dp: la escala x/y sale de la densidad redondeada a píxeles. */
static void forja_ui_redimensionar_android(int64_t pw, int64_t ph, double densidad) {
    if (pw < 1) pw = 1;
    if (ph < 1) ph = 1;
    if (densidad < 1.0) densidad = 1.0;
    int64_t lw = (int64_t)((double)pw / densidad + 0.5);
    int64_t lh = (int64_t)((double)ph / densidad + 0.5);
    if (lw < 1) lw = 1;
    if (lh < 1) lh = 1;
    if (lw == forja_ui.ancho && lh == forja_ui.alto
        && pw == forja_ui.ancho_px && ph == forja_ui.alto_px) return;
    forja_ui.ancho = lw;
    forja_ui.alto = lh;
    forja_ui.ancho_px = pw;
    forja_ui.alto_px = ph;
    forja_ui.escala_x = (double)pw / (double)lw;
    forja_ui.escala_y = (double)ph / (double)lh;
    free(forja_ui.datos);
    forja_ui.datos = calloc((size_t)pw * (size_t)ph * 4u, 1);
    forja_ui.prev_valido = 0;
    forja_android_redimensionar_impl(pw, ph);
}

static void forja_ui_bombear(void) { forja_android_bombear_impl(); }

static void forja_ui_presentar_rect(int x0, int y0, int x1, int y1) {
    /* La copia real se hace una sola vez al cerrar el cuadro (ver fin_cuadro):
     * así el búfer del ANativeWindow siempre recibe el frame completo. */
    (void)x0; (void)y0; (void)x1; (void)y1;
}

#elif defined(__linux__)
/* X11 mínimo declarado a mano: compila sin libx11-dev y enlaza contra
 * libX11.so.6 (presente en escritorios X11/XWayland). Formato de píxel:
 * TrueColor 24/32 bits estándar (BGRX en memoria, little-endian). */
typedef struct _XDisplay Display;
typedef struct _XImage XImage;
typedef unsigned long XWindowId;
typedef unsigned long XAtom;
typedef unsigned long XGc;
typedef unsigned long XCursor;
typedef unsigned long XKeySym;

typedef struct {
    int type; unsigned long serial; int send_event; Display *display; XWindowId window;
} ForjaXAnyEv;
typedef struct {
    int type; unsigned long serial; int send_event; Display *display; XWindowId window;
    XWindowId root, subwindow; unsigned long time;
    int x, y, x_root, y_root; unsigned int state; unsigned int keycode; int same_screen;
} ForjaXKeyEv;
typedef struct {
    int type; unsigned long serial; int send_event; Display *display; XWindowId window;
    XWindowId root, subwindow; unsigned long time;
    int x, y, x_root, y_root; unsigned int state; unsigned int button; int same_screen;
} ForjaXButtonEv;
typedef struct {
    int type; unsigned long serial; int send_event; Display *display; XWindowId window;
    XWindowId root, subwindow; unsigned long time;
    int x, y, x_root, y_root; unsigned int state; char is_hint; int same_screen;
} ForjaXMotionEv;
typedef struct {
    int type; unsigned long serial; int send_event; Display *display; XWindowId window;
    int x, y, width, height, count;
} ForjaXExposeEv;
typedef struct {
    int type; unsigned long serial; int send_event; Display *display; XWindowId event, window;
    int x, y, width, height, border_width; XWindowId above; int override_redirect;
} ForjaXConfigureEv;
typedef struct {
    int type; unsigned long serial; int send_event; Display *display; XWindowId event, window;
} ForjaXDestroyEv;
typedef struct {
    int type; unsigned long serial; int send_event; Display *display; XWindowId window;
    XAtom message_type; int format;
    union { char b[20]; short s[10]; long l[5]; } data;
} ForjaXClientEv;
typedef union {
    long pad[24];
    ForjaXAnyEv any;
    ForjaXKeyEv key;
    ForjaXButtonEv button;
    ForjaXMotionEv motion;
    ForjaXExposeEv expose;
    ForjaXConfigureEv configure;
    ForjaXDestroyEv destroy;
    ForjaXClientEv client;
} ForjaXEvent;

extern Display *XOpenDisplay(const char *nombre);
extern int XCloseDisplay(Display *dpy);
extern XWindowId XRootWindow(Display *dpy, int pantalla);
extern int XDefaultScreen(Display *dpy);
extern int XDefaultDepth(Display *dpy, int pantalla);
extern void *XDefaultVisual(Display *dpy, int pantalla);
extern XWindowId XCreateSimpleWindow(Display *dpy, XWindowId padre, int x, int y,
    unsigned ancho, unsigned alto, unsigned borde, unsigned long fondo, unsigned long borde_px);
extern int XDestroyWindow(Display *dpy, XWindowId v);
extern int XSelectInput(Display *dpy, XWindowId v, long mascara);
extern int XMapWindow(Display *dpy, XWindowId v);
extern int XStoreName(Display *dpy, XWindowId v, const char *nombre);
extern XAtom XInternAtom(Display *dpy, const char *nombre, int solo_si_existe);
extern int XSetWMProtocols(Display *dpy, XWindowId v, XAtom *protocolos, int n);
extern int XFlush(Display *dpy);
extern int XSync(Display *dpy, int descartar);
extern int XPending(Display *dpy);
extern int XNextEvent(Display *dpy, ForjaXEvent *ev);
extern XGc XCreateGC(Display *dpy, XWindowId v, unsigned long valor, void *valores);
extern int XFreeGC(Display *dpy, XGc gc);
extern XImage *XCreateImage(Display *dpy, void *visual, unsigned profundidad, int formato,
    int offset, char *datos, unsigned ancho, unsigned alto, int pad, int bytes_por_linea);
extern int XDestroyImage(XImage *img);
extern int XPutImage(Display *dpy, XWindowId v, XGc gc, XImage *img,
    int src_x, int src_y, int dst_x, int dst_y, unsigned ancho, unsigned alto);
extern int XResizeWindow(Display *dpy, XWindowId v, unsigned ancho, unsigned alto);
extern int XSetInputFocus(Display *dpy, XWindowId v, int revertir, unsigned long tiempo);
extern int XLookupString(ForjaXKeyEv *ev, char *buf, int n, XKeySym *ks, void *estado);
extern XCursor XCreateFontCursor(Display *dpy, unsigned forma);
extern int XDefineCursor(Display *dpy, XWindowId v, XCursor cursor);
extern int XFreeCursor(Display *dpy, XCursor cursor);

static Display *x11_dpy = NULL;
static XWindowId x11_win = 0;
static XGc x11_gc = 0;
static XImage *x11_img = NULL;
static XAtom x11_wm_delete = 0;
static XCursor x11_cursor_flecha = 0, x11_cursor_texto = 0;

static int forja_ui_crear_dib(void) {
    if (!forja_ui.datos) {
        forja_ui.datos = calloc((size_t)forja_ui.ancho_px * (size_t)forja_ui.alto_px * 4u, 1);
    }
    return forja_ui.datos ? 1 : 0;
}

static int forja_ui_crear_ventana(const char *titulo) {
    x11_dpy = XOpenDisplay(NULL);
    if (!x11_dpy) return 0;
    int scr = XDefaultScreen(x11_dpy);
    x11_win = XCreateSimpleWindow(x11_dpy, XRootWindow(x11_dpy, scr), 0, 0,
        (unsigned)forja_ui.ancho, (unsigned)forja_ui.alto, 0, 0, 0);
    if (!x11_win) { XCloseDisplay(x11_dpy); x11_dpy = NULL; return 0; }
    XStoreName(x11_dpy, x11_win, titulo ? titulo : "Forja UI");
    x11_wm_delete = XInternAtom(x11_dpy, "WM_DELETE_WINDOW", 0);
    if (x11_wm_delete) XSetWMProtocols(x11_dpy, x11_win, &x11_wm_delete, 1);
    long mascara = (1L << 0)  /* KeyPressMask */
        | (1L << 2) | (1L << 3)  /* ButtonPress/ReleaseMask */
        | (1L << 6)  /* PointerMotionMask */
        | (1L << 15)  /* ExposureMask */
        | (1L << 17)  /* StructureNotifyMask */
        | (1L << 21);  /* FocusChangeMask */
    XSelectInput(x11_dpy, x11_win, mascara);
    x11_gc = XCreateGC(x11_dpy, x11_win, 0, NULL);
    x11_cursor_flecha = XCreateFontCursor(x11_dpy, 68);   /* XC_left_ptr */
    x11_cursor_texto = XCreateFontCursor(x11_dpy, 152);   /* XC_xterm */
    if (forja_ui.datos) {
        x11_img = XCreateImage(x11_dpy, XDefaultVisual(x11_dpy, scr),
            (unsigned)XDefaultDepth(x11_dpy, scr), 2 /* ZPixmap */, 0,
            (char *)forja_ui.datos, (unsigned)forja_ui.ancho_px, (unsigned)forja_ui.alto_px,
            32, (int)(forja_ui.ancho_px * 4));
    }
    XMapWindow(x11_dpy, x11_win);
    if (x11_cursor_flecha) XDefineCursor(x11_dpy, x11_win, x11_cursor_flecha);
    XSync(x11_dpy, 0);
    forja_ui.ventana = (void *)x11_win;
    forja_ui.con_ventana = 1;
    return 1;
}

static void forja_ui_redimensionar(int64_t nw, int64_t nh) {
    if (nw <= 0 || nh <= 0) return;
    if (nw == forja_ui.ancho && nh == forja_ui.alto) return;
    forja_ui.ancho = nw;
    forja_ui.alto = nh;
    forja_ui.ancho_px = nw;
    forja_ui.alto_px = nh;
    if (x11_img) {
        XDestroyImage(x11_img);
        x11_img = NULL;
        forja_ui.datos = NULL;
    } else if (forja_ui.datos) {
        free(forja_ui.datos);
        forja_ui.datos = NULL;
    }
    forja_ui_crear_dib();
    if (x11_dpy && forja_ui.datos) {
        int scr = XDefaultScreen(x11_dpy);
        x11_img = XCreateImage(x11_dpy, XDefaultVisual(x11_dpy, scr),
            (unsigned)XDefaultDepth(x11_dpy, scr), 2, 0, (char *)forja_ui.datos,
            (unsigned)nw, (unsigned)nh, 32, (int)(nw * 4));
        if (x11_win) XResizeWindow(x11_dpy, x11_win, (unsigned)nw, (unsigned)nh);
    }
    forja_ui.prev_valido = 0;
}

static void forja_ui_presentar_rect(int x0, int y0, int x1, int y1) {
    if (!forja_ui.con_ventana || !x11_dpy || !x11_img) return;
    if (x1 > (int)forja_ui.ancho) x1 = (int)forja_ui.ancho;
    if (y1 > (int)forja_ui.alto) y1 = (int)forja_ui.alto;
    if (x0 < 0) x0 = 0;
    if (y0 < 0) y0 = 0;
    if (x0 >= x1 || y0 >= y1) return;
    XPutImage(x11_dpy, x11_win, x11_gc, x11_img, x0, y0, x0, y0,
              (unsigned)(x1 - x0), (unsigned)(y1 - y0));
    XFlush(x11_dpy);
}

static void forja_ui_bombear(void) {
    if (!forja_ui.con_ventana || !x11_dpy) return;
    while (XPending(x11_dpy) > 0) {
        ForjaXEvent ev;
        memset(&ev, 0, sizeof ev);
        XNextEvent(x11_dpy, &ev);
        int tipo = ev.any.type;
        if (tipo == 2) { /* KeyPress */
            char buf[16];
            XKeySym ks = 0;
            int n = XLookupString(&ev.key, buf, (int)sizeof buf, &ks, NULL);
            for (int i = 0; i < n; i++) {
                unsigned char ch = (unsigned char)buf[i];
                if ((ch >= 32 && ch < 127) || ch == 8 || ch == 13 || ch == 10) {
                    if (forja_ui.teclas_n < FORJA_UI_MAX_TECLAS) {
                        forja_ui.teclas[forja_ui.teclas_n++] = (int)ch;
                    }
                }
            }
        } else if (tipo == 4) { /* ButtonPress */
            forja_ui.mx = (double)ev.button.x;
            forja_ui.my = (double)ev.button.y;
            if (ev.button.button == 1) {
                forja_ui.pulsado = 1;
                forja_ui.recien_pulsado = 1;
                XSetInputFocus(x11_dpy, x11_win, 1, 0);
            }
        } else if (tipo == 5) { /* ButtonRelease */
            forja_ui.mx = (double)ev.button.x;
            forja_ui.my = (double)ev.button.y;
            if (ev.button.button == 1) {
                forja_ui.pulsado = 0;
                forja_ui.recien_soltado = 1;
            }
        } else if (tipo == 6) { /* MotionNotify */
            forja_ui.mx = (double)ev.motion.x;
            forja_ui.my = (double)ev.motion.y;
        } else if (tipo == 12) { /* Expose: ya es visible, se puede dar foco */
            XSetInputFocus(x11_dpy, x11_win, 1, 0);
            forja_ui.prev_valido = 0;
        } else if (tipo == 22) { /* ConfigureNotify */
            if (ev.configure.width > 0 && ev.configure.height > 0
                && (ev.configure.width != (int)forja_ui.ancho
                    || ev.configure.height != (int)forja_ui.alto)) {
                forja_ui_redimensionar(ev.configure.width, ev.configure.height);
            }
        } else if (tipo == 33) { /* ClientMessage */
            if ((XAtom)ev.client.data.l[0] == x11_wm_delete) forja_ui.cerrada = 1;
        } else if (tipo == 17) { /* DestroyNotify */
            forja_ui.cerrada = 1;
        }
    }
}

#elif defined(__APPLE__)
/* Ventana Cocoa (debe compilarse como Objective-C, archivo .m). */
#import <Cocoa/Cocoa.h>
#import <CoreGraphics/CoreGraphics.h>

static NSWindow *g_mac_win = nil;
static NSObject *g_mac_del = nil;
static CGImageRef g_mac_img = NULL;

@class ForjaUiVista;
static ForjaUiVista *forja_mac_vista = nil;
static void forja_ui_redimensionar(int64_t nw, int64_t nh);
static void forja_mac_actualizar_img(void);
static void forja_ui_empujar_tecla(int ch);
static void forja_mac_mouse(NSEvent *e, int tipo);

@interface ForjaUiVista : NSView
@property (nonatomic, assign) CGImageRef imagen;
@end

@implementation ForjaUiVista
- (BOOL)isFlipped { return YES; }
- (BOOL)acceptsFirstResponder { return YES; }
- (void)drawRect:(NSRect)dirty {
    (void)dirty;
    if (!self.imagen) return;
    CGContextRef ctx = [[NSGraphicsContext currentContext] CGContext];
    if (!ctx) return;
    CGFloat h = self.bounds.size.height;
    CGContextSaveGState(ctx);
    CGContextTranslateCTM(ctx, 0, h);
    CGContextScaleCTM(ctx, 1, -1);
    CGContextSetInterpolationQuality(ctx, kCGInterpolationNone);
    CGContextDrawImage(ctx, CGRectMake(0, 0, self.bounds.size.width, self.bounds.size.height), self.imagen);
    CGContextRestoreGState(ctx);
}
- (void)mouseDown:(NSEvent *)e {
    forja_mac_mouse(e, 1);
    [self.window makeFirstResponder:self];
}
- (void)mouseUp:(NSEvent *)e { forja_mac_mouse(e, 2); }
- (void)mouseMoved:(NSEvent *)e { forja_mac_mouse(e, 0); }
- (void)mouseDragged:(NSEvent *)e { forja_mac_mouse(e, 0); }
- (void)keyDown:(NSEvent *)e {
    unsigned short kc = [e keyCode];
    if (kc == 51) { forja_ui_empujar_tecla(8); return; }
    if (kc == 36 || kc == 76) { forja_ui_empujar_tecla(13); return; }
    const char *s = [[e characters] UTF8String];
    if (!s) return;
    for (; *s; s++) {
        unsigned char ch = (unsigned char)*s;
        if (ch >= 32 && ch < 127) forja_ui_empujar_tecla((int)ch);
    }
}
@end

static void forja_ui_empujar_tecla(int ch) {
    if (forja_ui.teclas_n < FORJA_UI_MAX_TECLAS) forja_ui.teclas[forja_ui.teclas_n++] = ch;
}

static void forja_mac_mouse(NSEvent *e, int tipo) {
    NSPoint p = [forja_mac_vista convertPoint:[e locationInWindow] fromView:nil];
    forja_ui.mx = (double)p.x;
    forja_ui.my = (double)p.y;
    if (tipo == 1) { forja_ui.pulsado = 1; forja_ui.recien_pulsado = 1; }
    else if (tipo == 2) { forja_ui.pulsado = 0; forja_ui.recien_soltado = 1; }
}

@interface ForjaUiDelegado : NSObject <NSWindowDelegate>
@end
@implementation ForjaUiDelegado
- (void)windowWillClose:(NSNotification *)n {
    (void)n;
    forja_ui.cerrada = 1;
}
- (void)windowDidResize:(NSNotification *)n {
    NSWindow *w = [n object];
    NSRect b = [[w contentView] bounds];
    if (b.size.width > 0 && b.size.height > 0) {
        forja_ui_redimensionar((int64_t)b.size.width, (int64_t)b.size.height);
    }
}
- (void)windowDidBecomeKey:(NSNotification *)n {
    (void)n;
    if (forja_mac_vista) [[forja_mac_vista window] makeFirstResponder:forja_mac_vista];
}
@end

static void forja_mac_actualizar_img(void) {
    if (g_mac_img) { CGImageRelease(g_mac_img); g_mac_img = NULL; }
    forja_mac_vista.imagen = NULL;
    if (!forja_ui.datos || forja_ui.ancho_px <= 0 || forja_ui.alto_px <= 0) return;
    CGColorSpaceRef cs = CGColorSpaceCreateDeviceRGB();
    CGDataProviderRef prov = CGDataProviderCreateWithData(NULL, forja_ui.datos,
        (size_t)forja_ui.ancho_px * (size_t)forja_ui.alto_px * 4u, NULL);
    g_mac_img = CGImageCreate((size_t)forja_ui.ancho_px, (size_t)forja_ui.alto_px, 8, 32,
        (size_t)forja_ui.ancho_px * 4u, cs,
        kCGImageAlphaNoneSkipFirst | kCGBitmapByteOrder32Little,
        prov, NULL, false, kCGRenderingIntentDefault);
    CGDataProviderRelease(prov);
    CGColorSpaceRelease(cs);
    forja_mac_vista.imagen = g_mac_img;
    [forja_mac_vista setNeedsDisplay:YES];
}

static int forja_ui_crear_dib(void) {
    if (!forja_ui.datos) {
        forja_ui.datos = calloc((size_t)forja_ui.ancho_px * (size_t)forja_ui.alto_px * 4u, 1);
    }
    return forja_ui.datos ? 1 : 0;
}

static int forja_ui_crear_ventana(const char *titulo) {
    @autoreleasepool {
        NSApplication *app = [NSApplication sharedApplication];
        [app setActivationPolicy:NSApplicationActivationPolicyRegular];
        [app finishLaunching];
        NSRect rect = NSMakeRect(0, 0, (CGFloat)forja_ui.ancho, (CGFloat)forja_ui.alto);
        NSWindowStyleMask estilo = NSWindowStyleMaskTitled | NSWindowStyleMaskClosable
            | NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable;
        g_mac_win = [[NSWindow alloc] initWithContentRect:rect styleMask:estilo
            backing:NSBackingStoreBuffered defer:NO];
        if (!g_mac_win) return 0;
        const char *t = titulo ? titulo : "Forja UI";
        [g_mac_win setTitle:[NSString stringWithUTF8String:t]];
        [g_mac_win setReleasedWhenClosed:NO];
        ForjaUiVista *v = [[ForjaUiVista alloc] initWithFrame:rect];
        forja_mac_vista = v;
        ForjaUiDelegado *d = [[ForjaUiDelegado alloc] init];
        g_mac_del = d;
        [g_mac_win setDelegate:d];
        [g_mac_win setContentView:v];
        [g_mac_win setAcceptsMouseMovedEvents:YES];
        [g_mac_win makeKeyAndOrderFront:nil];
        [app activateIgnoringOtherApps:YES];
        [g_mac_win makeFirstResponder:v];
        forja_ui.ventana = (void *)g_mac_win;
        forja_ui.con_ventana = 1;
        forja_mac_actualizar_img();
    }
    return 1;
}

static void forja_ui_redimensionar(int64_t nw, int64_t nh) {
    if (nw <= 0 || nh <= 0) return;
    if (nw == forja_ui.ancho && nh == forja_ui.alto) return;
    forja_ui.ancho = nw;
    forja_ui.alto = nh;
    forja_ui.ancho_px = nw;
    forja_ui.alto_px = nh;
    if (g_mac_img) { CGImageRelease(g_mac_img); g_mac_img = NULL; }
    forja_mac_vista.imagen = NULL;
    free(forja_ui.datos);
    forja_ui.datos = calloc((size_t)forja_ui.ancho_px * (size_t)forja_ui.alto_px * 4u, 1);
    forja_mac_actualizar_img();
    forja_ui.prev_valido = 0;
}

static void forja_ui_presentar_rect(int x0, int y0, int x1, int y1) {
    if (!forja_ui.con_ventana || !forja_mac_vista || !forja_ui.datos) return;
    if (x1 > (int)forja_ui.ancho) x1 = (int)forja_ui.ancho;
    if (y1 > (int)forja_ui.alto) y1 = (int)forja_ui.alto;
    if (x0 < 0) x0 = 0;
    if (y0 < 0) y0 = 0;
    if (x0 >= x1 || y0 >= y1) return;
    @autoreleasepool {
        [forja_mac_vista setNeedsDisplayInRect:NSMakeRect(x0, y0, x1 - x0, y1 - y0)];
        [forja_mac_vista displayIfNeeded];
    }
}

static void forja_ui_bombear(void) {
    if (!forja_ui.con_ventana) return;
    @autoreleasepool {
        for (;;) {
            NSEvent *e = [[NSApplication sharedApplication]
                nextEventMatchingMask:NSEventMaskAny
                untilDate:[NSDate distantPast] inMode:NSDefaultRunLoopMode dequeue:YES];
            if (!e) break;
            [[NSApplication sharedApplication] sendEvent:e];
        }
        [[NSApplication sharedApplication] updateWindows];
    }
}

static void forja_ui_mac_cerrar(void) {
    if (g_mac_img) { CGImageRelease(g_mac_img); g_mac_img = NULL; }
    if (forja_mac_vista) {
        forja_mac_vista.imagen = NULL;
        if (g_mac_win) [g_mac_win setContentView:nil];
        [forja_mac_vista release];
        forja_mac_vista = nil;
    }
    if (g_mac_win) {
        [g_mac_win setDelegate:nil];
        [g_mac_win close];
        [g_mac_win release];
        g_mac_win = nil;
    }
    if (g_mac_del) { [g_mac_del release]; g_mac_del = nil; }
    if (forja_ui.datos) { free(forja_ui.datos); forja_ui.datos = NULL; }
}

#else
/* Plataforma sin ventana nativa: sólo headless (capturas/BMP y pruebas). */
static int forja_ui_crear_dib(void) {
    if (!forja_ui.datos) {
        forja_ui.datos = calloc((size_t)forja_ui.ancho_px * (size_t)forja_ui.alto_px * 4u, 1);
    }
    return forja_ui.datos ? 1 : 0;
}
static int forja_ui_crear_ventana(const char *titulo) { (void)titulo; return 0; }
static void forja_ui_bombear(void) {}
static void forja_ui_presentar_rect(int x0, int y0, int x1, int y1) {
    (void)x0; (void)y0; (void)x1; (void)y1;
}
#endif

/* ── layout: columna con borde derecho, filas y celdas ─────────────────── */
static double forja_ui_ancho_region(void) {
    double util = forja_ui.borde_der - forja_ui.lx;
    return util > 0 ? util : 0;
}

/* Ancho del widget ancho actual: toda la columna si no hay fila, o la celda. */
static double forja_ui_ancho_util(void) {
    if (forja_ui.en_fila && (forja_ui.fila_columnas > 0 || forja_ui.fila_min > 0.0)) {
        return forja_ui.celda_w;
    }
    return forja_ui_ancho_region();
}

static int forja_ui_en_celdas(void) {
    return forja_ui.en_fila > 0 && (forja_ui.fila_columnas > 0 || forja_ui.fila_min > 0.0);
}

/* Calcula el ancho de celda y envuelve a otra fila si ya no cabe. */
static void forja_ui_preparar_celda(void) {
    if (!forja_ui.en_fila) {
        forja_ui.celda_w = forja_ui_ancho_region();
        return;
    }
    ForjaUiEstilo *e = forja_ui_estilo();
    double total = forja_ui_ancho_region();
    int64_t n = forja_ui.fila_columnas;
    if (n <= 0 && forja_ui.fila_min > 0.0) {
        double paso = forja_ui.fila_min + (double)e->espacio;
        n = (int64_t)((total + (double)e->espacio) / paso);
        if (n < 1) n = 1;
    }
    if (n <= 0) {
        forja_ui.celda_w = total;
        return;
    }
    double w = (total - (double)(n - 1) * (double)e->espacio) / (double)n;
    if (w < 1.0) w = 1.0;
    if (forja_ui.fila_x + w > forja_ui.lx + total + 0.5 && forja_ui.fila_x > forja_ui.lx + 0.5) {
        forja_ui.ly = forja_ui.fila_y + forja_ui.fila_alto + (double)e->espacio;
        forja_ui.fila_y = forja_ui.ly;
        forja_ui.fila_x = forja_ui.lx;
        forja_ui.fila_alto = 0.0;
    }
    forja_ui.celda_w = w;
}

static double forja_ui_natural_x(double w) {
    ForjaUiEstilo *e = forja_ui_estilo();
    if (!forja_ui.en_fila) return forja_ui.lx;
    forja_ui_preparar_celda();
    if (forja_ui_en_celdas()) {
        double x = forja_ui.fila_x;
        forja_ui.fila_x += forja_ui.celda_w + (double)e->espacio;
        return x;
    }
    /* Fila de flujo: ancho natural y envuelve si ya no entra. */
    double x = forja_ui.fila_x;
    if (x + w > forja_ui.borde_der + 0.5 && x > forja_ui.lx + 0.5) {
        forja_ui.ly = forja_ui.fila_y + forja_ui.fila_alto + (double)e->espacio;
        forja_ui.fila_y = forja_ui.ly;
        forja_ui.fila_x = forja_ui.lx;
        forja_ui.fila_alto = 0.0;
        x = forja_ui.fila_x;
    }
    forja_ui.fila_x += w + (double)e->espacio;
    return x;
}

/* Widget que ocupa el ancho de la celda (o de la columna). */
static double forja_ui_ancha_x(double *w) {
    ForjaUiEstilo *e = forja_ui_estilo();
    if (!forja_ui.en_fila) {
        *w = forja_ui_ancho_region();
        return forja_ui.lx;
    }
    forja_ui_preparar_celda();
    double x = forja_ui.fila_x;
    if (forja_ui_en_celdas()) {
        *w = forja_ui.celda_w;
    } else {
        *w = forja_ui.lx + forja_ui_ancho_region() - x;
        if (*w < 1.0) *w = 1.0;
    }
    forja_ui.fila_x += *w + (double)e->espacio;
    return x;
}

static double forja_ui_alto_rect(void) {
    return (double)forja_ui_estilo()->tam_texto + 2.0 * (double)forja_ui_estilo()->padding;
}

static void forja_ui_avanzar(double alto) {
    ForjaUiEstilo *e = forja_ui_estilo();
    if (forja_ui.en_fila) {
        forja_ui.fila_alto = alto > forja_ui.fila_alto ? alto : forja_ui.fila_alto;
        return;
    }
    forja_ui.ly += alto + (double)e->espacio;
}

static int forja_ui_hover(double x, double y, double w, double h) {
    if (forja_ui.clip_layout_activo) {
        if (forja_ui.mx < (double)forja_ui.clip_layout_x0
            || forja_ui.mx >= (double)forja_ui.clip_layout_x1
            || forja_ui.my < (double)forja_ui.clip_layout_y0
            || forja_ui.my >= (double)forja_ui.clip_layout_y1) return 0;
    }
    return forja_ui.mx >= x && forja_ui.mx < x + w && forja_ui.my >= y && forja_ui.my < y + h;
}

static ForjaUiCampo *forja_ui_campo_de(int64_t id, const char *etiqueta) {
    char clave[64];
    snprintf(clave, sizeof clave, "%s", etiqueta ? etiqueta : "");
    for (int i = 0; i < forja_ui.campos_n; i++) {
        if (forja_ui.campos[i].id == id && strcmp(forja_ui.campos[i].etiqueta, clave) == 0) {
            return &forja_ui.campos[i];
        }
    }
    if (forja_ui.campos_n < FORJA_UI_MAX_CAMPOS) {
        ForjaUiCampo *c = &forja_ui.campos[forja_ui.campos_n++];
        memset(c, 0, sizeof *c);
        c->id = id;
        snprintf(c->etiqueta, sizeof c->etiqueta, "%s", clave);
        return c;
    }
    return NULL;
}

static int forja_ui_clic(int64_t id, double x, double y, double w, double h) {
    int hover = forja_ui_hover(x, y, w, h);
    int click = 0;
    if (forja_ui.recien_pulsado && hover) forja_ui.activo_widget = id;
    if (forja_ui.recien_soltado && forja_ui.activo_widget == id) {
        if (hover) click = 1;
        forja_ui.activo_widget = 0;
    }
    return click;
}

/* ── ciclo de vida ──────────────────────────────────────────────────────── */
int64_t forja_ui_iniciar(const char *titulo, int64_t ancho, int64_t alto) {
    memset(&forja_ui, 0, sizeof forja_ui);
    forja_ui.ancho = ancho > 0 ? ancho : 800;
    forja_ui.alto = alto > 0 ? alto : 600;
    forja_ui.escala_x = 1.0;
    forja_ui.escala_y = 1.0;
    forja_ui.ancho_px = forja_ui.ancho;
    forja_ui.alto_px = forja_ui.alto;
    const char *esc_env = getenv("FORJA_UI_ESCALA");
    if (esc_env && esc_env[0]) {
        double f = atof(esc_env);
        if (f >= 0.25 && f <= 8.0) {
            forja_ui.escala_x = f;
            forja_ui.escala_y = f;
            forja_ui.ancho_px = (int64_t)((double)forja_ui.ancho * f + 0.5);
            forja_ui.alto_px = (int64_t)((double)forja_ui.alto * f + 0.5);
            if (forja_ui.ancho_px < 1) forja_ui.ancho_px = 1;
            if (forja_ui.alto_px < 1) forja_ui.alto_px = 1;
        }
    }
    forja_ui.estilos_n = 1;
    forja_ui_estilo_base(&forja_ui.estilos[0]);
    const char *hl = getenv("FORJA_UI_HEADLESS");
    forja_ui.headless = hl && hl[0] == '1' && hl[1] == '\0';
    const char *fl = getenv("FORJA_UI_FRAMES");
    forja_ui.frames_limite = fl && fl[0] ? atoll(fl) : 0;
    const char *sc = getenv("FORJA_UI_SIN_CACHE");
    forja_ui.sin_cache = sc && sc[0] == '1' && sc[1] == '\0';
    if (forja_ui.headless) {
        forja_ui.activa = 1;
        forja_ui_crear_dib();
        return 1;
    }
    if (!forja_ui_crear_dib()) { forja_ui.activa = 0; return 0; }
    if (!forja_ui_crear_ventana(titulo)) {
        forja_ui.activa = 0;
        return 0;
    }
    forja_ui.activa = 1;
    return 1;
}

int64_t forja_ui_abierta(void) {
    if (!forja_ui.activa || forja_ui.cerrada) return 0;
    if (forja_ui.frames_limite > 0 && forja_ui.frames >= forja_ui.frames_limite) return 0;
    return 1;
}

void forja_ui_cerrar(void) {
    forja_ui.cerrada = 1;
#ifdef _WIN32
    if (forja_ui.con_ventana && forja_ui.ventana) {
        DestroyWindow((HWND)forja_ui.ventana);
        forja_ui.ventana = NULL;
    }
    if (forja_ui.ast_dc) DeleteDC((HDC)forja_ui.ast_dc);
    if (forja_ui.ast_bmp) DeleteObject((HGDIOBJ)forja_ui.ast_bmp);
    forja_ui.ast_dc = NULL;
    forja_ui.ast_bmp = NULL;
    forja_ui.ast_bits = NULL;
#elif defined(__ANDROID__)
    forja_android_cerrar_impl();
    if (forja_ui.datos) {
        free(forja_ui.datos);
        forja_ui.datos = NULL;
    }
    forja_ui.ventana = NULL;
#elif defined(__linux__)
    if (x11_img) {
        XDestroyImage(x11_img);
        x11_img = NULL;
        forja_ui.datos = NULL;
    } else if (forja_ui.datos) {
        free(forja_ui.datos);
        forja_ui.datos = NULL;
    }
    if (x11_dpy) {
        if (x11_gc) XFreeGC(x11_dpy, x11_gc);
        if (x11_cursor_flecha) XFreeCursor(x11_dpy, x11_cursor_flecha);
        if (x11_cursor_texto) XFreeCursor(x11_dpy, x11_cursor_texto);
        if (x11_win) XDestroyWindow(x11_dpy, x11_win);
        XCloseDisplay(x11_dpy);
    }
    x11_dpy = NULL;
    x11_win = 0;
    x11_gc = 0;
    x11_cursor_flecha = 0;
    x11_cursor_texto = 0;
    forja_ui.ventana = NULL;
#elif defined(__APPLE__)
    forja_ui_mac_cerrar();
    forja_ui.ventana = NULL;
#else
    if (forja_ui.datos) {
        free(forja_ui.datos);
        forja_ui.datos = NULL;
    }
    forja_ui.ventana = NULL;
#endif
    for (int i = 0; i < forja_ui.imagenes_n; i++) {
        free(forja_ui.imagenes[i].px);
        forja_ui.imagenes[i].px = NULL;
    }
    forja_ui.imagenes_n = 0;
    free(forja_ui.lista.ops);
    free(forja_ui.lista.pool);
    free(forja_ui.prev.ops);
    free(forja_ui.prev.pool);
    memset(&forja_ui.lista, 0, sizeof forja_ui.lista);
    memset(&forja_ui.prev, 0, sizeof forja_ui.prev);
    for (int i = 0; i < forja_ui.fuentes_n; i++) {
        free(forja_ui.fuentes[i].mapa);
        forja_ui.fuentes[i].mapa = NULL;
#ifdef _WIN32
        if (forja_ui.fuentes[i].h) DeleteObject((HGDIOBJ)forja_ui.fuentes[i].h);
#else
        free(forja_ui.fuentes[i].h);
#endif
        forja_ui.fuentes[i].h = NULL;
    }
    forja_ui.fuentes_n = 0;
    forja_ui.prev_valido = 0;
    forja_ui.activa = 0;
}

static void forja_ui_resolver_desplegable(void) {
    forja_ui.selector_pendiente_id = 0;
    if (!forja_ui.selector_abierto || !forja_ui.recien_pulsado) return;
    double alto_total = (double)forja_ui.selector_alto;
    double x = forja_ui.selector_x, y = forja_ui.selector_y;
    if (forja_ui.mx >= x && forja_ui.mx < x + forja_ui.selector_w
        && forja_ui.my >= y && forja_ui.my < y + alto_total && forja_ui.selector_item_h > 0) {
        int64_t k = (int64_t)((forja_ui.my - y) / (double)forja_ui.selector_item_h);
        if (k >= 0 && k < forja_ui.selector_n) {
            forja_ui.selector_pendiente_id = forja_ui.selector_abierto;
            forja_ui.selector_pendiente_indice = k;
        }
    }
    forja_ui.selector_abierto = 0;
}

void forja_ui_cuadro(void) {
    forja_ui_bombear();
    forja_ui_resolver_desplegable();
    forja_ui.inicio_ms = forja_ui_ahora_ms();
    forja_ui.lista.n = 0;
    forja_ui.lista.pool_usado = 0;
    forja_ui.id_siguiente = 0;
    forja_ui.cursor_texto = 0;
    ForjaUiEstilo *e = forja_ui_estilo();
    forja_ui.lx = (double)e->padding;
    forja_ui.ly = (double)e->padding;
    forja_ui.borde_der = (double)forja_ui.ancho - (double)e->padding;
    forja_ui.en_fila = 0;
    forja_ui.fila_columnas = 0;
    forja_ui.fila_min = 0.0;
    forja_ui.pila_n = 0;
    forja_ui.tarjeta_contador = 0;
    forja_ui.clip_layout_activo = 0;
    forja_ui.scroll_n = 0;
    forja_ui_llenar(0, 0, (double)forja_ui.ancho, (double)forja_ui.alto, e->fondo);
}

/* Acota el borde derecho de la columna a `px` desde el cursor actual. */
void forja_ui_limitar_ancho(double px) {
    ForjaUiEstilo *e = forja_ui_estilo();
    double max = (double)forja_ui.ancho - (double)e->padding;
    if (px <= 0.0) {
        forja_ui.borde_der = max;
    } else {
        double tope = forja_ui.lx + px;
        forja_ui.borde_der = tope < max ? tope : max;
    }
}

/* Centra una columna de ancho `ancho` en la ventana (se reinicia cada cuadro). */
void forja_ui_centrar(double ancho) {
    ForjaUiEstilo *e = forja_ui_estilo();
    if (ancho <= 0.0) return;
    double max = (double)forja_ui.ancho - 2.0 * (double)e->padding;
    if (max < 1.0) max = 1.0;
    if (ancho > max) ancho = max;
    forja_ui.lx = (double)e->padding + (max - ancho) / 2.0;
    forja_ui.borde_der = forja_ui.lx + ancho;
}

/* Contenedor con desplazamiento vertical (rueda/táctil): ocupa el alto
 * restante del cuadro y recorta el contenido a su viewport. */
void forja_ui_desplazable(void) {
    ForjaUiEstilo *e = forja_ui_estilo();
    int64_t id = ++forja_ui.id_siguiente;
    double x = forja_ui.lx;
    double ancho = forja_ui_ancho_region();
    double y0 = forja_ui.ly;
    double y1 = (double)forja_ui.alto - (double)e->padding;
    if (y1 - y0 < 60.0) y1 = y0 + 60.0;
    if (forja_ui.scroll_id_prev != id) {
        forja_ui.scroll_id_prev = id;
        forja_ui.scroll_offset = 0.0;
        forja_ui.scroll_content_h = 0.0;
    }
    int dentro = forja_ui.mx >= x && forja_ui.mx < x + ancho
        && forja_ui.my >= y0 && forja_ui.my < y1;
    if (forja_ui.recien_pulsado && dentro) {
        forja_ui.scroll_candidato = 1;
        forja_ui.scroll_arrastrando = 0;
        forja_ui.scroll_press_y = forja_ui.my;
        forja_ui.scroll_press_offset = forja_ui.scroll_offset;
    }
    if (!forja_ui.pulsado) {
        forja_ui.scroll_candidato = 0;
        forja_ui.scroll_arrastrando = 0;
    }
    if (forja_ui.scroll_candidato && forja_ui.pulsado && !forja_ui.scroll_arrastrando
        && fabs(forja_ui.my - forja_ui.scroll_press_y) > 6.0) {
        forja_ui.scroll_arrastrando = 1;
        forja_ui.activo_widget = 0;
        forja_ui.arrastre_widget = 0;
    }
    if (forja_ui.scroll_arrastrando && forja_ui.pulsado) {
        forja_ui.scroll_offset = forja_ui.scroll_press_offset
            - (forja_ui.my - forja_ui.scroll_press_y);
    }
    double maxoff = forja_ui.scroll_content_h - (y1 - y0);
    if (maxoff < 0.0) maxoff = 0.0;
    if (forja_ui.scroll_offset > maxoff) forja_ui.scroll_offset = maxoff;
    if (forja_ui.scroll_offset < 0.0) forja_ui.scroll_offset = 0.0;

    if (forja_ui.scroll_n < 4) {
        int n = forja_ui.scroll_n++;
        forja_ui.scroll_stack_ly[n] = forja_ui.ly;
        forja_ui.scroll_stack_offset[n] = forja_ui.scroll_offset;
        forja_ui.scroll_stack_view_y1[n] = y1;
        forja_ui.scroll_stack_clip_activo[n] = forja_ui.clip_layout_activo;
        forja_ui.scroll_stack_clip_x0[n] = forja_ui.clip_layout_x0;
        forja_ui.scroll_stack_clip_y0[n] = forja_ui.clip_layout_y0;
        forja_ui.scroll_stack_clip_x1[n] = forja_ui.clip_layout_x1;
        forja_ui.scroll_stack_clip_y1[n] = forja_ui.clip_layout_y1;
    }
    forja_ui.scroll_view_x0 = x;
    forja_ui.scroll_view_y0 = y0;
    forja_ui.scroll_view_x1 = x + ancho;
    forja_ui.scroll_view_y1 = y1;
    forja_ui.clip_layout_activo = 1;
    forja_ui.clip_layout_x0 = (int)floor(x);
    forja_ui.clip_layout_y0 = (int)floor(y0);
    forja_ui.clip_layout_x1 = (int)ceil(x + ancho);
    forja_ui.clip_layout_y1 = (int)ceil(y1);
    forja_ui.ly = y0 - forja_ui.scroll_offset;
    forja_ui.en_fila = 0;
    forja_ui.fila_columnas = 0;
    forja_ui.fila_min = 0.0;
}

void forja_ui_fin_desplazable(void) {
    ForjaUiEstilo *e = forja_ui_estilo();
    double y0 = forja_ui.scroll_view_y0;
    double y1 = forja_ui.scroll_view_y1;
    double contenido = forja_ui.ly - y0 + forja_ui.scroll_offset;
    if (contenido < 0.0) contenido = 0.0;
    forja_ui.scroll_content_h = contenido;
    double maxoff = contenido - (y1 - y0);
    if (maxoff < 0.0) maxoff = 0.0;
    if (forja_ui.scroll_offset > maxoff) forja_ui.scroll_offset = maxoff;
    if (forja_ui.scroll_offset < 0.0) forja_ui.scroll_offset = 0.0;
    if (forja_ui.scroll_n > 0) {
        int n = --forja_ui.scroll_n;
        forja_ui.clip_layout_activo = forja_ui.scroll_stack_clip_activo[n];
        forja_ui.clip_layout_x0 = forja_ui.scroll_stack_clip_x0[n];
        forja_ui.clip_layout_y0 = forja_ui.scroll_stack_clip_y0[n];
        forja_ui.clip_layout_x1 = forja_ui.scroll_stack_clip_x1[n];
        forja_ui.clip_layout_y1 = forja_ui.scroll_stack_clip_y1[n];
    } else {
        forja_ui.clip_layout_activo = 0;
    }
    forja_ui.ly = y1 + (double)e->espacio;
    forja_ui.en_fila = 0;
    forja_ui.fila_columnas = 0;
    forja_ui.fila_min = 0.0;
}

/* Dibuja una imagen (jpg/png/bmp) escalada. `ancho` 0 = ancho de la celda o
 * columna; `alto` 0 = proporcional al ancho. Devuelve falso si no se pudo
 * decodificar (no consume layout). */
int64_t forja_ui_imagen(const char *ruta, double ancho, double alto) {
    const char *t = ruta ? ruta : "";
    ForjaUiImagen *im = forja_ui_imagen_cargar(t);
    if (!im) return 0;
    double w;
    double x;
    if (ancho > 0.0) {
        w = ancho;
        x = forja_ui_natural_x(w);
    } else {
        x = forja_ui_ancha_x(&w);
    }
    double h = alto > 0.0 ? alto : (w * (double)im->alto / (double)im->ancho);
    if (h < 1.0) h = 1.0;
    int len = (int)strlen(t);
    ForjaUiOp *op = forja_ui_op(OP_IMAGEN);
    if (op) {
        int off = forja_ui_guardar_texto(t, len);
        if (off < 0) {
            forja_ui.lista.n--;
        } else {
            op->x = x;
            op->y = forja_ui.ly;
            op->w = w;
            op->h = h;
            op->txt_off = off;
            op->txt_len = len;
        }
    }
    forja_ui_avanzar(h);
    return 1;
}

static void forja_ui_capturar(const char *ruta) {
    if (!ruta || !ruta[0] || !forja_ui.datos) return;
    FILE *f = fopen(ruta, "wb");
    if (!f) return;
    int64_t ancho = forja_ui.ancho_px, alto = forja_ui.alto_px;
    uint32_t tam_imagen = (uint32_t)(ancho * alto * 4);
    unsigned char cabecera[54];
    memset(cabecera, 0, sizeof cabecera);
    cabecera[0] = 'B';
    cabecera[1] = 'M';
    uint32_t total = 54 + tam_imagen;
    memcpy(cabecera + 2, &total, 4);
    uint32_t off = 54;
    memcpy(cabecera + 10, &off, 4);
    uint32_t tam_info = 40;
    memcpy(cabecera + 14, &tam_info, 4);
    int32_t w = (int32_t)ancho;
    int32_t h = -(int32_t)alto;
    memcpy(cabecera + 18, &w, 4);
    memcpy(cabecera + 22, &h, 4);
    uint16_t planos = 1;
    memcpy(cabecera + 26, &planos, 2);
    uint16_t bpp = 32;
    memcpy(cabecera + 28, &bpp, 2);
    fwrite(cabecera, 1, sizeof cabecera, f);
    fwrite(forja_ui.datos, 1, tam_imagen, f);
    fclose(f);
}

/* ── lectura de arreglos Forja (los primitivos reciben `ptr` al ForjaArreglo) */
static const char *forja_ui_texto_celda(void *arreglo, int64_t k) {
    ForjaArreglo *a = (ForjaArreglo *)arreglo;
    if (!a || k < 0 || k >= a->len) return "";
    int64_t tag = a->tags ? a->tags[k] : 0;
    if (tag == FORJA_VALOR_TEXTO) return (const char *)(intptr_t)a->datos[k];
    return "";
}

static double forja_ui_numero_celda(void *arreglo, int64_t k) {
    ForjaArreglo *a = (ForjaArreglo *)arreglo;
    if (!a || k < 0 || k >= a->len) return 0.0;
    int64_t tag = a->tags ? a->tags[k] : 0;
    if (tag == FORJA_VALOR_DEC) {
        double d;
        memcpy(&d, &a->datos[k], sizeof d);
        return d;
    }
    return (double)a->datos[k];
}

static int64_t forja_ui_cantidad(void *arreglo) {
    ForjaArreglo *a = (ForjaArreglo *)arreglo;
    return a ? a->len : 0;
}

static void forja_ui_dibujar_desplegable(void) {
    if (!forja_ui.selector_abierto || !forja_ui.selector_opciones) return;
    ForjaUiEstilo *e = forja_ui_estilo();
    double x = forja_ui.selector_x, y = forja_ui.selector_y;
    int64_t ih = forja_ui.selector_item_h;
    double w = forja_ui.selector_w;
    double alto = (double)(ih * forja_ui.selector_n) + 8.0;
    forja_ui_redondo(x, y + 2.0, w, alto, e->radio, e->campo);
    forja_ui_borde(x, y + 2.0, w, alto, e->radio, e->acento);
    for (int64_t k = 0; k < forja_ui.selector_n; k++) {
        double iy = y + 4.0 + (double)(k * ih);
        int hover = forja_ui_hover(x, iy, w, (double)ih);
        if (hover) forja_ui_redondo(x + 2.0, iy, w - 4.0, (double)ih, e->radio / 2, e->acento_hover);
        forja_ui_texto_en(x + (double)e->padding, iy, w, (double)ih,
                          forja_ui_texto_celda(forja_ui.selector_opciones, k), e->texto, e->tam_texto, 0);
    }
}

void forja_ui_fin_cuadro(void) {
    forja_ui_dibujar_desplegable();
    forja_ui_presentar_cambios();
#ifdef __ANDROID__
    if (forja_ui.con_ventana) {
        forja_android_presentar_impl(0, 0, (int)forja_ui.ancho, (int)forja_ui.alto);
    }
#endif
    double ahora = forja_ui_ahora_ms();
    forja_ui.ultimo_ms = ahora - forja_ui.inicio_ms;
    forja_ui.total_ms += forja_ui.ultimo_ms;
    forja_ui.frames++;
    forja_ui.teclas_n = 0;
    forja_ui.recien_pulsado = 0;
    forja_ui.recien_soltado = 0;
#ifdef _WIN32
    if (forja_ui.cursor_texto != forja_ui.cursor_texto_prev) {
        forja_ui.cursor_texto_prev = forja_ui.cursor_texto;
        SetCursor(LoadCursorA(NULL, forja_ui.cursor_texto ? (LPCSTR)IDC_IBEAM : (LPCSTR)IDC_ARROW));
    }
#elif defined(__ANDROID__)
    if (forja_ui.cursor_texto != forja_ui.cursor_texto_prev) {
        forja_ui.cursor_texto_prev = forja_ui.cursor_texto;
    }
#elif defined(__linux__)
    if (forja_ui.cursor_texto != forja_ui.cursor_texto_prev) {
        forja_ui.cursor_texto_prev = forja_ui.cursor_texto;
        if (x11_dpy && x11_win) {
            XCursor c = forja_ui.cursor_texto ? x11_cursor_texto : x11_cursor_flecha;
            if (c) XDefineCursor(x11_dpy, x11_win, c);
        }
    }
#elif defined(__APPLE__)
    if (forja_ui.cursor_texto != forja_ui.cursor_texto_prev) {
        forja_ui.cursor_texto_prev = forja_ui.cursor_texto;
        if (forja_ui.cursor_texto) [[NSCursor IBeamCursor] set];
        else [[NSCursor arrowCursor] set];
    }
#endif
    const char *captura = getenv("FORJA_UI_CAPTURA");
    if (captura && captura[0]
        && (forja_ui.frames_limite == 0 || forja_ui.frames >= forja_ui.frames_limite)) {
        forja_ui_capturar(captura);
    }
}

/* ── widgets ─────────────────────────────────────────────────────────────── */
static int64_t forja_ui_nuevo_id(void) { return ++forja_ui.id_siguiente; }

void forja_ui_etiqueta(const char *texto) {
    ForjaUiEstilo *e = forja_ui_estilo();
    const char *t = texto ? texto : "";
    double w = (double)forja_ui_texto_ancho(t, e->tam_texto);
    double x = forja_ui_natural_x(w);
    double caja = forja_ui_en_celdas() ? forja_ui.celda_w : w;
    double alto = (double)e->tam_texto + 3.0;
    forja_ui_texto_en(x, forja_ui.ly, caja, alto, t, e->texto, e->tam_texto, 0);
    forja_ui_avanzar(alto);
}

void forja_ui_titulo(const char *texto) {
    ForjaUiEstilo *e = forja_ui_estilo();
    const char *t = texto ? texto : "";
    int64_t tam = e->tam_texto + 8;
    double w = forja_ui_texto_ancho_peso(t, tam, 600);
    double x = forja_ui_natural_x(w);
    double caja = forja_ui_en_celdas() ? forja_ui.celda_w : w;
    double alto = (double)tam + 4.0;
    forja_ui_texto_peso(x, forja_ui.ly, caja, alto, t, e->texto, tam, 0, FW_SEMIBOLD);
    forja_ui_avanzar(alto);
}

void forja_ui_subtitulo(const char *texto) {
    ForjaUiEstilo *e = forja_ui_estilo();
    const char *t = texto ? texto : "";
    int64_t tam = e->tam_texto - 1;
    double w = (double)forja_ui_texto_ancho(t, tam);
    double x = forja_ui_natural_x(w);
    double caja = forja_ui_en_celdas() ? forja_ui.celda_w : w;
    double alto = (double)tam + 3.0;
    forja_ui_texto_en(x, forja_ui.ly, caja, alto, t, e->texto_suave, tam, 0);
    forja_ui_avanzar(alto);
}

void forja_ui_espacio(double px) {
    if (px < 0) px = 0;
    if (forja_ui.en_fila) forja_ui.fila_x += px;
    else forja_ui.ly += px;
}

int64_t forja_ui_boton(const char *texto) {
    ForjaUiEstilo *e = forja_ui_estilo();
    int64_t id = forja_ui_nuevo_id();
    const char *t = texto ? texto : "";
    double w = (double)forja_ui_texto_ancho(t, e->tam_texto) + 2.0 * (double)e->padding + 14.0;
    if (w < 96.0) w = 96.0;
    double h = forja_ui_alto_rect();
    double x = forja_ui_natural_x(w);
    double y = forja_ui.ly;
    int hover = forja_ui_hover(x, y, w, h);
    int click = forja_ui_clic(id, x, y, w, h);
    int apretado = hover && forja_ui.pulsado;
    ForjaUiColor fondo = apretado ? e->acento_activo : (hover ? e->acento_hover : e->acento);
    forja_ui_redondo(x, y, w, h, e->radio, fondo);
    forja_ui_texto_en(x, y, w, h, t, e->texto, e->tam_texto, 1);
    forja_ui_avanzar(h);
    return click;
}

int64_t forja_ui_casilla(const char *texto, int64_t valor) {
    ForjaUiEstilo *e = forja_ui_estilo();
    int64_t id = forja_ui_nuevo_id();
    const char *t = texto ? texto : "";
    double lado = 18.0;
    double tw = (double)forja_ui_texto_ancho(t, e->tam_texto);
    double w = lado + 8.0 + tw;
    double x = forja_ui_natural_x(w);
    double y = forja_ui.ly;
    int click = forja_ui_clic(id, x, y, w, lado);
    int64_t nv = click ? !valor : valor;
    forja_ui_redondo(x, y, lado, lado, 4, nv ? e->acento : e->campo);
    forja_ui_borde(x, y, lado, lado, 4, nv ? e->acento : e->borde);
    if (nv) {
        forja_ui_linea(x + 4.0, y + 9.0, x + 8.0, y + 13.0, e->texto);
        forja_ui_linea(x + 8.0, y + 13.0, x + 14.0, y + 5.0, e->texto);
    }
    double caja = forja_ui_en_celdas() ? forja_ui.celda_w - lado - 8.0 : tw + 4.0;
    forja_ui_texto_en(x + lado + 8.0, y, caja, lado, t, e->texto, e->tam_texto, 0);
    forja_ui_avanzar(lado);
    return nv;
}

int64_t forja_ui_interruptor(const char *texto, int64_t valor) {
    ForjaUiEstilo *e = forja_ui_estilo();
    int64_t id = forja_ui_nuevo_id();
    const char *t = texto ? texto : "";
    double w = 40.0, h = 22.0;
    double ancho_txt = (double)forja_ui_texto_ancho(t, e->tam_texto);
    double total = w + (t[0] ? 8.0 + ancho_txt : 0.0);
    double x = forja_ui_natural_x(total);
    double y = forja_ui.ly;
    int click = forja_ui_clic(id, x, y, total, h);
    int64_t nv = click ? !valor : valor;
    forja_ui_redondo(x, y, w, h, h / 2.0, nv ? e->acento : e->campo);
    forja_ui_borde(x, y, w, h, h / 2.0, nv ? e->acento : e->borde);
    double lado = h - 6.0;
    double bx = nv ? x + w - lado - 3.0 : x + 3.0;
    forja_ui_redondo(bx, y + 3.0, lado, lado, lado / 2.0, e->texto);
    if (t[0]) forja_ui_texto_en(x + w + 8.0, y, ancho_txt + 4.0, h, t, e->texto, e->tam_texto, 0);
    forja_ui_avanzar(h);
    return nv;
}

int64_t forja_ui_radio(const char *texto, int64_t seleccionado) {
    ForjaUiEstilo *e = forja_ui_estilo();
    int64_t id = forja_ui_nuevo_id();
    const char *t = texto ? texto : "";
    double lado = 18.0;
    double tw = (double)forja_ui_texto_ancho(t, e->tam_texto);
    double w = lado + 8.0 + tw;
    double x = forja_ui_natural_x(w);
    double y = forja_ui.ly;
    int click = forja_ui_clic(id, x, y, w, lado);
    forja_ui_redondo(x, y, lado, lado, lado / 2.0, seleccionado ? e->acento : e->campo);
    forja_ui_borde(x, y, lado, lado, lado / 2.0, seleccionado ? e->acento : e->borde);
    if (seleccionado) forja_ui_redondo(x + 5.0, y + 5.0, 8.0, 8.0, 4, e->texto);
    double caja = forja_ui_en_celdas() ? forja_ui.celda_w - lado - 8.0 : tw + 4.0;
    forja_ui_texto_en(x + lado + 8.0, y, caja, lado, t, e->texto, e->tam_texto, 0);
    forja_ui_avanzar(lado);
    return click;
}

int64_t forja_ui_selector(const char *etiqueta, void *opciones, int64_t indice) {
    ForjaUiEstilo *e = forja_ui_estilo();
    int64_t id = forja_ui_nuevo_id();
    double ancho = 0.0;
    double x = forja_ui_ancha_x(&ancho);
    double h = forja_ui_alto_rect();
    double y0 = forja_ui.ly;
    double y = y0;
    if (etiqueta && etiqueta[0]) {
        forja_ui_texto_en(x, y0, ancho, (double)e->tam_texto + 3.0, etiqueta, e->texto_suave,
                          e->tam_texto, 0);
        y = y0 + (double)e->tam_texto + 4.0;
    }
    int64_t n = forja_ui_cantidad(opciones);
    if (indice < 0) indice = 0;
    if (indice >= n) indice = n > 0 ? n - 1 : 0;
    if (forja_ui.selector_pendiente_id == id) indice = forja_ui.selector_pendiente_indice;
    int hover = forja_ui_hover(x, y, ancho, h);
    if (forja_ui.recien_pulsado && hover) {
        if (forja_ui.selector_abierto == id) {
            forja_ui.selector_abierto = 0;
        } else {
            forja_ui.selector_abierto = id;
            forja_ui.selector_opciones = opciones;
            forja_ui.selector_n = n;
            forja_ui.selector_x = x;
            forja_ui.selector_y = y + h;
            forja_ui.selector_w = ancho;
            forja_ui.selector_item_h = (int64_t)h;
            forja_ui.selector_alto = (double)h * (double)n;
        }
    }
    int abierto = forja_ui.selector_abierto == id;
    forja_ui_redondo(x, y, ancho, h, e->radio, e->campo);
    forja_ui_borde(x, y, ancho, h, e->radio, abierto || hover ? e->acento : e->borde);
    forja_ui_texto_en(x + (double)e->padding, y, ancho - 2.0 * (double)e->padding - 16.0, h,
                      forja_ui_texto_celda(opciones, indice), e->texto, e->tam_texto, 0);
    double cx = x + ancho - (double)e->padding - 8.0;
    double cy = y + h / 2.0;
    forja_ui_linea(cx - 4.0, cy - 2.0, cx, cy + 2.5, e->texto_suave);
    forja_ui_linea(cx, cy + 2.5, cx + 4.0, cy - 2.0, e->texto_suave);
    forja_ui_avanzar((y - y0) + h);
    return indice;
}

double forja_ui_entrada_numero(const char *etiqueta, double valor, double paso, double minimo, double maximo) {
    ForjaUiEstilo *e = forja_ui_estilo();
    int64_t id = forja_ui_nuevo_id();
    double h = forja_ui_alto_rect();
    double btn = h;
    double total = 3.0 * btn;
    double x = forja_ui_natural_x(total);
    double y0 = forja_ui.ly;
    double y = y0;
    if (etiqueta && etiqueta[0]) {
        double caja = forja_ui_en_celdas() ? forja_ui.celda_w : total;
        forja_ui_texto_en(x, y0, caja, (double)e->tam_texto + 3.0, etiqueta, e->texto_suave,
                          e->tam_texto, 0);
        y = y0 + (double)e->tam_texto + 4.0;
    }
    int clic_menos = forja_ui_clic(id, x, y, btn, btn);
    int clic_mas = forja_ui_clic(-id, x + 2.0 * btn, y, btn, btn);
    if (clic_menos) valor -= paso;
    if (clic_mas) valor += paso;
    if (maximo > minimo) {
        if (valor < minimo) valor = minimo;
        if (valor > maximo) valor = maximo;
    }
    forja_ui_redondo(x, y, total, h, e->radio, e->campo);
    forja_ui_redondo(x, y, btn, h, e->radio, e->acento_hover);
    forja_ui_redondo(x + 2.0 * btn, y, btn, h, e->radio, e->acento_hover);
    char num[64];
    snprintf(num, sizeof num, "%g", valor);
    forja_ui_texto_en(x, y, btn, h, "-", e->texto, e->tam_texto, 1);
    forja_ui_texto_en(x + btn, y, btn, h, num, e->texto, e->tam_texto, 1);
    forja_ui_texto_en(x + 2.0 * btn, y, btn, h, "+", e->texto, e->tam_texto, 1);
    forja_ui_borde(x, y, total, h, e->radio, e->borde);
    forja_ui_avanzar((y - y0) + h);
    return valor;
}

/* Barra de insercion parpadeante al final del texto de un campo enfocado.
 * Cuando esta oculta se registra del color de fondo del campo para no cambiar
 * la cantidad de operaciones (el diff solo repinta el rectangulo del caret). */
static void forja_ui_caret(double tx, double y, double h, const char *texto, int64_t tam,
                           ForjaUiColor c, ForjaUiColor fondo) {
    double w = (double)forja_ui_texto_ancho(texto ? texto : "", tam);
    double cx = tx + (w > 1.0 ? w : 1.0);
    double t = forja_ui_ahora_ms() - forja_ui.caret_ms;
    int visible = t < 530.0 || (((int64_t)(t / 530.0)) % 2 == 0);
    forja_ui_llenar(cx, y + 12.0, 2.0, h - 24.0, visible ? c : fondo);
}

/* Borde de foco M3 (2 px) para campos de texto. */
static void forja_ui_foco_borde(double x, double y, double ancho, double h, int64_t radio,
                                ForjaUiColor c) {
    forja_ui_borde(x, y, ancho, h, radio, c);
    forja_ui_borde(x + 1.0, y + 1.0, ancho - 2.0, h - 2.0, radio, c);
}

const char *forja_ui_campo(const char *etiqueta, const char *valor) {
    ForjaUiEstilo *e = forja_ui_estilo();
    int64_t id = forja_ui_nuevo_id();
    double ancho = 0.0;
    double x = forja_ui_ancha_x(&ancho);
    double h = forja_ui_alto_rect();
    double y0 = forja_ui.ly;
    double y = y0;
    if (etiqueta && etiqueta[0]) {
        forja_ui_texto_en(x, y0, ancho, (double)e->tam_texto + 3.0, etiqueta, e->texto_suave,
                          e->tam_texto, 0);
        y = y0 + (double)e->tam_texto + 4.0;
    }
    forja_ui_redondo(x, y, ancho, h, e->radio, e->campo);
    int hover = forja_ui_hover(x, y, ancho, h);
    if (hover) forja_ui.cursor_texto = 1;
    if (forja_ui.recien_pulsado) {
        if (hover) {
            forja_ui.foco_widget = id;
            forja_ui.caret_ms = forja_ui_ahora_ms();
        } else if (forja_ui.foco_widget == id) {
            forja_ui.foco_widget = 0;
        }
    }
    int enfocado = forja_ui.foco_widget == id;
    if (enfocado && forja_ui.teclas_n > 0) forja_ui.caret_ms = forja_ui_ahora_ms();
    ForjaUiCampo *c = forja_ui_campo_de(id, etiqueta);
    const char *mostrar = valor ? valor : "";
    if (c) {
        if (enfocado) {
            for (int i = 0; i < forja_ui.teclas_n; i++) {
                int ch = forja_ui.teclas[i];
                size_t len = strlen(c->texto);
                if (ch == 8) {
                    if (len > 0) c->texto[len - 1] = '\0';
                } else if (ch >= 32 && ch < 127 && len + 1 < FORJA_UI_MAX_TEXTO) {
                    c->texto[len] = (char)ch;
                    c->texto[len + 1] = '\0';
                }
            }
        }
        if (!c->texto[0] && valor && valor[0]) snprintf(c->texto, sizeof c->texto, "%s", valor);
        mostrar = c->texto;
    }
    forja_ui_texto_en(x + (double)e->padding, y, ancho - 2.0 * (double)e->padding, h, mostrar,
                      e->texto, e->tam_texto, 0);
    if (enfocado) {
        forja_ui_caret(x + (double)e->padding, y, h, mostrar, e->tam_texto, e->acento, e->campo);
        forja_ui_foco_borde(x, y, ancho, h, e->radio, e->acento);
    } else {
        forja_ui_borde(x, y, ancho, h, e->radio, e->borde);
    }
    forja_ui_avanzar((y - y0) + h);
    return c ? forja_dup(c->texto) : forja_dup(valor ? valor : "");
}

const char *forja_ui_password(const char *etiqueta, const char *valor) {
    ForjaUiEstilo *e = forja_ui_estilo();
    int64_t id = forja_ui_nuevo_id();
    double ancho = 0.0;
    double x = forja_ui_ancha_x(&ancho);
    double h = forja_ui_alto_rect();
    double y0 = forja_ui.ly;
    double y = y0;
    if (etiqueta && etiqueta[0]) {
        forja_ui_texto_en(x, y0, ancho, (double)e->tam_texto + 3.0, etiqueta, e->texto_suave,
                          e->tam_texto, 0);
        y = y0 + (double)e->tam_texto + 4.0;
    }
    forja_ui_redondo(x, y, ancho, h, e->radio, e->campo);
    int hover = forja_ui_hover(x, y, ancho, h);
    if (hover) forja_ui.cursor_texto = 1;
    if (forja_ui.recien_pulsado) {
        if (hover) {
            forja_ui.foco_widget = id;
            forja_ui.caret_ms = forja_ui_ahora_ms();
        } else if (forja_ui.foco_widget == id) {
            forja_ui.foco_widget = 0;
        }
    }
    int enfocado = forja_ui.foco_widget == id;
    if (enfocado && forja_ui.teclas_n > 0) forja_ui.caret_ms = forja_ui_ahora_ms();
    ForjaUiCampo *c = forja_ui_campo_de(id, etiqueta);
    char *out = c ? c->texto : (char *)(valor ? valor : "");
    if (c && enfocado) {
        for (int i = 0; i < forja_ui.teclas_n; i++) {
            int ch = forja_ui.teclas[i];
            size_t len = strlen(c->texto);
            if (ch == 8) {
                if (len > 0) c->texto[len - 1] = '\0';
            } else if (ch >= 32 && ch < 127 && len + 1 < FORJA_UI_MAX_TEXTO) {
                c->texto[len] = (char)ch;
                c->texto[len + 1] = '\0';
            }
        }
    }
    if (c && !c->texto[0] && valor && valor[0]) snprintf(c->texto, sizeof c->texto, "%s", valor);
    size_t len = strlen(out);
    char *oculto = (char *)malloc(len + 1);
    for (size_t i = 0; i < len; i++) oculto[i] = '*';
    oculto[len] = '\0';
    forja_ui_texto_en(x + (double)e->padding, y, ancho - 2.0 * (double)e->padding, h, oculto, e->texto,
                      e->tam_texto, 0);
    if (enfocado) {
        forja_ui_caret(x + (double)e->padding, y, h, oculto, e->tam_texto, e->acento, e->campo);
        forja_ui_foco_borde(x, y, ancho, h, e->radio, e->acento);
    } else {
        forja_ui_borde(x, y, ancho, h, e->radio, e->borde);
    }
    free(oculto);
    forja_ui_avanzar((y - y0) + h);
    return c ? forja_dup(c->texto) : forja_dup(valor ? valor : "");
}

const char *forja_ui_area_texto(const char *etiqueta, const char *valor) {
    ForjaUiEstilo *e = forja_ui_estilo();
    int64_t id = forja_ui_nuevo_id();
    double ancho = 0.0;
    double x = forja_ui_ancha_x(&ancho);
    double h = forja_ui_alto_rect() * 3.0;
    double y0 = forja_ui.ly;
    double y = y0;
    if (etiqueta && etiqueta[0]) {
        forja_ui_texto_en(x, y0, ancho, (double)e->tam_texto + 3.0, etiqueta, e->texto_suave,
                          e->tam_texto, 0);
        y = y0 + (double)e->tam_texto + 4.0;
    }
    forja_ui_redondo(x, y, ancho, h, e->radio, e->campo);
    int hover = forja_ui_hover(x, y, ancho, h);
    if (hover) forja_ui.cursor_texto = 1;
    if (forja_ui.recien_pulsado) {
        if (hover) {
            forja_ui.foco_widget = id;
            forja_ui.caret_ms = forja_ui_ahora_ms();
        } else if (forja_ui.foco_widget == id) {
            forja_ui.foco_widget = 0;
        }
    }
    int enfocado = forja_ui.foco_widget == id;
    if (enfocado && forja_ui.teclas_n > 0) forja_ui.caret_ms = forja_ui_ahora_ms();
    ForjaUiCampo *c = forja_ui_campo_de(id, etiqueta);
    if (c && enfocado) {
        for (int i = 0; i < forja_ui.teclas_n; i++) {
            int ch = forja_ui.teclas[i];
            size_t len = strlen(c->texto);
            if (ch == 8) {
                if (len > 0) c->texto[len - 1] = '\0';
            } else if ((ch == 13 || ch == 10) && len + 1 < FORJA_UI_MAX_TEXTO) {
                c->texto[len] = '\n';
                c->texto[len + 1] = '\0';
            } else if (ch >= 32 && ch < 127 && len + 1 < FORJA_UI_MAX_TEXTO) {
                c->texto[len] = (char)ch;
                c->texto[len + 1] = '\0';
            }
        }
    }
    if (c && !c->texto[0] && valor && valor[0]) snprintf(c->texto, sizeof c->texto, "%s", valor);
    const char *txt = c ? c->texto : (valor ? valor : "");
    double ly = y + 6.0;
    char linea[FORJA_UI_MAX_TEXTO];
    const char *p = txt;
    while (*p != '\0') {
        const char *nl = strchr(p, '\n');
        size_t l = nl ? (size_t)(nl - p) : strlen(p);
        if (l >= sizeof linea) l = sizeof linea - 1;
        memcpy(linea, p, l);
        linea[l] = '\0';
        forja_ui_texto_en(x + (double)e->padding, ly, ancho - 2.0 * (double)e->padding,
                          (double)e->tam_texto + 3.0, linea, e->texto, e->tam_texto, 0);
        ly += (double)e->tam_texto + 4.0;
        if (!nl) break;
        p = nl + 1;
    }
    if (enfocado) {
        /* Caret al final de la ultima linea del area de texto. */
        char ultima[FORJA_UI_MAX_TEXTO];
        ultima[0] = '\0';
        const char *ult = strrchr(txt, '\n');
        snprintf(ultima, sizeof ultima, "%s", ult ? ult + 1 : txt);
        forja_ui_caret(x + (double)e->padding, ly - (double)e->tam_texto - 4.0, (double)e->tam_texto + 4.0,
                       ultima, e->tam_texto, e->acento, e->campo);
        forja_ui_foco_borde(x, y, ancho, h, e->radio, e->acento);
    } else {
        forja_ui_borde(x, y, ancho, h, e->radio, e->borde);
    }
    forja_ui_avanzar((y - y0) + h);
    return forja_dup(txt);
}

double forja_ui_deslizador(const char *etiqueta, double valor, double minimo, double maximo) {
    ForjaUiEstilo *e = forja_ui_estilo();
    int64_t id = forja_ui_nuevo_id();
    double ancho = 0.0;
    double x = forja_ui_ancha_x(&ancho);
    double rango = maximo - minimo;
    double norm = rango > 0 ? (valor - minimo) / rango : 0.0;
    if (norm < 0) norm = 0;
    if (norm > 1) norm = 1;
    double y0 = forja_ui.ly;
    double y = y0;
    if (etiqueta && etiqueta[0]) {
        char num[64];
        snprintf(num, sizeof num, "%g", valor);
        double wnum = (double)forja_ui_texto_ancho(num, e->tam_texto);
        forja_ui_texto_en(x, y0, ancho - wnum - 4.0, (double)e->tam_texto + 3.0, etiqueta,
                          e->texto_suave, e->tam_texto, 0);
        forja_ui_texto_en(x + ancho - wnum, y0, wnum, (double)e->tam_texto + 3.0, num, e->texto,
                          e->tam_texto, 2);
        y = y0 + (double)e->tam_texto + 4.0;
    }
    double lado = (double)e->tam_texto;
    double pista = 5.0;
    double alto = lado + 2.0;
    if (forja_ui.recien_pulsado && forja_ui_hover(x, y, ancho, alto)) forja_ui.arrastre_widget = id;
    if (forja_ui.recien_soltado) forja_ui.arrastre_widget = 0;
    if (forja_ui.arrastre_widget == id && forja_ui.pulsado && ancho > lado) {
        double t = (forja_ui.mx - x - lado / 2.0) / (ancho - lado);
        if (t < 0) t = 0;
        if (t > 1) t = 1;
        valor = minimo + t * rango;
        norm = t;
    }
    double cy = y + alto / 2.0;
    double x0 = x + lado / 2.0, x1 = x + ancho - lado / 2.0;
    double cx = x0 + (x1 - x0) * norm;
    forja_ui_redondo(x0, cy - pista / 2.0, x1 - x0, pista, pista / 2, e->campo);
    if (cx > x0) forja_ui_redondo(x0, cy - pista / 2.0, cx - x0, pista, pista / 2, e->acento);
    forja_ui_redondo(cx - lado / 2.0, cy - lado / 2.0, lado, lado, lado / 2, e->texto);
    forja_ui_redondo(cx - 2.5, cy - 2.5, 5.0, 5.0, 2, e->acento);
    forja_ui_avanzar((y - y0) + alto);
    return valor;
}

void forja_ui_progreso(double valor) {
    ForjaUiEstilo *e = forja_ui_estilo();
    double ancho = 0.0;
    double x = forja_ui_ancha_x(&ancho);
    double y = forja_ui.ly;
    double h = 8.0;
    if (valor < 0) valor = 0;
    if (valor > 1) valor = 1;
    forja_ui_redondo(x, y, ancho, h, h / 2, e->campo);
    if (valor > 0) forja_ui_redondo(x, y, ancho * valor, h, h / 2, e->acento);
    forja_ui_avanzar(h);
}

void forja_ui_separador(void) {
    ForjaUiEstilo *e = forja_ui_estilo();
    double ancho = 0.0;
    double x = forja_ui_ancha_x(&ancho);
    forja_ui_llenar(x, forja_ui.ly, ancho, 1, e->borde);
    forja_ui_avanzar(1);
}

static void forja_ui_pila_empujar(int idx) {
    if (forja_ui.pila_n >= FORJA_UI_MAX_PILAS) return;
    int n = forja_ui.pila_n++;
    forja_ui.pila_x[n] = forja_ui.lx;
    forja_ui.pila_y[n] = forja_ui.ly;
    forja_ui.pila_h[n] = 0.0;
    forja_ui.pila_der[n] = forja_ui.borde_der;
    forja_ui.pila_cols[n] = (int)forja_ui.fila_columnas;
    forja_ui.pila_min[n] = forja_ui.fila_min;
    forja_ui.pila_en_fila[n] = forja_ui.en_fila;
    forja_ui.pila_fx[n] = forja_ui.fila_x;
    forja_ui.pila_fy[n] = forja_ui.fila_y;
    forja_ui.pila_fa[n] = forja_ui.fila_alto;
    forja_ui.pila_idx[n] = idx;
}

/* Abre un contenedor (panel/tarjeta) que ya dibujo su fondo en (x,y,ancho). */
static void forja_ui_caja_abrir(double x, double y, double ancho, double cabecera, int idx) {
    ForjaUiEstilo *e = forja_ui_estilo();
    forja_ui_pila_empujar(idx);
    forja_ui.lx = x + (double)e->padding;
    forja_ui.borde_der = x + ancho - (double)e->padding;
    forja_ui.ly = y + (double)e->padding + cabecera;
    forja_ui.en_fila = 0;
    forja_ui.fila_columnas = 0;
    forja_ui.fila_min = 0.0;
}

static void forja_ui_caja_cerrar(double alto_caja) {
    ForjaUiEstilo *e = forja_ui_estilo();
    if (forja_ui.pila_n <= 0) return;
    int n = forja_ui.pila_n - 1;
    forja_ui.pila_n--;
    int idx = forja_ui.pila_idx[n];
    if (idx >= 0 && idx < FORJA_UI_MAX_PILAS) {
        if (idx >= forja_ui.tarjetas_n) forja_ui.tarjetas_n = idx + 1;
        forja_ui.tarjetas_h[idx] = alto_caja;
    }
    forja_ui.lx = forja_ui.pila_x[n];
    forja_ui.borde_der = forja_ui.pila_der[n];
    forja_ui.fila_columnas = forja_ui.pila_cols[n];
    forja_ui.fila_min = forja_ui.pila_min[n];
    forja_ui.en_fila = forja_ui.pila_en_fila[n];
    forja_ui.fila_x = forja_ui.pila_fx[n];
    forja_ui.fila_y = forja_ui.pila_fy[n];
    if (forja_ui.en_fila > 0) {
        double fa = forja_ui.pila_fa[n];
        forja_ui.fila_alto = alto_caja > fa ? alto_caja : fa;
        forja_ui.ly = forja_ui.pila_y[n];
    } else {
        forja_ui.fila_alto = forja_ui.pila_fa[n];
        forja_ui.ly = forja_ui.pila_y[n] + alto_caja + (double)e->espacio;
    }
}

/* Coloca un contenedor: en una fila de celdas toma la celda actual; si no, la
 * columna completa. Devuelve x, y y ancho por los punteros. */
static void forja_ui_caja_rect(double *x, double *y, double *ancho) {
    ForjaUiEstilo *e = forja_ui_estilo();
    if (forja_ui_en_celdas()) {
        forja_ui_preparar_celda();
        *x = forja_ui.fila_x;
        *y = forja_ui.ly;
        *ancho = forja_ui.celda_w;
        forja_ui.fila_x += *ancho + (double)e->espacio;
    } else {
        *x = forja_ui.lx;
        *y = forja_ui.ly;
        *ancho = forja_ui_ancho_region();
    }
}

void forja_ui_panel(void) {
    ForjaUiEstilo *e = forja_ui_estilo();
    int idx = forja_ui.tarjeta_contador++;
    double x, y, ancho;
    forja_ui_caja_rect(&x, &y, &ancho);
    double alto = idx < forja_ui.tarjetas_n ? forja_ui.tarjetas_h[idx] : 140.0;
    if (alto < 40.0) alto = 40.0;
    forja_ui_redondo(x, y, ancho, alto, e->radio + 2, e->panel);
    forja_ui_borde(x, y, ancho, alto, e->radio + 2, e->borde);
    forja_ui_caja_abrir(x, y, ancho, 0.0, idx);
}

void forja_ui_fin_panel(void) {
    ForjaUiEstilo *e = forja_ui_estilo();
    if (forja_ui.pila_n <= 0) return;
    double alto = forja_ui.ly + (double)e->padding - forja_ui.pila_y[forja_ui.pila_n - 1];
    forja_ui_caja_cerrar(alto);
}

static void forja_ui_abrir_fila(int64_t cols, double min) {
    if (forja_ui.pila_n < FORJA_UI_MAX_PILAS) {
        forja_ui.pila_x[forja_ui.pila_n] = forja_ui.lx;
        forja_ui.pila_y[forja_ui.pila_n] = forja_ui.ly;
        forja_ui.pila_h[forja_ui.pila_n] = 0;
        forja_ui.pila_der[forja_ui.pila_n] = forja_ui.borde_der;
        forja_ui.pila_cols[forja_ui.pila_n] = (int)forja_ui.fila_columnas;
        forja_ui.pila_min[forja_ui.pila_n] = forja_ui.fila_min;
        forja_ui.pila_en_fila[forja_ui.pila_n] = forja_ui.en_fila;
        forja_ui.pila_fx[forja_ui.pila_n] = forja_ui.fila_x;
        forja_ui.pila_fy[forja_ui.pila_n] = forja_ui.fila_y;
        forja_ui.pila_fa[forja_ui.pila_n] = forja_ui.fila_alto;
        forja_ui.pila_idx[forja_ui.pila_n] = -1;
        forja_ui.pila_n++;
    }
    forja_ui.en_fila++;
    forja_ui.fila_x = forja_ui.lx;
    forja_ui.fila_y = forja_ui.ly;
    forja_ui.fila_alto = 0;
    forja_ui.fila_columnas = cols;
    forja_ui.fila_min = min;
    forja_ui.celda_w = 0;
}

void forja_ui_fila(void) { forja_ui_abrir_fila(0, 0.0); }
void forja_ui_fila_celdas(int64_t n) { forja_ui_abrir_fila(n > 0 ? n : 1, 0.0); }
void forja_ui_fila_responsiva(double min) { forja_ui_abrir_fila(0, min > 1.0 ? min : 1.0); }

void forja_ui_fin_fila(void) {
    ForjaUiEstilo *e = forja_ui_estilo();
    if (forja_ui.en_fila > 0) forja_ui.en_fila--;
    if (forja_ui.en_fila == 0) forja_ui.ly = forja_ui.fila_y + forja_ui.fila_alto + (double)e->espacio;
    if (forja_ui.pila_n > 0) {
        forja_ui.pila_n--;
        forja_ui.lx = forja_ui.pila_x[forja_ui.pila_n];
        forja_ui.borde_der = forja_ui.pila_der[forja_ui.pila_n];
        forja_ui.fila_columnas = forja_ui.pila_cols[forja_ui.pila_n];
        forja_ui.fila_min = forja_ui.pila_min[forja_ui.pila_n];
    }
}

/* Colores de estado (insignia y alerta). */
static ForjaUiColor forja_ui_color_estado(int64_t tipo) {
    ForjaUiEstilo *e = forja_ui_estilo();
    switch (tipo) {
        case 1: return (ForjaUiColor){72, 187, 120};   /* éxito */
        case 2: return (ForjaUiColor){236, 178, 72};   /* aviso */
        case 3: return (ForjaUiColor){235, 105, 105};  /* error */
        case 4: return (ForjaUiColor){140, 146, 160};  /* neutro */
        default: return e->acento_hover;               /* info */
    }
}

void forja_ui_insignia(const char *texto, int64_t tipo) {
    ForjaUiEstilo *e = forja_ui_estilo();
    const char *t = texto ? texto : "";
    int64_t tam = e->tam_texto - 2;
    double tw = (double)forja_ui_texto_ancho(t, tam);
    double w = tw + 18.0;
    double h = (double)tam + 9.0;
    double x = forja_ui_natural_x(w);
    double y = forja_ui.ly;
    ForjaUiColor c = forja_ui_color_estado(tipo);
    ForjaUiColor fondo = forja_ui_mezcla(c, e->panel, 0.22);
    forja_ui_redondo(x, y + 1.0, w, h, h / 2.0, fondo);
    forja_ui_borde(x, y + 1.0, w, h, h / 2.0, forja_ui_mezcla(c, e->panel, 0.55));
    forja_ui_texto_en(x, y + 1.0, w, h, t, c, tam, 1);
    forja_ui_avanzar(h + 2.0);
}

void forja_ui_alerta(const char *texto, int64_t tipo) {
    ForjaUiEstilo *e = forja_ui_estilo();
    double ancho = 0.0;
    double x = forja_ui_ancha_x(&ancho);
    double h = forja_ui_alto_rect();
    double y = forja_ui.ly;
    ForjaUiColor c = forja_ui_color_estado(tipo);
    ForjaUiColor fondo = forja_ui_mezcla(c, e->panel, 0.14);
    forja_ui_redondo(x, y, ancho, h, e->radio, fondo);
    forja_ui_borde(x, y, ancho, h, e->radio, forja_ui_mezcla(c, e->panel, 0.35));
    forja_ui_redondo(x + 6.0, y + 6.0, 3.0, h - 12.0, 2, c);
    forja_ui_texto_en(x + (double)e->padding + 8.0, y, ancho - (double)e->padding - 12.0, h,
                      texto ? texto : "", e->texto, e->tam_texto, 0);
    forja_ui_avanzar(h);
}

void forja_ui_tarjeta(const char *titulo, int64_t alto) {
    ForjaUiEstilo *e = forja_ui_estilo();
    int idx = forja_ui.tarjeta_contador++;
    double x, y, ancho;
    forja_ui_caja_rect(&x, &y, &ancho);
    double h = (double)alto;
    if (h <= 0.0) {
        h = idx < forja_ui.tarjetas_n ? forja_ui.tarjetas_h[idx] : 180.0;
        if (h < 60.0) h = 60.0;
    }
    forja_ui_redondo(x, y, ancho, h, e->radio + 2, e->panel);
    forja_ui_borde(x, y, ancho, h, e->radio + 2, e->borde);
    double cabecera = 0.0;
    if (titulo && titulo[0]) {
        int64_t tam = e->tam_texto + 3;
        forja_ui_texto_peso(x + (double)e->padding + 2.0, y + 8.0, ancho - 2.0 * (double)e->padding,
                            (double)tam + 8.0, titulo, e->texto, tam, 0, FW_SEMIBOLD);
        cabecera = (double)tam + 12.0;
    }
    forja_ui_caja_abrir(x, y, ancho, cabecera, idx);
}

void forja_ui_fin_tarjeta(void) {
    ForjaUiEstilo *e = forja_ui_estilo();
    if (forja_ui.pila_n <= 0) return;
    double alto = forja_ui.ly + (double)e->padding - forja_ui.pila_y[forja_ui.pila_n - 1];
    forja_ui_caja_cerrar(alto);
}

int64_t forja_ui_desplegable_abierto(void) { return forja_ui.selector_abierto != 0; }

void forja_ui_progreso_circular(double valor, int64_t tam) {
    ForjaUiEstilo *e = forja_ui_estilo();
    double d = tam > 0 ? (double)tam : 64.0;
    double x = forja_ui_natural_x(d);
    double y = forja_ui.ly;
    if (valor < 0) valor = 0;
    if (valor > 1) valor = 1;
    double cx = x + d / 2.0, cy = y + d / 2.0;
    double r = d / 2.0 - 3.0;
    forja_ui_anillo(cx, cy, r, 6.0, 0.0, 6.283185307179586, e->campo);
    if (valor > 0.001) {
        forja_ui_anillo(cx, cy, r, 6.0, 0.0, 6.283185307179586 * valor, e->acento);
    }
    char pct[32];
    snprintf(pct, sizeof pct, "%d%%", (int)(valor * 100.0 + 0.5));
    forja_ui_texto_en(x, y, d, d, pct, e->texto, e->tam_texto - 1, 1);
    forja_ui_avanzar(d);
}

void forja_ui_grafico_barras(void *valores, double maximo) {
    ForjaUiEstilo *e = forja_ui_estilo();
    double ancho = 0.0;
    double x = forja_ui_ancha_x(&ancho);
    double y = forja_ui.ly;
    double alto = 130.0;
    forja_ui_redondo(x, y, ancho, alto, e->radio, e->campo);
    int64_t n = forja_ui_cantidad(valores);
    if (maximo <= 0.0) {
        for (int64_t k = 0; k < n; k++) {
            double v = forja_ui_numero_celda(valores, k);
            if (v > maximo) maximo = v;
        }
    }
    if (n > 0 && maximo > 0.0) {
        double hueco = 10.0;
        double base = (double)e->padding + 4.0;
        double bw = (ancho - 2.0 * base - hueco * (double)(n - 1)) / (double)n;
        if (bw < 2.0) bw = 2.0;
        for (int64_t k = 0; k < n; k++) {
            double v = forja_ui_numero_celda(valores, k);
            double h = (v / maximo) * (alto - 2.0 * base - 14.0);
            if (h < 0) h = 0;
            if (h > alto - 2.0 * base - 14.0) h = alto - 2.0 * base - 14.0;
            double bx = x + base + (double)k * (bw + hueco);
            double by = y + alto - base - h;
            forja_ui_redondo(bx, by, bw, h, 3, e->acento);
            char num[32];
            snprintf(num, sizeof num, "%g", v);
            forja_ui_texto_en(bx, by - 16.0, bw, 14.0, num, e->texto_suave, e->tam_texto - 4, 1);
        }
    }
    forja_ui_avanzar(alto);
}

int64_t forja_ui_pestanas(void *etiquetas, int64_t seleccionada) {
    ForjaUiEstilo *e = forja_ui_estilo();
    double x = forja_ui.lx;
    double y = forja_ui.ly;
    double h = (double)e->tam_texto + 2.0 * (double)e->padding;
    int64_t id = forja_ui_nuevo_id();
    int64_t n = forja_ui_cantidad(etiquetas);
    int64_t nuevo = seleccionada;
    for (int64_t k = 0; k < n; k++) {
        const char *t = forja_ui_texto_celda(etiquetas, k);
        double tw = forja_ui_texto_ancho_peso(t, e->tam_texto, 600);
        double w = tw + 2.0 * (double)e->padding + 8.0;
        int hover = forja_ui_hover(x, y, w, h);
        if (forja_ui.recien_pulsado && hover) forja_ui.activo_widget = id + k;
        if (forja_ui.recien_soltado && forja_ui.activo_widget == id + k) {
            if (hover) nuevo = k;
            forja_ui.activo_widget = 0;
        }
        int activa = k == seleccionada;
        forja_ui_texto_peso(x, y, w, h, t, activa ? e->acento_hover : (hover ? e->texto : e->texto_suave),
                            e->tam_texto, 1, activa ? FW_SEMIBOLD : FW_NORMAL);
        if (activa) forja_ui_redondo(x + 8.0, y + h - 4.0, w - 16.0, 2.5, 1, e->acento);
        x += w + 6.0;
    }
    forja_ui_llenar(forja_ui.lx, y + h, forja_ui_ancho_region(), 1, e->borde);
    forja_ui.ly += h + (double)e->espacio;
    return nuevo;
}

/* ── estilo ─────────────────────────────────────────────────────────────── */
void forja_ui_color(int64_t ranura, int64_t r, int64_t g, int64_t b) {
    ForjaUiColor *c = forja_ui_ranura(ranura);
    if (c) {
        c->r = (int)(r & 0xFF);
        c->g = (int)(g & 0xFF);
        c->b = (int)(b & 0xFF);
    }
}

void forja_ui_medida(int64_t ranura, int64_t valor) {
    ForjaUiEstilo *e = forja_ui_estilo();
    switch (ranura) {
        case FORJA_UI_RADIO: e->radio = valor; break;
        case FORJA_UI_PADDING: e->padding = valor; break;
        case FORJA_UI_ESPACIO: e->espacio = valor; break;
        case FORJA_UI_TAM_TEXTO: e->tam_texto = valor; break;
        default: break;
    }
}

void forja_ui_empujar_estilo(void) {
    if (forja_ui.estilos_n < FORJA_UI_MAX_ESTILOS) {
        forja_ui.estilos[forja_ui.estilos_n] = *forja_ui_estilo();
        forja_ui.estilos_n++;
    }
}

void forja_ui_quitar_estilo(void) {
    if (forja_ui.estilos_n > 1) forja_ui.estilos_n--;
}

/* ── métricas ───────────────────────────────────────────────────────────── */
double forja_ui_latencia_ms(void) { return forja_ui.ultimo_ms; }
double forja_ui_latencia_promedio_ms(void) {
    return forja_ui.frames > 0 ? forja_ui.total_ms / (double)forja_ui.frames : 0.0;
}
int64_t forja_ui_frames(void) { return forja_ui.frames; }
int64_t forja_ui_ancho(void) { return forja_ui.ancho; }
int64_t forja_ui_alto(void) { return forja_ui.alto; }
double forja_ui_raton_x(void) { return forja_ui.mx; }
double forja_ui_raton_y(void) { return forja_ui.my; }
int64_t forja_ui_pulsado(void) { return forja_ui.pulsado; }

/* ── entrada guionada (tests y headless) ────────────────────────────────── */
void forja_ui_mover(double x, double y) {
    forja_ui.mx = x;
    forja_ui.my = y;
}

void forja_ui_pulsar(void) {
    forja_ui.pulsado = 1;
    forja_ui.recien_pulsado = 1;
}

void forja_ui_soltar(void) {
    forja_ui.pulsado = 0;
    forja_ui.recien_soltado = 1;
}

void forja_ui_tecla(int64_t codigo) {
    if (forja_ui.teclas_n < FORJA_UI_MAX_TECLAS) forja_ui.teclas[forja_ui.teclas_n++] = (int)codigo;
}
