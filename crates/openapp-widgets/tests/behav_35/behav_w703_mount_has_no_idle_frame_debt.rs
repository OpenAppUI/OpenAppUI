//! w7-03 mount-time publication: one frame consumes observable mount work.
#![forbid(unsafe_code)]
use openapp_geo::Size;
use openapp_platform::{App as _, NextWake};
use openapp_signals::Signal;
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{button, column, scroll_area, segmented_control, text_field};

fn one_mount_frame(build: impl Fn() -> Box<dyn Widget> + Send + 'static) {
    crate::common::on_main(move || {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let app = WidgetApp::new(move || WidgetApp::root(column().child_boxed(build())));
        let mut h = crate::common::MountSpec::new(Size {
            width: 400.0,
            height: 300.0,
        })
        .unpainted()
        .install(app);
        let start = h.frame_index();
        h.tick();
        assert_eq!(h.frame_index(), start + 1, "exactly one mount frame");
        let window = h.window_id();
        // Read the live wake/redraw gate BEFORE forcing the idle control frame.
        let wake = h.app_mut().about_to_wait();
        let needs = h.app().window_needs_redraw(window);
        let first = h.framebuffer_rgba();
        let painted_index = h.last_frame().expect("mount report").frame_index;
        let (idle, work) = openapp_widget::geometry_discovery_probe::capture(
            openapp_widget::geometry_discovery_probe::Mode::Counts,
            || h.advance_live(std::time::Duration::ZERO),
        );
        assert!(
            !idle.painted,
            "a settled mount must not schedule an idle paint: {idle:?}"
        );
        assert_eq!(
            h.last_frame().expect("retained report").frame_index,
            painted_index,
            "an idle live step adds no painted frame"
        );
        assert_eq!(
            work.work,
            openapp_widget::geometry_discovery_probe::Work::default(),
            "an idle live step performs no geometry work"
        );
        h.tick();
        let second = h.framebuffer_rgba();
        let changed = first
            .chunks_exact(4)
            .zip(second.chunks_exact(4))
            .filter(|(a, b)| a != b)
            .count();
        assert!(!needs && !matches!(wake, NextWake::Soon) && changed == 0,
            "w7-03: mount owes an idle frame: wake={wake:?}, needs_redraw={needs}, changed={changed} pixels");
    });
}
// SEAM-TEST-TAXONOMY: cell=FRAME-SCHEDULING × MOUNT; kind=mechanism-witness; mechanism=the geometry sink's mount write is consumed before the first paint, without a pixel-identical owed frame
#[test]
fn a_text_field_mount_consumes_its_publication_in_one_frame() {
    one_mount_frame(|| Box::new(text_field(openapp_text::GapBuffer::from("one frame")).build()));
}
// SEAM-TEST-TAXONOMY: cell=FRAME-SCHEDULING × MOUNT; kind=mechanism-witness; mechanism=viewport extent publication is consumed before the first paint, without a pixel-identical owed frame
#[test]
fn a_scroll_area_mount_consumes_its_extents_in_one_frame() {
    use openapp_widget::Sizable as _;
    one_mount_frame(|| Box::new(scroll_area(button("overflow").height(600.0))));
}
// SEAM-TEST-TAXONOMY: cell=FRAME-SCHEDULING × MOUNT; kind=mechanism-witness; mechanism=the selected indicator's mount publication is consumed before the first paint, without a pixel-identical owed frame
#[test]
fn a_segmented_control_mount_consumes_its_indicator_in_one_frame() {
    one_mount_frame(|| {
        Box::new(
            segmented_control(Signal::new(1u8))
                .segment(1, "Left")
                .segment(2, "Right"),
        )
    });
}

// SEAM-TEST-TAXONOMY: cell=FRAME-SCHEDULING × MODAL; kind=mechanism-witness; mechanism=the very first modal frame has final shadow/content pixels and no idle frame debt
#[test]
fn a_modal_mount_paints_its_final_shadow_in_one_frame() {
    one_mount_frame(|| {
        Box::new(
            openapp_widgets::modal_dialog(
                Signal::new(true),
                openapp_widgets::text("Delete this item?"),
            )
            .action(button("OK")),
        )
    });
}

