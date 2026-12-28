plugins { alias(libs.plugins.android.application) }

android {
    namespace = "com.forja.gui"
    compileSdk { version = release(37) }

    defaultConfig {
        applicationId = "com.forja.gui"
        minSdk = 23
        targetSdk = 37
        versionCode = 1
        versionName = "0.14.0"
    }

    sourceSets["main"].jniLibs.srcDir(rootProject.file("../../../dist/android"))
}

dependencies {
    // Sólo para decodificar QR desde foto por reflexión (opcional en AAR).
    implementation("com.google.zxing:core:3.5.3")
}
