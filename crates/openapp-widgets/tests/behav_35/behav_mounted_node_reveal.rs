//! **`MountedNode::reveal` — a node reveals a rect of itself in its nearest
//! declared viewport, through the ONE walk the focus reveal uses** (card
//! `w5-14c` group B).
//!
//! A node that is not focused (a search hit, a log tail, a tree row a model
//! change selected) asks to bring a rect of itself into view. It must not get
//! a controller, and its reveal must follow the SAME rule as the reveal of a
//! newly focused node: one walk, one rule. Since card `w7-15a` that rule is
//! the CHAINED walk: every enclosing viewport reveals in turn, each with the
//! rect the target occupies in the inner viewport's box — so an outer
//! viewport that already shows the inner box stays put (this file's nested
//! fixture, and `behav_scroll_focus_into_view::b4_*`), and one that does not
//! brings it in (`behav_w715a_reveal_chains_through_nested_viewports`).
//!
//! A reveal is not a user scroll: it bumps no `user_scroll` generation (so no
//! autohiding bar flashes). A rect already visible moves nothing and arms no
//! wake; a node with no declared viewport above it reveals nothing.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::Painter;
use openapp_platform::{App, NextWake, WindowId};
use openapp_widget::{
    MountCtx, MountedNode, PaintCtx, Renderable, Runtime, Sizable, Widget, WidgetApp, WidgetHandle,
};
use openapp_widgets::{column, container, scroll_area, spacer_of, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const VIEWPORT: Size = Size {
    width: 300.0,
    height: 200.0,
};

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(n).expect("non-zero"))
}

/// A `height`-tall target that keeps its `MountedNode`.
struct Target {
    height: f32,
    sink: Rc<Cell<Option<MountedNode>>>,
}
impl Renderable for Target {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Target {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 100.0,
            height: self.height,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "Target"
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn mount(&self, mount: &MountCtx<'_>) {
        self.sink.set(Some(mount.mounted_node()));
    }
}

fn target(height: f32) -> (Target, Rc<Cell<Option<MountedNode>>>) {
    let sink = Rc::new(Cell::new(None));
    (
        Target {
            height,
            sink: Rc::clone(&sink),
        },
        sink,
    )
}

fn frame(runtime: &mut Runtime) {
    let mut painter = MockPainter::new();
    runtime.tick(&[], VIEWPORT, &mut painter as &mut dyn Painter);
}

/// A runtime whose root is built by `build`, laid out and painted once.
fn mounted(raw: u64, build: impl FnOnce() -> Box<dyn Widget> + 'static) -> (Runtime, WidgetId) {
    let mut runtime = Runtime::new(wid(raw));
    let root = runtime.scope_run(build);
    let (root_id, _) = runtime.insert_dyn_scoped(root);
    runtime.set_root(root_id);
    runtime.layout(VIEWPORT);
    frame(&mut runtime);
    (runtime, root_id)
}

// SEAM-TEST-TAXONOMY: cell=REVEAL × L6; kind=mechanism-witness; mechanism=a node's rect below the fold is revealed in its nearest declared viewport through MountedNode::reveal, and the reveal is not a user scroll (no user_scroll bump)
#[test]
fn a_rect_below_the_fold_is_revealed_and_is_not_a_user_scroll() {
    on_main(|| {
        let controller = ScrollController::new();
        let c = controller.clone();
        // A 60 px target 700 px down a column, far below the 200 px viewport.
        let (node, sink) = target(60.0);
        let (mut runtime, _) = mounted(9201, move || {
            Box::new(scroll_area(column().child(spacer_of(700.0)).child(node)).with_controller(c))
        });
        let handle = sink.get().expect("the target mounted");
        let generation = controller.user_scroll_signal().get();
        assert_eq!(
            controller.offset_signal().get().y,
            0.0,
            "precondition: the viewport starts at the top"
        );

        // The band 30..50 of the target's OWN space = content 730..750.
        handle.reveal(openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
            0.0, 30.0, 10.0, 20.0,
        ));
        frame(&mut runtime);
        frame(&mut runtime);
        let off = controller.offset_signal().get().y;
        assert!(
            off <= 730.0 && off + VIEWPORT.height >= 750.0,
            "the revealed band (content 730..750) must lie inside the viewport; offset.y = {off}"
        );
        assert_eq!(
            controller.user_scroll_signal().get(),
            generation,
            "a reveal is not a user scroll: the user_scroll generation must not move"
        );
    });
}

/// The nested pair of `b4`: an OUTER viewport whose first child is a 200 px
/// INNER viewport with the target 800 px down, then 2000 px of outer content.
fn nested(
    raw: u64,
) -> (
    Runtime,
    WidgetId,
    ScrollController,
    ScrollController,
    MountedNode,
) {
    let inner = ScrollController::new();
    let outer = ScrollController::new();
    let (ic, oc) = (inner.clone(), outer.clone());
    let (node, sink) = target(40.0);
    let (runtime, root) = mounted(raw, move || {
        Box::new(
            scroll_area(
                column()
                    .child(
                        container().height(200.0).body(
                            scroll_area(column().child(spacer_of(800.0)).child(node))
                                .with_controller(ic),
                        ),
                    )
                    .child(spacer_of(2000.0)),
            )
            .with_controller(oc),
        )
    });
    let handle = sink.get().expect("the target mounted");
    (runtime, root, inner, outer, handle)
}

