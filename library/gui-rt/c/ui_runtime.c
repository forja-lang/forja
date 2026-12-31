/* Runtime C de `forja-gui-rt` para la UI inmediata (`std/ui`).
 *
 * Reutiliza el mismo backend que el AOT (`src/backend_llvm/ui.c` + stb) para
 * que un `.fa` ejecutado por el runtime se vea igual que compilado con
 * `forja aot`. Acá viven sólo los adaptadores:
 *   - vistas temporales para los arreglos que el programa Forja pasa a
 *     `selector`/`pestanas`/`grafico_barras` (la UI C espera `ForjaArreglo`),
 *   - el puente Android (NativeActivity + ANativeWindow + eventos táctiles).
 */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <math.h>

#ifdef _WIN32
#define _CRT_SECURE_NO_WARNINGS
#include <winsock2.h>
#include <windows.h>
#endif

#ifdef __ANDROID__
#include <android_native_app_glue.h>
#include <dlfcn.h>
#include <android/asset_manager.h>
#include <android/input.h>
#include <android/keycodes.h>
#include <android/log.h>
#include <pthread.h>
#include <unistd.h>
#endif

/* Misma forma que `ForjaArreglo` en runtime.c: `ui.c` sólo lee len/datos/tags. */
#define FORJA_VALOR_ESCALAR 0
#define FORJA_VALOR_TEXTO 1
#define FORJA_VALOR_NULO 2
#define FORJA_VALOR_BOOL 3
#define FORJA_VALOR_DEC 4
#define FORJA_ARREGLO_MAGIA 0x466F726A61417272LL

typedef struct {
    int64_t len;
    int64_t cap;
    int64_t tipo;
    int64_t *datos;
    int64_t magia;
    uint8_t *tags;
} ForjaArreglo;

/* `ui.c` usa `forja_dup` (en AOT viene de runtime.c). Acá devolvemos un búfer
 * rotativo de vida corta: el puente Rust copia el texto inmediatamente. */
static char *forja_dup(const char *s) {
    static char bufs[8][520];
    static int i = 0;
    char *b = bufs[i];
    i = (i + 1) & 7;
    if (!s) s = "";
    size_t n = strlen(s);
    if (n >= sizeof bufs[0]) n = sizeof bufs[0] - 1;
    memcpy(b, s, n);
    b[n] = '\0';
    return b;
}

#define STB_IMAGE_STATIC
#define STB_IMAGE_IMPLEMENTATION
#define STBI_ONLY_JPEG
#define STBI_ONLY_PNG
#define STBI_ONLY_BMP
#define STBTT_STATIC
#define STB_TRUETYPE_IMPLEMENTATION
#include "../../../src/backend_llvm/stb_image.h"
#include "../../../src/backend_llvm/stb_truetype.h"
#include "../../../src/backend_llvm/ui.c"

/* ── vistas de arreglos para la VM ─────────────────────────────────────── */

#define FORJA_UI_VISTAS 16

typedef struct {
    ForjaArreglo a;
    int64_t *datos;
    uint8_t *tags;
    char **cadenas;
    int64_t n;
} ForjaUiVistaC;

static ForjaUiVistaC forja_ui_vistas[FORJA_UI_VISTAS];
static int forja_ui_vista_siguiente = 0;

static char *forja_ui_duplicar(const char *s) {
    if (!s) s = "";
    size_t n = strlen(s);
    char *p = (char *)malloc(n + 1);
    if (p) memcpy(p, s, n + 1);
    return p;
}

static ForjaUiVistaC *forja_ui_vista(int64_t n, int texto) {
    ForjaUiVistaC *v = &forja_ui_vistas[forja_ui_vista_siguiente];
    forja_ui_vista_siguiente = (forja_ui_vista_siguiente + 1) % FORJA_UI_VISTAS;
    if (v->cadenas) {
        for (int64_t k = 0; k < v->n; k++) free(v->cadenas[k]);
        free(v->cadenas);
    }
    free(v->datos);
    free(v->tags);
    memset(v, 0, sizeof *v);
    if (n < 0) n = 0;
    v->n = n;
    v->datos = (int64_t *)calloc((size_t)(n > 0 ? n : 1), sizeof(int64_t));
    v->tags = (uint8_t *)calloc((size_t)(n > 0 ? n : 1), sizeof(uint8_t));
    if (texto) v->cadenas = (char **)calloc((size_t)(n > 0 ? n : 1), sizeof(char *));
    v->a.len = n;
    v->a.cap = n;
    v->a.tipo = texto ? 1 : 0;
    v->a.datos = v->datos;
    v->a.magia = FORJA_ARREGLO_MAGIA;
    v->a.tags = v->tags;
    return v;
}

int64_t forja_ui_selector_rs(const char *etiqueta, const char *const *opciones,
                             int64_t n, int64_t indice) {
    ForjaUiVistaC *v = forja_ui_vista(n, 1);
    if (!v) return indice;
    for (int64_t k = 0; k < n; k++) {
        /* Se copian: el popup se dibuja al final del cuadro, cuando el
         * llamador de Rust ya liberó sus CString. */
        v->cadenas[k] = forja_ui_duplicar(opciones && opciones[k] ? opciones[k] : "");
        v->datos[k] = (int64_t)(intptr_t)v->cadenas[k];
        v->tags[k] = FORJA_VALOR_TEXTO;
    }
    return forja_ui_selector(etiqueta, &v->a, indice);
}

int64_t forja_ui_pestanas_rs(const char *const *etiquetas, int64_t n, int64_t seleccionada) {
    ForjaUiVistaC *v = forja_ui_vista(n, 1);
    if (!v) return seleccionada;
    for (int64_t k = 0; k < n; k++) {
        v->cadenas[k] = forja_ui_duplicar(etiquetas && etiquetas[k] ? etiquetas[k] : "");
        v->datos[k] = (int64_t)(intptr_t)v->cadenas[k];
        v->tags[k] = FORJA_VALOR_TEXTO;
    }
    return forja_ui_pestanas(&v->a, seleccionada);
}

int64_t forja_ui_barra_nav_rs(const char *const *etiquetas, int64_t n, int64_t seleccionada) {
    ForjaUiVistaC *v = forja_ui_vista(n, 1);
    if (!v) return seleccionada;
    for (int64_t k = 0; k < n; k++) {
        v->cadenas[k] = forja_ui_duplicar(etiquetas && etiquetas[k] ? etiquetas[k] : "");
        v->datos[k] = (int64_t)(intptr_t)v->cadenas[k];
        v->tags[k] = FORJA_VALOR_TEXTO;
    }
    return forja_ui_barra_nav(&v->a, seleccionada);
}

void forja_ui_grafico_barras_rs(const double *valores, int64_t n, double maximo) {
    ForjaUiVistaC *v = forja_ui_vista(n, 0);
    if (!v) return;
    for (int64_t k = 0; k < n; k++) {
        double d = valores ? valores[k] : 0.0;
        int64_t bits = 0;
        memcpy(&bits, &d, sizeof bits);
        v->datos[k] = bits;
        v->tags[k] = FORJA_VALOR_DEC;
    }
    forja_ui_grafico_barras(&v->a, maximo);
}

/* ── Android: NativeActivity + ANativeWindow ───────────────────────────── */
#ifdef __ANDROID__
#include <jni.h>
#if defined(__ARM_NEON) || defined(__aarch64__)
#include <arm_neon.h>
#endif
#include <android/configuration.h>
#include <android/window.h>
#include <sys/stat.h>

static struct android_app *forja_android_app = NULL;
static ANativeWindow *forja_android_win = NULL;
static JavaVM *forja_jvm_global = NULL;
static pthread_t forja_android_hilo_principal;
static jobject forja_input_supplier = NULL;
static jobject forja_output_consumer = NULL;
static int forja_android_pausado = 0;
static int forja_android_resumido = 0;
static int forja_android_con_foco = 0;
static double forja_android_escala = 1.0;
static int forja_android_reconfigurar = 0;
static int64_t forja_android_foco_prev = 0;
static int64_t forja_android_teclado_pedido_prev = 0;

