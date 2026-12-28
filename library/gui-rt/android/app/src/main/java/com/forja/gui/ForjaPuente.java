package com.forja.gui;

import android.app.Activity;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.ContentValues;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.net.Uri;
import android.provider.MediaStore;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.Vibrator;
import android.view.View;
import android.view.WindowManager;
import android.view.inputmethod.InputMethodManager;
import android.widget.Toast;

import android.content.DialogInterface;
import android.hardware.Sensor;
import android.hardware.SensorEvent;
import android.hardware.SensorEventListener;
import android.hardware.SensorManager;
import android.hardware.biometrics.BiometricPrompt;
import android.location.Location;
import android.location.LocationListener;
import android.location.LocationManager;
import android.os.Build;
import android.os.CancellationSignal;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import android.util.Base64;

import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.security.KeyStore;
import java.util.concurrent.Callable;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.Executor;
import java.util.concurrent.FutureTask;
import java.util.concurrent.TimeUnit;

import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;

/** Puente Java de forja-gui-rt: ejecuta APIs de Android en el hilo principal. */
public final class ForjaPuente {
    static {
        try {
            System.loadLibrary("forja_gui_rt");
        } catch (Throwable ignored) {
        }
    }

    private static native void bombearNativo();

    private static Handler principal() {
        return new Handler(Looper.getMainLooper());
    }

    private static void enUi(final Runnable r) {
        // Fire-and-forget cuando ya estamos fuera del hilo principal: evita
        // bloquear el hilo nativo si el Looper principal está ocupado/lento.
        if (Looper.myLooper() == Looper.getMainLooper()) {
            r.run();
            return;
        }
        principal().post(r);
    }

    private static <T> T enUiGet(final Callable<T> c, T fallback) {
        if (Looper.myLooper() == Looper.getMainLooper()) {
            try {
                return c.call();
            } catch (Exception e) {
                return fallback;
            }
        }
        FutureTask<T> t = new FutureTask<T>(c);
        principal().post(t);
        try {
            return t.get(3, TimeUnit.SECONDS);
        } catch (Exception e) {
            return fallback;
        }
    }

    public static void toast(final Context ctx, final String msg, final boolean largo) {
        enUi(new Runnable() {
            public void run() {
                Toast.makeText(ctx, msg == null ? "" : msg,
                        largo ? Toast.LENGTH_LONG : Toast.LENGTH_SHORT).show();
            }
        });
    }

    public static void vibrar(final Context ctx, final long ms) {
        enUi(new Runnable() {
            public void run() {
                try {
                    Vibrator v = (Vibrator) ctx.getSystemService(Context.VIBRATOR_SERVICE);
                    if (v != null) v.vibrate(ms > 0 ? ms : 50);
                } catch (Exception ignored) {
                }
            }
        });
    }

    public static void orientacion(final Activity act, final String modo) {
        enUi(new Runnable() {
            public void run() {
                int valor = ActivityInfoAuto.auto(modo);
                act.setRequestedOrientation(valor);
            }
        });
    }

    private static final class ActivityInfoAuto {
        static int auto(String modo) {
            if ("vertical".equals(modo) || "retrato".equals(modo)) return 1; // PORTRAIT
            if ("horizontal".equals(modo) || "paisaje".equals(modo)) return 0; // LANDSCAPE
            return -1; // UNSPECIFIED
        }
    }

    public static void mantenerPantalla(final Activity act, final boolean activo) {
        enUi(new Runnable() {
            public void run() {
                if (activo) {
                    act.getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
                } else {
                    act.getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
                }
            }
        });
    }

    public static void inmersivo(final Activity act) {
        enUi(new Runnable() {
            public void run() {
                View decor = act.getWindow().getDecorView();
                decor.setSystemUiVisibility(0x1000 | 0x4 | 0x2 | 0x100 | 0x200 | 0x400);
            }
        });
    }

