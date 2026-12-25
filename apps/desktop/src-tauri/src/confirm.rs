//! Questions that the app asks in a system dialog.
//!
//! SECURITY: the interface acts as the person, so hostile content that ran a script in it could
//! make every call. The commands listed here therefore need a click in a dialog that no page can
//! draw, change or answer. Its text comes from the engine's own description of the action, never
//! from the interface.

use std::{fmt::Write, time::Duration};

use rawbyte_core::{CommandError, ErrorCode};
use rawbyte_protocol::client::Request;
use rfd::{AsyncMessageDialog, MessageButtons, MessageDialogResult, MessageLevel};
use serde::Deserialize;
use serde_json::value::RawValue;
use tauri::{AppHandle, Manager};
use tokio::{sync::Mutex, time::Instant};

/// Commands that widen what is allowed or destroy something for good.
const CONFIRMED: [&str; 4] = [
    "project.delete_forever",
    "scope.set",
    "scope.set_limits",
    "traffic.resume",
];
const ANSWER: &str = "approval.answer";

/// Nobody reads a question faster. A page could open a dialog while the person is typing, so that
/// the next key press answers it.
const TOO_FAST: Duration = Duration::from_millis(600);

const MAX_LINES: usize = 12;
const MAX_LINE: usize = 96;

/// Lets one question be open at a time, so that a page cannot bury the person in dialogs.
#[derive(Default)]
pub(crate) struct Confirmations(Mutex<()>);

/// Whether the person has to confirm this call outside the interface.
pub(crate) fn is_needed(request: &Request) -> bool {
    #[derive(Deserialize)]
    struct Answer {
        choice: String,
    }
    match request.command.as_str() {
        // Refusing is always safe. Input that cannot be read asks, and the engine then explains.
        ANSWER => {
            let input = request.input.get();
            // Serde also reads a list as an object, which the engine may understand differently.
            let is_refusal = input.starts_with('{')
                && serde_json::from_str::<Answer>(input)
                    .is_ok_and(|answer| answer.choice == "deny");
            !is_refusal
        }
        command => CONFIRMED.contains(&command),
    }
}

/// The part of the engine's forecast that a dialog shows.
#[derive(Deserialize)]
struct Forecast {
    action: Action,
}

#[derive(Deserialize)]
struct Action {
    sentence: String,
    undo_note: Option<String>,
    #[serde(default)]
    details: Vec<Detail>,
}

#[derive(Deserialize)]
struct Detail {
    label: String,
    untrusted_content: String,
}

impl Confirmations {
    /// Asks the person about the action in a forecast. Returns an error unless they allowed it.
    pub(crate) async fn ask(
        &self,
        app: &AppHandle,
        forecast: &RawValue,
    ) -> Result<(), CommandError> {
        let forecast: Forecast = serde_json::from_str(forecast.get()).map_err(|_| {
            CommandError::before_send(
                ErrorCode::Internal,
                "The action could not be described, so it was not confirmed.",
            )
        })?;
        let _turn = self.0.try_lock().map_err(|_| {
            CommandError::before_send(ErrorCode::Conflict, "Another question is still open.")
                .with_next("Answer the open question first.")
        })?;
        let opened = Instant::now();
        let text = describe(&forecast.action);
        if !show(app, "Allow this?", text, ("Allow", "Cancel")).await {
            return Err(CommandError::before_send(
                ErrorCode::Cancelled,
                "You did not confirm this action.",
            ));
        }
        if opened.elapsed() < TOO_FAST {
            return Err(CommandError::before_send(
                ErrorCode::Cancelled,
                "The question was answered before it could be read.",
            )
            .with_next("Try again and read the question first."));
        }
        Ok(())
    }
}

/// Asks whether to quit although work is running.
pub(crate) async fn quit(app: &AppHandle, running: usize) -> bool {
    let text = if running == 1 {
        "1 task is still running. Quitting stops it.".to_owned()
    } else {
        format!("{running} tasks are still running. Quitting stops them.")
    };
    show(app, "Quit Rawbyte?", text, ("Quit", "Keep running")).await
}

async fn show(app: &AppHandle, title: &str, text: String, buttons: (&str, &str)) -> bool {
    let (yes, no) = (buttons.0.to_owned(), buttons.1.to_owned());
    let mut dialog = AsyncMessageDialog::new()
        .set_level(MessageLevel::Warning)
        .set_title(title)
        .set_description(text)
        .set_buttons(MessageButtons::OkCancelCustom(yes.clone(), no));
    if let Some(window) = app.get_webview_window("main") {
        dialog = dialog.set_parent(&window);
    }
    // COMPAT: macOS and GTK only allow dialogs to be opened from the main thread.
    let (opened, open) = tokio::sync::oneshot::channel();
    let sent = app.run_on_main_thread(move || {
        // The caller waits for it, so it cannot be gone.
        let _ = opened.send(dialog.show());
    });
    if sent.is_err() {
        return false;
    }
    let Ok(answer) = open.await else {
        return false;
    };
    is_yes(&answer.await, &yes)
}

fn is_yes(answer: &MessageDialogResult, yes: &str) -> bool {
    match answer {
        MessageDialogResult::Custom(label) => label == yes,
        // Systems without custom labels answer with the button's role.
        MessageDialogResult::Ok => true,
        MessageDialogResult::Yes | MessageDialogResult::No | MessageDialogResult::Cancel => false,
    }
}

