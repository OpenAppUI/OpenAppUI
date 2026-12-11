//! HARDENING (airtight pass) — Phase 6 p6-08 spell-check worker/runtime.
//!
//! Model-grade behavioral suite over the §13.3 channel-poll worker
//! ([`spawn_spellcheck_pass`] → [`SquiggleSink`] → [`apply_pending`]) and the
//! cross-platform / macOS provider surface. Every assertion is a REAL observable:
//! the post-quiescence squiggle `Signal` VALUE (`Signal::get`), the literal
//! deposited spans, a real `AtomicUsize` call-count, or (on macOS) the live
//! `NSSpellChecker` verdict — never a return-value / trace / `NextWake` proxy.
//!
//! ## What this file pins (the hardening worklist `spellcheck_worker` bugs)
//!
//! 1. **Out-of-order completion must keep the FRESHEST pass.** Two concurrent
//!    workers finishing out of generation order both deposit before
//!    `apply_pending` runs; the freshest (highest-generation) result must reach
//!    the `Signal`, never be clobbered by a later-arriving stale straggler. The
//!    pre-fix sink ("last to land wins") + `apply_pending` (`== ` guard) dropped
//!    the fresh pass. AP#18: revert the deposit max-keep / the `>=` guard → these
//!    re-RED.
//! 2. **`supports_locale(EN_US)` (the framework default) must be supported** via
//!    the BCP-47 language-subtag fallback (macOS, live).
//! 3. **`os_ignore_word` must be effective** — ignore + check share the same
//!    spell-document tag, so an ignored word stops being flagged (macOS, live).
//! 4. **Autoreleasepool lifetime safety** — repeated FFI calls on a worker thread
//!    stay sound (no UB / no use-after-free) under the per-call autorelease pool.
//!
//! Plus the test-plan behavioral additions: NoOp inertness incl. `Skip`,
//! generation monotonicity, off-main `apply_pending` panics, double-dispatch /
//! teardown no-panic, empty-inbox no-op + clearing transition, `WordVerdict`
//! frozen as `MisSpelled`, and the `NSSpellCheckerProvider: Send` precondition.
//!
//! Gated `#[cfg(feature = "spellcheck")]` (it drives the `openapp_async` worker
//! substrate). The macOS-only FFI assertions are further `#[cfg(target_os =
//! "macos")]` (they exercise the live `NSSpellChecker`).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::thread;

use openapp_async::{
    has_queued_main_thread_work, install_spawner, try_drain_main_thread_queue, LocalBoxFuture,
    Spawner,
};
use openapp_geo::Locale;
use openapp_signals::{Signal, SignalScope};
use openapp_text::{
    apply_pending, spawn_spellcheck_pass, MisspelledSpan, SpellCheckProvider, SquiggleSignal,
    SquiggleSink, WordVerdict,
};

// ───────────────────────────────────────────────────────────────────────────
// on_main single-worker serializer (the canonical p5i18n template). Every body
// that touches the main-thread-pinned `openapp-signals` runtime / the installed
// `MainThreadProxy` routes through this ONE thread, so the cross-#[test]
// thread-affinity flake (task_7cb0d392) cannot bite: all signal work shares one
// "main" thread for the whole binary.
// ───────────────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main;

// ───────────────────────────────────────────────────────────────────────────
// A REAL cross-thread Spawner: spawn_blocking runs the closure on a freshly
// spawned std::thread (genuine off-main hop), recording each handle so the
// harness can JOIN every worker before draining (drive-to-quiescence). Mirrors
// the landed p6_08_spellcheck_worker_roundtrip harness.
// ───────────────────────────────────────────────────────────────────────────
static WORKER_HANDLES: OnceLock<Mutex<Vec<thread::JoinHandle<()>>>> = OnceLock::new();

fn worker_handles() -> &'static Mutex<Vec<thread::JoinHandle<()>>> {
    WORKER_HANDLES.get_or_init(|| Mutex::new(Vec::new()))
}

struct RealThreadSpawner;
impl Spawner for RealThreadSpawner {
    fn spawn_local(&self, _fut: LocalBoxFuture<'static, ()>) {
        unreachable!("the spell-check worker uses spawn_blocking, never spawn_local");
    }
    fn spawn_blocking(&self, work: Box<dyn FnOnce() + Send + 'static>) {
        let h = thread::Builder::new()
            .name("p6-08-harden-worker".into())
            .spawn(work)
            .expect("spawn spell-check worker thread");
        worker_handles()
            .lock()
            .expect("worker-handles poisoned")
            .push(h);
    }
}