/* Densidad actual desde el AssetManager (se actualiza en CONFIG_CHANGED). */
static double forja_android_densidad_actual(void) {
    int32_t dens = 160;
    if (forja_android_app && forja_android_app->activity
        && forja_android_app->activity->assetManager) {
        AConfiguration *c = AConfiguration_new();
        if (c) {
            AConfiguration_fromAssetManager(c,
                forja_android_app->activity->assetManager);
            int32_t d = AConfiguration_getDensity(c);
            if (d > 0 && d != ACONFIGURATION_DENSITY_ANY
                && d != ACONFIGURATION_DENSITY_NONE) {
                dens = d;
            }
            AConfiguration_delete(c);
        }
    } else if (forja_android_app && forja_android_app->config) {
        int32_t d = AConfiguration_getDensity(forja_android_app->config);
        if (d > 0 && d != ACONFIGURATION_DENSITY_ANY
            && d != ACONFIGURATION_DENSITY_NONE) {
            dens = d;
        }
    }
    double escala = (double)dens / 160.0;
    if (escala < 1.0) escala = 1.0;
    if (escala > 4.0) escala = 4.0;
    return escala;
}

static void forja_android_log(const char *texto) {
    __android_log_print(ANDROID_LOG_INFO, "Forja", "%s", texto ? texto : "");
}

void forja_android_registrar_texto(const char *texto) { forja_android_log(texto); }

void forja_android_native_texto_impl(void *env_p, void *jstr_p) {
    JNIEnv *env = (JNIEnv *)env_p;
    jstring js = (jstring)jstr_p;
    if (!env || !js) return;
    const char *utf = (*env)->GetStringUTFChars(env, js, NULL);
    if (utf) {
        forja_ui_entrada_texto(utf);
        (*env)->ReleaseStringUTFChars(env, js, utf);
    }
}

void forja_android_native_borrar_impl(int n) {
    forja_ui_entrada_borrar(n);
}

/* ── JNI: acceso puntual a APIs de Android desde el hilo de la NativeActivity ── */

static JNIEnv *forja_jni_env(void) {
    if (!forja_android_app || !forja_android_app->activity) return NULL;
    JavaVM *vm = forja_android_app->activity->vm;
    if (!vm) return NULL;
    JNIEnv *env = NULL;
    jint r = (*vm)->GetEnv(vm, (void **)&env, JNI_VERSION_1_6);
    if (r == JNI_EDETACHED) {
        if ((*vm)->AttachCurrentThread(vm, &env, NULL) != JNI_OK) return NULL;
    } else if (r != JNI_OK) {
        return NULL;
    }
    return env;
}

static jobject forja_jni_actividad(JNIEnv *env) {
    return forja_android_app->activity->clazz;
}

/* Pide al sistema la tasa de refresco maxima (120 Hz si la pantalla la
 * soporta). Sin esto Android suele quedarse en el modo por defecto (90 Hz) en
 * pantallas de 120. No es critico si falla: se ignoran excepciones JNI. */
static jclass forja_puente_clase(JNIEnv *env);
static void forja_android_pedir_refresco(ANativeWindow *w);

static void forja_android_refresco_max(void) {
    if (forja_android_win) forja_android_pedir_refresco(forja_android_win);
    JNIEnv *env = forja_jni_env();
    if (!env || !forja_android_app || !forja_android_app->activity) return;
    if ((*env)->PushLocalFrame(env, 16) == 0) {
        jclass cls = forja_puente_clase(env);
        if (cls) {
            jmethodID mid = (*env)->GetStaticMethodID(env, cls, "refrescoMax",
                "(Landroid/app/Activity;)V");
            if (mid) {
                jobject act = forja_jni_actividad(env);
                (*env)->CallStaticVoidMethod(env, cls, mid, act);
            }
        }
        (*env)->PopLocalFrame(env, NULL);
    }
}

static jstring forja_jni_str(JNIEnv *env, const char *s) {
    return (*env)->NewStringUTF(env, s ? s : "");
}

static char *forja_jni_a_c(JNIEnv *env, jstring js) {
    if (!js) return NULL;
    const char *p = (*env)->GetStringUTFChars(env, js, NULL);
    if (!p) return NULL;
    size_t n = strlen(p);
    char *r = (char *)malloc(n + 1);
    if (r) memcpy(r, p, n + 1);
    (*env)->ReleaseStringUTFChars(env, js, p);
    return r;
}

static int forja_android_resolver_permiso(const char *p, char *out, size_t cap) {
    if (!p || !p[0]) return 0;
    if (strcmp(p, "camara") == 0 || strcmp(p, "cámara") == 0) p = "android.permission.CAMERA";
    else if (strcmp(p, "ubicacion") == 0 || strcmp(p, "ubicación") == 0) p = "android.permission.ACCESS_FINE_LOCATION";
    else if (strcmp(p, "notificaciones") == 0) p = "android.permission.POST_NOTIFICATIONS";
    else if (strcmp(p, "internet") == 0) p = "android.permission.INTERNET";
    else if (strcmp(p, "microfono") == 0 || strcmp(p, "micrófono") == 0) p = "android.permission.RECORD_AUDIO";
    else if (strcmp(p, "almacenamiento") == 0) p = "android.permission.READ_EXTERNAL_STORAGE";
    snprintf(out, cap, "%s", p);
    return 1;
}

static jclass forja_puente_clase(JNIEnv *env) {
    /* FindClass en un hilo nativo usa el classloader del bootstrap; hay que
     * pedir la clase al ClassLoader de la Activity. */
    jobject act = forja_jni_actividad(env);
    if (!act) return NULL;
    jclass act_cls = (*env)->GetObjectClass(env, act);
    jmethodID get_loader = (*env)->GetMethodID(env, act_cls, "getClassLoader",
                                               "()Ljava/lang/ClassLoader;");
    if (!get_loader) return NULL;
    jobject loader = (*env)->CallObjectMethod(env, act, get_loader);
    if (!loader) return NULL;
    jclass loader_cls = (*env)->GetObjectClass(env, loader);
    jmethodID load = (*env)->GetMethodID(env, loader_cls, "loadClass",
                                         "(Ljava/lang/String;)Ljava/lang/Class;");
    if (!load) return NULL;
    jstring nombre = (*env)->NewStringUTF(env, "com.forja.gui.ForjaPuente");
    jclass cls = (jclass)(*env)->CallObjectMethod(env, loader, load, nombre);
    if ((*env)->ExceptionCheck(env)) {
        (*env)->ExceptionClear(env);
        return NULL;
    }
    return cls;
}

int forja_android_permiso_verificar(const char *permiso) {
    char full[160];
    if (!forja_android_resolver_permiso(permiso, full, sizeof full)) return 0;
    JNIEnv *env = forja_jni_env();
    if (!env) return 0;
    int ok = 0;
    if ((*env)->PushLocalFrame(env, 32) == 0) {
        jclass cls = forja_puente_clase(env);
        if (cls) {
            jmethodID mid = (*env)->GetStaticMethodID(env, cls, "permisoVerificar",
                "(Landroid/app/Activity;Ljava/lang/String;)Z");
            if (mid) {
                jobject act = forja_jni_actividad(env);
                jstring js = forja_jni_str(env, full);
                ok = (*env)->CallStaticBooleanMethod(env, cls, mid, act, js) == JNI_TRUE;
            }
        }
        (*env)->PopLocalFrame(env, NULL);
    }
    return ok;
}

void forja_android_permiso_solicitar(const char *permiso) {
    char full[160];
    if (!forja_android_resolver_permiso(permiso, full, sizeof full)) return;
    JNIEnv *env = forja_jni_env();
    if (!env) return;
    if ((*env)->PushLocalFrame(env, 32) == 0) {
        jclass cls = forja_puente_clase(env);
        if (cls) {
            jmethodID mid = (*env)->GetStaticMethodID(env, cls, "permisoSolicitar",
                "(Landroid/app/Activity;Ljava/lang/String;)V");
            if (mid) {
                jobject act = forja_jni_actividad(env);
                jstring js = forja_jni_str(env, full);
                (*env)->CallStaticVoidMethod(env, cls, mid, act, js);
            }
        }
        (*env)->PopLocalFrame(env, NULL);
    }
}

