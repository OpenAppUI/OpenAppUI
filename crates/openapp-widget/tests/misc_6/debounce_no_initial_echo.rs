//! `debounce(input, d)` writes its output only when the input changes: the
//! registration run must not arm a one-shot that re-writes the seed value
//! after `d` (a spurious change notification on every debounce).

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::time::{Duration, Instant};

use openapp_platform::WindowId;
use openapp_signals::{guarded_effect, Signal, SignalRuntime};
use openapp_test_worker::on_main;
use openapp_widget::{debounce, Runtime};

const DELAY: Duration = Duration::from_millis(200);

#[test]
fn an_unchanged_input_never_rewrites_the_debounced_output() {
    on_main(|| {
        let runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
        let start = Instant::now();
        let runs = Rc::new(Cell::new(0u32));
        let (src, _recorder) = runtime.scope_run(|| {
            let src = Signal::new(0i32);
            let out = debounce(src.clone(), DELAY);
            let runs = Rc::clone(&runs);
            let recorder = guarded_effect(move || {
                let _ = out.get();
                runs.set(runs.get() + 1);
            });
            (src, recorder)
        });
        SignalRuntime::flush();
        assert_eq!(runs.get(), 1, "the subscriber runs once at registration");

        let _ = runtime.advance_intervals_at(start + Duration::from_secs(1));
        SignalRuntime::flush();
        assert_eq!(
            runs.get(),
            1,
            "no input changed, yet the debounced output was written again after the delay"
        );

        // Non-vacuity: a real change still produces exactly one trailing write.
        src.set(5);
        SignalRuntime::flush();
        let _ = runtime.advance_intervals_at(start + Duration::from_secs(3));
        SignalRuntime::flush();
        assert_eq!(runs.get(), 2, "one input change, one trailing output write");
    });
}
