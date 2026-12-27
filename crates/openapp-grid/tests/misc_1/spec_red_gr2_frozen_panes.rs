//! ════════════════════════════════════════════════════════════════════════
//! LANDED (p7-7-12) — acceptance witness for the Phase 7.7 (Grid Substrate)
//! grid-engine FROZEN PANES surface (GR2).
//! ════════════════════════════════════════════════════════════════════════
//!
//! **GREEN as of phase7.7 p7-7-12 (GR2 — frozen panes: the 4-quadrant frozen
//! split with pinned-axis offset zeroing).** This file began life on the phase
//! branch `phase7.7-grid-plan` as an INTENTIONAL-RED source-presence witness
//! and stayed RED until the execution card wired the production
//! `engine::frozen::{Frozen, FrozenLayout}` types + `GridWindow::
//! compute_with_frozen`. It is now KEPT as a regression: the three
//! source-presence tests pin the API shape, and the behavioral tests at the
//! foot of the file drive the real production path and pin the load-bearing
//! `Rect.y` divergence. The DO-NOT-`#[ignore]` doctrine still holds — DO NOT add
//! `#[ignore]`, delete this file, comment it out, or weaken/invert any
//! assertion; reverting the production wiring (removing the types or the
//! pinned-axis offset zeroing) must RE-RED this witness (AP#18).
//!
//! Registry: docs/build/phase7.7/INDEX.md (RED-test registry + card p7-7-12).
//! Source:   docs/build/phase7.7/ENTRIES.md § "GR2 — Grid engine: 2D
//!           virtualization + selection algebra + frozen panes".
//!
//! ────────────────────────────────────────────────────────────────────────
//! # What this pins
//! ────────────────────────────────────────────────────────────────────────
//!
//! GR2's frozen-panes leg splits a scrolling grid into FOUR quadrants —
//! frozen corner / frozen-row band / frozen-col band / scrolling body — so
//! leading rows/cols stay pinned while the body scrolls (Excel's frozen panes,
//! Notion's sticky header row). Its public surface (per ENTRIES.md GR2 + the
//! design brief) is:
//!
//!   - `Frozen { rows: usize, cols: usize }` — how many LEADING rows and cols
//!     are pinned (`Frozen { rows: 1, cols: 0 }` = a sticky header row).
//!   - `GridWindow::compute_with_frozen(rows: &AxisMetrics, cols: &AxisMetrics,
//!     viewport: Rect, offset: Point, frozen: Frozen) -> FrozenLayout` — the
//!     entry point that runs the window FOUR times, once per quadrant, each
//!     frozen band re-running the window restricted to the pinned index range
//!     with the PINNED-AXIS offset forced to `0`.
//!   - `FrozenLayout` — carries the FOUR quadrant windows (each a
//!     `VisibleGrid`) PLUS the pinned-band `Rect`s that place the bands on the
//!     viewport.
//!
//! This is the frozen-panes generalization the two 1D/uniform pieces that
//! exist today cannot express AT ALL (re-derived on this tree, HEAD):
//!   - `crates/openapp-widgets/src/virtual_list/widget.rs:341` —
//!     `let row = (content_y / self.row_height) as usize;` — a single uniform
//!     division over ONE axis; no notion of a pinned leading band.
//!   - `crates/openapp-widgets/src/table_view.rs:445-460` — `fn compute_extents`
//!     windows rows only and paints every column; no frozen split.
//! `compute_with_frozen` is the shared primitive both a doc-table sticky-header
//! and a sheet frozen-pane fold into.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # Why a SOURCE-PRESENCE witness (not behavioral) at planning time
//! ────────────────────────────────────────────────────────────────────────
//!
//! `Frozen` / `FrozenLayout` / `compute_with_frozen` are ABSENT-but-specified
//! API: the `openapp-grid` crate is a planning-time SCAFFOLD (empty lib; no
//! `engine` module — see `crates/openapp-grid/src/lib.rs`). A behavioral RED
//! that CONSTRUCTS a `Frozen`, calls `GridWindow::compute_with_frozen(...)` and
//! asserts a `cell_rect` cannot COMPILE — naming the absent types is a compile
//! error, and a COMPILE error is the WRONG-reason RED (it never runs to assert
//! a downstream observable). Per the house AP#15 source-presence idiom
//! (`docs/build/WORKFLOW_PLANNING_GUIDE.md` "RED tests are the point";
//! precedent `crates/openapp-grid/tests/spec_red_gr2_axis_metrics_prefix_sum.rs`
//! + `crates/openapp-async/tests/misc_2/spec_red_p5_2_spawn_cancel_handle_api.rs`),
//! this witness instead reads the `openapp-grid` SOURCE at runtime via
//! `std::fs`, STRIPS comments first (so a doc-comment / `//` / `/* */` MENTION
//! of the spec cannot false-GREEN it), normalizes whitespace (so rustfmt
//! line-wrapping cannot break the match), and asserts the FULL spec'd surface
//! is present. It references NO `openapp-grid` symbol (only `std::fs` +
//! `env!`), so it COMPILES and RUNS today, and FAILS today at the genuine
//! presence assertion because the frozen-panes surface is genuinely absent —
//! NOT a compile error, NOT a missing-file panic (an absent `src/` tree yields
//! an empty corpus so the assertion fails with a clear message, never an
//! `unwrap` panic).
//!
//! ── The BEHAVIORAL target the EXECUTION card additionally proves ──
//! Once the types can compile, GR2's companion behavioral witness drives the
//! REAL production path and asserts a COMPUTED `Rect` (a real geometry
//! observable, band-aid-immune — not a return-flag proxy): the pinned-axis
//! offset zeroing is the load-bearing behavior.
//!
//!   // 20px-uniform grid; freeze the single leading row (a sticky header).
//!   let rows = AxisMetrics::new(1000, 20.0);
//!   let cols = AxisMetrics::new(50, 80.0);
//!   let viewport = Rect::new(0.0, 0.0, 400.0, 300.0);
//!   let offset = Point { x: 0.0, y: 210.0 };   // scrolled DOWN 210px
//!   let layout = GridWindow::compute_with_frozen(
//!       &rows, &cols, viewport, offset, Frozen { rows: 1, cols: 0 });
//!
//!   // The frozen row-0 cell keeps y == 0 — the pinned (vertical) axis offset
//!   // is forced to 0 in the frozen-row band, so the header does NOT scroll.
//!   assert_eq!(layout.frozen_row.cell_rect(0, 0).origin.y, 0.0);
//!
//!   // A body-row cell IS shifted by the scroll: its window y reflects the
//!   // 210px offset (the body cell for the first VISIBLE body row sits at a
//!   // NEGATIVE-or-shifted y under the pinned band — the point is y != 0,
//!   // i.e. the body honors the offset the frozen band ignored).
//!   assert_ne!(layout.body.cell_rect(11, 0).origin.y,
//!              layout.frozen_row.cell_rect(0, 0).origin.y);
//!
//! The DIVERGENCE — frozen band y == 0 while the body y is scroll-shifted — is
//! the real `Rect.y` observable that only greens when the pinned-axis offset
//! zeroing lands. That behavioral witness CANNOT be authored here (the types
//! do not compile yet); THIS file pins ONLY the public API-surface shape the
//! behavioral test needs to exist before it can be written.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # The gap (ground-truth RE-DERIVED on this tree against HEAD)
//! ────────────────────────────────────────────────────────────────────────
//!
//! Target home (absent today): `crates/openapp-grid/src/engine/frozen.rs`
//! (`Frozen` + `FrozenLayout`) and `crates/openapp-grid/src/engine/window.rs`
//! (`GridWindow::compute_with_frozen`). The `openapp-grid` crate exists ONLY as
//! a scaffold: `src/lib.rs` is a doc-only stub with no `engine` module, and
//! `src/engine/` does not exist. A recursive scan of `openapp-grid/src/` for
//! `struct Frozen` / `struct FrozenLayout` / `fn compute_with_frozen` returns
//! nothing. (Re-derived 2026-07-23.)
//!
//! ────────────────────────────────────────────────────────────────────────
//! # How it GREENS + AP#18 revert-replay (the band-aid-immune part)
//! ────────────────────────────────────────────────────────────────────────
//!
//! When p7-7-12 lands `Frozen`, `FrozenLayout` (the four `VisibleGrid`
//! quadrant windows + the pinned-band `Rect`s), and `compute_with_frozen` with
//! its spec'd signature, these assertions flip GREEN. Reverting that production
//! code — removing the types or narrowing any spec'd signature/field — must
//! RE-RED this witness. That is the falsifiable acceptance gate: the assertions
//! track the genuine API-presence in source, not a return-value / trace /
//! `NextWake` proxy. Comment-stripping ensures a doc-comment mention of the
//! future API alone cannot green it.
//!
//! ────────────────────────────────────────────────────────────────────────
//! # DO NOT delete this file. DO NOT add `#[ignore]`. DO NOT weaken/invert the
//! assertions. Its RED status is INTENTIONAL and is the entire mechanism — it
//! is NOT a CI failure to be "fixed" by editing the test. Green it ONLY by
//! landing the real production wiring p7-7-12 specifies.
//! ════════════════════════════════════════════════════════════════════════

