//! The Rawbyte desktop shell.
//!
//! It opens one window around the bundled interface and remembers how that window looks. It gives
//! the interface no access to files, processes or the network.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod appearance;
mod window;

fn main() -> tauri::Result<()> {
    tauri::Builder::default()
        .manage(appearance::Store::default())
        .invoke_handler(tauri::generate_handler![appearance::save_appearance])
        .setup(|app| {
            window::open_main(app.handle())?;
            Ok(())
        })
        .run(tauri::generate_context!())
}
