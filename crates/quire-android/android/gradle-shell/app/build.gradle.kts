// The Android shell around a Rust app: GameActivity (for proper keyboard input) and the app's native library,
// built by ../build.sh into src/main/jniLibs, plus small Java helpers (share, picker, alarms, widget, bedside, text from photos).
plugins {
    id("com.android.application")
}

android {
    namespace = "io.github.quezka.quirers"
    compileSdk = 35
    ndkVersion = System.getenv("NDK_VERSION") ?: "27.2.12479018"

    defaultConfig {
        // preview id: sits beside the kotlin quire ; final = io.github.quezka.quire (replaces in place + imports its db)
        applicationId = "io.github.quezka.quire.preview"
        minSdk = 26
        targetSdk = 34
        versionCode = 1
        versionName = "0.1.0"
        // only the ABIs the Rust lib is built for (tesseract4android brings x86 + armeabi-v7a too)
        ndk { abiFilters += listOf("arm64-v8a", "x86_64") }
    }

    signingConfigs {
        create("demo") {
            storeFile = file(System.getenv("PREVIEW_KEYSTORE") ?: (System.getProperty("user.home") + "/.local/share/quezka-kitdemo/debug.jks"))
            storePassword = "kitdemo"
            keyAlias = "kitdemo"
            keyPassword = "kitdemo"
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            signingConfig = signingConfigs.getByName("demo")
        }
    }

    packaging {
        jniLibs.useLegacyPackaging = false
    }
}

dependencies {
    // One Kotlin standard library: the old jdk7/jdk8 parts are folded into it.
    implementation(platform("org.jetbrains.kotlin:kotlin-bom:1.8.22"))
    implementation("androidx.appcompat:appcompat:1.7.0")
    implementation("androidx.core:core:1.13.1")
    implementation("androidx.games:games-activity:4.4.0")
    // text from photos, offline (= kotlin quire; models in assets/tessdata)
    implementation("cz.adaptech.tesseract4android:tesseract4android:4.7.0")
    implementation("androidx.exifinterface:exifinterface:1.3.7")
}
