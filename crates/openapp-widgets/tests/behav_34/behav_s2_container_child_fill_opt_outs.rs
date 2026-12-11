//! MUTATION-RESISTANT GREEN SEAM — the five opt-out cells of "the square"
//! (sizing-ssot entry **S2**, Card `-21`).
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  is_red = false  —  THIS IS A COVERAGE SEAM, NOT AN INTENTIONAL-RED WITNESS
//! ════════════════════════════════════════════════════════════════════════════
//!
//! S2 makes `.fill()` mean fill: a fill-family container (`Container` /
//! `SelectableRow`) stretches its SOLE hug-natural child on BOTH axes. Card
//! `-21` reaches that by stamping a main-axis `flex_grow = 1` **BASE** on the
//! sole fill-base-eligible child (positioned AFTER the measure-context grow
//! reset, shadow.rs:~2296, and BEFORE the W1b declared overlay,
//! shadow.rs:~2328-2370) plus a cross-axis `align_items: Stretch` default in the
//! `C::FillContainer` reconciler arm (shadow.rs:~3679-3794). The base is a
//! BLUNT instrument: it must NOT fire on the cells of the square that are
//! DELIBERATELY not "fill". This seam pins every one of those opt-out cells so a
//! blunt Card `-21` implementation cannot green S2 by breaking them.
//!
//! Both worlds hold: every arm is **GREEN at HEAD** (no base exists yet, so each
//! opt-out is trivially satisfied by today's Start/Start FILL) and **GREEN after
//! Card `-21`** (each opt-out survives because its specific gate is implemented).
//! The seam earns its keep by the per-arm MUTATION that flips it RED — the
//! band-aid the gate exists to forbid.
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  THE FIVE ARMS — each reads the COMMITTED child arena rect (the rect the
//!  runtime PAINTS from + hit-tests against), off `bounds_for_test_support()`,
//!  AFTER the genuine production connected solve (`Runtime::layout` →
//!  `ShadowTree::solve` → taffy → committed `WidgetBounds`). No return value, no
//!  config getter, no source text, no trace proxy.
//!
//!  (a) `child.hug()` keeps its intrinsic MAIN (width) inside a default
//!      container.
//!        GATE: the declared-override compose is `Some`-gated
//!        (`apply_declared_flex_overrides` / `compose_flex_grow_shrink`,
//!        shadow.rs:~2368 / :~7180). The declared `flex_grow(0)` from `.hug()`
//!        must WIN over the new grow-1 base.
//!        MUTATION that REDs it: drop the `Some`-gating so the base overwrites a
//!        declared `.hug()` → the hugged child grows to fill the container width.
//!
//!  (b) `child.width(80)` yields EXACTLY 80 inside a default container.
//!        GATE: CSZ-1 (`suppress_flex_on_declared_main_axis`, shadow.rs:~2369)
//!        zeroes `flex_grow` when the child declares a MAIN-axis extent — it must
//!        run AFTER the new base is stamped.
//!        MUTATION that REDs it: drop the CSZ-1 suppression after the base → the
//!        grow-1 survives the declared width and steals the container's slack
//!        (child grows past 80 to the full content box).
//!
//!  (c) `container().align(Center)` keeps the child intrinsic-sized AND centered.
//!        GATE: the `Option<Alignment>` regime split in the `C::FillContainer`
//!        arm — `None` (no `.align()`) ⇒ Stretch+Start (the S2 fill default);
//!        `Some(anchor)` ⇒ today's `fill_align_to_taffy(anchor)` byte-identically
//!        (shadow.rs:~7011-7041).
//!        MUTATION that REDs it: collapse the split (always emit the `None`
//!        Stretch/Start regime) → `.align(Center)` is ignored and the child pins
//!        to the box TOP-LEFT instead of its center.
//!
//!  (d) an `IntrinsicLeaf` child stays at its definite `Length × Length` and does
//!      NOT grow inside a default container.
//!        GATE: the FAMILY gate — the grow-1 base is stamped only for
//!        fill-base-eligible families (measure-context / no-hook leaf,
//!        Flex/Structural/Fill containers), NEVER for `IntrinsicLeaf` /
//!        `FixedSpacer` / `GrowSpacer`.
//!        MUTATION that REDs it: stamp grow-1 UNCONDITIONALLY (ignore the family
//!        discriminator) → the `IntrinsicLeaf` grows to fill. This is the exact
//!        band-aid that would ALSO flip `behav_container_align`'s default arm
//!        (its 20×20 child would balloon), so (d) double-guards that witness.
//!
//!  (e) a `SelectableRow` full-bleed child keeps the `Percent(1) × Percent(1)`
//!      path (fills BOTH axes of the row).
//!        GATE: the parent match for the main-axis base is
//!        `FillContainer { full_bleed_child: false, align: None, .. }` AND
//!        sole-arena-child — a `full_bleed_child: true` parent is EXCLUDED so its
//!        child stays on the pre-existing `parent_full_bleed` Percent(1) stamp
//!        (shadow.rs:~1745-1764 / :~2032). A `Container` child is used (it rides
//!        the Percent path today, unlike an `IntrinsicLeaf`, whose own definite
//!        `Length` contribution wins over the full-bleed override).
//!        MUTATION that REDs it: broaden the parent match to include a full-bleed
//!        parent AND implement the sole-child fill by REPLACING the child's size
//!        with `Auto` + main-axis `flex_grow: 1` (instead of composing an inert
//!        grow-1 on top of the Percent stamp). Because the `SelectableRow` keeps
//!        `align_items: Start` (its `align` stays `Some(TopLeft)`), the lost
//!        Percent(1) leaves the CROSS axis at the child's intrinsic 30 → a 200×30
//!        child (width fills, height collapses) instead of 200×60.
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  DO-NOT weaken / invert / delete / `#[ignore]`.
//!  This is a GREEN seam, not a RED backlog witness — it MUST stay GREEN across
//!  Card `-21`. A RED here after Card `-21` is a REAL regression: the S2 fix
//!  broke one of the square's opt-out cells (the exact per-arm mutation above).
//!  Registry pointer: docs/build/sizing-ssot/INDEX.md (entry S2, Card `-21`).
//!  Sibling: `behav_container_align` (the Some-regime anchor arm), which (d)
//!  double-guards.
//!
//! Run (single named target only — NEVER the whole-crate suite, which carries an
//! intentional RED-spec backlog):
//! ```text
//! cargo test -p openapp-widgets --features __test-support \
//!   --test behav_s2_container_child_fill_opt_outs
//! ```

#![forbid(unsafe_code)]
use std::num::NonZeroU64;

use openapp_geo::{Alignment, Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_style::Dimension;
use openapp_widget::{PaintCtx, Renderable, Runtime, Sizable, Widget};
use openapp_widgets::{container, selectable_row};

// ── `on_main` single-worker serializer (canonical crate template). The
//    `openapp-signals` runtime is main-thread-pinned; a single-worker serializer
//    runs every test body on ONE worker thread so the thread-affinity flake
//    cannot fire. Mirrors `behav_container_align.rs`. ──────────────────────────

use openapp_widgets_testkit::on_main;

// ── A FIXED-size leaf declaring an `IntrinsicLeaf` contribution — solves at its
//    own W×H, DISPLACED (not stretched) by a FILL parent's align/justify unless
//    the parent full-bleeds it (Percent(1)) or a grow-1 base grows it (arm d's
//    forbidden band-aid). Paints nothing (geometry-only witness). ──────────────

struct FixedLeaf {
    w: f32,
    h: f32,
}
impl FixedLeaf {
    fn new(w: f32, h: f32) -> Self {
        Self { w, h }
    }
}
impl Renderable for FixedLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FixedLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FixedLeaf"
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: self.w,
            height: self.h,
        }))
    }
}

