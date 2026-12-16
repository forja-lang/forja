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
 * En Windows hay ventana (Win32, con `WM_SIZE` que recrea el backbuffer) o
 * modo headless (`FORJA_UI_HEADLESS=1`). En otras plataformas sólo headless:
 * la lógica, el layout y el cronómetro corren; el dibujo es no-op.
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

typedef struct {
    int64_t tam;
    int peso;
    void *h;
    int alto;
} ForjaUiFuente;

typedef struct {
    int activa;
    int con_ventana;
    int cerrada;
    int headless;
    int64_t ancho, alto;
    /* dibujo */
    void *dc;        /* HDC */
    void *bmp;       /* HBITMAP */
    void *bmp_previo;
    void *datos;     /* bits del DIB */
    int gdi_sucio;   /* hay llamadas GDI pendientes de volcar al DIB */
    void *ventana;   /* HWND */
    ForjaUiFuente fuentes[FORJA_UI_MAX_FUENTES];
    int fuentes_n;
    /* puntero y teclado */
    double mx, my;
    int pulsado;
    int recien_pulsado;
    int recien_soltado;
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
    int pila_n;
    int64_t id_siguiente;
    int64_t activo_widget;
    int64_t foco_widget;
    int64_t arrastre_widget;
    ForjaUiCampo campos[FORJA_UI_MAX_CAMPOS];
    int campos_n;
    /* desplegable (`_ui_selector`): se dibuja al final del cuadro, encima del
       resto, y el clic se resuelve en el cuadro siguiente. */
    int64_t selector_abierto;
    double selector_x, selector_y, selector_alto;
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

/* ── dibujo: rasterizador con AA + GDI para el texto ────────────────────── */
/* Antes de escribir los bits con CPU: volcar lo que GDI haya dejado en lote. */
static void forja_ui_sync_dib(void) {
#ifdef _WIN32
    if (forja_ui.gdi_sucio) {
        GdiFlush();
        forja_ui.gdi_sucio = 0;
    }
#endif
}

static void forja_ui_px(int x, int y, ForjaUiColor c, double a) {
    if (!forja_ui.datos || a <= 0.0) return;
    if (x < 0 || y < 0 || x >= (int)forja_ui.ancho || y >= (int)forja_ui.alto) return;
    if (a > 1.0) a = 1.0;
    unsigned char *p = (unsigned char *)forja_ui.datos
                       + ((size_t)y * (size_t)forja_ui.ancho + (size_t)x) * 4;
    if (a >= 0.999) {
        p[0] = (unsigned char)c.b;
        p[1] = (unsigned char)c.g;
        p[2] = (unsigned char)c.r;
        p[3] = 255;
        return;
    }
    double ia = 1.0 - a;
    p[0] = (unsigned char)(p[0] * ia + c.b * a + 0.5);
    p[1] = (unsigned char)(p[1] * ia + c.g * a + 0.5);
    p[2] = (unsigned char)(p[2] * ia + c.r * a + 0.5);
    p[3] = 255;
}

/* Distancia con signo a un rect redondeado (negativa adentro). sqrt sólo en
 * las 4 esquinas: el resto son distancias axiales. */
static double forja_ui_sdf_rect(double px, double py, double cx, double cy,
                                double hw, double hh, double r) {
    double qx = fabs(px - cx) - (hw - r);
    double qy = fabs(py - cy) - (hh - r);
    if (qx > 0 && qy > 0) return sqrt(qx * qx + qy * qy) - r;
    double m = qx > qy ? qx : qy;
    return m - r;
}

/* Rect redondeado relleno (`grosor` 0) o contorno de `grosor` px. */
static void forja_ui_forma(double x, double y, double w, double h, double r,
                           ForjaUiColor c, double grosor) {
    if (!forja_ui.datos || w <= 0 || h <= 0) return;
    forja_ui_sync_dib();
    if (r > w / 2.0) r = w / 2.0;
    if (r > h / 2.0) r = h / 2.0;
    if (r < 0) r = 0;
    int x0 = (int)x - 1, x1 = (int)(x + w) + 2;
    int y0 = (int)y - 1, y1 = (int)(y + h) + 2;
    if (x0 < 0) x0 = 0;
    if (y0 < 0) y0 = 0;
    if (x1 > (int)forja_ui.ancho) x1 = (int)forja_ui.ancho;
    if (y1 > (int)forja_ui.alto) y1 = (int)forja_ui.alto;
    if (r <= 0.01 && grosor <= 0.0) {
        for (int py = y0; py < y1; py++) {
            unsigned char *fila = (unsigned char *)forja_ui.datos
                                  + ((size_t)py * (size_t)forja_ui.ancho + (size_t)x0) * 4;
            for (int px = x0; px < x1; px++) {
                fila[0] = (unsigned char)c.b;
                fila[1] = (unsigned char)c.g;
                fila[2] = (unsigned char)c.r;
                fila[3] = 255;
                fila += 4;
            }
        }
        return;
    }
    double cx = x + w / 2.0, cy = y + h / 2.0, hw = w / 2.0, hh = h / 2.0;
    /* Interior pleno (sin cobertura parcial): copia directa. */
    double ix0 = ceil(x + r), ix1 = floor(x + w - r);
    double iy0 = ceil(y + r), iy1 = floor(y + h - r);
    if (grosor <= 0.0 && ix1 > ix0 && iy1 > iy0) {
        int ax0 = (int)ix0 < x0 ? x0 : (int)ix0;
        int ax1 = (int)ix1 > x1 ? x1 : (int)ix1;
        int ay0 = (int)iy0 < y0 ? y0 : (int)iy0;
        int ay1 = (int)iy1 > y1 ? y1 : (int)iy1;
        for (int py = ay0; py < ay1; py++) {
            unsigned char *fila = (unsigned char *)forja_ui.datos
                                  + ((size_t)py * (size_t)forja_ui.ancho + (size_t)ax0) * 4;
            for (int px = ax0; px < ax1; px++) {
                fila[0] = (unsigned char)c.b;
                fila[1] = (unsigned char)c.g;
                fila[2] = (unsigned char)c.r;
                fila[3] = 255;
                fila += 4;
            }
        }
    }
    double lim_der = cx + hw - grosor - 0.5, lim_izq = cx - (hw - grosor - 0.5);
    double lim_aba = cy + hh - grosor - 0.5, lim_arr = cy - (hh - grosor - 0.5);
    for (int py = y0; py < y1; py++) {
        double fy = (double)py + 0.5;
        /* Interior pleno: en relleno ya se copió; en borde queda fuera. */
        int en_nucleo_y = grosor > 0.0
            ? (fy >= lim_arr && fy <= lim_aba)
            : (fy > iy0 && fy < iy1);
        for (int px = x0; px < x1; px++) {
            double fx = (double)px + 0.5;
            if (en_nucleo_y) {
                double izq = grosor > 0.0 ? lim_izq : ix0 + 1.0;
                double der = grosor > 0.0 ? lim_der : ix1 - 1.0;
                if (fx >= izq && fx <= der) {
                    int salto = (int)der;   /* el for suma 1 después */
                    if (salto > px) px = salto;
                    continue;
                }
            }
            double d = forja_ui_sdf_rect(fx, fy, cx, cy, hw, hh, r);
            double cov = 0.5 - d;
            if (cov <= 0.0) continue;
            if (cov > 1.0) cov = 1.0;
            if (grosor > 0.0) {
                double adentro = 0.5 - (d + grosor);
                if (adentro > 0.0) cov -= (adentro > 1.0 ? 1.0 : adentro);
                if (cov <= 0.0) continue;
            }
            forja_ui_px(px, py, c, cov);
        }
    }
}

static void forja_ui_llenar(double x, double y, double w, double h, ForjaUiColor c) {
    forja_ui_forma(x, y, w, h, 0.0, c, 0.0);
}

static void forja_ui_redondo(double x, double y, double w, double h, int64_t radio, ForjaUiColor c) {
    forja_ui_forma(x, y, w, h, (double)radio, c, 0.0);
}

static void forja_ui_borde(double x, double y, double w, double h, int64_t radio, ForjaUiColor c) {
    forja_ui_forma(x, y, w, h, (double)radio, c, 1.0);
}

static void forja_ui_linea(double x1, double y1, double x2, double y2, ForjaUiColor c) {
    if (!forja_ui.datos) return;
    forja_ui_sync_dib();
    double dx = x2 - x1, dy = y2 - y1;
    double largo2 = dx * dx + dy * dy;
    double radio = 1.1;
    int x0 = (int)floor(x1 < x2 ? x1 : x2) - 2, x1i = (int)ceil(x1 > x2 ? x1 : x2) + 2;
    int y0 = (int)floor(y1 < y2 ? y1 : y2) - 2, y1i = (int)ceil(y1 > y2 ? y1 : y2) + 2;
    if (x0 < 0) x0 = 0;
    if (y0 < 0) y0 = 0;
    if (x1i > (int)forja_ui.ancho) x1i = (int)forja_ui.ancho;
    if (y1i > (int)forja_ui.alto) y1i = (int)forja_ui.alto;
    for (int py = y0; py < y1i; py++) {
        for (int px = x0; px < x1i; px++) {
            double fx = (double)px + 0.5 - x1, fy = (double)py + 0.5 - y1;
            double t = largo2 > 0 ? (fx * dx + fy * dy) / largo2 : 0.0;
            if (t < 0) t = 0;
            if (t > 1) t = 1;
            double ax = fx - t * dx, ay = fy - t * dy;
            double cov = 0.5 + radio - sqrt(ax * ax + ay * ay);
            if (cov > 0) forja_ui_px(px, py, c, cov > 1 ? 1 : cov);
        }
    }
}

/* Anillo (o arco): `desde`/`hasta` en radianes, 0 = arriba y sentido horario. */
static void forja_ui_anillo(double cx, double cy, double radio, double grosor,
                            double desde, double hasta, ForjaUiColor c) {
    if (!forja_ui.datos) return;
    forja_ui_sync_dib();
    double medio = radio - grosor / 2.0;
    double r_ext = radio + 1.0;
    int x0 = (int)(cx - r_ext), x1 = (int)(cx + r_ext) + 1;
    int y0 = (int)(cy - r_ext), y1 = (int)(cy + r_ext) + 1;
    if (x0 < 0) x0 = 0;
    if (y0 < 0) y0 = 0;
    if (x1 > (int)forja_ui.ancho) x1 = (int)forja_ui.ancho;
    if (y1 > (int)forja_ui.alto) y1 = (int)forja_ui.alto;
    for (int py = y0; py < y1; py++) {
        for (int px = x0; px < x1; px++) {
            double dx = (double)px + 0.5 - cx, dy = (double)py + 0.5 - cy;
            double dist = sqrt(dx * dx + dy * dy);
            double a_rad = sqrt((dist - medio) * (dist - medio));
            double cov = 0.5 + grosor / 2.0 - a_rad;
            if (cov <= 0.0) continue;
            if (hasta - desde < 6.283185307179586 - 0.001) {
                double ang = atan2(dx, -dy);
                if (ang < 0) ang += 6.283185307179586;
                if (ang > hasta || ang < desde) continue;
            }
            if (cov > 1.0) cov = 1.0;
            forja_ui_px(px, py, c, cov);
        }
    }
}

/* Texto: GDI con antialias gris, fuentes cacheadas por (tamaño, peso) y
 * ExtTextOutA (una pasada, sin el maquetado de DrawTextA). */
#ifdef _WIN32
static ForjaUiFuente *forja_ui_fuente(int64_t tam, int peso) {
    for (int i = 0; i < forja_ui.fuentes_n; i++) {
        if (forja_ui.fuentes[i].tam == tam && forja_ui.fuentes[i].peso == peso) {
            return &forja_ui.fuentes[i];
        }
    }
    if (forja_ui.fuentes_n >= FORJA_UI_MAX_FUENTES) return &forja_ui.fuentes[0];
    ForjaUiFuente *f = &forja_ui.fuentes[forja_ui.fuentes_n++];
    f->tam = tam;
    f->peso = peso;
    f->h = (void *)CreateFontA(-(int)tam, 0, 0, 0, peso, FALSE, FALSE, FALSE, DEFAULT_CHARSET,
                               OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY,
                               DEFAULT_PITCH | FF_SWISS, "Segoe UI");
    f->alto = (int)tam + 2;
    if (forja_ui.dc && f->h) {
        HDC dc = (HDC)forja_ui.dc;
        HGDIOBJ viejo = SelectObject(dc, (HGDIOBJ)f->h);
        TEXTMETRICA tm;
        if (GetTextMetricsA(dc, &tm)) f->alto = (int)tm.tmHeight;
        SelectObject(dc, viejo);
    }
    return f;
}

static double forja_ui_texto_ancho_peso(const char *s, int64_t tam, int peso) {
    if (!forja_ui.dc || !s) return 0.0;
    HDC dc = (HDC)forja_ui.dc;
    ForjaUiFuente *f = forja_ui_fuente(tam, peso);
    HGDIOBJ viejo = SelectObject(dc, (HGDIOBJ)f->h);
    SIZE sz;
    if (!GetTextExtentPoint32A(dc, s, (int)strlen(s), &sz)) sz.cx = (LONG)(strlen(s) * 8);
    SelectObject(dc, viejo);
    return (double)sz.cx + 2.0;
}

static double forja_ui_texto_ancho(const char *s, int64_t tam) {
    return forja_ui_texto_ancho_peso(s, tam, FW_NORMAL);
}

static void forja_ui_texto_peso(double x, double y, double w, double h, const char *s,
                                ForjaUiColor c, int64_t tam, int alineacion, int peso) {
    if (!forja_ui.dc || !s) return;
    HDC dc = (HDC)forja_ui.dc;
    ForjaUiFuente *f = forja_ui_fuente(tam, peso);
    SelectObject(dc, (HGDIOBJ)f->h);
    int n = (int)strlen(s);
    SIZE sz;
    if (!GetTextExtentPoint32A(dc, s, n, &sz)) sz.cx = n * 8;
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, RGB(c.r, c.g, c.b));
    LONG xd;
    if (alineacion == 1) xd = (LONG)(x + (w - (double)sz.cx) / 2.0);
    else if (alineacion == 2) xd = (LONG)(x + w - (double)sz.cx);
    else xd = (LONG)(x + 1.0);
    LONG yd = (LONG)(y + (h - (double)f->alto) / 2.0);
    ExtTextOutA(dc, xd, yd, 0, NULL, s, (UINT)n, NULL);
    forja_ui.gdi_sucio = 1;
}

