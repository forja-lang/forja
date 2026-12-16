/* ── UI inmediata nativa (`std/ui`) ────────────────────────────────────── *
 *
 * Modelo inmediato estilo egui: cada cuadro el programa describe los widgets
 * en orden y el runtime los dibuja con el estado del cuadro anterior (hover,
 * foco, arrastre). Sin árbol retenido, sin widgets-árbol: el widget es una
 * llamada.
 *
 * Dibujo: GDI sobre un DIB de 32 bits (doble buffer). En Windows hay ventana
 * (Win32) o modo headless (`FORJA_UI_HEADLESS=1`, sin ventana, para tests y
 * benchmarks sin display). En otras plataformas sólo headless: la lógica y el
 * cronómetro corren, el dibujo no.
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
    void *ventana;   /* HWND */
    void *fuente;    /* HFONT */
    int64_t fuente_tam;
    /* puntero y teclado */
    double mx, my;
    int pulsado;
    int recien_pulsado;
    int recien_soltado;
    int teclas[FORJA_UI_MAX_TECLAS];
    int teclas_n;
    /* layout */
    double lx, ly, lancho;
    double fila_x, fila_y, fila_alto;
    int en_fila;
    double pila_x[FORJA_UI_MAX_PILAS], pila_y[FORJA_UI_MAX_PILAS];
    double pila_h[FORJA_UI_MAX_PILAS];
    int pila_n;
    int64_t id_siguiente;
    int64_t activo_widget;
    int64_t foco_widget;
    int64_t arrastre_widget;
    ForjaUiCampo campos[FORJA_UI_MAX_CAMPOS];
    int campos_n;
    /* desplegable (`_ui_selector`): se dibuja al final del cuadro, encima del
       resto, y el clic se resuelve en el cuadro siguiente. */
    int64_t selector_abierto;      /* id abierto (0 = ninguno) */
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
    e->fondo = (ForjaUiColor){18, 18, 22};
    e->panel = (ForjaUiColor){30, 32, 38};
    e->texto = (ForjaUiColor){236, 238, 242};
    e->texto_suave = (ForjaUiColor){150, 156, 168};
    e->acento = (ForjaUiColor){86, 130, 240};
    e->acento_hover = (ForjaUiColor){110, 150, 250};
    e->acento_activo = (ForjaUiColor){60, 100, 210};
    e->borde = (ForjaUiColor){58, 62, 72};
    e->campo = (ForjaUiColor){24, 26, 31};
    e->radio = 8;
    e->padding = 10;
    e->espacio = 8;
    e->tam_texto = 15;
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

/* ── dibujo (GDI sobre DIB) ─────────────────────────────────────────────── */
#ifdef _WIN32
static COLORREF forja_ui_rgb(ForjaUiColor c) { return RGB(c.r, c.g, c.b); }

static void forja_ui_llenar(double x, double y, double w, double h, ForjaUiColor c) {
    if (!forja_ui.dc || w <= 0 || h <= 0) return;
    HDC dc = (HDC)forja_ui.dc;
    RECT r;
    r.left = (LONG)x;
    r.top = (LONG)y;
    r.right = (LONG)(x + w);
    r.bottom = (LONG)(y + h);
    HBRUSH b = CreateSolidBrush(forja_ui_rgb(c));
    FillRect(dc, &r, b);
    DeleteObject(b);
}

static void forja_ui_redondo(double x, double y, double w, double h, int64_t radio, ForjaUiColor c) {
    if (!forja_ui.dc || w <= 0 || h <= 0) return;
    HDC dc = (HDC)forja_ui.dc;
    HBRUSH b = CreateSolidBrush(forja_ui_rgb(c));
    HGDIOBJ brush_viejo = SelectObject(dc, b);
    HGDIOBJ pen_viejo = SelectObject(dc, GetStockObject(NULL_PEN));
    RoundRect(dc, (int)x, (int)y, (int)(x + w), (int)(y + h), (int)(radio * 2), (int)(radio * 2));
    SelectObject(dc, pen_viejo);
    SelectObject(dc, brush_viejo);
    DeleteObject(b);
}

static void forja_ui_borde(double x, double y, double w, double h, int64_t radio, ForjaUiColor c) {
    if (!forja_ui.dc || w <= 0 || h <= 0) return;
    HDC dc = (HDC)forja_ui.dc;
    /* Marco de 1 px: se dibuja como contorno con pluma (el pincel no pinta). */
    HPEN p = CreatePen(PS_SOLID, 1, forja_ui_rgb(c));
    HGDIOBJ pen_vieja = SelectObject(dc, p);
    HGDIOBJ brush_viejo = SelectObject(dc, GetStockObject(NULL_BRUSH));
    RoundRect(dc, (int)x, (int)y, (int)(x + w), (int)(y + h), (int)(radio * 2), (int)(radio * 2));
    SelectObject(dc, brush_viejo);
    SelectObject(dc, pen_vieja);
    DeleteObject(p);
}

static int64_t forja_ui_texto_ancho(const char *s) {
    if (!forja_ui.dc || !s) return 0;
    SIZE sz;
    if (!GetTextExtentPoint32A((HDC)forja_ui.dc, s, (int)strlen(s), &sz)) return (int64_t)strlen(s) * 8;
    return sz.cx;
}

