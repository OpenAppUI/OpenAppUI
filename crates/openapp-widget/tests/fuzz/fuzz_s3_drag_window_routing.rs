//! **§3.7 (Drag-and-drop) — cross-window forwarding property coverage (GREEN).**
//!
//! `WidgetApp::dispatch_drag_event` tracks a `last_drag_window` cache; when a
//! non-Cancel drag event targets a window DIFFERENT from the cache, it emits
//! `drag::cross_window_forward` exactly once (BEFORE forwarding); Cancel clears
//! the cache without emitting. The existing `drag_cross_window_forwarding.rs`
//! pins one A→B crossing + the cancel arm. This file makes it a PROPERTY over
//! arbitrary sequences of (window, kind) events: the number of
//! `drag::cross_window_forward` events equals the number of consecutive-distinct
//! non-cancel window transitions, with Cancel resetting the cache (so the next
//! non-cancel event never counts as a transition).
//!
//! Driven through the orchestrator-level `WidgetApp` seam (App trait surface).

#![forbid(unsafe_code)]
#![allow(clippy::type_complexity)]

use openapp_geo::{Point, WidgetId};
use openapp_platform::{App, WindowId};
use openapp_trace::TestSubscriber;
use openapp_widget::{drag::DragEvent, WidgetApp};
use proptest::prelude::*;

use openapp_test_worker::on_main;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
struct NoteId(u64);

