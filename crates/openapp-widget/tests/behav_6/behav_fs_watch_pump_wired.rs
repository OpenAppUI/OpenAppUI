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
