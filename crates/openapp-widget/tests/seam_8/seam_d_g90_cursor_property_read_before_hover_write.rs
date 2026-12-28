//! **CLASS D (ordering within one frame / dispatch) — G90(b): the cursor
//! PROPERTY is READ one dispatch before the hover signal it classifies against
//! is WRITTEN, so a region-dependent cursor lags one mouse-move.**
//!
//! # Instance (consumer ledger)
//!
//! `~/VS/CoWriterOA/docs/GAPS.md` G90(b) (pin `428a7256c`): "The property is a
//! `MaybeSignal::computed` the §5.4 walk PEEKS during the `MouseMove` dispatch,
//! and the only pointer position an app can read is `DocHoverTarget::pos`, which
//! the widget writes into a signal during that SAME dispatch. The write lands in
//! the following flush, so the closure classifies against the PREVIOUS move's
//! position. … Two moves onto the same point resolve correctly, which is why a
//! real pointer settles within one event and `cursor_over` hovers twice."
//!
//! # Root cause (framework, `crates/openapp-widget/src/runtime.rs`)
//!
//! `dispatch_event_inner`'s `MouseMove` arm resolves the cursor in a
//! **PRE-DISPATCH** block (the P3.3 pseudo-state region, ~`runtime.rs:10370`):
//! it walks the hit-test path and reads the declared cursor through `Widget::style_properties`
//! BEFORE the generic three-phase walk that later delivers the same `MouseMove`
//! to `Widget::handle`. A widget (or the app, via a published `DocHoverTarget`)
//! updates its hover-position signal INSIDE `handle` — i.e. AFTER the cursor was
//! already resolved for this move. the declared cursor therefore classifies
//! against the position the PREVIOUS move's `handle` wrote. This is a
//! read-before-commit ordering defect: a value is READ in the same dispatch that
//! WRITES the state it depends on, and the read runs first.
//!
//! # What RED means
//!
//! [`cursor_reflects_the_current_move_not_the_previous`] moves the pointer ONCE
//! into the region whose intended cursor is `Pointer` and asserts the runtime
//! resolved `Pointer` for THAT move. RED (the live defect at `428a7256c`): the
//! pre-dispatch walk read the hover signal before `handle` wrote it, so it
//! resolved the PREVIOUS region's cursor (`Default`) and the platform sink saw
//! `Default` (or nothing, deduped). GREEN once the cursor property is resolved
//! from data the walk already holds (the general fix: a position-aware cursor
//! POLICY handed the classification directly, or the §5.4 walk running AFTER the
//! hover write is committed — commit-then-read).
//!
//! [`the_property_channel_settles_on_the_second_identical_move`] is the honesty
//! / mechanism arm (the "hovers twice" premise): it proves the widget wiring is
//! live and that the failure above is a one-dispatch LAG, not a dead witness —
//! a SECOND identical move (whose walk now reads the first move's committed
//! write) resolves `Pointer`. If this arm ever fails, the RED above is not
//! measuring the lag and must be re-derived.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_platform::{CursorIcon, EventResult, Modifiers, UiEvent, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{EventCtx, PaintCtx, Renderable, Runtime, Widget};

use openapp_test_worker::on_main;

/// The `x` threshold: pointer at `x >= THRESHOLD` is "over the affordance" and
/// the app intends a `Pointer` cursor there; left of it, `Default`.
const THRESHOLD: f32 = 50.0;

/// A leaf that publishes its last pointer `x` into a signal from `handle`
/// (the `DocHoverTarget::pos` shape) and answers the declared cursor by reading
/// that SAME signal (the app's `MaybeSignal::computed` cursor classification).
///
/// This reproduces the exact G90(b) coupling: the property READ and the hover
/// WRITE are the same signal, touched in the same `MouseMove` dispatch — and
/// the framework runs the READ (pre-dispatch §5.4 walk) before the WRITE
/// (`handle`).
struct HoverClassifiedLeaf {
    props: openapp_widget::StyleProps,
    /// The published pointer-x (the hover signal an app reads to classify).
    pos_x: Signal<f32>,
    /// Number of times `handle` was invoked with a `MouseMove` — the honesty
    /// arm reads this so a dead-wiring failure is distinguishable from the lag.
    move_handles: Rc<Cell<u32>>,
}

impl Renderable for HoverClassifiedLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for HoverClassifiedLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 200.0,
            height: 200.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        Some(&self.props)
    }

    fn type_name(&self) -> &'static str {
        "HoverClassifiedLeaf"
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::MouseMove { pos, .. } = e {
            // The hover WRITE — the app's `DocHoverTarget::pos` publish. Runs
            // during THIS dispatch, but AFTER the pre-dispatch §5.4 cursor walk
            // already peeked the declared cursor below.
            self.pos_x.set(pos.x);
            self.move_handles.set(self.move_handles.get() + 1);
        }
        EventResult::Ignored
    }
}

