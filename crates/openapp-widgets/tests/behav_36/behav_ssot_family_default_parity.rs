//! **SSOT S4 — the FAMILY-DEFAULT CROSS-AXIS refactor-lock (GREEN coverage seam).**
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  is_red = FALSE — this is a COVERAGE-SHAPED GREEN seam, NOT a RED witness.
//! ════════════════════════════════════════════════════════════════════════════
//!
//! A behavioral RED is *structurally infeasible* for S4: the card is a
//! BEHAVIOR-PRESERVING consolidation (unify the ~5 places that decide a flex
//! child's `(flex_grow, flex_shrink, align_self)` into ONE `family_sizing_defaults`
//! data table + one `resolve_child_sizing` composition point). By construction the
//! committed geometry does not change — so there is nothing to be RED *about* at
//! HEAD. What CAN silently break during the rewrite is a per-family DEFAULT drifting
//! off its current value, or one of the two solve paths (arena reconciler vs detached
//! ephemeral) diverging from the other. This file is the executable lock against both.
//!
//! # What it pins (the cells the CARD-B matrix under-covers on the CROSS axis)
//!
//! `cardb_detached_arena_flex_parity.rs` locks the MAIN-axis family cells (fixed
//! width/height, Percent, min/max clamp, CSZ-1, the fill-family grow-to-fill) but its
//! arms all read a *colored container* (`FillContainer`) child and mostly observe the
//! MAIN axis. The CROSS-axis family defaults — the `align_self` column of the
//! `family_sizing_defaults` table — and the non-`FillContainer` family rows are
//! under-covered. This file adds the missing cells, each asserted through BOTH the
//! arena committed bounds (`lay_out_row`/`lay_out_column`) AND the runtime painted
//! rects (runtime paint → MockPainter fill rects), the cardb harness shape:
//!
//! | arm                                   | family row       | pins                                  |
//! |---------------------------------------|------------------|---------------------------------------|
//! | `fill_container_cross_stretch_row`    | `FillContainer`  | grow→main-fill + `Stretch`→cross-fill  |
//! | `fill_container_cross_stretch_column` | `FillContainer`  | same, cross = WIDTH in a Column        |
//! | `intrinsic_leaf_non_stretch`          | `IntrinsicLeaf`  | grow 0 (main-hug) + `None` (cross-hug) |
//! | `declared_align_start_defeats_family` | `FillContainer`+declared | declared `align_self(Start)` beats family `Stretch`, BOTH paths |
//! | `grow_spacer_absorbs_main`            | `GrowSpacer`     | grow 1 (spacer pushes its far sibling) |
//! | `no_contribution_leaf_non_stretch`    | `None`           | grow 0 (main-hug) + `None` (cross-hug) |
//!
//! Each arm asserts the **absolute** expected rect on BOTH paths — NOT merely
//! `arena == detached`. That is load-bearing: after S4 lands, BOTH paths read the ONE
//! table, so a table mutation moves them *together* and a pure parity check would stay
//! green. Pinning the absolute geometry catches a table drift that a parity-only lock
//! would miss.
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  MUTATION THAT FLIPS THIS RED (the mutation-resistance contract)
//! ════════════════════════════════════════════════════════════════════════════
//!
//! Flipping ANY tuple in the family-sizing-defaults table REDs at least one arm — this
//! is exactly what makes the seam a refactor-lock and not decoration. Concretely,
//! against the current table (`flex_helper::family_default_flex` on the detached path;
//! the `style_from_contribution` literal stamps in `shadow.rs` on the arena path — the
//! two literal sources S4 consolidates into one `family_sizing_defaults`):
//!
//!   * `FillContainer` `align_self: Stretch → None` (or `Some(Start)`)
//!       → `fill_container_cross_stretch_*` cross extent collapses from full to the
//!         hugged content (80→20 / 200→20) — RED.
//!   * `FillContainer` `grow: 1.0 → 0.0`
//!       → `fill_container_cross_stretch_*` main extent collapses from full to hug — RED.
//!   * `IntrinsicLeaf` `align_self: None → Some(Stretch)`
//!       → `intrinsic_leaf_non_stretch` cross extent inflates 20→80 — RED.
//!   * `IntrinsicLeaf` `grow: 0.0 → 1.0`
//!       → `intrinsic_leaf_non_stretch` main extent inflates 30→200 — RED.
//!   * declared-`align_self` composition no longer defeats the family `Stretch`
//!       → `declared_align_start_defeats_family` cross extent inflates 20→80 — RED.
//!   * `GrowSpacer` `grow: 1.0 → 0.0`
//!       → `grow_spacer_absorbs_main` far sibling snaps from x≈176 back to x≈24 — RED.
//!   * `None` (no-contribution leaf) `grow: 0.0 → 1.0` or `align_self: None → Stretch`
//!       → `no_contribution_leaf_non_stretch` main 30→200 / cross 20→80 — RED.
//!
//! The same arms catch any *accidental* behavior change while the S4 rewrite replaces
//! the scattered literals with table reads: the seam stays GREEN iff the consolidation
//! preserves every family default on both paths.
//!
//! # Standing scope / limits (mirrors the CARD-B harness note)
//!
//! Fixed size, a single fill child, and a fitting leaf match the arena exactly. The
//! today-silent arena-vs-detached `flex_shrink` divergence on a `None`-contribution
//! leaf (arena rewrap stamps `shrink 1.0` per `shadow.rs:~2307`; the ephemeral leaf
//! uses `shrink 0.0` per CARD-B) manifests ONLY under cross-line OVERFLOW pressure —
//! `no_contribution_leaf_non_stretch` sizes the leaf to FIT, so both paths agree, and
//! S4's plan pins that divergence as two co-located named table entries. This seam does
//! not exercise overflow shrink (out of scope, like the cardb matrix).
//!
//! DO-NOT delete / DO-NOT `#[ignore]`: this is a live refactor-lock. It is GREEN today
//! and MUST stay green through the S4 consolidation; a RED here during S4 means the
//! rewrite drifted a family default or diverged the two paths — fix the production
//! wiring, never this file. Registry: `docs/build/sizing-ssot/INDEX.md` (entry S4).
//!
//! # sizing-ssot-31 re-home (2026-08-06)
//!
//! When -31 flipped the `row()`/`column()` cross-align default `Start → Stretch`
//! (the shared `DEFAULT_FLEX_CROSS_ALIGN` policy const), the two arms whose
//! fixtures were BARE rows (`intrinsic_leaf_non_stretch`,
//! `no_contribution_leaf_non_stretch`) were re-homed onto an EXPLICIT
//! `.align(AlignItems::Start)` container — assertions VERBATIM, per the -21
//! probe-re-home precedent: those arms pin the FAMILY `align_self`/`grow`
//! defaults, which they can only observe through a `Start`-aligned container
//! (a family `align_self → Some(Stretch)` mutant still overrides the explicit
//! container `Start` on both paths and REDs the arm, so the mutation table
//! above is fully preserved). The bare-default Stretch world is pinned by
//! `redx_s3_{column,row}_default_cross_stretch.rs`, not here.

