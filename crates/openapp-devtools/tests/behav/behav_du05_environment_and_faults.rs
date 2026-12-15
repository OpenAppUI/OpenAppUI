//! du-05 — the DevTools **Environment** workspace (LEFT pane): live
//! framework-seam toggles that drive the inspected window through the du-01
//! inspection bridge.
//!
//! OBSERVABLE (the genuine downstream effects the pane's controls must produce
//! in the LIVE inspected app — never a pane setter or a Signal read):
//!
//!  (a) Clicking the pane's "Dark" System-theme segment repaints the inspected
//!      window's backdrop to the dark theme surface (a real pixel flip through
//!      `SystemTheme` → `subscribe_theme` → `clear_color`); "Light" flips it back.
//!  (b) Flipping the pane's "Reduce motion" switch installs the process-global
//!      a11y snapshot (`AccessibilityPrefs`), so a Switch TOGGLED in the
//!      inspected app afterwards SNAPS to its end position (no spring animation).
//!  (c) Flipping the pane's "Occlusion" switch freezes the inspected window
//!      (`Occluded`), so a live caret-blink publishes NO new frame across
//!      `advance_live(200 ms)`; flipping it back resumes frames.
//!  (d) Flipping the pane's "Power pause" switch freezes the inspected window's
//!      clocks (`PowerPaused`), so a focused caret's visibility is CONSTANT
//!      across 600 ms of live advance; flipping it back resumes the blink.
//!  (e) Clicking the pane's "2x" Device-scale segment pins the inspected
//!      window's device scale to 2.0 (`ScaleOverride` →
//!      `Runtime::set_headless_scale_factor`, read back as `runtime.scale_factor()`
//!      — the INVARIANT the seam produces, not a scraped glyph rect); the "auto"
//!      chip releases it back to 1.0.
//!  (m) Dumps of the Environment workspace (disarmed) at 1000×650 and 600×400 to
//!      `OPENAPP_DUMP_DIR/devtools/du-05/` (the one dump policy), looked at by the maker.
//!
//! RED before du-05 lands: the Environment workspace shows a PLACEHOLDER, so
//! `find_by_label("System theme"|"Reduce motion"|…)` returns `None` and every
//! arm fails at its "the control must be found" precondition. GREEN through the
//! `EnvironmentPane` controls + their scope-local bridge-request effects.
//! AP#18: reverting the pane's effects (keeping this witness) re-REDs every arm
//! at its genuine downstream assertion (theme does not flip, the switch animates,
//! frames keep publishing while occluded/paused, the scale stays 1.0).
//!
//! Two-harness recipe (the du-04 card's, extended to control-driven requests):
//! the DevTools window (`hd`, hosting the Environment pane) is a DIFFERENT
//! `HeadlessHarness` from the inspected app (`hi`); they share the process
//! thread-local bridge queue. Clicking a control in `hd` fires its effect, which
//! ENQUEUES a bridge request at the END of `hd`'s tick (after `hd` already
//! drained the queue at the top of that frame), so the request survives to the
//! next `hi.tick()`, whose top-of-frame drain applies it. `hd` is quiesced
//! (its mount-time default requests drained + self-applied) before `hi` is
//! built, so the queue `hi` drains holds ONLY the click's request.
//!
//! DO NOT delete this file. DO NOT `#[ignore]`. DO NOT weaken/invert an
//! assertion. Registry: docs/build/devtools-upgrade/INDEX.md.

#![forbid(unsafe_code)]
#![cfg(all(feature = "devtools", feature = "widget-body"))]

use std::time::Duration;

use openapp_devtools::{install_devtools_with, DevToolsConfig, DevToolsRoot};
use openapp_geo::Point;
use openapp_geo::Size;
use openapp_paint::{Color, Paint};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_text::{install_default_text_model_registry_factory, EditHistory};
use openapp_widget::{Sizable, Styled, WidgetApp};
use openapp_widgets::{button, column, container, text_field, Switch};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WIN_WIDE: Size = Size {
    width: 1000.0,
    height: 650.0,
};
const WIN_SMALL: Size = Size {
    width: 600.0,
    height: 400.0,
};
const WIN_INSPECTED: Size = Size {
    width: 260.0,
    height: 220.0,
};

