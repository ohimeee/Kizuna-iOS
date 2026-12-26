import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("com.android.library")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.serialization")
}

android {
    namespace = "app.kizuna.mihon"
    compileSdk = 37
    defaultConfig { minSdk = 26 }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

kotlin { compilerOptions { jvmTarget = JvmTarget.JVM_17 } }

dependencies {
    implementation(project(":tauri-android"))
    implementation("com.fasterxml.jackson.core:jackson-databind:2.15.3")
    // ActivityResult for the local source's folder picker (as the browser plugin has it).
    implementation("androidx.appcompat:appcompat:1.6.0")

    // What Mihon extensions link against, as in Mihon's app (`api`: the app's background worker
    // uses the same classes).
    api("com.squareup.okhttp3:okhttp:5.5.1")
    api("com.squareup.okhttp3:logging-interceptor:5.5.1")
    api("com.squareup.okhttp3:okhttp-brotli:5.5.1")
    api("com.squareup.okhttp3:okhttp-dnsoverhttps:5.5.1")
    api("com.squareup.okhttp3:okhttp-zstd:5.5.1")
    api("org.jsoup:jsoup:1.23.2")
    api("io.reactivex:rxjava:1.3.8")
    api("uy.kohesive.injekt:injekt-core:1.16.1")
    api("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.11.0")
    api("org.jetbrains.kotlinx:kotlinx-serialization-json:1.12.0")
    api("org.jetbrains.kotlinx:kotlinx-serialization-json-okio:1.12.0")
    api("org.jetbrains.kotlinx:kotlinx-serialization-protobuf:1.12.0")
    api("io.github.pdvrieze.xmlutil:core-android:1.0.2")
    api("io.github.pdvrieze.xmlutil:serialization:1.0.2")
    api("androidx.preference:preference-ktx:1.2.1")
    api("com.github.zhanghai.quickjs-java:quickjs-android:547f5b1597")
}