#![forbid(unsafe_code)]

use openapp_geo::{BoxConstraints, Size};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_layout::AlignItems;
use openapp_paint::{Color, Paint};
use openapp_widget::{PaintCtx, SelfAlign, Sizable, TaffyStyleContribution, UiEvent, Widget};
use openapp_widgets::Styled;
use openapp_widgets::{column, container, row, spacer, Column, Row};

#[allow(unused_imports)]
use crate::common;
use common::{lay_out_column, lay_out_row, on_main, MockPainter, PaintCall};

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 80.0,
};

// Distinct per-arm fills so `fill_rect_for` can recover each child's painted box
// on the detached path.
const CX: Color = Color::from_rgba_u32(0xFF_A0_10_10);
const C0: Color = Color::from_rgba_u32(0xFF_10_A0_10);
const C2: Color = Color::from_rgba_u32(0xFF_10_10_A0);

fn viewport_c() -> BoxConstraints {
    BoxConstraints {
        min: Size::default(),
        max: VIEWPORT,
    }
}

fn approx_rect(a: Rect, b: Rect) -> bool {
    let eps = 0.6;
    (a.origin.x - b.origin.x).abs() <= eps
        && (a.origin.y - b.origin.y).abs() <= eps
        && (a.size.width - b.size.width).abs() <= eps
        && (a.size.height - b.size.height).abs() <= eps
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(x, y),
        size: Size {
            width: w,
            height: h,
        },
    }
}

