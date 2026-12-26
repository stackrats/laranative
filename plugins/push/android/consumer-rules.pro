# Firebase makes its parts by reflection, with constructors its own rules leave out: R8 took them for
# granted until the Android Gradle Plugin 9.
-keep class * implements com.google.firebase.components.ComponentRegistrar { <init>(); }
