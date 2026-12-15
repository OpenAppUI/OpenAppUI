//! **hu-05 — environment simulation via `HeadlessHarness::env()`.**
//!
//! Witness that the environment knobs an app never controls itself but the OS
//! delivers — appearance theme, occlusion, power pause, reduce-motion /
//! accessibility prefs, window focus, device scale — drive the SAME production
//! seams a live notification would, observed through genuine downstream widget
//! / pixel / animation state (never a mechanism counter or return value):
//!
//! - **Theme** (`env().set_system_theme`): the window background pixel flips
//!   between `Theme::light().background` (#F5F5F7) and `Theme::dark().background`
//!   (#1E1E1E) and back — read through the production `clear_color` cascade the
//!   runtime's `subscribe_theme` effect drives, NOT a `ComputedStyle` poke.
//! - **Occlusion** (`env().set_occluded`): a mid-flight `SegmentedControl`
//!   indicator slide (`Animated<Rect>` on the production `advance_animations`
//!   seam) FREEZES while occluded across three `advance(200ms)` steps and
//!   RESUMES from the same rect on unocclusion.
//! - **Power pause** (`env().set_power_paused`): the same slide freezes /
//!   resumes on the independent power axis.
//! - **Reduce-motion / prefs** (`env().set_reduce_motion` /
//!   `set_accessibility_prefs`): with reduce-motion ON the indicator `animate_to`
//!   SNAPS to the target in one tick instead of interpolating.
//! - **Window focus** (`env().set_window_focused`): a focused text field's
//!   caret-blink toggles STOP while the window is unfocused and RESUME on
//!   refocus (the production `FocusLost`/`FocusGained` disarm/re-arm).
//! - **Scale** (`env().set_scale_factor`): the surface `physical_size` becomes
//!   `size × scale`.
//!
//! Each setter goes through the traced production mechanism; reverting the
//! `WidgetApp` hook wiring (the AP#18 arm) turns the corresponding assertion
//! RED again.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use common::on_main;
use openapp_geo::{Size, WidgetId};
use openapp_paint::Color;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, WindowConfig, WindowId};
use openapp_signals::Signal;
use openapp_style::{AccessibilityPreferences, Theme};
use openapp_text::{install_default_text_model_registry_factory, EditHistory};
use openapp_widget::animation::Animated;
use openapp_widget::WidgetApp;
use openapp_widgets::{column, segmented_control, text, text_field, SegmentedControl};

const WINDOW: Size = Size {
    width: 480.0,
    height: 160.0,
};

/// The RGB of a theme background [`Color`].
fn rgb(c: Color) -> [u8; 3] {
    [c.r(), c.g(), c.b()]
}

fn within(a: u8, b: u8, tol: u8) -> bool {
    a.abs_diff(b) <= tol
}

/// The window-background pixel the runtime's `clear_color` cascade painted —
/// sampled at the centre, clear of any widget (the roots below paint nothing
/// over the background).
fn center_bg(h: &mut HeadlessHarness<WidgetApp>) -> [u8; 4] {
    let (w, hh) = h.physical_size();
    h.pixel_at(w / 2, hh / 2)
}

// ── Theme ──────────────────────────────────────────────────────────────────