// ─── Minimal widget for the app body. ──────────────────────────────────────
struct NoopLeaf;
impl openapp_widget::Renderable for NoopLeaf {
    fn paint(
        &self,
        _ctx: &mut openapp_widget::PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl openapp_widget::Widget for NoopLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(openapp_geo::Size {
            width: 0.0,
            height: 0.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut openapp_widget::EventCtx<'_>,
        _event: &openapp_widget::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_widget::EventResult {
        openapp_widget::EventResult::Ignored
    }
}

/// Symbolic drag event over a window slot. `slot` indexes into the registered
/// window id list; `kind` selects the variant. Cancel ignores `slot`.
#[derive(Copy, Clone, Debug)]
enum Kind {
    Start,
    Over,
    Drop,
    Cancel,
}

#[derive(Copy, Clone, Debug)]
struct DragStep {
    slot: usize,
    kind: Kind,
}

fn kind_strategy() -> impl Strategy<Value = Kind> {
    prop_oneof![
        Just(Kind::Start),
        Just(Kind::Over),
        Just(Kind::Drop),
        Just(Kind::Cancel),
    ]
}

fn step_strategy() -> impl Strategy<Value = DragStep> {
    (0usize..3, kind_strategy()).prop_map(|(slot, kind)| DragStep { slot, kind })
}

/// Reference model: count expected `drag::cross_window_forward` events.
/// A Start replaces any drag in flight (it is never a crossing) and makes its
/// window the owner. An Over or a Drop with no drag in flight is ignored; with
/// one, it is a crossing when it targets another window. A Drop ends the drag,
/// and so does a Cancel.
fn expected_crossings(steps: &[DragStep], windows: &[WindowId]) -> usize {
    let mut last: Option<WindowId> = None;
    let mut crossings = 0;
    for step in steps {
        let target = windows[step.slot];
        match step.kind {
            Kind::Cancel => last = None,
            Kind::Start => last = Some(target),
            Kind::Over | Kind::Drop => {
                let Some(prior) = last else { continue };
                if prior != target {
                    crossings += 1;
                }
                last = matches!(step.kind, Kind::Over).then_some(target);
            }
        }
    }
    crossings
}

/// A second window with a mounted root: a fresh window's runtime is empty, and
/// a drag needs a live source in the window it starts in.
fn rooted_window(app: &mut WidgetApp) -> WindowId {
    let window = app.create_window(openapp_platform::WindowConfig::default());
    let runtime = app.runtime_mut(window).expect("the window just created");
    let (root, _) = runtime.arena_mut().insert_dyn(Box::new(NoopLeaf));
    runtime.set_root(root);
    window
}

/// The live widget a drag starts from in `window`: its mounted root. A Start
/// names a source that is live in the window it is dispatched to.
fn live_source(app: &WidgetApp, window: WindowId) -> WidgetId {
    app.runtime(window)
        .and_then(|runtime| runtime.root())
        .expect("every window mounts a root, the live drag source")
}

// SEAM-TEST-TAXONOMY: cell=D7 × L7; kind=property; mechanism=over arbitrary (window,kind) sequences, WidgetApp emits exactly one drag::cross_window_forward per consecutive-distinct non-cancel window transition, with Cancel resetting the cache — pins the cross-window forwarding accounting against a reference model
proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn cross_window_forward_count_matches_reference_model(
        steps in proptest::collection::vec(step_strategy(), 0..18)
    ) {
        let steps_for_run = steps.clone();
        let (actual, expected) = on_main(move || {
            let guard = TestSubscriber::install();
            let subscriber = guard.subscriber();

            let body = || WidgetApp::root(NoopLeaf);
            let mut app = WidgetApp::new(body);
            // Three windows: MAIN + two fresh.
            let w0 = WindowId::MAIN;
            let w1 = rooted_window(&mut app);
            let w2 = rooted_window(&mut app);
            let windows = [w0, w1, w2];

            for step in &steps_for_run {
                let target = windows[step.slot];
                match step.kind {
                    Kind::Start => {
                        let source_id = live_source(&app, target);
                        app.dispatch_drag_event::<NoteId>(target, DragEvent::Start {
                            source_id,
                            payload: NoteId(1),
                            cursor: Point::new (  5.0,  5.0 ),
                        });
                    }
                    Kind::Over => {
                        app.dispatch_drag_event::<NoteId>(target, DragEvent::Over {
                            cursor: Point::new (  5.0,  5.0 ),
                        });
                    }
                    Kind::Drop => {
                        app.dispatch_drag_event::<NoteId>(target, DragEvent::Drop {
                            cursor: Point::new (  5.0,  5.0 ),
                        });
                    }
                    Kind::Cancel => {
                        app.dispatch_drag_event::<NoteId>(target, DragEvent::Cancel);
                    }
                }
            }
            let actual = subscriber.count_events_named("drag::cross_window_forward");
            let expected = expected_crossings(&steps_for_run, &windows);
            (actual, expected)
        });

        prop_assert_eq!(
            actual, expected,
            "cross_window_forward count mismatch: got {} expected {} for steps {:?}",
            actual, expected, steps
        );
    }
}

// SEAM-TEST-TAXONOMY: cell=D7 × L7; kind=mechanism-witness; mechanism=staying in the SAME window across Start→Over→Over→Drop emits ZERO cross-window-forward — pins the "no spurious crossing without a window change" arm
#[test]
fn same_window_lifecycle_emits_no_crossing() {
    let crossings = on_main(|| {
        let guard = TestSubscriber::install();
        let subscriber = guard.subscriber();
        let body = || WidgetApp::root(NoopLeaf);
        let mut app = WidgetApp::new(body);
        let w = WindowId::MAIN;
        let source_id = live_source(&app, w);
        app.dispatch_drag_event::<NoteId>(
            w,
            DragEvent::Start {
                source_id,
                payload: NoteId(1),
                cursor: Point::new(5.0, 5.0),
            },
        );
        for _ in 0..3 {
            app.dispatch_drag_event::<NoteId>(
                w,
                DragEvent::Over {
                    cursor: Point::new(6.0, 6.0),
                },
            );
        }
        app.dispatch_drag_event::<NoteId>(
            w,
            DragEvent::Drop {
                cursor: Point::new(6.0, 6.0),
            },
        );
        subscriber.count_events_named("drag::cross_window_forward")
    });
    assert_eq!(
        crossings, 0,
        "a whole lifecycle in one window must emit zero cross-window-forward events"
    );
}

// SEAM-TEST-TAXONOMY: cell=D7 × L7; kind=mechanism-witness; mechanism=A→B→A re-crossing fires TWO cross-window-forward events (one per boundary), confirming the cache tracks the most-recent window not a one-shot latch — pins bidirectional crossing accounting
#[test]
fn round_trip_a_to_b_to_a_fires_two_crossings() {
    let crossings = on_main(|| {
        let guard = TestSubscriber::install();
        let subscriber = guard.subscriber();
        let body = || WidgetApp::root(NoopLeaf);
        let mut app = WidgetApp::new(body);
        let a = WindowId::MAIN;
        let b = rooted_window(&mut app);
        let source_id = live_source(&app, a);
        app.dispatch_drag_event::<NoteId>(
            a,
            DragEvent::Start {
                source_id,
                payload: NoteId(1),
                cursor: Point::new(1.0, 1.0),
            },
        );
        app.dispatch_drag_event::<NoteId>(
            b,
            DragEvent::Over {
                cursor: Point::new(2.0, 2.0),
            },
        ); // A→B
        app.dispatch_drag_event::<NoteId>(
            a,
            DragEvent::Over {
                cursor: Point::new(3.0, 3.0),
            },
        ); // B→A
        subscriber.count_events_named("drag::cross_window_forward")
    });
    assert_eq!(
        crossings, 2,
        "A→B→A must fire two cross-window-forward events (one per boundary)"
    );
}

// SEAM-TEST-TAXONOMY: cell=D7 × L7; kind=mechanism-witness; mechanism=Cancel resets the cache so a subsequent event in a DIFFERENT window is NOT counted as a crossing (the prior is cleared) — pins the cancel-clears-cache semantic distinctly from "cancel emits nothing"
#[test]
fn cancel_resets_cache_so_next_event_is_not_a_crossing() {
    let crossings = on_main(|| {
        let guard = TestSubscriber::install();
        let subscriber = guard.subscriber();
        let body = || WidgetApp::root(NoopLeaf);
        let mut app = WidgetApp::new(body);
        let a = WindowId::MAIN;
        let b = rooted_window(&mut app);
        let source_id = live_source(&app, a);
        // Start in A → cache=A.
        app.dispatch_drag_event::<NoteId>(
            a,
            DragEvent::Start {
                source_id,
                payload: NoteId(1),
                cursor: Point::new(1.0, 1.0),
            },
        );
        // Cancel (any window) → cache cleared.
        app.dispatch_drag_event::<NoteId>(a, DragEvent::Cancel);
        // Start in B → prior was None (cleared) → NOT a crossing.
        let source_id = live_source(&app, b);
        app.dispatch_drag_event::<NoteId>(
            b,
            DragEvent::Start {
                source_id,
                payload: NoteId(2),
                cursor: Point::new(2.0, 2.0),
            },
        );
        subscriber.count_events_named("drag::cross_window_forward")
    });
    assert_eq!(
        crossings, 0,
        "Cancel must clear the cache so the next event in a different window is \
         NOT counted as a crossing (prior was reset to None)"
    );
}
