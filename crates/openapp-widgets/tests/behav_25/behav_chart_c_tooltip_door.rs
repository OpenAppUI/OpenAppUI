//! **Chart heat, lane C — the tooltip door takes an anchor and a style.**
//!
//! `MountCtx::declare_tooltip(TooltipDecl::new(text).anchor(rect).style(part))`
//! is generic (any widget; the chart anchors its bubble at the hovered MARK and
//! styles it with its `tooltip_style` part):
//!
//! * with an anchor, the bubble hangs under the ANCHOR, not under the node;
//! * the anchor is a signal: moving it moves a shown bubble;
//! * without an anchor, the bubble hangs under the node (the plain door);
//! * the declared part's fill reaches the pixels, over the overlay's own.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::time::Duration;

use openapp_geo::space::{Local, Rect as LocalRect};
use openapp_geo::{Point, Rect, Size};
use openapp_paint::Color;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{input_recipe, Modifiers};
use openapp_signals::Signal;
use openapp_widget::{
    InkSurfaceStyle, OverlayOrigin, PaintCtx, Renderable, TooltipDecl, Widget, WidgetApp,
};
use openapp_widgets::{column, TooltipOverlay};

use crate::common::on_main;

const WIN: Size = Size {
    width: 400.0,
    height: 300.0,
};
const TEXT: &str = "Chart lane C door probe";
/// Off-palette sentinel fill for the declared part.
const SENTINEL: Color = Color::rgb(0x12, 0xE4, 0x7B);

/// A 240 × 160 node that declares a tooltip through the door under test.
struct Probe {
    anchor: Option<Signal<Option<LocalRect<Local>>>>,
    style: Option<InkSurfaceStyle>,
}
impl Renderable for Probe {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Probe {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 240.0,
            height: 160.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "ChartTooltipDoorProbe"
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        let mut decl = TooltipDecl::new(TEXT.to_string());
        if let Some(anchor) = &self.anchor {
            decl = decl.anchor(anchor.read_only());
        }
        if let Some(style) = &self.style {
            decl = decl.style(style.clone());
        }
        mount.declare_tooltip(decl);
    }
}

struct Shown {
    h: HeadlessHarness<WidgetApp>,
    node: Rect,
}

/// Mount the probe with the tooltip overlay, hover its centre and let the dwell pass.
fn shown(
    anchor: Option<Signal<Option<LocalRect<Local>>>>,
    style: Option<InkSurfaceStyle>,
) -> Shown {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    let app = WidgetApp::new(move || {
        WidgetApp::root(column().child(Probe {
            anchor: anchor.clone(),
            style: style.clone(),
        }))
    });
    let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
        .unpainted()
        .install(app);
    let window = h.app().primary_window();
    h.app_mut()
        .install_detached(window, OverlayOrigin::Window, TooltipOverlay::new);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let node = {
        let app = h.app();
        let runtime = app.runtime(app.primary_window()).expect("runtime");
        let ids: Vec<_> = runtime
            .bounds_snapshot_for_test()
            .into_iter()
            .filter(|(id, _)| {
                runtime
                    .arena()
                    .get(*id)
                    .is_some_and(|w| w.type_name() == "ChartTooltipDoorProbe")
            })
            .map(|(id, _)| id)
            .collect();
        assert_eq!(ids.len(), 1, "one probe");
        h.widget_bounds(ids[0]).expect("probe bounds")
    };
    let centre = Point::new(
        node.origin.x + node.size.width / 2.0,
        node.origin.y + node.size.height / 2.0,
    );
    let _ = h.dispatch_event(
        &input_recipe::MouseMove {
            pos: centre,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    for _ in 0..6 {
        h.advance(Duration::from_millis(250));
        let _ = h.tick();
    }
    Shown { h, node }
}

fn bubble(h: &mut HeadlessHarness<WidgetApp>) -> Rect {
    let found = h
        .find(openapp_platform::query::Query::label(TEXT))
        .unique_ax()
        .expect("the tooltip bubble is shown");
    found.bounds.expect("the bubble has bounds")
}

fn sentinel_pixels(h: &mut HeadlessHarness<WidgetApp>) -> usize {
    h.framebuffer_rgba()
        .chunks_exact(4)
        .filter(|p| {
            p[0].abs_diff(SENTINEL.r()) <= 2
                && p[1].abs_diff(SENTINEL.g()) <= 2
                && p[2].abs_diff(SENTINEL.b()) <= 2
        })
        .count()
}

#[test]
fn an_anchored_tooltip_hangs_under_its_anchor_and_follows_it() {
    on_main(|| {
        let anchor = Signal::new(Some(LocalRect::<Local>::new(120.0, 10.0, 20.0, 20.0)));
        let Shown { mut h, node } = shown(Some(anchor.clone()), None);
        let b = bubble(&mut h);
        let anchor_bottom = node.origin.y + 30.0;
        assert!(
            b.origin.y >= anchor_bottom && b.origin.y < node.origin.y + node.size.height,
            "the bubble hangs under the anchor (bottom {anchor_bottom}), inside the node's height: bubble {b:?}, node {node:?}"
        );
        assert!(
            (b.origin.x - (node.origin.x + 120.0)).abs() <= 1.0,
            "the bubble starts at the anchor's leading edge: {b:?}"
        );

        anchor.set(Some(LocalRect::<Local>::new(20.0, 60.0, 20.0, 20.0)));
        let _ = h.tick();
        let moved = bubble(&mut h);
        assert!(
            moved.origin.y >= node.origin.y + 80.0
                && (moved.origin.x - (node.origin.x + 20.0)).abs() <= 1.0,
            "a moved anchor moves the shown bubble: {moved:?}"
        );
    });
}

#[test]
fn an_unanchored_tooltip_hangs_under_its_node() {
    on_main(|| {
        let Shown { mut h, node } = shown(None, None);
        let b = bubble(&mut h);
        assert!(
            b.origin.y >= node.origin.y + node.size.height,
            "no anchor: under the node: bubble {b:?}, node {node:?}"
        );
    });
}

#[test]
fn the_declared_part_reaches_the_bubble_pixels() {
    on_main(|| {
        let Shown { mut h, .. } = shown(None, None);
        assert_eq!(
            sentinel_pixels(&mut h),
            0,
            "control: no sentinel without the part"
        );
        let Shown { mut h, .. } = shown(None, Some(InkSurfaceStyle::new().background(SENTINEL)));
        let _ = bubble(&mut h);
        assert!(
            sentinel_pixels(&mut h) > 0,
            "the declared part's fill paints the bubble"
        );
    });
}
