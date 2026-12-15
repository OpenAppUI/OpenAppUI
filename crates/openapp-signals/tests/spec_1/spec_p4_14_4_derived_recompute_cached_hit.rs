//! SPEC — P4.14.4 §15.3:6139 `derived::recompute` span `cached_hit` field.
//!
//! **What this pins.** Each derived recompute opens a `derived::recompute`
//! **span**, and the §15.3 `cached_hit` (bool) field rides EXACTLY ONE
//! companion **event** (`derived::recompute.cached_hit`) parented INSIDE
//! that span (the event's `parent` == the span's `SpanEnter` id):
//!
//!   - a recompute that produces a value DIFFERENT from the prior value
//!     (the output signal IS enqueued, downstream IS notified) ⇒
//!     `cached_hit == false`;
//!   - a recompute that produces a value EQUAL to the prior value (memo
//!     hit; `write_derived_memoized` returned `false`, the output signal
//!     is NOT enqueued, no downstream notification — S4-G4) ⇒
//!     `cached_hit == true`.
//!
//! **Why a companion event, not an at-entry span field (mirrors P4.14.3).**
//! Span fields ride `SpanEnter` only and `span_exit!` cannot carry fields,
//! but the hit/miss fact is not knowable until the closure runs (the
//! derived's `write_derived_memoized` write-back returns it). So
//! `cached_hit` rides a single companion event emitted INSIDE the span,
//! after the closure returns and before `span_exit!`. `span_enter!` pushes
//! the parent stack, so the companion event parents under THIS span. This
//! is byte-for-byte the carriage P4.14.3's `signal::flush.counts` uses.
//!
//! **Effects emit NOTHING.** An `effect::run` span carries no
//! `cached_hit` companion (the field is `derived::recompute`-only per
//! §15.3); the effect closure returns `RecomputeOutcome::NotApplicable`.
//! Negative-control test below pins this.
//!
//! **Band-aid immunity (AP#15/AP#18).** The observable is the genuine
//! dispatched trace stream a real `openapp_trace::Subscriber` saw:
//! the `derived::recompute` `SpanEnter` id, the companion `Event`'s
//! parent, and its `cached_hit` field value, all copied out at capture
//! time. The `cached_hit == true` (equal-recompute) case is driven by the
//! `harden_reactivity-core_derived_memo_suppresses_downstream_on_equal_recompute`
//! shape (a parity derived recomputing `true → true` after a 2→4 write),
//! and is cross-checked against a REAL downstream observable — a
//! `Rc<RefCell<Vec<…>>>` an effect mutates: when `cached_hit == true`, the
//! effect must NOT have re-fired (no downstream notification ⇔ memo hit).
//! That joins the emitted field to the genuine S4-G4 suppression, not a
//! "plausible bool" proxy. A mutation that inverts the hit/miss mapping,
//! drops the companion, or emits it OUTSIDE the span turns a test red.
//!
//! **Harness.** Singleton-worker `on_main`; run with `-- --test-threads=1`.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc;

use openapp_signals::{derived, guarded_effect, Signal, SignalRuntime, SignalScope};
use openapp_trace::{clear_subscriber, set_subscriber, FieldValue, SpanId, Subscriber, Trace};

use openapp_test_worker::on_main;

/// A flattened record of the trace items relevant to this witness.
#[derive(Debug, Clone)]
enum Rec {
    /// A `derived::recompute` SpanEnter (we record its id + comp_id).
    DerivedEnter { id: u64 },
    /// An `effect::run` SpanEnter (we record its id).
    EffectEnter { id: u64 },
    /// Any SpanExit (name not readable on exit; matched by id).
    Exit { id: u64 },
    /// A `derived::recompute.cached_hit` companion event.
    CachedHit {
        parent: Option<u64>,
        cached_hit: Option<bool>,
    },
}

struct CachedHitRecorder {
    tx: mpsc::Sender<Rec>,
}

fn parent_u64(p: Option<SpanId>) -> Option<u64> {
    p.map(|s| s.as_u64())
}

