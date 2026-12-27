//! INTENTIONAL RED — Phase 7.7 GR2 grid-engine witness (GridWindow 2D windowing).
//!
//! EXPECTED TO FAIL until phase7.7 p7-7-11 (GR2 — the grid engine's 2D
//! virtualization: `AxisMetrics` prefix-sum axes + `GridWindow::compute` over
//! two axes yielding a `VisibleGrid { rows, cols }` + `cell_rect`). This file
//! is a house **AP#15 SOURCE-PRESENCE** witness: it references NO `openapp-grid`
//! symbols (only `std::fs` + `env!("CARGO_MANIFEST_DIR")`), so it ALWAYS
//! COMPILES; each `#[test]` reads this crate's source and asserts the exact
//! spec'd signature is present. Every test FAILS today because the engine tier
//! does not exist — `crates/openapp-grid/src/engine/{axis.rs,window.rs}` are
//! absent (the whole crate is a planning-time scaffold with an empty lib) — and
//! GREENS only when p7-7-11 lands the real types with these signatures.
//!
//! ── Why SOURCE-PRESENCE (not behavioral) at planning time ────────────────────
//! You cannot call a nonexistent symbol in compiling code, so the planning-time
//! observable is signature-presence (memory: feedback_ap15_red_witness_idiom).
//! The BEHAVIORAL acceptance target the greening card MUST satisfy — asserted as
//! real `Range<usize>` + `Rect` observables in the execution-phase GREEN test —
//! is pinned here as prose so the card cannot green with a signature-only stub:
//!
//!   Given a 20px-uniform grid (rows & cols default_extent = 20.0) and
//!   `viewport = openapp_geo::space::Rect::new(0.0, 0.0, 100.0, 100.0)` scrolled to
//!   `offset = Point { x: 0.0, y: 210.0 }`:
//!     GridWindow::compute(&rows, &cols, viewport, offset).rows == 10..16
//!   i.e. NOT starting at 0 (genuine vertical windowing: index_at(210)=10 …
//!   index_at(310)=15, exclusive end 16), AND `.cols` is windowed INDEPENDENTLY
//!   off the col axis + the x-offset — the exact thing TableView never does
//!   (it windows rows only and paints EVERY column). `cell_rect(row, col)` must
//!   return the un-scrolled cell rectangle from `offset_of`/`extent_of` on each
//!   axis (e.g. `cell_rect(10, 0)` origin y == 200.0, size 20×20).
//!
//! ── Gap (file:line) ─────────────────────────────────────────────────────────
//! The engine tier does not exist anywhere in the tree; it must be built new in
//! this crate's `engine` module. It GENERALIZES the two 1D/uniform pieces that
//! exist today and can only ever window ONE axis uniformly:
//!   • crates/openapp-widgets/src/virtual_list/widget.rs:341 —
//!     `let row = (content_y / self.row_height) as usize;` (fixed-height-only
//!     uniform division; variable heights are an unbuilt v0.2 per the same
//!     file's :36 scope note — no prefix-sum).
//!   • crates/openapp-widgets/src/table_view.rs:445 — `fn compute_extents` walks
//!     and rebuilds a `Vec` of ALL columns every paint (no prefix-sum, NO column
//!     virtualization). GR2 replaces the ad-hoc pair with one `AxisMetrics`
//!     prefix-sum axis (O(1) mass-scale baseline + O(overrides)) consulted twice.
//!
//! ── Why RED ─────────────────────────────────────────────────────────────────
//! `src/engine/axis.rs` and `src/engine/window.rs` are absent, so `AxisMetrics`,
//! `GridWindow::compute`, `VisibleGrid`, and `cell_rect` — with the signatures
//! asserted below — are not present in source. The reads resolve to empty
//! strings and each `assert!(...contains(sig))` fails at the genuine downstream
//! assertion (signature absent), NOT a compile/setup/proxy error.
//!
//! ── AP#18 revert-replay ─────────────────────────────────────────────────────
//! Once p7-7-11 greens this, reverting that wiring (deleting `engine/axis.rs` +
//! `engine/window.rs` or their spec'd signatures) MUST re-RED every test here.
//! The behavioral execution test (rows == 10..16) must likewise re-RED if the
//! `index_at`/2D-windowing logic is reverted to a stub.
//!
//! ── DO NOT weaken ───────────────────────────────────────────────────────────
//! DO NOT delete this file, DO NOT add `#[ignore]`, DO NOT comment it out, and
//! DO NOT weaken/invert its assertions. Its RED status is the executable
//! acceptance gate for GR2 on the phase7.7 branch — green it ONLY by landing the
//! p7-7-11 production wiring. (See docs/build/WORKFLOW_PLANNING_GUIDE.md
//! §"RED tests are the point".)
//!
//! ── Registry ────────────────────────────────────────────────────────────────
//! docs/build/phase7.7/INDEX.md — RED-test registry, entry GR2 (p7-7-11).