static void forja_ui_texto(double x, double y, const char *s, ForjaUiColor c, int64_t tam) {
    if (!forja_ui.dc || !s) return;
    HDC dc = (HDC)forja_ui.dc;
    if (forja_ui.fuente_tam != tam) {
        if (forja_ui.fuente) DeleteObject((HGDIOBJ)forja_ui.fuente);
        forja_ui.fuente = (void *)CreateFontA((int)tam, 0, 0, 0, FW_NORMAL, FALSE, FALSE, FALSE,
                                              DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS,
                                              CLEARTYPE_QUALITY, DEFAULT_PITCH | FF_SWISS, "Segoe UI");
        forja_ui.fuente_tam = tam;
    }
    HGDIOBJ viejo = SelectObject(dc, (HGDIOBJ)forja_ui.fuente);
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, forja_ui_rgb(c));
    TextOutA(dc, (int)x, (int)y, s, (int)strlen(s));
    SelectObject(dc, viejo);
}

static void forja_ui_presentar(void) {
    if (forja_ui.con_ventana && forja_ui.ventana && forja_ui.dc) {
        HDC pantalla = GetDC((HWND)forja_ui.ventana);
        BitBlt(pantalla, 0, 0, (int)forja_ui.ancho, (int)forja_ui.alto, (HDC)forja_ui.dc, 0, 0, SRCCOPY);
        ReleaseDC((HWND)forja_ui.ventana, pantalla);
    }
}
#else
static ForjaUiColor *forja_ui_ranura(int64_t ranura);
static void forja_ui_llenar(double x, double y, double w, double h, ForjaUiColor c) {
    (void)x; (void)y; (void)w; (void)h; (void)c;
}
static void forja_ui_redondo(double x, double y, double w, double h, int64_t radio, ForjaUiColor c) {
    (void)x; (void)y; (void)w; (void)h; (void)radio; (void)c;
}
static void forja_ui_borde(double x, double y, double w, double h, int64_t radio, ForjaUiColor c) {
    (void)x; (void)y; (void)w; (void)h; (void)radio; (void)c;
}
static int64_t forja_ui_texto_ancho(const char *s) { return s ? (int64_t)strlen(s) * 8 : 0; }
static void forja_ui_texto(double x, double y, const char *s, ForjaUiColor c, int64_t tam) {
    (void)x; (void)y; (void)s; (void)c; (void)tam;
}
static void forja_ui_presentar(void) {}
#endif

/* ── ventana Win32 y eventos ───────────────────────────────────────────── */
#ifdef _WIN32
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