/// A distinctive static container fill (so the framedump shows the inspected
/// tree); the theme arm samples the WINDOW BACKDROP corner, not this widget.
const PANEL_FILL: Color = Color::rgb(0x30, 0x60, 0xC0);

// ─── Inspected app ──────────────────────────────────────────────────────────

/// Build the inspected `WidgetApp`: a static-fill container (dump legibility),
/// a reactive count `text`, an "Increment" `button`, a `Switch` (toggled through
/// the REAL pointer path so its spring genuinely animates), and a focusable
/// `text_field` (caret blinks).
fn build_inspected() -> WidgetApp {
    let count: Signal<u32> = Signal::new(0);
    let switch_value: Signal<bool> = Signal::new(false);

    let count_body = count.clone();
    let sw_body = switch_value.clone();
    let count_click = count.clone();
    WidgetApp::new_once(move || {
        let field = text_field(EditHistory::new(openapp_text::GapBuffer::new())).build();
        WidgetApp::root(
            column()
                .child(
                    container()
                        .background(Paint::Solid(PANEL_FILL))
                        .width(openapp_style::Dimension::Px(120.0))
                        .height(openapp_style::Dimension::Px(28.0)),
                )
                .child(openapp_widgets::text!("Count: {}", count_body.get()))
                .child({
                    let increment = button("Increment");
                    let count = count_click.clone();
                    increment
                        .clicked()
                        .listen(move |_| count.update(|c| *c += 1));
                    increment
                })
                .child(Switch::new(sw_body.clone()))
                .child(field),
        )
    })
}
fn inspected_switch_animating(h: &HeadlessHarness<WidgetApp>) -> bool {
    let id = h
        .app()
        .runtime(h.window_id())
        .and_then(|runtime| {
            runtime
                .find(openapp_platform::query::Query::type_name("Switch"))
                .first()
                .copied()
        })
        .expect("an inspected Switch is mounted");
    let runtime = h.app().runtime(h.window_id()).unwrap();
    let arena = runtime.arena();
    let sw = (arena.get(id).unwrap() as &dyn std::any::Any)
        .downcast_ref::<Switch>()
        .expect("the inspected Switch downcasts");
    sw.slide_animating_for_test()
}

/// `hi`'s pinned device scale factor (the `ScaleOverride` seam's read-back).
fn inspected_scale(h: &HeadlessHarness<WidgetApp>) -> f32 {
    h.app()
        .runtime(WindowId::MAIN)
        .expect("inspected MAIN runtime")
        .scale_factor()
}

// ─── DevTools window (hd) ────────────────────────────────────────────────────

/// The DevTools window's OWN identity beside the inspected `MAIN` (card
/// `w5-68`): `hd` is built as this window, so it never publishes into — or is
/// probed as — the inspected window (the retired shim ran both apps as `MAIN`).
const DEVTOOLS_RAW: u64 = 7;

fn devtools_window() -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(DEVTOOLS_RAW).expect("non-zero"))
}

fn is_devtools_window(window: WindowId) -> bool {
    window.raw().get() == DEVTOOLS_RAW
}

/// Mount a fresh `DevToolsRoot` at `size` through the production runtime path
/// and settle a couple of frames.
fn mount_devtools(size: Size) -> HeadlessHarness<WidgetApp> {
    let _ = install_devtools_with(DevToolsConfig::default());
    install_default_text_model_registry_factory();
    // After `install_devtools_with` (whose first run installs the production
    // predicate): the DevTools window of this two-harness topology is ours.
    let _ = openapp_widget::set_devtools_window_predicate(is_devtools_window);
    let root = openapp_widget::build_arena::paint_build(|| {
        DevToolsRoot::new_for_test(openapp_platform::WindowId::MAIN, devtools_window())
    });
    let app =
        openapp_devtools::in_instrument_palette(WidgetApp::new_as_once(devtools_window(), || {
            WidgetApp::root(root)
        }));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = size;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    let _ = h.tick();
    let _ = h.tick();
    h
}

