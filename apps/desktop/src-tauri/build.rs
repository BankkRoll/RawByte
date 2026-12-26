//! Generates the permission files for the commands of this app.

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let manifest = tauri_build::AppManifest::new().commands(&[
        "engine_call",
        "engine_cancel",
        "engine_forecast",
        "engine_retry",
        "engine_state",
        "open_page",
        "quit_answer",
        "save_appearance",
    ]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))?;
    Ok(())
}