// Synthetic geometry producer deliberately publishes after the frame's first
// flush. Its layout reader is the same mounted node; no timer or hidden tick.
struct LatePublication {
    value: Signal<u32>,
    enabled: Signal<bool>,
    until: u32,
    feedback: Option<Signal<Option<f32>>>,
}
impl openapp_widget::Renderable for LatePublication {
    fn paint(
        &self,
        ctx: &mut openapp_widget::PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(
            bounds,
            &openapp_paint::Paint::Solid(openapp_paint::Color::rgb(20, 80, 140)),
        );
    }
}
impl Widget for LatePublication {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 40.0 + self.value.get() as f32,
            height: 20.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "LatePublication"
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::prepare())
    }
    fn prepare_geometry(
        &self,
        _: &openapp_widget::GeometryCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        if let Some(published) = &self.feedback {
            if published.peek() != Some(bounds.size.width) {
                published.set(Some(bounds.size.width));
            }
            return;
        }
        if self.enabled.get() && self.value.peek() < self.until {
            self.value.set(self.value.peek() + 1);
        }
    }
}
#[test]
fn a_geometry_publication_updates_its_layout_reader_before_the_first_paint() {
    crate::common::on_main(|| {
        let value = Signal::new(0);
        let enabled = Signal::new(true);
        let v = value.clone();
        let mut h = crate::common::mount(
            crate::common::MountSpec::new(Size {
                width: 200.0,
                height: 100.0,
            })
            .unpainted(),
            move || {
                column()
                    .align(openapp_layout::AlignItems::Start)
                    .child(LatePublication {
                        value: v,
                        enabled,
                        until: 1,
                        feedback: None,
                    })
            },
        );
        h.tick();
        assert_eq!(
            value.peek(),
            1,
            "the fixture must actually publish after layout"
        );
        let runtime = h.app().runtime(h.window_id()).unwrap();
        let id = std::iter::once(runtime.root().unwrap())
            .chain(runtime.descendants(runtime.root().unwrap()))
            .find(|id| {
                runtime
                    .arena()
                    .get(*id)
                    .is_some_and(|w| w.type_name() == "LatePublication")
            })
            .unwrap();
        assert_eq!(
            h.widget_bounds(id).unwrap().size.width,
            41.0,
            "the first frame must commit the published layout input"
        );
        let first = h.framebuffer_rgba();
        let needs = h.app().window_needs_redraw(h.window_id());
        let wake = h.app_mut().about_to_wait();
        assert!(
            !needs && !matches!(wake, NextWake::Soon),
            "late publication must leave no idle debt: {wake:?}"
        );
        h.tick();
        assert_eq!(first, h.framebuffer_rgba(), "no second-frame correction");
    });
}
#[test]
fn an_unsettling_producer_has_bounded_frame_work_and_keeps_named_debt() {
    crate::common::on_main(|| {
        let value = Signal::new(0);
        let enabled = Signal::new(true);
        let v = value.clone();
        let e = enabled.clone();
        let published = Signal::new(None);
        let p = published.clone();
        let traces = openapp_trace::TestSubscriber::install();
        let mut h = crate::common::mount(
            crate::common::MountSpec::new(Size {
                width: 200.0,
                height: 100.0,
            })
            .unpainted(),
            move || {
                column()
                    .align(openapp_layout::AlignItems::Start)
                    .child(LatePublication {
                        value: v,
                        enabled: e,
                        until: u32::MAX,
                        feedback: Some(p),
                    })
            },
        );
        let window = h.window_id();
        let v = value.clone();
        let e = enabled.clone();
        // Geometry publishes a stable fact. Its effect writes a layout input
        // only when the FRAME flush runs, so this probes frame convergence,
        // while preserving the geometry pass's own nonconvergence refusal.
        let _watch = h.app().runtime(window).unwrap().scope_run(|| {
            openapp_signals::guarded_effect(move || {
                let extent = published.get();
                if e.get() && extent.is_some() {
                    // PEEK-IN-SCOPE-OK: geometry alone triggers feedback; tracking the value this effect writes would create a graph cycle instead of frame overflow.
                    v.set(v.peek() + 1);
                }
            })
        });
        h.tick();
        assert_eq!(
            traces.subscriber().count_named("frame::settle_overflow"),
            1,
            "one named bounded-settlement overflow per frame"
        );
        assert_eq!(
            value.peek(),
            1,
            "exactly one further frame settlement round"
        );
        assert!(
            matches!(h.app_mut().about_to_wait(), NextWake::Soon),
            "the unfinished publication must still owe a frame"
        );
        enabled.set(false);
        h.tick();
        assert!(
            !matches!(h.app_mut().about_to_wait(), NextWake::Soon),
            "stopping the producer permits settlement"
        );
    });
}
