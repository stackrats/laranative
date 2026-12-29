// The video plugin's Android library: Tauri's build includes it in the app's Gradle build, as
// `:laranative-plugin-video`, when the app's native/Cargo.toml depends on the plugin.
import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("com.android.library")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "com.laranative.plugin.video"
    compileSdk = 36

    defaultConfig {
        minSdk = 26
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_1_8
        targetCompatibility = JavaVersion.VERSION_1_8
    }
}

kotlin {
    compilerOptions {
        jvmTarget = JvmTarget.JVM_1_8
    }
}

dependencies {
    // LaraNative's bridge: the plugin interface (NativePlugin), and what it brings.
    implementation(project(":tauri-plugin-laranative"))
    // Media3 UI 1.11 requires Kotlin 2.2. Keep both modules on the same compatible release.
    implementation("androidx.media3:media3-exoplayer:1.10.2")
    implementation("androidx.media3:media3-ui:1.10.2")
}
