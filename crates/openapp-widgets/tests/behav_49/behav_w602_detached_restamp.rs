//! Proven same-size edits must stay paint-only in each retained detached owner.
//! Resize then compares complete fixture geometry to independent new/old inputs.
use openapp_geo::{Insets, Size, WidgetId};
use std::{cell::Cell, rc::Rc};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_geo::space::Point;
use openapp_paint::test_support::MockPainter;
use openapp_platform::App;
use openapp_signals::Signal;
use openapp_widget::test_support::layout_work_counts_for_test;
use openapp_widget::{
    FlexDirection, GridEditControl, ModalControl, OverlayOrigin, PaintCtx, Renderable,
    TaffyStyleContribution, Widget, WidgetApp, WidgetArena,
};
use openapp_widgets_testkit::on_main;
const WIDE: Size = Size {
    width: 200.0,
    height: 300.0,
};
const NARROW: Size = Size {
    width: 108.0,
    height: 300.0,
};
type Id = openapp_widget::IdPublication;
#[derive(Clone, Copy, Debug)]
enum Kind {
    Modal,
    Presenter,
    Grid,
}
struct Leaf {
    marker: Signal<u32>,
    painted: Rc<Cell<u32>>,
}
impl Renderable for Leaf {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.painted.set(self.marker.get());
    }
}
impl Widget for Leaf {
    fn type_name(&self) -> &'static str {
        "W602DetachedWrapLeaf"
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let glyphs: f32 = if self.marker.get() == 0 { 20.0 } else { 25.0 };
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let width = input.width;
            let size = {
                match width {
                    Some(width) => Size {
                        width: (glyphs * 10.0).min(width),
                        height: (glyphs / (width / 10.0).floor().max(1.0)).ceil() * 20.0,
                    },
                    None => Size {
                        width: glyphs * 10.0,
                        height: 20.0,
                    },
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}
struct Body {
    id: Id,
    marker: Signal<u32>,
    painted: Rc<Cell<u32>>,
    visible: Option<Signal<bool>>,
    child: Option<WidgetId>,
}
impl Renderable for Body {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Body {
    fn type_name(&self) -> &'static str {
        "W602DetachedBody"
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.publish_id(&self.id);
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.child);
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.child = Some(
            arena
                .insert_dyn(Box::new(Leaf {
                    marker: self.marker.clone(),
                    painted: self.painted.clone(),
                }))
                .0,
        );
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::flex(FlexDirection::Column).with_padding(Insets::uniform(4.0)))
    }
    fn as_modal_control(&self) -> Option<ModalControl> {
        self.visible.as_ref().map(|visible| {
            ModalControl::new(visible.clone())
                .dismiss_on_escape(false)
                .dismiss_on_outside_click(false)
        })
    }
}
struct GridHost {
    token: Signal<Option<u64>>,
    anchor: Rc<Cell<Rect>>,
    build: Rc<dyn Fn() -> Box<dyn Widget>>,
}
impl Renderable for GridHost {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for GridHost {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn as_grid_edit_control(&self) -> Option<GridEditControl> {
        let anchor = self.anchor.clone();
        Some(GridEditControl::new(
            self.token.read_only(),
            self.build.clone(),
            Rc::new(move || Some(anchor.get())),
        ))
    }
}
struct Rig {
    app: WidgetApp,
    marker: Signal<u32>,
    painted: Rc<Cell<u32>>,
    root: WidgetId,
    leaf: WidgetId,
    anchor: Rc<Cell<Rect>>,
}
fn draw(rig: &mut Rig, view: Size) {
    let window = rig.app.primary_window();
    rig.app.draw(window, &mut MockPainter::new(), view);
}
fn rig(kind: Kind, value: u32, view: Size) -> Rig {
    let marker = Signal::new(value);
    let painted = Rc::new(Cell::new(u32::MAX));
    let id = openapp_widget::IdPublication::new();
    let anchor = Rc::new(Cell::new(Rect {
        origin: Point::ZERO,
        size: view,
    }));
    let build = {
        let marker = marker.clone();
        let painted = painted.clone();
        let id = id.clone();
        move || Body {
            id: id.clone(),
            marker: marker.clone(),
            painted: painted.clone(),
            visible: matches!(kind, Kind::Modal).then(|| Signal::new(true)),
            child: None,
        }
    };
    let mut app = match kind {
        Kind::Modal => {
            WidgetApp::new_once(move || WidgetApp::root(openapp_widgets::container().body(build())))
        }
        Kind::Presenter => {
            let app = WidgetApp::new_once(|| WidgetApp::root(openapp_widgets::container()));
            let window = app.primary_window();
            app.with_detached(window, OverlayOrigin::Window, build)
        }
        Kind::Grid => {
            let anchor = anchor.clone();
            WidgetApp::new_once(move || {
                WidgetApp::root(GridHost {
                    token: Signal::new(Some(1)),
                    anchor,
                    build: Rc::new(move || Box::new(build())),
                })
            })
        }
    };
    for _ in 0..3 {
        let window = app.primary_window();
        app.draw(window, &mut MockPainter::new(), view);
    }
    let root = id
        .read_only()
        .peek()
        .expect("fixture mounted through its requested owner");
    let runtime = app.runtime(app.primary_window()).unwrap();
    assert_ne!(
        runtime.root(),
        Some(root),
        "fixture must actually be detached"
    );
    let mut children = Vec::new();
    runtime.arena().get(root).unwrap().children(&mut children);
    assert_eq!(children.len(), 1);
    let leaf = children[0];
    match kind {
        Kind::Modal => assert_eq!(runtime.dialog_stack_depth(), 1),
        Kind::Grid => assert_eq!(runtime.grid_editor_mount_count(), 1),
        Kind::Presenter => {}
    }
    assert!(runtime
        .root_solve_work_for_test()
        .iter()
        .any(|(id, _, _, count)| *id == root && *count > 0));
    Rig {
        app,
        marker,
        painted,
        root,
        leaf,
        anchor,
    }
}
fn snapshot(rig: &Rig) -> Vec<[u32; 4]> {
    let runtime = rig.app.runtime(rig.app.primary_window()).unwrap();
    [rig.root, rig.leaf]
        .map(|id| {
            let r = runtime.bounds_for_test_support().get(id).unwrap();
            [
                r.origin.x.to_bits(),
                r.origin.y.to_bits(),
                r.size.width.to_bits(),
                r.size.height.to_bits(),
            ]
        })
        .to_vec()
}
fn work(rig: &Rig) -> u64 {
    rig.app
        .runtime(rig.app.primary_window())
        .unwrap()
        .root_solve_work_for_test()
        .into_iter()
        .find(|(id, _, _, _)| *id == rig.root)
        .unwrap()
        .3
}
fn check(kind: Kind) {
    on_main(move || {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut warm = rig(kind, 0, WIDE);
        let original = snapshot(&warm);
        let original_work = work(&warm);
        assert_eq!(
            &original[1][2..],
            &[192.0_f32.to_bits(), 40.0_f32.to_bits()]
        );
        let _ = layout_work_counts_for_test();
        draw(&mut warm, WIDE);
        assert_eq!(
            layout_work_counts_for_test(),
            (0, 0),
            "{kind:?} idle baseline"
        );
        warm.marker.set(2);
        let window = warm.app.primary_window();
        let runtime = warm.app.runtime_mut(window).unwrap();
        runtime.flush_signals();
        let dirty = runtime.arena().dirty_bits_for(warm.leaf).unwrap();
        assert!(
            dirty.paint_dirty() && !dirty.layout_dirty(),
            "{kind:?} must prove the actual owner-memo downgrade"
        );
        let _ = layout_work_counts_for_test();
        draw(&mut warm, WIDE);
        assert_eq!(
            layout_work_counts_for_test(),
            (0, 0),
            "{kind:?} proven equal-size edit must not solve"
        );
        assert_eq!(
            work(&warm),
            original_work,
            "{kind:?} actual root invocation stays unchanged"
        );
        assert_eq!(warm.painted.get(), 2, "new content must paint");
        assert_eq!(snapshot(&warm), original);
        for _ in 0..2 {
            let _ = layout_work_counts_for_test();
            draw(&mut warm, WIDE);
            assert_eq!(
                layout_work_counts_for_test(),
                (0, 0),
                "{kind:?} queued closure survives idle without work"
            );
        }
        warm.anchor.set(Rect {
            origin: Point::ZERO,
            size: NARROW,
        });
        let _ = layout_work_counts_for_test();
        draw(&mut warm, NARROW);
        let measured = layout_work_counts_for_test();
        assert!(measured.0 > 0 && measured.1 > 0);
        assert_eq!(
            work(&warm),
            original_work + 1,
            "{kind:?} dirty resize invokes its retained root exactly once"
        );
        let candidate = snapshot(&warm);
        assert_eq!(
            &candidate[1][2..],
            &[100.0_f32.to_bits(), 60.0_f32.to_bits()],
            "{kind:?} consumes NEW closure on resize"
        );
        let cold = rig(kind, 2, NARROW);
        let old = rig(kind, 0, NARROW);
        assert_eq!(
            snapshot(&old)[1][3],
            40.0_f32.to_bits(),
            "old-content control must differ"
        );
        assert_eq!(
            candidate,
            snapshot(&cold),
            "{kind:?} complete fixture geometry matches independent cold owner"
        );
        assert!(
            warm.app
                .runtime(warm.app.primary_window())
                .unwrap()
                .check_root_layouts_for_test()
                .unwrap()
                >= 2
        );
    });
}
#[test]
fn modal_same_size_work_and_resize_cold_control() {
    check(Kind::Modal);
}
#[test]
fn presenter_same_size_work_and_resize_cold_control() {
    check(Kind::Presenter);
}
#[test]
fn grid_same_size_work_and_resize_cold_control() {
    check(Kind::Grid);
}