/// Focus the DevToolsRoot so non-spatial KeyDowns route to it.
fn focus_root(h: &mut HeadlessHarness<WidgetApp>) {
    let window = h.window_id();
    let root = h
        .app()
        .runtime(window)
        .expect("the harness's runtime")
        .root()
        .expect("root mounted");
    h.app_mut()
        .runtime_mut(window)
        .expect("the harness's runtime")
        .set_focus(Some(root));
    let _ = h.tick();
}

/// Switch the DevTools rail to the Environment workspace (Cmd+Alt+4).
fn goto_environment(h: &mut HeadlessHarness<WidgetApp>) {
    focus_root(h);
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key: Key::Character("4".to_string()),
            modifiers: Modifiers::NONE
                .with_cmd(true)
                .with_alt(true)
                .with_accelerator(true),
            repeat: false,
        }
        .build(),
    );
    let _ = h.tick();
    let _ = h.tick();
    assert!(
        h.app()
            .runtime(h.window_id())
            .and_then(|runtime| runtime
                .find(openapp_platform::query::Query::type_name("EnvironmentPane"))
                .first()
                .copied())
            .is_some(),
        "du-05: Cmd+Alt+4 must mount the Environment workspace's EnvironmentPane"
    );
}

/// Drain `hd`'s own mount-time effect emissions (its default-state requests),
/// leaving the shared thread-local queue empty before the inspected harness is
/// built. `hd` self-applies its own defaults (cosmetic — DevTools panes paint
/// from their own palette, not the inspected theme); the point is only to empty
/// the queue so a later click's request is the ONLY thing `hi` drains.
fn quiesce_hd(hd: &mut HeadlessHarness<WidgetApp>) {
    {
        let __w606_frame_count: u64 = 2;
        let _ = hd.now();
        for _ in 0..__w606_frame_count {
            let _ = hd.tick();
        }
    };
}

/// Click the unique AX control announced as `label` in the DevTools window `hd`,
/// then let the inspected window `hi` apply the resulting bridge request.
///
/// The click is dispatched WITHOUT a trailing `hd` tick, then the tick order
/// covers both effect-flush timings so `hd` never self-applies the request:
///  - a control whose effect flushes DURING event dispatch (segmented controls)
///    has already enqueued its request → the FIRST `hi.tick()` applies it;
///  - a control whose effect is deferred to a flush (switches) enqueues on the
///    following `hd.tick()` — whose top-of-frame drain runs BEFORE the flush, so
///    the request survives — and the LAST `hi.tick()` applies it.
fn drive(hd: &mut HeadlessHarness<WidgetApp>, hi: &mut HeadlessHarness<WidgetApp>, label: &str) {
    let hit = hd
        .find(openapp_platform::query::Query::label(label))
        .unique_ax()
        .unwrap_or_else(|| panic!("du-05: the Environment pane must expose a `{label}` control"));
    let b = hit
        .bounds
        .unwrap_or_else(|| panic!("du-05: the `{label}` control must be laid out (has bounds)"));
    let center = Point::new(
        b.origin.x + b.size.width / 2.0,
        b.origin.y + b.size.height / 2.0,
    );
    let _ = hd.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: center,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .build(),
    );
    let _ = hd.dispatch_event(
        &openapp_platform::input_recipe::MouseUp {
            pos: center,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        }
        .build(),
    );
    {
        let __w606_frame_count: u64 = 2;
        let _ = hi.now();
        for _ in 0..__w606_frame_count {
            let _ = hi.tick();
        }
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = hd.now();
        for _ in 0..__w606_frame_count {
            let _ = hd.tick();
        }
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = hi.now();
        for _ in 0..__w606_frame_count {
            let _ = hi.tick();
        }
    };
}

fn dump(h: &mut HeadlessHarness<WidgetApp>, name: &str) {
    openapp_widgets_testkit::dump(h, &format!("devtools/du-05/{name}")).expect("scenario dump");
}

