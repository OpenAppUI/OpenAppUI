//! du-04 — the DevTools **Frame pane**: per-frame report table + detail band,
//! swapped into the Performance left slot by the `[Flame | Frames]` switch.
//!
//! OBSERVABLE (the genuine downstream effects the pane + slot must produce,
//! never a pane setter or an `active_group`-index read):
//!
//!  (a) With `FrameReports` demand on, a real `click` in an inspected app
//!      publishes a `FrameRecord`; the pane mounted under `[Frames]` renders a
//!      TOP row whose `#` equals the newest record's `frame_index` and whose
//!      `evt` cell is ≥ 1 — read through the pane's own row model
//!      (`FramePane::rows`), the SAME projection its paint pass draws.
//!  (b) Clicking that top row expands it into a `SURFACE_SUNKEN` detail band
//!      whose first kv row (`events`) names the click's event kind AND the
//!      claiming widget by identity (the button's arena id — the FrameRecord
//!      carries `claimed_by` as a `WidgetId`, not a Rust type name; the wireframe
//!      renders it as `#id`, so the pane and this witness pin the id, which is
//!      strictly more precise than a type name).
//!  (c) A record with `duration = 25 ms` injected through the bridge's PUBLISH
//!      path (`push_frame_record_for_test`, not a pane setter) drives the pane's
//!      `ms` cell to `DANGER`; a 13 ms record to `WARN`; a 4 ms record to
//!      `TEXT_PRIMARY` — the token threshold mapping the paint pass reads, plus
//!      a real `DANGER` pixel in the dumped frame.
//!  (d) Switching back to `[Flame]` (Cmd+9) HIDES `FramePane` (placed hidden,
//!      off screen — w5-68 (B); it used to be parked outside the walk) AND turns the bridge demand OFF, so `frame_records()`
//!      stops growing across further ticks (the "no cost while hidden" contract).
//!  (e) Dumps at 1000×650 and 600×400 to `OPENAPP_DUMP_DIR/devtools/du-04/` (the one dump policy), looked
//!      at by the maker.
//!
//! RED before du-04 lands: no `FramePane` exists, the left slot never swaps, the
//! demand is never driven. GREEN through the `PerformanceLeftSlot` structural
//! swap + the pane's ring projection + the slot's `FrameReports` demand effect.
//! AP#18: reverting the du-04 production commit (the pane's ring projection + the
//! demand effect) — keeping this witness — re-REDs every arm at its genuine
//! assertion (empty rows, no DANGER token, the ring keeps growing under Flame).
//!
//! Two-harness recipe (the card's): a DevTools window co-resident with the
//! inspected window is not reachable through the single-window `HeadlessHarness`,
//! so the inspected app is driven in ITS harness (filling the process-thread-
//! local bridge ring) and `DevToolsRoot` is mounted in its OWN harness that reads
//! the carried-over ring. The DevTools harness is built AS its own window
//! (`WidgetApp::new_as` — the one identity door, card `w6-06a`, card `w5-68`), as in
//! the two-window product, so it never self-inspects into the ring it displays.
//! The one-harness witness (d) mounts DevTools as `MAIN` on purpose: it measures
//! the demand effect on the DevTools window's own frames.
//!
//! DO NOT delete this file. DO NOT `#[ignore]`. DO NOT weaken/invert an
//! assertion. Registry: docs/build/devtools-upgrade/INDEX.md.

#![forbid(unsafe_code)]
#![cfg(all(feature = "devtools", feature = "widget-body"))]

use std::time::{Duration, Instant};

use openapp_devtools::{
    devtools_palette as dp, install_devtools_with, DevToolsConfig, DevToolsRoot,
};
use openapp_geo::{Size, WidgetId};
use openapp_paint::Color;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{
    DispatchedEvent, EventResult, FrameReport, Key, Modifiers, NextWake, WindowId,
};
use openapp_widget::devtools_bridge::{self, FrameRecord, InspectRequest};
use openapp_widget::WidgetApp;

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
    width: 280.0,
    height: 220.0,
};

