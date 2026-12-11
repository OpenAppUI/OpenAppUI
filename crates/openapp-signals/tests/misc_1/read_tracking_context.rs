use openapp_geo::WidgetId;
use openapp_signals::{derived, FieldTag, ReadObserver, SignalRuntime, SignalScope};

#[test]
fn read_context_covers_computations_observers_and_widgets() {
    assert!(!SignalRuntime::is_read_tracking());
    let tracked = derived(SignalRuntime::is_read_tracking);
    assert!(tracked.get());
    assert!(!SignalRuntime::is_read_tracking());
    let observer = ReadObserver::new();
    observer.track(|| assert!(SignalRuntime::is_read_tracking()));
    assert!(!SignalRuntime::is_read_tracking());
    let _widget = SignalRuntime::push_widget_tracking(
        WidgetId::from_raw(std::num::NonZeroU64::new(123).unwrap()),
        FieldTag::PaintOnly,
    );
    assert!(SignalRuntime::is_read_tracking());
}

#[test]
fn disposed_observer_scope_stops_read_attribution_mid_query() {
    let scope = SignalScope::new();
    let observer = scope.run(ReadObserver::new);
    observer.track(|| {
        assert!(SignalRuntime::is_read_tracking());
        drop(scope);
        assert!(!SignalRuntime::is_read_tracking());
    });
    assert!(!SignalRuntime::is_read_tracking());
}
