//! The list of available transforms.

use std::{collections::BTreeMap, sync::Arc};

use thiserror::Error;

use crate::{Definition, Group, ParamKind, Transform, args, transforms};

const CUSTOM_PREFIX: &str = "custom.";

/// Every transform that chains and templates may use.
#[derive(Clone)]
pub struct Registry {
    transforms: BTreeMap<String, Arc<dyn Transform>>,
    aliases: BTreeMap<String, String>,
}

/// A custom transform was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum RegisterError {
    /// The name could be mistaken for a built-in transform.
    #[error("a custom transform is named `custom.` followed by a-z, 0-9 and `_`")]
    Name,
    /// The name is taken.
    #[error("another transform already has this name")]
    Taken,
    /// The definition contradicts itself.
    #[error("the definition is not valid: {0}")]
    Definition(&'static str),
}

impl Registry {
    /// Every built-in transform.
    pub fn standard() -> Self {
        let mut registry = Self {
            transforms: BTreeMap::new(),
            aliases: BTreeMap::new(),
        };
        for transform in transforms::all() {
            let definition = transform.definition();
            let name = definition.name.to_string();
            for alias in &definition.aliases {
                registry.aliases.insert(alias.to_string(), name.clone());
            }
            registry.transforms.insert(name, Arc::new(transform));
        }
        registry
    }

    /// Adds a transform from a script or pack.
    ///
    /// Custom names always start with `custom.`, so a pack can never replace a built-in transform.
    pub fn register(&mut self, transform: Arc<dyn Transform>) -> Result<(), RegisterError> {
        let definition = transform.definition();
        let valid_name = definition
            .name
            .strip_prefix(CUSTOM_PREFIX)
            .is_some_and(|rest| {
                !rest.is_empty()
                    && rest.len() <= 64
                    && rest
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            });
        if !valid_name {
            return Err(RegisterError::Name);
        }
        check_definition(definition)?;
        let name = definition.name.to_string();
        if self.transforms.contains_key(&name) {
            return Err(RegisterError::Taken);
        }
        self.transforms.insert(name, transform);
        Ok(())
    }

    /// Finds a transform by its name or an alias.
    pub fn get(&self, name: &str) -> Option<&Arc<dyn Transform>> {
        let name = self.aliases.get(name).map_or(name, String::as_str);
        self.transforms.get(name)
    }

    /// Every definition, in order of name.
    pub fn definitions(&self) -> impl Iterator<Item = &Definition> {
        self.transforms
            .values()
            .map(|transform| transform.definition())
    }
}

fn check_definition(definition: &Definition) -> Result<(), RegisterError> {
    if definition.group != Group::Custom {
        return Err(RegisterError::Definition("the group must be custom"));
    }
    if !definition.aliases.is_empty() {
        return Err(RegisterError::Definition("aliases are not allowed"));
    }
    for (index, param) in definition.params.iter().enumerate() {
        let repeated = definition
            .params
            .iter()
            .take(index)
            .any(|other| other.name == param.name);
        if repeated {
            return Err(RegisterError::Definition("two parameters share a name"));
        }
        if let Some(default) = &param.default
            && (param.kind == ParamKind::Key || args::check(param, default).is_err())
        {
            return Err(RegisterError::Definition(
                "a default value does not match its parameter",
            ));
        }
    }
    Ok(())
}
