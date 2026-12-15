//! ══════════════════════════════════════════════════════════════════════════
//! ⚠️  INTENTIONAL RED — EXPECTED TO FAIL until phase7.7 p7-7 GR3-a
//! ══════════════════════════════════════════════════════════════════════════
//!
//! GR3 — Cell-edit lifecycle + cells-host-widgets. This witness pins the
//! **`GridEditController` public surface** (the Council-#1-gateable SKELETON
//! surface pin for the edit-lifecycle tier — `docs/build/phase7.7/ENTRIES.md`
//! §GR3): the single-live-editor edit machine whose `editing_cell` Signal is the
//! ONE source of truth for "which cell hosts the live editor", plus the
//! enter/commit/cancel lifecycle entry points and the pillar-1
//! `CellContent::Widget` escape-hatch arm the widget-hosting cells mount on.
//!
//! ── What this pins (the spec'd public surface) ──────────────────────────────
//! In the grid-engine crate (`openapp-grid`, the GR2 engine tier), a
//! `GridEditController` holding `editing_cell: Signal<Option<CellAddr>>` as the
//! single source of truth, with:
//!   • `fn begin_edit(…)`   — sets `editing_cell` (tearing down the prior editor
//!                            via the arena = structural exactly-one live editor).
//!   • `fn commit_edit(…)`  — writes the GridModel THEN advances the cursor
//!                            (commit-before-navigate, the GR4/tab-enter contract).
//!   • `fn cancel_edit(…)`  — clears `editing_cell` without a model write.
//!   • `fn editing_cell(&self) -> Signal<Option<CellAddr>>` — the observable SSOT
//!                            the host widget subscribes to for mount/unmount.
//! AND, in the model tier (`openapp-model`, GR1), the pillar-1
//! `CellContent::Widget(ContentId)` arm — the any-widget escape hatch the
//! GR3 widget-hosting cells mount/unmount keyed by `CellAddr` through the arena.
//!
//! ── Why SOURCE-PRESENCE, and why this is EXPLICITLY is_red=true but NOT
//!    band-aid-immune ──────────────────────────────────────────────────────────
//! The AP#15 house idiom for a DOCUMENTED-but-ABSENT symbol is a source-presence
//! diagnostic: you cannot call a nonexistent symbol in compiling code, so a
//! behavioral witness against `GridEditController` would be a COMPILE error (a
//! non-right-reason RED), not a runtime assertion failure. This file references
//! NO crate symbols (only `std::fs` + `env!("CARGO_MANIFEST_DIR")`), so it
//! ALWAYS COMPILES, and each `#[test]` reads the sibling crates' source and
//! asserts the exact spec'd signature is present — FAILING today at a genuine
//! runtime `assert!` because the production source is absent.
//!
//! This is the Council-#1-gateable SKELETON surface pin. It is DELIBERATELY NOT
//! band-aid-immune: a signature-only stub (`fn begin_edit(&self) { todo!() }`)
//! greens it. That is by design — this witness pins the PUBLIC-SURFACE SHAPE the
//! edit lifecycle must present (the gate for GR3-a's skeleton), and the genuine
//! downstream BEHAVIOR is pinned by the PAIRED, execution-phase behavioral
//! witnesses WT3/WT4 (a stub CANNOT green those):
//!   • WT3 — single-live-editor exactly-one: `begin_edit(a)` then `begin_edit(b)`
//!     leaves `editing_cell == Some(b)` and the arena holds EXACTLY ONE mounted
//!     editor (the prior editor at `a` is structurally torn down — spy the arena
//!     child count / a live `AtomicUsize` mount counter, not a return value).
//!   • WT4 — commit-before-navigate: `commit_edit` writes the `GridModel` cell
//!     (observe the real `GridChange`/stored `CellContent`) BEFORE it advances
//!     `editing_cell` to the next address — order-observable via a recording spy,
//!     so a navigate-then-write regression re-REDs it.
//! Both WT3/WT4 are authored against the POST-GR3-a tree (they must call the real
//! symbols this witness only checks the shape of).
//!
//! ── Gap (file:line) ─────────────────────────────────────────────────────────
//! GENUINE GREENFIELD. No `GridEditController` / `begin_edit` / `commit_edit` /
//! `cancel_edit` / `editing_cell` symbol exists anywhere under `crates/`
//! (verified at authoring time — only ENTRIES.md prose):
//!   • `crates/openapp-grid/src/` contains ONLY `lib.rs` (a planning-time
//!     scaffold with an empty library); the edit-lifecycle module
//!     (`src/engine/edit.rs` or the layout the GR3-a card picks) is ABSENT.
//!   • `crates/openapp-model/src/grid.rs` — DOES NOT EXIST, so the pillar-1
//!     `CellContent::Widget(ContentId)` arm is absent (GR1 lands it; GR3-a's
//!     widget-hosting cells depend on it, so it is re-pinned here as the GR3
//!     greening precondition per ENTRIES §GR3).
//! The existing in-cell editor precedent GR3 MOUNTS (never rewrites) is the
//! TextField-tier editable-text stack — `accepts_text_input` + `FocusManager`
//! focus routing + the arena caret path — but no cell-edit CONTROLLER binds them
//! to a grid address today; that controller is what GR3-a builds.
//!
//! ── Why RED ─────────────────────────────────────────────────────────────────
//! The edit-controller source file and the model `grid.rs` are absent, so every
//! candidate read resolves to the EMPTY string and each
//! `assert!(normalized.contains(sig))` fails at the genuine downstream
//! signature-presence assertion (`… must be present, but it is absent`), NOT a
//! compile / setup / read-error / return-value proxy.
//!
//! ── AP#18 revert-replay ─────────────────────────────────────────────────────
//! Once GR3-a greens this, reverting that wiring (deleting the edit-controller
//! source / its spec'd signatures, or the GR1 `CellContent::Widget` arm) MUST
//! re-RED every assertion here — the source substrings vanish. The RED is caused
//! by, and only by, the absent production. (The paired WT3/WT4 behavioral tests
//! carry the AP#18 replay for the runtime behavior.)
//!
//! ── DO NOT weaken ───────────────────────────────────────────────────────────
//! DO NOT delete this file, DO NOT add `#[ignore]`, DO NOT comment it out, and
//! DO NOT weaken/invert its assertions. Its RED status is the executable
//! acceptance gate for the GR3 edit-controller PUBLIC SURFACE on the
//! `phase7.7-grid-plan` branch — green it ONLY by landing the GR3-a production
//! wiring (the merge-to-`main` gate). (See docs/build/WORKFLOW_PLANNING_GUIDE.md
//! §"RED tests are the point".)
//!
//! ── Registry ────────────────────────────────────────────────────────────────
//! docs/build/phase7.7/INDEX.md — RED-test registry, entry GR3 (p7-7 GR3-a).
//! ══════════════════════════════════════════════════════════════════════════

