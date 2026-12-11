//! ADVERSARIAL BREAK-IT suite, WAVE 4 (branch `sv2-adversarial`).
//!
//! **Surface: debug-vs-release divergence, invariant guards, and diagnostic
//! quality on the failure paths.**
//!
//! Much of this crate's safety is spelled `debug_assert!` /
//! `#[cfg(debug_assertions)]`, which VANISHES from the builds users ship. The
//! full inventory over `crates/openapp-signals/src` is 5 guard families:
//!
//!   1. `assert_main_thread` (runtime.rs:41-59) — debug `debug_assert_eq!`,
//!      release `#[inline(always)] fn(){}`. Already pinned by
//!      `harden_thread-affinity_release_is_noop.rs`; re-pinned here only as the
//!      DIAGNOSTIC BAR the cycle report is measured against (`g5`).
//!   2. The cycle cap (runtime.rs:212-238) — debug `panic!`, release
//!      `log::error!` + return. Attacked by `w1` + `w2`.
//!   3. The leak sentinel (leak_sentinel.rs, whole module) — recording and
//!      state are `#[cfg(debug_assertions)]`. Documented exactly; `g1`.
//!   4. Seven `debug_assert_eq!(cell.type_id, TypeId::of::<T>(), ..)` guards
//!      (signal.rs:537/566/639/777/809/903/1012) whose release fall-through is
//!      `.downcast_ref().expect("type-checked above")`. Attacked by `g2` —
//!      **no public path reaches a type mismatch**, so the useless release
//!      message is not a live hazard. Reported as a green pin, not a finding.
//!   5. `debug_assert!(popped.is_some())` in `WidgetTrackingGuard::drop`
//!      (runtime.rs:1508-1522). Attacked by `w3` + `g4`: the underflow it
//!      guards is structurally unreachable, while the violation that IS
//!      reachable through the public API is unguarded in every profile.
//!
//! # The invariant under attack (quoted)
//!
//! * `graph.rs:650-651` on clearing the pending-paint flag inside
//!   `flush_graph`: *"Clearing it here keeps the post-`flush()`
//!   `!has_pending()` precondition holding"* — the crate states a
//!   post-`flush()` quiescence precondition. `w1` shows the cycle break
//!   violates it permanently.
//! * `signal.rs:268-281` (`drain_graveyard`): the graveyard is *"the single
//!   reclaim point"*, run *"at the end of every `SignalRuntime::flush`"*.
//!   `w4` shows that trailing call is the ONLY cleanup in this crate not
//!   protected by an RAII guard, so any unwind out of a flush skips it.
//! * `runtime.rs:1469-1472` (`WidgetTrackingGuard`): *"the pop fires on EVERY
//!   exit path ... this is the load-bearing correctness guarantee for the
//!   push-discipline contract."* `w3` shows the pop is not the guard's OWN
//!   entry.
//!
//! # Witness shape for a release-only defect
//!
//! Per the wave brief: where a defect is "release loses/hides what debug
//! catches", the witness is written so it still bites in the DEFAULT (debug)
//! run. Two shapes are used here:
//!
//!   * `w1` / `w3` / `w4` pin an invariant that is broken in BOTH profiles;
//!     only the CONSEQUENCE diverges (debug = loud crash, release = silent
//!     livelock / silent mis-paint). These fail under plain `cargo nextest run`
//!     and under `--release`.
//!   * `w2` is genuinely profile-split: the debug arm asserts the panic message
//!     names a source location (RED); the release arm can only pin the
//!     documented "does not panic" half, because the release diagnostic goes to
//!     a `log::error!` an integration test cannot observe (`log` is a `[dependencies]`
//!     entry of the lib, not a dev-dependency, so no test can install a sink) —
//!     which is itself the point `w1`'s message makes.
//!
//! # Measured debug-vs-release divergences (both profiles actually run)
//!
//! | probe | debug | release |
//! |---|---|---|
//! | cycle flush | `panic!` | returns; `log::error!` (invisible without a sink) |
//! | cycle flush → reclaim point | SKIPPED (unwind) | runs |
//! | cycle flush → `has_pending()` | `true` (livelock) | `true` (livelock) |
//! | `leak_sentinel::site_table()` | 1 row / 6 live | 0 rows |
//! | converging flush | identical | identical |
//!
//! The two bare-`RefCell` payload panics (wave 3) are excluded by the brief.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::panic::AssertUnwindSafe;
use std::rc::Rc;

use openapp_geo::WidgetId;
use openapp_signals::{
    derived, guarded_effect, FieldTag, ReadSignal, Signal, SignalRuntime, SignalScope,
};

// =========================================================================
// Singleton `on_main` worker — pins the runtime to ONE thread (house idiom).
// =========================================================================

use openapp_test_worker::on_main;

/// (signal cells, computation cells) AFTER a graveyard drain.
fn settled() -> (usize, usize) {
    SignalRuntime::drain_graveyard();
    (
        SignalRuntime::signal_count(),
        SignalRuntime::computation_count(),
    )
}

/// Run `f` with the panic hook muted; return the panic message if it panicked.
fn catch_msg<F: FnOnce()>(f: F) -> Option<String> {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let r = std::panic::catch_unwind(AssertUnwindSafe(f));
    std::panic::set_hook(prev);
    match r {
        Ok(()) => None,
        Err(p) => Some(
            p.downcast_ref::<String>()
                .cloned()
                .or_else(|| p.downcast_ref::<&str>().map(|s| (*s).to_string()))
                .unwrap_or_else(|| "<non-string panic>".to_string()),
        ),
    }
}

