//! Mounting a `ToastQueue` clone a second time does not abort the app.
//!
//! `ToastQueue` is documented as a cheap-clone handle: clones share one queue.
//! A queue presents in ONE place — mounting it again (a clone in another
//! detached slot, or a remount whose new tree is built before the old one
//! drops) moves the presentation to the newest mount and the earlier mount
//! goes quiet. Before the fix the second mount panicked ("one ToastQueue may
//! have only one mounted presenter").
use openapp_geo::Size;
use openapp_platform::{headless::HeadlessHarness, WindowId};
use openapp_widget::{OverlayOrigin, WidgetApp};
use openapp_widgets::{column, text, Toast, ToastQueue};
use std::time::Duration;

use crate::common::on_main;

/// Reduce motion while it lives, so a pushed toast lands at rest instead of
/// sliding in (a slide is an animation `tick_until_idle` does not wait out).
struct ReducedMotion;
impl ReducedMotion {
    fn on() -> Self {
        openapp_widget::animation::set_reduce_motion_for_test(true);
        Self
    }
}
impl Drop for ReducedMotion {
    fn drop(&mut self) {
        openapp_widget::animation::set_reduce_motion_for_test(false);
    }
}

fn mount_twice(queue: &ToastQueue) -> HeadlessHarness<WidgetApp> {
    let (first, second) = (queue.clone(), queue.clone());
    let app = WidgetApp::new_once(|| WidgetApp::root(column().child(text("host"))))
        .with_detached(WindowId::MAIN, OverlayOrigin::Window, move || first)
        .with_detached(WindowId::MAIN, OverlayOrigin::Window, move || second);
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 800.0,
        height: 600.0,
    })
    .install(app);
    h.tick_until_idle();
    h
}

fn announced(h: &HeadlessHarness<WidgetApp>, label: &str) -> usize {
    h.ax_hits()
        .iter()
        .filter(|hit| hit.announced_label.as_deref() == Some(label))
        .count()
}

// SEAM-TEST-TAXONOMY: cell=D9 × L3; kind=behavioural; mechanism=two detached mounts of one queue's clones install without panicking and a pushed toast is presented exactly once
#[test]
fn a_second_mount_of_a_queue_clone_presents_once() {
    on_main(|| {
        let queue = ToastQueue::new();
        let mut h = mount_twice(&queue);
        let _motion = ReducedMotion::on();
        queue.push(Toast::info("saved").duration(Duration::from_secs(600)));
        h.tick_until_idle();
        assert_eq!(queue.visible_count(), 1);
        assert_eq!(
            announced(&h, "saved"),
            1,
            "the toast is presented by exactly one mount"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L3; kind=behavioural; mechanism=the presenting mount still runs the queue's deadline, so an expired toast leaves
#[test]
fn the_presenting_mount_still_expires_toasts() {
    on_main(|| {
        let queue = ToastQueue::new();
        let mut h = mount_twice(&queue);
        let _motion = ReducedMotion::on();
        queue.push(Toast::info("brief").duration(Duration::from_millis(200)));
        h.tick_until_idle();
        assert_eq!(queue.visible_count(), 1);
        for _ in 0..200 {
            if queue.visible_count() == 0 {
                break;
            }
            let _ = h.advance(Duration::from_millis(50));
        }
        h.tick_until_idle();
        assert_eq!(
            queue.visible_count(),
            0,
            "the live presenter drives the queue's expiry"
        );
        assert_eq!(announced(&h, "brief"), 0);
    });
}
