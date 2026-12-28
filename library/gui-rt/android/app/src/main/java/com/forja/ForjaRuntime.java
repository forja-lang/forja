package com.forja;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.function.Consumer;
import java.util.function.Supplier;

/**
 * API Java/JNI de Forja para Android. Las apps GUI se ejecutan por
 * NativeActivity; esta API sirve para scripts de consola/lógica desde
 * Java/Kotlin.
 */
public final class ForjaRuntime {
    static {
        try {
            System.loadLibrary("forja_gui_rt");
        } catch (Throwable t) {
            // Si la lib ya fue cargada por NativeActivity, no falla.
        }
    }

    private static native String nativeVersion();
    private static native String nativeEjecutar(String fuente, String rutaBase);
    private static native byte[] nativeCompilarABytecode(String fuente, String rutaBase);
    private static native String nativeEjecutarBytecode(byte[] bytecode);

    static native long nativeCrearSession(long maxInst);
    static native void nativeDestruirSession(long handle);
    static native void nativeResetSession(long handle);
    static native String nativeEjecutarSesion(long handle, String fuente, String rutaBase);
    static native String nativeEvaluarSesion(long handle, String expresion);
    static native byte[] nativeCompilarSesion(long handle, String fuente, String rutaBase);
    static native String nativeEjecutarBytecodeSesion(long handle, byte[] bytecode);
    static native void nativeSetInputCallback(Supplier<String> callback);
    static native void nativeSetOutputCallback(Consumer<String> callback);

    public static String version() {
        try {
            return nativeVersion();
        } catch (Throwable t) {
            return "forja-gui-rt";
        }
    }

    public static ForjaSession crearSession() {
        return new ForjaSession();
    }

    public static ForjaResult ejecutar(String source) {
        return ejecutar(source, "");
    }

    public static ForjaResult ejecutar(String source, String rutaBase) {
        long t0 = System.nanoTime();
        String res;
        try {
            res = nativeEjecutar(source == null ? "" : source,
                    rutaBase == null ? "" : rutaBase);
        } catch (Throwable t) {
            res = "ERR\n" + (t.getMessage() == null ? t.toString() : t.getMessage());
        }
        long ns = System.nanoTime() - t0;
        return parsearResultado(res, ns);
    }

    static ForjaResult ejecutarSesion(long handle, String source, String rutaBase) {
        long t0 = System.nanoTime();
        String res;
        try {
            res = nativeEjecutarSesion(handle, source == null ? "" : source,
                    rutaBase == null ? "" : rutaBase);
        } catch (Throwable t) {
            res = "ERR\n" + (t.getMessage() == null ? t.toString() : t.getMessage());
        }
        long ns = System.nanoTime() - t0;
        return parsearResultado(res, ns);
    }

    static ForjaResult parsearResultado(String res, long ns) {
        if (res == null) res = "ERR\nsin respuesta del runtime";
        int nl = res.indexOf('\n');
        String cab = nl >= 0 ? res.substring(0, nl) : res;
        String cuerpo = nl >= 0 ? res.substring(nl + 1) : "";
        if (cab.equals("OK")) {
            List<String> lineas = new ArrayList<String>();
            if (!cuerpo.isEmpty()) {
                lineas.addAll(Arrays.asList(cuerpo.split("\n", -1)));
            }
            return ForjaResult.exito(lineas, 0, ns);
        }
        return ForjaResult.error(new ForjaError(cuerpo, 0, 0, "RUNTIME"),
                new ArrayList<String>(), 0, ns);
    }

    static byte[] compilarABytecode(String source, String rutaBase) {
        try {
            return nativeCompilarABytecode(source == null ? "" : source,
                    rutaBase == null ? "" : rutaBase);
        } catch (Throwable t) {
            return new byte[0];
        }
    }

    static ForjaResult ejecutarBytecode(byte[] bytecode) {
        long t0 = System.nanoTime();
        String res;
        try {
            res = nativeEjecutarBytecode(bytecode == null ? new byte[0] : bytecode);
        } catch (Throwable t) {
            res = "ERR\n" + (t.getMessage() == null ? t.toString() : t.getMessage());
        }
        long ns = System.nanoTime() - t0;
        return parsearResultado(res, ns);
    }
}
