//! **`MountBound` — a tracked read made before mount re-runs on the bind**
//! (card `w5-42`).
//!
//! A widget is built before it is mounted. A derived signal or an effect it
//! builds with itself reads its mount-bound sources BEFORE the runtime binds
//! them. The read must subscribe to the bind, or the reader stays stale
//! forever (the unbound-read bug an ad-hoc `RefCell<Option<ReadSignal>>` slot
//! has).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};
use openapp_widget::MountBound;

#[test]
fn an_effect_reading_it_before_mount_reruns_on_bind() {
    let _scope = SignalScope::new();
    let bound: MountBound<u8> = MountBound::new();
    let seen = Rc::new(Cell::new(None::<u8>));
    let runs = Rc::new(Cell::new(0u32));
    let _e = {
        let (bound, seen, runs) = (bound.clone(), Rc::clone(&seen), Rc::clone(&runs));
        guarded_effect(move || {
            runs.set(runs.get() + 1);
            seen.set(bound.get());
        })
    };
    SignalRuntime::flush();
    assert_eq!(seen.get(), None, "before mount the read answers None");

    let source = Signal::new(7u8);
    bound.bind(source.read_only());
    SignalRuntime::flush();
    assert_eq!(
        seen.get(),
        Some(7),
        "the effect that read the unbound handle must re-run when mount binds it \
         (runs: {})",
        runs.get()
    );

    // After the bind it tracks the source.
    source.set(9);
    SignalRuntime::flush();
    assert_eq!(
        seen.get(),
        Some(9),
        "after the bind the read tracks the source"
    );
}

#[test]
fn peek_adds_no_dependency() {
    let _scope = SignalScope::new();
    let bound: MountBound<u8> = MountBound::new();
    let source = Signal::new(1u8);
    bound.bind(source.read_only());
    let runs = Rc::new(Cell::new(0u32));
    let _e = {
        let (bound, runs) = (bound.clone(), Rc::clone(&runs));
        guarded_effect(move || {
            runs.set(runs.get() + 1);
            // PEEK-IN-SCOPE-OK: the witness asserts that peek adds no dependency.
            let _ = bound.peek();
        })
    };
    SignalRuntime::flush();
    let before = runs.get();
    source.set(2);
    SignalRuntime::flush();
    assert_eq!(runs.get(), before, "peek must not subscribe the reader");
    assert_eq!(bound.peek(), Some(2));
}

/// **A second bind while bound is a bug, loudly** (card `w5-57`). Mount binds
/// once; unmount unbinds (the runtime owns that door), so a re-mount binds an
/// UNBOUND handle. A bind on a handle that is still bound means two sources
/// raced for one reader — the earlier one silently lost. Measured before the
/// assert landed: across the five-crate suite the runtime never bound a handle
/// twice; every double bind came from fixtures re-preparing one widget.
#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "bound twice")]
fn a_second_bind_while_bound_panics_in_debug() {
    let _scope = SignalScope::new();
    let bound: MountBound<u8> = MountBound::new();
    let first = Signal::new(1u8);
    let second = Signal::new(2u8);
    bound.bind(first.read_only());
    bound.bind(second.read_only());
}

/// Every `.rs` file under `dir`, recursively.
fn rust_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("source dir") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// `(path, 1-based line, text)` for every non-comment source line of `crate_dir/src`.
fn source_lines(crate_dir: &str) -> Vec<(String, usize, String)> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(crate_dir);
    let mut files = Vec::new();
    rust_files(&root.join("src"), &mut files);
    files.sort();
    let mut lines = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(&file).expect("source file");
        let rel = file
            .strip_prefix(&root)
            .unwrap_or(&file)
            .to_string_lossy()
            .replace('\\', "/");
        let lexed = xtask::walk::lex(&text).expect("source-presence input must lex");
        for (i, line) in lexed.without_comments().lines().enumerate() {
            if !line.trim().is_empty() {
                lines.push((format!("{crate_dir}/{rel}"), i + 1, line.to_string()));
            }
        }
    }
    lines
}