/// Build the canonical 2-node feedback loop (`a -> b(derived) -> effect -> a`)
/// and return a counter of effect-body runs. The returned handles must be kept
/// alive by the caller — under V2 the handle owns the cell.
#[allow(clippy::type_complexity)]
fn feedback_loop() -> (
    Signal<i32>,
    ReadSignal<i32>,
    openapp_signals::EffectHandle,
    Rc<Cell<u32>>,
) {
    let a = Signal::new(0_i32);
    let b = {
        let a = a.clone();
        derived(move || a.get() + 1)
    };
    let runs = Rc::new(Cell::new(0_u32));
    let eff = {
        let a = a.clone();
        let b = b.clone();
        let runs = Rc::clone(&runs);
        guarded_effect(move || {
            runs.set(runs.get() + 1);
            let next = b.get();
            a.set(next);
        })
    };
    runs.set(0);
    (a, b, eff, runs)
}

// =========================================================================
// w1 — `flush()` must leave the graph QUIESCENT after it breaks a cycle.
// =========================================================================
//
// MECHANISM. `flush_graph` meters re-runs per computation and trips like this
// (graph.rs:804-808, and identically for effects at graph.rs:854-858):
//
//     cell.iter_count += 1;
//     if cell.iter_count > FLUSH_ITER_CAP {
//         return (FlushOutcome::CycleHit { node: comp }, counts);
//     }
//     cell.dirty = false;                 // <-- never reached on the trip
//
// The early return happens BEFORE the tripping node's `dirty` bit is cleared,
// and nothing on the `CycleHit` path in `SignalRuntime::flush`
// (runtime.rs:212-238) clears the abandoned subgraph either — that arm only
// panics (debug) or `log::error!`s (release). So after the "break", every
// abandoned computation is still `dirty`, and `SignalRuntime::has_pending()`
// (runtime.rs:274-282, whose third OR-arm is
// `g.computations.iter().any(|(_, c)| c.dirty)`) reports `true` FOREVER.
//
// The crate states the opposite invariant in its own source: graph.rs:650-651
// says clearing the pending-paint flag inside `flush_graph` "keeps the
// post-`flush()` `!has_pending()` precondition holding", and the flush() body
// (runtime.rs:186-189) spells out the failure mode by name — "that would
// busy-spin: the unchanged `has_pending()` NextWake gate keeps scheduling
// `Soon`".
//
// CONSEQUENCE, and this is where debug and release part company:
//   * debug   — the app dies on the first cycling frame with a panic.
//   * release — `flush()` returns, `has_pending()` stays true, so the host's
//     NextWake gate schedules another frame immediately; that frame flushes,
//     burns another FLUSH_ITER_CAP re-runs of the user's cycle, logs one
//     `log::error!` (a NO-OP unless the app installed a `log` sink — most
//     don't) and leaves the graph dirty again. The measured burn is a flat 8
//     cycle-body runs per flush, forever: a pinned CPU core and a flat battery,
//     with zero public affordance to detect it (`flush()` returns `()`).
//
// CONTROL. The identical shape without the write-back edge converges and DOES
// leave `has_pending() == false`, proving the assertion is about the cycle
// break and not about flush in general.
#[test]
fn w1_flush_must_leave_the_graph_quiescent_after_breaking_a_cycle() {
    let (control_pending, attack_pending, burn) = on_main(|| {
        // ── CONTROL: a converging graph. Same signal + derived + effect
        //    topology, minus the effect's write back into its own source.
        let control_pending = {
            let src = Signal::new(0_i32);
            let doubled = {
                let src = src.clone();
                derived(move || src.get() * 2)
            };
            let _eff = {
                let doubled = doubled.clone();
                guarded_effect(move || {
                    let _ = doubled.get();
                })
            };
            src.set(21);
            SignalRuntime::flush();
            SignalRuntime::has_pending()
        };

        // ── ATTACK: the same topology WITH the feedback edge.
        let (a, _b, _eff, runs) = feedback_loop();
        a.set(1);
        let mut burn = Vec::new();
        for _ in 0..4 {
            let before = runs.get();
            // Debug panics here; release logs and returns. Either way the
            // question is what state the graph is left in.
            let _ = catch_msg(SignalRuntime::flush);
            burn.push(runs.get() - before);
        }
        let attack_pending = SignalRuntime::has_pending();
        (control_pending, attack_pending, burn)
    });

    assert!(
        !control_pending,
        "control: a CONVERGING flush leaves the graph quiescent \
         (has_pending() == false). Observed pending = {control_pending}."
    );

    assert!(
        !attack_pending,
        "w1: breaking a cycle does not actually BREAK it — `flush()` abandons \
         the cyclic subgraph WITHOUT clearing its dirty bits, so \
         `SignalRuntime::has_pending()` is still `true` after {n} consecutive \
         flushes and stays true forever. Measured cycle-body runs per flush: \
         {burn:?} — a flat FLUSH_ITER_CAP of work every single frame, with no \
         progress. The control (identical graph minus the feedback edge) \
         reached has_pending() == false in ONE flush.\n\
         \n\
         Mechanism: graph.rs:804-808 (and :854-858) `return (CycleHit, ..)` \
         fires BEFORE `cell.dirty = false`, and the `CycleHit` arm in \
         runtime.rs:212-238 only panics / logs — it never quiesces the \
         abandoned subgraph. `has_pending()` (runtime.rs:274-282) ORs in \
         `computations.iter().any(|(_, c)| c.dirty)`.\n\
         \n\
         Consequence — this is the debug/release fork. DEBUG: the panic kills \
         the app, so nobody sees the state. RELEASE (`debug_assertions` off, \
         what users run): no panic; the host's NextWake gate reads \
         `has_pending() == true` and schedules a frame; that frame burns \
         another cap's worth of the user's cycle and re-dirties the graph. The \
         app pins a core and never idles. The only signal to the outside is one \
         `log::error!` per frame, which is a no-op unless the app installed a \
         `log` sink — and `flush()` returns `()`, so there is no programmatic \
         way to notice at all. The crate names this exact failure mode in its \
         own source (runtime.rs:186-189, \"that would busy-spin\") and asserts \
         the opposite invariant at graph.rs:650-651 (\"keeps the post-`flush()` \
         `!has_pending()` precondition holding\").\n\
         \n\
         Fix: on `FlushOutcome::CycleHit`, clear `dirty` on the tripping node \
         AND on every computation still dirty in the abandoned round before \
         returning — a break that leaves the work queued is not a break. \
         Additionally give the host a way to see it: return the `FlushOutcome` \
         from `SignalRuntime::flush()` (or expose a monotonic \
         `cycle_breaks()` counter), so a release build can surface a runaway \
         cycle instead of silently melting the battery.",
        n = burn.len(),
    );
}

