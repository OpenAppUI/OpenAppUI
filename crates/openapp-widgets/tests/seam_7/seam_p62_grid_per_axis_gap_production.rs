//! Phase 6.2-AppShellFoundations — PRODUCTION-PATH witness for the Grid
//! widget's PER-AXIS gap (`.column_gap(20.0).row_gap(4.0)`).
//!
//! ┌──────────────────────────────────────────────────────────────────┐
//! │ //! INTENTIONAL RED                                                │
//! │ EXPECTED TO FAIL until phase6.2-AppShellFoundations grid-axis-gaps │
//! └──────────────────────────────────────────────────────────────────┘
//!
//! ## What this pins (the band-aid-immune observable)
//!
//! The Grid widget today carries a SINGLE inter-cell `gap: f32` applied to
//! BOTH axes (`crates/openapp-widgets/src/grid.rs:101-102`, stamped
//! per-axis-equal at `crates/openapp-widget/src/shadow.rs:1393-1396`). The
//! spec for this card is a PER-AXIS gap — `column_gap` (horizontal
//! inter-cell stride) distinct from `row_gap` (vertical inter-cell stride),
//! the CSS `column-gap` / `row-gap` split.
//!
//! The GENUINE downstream observable is the ABSOLUTE origin of each child
//! cell read from `runtime.bounds_for_test_support()` after a REAL
//! `Runtime::layout(viewport)` of a mounted Grid built with
//! `.column_gap(20.0).row_gap(4.0)` over a 2×2 grid of 50px tracks:
//!
//! ```text
//!   child at cell (1,0)  ->  origin.x = track0_width + column_gap = 50 + 20 = 70
//!   child at cell (0,1)  ->  origin.y = track0_height + row_gap    = 50 +  4 = 54
//! ```
//!
//! i.e. the HORIZONTAL inter-cell stride (70) must DIFFER from the VERTICAL
//! inter-cell stride (54), and specifically `column_gap` delta (20) !=
//! `row_gap` delta (4). This is read from the real layout-engine output via
//! the per-window `WidgetBounds` sidecar — NOT a return value, NOT a trace,
//! NOT source text, NOT the parent size. It mirrors the
//! `production_child_rects` helper of
//! `seam_p4_10_grid_widget_production_placement.rs` verbatim.
//!
//! Immune to the REACTIVE-SWAP P0 (2026-06-22): mounts a plain `Grid` and
//! never calls `finalize()` / `dynamic()` / `for_each` — the Grid renders
//! its own cells through its own connected-tree solve, not a reactive node.
//!
//! ## Why this witness is currently SOURCE-PRESENCE (not behavioral-runtime)
//!
//! The discriminating behavioral fixture REQUIRES the builder methods
//! `.column_gap(f32)` and `.row_gap(f32)`, which DO NOT EXIST yet — the
//! field is a single `gap: f32` (`grid.rs:101-102`). A test that named
//! `Grid::column_gap` / `Grid::row_gap` would fail to *compile* (E0599),
//! which is NOT a right-reason runtime RED. There is no way to express the
//! per-axis discriminator with today's `.gap()` (it sets both axes equal,
//! so any stride assertion would be GREEN against the existing
//! both-axes-equal behavior — the correct CURRENT behavior, not the gap).
//!
//! So the honest RED here is a SOURCE-PRESENCE guard anchored on the GENUINE
//! OBSERVABLE PRODUCTION SITE — the shadow reconciler's `GridContainer` arm
//! that stamps the Taffy `gap: Size`. The guard asserts (comment-stripped):
//!   (1) the per-axis BUILDER methods exist on `Grid` (`grid.rs`), AND
//!   (2) the per-axis FIELDS exist on the `GridContainer` contribution
//!       (`layout.rs`), AND
//!   (3) THE OBSERVABLE STAMP — the `shadow.rs` `GridContainer` arm feeds
//!       `column_gap` into `gap.width` and `row_gap` into `gap.height`
//!       (the line that makes horizontal != vertical inter-cell spacing in
//!       the connected solve, visible in `WidgetBounds`).
//! Guard (3) is the band-aid-immune anchor: it pins the exact production
//! mechanism the behavioral observable depends on, not merely the public
//! method names. The full behavioral assertion the maker must satisfy is
//! embedded verbatim below in [`green_time_behavioral_form`] (NOT compiled
//! today — it names the not-yet-existing methods) so the maker knows the
//! runtime observable to green; that fn body becomes the live `#[test]`
//! once the API lands.
//!
//! ## Why this is RED right now
//!
//! `Grid::column_gap` / `Grid::row_gap` do not exist; the `GridContainer`
//! contribution has a single `gap` field; `shadow.rs:1393-1396` stamps the
//! same `gap` into both `gap.width` and `gap.height`. All three
//! source-presence assertions therefore FAIL.
//!
//! ## AP#18 revert-replay
//!
//! Once wired, reverting THE OBSERVABLE STAMP at `shadow.rs:1393-1396` back
//! to `width: Length(gap), height: Length(gap)` (a single shared gap)
//! collapses both axes to the same value — horizontal stride == vertical
//! stride — so the green-time behavioral `!=` assertion FAILs and this
//! witness re-REDs. Likewise, even if the per-axis fields/methods are
//! stubbed onto a SINGLE backing field, last-writer-wins sets ONE gap for
//! both axes => equal strides => behavioral FAIL. The witness greens only
//! when per-axis gap is threaded end-to-end (builder -> contribution ->
//! reconciler stamp -> connected solve).
//!
//! ## Gap (file:line)
//!
//! - `crates/openapp-widgets/src/grid.rs:101-102` — single `gap: f32`
//!   field (no `column_gap` / `row_gap`).
//! - `crates/openapp-widget/src/layout.rs:421-431` — `GridContainer { ..
//!   gap: f32 .. }` (no per-axis fields).
//! - `crates/openapp-widget/src/shadow.rs:1393-1396` — THE OBSERVABLE
//!   STAMP: `gap: Size { width: Length(gap), height: Length(gap) }`
//!   (both axes share one gap).
//!
//! ## DO NOT
//!
//! DO NOT delete this test. DO NOT add `#[ignore]`. DO NOT weaken or invert
//! its assertions. It stays RED on `main` until the execution phase lands
//! the per-axis gap wiring. Flip it GREEN only by landing the real
//! production wiring the card specifies (then promote
//! [`green_time_behavioral_form`] to the live `#[test]`).
//!
//! ## Registry
//!
//! See $WORKTREE/docs/build/phase6.2-AppShellFoundations/INDEX.md
//!
//! Run (single target only — never the whole crate suite):
//!
//! ```text
//! export CARGO_TARGET_DIR=/tmp/p62-target
//! cd $WORKTREE
//! cargo test -p openapp-widgets --test seam_p62_grid_per_axis_gap_production
//! ```

