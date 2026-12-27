//! SPEC-RED truth-bomb witnesses for the `WindowHandle::close()` contract —
//! untestable-band inspection ledger **#3** and **#4**
//! (`docs/openapp-platform-deficiency.md` §"Untestable-band inspection
//! ledger", 2026-06-12).
//!
//! HOUSE POLICY (precedent: commit 4e72d7bb + sibling `tests/spec_red_*.rs`
//! files): a verified production defect gets an un-`#[ignore]`'d witness that
//! asserts the DESIRED/documented contract and therefore FAILS today. These
//! tests are left RED on purpose; only the real fix may green them.
//!
//! * **Ledger #3 — `WindowHandle::close()` never closes the OS window.**
//!   `window.rs:676-682` removes only the `RuntimeWindows` registry entry;
//!   the winit-side handler's `owned_windows` / `winit_to_our` maps are
//!   untouched, so the `OwnedWindow` — whose `Rc<winit::window::Window>` and
//!   softbuffer `Surface` keep the NSWindow alive — is never dropped. The
//!   NSWindow closes only on `winit::window::Window::drop`, which never
//!   runs. This violates `close()`'s own rustdoc: "The runtime drops the
//!   underlying `winit::window::Window` and `softbuffer::Surface`; if this
//!   was the last window, the event loop exits".
//!
//! * **Ledger #4 — the cached softbuffer `Context` pins window #1's `Rc`
//!   forever.** `app.rs:599-610` lazily builds `self.sb_context` from the
//!   FIRST window's `Rc` and never clears or re-keys it (softbuffer's CG
//!   context stores the display handle — that `Rc` — itself). Closing the
//!   first window of a multi-window app therefore leaves a frozen ghost
//!   NSWindow whose events — including close clicks — are silently dropped
//!   at the `winit_to_our` miss (`app.rs:858-862`). Interlock with #3: even
//!   once `close()` is fixed to drop the `OwnedWindow`, `sb_context` remains
//!   the last `Rc` pinning the ghost — remediate together.
//!
//! WITNESS SHAPE: source-structure RED (ladder rung 2) for both bugs. The
//! behavioral rung is unreachable headless: `owned_windows`, `winit_to_our`
//! and `sb_context` are private fields of the winit `ApplicationHandler`
//! (`OpenAppHandler`) with no test seam; dropping a real NSWindow requires
//! the live macOS event loop on the main thread (and winit's in-process
//! recreation latch forbids a second one-shot loop); the subprocess smokes
//! cannot observe handler-internal map state. So these tests `fs::read` the
//! implicated sources with line comments stripped — a comment cannot green
//! them — and assert the structure the fix necessarily creates.
//!
//! Dependency-free by convention (`std::fs` only) so the witnesses always
//! run, with or without the `__test-support` / `__test-mock-os` features.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Absolute path under this crate for a manifest-relative subpath.
fn crate_path(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(rel)
}

/// Read a source file and drop every line whose trimmed form starts with
/// `//` (line comments AND `///`/`//!` doc comments). Band-aid immunity:
/// nothing a comment says can satisfy the assertions below — only code (or
/// string literals, which the assert messages explicitly call out as a
/// non-fix) can match.
fn stripped_source(rel: &str) -> String {
    let path = crate_path(rel);
    let src = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{} must be readable: {e}", path.display()));
    openapp_test_source::walk::lex(&src)
        .expect("source-presence input must lex")
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join("\n")
}

/// The `{ ... }` span starting at the first `{` at-or-after `from`.
///
/// Plain depth counting is sound here: at authoring time both scanned files
/// were verified to contain no string/char literal with unbalanced braces
/// (`format!` placeholders like `{e}` are balanced and cancel out).
fn brace_span_after(src: &str, from: usize) -> Option<&str> {
    let open = from + src[from..].find('{')?;
    let mut depth = 0usize;
    for (i, ch) in src[open..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&src[open..=open + i]);
                }
            }
            _ => {}
        }
    }
    None
}

/// The brace-matched body of the fn whose signature contains `signature`
/// (first occurrence in the comment-stripped source).
fn fn_body<'a>(stripped: &'a str, signature: &str) -> Option<&'a str> {
    let at = stripped.find(signature)?;
    brace_span_after(stripped, at + signature.len())
}

/// Every `fn` body in the comment-stripped source: scan for word-boundary
/// `fn ` occurrences and brace-match each body. Bodyless trait-method
/// declarations (a `;` before the next `{`) are skipped.
fn fn_bodies(stripped: &str) -> Vec<&str> {
    let bytes = stripped.as_bytes();
    let mut bodies = Vec::new();
    let mut search = 0usize;
    while let Some(rel) = stripped[search..].find("fn ") {
        let at = search + rel;
        search = at + 3;
        let word_start =
            at == 0 || !(bytes[at - 1].is_ascii_alphanumeric() || bytes[at - 1] == b'_');
        if !word_start {
            continue;
        }
        let tail = &stripped[at..];
        match (tail.find(';'), tail.find('{')) {
            // Bodyless declaration (e.g. a required trait method): skip.
            (Some(semi), Some(brace)) if semi < brace => continue,
            (_, Some(_)) => {
                if let Some(body) = brace_span_after(stripped, at + 3) {
                    bodies.push(body);
                }
            }
            _ => {}
        }
    }
    bodies
}

