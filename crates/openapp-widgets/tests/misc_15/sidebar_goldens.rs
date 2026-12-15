//! P3.11 §S8 — Sidebar golden images at 0% / 50% / 100% expansion.
//!
//! Three goldens committed at
//! `crates/openapp-widgets/tests/goldens/sidebar_{0pct,50pct,100pct}.png`.
//! Phase 3 INDEX line 992 binds MAE ≤ 0.03 (we use the Phase-1 button-
//! goldens threshold of 0.01 — tighter, which is fine: tight thresholds
//! catch regressions earlier; the spec is a CEILING not a floor).
//!
//! Captures are produced via the __test-support accessor
//! [`Sidebar::__p3_11_set_animated_width`] which deterministically pins
//! the rendered width to the desired expansion percentage (0 / 120 /
//! 240 — half of 240 = 120). Driving `Runtime::advance_animations` for
//! exactly `duration / 2` ticks would be fragile under tick
//! granularity + the default `EaseInOut` curve (half-elapsed-time
//! produces `lerp(0, target, 0.5)` only under `Linear`); the
//! __test-support accessor bypasses both issues per card §S8 / Pitfall 5.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_paint::test_support::golden::{assert_painted_goldens, GoldenMode};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::{Signal, SignalScope};
use openapp_widgets::{sidebar, Sidebar};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────

fn on_main<R, F>(f: F) -> R
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    openapp_widgets_testkit::on_main(move || openapp_widget::build_arena::paint_build(f))
}

// ─── Minimal-content leaf widget ──────────────────────────────────────

/// Empty leaf widget for use as Sidebar content in golden captures.
/// Reports `Size::default()` from `layout`; paints nothing. Keeps the
/// goldens focused on the Sidebar chrome (background + handle) rather
/// than baking content-rendering into the golden surface.
struct EmptyLeaf;

impl openapp_widget::Renderable for EmptyLeaf {
    fn paint(
        &self,
        _ctx: &mut openapp_widget::PaintCtx<'_>,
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

// ─── Surface dimensions ───────────────────────────────────────────────

// 400×300 window with a 240px max Sidebar, per card §S8 documented
// dimensions: "big enough that resize-handle is rendered + content is
// visible; small enough that the golden PNG isn't bloat."
const SURFACE_W: i32 = 400;
const SURFACE_H: i32 = 300;
const SIDEBAR_BOUNDS: openapp_geo::space::Rect<openapp_geo::space::Committed> =
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: 400.0,
            height: 300.0,
        },
    };
const TARGET_WIDTH: f32 = 240.0;

// ─── Render harness ───────────────────────────────────────────────────

/// Paint `sb` over a white backdrop for golden comparison.
fn paint_into(painter: &mut dyn Painter, sb: &Sidebar<EmptyLeaf>) {
    // Clear to white so empty regions are deterministic.
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
        },
        &Paint::Solid(Color::rgb(0xFF, 0xFF, 0xFF)),
    );

    openapp_widgets_testkit::paint_prepared_fixture(
        (
            sb,
            SIDEBAR_BOUNDS,
            &openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light()),
        ),
        painter,
    );
}

// ─── G1 — collapsed (0% expansion) ────────────────────────────────────

/// Sidebar at 0% expansion — visible=false; rendered width = 0; no
/// pixels drawn for the sidebar region (background fill / handle).
/// The golden is functionally a plain white surface (the bg-fill
/// short-circuit at `paint`'s `rendered_width <= 0.0` arm).
#[test]
fn golden_sidebar_collapsed_0pct_expansion() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let scope = SignalScope::new();
        scope.run(|| {
            let visible = Signal::<bool>::new(false);
            let width = Signal::<f32>::new(TARGET_WIDTH);
            let sb = openapp_widget::build_arena::paint_build(|| {
                sidebar(EmptyLeaf)
                    .visible(visible)
                    .resizable_width(width)
                    .resizable(true)
            });
            // Pin animated width to 0 deterministically.
            sb.__p3_11_set_animated_width(0.0);

            assert_painted_goldens(
                "sidebar_0pct",
                (SURFACE_W as u32, SURFACE_H as u32),
                GoldenMode::LocalChange,
                |p| paint_into(p, &sb),
            )
            .expect("sidebar_0pct golden");
        });
    });
}

// ─── G2 — midpoint (50% expansion) ────────────────────────────────────

/// Sidebar at 50% expansion — rendered width = 120 (half of 240).
/// Shows the sidebar chrome + handle indicator at the midpoint of an
/// expand animation. Uses the __test-support accessor to pin the width
/// deterministically per card §S8 / Pitfall 5 (driving
/// `advance_animations` for `duration/2` worth of ticks is fragile
/// under EaseInOut + 16ms tick granularity).
#[test]
fn golden_sidebar_midpoint_50pct_expansion() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let scope = SignalScope::new();
        scope.run(|| {
            let visible = Signal::<bool>::new(true);
            let width = Signal::<f32>::new(TARGET_WIDTH);
            let sb = openapp_widget::build_arena::paint_build(|| {
                sidebar(EmptyLeaf)
                    .visible(visible)
                    .resizable_width(width)
                    .resizable(true)
            });
            // Pin animated width to half-target.
            sb.__p3_11_set_animated_width(TARGET_WIDTH / 2.0);

            assert_painted_goldens(
                "sidebar_50pct",
                (SURFACE_W as u32, SURFACE_H as u32),
                GoldenMode::LocalChange,
                |p| paint_into(p, &sb),
            )
            .expect("sidebar_50pct golden");
        });
    });
}

// ─── G3 — fully expanded (100% expansion) ─────────────────────────────

/// Sidebar at 100% expansion — rendered width = 240. The visible
/// sidebar chrome + handle indicator at the right edge.
#[test]
fn golden_sidebar_fully_expanded_100pct_expansion() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let scope = SignalScope::new();
        scope.run(|| {
            let visible = Signal::<bool>::new(true);
            let width = Signal::<f32>::new(TARGET_WIDTH);
            let sb = sidebar(EmptyLeaf)
                .visible(visible)
                .resizable_width(width)
                .resizable(true);
            // Pin animated width to full target.
            sb.__p3_11_set_animated_width(TARGET_WIDTH);

            assert_painted_goldens(
                "sidebar_100pct",
                (SURFACE_W as u32, SURFACE_H as u32),
                GoldenMode::LocalChange,
                |p| paint_into(p, &sb),
            )
            .expect("sidebar_100pct golden");
        });
    });
}
