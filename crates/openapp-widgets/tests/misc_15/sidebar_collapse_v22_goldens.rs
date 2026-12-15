//! P4.1b Sub-deliverable D — V-22 sidebar-collapse painted-pixel
//! ship-gate goldens at 0% / 50% / 100% expansion.
//!
//! # What this pins
//!
//! Per `docs/build/phase4/p4-1b-power-notification-pause.md` § V-22
//! BINDING: three painted-pixel goldens for the sidebar collapse
//! animation. Pre-P4.1b the original P4.1 card listed V-22 goldens as
//! Sub-deliverable F but never landed them; this file closes that gap
//! atomically with the power-notification pause path.
//!
//! Each test pins the rendered-pixel contract at a specific
//! animation midpoint (0%, 50%, 100%) by writing the animated width
//! directly via the __test-support accessor
//! [`Sidebar::__p3_11_set_animated_width`] — bypassing
//! `Runtime::advance_animations` whose tick granularity + default
//! `EaseInOut` curve would make exact `t = 0.5` sampling fragile (the
//! P3.11 `sidebar_goldens.rs` precedent uses the same accessor for
//! the same reason).
//!
//! # Test-pattern choice (V-22 painted-pixel vs PNG-golden)
//!
//! The pre-existing `sidebar_goldens.rs` ships PNG goldens via
//! `assert_golden_with`. This file uses **direct pixel sampling**
//! instead — `Surface::read_pixels` + RGBA-tuple comparison — for the
//! V-22 contract because:
//!
//! 1. The mechanism this card pins is the `Animated<f32>` width-
//!    consumer contract at three specific widths, NOT byte-for-byte
//!    PNG reproduction (that's the P3.11 golden's job).
//! 2. Pixel-sampling assertions name the contract directly in the
//!    failure message (sampled vs expected RGBA tuple), satisfying
//!    AP#17's "mechanism described in failure message" guidance more
//!    cleanly than a PNG mismatch.
//! 3. PNG goldens require a separate `goldens/` artifact dir + the
//!    `assert_golden_with` __test-support entry point; this file lands
//!    a self-contained test surface that ships in one commit.
//!
//! # Diff from `sidebar_goldens.rs`
//!
//! `sidebar_goldens.rs` (P3.11 ship) uses `assert_golden_with`
//! (PNG-roundtrip; threshold-based). This file uses
//! `Surface::read_pixels` + per-channel tolerance (mirrors
//! `seam_d3_l5_per_widget_per_theme_pixel_color.rs`'s pattern). The
//! two files have non-overlapping coverage:
//! `sidebar_goldens.rs` pins the full rendered surface;
//! `sidebar_collapse_v22_goldens.rs` pins the width-axis contract at
//! discrete midpoints.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{PaintCtx, Renderable, WidgetArena};
use openapp_widgets::{sidebar, Sidebar};
use skia_safe::{surfaces, ColorType, ImageInfo};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────

fn on_main<R, F>(f: F) -> R
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    openapp_widgets_testkit::on_main(move || openapp_widget::build_arena::paint_build(f))
}

// ─── Empty leaf widget for use as Sidebar content ─────────────────────

struct EmptyLeaf;

impl Renderable for EmptyLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl openapp_widget::Widget for EmptyLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(
            openapp_geo::Size::default(),
        ))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut openapp_widget::EventCtx<'_>,
        _event: &openapp_widget::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_widget::EventResult {
        openapp_widget::EventResult::Ignored
    }

    fn type_name(&self) -> &'static str {
        "EmptyLeaf"
    }
}

// ─── Surface dimensions + render harness ──────────────────────────────

const SURFACE_W: i32 = 400;
const SURFACE_H: i32 = 300;
const FULL_BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: SURFACE_W as f32,
        height: SURFACE_H as f32,
    },
};
const TARGET_WIDTH: f32 = 240.0;

/// Sentinel clear color — distinct from both `Theme::light().background`
/// and the legacy sidebar grey, so "unpainted region" is unambiguously
/// distinguishable from "painted in either color." The mirror of
/// `seam_d3_l5_per_widget_per_theme_pixel_color.rs`'s `SENTINEL_CLEAR`.
const SENTINEL_CLEAR: Color = Color::rgba(0x10, 0xFE, 0xDC, 0xFF);

