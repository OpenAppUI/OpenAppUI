//! Card `w5-187` — a window's `Runtime` dropped while the window still owes a
//! paint takes that debt with it.
//!
//! `Runtime::drop` scrubbed the window owner's subscription rows
//! (`SignalRuntime::forget_owner`) but left its entry in the thread's
//! pending-paint attribution; only `WidgetApp::on_window_close` scrubbed that.
//! A runtime dropped any other way (a test fixture, an app torn down without a
//! close) left the entry behind. Its residual kept `has_pending()` up for up to
//! `PENDING_PAINT_OWNER_STRIKE_CAP` foreign flushes, and `about_to_wait`'s
//! effect-only fallback paid it off as a frame for the lowest LIVE window on
//! every wake — three `behav_16` grid tests ran out of their idle budget.
//!
//! Arm 2 pins the other side: the scrub is the dropped window's alone — a
//! live window's owed paint and the global gate over it survive.

use std::num::NonZeroU64;

use openapp_platform::WindowId;
use openapp_signals::SignalRuntime;
use openapp_test_worker::on_main;
use openapp_widget::Runtime;

const DOOMED: u64 = 0x5187_0001;
const LIVE: u64 = 0x5187_0002;

fn window(raw: u64) -> WindowId {
    WindowId::from_raw(NonZeroU64::new(raw).unwrap())
}

#[test]
fn a_dropped_runtime_leaves_no_owed_paint_behind() {
    on_main(|| {
        // Start from a drained attribution set (the worker thread is shared).
        SignalRuntime::flush();
        let runtime = Runtime::new(window(DOOMED));
        SignalRuntime::mark_pending_paint_for(DOOMED);
        assert!(
            SignalRuntime::owner_has_pending_paint(DOOMED),
            "precondition: the doomed window owes a paint"
        );
        drop(runtime);
        assert!(
            !SignalRuntime::owner_has_pending_paint(DOOMED),
            "a dropped runtime's window must not keep owing a paint"
        );
        assert!(
            !SignalRuntime::has_pending_paint(),
            "with no window left owing a paint the global gate must fall with it \
             (else has_pending() schedules Soon for a debt nobody can pay)"
        );
    });
}

#[test]
fn a_dropped_runtime_leaves_a_live_windows_owed_paint_alone() {
    on_main(|| {
        SignalRuntime::flush();
        let live = Runtime::new(window(LIVE));
        let doomed = Runtime::new(window(DOOMED));
        SignalRuntime::mark_pending_paint_for(LIVE);
        SignalRuntime::mark_pending_paint_for(DOOMED);
        drop(doomed);
        assert!(
            !SignalRuntime::owner_has_pending_paint(DOOMED),
            "the dropped window's debt goes"
        );
        assert!(
            SignalRuntime::owner_has_pending_paint(LIVE),
            "the live window still owes its paint"
        );
        assert!(
            SignalRuntime::has_pending_paint(),
            "the global gate stays up over the live window's debt"
        );
        drop(live);
    });
}
