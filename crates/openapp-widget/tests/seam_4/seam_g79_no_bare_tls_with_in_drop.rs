//! **G79 STRUCTURAL SWEEP — a `Drop` may not reach a thread-local with bare
//! `.with()` unless it provably cannot run during thread-local TEARDOWN.**
//!
//! # The bomb this closes
//!
//! `SpellRunner::drop` called `RUNNERS.with(..)`. The runner is held by an `Rc`
//! that the signals graph's effect closures capture, and on the real
//! `request_quit` exit path the registry's thread-local is destroyed BEFORE the
//! graph that owns those closures — so the graph's teardown dropped the runner
//! into an already-destroyed thread-local. `LocalKey::with` panics with
//! `AccessError` there, and **a panic in a thread-local destructor is a fatal
//! abort, not a recoverable unwind**: every clean ⌘Q died with SIGABRT (6/6
//! reproducible), taking all exit-time teardown with it — no clean-exit work
//! could ever run, so a clean quit was indistinguishable from a crash to the
//! next launch. Fixed at `spell_runner.rs` with `try_with`; the behavioral
//! witness lives beside it (`g79_teardown_tests`, which aborts this process
//! when the fix is reverted).
//!
//! # The rule
//!
//! Heap state the signals graph can own outlives ordinary scopes and is dropped
//! during teardown, so any `Drop` on it must use `try_with` (or not touch a
//! thread-local at all). A STACK-SCOPED RAII guard is a different animal: it is
//! constructed and dropped inside one call frame, long before the thread exits,
//! so bare `with` there is correct and its panic-on-misuse is a real signal.
//!
//! # How this gate works
//!
//! It walks the workspace's `crates/*/src` at test time — a directory walk, not
//! `include_str!`, so a NEW file is covered the day it lands — parses every
//! `impl Drop` body, and flags each `SCREAMING_CASE.with(` inside it. Every hit
//! must be classified in [`ALLOWLIST`] with its reason, or use `try_with`.
//! Adding a `Drop` that touches a thread-local now forces the author to answer
//! one question: *can the graph hold this?*

use std::path::{Path, PathBuf};

/// Why a bare `with()` inside a `Drop` is safe for a given type.
#[derive(Clone, Copy, Debug)]
enum Safe {
    /// A stack-scoped RAII guard: constructed and dropped within one call
    /// frame, never stored in heap state the signals graph can reach, so it
    /// cannot still be alive at thread exit.
    StackRaii,
    /// Field-stored, but owned by a frame that unwinds BEFORE thread exit
    /// (documented per entry).
    ExitPathFrame,
}

