//! INTENTIONAL RED — source-presence witness for the Phase 7.3 (Arena-sole-owner,
//! Tier 2) CONSTRUCTION & OWNERSHIP API (architectural_debt Entry 1, entry T2-0).
//!
//! ════════════════════════════════════════════════════════════════════════════
//! EXPECTED TO FAIL until phase7.3 greens each arm by its own card: the `Child`
//! newtype arm at p7-3-01c and the build-arena scope-entry arm at p7-3-01a (both
//! prototyped by the p7-3-00b POC), and the `FnOnce` `WidgetApp::new`
//! build-closure arm LAST at p7-3-06a — the primary-signature flip. Under the
//! Council-#1 coexistence ruling `WidgetApp::new(Box<dyn Widget>)` is KEPT as the
//! primary entry through Waves 1-5 (it opens a trivial build session internally
//! from p7-3-01c on), so the `FnOnce`-in-`new` arm below stays RED until p7-3-06a
//! flips the primary signature. THIS WITNESS IS RED ON PURPOSE AT HEAD.
//! ════════════════════════════════════════════════════════════════════════════
//!
//! ## What this pins (the DECIDED T2-0 surface — Option A, ambient build-cx)
//!
//! T2-0 (owner ruling 2026-07-09) decided Option A: a thread-local "current build
//! cx" (the window's arena) is live during construction; `text("hi")` inserts
//! itself through the `WidgetArena::insert_dyn` funnel and returns a typed child
//! id; `dialog(child)` / `badged_widget(child)` store ids, not by-value children.
//! Making severance (Entry 1) unrepresentable-by-construction requires THREE
//! load-bearing pieces of new public surface, and this witness asserts each is
//! PRESENT in the production source (the house AP#15 greenfield source-presence
//! idiom — precedent: `spec_red_window_size_api.rs`, `spec_red_p5_3_suspend_show_api.rs`):
//!
//!   1. The build-CLOSURE `WidgetApp::new` — the ambient cx must be LIVE during
//!      construction, so `new` takes a build closure. Today's by-value
//!      `pub fn new(body: Box<dyn Widget>)` (crates/openapp-widget/src/app.rs:508)
//!      becomes `pub fn new(build: impl FnOnce() -> Child) -> Self` (param name /
//!      return spelling settled by the POC; the load-bearing kernel is the
//!      `FnOnce` build closure). `new()` mints the per-window arena FIRST, then
//!      installs the build-arena scope around the closure so every leaf
//!      constructor run inside it self-inserts.
//!
//!   2. The typed `Child` NEWTYPE over `WidgetId` — the type-discipline layer on
//!      top of the ambient cx (spec'd `pub struct Child(WidgetId);`). Each leaf
//!      constructor returns a `Child`; each wrapper stores child `Child`s in
//!      place of today's by-value `content: C` (dialog.rs) / `inner: W`
//!      (badge.rs:706) fields.
//!
//!   3. The ambient build-arena SCOPE entry — the NEW 5th thread-local scope
//!      `with_build_arena_scope(&arena, ...)` (nested with the existing
//!      reactive-queue / window-size / timer / animation scopes) and/or the
//!      `detached_build(...)` escape hatch for constructing a widget outside a
//!      `WidgetApp::new` build session.
//!
//! ## The gap (ground-truth verified on this tree, branch phase7.3 — formerly
//! `debt-entry1-severance-tests`; same tree, HEAD 9c19626b5)
//!
//! - `crates/openapp-widget/src/app.rs:508` carries `pub fn new(body: Box<dyn
//!   Widget>) -> Self` — no build closure. A grep for `FnOnce` in app.rs returns
//!   NOTHING (the four existing `impl FnOnce` uses live in reactive/timer/runtime/
//!   arena_context, NOT app.rs — hence the `new`-signature-slice check below).
//! - No `struct Child(...)` / `struct Child { ... }` newtype over `WidgetId`
//!   exists anywhere in crates/openapp-widget/src/ (only an unrelated
//!   test-internal `struct ChildBundle` in reactive.rs, which this witness
//!   deliberately excludes).
//! - None of the build-cx scope-entry names (`with_build_arena_scope`,
//!   `detached_build`, `build_cx`, `current_build`, `build_arena`, `BuildCx`,
//!   `BuildSession`, `with_build`) exist in crates/openapp-widget/src/.
//!
//! ## Why a SOURCE-PRESENCE witness (not behavioral)
//!
//! These symbols are an ABSENT-but-specified API. A behavioral RED that *calls*
//! `WidgetApp::new(|| ...)` / names `Child` / `with_build_arena_scope` cannot
//! COMPILE (the symbols do not exist), so it could never run to assert a
//! downstream observable — the gap would hide behind a build error instead of a
//! clean assertion failure. Per the greenfield source-presence idiom
//! (`docs/build/WORKFLOW_PLANNING_GUIDE.md` "RED tests on `main` are the point")
//! this witness instead reads the crate SOURCE at runtime via
//! `std::fs::read_to_string` (`CARGO_MANIFEST_DIR`), STRIPS comment lines first
//! (so a doc-comment / comment mention cannot false-GREEN it), and asserts the
//! spec'd surface is present. It references no crate symbols (only `std::fs` +
//! `env!("CARGO_MANIFEST_DIR")`) so it COMPILES today, and FAILS today at the
//! genuine presence assertions because the API is genuinely absent — NOT a
//! compile error, NOT a missing-file panic (an absent file yields an empty
//! string so the assertion fails with a clear message, never an `unwrap` panic).
//!
//! The BEHAVIORAL gate for this card — a migrated widget's child reachable in the
//! live arena immediately after construction — is the sibling witness
//! `crates/openapp-widgets/tests/behav_40/behav_construction_invariant_arena_severance.rs`;
//! it is NOT this file. This file is ONLY the source-presence gate.
//!
//! ## AP#18 revert-replay note
//!
//! The `Child` newtype arm greens when p7-3-01c lands the newtype, and the
//! build-arena scope-entry arm greens when p7-3-01a lands the scope module (both
//! prototyped by the p7-3-00b POC). The `FnOnce` `WidgetApp::new` build-closure
//! arm greens LAST at p7-3-06a, when the primary-signature flip retires the
//! coexistence `new(Box<dyn Widget>)` shim (it stays RED through Waves 1-5). The
//! standing regression contract is then: any future diff that reverts the `new`
//! signature back to `Box<dyn Widget>`, deletes the `Child` newtype, or drops the
//! build-cx scope entry must RE-RED this witness. That is the falsifiable
//! acceptance gate — the assertions track the genuine API presence, not a proxy.
//! Comment-stripping ensures a doc-comment mention alone cannot green them.
//!
//! ## House rules for this file
//!
//! DO NOT delete this witness. DO NOT `#[ignore]` it. DO NOT weaken/invert the
//! assertions. Its RED status is INTENTIONAL and is the entire mechanism — it is
//! NOT a CI failure to be "fixed" by editing the test. Green it ONLY by landing
//! the real production wiring p7-3-00b/p7-3-01 specify. A rename of the
//! module/symbols must RE-ANCHOR this witness to the new shape, never delete it.
//!
//! ## Registry
//!
//! docs/build/phase7.3-arena-ownership/INDEX.md
//!
//! Per house convention this file is dependency-free (std-only) and ungated so it
//! always runs.

