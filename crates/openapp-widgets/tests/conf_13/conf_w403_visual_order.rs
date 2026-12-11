//! Current-API baseline for real runtime owner ordering. No LiveRoot API is
//! referenced. Two generic GridEditControl hosts deliberately keep independent
//! tokens live; SheetView's separate commit-on-outside-click policy is not under
//! test. Grid order is observed within this committed map, never sorted.
use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint};
use openapp_platform::App;
use openapp_signals::Signal;
use openapp_widget::{
    GridEditControl, OverlayOrigin, PaintCtx, Popup, PopupAnchor, Renderable, Sizable, Widget,
    WidgetApp,
};
use openapp_widgets::{column, container, modal_dialog, Styled};
use openapp_widgets_testkit::on_main;
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
};

const VIEW: Size = Size {
    width: 800.0,
    height: 600.0,
};
const OVERLAP: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(360.0, 270.0),
    size: Size {
        width: 80.0,
        height: 40.0,
    },
};
const COLORS: [u32; 8] = [
    0xff13579b, 0xff2468ac, 0xff3579bd, 0xff468ace, 0xff579bdf, 0xff68ace1, 0xff79bdf2, 0xff8ace13,
];
type Id = openapp_widget::IdPublication;

struct Fill {
    color: u32,
    size: Size,
    id: Id,
}
impl Renderable for Fill {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::from_rgba_u32(self.color)));
    }
}
impl Widget for Fill {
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
        Some(openapp_widget::IntrinsicSize::rigid(self.size))
    }
    fn is_focusable(&self) -> bool {
        true
    }
}
struct Host {
    token: Signal<Option<u64>>,
    id: Id,
    editor: Id,
    color: u32,
}
impl Renderable for Host {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Host {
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
        Some(openapp_widget::IntrinsicSize::rigid(OVERLAP.size))
    }
    fn as_grid_edit_control(&self) -> Option<GridEditControl> {
        let editor = self.editor.clone();
        let color = self.color;
        Some(GridEditControl::new(
            self.token.read_only(),
            Rc::new(move || {
                Box::new(Fill {
                    color,
                    size: OVERLAP.size,
                    id: editor.clone(),
                })
            }),
            Rc::new(|| Some(OVERLAP)),
        ))
    }
}
fn draw(app: &mut WidgetApp, background: &Signal<Color>) -> MockPainter {
    let window = app.primary_window();
    // A real root paint input changes on every capture, owing full-viewport
    // damage without any private dirty-bit or geometry access.
    let next = if background.peek() == Color::rgb(23, 23, 23) {
        Color::rgb(24, 24, 24)
    } else {
        Color::rgb(23, 23, 23)
    };
    background.set(next);
    let mut painter = MockPainter::new();
    app.draw(window, &mut painter, VIEW);
    let viewport = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::ZERO,
        size: VIEW,
    };
    let runtime = app.runtime(window).unwrap();
    assert_eq!(
        runtime
            .bounds_for_test_support()
            .get(runtime.root().unwrap()),
        Some(viewport)
    );
    assert!(
        painter.calls.iter().any(|call| matches!(call,
        PaintCall::FillRect { rect, paint: Paint::Solid(color) }
        | PaintCall::FillRrect { rect, paint: Paint::Solid(color), .. }
        if *rect == viewport && *color == next)),
        "the changed root background genuinely paints the full viewport"
    );
    painter
}

fn colored_order(painter: &MockPainter) -> Vec<u32> {
    painter
        .calls
        .iter()
        .filter_map(|call| {
            let PaintCall::FillRect {
                rect,
                paint: Paint::Solid(color),
            } = call
            else {
                return None;
            };
            COLORS
                .into_iter()
                .find(|rgba| *color == Color::from_rgba_u32(*rgba))
                .inspect(|_| {
                    assert!(
                        rect.size.width > 0.0 && rect.size.height > 0.0,
                        "each observed fill has actual geometry"
                    );
                })
        })
        .collect()
}