// ── source-presence harness (references NO crate symbols → always COMPILES) ──
//
// This witness lives in `openapp-widgets` (the host-widget tier that mounts the
// in-cell editor) but READS the sibling crates' source via paths relative to
// THIS crate's manifest dir (`crates/openapp-widgets`): the grid-engine crate is
// `../openapp-grid`, the model tier is `../openapp-model`. It links against
// neither — it only reads their `.rs` files off disk — so it compiles today.

use std::path::Path;

/// Read a source file at `relative_path` (relative to `crates/openapp-widgets`),
/// returning the EMPTY string when the file is absent — so a missing module is
/// reported by the genuine downstream signature-presence assertion, NOT by a
/// panic on a read error (a setup-error proxy, forbidden). A genuine read error
/// on a file that DOES exist still panics loudly (that is a real setup fault, not
/// the RED being measured).
fn read_source_or_empty(relative_path: &str) -> String {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    if Path::new(&abs).exists() {
        std::fs::read_to_string(&abs)
            .unwrap_or_else(|e| panic!("failed to read existing source {abs}: {e}"))
    } else {
        String::new()
    }
}

/// Read + concatenate every candidate file that exists, so the greening GR3-a
/// card keeps FILE-LAYOUT freedom (submodule vs single file vs re-export in
/// `lib.rs`): the surface only has to be present in SOME candidate. Returns the
/// concatenation already comment-stripped + whitespace-normalized.
fn read_candidates_normalized(candidates: &[&str]) -> String {
    let joined = candidates
        .iter()
        .map(|rel| read_source_or_empty(rel))
        .collect::<Vec<_>>()
        .join("\n");
    normalize_code(&joined)
}

/// Collapse ASCII whitespace runs to single spaces AND drop `//`-prefixed line
/// comments (which includes `///` and `//!` doc comments) FIRST, so a signature
/// match is (a) robust to formatting/line-wrapping and (b) cannot false-green on
/// the literal signature appearing inside a doc- or line-comment (the
/// "comment-match" critique). Block comments (`/* … */`) are not stripped; the
/// asserted signatures below are distinctive `fn`/param forms unlikely to recur
/// verbatim in block-comment prose.
fn normalize_code(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

// Candidate homes for the GR3 edit-controller surface in the grid-engine crate.
// GR2 already homes the engine tier under `src/engine/…`; the edit lifecycle is
// its sibling. The card may also re-export from `lib.rs` — all covered.
const EDIT_CONTROLLER_CANDIDATES: &[&str] = &[
    "../openapp-grid/src/engine/edit.rs",
    "../openapp-grid/src/engine/edit_controller.rs",
    "../openapp-grid/src/engine/controller.rs",
    "../openapp-grid/src/engine/mod.rs",
    "../openapp-grid/src/edit.rs",
    "../openapp-grid/src/edit_controller.rs",
    "../openapp-grid/src/lib.rs",
];

// Candidate homes for the GR1 model tier carrying `CellContent`.
const MODEL_GRID_CANDIDATES: &[&str] = &[
    "../openapp-model/src/grid.rs",
    "../openapp-model/src/grid/mod.rs",
    "../openapp-model/src/grid/content.rs",
    "../openapp-model/src/grid/model.rs",
];

// ════════════════════════════════════════════════════════════════════════════
// GridEditController — the single-live-editor edit machine. Its PUBLIC SURFACE
// is the GR3-a skeleton gate. GREENS on p7-7 GR3-a.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn grid_edit_controller_type_exists() {
    let norm = read_candidates_normalized(EDIT_CONTROLLER_CANDIDATES);
    assert!(
        norm.contains("struct GridEditController"),
        "GR3/GR3-a: `GridEditController` must be declared in the grid-engine crate \
         (`crates/openapp-grid/src/engine/edit.rs` or the layout GR3-a picks) — the \
         single-live-editor edit machine whose `editing_cell` Signal is the ONE \
         source of truth for which cell hosts the live editor. No \
         `struct GridEditController` is present."
    );
}

