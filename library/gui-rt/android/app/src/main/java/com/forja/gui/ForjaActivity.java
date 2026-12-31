package com.forja.gui;

import android.app.NativeActivity;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.database.ContentObserver;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.provider.Settings;
import android.view.ViewGroup;

/** NativeActivity con puente de resultados (cámara/QR/permisos). */
public class ForjaActivity extends NativeActivity {
    private static native void nativeAtras();
    public static native void nativeMargenInferior(int px);

    private ContentObserver obsTasa;
    private final Handler manejadorTasa = new Handler(Looper.getMainLooper());
    private final Runnable latidoTasa = new Runnable() {
        @Override
        public void run() {
            fijarTasaAlta();
            manejadorTasa.postDelayed(this, 1000);
        }
    };

    private boolean puedeTasa() {
        return Build.VERSION.SDK_INT >= 30
            && checkSelfPermission("android.permission.WRITE_SECURE_SETTINGS")
                == PackageManager.PERMISSION_GRANTED;
    }

    private void fijarTasaAlta() {
        if (!puedeTasa()) return;
        try {
            int actual = Settings.Secure.getInt(getContentResolver(), "miui_refresh_rate", 0);
            if (actual != 120) {
                Settings.Secure.putInt(getContentResolver(), "miui_refresh_rate", 120);
            }
        } catch (Throwable ignored) {
        }
    }

    private void registrarObservador() {
        if (obsTasa != null || !puedeTasa()) return;
        obsTasa = new ContentObserver(manejadorTasa) {
            @Override
            public void onChange(boolean selfChange) {
                fijarTasaAlta();
            }
            @Override
            public void onChange(boolean selfChange, Uri uri) {
                fijarTasaAlta();
            }
        };
        try {
            getContentResolver().registerContentObserver(
                Settings.Secure.getUriFor("miui_refresh_rate"), false, obsTasa);
        } catch (Throwable ignored) {
            obsTasa = null;
        }
    }

    private void quitarObservador() {
        if (obsTasa == null) return;
        try {
            getContentResolver().unregisterContentObserver(obsTasa);
        } catch (Throwable ignored) {
        }
        obsTasa = null;
    }

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        registrarObservador();
    }

    @Override
    protected void onResume() {
        super.onResume();
        if (puedeTasa()) {
            registrarObservador();
            fijarTasaAlta();
            manejadorTasa.post(latidoTasa);
        }
    }

    @Override
    protected void onPause() {
        manejadorTasa.removeCallbacks(latidoTasa);
        quitarObservador();
        super.onPause();
    }

    @Override
    public void onBackPressed() {
        nativeAtras();
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        ForjaPuente.onActivityResult(requestCode, resultCode, data);
    }

    @Override
    public void onRequestPermissionsResult(int requestCode, String[] permissions,
                                           int[] grantResults) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults);
        ForjaPuente.onRequestPermissionsResult(requestCode, permissions, grantResults);
    }
}
