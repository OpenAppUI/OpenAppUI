//! ══════════════════════════════════════════════════════════════════════════
//! ⚠️  INTENTIONAL RED — EXPECTED TO FAIL until phase7.7 p7-7 GR6-c
//! ══════════════════════════════════════════════════════════════════════════
//!
//! GR6 — SheetView + the spreadsheet example (the manifesto). This witness pins
//! the **HEADER pointer routing** the Excel-class `SheetView` widget owns
//! (`docs/build/phase7.7/ENTRIES.md` §GR6 — "row/col headers with resize +
//! select"): the header rows/cols are paint output the widget hit-tests, and a
//! pointer landing on a header routes into TWO downstream substrate writes —
//!   (1) a drag on a COLUMN-HEADER DIVIDER writes the new width into GR1's
//!       col-width RESIZE-METADATA on the `GridModel`, and
//!   (2) a click on a ROW HEADER sets GR2's `Selection2D` into WHOLE-ROW mode
//!       covering exactly that row.
//! `SheetView` owns the routing (it hit-tests the header band it paints); GR1
//! owns the persistent resize metadata; GR2 owns the selection algebra. The
//! engine does no painting and the widget does no geometry — each tier keeps its
//! job. This is the consumer half of "headers + resize + select": GR1 proves the
//! model stores col-width metadata and GR2 proves `Selection2D::select_row` is an
//! O(1) whole-axis mode; GR6-c proves the widget ROUTES header pointers into both.
//!
//! This is the band-aid-immune SheetView companion to the OTHER GR6 witnesses (it
//! does NOT duplicate them):
//!   • `behav_gr6_frozen_panes_paint.rs` (p7-7 GR6) — the frozen-pane PAINT split
//!     (`frozen_col` pinned vs `body` scrolled). Paint, not pointer routing.
//!   • `behav_gr6_tsv_roundtrip.rs` (p7-7 GR6-d) — the TSV clipboard round-trip
//!     over the `Selection2D` rect. Clipboard, not header routing.
//! Neither pins the header-divider→resize / row-header→select-row routing; that
//! is THIS file. And the GR2 selection witness
//! (`../openapp-grid/tests/spec_red_gr2_selection_algebra.rs`) pins the pure
//! `select_row` ALGEBRA; it asserts NO widget — GR6-c proves the WIDGET drives it.
//!
//! ── DEFERRED-AUTHORING (why this planning-time witness is SOURCE-PRESENCE) ────
//! The band-aid-immune BEHAVIORAL observable this card must satisfy is stated in
//! full below and is asserted for real — via a REAL `GridModel::col_width` read
//! AND a REAL `Selection2D::rects()`/`contains` read after driving the widget's
//! pointer path — in the EXECUTION-PHASE GREEN test. It CANNOT be authored as
//! compiling code at planning time: `SheetView`, GR1's `GridModel` /
//! `SparseGridModel` / `set_col_width` / `col_width`, and GR2's `Selection2D` /
//! `select_row` / `CellRect` do not exist yet (GR1 lands the model + its
//! resize-metadata surface; GR2 lands the selection algebra; GR6-c adds the
//! `SheetView` widget that ROUTES header pointers into both). A behavioral
//! witness naming those absent symbols would be a COMPILE error — a NON-right-
//! reason RED, forbidden now (a compile error never runs to assert a downstream
//! observable). Per the crate's greenfield idiom (memory: feedback_ap15_red_
//! witness_idiom; siblings `behav_gr6_frozen_panes_paint.rs`,
//! `behav_gr3_editing_cell_pinned_in_window.rs`,
//! `../openapp-grid/tests/spec_red_gr2_selection_algebra.rs`), this file
//! references NO crate symbols (only `std::fs` + `env!("CARGO_MANIFEST_DIR")`), so
//! it ALWAYS COMPILES; each `#[test]` reads the sibling crates' source off disk
//! and FAILS at a genuine runtime `assert!` because the routing + the substrate
//! writes the behavioral observable depends on are absent.
//!
//! This witness lives in `openapp-widgets` (the widget tier that owns `SheetView`
//! + the pointer-routing surface) and READS both its own `src/` (via
//! `env!("CARGO_MANIFEST_DIR")`) and the sibling GR1 model crate's source via a
//! path relative to THIS crate's manifest dir (`crates/openapp-widgets`): the
//! model crate is `../openapp-model`. It links against neither grid nor model
//! symbol — it only reads their `.rs` files off disk — so it compiles today.
//!
//! ── The BEHAVIORAL acceptance the greening card MUST satisfy (binding) ───────
//! Pinned here as prose so p7-7 GR6-c cannot green on a signature-only stub. The
//! execution-phase GREEN test asserts REAL model + selection state — never a
//! return value, trace, or NextWake proxy:
//!
//!   Build a `SheetView` over a `SparseGridModel` with, say, N columns. Read the
//!   pre-drag width of column C: `w0 = model.col_width(C)`. Route a header-divider
//!   drag of `+delta` px on column C's trailing divider through the widget's
//!   pointer path (press on the divider hot-zone, move by `delta`, release).
//!   ASSERT, observed via the REAL GR1 resize metadata (not a getter on the
//!   widget, not a return flag):
//!     • `model.col_width(C) == w0 + delta`
//!         — the drag wrote THAT column's new width into the GridModel's persistent
//!           resize metadata: the widget routed the divider pointer into
//!           `GridModel::set_col_width(C, w0 + delta)`, and no OTHER column moved
//!           (`model.col_width(C') == unchanged` for C' != C).
//!   Then route a CLICK on the row header of row R through the widget's pointer
//!   path. ASSERT, observed via the REAL GR2 `Selection2D`:
//!     • the selection is exactly WHOLE-ROW R: `sel.rects() == [CellRect{ r0:R,
//!       c0:0, r1:R, c1:last_col }]` (one whole-row rect), `sel.contains(Cell{
//!       row:R, col:last_col }) == true`, and `sel.contains(Cell{ row:R+1, col:0 })
//!       == false` — a single O(1) whole-axis rect for row R, NOT a per-column set
//!       and NOT a stray extra rect.
//!   A band-aid that swallows the divider drag (leaves `col_width(C) == w0`),
//!   resizes the WRONG column, or routes the row-header click into a single-cell
//!   `click` (`rects()` is a 1×1 rect, `contains((R, last_col)) == false`) CANNOT
//!   pass it. Header routing into `set_col_width` + `select_row` is the ONLY green.
//!
//! ── The mechanism this pins (the spec'd routing + substrate surfaces) ────────
//! Across three tiers:
//!   • WIDGET (`openapp-widgets`, GR6-c) — `SheetView`'s pointer path hit-tests
//!     the header band it paints and routes:
//!       – a divider drag into a `GridModel::set_col_width(col, new_width)` WRITE
//!         (the `set_col_width` CALL in the widget source is the load-bearing,
//!         band-aid-immune fragment: without it the drag never reaches the model
//!         and `col_width(C)` stays `w0`), and
//!       – a row-header click into `Selection2D::select_row(row)` (the `select_row`
//!         CALL is the load-bearing fragment: routing into `click` instead yields a
//!         1×1 rect, re-REDing the whole-row observable).
//!   • GR1 MODEL (`openapp-model`, GR1) — the `GridModel` carries persistent
//!     col-width RESIZE METADATA with a `set_col_width(&self, col: u32, width:
//!     f32)` write + a `col_width(&self, col: u32) -> f32` read (the real
//!     observable the behavioral test asserts). This is the ENTRIES §GR1 "resize
//!     metadata" structure surface; it is GR1-owned but GR6-c is its first
//!     executable acceptance gate (the landed GR1 witnesses pin `CellAddr` /
//!     `GridModel` / `set_cell` / structure ops but NOT col-width metadata).
//!   • GR2 ENGINE (`openapp-grid`, GR2) — `Selection2D::select_row(&mut self, row:
//!     usize)`, the O(1) whole-row mode already pinned by
//!     `spec_red_gr2_selection_algebra.rs`. Referenced here (not re-pinned) as the
//!     routing target.
//!
//! ── Gap (file:line) ─────────────────────────────────────────────────────────
//! GENUINE GREENFIELD, all three tiers absent (verified at authoring time —
//! tree-wide greps empty except doc-comment mentions):
//!   • `crates/openapp-widgets/src/` has NO sheet widget: `src/sheet_view.rs` is
//!     ABSENT; no `select_row` / `set_col_width` call exists anywhere in
//!     `openapp-widgets/src/` (`grep -rn` empty). `src/table_view.rs` is the
//!     read-mostly 1D ROW table and `src/grid.rs` is the CSS-grid LAYOUT container
//!     (Entry 14) — neither hit-tests a 2D header band nor routes into a
//!     `GridModel`/`Selection2D`; neither is a candidate.
//!   • `crates/openapp-model/src/` has NO grid model: `src/grid.rs` /
//!     `src/grid/mod.rs` / `src/grid/model.rs` are ABSENT (the GR1 tier is
//!     unlanded; `grep -rn "set_col_width\|fn col_width" crates/openapp-model/src`
//!     is empty). So the col-width resize-metadata surface does not exist yet.
//!   • `crates/openapp-grid/src/` is a planning-time scaffold (`lib.rs` only);
//!     GR2's `Selection2D`/`select_row` — the routing target — is itself ABSENT
//!     (pinned RED by `spec_red_gr2_selection_algebra.rs`).
//! So the header routing cannot exist yet: GR6-c is strictly downstream of
//! GR1/GR2. (Re-derived 2026-07-23.)
//!
//! ── Why RED (right reason) ──────────────────────────────────────────────────
//! Every candidate source file (the `SheetView` widget, the GR1 grid model) is
//! absent, so each read resolves to the EMPTY string and each
//! `assert!(normalized.contains(sig))` fails at the genuine downstream signature-
//! /fragment-presence assertion ("… must be present, but it is absent"), NOT a
//! compile / setup / read-error / return-value proxy.
//!
//! ── AP#18 revert-replay ─────────────────────────────────────────────────────
//! Once p7-7 GR6-c (+ its GR1/GR2 dependencies) green this, reverting that wiring
//! — deleting `SheetView`, dropping the `set_col_width` call so the divider drag
//! no longer reaches the model, routing the row-header click into `click` instead
//! of `select_row`, or narrowing GR1's `col_width`/`set_col_width` surface — MUST
//! re-RED the assertions here. The behavioral execution test (`col_width(C) == w0
//! + delta` && whole-row `rects()`) must LIKEWISE re-RED if the routing is
//! reverted. The RED is caused by, and only by, the absent/reverted production.
//!
//! ── DO NOT weaken ───────────────────────────────────────────────────────────
//! DO NOT delete this file, DO NOT add `#[ignore]`, DO NOT comment it out, and
//! DO NOT weaken/invert its assertions. Its RED status is the executable
//! acceptance gate for the GR6-c header pointer routing on the
//! `phase7.7-grid-plan` branch — green it ONLY by landing the p7-7 GR6-c
//! production wiring (the merge-to-`main` gate). (See
//! docs/build/WORKFLOW_PLANNING_GUIDE.md §"RED tests are the point".)
//!
//! ── Registry ────────────────────────────────────────────────────────────────
//! docs/build/phase7.7/INDEX.md — RED-test registry, entry GR6 (p7-7 GR6-c).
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