fn rgb(c: Color) -> [u8; 3] {
    [c.r(), c.g(), c.b()]
}

fn within(a: u8, b: u8, tol: u8) -> bool {
    (i32::from(a) - i32::from(b)).abs() <= i32::from(tol)
}

/// The inspected backdrop corner pixel (bottom-right clear-color territory).
fn inspected_corner(h: &mut HeadlessHarness<WidgetApp>) -> [u8; 4] {
    h.pixel_at_logical(WIN_INSPECTED.width - 4.0, WIN_INSPECTED.height - 4.0)
}

/// Reset process-global inspection state so each `#[test]` starts clean.
fn reset() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_style::accessibility"])
            .expect("reset after fixture teardown")
    };
    openapp_widget::clear_devtools_window_predicate();
    install_default_text_model_registry_factory();
}

// ─── (a) System theme segment → inspected backdrop pixel flips ───────────────
#[test]
fn du05_theme_segment_flips_inspected_backdrop() {
    on_main(|| {
        reset();
        let dark = rgb(Theme::dark().background);
        let light = rgb(Theme::light().background);

        let mut hd = mount_devtools(WIN_WIDE);
        goto_environment(&mut hd);
        quiesce_hd(&mut hd);

        let app = build_inspected();
        let mut hi = HeadlessHarness::new(app, WIN_INSPECTED);
        {
            let __w606_frame_count: u64 = 2;
            let _ = hi.now();
            for _ in 0..__w606_frame_count {
                let _ = hi.tick();
            }
        };

        // Baseline: the inspected backdrop starts light.
        let before = inspected_corner(&mut hi);
        assert!(
            within(before[0], light[0], 12)
                && within(before[1], light[1], 12)
                && within(before[2], light[2], 12),
            "du-05 (a) precondition: the inspected backdrop starts at the light surface; got {before:?}"
        );

        // Click "Dark" in the DevTools Environment pane → inspected backdrop dark.
        drive(&mut hd, &mut hi, "Dark");
        let after = inspected_corner(&mut hi);
        assert!(
            within(after[0], dark[0], 14)
                && within(after[1], dark[1], 14)
                && within(after[2], dark[2], 14),
            "du-05 (a): clicking the pane's Dark theme segment MUST repaint the inspected \
             backdrop to the dark surface {dark:?}; got {after:?}. AP#18: reverting the theme \
             effect leaves it light → RED."
        );

        // Click "Light" → back.
        drive(&mut hd, &mut hi, "Light");
        let back = inspected_corner(&mut hi);
        assert!(
            within(back[0], light[0], 14)
                && within(back[1], light[1], 14)
                && within(back[2], light[2], 14),
            "du-05 (a): clicking the pane's Light theme segment MUST repaint the inspected \
             backdrop back to the light surface {light:?}; got {back:?}"
        );
    });
}

// ─── (b) Reduce-motion switch → inspected Switch snaps (no spring) ───────────
#[test]
fn du05_reduce_motion_switch_snaps_inspected_switch() {
    on_main(|| {
        reset();
        let mut hd = mount_devtools(WIN_WIDE);
        goto_environment(&mut hd);
        quiesce_hd(&mut hd);

        let app = build_inspected();
        let mut hi = HeadlessHarness::new(app, WIN_INSPECTED);
        {
            let __w606_frame_count: u64 = 2;
            let _ = hi.now();
            for _ in 0..__w606_frame_count {
                let _ = hi.tick();
            }
        };

        let sw = hi
            .app()
            .runtime(hi.window_id())
            .and_then(|runtime| {
                runtime
                    .find(openapp_platform::query::Query::type_name("Switch"))
                    .first()
                    .copied()
            })
            .expect("inspected Switch");

        // Turn reduce-motion ON via the pane, apply it to the inspected app.
        drive(&mut hd, &mut hi, "Reduce motion");

        // Toggle the inspected Switch through the REAL pointer path (which starts
        // the spring via `animate_to`, where reduce-motion is honored): with the
        // pane's Reduce-motion switch ON it SNAPS, so it is not mid-slide.
        let _ = hi.click(sw);
        assert!(
            !inspected_switch_animating(&hi),
            "du-05 (b): with the pane's Reduce-motion switch ON, an inspected Switch toggled \
             through the pointer path MUST snap (no spring mid-slide). AP#18: reverting the \
             a11y-prefs effect leaves reduce-motion off → the click starts the spring → \
             `slide_animating` is true → RED."
        );
    });
}

