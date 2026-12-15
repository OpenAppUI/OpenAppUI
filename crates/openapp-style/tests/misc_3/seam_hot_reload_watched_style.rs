//! Hot-reloaded `Styleable` — `watched_style` + `WatchedStyle::apply`.
//!
//! - applied fields follow the file: a save changes their values live;
//! - the declared field set is the file's at apply time: a field added later
//!   is not declared, a field removed later keeps its applied value;
//! - a save that does not parse keeps the prior values;
//! - state slots and the base `cursor` land where the builders put them;
//! - an unsupported slot panics like the builder would;
//! - the watch ends with the last widget / handle using it.

#![forbid(unsafe_code)]

use std::path::Path;
use std::time::{Duration, Instant};

use openapp_async::pump_pending_reloads;
use openapp_paint::Color;
use openapp_style::{
    pump_registry_len_for_test, watched_style, CursorIcon, StyleProps, StyleSlots, StyleTarget,
    Styleable, ThemeColor,
};
use openapp_test_worker::on_main;
use tempfile::TempDir;

/// Far above the 100 ms debounce window: a gate runs on a loaded host.
const BUDGET: Duration = Duration::from_secs(10);
/// How often an unapplied file is written again (a lost FS event is re-issued).
const REWRITE_EVERY: Duration = Duration::from_secs(1);

/// The smallest `Styleable`: honours every target except the ones listed.
#[derive(Default)]
struct Fixture {
    slots: StyleSlots<StyleProps>,
    refuses: Vec<StyleTarget>,
}

impl Styleable for Fixture {
    fn style_slots(&self) -> &StyleSlots<StyleProps> {
        &self.slots
    }
    fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> {
        &mut self.slots
    }
    fn supports(&self, target: StyleTarget) -> bool {
        !self.refuses.contains(&target)
    }
}

fn base(f: &Fixture) -> &StyleProps {
    f.slots.base.as_ref().expect("base slot")
}

fn ink(props: &StyleProps) -> Option<ThemeColor> {
    props.color.as_ref().map(|c| c.peek())
}

fn radius(props: &StyleProps) -> Option<f32> {
    props.corner_radius.as_ref().and_then(|r| match r.peek() {
        openapp_style::Radius::Px(px) => Some(px),
        _ => None,
    })
}

fn pump_until(path: &Path, text: &str, what: &str, applied: impl Fn() -> bool) {
    let start = Instant::now();
    let mut last_write = start;
    std::fs::write(path, text).expect("write");
    while !applied() {
        assert!(
            start.elapsed() < BUDGET,
            "{what}: not applied after {BUDGET:?}"
        );
        if last_write.elapsed() >= REWRITE_EVERY {
            std::fs::write(path, text).expect("rewrite");
            last_write = Instant::now();
        }
        let _ = pump_pending_reloads();
        std::thread::sleep(Duration::from_millis(10));
    }
}

const RED: ThemeColor = ThemeColor::Literal(Color::rgb(0xff, 0, 0));
const BLUE: ThemeColor = ThemeColor::Literal(Color::rgb(0, 0, 0xff));

#[test]
#[serial_test::serial(theme_system_signal)]
fn applied_fields_follow_saves_with_the_field_set_fixed_at_apply() {
    on_main(|| {
        let temp = TempDir::new().expect("tempdir");
        let path = temp.path().join("box.style.toml");
        std::fs::write(&path, "[base]\ncolor = \"#ff0000\"\ncorner_radius = 4\ncursor = \"pointer\"\n[hover]\ncolor = \"#0000ff\"\n")
            .expect("initial");

        let sheet = watched_style(&path).expect("watched_style");
        let fixture = sheet.apply(Fixture::default());
        assert_eq!(ink(base(&fixture)), Some(RED));
        assert_eq!(radius(base(&fixture)), Some(4.0));
        assert_eq!(
            base(&fixture).cursor.as_ref().map(|c| c.peek()),
            Some(CursorIcon::Pointer)
        );
        assert_eq!(
            ink(fixture.slots.hover.as_ref().expect("hover slot")),
            Some(BLUE)
        );
        assert!(
            fixture.slots.focus.is_none(),
            "an undeclared slot is not written"
        );
        assert!(
            base(&fixture).padding.is_none(),
            "an undeclared field is not declared"
        );

        // A save changes applied values live.
        pump_until(&path, "[base]\ncolor = \"#0000ff\"\ncorner_radius = 9\ncursor = \"pointer\"\n[hover]\ncolor = \"#0000ff\"\n", "a valid save", || {
            ink(base(&fixture)) == Some(BLUE) && radius(base(&fixture)) == Some(9.0)
        });

        // A save that does not parse keeps the prior values.
        std::fs::write(&path, "[base]\ncolor = \"not a colour\"\n").expect("bad save");
        let until = Instant::now() + Duration::from_millis(600);
        while Instant::now() < until {
            let _ = pump_pending_reloads();
            assert_eq!(
                ink(base(&fixture)),
                Some(BLUE),
                "a broken save keeps the prior value"
            );
            std::thread::sleep(Duration::from_millis(10));
        }

        // Removing corner_radius keeps its applied value; adding padding does
        // not declare it on the already-built widget.
        pump_until(
            &path,
            "[base]\ncolor = \"#ff0000\"\npadding = 12\n",
            "a save that reshapes the file",
            || ink(base(&fixture)) == Some(RED),
        );
        assert_eq!(
            radius(base(&fixture)),
            Some(9.0),
            "a removed field keeps its applied value"
        );
        assert!(
            base(&fixture).padding.is_none(),
            "a field added after apply is not declared"
        );

        // A widget built now takes the file's current field set.
        let rebuilt = sheet.apply(Fixture::default());
        assert!(
            base(&rebuilt).padding.is_some(),
            "a rebuilt widget declares the new field"
        );
        assert!(base(&rebuilt).corner_radius.is_none());
    });
}