// =========================================================================
// w2 — the cycle report must name the offending computation in SOURCE terms.
// =========================================================================
//
// MECHANISM. runtime.rs:214-236 formats the cycle report — in debug:
//
//   "openapp-signals: cycle detected at computation ComputationKey(1v1);
//    re-run depth 9 exceeded iteration cap 8 (per ARCH §4.3 cycle handling)"
//
// and in release the same opaque key with LESS information (the re-run depth
// is dropped, because `graph::iter_count_of` is itself
// `#[cfg(debug_assertions)]`, graph.rs:1234-1236).
//
// `ComputationKey(1v1)` is a slotmap key. It is not printable by user code, not
// correlatable with anything the user wrote, and not stable across runs. A GUI
// app with a few hundred `derived`/`effect` registrations gets no way to find
// the loop — the report names the crate and the operation but not the OFFENDER
// and not the FIX.
//
// The bar is set inside this same crate. `Graph::dropped_signal_panic`
// (graph.rs:444-505) spends four paragraphs naming the footgun, the mechanism,
// and the exact remedy; `assert_main_thread` (runtime.rs:48-53) names the
// crate, the rule, the ARCH section AND both thread ids (pinned as `g5`). The
// cycle report — the ONE diagnostic a reactive runtime exists to produce — is
// the weakest message in the crate.
//
// The data needed is already being collected one layer away: `effect()`
// (effect.rs:103-104) and `Signal::new` (signal.rs:412-417) already capture
// `Location::caller()` for the leak sentinel. Nothing stores it on
// `ComputationCell`.
//
// PROFILE SPLIT. Only the debug arm can assert on a message: the release
// diagnostic is a `log::error!`, and `log` is a `[dependencies]` entry of the
// lib rather than a dev-dependency, so an integration test cannot install a
// sink to read it. The release arm therefore pins only the documented
// "does not panic" half. That asymmetry IS the reportable fact, and `w1`
// carries it.
#[test]
fn w2_the_cycle_report_must_name_the_offending_computation_in_source_terms() {
    let report = on_main(|| {
        let (a, _b, _eff, _runs) = feedback_loop();
        a.set(1);
        catch_msg(SignalRuntime::flush)
    });

    #[cfg(debug_assertions)]
    {
        let msg = report
            .clone()
            .expect("debug build: the cycle cap must panic (runtime.rs:215-224)");

        // Control: the report already clears the two EASY bars.
        assert!(
            msg.contains("openapp-signals"),
            "control: the cycle report names the crate. Got: {msg}"
        );
        assert!(
            msg.contains("cycle"),
            "control: the cycle report names the operation. Got: {msg}"
        );

        // The bar it does NOT clear: pointing at the user's code.
        assert!(
            msg.contains(".rs:"),
            "w2: the cycle report does not name a single line of the \
             developer's source. The whole message is:\n  {msg}\n\
             `ComputationKey(1v1)` is an internal slotmap key — user code \
             cannot print it, cannot map it to a `derived`/`effect` it wrote, \
             and cannot rely on it across runs. In an app with a few hundred \
             registrations this is unactionable: the developer is told a cycle \
             exists and nothing about where.\n\
             \n\
             Control (same crate, same failure class): \
             `Graph::dropped_signal_panic` (graph.rs:444-505) names the \
             footgun, the mechanism AND the fix in four paragraphs; \
             `assert_main_thread` (runtime.rs:48-53) names the crate, the rule, \
             the ARCH section and both offending thread ids. The cycle \
             report — the signature diagnostic of a reactive runtime — is the \
             weakest message in the crate.\n\
             \n\
             The release arm is strictly worse: runtime.rs:226-236 logs the \
             SAME opaque key minus the re-run depth (`graph::iter_count_of` is \
             `#[cfg(debug_assertions)]`, graph.rs:1234-1236) through \
             `log::error!`, which emits nothing at all unless the app installed \
             a `log` sink.\n\
             \n\
             Fix: every ingredient already exists — `derived()` (derived.rs:57), \
             `effect()` (effect.rs:103-104) and `Signal::new` \
             (signal.rs:412-417) ALL carry `#[track_caller]` and already \
             capture `Location::caller()` for the leak sentinel. Nothing new \
             has to be plumbed to the call site: store that \
             `&'static Location` on `ComputationCell` (16 bytes, no \
             allocation, cheap enough to keep in release) and print the \
             registration site's `file:line` in BOTH the debug panic and the \
             release log — plus the one-line fix (\"an effect that writes a \
             signal it also reads forms a loop; read with `peek()` or split \
             the state\").\n\
             \n\
             NOTE (2026-07-27): an earlier draft of this message claimed \
             `derived()` had no `#[track_caller]`. That was true of the tip \
             this witness was authored against and became false at \
             `3372e4ca0` (\"owner-first registration\"), which added it. The \
             defect itself is unaffected — the location is captured and then \
             discarded rather than stored on the computation — but the fix is \
             now strictly cheaper than originally written."
        );
    }

    #[cfg(not(debug_assertions))]
    {
        // Release: only the documented half is observable from a test — the
        // break does not panic (runtime.rs:226-236). The message itself goes
        // to `log::error!`, which no integration test can capture because
        // `log` is a lib dependency, not a dev-dependency.
        assert!(
            report.is_none(),
            "release: the cycle cap must break without panicking \
             (runtime.rs:226-236). Got a panic instead: {report:?}"
        );
    }
}