/// A root that paints nothing, so the sampled centre pixel is the window
/// background (`clear_color` = the cascaded `theme.background`).
struct BlankRoot;
impl openapp_widget::Renderable for BlankRoot {
    fn paint(
        &self,
        _c: &mut openapp_widget::PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl openapp_widget::Widget for BlankRoot {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn type_name(&self) -> &'static str {
        "BlankRoot"
    }
}

#[test]
fn env_system_theme_flip_changes_window_background() {
    on_main(|| {
        // Build a FollowSystem WidgetApp and drive `window_created` so the MAIN
        // runtime installs the production `Theme::system_signal()` subscription
        // (initial value = Theme::system() = light in a headless worker).
        let app = WidgetApp::new_once(|| WidgetApp::root(BlankRoot));
        let mut app = app;
        let handle = empty_window_handle_for_test_support(WindowId::MAIN);
        let cfg = WindowConfig::default().title("hu-05-theme");
        app.window_created(WindowId::MAIN, &cfg, &handle);
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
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

        let light = rgb(Theme::light().background);
        let dark = rgb(Theme::dark().background);
        assert_ne!(light, dark, "precondition: light/dark backgrounds differ");

        // Baseline: FollowSystem starts light.
        let base = center_bg(&mut h);
        assert!(
            within(base[0], light[0], 6)
                && within(base[1], light[1], 6)
                && within(base[2], light[2], 6),
            "hu-05 theme baseline: FollowSystem window must start on the light \
             background {light:?}; got {:?}",
            &base[..3]
        );

        // Flip to dark through the env → production subscribe_theme cascade.
        h.env().set_system_theme(Theme::dark());
        let px = center_bg(&mut h);
        assert!(
            within(px[0], dark[0], 6) && within(px[1], dark[1], 6) && within(px[2], dark[2], 6),
            "hu-05 theme: env().set_system_theme(dark) MUST repaint the window \
             background to the dark token {dark:?} through the runtime's \
             subscribe_theme cascade → clear_color. Got {:?}. AP#18: reverting \
             WidgetApp::set_headless_system_theme (no re-subscribe) leaves it \
             light → RED.",
            &px[..3]
        );

        // Flip back to light.
        h.env().set_system_theme(Theme::light());
        let px = center_bg(&mut h);
        assert!(
            within(px[0], light[0], 6) && within(px[1], light[1], 6) && within(px[2], light[2], 6),
            "hu-05 theme: env().set_system_theme(light) MUST repaint the window \
             background back to the light token {light:?}; got {:?}",
            &px[..3]
        );
    });
}

// ── Sliding-indicator helper (occlusion / power / reduce-motion arms) ────────

/// The shared `SegmentedControl` selection-indicator handle — the exact
/// `Animated<Rect>` the production paint path drives.
type Indicator =
    Rc<RefCell<Option<Animated<openapp_geo::space::Rect<openapp_geo::space::Visual>>>>>;

fn indicator_rect(
    handle: &Indicator,
) -> Option<openapp_geo::space::Rect<openapp_geo::space::Visual>> {
    handle.borrow().as_ref().map(|a| a.value_signal().peek())
}

/// Mount a three-segment `SegmentedControl` (selection driven by `selected`),
/// warm it up, and return `(harness, indicator_handle, target_x)` where
/// `target_x` is the origin.x the indicator slides to when `selected` is set to
/// segment 2.
fn mount_slider(selected: Signal<u8>) -> (HeadlessHarness<WidgetApp>, Indicator, f32) {
    let ctrl: SegmentedControl<u8> = segmented_control(selected)
        .segment(0u8, "One")
        .segment(1u8, "Two")
        .segment(2u8, "Three");
    let indicator = ctrl.indicator_handle_for_test();
    let app = WidgetApp::new_once(|| WidgetApp::root(ctrl));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WINDOW;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let base = indicator_rect(&indicator).expect("indicator constructed on first paint");
    let target_x = base.origin.x + 2.0 * base.size.width;
    (h, indicator, target_x)
}

#[test]
fn env_occlusion_freezes_and_resumes_animation() {
    on_main(|| {
        // Reduce-motion OFF so `animate_to` schedules a real slide.
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };

        let selected: Signal<u8> = Signal::new(0);
        let (mut h, indicator, target_x) = mount_slider(selected.clone());

        // Kick the slide toward segment 2 and advance partway (well short of
        // the target so a freeze is observable).
        selected.set(2u8);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let _ = h.advance(Duration::from_millis(48));
        let mid = indicator_rect(&indicator)
            .expect("indicator present")
            .origin
            .x;
        assert!(
            mid > 1.0 && mid < target_x - 1.0,
            "precondition: the slide must be mid-flight (0 < x < target); got \
             x={mid}, target={target_x}",
        );

        // OCCLUDE — three long advances must NOT move the indicator.
        h.env().set_occluded(true);
        let frozen_start = indicator_rect(&indicator).unwrap().origin.x;
        for _ in 0..3 {
            let _ = h.advance(Duration::from_millis(200));
        }
        let frozen_end = indicator_rect(&indicator).unwrap().origin.x;
        assert!(
            (frozen_end - frozen_start).abs() < 0.01,
            "hu-05 occlusion: while env().set_occluded(true), three \
             advance(200ms) steps MUST leave the animated indicator frozen. \
             Moved from x={frozen_start} to x={frozen_end}. AP#18: reverting \
             WidgetApp::set_headless_occluded leaves advance_animations running \
             → the indicator progresses → RED.",
        );

        // UNOCCLUDE — the slide resumes from where it froze (same t), moving on.
        h.env().set_occluded(false);
        let _ = h.advance(Duration::from_millis(64));
        let resumed = indicator_rect(&indicator).unwrap().origin.x;
        assert!(
            resumed > frozen_end + 0.5,
            "hu-05 occlusion: after env().set_occluded(false) the slide MUST \
             resume from the frozen rect and advance. x stayed at {resumed} \
             (froze at {frozen_end}).",
        );
    });
}

