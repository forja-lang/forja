//! Comandos de ayuda.

pub(crate) fn cmd_ayuda(tema: &str) {
    let ayuda = match tema {
        "variable" | "variables" | "var" => "📖 variable / var / constante / const — Declarar variables\n\n  variable nombre = valor    (mutable, alias 'var')\n  constante nombre = valor  (inmutable, alias 'const')\n\n  Ejemplo:\n    var x = 5\n    const nombre = \"Ana\"\n    x = 10  // ok, mutable\n",
        "escribir" => "📖 escribir — Mostrar mensajes\n\n  escribir(expresión)\n\n  Muestra cualquier valor en pantalla.\n  Podés mostrar texto, números, variables, o resultados.\n\n  Ejemplo:\n    escribir(\"Hola mundo\")\n    escribir(3 + 4)\n    escribir(\"La suma es: \" + resultado)\n",
        "leer" => "📖 leer — Leer entrada del usuario\n\n  variable entrada = leer()\n\n  Pide al usuario que escriba algo y lo guarda como texto.\n  El programa espera hasta que el usuario presione Enter.\n\n  Ejemplo:\n    escribir(\"¿Cómo te llamás?\")\n    variable nombre = leer()\n    escribir(\"Hola, \" + nombre + \"!\")\n",
        "si" | "sino" => "📖 si / sino — Condicional\n\n  si (condición) { ... } sino { ... }\n\n  La condición debe ser booleana.\n  El bloque 'sino' es opcional.\n\n  Ejemplo:\n    si (edad >= 18) {\n        escribir(\"Mayor\")\n    } sino {\n        escribir(\"Menor\")\n    }\n",
        "mientras" => "📖 mientras — Bucle condicional\n\n  mientras (condición) { ... }\n\n  Ejecuta el bloque mientras la condición sea verdadera.\n\n  Ejemplo:\n    variable i = 0\n    mientras (i < 5) {\n        escribir(i)\n        i = i + 1\n    }\n",
        "para" => "📖 para — Bucle con contador\n\n  para (inicio; condición; incremento) { ... }\n\n  Ejemplo:\n    para (variable i = 0; i < 3; i = i + 1) {\n        escribir(i)\n    }\n",
        "repetir" => "📖 repetir — Bucle de repetición fija\n\n  repetir (cantidad) { ... }\n\n  Ejemplo:\n    repetir (4) { escribir(\"hola\") }\n",
        "funcion" | "funciones" => "📖 funcion — Definir funciones\n\n  funcion nombre(param1, param2) -> Tipo { ... }\n  retornar valor\n\n  Ejemplo:\n    funcion suma(a, b) { retornar a + b }\n    variable r = suma(3, 4)\n",
        "clase" => "📖 clase — Programación Orientada a Objetos\n\n  clase Nombre { campos constructor(p) { ... } funcion m() { ... } }\n\n  Ejemplo:\n    clase Persona {\n        nombre\n        constructor(n) { este.nombre = n }\n        funcion saludar() { escribir(\"Hola \" + este.nombre) }\n    }\n    variable p = nuevo Persona(\"Ana\")\n    p.saludar()\n",
        "arreglo" | "array" | "lista" => "📖 Arreglos — [1, 2, 3]\n\n  variable arr = [1, 2, 3]\n  arr[0]  // acceder (1)\n  arr[1] = 99  // asignar\n\n  Métodos:\n    arr.length()  // longitud\n",
        "mapa" | "diccionario" => "📖 Mapas — {\"clave\": valor}\n\n  variable m = {\"nombre\": \"Ana\", \"edad\": 30}\n  m[\"nombre\"]  // acceder (\"Ana\")\n",
        "cuando" | "observador" => "📖 cuando — Bloque reactivo/observador\n\n  cuando (condición) { ... }\n\n  Ejecuta el bloque reactivamente cuando la condición se vuelve verdadera.\n\n  Ejemplo:\n    variable temperatura = 20\n    cuando (temperatura > 30) {\n        escribir(\"Alerta de calor!\")\n    }\n    temperatura = 35 // Dispara el bloque reactivo\n",
        _ => {
            println!("❌ Tema no encontrado: '{}'", tema);
            println!("  Probá con: variable, si, mientras, para, repetir, funcion, clase, arreglo, mapa, cuando\n");
            return;
        }
    };
    println!("{}", ayuda);
}