// =========================================================================
// w3 — a `WidgetTrackingGuard` must remove the entry IT pushed.
// =========================================================================
//
// MECHANISM. `SignalRuntime::push_widget_tracking` (runtime.rs:1100-1106) is
// `pub`. It pushes `(WidgetId, FieldTag)` onto a thread-local stack and returns
// a guard that carries NO DATA at all (runtime.rs:1500-1506 — the only field is
// `PhantomData<*const ()>`). Its `Drop` (runtime.rs:1508-1522) blind-pops the
// TOP of the stack and then:
//
//     debug_assert!(popped.is_some(), "... WidgetTrackingStack underflow ...")
//
// That assert guards a condition that CANNOT HAPPEN: guards are minted 1:1 with
// pushes, are not `Clone`, and `std::mem::forget` is the only way to lose one
// (which would over-fill, not under-fill, the stack). `g4` pins its
// unreachability. Meanwhile the violation that IS reachable from safe,
// public-API-only code — dropping the guards in a non-LIFO order, i.e. a plain
// `drop(outer)` — is unguarded, in EVERY profile, and even if it were spelled
// `debug_assert!` it would evaporate from the release build users ship.
//
// The correct shape exists ten files away: `run_computation`'s `PopOnDrop`
// (graph.rs:932-941) carries the key it pushed and identity-checks the pop
// (`debug_assert_eq!(popped, Some(self.comp))`).
//
// CONSEQUENCE. The widget-tracking stack is what `Signal::get` consults to
// decide WHICH widget subscribed a read (runtime.rs:1608-1632). Attribute a
// read to the wrong widget and P3.7 dirty propagation marks the wrong widget
// dirty on the next `Signal::set`: the widget that genuinely reads the signal
// never repaints (stale pixels that no amount of interaction fixes) while an
// unrelated widget repaints every frame. Silent in debug, silent in release.
//
// CONTROL. The identical sequence with strict LIFO drops attributes the read
// correctly, so the defect is the drop ORDER and not the harness.
#[test]
fn w3_a_widget_tracking_guard_must_remove_the_entry_it_pushed() {
    let (lifo, misordered, top_during) = on_main(|| {
        // Fixture id: test fixture ids, never handed to a live arena.
        let w_outer = WidgetId::from_raw(NonZeroU64::new(9001).unwrap());
        let w_inner = WidgetId::from_raw(NonZeroU64::new(9002).unwrap());
        let s = Signal::new(0_i32);

        // ── CONTROL: strict LIFO — the inner guard drops first, exactly as a
        //    nested `paint_subtree(parent) -> paint_subtree(child)` unwinds.
        let lifo = {
            let go = SignalRuntime::push_widget_tracking(w_outer, FieldTag::PaintOnly);
            let gi = SignalRuntime::push_widget_tracking(w_inner, FieldTag::PaintOnly);
            let _ = s.get(); // read from INSIDE the inner widget's body
            drop(gi);
            drop(go);
            (
                SignalRuntime::widget_subscription_count(w_outer),
                SignalRuntime::widget_subscription_count(w_inner),
            )
        };
        SignalRuntime::unregister_widget_subscriptions(None, w_outer);
        SignalRuntime::unregister_widget_subscriptions(None, w_inner);

        // ── ATTACK: the OUTER guard is dropped first. Plain safe Rust, no
        //    `unsafe`, no `mem::forget` — just an explicit `drop`.
        let (misordered, top_during) = {
            let go = SignalRuntime::push_widget_tracking(w_outer, FieldTag::PaintOnly);
            let gi = SignalRuntime::push_widget_tracking(w_inner, FieldTag::PaintOnly);
            drop(go); // pops the INNER entry — the guard carries no identity
            let top = SignalRuntime::current_widget_tracking();
            let _ = s.get(); // still lexically inside the inner widget's body
            drop(gi);
            (
                (
                    SignalRuntime::widget_subscription_count(w_outer),
                    SignalRuntime::widget_subscription_count(w_inner),
                ),
                format!("{top:?}"),
            )
        };
        (lifo, misordered, top_during)
    });

    assert_eq!(
        lifo,
        (0, 1),
        "control: with strict LIFO guard drops, the read inside the inner \
         widget's body is attributed to the INNER widget \
         (outer_subs, inner_subs) == (0, 1). Observed {lifo:?}."
    );

    assert_eq!(
        misordered,
        (0, 1),
        "w3: dropping the OUTER guard first silently re-points the whole \
         tracking stack — the read that happened inside the INNER widget's \
         body was attributed to the OUTER widget. Observed \
         (outer_subs, inner_subs) = {misordered:?} where the LIFO control \
         (byte-identical apart from drop order) produced (0, 1). While the \
         inner guard was still alive, `current_widget_tracking()` reported \
         {top_during} — the outer widget.\n\
         \n\
         Mechanism: `WidgetTrackingGuard` (runtime.rs:1500-1506) carries NO \
         data — its only field is `PhantomData<*const ()>` — so its `Drop` \
         (runtime.rs:1508-1522) blind-pops whatever is on top and can only \
         `debug_assert!(popped.is_some())`. That assert guards \
         UNDERFLOW, which is structurally unreachable (guards are 1:1 with \
         pushes and are not `Clone` — pinned by `g4`), while the reachable \
         violation (non-LIFO drop) is unguarded. And a `debug_assert` would \
         not be enough anyway: it vanishes from the release build, so a \
         shipped app would mis-attribute silently.\n\
         \n\
         Consequence: the stack is exactly what `Signal::get` consults to \
         record `(widget_id, signal, field_tag)` edges \
         (runtime.rs:1608-1632). A mis-attributed edge means the next \
         `Signal::set` marks the WRONG widget dirty — the widget that \
         actually reads the signal shows stale pixels forever while an \
         unrelated one repaints every frame. Nothing anywhere reports it.\n\
         \n\
         Fix: give the guard the identity `run_computation`'s `PopOnDrop` \
         already has (graph.rs:932-941 — it stores `self.comp` and \
         `debug_assert_eq!(popped, Some(self.comp))`). Store the pushed \
         `(WidgetId, FieldTag)` plus the stack depth on \
         `WidgetTrackingGuard`, remove exactly that entry on drop \
         (positional, always-on — not a `debug_assert`), and keep an \
         identity `debug_assert_eq!` on top for the developer's benefit."
    );
}

