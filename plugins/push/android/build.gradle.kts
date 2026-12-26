// The push plugin's Android library: Tauri's build includes it in the app's Gradle build, as
// `:laranative-plugin-push`, when the app's native/Cargo.toml depends on the plugin.
import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("com.android.library")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "com.laranative.plugin.push"
    compileSdk = 36

    defaultConfig {
        minSdk = 26
        consumerProguardFiles("consumer-rules.pro")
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
    // What shows a push's notification while the app is open, which push brings
    implementation(project(":laranative-plugin-notifications"))
    // Firebase Cloud Messaging
    implementation("com.google.firebase:firebase-messaging:24.1.2")
}
