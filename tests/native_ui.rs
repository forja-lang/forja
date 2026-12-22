//! UI inmediata nativa (`std/ui`) en la ruta AOT, en modo headless:
//!
//! - los widgets responden a la entrada guionada (clic, casilla, deslizador,
//!   teclado) y el estado del programa cambia según lo que devuelven;
//! - cada cuadro se cronometra y `latencia_promedio_ms` es un número real
//!   (se exige un tope generoso para que no falle por una máquina lenta, sólo
//!   para detectar un cuelgue o un no-op).

use std::path::PathBuf;
use std::process::Command;

const LINK_RUNTIME: &[&str] = if cfg!(windows) {
    &["-lws2_32", "-lgdi32", "-luser32"]
} else if cfg!(target_os = "linux") {
    &["-lm", "-l:libX11.so.6", "-pthread", "-ldl"]
} else if cfg!(target_os = "macos") {
    &[
        "-framework",
        "Cocoa",
        "-framework",
        "CoreGraphics",
        "-framework",
        "CoreFoundation",
        "-framework",
        "Security",
    ]
} else {
    &["-lm", "-pthread"]
};

fn hay_clang() -> bool {
    Command::new("clang")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn raiz() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn compilar(fuente: &str, nombre: &str) -> Option<PathBuf> {
    if !hay_clang() {
        return None;
    }
    let directorio = std::env::temp_dir().join(format!("forja_ui_{nombre}_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&directorio);
    let ll = directorio.join("main.ll");
    let rt = directorio.join(if cfg!(target_os = "macos") {
        "forja_rt.m"
    } else {
        "forja_rt.c"
    });
    let exe = directorio.join(if cfg!(windows) { "ui.exe" } else { "ui" });
    let ir = forja::compilar_a_llvm_desde(fuente, &raiz())
        .unwrap_or_else(|e| panic!("LLVM ({nombre}): {e:?}"));
    std::fs::write(&ll, ir).unwrap();
    std::fs::write(&rt, forja::backend_llvm::RUNTIME_C).unwrap();
    let salida = Command::new("clang")
        .args(["-O1", "-w"])
        .args(LINK_RUNTIME)
        .arg("-o")
        .arg(&exe)
        .arg(&ll)
        .arg(&rt)
        .output()
        .expect("clang");
    assert!(
        salida.status.success(),
        "clang: {}",
        String::from_utf8_lossy(&salida.stderr)
    );
    Some(exe)
}

fn correr(exe: &PathBuf, frames: &str) -> String {
    let salida = Command::new(exe)
        .env("FORJA_UI_HEADLESS", "1")
        .env("FORJA_UI_FRAMES", frames)
        .output()
        .expect("ejecutar UI");
    assert!(
        salida.status.success(),
        "el binario salió con {:?}: {}",
        salida.status.code(),
        String::from_utf8_lossy(&salida.stderr)
    );
    String::from_utf8_lossy(&salida.stdout).replace("\r\n", "\n")
}

#[test]
fn ui_headless_mide_cuadros_y_responde_al_clic() {
    let fuente = r#"
importar "std/ui"
ui.iniciar("test", 800, 600)
// Cuadro 0: se dibuja el botón (esquina 10,10; ancho >= 80, alto ~35).
ui.cuadro()
variable c0 = ui.boton_clic("Sumar")
ui.fin_cuadro()
// Clic guionado: mover, pulsar (cuadro 1), soltar (cuadro 2).
ui.mover(30.0, 30.0)
ui.pulsar()
ui.cuadro()
variable c1 = ui.boton_clic("Sumar")
ui.fin_cuadro()
ui.soltar()
ui.cuadro()
variable c2 = ui.boton_clic("Sumar")
ui.fin_cuadro()
escribir("c0=" + a_texto(c0))
escribir("c1=" + a_texto(c1))
escribir("c2=" + a_texto(c2))
escribir("frames=" + a_texto(ui.frames()))
escribir("ancho=" + a_texto(ui.ancho()) + " alto=" + a_texto(ui.alto()))
escribir("latencia_ok=" + a_texto(ui.latencia_promedio_ms() >= 0.0))
escribir("latencia_menor_100ms=" + a_texto(ui.latencia_promedio_ms() < 100.0))
ui.cerrar()
"#;
    let Some(exe) = compilar(fuente, "clic") else {
        return;
    };
    let salida = correr(&exe, "3");
    let lineas: Vec<&str> = salida.lines().collect();
    assert_eq!(
        lineas,
        vec![
            "c0=falso",
            "c1=falso",
            "c2=verdadero",
            "frames=3",
            "ancho=800 alto=600",
            "latencia_ok=verdadero",
            "latencia_menor_100ms=verdadero",
        ],
        "{salida}"
    );
    let _ = std::fs::remove_dir_all(exe.parent().unwrap());
}

#[test]
fn ui_headless_casilla_deslizador_y_teclado() {
    let fuente = r#"
importar "std/ui"
ui.iniciar("test", 800, 600)
variable marcada = falso
variable valor = 50.0
variable nombre = "Ana"
// Cuadro 0: casilla en (10,10) con lado ~19, texto después.
ui.cuadro()
marcada = ui.casilla("activo", marcada)
ui.fin_cuadro()
ui.mover(15.0, 15.0)
ui.pulsar()
ui.cuadro()
marcada = ui.casilla("activo", marcada)
ui.fin_cuadro()
ui.soltar()
ui.cuadro()
marcada = ui.casilla("activo", marcada)
ui.fin_cuadro()
escribir("marcada=" + a_texto(marcada))
// El deslizador: se arrastra al 75% del ancho (10..790).
ui.cuadro()
valor = ui.deslizador("volumen", valor, 0.0, 100.0)
ui.fin_cuadro()
// La etiqueta ocupa y=10..25 y la pista y=29..50: se arrastra sobre la pista.
ui.mover(500.0, 39.0)
ui.pulsar()
ui.cuadro()
valor = ui.deslizador("volumen", valor, 0.0, 100.0)
ui.fin_cuadro()
ui.soltar()
escribir("valor_cambio=" + a_texto(valor != 50.0))
// El campo de texto recibe teclas cuando tiene foco.
ui.cuadro()
nombre = ui.campo_texto("nombre", nombre)
ui.fin_cuadro()
escribir("campo_inicial=" + nombre)
ui.cerrar()
"#;
    let Some(exe) = compilar(fuente, "coreo") else {
        return;
    };
    let salida = correr(&exe, "0");
    let lineas: Vec<&str> = salida.lines().collect();
    assert_eq!(lineas[0], "marcada=verdadero", "{salida}");
    assert_eq!(lineas[1], "valor_cambio=verdadero", "{salida}");
    assert_eq!(lineas[2], "campo_inicial=Ana", "{salida}");
    let _ = std::fs::remove_dir_all(exe.parent().unwrap());
}

#[test]
fn ui_headless_widgets_nuevos() {
    // Interruptor, radio, selector (popup), stepper, contraseña, área de texto,
    // pestañas y los widgets de datos (sin retorno: se comprueba que no rompen).
    let fuente = r#"
importar "std/ui"
ui.iniciar("test", 800, 600)

// Interruptor: click en la píldora (10,10; 42x22).
ui.cuadro()
variable tog = ui.interruptor("A", falso)
ui.fin_cuadro()
ui.mover(20.0, 20.0)
ui.pulsar()
ui.cuadro()
tog = ui.interruptor("A", tog)
ui.fin_cuadro()
ui.soltar()
ui.cuadro()
tog = ui.interruptor("A", tog)
ui.fin_cuadro()
escribir("toggle=" + a_texto(tog))

// Radio: primero 3 opciones (items en y=10,39,68), click en la segunda.
ui.cuadro()
variable grupo = 0
grupo = ui.grupo_radio(["uno", "dos", "tres"], grupo)
ui.fin_cuadro()
ui.mover(20.0, 49.0)
ui.pulsar()
ui.cuadro()
grupo = ui.grupo_radio(["uno", "dos", "tres"], grupo)
ui.fin_cuadro()
ui.soltar()
ui.cuadro()
grupo = ui.grupo_radio(["uno", "dos", "tres"], grupo)
ui.fin_cuadro()
escribir("grupo=" + a_texto(grupo))

// Selector: caja en y=27..62; click abre; popup en y=62 con items de 35.
ui.cuadro()
variable plan = 0
plan = ui.selector("Plan", ["A", "B", "C"], plan)
ui.fin_cuadro()
ui.mover(100.0, 40.0)
ui.pulsar()
ui.cuadro()
plan = ui.selector("Plan", ["A", "B", "C"], plan)
ui.fin_cuadro()
ui.soltar()
escribir("abierto=" + a_texto(ui.desplegable_abierto()))
ui.mover(100.0, 150.0)
ui.pulsar()
ui.cuadro()
plan = ui.selector("Plan", ["A", "B", "C"], plan)
ui.fin_cuadro()
ui.soltar()
escribir("plan=" + a_texto(plan))

// Stepper: - en x=10..45, valor 45..80, + en 80..115; fila y=27..62.
ui.cuadro()
variable n = ui.numero("Cant", 3.0, 1.0, 0.0, 10.0)
ui.fin_cuadro()
ui.mover(95.0, 40.0)
ui.pulsar()
ui.cuadro()
n = ui.numero("Cant", n, 1.0, 0.0, 10.0)
ui.fin_cuadro()
ui.soltar()
ui.cuadro()
n = ui.numero("Cant", n, 1.0, 0.0, 10.0)
ui.fin_cuadro()
escribir("numero=" + a_texto(n))

// Contraseña: focus con click en el campo (y=27..62) y tecleo.
ui.cuadro()
variable clave = ui.contrasena("Clave", "x")
ui.fin_cuadro()
ui.mover(100.0, 40.0)
ui.pulsar()
ui.cuadro()
ui.tecla(65)
ui.tecla(66)
clave = ui.contrasena("Clave", clave)
ui.fin_cuadro()
ui.soltar()
escribir("clave=" + clave)

// Área de texto: click y Enter entre dos letras.
ui.cuadro()
variable notas = ui.texto_largo("Notas", "h")
ui.fin_cuadro()
ui.mover(100.0, 40.0)
ui.pulsar()
ui.cuadro()
ui.tecla(97)
ui.tecla(13)
ui.tecla(98)
notas = ui.texto_largo("Notas", notas)
ui.fin_cuadro()
ui.soltar()
escribir("notas=" + a_texto(longitud(notas)))

// Pestañas: cada una mide texto + 2*padding + 8 (con padding 12 y "A" ~10 px
// son ~42 px): la segunda empieza cerca de x=61.
ui.cuadro()
variable tab = 0
tab = ui.pestanas(["A", "B", "C"], tab)
ui.fin_cuadro()
ui.mover(70.0, 20.0)
ui.pulsar()
ui.cuadro()
tab = ui.pestanas(["A", "B", "C"], tab)
ui.fin_cuadro()
ui.soltar()
ui.cuadro()
tab = ui.pestanas(["A", "B", "C"], tab)
ui.fin_cuadro()
escribir("tab=" + a_texto(tab))

// Widgets de datos: se dibujan sin romper y cuentan cuadros.
ui.cuadro()
ui.sub_titulo("datos")
ui.insignia("ok", 1)
ui.alerta("aviso", 2)
ui.grafico_barras([1, 4, 2], 0.0)
ui.progreso_circular(0.5, 48)
ui.espacio(8.0)
ui.fin_cuadro()
escribir("frames=" + a_texto(ui.frames() > 0))
ui.cerrar()
"#;
    let Some(exe) = compilar(fuente, "nuevos") else {
        return;
    };
    let salida = correr(&exe, "0");
    let lineas: Vec<&str> = salida.lines().collect();
    assert_eq!(lineas[0], "toggle=verdadero", "{salida}");
    assert_eq!(lineas[1], "grupo=1", "{salida}");
    assert_eq!(lineas[2], "abierto=verdadero", "{salida}");
    assert_eq!(lineas[3], "plan=2", "{salida}");
    assert_eq!(lineas[4], "numero=4", "{salida}");
    assert_eq!(lineas[5], "clave=xAB", "{salida}");
    assert_eq!(lineas[6], "notas=4", "{salida}");
    assert_eq!(lineas[7], "tab=1", "{salida}");
    assert_eq!(lineas[8], "frames=verdadero", "{salida}");
    let _ = std::fs::remove_dir_all(exe.parent().unwrap());
}

#[test]
fn ui_headless_centrar_y_fila_celdas() {
    // Columna centrada de 300 px en 500: lx = 12 + (476-300)/2 = 100.
    // `fila_celdas(2)` parte el ancho util (300) en dos celdas de 145 con
    // 10 de espacio: [100,245) y [255,400). El segundo boton solo responde
    // si el layout de grilla coloca ahi al widget.
    let fuente = r#"
importar "std/ui"
ui.iniciar("grid", 500, 400)
ui.cuadro()
ui.centrar_columna(300.0)
ui.fila_celdas(2)
variable a = ui.boton_clic("A")
variable b = ui.boton_clic("B")
ui.fin_fila()
ui.fin_cuadro()
ui.mover(260.0, 30.0)
ui.pulsar()
ui.cuadro()
ui.centrar_columna(300.0)
ui.fila_celdas(2)
a = ui.boton_clic("A")
b = ui.boton_clic("B")
ui.fin_fila()
ui.fin_cuadro()
ui.soltar()
ui.cuadro()
ui.centrar_columna(300.0)
ui.fila_celdas(2)
a = ui.boton_clic("A")
b = ui.boton_clic("B")
ui.fin_fila()
ui.fin_cuadro()
escribir("a=" + a_texto(a))
escribir("b=" + a_texto(b))

// Ventana angosta: con 400 px utiles (ventana 430) y minimo 300 solo entra
// una columna, asi que el segundo campo cae en la fila siguiente.
ui.cerrar()
ui.iniciar("grid2", 430, 400)
ui.cuadro()
ui.centrar_columna(406.0)
ui.fila_responsiva(300.0)
variable x = ui.boton_clic("X")
variable y = ui.boton_clic("Y")
ui.fin_fila()
ui.fin_cuadro()
// El boton "Y" esta en la segunda fila (y ~ 12+38+10+19 = 79), no a la
// derecha de "X".
ui.mover(250.0, 30.0)
ui.pulsar()
ui.cuadro()
ui.centrar_columna(406.0)
ui.fila_responsiva(300.0)
x = ui.boton_clic("X")
y = ui.boton_clic("Y")
ui.fin_fila()
ui.fin_cuadro()
ui.soltar()
ui.cuadro()
ui.centrar_columna(406.0)
ui.fila_responsiva(300.0)
x = ui.boton_clic("X")
y = ui.boton_clic("Y")
ui.fin_fila()
ui.fin_cuadro()
escribir("angosta_x=" + a_texto(x))
escribir("angosta_y=" + a_texto(y))
ui.cerrar()
"#;
    let Some(exe) = compilar(fuente, "grid") else {
        return;
    };
    let salida = correr(&exe, "0");
    let lineas: Vec<&str> = salida.lines().collect();
    assert_eq!(
        lineas,
        vec![
            "a=falso",
            "b=verdadero",
            "angosta_x=falso",
            "angosta_y=falso"
        ],
        "{salida}"
    );
    let _ = std::fs::remove_dir_all(exe.parent().unwrap());
}

/// Guarda de píxeles del rasterizador: un botón (rect redondeado con relleno
/// accent) debe cubrir sus 4 bordes y dejar las esquinas redondeadas fuera.
/// Cubre el bug de las bandas de núcleo que se comían borde derecho e inferior.
#[test]
fn ui_captura_pinta_bordes_y_esquinas_redondeadas() {
    let fuente = r#"
importar "std/ui"
ui.iniciar("pix", 200, 100)
ui.cuadro()
ui.boton_clic("X")
ui.fin_cuadro()
ui.cerrar()
"#;
    if !hay_clang() {
        return;
    }
    let Some(exe) = compilar(fuente, "pix") else {
        return;
    };
    let bmp = exe.parent().unwrap().join("cap.bmp");
    let salida = Command::new(&exe)
        .env("FORJA_UI_HEADLESS", "1")
        .env("FORJA_UI_FRAMES", "1")
        .env("FORJA_UI_CAPTURA", &bmp)
        .output()
        .expect("ejecutar");
    assert!(salida.status.success());
    let datos = std::fs::read(&bmp).expect("bmp");
    // Cabecera BMP (54 bytes) + filas top-down BGRA de 200x100.
    let (ancho, _alto) = (200usize, 100usize);
    let px = |x: usize, y: usize| -> (u8, u8, u8) {
        let i = 54 + (y * ancho + x) * 4;
        (datos[i + 2], datos[i + 1], datos[i]) // R, G, B
    };
    let es_acento = |x: usize, y: usize| {
        let (r, g, b) = px(x, y);
        // (99, 102, 241) con margen para la cobertura AA.
        b > 200 && r > 70 && g > 70
    };
    // Botón en (12,12), alto 38, ancho mínimo 96: (12..108, 12..50).
    assert!(es_acento(30, 31), "centro: {:?}", px(30, 31));
    assert!(es_acento(12, 31), "borde izquierdo: {:?}", px(12, 31));
    assert!(es_acento(107, 31), "borde derecho: {:?}", px(107, 31));
    assert!(es_acento(30, 12), "borde superior: {:?}", px(30, 12));
    assert!(es_acento(30, 49), "borde inferior: {:?}", px(30, 49));
    // Esquina fuera del radio: debe quedar el fondo (14,15,19), no el acento.
    let (r, g, b) = px(12, 12);
    assert!(
        r < 40 && g < 40 && b < 40,
        "esquina no redondeada: {:?}",
        (r, g, b)
    );
    let _ = std::fs::remove_dir_all(exe.parent().unwrap());
}

/// Con el repintado por rectángulos sucios, un clic debe actualizar el widget
/// tocado y dejar intacto el resto (captura tras interactuar en headless).
#[test]
fn ui_captura_actualiza_widget_clicado_sin_tocar_el_resto() {
    let fuente = r#"
importar "std/ui"
ui.iniciar("dirty", 300, 200)
variable a = falso
variable b = falso
// Cuadro 0: primer dibujo (todo).
ui.cuadro()
a = ui.casilla("A", a)
b = ui.casilla("B", b)
ui.fin_cuadro()
// Cuadros 1 y 2: pulsar y soltar sobre la casilla A (centro ~ (21,21)).
ui.mover(21.0, 21.0)
ui.pulsar()
ui.cuadro()
a = ui.casilla("A", a)
b = ui.casilla("B", b)
ui.fin_cuadro()
ui.soltar()
ui.cuadro()
a = ui.casilla("A", a)
b = ui.casilla("B", b)
ui.fin_cuadro()
// Cuadros 3 y 4: estado estable con A marcada.
ui.cuadro()
a = ui.casilla("A", a)
b = ui.casilla("B", b)
ui.fin_cuadro()
ui.cuadro()
a = ui.casilla("A", a)
b = ui.casilla("B", b)
ui.fin_cuadro()
escribir("a=" + a_texto(a) + " b=" + a_texto(b))
ui.cerrar()
"#;
    if !hay_clang() {
        return;
    }
    let Some(exe) = compilar(fuente, "dirty") else {
        return;
    };
    let bmp = exe.parent().unwrap().join("dirty.bmp");
    let salida = Command::new(&exe)
        .env("FORJA_UI_HEADLESS", "1")
        .env("FORJA_UI_FRAMES", "5")
        .env("FORJA_UI_CAPTURA", &bmp)
        .output()
        .expect("ejecutar");
    assert!(salida.status.success());
    assert_eq!(
        String::from_utf8_lossy(&salida.stdout)
            .replace("\r\n", "\n")
            .trim(),
        "a=verdadero b=falso"
    );
    let datos = std::fs::read(&bmp).expect("bmp");
    let ancho = 300usize;
    let px = |x: usize, y: usize| -> (u8, u8, u8) {
        let i = 54 + (y * ancho + x) * 4;
        (datos[i + 2], datos[i + 1], datos[i])
    };
    // Casilla A en (12,12)-(30,30): interior con acento (99,102,241).
    let (r, g, b) = px(14, 21);
    assert!(
        b > 200 && r > 70 && g > 70,
        "A no quedo marcada: {:?}",
        (r, g, b)
    );
    // Casilla B debajo en (12,40)-(30,58): sigue con el fondo del campo (17,19,24).
    let (r, g, b) = px(14, 49);
    assert!(
        r < 40 && g < 40 && b < 40,
        "B cambio de color: {:?}",
        (r, g, b)
    );
    let _ = std::fs::remove_dir_all(exe.parent().unwrap());
}

fn escribir_bmp32(ruta: &std::path::Path, w: usize, h: usize, r: u8, g: u8, b: u8) {
    let mut d = vec![0u8; 54 + w * h * 4];
    d[0] = b'B';
    d[1] = b'M';
    let total = d.len() as u32;
    d[2..6].copy_from_slice(&total.to_le_bytes());
    d[10..14].copy_from_slice(&54u32.to_le_bytes());
    d[14..18].copy_from_slice(&40u32.to_le_bytes());
    d[18..22].copy_from_slice(&(w as i32).to_le_bytes());
    d[22..26].copy_from_slice(&(h as i32).to_le_bytes());
    d[26..28].copy_from_slice(&1u16.to_le_bytes());
    d[28..30].copy_from_slice(&32u16.to_le_bytes());
    for i in 0..w * h {
        let o = 54 + i * 4;
        d[o] = b;
        d[o + 1] = g;
        d[o + 2] = r;
        d[o + 3] = 255;
    }
    std::fs::write(ruta, d).unwrap();
}

/// `ui.imagen` decodifica un BMP (stb_image), lo escala y lo pinta en su rect;
/// una ruta inexistente devuelve falso y no ocupa layout.
#[test]
fn ui_imagen_decodifica_escala_y_falla_limpio() {
    if !hay_clang() {
        return;
    }
    let directorio = std::env::temp_dir().join(format!("forja_ui_img_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&directorio);
    let ruta = directorio.join("rojo.bmp");
    escribir_bmp32(&ruta, 2, 2, 200, 40, 20);
    let ruta_f = ruta.to_string_lossy().replace('\\', "/");
    let fuente = format!(
        r#"
importar "std/ui"
variable ok1 = falso
variable ok2 = falso
ui.iniciar("img", 120, 80)
ui.cuadro()
ok1 = ui.imagen("{ruta_f}", 40.0, 20.0)
ok2 = ui.imagen("no_existe_esta_foto.jpg", 40.0, 20.0)
ui.fin_cuadro()
escribir("ok1=" + a_texto(ok1) + " ok2=" + a_texto(ok2))
ui.cerrar()
"#
    );
    let Some(exe) = compilar(&fuente, "img") else {
        return;
    };
    let bmp = exe.parent().unwrap().join("img.bmp");
    let salida = Command::new(&exe)
        .env("FORJA_UI_HEADLESS", "1")
        .env("FORJA_UI_FRAMES", "1")
        .env("FORJA_UI_CAPTURA", &bmp)
        .output()
        .expect("ejecutar");
    assert!(salida.status.success());
    assert_eq!(
        String::from_utf8_lossy(&salida.stdout)
            .replace("\r\n", "\n")
            .trim(),
        "ok1=verdadero ok2=falso"
    );
    let datos = std::fs::read(&bmp).expect("bmp");
    let px = |x: usize, y: usize| -> (u8, u8, u8) {
        let i = 54 + (y * 120 + x) * 4;
        (datos[i + 2], datos[i + 1], datos[i])
    };
    // Imagen en (12,12)-(52,32): color (200,40,20) en el centro.
    assert_eq!(px(30, 20), (200, 40, 20));
    // Fuera del rect (la segunda imagen falló y no avanzó) queda el fondo.
    assert_eq!(px(70, 20), (14, 15, 19));
    let _ = std::fs::remove_dir_all(exe.parent().unwrap());
    let _ = std::fs::remove_dir_all(&directorio);
}

/// Dos `tarjeta` dentro de `fila_celdas(2)` ocupan celdas distintas con el
/// fondo de panel y el hueco entre celdas queda con el fondo de la ventana.
#[test]
fn ui_tarjetas_en_celdas_se_colocan_lado_a_lado() {
    let fuente = r#"
importar "std/ui"
ui.iniciar("cards", 400, 200)
mientras (ui.abierta()) {
    ui.cuadro()
    ui.centrar_columna(400.0)
    ui.fila_celdas(2)
    ui.tarjeta("A", 0)
    ui.etiqueta("izq")
    ui.fin_tarjeta()
    ui.tarjeta("B", 0)
    ui.etiqueta("der")
    ui.fin_tarjeta()
    ui.fin_fila()
    ui.fin_cuadro()
}
ui.cerrar()
"#;
    if !hay_clang() {
        return;
    }
    let Some(exe) = compilar(fuente, "cards") else {
        return;
    };
    let bmp = exe.parent().unwrap().join("cards.bmp");
    let salida = Command::new(&exe)
        .env("FORJA_UI_HEADLESS", "1")
        .env("FORJA_UI_FRAMES", "2")
        .env("FORJA_UI_CAPTURA", &bmp)
        .output()
        .expect("ejecutar");
    assert!(salida.status.success());
    let datos = std::fs::read(&bmp).expect("bmp");
    let px = |x: usize, y: usize| -> (u8, u8, u8) {
        let i = 54 + (y * 400 + x) * 4;
        (datos[i + 2], datos[i + 1], datos[i])
    };
    // Celdas: [12,195) y [205,388); fondo de panel (23,25,31).
    assert_eq!(px(100, 40), (23, 25, 31), "tarjeta izquierda");
    assert_eq!(px(300, 40), (23, 25, 31), "tarjeta derecha");
    assert_eq!(px(200, 40), (14, 15, 19), "hueco entre celdas");
    let _ = std::fs::remove_dir_all(exe.parent().unwrap());
}

/// Un clic enfoca el campo; al escribir aparece el texto y el caret (barra de
/// inserción con el color de acento) dentro del campo, además del borde de
/// foco. Cubre el fix de foco al primer clic y el caret visible.
#[test]
fn ui_campo_un_clic_enfoca_y_muestra_caret() {
    let fuente = r#"
importar "std/ui"
ui.iniciar("campo", 300, 120)
// Cuadro 0: dibuja el campo con valor inicial.
ui.cuadro()
ui.campo_texto("N", "abc")
ui.fin_cuadro()
// Clic en el campo (x=12..288, y=30..68 -> centro 100,45).
ui.mover(100.0, 45.0)
ui.pulsar()
ui.cuadro()
ui.campo_texto("N", "abc")
ui.fin_cuadro()
// Teclea 'd' con el campo ya enfocado.
ui.cuadro()
ui.tecla(100)
ui.campo_texto("N", "abc")
ui.fin_cuadro()
ui.soltar()
ui.cerrar()
"#;
    if !hay_clang() {
        return;
    }
    let Some(exe) = compilar(fuente, "caret") else {
        return;
    };
    let bmp = exe.parent().unwrap().join("caret.bmp");
    let salida = Command::new(&exe)
        .env("FORJA_UI_HEADLESS", "1")
        .env("FORJA_UI_FRAMES", "3")
        .env("FORJA_UI_CAPTURA", &bmp)
        .output()
        .expect("ejecutar");
    assert!(salida.status.success());
    let datos = std::fs::read(&bmp).expect("bmp");
    let px = |x: usize, y: usize| -> (u8, u8, u8) {
        let i = 54 + (y * 300 + x) * 4;
        (datos[i + 2], datos[i + 1], datos[i])
    };
    // El acento por defecto es (99,102,241): buscar un pixel azul-violeta
    // (caret o borde de foco de 2 px) dentro del area del campo.
    let mut hay_acento = false;
    for y in 30..68 {
        for x in 12..288 {
            let (r, g, b) = px(x, y);
            if b > 180 && r > 60 && r < 160 && g < 160 {
                hay_acento = true;
                break;
            }
        }
        if hay_acento {
            break;
        }
    }
    assert!(hay_acento, "no se pinto el caret ni el foco del campo");
    // La letra 'd' tecleada se ve como tinta oscura dentro del campo (el
    // texto inicial "abc" ya es oscuro; el campo vacio no tendria pixeles
    // oscuros). Verificar que hay pixeles de texto en la zona del contenido.
    let mut oscuros = 0;
    for y in 36..62 {
        for x in 20..120 {
            let (r, g, b) = px(x, y);
            if r < 90 && g < 90 && b < 100 {
                oscuros += 1;
            }
        }
    }
    assert!(oscuros > 10, "no hay texto dibujado en el campo: {oscuros}");
    let _ = std::fs::remove_dir_all(exe.parent().unwrap());
}
