//! ===========================================================================
//! **`LayoutStyle::aspect_ratio` reaches the solve — and a degenerate ratio
//! is no ratio.**
//! ===========================================================================
//!
//! Card `icon-aspect-size`. The layout-box contribution carries a preferred
//! aspect ratio (width ÷ height, CSS `aspect-ratio`) that the reconciler maps
//! onto the taffy node, so the engine derives an axis the widget left open.
//! Hardened: a non-finite or non-positive ratio resolves to NO ratio — the
//! node lays out exactly as if the field were `None`, never at a NaN, zero or
//! infinite derived extent. Finite is not enough: a ratio of
//! `f32::MIN_POSITIVE` derived an INFINITE height from a declared 80 width, so
//! a ratio outside `1e-6 ..= 1e6` is degenerate too.
//!
//! Observed through the real pipeline (`WidgetApp` → `HeadlessHarness`): a
//! test leaf declares `width: 80` and measures `80 × 30`; its committed box is
//! the observable. With ratio 2 the engine derives a 40 height; with every
//! degenerate ratio it keeps the measured 30.
//!
//! RED before the card: does not compile — `LayoutStyle` has no
//! `aspect_ratio` field. With only the finite / positive filter, the extreme
//! arm committed `80 × inf`.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{Rect, Size};
use openapp_layout::AlignItems;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::{Dimension, Theme};
use openapp_widget::{LayoutStyle, PaintCtx, Renderable, Runtime, Widget, WidgetApp};
use openapp_widgets::column;

use crate::common::on_main;

const WIN: Size = Size {
    width: 240.0,
    height: 200.0,
};

/// The leaf's measured (content) size.
const MEASURED: Size = Size {
    width: 80.0,
    height: 30.0,
};

/// A leaf that declares `width: 80` and the given ratio, and measures 80 × 30.
struct RatioLeaf {
    ratio: Option<f32>,
}

impl Renderable for RatioLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for RatioLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "RatioLeaf"
    }
    fn layout_style(&self) -> LayoutStyle {
        {
            let mut v = LayoutStyle::default();
            v.width = Some(Dimension::Px(MEASURED.width));
            v.aspect_ratio = self.ratio;
            v
        }
    }
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let size = { MEASURED };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

fn leaf_box(ratio: Option<f32>) -> Rect {
    let app = WidgetApp::new(move || {
        WidgetApp::root(column().align(AlignItems::Start).child(RatioLeaf { ratio }))
    })
    .theme(Signal::new(Theme::light()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let id = {
        let rt: &Runtime = h.app().runtime(WindowId::MAIN).expect("main runtime");
        let arena = rt.arena();
        let mut stack = vec![rt.root().expect("runtime has a root")];
        let mut found = None;
        while let Some(id) = stack.pop() {
            if let Some(w) = arena.get(id) {
                if w.type_name() == "RatioLeaf" {
                    found = Some(id);
                    break;
                }
                let mut ch = Vec::new();
                w.children(&mut ch);
                stack.extend(ch);
            }
        }
        found.expect("the RatioLeaf in the live arena")
    };
    h.widget_bounds(id).expect("committed bounds")
}

/// Discriminator: a valid ratio reaches the solve and derives the height.
#[test]
fn a_valid_ratio_derives_the_open_axis() {
    on_main(|| {
        let b = leaf_box(Some(2.0));
        assert_eq!(
            b.size,
            Size {
                width: 80.0,
                height: 40.0
            },
            "ratio 2 on a declared 80 width derives a 40 height"
        );
    });
}

/// A degenerate ratio — non-finite, `<= 0`, or outside `1e-6 ..= 1e6` — lays
/// out exactly like no ratio at all.
#[test]
fn a_degenerate_ratio_is_no_ratio() {
    on_main(|| {
        let none = leaf_box(None);
        assert_eq!(none.size, MEASURED, "no ratio: the measured size");
        for bad in [
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            0.0,
            -0.0,
            -2.0,
            f32::MIN_POSITIVE,
            1e7,
        ] {
            let b = leaf_box(Some(bad));
            assert_eq!(
                b.size, MEASURED,
                "aspect_ratio {bad:?} must resolve to no ratio, got {:?}",
                b.size
            );
        }
    });
}

/// A finite ratio at or beyond the band edges never commits a non-finite
/// box: in-band edges derive a finite axis, out-of-band ratios are no ratio.
#[test]
fn an_extreme_ratio_commits_a_finite_box() {
    on_main(|| {
        for extreme in [f32::MIN_POSITIVE, 1e-30, 1e-6, 1e6, 1e30, f32::MAX] {
            let b = leaf_box(Some(extreme));
            assert!(
                b.size.width.is_finite()
                    && b.size.height.is_finite()
                    && b.origin.x.is_finite()
                    && b.origin.y.is_finite(),
                "aspect_ratio {extreme:e} committed a non-finite box {b:?}"
            );
        }
    });
}