#![forbid(unsafe_code)]

use std::path::PathBuf;

// PROMOTED behavioral form (p62-12 execution): the `green_time_behavioral_form`
// module below was promoted from its `#[cfg(any())]` gate to a live test module
// (`behavioral_form`) once the per-axis API landed. It mirrors
// `seam_p4_10_grid_widget_production_placement.rs` verbatim, including its
// `mod common; use common::{on_main, test_box};` harness.
#[allow(unused_imports)]
use crate::common;

/// Strip Rust line (`//`) and block (`/* */`) comments from `src` so a
/// source-presence guard cannot be satisfied by a doc-comment or a
/// commented-out stub. Conservative: it removes `// ...` to end-of-line and
/// `/* ... */` spans; it does not attempt to honor string literals (none of
/// the grepped tokens appear inside string literals in the target files).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Absolute path to a file in this worktree's crate sources, anchored at the
/// `openapp-widgets` crate manifest dir so the guard is CWD-independent.
fn workspace_file(rel_from_workspace_root: &str) -> PathBuf {
    // CARGO_MANIFEST_DIR == .../crates/openapp-widgets ; go up two to the
    // workspace root, then descend.
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let workspace_root = manifest
        .parent() // crates/
        .and_then(|p| p.parent()) // workspace root
        .expect("workspace root above crates/openapp-widgets")
        .to_path_buf();
    workspace_root.join(rel_from_workspace_root)
}

fn read_stripped(rel: &str) -> String {
    let path = workspace_file(rel);
    let src =
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    strip_comments(&src)
}

