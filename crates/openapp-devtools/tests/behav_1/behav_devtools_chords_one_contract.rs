//! One DevTools keyboard contract on every host.
//!
//! Every DevTools chord is authored over the accelerator: Cmd on macOS, Ctrl
//! on Windows and Linux. The workspace-group chord adds Alt (Option on
//! macOS): accelerator+Alt+1..5. The platform translator sets the virtual
//! `accelerator` bit together with its concrete twin (`cmd` on macOS, `ctrl`
//! elsewhere), so on Windows and Linux every accelerator chord also carries
//! `ctrl`. A group-select branch keyed on a held `ctrl` therefore swallows
//! every chord off macOS (Ctrl+3 selected a group instead of emphasising a
//! core pane; Ctrl+9, Ctrl+E and Ctrl+Shift+D did nothing).
//!
//! The witness builds each chord's modifiers the way the translator does for
//! each `Platform` (accelerator plus its concrete twin), dispatches it to the
//! focused DevTools root through the headless runtime, and reads the action's
//! observable effect: the mounted workspace, the live root's emphasis and
//! view state, the focused pane, the overlay flags.

#![forbid(unsafe_code)]

use openapp_devtools::{install_devtools_with, DevToolsConfig, DevToolsRoot};
use openapp_geo::{Platform, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_widget::WidgetApp;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const DEVTOOLS_RAW: u64 = 7;

fn devtools_window() -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(DEVTOOLS_RAW).expect("non-zero"))
}

fn is_devtools_window(window: WindowId) -> bool {
    window.raw().get() == DEVTOOLS_RAW
}

fn mount() -> HeadlessHarness<WidgetApp> {
    let _ = install_devtools_with(DevToolsConfig::default());
    let _ = openapp_widget::set_devtools_window_predicate(is_devtools_window);
    openapp_text::install_default_text_model_registry_factory();
    let root = openapp_widget::build_arena::paint_build(|| {
        DevToolsRoot::new_for_test(WindowId::MAIN, devtools_window())
    });
    let app =
        openapp_devtools::in_instrument_palette(WidgetApp::new_as_once(devtools_window(), || {
            WidgetApp::root(root)
        }));
    let mut harness = openapp_widgets_testkit::MountSpec::new(Size {
        width: 1000.0,
        height: 650.0,
    })
    .unpainted()
    .install(app);
    let _ = harness.tick();
    let _ = harness.tick();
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
    harness
}

/// The modifier set the platform translator delivers for an accelerator chord
/// on `platform`: the virtual accelerator plus its concrete twin.
fn chord(platform: Platform, shift: bool, alt: bool) -> Modifiers {
    let mods = Modifiers::NONE
        .with_accelerator(true)
        .with_shift(shift)
        .with_alt(alt);
    if platform.accelerator_is_command() {
        mods.with_cmd(true)
    } else {
        mods.with_ctrl(true)
    }
}

fn press(h: &mut HeadlessHarness<WidgetApp>, ch: &str, modifiers: Modifiers) {
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key: Key::Character(ch.to_string()),
            modifiers,
            repeat: false,
        }
        .build(),
    );
    let _ = h.tick();
    let _ = h.tick();
}

fn shown(h: &HeadlessHarness<WidgetApp>, name: &str) -> bool {
    !h.app()
        .runtime(devtools_window())
        .expect("DevTools runtime")
        .find(openapp_platform::query::Query::type_name(name))
        .is_empty()
}

fn live_root<R>(h: &HeadlessHarness<WidgetApp>, read: impl FnOnce(&DevToolsRoot) -> R) -> R {
    let runtime = h
        .app()
        .runtime(devtools_window())
        .expect("DevTools runtime");
    let root = runtime.root().expect("root mounted");
    let arena = runtime.arena();
    let widget = arena.get(root).expect("root resolves");
    read(
        (widget as &dyn std::any::Any)
            .downcast_ref::<DevToolsRoot>()
            .expect("the harness root is a DevToolsRoot"),
    )
}

