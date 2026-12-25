//! Built-in transforms, one module per library group.

mod cbor;
mod cipher;
mod compression;
mod document;
mod encoding;
mod escape;
mod hash;
mod identifier;
mod json;
mod jwt;
mod key;
mod message_pack;
mod node;
mod protobuf;
mod signature;
mod text;
mod time;
mod yaml;

use crate::{Args, Definition, Sink, Transform, TransformError};

type Outcome = Result<(), TransformError>;
type Apply = fn(&Args<'_>, &[u8], &mut Sink<'_>) -> Outcome;

/// A transform made of a definition and a function.
pub(crate) struct Builtin {
    definition: Definition,
    apply: Apply,
}

impl Transform for Builtin {
    fn definition(&self) -> &Definition {
        &self.definition
    }

    fn apply(&self, args: &Args<'_>, input: &[u8], output: &mut Sink<'_>) -> Outcome {
        (self.apply)(args, input, output)
    }
}

const fn builtin(definition: Definition, apply: Apply) -> Builtin {
    Builtin { definition, apply }
}

pub(crate) fn all() -> Vec<Builtin> {
    [
        encoding::transforms(),
        escape::transforms(),
        compression::transforms(),
        hash::transforms(),
        signature::transforms(),
        cipher::transforms(),
        json::transforms(),
        document::transforms(),
        yaml::transforms(),
        protobuf::transforms(),
        message_pack::transforms(),
        cbor::transforms(),
        jwt::transforms(),
        text::transforms(),
        time::transforms(),
        identifier::transforms(),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Reads the input as text.
fn utf8(input: &[u8]) -> Result<&str, TransformError> {
    std::str::from_utf8(input).map_err(|error| {
        TransformError::input_at("the input is not valid UTF-8", error.valid_up_to())
    })
}