/// `(file suffix, Drop type, thread-local, why)`. Keyed on the file's tail so
/// the entries stay readable; the type + TLS make each row exact.
const ALLOWLIST: &[(&str, &str, &str, Safe)] = &[
    // U4-15: capture_chip_paints_for_test creates this private local Reset
    // inside one synchronous call and drops it on return/unwind. It is never
    // returned or stored in the graph; the callback cannot capture the guard.
    (
        "openapp-devtools/src/inner/chrome_fallback.rs",
        "Reset",
        "CHIP_PAINT_CAPTURE",
        Safe::StackRaii,
    ),
    // Private Reset exists only inside synchronous pump_tray_events.
    // Its stack local drops on return/unwind before TLS teardown; the guard
    // is never retained by an icon, subscription, or queued tray event.
    (
        "openapp-platform-services/src/windows/tray.rs",
        "Reset",
        "PUMPING",
        Safe::StackRaii,
    ),
    // Private Reset exists only inside synchronous pump_pending_menu_actions.
    // Its stack local drops on return/unwind before TLS teardown; it cannot
    // escape into a signal, queued callback, or heap-owned provider.
    (
        "openapp-platform-services/src/windows/menu.rs",
        "Reset",
        "PUMPING",
        Safe::StackRaii,
    ),
    // Private, zero-sized guard created only as a local in synchronous run_app.
    // Its Drop runs when that call returns/unwinds, before thread-local teardown;
    // it is never stored in a signal/effect or returned to the caller.
    (
        "openapp-platform/src/app.rs",
        "LinuxEventLoopGuard",
        "EVENT_LOOP_RUNNING",
        Safe::StackRaii,
    ),
    // ── openapp-platform ──
    (
        "openapp-platform/src/app.rs",
        "DispatcherGuard",
        "OPEN_DISPATCHER",
        Safe::ExitPathFrame,
    ),
    (
        "openapp-platform/src/app.rs",
        "DispatcherGuard",
        "OPEN_DEFERRED_QUEUE",
        Safe::ExitPathFrame,
    ),
    (
        "openapp-platform/src/app.rs",
        "DispatcherGuard",
        "CLOSE_DEFERRED_QUEUE",
        Safe::ExitPathFrame,
    ),
    (
        "openapp-platform/src/app.rs",
        "DispatcherGuard",
        "WINDOW_OP_QUEUE",
        Safe::ExitPathFrame,
    ),
    (
        "openapp-platform/src/clipboard.rs",
        "Guard",
        "BACKEND_OVERRIDE",
        Safe::StackRaii,
    ),
    (
        "openapp-platform/src/dialog.rs",
        "Guard",
        "BACKEND_OVERRIDE",
        Safe::StackRaii,
    ),
    (
        "openapp-platform/src/dialog.rs",
        "Guard",
        "SCRIPT_QUEUE",
        Safe::StackRaii,
    ),
    (
        "openapp-platform/src/hotkey_service.rs",
        "MockHandle",
        "INSTALLED_HOTKEY_SERVICE",
        Safe::StackRaii,
    ),
    // Restore is private to the synchronous Windows installer unit test.
    // Its only value is the stack local _restore, never moved, returned, or
    // captured by a signal/provider. Return/unwind drops it before the libtest
    // worker thread's TLS teardown, restoring the two slots it saved.
    (
        "openapp-platform/src/hotkey_service.rs",
        "Restore",
        "INSTALLED_HOTKEY_SERVICE",
        Safe::StackRaii,
    ),
    (
        "openapp-platform/src/hotkey_service.rs",
        "Restore",
        "DEVTOOLS_HOTKEY_CALLBACK",
        Safe::StackRaii,
    ),
    // ── openapp-signals ──
    (
        "openapp-signals/src/graph.rs",
        "DerivedBodyGuard",
        "DERIVED_BODY_DEPTH",
        Safe::StackRaii,
    ),
    (
        "openapp-signals/src/graph.rs",
        "FlushDepthGuard",
        "FLUSH_DEPTH",
        Safe::StackRaii,
    ),
    (
        "openapp-signals/src/runtime.rs",
        "WidgetTrackingGuard",
        "WIDGET_TRACKING_STACK",
        Safe::StackRaii,
    ),
    // ── openapp-style / -trace ──
    // (`platform_bridge.rs` `ForceSystemThemeGuard` -> `SYSTEM_APPEARANCE_READER` left this list:
    // its Drop now uses `try_with` on both thread-locals — style-axes theme-roles.)
    (
        "openapp-trace/src/clock.rs",
        "TestClockGuard",
        "TEST_CLOCK",
        Safe::StackRaii,
    ),
    // (`subscriber.rs` `InDispatchReset` -> `IN_DISPATCH` left this list: the
    // slot's `RefMut` is the dispatch guard now — unsafe-cleanup lane 1.)
    (
        "openapp-trace/src/subscriber.rs",
        "DevToolsScopeGuard",
        "DEVTOOLS_SUPPRESS_DEPTH",
        Safe::StackRaii,
    ),
    (
        "openapp-trace/src/subscriber.rs",
        "TraceOriginScope",
        "TRACE_ORIGIN_WINDOW",
        Safe::StackRaii,
    ),
    // ── openapp-widget ──
    (
        "openapp-widget/src/paint.rs",
        "PaintScope",
        "PAINT_SCOPE_WINDOW_ID",
        Safe::StackRaii,
    ),
    (
        "openapp-widget/src/runtime.rs",
        "StickyFrameGuard",
        "STICKY_FRAMES",
        Safe::StackRaii,
    ),
    (
        "openapp-widget/src/shadow.rs",
        "SuppressCrossCheckGuard",
        "SUPPRESS_CROSS_CHECK",
        Safe::StackRaii,
    ),
];

/// The workspace's `crates/` directory.
fn crates_dir() -> PathBuf {
    // CARGO_MANIFEST_DIR == <root>/crates/openapp-widget
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates/")
        .to_path_buf()
}

/// Every `.rs` under `crates/*/src` (production only — test fixtures define
/// their own throwaway guards and never reach a shipped teardown).
fn production_sources() -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }
    let mut out = Vec::new();
    for c in std::fs::read_dir(crates_dir())
        .expect("crates/ readable")
        .flatten()
    {
        let src = c.path().join("src");
        if src.is_dir() {
            walk(&src, &mut out);
        }
    }
    out.sort();
    out
}