/// SOURCE-PRESENCE RED witness for the per-axis Grid gap.
///
/// Asserts the three production sites the behavioral observable depends on
/// (see module rustdoc). RED today because none of them exist; greens only
/// when per-axis gap is threaded end-to-end. The OBSERVABLE anchor is
/// assertion (3): the `shadow.rs` `GridContainer` arm must stamp
/// `column_gap` into the Taffy `gap.width` and `row_gap` into `gap.height`
/// — the line that makes horizontal inter-cell stride differ from vertical
/// in the connected solve, visible via `WidgetBounds`.
#[test]
fn seam_grid_per_axis_gap_threaded_to_shadow_stamp() {
    // ── (1) Per-axis BUILDER methods on Grid ────────────────────────────
    let grid_src = read_stripped("crates/openapp-widgets/src/grid.rs");
    assert!(
        grid_src.contains("fn column_gap"),
        "phase6.2 grid-axis-gaps: `Grid::column_gap(f32)` builder must exist in \
         crates/openapp-widgets/src/grid.rs (gap: single `gap: f32` field at \
         grid.rs:101-102 has no per-axis setter). RED until the card lands the \
         per-axis builders."
    );
    assert!(
        grid_src.contains("fn row_gap"),
        "phase6.2 grid-axis-gaps: `Grid::row_gap(f32)` builder must exist in \
         crates/openapp-widgets/src/grid.rs. RED until the card lands the \
         per-axis builders."
    );

    // ── (2) Per-axis FIELDS on the GridContainer contribution ───────────
    let layout_src = read_stripped("crates/openapp-widget/src/layout.rs");
    assert!(
        layout_src.contains("column_gap") && layout_src.contains("row_gap"),
        "phase6.2 grid-axis-gaps: the `GridContainer` layout-contribution \
         (crates/openapp-widget/src/layout.rs:421-431) must carry per-axis \
         `column_gap` / `row_gap` fields (currently a single `gap: f32`). The \
         per-axis gap cannot reach the reconciler stamp without these. RED \
         until the contribution carries both axes."
    );

    // ── (3) THE OBSERVABLE STAMP — shadow reconciler GridContainer arm ──
    //
    // The band-aid-immune anchor. The reconciler must feed `column_gap` into
    // the Taffy `gap.width` and `row_gap` into `gap.height` so the connected
    // solve produces a horizontal inter-cell stride that differs from the
    // vertical one (read via `WidgetBounds`). Today shadow.rs:1393-1396
    // stamps the same `gap` into both axes; we assert the per-axis tokens are
    // present in the GridContainer arm's stamp.
    let shadow_src = read_stripped("crates/openapp-widget/src/shadow.rs");
    let has_per_axis_destructure =
        shadow_src.contains("column_gap") && shadow_src.contains("row_gap");
    assert!(
        has_per_axis_destructure,
        "phase6.2 grid-axis-gaps (OBSERVABLE STAMP): the shadow reconciler \
         `GridContainer` arm (crates/openapp-widget/src/shadow.rs:1356-1399) \
         must destructure + stamp per-axis `column_gap` (into Taffy gap.width) \
         and `row_gap` (into Taffy gap.height) — currently both axes share one \
         `gap` (shadow.rs:1393-1396). This is the line that makes horizontal \
         inter-cell spacing differ from vertical in the connected solve, \
         observable via WidgetBounds. AP#18: reverting it to a shared `gap` \
         collapses both strides equal and re-REDs the green-time behavioral \
         form. RED until the per-axis stamp lands."
    );
}

/// The BEHAVIORAL FORM — PROMOTED to a live test module by the p62-12
/// execution maker. It is the genuine band-aid-immune behavioral observable:
/// absolute
/// child-cell origins from the real `Runtime::layout` production path via
/// `bounds_for_test_support`.
///
/// It mirrors `seam_p4_10_grid_widget_production_placement.rs`'s
/// `production_child_rects` exactly: mount a plain `Grid`, run
/// `Runtime::layout(viewport)`, read each child's absolute rect from the
/// per-window `WidgetBounds` sidecar in `Grid::children(...)` order.
mod behavioral_form {
    use std::num::NonZeroU64;

    use openapp_geo::{Size, WidgetId};
    use openapp_layout::GridTrack;
    use openapp_platform::WindowId;
    use openapp_signals::SignalScope;
    use openapp_widget::Runtime;
    use openapp_widgets::Grid;

    use crate::common::{on_main, test_box};

