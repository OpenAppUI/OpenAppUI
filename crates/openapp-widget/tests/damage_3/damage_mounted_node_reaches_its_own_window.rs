//! **A content-damage request repaints its OWN window's node, never another
//! window's (card `w5-14c` group B, the content half of `w5-12`).**
//!
//! Widget ids are per-arena: two windows mint the same `WidgetId` for their
//! first nodes. A damage request that names only the id cannot say which
//! window it means, so a drain that routes on "my arena holds a live node
//! with this id" hands it to whichever window drains first: that window
//! repaints a node nobody asked about, and the intended window stays stale.
//! The request must carry its window, and each drain must take only its own.
//!
//! Arms: a request for a node REMOVED from its window is dropped (never
//! applied to the other window's colliding node, nor, by its own window's
//! drain, to the live node now painting where the gone one did); a request
//! whose WINDOW is gone is dropped the same way, and does not stay queued.
//!
//! Pinned on the invariant — which window paints — never on rect numbers.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::MockPainter;
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{PaintCtx, Renderable, RepaintHandle, Runtime, Widget};

use openapp_test_worker::on_main;

const SIDE: f32 = 40.0;
const VIEW: Size = Size {
    width: 200.0,
    height: 200.0,
};
const INK: Color = Color::rgba(30, 120, 200, 255);

/// A 40 × 40 swatch; every paint is counted. It keeps its `RepaintHandle`.
struct Swatch {
    paints: Rc<Cell<u32>>,
    node: Rc<RefCell<Option<RepaintHandle>>>,
    reveal: Rc<Cell<Option<openapp_widget::MountedNode>>>,
}

impl Renderable for Swatch {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.paints.set(self.paints.get() + 1);
        ctx.painter.fill_rect(bounds, &Paint::Solid(INK));
    }
}

impl Widget for Swatch {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: SIDE,
            height: SIDE,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        *self.node.borrow_mut() = Some(mount.repaint_handle());
        self.reveal.set(Some(mount.mounted_node()));
    }
}

struct Window {
    rt: Runtime,
    node: WidgetId,
    handle: RepaintHandle,
    reveal: openapp_widget::MountedNode,
    paints: Rc<Cell<u32>>,
}

fn window(raw: u64) -> Window {
    let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(raw).expect("non-zero")));
    let paints = Rc::new(Cell::new(0));
    let sink = Rc::new(RefCell::new(None));
    let reveal_sink = Rc::new(Cell::new(None));
    let swatch = Swatch {
        paints: Rc::clone(&paints),
        node: Rc::clone(&sink),
        reveal: reveal_sink.clone(),
    };
    let (node, _) = rt
        .arena_mut()
        .insert_dyn(Box::new(swatch) as Box<dyn Widget>);
    rt.set_root(node);
    let handle = sink.borrow().clone().expect("the swatch mounted");
    let mut w = Window {
        rt,
        node,
        handle,
        paints,
        reveal: reveal_sink.get().expect("mounted reveal"),
    };
    // Settle: the first frames paint everything; after them nothing is owed.
    for _ in 0..3 {
        frame(&mut w);
    }
    w
}

/// One frame of `w`; the swatch paints this frame's count.
fn frame(w: &mut Window) -> u32 {
    let before = w.paints.get();
    let mut spy = MockPainter::default();
    w.rt.tick(&[], VIEW, &mut spy);
    w.paints.get() - before
}

/// The damage request for `w`'s node, from outside dispatch, through the
/// handle its mount bound.
fn request(w: &Window) {
    w.handle
        .content(openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
            0.0, 0.0, SIDE, SIDE,
        ));
}

