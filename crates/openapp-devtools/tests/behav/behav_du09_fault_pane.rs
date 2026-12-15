//! du-09 — the DevTools **Fault** pane + the LIVE fault seams (the owed third
//! of du-05): fault injection driven INTO the live inspected window through the
//! du-01 inspection bridge.
//!
//! OBSERVABLE (the genuine downstream effect each fault must produce in the
//! LIVE inspected app's FRAME — never a bridge setter or a counter):
//!
//!  (f) `SwallowDamageNext` armed, then the window is dirtied → the next frame
//!      record's `damage` is EMPTY and the framebuffer is byte-identical (the
//!      stale pixels), while the window STAYS dirty; the frame after paints the
//!      change (self-heal).
//!  (g) `ForceFullClearNext` → the next record's `full_clear == true` and its
//!      `damage == [viewport]` (one full-window rect).
//!  (h) `DropFrames(3)` → three ticks produce NO new frame record while the
//!      dirtied change is withheld; the 4th paints it (self-heal).
//!  (i) `SlowPaint(30ms)` → the next record's `duration >= 30 ms`; `None` →
//!      back under 5 ms.
//!  (j) `DelayAsync(200ms)` → a posted main-thread completion is WITHHELD for
//!      >= 200 ms of REAL wall-clock time, then applies (bounded wait via
//!      `run_until`, no sleeps in the test body).
//!  (k) `StaleScaleNext(1.5×)` → the next frame's device scale is the STALE 1.5
//!      (the INVARIANT the seam produces, read back as `runtime.scale_factor()`
//!      per "pin the invariant, not derived geometry"); the frame after is the
//!      real 1.0.
//!  (l) the Fault pane's ARMED banner paints the `WARN` token while ANY knob is
//!      armed and the status-bar armed chip lights; clicking "Disarm all" clears
//!      the banner and returns `armed_faults()` to its default.
//!  (m) dumps of the Environment workspace (disarmed AND armed) at 1000×650 /
//!      600×400 to `OPENAPP_DUMP_DIR/devtools/du-09/` (the one dump policy), looked at by the maker.
//!
//! RED before du-09 lands: the `Fault` bridge variant applies NOTHING to the
//! inspected frame (arms f–k assert the un-perturbed frame), and the Environment
//! workspace RIGHT slot is a placeholder (arm l's banner + "Disarm all" control
//! are absent). GREEN through the runtime-side fault seams + the `FaultPane`.
//! AP#18: reverting the runtime fault consumption (keeping this witness) re-REDs
//! every frame arm at its genuine downstream (damage is non-empty, the frame is
//! present, the scale is real, the completion is not withheld).
//!
//! DO NOT delete this file. DO NOT `#[ignore]`. DO NOT weaken/invert an
//! assertion. Registry: docs/build/devtools-upgrade/INDEX.md.

#![forbid(unsafe_code)]
#![cfg(all(feature = "devtools", feature = "widget-body"))]

use std::time::{Duration, Instant};