/// Tolerance for float Rect comparisons (logical px). Taffy rounds to whole
/// pixels on these even-integral fixtures; every signal here is ≥ 20 px (an
/// 80-vs-200 grow-steal, a 20-vs-0 center offset, a 40-vs-200 fill), so a 0.5 px
/// window admits no real regression.
const EPS: f32 = 0.5;

/// The outer FILL box on both axes strictly EXCEEDS the inner child, so there is
/// slack for a spurious grow / stretch to become visible.
const BOX_W: f32 = 200.0;
const BOX_H: f32 = 80.0;
const VIEW: Size = Size {
    width: 400.0,
    height: 240.0,
};

/// Insert `root_build`'s widget as the connected-tree ROOT, drive the production
/// `Runtime::layout`, and return the committed rect of the root's SINGLE direct
/// arena child (the rect paint + hit-test read).
fn sole_child_rect<W, F>(seed: u64, root_build: F) -> Rect
where
    W: Widget + 'static,
    F: FnOnce() -> W,
{
    let mut rt = Runtime::new(WindowIdShim::from_seed(seed));
    let root = rt.scope_run(root_build);
    let (root_id, _h) = rt.insert_dyn_scoped(Box::new(root));
    rt.set_root(root_id);
    rt.layout(VIEW);

    let mut kids: Vec<WidgetId> = Vec::new();
    rt.arena()
        .get(root_id)
        .expect("root present in arena")
        .children(&mut kids);
    assert_eq!(
        kids.len(),
        1,
        "fixture must register exactly ONE direct child, got {}",
        kids.len()
    );
    rt.bounds_for_test_support()
        .get(kids[0])
        .expect("child must have a committed bounds entry after Runtime::layout")
}

