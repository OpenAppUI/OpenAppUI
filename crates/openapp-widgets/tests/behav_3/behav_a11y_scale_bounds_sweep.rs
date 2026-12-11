//! **a11y-airtight (final coverage) — the HiDPI published-bounds SCALE sweep.**
//!
//! `behav_a11y_published_nodes_carry_bounds` pins that a published interactive
//! node carries `bounds == committed-logical-rect × scale_factor()` — but only
//! at the headless default scale (1.0), for Buttons. VoiceOver / the Zoom
//! magnifier place their cursor box by that physical-px rect, so the
//! logical→physical multiply must hold at EVERY backing factor and for EVERY
//! control class, or a Retina (2×) / super-Retina (3×) user's cursor box lands
//! at a fraction of the control.
//!
//! This sweeps the REAL runtime publish path
//! (`Runtime::publish_full_ax_tree` → its `bounds_of` closure = committed
//! logical × `self.scale_factor()`) across a matrix of five control classes
//! (Button / Checkbox / TextField / ListBox / Slider) at scale 2.0 AND 3.0.
//! The scale is driven through the production PULL seam
//! (`WidgetApp::set_scale_factor_provider` → `Runtime::scale_provider`, the
//! same closure the multi-window orchestrator wires to
//! `WindowHandle::scale_factor`) — NOT `HeadlessHarness::with_scale_factor`,
//! which is flaky under nextest (house memory). Layout is logical-px-everywhere
//! (scale applied once at publish), so the committed rects are scale-invariant
//! ground truth and each published node's bounds must equal ITS committed rect
//! × the active factor.
//!
//! Band-aid-immune: the expected rect is the widget's OWN committed layout rect
//! (`Runtime::bounds_for_test_support`), read live per scale — never a constant.
//! Each published node is looked up by its stable `NodeId(widget_id.raw())`, so
//! the assertion is per-widget, not a set-membership match. AP#18: dropping the
//! `× scale_factor()` conversion in the `bounds_of` closure re-REDs every arm
//! at both 2.0 and 3.0.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_widgets::Accessible as _;

use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, WindowConfig, WindowId};
use openapp_signals::Signal;
use openapp_style::platform_bridge::force_system_theme_for_test;
use openapp_style::Theme;
use openapp_text::caret::install_default_text_model_registry_factory;
use openapp_text::EditHistory;
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};
use openapp_widgets::{button, checkbox, column, list_view, text_field, Slider};

// ── a minimal leaf row for the list_view template ──────────────────────────

struct EmptyLeaf;
impl Renderable for EmptyLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for EmptyLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "EmptyLeaf"
    }
}

fn rows(n: usize) -> openapp_model::VecModel<String> {
    openapp_model::VecModel::from((0..n).map(|i| format!("row {i}")).collect::<Vec<_>>())
}

/// Sub-pixel tolerance for a published-vs-expected physical rect compare.
const EPS: f64 = 1.0;

/// Build a window whose root column stacks one of each control class, each
/// named so it publishes an interactive node with committed bounds.
fn build_matrix_app() -> WidgetApp {
    WidgetApp::new(|| {
        let volume: Signal<f32> = Signal::new(0.4);
        WidgetApp::root(
            column()
                .child(button("Save"))
                .child(checkbox("Enable", Signal::new(false)).accessibility_label("Enable"))
                .child(
                    text_field(EditHistory::new(openapp_text::GapBuffer::from(
                        "hello".to_string(),
                    )))
                    .build(),
                )
                .child(list_view(rows(6), |_: &String, _| EmptyLeaf).accessibility_label("Items"))
                .child(Slider::new(volume).accessibility_label("Volume")),
        )
    })
}