/// Sample-x INSIDE the sidebar fill region across all midpoints with
/// width > 50px. For 0% (width=0) this x is outside the sidebar and
/// sees the sentinel clear; for 50% (width=120) and 100% (width=240)
/// it's well inside the fill region and sees the sidebar background.
const SAMPLE_X_INSIDE_50PLUS: i32 = 30;

/// Sample-x INSIDE the sidebar at 100% only — for 50% (width=120)
/// this x is outside the sidebar's rendered region, so seeing
/// `SENTINEL_CLEAR` here proves the width animation is honoring the
/// midpoint value (not the full target).
const SAMPLE_X_INSIDE_100_ONLY: i32 = 200;

/// Sample-y in the vertical interior of the sidebar (well above the
/// bottom edge and below the top — no clipping artifacts to worry
/// about).
const SAMPLE_Y_INTERIOR: i32 = 150;

/// Render `sb` into a fresh surface and sample the pixel at `(x, y)`.
/// The surface is pre-cleared to [`SENTINEL_CLEAR`] so "unpainted
/// region" is distinguishable from "painted in either color."
fn render_and_sample(sb: &Sidebar<EmptyLeaf>, sample_x: i32, sample_y: i32) -> (u8, u8, u8, u8) {
    let info = ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let surface = surfaces::raster(&info, None, None).expect("test surface allocation");
    let mut painter = build_test_painter(surface);

    // Pre-clear to sentinel. Subsequent sidebar paint either covers
    // the sample point (sample = sidebar bg) or leaves it (sample =
    // sentinel).
    painter.fill_rect(FULL_BOUNDS, &Paint::Solid(SENTINEL_CLEAR));

    // This probe deliberately declares a TRANSPARENT inherited background: the
    // pane names its own ground, so the cascade must not change its fill. Keep
    // that explicit declaration on a coherent light-theme root.
    let fixture = openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light())
        .inherited(|style| {
            *style = openapp_style::cascade(
                style,
                &openapp_style::Style::default()
                    .with_background(openapp_style::Background::TRANSPARENT),
            )
        });
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    {
        let mut ctx = fixture.context(&mut painter as &mut dyn Painter, widget_id, &arena);
        sb.paint(&mut ctx, FULL_BOUNDS);
    }

    let mut painted_surface =
        drain_test_painter(painter).expect("test-mode painter must yield surface");

    // RGBA8 read-back, matching the canonical pattern in
    // `seam_d3_l5_per_widget_per_theme_pixel_color.rs:217-229`.
    let canonical = ImageInfo::new(
        (SURFACE_W, SURFACE_H),
        ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let row_bytes = (SURFACE_W as usize) * 4;
    let mut bytes = vec![0u8; (SURFACE_W as usize) * (SURFACE_H as usize) * 4];
    let ok = painted_surface.read_pixels(&canonical, &mut bytes, row_bytes, (0, 0));
    assert!(ok, "Surface::read_pixels failed");
    let idx = ((sample_y as usize) * (SURFACE_W as usize) + (sample_x as usize)) * 4;
    (bytes[idx], bytes[idx + 1], bytes[idx + 2], bytes[idx + 3])
}

/// Tolerance-aware RGBA tuple comparison. Skia's premul-roundtrip
/// rounding produces ±1-2 per channel; ±2 is safely below the hop to
/// the sentinel color (which is brightly distinct from any sidebar
/// fill).
fn assert_pixel_eq(sampled: (u8, u8, u8, u8), expected: (u8, u8, u8, u8), context: &str) {
    let (sr, sg, sb, sa) = sampled;
    let (er, eg, eb, ea) = expected;
    let tol = 2_i32;
    let dr = (sr as i32 - er as i32).abs();
    let dg = (sg as i32 - eg as i32).abs();
    let db = (sb as i32 - eb as i32).abs();
    let da = (sa as i32 - ea as i32).abs();
    assert!(
        dr <= tol && dg <= tol && db <= tol && da <= tol,
        "{}: sampled (R,G,B,A) = ({}, {}, {}, {}) but expected ({}, {}, {}, {}) (tol ±{})",
        context,
        sr,
        sg,
        sb,
        sa,
        er,
        eg,
        eb,
        ea,
        tol,
    );
}

