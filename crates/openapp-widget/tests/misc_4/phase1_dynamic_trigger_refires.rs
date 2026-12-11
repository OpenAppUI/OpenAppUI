//! phase5.3 p5-3-07 — **B8: TRIGGER-REFIRES** (the node-owned `trigger` effect
//! re-fires on the 2nd/3rd… keying write, not only the registration run) +
//! the **G4 first-frame-freshness ruling** banner.
//!
//! ## What this pins (band-aid-immune)
//!
//! Drive the PUBLIC [`openapp_widget::dynamic`] node: a `Signal<Key>` is
//! written K1→K2→K3 across three pumped frames. A REAL spy `Cell<usize>`
//! injected INTO the `track` closure increments every time `track()` is read —
//! and the node-owned `trigger` effect (installed in `Dynamic::finalize`, a
//! `root_effect`) reads `track()` inside `SignalRuntime::flush()` on EVERY
//! subscribed write. So the spy strictly advances across the 2nd and 3rd writes
//! (NOT stuck at the registration-run value), proving the trigger effect stays
//! SUBSCRIBED and re-runs — the classic "effect ran once at registration and
//! never re-subscribed" false-green is foreclosed. The rendered child TYPE also
//! advances each distinct key (an independent observable so a spy-only false
//! green cannot satisfy it).
//!
//! ## Negative control (distinguishes "effect re-fired" from "key changed")
//!
//! An EQUAL-key write between two distinct writes does NOT advance the child
//! type (the node-local `last_key` change-guard short-circuits the rebuild),
//! YET the spy STILL increments — because `Signal::set` has NO equality-skip
//! (signal.rs:493 / `set_write` :273 `enqueue_write` unconditional), so the
//! trigger effect re-runs and re-reads `track()` even on an equal-value write.
//! That separates "the effect re-fired" (spy moved) from "a rebuild happened"
//! (child type changed) — a band-aid that skipped the effect on equal writes
//! would leave the spy flat and fail.
//!
//! ## G4 first-frame-freshness RULING (THIS CARD OWNS G4) — verbatim
//!
//! **RULING (acceptable):** After a `dynamic` swap, the new subtree's own
//! `derived()`s are FRESH on the first frame — `derived()` performs an initial
//! tracked run at registration (`derived.rs:18`/`:132`), so a derived the new
//! subtree reads is computed against current signal values during
//! `build()`/insert, not one frame stale. However, an `effect()` created inside
//! `build()` captures its dep set at registration (`effect.rs:14`/`:93`) and
//! only RE-RUNS inside `flush()` (Step-4, runtime.rs:155); the Step-5
//! `drain_reactive_rebuilds` runs AFTER `flush()` returns (between
//! `flush_signals` ~runtime.rs:7989 and `layout::pass` ~:8035, per p5-3-04), so
//! a `Signal::set` performed *inside* `build()`/teardown sets `dirty_signals`
//! that are NOT flushed until the NEXT frame's Step-4 — therefore a
//! build-created effect will not re-run against a post-build write until the
//! next frame. **This one-frame effect staleness is ACCEPTABLE** because: (1)
//! the *visible* first-frame correctness — layout + paint + deriveds — is fresh
//! (deriveds re-run at registration; `insert_dyn`'s `new_dirty` gives
//! first-frame layout/paint/a11y); (2) the staleness is bounded to exactly one
//! frame and self-heals on the next flush (the dirtied signals are already
//! queued); (3) the documented idiom is that cross-swap state lives in a signal
//! OUTSIDE the `build` closure (PLAN §5.1) — code that needs an immediate
//! post-build reaction sets that signal, which flushes next frame regardless;
//! an effect that must react synchronously to its own build-time write is an
//! anti-pattern the RESET-on-key-change semantics already discourage. **No code
//! change is required for G4** — it is a freshness-contract ruling. **Behavioral
//! backstop:** THIS witness (B8) proves the trigger effect DOES re-fire on
//! subsequent frames' writes (so the staleness is one-frame, not permanent);
//! the no-leak witness's ≥2 settle-frame pump exercises the "next frame's flush
//! clears it" path.
//!
//! ## AP#18 revert-replay (armed by construction)
//!
//! Revert the trigger effect's signal read in `Dynamic::finalize` (replace
//! `(track)()` with a key captured by value at install) → the effect never
//! re-subscribes → the spy stays at its registration value across the 2nd/3rd
//! writes → re-RED.
//!
//! ## Why `on_main` + ≥2 frame pumps
//!
//! The `openapp-signals` runtime is main-thread-pinned (`assert_main_thread`);
//! the `on_main` single-worker serializer runs every body on ONE worker thread
//! so the thread-affinity flake (task_7cb0d392) cannot fire. A keying write
//! re-runs the trigger in the NEXT tick's `flush_signals()`, then the Step-5
//! drain swaps the subtree the SAME tick; deferred removal of the old child
//! lands one frame later — so we pump ≥2 frames after each write before
//! asserting.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_paint::test_support::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{dynamic, Dynamic, PaintCtx, Renderable, Runtime, Widget, WidgetId};