// ─── Harness recipes ────────────────────────────────────────────────────────

/// Build the inspected app: a reactive counter label + an "Increment" button
/// that writes it. Returns the app + the count Signal.
fn build_inspected() -> (WidgetApp, openapp_signals::Signal<u32>) {
    let count: openapp_signals::Signal<u32> = openapp_signals::Signal::new(0);
    let count_body = count.clone();
    let count_click = count.clone();
    let app = WidgetApp::new_once(move || {
        WidgetApp::root(
            openapp_widgets::column()
                .child(openapp_widgets::text!("Count: {}", count_body.get()))
                .child({
                    let increment = openapp_widgets::button("Increment");
                    let count = count_click.clone();
                    increment
                        .clicked()
                        .listen(move |_| count.update(|c| *c += 1));
                    increment
                }),
        )
    });
    (app, count)
}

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
    openapp_text::install_default_text_model_registry_factory();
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

/// Mount `DevToolsRoot` as `MAIN` for a one-harness witness that inspects the
/// DevTools window itself (no separate inspected app).
fn mount_devtools_as_main(size: Size) -> HeadlessHarness<WidgetApp> {
    let _ = install_devtools_with(DevToolsConfig::default());
    openapp_text::install_default_text_model_registry_factory();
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

/// Dispatch Cmd+9 (toggle the Performance `[Flame|Frames]` switch).
fn cmd9(h: &mut HeadlessHarness<WidgetApp>) {
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key: Key::Character("9".to_string()),
            modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
            repeat: false,
        }
        .build(),
    );
    let _ = h.tick();
    let _ = h.tick();
}

/// Whether a widget of `type_name` is ON SCREEN (not inside a subtree placed
/// hidden — since w5-68 (B) the inactive view stays mounted, placed hidden).
fn shown(h: &HeadlessHarness<WidgetApp>, name: &str) -> bool {
    let rt = h.app().runtime(h.window_id()).expect("MAIN runtime");
    !rt.find(openapp_platform::query::Query::type_name(name))
        .is_empty()
}

/// The mounted `FramePane`, downcast so the witness can read its row model.
fn with_frame_pane<R>(h: &HeadlessHarness<WidgetApp>, f: impl FnOnce(&FramePaneRef) -> R) -> R {
    let rt = h.app().runtime(h.window_id()).expect("MAIN runtime");
    let id = *rt
        .find(openapp_platform::query::Query::type_name("FramePane"))
        .first()
        .expect("du-04: the Frames view must mount a FramePane");
    let arena = rt.arena();
    let w = arena.get(id).expect("FramePane arena node");
    let pane = (w as &dyn std::any::Any)
        .downcast_ref::<openapp_devtools::FramePane>()
        .expect("du-04: the mounted pane downcasts to FramePane");
    f(&FramePaneRef(pane))
}

/// A thin newtype so the closure above names a stable type.
struct FramePaneRef<'a>(&'a openapp_devtools::FramePane);
impl FramePaneRef<'_> {
    fn rows(&self) -> Vec<openapp_devtools::FrameRowData> {
        self.0.rows()
    }
}

fn dump(h: &mut HeadlessHarness<WidgetApp>, name: &str) {
    openapp_widgets_testkit::dump(h, &format!("devtools/du-04/{name}")).expect("scenario dump");
}

/// Construct a synthetic `FrameReport` for injection (arm c): a single
/// `mouse_down` event claimed by `claimed_by`, with the given index.
fn synth_report(frame_index: u64, claimed_by: Option<WidgetId>) -> FrameReport {
    {
        let mut v = FrameReport::new(frame_index, NextWake::Idle);
        v.events = vec![DispatchedEvent::new(
            "mouse_down",
            claimed_by,
            EventResult::Handled,
        )];
        v.signal_writes = 3;
        v.effects_run = 2;
        v.layout_solved = 5;
        v.damage = Vec::new();
        v.paint_ops = 40;
        v.ax_builds = 0;
        v.full_clear = false;
        v.owes = openapp_platform::FrameDebt::default();
        v
    }
}