// SEAM-TEST-TAXONOMY: cell=REVEAL × L6; kind=mechanism-witness; mechanism=ONE reveal rule: over the same nested viewport pair the focus door and the rect door land the SAME offsets — the inner scrolls, the outer (already showing the inner box) does not move
#[test]
fn the_focus_door_and_the_rect_door_land_the_same_nested_offsets() {
    on_main(|| {
        // Door 1: focus the target.
        let (mut by_focus, root, inner_f, outer_f, _) = nested(9202);
        let id = {
            by_focus
                .find(openapp_platform::query::Query::type_name("Target").in_subtree(root))
                .first()
                .copied()
                .expect("find: declared query target is present")
        };
        by_focus
            .focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(id));
        frame(&mut by_focus);
        frame(&mut by_focus);
        // Door 2: the same target reveals its whole rect.
        let (mut by_rect, _, inner_r, outer_r, handle) = nested(9203);
        handle.reveal(openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
            0.0, 0.0, 100.0, 40.0,
        ));
        frame(&mut by_rect);
        frame(&mut by_rect);

        let focus_offsets = (
            inner_f.offset_signal().get().y,
            outer_f.offset_signal().get().y,
        );
        let rect_offsets = (
            inner_r.offset_signal().get().y,
            outer_r.offset_signal().get().y,
        );
        assert!(
            focus_offsets.0 > 0.0,
            "precondition: the focus door revealed in the inner viewport"
        );
        assert_eq!(
            rect_offsets, focus_offsets,
            "one reveal rule: the rect door must land the focus door's (inner, outer) offsets"
        );
        assert!(
            rect_offsets.1.abs() <= 0.5,
            "the inner box already shows inside the outer viewport, so the chained walk leaves the outer at rest; outer offset.y = {}",
            rect_offsets.1
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=REVEAL × L6; kind=mechanism-witness; mechanism=a node with no declared viewport above it reveals nothing and nothing panics
#[test]
fn a_reveal_with_no_viewport_above_does_nothing() {
    on_main(|| {
        let (node, sink) = target(60.0);
        let (mut runtime, _) = mounted(9204, move || Box::new(node));
        let handle = sink.get().expect("the target mounted");
        handle.reveal(openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
            0.0, 30.0, 10.0, 20.0,
        ));
        frame(&mut runtime);
        frame(&mut runtime);
    });
}

// SEAM-TEST-TAXONOMY: cell=REVEAL × L6; kind=mechanism-witness; mechanism=a rect already visible moves no offset and arms no wake: the loop answers Idle after the reveal is drained
#[test]
fn an_already_visible_rect_moves_nothing_and_arms_no_wake() {
    on_main(|| {
        let controller = ScrollController::new();
        let c = controller.clone();
        let sink: Rc<Cell<Option<MountedNode>>> = Rc::new(Cell::new(None));
        let app_sink = Rc::clone(&sink);
        let app = WidgetApp::new(move || {
            let node = Target {
                height: 60.0,
                sink: Rc::clone(&app_sink),
            };
            // The target at the top of an overflowing column: visible.
            WidgetApp::root(
                scroll_area(column().child(node).child(spacer_of(700.0)))
                    .with_controller(c.clone()),
            )
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = VIEWPORT;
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
        // Past the mount flash's autohide deadline (the bar's own wake).
        let _ = h.advance(std::time::Duration::from_secs(3));
        let mut settled = false;
        for _ in 0..8 {
            if matches!(App::about_to_wait(h.app_mut()), NextWake::Idle) {
                settled = true;
                break;
            }
            h.tick();
        }
        assert!(settled, "precondition: the app settles to Idle");
        let handle = sink.get().expect("the target mounted");

        handle.reveal(openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
            0.0, 20.0, 10.0, 20.0,
        ));
        let wake = App::about_to_wait(h.app_mut());
        assert_eq!(
            controller.offset_signal().get().y,
            0.0,
            "a visible rect must not move the viewport"
        );
        assert!(
            matches!(wake, NextWake::Idle),
            "revealing a visible rect must arm no wake; got {wake:?}"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=REVEAL × L8; kind=mechanism-witness; mechanism=ONE up-walk: the runtime has exactly one walk that looks for the nearest declared children viewport and exactly one call that reveals through it — the focus reveal is a caller, not a second walk
#[test]
fn the_focus_reveal_and_the_rect_reveal_share_one_walk() {
    let src = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../openapp-widget/src/runtime.rs"
    ))
    .expect("read runtime.rs");
    let walks = src.matches(".filter(|v| v.has_children())").count();
    let reveals = src.matches("viewport.reveal(").count();
    assert_eq!(
        walks, 1,
        "exactly one viewport up-walk in runtime.rs; found {walks}"
    );
    assert_eq!(
        reveals, 1,
        "exactly one reveal through a declared viewport in runtime.rs; found {reveals}"
    );
    let focus = src
        .split("fn reveal_focused_into_view(")
        .nth(1)
        .and_then(|rest| rest.split("\n    fn ").next())
        .expect("reveal_focused_into_view exists");
    assert!(
        focus.contains("self.reveal_through_viewports("),
        "the focus reveal must call the one walk (`reveal_through_viewports`)"
    );
}