use std::path::Path;

/// Reads a source file relative to this crate's manifest dir
/// (`crates/openapp-grid`). Returns the EMPTY string when the file is absent —
/// so a missing engine module is reported by the genuine downstream
/// signature-presence assertion (`… must be present, but it is absent`), NOT by
/// a panic on a read error (which would be a setup-error proxy, forbidden).
fn read_crate_source_or_empty(relative_path: &str) -> String {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    if Path::new(&abs).exists() {
        std::fs::read_to_string(&abs)
            .unwrap_or_else(|e| panic!("failed to read existing crate source {abs}: {e}"))
    } else {
        String::new()
    }
}

/// Collapse ASCII whitespace runs to single spaces AND drop `//` line comments
/// first, so a signature match is (a) robust to formatting/line-wrapping and
/// (b) cannot false-green on the literal signature appearing inside a doc- or
/// line-comment (the "comment-match" critique). Block comments are not stripped;
/// the asserted signatures below are distinctive param lists unlikely to recur
/// verbatim in prose.
fn normalize_code(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

const AXIS_RS: &str = "src/engine/axis.rs";
const WINDOW_RS: &str = "src/engine/window.rs";

// ════════════════════════════════════════════════════════════════════════════
// AxisMetrics — one monotone prefix-sum axis over VARIABLE extents with a
// mandatory default-extent fast path (mass-scale pillar). Consulted once per
// axis by GridWindow. GENERALIZES the uniform `content_y / row_height` division
// (virtual_list/widget.rs:341) and TableView's un-virtualized compute_extents
// (table_view.rs:445). GREENS on p7-7-11.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn axis_metrics_type_exists() {
    let norm = normalize_code(&read_crate_source_or_empty(AXIS_RS));
    assert!(
        norm.contains("struct AxisMetrics"),
        "GR2/p7-7-11: `AxisMetrics` must be declared in {AXIS_RS} (the per-axis \
         prefix-sum extent index), but no `struct AxisMetrics` is present."
    );
}

#[test]
fn axis_metrics_new_takes_count_and_default_extent() {
    let norm = normalize_code(&read_crate_source_or_empty(AXIS_RS));
    assert!(
        norm.contains("fn new(count: usize, default_extent: f32)"),
        "GR2/p7-7-11: `AxisMetrics::new(count: usize, default_extent: f32)` must \
         exist in {AXIS_RS} — the mass-scale constructor whose default_extent \
         fast path makes a million-index axis O(1) baseline. Absent."
    );
}

#[test]
fn axis_metrics_set_extent_override() {
    let norm = normalize_code(&read_crate_source_or_empty(AXIS_RS));
    assert!(
        norm.contains("fn set_extent(&mut self, index: usize, px: f32)"),
        "GR2/p7-7-11: `AxisMetrics::set_extent(&mut self, index: usize, px: f32)` \
         must exist in {AXIS_RS} (per-index variable-extent override over the \
         default). Absent."
    );
}

#[test]
fn axis_metrics_offset_of_cumulative() {
    let norm = normalize_code(&read_crate_source_or_empty(AXIS_RS));
    assert!(
        norm.contains("fn offset_of(&self, index: usize) -> f32"),
        "GR2/p7-7-11: `AxisMetrics::offset_of(&self, index: usize) -> f32` must \
         exist in {AXIS_RS} (cumulative extent BEFORE `index`). Absent."
    );
}

#[test]
fn axis_metrics_extent_of() {
    let norm = normalize_code(&read_crate_source_or_empty(AXIS_RS));
    assert!(
        norm.contains("fn extent_of(&self, index: usize) -> f32"),
        "GR2/p7-7-11: `AxisMetrics::extent_of(&self, index: usize) -> f32` must \
         exist in {AXIS_RS} (the extent of a single index). Absent."
    );
}

