//! Saved chains and the requests of Replay.

use rawbyte_core::id::{ChainId, ReplayTabId, ReplayVersionId};

use super::{USER, project};
use crate::{NewReplayTab, NewReplayVersion, Project, ReplayChange, StartLine, StoreError};

fn tab(name: &str) -> NewReplayTab {
    NewReplayTab {
        group: None,
        name: Some(name.to_owned()),
        color: None,
        ignored: "[]".to_owned(),
        start: StartLine {
            method: "GET".to_owned(),
            host: "app.example".to_owned(),
            path: "/".to_owned(),
        },
        draft: "draft 1".to_owned(),
    }
}

fn send(
    project: &mut Project,
    tab: ReplayTabId,
    parent: Option<ReplayVersionId>,
) -> ReplayVersionId {
    let version = NewReplayVersion {
        tab,
        parent,
        draft: "sent".to_owned(),
        result: "{}".to_owned(),
    };
    project.add_replay_version(&version, USER).unwrap()
}

fn names(project: &Project) -> Vec<String> {
    let list = project.reader().unwrap().replay_list().unwrap();
    list.tabs.into_iter().filter_map(|tab| tab.name).collect()
}

#[test]
fn saving_a_chain_again_keeps_the_earlier_version() {
    let (_parent, mut project) = project();
    let save = |project: &mut Project, id, after, steps: &str| {
        project.save_chain(id, after, "Login", steps, 1, USER)
    };
    let (id, first) = save(&mut project, None, None, "one").unwrap();
    assert_eq!(first, 1);
    assert_eq!(
        save(&mut project, Some(id), Some(1), "two").unwrap(),
        (id, 2)
    );
    // Another window still has version 1.
    for after in [None, Some(1), Some(3)] {
        let result = save(&mut project, Some(id), after, "lost");
        assert!(matches!(result, Err(StoreError::OutOfDate(_))), "{after:?}");
    }
    assert!(save(&mut project, None, Some(1), "x").is_err());
    let unknown = save(&mut project, Some(ChainId::new()), Some(1), "x");
    assert!(matches!(unknown, Err(StoreError::NotFound(_))));

    let reader = project.reader().unwrap();
    assert_eq!(reader.chain_version(id, 1).unwrap().steps, "one");
    assert_eq!(reader.chain_version(id, 2).unwrap().steps, "two");
    assert!(reader.chain_version(id, 3).is_err());
    let versions: Vec<_> = reader.chain_versions(id).unwrap();
    assert_eq!(
        versions.iter().map(|v| v.version).collect::<Vec<_>>(),
        [2, 1]
    );
    let chains = reader.chains().unwrap();
    assert_eq!((chains.len(), chains[0].latest.version), (1, 2));
    let changed = project
        .connection
        .execute("UPDATE chain_versions SET steps = 'x'", []);
    assert!(changed.is_err(), "a saved version was changed");
}

#[test]
fn a_restart_finds_every_request_and_its_draft() {
    let (_parent, mut project) = project();
    let group = project
        .add_replay_group("Login", Some("red"), USER)
        .unwrap();
    let [a, b, c] =
        ["a", "b", "c"].map(|name| project.add_replay_tab(&tab(name), None, USER).unwrap());
    project
        .move_replay_tab(c, Some(group.id), Some(a), USER)
        .unwrap();
    let copy = project.add_replay_tab(&tab("a2"), Some(a), USER).unwrap();
    assert_eq!(names(&project), ["c", "a", "a2", "b"]);
    project.close_replay_tab(a, true, USER).unwrap();
    project.activate_replay_tab(Some(copy)).unwrap();
    let start = StartLine {
        path: "/new".to_owned(),
        ..tab("").start
    };
    assert_eq!(
        project
            .save_replay_draft(b, "draft 2", &start, None, 1, USER)
            .unwrap(),
        2
    );
    let change = ReplayChange {
        name: Some(None),
        color: Some(Some("blue".to_owned())),
        ignored: Some("[\"header:date\"]".to_owned()),
    };
    project.change_replay_tab(copy, &change, USER).unwrap();

    let folder = project.folder().to_owned();
    project.close().unwrap();
    let mut project = Project::open(&folder).unwrap();
    let reader = project.reader().unwrap();
    let list = reader.replay_list().unwrap();
    assert_eq!(list.active, Some(copy));
    assert_eq!(list.groups, std::slice::from_ref(&group));
    let ids: Vec<_> = list.tabs.iter().map(|tab| tab.id).collect();
    assert_eq!(ids, [c, copy, b]);
    assert_eq!(list.tabs[0].group, Some(group.id));
    assert_eq!(list.tabs[1].name, None);
    assert_eq!(list.tabs[1].color.as_deref(), Some("blue"));
    assert_eq!(list.tabs[2].start.path, "/new");
    assert_eq!(reader.replay_draft(b).unwrap().draft, "draft 2");

    project.close_replay_tab(a, false, USER).unwrap();
    assert_eq!(names(&project), ["c", "a", "b"], "it returns to its place");
    project.remove_replay_group(group.id).unwrap();
    assert_eq!(project.reader().unwrap().replay_tab(c).unwrap().group, None);
}

