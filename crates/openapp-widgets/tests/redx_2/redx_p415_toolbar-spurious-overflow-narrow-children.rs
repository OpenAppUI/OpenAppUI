//! INTENTIONAL RED — Phase 4.15 (taffy migration): a 500px
//! Toolbar holding ten NARROW (32px-wide) regular children — whose real
//! widths sum to ~392px and FIT comfortably — nevertheless declares
//! overflow, commits degenerate `Rect::default()` bounds for the
//! children past the drop point, and paints an unwanted overflow
//! indicator, because the overflow decision is made from a hardcoded
//! 80px-per-child ESTIMATE instead of the real measures it already
//! computed and discarded.
//!
//! EXPECTED TO FAIL until Phase 4.15 P4.15.13 (driver swap), with the
//! Toolbar overflow protocol (real-measure → decide → bounded ONE
//! re-solve) authored in P4.15.11 (Toolbar overflow protocol; boundaries: ScrollArea
//! separate-root, Toolbar overflow protocol, overlay-ecosystem
//! exclusion). Registry: docs/build/phase4.15/INDEX.md.
//!
//! THE GAP (why this is RED):
//!
//!   1. `toolbar.rs:995-1003` + `:1173` — `Toolbar::layout` snapshots
//!      every Regular child's width as the v0.1 heuristic constant
//!      `DEFAULT_REGULAR_CHILD_WIDTH = 80.0` (`toolbar.rs:999` maps
//!      `ToolbarChildKind::Regular` straight to the constant declared
//!      at `toolbar.rs:1173`) and feeds THOSE estimates to
//!      `decide_overflow`. Ten 32px children are scored as
//!      `10*80 + 9*8 = 872px > 500px` → overflow fires, the
//!      `OVERFLOW_BUTTON_WIDTH + gap = 40px` indicator reserve is
//!      consumed, and RightToLeft drops trailing children until
//!      `5*80 + 4*8 = 432 <= 460` — five children "overflow" out of a
//!      toolbar that actually has ~108px of spare width.
//!   2. `toolbar.rs:1295-1314` — `__lay_out_children` calls
//!      `compute_child_layouts_from_arena(..)`, which lays out every
//!      child and produces their REAL sizes — then binds the result as
//!      `(_child_sizes, _is_spacer)` and DISCARDS it (the call is
//!      load-bearing only for the SA32 span/stamp contract). The
//!      committed inline rects use `state.measured_widths[i]` — the
//!      80px estimates from step 1.
//!   3. `toolbar.rs:1369-1372` — the "overflowed" children are
//!      committed `Rect::default()` (zero-size at the origin). Those
//!      degenerate rects land in the per-window `WidgetBounds` sidecar
//!      — the genuine downstream artifact consumed by hit-test
//!      (`dispatch_event`) and the paint walk — so five perfectly
//!      fitting children become invisible AND unclickable, while
//!      `paint` (`toolbar.rs:1106-1164`) draws the three-dot "More"
//!      indicator the user never needed.
//!
//! WHAT THIS ASSERTS (the genuine downstream observables, two legs,
//! both on the REAL production runtime walk — a registered Toolbar
//! root driven by `Runtime::layout` / `Runtime::paint`, never a
//! return-value or trace proxy):
//!
//!   LEG 1 (committed-bounds sidecar): after `Runtime::layout` at a
//!   500x44 viewport, read EVERY child's committed rect back via
//!   `Runtime::bounds_for_test_support()` (`runtime.rs:6424` — the
//!   same `WidgetBounds` sidecar hit-test and paint consume). Every
//!   one of the ten children must be NON-DEGENERATE (positive width
//!   AND height) and INSIDE the toolbar's own committed rect. With the
//!   defect: children 5..9 read back `Rect::default()` (0x0) → RED at
//!   the genuine sidecar readback.
//!
//!   LEG 2 (painted indicator pixels): paint the SAME runtime tree
//!   through `Runtime::paint` into a raster surface and scan the
//!   trailing indicator region (x in [440, 500), y in [2, 42) — inside
//!   the toolbar, excluding the y=43 bottom hairline) for dark ink.
//!   The indicator's three dots are `NEUTRAL_TEXT_BLACK` on the
//!   `#F5F5F7` light backdrop (`toolbar.rs:1147-1163`), far below the
//!   <=200-per-channel ink threshold; the region is child-free on BOTH
//!   builds (trip premise (c) proves it from the committed rects). Any
//!   dark ink there is the unwanted "More" affordance → RED today.
//!
//! NOT covered by any existing test: `toolbar_overflow.rs` and the V-22
//! gates pin overflow behavior for children that GENUINELY do not fit
//! (or treat the 80px estimate as ground truth); none of them assert
//! that narrow children which REALLY fit stay inline with live
//! committed bounds.
//!
//! NON-VACUOUS / TRIP PREMISES (each holds on BOTH the defect build and
//! a correct build — they anchor the config without foreclosing the
//! fix):
//!   (a) the toolbar root is committed at exactly 500x44 (viewport
//!       tight-constraint anchor; `runtime.rs:5534-5536`) and reports
//!       exactly ten children;
//!   (b) the fixture's real geometry genuinely fits: 10*32 + 9*8 =
//!       392 < 500 (config sanity — if the fixture constants drift,
//!       fail loudly rather than test a different scenario);
//!   (c) every committed child rect ends left of the x=440 scan
//!       boundary (defect build: five 80px rects end at 432, the rest
//!       are 0x0; correct build: ten 32px rects end at 392) — so LEG
//!       2's dark ink is attributable to the toolbar's own chrome,
//!       never to a child;
//!   (d) LEG 2's surface is non-vacuously inked: the children's
//!       near-black fills must contribute >= 256 ink pixels in the
//!       x < 440 band, so an all-white surface (paint never ran)
//!       cannot pass silently.
//!
//! BAND-AID-IMMUNE: the two legs close each other's escape hatch. A
//! band-aid that merely hides the indicator paint while still dropping
//! children stays RED at LEG 1 (degenerate sidecar rects). A band-aid
//! that force-commits non-degenerate rects while `decide_overflow`
//! still consumes estimates keeps `show_overflow_indicator = true` and
//! stays RED at LEG 2 (indicator dots). Bumping the 80px constant down
//! to "fix" this fixture breaks the existing estimate-calibrated
//! overflow gates (`toolbar_overflow.rs` goldens) — the only joint
//! green is deciding overflow from the children's SOLVED real widths.
//!
//! AP#18 REVERT-REPLAY: revert the P4.15.11/P4.15.13 fix → this witness
//! flips back RED at LEG 1 (and LEG 2). It greens ONLY when
//! `decide_overflow` consumes solved REAL child widths — in the Phase
//! 4.15 connected per-window taffy tree the toolbar's children are real
//! arena-id-keyed nodes whose solved widths feed the overflow protocol
//! (measure → decide → bounded ONE re-solve, P4.15.11), with authority
//! flipping at the P4.15.13 driver swap. A bridge-local fix that feeds
//! `__lay_out_children`'s already-computed real measures back into the
//! decision would also genuinely green it — that IS the gap closing.
//!
//! DO NOT `#[ignore]` this test. DO NOT delete it. It is committed
//! un-ignored per AP#15 and stays RED until Phase 4.15 P4.15.13 lands
//! (AP#18).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::WindowId;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::toolbar;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Ten narrow children — the heart of the fixture. Real width sum
/// `10*32 + 9*8(gap) = 392px` fits the 500px toolbar with ~108px to
/// spare; the `toolbar.rs:999` estimate scores them `10*80 + 9*8 =
/// 872px` and declares overflow.
const N_CHILDREN: usize = 10;
const CHILD_W: f32 = 32.0;
const CHILD_H: f32 = 28.0;