/// Recover the first fill (rect + solid colour match) the detached solve painted.
fn fill_rect_for(mock: &MockPainter, color: Color) -> Option<Rect> {
    mock.calls.iter().find_map(|call| match call {
        PaintCall::FillRrect { rect, paint, .. } | PaintCall::FillRect { rect, paint } => {
            match paint {
                Paint::Solid(pc) if *pc == color => Some(*rect),
                _ => None,
            }
        }
        _ => None,
    })
}

/// Assert child `idx`'s committed box matches `expected` on BOTH the arena
/// reconciler path (`arena[idx]`) and the detached ephemeral path (the fill of
/// `color`). The absolute-geometry check on each path is what makes the seam
/// resistant to a table mutation that moves both paths together.
fn assert_cell(
    name: &str,
    arena: &[Rect],
    mock: &MockPainter,
    idx: usize,
    color: Color,
    exp: Rect,
) {
    let a = *arena
        .get(idx)
        .unwrap_or_else(|| panic!("{name}: arena has no child {idx} (got {})", arena.len()));
    assert!(
        approx_rect(a, exp),
        "{name}: ARENA child {idx} = {a:?}, expected {exp:?}. A drift here means the \
         reconciler's family-default stamp (style_from_contribution / the S4 \
         family_sizing_defaults table) changed a per-family (grow, shrink, align_self).",
    );
    let d = fill_rect_for(mock, color)
        .unwrap_or_else(|| panic!("{name}: mounted child {idx} painted no fill of {color:?}"));
    assert!(
        approx_rect(d, exp),
        "{name}: PAINTED child {idx} = {d:?}, expected {exp:?}. A drift here means the \
         runtime paint's family default (the S4 \
         family_sizing_defaults table) changed, OR the two paths diverged.",
    );
}

fn arena_row(build: impl Fn() -> Row) -> Vec<Rect> {
    lay_out_row(&build, viewport_c()).rects
}
fn arena_col(build: impl Fn() -> Column) -> Vec<Rect> {
    lay_out_column(&build, viewport_c()).rects
}
fn painted_row(build: impl Fn() -> Row) -> MockPainter {
    let mut harness = common::mount(VIEWPORT, build);
    let mut painter = MockPainter::new();
    common::paint_frame_into(&mut harness, &mut painter);
    painter
}
fn painted_col(build: impl Fn() -> Column) -> MockPainter {
    let mut harness = common::mount(VIEWPORT, build);
    let mut painter = MockPainter::new();
    common::paint_frame_into(&mut harness, &mut painter);
    painter
}

// ─── ColoredLeaf — a recoverable test-double leaf with a configurable family ──
//
// Mirrors `common::TestBox` (the sanctioned intrinsic-leaf stand-in) but (a)
// paints a solid FillRect of a known colour so its committed box is recoverable
// on the DETACHED path, and (b) lets the test choose the leaf's
// `taffy_style_contribution` so the `IntrinsicLeaf` and `None` family rows can be
// exercised through a leaf the harness can read. Its `measure_context` reports the
// fixed intrinsic at any proposed width (width-agnostic), exactly as `TestBox`
// does, so a `None`-contribution instance does not collapse to `0×0` on the arena
// (the reconciler sizes it via Mechanism B).
struct ColoredLeaf {
    color: Color,
    intrinsic: Size,
    contribution: Option<TaffyStyleContribution>,
    /// Heat 2 / U5-1 a3 — answers `IntrinsicSize::rigid` through the one door
    /// .
    rigid: bool,
}

