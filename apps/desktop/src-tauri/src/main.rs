//! The Rawbyte desktop shell.
//!
//! It opens one window around the bundled interface and remembers how that window looks. It
//! starts the engine beside it, passes the calls of the interface on, and opens pages of the
//! website in the browser of the system. It gives the interface no access to files, processes or
//! the network.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod appearance;
mod engine;
mod pages;
mod removal;
mod window;

use tauri::RunEvent;

fn main() -> tauri::Result<()> {
    let app = tauri::Builder::default()
        .manage(appearance::Store::default())
        .manage(engine::Leaving::default())
        .manage(removal::Pending::default())
        .invoke_handler(tauri::generate_handler![
            appearance::save_appearance,
            engine::engine_call,
            engine::engine_cancel,
            engine::engine_forecast,
            engine::engine_retry,
            engine::engine_state,
            engine::quit_answer,
            pages::open_page,
        ])
        .setup(|app| {
            engine::start(app.handle())?;
            window::open_main(app.handle())?;
            Ok(())
        })
        .build(tauri::generate_context!())?;
    app.run(|app, event| {
        // With a code, the app itself asked to end, after the engine closed its files.
        if let RunEvent::ExitRequested {
            code: None, api, ..
        } = event
        {
            api.prevent_exit();
            engine::leave(app);
        }
    });
    Ok(())
}
