//! Pruebas sin ventana de `forja-gui-rt` con la UI inmediata (`std/ui`).

use std::path::Path;

#[test]
fn ui_headless_botones_texto_y_arreglos() {
    std::env::set_var("FORJA_UI_HEADLESS", "1");
    let fuente = r#"
importar "std/ui"
si (!ui.iniciar("rt-test", 800, 600)) { escribir("ERROR"); retornar }
variable clics = 0
variable nombre = "Ana"
variable plan = 0
variable pestana = 0

ui.cuadro()
si (ui.boton_clic("Sumar")) { clics = clics + 1 }
ui.fin_cuadro()
ui.mover(30.0, 30.0)
ui.pulsar()
ui.cuadro()
si (ui.boton_clic("Sumar")) { clics = clics + 1 }
ui.fin_cuadro()
ui.soltar()
ui.cuadro()
si (ui.boton_clic("Sumar")) { clics = clics + 1 }
ui.fin_cuadro()
escribir("clics=" + a_texto(clics))

// Campo de texto: foco al pulsar, luego teclas.
ui.cuadro()
nombre = ui.campo_texto("nombre", nombre)
ui.fin_cuadro()
ui.mover(120.0, 40.0)
ui.pulsar()
ui.cuadro()
nombre = ui.campo_texto("nombre", nombre)
ui.fin_cuadro()
ui.soltar()
ui.tecla(88)
ui.tecla(89)
ui.cuadro()
nombre = ui.campo_texto("nombre", nombre)
ui.fin_cuadro()
escribir("nombre=" + nombre)

// Selector abierto y popup dibujado al final del cuadro.
ui.cuadro()
plan = ui.selector("Plan", ["A", "B", "C"], plan)
ui.fin_cuadro()
ui.mover(100.0, 40.0)
ui.pulsar()
ui.cuadro()
plan = ui.selector("Plan", ["A", "B", "C"], plan)
ui.fin_cuadro()
ui.soltar()
ui.mover(100.0, 150.0)
ui.pulsar()
ui.cuadro()
plan = ui.selector("Plan", ["A", "B", "C"], plan)
ui.fin_cuadro()
ui.soltar()
ui.cuadro()
plan = ui.selector("Plan", ["A", "B", "C"], plan)
ui.fin_cuadro()
escribir("plan=" + a_texto(plan))

// Pestañas y gráfico de barras reciben arreglos desde la VM.
ui.cuadro()
pestana = ui.pestanas(["Uno", "Dos"], pestana)
ui.grafico_barras([1.0, 4.0, 2.0], 0.0)
ui.fin_cuadro()
escribir("pestana=" + a_texto(pestana))
escribir("frames=" + a_texto(ui.frames()))
ui.cerrar()
"#;
    let salida = forja_gui_rt::ejecutar_fuente(fuente, Path::new(".")).expect("ejecutar UI");
    let texto = salida.join("\n");
    assert!(texto.contains("clics=1"), "{texto}");
    assert!(texto.contains("nombre=AnaXY"), "{texto}");
    assert!(texto.contains("plan=2"), "{texto}");
    assert!(texto.contains("pestana=0"), "{texto}");
    assert!(texto.contains("frames=11"), "{texto}");

    // Scroll táctil + `std/android` en escritorio (almacenamiento/seguro/permisos).
    let fuente2 = r#"
importar "std/ui"
importar "std/android"
android.almacenamiento_guardar("clave_test", "valor_test")
android.guardar_seguro("secreto", "hola")
escribir("almacen=" + android.almacenamiento_leer("clave_test", ""))
escribir("seguro=" + android.leer_seguro("secreto"))
ui.iniciar("scroll", 400, 300)
ui.cuadro()
ui.desplazable()
ui.espacio(400.0)
ui.boton_clic("Abajo")
ui.fin_desplazable()
ui.fin_cuadro()
ui.mover(100.0, 260.0)
ui.pulsar()
ui.cuadro()
ui.desplazable()
ui.espacio(400.0)
ui.boton_clic("Abajo")
ui.fin_desplazable()
ui.fin_cuadro()
ui.mover(100.0, 60.0)
ui.cuadro()
ui.desplazable()
ui.espacio(400.0)
ui.boton_clic("Abajo")
ui.fin_desplazable()
ui.fin_cuadro()
ui.soltar()
ui.cuadro()
ui.desplazable()
ui.espacio(400.0)
ui.boton_clic("Abajo")
ui.fin_desplazable()
ui.fin_cuadro()
ui.mover(100.0, 245.0)
ui.pulsar()
ui.cuadro()
ui.desplazable()
ui.espacio(400.0)
variable c = ui.boton_clic("Abajo")
ui.fin_desplazable()
ui.fin_cuadro()
ui.soltar()
ui.cuadro()
ui.desplazable()
ui.espacio(400.0)
c = ui.boton_clic("Abajo")
ui.fin_desplazable()
ui.fin_cuadro()
escribir("scroll_clic=" + a_texto(c))
ui.cerrar()
"#;
    let salida2 = forja_gui_rt::ejecutar_fuente(fuente2, Path::new(".")).expect("scroll/android");
    let texto2 = salida2.join("\n");
    assert!(texto2.contains("almacen=valor_test"), "{texto2}");
    assert!(texto2.contains("seguro=hola"), "{texto2}");
    assert!(texto2.contains("scroll_clic=verdadero"), "{texto2}");

    // Sesión persistente: globales mutados, funciones y bytecode sobre la misma VM.
    let mut sesion = forja_gui_rt::SesionForja::nueva();
    sesion.ejecutar("variable x = 41", ".").expect("decl x");
    let o1 = sesion
        .ejecutar("x = x + 1\nescribir(a_texto(x))", ".")
        .expect("sumar x");
    assert_eq!(o1, vec!["42".to_string()]);
    let o2 = sesion
        .ejecutar("escribir(a_texto(x))", ".")
        .expect("leer x");
    assert_eq!(o2, vec!["42".to_string()], "x debe persistir mutada");
    assert_eq!(sesion.evaluar("x * 2").expect("evaluar"), "84");
    sesion
        .ejecutar(
            "funcion doble_sesion(n: Entero) -> Entero { retornar n * 2 }",
            ".",
        )
        .expect("funcion");
    let o3 = sesion
        .ejecutar("escribir(a_texto(doble_sesion(21)))", ".")
        .expect("llamar funcion");
    assert_eq!(o3, vec!["42".to_string()]);
    let bc = sesion
        .compilar_bytecode("escribir(a_texto(x))", ".")
        .expect("bytecode");
    let o4 = sesion.ejecutar_bytecode(&bc).expect("ejecutar bytecode");
    assert_eq!(o4, vec!["42".to_string()]);

    // Hot reload: protocolo FHR1 en un puerto libre.
    let sonda = std::net::TcpListener::bind("127.0.0.1:0").expect("puerto libre");
    let puerto = sonda.local_addr().expect("addr").port();
    drop(sonda);
    forja_gui_rt::hot_reload::reiniciar_senal();
    forja_gui_rt::hot_reload::iniciar(puerto);
    let datos = b"escribir(\"recarga\")";
    let mut paquete = Vec::new();
    paquete.extend_from_slice(b"FHR1");
    paquete.extend_from_slice(&(datos.len() as u32).to_be_bytes());
    paquete.extend_from_slice(datos);
    let mut respuesta = String::new();
    for _ in 0..40 {
        if let Ok(mut stream) = std::net::TcpStream::connect(("127.0.0.1", puerto)) {
            use std::io::{Read, Write};
            stream.write_all(&paquete).expect("enviar FHR1");
            let mut buf = [0u8; 16];
            let n = stream.read(&mut buf).unwrap_or(0);
            respuesta = String::from_utf8_lossy(&buf[..n]).into_owned();
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert_eq!(respuesta, "OK");
    assert!(forja_gui_rt::hot_reload::debe_interrumpir());
    assert_eq!(
        forja_gui_rt::hot_reload::tomar_pendiente().as_deref(),
        Some("escribir(\"recarga\")")
    );
    forja_gui_rt::hot_reload::reiniciar_senal();
    assert!(!forja_gui_rt::hot_reload::debe_interrumpir());
}