#[test]
fn published_bounds_track_committed_logical_times_scale_across_the_control_matrix() {
    on_main(|| {
        install_default_text_model_registry_factory();
        let _theme_guard = force_system_theme_for_test(Theme::light());

        let mut app = build_matrix_app();
        let handle = empty_window_handle_for_test_support(WindowId::MAIN);
        let cfg = WindowConfig::default().title("a11y-scale-bounds-sweep");
        app.window_created(WindowId::MAIN, &cfg, &handle);

        let mut harness = HeadlessHarness::new(
            app,
            Size {
                width: 640.0,
                height: 480.0,
            },
        );
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // The five direct column children — the matrix. Read once; the ids are
        // stable across scale changes (layout is scale-invariant).
        let child_ids: Vec<WidgetId> = {
            let runtime = harness
                .app()
                .runtime(WindowId::MAIN)
                .expect("MAIN runtime after window_created");
            let root_id = runtime.root().expect("column root");
            let mut ids = Vec::new();
            runtime
                .arena()
                .get(root_id)
                .expect("column in arena")
                .children(&mut ids);
            ids
        };
        assert_eq!(
            child_ids.len(),
            5,
            "the column registered its five controls (button, checkbox, \
             text_field, list_view, slider)"
        );

        for &scale in &[2.0_f64, 3.0_f64] {
            // Drive the REAL scale seam: install the pull-provider on the MAIN
            // runtime, exactly as the multi-window orchestrator does.
            let runtime = harness
                .app_mut()
                .runtime_mut(WindowId::MAIN)
                .expect("registered window");
            runtime.set_headless_scale_factor(None);
            runtime.bind_window_sink(std::rc::Rc::new(
                openapp_widgets_testkit::RecordingWindowSink::with_scale_provider(Rc::new(
                    move || scale as f32,
                )),
            ));
            // Re-tick so any scale-observing paint settles (layout is
            // scale-invariant, but this proves the committed rects don't drift).
            {
                let __w606_frame_count: u64 = 1;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };

            let runtime = harness
                .app()
                .runtime(WindowId::MAIN)
                .expect("MAIN runtime present");
            assert_eq!(
                runtime.scale_factor() as f64,
                scale,
                "the pull-provider drives the runtime's live scale factor"
            );

            let committed = runtime.bounds_for_test_support();

            // Per-widget ground truth: committed logical rect × the active scale,
            // in the physical-px / top-left / window-relative space AccessKit
            // publishes in.
            let mut expected: Vec<(WidgetId, accesskit::Rect)> = Vec::new();
            for &cid in &child_ids {
                let r = committed
                    .get(cid)
                    .unwrap_or_else(|| panic!("control {cid:?} has committed bounds"));
                assert!(
                    r.size.width > 0.0 && r.size.height > 0.0,
                    "precondition: control {cid:?} laid out non-empty at scale \
                     {scale} (got {r:?})"
                );
                expected.push((
                    cid,
                    accesskit::Rect {
                        x0: r.origin.x as f64 * scale,
                        y0: r.origin.y as f64 * scale,
                        x1: (r.origin.x + r.size.width) as f64 * scale,
                        y1: (r.origin.y + r.size.height) as f64 * scale,
                    },
                ));
            }

            // The full activation tree — what request_initial_tree hands
            // VoiceOver at this scale.
            let update = runtime.publish_full_ax_tree().into_accesskit();

            // Per-widget lookup by the stable NodeId(widget_id.raw()); assert the
            // published physical bounds equal that widget's committed rect ×
            // scale. A missing × scale (publishing logical px) fails here at both
            // 2.0 and 3.0; a wrong coordinate space fails the match.
            let mut matched = 0usize;
            for (cid, exp) in &expected {
                let node_id = accesskit::NodeId(cid.raw().get());
                let node = update
                    .nodes
                    .iter()
                    .find(|(id, _)| *id == node_id)
                    .map(|(_, n)| n)
                    .unwrap_or_else(|| {
                        panic!(
                            "control {cid:?} must publish a node at NodeId({}) in the \
                             activation tree at scale {scale}; published roles = {:?}",
                            cid.raw().get(),
                            update
                                .nodes
                                .iter()
                                .map(|(_, n)| n.role())
                                .collect::<Vec<_>>()
                        )
                    });
                let b = node.bounds().unwrap_or_else(|| {
                    panic!(
                        "control {cid:?} ({:?}) must carry bounds at scale {scale} — \
                         a boundless node reports NSRect::ZERO and is unreachable",
                        node.role()
                    )
                });
                assert!(
                    (b.x0 - exp.x0).abs() < EPS
                        && (b.y0 - exp.y0).abs() < EPS
                        && (b.x1 - exp.x1).abs() < EPS
                        && (b.y1 - exp.y1).abs() < EPS,
                    "control {cid:?} ({:?}) published bounds {b:?} must equal its \
                     committed rect × scale {scale} = {exp:?}. A dropped \
                     `× scale_factor()` yields the logical rect here.",
                    node.role()
                );
                matched += 1;
            }
            assert_eq!(
                matched, 5,
                "all five controls in the matrix published a bounded node at \
                 scale {scale}"
            );
        }
    });
}
