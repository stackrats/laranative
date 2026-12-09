// The scanner plugin's Android library: Tauri's build includes it in the app's Gradle build, as
// `:laranative-plugin-scanner`, when the app's native/Cargo.toml depends on the plugin.
plugins {
    id("com.android.library")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "com.laranative.plugin.scanner"
    compileSdk = 36

    defaultConfig {
        minSdk = 26
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_1_8
        targetCompatibility = JavaVersion.VERSION_1_8
    }
    kotlinOptions {
        jvmTarget = "1.8"
    }
}

dependencies {
    // LaraNative's bridge: the plugin interface (NativePlugin), and what it brings.
    implementation(project(":tauri-plugin-laranative"))
    // CameraX, and ML Kit's barcode reader
    implementation("androidx.camera:camera-camera2:1.5.1")
    implementation("androidx.camera:camera-lifecycle:1.5.1")
    implementation("androidx.camera:camera-view:1.5.1")
    implementation("com.google.android.gms:play-services-mlkit-barcode-scanning:18.1.0")
}