static void forja_ui_texto_en(double x, double y, double w, double h, const char *s,
                              ForjaUiColor c, int64_t tam, int alineacion) {
    forja_ui_texto_peso(x, y, w, h, s, c, tam, alineacion, FW_NORMAL);
}

static void forja_ui_presentar(void) {
    if (forja_ui.con_ventana && forja_ui.ventana && forja_ui.dc) {
        forja_ui_sync_dib();
        HDC pantalla = GetDC((HWND)forja_ui.ventana);
        BitBlt(pantalla, 0, 0, (int)forja_ui.ancho, (int)forja_ui.alto, (HDC)forja_ui.dc, 0, 0, SRCCOPY);
        ReleaseDC((HWND)forja_ui.ventana, pantalla);
    }
}
#else
static double forja_ui_texto_ancho_peso(const char *s, int64_t tam, int peso) {
    (void)tam; (void)peso;
    return s ? (double)strlen(s) * 8.0 : 0.0;
}
static double forja_ui_texto_ancho(const char *s, int64_t tam) {
    return forja_ui_texto_ancho_peso(s, tam, 400);
}
static void forja_ui_texto_peso(double x, double y, double w, double h, const char *s,
                                ForjaUiColor c, int64_t tam, int alineacion, int peso) {
    (void)x; (void)y; (void)w; (void)h; (void)s; (void)c; (void)tam; (void)alineacion; (void)peso;
}
static void forja_ui_texto_en(double x, double y, double w, double h, const char *s,
                              ForjaUiColor c, int64_t tam, int alineacion) {
    (void)x; (void)y; (void)w; (void)h; (void)s; (void)c; (void)tam; (void)alineacion;
}
static void forja_ui_presentar(void) {}
#endif