    public static void teclado(final Activity act, final boolean mostrar) {
        enUi(new Runnable() {
            public void run() {
                try {
                    InputMethodManager imm = (InputMethodManager) act.getSystemService(
                            Context.INPUT_METHOD_SERVICE);
                    if (imm == null) return;
                    View v = act.getWindow().getDecorView();
                    if (mostrar) imm.showSoftInput(v, InputMethodManager.SHOW_IMPLICIT);
                    else imm.hideSoftInputFromWindow(v.getWindowToken(), 0);
                } catch (Exception ignored) {
                }
            }
        });
    }

    public static void canal(final Context ctx, final String id, final String nombre,
                             final String importancia) {
        if (Build.VERSION.SDK_INT < 26) return;
        enUi(new Runnable() {
            public void run() {
                int imp = 3;
                if ("minima".equals(importancia) || "mínima".equals(importancia)) imp = 1;
                else if ("baja".equals(importancia)) imp = 2;
                else if ("alta".equals(importancia)) imp = 4;
                else if ("maxima".equals(importancia) || "máxima".equals(importancia)) imp = 5;
                NotificationManager nm = (NotificationManager) ctx.getSystemService(
                        Context.NOTIFICATION_SERVICE);
                if (nm != null) {
                    nm.createNotificationChannel(new NotificationChannel(
                            id == null ? "forja" : id,
                            nombre == null ? "Forja" : nombre, imp));
                }
            }
        });
    }

    public static void notificacion(final Context ctx, final int id, final String canal,
                                    final String titulo, final String mensaje) {
        enUi(new Runnable() {
            public void run() {
                try {
                    NotificationManager nm = (NotificationManager) ctx.getSystemService(
                            Context.NOTIFICATION_SERVICE);
                    if (nm == null) return;
                    Notification.Builder b;
                    if (Build.VERSION.SDK_INT >= 26) {
                        b = new Notification.Builder(ctx,
                                canal == null || canal.isEmpty() ? "forja" : canal);
                    } else {
                        b = new Notification.Builder(ctx);
                    }
                    b.setContentTitle(titulo == null ? "Forja" : titulo);
                    b.setContentText(mensaje == null ? "" : mensaje);
                    int icono = ctx.getApplicationInfo().icon;
                    if (icono == 0) icono = android.R.drawable.ic_dialog_info;
                    b.setSmallIcon(icono);
                    nm.notify(id, b.build());
                } catch (Exception ignored) {
                }
            }
        });
    }

    public static void cancelarNotificacion(final Context ctx, final int id) {
        enUi(new Runnable() {
            public void run() {
                try {
                    NotificationManager nm = (NotificationManager) ctx.getSystemService(
                            Context.NOTIFICATION_SERVICE);
                    if (nm != null) nm.cancel(id);
                } catch (Exception ignored) {
                }
            }
        });
    }

    public static void compartirTexto(final Context ctx, final String texto) {
        enUi(new Runnable() {
            public void run() {
                try {
                    Intent i = new Intent(Intent.ACTION_SEND);
                    i.setType("text/plain");
                    i.putExtra(Intent.EXTRA_TEXT, texto == null ? "" : texto);
                    ctx.startActivity(Intent.createChooser(i, "Compartir"));
                } catch (Exception ignored) {
                }
            }
        });
    }

    public static void abrirUrl(final Context ctx, final String url) {
        enUi(new Runnable() {
            public void run() {
                try {
                    Intent i = new Intent(Intent.ACTION_VIEW, Uri.parse(url));
                    ctx.startActivity(i);
                } catch (Exception ignored) {
                }
            }
        });
    }

    public static void clipboardCopiar(final Context ctx, final String texto) {
        enUi(new Runnable() {
            public void run() {
                try {
                    ClipboardManager cm = (ClipboardManager) ctx.getSystemService(
                            Context.CLIPBOARD_SERVICE);
                    if (cm != null) cm.setPrimaryClip(ClipData.newPlainText("Forja",
                            texto == null ? "" : texto));
                } catch (Exception ignored) {
                }
            }
        });
    }

