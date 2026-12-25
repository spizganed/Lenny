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
        // Releases: -PlennyVersion=2.1.0
        versionName = providers.gradleProperty("lennyVersion").getOrElse("2.0.0-dev")
        versionCode = versionName!!.substringBefore('-').split('.').fold(0) { all, n -> all * 100 + n.toInt() }
    }

    // All releases need the same key, or no phone takes the update. How: packaging/README.md
    val keys = System.getenv("LENNY_KEYSTORE")
    if (keys != null) signingConfigs.create("release") {
        storeFile = file(keys)
        storePassword = System.getenv("LENNY_KEYSTORE_PASSWORD")
        keyAlias = "lenny"
        keyPassword = storePassword
    }

    buildTypes {
        // Next to the released app, and as fast as a release: a debuggable
        // Compose app drops frames, so motion cannot be judged in it.
        debug {
            applicationIdSuffix = ".dev"
            isDebuggable = false
        }
        release {
            signingConfig = signingConfigs.findByName("release")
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
