//! **P3.10 SD-5 — `watched_image` reloads on disk change.**
//!
//! Pins the full asset hot-reload pipeline for images: filesystem write
//! → notify debouncer → main-thread pump → `Signal<ImageHandle>` update.
//! The observable is content-derived — [`openapp_paint::Image::width`] /
//! `height` — so a reload that swaps a 2×2 image for a 5×3 one is
//! witnessed by the signal's dimensions flipping, not by a mere fire
//! count.
//!
//! Load-bearing assertions:
//! 1. The initial `watched_image` seeds the decoded 2×2 image.
//! 2. After rewriting the file with a 5×3 image, the signal's payload
//!    decodes to 5×3 — proving the watcher re-read + re-decoded on the
//!    disk change (RED at HEAD before `watched_image` was wired: the old
//!    body `unimplemented!()`-panicked, so no signal ever existed).
//! 3. The `Signal::id()` is STABLE across the reload (`Signal::set`, not
//!    `Signal::new` — PLAN §8.4 #13 identity preservation).
//! 4. A subscriber attached pre-reload observes the reload (the recorded
//!    dimension tail ends at 5×3).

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

// ── Singleton main-thread worker (mirror of the sibling
//    seam_hot_reload_* tests: the openapp-signals runtime is
//    thread-affine, so the whole test body runs on ONE worker thread
//    that owns the runtime + the thread-local pump registry).

use openapp_test_worker::on_main;

const WAIT_BUDGET: Duration = Duration::from_millis(600);
const POLL_STEP: Duration = Duration::from_millis(10);

#[test]
fn watched_image_reloads_dimensions_on_disk_change() {
    on_main(|| {
        let temp = TempDir::new().expect("tempdir");
        let path = temp.path().join("asset.png");

        // Initial: a 2×2 solid-red PNG.
        std::fs::write(&path, sample_png_bytes(2, 2, [255, 0, 0, 255])).expect("init write");
        let signal = watched_image(&path).expect("watched_image seeds from a valid PNG");

        let id_before = signal.id();
        assert_eq!(
            (
                signal.peek().image().width(),
                signal.peek().image().height()
            ),
            (2, 2),
            "initial payload must decode the seeded 2x2 image"
        );

        // Subscriber records (w, h) on each fire.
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
        assert!(
            recorded.borrow().iter().all(|&d| d == (2, 2)) && !recorded.borrow().is_empty(),
            "every pre-reload fire records the initial 2x2; got {:?}",
            recorded.borrow()
        );

        // Reload: rewrite the SAME path with a 5×3 blue PNG (spaced past
        // the 100ms debounce window so it is a distinct logical edit).
        thread::sleep(Duration::from_millis(150));
        std::fs::write(&path, sample_png_bytes(5, 3, [0, 0, 255, 255])).expect("reload write");

        let mut pump_returns = 0usize;
        wait_for_dims(&signal, (5, 3), &mut pump_returns);

        // (2) The payload decoded the NEW dimensions.
        assert_eq!(
            (
                signal.peek().image().width(),
                signal.peek().image().height()
            ),
            (5, 3),
            "after the disk change the signal must carry the re-decoded 5x3 image"
        );
        // (0) The reload drove at least one Signal::set through the pump.
        assert!(
            pump_returns >= 1,
            "the reload must drive >=1 pump Signal::set; got {pump_returns}"
        );
        // (3) Signal identity preserved across the reload.
        assert_eq!(
            signal.id(),
            id_before,
            "Signal::id must be stable across reloads (set, not new)"
        );
        // (4) The pre-reload subscriber observed the reload (tail == 5x3).
        let final_recorded = recorded.borrow().clone();
        assert_eq!(
            final_recorded.last().copied(),
            Some((5, 3)),
            "subscriber must observe the reload; recorded {final_recorded:?}"
        );
        assert!(
            final_recorded.contains(&(5, 3)) && final_recorded.contains(&(2, 2)),
            "subscriber must have seen BOTH the initial 2x2 and the reloaded 5x3; got {final_recorded:?}"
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
        let got = (
            signal.peek().image().width(),
            signal.peek().image().height(),
        );
        if got == expected {
            return;
        }
        if Instant::now() >= deadline {
            panic!(
                "timed out after {}ms waiting for image dims to flip to {expected:?}; last {got:?}",
                WAIT_BUDGET.as_millis()
            );
        }
        thread::sleep(POLL_STEP);
    }
}
