//! Primitivas del runtime nativo probadas sin pasar por el lowering: se compila
//! `runtime.c` con un `main` en C (el `unir()` de hilos lo cubre `llvm_backend`).

use std::path::PathBuf;
use std::process::Command;

fn hay_clang() -> bool {
    Command::new("clang")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn compilar_y_ejecutar(controlador: &str) -> Option<String> {
    if !hay_clang() {
        return None;
    }
    // El reloj del sistema tiene granularidad de milisegundos en Windows: dos
    // tests en paralelo compartian directorio y se pisaban el `main.c`.
    static CONTADOR: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = CONTADOR.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let directorio: PathBuf =
        std::env::temp_dir().join(format!("forja_rt_test_{}_{}", std::process::id(), n));
    std::fs::create_dir_all(&directorio).expect("dir temporal");
    let rt = directorio.join(if cfg!(target_os = "macos") {
        "forja_rt.m"
    } else {
        "forja_rt.c"
    });
    let main = directorio.join("main.c");
    let exe = directorio.join(if cfg!(windows) { "main.exe" } else { "main" });
    std::fs::write(&rt, forja::backend_llvm::RUNTIME_C).expect("escribir runtime");
    std::fs::write(&main, controlador).expect("escribir driver");
    let mut cmd = Command::new("clang");
    cmd.args(["-O1", "-w", "-o"]).arg(&exe).arg(&main).arg(&rt);
    // winsock/GDI (`runtime.c`/`ui.c`) no están en la libc de Windows.
    if cfg!(windows) {
        cmd.arg("-lws2_32");
        cmd.arg("-lgdi32");
        cmd.arg("-luser32");
    } else if cfg!(target_os = "linux") {
        cmd.args(["-lm", "-l:libX11.so.6", "-pthread", "-ldl"]);
    } else if cfg!(target_os = "macos") {
        cmd.args([
            "-framework",
            "Cocoa",
            "-framework",
            "CoreGraphics",
            "-framework",
            "CoreFoundation",
            "-framework",
            "Security",
        ]);
    } else {
        cmd.arg("-lm").arg("-pthread");
    }
    let salida = cmd.output().expect("clang");
    assert!(
        salida.status.success(),
        "clang falló:\n{}",
        String::from_utf8_lossy(&salida.stderr)
    );
    let salida = Command::new(&exe).output().expect("ejecutar");
    assert!(
        salida.status.success(),
        "el binario salió con {:?}",
        salida.status
    );
    Some(String::from_utf8_lossy(&salida.stdout).to_string())
}

/* El registro de tags ya no guarda un alta por texto: los de la arena se
 * reconocen por rango. Los dos caminos (arena y pedido grande) y el escalar. */
const CONTROLADOR_TAGS: &str = r#"
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
char *forja_concat(const char *a, const char *b);
int64_t forja_longitud_dinamica(void *v);
int64_t forja_tag(void *p);

int main(void) {
    char *t = forja_concat("hola", " mundo");
    /* 300 KB + 300 KB: por encima del umbral de arena, va al registro. */
    char *grande = (char *)calloc(300001, 1);
    memset(grande, 'x', 300000);
    char *g = forja_concat(grande, grande);
    printf("%lld %lld %lld %lld %lld\n",
           (long long)forja_longitud_dinamica(t),
           (long long)forja_longitud_dinamica(g),
           (long long)forja_longitud_dinamica((void *)(intptr_t)6),
           (long long)forja_tag(t),
           (long long)forja_tag((void *)(intptr_t)6));
    return 0;
}
"#;

#[test]
fn el_tag_distingue_textos_de_escalares() {
    let Some(salida) = compilar_y_ejecutar(CONTROLADOR_TAGS) else {
        return;
    };
    // longitud 10 (arena) · 600000 (registro) · 0 (escalar) · tag 1 · tag 0
    assert_eq!(salida.trim(), "10 600000 0 1 0");
}

/* `a + b` sobre arreglos: concatenación de casillas (las de texto viajan como
 * puntero, con el `tipo` del arreglo para que `escribir` sepa imprimirlas). */
const CONTROLADOR_CONCAT: &str = r#"
#include <stdint.h>
#include <stdio.h>
void *forja_arreglo_nuevo(int64_t n, int64_t tipo);
void forja_arreglo_fijar(void *a, int64_t i, int64_t v, int64_t tag);
void *forja_arreglo_concat(void *a, void *b);
int64_t forja_arreglo_obtener(void *a, int64_t i);
int64_t forja_arreglo_longitud(void *a);
char *forja_arreglo_a_texto(void *a);

int main(void) {
    void *a = forja_arreglo_nuevo(2, 0);
    forja_arreglo_fijar(a, 0, 1, 0);
    forja_arreglo_fijar(a, 1, 2, 0);
    void *b = forja_arreglo_nuevo(1, 0);
    forja_arreglo_fijar(b, 0, 3, 0);
    void *r = forja_arreglo_concat(a, b);
    printf("%lld %lld %lld %s\n",
           (long long)forja_arreglo_longitud(r),
           (long long)forja_arreglo_obtener(r, 0),
           (long long)forja_arreglo_obtener(r, 2),
           forja_arreglo_a_texto(r));
    /* Sin lado izquierdo: se queda con el derecho. */
    void *solo = forja_arreglo_concat(0, b);
    printf("%lld\n", (long long)forja_arreglo_longitud(solo));
    return 0;
}
"#;

#[test]
fn concat_de_arreglos_pega_las_casillas() {
    let Some(salida) = compilar_y_ejecutar(CONTROLADOR_CONCAT) else {
        return;
    };
    assert_eq!(salida.replace("\r\n", "\n").trim(), "3 1 3 [1,2,3]\n1");
}

/* Crecimiento por `empujar`/`reservar`/`fijar` con realloc: conserva datos y
 * tags de casilla más allá de cada realojo y deja huecos `nulo` en `fijar`. */
const CONTROLADOR_CRECER: &str = r#"
#include <stdint.h>
#include <stdio.h>
void *forja_arreglo_nuevo(int64_t n, int64_t tipo);
void forja_empujar_tag(void *a, int64_t v, int64_t tag);
void forja_reservar(void *a, int64_t n);
void forja_arreglo_fijar(void *a, int64_t i, int64_t v, int64_t tag);
int64_t forja_arreglo_obtener(void *a, int64_t i);
int64_t forja_arreglo_longitud(void *a);
void *forja_arreglo_caja(void *a, int64_t i);

int main(void) {
    void *a = forja_arreglo_nuevo(0, 0);
    for (int i = 0; i < 5000; i++) {
        forja_empujar_tag(a, i, (i % 7 == 0) ? 2 : 0);
    }
    int ok = 1;
    for (int i = 0; i < 5000; i++) {
        if (forja_arreglo_obtener(a, i) != i) ok = 0;
        void *caja = forja_arreglo_caja(a, i);
        if ((i % 7 == 0) != (caja != 0)) ok = 0;
    }
    void *b = forja_arreglo_nuevo(0, 0);
    forja_reservar(b, 10000);
    forja_arreglo_fijar(b, 3, 77, 0);
    int hueco_nulo = forja_arreglo_caja(b, 2) != 0;
    int fijado_escalar = forja_arreglo_caja(b, 3) == 0;
    printf("%lld %lld %d %lld %lld %d %d\n",
           (long long)forja_arreglo_longitud(a),
           (long long)forja_arreglo_obtener(a, 4999),
           ok,
           (long long)forja_arreglo_longitud(b),
           (long long)forja_arreglo_obtener(b, 3),
           hueco_nulo,
           fijado_escalar);
    return 0;
}
"#;

/* HTTP/2/HPACK del runtime (`h2.c`): roundtrip de cabeceras con Huffman y
 * formato de `_h2_settings_default`/`_h2_preface`. */
const CONTROLADOR_H2: &str = r#"
#include <stdint.h>
#include <stdio.h>
#include <string.h>
char *forja_h2_preface(void);
char *forja_h2_settings_default(void);
char *forja_hpack_codificar(const char *texto);
char *forja_hpack_decodificar(const char *b64);

static int contiene(const char *s, const char *sub) { return strstr(s, sub) != NULL; }

int main(void) {
    char *pre = forja_h2_preface();
    char *set = forja_h2_settings_default();
    char *b = forja_hpack_codificar(":method|GET|:path|/estado|:scheme|http|x-prueba|valor con espacio");
    char *t = forja_hpack_decodificar(b);
    printf("%d %d %d %d %d %d\n",
           strcmp(pre, "PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n") == 0,
           strncmp(set, "type|4|flags|0|stream_id|0|payload|", strlen("type|4|flags|0|stream_id|0|payload|")) == 0,
           contiene(t, ":method|GET"),
           contiene(t, ":path|/estado"),
           contiene(t, ":scheme|http"),
           contiene(t, "x-prueba|valor con espacio"));
    /* Un bloque literal sin Huffman (0x40 nombre valor) también decodifica. */
    const char *lit = "AAarbolArojo"; /* 0x40 | len5 || 'arbol' | 'rojo' */
    char *t2 = forja_hpack_decodificar("QAVhcmJvbARyb2pv");
    (void)lit;
    printf("%d\n", t2 != NULL && contiene(t2, "arbol|rojo"));
    return 0;
}
"#;

#[test]
fn h2_hpack_y_frames_del_runtime() {
    let Some(salida) = compilar_y_ejecutar(CONTROLADOR_H2) else {
        return;
    };
    assert_eq!(salida.replace("\r\n", "\n").trim(), "1 1 1 1 1 1\n1");
}

#[test]
fn crecimiento_de_arreglo_conserva_casillas_y_tags() {
    let Some(salida) = compilar_y_ejecutar(CONTROLADOR_CRECER) else {
        return;
    };
    assert_eq!(salida.replace("\r\n", "\n").trim(), "5000 4999 1 4 77 1 1");
}

/* Base64 y hex: mismo contrato que la VM (cadena vacía = entrada inválida). */
const CONTROLADOR_CODIFICACION: &str = r#"
#include <stdint.h>
#include <stdio.h>
#include <string.h>
char *forja_base64_codificar(const char *s);
char *forja_base64_decodificar(const char *s);
char *forja_hex_decodificar(const char *s);

int main(void) {
    printf("%s|%s|%s|%s|%s\n",
           forja_base64_codificar("Hola Mundo"),
           forja_base64_decodificar("SG9sYSBNdW5kbw=="),
           forja_base64_decodificar("no-es-base64!"),
           forja_hex_decodificar("486f6c61"),
           forja_hex_decodificar("zz"));
    return 0;
}
"#;

#[test]
fn base64_y_hex_como_la_vm() {
    let Some(salida) = compilar_y_ejecutar(CONTROLADOR_CODIFICACION) else {
        return;
    };
    assert_eq!(
        salida.replace("\r\n", "\n").trim(),
        "SG9sYSBNdW5kbw==|Hola Mundo||Hola|"
    );
}

/* Mapa a texto con el formato de la VM (`{"clave":valor,…}`): claves de texto
 * y enteras, un mapa anidado y un valor de texto. El texto se arma en un buffer
 * de tamaño calculado, así que un cálculo corto truncaría la salida. */
const CONTROLADOR_MAPA_A_TEXTO: &str = r#"
#include <stdint.h>
#include <stdio.h>
#include <string.h>
void *forja_mapa_nuevo(void);
void forja_mapa_fijar_texto(void *m, const char *k, int64_t v, int64_t es_texto);
void forja_mapa_fijar_i64(void *m, int64_t k, int64_t v, int64_t es_texto);
char *forja_mapa_a_texto(void *m);
char *forja_concat(const char *a, const char *b);

int main(void) {
    /* Un texto del runtime: el registro de tags lo reconoce (un literal de C no). */
    char *txt = forja_concat("tex", "to");
    void *sub = forja_mapa_nuevo();
    forja_mapa_fijar_texto(sub, "x", (int64_t)(intptr_t)txt, 1);
    void *m = forja_mapa_nuevo();
    forja_mapa_fijar_texto(m, "a", 1, 0);
    forja_mapa_fijar_i64(m, 7, 70, 0);
    forja_mapa_fijar_texto(m, "sub", (int64_t)(intptr_t)sub, 0);
    char *t = forja_mapa_a_texto(m);
    printf("%lld %d %d %d\n", (long long)strlen(t),
           strstr(t, "\"a\":1") != NULL,
           strstr(t, "\"7\":70") != NULL,
           strstr(t, "\"sub\":{\"x\":texto}") != NULL);
    return 0;
}
"#;

#[test]
fn mapa_a_texto_entra_entero_y_con_el_formato_de_la_vm() {
    let Some(salida) = compilar_y_ejecutar(CONTROLADOR_MAPA_A_TEXTO) else {
        return;
    };
    // `{"7":70,"a":1,"sub":{"x":texto}}` = 32 caracteres (el orden de las
    // claves es el de la tabla, así que se comprueban las tres partes). Las
    // claves van entre comillas y los valores no: igual que la VM.
    assert_eq!(salida.replace("\r\n", "\n").trim(), "32 1 1 1");
}

/* Sockets TCP cliente contra un servidor de loopback del propio test: el handle
 * lo valida la tabla del runtime, `recibir` devuelve lo leído y "" cuando el peer
 * cierra, y el cierre baja `activo`. */
const CONTROLADOR_SOCKET_TCP: &str = r#"
#include <stdint.h>
#include <stdio.h>
#include <string.h>
int64_t forja_socket_tcp_conectar(const char *direccion, int64_t puerto);
int64_t forja_socket_enviar(int64_t handle, const char *datos);
char *forja_socket_recibir(int64_t handle, int64_t tamano);
void forja_socket_cerrar(int64_t handle);
int64_t forja_socket_activo(int64_t handle);
char *forja_socket_direccion_local(int64_t handle);
char *forja_socket_direccion_remota(int64_t handle);

int main(void) {
    int64_t s = forja_socket_tcp_conectar("127.0.0.1", PUERTO);
    printf("%d %d\n", s >= 1, (int)forja_socket_activo(s));
    printf("enviados %lld\n", (long long)forja_socket_enviar(s, "hola\n"));
    printf("leo [%s]\n", forja_socket_recibir(s, 64));
    printf("dirs %d\n", (int)(strlen(forja_socket_direccion_local(s)) > 0 &&
                              strlen(forja_socket_direccion_remota(s)) > 0));
    /* El servidor cerró después de responder: el siguiente `recibir` da "". */
    char *fin = forja_socket_recibir(s, 64);
    printf("fin [%s] %d\n", fin, (int)forja_socket_activo(s));
    forja_socket_cerrar(s);
    printf("cerrado %d\n", (int)forja_socket_activo(s));
    /* Handle fuera de la tabla: -1 sin desreferenciar nada. */
    printf("invalido %lld\n", (long long)forja_socket_enviar(999, "x"));
    return 0;
}
"#;

/// Servidor TCP de loopback de un solo uso: lee una línea, responde y cierra.
fn servidor_tcp_de_una_vez(respuesta: &'static str) -> u16 {
    let escucha = std::net::TcpListener::bind("127.0.0.1:0").expect("escuchar en loopback");
    let puerto = escucha.local_addr().expect("dirección").port();
    std::thread::spawn(move || {
        use std::io::{BufRead, BufReader, Write};
        if let Ok((conexion, _)) = escucha.accept() {
            let mut lector = BufReader::new(conexion.try_clone().expect("clon"));
            let mut linea = String::new();
            let _ = lector.read_line(&mut linea);
            let mut salida = conexion;
            let _ = salida.write_all(respuesta.as_bytes());
        }
    });
    puerto
}

#[test]
fn socket_tcp_conecta_envia_y_recibe() {
    let puerto = servidor_tcp_de_una_vez("adios\n");
    let controlador = CONTROLADOR_SOCKET_TCP.replace("PUERTO", &puerto.to_string());
    let Some(salida) = compilar_y_ejecutar(&controlador) else {
        return;
    };
    assert_eq!(
        salida.replace("\r\n", "\n").trim_end(),
        "1 1\nenviados 5\nleo [adios\n]\ndirs 1\nfin [] 0\ncerrado 0\ninvalido -1"
    );
}

/* UDP: escuchar en un puerto efímero, mandar un datagrama al eco del test y
 * recibir la respuesta. */
const CONTROLADOR_SOCKET_UDP: &str = r#"
#include <stdint.h>
#include <stdio.h>
int64_t forja_socket_udp_escuchar(int64_t puerto);
int64_t forja_socket_udp_enviar(int64_t handle, const char *datos, const char *direccion,
                                int64_t puerto);
char *forja_socket_udp_recibir(int64_t handle, int64_t tamano);
void forja_socket_cerrar(int64_t handle);

int main(void) {
    int64_t s = forja_socket_udp_escuchar(0);
    printf("handle %d\n", s >= 1);
    printf("enviados %lld\n",
           (long long)forja_socket_udp_enviar(s, "ping", "127.0.0.1", PUERTO));
    printf("leo [%s]\n", forja_socket_udp_recibir(s, 64));
    forja_socket_cerrar(s);
    return 0;
}
"#;

#[test]
fn socket_udp_envia_y_recibe() {
    let eco = std::net::UdpSocket::bind("127.0.0.1:0").expect("udp");
    let puerto = eco.local_addr().expect("dirección").port();
    std::thread::spawn(move || {
        let mut buffer = [0u8; 64];
        if let Ok((n, origen)) = eco.recv_from(&mut buffer) {
            let _ = eco.send_to(&buffer[..n], origen);
        }
    });
    let controlador = CONTROLADOR_SOCKET_UDP.replace("PUERTO", &puerto.to_string());
    let Some(salida) = compilar_y_ejecutar(&controlador) else {
        return;
    };
    assert_eq!(
        salida.replace("\r\n", "\n").trim_end(),
        "handle 1\nenviados 4\nleo [ping]"
    );
}
/* ── cripto de `std/crypto` ───────────────────────────────────────────────── */

/* PBKDF2-HMAC-SHA256 con los vectores de siempre (P="password", S="salt") y el
 * hash de contraseña con su formato: `$pbkdf2-sha256$600000$sal$hash`. */
const CONTROLADOR_CRYPTO: &str = r#"
#include <stdint.h>
#include <stdio.h>
#include <string.h>
char *forja_pbkdf2(const char *password, const char *sal, int64_t iteraciones, int64_t largo_dk);
char *forja_hash_password(const char *password);
int64_t forja_verify_password(const char *password, const char *hash);

int main(void) {
    printf("pbkdf2-1 %s\n", forja_pbkdf2("password", "salt", 1, 32));
    printf("pbkdf2-2 %s\n", forja_pbkdf2("password", "salt", 2, 32));
    printf("pbkdf2-4096 %s\n", forja_pbkdf2("password", "salt", 4096, 32));
    printf("pbkdf2-40 %s\n",
           forja_pbkdf2("passwordPASSWORDpassword", "saltSALTsaltSALTsaltSALTsaltSALTsalt",
                        4096, 40));
    /* Con 0 iteraciones hace un solo HMAC, como el `1..iterations` de la VM. */
    printf("pbkdf2-0 %s\n", forja_pbkdf2("password", "salt", 0, 32));
    char *hash = forja_hash_password("secreto-123");
    printf("hash %d %d %d %d\n", (int)strlen(hash) == 119,
           strncmp(hash, "$pbkdf2-sha256$600000$", 22) == 0,
           (int)forja_verify_password("secreto-123", hash),
           (int)!forja_verify_password("otra", hash));
    printf("otro-hash %d\n", (int)forja_verify_password("x", forja_hash_password("x")));
    printf("sin-formato %d %d %d\n", (int)forja_verify_password("x", "no-es-un-hash"),
           (int)forja_verify_password("x", "$pbkdf2-sha256$1$00$0000"),
           (int)forja_verify_password("x", "$pbkdf2-sha256$600000$00zz$00"));
    return 0;
}
"#;

#[test]
fn crypto_pbkdf2_y_password_como_la_vm() {
    let Some(salida) = compilar_y_ejecutar(CONTROLADOR_CRYPTO) else {
        return;
    };
    assert_eq!(
        salida.replace("\r\n", "\n").trim_end(),
        "pbkdf2-1 120fb6cffcf8b32c43e7225256c4f837a86548c92ccc35480805987cb70be17b\n\
         pbkdf2-2 ae4d0c95af6b46d32d0adff928f06dd02a303f8ef3c251dfd6e2d85a95474c43\n\
         pbkdf2-4096 c5e478d59288c841aa530db6845c4c8d962893a001ce4e11a4963873aa98134a\n\
         pbkdf2-40 348c89dbcbd32b2f32d814b8116e84cf2b17347ebc1800181c4e2a1fb8dd53e1c635518c7dac47e9\n\
         pbkdf2-0 120fb6cffcf8b32c43e7225256c4f837a86548c92ccc35480805987cb70be17b\n\
         hash 1 1 1 1\n\
         otro-hash 1\n\
         sin-formato 0 0 0"
    );
}

/* HMAC-SHA256 del RFC 4231 caso 6: la clave (0xaa × 131) no entra en el bloque
 * de 64 bytes, así que se reduce a su SHA-256 antes. Sin esto, esa rama de
 * `forja_hmac_sha256` no la ejercitaba ningún vector. */
const CONTROLADOR_HMAC_RFC4231_6: &str = r#"
#include <stdint.h>
#include <stdio.h>
#include <string.h>

int main(void) {
    unsigned char clave[131];
    memset(clave, 0xaa, sizeof clave);
    const char *datos = "Test Using Larger Than Block-Size Key - Hash Key First";
    unsigned char salida[32];
    forja_hmac_sha256(clave, sizeof clave, (const unsigned char *)datos, strlen(datos), salida);
    printf("%s\n", forja_hex_codificar_bytes(salida, sizeof salida));
    return 0;
}
"#;

#[test]
fn crypto_hmac_con_clave_de_mas_de_64_bytes() {
    let Some(salida) = compilar_incluyendo_runtime(CONTROLADOR_HMAC_RFC4231_6) else {
        return;
    };
    assert_eq!(
        salida.replace("\r\n", "\n").trim_end(),
        "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
    );
}

/* Compila un driver que hace `#include` del `runtime.c` real (una sola unidad de
 * traducción), no de una copia: así puede llamar a las funciones internas
 * (`static`) con bytes binarios, que un `Texto` no puede llevar porque termina
 * en NUL. */
fn compilar_incluyendo_runtime(cuerpo: &str) -> Option<String> {
    if !hay_clang() {
        return None;
    }
    static CONTADOR: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = CONTADOR.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let directorio: PathBuf =
        std::env::temp_dir().join(format!("forja_rt_inc_{}_{}", std::process::id(), n));
    std::fs::create_dir_all(&directorio).expect("dir temporal");
    let runtime = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../src/backend_llvm/runtime.c")
        .canonicalize()
        .expect("runtime.c")
        .to_string_lossy()
        .to_string();
    let main = directorio.join("main.c");
    let exe = directorio.join(if cfg!(windows) { "main.exe" } else { "main" });
    std::fs::write(&main, format!("#include \"{runtime}\"\n{cuerpo}")).expect("escribir driver");
    let mut cmd = Command::new("clang");
    cmd.args(["-O1", "-w", "-o"]).arg(&exe).arg(&main);
    if cfg!(windows) {
        cmd.arg("-lws2_32");
        cmd.arg("-lgdi32");
        cmd.arg("-luser32");
    } else if cfg!(target_os = "macos") {
        cmd.args([
            "-framework",
            "Cocoa",
            "-framework",
            "CoreGraphics",
            "-framework",
            "CoreFoundation",
            "-framework",
            "Security",
        ]);
    } else {
        cmd.arg("-lm").arg("-pthread");
    }
    let salida = cmd.output().expect("clang");
    assert!(
        salida.status.success(),
        "clang falló:\n{}",
        String::from_utf8_lossy(&salida.stderr)
    );
    let corrida = Command::new(&exe).output().expect("ejecutar");
    let _ = std::fs::remove_dir_all(&directorio);
    let mut out = String::from_utf8_lossy(&corrida.stdout).to_string();
    out.push_str(&String::from_utf8_lossy(&corrida.stderr));
    assert!(
        corrida.status.success(),
        "el binario salió con {:?}: {out}",
        corrida.status
    );
    Some(out)
}

/* ChaCha20-Poly1305 con el vector del RFC 8439 §2.8.2 (clave 80..9f y nonce
 * 070000004041424344454647: los dos llevan bytes NUL, así que se llaman las
 * funciones internas y no la nativa que recibe textos). Se comprueba el cifrado
 * y el tag contra el hex del RFC. */
const CONTROLADOR_AEAD_RFC: &str = r#"
#include <stdint.h>
#include <stdio.h>
#include <string.h>

static const unsigned char CLAVE[33] = {
    0x80, 0x81, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x8b, 0x8c, 0x8d, 0x8e,
    0x8f, 0x90, 0x91, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0x9b, 0x9c, 0x9d,
    0x9e, 0x9f, 0x00};
/* 07000000 40414243 44454647, en las 3 palabras little endian del estado. */
static const uint32_t NONCE[3] = {0x00000007u, 0x43424140u, 0x47464544u};
static const unsigned char AD[12] = {0x50, 0x51, 0x52, 0x53, 0xc0, 0xc1,
                                     0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7};
static const char CLARO[] =
    "Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, "
    "sunscreen would be it.";

int main(void) {
    size_t n = strlen(CLARO);
    unsigned char cifrado[128], tag[16];
    forja_chacha20_xor(CLAVE, NONCE, 1, (const unsigned char *)CLARO, n, cifrado);
    forja_aead_tag(CLAVE, NONCE, AD, sizeof AD, cifrado, n, tag);
    unsigned char todo[144];
    memcpy(todo, cifrado, n);
    memcpy(todo + n, tag, sizeof tag);
    printf("%s\n", forja_hex_codificar_bytes(todo, n + sizeof tag));
    /* El mismo texto en claro de vuelta (el XOR es simétrico). */
    unsigned char claro[128];
    forja_chacha20_xor(CLAVE, NONCE, 1, cifrado, n, claro);
    printf("claro %d\n", memcmp(claro, CLARO, n) == 0);
    return 0;
}
"#;

#[test]
fn crypto_aead_con_el_vector_del_rfc_8439() {
    let Some(salida) = compilar_incluyendo_runtime(CONTROLADOR_AEAD_RFC) else {
        return;
    };
    assert_eq!(
        salida.replace("\r\n", "\n").trim_end(),
        "d31a8d34648e60db7b86afbc53ef7ec2a4aded51296e08fea9e2b5a736ee62d63dbea45e8ca9671282fafb\
         69da92728b1a71de0a9e060b2905d6a5b67ecd3b3692ddbd7f2d778b8c9803aee328091b58fab324e4fad6\
         75945585808b4831d7bc3ff4def08e4b7a9de576d26586cec64b61161ae10b594f09e26a7e902ecbd06006\
         91\nclaro 1"
    );
}
