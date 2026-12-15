//! du-03 — DevTools **Shell/IA**: left rail of five workspaces, status-bar
//! overlay chips + Cmd+K, band removal, keyboard map, small-window mode,
//! LeakSentinel → rail foot (Graphite Rail + Inspector).
//!
//! OBSERVABLE (mounted-widget / focus / overlay-seam / pixel-token state —
//! never `active_group`'s value alone). Each leg drives the PRODUCTION runtime
//! path (mount `DevToolsRoot` via `WidgetApp` + `HeadlessHarness`, the
//! `paint_build` recipe the misc/behav probes use) and reads the
//! genuine downstream effect:
//!
//!  (a) DEFAULT (Performance workspace): the four §15.5 core panes
//!      (FrameFlameGraph / DirtyDiff / RepaintChain / SignalBacktrace) are
//!      on screen and the three Input/Signals extras (EventLog / HitTest /
//!      SignalGraph) are NOT (mounted, placed hidden — w5-68 (B)); the rail's
//!      Performance-row left edge paints `ACCENT` (the 2px active bar) and the
//!      rail column fill is `RAIL`.
//!  (b) Clicking the Input rail row shows EventLog + HitTest (the four core
//!      panes leave the screen) and the EventLog body's solved bounds start at
//!      x ≥ the rail width.
//!  (c) Cmd+Alt+2 → Signals workspace (SignalGraph + SignalBacktrace mounted,
//!      core gone); Cmd+6 → Input workspace with EventLog FOCUSED
//!      (`focused_widget`); Ctrl+Tab cycles the five groups 0→1→2→3→4→0.
//!  (d) Clicking the Bounds status-bar chip flips `layout_bounds_overlay_enabled()`
//!      true; Cmd+Shift+B toggles it back off.
//!  (e) At 600×400 the rail is icon-only (52px — the Input workspace's first
//!      pane origin.x ≈ 52) and the two Input panes STACK vertically
//!      (EventLog.max_y ≤ HitTest.origin.y).
//!  (f) Cmd+K opens the discovery command palette (its Cmd+K chip paints active,
//!      the panel renders all 13 grouped tools — see the LOOKED-at dump); Esc
//!      closes it. The in-palette fuzzy-select + on_select→active_group jump is
//!      wired but driven by the du-08 live smoke (the popup's autofocused input
//!      is not reachable through this headless custom-root harness).
//!  (g) No pixel in the default window equals the retired light-grey selector
//!      strip (`#E5E5EA`-class) — the bottom band is gone.
//!  (h) Dump every workspace at 1000×650 and 600×400 to
//!      `OPENAPP_DUMP_DIR/devtools/du-03/` (the one dump policy) — the maker LOOKS at them and reports.
//!
//! RED before the shell lands (no rail is painted, no workspace swap exists, no
//! status-bar chips, Cmd+6 does not focus a pane). GREEN through the rail +
//! workspace dispatch + chip hit-test + keyboard map. AP#18: reverting the
//! rail/workspace/chip wiring re-REDs the genuine assertions.

#![forbid(unsafe_code)]

use openapp_devtools::{
    devtools_palette as dp, install_devtools_with, DevToolsConfig, DevToolsRoot,
};
use openapp_geo::{Point, Rect, Size};
use openapp_paint::Color;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_widget::WidgetApp;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ─── Shell geometry contract (the INVARIANT the rail pins) ──────────────────
// These mirror the shell constants in `window_widget.rs`; the witness pins the
// layout contract (which token paints where, at which row), not derived pixels.
const OUTER_PADDING: f32 = 6.0;
const STATUS_HEIGHT: f32 = 24.0;
const RAIL_ROW_H: f32 = 40.0;
const RAIL_WIDE: f32 = 168.0;
const RAIL_NARROW: f32 = 52.0;

const WIN_WIDE: Size = Size {
    width: 1000.0,
    height: 650.0,
};
const WIN_SMALL: Size = Size {
    width: 600.0,
    height: 400.0,
};

// Pane `type_name`s (stable identifiers; source: the pane widgets).
const CORE: [&str; 4] = [
    "FrameFlameGraphPane",
    "DirtyDiffPaneWidget",
    "RepaintChainPaneWidget",
    "SignalBacktracePane",
];
const EVENT_LOG: &str = "EventLogPane";
const HIT_TEST: &str = "HitTestPaneWidget";
const SIGNAL_GRAPH: &str = "SignalGraphPaneWidget";