void forja_android_toast(const char *mensaje, int largo) {
    JNIEnv *env = forja_jni_env();
    if (!env) return;
    if ((*env)->PushLocalFrame(env, 32) == 0) {
        jclass cls = forja_puente_clase(env);
        if (cls) {
            jmethodID mid = (*env)->GetStaticMethodID(env, cls, "toast",
                "(Landroid/content/Context;Ljava/lang/String;Z)V");
            if (mid) {
                jobject act = forja_jni_actividad(env);
                jstring msg = forja_jni_str(env, mensaje);
                (*env)->CallStaticVoidMethod(env, cls, mid, act, msg, largo ? JNI_TRUE : JNI_FALSE);
            }
        }
        (*env)->PopLocalFrame(env, NULL);
    }
}

void forja_android_vibrar(long ms) {
    JNIEnv *env = forja_jni_env();
    if (!env) return;
    if ((*env)->PushLocalFrame(env, 16) == 0) {
        jclass cls = forja_puente_clase(env);
        if (cls) {
            jmethodID mid = (*env)->GetStaticMethodID(env, cls, "vibrar",
                "(Landroid/content/Context;J)V");
            if (mid) {
                jobject act = forja_jni_actividad(env);
                (*env)->CallStaticVoidMethod(env, cls, mid, act, (jlong)ms);
            }
        }
        (*env)->PopLocalFrame(env, NULL);
    }
}

void forja_android_orientacion(const char *modo) {
    JNIEnv *env = forja_jni_env();
    if (!env) return;
    if ((*env)->PushLocalFrame(env, 16) == 0) {
        jclass cls = forja_puente_clase(env);
        if (cls) {
            jmethodID mid = (*env)->GetStaticMethodID(env, cls, "orientacion",
                "(Landroid/app/Activity;Ljava/lang/String;)V");
            if (mid) {
                jobject act = forja_jni_actividad(env);
                jstring js = forja_jni_str(env, modo ? modo : "auto");
                (*env)->CallStaticVoidMethod(env, cls, mid, act, js);
            }
        }
        (*env)->PopLocalFrame(env, NULL);
    }
}

void forja_android_mantener_pantalla(int activo) {
    JNIEnv *env = forja_jni_env();
    if (!env) return;
    if ((*env)->PushLocalFrame(env, 16) == 0) {
        jclass cls = forja_puente_clase(env);
        if (cls) {
            jmethodID mid = (*env)->GetStaticMethodID(env, cls, "mantenerPantalla",
                "(Landroid/app/Activity;Z)V");
            if (mid) {
                jobject act = forja_jni_actividad(env);
                (*env)->CallStaticVoidMethod(env, cls, mid, act, activo ? JNI_TRUE : JNI_FALSE);
            }
        }
        (*env)->PopLocalFrame(env, NULL);
    }
}

static void forja_android_inmersivo(void) {
    JNIEnv *env = forja_jni_env();
    if (!env) return;
    if ((*env)->PushLocalFrame(env, 16) == 0) {
        jclass cls = forja_puente_clase(env);
        if (cls) {
            jmethodID mid = (*env)->GetStaticMethodID(env, cls, "inmersivo",
                "(Landroid/app/Activity;)V");
            if (mid) {
                jobject act = forja_jni_actividad(env);
                (*env)->CallStaticVoidMethod(env, cls, mid, act);
            }
        }
        (*env)->PopLocalFrame(env, NULL);
    }
}

static void forja_android_teclado(int mostrar) {
    if (!mostrar) forja_ui_entrada_limpiar();
    JNIEnv *env = forja_jni_env();
    if (!env) return;
    if ((*env)->PushLocalFrame(env, 16) == 0) {
        jclass cls = forja_puente_clase(env);
        if (cls) {
            jmethodID mid = (*env)->GetStaticMethodID(env, cls, "teclado",
                "(Landroid/app/Activity;Z)V");
            if (mid) {
                jobject act = forja_jni_actividad(env);
                (*env)->CallStaticVoidMethod(env, cls, mid, act, mostrar ? JNI_TRUE : JNI_FALSE);
            }
        }
        (*env)->PopLocalFrame(env, NULL);
    }
}

void forja_android_compartir_texto(const char *texto) {
    JNIEnv *env = forja_jni_env();
    if (!env) return;
    if ((*env)->PushLocalFrame(env, 16) == 0) {
        jclass cls = forja_puente_clase(env);
        if (cls) {
            jmethodID mid = (*env)->GetStaticMethodID(env, cls, "compartirTexto",
                "(Landroid/content/Context;Ljava/lang/String;)V");
            if (mid) {
                jobject act = forja_jni_actividad(env);
                jstring js = forja_jni_str(env, texto);
                (*env)->CallStaticVoidMethod(env, cls, mid, act, js);
            }
        }
        (*env)->PopLocalFrame(env, NULL);
    }
}

void forja_android_abrir_url(const char *url) {
    JNIEnv *env = forja_jni_env();
    if (!env) return;
    if ((*env)->PushLocalFrame(env, 16) == 0) {
        jclass cls = forja_puente_clase(env);
        if (cls) {
            jmethodID mid = (*env)->GetStaticMethodID(env, cls, "abrirUrl",
                "(Landroid/content/Context;Ljava/lang/String;)V");
            if (mid) {
                jobject act = forja_jni_actividad(env);
                jstring js = forja_jni_str(env, url);
                (*env)->CallStaticVoidMethod(env, cls, mid, act, js);
            }
        }
        (*env)->PopLocalFrame(env, NULL);
    }
}

void forja_android_clipboard_copiar(const char *texto) {
    JNIEnv *env = forja_jni_env();
    if (!env) return;
    if ((*env)->PushLocalFrame(env, 16) == 0) {
        jclass cls = forja_puente_clase(env);
        if (cls) {
            jmethodID mid = (*env)->GetStaticMethodID(env, cls, "clipboardCopiar",
                "(Landroid/content/Context;Ljava/lang/String;)V");
            if (mid) {
                jobject act = forja_jni_actividad(env);
                jstring js = forja_jni_str(env, texto);
                (*env)->CallStaticVoidMethod(env, cls, mid, act, js);
            }
        }
        (*env)->PopLocalFrame(env, NULL);
    }
}

char *forja_android_clipboard_pegar(void) {
    JNIEnv *env = forja_jni_env();
    if (!env) return NULL;
    char *resultado = NULL;
    if ((*env)->PushLocalFrame(env, 16) == 0) {
        jclass cls = forja_puente_clase(env);
        if (cls) {
            jmethodID mid = (*env)->GetStaticMethodID(env, cls, "clipboardPegar",
                "(Landroid/content/Context;)Ljava/lang/String;");
            if (mid) {
                jobject act = forja_jni_actividad(env);
                jstring js = (jstring)(*env)->CallStaticObjectMethod(env, cls, mid, act);
                if (js) resultado = forja_jni_a_c(env, js);
            }
        }
        (*env)->PopLocalFrame(env, NULL);
    }
    return resultado;
}

void forja_android_notif_canal(const char *id, const char *nombre, const char *importancia) {
    JNIEnv *env = forja_jni_env();
    if (!env) return;
    if ((*env)->PushLocalFrame(env, 16) == 0) {
        jclass cls = forja_puente_clase(env);
        if (cls) {
            jmethodID mid = (*env)->GetStaticMethodID(env, cls, "canal",
                "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V");
            if (mid) {
                jobject act = forja_jni_actividad(env);
                jstring jid = forja_jni_str(env, id);
                jstring jn = forja_jni_str(env, nombre);
                jstring ji = forja_jni_str(env, importancia);
                (*env)->CallStaticVoidMethod(env, cls, mid, act, jid, jn, ji);
            }
        }
        (*env)->PopLocalFrame(env, NULL);
    }
}

