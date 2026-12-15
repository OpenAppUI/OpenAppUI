//! ══════════════════════════════════════════════════════════════════════════
//! ⚠️  INTENTIONAL RED — EXPECTED TO FAIL until phase7.7 p7-7 GR6
//! ══════════════════════════════════════════════════════════════════════════
//!
//! GR6 — SheetView + the spreadsheet example (the manifesto). This witness pins
//! the **frozen-pane PAINT SPLIT** the Excel-class `SheetView` widget owns
//! (`docs/build/phase7.7/ENTRIES.md` §GR6 — "frozen panes … row/col headers …
//! virtualized sheet surface over GR1-GR4"): with a frozen leading COLUMN and a
//! horizontal scroll offset applied, `SheetView` paints the frozen col-0 cells
//! at their PINNED x-extent (unchanged by the scroll) while the scrolling body
//! cells are translated by the offset. `SheetView` owns the paint split; GR2
//! owns the geometry (`GridWindow::compute_with_frozen -> FrozenLayout`, whose
//! `frozen_col` quadrant already zeroes the pinned horizontal-axis offset — the
//! engine does no painting). This is the consumer half of frozen panes: GR2
//! proves the geometry diverges; GR6 proves the widget PAINTS that divergence.
//!
//! This is the band-aid-immune SheetView companion to GR2's engine-side frozen
//! witness (it does NOT duplicate it):
//!   • `../openapp-grid/tests/spec_red_gr2_frozen_panes.rs` (p7-7-12) — pins the
//!     ENGINE surface (`Frozen`, `FrozenLayout`'s four `VisibleGrid` quadrants +
//!     band `Rect`s, `compute_with_frozen`) and the geometry divergence (frozen
//!     band `cell_rect` offset-zeroed vs body scroll-shifted). It asserts NO
//!     painting — "geometry + state only".
//! GR2 proves the RECT diverges; THIS file proves `SheetView` CONSUMES the
//! `frozen_col` quadrant to paint col-0 pinned while the `body` quadrant is
//! painted scroll-translated — the paint split GR2 deliberately does not own.
//!
//! ── DEFERRED-AUTHORING (why this planning-time witness is SOURCE-PRESENCE) ────
//! The band-aid-immune BEHAVIORAL observable this card must satisfy is stated in
//! full below and is asserted for real — via a `MockPainter`/real-rect capture
//! of the painted cell rectangles — in the EXECUTION-PHASE GREEN test. It CANNOT
//! be authored as compiling code at planning time: `SheetView`, `GridModel`,
//! and GR2's `Frozen`/`FrozenLayout`/`compute_with_frozen` do not exist yet
//! (GR1 lands `GridModel`/`CellAddr`; GR2 lands the engine window tier + the
//! frozen split; GR6 adds the `SheetView` widget that PAINTS it). A behavioral
//! witness naming those absent symbols would be a COMPILE error — a NON-right-
//! reason RED, forbidden now (a compile error never runs to assert a downstream
//! observable). Per the crate's greenfield idiom (memory: feedback_ap15_red_
//! witness_idiom; siblings `behav_gr3_editing_cell_pinned_in_window.rs`,
//! `../openapp-grid/tests/spec_red_gr2_frozen_panes.rs`), this file references NO
//! crate symbols (only `std::fs` + `env!("CARGO_MANIFEST_DIR")`), so it ALWAYS
//! COMPILES; each `#[test]` reads the `openapp-widgets` source off disk and
//! FAILS at a genuine runtime `assert!` because the `SheetView` frozen-pane
//! paint split the behavioral observable depends on is absent.
//!
//! This witness lives in `openapp-widgets` (the widget tier that owns the paint
//! split + the `Renderable::paint`/`MockPainter` rect observable) and reads THIS
//! crate's own `src/` via `env!("CARGO_MANIFEST_DIR")`. It links against no
//! grid/sheet symbol — it only reads `.rs` files off disk — so it compiles today.
//!
//! ── The BEHAVIORAL acceptance the greening card MUST satisfy (binding) ───────
//! Pinned here as prose so p7-7 GR6 cannot green on a signature-only stub. The
//! execution-phase GREEN test asserts a REAL captured painted `Rect.x` — never a
//! return value, trace, or NextWake proxy:
//!
//!   Build a `SheetView` over a `GridModel` with a frozen leading column
//!   (`Frozen { rows: 0, cols: 1 }`) and enough columns to scroll. Lay it out in
//!   a viewport, then apply a HORIZONTAL scroll offset (`offset.x = 200.0`) so
//!   the body columns shift left. Paint into a `MockPainter` (or capture the real
//!   painted cell rects). Let `frozen_x0` = the captured painted x of the frozen
//!   col-0 cell in row R, and `body_x` = the captured painted x of a body-column
//!   cell (e.g. col 5) in the same row R. ASSERT, observed via the REAL captured
//!   paint rects (not getters):
//!     • `frozen_x0 == unscrolled_x0`
//!         — the frozen col-0 cell is painted at its PINNED x-extent: the same x
//!           it had at `offset.x == 0`. The scroll offset does NOT move it,
//!           because `SheetView` paints the frozen-col band from the `frozen_col`
//!           quadrant (whose horizontal offset GR2 zeroed), AND
//!     • `frozen_x0 != body_x`
//!         — the body cell IS translated by the scroll: its painted x reflects
//!           `-offset.x`, so it does NOT coincide with the pinned frozen column.
//!   A band-aid that paints EVERY column from a single scrolled window (col-0
//!   included) moves the frozen cell by `-offset.x` (`frozen_x0 == unscrolled_x0
//!   - 200.0 != unscrolled_x0`, and `frozen_x0 == body_x`'s pinned-vs-scrolled
//!   relationship collapses) and CANNOT pass it. The `frozen_col`-vs-`body`
//!   paint split is the ONLY green.
//!
//! ── The mechanism this pins (the spec'd SheetView paint-split surface) ───────
//! In the widget tier (`openapp-widgets`, GR6), `SheetView`:
//!   • is a NEW single-arena-leaf widget (`src/sheet_view.rs` or a `sheet_view/`
//!     module) — like `TableView`, `Widget::children` pushes nothing; header
//!     rows/cols + every visible cell are transient paint output inside
//!     `Renderable::paint` (zero arena nodes per cell).
//!   • asks GR2 for the frozen split by calling `GridWindow::compute_with_frozen`
//!     to obtain a `FrozenLayout` — it does NOT re-derive geometry; the engine
//!     owns it. (A `SheetView` that paints a single `compute` window has no
//!     frozen split at all.)
//!   • PAINTS the frozen-col band from the `FrozenLayout::frozen_col` quadrant
//!     (pinned x — the offset the engine zeroed) and the scrolling body from the
//!     `FrozenLayout::body` quadrant (scroll-translated x). Referencing BOTH the
//!     `frozen_col` quadrant AND the `body` quadrant in the paint path is the
//!     load-bearing, band-aid-immune fragment: a paint that reads only `body`
//!     (or a plain single window) translates col-0 by `-offset.x` and re-REDs
//!     the behavioral `frozen_x0 == unscrolled_x0` observable.
//!
//! ── Gap (file:line) ─────────────────────────────────────────────────────────
//! GENUINE GREENFIELD. No `SheetView` widget exists anywhere under `crates/`
//! (verified at authoring time — a tree-wide grep for `struct SheetView` /
//! `sheet_view` in `crates/*/src/` is empty except a doc-comment MENTION in
//! `crates/openapp-grid/src/lib.rs:6`):
//!   • `crates/openapp-widgets/src/` has NO sheet widget: `src/sheet_view.rs`
//!     is ABSENT. `src/table_view.rs` is the read-mostly 1D ROW table
//!     (`fn compute_extents` windows rows only, paints every column — no frozen
//!     split); `src/grid.rs` is the unrelated CSS-grid LAYOUT container
//!     (Entry 14). Neither is a candidate: neither calls `compute_with_frozen`
//!     nor references a `frozen_col`/`body` quadrant.
//!   • `crates/openapp-grid/src/` is a planning-time scaffold (`lib.rs` only);
//!     GR2's `FrozenLayout`/`compute_with_frozen` — the geometry `SheetView`
//!     consumes — is itself ABSENT (pinned RED by `spec_red_gr2_frozen_panes.rs`).
//! So the paint split cannot exist yet: GR6 is strictly downstream of GR1/GR2.
//! (Re-derived 2026-07-23.)
//!
//! ── Why RED (right reason) ──────────────────────────────────────────────────
//! The `SheetView` source file is absent, so every candidate read resolves to
//! the EMPTY string and each `assert!(normalized.contains(sig))` fails at the
//! genuine downstream signature-/fragment-presence assertion ("… must be
//! present, but it is absent"), NOT a compile / setup / read-error / return-value
//! proxy.
//!
//! ── AP#18 revert-replay ─────────────────────────────────────────────────────
//! Once p7-7 GR6 greens this, reverting that wiring — deleting `SheetView`,
//! dropping the `compute_with_frozen` call so the widget paints a single scrolled
//! window, or narrowing the paint path so it reads only the `body` quadrant and
//! never the `frozen_col` quadrant — MUST re-RED the assertions here. The
//! behavioral execution test (captured `frozen_x0 == unscrolled_x0` &&
//! `frozen_x0 != body_x`) must LIKEWISE re-RED if the frozen-col band is painted
//! from the scrolled body window. The RED is caused by, and only by, the
//! absent/reverted production.
//!
//! ── DO NOT weaken ───────────────────────────────────────────────────────────
//! DO NOT delete this file, DO NOT add `#[ignore]`, DO NOT comment it out, and
//! DO NOT weaken/invert its assertions. Its RED status is the executable
//! acceptance gate for the GR6 SheetView frozen-pane paint split on the
//! `phase7.7-grid-plan` branch — green it ONLY by landing the p7-7 GR6 production
//! wiring (the merge-to-`main` gate). (See docs/build/WORKFLOW_PLANNING_GUIDE.md
//! §"RED tests are the point".)
//!
//! ── Registry ────────────────────────────────────────────────────────────────
//! docs/build/phase7.7/INDEX.md — RED-test registry, entry GR6 (p7-7 GR6).
//! ══════════════════════════════════════════════════════════════════════════