fn describe(action: &Action) -> String {
    let mut text = plain(&action.sentence);
    for detail in &action.details {
        let lines: Vec<&str> = detail.untrusted_content.lines().collect();
        if lines.is_empty() {
            continue;
        }
        let _ = write!(text, "\n\n{}:", plain(&detail.label));
        for line in lines.iter().take(MAX_LINES) {
            let _ = write!(text, "\n  {}", plain(line));
        }
        let hidden = lines.len().saturating_sub(MAX_LINES);
        if hidden > 0 {
            let _ = write!(text, "\n  and {hidden} more that are not shown here");
        }
    }
    if let Some(note) = &action.undo_note {
        let _ = write!(text, "\n\n{}", plain(note));
    }
    text
}

/// One visible line. Characters that hide, reorder or break text are shown as their code, so that
/// a value cannot pretend to be part of the question.
fn plain(text: &str) -> String {
    let mut line = String::new();
    for (index, character) in text.chars().enumerate() {
        if index == MAX_LINE {
            line.push_str("...");
            break;
        }
        if is_deceptive(character) {
            let _ = write!(line, "<U+{:04X}>", u32::from(character));
        } else {
            line.push(character);
        }
    }
    line
}

const fn is_deceptive(character: char) -> bool {
    character.is_control()
        || matches!(
            character,
            '\u{ad}'
                | '\u{61c}'
                | '\u{115f}'
                | '\u{1160}'
                | '\u{180e}'
                | '\u{200b}'..='\u{200f}'
                | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}'
                | '\u{3164}'
                | '\u{feff}'
                | '\u{ffa0}'
                | '\u{fff9}'..='\u{fffb}'
                | '\u{e0000}'..='\u{e007f}'
        )
}

#[cfg(test)]
mod tests {
    use rawbyte_protocol::client::Request;
    use rfd::MessageDialogResult;
    use serde_json::json;

    use super::{Action, CONFIRMED, Detail, MAX_LINES, describe, is_needed, is_yes, plain};

    fn request(command: &str, input: &serde_json::Value) -> Request {
        serde_json::from_value(json!({ "command": command, "input": input })).unwrap()
    }

    /// The names come from the engine, so a renamed or new command cannot lose its question
    /// unnoticed.
    #[test]
    fn every_command_that_needs_care_is_listed() {
        let facts = include_str!("../../../../packages/protocol/src/generated/facts.ts");
        let mut careful: Vec<&str> = facts
            .lines()
            .filter(|line| {
                line.contains(r#""class":"sensitive""#) || line.contains(r#""class":"destructive""#)
            })
            .filter_map(|line| line.trim().strip_prefix('"')?.split('"').next())
            .collect();
        careful.sort_unstable();
        let mut listed = CONFIRMED.to_vec();
        listed.push(super::ANSWER);
        listed.sort_unstable();
        assert_eq!(careful, listed);
    }

    #[test]
    fn only_widening_and_destroying_asks() {
        for command in CONFIRMED {
            assert!(is_needed(&request(command, &json!({}))), "{command}");
        }
        for command in ["traffic.stop", "job.cancel", "project.open", "scope.show"] {
            assert!(!is_needed(&request(command, &json!({}))), "{command}");
        }
    }

    #[test]
    fn refusing_an_action_never_asks_again() {
        let answer = |input: serde_json::Value| is_needed(&request("approval.answer", &input));
        assert!(!answer(json!({ "id": "x", "choice": "deny" })));
        assert!(answer(json!({ "id": "x", "choice": "once" })));
        assert!(answer(json!({ "id": "x", "choice": "this_run" })));
        assert!(answer(json!({ "id": "x" })));
        assert!(answer(json!(["deny"])));
    }

    #[test]
    fn only_the_button_itself_means_yes() {
        let custom = |label: &str| MessageDialogResult::Custom(label.to_owned());
        assert!(is_yes(&custom("Allow"), "Allow"));
        assert!(is_yes(&MessageDialogResult::Ok, "Allow"));
        assert!(!is_yes(&custom("Cancel"), "Allow"));
        assert!(!is_yes(&MessageDialogResult::Cancel, "Allow"));
        assert!(!is_yes(&MessageDialogResult::Yes, "Allow"));
    }

    #[test]
    fn a_value_cannot_pose_as_the_question() {
        let rules = (0..MAX_LINES + 3).map(|rule| format!("host{rule}.example"));
        let action = Action {
            sentence: "Allow testing by 15 rules.".to_owned(),
            undo_note: Some("Confirm the old scope again instead.".to_owned()),
            details: vec![
                Detail {
                    label: "Included".to_owned(),
                    untrusted_content: rules.collect::<Vec<_>>().join("\n"),
                },
                Detail {
                    label: "Excluded".to_owned(),
                    untrusted_content: String::new(),
                },
            ],
        };
        let text = describe(&action);
        assert!(text.starts_with("Allow testing by 15 rules.\n\nIncluded:\n  host0.example"));
        assert!(text.contains("and 3 more that are not shown here"));
        assert!(!text.contains("host12.example"));
        assert!(!text.contains("Excluded"));
        assert!(text.ends_with("Confirm the old scope again instead."));

        assert_eq!(
            plain("a\rb\u{202e}c\u{200b}"),
            "a<U+000D>b<U+202E>c<U+200B>"
        );
        assert!(plain(&"x".repeat(5000)).len() < 200);
    }
}
