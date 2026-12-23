//! `persist_signal` over a stored value that this build cannot decode, for
//! example a setting that a newer version of the app saved. The signal keeps its
//! default, and the stored value stays on disk until the signal changes.

#![forbid(unsafe_code)]

use openapp_platform_services::Preferences;
use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_test_worker::on_main;
use openapp_widget::{persist_signal, set_current_app_id, PersistEncode};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Units {
    Metric,
    Imperial,
}
impl PersistEncode for Units {
    type Record = String;
    fn encode(&self) -> String {
        match self {
            Units::Metric => "metric".into(),
            Units::Imperial => "imperial".into(),
        }
    }
    fn decode(record: String) -> Option<Self> {
        match record.as_str() {
            "metric" => Some(Units::Metric),
            "imperial" => Some(Units::Imperial),
            _ => None,
        }
    }
}

struct Scratch(String);
impl Scratch {
    fn new(tag: &str) -> Self {
        let id = format!("openapp.misc6.persistunread.{tag}.{}", std::process::id());
        if let Ok(dir) = openapp_platform_services::app_data_dir(&id) {
            let _ = std::fs::remove_dir_all(dir);
        }
        Self(id)
    }
    fn stored(&self) -> Option<String> {
        Preferences::load(&self.0)
            .expect("a readable preferences store")
            .get_str("units")
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        if let Ok(dir) = openapp_platform_services::app_data_dir(&self.0) {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
#[test]
fn a_value_this_build_cannot_decode_survives_a_run_that_changes_nothing() {
    on_main(|| {
        let scratch = Scratch::new("primed");
        Preferences::load(&scratch.0)
            .expect("a fresh store")
            .set_str("units", "nautical");
        set_current_app_id(&scratch.0).expect("a valid application id");
        let units = Signal::new(Units::Metric);

        // The first run changes nothing. The end of the scope writes what waits.
        let run = SignalScope::new();
        run.run(|| persist_signal("units", &units));
        SignalRuntime::flush();
        assert_eq!(units.peek(), Units::Metric, "the default stands in");
        drop(run);
        assert_eq!(
            scratch.stored().as_deref(),
            Some("nautical"),
            "a run that changes nothing leaves the newer value for the newer app"
        );

        // A change of the signal is the user's choice and replaces it.
        let run = SignalScope::new();
        run.run(|| persist_signal("units", &units));
        SignalRuntime::flush();
        units.set(Units::Imperial);
        SignalRuntime::flush();
        drop(run);
        assert_eq!(scratch.stored().as_deref(), Some("imperial"));
    });
}
