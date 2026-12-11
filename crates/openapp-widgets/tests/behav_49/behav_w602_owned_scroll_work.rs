//! Actual root invocations and complete geometry across nested ownership cuts.
use openapp_geo::{Point, Size};
use openapp_paint::test_support::MockPainter;
use openapp_platform::App;
use openapp_signals::Signal;
use openapp_widget::{PaintCtx, Renderable, Sizable, Widget, WidgetApp};
use openapp_widgets::{column, scroll_area, ScrollController};
use openapp_widgets_testkit::on_main;
use std::collections::HashMap;
const VIEW: Size = Size {
    width: 400.0,
    height: 300.0,
};
struct Leaf {
    extent: Signal<Size>,
}
impl Renderable for Leaf {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Leaf {
    fn type_name(&self) -> &'static str {
        "W602OwnedLeaf"
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(self.extent.get()))
    }
}
struct Rig {
    app: WidgetApp,
    extent: Signal<Size>,
    scroll: ScrollController,
}
fn draw(rig: &mut Rig) {
    let window = rig.app.primary_window();
    rig.app.draw(window, &mut MockPainter::new(), VIEW);
}
fn rig(height: f32) -> Rig {
    let extent = Signal::new(Size {
        width: 100.0,
        height,
    });
    let scroll = ScrollController::new();
    let app = WidgetApp::new_once({
        let extent = extent.clone();
        let scroll = scroll.clone();
        move || {
            WidgetApp::root(
                column()
                    .width(VIEW.width)
                    .height(VIEW.height)
                    .child(
                        scroll_area(
                            column()
                                .child(Leaf {
                                    extent: Signal::new(Size {
                                        width: 100.0,
                                        height: 30.0,
                                    }),
                                })
                                .child(
                                    scroll_area(Leaf { extent })
                                        .with_controller(scroll)
                                        .width(160.0)
                                        .height(80.0),
                                ),
                        )
                        .width(200.0)
                        .height(100.0),
                    )
                    .child(
                        scroll_area(Leaf {
                            extent: Signal::new(Size {
                                width: 100.0,
                                height: 500.0,
                            }),
                        })
                        .width(200.0)
                        .height(100.0),
                    ),
            )
        }
    });
    let mut rig = Rig {
        app,
        extent,
        scroll,
    };
    for _ in 0..3 {
        draw(&mut rig);
    }
    rig
}
fn work(rig: &Rig) -> HashMap<openapp_geo::WidgetId, (&'static str, u64)> {
    rig.app
        .runtime(rig.app.primary_window())
        .unwrap()
        .root_solve_work_for_test()
        .into_iter()
        .map(|(id, kind, _, count)| (id, (kind, count)))
        .collect()
}
fn geometry(rig: &Rig) -> Vec<(String, [u32; 4])> {
    let runtime = rig.app.runtime(rig.app.primary_window()).unwrap();
    let arena = runtime.arena();
    let bounds = runtime.bounds_for_test_support();
    let mut pending = vec![runtime.root().unwrap()];
    let mut out = Vec::new();
    while let Some(id) = pending.pop() {
        let widget = arena.get(id).unwrap();
        let r = bounds
            .get(id)
            .expect("every active root-owned widget is committed");
        out.push((
            widget.type_name().to_owned(),
            [
                r.origin.x.to_bits(),
                r.origin.y.to_bits(),
                r.size.width.to_bits(),
                r.size.height.to_bits(),
            ],
        ));
        let mut children = Vec::new();
        widget.children(&mut children);
        pending.extend(children.into_iter().rev());
    }
    out
}
#[test]
fn nested_scroll_roots_count_real_work_and_match_an_independent_cold_forest() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut warm = rig(600.0);
        let baseline = work(&warm);
        assert_eq!(
            baseline
                .values()
                .filter(|(kind, _)| *kind == "Window")
                .count(),
            1
        );
        assert_eq!(
            baseline
                .values()
                .filter(|(kind, _)| *kind == "ScrollContent")
                .count(),
            3,
            "both nested content roots and the independent sibling own records"
        );
        let before = geometry(&warm);
        draw(&mut warm);
        assert_eq!(
            work(&warm),
            baseline,
            "idle means zero actual invocations in EVERY root"
        );
        assert_eq!(geometry(&warm), before);
        warm.extent.set(Size {
            width: 100.0,
            height: 850.0,
        });
        draw(&mut warm);
        let edited = work(&warm);
        assert_eq!(edited.len(), baseline.len());
        let deltas: Vec<_> = edited
            .iter()
            .map(|(id, (kind, count))| (*kind, count - baseline[id].1))
            .collect();
        assert!(
            deltas
                .iter()
                .any(|(kind, delta)| *kind == "ScrollContent" && *delta == 1),
            "the edited content root really solved"
        );
        assert!(
            deltas.iter().all(|(_, delta)| *delta <= 1),
            "no root can hide two solves in one frame: {deltas:?}"
        );
        assert!(
            deltas
                .iter()
                .any(|(kind, delta)| *kind == "ScrollContent" && *delta == 0),
            "clean sibling avoids solve"
        );
        let candidate = geometry(&warm);
        let before_scroll = work(&warm);
        warm.scroll
            .scroll_to(openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 40.0));
        draw(&mut warm);
        assert_eq!(
            work(&warm),
            before_scroll,
            "scroll offset changes mapping, not any root solve"
        );
        assert_eq!(
            geometry(&warm),
            candidate,
            "committed rectangles remain in content coordinates"
        );
        let cold = rig(850.0);
        assert_eq!(
            geometry(&warm),
            geometry(&cold),
            "whole active subtree bits match fresh roots"
        );
        // Diagnostic fresh solves happen only after all production work assertions.
        assert_eq!(
            warm.app
                .runtime(warm.app.primary_window())
                .unwrap()
                .check_root_layouts_for_test(),
            Ok(4)
        );
    });
}