void forja_android_notif_enviar(int id, const char *canal, const char *titulo, const char *mensaje) {
    JNIEnv *env = forja_jni_env();
    if (!env) return;
    if ((*env)->PushLocalFrame(env, 16) == 0) {
        jclass cls = forja_puente_clase(env);
        if (cls) {
            jmethodID mid = (*env)->GetStaticMethodID(env, cls, "notificacion",
                "(Landroid/content/Context;ILjava/lang/String;Ljava/lang/String;Ljava/lang/String;)V");
            if (mid) {
                jobject act = forja_jni_actividad(env);
                jstring jc = forja_jni_str(env, canal);
                jstring jt = forja_jni_str(env, titulo);
                jstring jm = forja_jni_str(env, mensaje);
                (*env)->CallStaticVoidMethod(env, cls, mid, act, (jint)id, jc, jt, jm);
            }
        }
        (*env)->PopLocalFrame(env, NULL);
    }
}

void forja_android_notif_cancelar(int id) {
    JNIEnv *env = forja_jni_env();
    if (!env) return;
    if ((*env)->PushLocalFrame(env, 16) == 0) {
        jclass cls = forja_puente_clase(env);
        if (cls) {
            jmethodID mid = (*env)->GetStaticMethodID(env, cls, "cancelarNotificacion",
                "(Landroid/content/Context;I)V");
            if (mid) {
                jobject act = forja_jni_actividad(env);
                (*env)->CallStaticVoidMethod(env, cls, mid, act, (jint)id);
            }
        }
        (*env)->PopLocalFrame(env, NULL);
    }
}

void forja_android_guardar_seguro(const char *clave, const char *secreto) {
    JNIEnv *env = forja_jni_env();
    if (!env) return;
    if ((*env)->PushLocalFrame(env, 16) == 0) {
        jclass cls = forja_puente_clase(env);
        if (cls) {
            jmethodID mid = (*env)->GetStaticMethodID(env, cls, "guardarSeguro",
                "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)V");
            if (mid) {
                jobject act = forja_jni_actividad(env);
                jstring jc = forja_jni_str(env, clave);
                jstring js = forja_jni_str(env, secreto);
                (*env)->CallStaticVoidMethod(env, cls, mid, act, jc, js);
            }
        }
        (*env)->PopLocalFrame(env, NULL);
    }
}

char *forja_android_leer_seguro(const char *clave) {
    JNIEnv *env = forja_jni_env();
    if (!env) return NULL;
    char *resultado = NULL;
    if ((*env)->PushLocalFrame(env, 16) == 0) {
        jclass cls = forja_puente_clase(env);
        if (cls) {
            jmethodID mid = (*env)->GetStaticMethodID(env, cls, "leerSeguro",
                "(Landroid/content/Context;Ljava/lang/String;)Ljava/lang/String;");
            if (mid) {
                jobject act = forja_jni_actividad(env);
                jstring jc = forja_jni_str(env, clave);
                jstring js = (jstring)(*env)->CallStaticObjectMethod(env, cls, mid, act, jc);
                if (js) resultado = forja_jni_a_c(env, js);
            }
        }
        (*env)->PopLocalFrame(env, NULL);
    }
    return resultado;
}

int forja_android_sensores(const char *tipo, double *out3) {
    JNIEnv *env = forja_jni_env();
    if (!env) return 0;
    int ok = 0;
    if ((*env)->PushLocalFrame(env, 16) == 0) {
        jclass cls = forja_puente_clase(env);
        if (cls) {
            jmethodID mid = (*env)->GetStaticMethodID(env, cls, "sensores",
                "(Landroid/content/Context;Ljava/lang/String;)[D");
            if (mid) {
                jobject act = forja_jni_actividad(env);
                jstring jt = forja_jni_str(env, tipo);
                jdoubleArray arr = (jdoubleArray)(*env)->CallStaticObjectMethod(
                    env, cls, mid, act, jt);
                if (arr) {
                    jsize n = (*env)->GetArrayLength(env, arr);
                    if (n >= 3) {
                        jdouble vals[3];
                        (*env)->GetDoubleArrayRegion(env, arr, 0, 3, vals);
                        out3[0] = vals[0]; out3[1] = vals[1]; out3[2] = vals[2];
                        ok = 1;
                    }
                }
            }
        }
        (*env)->PopLocalFrame(env, NULL);
    }
    return ok;
}

int forja_android_ubicacion(double *out4) {
    JNIEnv *env = forja_jni_env();
    if (!env) return 0;
    int ok = 0;
    if ((*env)->PushLocalFrame(env, 16) == 0) {
        jclass cls = forja_puente_clase(env);
        if (cls) {
            jmethodID mid = (*env)->GetStaticMethodID(env, cls, "ubicacion",
                "(Landroid/content/Context;)[D");
            if (mid) {
                jobject act = forja_jni_actividad(env);
                jdoubleArray arr = (jdoubleArray)(*env)->CallStaticObjectMethod(
                    env, cls, mid, act);
                if (arr) {
                    jsize n = (*env)->GetArrayLength(env, arr);
                    if (n >= 4) {
                        jdouble vals[4];
                        (*env)->GetDoubleArrayRegion(env, arr, 0, 4, vals);
                        out4[0] = vals[0]; out4[1] = vals[1];
                        out4[2] = vals[2]; out4[3] = vals[3];
                        ok = 1;
                    }
                }
            }
        }
        (*env)->PopLocalFrame(env, NULL);
    }
    return ok;
}

int forja_android_biometria(const char *titulo) {
    JNIEnv *env = forja_jni_env();
    if (!env) return 0;
    int ok = 0;
    if ((*env)->PushLocalFrame(env, 16) == 0) {
        jclass cls = forja_puente_clase(env);
        if (cls) {
            jmethodID mid = (*env)->GetStaticMethodID(env, cls, "biometria",
                "(Landroid/app/Activity;Ljava/lang/String;)Z");
            if (mid) {
                jobject act = forja_jni_actividad(env);
                jstring jt = forja_jni_str(env, titulo);
                ok = (*env)->CallStaticBooleanMethod(env, cls, mid, act, jt) == JNI_TRUE;
            }
        }
        (*env)->PopLocalFrame(env, NULL);
    }
    return ok;
}

static char *forja_jni_llamar_string_actividad(const char *metodo) {
    JNIEnv *env = forja_jni_env();
    if (!env) return NULL;
    char *resultado = NULL;
    if ((*env)->PushLocalFrame(env, 16) == 0) {
        jclass cls = forja_puente_clase(env);
        if (cls) {
            char firma[128];
            snprintf(firma, sizeof firma, "(Landroid/app/Activity;)Ljava/lang/String;");
            jmethodID mid = (*env)->GetStaticMethodID(env, cls, metodo, firma);
            if (mid) {
                jobject act = forja_jni_actividad(env);
                jstring js = (jstring)(*env)->CallStaticObjectMethod(env, cls, mid, act);
                if (js) resultado = forja_jni_a_c(env, js);
            }
        }
        (*env)->PopLocalFrame(env, NULL);
    }
    return resultado;
}

char *forja_android_camara_foto(void) {
    return forja_jni_llamar_string_actividad("camaraFoto");
}

char *forja_android_camara_qr(void) {
    return forja_jni_llamar_string_actividad("escanearQr");
}
char *forja_android_elegir_carpeta(void) {
    return forja_jni_llamar_string_actividad("elegirCarpeta");
}

static char *forja_jni_carpeta_str(const char *metodo, const char *a, const char *b, const char *c, int nargs) {
    JNIEnv *env = forja_jni_env();
    if (!env) return NULL;
    char *resultado = NULL;
    if ((*env)->PushLocalFrame(env, 24) == 0) {
        jclass cls = forja_puente_clase(env);
        if (cls) {
            char firma[160];
            if (nargs == 1) snprintf(firma, sizeof firma, "(Landroid/content/Context;Ljava/lang/String;)Ljava/lang/String;");
            else if (nargs == 2) snprintf(firma, sizeof firma, "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;");
            else snprintf(firma, sizeof firma, "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;");
            jmethodID mid = (*env)->GetStaticMethodID(env, cls, metodo, firma);
            if (mid) {
                jobject act = forja_jni_actividad(env);
                jstring ja = forja_jni_str(env, a ? a : "");
                jstring jb = forja_jni_str(env, b ? b : "");
                jstring jc = forja_jni_str(env, c ? c : "");
                jstring js;
                if (nargs == 1) js = (jstring)(*env)->CallStaticObjectMethod(env, cls, mid, act, ja);
                else if (nargs == 2) js = (jstring)(*env)->CallStaticObjectMethod(env, cls, mid, act, ja, jb);
                else js = (jstring)(*env)->CallStaticObjectMethod(env, cls, mid, act, ja, jb, jc);
                if (js) resultado = forja_jni_a_c(env, js);
            }
        }
        (*env)->PopLocalFrame(env, NULL);
    }
    return resultado;
}

