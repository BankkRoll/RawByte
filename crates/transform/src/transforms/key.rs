//! Keys that the user provides.

use data_encoding::{BASE64, HEXLOWER_PERMISSIVE};
use zeroize::Zeroizing;

use crate::{Args, Definition, ParamKind, TransformError};

/// Adds the parameters that [`read`] uses.
pub(super) fn with_key(definition: Definition) -> Definition {
    definition
        .required(
            "key",
            ParamKind::Key,
            "Name of the secret that holds the key",
        )
        .optional(
            "key_format",
            ParamKind::choice(&["raw", "hex", "base64"]),
            "raw",
            "How the key is stored",
        )
}

pub(super) fn read(args: &Args<'_>) -> Result<Zeroizing<Vec<u8>>, TransformError> {
    let key = args.bytes("key")?;
    let decoded = match args.text("key_format")? {
        "hex" => HEXLOWER_PERMISSIVE.decode(key),
        "base64" => BASE64.decode(key),
        _ => Ok(key.to_vec()),
    };
    decoded
        .map(Zeroizing::new)
        .map_err(|_| TransformError::parameter("key", "does not have the stated format"))
}