use std::path::Path;

/// Recursively collect the `.rs` source of the `openapp-grid` crate (relative
/// to this crate's manifest dir), so the frozen-panes surface is seen whether
/// the maker homes `Frozen`/`FrozenLayout` in `src/engine/frozen.rs` (the
/// spec'd path) or an adjacent `src/engine/{mod,window}.rs`. An ABSENT `src/`
/// tree yields an EMPTY string (NOT a panic) so the presence assertions fail at
/// the assertion with a clear message rather than an `unwrap` panic —
/// right-reason RED discipline: fail at the downstream assertion, never at
/// setup.
fn collect_grid_src(dir: &Path, out: &mut String) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect_grid_src(&path, out);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                if let Ok(contents) = std::fs::read_to_string(&path) {
                    out.push_str(&contents);
                    out.push('\n');
                }
            }
        }
    }
}

/// Strip `//` line comments and `/* … */` block comments from Rust source so a
/// doc-comment / comment MENTION of the frozen-panes surface cannot false-GREEN
/// the presence assertions. Simple two-state scanner — sufficient for signature
/// matching (the spec'd signatures contain no string literals to over-strip).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse all ASCII whitespace runs to a single space so signature matching
/// is robust to rustfmt line-wrapping / multi-line generic bounds in source.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comment-stripped + whitespace-normalized view of the whole `openapp-grid`
/// `src/` tree.
fn grid_src_norm() -> String {
    let src_dir = format!("{}/src", env!("CARGO_MANIFEST_DIR"));
    let mut combined = String::new();
    collect_grid_src(Path::new(&src_dir), &mut combined);
    normalize_ws(&strip_comments(&combined))
}