use std::fs;
use std::path::{Path, PathBuf};

// ─────────────────────────────────────────────────────────────────────────────
// Source readers (std-only; comment-stripped + whitespace-normalized)
// ─────────────────────────────────────────────────────────────────────────────

/// Read a file; an ABSENT file yields an EMPTY string (NOT a panic) so a
/// not-yet-created path fails the downstream presence assertion with a clear
/// message rather than an `unwrap` panic (right-reason RED discipline: fail at
/// the assertion, never at setup).
fn read_source_or_empty(abs: &Path) -> String {
    fs::read_to_string(abs).unwrap_or_default()
}

/// Drop every line whose first non-whitespace token starts a line comment
/// (`//`, `///`, `//!`). Makes the presence assertions band-aid immune: writing
/// the required signature in a COMMENT cannot green these tests. (Line-based —
/// the house `spec_red_window_size_api.rs` idiom; zero over-strip risk on code
/// lines.)
fn strip_comment_lines(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse all ASCII whitespace runs to a single space so signature matching is
/// robust to formatting / line-wrapping / multi-line `where`-clauses in source.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comment-stripped + ws-normalized view of a single file under this crate's
/// `src/` (relative path).
fn src_file_norm(rel: &str) -> String {
    let abs = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(rel);
    normalize_ws(&strip_comment_lines(&read_source_or_empty(&abs)))
}

/// Comment-stripped + ws-normalized concatenation of EVERY `.rs` under this
/// crate's `src/` (recursive). The `Child` newtype + build-arena scope-entry home
/// module is settled by the ADR/POC, so the presence checks scan the WHOLE crate
/// rather than a pre-guessed file.
fn all_src_norm() -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut stack: Vec<PathBuf> = vec![root];
    let mut buf = String::new();
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                buf.push_str(&read_source_or_empty(&path));
                buf.push('\n');
            }
        }
    }
    normalize_ws(&strip_comment_lines(&buf))
}