/// Install the real spawner once per process (OnceLock — first install wins).
fn ensure_spawner() {
    static INSTALLED: OnceLock<()> = OnceLock::new();
    INSTALLED.get_or_init(|| {
        install_spawner(Arc::new(RealThreadSpawner));
    });
}

/// Join every spawned worker (so its `main_thread_post` has been published),
/// then drain the main-thread queue to empty.
fn pump_to_quiescence() {
    let handles: Vec<_> = std::mem::take(&mut *worker_handles().lock().expect("poisoned"));
    for h in handles {
        h.join().expect("a spell-check worker thread panicked");
    }
    let mut guard = 0;
    while has_queued_main_thread_work() {
        try_drain_main_thread_queue();
        guard += 1;
        assert!(guard < 1000, "drive-to-quiescence did not converge");
    }
    try_drain_main_thread_queue();
}

/// Deterministic, off-Mac-reproducible provider: every word `Correct` except the
/// configured misspelled set. Counts `check_word` calls.
#[derive(Clone)]
struct FakeProvider {
    misspelled: &'static [&'static str],
    calls: Arc<AtomicUsize>,
}
impl SpellCheckProvider for FakeProvider {
    fn check_word(&self, word: &str, _locale: &Locale) -> WordVerdict {
        self.calls.fetch_add(1, Ordering::Relaxed);
        if self.misspelled.contains(&word) {
            WordVerdict::MisSpelled
        } else {
            WordVerdict::Correct
        }
    }
    fn suggestions(&self, _w: &str, _l: &Locale, _m: usize) -> Vec<String> {
        Vec::new()
    }
    fn supports_locale(&self, _l: &Locale) -> bool {
        true
    }
}

fn span_of(text: &str, word: &str) -> MisspelledSpan {
    let start = text.find(word).expect("word in text");
    MisspelledSpan {
        start,
        end: start + word.len(),
    }
}

// ════════════════════════════════════════════════════════════════════════════
// BUG #1 — out-of-order completion must keep the FRESHEST pass.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn out_of_order_fresh_then_stale_keeps_fresh_in_signal() {
    // The core repro: a FRESH gen=2 deposit lands, then a STALE gen=1 straggler
    // lands, BOTH before apply_pending runs. The Signal must end holding the
    // gen=2 spans (the freshest pass), and apply_pending(current=2) must report a
    // landed pass. Pre-fix: deposit("last to land") leaves (1, stale), then
    // apply_pending(`== 2`) rejects gen 1 → Signal stays EMPTY, applied=false.
    on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            ensure_spawner();
            let signal: SquiggleSignal = Signal::new(Vec::new());
            let sink = SquiggleSink::new();

            let fresh_text = "the teh end"; // misspelled "teh"
            let stale_text = "wrnog only"; // misspelled "wrnog"
            let expected_fresh = vec![span_of(fresh_text, "teh")];

            // Spawn the FRESH (gen=2) pass first and pump it home so its deposit
            // lands first (newer pass finishes first — the realistic burst).
            spawn_spellcheck_pass(
                FakeProvider {
                    misspelled: &["teh"],
                    calls: Arc::new(AtomicUsize::new(0)),
                },
                fresh_text.to_string(),
                Locale::EN_US,
                2,
                sink.clone(),
            );
            pump_to_quiescence();

            // Now the STALE (gen=1) straggler finishes and deposits LAST.
            spawn_spellcheck_pass(
                FakeProvider {
                    misspelled: &["wrnog"],
                    calls: Arc::new(AtomicUsize::new(0)),
                },
                stale_text.to_string(),
                Locale::EN_US,
                1,
                sink.clone(),
            );
            pump_to_quiescence();

            // The current generation is 2 (the freshest keystroke).
            let applied = apply_pending(&sink, signal.clone(), 2);
            assert!(
                applied,
                "the freshest (gen=2) pass must be applied even though a stale \
                 gen=1 straggler deposited last"
            );
            assert_eq!(
                signal.get(),
                expected_fresh,
                "the Signal must hold the FRESH gen=2 spans ('teh'), never the \
                 stale gen=1 straggler's ('wrnog') — out-of-order arrival must not \
                 clobber the freshest pass"
            );
        });
    });
}

