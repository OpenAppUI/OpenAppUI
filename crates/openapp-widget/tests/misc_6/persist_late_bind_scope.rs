//! A `persist_signal` built before the app id exists keeps the scope it was
//! called in: when the app id arrives, its bridge installs under that scope if
//! the scope still lives, and is cancelled if the scope is gone. Only a call
//! made outside every scope binds for the app's lifetime.

#![forbid(unsafe_code)]

use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_test_worker::on_main;
use openapp_widget::{persist_signal, set_current_app_id};

struct Scratch(String);
impl Scratch {
    fn new(tag: &str) -> Self {
        Self(format!(
            "openapp.misc6.persistscope.{tag}.{}",
            std::process::id()
        ))
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        if let Ok(dir) = openapp_platform_services::app_data_dir(&self.0) {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

#[test]
fn a_bridge_queued_in_a_disposed_scope_never_installs() {
    on_main(|| {
        let scratch = Scratch::new("disposed");
        let baseline = SignalRuntime::effect_count();
        let s = Signal::new(3u64);
        let scope = SignalScope::new();
        scope.run(|| persist_signal("count", &s));
        drop(scope);
        set_current_app_id(&scratch.0).expect("a valid application id");
        SignalRuntime::flush();
        assert_eq!(
            SignalRuntime::effect_count(),
            baseline,
            "the scope that called persist_signal is gone: no bridge effect may install for it"
        );
        drop(s);
    });
}

#[test]
fn a_bridge_queued_in_a_live_scope_installs_there_and_dies_with_it() {
    on_main(|| {
        let scratch = Scratch::new("live");
        let baseline = SignalRuntime::effect_count();
        let s = Signal::new(3u64);
        let scope = SignalScope::new();
        scope.run(|| persist_signal("count", &s));
        set_current_app_id(&scratch.0).expect("a valid application id");
        SignalRuntime::flush();
        assert_eq!(
            SignalRuntime::effect_count(),
            baseline + 1,
            "the calling scope lives: the bridge installs when the app id arrives"
        );
        drop(scope);
        assert_eq!(
            SignalRuntime::effect_count(),
            baseline,
            "the bridge is owned by the calling scope and retires with it"
        );
        drop(s);
    });
}