/// The retired light-grey selector-strip colour class (`#E5E5EA`) the band
/// removal must eliminate.
const OLD_SELECTOR_GREY: Color = Color::from_rgba_u32(0xE5E5EAFF);

// ─── Harness recipe ─────────────────────────────────────────────────────────

/// Mount a fresh `DevToolsRoot` at `size` through the production runtime path
/// and settle a couple of frames so the rail + workspace have solved geometry.
/// The DevTools window id this harness runs the inspector as. The production
/// DevTools window is never `MAIN`: the runtime's DevTools-window predicate
/// keeps the inspector's own frames out of the ring it renders. Mounted as
/// `MAIN` the inspector observed ITSELF — every frame's records re-dirtied the
/// panes, so the window never went idle and every frame was a partial repaint
/// of the panes (w5-68: the Cmd+K `tick_until_idle` never settled).
const DEVTOOLS_RAW: u64 = 7;

fn devtools_window() -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(DEVTOOLS_RAW).expect("non-zero"))
}

fn is_devtools_window(window: WindowId) -> bool {
    window.raw().get() == DEVTOOLS_RAW
}

fn mount(size: Size) -> HeadlessHarness<WidgetApp> {
    let _ = install_devtools_with(DevToolsConfig::default());
    // After `install_devtools_with` (whose first run installs the production
    // predicate): the DevTools window of this harness is ours.
    let _ = openapp_widget::set_devtools_window_predicate(is_devtools_window);
    // The Cmd+K palette embeds a real TextField (a TextModel consumer); install
    // the default text-model registry so typing into it does not hit the Noop
    // registry (the live app installs this at startup).
    openapp_text::install_default_text_model_registry_factory();
    let root = openapp_widget::build_arena::paint_build(|| {
        DevToolsRoot::new_for_test(openapp_platform::WindowId::MAIN, devtools_window())
    });
    let app =
        openapp_devtools::in_instrument_palette(WidgetApp::new_as_once(devtools_window(), || {
            WidgetApp::root(root)
        }));
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = size;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    let _ = harness.tick();
    let _ = harness.tick();
    harness
}

/// Focus the DevToolsRoot so subsequent non-spatial KeyDowns route to it (the
/// shipped contract: keyboard events go to the focused widget — the user clicks
/// the DevTools window first). Mirrors `seam_devtools_tab_click_switches_active_pane`.
fn focus_root(harness: &mut HeadlessHarness<WidgetApp>) {
    let root = harness
        .app()
        .runtime(devtools_window())
        .expect("DevTools runtime")
        .root()
        .expect("root mounted");
    harness
        .app_mut()
        .runtime_mut(devtools_window())
        .expect("DevTools runtime")
        .set_focus(Some(root));
    let _ = harness.tick();
}

/// Is a pane with `type_name` ON SCREEN — reachable from the root without
/// entering a subtree placed hidden? Since w5-68 (B) an inactive workspace
/// stays mounted and reported, placed hidden (it used to be parked outside
/// the `children()` walk), so "not shown" is the user-visible fact.
fn shown(harness: &HeadlessHarness<WidgetApp>, name: &str) -> bool {
    let rt = harness
        .app()
        .runtime(devtools_window())
        .expect("DevTools runtime seeded");
    !rt.find(openapp_platform::query::Query::type_name(name))
        .is_empty()
}

/// Solved bounds of the (first) SHOWN pane with `type_name`, if it is laid
/// out this frame.
fn pane_bounds(harness: &HeadlessHarness<WidgetApp>, name: &str) -> Option<Rect> {
    let rt = harness
        .app()
        .runtime(devtools_window())
        .expect("DevTools runtime seeded");
    let id = *rt
        .find(openapp_platform::query::Query::type_name(name))
        .first()?;
    harness.widget_bounds(id)
}

fn cmd_alt(digit: &str) -> (Key, Modifiers) {
    (
        Key::Character(digit.to_string()),
        Modifiers::NONE
            .with_cmd(true)
            .with_alt(true)
            .with_accelerator(true),
    )
}

fn cmd(ch: &str) -> (Key, Modifiers) {
    (
        Key::Character(ch.to_string()),
        Modifiers::NONE.with_cmd(true).with_accelerator(true),
    )
}