/// All identifier-shaped tokens (`[A-Za-z_][A-Za-z0-9_]*`) in `code`.
fn identifiers(code: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut cur = String::new();
    for ch in code.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            cur.push(ch);
        } else if !cur.is_empty() {
            let tok = std::mem::take(&mut cur);
            if !tok.starts_with(|c: char| c.is_ascii_digit()) {
                out.insert(tok);
            }
        }
    }
    if !cur.is_empty() && !cur.starts_with(|c: char| c.is_ascii_digit()) {
        out.insert(cur);
    }
    out
}

// SPEC-RED(ledger #3): `WindowHandle::close()` must actually close the OS
// window. Today its body (window.rs:676-682, sole statement
// `rt.borrow_mut().windows.remove(&self.id)`) removes only the
// `RuntimeWindows` registry entry — it never signals the winit-side handler,
// so the `OwnedWindow` keeping the NSWindow alive is never dropped and the
// on-screen window survives forever, violating close()'s own rustdoc. The
// fix necessarily makes the body dispatch a close signal toward the handler
// (mirror of the OPEN_DEFERRED_QUEUE deferred-open pattern), which this
// witness detects as a close-flavored identifier appearing in the
// (comment-stripped) body. RED today: the body contains zero such
// identifiers.
#[test]
fn ledger_3_close_body_signals_the_handler_to_drop_the_owned_window() {
    let window_rs = stripped_source("src/window.rs");
    let body = fn_body(&window_rs, "pub fn close(self)").unwrap_or_else(|| {
        panic!(
            "premise moved: `pub fn close(self)` not found in \
             crates/openapp-platform/src/window.rs. If `WindowHandle::close` \
             was renamed or re-signed, re-point this ledger-#3 witness at the \
             new close dispatch path — do NOT delete it: the close()-never-\
             closes-the-NSWindow defect is a verified production bug."
        )
    });

    let ids = identifiers(body);
    let close_flavored = ids
        .iter()
        .filter(|id| id.to_ascii_lowercase().contains("close"))
        .count();

    assert!(
        close_flavored > 0,
        "LEDGER #3 (docs/openapp-platform-deficiency.md): \
         `WindowHandle::close()` violates its own rustdoc — it removes only \
         the `RuntimeWindows` registry entry, so the handler's `OwnedWindow` \
         (the `Rc<winit::window::Window>` + softbuffer `Surface` keeping the \
         NSWindow alive) is never dropped and the OS window NEVER closes \
         (winit closes the NSWindow only on `Window::drop`, which never \
         runs). DESIRED CONTRACT: the body of `pub fn close(self)` must \
         signal the winit-side handler to drop the OwnedWindow — e.g. push \
         onto a deferred close-request queue / set a pending-close flag that \
         app.rs's close machinery (the path that already does \
         `owned_windows.remove` + `winit_to_our.remove` + the last-window \
         `event_loop.exit()` check for OS-initiated CloseRequested) consumes \
         on the next loop tick, mirroring the OPEN_DEFERRED_QUEUE pattern. \
         Name the channel with 'close' in it (CLOSE_DEFERRED_QUEUE / \
         pending_closes / request_close / ...) so this structural witness \
         can see the dispatch. A do-nothing marker is not a fix: the \
         companion witness requires app.rs to consume the SAME identifier. \
         close() body today (comment-stripped): {body}"
    );
}

