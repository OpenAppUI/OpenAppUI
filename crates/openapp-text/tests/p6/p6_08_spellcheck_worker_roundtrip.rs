//! INTENTIONAL RED — Phase 6 p6-08 (spell-check runtime/worker) BEHAVIORAL
//! acceptance witness, **deliverable #1** (the squiggle round-trip, Chain A).
//!
//! # What it pins (band-aid-immune observable, AP#15)
//!
//! A spell-check pass crosses a REAL worker thread (`openapp_async::spawn_blocking`),
//! scans a known-misspelled model snapshot against a DETERMINISTIC test provider
//! (NOT the live `NSSpellChecker` — this must be reproducible off a Mac), marshals
//! the `Send` `Vec<MisspelledSpan>` result home via `main_thread_post`, and — after
//! the main-thread drain — the squiggle `Signal<Vec<MisspelledSpan>>` holds the
//! misspelled word's EXACT byte span. The observable is the **real `Signal` value**
//! read via `Signal::get` after drive-to-quiescence — never a return value, trace,
//! or `NextWake` proxy. A worker that returns a bogus span (or never updates the
//! Signal) fails the exact-coordinate assertion.
//!
//! # Why this is the right gate
//!
//! - The `Signal` is the literal reactive cell the squiggle overlay (p6-10) + the
//!   correction menu (p6-09) read. Asserting the post-quiescence `Signal` value is
//!   reading the production cell the worker pipeline writes.
//! - The span coordinates are checked against the byte range of `"teh"` in the
//!   model text, so a non-empty-but-wrong span also REDs (not merely "non-empty").
//! - The `!Send` `Signal` is NEVER captured into the worker / marshal closures
//!   (it would not compile / would panic `assert_main_thread`); the worker carries
//!   only the `Send` result + a `Send` `SquiggleSink` inbox, and the main-thread
//!   `apply_pending` performs the `Signal::set`. This witness exercises that exact
//!   sound bridge.
//!
//! # AP#18 revert-replay (stated for the maker)
//!
//! Reverting the worker wiring — deleting the `spawn_spellcheck_pass` body's
//! `main_thread_post` deposit, or the `apply_pending` `Signal::set` — leaves the
//! `Signal` at its initial empty value after quiescence, re-REDing the
//! `!get().is_empty()` + exact-span assertions. Mutating `NoOpSpellChecker` /
//! the deterministic provider to report `Correct` for `"teh"` also re-REDs.
//!
//! # is_red classification
//!
//! is_red = false — this is a GREEN acceptance test authored AT EXECUTION against
//! the now-landed p6-08 worker API (`spawn_spellcheck_pass` / `SquiggleSink` /
//! `apply_pending`). It is structurally a behavioral gate: it greens because the
//! real wiring lands, and re-REDs if that wiring is reverted (AP#18 above).
//!
//! Registry: docs/build/phase6-RichText/INDEX.md § Behavioral witnesses, card
//! p6-08. Spec: docs/build/phase6-RichText/p6-08-spellcheck-runtime-worker.md
//! (Acceptance gate, Deliverable #1).
//!
//! Gated `#[cfg(feature = "spellcheck")]` — it drives the `openapp_async` worker
//! substrate the `spellcheck` feature turns on. Run:
//! `cargo test -p openapp-text --features spellcheck --test p6_08_spellcheck_worker_roundtrip`.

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
    apply_pending, MisspelledSpan, SpellCheckProvider, SquiggleSignal, SquiggleSink, WordVerdict,
};

// ───────────────────────────────────────────────────────────────────────────
// Single-thread harness for the main-thread-pinned `openapp-signals` runtime
// (the on_main singleton-worker serializer — the canonical p5i18n template).
// `cargo test` spawns a fresh OS thread per `#[test]`; the signals runtime + the
// `MainThreadProxy` install are pinned to ONE thread, so every test body that
// touches them routes through this serializer.
// ───────────────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main;

// ───────────────────────────────────────────────────────────────────────────
// A REAL cross-thread `Spawner`: `spawn_blocking` runs the closure on a freshly
// spawned `std::thread` (genuine off-main worker hop, NOT the synchronous
// `noop_spawner`), with each spawned handle recorded so the harness can JOIN
// every worker before draining (drive-to-quiescence). This exercises the literal
// `spawn_blocking` → `main_thread_post` cross-thread marshaling the production
// worker uses.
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
            .name("p6-08-spellcheck-worker".into())
            .spawn(work)
            .expect("spawn spell-check worker thread");
        worker_handles()
            .lock()
            .expect("worker-handles poisoned")
            .push(h);
    }
}

/// Join every spawned worker thread (so its `main_thread_post` has been
/// published), then drain the main-thread queue until empty — the
/// drive-to-quiescence harness the §13.3 channel-poll witnesses use.
fn pump_to_quiescence() {
    // Join all in-flight workers so their marshaled deposits are enqueued.
    let handles: Vec<_> = std::mem::take(&mut *worker_handles().lock().expect("poisoned"));
    for h in handles {
        h.join().expect("a spell-check worker thread panicked");
    }
    // Drain the main-thread queue (runs the deposit closures on THIS thread).
    // Loop in case a drained closure spawned more work (it does not here, but
    // the loop is the canonical quiescence shape).
    let mut guard = 0;
    while has_queued_main_thread_work() {
        try_drain_main_thread_queue();
        guard += 1;
        assert!(guard < 1000, "drive-to-quiescence did not converge");
    }
    // One final drain even if the probe already read false (covers the case
    // where the deposit landed before the probe — try_drain is a no-op when
    // empty).
    try_drain_main_thread_queue();
}

