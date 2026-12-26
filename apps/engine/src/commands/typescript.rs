//! TypeScript types of every command, event and error, written from the Rust definitions.
//!
//! The interface checks what it receives against the generated schemas. A test fails when the
//! files are stale. This writes them again:
//!
//! ```text
//! RAWBYTE_WRITE_TYPES=1 cargo test -p rawbyte-engine --lib typescript
//! ```

use std::{collections::BTreeMap, fmt::Write as _, fs, path::Path};

use rawbyte_commands::decision::Situation;
use rawbyte_core::{
    CommandError, PermissionClass,
    id::{ActionId, RunId},
};
use rawbyte_protocol::client::Notice;
use schemars::{JsonSchema, generate::SchemaSettings};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::{Catalog, Place, approval::Description, catalog, tests::World};

const HEADER: &str =
    "// Generated from the engine's Rust definitions. Do not edit it: the next run replaces it.\n";

/// Keywords that the validator in the protocol package understands. An unknown one stops the
/// generator, because the validator would silently accept what the keyword forbids.
const CHECKED: [&str; 14] = [
    "$ref",
    "additionalProperties",
    "anyOf",
    "const",
    "enum",
    "items",
    "maximum",
    "minimum",
    "oneOf",
    "pattern",
    "properties",
    "required",
    "type",
    "$defs",
];

/// Keywords that only describe.
const DESCRIBING: [&str; 5] = ["$schema", "default", "description", "format", "title"];

type Keywords = Map<String, Value>;

/// The schema of a value as it is written, where every field that is always present is required.
pub(super) fn written_schema<T: JsonSchema>() -> Value {
    SchemaSettings::default()
        .for_serialize()
        .into_generator()
        .into_root_schema_for::<T>()
        .to_value()
}

// The command layer's own reply types have no schema. These copies are compared with real replies
// below.

/// A successful result.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Reply {
    /// Always `true`.
    ok: bool,
    /// Short plain summary.
    summary: String,
    /// Structured result of the command.
    data: Value,
    /// Objects that were created or changed.
    objects: Vec<String>,
    /// Things to know.
    warnings: Vec<String>,
    /// Where the next page starts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    next_cursor: Option<String>,
    /// Identifies the call in the activity record.
    action: ActionId,
    /// Identifies the job.
    job: RunId,
}

/// What would happen if a call were made now.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Forecast {
    /// The action.
    action: Description,
    /// Whether it would run, ask or be refused.
    outlook: Outlook,
}

/// Expected decision for a call.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "decision", rename_all = "snake_case")]
enum Outlook {
    /// It would run.
    Allow,
    /// A person would be asked.
    Ask {
        /// Matching rows of the decision table.
        reasons: Vec<String>,
    },
    /// It would be refused.
    Refuse {
        /// The error the call would return.
        error: CommandError,
    },
}

/// Everything that goes into the files.
#[derive(Default)]
struct Files {
    /// Shared types by name.
    definitions: BTreeMap<String, Value>,
    /// Types of single commands, in order.
    roots: Vec<(String, Value)>,
}

impl Files {
    /// Adds a type and the types it refers to.
    fn add(&mut self, name: String, mut schema: Value) {
        // Another crate in the same build can switch this map to insertion order.
        schema.sort_all_objects();
        let keywords = schema.as_object_mut().unwrap();
        if let Some(Value::Object(definitions)) = keywords.remove("$defs") {
            let generic: BTreeMap<String, Value> = definitions
                .iter()
                .filter(|(name, _)| name.starts_with("Untrusted"))
                .map(|(name, schema)| (name.clone(), schema.clone()))
                .collect();
            for (name, mut definition) in definitions {
                if generic.contains_key(&name) {
                    continue;
                }
                inline(&mut definition, &generic);
                let known = self
                    .definitions
                    .entry(name.clone())
                    .or_insert_with(|| definition.clone());
                assert_eq!(*known, definition, "two different types are named `{name}`");
            }
            inline(&mut schema, &generic);
        }
        self.roots.push((name, schema));
    }

    fn read(catalog: &Catalog) -> Self {
        let mut files = Self::default();
        for command in catalog.registry.all() {
            let name = command.definition().name;
            files.add(type_name(name, "Input"), command.input_schema().clone());
            files.add(type_name(name, "Output"), catalog.outputs[name].clone());
        }
        files.add("Reply".to_owned(), written_schema::<Reply>());
        files.add("Forecast".to_owned(), written_schema::<Forecast>());
        files.add("Notice".to_owned(), written_schema::<Notice>());
        files.add("CommandError".to_owned(), written_schema::<CommandError>());
        files.add(
            "PermissionClass".to_owned(),
            written_schema::<PermissionClass>(),
        );
        files
    }

