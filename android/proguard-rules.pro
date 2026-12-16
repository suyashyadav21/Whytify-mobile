# Rust calls these Kotlin classes and members by JNI/reflection names. R8 cannot
# see those call sites, so keep their names and members stable in release builds.
-keep class dev.dioxus.main.** { *; }
-keep class com.suyashyadav21.whytify.poc.** { *; }