// =========================================================================
// w4 — flush()'s reclaim point must run on EVERY exit path.
// =========================================================================
//
// MECHANISM. `SignalRuntime::flush` (runtime.rs:155-247) ends with
//
//     crate::signal::drain_graveyard();
//
// as a bare trailing statement, and `drain_graveyard`'s own rustdoc
// (signal.rs:268-281) calls it "the single reclaim point ... Called at the end
// of every `SignalRuntime::flush`". If anything unwinds out of the flush that
// line never runs, and every cell whose last handle dropped during that frame
// stays in the slotmap.
//
// Two ordinary things unwind out of a flush:
//   * a panicking effect body — an app bug, `.unwrap()` on a `None`, an
//     assertion in view code. That this aborts the flush is already blessed
//     (`spec_reentrancy-panic_one_effect_panic_aborts_remaining_flush.rs`);
//     that it also skips the reclaim point is not.
//   * in DEBUG only, the cycle panic (runtime.rs:215-224) — measured
//     divergence: after the same cycling flush this crate reports
//     signal_count 3 in debug (reclaim skipped) and 2 in release (reclaim
//     ran).
//
// This is the ONLY cleanup in the crate left unguarded. Every sibling uses
// RAII precisely because of unwind: `SignalScope::run`'s `Pop` (scope.rs:70-77),
// `run_computation`'s `PopOnDrop` (graph.rs:932-941), the graveyard drain's own
// `BatchGuard` (signal.rs:337-355), `WidgetTrackingGuard`,
// `SubscriptionOwnerGuard`, `WakeWindowScope`. `BatchGuard` in particular
// exists to keep an unwinding payload `Drop` from stranding the batch — the
// same hazard, one stack frame lower, already solved.
//
// CONSEQUENCE. A sticky per-frame fault (an effect that panics on every frame
// because the state it reads is bad) plus a host that catches per-frame panics
// gives strictly monotonic growth of live signal cells: measured 1 → 2 → 3 → 4
// → 5 → 6 over five frames of ordinary mint-and-drop churn. That is precisely
// the leak-by-losing-track class the V2 handle-ownership redesign exists to
// retire, reintroduced on the failure path. One clean flush repairs it, so it
// is bounded by how long the fault persists — but a fault that fires every
// frame persists for the session.
//
// CONTROL. The identical five frames with a non-panicking effect reclaim
// everything: delta 0.
#[test]
fn w4_the_flush_reclaim_point_must_run_on_every_exit_path() {
    let (control_delta, attack_delta, attack_series) = on_main(|| {
        // ── CONTROL: five frames of churn, effect never panics.
        let control_delta = {
            let src = Signal::new(0_i32);
            let _eff = {
                let src = src.clone();
                guarded_effect(move || {
                    let _ = src.get();
                })
            };
            SignalRuntime::flush();
            let after_setup = settled();
            for i in 0..5 {
                {
                    let _churn = Signal::new(i);
                }
                src.set(i + 1);
                SignalRuntime::flush();
            }
            let end = (
                SignalRuntime::signal_count(),
                SignalRuntime::computation_count(),
            );
            (
                end.0 as i64 - after_setup.0 as i64,
                end.1 as i64 - after_setup.1 as i64,
            )
        };

        // ── ATTACK: identical five frames, effect panics from frame 1 on.
        let (attack_delta, attack_series) = {
            let trip = Rc::new(Cell::new(false));
            let src = Signal::new(0_i32);
            let _eff = {
                let src = src.clone();
                let trip = Rc::clone(&trip);
                guarded_effect(move || {
                    let v = src.get();
                    assert!(!trip.get(), "app bug in effect body (v={v})");
                })
            };
            SignalRuntime::flush();
            let after_setup = settled();
            trip.set(true);
            let mut series = vec![after_setup.0];
            for i in 0..5 {
                {
                    let _churn = Signal::new(i);
                }
                src.set(i + 1);
                let _ = catch_msg(SignalRuntime::flush);
                series.push(SignalRuntime::signal_count());
            }
            let end = (
                SignalRuntime::signal_count(),
                SignalRuntime::computation_count(),
            );
            (
                (
                    end.0 as i64 - after_setup.0 as i64,
                    end.1 as i64 - after_setup.1 as i64,
                ),
                series,
            )
        };
        (control_delta, attack_delta, attack_series)
    });

    assert_eq!(
        control_delta,
        (0, 0),
        "control: five frames of mint-and-drop churn with a NON-panicking \
         effect reclaim everything — (signal_delta, computation_delta) == \
         (0, 0). Observed {control_delta:?}."
    );

    assert_eq!(
        attack_delta,
        (0, 0),
        "w4: `SignalRuntime::flush()` skips its own reclaim point when \
         anything unwinds out of it. Five frames of identical churn with an \
         effect that panics leaked one signal cell per frame — \
         (signal_delta, computation_delta) = {attack_delta:?} against the \
         control's (0, 0). The measured signal_count series across those \
         frames was {attack_series:?}: strictly monotonic, one per frame.\n\
         \n\
         Mechanism: runtime.rs:246 calls `crate::signal::drain_graveyard()` as \
         a BARE TRAILING STATEMENT at the end of `flush()`. A panic in an \
         effect body (blessed as flush-aborting by \
         `spec_reentrancy-panic_one_effect_panic_aborts_remaining_flush.rs`) \
         unwinds straight past it, so every cell whose last handle dropped \
         during that frame stays in the slotmap — even though \
         `drain_graveyard`'s own rustdoc (signal.rs:268-281) calls it \"the \
         single reclaim point\", \"called at the end of every \
         `SignalRuntime::flush`\". In DEBUG the cycle panic \
         (runtime.rs:215-224) takes the same exit: the measured divergence for \
         one cycling flush is signal_count 3 in debug (reclaim skipped) vs 2 in \
         release (reclaim ran).\n\
         \n\
         This is the only cleanup in the crate left unguarded. Every sibling is \
         RAII for exactly this reason — `SignalScope::run`'s `Pop` \
         (scope.rs:70-77), `run_computation`'s `PopOnDrop` (graph.rs:932-941), \
         `WidgetTrackingGuard`, `SubscriptionOwnerGuard`, `WakeWindowScope`, \
         and most pointedly `BatchGuard` (signal.rs:337-355), which exists so \
         an unwinding payload `Drop` cannot strand the in-flight batch: the \
         same hazard, one frame lower, already solved.\n\
         \n\
         Consequence: a sticky per-frame fault (an effect that panics every \
         frame on bad state) under a host that catches per-frame panics grows \
         live cells monotonically for the whole session — the \
         leak-by-losing-track class V2 exists to retire, reintroduced on the \
         failure path.\n\
         \n\
         Fix: wrap the flush body in a drop-guard whose `Drop` calls \
         `drain_graveyard()`, so the reclaim point fires on the unwind path \
         too — the same shape `BatchGuard` already uses, and re-entrancy-safe \
         because `drain_graveyard` takes no outstanding borrow."
    );
}