    public static String clipboardPegar(final Context ctx) {
        return enUiGet(new Callable<String>() {
            public String call() {
                try {
                    ClipboardManager cm = (ClipboardManager) ctx.getSystemService(
                            Context.CLIPBOARD_SERVICE);
                    if (cm == null || !cm.hasPrimaryClip()) return "";
                    ClipData clip = cm.getPrimaryClip();
                    if (clip == null || clip.getItemCount() == 0) return "";
                    CharSequence txt = clip.getItemAt(0).coerceToText(ctx);
                    return txt == null ? "" : txt.toString();
                } catch (Exception e) {
                    return "";
                }
            }
        }, "");
    }

    public static boolean permisoVerificar(final Activity act, final String permiso) {
        Boolean ok = enUiGet(new Callable<Boolean>() {
            public Boolean call() {
                return act.checkSelfPermission(permiso) == PackageManager.PERMISSION_GRANTED;
            }
        }, Boolean.FALSE);
        return ok != null && ok.booleanValue();
    }

    public static void permisoSolicitar(final Activity act, final String permiso) {
        enUi(new Runnable() {
            public void run() {
                try {
                    act.requestPermissions(new String[] { permiso }, 7001);
                } catch (Exception ignored) {
                }
            }
        });
    }

    // ── almacenamiento seguro (Android KeyStore AES/GCM) ────────────────
    private static SecretKey forjaClaveAes(String alias) throws Exception {
        KeyStore ks = KeyStore.getInstance("AndroidKeyStore");
        ks.load(null);
        KeyStore.SecretKeyEntry entrada = (KeyStore.SecretKeyEntry) ks.getEntry(alias, null);
        if (entrada != null) return entrada.getSecretKey();
        KeyGenerator kg = KeyGenerator.getInstance(
                KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore");
        kg.init(new KeyGenParameterSpec.Builder(alias,
                KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .build());
        return kg.generateKey();
    }

    public static void guardarSeguro(final Context ctx, final String clave,
                                     final String secreto) {
        // KeyStore/SharedPreferences son thread-safe: no hace falta hilo UI.
        try {
            SecretKey k = forjaClaveAes("forja_" + clave);
            Cipher c = Cipher.getInstance("AES/GCM/NoPadding");
            c.init(Cipher.ENCRYPT_MODE, k);
            byte[] iv = c.getIV();
            byte[] ct = c.doFinal((secreto == null ? "" : secreto)
                    .getBytes(StandardCharsets.UTF_8));
            String val = Base64.encodeToString(iv, Base64.NO_WRAP) + ":"
                    + Base64.encodeToString(ct, Base64.NO_WRAP);
            ctx.getSharedPreferences("forja_seguro", Context.MODE_PRIVATE)
                    .edit().putString(clave, val).apply();
        } catch (Exception ignored) {
        }
    }

    public static String leerSeguro(final Context ctx, final String clave) {
        try {
            String val = ctx.getSharedPreferences("forja_seguro",
                    Context.MODE_PRIVATE).getString(clave, null);
            if (val == null) return "";
            int sep = val.indexOf(':');
            if (sep < 0) return "";
            byte[] iv = Base64.decode(val.substring(0, sep), Base64.NO_WRAP);
            byte[] ct = Base64.decode(val.substring(sep + 1), Base64.NO_WRAP);
            SecretKey k = forjaClaveAes("forja_" + clave);
            Cipher c = Cipher.getInstance("AES/GCM/NoPadding");
            c.init(Cipher.DECRYPT_MODE, k, new GCMParameterSpec(128, iv));
            return new String(c.doFinal(ct), StandardCharsets.UTF_8);
        } catch (Exception e) {
            return "";
        }
    }

    // ── sensores y GPS ───────────────────────────────────────────────────
    public static double[] sensores(final Context ctx, final String tipo) {
        final int sensorTipo = "giroscopio".equals(tipo)
                ? Sensor.TYPE_GYROSCOPE : Sensor.TYPE_ACCELEROMETER;
        final double[][] out = new double[1][];
        final CountDownLatch latch = new CountDownLatch(1);
        final SensorEventListener[] holder = new SensorEventListener[1];
        enUi(new Runnable() {
            public void run() {
                try {
                    SensorManager sm = (SensorManager) ctx.getSystemService(
                            Context.SENSOR_SERVICE);
                    if (sm == null) return;
                    Sensor s = sm.getDefaultSensor(sensorTipo);
                    if (s == null) return;
                    SensorEventListener l = new SensorEventListener() {
                        public void onSensorChanged(SensorEvent ev) {
                            if (ev.values.length >= 3 && out[0] == null) {
                                out[0] = new double[] {
                                        ev.values[0], ev.values[1], ev.values[2]};
                                latch.countDown();
                            }
                        }
                        public void onAccuracyChanged(Sensor sensor, int acc) {
                        }
                    };
                    holder[0] = l;
                    sm.registerListener(l, s, SensorManager.SENSOR_DELAY_UI);
                } catch (Exception ignored) {
                }
            }
        });
        try {
            latch.await(700, TimeUnit.MILLISECONDS);
        } catch (Exception ignored) {
        }
        enUi(new Runnable() {
            public void run() {
                try {
                    if (holder[0] != null) {
                        SensorManager sm = (SensorManager) ctx.getSystemService(
                                Context.SENSOR_SERVICE);
                        if (sm != null) sm.unregisterListener(holder[0]);
                    }
                } catch (Exception ignored) {
                }
            }
        });
        return out[0] == null ? new double[0] : out[0];
    }

    private static double[] ubicacionDe(Location l) {
        if (l == null) return null;
        return new double[] {
                l.getLatitude(), l.getLongitude(), l.getAltitude(), l.getAccuracy()};
    }

    public static double[] ubicacion(final Context ctx) {
        try {
            final LocationManager lm = (LocationManager) ctx.getSystemService(
                    Context.LOCATION_SERVICE);
            if (lm == null) return new double[] {0, 0, 0, 10};
            Location mejor = null;
            for (String p : lm.getProviders(true)) {
                Location l = lm.getLastKnownLocation(p);
                if (l != null && (mejor == null || l.getTime() > mejor.getTime())) {
                    mejor = l;
                }
            }
            if (mejor != null) return ubicacionDe(mejor);
            // Sin última conocida: pedir un fix puntual y esperar hasta 3 s.
            if (Looper.myLooper() == Looper.getMainLooper()) {
                return new double[] {0, 0, 0, 10};
            }
            final double[][] res = new double[1][];
            final CountDownLatch latch = new CountDownLatch(1);
            final LocationListener[] holder = new LocationListener[1];
            enUi(new Runnable() {
                public void run() {
                    try {
                        String prov = "gps";
                        if (!lm.isProviderEnabled(LocationManager.GPS_PROVIDER)
                                && lm.isProviderEnabled(LocationManager.NETWORK_PROVIDER)) {
                            prov = LocationManager.NETWORK_PROVIDER;
                        }
                        LocationListener l = new LocationListener() {
                            public void onLocationChanged(Location loc) {
                                if (res[0] == null) {
                                    res[0] = ubicacionDe(loc);
                                    latch.countDown();
                                }
                            }
                            public void onStatusChanged(String p, int s, Bundle b) {
                            }
                            public void onProviderEnabled(String p) {
                            }
                            public void onProviderDisabled(String p) {
                            }
                        };
                        holder[0] = l;
                        lm.requestSingleUpdate(prov, l, Looper.getMainLooper());
                    } catch (Exception e) {
                        latch.countDown();
                    }
                }
            });
            esperar(latch, 3000);
            if (holder[0] != null) {
                final LocationListener l = holder[0];
                enUi(new Runnable() {
                    public void run() {
                        try { lm.removeUpdates(l); } catch (Exception ignored) {}
                    }
                });
            }
            if (res[0] != null) return res[0];
            return new double[] {0, 0, 0, 10};
        } catch (Exception e) {
            return new double[] {0, 0, 0, 10};
        }
    }

    // ── biometría ───────────────────────────────────────────────────────
    public static boolean biometria(final Activity act, final String titulo) {
        if (Build.VERSION.SDK_INT < 28) return false;
        final CountDownLatch latch = new CountDownLatch(1);
        final boolean[] ok = new boolean[] {false};
        enUi(new Runnable() {
            public void run() {
                try {
                    Executor ex = new Executor() {
                        public void execute(Runnable r) {
                            r.run();
                        }
                    };
                    BiometricPrompt.Builder b = new BiometricPrompt.Builder(act)
                            .setTitle(titulo == null || titulo.isEmpty()
                                    ? "Autenticación" : titulo);
                    if (Build.VERSION.SDK_INT >= 30) {
                        b.setAllowedAuthenticators(
                                android.hardware.biometrics.BiometricManager.Authenticators
                                        .BIOMETRIC_STRONG
                                | android.hardware.biometrics.BiometricManager.Authenticators
                                        .DEVICE_CREDENTIAL);
                    } else {
                        b.setDeviceCredentialAllowed(true);
                    }
                    BiometricPrompt bp = b.build();
                    bp.authenticate(new CancellationSignal(), ex,
                            new BiometricPrompt.AuthenticationCallback() {
                                public void onAuthenticationSucceeded(
                                        BiometricPrompt.AuthenticationResult r) {
                                    ok[0] = true;
                                    latch.countDown();
                                }
                                public void onAuthenticationError(int e, CharSequence s) {
                                    latch.countDown();
                                }
                                public void onAuthenticationFailed() {
                                }
                            });
                } catch (Throwable e) {
                    latch.countDown();
                }
            }
        });
        try {
            latch.await(30, TimeUnit.SECONDS);
        } catch (Exception ignored) {
        }
        return ok[0];
    }

    // ── cámara y escaneo QR ─────────────────────────────────────────────
    private static final int REQ_FOTO = 7101;
    private static final int REQ_QR_SCAN = 7102;
    private static final int REQ_QR_FOTO = 7103;
    private static volatile CountDownLatch esperaResultado;
    private static volatile int codigoEsperado;
    private static volatile Uri uriFoto;
    private static volatile String ultimoResultado = "";
    private static volatile int ultimoCodigo = -1;
    private static volatile Intent ultimoIntent;

    static void onActivityResult(int requestCode, int resultCode, Intent data) {
        if (requestCode != codigoEsperado) return;
        ultimoCodigo = resultCode;
        ultimoIntent = data;
        CountDownLatch l = esperaResultado;
        if (l != null) l.countDown();
    }

    static void onRequestPermissionsResult(int requestCode, String[] permissions,
                                           int[] grantResults) {
        // Los permisos runtime se consultan con permisoVerificar(); no bloquean.
    }

    private static File dirFotos(Context ctx) {
        File d = new File(ctx.getFilesDir(), "fotos");
        if (!d.exists()) d.mkdirs();
        return d;
    }

    private static String guardarBitmap(Context ctx, Bitmap bmp) {
        try {
            File f = new File(dirFotos(ctx), "foto_" + System.currentTimeMillis() + ".png");
            FileOutputStream fos = new FileOutputStream(f);
            bmp.compress(Bitmap.CompressFormat.PNG, 100, fos);
            fos.close();
            return f.getAbsolutePath();
        } catch (Exception e) {
            return "";
        }
    }

    private static String copiarUriAArchivo(Context ctx, Uri uri) {
        try {
            File f = new File(dirFotos(ctx), "foto_" + System.currentTimeMillis() + ".jpg");
            InputStream in = ctx.getContentResolver().openInputStream(uri);
            if (in == null) return "";
            OutputStream out = new FileOutputStream(f);
            byte[] buf = new byte[16384];
            int n;
            while ((n = in.read(buf)) > 0) out.write(buf, 0, n);
            in.close();
            out.close();
            return f.getAbsolutePath();
        } catch (Exception e) {
            return "";
        }
    }

    private static Intent intentCamara(Context ctx, boolean paraQr) {
        Intent i = new Intent(MediaStore.ACTION_IMAGE_CAPTURE);
        uriFoto = null;
        try {
            ContentValues valores = new ContentValues();
            valores.put(MediaStore.Images.Media.DISPLAY_NAME,
                    "forja_" + System.currentTimeMillis() + ".jpg");
            valores.put(MediaStore.Images.Media.MIME_TYPE, "image/jpeg");
            Uri uri = ctx.getContentResolver().insert(
                    MediaStore.Images.Media.EXTERNAL_CONTENT_URI, valores);
            if (uri != null) {
                uriFoto = uri;
                i.putExtra(MediaStore.EXTRA_OUTPUT, uri);
                i.addFlags(Intent.FLAG_GRANT_WRITE_URI_PERMISSION
                        | Intent.FLAG_GRANT_READ_URI_PERMISSION);
            }
        } catch (Exception ignored) {
        }
        return i;
    }

    private static CountDownLatch lanzarResultado(final Activity act, final Intent intent,
                                                  final int codigo) {
        final CountDownLatch latch = new CountDownLatch(1);
        enUi(new Runnable() {
            public void run() {
                try {
                    esperaResultado = latch;
                    codigoEsperado = codigo;
                    ultimoCodigo = -1;
                    ultimoIntent = null;
                    act.startActivityForResult(intent, codigo);
                } catch (Exception e) {
                    ultimoCodigo = -1;
                    latch.countDown();
                }
            }
        });
        return latch;
    }

    private static void esperar(CountDownLatch latch, long ms) {
        long fin = System.currentTimeMillis() + ms;
        while (System.currentTimeMillis() < fin) {
            try {
                if (latch.await(40, TimeUnit.MILLISECONDS)) break;
            } catch (InterruptedException e) {
                break;
            }
            try {
                bombearNativo();
            } catch (Throwable ignored) {
            }
        }
        try {
            bombearNativo();
        } catch (Throwable ignored) {
        }
    }

    public static String camaraFoto(final Activity act) {
        final Intent intent = intentCamara(act, false);
        CountDownLatch latch = lanzarResultado(act, intent, REQ_FOTO);
        esperar(latch, 60000);
        if (ultimoCodigo != Activity.RESULT_OK) return "";
        String ruta = "";
        if (uriFoto != null) {
            ruta = copiarUriAArchivo(act, uriFoto);
            try { act.getContentResolver().delete(uriFoto, null, null); } catch (Exception ignored) {}
        }
        if (ruta.isEmpty() && ultimoIntent != null && ultimoIntent.getExtras() != null) {
            Object b = ultimoIntent.getExtras().get("data");
            if (b instanceof Bitmap) ruta = guardarBitmap(act, (Bitmap)b);
        }
        return ruta;
    }

    private static String decodificarQrPixeles(int w, int h, int[] pix) {
        try {
            Class<?> srcCls = Class.forName("com.google.zxing.RGBLuminanceSource");
            Object source = srcCls.getConstructor(int.class, int.class, int[].class)
                    .newInstance(w, h, pix);
            Class<?> lumCls = Class.forName("com.google.zxing.LuminanceSource");
            Class<?> binCls = Class.forName("com.google.zxing.common.HybridBinarizer");
            Object bin = binCls.getConstructor(lumCls).newInstance(source);
            Class<?> bmpCls = Class.forName("com.google.zxing.BinaryBitmap");
            Object bb = bmpCls.getConstructor(Class.forName("com.google.zxing.Binarizer"))
                    .newInstance(bin);
            Class<?> readerCls = Class.forName("com.google.zxing.MultiFormatReader");
            Object reader = readerCls.newInstance();
            java.util.Map<Object, Object> hints = new java.util.HashMap<Object, Object>();
            Class<?> hintCls = Class.forName("com.google.zxing.DecodeHintType");
            Object tryHarder = hintCls.getField("TRY_HARDER").get(null);
            hints.put(tryHarder, Boolean.TRUE);
            try {
                readerCls.getMethod("setHints", java.util.Map.class).invoke(reader, hints);
            } catch (Exception ignored) {
            }
            Object res = readerCls.getMethod("decode", bmpCls).invoke(reader, bb);
            Object txt = res.getClass().getMethod("getText").invoke(res);
            return txt == null ? "" : txt.toString();
        } catch (Throwable t) {
            return "";
        }
    }

    private static String decodificarQrEscalado(Bitmap bmp) {
        if (bmp == null) return "";
        try {
            int w = bmp.getWidth(), h = bmp.getHeight();
            int[] pix = new int[w * h];
            bmp.getPixels(pix, 0, w, 0, 0, w, h);
            return decodificarQrPixeles(w, h, pix);
        } catch (Throwable t) {
            return "";
        }
    }

    private static int[] reducirPixeles(int[] src, int sw, int sh, int dw, int dh) {
        int[] out = new int[dw * dh];
        for (int y = 0; y < dh; y++) {
            int sy0 = (int)((long)y * sh / dh);
            int sy1 = Math.max(sy0 + 1, (int)((long)(y + 1) * sh / dh));
            for (int x = 0; x < dw; x++) {
                int sx0 = (int)((long)x * sw / dw);
                int sx1 = Math.max(sx0 + 1, (int)((long)(x + 1) * sw / dw));
                long r = 0, g = 0, b = 0;
                int n = 0;
                for (int sy = sy0; sy < sy1; sy++) {
                    int fila = sy * sw;
                    for (int sx = sx0; sx < sx1; sx++) {
                        int p = src[fila + sx];
                        r += (p >> 16) & 255;
                        g += (p >> 8) & 255;
                        b += p & 255;
                        n++;
                    }
                }
                out[y * dw + x] = 0xFF000000
                        | ((int)(r / n) << 16)
                        | ((int)(g / n) << 8)
                        | (int)(b / n);
            }
        }
        return out;
    }

    private static String decodificarQrBitmap(Bitmap bmp) {
        if (bmp == null) return "";
        try {
            int sw = bmp.getWidth(), sh = bmp.getHeight();
            int[] src = new int[sw * sh];
            bmp.getPixels(src, 0, sw, 0, 0, sw, sh);
            // Fotos de cámara 12MP tienen moiré de pantalla: bajar con promedio
            // de área (no createScaledBitmap) y probar varios tamaños.
            for (int max : new int[] {1200, 800, 1400}) {
                int dw = sw, dh = sh;
                if (sw > max || sh > max) {
                    float f = Math.min((float)max / sw, (float)max / sh);
                    dw = Math.max(1, (int)(sw * f));
                    dh = Math.max(1, (int)(sh * f));
                }
                int[] pix = (dw == sw && dh == sh)
                        ? src : reducirPixeles(src, sw, sh, dw, dh);
                String r = decodificarQrPixeles(dw, dh, pix);
                if (!r.isEmpty()) return r;
            }
        } catch (Throwable t) {
            return "";
        }
        return "";
    }

    public static String escanearQr(final Activity act) {
        // 1) Si está instalado el Barcode Scanner clásico, usarlo directo.
        Intent scan = new Intent("com.google.zxing.client.android.SCAN");
        scan.putExtra("SCAN_MODE", "QR_CODE_MODE");
        try {
            if (act.getPackageManager().resolveActivity(scan, 0) != null) {
                CountDownLatch latch = lanzarResultado(act, scan, REQ_QR_SCAN);
                esperar(latch, 60000);
                if (ultimoCodigo == Activity.RESULT_OK && ultimoIntent != null) {
                    String r = ultimoIntent.getStringExtra("SCAN_RESULT");
                    if (r != null) return r;
                }
                return "";
            }
        } catch (Exception ignored) {
        }
        // 2) Sacar foto con la cámara y decodificar con ZXing (si está en el classpath).
        final Intent intent = intentCamara(act, true);
        CountDownLatch latch = lanzarResultado(act, intent, REQ_QR_FOTO);
        esperar(latch, 60000);
        if (ultimoCodigo != Activity.RESULT_OK) return "";
        Bitmap bmp = null;
        if (uriFoto != null) {
            try {
                InputStream in = act.getContentResolver().openInputStream(uriFoto);
                bmp = BitmapFactory.decodeStream(in);
                if (in != null) in.close();
            } catch (Exception ignored) {
            }
            try { act.getContentResolver().delete(uriFoto, null, null); } catch (Exception ignored) {}
        }
        if (bmp == null && ultimoIntent != null && ultimoIntent.getExtras() != null) {
            Object b = ultimoIntent.getExtras().get("data");
            if (b instanceof Bitmap) bmp = (Bitmap)b;
        }
        return decodificarQrBitmap(bmp);
    }
}