/// The normalized signature window from `needle` (an `fn <name>` head) up to
/// the method body's opening `{` — or 300 chars if no brace follows. An absent
/// `needle` yields an EMPTY window so `.contains(...)` fails at the assertion.
/// Tolerant of a `&self`/`&mut self` receiver prefix (the spec notation omits
/// the receiver) while still pinning the spec'd params + return type.
fn sig_window<'a>(norm: &'a str, needle: &str) -> &'a str {
    match norm.find(needle) {
        Some(start) => {
            let rest = &norm[start..];
            let end = rest.find('{').unwrap_or_else(|| rest.len().min(300));
            &rest[..end]
        }
        None => "",
    }
}

/// The normalized field-list body of `struct <name> { … }` — from the struct
/// head's opening `{` up to the matching `}` (a plain field struct has no
/// nested braces; `Range<usize>` etc. use angle brackets, not braces). An
/// absent struct yields an EMPTY body so the field-count assertions fail at the
/// assertion, never at setup.
fn struct_body<'a>(norm: &'a str, name: &str) -> &'a str {
    let head = format!("struct {name}");
    match norm.find(&head) {
        Some(start) => {
            let rest = &norm[start..];
            match (rest.find('{'), rest.find('}')) {
                (Some(open), Some(close)) if open < close => &rest[open + 1..close],
                _ => "",
            }
        }
        None => "",
    }
}

/// Count non-overlapping occurrences of `needle` in `hay`.
fn count(hay: &str, needle: &str) -> usize {
    if needle.is_empty() {
        return 0;
    }
    let mut n = 0;
    let mut i = 0;
    while let Some(pos) = hay[i..].find(needle) {
        n += 1;
        i += pos + needle.len();
    }
    n
}

