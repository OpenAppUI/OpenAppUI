//! **P3.10 SD-10 / PLAN §8.4 #13 — hot-reload preserves signal scope.**
//!
//! The `Signal<Theme>` returned by [`openapp_style::theme_from_path`]
//! keeps the SAME [`openapp_signals::SignalId`] across every reload.
//! Reloads call `.set()` on the same signal; they do **not** allocate
//! a fresh `Signal::new`. Subscribers attached pre-reload continue
//! firing post-reload.
//!
//! **Mutation-resistance witness (AP#9 BINDING):** mutate
//! `theme_from_path` to internally `*signal_ref = Signal::new(new_theme)`
//! (replace instead of `set`); the `signal.id() == signal_id_before`
//! assertion FAILS AND the subscriber-recording assertion FAILS
//! (because the new signal has no subscribers attached).
//!
//! This test depends on the P3.10 atomic AP#7 fold-in of
//! `pub fn Signal::id() -> SignalId` per Pitfall 9 BINDING DECISION
//! (audit task #259). The accessor lands in the same maker commit as
//! the hot-reload production code.

#![forbid(unsafe_code)]
use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use openapp_async::pump_pending_reloads;
use openapp_paint::Color;
use openapp_signals::{guarded_effect, SignalRuntime};
use openapp_style::theme_from_path;
// P4-theme-fix5: shares the `theme_system_signal` serial group because
// this file's `on_main` singleton-worker shim is the same pattern that
// underlies the load-bearing
// `seam_theme_system_signal_macos_appearance_kvo` deadlock —
// concurrent `on_main` calls from sibling test bodies contend on one
// worker's mpsc channel.
use serial_test::serial;
use tempfile::TempDir;

// ── Singleton worker thread (P3.1 pattern; mirror of the other
//    seam_hot_reload_* tests). The `Rc<RefCell>` capture below is
//    `!Send`, so the closure body cannot move across threads — but
//    `on_main` works because the closure runs ENTIRELY on the worker
//    thread; the `Rc` is created + cloned + dropped on the worker
//    thread without ever crossing a `Send` boundary.

use openapp_test_worker::on_main;

const WAIT_BUDGET: Duration = Duration::from_millis(400);
const POLL_STEP: Duration = Duration::from_millis(10);

