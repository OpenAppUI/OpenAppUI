//! Real native directory-watch regressions: existing children, replacement,
//! batched additions, bounded depth, explicit overlapping roots and retirement.
use notify::{
    event::{CreateKind, ModifyKind},
    Event, EventKind, RecursiveMode, Watcher,
};
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

fn watch(
    path: &Path,
    mode: RecursiveMode,
) -> (notify::RecommendedWatcher, Receiver<notify::Result<Event>>) {
    let (tx, rx) = mpsc::channel();
    let mut watcher = notify::recommended_watcher(tx).expect("native watcher");
    watcher.watch(path, mode).expect("register native watch");
    (watcher, rx)
}
fn await_event(
    rx: &Receiver<notify::Result<Event>>,
    path: &Path,
    predicate: impl Fn(&EventKind) -> bool,
) {
    let deadline = Instant::now() + Duration::from_millis(400);
    loop {
        let event = rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap_or_else(|error| panic!("no native event for {}: {error}", path.display()))
            .expect("native watch must not return errors");
        if event.paths.iter().any(|p| p == path) && predicate(&event.kind) {
            return;
        }
    }
}
fn data(kind: &EventKind) -> bool {
    matches!(kind, EventKind::Modify(ModifyKind::Data(_)))
}
fn created(kind: &EventKind) -> bool {
    matches!(kind, EventKind::Create(_))
}
fn no_data_under(rx: &Receiver<notify::Result<Event>>, path: &Path) {
    let deadline = Instant::now() + Duration::from_millis(200);
    loop {
        match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(event) => {
                let event = event.expect("native watch error");
                assert!(
                    !data(&event.kind) || !event.paths.iter().any(|p| p.starts_with(path)),
                    "out-of-scope data event: {event:?}"
                );
            }
            Err(mpsc::RecvTimeoutError::Timeout) => return,
            Err(error) => panic!("watcher unexpectedly retired: {error}"),
        }
    }
}
#[test]
fn native_nonrecursive_existing_file_and_repeated_replacement_stay_armed() {
    let temp = tempfile::TempDir::new().unwrap();
    let file = temp.path().join("theme.toml");
    std::fs::write(&file, b"seed").unwrap();
    let (_watch, rx) = watch(temp.path(), RecursiveMode::NonRecursive);
    std::fs::write(&file, b"first in-place update").unwrap();
    await_event(&rx, &file, data);
    for round in 0..2 {
        let sibling = temp.path().join(format!("replacement-{round}.tmp"));
        std::fs::write(&sibling, b"atomic replacement").unwrap();
        std::fs::rename(&sibling, &file).unwrap();
        // Create is delivered after the replacement inode is subscribed.
        await_event(&rx, &file, created);
        for event in rx.try_iter() {
            event.expect("native watch error");
        }
        std::fs::write(&file, format!("in-place after replacement {round}")).unwrap();
        await_event(&rx, &file, data);
    }
}
#[test]
fn native_nonrecursive_batched_children_are_all_registered_without_descendant_leaks() {
    let temp = tempfile::TempDir::new().unwrap();
    let (_watch, rx) = watch(temp.path(), RecursiveMode::NonRecursive);
    let paths: Vec<PathBuf> = (0..3)
        .map(|i| temp.path().join(format!("child-{i}")))
        .collect();
    for path in &paths {
        std::fs::write(path, b"initial").unwrap();
    }
    let mut seen = std::collections::HashSet::new();
    let deadline = Instant::now() + Duration::from_millis(400);
    while seen.len() < paths.len() {
        let event = rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .expect("all batched children must be announced")
            .expect("native watch error");
        if matches!(event.kind, EventKind::Create(CreateKind::File)) {
            for path in event.paths {
                if paths.contains(&path) {
                    seen.insert(path);
                }
            }
        }
    }
    for path in &paths {
        std::fs::write(path, b"in-place").unwrap();
        await_event(&rx, path, data);
    }
    let sub = temp.path().join("nested");
    std::fs::create_dir(&sub).unwrap();
    await_event(&rx, &sub, created);
    for event in rx.try_iter() {
        event.expect("native watch error");
    }
    std::fs::write(sub.join("outside-scope"), b"not a direct child").unwrap();
    no_data_under(&rx, &sub);
}
#[test]
fn native_overlapping_root_unwatch_preserves_only_remaining_scope_then_stops() {
    let temp = tempfile::TempDir::new().unwrap();
    let sub = temp.path().join("nested");
    let deep = sub.join("deeper");
    std::fs::create_dir_all(&deep).unwrap();
    let direct = sub.join("direct");
    let descendant = deep.join("descendant");
    std::fs::write(&direct, b"seed").unwrap();
    std::fs::write(&descendant, b"seed").unwrap();
    let (mut watcher, rx) = watch(temp.path(), RecursiveMode::Recursive);
    watcher.watch(&sub, RecursiveMode::NonRecursive).unwrap();
    watcher.unwatch(temp.path()).unwrap();
    std::fs::write(&direct, b"still watched").unwrap();
    await_event(&rx, &direct, data);
    for event in rx.try_iter() {
        event.expect("native watch error");
    }
    std::fs::write(&descendant, b"outside remaining scope").unwrap();
    no_data_under(&rx, &deep);
    watcher.unwatch(&sub).unwrap();
    std::fs::write(&direct, b"retired").unwrap();
    no_data_under(&rx, &sub);
}
#[test]
fn native_recursive_new_subtree_is_armed_before_create_is_published() {
    let temp = tempfile::TempDir::new().unwrap();
    let (_watcher, rx) = watch(temp.path(), RecursiveMode::Recursive);
    let sub = temp.path().join("new-subtree");
    let staging = tempfile::TempDir::new().unwrap();
    std::fs::write(staging.path().join("child"), b"seed").unwrap();
    std::fs::rename(staging.path(), &sub).unwrap();
    let child = sub.join("child");
    await_event(&rx, &sub, created);
    for event in rx.try_iter() {
        event.expect("native watch error");
    }
    std::fs::write(&child, b"after announcement").unwrap();
    await_event(&rx, &child, data);
}