// ════════════════════════════════════════════════════════════════════════
// SPEC-RED(phase7.7 p7-7-12): the `Frozen` descriptor — how many LEADING rows
// and cols are pinned. It MUST carry `rows: usize` and `cols: usize` (the two
// pinned-band counts; `Frozen { rows: 1, cols: 0 }` = a sticky header row). On
// HEAD `openapp-grid` is a scaffold: no `Frozen` anywhere in `src/`.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn frozen_descriptor_type_and_fields_present() {
    let norm = grid_src_norm();

    assert!(
        norm.contains("struct Frozen"),
        "phase7.7 p7-7-12 (GR2): `crates/openapp-grid/src/engine/frozen.rs` must \
         declare `struct Frozen` — the pinned leading-band descriptor (rows, \
         cols). Not found in `openapp-grid/src/`; the frozen-panes surface does \
         not exist yet. Land p7-7-12. (Comments are stripped before matching — a \
         doc mention does not count; green ONLY by landing the real type.)"
    );

    let body = struct_body(&norm, "Frozen");
    assert!(
        body.contains("rows: usize") && body.contains("cols: usize"),
        "phase7.7 p7-7-12 (GR2): `Frozen` must carry the FULL spec'd fields \
         `rows: usize` and `cols: usize` (the count of LEADING pinned rows and \
         cols — `Frozen {{ rows: 1, cols: 0 }}` freezes a single header row). \
         Got Frozen struct body: `{body}`. Land the spec'd descriptor. (Green \
         ONLY by landing the real fields — AP#18 revert-replay re-REDs it.)"
    );
}

// ════════════════════════════════════════════════════════════════════════
// SPEC-RED(phase7.7 p7-7-12): the `FrozenLayout` result — the FOUR quadrant
// windows (frozen corner / frozen-row band / frozen-col band / scrolling body,
// each a `VisibleGrid`) PLUS the pinned-band `Rect`s that place the bands on
// the viewport. The 4-VisibleGrid + band-Rect shape is the band-aid-immune
// observable: a stub carrying a single window cannot express the 4-quadrant
// split.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn frozen_layout_has_four_quadrant_windows_and_band_rects() {
    let norm = grid_src_norm();

    assert!(
        norm.contains("struct FrozenLayout"),
        "phase7.7 p7-7-12 (GR2): `FrozenLayout` must be declared (in \
         `engine/frozen.rs` or `engine/window.rs`) — the 4-quadrant frozen \
         split result. Not found in `openapp-grid/src/`. Land p7-7-12."
    );

    let body = struct_body(&norm, "FrozenLayout");

    // FOUR quadrant windows, each a `VisibleGrid` (corner / frozen-row band /
    // frozen-col band / scrolling body). Counting >= 4 is band-aid-immune: a
    // single-window stub (or a 3-quadrant approximation) cannot satisfy it.
    let windows = count(body, "VisibleGrid");
    assert!(
        windows >= 4,
        "phase7.7 p7-7-12 (GR2): `FrozenLayout` must carry the FOUR quadrant \
         windows — frozen corner, frozen-row band, frozen-col band, and \
         scrolling body — each a `VisibleGrid` (>= 4 `VisibleGrid`-typed \
         fields). Found {windows} in the FrozenLayout struct body: `{body}`. The \
         4-quadrant split is the whole point of frozen panes; a single window is \
         a stub. Land p7-7-12."
    );

    // The pinned-band `Rect`s that place the frozen bands on the viewport — at
    // least two (the row band + the col band). This is the geometry the
    // consumer paints the sticky bands into.
    let band_rects = count(body, "Rect");
    assert!(
        band_rects >= 2,
        "phase7.7 p7-7-12 (GR2): `FrozenLayout` must carry the pinned-band \
         `Rect`s (>= 2: the frozen-row band rect + the frozen-col band rect) \
         that place the sticky bands on the viewport. Found {band_rects} `Rect` \
         field(s) in the FrozenLayout struct body: `{body}`. Land p7-7-12."
    );
}