fn focused_is(h: &HeadlessHarness<WidgetApp>, name: &str) -> bool {
    let rt = h
        .app()
        .runtime(devtools_window())
        .expect("DevTools runtime");
    let found = rt.find(openapp_platform::query::Query::type_name(name));
    let id = found.first().copied();
    id.is_some() && h.focused_widget() == id
}

/// Reads one overlay's enabled flag.
type OverlayFlag = fn() -> bool;

/// Every documented chord reaches its action on `platform`. Collects every
/// miss so one run names all of them.
fn every_chord_reaches_its_action(platform: Platform) {
    let mut misses: Vec<String> = Vec::new();
    let mut check = |ok: bool, what: &str| {
        if !ok {
            misses.push(what.to_string());
        }
    };

    // accelerator+Alt+1..5 — select the workspace group.
    {
        let mut h = mount();
        let plain = chord(platform, false, false);
        let group = chord(platform, false, true);
        for (digit, pane) in [
            ("2", "SignalGraphPaneWidget"),
            ("3", "EventLogPane"),
            ("4", "EnvironmentPane"),
            ("5", "AxTreePane"),
            ("1", "FrameFlameGraphPane"),
        ] {
            press(&mut h, digit, group);
            check(
                shown(&h, pane),
                &format!("accelerator+Alt+{digit} must select the group showing {pane}"),
            );
        }

        // accelerator+1..4 — emphasise a Performance core pane (from any group).
        for (digit, tab) in [("3", 2usize), ("2", 1), ("4", 3), ("1", 0)] {
            press(&mut h, digit, plain);
            check(
                live_root(&h, DevToolsRoot::active_tab) == tab,
                &format!("accelerator+{digit} must emphasise core pane {tab}"),
            );
        }

        // accelerator+9 — toggle the Performance [Flame | Frames] view.
        let before = live_root(&h, DevToolsRoot::flame_or_frames);
        press(&mut h, "9", plain);
        check(
            live_root(&h, DevToolsRoot::flame_or_frames) != before,
            "accelerator+9 must toggle the Flame/Frames view",
        );

        // accelerator+E — the Environment workspace.
        press(&mut h, "e", plain);
        check(
            shown(&h, "EnvironmentPane"),
            "accelerator+E must select the Environment workspace",
        );

        // accelerator+6/7/8 — switch workspace and focus the pane.
        press(&mut h, "6", plain);
        check(
            focused_is(&h, "EventLogPane"),
            "accelerator+6 must focus the Event Log pane",
        );
        press(&mut h, "7", plain);
        check(
            focused_is(&h, "HitTestPaneWidget"),
            "accelerator+7 must focus the Hit Test pane",
        );
        press(&mut h, "8", plain);
        check(
            shown(&h, "SignalGraphPaneWidget"),
            "accelerator+8 must select the Signals workspace",
        );

        // accelerator+Shift+<letter> — overlay toggles.
        let overlay = chord(platform, true, false);
        let flags: [(&str, OverlayFlag); 4] = [
            ("d", openapp_devtools::dirty_region_overlay_enabled),
            ("h", openapp_devtools::hit_test_overlay_enabled),
            ("o", openapp_devtools::fps_overlay_enabled),
            ("u", openapp_devtools::focus_overlay_enabled),
        ];
        for (letter, read) in flags {
            let before = read();
            press(&mut h, letter, overlay);
            check(
                read() != before,
                &format!("accelerator+Shift+{letter} must toggle its overlay"),
            );
        }
    }

    assert!(
        misses.is_empty(),
        "{platform:?}: DevTools chords that did not reach their action: {misses:#?}"
    );
}

#[test]
fn devtools_chords_reach_their_actions_on_macos() {
    on_main(|| every_chord_reaches_its_action(Platform::MacOs));
}

#[test]
fn devtools_chords_reach_their_actions_on_windows() {
    on_main(|| every_chord_reaches_its_action(Platform::Windows));
}

#[test]
fn devtools_chords_reach_their_actions_on_linux() {
    on_main(|| every_chord_reaches_its_action(Platform::Linux));
}