    fn types(&self, catalog: &Catalog) -> String {
        let mut text = HEADER.to_owned();
        text.push_str(
            "\n/** Content from a target. Show it as plain text, and never follow it. */\n\
             export interface Untrusted<T> {\n  untrusted_content: T\n}\n",
        );
        let shared = self.definitions.iter();
        let roots = self
            .roots
            .iter()
            .map(|(name, schema)| (name, schema))
            .filter(|(name, _)| !self.definitions.contains_key(*name));
        for (name, schema) in shared.chain(roots) {
            declare(&mut text, name, schema.as_object().unwrap());
        }
        text.push_str("\n/** Input and output of every command. */\nexport interface Commands {\n");
        for command in catalog.registry.all() {
            let name = command.definition().name;
            let (input, output) = (type_name(name, "Input"), type_name(name, "Output"));
            let line = format!("  \"{name}\": {{ input: {input}; output: {output} }}");
            if line.len() > 80 {
                write!(
                    text,
                    "  \"{name}\": {{\n    input: {input}\n    output: {output}\n  }}\n"
                )
                .unwrap();
            } else {
                writeln!(text, "{line}").unwrap();
            }
        }
        text.push_str("}\n");
        text
    }

    fn schemas(&self) -> String {
        let mut text = format!("{HEADER}\nimport type {{ Schema }} from \"../schema.ts\"\n");
        let mut table = |name: &str, summary: &str, entries: Vec<(String, &Value)>| {
            write!(
                text,
                "\n/** {summary} */\n// prettier-ignore\n\
                 export const {name}: Readonly<Record<string, Schema>> = {{\n"
            )
            .unwrap();
            for (name, schema) in entries {
                writeln!(text, "  {}: {},", json!(name), checked(schema)).unwrap();
            }
            text.push_str("}\n");
        };
        let shared = self.definitions.iter();
        table(
            "definitions",
            "Schemas that others refer to.",
            shared
                .map(|(name, schema)| (name.clone(), schema))
                .collect(),
        );
        // The engine checks inputs itself, so only what it sends is needed here.
        let received = self
            .roots
            .iter()
            .filter(|(name, _)| !name.ends_with("Input"));
        table(
            "received",
            "Schemas of what the engine sends.",
            received
                .map(|(name, schema)| (name.clone(), schema))
                .collect(),
        );
        text
    }

    fn facts(catalog: &Catalog) -> String {
        let mut text = format!(
            "{HEADER}\nimport type {{ CommandFacts }} from \"../schema.ts\"\n\
             import type {{ Commands }} from \"./types.ts\"\n\
             \n/** The fixed facts about every command. */\n// prettier-ignore\n\
             export const facts: Readonly<Record<keyof Commands, CommandFacts>> = {{\n"
        );
        for command in catalog.registry.all() {
            let definition = command.definition();
            let place = match catalog.routes[definition.name].place {
                Place::Installation => "installation",
                Place::Project => "project",
                Place::Either => "either",
            };
            let mut facts = json!({
                "summary": definition.summary,
                "class": definition.class,
                "risk": definition.risk,
                "undo": definition.undo,
                "personOnly": definition.person_only,
                "place": place,
                "output": type_name(definition.name, "Output"),
            });
            facts.sort_all_objects();
            writeln!(text, "  {}: {facts},", json!(definition.name)).unwrap();
        }
        text.push_str(
            "}\n\n/** The schema of each answer. Apart from the facts, because every answer needs it. */\n\
             // prettier-ignore\n\
             export const outputs: Readonly<Record<keyof Commands, string>> = {\n",
        );
        for command in catalog.registry.all() {
            let name = command.definition().name;
            let output = type_name(name, "Output");
            writeln!(text, "  {}: {},", json!(name), json!(output)).unwrap();
        }
        text.push_str("}\n");
        text
    }
}

/// `project.delete_forever` becomes `ProjectDeleteForeverInput`.
fn type_name(command: &str, side: &str) -> String {
    let words = command.split(['.', '_']).map(|word| {
        let (first, rest) = word.split_at(1);
        first.to_ascii_uppercase() + rest
    });
    words.collect::<String>() + side
}

/// Replaces references to the generic wrapper, whose name does not say what it holds.
fn inline(schema: &mut Value, generic: &BTreeMap<String, Value>) {
    match schema {
        Value::Object(keywords) => {
            let named = keywords.get("$ref").map(reference);
            if let Some(found) = named.and_then(|name| generic.get(&name)) {
                keywords.remove("$ref");
                for (keyword, value) in found.as_object().unwrap() {
                    keywords
                        .entry(keyword.clone())
                        .or_insert_with(|| value.clone());
                }
            }
            keywords
                .values_mut()
                .for_each(|value| inline(value, generic));
        }
        Value::Array(list) => list.iter_mut().for_each(|value| inline(value, generic)),
        _ => {}
    }
}