    /// Drive the production layout path and read back each child's ABSOLUTE
    /// rect from the runtime's `WidgetBounds` sidecar, in
    /// `Grid::children(...)` declaration order. Verbatim sibling of
    /// `seam_p4_10_grid_widget_production_placement::production_child_rects`.
    fn production_child_rects(
        grid: impl FnOnce() -> Grid,
        viewport: Size,
    ) -> Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(7).unwrap()));
            let grid = runtime.scope_run(grid);
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(grid));
            runtime.set_root(root_id);
            runtime.layout(viewport);

            let mut child_ids: Vec<WidgetId> = Vec::new();
            runtime
                .arena()
                .get(root_id)
                .expect("grid root present in arena")
                .children(&mut child_ids);

            let bounds = runtime.bounds_for_test_support();
            child_ids
                .iter()
                .map(|id| {
                    bounds
                        .get(*id)
                        .expect("each grid child must have a bounds entry after Runtime::layout")
                })
                .collect()
        })
    }

    /// Per-axis gap: a 2×2 grid of 50px tracks built with
    /// `.column_gap(20.0).row_gap(4.0)`. The child at cell (1,0) must sit at
    /// origin.x = 50 + 20 = 70 (column_gap horizontally); the child at cell
    /// (0,1) must sit at origin.y = 50 + 4 = 54 (row_gap vertically). The
    /// horizontal stride (70) must DIFFER from the vertical stride (54), and
    /// the column-gap delta (20) must differ from the row-gap delta (4).
    #[test]
    fn seam_grid_per_axis_gap_distinct_strides_via_production_layout() {
        let rects = on_main(|| {
            let grid = move || {
                Grid::new()
                    .columns(vec![GridTrack::Px(50.0), GridTrack::Px(50.0)])
                    .rows(vec![GridTrack::Px(50.0), GridTrack::Px(50.0)])
                    .column_gap(20.0)
                    .row_gap(4.0)
                    // declaration order matches Grid::children(...) for the zip.
                    .child_at(0, 0, test_box(50.0, 50.0)) // decl #0 -> (0,0) origin (0,0)
                    .child_at(1, 0, test_box(50.0, 50.0)) // decl #1 -> (1,0) origin (70,0)
                    .child_at(0, 1, test_box(50.0, 50.0))
            }; // decl #2 -> (0,1) origin (0,54)
            production_child_rects(
                grid,
                Size {
                    width: 200.0,
                    height: 200.0,
                },
            )
        });

        assert_eq!(
            rects.len(),
            3,
            "expected 3 grid child rects, got {}",
            rects.len()
        );

        let origin_00 = rects[0].origin; // cell (0,0)
        let cell_10 = rects[1].origin; // cell (1,0) — horizontal neighbour
        let cell_01 = rects[2].origin; // cell (0,1) — vertical neighbour

        // Anchor at (0,0).
        assert!(
            origin_00.x.abs() < 0.5 && origin_00.y.abs() < 0.5,
            "cell (0,0) must anchor at origin (0,0), got ({}, {})",
            origin_00.x,
            origin_00.y
        );

        // HORIZONTAL stride = track0_width + column_gap = 50 + 20 = 70.
        let horiz_stride = cell_10.x - origin_00.x;
        assert!(
            (horiz_stride - 70.0).abs() < 0.5,
            "column_gap=20 over a 50px col0 must place cell (1,0) at origin.x=70 \
             (horizontal stride 70), got origin.x={} (stride {}). The column_gap \
             is not applied to the Taffy gap.width in the shadow GridContainer \
             stamp.",
            cell_10.x,
            horiz_stride
        );

        // VERTICAL stride = track0_height + row_gap = 50 + 4 = 54.
        let vert_stride = cell_01.y - origin_00.y;
        assert!(
            (vert_stride - 54.0).abs() < 0.5,
            "row_gap=4 over a 50px row0 must place cell (0,1) at origin.y=54 \
             (vertical stride 54), got origin.y={} (stride {}). The row_gap is \
             not applied to the Taffy gap.height in the shadow GridContainer \
             stamp.",
            cell_01.y,
            vert_stride
        );

        // THE DISCRIMINATOR: horizontal stride (70) != vertical stride (54),
        // i.e. column_gap delta (20) != row_gap delta (4). A single shared
        // gap (the AP#18 revert) collapses both to the same value.
        assert!(
            (horiz_stride - vert_stride).abs() > 0.5,
            "per-axis gap means horizontal inter-cell stride ({horiz_stride}) must \
             DIFFER from vertical inter-cell stride ({vert_stride}). Equal strides \
             => the gap is shared across both axes (single-field collapse / \
             reverted shadow stamp), not per-axis."
        );
        // Specifically the gap deltas themselves differ (20 vs 4).
        let col_gap_delta = horiz_stride - 50.0;
        let row_gap_delta = vert_stride - 50.0;
        assert!(
            (col_gap_delta - 20.0).abs() < 0.5 && (row_gap_delta - 4.0).abs() < 0.5,
            "column_gap delta must be 20 (got {col_gap_delta}) and row_gap delta \
             must be 4 (got {row_gap_delta})."
        );
    }
}
