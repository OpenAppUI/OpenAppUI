//! **P3.10 SD-5 — best-effort recovery: a corrupt reload never corrupts
//! the live signal.**
//!
//! Full-pipeline complement to the deterministic
//! `hot_reload::tests::asset_pump_sets_on_ok_and_keeps_prior_on_decode_err`
//! unit test (which pins the `AssetPump::drain` `Err` arm directly). Here
//! the whole FS → debouncer → main-decode path runs: a valid image is
//! watched, the file is overwritten with GARBAGE, then with a second
//! valid image. The contract (`watched_font` rustdoc "Post-init decode
//! failures"): a reload whose bytes fail to decode is dropped — the prior
//! valid handle stays — so the live `Signal<ImageHandle>` must NEVER hold
//! a broken/empty payload.
//!
//! Assertions:
//! 1. The final signal decodes the SECOND valid image (4×4) — proving the
//!    watcher stayed live through the garbage write (non-vacuous).
//! 2. `Signal::id()` is stable throughout.
//! 3. The subscriber's recorded dimension history contains ONLY the two
//!    VALID sizes (2×2, 4×4) — never `(0,0)` or any other — proving the
//!    garbage reload was skipped, not applied as a broken handle.
//!
//! (If the two spaced writes coalesce into one debounce batch the bg
//! thread re-reads the current 4×4 bytes and the garbage is never seen —
//! the invariant still holds; the `Err`-arm coverage is guaranteed
//! deterministically by the unit test regardless.)

#![forbid(unsafe_code)]
use std::cell::RefCell;
use std::rc::Rc;
use std::thread;
use std::time::{Duration, Instant};

use openapp_async::pump_pending_reloads;
use openapp_paint::test_support::fixtures::sample_png_bytes;
use openapp_signals::{guarded_effect, SignalRuntime};
use openapp_style::{watched_image, ImageHandle};
use tempfile::TempDir;

use openapp_test_worker::on_main;

const WAIT_BUDGET: Duration = Duration::from_millis(600);
const POLL_STEP: Duration = Duration::from_millis(10);

#[test]
fn corrupt_reload_is_skipped_and_never_corrupts_the_signal() {
    on_main(|| {
        let temp = TempDir::new().expect("tempdir");
        let path = temp.path().join("asset.png");

        std::fs::write(&path, sample_png_bytes(2, 2, [255, 0, 0, 255])).expect("init write");
        let signal = watched_image(&path).expect("watched_image seeds from a valid PNG");
        let id_before = signal.id();
        assert_eq!(
            (
                signal.peek().image().width(),
                signal.peek().image().height()
            ),
            (2, 2)
        );

        let recorded: Rc<RefCell<Vec<(u32, u32)>>> = Rc::new(RefCell::new(Vec::new()));
        let recorded_for_effect = recorded.clone();
        let signal_for_effect = signal.clone();
        let _effect = guarded_effect(move || {
            let h = signal_for_effect.get();
            recorded_for_effect
                .borrow_mut()
                .push((h.image().width(), h.image().height()));
        });
        SignalRuntime::flush();

        // Corrupt write — NOT a valid PNG. Decode must fail; the signal
        // must keep the prior 2x2 handle (no broken state emitted).
        thread::sleep(Duration::from_millis(150));
        std::fs::write(&path, b"GARBAGE not a PNG at all").expect("garbage write");

        // Second, VALID write — a 4x4. This one MUST apply, proving the
        // watcher survived the garbage (the pipeline is still live).
        thread::sleep(Duration::from_millis(150));
        std::fs::write(&path, sample_png_bytes(4, 4, [0, 255, 0, 255])).expect("valid write");

        let mut pump_returns = 0usize;
        wait_for_dims(&signal, (4, 4), &mut pump_returns);

        // (1) Final valid 4x4 applied.
        assert_eq!(
            (
                signal.peek().image().width(),
                signal.peek().image().height()
            ),
            (4, 4),
            "the second, valid reload must apply — the watcher survived the garbage write"
        );
        // (2) Identity stable throughout.
        assert_eq!(signal.id(), id_before, "Signal::id stable across reloads");
        // (3) The signal never held a broken/empty payload: every recorded
        //     dimension is one of the two VALID sizes.
        let history = recorded.borrow().clone();
        assert!(
            history.iter().all(|&d| d == (2, 2) || d == (4, 4)),
            "the corrupt reload must be SKIPPED — the signal must only ever \
             hold valid decoded sizes (2x2 or 4x4), never a broken (0,0) or \
             other; got history {history:?}"
        );
        assert!(
            history.contains(&(4, 4)),
            "non-vacuity: the valid 4x4 reload must have reached the subscriber; got {history:?}"
        );
    });
}

fn wait_for_dims(
    signal: &openapp_signals::ReadSignal<ImageHandle>,
    expected: (u32, u32),
    pump_returns: &mut usize,
) {
    let deadline = Instant::now() + WAIT_BUDGET;
    loop {
        *pump_returns += pump_pending_reloads();
        SignalRuntime::flush();
        if (
            signal.peek().image().width(),
            signal.peek().image().height(),
        ) == expected
        {
            return;
        }
        if Instant::now() >= deadline {
            panic!(
                "timed out after {}ms waiting for dims {expected:?}; last {:?}",
                WAIT_BUDGET.as_millis(),
                (
                    signal.peek().image().width(),
                    signal.peek().image().height()
                )
            );
        }
        thread::sleep(POLL_STEP);
    }
}