#[test]
fn committed_visual_order_matches_paint_and_hits_with_two_independent_editors() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let background = Signal::new(Color::rgb(23, 23, 23));
        let va = Signal::new(false);
        let vb = Signal::new(false);
        let ta = Signal::new(None);
        let tb = Signal::new(None);
        let ids: Vec<Id> = (0..8)
            .map(|_| openapp_widget::IdPublication::new())
            .collect();
        let host_a = openapp_widget::IdPublication::new();
        let host_b = openapp_widget::IdPublication::new();
        let mut app = WidgetApp::new_once({
            let va = va.clone();
            let vb = vb.clone();
            let ta = ta.clone();
            let tb = tb.clone();
            let ids = ids.clone();
            let host_a = host_a.clone();
            let host_b = host_b.clone();
            let background = background.clone();
            move || {
                WidgetApp::root(
                    container()
                        .width(VIEW.width)
                        .height(VIEW.height)
                        .background(background)
                        .corner_radius(0.0)
                        .body(
                            column()
                                .width(VIEW.width)
                                .height(VIEW.height)
                                .child(modal_dialog(
                                    va,
                                    Fill {
                                        color: COLORS[0],
                                        size: OVERLAP.size,
                                        id: ids[0].clone(),
                                    },
                                ))
                                .child(modal_dialog(
                                    vb,
                                    Fill {
                                        color: COLORS[1],
                                        size: OVERLAP.size,
                                        id: ids[1].clone(),
                                    },
                                ))
                                .child(Host {
                                    token: ta,
                                    id: host_a,
                                    editor: ids[2].clone(),
                                    color: COLORS[2],
                                })
                                .child(Host {
                                    token: tb,
                                    id: host_b,
                                    editor: ids[3].clone(),
                                    color: COLORS[3],
                                }),
                        ),
                )
            }
        });
        let window = app.primary_window();
        draw(&mut app, &background);
        let modal_ids = {
            let runtime = app.runtime(window).unwrap();
            let arena = runtime.arena();
            let mut root_children = Vec::new();
            arena
                .get(runtime.root().unwrap())
                .unwrap()
                .children(&mut root_children);
            assert_eq!(
                root_children.len(),
                1,
                "one explicit background wrapper around the original column"
            );
            let mut children = Vec::new();
            arena.get(root_children[0]).unwrap().children(&mut children);
            assert_eq!(children.len(), 4);
            [children[0], children[1]]
        };
        va.set(true);
        draw(&mut app, &background);
        vb.set(true);
        draw(&mut app, &background);
        assert_eq!(
            app.runtime(window).unwrap().dialog_stack_ids_for_test(),
            modal_ids
        );
        ta.set(Some(11));
        tb.set(Some(22));
        draw(&mut app, &background);
        {
            let runtime = app.runtime(window).unwrap();
            assert_eq!(
                runtime.grid_editor_mount_count(),
                2,
                "independent host tokens coexist in one runtime"
            );
            assert_eq!(
                runtime.grid_editor_id_for_host(host_a.read_only().peek().unwrap()),
                ids[2].read_only().peek()
            );
            assert_eq!(
                runtime.grid_editor_id_for_host(host_b.read_only().peek().unwrap()),
                ids[3].read_only().peek()
            );
            for editor in &ids[2..4] {
                assert_eq!(
                    runtime
                        .bounds_for_test_support()
                        .get(editor.read_only().peek().unwrap()),
                    Some(OVERLAP)
                );
            }
        }
        let popup_a = app.runtime_mut(window).unwrap().push_popup(
            Popup::new(Fill {
                color: COLORS[4],
                size: OVERLAP.size,
                id: ids[4].clone(),
            })
            .anchor(PopupAnchor::AtPoint(openapp_geo::Point::new(360.0, 270.0))),
            OverlayOrigin::Window,
        );
        let popup_b = app.runtime_mut(window).unwrap().push_popup(
            Popup::new(Fill {
                color: COLORS[5],
                size: OVERLAP.size,
                id: ids[5].clone(),
            })
            .anchor(PopupAnchor::AtPoint(openapp_geo::Point::new(360.0, 270.0))),
            OverlayOrigin::Window,
        );
        for index in 6..8 {
            let id = ids[index].clone();
            app.install_detached(window, OverlayOrigin::Window, move || Fill {
                color: COLORS[index],
                size: VIEW,
                id,
            });
        }
        let first = draw(&mut app, &background);
        let runtime = app.runtime(window).unwrap();
        assert_eq!(runtime.popup_stack_depth(), 2);
        assert_eq!(
            runtime.grid_editor_mount_count(),
            2,
            "popup focus does not erase unrelated edit tokens"
        );
        let mut committed: Vec<_> = runtime
            .bounds_for_test_support()
            .overlay_z_topmost_first()
            .collect();
        committed.reverse(); // existing bottom-to-top paint order
        assert_eq!(
            committed.len(),
            8,
            "every real owner is represented exactly once"
        );
        assert_eq!(&committed[..2], &modal_ids);
        let expected_editors: HashSet<_> = ids[2..4]
            .iter()
            .map(|id| id.read_only().peek().unwrap())
            .collect();
        assert_eq!(
            committed[2..4].iter().copied().collect::<HashSet<_>>(),
            expected_editors
        );
        assert_eq!(
            &committed[4..6],
            &[popup_a.widget_id(), popup_b.widget_id()]
        );
        assert_eq!(
            &committed[6..],
            &[
                ids[6].read_only().peek().unwrap(),
                ids[7].read_only().peek().unwrap()
            ]
        );
        let owners = [
            modal_ids[0],
            modal_ids[1],
            ids[2].read_only().peek().unwrap(),
            ids[3].read_only().peek().unwrap(),
            popup_a.widget_id(),
            popup_b.widget_id(),
            ids[6].read_only().peek().unwrap(),
            ids[7].read_only().peek().unwrap(),
        ];
        let colors: HashMap<_, _> = owners.into_iter().zip(COLORS).collect();
        let expected: Vec<_> = committed.iter().map(|id| colors[id]).collect();
        assert_eq!(colored_order(&first), expected,
            "actual fills follow committed modal→grid→popup→presenter order; grid tie order is not invented");
        let point = openapp_geo::space::Point::new(400.0, 290.0);
        let hits = runtime.hit_chain(point);
        assert_eq!(
            hits.first().map(|hit| hit.widget),
            ids[7].read_only().peek(),
            "last ordinary presenter is topmost"
        );
        let hit_editors: Vec<_> = hits
            .iter()
            .map(|hit| hit.widget)
            .filter(|id| expected_editors.contains(id))
            .collect();
        assert_eq!(
            hit_editors,
            committed[2..4].iter().rev().copied().collect::<Vec<_>>(),
            "both overlapping editors are hit in the reverse of their actual paint order"
        );
        let second = draw(&mut app, &background);
        let mut next: Vec<_> = app
            .runtime(window)
            .unwrap()
            .bounds_for_test_support()
            .overlay_z_topmost_first()
            .collect();
        next.reverse();
        assert_eq!(
            next, committed,
            "unchanged membership preserves the same map's committed order"
        );
        assert_eq!(colored_order(&second), expected);
    });
}
