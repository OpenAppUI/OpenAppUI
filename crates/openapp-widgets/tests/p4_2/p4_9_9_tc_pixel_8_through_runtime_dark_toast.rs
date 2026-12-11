//! **P4.9.9 T12 (tc-pixel-8) — Toast through-runtime dark pin.**
//!
//! Split into its OWN test binary (one test per file, mirroring the
//! `seam_p4_2_0c_{findbar,menubar,scrollbar}_paint_body_samples_dark_theme.rs`
//! exemplars): Toast paints as a runtime OVERLAY producer whose slide-in is an
//! `Animated<f32>` signal. Co-locating it with the other tc-pixel-8 pins in
//! one binary let a prior test's `Runtime`/signal teardown invalidate the
//! toast queue's animated-signal slot on the shared `on_main` worker thread.
//! Isolating it keeps the signal runtime pristine for the toast's overlay
//! registration.
//!
//! # What this pins
//!
//! A `Toast::error(...)` mounted through the production overlay pass
//! (`WidgetApp::new(root).with_detached(openapp_widget::OverlayOrigin::Window, move || queue)` — the exact path
//! `examples/todo::build_app` uses) under a forced DARK host paints its pill
//! in that host theme's `error` role (`background_color_for_theme`). The pin
//! samples the settled pill on the RUNTIME-painted framebuffer, not a
//! `PaintCtx::new` shortcut.
//!
//! # AP#18 revert/mutation (load-bearing)
//!
//! theme-roles: the stock light and dark `error` are the same red, so the
//! cross-check is a BRANDED dark host (a different `error`): a toast that
//! ignored the host theme (a hardcoded red, a build-time read) paints the
//! same pill under both → RED.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::time::Duration;

use openapp_geo::{Size, WidgetId};
use openapp_paint::Color;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, WindowConfig, WindowId};
use openapp_signals::SignalScope;
use openapp_style::platform_bridge::force_system_theme_for_test;
use openapp_style::Theme;
use openapp_widget::{EventCtx, PaintCtx, Renderable, Widget, WidgetApp};
use openapp_widgets::{Toast, ToastQueue};

/// Predicate for a red pill fill (the stock dark `error` #FF8A80 and the
/// branded #F04060 both qualify: R high, R clearly above G AND B).
fn is_saturated_red(px: [u8; 4]) -> bool {
    let [r, g, b, a] = px;
    a > 200 && r > 200 && r.saturating_sub(g) > 100 && r.saturating_sub(b) > 100
}

/// Score favoring a fully-saturated INTERIOR pill pixel (R high, G/B low) over
/// an anti-aliased EDGE pixel.
fn saturated_red_interior_score(px: [u8; 4]) -> i32 {
    px[0] as i32 - px[1] as i32 - px[2] as i32
}

fn within(a: u8, b: u8, tol: u8) -> bool {
    a.abs_diff(b) <= tol
}

// SEAM-TEST-TAXONOMY: kind=mechanism-witness; cell=tc-pixel-8 × D2 × L5; mechanism=Toast Error pill fill resolves the host theme's error role through the production overlay paint pass (WidgetApp::with_overlay); SEAM-WITNESS-REVERT-ENV=replace-theme-error-with-a-literal
/// **T12 — toast through-runtime dark pin (Error pill fill).**
#[test]
fn tc_pixel_8_through_runtime_dark_toast() {
    common::on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let sample = |theme: Theme| -> [u8; 4] {
                let queue = ToastQueue::new();
                queue.push(Toast::error("Disk full"));
                toast_pill_sample(theme, queue)
            };
            let mut branded = Theme::dark();
            branded.error = Color::rgb(0xF0, 0x40, 0x60);
            let dark = sample(Theme::dark());
            let brand = sample(branded.clone());

            let tol = 8u8;
            for (host, got, want) in [
                ("stock dark", dark, Theme::dark().error),
                ("branded dark", brand, branded.error),
            ] {
                assert!(
                    within(got[0], want.r(), tol)
                        && within(got[1], want.g(), tol)
                        && within(got[2], want.b(), tol),
                    "[P4.9.9 tc-pixel-8] Toast Error: under a forced {host} host the \
                     pill MUST fill that theme's `error` role {want:?} through the \
                     production overlay paint pass. Got #{:02X}{:02X}{:02X} (tol \
                     {tol}). AP#18: a toast that ignores the host theme paints one \
                     red under both hosts → RED. (`background_color_for_theme` \
                     Error arm.)",
                    got[0],
                    got[1],
                    got[2]
                );
            }
        });
    });
}

