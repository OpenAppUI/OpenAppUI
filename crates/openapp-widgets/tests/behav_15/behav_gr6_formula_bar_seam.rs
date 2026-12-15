//! ══════════════════════════════════════════════════════════════════════════
//! ⚠️  GREENED by phase7.7 p7-7-53 (GR6-e)
//!     (SheetView formula-bar seam: active-cell raw-buffer Signal + commit hook)
//! ══════════════════════════════════════════════════════════════════════════
//!
//! GR6 — SheetView + the spreadsheet example (the manifesto). This witness pins
//! the **GR6-e mechanism**: the PUBLIC formula-bar seam the `SheetView` widget
//! exposes so an app (NOT the framework) can drive the active cell from a
//! formula bar. Entry §GR6 of `docs/build/phase7.7/ENTRIES.md`: "the formula BAR
//! seam — app supplies parsing" and pillar 2 of the phase framing: "SheetView
//! exposes a PUBLIC seam: a Signal for the active cell's raw edit buffer + a
//! commit(String) hook; the app (not the framework) owns parsing — consistent
//! with pillar 2."
//!
//! The seam has exactly two halves:
//!   • a READ half — a `Signal` surfacing the ACTIVE cell's RAW edit buffer
//!     (the un-parsed source text of the cell the selection anchor sits on), so
//!     an app-side formula-bar text field can bind to it reactively; and
//!   • a WRITE half — a `commit(String)` hook that takes a new raw buffer string
//!     and WRITES IT INTO THE CELL, routing through the GR1 `GridModel`
//!     `set_cell` mutator so the change is real, damage-tracked model state (not
//!     a private field the paint path never reads).
//!
//! ── What the GREEN (post-GR6-e) behavioral body asserts (band-aid-immune) ────
//! The load-bearing observable is the REAL `GridModel` cell buffer AFTER commit —
//! never a return value, trace, or `NextWake` proxy. With a `SheetView` built
//! over a `SparseGridModel` (GR1) + the GR2 selection state:
//!
//!   1. Build a `SparseGridModel` (GR1) and set the active/anchor cell (say
//!        `(2,3)`) to a typed value cell carrying the raw text `"41"`.
//!   2. READ half — read the formula-bar seam Signal (the SheetView public
//!        accessor returning the active cell's raw edit buffer as a `Signal`)
//!        and assert it currently surfaces `"41"` — the raw buffer of the cell
//!        the anchor sits on. (A seam that returns a `Signal<Option<CellAddr>>`,
//!        or the FORMATTED display text rather than the RAW edit buffer, FAILS
//!        this — the app's formula bar must see the editable source, not the
//!        rendered value.)
//!   3. WRITE half — call the SheetView commit hook with a NEW raw buffer string
//!        `"42"` (the app has already done its own parsing; the seam takes the
//!        raw string). This is the commit(String) hook.
//!   4. Assert on the MODEL's real cell buffer (NOT a return value, NOT the
//!        seam Signal alone): `model.cell((2,3))` now carries the value/raw text
//!        `"42"` — the commit genuinely WROTE THE CELL through the GR1 `set_cell`
//!        write path. (A commit hook that only updates a private `edit_buffer`
//!        field, or only sets the seam Signal without calling `set_cell`, FAILS
//!        this per-cell model assertion — it cannot be band-aided by touching a
//!        field the model never sees.)
//!   5. Round-trip closure: the seam Signal, re-read after commit, now surfaces
//!        `"42"` BECAUSE the model cell changed and the seam is derived from the
//!        active cell's model buffer — proving the Signal is a genuine view over
//!        model state, not a write-only scratch field.
//!
//! ── Why SOURCE-PRESENCE at planning time (is_red=true, right-reason RED) ──────
//! The whole grid tier — and `SheetView` itself — is GENUINE GREENFIELD
//! (verified at authoring time @ ee67fb330):
//!   • `crates/openapp-widgets/src/sheet_view.rs` DOES NOT EXIST, and no
//!     `SheetView` symbol exists anywhere under `crates/openapp-widgets/src/`
//!     (`grep -rn 'SheetView' crates/openapp-widgets/src/` → empty).
//!   • No `formula_bar` / `active_cell_buffer` seam token exists anywhere under
//!     `crates/openapp-widgets/src/` (`grep -rn 'formula_bar\|active_cell_buffer'`
//!     → empty).
//!   • `crates/openapp-model/src/grid.rs` is absent, so `SparseGridModel` /
//!     `GridModel` / `CellAddr` / `CellContent` / `set_cell` / `cell` do not
//!     exist.
//!   • `crates/openapp-grid/src/engine/` selection + edit modules are absent, so
//!     the active-cell/anchor state the seam derives its buffer from does not
//!     exist.
//! A behavioral body calling `SheetView::formula_bar_buffer_signal` /
//! `SheetView::commit_formula_bar` / `SparseGridModel::set_cell` /
//! `model.cell(addr)` would be a COMPILE error (E0432/E0433/E0599 — a
//! NON-right-reason RED), not a runtime assertion failure. Per the house AP#15
//! idiom for a documented-but-absent tier (memory
//! `feedback_ap15_red_witness_idiom`; the paired sibling
//! `behav_gr6_tsv_roundtrip.rs`, `behav_gr6_header_resize_select.rs`,
//! `spec_red_gr3_edit_controller_surface.rs`), the planning-time witness
//! references NO crate symbols — it reads this crate's source off disk and
//! asserts the GR6-e MECHANISM markers are present — so it ALWAYS COMPILES and
//! each `#[test]` FAILS today at a genuine downstream `assert!` (the markers are
//! absent), NOT a compile / setup / read-error / return-value proxy.
//!
//! ── DEFERRED-AUTHORING (post-GR1+GR2+GR3, greened by GR6-e) ───────────────────
//! The BAND-AID-IMMUNE behavioral body specified above (read the seam Signal,
//! commit a new raw string, assert `model.cell((2,3)) == "42"` on the REAL model
//! buffer) is authored by the GR6-e execution card AGAINST THE POST-substrate
//! TREE — it must call the real `SheetView` formula-bar seam + `SparseGridModel`
//! `set_cell`/`cell` symbols this planning-time witness only checks the presence
//! of. Authoring the behavioral body now is IMPOSSIBLE without the absent symbols
//! (it would not compile). GR6-e REPLACES the source-presence bodies below with
//! the behavioral bodies, keeping this file un-`#[ignore]`'d and RED until the
//! formula-bar seam wiring lands. The exact files GR6-e needs (and this witness
//! pins the presence of): the `SheetView` widget + its formula-bar seam
//! (`formula_bar_buffer_signal` read half + `commit_formula_bar` write half) in
//! `crates/openapp-widgets/src/sheet_view.rs` (or the `sheet_view/` submodule the
//! card picks), the commit routing through the GR1 `set_cell` mutator
//! (`crates/openapp-model/src/grid.rs`), and the GR2/GR3 active-cell/anchor state
//! the read half derives the raw buffer from.
//!
//! GR6-e is strictly DOWNSTREAM of GR1 (`GridModel`/`set_cell`/`cell`), GR2
//! (selection anchor → active cell), and GR3 (the edit-buffer / commit lifecycle
//! the formula bar is the out-of-cell twin of). None of those exist today, so the
//! seam cannot exist yet — its witness is deferred-authoring against the
//! post-substrate tree.
//!
//! ── Gap (file:line — re-derived on the current tree @ ee67fb330) ─────────────
//! GENUINE GREENFIELD. No `SheetView` widget or formula-bar seam exists:
//!   • `crates/openapp-widgets/src/sheet_view.rs` — absent (verified:
//!     `ls` → No such file; `grep -rn 'SheetView' crates/openapp-widgets/src/`
//!     → empty; `grep -rn 'formula_bar\|active_cell_buffer'
//!     crates/openapp-widgets/src/` → empty).
//!   • `crates/openapp-model/src/grid.rs` — absent (the GR1 `SparseGridModel`
//!     + `set_cell(&self, addr: CellAddr, …)` mutator the commit hook writes
//!     through + the `cell(addr)` reader the seam Signal derives from).
//!   • `crates/openapp-grid/src/engine/` selection + edit modules — absent (the
//!     active-cell/anchor state the read half resolves the active cell from).
//! Re-derived comment-stripped (AP#15 idiom — a doc-comment occurrence of any
//! marker token must NOT false-green a source-presence guard).
//!
//! ── Why RED ─────────────────────────────────────────────────────────────────
//! Every candidate read resolves to the EMPTY string (the files are absent), so
//! each `assert!(normalized.contains(marker))` fails at the genuine downstream
//! marker-presence assertion (`… must be present, but it is absent`), NOT a
//! compile / setup / proxy.
//!
//! ── AP#18 revert-replay ─────────────────────────────────────────────────────
//! Once GR6-e greens this (the source-presence bodies are swapped for the
//! behavioral read-Signal + commit + `model.cell(addr)` bodies), reverting the
//! GR6-e wiring — deleting the `formula_bar_buffer_signal` read accessor, or the
//! `commit_formula_bar` write hook, or the commit's `set_cell` routing so it
//! only touches a private field — MUST re-RED it: the read half no longer
//! surfaces the active cell's raw buffer, and/or the post-commit
//! `model.cell((2,3))` is still `"41"` (no `set_cell` write reached the model).
//! The RED is caused by, and only by, the absent/reverted production.
//!
//! ── DO NOT weaken ───────────────────────────────────────────────────────────
//! DO NOT delete this file, DO NOT add `#[ignore]`, DO NOT comment it out, and
//! DO NOT weaken/invert its assertions. Its RED status is the executable
//! acceptance gate for GR6-e (SheetView formula-bar seam) on the
//! `phase7.7-grid-plan` branch — green it ONLY by landing the GR6-e production
//! wiring (the merge-to-`main` gate). See
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` §"RED tests are the point".
//!
//! ── Registry ────────────────────────────────────────────────────────────────
//! docs/build/phase7.7/INDEX.md — RED-test registry, entry GR6 (p7-7-53 / GR6-e).
//! ══════════════════════════════════════════════════════════════════════════

#![forbid(unsafe_code)]

// ── source-presence harness (references NO crate symbols → always COMPILES) ──
//
// This witness lives in `openapp-widgets` (the tier that hosts `SheetView` + its
// public formula-bar seam) and READS this crate's source via paths relative to
// the crate manifest dir (`crates/openapp-widgets`). It links against none of the
// grid / model / signal symbols — it only reads `.rs` files off disk — so it
// compiles today. The DEFERRED-AUTHORING GR6-e card REPLACES these bodies with
// the behavioral read-Signal + commit + `model.cell(addr)` bodies (which DO call
// the real symbols).

use std::path::Path;

/// Read a source file at `relative_path` (relative to `crates/openapp-widgets`),
/// returning the EMPTY string when the file is absent — so a missing module is
/// reported by the genuine downstream marker-presence assertion, NOT by a panic
/// on a read error (a setup-error proxy, forbidden). A genuine read error on a
/// file that DOES exist still panics loudly (a real setup fault, not the RED
/// being measured).
fn read_source_or_empty(relative_path: &str) -> String {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    if Path::new(&abs).exists() {
        std::fs::read_to_string(&abs)
            .unwrap_or_else(|e| panic!("failed to read existing source {abs}: {e}"))
    } else {
        String::new()
    }
}

/// Read + concatenate every candidate file that exists, so the greening GR6-e
/// card keeps FILE-LAYOUT freedom (single `sheet_view.rs` vs a `sheet_view/`
/// submodule vs a dedicated `formula_bar.rs`): the marker only has to be present
/// in SOME candidate. Returns the concatenation already comment-stripped +
/// whitespace-normalized.
fn read_candidates_normalized(candidates: &[&str]) -> String {
    let joined = candidates
        .iter()
        .map(|rel| read_source_or_empty(rel))
        .collect::<Vec<_>>()
        .join("\n");
    normalize_code(&joined)
}

/// Collapse ASCII whitespace runs to single spaces AND drop `//`-prefixed line
/// comments (which includes `///` and `//!` doc comments) FIRST, so a marker
/// match is (a) robust to formatting/line-wrapping and (b) cannot false-green on
/// the literal marker appearing inside a doc- or line-comment (the
/// "comment-match" critique). Block comments (`/* … */`) are not stripped; the
/// asserted markers below are distinctive method/type forms unlikely to recur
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