char *forja_android_carpeta_listar(const char *carpeta) {
    return forja_jni_carpeta_str("listarCarpeta", carpeta, "", "", 1);
}

char *forja_android_carpeta_ruta(const char *carpeta) {
    return forja_jni_carpeta_str("rutaCarpeta", carpeta, "", "", 1);
}

char *forja_android_carpeta_leer(const char *carpeta, const char *archivo) {
    return forja_jni_carpeta_str("leerCarpeta", carpeta, archivo, "", 2);
}

char *forja_android_carpeta_escribir(const char *carpeta, const char *archivo, const char *contenido) {
    return forja_jni_carpeta_str("escribirCarpeta", carpeta, archivo, contenido, 3);
}

char *forja_android_carpeta_renombrar(const char *carpeta, const char *viejo, const char *nuevo) {
    return forja_jni_carpeta_str("renombrarCarpeta", carpeta, viejo, nuevo, 3);
}


/* ── activos: copia recursiva de assets/ a internalDataPath ─────────────── */

const char *forja_android_ruta_datos(void) {
    if (!forja_android_app || !forja_android_app->activity) return NULL;
    return forja_android_app->activity->internalDataPath;
}

static int forja_android_copiar_assets_dir(AAssetManager *mgr, const char *asset_dir,
                                           const char *dest_dir) {
    AAssetDir *dir = AAssetManager_openDir(mgr, asset_dir);
    if (!dir) return 0;
    mkdir(dest_dir, 0755);
    int copiados = 0;
    const char *name;
    while ((name = AAssetDir_getNextFileName(dir)) != NULL) {
        char asset_path[512];
        char dest_path[1024];
        if (asset_dir && asset_dir[0]) {
            snprintf(asset_path, sizeof asset_path, "%s/%s", asset_dir, name);
        } else {
            snprintf(asset_path, sizeof asset_path, "%s", name);
        }
        snprintf(dest_path, sizeof dest_path, "%s/%s", dest_dir, name);
        AAsset *a = AAssetManager_open(mgr, asset_path, AASSET_MODE_BUFFER);
        if (a) {
            off_t n = AAsset_getLength(a);
            if (n >= 0 && n < 64 * 1024 * 1024) {
                unsigned char *buf = (unsigned char *)malloc((size_t)(n > 0 ? n : 1));
                if (buf) {
                    int r = (int)AAsset_read(a, buf, (size_t)n);
                    if (r == (int)n) {
                        FILE *f = fopen(dest_path, "wb");
                        if (f) {
                            fwrite(buf, 1, (size_t)n, f);
                            fclose(f);
                            copiados++;
                        }
                    }
                    free(buf);
                }
            }
            AAsset_close(a);
        } else {
            copiados += forja_android_copiar_assets_dir(mgr, asset_path, dest_path);
        }
    }
    AAssetDir_close(dir);
    return copiados;
}

int forja_android_copiar_activos(void) {
    if (!forja_android_app || !forja_android_app->activity) return 0;
    ANativeActivity *act = forja_android_app->activity;
    if (!act->assetManager || !act->internalDataPath) return 0;
    return forja_android_copiar_assets_dir(act->assetManager, "", act->internalDataPath);
}

/* ── ventana, eventos y ciclo de vida ──────────────────────────────────── */

static void forja_android_pedir_refresco(ANativeWindow *w) {
    if (!w) return;
    /* ANativeWindow_setFrameRate existe desde API 30; se resuelve por dlsym
     * para seguir compilando contra minSdk 24. */
    static int buscado = 0;
    static int32_t (*fijar_tasa)(ANativeWindow *, float, int8_t) = NULL;
    if (!buscado) {
        buscado = 1;
        void *lib = dlopen("libandroid.so", RTLD_LAZY | RTLD_LOCAL);
        if (lib) {
            fijar_tasa = (int32_t (*)(ANativeWindow *, float, int8_t))
                dlsym(lib, "ANativeWindow_setFrameRate");
        }
    }
    if (fijar_tasa) (void)fijar_tasa(w, 120.0f, 0);
}

static void forja_android_preparar_superficie(struct ANativeWindow *w) {
    if (!w) return;
    int32_t ww = ANativeWindow_getWidth(w);
    int32_t wh = ANativeWindow_getHeight(w);
    if (ww > 0 && wh > 0) {
        ANativeWindow_setBuffersGeometry(w, ww, wh, WINDOW_FORMAT_RGBA_8888);
        forja_android_pedir_refresco(w);
    }
    forja_ui.prev_valido = 0;
}

static void forja_android_salir_app(void) {
    JNIEnv *env = forja_jni_env();
    if (!env) return;
    if ((*env)->PushLocalFrame(env, 16) == 0) {
        jclass cls = forja_puente_clase(env);
        if (cls) {
            jmethodID mid = (*env)->GetStaticMethodID(env, cls, "salir",
                "(Landroid/app/Activity;)V");
            if (mid) {
                jobject act = forja_jni_actividad(env);
                (*env)->CallStaticVoidMethod(env, cls, mid, act);
            }
        }
        (*env)->PopLocalFrame(env, NULL);
    }
}

static void forja_android_on_cmd(struct android_app *app, int32_t cmd) {
    if (cmd == APP_CMD_INIT_WINDOW) {
        forja_android_win = app->window;
        forja_android_preparar_superficie(forja_android_win);
        forja_android_inmersivo();
    } else if (cmd == APP_CMD_TERM_WINDOW) {
        forja_android_win = NULL;
        forja_ui.prev_valido = 0;
    } else if (cmd == APP_CMD_PAUSE || cmd == APP_CMD_STOP) {
        forja_android_pausado = 1;
        forja_android_resumido = 0;
    } else if (cmd == APP_CMD_RESUME) {
        forja_android_pausado = 0;
        forja_android_resumido = 1;
        forja_ui.prev_valido = 0;
        forja_android_refresco_max();
    } else if (cmd == APP_CMD_START) {
        forja_android_pausado = 0;
    } else if (cmd == APP_CMD_GAINED_FOCUS) {
        forja_android_con_foco = 1;
        forja_ui.prev_valido = 0;
    } else if (cmd == APP_CMD_LOST_FOCUS) {
        forja_android_con_foco = 0;
    } else if (cmd == APP_CMD_CONFIG_CHANGED) {
        forja_android_escala = forja_android_densidad_actual();
        forja_android_reconfigurar = 1;
        forja_ui.prev_valido = 0;
    } else if (cmd == APP_CMD_WINDOW_RESIZED || cmd == APP_CMD_CONTENT_RECT_CHANGED
               || cmd == APP_CMD_WINDOW_REDRAW_NEEDED) {
        forja_ui.prev_valido = 0;
    } else if (cmd == APP_CMD_DESTROY) {
        forja_ui.cerrada = 1;
    }
}

