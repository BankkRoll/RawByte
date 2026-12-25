//! The theme and density, stored outside the interface so that every window agrees on them.

use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::Path,
    sync::{Mutex, PoisonError},
};

use serde::{Deserialize, Serialize, Serializer};
use tauri::{AppHandle, Emitter, Manager, State};

/// The event that carries a changed [`Appearance`] to every window.
const CHANGED: &str = "appearance-changed";
const FILE_NAME: &str = "appearance.json";
/// Far above the size of a real file, so a damaged one cannot fill memory.
const MAX_FILE_BYTES: u64 = 4096;

/// The chosen theme. `System` follows the operating system.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Theme {
    #[default]
    Dark,
    Light,
    System,
}

/// The height of rows and controls.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Density {
    #[default]
    Compact,
    Comfortable,
}

/// How the windows look.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub(crate) struct Appearance {
    pub(crate) theme: Theme,
    pub(crate) density: Density,
}

/// Lets one save finish before the next one starts.
#[derive(Default)]
pub(crate) struct Store(Mutex<()>);

/// Why the appearance could not be saved.
#[derive(Debug, thiserror::Error)]
pub(crate) enum SaveError {
    /// The system names no settings folder, or it cannot be written to.
    #[error("the settings folder cannot be written to")]
    Folder(#[from] io::Error),
    /// The window system refused the change.
    #[error("the window did not accept the change")]
    Window(#[from] tauri::Error),
}

impl Serialize for SaveError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

/// Reads the saved appearance. A missing or damaged file gives the default.
pub(crate) fn load(app: &AppHandle) -> Appearance {
    app.path()
        .app_config_dir()
        .map_or_else(|_| Appearance::default(), |folder| read(&folder))
}

/// Saves the appearance and tells every window.
#[tauri::command(async)]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri hands command arguments over by value"
)]
pub(crate) fn save_appearance(
    app: AppHandle,
    store: State<'_, Store>,
    appearance: Appearance,
) -> Result<(), SaveError> {
    let _turn = store.0.lock().unwrap_or_else(PoisonError::into_inner);
    write(&app.path().app_config_dir()?, appearance)?;
    crate::window::apply(&app, appearance)?;
    app.emit(CHANGED, appearance)?;
    Ok(())
}

fn read(folder: &Path) -> Appearance {
    let mut text = String::new();
    File::open(folder.join(FILE_NAME))
        .and_then(|file| file.take(MAX_FILE_BYTES).read_to_string(&mut text))
        .ok()
        .and_then(|_| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Replaces the file in one step, so a crash leaves either the old or the new one.
fn write(folder: &Path, appearance: Appearance) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    let temporary = folder.join(format!("{FILE_NAME}.new"));
    let mut file = File::create(&temporary)?;
    file.write_all(&serde_json::to_vec(&appearance)?)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&temporary, folder.join(FILE_NAME))
}

#[cfg(test)]
mod tests {
    use std::{env, fs, path::PathBuf, process};

    use super::{Appearance, Density, FILE_NAME, Theme, read, write};

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = env::temp_dir().join(format!("rawbyte-{name}-{}", process::id()));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn put(&self, text: &str) {
            fs::write(self.0.join(FILE_NAME), text).unwrap();
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn returns_what_was_saved() {
        let folder = Folder::new("saved");
        for theme in [Theme::Light, Theme::System, Theme::Dark] {
            let appearance = Appearance {
                theme,
                density: Density::Comfortable,
            };
            write(&folder.0, appearance).unwrap();
            assert_eq!(read(&folder.0), appearance);
        }
        assert_eq!(fs::read_dir(&folder.0).unwrap().count(), 1);
    }

    #[test]
    fn falls_back_to_the_default() {
        let folder = Folder::new("damaged");
        assert_eq!(read(&folder.0), Appearance::default());
        let long = format!("{{\"theme\":\"light\"{}}}", " ".repeat(5000));
        for text in ["", "{", "[]", "{\"theme\":\"blue\"}", "\u{0}", &long] {
            folder.put(text);
            assert_eq!(read(&folder.0), Appearance::default(), "{text:.20}");
        }
    }

    #[test]
    fn keeps_known_values_beside_newer_ones() {
        let folder = Folder::new("newer");
        folder.put("{\"theme\":\"light\",\"contrast\":\"high\"}");
        assert_eq!(read(&folder.0).theme, Theme::Light);
    }

    #[test]
    fn reports_a_folder_that_cannot_be_created() {
        let folder = Folder::new("blocked");
        folder.put("{}");
        let below_a_file = folder.0.join(FILE_NAME).join("settings");
        assert!(write(&below_a_file, Appearance::default()).is_err());
    }
}