// SPEC-RED(ledger #3): the close signal must be CONSUMED by the handler —
// a cross-component path must exist from `WindowHandle::close()` in
// window.rs to the `owned_windows` removal machinery in app.rs. Any real
// fix creates a NAMED shared channel (a queue static, a registry
// flag/field, or a drain/request method) that BOTH files reference in
// non-comment code. RED today: the only close-flavored identifiers the two
// files share are the pre-existing non-channel ones (`close` — the fn name
// on one side, an unrelated error-string word on the other — plus app.rs's
// own `on_window_close` / `CloseRequested`), which are baselined out below.
#[test]
fn ledger_3_handler_and_close_dispatch_share_a_named_close_channel() {
    let window_rs = stripped_source("src/window.rs");
    let app_rs = stripped_source("src/app.rs");

    // Premise: the consuming machinery this witness points the fix at still
    // exists (the OS-initiated CloseRequested arm is today's only
    // `owned_windows` removal site).
    assert!(
        app_rs.contains("owned_windows.remove"),
        "premise moved: crates/openapp-platform/src/app.rs no longer \
         contains `owned_windows.remove`. The ledger-#3 fix must route \
         `WindowHandle::close()` into whatever machinery now drops the \
         handler's OwnedWindow — re-point this witness at it."
    );

    let win_ids = identifiers(&window_rs);
    let app_ids = identifiers(&app_rs);

    // Close-flavored identifiers that exist on both sides TODAY without
    // constituting a close()->handler channel. Compared lowercased.
    let baseline = ["close", "on_window_close", "closerequested"];

    let shared_channel = win_ids
        .iter()
        .filter(|id| app_ids.contains(id.as_str()))
        .filter(|id| {
            let lower = id.to_ascii_lowercase();
            lower.contains("close") && !baseline.contains(&lower.as_str())
        })
        .count();

    assert!(
        shared_channel > 0,
        "LEDGER #3 (docs/openapp-platform-deficiency.md): no cross-component \
         close channel exists — `WindowHandle::close()` (window.rs) removes \
         a registry entry and stops, while the only code that actually drops \
         an OwnedWindow (app.rs: `owned_windows.remove` + \
         `winit_to_our.remove` + last-window `event_loop.exit()`) runs \
         solely for OS-initiated `WindowEvent::CloseRequested`. DESIRED \
         CONTRACT: the fix introduces a NAMED close-request channel — a \
         deferred queue static, a pending-close flag/field on the registry, \
         or a request/drain method pair — referenced in non-comment code by \
         BOTH window.rs (producer: `close()` or its dispatch path) and \
         app.rs (consumer: routed into the same OwnedWindow-removal + \
         last-window-exit machinery the CloseRequested arm uses). Expected \
         at least one shared identifier containing 'close' beyond the \
         pre-existing baseline {baseline:?}. String literals do not count \
         as a channel — a green that does not actually route close() into \
         the handler's removal path will be rejected at verification. Also \
         remediate the ledger-'hazards' drag-state-survives-close item \
         together with this fix (it activates the moment close() works)."
    );
}

// SPEC-RED(ledger #4): every code path that removes an `OwnedWindow` from
// `owned_windows` must address the cached softbuffer `Context`
// (`self.sb_context`). Today the cache is built from window #1's
// `Rc<winit::window::Window>` in `create_window_with_id` (app.rs:599-610),
// assigned exactly once, and never cleared or re-keyed — no removal path
// mentions it. softbuffer's CG context stores the display handle (that Rc)
// itself, so after window #1 closes in a multi-window app its NSWindow
// survives as a frozen ghost whose events — including the user's close
// clicks — are silently dropped at the `winit_to_our` miss. RED today: the
// fn body containing `owned_windows.remove` (the CloseRequested arm in
// `window_event`) never mentions `sb_context`.
#[test]
fn ledger_4_owned_window_removal_path_addresses_the_cached_sb_context() {
    let app_rs = stripped_source("src/app.rs");

    // Premise 1: the lazily-cached context field still exists under this
    // name (the bug's mechanism).
    assert!(
        app_rs.contains("sb_context"),
        "premise moved: crates/openapp-platform/src/app.rs no longer \
         mentions `sb_context`. If the cached softbuffer Context was renamed \
         or re-owned, re-point this ledger-#4 witness at the new owner — the \
         display-handle Rc it stores must still be released when its source \
         window closes."
    );

    // Premise 2: at least one fn body performs the OwnedWindow removal.
    let bodies = fn_bodies(&app_rs);
    let removal_bodies: Vec<&str> = bodies
        .iter()
        .copied()
        .filter(|b| b.contains("owned_windows.remove"))
        .collect();
    assert!(
        !removal_bodies.is_empty(),
        "premise moved: no fn body in crates/openapp-platform/src/app.rs \
         contains `owned_windows.remove`. Re-point this ledger-#4 witness at \
         whatever machinery now drops the handler's OwnedWindow."
    );

    let blind: Vec<&str> = removal_bodies
        .iter()
        .copied()
        .filter(|b| !b.contains("sb_context"))
        .collect();

    let removal_site_count = removal_bodies.len();
    let first_blind_excerpt: String = blind
        .first()
        .map(|b| b.chars().take(360).collect())
        .unwrap_or_default();

    assert!(
        blind.is_empty(),
        "LEDGER #4 (docs/openapp-platform-deficiency.md): the cached \
         softbuffer `Context` (`self.sb_context`, built from window #1's \
         `Rc<winit::window::Window>` in `create_window_with_id`) is never \
         cleared — softbuffer's CG context stores the display handle (that \
         Rc) itself, so closing the first window of a multi-window app \
         leaves a frozen ghost NSWindow whose events (incl. close clicks) \
         are silently dropped at the `winit_to_our` miss. DESIRED CONTRACT: \
         every fn body that removes an `OwnedWindow` from `owned_windows` \
         must also address `sb_context` — drop the cache (`self.sb_context \
         = None`; the next `create_window_with_id` lazily rebuilds it from \
         a surviving window) or re-key it to a surviving window, at minimum \
         when the context-owning window is the one closing. Merely naming \
         sb_context in a log string is NOT a fix — the cache must actually \
         release the closing window's Rc; verification will reject a \
         cosmetic green. Interlock: land together with the ledger-#3 \
         close() fix, after which sb_context is the LAST Rc pinning the \
         ghost. Found {removal_site_count} OwnedWindow-removal fn body(ies); \
         this one never mentions sb_context: {first_blind_excerpt}"
    );
}