// SEAM-TEST-TAXONOMY: cell=DAMAGE × L6; kind=mechanism-witness; mechanism=a content-damage request carries its window: with two windows whose nodes share a WidgetId, the request repaints the intended window's node and the other window paints nothing — whichever window drains first
#[test]
fn a_damage_request_repaints_its_own_window_only() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut a = window(1);
            let mut b = window(2);
            assert_ne!(
                a.node, b.node,
                "live arenas mint process-unique ids, so the two windows never share a WidgetId"
            );
            assert_eq!(
                (frame(&mut a), frame(&mut b)),
                (0, 0),
                "precondition: both windows are settled"
            );

            // Meant for B; A drains first.
            request(&b);
            let (wrong, right) = (frame(&mut a), frame(&mut b));
            assert_eq!(
                wrong, 0,
                "a request for window B's node repainted window A's colliding node"
            );
            assert!(
                right > 0,
                "a request for window B's node did not repaint it"
            );

            // Meant for A; B drains first.
            request(&a);
            let (wrong, right) = (frame(&mut b), frame(&mut a));
            assert_eq!(
                wrong, 0,
                "a request for window A's node repainted window B's colliding node"
            );
            assert!(
                right > 0,
                "a request for window A's node did not repaint it"
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=DAMAGE × L6; kind=mechanism-witness; mechanism=a request for a node REMOVED from its window is dropped — never applied to another window's live node with the same WidgetId
#[test]
fn a_request_for_a_removed_node_is_dropped() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut a = window(1);
            let b = window(2);
            assert_ne!(
                a.node, b.node,
                "live arenas mint process-unique ids, so the two windows never share a WidgetId"
            );
            request(&b);
            let Window {
                rt: mut b_rt,
                node: b_node,
                ..
            } = b;
            b_rt.arena_mut().remove(b_node);
            assert!(
                b_rt.arena().get(b_node).is_none(),
                "precondition: B's node is gone"
            );
            assert_eq!(
                frame(&mut a),
                0,
                "a request for B's removed node repainted window A's colliding node"
            );
            // B's own drain takes the entry and drops it: its node is gone.
            b_rt.tick(&[], VIEW, &mut MockPainter::default());
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=DAMAGE × L6; kind=mechanism-witness; mechanism=a request whose node is gone from its OWN window is dropped by that window's drain — the live node now painting where the gone one did repaints nothing
#[test]
fn a_request_for_a_node_gone_from_its_own_window_is_dropped() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut w = window(1);
            let (gone, old) = (w.handle.clone(), w.node);
            // A new root in the old one's place; the old root is removed
            // through the runtime's own teardown.
            let paints = Rc::new(Cell::new(0));
            let sink = Rc::new(RefCell::new(None));
            let reveal_sink = Rc::new(Cell::new(None));
            let swatch = Swatch {
                paints: Rc::clone(&paints),
                node: Rc::clone(&sink),
                reveal: reveal_sink.clone(),
            };
            let (node, _) =
                w.rt.arena_mut()
                    .insert_dyn(Box::new(swatch) as Box<dyn Widget>);
            w.rt.set_root(node);
            w.rt.remove_widget(old);
            w.node = node;
            w.paints = paints;
            w.handle = sink.borrow().clone().expect("the new swatch mounted");
            w.reveal = reveal_sink.get().expect("mounted reveal");
            for _ in 0..3 {
                frame(&mut w);
            }
            assert!(
                w.rt.arena().get(old).is_none(),
                "precondition: the old node is gone"
            );
            assert_eq!(frame(&mut w), 0, "precondition: the window is settled");

            gone.content(openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                0.0, 0.0, SIDE, SIDE,
            ));
            assert_eq!(
                frame(&mut w),
                0,
                "a request for a node gone from its own window repainted the live node in its place"
            );
            // The channel is live: the new node's own request repaints it.
            request(&w);
            assert!(
                frame(&mut w) > 0,
                "precondition: the live node's own request repaints it"
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=DAMAGE × L6; kind=mechanism-witness; mechanism=a request whose WINDOW is gone is dropped — never applied to another window's live node with the same WidgetId
#[test]
fn a_request_for_a_closed_window_is_dropped() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut a = window(1);
            let b = window(2);
            assert_ne!(
                a.node, b.node,
                "live arenas mint process-unique ids, so the two windows never share a WidgetId"
            );
            request(&b);
            let retained = b.handle.clone();
            drop(b);
            assert_eq!(
                frame(&mut a),
                0,
                "a request for closed window B repainted window A's colliding node"
            );
            assert_eq!(
                frame(&mut a),
                0,
                "the dropped request stayed queued and fired later"
            );
            // A retained capability must not wake a replacement window which
            // reuses the same raw window and widget IDs.
            let mut reopened = window(2);
            assert_ne!(
                reopened.node, a.node,
                "live arenas mint process-unique ids, so a reopened window never reuses one"
            );
            retained.paint();
            retained.layout();
            retained.accessibility();
            retained.content(openapp_geo::space::Rect::new(0.0, 0.0, SIDE, SIDE));
            assert_eq!(
                frame(&mut reopened),
                0,
                "a retired repaint handle woke the replacement window"
            );
            assert!(
                !reopened
                    .rt
                    .arena()
                    .dirty_bits_for(reopened.node)
                    .unwrap()
                    .accessibility_dirty(),
                "a retired handle marked the replacement's accessibility"
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=DAMAGE × L6; kind=mechanism-witness; mechanism=a closed window's queued requests die with it: nothing else would ever take them (every drain takes only its own window's), so they must not stay queued on the thread — a leak per closed window with requests pending
#[test]
fn a_closed_windows_queued_requests_do_not_stay_queued() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let b = window(2);
            let before = Runtime::queued_node_requests_for_test();
            request(&b);
            b.reveal
                .reveal(openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                    0.0, 0.0, SIDE, SIDE,
                ));
            assert_eq!(
                Runtime::queued_node_requests_for_test(),
                before + 2,
                "precondition: both requests are queued"
            );
            drop(b);
            assert_eq!(
                Runtime::queued_node_requests_for_test(),
                before,
                "a closed window's damage and reveal requests stayed queued"
            );
        });
    });
}
