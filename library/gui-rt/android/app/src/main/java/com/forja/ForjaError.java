package com.forja;

/** Error de compilación/ejecución de Forja (API Java para Android). */
public class ForjaError {
    public final String mensaje;
    public final int linea;
    public final int columna;
    public final String tipo;

    public ForjaError(String mensaje, int linea, int columna, String tipo) {
        this.mensaje = mensaje == null ? "" : mensaje;
        this.linea = linea;
        this.columna = columna;
        this.tipo = tipo == null ? "RUNTIME" : tipo;
    }

    @Override
    public String toString() {
        String loc = linea > 0 ? " [" + linea + ":" + columna + "]" : "";
        return "[" + tipo + loc + "] " + mensaje;
    }
}