pub(crate) fn mostrar_ayuda() {
    println!("Forja (fa) — Lenguaje educativo con VM propia\n");
    println!("COMANDOS (sin flags: todo se pide por entorno, ver abajo):");
    println!("  ejecutar <archivo.fa>              correr                 Compila y ejecuta el script en la máquina virtual ForjaFast (por defecto).");
    println!("  compilar <archivo.fa>              construir              Genera un ejecutable autónomo nativo: AOT LLVM (forja aot) o bytecode de la VM incrustado. Sin transpilación a Rust ni Cargo.");
    println!("  interactivo                        repl                   Inicia la consola de lectura e interpretación línea por línea.");
    println!("  probar [archivo.fa]                test                   Corre los módulos de prueba unitaria marcados con @test.");
    println!("  medir [iteraciones] <archivo.fa>   benchmark              Analiza el rendimiento del código (mediciones en frío y en caliente).");
    println!("  diagrama <archivo.fa>              grafico                Genera un diagrama en formato Mermaid (.mmd) con la representación del AST.");
    println!("  formatear <archivo.fa>             fmt                    Aplica una indentación estándar de 4 espacios al código fuente.");
    println!("  compilar-asm <archivo.fa>          asm                    Genera código de ensamblador nativo para Windows o Linux.");
    println!("  transpilar <archivo.fa>            transpilador           Traduce el código de Forja a un proyecto estructurado en Rust.");
    println!("  documentar <archivo.fa>            doc                    Lee comentarios documentales (///) y exporta páginas de ayuda HTML.");
    println!("  colorear <archivo.fa>              highlight              Imprime el código fuente con colores ANSI en la terminal.");
    println!("  nuevo <nombre>                     crear                  Crea un nuevo proyecto con estructura estándar y archivos de configuración.");
    println!("  iniciar                            init                   Inicializa un proyecto de Forja en el directorio actual.");
    println!("  aprender                           learn                  Ejecuta el curso y tutorial interactivo del lenguaje.");
    println!("  explicar <concepto>                explain                Busca y describe la sintaxis o palabras clave en el glosario.");
    println!("  palabras                           keywords               Muestra la lista completa de palabras reservadas del lenguaje.");
    println!("  ayuda                              help                   Imprime el manual general de la consola de comandos.");
    println!("  transmitir <archivo.fa> [host:puerto]  hot-reload, recargar  Envía un parche de hot reload (FHR1) al runtime de UI por TCP 7355.");
    println!();
    println!("OTROS COMANDOS:");
    println!("  aot <archivo.fa> [salida]          Forzar AOT nativo LLVM");
    println!("  llvm <archivo.fa> [salida]         Generar LLVM IR");
    println!("  lint <archivo|dir>                 Advertencias del linter");
    println!("  contratos <archivo.fa>             Buscar contraejemplos de asegura (simbólico + aleatorio)");
    println!("  add <paquete> [version]            Añadir dependencia");
    println!("  remove <paquete>                   Eliminar dependencia");
    println!("  install                            Instalar todas las dependencias");
    println!("  publish [ruta]                     Publicar el paquete en el registry local");
    println!("  yank <paquete> <version>           Retirar una versión del registry");
    println!("  registry-serve [dir] [puerto]      Servidor HTTP del registry remoto (dev)");
    println!(
        "  web dev [archivo.fa]               Corre la app web y la reinicia al cambiar archivos"
    );
    println!("  web build [salida]                 Arma el paquete de despliegue (dist/: fuentes, Dockerfile, README)");
    println!("  version                            Mostrar la versión de Forja");
    println!("  instalador [setup]                 Instalar Forja (asistente nativo con barra de progreso)");
    println!("  actualizar [componentes ...]       Actualizar Forja (delta, solo lo instalado)");
    println!("  desinstalar                        Desinstalar Forja");
    println!("  canal [estable|beta]               Canal de actualizaciones");
    println!("  autoactualizar [on/off]            Actualización silenciosa al ejecutar forja");
    println!("  actualizaciones [on/off]           Avisar de versiones nuevas al ejecutar forja");
    println!(
        "  telemetria [activar]               Reportes de fallo locales (opt-in, no se envían)"
    );
    println!(
        "  portable                           Estado al lado del ejecutable (USB, sin instalador)"
    );
    println!();
    println!("CONFIGURACIÓN — forja.yaml (se crea solo, con estos valores):");
    println!("  motor: rapido                  # rapido (o vm/fast) | jit | todas");
    println!("  destino: maquina               # maquina (VM) | ensamblador | auto (ASM; AOT: forja aot)");
    println!(
        "                                 #   auto: intenta clang nativo antes de la VM (~200 ms); AOT: forja aot"
    );
    println!("  iteraciones: 100               # iteraciones por defecto de medir");
    println!("  memoizacion: verdadero         # memoizar funciones puras en LLVM/AOT");
    println!("  estricto: falso                # modo estricto de tipos y ownership");
    println!("  contratos: verdadero           # requiere/asegura/invariantes");
    println!("  pila: falso                    # pila de llamadas en errores");
    println!("  matematica_rapida: falso       # aritmética rápida");
    println!("  memoria: ''                    # '' | gc | sin_gc | arena (AOT)");
    println!("  perfil: ''                     # '' | recoger | usar");
    println!("  permitir_red: ''               # hosts del sandbox (coma)");
    println!("  permitir_puertos: ''           # puertos del sandbox (coma)");
    println!("  max_archivo_mb: 10             # límite del fuente");
    println!(
        "  arquitectura: ''               # '' | x86_64-windows | x86_64-linux | arm64 | riscv64"
    );
    println!(
        "  compilador: ''                 # '' (auto: clang/zig/cc) | clang | zig | cc | ruta (FORJA_CC)"
    );
    println!("  verificar_formato: falso       # formatear sólo verifica");
    println!("  lint_estricto: falso           # lint: advertencias = errores");
    println!("  nivel: ''                      # '' | detallado | depuracion | traza");
    println!("  json: falso                    # diagnósticos JSON");
    println!("  color: verdadero               # color en la salida");
    println!(
        "  puerto_registry: 8787          # servidor del registry
"
    );
    println!(
        "Los booleanos se escriben verdadero/falso.
"
    );
    println!("EJEMPLOS:");
    println!("  forja ejemplos/hola_mundo.fa");
    println!("  forja ejecutar ejemplos/hola_mundo.fa");
    println!("  forja compilar ejemplos/hola_mundo.fa programa.exe");
    println!("  forja asm ejemplos/hola_mundo.fa programa     (arquitectura: arm64 en forja.yaml)");
    println!("  forja formatear ejemplos/hola_mundo.fa");
    println!("  forja test ejemplos/mis_pruebas.fa");
    println!(
        "  forja contratos archivo.fa    (busca contraejemplos de asegura: simbólico acotado + entradas aleatorias)"
    );
    println!("  forja test                  (ejecuta todos los .fa en ejemplos/)");
    println!("  forja palabras");
    println!();
    println!("UI inmediata nativa (importar \"std/ui\") — AOT sobre GDI, sin GPU:");
    println!("  forja aot app.fa app.exe        compila la ventana al ejecutable");
    println!("  FORJA_UI_HEADLESS=1 FORJA_UI_FRAMES=N app.exe  corre sin ventana (CI/ms)");
    println!("  demos/ui/widgets.fa             catálogo de widgets + grilla de fotos");
    println!(
        "  forja explicar variable
"
    );
    println!("Perfil (PGO):");
    println!("  perfil: recoger   en forja.yaml → recolecta .forjaprof al ejecutar");
    println!("  perfil: usar      en forja.yaml → aplica el perfil existente");
}
