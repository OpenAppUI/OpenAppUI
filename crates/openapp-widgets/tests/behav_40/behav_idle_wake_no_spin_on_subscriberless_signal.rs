//! **Bug #2 — idle `ControlFlow::Poll` busy-spin (≈90% CPU at idle in every
//! app), root-caused + proven.**
//!
//! ## Symptom
//! A stock app (even `examples/counter`: one button + one reactive label)
//! pegs a CPU core while completely idle. Live `wake::next` traces show
//! ~90k `reason=signal` wakes/sec with essentially no frames painted.
//!
//! ## Root cause (proven by these tests)
//! `SignalRuntime::has_pending()` is stuck `true` on its `!dirty_signals
//! .is_empty()` term — a single signal is orphaned in `dirty_signals` and
//! never drained:
//!
//! 1. A **subscriberless** signal is `set` (0 widget subscribers, 0
//!    computation subscribers). The canonical live trigger is the per-window
//!    IME facade: `Runtime::publish_ime_state` writes it on every focus
//!    transition — INCLUDING an idempotent `Idle → Idle` write on `FocusLost`
//!    (`runtime.rs` — "safe to call on every FocusLost") — and an app that
//!    never reads `WindowHandle::ime_state` leaves that facade with no
//!    subscribers.
//! 2. `Graph::enqueue_write` pushes the signal into `dirty_signals`
//!    UNCONDITIONALLY — no value-change dedup, no subscriber check.
//! 3. `has_pending()` counts `dirty_signals` → `WidgetApp::about_to_wait`
//!    returns `NextWake::Soon` → the platform sets `ControlFlow::Poll`.
//! 4. BUT `flush()` (which drains `dirty_signals`) only runs inside a PAINT,
//!    and a paint only happens when `window_needs_redraw` — which a
//!    subscriberless dirty signal does NOT make true (no widget owes a
//!    frame). So: wake → no paint → no flush → dirty signal persists →
//!    `has_pending()` still true → wake … forever.
//!
//! The defect is the INCONSISTENCY between the two gates: `has_pending()`
//! (the wake gate) is a strict superset of `window_needs_redraw` (the paint
//! gate), and the gap — reactive state that needs FLUSHING but not PAINTING —
//! wakes the loop without ever being cleared.
//!
//! ## Witness shape
//! These assert the CORRECT behavior — a settled, idle app parks at
//! `NextWake::Idle`. They were RED on the pre-fix tree (the loop spun on
//! `Soon`) and are greened by the fix: `WidgetApp::about_to_wait`'s idle arm
//! calls `SignalRuntime::drain_orphan_signals()`, which removes ONLY
//! zero-subscriber dirty signals (no computations run, no side effects), so a
//! subscriberless orphan drains to `Idle` while any widget-/reactive-subscribed
//! dirty signal is LEFT in the queue and still wakes `Soon` (pinned in
//! `behav_orphan_drain_preserves_real_repaints.rs`). HeadlessHarness::advance()
//! force-paints every call, so it CANNOT observe this — the witnesses drive
//! `App::about_to_wait()` directly, exactly as the winit loop does at idle when
//! nothing owes a redraw.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use openapp_widgets_testkit as common;

use std::time::Duration;

use openapp_geo::Size;
use openapp_platform::app::{App, NextWake};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::ime::ImeState;
use openapp_platform::ime_registry;
use openapp_platform::WindowId;
use openapp_signals::{derived, Signal, SignalRuntime};
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{button, column, text};

use common::on_main;

const WIN: Size = Size {
    width: 400.0,
    height: 300.0,
};

// Full frames (flush + layout + paint) to settle the tree to quiescent.
// w6-06b5: these witnesses count clock steps explicitly; they do not claim quiescence.

fn is_soon(w: &NextWake) -> bool {
    matches!(w, NextWake::Soon)
}

/// Drive the LIVE idle loop: call `about_to_wait()` `n` times with NO paint in
/// between (as the winit loop does when nothing owes a redraw). Returns how
/// many of those wakes were `Soon` (i.e. would put the loop in `Poll` and burn
/// CPU without producing a frame).
fn idle_soon_count(h: &mut HeadlessHarness<WidgetApp>, n: usize) -> usize {
    (0..n)
        .filter(|_| is_soon(&h.app_mut().about_to_wait()))
        .count()
}

fn counter_tree() -> Box<dyn Widget> {
    let count = Signal::new(0_i32);
    let value = count.clone();
    let label = text(derived(move || format!("Count: {}", value.get())));
    let btn = button("Increment");
    let _sub_btn_clicked = btn.clicked().subscribe(move |_| count.update(|c| *c += 1));
    Box::new(column().child(label).child(btn))
}

// ─────────────────────────────────────────────────────────────────────
// Proof 1 — the signals-level trigger.
// ─────────────────────────────────────────────────────────────────────