// ── Stub root: the Toast paints as a runtime overlay (post-subtree), so the
//    root content is irrelevant to the sampled pill. ──────────────────────
struct StubRoot;
impl Renderable for StubRoot {
    fn paint(
        &self,
        _c: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for StubRoot {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _c: &mut EventCtx<'_>,
        _e: &openapp_platform::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_platform::EventResult {
        openapp_platform::EventResult::Ignored
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn type_name(&self) -> &'static str {
        "StubRoot"
    }
}

/// Mount a stub root + the toast queue overlay through the production runtime
/// path under `theme`, deterministically settle the slide-in, and return a
/// fully-saturated interior pixel of the Error pill. Mirrors
/// `WidgetApp::new(root).with_detached(openapp_widget::OverlayOrigin::Window, move || queue)`.
fn toast_pill_sample(theme: Theme, queue: ToastQueue) -> [u8; 4] {
    // Toast pill is 320 wide; viewport wide enough that the settled pill is
    // fully visible (target_x = vw - 320 - 16 >= 0).
    let toast_viewport = Size {
        width: 520.0,
        height: 220.0,
    };

    // The forced host installs the FULL theme (a branded `error` included).
    #[allow(unused_variables)]
    let theme_guard = force_system_theme_for_test(theme);
    let mut app = {
        let detached_app = WidgetApp::new(|| WidgetApp::root(StubRoot));
        let receiving_window = detached_app.primary_window();
        detached_app.with_detached(
            receiving_window,
            openapp_widget::OverlayOrigin::Window,
            move || queue,
        )
    };
    let main_handle = empty_window_handle_for_test_support(WindowId::MAIN);
    let cfg = WindowConfig::default().title("p4-9-9-toast-dark");
    app.window_created(WindowId::MAIN, &cfg, &main_handle);

    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = toast_viewport;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    // Frame 1 settles the theme-signal effect flush + captures the viewport
    // into the queue; frame 2 paints with the dark cascade resolved.
    {
        let __w606_frame_count: u64 = 2;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
    // DETERMINISTICALLY advance the 200ms EaseOut slide-in to its resting
    // target_x — the slide is wall-clock-time-based, so `tick_n` alone is
    // timing-flaky (the pill starts fully off-screen at x = vw).
    // `advance_animations` is the same settle hook the `seam_p4_21_d9_1_toast`
    // resting-position probe uses.
    {
        let runtime = harness
            .app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime");
        let _ = runtime.advance_animations(Duration::from_millis(250));
    }
    {
        let __w606_frame_count: u64 = 2;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };

    // Scan the settled framebuffer for the saturated-red Error pill; pick a
    // fully-saturated INTERIOR pixel (max `r - g - b`) clear of AA edges.
    let (w, h) = harness.physical_size();
    let rgba = harness.framebuffer_rgba();
    let row = (w as usize) * 4;
    let mut best: Option<(i32, [u8; 4])> = None;
    for y in 0..h as usize {
        for x in 0..w as usize {
            let o = y * row + x * 4;
            let px = [rgba[o], rgba[o + 1], rgba[o + 2], rgba[o + 3]];
            if is_saturated_red(px) {
                let s = saturated_red_interior_score(px);
                if best.map(|(bs, _)| s > bs).unwrap_or(true) {
                    best = Some((s, px));
                }
            }
        }
    }
    best.map(|(_, px)| px).unwrap_or_else(|| {
        panic!(
            "Toast Error: a saturated-red pill fill (the `error` role) MUST be \
             present in the runtime framebuffer — if absent the toast did not paint \
             through the production overlay pass (WidgetApp::with_overlay)"
        )
    })
}
