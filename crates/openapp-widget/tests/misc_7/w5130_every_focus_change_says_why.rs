//! **Every focus change says why** (card `w5-130`) — the roster of focus
//! producers.
//!
//! The FocusManager keeps ONE record of the current focus's cause: how it
//! arrived (Tab forward, Shift+Tab backward, a pointer press, the program),
//! whether a press put it on its own hit path, and the input modality at the
//! time. The ring (FOCUS_POINTER) and w5-121's reveal read that record; a
//! focused widget reads the arrival (`EventCtx::focus_arrival`). A producer
//! that moves focus through the wrong door records the wrong cause — a press
//! path through the plain `focus(handle)` would record `Programmatic` — so
//! every production call that sets or clears focus is listed here by (file,
//! function, door), closed in both directions: a call the roster does not name
//! is reported, and a roster line whose call is gone is reported.
//!
//! Doors: `focus(` (Programmatic), `focus_by_press(` (Pointer),
//! `focus_next(` (Forward), `focus_prev(` (Backward), `blur(` (clears).
//!
//! The scan reads production code only: each file up to its `#[cfg(test)]`
//! module, comments stripped.
//!
//! RED before the card: the pointer producers used `focus(`, and there was no
//! `focus_by_press(`.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// (file under `crates/`, function, door, count, why).
const ROSTER: &[(&str, &str, &str, usize, &str)] = &[
    (
        "openapp-widget/src/runtime.rs",
        "set_focus",
        "focus",
        1,
        "the app's own programmatic focus",
    ),
    (
        "openapp-widget/src/runtime.rs",
        "set_focus",
        "blur",
        1,
        "the app clears focus",
    ),
    (
        "openapp-widget/src/runtime.rs",
        "push_popup",
        "focus",
        1,
        "a popup's autofocus: the program places it",
    ),
    (
        "openapp-widget/src/runtime.rs",
        "unmount_modal",
        "focus",
        1,
        "a modal's close restores the prior focus",
    ),
    (
        "openapp-widget/src/runtime.rs",
        "mount_grid_editor",
        "focus",
        1,
        "a grid editor takes the keyboard when mounted",
    ),
    (
        "openapp-widget/src/runtime.rs",
        "unmount_grid_editor",
        "focus",
        1,
        "the editor's close restores the cell's focus",
    ),
    (
        "openapp-widget/src/runtime.rs",
        "restore_popup_focus",
        "focus",
        1,
        "canonical popup teardown restores prior focus or the accepted completion target",
    ),
    (
        "openapp-widget/src/runtime.rs",
        "restore_popup_focus",
        "blur",
        1,
        "a dismissed popup that had no prior focus",
    ),
    (
        "openapp-widget/src/runtime.rs",
        "dispatch_event_inner",
        "focus_by_press",
        1,
        "a click into the FindBar's search or replace field",
    ),
    (
        "openapp-widget/src/runtime.rs",
        "dispatch_event_inner",
        "focus_next",
        1,
        "Tab",
    ),
    (
        "openapp-widget/src/runtime.rs",
        "dispatch_event_inner",
        "focus_prev",
        1,
        "Shift+Tab",
    ),
    (
        "openapp-widget/src/runtime.rs",
        "settle_focus_and_ime_for_teardown",
        "blur",
        1,
        "the focused widget is torn down",
    ),
    (
        "openapp-widget/src/runtime.rs",
        "complete_dispatch",
        "focus_by_press",
        2,
        "a handler's focus request inside a press, and the click-to-focus fallback",
    ),
    (
        "openapp-widget/src/runtime.rs",
        "complete_dispatch",
        "focus",
        1,
        "a handler's focus request outside a press, including the bound AX Focus action",
    ),
    (
        "openapp-widget/src/runtime.rs",
        "complete_dispatch",
        "blur",
        1,
        "a handler releases focus",
    ),
    (
        "openapp-widget/src/runtime.rs",
        "complete_dispatch",
        "focus_next",
        1,
        "the wants_tab fallback, forward",
    ),
    (
        "openapp-widget/src/runtime.rs",
        "complete_dispatch",
        "focus_prev",
        1,
        "the wants_tab fallback, backward",
    ),
    // The mount frame drains the request twice in `layout`: before geometry, and after
    // the ring rebuild for a mount the layout itself deferred. One grant per request
    // (witness: `a_deferred_mounts_initial_focus_is_granted_once_by_the_second_drain`).
    (
        "openapp-widget/src/runtime.rs",
        "layout",
        "focus",
        2,
        "a widget's auto_focus on mount, also a deferred mount's",
    ),
    (
        "openapp-widget/src/runtime.rs",
        "surface_find_bar",
        "focus",
        1,
        "Cmd+F surfaces the FindBar and focuses its search field",
    ),
    (
        "openapp-widget/src/runtime.rs",
        "remove_widget_now",
        "blur",
        1,
        "the focused widget is removed",
    ),
    (
        "openapp-widget/src/runtime.rs",
        "unmount_hook_dialog",
        "focus",
        1,
        "a hook dialog's close restores the prior focus",
    ),
];

const DOORS: &[&str] = &[
    "focus_by_press",
    "focus_next",
    "focus_prev",
    "focus",
    "blur",
];

fn crates_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates/")
        .to_path_buf()
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("read dir").flatten() {
        let p = entry.path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|e| e == "rs") {
            out.push(p);
        }
    }
}