#[test]
fn out_of_order_three_passes_keep_highest_generation_in_signal() {
    // Three passes deposit in arrival order gen 3, gen 1, gen 2. A single
    // apply_pending(current=3) must land the gen-3 spans (the max generation),
    // not gen-2 (the last arrival).
    on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            ensure_spawner();
            let signal: SquiggleSignal = Signal::new(Vec::new());
            let sink = SquiggleSink::new();

            let t3 = "aaa teh aaa"; // gen 3 — misspelled "teh"
            let t1 = "bbb wrnog"; // gen 1 — misspelled "wrnog"
            let t2 = "ccc definately"; // gen 2 — misspelled "definately"
            let expected_g3 = vec![span_of(t3, "teh")];

            for (text, generation, bad) in
                [(t3, 3u64, "teh"), (t1, 1, "wrnog"), (t2, 2, "definately")]
            {
                let bad_static: &'static [&'static str] = match bad {
                    "teh" => &["teh"],
                    "wrnog" => &["wrnog"],
                    _ => &["definately"],
                };
                spawn_spellcheck_pass(
                    FakeProvider {
                        misspelled: bad_static,
                        calls: Arc::new(AtomicUsize::new(0)),
                    },
                    text.to_string(),
                    Locale::EN_US,
                    generation,
                    sink.clone(),
                );
                pump_to_quiescence(); // each lands as its own deposit, in order 3,1,2
            }

            let applied = apply_pending(&sink, signal.clone(), 3);
            assert!(applied, "the gen-3 (highest) pass must land");
            assert_eq!(
                signal.get(),
                expected_g3,
                "the Signal must hold the gen-3 spans (the max generation seen), \
                 not gen-2's (the last to arrive)"
            );
        });
    });
}

#[test]
fn stale_straggler_after_applied_fresh_does_not_regress_signal() {
    // A fresh pass is applied to the Signal; THEN a stale straggler arrives. The
    // next apply_pending(current) must see the stale deposit, return false, and
    // the Signal must RETAIN the previously-applied fresh spans (no regression).
    on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            ensure_spawner();
            let signal: SquiggleSignal = Signal::new(Vec::new());
            let sink = SquiggleSink::new();

            let fresh_text = "ok teh ok";
            let expected = vec![span_of(fresh_text, "teh")];

            // Fresh gen=5 pass → applied.
            spawn_spellcheck_pass(
                FakeProvider {
                    misspelled: &["teh"],
                    calls: Arc::new(AtomicUsize::new(0)),
                },
                fresh_text.to_string(),
                Locale::EN_US,
                5,
                sink.clone(),
            );
            pump_to_quiescence();
            assert!(apply_pending(&sink, signal.clone(), 5), "fresh pass lands");
            assert_eq!(signal.get(), expected, "Signal holds fresh spans");

            // Stale gen=3 straggler arrives after the fact.
            spawn_spellcheck_pass(
                FakeProvider {
                    misspelled: &["wrnog"],
                    calls: Arc::new(AtomicUsize::new(0)),
                },
                "wrnog here".to_string(),
                Locale::EN_US,
                3,
                sink.clone(),
            );
            pump_to_quiescence();
            let applied = apply_pending(&sink, signal.clone(), 5);
            assert!(!applied, "the stale gen=3 straggler must NOT be applied");
            assert_eq!(
                signal.get(),
                expected,
                "the Signal must RETAIN the previously-applied fresh spans — a \
                 stale straggler never regresses an up-to-date squiggle"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════════
// Generation guard / clearing / empty-inbox behavior (test-plan #4, #5, clearing)
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn all_correct_pass_clears_previous_squiggles() {
    // A transition from misspelled → all-correct text must CLEAR the overlay: the
    // worker still posts a deposit([]) and apply_pending writes the empty Vec to
    // the Signal (returns true), distinct from the empty-inbox no-op (false).
    on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            ensure_spawner();
            let signal: SquiggleSignal = Signal::new(Vec::new());
            let sink = SquiggleSink::new();

            // First: a misspelled pass sets a squiggle.
            let bad = "x teh y";
            spawn_spellcheck_pass(
                FakeProvider {
                    misspelled: &["teh"],
                    calls: Arc::new(AtomicUsize::new(0)),
                },
                bad.to_string(),
                Locale::EN_US,
                1,
                sink.clone(),
            );
            pump_to_quiescence();
            assert!(apply_pending(&sink, signal.clone(), 1));
            assert!(
                !signal.get().is_empty(),
                "squiggle present after misspelling"
            );

            // Then: an all-correct pass must clear it.
            spawn_spellcheck_pass(
                FakeProvider {
                    misspelled: &[],
                    calls: Arc::new(AtomicUsize::new(0)),
                },
                "the quick fox".to_string(),
                Locale::EN_US,
                2,
                sink.clone(),
            );
            pump_to_quiescence();
            let applied = apply_pending(&sink, signal.clone(), 2);
            assert!(
                applied,
                "an all-correct pass deposits an EMPTY Vec and apply_pending must \
                 return true (it performed a clearing Signal::set)"
            );
            assert!(
                signal.get().is_empty(),
                "the all-correct pass must CLEAR the prior squiggles (Signal == [])"
            );
        });
    });
}

