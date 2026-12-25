//! Parameter values, as written and as used.

use std::fmt;

use data_encoding::HEXLOWER_PERMISSIVE;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use zeroize::Zeroizing;

use crate::{Param, ParamKind, Path, TransformError};

/// A parameter value in a chain or template.
#[derive(Clone, PartialEq, Eq)]
pub enum ArgValue {
    /// Fixed bytes.
    Text(Vec<u8>),
    /// A whole number.
    Integer(i64),
    /// On or off.
    Switch(bool),
    /// The value of a variable, looked up each time the chain runs.
    Variable(Path),
}

impl fmt::Debug for ArgValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text(text) => write!(f, "Text({:?})", String::from_utf8_lossy(text)),
            Self::Integer(value) => write!(f, "Integer({value})"),
            Self::Switch(value) => write!(f, "Switch({value})"),
            Self::Variable(path) => write!(f, "Variable({path})"),
        }
    }
}

impl From<&str> for ArgValue {
    fn from(text: &str) -> Self {
        Self::Text(text.into())
    }
}

impl From<i64> for ArgValue {
    fn from(value: i64) -> Self {
        Self::Integer(value)
    }
}

impl From<bool> for ArgValue {
    fn from(value: bool) -> Self {
        Self::Switch(value)
    }
}

impl From<Path> for ArgValue {
    fn from(path: Path) -> Self {
        Self::Variable(path)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Written {
    Integer(i64),
    Switch(bool),
    Text(String),
    Hex(HexForm),
    Variable(VariableForm),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct HexForm {
    hex: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct VariableForm {
    variable: Path,
}

impl Serialize for ArgValue {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Integer(value) => Written::Integer(*value),
            Self::Switch(value) => Written::Switch(*value),
            Self::Text(bytes) => match std::str::from_utf8(bytes) {
                Ok(text) => Written::Text(text.to_owned()),
                Err(_) => Written::Hex(HexForm {
                    hex: HEXLOWER_PERMISSIVE.encode(bytes),
                }),
            },
            Self::Variable(path) => Written::Variable(VariableForm {
                variable: path.clone(),
            }),
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for ArgValue {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match Written::deserialize(deserializer)? {
            Written::Integer(value) => Self::Integer(value),
            Written::Switch(value) => Self::Switch(value),
            Written::Text(text) => Self::Text(text.into_bytes()),
            Written::Hex(form) => Self::Text(
                HEXLOWER_PERMISSIVE
                    .decode(form.hex.as_bytes())
                    .map_err(|_| de::Error::custom("`hex` holds pairs of hexadecimal digits"))?,
            ),
            Written::Variable(form) => Self::Variable(form.variable),
        })
    }
}

/// Checks a value against its parameter. The value of a variable is checked when it is known.
pub(crate) fn check(param: &Param, value: &ArgValue) -> Result<(), TransformError> {
    let fail = |reason| Err(TransformError::parameter(param.name.clone(), reason));
    match (&param.kind, value) {
        (ParamKind::Text, ArgValue::Text(_) | ArgValue::Variable(_))
        | (ParamKind::Switch, ArgValue::Switch(_))
        | (ParamKind::Key, ArgValue::Variable(_)) => Ok(()),
        (ParamKind::Integer { min, max }, ArgValue::Integer(value)) => {
            if (min..=max).contains(&value) {
                Ok(())
            } else {
                fail("is outside the allowed range")
            }
        }
        (ParamKind::Choice { options }, ArgValue::Text(text)) => {
            if options.iter().any(|option| option.as_bytes() == text) {
                Ok(())
            } else {
                fail("is not one of the allowed words")
            }
        }
        (ParamKind::Text, _) => fail("must be text in double quotes or a variable name"),
        (ParamKind::Integer { .. }, _) => fail("must be a whole number"),
        (ParamKind::Switch, _) => fail("must be true or false"),
        (ParamKind::Choice { .. }, _) => fail("must be one of the allowed words, in double quotes"),
        (ParamKind::Key, _) => fail("must be the name of a stored secret, never the key itself"),
    }
}

pub(crate) enum Bound {
    Bytes(Zeroizing<Vec<u8>>),
    Integer(i64),
    Switch(bool),
}

/// Checked parameter values for one run of a transform.
pub struct Args<'a> {
    params: &'a [Param],
    values: Vec<Bound>,
}

impl<'a> Args<'a> {
    pub(crate) const fn new(params: &'a [Param], values: Vec<Bound>) -> Self {
        Self { params, values }
    }

    fn get(&self, name: &'static str) -> Option<&Bound> {
        self.params
            .iter()
            .zip(&self.values)
            .find_map(|(param, value)| (param.name == name).then_some(value))
    }

    /// Bytes of a text, choice or key parameter.
    pub fn bytes(&self, name: &'static str) -> Result<&[u8], TransformError> {
        match self.get(name) {
            Some(Bound::Bytes(bytes)) => Ok(bytes),
            _ => Err(TransformError::parameter(name, "is not defined as text")),
        }
    }

    /// Text of a text or choice parameter.
    pub fn text(&self, name: &'static str) -> Result<&str, TransformError> {
        std::str::from_utf8(self.bytes(name)?)
            .map_err(|_| TransformError::parameter(name, "must be valid UTF-8"))
    }

    /// Bytes of a parameter written as hexadecimal digits.
    pub fn hex(&self, name: &'static str) -> Result<Vec<u8>, TransformError> {
        HEXLOWER_PERMISSIVE
            .decode(self.bytes(name)?)
            .map_err(|_| TransformError::parameter(name, "must be pairs of hexadecimal digits"))
    }

    /// Value of a number parameter.
    pub fn integer(&self, name: &'static str) -> Result<i64, TransformError> {
        match self.get(name) {
            Some(Bound::Integer(value)) => Ok(*value),
            _ => Err(TransformError::parameter(
                name,
                "is not defined as a number",
            )),
        }
    }

    /// Value of a number parameter that cannot be negative.
    pub fn count(&self, name: &'static str) -> Result<usize, TransformError> {
        usize::try_from(self.integer(name)?)
            .map_err(|_| TransformError::parameter(name, "is outside the allowed range"))
    }

    /// Value of an on or off parameter.
    pub fn switch(&self, name: &'static str) -> Result<bool, TransformError> {
        match self.get(name) {
            Some(Bound::Switch(value)) => Ok(*value),
            _ => Err(TransformError::parameter(
                name,
                "is not defined as a switch",
            )),
        }
    }
}