/// Read + concatenate every candidate file that exists, so the greening GR6-c
/// card keeps FILE-LAYOUT freedom (single file vs `sheet_view/` submodule vs a
/// `headers.rs` split; `grid.rs` vs `grid/model.rs`): the surface only has to be
/// present in SOME candidate. Returns the concatenation already comment-stripped
/// + whitespace-normalized.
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
/// asserted fragments below are distinctive `fn`/call forms unlikely to recur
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

// Candidate homes for the GR6-c `SheetView` widget + its header-routing surface
// in `openapp-widgets`. The maker keeps file-layout freedom (single file, a
// `sheet_view/` module, or a dedicated `headers.rs`). `src/table_view.rs` and
// `src/grid.rs` are DELIBERATELY NOT listed (the 1D row table / the CSS-grid
// layout container — neither routes header pointers into a `GridModel`/
// `Selection2D`), and `src/lib.rs` is NOT listed (a re-export root carrying
// unrelated content must not false-green a fragment match).
const SHEET_VIEW_CANDIDATES: &[&str] = &[
    "src/sheet_view.rs",
    "src/sheet_view/mod.rs",
    "src/sheet_view/headers.rs",
    "src/sheet_view/pointer.rs",
    "src/sheet_view/widget.rs",
    "src/data_grid/sheet_view.rs",
    "src/data_grid/sheet_view/mod.rs",
    "src/data_grid/sheet_view/headers.rs",
    "src/sheet/view.rs",
    "src/sheet/mod.rs",
    "src/sheet/headers.rs",
];

