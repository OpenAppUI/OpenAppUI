//! **Adversarial conformance — Card Z (Container on_key facet).**
//!
//! The census Card Z witness idiom includes: *"Container on_key handler writes
//! a signal + panics-as-unhandled contract under reentrancy."* `Container` lives
//! in `openapp-widgets` (the `openapp-widget` crate cannot dev-depend on it —
//! that would be a dependency cycle), so this facet of Card Z is authored here,
//! alongside its owning widget. The remaining Card Z facets (EffectHandle,
//! Animated env-swap / rapid-retarget, popup_when coalescing) live in
//! `crates/openapp-widget/tests/misc_6/apiadv_z_infra_topups.rs`.
//!
//! Two adversarial observables, driven through the REAL `Runtime::dispatch_event`
//! with real focus (never a bare `Widget::handle()` call):
//!
//!   * **Z5 [C1] reentrant self-write is DEFERRED, coherent, single-fire.** The
//!     `on_key` handler writes a `Signal<i32>` from *inside its own dispatch* —
//!     and that signal is genuinely SUBSCRIBED (a live `effect` mirrors what a
//!     container's own reactive `background`/`derived` would do). Per ARCH
//!     §4.2/§4.3 a `Signal::set` "queues invalidation for the next flush;
//!     subscribers run on the next flush, **not synchronously**", so the write
//!     must NOT re-enter dispatch. Observables (band-aid-immune):
//!       - the subscriber's run count is UNCHANGED immediately after
//!         `dispatch_event` returns (the write was only queued — no re-entrant
//!         subscriber fire mid-dispatch), and advances by exactly ONE after the
//!         post-dispatch flush;
//!       - N rapid keystrokes produce exactly N signal increments and N
//!         subscriber re-runs — no re-entrant double-fire, no lost update;
//!       - dispatch returns `Handled` (the handler returned `true`).
//!
//!   * **Z6 [C1] panics-as-unhandled even after a partial reentrant write.** An
//!     `key_pressed()` subscriber that writes the signal and THEN panics: the
//!     subscriber runs at the flush (owner ruling #1), so the panic surfaces
//!     out of `SignalRuntime::flush` (ARCH §14.2; in production the widget
//!     runtime's `flush_for_guarded` boundary catches it and emits
//!     `signal::effect_panic`), and dispatch itself decided
//!     Handled/Ignored from the `KeyClaim` policy data — never from user
//!     code, so nothing unwinds the dispatch stack. The write queued BEFORE the panic
//!     still lands on the next flush (a deferred write is not rolled back by a
//!     later panic in the same handler), and the runtime survives that flush.
//!
//! All observables read the real `Runtime` / `Signal::peek()` — never
//! no-crash alone.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_platform::{Key, Modifiers, WindowId};
use openapp_signals::{guarded_effect, Signal, SignalRuntime};
use openapp_widget::{EventResult, Runtime, Widget, WidgetHandle};
use openapp_widgets::{container, KeyClaim};

// ─── scaffolding ───────────────────────────────────────────────────────────

fn runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed.max(1)).unwrap()))
}

fn focus(rt: &mut Runtime, id: openapp_geo::WidgetId) {
    rt.focus_mut()
        .focus(WidgetHandle::<dyn Widget>::from_id(id));
}

// ═══════════════════════════════════════════════════════════════════════════
// Z5 [C1] — reentrant self-write is deferred, coherent, single-fire.
// ═══════════════════════════════════════════════════════════════════════════