static int32_t forja_android_on_input(struct android_app *app, AInputEvent *ev) {
    (void)app;
    int32_t tipo = AInputEvent_getType(ev);
    if (tipo == AINPUT_EVENT_TYPE_MOTION) {
        int32_t accion = AMotionEvent_getAction(ev) & AMOTION_EVENT_ACTION_MASK;
        float rx = AMotionEvent_getX(ev, 0);
        float ry = AMotionEvent_getY(ev, 0);
        double esx = forja_ui.escala_x > 0.0 ? forja_ui.escala_x : 1.0;
        double esy = forja_ui.escala_y > 0.0 ? forja_ui.escala_y : 1.0;
        forja_ui.mx = (double)rx / esx;
        forja_ui.my = (double)ry / esy;
        if (accion == AMOTION_EVENT_ACTION_DOWN) {
            forja_ui.pulsado = 1;
            forja_ui.recien_pulsado = 1;
        } else if (accion == AMOTION_EVENT_ACTION_UP) {
            forja_ui.pulsado = 0;
            forja_ui.recien_soltado = 1;
        } else if (accion == AMOTION_EVENT_ACTION_CANCEL) {
            forja_ui.pulsado = 0;
        }
        return 1;
    }
    if (tipo == AINPUT_EVENT_TYPE_KEY) {
        if (AKeyEvent_getAction(ev) == AKEY_EVENT_ACTION_DOWN) {
            int32_t kc = AKeyEvent_getKeyCode(ev);
            if (kc == AKEYCODE_BACK) {
                forja_ui.atras_ui++;
                return 1;
            }
            int ch = 0;
            int meta = AKeyEvent_getMetaState(ev);
            if (meta & AMETA_CTRL_ON) {
                if (kc == AKEYCODE_Z) forja_ui.atajo_ui = 1;
                else if (kc == AKEYCODE_Y) forja_ui.atajo_ui = 2;
                return 1;
            }
            if (kc == AKEYCODE_DEL) ch = 8;
            else if (kc == AKEYCODE_ENTER) ch = 13;
            else if (kc == AKEYCODE_SPACE) ch = 32;
            else if (kc >= AKEYCODE_0 && kc <= AKEYCODE_9) {
                ch = '0' + (kc - AKEYCODE_0);
            } else if (kc >= AKEYCODE_A && kc <= AKEYCODE_Z) {
                ch = 'a' + (kc - AKEYCODE_A);
                if (AKeyEvent_getMetaState(ev) & AMETA_SHIFT_ON) ch -= 32;
            } else if (kc == AKEYCODE_COMMA) ch = ',';
            else if (kc == AKEYCODE_PERIOD) ch = '.';
            else if (kc == AKEYCODE_MINUS) ch = '-';
            else if (kc == AKEYCODE_PLUS) ch = '+';
            else if (kc == AKEYCODE_SLASH) ch = '/';
            else if (kc == AKEYCODE_STAR) ch = '*';
            if (ch && forja_ui.teclas_n < FORJA_UI_MAX_TECLAS) {
                forja_ui.teclas[forja_ui.teclas_n++] = ch;
            }
        }
        return 1;
    }
    return 0;
}

/* Atiende eventos pendientes del looper (APP_CMD_PAUSE/RESUME, etc.) sin
 * bloquear. Se llama desde el hilo de android_main mientras Java espera un
 * resultado de Activity (cámara/QR) para que el hilo principal no se quede
 * bloqueado en el glue de NativeActivity. */
void forja_android_bombear_rapido(void) {
    if (!forja_android_app) return;
    if (!pthread_equal(pthread_self(), forja_android_hilo_principal)) return;
    for (;;) {
        int events = 0;
        void *datos = NULL;
        int ident = ALooper_pollOnce(0, NULL, &events, &datos);
        if (ident < 0) break;
        if (datos) {
            struct android_poll_source *src = (struct android_poll_source *)datos;
            if (src->process) src->process(forja_android_app, src);
        }
    }
}

void forja_jni_bombear_nativo(void) { forja_android_bombear_rapido(); }

/* Procesa los comandos iniciales de NativeActivity antes de ejecutar el
 * script: el hilo principal queda bloqueado en set_window/set_input_queue del
 * glue esperando que android_main los atienda; sin esto, los Handler.post de
 * Java (ForjaPuente) nunca corren si el script no llama a ui.iniciar(). */
void forja_android_procesar_inicio(void) {
    if (!forja_android_app) return;
    int intentos = 0;
    while (!forja_android_app->destroyRequested
           && (!forja_android_app->window || !forja_android_app->inputQueue
               || !forja_android_resumido || !forja_android_con_foco)
           && intentos < 50) {
        int events = 0;
        void *datos = NULL;
        int ident = ALooper_pollOnce(100, NULL, &events, &datos);
        if (ident >= 0 && datos) {
            struct android_poll_source *src = (struct android_poll_source *)datos;
            if (src->process) src->process(forja_android_app, src);
        }
        intentos++;
    }
    for (;;) {
        int events = 0;
        void *datos = NULL;
        int ident = ALooper_pollOnce(0, NULL, &events, &datos);
        if (ident < 0) break;
        if (datos) {
            struct android_poll_source *src = (struct android_poll_source *)datos;
            if (src->process) src->process(forja_android_app, src);
        }
    }
}

static int forja_android_crear_ventana_impl(void) {
    if (!forja_android_app) return 0;
    int intentos = 0;
    while ((!forja_android_app->window || forja_android_app->destroyRequested)
           && !forja_android_app->destroyRequested) {
        int events = 0;
        void *datos = NULL;
        int ident = ALooper_pollOnce(100, NULL, &events, &datos);
        if (ident >= 0 && datos) {
            struct android_poll_source *src = (struct android_poll_source *)datos;
            if (src->process) src->process(forja_android_app, src);
        }
        if (++intentos > 80) { /* 8 s sin superficie: no colgar la app */
            forja_android_log("sin ventana ANativeWindow tras 8 s");
            return 0;
        }
    }
    if (!forja_android_app->window || forja_android_app->destroyRequested) return 0;
    ANativeActivity *act = forja_android_app->activity;
    double escala = forja_android_densidad_actual();
    forja_android_escala = escala;
    forja_android_win = forja_android_app->window;
    int pw = (int)ANativeWindow_getWidth(forja_android_win);
    int ph = (int)ANativeWindow_getHeight(forja_android_win);
    if (pw < 1) pw = (int)(forja_ui.ancho * escala);
    if (ph < 1) ph = (int)(forja_ui.alto * escala);
    /* Render a resolución nativa exacta (pw x ph) y dejar que el layout siga
     * trabajando en unidades lógicas/dp. */
    forja_ui_redimensionar_android(pw, ph, escala);
    forja_ui.con_ventana = 1;
    forja_ui.ventana = forja_android_win;
    (void)act;
    forja_android_inmersivo();
    forja_android_pedir_refresco(forja_android_win);
    forja_android_refresco_max();
    return 1;
}

static void forja_android_redimensionar_impl(int64_t nw, int64_t nh) {
    if (forja_android_win) {
        ANativeWindow_setBuffersGeometry(forja_android_win, (int32_t)nw, (int32_t)nh,
                                         WINDOW_FORMAT_RGBA_8888);
    }
}

static void forja_android_bombear_impl(void) {
    if (!forja_android_app) return;
    /* En pausa o sin superficie se duerme en el looper (0% CPU) hasta que la
     * Activity vuelva o se destruya. */
    if (forja_android_pausado || !forja_android_app->window) {
        while (!forja_ui.cerrada
               && (forja_android_pausado || !forja_android_app->window)) {
            int events = 0;
            void *datos = NULL;
            int ident = ALooper_pollOnce(-1, NULL, &events, &datos);
            if (ident >= 0 && datos) {
                struct android_poll_source *src = (struct android_poll_source *)datos;
                if (src->process) src->process(forja_android_app, src);
            }
            if (forja_android_app->destroyRequested) forja_ui.cerrada = 1;
        }
    }
    int primero = 1;
    for (;;) {
        int events = 0;
        void *datos = NULL;
        int espera = primero ? forja_ui_timeout_ms() : 0;
        int ident = ALooper_pollOnce(espera, NULL, &events, &datos);
        primero = 0;
        if (ident < 0) break;
        if (datos) {
            struct android_poll_source *src = (struct android_poll_source *)datos;
            if (src->process) src->process(forja_android_app, src);
        }
    }
    if (forja_android_app->destroyRequested) forja_ui.cerrada = 1;
    if (!forja_android_win && forja_android_app->window) {
        forja_android_win = forja_android_app->window;
        forja_android_preparar_superficie(forja_android_win);
        forja_android_inmersivo();
    }
    if (forja_android_win) {
        int pw = (int)ANativeWindow_getWidth(forja_android_win);
        int ph = (int)ANativeWindow_getHeight(forja_android_win);
        if (pw > 0 && ph > 0
            && (forja_android_reconfigurar
                || pw != forja_ui.ancho_px || ph != forja_ui.alto_px)) {
            if (forja_android_reconfigurar) {
                forja_android_escala = forja_android_densidad_actual();
                forja_android_reconfigurar = 0;
            }
            double esc = forja_android_escala > 0.0 ? forja_android_escala : 1.0;
            forja_ui_redimensionar_android(pw, ph, esc);
        }
    }
    /* Teclado virtual: al enfocar un campo se pide el IME. */
    if (forja_android_app->activity) {
        if (forja_ui.foco_widget != forja_android_foco_prev
            || forja_ui.teclado_pedido != forja_android_teclado_pedido_prev) {
            forja_android_teclado(forja_ui.foco_widget != 0);
            forja_android_foco_prev = forja_ui.foco_widget;
            forja_android_teclado_pedido_prev = forja_ui.teclado_pedido;
        }
    }
}