// ── source-presence harness (references NO crate symbols → always COMPILES) ──

use std::path::Path;

/// Read a source file at `relative_path` (relative to `crates/openapp-widgets`),
/// returning the EMPTY string when the file is absent — so a missing module is
/// reported by the genuine downstream signature-presence assertion, NOT by a
/// panic on a read error (a setup-error proxy, forbidden). A genuine read error
/// on a file that DOES exist still panics loudly (a real setup fault, not the RED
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

/// Read + concatenate every candidate file that exists, so the greening GR6 card
/// keeps FILE-LAYOUT freedom (single file vs `sheet_view/` submodule vs a
/// `paint.rs` split): the surface only has to be present in SOME candidate.
/// Returns the concatenation already comment-stripped + whitespace-normalized.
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
/// asserted fragments below are distinctive quadrant-access / call forms unlikely
/// to recur verbatim in block-comment prose.
fn normalize_code(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

// Candidate homes for the GR6 `SheetView` widget in `openapp-widgets`. The maker
// keeps file-layout freedom (single file, a `sheet_view/` module, or a dedicated
// `paint.rs`). `src/table_view.rs` and `src/grid.rs` are DELIBERATELY NOT listed:
// `table_view.rs` is the read-mostly 1D ROW table (no frozen split) and `grid.rs`
// is the CSS-grid LAYOUT container (Entry 14) — neither is a candidate for the
// 2D frozen-pane sheet surface.
const SHEET_VIEW_CANDIDATES: &[&str] = &[
    "src/sheet_view.rs",
    "src/sheet_view/mod.rs",
    "src/sheet_view/paint.rs",
    "src/sheet_view/widget.rs",
    "src/data_grid/sheet_view.rs",
    "src/data_grid/sheet_view/mod.rs",
    "src/data_grid/sheet_view/paint.rs",
    "src/sheet/view.rs",
    "src/sheet/mod.rs",
];

// ════════════════════════════════════════════════════════════════════════════
// SHEETVIEW #1 (precondition) — the `SheetView` widget type exists at all. On
// HEAD there is NO sheet widget anywhere under `openapp-widgets/src/` (the only
// tree-wide mention of `SheetView` is a doc comment in `openapp-grid/src/lib.rs`).
// GREENS on p7-7 GR6.
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn sheet_view_widget_type_present() {
    let norm = read_candidates_normalized(SHEET_VIEW_CANDIDATES);
    assert!(
        norm.contains("struct SheetView"),
        "GR6/p7-7 GR6: a `struct SheetView` widget must exist (in \
         `crates/openapp-widgets/src/sheet_view.rs` or the `sheet_view/` layout \
         GR6 picks) — the Excel-class virtualized sheet surface over GR1-GR4 that \
         owns the frozen-pane PAINT split. No `SheetView` is present in any \
         candidate (the sheet widget does not exist yet; the only tree-wide \
         mention is a doc comment in `openapp-grid/src/lib.rs`). Absent. Land \
         p7-7 GR6. (Comments stripped before matching — a doc mention does not \
         count; green ONLY by landing the real widget.)"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// SHEETVIEW #2 — the paint path CONSUMES GR2's frozen geometry. `SheetView` owns
// the paint split; GR2 owns the geometry: the widget must obtain the 4-quadrant
// `FrozenLayout` by calling `GridWindow::compute_with_frozen`, NOT re-derive a
// window itself. A `SheetView` that paints a single `compute` window has no
// frozen split at all — so `compute_with_frozen` + `FrozenLayout` in the paint
// path are the band-aid-immune "rides GR2" fragments. GREENS on p7-7 GR6.
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn sheet_view_consumes_frozen_layout_geometry() {
    let norm = read_candidates_normalized(SHEET_VIEW_CANDIDATES);

    assert!(
        norm.contains("compute_with_frozen"),
        "GR6/p7-7 GR6: `SheetView`'s paint path must call \
         `GridWindow::compute_with_frozen(...)` to obtain the frozen split from \
         GR2 — the widget owns the paint split, the engine owns the geometry. No \
         `compute_with_frozen` call is present in any `SheetView` candidate. \
         Absent (the widget — and GR2's engine surface it depends on — do not \
         exist yet). Land p7-7 GR6."
    );

    assert!(
        norm.contains("FrozenLayout"),
        "GR6/p7-7 GR6: `SheetView`'s paint path must consume the GR2 \
         `FrozenLayout` (the four quadrant windows) it splits the paint across. \
         No `FrozenLayout` reference is present in any `SheetView` candidate. \
         Absent. Land p7-7 GR6. (A `SheetView` that paints a single `compute` \
         window rather than a `FrozenLayout` has NO frozen split — it fails the \
         behavioral `frozen_x0 == unscrolled_x0` observable.)"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// SHEETVIEW #3 (the LOAD-BEARING, band-aid-immune core) — the paint split paints
// the frozen-col band from the `frozen_col` quadrant (PINNED x — the offset GR2
// zeroed) and the scrolling body from the `body` quadrant (scroll-translated x).
// Referencing BOTH quadrants in the paint path is the mechanism: a paint that
// reads ONLY `body` (or a single window) translates col-0 by `-offset.x`,
// compiles + looks plausible, yet re-REDs the behavioral observable (the frozen
// cell moves with the scroll → `frozen_x0 != unscrolled_x0`, `frozen_x0 ==
// body_x`). So this asserts the paint path references the `frozen_col` quadrant
// AND the `body` quadrant. GREENS on p7-7 GR6.
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn sheet_view_paints_frozen_col_pinned_and_body_scrolled() {
    let norm = read_candidates_normalized(SHEET_VIEW_CANDIDATES);

    // The frozen-col band is painted from the PINNED quadrant. Accept field
    // access (`.frozen_col`) or a destructuring binding (`frozen_col`) — both
    // normalize to the substring `frozen_col`.
    assert!(
        norm.contains("frozen_col"),
        "GR6/p7-7 GR6: `SheetView`'s paint path must paint the frozen leading \
         COLUMN band from the `FrozenLayout::frozen_col` quadrant — whose \
         horizontal-axis offset GR2 zeroed, giving col-0 cells their PINNED \
         x-extent. No `frozen_col` reference is present in any `SheetView` \
         candidate. Absent. Land p7-7 GR6."
    );

    // The scrolling body is painted from the `body` quadrant (scroll-translated).
    // BOTH `frozen_col` AND `body` must appear in the paint path: the DISTINCT
    // pinned-vs-scrolled sources are the frozen-pane split. A paint reading only
    // `body` moves col-0 by `-offset.x` and re-REDs the observable.
    assert!(
        norm.contains("body"),
        "GR6/p7-7 GR6: `SheetView`'s paint path must ALSO paint the scrolling \
         body from the `FrozenLayout::body` quadrant (scroll-translated x), \
         DISTINCT from the pinned `frozen_col` band. No `body` quadrant reference \
         is present in any `SheetView` candidate. Absent. Land p7-7 GR6. \
         (Painting EVERY column — col-0 included — from the single scrolled `body` \
         window moves the frozen cell by `-offset.x`: `frozen_x0 == \
         unscrolled_x0 - offset.x != unscrolled_x0`, collapsing the pinned-vs- \
         scrolled divergence the MockPainter rect capture asserts. The distinct \
         `frozen_col`/`body` split is the ONLY green — AP#18 revert-replay re-REDs \
         both this and the behavioral `frozen_x0 == unscrolled_x0`.)"
    );
}
