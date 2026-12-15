//! SPEC WITNESS — Reactivity core / Gap E (W6): the get-vs-peek
//! subscription matrix on a DERIVED's output. Reading a derived via
//! `.peek()` inside an effect does NOT subscribe; via `.get()` it does.
//! The floor only pins peek on a *plain* Signal
//! (`harden_reactivity-core_effect_peek_does_not_subscribe.rs`); this
//! pins it on a derived output cell.
//!
//! # Property
//!
//! `src = Signal::new(...)`, `d = derived(|| src.get() + 1)`. Two effects:
//!   - `peek_eff` reads `d.peek()` only — no `record_read` on `d`'s output
//!     cell (`src/signal.rs:234-253` takes no graph dep), so no
//!     `d_output → peek_eff` edge.
//!   - `get_eff` reads `d.get()` — records the edge.
//! Writing `src` recomputes `d` (changing its output), which marks the
//! output signal dirty and re-fires ONLY `get_eff`; `peek_eff` stays put.
//!
//! # Band-aid immunity (AP#15)
//!
//! A single shared ordered `Rc<RefCell<Vec<&'static str>>>` records WHICH
//! effect fired (tagged "peek"/"get"). After a `src.set`+flush, the log
//! must contain "get" and NOT "peek". The control is the registration
//! pass (both ran once) so we know both effects are alive; the contrast
//! after the write proves peek-on-derived suppressed the subscription —
//! not effect death.
//!
//! # Classification: GREEN-coverage (no src change).
//!
//! Harness: singleton `on_main` worker; run with `-- --test-threads=1`.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{derived, guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

#[test]
fn peek_on_derived_does_not_subscribe_get_does() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let src = Signal::new(0_i32);
            let d = derived({
                let src = src.clone();
                move || src.get() + 1
            });

            let log: Rc<RefCell<Vec<&'static str>>> = Rc::new(RefCell::new(Vec::new()));

            let log_peek = Rc::clone(&log);
            let _peek_eff = guarded_effect({
                let d = d.clone();
                move || {
                    // PEEK-IN-SCOPE-OK: spec asserts peek() on a derived does NOT subscribe to its output (the peek-vs-get contrast under test)
                    let _ = d.peek(); // does NOT subscribe to d's output
                    log_peek.borrow_mut().push("peek");
                }
            });

            let log_get = Rc::clone(&log);
            let _get_eff = guarded_effect(move || {
                let _ = d.get(); // DOES subscribe to d's output
                log_get.borrow_mut().push("get");
            });

            SignalRuntime::flush();
            // Both ran at registration — proves both effects are alive.
            {
                let l = log.borrow();
                assert!(
                    l.contains(&"peek") && l.contains(&"get"),
                    "registration: both effects must run once, observed {:?}",
                    *l
                );
            }
            log.borrow_mut().clear();

            // ── Write src ⇒ d recomputes (0+1 → 5+1=6), output changes,
            //    only the .get() subscriber re-fires. ──
            src.set(5);
            SignalRuntime::flush();
            {
                let l = log.borrow();
                assert!(
                    l.contains(&"get"),
                    "W6: the .get()-reading effect subscribed d's output, so \
                     a src write that changes d must re-fire it; log {:?}",
                    *l
                );
                assert!(
                    !l.contains(&"peek"),
                    "W6: the .peek()-reading effect did NOT subscribe d's \
                     output cell (signal.rs:234-253 — no record_read), so a \
                     src write that changes d must NOT re-fire it; log {:?}",
                    *l
                );
                assert_eq!(
                    *l,
                    vec!["get"],
                    "W6: exactly one re-fire — the get-effect only; log {:?}",
                    *l
                );
            }
        });
    });
}