static inline void forja_rgba_fila(const uint32_t *src, uint32_t *dst, int n) {
    int x = 0;
#if defined(__ARM_NEON) || defined(__aarch64__)
    const uint32x4_t m_lo = vdupq_n_u32(0x000000FFu);
    const uint32x4_t m_hi = vdupq_n_u32(0x00FF0000u);
    const uint32x4_t m_g  = vdupq_n_u32(0x0000FF00u);
    const uint32x4_t m_a  = vdupq_n_u32(0xFF000000u);
    for (; x + 4 <= n; x += 4) {
        uint32x4_t c = vld1q_u32(src + x);
        uint32x4_t r = vorrq_u32(vshlq_n_u32(vandq_u32(c, m_lo), 16),
                                 vshrq_n_u32(vandq_u32(c, m_hi), 16));
        uint32x4_t out = vorrq_u32(vorrq_u32(r, vandq_u32(c, m_g)), m_a);
        vst1q_u32(dst + x, out);
    }
#endif
    for (; x < n; x++) {
        uint32_t c = src[x];
        dst[x] = ((c & 0xFFu) << 16) | (c & 0x0000FF00u)
               | ((c >> 16) & 0xFFu) | 0xFF000000u;
    }
}

static void forja_android_presentar_impl(int x0, int y0, int x1, int y1) {
    (void)x0; (void)y0; (void)x1; (void)y1;
    if (!forja_android_win || !forja_ui.datos) return;
    ANativeWindow_Buffer buf;
    if (ANativeWindow_lock(forja_android_win, &buf, NULL) != 0) return;
    if (buf.format == WINDOW_FORMAT_RGBA_8888 && buf.bits && buf.width > 0 && buf.height > 0) {
        int sw = (int)forja_ui.ancho_px, sh = (int)forja_ui.alto_px;
        double sx = (double)buf.width / (double)(sw > 0 ? sw : 1);
        double sy = (double)buf.height / (double)(sh > 0 ? sh : 1);
        uint32_t *src = (uint32_t *)forja_ui.datos;
        uint32_t *dst = (uint32_t *)buf.bits;
        if (sw == buf.width && sh == buf.height) {
            for (int y = 0; y < sh; y++) {
                forja_rgba_fila(src + (size_t)y * (size_t)sw,
                                dst + (size_t)y * (size_t)buf.stride, sw);
            }
        } else {
            for (int y = 0; y < buf.height; y++) {
                int syi = (int)((double)y / sy);
                if (syi >= sh) syi = sh - 1;
                uint32_t *df = dst + (size_t)y * (size_t)buf.stride;
                const uint32_t *sf = src + (size_t)syi * (size_t)sw;
                for (int x = 0; x < buf.width; x++) {
                    int sxi = (int)((double)x / sx);
                    if (sxi >= sw) sxi = sw - 1;
                    uint32_t c = sf[sxi];
                    df[x] = ((c & 0xFFu) << 16) | (c & 0x0000FF00u)
                          | ((c >> 16) & 0xFFu) | 0xFF000000u;
                }
            }
        }
    }
    ANativeWindow_unlockAndPost(forja_android_win);
}

static void forja_android_cerrar_impl(void) {
    if (forja_android_app && forja_android_app->activity) {
        forja_android_teclado(0);
    }
    if (forja_android_win) ANativeWindow_setBuffersGeometry(forja_android_win, 0, 0, 0);
    forja_android_win = NULL;
    forja_ui.con_ventana = 0;
}

extern void forja_gui_rt_android_ejecutar(void);

void android_main(struct android_app *app) {
    forja_android_hilo_principal = pthread_self();
    forja_android_app = app;
    app->userData = NULL;
    app->onAppCmd = forja_android_on_cmd;
    app->onInputEvent = forja_android_on_input;
    forja_gui_rt_android_ejecutar();
    if (forja_android_app && forja_android_app->activity) {
        forja_android_salir_app();
        ANativeActivity_finish(forja_android_app->activity);
    }
}

#ifdef __ANDROID__
/* Pedido de volver atrás desde `ForjaActivity.onBackPressed()`. */
void forja_android_atras_impl(void) {
    forja_ui.atras_ui++;
}

/* Alto de la barra de navegación del sistema (px): el contenido se dibuja
 * arriba de ella y la franja inferior queda para los botones del sistema. */
void forja_android_margen_inferior_impl(int px) {
    forja_ui_margen_inferior_px = px > 0 ? (int)px : 0;
    forja_android_reconfigurar = 1;
}

void forja_android_tema_sistema_impl(int oscuro) {
    forja_ui_tema_sistema_fijar(oscuro);
}

void forja_android_insets_impl(int sup, int inf, int teclado) {
    if (sup < 0) sup = 0;
    if (inf < 0) inf = 0;
    if (teclado < 0) teclado = 0;
    int total_inf = teclado > inf ? teclado : inf;
    if (forja_ui_margen_superior_px == sup && forja_ui_margen_inferior_px == total_inf
        && forja_ui_margen_teclado_px == teclado) return;
    forja_ui_margen_superior_px = sup;
    forja_ui_margen_inferior_px = total_inf;
    forja_ui_margen_teclado_px = teclado;
    forja_android_reconfigurar = 1;
}

#endif

/* ── JNI: API Java/Kotlin `com.forja.ForjaRuntime` ─────────────────────── */

extern char *forja_gui_rt_version(void);
extern void forja_gui_rt_liberar_texto(char *p);
extern char *forja_gui_rt_ejecutar_texto(const char *fuente, const char *raiz);
extern unsigned char *forja_gui_rt_compilar_bytecode(const char *fuente, const char *raiz,
                                                     size_t *largo);
extern void forja_gui_rt_liberar_bytes(unsigned char *p, size_t largo);
extern char *forja_gui_rt_ejecutar_bytecode(const unsigned char *datos, size_t largo);

jstring forja_jni_version(JNIEnv *env, jclass cls) {
    (void)cls;
    char *v = forja_gui_rt_version();
    jstring js = forja_jni_str(env, v ? v : "forja-gui-rt");
    if (v) forja_gui_rt_liberar_texto(v);
    return js;
}

jstring forja_jni_ejecutar(
    JNIEnv *env, jclass cls, jstring jfuente, jstring jraiz) {
    (void)cls;
    char *fuente = forja_jni_a_c(env, jfuente);
    char *raiz = forja_jni_a_c(env, jraiz);
    char *res = forja_gui_rt_ejecutar_texto(fuente ? fuente : "", raiz ? raiz : "");
    jstring js = forja_jni_str(env, res ? res : "ERR\nsin respuesta");
    if (res) forja_gui_rt_liberar_texto(res);
    free(fuente);
    free(raiz);
    return js;
}

jbyteArray forja_jni_compilar(
    JNIEnv *env, jclass cls, jstring jfuente, jstring jraiz) {
    (void)cls;
    char *fuente = forja_jni_a_c(env, jfuente);
    char *raiz = forja_jni_a_c(env, jraiz);
    size_t largo = 0;
    unsigned char *datos = forja_gui_rt_compilar_bytecode(
        fuente ? fuente : "", raiz ? raiz : "", &largo);
    free(fuente);
    free(raiz);
    jbyteArray arr = (*env)->NewByteArray(env, (jsize)(datos ? largo : 0));
    if (arr && datos && largo > 0) {
        (*env)->SetByteArrayRegion(env, arr, 0, (jsize)largo, (const jbyte *)datos);
    }
    if (datos) forja_gui_rt_liberar_bytes(datos, largo);
    return arr;
}

