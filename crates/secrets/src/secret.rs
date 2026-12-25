//! The secret type.

use std::fmt;

use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

/// Name shown instead of a secret, such as `{{admin.token}}`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Label(String);

/// A label contains a character that is not allowed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LabelError;

impl fmt::Display for LabelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("use `identity.field` with letters, digits, `_` and `-`")
    }
}

impl std::error::Error for LabelError {}

impl Label {
    /// Creates a label from an identity and field name.
    ///
    /// Names are limited so that a label can never contain template syntax or a line break.
    pub fn new(identity: &str, field: &str) -> Result<Self, LabelError> {
        let valid = |part: &str| {
            !part.is_empty()
                && part.len() <= 64
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        };
        if valid(identity) && valid(field) {
            Ok(Self(format!("{identity}.{field}")))
        } else {
            Err(LabelError)
        }
    }
}

impl fmt::Display for Label {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{{{{{}}}}}", self.0)
    }
}

/// Why a secret was read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AccessReason {
    /// Placed into an outgoing request by the engine.
    Send,
    /// Shown to a person who asked for it.
    RevealToPerson,
    /// Written to the system keychain.
    Store,
    /// Loaded into a [`crate::Redactor`].
    Redact,
    /// Used by a transform on this machine, such as signing a value. Nothing was sent.
    Transform,
}

/// Receives a record of every read.
pub trait AccessLog {
    /// Records that the secret with this label was read.
    fn record(&self, label: &Label, reason: AccessReason);
}

/// A sensitive value.
///
/// SECURITY: there is no `Display`, `Serialize`, `Clone` or `PartialEq`. `Debug` prints the label.
/// The only way to read the value is [`Secret::expose`], which records the access.
pub struct Secret {
    label: Label,
    value: Zeroizing<Vec<u8>>,
}

impl Secret {
    /// Takes ownership of a value.
    pub fn new(label: Label, value: Vec<u8>) -> Self {
        Self {
            label,
            value: Zeroizing::new(value),
        }
    }

    /// Name that is safe to show and store.
    pub const fn label(&self) -> &Label {
        &self.label
    }

    /// Gives the value to `use_value` after recording the read.
    ///
    /// The value is only borrowed, so keeping it needs a deliberate copy that a reviewer can see.
    pub fn expose<R>(
        &self,
        reason: AccessReason,
        log: &dyn AccessLog,
        use_value: impl FnOnce(&[u8]) -> R,
    ) -> R {
        log.record(&self.label, reason);
        use_value(&self.value)
    }

    /// Compares with untrusted input without leaking where the values differ.
    pub fn matches(&self, other: &[u8]) -> bool {
        self.value.ct_eq(other).into()
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Secret({})", self.label)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::{AccessLog, AccessReason, Label, Secret};

    #[derive(Default)]
    struct Log(RefCell<Vec<(String, AccessReason)>>);

    impl AccessLog for Log {
        fn record(&self, label: &Label, reason: AccessReason) {
            self.0.borrow_mut().push((label.to_string(), reason));
        }
    }

    fn token() -> Secret {
        Secret::new(Label::new("admin", "token").unwrap(), b"hunter2".to_vec())
    }

    #[test]
    fn formatting_shows_only_the_label() {
        let secret = token();
        let wrapped = Some(vec![&secret]);
        for text in [
            format!("{secret:?}"),
            format!("{secret:#?}"),
            format!("{wrapped:?}"),
        ] {
            assert!(text.contains("{{admin.token}}"));
            assert!(!text.contains("hunter2"));
            assert!(!text.contains("104, 117"), "raw bytes are visible");
        }
    }

    #[test]
    fn no_wrapper_or_debug_style_shows_the_value() {
        #[derive(Debug)]
        #[expect(dead_code, reason = "read only by the derived Debug output")]
        struct Login {
            name: &'static str,
            password: Secret,
        }
        let login = Login {
            name: "admin",
            password: token(),
        };
        let boxed: Box<dyn std::fmt::Debug> = Box::new(std::sync::Arc::new(token()));
        for text in [
            format!("{login:?}"),
            format!("{login:#?}"),
            format!("{login:x?} {login:X?}"),
            format!("{boxed:?}"),
            format!("{:?}", std::sync::Mutex::new(token())),
            format!("{:>40?}", token()),
        ] {
            assert!(text.contains("{{admin.token}}"), "{text}");
            let lower = text.to_lowercase();
            for form in ["hunter2", "104, 117", "68, 75", "68756e74"] {
                assert!(!lower.contains(form), "{text}");
            }
        }
    }

    #[test]
    fn a_failed_result_does_not_print_the_value() {
        let panic = std::panic::catch_unwind(|| {
            let check = |secret: Secret| -> Result<(), Secret> { Err(secret) };
            check(token()).unwrap();
        })
        .unwrap_err();
        let message = panic.downcast_ref::<String>().unwrap();
        assert!(message.contains("{{admin.token}}"), "{message}");
        assert!(!message.contains("hunter2"), "{message}");
    }

    #[test]
    fn a_panic_message_does_not_contain_the_value() {
        let panic = std::panic::catch_unwind(|| {
            std::panic::panic_any(format!("cannot use {:?}", token()));
        })
        .unwrap_err();
        let message = panic.downcast_ref::<String>().unwrap();
        assert!(message.contains("{{admin.token}}"));
        assert!(!message.contains("hunter2"));
    }

    #[test]
    fn every_read_is_recorded() {
        let log = Log::default();
        let length = token().expose(AccessReason::Send, &log, <[u8]>::len);
        assert_eq!(length, 7);
        assert_eq!(
            log.0.into_inner(),
            [("{{admin.token}}".to_owned(), AccessReason::Send)]
        );
    }

    #[test]
    fn comparison_checks_the_whole_value() {
        assert!(token().matches(b"hunter2"));
        assert!(!token().matches(b"hunter"));
        assert!(!token().matches(b"hunter3"));
    }

    #[test]
    fn labels_cannot_carry_syntax() {
        for (identity, field) in [
            ("", "x"),
            ("a.b", "x"),
            ("a", "}}"),
            ("a", "x\ny"),
            ("a|b", "x"),
        ] {
            assert!(Label::new(identity, field).is_err());
        }
    }
}