// ─── (c) Occlusion switch → inspected frames stop publishing ────────────────
#[test]
fn du05_occlusion_switch_freezes_inspected_frames() {
    on_main(|| {
        reset();
        let mut hd = mount_devtools(WIN_WIDE);
        goto_environment(&mut hd);
        quiesce_hd(&mut hd);

        let app = build_inspected();
        let mut hi = HeadlessHarness::new(app, WIN_INSPECTED);
        {
            let __w606_frame_count: u64 = 2;
            let _ = hi.now();
            for _ in 0..__w606_frame_count {
                let _ = hi.tick();
            }
        };

        // Turn on frame reports + focus the field so a caret-blink timer is live.
        openapp_widget::devtools_bridge::request(
            openapp_widget::devtools_bridge::InspectRequest::FrameReports {
                window: WindowId::MAIN,
                enabled: true,
            },
        );
        let field = hi
            .app()
            .runtime(hi.window_id())
            .and_then(|runtime| {
                runtime
                    .find(openapp_platform::query::Query::type_name("TextField"))
                    .first()
                    .copied()
            })
            .expect("inspected TextField");
        let _ = hi.click(field);
        {
            let __w606_frame_count: u64 = 1;
            let _ = hi.now();
            for _ in 0..__w606_frame_count {
                let _ = hi.tick();
            }
        };

        // Occlude via the pane.
        drive(&mut hd, &mut hi, "Occlusion");
        let baseline = openapp_widget::devtools_bridge::frame_records().len();
        for _ in 0..6 {
            let _ = hi.advance_live(Duration::from_millis(100));
        }
        assert_eq!(
            openapp_widget::devtools_bridge::frame_records().len(),
            baseline,
            "du-05 (c): with the pane's Occlusion switch ON, the frozen inspected window must \
             publish NO new frame across 600 ms of live advance. AP#18: reverting the occlusion \
             effect keeps the blink painting → new records → RED."
        );

        // Reveal via the pane → frames resume.
        drive(&mut hd, &mut hi, "Occlusion");
        let resumed = openapp_widget::devtools_bridge::frame_records().len();
        let mut grew = false;
        for _ in 0..14 {
            let _ = hi.advance_live(Duration::from_millis(100));
            if openapp_widget::devtools_bridge::frame_records().len() > resumed {
                grew = true;
                break;
            }
        }
        assert!(
            grew,
            "du-05 (c): flipping the Occlusion switch back must resume inspected frames."
        );
    });
}