/// Move the pointer to `pos` and return the cursor the runtime resolved AND
/// pushed to the platform sink for that move (`None` if it pushed nothing —
/// deduped because the resolved icon equalled the previously-resolved one).
fn drive(runtime: &mut Runtime, recorder: &Rc<Cell<Option<CursorIcon>>>, pos: Point) {
    recorder.set(None);
    let _ = runtime.dispatch_event(
        &openapp_platform::input_recipe::MouseMove {
            pos,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
}

/// CLASS D / G90(b) — one move into the affordance region must resolve that
/// region's cursor on THAT move.
#[test]
fn cursor_reflects_the_current_move_not_the_previous() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(9001).unwrap()));

            let recorder: Rc<Cell<Option<CursorIcon>>> = Rc::new(Cell::new(None));
            {
                let rec = Rc::clone(&recorder);
                runtime.bind_window_sink(std::rc::Rc::new(
                    openapp_widget::test_support::RecordingWindowSink::with_observer({
                        let callback: std::rc::Rc<dyn Fn(openapp_geo::CursorIcon)> =
                            Rc::new(move |icon: CursorIcon| {
                                rec.set(Some(icon));
                            });
                        std::rc::Rc::new(move |event| match event {
                            openapp_widget::test_support::WindowSinkEvent::CursorIcon(value) => {
                                callback(value);
                                true
                            }
                            _ => true,
                        })
                    }),
                ));
            }

            // pos_x starts LEFT of the threshold: the app's initial hover
            // classification is `Default`.
            let pos_x = Signal::new(0.0f32);
            let move_handles = Rc::new(Cell::new(0u32));
            let cursor_pos = pos_x.clone();
            let leaf = HoverClassifiedLeaf {
                props: openapp_widget::StyleProps::default().with_cursor(
                    openapp_widget::MaybeSignal::computed(move || {
                        if cursor_pos.get() >= THRESHOLD {
                            CursorIcon::Pointer
                        } else {
                            CursorIcon::Default
                        }
                    }),
                ),
                pos_x: pos_x.clone(),
                move_handles: Rc::clone(&move_handles),
            };
            let (id, _h) = runtime.arena_mut().insert(Box::new(leaf));
            runtime.set_root(id);
            runtime.layout(Size {
                width: 200.0,
                height: 200.0,
            });

            // ONE move to x = 90 (>= THRESHOLD): the app intends `Pointer` for
            // this move — the pointer IS over the affordance now.
            drive(&mut runtime, &recorder, Point::new(90.0, 10.0));

            assert_eq!(
                runtime.last_resolved_cursor(),
                CursorIcon::Pointer,
                "CLASS D / G90(b): a single MouseMove into the region whose cursor \
                 is `Pointer` must resolve `Pointer` on THAT move. The §5.4 cursor \
                 walk peeks the declared cursor PRE-dispatch, before this move's \
                 `handle` writes the hover signal it classifies against, so it \
                 resolved the PREVIOUS position's cursor (`Default`) instead — the \
                 cursor lags one move. Resolved: {:?}.",
                runtime.last_resolved_cursor()
            );
        });
    });
}

/// CLASS D / G90(b) — HONESTY / MECHANISM arm. Proves the leaf wiring is live
/// and the failure above is a one-dispatch LAG (the "hovers twice" premise),
/// not a dead witness: a SECOND identical move settles to `Pointer`.
#[test]
fn the_property_channel_settles_on_the_second_identical_move() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(9002).unwrap()));

            let recorder: Rc<Cell<Option<CursorIcon>>> = Rc::new(Cell::new(None));
            {
                let rec = Rc::clone(&recorder);
                runtime.bind_window_sink(std::rc::Rc::new(
                    openapp_widget::test_support::RecordingWindowSink::with_observer({
                        let callback: std::rc::Rc<dyn Fn(openapp_geo::CursorIcon)> =
                            Rc::new(move |icon: CursorIcon| {
                                rec.set(Some(icon));
                            });
                        std::rc::Rc::new(move |event| match event {
                            openapp_widget::test_support::WindowSinkEvent::CursorIcon(value) => {
                                callback(value);
                                true
                            }
                            _ => true,
                        })
                    }),
                ));
            }

            let pos_x = Signal::new(0.0f32);
            let move_handles = Rc::new(Cell::new(0u32));
            let cursor_pos = pos_x.clone();
            let leaf = HoverClassifiedLeaf {
                props: openapp_widget::StyleProps::default().with_cursor(
                    openapp_widget::MaybeSignal::computed(move || {
                        if cursor_pos.get() >= THRESHOLD {
                            CursorIcon::Pointer
                        } else {
                            CursorIcon::Default
                        }
                    }),
                ),
                pos_x: pos_x.clone(),
                move_handles: Rc::clone(&move_handles),
            };
            let (id, _h) = runtime.arena_mut().insert(Box::new(leaf));
            runtime.set_root(id);
            runtime.layout(Size {
                width: 200.0,
                height: 200.0,
            });

            let p = Point::new(90.0, 10.0);
            drive(&mut runtime, &recorder, p); // move 1 — walk reads stale (0.0)
            drive(&mut runtime, &recorder, p); // move 2 — walk reads committed (90.0)

            assert!(
                move_handles.get() >= 2,
                "MECHANISM PREMISE BROKEN: the leaf's `handle` did not receive the \
                 MouseMoves (got {}), so the hover signal never updated and the RED \
                 witness would be measuring dead wiring, not the one-move lag. \
                 Re-derive: MouseMove must reach `Widget::handle`.",
                move_handles.get()
            );
            assert_eq!(
                runtime.last_resolved_cursor(),
                CursorIcon::Pointer,
                "MECHANISM: the property channel settles within one extra event — a \
                 second identical move resolves `Pointer` because its pre-dispatch \
                 walk finally reads the first move's committed hover write. This is \
                 the consumer's `cursor_over` \"hovers twice\" observation; it pins \
                 the RED above as a one-dispatch LAG."
            );
        });
    });
}
