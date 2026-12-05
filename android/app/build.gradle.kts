plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "com.xarchive.app"
    compileSdk = 34

    defaultConfig {
        applicationId = "com.xarchive.app"
        minSdk = 26
        targetSdk = 34
        versionCode = 1
        versionName = "0.1.0"
        // 首版只出 arm64；要兼容老机器再加 armeabi-v7a（每个 ABI 都要单独编 .so）
        ndk { abiFilters += listOf("arm64-v8a") }
    }

    sourceSets["main"].jniLibs.srcDirs("src/main/jniLibs")
    sourceSets["main"].kotlin.srcDirs("src/main/kotlin")

    buildTypes {
        release {
            isMinifyEnabled = false
            // 侧载自用：先用 debug 签名，免得额外维护 keystore。
            // 若要上架，换成自己的 release signingConfig。
            signingConfig = signingConfigs.getByName("debug")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions { jvmTarget = "17" }
}

dependencies {
    // 抽帧只用系统 MediaMetadataRetriever，没有第三方依赖
}