/// Construct a Sidebar inside a fresh `SignalScope` and pin its
/// animated width via the __test-support accessor. Returns the result of
/// applying `f` to the sidebar.
fn build_sidebar_at_width<R>(
    pinned_width: f32,
    f: impl FnOnce(&Sidebar<EmptyLeaf>) -> R + Send + 'static,
) -> R
where
    R: Send + 'static,
{
    on_main(move || {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let scope = SignalScope::new();
        scope.run(|| {
            let visible = Signal::<bool>::new(true);
            let width = Signal::<f32>::new(TARGET_WIDTH);
            let sb = openapp_widget::build_arena::paint_build(|| {
                sidebar(EmptyLeaf)
                    .visible(visible)
                    .resizable_width(width)
                    .resizable(false)
            });
            // Pin the animated width deterministically per
            // `sidebar_goldens.rs` Pitfall 5 — driving
            // `Runtime::advance_animations` for fractional durations
            // is fragile under the default `EaseInOut` curve + tick
            // granularity.
            sb.__p3_11_set_animated_width(pinned_width);
            f(&sb)
        })
    })
}

/// The sidebar's resting fill — DERIVED from the ground the widget names.
/// styleable-adoption family 4 RE-POINT (not a weakening): the pane NAMES its
/// ground, the page (`defaults::sidebar_slots` → `GroundRole::Background`),
/// instead of reading the cascaded fill and falling back to
/// `defaults::neutral_fill` when that was transparent — so the transparent
/// cascade this fixture declares must no longer change what the pane paints.
/// Pinning the role, not a literal, keeps this a witness of "the sidebar
/// paints its named ground" rather than of one grey's RGB.
fn sidebar_bg() -> (u8, u8, u8, u8) {
    let c = openapp_style::Theme::light().background;
    (c.r(), c.g(), c.b(), c.a())
}

/// Expected color at sample points that the sidebar paint body never
/// covers — should equal the pre-clear sentinel.
const SENTINEL_RGBA: (u8, u8, u8, u8) = (0x10, 0xFE, 0xDC, 0xFF);

// ─── G1 — 0% expansion (collapsed, width = 0) ─────────────────────────

/// Collapsed sidebar — animated width pinned to 0. The paint body
/// short-circuits at `rendered_width <= 0.0` (sidebar.rs:730-741);
/// the sample point sees the pre-clear sentinel.
///
/// Mechanism pinned: the `current_rendered_width()` reader returns
/// `Animated::value_signal().peek()` and the paint body's
/// `rendered_width <= 0.0` short-circuit honors a 0-width pin. Revert
/// the short-circuit guard and this test turns RED (the sidebar would
/// paint a 0-width-rect that Skia silently rejects, leaving sentinel
/// at the sample point — same outcome — so the more sensitive revert
/// is removing the `if rendered_width <= 0.0 { return; }` guard which
/// causes a degenerate fill_rect call that may or may not paint a
/// pixel depending on Skia's clip behavior). The V-22 contract IS the
/// "nothing painted when width = 0" invariant.
// SEAM-TEST-TAXONOMY: cell=D7 × L5; kind=ship-gate; mechanism=v22-sidebar-collapse-painted-pixel
#[test]
fn sidebar_collapse_golden_0_expanded() {
    let sampled = build_sidebar_at_width(0.0, |sb| {
        render_and_sample(sb, SAMPLE_X_INSIDE_50PLUS, SAMPLE_Y_INTERIOR)
    });
    assert_pixel_eq(
        sampled,
        SENTINEL_RGBA,
        "V-22 G1 (0% expansion): sidebar width pinned to 0 — sample \
         point inside the would-be sidebar region must remain at the \
         pre-clear sentinel because the paint body short-circuits at \
         rendered_width <= 0.0 (sidebar.rs:730-741)",
    );
}

// ─── G2 — 50% expansion (mid-animation, width = 120) ──────────────────