jstring forja_jni_ejecutar_bytecode(
    JNIEnv *env, jclass cls, jbyteArray jdatos) {
    (void)cls;
    jsize n = jdatos ? (*env)->GetArrayLength(env, jdatos) : 0;
    char *res = NULL;
    if (n > 0) {
        jbyte *bytes = (*env)->GetByteArrayElements(env, jdatos, NULL);
        if (bytes) {
            res = forja_gui_rt_ejecutar_bytecode((const unsigned char *)bytes, (size_t)n);
            (*env)->ReleaseByteArrayElements(env, jdatos, bytes, JNI_ABORT);
        }
    }
    if (!res) res = forja_gui_rt_ejecutar_bytecode(NULL, 0);
    jstring js = forja_jni_str(env, res ? res : "ERR\nsin respuesta");
    if (res) forja_gui_rt_liberar_texto(res);
    return js;
}


extern void *forja_gui_rt_sesion_crear(void);
extern void forja_gui_rt_sesion_destruir(void *p);
extern void forja_gui_rt_sesion_reset(void *p);
extern char *forja_gui_rt_sesion_ejecutar(void *p, const char *fuente, const char *raiz);
extern char *forja_gui_rt_sesion_evaluar(void *p, const char *expr);
extern unsigned char *forja_gui_rt_sesion_compilar(void *p, const char *fuente,
                                                   const char *raiz, size_t *largo);
extern char *forja_gui_rt_sesion_ejecutar_bytecode(void *p, const unsigned char *datos,
                                                   size_t largo);
extern void forja_gui_rt_configurar_entrada(int activa);

void *forja_jni_nuevo_string(JNIEnv *env, const char *s) {
    return (void *)forja_jni_str(env, s ? s : "");
}

static JNIEnv *forja_jni_env_global(void) {
    if (!forja_jvm_global) return NULL;
    JNIEnv *env = NULL;
    jint r = (*forja_jvm_global)->GetEnv(forja_jvm_global, (void **)&env, JNI_VERSION_1_6);
    if (r == JNI_EDETACHED) {
        if ((*forja_jvm_global)->AttachCurrentThread(forja_jvm_global, &env, NULL) != JNI_OK) {
            return NULL;
        }
    } else if (r != JNI_OK) {
        return NULL;
    }
    return env;
}

void forja_jni_guardar_vm(JNIEnv *env) {
    if (env && !forja_jvm_global) {
        (*env)->GetJavaVM(env, &forja_jvm_global);
    }
}

char *forja_jni_leer_entrada(void) {
    JNIEnv *env = forja_jni_env_global();
    if (!env || !forja_input_supplier) return NULL;
    char *resultado = NULL;
    if ((*env)->PushLocalFrame(env, 16) == 0) {
        jclass cls = (*env)->GetObjectClass(env, forja_input_supplier);
        jmethodID get = (*env)->GetMethodID(env, cls, "get", "()Ljava/lang/Object;");
        if (get) {
            jobject obj = (*env)->CallObjectMethod(env, forja_input_supplier, get);
            if (obj) {
                jclass oc = (*env)->GetObjectClass(env, obj);
                jmethodID tostr = (*env)->GetMethodID(env, oc, "toString", "()Ljava/lang/String;");
                if (tostr) {
                    jstring js = (jstring)(*env)->CallObjectMethod(env, obj, tostr);
                    if (js) resultado = forja_jni_a_c(env, js);
                }
            }
        }
        (*env)->PopLocalFrame(env, NULL);
    }
    return resultado;
}

void forja_android_liberar_cadena(char *p) {
    free(p);
}

void forja_jni_emitir_salida(const char *linea) {
    JNIEnv *env = forja_jni_env_global();
    if (!env || !forja_output_consumer) return;
    if ((*env)->PushLocalFrame(env, 16) == 0) {
        jclass cls = (*env)->GetObjectClass(env, forja_output_consumer);
        jmethodID accept = (*env)->GetMethodID(env, cls, "accept", "(Ljava/lang/Object;)V");
        if (accept) {
            jstring js = forja_jni_str(env, linea ? linea : "");
            (*env)->CallVoidMethod(env, forja_output_consumer, accept, js);
        }
        (*env)->PopLocalFrame(env, NULL);
    }
}

void forja_jni_set_input_callback(JNIEnv *env, jobject supplier) {
    forja_jni_guardar_vm(env);
    if (forja_input_supplier) {
        (*env)->DeleteGlobalRef(env, forja_input_supplier);
        forja_input_supplier = NULL;
    }
    if (supplier) forja_input_supplier = (*env)->NewGlobalRef(env, supplier);
    forja_gui_rt_configurar_entrada(supplier != NULL ? 1 : 0);
}

void forja_jni_set_output_callback(JNIEnv *env, jobject consumer) {
    forja_jni_guardar_vm(env);
    if (forja_output_consumer) {
        (*env)->DeleteGlobalRef(env, forja_output_consumer);
        forja_output_consumer = NULL;
    }
    if (consumer) forja_output_consumer = (*env)->NewGlobalRef(env, consumer);
}

long forja_jni_crear_sesion(JNIEnv *env) {
    forja_jni_guardar_vm(env);
    return (long)(intptr_t)forja_gui_rt_sesion_crear();
}

void forja_jni_destruir_sesion(long h) {
    forja_gui_rt_sesion_destruir((void *)(intptr_t)h);
}

void forja_jni_reset_sesion(long h) {
    forja_gui_rt_sesion_reset((void *)(intptr_t)h);
}

char *forja_jni_ejecutar_sesion(JNIEnv *env, long h, jstring fuente, jstring raiz) {
    forja_jni_guardar_vm(env);
    char *f = forja_jni_a_c(env, fuente);
    char *r = forja_jni_a_c(env, raiz);
    char *res = forja_gui_rt_sesion_ejecutar((void *)(intptr_t)h, f ? f : "", r ? r : "");
    free(f);
    free(r);
    return res;
}

char *forja_jni_evaluar_sesion(JNIEnv *env, long h, jstring expr) {
    forja_jni_guardar_vm(env);
    char *e = forja_jni_a_c(env, expr);
    char *res = forja_gui_rt_sesion_evaluar((void *)(intptr_t)h, e ? e : "");
    free(e);
    return res;
}

jbyteArray forja_jni_compilar_sesion(JNIEnv *env, long h, jstring fuente, jstring raiz) {
    forja_jni_guardar_vm(env);
    char *f = forja_jni_a_c(env, fuente);
    char *r = forja_jni_a_c(env, raiz);
    size_t largo = 0;
    unsigned char *datos = forja_gui_rt_sesion_compilar(
        (void *)(intptr_t)h, f ? f : "", r ? r : "", &largo);
    free(f);
    free(r);
    jbyteArray arr = (*env)->NewByteArray(env, (jsize)(datos ? largo : 0));
    if (arr && datos && largo > 0) {
        (*env)->SetByteArrayRegion(env, arr, 0, (jsize)largo, (const jbyte *)datos);
    }
    if (datos) forja_gui_rt_liberar_bytes(datos, largo);
    return arr;
}

char *forja_jni_ejecutar_bytecode_sesion(JNIEnv *env, long h, jbyteArray jdatos) {
    forja_jni_guardar_vm(env);
    jsize n = jdatos ? (*env)->GetArrayLength(env, jdatos) : 0;
    char *res = NULL;
    if (n > 0) {
        jbyte *bytes = (*env)->GetByteArrayElements(env, jdatos, NULL);
        if (bytes) {
            res = forja_gui_rt_sesion_ejecutar_bytecode(
                (void *)(intptr_t)h, (const unsigned char *)bytes, (size_t)n);
            (*env)->ReleaseByteArrayElements(env, jdatos, bytes, JNI_ABORT);
        }
    }
    if (!res) res = forja_gui_rt_sesion_ejecutar_bytecode(
        (void *)(intptr_t)h, NULL, 0);
    return res;
}

#endif /* __ANDROID__ */