#[test]
fn grid_edit_controller_begin_edit() {
    let norm = read_candidates_normalized(EDIT_CONTROLLER_CANDIDATES);
    assert!(
        norm.contains("fn begin_edit("),
        "GR3/GR3-a: `GridEditController::begin_edit(…)` must be present in the \
         grid-engine crate — it SETS `editing_cell` (tearing down the prior editor \
         via the arena = structural exactly-one live editor). Absent. (Behavioral \
         acceptance pinned by WT3: begin_edit(a) then begin_edit(b) leaves EXACTLY \
         ONE mounted editor and editing_cell == Some(b).)"
    );
}

#[test]
fn grid_edit_controller_commit_edit() {
    let norm = read_candidates_normalized(EDIT_CONTROLLER_CANDIDATES);
    assert!(
        norm.contains("fn commit_edit("),
        "GR3/GR3-a: `GridEditController::commit_edit(…)` must be present in the \
         grid-engine crate — it writes the GridModel THEN advances the cursor \
         (commit-before-navigate, the GR4/tab-enter contract). Absent. (Behavioral \
         acceptance pinned by WT4: the model write is observable BEFORE the \
         editing_cell advance.)"
    );
}

#[test]
fn grid_edit_controller_cancel_edit() {
    let norm = read_candidates_normalized(EDIT_CONTROLLER_CANDIDATES);
    assert!(
        norm.contains("fn cancel_edit("),
        "GR3/GR3-a: `GridEditController::cancel_edit(…)` must be present in the \
         grid-engine crate — it clears `editing_cell` WITHOUT a model write \
         (Esc-cancel discards the in-flight edit). Absent."
    );
}

#[test]
fn grid_edit_controller_editing_cell_signal_ssot() {
    let norm = read_candidates_normalized(EDIT_CONTROLLER_CANDIDATES);
    // The load-bearing shape: the SSOT accessor returns the reactive
    // `ReadSignal<Option<CellAddr>>` the host widget subscribes to for mount/unmount
    // — NOT a bare `Option<CellAddr>` snapshot (that would break reactivity).
    assert!(
        norm.contains("fn editing_cell(&self) -> ReadSignal<Option<CellAddr>>"),
        "GR3/GR3-a: `fn editing_cell(&self) -> ReadSignal<Option<CellAddr>>` must be \
         present in the grid-engine crate — the reactive single-source-of-truth \
         the host widget subscribes to so the in-cell editor mounts/unmounts as \
         `editing_cell` changes. A bare `Option<CellAddr>` snapshot accessor does \
         NOT satisfy this (it severs reactivity). Absent."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// CellContent::Widget — pillar-1 any-widget escape hatch (GR1). GR3-a's
// widget-hosting cells mount/unmount on this arm, so it is the GR3 greening
// precondition (ENTRIES §GR3). GREENS when GR1's `src/grid.rs` lands the arm.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn cell_content_enum_present() {
    let norm = read_candidates_normalized(MODEL_GRID_CANDIDATES);
    assert!(
        norm.contains("enum CellContent"),
        "GR3/GR3-a precondition (GR1): `enum CellContent` must be present in the \
         model tier (`crates/openapp-model/src/grid.rs`) — the pillar-1 cell \
         content abstraction the edit lifecycle mounts editors over. Absent \
         (src/grid.rs does not exist)."
    );
}

#[test]
fn cell_content_widget_variant_present() {
    let norm = read_candidates_normalized(MODEL_GRID_CANDIDATES);
    assert!(
        norm.contains("Widget(ContentId)"),
        "GR3/GR3-a precondition (GR1): the `CellContent::Widget(ContentId)` arm — \
         the any-widget escape hatch — must be present in the model tier. GR3-a's \
         widget-hosting cells mount/unmount keyed by CellAddr on this arm through \
         the arena; without it the cells-host-widgets pillar has no representation. \
         Absent."
    );
}