impl Subscriber for CachedHitRecorder {
    fn on_trace(&mut self, trace: Trace<'_>) {
        match trace {
            Trace::SpanEnter {
                id,
                name: "derived::recompute",
                ..
            } => {
                let _ = self.tx.send(Rec::DerivedEnter { id: id.as_u64() });
            }
            Trace::SpanEnter {
                id,
                name: "effect::run",
                ..
            } => {
                let _ = self.tx.send(Rec::EffectEnter { id: id.as_u64() });
            }
            Trace::SpanExit { id, .. } => {
                let _ = self.tx.send(Rec::Exit { id: id.as_u64() });
            }
            Trace::Event {
                name: "derived::recompute.cached_hit",
                parent,
                fields,
                ..
            } => {
                let mut cached_hit = None;
                for (k, v) in fields {
                    if *k == "cached_hit" {
                        if let FieldValue::Bool(b) = v {
                            cached_hit = Some(*b);
                        }
                    }
                }
                let _ = self.tx.send(Rec::CachedHit {
                    parent: parent_u64(parent),
                    cached_hit,
                });
            }
            _ => {}
        }
    }
}

/// Captured, filtered view of one recording session.
struct Captured {
    derived_enters: Vec<u64>,
    effect_enters: Vec<u64>,
    exits: Vec<u64>,
    cached_hits: Vec<(Option<u64>, Option<bool>)>,
}

fn with_recorder<F: FnOnce()>(body: F) -> Captured {
    let (tx, rx) = mpsc::channel::<Rec>();
    let _prev = set_subscriber(Box::new(CachedHitRecorder { tx }));
    body();
    let _ = clear_subscriber();
    let mut derived_enters = Vec::new();
    let mut effect_enters = Vec::new();
    let mut exits = Vec::new();
    let mut cached_hits = Vec::new();
    while let Ok(r) = rx.try_recv() {
        match r {
            Rec::DerivedEnter { id } => derived_enters.push(id),
            Rec::EffectEnter { id } => effect_enters.push(id),
            Rec::Exit { id } => exits.push(id),
            Rec::CachedHit { parent, cached_hit } => cached_hits.push((parent, cached_hit)),
        }
    }
    Captured {
        derived_enters,
        effect_enters,
        exits,
        cached_hits,
    }
}

/// A VALUE-CHANGING recompute emits exactly one `derived::recompute` span
/// and one companion `cached_hit` event, parented inside the span, with
/// `cached_hit == false`. Cross-checked against a real downstream effect
/// that DID re-fire (the change WAS propagated).
#[test]
fn value_changing_recompute_cached_hit_is_false_and_propagates() {
    let (cap, fired) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let s = Signal::new(1_i32);
            // `doubled` strictly increases with `s`, so any `s` write
            // changes the derived's value (no memo hit possible here).
            let d = derived({
                let s = s.clone();
                move || s.get() * 2
            });

            // Real downstream observable: an effect records each value of
            // `d` it sees.
            let observed: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
            let observed_eff = Rc::clone(&observed);
            let _eff = guarded_effect(move || {
                observed_eff.borrow_mut().push(d.get());
            });

            // Drain the registration-time work UN-recorded, then reset.
            SignalRuntime::flush();
            observed.borrow_mut().clear();

            let cap = with_recorder(|| {
                s.set(5); // 1 → 5: derived 2 → 10, a genuine value change.
                SignalRuntime::flush();
            });
            let fired = observed.borrow().clone();
            (cap, fired)
        })
    });

    // Exactly one derived recompute (the `d` recompute driven by `s`).
    assert_eq!(
        cap.derived_enters.len(),
        1,
        "exactly ONE derived::recompute span for the single dirty derived; \
         enters={:?}",
        cap.derived_enters
    );
    let span_id = cap.derived_enters[0];
    assert!(
        cap.exits.contains(&span_id),
        "the derived::recompute span MUST be closed with a matching \
         SpanExit (id {span_id}); exits={:?}",
        cap.exits
    );
    assert_eq!(
        cap.cached_hits.len(),
        1,
        "EXACTLY ONE companion cached_hit event for the single recompute; \
         cached_hits={:?}",
        cap.cached_hits
    );
    let (parent, cached_hit) = cap.cached_hits[0];
    assert_eq!(
        parent,
        Some(span_id),
        "the cached_hit companion event MUST be parented INSIDE the \
         derived::recompute span (parent == the span's SpanEnter id). \
         got parent={parent:?}, span id={span_id}"
    );
    assert_eq!(
        cached_hit,
        Some(false),
        "a VALUE-CHANGING recompute (s:1→5 ⇒ d:2→10) is a memo MISS — \
         write_derived_memoized returned true, the output was enqueued — \
         so cached_hit must be FALSE. got {cached_hit:?}"
    );

    // Cross-check the field against a REAL downstream observable: the
    // change WAS propagated, so the effect re-fired and saw the new value.
    assert_eq!(
        fired,
        vec![10],
        "cached_hit==false ⇔ downstream notified: the effect must have \
         re-fired exactly once and observed d==10. got {fired:?}"
    );
}

