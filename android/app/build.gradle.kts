plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
    id("org.jetbrains.kotlin.plugin.serialization")
}

android {
    namespace = "com.spizganed.lenny"
    compileSdk = 37

    defaultConfig {
        applicationId = "com.spizganed.lenny"
        minSdk = 29
        targetSdk = 36 // 37 blocks the local network until the user grants a permission
        versionCode = 2_00_00
        versionName = "2.0.0-dev"
    }

    buildTypes {
        // Next to the released app, and as fast as a release: a debuggable
        // Compose app drops frames, so motion cannot be judged in it.
        debug {
            applicationIdSuffix = ".dev"
            isDebuggable = false
        }
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"))
        }
    }

    // The licence texts for the settings.
    sourceSets["main"].assets.srcDir("../licenses")

    buildFeatures { compose = true }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

kotlin {
    compilerOptions { jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17) }
}

dependencies {
    implementation(platform("androidx.compose:compose-bom:2026.09.00"))
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.activity:activity-compose:1.13.0")
    implementation("org.jetbrains.kotlinx:kotlinx-serialization-json:1.13.0")
    implementation("com.google.zxing:core:3.6.0")
    testImplementation("junit:junit:4.13.2")
}
