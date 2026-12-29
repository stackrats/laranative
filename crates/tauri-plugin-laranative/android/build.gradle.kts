import org.jetbrains.kotlin.gradle.dsl.JvmTarget
import org.jetbrains.kotlin.gradle.plugin.getKotlinPluginVersion

plugins {
    id("com.android.library")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "com.laranative.bridge"
    compileSdk = 36

    defaultConfig {
        minSdk = 26

        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        consumerProguardFiles("consumer-rules.pro")
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro"
            )
        }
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

    // What plugins' code builds on too: the activity they work with is a FragmentActivity.
    api("androidx.core:core-ktx:1.17.0")
    api("androidx.appcompat:appcompat:1.7.1")
    implementation("com.google.android.material:material:1.14.0")
    implementation(project(":tauri-android"))

    // Browser.OpenInApp's Custom Tabs, and photos' capture date and location, from their EXIF
    // Browser 1.10 pulls in Kotlin 2.1, newer than Tauri's Kotlin 1.9 compiler can read.
    implementation("androidx.browser:browser:1.9.0")
    implementation("androidx.exifinterface:exifinterface:1.4.2")

    // Background.WhenOnline: the app's time in the background, once the phone is online. 2.10 is
    // the last that Kotlin 1.9 can read, which apps made before Tauri's CLI 2.12 build with.
    implementation("androidx.work:work-runtime-ktx:2.10.5")
    // Plugins, LaraNative's own (the scanner, maps...) and others', are Android libraries of their
    // own, each with what it needs: the bridge names none of them (NativePlugin).

    // Native screens are drawn with Jetpack Compose, whose compiler has to match the app's Kotlin:
    // Tauri's projects are Kotlin 2.2 since its CLI 2.12, and 1.9.25 before, which existing apps
    // keep. Kotlin 2 comes with one of its own...
    val kotlinVersion = getKotlinPluginVersion()
    "kotlinCompilerPluginClasspath"(
        if (kotlinVersion.startsWith("1.")) {
            "androidx.compose.compiler:compiler:1.5.15"
        } else {
            "org.jetbrains.kotlin:kotlin-compose-compiler-plugin-embeddable:$kotlinVersion"
        },
    )
    // ...with Compose 1.7 and Material 3 1.3, the last that Kotlin 1.9 can read, so both build the
    // same screens. Release builds keep only the icons the screens name.
    implementation(platform("androidx.compose:compose-bom:2025.04.00"))
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-extended")
    // Back in a sheet goes back in it first (BackHandler).
    implementation("androidx.activity:activity-compose:1.10.1")
    // Whether the app's open or the owner left it (AppWatcher).
    implementation("androidx.lifecycle:lifecycle-process:2.10.0")
}