// Candidate homes for the GR6-e `SheetView` widget + its formula-bar seam in the
// widgets tier. The card may home it as a single file, a `sheet_view/` submodule,
// a dedicated `formula_bar.rs`, or a `lib.rs` re-export — all covered. (The seam
// MUST live in the widgets tier, not the GR2 engine: the engine is painting-free
// / widget-free — "geometry + state only" per ENTRIES §GR2 — while the formula
// bar is a widget-facing public surface of the `SheetView` consumer.)
const SHEET_VIEW_CANDIDATES: &[&str] = &[
    "src/sheet_view.rs",
    "src/sheet_view/mod.rs",
    "src/sheet_view/formula_bar.rs",
    "src/sheet_view/seam.rs",
    "src/sheet_view/edit.rs",
    "src/sheet/mod.rs",
    "src/sheet/formula_bar.rs",
    "src/formula_bar.rs",
    "src/lib.rs",
];

// ════════════════════════════════════════════════════════════════════════════
// GR6-e marker 1 — the `SheetView` widget exists in the widgets tier.
//
// GREEN behavioral form (post-GR6-e): the seam test constructs a real
// `SheetView` over a `SparseGridModel` + drives its formula-bar read/commit
// seam.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn sheet_view_widget_present() {
    let norm = read_candidates_normalized(SHEET_VIEW_CANDIDATES);
    assert!(
        norm.contains("struct SheetView"),
        "GR6-e: the widgets tier must declare the `SheetView` widget (the \
         Excel-class consumer over GR1 `GridModel` + GR2 selection), e.g. in \
         `crates/openapp-widgets/src/sheet_view.rs`. No `struct SheetView` exists \
         in the widgets tier today. (GREEN behavioral form: the seam test builds \
         a real `SheetView` and drives its formula-bar read/commit halves.)"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// GR6-e marker 2 — the READ half: a PUBLIC seam surfacing the ACTIVE cell's RAW
// edit buffer as a reactive READ-ONLY handle, so an app-side formula-bar field
// binds to it.
//
// Band-aid-immune tie to the observable: the accessor is named for the
// formula-bar / active-cell raw buffer AND its return is a reactive handle (the
// raw buffer is reactive, so the app's formula bar re-renders when the active
// cell changes). The card owns the exact identifier; a canonical set is accepted
// so GR6-e keeps naming freedom without letting an unrelated symbol false-green.
//
// ── V2 RE-BASELINE (signals-v2 token redesign) ──────────────────────────────
// The second arm used to assert only `norm.contains("Signal")`. That never
// discriminated much — ANY mention of the word passed, and `ReadSignal` contains
// it — so it survives the V2 migration by accident rather than by contract. It
// is TIGHTENED here, not weakened around:
//
//   * `derived()` now returns a `ReadSignal<T>` (the N2 doctrine: a derivation's
//     output is read-only by type). The read half IS a derivation, so its return
//     type is `ReadSignal<String>`.
//   * That is the load-bearing half of the seam's shape, not an incidental one:
//     a WRITABLE handle here would let a consumer `set()` the formula's own
//     output cell, so the seam and the paint path would report a value the model
//     never stored — until the next recompute silently reverted it. The two-half
//     seam exists precisely so writes go through `commit_formula_bar` →
//     `set_cell`, which is damage-tracked and visible to the recalc graph.
//
// So the arm now pins the ACCESSOR SIGNATURE (`-> ReadSignal<String>`), which is
// strictly stronger than "the file says Signal somewhere": it discriminates the
// read half's read-only narrowing AND still proves the buffer is reactive.
//
// GREEN behavioral form (post-GR6-e): with the anchor on `(2,3)` (raw text
// "41"), `sheet.formula_bar_buffer_signal()` (or the card's chosen name) is a
// `ReadSignal<String>` whose value reads `"41"` — the RAW edit buffer, not the
// formatted display text, not the `Option<CellAddr>` anchor.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn formula_bar_seam_read_half_exposes_active_cell_raw_buffer_signal() {
    let norm = read_candidates_normalized(SHEET_VIEW_CANDIDATES);

    // A named seam accessor for the active cell's raw edit buffer.
    let has_read_accessor = norm.contains("formula_bar_buffer_signal")
        || norm.contains("formula_bar_signal")
        || norm.contains("formula_bar_value")
        || norm.contains("active_cell_buffer")
        || norm.contains("active_cell_text")
        || norm.contains("active_cell_raw")
        || norm.contains("fn formula_bar");
    assert!(
        has_read_accessor,
        "GR6-e: `SheetView` must expose a PUBLIC read accessor surfacing the \
         ACTIVE cell's RAW edit buffer for the formula bar (e.g. \
         `fn formula_bar_buffer_signal(&self) -> ReadSignal<String>`). No \
         `formula_bar_buffer_signal` / `active_cell_buffer` seam accessor exists in the \
         widgets tier today (checked comment-stripped). (GREEN behavioral form: \
         with the anchor on (2,3) carrying raw text \"41\", the seam handle reads \
         \"41\" — the editable source, NOT the formatted display value.)"
    );

    // The raw buffer is surfaced REACTIVELY (so an app formula-bar TextField
    // re-binds when the active cell changes) and READ-ONLY (so no consumer can
    // scribble on the derivation's output cell behind `commit_formula_bar`'s
    // back). Both are carried by the accessor's return type.
    assert!(
        norm.contains("-> ReadSignal<String>"),
        "GR6-e: the formula-bar read half must surface the active cell's raw \
         buffer as a reactive READ-ONLY handle — \
         `fn formula_bar_buffer_signal(&self) -> ReadSignal<String>` \
         (`openapp_signals::ReadSignal`, what `derived()` returns under the N2 \
         doctrine). Reactive so an app-side formula-bar field binds to it and \
         re-renders on active-cell change; READ-ONLY so the only route back into \
         the model is the WRITE half (`commit_formula_bar` → `set_cell`), which \
         is damage-tracked and visible to the recalc graph. A writable handle \
         here would let a consumer overwrite the derivation's own output cell, \
         so the seam would report a value the model never stored. No \
         `-> ReadSignal<String>` accessor exists in the SheetView tier today. \
         (GREEN behavioral form: the accessor returns `ReadSignal<String>` \
         reading \"41\".)"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// GR6-e marker 3 — the WRITE half: a `commit(String)` hook that writes the new
// raw buffer INTO THE CELL via the GR1 `set_cell` mutator.
//
// Band-aid-immune tie to the REAL model buffer: commit must call the GR1 mutator
// `set_cell` (writing genuine cell buffer state keyed by the active `CellAddr`),
// NOT merely stash the string in a private field or the seam Signal alone. This
// is the load-bearing assertion — the app owns parsing, the seam owns WRITING
// THE MODEL.
//
// GREEN behavioral form (post-GR6-e): `sheet.commit_formula_bar("42")` makes the
// model's real cell `model.cell((2,3))` carry `"42"` — asserted on the model
// buffer, NOT a return value, NOT the seam Signal alone.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn formula_bar_seam_commit_hook_writes_gridmodel_cell() {
    let norm = read_candidates_normalized(SHEET_VIEW_CANDIDATES);

    // A named commit hook taking the new raw buffer string.
    let has_commit_hook = norm.contains("commit_formula_bar")
        || norm.contains("commit_active_cell")
        || norm.contains("commit_buffer")
        || norm.contains("commit_edit_buffer")
        || norm.contains("set_active_cell_text")
        || norm.contains("fn commit_formula");
    assert!(
        has_commit_hook,
        "GR6-e: `SheetView` must expose a PUBLIC `commit(String)` hook for the \
         formula bar (e.g. `fn commit_formula_bar(&self, raw: String)`) — the \
         write half the app calls after it has done its own parsing. No \
         `commit_formula_bar` / `commit_active_cell` seam hook exists in the \
         widgets tier today (checked comment-stripped). (GREEN behavioral form: \
         `sheet.commit_formula_bar(\"42\")` writes the active cell.)"
    );

    // The commit MUST route through the GR1 `set_cell` mutator — REAL model
    // buffer state, keyed by the active `CellAddr` — the observable the GREEN
    // body asserts on (`model.cell((2,3)) == "42"`), NOT a private field.
    assert!(
        norm.contains("set_cell"),
        "GR6-e: the formula-bar commit hook must write the new raw buffer back \
         into the `GridModel` via the GR1 `set_cell` mutator \
         (`crates/openapp-model/src/grid.rs`), keyed by the active `CellAddr` — \
         REAL cell buffer state. No `set_cell` call exists in the SheetView tier \
         today. (GREEN behavioral form: after `commit_formula_bar(\"42\")`, \
         `model.cell((2,3))` carries \"42\" — asserted on the model buffer, not a \
         return value. A commit that only updates a private `edit_buffer` field \
         or the seam Signal WITHOUT calling `set_cell` FAILS this per-cell model \
         assertion — it cannot be band-aided.)"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// GR6-e BEHAVIORAL value gate (D11 in-place upgrade, landed by p7-7-53).
//
// The source-presence `#[test]`s above pin the MECHANISM shape; the tests below
// pin the load-bearing OBSERVABLE against the REAL `SparseGridModel` cell buffer
// — never a return value, trace, or `NextWake` proxy. They call the real
// `SheetView::formula_bar_buffer_signal` / `commit_formula_bar` / `SparseGridModel`
// `set_cell`/`cell` symbols the post-GR1+GR2+p7-7-50 tree now provides. Per the
// house rule the source-presence assertions above are NOT weakened or deleted —
// the behavioral gate is ADDED in-place alongside them, so BOTH the shape gates
// and the value gate are GREEN.
//
// `SheetView::new` mints a `ScrollController` `Signal`, and `formula_bar_buffer_signal`
// mints a `derived` `Signal` — both bind the single-threaded signals runtime
// (ARCH §4.3 thread affinity). Each test body runs inside `common::on_main` so
// it executes on the one singleton worker thread, matching the sibling GR6
// behavioral witnesses (`behav_gr6_sheet_view_virtualization.rs`,
// `behav_gr6_tsv_roundtrip.rs`).
// ════════════════════════════════════════════════════════════════════════════

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_grid::engine::Selection2D;
use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
use openapp_widgets::SheetView;

/// The text value stored at `addr`, or `None` when the cell is not an occupied
/// `CellContent::Value(CellValue::Text(_))`. The band-aid-immune model-buffer
/// readback (NOT a commit return value).
fn cell_text(model: &SparseGridModel<CellContent>, row: u32, col: u32) -> Option<String> {
    match model.cell(CellAddr::new(row, col)) {
        Some(CellContent::Value(CellValue::Text(s))) => Some(s),
        _ => None,
    }
}

/// Build a `SheetView` whose model carries raw text `"41"` at `(2,3)` and whose
/// selection anchor/active sits on `(2,3)`. The per-column formatter WRAPS the
/// value (`v` → `<v>`) so a read half that returned the FORMATTED display render
/// instead of the RAW edit buffer would surface `"<41>"`, not `"41"` — pinning
/// the raw-vs-formatted distinction.
fn view_anchor_on_2_3_raw_41() -> SheetView {
    let model = SparseGridModel::new();
    model.set_cell(
        CellAddr::new(2, 3),
        CellContent::Value(CellValue::Text("41".to_string())),
    );
    let view = SheetView::new(model).column_formatter(|v| format!("<{v}>"));
    let mut sel = Selection2D::default();
    sel.click(CellAddr { row: 2, col: 3 });
    view.set_selection_for_test(sel);
    view
}

// READ half: with the anchor on (2,3) carrying raw "41", the seam `Signal`
// surfaces the RAW editable source "41" — NOT the formatted display "<41>", NOT
// the `Option<CellAddr>` anchor.
#[test]
fn behavioral_read_half_surfaces_active_cell_raw_buffer() {
    on_main(|| {
        let view = view_anchor_on_2_3_raw_41();
        let buffer = view.formula_bar_buffer_signal();
        assert_eq!(
            buffer.peek(),
            "41",
            "the formula-bar seam Signal surfaces the ACTIVE cell's RAW edit \
             buffer (\"41\"), not the formatted display render (\"<41>\") or the \
             anchor address"
        );
    });
}

// WRITE half: `commit_formula_bar("42")` writes the active cell through the GR1
// `set_cell` mutator — asserted on the REAL model buffer `model.cell((2,3))`,
// never a return value. A commit that only stashes a private field FAILS.
#[test]
fn behavioral_commit_hook_writes_gridmodel_cell_through_set_cell() {
    on_main(|| {
        let view = view_anchor_on_2_3_raw_41();
        // Precondition: the model genuinely carries the pre-commit "41".
        assert_eq!(cell_text(view.model(), 2, 3).as_deref(), Some("41"));

        view.commit_formula_bar("42".to_string());

        assert_eq!(
            cell_text(view.model(), 2, 3).as_deref(),
            Some("42"),
            "commit_formula_bar(\"42\") must WRITE the active cell through GR1 \
             set_cell — model.cell((2,3)) now carries \"42\" (the load-bearing, \
             band-aid-immune observable)"
        );
    });
}

// ROUND-TRIP closure: the seam Signal, re-read AFTER commit, surfaces the new
// "42" BECAUSE it is derived from the active cell's model buffer — proving the
// Signal is a genuine VIEW over model state, not a write-only scratch field.
#[test]
fn behavioral_seam_roundtrip_signal_reflects_committed_model_state() {
    on_main(|| {
        let view = view_anchor_on_2_3_raw_41();

        // READ (pre-commit) → "41".
        assert_eq!(view.formula_bar_buffer_signal().peek(), "41");

        // WRITE → the model cell changes.
        view.commit_formula_bar("42".to_string());
        assert_eq!(cell_text(view.model(), 2, 3).as_deref(), Some("42"));

        // RE-READ → the seam Signal now surfaces "42" (the model change flows
        // back through the same derivation).
        assert_eq!(
            view.formula_bar_buffer_signal().peek(),
            "42",
            "the seam Signal re-read after commit reflects the committed model \
             state — a derived VIEW over model.cell(active), not a scratch field"
        );
    });
}

// SYMMETRY: the read half and the write half resolve the SAME active cell from
// the GR2 selection anchor. Moving the anchor to a DIFFERENT cell makes both
// halves address that cell — so a commit writes where the read reads, and a
// hard-coded address (instead of `selection.active()`) would detach them.
#[test]
fn behavioral_seam_tracks_the_selection_active_cell() {
    on_main(|| {
        let model = SparseGridModel::new();
        model.set_cell(
            CellAddr::new(5, 7),
            CellContent::Value(CellValue::Text("seven".to_string())),
        );
        let view = SheetView::new(model);

        // Anchor on (5,7): the read half reads THAT cell's buffer.
        let mut sel = Selection2D::default();
        sel.click(CellAddr { row: 5, col: 7 });
        view.set_selection_for_test(sel);
        assert_eq!(view.formula_bar_buffer_signal().peek(), "seven");

        // Commit writes (5,7) — the SAME cell the read half resolved.
        view.commit_formula_bar("new".to_string());
        assert_eq!(cell_text(view.model(), 5, 7).as_deref(), Some("new"));
        // The originally-empty (0,0) was NOT touched (the commit is not
        // hard-coded to a fixed address).
        assert_eq!(cell_text(view.model(), 0, 0), None);
    });
}

// EDGE: with the anchor on an ABSENT (sparse-hole) cell, the read half surfaces
// the EMPTY string (an empty edit buffer), not a panic.
#[test]
fn behavioral_read_half_of_empty_cell_is_empty_string() {
    on_main(|| {
        let view = SheetView::new(SparseGridModel::new());
        // Default selection anchor is (0,0), which is unoccupied.
        assert_eq!(
            view.formula_bar_buffer_signal().peek(),
            "",
            "an absent/empty active cell surfaces an empty edit buffer"
        );
    });
}
