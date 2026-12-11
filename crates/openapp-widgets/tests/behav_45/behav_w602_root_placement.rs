//! One fixture enters the five existing production root installation paths.
//! The grid control is generic because SheetView has no public editor factory.
use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_paint::test_support::MockPainter;
use openapp_platform::App;
use openapp_signals::Signal;
use openapp_widget::{
    GridEditControl, OverlayOrigin, PaintCtx, Popup, PopupAnchor, Renderable, Sizable, Styled,
    Widget, WidgetApp,
};
use openapp_widgets::{container, modal_dialog, scroll_area, text_field_bound, Splitter};
use openapp_widgets_testkit::on_main;
use std::rc::Rc;
const VIEW: Size = Size {
    width: 600.0,
    height: 400.0,
};
const ANCHOR: openapp_geo::space::Rect<openapp_geo::space::Committed> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(41.0, 29.0),
    size: Size {
        width: 300.0,
        height: 200.0,
    },
};
type Id = openapp_widget::IdPublication;
struct Pane {
    id: Id,
    natural: Size,
}
impl Renderable for Pane {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Pane {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.publish_id(&self.id);
    }

    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(self.natural))
    }
}
fn fixture(ids: &[Id; 2]) -> impl Widget {
    // ModalDialog structurally assigns its body the card's inner size. Clamp
    // the fixture itself, so every installation tests the same literal box.
    container()
        .width(300.0)
        .height(200.0)
        .min_width(300.0)
        .max_width(300.0)
        .min_height(200.0)
        .max_height(200.0)
        .body(
            Splitter::new_boxed(vec![
                (Pane {
                    id: ids[0].clone(),
                    natural: Size {
                        width: 80.0,
                        height: 840.0,
                    },
                })
                .into_boxed_widget(),
                (Pane {
                    id: ids[1].clone(),
                    natural: Size {
                        width: 80.0,
                        height: 840.0,
                    },
                })
                .into_boxed_widget(),
            ])
            .fill(),
        )
}
struct EditorHost {
    token: Signal<Option<u64>>,
    id: Id,
    build: Rc<dyn Fn() -> Box<dyn Widget>>,
}
impl Renderable for EditorHost {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for EditorHost {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.publish_id(&self.id);
    }

    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(VIEW))
    }
    fn as_grid_edit_control(&self) -> Option<GridEditControl> {
        Some(GridEditControl::new(
            self.token.read_only(),
            self.build.clone(),
            Rc::new(|| Some(ANCHOR)),
        ))
    }
}
#[derive(Clone, Copy, Debug)]
enum Placement {
    Window,
    Scroll,
    Modal,
    Popup,
    Grid,
}
fn draw(app: &mut WidgetApp) {
    let window = app.primary_window();
    app.draw(window, &mut MockPainter::new(), VIEW);
}
fn snapshot(kind: Placement) -> [Rect; 2] {
    let ids: [Id; 2] = std::array::from_fn(|_| openapp_widget::IdPublication::new());
    let host = openapp_widget::IdPublication::new();
    let token = Signal::new(None);
    let visible = Signal::new(false);
    let mut app = WidgetApp::new_once({
        let ids = ids.clone();
        let host = host.clone();
        let token = token.clone();
        let visible = visible.clone();
        move || match kind {
            Placement::Window => WidgetApp::root(
                container()
                    .width(VIEW.width)
                    .height(VIEW.height)
                    .body(fixture(&ids)),
            ),
            Placement::Scroll => {
                WidgetApp::root(scroll_area(fixture(&ids)).width(300.0).height(200.0))
            }
            Placement::Modal => WidgetApp::root(modal_dialog(visible, fixture(&ids))),
            Placement::Popup => WidgetApp::root(container().width(VIEW.width).height(VIEW.height)),
            Placement::Grid => WidgetApp::root(EditorHost {
                token,
                id: host,
                build: Rc::new(move || Box::new(fixture(&ids))),
            }),
        }
    });
    draw(&mut app);
    match kind {
        Placement::Modal => visible.set(true),
        Placement::Grid => token.set(Some(1)),
        Placement::Popup => {
            let window = app.primary_window();
            let runtime = app.runtime_mut(window).unwrap();
            let popup = runtime.scope_run(|| {
                Popup::new(fixture(&ids)).anchor(PopupAnchor::AtPoint(Point::new(
                    ANCHOR.origin.x,
                    ANCHOR.origin.y,
                )))
            });
            runtime.push_popup(popup, OverlayOrigin::Window);
        }
        _ => {}
    }
    draw(&mut app);
    let window = app.primary_window();
    let runtime = app.runtime(window).unwrap();
    let bounds = runtime.bounds_for_test_support();
    let out = ids.map(|id| {
        bounds
            .get(id.read_only().peek().expect("fixture pane mounted"))
            .expect("pane committed")
    });
    assert!(
        out.iter()
            .all(|r| r.size.width > 0.0 && r.size.height > 0.0),
        "non-empty panes for {kind:?}"
    );
    // Remove ONLY the common root translation, retaining sibling-relative placement.
    let origin = out[0].origin;
    out.map(|r| Rect {
        origin: Point::new(r.origin.x - origin.x, r.origin.y - origin.y),
        size: r.size,
    })
}
fn compare(kind: Placement) {
    on_main(move || {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let window = snapshot(Placement::Window);
        assert!(
            window.iter().all(|r| r.size.height <= 200.0),
            "window establishes the constrained pane oracle"
        );
        assert_eq!(
            snapshot(kind),
            window,
            "same fixture in {kind:?}, modulo root translation"
        );
    });
}
#[test]
fn scroll_matches_window_placement() {
    compare(Placement::Scroll);
}
#[test]
fn modal_matches_window_placement() {
    compare(Placement::Modal);
}
#[test]
fn popup_matches_window_placement() {
    compare(Placement::Popup);
}
#[test]
fn grid_editor_matches_window_placement() {
    compare(Placement::Grid);
}
#[test]
fn padded_grid_editor_field_is_inset_on_the_mount_frame() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let host = openapp_widget::IdPublication::new();
        let token = Signal::new(None);
        let text = Signal::new(String::from("padded editor"));
        let mut app = WidgetApp::new_once({
            let host = host.clone();
            let token = token.clone();
            move || {
                WidgetApp::root(EditorHost {
                    token,
                    id: host,
                    build: Rc::new(move || {
                        Box::new(
                            container()
                                .padding(12.0)
                                .body(text_field_bound(text.clone()).build().fill()),
                        )
                    }),
                })
            }
        });
        draw(&mut app);
        token.set(Some(1));
        draw(&mut app);
        let runtime = app.runtime(app.primary_window()).unwrap();
        assert_eq!(runtime.grid_editor_mount_count(), 1);
        let root = runtime
            .grid_editor_id_for_host(host.read_only().peek().unwrap())
            .unwrap();
        let mut children = Vec::new();
        runtime.arena().get(root).unwrap().children(&mut children);
        assert_eq!(
            children.len(),
            1,
            "the ordinary padded container has its real TextField child"
        );
        assert_eq!(
            runtime.arena().get(children[0]).unwrap().type_name(),
            "TextField"
        );
        let bounds = runtime.bounds_for_test_support();
        assert_eq!(bounds.get(root), Some(ANCHOR));
        assert_eq!(
            bounds.get(children[0]),
            Some(openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(53.0, 41.0),
                size: Size {
                    width: 276.0,
                    height: 176.0
                }
            }),
            "only the root receives the anchor stamp; padding lays out the field"
        );
    });
}

