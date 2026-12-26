# Add project specific ProGuard rules here.
# You can control the set of applied configuration files using the
# proguardFiles setting in build.gradle.
#
# For more details, see
#   http://developer.android.com/guide/developing/tools/proguard.html

# If your project uses WebView with JS, uncomment the following
# and specify the fully qualified class name to the JavaScript interface
# class:
#-keepclassmembers class fqcn.of.javascript.interface.for.webview {
#   public *;
#}

# Uncomment this to preserve the line number information for
# debugging stack traces.
#-keepattributes SourceFile,LineNumberTable

# If you keep the line number information, uncomment this to
# hide the original source file name.
#-renamesourcefileattribute SourceFile

# --- Kizuna ---
# R8 can't see classes reached only from Rust over JNI (MihonBridge, LibraryUpdateJob,
# KizunaNative) or by reflection (Tauri plugins), and Mihon extensions are loaded at runtime and
# call any API of the libraries they were compiled against, so all of those are kept whole.
# Shrinking still drops unused code from everything else; names stay readable for stack traces.
-dontobfuscate
-keepattributes Signature,*Annotation*,InnerClasses,EnclosingMethod,SourceFile,LineNumberTable,Exceptions

-keep class app.kizuna.** { *; }
-keep class app.tauri.** { *; }
-keep class eu.kanade.** { *; }
-keep class keiyoushi.** { *; }
# rustls-platform-verifier (Rust HTTPS) calls its Kotlin half over JNI.
-keep class org.rustls.platformverifier.** { *; }

# The extension API surface (Mihon's list). Kept whole, without allowoptimization: R8 otherwise
# marks methods final, and an extension that overrides one dies with a LinkageError.
-keep class androidx.preference.** { *; }
-keep class kotlin.** { *; }
-keep class kotlinx.coroutines.** { *; }
-keep class kotlinx.serialization.** { *; }
-keep class okhttp3.** { *; }
-keep class okio.** { *; }
-keep class org.jsoup.** { *; }
-keep class rx.** { *; }
-keep class uy.kohesive.injekt.** { *; }
-keep class app.cash.quickjs.** { *; }
-keep class me.zhanghai.android.** { *; }
-keep class com.squareup.zstd.** { *; }
-keep class nl.adaptivity.xmlutil.** { *; }
-keep class com.fasterxml.jackson.** { *; }
-keep class com.github.luben.zstd.** { *; }
-keep class org.brotli.** { *; }

# RxJava 1 reads these fields through Unsafe.
-keepclassmembers class rx.internal.util.unsafe.*ArrayQueue*Field* {
    long producerIndex;
    long consumerIndex;
}
-keepclassmembers class rx.internal.util.unsafe.BaseLinkedQueueProducerNodeRef {
    rx.internal.util.atomic.LinkedQueueNode producerNode;
}
-keepclassmembers class rx.internal.util.unsafe.BaseLinkedQueueConsumerNodeRef {
    rx.internal.util.atomic.LinkedQueueNode consumerNode;
}

# kotlinx.serialization: keep generated serializers and companions.
-keepclassmembers @kotlinx.serialization.Serializable class ** {
    static ** Companion;
    *** Companion;
    kotlinx.serialization.KSerializer serializer(...);
}
-if @kotlinx.serialization.Serializable class **
-keepclassmembers class <1>$Companion {
    kotlinx.serialization.KSerializer serializer(...);
}
-keepclasseswithmembers class **$$serializer { *; }

-dontwarn **