static void forja_ui_texto(double x, double y, const char *s, ForjaUiColor c, int64_t tam) {
    forja_ui_texto_en(x, y, 4000.0, (double)tam + 3.0, s, c, tam, 0);
}

/* ── ventana Win32 y eventos ───────────────────────────────────────────── */
#ifdef _WIN32
static int forja_ui_crear_dib(void);
static void forja_ui_redimensionar(int64_t nw, int64_t nh);

static LRESULT CALLBACK forja_ui_wndproc(HWND h, UINT m, WPARAM w, LPARAM l) {
    switch (m) {
        case WM_MOUSEMOVE:
            forja_ui.mx = (double)(short)LOWORD(l);
            forja_ui.my = (double)(short)HIWORD(l);
            return 0;
        case WM_LBUTTONDOWN:
            forja_ui.mx = (double)(short)LOWORD(l);
            forja_ui.my = (double)(short)HIWORD(l);
            forja_ui.pulsado = 1;
            forja_ui.recien_pulsado = 1;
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
            return DefWindowProcA(h, m, w, l);
    }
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
    forja_ui.con_ventana = 1;
    return 1;
}

static int forja_ui_crear_dib(void) {
    HDC pantalla = GetDC(NULL);
    if (!pantalla) return 0;
    BITMAPINFO bi;
    memset(&bi, 0, sizeof bi);
    bi.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    bi.bmiHeader.biWidth = (LONG)forja_ui.ancho;
    bi.bmiHeader.biHeight = -(LONG)forja_ui.alto; /* top-down */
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
    if (!forja_ui.dc) return;
    HDC dc = (HDC)forja_ui.dc;
    SelectObject(dc, (HGDIOBJ)forja_ui.bmp_previo);
    if (forja_ui.bmp) DeleteObject((HGDIOBJ)forja_ui.bmp);
    DeleteDC(dc);
    forja_ui.dc = NULL;
    forja_ui.bmp = NULL;
    forja_ui.datos = NULL;
    forja_ui_crear_dib();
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
#else
static int forja_ui_crear_ventana(const char *titulo) { (void)titulo; return 0; }
static int forja_ui_crear_dib(void) { return 1; }
static void forja_ui_bombear(void) {}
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
    forja_ui.estilos_n = 1;
    forja_ui_estilo_base(&forja_ui.estilos[0]);
    const char *hl = getenv("FORJA_UI_HEADLESS");
    forja_ui.headless = hl && hl[0] == '1' && hl[1] == '\0';
    const char *fl = getenv("FORJA_UI_FRAMES");
    forja_ui.frames_limite = fl && fl[0] ? atoll(fl) : 0;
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
    if (forja_ui.con_ventana && forja_ui.ventana) {
#ifdef _WIN32
        DestroyWindow((HWND)forja_ui.ventana);
#endif
        forja_ui.ventana = NULL;
    }
    forja_ui.activa = 0;
}