fn inject(frame_index: u64, ms: u64, claimed_by: Option<WidgetId>) {
    devtools_bridge::push_frame_record_for_test(FrameRecord {
        report: synth_report(frame_index, claimed_by),
        duration: Duration::from_millis(ms),
        wall_time: Instant::now(),
    });
}

fn near(px: [u8; 4], c: Color, tol: u8) -> bool {
    let d = |a: u8, b: u8| (i32::from(a) - i32::from(b)).abs() <= i32::from(tol);
    d(px[0], c.r()) && d(px[1], c.g()) && d(px[2], c.b())
}

/// Scan the Performance left-slot region for any pixel ≈ `c` (within `tol`).
fn slot_has_color(h: &mut HeadlessHarness<WidgetApp>, c: Color, tol: u8) -> bool {
    let mut y = 60.0;
    while y < 520.0 {
        let mut x = 180.0;
        while x < 520.0 {
            if near(h.pixel_at_logical(x, y), c, tol) {
                return true;
            }
            x += 3.0;
        }
        y += 3.0;
    }
    false
}

/// Reset the bridge ring + predicate so each test starts clean (nextest isolates
/// processes, but be defensive against same-process reuse).
fn reset_bridge() {
    openapp_widget::clear_devtools_window_predicate();
    {
        let _ = openapp_widget::devtools_bridge::take_frame_records_for_test();
    };
}

/// Enter the Frames view with an empty ring. The DevTools harness is its own
/// window (card `w5-68`), so its frames never feed the ring it displays; the
/// inspected harness enables its own demand (`inspected_click`).
fn enter_frames_quiescent(h: &mut HeadlessHarness<WidgetApp>) {
    focus_root(h);
    cmd9(h); // Flame → Frames
    {
        let _ = openapp_widget::devtools_bridge::take_frame_records_for_test();
    };
}

/// Focus the (first) `FramePane` so Arrow/Space KeyDowns route to it.
fn focus_frame_pane(h: &mut HeadlessHarness<WidgetApp>) {
    let window = h.window_id();
    let id = *h
        .app()
        .runtime(window)
        .unwrap()
        .find(openapp_platform::query::Query::type_name("FramePane"))
        .first()
        .expect("FramePane mounted");
    h.app_mut().runtime_mut(window).unwrap().set_focus(Some(id));
    let _ = h.tick();
}

fn press(h: &mut HeadlessHarness<WidgetApp>, key: Key) {
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key,
            modifiers: Modifiers::NONE,
            repeat: false,
        }
        .build(),
    );
    let _ = h.tick();
}

/// Drive an inspected app click through its OWN harness, returning
/// `(frame_index, button_raw_id, hi)` and leaving the click's record in the
/// ring. `hd` must already be in the quiescent Frames view (its own probe OFF)
/// so only the inspected frame lands in the ring.
fn inspected_click(count_start: u32) -> (u64, u64, HeadlessHarness<WidgetApp>) {
    let (app, count) = build_inspected();
    let mut hi = HeadlessHarness::new(app, WIN_INSPECTED);
    {
        let __w606_frame_count: u64 = 2;
        let _ = hi.now();
        for _ in 0..__w606_frame_count {
            let _ = hi.tick();
        }
    };
    devtools_bridge::request(InspectRequest::FrameReports {
        window: WindowId::MAIN,
        enabled: true,
    });
    {
        let __w606_frame_count: u64 = 1;
        let _ = hi.now();
        for _ in 0..__w606_frame_count {
            let _ = hi.tick();
        }
    };
    let button = *hi
        .app()
        .runtime(hi.window_id())
        .unwrap()
        .find(openapp_platform::query::Query::type_name("Button"))
        .first()
        .expect("inspected Button mounted");
    let _ = hi.click(button);
    assert_eq!(
        count.peek(),
        count_start + 1,
        "precondition: the click incremented the inspected counter"
    );
    let newest = devtools_bridge::frame_records()
        .last()
        .cloned()
        .expect("du-04: the click published a FrameRecord");
    (newest.report.frame_index, button.raw().get(), hi)
}

