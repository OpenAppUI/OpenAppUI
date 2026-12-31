//! Windows-port Wave 3 (svc-08, cross-platform gap): `pump_fs_watches` had
//! no production caller, so a real `FsWatch` never delivered — its worker
//! channel filled and its `events` signal stayed `None` on every platform.
//! The widget frame loop now pumps once per `about_to_wait`. Witness: a
//! notify-backed watch, an injected event, ONE harness tick → the signal
//! carries the event.

use openapp_geo::Size;
use openapp_platform_services::{FsEvent, FsWatch};
use openapp_widget::WidgetApp;
use openapp_widget::{PaintCtx, Renderable, Widget};

struct Inert;
impl Renderable for Inert {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Inert {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

#[test]
fn a_harness_tick_pumps_a_live_fs_watch_into_its_signal() {
    let app = WidgetApp::new(|| WidgetApp::root(Inert));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: 200.0,
            height: 100.0,
        };
        openapp_widget::test_support::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    h.tick();
    let dir = std::env::temp_dir().join(format!("openapp-fswatch-pump-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let watch: FsWatch =
        FsWatch::__watch_for_test(&dir, false).expect("notify watch over a temp dir");
    let events = watch.events_signal();
    assert_eq!(events.get(), None, "seeded None before any pump");
    let ev = FsEvent::Modified(dir.join("a.txt"));
    assert!(watch.__inject_for_test(ev.clone()));
    assert_eq!(
        events.get(),
        None,
        "queued in the worker channel until the frame loop pumps"
    );
    h.tick();
    assert_eq!(
        events.get(),
        Some(ev),
        "one frame later the widget loop's pump delivered it (RED before svc-08)"
    );
    drop(watch);
    let _ = std::fs::remove_dir_all(&dir);
}

/// What an effect on a watch's events saw in one turn that brought `events`.
fn seen_in_one_turn(name: &str, events: &[FsEvent]) -> Vec<FsEvent> {
    let mut h = openapp_widget::test_support::MountSpec::new(Size {
        width: 200.0,
        height: 100.0,
    })
    .unpainted()
    .install(WidgetApp::new(|| WidgetApp::root(Inert)));
    h.tick();
    let dir = std::env::temp_dir().join(format!("openapp-fswatch-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let watch = FsWatch::__watch_for_test(&dir, false).unwrap();
    let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let sink = seen.clone();
    let changes = watch.events_signal();
    let _effect = openapp_signals::guarded_effect(move || sink.borrow_mut().extend(changes.get()));
    for event in events {
        assert!(watch.__inject_for_test(event.clone()));
    }
    h.tick();
    // The last one goes out with the next frame.
    h.tick();
    drop(watch);
    let _ = std::fs::remove_dir_all(&dir);
    seen.take()
}

#[test]
fn every_change_of_one_turn_reaches_the_subscriber() {
    let changes = [
        FsEvent::Created("a.txt".into()),
        FsEvent::Renamed {
            from: "b.txt".into(),
            to: "c.txt".into(),
        },
        FsEvent::Removed("d.txt".into()),
    ];
    assert_eq!(seen_in_one_turn("each", &changes), changes);
}

#[test]
fn a_flood_of_changes_asks_for_one_new_look_at_the_folder() {
    let changes: Vec<FsEvent> = (0..1000)
        .map(|n| FsEvent::Created(format!("{n}.txt").into()))
        .collect();
    assert_eq!(seen_in_one_turn("flood", &changes), [FsEvent::Overflow]);
}
