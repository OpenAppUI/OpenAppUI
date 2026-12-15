//! phase7.4 C7 — the app-facing [`openapp_net::fetch`] future is `!Send`.
//!
//! ARCHITECTURE.md §15.3 + the crate rustdoc + CRATES.md Crate 23 all state the
//! guardrail: `fetch` resumes on the MAIN thread, where the caller's non-`Send`
//! reactive state (`Signal`s) lives, so its future must NEVER be `Send`-moved to
//! another thread by an executor. This witness makes that a compiler-enforced
//! fact rather than prose: it probes the CONCRETE `fetch(...)` future's `Send`
//! auto-trait via autoref specialization and asserts it is `!Send`.
//!
//! RED-for-the-right-reason (pre-C7 fetch): the future is `Arc<Mutex<…>>`-backed
//! (`openapp_async::unblock`) over `Send` captured state (`Request`, `u64`,
//! `Instant`), so it is `Send` — the guardrail is prose-only. This witness fails.
//!
//! AP#18 revert-replay: delete the `PhantomData<Rc<()>>` marker held across the
//! await in `fetch` → the future is `Send` again → `is_send!` returns `true` →
//! the `assert!(!…)` fails. Attacks the exact production mechanism (the held
//! non-`Send` marker), not a proxy.

#![forbid(unsafe_code)]

use openapp_net::{fetch, Request};

/// `true` iff the *value's* type is `Send`, evaluated at runtime by autoref
/// specialization: `&Wrap<T>` resolves the zero-autoref `ViaSend` method (which
/// requires `T: Send`) when it applies, else falls to the one-autoref `ViaAny`
/// method. The `impl Future` returned by `fetch` is unnameable, so the probe
/// works on the value.
macro_rules! is_send {
    ($val:expr) => {{
        struct Wrap<T>(#[allow(dead_code)] T);
        // The two traits are reached only through autoref method resolution
        // (never by name), which the dead-code lint cannot see — allow it.
        #[allow(dead_code)]
        trait ViaSend {
            fn __is_send(&self) -> bool;
        }
        impl<T: Send> ViaSend for Wrap<T> {
            fn __is_send(&self) -> bool {
                true
            }
        }
        #[allow(dead_code)]
        trait ViaAny {
            fn __is_send(&self) -> bool;
        }
        impl<T> ViaAny for &Wrap<T> {
            fn __is_send(&self) -> bool {
                false
            }
        }
        (&Wrap($val)).__is_send()
    }};
}

#[test]
fn fetch_future_is_not_send() {
    // Constructing the future does NOT poll it (an `async fn` body runs on first
    // poll), so no offload is dispatched and no spawner is required — we only
    // need the future's TYPE. It is dropped un-polled.
    let fut = fetch(Request::get("file:///nonexistent-hermetic-probe"));
    assert!(
        !is_send!(fut),
        "openapp_net::fetch's future MUST be !Send (§15.3: it resumes on the main \
         thread where the caller's non-Send reactive state lives)"
    );
}

/// Sanity anchor: the probe itself is correct — a plainly-`Send` future is
/// reported `Send`, so a green `fetch_future_is_not_send` cannot be a false
/// green from a probe that always returns `false`.
#[test]
fn is_send_probe_reports_send_for_a_send_future() {
    let send_fut = async { 42_u8 };
    assert!(
        is_send!(send_fut),
        "the autoref Send probe must report a plainly-Send future as Send"
    );
}
