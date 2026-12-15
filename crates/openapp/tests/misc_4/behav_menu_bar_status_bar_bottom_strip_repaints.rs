//! **G7 adjudication (app level) — a `with_menu_bar` app with a bottom
//! status bar must repaint the status bar under the engaged partial-repaint
//! path when its state changes.**
//!
//! # The claim under test
//!
//! "Any app with `with_menu_bar` + a status bar silently loses its bottom
//! strip — layout is correct, paint just never comes." The suspected
//! mechanism: the menu-bar branch of `Runtime::layout` shifts the user
//! tree down 28px, and some seam in the damage path drops the window's
//! bottom 28px band from the partial-repaint clip.
//!
//! The sibling runtime-level witness
//! (`openapp-widget/tests/damage_menu_bar_bottom_strip_partial_repaint_inprocess.rs`)
//! drives `Runtime::{layout,paint}` directly. THIS witness drives the full
//! production stack the claim names: umbrella `WidgetApp` +
//! `.with_menu_bar(def)` + a real `column` body with a signal-recolored
//! bottom status bar, through `HeadlessHarness` steady frames (arm-once
//! full-clear fidelity — steady frames honestly persist, so a dropped
//! damage band WOULD leave the strip stale).
//!
//! # The assertion
//!
//! After warmup (partial repaint engaged, menu bar registered, status bar
//! showing color 1 in the WINDOW's bottom strip), a `Signal<Color>` write
//! recolors ONLY the status bar background. The next steady frame must
//! NOT full-clear (vacuity guard — a full clear would repaint everything
//! and mask the bug) and the bottom-strip probe pixel must show the NEW
//! color. If the damage clip drops the bottom band, the probe stays stale
//! and this goes RED with the G7 diagnosis.

#![deny(unsafe_code)]

use openapp::Styled;
use std::sync::Mutex;

use openapp::{
    column, container, spacer, Color, MaybeSignal, MenuDef, Paint, Signal, Sizable, WidgetApp,
};
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::WindowId;
use openapp_platform_services::menu::registry;

// ── Env-var critical-section lock (RULE 4) ────────────────────────────
static ENV_LOCK: Mutex<()> = Mutex::new(());
const ENV_FLAG: &str = "OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT";

// ── Singleton main-thread worker (signal thread-affinity) ─────────────

use openapp_test_worker::on_main;

/// Status-bar height (the "bottom strip" — deliberately ≤ the 28px
/// menu-bar shift so the whole bar sits inside the suspected dropped band).
const STATUS_H: f32 = 24.0;

const STATUS_COLOR_1: Color = Color::rgba(0x20, 0x40, 0xE0, 0xFF);
const STATUS_COLOR_2: Color = Color::rgba(0xE0, 0x40, 0x20, 0xFF);

/// WINDOW-coord (logical) probe inside the status bar: window is 800×600,
/// status bar spans y ∈ [576, 600] (bottom strip). Probe its center.
const PROBE: (f32, f32) = (400.0, 588.0);

fn rgb_within(a: [u8; 4], want: Color, tol: u8) -> bool {
    a[0].abs_diff(want.r()) <= tol
        && a[1].abs_diff(want.g()) <= tol
        && a[2].abs_diff(want.b()) <= tol
}

// SEAM-TEST-TAXONOMY: cell=D1×L8; kind=behavioral-witness; mechanism=with_menu_bar-app-bottom-status-bar-recolor-repaints-under-engaged-partial-path
#[test]
#[allow(unsafe_code)]
fn menu_bar_app_bottom_status_bar_repaints_on_state_change() {
    on_main(|| {
        let _guard = ENV_LOCK.lock().expect("env lock poisoned");
        let saved = std::env::var(ENV_FLAG).ok();
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "1") };

        let result = std::panic::catch_unwind(|| {
            let status_color = Signal::new(STATUS_COLOR_1);
            let bg_signal = status_color.clone();
            let bg = MaybeSignal::computed(move || Paint::Solid(bg_signal.get()));
            // Body: content fills, status bar pinned to the bottom strip.
            // Column under the menu-bar-shifted tight root constraints
            // solves at 800×572 anchored at (0, 28); the status bar's
            // WINDOW rect is [576, 600] — the bottom strip of the window.
            let body = || {
                WidgetApp::root(
                    column().child(spacer()).child(
                        container()
                            .background(bg)
                            .width(DEFAULT_SIZE.width)
                            .height(STATUS_H),
                    ),
                )
            };
            let app = WidgetApp::new_once(body).with_menu_bar(MenuDef::new("File", Vec::new()));
            let mut harness = {
                let __w606_mount_app = app;
                let __w606_mount_size = DEFAULT_SIZE;
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            {
                let __w606_frame_count: u64 = 3;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };

            // Vacuity guards: the production menu bar actually registered
            // (so layout took the 28px-shift branch) and partial repaint is
            // genuinely engaged (so a dropped damage band would be visible).
            assert!(
                registry::get_menu_bar(WindowId::MAIN).is_some(),
                "fixture guard: with_menu_bar must register the in-canvas menu bar for MAIN"
            );
            assert!(
                harness.partial_repaint_engaged(),
                "fixture guard: partial repaint must be engaged for this witness to bite"
            );
            let baseline = harness.pixel_at_logical(PROBE.0, PROBE.1);
            assert!(
                rgb_within(baseline, STATUS_COLOR_1, 3),
                "fixture guard: the status bar must render color 1 in the window's bottom \
                 strip after warmup (menu-bar shift applied, strip at y ∈ [{}, {}]); got \
                 {baseline:?} at {PROBE:?}. If this shows the window background, the strip \
                 was pushed off-window or never painted — layout-level, not the G7 damage claim.",
                DEFAULT_SIZE.height - STATUS_H,
                DEFAULT_SIZE.height,
            );
            // The localized change: recolor ONLY the status bar background.
            status_color.set(STATUS_COLOR_2);
            {
                let __w606_frame_count: u64 = 2;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };

            // Vacuity guard: the recolor frames must be steady partial
            // frames, NOT full-clear frames (a full clear repaints
            // everything and would mask a dropped damage band).
            assert!(
                !harness.last_frame_was_full_clear(),
                "vacuity guard: the post-recolor frame full-cleared — the partial path \
                 was not exercised, the witness cannot adjudicate G7"
            );

            // THE G7 assertion: the bottom-strip probe shows the NEW color.
            let after = harness.pixel_at_logical(PROBE.0, PROBE.1);
            assert!(
                rgb_within(after, STATUS_COLOR_2, 3),
                "G7 REPRODUCED: the with_menu_bar app's bottom status bar did NOT repaint \
                 after its color signal changed — probe {PROBE:?} shows {after:?} (stale = \
                 color 1 {:?}, expected new = color 2 {:?}). The partial-repaint damage \
                 clip dropped the window's bottom strip.",
                [STATUS_COLOR_1.r(), STATUS_COLOR_1.g(), STATUS_COLOR_1.b()],
                [STATUS_COLOR_2.r(), STATUS_COLOR_2.g(), STATUS_COLOR_2.b()],
            );
        });

        match saved {
            // SAFETY: nextest process-per-test; no concurrent env readers
            Some(v) => unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, v) },
            // SAFETY: nextest process-per-test; no concurrent env readers
            None => unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) },
        }
        if let Err(panic) = result {
            std::panic::resume_unwind(panic);
        }
    });
}
