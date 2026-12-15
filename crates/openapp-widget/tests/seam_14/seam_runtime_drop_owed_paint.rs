use openapp_platform::WindowId;
use openapp_signals::SignalRuntime;
use openapp_widget::Runtime;
use std::num::NonZeroU64;
#[test]
fn runtime_retirement_clears_its_owed_paint_and_preserves_surviving_windows() {
    openapp_test_worker::on_main(|| {
        let dead_id = WindowId::from_raw(NonZeroU64::new(0x661).unwrap());
        let live_id = WindowId::from_raw(NonZeroU64::new(0x662).unwrap());
        let dead = Runtime::new(dead_id);
        let live = Runtime::new(live_id);
        SignalRuntime::mark_pending_paint_for(dead_id.raw().get());
        SignalRuntime::mark_pending_paint_for(live_id.raw().get());
        assert!(SignalRuntime::owner_has_pending_paint(dead_id.raw().get()));
        drop(dead);
        assert!(
            !SignalRuntime::owner_has_pending_paint(dead_id.raw().get()),
            "a destroyed runtime cannot service its last requested frame"
        );
        assert!(
            SignalRuntime::owner_has_pending_paint(live_id.raw().get()),
            "a surviving window still owes its frame"
        );
        drop(live);
        assert!(!SignalRuntime::owner_has_pending_paint(live_id.raw().get()));
    });
}
