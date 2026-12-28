package com.forja;

import java.util.ArrayList;
import java.util.List;

/** Resultado de una ejecución de Forja. */
public class ForjaResult {
    public final List<String> output;
    public final long ejecutadas;
    public final long duracionNs;
    public final ForjaError error;

    public ForjaResult(List<String> output, long ejecutadas, long duracionNs, ForjaError error) {
        this.output = output == null ? new ArrayList<String>() : output;
        this.ejecutadas = ejecutadas;
        this.duracionNs = duracionNs;
        this.error = error;
    }

    public static ForjaResult exito(List<String> output, long ejecutadas, long duracionNs) {
        return new ForjaResult(output, ejecutadas, duracionNs, null);
    }

    public static ForjaResult error(ForjaError error, List<String> output, long ejecutadas,
                                    long duracionNs) {
        return new ForjaResult(output, ejecutadas, duracionNs, error);
    }

    public boolean getEsExito() { return error == null; }
    public boolean esExito() { return error == null; }
    public double getDuracionMs() { return duracionNs / 1_000_000.0; }
    public double duracionMs() { return getDuracionMs(); }
    public String getTexto() { return String.join("\n", output); }
    public String texto() { return getTexto(); }
}