// ── `on_main` single-worker serializer (canonical template) ──────────────────

use openapp_test_worker::on_main;

// ── Fixture: a 3-state key + a distinct leaf TYPE per state ───────────────────

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 200.0,
};

/// The keying value the `Dynamic` switches on. `PartialEq + Clone` (the
/// `dynamic` bound). Three distinct keys drive three distinct subtree types.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Key {
    One,
    Two,
    Three,
}

/// A leaf carrying a TYPE TAG so a downcast can read which subtree type is
/// currently mounted. The build closure returns a `TaggedLeaf` whose `tag`
/// equals the key — so "the child type advanced" is observable as a changed
/// tag on the resident child.
struct TaggedLeaf {
    tag: Key,
}
impl Renderable for TaggedLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for TaggedLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 10.0,
            height: 10.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "TaggedLeaf"
    }
}

fn pump(rt: &mut Runtime, painter: &mut MockPainter, n: usize) {
    for _ in 0..n {
        rt.tick(&[], VIEWPORT, painter);
    }
}

/// The `Dynamic`'s single child id (downcast the arena-resident node).
fn dynamic_child_id(rt: &Runtime, node_id: WidgetId) -> Option<WidgetId> {
    let arena_ref = rt.arena();
    let w = arena_ref.get(node_id)?;
    let node = (w as &dyn ::std::any::Any).downcast_ref::<Dynamic<Key>>()?;
    let mut kids = Vec::new();
    node.children(&mut kids);
    kids.first().copied()
}

/// The TYPE TAG of the `Dynamic`'s current child (proves the subtree TYPE
/// swapped, not merely that an id changed).
fn child_tag(rt: &Runtime, node_id: WidgetId) -> Option<Key> {
    let child_id = dynamic_child_id(rt, node_id)?;
    let arena_ref = rt.arena();
    let cw = arena_ref.get(child_id)?;
    (cw as &dyn ::std::any::Any)
        .downcast_ref::<TaggedLeaf>()
        .map(|l| l.tag)
}

// ── The witness ──────────────────────────────────────────────────────────────