// A tiny alias so the `WindowId::from_raw(NonZeroU64::new(..))` boilerplate does
// not repeat at every call site.
struct WindowIdShim;
impl WindowIdShim {
    fn from_seed(seed: u64) -> openapp_platform::WindowId {
        openapp_platform::WindowId::from_raw(NonZeroU64::new(seed).expect("non-zero window seed"))
    }
}

// ── (a) `.hug()` child keeps its intrinsic MAIN (width) — declared grow(0) wins
//        over the new base via the Some-gated overlay. ────────────────────────

#[test]
fn hug_child_keeps_intrinsic_main_width() {
    // Outer default (no `.align()`) FILL, 200×80. Sole child: a hug-natural FILL
    // (a nested `Container` — fill-base-eligible) wrapping an 80-wide leaf, with
    // `.hug()` declaring flex_grow(0). Intrinsic main width = 80 ≪ 200 box.
    let rect = on_main(|| {
        sole_child_rect(0x5202_000A, || {
            container()
                .width(Dimension::Px(BOX_W))
                .height(Dimension::Px(BOX_H))
                .body(container().hug().body(FixedLeaf::new(80.0, 30.0)))
        })
    });
    assert!(
        (rect.size.width - 80.0).abs() <= EPS,
        "(a) `.hug()` child must keep its intrinsic MAIN width (80), NOT grow to \
         the {BOX_W} box. width = {w}. A ~{BOX_W} width means the grow-1 base \
         overwrote the declared `.hug()` (the Some-gated overlay was dropped).",
        w = rect.size.width,
    );
}

// ── (b) declared `.width(80)` yields EXACTLY 80 — CSZ-1 zeroes the base for a
//        declared main-axis extent. ────────────────────────────────────────────

#[test]
fn declared_width_child_yields_exactly_80() {
    // Outer default FILL, 200×80. Sole child: a FILL declaring `.width(80)` over
    // a 50-wide leaf (declared extent overrides content). Must commit width 80.
    let rect = on_main(|| {
        sole_child_rect(0x5202_000B, || {
            container()
                .width(Dimension::Px(BOX_W))
                .height(Dimension::Px(BOX_H))
                .body(
                    container()
                        .width(Dimension::Px(80.0))
                        .body(FixedLeaf::new(50.0, 30.0)),
                )
        })
    });
    assert!(
        (rect.size.width - 80.0).abs() <= EPS,
        "(b) declared `.width(80)` child must commit EXACTLY 80, NOT the {BOX_W} \
         box. width = {w}. A ~{BOX_W} width means the grow-1 base survived the \
         declared width (CSZ-1 `suppress_flex_on_declared_main_axis` was dropped \
         after the base).",
        w = rect.size.width,
    );
}

// ── (c) `container().align(Center)` keeps the child intrinsic-sized AND centered
//        — the Some regime (fill_align_to_taffy), NOT the None Stretch/Start. ───

