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
#include <time.h>
#ifdef __ANDROID__
#include <android/log.h>
#endif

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
    int mono;
} ForjaUiEstilo;

typedef struct {
    int64_t id;
    /* Etiqueta del campo: el id es la posición del widget en el cuadro, así que
     * sin la etiqueta dos campos de pestañas distintas en la misma posición
     * compartirían el texto editado. */
    char etiqueta[64];
    char texto[FORJA_UI_MAX_TEXTO];
    int inicializado;
    int cursor;
    int ancla;
    int multilinea;
    int press_cursor;
    int press_ancla;
} ForjaUiCampo;

typedef enum { OP_LLENAR, OP_REDONDO, OP_BORDE, OP_LINEA, OP_ANILLO, OP_TEXTO, OP_IMAGEN, OP_IMAGEN_TINTE } ForjaUiTipoOp;

typedef struct {
    int32_t tipo;
    int32_t alineacion;
    int32_t peso;
    int32_t mono;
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
    int mono;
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
    int64_t scroll_clave_forzada;
    int64_t scroll_mem_id[16];
    double scroll_mem_off[16];
    int scroll_mem_n;
    double last_panel_x, last_panel_y, last_panel_w;
    int scroll_ir_final;
    int64_t teclado_pedido;
    int panel_op_bg[FORJA_UI_MAX_PILAS + 2];
    int panel_op_borde[FORJA_UI_MAX_PILAS + 2];
    double scroll_offset;
    double scroll_content_h;
    double scroll_view_x0, scroll_view_y0, scroll_view_x1, scroll_view_y1;
    double scroll_press_y, scroll_press_offset;
    int scroll_candidato, scroll_arrastrando, scroll_hubo_arrastre;
    double scroll_vel, scroll_prev_offset;
    int64_t scroll_ultimo_ms;
    int scroll_n;
    double reserva_inferior;
    int nav_primera, nav_animando, nav_n;
    int64_t nav_sel_prev, nav_from_sel;
    double nav_anim_ini;
    double nav_w[16], nav_from_w[16], nav_to_w[16];
    double scroll_stack_ly[4], scroll_stack_offset[4], scroll_stack_view_y1[4];
    int scroll_stack_clip_activo[4];
    int scroll_stack_clip_x0[4], scroll_stack_clip_y0[4];
    int scroll_stack_clip_x1[4], scroll_stack_clip_y1[4];
    int64_t id_siguiente;
    int64_t activo_widget;
    int64_t atajo_ui;
    int64_t atras_ui;
    int64_t foco_widget;
    double foco_rx, foco_ry, foco_rw, foco_rh;
    int foco_rvalido;
    int64_t campo_drag_id;
    int campo_drag;
    int64_t campo_ultimo_id;
    double campo_ultimo_ms;
    int campo_ultimo_doble;
    int campo_press_idx;
    int forzar_activo;
    char *portapapeles;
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
    /* modal (`_ui_modal_abrir`): panel centrado encima del contenido. */
    int modal_prev;
    int modal_input_bloq;
    int modal_en;
    int modal_guardado;
    double modal_h;
    double modal_rect_x, modal_rect_y, modal_rect_w, modal_rect_h;
    double modal_prev_lx, modal_prev_ly, modal_prev_der;
    double modal_prev_fx, modal_prev_fy, modal_prev_fa, modal_prev_cw, modal_prev_min;
    int modal_prev_en_fila, modal_prev_cols;
    int modal_prev_clip_activo;
    int modal_prev_clip_x0, modal_prev_clip_y0, modal_prev_clip_x1, modal_prev_clip_y1;
    /* barra flotante (`_ui_barra_abrir`): píldora inferior para acciones. */
    int barra_guardado;
    double barra_prev_lx, barra_prev_ly, barra_prev_der;
    double barra_prev_fx, barra_prev_fy, barra_prev_fa, barra_prev_cw, barra_prev_min;
    int barra_prev_en_fila, barra_prev_cols;
    int barra_prev_clip_activo;
    int barra_prev_clip_x0, barra_prev_clip_y0, barra_prev_clip_x1, barra_prev_clip_y1;
    /* Alto de cada tarjeta medido en el cuadro anterior (auto-alto). */
    double *tarjetas_h;
    int tarjetas_n;
    int tarjetas_cap;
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

int forja_ui_margen_inferior_px = 0;
int forja_ui_margen_superior_px = 0;
int forja_ui_sistema_oscuro = 1;
int forja_ui_margen_teclado_px = 0;

static ForjaUi forja_ui;

static double forja_ui_ancho_logico(const char *s, int64_t tam, int peso, int mono);
static ForjaUiColor forja_ui_mezcla_color(ForjaUiColor a, ForjaUiColor b, double t);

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
    e->mono = 0;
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

static ForjaUiFuente *forja_ui_fuente(int64_t tam, int peso, int mono);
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

static double forja_ui_texto_ancho_peso(const char *s, int64_t tam, int peso, int mono) {
    if (!s || !s[0]) return 0.0;
    ForjaUiFuente *f = forja_ui_fuente(tam, peso, mono);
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
                                  double ancho, ForjaUiColor c, int64_t tam, int alineacion, int peso, int mono) {
    if (!s || !s[0] || !forja_ui.datos) return;
    ForjaUiFuente *f = forja_ui_fuente(tam, peso, mono);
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

static int forja_win_fuente_txt = 0, forja_win_fuente_code = 0, forja_win_fuentes_hecho = 0;
static void forja_ui_fuentes_win(void) {
    if (forja_win_fuentes_hecho) return;
    forja_win_fuentes_hecho = 1;
    /* Fuentes incluidas con la app (OFL): Atkinson Hyperlegible + Cascadia Mono. */
    forja_win_fuente_txt = AddFontResourceExA("fuente_texto.ttf", 0x10, NULL) > 0
                        || AddFontResourceExA("fuente_texto_bold.ttf", 0x10, NULL) > 0;
    forja_win_fuente_code = AddFontResourceExA("fuente_codigo.ttf", 0x10, NULL) > 0;
}

static ForjaUiFuente *forja_ui_fuente(int64_t tam, int peso, int mono) {
    for (int i = 0; i < forja_ui.fuentes_n; i++) {
        if (forja_ui.fuentes[i].tam == tam && forja_ui.fuentes[i].peso == peso
            && forja_ui.fuentes[i].mono == mono) {
            return &forja_ui.fuentes[i];
        }
    }
    if (forja_ui.fuentes_n >= FORJA_UI_MAX_FUENTES) return &forja_ui.fuentes[0];
    ForjaUiFuente *f = &forja_ui.fuentes[forja_ui.fuentes_n++];
    memset(f, 0, sizeof *f);
    f->tam = tam;
    f->peso = peso;
    f->mono = mono;
    for (int i = 0; i < 1024; i++) f->cp_cell[i] = -1;
    forja_ui_fuentes_win();
    const char *cara = mono ? (forja_win_fuente_code ? "Cascadia Mono" : "Consolas")
                            : (forja_win_fuente_txt ? "Atkinson Hyperlegible" : "Segoe UI");
    f->h = (void *)CreateFontA(-(int)tam, 0, 0, 0, peso, FALSE, FALSE, FALSE, DEFAULT_CHARSET,
                               OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY,
                               mono ? (FIXED_PITCH | FF_MODERN) : (DEFAULT_PITCH | FF_SWISS), cara);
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

static unsigned char *forja_ttf_datos_cache[4];
static long forja_ttf_largo_cache[4];
static int forja_ttf_intentado[4];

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

static unsigned char *forja_ui_ttf_datos(int peso, int mono, long *largo_out) {
    int negrita = peso >= 600 ? 1 : 0;
    int idx = (mono ? 2 : 0) + negrita;
    if (!forja_ttf_intentado[idx]) {
        forja_ttf_intentado[idx] = 1;
        const char *env = mono ? getenv("FORJA_UI_FUENTE_CODIGO")
                         : (negrita ? getenv("FORJA_UI_FUENTE_NEGRITA") : getenv("FORJA_UI_FUENTE"));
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
        static const char *mono_lista[] = {
            "/system/fonts/DejaVuSansMono.ttf",
            "/system/fonts/DroidSansMono.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
            "/usr/share/fonts/truetype/noto/NotoSansMono-Regular.ttf",
            "/System/Library/Fonts/SFNSMono.ttf",
            NULL
        };
        const char **lista = mono ? mono_lista : (negrita ? neg : reg);
        const char *bundled = mono ? "fuente_codigo.ttf"
                            : (negrita ? "fuente_texto_bold.ttf" : "fuente_texto.ttf");
        long largo = 0;
        unsigned char *d = NULL;
        if (env && env[0]) d = forja_ui_leer_todo(env, &largo);
        if (!d) d = forja_ui_leer_todo(bundled, &largo);
        for (int i = 0; !d && lista[i]; i++) d = forja_ui_leer_todo(lista[i], &largo);
        if (!d && negrita && !mono) {
            long l2 = 0;
            d = forja_ui_ttf_datos(0, mono, &l2);
            largo = l2;
        }
        if (!d && negrita && mono) {
            long l2 = 0;
            d = forja_ui_ttf_datos(peso, 0, &l2);
            largo = l2;
        }
        if (!d && mono) {
            long l2 = 0;
            d = forja_ui_ttf_datos(peso, 0, &l2);
            largo = l2;
        }
        forja_ttf_datos_cache[idx] = d;
        forja_ttf_largo_cache[idx] = largo;
    }
    *largo_out = forja_ttf_largo_cache[idx];
    return forja_ttf_datos_cache[idx];
}

static ForjaUiFuente *forja_ui_fuente(int64_t tam, int peso, int mono) {
    for (int i = 0; i < forja_ui.fuentes_n; i++) {
        if (forja_ui.fuentes[i].tam == tam && forja_ui.fuentes[i].peso == peso
            && forja_ui.fuentes[i].mono == mono) {
            return &forja_ui.fuentes[i];
        }
    }
    if (forja_ui.fuentes_n >= FORJA_UI_MAX_FUENTES) return &forja_ui.fuentes[0];
    ForjaUiFuente *f = &forja_ui.fuentes[forja_ui.fuentes_n++];
    memset(f, 0, sizeof *f);
    f->tam = tam;
    f->peso = peso;
    f->mono = mono;
    for (int i = 0; i < 1024; i++) f->cp_cell[i] = -1;
    ForjaTtfCtx *ctx = (ForjaTtfCtx *)calloc(1, sizeof(ForjaTtfCtx));
    f->h = ctx;
    f->alto = (int)tam + 2;
    f->cell_w = (int)tam + 8;
    long largo = 0;
    unsigned char *datos = forja_ui_ttf_datos(peso, mono, &largo);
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


/* ── VectorDrawable XML nativo (iconos M3) ──────────────────────────────── */
typedef struct { double a, b, c, d, e, f; } ForjaUiMat;
typedef struct { float x1, y1, x2, y2; } ForjaUiVSeg;
typedef struct {
    ForjaUiVSeg *segs;
    int n, cap;
    unsigned char r, g, b, a;
} ForjaUiVPath;
typedef struct {
    ForjaUiVPath paths[32];
    int n;
    double vw, vh;
} ForjaUiVDraw;

static ForjaUiMat vu_mat_ident(void) {
    ForjaUiMat m = {1, 0, 0, 1, 0, 0};
    return m;
}
static ForjaUiMat vu_mat_mul(ForjaUiMat m1, ForjaUiMat m2) {
    ForjaUiMat r;
    r.a = m1.a * m2.a + m1.c * m2.b;
    r.b = m1.b * m2.a + m1.d * m2.b;
    r.c = m1.a * m2.c + m1.c * m2.d;
    r.d = m1.b * m2.c + m1.d * m2.d;
    r.e = m1.a * m2.e + m1.c * m2.f + m1.e;
    r.f = m1.b * m2.e + m1.d * m2.f + m1.f;
    return r;
}
static ForjaUiMat vu_mat_traslado(double x, double y) {
    ForjaUiMat m = {1, 0, 0, 1, x, y};
    return m;
}
static ForjaUiMat vu_mat_escala(double x, double y) {
    ForjaUiMat m = {x, 0, 0, y, 0, 0};
    return m;
}
static ForjaUiMat vu_mat_rotacion(double deg) {
    double r = deg * 3.14159265358979323846 / 180.0;
    double c = cos(r), s = sin(r);
    ForjaUiMat m = {c, s, -s, c, 0, 0};
    return m;
}
static void vu_punto(ForjaUiMat m, double x, double y, double *ox, double *oy) {
    *ox = m.a * x + m.c * y + m.e;
    *oy = m.b * x + m.d * y + m.f;
}
static void vu_path_add_seg(ForjaUiVPath *p, ForjaUiMat m, double x1, double y1, double x2, double y2) {
    double ax, ay, bx, by;
    vu_punto(m, x1, y1, &ax, &ay);
    vu_punto(m, x2, y2, &bx, &by);
    if (fabs(ax - bx) < 1e-6 && fabs(ay - by) < 1e-6) return;
    if (p->n >= p->cap) {
        int nc = p->cap ? p->cap * 2 : 64;
        ForjaUiVSeg *ns = (ForjaUiVSeg *)realloc(p->segs, (size_t)nc * sizeof(ForjaUiVSeg));
        if (!ns) return;
        p->segs = ns;
        p->cap = nc;
    }
    ForjaUiVSeg *sg = &p->segs[p->n++];
    sg->x1 = (float)ax; sg->y1 = (float)ay;
    sg->x2 = (float)bx; sg->y2 = (float)by;
}

static int vu_xml_attr(const char *tag, const char *name, char *out, size_t cap) {
    size_t nl = strlen(name);
    const char *p = tag;
    while ((p = strstr(p, name)) != NULL) {
        char prev = (p == tag) ? ' ' : p[-1];
        int ok_prev = (prev == ' ' || prev == '\t' || prev == '\n' || prev == '\r' || prev == ':' || prev == '<');
        if (ok_prev && p[nl] == '=') {
            const char *q = p + nl + 1;
            while (*q == ' ' || *q == '\t') q++;
            if (*q == '"' || *q == '\'') {
                char quote = *q++;
                const char *e = strchr(q, quote);
                if (!e) return 0;
                size_t len = (size_t)(e - q);
                if (len >= cap) len = cap - 1;
                memcpy(out, q, len);
                out[len] = '\0';
                return 1;
            }
        }
        p += nl;
    }
    return 0;
}

static int vu_leer_num(const char **pp, double *out) {
    const char *p = *pp;
    while (*p == ' ' || *p == '\t' || *p == '\n' || *p == '\r' || *p == ',') p++;
    if (!*p) return 0;
    if (!((*p >= '0' && *p <= '9') || *p == '-' || *p == '+' || *p == '.')) return 0;
    char *fin = NULL;
    double v = strtod(p, &fin);
    if (fin == p) return 0;
    *out = v;
    *pp = fin;
    return 1;
}

static void vu_cubica(ForjaUiVPath *vp, ForjaUiMat m, double x0, double y0, double x1, double y1,
                      double x2, double y2, double x3, double y3) {
    double px = x0, py = y0;
    for (int i = 1; i <= 10; i++) {
        double t = (double)i / 10.0, u = 1.0 - t;
        double x = u*u*u*x0 + 3*u*u*t*x1 + 3*u*t*t*x2 + t*t*t*x3;
        double y = u*u*u*y0 + 3*u*u*t*y1 + 3*u*t*t*y2 + t*t*t*y3;
        vu_path_add_seg(vp, m, px, py, x, y);
        px = x; py = y;
    }
}

static void vu_arco(ForjaUiVPath *vp, ForjaUiMat m, double x0, double y0, double rx, double ry,
                    double rot_deg, int large_arc, int sweep, double x1, double y1) {
    if (rx == 0.0 || ry == 0.0) { vu_path_add_seg(vp, m, x0, y0, x1, y1); return; }
    rx = fabs(rx); ry = fabs(ry);
    double phi = rot_deg * 3.14159265358979323846 / 180.0;
    double cp = cos(phi), sp = sin(phi);
    double dx = (x0 - x1) / 2.0, dy = (y0 - y1) / 2.0;
    double xp = cp * dx + sp * dy;
    double yp = -sp * dx + cp * dy;
    double lam = (xp * xp) / (rx * rx) + (yp * yp) / (ry * ry);
    if (lam > 1.0) { double sc = sqrt(lam); rx *= sc; ry *= sc; }
    double num = rx * rx * ry * ry - rx * rx * yp * yp - ry * ry * xp * xp;
    double den = rx * rx * yp * yp + ry * ry * xp * xp;
    double coef = den > 1e-12 ? sqrt(fmax(0.0, num / den)) : 0.0;
    if (large_arc == sweep) coef = -coef;
    double cxp = coef * (rx * yp / ry);
    double cyp = coef * (-ry * xp / rx);
    double cx = cp * cxp - sp * cyp + (x0 + x1) / 2.0;
    double cy = sp * cxp + cp * cyp + (y0 + y1) / 2.0;
    double ux = (xp - cxp) / rx, uy = (yp - cyp) / ry;
    double vx = (-xp - cxp) / rx, vy = (-yp - cyp) / ry;
    double th1 = atan2(uy, ux);
    double dth = atan2(ux * vy - uy * vx, ux * vx + uy * vy);
    if (!sweep && dth > 0) dth -= 2.0 * 3.14159265358979323846;
    if (sweep && dth < 0) dth += 2.0 * 3.14159265358979323846;
    int steps = (int)ceil(fabs(dth) / (3.14159265358979323846 / 14.0));
    if (steps < 4) steps = 4;
    if (steps > 64) steps = 64;
    double px = x0, py = y0;
    for (int i = 1; i <= steps; i++) {
        double th = th1 + dth * (double)i / (double)steps;
        double x = cx + rx * cos(th) * cp - ry * sin(th) * sp;
        double y = cy + rx * cos(th) * sp + ry * sin(th) * cp;
        vu_path_add_seg(vp, m, px, py, x, y);
        px = x; py = y;
    }
}

static void vu_parse_pathdata(ForjaUiVPath *vp, ForjaUiMat m, const char *d) {
    const char *p = d;
    double cx = 0, cy = 0, sx = 0, sy = 0;
    double lcx = 0, lcy = 0, qcx = 0, qcy = 0;
    char cmd = 0, prev = 0;
    int inicio_sub = 1;
    while (*p) {
        while (*p == ' ' || *p == '\t' || *p == '\n' || *p == '\r' || *p == ',') p++;
        if (!*p) break;
        if ((*p >= 'A' && *p <= 'Z') || (*p >= 'a' && *p <= 'z')) {
            cmd = *p++;
        } else if (!cmd) break;
        char c = cmd;
        int rel = (c >= 'a' && c <= 'z');
        char up = rel ? (char)(c - 'a' + 'A') : c;
        if (up == 'Z') {
            if (!inicio_sub) vu_path_add_seg(vp, m, cx, cy, sx, sy);
            cx = sx; cy = sy; inicio_sub = 1; prev = 'Z';
            continue;
        }
        double a[8];
        int need = 0;
        switch (up) {
            case 'M': case 'L': case 'T': need = 2; break;
            case 'H': case 'V': need = 1; break;
            case 'C': need = 6; break;
            case 'S': case 'Q': need = 4; break;
            case 'A': need = 7; break;
            default: return;
        }
        for (int i = 0; i < need; i++) {
            if (!vu_leer_num(&p, &a[i])) return;
        }
        double ox = cx, oy = cy;
        if (up == 'M') {
            cx = rel ? cx + a[0] : a[0];
            cy = rel ? cy + a[1] : a[1];
            sx = cx; sy = cy; inicio_sub = 0;
            cmd = rel ? 'l' : 'L';
        } else if (up == 'L') {
            double nx = rel ? cx + a[0] : a[0];
            double ny = rel ? cy + a[1] : a[1];
            vu_path_add_seg(vp, m, cx, cy, nx, ny);
            cx = nx; cy = ny;
        } else if (up == 'H') {
            double nx = rel ? cx + a[0] : a[0];
            vu_path_add_seg(vp, m, cx, cy, nx, cy);
            cx = nx;
        } else if (up == 'V') {
            double ny = rel ? cy + a[0] : a[0];
            vu_path_add_seg(vp, m, cx, cy, cx, ny);
            cy = ny;
        } else if (up == 'C') {
            double x1 = rel ? cx + a[0] : a[0], y1 = rel ? cy + a[1] : a[1];
            double x2 = rel ? cx + a[2] : a[2], y2 = rel ? cy + a[3] : a[3];
            double x3 = rel ? cx + a[4] : a[4], y3 = rel ? cy + a[5] : a[5];
            vu_cubica(vp, m, cx, cy, x1, y1, x2, y2, x3, y3);
            lcx = x2; lcy = y2; cx = x3; cy = y3;
        } else if (up == 'S') {
            double x1 = cx, y1 = cy;
            if (prev == 'C' || prev == 'S') { x1 = 2 * cx - lcx; y1 = 2 * cy - lcy; }
            double x2 = rel ? cx + a[0] : a[0], y2 = rel ? cy + a[1] : a[1];
            double x3 = rel ? cx + a[2] : a[2], y3 = rel ? cy + a[3] : a[3];
            vu_cubica(vp, m, cx, cy, x1, y1, x2, y2, x3, y3);
            lcx = x2; lcy = y2; cx = x3; cy = y3;
        } else if (up == 'Q') {
            double qx = rel ? cx + a[0] : a[0], qy = rel ? cy + a[1] : a[1];
            double ex = rel ? cx + a[2] : a[2], ey = rel ? cy + a[3] : a[3];
            double x1 = cx + 2.0 / 3.0 * (qx - cx), y1 = cy + 2.0 / 3.0 * (qy - cy);
            double x2 = ex + 2.0 / 3.0 * (qx - ex), y2 = ey + 2.0 / 3.0 * (qy - ey);
            vu_cubica(vp, m, cx, cy, x1, y1, x2, y2, ex, ey);
            qcx = qx; qcy = qy; cx = ex; cy = ey;
        } else if (up == 'T') {
            double qx = cx, qy = cy;
            if (prev == 'Q' || prev == 'T') { qx = 2 * cx - qcx; qy = 2 * cy - qcy; }
            double ex = rel ? cx + a[0] : a[0], ey = rel ? cy + a[1] : a[1];
            double x1 = cx + 2.0 / 3.0 * (qx - cx), y1 = cy + 2.0 / 3.0 * (qy - cy);
            double x2 = ex + 2.0 / 3.0 * (qx - ex), y2 = ey + 2.0 / 3.0 * (qy - ey);
            vu_cubica(vp, m, cx, cy, x1, y1, x2, y2, ex, ey);
            qcx = qx; qcy = qy; cx = ex; cy = ey;
        } else if (up == 'A') {
            double rx = a[0], ry = a[1], rot = a[2];
            int large_arc = (int)a[3] != 0, sweep = (int)a[4] != 0;
            double ex = rel ? cx + a[5] : a[5], ey = rel ? cy + a[6] : a[6];
            vu_arco(vp, m, cx, cy, rx, ry, rot, large_arc, sweep, ex, ey);
            cx = ex; cy = ey;
        }
        prev = up;
    }
}

static int vu_parse_color(const char *txt, unsigned char *r, unsigned char *g, unsigned char *b, unsigned char *a) {
    if (!txt || !txt[0]) return 0;
    if (strstr(txt, "transparent")) { *r = *g = *b = *a = 0; return 1; }
    if (txt[0] != '#') return 0;
    const char *h = txt + 1;
    size_t n = strlen(h);
    unsigned int v = 0;
    if (n == 3 || n == 4) {
        for (size_t i = 0; i < n; i++) {
            if (!((h[i] >= '0' && h[i] <= '9') || (h[i] >= 'a' && h[i] <= 'f') || (h[i] >= 'A' && h[i] <= 'F'))) return 0;
        }
        unsigned int d[4] = {0, 0, 0, 0xF};
        for (size_t i = 0; i < n; i++) {
            char c = h[i];
            unsigned int x = (c >= '0' && c <= '9') ? (unsigned int)(c - '0') : (unsigned int)((c | 32) - 'a' + 10);
            d[i] = x * 17;
        }
        if (n == 3) { *r = (unsigned char)d[0]; *g = (unsigned char)d[1]; *b = (unsigned char)d[2]; *a = 255; }
        else { *a = (unsigned char)d[0]; *r = (unsigned char)d[1]; *g = (unsigned char)d[2]; *b = (unsigned char)d[3]; }
        return 1;
    }
    if (n != 6 && n != 8) return 0;
    for (size_t i = 0; i < n; i++) {
        char c = h[i];
        if (!((c >= '0' && c <= '9') || (c >= 'a' && c <= 'f') || (c >= 'A' && c <= 'F'))) return 0;
    }
    for (size_t i = 0; i < n; i++) {
        char c = h[i];
        unsigned int x = (c >= '0' && c <= '9') ? (unsigned int)(c - '0') : (unsigned int)((c | 32) - 'a' + 10);
        v = (v << 4) | x;
    }
    if (n == 6) { *r = (v >> 16) & 255; *g = (v >> 8) & 255; *b = v & 255; *a = 255; }
    else { *a = (v >> 24) & 255; *r = (v >> 16) & 255; *g = (v >> 8) & 255; *b = v & 255; }
    return 1;
}

/* Convierte un VectorDrawable XML en una textura RGBA (48x48) con supersampling. */
static uint32_t *forja_ui_vector_cargar(const char *ruta, int *out_w, int *out_h) {
    FILE *f = fopen(ruta, "rb");
    if (!f) return NULL;
    fseek(f, 0, SEEK_END);
    long len = ftell(f);
    if (len <= 0 || len > 4 * 1024 * 1024) { fclose(f); return NULL; }
    fseek(f, 0, SEEK_SET);
    char *xml = (char *)malloc((size_t)len + 1);
    if (!xml) { fclose(f); return NULL; }
    size_t rd = fread(xml, 1, (size_t)len, f);
    fclose(f);
    xml[rd] = '\0';
    ForjaUiVDraw vd;
    memset(&vd, 0, sizeof vd);
    vd.vw = 24.0; vd.vh = 24.0;
    ForjaUiMat actual = vu_mat_ident();
    ForjaUiMat pila[8];
    int pila_n = 0;
    char *p = xml;
    while ((p = strchr(p, '<')) != NULL) {
        char *q = strchr(p, '>');
        if (!q) break;
        *q = '\0';
        char *tag = p + 1;
        while (*tag == ' ' || *tag == '\t' || *tag == '\n' || *tag == '\r') tag++;
        int cierre = (*tag == '/');
        if (cierre) tag++;
        if (strncmp(tag, "vector", 6) == 0 && (tag[6] == ' ' || tag[6] == '\t' || tag[6] == '\n' || tag[6] == '\r' || tag[6] == '\0')) {
            char val[64];
            if (vu_xml_attr(tag, "viewportWidth", val, sizeof val)) { double v = atof(val); if (v > 0 && v < 4096) vd.vw = v; }
            if (vu_xml_attr(tag, "viewportHeight", val, sizeof val)) { double v = atof(val); if (v > 0 && v < 4096) vd.vh = v; }
        } else if (!cierre && strncmp(tag, "group", 5) == 0 && (tag[5] == ' ' || tag[5] == '\t' || tag[5] == '\n' || tag[5] == '\r' || tag[5] == '\0')) {
            if (pila_n < 8) pila[pila_n++] = actual;
            char val[64];
            double tx = 0, ty = 0, sx = 1, sy = 1, rot = 0, px = 0, py = 0;
            if (vu_xml_attr(tag, "translateX", val, sizeof val)) tx = atof(val);
            if (vu_xml_attr(tag, "translateY", val, sizeof val)) ty = atof(val);
            if (vu_xml_attr(tag, "scaleX", val, sizeof val)) sx = atof(val);
            if (vu_xml_attr(tag, "scaleY", val, sizeof val)) sy = atof(val);
            if (vu_xml_attr(tag, "rotation", val, sizeof val)) rot = atof(val);
            if (vu_xml_attr(tag, "pivotX", val, sizeof val)) px = atof(val);
            if (vu_xml_attr(tag, "pivotY", val, sizeof val)) py = atof(val);
            ForjaUiMat local = vu_mat_traslado(tx, ty);
            local = vu_mat_mul(local, vu_mat_traslado(px, py));
            local = vu_mat_mul(local, vu_mat_rotacion(rot));
            local = vu_mat_mul(local, vu_mat_escala(sx, sy));
            local = vu_mat_mul(local, vu_mat_traslado(-px, -py));
            actual = vu_mat_mul(actual, local);
        } else if (cierre && strncmp(tag, "group", 5) == 0) {
            if (pila_n > 0) actual = pila[--pila_n];
        } else if (!cierre && strncmp(tag, "path", 4) == 0 && (tag[4] == ' ' || tag[4] == '\t' || tag[4] == '\n' || tag[4] == '\r' || tag[4] == '\0')) {
            if (vd.n < 32) {
                char datos[8192], color[64], alpha_txt[32];
                if (vu_xml_attr(tag, "pathData", datos, sizeof datos)) {
                    ForjaUiVPath *vp = &vd.paths[vd.n];
                    memset(vp, 0, sizeof *vp);
                    vp->r = 0; vp->g = 0; vp->b = 0; vp->a = 255;
                    if (vu_xml_attr(tag, "fillColor", color, sizeof color)) {
                        unsigned char rr, gg, bb, aa;
                        if (vu_parse_color(color, &rr, &gg, &bb, &aa)) {
                            vp->r = rr; vp->g = gg; vp->b = bb; vp->a = aa;
                        } else if (strstr(color, "transparent")) {
                            vp->a = 0;
                        }
                    }
                    if (vu_xml_attr(tag, "fillAlpha", alpha_txt, sizeof alpha_txt)) {
                        double fa = atof(alpha_txt);
                        if (fa < 0) fa = 0; if (fa > 1) fa = 1;
                        vp->a = (unsigned char)((double)vp->a * fa + 0.5);
                    }
                    if (vp->a > 0) {
                        vu_parse_pathdata(vp, actual, datos);
                        if (vp->n > 0) vd.n++;
                        else free(vp->segs);
                    }
                }
            }
        }
        char *sig = q + 1;
        *q = '>';
        p = sig;
    }
    free(xml);
    if (vd.n == 0) return NULL;
    const int W = 48, H = 48, SS = 3;
    uint32_t *px = (uint32_t *)calloc((size_t)W * (size_t)H, sizeof(uint32_t));
    if (!px) return NULL;
    double scale = (double)W / vd.vw;
    if ((double)H / vd.vh < scale) scale = (double)H / vd.vh;
    double offx = (W - vd.vw * scale) / 2.0;
    double offy = (H - vd.vh * scale) / 2.0;
    for (int py = 0; py < H; py++) {
        for (int pxx = 0; pxx < W; pxx++) {
            double sum_a = 0, sum_r = 0, sum_g = 0, sum_b = 0;
            for (int sy = 0; sy < SS; sy++) {
                for (int sx = 0; sx < SS; sx++) {
                    double vx = ((double)pxx + ((double)sx + 0.5) / SS - offx) / scale;
                    double vy = ((double)py + ((double)sy + 0.5) / SS - offy) / scale;
                    int hit = -1;
                    for (int k = 0; k < vd.n; k++) {
                        ForjaUiVPath *vp = &vd.paths[k];
                        int wind = 0;
                        for (int i = 0; i < vp->n; i++) {
                            ForjaUiVSeg *sg = &vp->segs[i];
                            double x1 = sg->x1, y1 = sg->y1, x2 = sg->x2, y2 = sg->y2;
                            if (y1 <= vy) {
                                if (y2 > vy) {
                                    double isLeft = (x2 - x1) * (vy - y1) - (vx - x1) * (y2 - y1);
                                    if (isLeft > 0) wind++;
                                }
                            } else {
                                if (y2 <= vy) {
                                    double isLeft = (x2 - x1) * (vy - y1) - (vx - x1) * (y2 - y1);
                                    if (isLeft < 0) wind--;
                                }
                            }
                        }
                        if (wind != 0) hit = k;
                    }
                    if (hit >= 0) {
                        ForjaUiVPath *vp = &vd.paths[hit];
                        double aa = (double)vp->a / 255.0;
                        sum_a += aa;
                        sum_r += aa * (double)vp->r;
                        sum_g += aa * (double)vp->g;
                        sum_b += aa * (double)vp->b;
                    }
                }
            }
            if (sum_a > 0.0) {
                double cover = sum_a / (double)(SS * SS);
                unsigned char al = (unsigned char)(cover * 255.0 + 0.5);
                unsigned char rr = (unsigned char)(sum_r / sum_a + 0.5);
                unsigned char gg = (unsigned char)(sum_g / sum_a + 0.5);
                unsigned char bb = (unsigned char)(sum_b / sum_a + 0.5);
                px[py * W + pxx] = ((uint32_t)al << 24) | ((uint32_t)rr << 16) | ((uint32_t)gg << 8) | bb;
            }
        }
    }
    for (int k = 0; k < vd.n; k++) free(vd.paths[k].segs);
    *out_w = W; *out_h = H;
    return px;
}

static ForjaUiImagen *forja_ui_imagen_cargar(const char *ruta) {
    if (!ruta || !ruta[0]) return NULL;
    ForjaUiImagen *ya = forja_ui_imagen_buscar(ruta);
    if (ya) return ya;
    if (forja_ui.imagenes_n >= FORJA_UI_MAX_IMAGENES) return NULL;
    size_t rl = strlen(ruta);
    if (rl >= 4 && strcmp(ruta + rl - 4, ".xml") == 0) {
        int vw = 0, vh = 0;
        uint32_t *vpx = forja_ui_vector_cargar(ruta, &vw, &vh);
        if (!vpx) return NULL;
        ForjaUiImagen *im = &forja_ui.imagenes[forja_ui.imagenes_n++];
        memset(im, 0, sizeof *im);
        snprintf(im->ruta, sizeof im->ruta, "%s", ruta);
        im->ancho = vw;
        im->alto = vh;
        im->px = vpx;
        return im;
    }
    int w = 0, h = 0, canales = 0;
    unsigned char *rgba = stbi_load(ruta, &w, &h, &canales, 4);
    if (!rgba || w <= 0 || h <= 0) {
        if (rgba) stbi_image_free(rgba);
        return NULL;
    }
    uint32_t *px = (uint32_t *)malloc((size_t)w * (size_t)h * 4u);
    if (!px) { stbi_image_free(rgba); return NULL; }
    for (size_t i = 0; i < (size_t)w * (size_t)h; i++) {
        px[i] = ((uint32_t)rgba[i * 4 + 3] << 24)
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

static ForjaUiOp *forja_ui_op(int32_t tipo);
static int forja_ui_guardar_texto(const char *s, int len);

static int forja_ui_imagen_tinte(double x, double y, double w, double h,
                                 const char *ruta, ForjaUiColor c) {
    const char *t = ruta ? ruta : "";
    ForjaUiImagen *im = forja_ui_imagen_cargar(t);
    if (!im) return 0;
    int len = (int)strlen(t);
    ForjaUiOp *op = forja_ui_op(OP_IMAGEN_TINTE);
    if (!op) return 0;
    int off = forja_ui_guardar_texto(t, len);
    if (off < 0) { forja_ui.lista.n--; return 0; }
    op->x = x; op->y = y; op->w = w; op->h = h; op->c = c;
    op->txt_off = off; op->txt_len = len;
    return 1;
}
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
            unsigned a00 = p00 >> 24, a10 = p10 >> 24, a01 = p01 >> 24, a11 = p11 >> 24;
            unsigned r0 = r00 * (unsigned)tx0 + r10 * (unsigned)tx;
            unsigned g0 = g00 * (unsigned)tx0 + g10 * (unsigned)tx;
            unsigned b0 = b00 * (unsigned)tx0 + b10 * (unsigned)tx;
            unsigned a0 = a00 * (unsigned)tx0 + a10 * (unsigned)tx;
            unsigned r1 = r01 * (unsigned)tx0 + r11 * (unsigned)tx;
            unsigned g1 = g01 * (unsigned)tx0 + g11 * (unsigned)tx;
            unsigned b1 = b01 * (unsigned)tx0 + b11 * (unsigned)tx;
            unsigned a1 = a01 * (unsigned)tx0 + a11 * (unsigned)tx;
            unsigned r = (r0 * (unsigned)ty0 + r1 * (unsigned)ty) >> 16;
            unsigned g = (g0 * (unsigned)ty0 + g1 * (unsigned)ty) >> 16;
            unsigned b = (b0 * (unsigned)ty0 + b1 * (unsigned)ty) >> 16;
            unsigned av = (a0 * (unsigned)ty0 + a1 * (unsigned)ty) >> 16;
            if (av == 0) continue;
            if (av < 255) {
                unsigned inv = 255u - av;
                uint32_t d = *dst;
                unsigned dr = (d >> 16) & 255u, dg = (d >> 8) & 255u, db = d & 255u;
                r = (r * av + dr * inv) / 255u;
                g = (g * av + dg * inv) / 255u;
                b = (b * av + db * inv) / 255u;
            }
            *dst = 0xFF000000u | (r << 16) | (g << 8) | b;
        }
    }
}

static void forja_ui_imagen_tinte_r(double x, double y, double w, double h, const char *ruta, ForjaUiColor tinte) {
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
            unsigned a00 = p00 >> 24, a10 = p10 >> 24, a01 = p01 >> 24, a11 = p11 >> 24;
            unsigned r0 = r00 * (unsigned)tx0 + r10 * (unsigned)tx;
            unsigned g0 = g00 * (unsigned)tx0 + g10 * (unsigned)tx;
            unsigned b0 = b00 * (unsigned)tx0 + b10 * (unsigned)tx;
            unsigned a0 = a00 * (unsigned)tx0 + a10 * (unsigned)tx;
            unsigned r1 = r01 * (unsigned)tx0 + r11 * (unsigned)tx;
            unsigned g1 = g01 * (unsigned)tx0 + g11 * (unsigned)tx;
            unsigned b1 = b01 * (unsigned)tx0 + b11 * (unsigned)tx;
            unsigned a1 = a01 * (unsigned)tx0 + a11 * (unsigned)tx;
            unsigned av = (a0 * (unsigned)ty0 + a1 * (unsigned)ty) >> 16;
            if (av == 0) continue;
            unsigned r = (unsigned)tinte.r;
            unsigned g = (unsigned)tinte.g;
            unsigned b = (unsigned)tinte.b;
            if (av < 255) {
                unsigned inv = 255u - av;
                uint32_t d = *dst;
                unsigned dr = (d >> 16) & 255u, dg = (d >> 8) & 255u, db = d & 255u;
                r = (r * av + dr * inv) / 255u;
                g = (g * av + dg * inv) / 255u;
                b = (b * av + db * inv) / 255u;
            }
            *dst = 0xFF000000u | (r << 16) | (g << 8) | b;
        }
    }
}

static double forja_ui_texto_ancho(const char *s, int64_t tam) {
    return forja_ui_texto_ancho_peso(s, tam, FW_NORMAL, forja_ui_estilo()->mono);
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

static void forja_ui_linea_grosor(double x1, double y1, double x2, double y2, ForjaUiColor c, double grosor) {
    ForjaUiOp *op = forja_ui_op(OP_LINEA);
    if (!op) return;
    op->x = x1; op->y = y1; op->x2 = x2; op->y2 = y2; op->c = c;
    op->grosor = grosor > 0.0 ? grosor : 1.1;
}

static void forja_ui_linea(double x1, double y1, double x2, double y2, ForjaUiColor c) {
    forja_ui_linea_grosor(x1, y1, x2, y2, c, 1.1);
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
    int mono = forja_ui_estilo()->mono;
    double ancho = forja_ui_texto_ancho_peso(t, tam, peso, mono);
    ForjaUiOp *op = forja_ui_op(OP_TEXTO);
    if (!op) return;
    op->x = x; op->y = y; op->w = w; op->h = h; op->c = c;
    op->tam = tam; op->alineacion = alineacion; op->peso = peso; op->mono = mono; op->ancho = ancho;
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
        || p->mono != q->mono || p->tam != q->tam || p->x != q->x || p->y != q->y || p->w != q->w || p->h != q->h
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
            forja_ui_linea_r(x, y, op->x2 * sx, op->y2 * sy, op->c, (op->grosor > 0.0 ? op->grosor : 1.1) * avg);
            break;
        case OP_ANILLO:
            forja_ui_anillo_r(x, y, op->r * avg, op->grosor * avg,
                              op->desde, op->hasta, op->c);
            break;
        case OP_TEXTO: {
            const char *txt = op->txt_len > 0 ? l->pool + op->txt_off : "";
            int64_t tam_px = (int64_t)((double)op->tam * sy + 0.5);
            if (tam_px < 1) tam_px = 1;
            double ancho_px = forja_ui_texto_ancho_peso(txt, tam_px, op->peso, op->mono);
            forja_ui_texto_raster(x, y, w, h, txt, ancho_px, op->c,
                                  tam_px, op->alineacion, op->peso, op->mono);
            break;
        }
        case OP_IMAGEN:
            forja_ui_imagen_r(x, y, w, h,
                              op->txt_len > 0 ? l->pool + op->txt_off : "");
            break;
        case OP_IMAGEN_TINTE:
            forja_ui_imagen_tinte_r(x, y, w, h,
                                    op->txt_len > 0 ? l->pool + op->txt_off : "",
                                    op->c);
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
        case WM_KEYDOWN:
            if (w == VK_ESCAPE) forja_ui.atras_ui++;
            if (GetKeyState(VK_CONTROL) < 0) {
                if (w == 'Z' || w == 'z') forja_ui.atajo_ui = 1;
                else if (w == 'Y' || w == 'y') forja_ui.atajo_ui = 2;
            }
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
    int64_t usable_ph = ph;
    if (forja_ui_margen_inferior_px > 0 && forja_ui_margen_inferior_px < ph) {
        usable_ph = ph - (int64_t)forja_ui_margen_inferior_px;
    }
    int64_t lw = (int64_t)((double)pw / densidad + 0.5);
    int64_t lh = (int64_t)((double)usable_ph / densidad + 0.5);
    if (lw < 1) lw = 1;
    if (lh < 1) lh = 1;
    int mismo_buffer = (pw == forja_ui.ancho_px && ph == forja_ui.alto_px && forja_ui.datos != NULL);
    if (lw == forja_ui.ancho && lh == forja_ui.alto && mismo_buffer) return;
    forja_ui.ancho = lw;
    forja_ui.alto = lh;
    forja_ui.ancho_px = pw;
    forja_ui.alto_px = ph;
    forja_ui.escala_x = (double)pw / (double)lw;
    forja_ui.escala_y = (double)usable_ph / (double)lh;
    if (!mismo_buffer) {
        free(forja_ui.datos);
        forja_ui.datos = calloc((size_t)pw * (size_t)ph * 4u, 1);
        forja_ui.prev_valido = 0;
        forja_android_redimensionar_impl(pw, ph);
    }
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
    if (forja_ui.modal_input_bloq && !forja_ui.modal_en) return 0;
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

/* Enfoca un campo sólo al soltar sin arrastre, para que scrollear con el
 * dedo sobre el campo no le robe el foco ni abra el teclado. */
static void forja_ui_foco_clic(int64_t id, int hover) {
    if (forja_ui.recien_pulsado) {
        if (hover) {
            forja_ui.activo_widget = id;
        } else if (forja_ui.foco_widget == id) {
            forja_ui.foco_widget = 0;
        }
    }
    if (forja_ui.recien_soltado && forja_ui.activo_widget == id) {
        if (hover && !forja_ui.scroll_hubo_arrastre) {
            forja_ui.foco_widget = id;
            forja_ui.caret_ms = forja_ui_ahora_ms();
            forja_ui.teclado_pedido++;
        }
        forja_ui.activo_widget = 0;
    }
}

/* ── ciclo de vida ──────────────────────────────────────────────────────── */
int64_t forja_ui_iniciar(const char *titulo, int64_t ancho, int64_t alto) {
    free(forja_ui.tarjetas_h);
    forja_ui.tarjetas_h = NULL;
    free(forja_ui.portapapeles);
    forja_ui.portapapeles = NULL;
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

void forja_ui_salir(void) {
    forja_ui.cerrada = 1;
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

int forja_ui_timeout_ms(void);

void forja_ui_cuadro(void) {
#ifndef __ANDROID__
    if (!forja_ui.headless && forja_ui_timeout_ms() > 0) {
#ifdef _WIN32
        Sleep(16);
#endif
    }
#endif
    forja_ui_bombear();
    forja_ui_resolver_desplegable();
    forja_ui.inicio_ms = forja_ui_ahora_ms();
    forja_ui.modal_input_bloq = forja_ui.modal_prev;
    forja_ui.modal_prev = 0;
    forja_ui.modal_en = 0;
    forja_ui.lista.n = 0;
    forja_ui.lista.pool_usado = 0;
    forja_ui.id_siguiente = 0;
    forja_ui.cursor_texto = 0;
    ForjaUiEstilo *e = forja_ui_estilo();
    double inset_sup = (forja_ui.escala_y > 0.0 ? (double)forja_ui_margen_superior_px / forja_ui.escala_y : 0.0);
    forja_ui.lx = (double)e->padding;
    forja_ui.ly = (double)e->padding + inset_sup;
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
void forja_ui_desplazable_clave(int64_t clave) {
    forja_ui.scroll_clave_forzada = 1000000 + clave;
}

void forja_ui_desplazable(void) {
    ForjaUiEstilo *e = forja_ui_estilo();
    int modal_bloquea = forja_ui.modal_input_bloq && !forja_ui.modal_en;
    int64_t id;
    if (forja_ui.scroll_clave_forzada != 0) {
        id = forja_ui.scroll_clave_forzada;
        forja_ui.scroll_clave_forzada = 0;
    } else {
        id = ++forja_ui.id_siguiente;
    }
    double x = forja_ui.lx;
    double ancho = forja_ui_ancho_region();
    double y0 = forja_ui.ly;
    double y1 = (double)forja_ui.alto - (double)e->padding;
    if (y1 - y0 < 60.0) y1 = y0 + 60.0;
    int64_t ahora_ms = (int64_t)forja_ui_ahora_ms();
    double dt = (double)(ahora_ms - forja_ui.scroll_ultimo_ms) / 1000.0;
    if (dt < 0.0) dt = 0.0;
    if (dt > 0.05) dt = 0.05;
    if (forja_ui.scroll_id_prev != id) {
        if (forja_ui.scroll_id_prev != 0) {
            int encontrado = 0;
            for (int k = 0; k < forja_ui.scroll_mem_n; k++) {
                if (forja_ui.scroll_mem_id[k] == forja_ui.scroll_id_prev) {
                    forja_ui.scroll_mem_off[k] = forja_ui.scroll_offset;
                    encontrado = 1;
                    break;
                }
            }
            if (!encontrado && forja_ui.scroll_mem_n < 16) {
                int k = forja_ui.scroll_mem_n++;
                forja_ui.scroll_mem_id[k] = forja_ui.scroll_id_prev;
                forja_ui.scroll_mem_off[k] = forja_ui.scroll_offset;
            }
        }
        double guardado = 0.0;
        for (int k = 0; k < forja_ui.scroll_mem_n; k++) {
            if (forja_ui.scroll_mem_id[k] == id) { guardado = forja_ui.scroll_mem_off[k]; break; }
        }
        forja_ui.scroll_id_prev = id;
        forja_ui.scroll_offset = guardado;
        forja_ui.scroll_content_h = 1.0e9;
        forja_ui.scroll_vel = 0.0;
        forja_ui.scroll_prev_offset = guardado;
        forja_ui.scroll_ultimo_ms = ahora_ms;
    }
    int dentro = forja_ui.mx >= x && forja_ui.mx < x + ancho
        && forja_ui.my >= y0 && forja_ui.my < y1;
    if (modal_bloquea) {
        forja_ui.scroll_candidato = 0;
        forja_ui.scroll_arrastrando = 0;
    }
    if (!modal_bloquea && forja_ui.recien_pulsado && dentro) {
        forja_ui.scroll_candidato = 1;
        forja_ui.scroll_arrastrando = 0;
        forja_ui.scroll_hubo_arrastre = 0;
        forja_ui.scroll_press_y = forja_ui.my;
        forja_ui.scroll_press_offset = forja_ui.scroll_offset;
        forja_ui.scroll_vel = 0.0;
        forja_ui.scroll_prev_offset = forja_ui.scroll_offset;
        forja_ui.scroll_ultimo_ms = ahora_ms;
    }
    int estaba_arrastrando = forja_ui.scroll_arrastrando;
    if (!forja_ui.pulsado) {
        forja_ui.scroll_candidato = 0;
        forja_ui.scroll_arrastrando = 0;
    }
    if (forja_ui.scroll_candidato && forja_ui.pulsado && !forja_ui.scroll_arrastrando
        && fabs(forja_ui.my - forja_ui.scroll_press_y) > 6.0) {
        forja_ui.scroll_arrastrando = 1;
        forja_ui.scroll_hubo_arrastre = 1;
        forja_ui.activo_widget = 0;
        forja_ui.arrastre_widget = 0;
    }
    double maxoff = forja_ui.scroll_content_h - (y1 - y0);
    if (maxoff < 0.0) maxoff = 0.0;
    if (forja_ui.scroll_arrastrando && forja_ui.pulsado) {
        double nuevo = forja_ui.scroll_press_offset
            - (forja_ui.my - forja_ui.scroll_press_y);
        if (dt > 0.001) {
            double v = (nuevo - forja_ui.scroll_prev_offset) / dt;
            if (v > 3500.0) v = 3500.0;
            if (v < -3500.0) v = -3500.0;
            forja_ui.scroll_vel = forja_ui.scroll_vel * 0.35 + v * 0.65;
        }
        forja_ui.scroll_prev_offset = nuevo;
        forja_ui.scroll_offset = nuevo;
        forja_ui.scroll_ultimo_ms = ahora_ms;
    } else if (!forja_ui.pulsado && (estaba_arrastrando || fabs(forja_ui.scroll_vel) > 8.0)) {
        if (dt > 0.0) {
            forja_ui.scroll_offset += forja_ui.scroll_vel * dt;
            forja_ui.scroll_vel *= pow(0.92, dt * 60.0);
            if (fabs(forja_ui.scroll_vel) < 8.0) forja_ui.scroll_vel = 0.0;
        }
        forja_ui.scroll_prev_offset = forja_ui.scroll_offset;
        forja_ui.scroll_ultimo_ms = ahora_ms;
    }
    if (forja_ui.scroll_n == 0 && forja_ui.foco_widget != 0 && forja_ui.foco_rvalido) {
        double lim_inf = y1 - 12.0;
        double delta = forja_ui.foco_ry + forja_ui.foco_rh - lim_inf;
        if (delta > 1.0) {
            forja_ui.scroll_offset += delta;
            forja_ui.foco_ry -= delta;
        }
    }
    if (forja_ui.scroll_offset > maxoff) {
        forja_ui.scroll_offset = maxoff;
        if (forja_ui.scroll_vel > 0.0) forja_ui.scroll_vel = 0.0;
    }
    if (forja_ui.scroll_offset < 0.0) {
        forja_ui.scroll_offset = 0.0;
        if (forja_ui.scroll_vel < 0.0) forja_ui.scroll_vel = 0.0;
    }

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
    if (forja_ui.scroll_n <= 1) contenido += forja_ui.reserva_inferior;
    if (contenido < 0.0) contenido = 0.0;
    forja_ui.scroll_content_h = contenido;
    double maxoff = contenido - (y1 - y0);
    if (maxoff < 0.0) maxoff = 0.0;
    if (forja_ui.scroll_ir_final) {
        forja_ui.scroll_offset = maxoff;
        forja_ui.scroll_ir_final = 0;
    }
    if (forja_ui.scroll_offset > maxoff) forja_ui.scroll_offset = maxoff;
    if (forja_ui.scroll_offset < 0.0) forja_ui.scroll_offset = 0.0;
#ifndef __ANDROID__
    if (maxoff > 1.0 && forja_ui.scroll_n == 1) {
        double x0 = forja_ui.scroll_view_x0;
        double x1 = forja_ui.scroll_view_x1;
        double vista = y1 - y0;
        double thumb_h = vista * vista / contenido;
        if (thumb_h < 28.0) thumb_h = 28.0;
        if (thumb_h > vista) thumb_h = vista;
        double thumb_y = y0 + (vista - thumb_h) * (forja_ui.scroll_offset / maxoff);
        ForjaUiColor th = forja_ui_mezcla_color(e->fondo, e->texto_suave, 0.65);
        forja_ui_redondo(x1 - 5.0, thumb_y, 3.0, thumb_h, 1.5, th);
    }
#endif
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
    int modal_en_prev = forja_ui.modal_en;
    forja_ui.modal_en = 1;
    ForjaUiEstilo *e = forja_ui_estilo();
    double x = forja_ui.selector_x, y = forja_ui.selector_y;
    int64_t ih = forja_ui.selector_item_h;
    double w = forja_ui.selector_w;
    double alto = (double)(ih * forja_ui.selector_n) + 8.0;
    forja_ui_redondo(x, y + 2.0, w, alto, e->radio, e->campo);
    for (int64_t k = 0; k < forja_ui.selector_n; k++) {
        double iy = y + 4.0 + (double)(k * ih);
        int hover = forja_ui_hover(x, iy, w, (double)ih);
        if (hover) forja_ui_redondo(x + 2.0, iy, w - 4.0, (double)ih, e->radio / 2, e->acento_hover);
        forja_ui_texto_en(x + 2.0, iy, w - 4.0, (double)ih,
                          forja_ui_texto_celda(forja_ui.selector_opciones, k), e->texto, e->tam_texto, 1);
    }
    forja_ui.modal_en = modal_en_prev;
}

void forja_ui_fin_cuadro(void) {
    double t_fin_ini = forja_ui_ahora_ms();
    forja_ui_dibujar_desplegable();
    forja_ui_presentar_cambios();
    double t_pintar = forja_ui_ahora_ms();
#ifdef __ANDROID__
    if (forja_ui.con_ventana) {
        forja_android_presentar_impl(0, 0, (int)forja_ui.ancho, (int)forja_ui.alto);
    }
#endif
    double ahora = forja_ui_ahora_ms();
    forja_ui.ultimo_ms = ahora - forja_ui.inicio_ms;
    double perf_app = t_fin_ini - forja_ui.inicio_ms;
    double perf_paint = t_pintar - t_fin_ini;
    double perf_present = ahora - t_pintar;
    forja_ui.total_ms += forja_ui.ultimo_ms;
    forja_ui.frames++;
#ifdef __ANDROID__
    {
        static double perf_sum = 0.0;
        static int perf_n = 0;
        static int64_t perf_t0 = 0;
        static int perf_logs = 0;
        static double perf_max = 0.0;
        perf_sum += forja_ui.ultimo_ms;
        if (forja_ui.ultimo_ms > perf_max) perf_max = forja_ui.ultimo_ms;
        perf_n++;
        int64_t perf_now = (int64_t)forja_ui_ahora_ms();
        if (perf_t0 == 0) perf_t0 = perf_now;
        if (perf_n >= 120 && perf_logs < 200) {
            double sec = (double)(perf_now - perf_t0) / 1000.0;
            if (sec > 0.0) {
                __android_log_print(ANDROID_LOG_INFO, "ForjaPerf",
                    "fps=%.1f avg=%.2f max=%.2fms app=%.2f paint=%.2f present=%.2f ops=%d vel=%.0f",
                    (double)perf_n / sec, perf_sum / (double)perf_n, perf_max,
                    perf_app, perf_paint, perf_present, forja_ui.lista.n,
                    forja_ui.scroll_vel);
                perf_logs++;
            }
            perf_sum = 0.0; perf_max = 0.0; perf_n = 0; perf_t0 = perf_now;
        }
    }
#endif
    forja_ui.teclas_n = 0;
    forja_ui.recien_pulsado = 0;
    forja_ui.recien_soltado = 0;
#ifndef FORJA_UI_SIN_PACING
    if (!forja_ui.headless) {
        double resto = 8.0 - forja_ui.ultimo_ms;
        if (resto > 0.5) {
#ifdef _WIN32
            Sleep((DWORD)(resto + 0.5));
#elif defined(__ANDROID__) || defined(__linux__) || defined(__APPLE__)
            struct timespec espera;
            espera.tv_sec = 0;
            espera.tv_nsec = (long)(resto * 1000000.0);
            nanosleep(&espera, NULL);
#endif
        }
    }
#endif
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
    double w = forja_ui_texto_ancho_peso(t, tam, 600, forja_ui_estilo()->mono);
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
    double w;
    double x;
    if (forja_ui_en_celdas()) {
        /* Dentro de una grilla (fila_celdas/fila_responsiva) el botón ocupa
         * toda la celda: así los grids de botones quedan parejos. */
        double cw = 0.0;
        x = forja_ui_ancha_x(&cw);
        w = cw;
    } else {
        w = (double)forja_ui_texto_ancho(t, e->tam_texto) + 2.0 * (double)e->padding + 14.0;
        if (w < 96.0) w = 96.0;
        x = forja_ui_natural_x(w);
    }
    double h = forja_ui_alto_rect();
    double y = forja_ui.ly;
    int hover = forja_ui_hover(x, y, w, h);
    int click = forja_ui_clic(id, x, y, w, h);
    int apretado = hover && forja_ui.pulsado;
    ForjaUiColor fondo = apretado ? e->acento_activo : (hover ? e->acento_hover : e->acento);
    forja_ui_redondo(x, y, w, h, e->radio, fondo);
    forja_ui_borde(x, y, w, h, e->radio, e->borde);
    forja_ui_texto_en(x, y, w, h, t, e->texto, e->tam_texto, 1);
    forja_ui_avanzar(h);
    return click;
}

static void forja_ui_icono_trazo(double x1, double y1, double x2, double y2, ForjaUiColor c) {
    forja_ui_linea_grosor(x1, y1, x2, y2, c, 2.2);
}

int64_t forja_ui_boton_icono(int64_t tipo) {
    ForjaUiEstilo *e = forja_ui_estilo();
    int64_t id = forja_ui_nuevo_id();
    double h = forja_ui_alto_rect();
    double w;
    double x;
    if (forja_ui_en_celdas()) {
        double cw = 0.0;
        x = forja_ui_ancha_x(&cw);
        w = cw;
    } else {
        w = h;
        x = forja_ui_natural_x(w);
    }
    double y = forja_ui.ly;
    int hover = forja_ui_hover(x, y, w, h);
    int click = forja_ui_clic(id, x, y, w, h);
    int apretado = hover && forja_ui.pulsado;
    ForjaUiColor fondo = apretado ? e->acento_activo : (hover ? e->acento_hover : e->acento);
    forja_ui_redondo(x, y, w, h, e->radio, fondo);
    double cx = x + w / 2.0, cy = y + h / 2.0;
    ForjaUiColor ic = e->texto;
    switch (tipo) {
        case 0: /* guardar */
            forja_ui_borde(cx - 8, cy - 8, 16, 16, 2, ic);
            forja_ui_llenar(cx - 4, cy - 1, 8, 6, ic);
            forja_ui_linea_r(cx - 4, cy - 5, cx + 4, cy - 5, ic, 1.6);
            break;
        case 1: /* compilar: check */
            forja_ui_icono_trazo(cx - 7, cy, cx - 2, cy + 5, ic);
            forja_ui_icono_trazo(cx - 2, cy + 5, cx + 8, cy - 6, ic);
            break;
        case 2: /* ejecutar: play */
            for (int dy = -8; dy <= 8; dy++) {
                double f = 1.0 - (dy < 0 ? -(double)dy : (double)dy) / 9.0;
                double len = 14.0 * f;
                if (len > 0.5) forja_ui_llenar(cx - 4, cy + dy, len, 1.0, ic);
            }
            break;
        case 3: /* deshacer */
        case 4: /* rehacer */ {
            double d = (tipo == 3) ? -1.0 : 1.0;
            forja_ui_icono_trazo(cx + 7.0 * d, cy - 1, cx - 6.0 * d, cy - 1, ic);
            forja_ui_icono_trazo(cx - 6.0 * d, cy - 1, cx - 1.0 * d, cy - 6, ic);
            forja_ui_icono_trazo(cx - 6.0 * d, cy - 1, cx - 1.0 * d, cy + 4, ic);
            forja_ui_icono_trazo(cx + 7.0 * d, cy - 1, cx + 7.0 * d, cy + 5, ic);
            forja_ui_icono_trazo(cx + 7.0 * d, cy + 5, cx + 2.0 * d, cy + 7, ic);
            forja_ui_icono_trazo(cx + 2.0 * d, cy + 7, cx - 3.0 * d, cy + 5, ic);
            break;
        }
        case 5: /* fullscreen: esquinas */
        case 9: { /* salir fullscreen */
            double s = (tipo == 5) ? -1.0 : 1.0;
            double r = 8.0;
            double l = 5.0;
            forja_ui_icono_trazo(cx - r, cy - r, cx - r + l, cy - r, ic);
            forja_ui_icono_trazo(cx - r, cy - r, cx - r, cy - r + l, ic);
            forja_ui_icono_trazo(cx + r, cy - r, cx + r - l, cy - r, ic);
            forja_ui_icono_trazo(cx + r, cy - r, cx + r, cy - r + l, ic);
            forja_ui_icono_trazo(cx - r, cy + r, cx - r + l, cy + r, ic);
            forja_ui_icono_trazo(cx - r, cy + r, cx - r, cy + r - l, ic);
            forja_ui_icono_trazo(cx + r, cy + r, cx + r - l, cy + r, ic);
            forja_ui_icono_trazo(cx + r, cy + r, cx + r, cy + r - l, ic);
            (void)s;
            break;
        }
        case 6: /* atrás */
            forja_ui_icono_trazo(cx + 7, cy, cx - 6, cy, ic);
            forja_ui_icono_trazo(cx - 6, cy, cx - 1, cy - 6, ic);
            forja_ui_icono_trazo(cx - 6, cy, cx - 1, cy + 6, ic);
            break;
        case 7: /* carpeta */
            forja_ui_borde(cx - 9, cy - 5, 18, 12, 2, ic);
            forja_ui_llenar(cx - 7, cy - 7, 8, 3, ic);
            break;
        case 8: /* más / nuevo */
            forja_ui_icono_trazo(cx - 7, cy, cx + 7, cy, ic);
            forja_ui_icono_trazo(cx, cy - 7, cx, cy + 7, ic);
            break;
        default:
            forja_ui_icono_trazo(cx - 6, cy - 6, cx + 6, cy + 6, ic);
            forja_ui_icono_trazo(cx + 6, cy - 6, cx - 6, cy + 6, ic);
            break;
    }
    forja_ui_avanzar(h);
    return click;
}

int64_t forja_ui_boton_imagen(const char *ruta) {
    ForjaUiEstilo *e = forja_ui_estilo();
    int64_t id = forja_ui_nuevo_id();
    double h = forja_ui_alto_rect();
    double w;
    double x;
    if (forja_ui_en_celdas()) {
        double cw = 0.0;
        x = forja_ui_ancha_x(&cw);
        w = cw;
    } else {
        w = h;
        x = forja_ui_natural_x(w);
    }
    double y = forja_ui.ly;
    int hover = forja_ui_hover(x, y, w, h);
    int click = forja_ui_clic(id, x, y, w, h);
    int apretado = hover && forja_ui.pulsado;
    ForjaUiColor fondo = apretado ? e->acento_activo : (hover ? e->acento_hover : e->acento);
    forja_ui_redondo(x, y, w, h, e->radio, fondo);
    const char *t = ruta ? ruta : "";
    ForjaUiImagen *im = forja_ui_imagen_cargar(t);
    if (im) {
        double isz = h * 0.58;
        if (isz > 22.0) isz = 22.0;
        if (isz < 14.0) isz = 14.0;
        int len = (int)strlen(t);
        ForjaUiOp *op = forja_ui_op(OP_IMAGEN);
        if (op) {
            int off = forja_ui_guardar_texto(t, len);
            if (off < 0) {
                forja_ui.lista.n--;
            } else {
                op->x = x + (w - isz) / 2.0;
                op->y = y + (h - isz) / 2.0;
                op->w = isz;
                op->h = isz;
                op->txt_off = off;
                op->txt_len = len;
            }
        }
    }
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
    int64_t n = forja_ui_cantidad(opciones);
    double maxw = 0.0;
    for (int64_t k = 0; k < n; k++) {
        double tw = (double)forja_ui_texto_ancho(forja_ui_texto_celda(opciones, k), e->tam_texto);
        if (tw > maxw) maxw = tw;
    }
    double ancho = maxw + 2.0 * (double)e->padding + 30.0;
    if (ancho < 96.0) ancho = 96.0;
    double disponible = forja_ui_ancho_region();
    if (ancho > disponible) ancho = disponible;
    double x = forja_ui_natural_x(ancho);
    double h = forja_ui_alto_rect();
    double y0 = forja_ui.ly;
    double y = y0;
    if (etiqueta && etiqueta[0]) {
        forja_ui_texto_en(x, y0, ancho, (double)e->tam_texto + 3.0, etiqueta, e->texto_suave,
                          e->tam_texto, 0);
        y = y0 + (double)e->tam_texto + 4.0;
    }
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
    forja_ui_texto_en(x, y, ancho - 18.0, h,
                      forja_ui_texto_celda(opciones, indice), e->texto, e->tam_texto, 1);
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

static double forja_ui_ancho_logico(const char *s, int64_t tam, int peso, int mono);
static ForjaUiColor forja_ui_mezcla_color(ForjaUiColor a, ForjaUiColor b, double t);

static int forja_ui_utf8_prev(const char *s, int pos) {
    if (pos <= 0) return 0;
    pos--;
    while (pos > 0 && ((unsigned char)s[pos] & 0xC0) == 0x80) pos--;
    return pos;
}

static int forja_ui_utf8_next(const char *s, int len, int pos) {
    if (pos >= len) return len;
    pos++;
    while (pos < len && ((unsigned char)s[pos] & 0xC0) == 0x80) pos++;
    return pos;
}

static void forja_ui_campo_iniciar(ForjaUiCampo *c, const char *valor, int multilinea) {
    if (!c) return;
    if (!c->inicializado) {
        snprintf(c->texto, sizeof c->texto, "%s", valor ? valor : "");
        int len = (int)strlen(c->texto);
        c->cursor = len;
        c->ancla = len;
        c->multilinea = multilinea ? 1 : 0;
        c->inicializado = 1;
    } else {
        c->multilinea = multilinea ? 1 : 0;
        int len = (int)strlen(c->texto);
        if (c->cursor > len) c->cursor = len;
        if (c->ancla > len) c->ancla = len;
        if (c->cursor < 0) c->cursor = 0;
        if (c->ancla < 0) c->ancla = 0;
    }
}

static void forja_ui_campo_rango(ForjaUiCampo *c, int *a, int *b) {
    int x = c->cursor, y = c->ancla;
    if (x > y) { *a = y; *b = x; } else { *a = x; *b = y; }
}

static void forja_ui_campo_borrar_rango(ForjaUiCampo *c, int a, int b) {
    int len = (int)strlen(c->texto);
    if (a < 0) a = 0;
    if (b > len) b = len;
    if (b <= a) return;
    memmove(c->texto + a, c->texto + b, (size_t)(len - b + 1));
    c->cursor = a;
    c->ancla = a;
}

static void forja_ui_campo_insertar(ForjaUiCampo *c, const char *ins) {
    if (!ins || !ins[0]) return;
    int len = (int)strlen(c->texto);
    int ilen = (int)strlen(ins);
    int a, b;
    forja_ui_campo_rango(c, &a, &b);
    if (b > a) {
        memmove(c->texto + a, c->texto + b, (size_t)(len - b + 1));
        len -= (b - a);
        c->cursor = a;
        c->ancla = a;
    }
    if (len + ilen >= FORJA_UI_MAX_TEXTO) ilen = FORJA_UI_MAX_TEXTO - 1 - len;
    if (ilen <= 0) return;
    int pos = c->cursor;
    if (pos < 0) pos = 0;
    if (pos > len) pos = len;
    memmove(c->texto + pos + ilen, c->texto + pos, (size_t)(len - pos + 1));
    memcpy(c->texto + pos, ins, (size_t)ilen);
    c->cursor = pos + ilen;
    c->ancla = c->cursor;
}

#ifdef __ANDROID__
static pthread_mutex_t forja_entrada_mtx = PTHREAD_MUTEX_INITIALIZER;
static char forja_entrada_buf[2048];
static int forja_entrada_len = 0;
static int forja_entrada_borrar = 0;

void forja_ui_entrada_texto(const char *s) {
    if (!s || !s[0]) return;
    pthread_mutex_lock(&forja_entrada_mtx);
    int n = (int)strlen(s);
    if (forja_entrada_len + n >= (int)sizeof forja_entrada_buf)
        n = (int)sizeof forja_entrada_buf - 1 - forja_entrada_len;
    if (n > 0) {
        memcpy(forja_entrada_buf + forja_entrada_len, s, (size_t)n);
        forja_entrada_len += n;
        forja_entrada_buf[forja_entrada_len] = '\0';
    }
    pthread_mutex_unlock(&forja_entrada_mtx);
}

void forja_ui_entrada_borrar(int n) {
    if (n <= 0) return;
    pthread_mutex_lock(&forja_entrada_mtx);
    forja_entrada_borrar += n;
    pthread_mutex_unlock(&forja_entrada_mtx);
}

void forja_ui_entrada_limpiar(void) {
    pthread_mutex_lock(&forja_entrada_mtx);
    forja_entrada_len = 0;
    forja_entrada_borrar = 0;
    forja_entrada_buf[0] = '\0';
    pthread_mutex_unlock(&forja_entrada_mtx);
}

static void forja_ui_campo_consumir_entrada(ForjaUiCampo *c) {
    if (!c) return;
    char texto[2048];
    int borrar;
    pthread_mutex_lock(&forja_entrada_mtx);
    memcpy(texto, forja_entrada_buf, (size_t)forja_entrada_len + 1);
    borrar = forja_entrada_borrar;
    forja_entrada_len = 0;
    forja_entrada_borrar = 0;
    forja_entrada_buf[0] = '\0';
    pthread_mutex_unlock(&forja_entrada_mtx);
    for (int k = 0; k < borrar; k++) {
        int a, b;
        forja_ui_campo_rango(c, &a, &b);
        if (b > a) forja_ui_campo_borrar_rango(c, a, b);
        else if (c->cursor > 0) {
            int prev = forja_ui_utf8_prev(c->texto, c->cursor);
            forja_ui_campo_borrar_rango(c, prev, c->cursor);
        }
    }
    if (texto[0]) {
        if (!c->multilinea) {
            char limpio[2048]; int n = 0;
            for (char *p = texto; *p && n < (int)sizeof limpio - 1; p++) {
                if (*p == '\n' || *p == '\r') { limpio[n++] = ' '; while (*(p + 1) == '\n' || *(p + 1) == '\r') p++; }
                else limpio[n++] = *p;
            }
            limpio[n] = '\0';
            forja_ui_campo_insertar(c, limpio);
        } else {
            forja_ui_campo_insertar(c, texto);
        }
    }
    if (borrar > 0 || texto[0]) forja_ui.caret_ms = forja_ui_ahora_ms();
}
#else
static void forja_ui_campo_consumir_entrada(ForjaUiCampo *c) { (void)c; }
#endif

static void forja_ui_campo_teclas(ForjaUiCampo *c) {
    if (!c) return;
    forja_ui_campo_consumir_entrada(c);
    for (int i = 0; i < forja_ui.teclas_n; i++) {
        int ch = forja_ui.teclas[i];
        int len = (int)strlen(c->texto);
        if (ch == 8) {
            int a, b;
            forja_ui_campo_rango(c, &a, &b);
            if (b > a) {
                forja_ui_campo_borrar_rango(c, a, b);
            } else if (c->cursor > 0) {
                int prev = forja_ui_utf8_prev(c->texto, c->cursor);
                forja_ui_campo_borrar_rango(c, prev, c->cursor);
            }
            forja_ui.caret_ms = forja_ui_ahora_ms();
        } else if (ch == 127) {
            int a, b;
            forja_ui_campo_rango(c, &a, &b);
            if (b > a) forja_ui_campo_borrar_rango(c, a, b);
            else if (c->cursor < len) {
                int sig = forja_ui_utf8_next(c->texto, len, c->cursor);
                char guardado = c->texto[sig];
                c->texto[sig] = '\0';
                (void)guardado;
                forja_ui_campo_borrar_rango(c, c->cursor, sig);
            }
            forja_ui.caret_ms = forja_ui_ahora_ms();
        } else if (ch == 13 || ch == 10) {
            if (c->multilinea) {
                forja_ui_campo_insertar(c, "\n");
                forja_ui.caret_ms = forja_ui_ahora_ms();
            }
        } else if (ch >= 32) {
            char buf[8];
            int n = 0;
            if (ch < 128) {
                buf[0] = (char)ch; n = 1;
            } else if (ch < 0x800) {
                buf[0] = (char)(0xC0 | (ch >> 6));
                buf[1] = (char)(0x80 | (ch & 0x3F));
                n = 2;
            } else if (ch < 0x10000) {
                buf[0] = (char)(0xE0 | (ch >> 12));
                buf[1] = (char)(0x80 | ((ch >> 6) & 0x3F));
                buf[2] = (char)(0x80 | (ch & 0x3F));
                n = 3;
            } else {
                buf[0] = (char)(0xF0 | (ch >> 18));
                buf[1] = (char)(0x80 | ((ch >> 12) & 0x3F));
                buf[2] = (char)(0x80 | ((ch >> 6) & 0x3F));
                buf[3] = (char)(0x80 | (ch & 0x3F));
                n = 4;
            }
            buf[n] = '\0';
            forja_ui_campo_insertar(c, buf);
            forja_ui.caret_ms = forja_ui_ahora_ms();
        }
    }
}

static int forja_ui_campo_indice_en_linea(const char *linea, int largo, double local_x, int64_t tam, int peso, int mono) {
    double acum = 0.0;
    int pos = 0;
    while (pos < largo) {
        int sig = forja_ui_utf8_next(linea, largo, pos);
        char ch[8];
        int n = sig - pos;
        if (n > 7) n = 7;
        memcpy(ch, linea + pos, (size_t)n);
        ch[n] = '\0';
        double w = forja_ui_ancho_logico(ch, tam, peso, mono);
        if (local_x < acum + w * 0.5) return pos;
        acum += w;
        pos = sig;
    }
    return largo;
}

static int forja_ui_campo_indice_multilinea(const char *txt, double mx, double my,
                                           double x, double y, double padding, int64_t tam,
                                           int peso, int mono) {
    int len = (int)strlen(txt);
    double line_h = (double)tam + 4.0;
    int linea = (int)floor((my - (y + 6.0)) / line_h);
    if (linea < 0) linea = 0;
    int pos = 0, actual = 0;
    while (actual < linea && pos < len) {
        char *nl = strchr(txt + pos, '\n');
        if (!nl) break;
        pos = (int)(nl - txt) + 1;
        actual++;
    }
    int fin = pos;
    while (fin < len && txt[fin] != '\n') fin++;
    double local_x = mx - (x + padding);
    return pos + forja_ui_campo_indice_en_linea(txt + pos, fin - pos, local_x, tam, peso, mono);
}

static void forja_ui_campo_seleccionar_palabra(ForjaUiCampo *c, int idx) {
    int len = (int)strlen(c->texto);
    if (idx < 0) idx = 0;
    if (idx > len) idx = len;
    int a = idx, b = idx;
    while (a > 0) {
        char ch = c->texto[a - 1];
        if (!((ch >= 'a' && ch <= 'z') || (ch >= 'A' && ch <= 'Z') ||
              (ch >= '0' && ch <= '9') || ch == '_')) break;
        a--;
    }
    while (b < len) {
        char ch = c->texto[b];
        if (!((ch >= 'a' && ch <= 'z') || (ch >= 'A' && ch <= 'Z') ||
              (ch >= '0' && ch <= '9') || ch == '_')) break;
        b++;
    }
    if (b == a) { c->ancla = idx; c->cursor = idx; }
    else { c->ancla = a; c->cursor = b; }
}

static void forja_ui_campo_portapapeles_fijar(const char *texto) {
    free(forja_ui.portapapeles);
    forja_ui.portapapeles = texto ? forja_dup(texto) : NULL;
}

static ForjaUiCampo *forja_ui_campo_enfocado(void) {
    if (forja_ui.foco_widget == 0) return NULL;
    for (int i = 0; i < forja_ui.campos_n; i++) {
        if (forja_ui.campos[i].id == forja_ui.foco_widget) return &forja_ui.campos[i];
    }
    return NULL;
}

const char *forja_ui_campo_copiar(void) {
    ForjaUiCampo *c = forja_ui_campo_enfocado();
    if (!c) return forja_dup("");
    int a, b;
    forja_ui_campo_rango(c, &a, &b);
    if (b <= a) return forja_dup("");
    char *sub = (char *)malloc((size_t)(b - a + 1));
    if (!sub) return forja_dup("");
    memcpy(sub, c->texto + a, (size_t)(b - a));
    sub[b - a] = '\0';
    forja_ui_campo_portapapeles_fijar(sub);
    const char *r = forja_dup(sub);
    free(sub);
    return r;
}

const char *forja_ui_campo_cortar(void) {
    ForjaUiCampo *c = forja_ui_campo_enfocado();
    if (!c) return forja_dup("");
    int a, b;
    forja_ui_campo_rango(c, &a, &b);
    if (b <= a) return forja_dup("");
    char *sub = (char *)malloc((size_t)(b - a + 1));
    if (sub) {
        memcpy(sub, c->texto + a, (size_t)(b - a));
        sub[b - a] = '\0';
        forja_ui_campo_portapapeles_fijar(sub);
    }
    forja_ui_campo_borrar_rango(c, a, b);
    forja_ui.caret_ms = forja_ui_ahora_ms();
    const char *r = sub ? forja_dup(sub) : forja_dup("");
    free(sub);
    return r;
}

void forja_ui_campo_pegar(const char *texto) {
    ForjaUiCampo *c = forja_ui_campo_enfocado();
    if (!c) return;
    const char *src = (texto && texto[0]) ? texto : forja_ui.portapapeles;
    if (!src || !src[0]) return;
    char limpio[FORJA_UI_MAX_TEXTO];
    int n = 0;
    for (const char *p = src; *p && n < FORJA_UI_MAX_TEXTO - 1; p++) {
        if ((*p == '\r' || *p == '\n') && !c->multilinea) {
            while (*(p + 1) == '\r' || *(p + 1) == '\n') p++;
            limpio[n++] = ' ';
            continue;
        }
        limpio[n++] = *p;
    }
    limpio[n] = '\0';
    forja_ui_campo_insertar(c, limpio);
    forja_ui.caret_ms = forja_ui_ahora_ms();
}

void forja_ui_campo_seleccionar_todo(void) {
    ForjaUiCampo *c = forja_ui_campo_enfocado();
    if (!c) return;
    c->ancla = 0;
    c->cursor = (int)strlen(c->texto);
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
    int era = forja_ui.foco_widget == id;
    forja_ui_foco_clic(id, hover);
    int enfocado = forja_ui.foco_widget == id;
    if (enfocado && forja_ui.teclas_n > 0) forja_ui.caret_ms = forja_ui_ahora_ms();
    ForjaUiCampo *c = forja_ui_campo_de(id, etiqueta);
    if (c) forja_ui_campo_iniciar(c, valor, 0);
    int idx_click = -1;
    if (forja_ui.recien_pulsado && hover && c) {
        idx_click = forja_ui_campo_indice_en_linea(c->texto, (int)strlen(c->texto),
                                                   forja_ui.mx - (x + (double)e->padding),
                                                   e->tam_texto, FW_NORMAL, e->mono);
        if (era) {
            c->cursor = idx_click;
            c->ancla = c->cursor;
            c->press_cursor = c->cursor;
            c->press_ancla = c->ancla;
            forja_ui.campo_drag_id = id;
            forja_ui.campo_drag = 1;
            forja_ui.campo_ultimo_doble = 0;
        }
    }
    if (c && forja_ui.campo_drag && forja_ui.campo_drag_id == id && forja_ui.pulsado && era) {
        if (!forja_ui.scroll_hubo_arrastre && !forja_ui.scroll_arrastrando) {
            c->cursor = forja_ui_campo_indice_en_linea(c->texto, (int)strlen(c->texto),
                                                       forja_ui.mx - (x + (double)e->padding),
                                                       e->tam_texto, FW_NORMAL, e->mono);
        }
    }
    if (forja_ui.recien_soltado) {
        if (forja_ui.campo_drag_id == id) {
            if (forja_ui.scroll_hubo_arrastre && c) {
                c->cursor = c->press_cursor;
                c->ancla = c->press_ancla;
            }
            forja_ui.campo_drag = 0;
            forja_ui.campo_drag_id = 0;
        }
        if (!era && enfocado && hover && !forja_ui.scroll_hubo_arrastre && c) {
            double ahora = forja_ui_ahora_ms();
            int idx = forja_ui_campo_indice_en_linea(c->texto, (int)strlen(c->texto),
                                                     forja_ui.mx - (x + (double)e->padding),
                                                     e->tam_texto, FW_NORMAL, e->mono);
            if (forja_ui.campo_ultimo_id == id && ahora - forja_ui.campo_ultimo_ms < 350.0) {
                forja_ui_campo_seleccionar_palabra(c, idx);
            } else {
                c->cursor = idx;
                c->ancla = idx;
            }
            forja_ui.campo_ultimo_id = id;
            forja_ui.campo_ultimo_ms = ahora;
            forja_ui.caret_ms = ahora;
        }
    }
    if (enfocado && c) forja_ui_campo_teclas(c);
    const char *mostrar = c ? c->texto : (valor ? valor : "");
    forja_ui_texto_en(x + (double)e->padding, y, ancho - 2.0 * (double)e->padding, h, mostrar,
                      e->texto, e->tam_texto, 0);
    if (enfocado) {
        double cx = x + (double)e->padding + (c ? forja_ui_ancho_logico(c->texto, e->tam_texto, FW_NORMAL, e->mono) : 0.0);
        if (c && c->cursor < (int)strlen(c->texto)) {
            char pref[FORJA_UI_MAX_TEXTO];
            snprintf(pref, sizeof pref, "%s", c->texto);
            pref[c->cursor] = '\0';
            cx = x + (double)e->padding + forja_ui_ancho_logico(pref, e->tam_texto, FW_NORMAL, e->mono);
        }
        double t = forja_ui_ahora_ms() - forja_ui.caret_ms;
        int visible = t < 530.0 || (((int64_t)(t / 530.0)) % 2 == 0);
        forja_ui_llenar(cx, y + 12.0, 2.0, h - 24.0, visible ? e->acento : e->campo);
        forja_ui_foco_borde(x, y, ancho, h, e->radio, e->acento);
        forja_ui.foco_rx = x; forja_ui.foco_ry = y; forja_ui.foco_rw = ancho; forja_ui.foco_rh = h;
        forja_ui.foco_rvalido = 1;
    } else {
        forja_ui_borde(x, y, ancho, h, e->radio, e->borde);
        if (forja_ui.foco_widget == id) forja_ui.foco_rvalido = 0;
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
    forja_ui_foco_clic(id, hover);
    int enfocado = forja_ui.foco_widget == id;
    if (enfocado && forja_ui.teclas_n > 0) forja_ui.caret_ms = forja_ui_ahora_ms();
    ForjaUiCampo *c = forja_ui_campo_de(id, etiqueta);
    if (c) forja_ui_campo_iniciar(c, valor, 0);
    if (enfocado && c) forja_ui_campo_teclas(c);
    const char *out = c ? c->texto : (valor ? valor : "");
    size_t len = strlen(out);
    char *oculto = (char *)malloc(len + 1);
    for (size_t i = 0; i < len; i++) oculto[i] = '*';
    oculto[len] = '\0';
    forja_ui_texto_en(x + (double)e->padding, y, ancho - 2.0 * (double)e->padding, h, oculto, e->texto,
                      e->tam_texto, 0);
    if (enfocado) {
        forja_ui_caret(x + (double)e->padding, y, h, oculto, e->tam_texto, e->acento, e->campo);
        forja_ui_foco_borde(x, y, ancho, h, e->radio, e->acento);
        forja_ui.foco_rx = x; forja_ui.foco_ry = y; forja_ui.foco_rw = ancho; forja_ui.foco_rh = h;
        forja_ui.foco_rvalido = 1;
    } else {
        forja_ui_borde(x, y, ancho, h, e->radio, e->borde);
        if (forja_ui.foco_widget == id) forja_ui.foco_rvalido = 0;
    }
    free(oculto);
    forja_ui_avanzar((y - y0) + h);
    return c ? forja_dup(c->texto) : forja_dup(valor ? valor : "");
}

static int forja_ui_es_letra_cod(char c) {
    return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || c == '_';
}
static int forja_ui_es_digito_cod(char c) { return c >= '0' && c <= '9'; }
static int forja_ui_en_lista_cod(const char *s, size_t n, const char *const *lista, int cnt) {
    for (int i = 0; i < cnt; i++) {
        if (strlen(lista[i]) == n && strncmp(s, lista[i], n) == 0) return 1;
    }
    return 0;
}
static int forja_ui_es_clave_cod(const char *s, size_t n) {
    static const char *const k[] = {"variable","constante","var","const","funcion","fun","retornar",
        "si","sino","mientras","para","repetir","romper","continuar","clase","constructor","este",
        "nuevo","tipo","coincidir","caso","importar","externo","externa","requiere","asegura",
        "siempre","resultado","anterior","verdadero","falso","nulo","prestado","mut","rasgo",
        "implementa","asincrona","await","hilo","canal","seleccionar","escribir","leer","y","o","no"};
    return forja_ui_en_lista_cod(s, n, k, (int)(sizeof k / sizeof k[0]));
}
static int forja_ui_es_tipo_cod(const char *s, size_t n) {
    static const char *const t[] = {"Entero","Decimal","Texto","Booleano","Exacto","Arreglo","Mapa",
        "Resultado","Opcion","Ok","Error","Alguno","Ninguno","Funcion"};
    return forja_ui_en_lista_cod(s, n, t, (int)(sizeof t / sizeof t[0]));
}
static void forja_ui_linea_codigo(double x, double y, double ancho, const char *linea, int tam,
                                  ForjaUiColor base) {
    double cx = x;
    size_t i = 0, n = strlen(linea);
    while (i < n) {
        size_t ini = i;
        ForjaUiColor col = base;
        char c = linea[i];
        if (c == '/' && i + 1 < n && linea[i + 1] == '/') {
            i = n;
            col.r = 142; col.g = 128; col.b = 122;
        } else if (c == '#') {
            i = n;
            col.r = 142; col.g = 128; col.b = 122;
        } else if (c == '"') {
            i++;
            while (i < n) {
                if (linea[i] == '\\' && i + 1 < n) { i += 2; continue; }
                char d = linea[i++];
                if (d == '"') break;
            }
            col.r = 163; col.g = 230; col.b = 143;
        } else if (forja_ui_es_digito_cod(c)) {
            while (i < n && (forja_ui_es_digito_cod(linea[i]) || linea[i] == '.')) i++;
            col.r = 255; col.g = 183; col.b = 77;
        } else if (forja_ui_es_letra_cod(c)) {
            while (i < n && (forja_ui_es_letra_cod(linea[i]) || forja_ui_es_digito_cod(linea[i]))) i++;
            size_t len = i - ini;
            if (forja_ui_es_clave_cod(linea + ini, len)) {
                col.r = 255; col.g = 140; col.b = 105;
            } else if (forja_ui_es_tipo_cod(linea + ini, len)) {
                col.r = 130; col.g = 177; col.b = 255;
            } else {
                size_t k = i;
                while (k < n && (linea[k] == ' ' || linea[k] == '\t')) k++;
                if (k < n && linea[k] == '(') { col.r = 255; col.g = 214; col.b = 102; }
            }
        } else if (((unsigned char)c & 0x80) != 0) {
            i++;
            while (i < n && (((unsigned char)linea[i] & 0xC0) == 0x80)) i++;
        } else if (c == ' ' || c == '\t') {
            while (i < n && (linea[i] == ' ' || linea[i] == '\t')) i++;
        } else {
            i++;
            if (i - ini == 1 && !(c == '(' || c == ')' || c == '{' || c == '}' || c == '[' || c == ']' ||
                                  c == ',' || c == '.' || c == ':' || c == ';' || c == '=' || c == '+' ||
                                  c == '-' || c == '*' || c == '/' || c == '%' || c == '>' || c == '<' ||
                                  c == '!' || c == '&' || c == '|')) {
                /* identificador raro: color base */
            } else {
                col.r = 176; col.g = 160; col.b = 154;
            }
        }
        size_t len = i - ini;
        if (len > 0 && cx < x + ancho) {
            char seg[FORJA_UI_MAX_TEXTO];
            if (len >= sizeof seg) len = sizeof seg - 1;
            memcpy(seg, linea + ini, len);
            seg[len] = '\0';
            double sy = forja_ui.escala_y > 0.0 ? forja_ui.escala_y : 1.0;
            double wseg_base = forja_ui_ancho_logico(seg, tam, FW_NORMAL, forja_ui_estilo()->mono) - 1.0 / sy;
            if (wseg_base < 0.0) wseg_base = 0.0;
            double wseg = wseg_base + 2.0;
            double rest = x + ancho - cx;
            if (wseg > rest) wseg = rest;
            if (wseg < 1.0) wseg = 1.0;
            forja_ui_texto_en(cx, y, wseg, (double)tam + 3.0, seg, col, tam, 0);
            cx += wseg_base;
        }
    }
}


static double forja_ui_ancho_logico(const char *s, int64_t tam, int peso, int mono) {
    if (!s || !s[0]) return 0.0;
    double sy = forja_ui.escala_y > 0.0 ? forja_ui.escala_y : 1.0;
    int64_t tam_px = (int64_t)((double)tam * sy + 0.5);
    if (tam_px < 1) tam_px = 1;
    return forja_ui_texto_ancho_peso(s, tam_px, peso, mono) / sy;
}

static int forja_ui_igual_sin_case(const char *s, const char *pat) {
    while (*s && *pat) {
        char a = *s++, b = *pat++;
        if (a >= 'A' && a <= 'Z') a = (char)(a - 'A' + 'a');
        if (b >= 'A' && b <= 'Z') b = (char)(b - 'A' + 'a');
        if (a != b) return 0;
    }
    return *s == '\0' && *pat == '\0';
}

static int forja_ui_es_snippet_inline(const char *s) {
    if (!s || !s[0]) return 0;
    if (strchr(s, '\x1F')) return 1;
    size_t n = strlen(s);
    int tiene_letra = 0;
    for (size_t i = 0; i < n; i++) {
        char c = s[i];
        if ((c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z')) tiene_letra = 1;
        if (c == '(' || c == ')' || c == '.' || c == '/' || c == '_' || c == '<' ||
            c == '>' || c == '=' || c == '&' || c == '{' || c == '}' || c == '[' ||
            c == ']' || c == '@' || c == '?' || c == '*' || c == '%' || c == '|' ||
            c == '!') {
            if (tiene_letra) return 1;
        }
    }
    if (!tiene_letra) return 0;
    static const char *claves[] = {
        "variable", "constante", "var", "const", "funcion", "fun", "retornar",
        "mientras", "repetir", "romper", "continuar", "clase", "constructor",
        "importar", "externo", "externa", "requiere", "asegura", "prestado",
        "rasgo", "implementa", "asincrona", "esperar", "seleccionar", "coincidir",
        "verdadero", "falso", "nulo", "mut", "Entero", "Decimal", "Texto",
        "Booleano", "Exacto", "Arreglo", "Mapa", "Resultado", "Opcion", "Funcion",
        "Ok", "Error", "Alguno", "Ninguno", "CanalEmisor", "CanalReceptor", "Tarea",
        NULL
    };
    for (int i = 0; claves[i]; i++) {
        if (forja_ui_igual_sin_case(s, claves[i])) return 1;
    }
    return 0;
}

typedef struct {
    char *pre;
    char code[96];
    char post[8];
    int es_codigo;
    double wpre, wcode, wpost, total;
} ForjaUiPalabraRica;

static void forja_ui_cortar_palabra(const char *ini, char *core, size_t core_cap, char *post, size_t post_cap) {
    size_t n = strlen(ini);
    const char *fin = ini + n;
    while (fin > ini + 1 && (fin[-1] == ',' || fin[-1] == '.' || fin[-1] == ';' ||
                             fin[-1] == ':' || fin[-1] == '?'))
        fin--;
    int abre = 0, cierra = 0;
    for (const char *q = ini; q < fin; q++) {
        if (*q == '(' || *q == '[' || *q == '{') abre++;
        else if (*q == ')' || *q == ']' || *q == '}') cierra++;
    }
    while (fin > ini + 1 && cierra > abre &&
           (fin[-1] == ')' || fin[-1] == ']' || fin[-1] == '}')) {
        fin--;
        cierra--;
    }
    size_t ncore = (size_t)(fin - ini);
    if (ncore >= core_cap) ncore = core_cap - 1;
    for (size_t k = 0; k < ncore; k++) core[k] = ini[k] == '\x1F' ? ' ' : ini[k];
    core[ncore] = '\0';
    snprintf(post, post_cap, "%s", fin);
}

static int forja_ui_es_identificador(const char *s) {
    if (!s || !s[0]) return 0;
    char c = s[0];
    if (!((c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || c == '_')) return 0;
    for (size_t i = 1; s[i]; i++) {
        c = s[i];
        if (!((c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') ||
              (c >= '0' && c <= '9') || c == '_')) return 0;
    }
    static const char *stop[] = {"declara","crea","guarda","representa","permite","indica",
        "evalua","repite","concentra","define","agrupa","compara","devuelve","usa","tiene",
        "hace","sirve","es","son","un","una","el","la","los","las","de","del","que","en",
        "con","para","por","se","su","al","lo","como","muy","mas","puede","pueden", NULL};
    for (int i = 0; stop[i]; i++)
        if (forja_ui_igual_sin_case(s, stop[i])) return 0;
    return 1;
}

static int forja_ui_es_operador_codigo(const char *s) {
    if (!s || !s[0]) return 0;
    static const char *ops[] = {"=","==","!=","<",">","<=",">=",":",":=","+","-","*","/","%",
        "+=","-=","*=","/=","%=","&&","||","&","|","->","=>", NULL};
    for (int i = 0; ops[i]; i++) if (strcmp(s, ops[i]) == 0) return 1;
    return 0;
}

static int forja_ui_es_valor_codigo(const char *s) {
    if (!s || !s[0]) return 0;
    int solo_digitos = 1;
    for (size_t i = 0; s[i]; i++) {
        char c = s[i];
        if (!(c >= '0' && c <= '9')) { solo_digitos = 0; break; }
    }
    if (solo_digitos) return 1;
    if (s[0] == '"' || s[0] == '\'') return 1;
    return forja_ui_es_identificador(s);
}

static int forja_ui_es_inicio_grupo(const char *s) {
    static const char *ini[] = {"funcion","fun","variable","constante","var","const",
        "retornar","mientras","para","repetir","si","sino","clase","constructor","tipo",
        "coincidir","caso","importar","requiere","asegura","prestado","rasgo","implementa",
        "hilo","canal","seleccionar","escribir","leer","externo","externa", NULL};
    for (int i = 0; ini[i]; i++) if (forja_ui_igual_sin_case(s, ini[i])) return 1;
    return 0;
}

static int forja_ui_es_puntuacion_codigo(const char *s) {
    return s && (strcmp(s, "{") == 0 || strcmp(s, "}") == 0 || strcmp(s, "(") == 0 ||
                 strcmp(s, ")") == 0 || strcmp(s, "[") == 0 || strcmp(s, "]") == 0 ||
                 strcmp(s, ",") == 0 || strcmp(s, ";") == 0 || strcmp(s, ".") == 0 ||
                 strcmp(s, ":") == 0);
}

static int forja_ui_es_numero_solo(const char *s) {
    if (!s || !s[0]) return 0;
    for (size_t i = 0; s[i]; i++) if (!(s[i] >= '0' && s[i] <= '9')) return 0;
    return 1;
}

static void forja_ui_profundidad(const char *s, int *depth) {
    for (const char *p = s; *p; p++) {
        if (*p == '(' || *p == '[' || *p == '{') (*depth)++;
        else if (*p == ')' || *p == ']' || *p == '}') { if (*depth > 0) (*depth)--; }
    }
}

static int forja_ui_token_grupo(const char *c, const char *post, int depth,
                                const char *nextc, int hay_next) {
    if (!c || !c[0]) return 0;
    if (forja_ui_es_puntuacion_codigo(c)) return 1;
    if (forja_ui_es_operador_codigo(c)) return 1;
    if (forja_ui_es_snippet_inline(c)) return 1;
    if (forja_ui_es_numero_solo(c)) return 1;
    if (c[0] == '"' || c[0] == '\'') return 1;
    if (forja_ui_es_identificador(c)) {
        if (post && post[0]) return 1;
        if (hay_next && nextc) {
            if (forja_ui_es_operador_codigo(nextc)) return 1;
            if (forja_ui_es_snippet_inline(nextc)) return 1;
            if (forja_ui_es_numero_solo(nextc)) return 1;
            if (forja_ui_es_puntuacion_codigo(nextc)) return 1;
            char ch = nextc[0];
            if (ch == '(' || ch == '{' || ch == '[') return 1;
        }
    }
    (void)depth;
    return 0;
}

static void forja_ui_parrafo_rico_modo(const char *texto, double ancho, int titulo) {
    ForjaUiEstilo *e = forja_ui_estilo();
    if (!texto || !texto[0]) return;
    if (ancho < 40.0) ancho = 40.0;
    char copia[2048];
    snprintf(copia, sizeof copia, "%s", texto);
    {
        char *rd = copia, *wr = copia;
        int dentro = 0;
        while (*rd) {
            if (*rd == '`') { dentro = !dentro; rd++; continue; }
            if (dentro && *rd == ' ') *wr++ = '\x1F';
            else *wr++ = *rd;
            rd++;
        }
        *wr = '\0';
    }
    char *raw[160];
    int nraw = 0;
    char *p = copia;
    while (*p && nraw < 160) {
        while (*p == ' ' || *p == '\t' || *p == '\n') p++;
        if (!*p) break;
        raw[nraw++] = p;
        while (*p && *p != ' ' && *p != '\t' && *p != '\n') p++;
        if (*p) { *p = '\0'; p++; }
    }
    if (nraw == 0) return;

    ForjaUiPalabraRica pal[160];
    int nw = 0;
    int64_t tam = titulo ? (e->tam_texto + 8) : e->tam_texto;
    int64_t tam_code = titulo ? 13 : (e->tam_texto >= 13 ? e->tam_texto - 2 : e->tam_texto - 1);
    int peso = titulo ? FW_SEMIBOLD : FW_NORMAL;
    int r = 0;
    while (r < nraw && nw < 160) {
        char core[64], post[8];
        forja_ui_cortar_palabra(raw[r], core, sizeof core, post, sizeof post);
        int es_code = forja_ui_es_snippet_inline(core);
        if (es_code && forja_ui_es_inicio_grupo(core) && r + 1 < nraw) {
            char unido[256];
            snprintf(unido, sizeof unido, "%s", core);
            int depth = 0;
            forja_ui_profundidad(core, &depth);
            int j = r + 1;
            char post_final[8];
            snprintf(post_final, sizeof post_final, "%s", post);
            int avanzados = 0;
            while (j < nraw && strlen(unido) < sizeof unido - 8) {
                char cj[64], pj[8];
                forja_ui_cortar_palabra(raw[j], cj, sizeof cj, pj, sizeof pj);
                char sig[64], psig[8];
                sig[0] = '\0';
                if (j + 1 < nraw) forja_ui_cortar_palabra(raw[j + 1], sig, sizeof sig, psig, sizeof psig);
                if (!forja_ui_token_grupo(cj, pj, depth, sig[0] ? sig : NULL, sig[0] != 0)) break;
                size_t lu = strlen(unido);
                snprintf(unido + lu, sizeof unido - lu, " %s", cj);
                snprintf(post_final, sizeof post_final, "%s", pj);
                forja_ui_profundidad(cj, &depth);
                j++;
                avanzados++;
                if (depth == 0 && pj[0] && (strchr(pj, '?') || strchr(pj, '.') ||
                                            strchr(pj, ';') || strchr(pj, ','))) break;
            }
            if (avanzados > 0) {
                snprintf(core, sizeof core, "%s", unido);
                snprintf(post, sizeof post, "%s", post_final);
                r += avanzados;
                es_code = 1;
            }
        }
        ForjaUiPalabraRica *w = &pal[nw];
        w->es_codigo = es_code;
        if (es_code) {
            w->pre = (char *)"";
            snprintf(w->code, sizeof w->code, "%s", core);
            snprintf(w->post, sizeof w->post, "%s", post);
            w->wpre = 0.0;
            w->wcode = forja_ui_ancho_logico(w->code, tam_code, FW_NORMAL, 1) + 6.0;
            w->wpost = forja_ui_ancho_logico(w->post, tam, peso, e->mono);
            w->total = w->wcode + w->wpost;
        } else {
            w->pre = raw[r];
            w->code[0] = '\0';
            w->post[0] = '\0';
            w->wpre = forja_ui_ancho_logico(raw[r], tam, peso, e->mono);
            w->wcode = 0.0;
            w->wpost = 0.0;
            w->total = w->wpre;
        }
        nw++;
        r++;
    }

    double space_w = forja_ui_ancho_logico(" ", tam, peso, e->mono);
    int li_ini[200], li_fin[200];
    int nl = 0;
    int i = 0;
    while (i < nw) {
        int st = i;
        double ancho_lin = pal[i].total;
        i++;
        while (i < nw && ancho_lin + space_w + pal[i].total <= ancho) {
            ancho_lin += space_w + pal[i].total;
            i++;
        }
        li_ini[nl] = st;
        li_fin[nl] = i;
        nl++;
    }

    double y = forja_ui.ly;
    double x0 = forja_ui.lx;
    double line_h = titulo ? (double)tam + 4.0 : (double)tam + 3.0;
    double chip_h = titulo ? 22.0 : line_h;
    double chip_dy = titulo ? 1.0 : 0.0;
    for (int l = 0; l < nl; l++) {
        int a = li_ini[l], b = li_fin[l];
        int cuenta = b - a;
        double natural = 0.0;
        for (int k = a; k < b; k++) natural += pal[k].total;
        if (cuenta > 1) natural += space_w * (double)(cuenta - 1);
        double extra = ancho - natural;
        double gap = space_w;
        if (!titulo && l < nl - 1 && cuenta > 1 && extra > 0.0) {
            double add = extra / (double)(cuenta - 1);
            if (add > space_w * 3.0) add = space_w * 3.0;
            gap += add;
        }
        double x = x0;
        for (int k = a; k < b; k++) {
            ForjaUiPalabraRica *w = &pal[k];
            if (!w->es_codigo) {
                forja_ui_texto_peso(x, y, w->wpre + 1.0, line_h, w->pre,
                                    e->texto, tam, 0, peso);
                x += w->wpre;
            } else {
                double chip_w = w->wcode;
                double cy = y + chip_dy;
                forja_ui_redondo(x, cy, chip_w, chip_h, titulo ? 5 : 4, (ForjaUiColor){8, 6, 7});
                forja_ui_borde(x, cy, chip_w, chip_h, titulo ? 5 : 4, (ForjaUiColor){45, 35, 37});
                int mono_prev = e->mono;
                e->mono = 1;
                double text_y = cy + (chip_h - ((double)tam_code + 3.0)) / 2.0;
                forja_ui_linea_codigo(x + 3.0, text_y, chip_w - 6.0,
                                      w->code, tam_code, (ForjaUiColor){245, 237, 232});
                e->mono = mono_prev;
                if (w->post[0]) {
                    forja_ui_texto_peso(x + chip_w, y, w->wpost + 1.0, line_h, w->post,
                                        e->texto, tam, 0, peso);
                }
                x += w->wcode + w->wpost;
            }
            if (k + 1 < b) x += gap;
        }
        forja_ui_avanzar(line_h);
        y = forja_ui.ly;
    }
}

void forja_ui_parrafo_rico(const char *texto, double ancho) {
    forja_ui_parrafo_rico_modo(texto, ancho, 0);
}

void forja_ui_parrafo_rico_titulo(const char *texto, double ancho) {
    forja_ui_parrafo_rico_modo(texto, ancho, 1);
}

#define FORJA_UI_MAX_VIS 256
static int forja_ui_wrap_codigo(const char *txt, double ancho, int64_t tam, int peso, int mono,
                                int *ini, int *fin) {
    int nv = 0;
    int len = (int)strlen(txt);
    int pos = 0;
    if (ancho < 20.0) ancho = 20.0;
    while (pos <= len) {
        int end = pos;
        while (end < len && txt[end] != '\n') end++;
        if (end == pos) {
            if (nv < FORJA_UI_MAX_VIS) { ini[nv] = pos; fin[nv] = pos; nv++; }
        } else {
            int st = pos;
            double acc = 0.0;
            int i = pos;
            while (i < end) {
                int sig = forja_ui_utf8_next(txt, end, i);
                char ch[8];
                int n = sig - i;
                if (n > 7) n = 7;
                memcpy(ch, txt + i, (size_t)n);
                ch[n] = '\0';
                double w = forja_ui_ancho_logico(ch, tam, peso, mono);
                if (acc > 0.0 && acc + w > ancho) {
                    if (nv < FORJA_UI_MAX_VIS) { ini[nv] = st; fin[nv] = i; nv++; }
                    st = i;
                    acc = 0.0;
                }
                acc += w;
                i = sig;
            }
            if (nv < FORJA_UI_MAX_VIS) { ini[nv] = st; fin[nv] = end; nv++; }
        }
        if (end >= len) break;
        pos = end + 1;
    }
    return nv;
}

static int forja_ui_campo_indice_visual(const char *txt, const int *ini, const int *fin, int nv,
                                        double mx, double my, double x, double y, double padding,
                                        int64_t tam, int peso, int mono) {
    if (nv <= 0) return 0;
    double line_h = (double)tam + 4.0;
    int vl = (int)floor((my - (y + 6.0)) / line_h);
    if (vl < 0) vl = 0;
    if (vl >= nv) vl = nv - 1;
    int a = ini[vl], b = fin[vl];
    double local_x = mx - (x + padding);
    return a + forja_ui_campo_indice_en_linea(txt + a, b - a, local_x, tam, peso, mono);
}

static const char *forja_ui_area_texto_base(const char *etiqueta, const char *clave, const char *valor, double lineas, int codigo) {
    ForjaUiEstilo *e = forja_ui_estilo();
    int64_t id = forja_ui_nuevo_id();
    double ancho = 0.0;
    double x = forja_ui_ancha_x(&ancho);
    double h = forja_ui_alto_rect() * lineas;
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
    int era = forja_ui.foco_widget == id;
    forja_ui_foco_clic(id, hover);
    int enfocado = forja_ui.foco_widget == id;
    ForjaUiCampo *c = forja_ui_campo_de(id, clave ? clave : etiqueta);
    if (c) forja_ui_campo_iniciar(c, valor, 1);
    int seg_ini[FORJA_UI_MAX_VIS], seg_fin[FORJA_UI_MAX_VIS], nv = 0;
    const char *txt_pre = c ? c->texto : (valor ? valor : "");
    double inner_w = ancho - 2.0 * (double)e->padding;
    if (codigo) {
        nv = forja_ui_wrap_codigo(txt_pre, inner_w, e->tam_texto, FW_NORMAL, e->mono, seg_ini, seg_fin);
        double line_h = (double)e->tam_texto + 4.0;
        double need = (double)nv * line_h + 8.0;
        double min_h = forja_ui_alto_rect() * lineas;
        if (need > h) {
            h = need > min_h ? need : min_h;
            forja_ui_redondo(x, y, ancho, h, e->radio, e->campo);
        }
    }

    if (c && forja_ui.recien_pulsado && hover) {
        int idx = codigo ? forja_ui_campo_indice_visual(txt_pre, seg_ini, seg_fin, nv, forja_ui.mx, forja_ui.my,
                                                   x, y, (double)e->padding, e->tam_texto, FW_NORMAL, e->mono)
                         : forja_ui_campo_indice_multilinea(c->texto, forja_ui.mx, forja_ui.my,
                                                   x, y, (double)e->padding, e->tam_texto,
                                                   FW_NORMAL, e->mono);
        double ahora = forja_ui_ahora_ms();
        int doble = era && forja_ui.campo_ultimo_id == id && ahora - forja_ui.campo_ultimo_ms < 350.0;
        forja_ui.campo_press_idx = idx;
        if (era) {
            if (doble) {
                forja_ui_campo_seleccionar_palabra(c, idx);
                forja_ui.campo_ultimo_doble = 1;
            } else {
                c->cursor = idx;
                c->ancla = idx;
                forja_ui.campo_ultimo_doble = 0;
            }
            c->press_cursor = c->cursor;
            c->press_ancla = c->ancla;
            forja_ui.campo_drag_id = id;
            forja_ui.campo_drag = 1;
        }
        forja_ui.campo_ultimo_id = id;
        forja_ui.campo_ultimo_ms = ahora;
    }
    if (c && forja_ui.campo_drag && forja_ui.campo_drag_id == id && forja_ui.pulsado && era) {
        if (!forja_ui.scroll_hubo_arrastre && !forja_ui.scroll_arrastrando) {
            int idx = codigo ? forja_ui_campo_indice_visual(c->texto, seg_ini, seg_fin, nv, forja_ui.mx, forja_ui.my,
                                                       x, y, (double)e->padding, e->tam_texto, FW_NORMAL, e->mono)
                             : forja_ui_campo_indice_multilinea(c->texto, forja_ui.mx, forja_ui.my,
                                                       x, y, (double)e->padding, e->tam_texto,
                                                       FW_NORMAL, e->mono);
            c->cursor = idx;
        }
    }
    if (forja_ui.recien_soltado) {
        if (forja_ui.campo_drag_id == id) {
            if (forja_ui.scroll_hubo_arrastre && c) {
                c->cursor = c->press_cursor;
                c->ancla = c->press_ancla;
            }
            forja_ui.campo_drag = 0;
            forja_ui.campo_drag_id = 0;
        }
        if (!era && enfocado && hover && !forja_ui.scroll_hubo_arrastre && c) {
            int idx = codigo ? forja_ui_campo_indice_visual(c->texto, seg_ini, seg_fin, nv, forja_ui.mx, forja_ui.my,
                                                       x, y, (double)e->padding, e->tam_texto, FW_NORMAL, e->mono)
                             : forja_ui_campo_indice_multilinea(c->texto, forja_ui.mx, forja_ui.my,
                                                       x, y, (double)e->padding, e->tam_texto,
                                                       FW_NORMAL, e->mono);
            c->cursor = idx;
            c->ancla = idx;
            forja_ui.campo_ultimo_id = id;
            forja_ui.campo_ultimo_ms = forja_ui_ahora_ms();
            forja_ui.caret_ms = forja_ui.campo_ultimo_ms;
        }
    }
    if (enfocado && c) {
        forja_ui_campo_teclas(c);
    }

    const char *txt = c ? c->texto : (valor ? valor : "");
    int sa = 0, sb = 0;
    if (c && enfocado) forja_ui_campo_rango(c, &sa, &sb);
    double ly = y + 6.0;
    double line_h = (double)e->tam_texto + 4.0;
    if (codigo && nv > 0) {
        for (int v = 0; v < nv; v++) {
            int a = seg_ini[v], b = seg_fin[v];
            if (sa < sb) {
                int oa = sa > a ? sa : a;
                int ob = sb < b ? sb : b;
                if (oa < ob) {
                    char pre[FORJA_UI_MAX_TEXTO], sel[FORJA_UI_MAX_TEXTO];
                    int pl = oa - a, sl = ob - oa;
                    if (pl > (int)sizeof pre - 1) pl = (int)sizeof pre - 1;
                    memcpy(pre, txt + a, (size_t)pl); pre[pl] = '\0';
                    if (sl > (int)sizeof sel - 1) sl = (int)sizeof sel - 1;
                    memcpy(sel, txt + oa, (size_t)(ob - oa)); sel[sl] = '\0';
                    double xs = x + (double)e->padding + forja_ui_ancho_logico(pre, e->tam_texto, FW_NORMAL, e->mono);
                    double ws = forja_ui_ancho_logico(sel, e->tam_texto, FW_NORMAL, e->mono);
                    ForjaUiColor mez = forja_ui_mezcla_color(e->campo, e->acento, 0.35);
                    forja_ui_llenar(xs, ly, ws, line_h - 1.0, mez);
                }
            }
            char linea[FORJA_UI_MAX_TEXTO];
            size_t l = (size_t)(b - a);
            if (l >= sizeof linea) l = sizeof linea - 1;
            memcpy(linea, txt + a, l);
            linea[l] = '\0';
            forja_ui_linea_codigo(x + (double)e->padding, ly, inner_w, linea, e->tam_texto, e->texto);
            ly += line_h;
        }
    } else {
        char linea[FORJA_UI_MAX_TEXTO];
        const char *p = txt;
        int pos = 0;
        while (*p != '\0') {
            const char *nl = strchr(p, '\n');
            size_t l = nl ? (size_t)(nl - p) : strlen(p);
            if (l >= sizeof linea) l = sizeof linea - 1;
            memcpy(linea, p, l);
            linea[l] = '\0';
            int linea_ini = pos;
            int linea_fin = pos + (int)l;
            if (sa < sb) {
                int oa = sa > linea_ini ? sa : linea_ini;
                int ob = sb < linea_fin ? sb : linea_fin;
                if (oa < ob) {
                    char pre[FORJA_UI_MAX_TEXTO], sel[FORJA_UI_MAX_TEXTO];
                    int pl = oa - linea_ini, sl = ob - oa;
                    if (pl > (int)sizeof pre - 1) pl = (int)sizeof pre - 1;
                    memcpy(pre, linea, (size_t)pl); pre[pl] = '\0';
                    if (sl > (int)sizeof sel - 1) sl = (int)sizeof sel - 1;
                    memcpy(sel, linea + (oa - linea_ini), (size_t)sl); sel[sl] = '\0';
                    double xs = x + (double)e->padding + forja_ui_ancho_logico(pre, e->tam_texto, FW_NORMAL, e->mono);
                    double ws = forja_ui_ancho_logico(sel, e->tam_texto, FW_NORMAL, e->mono);
                    ForjaUiColor mez = forja_ui_mezcla_color(e->campo, e->acento, 0.35);
                    forja_ui_llenar(xs, ly, ws, line_h - 1.0, mez);
                }
            }
            forja_ui_texto_en(x + (double)e->padding, ly, inner_w,
                              (double)e->tam_texto + 3.0, linea, e->texto, e->tam_texto, 0);
            ly += line_h;
            pos = linea_fin;
            if (!nl) break;
            pos++;
            p = nl + 1;
        }
    }
    if (enfocado) {
        int cur = c ? c->cursor : (int)strlen(txt);
        int ini_cur = 0, linea_cur = 0;
        if (codigo && nv > 0) {
            int v = nv - 1;
            for (int k = 0; k < nv; k++) {
                if (cur >= seg_ini[k] && cur <= seg_fin[k]) { v = k; break; }
            }
            linea_cur = v;
            ini_cur = seg_ini[v];
            if (cur > seg_fin[v]) cur = seg_fin[v];
            if (cur < ini_cur) cur = ini_cur;
        } else {
            for (int k = 0; k < cur && txt[k]; k++) if (txt[k] == '\n') { ini_cur = k + 1; linea_cur++; }
        }
        char pref[FORJA_UI_MAX_TEXTO];
        int pl = cur - ini_cur;
        if (pl < 0) pl = 0;
        if (pl > (int)sizeof pref - 1) pl = (int)sizeof pref - 1;
        memcpy(pref, txt + ini_cur, (size_t)pl);
        pref[pl] = '\0';
        double cx = x + (double)e->padding + forja_ui_ancho_logico(pref, e->tam_texto, FW_NORMAL, e->mono);
        double cy = y + 6.0 + (double)linea_cur * line_h;
        double t = forja_ui_ahora_ms() - forja_ui.caret_ms;
        int visible = t < 530.0 || (((int64_t)(t / 530.0)) % 2 == 0);
        forja_ui_llenar(cx, cy + 1.0, 2.0, line_h - 3.0, visible ? e->acento : e->campo);
        forja_ui_foco_borde(x, y, ancho, h, e->radio, e->acento);
        forja_ui.foco_rx = x; forja_ui.foco_ry = cy; forja_ui.foco_rw = ancho; forja_ui.foco_rh = line_h;
        forja_ui.foco_rvalido = 1;
    } else {
        forja_ui_borde(x, y, ancho, h, e->radio, e->borde);
        if (forja_ui.foco_widget == id) forja_ui.foco_rvalido = 0;
    }
    forja_ui_avanzar((y - y0) + h);
    return c ? forja_dup(c->texto) : forja_dup(valor ? valor : "");
}

const char *forja_ui_area_texto(const char *etiqueta, const char *valor) {
    return forja_ui_area_texto_base(etiqueta, NULL, valor, 3.0, 0);
}

const char *forja_ui_area_texto_alto(const char *etiqueta, const char *valor, int64_t lineas) {
    return forja_ui_area_texto_base(etiqueta, NULL, valor, lineas > 1 ? (double)lineas : 3.0, 0);
}

const char *forja_ui_area_texto_codigo(const char *etiqueta, const char *valor, int64_t lineas) {
    return forja_ui_area_texto_base(etiqueta, NULL, valor, lineas > 1 ? (double)lineas : 3.0, 1);
}

const char *forja_ui_area_texto_codigo_clave(const char *etiqueta, const char *clave, const char *valor, int64_t lineas) {
    return forja_ui_area_texto_base(etiqueta, clave, valor, lineas >= 1 ? (double)lineas : 3.0, 1);
}

int64_t forja_ui_atajo(void) {
    int64_t r = forja_ui.atajo_ui;
    forja_ui.atajo_ui = 0;
    return r;
}

int64_t forja_ui_atras(void) {
    if (forja_ui.atras_ui > 0) {
        forja_ui.atras_ui--;
        return 1;
    }
    return 0;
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

static double forja_ui_alto_tarjeta(int idx, double defecto) {
    if (idx < 0 || idx >= forja_ui.tarjetas_n || idx >= forja_ui.tarjetas_cap
        || !forja_ui.tarjetas_h) return defecto;
    return forja_ui.tarjetas_h[idx];
}

static void forja_ui_guardar_alto_tarjeta(int idx, double alto) {
    if (idx < 0) return;
    if (idx >= forja_ui.tarjetas_cap) {
        int nueva = forja_ui.tarjetas_cap > 0 ? forja_ui.tarjetas_cap : 16;
        while (nueva <= idx) nueva *= 2;
        double *nuevo = (double *)realloc(forja_ui.tarjetas_h,
                                          (size_t)nueva * sizeof(double));
        if (!nuevo) return;
        for (int k = forja_ui.tarjetas_cap; k < nueva; k++) nuevo[k] = 0.0;
        forja_ui.tarjetas_h = nuevo;
        forja_ui.tarjetas_cap = nueva;
    }
    if (idx >= forja_ui.tarjetas_n) forja_ui.tarjetas_n = idx + 1;
    forja_ui.tarjetas_h[idx] = alto;
}

static void forja_ui_caja_cerrar(double alto_caja) {
    ForjaUiEstilo *e = forja_ui_estilo();
    if (forja_ui.pila_n <= 0) return;
    int n = forja_ui.pila_n - 1;
    forja_ui.pila_n--;
    int idx = forja_ui.pila_idx[n];
    forja_ui_guardar_alto_tarjeta(idx, alto_caja);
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
    double alto = forja_ui_alto_tarjeta(idx, 140.0);
    if (alto < 40.0) alto = 40.0;
    forja_ui.last_panel_x = x; forja_ui.last_panel_y = y; forja_ui.last_panel_w = ancho;
    int d = forja_ui.pila_n;
    int ibg = forja_ui.lista.n;
    forja_ui_redondo(x, y, ancho, alto, e->radio + 2, e->panel);
    int iborde = forja_ui.lista.n;
    forja_ui_borde(x, y, ancho, alto, e->radio + 2, e->borde);
    if (d >= 0 && d < FORJA_UI_MAX_PILAS + 2) {
        forja_ui.panel_op_bg[d] = ibg;
        forja_ui.panel_op_borde[d] = iborde;
    }
    forja_ui_caja_abrir(x, y, ancho, 0.0, idx);
}

static void forja_ui_panel_ajustar_alto(int d, double alto) {
    if (d < 0 || d >= FORJA_UI_MAX_PILAS + 2) return;
    int ibg = forja_ui.panel_op_bg[d];
    int ibd = forja_ui.panel_op_borde[d];
    if (ibg >= 0 && ibg < forja_ui.lista.n && forja_ui.lista.ops[ibg].tipo == OP_REDONDO)
        forja_ui.lista.ops[ibg].h = alto;
    if (ibd >= 0 && ibd < forja_ui.lista.n && forja_ui.lista.ops[ibd].tipo == OP_BORDE)
        forja_ui.lista.ops[ibd].h = alto;
}

void forja_ui_fin_panel(void) {
    ForjaUiEstilo *e = forja_ui_estilo();
    if (forja_ui.pila_n <= 0) return;
    int d = forja_ui.pila_n - 1;
    double alto = forja_ui.ly + (double)e->padding - forja_ui.pila_y[d];
    forja_ui_panel_ajustar_alto(d, alto);
    forja_ui_caja_cerrar(alto);
}

int64_t forja_ui_fin_panel_clic(void) {
    ForjaUiEstilo *e = forja_ui_estilo();
    if (forja_ui.pila_n <= 0) return 0;
    double x = forja_ui.last_panel_x, y = forja_ui.last_panel_y, w = forja_ui.last_panel_w;
    double alto = forja_ui.ly + (double)e->padding - forja_ui.pila_y[forja_ui.pila_n - 1];
    if (alto < 1.0) alto = 1.0;
    int64_t id = forja_ui_nuevo_id();
    int click = forja_ui_clic(id, x, y, w, alto);
    forja_ui_fin_panel();
    return click;
}

int64_t forja_ui_modal_abrir(const char *titulo) {
    ForjaUiEstilo *e = forja_ui_estilo();
    double w = (double)forja_ui.ancho - 32.0;
    if (w > 380.0) w = 380.0;
    if (w < 120.0) w = 120.0;
    double x = ((double)forja_ui.ancho - w) / 2.0;
    double h = forja_ui.modal_h;
    if (h < 140.0) h = 220.0;
    double max_h = (double)forja_ui.alto - 32.0;
    if (max_h < 100.0) max_h = 100.0;
    if (h > max_h) h = max_h;
    double y = ((double)forja_ui.alto - h) / 2.0;
    if (y < 16.0) y = 16.0;

    forja_ui.modal_guardado = 1;
    forja_ui.modal_prev_lx = forja_ui.lx;
    forja_ui.modal_prev_ly = forja_ui.ly;
    forja_ui.modal_prev_der = forja_ui.borde_der;
    forja_ui.modal_prev_en_fila = forja_ui.en_fila;
    forja_ui.modal_prev_fx = forja_ui.fila_x;
    forja_ui.modal_prev_fy = forja_ui.fila_y;
    forja_ui.modal_prev_fa = forja_ui.fila_alto;
    forja_ui.modal_prev_cols = forja_ui.fila_columnas;
    forja_ui.modal_prev_min = forja_ui.fila_min;
    forja_ui.modal_prev_cw = forja_ui.celda_w;
    forja_ui.modal_prev_clip_activo = forja_ui.clip_layout_activo;
    forja_ui.modal_prev_clip_x0 = forja_ui.clip_layout_x0;
    forja_ui.modal_prev_clip_y0 = forja_ui.clip_layout_y0;
    forja_ui.modal_prev_clip_x1 = forja_ui.clip_layout_x1;
    forja_ui.modal_prev_clip_y1 = forja_ui.clip_layout_y1;

    forja_ui_redondo(x + 3.0, y + 5.0, w, h, e->radio + 6, (ForjaUiColor){8, 6, 7});
    forja_ui_redondo(x, y, w, h, e->radio + 4, e->panel);
    forja_ui_borde(x, y, w, h, e->radio + 4, e->borde);
    double cabecera = 0.0;
    if (titulo && titulo[0]) {
        int64_t tam = e->tam_texto + 3;
        forja_ui_texto_peso(x + (double)e->padding + 2.0, y + 12.0,
                            w - 2.0 * (double)e->padding, (double)tam + 8.0,
                            titulo, e->texto, tam, 0, FW_SEMIBOLD);
        cabecera = (double)tam + 18.0;
    }
    forja_ui.modal_rect_x = x;
    forja_ui.modal_rect_y = y;
    forja_ui.modal_rect_w = w;
    forja_ui.modal_rect_h = h;
    forja_ui.lx = x + (double)e->padding;
    forja_ui.borde_der = x + w - (double)e->padding;
    forja_ui.ly = y + (double)e->padding + cabecera;
    forja_ui.en_fila = 0;
    forja_ui.fila_columnas = 0;
    forja_ui.fila_min = 0.0;
    forja_ui.clip_layout_activo = 0;
    forja_ui.modal_en = 1;
    forja_ui.modal_prev = 1;

    int fuera = 0;
    if (forja_ui.modal_input_bloq && forja_ui.recien_soltado && !forja_ui.scroll_hubo_arrastre) {
        if (forja_ui.mx < x || forja_ui.mx >= x + w
            || forja_ui.my < y || forja_ui.my >= y + h) fuera = 1;
    }
    return fuera;
}

void forja_ui_modal_cerrar(void) {
    ForjaUiEstilo *e = forja_ui_estilo();
    double h = forja_ui.ly + (double)e->padding - forja_ui.modal_rect_y;
    if (h < 90.0) h = 90.0;
    double max_h = (double)forja_ui.alto - 32.0;
    if (max_h < 100.0) max_h = 100.0;
    if (h > max_h) h = max_h;
    forja_ui.modal_h = h;
    if (forja_ui.modal_guardado) {
        forja_ui.lx = forja_ui.modal_prev_lx;
        forja_ui.ly = forja_ui.modal_prev_ly;
        forja_ui.borde_der = forja_ui.modal_prev_der;
        forja_ui.en_fila = forja_ui.modal_prev_en_fila;
        forja_ui.fila_x = forja_ui.modal_prev_fx;
        forja_ui.fila_y = forja_ui.modal_prev_fy;
        forja_ui.fila_alto = forja_ui.modal_prev_fa;
        forja_ui.fila_columnas = forja_ui.modal_prev_cols;
        forja_ui.fila_min = forja_ui.modal_prev_min;
        forja_ui.celda_w = forja_ui.modal_prev_cw;
        forja_ui.clip_layout_activo = forja_ui.modal_prev_clip_activo;
        forja_ui.clip_layout_x0 = forja_ui.modal_prev_clip_x0;
        forja_ui.clip_layout_y0 = forja_ui.modal_prev_clip_y0;
        forja_ui.clip_layout_x1 = forja_ui.modal_prev_clip_x1;
        forja_ui.clip_layout_y1 = forja_ui.modal_prev_clip_y1;
        forja_ui.modal_guardado = 0;
    }
    forja_ui.modal_en = 0;
}

void forja_ui_barra_abrir(void) {
    ForjaUiEstilo *e = forja_ui_estilo();
    double w = (double)forja_ui.ancho - 24.0;
    if (w > 400.0) w = 400.0;
    if (w < 120.0) w = 120.0;
    double h = 60.0;
    double x = ((double)forja_ui.ancho - w) / 2.0;
    double y = (double)forja_ui.alto - 12.0 - h;
    ForjaUiColor sh = { e->fondo.r * 2 / 3, e->fondo.g * 2 / 3, e->fondo.b * 2 / 3 };
    forja_ui_redondo(x, y + 4.0, w, h, 30, sh);
    forja_ui_redondo(x, y, w, h, 30, e->panel);
    forja_ui_borde(x, y, w, h, 30, e->borde);

    forja_ui.barra_guardado = 1;
    forja_ui.barra_prev_lx = forja_ui.lx;
    forja_ui.barra_prev_ly = forja_ui.ly;
    forja_ui.barra_prev_der = forja_ui.borde_der;
    forja_ui.barra_prev_en_fila = forja_ui.en_fila;
    forja_ui.barra_prev_fx = forja_ui.fila_x;
    forja_ui.barra_prev_fy = forja_ui.fila_y;
    forja_ui.barra_prev_fa = forja_ui.fila_alto;
    forja_ui.barra_prev_cols = forja_ui.fila_columnas;
    forja_ui.barra_prev_min = forja_ui.fila_min;
    forja_ui.barra_prev_cw = forja_ui.celda_w;
    forja_ui.barra_prev_clip_activo = forja_ui.clip_layout_activo;
    forja_ui.barra_prev_clip_x0 = forja_ui.clip_layout_x0;
    forja_ui.barra_prev_clip_y0 = forja_ui.clip_layout_y0;
    forja_ui.barra_prev_clip_x1 = forja_ui.clip_layout_x1;
    forja_ui.barra_prev_clip_y1 = forja_ui.clip_layout_y1;

    forja_ui.lx = x;
    forja_ui.borde_der = x + w;
    forja_ui.ly = y + 10.0;
    forja_ui.en_fila = 0;
    forja_ui.fila_columnas = 0;
    forja_ui.fila_min = 0.0;
    forja_ui.clip_layout_activo = 0;
}

void forja_ui_barra_cerrar(void) {
    if (!forja_ui.barra_guardado) return;
    forja_ui.lx = forja_ui.barra_prev_lx;
    forja_ui.ly = forja_ui.barra_prev_ly;
    forja_ui.borde_der = forja_ui.barra_prev_der;
    forja_ui.en_fila = forja_ui.barra_prev_en_fila;
    forja_ui.fila_x = forja_ui.barra_prev_fx;
    forja_ui.fila_y = forja_ui.barra_prev_fy;
    forja_ui.fila_alto = forja_ui.barra_prev_fa;
    forja_ui.fila_columnas = forja_ui.barra_prev_cols;
    forja_ui.fila_min = forja_ui.barra_prev_min;
    forja_ui.celda_w = forja_ui.barra_prev_cw;
    forja_ui.clip_layout_activo = forja_ui.barra_prev_clip_activo;
    forja_ui.clip_layout_x0 = forja_ui.barra_prev_clip_x0;
    forja_ui.clip_layout_y0 = forja_ui.barra_prev_clip_y0;
    forja_ui.clip_layout_x1 = forja_ui.barra_prev_clip_x1;
    forja_ui.clip_layout_y1 = forja_ui.barra_prev_clip_y1;
    forja_ui.barra_guardado = 0;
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
        h = forja_ui_alto_tarjeta(idx, 180.0);
        if (h < 60.0) h = 60.0;
    }
    int d = forja_ui.pila_n;
    int ibg = forja_ui.lista.n;
    forja_ui_redondo(x, y, ancho, h, e->radio + 2, e->panel);
    int iborde = forja_ui.lista.n;
    forja_ui_borde(x, y, ancho, h, e->radio + 2, e->borde);
    if (d >= 0 && d < FORJA_UI_MAX_PILAS + 2) {
        forja_ui.panel_op_bg[d] = ibg;
        forja_ui.panel_op_borde[d] = iborde;
    }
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
    int d = forja_ui.pila_n - 1;
    double alto = forja_ui.ly + (double)e->padding - forja_ui.pila_y[d];
    if (alto > 0.0) forja_ui_panel_ajustar_alto(d, alto);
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
    double x0 = forja_ui.lx;
    double y = forja_ui.ly;
    double total_w = forja_ui_ancho_region();
    double h = (double)e->tam_texto + 2.0 * (double)e->padding + 16.0;
    int64_t n = forja_ui_cantidad(etiquetas);
    if (n < 1) n = 1;
    double w = total_w / (double)n;
    int64_t nuevo = seleccionada;
    for (int64_t k = 0; k < n; k++) {
        int64_t id = forja_ui_nuevo_id();
        const char *t = forja_ui_texto_celda(etiquetas, k);
        double x = x0 + (double)k * w;
        int hover = forja_ui_hover(x, y, w, h);
        if (forja_ui.recien_pulsado && hover) forja_ui.activo_widget = id;
        if (forja_ui.recien_soltado && forja_ui.activo_widget == id) {
            if (hover) nuevo = k;
            forja_ui.activo_widget = 0;
        }
        int activa = k == seleccionada;
        forja_ui_texto_peso(x, y, w, h, t,
                            activa ? e->acento_hover : (hover ? e->texto : e->texto_suave),
                            e->tam_texto, 1, activa ? 600 : FW_NORMAL);
        if (activa) {
            double tw = forja_ui_texto_ancho_peso(t, e->tam_texto, 600, e->mono);
            double iw = tw + 16.0;
            if (iw > w - 8.0) iw = w - 8.0;
            if (iw < 16.0) iw = 16.0;
            forja_ui_redondo(x + (w - iw) / 2.0, y + h - 8.0, iw, 3.0, 1.5, e->acento);
        }
    }
    forja_ui_llenar(x0, y + h, total_w, 1, e->borde);
    forja_ui.ly += h + (double)e->espacio;
    return nuevo;
}


/* ── barra de navegación flotante (píldora) ────────────────────────────── */
void forja_ui_reservar_inferior(double px) {
    if (px < 0.0) px = 0.0;
    forja_ui.reserva_inferior = px;
}

static ForjaUiColor forja_ui_mezcla_color(ForjaUiColor a, ForjaUiColor b, double t) {
    ForjaUiColor r;
    r.r = (int)((double)a.r * (1.0 - t) + (double)b.r * t + 0.5);
    r.g = (int)((double)a.g * (1.0 - t) + (double)b.g * t + 0.5);
    r.b = (int)((double)a.b * (1.0 - t) + (double)b.b * t + 0.5);
    return r;
}

static void forja_ui_nav_icono(int64_t k, double cx, double cy, ForjaUiColor ic) {
    static const char *nombres[] = {
        "ic_nav_curso.xml", "ic_nav_practica.xml", "ic_nav_juegos.xml",
        "ic_nav_ide.xml", "ic_nav_info.xml", "ic_nav_perfil.xml",
        "ic_nav_generico.xml"
    };
    const char *ruta = nombres[k % 7];
    forja_ui_imagen_tinte(cx - 11.0, cy - 11.0, 22.0, 22.0, ruta, ic);
}

static double forja_ui_bezier(double x1, double y1, double x2, double y2, double x) {
    double lo = 0.0, hi = 1.0;
    for (int i = 0; i < 18; i++) {
        double m = (lo + hi) * 0.5;
        double xm = 3.0 * (1.0 - m) * (1.0 - m) * m * x1
                  + 3.0 * (1.0 - m) * m * m * x2 + m * m * m;
        if (xm < x) lo = m; else hi = m;
    }
    double t = (lo + hi) * 0.5;
    return 3.0 * (1.0 - t) * (1.0 - t) * t * y1
         + 3.0 * (1.0 - t) * t * t * y2 + t * t * t;
}

static void forja_ui_nav_medidas(void *etiquetas, int64_t n, int64_t sel,
                                 double content, double *anchos) {
    const char *t = forja_ui_texto_celda(etiquetas, sel);
    double label_w = forja_ui_texto_ancho_peso(t, 13, 600, 0);
    double sel_w = 56.0 + label_w;
    if (sel_w < 72.0) sel_w = 72.0;
    if (sel_w > content * 0.62) sel_w = content * 0.62;
    double un_w = n > 1 ? (content - sel_w) / (double)(n - 1) : content;
    if (un_w < 32.0) {
        un_w = 32.0;
        sel_w = content - un_w * (double)(n - 1);
        if (sel_w < 48.0) sel_w = 48.0;
    }
    for (int64_t k = 0; k < n; k++) {
        anchos[k] = k == sel ? sel_w : un_w;
    }
}

/* Sufijo más largo de `txt` que entra en `disponible` (revelado tipo clip). */
static double forja_ui_nav_texto_sufijo(double x, double y, double h, const char *txt,
                                        double disponible, ForjaUiColor c) {
    if (disponible <= 1.0 || !txt || !txt[0]) return 0.0;
    const char *ini = txt;
    double w = forja_ui_texto_ancho_peso(ini, 13, 600, 0);
    while (w > disponible && *ini) {
        int largo = 0;
        forja_ui_cp_utf8((const unsigned char *)ini, &largo);
        if (largo < 1) largo = 1;
        if (!ini[largo]) break;
        ini += largo;
        w = forja_ui_texto_ancho_peso(ini, 13, 600, 0);
    }
    if (w > disponible + 0.5) return 0.0;
    forja_ui_texto_peso(x, y, w + 2.0, h, ini, c, 13, 0, 600);
    return w;
}

int64_t forja_ui_barra_nav(void *etiquetas, int64_t seleccionada) {
    ForjaUiEstilo *e = forja_ui_estilo();
    int64_t n = forja_ui_cantidad(etiquetas);
    if (n < 1) return seleccionada;
    if (n > 16) n = 16;
    if (seleccionada < 0) seleccionada = 0;
    if (seleccionada >= n) seleccionada = n - 1;

    double bar_h = 60.0;
    double bar_w = (double)forja_ui.ancho - 24.0;
    if (bar_w > 440.0) bar_w = 440.0;
    if (bar_w < 120.0) bar_w = (double)forja_ui.ancho;
    double x0 = ((double)forja_ui.ancho - bar_w) / 2.0;
    double y0 = (double)forja_ui.alto - 12.0 - bar_h;
    double pad = 6.0;
    double content = bar_w - 2.0 * pad;
    double *anchos = forja_ui.nav_w;
    double destino[16];
    forja_ui_nav_medidas(etiquetas, n, seleccionada, content, destino);

    int64_t ahora = (int64_t)forja_ui_ahora_ms();
    if (!forja_ui.nav_primera) {
        forja_ui.nav_primera = 1;
        forja_ui.nav_n = (int)n;
        forja_ui.nav_sel_prev = seleccionada;
        forja_ui.nav_from_sel = seleccionada;
        forja_ui.nav_animando = 0;
        for (int64_t k = 0; k < n; k++) {
            forja_ui.nav_w[k] = destino[k];
            forja_ui.nav_to_w[k] = destino[k];
            forja_ui.nav_from_w[k] = destino[k];
        }
    } else if (n != forja_ui.nav_n || !forja_ui.nav_animando) {
        if (seleccionada != forja_ui.nav_sel_prev) {
            forja_ui.nav_from_sel = forja_ui.nav_sel_prev;
            forja_ui.nav_sel_prev = seleccionada;
            for (int64_t k = 0; k < n; k++) forja_ui.nav_from_w[k] = forja_ui.nav_w[k];
            for (int64_t k = 0; k < n; k++) forja_ui.nav_to_w[k] = destino[k];
            forja_ui.nav_n = (int)n;
            forja_ui.nav_anim_ini = ahora;
            forja_ui.nav_animando = 1;
        } else {
            for (int64_t k = 0; k < n; k++) forja_ui.nav_w[k] = destino[k];
        }
    } else if (seleccionada != forja_ui.nav_sel_prev) {
        forja_ui.nav_from_sel = forja_ui.nav_sel_prev;
        forja_ui.nav_sel_prev = seleccionada;
        for (int64_t k = 0; k < n; k++) forja_ui.nav_from_w[k] = forja_ui.nav_w[k];
        for (int64_t k = 0; k < n; k++) forja_ui.nav_to_w[k] = destino[k];
        forja_ui.nav_n = (int)n;
        forja_ui.nav_anim_ini = ahora;
        forja_ui.nav_animando = 1;
    }

    double t = 1.0;
    int64_t desde_sel = seleccionada;
    if (forja_ui.nav_animando) {
        t = (double)(ahora - (int64_t)forja_ui.nav_anim_ini) / 420.0;
        if (t >= 1.0) {
            t = 1.0;
            forja_ui.nav_animando = 0;
            for (int64_t k = 0; k < n; k++) forja_ui.nav_w[k] = forja_ui.nav_to_w[k];
        } else {
            if (t < 0.0) t = 0.0;
            double s = forja_ui_bezier(0.2, 0.0, 0.0, 1.0, t);
            for (int64_t k = 0; k < n; k++) {
                forja_ui.nav_w[k] = forja_ui.nav_from_w[k]
                    + (forja_ui.nav_to_w[k] - forja_ui.nav_from_w[k]) * s;
            }
            desde_sel = forja_ui.nav_from_sel;
        }
    }
    double ease = forja_ui.nav_animando ? forja_ui_bezier(0.2, 0.0, 0.0, 1.0, t) : 1.0;
    (void)anchos;

    ForjaUiColor sh1 = forja_ui_mezcla_color(e->fondo, (ForjaUiColor){0, 0, 0}, 0.16);
    ForjaUiColor sh2 = forja_ui_mezcla_color(e->fondo, (ForjaUiColor){0, 0, 0}, 0.28);
    forja_ui_redondo(x0, y0 + 5.0, bar_w, bar_h, 30, sh1);
    forja_ui_redondo(x0, y0 + 2.0, bar_w, bar_h, 30, sh2);
    forja_ui_redondo(x0, y0, bar_w, bar_h, 30, e->panel);
    forja_ui_borde(x0, y0, bar_w, bar_h, 30, e->borde);

    /* Fondos animados de los ítems seleccionados (viejo saliente + nuevo entrante). */
    double xs[16];
    double cur = x0 + pad;
    for (int64_t k = 0; k < n; k++) {
        xs[k] = cur;
        cur += forja_ui.nav_w[k];
    }
    ForjaUiColor halo1 = forja_ui_mezcla_color(e->panel, e->acento, 0.35);
    ForjaUiColor halo2 = forja_ui_mezcla_color(e->panel, e->acento, 0.65);
    if (forja_ui.nav_animando && desde_sel != seleccionada && desde_sel >= 0 && desde_sel < n) {
        ForjaUiColor viejo = forja_ui_mezcla_color(e->acento, e->panel, ease);
        forja_ui_redondo(xs[desde_sel], y0 + 6.0, forja_ui.nav_w[desde_sel], 48.0, 24, viejo);
    }
    if (seleccionada >= 0 && seleccionada < n) {
        double px = xs[seleccionada], pw = forja_ui.nav_w[seleccionada];
        double fuerza = forja_ui.nav_animando ? (0.35 + 0.65 * ease) : 1.0;
        ForjaUiColor h1 = forja_ui_mezcla_color(e->panel, halo1, fuerza);
        ForjaUiColor h2 = forja_ui_mezcla_color(e->panel, halo2, fuerza);
        forja_ui_redondo(px - 3.0, y0 + 3.0, pw + 6.0, 54.0, 27, h1);
        forja_ui_redondo(px - 2.0, y0 + 4.0, pw + 4.0, 52.0, 26, h2);
        forja_ui_redondo(px, y0 + 6.0, pw, 48.0, 24, e->acento);
    }

    int64_t nuevo = seleccionada;
    double cy = y0 + bar_h / 2.0;
    for (int64_t k = 0; k < n; k++) {
        double ix = xs[k], iw = forja_ui.nav_w[k];
        int hover = forja_ui_hover(ix, y0, iw, bar_h);
        int64_t id = forja_ui_nuevo_id();
        if (forja_ui.recien_pulsado && hover) forja_ui.activo_widget = id;
        if (forja_ui.recien_soltado && forja_ui.activo_widget == id) {
            if (hover) nuevo = k;
            forja_ui.activo_widget = 0;
        }
        int es_nuevo = k == seleccionada;
        int es_viejo = forja_ui.nav_animando && k == desde_sel && desde_sel != seleccionada;
        ForjaUiColor ic = es_nuevo ? e->texto : (hover ? e->texto : e->texto_suave);
        double cx = (es_nuevo || es_viejo) ? ix + 14.0 + 11.0 : ix + iw / 2.0;
        if (es_viejo) ic = forja_ui_mezcla_color(e->texto_suave, e->texto, 1.0 - ease);
        forja_ui_nav_icono(k, cx, cy, ic);
        if (es_nuevo || es_viejo) {
            const char *txt = forja_ui_texto_celda(etiquetas, k);
            double disponible = iw - 56.0;
            if (es_viejo && forja_ui.nav_animando) {
                /* el viejo colapsa con su etiqueta recortada */
            }
            forja_ui_nav_texto_sufijo(ix + 42.0, y0, bar_h, txt, disponible, ic);
        }
    }
    return nuevo;
}


/* ── insets y render bajo demanda ──────────────────────────────────────── */
double forja_ui_inset_superior(void) {
    double sy = forja_ui.escala_y > 0.0 ? forja_ui.escala_y : 1.0;
    return (double)forja_ui_margen_superior_px / sy;
}

double forja_ui_inset_inferior(void) {
    double sy = forja_ui.escala_y > 0.0 ? forja_ui.escala_y : 1.0;
    return (double)forja_ui_margen_inferior_px / sy;
}

double forja_ui_desplazamiento(void) {
    return forja_ui.scroll_offset;
}

void forja_ui_desplazable_al_final(void) {
    forja_ui.scroll_ir_final = 1;
}

double forja_ui_inset_teclado(void) {
    double sy = forja_ui.escala_y > 0.0 ? forja_ui.escala_y : 1.0;
    return (double)forja_ui_margen_teclado_px / sy;
}

void forja_ui_tema_sistema_fijar(int oscuro) {
    forja_ui_sistema_oscuro = oscuro ? 1 : 0;
}

int64_t forja_ui_tema_sistema_oscuro(void) {
    return forja_ui_sistema_oscuro;
}

void forja_ui_mantener_activo(int64_t activo) {
    forja_ui.forzar_activo = activo ? 1 : 0;
}

int forja_ui_timeout_ms(void) {
    if (forja_ui.pulsado || forja_ui.recien_pulsado || forja_ui.recien_soltado
        || forja_ui.teclas_n > 0 || forja_ui.scroll_arrastrando
        || fabs(forja_ui.scroll_vel) > 8.0 || forja_ui.nav_animando
        || forja_ui.forzar_activo) return 0;
    if (forja_ui.foco_widget != 0) return 120;
    return 250;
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

void forja_ui_usar_fuente_codigo(int64_t activo) {
    forja_ui_estilo()->mono = activo ? 1 : 0;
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

/* Ancho lógico real del texto con la fuente actual (o la indicada).
 * tam <= 0 usa el tamaño de texto actual; peso <= 0 usa normal;
 * mono < 0 usa la fuente actual. */
double forja_ui_ancho_texto(const char *s, int64_t tam, int64_t peso, int64_t mono) {
    ForjaUiEstilo *e = forja_ui_estilo();
    if (tam <= 0) tam = e->tam_texto;
    if (peso <= 0) peso = FW_NORMAL;
    int usar_mono = mono < 0 ? e->mono : (mono ? 1 : 0);
    double sy = forja_ui.escala_y > 0.0 ? forja_ui.escala_y : 1.0;
    int64_t tam_px = (int64_t)((double)tam * sy + 0.5);
    if (tam_px < 1) tam_px = 1;
    double w = forja_ui_texto_ancho_peso(s ? s : "", tam_px, (int)peso, usar_mono);
    return w / sy;
}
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