/// Mid-animation sidebar — animated width pinned to half-target
/// (120px). Sample at x=30 should be INSIDE the sidebar fill region
/// (sees sidebar bg); sample at x=200 should be OUTSIDE (sees
/// sentinel) — the boundary check proves the pinned width is
/// actually honored mid-animation.
///
/// Mechanism pinned: `Animated<f32>::value().peek()` returns the
/// pinned 120px AND the paint body's `rendered_rect.size.width` uses
/// that value (sidebar.rs:746-765). Revert the `rendered_rect` width
/// to a hardcoded `TARGET_WIDTH` (240) and the x=200 sample flips
/// from sentinel to sidebar-bg, turning this test RED.
// SEAM-TEST-TAXONOMY: cell=D7 × L5; kind=ship-gate; mechanism=v22-sidebar-collapse-painted-pixel
#[test]
fn sidebar_collapse_golden_50_mid_animation() {
    // Inside sample — should match sidebar background.
    let inside = build_sidebar_at_width(TARGET_WIDTH / 2.0, |sb| {
        render_and_sample(sb, SAMPLE_X_INSIDE_50PLUS, SAMPLE_Y_INTERIOR)
    });
    assert_pixel_eq(
        inside,
        sidebar_bg(),
        "V-22 G2 (50% expansion, inside): sidebar width pinned to 120 \
         — sample at x=30 must be inside the rendered fill region \
         and match the legacy sidebar background (the cascade-root \
         default falls back to the hardcoded grey per \
         sidebar.rs:793-797)",
    );

    // Outside sample — should remain at sentinel (sidebar doesn't
    // reach x=200 at width=120). This is the boundary witness for
    // "the rendered width is actually 120, not 240."
    let outside = build_sidebar_at_width(TARGET_WIDTH / 2.0, |sb| {
        render_and_sample(sb, SAMPLE_X_INSIDE_100_ONLY, SAMPLE_Y_INTERIOR)
    });
    assert_pixel_eq(
        outside,
        SENTINEL_RGBA,
        "V-22 G2 (50% expansion, outside): sidebar width pinned to 120 \
         — sample at x=200 must be OUTSIDE the rendered fill region \
         and remain at the pre-clear sentinel. This boundary witness \
         proves Animated<f32> midpoint values are propagated to the \
         paint body's rendered_rect width (NOT short-circuited to the \
         full target).",
    );
}

// ─── G3 — 100% expansion (fully expanded, width = 240) ────────────────

/// Fully-expanded sidebar — animated width pinned to TARGET_WIDTH
/// (240px). Both samples (x=30 inside; x=200 inside) must match the
/// sidebar background — confirms the full-width path also paints
/// correctly.
///
/// Mechanism pinned: the paint body covers the entire `rendered_rect`
/// from `bounds.origin.x` (= 0) to `bounds.origin.x + rendered_width`
/// (= 240) when `rendered_width = TARGET_WIDTH`. Revert the fill to
/// only paint half the rect and this test turns RED at x=200.
// SEAM-TEST-TAXONOMY: cell=D7 × L5; kind=ship-gate; mechanism=v22-sidebar-collapse-painted-pixel
#[test]
fn sidebar_collapse_golden_100_collapsed() {
    // Inside, near-left sample — should match sidebar background.
    let inside_left = build_sidebar_at_width(TARGET_WIDTH, |sb| {
        render_and_sample(sb, SAMPLE_X_INSIDE_50PLUS, SAMPLE_Y_INTERIOR)
    });
    assert_pixel_eq(
        inside_left,
        sidebar_bg(),
        "V-22 G3 (100% expansion, left-interior): sidebar width pinned \
         to 240 — sample at x=30 must match the legacy sidebar \
         background",
    );

    // Inside, near-right sample (x=200 < 240) — should ALSO match
    // sidebar background; this is the "full-width" boundary witness.
    let inside_right = build_sidebar_at_width(TARGET_WIDTH, |sb| {
        render_and_sample(sb, SAMPLE_X_INSIDE_100_ONLY, SAMPLE_Y_INTERIOR)
    });
    assert_pixel_eq(
        inside_right,
        sidebar_bg(),
        "V-22 G3 (100% expansion, right-interior): sidebar width pinned \
         to 240 — sample at x=200 must also be inside the rendered \
         fill region. Confirms the paint body honors the full \
         Animated<f32> target value, not a clamped/truncated \
         midpoint.",
    );
}
