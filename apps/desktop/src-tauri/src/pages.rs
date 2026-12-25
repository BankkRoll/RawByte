//! Opens pages of the website in the browser of the system.
//!
//! SECURITY: the interface sends the name of a page and never an address, so a hostile script in it
//! can open these pages and nothing else. The address goes to the system as one value. No shell and
//! no command line is involved, where a part of it could mean something else.

use std::{collections::BTreeMap, io};

use serde::{Serialize, Serializer};

/// The addresses, by the names that the interface uses. It reads the same file.
const PAGES: &str = include_str!("../../src/platform/pages.json");

/// Why a page did not open.
#[derive(Debug, thiserror::Error)]
pub(crate) enum OpenError {
    /// The interface asked for a page that is not in the list.
    #[error("there is no page with this name")]
    Unknown,
    /// The system has no browser, or did not start it.
    #[error("the system did not open the page")]
    System(#[source] io::Error),
}

impl Serialize for OpenError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

fn address_of(page: &str) -> Result<String, OpenError> {
    serde_json::from_str::<BTreeMap<String, String>>(PAGES)
        .ok()
        .and_then(|mut pages| pages.remove(page))
        .ok_or(OpenError::Unknown)
}

/// Opens one page of the website in the browser of the system.
///
/// It is not `async`, because the systems expect these calls on the main thread.
#[tauri::command]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri hands command arguments over by value"
)]
pub(crate) fn open_page(page: String) -> Result<(), OpenError> {
    open(&address_of(&page)?).map_err(OpenError::System)
}

#[cfg(windows)]
fn open(address: &str) -> io::Result<()> {
    opener::open(address).map_err(io::Error::other)
}

#[cfg(target_os = "macos")]
fn open(address: &str) -> io::Result<()> {
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::{NSString, NSURL};

    let is_open = NSURL::URLWithString(&NSString::from_str(address))
        .is_some_and(|url| NSWorkspace::sharedWorkspace().openURL(&url));
    if is_open {
        Ok(())
    } else {
        Err(io::ErrorKind::NotFound.into())
    }
}

#[cfg(target_os = "linux")]
fn open(address: &str) -> io::Result<()> {
    use gio::prelude::AppLaunchContextExt;

    let context = gio::AppLaunchContext::new();
    // COMPAT: an AppImage sets these for its own libraries, and a browser would load them too.
    if std::env::var_os("APPIMAGE").is_some() {
        for name in [
            "GDK_PIXBUF_MODULE_FILE",
            "GIO_EXTRA_MODULES",
            "GIO_MODULE_DIR",
            "GTK_PATH",
            "LD_LIBRARY_PATH",
        ] {
            context.unsetenv(name);
        }
    }
    gio::AppInfo::launch_default_for_uri(address, Some(&context)).map_err(io::Error::other)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_only_pages_of_the_website() {
        let pages: BTreeMap<String, String> = serde_json::from_str(PAGES).unwrap();
        assert!(!pages.is_empty());
        for (name, address) in pages {
            let path = address
                .strip_prefix("https://bankkroll.github.io/RawByte/")
                .unwrap();
            assert!(
                path.bytes()
                    .all(|byte| byte.is_ascii_lowercase() || matches!(byte, b'/' | b'-')),
                "{address}"
            );
            assert_eq!(address_of(&name).unwrap(), address);
        }
    }

    #[test]
    fn refuses_everything_that_is_not_a_name() {
        for page in [
            "",
            "Terms",
            "terms ",
            "https://bankkroll.github.io/RawByte/terms/",
            "https://example.com/",
            "file:///C:/Windows/System32/calc.exe",
            "calc.exe",
            "terms\" & calc",
        ] {
            assert!(
                matches!(open_page(page.to_owned()), Err(OpenError::Unknown)),
                "{page}"
            );
        }
    }
}