/// The comment-stripped, ws-normalized signature of `WidgetApp::new` — the text
/// from `pub fn new(` up to the fn body `{`. `None` if the fn is absent.
///
/// `pub fn new(` occurs EXACTLY ONCE in app.rs (verified: only `WidgetApp::new`),
/// so this slice is unambiguous. A fn signature contains no `{` before the body
/// brace (generics use `<>`, where-clauses use `:`/`,`, return types name no
/// braces), so the first `{` after `pub fn new(` opens the body.
fn widget_app_new_signature() -> Option<String> {
    let app = src_file_norm("app.rs");
    let start = app.find("pub fn new(")?;
    let rest = &app[start..];
    let end = rest.find('{')?;
    Some(rest[..end].to_string())
}

/// Does the crate declare a `Child` NEWTYPE (or record) carrying a `WidgetId`?
///
/// Scans for `struct Child` immediately followed (ignoring a single space) by a
/// tuple `(` or record `{` — i.e. a struct named EXACTLY `Child` — and requires
/// a `WidgetId` payload within a small window so an unrelated / marker `Child`
/// cannot vacuously green it. Deliberately EXCLUDES `struct ChildBundle`
/// (the char after `Child` is `B`, not `(`/`{`).
fn declares_child_widgetid_newtype(norm: &str) -> bool {
    const NEEDLE: &str = "struct Child";
    let mut from = 0;
    while let Some(rel) = norm[from..].find(NEEDLE) {
        let idx = from + rel;
        let after = norm[idx + NEEDLE.len()..].trim_start();
        let is_child_decl = after.starts_with('(') || after.starts_with('{');
        if is_child_decl {
            let window_end = (idx + NEEDLE.len() + 96).min(norm.len());
            if norm[idx..window_end].contains("WidgetId") {
                return true;
            }
        }
        from = idx + NEEDLE.len();
    }
    false
}

/// The ambient build-cx scope-entry names — the build-SESSION machinery that
/// installs the per-window arena as the live construction cx. Any ONE satisfies
/// the presence check (the POC settles the exact name); ALL are absent today.
const BUILD_CX_ENTRY_FAMILY: &[&str] = &[
    "with_build_arena_scope",
    "detached_build",
    "build_cx",
    "current_build",
    "build_arena",
    "BuildCx",
    "BuildSession",
    "with_build",
];

// ═════════════════════════════════════════════════════════════════════════════
// SPEC-RED 1 — `WidgetApp::new` is a build CLOSURE (T2-0 app-entry decision)
// ═════════════════════════════════════════════════════════════════════════════

// SPEC-RED(phase7.3 p7-3-06a): `WidgetApp::new` (app.rs:508) must become a build
// closure `pub fn new(build: impl FnOnce() -> Child) -> Self` so the arena
// build-cx is live during construction. Today it is `new(body: Box<dyn Widget>)`,
// and under the coexistence ruling that primary signature is KEPT through Waves
// 1-5 (p7-3-01c opens a build session inside it), so this arm greens LAST at
// p7-3-06a — the primary-signature flip — NOT at p7-3-01c.
#[test]
fn widget_app_new_is_a_build_closure() {
    let app = src_file_norm("app.rs");
    assert!(
        !app.is_empty(),
        "phase7.3 p7-3-01: crates/openapp-widget/src/app.rs must be readable \
         (right-reason precondition — an unreadable file, not the API gap, would \
         otherwise be the failure)."
    );

    let sig = widget_app_new_signature().unwrap_or_else(|| {
        panic!(
            "phase7.3 p7-3-01: `WidgetApp::new` must exist in \
             crates/openapp-widget/src/app.rs — `pub fn new(` was not found. \
             Registry: docs/build/phase7.3-arena-ownership/INDEX.md."
        )
    });

    // Hot reload tier 2: the closure is re-callable (`Fn`, kept by the window
    // and rerun on a rebuild request); the build-cx invariant is unchanged.
    assert!(
        sig.contains("Fn() -> Child"),
        "phase7.3 p7-3-00b/p7-3-01 (T2-0 Option A — ambient build-cx): \
         `WidgetApp::new` (crates/openapp-widget/src/app.rs:508) must become a \
         BUILD CLOSURE so the per-window arena build-cx is LIVE during widget \
         construction — spec'd shape `pub fn new(build: impl Fn() -> Child + 'static) \
         -> Self` (param name / return spelling settled by the POC; the \
         load-bearing kernel is the build closure returning `Child`). Today the signature \
         is a by-value pre-built body with no build-cx. The comment-stripped, \
         ws-normalized `new` signature is:\n    `{sig}`\n\
         Green ONLY by landing the closure `new` (a doc-comment mention does not \
         count — comment lines are stripped before matching). AP#18: reverting \
         the closure back to `Box<dyn Widget>` re-REDs this witness. Registry: \
         docs/build/phase7.3-arena-ownership/INDEX.md."
    );
}

