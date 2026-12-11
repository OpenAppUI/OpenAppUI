//! du-07 — the DevTools **Input** workspace: live input **record / replay**
//! (through the du-01 inspection bridge) + the §15.7 **focus / tab-order
//! overlay** drawn into the inspected window.
//!
//! OBSERVABLE (the genuine downstream effects — never a pane setter or a
//! Signal read):
//!
//!  (a) Arming Record via the toolbar's chip, then driving the LIVE inspected
//!      harness (`click(button)` → counter 1, `type_str("ab")` +
//!      `press_key(Backspace)` → field text "a"), then disarming, WRITES a
//!      trace file whose `InputTrace::parse` yields ≥ 4 steps; replaying that
//!      file on a FRESH harness of the same app through the shipped
//!      `HeadlessHarness::replay` reproduces the SAME final model state
//!      (counter 1, field "a") — the hu-09 oracle, now fed a LIVE capture.
//!  (b) `InspectRequest::Replay` of a bridge-captured trace into a fresh live
//!      inspected harness reproduces the same final model state THROUGH THE
//!      BRIDGE's own injection pump, and `replay_status()` is `None` once the
//!      pump drains.
//!  (c) With the focus overlay ON, the inspected window paints a numbered badge
//!      at each tab-order widget's top-left — `ACCENT_MUTED`-composited for a
//!      non-focused widget, `FOCUS_RING`-composited for the focused one; OFF →
//!      the pixels are the widget's own again. (The "DevTools window paints no
//!      badges" half is a production §15.7-gate guarantee not exercisable in the
//!      headless harness — see the NOTE above test (d).)
//!  (d) Cmd+R / Shift+Cmd+R / Cmd+. dispatched to the DevTools root drive the
//!      SAME record-arm / replay / stop states as the chips (a delayed capture
//!      lets Cmd+. genuinely halt an in-flight replay, leaving its tail
//!      un-applied).
//!  (m) Dumps of the Input workspace + the inspected window with the overlay to
//!      `OPENAPP_DUMP_DIR/devtools/du-07/` (the one dump policy), looked at by the maker.
//!
//! RED before du-07 lands: `InspectRequest` has no `Record`/`Replay` variant
//! and `devtools_bridge` has no `recording()`/`replay_status()`/`last_trace()`,
//! so the file does not compile against the bridge; the Input toolbar shows no
//! Record chip (`find_by_label("Record")` is `None`); the focus overlay flag
//! flips but `paint_devtools_overlays` draws no badge. GREEN through the bridge
//! Record/Replay apply + recording tap + replay pump, the toolbar controls, and
//! the overlay draw. AP#18: reverting the production wiring re-REDs every arm at
//! its genuine downstream assertion (no file / no state / no badge pixel).
//!
//! Two-harness recipe (du-05's): the DevTools window (`hd`) is a DIFFERENT
//! `HeadlessHarness` from the inspected app (`hi`); they share the process
//! thread-local bridge queue. `drain_requests` TAKES the whole batch, so the
//! FIRST harness to tick after a request is enqueued applies it — the helpers
//! tick `hi` first so the inspected window (never the DevTools window) is the
//! one that records / replays / publishes.
//!
//! DO NOT delete this file. DO NOT `#[ignore]`. DO NOT weaken/invert an
//! assertion. Registry: docs/build/devtools-upgrade/INDEX.md.

#![forbid(unsafe_code)]
#![cfg(all(feature = "devtools", feature = "widget-body"))]

use std::time::Duration;

use openapp_devtools::{
    install_devtools_with, set_focus_overlay_enabled, DevToolsConfig, DevToolsRoot,
};
use openapp_geo::{Point, Size, WidgetId};
use openapp_paint::Color;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::input_trace::InputTrace;
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_text::install_default_text_model_registry_factory;
use openapp_widget::devtools_bridge::{self, InspectRequest};
use openapp_widget::WidgetApp;
use openapp_widgets::{button, column, text_field_bound};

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

// ─── Inspected app ──────────────────────────────────────────────────────────