#[test]
fn env_power_pause_freezes_animation() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };

        let selected: Signal<u8> = Signal::new(0);
        let (mut h, indicator, target_x) = mount_slider(selected.clone());

        selected.set(2u8);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let _ = h.advance(Duration::from_millis(48));
        let mid = indicator_rect(&indicator).unwrap().origin.x;
        assert!(
            mid > 1.0 && mid < target_x - 1.0,
            "precondition: slide mid-flight; x={mid}, target={target_x}",
        );

        h.env().set_power_paused(true);
        let frozen_start = indicator_rect(&indicator).unwrap().origin.x;
        for _ in 0..3 {
            let _ = h.advance(Duration::from_millis(200));
        }
        let frozen_end = indicator_rect(&indicator).unwrap().origin.x;
        assert!(
            (frozen_end - frozen_start).abs() < 0.01,
            "hu-05 power pause: while env().set_power_paused(true), advances MUST \
             leave the animation frozen. Moved {frozen_start} -> {frozen_end}. \
             AP#18: reverting WidgetApp::set_headless_power_paused → RED.",
        );

        h.env().set_power_paused(false);
        let _ = h.advance(Duration::from_millis(64));
        let resumed = indicator_rect(&indicator).unwrap().origin.x;
        assert!(
            resumed > frozen_end + 0.5,
            "hu-05 power pause: after env().set_power_paused(false) the slide \
             MUST resume; x stayed at {resumed} (froze at {frozen_end}).",
        );
    });
}

#[test]
fn env_reduce_motion_snaps_the_animation() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };

        let selected: Signal<u8> = Signal::new(0);
        let (mut h, indicator, target_x) = mount_slider(selected.clone());

        // Turn reduce-motion ON through the env, then kick the selection change.
        h.env().set_reduce_motion(true);
        selected.set(2u8);
        // A single tick: `animate_to` under reduce-motion must SNAP, not slide.
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let x = indicator_rect(&indicator).unwrap().origin.x;
        assert!(
            (x - target_x).abs() < 2.0,
            "hu-05 reduce-motion: with env().set_reduce_motion(true) the \
             indicator's animate_to MUST snap to the target ({target_x}) in one \
             tick with no advance. Got x={x}. AP#18: reverting \
             WidgetApp::set_headless_accessibility_prefs leaves reduce_motion \
             false → the indicator slides (stays near 0 after one tick) → RED.",
        );
    });
}

#[test]
fn env_accessibility_prefs_snaps_the_animation() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };

        let selected: Signal<u8> = Signal::new(0);
        let (mut h, indicator, target_x) = mount_slider(selected.clone());

        // A full prefs snapshot with reduce_motion set drives the same snap.
        let mut prefs = AccessibilityPreferences::default();
        prefs.reduce_motion = true;
        h.env().set_accessibility_prefs(prefs);
        selected.set(2u8);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let x = indicator_rect(&indicator).unwrap().origin.x;
        assert!(
            (x - target_x).abs() < 2.0,
            "hu-05 prefs: env().set_accessibility_prefs(reduce_motion=true) MUST \
             snap the indicator to the target ({target_x}) in one tick. Got \
             x={x}.",
        );
    });
}