// =========================================================================
// g1 — leak sentinel: records in debug, documented-empty in release.
// =========================================================================
//
// ATTACK: does the `#[cfg(debug_assertions)]` gate on the whole sentinel hide
// anything the docs do NOT already state? It does not. leak_sentinel.rs:146-148
// says `site_table()` is "available in every build; in a release build
// (`debug_assertions` off) the tracking is compiled out, so this always returns
// an empty `Vec`", and :250-251 says the same for
// `take_captured_warnings_for_test`. Both hold exactly.
//
// HELD. Reported as a green pin, not a finding — the behaviour is documented
// verbatim. The capability genuinely lost in release is worth writing down
// though: `site_table()` is empty AND `SignalRuntime::signal_count()` is
// `#[cfg(any(test, feature = "__test-support"))]`, so a shipped release binary
// has NO introspection into cell counts or mint sites at all. An empty table
// is also indistinguishable from a clean one — there is no
// `tracking_enabled()` predicate a DevTools pane could use to say "diagnostic
// unavailable in this build" rather than "no leaks". Documented, so pinned
// rather than filed.
#[test]
fn g1_leak_sentinel_is_live_in_debug_and_documented_empty_in_release() {
    let (rows, warnings, live_after_drop) = on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_signals::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_signals::leak_sentinel"])
                .expect("reset after fixture teardown")
        };
        openapp_signals::leak_sentinel::set_threshold_for_test(3);
        openapp_signals::leak_sentinel::begin_capture_for_test();
        // Six default-scope mints from ONE `#[track_caller]` site, all RETAINED
        // — the V2 shape of the leak the sentinel exists to catch.
        let held: Vec<Signal<i32>> = (0..6).map(Signal::new).collect();
        let rows = openapp_signals::leak_sentinel::site_table();
        let warnings = openapp_signals::leak_sentinel::take_captured_warnings_for_test();
        let counted: Vec<usize> = rows.iter().map(|r| r.live_count).collect();
        drop(held);
        SignalRuntime::drain_graveyard();
        let live_after_drop: Vec<usize> = openapp_signals::leak_sentinel::site_table()
            .iter()
            .map(|r| r.live_count)
            .collect();
        (counted, warnings.len(), live_after_drop)
    });

    #[cfg(debug_assertions)]
    {
        assert_eq!(
            rows,
            vec![6],
            "debug: the sentinel LIVE-counts the six retained default-scope \
             mints from the single call site (leak_sentinel.rs:99-107). \
             Observed {rows:?}."
        );
        assert_eq!(
            warnings, 1,
            "debug: crossing the (test-lowered) threshold emits exactly one \
             once-per-site warning (leak_sentinel.rs:437-447). Observed \
             {warnings}."
        );
        assert_eq!(
            live_after_drop,
            vec![0],
            "debug: the count is decrement-aware — dropping every handle \
             returns the site to zero (leak_sentinel.rs:367-383). Observed \
             {live_after_drop:?}."
        );
    }

    #[cfg(not(debug_assertions))]
    {
        assert!(
            rows.is_empty(),
            "release: `site_table()` is documented to return an empty Vec \
             (leak_sentinel.rs:146-148). Observed {rows:?}."
        );
        assert_eq!(
            warnings, 0,
            "release: `take_captured_warnings_for_test` is documented to \
             return empty (leak_sentinel.rs:250-251). Observed {warnings}."
        );
        assert!(
            live_after_drop.is_empty(),
            "release: still empty after the handles drop. Observed \
             {live_after_drop:?}."
        );
    }
}