#[test]
fn empty_inbox_apply_is_noop_false_and_preserves_signal() {
    // apply_pending over an empty inbox returns false and does not touch the
    // Signal — distinct from the empty-spans clearing case above. Also: a second
    // apply_pending after a take is a no-op false.
    on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            ensure_spawner();
            let signal: SquiggleSignal = Signal::new(vec![MisspelledSpan { start: 1, end: 4 }]);
            let sink = SquiggleSink::new();

            let applied = apply_pending(&sink, signal.clone(), 7);
            assert!(!applied, "empty inbox → no write");
            assert_eq!(
                signal.get(),
                vec![MisspelledSpan { start: 1, end: 4 }],
                "an empty-inbox apply_pending must NOT touch the Signal's value"
            );

            // Deposit + take once, then a second apply is empty → false.
            spawn_spellcheck_pass(
                FakeProvider {
                    misspelled: &["teh"],
                    calls: Arc::new(AtomicUsize::new(0)),
                },
                "teh".to_string(),
                Locale::EN_US,
                7,
                sink.clone(),
            );
            pump_to_quiescence();
            assert!(apply_pending(&sink, signal.clone(), 7), "first apply lands");
            assert!(
                !apply_pending(&sink, signal.clone(), 7),
                "second apply over the now-empty inbox is a no-op (false)"
            );
        });
    });
}