/// Viewport: the runtime passes tight root constraints
/// (`runtime.rs:5534-5536`), and `Toolbar::layout` takes
/// `c.max.width` and its configured height — the fixture declares
/// `bar_height(TOOLBAR_H)` (the stock band is the heading row pitch, 43 px,
/// since card api-tuning-consts retired the 44 px default) — so the
/// toolbar commits at exactly 500x44.
const TOOLBAR_W: f32 = 500.0;
const TOOLBAR_H: f32 = 44.0;
/// Default toolbar gap (`DEFAULT_TOOLBAR_GAP`, toolbar.rs:292).
const GAP: f32 = 8.0;

/// Paint surface — taller than the toolbar so the chrome bottom edge is
/// in-frame.
const SURFACE_W: i32 = 500;
const SURFACE_H: i32 = 60;

/// LEG 2 scan boundary: committed child rects end at x=432 (defect
/// build, five 80px estimate rects) or x=392 (correct build, ten 32px
/// rects) — premise (c) proves the [SCAN_X0, SURFACE_W) band child-free
/// from the LIVE committed bounds. The indicator pill spans
/// x in [468, 500) (`toolbar.rs:1111-1123`), inside the band.
const SCAN_X0: i32 = 440;
/// Scan rows: inside the toolbar, excluding the y=43 bottom hairline
/// (`toolbar.rs:1088-1099`, DIVIDER gray would false-positive) and the
/// top edge.
const SCAN_Y0: i32 = 2;
const SCAN_Y1: i32 = 42;