// ═════════════════════════════════════════════════════════════════════════════
// SPEC-RED 2 — the typed `Child` newtype over `WidgetId` (T2-0 ids-not-values)
// ═════════════════════════════════════════════════════════════════════════════

// SPEC-RED(phase7.3 p7-3-00b/p7-3-01): the crate must declare a `Child` newtype
// over `WidgetId` (`pub struct Child(WidgetId);`) — the type-discipline layer a
// leaf constructor returns and a wrapper stores in place of by-value children.
#[test]
fn typed_child_id_newtype_present() {
    let norm = all_src_norm();
    assert!(
        !norm.is_empty(),
        "phase7.3 p7-3-01: crates/openapp-widget/src/ must be readable \
         (right-reason precondition)."
    );

    assert!(
        declares_child_widgetid_newtype(&norm),
        "phase7.3 p7-3-00b/p7-3-01 (T2-0 Option A): the typed child-id \
         construction path requires a `Child` NEWTYPE over `WidgetId` (the \
         type-discipline layer on top of the ambient build-cx) — spec'd shape \
         `pub struct Child(WidgetId);` (a `{{ id: WidgetId }}` record also \
         satisfies). Each leaf constructor (`text(...)`, the badge inner) inserts \
         itself via `arena.insert_dyn` and returns this `Child`; each wrapper \
         stores child `Child`s in place of today's by-value `content: C` \
         (dialog.rs) / `inner: W` (badge.rs:706) fields. No `struct Child` \
         newtype over `WidgetId` exists in the crate today (the unrelated \
         test-internal `struct ChildBundle` is deliberately excluded). Green ONLY \
         by landing the newtype (comment lines stripped, so a doc mention does \
         not count). Registry: docs/build/phase7.3-arena-ownership/INDEX.md."
    );
}

// ═════════════════════════════════════════════════════════════════════════════
// SPEC-RED 3 — the ambient build-arena SCOPE entry (T2-0 5th thread-local scope)
// ═════════════════════════════════════════════════════════════════════════════

// SPEC-RED(phase7.3 p7-3-00b/p7-3-01): the crate must expose the build-SESSION
// entry that installs the per-window arena as the live construction cx — the 5th
// thread-local scope `with_build_arena_scope(&arena, ...)` and/or a
// `detached_build(...)` escape hatch. None of the build-cx names exist today.
#[test]
fn ambient_build_arena_scope_entry_present() {
    let norm = all_src_norm();
    assert!(
        !norm.is_empty(),
        "phase7.3 p7-3-01: crates/openapp-widget/src/ must be readable \
         (right-reason precondition)."
    );

    let found = BUILD_CX_ENTRY_FAMILY.iter().any(|s| norm.contains(s));
    assert!(
        found,
        "phase7.3 p7-3-00b/p7-3-01 (T2-0 Option A — ambient build-cx): the crate \
         must expose the build-SESSION entry that installs the per-window arena \
         as the live construction cx — the NEW 5th thread-local scope \
         `with_build_arena_scope(&arena, ...)` (nested with the existing \
         reactive-queue / window-size / timer / animation scopes; \
         runtime.rs `scope_run` / `insert_dyn_scoped`) and/or the \
         `detached_build(...)` escape hatch for constructing a widget outside a \
         `WidgetApp::new` build session. None of the build-cx entry names \
         ({:?}) exist in crates/openapp-widget/src/ today. Green ONLY by landing \
         the ambient build-cx machinery (comment lines stripped). Registry: \
         docs/build/phase7.3-arena-ownership/INDEX.md.",
        BUILD_CX_ENTRY_FAMILY
    );
}