/* ── estado del layout y estilo ─────────────────────────────────────────── */
static double forja_ui_ancho_util(void) {
    ForjaUiEstilo *e = forja_ui_estilo();
    /* Ancho desde el cursor actual hasta el margen derecho: adentro de un panel
     * el cursor ya está corrido por el padding del panel. */
    double util = forja_ui.lancho - forja_ui.lx - (double)e->padding;
    return util > 0 ? util : 0;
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

static double forja_ui_siguiente_x(double ancho) {
    ForjaUiEstilo *e = forja_ui_estilo();
    double x = forja_ui.en_fila ? forja_ui.fila_x : forja_ui.lx;
    if (forja_ui.en_fila) forja_ui.fila_x += ancho + (double)e->espacio;
    return x;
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
        /* En headless alcanza con tener el DIB (Windows) o nada (POSIX). */
        forja_ui_crear_dib();
        return 1;
    }
    if (!forja_ui_crear_dib()) { forja_ui.activa = 0; return 0; }
    if (!forja_ui_crear_ventana(titulo)) {
        /* Sin ventana posible (o sin display): sólo headless limpio. */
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

/* Click en el desplegable abierto: se resuelve al empezar el cuadro y el
 * selector devuelve el índice nuevo cuando le toque dibujarse. */
static void forja_ui_resolver_desplegable(void) {
    forja_ui.selector_pendiente_id = 0;
    if (!forja_ui.selector_abierto || !forja_ui.recien_pulsado) return;
    double alto_total = (double)forja_ui.selector_alto;
    double x = forja_ui.selector_x, y = forja_ui.selector_y;
    if (forja_ui.mx >= x && forja_ui.mx < x + forja_ui.lancho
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
    forja_ui.lx = (double)forja_ui_estilo()->padding;
    forja_ui.ly = (double)forja_ui_estilo()->padding;
    forja_ui.lancho = (double)forja_ui.ancho;
    forja_ui.en_fila = 0;
    forja_ui.pila_n = 0;
    forja_ui.tarjeta_contador = 0;
    /* fondo */
    forja_ui_llenar(0, 0, (double)forja_ui.ancho, (double)forja_ui.alto, forja_ui_estilo()->fondo);
    /* Los click ya se consumieron en el cuadro anterior: se limpian después de
       fijar el inicio, no antes. */
}

/* Vuelca el DIB a un BMP (32 bits, top-down) cuando se pide
 * `FORJA_UI_CAPTURA=<ruta>`: sirve para ver el formulario sin ventana (CI,
 * headless) y para la captura del README. */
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
    int32_t h = -(int32_t)alto; /* top-down */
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

static const char *forja_ui_texto_celda(void *arreglo, int64_t k);
static double forja_ui_numero_celda(void *arreglo, int64_t k);

/* Popup del desplegable: se pinta al final del cuadro para quedar encima. */
static void forja_ui_dibujar_desplegable(void) {
    if (!forja_ui.selector_abierto || !forja_ui.selector_opciones) return;
    ForjaUiEstilo *e = forja_ui_estilo();
    double x = forja_ui.selector_x, y = forja_ui.selector_y;
    int64_t ih = forja_ui.selector_item_h;
    double alto = (double)(ih * forja_ui.selector_n) + 2.0 * 4.0;
    forja_ui_redondo(x, y, forja_ui_ancho_util(), alto, e->radio, e->campo);
    forja_ui_borde(x, y, forja_ui_ancho_util(), alto, e->radio, e->acento);
    for (int64_t k = 0; k < forja_ui.selector_n; k++) {
        double iy = y + 4.0 + (double)(k * ih);
        int hover = forja_ui_hover(x, iy, forja_ui_ancho_util(), (double)ih);
        if (hover) forja_ui_redondo(x + 2.0, iy, forja_ui_ancho_util() - 4.0, (double)ih - 2.0, e->radio / 2, e->acento_hover);
        forja_ui_texto(x + (double)e->padding, iy + 2.0, forja_ui_texto_celda(forja_ui.selector_opciones, k),
                       e->texto, e->tam_texto);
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
    double w = forja_ui.en_fila ? (double)forja_ui_texto_ancho(t) : 0.0;
    double x = forja_ui_siguiente_x(w);
    forja_ui_texto(x, forja_ui.ly, t, e->texto, e->tam_texto);
    forja_ui_avanzar((double)e->tam_texto);
}

void forja_ui_titulo(const char *texto) {
    ForjaUiEstilo *e = forja_ui_estilo();
    const char *t = texto ? texto : "";
    double w = forja_ui.en_fila ? (double)forja_ui_texto_ancho(t) : 0.0;
    double x = forja_ui_siguiente_x(w);
    int64_t tam = e->tam_texto + 8;
    forja_ui_texto(x, forja_ui.ly, t, e->texto, tam);
    forja_ui_avanzar((double)tam);
}

int64_t forja_ui_boton(const char *texto) {
    ForjaUiEstilo *e = forja_ui_estilo();
    int64_t id = forja_ui_nuevo_id();
    const char *t = texto ? texto : "";
    double w = (double)forja_ui_texto_ancho(t) + 2.0 * (double)e->padding + 12.0;
    if (w < 80.0) w = 80.0;
    double h = forja_ui_alto_rect();
    double x = forja_ui_siguiente_x(w);
    double y = forja_ui.ly;
    int hover = forja_ui_hover(x, y, w, h);
    int apretado = hover && forja_ui.pulsado;
    int click = 0;
    if (forja_ui.recien_pulsado && hover) forja_ui.activo_widget = id;
    if (forja_ui.recien_soltado && forja_ui.activo_widget == id) {
        if (hover) click = 1;
        forja_ui.activo_widget = 0;
    }
    ForjaUiColor fondo = apretado ? e->acento_activo : (hover ? e->acento_hover : e->acento);
    forja_ui_redondo(x, y, w, h, e->radio, fondo);
    forja_ui_texto(x + (double)e->padding + 6.0, y + (double)e->padding - 1.0, t, e->texto, e->tam_texto);
    forja_ui_avanzar(h);
    return click;
}

int64_t forja_ui_casilla(const char *texto, int64_t valor) {
    ForjaUiEstilo *e = forja_ui_estilo();
    int64_t id = forja_ui_nuevo_id();
    double lado = (double)e->tam_texto + 4.0;
    double w = lado + 8.0 + (double)forja_ui_texto_ancho(texto ? texto : "");
    double h = lado;
    double x = forja_ui_siguiente_x(w);
    double y = forja_ui.ly;
    int hover = forja_ui_hover(x, y, w, h);
    int click = 0;
    if (forja_ui.recien_pulsado && hover) forja_ui.activo_widget = id;
    if (forja_ui.recien_soltado && forja_ui.activo_widget == id) {
        if (hover) click = 1;
        forja_ui.activo_widget = 0;
    }
    int64_t nv = click ? !valor : valor;
    forja_ui_redondo(x, y, lado, lado, e->radio / 2, nv ? e->acento : e->campo);
    if (nv) {
        forja_ui_texto(x + lado / 4.0, y + 1.0, "x", e->texto, e->tam_texto);
    }
    forja_ui_borde(x, y, lado, lado, e->radio / 2, e->borde);
    forja_ui_texto(x + lado + 8.0, y - 1.0, texto ? texto : "", e->texto, e->tam_texto);
    forja_ui_avanzar(h);
    return nv;
}

double forja_ui_deslizador(const char *etiqueta, double valor, double minimo, double maximo) {
    ForjaUiEstilo *e = forja_ui_estilo();
    int64_t id = forja_ui_nuevo_id();
    double x = forja_ui.en_fila ? forja_ui.fila_x : forja_ui.lx;
    double ancho = forja_ui_ancho_util();
    if (etiqueta && etiqueta[0]) {
        forja_ui_texto(x, forja_ui.ly, etiqueta, e->texto_suave, e->tam_texto);
        forja_ui.ly += (double)e->tam_texto + 4.0;
    }
    double h = (double)e->tam_texto + 6.0;
    double y = forja_ui.ly;
    double pista = 6.0;
    forja_ui_redondo(x, y + h / 2.0 - pista / 2.0, ancho, pista, pista / 2, e->campo);
    double rango = maximo - minimo;
    double norm = rango > 0 ? (valor - minimo) / rango : 0.0;
    if (norm < 0) norm = 0;
    if (norm > 1) norm = 1;
    double ancho_lleno = ancho * norm;
    if (ancho_lleno > 0) {
        forja_ui_redondo(x, y + h / 2.0 - pista / 2.0, ancho_lleno, pista, pista / 2, e->acento);
    }
    double lado = (double)e->tam_texto;
    if (forja_ui.recien_pulsado && forja_ui_hover(x, y, ancho, h)) forja_ui.arrastre_widget = id;
    if (forja_ui.recien_soltado) forja_ui.arrastre_widget = 0;
    if (forja_ui.arrastre_widget == id && forja_ui.pulsado && ancho > 0) {
        double t = (forja_ui.mx - x) / ancho;
        if (t < 0) t = 0;
        if (t > 1) t = 1;
        valor = minimo + t * rango;
    }
    double bx = x + ancho * norm - lado / 2.0;
    forja_ui_redondo(bx, y, lado, lado, lado / 2, e->acento_hover);
    forja_ui.ly += h + (double)e->espacio;
    if (forja_ui.en_fila) forja_ui.fila_x += ancho;
    (void)valor;
    return valor;
}

const char *forja_ui_campo(const char *etiqueta, const char *valor) {
    ForjaUiEstilo *e = forja_ui_estilo();
    int64_t id = forja_ui_nuevo_id();
    double x = forja_ui.en_fila ? forja_ui.fila_x : forja_ui.lx;
    double ancho = forja_ui_ancho_util();
    double h = forja_ui_alto_rect();
    if (etiqueta && etiqueta[0]) {
        forja_ui_texto(x, forja_ui.ly, etiqueta, e->texto_suave, e->tam_texto);
        forja_ui.ly += (double)e->tam_texto + 2.0;
    }
    double y = forja_ui.ly;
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
        if ((!c->texto[0] || strcmp(c->texto, "\x01") == 0) && valor) {
            /* Primer cuadro: semilla del valor que trae el programa. */
            snprintf(c->texto, sizeof c->texto, "%s", valor);
        }
        forja_ui_texto(x + (double)e->padding, y + (double)e->padding - 1.0, c->texto, e->texto, e->tam_texto);
    } else {
        forja_ui_texto(x + (double)e->padding, y + (double)e->padding - 1.0, valor ? valor : "", e->texto, e->tam_texto);
    }
    forja_ui_borde(x, y, ancho, h, e->radio, forja_ui.foco_widget == id ? e->acento : e->borde);
    forja_ui.ly += h + (double)e->espacio;
    if (forja_ui.en_fila) forja_ui.fila_x += ancho;
    return c ? forja_dup(c->texto) : forja_dup(valor ? valor : "");
}

void forja_ui_progreso(double valor) {
    ForjaUiEstilo *e = forja_ui_estilo();
    double x = forja_ui_siguiente_x(forja_ui_ancho_util());
    double y = forja_ui.ly;
    double ancho = forja_ui_ancho_util();
    double h = (double)e->tam_texto;
    if (valor < 0) valor = 0;
    if (valor > 1) valor = 1;
    forja_ui_redondo(x, y, ancho, h, h / 2, e->campo);
    if (valor > 0) forja_ui_redondo(x, y, ancho * valor, h, h / 2, e->acento);
    forja_ui_avanzar(h);
}

void forja_ui_separador(void) {
    ForjaUiEstilo *e = forja_ui_estilo();
    double x = forja_ui.en_fila ? forja_ui.fila_x : forja_ui.lx;
    double y = forja_ui.ly;
    forja_ui_llenar(x, y, forja_ui_ancho_util(), 1, e->borde);
    forja_ui_avanzar(1);
}

void forja_ui_panel(void) {
    ForjaUiEstilo *e = forja_ui_estilo();
    double x = forja_ui.lx;
    double y = forja_ui.ly;
    double ancho = forja_ui_ancho_util();
    double alto = (forja_ui.alto > 0) ? (double)forja_ui.alto - y - (double)e->padding : 100.0;
    if (alto > 200) alto = 200; /* panel de alto fijo por ahora */
    forja_ui_redondo(x, y, ancho, alto, e->radio, e->panel);
    forja_ui_borde(x, y, ancho, alto, e->radio, e->borde);
    if (forja_ui.pila_n < FORJA_UI_MAX_PILAS) {
        forja_ui.pila_x[forja_ui.pila_n] = forja_ui.lx;
        forja_ui.pila_y[forja_ui.pila_n] = forja_ui.ly;
        forja_ui.pila_h[forja_ui.pila_n] = 200.0;
        forja_ui.pila_n++;
    }
    forja_ui.lx = x + (double)e->padding;
    forja_ui.ly = y + (double)e->padding;
    forja_ui.en_fila = 0;
}

void forja_ui_fin_panel(void) {
    ForjaUiEstilo *e = forja_ui_estilo();
    if (forja_ui.pila_n > 0) {
        forja_ui.pila_n--;
        forja_ui.lx = forja_ui.pila_x[forja_ui.pila_n];
        forja_ui.ly = forja_ui.pila_y[forja_ui.pila_n] + forja_ui.pila_h[forja_ui.pila_n] + (double)e->espacio;
    }
}

void forja_ui_fila(void) {
    ForjaUiEstilo *e = forja_ui_estilo();
    if (forja_ui.pila_n < FORJA_UI_MAX_PILAS) {
        forja_ui.pila_x[forja_ui.pila_n] = forja_ui.lx;
        forja_ui.pila_y[forja_ui.pila_n] = forja_ui.ly;
        forja_ui.pila_n++;
    }
    forja_ui.en_fila++;
    forja_ui.fila_x = forja_ui.lx;
    forja_ui.fila_y = forja_ui.ly;
    forja_ui.fila_alto = 0;
    (void)e;
}

void forja_ui_fin_fila(void) {
    ForjaUiEstilo *e = forja_ui_estilo();
    if (forja_ui.en_fila > 0) forja_ui.en_fila--;
    if (forja_ui.en_fila == 0) {
        forja_ui.ly = forja_ui.fila_y + forja_ui.fila_alto + (double)e->espacio;
    }
    if (forja_ui.pila_n > 0) forja_ui.pila_n--;
}

/* ── widgets de entrada y de datos ─────────────────────────────────────── */
/* Lectura de celdas de un arreglo Forja (los primitivos reciben `ptr` al
 * `ForjaArreglo`): texto si la casilla es texto; número si es escalar/decimal. */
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

void forja_ui_subtitulo(const char *texto) {
    ForjaUiEstilo *e = forja_ui_estilo();
    const char *t = texto ? texto : "";
    double w = forja_ui.en_fila ? (double)forja_ui_texto_ancho(t) : 0.0;
    double x = forja_ui_siguiente_x(w);
    forja_ui_texto(x, forja_ui.ly, t, e->texto_suave, e->tam_texto);
    forja_ui_avanzar((double)e->tam_texto);
}

void forja_ui_espacio(double px) {
    if (px < 0) px = 0;
    if (forja_ui.en_fila) {
        forja_ui.fila_x += px;
    } else {
        forja_ui.ly += px;
    }
}

/* Interruptor (toggle): píldora con perilla. */
int64_t forja_ui_interruptor(const char *texto, int64_t valor) {
    ForjaUiEstilo *e = forja_ui_estilo();
    int64_t id = forja_ui_nuevo_id();
    double w = 42.0, h = 22.0;
    double ancho_txt = (double)forja_ui_texto_ancho(texto ? texto : "");
    double total = w + (texto && texto[0] ? 8.0 + ancho_txt : 0.0);
    double x = forja_ui_siguiente_x(total);
    double y = forja_ui.ly;
    int hover = forja_ui_hover(x, y, total, h);
    int click = 0;
    if (forja_ui.recien_pulsado && hover) forja_ui.activo_widget = id;
    if (forja_ui.recien_soltado && forja_ui.activo_widget == id) {
        if (hover) click = 1;
        forja_ui.activo_widget = 0;
    }
    int64_t nv = click ? !valor : valor;
    forja_ui_redondo(x, y + 1.0, w, h - 2.0, (h - 2.0) / 2.0, nv ? e->acento : e->campo);
    forja_ui_borde(x, y + 1.0, w, h - 2.0, (h - 2.0) / 2.0, nv ? e->acento : e->borde);
    double lado = h - 6.0;
    double bx = nv ? x + w - lado - 3.0 : x + 3.0;
    forja_ui_redondo(bx, y + 3.0, lado, lado, lado / 2.0, e->texto);
    if (texto && texto[0]) forja_ui_texto(x + w + 8.0, y + 2.0, texto, e->texto, e->tam_texto);
    forja_ui_avanzar(h);
    return nv;
}

/* Botón de opción (radio). Devuelve verdadero si se hizo clic: el llamador
 * decide (el grupo lo dibuja `std/ui.grupo_radio`). */
int64_t forja_ui_radio(const char *texto, int64_t seleccionado) {
    ForjaUiEstilo *e = forja_ui_estilo();
    int64_t id = forja_ui_nuevo_id();
    const char *t = texto ? texto : "";
    double lado = (double)e->tam_texto + 6.0;
    double w = lado + 8.0 + (double)forja_ui_texto_ancho(t);
    double x = forja_ui_siguiente_x(w);
    double y = forja_ui.ly;
    int hover = forja_ui_hover(x, y, w, lado);
    int click = 0;
    if (forja_ui.recien_pulsado && hover) forja_ui.activo_widget = id;
    if (forja_ui.recien_soltado && forja_ui.activo_widget == id) {
        if (hover) click = 1;
        forja_ui.activo_widget = 0;
    }
    forja_ui_redondo(x, y, lado, lado, lado / 2.0, e->campo);
    forja_ui_borde(x, y, lado, lado, lado / 2.0, seleccionado ? e->acento : e->borde);
    if (seleccionado) {
        double r = lado / 2.0;
        forja_ui_redondo(x + r / 2.0, y + r / 2.0, r, r, r / 2.0, e->acento);
    }
    forja_ui_texto(x + lado + 8.0, y - 1.0, t, e->texto, e->tam_texto);
    forja_ui_avanzar(lado);
    return click;
}

/* Desplegable (combobox): la lista se dibuja al final del cuadro encima del
 * resto y el clic se resuelve en el cuadro siguiente. */
int64_t forja_ui_selector(const char *etiqueta, void *opciones, int64_t indice) {
    ForjaUiEstilo *e = forja_ui_estilo();
    int64_t id = forja_ui_nuevo_id();
    double x = forja_ui.en_fila ? forja_ui.fila_x : forja_ui.lx;
    double ancho = forja_ui_ancho_util();
    double h = forja_ui_alto_rect();
    if (etiqueta && etiqueta[0]) {
        forja_ui_texto(x, forja_ui.ly, etiqueta, e->texto_suave, e->tam_texto);
        forja_ui.ly += (double)e->tam_texto + 2.0;
    }
    double y = forja_ui.ly;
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
    forja_ui_texto(x + (double)e->padding, y + (double)e->padding - 1.0, forja_ui_texto_celda(opciones, indice),
                   e->texto, e->tam_texto);
    forja_ui_texto(x + ancho - (double)e->padding - 10.0, y + (double)e->padding - 1.0, "v",
                   e->texto_suave, e->tam_texto);
    forja_ui.ly += h + (double)e->espacio;
    if (forja_ui.en_fila) forja_ui.fila_x += ancho;
    return indice;
}

/* Entrada numérica con botones - y +. Devuelve el valor nuevo. */
double forja_ui_entrada_numero(const char *etiqueta, double valor, double paso, double minimo, double maximo) {
    ForjaUiEstilo *e = forja_ui_estilo();
    int64_t id = forja_ui_nuevo_id();
    double x = forja_ui.en_fila ? forja_ui.fila_x : forja_ui.lx;
    double h = forja_ui_alto_rect();
    if (etiqueta && etiqueta[0]) {
        forja_ui_texto(x, forja_ui.ly, etiqueta, e->texto_suave, e->tam_texto);
        forja_ui.ly += (double)e->tam_texto + 2.0;
    }
    double y = forja_ui.ly;
    double btn = h;
    int clic_menos = 0, clic_mas = 0;
    if (forja_ui.recien_pulsado && forja_ui_hover(x, y, btn, btn)) forja_ui.activo_widget = id;
    if (forja_ui.recien_soltado && forja_ui.activo_widget == id) {
        if (forja_ui_hover(x, y, btn, btn)) clic_menos = 1;
        forja_ui.activo_widget = 0;
    }
    if (forja_ui.recien_pulsado && forja_ui_hover(x + 2 * btn, y, btn, btn)) forja_ui.activo_widget = -id;
    if (forja_ui.recien_soltado && forja_ui.activo_widget == -id) {
        if (forja_ui_hover(x + 2 * btn, y, btn, btn)) clic_mas = 1;
        forja_ui.activo_widget = 0;
    }
    if (clic_menos) valor -= paso;
    if (clic_mas) valor += paso;
    if (maximo > minimo) {
        if (valor < minimo) valor = minimo;
        if (valor > maximo) valor = maximo;
    }
    forja_ui_redondo(x, y, btn, h, e->radio, e->acento_hover);
    forja_ui_texto(x + btn / 2.0 - 4.0, y + (double)e->padding - 1.0, "-", e->texto, e->tam_texto);
    forja_ui_redondo(x + btn, y, btn, h, 0, e->campo);
    char num[64];
    snprintf(num, sizeof num, "%g", valor);
    double ancho_num = (double)forja_ui_texto_ancho(num);
    forja_ui_texto(x + btn + (btn - ancho_num) / 2.0, y + (double)e->padding - 1.0, num, e->texto, e->tam_texto);
    forja_ui_redondo(x + 2 * btn, y, btn, h, e->radio, e->acento_hover);
    forja_ui_texto(x + 2 * btn + btn / 2.0 - 4.0, y + (double)e->padding - 1.0, "+", e->texto, e->tam_texto);
    forja_ui.ly += h + (double)e->espacio;
    if (forja_ui.en_fila) forja_ui.fila_x += 3 * btn;
    return valor;
}

/* Campo de texto con caracteres enmascarados (`*`): mismo estado que `campo`. */
const char *forja_ui_password(const char *etiqueta, const char *valor) {
    ForjaUiEstilo *e = forja_ui_estilo();
    int64_t id = forja_ui_nuevo_id();
    double x = forja_ui.en_fila ? forja_ui.fila_x : forja_ui.lx;
    double ancho = forja_ui_ancho_util();
    double h = forja_ui_alto_rect();
    if (etiqueta && etiqueta[0]) {
        forja_ui_texto(x, forja_ui.ly, etiqueta, e->texto_suave, e->tam_texto);
        forja_ui.ly += (double)e->tam_texto + 2.0;
    }
    double y = forja_ui.ly;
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
    forja_ui_texto(x + (double)e->padding, y + (double)e->padding - 1.0, oculto, e->texto, e->tam_texto);
    free(oculto);
    forja_ui_borde(x, y, ancho, h, e->radio, forja_ui.foco_widget == id ? e->acento : e->borde);
    forja_ui.ly += h + (double)e->espacio;
    if (forja_ui.en_fila) forja_ui.fila_x += ancho;
    return c ? forja_dup(c->texto) : forja_dup(valor ? valor : "");
}

/* Área de texto multilínea (4 líneas): Enter agrega un salto de línea. */
const char *forja_ui_area_texto(const char *etiqueta, const char *valor) {
    ForjaUiEstilo *e = forja_ui_estilo();
    int64_t id = forja_ui_nuevo_id();
    double x = forja_ui.en_fila ? forja_ui.fila_x : forja_ui.lx;
    double ancho = forja_ui_ancho_util();
    double h = forja_ui_alto_rect() * 4.0;
    if (etiqueta && etiqueta[0]) {
        forja_ui_texto(x, forja_ui.ly, etiqueta, e->texto_suave, e->tam_texto);
        forja_ui.ly += (double)e->tam_texto + 2.0;
    }
    double y = forja_ui.ly;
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
    double ly = y + (double)e->padding;
    char linea[FORJA_UI_MAX_TEXTO];
    const char *p = txt;
    while (*p != '\0') {
        const char *nl = strchr(p, '\n');
        size_t l = nl ? (size_t)(nl - p) : strlen(p);
        if (l >= sizeof linea) l = sizeof linea - 1;
        memcpy(linea, p, l);
        linea[l] = '\0';
        forja_ui_texto(x + (double)e->padding, ly, linea, e->texto, e->tam_texto);
        ly += (double)e->tam_texto + 3.0;
        if (!nl) break;
        p = nl + 1;
    }
    forja_ui_borde(x, y, ancho, h, e->radio, forja_ui.foco_widget == id ? e->acento : e->borde);
    forja_ui.ly += h + (double)e->espacio;
    if (forja_ui.en_fila) forja_ui.fila_x += ancho;
    return forja_dup(txt);
}

/* Colores de estado (insignia y alerta). */
static ForjaUiColor forja_ui_color_estado(int64_t tipo) {
    ForjaUiEstilo *e = forja_ui_estilo();
    switch (tipo) {
        case 1: return (ForjaUiColor){46, 125, 50};   /* éxito */
        case 2: return (ForjaUiColor){230, 160, 40};  /* aviso */
        case 3: return (ForjaUiColor){198, 60, 60};   /* error */
        case 4: return (ForjaUiColor){110, 116, 130}; /* neutro */
        default: return e->acento;                    /* info */
    }
}

/* Insignia (badge): píldora chica con texto. `tipo`: 0 acento, 1 éxito,
 * 2 aviso, 3 error, 4 neutro. */
void forja_ui_insignia(const char *texto, int64_t tipo) {
    ForjaUiEstilo *e = forja_ui_estilo();
    const char *t = texto ? texto : "";
    double tw = (double)forja_ui_texto_ancho(t);
    double w = tw + 2.0 * (double)e->padding * 0.6 + 4.0;
    double h = (double)e->tam_texto - 2.0;
    if (h < 14.0) h = 14.0;
    double x = forja_ui_siguiente_x(w);
    double y = forja_ui.ly;
    forja_ui_redondo(x, y, w, h, h / 2.0, forja_ui_color_estado(tipo));
    forja_ui_texto(x + (double)e->padding * 0.6 + 2.0, y + 1.0, t, e->texto, e->tam_texto - 3);
    forja_ui_avanzar(h);
}

/* Alerta (banner): barra de color a la izquierda y texto. Mismos tipos que la
 * insignia. */
void forja_ui_alerta(const char *texto, int64_t tipo) {
    ForjaUiEstilo *e = forja_ui_estilo();
    double x = forja_ui_siguiente_x(forja_ui_ancho_util());
    double ancho = forja_ui_ancho_util();
    double h = forja_ui_alto_rect();
    double y = forja_ui.ly;
    ForjaUiColor c = forja_ui_color_estado(tipo);
    ForjaUiColor tenue = {(int)(c.r * 0.25 + e->fondo.r * 0.75), (int)(c.g * 0.25 + e->fondo.g * 0.75),
                          (int)(c.b * 0.25 + e->fondo.b * 0.75)};
    forja_ui_redondo(x, y, ancho, h, e->radio, tenue);
    forja_ui_llenar(x, y + 3.0, 4.0, h - 6.0, c);
    forja_ui_texto(x + (double)e->padding + 6.0, y + (double)e->padding - 1.0, texto ? texto : "", e->texto, e->tam_texto);
    forja_ui_avanzar(h);
}

/* Tarjeta: contenedor con título y borde, de alto fijo (`alto` = 0 → 200). */
void forja_ui_tarjeta(const char *titulo, int64_t alto) {
    ForjaUiEstilo *e = forja_ui_estilo();
    double x = forja_ui.lx, y = forja_ui.ly;
    double ancho = forja_ui_ancho_util();
    int idx = forja_ui.tarjeta_contador++;
    double h = (double)alto;
    /* `alto` 0 = auto: el alto del cuadro anterior. El primer cuadro usa una
     * estimación; a partir del segundo la tarjeta mide lo que su contenido. */
    if (h <= 0.0) {
        h = idx < forja_ui.tarjetas_n ? forja_ui.tarjetas_h[idx] : 180.0;
        if (h < 60.0) h = 60.0;
    }
    forja_ui_redondo(x, y, ancho, h, e->radio + 2, e->panel);
    forja_ui_borde(x, y, ancho, h, e->radio + 2, e->borde);
    if (titulo && titulo[0]) {
        forja_ui_texto(x + (double)e->padding, y + (double)e->padding - 2.0, titulo, e->texto, e->tam_texto + 2);
    }
    if (forja_ui.pila_n < FORJA_UI_MAX_PILAS) {
        forja_ui.pila_x[forja_ui.pila_n] = x;
        forja_ui.pila_y[forja_ui.pila_n] = y;
        forja_ui.pila_h[forja_ui.pila_n] = h;
        forja_ui.pila_n++;
    }
    forja_ui.lx = x + (double)e->padding;
    forja_ui.ly = y + (double)e->padding + (double)e->tam_texto + ((titulo && titulo[0]) ? 10.0 : 0.0);
    forja_ui.en_fila = 0;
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

/* ¿Hay un desplegable abierto? Lo usa el test para saber que el popup se
 * dibujó. */
int64_t forja_ui_desplegable_abierto(void) { return forja_ui.selector_abierto != 0; }

/* Progreso circular (anillo). */
void forja_ui_progreso_circular(double valor, int64_t tam) {
    ForjaUiEstilo *e = forja_ui_estilo();
    double d = tam > 0 ? (double)tam : 64.0;
    double x = forja_ui_siguiente_x(forja_ui.en_fila ? d : 0.0);
    double y = forja_ui.ly;
    if (valor < 0) valor = 0;
    if (valor > 1) valor = 1;
#ifdef _WIN32
    if (forja_ui.dc) {
        HDC dc = (HDC)forja_ui.dc;
        HGDIOBJ br_viejo = SelectObject(dc, GetStockObject(NULL_BRUSH));
        HPEN fondo = CreatePen(PS_SOLID, 6, forja_ui_rgb(e->campo));
        HGDIOBJ pen_vieja = SelectObject(dc, fondo);
        Ellipse(dc, (int)x, (int)y, (int)(x + d), (int)(y + d));
        SelectObject(dc, pen_vieja);
        DeleteObject(fondo);
        if (valor > 0.001) {
            HPEN frente = CreatePen(PS_SOLID, 6, forja_ui_rgb(e->acento));
            pen_vieja = SelectObject(dc, frente);
            int32_t cx = (int32_t)(x + d / 2.0), cy = (int32_t)(y + d / 2.0);
            double r = d / 2.0;
            double rad_ini = -3.141592653589793 / 2.0;
            double rad_fin = rad_ini + 6.283185307179586 * valor;
            int32_t xi = (int32_t)(cx + r * cos(rad_ini));
            int32_t yi = (int32_t)(cy + r * sin(rad_ini));
            int32_t xf = (int32_t)(cx + r * cos(rad_fin));
            int32_t yf = (int32_t)(cy + r * sin(rad_fin));
            Arc(dc, (int)x, (int)y, (int)(x + d), (int)(y + d), xi, yi, xf, yf);
            SelectObject(dc, pen_vieja);
            DeleteObject(frente);
        }
        SelectObject(dc, br_viejo);
    }
#endif
    char pct[32];
    snprintf(pct, sizeof pct, "%d%%", (int)(valor * 100.0 + 0.5));
    if (valor > 0.001 && valor < 0.999) {
        double tw = (double)forja_ui_texto_ancho(pct);
        forja_ui_texto(x + (d - tw) / 2.0, y + d / 2.0 - (double)e->tam_texto / 2.0, pct, e->texto, e->tam_texto);
    }
    forja_ui_avanzar(d);
}

/* Gráfico de barras: `valores` es un arreglo Forja de números; `maximo` 0 =
 * el mayor de ellos. */
void forja_ui_grafico_barras(void *valores, double maximo) {
    ForjaUiEstilo *e = forja_ui_estilo();
    double x = forja_ui_siguiente_x(forja_ui_ancho_util());
    double ancho = forja_ui_ancho_util();
    double y = forja_ui.ly;
    double alto = 110.0;
    forja_ui_redondo(x, y, ancho, alto, e->radio, e->campo);
    int64_t n = forja_ui_cantidad(valores);
    if (maximo <= 0.0) {
        for (int64_t k = 0; k < n; k++) {
            double v = forja_ui_numero_celda(valores, k);
            if (v > maximo) maximo = v;
        }
    }
    if (n > 0 && maximo > 0.0) {
        double hueco = 6.0;
        double bw = (ancho - 2.0 * (double)e->padding - hueco * (double)(n - 1)) / (double)n;
        if (bw < 2.0) bw = 2.0;
        for (int64_t k = 0; k < n; k++) {
            double v = forja_ui_numero_celda(valores, k);
            double h = (v / maximo) * (alto - 2.0 * (double)e->padding);
            if (h < 0) h = 0;
            if (h > alto - 2.0 * (double)e->padding) h = alto - 2.0 * (double)e->padding;
            double bx = x + (double)e->padding + (double)k * (bw + hueco);
            double by = y + alto - (double)e->padding - h;
            forja_ui_redondo(bx, by, bw, h, e->radio / 2, e->acento);
        }
    }
    forja_ui_avanzar(alto);
}

/* Pestañas: fila de solapas; devuelve el índice seleccionado. */
int64_t forja_ui_pestanas(void *etiquetas, int64_t seleccionada) {
    ForjaUiEstilo *e = forja_ui_estilo();
    int64_t id = forja_ui_nuevo_id();
    int64_t n = forja_ui_cantidad(etiquetas);
    double x = forja_ui.lx;
    double y = forja_ui.ly;
    double h = forja_ui_alto_rect();
    int64_t nuevo = seleccionada;
    for (int64_t k = 0; k < n; k++) {
        const char *t = forja_ui_texto_celda(etiquetas, k);
        double w = (double)forja_ui_texto_ancho(t) + 2.0 * (double)e->padding + 8.0;
        int hover = forja_ui_hover(x, y, w, h);
        if (forja_ui.recien_pulsado && hover) forja_ui.activo_widget = id + k;
        if (forja_ui.recien_soltado && forja_ui.activo_widget == id + k) {
            if (hover) nuevo = k;
            forja_ui.activo_widget = 0;
        }
        int activa = k == seleccionada;
        forja_ui_redondo(x, y, w, h, e->radio, activa ? e->acento : (hover ? e->acento_hover : e->campo));
        forja_ui_texto(x + (double)e->padding + 4.0, y + (double)e->padding - 1.0, t, e->texto, e->tam_texto);
        x += w + 4.0;
    }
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