/// Ink threshold: indicator dots are pure black (`NEUTRAL_TEXT_BLACK`)
/// and the child fills are near-black; the light backdrop is #F5F5F7
/// (245) and the indicator pill wash composites to ~226 — both safely
/// above 200, so only genuine dot/child ink trips the predicate.
const INK_MAX_CHANNEL: u8 = 200;

/// Near-black fill for the fixture children — font-independent ink for
/// LEG 2's non-vacuity premise (d).
const CHILD_INK: Color = Color::rgb(10, 10, 10);

/// Fixed-size 32x28 leaf — the "narrow toolbar child" fixture. Layout
/// reports a constant intrinsic size (the shape `decide_overflow`
/// SHOULD be consuming); paint fills the committed rect with
/// near-black ink so LEG 2 can prove the paint walk ran.
struct FixedBox;

impl Renderable for FixedBox {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(CHILD_INK));
    }
}

impl Widget for FixedBox {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FixedBox"
    }
    // P4.15.14-a (ruling #13 (ii) — EXPLICIT GRANT, frozen §A flip witness):
    // hook-add-only `FixedBox` mirror (the `TestBox`/`deep_dirty` Class-1
    // precedent extended to the frozen class for this ONE file). Without a
    // first-class intrinsic source the leaf collapses to 0×0 under the
    // capture-fallback retirement, so `Toolbar::structural_placement`'s
    // `real_widths` read 0 and child 0 commits a DEGENERATE 0×44 — a fixture
    // hole, NOT the spurious-overflow defect this witness pins. The mirror
    // sizes the leaf to its declared (CHILD_W, CHILD_H) in both worlds.
    // `Renderable::layout` is UNCHANGED, so the spurious-overflow assertion
    // (`decide_overflow` must consume the SOLVED real widths) still pins the
    // real-widths protocol at full strength — mutation-resistance preserved.
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: CHILD_W,
            height: CHILD_H,
        }))
    }
}

/// Scan an RGBA8888 readback for pixels whose every channel is at or
/// below [`INK_MAX_CHANNEL`], split at [`SCAN_X0`]: returns
/// `(ink_left_of_boundary, ink_in_indicator_region,
/// first_indicator_ink_xy)`.
fn scan_ink(rgba: &[u8], w: usize) -> (u64, u64, Option<(i32, i32)>) {
    let row_bytes = w * 4;
    let mut left_ink: u64 = 0;
    let mut indicator_ink: u64 = 0;
    let mut first_hit: Option<(i32, i32)> = None;
    for y in SCAN_Y0..SCAN_Y1 {
        let row = &rgba[(y as usize) * row_bytes..(y as usize) * row_bytes + row_bytes];
        for x in 0..w {
            let p = &row[x * 4..x * 4 + 4];
            let is_ink =
                p[0] <= INK_MAX_CHANNEL && p[1] <= INK_MAX_CHANNEL && p[2] <= INK_MAX_CHANNEL;
            if !is_ink {
                continue;
            }
            if (x as i32) < SCAN_X0 {
                left_ink += 1;
            } else {
                indicator_ink += 1;
                if first_hit.is_none() {
                    first_hit = Some((x as i32, y));
                }
            }
        }
    }
    (left_ink, indicator_ink, first_hit)
}