/// An EQUAL-VALUE recompute (memo hit) emits the companion event with
/// `cached_hit == true`, and the downstream effect does NOT re-fire (no
/// notification — S4-G4). Drives the `harden_…_equal_recompute` shape: a
/// parity derived recomputing `true → true` after a 2→4 write.
#[test]
fn equal_value_recompute_cached_hit_is_true_and_suppresses_downstream() {
    let (cap, fired) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let n = Signal::new(2_i32);
            // Parity derived: 2→4 leaves it `true → true` (a memo hit).
            let even = derived({
                let n = n.clone();
                move || n.get() % 2 == 0
            });

            let observed: Rc<RefCell<Vec<bool>>> = Rc::new(RefCell::new(Vec::new()));
            let observed_eff = Rc::clone(&observed);
            let _eff = guarded_effect(move || {
                observed_eff.borrow_mut().push(even.get());
            });

            // Drain registration UN-recorded, reset the downstream record.
            SignalRuntime::flush();
            observed.borrow_mut().clear();

            let cap = with_recorder(|| {
                n.set(4); // 2 → 4: both even ⇒ derived true → true (equal).
                SignalRuntime::flush();
            });
            let fired = observed.borrow().clone();
            (cap, fired)
        })
    });

    assert_eq!(
        cap.derived_enters.len(),
        1,
        "the dirty parity derived recomputes exactly once even on a memo \
         hit (it still RUNS — the closure executes; the value just \
         compares equal); enters={:?}",
        cap.derived_enters
    );
    let span_id = cap.derived_enters[0];
    assert!(
        cap.exits.contains(&span_id),
        "the derived::recompute span MUST be closed; exits={:?}",
        cap.exits
    );
    assert_eq!(
        cap.cached_hits.len(),
        1,
        "EXACTLY ONE companion cached_hit event; cached_hits={:?}",
        cap.cached_hits
    );
    let (parent, cached_hit) = cap.cached_hits[0];
    assert_eq!(
        parent,
        Some(span_id),
        "cached_hit companion parented inside the recompute span; \
         parent={parent:?}, span id={span_id}"
    );
    assert_eq!(
        cached_hit,
        Some(true),
        "an EQUAL-VALUE recompute (n:2→4, parity true→true) is a memo \
         HIT — write_derived_memoized returned false, the output was NOT \
         enqueued — so cached_hit must be TRUE. got {cached_hit:?}"
    );

    // Cross-check against a REAL downstream observable: no notification
    // occurred (S4-G4), so the effect did NOT re-fire post-reset.
    assert_eq!(
        fired,
        Vec::<bool>::new(),
        "cached_hit==true ⇔ no downstream notification (S4-G4): the memo \
         hit suppressed the output enqueue, so the effect must NOT have \
         re-fired. The post-reset record must be empty, but observed: {fired:?}"
    );
}

/// Negative control: an `effect::run` span carries NO `cached_hit`
/// companion event (the field is `derived::recompute`-only per §15.3; the
/// effect closure returns `RecomputeOutcome::NotApplicable`).
#[test]
fn effect_run_emits_no_cached_hit_companion() {
    let cap = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let s = Signal::new(0_i32);
            // A pure effect (no derived in the graph) so the ONLY span on
            // a dirty re-run is `effect::run`.
            let _eff = guarded_effect({
                let s = s.clone();
                move || {
                    let _ = s.get();
                }
            });
            SignalRuntime::flush();

            with_recorder(|| {
                s.set(1);
                SignalRuntime::flush();
            })
        })
    });

    assert!(
        cap.derived_enters.is_empty(),
        "no derived in this graph — there must be zero derived::recompute \
         spans; got {:?}",
        cap.derived_enters
    );
    assert_eq!(
        cap.effect_enters.len(),
        1,
        "the dirty effect re-runs exactly once → one effect::run span; \
         enters={:?}",
        cap.effect_enters
    );
    assert!(
        cap.cached_hits.is_empty(),
        "an effect::run span carries NO cached_hit companion (the field \
         is derived::recompute-only, §15.3; effects return \
         RecomputeOutcome::NotApplicable). got {:?}",
        cap.cached_hits
    );
}
