//! Deletes the settings of Rawbyte when it closes, after the person chose that.
//!
//! The engine removes everything else itself. It cannot remove these, because it and the window
//! use them until the end.
//!
//! SECURITY: this deletes for good.
//! - Every path comes from the system and ends with the identifier of this app. Nothing comes from
//!   the interface, which only starts the command that the person confirms.
//! - A link is removed itself, and what it leads to stays.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

use serde::Deserialize;
use tauri::{AppHandle, Manager};

/// The command whose reply says that the settings go at the end.
const COMMAND: &str = "data.remove";
/// The web view closes its files a moment after its window.
const CLOSING: Duration = Duration::from_secs(5);
const PAUSE: Duration = Duration::from_millis(100);

/// Set once the person confirmed that the settings go.
#[derive(Default)]
pub(crate) struct Pending(AtomicBool);

#[derive(Deserialize)]
struct Reply {
    data: Removed,
}

#[derive(Deserialize)]
struct Removed {
    settings_on_exit: bool,
}

impl Pending {
    /// Looks at the engine's reply to a command that succeeded.
    pub(crate) fn note(&self, command: &str, reply: &str) {
        let is_chosen = command == COMMAND
            && serde_json::from_str::<Reply>(reply).is_ok_and(|reply| reply.data.settings_on_exit);
        if is_chosen {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    pub(crate) fn is_set(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// Deletes the settings. The engine must have ended and the window must be gone.
///
/// What cannot be deleted stays, because nobody is left to tell.
pub(crate) fn remove_settings(app: &AppHandle) {
    let identifier = &app.config().identifier;
    let paths = app.path();
    let folders = [
        paths.app_local_data_dir(),
        paths.app_data_dir(),
        paths.app_config_dir(),
        paths.app_cache_dir(),
    ];
    let mut places: Vec<PathBuf> = folders.into_iter().flatten().collect();
    if cfg!(target_os = "macos")
        && let Ok(home) = paths.home_dir()
    {
        let library = home.join("Library");
        places.push(library.join("WebKit").join(identifier));
        places.push(
            library
                .join("Preferences")
                .join(format!("{identifier}.plist")),
        );
    }
    places.retain(|place| is_ours(place, identifier));
    let start = Instant::now();
    while places.iter().any(|place| remove(place).is_err()) && start.elapsed() < CLOSING {
        thread::sleep(PAUSE);
    }
}

fn is_ours(place: &Path, identifier: &str) -> bool {
    let name = place.file_name().and_then(|name| name.to_str());
    place.is_absolute()
        && !identifier.is_empty()
        && name.is_some_and(|name| name.strip_suffix(".plist").unwrap_or(name) == identifier)
}

/// Removes a folder, a file or a link. One that is not there counts as removed.
fn remove(place: &Path) -> io::Result<()> {
    let result = fs::symlink_metadata(place).and_then(|data| {
        if data.is_file() {
            fs::remove_file(place)
        } else {
            // The standard library follows no link here, neither this one nor one inside.
            fs::remove_dir_all(place)
        }
    });
    match result {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use std::{env, fs, path::Path, process};

    use super::{Pending, is_ours, remove};

    #[test]
    fn only_the_confirmed_reply_leads_to_a_removal() {
        let yes = r#"{"data":{"left":{},"settings_on_exit":true},"summary":"x"}"#;
        let pending = Pending::default();
        pending.note("data.find", yes);
        pending.note("data.remove", &yes.replace("exit\":true", "exit\":false"));
        pending.note("data.remove", "damaged");
        assert!(!pending.is_set());
        pending.note("data.remove", yes);
        assert!(pending.is_set());
    }

    #[test]
    fn only_folders_of_this_app_are_touched() {
        let root = env::temp_dir();
        for (name, expected) in [
            ("io.example.app", true),
            ("io.example.app.plist", true),
            ("io.example.app2", false),
            ("io.example", false),
        ] {
            assert_eq!(is_ours(&root.join(name), "io.example.app"), expected);
        }
        assert!(!is_ours(&root, ""));
        assert!(!is_ours(Path::new("io.example.app"), "io.example.app"));
    }

    #[test]
    fn a_link_goes_and_what_it_leads_to_stays() {
        let root = env::temp_dir().join(format!("rawbyte-removal-{}", process::id()));
        let (outside, settings) = (root.join("outside"), root.join("settings"));
        fs::create_dir_all(settings.join("engine")).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("mine.txt"), "mine").unwrap();
        fs::write(settings.join("engine").join("log"), "x").unwrap();
        link(&outside, &settings.join("link"));
        link(&outside, &root.join("itself"));

        remove(&settings).unwrap();
        remove(&root.join("itself")).unwrap();
        remove(&root.join("missing")).unwrap();
        assert!(!settings.exists());
        assert!(fs::symlink_metadata(root.join("itself")).is_err());
        assert!(outside.join("mine.txt").exists());
        fs::remove_dir_all(&root).unwrap();
    }

    fn link(to: &Path, at: &Path) {
        #[cfg(unix)]
        std::os::unix::fs::symlink(to, at).unwrap();
        #[cfg(windows)]
        {
            let made = process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .args([at, to])
                .output()
                .unwrap();
            assert!(made.status.success(), "{made:?}");
        }
    }
}