use openapp_devtools::{install_devtools_with, DevToolsConfig, DevToolsRoot};
use openapp_geo::{Point, Size};
use openapp_paint::{Color, Paint};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::App;
use openapp_platform::{Key, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::Signal;
use openapp_text::install_default_text_model_registry_factory;
use openapp_widget::devtools_bridge::{self, FaultRequest, InspectRequest};
use openapp_widget::{Sizable, Styled, WidgetApp};
use openapp_widgets::{column, container};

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

/// A distinctive static container fill (dump legibility).
const PANEL_FILL: Color = Color::rgb(0x30, 0x60, 0xC0);

// ─── Inspected app ──────────────────────────────────────────────────────────

/// The reactive handles a fault witness drives the inspected app through.
struct InspectedFx {
    /// A count bound to a reactive `text`; `set` dirties the window.
    count: Signal<u32>,
}

/// Build the inspected `WidgetApp`: a static-fill container (dump legibility) +
/// a reactive count `text` (dirtied by `fx.count`). No focused caret — the
/// frame arms read the frame record / framebuffer / scale, so a blinking caret
/// would only add non-determinism.
fn build_inspected() -> (WidgetApp, InspectedFx) {
    let count: Signal<u32> = Signal::new(0);
    let count_body = count.clone();
    let app = WidgetApp::new_once(move || {
        WidgetApp::root(
            column()
                .child(
                    container()
                        .background(Paint::Solid(PANEL_FILL))
                        .width(openapp_style::Dimension::Px(180.0))
                        .height(openapp_style::Dimension::Px(60.0)),
                )
                .child(openapp_widgets::text!("Count: {}", count_body.get())),
        )
    });
    (app, InspectedFx { count })
}

/// Enable the du-01 frame-report demand + settle a couple of frames.
fn mount_inspected() -> (HeadlessHarness<WidgetApp>, InspectedFx) {
    let (app, fx) = build_inspected();
    let mut h = HeadlessHarness::new(app, WIN_INSPECTED);
    let _ = install_devtools_with(DevToolsConfig::default());
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    devtools_bridge::request(InspectRequest::FrameReports {
        window: WindowId::MAIN,
        enabled: true,
    });
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    (h, fx)
}

/// The inspected MAIN runtime's live device scale (the `StaleScaleNext`
/// read-back INVARIANT).
fn inspected_scale(h: &HeadlessHarness<WidgetApp>) -> f32 {
    h.app()
        .runtime(WindowId::MAIN)
        .expect("inspected MAIN runtime")
        .scale_factor()
}

/// Whether the inspected MAIN window still owes a repaint (its arena holds a
/// dirty widget) — the "stays dirty" half of the swallow / drop self-heal.
fn inspected_dirty(h: &HeadlessHarness<WidgetApp>) -> bool {
    h.app()
        .runtime(WindowId::MAIN)
        .expect("inspected MAIN runtime")
        .needs_redraw()
}

/// The most recently published frame record's damage rects.
fn last_record_damage() -> Vec<openapp_geo::Rect> {
    devtools_bridge::frame_records()
        .last()
        .map(|r| r.report.damage.clone())
        .unwrap_or_default()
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
    // Release any async hold a prior arm left engaged.
    openapp_async::set_main_thread_drain_hold(false);
    devtools_bridge::request(InspectRequest::Fault {
        window: WindowId::MAIN,
        fault: FaultRequest::DisarmAll,
    });
}

fn arm(fault: FaultRequest) {
    devtools_bridge::request(InspectRequest::Fault {
        window: WindowId::MAIN,
        fault,
    });
}

// ─── (f) Swallow damage → empty record damage + stale pixels + self-heal ─────
#[test]
fn du09_swallow_damage_stales_then_heals() {
    on_main(|| {
        reset();
        let (mut h, fx) = mount_inspected();

        // Settle to a clean baseline (no owed paint) and capture the framebuffer.
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let fb0 = h.framebuffer_rgba();

        // Arm swallow, then dirty the window: the frame that renders the change
        // swallows its damage.
        arm(FaultRequest::SwallowDamageNext);
        fx.count.set(1);
        let _ = h.tick();

        let damage = last_record_damage();
        assert!(
            damage.is_empty(),
            "du-09 (f): a swallowed frame must record EMPTY damage; got {damage:?}. \
             AP#18: reverting the runtime swallow leaves the real text damage → RED."
        );
        assert_eq!(
            h.framebuffer_rgba(),
            fb0,
            "du-09 (f): a swallowed frame must paint NOTHING (the window shows the \
             stale prior-frame pixels)"
        );
        assert!(
            inspected_dirty(&h),
            "du-09 (f): a swallowed frame must PRESERVE the dirty bit so a later frame heals"
        );

        // The next frame self-heals: real damage, painted change.
        let _ = h.tick();
        assert!(
            !last_record_damage().is_empty(),
            "du-09 (f): the frame AFTER a swallow must re-compute the real damage and paint it"
        );
        assert_ne!(
            h.framebuffer_rgba(),
            fb0,
            "du-09 (f): the self-heal frame must actually change pixels (Count 0 → 1)"
        );
    });
}

// ─── (g) Force full clear → full_clear + [viewport] damage ───────────────────
#[test]
fn du09_force_full_clear_reports_full_viewport() {
    on_main(|| {
        reset();
        let (mut h, _fx) = mount_inspected();
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        arm(FaultRequest::ForceFullClearNext);
        let _ = h.tick();

        let record = devtools_bridge::frame_records()
            .last()
            .cloned()
            .expect("du-09 (g): a frame record was published");
        assert!(
            record.report.full_clear,
            "du-09 (g): a forced-full-clear frame's record must carry full_clear == true. \
             AP#18: reverting the runtime full-clear fault leaves it false → RED."
        );
        assert_eq!(
            record.report.damage.len(),
            1,
            "du-09 (g): a forced-full-clear frame must record a SINGLE full-viewport damage \
             rect; got {:?}",
            record.report.damage
        );
        let d = record.report.damage[0];
        assert!(
            d.size.width >= WIN_INSPECTED.width - 1.0
                && d.size.height >= WIN_INSPECTED.height - 1.0,
            "du-09 (g): the forced full-clear damage rect must span the viewport; got {d:?}"
        );
    });
}

// ─── (h) Drop 3 → three frames withhold the present, the 4th heals ───────────
#[test]
fn du09_drop_frames_withholds_present_then_heals() {
    on_main(|| {
        reset();
        let (mut h, fx) = mount_inspected();
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let fb0 = h.framebuffer_rgba();

        // Arm three dropped frames, then dirty the window.
        arm(FaultRequest::DropFrames(3));
        fx.count.set(7);

        let base = devtools_bridge::frame_records().len();
        // Frames 1-3: dropped — no new present (no new record) and the change is
        // WITHHELD (the framebuffer keeps its stale pixels). A dropped frame
        // skips the whole tick, so the pending change is neither painted nor
        // discarded.
        for i in 1..=3 {
            let _ = h.tick();
            assert_eq!(
                devtools_bridge::frame_records().len(),
                base,
                "du-09 (h): dropped frame {i} must publish NO new record"
            );
            assert_eq!(
                h.framebuffer_rgba(),
                fb0,
                "du-09 (h): dropped frame {i} must withhold the present (stale pixels)"
            );
        }

        // Frame 4: PRESENTS the withheld change — which proves the window stayed
        // dirty across the three drops (a discarded change would leave the 4th
        // frame identical to fb0).
        let _ = h.tick();
        assert_eq!(
            devtools_bridge::frame_records().len(),
            base + 1,
            "du-09 (h): the 4th frame must present (one new record). AP#18: reverting the \
             runtime drop-frames fault presents all 4 → RED at the earlier counts."
        );
        assert_ne!(
            h.framebuffer_rgba(),
            fb0,
            "du-09 (h): the 4th frame must paint the withheld change (Count 0 → 7), proving \
             the window stayed dirty across the three dropped frames"
        );
    });
}

// ─── (i) Slow paint → the record's real duration carries the stall ───────────
#[test]
fn du09_slow_paint_lengthens_frame_duration() {
    on_main(|| {
        reset();
        let (mut h, fx) = mount_inspected();
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        arm(FaultRequest::SlowPaint(Some(Duration::from_millis(30))));
        fx.count.set(2);
        let _ = h.tick();
        let slow = devtools_bridge::frame_records()
            .last()
            .cloned()
            .expect("du-09 (i): a slow frame record was published");
        assert!(
            slow.duration >= Duration::from_millis(30),
            "du-09 (i): a slow-paint frame's measured duration must be >= 30 ms; got {:?}. \
             AP#18: reverting the runtime stall drops it far below 30 ms → RED.",
            slow.duration
        );

        // Release the stall → back to a fast frame.
        arm(FaultRequest::SlowPaint(None));
        fx.count.set(3);
        let _ = h.tick();
        let fast = devtools_bridge::frame_records()
            .last()
            .cloned()
            .expect("du-09 (i): a fast frame record was published");
        assert!(
            fast.duration < Duration::from_millis(5),
            "du-09 (i): releasing slow-paint must return the frame under 5 ms; got {:?}",
            fast.duration
        );
    });
}

// ─── (j) Delay async → a posted completion is withheld for real wall time ────
#[test]
fn du09_delay_async_withholds_main_thread_completion() {
    on_main(|| {
        reset();
        let (mut h, _fx) = mount_inspected();
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // A real main-thread proxy so `main_thread_post` has somewhere to land.
        openapp_async::install_spawner(openapp_async::noop_spawner());
        let flipped = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let f2 = flipped.clone();
        openapp_async::main_thread_post(move || {
            f2.store(true, std::sync::atomic::Ordering::SeqCst);
        });

        // Arm a 200 ms wall-clock hold, applied on this tick.
        arm(FaultRequest::DelayAsync(Some(Duration::from_millis(200))));
        let _ = h.tick();
        assert!(
            !flipped.load(std::sync::atomic::Ordering::SeqCst),
            "du-09 (j): the posted completion must NOT run while the async drain is held"
        );

        // Drive frames (draining the held queue each iteration) until the real
        // platform timer releases the hold and the completion applies.
        let start = Instant::now();
        // This fault deliberately waits on real IO: drive its frames
        // explicitly and park on the existing notifier.
        let notifier = h
            .app_mut()
            .main_thread_notifier()
            .expect("fault completion notifier");
        let mut iters = 0;
        while !flipped.load(std::sync::atomic::Ordering::SeqCst) {
            let receiving = h.window_id();
            h.app_mut().drain_main_thread(receiving).machinery();
            h.advance(Duration::from_millis(16));
            iters += 1;
            if flipped.load(std::sync::atomic::Ordering::SeqCst) {
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(3),
                "du-09 (j): real fault timer never released"
            );
            // Park up to 2 ms on the settle latch unless a post already arrived; either way consume it.
            let _ = notifier.wait_for_post(Duration::from_millis(2));
        }
        h.tick_until_idle();
        let elapsed = start.elapsed();
        assert!(
            elapsed >= Duration::from_millis(200),
            "du-09 (j): the completion must be withheld for >= 200 ms of REAL time; applied \
             after {elapsed:?} ({iters} iters). AP#18: reverting the drain-hold applies it at once → RED."
        );
    });
}

// ─── (k) Stale scale → one stale frame, then the real scale ──────────────────
#[test]
fn du09_stale_scale_lasts_exactly_one_frame() {
    on_main(|| {
        reset();
        let (mut h, fx) = mount_inspected();
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let real = inspected_scale(&h);
        let stale = real * 1.5;

        arm(FaultRequest::StaleScaleNext(stale));
        fx.count.set(4);
        let _ = h.tick();
        assert!(
            (inspected_scale(&h) - stale).abs() < 1e-3,
            "du-09 (k): the stale-scale frame must paint at the stale scale {stale}; got {}. \
             AP#18: reverting the runtime stale pin leaves it {real} → RED.",
            inspected_scale(&h)
        );

        let _ = h.tick();
        assert!(
            (inspected_scale(&h) - real).abs() < 1e-3,
            "du-09 (k): the frame AFTER a stale pin must restore the real scale {real}; got {}",
            inspected_scale(&h)
        );
    });
}

// ─── DevTools window (hd) helpers for the pane arm (l) + dumps (m) ───────────

fn mount_devtools(size: Size) -> HeadlessHarness<WidgetApp> {
    let _ = install_devtools_with(DevToolsConfig::default());
    install_default_text_model_registry_factory();
    let root = openapp_widget::build_arena::paint_build(|| {
        DevToolsRoot::new_for_test(
            openapp_platform::WindowId::MAIN,
            openapp_platform::WindowId::MAIN,
        )
    });
    let app =
        openapp_devtools::in_instrument_palette(WidgetApp::new_once(|| WidgetApp::root(root)));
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

fn focus_root(h: &mut HeadlessHarness<WidgetApp>) {
    let root = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .root()
        .expect("root mounted");
    h.app_mut()
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime")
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
}

fn dump(h: &mut HeadlessHarness<WidgetApp>, name: &str) {
    openapp_widgets_testkit::dump(h, &format!("devtools/du-09/{name}")).expect("scenario dump");
}

// ─── (l) ARMED banner + status chip; "Disarm all" clears it ──────────────────
#[test]
fn du09_armed_banner_and_disarm_all() {
    on_main(|| {
        reset();
        let mut hd = mount_devtools(WIN_WIDE);
        goto_environment(&mut hd);
        // The Fault pane must be mounted in the Environment workspace RIGHT slot.
        assert!(
            hd.app()
                .runtime(hd.window_id())
                .and_then(|runtime| runtime
                    .find(openapp_platform::query::Query::type_name("FaultPane"))
                    .first()
                    .copied())
                .is_some(),
            "du-09 (l): the Environment workspace must mount the FaultPane (RIGHT slot)"
        );

        // Disarmed baseline: no WARN token anywhere (no ARMED banner, no chip).
        assert!(
            !devtools_bridge::armed_faults().is_armed(),
            "du-09 (l) precondition: no fault is armed at start"
        );
        assert!(
            !has_warn_pixel(&mut hd),
            "du-09 (l) precondition: no WARN (ARMED) pixel paints while disarmed"
        );

        // Arm a PERSISTENT fault through the bridge (the pane's own Slow-paint
        // slider emits the same request; a persistent knob so a repaint of the
        // DevTools window does not consume it — the single-window shell shares
        // WindowId::MAIN between the inspected app and the DevTools window).
        arm(FaultRequest::SlowPaint(Some(Duration::from_millis(20))));
        {
            let __w606_frame_count: u64 = 2;
            let _ = hd.now();
            for _ in 0..__w606_frame_count {
                let _ = hd.tick();
            }
        };
        assert!(
            devtools_bridge::armed_faults().is_armed(),
            "du-09 (l): arming a fault must make armed_faults() non-default"
        );

        assert!(
            has_warn_pixel(&mut hd),
            "du-09 (l): the ARMED banner + status-bar armed chip must paint the WARN token \
             while a fault is armed. AP#18: reverting the banner/chip arming leaves no WARN → RED."
        );

        // Click "Disarm all" → the armed set returns to default and the WARN
        // token is gone.
        {
            let __w606_input_0 = &mut hd;
            let __w606_input_1 = "Disarm all";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let label: &str = __w606_input_1;

            let hit = h
                .find(openapp_platform::query::Query::label(label))
                .unique_ax()
                .unwrap_or_else(|| panic!("du-09: the Fault pane must expose a `{label}` control"));
            let b = hit
                .bounds
                .unwrap_or_else(|| panic!("du-09: the `{label}` control must be laid out"));
            let center = Point::new(
                b.origin.x + b.size.width / 2.0,
                b.origin.y + b.size.height / 2.0,
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: center,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: center,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            let _ = h.tick();
            let _ = h.tick();
        };
        assert!(
            !devtools_bridge::armed_faults().is_armed(),
            "du-09 (l): clicking Disarm all must clear every armed fault. AP#18: reverting the \
             Disarm-all effect leaves it armed → RED."
        );
        {
            let __w606_frame_count: u64 = 1;
            let _ = hd.now();
            for _ in 0..__w606_frame_count {
                let _ = hd.tick();
            }
        };
        assert!(
            !has_warn_pixel(&mut hd),
            "du-09 (l): after Disarm all the WARN banner + chip must be gone"
        );
    });
}

/// Whether the DevTools window paints ANY `WARN` (amber) pixel — the ARMED
/// banner + the status-bar armed chip are the only WARN fills in the chrome, so
/// this is the "armed indicator visible" oracle.
fn has_warn_pixel(h: &mut HeadlessHarness<WidgetApp>) -> bool {
    // dp::WARN = 0xF5B14CFF.
    let (wr, wg, wb) = (0xF5u8, 0xB1u8, 0x4Cu8);
    let fb = h.framebuffer_rgba();
    fb.chunks_exact(4).any(|px| {
        (i32::from(px[0]) - i32::from(wr)).abs() <= 6
            && (i32::from(px[1]) - i32::from(wg)).abs() <= 6
            && (i32::from(px[2]) - i32::from(wb)).abs() <= 6
    })
}

// ─── (m) Dumps — Environment workspace disarmed AND armed, both sizes ─────────
#[test]
fn du09_dumps_environment_workspace() {
    on_main(|| {
        reset();
        // Disarmed.
        let mut wide = mount_devtools(WIN_WIDE);
        goto_environment(&mut wide);
        dump(&mut wide, "environment_disarmed_1000x650");
        let mut small = mount_devtools(WIN_SMALL);
        goto_environment(&mut small);
        dump(&mut small, "environment_disarmed_600x400");

        // Armed: mount + settle FIRST (so the pane's own mount-time slider
        // effects, which emit the disarmed values, drain), THEN arm two
        // PERSISTENT knobs (so a repaint does not consume them). The ARMED
        // banner + per-knob DANGER dots + status chip show.
        let mut wide_armed = mount_devtools(WIN_WIDE);
        goto_environment(&mut wide_armed);
        arm(FaultRequest::SlowPaint(Some(Duration::from_millis(22))));
        {
            let __w606_frame_count: u64 = 1;
            let _ = wide_armed.now();
            for _ in 0..__w606_frame_count {
                let _ = wide_armed.tick();
            }
        };
        assert!(
            devtools_bridge::armed_faults().is_armed(),
            "du-09 (m): the armed dump must actually be armed"
        );
        dump(&mut wide_armed, "environment_armed_1000x650");
        let mut small_armed = mount_devtools(WIN_SMALL);
        goto_environment(&mut small_armed);
        arm(FaultRequest::SlowPaint(Some(Duration::from_millis(22))));
        {
            let __w606_frame_count: u64 = 1;
            let _ = small_armed.now();
            for _ in 0..__w606_frame_count {
                let _ = small_armed.tick();
            }
        };
        dump(&mut small_armed, "environment_armed_600x400");
        drop(small_armed);
        drop(wide_armed);
        drop(small);
        drop(wide);
        reset();
    });
}

#[test]
fn fault_small_viewport_scroll_reaches_live_delay_control() {
    on_main(|| {
        reset();
        let mut hd = mount_devtools(WIN_SMALL);
        goto_environment(&mut hd);
        let pane = hd
            .widget_bounds(
                hd.app()
                    .runtime(hd.window_id())
                    .and_then(|runtime| {
                        runtime
                            .find(openapp_platform::query::Query::type_name("FaultPane"))
                            .first()
                            .copied()
                    })
                    .unwrap(),
            )
            .unwrap();
        hd.dispatch_event(&UiEvent::Scroll {
            pos: Point::new(pane.origin.x + 30.0, pane.origin.y + 70.0),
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
            .find(openapp_platform::query::Query::label("Delay async"))
            .unique_ax()
            .unwrap()
            .bounds
            .unwrap();
        assert!(
            control.origin.y >= pane.origin.y
                && control.origin.y + control.size.height <= pane.origin.y + pane.size.height,
            "scrolled delay control must be fully visible: {control:?} in {pane:?}"
        );
        {
            let __w606_input_0 = &mut hd;
            let __w606_input_1 = "Delay async";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let label: &str = __w606_input_1;

            let hit = h
                .find(openapp_platform::query::Query::label(label))
                .unique_ax()
                .unwrap_or_else(|| panic!("du-09: the Fault pane must expose a `{label}` control"));
            let b = hit
                .bounds
                .unwrap_or_else(|| panic!("du-09: the `{label}` control must be laid out"));
            let center = Point::new(
                b.origin.x + b.size.width / 2.0,
                b.origin.y + b.size.height / 2.0,
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: center,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: center,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            let _ = h.tick();
            let _ = h.tick();
        };
        assert!(
            devtools_bridge::armed_faults().delay_async.is_some(),
            "the scrolled slider must receive a real pointer click and arm delayed completions"
        );
        dump(&mut hd, "fault_600x400_scrolled");
        arm(FaultRequest::DisarmAll);
        {
            let __w606_frame_count: u64 = 2;
            let _ = hd.now();
            for _ in 0..__w606_frame_count {
                let _ = hd.tick();
            }
        };
    });
}