/// The production code of a file: up to its `#[cfg(test)]` module, each line's
/// `//` comment stripped.
fn production_code(text: &str) -> String {
    let mut out = String::new();
    let lexed = xtask::walk::lex(text).expect("source-presence input must lex");
    let lines: Vec<&str> = lexed.without_comments().lines().collect();
    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed == "#[cfg(test)]"
            && lines
                .get(i + 1)
                .is_some_and(|n| n.trim_start().starts_with("mod ") && n.contains('{'))
        {
            break;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// Files declared ONLY as a `#[cfg(test)]` `#[path = "…"]` module of another
/// source file (resolved against the declaring file's directory).
fn cfg_test_path_modules(files: &[PathBuf]) -> std::collections::BTreeSet<PathBuf> {
    let mut out = std::collections::BTreeSet::new();
    for file in files {
        let Ok(text) = std::fs::read_to_string(file) else {
            continue;
        };
        let lines: Vec<&str> = text.lines().map(str::trim).collect();
        for (i, line) in lines.iter().enumerate() {
            if *line != "#[cfg(test)]" {
                continue;
            }
            let path_attr = lines
                .get(i + 1)
                .and_then(|l| l.strip_prefix("#[path = \""))
                .and_then(|l| l.strip_suffix("\"]"));
            let is_mod = lines
                .get(i + 2)
                .is_some_and(|l| l.starts_with("mod ") || l.starts_with("pub(crate) mod "));
            if let (Some(rel), true) = (path_attr, is_mod) {
                if let Some(dir) = file.parent() {
                    out.insert(dir.join(rel));
                }
            }
        }
    }
    out
}

/// Every focus door called on a FocusManager (`.focus` / `focus_mut()` /
/// `focus_manager_mut()` receivers, wrapped calls included), counted by
/// (file, enclosing function, door).
fn census() -> BTreeMap<(String, String, String), usize> {
    let root = crates_dir();
    let mut files = Vec::new();
    for krate in std::fs::read_dir(&root).expect("read crates").flatten() {
        let src = krate.path().join("src");
        if src.is_dir() {
            rust_files(&src, &mut files);
        }
    }
    // A file the crate includes only as a `#[cfg(test)] #[path = ".."] mod` is
    // test code, like the `#[cfg(test)]` tail `production_code` drops (the
    // wave-4 reconcile split such tails into sibling `*_tests.rs` files).
    let test_modules = cfg_test_path_modules(&files);
    let mut found = BTreeMap::new();
    for path in files {
        if test_modules.contains(&path) {
            continue;
        }
        let rel = path
            .strip_prefix(&root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let code = production_code(&std::fs::read_to_string(&path).expect("read source"));
        let squashed: String = code.split_whitespace().collect::<Vec<_>>().join(" ");
        for receiver in [
            ".focus .",
            ".focus.",
            "focus_mut() .",
            "focus_mut().",
            "focus_manager_mut() .",
            "focus_manager_mut().",
        ] {
            let mut from = 0;
            while let Some(at) = squashed[from..].find(receiver) {
                let start = from + at + receiver.len();
                from = start;
                let rest = squashed[start..].trim_start();
                let Some(door) = DOORS.iter().find(|d| {
                    rest.starts_with(&format!("{d}(")) || rest.starts_with(&format!("{d} ("))
                }) else {
                    continue;
                };
                let before = &squashed[..start];
                let function = before
                    .rmatch_indices("fn ")
                    .find_map(|(i, _)| {
                        let name: String = before[i + 3..]
                            .chars()
                            .take_while(|c| c.is_alphanumeric() || *c == '_')
                            .collect();
                        (!name.is_empty()).then_some(name)
                    })
                    .unwrap_or_else(|| "?".to_owned());
                *found
                    .entry((rel.clone(), function, (*door).to_owned()))
                    .or_insert(0) += 1;
            }
        }
    }
    found
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=source-arm; mechanism=every production call that sets or clears keyboard focus is on the roster by (file, function, door) with its count, closed both ways — a pointer path through the plain `focus(` door (which records Programmatic) or an unlisted focus producer is reported by name
#[test]
fn every_focus_change_is_on_the_roster_with_its_door() {
    let found = census();
    let mut findings = Vec::new();
    let mut expected: BTreeMap<(String, String, String), usize> = BTreeMap::new();
    for (file, function, door, count, _) in ROSTER {
        *expected
            .entry((
                (*file).to_owned(),
                (*function).to_owned(),
                (*door).to_owned(),
            ))
            .or_insert(0) += count;
    }
    for (key, n) in &found {
        match expected.get(key) {
            Some(want) if want == n => {}
            Some(want) => findings.push(format!("{}::{} calls `{}(` {n}×, the roster says {want}×", key.0, key.1, key.2)),
            None => findings.push(format!(
                "{}::{} calls `{}(` {n}× and is not on the roster — say why focus moves there and through which door",
                key.0, key.1, key.2
            )),
        }
    }
    for (key, want) in &expected {
        if !found.contains_key(key) {
            findings.push(format!(
                "{}::{} — roster line `{}(` {want}× has no call any more",
                key.0, key.1, key.2
            ));
        }
    }
    assert!(
        found.len() >= 10,
        "the scan found only {} producers — it sees nothing",
        found.len()
    );
    assert!(
        findings.is_empty(),
        "[w5-130 focus roster]\n{}",
        findings.join("\n")
    );
}