#[test]
fn a_late_draft_never_overwrites_a_newer_one() {
    let (_parent, mut project) = project();
    let id = project.add_replay_tab(&tab("a"), None, USER).unwrap();
    let start = tab("a").start;
    project
        .save_replay_draft(id, "first", &start, None, 1, USER)
        .unwrap();
    let late = project.save_replay_draft(id, "late", &start, None, 1, USER);
    assert!(matches!(late, Err(StoreError::OutOfDate(_))));
    let stored = project.reader().unwrap().replay_draft(id).unwrap();
    assert_eq!((stored.draft.as_str(), stored.revision), ("first", 2));
}

#[test]
fn versions_form_branches_and_never_change() {
    let (_parent, mut project) = project();
    let id = project.add_replay_tab(&tab("a"), None, USER).unwrap();
    let other = project.add_replay_tab(&tab("b"), None, USER).unwrap();
    let first = send(&mut project, id, None);
    let second = send(&mut project, id, Some(first));
    let side = send(&mut project, id, Some(first));
    let foreign = NewReplayVersion {
        tab: other,
        parent: Some(first),
        draft: String::new(),
        result: String::new(),
    };
    assert!(project.add_replay_version(&foreign, USER).is_err());

    let reader = project.reader().unwrap();
    let versions = reader.replay_versions(id, 0, 10).unwrap();
    assert_eq!(
        versions
            .iter()
            .map(|v| (v.id, v.number, v.parent))
            .collect::<Vec<_>>(),
        [
            (first, 1, None),
            (second, 2, Some(first)),
            (side, 3, Some(first))
        ]
    );
    assert_eq!(versions[0].branch, versions[1].branch);
    assert_ne!(versions[0].branch, versions[2].branch);
    assert_eq!(reader.replay_versions(id, 1, 1).unwrap()[0].id, second);
    let branches = reader.replay_branches(id).unwrap();
    assert_eq!(
        branches.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(),
        ["Branch 1", "Branch 2"]
    );
    assert!(
        project
            .name_replay_branch(branches[1].id, "Branch 1", USER)
            .is_err()
    );
    project
        .name_replay_branch(branches[0].id, "Branch 3", USER)
        .unwrap();
    send(&mut project, id, Some(first));
    let names: Vec<_> = reader.replay_branches(id).unwrap();
    assert_eq!(names[2].name, "Branch 4", "a free name is taken");

    project
        .name_replay_version(first, Some("start"), USER)
        .unwrap();
    assert_eq!(
        reader.replay_version(first).unwrap().name.as_deref(),
        Some("start")
    );
    for change in ["draft = 'x'", "result = 'x'", "parent = NULL", "number = 9"] {
        let sql = format!("UPDATE replay_versions SET {change} WHERE number = 2");
        assert!(project.connection.execute_batch(&sql).is_err(), "{change}");
    }
}

#[test]
fn the_stored_draft_follows_a_send() {
    let (_parent, mut project) = project();
    let id = project.add_replay_tab(&tab("a"), None, USER).unwrap();
    let base = |project: &Project| project.reader().unwrap().replay_draft(id).unwrap();
    let first = send(&mut project, id, None);
    let stored = base(&project);
    assert_eq!((stored.base, stored.revision), (Some(first), 1));
    let second = send(&mut project, id, Some(first));
    // The draft continues the second version, so a send after the first one leaves it alone.
    send(&mut project, id, Some(first));
    assert_eq!(base(&project).base, Some(second));
}