/// A deterministic, off-Mac-reproducible provider: every word is `Correct`
/// EXCEPT the configured misspelled set, which is `MisSpelled`. `Send + 'static`
/// so it crosses to the worker thread.
struct FakeProvider {
    misspelled: &'static [&'static str],
    /// Records how many times `check_word` ran (proof the worker reached the
    /// provider, not a short-circuit).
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
    fn suggestions(&self, _word: &str, _locale: &Locale, _max: usize) -> Vec<String> {
        Vec::new()
    }
    fn supports_locale(&self, _locale: &Locale) -> bool {
        true
    }
}

const MODEL_TEXT: &str = "I think teh cat sat";

#[test]
fn spellcheck_pass_roundtrips_misspelled_span_to_signal() {
    // The model snapshot has exactly one misspelled word, "teh", at a known byte
    // range. Compute the expected span from the literal so the test is robust to
    // edits of MODEL_TEXT.
    let teh_start = MODEL_TEXT.find("teh").expect("model text contains 'teh'");
    let expected = MisspelledSpan {
        start: teh_start,
        end: teh_start + "teh".len(),
    };

    on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            // Install the real cross-thread spawner + the MainThreadProxy (first
            // install in this binary wins the OnceLock).
            install_spawner(Arc::new(RealThreadSpawner));

            // The widget-owned squiggle Signal (eagerly allocated, like
            // `version: Signal<u64>`) + the Send result inbox.
            let signal: SquiggleSignal = Signal::new(Vec::new());
            let sink = SquiggleSink::new();

            // Baseline: the Signal is empty before any pass.
            assert!(
                signal.get().is_empty(),
                "the squiggle Signal must start empty (no pass has run yet)"
            );

            let calls = Arc::new(AtomicUsize::new(0));
            let provider = FakeProvider {
                misspelled: &["teh"],
                calls: Arc::clone(&calls),
            };

            // === The production pass under test ===
            let generation = 1u64;
            openapp_text::spawn_spellcheck_pass(
                provider,
                MODEL_TEXT.to_string(),
                Locale::EN_US,
                generation,
                sink.clone(),
            );

            // Drive the worker→main round-trip to quiescence, then apply the
            // freshest pass to the !Send Signal (main-thread write).
            pump_to_quiescence();
            let applied = apply_pending(&sink, signal.clone(), generation);

            // The worker genuinely reached the provider (it called check_word for
            // each word-like token — proof the scan ran off-main, not a stub).
            assert!(
                calls.load(Ordering::Relaxed) >= 1,
                "the worker must have called the provider's check_word at least once"
            );
            assert!(
                applied,
                "apply_pending must report a fresh pass landed (a non-stale deposit)"
            );

            // Band-aid-immune observable: the REAL Signal value after the round
            // trip — non-empty AND the EXACT byte span of the misspelled word.
            let spans = signal.get();
            assert!(
                !spans.is_empty(),
                "after the worker round-trip the squiggle Signal must hold a \
                 non-empty misspelled-range set"
            );
            assert_eq!(
                spans,
                vec![expected],
                "the squiggle Signal must hold EXACTLY the misspelled word's byte \
                 span (start..end of 'teh'), proving the worker scanned the real \
                 text and marshaled the correct geometry — not a bogus/empty span"
            );
        });
    });
}

#[test]
fn stale_pass_is_dropped_by_generation_guard() {
    // A second pass tagged with an OLDER generation than the widget's current
    // generation must be DROPPED by apply_pending (last-write-wins on the
    // freshest generation) — the load-bearing anti-typing-flood guard.
    on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            install_spawner(Arc::new(RealThreadSpawner));

            let signal: SquiggleSignal = Signal::new(Vec::new());
            let sink = SquiggleSink::new();

            let provider = FakeProvider {
                misspelled: &["teh"],
                calls: Arc::new(AtomicUsize::new(0)),
            };

            // The widget has advanced to generation 5 (the user kept typing); a
            // pass born at generation 2 finishes late.
            let stale_generation = 2u64;
            let current_generation = 5u64;
            openapp_text::spawn_spellcheck_pass(
                provider,
                MODEL_TEXT.to_string(),
                Locale::EN_US,
                stale_generation,
                sink.clone(),
            );

            pump_to_quiescence();
            let applied = apply_pending(&sink, signal.clone(), current_generation);

            assert!(
                !applied,
                "a pass whose generation is stale (superseded by a newer mutation) \
                 must NOT update the Signal"
            );
            assert!(
                signal.get().is_empty(),
                "the stale pass's spans must be dropped — the Signal stays at its \
                 pre-pass value (the generation guard prevents a stale result from \
                 painting an out-of-date squiggle)"
            );
        });
    });
}
