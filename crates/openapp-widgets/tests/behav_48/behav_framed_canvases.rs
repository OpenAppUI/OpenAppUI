//! The canvas of the timeline and the node graph, framed by a command of its
//! view: it settles, whatever the zoom, and stays where it is while something
//! on it is dragged.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::Key;
use openapp_scene::{ScenePixelUnit, SceneViewHandle};
use openapp_signals::Signal;
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{
    GraphDocument, GraphNode, GraphNodeId, NodeGraph, TimelineClip, TimelineClipId,
    TimelineDocument, TimelineTimebase, TimelineTrack, TimelineTrackId, TimelineView,
};

use crate::common::on_main;
use crate::style_support::canvas_editor_fixtures as fixtures;

type Harness = HeadlessHarness<WidgetApp>;

fn frames(h: &mut Harness) {
    for _ in 0..4 {
        let _ = h.tick();
    }
}

/// `build`'s editor on a large window, and the view of its canvas.
fn mount(
    build: impl Fn() -> (Box<dyn Widget>, SceneViewHandle) + 'static,
) -> (Harness, SceneViewHandle) {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    let view = Rc::new(RefCell::new(None));
    let slot = view.clone();
    let app = WidgetApp::new(move || {
        let (editor, handle) = build();
        *slot.borrow_mut() = Some(handle);
        WidgetApp::root(editor)
    });
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 1000.0,
        height: 700.0,
    })
    .unpainted()
    .install(app);
    frames(&mut h);
    let view = view.borrow().clone().expect("built");
    (h, view)
}

fn timeline() -> (Box<dyn Widget>, SceneViewHandle) {
    let editor = fixtures::timeline();
    let view = editor.handle().view_handle();
    (Box::new(editor), view)
}
fn unmarked() -> (Box<dyn Widget>, SceneViewHandle) {
    let track = TimelineTrack::new(TimelineTrackId::new(1), "Track");
    let clip = TimelineClip::new(TimelineClipId::new(10), track.id, "Clip", 0, 2000);
    let document = TimelineDocument::new(TimelineTimebase::default(), vec![track], vec![clip]);
    let editor = TimelineView::new(Signal::new(document)).unwrap();
    let view = editor.handle().view_handle();
    (Box::new(editor), view)
}
fn graph() -> (Box<dyn Widget>, SceneViewHandle) {
    let editor = fixtures::graph();
    let view = editor.handle().view_handle();
    (Box::new(editor), view)
}

type Build = fn() -> (Box<dyn Widget>, SceneViewHandle);
const EDITORS: [(&str, Build); 2] = [("timeline", timeline), ("graph", graph)];

/// Somewhere on the canvas of each of them.
const CANVAS: Point = Point::new(400.0, 350.0);

#[test]
fn a_fitted_editor_shows_its_content_and_settles() {
    on_main(|| {
        type Fit = fn(&SceneViewHandle) -> bool;
        let fits: [(&str, Fit); 3] = [
            ("fit", |view| view.fit_content(16.0)),
            ("width", |view| view.fit_width(16.0)),
            ("actual size", |view| {
                view.actual_size(ScenePixelUnit::Logical)
            }),
        ];
        for (name, build) in EDITORS {
            for (command, fit) in fits {
                let (mut h, view) = mount(build);
                view.pan_by(-3000.0, 900.0);
                frames(&mut h);
                assert!(fit(&view), "{name}: {command}");
                let framed = view.viewport_peek();
                frames(&mut h);
                assert_eq!(view.viewport_peek(), framed, "{name}: {command} settled");
                let content = view.content_bounds().expect("there is content");
                let middle = framed.to_affine().transform_point(Point::new(
                    content.origin.x + content.size.width / 2.0,
                    content.origin.y + content.size.height / 2.0,
                ));
                let centre = view.viewport_center();
                assert!(
                    (middle.x - centre.x).abs() < 1.0,
                    "{name}: {command}: the content is at {middle:?}, the middle at {centre:?}"
                );
            }
        }
    });
}

#[test]
fn zero_after_zooming_shows_an_editor_at_its_actual_size() {
    on_main(|| {
        let editors = [("timeline without markers", unmarked as Build)];
        for (name, build) in EDITORS.into_iter().chain(editors) {
            let (mut h, view) = mount(build);
            let _ = h.click_at(CANVAS);
            for zoom in ["-", "+"] {
                for _ in 0..12 {
                    let _ = h.press_key(Key::Character(zoom.into()));
                    frames(&mut h);
                }
                assert_ne!(view.viewport_peek().zoom().get(), 1.0, "{name}: {zoom}");
                let _ = h.press_key(Key::Character("0".into()));
                frames(&mut h);
                assert_eq!(view.viewport_peek().zoom().get(), 1.0, "{name}: {zoom}");
            }
        }
    });
}

#[test]
fn a_dragged_node_stays_under_the_pointer_in_a_fitted_graph() {
    on_main(|| {
        let nodes = vec![
            GraphNode::new(GraphNodeId::new(1), "Source", 20.0, 30.0),
            GraphNode::new(GraphNodeId::new(2), "Result", 250.0, 100.0),
        ];
        let document = Signal::new(GraphDocument::new(nodes, vec![], vec![]));
        let bound = document.clone();
        let (mut h, view) = mount(move || {
            let editor = NodeGraph::new(bound.clone()).unwrap();
            let view = editor.handle().view_handle();
            (Box::new(editor) as Box<dyn Widget>, view)
        });
        assert!(view.actual_size(ScenePixelUnit::Logical));
        frames(&mut h);
        let framed = view.viewport_peek();
        let canvas = h
            .ax_hits()
            .into_iter()
            .find(|hit| hit.node.name.as_deref() == Some("Source"))
            .and_then(|hit| hit.bounds)
            .expect("the node is on the screen");
        let from = Point::new(canvas.origin.x + 60.0, canvas.origin.y + 15.0);
        let _ = h.mouse_down(from);
        for step in 1..=5 {
            let _ = h.mouse_move(Point::new(from.x - 10.0 * step as f32, from.y));
            frames(&mut h);
            assert_eq!(view.viewport_peek(), framed, "step {step}");
        }
        let _ = h.mouse_up(Point::new(from.x - 50.0, from.y));
        frames(&mut h);
        assert_eq!(
            document.peek().nodes[0].x,
            -30.0,
            "as far as the pointer went"
        );
        assert_ne!(view.viewport_peek(), framed, "then it is centred again");
    });
}
