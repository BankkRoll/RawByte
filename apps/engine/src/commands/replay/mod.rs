//! Requests that a person writes, sends and compares.
//!
//! No agent can use these commands: a draft can hold secrets that a person typed.

pub(crate) mod drafts;
pub(crate) mod sending;
pub(crate) mod tabs;
pub(crate) mod versions;

use rawbyte_core::{
    Timestamp, Untrusted,
    id::{ReplayBranchId, ReplayGroupId, ReplayTabId, ReplayVersionId},
};
use rawbyte_store::{ReplayBranch, ReplayGroup, ReplayList, ReplayTab, ReplayVersion};

use super::prelude::*;
use crate::replay::{
    draft::{HttpVersion, MAX_MESSAGE, MAX_REDIRECTS},
    parts::Change,
    send::{Ending, Hop, Left, Sending},
};

/// Imports that every command of Replay needs.
mod prelude {
    pub(super) use rawbyte_core::{Timestamp, Untrusted};

    pub(super) use super::{
        super::prelude::*, BranchOutput, GroupOrder, GroupOutput, MAX_INPUT, NOT_DELETED,
        ReplayListOutput, ReplayVersionOutput, TabOutput, changing,
    };
}

/// Room for the largest draft: a byte can take two in JSON.
const MAX_INPUT: usize = 3 * MAX_MESSAGE;

const NOT_DELETED: &str = "Nothing is deleted, so changing it back is another change.";

/// Start of a request.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct StartOutput {
    /// Method.
    method: String,
    /// Host of the connection.
    host: String,
    /// Path with the query.
    path: String,
}

/// One request in the list.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct TabOutput {
    /// Identifier.
    id: ReplayTabId,
    /// Group that it belongs to.
    group: Option<ReplayGroupId>,
    /// Name that a person gave.
    name: Option<String>,
    /// Color mark.
    color: Option<String>,
    /// What a comparison leaves out.
    ignored: Vec<String>,
    /// Number of its versions. It grows when somebody sends it.
    versions: u64,
    /// Start of the stored draft. It can come from captured traffic.
    start: Untrusted<StartOutput>,
}

impl From<ReplayTab> for TabOutput {
    fn from(tab: ReplayTab) -> Self {
        Self {
            id: tab.id,
            group: tab.group,
            name: tab.name,
            color: tab.color,
            // A list that cannot be read only means that a comparison shows more.
            ignored: serde_json::from_str(&tab.ignored).unwrap_or_default(),
            versions: tab.versions,
            start: Untrusted::new(StartOutput {
                method: tab.start.method,
                host: tab.start.host,
                path: tab.start.path,
            }),
        }
    }
}

/// Requests that belong together.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct GroupOutput {
    /// Identifier.
    id: ReplayGroupId,
    /// Name.
    name: String,
    /// Color mark.
    color: Option<String>,
}

impl From<ReplayGroup> for GroupOutput {
    fn from(group: ReplayGroup) -> Self {
        Self {
            id: group.id,
            name: group.name,
            color: group.color,
        }
    }
}

/// The order in which the requests of a group are sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum GroupOrder {
    /// One after the other.
    Sequence,
    /// All at once, each on its own connection.
    Parallel,
    /// One after the other over one connection.
    OneConnection,
}

/// What can be sent.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct ReplayLimits {
    /// Largest message in bytes.
    message: usize,
    /// Protocols.
    protocols: Vec<HttpVersion>,
    /// Orders of a group.
    orders: Vec<GroupOrder>,
    /// Most redirects that can be followed.
    redirects: u8,
    /// Most requests of one group send.
    group: usize,
}

/// Every open request.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct ReplayListOutput {
    /// Groups in the order in which they were made.
    groups: Vec<GroupOutput>,
    /// Requests in order.
    tabs: Vec<TabOutput>,
    /// The request that was open last.
    active: Option<ReplayTabId>,
    /// What can be sent.
    limits: ReplayLimits,
}

impl From<ReplayList> for ReplayListOutput {
    fn from(list: ReplayList) -> Self {
        Self {
            groups: list.groups.into_iter().map(Into::into).collect(),
            tabs: list.tabs.into_iter().map(Into::into).collect(),
            active: list.active,
            limits: ReplayLimits {
                message: MAX_MESSAGE,
                protocols: vec![HttpVersion::Http1, HttpVersion::Http2],
                orders: vec![
                    GroupOrder::Sequence,
                    GroupOrder::Parallel,
                    GroupOrder::OneConnection,
                ],
                redirects: MAX_REDIRECTS,
                group: sending::MAX_GROUP,
            },
        }
    }
}

/// One send with its result.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct ReplayVersionOutput {
    /// Identifier.
    id: ReplayVersionId,
    /// Place in the order of sending within the request, counted from one.
    number: u64,
    /// Line of versions that it belongs to.
    branch: ReplayBranchId,
    /// Version that it follows.
    parent: Option<ReplayVersionId>,
    /// Name that a person gave.
    name: Option<String>,
    /// When it was stored.
    at: Timestamp,
    /// How it ended.
    outcome: Ending,
    /// What went wrong.
    reason: Option<String>,
    /// How much of the request left.
    sent: Left,
    /// What differs from the version before, and every request with its answer.
    traffic: Untrusted<VersionTraffic>,
}

/// The parts of a version that captured traffic or a target can influence.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct VersionTraffic {
    /// Parts that differ from the version before.
    changes: Vec<Change>,
    /// Requests in order. The last one that was sent holds the answer.
    hops: Vec<Hop>,
}

impl ReplayVersionOutput {
    fn read(version: ReplayVersion) -> Self {
        // One damaged result must not hide the others.
        let sending = serde_json::from_str(&version.result).unwrap_or_else(|_| Sending {
            changes: Vec::new(),
            hops: Vec::new(),
            outcome: Ending::Failed,
            reason: Some("the stored result is damaged".to_owned()),
            sent: Left::default(),
        });
        Self {
            id: version.id,
            number: version.number,
            branch: version.branch,
            parent: version.parent,
            name: version.name,
            at: version.created,
            outcome: sending.outcome,
            reason: sending.reason,
            sent: sending.sent,
            traffic: Untrusted::new(VersionTraffic {
                changes: sending.changes,
                hops: sending.hops,
            }),
        }
    }
}

/// A line of versions.
#[derive(Debug, Serialize, JsonSchema)]
pub(crate) struct BranchOutput {
    /// Identifier.
    id: ReplayBranchId,
    /// Name.
    name: String,
}

impl From<ReplayBranch> for BranchOutput {
    fn from(branch: ReplayBranch) -> Self {
        Self {
            id: branch.id,
            name: branch.name,
        }
    }
}

/// Describes a change of the project.
fn changing(sentence: &'static str) -> Action {
    Action::new(Effect::ChangeLocal, Preview::new(sentence))
}
