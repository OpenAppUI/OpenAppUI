//! W7-14: three pane resize conserves the non-adjacent pane; nested capture stays local.
use crate::common;
use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{PaintCtx, Renderable, Sizable as _, Widget, WidgetApp};
use openapp_widgets::Splitter;

struct Pane(&'static str);
impl Renderable for Pane {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let theme = ctx.app_theme();
        let ink = match self.0 {
            "A" => theme.primary,
            "B" => theme.secondary,
            _ => theme.error,
        };
        ctx.painter
            .fill_rect(bounds, &openapp_paint::Paint::Solid(ink));
    }
}
impl Widget for Pane {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 10.0,
            height: 10.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        Some(
            openapp_widget::AccessibilityNode::new(openapp_widget::AxRole::Generic)
                .with_name(Some(self.0.into())),
        )
    }
}

// SEAM-TEST-TAXONOMY: cell=D2 × L5; kind=behavioural; mechanism=the three-pane divider conserves the non-adjacent pane instead of rescaling an entire nested trailing column
#[test]
fn dragging_the_first_seam_does_not_resize_the_nonadjacent_pane() {
    common::on_main(|| {
        let _scope = SignalScope::new();
        // The canonical three-pane model conserves only the grabbed adjacent
        // pair.
        let sizes = Signal::new(vec![0.3_f32, 0.35, 0.35]);
        let source = sizes.clone();
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                Splitter::new(vec![Pane("A"), Pane("B"), Pane("C")])
                    .sizes(source.clone())
                    .fill(),
            )
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 1000.0,
                height: 300.0,
            };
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
        let id = |h: &HeadlessHarness<WidgetApp>, name: &str| {
            h.find(openapp_platform::query::Query::label(name))
                .unique_ax()
                .unwrap()
                .widget_id()
                .unwrap()
        };
        let aid = id(&h, "A");
        let bid = id(&h, "B");
        let cid = id(&h, "C");
        let before = [aid, bid, cid].map(|id| h.widget_bounds(id).unwrap());
        let seam = before[0].origin.x + before[0].size.width;
        h.drag(Point::new(seam, 150.0), Point::new(seam + 60.0, 150.0), 3);
        h.tick_until_idle();
        let after = [aid, bid, cid].map(|id| h.widget_bounds(id).unwrap());
        assert!(
            (after[0].size.width - before[0].size.width - 60.0).abs() < 0.1,
            "the grabbed seam must move"
        );
        assert_eq!(after[2],before[2],"non-adjacent pane C moved when the outer binary divider rescaled its whole trailing split");
        assert!(
            (after[1].size.width - before[1].size.width + 60.0).abs() < 0.1,
            "the adjacent pair conserves its extent"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D2 × L5; kind=behavioural; mechanism=a captured inner seam changes its own model and leaves the containing split model byte-identical
#[test]
fn nested_drag_does_not_write_the_outer_split() {
    common::on_main(|| {
        let _scope = SignalScope::new();
        let outer = Signal::new(vec![0.4_f32, 1.0 - (0.4_f32)]);
        let inner = Signal::new(vec![0.5_f32, 1.0 - (0.5_f32)]);
        let a = outer.clone();
        let b = inner.clone();
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                Splitter::new_boxed(vec![
                    (Pane("A")).into_boxed_widget(),
                    (Splitter::new_boxed(vec![
                        (Pane("B")).into_boxed_widget(),
                        (Pane("C")).into_boxed_widget(),
                    ])
                    .sizes(b.clone()))
                    .into_boxed_widget(),
                ])
                .orientation(openapp_widgets::Orientation::Vertical)
                .sizes(a.clone())
                .fill(),
            )
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 600.0,
                height: 400.0,
            };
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
        let bid = h
            .find(openapp_platform::query::Query::label("B"))
            .unique_ax()
            .unwrap()
            .widget_id()
            .unwrap();
        let bounds = h.widget_bounds(bid).unwrap();
        let point = Point::new(
            bounds.origin.x + bounds.size.width,
            bounds.origin.y + bounds.size.height / 2.0,
        );
        let before = outer.peek();
        h.drag(point, Point::new(point.x + 60.0, point.y), 3);
        h.tick_until_idle();
        assert_eq!(
            outer.peek(),
            before,
            "an inner drag mutated the containing split"
        );
        assert!(
            (inner.peek()[0] - 0.6).abs() < 0.001,
            "the inner captured seam must actually move"
        );
    });
}

