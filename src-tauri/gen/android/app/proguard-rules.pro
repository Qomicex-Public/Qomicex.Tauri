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

# JNI 契约类与方法名由 native 代码按名称查找，release minify 不可重命名/裁剪。
-keep class com.tauri_app.qomicex_launcher.StorageAccess {
    public static *;
}
# UpdateInstaller.installApk 由 Rust 通过 JNI 按名称调用，release minify 必须保留类名与方法
-keep class com.tauri_app.qomicex_launcher.UpdateInstaller {
    public static boolean installApk(android.content.Context, java.lang.String);
}
# RendererPlugins.queryJson 由 Rust 通过 JNI 反射调用，release minify 必须保留类名与方法
-keep class com.tauri_app.qomicex_launcher.RendererPlugins {
    public static java.lang.String queryJson(android.content.Context);
}
# PlatformBridge 的 @JvmStatic 方法由 Rust 通过 JNI 按名称调用，release minify 不可裁剪/重命名
-keep class com.qomicex.platform.PlatformBridge {
    public static *;
    native <methods>;
}
# native 方法由 JNI/RegisterNatives 按名称绑定；keepclasseswithmembers 才会阻止裁剪
-keepclasseswithmembers,includedescriptorclasses class * {
    native <methods>;
}