// =========================================================================
// g2 — slot reuse cannot produce a payload TYPE CONFUSION.
// =========================================================================
//
// ATTACK on guard family (4): seven `debug_assert_eq!(cell.type_id,
// TypeId::of::<T>(), ..)` guards (signal.rs:537, 566, 639, 777, 809, 903, 1012)
// vanish in release, leaving `downcast_ref::<T>().expect("type-checked
// above")` — a message that names neither the crate nor the operation nor any
// fix. So: can a user reach a type mismatch at all?
//
// The strongest public-API route is slotmap slot RECYCLING: mint `Signal<u64>`,
// drop it, drain, mint `Signal<String>` into the freed slot, then try to read
// the old cell through the recycled key. It does not work, and cannot:
//   * a `SignalKey` is never handed to user code — reading requires a handle;
//   * the only surviving key-bearing handle is `WeakSignal`, whose `upgrade`
//     goes through `Rc::upgrade` on the token, so it reads `None` the instant
//     the last owning handle drops (signal.rs:1091-1097) — it never even
//     reaches the slotmap;
//   * every `SignalCell` is constructed in exactly two places
//     (`new_in_scope` signal.rs:459-481, `allocate_signal_cell`
//     signal.rs:1203-1217), both of which set `type_id` from the same `T` the
//     handle is parameterised on.
//
// HELD. The `type_id` guards are unreachable belt-and-braces, so their weak
// release fall-through is not a live hazard. (Slot-version safety generally was
// already cleared in an earlier wave; this pin is specifically about TYPE
// CONFUSION reaching the `.expect("type-checked above")`.)
#[test]
fn g2_slot_reuse_cannot_produce_a_payload_type_confusion() {
    let (upgrade_is_none, recycled, delta) = on_main(|| {
        let base = settled();
        let weak = {
            let a: Signal<u64> = Signal::new(0xDEAD_BEEF_u64);
            let w = a.downgrade();
            drop(a);
            w
        };
        SignalRuntime::drain_graveyard();
        // Recycle the freed slot with a DIFFERENT payload type.
        let b: Signal<String> = Signal::new("recycled".to_string());
        let upgrade_is_none = weak.upgrade().is_none();
        let recycled = b.get();
        drop(b);
        let end = settled();
        (
            upgrade_is_none,
            recycled,
            (end.0 as i64 - base.0 as i64, end.1 as i64 - base.1 as i64),
        )
    });

    assert!(
        upgrade_is_none,
        "g2: a `WeakSignal<u64>` whose cell was reclaimed and whose slot was \
         then reused by a `Signal<String>` must NOT upgrade — otherwise a \
         `u64` read would hit a `String` cell and land on the release \
         `.expect(\"type-checked above\")`. Observed an upgrade."
    );
    assert_eq!(
        recycled, "recycled",
        "g2: the recycled slot reads back as its own type."
    );
    assert_eq!(
        delta,
        (0, 0),
        "g2: no cell or computation residue. Observed {delta:?}."
    );
}

// =========================================================================
// g3 — a signal outliving its creating `SignalScope` still reads correctly.
// =========================================================================
//
// ATTACK on the crate's exemplar diagnostic. `Graph::dropped_signal_panic`
// (graph.rs:444-505) is the high-water mark for message quality here, so the
// obvious question for this surface is what a user actually sees when they
// reach it. The answer is that under V2 they cannot reach it by the route the
// message describes: `new_in_scope` (signal.rs:459-481) deliberately does NOT
// register the cell in `scope.signals`, so dropping a `SignalScope` sweeps
// nothing and the handle keeps the cell alive.
//
// HELD — and this is the right V2 behaviour, not a defect. Pinned so a future
// change that re-introduces scope sweeping trips here. Honest note: the panic
// TEXT still describes V1 mechanics ("a `Signal::new(...)` created INSIDE a
// `for_each` ... view closure ... is disposed on the next diff/rebuild"), which
// this pin shows is no longer how the runtime behaves. That is a doc-vs-code
// drift on an unreachable path, not a finding.
#[test]
fn g3_a_signal_outliving_its_creating_scope_still_reads_correctly() {
    let (value, panicked) = on_main(|| {
        let escaped: Signal<i32> = {
            let scope = SignalScope::new();
            scope.run(|| Signal::new(4242_i32))
            // `scope` drops here.
        };
        SignalRuntime::drain_graveyard();
        let mut observed = 0;
        let msg = catch_msg(|| {
            observed = escaped.peek();
        });
        let value = if msg.is_none() {
            escaped.get()
        } else {
            observed
        };
        (value, msg)
    });

    assert!(
        panicked.is_none(),
        "g3: under V2 a signal whose creating `SignalScope` has dropped is \
         still owned by its handle — reading it must not panic. Got: \
         {panicked:?}."
    );
    assert_eq!(
        value, 4242,
        "g3: the escaped signal still holds its value after its creating \
         scope dropped."
    );
}