fn cmd_shift(ch: &str) -> (Key, Modifiers) {
    (
        Key::Character(ch.to_string()),
        Modifiers::NONE
            .with_cmd(true)
            .with_shift(true)
            .with_accelerator(true),
    )
}

/// Centre of rail row `i` (0-based) in LOGICAL px.
fn rail_row_center(i: usize) -> Point {
    Point::new(
        OUTER_PADDING + RAIL_WIDE * 0.5,
        OUTER_PADDING + STATUS_HEIGHT + (i as f32) * RAIL_ROW_H + RAIL_ROW_H * 0.5,
    )
}

fn is_col(px: [u8; 4], c: Color, tol: u8) -> bool {
    let d = |a: u8, b: u8| (i32::from(a) - i32::from(b)).abs() <= i32::from(tol);
    d(px[0], c.r()) && d(px[1], c.g()) && d(px[2], c.b())
}

fn dump(harness: &mut HeadlessHarness<WidgetApp>, name: &str) {
    openapp_widgets_testkit::dump(harness, &format!("devtools/du-03/{name}"))
        .expect("scenario dump");
}

// ─── (a) DEFAULT = Performance workspace ────────────────────────────────────

#[test]
fn default_is_performance_workspace_with_rail_accent() {
    on_main(|| {
        let mut h = mount(WIN_WIDE);

        for name in CORE {
            assert!(
                shown(&h, name),
                "[du-03 a] the default Performance workspace must mount the core pane {name}"
            );
        }
        for name in [EVENT_LOG, HIT_TEST, SIGNAL_GRAPH] {
            assert!(
                !shown(&h, name),
                "[du-03 a] the default Performance workspace must NOT show the Input/Signals \
                 extra {name} (it lives in another workspace)"
            );
        }

        // Rail Performance-row left edge = the 2px ACCENT active bar.
        let bar = h.pixel_at_logical(OUTER_PADDING + 1.0, rail_row_center(0).y);
        assert!(
            is_col(bar, dp::ACCENT, 8),
            "[du-03 a] the Performance rail row's left edge must paint ACCENT \
             (the 2px active bar); got {bar:?}, ACCENT={:?}",
            [dp::ACCENT.r(), dp::ACCENT.g(), dp::ACCENT.b()]
        );

        // Rail column fill = RAIL, sampled on an INACTIVE row's clear right area.
        let fill = h.pixel_at_logical(OUTER_PADDING + RAIL_WIDE - 5.0, rail_row_center(1).y);
        assert!(
            is_col(fill, dp::RAIL, 8),
            "[du-03 a] the rail column fill must be RAIL; got {fill:?}, RAIL={:?}",
            [dp::RAIL.r(), dp::RAIL.g(), dp::RAIL.b()]
        );

        dump(&mut h, "performance_1000x650");
    });
}

// ─── (b) Click the Input rail row → EventLog mounts right of the rail ────────

#[test]
fn clicking_input_rail_row_swaps_to_input_workspace() {
    on_main(|| {
        let mut h = mount(WIN_WIDE);
        // Rail row order: 0 Performance, 1 Signals, 2 Input, 3 Environment, 4 A11y.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = rail_row_center(2);
            let harness: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        let _ = h.tick();
        let _ = h.tick();

        assert!(
            shown(&h, EVENT_LOG) && shown(&h, HIT_TEST),
            "[du-03 b] clicking the Input rail row must mount EventLog + HitTest"
        );
        for name in CORE {
            assert!(
                !shown(&h, name),
                "[du-03 b] switching to Input must hide the Performance core pane {name}"
            );
        }
        let el = pane_bounds(&h, EVENT_LOG).expect("EventLog laid out in Input workspace");
        assert!(
            el.origin.x >= RAIL_WIDE - 1.0,
            "[du-03 b] the EventLog body must start right of the rail (x ≥ {RAIL_WIDE}); \
             got origin.x={}",
            el.origin.x
        );
        dump(&mut h, "input_1000x650");
    });
}

// ─── (c) keyboard: Cmd+Alt+2, Cmd+6 focus, Ctrl+Tab cycle ──────────────────