// ─── (d) Power-pause switch → inspected caret visibility is constant ────────
#[test]
fn du05_power_pause_switch_freezes_inspected_caret() {
    on_main(|| {
        reset();
        let mut hd = mount_devtools(WIN_WIDE);
        goto_environment(&mut hd);
        quiesce_hd(&mut hd);

        let app = build_inspected();
        let mut hi = HeadlessHarness::new(app, WIN_INSPECTED);
        {
            let __w606_frame_count: u64 = 2;
            let _ = hi.now();
            for _ in 0..__w606_frame_count {
                let _ = hi.tick();
            }
        };

        // Focus the field so a caret blink is live.
        let field = hi
            .app()
            .runtime(hi.window_id())
            .and_then(|runtime| {
                runtime
                    .find(openapp_platform::query::Query::type_name("TextField"))
                    .first()
                    .copied()
            })
            .expect("inspected TextField");
        let _ = hi.click(field);
        {
            let __w606_frame_count: u64 = 1;
            let _ = hi.now();
            for _ in 0..__w606_frame_count {
                let _ = hi.tick();
            }
        };

        // Precondition: the caret blink is LIVE — without pausing it toggles
        // within ~2 s. This is what makes the frozen leg below band-aid-immune:
        // the frozen window (0..20 = 2 s) is longer than one blink interval, so
        // if the power effect were reverted the caret WOULD toggle in it → RED.
        let start = hi.focused_caret_visible();
        assert!(
            start.is_some(),
            "du-05 (d) precondition: a focused caret must report visibility; got None"
        );
        let mut blinks_when_live = false;
        for _ in 0..20 {
            let _ = hi.advance_live(Duration::from_millis(100));
            if hi.focused_caret_visible() != start {
                blinks_when_live = true;
                break;
            }
        }
        assert!(
            blinks_when_live,
            "du-05 (d) precondition: the inspected caret must blink while running (else the \
             frozen assertion would be trivially true)"
        );

        // Pause power via the pane.
        drive(&mut hd, &mut hi, "Power pause");
        let frozen = hi.focused_caret_visible();
        let mut constant = true;
        for _ in 0..20 {
            let _ = hi.advance_live(Duration::from_millis(100));
            if hi.focused_caret_visible() != frozen {
                constant = false;
                break;
            }
        }
        assert!(
            constant,
            "du-05 (d): with the pane's Power-pause switch ON, the inspected caret visibility \
             MUST be constant across 2 s (> one blink interval). AP#18: reverting the power \
             effect keeps the blink toggling → RED."
        );

        // Resume via the pane → the blink toggles again.
        drive(&mut hd, &mut hi, "Power pause");
        let resume_base = hi.focused_caret_visible();
        let mut toggled = false;
        for _ in 0..20 {
            let _ = hi.advance_live(Duration::from_millis(100));
            if hi.focused_caret_visible() != resume_base {
                toggled = true;
                break;
            }
        }
        assert!(
            toggled,
            "du-05 (d): flipping Power-pause back must resume the inspected caret blink."
        );
    });
}

// ─── (e) Device-scale segment → inspected scale factor pinned ───────────────
#[test]
fn du05_scale_segment_pins_inspected_scale_factor() {
    on_main(|| {
        reset();
        let mut hd = mount_devtools(WIN_WIDE);
        goto_environment(&mut hd);
        quiesce_hd(&mut hd);

        let app = build_inspected();
        let mut hi = HeadlessHarness::new(app, WIN_INSPECTED);
        {
            let __w606_frame_count: u64 = 2;
            let _ = hi.now();
            for _ in 0..__w606_frame_count {
                let _ = hi.tick();
            }
        };

        assert!(
            (inspected_scale(&hi) - 1.0).abs() < f32::EPSILON,
            "du-05 (e) precondition: the inspected scale starts at 1.0; got {}",
            inspected_scale(&hi)
        );

        // Click "2x" in the pane → the inspected device scale pins to 2.0.
        drive(&mut hd, &mut hi, "2x");
        assert!(
            (inspected_scale(&hi) - 2.0).abs() < 0.01,
            "du-05 (e): clicking the pane's 2x device-scale segment MUST pin the inspected \
             window's device scale to 2.0 (ScaleOverride → set_headless_scale_factor); got {}. \
             AP#18: reverting the scale effect leaves it 1.0 → RED.",
            inspected_scale(&hi)
        );

        // Click "3x" → 3.0.
        drive(&mut hd, &mut hi, "3x");
        assert!(
            (inspected_scale(&hi) - 3.0).abs() < 0.01,
            "du-05 (e): the 3x segment must pin the inspected scale to 3.0; got {}",
            inspected_scale(&hi)
        );
    });
}

