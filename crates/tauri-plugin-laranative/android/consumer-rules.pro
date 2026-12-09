# Plugins (NativePlugin): the bridge finds each by the class its library's
# META-INF/services/com.laranative.bridge.NativePlugin names, and makes it with its constructor
# that takes nothing, so R8 keeps both, and the interface's name.
-keepnames class com.laranative.bridge.NativePlugin
-keep class * implements com.laranative.bridge.NativePlugin { public <init>(); }
