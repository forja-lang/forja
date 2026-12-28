package com.forja;

import java.util.function.Consumer;
import java.util.function.Supplier;

/**
 * Sesión con VM persistente: las variables, funciones y heaps se conservan
 * entre llamadas a [ejecutar]. Soporta callbacks de salida y entrada.
 */
public class ForjaSession implements AutoCloseable {
    private long handle;
    private Consumer<String> outputCallback;
    private Supplier<String> inputCallback;

    ForjaSession() {
        handle = ForjaRuntime.nativeCrearSession(10_000_000L);
    }

    private void aplicarCallbacks() {
        ForjaRuntime.nativeSetInputCallback(inputCallback);
        ForjaRuntime.nativeSetOutputCallback(outputCallback);
    }

    public ForjaResult ejecutar(String source) {
        return ejecutar(source, "");
    }

    public ForjaResult ejecutar(String source, String rutaBase) {
        if (handle == 0) {
            return ForjaResult.error(new ForjaError("sesión destruida", 0, 0, "RUNTIME"),
                    null, 0, 0);
        }
        aplicarCallbacks();
        return ForjaRuntime.ejecutarSesion(handle, source, rutaBase);
    }

    public byte[] compilarABytecode(String source) {
        if (handle == 0) return new byte[0];
        try {
            return ForjaRuntime.nativeCompilarSesion(handle,
                    source == null ? "" : source, "");
        } catch (Throwable t) {
            return new byte[0];
        }
    }

    public ForjaResult ejecutarBytecode(byte[] bytecode) {
        if (handle == 0) {
            return ForjaResult.error(new ForjaError("sesión destruida", 0, 0, "RUNTIME"),
                    null, 0, 0);
        }
        aplicarCallbacks();
        long t0 = System.nanoTime();
        String res;
        try {
            res = ForjaRuntime.nativeEjecutarBytecodeSesion(handle,
                    bytecode == null ? new byte[0] : bytecode);
        } catch (Throwable t) {
            res = "ERR\n" + (t.getMessage() == null ? t.toString() : t.getMessage());
        }
        return ForjaRuntime.parsearResultado(res, System.nanoTime() - t0);
    }

    public Object evaluar(String expresion) {
        if (handle == 0) return null;
        String res;
        try {
            res = ForjaRuntime.nativeEvaluarSesion(handle, expresion == null ? "" : expresion);
        } catch (Throwable t) {
            return null;
        }
        if (res == null) return null;
        int nl = res.indexOf('\n');
        String cab = nl >= 0 ? res.substring(0, nl) : res;
        String cuerpo = nl >= 0 ? res.substring(nl + 1) : "";
        if (!cab.equals("OK")) return null;
        return parsearValor(cuerpo);
    }

    private static Object parsearValor(String s) {
        if (s == null) return null;
        if (s.equals("nulo")) return null;
        if (s.equals("verdadero")) return Boolean.TRUE;
        if (s.equals("falso")) return Boolean.FALSE;
        try {
            if (s.matches("[-+]?\\d+")) return Long.valueOf(s);
            if (s.matches("[-+]?\\d*\\.\\d+([eE][-+]?\\d+)?")) return Double.valueOf(s);
        } catch (Exception ignored) {
        }
        return s;
    }

    public void setOutputCallback(Consumer<String> callback) {
        outputCallback = callback;
        ForjaRuntime.nativeSetOutputCallback(callback);
    }

    public void setInputCallback(Supplier<String> callback) {
        inputCallback = callback;
        ForjaRuntime.nativeSetInputCallback(callback);
    }

    public void reset() {
        if (handle != 0) ForjaRuntime.nativeResetSession(handle);
    }

    public void destruir() {
        if (handle != 0) {
            ForjaRuntime.nativeSetInputCallback(null);
            ForjaRuntime.nativeSetOutputCallback(null);
            ForjaRuntime.nativeDestruirSession(handle);
            handle = 0;
        }
    }

    @Override
    public void close() {
        destruir();
    }
}
