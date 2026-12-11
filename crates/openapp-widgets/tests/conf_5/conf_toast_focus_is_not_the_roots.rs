//! ===========================================================================
//! **A toast never wears the window root's focus** (family 4, C9).
//! ===========================================================================
//!
//! The toast queue is an app OVERLAY, not a widget: the runtime paints it in
//! the overlay pass under the window ROOT's style, so the pseudo-state bits it
//! reads are the ROOT node's. It painted THE keyboard focus ring around every
//! pill from those bits — so an app whose root is focusable (a button, an
//! editor) drew a focus ring around every toast the moment its root took
//! focus. No toast can hold keyboard focus (the queue's only key is Esc,
//! handled by the overlay without focus), so any ring on a pill is wrong.
//!
//! Real runtime, real input: a focusable root (a button) with two visible
//! toasts; Tab focuses the root. The SAME app without the queue is the
//! control for the root's own focus look (a root button may re-tint its whole
//! box): after focus, a pill pixel (one that differs from the toast-free app
//! at rest) must be exactly what it was, and every other pixel exactly what the
//! toast-free app shows focused. Any other pixel is a ring or a tint the toasts
//! painted from the root's focus. Some pixel must change (the root took
//! focus), and the pills must show (so neither leg passes vacuously).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::Key;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::WidgetApp;
use openapp_widgets::{button, Toast, ToastQueue};

use crate::common::on_main;

const WIN: Size = Size {
    width: 480.0,
    height: 320.0,
};

fn mount(theme: Theme, with_toasts: bool) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new(|| WidgetApp::root(button("host"))).theme(Signal::new(theme));
    let app = if with_toasts {
        let queue = ToastQueue::new();
        queue.push(Toast::info("first toast"));
        queue.push(Toast::success("second toast"));
        {
            let detached_app = app;
            let receiving_window = detached_app.primary_window();
            detached_app.with_detached(
                receiving_window,
                openapp_widget::OverlayOrigin::Window,
                move || queue,
            )
        }
    } else {
        app
    };
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    // The pills slide in on the injectable clock.
    for _ in 0..4 {
        let _ = h.advance(std::time::Duration::from_millis(200));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }
    h
}

fn focus_root(h: &mut HeadlessHarness<WidgetApp>) -> Vec<u8> {
    h.press_key(Key::Tab);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h.framebuffer_rgba()
}

#[test]
fn a_toast_never_wears_the_window_roots_focus_ring() {
    let findings: Vec<String> = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut out = Vec::new();
        for (mode, theme) in [("light", Theme::light()), ("dark", Theme::dark())] {
            let mut bare = mount(theme.clone(), false);
            let bare_rest = bare.framebuffer_rgba();
            let bare_focused = focus_root(&mut bare);
            let mut h = mount(theme, true);
            let rest = h.framebuffer_rgba();
            let focused = focus_root(&mut h);
            let px = |f: &[u8], i: usize| [f[4 * i], f[4 * i + 1], f[4 * i + 2], f[4 * i + 3]];
            let n = rest.len() / 4;
            let pill = |i: usize| px(&rest, i) != px(&bare_rest, i);
            let pills = (0..n).filter(|&i| pill(i)).count();
            let root_moved = (0..n)
                .filter(|&i| px(&bare_rest, i) != px(&bare_focused, i))
                .count();
            if pills == 0 || root_moved == 0 {
                out.push(format!(
                    "{mode}: the leg proves nothing ({pills} toast px, {root_moved} px of the root's \
                     own focus change)"
                ));
                continue;
            }
            let worn = (0..n)
                .filter(|&i| {
                    let expected = if pill(i) {
                        px(&rest, i)
                    } else {
                        px(&bare_focused, i)
                    };
                    px(&focused, i) != expected
                })
                .count();
            if worn > 0 {
                out.push(format!(
                    "{mode}: focusing the window root repaints {worn} px the toasts own (their \
                     pills, or a ring around them) — the toasts wear the root's focus"
                ));
            }
        }
        out
    });
    assert!(
        findings.is_empty(),
        "the toast queue paints the window root's focus:\n  {}",
        findings.join("\n  ")
    );
}
