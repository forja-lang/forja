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

fn compilar_y_ejecutar(driver: &str) -> Option<String> {
    if !hay_clang() {
        return None;
    }
    // El reloj del sistema tiene granularidad de milisegundos en Windows: dos
    // tests en paralelo compartian directorio y se pisaban el `main.c`.
    static CONTADOR: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = CONTADOR.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir: PathBuf =
        std::env::temp_dir().join(format!("forja_rt_test_{}_{}", std::process::id(), n));
    std::fs::create_dir_all(&dir).expect("dir temporal");
    let rt = dir.join("forja_rt.c");
    let main = dir.join("main.c");
    let exe = dir.join(if cfg!(windows) { "main.exe" } else { "main" });
    std::fs::write(&rt, forja::backend_llvm::RUNTIME_C).expect("escribir runtime");
    std::fs::write(&main, driver).expect("escribir driver");
    let mut cmd = Command::new("clang");
    cmd.args(["-O1", "-w", "-o"]).arg(&exe).arg(&main).arg(&rt);
    // winsock (`runtime.c`) no está en la libc de Windows.
    if cfg!(windows) {
        cmd.arg("-lws2_32");
    }
    if !cfg!(windows) {
        cmd.arg("-pthread");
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
const DRIVER_TAGS: &str = r#"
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
    let Some(salida) = compilar_y_ejecutar(DRIVER_TAGS) else {
        return;
    };
    // longitud 10 (arena) · 600000 (registro) · 0 (escalar) · tag 1 · tag 0
    assert_eq!(salida.trim(), "10 600000 0 1 0");
}

/* `a + b` sobre arreglos: concatenación de casillas (las de texto viajan como
 * puntero, con el `tipo` del arreglo para que `escribir` sepa imprimirlas). */
const DRIVER_CONCAT: &str = r#"
#include <stdint.h>
#include <stdio.h>
void *forja_arreglo_nuevo(int64_t n, int64_t tipo);
void forja_arreglo_fijar(void *a, int64_t i, int64_t v);
void *forja_arreglo_concat(void *a, void *b);
int64_t forja_arreglo_obtener(void *a, int64_t i);
int64_t forja_arreglo_longitud(void *a);
char *forja_arreglo_a_texto(void *a);

int main(void) {
    void *a = forja_arreglo_nuevo(2, 0);
    forja_arreglo_fijar(a, 0, 1);
    forja_arreglo_fijar(a, 1, 2);
    void *b = forja_arreglo_nuevo(1, 0);
    forja_arreglo_fijar(b, 0, 3);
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
    let Some(salida) = compilar_y_ejecutar(DRIVER_CONCAT) else {
        return;
    };
    assert_eq!(salida.replace("\r\n", "\n").trim(), "3 1 3 [1,2,3]\n1");
}

/* Base64 y hex: mismo contrato que la VM (cadena vacía = entrada inválida). */
const DRIVER_CODIFICACION: &str = r#"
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
    let Some(salida) = compilar_y_ejecutar(DRIVER_CODIFICACION) else {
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
const DRIVER_MAPA_A_TEXTO: &str = r#"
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
    let Some(salida) = compilar_y_ejecutar(DRIVER_MAPA_A_TEXTO) else {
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
const DRIVER_SOCKET_TCP: &str = r#"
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
    let driver = DRIVER_SOCKET_TCP.replace("PUERTO", &puerto.to_string());
    let Some(salida) = compilar_y_ejecutar(&driver) else {
        return;
    };
    assert_eq!(
        salida.replace("\r\n", "\n").trim_end(),
        "1 1\nenviados 5\nleo [adios\n]\ndirs 1\nfin [] 0\ncerrado 0\ninvalido -1"
    );
}

/* UDP: escuchar en un puerto efímero, mandar un datagrama al eco del test y
 * recibir la respuesta. */
const DRIVER_SOCKET_UDP: &str = r#"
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
    let driver = DRIVER_SOCKET_UDP.replace("PUERTO", &puerto.to_string());
    let Some(salida) = compilar_y_ejecutar(&driver) else {
        return;
    };
    assert_eq!(
        salida.replace("\r\n", "\n").trim_end(),
        "handle 1\nenviados 4\nleo [ping]"
    );
}
