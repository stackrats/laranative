// The purchases plugin's Android library: Tauri's build includes it in the app's Gradle build, as
// `:laranative-plugin-purchases`, when the app's native/Cargo.toml depends on the plugin.
import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("com.android.library")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "com.laranative.plugin.purchases"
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
    // Google Play Billing
    implementation("com.android.billingclient:billing:8.3.0")
}