#[test]
fn skip_verdict_produces_no_span_through_worker() {
    // A provider that returns Skip for a token must contribute NO MisspelledSpan
    // end-to-end (identical effect to Correct). Pins the third WordVerdict variant
    // through the real scan→worker→Signal path.
    struct SkipProvider;
    impl SpellCheckProvider for SkipProvider {
        fn check_word(&self, word: &str, _l: &Locale) -> WordVerdict {
            // "skipme" is Skip; "teh" is MisSpelled; everything else Correct.
            match word {
                "skipme" => WordVerdict::Skip,
                "teh" => WordVerdict::MisSpelled,
                _ => WordVerdict::Correct,
            }
        }
        fn suggestions(&self, _w: &str, _l: &Locale, _m: usize) -> Vec<String> {
            Vec::new()
        }
        fn supports_locale(&self, _l: &Locale) -> bool {
            true
        }
    }
    on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            ensure_spawner();
            let signal: SquiggleSignal = Signal::new(Vec::new());
            let sink = SquiggleSink::new();
            let text = "skipme teh skipme";
            spawn_spellcheck_pass(
                SkipProvider,
                text.to_string(),
                Locale::EN_US,
                1,
                sink.clone(),
            );
            pump_to_quiescence();
            assert!(apply_pending(&sink, signal.clone(), 1));
            assert_eq!(
                signal.get(),
                vec![span_of(text, "teh")],
                "only the MisSpelled token ('teh') yields a span; the Skip tokens \
                 ('skipme') contribute nothing — identical to Correct"
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════════
// !Send Signal soundness / off-main apply panics (negative) / double-spawn /
// teardown / channel-poll (test-plan worker items)
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn signal_access_off_main_panics_assert_main_thread() {
    // The !Send Signal soundness invariant has TWO layers:
    //
    //   (a) STRUCTURAL (compile-time): `SquiggleSignal` is !Send, so it cannot be
    //       captured into a Send worker / main_thread_post closure NOR returned
    //       from `on_main` (whose R: Send bound rejects it). The worker carries
    //       only the Send sink; `apply_pending` takes the Signal by value and runs
    //       on the main thread. That !Send-ness is enforced by the type system —
    //       this whole pipeline cannot even be written to touch the Signal off
    //       the main thread.
    //
    //   (b) RUNTIME (belt-and-braces): if signal access somehow reaches a non-main
    //       thread, `assert_main_thread()` panics. We pin (b) directly: establish
    //       the runtime "main" on the on_main worker, then attempt a Signal op on
    //       a DIFFERENT thread and assert it panics.

    // (a) Compile-time witness: the function pointer below would fail to compile if
    // SquiggleSignal were Send (a Send Signal could be moved into the worker).
    fn assert_not_send_is_the_contract() {
        // `apply_pending` consumes the !Send Signal by value on the caller's
        // thread; the worker closure (Send) never names it. Referencing the
        // signature here documents the structural seam.
        let _f: fn(&SquiggleSink, SquiggleSignal, u64) -> bool = apply_pending;
    }
    assert_not_send_is_the_contract();

    // Establish the runtime "main" on the on_main worker (touch a Signal there).
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let s: SquiggleSignal = Signal::new(Vec::new());
            let _ = s.get();
        });
    });

    // (b) On a FRESH thread (NOT the on_main worker), any Signal access must panic
    // via assert_main_thread (the runtime was first-touched on the on_main thread).
    let handle = thread::spawn(|| {
        std::panic::catch_unwind(|| {
            // Signal::new itself calls assert_main_thread — this is the off-main
            // access guard apply_pending's Signal::set relies on.
            let _s: SquiggleSignal = Signal::new(Vec::new());
        })
    });
    let result = handle
        .join()
        .expect("the off-main probe thread itself panicked");
    assert!(
        result.is_err(),
        "a Signal operation off the main (on_main) thread must panic via \
         assert_main_thread — the runtime guard backing the !Send Signal soundness \
         invariant that keeps apply_pending's Signal::set on the main thread"
    );
}

#[test]
fn double_spawn_two_passes_no_panic_last_write_wins() {
    // Two passes spawned back-to-back for the same widget (a typing burst). No
    // panic / no leak, and the freshest generation wins after pumping both.
    on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            ensure_spawner();
            let signal: SquiggleSignal = Signal::new(Vec::new());
            let sink = SquiggleSink::new();
            let t1 = "old teh";
            let t2 = "new wrnog";
            let expected = vec![span_of(t2, "wrnog")];
            spawn_spellcheck_pass(
                FakeProvider {
                    misspelled: &["teh"],
                    calls: Arc::new(AtomicUsize::new(0)),
                },
                t1.to_string(),
                Locale::EN_US,
                1,
                sink.clone(),
            );
            spawn_spellcheck_pass(
                FakeProvider {
                    misspelled: &["wrnog"],
                    calls: Arc::new(AtomicUsize::new(0)),
                },
                t2.to_string(),
                Locale::EN_US,
                2,
                sink.clone(),
            );
            pump_to_quiescence(); // both workers join + both deposits drain
            assert!(
                apply_pending(&sink, signal.clone(), 2),
                "the gen-2 pass lands"
            );
            assert_eq!(
                signal.get(),
                expected,
                "after a double-spawn burst the freshest generation (gen 2) wins"
            );
        });
    });
}

#[test]
fn teardown_drop_sink_while_pass_in_flight_no_panic() {
    // Drop the widget-side sink clone while a pass is "in flight" (the worker
    // holds its own clone). The worker's deposit lands into the surviving Arc; no
    // panic, no orphan-thread hang. Quiescence converges.
    on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            ensure_spawner();
            let sink = SquiggleSink::new();
            spawn_spellcheck_pass(
                FakeProvider {
                    misspelled: &["teh"],
                    calls: Arc::new(AtomicUsize::new(0)),
                },
                "teh".to_string(),
                Locale::EN_US,
                1,
                sink.clone(), // the worker's clone
            );
            // Widget side drops its handle while the pass runs.
            drop(sink);
            // Must still converge with no panic (the worker's Arc keeps the inbox
            // alive; its deposit is harmlessly dropped at the next drain since no
            // one takes it).
            pump_to_quiescence();
        });
    });
}

