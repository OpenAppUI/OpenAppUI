//! §3.2 CONFORMANCE — `MaybeSignal<T>`.
//!
//! ARCHITECTURE.md §3.2 (`docs/ARCHITECTURE.md:411–431`) is the NORMATIVE
//! SPEC:
//!
//! ```text
//! pub enum MaybeSignal<T: 'static> { Static(T), Signal(Signal<T>) }
//! impl<T: Clone + 'static> MaybeSignal<T> { pub fn get(&self) -> T; }
//! impl<T: 'static> From<T> for MaybeSignal<T> { ... Self::Static(v) }
//! impl<T: 'static> From<Signal<T>> for MaybeSignal<T> { ... Self::Signal(s) }
//! // Plus From<&str> for MaybeSignal<String>, etc.
//! ```
//!
//! GREEN conformance tests — `crates/openapp-widget/src/maybe_signal.rs`
//! provides the enum, `get`, and all three `From` impls. Each test drives
//! the spec'd surface + asserts the documented behavior:
//! - `Static(v).get()` clones the held value;
//! - `Signal(s).get()` reads the current signal value (and sees later
//!   writes);
//! - `From<T>` / `From<Signal<T>>` / `From<&str>` build the right variant.
//!
//! Signal touches are routed through the singleton worker thread per the
//! signals single-threaded contract (shared `harness`).

use openapp_signals::{Signal, SignalScope};
use openapp_widget::MaybeSignal;

// Inlined single-threaded test harness. The `mod harness` shared file the
// §3 audit batch referenced was never committed (broken on origin/main too);
// this matches the inline `on_main` worker-thread helper ~30 sibling tests use
// to honor the signals single-threaded-runtime contract.

use openapp_test_worker::on_main;

/// §3.2:419–421 — `MaybeSignal::value(v).get()` returns a clone of the
/// held value; `From<T>` builds the `Static` variant.
#[test]
fn maybe_signal_static_get_clones_value() {
    on_main(|| {
        let direct: MaybeSignal<i32> = MaybeSignal::value(7);
        assert_eq!(direct.get(), 7, "ARCH §3.2:421 — Static(7).get() == 7");

        // From<T> ergonomics.
        let via_from: MaybeSignal<String> = "hello".to_string().into();
        assert_eq!(
            via_from.get(),
            "hello".to_string(),
            "ARCH §3.2:424 — From<T> builds the Static variant"
        );
    });
}

/// §3.2:421/428 — `MaybeSignal::signal(s).get()` reads the current signal
/// value and reflects later writes; `From<Signal<T>>` builds the `Signal`
/// variant.
#[test]
fn maybe_signal_signal_get_reads_live_value() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let s: Signal<i32> = Signal::new(11);

            let direct: MaybeSignal<i32> = MaybeSignal::signal(s.read_only());
            assert_eq!(direct.get(), 11, "ARCH §3.2:421 — Signal variant reads 11");

            // From<Signal<T>> ergonomics.
            let via_from: MaybeSignal<i32> = s.clone().into();
            assert_eq!(via_from.get(), 11);

            // A later write is reflected by both views.
            s.set(42);
            assert_eq!(
                direct.get(),
                42,
                "ARCH §3.2:421 — Signal variant tracks writes"
            );
            assert_eq!(via_from.get(), 42);
        });
    });
}

/// §3.2:431 — `From<&str> for MaybeSignal<String>` (the documented
/// "Plus From<&str>" convenience impl).
#[test]
fn maybe_signal_from_str_builds_static_string() {
    on_main(|| {
        let m: MaybeSignal<String> = "literal".into();
        assert_eq!(
            m.get(),
            "literal".to_string(),
            "ARCH §3.2:431 — From<&str> for MaybeSignal<String> yields the static string"
        );
    });
}