#[test]
#[serial_test::serial(theme_system_signal)]
fn an_unsupported_slot_panics_like_the_builder() {
    on_main(|| {
        let temp = TempDir::new().expect("tempdir");
        let path = temp.path().join("hover.style.toml");
        std::fs::write(&path, "[hover]\ncolor = \"#ff0000\"\n").expect("initial");
        let sheet = watched_style(&path).expect("watched_style");
        let refused = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            sheet.apply(Fixture {
                refuses: vec![StyleTarget::Hover],
                ..Fixture::default()
            })
        }));
        let message = refused
            .err()
            .and_then(|p| p.downcast::<String>().ok())
            .expect("a panic message");
        assert!(
            message.contains("hover_style"),
            "the builder's message: {message}"
        );
    });
}

#[test]
#[serial_test::serial(theme_system_signal)]
fn the_watch_ends_with_the_last_widget_using_it() {
    on_main(|| {
        let temp = TempDir::new().expect("tempdir");
        let path = temp.path().join("box.style.toml");
        std::fs::write(&path, "[base]\ncolor = \"#ff0000\"\n").expect("initial");

        let len_before = pump_registry_len_for_test();
        let sheet = watched_style(&path).expect("watched_style");
        let again = watched_style(temp.path().join("./box.style.toml")).expect("same file");
        assert_eq!(
            pump_registry_len_for_test(),
            len_before + 1,
            "one watch per file"
        );
        let fixture = sheet.apply(Fixture::default());
        drop((sheet, again));
        let _ = pump_pending_reloads();
        assert_eq!(
            pump_registry_len_for_test(),
            len_before + 1,
            "the applied widget keeps the watch"
        );
        drop(fixture);
        let _ = pump_pending_reloads();
        assert_eq!(
            pump_registry_len_for_test(),
            len_before,
            "the watch ends with its last user"
        );
    });
}

#[test]
#[serial_test::serial(theme_system_signal)]
fn a_save_that_changes_the_declared_fields_requests_a_rebuild() {
    use openapp_async::hot_reload::take_rebuild_request;
    on_main(|| {
        let temp = TempDir::new().expect("tempdir");
        let path = temp.path().join("box.style.toml");
        std::fs::write(&path, "[base]\ncolor = \"#ff0000\"\n").expect("initial");
        let sheet = watched_style(&path).expect("watched_style");
        let fixture = sheet.apply(Fixture::default());
        let _ = take_rebuild_request();

        // A value-only save applies in place: no rebuild.
        pump_until(
            &path,
            "[base]\ncolor = \"#0000ff\"\n",
            "a value-only save",
            || ink(base(&fixture)) == Some(BLUE),
        );
        assert!(
            !take_rebuild_request(),
            "a value-only save needs no rebuild"
        );

        // A save that adds a field cannot reach the applied widget: it asks
        // for a rebuild, after which a fresh apply declares the new field.
        let start = Instant::now();
        let mut last_write = start;
        let reshaped = "[base]\ncolor = \"#0000ff\"\ncorner_radius = 6\n";
        std::fs::write(&path, reshaped).expect("reshape");
        while !take_rebuild_request() {
            assert!(
                start.elapsed() < BUDGET,
                "a reshaping save never requested a rebuild"
            );
            if last_write.elapsed() >= REWRITE_EVERY {
                std::fs::write(&path, reshaped).expect("rewrite");
                last_write = Instant::now();
            }
            let _ = pump_pending_reloads();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(radius(base(&sheet.apply(Fixture::default()))), Some(6.0));
    });
}