fn export(h: &mut HeadlessHarness<WidgetApp>, name: &str) {
    if let Some(folder) = std::env::var_os("OPENAPP_W714_FRAMES") {
        let frame = h.snapshot();
        let path = std::path::Path::new(&folder).join(format!("{name}.png"));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut encoder = png::Encoder::new(
            std::fs::File::create(path).unwrap(),
            frame.width(),
            frame.height(),
        );
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(frame.rgba())
            .unwrap();
    }
}
// SEAM-TEST-TAXONOMY: cell=D2 × L5; kind=visual-seam; mechanism=actual LTR/RTL pane bands move with only the adjacent pair, retain C exactly, and export the theme-driven before/after pixels
#[test]
fn visual_sheet_preserves_the_nonadjacent_pane_in_both_directions() {
    common::on_main(|| {
        let _scope = SignalScope::new();
        for dark in [false, true] {
            for direction in [
                openapp_geo::LayoutDirection::Ltr,
                openapp_geo::LayoutDirection::Rtl,
            ] {
                let sizes = Signal::new(vec![0.3_f32, 0.35, 0.35]);
                let source = sizes.clone();
                let theme = Signal::new(if dark {
                    openapp_style::Theme::dark()
                } else {
                    openapp_style::Theme::light()
                });
                let app = WidgetApp::new(move || {
                    WidgetApp::root(
                        Splitter::new(vec![Pane("A"), Pane("B"), Pane("C")])
                            .sizes(source.clone())
                            .divider_style(openapp_widget::HairlineStyle::new().thickness(2.0))
                            .fill(),
                    )
                })
                .theme(theme);
                let mut h = {
                    let __w606_mount_app = app;
                    let __w606_mount_size = Size {
                        width: 1000.0,
                        height: 300.0,
                    };
                    openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                        .unpainted()
                        .install(__w606_mount_app)
                };
                let window = h.window_id();
                h.app_mut().set_layout_direction(window, direction);
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                let id = |h: &HeadlessHarness<WidgetApp>, name: &str| {
                    h.find(openapp_platform::query::Query::label(name))
                        .unique_ax()
                        .unwrap()
                        .widget_id()
                        .unwrap()
                };
                let a = h.widget_bounds(id(&h, "A")).unwrap();
                let c = h.widget_bounds(id(&h, "C")).unwrap();
                let prefix = format!("{}-{direction:?}", if dark { "dark" } else { "light" });
                export(&mut h, &format!("{prefix}-before"));
                let before = h.snapshot();
                let seam = if direction.is_rtl() {
                    a.origin.x - 1.0
                } else {
                    a.origin.x + a.size.width + 1.0
                };
                let delta = if direction.is_rtl() { -60.0 } else { 60.0 };
                h.drag(Point::new(seam, 150.0), Point::new(seam + delta, 150.0), 3);
                h.tick_until_idle();
                assert_eq!(
                    h.widget_bounds(id(&h, "C")).unwrap(),
                    c,
                    "{prefix}: non-adjacent C changed"
                );
                assert!(
                    (h.widget_bounds(id(&h, "A")).unwrap().size.width - a.size.width - 60.0).abs()
                        < 0.1,
                    "{prefix}: the grabbed seam must move visually"
                );
                let after = h.snapshot();
                let moved = before
                    .rgba()
                    .chunks_exact(4)
                    .zip(after.rgba().chunks_exact(4))
                    .filter(|(a, b)| a != b)
                    .count();
                assert!(
                    moved > 12000,
                    "{prefix}: actual painted pane bands must move; {moved} changed pixels"
                );
                export(&mut h, &format!("{prefix}-after"));
            }
        }
    });
}
