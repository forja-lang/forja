package com.forja.gui;

import android.app.NativeActivity;
import android.content.Intent;

/** NativeActivity con puente de resultados (cámara/QR/permisos). */
public class ForjaActivity extends NativeActivity {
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