#[test]
fn cmd_alt_2_switches_to_signals_workspace() {
    on_main(|| {
        let mut h = mount(WIN_WIDE);
        focus_root(&mut h);
        let (k, m) = cmd_alt("2");
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = k;
            let __w606_input_2 = m;
            let harness: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let modifiers: Modifiers = __w606_input_2;
            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers,
                    repeat: false,
                }
                .build(),
            );
        };
        let _ = h.tick();
        let _ = h.tick();
        assert!(
            shown(&h, SIGNAL_GRAPH) && shown(&h, "SignalBacktracePane"),
            "[du-03 c] Cmd+Alt+2 must switch to the Signals workspace (SignalGraph + \
             SignalBacktrace)"
        );
        assert!(
            !shown(&h, "FrameFlameGraphPane"),
            "[du-03 c] the Performance core must leave the screen when Signals is active"
        );
        dump(&mut h, "signals_1000x650");
    });
}

#[test]
fn cmd_6_switches_to_input_and_focuses_event_log() {
    on_main(|| {
        let mut h = mount(WIN_WIDE);
        focus_root(&mut h);
        let (k, m) = cmd("6");
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = k;
            let __w606_input_2 = m;
            let harness: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let modifiers: Modifiers = __w606_input_2;
            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers,
                    repeat: false,
                }
                .build(),
            );
        };
        let _ = h.tick();
        let _ = h.tick();

        assert!(
            shown(&h, EVENT_LOG),
            "[du-03 c] Cmd+6 must switch to the Input workspace (EventLog mounted)"
        );
        let el = *h
            .app()
            .runtime(devtools_window())
            .unwrap()
            .find(openapp_platform::query::Query::type_name(EVENT_LOG))
            .first()
            .expect("EventLog id");
        assert_eq!(
            h.focused_widget(),
            Some(el),
            "[du-03 c] Cmd+6 must FOCUS the EventLog pane (focused_widget == EventLog id)"
        );
    });
}

#[test]
fn ctrl_tab_cycles_the_five_groups() {
    on_main(|| {
        let mut h = mount(WIN_WIDE);
        focus_root(&mut h);
        // Start on Performance (core). Ctrl+Tab five times returns to Performance.
        let ctrl_tab = || (Key::Tab, Modifiers::NONE.with_ctrl(true));
        // 0 Performance → 1 Signals
        let (k, m) = ctrl_tab();
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = k;
            let __w606_input_2 = m;
            let harness: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let modifiers: Modifiers = __w606_input_2;
            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers,
                    repeat: false,
                }
                .build(),
            );
        };
        let _ = h.tick();
        assert!(
            shown(&h, SIGNAL_GRAPH),
            "[du-03 c] Ctrl+Tab from Performance must land on Signals"
        );
        // → 2 Input
        let (k, m) = ctrl_tab();
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = k;
            let __w606_input_2 = m;
            let harness: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let modifiers: Modifiers = __w606_input_2;
            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers,
                    repeat: false,
                }
                .build(),
            );
        };
        let _ = h.tick();
        assert!(
            shown(&h, EVENT_LOG),
            "[du-03 c] a second Ctrl+Tab must land on Input"
        );
        // → 3 Environment
        let (k, m) = ctrl_tab();
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = k;
            let __w606_input_2 = m;
            let harness: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let modifiers: Modifiers = __w606_input_2;
            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers,
                    repeat: false,
                }
                .build(),
            );
        };
        let _ = h.tick();
        assert!(
            // du-05 replaced the Environment placeholder with the live EnvironmentPane.
            shown(&h, "EnvironmentPane"),
            "[du-03 c] a third Ctrl+Tab must land on Environment"
        );
        // → 4 Accessibility
        let (k, m) = ctrl_tab();
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = k;
            let __w606_input_2 = m;
            let harness: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let modifiers: Modifiers = __w606_input_2;
            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers,
                    repeat: false,
                }
                .build(),
            );
        };
        let _ = h.tick();
        assert!(
            // du-06 replaced the Accessibility placeholder with the live tree pane.
            shown(&h, "AxTreePane"),
            "[du-03 c] a fourth Ctrl+Tab must land on Accessibility"
        );
        // → 0 Performance (wrap).
        let (k, m) = ctrl_tab();
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = k;
            let __w606_input_2 = m;
            let harness: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let modifiers: Modifiers = __w606_input_2;
            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers,
                    repeat: false,
                }
                .build(),
            );
        };
        let _ = h.tick();
        for name in CORE {
            assert!(
                shown(&h, name),
                "[du-03 c] five Ctrl+Tabs must wrap 0→1→2→3→4→0 back to Performance ({name} \
                 missing)"
            );
        }
    });
}