#[test]
fn align_center_child_stays_intrinsic_and_centered() {
    // Outer FILL 200×80 with `.align(Center)`. Sole child: a 40×30 IntrinsicLeaf.
    // Centered origin = ((200-40)/2, (80-30)/2) = (80, 25); size stays 40×30.
    const CHILD_W: f32 = 40.0;
    const CHILD_H: f32 = 30.0;
    let center_x = (BOX_W - CHILD_W) / 2.0; // 80
    let center_y = (BOX_H - CHILD_H) / 2.0; // 25
    let rect = on_main(move || {
        sole_child_rect(0x5202_000C, || {
            container()
                .width(Dimension::Px(BOX_W))
                .height(Dimension::Px(BOX_H))
                .align(Alignment::Center)
                .body(FixedLeaf::new(CHILD_W, CHILD_H))
        })
    });
    assert!(
        (rect.origin.x - center_x).abs() <= EPS && (rect.origin.y - center_y).abs() <= EPS,
        "(c) `.align(Center)` child must be CENTERED at ({center_x}, {center_y}), \
         got origin {o:?}. A ~(0,0) origin means the Option<Alignment> regime \
         split collapsed to the None Stretch/Start default and dropped the \
         `.align()` anchor.",
        o = rect.origin,
    );
    assert!(
        (rect.size.width - CHILD_W).abs() <= EPS && (rect.size.height - CHILD_H).abs() <= EPS,
        "(c) `.align(Center)` child must keep its intrinsic {CHILD_W}×{CHILD_H} \
         size (anchored, not stretched), got {sz:?}.",
        sz = rect.size,
    );
}

// ── (d) an `IntrinsicLeaf` child stays at its definite `Length × Length` and
//        does NOT grow — the FAMILY gate excludes IntrinsicLeaf from the base. ──

#[test]
fn intrinsic_leaf_child_does_not_grow() {
    // Outer default FILL 200×80. Sole child: a bare 40×30 IntrinsicLeaf (NO
    // wrapper). Must stay 40×30 on BOTH axes — a definite cross Length defeats
    // Stretch, and the family gate excludes IntrinsicLeaf from the main grow-1.
    const CHILD_W: f32 = 40.0;
    const CHILD_H: f32 = 30.0;
    let rect = on_main(|| {
        sole_child_rect(0x5202_000D, || {
            container()
                .width(Dimension::Px(BOX_W))
                .height(Dimension::Px(BOX_H))
                .body(FixedLeaf::new(CHILD_W, CHILD_H))
        })
    });
    assert!(
        (rect.size.width - CHILD_W).abs() <= EPS && (rect.size.height - CHILD_H).abs() <= EPS,
        "(d) an IntrinsicLeaf child must stay at its definite {CHILD_W}×{CHILD_H} \
         and NOT grow into the {BOX_W}×{BOX_H} box, got {sz:?}. A ~{BOX_W}×… size \
         means the grow-1 base was stamped UNCONDITIONALLY (family gate dropped) \
         — the same band-aid that flips `behav_container_align`'s default arm.",
        sz = rect.size,
    );
}

// ── (e) a `SelectableRow` full-bleed child keeps the `Percent(1)×Percent(1)`
//        path — the parent match excludes `full_bleed_child: true`. ────────────

#[test]
fn selectable_row_full_bleed_child_fills_both_axes() {
    // A definite `SelectableRow` (200×60, `full_bleed_child: true`). Sole child:
    // a `Container` (FillContainer) wrapping a 40×30 leaf — the full-bleed
    // `Percent(1)×Percent(1)` path STRETCHES it to the whole row on BOTH axes
    // (`parent_full_bleed`, shadow.rs:2032), origin (0,0). The HEIGHT (cross) is
    // the sensitive coordinate: the SelectableRow keeps `align_items: Start`
    // (its `align` stays `Some(TopLeft)`), so the cross fill comes PURELY from
    // the Percent(1) stamp — an over-broad base that replaces that stamp with an
    // `Auto` size + `flex_grow: 1` (main only) would fill width but leave the
    // cross axis at the child's intrinsic 30 → a 200×30 tell.
    let rect = on_main(|| {
        sole_child_rect(0x5202_000E, || {
            selectable_row(container().body(FixedLeaf::new(40.0, 30.0)))
                .width(Dimension::Px(BOX_W))
                .height(Dimension::Px(60.0))
        })
    });
    assert!(
        rect.origin.x.abs() <= EPS
            && rect.origin.y.abs() <= EPS
            && (rect.size.width - BOX_W).abs() <= EPS
            && (rect.size.height - 60.0).abs() <= EPS,
        "(e) a SelectableRow full-bleed child must FILL the {BOX_W}×60 row at \
         origin (0,0) via the Percent(1)×Percent(1) path, got {rect:?}. A 200×30 \
         size (cross axis stuck at the child's intrinsic 30) means an over-broad \
         base matched the `full_bleed_child: true` parent and REPLACED the \
         Percent(1) fill with `Auto` + main-axis `flex_grow: 1` — the cross fill \
         (Percent height) was lost because the SelectableRow keeps `align_items: \
         Start`.",
    );
}