// ── Window focus ─────────────────────────────────────────────────────────────

fn caret_visible(h: &HeadlessHarness<WidgetApp>) -> bool {
    h.app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .focused_caret_visible_for_test()
        .expect("a caret-bearing field is focused")
}

fn count_toggles(h: &mut HeadlessHarness<WidgetApp>, frames: usize, step: Duration) -> usize {
    let mut last = caret_visible(h);
    let mut toggles = 0usize;
    for _ in 0..frames {
        let _ = h.advance(step);
        let now = caret_visible(h);
        if now != last {
            toggles += 1;
            last = now;
        }
    }
    toggles
}

#[test]
fn env_window_focus_loss_stops_caret_blink() {
    on_main(|| {
        install_default_text_model_registry_factory();
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };

        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "hello".to_string(),
        )));
        let handle = builder.handle();
        let field = builder.build();
        let body = || WidgetApp::root(column().child(text("label")).child(field));
        let app = WidgetApp::new_once(body);
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let field_id = handle
            .widget_id()
            .expect("field minted a WidgetId on mount");
        // Focus the field: window is focused, caret blink armed.
        let snap = h
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .bounds_snapshot_for_test();
        let rect = snap
            .iter()
            .find(|(i, _)| *i == field_id)
            .map(|(_, r)| *r)
            .expect("field laid out");
        let c = openapp_geo::space::Point::new(
            rect.origin.x + rect.size.width / 2.0,
            rect.origin.y + rect.size.height / 2.0,
        );
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: c,
                button: openapp_platform::MouseButton::Left,
                modifiers: openapp_platform::Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: c,
                button: openapp_platform::MouseButton::Left,
                modifiers: openapp_platform::Modifiers::NONE,
            }
            .build(),
        );
        h.tick();

        // Precondition: a freshly-focused field blinks.
        let focused_toggles = count_toggles(&mut h, 64, Duration::from_millis(16));
        assert!(
            focused_toggles >= 1,
            "precondition: a focused field's caret must blink; got {focused_toggles} toggles",
        );

        // env().set_window_focused(false) → FocusLost → the blink disarms and
        // the caret parks SOLID: advancing produces NO further toggles.
        h.env().set_window_focused(false);
        let blurred_toggles = count_toggles(&mut h, 64, Duration::from_millis(16));
        assert_eq!(
            blurred_toggles, 0,
            "hu-05 window focus: after env().set_window_focused(false) the caret \
             blink MUST stop (the window is unfocused); observed \
             {blurred_toggles} toggles in ~1s.",
        );

        // Refocus → the blink re-arms.
        h.env().set_window_focused(true);
        let refocused_toggles = count_toggles(&mut h, 64, Duration::from_millis(16));
        assert!(
            refocused_toggles >= 1,
            "hu-05 window focus: after env().set_window_focused(true) the caret \
             blink MUST resume; got {refocused_toggles} toggles.",
        );
    });
}

// ── Scale ────────────────────────────────────────────────────────────────────

#[test]
fn env_scale_factor_repins_physical_size() {
    on_main(|| {
        let app = WidgetApp::new_once(|| WidgetApp::root(BlankRoot));
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let (w1, h1) = h.physical_size();
        assert_eq!(
            (w1, h1),
            (WINDOW.width as u32, WINDOW.height as u32),
            "baseline physical size at scale 1.0",
        );

        h.env().set_scale_factor(2.0);
        let (w2, h2) = h.physical_size();
        assert_eq!(
            (w2, h2),
            ((WINDOW.width * 2.0) as u32, (WINDOW.height * 2.0) as u32),
            "hu-05 scale: env().set_scale_factor(2.0) MUST re-pin physical_size \
             to size × 2; got ({w2}, {h2}).",
        );
    });
}