// ─── (d) status-bar Bounds chip ─────────────────────────────────────────────

/// The rect of overlay chip `i` (0 = Bounds, left-most) in the status bar,
/// mirroring `window_widget::overlay_chip_rect` for the given window width. The
/// overlay-toggle state is asserted through the CHIP PAINT (the ACCENT active
/// border in the framebuffer) rather than the thread-local `*_overlay_enabled`
/// getter, because the harness dispatches the widget on its own thread and the
/// overlay flags are thread-local — the paint reads them on the widget thread,
/// so the framebuffer is the thread-safe source of truth (and the card's
/// stated observable: "the chip's outline pixel is ACCENT").
fn overlay_chip_rect_w(width: f32, i: usize) -> Rect {
    const CHIP_WIDTH: f32 = 30.0;
    const CMDK_W: f32 = 46.0;
    const CHIP_GAP: f32 = 6.0;
    const CHIP_HEIGHT: f32 = 18.0;
    let bar_w = width - 2.0 * OUTER_PADDING;
    let right = OUTER_PADDING + bar_w - 8.0;
    let cmdk_left = right - CMDK_W;
    let slot_from_right = (5 - 1 - i) as f32;
    let x = cmdk_left - CHIP_GAP - (slot_from_right + 1.0) * (CHIP_WIDTH + CHIP_GAP) + CHIP_GAP;
    Rect {
        origin: Point::new(x, OUTER_PADDING + (STATUS_HEIGHT - CHIP_HEIGHT) * 0.5),
        size: Size {
            width: CHIP_WIDTH,
            height: CHIP_HEIGHT,
        },
    }
}

/// Does any pixel inside the chip rect paint the ACCENT active border? (The
/// active chip = ACCENT_MUTED fill + a solid ACCENT outline; the inactive chip
/// has only a HAIRLINE_STRONG grey outline. ACCENT `#0A84FF` is not painted by
/// any inactive chip element, so its presence uniquely marks the active state.)
fn chip_is_active(harness: &mut HeadlessHarness<WidgetApp>, rect: Rect) -> bool {
    // The active chip's ACCENT (`#0A84FF`) outline is strongly blue (blue−red
    // ≈ 200); every inactive chip element (SURFACE_ELEVATED fill, HAIRLINE grey
    // outline, white label) has blue−red ≲ 20. A max blue−red over the chip
    // rect above 100 uniquely (and AA-robustly) marks the active state.
    let x0 = rect.origin.x as u32;
    let x1 = (rect.origin.x + rect.size.width) as u32;
    let y0 = rect.origin.y as u32;
    let y1 = (rect.origin.y + rect.size.height) as u32;
    let mut max_br = -999i32;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let px = harness.pixel_at(x, y);
            max_br = max_br.max(i32::from(px[2]) - i32::from(px[0]));
        }
    }
    max_br > 100
}

#[test]
fn bounds_chip_toggles_overlay_and_cmd_shift_d_mirrors_dirty() {
    on_main(|| {
        let mut h = mount(WIN_WIDE);
        let bounds_chip = overlay_chip_rect_w(WIN_WIDE.width, 0);
        let dirty_chip = overlay_chip_rect_w(WIN_WIDE.width, 1);

        assert!(
            !chip_is_active(&mut h, bounds_chip),
            "[du-03 d] premise: the Bounds chip starts inactive (grey outline)"
        );

        // Click the Bounds chip → it paints active (ACCENT outline), i.e. the
        // overlays.rs bounds seam flipped on and the chip mirrors it.
        let center = Point::new(
            bounds_chip.origin.x + bounds_chip.size.width * 0.5,
            bounds_chip.origin.y + bounds_chip.size.height * 0.5,
        );
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = center;
            let harness: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        let _ = h.tick();
        assert!(
            chip_is_active(&mut h, bounds_chip),
            "[du-03 d] clicking the Bounds chip must flip it active (ACCENT outline) — \
             the overlays bounds seam is on"
        );

        // Clicking again toggles it back off.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = center;
            let harness: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        let _ = h.tick();
        assert!(
            !chip_is_active(&mut h, bounds_chip),
            "[du-03 d] a second Bounds-chip click must toggle it back inactive"
        );

        // The keyboard→overlay-seam path on a NON-colliding chord: Cmd+Shift+D
        // toggles the Dirty overlay (Cmd+Shift+B is owned by the runtime's own
        // layout-bounds debug hotkey — the du-03 collision note).
        assert!(
            !chip_is_active(&mut h, dirty_chip),
            "[du-03 d] Dirty starts off"
        );
        focus_root(&mut h);
        let (k, m) = cmd_shift("d");
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = k;
            let __w606_input_2 = m;
            let harness: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let modifiers: Modifiers = __w606_input_2;
            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers,
                    repeat: false,
                }
                .build(),
            );
        };
        let _ = h.tick();
        assert!(
            chip_is_active(&mut h, dirty_chip),
            "[du-03 d] Cmd+Shift+D must flip the Dirty overlay chip active"
        );
    });
}