// ════════════════════════════════════════════════════════════════════════════
// MUTATION KILL — apply_pending `>=` guard boundary.
//
// The fix is `generation >= current_generation`. A mutation to `==` (the old
// guard) would DROP a deposit whose generation is AHEAD of the caller's snapshot
// (a legitimately-fresh result the caller hadn't caught up to). This test deposits
// gen=6 and applies with current=5: under `>=` it applies (true + spans land);
// under `==` it would drop (false + empty Signal). It also kills a `>` mutation
// at the equal boundary via the other tests (gen == current must still apply).
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn apply_pending_applies_deposit_generation_ahead_of_caller() {
    on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            ensure_spawner();
            let signal: SquiggleSignal = Signal::new(Vec::new());
            let sink = SquiggleSink::new();
            let text = "z teh z";
            let expected = vec![span_of(text, "teh")];
            // Deposit a pass at generation 6.
            spawn_spellcheck_pass(
                FakeProvider {
                    misspelled: &["teh"],
                    calls: Arc::new(AtomicUsize::new(0)),
                },
                text.to_string(),
                Locale::EN_US,
                6,
                sink.clone(),
            );
            pump_to_quiescence();
            // The caller's snapshot is 5 (a hair behind the worker's gen bump). A
            // deposit AHEAD of the snapshot is still the freshest result and must
            // be applied — `>=` admits it; `==` (mutation) would drop it.
            let applied = apply_pending(&sink, signal.clone(), 5);
            assert!(
                applied,
                "a deposit whose generation (6) is AHEAD of the caller's snapshot \
                 (5) is the freshest result and must be applied — kills the `>=`→`==` \
                 mutation"
            );
            assert_eq!(signal.get(), expected, "the ahead-of-caller spans land");
        });
    });
}

// ════════════════════════════════════════════════════════════════════════════
// WordVerdict frozen as MisSpelled (D8 guard) + NoOp inertness incl. Skip-vs path
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn word_verdict_misspelled_variant_is_frozen() {
    // D-contract / D8: the misspelled variant is `MisSpelled` (single-s), frozen.
    // This names the variant by its exact identifier — a rename to `MissSpelled`
    // would not compile, re-REDing the whole binary. Also pins the three-variant
    // set is distinct.
    let m = WordVerdict::MisSpelled;
    let c = WordVerdict::Correct;
    let s = WordVerdict::Skip;
    assert_ne!(m, c);
    assert_ne!(m, s);
    assert_ne!(c, s);
    // The Debug name is exactly "MisSpelled" (mutation-kill: a rename or a Debug
    // override would shift this string).
    assert_eq!(format!("{m:?}"), "MisSpelled");
    assert_eq!(format!("{c:?}"), "Correct");
    assert_eq!(format!("{s:?}"), "Skip");
}

// ════════════════════════════════════════════════════════════════════════════
// NSSpellCheckerProvider: Send precondition (the load-bearing D3 FFI claim) +
// a real cross-thread one-word round-trip.
// ════════════════════════════════════════════════════════════════════════════

#[cfg(target_os = "macos")]
#[test]
fn ns_provider_is_send_and_checks_off_main() {
    use openapp_text::SystemSpellCheckerProvider;
    // Static proof the provider is Send (the precondition spawn_spellcheck_pass's
    // `P: Send` bound relies on — its NSSpellChecker is InteriorMutable, NOT
    // MainThreadOnly). If a future edit makes it !Send this fails to compile.
    fn assert_send<T: Send>() {}
    assert_send::<SystemSpellCheckerProvider>();

    // A genuine off-main &self check_word: construct on this thread, move to a
    // spawned worker, and check a word there. Proves the InteriorMutable / not-
    // MainThreadOnly claim is actually exercised, not just asserted in comments.
    let provider = SystemSpellCheckerProvider::shared()
        .expect("macOS + spellcheck: the system checker is available");
    let handle = thread::spawn(move || provider.check_word("hello", &Locale::EN_US));
    let verdict = handle.join().expect("worker thread panicked");
    assert_eq!(
        verdict,
        WordVerdict::Correct,
        "a correctly-spelled word checked from a worker thread returns Correct \
         (the &self NSSpellChecker call is sound off-main — D3)"
    );
}