/// A `Signal::set` on a signal NOTHING subscribes enqueues it into
/// `dirty_signals` — so `has_pending()` flips true — even though there is no
/// reactive work to do (0 subscribers of either kind). That is the dirty-
/// signal that later strands the idle loop.
#[test]
fn subscriberless_set_makes_has_pending_true_with_zero_subscribers() {
    on_main(|| {
        SignalRuntime::flush(); // start from quiescent
        assert!(!SignalRuntime::has_pending(), "precondition: quiescent");

        let orphan = Signal::new(0_i32);
        // No `.get()` anywhere → zero subscribers.
        orphan.set(1);

        assert!(
            SignalRuntime::has_pending(),
            "a subscriberless set leaves has_pending() true"
        );
        let detail = SignalRuntime::dirty_signals_detail_for_test();
        assert_eq!(detail.len(), 1, "exactly one dirty signal");
        let (_key, wsub, csub) = detail[0];
        assert_eq!(
            (wsub, csub),
            (0, 0),
            "the stuck dirty signal has ZERO subscribers of either kind — \
             reactive dead weight that still blocks quiescence"
        );

        SignalRuntime::flush(); // an explicit flush is the ONLY thing that clears it
        assert!(
            !SignalRuntime::has_pending(),
            "flush() drains the orphan; nothing else does at idle"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────
// Proof 2 — the loop-level spin, faithful live trigger (IME facade).
// ─────────────────────────────────────────────────────────────────────

/// The EXACT live path: after settling, `Runtime::publish_ime_state` writes
/// the subscriberless per-window IME facade to its current value (`Idle →
/// Idle`). The idle loop then spins on `Soon` forever with `dirty_signals=1`,
/// because no paint fires to flush it.
#[test]
fn ime_idle_write_does_not_spin_the_idle_loop() {
    on_main(|| {
        let mut h = {
            let __w606_mount_app = WidgetApp::new(|| WidgetApp::root(counter_tree()));
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let h: &mut HeadlessHarness<WidgetApp> = &mut h;
            let n: u64 = 5;
            for _ in 0..n {
                let _ = h.advance(Duration::from_millis(16));
            }
        };

        // Precondition: a settled tree parks at Idle.
        assert!(
            matches!(h.app_mut().about_to_wait(), NextWake::Idle),
            "precondition: settled tree parks at Idle"
        );

        // The live trigger (subscriberless Idle → Idle facade write).
        ime_registry::write_state(WindowId::MAIN, ImeState::Idle);

        // Confirm it is the orphaned-signal shape (0 subscribers).
        let detail = SignalRuntime::dirty_signals_detail_for_test();
        assert_eq!(
            detail.len(),
            1,
            "the IME facade write left one dirty signal"
        );
        assert_eq!(
            (detail[0].1, detail[0].2),
            (0, 0),
            "the IME facade has zero subscribers (app never reads ime_state)"
        );

        let soon = idle_soon_count(&mut h, 6);
        assert_eq!(
            soon, 0,
            "IDLE BUSY-SPIN: after a subscriberless IME Idle→Idle write, \
             about_to_wait returned Soon {soon}/6 with no paint to flush it \
             (= ControlFlow::Poll, ~90% idle CPU)"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────
// Proof 3 — the loop-level spin, IME-independent (the class).
// ─────────────────────────────────────────────────────────────────────

/// ANY subscriberless `Signal::set` — not just IME — strands the idle loop.
/// Proves the root is the flush/paint gate inconsistency, not an IME quirk.
#[test]
fn subscriberless_signal_set_does_not_spin_the_idle_loop() {
    on_main(|| {
        let mut h = {
            let __w606_mount_app = WidgetApp::new(|| WidgetApp::root(counter_tree()));
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let h: &mut HeadlessHarness<WidgetApp> = &mut h;
            let n: u64 = 5;
            for _ in 0..n {
                let _ = h.advance(Duration::from_millis(16));
            }
        };
        assert!(matches!(h.app_mut().about_to_wait(), NextWake::Idle));

        let orphan = Signal::new(0_i32);
        orphan.set(1); // nothing in the tree reads it

        let soon = idle_soon_count(&mut h, 6);
        assert_eq!(
            soon, 0,
            "IDLE BUSY-SPIN: a subscriberless Signal::set wakes about_to_wait \
             forever (Soon {soon}/6) with no paint to flush it"
        );
    });
}

/// Control: with NO orphan write, the settled idle app stays parked. Guards
/// against the witnesses passing vacuously (e.g. if about_to_wait always
/// returned Idle regardless).
#[test]
fn settled_idle_app_parks_without_an_orphan_write() {
    on_main(|| {
        let mut h = {
            let __w606_mount_app = WidgetApp::new(|| WidgetApp::root(counter_tree()));
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let h: &mut HeadlessHarness<WidgetApp> = &mut h;
            let n: u64 = 5;
            for _ in 0..n {
                let _ = h.advance(Duration::from_millis(16));
            }
        };
        let soon = idle_soon_count(&mut h, 6);
        assert_eq!(
            soon, 0,
            "a settled idle app with no orphan write must park at Idle (control)"
        );
    });
}