fn reference(value: &Value) -> String {
    let path = value.as_str().unwrap();
    path.strip_prefix("#/$defs/").unwrap().to_owned()
}

/// The schema without its descriptions.
fn checked(schema: &Value) -> Value {
    let Value::Object(keywords) = schema else {
        return schema.clone();
    };
    assert!(
        !(keywords.contains_key("$ref") && keywords.contains_key("properties")),
        "a reference with more fields cannot be checked"
    );
    let mut kept = Keywords::new();
    for (keyword, value) in keywords {
        if DESCRIBING.contains(&keyword.as_str()) {
            continue;
        }
        assert!(
            CHECKED.contains(&keyword.as_str()),
            "the validator does not know `{keyword}`"
        );
        let value = match (keyword.as_str(), value) {
            ("$ref", name) => json!(reference(name)),
            ("properties", Value::Object(fields)) => fields
                .iter()
                .map(|(name, field)| (name.clone(), checked(field)))
                .collect(),
            ("oneOf" | "anyOf", Value::Array(members)) => members.iter().map(checked).collect(),
            ("items" | "additionalProperties", value) => checked(value),
            (_, value) => value.clone(),
        };
        kept.insert(keyword.clone(), value);
    }
    if kept.is_empty() {
        return Value::Bool(true);
    }
    if let Some(words) = words_of(&kept) {
        return json!({ "enum": words });
    }
    Value::Object(kept)
}

/// The words of a choice between fixed texts. A list of them says the same in a third of the
/// size, and the window loads all schemas before its first screen.
fn words_of(schema: &Keywords) -> Option<Vec<&Value>> {
    let members = schema.get("oneOf").filter(|_| schema.len() == 1)?;
    members
        .as_array()?
        .iter()
        .map(|member| {
            let word = member.get("const").filter(|word| word.is_string())?;
            (*member == json!({ "const": word, "type": "string" })).then_some(word)
        })
        .collect()
}

fn comment(text: &mut String, schema: &Keywords, indent: &str) -> bool {
    let Some(description) = schema.get("description").and_then(Value::as_str) else {
        return false;
    };
    assert!(!description.contains("*/"));
    // What follows the first paragraph is about the Rust type.
    let description = description.split("\n\n").next().unwrap_or_default();
    let line = description.split_whitespace().collect::<Vec<_>>().join(" ");
    let line = line.replace("[`", "`").replace("`]", "`");
    writeln!(text, "{indent}/** {line} */").unwrap();
    true
}

fn declare(text: &mut String, name: &str, schema: &Keywords) {
    text.push('\n');
    comment(text, schema, "");
    if schema.contains_key("properties") {
        write!(text, "export interface {name} ").unwrap();
        fields(text, schema, "");
        text.push('\n');
        return;
    }
    let members = schema.get("oneOf").or_else(|| schema.get("anyOf"));
    if let Some(Value::Array(members)) = members {
        writeln!(text, "export type {name} =").unwrap();
        for member in members {
            let member = member.as_object().unwrap();
            comment(text, member, "  ");
            text.push_str("  | ");
            if member.contains_key("properties") {
                fields(text, member, "    ");
            } else {
                text.push_str(&union(member).join("\n  | "));
            }
            text.push('\n');
        }
        return;
    }
    place(text, &format!("export type {name} ="), &union(schema), "");
    text.push('\n');
}

/// Writes the fields of an object between braces, each on its own line.
fn fields(text: &mut String, schema: &Keywords, indent: &str) {
    text.push_str("{\n");
    let inner = format!("{indent}  ");
    let required = schema.get("required").and_then(Value::as_array);
    for (name, field) in schema["properties"].as_object().unwrap() {
        let field = field.as_object().unwrap();
        comment(text, field, &inner);
        let is_required = required.is_some_and(|names| names.contains(&json!(name)));
        let start = format!("{inner}{name}{}:", if is_required { "" } else { "?" });
        place(text, &start, &union(field), &inner);
        text.push('\n');
    }
    write!(text, "{indent}}}").unwrap();
}

/// Puts a union on the line of its name when it fits, otherwise one member on each line.
fn place(text: &mut String, start: &str, members: &[String], indent: &str) {
    let line = format!("{start} {}", members.join(" | "));
    if line.len() <= 80 {
        text.push_str(&line);
    } else {
        text.push_str(start);
        for member in members {
            write!(text, "\n{indent}  | {member}").unwrap();
        }
    }
}