#[test]
fn axis_metrics_index_at_descent() {
    let norm = normalize_code(&read_crate_source_or_empty(AXIS_RS));
    assert!(
        norm.contains("fn index_at(&self, offset_px: f32) -> usize"),
        "GR2/p7-7-11: `AxisMetrics::index_at(&self, offset_px: f32) -> usize` must \
         exist in {AXIS_RS} — the O(log n) descent that maps a pixel offset to an \
         index (the primitive GridWindow runs on EACH axis to window in 2D). \
         Absent."
    );
}

#[test]
fn axis_metrics_total_extent() {
    let norm = normalize_code(&read_crate_source_or_empty(AXIS_RS));
    assert!(
        norm.contains("fn total_extent(&self) -> f32"),
        "GR2/p7-7-11: `AxisMetrics::total_extent(&self) -> f32` must exist in \
         {AXIS_RS} (the summed content extent of the whole axis). Absent."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// VisibleGrid — the 2D window result: an INDEPENDENT row range AND col range
// (the thing TableView never produces — it never windows columns). GREENS on
// p7-7-11.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn visible_grid_type_exists() {
    let norm = normalize_code(&read_crate_source_or_empty(WINDOW_RS));
    assert!(
        norm.contains("struct VisibleGrid"),
        "GR2/p7-7-11: `VisibleGrid` must be declared in {WINDOW_RS} (the 2D \
         window result), but no `struct VisibleGrid` is present."
    );
}

#[test]
fn visible_grid_has_independent_row_and_col_ranges() {
    let norm = normalize_code(&read_crate_source_or_empty(WINDOW_RS));
    // Two INDEPENDENT axis ranges — the divergence from row-only virtualization.
    assert!(
        norm.contains("rows: Range<usize>"),
        "GR2/p7-7-11: `VisibleGrid` must carry a `rows: Range<usize>` field in \
         {WINDOW_RS} (the windowed row range). Absent."
    );
    assert!(
        norm.contains("cols: Range<usize>"),
        "GR2/p7-7-11: `VisibleGrid` must carry a `cols: Range<usize>` field in \
         {WINDOW_RS} — the INDEPENDENTLY-windowed column range that proves genuine \
         2D windowing (TableView never windows columns). Absent."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// GridWindow::compute — 2D virtualization over the two AxisMetrics; and
// cell_rect from offset_of/extent_of. GREENS on p7-7-11.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn grid_window_type_exists() {
    let norm = normalize_code(&read_crate_source_or_empty(WINDOW_RS));
    assert!(
        norm.contains("struct GridWindow"),
        "GR2/p7-7-11: `GridWindow` must be declared in {WINDOW_RS} (the 2D \
         windowing entry point), but no `struct GridWindow` is present."
    );
}

#[test]
fn grid_window_compute_over_two_axes() {
    let norm = normalize_code(&read_crate_source_or_empty(WINDOW_RS));
    assert!(
        norm.contains(
            TYPED_COMPUTE_SIGNATURE
        ),
        "GR2/p7-7-11: `GridWindow::compute<S>(rows: &AxisMetrics, cols: &AxisMetrics, \
         viewport: SpaceRect<S>, offset: Point) -> VisibleGrid` must exist in {WINDOW_RS} \
         — 2D windowing via `index_at` on EACH axis. Absent. (Behavioral \
         acceptance: 20px-uniform grid, viewport openapp_geo::space::Rect::new(0,0,100,100) at offset \
         Point{{0,210}} => VisibleGrid.rows == 10..16, cols windowed independently.)"
    );
}

#[test]
fn grid_window_cell_rect_from_axes() {
    let norm = normalize_code(&read_crate_source_or_empty(WINDOW_RS));
    assert!(
        norm.contains(TYPED_CELL_SIGNATURE),
        "GR2/p7-7-11: `cell_rect(&self, row: usize, col: usize) -> SpaceRect<Content>` must \
         exist in {WINDOW_RS} — the per-cell rectangle assembled from `offset_of`/\
         `extent_of` on each axis (the paint + hit + selection-fill observable). \
         Absent."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// BEHAVIORAL(phase7.7 p7-7-11) — the band-aid-immune acceptance the execution
// card ADDITIONALLY proves once `GridWindow`/`VisibleGrid` compile. These drive
// the REAL production path and assert COMPUTED `Range<usize>` + `Rect` values
// (not a signature/return-flag proxy), so a stub that merely declares the
// signatures cannot green them. AP#18 revert-replay (each arm re-REDs when its
// production line is reverted):
//   • collapsing compute's col arm to `0 .. col_count` re-REDs
//     `grid_window_cols_track_horizontal_offset`;
//   • reverting the row `index_at` consult to a uniform `content_y / row_height`
//     division re-REDs `grid_window_variable_extent_row_window`;
//   • making `cell_rect` subtract the scroll offset re-REDs
//     `grid_window_cell_rect_content_space`.
// ════════════════════════════════════════════════════════════════════════════
use openapp_grid::engine::{AxisMetrics, GridWindow};

/// The canonical oracle pinned in the witness banner: a 20px-uniform grid, a
/// 100×100 viewport scrolled to `y = 210`. Vertical windowing gives
/// `index_at(210)=10 .. index_at(310)=15`, exclusive end `16`; the col range is
/// windowed INDEPENDENTLY off `offset.x = 0` (0..6); and `cell_rect(10, 0)` is
/// the un-scrolled content-space rectangle `openapp_geo::space::Rect::new(0, 200, 20, 20)`.
#[test]
fn grid_window_computes_independent_row_and_col_ranges() {
    let rows = AxisMetrics::new(1000, 20.0);
    let cols = AxisMetrics::new(1000, 20.0);
    let viewport =
        openapp_geo::space::Rect::<openapp_geo::space::Local>::new(0.0, 0.0, 100.0, 100.0);
    let offset = openapp_geo::space::Point::new(0.0, 210.0);

    let visible = GridWindow::compute(&rows, &cols, viewport, offset);

    assert_eq!(visible.rows, 10..16); // genuine vertical windowing — NOT 0..N
    assert_eq!(visible.cols, 0..6); // independently windowed column range

    let window = GridWindow::from_axes(&rows, &cols);
    assert_eq!(
        window.cell_rect(10, 0),
        openapp_geo::space::Rect::new(0.0, 200.0, 20.0, 20.0)
    );
}

/// The load-bearing divergence from row-only virtualization: scrolling
/// `offset.x` shifts the COLUMN window off zero. A `0 .. col_count` stub (the
/// TableView shape) passes a naive row-only test but FAILS this arm.
#[test]
fn grid_window_cols_track_horizontal_offset() {
    let rows = AxisMetrics::new(1000, 20.0);
    let cols = AxisMetrics::new(1000, 20.0);
    let viewport =
        openapp_geo::space::Rect::<openapp_geo::space::Local>::new(0.0, 0.0, 100.0, 100.0);

    // Horizontal scroll: index_at(40)=2 .. index_at(140)=7, exclusive end 8.
    let visible = GridWindow::compute(
        &rows,
        &cols,
        viewport,
        openapp_geo::space::Point::new(40.0, 0.0),
    );
    assert_eq!(visible.cols, 2..8);
    assert_ne!(visible.cols.start, 0); // cols track offset.x — TableView never does

    // A purely-horizontal scroll leaves the ROW window at the top (independence).
    assert_eq!(visible.rows, 0..6);
}

/// Exclusive-end / off-by-one discipline: `offset.y` exactly on a track boundary
/// resolves to the track STARTING there (never the prior track), and the
/// half-open exclusive end is `last + 1`.
#[test]
fn grid_window_exclusive_end_on_track_boundary() {
    let rows = AxisMetrics::new(1000, 20.0);
    let cols = AxisMetrics::new(1000, 20.0);
    let viewport =
        openapp_geo::space::Rect::<openapp_geo::space::Local>::new(0.0, 0.0, 100.0, 100.0);

    // offset.y == 200.0 is exactly the track-10 boundary → first visible row 10.
    let visible = GridWindow::compute(
        &rows,
        &cols,
        viewport,
        openapp_geo::space::Point::new(0.0, 200.0),
    );
    assert_eq!(visible.rows.start, 10); // not 9
    assert_eq!(visible.rows, 10..16); // bottom 300.0 → last 15, exclusive end 16
}

/// Clamp to axis count (no out-of-bounds `Range`) and the `count == 0` axis
/// (empty range `0..0`, no panic).
#[test]
fn grid_window_clamps_to_axis_count_and_empty_axis() {
    // Viewport far larger than the whole axis → end clamps at `count`.
    let rows = AxisMetrics::new(5, 20.0); // total extent 100
    let cols = AxisMetrics::new(3, 20.0); // total extent 60
    let big =
        openapp_geo::space::Rect::<openapp_geo::space::Local>::new(0.0, 0.0, 10_000.0, 10_000.0);
    let visible = GridWindow::compute(&rows, &cols, big, openapp_geo::space::Point::new(0.0, 0.0));
    assert_eq!(visible.rows, 0..5); // clamped at count, not 0..501
    assert_eq!(visible.cols, 0..3);

    // A `count == 0` axis yields the empty range and must not panic.
    let empty_rows = AxisMetrics::new(0, 20.0);
    let empty_cols = AxisMetrics::new(0, 20.0);
    let visible = GridWindow::compute(
        &empty_rows,
        &empty_cols,
        big,
        openapp_geo::space::Point::new(0.0, 0.0),
    );
    assert_eq!(visible.rows, 0..0);
    assert_eq!(visible.cols, 0..0);
}

/// Variable-extent windowing: a tall `set_extent` override makes the prefix-sum
/// window DIVERGE from the uniform `content_y / row_height` division. Reverting
/// compute's row `index_at` consult to that uniform division re-REDs this arm.
#[test]
fn grid_window_variable_extent_row_window() {
    let mut rows = AxisMetrics::new(100, 20.0);
    rows.set_extent(2, 200.0); // row 2 now spans [40, 240)
    let cols = AxisMetrics::new(100, 20.0);
    let viewport =
        openapp_geo::space::Rect::<openapp_geo::space::Local>::new(0.0, 0.0, 100.0, 100.0);

    // offset.y=50 and bottom=150 both fall INSIDE the tall row 2 → window is 2..3.
    let visible = GridWindow::compute(
        &rows,
        &cols,
        viewport,
        openapp_geo::space::Point::new(0.0, 50.0),
    );
    assert_eq!(visible.rows, 2..3);
    // The uniform 20px division would wrongly report 50/20=2 .. 150/20=7 → 2..8.
    assert_ne!(visible.rows.end, 8);
}

/// `cell_rect` returns UN-scrolled content-space geometry: `cell_rect(10, 0)`
/// origin y is `offset_of(10) == 200.0` regardless of scroll, and a
/// variable-extent axis resolves both origin and extent. A "subtract the scroll
/// offset inside cell_rect" cheat re-REDs the content-space origin assertion.
#[test]
fn grid_window_cell_rect_content_space() {
    let rows = AxisMetrics::new(1000, 20.0);
    let cols = AxisMetrics::new(1000, 20.0);
    let window = GridWindow::from_axes(&rows, &cols);

    let r = window.cell_rect(10, 0);
    assert_eq!(r.origin, openapp_geo::space::Point::new(0.0, 200.0)); // content-space, not scroll-relative
    assert_eq!(r.size.width, 20.0);
    assert_eq!(r.size.height, 20.0);

    // A wide first column shifts col 1's origin to the axis-resolved offset.
    let mut cols2 = AxisMetrics::new(1000, 20.0);
    cols2.set_extent(0, 50.0);
    let window2 = GridWindow::from_axes(&rows, &cols2);
    assert_eq!(
        window2.cell_rect(0, 1),
        openapp_geo::space::Rect::new(50.0, 0.0, 20.0, 20.0)
    );
}

const TYPED_COMPUTE_SIGNATURE: &str = "fn compute<S>(rows: &AxisMetrics, cols: &AxisMetrics, viewport: SpaceRect<S>, offset: Point) -> VisibleGrid";
const TYPED_CELL_SIGNATURE: &str =
    "fn cell_rect(&self, row: usize, col: usize) -> SpaceRect<Content>";

#[test]
fn typed_window_signatures_reject_wrong_spaces_removed_axes_and_comment_only() {
    for signature in [TYPED_COMPUTE_SIGNATURE, TYPED_CELL_SIGNATURE] {
        let sees = |source: &str| normalize_code(source).contains(signature);
        assert!(sees(&format!("pub {signature} {{}}")));
        assert!(!sees(&format!("// {signature}")));
        assert!(!sees(""));
        assert!(!sees(
            &signature
                .replace("SpaceRect<S>", "SpaceRect<Window>")
                .replace("SpaceRect<Content>", "SpaceRect<Window>")
        ));
        assert!(!sees(
            &signature
                .replace("cols: &AxisMetrics, ", "")
                .replace("col: usize", "")
        ));
    }
}