// ─── (m) Dumps of the Environment workspace (disarmed) ──────────────────────
#[test]
fn du05_environment_workspace_dumps() {
    on_main(|| {
        reset();
        let mut hd = mount_devtools(WIN_WIDE);
        goto_environment(&mut hd);
        quiesce_hd(&mut hd);
        {
            let __w606_frame_count: u64 = 1;
            let _ = hd.now();
            for _ in 0..__w606_frame_count {
                let _ = hd.tick();
            }
        };
        assert!(
            hd.app()
                .runtime(hd.window_id())
                .and_then(|runtime| runtime
                    .find(openapp_platform::query::Query::type_name("EnvironmentPane"))
                    .first()
                    .copied())
                .is_some(),
            "du-05 (m): the Environment workspace must mount the EnvironmentPane for the dump"
        );
        dump(&mut hd, "environment_1000x650");

        let mut hs = mount_devtools(WIN_SMALL);
        goto_environment(&mut hs);
        quiesce_hd(&mut hs);
        {
            let __w606_frame_count: u64 = 1;
            let _ = hs.now();
            for _ in 0..__w606_frame_count {
                let _ = hs.tick();
            }
        };
        dump(&mut hs, "environment_600x400");
    });
}

#[test]
fn environment_small_viewport_scroll_reaches_live_scale_control() {
    on_main(|| {
        reset();
        let mut hd = mount_devtools(WIN_SMALL);
        goto_environment(&mut hd);
        quiesce_hd(&mut hd);
        let pane = hd
            .widget_bounds(
                hd.app()
                    .runtime(hd.window_id())
                    .and_then(|runtime| {
                        runtime
                            .find(openapp_platform::query::Query::type_name("EnvironmentPane"))
                            .first()
                            .copied()
                    })
                    .unwrap(),
            )
            .unwrap();
        hd.dispatch_event(&UiEvent::Scroll {
            pos: Point::new(pane.origin.x + 30.0, pane.origin.y + 60.0),
            delta_x: 0.0,
            delta_y: 1000.0,
            modifiers: Modifiers::NONE,
            phase: openapp_platform::ScrollPhase::Moved,
        });
        {
            let __w606_frame_count: u64 = 2;
            let _ = hd.now();
            for _ in 0..__w606_frame_count {
                let _ = hd.tick();
            }
        };
        let control = hd
            .find(openapp_platform::query::Query::label("2x"))
            .unique_ax()
            .unwrap()
            .bounds
            .unwrap();
        assert!(
            control.origin.y >= pane.origin.y
                && control.origin.y + control.size.height <= pane.origin.y + pane.size.height,
            "scrolled control must be completely within its actual pane: {control:?} in {pane:?}"
        );
        let mut hi = HeadlessHarness::new(build_inspected(), WIN_INSPECTED);
        {
            let __w606_frame_count: u64 = 2;
            let _ = hi.now();
            for _ in 0..__w606_frame_count {
                let _ = hi.tick();
            }
        };
        drive(&mut hd, &mut hi, "2x");
        assert!(
            (inspected_scale(&hi) - 2.0).abs() < 0.01,
            "pointer hit coordinates must follow scroll and change the inspected scale"
        );
        dump(&mut hd, "environment_600x400_scrolled");
    });
}

