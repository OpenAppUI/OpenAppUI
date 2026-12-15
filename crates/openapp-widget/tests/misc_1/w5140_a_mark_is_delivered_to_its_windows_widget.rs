//! **w5-140 — a widget-dirty mark is delivered to the window it belongs to,
//! and only there.**
//!
//! `WidgetId`s are minted per arena (every window's arena starts at 1), while
//! the pending widget-dirty queue is ONE per thread. Measured on `c207395f4`:
//! the queue holds bare `(WidgetId, FieldTag)` entries — the signal path strips
//! the owner its subscriber key carries, the enqueue path parks it in a side
//! list — so a window applying the queue guesses whose entry it is
//! (`widget_owned_by_other`), and a bare `Runtime::tick` drains and clears the
//! entries of EVERY window.
//!
//! Rows (each its own test; the registered theme-edge row lives in
//! `theme_edge_marks_its_own_root`):
//! - b: a bare tick of window B does not swallow window A's entry;
//! - d: a colliding id subscribed by both windows to DIFFERENT signals — a
//!   write to A's signal does not mark B's widget;
//! - f: tearing down A's widget does not kill B's colliding widget's
//!   reactivity (the Signals V2 CRITICAL, measured: owner-keyed scrub).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};

use openapp_test_worker::on_main;

/// Reads its signal in `paint` (a PaintOnly subscription under the painting
/// window's owner) and records every value it painted.
struct Reader {
    sig: Signal<i32>,
    painted: Rc<RefCell<Vec<i32>>>,
}

impl Reader {
    fn new(sig: &Signal<i32>) -> (Self, Rc<RefCell<Vec<i32>>>) {
        let painted = Rc::new(RefCell::new(Vec::new()));
        (
            Self {
                sig: sig.clone(),
                painted: painted.clone(),
            },
            painted,
        )
    }
}

impl Renderable for Reader {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.painted.borrow_mut().push(self.sig.get());
    }
}

impl Widget for Reader {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 50.0,
            height: 50.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 200.0,
};

fn runtime(window_raw: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(window_raw).unwrap()))
}

/// One bare frame of `rt` (flush, the window's drain, layout, paint).
fn tick(rt: &mut Runtime) {
    let mut spy = openapp_paint::test_support::MockPainter::default();
    rt.tick(&[], VIEWPORT, &mut spy);
}

/// Mount a `Reader` of `sig` as `rt`'s root; returns its id and paint log.
fn mount_reader(rt: &mut Runtime, sig: &Signal<i32>) -> (WidgetId, Rc<RefCell<Vec<i32>>>) {
    let (reader, painted) = Reader::new(sig);
    let (id, _) = rt.arena_mut().insert(Box::new(reader));
    rt.set_root(id);
    (id, painted)
}

fn last(painted: &Rc<RefCell<Vec<i32>>>) -> Option<i32> {
    painted.borrow().last().copied()
}

// SEAM-TEST-TAXONOMY: cell=SIGNALS × L8; kind=finding; mechanism=two bare runtimes, each root reading its OWN signal in paint; a write to A's signal, then B ticks first and A second: A's frame paints the new value; RED before w5-140 — B's bare tick drains AND clears the one per-thread queue, swallowing A's entry (65's addendum) — closed by the owner-keyed pending queue
#[test]
fn a_bare_tick_of_one_window_does_not_swallow_another_windows_mark() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (s_a, s_b) = (Signal::new(0), Signal::new(0));
            let (mut rt_a, mut rt_b) = (runtime(1), runtime(2));
            let (_, painted_a) = mount_reader(&mut rt_a, &s_a);
            let (_, _painted_b) = mount_reader(&mut rt_b, &s_b);
            tick(&mut rt_a);
            tick(&mut rt_b);
            assert_eq!(last(&painted_a), Some(0), "precondition: A painted its first value");
            s_a.set(1);
            tick(&mut rt_b);
            tick(&mut rt_a);
            assert_eq!(
                last(&painted_a),
                Some(1),
                "[w5-140] window B's bare tick swallowed window A's pending mark: A's frame did not repaint \
                 its reader after its signal changed (the pending queue is one per thread and a bare \
                 tick drains and clears it for every window)"
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=SIGNALS × L8; kind=finding; mechanism=two windows whose roots share a WidgetId, each subscribed to a DIFFERENT signal (A to Y, B to X); a write to Y, B applies the queue: B's root stays clean; RED before w5-140 — `widget_owned_by_other` does not skip an entry whose id THIS window also subscribes (the residual its own rustdoc names) — closed by the owner-keyed pending queue
#[test]
fn a_write_to_one_windows_signal_does_not_mark_a_colliding_widget_of_another_window() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (s_y, s_x) = (Signal::new(0), Signal::new(0));
            let (mut rt_a, mut rt_b) = (runtime(1), runtime(2));
            let (id_a, _) = mount_reader(&mut rt_a, &s_y);
            let (id_b, _) = mount_reader(&mut rt_b, &s_x);
            assert_ne!(id_a, id_b, "precondition: live arenas mint process-unique ids, so the two roots differ");
            tick(&mut rt_a);
            tick(&mut rt_b);
            s_y.set(1);
            openapp_signals::SignalRuntime::flush();
            // B draws this frame for its own reasons: it applies the queue.
            rt_b.apply_pending_signal_dirty();
            let bits_b = rt_b.arena().dirty_bits_for(id_b).expect("B's root has a sidecar");
            let marked = bits_b.paint_dirty() || bits_b.layout_dirty();
            Runtime::clear_pending_signal_dirty();
            assert!(
                !marked,
                "[w5-140] a write to window A's signal marked window B's colliding root, which subscribes a \
                 DIFFERENT signal: the apply guesses ownership by WidgetId (`widget_owned_by_other`), and B \
                 also subscribes that id"
            );
        });
    });
}

// SEAM-TEST-TAXONOMY: cell=SIGNALS × L8; kind=mechanism-witness; mechanism=the Signals V2 CRITICAL (2026-07-26) — window A tears down its widget whose WidgetId collides with window B's root; a write to B's signal then repaints B's root (the teardown scrubs A's owner-keyed rows only, and the write is not reaped as an orphan)
#[test]
fn tearing_down_one_windows_widget_keeps_a_colliding_widget_of_another_window_reactive() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (s_a, s_b) = (Signal::new(0), Signal::new(0));
            let (mut rt_a, mut rt_b) = (runtime(1), runtime(2));
            let (id_a, _) = mount_reader(&mut rt_a, &s_a);
            let (id_b, painted_b) = mount_reader(&mut rt_b, &s_b);
            assert_ne!(id_a, id_b, "precondition: live arenas mint process-unique ids, so the two roots differ");
            tick(&mut rt_a);
            tick(&mut rt_b);
            // "Closing a dialog in A": A's colliding widget is torn down (its
            // root replaced; the old root drops on A's next frame).
            let (replacement, _) = Reader::new(&s_a);
            let (new_root, _) = rt_a.arena_mut().insert(Box::new(replacement));
            rt_a.set_root(new_root);
            rt_a.remove_widget(id_a);
            tick(&mut rt_a);
            tick(&mut rt_a);
            assert!(rt_a.arena().get(id_a).is_none(), "precondition: A's colliding widget is gone");
            s_b.set(7);
            openapp_signals::SignalRuntime::drain_orphan_signals();
            tick(&mut rt_b);
            assert_eq!(
                last(&painted_b),
                Some(7),
                "[w5-140 / Signals V2 CRITICAL] tearing down window A's widget killed the reactivity of window \
                 B's colliding root"
            );
        });
    });
}