/// The inspected app + reader handles for its model (fresh Signals each build,
/// so a replay harness reads its OWN model, never the capture harness's).
struct Inspected {
    app: WidgetApp,
    count: Signal<u32>,
    field: Signal<String>,
}

/// Build the inspected `WidgetApp`: an "Increment" `button` over a reactive
/// count `text` over a focusable, value-bound `text_field` (so `type_str` +
/// `Backspace` land in a model the witness can read via `field.peek()`).
fn build_inspected() -> Inspected {
    let count: Signal<u32> = Signal::new(0);
    let field: Signal<String> = Signal::new(String::new());

    // A second (unbound) field guarantees ≥ 2 focusable widgets in the tab
    // ring, so (c) always has a NON-focused tab-order widget to sample.
    let field2: Signal<String> = Signal::new(String::new());

    let count_body = count.clone();
    let count_click = count.clone();
    let field_body = field.clone();
    let field2_body = field2.clone();
    let app = WidgetApp::new_once(move || {
        WidgetApp::root(
            column()
                .child({
                    let increment = button("Increment");
                    let count = count_click.clone();
                    increment
                        .clicked()
                        .listen(move |_| count.update(|c| *c += 1));
                    increment
                })
                .child(openapp_widgets::text!("Count: {}", count_body.get()))
                .child(text_field_bound(field_body.clone()).build())
                .child(text_field_bound(field2_body.clone()).build()),
        )
    });
    Inspected { app, count, field }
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

/// Mount a fresh `DevToolsRoot` at `size` and settle a couple of frames.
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
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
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

/// A Cmd+<accelerator> chord aimed at the DevTools root `hd`, then let the
/// inspected harness `hi` apply the resulting bridge request (du-05's `drive`
/// ordering: `hi` ticks FIRST so it — never `hd` — drains + applies it, even
/// though both harnesses use `WindowId::MAIN`).
fn drive_key(
    hd: &mut HeadlessHarness<WidgetApp>,
    hi: &mut HeadlessHarness<WidgetApp>,
    ch: &str,
    shift: bool,
) {
    focus_root(hd);
    let _ = hd.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key: Key::Character(ch.to_string()),
            modifiers: Modifiers::NONE
                .with_cmd(true)
                .with_accelerator(true)
                .with_shift(shift),
            repeat: false,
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

/// Switch the DevTools rail to the Input workspace (Cmd+Alt+3).
fn goto_input(h: &mut HeadlessHarness<WidgetApp>) {
    focus_root(h);
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key: Key::Character("3".to_string()),
            modifiers: Modifiers::NONE
                .with_cmd(true)
                .with_alt(true)
                .with_accelerator(true),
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
    assert!(
        h.app()
            .runtime(h.window_id())
            .and_then(|runtime| runtime
                .find(openapp_platform::query::Query::type_name(
                    "RecordReplayToolbar"
                ))
                .first()
                .copied())
            .is_some(),
        "du-07: Cmd+Alt+3 must mount the Input workspace's Record/Replay toolbar"
    );
}

/// Drain `hd`'s own mount-time effect emissions, leaving the shared queue empty
/// before the inspected harness is built.
fn quiesce_hd(hd: &mut HeadlessHarness<WidgetApp>) {
    {
        let __w606_frame_count: u64 = 2;
        let _ = hd.now();
        for _ in 0..__w606_frame_count {
            let _ = hd.tick();
        }
    };
    // The mount-time record/replay effects enqueue a stop (disarmed default);
    // drain + self-apply it so the queue is empty for the inspected harness.
    {
        let __w606_frame_count: u64 = 1;
        let _ = hd.now();
        for _ in 0..__w606_frame_count {
            let _ = hd.tick();
        }
    };
}

/// Click the unique AX control announced as `label` in `hd`, then let `hi`
/// apply the resulting bridge request (du-05's `drive`).
fn drive(hd: &mut HeadlessHarness<WidgetApp>, hi: &mut HeadlessHarness<WidgetApp>, label: &str) {
    let hit = hd
        .find(openapp_platform::query::Query::label(label))
        .unique_ax()
        .unwrap_or_else(|| panic!("du-07: the Input toolbar must expose a `{label}` control"));
    let b = hit
        .bounds
        .unwrap_or_else(|| panic!("du-07: the `{label}` control must be laid out (has bounds)"));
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
    openapp_widgets_testkit::dump(h, &format!("devtools/du-07/{name}")).expect("scenario dump");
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
    openapp_devtools::__set_devtools_opened_window_raw_for_test(0);
    set_focus_overlay_enabled(openapp_platform::WindowId::MAIN, false);
    // Clear any leftover record/replay state from a prior test on this thread.
    devtools_bridge::request(InspectRequest::Record {
        window: WindowId::MAIN,
        start: None,
    });
    devtools_bridge::request(InspectRequest::Replay {
        window: WindowId::MAIN,
        trace: InputTrace {
            window: WIN_INSPECTED,
            scale: 1.0,
            steps: Vec::new(),
        },
    });
    install_default_text_model_registry_factory();
}

/// Composite `over` onto opaque `base` (straight-alpha over) — the invariant the
/// overlay badge pins (which token paints where), computed independently of the
/// pane geometry.
fn composite(over: Color, base: [u8; 4]) -> [u8; 3] {
    let a = f32::from(over.a()) / 255.0;
    let mix = |o: u8, b: u8| ((f32::from(o) * a) + (f32::from(b) * (1.0 - a))).round() as u8;
    [
        mix(over.r(), base[0]),
        mix(over.g(), base[1]),
        mix(over.b(), base[2]),
    ]
}

fn near(a: [u8; 4], want: [u8; 3], tol: u8) -> bool {
    (0..3).all(|i| (i32::from(a[i]) - i32::from(want[i])).abs() <= i32::from(tol))
}

// ─── (a) Record chip → live capture → replay reproduces state ───────────────
/// The Record chip writes `current_dir()/devtools-input-<ts>.trace`, and the
/// harness pins the wall clock (w5-68), so two recording tests running at once
/// in different processes wrote — and removed — the SAME file in the crate
/// directory (a load-dependent flake, found in w6-06a's finals). Each recording
/// test records into its own directory (nextest runs every test in its own
/// process, so the process-wide current directory is this test's).
struct OwnRecordingDir(std::path::PathBuf);

impl OwnRecordingDir {
    fn enter(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create the recording dir");
        std::env::set_current_dir(&dir).expect("enter the recording dir");
        Self(dir)
    }
}

impl Drop for OwnRecordingDir {
    fn drop(&mut self) {
        let _ = std::env::set_current_dir(env!("CARGO_MANIFEST_DIR"));
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn du07_record_chip_captures_live_session_replayable() {
    on_main(|| {
        let _dir = OwnRecordingDir::enter("du07-record-chip");
        reset();
        let mut hd = mount_devtools(WIN_WIDE);
        goto_input(&mut hd);
        quiesce_hd(&mut hd);

        let insp = build_inspected();
        let mut hi = HeadlessHarness::new(insp.app, WIN_INSPECTED);
        {
            let __w606_frame_count: u64 = 2;
            let _ = hi.now();
            for _ in 0..__w606_frame_count {
                let _ = hi.tick();
            }
        };

        // Arm Record via the toolbar chip.
        drive(&mut hd, &mut hi, "Record");
        let status = devtools_bridge::recording()
            .expect("du-07 (a): arming the Record chip must publish a recording() status");
        let path = status.path.clone();

        // Drive the LIVE inspected harness (each event routes through
        // WidgetApp::on_event, which the recorder taps).
        let btn = hi
            .app()
            .runtime(hi.window_id())
            .and_then(|runtime| {
                runtime
                    .find(openapp_platform::query::Query::type_name("Button"))
                    .first()
                    .copied()
            })
            .expect("inspected Button");
        let _ = hi.click(btn);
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
        hi.type_str("ab");
        let _ = hi.press_key(Key::Backspace);

        assert_eq!(
            insp.count.peek(),
            1,
            "precondition: the live click incremented the counter"
        );
        assert_eq!(
            insp.field.peek(),
            "a",
            "precondition: the live typing produced field text \"a\""
        );

        // Disarm → the trace is written.
        drive(&mut hd, &mut hi, "Record");
        assert!(
            devtools_bridge::recording().is_none(),
            "du-07 (a): disarming the Record chip must clear recording()"
        );

        let contents = std::fs::read_to_string(&path).unwrap_or_else(|e| {
            panic!("du-07 (a): the trace file {path:?} must exist after disarm; {e}")
        });
        let trace = InputTrace::parse(&contents)
            .unwrap_or_else(|e| panic!("du-07 (a): the trace file must parse; {e}"));
        assert!(
            trace.steps.len() >= 4,
            "du-07 (a): the live capture must record ≥ 4 steps (2 clicks, ≥2 text, backspace); \
             got {}. AP#18: reverting the recorder tap writes an empty/absent trace → RED.",
            trace.steps.len()
        );

        // Replay the captured file on a FRESH harness through the shipped
        // `HeadlessHarness::replay` — the hu-09 oracle, fed a LIVE capture.
        let insp2 = build_inspected();
        let mut h2 = HeadlessHarness::new(insp2.app, WIN_INSPECTED);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h2.now();
            for _ in 0..__w606_frame_count {
                let _ = h2.tick();
            }
        };
        let applied = h2.replay(&trace);
        assert_eq!(applied, trace.steps.len(), "replay applies every step");
        assert_eq!(
            insp2.count.peek(),
            1,
            "du-07 (a): replaying the live capture MUST reproduce counter 1 on a fresh harness. \
             AP#18: a wrong/empty trace header or absent recorder tap breaks this → RED."
        );
        assert_eq!(
            insp2.field.peek(),
            "a",
            "du-07 (a): replaying the live capture MUST reproduce field text \"a\""
        );

        let _ = std::fs::remove_file(&path);
    });
}

// ─── (b) Bridge Replay pump → reproduces state, replay_status None after ────
#[test]
fn du07_bridge_replay_pump_reproduces_state() {
    on_main(|| {
        reset();

        // Capture a trace directly through the bridge (arm → act → stop).
        let capture = build_inspected();
        let mut hc = HeadlessHarness::new(capture.app, WIN_INSPECTED);
        {
            let __w606_frame_count: u64 = 2;
            let _ = hc.now();
            for _ in 0..__w606_frame_count {
                let _ = hc.tick();
            }
        };
        devtools_bridge::request(InspectRequest::Record {
            window: WindowId::MAIN,
            start: Some(std::env::temp_dir().join(format!(
                "du07-bridge-{}.trace",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ))),
        });
        {
            let __w606_frame_count: u64 = 1;
            let _ = hc.now();
            for _ in 0..__w606_frame_count {
                let _ = hc.tick();
            }
        };
        let btn = hc
            .app()
            .runtime(hc.window_id())
            .and_then(|runtime| {
                runtime
                    .find(openapp_platform::query::Query::type_name("Button"))
                    .first()
                    .copied()
            })
            .expect("inspected Button");
        let _ = hc.click(btn);
        let field = hc
            .app()
            .runtime(hc.window_id())
            .and_then(|runtime| {
                runtime
                    .find(openapp_platform::query::Query::type_name("TextField"))
                    .first()
                    .copied()
            })
            .expect("inspected TextField");
        let _ = hc.click(field);
        hc.type_str("ab");
        let _ = hc.press_key(Key::Backspace);
        devtools_bridge::request(InspectRequest::Record {
            window: WindowId::MAIN,
            start: None,
        });
        {
            let __w606_frame_count: u64 = 1;
            let _ = hc.now();
            for _ in 0..__w606_frame_count {
                let _ = hc.tick();
            }
        };
        let trace = devtools_bridge::last_trace()
            .expect("du-07 (b): a stopped recording must publish last_trace()");
        assert!(trace.steps.len() >= 4, "captured ≥ 4 steps");

        // Replay it into a fresh live harness THROUGH THE BRIDGE pump.
        let insp = build_inspected();
        let mut hi = HeadlessHarness::new(insp.app, WIN_INSPECTED);
        {
            let __w606_frame_count: u64 = 2;
            let _ = hi.now();
            for _ in 0..__w606_frame_count {
                let _ = hi.tick();
            }
        };
        devtools_bridge::request(InspectRequest::Replay {
            window: WindowId::MAIN,
            trace,
        });
        // Pump: the deltas are 0 (no clock advance during capture), so the pump
        // drains in one frame; tick a few for safety.
        {
            let __w606_frame_count: u64 = 4;
            let _ = hi.now();
            for _ in 0..__w606_frame_count {
                let _ = hi.tick();
            }
        };

        assert_eq!(
            insp.count.peek(),
            1,
            "du-07 (b): the bridge Replay pump MUST reproduce counter 1 through the normal event \
             entry. AP#18: reverting the pump leaves it 0 → RED."
        );
        assert_eq!(
            insp.field.peek(),
            "a",
            "du-07 (b): the bridge Replay pump MUST reproduce field text \"a\""
        );
        assert!(
            devtools_bridge::replay_status().is_none(),
            "du-07 (b): once the pump drains the whole trace, replay_status() is None"
        );
    });
}

// ─── (c) Focus overlay → badge + focus-ring pixels in the inspected window ──
#[test]
fn du07_focus_overlay_badges_inspected_window() {
    on_main(|| {
        reset();
        // Register the DevTools overlay-paint callback (the production
        // `install_devtools` path) so `paint_devtools_overlays` runs during the
        // inspected window's paint. `devtools_opened_window_id()` stays 0 (no
        // DevTools window), so the overlay gate lets the inspected window paint.
        let _ = install_devtools_with(DevToolsConfig::default());

        let insp = build_inspected();
        let mut hi = HeadlessHarness::new(insp.app, WIN_INSPECTED);
        {
            let __w606_frame_count: u64 = 2;
            let _ = hi.now();
            for _ in 0..__w606_frame_count {
                let _ = hi.tick();
            }
        };
        // Focus the first field so it is the focused tab-order widget.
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

        // Discover the tab order + focused id (needs the overlay's demand on).
        set_focus_overlay_enabled(openapp_platform::WindowId::MAIN, true);
        {
            let __w606_frame_count: u64 = 2;
            let _ = hi.now();
            for _ in 0..__w606_frame_count {
                let _ = hi.tick();
            }
        };
        let order = devtools_bridge::tab_order();
        assert!(
            !order.is_empty(),
            "du-07 (c): enabling the focus overlay must publish the inspected tab order"
        );
        let focused_id =
            devtools_bridge::focused_widget().expect("du-07 (c): a focused widget is published");
        // Sample a NON-focused TEXT FIELD (white ground) rather than the blue
        // button, so an ACCENT_MUTED (16% blue) badge is a visible flip.
        let fields = {
            hi.app()
                .runtime(hi.window_id())
                .map(|runtime| runtime.find(openapp_platform::query::Query::type_name("TextField")))
                .unwrap_or_default()
        };
        let other_id = fields
            .iter()
            .copied()
            .find(|id| *id != focused_id && order.contains(id))
            .expect("du-07 (c): a NON-focused text field is in the tab order");

        // The badge is a 20×14 pill at the widget's top-left; sample its
        // interior (left of the digit) — the INVARIANT: which token fills there.
        let sample = |h: &mut HeadlessHarness<WidgetApp>, id: WidgetId| -> [u8; 4] {
            let b = h.widget_bounds(id).expect("widget bounds");
            h.pixel_at_logical(b.origin.x + 3.0, b.origin.y + 7.0)
        };

        // Baseline (overlay OFF): the widget's own pixels.
        set_focus_overlay_enabled(openapp_platform::WindowId::MAIN, false);
        {
            let __w606_frame_count: u64 = 2;
            let _ = hi.now();
            for _ in 0..__w606_frame_count {
                let _ = hi.tick();
            }
        };
        let other_off = sample(&mut hi, other_id);
        let focused_off = sample(&mut hi, focused_id);

        // Overlay ON → the badges composite over each widget's own pixels.
        set_focus_overlay_enabled(openapp_platform::WindowId::MAIN, true);
        {
            let __w606_frame_count: u64 = 2;
            let _ = hi.now();
            for _ in 0..__w606_frame_count {
                let _ = hi.tick();
            }
        };
        let other_on = sample(&mut hi, other_id);
        let want_badge = composite(dp_accent_muted(), other_off);
        assert!(
            near(other_on, want_badge, 24) && other_on != other_off,
            "du-07 (c): with the focus overlay ON, an ACCENT_MUTED badge must composite over a \
             non-focused tab-order widget's top-left. want≈{want_badge:?} got {other_on:?} \
             (off {other_off:?}). AP#18: no overlay draw leaves it the widget's own pixel → RED."
        );

        let focused_on = sample(&mut hi, focused_id);
        let want_ring = composite(dp_focus_ring(), focused_off);
        assert!(
            near(focused_on, want_ring, 34) && focused_on != focused_off,
            "du-07 (c): the FOCUSED widget's badge must carry a FOCUS_RING pixel. want≈{want_ring:?} \
             got {focused_on:?} (off {focused_off:?})."
        );

        dump(&mut hi, "inspected_focus_overlay_260x220");

        // Overlay OFF → the widget's own pixels again.
        set_focus_overlay_enabled(hi.window_id(), false);
        {
            let __w606_frame_count: u64 = 2;
            let _ = hi.now();
            for _ in 0..__w606_frame_count {
                let _ = hi.tick();
            }
        };
        let other_back = sample(&mut hi, other_id);
        assert!(
            near(other_back, [other_off[0], other_off[1], other_off[2]], 6),
            "du-07 (c): turning the focus overlay OFF must restore the widget's own pixel; \
             got {other_back:?} vs {other_off:?}"
        );
    });
}

// NOTE (§15.7 DevTools-window gate). "The DevTools window itself paints no
// badges" is a PRODUCTION guarantee via the shared overlay gate in
// `paint_devtools_overlays`: it early-returns when `ctx.window_id ==
// devtools_opened_window_id()`. du-07's focus arm sits INSIDE that same gate,
// after the same `if all_off return`, so it inherits the guarantee the four
// shipped overlays (bounds/dirty/hit/fps) already carry. It is not exercised
// here because the headless witness harness has no hook to make
// `devtools_opened_window_id()` name a mounted window (its only test override,
// `__set_devtools_opened_window_raw_for_test`, is deliberately scoped to the
// Event Log's origin-complement, NOT the overlay gate) — a harness-coverage
// limitation shared by every overlay, not a du-07 gap. The positive draw + the
// off-restoration above pin the du-07-specific new behavior.

// ─── (d) Cmd+R / Shift+Cmd+R / Cmd+. drive record-arm / replay / stop ───────
#[test]
fn du07_keyboard_drives_record_replay_stop() {
    on_main(|| {
        let _dir = OwnRecordingDir::enter("du07-keyboard");
        reset();
        let mut hd = mount_devtools(WIN_WIDE);
        goto_input(&mut hd);
        quiesce_hd(&mut hd);

        let insp = build_inspected();
        let mut hi = HeadlessHarness::new(insp.app, WIN_INSPECTED);
        {
            let __w606_frame_count: u64 = 2;
            let _ = hi.now();
            for _ in 0..__w606_frame_count {
                let _ = hi.tick();
            }
        };

        // Cmd+R arms recording.
        drive_key(&mut hd, &mut hi, "r", false);
        let status = devtools_bridge::recording().expect(
            "du-07 (d): Cmd+R must arm recording. AP#18: an un-wired Cmd+R leaves recording() None.",
        );
        // Cmd+R arms through the toolbar's PRODUCTION default path
        // (std::env::current_dir()/devtools-input-<ts>.trace). Capture that path
        // so the disarm-written trace file is removed before the test returns —
        // otherwise the suite leaks an untracked file into the source tree.
        let record_path = status.path.clone();

        // Capture with a DELAY between two actions so the replay pump spans
        // frames (lets Cmd+. genuinely halt an in-flight replay).
        let btn = hi
            .app()
            .runtime(hi.window_id())
            .and_then(|runtime| {
                runtime
                    .find(openapp_platform::query::Query::type_name("Button"))
                    .first()
                    .copied()
            })
            .expect("inspected Button");
        let _ = hi.click(btn); // counter → 1
        let _ = hi.advance(Duration::from_millis(200));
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
        hi.type_str("a"); // field → "a"

        // Cmd+R disarms → the trace is stored as last_trace().
        drive_key(&mut hd, &mut hi, "r", false);
        assert!(
            devtools_bridge::recording().is_none(),
            "du-07 (d): a second Cmd+R must disarm recording"
        );
        let last = devtools_bridge::last_trace().expect("last_trace after disarm");
        assert!(
            last.steps.iter().any(|s| !s.delta.is_zero()),
            "the capture has a delayed step"
        );

        // Fresh inspected harness for the replay.
        let insp2 = build_inspected();
        let mut hr = HeadlessHarness::new(insp2.app, WIN_INSPECTED);
        {
            let __w606_frame_count: u64 = 2;
            let _ = hr.now();
            for _ in 0..__w606_frame_count {
                let _ = hr.tick();
            }
        };

        // Shift+Cmd+R replays the last trace through the bridge; the first pump
        // applies the pre-delay steps, then waits for the 200 ms gap.
        drive_key(&mut hd, &mut hr, "r", true);
        assert!(
            devtools_bridge::replay_status().is_some(),
            "du-07 (d): Shift+Cmd+R must start an in-flight replay (paused at the 200 ms gap)"
        );
        assert_eq!(
            insp2.count.peek(),
            1,
            "du-07 (d): the pre-gap click replayed (counter 1) while the replay is still in flight"
        );
        assert_eq!(
            insp2.field.peek(),
            "",
            "du-07 (d): the post-gap typing has NOT replayed yet (still before the 200 ms gap)"
        );

        // Cmd+. stops the in-flight replay: the tail never applies.
        drive_key(&mut hd, &mut hr, ".", false);
        // Advance past the gap — a live replay WOULD now apply the typing; a
        // stopped one does not.
        let _ = hr.advance(Duration::from_millis(300));
        {
            let __w606_frame_count: u64 = 2;
            let _ = hr.now();
            for _ in 0..__w606_frame_count {
                let _ = hr.tick();
            }
        };
        assert!(
            devtools_bridge::replay_status().is_none(),
            "du-07 (d): Cmd+. must clear replay_status()"
        );
        assert_eq!(
            insp2.field.peek(),
            "",
            "du-07 (d): after Cmd+. the replay tail (the post-gap typing) MUST NOT apply. AP#18: \
             an un-wired Cmd+. lets the pump finish → field becomes \"a\" → RED."
        );

        // Remove the trace the disarm wrote to the production default path so the
        // suite leaves the source tree clean.
        let _ = std::fs::remove_file(&record_path);
    });
}

// ─── (m) Dumps of the Input workspace (wide + small) ────────────────────────
#[test]
fn du07_input_workspace_dumps() {
    on_main(|| {
        reset();
        let mut hw = mount_devtools(WIN_WIDE);
        goto_input(&mut hw);
        quiesce_hd(&mut hw);
        {
            let __w606_frame_count: u64 = 1;
            let _ = hw.now();
            for _ in 0..__w606_frame_count {
                let _ = hw.tick();
            }
        };
        assert!(
            hw.app()
                .runtime(hw.window_id())
                .and_then(|runtime| runtime
                    .find(openapp_platform::query::Query::type_name(
                        "RecordReplayToolbar"
                    ))
                    .first()
                    .copied())
                .is_some(),
            "du-07 (m): the Input workspace must mount the Record/Replay toolbar for the dump"
        );
        dump(&mut hw, "input_workspace_1000x650");

        let mut hs = mount_devtools(WIN_SMALL);
        goto_input(&mut hs);
        quiesce_hd(&mut hs);
        {
            let __w606_frame_count: u64 = 1;
            let _ = hs.now();
            for _ in 0..__w606_frame_count {
                let _ = hs.tick();
            }
        };
        dump(&mut hs, "input_workspace_600x400");
    });
}

// ─── palette tokens (mirrored so the witness pins the SAME constants) ───────
fn dp_accent_muted() -> Color {
    Color::from_rgba_u32(0x0A84FF29)
}
fn dp_focus_ring() -> Color {
    Color::from_rgba_u32(0x0A84FFCC)
}
