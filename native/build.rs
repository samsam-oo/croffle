//! Generates the Tauri context and the ACL of the three key commands. The
//! engine page gets them through a capability added at start-up for the
//! configured engine origin only.

fn main() {
    let commands = tauri_build::AppManifest::new().commands(&["load_key", "save_key", "clear_key"]);
    if let Err(error) =
        tauri_build::try_build(tauri_build::Attributes::new().app_manifest(commands))
    {
        panic!("tauri-build failed: {error:#}");
    }
}