#[test]
#[serial(theme_system_signal)]
fn hot_reload_preserves_signal_id_and_subscribers_across_reloads() {
    on_main(|| {
        let temp = TempDir::new().expect("tempdir");
        let path = temp.path().join("theme.toml");

        // Initial state.
        std::fs::write(&path, "[colors]\nbackground = \"#000000\"\n").expect("init write");
        let signal = theme_from_path(&path).expect("theme_from_path");
        // Snapshot the SignalId BEFORE attaching the effect — this is
        // the load-bearing "preserved across reloads" check.
        let id_before = signal.id();
        let initial_color = signal.peek().background;
        assert_eq!(initial_color, Color::rgb(0, 0, 0));

        // Attach an effect that records the background color on every
        // fire. The Rc<RefCell> stays alive across the test scope;
        // the effect closure captures a clone of each. The Signal
        // handle derives `Clone` with `T: Clone` (i.e. Theme: Clone —
        // satisfied); per ARCH §4.3 the handle clone is cheap (a
        // slotmap-key + scope-handle copy, ~16 bytes), not a deep
        // clone of the underlying signal cell.
        let recorded: Rc<RefCell<Vec<Color>>> = Rc::new(RefCell::new(Vec::new()));
        let recorded_for_effect = recorded.clone();
        let signal_for_effect = signal.clone();
        let _effect_handle = guarded_effect(move || {
            let theme = signal_for_effect.get();
            recorded_for_effect.borrow_mut().push(theme.background);
        });
        // Flush + drain any redundant initial fires. The `effect` API
        // runs the closure once on attach to capture its dep set; the
        // signal-runtime flush may re-fire the effect once more
        // depending on dirty-bit state. Both fires record the same
        // initial value, so we just observe that the recorded vec
        // is now non-empty and ends with the initial value.
        SignalRuntime::flush();
        {
            let initial_recorded = recorded.borrow().clone();
            assert!(
                !initial_recorded.is_empty(),
                "effect must fire at least once on registration"
            );
            assert!(
                initial_recorded.iter().all(|c| *c == Color::rgb(0, 0, 0)),
                "every pre-reload fire must record the initial black color; got {initial_recorded:?}"
            );
        }
        // Snapshot the pre-reload fire count so the post-reload
        // assertion can compute the delta correctly.
        let pre_reload_fire_count = recorded.borrow().len();

        // ─── Reload sequence ──────────────────────────────────────
        // Write three new colors in sequence. Each `wait_for_value`
        // drives the pump until the signal flips, with enough
        // spacing between writes that the debouncer flushes each
        // logical edit separately.
        let writes = [
            (
                "[colors]\nbackground = \"#ffffff\"\n",
                Color::rgb(0xff, 0xff, 0xff),
            ),
            (
                "[colors]\nbackground = \"#ff0000\"\n",
                Color::rgb(0xff, 0x00, 0x00),
            ),
            (
                "[colors]\nbackground = \"#00ff00\"\n",
                Color::rgb(0x00, 0xff, 0x00),
            ),
        ];
        // Accumulate the documented return-value of
        // pump_pending_reloads (the count of Signal::set calls) across
        // all three spaced edits so the return-count contract is
        // independently witnessed.
        let mut pump_returns = 0usize;
        for (content, expected) in writes {
            // Sleep > debounce window between writes so the
            // debouncer treats each as a separate logical edit.
            std::thread::sleep(Duration::from_millis(150));
            std::fs::write(&path, content).expect("reload write");
            wait_for_value(&signal, expected, &mut pump_returns);
        }

        // ─── Load-bearing assertions ───────────────────────────────

        // (0) Return-value contract (hot_reload.rs pump_pending_reloads):
        //     three debounce-separated logical edits (150ms spacing > the
        //     100ms DEBOUNCE_WINDOW) each yield AT LEAST one Signal::set,
        //     so the accumulated pump return is >= 3. The initial black
        //     value is seeded via Signal::new, NOT the pump, so it does
        //     not contribute.
        //
        //     We assert `>= 3`, NOT `== 3`: notify-debouncer-full's
        //     "exactly one notification per logical edit" is a BEST-EFFORT
        //     target, not a hard guarantee — under CPU/FS load a single OS
        //     write can surface as two coalesced debouncer batches, each
        //     re-reading + re-sending the (identical) theme, so an edit may
        //     legitimately drive an EXTRA Signal::set (empirically "got 4"
        //     was a load-only flake here; the values are still correct).
        //     The EXACT count contract (queued updates coalesce to one
        //     set) is pinned deterministically, free of FS timing, by
        //     `hot_reload::tests::pump_pending_reloads_applies_only_the_newest_queued_theme`
        //     (controlled channel sends), which is where the `total += 2` /
        //     hardcoded-return mutation kills live. Here the load-bearing
        //     correctness pin is the EXACT ordered reload-value sequence in
        //     assertion (2) below; assertion (0) only witnesses that every
        //     edit reached the pump (>= 3) and that the count tracks the
        //     reloads (not a hardcoded < 3 / 0).
        assert!(
            pump_returns >= 3,
            "three spaced logical edits => pump_pending_reloads must RETURN \
             at least 3 sets total (>=1 per edit; return-value contract \
             hot_reload.rs pump_pending_reloads); got {pump_returns}"
        );

        // (1) Signal identity is preserved across reloads. This is
        //     the strongest possible "same signal cell" check;
        //     side-channel evidence (subscriber count, value
        //     history) cannot distinguish "same signal" from
        //     "different signal with copied subscriber registry".
        assert_eq!(
            signal.id(),
            id_before,
            "Signal::id must be stable across reloads — \
             theme_from_path MUST call signal.set, NOT \
             *signal = Signal::new(...)"
        );

        // (2) Subscriber attached pre-reload continued firing on
        //     EACH of the 3 reloads. The recorded vec carries some
        //     number of pre-reload "black" fires (registration +
        //     possibly one or more runtime-flush re-fires that
        //     also see the still-black initial value) followed by
        //     the three reload colors in order. Filter out blacks
        //     and assert the reload tail matches exactly — this is
        //     mutation-resistant (a "subscriber dropped on reload"
        //     regression produces an empty filtered tail) AND
        //     non-flaky against the variable number of pre-reload
        //     fires the signal-runtime may produce.
        let final_recorded = recorded.borrow().clone();
        // Reference for clarity — kept as anti-regression marker
        // that the pre-reload baseline is non-empty (at least one
        // initial-fire reached the effect).
        let _baseline_unused = pre_reload_fire_count;
        let reload_fires: Vec<Color> = final_recorded
            .iter()
            .copied()
            .filter(|c| *c != Color::rgb(0, 0, 0))
            .collect();
        assert_eq!(
            reload_fires,
            vec![
                Color::rgb(0xff, 0xff, 0xff),
                Color::rgb(0xff, 0, 0),
                Color::rgb(0, 0xff, 0),
            ],
            "subscriber must observe each of the 3 reloads in order \
             (white → red → green); got non-black fires {reload_fires:?} \
             out of full recorded {final_recorded:?}"
        );
    });
}

fn wait_for_value(
    signal: &openapp_signals::ReadSignal<openapp_style::Theme>,
    expected: Color,
    pump_returns: &mut usize,
) {
    let deadline = Instant::now() + WAIT_BUDGET;
    loop {
        // Accumulate the documented Signal::set count (return-value
        // contract) rather than discarding it.
        *pump_returns += pump_pending_reloads();
        SignalRuntime::flush();
        if signal.peek().background == expected {
            return;
        }
        if Instant::now() >= deadline {
            panic!(
                "timed out after {}ms waiting for signal to flip to {expected:?}; \
                 last value: {:?}",
                WAIT_BUDGET.as_millis(),
                signal.peek().background
            );
        }
        std::thread::sleep(POLL_STEP);
    }
}
