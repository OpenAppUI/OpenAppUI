//! App enums use stable names through the umbrella, never Preferences in their codec.
#![forbid(unsafe_code)]
use openapp::{persist_signal, PersistEncode};
use openapp::{Preferences, Size, WidgetApp};
use openapp_widgets_testkit::{on_main, MountSpec};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;
#[derive(Clone, Debug, PartialEq)]
enum LayoutMode {
    Compact,
    Comfortable,
    Spacious,
}
impl PersistEncode for LayoutMode {
    type Record = String;
    fn encode(&self) -> String {
        match self {
            Self::Compact => "compact",
            Self::Comfortable => "comfortable",
            Self::Spacious => "spacious",
        }
        .to_owned()
    }
    fn decode(record: String) -> Option<Self> {
        match record.as_str() {
            "compact" => Some(Self::Compact),
            "comfortable" => Some(Self::Comfortable),
            "spacious" => Some(Self::Spacious),
            _ => None,
        }
    }
}
// Reordered declaration: the disk name must retain the same semantic value.
#[derive(Clone, Debug, PartialEq)]
enum ReorderedMode {
    Spacious,
    Compact,
    Comfortable,
}
impl PersistEncode for ReorderedMode {
    type Record = String;
    fn encode(&self) -> String {
        match self {
            Self::Compact => "compact",
            Self::Comfortable => "comfortable",
            Self::Spacious => "spacious",
        }
        .to_owned()
    }
    fn decode(record: String) -> Option<Self> {
        match record.as_str() {
            "compact" => Some(Self::Compact),
            "comfortable" => Some(Self::Comfortable),
            "spacious" => Some(Self::Spacious),
            _ => None,
        }
    }
}
struct Store {
    id: String,
}
impl Store {
    fn new(tag: &str) -> Self {
        let id = format!("openapp.w712b.codec.{}.{}", std::process::id(), tag);
        let dir = openapp_platform_services::app_data_dir(&id).unwrap();
        assert!(
            !dir.join("preferences.kv").exists(),
            "fixture already exists: {}",
            dir.display()
        );
        Self { id }
    }
}
impl Drop for Store {
    fn drop(&mut self) {
        let dir = openapp_platform_services::app_data_dir(&self.id).unwrap();
        assert_eq!(dir.file_name().unwrap().to_str(), Some(self.id.as_str()));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
fn mount<T: openapp::PersistValue + Clone + Send + 'static>(
    store: &Store,
    default: T,
) -> (
    openapp_platform::headless::HeadlessHarness<WidgetApp>,
    openapp::Signal<T>,
) {
    let value = Rc::new(RefCell::new(None));
    let value_build = value.clone();
    // WidgetApp::new builds eagerly: select this app's identity before the
    // body creates its persisted signal, using the existing construction scope.
    let app = openapp::with_app_id(&store.id, || {
        WidgetApp::new_once(move || {
            let signal = openapp::Signal::new(default);
            persist_signal("mode", &signal);
            *value_build.borrow_mut() = Some(signal);
            WidgetApp::root(openapp::text("Persistence fixture"))
        })
        .with_app_id(&store.id)
        .expect("a valid application id")
    })
    .expect("a valid application id");
    let mut h = MountSpec::new(Size {
        width: 200.0,
        height: 80.0,
    })
    .install(app);
    h.tick_until_idle();
    let signal = value.borrow_mut().take().unwrap();
    (h, signal)
}
#[test]
fn all_three_variants_round_trip_through_new_runtimes_by_stable_name() {
    on_main(|| {
        for (value, name, reordered) in [
            (LayoutMode::Compact, "compact", ReorderedMode::Compact),
            (
                LayoutMode::Comfortable,
                "comfortable",
                ReorderedMode::Comfortable,
            ),
            (LayoutMode::Spacious, "spacious", ReorderedMode::Spacious),
        ] {
            let store = Store::new(name);
            let (mut writer, signal) = mount(&store, LayoutMode::Comfortable);
            signal.set(value.clone());
            writer.tick_until_idle();
            writer.advance(Duration::from_secs(1));
            assert_eq!(
                Preferences::load(&store.id)
                    .expect("a current-format preferences store")
                    .get_bytes("mode"),
                Some(name.as_bytes().to_vec())
            );
            drop(signal);
            drop(writer);
            let default = if value == LayoutMode::Compact {
                LayoutMode::Spacious
            } else {
                LayoutMode::Compact
            };
            let (reader, signal) = mount(&store, default);
            assert_eq!(
                signal.get(),
                value,
                "a fresh runtime must load each persisted variant"
            );
            drop(signal);
            drop(reader);
            let (reader, signal) = mount(&store, ReorderedMode::Comfortable);
            assert_eq!(
                signal.get(),
                reordered,
                "declaration order must not remap the stored name"
            );
            drop(signal);
            drop(reader);
        }
    });
}
#[test]
fn unknown_and_invalid_records_use_the_supplied_default() {
    on_main(|| {
        let store = Store::new("unknown");
        let mut prefs = Preferences::load(&store.id).expect("a current-format preferences store");
        // Positive control ensures the bridge actually loads before testing rejection.
        prefs.set_str("mode", "spacious");
        let (h, signal) = mount(&store, LayoutMode::Compact);
        assert_eq!(signal.get(), LayoutMode::Spacious);
        drop(signal);
        drop(h);
        for (bytes, default) in [
            (b"future-variant".as_slice(), LayoutMode::Comfortable),
            (&[0xff, 0xfe], LayoutMode::Compact),
        ] {
            prefs.set_bytes("mode", bytes);
            let (h, signal) = mount(&store, default.clone());
            assert_eq!(
                signal.get(),
                default,
                "unknown or undecodable records must preserve the supplied default"
            );
            drop(signal);
            drop(h);
        }
    });
}
#[test]
fn built_in_records_keep_their_exact_bytes() {
    on_main(|| {
        let store = Store::new("builtins");
        let mut prefs = Preferences::load(&store.id).expect("a current-format preferences store");
        use openapp::PersistValue;
        "text".to_owned().persist_store(&mut prefs, "string");
        true.persist_store(&mut prefs, "bool");
        (-17_i64).persist_store(&mut prefs, "signed");
        23_u64.persist_store(&mut prefs, "unsigned");
        1.25_f64.persist_store(&mut prefs, "float");
        let prefs = Preferences::load(&store.id).expect("a current-format preferences store");
        for (key, bytes) in [
            ("string", b"text".to_vec()),
            ("bool", vec![1]),
            ("signed", (-17_i64).to_le_bytes().to_vec()),
            ("unsigned", 23_u64.to_le_bytes().to_vec()),
            ("float", 1.25_f64.to_le_bytes().to_vec()),
        ] {
            assert_eq!(prefs.get_bytes(key), Some(bytes));
        }
    });
}

#[test]
fn widget_preference_values_use_the_existing_record_encodings() {
    on_main(|| {
        assert_eq!(
            <Option<openapp::CalendarDate> as PersistEncode>::decode("some:2026/2/31".into()),
            None
        );
        assert_eq!(
            <Option<openapp::CalendarDate> as PersistEncode>::decode("none".into()),
            Some(None)
        );
        assert_eq!(<f32 as PersistEncode>::decode(19.5), Some(19.5));
        assert_eq!(<f32 as PersistEncode>::decode(f64::INFINITY), None);
        assert_eq!(<f32 as PersistEncode>::decode(f64::MAX), None);
        assert_eq!(<u32 as PersistEncode>::decode(u64::MAX), None);
        assert_eq!(<openapp::Color as PersistEncode>::decode(u64::MAX), None);
        let store = Store::new("widget-values");
        let (mut writer, signal) = mount(&store, 220.0_f32);
        signal.set(310.0);
        writer.tick_until_idle();
        writer.advance(Duration::from_secs(1));
        drop(signal);
        drop(writer);
        assert_eq!(
            Preferences::load(&store.id)
                .expect("a current-format preferences store")
                .get_bytes("mode"),
            Some(310.0_f64.to_le_bytes().to_vec())
        );
        let (reader, restored) = mount(&store, 220.0_f32);
        assert_eq!(restored.get(), 310.0);
        drop(restored);
        drop(reader);
    });
}