/// The `{ .. }` body starting at the first brace at/after `from`.
fn brace_body(src: &str, from: usize) -> Option<(usize, usize)> {
    let bytes = src.as_bytes();
    let start = src[from..].find('{')? + from;
    let (mut depth, mut i) = (0usize, start);
    while i < bytes.len() {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some((start, i + 1));
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// The type name in `impl [<..>] Drop for NAME [<..>] {`.
fn drop_type(header: &str) -> String {
    header
        .rsplit(" for ")
        .next()
        .unwrap_or("")
        .split(['<', '{', ' '])
        .find(|s| !s.is_empty())
        .unwrap_or("")
        .trim()
        .to_string()
}

/// A bare `SCREAMING_CASE.with(` (the thread-local naming convention) inside
/// `body`. `try_with(` cannot match: the identifier scan stops at `.`.
fn bare_tls_with(body: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (i, _) in body.match_indices(".with(") {
        let name: String = body[..i]
            .chars()
            .rev()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        let is_tls_ident = !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
            && name.chars().any(|c| c.is_ascii_uppercase());
        if is_tls_ident {
            out.push(name);
        }
    }
    out.sort();
    out.dedup();
    out
}

/// Every `(relative path, Drop type, thread-local, line)` where a `Drop` body
/// reaches a thread-local with bare `with()`. Line-based on purpose: a real
/// `impl Drop for X` always carries both tokens on one line, while a doc
/// comment mentioning "Drop for" never starts a line with `impl`.
fn bare_with_sites() -> Vec<(String, String, String, usize)> {
    let root = crates_dir();
    let mut out = Vec::new();
    for path in production_sources() {
        let Ok(src) = std::fs::read_to_string(&path) else {
            continue;
        };
        let rel = path
            .strip_prefix(&root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let mut offset = 0usize;
        for line in src.lines() {
            if line.trim_start().starts_with("impl") && line.contains(" Drop for ") {
                if let Some((bs, be)) = brace_body(&src, offset) {
                    let ty = drop_type(&src[offset..bs]);
                    let no = src[..offset].matches('\n').count() + 1;
                    for tls in bare_tls_with(&src[bs..be]) {
                        out.push((rel.clone(), ty.clone(), tls, no));
                    }
                }
            }
            offset += line.len() + 1;
        }
    }
    out
}

#[test]
fn no_unclassified_bare_tls_access_in_a_drop_impl() {
    let sites = bare_with_sites();
    let unclassified: Vec<String> = sites
        .iter()
        .filter(|(rel, ty, tls, _)| {
            !ALLOWLIST
                .iter()
                .any(|(f, t, k, _)| rel.ends_with(f) && t == ty && k == tls)
        })
        .map(|(rel, ty, tls, no)| format!("  {rel}:{no}  impl Drop for {ty}  ->  {tls}.with()"))
        .collect();

    assert!(
        unclassified.is_empty(),
        "G79 STRUCTURAL SWEEP: {} `Drop` impl(s) reach a thread-local with BARE `with()` \
         and are not classified:\n{}\n\n\
         A panic in a thread-local destructor is a FATAL ABORT, so a `Drop` that can run \
         during teardown must use `try_with`. Decide which this is:\n\
         - Can the signals graph (or any long-lived `Rc` / heap state) own this value? Then \
           it CAN drop during teardown -> switch to `try_with` (see spell_runner.rs, G79).\n\
         - Is it a stack-scoped RAII guard that provably dies inside its call frame? Then \
           add a classified ALLOWLIST row with that reason.\n\
         Do NOT silence this by widening the allowlist without classifying.",
        unclassified.len(),
        unclassified.join("\n")
    );

    // A walk that silently found nothing (moved crates, changed layout) would
    // pass vacuously — pin that it is really reading the workspace.
    assert!(
        sites.len() >= 20,
        "the sweep found only {} bare-`with`-in-`Drop` sites across crates/*/src ({} files \
         walked) — the walk is probably not reaching the sources any more",
        sites.len(),
        production_sources().len()
    );
}

#[test]
fn the_allowlist_has_no_stale_rows() {
    let sites = bare_with_sites();
    let stale: Vec<String> = ALLOWLIST
        .iter()
        .filter(|(f, t, k, _)| {
            !sites
                .iter()
                .any(|(rel, ty, tls, _)| rel.ends_with(f) && ty == t && tls == k)
        })
        .map(|(f, t, k, _)| format!("  {f}  impl Drop for {t}  ->  {k}.with()"))
        .collect();
    assert!(
        stale.is_empty(),
        "G79 sweep: {} ALLOWLIST row(s) no longer match any source site — the code moved or \
         was fixed; drop the row so the list keeps meaning what it says:\n{}",
        stale.len(),
        stale.join("\n")
    );
}