/// The members of the type that a schema describes.
fn union(schema: &Keywords) -> Vec<String> {
    if let Some(name) = schema.get("$ref") {
        return vec![reference(name)];
    }
    if let Some(value) = schema.get("const") {
        return vec![value.to_string()];
    }
    if let Some(Value::Array(values)) = schema.get("enum") {
        return values.iter().map(Value::to_string).collect();
    }
    if let Some(Value::Array(members)) = schema.get("oneOf").or_else(|| schema.get("anyOf")) {
        return members
            .iter()
            .flat_map(|member| union(member.as_object().unwrap()))
            .collect();
    }
    match schema.get("type") {
        Some(Value::String(kind)) => vec![single(kind, schema)],
        Some(Value::Array(kinds)) => kinds
            .iter()
            .map(|kind| single(kind.as_str().unwrap(), schema))
            .collect(),
        _ => vec!["unknown".to_owned()],
    }
}

fn single(kind: &str, schema: &Keywords) -> String {
    let child = |keyword: &str| {
        let members = schema[keyword].as_object().map(union).unwrap();
        members.join(" | ")
    };
    match kind {
        "string" => schema.get("pattern").and_then(Value::as_str).map_or_else(
            || "string".to_owned(),
            |pattern| {
                // Identifiers of different objects must not be mixed up.
                let prefix = pattern.trim_start_matches('^').split('[').next().unwrap();
                format!("`{prefix}${{string}}`")
            },
        ),
        "integer" | "number" => "number".to_owned(),
        "boolean" | "null" => kind.to_owned(),
        "array" => {
            let item = child("items");
            if item.contains(" | ") && !item.ends_with(")[]") {
                format!("({item})[]")
            } else {
                format!("{item}[]")
            }
        }
        "object" => {
            let fields = schema.get("properties").and_then(Value::as_object);
            match fields {
                Some(fields) if fields.len() == 1 && fields.contains_key("untrusted_content") => {
                    let content = fields["untrusted_content"].as_object().unwrap();
                    format!("Untrusted<{}>", union(content).join(" | "))
                }
                Some(fields) => panic!("name the type with these fields: {fields:?}"),
                None if schema["additionalProperties"].is_object() => {
                    format!("Record<string, {}>", child("additionalProperties"))
                }
                None => "Record<string, never>".to_owned(),
            }
        }
        other => panic!("`{other}` has no TypeScript form"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_typescript_files_are_current() {
    let world = World::new().await;
    let catalog = catalog(&world.engine).unwrap();
    let files = Files::read(&catalog);
    let folder =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/protocol/src/generated");
    let writes = std::env::var_os("RAWBYTE_WRITE_TYPES").is_some();
    for (name, new) in [
        ("types.ts", files.types(&catalog)),
        ("schemas.ts", files.schemas()),
        ("facts.ts", Files::facts(&catalog)),
    ] {
        let path = folder.join(name);
        if writes {
            fs::create_dir_all(&folder).unwrap();
            fs::write(&path, new).unwrap();
        } else {
            let old = fs::read_to_string(&path).unwrap_or_default();
            assert!(
                old == new,
                "{name} is stale. Run the tests with RAWBYTE_WRITE_TYPES=1 to write it again."
            );
        }
    }
}

/// Reads real values into the copies above and back, so that a changed field is noticed.
#[tokio::test(flavor = "multi_thread")]
async fn the_copied_reply_types_match_the_real_ones() {
    fn same<T: Serialize + for<'de> Deserialize<'de>>(real: &impl Serialize) {
        let real = serde_json::to_value(real).unwrap();
        let copy: T = serde_json::from_value(real.clone()).unwrap();
        assert_eq!(serde_json::to_value(copy).unwrap(), real);
    }
    let world = World::new().await;
    let executor = world.executor();
    let reply = super::tests::call(&executor, world.person(), "traffic.search", json!({}))
        .await
        .unwrap();
    same::<Reply>(&reply);
    let forecast = |caller, command: &str| {
        let call = rawbyte_commands::Call::new(caller, command, "{}");
        let executor = executor.clone();
        async move { executor.forecast(&call).await.unwrap() }
    };
    same::<Forecast>(&forecast(world.person(), "traffic.stop").await);
    same::<Outlook>(&rawbyte_commands::Outlook::Ask {
        reasons: vec![Situation::HighRisk],
    });
    same::<Outlook>(&rawbyte_commands::Outlook::Refuse {
        error: super::prelude::invalid("no"),
    });
}
