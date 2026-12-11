//! **P3.10 SD-5 — `watched_font` reloads on disk change.**
//!
//! Pins the asset hot-reload pipeline for fonts: filesystem write →
//! notify debouncer → main-thread pump → `Signal<FontHandle>` update.
//! The observable is content-derived — [`openapp_paint::Font::family_name`]
//! — so a reload that swaps one real host typeface for a different one is
//! witnessed by the signal's family name flipping.
//!
//! Two genuinely-distinct host fonts are sourced via
//! `test_support::fixtures::host_font_bytes`; if the host exposes neither
//! a distinct pair (e.g. a minimal CI image with a single fallback face)
//! the test skips rather than asserting on identical names.
//!
//! Load-bearing assertions:
//! 1. `watched_font` seeds the decoded family name of font A.
//! 2. After rewriting the file with font B's bytes, the signal's payload
//!    reports font B's family name — proving the re-read + re-decode.
//! 3. `Signal::id()` is stable across the reload (set, not new).
//! 4. A pre-reload subscriber observes both names in order.

#![forbid(unsafe_code)]
use std::cell::RefCell;
use std::rc::Rc;
use std::thread;
use std::time::{Duration, Instant};

use openapp_async::pump_pending_reloads;
use openapp_paint::test_support::fixtures::host_font_bytes;
use openapp_paint::Font;
use openapp_signals::{guarded_effect, SignalRuntime};
use openapp_style::{watched_font, FontHandle};
use tempfile::TempDir;

use openapp_test_worker::on_main;

const WAIT_BUDGET: Duration = Duration::from_millis(600);
const POLL_STEP: Duration = Duration::from_millis(10);

#[test]
fn watched_font_reloads_family_name_on_disk_change() {
    on_main(|| {
        // Source two genuinely-distinct real host fonts. `host_font_bytes`
        // falls back to a legacy face when a family is absent, so two
        // absent families would collapse to one name — guard by comparing
        // the decoded family names and skipping if they match.
        let (bytes_a, bytes_b) = match (
            host_font_bytes("Helvetica"),
            host_font_bytes("Courier New").or_else(|| host_font_bytes("Georgia")),
        ) {
            (Some(a), Some(b)) => (a, b),
            _ => {
                eprintln!("host fonts unavailable; skipping watched_font reload witness");
                return;
            }
        };
        let name_a = Font::from_bytes(&bytes_a)
            .expect("font A decodes")
            .family_name();
        let name_b = Font::from_bytes(&bytes_b)
            .expect("font B decodes")
            .family_name();
        if name_a == name_b || name_a.is_empty() || name_b.is_empty() {
            eprintln!("host fonts not distinct ({name_a:?} vs {name_b:?}); skipping");
            return;
        }

        let temp = TempDir::new().expect("tempdir");
        let path = temp.path().join("face.ttf");

        // Initial: font A.
        std::fs::write(&path, &bytes_a).expect("init write");
        let signal = watched_font(&path).expect("watched_font seeds from valid font bytes");

        let id_before = signal.id();
        assert_eq!(
            signal.peek().font().family_name(),
            name_a,
            "initial payload must decode font A's family name"
        );

        // Subscriber records the family name on each fire.
        let recorded: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let recorded_for_effect = recorded.clone();
        let signal_for_effect = signal.clone();
        let _effect = guarded_effect(move || {
            let h = signal_for_effect.get();
            recorded_for_effect
                .borrow_mut()
                .push(h.font().family_name());
        });
        SignalRuntime::flush();
        assert!(
            !recorded.borrow().is_empty() && recorded.borrow().iter().all(|n| *n == name_a),
            "every pre-reload fire records font A; got {:?}",
            recorded.borrow()
        );

        // Reload: rewrite with font B (spaced past the debounce window).
        thread::sleep(Duration::from_millis(150));
        std::fs::write(&path, &bytes_b).expect("reload write");

        let mut pump_returns = 0usize;
        wait_for_name(&signal, &name_b, &mut pump_returns);

        assert_eq!(
            signal.peek().font().family_name(),
            name_b,
            "after the disk change the signal must carry font B's re-decoded face"
        );
        assert!(
            pump_returns >= 1,
            "the reload must drive >=1 pump Signal::set; got {pump_returns}"
        );
        assert_eq!(
            signal.id(),
            id_before,
            "Signal::id must be stable across reloads (set, not new)"
        );
        let final_recorded = recorded.borrow().clone();
        assert_eq!(
            final_recorded.last().cloned(),
            Some(name_b.clone()),
            "subscriber must observe the reload to font B; got {final_recorded:?}"
        );
        assert!(
            final_recorded.contains(&name_a),
            "subscriber must also have seen font A pre-reload; got {final_recorded:?}"
        );
    });
}

fn wait_for_name(
    signal: &openapp_signals::ReadSignal<FontHandle>,
    expected: &str,
    pump_returns: &mut usize,
) {
    let deadline = Instant::now() + WAIT_BUDGET;
    loop {
        *pump_returns += pump_pending_reloads();
        SignalRuntime::flush();
        let got = signal.peek().font().family_name();
        if got == expected {
            return;
        }
        if Instant::now() >= deadline {
            panic!(
                "timed out after {}ms waiting for font family to flip to {expected:?}; last {got:?}",
                WAIT_BUDGET.as_millis()
            );
        }
        thread::sleep(POLL_STEP);
    }
}