// ─── (a) real inspected click → FramePane renders the record as the top row ──
#[test]
fn du04_frames_view_renders_newest_record_top_row() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        reset_bridge();
        openapp_text::install_default_text_model_registry_factory();

        let mut hd = mount_devtools(WIN_WIDE);
        enter_frames_quiescent(&mut hd);

        assert!(
            shown(&hd, "FramePane"),
            "du-04 (a): Cmd+9 must swap the Performance left slot to the Frame pane"
        );
        assert!(
            !shown(&hd, "FrameFlameGraphPane"),
            "du-04 (a): under [Frames] the flame graph must leave the screen"
        );

        let (frame_index, _button, _hi) = inspected_click(0);

        let top = with_frame_pane(&hd, |p| p.rows().first().cloned())
            .expect("du-04 (a): the Frame pane must render a top row for the published record");
        assert_eq!(
            top.frame_index, frame_index,
            "du-04 (a): the top row's # must equal the newest record's frame_index"
        );
        assert!(
            top.events >= 1,
            "du-04 (a): the click frame's evt cell must be >= 1; got {}",
            top.events
        );

        let _ = hd.tick();
        dump(&mut hd, "frames_view_1000x650");
        assert_eq!(
            with_frame_pane(&hd, |p| p.rows().first().map(|r| r.frame_index)),
            Some(frame_index),
            "du-04 (a): rendering the pane must not perturb the ring (DevTools window \
             probe stays OFF)"
        );
    });
}

// ─── (a-small) 600×400 dump ─────────────────────────────────────────────────
#[test]
fn du04_frames_view_small_window_dump() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        reset_bridge();
        let mut hd = mount_devtools(WIN_SMALL);
        enter_frames_quiescent(&mut hd);
        inject(700, 4, None);
        inject(701, 25, None);
        let _ = hd.tick();
        assert!(
            shown(&hd, "FramePane"),
            "du-04: the small-window Frames view must still mount the Frame pane"
        );
        dump(&mut hd, "frames_view_600x400");
    });
}

// ─── (b) expand → SURFACE_SUNKEN detail band names the event + button id ────
#[test]
fn du04_expanded_row_detail_band_names_event_and_claimant() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        reset_bridge();
        openapp_text::install_default_text_model_registry_factory();

        let mut hd = mount_devtools(WIN_WIDE);
        enter_frames_quiescent(&mut hd);
        let (_frame_index, button_raw, _hi) = inspected_click(0);

        let _ = hd.tick();
        assert!(
            !slot_has_color(&mut hd, dp::SURFACE_SUNKEN, 4),
            "du-04 (b): no SURFACE_SUNKEN band before a row is expanded"
        );

        focus_frame_pane(&mut hd);
        press(&mut hd, Key::ArrowDown); // select row 0
        press(&mut hd, Key::Space); // expand

        let selected = with_frame_pane(&hd, |p| p.0.selected());
        assert_eq!(
            selected,
            Some(0),
            "du-04 (b): ArrowDown must select the top row; got {selected:?}"
        );
        assert!(
            with_frame_pane(&hd, |p| p.0.is_expanded()),
            "du-04 (b): Space must expand the selected row"
        );

        let detail = with_frame_pane(&hd, |p| p.rows().first().map(|r| r.detail.clone()))
            .expect("du-04 (b): the top row must project a detail band");
        let (k0, v0) = detail
            .first()
            .cloned()
            .expect("du-04 (b): the detail band must have a first kv row");
        assert_eq!(
            k0, "events",
            "du-04 (b): the first detail kv row is `events`"
        );
        assert!(
            v0.contains("mouse"),
            "du-04 (b): the events row must name the click's event kind; got {v0:?}"
        );
        assert!(
            v0.contains(&format!("#{button_raw}")),
            "du-04 (b): the events row must name the claiming button by id #{button_raw} \
             (the FrameRecord's claimed_by); got {v0:?}. A None here means the click did \
             not route to the button — a real defect, not a test artifact"
        );

        let _ = hd.tick();
        assert!(
            slot_has_color(&mut hd, dp::SURFACE_SUNKEN, 4),
            "du-04 (b): expanding a row must paint a SURFACE_SUNKEN detail band"
        );

        dump(&mut hd, "frames_detail_band_1000x650");
    });
}