// ════════════════════════════════════════════════════════════════════════
// SPEC-RED(phase7.7 p7-7-12): the entry point — `GridWindow::compute_with_frozen`
// with its FULL spec'd signature (two `&AxisMetrics` axes, a `viewport: Rect`,
// a scroll `offset: Point`, and the `frozen: Frozen` descriptor) returning a
// `FrozenLayout`. The `frozen: Frozen` param + `-> FrozenLayout` return are the
// band-aid-immune shape: a `compute` that drops the frozen descriptor cannot
// produce the pinned-axis offset zeroing the behavioral witness proves.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn compute_with_frozen_signature_present() {
    let norm = grid_src_norm();

    let win = sig_window(&norm, "fn compute_with_frozen");
    assert!(
        typed_frozen_signature(win),
        "phase7.7 p7-7-12 (GR2): `GridWindow::compute_with_frozen<S>(rows: \
         &AxisMetrics, cols: &AxisMetrics, viewport: SpaceRect<S>, offset: Point, \
         frozen: Frozen) -> FrozenLayout` must exist (in `engine/window.rs`) — \
         the 4-quadrant split that re-runs the window per band with the \
         PINNED-AXIS offset forced to 0 (a frozen row keeps `cell_rect(..).\
         origin.y == 0` while the body y is scroll-shifted). Got \
         fn-compute_with_frozen window: `{win}`. Land p7-7-12. (Comments \
         stripped before matching; green ONLY by landing the real signature — \
         AP#18 revert-replay re-REDs it.)"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// LANDED (phase7.7 p7-7-12) — the BEHAVIORAL upgrade (house D11): the three
// source-presence tests above proved the API SHAPE is present; the tests below
// drive the REAL production path and pin the load-bearing OBSERVABLE — the
// computed `Rect.y` divergence from the pinned-axis offset zeroing. These are
// KEPT as regressions (NOT `#[ignore]`d, NOT weakened): the pinned-axis offset
// zeroing is the whole frozen-panes mechanism, and the AP#18 revert-replay arm
// (revert the `y = 0.0` zeroing in `compute_with_frozen`'s `frozen_row_offset`
// → the header scrolls with the body → `frozen-y == 0` re-REDs) proves these
// assertions track the genuine geometry, not a return-value/trace proxy.
// ════════════════════════════════════════════════════════════════════════════
use openapp_geo::{Point, Rect};
use openapp_grid::engine::{AxisMetrics, Frozen, GridWindow};

/// The banner oracle (lines 83–101): a 20px-uniform row grid with an 80px col
/// grid, a 400×300 viewport scrolled DOWN 210px, a single frozen leading row.
/// The frozen row-0 cell keeps viewport `y == 0` (the pinned VERTICAL axis is
/// forced to `0` in the frozen-row band) while a body cell's viewport `y`
/// reflects the 210px scroll. Frozen-y `== 0` while body-y `!= 0` is the
/// divergence that ONLY appears when the pinned-axis offset zeroing lands.
#[test]
fn frozen_row_pins_while_body_scrolls() {
    let rows = AxisMetrics::new(1000, 20.0);
    let cols = AxisMetrics::new(50, 80.0);
    let viewport = Rect::new(0.0, 0.0, 400.0, 300.0);
    let offset = Point::new(0.0, 210.0); // scrolled DOWN 210px

    let layout = GridWindow::compute_with_frozen(&rows, &cols, viewport, offset, Frozen::new(1, 0));

    // Pinned: the frozen row-0 cell ignores the scroll — its viewport y stays 0.
    assert_eq!(
        layout.frozen_row_cell_rect(&rows, &cols, 0, 0).origin.y,
        0.0,
        "frozen row-0 cell must keep viewport y == 0 — the pinned vertical axis \
         offset is forced to 0 in the frozen-row band"
    );

    // The body cell honors the scroll: its viewport y != the pinned band's y.
    assert_ne!(
        layout.body_cell_rect(&rows, &cols, 11, 0).origin.y,
        layout.frozen_row_cell_rect(&rows, &cols, 0, 0).origin.y,
        "a body cell must be scroll-shifted — its viewport y must diverge from \
         the pinned frozen-row band (offset.y = 210 is honored in the body)"
    );

    // The frozen-row band paints as a top strip pinned at viewport y == 0, its
    // height the summed pinned-row extent (one 20px row).
    assert_eq!(layout.frozen_row_band.origin.y, 0.0);
    assert_eq!(layout.frozen_row_band.size.height, 20.0);

    // The four quadrant windows tile the index space: the frozen row band pins
    // the leading row (0..1) while the body starts PAST it (10.. off y = 210).
    assert_eq!(layout.frozen_row.rows, 0..1);
    assert_eq!(layout.corner.rows, 0..1);
    assert!(
        layout.body.rows.start >= 1,
        "body rows start past the pinned prefix"
    );
}

/// A frozen leading COLUMN pins the horizontal axis symmetrically: the
/// frozen-col band's pinned cell keeps viewport `x == 0` under horizontal
/// scroll, while a body cell's viewport `x` is shifted by `offset.x`.
#[test]
fn frozen_col_pins_while_body_scrolls_horizontally() {
    let rows = AxisMetrics::new(1000, 20.0);
    let cols = AxisMetrics::new(50, 80.0);
    let viewport = Rect::new(0.0, 0.0, 400.0, 300.0);
    let offset = Point::new(240.0, 0.0); // scrolled RIGHT 240px

    let layout = GridWindow::compute_with_frozen(&rows, &cols, viewport, offset, Frozen::new(0, 1));

    // Pinned: the frozen col-0 cell ignores the horizontal scroll (x stays 0).
    assert_eq!(
        layout.frozen_col_cell_rect(&rows, &cols, 0, 0).origin.x,
        0.0
    );
    // A body cell IS shifted horizontally by offset.x.
    assert_ne!(
        layout.body_cell_rect(&rows, &cols, 0, 5).origin.x,
        layout.frozen_col_cell_rect(&rows, &cols, 0, 0).origin.x
    );
    assert_eq!(layout.frozen_col.cols, 0..1);
    assert!(
        layout.body.cols.start >= 1,
        "body cols start past the pinned prefix"
    );
}

/// The frozen CORNER cell (pinned rows ∩ pinned cols) is fixed on BOTH axes: its
/// viewport rect ignores the scroll entirely, because `corner_offset` is `(0, 0)`
/// (both pinned axes zeroed). This is the completeness sibling of the frozen-row /
/// frozen-col / body `*_cell_rect` arms above — the corner is the only quadrant
/// whose cell rect is scroll-INVARIANT on both axes at once.
#[test]
fn frozen_corner_pins_both_axes() {
    let rows = AxisMetrics::new(1000, 20.0);
    let cols = AxisMetrics::new(50, 80.0);
    let viewport = Rect::new(0.0, 0.0, 400.0, 300.0);
    let offset = Point::new(240.0, 210.0); // scrolled RIGHT + DOWN

    let layout = GridWindow::compute_with_frozen(&rows, &cols, viewport, offset, Frozen::new(1, 1));

    // The corner cell sits at the un-scrolled top-left: origin (0, 0), one
    // 80×20 cell — unaffected by BOTH the horizontal and vertical scroll.
    let corner = layout.corner_cell_rect(&rows, &cols, 0, 0);
    assert_eq!(
        corner.origin.x, 0.0,
        "corner cell must pin its horizontal axis"
    );
    assert_eq!(
        corner.origin.y, 0.0,
        "corner cell must pin its vertical axis"
    );
    assert_eq!(corner.size.width, 80.0);
    assert_eq!(corner.size.height, 20.0);

    // It is the top-left quadrant of the four windows (leading row ∩ leading col).
    assert_eq!(layout.corner.rows, 0..1);
    assert_eq!(layout.corner.cols, 0..1);

    // Both scrolling bands diverge from the pinned corner (proving the corner is
    // NOT merely coincidentally at the origin because the scroll was zero).
    assert_ne!(
        layout.body_cell_rect(&rows, &cols, 11, 6).origin.x,
        corner.origin.x,
        "a body cell is scroll-shifted horizontally away from the pinned corner"
    );
    assert_ne!(
        layout.body_cell_rect(&rows, &cols, 11, 6).origin.y,
        corner.origin.y,
        "a body cell is scroll-shifted vertically away from the pinned corner"
    );
}

/// A NON-`(0, 0)` frozen corner cell addresses the RIGHT axis per coordinate:
/// `corner_cell_rect(row, col)` must feed `row` to the row (vertical) axis and
/// `col` to the column (horizontal) axis. The `(0, 0)`-only sibling above cannot
/// see this — at the origin both axes read `0`, so a row/col-transposition mutant
/// in `corner_cell_rect` (`cell_rect(col, row)`) survives it. This arm picks a
/// corner cell whose row ≠ col across DIFFERENT per-axis sizes (rows 20px tall,
/// cols 80px wide), so a transposition lands the cell at the wrong origin.
#[test]
fn frozen_corner_non_origin_cell_is_not_row_col_transposed() {
    let rows = AxisMetrics::new(1000, 20.0);
    let cols = AxisMetrics::new(50, 80.0);
    let viewport = Rect::new(0.0, 0.0, 400.0, 300.0);
    let offset = Point::new(240.0, 210.0); // scrolled RIGHT + DOWN

    // Two pinned rows AND two pinned cols → the frozen corner is the 2×2
    // top-left block, so cell (row = 1, col = 0) is INSIDE the corner window.
    let layout = GridWindow::compute_with_frozen(&rows, &cols, viewport, offset, Frozen::new(2, 2));
    assert_eq!(layout.corner.rows, 0..2);
    assert_eq!(layout.corner.cols, 0..2);

    // Corner cell (second row, first col): the correct rect pins to the origin
    // horizontally (col 0 → x 0) and sits one row DOWN vertically (row 1 → y 20).
    // A `cell_rect(col, row)` transposition would instead place it at (x 80,
    // y 0) — one column RIGHT and at the top — which these asserts reject.
    let corner = layout.corner_cell_rect(&rows, &cols, 1, 0);
    assert_eq!(
        corner.origin.x, 0.0,
        "col 0 pins the horizontal axis at x=0 (a transposition would read col from `row`)"
    );
    assert_eq!(
        corner.origin.y, 20.0,
        "row 1 offsets the vertical axis to y=20 (a transposition would read row from `col`)"
    );
    assert_eq!(corner.size.width, 80.0, "one column wide");
    assert_eq!(corner.size.height, 20.0, "one row tall");
}

// ════════════════════════════════════════════════════════════════════════════
// BEHAVIORAL (Wave 2 capstone deepening of p7-7-12): far-edge WINDOW COVERAGE.
//
// The quadrant band `Rect`s and the `*_cell_rect` viewport mapping
// (`viewport = content − applied_offset`) together define which tracks are
// VISIBLE in each quadrant. Because a scrolled-axis band sits PAST the pinned
// prefix on the viewport, its first visible content line is
// `offset + pinned_prefix_extent` — so a quadrant window computed off the bare
// `offset` is misaligned by the pinned extent and DROPS visible tracks at the
// bottom/right edge (up to one pinned-band's worth of unpainted cells). These
// arms sweep every track through the layout's OWN `*_cell_rect` + band geometry
// and assert every visible track is in the quadrant's window — the coverage
// invariant no band-aid can fake without genuinely shifting the window start by
// the pinned prefix. AP#18: reverting the `offset + pinned` window shift in
// `compute_with_frozen` (back to the bare `offset`) re-REDs exactly these arms
// (row 25 / col 6 fall out of the windows) while the pinning arms above stay
// GREEN — proving these are independently load-bearing.
// ════════════════════════════════════════════════════════════════════════════

/// Every row visible in the BODY band (per the layout's own viewport mapping)
/// is present in `layout.body.rows` — the far (bottom) edge is not dropped.
#[test]
fn frozen_body_window_covers_visible_bottom_edge() {
    let rows = AxisMetrics::new(1000, 20.0);
    let cols = AxisMetrics::new(50, 80.0);
    let viewport = Rect::new(0.0, 0.0, 400.0, 300.0);
    let offset = Point::new(0.0, 210.0);

    let layout = GridWindow::compute_with_frozen(&rows, &cols, viewport, offset, Frozen::new(1, 0));

    // Concrete anchor: row 25 paints at viewport y == 290 (500 − 210), inside
    // the body band (y ∈ [20, 300)) — it MUST be windowed.
    assert_eq!(
        layout.body_cell_rect(&rows, &cols, 25, 0).origin.y,
        290.0,
        "precondition: row 25 is visible at the bottom edge of the body band"
    );
    assert!(
        layout.body.rows.contains(&25),
        "the body window must include row 25 — visible at viewport y == 290 \
         inside the body band. A window computed off the bare offset (not \
         offset + pinned_row_extent) drops up to one pinned-band's worth of \
         visible rows at the bottom edge (got {:?})",
        layout.body.rows
    );

    // The general coverage invariant: NO visible row is missing.
    let band = layout.body_band;
    let missing: Vec<usize> = (0..1000)
        .filter(|&r| {
            let cr = layout.body_cell_rect(&rows, &cols, r, 0);
            let visible = cr.origin.y < band.origin.y + band.size.height
                && cr.origin.y + cr.size.height > band.origin.y;
            visible && !layout.body.rows.contains(&r)
        })
        .collect();
    assert!(
        missing.is_empty(),
        "rows visible in the body band but missing from the body window: {missing:?}"
    );
}

/// Symmetric horizontal case: every col visible in the BODY band is present in
/// `layout.body.cols` — the right edge is not dropped under a frozen column.
#[test]
fn frozen_body_window_covers_visible_right_edge() {
    let rows = AxisMetrics::new(1000, 20.0);
    let cols = AxisMetrics::new(50, 80.0);
    let viewport = Rect::new(0.0, 0.0, 400.0, 300.0);
    let offset = Point::new(100.0, 0.0);

    let layout = GridWindow::compute_with_frozen(&rows, &cols, viewport, offset, Frozen::new(0, 1));

    // Concrete anchor: col 6 paints at viewport x == 380 (480 − 100), inside
    // the body band (x ∈ [80, 400)) — it MUST be windowed.
    assert_eq!(
        layout.body_cell_rect(&rows, &cols, 0, 6).origin.x,
        380.0,
        "precondition: col 6 is visible at the right edge of the body band"
    );
    assert!(
        layout.body.cols.contains(&6),
        "the body window must include col 6 — visible at viewport x == 380 \
         inside the body band (got {:?})",
        layout.body.cols
    );

    let band = layout.body_band;
    let missing: Vec<usize> = (0..50)
        .filter(|&c| {
            let cr = layout.body_cell_rect(&rows, &cols, 0, c);
            let visible = cr.origin.x < band.origin.x + band.size.width
                && cr.origin.x + cr.size.width > band.origin.x;
            visible && !layout.body.cols.contains(&c)
        })
        .collect();
    assert!(
        missing.is_empty(),
        "cols visible in the body band but missing from the body window: {missing:?}"
    );
}

/// The classic frozen CORNER (rows + cols pinned): the frozen-ROW band's col
/// axis and the frozen-COL band's row axis are scrolled axes too — their
/// windows must honor the same pinned-prefix shift as the body's.
#[test]
fn frozen_corner_bands_cover_their_scrolled_axis_far_edge() {
    let rows = AxisMetrics::new(1000, 20.0);
    let cols = AxisMetrics::new(50, 80.0);
    let viewport = Rect::new(0.0, 0.0, 400.0, 300.0);
    let offset = Point::new(100.0, 210.0);

    let layout = GridWindow::compute_with_frozen(&rows, &cols, viewport, offset, Frozen::new(1, 1));

    // Frozen-row band: pinned rows × SCROLLED cols. Sweep its col axis through
    // its own viewport mapping (translation (offset.x, 0)) + band rect.
    let band = layout.frozen_row_band;
    let missing_cols: Vec<usize> = (0..50)
        .filter(|&c| {
            let cr = layout.frozen_row_cell_rect(&rows, &cols, 0, c);
            let visible = cr.origin.x < band.origin.x + band.size.width
                && cr.origin.x + cr.size.width > band.origin.x;
            visible && !layout.frozen_row.cols.contains(&c)
        })
        .collect();
    assert!(
        missing_cols.is_empty(),
        "cols visible in the frozen-row band but missing from its window: \
         {missing_cols:?} (window {:?})",
        layout.frozen_row.cols
    );

    // Frozen-col band: SCROLLED rows × pinned cols — same sweep on the row axis.
    let band = layout.frozen_col_band;
    let missing_rows: Vec<usize> = (0..1000)
        .filter(|&r| {
            let cr = layout.frozen_col_cell_rect(&rows, &cols, r, 0);
            let visible = cr.origin.y < band.origin.y + band.size.height
                && cr.origin.y + cr.size.height > band.origin.y;
            visible && !layout.frozen_col.rows.contains(&r)
        })
        .collect();
    assert!(
        missing_rows.is_empty(),
        "rows visible in the frozen-col band but missing from its window: \
         {missing_rows:?} (window {:?})",
        layout.frozen_col.rows
    );
}

// Only viewport dimensions enter this pure split; its space stays generic.
fn typed_frozen_signature(sig: &str) -> bool {
    sig.split_whitespace().collect::<String>()
        == "fncompute_with_frozen<S>(rows:&AxisMetrics,cols:&AxisMetrics,viewport:SpaceRect<S>,offset:Point,frozen:Frozen,)->FrozenLayout"
}

#[test]
fn typed_frozen_signature_rejects_narrowing_removed_descriptor_and_comments() {
    let good = "fn compute_with_frozen<S>(rows: &AxisMetrics, cols: &AxisMetrics, viewport: SpaceRect<S>, offset: Point, frozen: Frozen,) -> FrozenLayout {}";
    let sees = |source: &str| {
        let norm = normalize_ws(&strip_comments(source));
        typed_frozen_signature(sig_window(&norm, "fn compute_with_frozen"))
    };
    assert!(sees(good));
    for bad in [
        good.replace("SpaceRect<S>", "SpaceRect<Window>"),
        good.replace("<S>", ""),
        good.replace("frozen: Frozen,", ""),
        good.replace("fn compute_with_frozen", "fn removed_compute_with_frozen"),
        format!("// {good}"),
        format!("/* {good} */"),
    ] {
        assert!(!sees(&bad), "invalid frozen signature admitted: {bad}");
    }
}
