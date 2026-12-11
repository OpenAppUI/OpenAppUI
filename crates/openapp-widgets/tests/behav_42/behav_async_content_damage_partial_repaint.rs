//! **BEHAVIORAL witness: `RepaintHandle::damage_rect` — async work repaints a
//! SUB-RECT of a widget without dirtying the widget.**
//!
//! ## What this pins
//!
//! `EventCtx::damage_rect` (seam #4) lets a widget damage a band of itself
//! without a dirty bit — the partial-repaint idiom that keeps a keystroke off
//! the whole-widget repaint path. It is reachable ONLY from inside
//! `Widget::handle`: an `EventCtx` exists nowhere else. Work arriving on the
//! main thread OUTSIDE dispatch — a `main_thread_post` completion (a
//! spell-check pass, async highlighting, a remote collaborative edit), a timer
//! body — had no equivalent, so its only repaint channel was a paint-subscribed
//! `Signal::set`, which contributes the widget's **whole bounds** to the damage
//! set. For a full-window editor that is a full-window repaint per completion.
//!
//! `RepaintHandle::damage_rect(rect)` closes that (w5-14c; it replaced the bare-id
//! `request_content_damage`): the handle, bound at mount, carries its window;
//! the request is taken only by that window's drain, resolved against the
//! node's committed bounds, and lands in the same `content_damage_hint` the
//! dispatch path uses.
//!
//! ## Band-aid-immune observables
//!
//! 1. **Paint-need attribution** — after the request the window reports
//!    `window_needs_redraw == true` with NO signal written anywhere.
//! 2. **Damage geometry** — the painted frame's `last_damage_rects_for_test()`
//!    covers the requested band and is NOT the whole widget. A band-aid that
//!    marked the widget dirty instead (the thing this seam exists to avoid)
//!    fails arm 2, not arm 1 — the two arms cannot be satisfied by the same
//!    shortcut.
//! 3. **Routing** — a request for a node REMOVED from its window damages
//!    nothing and leaves the app idle (the cross-window half is
//!    openapp-widget's `damage_mounted_node_reaches_its_own_window`).
//!
//! ## AP#18 revert-replay
//!
//! * Drop `Runtime::drain_async_content_damage`'s `caret_needs_redraw.set(true)`
//!   → arm 1 re-REDs (the frame is never requested).
//! * Make the drain push the widget's full `bounds` instead of the mapped
//!   sub-rect → arm 2 re-REDs.
//! * Drop the drain's live-node check (apply every entry of the window) →
//!   arm 3 re-REDs.
//!
//! DO NOT delete, `#[ignore]`, or weaken these assertions.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{Rect, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{App, WindowId};
use openapp_widget::{MountCtx, PaintCtx, Renderable, RepaintHandle, Widget, WidgetApp};

const WIN: Size = Size {
    width: 400.0,
    height: 300.0,
};
/// The band an "async completion" claims to have changed — deliberately a
/// small slice of a widget that fills the window.
const BAND: openapp_geo::space::Rect<openapp_geo::space::Local> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 80.0),
    size: Size {
        width: 200.0,
        height: 20.0,
    },
};

// ── on_main singleton-worker serializer (the house idiom: the signal runtime
// has process-wide thread affinity, so every test body runs on ONE thread). ──

use openapp_widgets_testkit::on_main;

/// A window-filling pane that keeps its `RepaintHandle` (the handle an async
/// completion damages through).
struct Pane {
    sink: Rc<RefCell<Option<RepaintHandle>>>,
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
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(WIN))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn mount(&self, mount: &MountCtx<'_>) {
        *self.sink.borrow_mut() = Some(mount.repaint_handle());
    }
}

/// A window-filling widget, settled to quiescence (nothing owes a frame).
fn settled() -> (HeadlessHarness<WidgetApp>, RepaintHandle) {
    let sink: Rc<RefCell<Option<RepaintHandle>>> = Rc::new(RefCell::new(None));
    let root_sink = Rc::clone(&sink);
    let app = WidgetApp::new(move || {
        WidgetApp::root(Pane {
            sink: Rc::clone(&root_sink),
        })
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let root = sink.borrow().clone().expect("the pane mounted");
    (h, root)
}

fn damage_rects(h: &HeadlessHarness<WidgetApp>) -> Vec<Rect> {
    h.app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .last_damage_rects_for_test()
}

#[test]
fn async_request_attributes_a_paint_need_and_damages_only_the_band() {
    on_main(|| {
        let (mut h, root) = settled();
        assert!(
            !h.app().window_needs_redraw(WindowId::MAIN),
            "setup: the app must be settled before the request (else the \
             assertion below would be vacuous)"
        );

        // The out-of-dispatch request an async completion makes. No signal is
        // written — that is the whole point of the seam.
        root.content(BAND);
        // Resolve it the way the live loop does (about_to_wait's per-runtime
        // drain), then read the attributed paint-need.
        let _ = h.app_mut().about_to_wait();
        assert!(
            h.app().window_needs_redraw(WindowId::MAIN),
            "arm 1: the request must make its OWN window owe a frame — with no \
             `Signal::set` anywhere"
        );

        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let rects = damage_rects(&h);
        assert!(
            !rects.is_empty(),
            "arm 2: the painted frame must carry the requested damage"
        );
        assert!(
            rects.iter().any(|r| {
                r.origin.y <= BAND.origin.y + 1.0
                    && r.origin.y + r.size.height >= BAND.origin.y + BAND.size.height - 1.0
            }),
            "arm 2: a damage rect must COVER the requested band {BAND:?}; got {rects:?}"
        );
        assert!(
            !rects
                .iter()
                .any(|r| r.size.height >= WIN.height - 2.0 && r.size.width >= WIN.width - 2.0),
            "arm 2: the request must NOT escalate to whole-widget damage (that \
             is exactly what a paint-subscribed `Signal::set` already does, and \
             what this seam exists to avoid); got {rects:?}"
        );
    });
}

#[test]
fn request_for_an_unowned_widget_damages_nothing() {
    on_main(|| {
        let (mut h, _root) = settled();
        // A node removed between the async work starting and its completion
        // landing: mounted in MAIN (its handle kept), then removed.
        let sink: Rc<RefCell<Option<RepaintHandle>>> = Rc::new(RefCell::new(None));
        let gone = {
            let rt = h
                .app_mut()
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime");
            let (id, _) = rt.insert_dyn_scoped(Box::new(Pane {
                sink: Rc::clone(&sink),
            }) as Box<dyn Widget>);
            let handle = sink.borrow().clone().expect("the second pane mounted");
            drop(rt.arena_mut().remove(id));
            handle
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let _ = h.app_mut().about_to_wait();
        assert!(
            !h.app().window_needs_redraw(WindowId::MAIN),
            "setup: the insert + removal settled (else the assertion below would be vacuous)"
        );
        gone.content(BAND);
        let _ = h.app_mut().about_to_wait();
        assert!(
            !h.app().window_needs_redraw(WindowId::MAIN),
            "arm 3: a request for a node removed from its window must not \
             wake it"
        );
    });
}