// Candidate homes for the GR1 `GridModel` col-width resize-metadata surface in
// the sibling `openapp-model` crate (read via `../openapp-model`, matching the
// GR1 witness `grid_structure_ops_remap_and_emit.rs` reader: `src/grid.rs` OR a
// `src/grid/` submodule).
const GR1_MODEL_CANDIDATES: &[&str] = &[
    "../openapp-model/src/grid.rs",
    "../openapp-model/src/grid/mod.rs",
    "../openapp-model/src/grid/model.rs",
    "../openapp-model/src/grid/metrics.rs",
];

// ════════════════════════════════════════════════════════════════════════════
// GR6-c #1 (precondition) — the `SheetView` widget type exists at all. On HEAD
// there is NO sheet widget anywhere under `openapp-widgets/src/` (the only
// tree-wide mention of `SheetView` is a doc comment in `openapp-grid/src/lib.rs`).
// GREENS on p7-7 GR6-c.
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn sheet_view_widget_type_present() {
    let norm = read_candidates_normalized(SHEET_VIEW_CANDIDATES);
    assert!(
        norm.contains("struct SheetView"),
        "GR6/p7-7 GR6-c: a `struct SheetView` widget must exist (in \
         `crates/openapp-widgets/src/sheet_view.rs` or the `sheet_view/` layout \
         GR6 picks) — the Excel-class virtualized sheet surface that hit-tests its \
         header band and routes header pointers into GR1 resize metadata + GR2 \
         selection. No `SheetView` is present in any candidate (the widget does \
         not exist yet; the only tree-wide mention is a doc comment in \
         `openapp-grid/src/lib.rs`). Absent. Land p7-7 GR6-c. (Comments stripped \
         before matching — a doc mention does not count; green ONLY by landing the \
         real widget.)"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// GR6-c #2 (the LOAD-BEARING resize router) — a column-header DIVIDER drag routes
// into GR1's col-width resize-metadata WRITE. The band-aid-immune fragment is the
// `set_col_width(` CALL in the `SheetView` pointer path: without it the divider
// drag never reaches the model and the behavioral `col_width(C) == w0 + delta`
// observable stays RED (`col_width(C) == w0`). A widget that paints a divider but
// swallows the drag compiles + looks plausible yet cannot green. GREENS on
// p7-7 GR6-c.
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn header_divider_drag_routes_into_col_width_resize_write() {
    let norm = read_candidates_normalized(SHEET_VIEW_CANDIDATES);
    assert!(
        norm.contains("set_col_width"),
        "GR6/p7-7 GR6-c: `SheetView`'s header pointer path must route a \
         column-header DIVIDER drag into GR1's col-width resize-metadata write — \
         it must CALL `GridModel::set_col_width(col, new_width)` (e.g. \
         `self.model.set_col_width(col, w0 + delta)`). No `set_col_width` call is \
         present in any `SheetView` candidate (the widget — and the GR1 write it \
         targets — do not exist yet). Absent. Land p7-7 GR6-c. (Behavioral \
         acceptance: after a `+delta` divider drag on column C, \
         `model.col_width(C) == w0 + delta` and no other column moves — provable \
         ONLY because the drag was routed into `set_col_width`. AP#18 revert-replay \
         re-REDs this and the behavioral read.)"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// GR6-c #3 (the GR1 col-width resize-metadata surface the router writes into) —
// the DOWNSTREAM observable the behavioral test reads. The `GridModel` must carry
// persistent col-width resize metadata: a `set_col_width(&self, col: u32, width:
// f32)` write + a `col_width(&self, col: u32) -> f32` read. This is ENTRIES §GR1
// "resize metadata"; the landed GR1 witnesses pin `CellAddr`/`GridModel`/
// `set_cell`/structure ops but NOT col-width, so GR6-c is its first executable
// gate. GREENS on p7-7 GR6-c's GR1 dependency.
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn gr1_gridmodel_carries_col_width_resize_metadata() {
    let norm = read_candidates_normalized(GR1_MODEL_CANDIDATES);

    assert!(
        norm.contains("fn set_col_width(&self, col: u32, width: f32)"),
        "GR6/p7-7 GR6-c (GR1 dependency): the `GridModel` must declare \
         `set_col_width(&self, col: u32, width: f32)` (in \
         `crates/openapp-model/src/grid.rs` or the `src/grid/` layout GR1 picks) — \
         the persistent col-width RESIZE-METADATA write the header-divider drag \
         routes into. No such write is present (the GR1 grid model — and its \
         resize metadata — do not exist yet). Absent. Land the GR1 resize-metadata \
         surface. (The `col: u32` matches `CellAddr.col`; `width: f32` is the new \
         extent. Comments stripped before matching; green ONLY by landing the real \
         signature — AP#18 revert-replay re-REDs it.)"
    );

    assert!(
        norm.contains("fn col_width(&self, col: u32) -> f32"),
        "GR6/p7-7 GR6-c (GR1 dependency): the `GridModel` must declare \
         `col_width(&self, col: u32) -> f32` — the col-width READER that is the \
         REAL band-aid-immune observable the behavioral GREEN test asserts \
         (`model.col_width(C) == w0 + delta` after the drag). No such reader is \
         present. Absent. Land the GR1 resize-metadata surface. (A write with no \
         reader cannot be observed; both are required. Green ONLY by landing the \
         real signature.)"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// GR6-c #4 (the LOAD-BEARING selection router) — a ROW-HEADER CLICK routes into
// GR2's O(1) WHOLE-ROW selection mode. The band-aid-immune fragment is the
// `select_row(` CALL in the `SheetView` pointer path: routing a row-header click
// into the ordinary single-cell `click` instead yields a 1×1 rect and re-REDs the
// whole-row observable (`rects() == [CellRect{R,0,R,last}]`, `contains((R,last))`).
// `select_row` is the exact GR2 name already pinned by
// `../openapp-grid/tests/spec_red_gr2_selection_algebra.rs` — referenced here, not
// re-pinned. GREENS on p7-7 GR6-c.
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn row_header_click_routes_into_whole_row_selection() {
    let norm = read_candidates_normalized(SHEET_VIEW_CANDIDATES);
    assert!(
        norm.contains("select_row"),
        "GR6/p7-7 GR6-c: `SheetView`'s header pointer path must route a ROW-HEADER \
         click into GR2's whole-row selection mode — it must CALL \
         `Selection2D::select_row(row)` (e.g. `self.selection.select_row(row)`), \
         NOT the single-cell `click`. No `select_row` call is present in any \
         `SheetView` candidate (the widget — and the GR2 selection algebra it \
         drives — do not exist yet). Absent. Land p7-7 GR6-c. (Behavioral \
         acceptance: after a row-header click on row R, `sel.rects()` is exactly \
         ONE whole-row `CellRect{{ r0:R, c0:0, r1:R, c1:last }}` and \
         `sel.contains(Cell{{ row:R, col:last }}) == true`. Routing into `click` \
         yields a 1×1 rect — `contains((R,last)) == false` — and re-REDs it. \
         AP#18 revert-replay re-REDs both this and the behavioral whole-row read.)"
    );
}
