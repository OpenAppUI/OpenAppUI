//! Hot reload tier 3 — `hot_patch_status()` is `Off` in a plain run and follows
//! the patch client's events: the runtime folds them once per event-loop turn,
//! before the rebuild a patch requests.
use openapp::{hot_patch_status, App, HotPatchStatus, WidgetApp};
use openapp_async::hot_patch::{post, take_events, HotPatchEvent};
use openapp_geo::Size;
use openapp_widgets_testkit::on_main;

#[test]
fn the_status_signal_follows_posted_patch_events() {
    on_main(|| {
        let _ = take_events();
        let app = WidgetApp::new(|| WidgetApp::root(openapp::text("status")));
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 200.0,
            height: 80.0,
        })
        .install(app);
        h.tick_until_idle();
        let status = hot_patch_status();
        let _ = h.app_mut().about_to_wait();
        assert_eq!(status.peek(), HotPatchStatus::Off, "no dev server: Off");

        post(HotPatchEvent::Connected);
        post(HotPatchEvent::BuildStarted);
        let _ = h.app_mut().about_to_wait();
        assert_eq!(
            status.peek(),
            HotPatchStatus::Building { patches: 0 },
            "a turn folds every queued event"
        );

        post(HotPatchEvent::BuildFailed);
        let _ = h.app_mut().about_to_wait();
        assert_eq!(
            status.peek(),
            HotPatchStatus::BuildFailed { patches: 0 },
            "a failed build shows"
        );
    });
}