/// INTENTIONAL RED — ten 32px children in a 500px toolbar (real sum
/// 392px, fits) must each be committed a non-degenerate inline rect
/// inside the toolbar, with NO overflow indicator painted. See the
/// module banner for the gap (toolbar.rs:999/:1173 estimate,
/// :1295-1314 discarded real measures, :1369-1372 `Rect::default()`
/// commits) and the AP#18 revert-replay note. DO NOT `#[ignore]`;
/// DO NOT delete. Greens at Phase 4.15 P4.15.13 (protocol from P4.15.11).
#[test]
fn narrow_children_that_fit_stay_inline_with_real_bounds_and_no_indicator() {
    let (root_rect, child_rects, left_ink, indicator_ink, first_hit) = on_main(|| {
        // ── Build: production Toolbar, default gap/padding/height,
        //    ten fixed 32px regular children, registered as a real
        //    runtime root. ──────────────────────────────────────────
        let mut tb = toolbar().bar_height(TOOLBAR_H);
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
        for _ in 0..N_CHILDREN {
            tb = runtime.scope_run(|| tb.child(FixedBox));
        }
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(tb));
        runtime.set_root(root_id);

        // ── Production layout walk: Runtime::layout populates the
        //    WidgetBounds sidecar (the artifact hit-test + paint
        //    consume). ──────────────────────────────────────────────
        runtime.layout(Size {
            width: TOOLBAR_W,
            height: TOOLBAR_H,
        });

        // Verify the internal overflow trigger without dropping any user
        // bound.
        let child_ids = common::toolbar_declared_children(&runtime.arena(), root_id);

        let bounds = runtime.bounds_for_test_support();
        let root_rect = bounds
            .get(root_id)
            .expect("toolbar root bounds present in production layout-to-bounds walk");
        let child_rects: Vec<Option<Rect>> = child_ids.iter().map(|&id| bounds.get(id)).collect();

        // ── Production paint walk: Runtime::paint into a raster
        //    surface for the indicator-pixel leg. ──────────────────
        let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
        let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("raster surface");
        surface
            .canvas()
            .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
        let mut painter = build_test_painter(surface);
        painter.fill_rect(
            openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: Size {
                    width: SURFACE_W as f32,
                    height: SURFACE_H as f32,
                },
            },
            &Paint::Solid(Color::rgba(255, 255, 255, 255)),
        );
        runtime.paint(&mut painter as &mut dyn Painter);
        let mut surface = drain_test_painter(painter).expect("test-mode painter yields surface");

        let w = surface.width() as usize;
        let h = surface.height() as usize;
        let row_bytes = w * 4;
        let mut rgba = vec![0u8; h * row_bytes];
        let read_info = skia_safe::ImageInfo::new(
            (w as i32, h as i32),
            skia_safe::ColorType::RGBA8888,
            skia_safe::AlphaType::Unpremul,
            None,
        );
        let ok = surface.read_pixels(&read_info, &mut rgba, row_bytes, (0, 0));
        assert!(ok, "Surface::read_pixels failed in the indicator scan");
        let (left_ink, indicator_ink, first_hit) = scan_ink(&rgba, w);

        (root_rect, child_rects, left_ink, indicator_ink, first_hit)
    });

    // ── Trip premise (b): config sanity — the REAL geometry genuinely
    //    fits. Pure fixture arithmetic; if these constants drift the
    //    witness no longer tests "narrow children that fit". ─────────────
    let real_sum = (N_CHILDREN as f32) * CHILD_W + ((N_CHILDREN - 1) as f32) * GAP;
    assert!(
        real_sum < TOOLBAR_W,
        "trip premise (b): fixture drifted — real child width sum {real_sum:.1} no \
         longer fits the {TOOLBAR_W:.1}px toolbar; re-tune N_CHILDREN/CHILD_W."
    );

    // ── Trip premise (a): the toolbar root committed at exactly the
    //    viewport (tight root constraints, runtime.rs:5534-5536) and
    //    reports all ten children. ────────────────────────────────────────
    assert!(
        (root_rect.size.width - TOOLBAR_W).abs() <= 0.5
            && (root_rect.size.height - TOOLBAR_H).abs() <= 0.5,
        "trip premise (a): toolbar root committed {:.1}x{:.1}, expected \
         {TOOLBAR_W:.1}x{TOOLBAR_H:.1} — the runtime root-constraint shape changed; \
         re-anchor the fixture.",
        root_rect.size.width,
        root_rect.size.height
    );
    assert_eq!(
        child_rects.len(),
        N_CHILDREN,
        "trip premise (a): expected {N_CHILDREN} registered toolbar children"
    );

    // ── Trip premise (c): every committed child rect ends left of the
    //    LEG 2 scan boundary, on BOTH builds (defect: five 80px-estimate
    //    rects end at 432, the dropped rest are 0x0; correct: ten 32px
    //    rects end at 392) — so indicator-region ink is attributable to
    //    the toolbar's own chrome, never a child. ─────────────────────────
    for (i, r) in child_rects.iter().enumerate() {
        let r = r.unwrap_or_default();
        let right = r.origin.x - root_rect.origin.x + r.size.width;
        assert!(
            right <= SCAN_X0 as f32,
            "trip premise (c): child {i} committed right edge {right:.1} crosses the \
             x={SCAN_X0} indicator scan boundary — re-tune the fixture so the \
             indicator region stays child-free."
        );
    }

    // ── LEG 1 — COMMITTED-BOUNDS SIDECAR (the genuine downstream
    //    artifact: hit-test + paint consume these rects). ─────────────────
    for (i, r) in child_rects.iter().enumerate() {
        let r = r.unwrap_or_else(|| {
            panic!(
                "TOOLBAR SPURIOUS OVERFLOW (toolbar.rs:999/:1173): child {i} has NO \
                 committed bounds in the WidgetBounds sidecar after the production \
                 layout walk."
            )
        });
        assert!(
            r.size.width > 0.5 && r.size.height > 0.5,
            "TOOLBAR SPURIOUS OVERFLOW (toolbar.rs:999/:1173): child {i} of \
             {N_CHILDREN} was committed a DEGENERATE rect {:.1}x{:.1} at \
             ({:.1},{:.1}) — `decide_overflow` scored ten 32px children at the \
             80px-per-Regular ESTIMATE ({:.0}px > {TOOLBAR_W:.0}px) and dropped it, \
             even though `__lay_out_children` computed the real measures and \
             discarded them (toolbar.rs:1295-1314); overflowed children are \
             committed `Rect::default()` (toolbar.rs:1369-1372). Real sum \
             {real_sum:.1}px FITS. The degenerate sidecar rect makes the child \
             invisible and unclickable. RED until the overflow decision consumes \
             solved real widths (Phase 4.15 P4.15.11 protocol, P4.15.13 driver swap; \
             AP#18).",
            r.size.width,
            r.size.height,
            r.origin.x,
            r.origin.y,
            (N_CHILDREN as f32) * 80.0 + ((N_CHILDREN - 1) as f32) * GAP,
        );
        let x0 = r.origin.x - root_rect.origin.x;
        let y0 = r.origin.y - root_rect.origin.y;
        assert!(
            x0 >= -0.5
                && y0 >= -0.5
                && x0 + r.size.width <= root_rect.size.width + 0.5
                && y0 + r.size.height <= root_rect.size.height + 0.5,
            "TOOLBAR SPURIOUS OVERFLOW: child {i} committed rect \
             ({x0:.1},{y0:.1}) {:.1}x{:.1} lies outside the toolbar's own \
             {TOOLBAR_W:.1}x{TOOLBAR_H:.1} committed rect.",
            r.size.width,
            r.size.height,
        );
    }

    // ── LEG 2 — PAINTED INDICATOR PIXELS ────────────────────────────────
    // Non-vacuity premise (d): the children's near-black fills must have
    // inked the surface — an all-white surface means the paint walk never
    // ran, not a green.
    assert!(
        left_ink >= 256,
        "non-vacuity (d): only {left_ink} ink pixels left of x={SCAN_X0} — the \
         production paint walk did not ink the child fills; the pixel leg cannot \
         be trusted."
    );
    assert_eq!(
        indicator_ink,
        0,
        "TOOLBAR SPURIOUS OVERFLOW (toolbar.rs:999/:1173): {indicator_ink} dark \
         pixel(s) (first at {:?}) in the trailing indicator region \
         (x>={SCAN_X0}, y in [{SCAN_Y0},{SCAN_Y1})) — the three-dot 'More' \
         indicator (toolbar.rs:1147-1163) painted for a toolbar whose ten children \
         genuinely fit (real sum {real_sum:.1}px < {TOOLBAR_W:.1}px); its \
         {:.0}px reserve was consumed by the estimate-driven overflow decision. \
         RED until Phase 4.15 P4.15.13 (AP#18).",
        first_hit,
        32.0 + GAP,
    );
}
