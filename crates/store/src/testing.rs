//! Helpers for this crate's tests.

use std::path::Path;

use rawbyte_core::Timestamp;

use crate::{Bodies, Context, NewExchange, StoredMessage};

/// Makes `link` lead to the folder `target`, without needing special rights.
pub(crate) fn link_folder(target: &Path, link: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
    // A junction works for every Windows user, unlike a symbolic link.
    #[cfg(windows)]
    {
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([link, target])
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
    }
}

pub(crate) fn message(bodies: &Bodies, bytes: &[u8]) -> StoredMessage {
    let mut writer = bodies.message_writer(None);
    writer.push(bytes).unwrap();
    writer.finish(true).unwrap()
}

pub(crate) fn exchange(bodies: &Bodies, request: &[u8], response: Option<&[u8]>) -> NewExchange {
    NewExchange {
        started: Timestamp::now(),
        duration: None,
        context: Context {
            scheme: Some("https".into()),
            host: Some("app.example".into()),
            port: Some(443),
            ..Context::default()
        },
        connection: None,
        request: message(bodies, request),
        response: response.map(|response| message(bodies, response)),
    }
}