fn leaf(color: Color, w: f32, h: f32, contribution: Option<TaffyStyleContribution>) -> ColoredLeaf {
    ColoredLeaf {
        color,
        intrinsic: Size {
            width: w,
            height: h,
        },
        contribution,
        rigid: false,
    }
}

/// A rigid leaf: its one size door answers `IntrinsicSize::rigid(w × h)`.
fn rigid_leaf(color: Color, w: f32, h: f32) -> ColoredLeaf {
    ColoredLeaf {
        rigid: true,
        ..leaf(color, w, h, None)
    }
}

impl openapp_widget::Renderable for ColoredLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(self.color));
    }
}

impl Widget for ColoredLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut openapp_widget::EventCtx<'_>,
        _event: &UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_widget::EventResult {
        openapp_widget::EventResult::Ignored
    }
    fn type_name(&self) -> &'static str {
        "ColoredLeaf"
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        self.contribution.clone()
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        self.rigid
            .then(|| openapp_widget::IntrinsicSize::rigid(self.intrinsic))
    }
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let s = self.intrinsic;
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _proposed_width = input.width;
            let size = { s };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

// ─────────────────────────────────────────────────────────────────────────────
//  FillContainer — the fill family cross-STRETCHES (align_self: Stretch)
// ─────────────────────────────────────────────────────────────────────────────

/// A bare `container()` (family `FillContainer`) in a Row grows to fill the MAIN
/// axis (grow 1 → width 200) AND stretches the CROSS axis (align_self Stretch →
/// height 80), overriding its 20-tall content. Both paths.
#[test]
fn fill_container_cross_stretch_row() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        let build = || {
            row().gap(0.0).child(
                container()
                    .background(Paint::Solid(CX))
                    .body(common::test_box(30.0, 20.0)),
            )
        };
        let arena = arena_row(build);
        let mock = painted_row(build);
        assert_cell(
            "fill_container_cross_stretch_row",
            &arena,
            &mock,
            0,
            CX,
            rect(0.0, 0.0, 200.0, 80.0),
        );
    });
}

