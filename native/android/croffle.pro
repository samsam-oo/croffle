# Rust loads this class by name. Tauri discovers the commands
# by reflection; keep their annotations even in optimized release builds.
-keepattributes RuntimeVisibleAnnotations,AnnotationDefault
-keep class app.croffle.client.CrofflePlugin {
    public <init>(...);
    @app.tauri.annotation.Command public <methods>;
}