/// **The late-bound read has exactly TWO shapes** (cards `w5-57`, `w5-56`).
/// A mount-filled source kept as an ad-hoc `RefCell<Option<ReadSignal<..>>>`
/// (or `WriteSignal`) slot subscribes to nothing before mount, so a reader
/// built with the widget stays stale forever. The widget crates hold such a
/// source only as a `MountBound` (bound once per mount), or observe a node's
/// `MountBound` through its re-pointable sibling `Attached` (an observer that
/// outlives the node it observes). Both are written once, in
/// `mount_bound.rs`, the one place the slot shape may appear; a hand-rolled
/// slot around either is red too.
#[test]
fn no_mount_filled_source_is_an_ad_hoc_slot() {
    let mut findings = Vec::new();
    for crate_dir in ["openapp-widget", "openapp-widgets"] {
        for (path, line, text) in source_lines(crate_dir) {
            if path == "openapp-widget/src/mount_bound.rs" {
                continue;
            }
            let compact: String = text.split_whitespace().collect();
            let slot = ["RefCell<Option<", "RefCell<Option<openapp_signals::"]
                .iter()
                .any(|p| {
                    [
                        "ReadSignal<",
                        "WriteSignal<",
                        "MountBound<",
                        "openapp_widget::MountBound<",
                        "Attached<",
                        "openapp_widget::Attached<",
                    ]
                    .iter()
                    .any(|s| compact.contains(&format!("{p}{s}")))
                });
            if slot {
                findings.push(format!("{path}:{line}: {}", text.trim()));
            }
        }
    }
    assert!(
        findings.is_empty(),
        "a mount-filled source kept as an ad-hoc slot (hold a `MountBound`, or observe one \
         through `Attached`):\n  {}",
        findings.join("\n  ")
    );
}

/// **A widget binds a `MountBound` only through `MountCtx::bind`** (card
/// `w5-57`). That door records the unbind in the node's capability record,
/// so removal clears the handle and a re-mount binds it afresh. A direct
/// `.bind(..)` on a widget's `MountBound` field skips the record: the handle
/// stays bound to a retired source, and the next mount of the same instance
/// panics (debug) on the double bind.
#[test]
fn no_widget_binds_a_mount_bound_outside_mount_ctx() {
    let lines = source_lines("openapp-widgets");
    let mut fields = std::collections::BTreeSet::new();
    for (_, _, text) in &lines {
        let compact: String = text.split_whitespace().collect();
        if let Some(at) = compact
            .find(":openapp_widget::MountBound<")
            .or_else(|| compact.find(":MountBound<"))
        {
            let name: String = compact[..at]
                .chars()
                .rev()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            if !name.is_empty() {
                fields.insert(name);
            }
        }
    }
    assert!(
        fields.contains("node_states"),
        "the scan must see the widgets' MountBound fields (found {fields:?})"
    );
    let mut findings = Vec::new();
    for (path, line, text) in &lines {
        let compact: String = text.split_whitespace().collect();
        for field in &fields {
            if compact.contains(&format!(".{field}.bind(")) {
                findings.push(format!("{path}:{line}: {}", text.trim()));
            }
        }
    }
    assert!(
        findings.is_empty(),
        "a widget binds a MountBound directly (use `MountCtx::bind`):\n  {}",
        findings.join("\n  ")
    );
}

/// **`Attached` re-points, and a tracked reader follows** (card `w5-56`).
/// An observer attached to one node's `MountBound`, then re-attached to a
/// second node's (a rebuilt container mounts before the old node is
/// removed): the reader re-runs on the re-point and then tracks the NEW
/// source; unbinding the OLD node's handle leaves the observer on the new one.
#[test]
fn attached_re_points_and_a_tracked_reader_follows() {
    let _scope = SignalScope::new();
    let observer: openapp_widget::Attached<MountBound<u8>> = openapp_widget::Attached::new();
    let seen = Rc::new(Cell::new(None::<u8>));
    let _e = {
        let (observer, seen) = (observer.clone(), Rc::clone(&seen));
        guarded_effect(move || seen.set(observer.get().and_then(|m| m.get())))
    };
    SignalRuntime::flush();
    assert_eq!(
        seen.get(),
        None,
        "before the first attach the read answers None"
    );

    let (old_src, new_src) = (Signal::new(1u8), Signal::new(2u8));
    let (old, new) = (MountBound::new(), MountBound::new());
    old.bind(old_src.read_only());
    observer.attach(old.clone());
    SignalRuntime::flush();
    assert_eq!(seen.get(), Some(1), "the reader follows the first attach");

    new.bind(new_src.read_only());
    observer.attach(new.clone());
    SignalRuntime::flush();
    assert_eq!(
        seen.get(),
        Some(2),
        "a re-point re-runs the reader onto the new handle"
    );

    // The old node's source moving no longer reaches the observer.
    old_src.set(5);
    SignalRuntime::flush();
    assert_eq!(seen.get(), Some(2), "the observer is off the old handle");
    new_src.set(3);
    SignalRuntime::flush();
    assert_eq!(seen.get(), Some(3), "and tracks the new one");
    assert_eq!(observer.peek().and_then(|m| m.peek()), Some(3));
}
