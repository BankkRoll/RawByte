//! Runs prepared work with a time limit and a way to stop it.

use std::{sync::Arc, time::Duration};

use rawbyte_core::{CommandError, ErrorCode, PermissionClass, RetrySafety, SentState};
use tokio::{task::JoinError, time::timeout};
use tokio_util::task::TaskTracker;

use crate::{
    Context,
    command::{Effect, JsonOutcome, RunWork},
    job::Job,
};

/// How the work ended.
pub(crate) struct Ended {
    pub(crate) result: Result<JsonOutcome, CommandError>,
    /// The work ignored the request to stop and was dropped.
    pub(crate) forced: bool,
}

/// Runs the work in its own task and waits for it.
///
/// 1. When it is cancelled or its time is over, ask it to stop and wait for `grace`.
/// 2. If it still runs, drop it at its next await, which releases what it holds.
/// 3. A result that arrives in between wins, because it says what really happened.
pub(crate) async fn run(
    work: RunWork,
    job: &Arc<Job>,
    effect: Effect,
    limit: Duration,
    grace: Duration,
    tasks: &TaskTracker,
) -> Ended {
    let cancel = job.cancel_token().child_token();
    let context = Context::new(Arc::clone(job), cancel.clone());
    let mut task = tasks.spawn(work(context));
    let stop = tokio::select! {
        biased;
        ended = &mut task => return Ended { result: settle(ended, effect), forced: false },
        () = job.cancel_token().cancelled() => ErrorCode::Cancelled,
        () = tokio::time::sleep(limit) => ErrorCode::TimedOut,
    };
    cancel.cancel();
    if let Ok(ended) = timeout(grace, &mut task).await {
        let mut result = settle(ended, effect);
        if stop == ErrorCode::TimedOut
            && let Err(error) = &mut result
            && error.code == ErrorCode::Cancelled
        {
            error.code = ErrorCode::TimedOut;
        }
        return Ended {
            result,
            forced: false,
        };
    }
    task.abort();
    let result = match timeout(grace, &mut task).await {
        Ok(Ok(finished)) => finished,
        Ok(Err(error)) if error.is_panic() => settle(Err(error), effect),
        Ok(Err(_)) | Err(_) => Err(interrupted(stop, effect)),
    };
    Ended {
        result,
        forced: true,
    }
}

fn settle(
    ended: Result<Result<JsonOutcome, CommandError>, JoinError>,
    effect: Effect,
) -> Result<JsonOutcome, CommandError> {
    ended.unwrap_or_else(|_| Err(interrupted(ErrorCode::Internal, effect)))
}

/// The error for work that ended without saying how far it got.
fn interrupted(code: ErrorCode, effect: Effect) -> CommandError {
    let reason = match code {
        ErrorCode::Cancelled => "The command was cancelled before it finished.",
        ErrorCode::TimedOut => "The command took too long and was stopped.",
        _ => "The command failed unexpectedly.",
    };
    let mut error = CommandError::before_send(code, reason);
    if effect.sends() {
        error.sent = SentState::Unknown;
    }
    if effect.fits(PermissionClass::Read) {
        error.retry = RetrySafety::Safe;
        error
    } else {
        error.retry = RetrySafety::Unsafe;
        error.with_next("Check what happened before trying again.")
    }
}