/// The Column analogue: cross axis is WIDTH. `FillContainer` grows the MAIN
/// (height 80) and stretches the CROSS (width 200).
#[test]
fn fill_container_cross_stretch_column() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        let build = || {
            column().gap(0.0).child(
                container()
                    .background(Paint::Solid(CX))
                    .body(common::test_box(30.0, 20.0)),
            )
        };
        let arena = arena_col(build);
        let mock = painted_col(build);
        assert_cell(
            "fill_container_cross_stretch_column",
            &arena,
            &mock,
            0,
            CX,
            rect(0.0, 0.0, 200.0, 80.0),
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────────
//  IntrinsicLeaf — grow 0, align_self None: hugs BOTH axes
// ─────────────────────────────────────────────────────────────────────────────

/// An `IntrinsicLeaf` (grow 0, align_self None) neither grows on the MAIN axis
/// (width stays 30) nor stretches on the CROSS axis (height stays 20; the
/// EXPLICIT `.align(AlignItems::Start)` on the Row keeps it top-hugged —
/// re-homed from the bare-default fixture at sizing-ssot-31, when the
/// `row()` default flipped `Start → Stretch`; assertions verbatim, per the
/// -21 probe-re-home precedent). The family pin is intact: a family
/// `align_self None → Some(Stretch)` mutation still overrides the container's
/// explicit `Start` and inflates the cross extent 20→80 — RED. NOTE: this
/// `ColoredLeaf` carries BOTH an `IntrinsicLeaf` contribution AND a
/// `measure_context`; the arena reconciler's measure-context override makes
/// it stretch-RESPONSIVE (Auto×Auto), so under a Stretch container it is NOT
/// the definite-`Length` Stretch-immune shape the pure `IntrinsicLeaf`
/// matrix cell pins. Both paths.
#[test]
fn intrinsic_leaf_non_stretch() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        let build = || {
            row()
                .gap(0.0)
                .align(AlignItems::Start)
                .child(rigid_leaf(CX, 30.0, 20.0))
        };
        let arena = arena_row(build);
        let mock = painted_row(build);
        assert_cell(
            "intrinsic_leaf_non_stretch",
            &arena,
            &mock,
            0,
            CX,
            rect(0.0, 0.0, 30.0, 20.0),
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────────
//  Declared align_self(Start) defeats the family Stretch — on BOTH paths
// ─────────────────────────────────────────────────────────────────────────────

/// A `FillContainer` still grows on the MAIN axis (width 200) but a DECLARED
/// `align_self(Start)` beats the family's default cross `Stretch`, so the cross
/// axis hugs its 20-tall content instead of stretching to 80. The declared
/// override must win identically on the arena reconciler AND the detached solve.
#[test]
fn declared_align_start_defeats_family() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        let build = || {
            row().gap(0.0).child(
                container()
                    .background(Paint::Solid(CX))
                    .body(common::test_box(30.0, 20.0))
                    .align_self(SelfAlign::Start),
            )
        };
        let arena = arena_row(build);
        let mock = painted_row(build);
        assert_cell(
            "declared_align_start_defeats_family",
            &arena,
            &mock,
            0,
            CX,
            rect(0.0, 0.0, 200.0, 20.0),
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────────
//  GrowSpacer — grow 1: absorbs the main-axis slack
// ─────────────────────────────────────────────────────────────────────────────

/// `spacer()` (family `GrowSpacer`, grow 1) between two 24×24 fixed containers
/// absorbs all the main-axis slack, pushing the trailing container to the far end
/// (x ≈ 176). The spacer paints nothing, so its grow is OBSERVED through the
/// trailing sibling's committed x on both paths.
#[test]
fn grow_spacer_absorbs_main() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        let build = || {
            row()
                .gap(0.0)
                .child(
                    container()
                        .background(Paint::Solid(C0))
                        .width(24.0)
                        .height(24.0),
                )
                .child(spacer())
                .child(
                    container()
                        .background(Paint::Solid(C2))
                        .width(24.0)
                        .height(24.0),
                )
        };
        let arena = arena_row(build);
        let mock = painted_row(build);
        // Leading container pinned at the origin.
        assert_cell(
            "grow_spacer_absorbs_main(lead)",
            &arena,
            &mock,
            0,
            C0,
            rect(0.0, 0.0, 24.0, 24.0),
        );
        // Trailing container pushed to the far end by the grown spacer.
        assert_cell(
            "grow_spacer_absorbs_main(trail)",
            &arena,
            &mock,
            2,
            C2,
            rect(176.0, 0.0, 24.0, 24.0),
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────────
//  No-contribution leaf (None) — grow 0, align_self None: hugs BOTH axes
// ─────────────────────────────────────────────────────────────────────────────

/// A `None`-contribution measure leaf (the plain `Text`/measure-context family
/// row) hugs BOTH axes exactly like `IntrinsicLeaf` for grow+align: it does not
/// grow (width 30) and does not stretch (height 20) under the EXPLICIT
/// `.align(AlignItems::Start)` on the Row (re-homed from the bare-default
/// fixture at sizing-ssot-31, when the `row()` default flipped `Start →
/// Stretch`; assertions verbatim). The family pin is intact: a family
/// `align_self None → Some(Stretch)` or `grow 0 → 1` mutation still REDs this
/// arm through the explicit-`Start` container. Sized to FIT, so the
/// today-silent arena-vs-detached `flex_shrink` divergence (arena rewrap 1.0 vs
/// ephemeral 0.0) does not manifest — both paths agree here.
#[test]
fn no_contribution_leaf_non_stretch() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        let build = || {
            row()
                .gap(0.0)
                .align(AlignItems::Start)
                .child(leaf(CX, 30.0, 20.0, None))
        };
        let arena = arena_row(build);
        let mock = painted_row(build);
        assert_cell(
            "no_contribution_leaf_non_stretch",
            &arena,
            &mock,
            0,
            CX,
            rect(0.0, 0.0, 30.0, 20.0),
        );
    });
}