// ─── (c) ms cell token threshold: 4→PRIMARY, 13→WARN, 25→DANGER ─────────────
#[test]
fn du04_ms_cell_token_maps_to_duration_threshold() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        reset_bridge();
        let mut hd = mount_devtools(WIN_WIDE);
        enter_frames_quiescent(&mut hd);

        inject(10, 4, None);
        inject(11, 13, None);
        inject(12, 25, None);

        let rows = with_frame_pane(&hd, |p| p.rows());
        assert_eq!(rows.len(), 3, "du-04 (c): three injected records render");
        assert_eq!(
            rows[0].ms_color(),
            dp::DANGER,
            "du-04 (c): the 25 ms (over-budget) record's ms cell must be DANGER"
        );
        assert_eq!(
            rows[1].ms_color(),
            dp::WARN,
            "du-04 (c): the 13 ms (near-budget) record's ms cell must be WARN"
        );
        assert_eq!(
            rows[2].ms_color(),
            dp::TEXT_PRIMARY,
            "du-04 (c): the 4 ms (fast) record's ms cell must be TEXT_PRIMARY"
        );

        let _ = hd.tick();
        assert!(
            slot_has_color(&mut hd, dp::DANGER, 24),
            "du-04 (c): the over-budget ms cell must paint a real DANGER pixel"
        );

        dump(&mut hd, "frames_ms_danger_1000x650");
    });
}

// ─── (d) Flame unmounts FramePane + turns demand off (ring stops growing) ───
#[test]
fn du04_flame_view_unmounts_pane_and_stops_demand() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        reset_bridge();
        // A ONE-harness witness: the DevTools window inspects ITSELF (its own
        // frames feed the ring), so it is mounted as `MAIN` — the two-harness
        // identity (card w5-68) is for witnesses with a separate inspected app.
        let mut hd = mount_devtools_as_main(WIN_WIDE);
        focus_root(&mut hd);

        cmd9(&mut hd);
        assert!(
            shown(&hd, "FramePane"),
            "du-04 (d): [Frames] mounts the Frame pane"
        );
        let before = devtools_bridge::frame_records().len();
        {
            let __w606_frame_count: u64 = 4;
            let _ = hd.now();
            for _ in 0..__w606_frame_count {
                let _ = hd.tick();
            }
        };
        let grown = devtools_bridge::frame_records().len();
        assert!(
            grown > before,
            "du-04 (d) precondition: with demand ON the ring must grow ({before} → {grown})"
        );

        cmd9(&mut hd);
        assert!(
            !shown(&hd, "FramePane"),
            "du-04 (d): switching back to [Flame] must hide the Frame pane"
        );
        assert!(
            shown(&hd, "FrameFlameGraphPane"),
            "du-04 (d): [Flame] re-mounts the flame graph"
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = hd.now();
            for _ in 0..__w606_frame_count {
                let _ = hd.tick();
            }
        };
        let frozen = devtools_bridge::frame_records().len();
        {
            let __w606_frame_count: u64 = 6;
            let _ = hd.now();
            for _ in 0..__w606_frame_count {
                let _ = hd.tick();
            }
        };
        let after = devtools_bridge::frame_records().len();
        assert_eq!(
            after, frozen,
            "du-04 (d): with the Frame pane hidden the demand is OFF and \
             frame_records() must stop growing ({frozen} → {after})"
        );
    });
}