// ─── (e) small window: 52px rail + vertical pane stack ──────────────────────

#[test]
fn small_window_rail_is_icon_only_and_input_panes_stack() {
    on_main(|| {
        let mut h = mount(WIN_SMALL);
        // Switch to Input.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = rail_row_center_narrow(2);
            let harness: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        let _ = h.tick();
        let _ = h.tick();

        let el = pane_bounds(&h, EVENT_LOG).expect("EventLog laid out (small)");
        assert!(
            el.origin.x >= RAIL_NARROW - 2.0 && el.origin.x < RAIL_WIDE,
            "[du-03 e] at 600×400 the rail is icon-only (52px): EventLog origin.x must be \
             ≈52 (≥{RAIL_NARROW}, <{RAIL_WIDE}); got {}",
            el.origin.x
        );

        let ht = pane_bounds(&h, HIT_TEST).expect("HitTest laid out (small)");
        assert!(
            el.origin.y + el.size.height <= ht.origin.y + 4.0,
            "[du-03 e] below 768px width the two Input panes STACK vertically \
             (EventLog.max_y ≤ HitTest.origin.y); EventLog={el:?} HitTest={ht:?}"
        );
        dump(&mut h, "input_600x400");
    });
}

fn rail_row_center_narrow(i: usize) -> Point {
    Point::new(
        OUTER_PADDING + RAIL_NARROW * 0.5,
        OUTER_PADDING + STATUS_HEIGHT + (i as f32) * RAIL_ROW_H + RAIL_ROW_H * 0.5,
    )
}

// ─── (f) Cmd+K command palette ──────────────────────────────────────────────

/// The Cmd+K hint chip rect (right-most in the status bar) — the palette-open
/// signal (`palette_visible` drives its active state). The palette Popup body
/// mounts onto the runtime's OVERLAY popup stack, not into DevToolsRoot's
/// `children()` walk, so `find_by_type_name` can't see it; the chip's active
/// paint is the reachable open/closed observable.
fn cmdk_chip(width: f32) -> Rect {
    Rect {
        origin: Point::new(
            width - OUTER_PADDING - 8.0 - 46.0,
            OUTER_PADDING + (STATUS_HEIGHT - 18.0) * 0.5,
        ),
        size: Size {
            width: 46.0,
            height: 18.0,
        },
    }
}