/// Card `w7-15b` — the Environment pane's viewport keys are the engine's
/// (`ScrollViewport::keyboard()` on the shared pane declaration, applied when
/// a focused control in the pane and the pane leave the key `Ignored`):
/// PageDown scrolls one body
/// height, End reaches the end — the last control (the scale segment) fully
/// inside the pane — and Home returns to the top.
#[test]
fn environment_viewport_keys_scroll_through_the_engine() {
    on_main(|| {
        reset();
        let mut hd = mount_devtools(WIN_SMALL);
        goto_environment(&mut hd);
        quiesce_hd(&mut hd);
        let pane_id = hd
            .app()
            .runtime(hd.window_id())
            .and_then(|runtime| {
                runtime
                    .find(openapp_platform::query::Query::type_name("EnvironmentPane"))
                    .first()
                    .copied()
            })
            .expect("the EnvironmentPane is mounted");
        let pane = hd.widget_bounds(pane_id).expect("the pane is laid out");
        let window = hd.window_id();
        // The pane is not a focus stop: its controls are, and the keys a
        // focused control leaves reach the pane's viewport on the way out. A
        // Switch binds none of the viewport keys (a segmented control takes
        // Home / End for its own segments).
        let control_id = {
            let rt = hd.app().runtime(window).expect("the runtime");
            let arena = rt.arena();
            rt.descendants(pane_id)
                .into_iter()
                .find(|id| {
                    arena
                        .get(*id)
                        .is_some_and(|w| w.is_focusable() && w.type_name().ends_with("Switch"))
                })
                .expect("the pane has a Switch")
        };
        hd.app_mut()
            .runtime_mut(window)
            .expect("the runtime")
            .set_focus(Some(control_id));
        {
            let __w606_frame_count: u64 = 2;
            let _ = hd.now();
            for _ in 0..__w606_frame_count {
                let _ = hd.tick();
            }
        };
        let offset = |h: &HeadlessHarness<WidgetApp>| {
            h.app()
                .runtime(window)
                .expect("the runtime")
                .scroll_viewport_offset_for_test(pane_id)
                .expect("the pane declares a viewport")
                .y
        };
        let (viewport, content) = {
            let rt = hd.app().runtime(window).expect("the runtime");
            (
                rt.scroll_viewport_viewport_for_test(pane_id)
                    .expect("the pane's viewport")
                    .height,
                rt.scroll_viewport_content_for_test(pane_id)
                    .expect("the pane's content")
                    .height,
            )
        };
        assert!(
            content > viewport + 1.0,
            "precondition: the small window's pane overflows ({content} > {viewport})"
        );
        assert!(
            offset(&hd).abs() <= 0.5,
            "precondition: the pane starts at its top"
        );
        let key = |h: &mut HeadlessHarness<WidgetApp>, key: Key| {
            let r = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            r
        };
        let r = key(&mut hd, Key::PageDown);
        assert_eq!(
            r,
            openapp_widget::EventResult::Handled,
            "the engine takes the PageDown the focused control and the pane leave Ignored"
        );
        let expected = viewport.min(content - viewport);
        assert!(
            (offset(&hd) - expected).abs() <= 0.5,
            "PageDown scrolls one body height (clamped): {expected}; got {}",
            offset(&hd)
        );
        let _ = key(&mut hd, Key::End);
        assert!(
            (offset(&hd) - (content - viewport)).abs() <= 0.5,
            "End reaches the end ({}); got {}",
            content - viewport,
            offset(&hd)
        );
        let control = hd
            .find(openapp_platform::query::Query::label("2x"))
            .unique_ax()
            .expect("the scale segment")
            .bounds
            .expect("laid out");
        assert!(
            control.origin.y >= pane.origin.y
                && control.origin.y + control.size.height <= pane.origin.y + pane.size.height,
            "at the end the last control is completely within its pane: {control:?} in {pane:?}"
        );
        let _ = key(&mut hd, Key::Home);
        assert!(
            offset(&hd).abs() <= 0.5,
            "Home returns to the top; got {}",
            offset(&hd)
        );
    });
}

#[test]
fn environment_resize_retains_one_mounted_workspace() {
    on_main(|| {
        reset();
        let mut hd = mount_devtools(WIN_WIDE);
        goto_environment(&mut hd);
        quiesce_hd(&mut hd);
        let before = hd
            .app()
            .runtime(hd.window_id())
            .unwrap()
            .find(openapp_platform::query::Query::type_name("EnvironmentPane"));
        assert_eq!(before.len(), 1);
        hd.resize(WIN_SMALL);
        hd.tick_until_presented();
        let after = hd
            .app()
            .runtime(hd.window_id())
            .unwrap()
            .find(openapp_platform::query::Query::type_name("EnvironmentPane"));
        assert_eq!(after, before, "resizing must reorient the same pane");
        hd.resize(WIN_WIDE);
        hd.tick_until_presented();
        assert_eq!(
            hd.app()
                .runtime(hd.window_id())
                .unwrap()
                .find(openapp_platform::query::Query::type_name("EnvironmentPane")),
            before
        );
    });
}