static void forja_ui_resolver_desplegable(void) {
    forja_ui.selector_pendiente_id = 0;
    if (!forja_ui.selector_abierto || !forja_ui.recien_pulsado) return;
    double alto_total = (double)forja_ui.selector_alto;
    double x = forja_ui.selector_x, y = forja_ui.selector_y;
    if (forja_ui.mx >= x && forja_ui.mx < x + forja_ui_ancho_region()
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
    forja_ui.id_siguiente = 0;
    forja_ui.teclas_n = 0;
    ForjaUiEstilo *e = forja_ui_estilo();
    forja_ui.lx = (double)e->padding;
    forja_ui.ly = (double)e->padding;
    forja_ui.borde_der = (double)forja_ui.ancho - (double)e->padding;
    forja_ui.en_fila = 0;
    forja_ui.fila_columnas = 0;
    forja_ui.fila_min = 0.0;
    forja_ui.pila_n = 0;
    forja_ui.tarjeta_contador = 0;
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

static void forja_ui_capturar(const char *ruta) {
    if (!ruta || !ruta[0] || !forja_ui.datos) return;
    FILE *f = fopen(ruta, "wb");
    if (!f) return;
    int64_t ancho = forja_ui.ancho, alto = forja_ui.alto;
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
    double w = forja_ui_ancho_region();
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
    forja_ui_presentar();
    double ahora = forja_ui_ahora_ms();
    forja_ui.ultimo_ms = ahora - forja_ui.inicio_ms;
    forja_ui.total_ms += forja_ui.ultimo_ms;
    forja_ui.frames++;
    forja_ui.recien_pulsado = 0;
    forja_ui.recien_soltado = 0;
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
    if (forja_ui.recien_pulsado) {
        if (hover) forja_ui.foco_widget = id;
        else if (forja_ui.foco_widget == id) forja_ui.foco_widget = 0;
    }
    ForjaUiCampo *c = forja_ui_campo_de(id, etiqueta);
    if (c) {
        if (forja_ui.foco_widget == id) {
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
        forja_ui_texto_en(x + (double)e->padding, y, ancho - 2.0 * (double)e->padding, h, c->texto, e->texto,
                          e->tam_texto, 0);
    } else {
        forja_ui_texto_en(x + (double)e->padding, y, ancho - 2.0 * (double)e->padding, h, valor ? valor : "",
                          e->texto, e->tam_texto, 0);
    }
    forja_ui_borde(x, y, ancho, h, e->radio, forja_ui.foco_widget == id ? e->acento : e->borde);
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
    if (forja_ui.recien_pulsado) {
        if (hover) forja_ui.foco_widget = id;
        else if (forja_ui.foco_widget == id) forja_ui.foco_widget = 0;
    }
    ForjaUiCampo *c = forja_ui_campo_de(id, etiqueta);
    char *out = c ? c->texto : (char *)(valor ? valor : "");
    if (c && forja_ui.foco_widget == id) {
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
    free(oculto);
    forja_ui_borde(x, y, ancho, h, e->radio, forja_ui.foco_widget == id ? e->acento : e->borde);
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
    if (forja_ui.recien_pulsado) {
        if (hover) forja_ui.foco_widget = id;
        else if (forja_ui.foco_widget == id) forja_ui.foco_widget = 0;
    }
    ForjaUiCampo *c = forja_ui_campo_de(id, etiqueta);
    if (c && forja_ui.foco_widget == id) {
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
    forja_ui_borde(x, y, ancho, h, e->radio, forja_ui.foco_widget == id ? e->acento : e->borde);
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

void forja_ui_panel(void) {
    ForjaUiEstilo *e = forja_ui_estilo();
    double x = forja_ui.lx;
    double y = forja_ui.ly;
    double ancho = forja_ui_ancho_region();
    double alto = 200.0;
    forja_ui_redondo(x, y, ancho, alto, e->radio + 2, e->panel);
    forja_ui_borde(x, y, ancho, alto, e->radio + 2, e->borde);
    if (forja_ui.pila_n < FORJA_UI_MAX_PILAS) {
        forja_ui.pila_x[forja_ui.pila_n] = x;
        forja_ui.pila_y[forja_ui.pila_n] = y;
        forja_ui.pila_h[forja_ui.pila_n] = alto;
        forja_ui.pila_der[forja_ui.pila_n] = forja_ui.borde_der;
        forja_ui.pila_cols[forja_ui.pila_n] = (int)forja_ui.fila_columnas;
        forja_ui.pila_min[forja_ui.pila_n] = forja_ui.fila_min;
        forja_ui.pila_n++;
    }
    forja_ui.lx = x + (double)e->padding;
    forja_ui.borde_der = x + ancho - (double)e->padding;
    forja_ui.ly = y + (double)e->padding;
    forja_ui.en_fila = 0;
    forja_ui.fila_columnas = 0;
    forja_ui.fila_min = 0.0;
}

void forja_ui_fin_panel(void) {
    ForjaUiEstilo *e = forja_ui_estilo();
    if (forja_ui.pila_n > 0) {
        forja_ui.pila_n--;
        forja_ui.lx = forja_ui.pila_x[forja_ui.pila_n];
        forja_ui.ly = forja_ui.pila_y[forja_ui.pila_n] + forja_ui.pila_h[forja_ui.pila_n] + (double)e->espacio;
        forja_ui.borde_der = forja_ui.pila_der[forja_ui.pila_n];
        forja_ui.fila_columnas = forja_ui.pila_cols[forja_ui.pila_n];
        forja_ui.fila_min = forja_ui.pila_min[forja_ui.pila_n];
    }
}

static void forja_ui_abrir_fila(int64_t cols, double min) {
    if (forja_ui.pila_n < FORJA_UI_MAX_PILAS) {
        forja_ui.pila_x[forja_ui.pila_n] = forja_ui.lx;
        forja_ui.pila_y[forja_ui.pila_n] = forja_ui.ly;
        forja_ui.pila_h[forja_ui.pila_n] = 0;
        forja_ui.pila_der[forja_ui.pila_n] = forja_ui.borde_der;
        forja_ui.pila_cols[forja_ui.pila_n] = (int)forja_ui.fila_columnas;
        forja_ui.pila_min[forja_ui.pila_n] = forja_ui.fila_min;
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
    double x = forja_ui.lx, y = forja_ui.ly;
    double ancho = forja_ui_ancho_region();
    int idx = forja_ui.tarjeta_contador++;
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
    if (forja_ui.pila_n < FORJA_UI_MAX_PILAS) {
        forja_ui.pila_x[forja_ui.pila_n] = x;
        forja_ui.pila_y[forja_ui.pila_n] = y;
        forja_ui.pila_h[forja_ui.pila_n] = h;
        forja_ui.pila_der[forja_ui.pila_n] = forja_ui.borde_der;
        forja_ui.pila_cols[forja_ui.pila_n] = (int)forja_ui.fila_columnas;
        forja_ui.pila_min[forja_ui.pila_n] = forja_ui.fila_min;
        forja_ui.pila_n++;
    }
    forja_ui.lx = x + (double)e->padding;
    forja_ui.borde_der = x + ancho - (double)e->padding;
    forja_ui.ly = y + (double)e->padding + cabecera;
    forja_ui.en_fila = 0;
    forja_ui.fila_columnas = 0;
    forja_ui.fila_min = 0.0;
}

void forja_ui_fin_tarjeta(void) {
    ForjaUiEstilo *e = forja_ui_estilo();
    if (forja_ui.pila_n <= 0) return;
    double fin = forja_ui.ly + (double)e->padding;
    int idx = forja_ui.tarjeta_contador - 1;
    if (idx >= 0 && idx < FORJA_UI_MAX_PILAS) {
        if (idx >= forja_ui.tarjetas_n) forja_ui.tarjetas_n = idx + 1;
        forja_ui.tarjetas_h[idx] = fin - forja_ui.pila_y[forja_ui.pila_n - 1];
    }
    forja_ui_fin_panel();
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