#[test]
fn content_changes_after_a_solve_in_the_same_frame_are_served_again() {
    on_main(|| {
        use openapp_platform::WindowId;
        use openapp_widget::{OverlayOrigin, Popup, PopupAnchor, Runtime};
        use std::num::NonZeroU64;
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(602_881).unwrap()));
        let extent = runtime.scope_run(|| {
            Signal::new(Size {
                width: 100.0,
                height: 600.0,
            })
        });
        let (root, _) = runtime.insert_dyn_scoped(Box::new(Leaf {
            extent: Signal::new(VIEW),
        }));
        runtime.set_root(root);
        runtime.tick(&[], VIEW, &mut MockPainter::new());
        let controller = runtime.scope_run(ScrollController::new);
        let popup = runtime.scope_run(|| {
            Popup::new(
                scroll_area(Leaf {
                    extent: extent.clone(),
                })
                .with_controller(controller.clone())
                .width(200.0)
                .height(100.0),
            )
            .anchor(PopupAnchor::AtPoint(Point::new(20.0, 20.0)))
        });
        runtime.push_popup(popup, OverlayOrigin::Window);
        for _ in 0..3 {
            runtime.tick(&[], VIEW, &mut MockPainter::new());
        }
        let scope = runtime
            .root_solve_work_for_test()
            .into_iter()
            .find(|(_, kind, _, _)| *kind == "ScrollContent")
            .expect("popup content owns a root")
            .0;
        let observed = |runtime: &Runtime| {
            runtime
                .root_solve_work_for_test()
                .into_iter()
                .find(|(id, _, _, _)| *id == scope)
                .unwrap()
        };
        let hook_count = |runtime: &Runtime| {
            let arena = runtime.arena();
            runtime
                .bounds_snapshot_for_test()
                .into_iter()
                .find_map(|(id, _)| {
                    let widget = arena.get(id)?;
                    (widget as &dyn std::any::Any)
                        .downcast_ref::<openapp_widgets::ScrollArea<Leaf>>()
                        .and_then(|_| {
                            runtime
                                .scroll_viewport_commit_counts_for_test(id)
                                .map(|(commits, _)| commits)
                        })
                })
                .expect("actual popup ScrollArea")
        };
        assert_eq!(controller.content_size_signal().peek().height, 600.0);
        let original_hooks = hook_count(&runtime);
        let before = observed(&runtime);
        extent.set(Size {
            width: 100.0,
            height: 850.0,
        });
        runtime.flush_signals();
        runtime.prepare_geometry();
        let first = observed(&runtime);
        assert_eq!(controller.content_size_signal().peek().height, 850.0);
        // A prepared viewport commits twice: once in the walk, before its
        // widget's preparation, and once after it, so an extent the preparation
        // learned is current in the same pass. The second call is served from
        // the solve the first one made (the work count below moves by one).
        assert_eq!(hook_count(&runtime), original_hooks + 2);
        assert_eq!(
            first.3,
            before.3 + 1,
            "first edit invokes the actual content root"
        );
        assert_eq!(
            runtime
                .bounds_for_test_support()
                .get(scope)
                .unwrap()
                .size
                .height,
            850.0
        );
        extent.set(Size {
            width: 100.0,
            height: 950.0,
        });
        runtime.flush_signals();
        runtime.prepare_geometry();
        let second = observed(&runtime);
        assert_eq!(controller.content_size_signal().peek().height, 950.0);
        assert_eq!(hook_count(&runtime), original_hooks + 4);
        assert_eq!(
            second.2, first.2,
            "no tick or frame change separates the two edits"
        );
        assert_eq!(
            second.3,
            first.3 + 1,
            "same-frame layout invalidation cannot reuse served work"
        );
        assert_eq!(
            runtime
                .bounds_for_test_support()
                .get(scope)
                .unwrap()
                .size
                .height,
            950.0
        );
        runtime.prepare_geometry();
        assert_eq!(
            observed(&runtime),
            second,
            "a genuinely unchanged repeat does no work"
        );
        assert_eq!(
            hook_count(&runtime),
            original_hooks + 4,
            "cached publication never duplicates the hook"
        );
    });
}