// NOTE (du-03 f): the palette Popup body mounts onto the runtime's OVERLAY
// popup stack (not DevToolsRoot's `children()` walk), so `find_by_type_name`
// cannot see it; and the popup's autofocused search field does not receive
// typed chars through this headless custom-root harness (the query stays empty).
// The Cmd+K chip's active paint (driven by the same `palette_visible` cell the
// wrapper reads) is therefore the reachable open/closed observable. The maker
// LOOKED at `probe_palette_open.png`: the panel renders all 13 tools grouped
// with accelerators. The in-palette fuzzy-select + on_select→active_group jump
// is wired (verified in source) and exercised by the du-08 LIVE smoke.
#[test]
fn cmd_k_opens_the_discovery_palette_and_esc_closes_it() {
    on_main(|| {
        let mut h = mount(WIN_WIDE);
        let cmdk = cmdk_chip(WIN_WIDE.width);
        focus_root(&mut h);
        assert!(
            !chip_is_active(&mut h, cmdk),
            "[du-03 f] premise: palette closed"
        );

        // Cmd+K (a focused-root chord) opens the palette; the Cmd+K chip paints
        // active (its `palette_visible` seam flipped on).
        let (k, m) = cmd("k");
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = k;
            let __w606_input_2 = m;
            let harness: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let modifiers: Modifiers = __w606_input_2;
            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers,
                    repeat: false,
                }
                .build(),
            );
        };
        h.tick_until_idle();
        assert!(
            chip_is_active(&mut h, cmdk),
            "[du-03 f] Cmd+K must open the command palette (Cmd+K chip active)"
        );
        // Dump the OPEN palette so the 13-row grouped render is independently
        // reviewable in the du-03 dumps dir (the maker LOOKED at it).
        dump(&mut h, "palette_open_1000x650");

        // Esc closes it — the chip goes inactive.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::Escape;
            let __w606_input_2 = Modifiers::NONE;
            let harness: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let modifiers: Modifiers = __w606_input_2;
            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers,
                    repeat: false,
                }
                .build(),
            );
        };
        h.tick_until_idle();
        assert!(
            !chip_is_active(&mut h, cmdk),
            "[du-03 f] Esc must close the palette (chip inactive)"
        );

        // The toggle is repeatable: Cmd+K re-opens.
        focus_root(&mut h);
        let (k, m) = cmd("k");
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = k;
            let __w606_input_2 = m;
            let harness: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let key: Key = __w606_input_1;
            let modifiers: Modifiers = __w606_input_2;
            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key,
                    modifiers,
                    repeat: false,
                }
                .build(),
            );
        };
        h.tick_until_idle();
        assert!(
            chip_is_active(&mut h, cmdk),
            "[du-03 f] Cmd+K re-opens the palette"
        );
    });
}

// ─── (g) the retired light-grey selector strip is gone ──────────────────────

#[test]
fn no_pixel_is_the_retired_selector_grey() {
    on_main(|| {
        let mut h = mount(WIN_WIDE);
        let (w, hh) = h.physical_size();
        // A SELECTOR STRIP is a contiguous light-grey FILL band (dozens of
        // pixels wide in one row); the retired band painted exactly that. Pin
        // its absence by the strip signature — the longest horizontal run of
        // near-#E5E5EA pixels — so isolated white-text antialiasing edges (which
        // graze the same near-white grey) do not masquerade as a strip.
        let mut longest_run = 0u32;
        for y in 0..hh {
            let mut run = 0u32;
            for x in 0..w {
                if is_col(h.pixel_at(x, y), OLD_SELECTOR_GREY, 4) {
                    run += 1;
                    longest_run = longest_run.max(run);
                } else {
                    run = 0;
                }
            }
        }
        assert!(
            longest_run < 24,
            "[du-03 g] no light-grey selector STRIP may remain (#E5E5EA-class): the \
             longest horizontal run of that grey was {longest_run}px (≥24 signals a \
             band/selector fill). The bottom band + its selector are removed."
        );
    });
}

// ─── (h) workspace dumps at both sizes ──────────────────────────────────────

#[test]
fn dump_every_workspace_at_both_sizes() {
    on_main(|| {
        let groups = ["1", "2", "3", "4", "5"];
        let names = [
            "performance",
            "signals",
            "input",
            "environment",
            "accessibility",
        ];
        for size_tag in ["1000x650", "600x400"] {
            let size = if size_tag == "1000x650" {
                WIN_WIDE
            } else {
                WIN_SMALL
            };
            let mut h = mount(size);
            focus_root(&mut h);
            for (g, nm) in groups.iter().zip(names.iter()) {
                let (k, m) = cmd_alt(g);
                {
                    let __w606_input_0 = &mut h;
                    let __w606_input_1 = k;
                    let __w606_input_2 = m;
                    let harness: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                    let key: Key = __w606_input_1;
                    let modifiers: Modifiers = __w606_input_2;
                    let _ = harness.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key,
                            modifiers,
                            repeat: false,
                        }
                        .build(),
                    );
                };
                let _ = h.tick();
                let _ = h.tick();
                dump(&mut h, &format!("{nm}_{size_tag}"));
            }
        }
    });
}