// The popup's intrinsic measure precedes structural placement. A previously
// hidden TabPanel body must enter the same frame's later reveal reconcile.
mod intrinsic_popup_reveal {
    use super::*;
    use openapp_widget::test_support::{
        arm_reconcile_walk_log_for_test, layout_work_counts_for_test, reconcile_walks_for_test,
    };

    fn capture_draw(
        app: &mut WidgetApp,
        backbuffer: &mut Option<skia_safe::Surface>,
        label: Option<&str>,
    ) {
        let Some(mut surface) = backbuffer.take() else {
            draw(app);
            return;
        };
        // Preserve pixels across partial frames, but not this draw's canvas state.
        surface.canvas().save();
        let mut painter = openapp_paint::test_support::build_test_painter(surface);
        let window = app.primary_window();
        app.draw(window, &mut painter, VIEW);
        let mut surface = openapp_paint::test_support::drain_test_painter(painter).unwrap();
        surface.canvas().restore();
        if let Some((label, output)) = label.zip(std::env::var_os("OPENAPP_W601602_CAPTURE_DIR")) {
            let info = skia_safe::ImageInfo::new(
                (VIEW.width as i32, VIEW.height as i32),
                skia_safe::ColorType::RGBA8888,
                skia_safe::AlphaType::Unpremul,
                None,
            );
            let mut rgba = vec![0u8; VIEW.width as usize * VIEW.height as usize * 4];
            assert!(surface.read_pixels(&info, &mut rgba, VIEW.width as usize * 4, (0, 0)));
            let output = std::path::PathBuf::from(output);
            std::fs::create_dir_all(&output).unwrap();
            let file =
                std::fs::File::create(output.join(format!("intrinsic-popup-{label}.png"))).unwrap();
            let mut encoder = png::Encoder::new(file, VIEW.width as u32, VIEW.height as u32);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(&rgba)
                .unwrap();
            std::fs::write(output.join(format!("intrinsic-popup-{label}.rgba")), rgba).unwrap();
        }
        *backbuffer = Some(surface);
    }
    struct GrowingLeaf {
        id: Id,
        height: Signal<f32>,
    }
    impl Renderable for GrowingLeaf {
        fn paint(
            &self,
            _: &mut PaintCtx<'_>,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl Widget for GrowingLeaf {
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            None
        }

        fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
            mount.publish_id(&self.id);
        }

        fn intrinsic_size(
            &self,
            _: &openapp_widget::MeasureCtx<'_>,
        ) -> Option<openapp_widget::IntrinsicSize> {
            Some(openapp_widget::IntrinsicSize::rigid(Size {
                width: 100.0,
                height: self.height.get(),
            }))
        }
    }
    struct Rig {
        app: WidgetApp,
        selected: Signal<u8>,
        height: Signal<f32>,
        popup: WidgetId,
        leaf: WidgetId,
        backbuffer: Option<skia_safe::Surface>,
    }
    fn mounted(selected: u8, height: f32, capture: Option<&str>) -> Rig {
        let selected = Signal::new(selected);
        let height = Signal::new(height);
        let leaf = openapp_widget::IdPublication::new();
        let mut app = WidgetApp::new_once(|| {
            WidgetApp::root(container().width(VIEW.width).height(VIEW.height))
        });
        let mut backbuffer = std::env::var_os("OPENAPP_W601602_CAPTURE_DIR").map(|_| {
            let mut surface =
                skia_safe::surfaces::raster_n32_premul((VIEW.width as i32, VIEW.height as i32))
                    .unwrap();
            surface.canvas().clear(skia_safe::Color::WHITE);
            surface
        });
        capture_draw(&mut app, &mut backbuffer, None);
        let window = app.primary_window();
        let runtime = app.runtime_mut(window).unwrap();
        let popup = runtime.scope_run(|| {
            Popup::new(
                openapp_widgets::tab_panel(selected.clone())
                    .tab(
                        0u8,
                        "A",
                        container().body(Pane {
                            id: openapp_widget::IdPublication::new(),
                            natural: Size {
                                width: 100.0,
                                height: 30.0,
                            },
                        }),
                    )
                    .tab(
                        1u8,
                        "B",
                        container().body(GrowingLeaf {
                            id: leaf.clone(),
                            height: height.clone(),
                        }),
                    ),
            )
            .anchor(PopupAnchor::AtPoint(Point::new(550.0, 350.0)))
        });
        let popup = runtime.push_popup(popup, OverlayOrigin::Window).widget_id();
        capture_draw(&mut app, &mut backbuffer, capture);
        Rig {
            app,
            selected,
            height,
            popup,
            leaf: leaf.read_only().peek().expect("real mounted leaf"),
            backbuffer,
        }
    }
    fn geometry(rig: &Rig) -> Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
        let rt = rig.app.runtime(rig.app.primary_window()).unwrap();
        let arena = rt.arena();
        let mut children = Vec::new();
        arena.get(rig.popup).unwrap().children(&mut children);
        assert_eq!(children.len(), 1, "actual popup has its intrinsic body");
        let store = rt.bounds_for_test_support();
        [rig.popup, children[0], rig.leaf]
            .map(|id| store.get(id).expect("published popup/body/leaf"))
            .to_vec()
    }
    #[test]
    fn intrinsic_popup_reveal_matches_fresh_first_frame_and_then_idles() {
        on_main(|| {
            openapp_widgets::install_bundled_widget_catalog_if_absent();
            openapp_text::install_default_text_model_registry_factory();
            let cold_result = {
                let cold = mounted(1, 120.0, Some("fresh"));
                geometry(&cold)
            };
            let warm_result = {
                let mut warm = mounted(0, 30.0, None);
                capture_draw(&mut warm.app, &mut warm.backbuffer, None);
                let initial = warm
                    .app
                    .runtime(warm.app.primary_window())
                    .unwrap()
                    .bounds_for_test_support()
                    .get(warm.popup)
                    .expect("initial popup");
                arm_reconcile_walk_log_for_test(true);
                let _ = reconcile_walks_for_test();
                warm.height.set(120.0);
                capture_draw(&mut warm.app, &mut warm.backbuffer, None);
                let hidden = reconcile_walks_for_test();
                assert!(
                    hidden
                        .iter()
                        .all(|(walked, _)| !walked.contains(&warm.leaf)),
                    "the growing leaf is genuinely inside a pruned hidden interior"
                );
                warm.selected.set(1);
                capture_draw(&mut warm.app, &mut warm.backbuffer, Some("reveal")); // Exactly the first final reveal frame.
                let reveal = reconcile_walks_for_test();
                let popup_rounds: Vec<_> = reveal
                    .iter()
                    .filter(|(walked, _)| {
                        walked.iter().any(|id| {
                            *id != warm.popup
                                && warm
                                    .app
                                    .runtime(warm.app.primary_window())
                                    .unwrap()
                                    .descendants(warm.popup)
                                    .contains(id)
                        })
                    })
                    .collect();
                assert!(
                    popup_rounds.len() >= 2,
                    "fixture must force a same-frame reveal retry"
                );
                assert!(
                    !popup_rounds.first().unwrap().0.contains(&warm.leaf),
                    "initial intrinsic topology omits hidden interior"
                );
                assert!(
                    popup_rounds.last().unwrap().0.contains(&warm.leaf),
                    "final reveal round contains the changed leaf"
                );
                let result = geometry(&warm);
                assert_eq!(
                    result[2].size.height, 120.0,
                    "revealed leaf uses changed input"
                );
                assert_eq!(
                    result[0], result[1],
                    "popup publishes its actual finalized body extent"
                );
                assert!(
                    result[0].size.height > initial.size.height,
                    "intrinsic popup outer size must grow with its newly revealed body"
                );
                assert!(
                    result[0].origin.y < initial.origin.y,
                    "larger popup reanchors upward at the native bottom edge"
                );
                assert!(
                    result[0].origin.x + result[0].size.width <= VIEW.width
                        && result[0].origin.y + result[0].size.height <= VIEW.height,
                    "reanchored popup stays inside the receiving native viewport"
                );
                arm_reconcile_walk_log_for_test(false);
                let _ = layout_work_counts_for_test();
                capture_draw(&mut warm.app, &mut warm.backbuffer, None);
                assert_eq!(
                    layout_work_counts_for_test(),
                    (0, 0),
                    "settled reveal then idles"
                );
                assert_eq!(
                    geometry(&warm),
                    result,
                    "idle does not repair a stale first frame"
                );
                result
            }; // Each app is dropped before another receiving owner is constructed.
            assert_eq!(
                warm_result, cold_result,
                "first final warm reveal has fresh-open extent, anchor and child geometry"
            );
        });
    }
    #[test]
    fn oversized_intrinsic_structural_popup_keeps_its_final_extent_and_clamps_origin() {
        on_main(|| {
            openapp_widgets::install_bundled_widget_catalog_if_absent();
            openapp_text::install_default_text_model_registry_factory();
            let mut rig = mounted(1, VIEW.height + 100.0, None);
            let actual = geometry(&rig);
            assert!(
                actual[1].size.height > VIEW.height,
                "premise: real structural content and its chrome exceed the viewport"
            );
            assert_eq!(actual[0], actual[1],
                "popup publication uses its actual solved structural root, not a separately clipped wrapper");
            assert_eq!(
                actual[0].origin.y, 0.0,
                "documented oversized popup anchor clamps origin without shrinking its extent"
            );
            assert_eq!(
                actual[2].size.height,
                VIEW.height + 100.0,
                "actual child declaration remains intact"
            );
            let _ = layout_work_counts_for_test();
            capture_draw(&mut rig.app, &mut rig.backbuffer, None);
            assert_eq!(layout_work_counts_for_test(), (0, 0));
            assert_eq!(
                geometry(&rig),
                actual,
                "cached placement preserves final extent and origin"
            );
        });
    }
}
