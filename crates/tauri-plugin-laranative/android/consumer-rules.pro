# Plugins (NativePlugin): the bridge finds each by the class its library's
# META-INF/services/com.laranative.bridge.NativePlugin names, and makes it with its constructor
# that takes nothing, so R8 keeps both, and the interface's name.
-keepnames class com.laranative.bridge.NativePlugin
-keep class * implements com.laranative.bridge.NativePlugin { public <init>(); }

# Background work (BackgroundWork): JNI calls BackgroundRust.run and BackgroundRust.call by exact
# class and method name, and loads the app's library by invoking the generated Rust object's static
# initialiser via Class.forName.
-keep class com.laranative.bridge.BackgroundRust {
    public static java.lang.String run(java.lang.String);
    public static java.lang.String call(java.lang.String, java.lang.String);
}
-keep class **.Rust {
    static <clinit>();
}

# HTTPS from Rust (Https): the app's library defines Https.setUp by its exact name, and calls the
# certificate verifier, and reads what it answers, by theirs.
-keep class com.laranative.bridge.Https {
    static void setUp(android.content.Context);
}
-keep,includedescriptorclasses class org.rustls.platformverifier.** { *; }

# WorkManager (BackgroundWork) makes its database and its input mergers by reflection, with
# constructors its own rules leave out: R8 took them for granted until the Android Gradle Plugin 9.
-keep class * extends androidx.room.RoomDatabase { <init>(); }
-keep class * extends androidx.work.InputMerger { <init>(); }