/// Z5a — a single keystroke: the `on_key` self-write is DEFERRED (no
/// re-entrant subscriber fire during dispatch) and lands exactly once on the
/// post-dispatch flush; dispatch returns Handled.
#[test]
fn z5a_on_key_self_write_is_deferred_not_reentrant() {
    on_main(|| {
        let counter = Signal::new(0_i32);

        // A live subscriber that stands in for the container's OWN reactive
        // state (background/derived reading the signal it writes).
        let runs = Rc::new(Cell::new(0_u32));
        let runs_c = Rc::clone(&runs);
        let counter_for_effect = counter.clone();
        let _sub = guarded_effect(move || {
            let _ = counter_for_effect.get();
            runs_c.set(runs_c.get() + 1);
        });
        SignalRuntime::flush();
        let runs_baseline = runs.get(); // 1 (registration run)

        let mut rt = runtime(0x5A01);
        let counter_for_key = counter.clone();
        let (cid, _h) = rt.insert_dyn_scoped(Box::new({
            // Owner ruling #1: the key is CLAIMED as data; the write happens
            // in the `key_pressed` subscriber — i.e. inside the flush's
            // effect phase, never inside dispatch.
            let c = container().keys(KeyClaim::All);
            c.key_pressed()
                .listen(move |_ev| counter_for_key.set(counter_for_key.peek() + 1));
            c
        }));
        rt.set_root(cid);
        focus(&mut rt, cid);

        let res = rt.dispatch_event(&{
            let __w606_input_0 = "j";
            let c: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.to_string()),
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        assert_eq!(res, EventResult::Handled, "the handler consumed the key");

        // IMMEDIATELY after dispatch — the write was only QUEUED: no re-entrant
        // subscriber fire happened during dispatch.
        assert_eq!(
            runs.get(),
            runs_baseline,
            "the reentrant self-write must be DEFERRED — no subscriber runs \
             synchronously inside dispatch (ARCH §4.2)"
        );

        // The post-dispatch flush realizes it — exactly once.
        SignalRuntime::flush();
        assert_eq!(
            counter.peek(),
            1,
            "the deferred self-write landed exactly once on the flush"
        );
        assert_eq!(
            runs.get(),
            runs_baseline + 1,
            "the subscriber re-ran exactly ONCE for the single write — no \
             re-entrant double-fire"
        );

        // Keep the subscriber alive to here (dropping disposes it).
        drop(_sub);
    });
}

/// Z5b — N rapid keystrokes each running the reentrant self-write produce
/// exactly N increments and N subscriber re-runs: no lost updates, no
/// re-entrant double-fire under repeated dispatch.
#[test]
fn z5b_rapid_keystrokes_self_write_no_lost_updates_no_double_fire() {
    on_main(|| {
        let counter = Signal::new(0_i32);
        let runs = Rc::new(Cell::new(0_u32));
        let runs_c = Rc::clone(&runs);
        let counter_for_effect = counter.clone();
        let _sub = guarded_effect(move || {
            let _ = counter_for_effect.get();
            runs_c.set(runs_c.get() + 1);
        });
        SignalRuntime::flush();
        let runs_baseline = runs.get();

        let mut rt = runtime(0x5A02);
        let counter_for_key = counter.clone();
        let (cid, _h) = rt.insert_dyn_scoped(Box::new({
            let c = container().keys(KeyClaim::All);
            c.key_pressed()
                .listen(move |_ev| counter_for_key.set(counter_for_key.peek() + 1));
            c
        }));
        rt.set_root(cid);
        focus(&mut rt, cid);

        const N: i32 = 7;
        for _ in 0..N {
            let res = rt.dispatch_event(&{
                let __w606_input_0 = "j";
                let c: &str = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character(c.to_string()),
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            assert_eq!(res, EventResult::Handled);
            SignalRuntime::flush();
        }

        assert_eq!(
            counter.peek(),
            N,
            "exactly N reentrant self-writes landed — no lost updates across \
             {N} rapid keystrokes"
        );
        assert_eq!(
            runs.get(),
            runs_baseline + N as u32,
            "the subscriber re-ran exactly N times (once per real write) — no \
             re-entrant double-fire"
        );
        drop(_sub);
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// Z6 [C1] — panics-as-unhandled even after a partial reentrant write.
// ═══════════════════════════════════════════════════════════════════════════

/// Z6 — an on_key handler that writes the signal then PANICS: the key is
/// treated as not-handled (Ignored), the dispatch stack does not unwind, the
/// queued pre-panic write still lands on the next flush, and the runtime
/// survives that flush.
#[test]
fn z6_on_key_panic_after_write_is_unhandled_write_still_lands() {
    on_main(|| {
        let counter = Signal::new(0_i32);
        let runs = Rc::new(Cell::new(0_u32));
        let runs_c = Rc::clone(&runs);
        let counter_for_effect = counter.clone();
        let _sub = guarded_effect(move || {
            let _ = counter_for_effect.get();
            runs_c.set(runs_c.get() + 1);
        });
        SignalRuntime::flush();
        let runs_baseline = runs.get();

        let mut rt = runtime(0x5A03);
        let counter_for_key = counter.clone();
        let (cid, _h) = rt.insert_dyn_scoped(Box::new({
            // Owner ruling #1: no user code in dispatch — the container
            // observes only (unclaimed ⇒ Ignored); the subscriber writes
            // the signal, THEN panics, at the delivering flush.
            let c = container().keys(KeyClaim::Observe);
            c.key_pressed().listen(move |_ev| {
                counter_for_key.set(counter_for_key.peek() + 1);
                panic!("boom after a reentrant key_pressed write");
            });
            c
        }));
        rt.set_root(cid);
        focus(&mut rt, cid);

        // Dispatch runs no user code: it returns Ignored from the claim.
        let res = rt.dispatch_event(&{
            let __w606_input_0 = "j";
            let c: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(c.to_string()),
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        assert_eq!(
            res,
            EventResult::Ignored,
            "a panicking on_key is treated as not-handled (key NOT consumed) and \
             must not unwind the dispatch stack"
        );

        // The subscriber panic surfaces at the delivering flush (effect panic
        // policy, ARCH §14.2); the pre-panic write still lands, and the NEXT
        // flush is clean.
        let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(SignalRuntime::flush));
        assert!(
            unwound.is_err(),
            "the panicking subscriber surfaces at the flush"
        );
        SignalRuntime::flush();
        assert_eq!(
            counter.peek(),
            1,
            "the write queued BEFORE the panic still lands on the next flush (a \
             deferred write is not rolled back by a later panic in the handler)"
        );
        assert_eq!(
            runs.get(),
            runs_baseline + 1,
            "the subscriber re-ran once for the surviving write; the runtime \
             survived the flush after the caught panic"
        );
        drop(_sub);
    });
}