// =========================================================================
// g4 — the widget-tracking UNDERFLOW debug_assert is unreachable.
// =========================================================================
//
// This is the control that makes `w3` undeniable. `WidgetTrackingGuard::drop`
// spends its only guard on `debug_assert!(popped.is_some(), "... underflow
// ...")` (runtime.rs:1512-1519). Underflow requires more pops than pushes, and
// the public API cannot produce that: `push_widget_tracking` is the only way to
// get a guard, it pushes exactly one entry per guard, and the guard is neither
// `Clone` nor `Copy`. Ten nested pushes with ten LIFO drops empty the stack
// exactly, never panic, and never trip the assert.
//
// HELD. So the one guard on this structure protects the impossible case while
// the reachable one (`w3`) is unprotected in every profile.
#[test]
fn g4_widget_tracking_stack_underflow_is_unreachable_from_the_public_api() {
    let (deepest_top, final_top, panicked) = on_main(|| {
        let mut deepest_top = None;
        let msg = catch_msg(|| {
            let mut guards = Vec::new();
            for i in 1..=10_u64 {
                // Fixture id: test fixture ids, never handed to a live arena.
                let w = WidgetId::from_raw(NonZeroU64::new(7000 + i).unwrap());
                guards.push(SignalRuntime::push_widget_tracking(w, FieldTag::PaintOnly));
            }
            deepest_top = SignalRuntime::current_widget_tracking();
            // LIFO teardown — `Vec::pop` drops the last-pushed guard first.
            while let Some(g) = guards.pop() {
                drop(g);
            }
        });
        (deepest_top, SignalRuntime::current_widget_tracking(), msg)
    });

    assert!(
        panicked.is_none(),
        "g4: ten pushes with ten LIFO drops must not panic — the underflow \
         `debug_assert!` (runtime.rs:1512-1519) is unreachable from the public \
         API. Got: {panicked:?}."
    );
    assert_eq!(
        deepest_top,
        Some((
            WidgetId::from_raw(NonZeroU64::new(7010).unwrap()),
            FieldTag::PaintOnly
        )),
        "g4: at maximum depth the TOP of the stack is the last-pushed widget. \
         Observed {deepest_top:?}."
    );
    assert_eq!(
        final_top, None,
        "g4: the stack is exactly empty after balanced push/drop — no \
         underflow, no residue. Observed {final_top:?}."
    );
}

// =========================================================================
// g5 — the thread-affinity diagnostic meets the crate's high bar.
// =========================================================================
//
// The bar `w2` measures the cycle report against. `assert_main_thread`
// (runtime.rs:41-54) is a `debug_assert_eq!` whose message names the crate, the
// rule, the governing ARCH section, and BOTH thread ids — everything a
// developer needs, with no internal keys. In release it is compiled to an empty
// `#[inline(always)]` function (runtime.rs:57-59); that half is already pinned
// by `harden_thread-affinity_release_is_noop.rs` and is only re-checked here so
// this file's picture of the guard inventory is complete.
//
// HELD in both profiles.
#[test]
fn g5_thread_affinity_diagnostic_meets_the_crate_high_bar() {
    // Seat the affinity `OnceLock` on the worker thread first.
    on_main(|| {
        let _scope = SignalScope::new();
    });
    // Now reach a no-`Signal`-argument entry point from a DIFFERENT thread.
    let msg = catch_msg(|| {
        let _ = SignalRuntime::has_pending();
    });

    #[cfg(debug_assertions)]
    {
        let m = msg.expect("debug: the affinity assert must fire on thread B");
        for needle in [
            "openapp-signals",
            "single-threaded",
            "ARCH §4.3",
            "ThreadId",
        ] {
            assert!(
                m.contains(needle),
                "g5: the affinity diagnostic must contain {needle:?} — this is \
                 the message-quality bar the cycle report (`w2`) fails. Got: \
                 {m}"
            );
        }
    }

    #[cfg(not(debug_assertions))]
    {
        assert!(
            msg.is_none(),
            "g5 (release): the affinity check is compiled to a no-op \
             (runtime.rs:57-59), so the foreign-thread call must not panic. \
             Got: {msg:?}"
        );
    }
}

// =========================================================================
// g6 — converging-flush semantics are byte-identical in debug and release.
// =========================================================================
//
// The counterweight to `w1`/`w2`/`w4`: on the HAPPY path nothing about this
// crate's observable behaviour depends on `debug_assertions`. Values, memoised
// recompute counts, effect run counts, quiescence and cell accounting are all
// identical under `cargo nextest run` and `cargo nextest run --release`
// (verified by running both). Pinned so a future `#[cfg(debug_assertions)]`
// that leaks into the value path is caught immediately.
//
// HELD in both profiles.
#[test]
fn g6_converging_flush_semantics_are_identical_in_debug_and_release() {
    let (values, derived_runs, effect_runs, pending, delta) = on_main(|| {
        let base = settled();
        let src = Signal::new(1_i32);
        let d_runs = Rc::new(Cell::new(0_u32));
        let e_runs = Rc::new(Cell::new(0_u32));
        let doubled = {
            let src = src.clone();
            let d_runs = Rc::clone(&d_runs);
            derived(move || {
                d_runs.set(d_runs.get() + 1);
                src.get() * 2
            })
        };
        let mut values = Vec::new();
        let eff = {
            let doubled = doubled.clone();
            let e_runs = Rc::clone(&e_runs);
            guarded_effect(move || {
                e_runs.set(e_runs.get() + 1);
                let _ = doubled.get();
            })
        };
        SignalRuntime::flush();
        d_runs.set(0);
        e_runs.set(0);

        for v in [2, 2, 3] {
            src.set(v);
            SignalRuntime::flush();
            values.push(doubled.get());
        }
        let pending = SignalRuntime::has_pending();
        let (dr, er) = (d_runs.get(), e_runs.get());
        drop(eff);
        drop(doubled);
        drop(src);
        let end = settled();
        (
            values,
            dr,
            er,
            pending,
            (end.0 as i64 - base.0 as i64, end.1 as i64 - base.1 as i64),
        )
    });

    assert_eq!(
        values,
        vec![4, 4, 6],
        "g6: derived values are profile-independent. Observed {values:?}."
    );
    assert_eq!(
        derived_runs, 3,
        "g6: the derived recomputes once per dirtying write in either profile \
         (three writes → three recomputes). Observed {derived_runs}."
    );
    assert_eq!(
        effect_runs, 2,
        "g6: the memo suppresses the no-op middle write in either profile, so \
         the effect runs twice, not three times. Observed {effect_runs}."
    );
    assert!(
        !pending,
        "g6: a converging flush quiesces in either profile. Observed \
         pending = {pending}."
    );
    assert_eq!(
        delta,
        (0, 0),
        "g6: no cell or computation residue in either profile. Observed \
         {delta:?}."
    );
}