#[test]
fn phase1_dynamic_trigger_refires_on_each_keying_write() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).expect("nz")));
            let mut painter = MockPainter::new();

            // The keying signal lives OUTSIDE `build` (PLAN §5.1) so it survives
            // every swap.
            let key = Signal::new(Key::One);

            // The spy: incremented every time the `track` closure is READ. The
            // trigger effect reads `track()` on every subscribed flush, so this
            // strictly advances on each keying write — the band-aid-immune
            // re-fire observable. We inject the spy by building the `track`
            // closure ourselves and passing it through the general `dynamic`
            // (NOT `dynamic`, which hard-wires `move || signal.get()`).
            let spy = Rc::new(Cell::new(0usize));

            let node: Dynamic<Key> = dynamic(
                openapp_signals::derived_with_eq(PartialEq::eq, {
                    let spy = Rc::clone(&spy);
                    let key = key.clone();
                    move || {
                        spy.set(spy.get() + 1);
                        key.get()
                    }
                }),
                (),
                |k: &Key, _| TaggedLeaf { tag: *k },
            );

            // Insert + set_root: `register_children` mints the INITIAL child
            // synchronously (reads `track()` once — spy ticks once here).
            let (node_id, _h) = rt.arena_mut().insert_dyn(Box::new(node));
            rt.set_root(node_id);

            // Install the trigger (the `root_effect` that re-fires on key writes),
            // capturing the window's reactive-rebuild queue clone.
            let queue = rt.reactive_rebuild_queue_clone_for_test();
            {
                let arena_ref = rt.arena();
                let w = arena_ref.get(node_id).expect("node resident");
                let node = (w as &dyn ::std::any::Any)
                    .downcast_ref::<Dynamic<Key>>()
                    .expect("node is Dynamic<Key>");
                node.finalize(queue);
            }

            // Settle the initial build. The trigger's registration run reads
            // `track()` once (subscribing); `last_key` already equals the initial
            // key so it does NOT enqueue.
            pump(&mut rt, &mut painter, 2);

            assert_eq!(
                child_tag(&rt, node_id),
                Some(Key::One),
                "B8 setup: the initial child must be the One-type subtree"
            );
            let spy_after_register = spy.get();
            assert!(
                spy_after_register >= 1,
                "B8 setup: `track` must have been read at least once at registration \
                 (the synchronous initial build + the trigger's registration run); \
                 spy={spy_after_register}"
            );

            // ── Write #1: One→Two. The trigger re-fires in flush (spy++), sees a
            //    change, enqueues; the drain swaps to the Two-type subtree. ──────
            key.set(Key::Two);
            pump(&mut rt, &mut painter, 2);
            let spy_after_w1 = spy.get();
            assert!(
                spy_after_w1 > spy_after_register,
                "B8: the trigger effect must RE-FIRE on the 1st keying write (spy must \
                 advance past the registration value). before={spy_after_register} \
                 after={spy_after_w1} — if equal, the effect did not re-subscribe \
                 (the 'ran once at registration' false-green)."
            );
            assert_eq!(
                child_tag(&rt, node_id),
                Some(Key::Two),
                "B8: write #1 must swap the child to the Two-type subtree"
            );

            // ── Negative control: an EQUAL-key write (Two→Two). `Signal::set` has
            //    NO equality-skip, so the trigger STILL re-fires (spy++); but the
            //    node-local change-guard short-circuits the rebuild, so the child
            //    type does NOT advance. This separates "effect re-fired" from
            //    "rebuild happened". ─────────────────────────────────────────────
            let child_before_equal = dynamic_child_id(&rt, node_id);
            key.set(Key::Two);
            pump(&mut rt, &mut painter, 2);
            let spy_after_equal = spy.get();
            assert!(
                spy_after_equal > spy_after_w1,
                "B8 control: an EQUAL-key write must STILL re-fire the trigger effect \
                 (Signal::set has no equality-skip) — spy must advance. \
                 before={spy_after_w1} after={spy_after_equal}."
            );
            assert_eq!(
                child_tag(&rt, node_id),
                Some(Key::Two),
                "B8 control: the equal-key write must NOT advance the child type (the \
                 node-local change-guard short-circuits the rebuild)"
            );
            assert_eq!(
                dynamic_child_id(&rt, node_id),
                child_before_equal,
                "B8 control: the equal-key write must leave the child WidgetId STABLE \
                 (no rebuild) even though the effect re-fired"
            );

            // ── Write #2: Two→Three. The trigger re-fires AGAIN (spy++ past the
            //    control value) — proving it stays subscribed across MULTIPLE
            //    re-runs, not just the first. The child advances to Three. ────────
            key.set(Key::Three);
            pump(&mut rt, &mut painter, 2);
            let spy_after_w2 = spy.get();
            assert!(
                spy_after_w2 > spy_after_equal,
                "B8: the trigger effect must re-fire on the 2nd DISTINCT keying write \
                 too (spy must advance again) — proving it re-subscribes across \
                 EVERY flush, not just the first. before={spy_after_equal} \
                 after={spy_after_w2}."
            );
            assert_eq!(
                child_tag(&rt, node_id),
                Some(Key::Three),
                "B8: write #2 must swap the child to the Three-type subtree"
            );

            // The headline: the spy advanced on registration + write#1 + the equal
            // write + write#2 — i.e. ≥3 reads beyond registration, foreclosing the
            // "subscribe once, never re-run" mutant (which would leave the spy at
            // the registration value).
            assert!(
                spy_after_w2 >= spy_after_register + 3,
                "B8 (headline): the trigger effect must have re-fired on the 1st write, \
                 the equal write, AND the 2nd write (≥3 reads past registration). \
                 register={spy_after_register} final={spy_after_w2}. A 'subscribe \
                 once, never re-run' mutant leaves the spy at the registration value."
            );
        });
    });
}
