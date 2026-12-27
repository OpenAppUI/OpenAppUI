//! RED-first actual paint-active arguments after shell writes and pane inversion.
use openapp_devtools::{
    capture_chip_paints_for_test, ChipPaintForTest, DevToolsRoot, FrameFlameGraphPane,
    HitTestPaneWidget,
};
use openapp_geo::space::{Committed, Point, Window};
use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{EventResult, Key, Modifiers, MouseButton, WindowId};
use openapp_widget::WidgetApp;
fn key(h: &mut HeadlessHarness<WidgetApp>, letter: &str, shift: bool) {
    let root = h.app().runtime(h.window_id()).unwrap().root().unwrap();
    let window = h.window_id();
    h.app_mut()
        .runtime_mut(window)
        .unwrap()
        .set_focus(Some(root));
    assert_eq!(
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Character(letter.into()),
                modifiers: Modifiers::NONE
                    .with_cmd(true)
                    .with_accelerator(true)
                    .with_shift(shift),
                repeat: false,
            }
            .build()
        ),
        EventResult::Handled
    );
}
fn paints(h: &mut HeadlessHarness<WidgetApp>) -> Vec<ChipPaintForTest> {
    capture_chip_paints_for_test(|| {
        h.tick();
    })
}
fn native(h: &HeadlessHarness<WidgetApp>, chip: ChipPaintForTest) -> Point<Window> {
    let rt = h.app().runtime(h.window_id()).unwrap();
    let p = Point::<Committed>::new(
        chip.rect.origin.x + chip.rect.size.width / 2.0,
        chip.rect.origin.y + chip.rect.size.height / 2.0,
    );
    let arena = rt.arena();
    let w = arena.get(chip.widget).unwrap() as &dyn std::any::Any;
    rt.with_geometry_frame_for_test(chip.widget, |frame| {
        if let Some(w) = w.downcast_ref::<DevToolsRoot>() {
            w.native_committed_point_for_test(frame, p)
        } else if let Some(w) = w.downcast_ref::<FrameFlameGraphPane>() {
            w.native_committed_point_for_test(frame, p)
        } else {
            w.downcast_ref::<HitTestPaneWidget>()
                .unwrap()
                .native_committed_point_for_test(frame, p)
        }
    })
    .flatten()
    .expect("live chip owner projection")
}
fn press(h: &mut HeadlessHarness<WidgetApp>, chip: ChipPaintForTest) {
    let pos = native(h, chip);
    assert_eq!(
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        ),
        EventResult::Handled
    );
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseUp {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
}
fn pane_chip(
    h: &HeadlessHarness<WidgetApp>,
    records: &[ChipPaintForTest],
    fps: bool,
) -> ChipPaintForTest {
    let rt = h.app().runtime(h.window_id()).unwrap();
    let arena = rt.arena();
    *records
        .iter()
        .find(|c| {
            arena.get(c.widget).is_some_and(|w| {
                w.type_name()
                    == if fps {
                        "FrameFlameGraphPane"
                    } else {
                        "HitTestPaneWidget"
                    }
            })
        })
        .expect("shown pane chip was painted")
}
fn exercise(fps: bool, shortcut: bool) {
    crate::common::on_main(move || {
        openapp_devtools::set_fps_overlay_enabled(false);
        openapp_devtools::set_hit_test_overlay_enabled(false);
        let _ =
            openapp_devtools::install_devtools_with(openapp_devtools::DevToolsConfig::default());
        let tool = WindowId::from_raw(std::num::NonZeroU64::new(7).unwrap());
        openapp_widget::set_devtools_window_predicate(|id| id.raw().get() == 7);
        let app = openapp_devtools::in_instrument_palette(WidgetApp::new_as(tool, move || {
            WidgetApp::root(openapp_widget::build_arena::paint_build(|| {
                DevToolsRoot::new_for_test(WindowId::MAIN, tool)
            }))
        }));
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 1100.0,
            height: 720.0,
        })
        .unpainted()
        .install(app);
        let mut initial = paints(&mut h);
        if !fps {
            key(&mut h, "7", false);
            initial = paints(&mut h);
        }
        assert!(!pane_chip(&h, &initial, fps).active, "off initially");
        if shortcut {
            key(&mut h, if fps { "o" } else { "h" }, true);
        } else {
            let root = h.app().runtime(h.window_id()).unwrap().root().unwrap();
            let shell: Vec<_> = initial
                .iter()
                .filter(|c| c.widget == root)
                .copied()
                .collect();
            assert_eq!(
                shell.len(),
                6,
                "five real status-bar overlays plus command chip"
            );
            press(&mut h, shell[if fps { 3 } else { 2 }]);
        }
        assert!(if fps {
            openapp_devtools::fps_overlay_enabled()
        } else {
            openapp_devtools::hit_test_overlay_enabled()
        });
        let on = paints(&mut h);
        let chip = pane_chip(&h, &on, fps);
        assert!(
            chip.active,
            "pane paint must use the active shared flag after shell/shortcut write"
        );
        let out = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/style-axes-evidence/u4-15")
            .join(format!(
                "{}-{}",
                if fps { "fps" } else { "hit" },
                if shortcut { "shortcut" } else { "status" }
            ));
        openapp_widgets_testkit::dump::dump_with_traces(&mut h, &out, None).unwrap();
        press(&mut h, chip);
        assert!(
            !(if fps {
                openapp_devtools::fps_overlay_enabled()
            } else {
                openapp_devtools::hit_test_overlay_enabled()
            }),
            "pane press inverts current truth"
        );
        let off = paints(&mut h);
        assert!(
            !pane_chip(&h, &off, fps).active,
            "off paint follows pane press"
        );
        openapp_devtools::set_fps_overlay_enabled(false);
        openapp_devtools::set_hit_test_overlay_enabled(false);
    });
}
#[test]
fn fps_status_bar_then_pane() {
    exercise(true, false);
}
#[test]
fn fps_shortcut_then_pane() {
    exercise(true, true);
}
#[test]
fn hit_status_bar_then_pane() {
    exercise(false, false);
}
#[test]
fn hit_shortcut_then_pane() {
    exercise(false, true);
}
#[test]
fn source_has_no_second_pane_overlay_signal() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    for path in [
        "src/inner/panes_widget/flame_graph.rs",
        "src/inner/panes_widget/hit_test.rs",
    ] {
        let s = std::fs::read_to_string(root.join(path)).unwrap();
        let live = strip_comments_and_strings(&s);
        assert!(
            !live.contains("fps_overlay_enabled: Signal<bool>")
                && !live.contains("hit_test_overlay_enabled: Signal<bool>"),
            "{path} duplicates shared overlay truth"
        );
    }
}

pub(crate) fn strip_comments_and_strings(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .code()
        .to_owned()
}

fn pane_signal(src: &str) -> bool {
    let live = strip_comments_and_strings(src);
    live.contains("fps_overlay_enabled: Signal<bool>")
        || live.contains("hit_test_overlay_enabled: Signal<bool>")
}
#[test]
fn detector_controls() {
    assert!(pane_signal("fps_overlay_enabled: Signal<bool>,"));
    assert!(pane_signal("hit_test_overlay_enabled: Signal<bool>,"));
    assert!(!pane_signal(
        "// fps_overlay_enabled: Signal<bool>\n/* hit_test_overlay_enabled: Signal<bool> */"
    ));
    assert!(!pane_signal(
        "let s = \"fps_overlay_enabled: Signal<bool>\";"
    ));
    assert!(!pane_signal(
        "let active = overlays::fps_overlay_enabled();"
    ));
}

fn shared_flag_wakes(fps: bool) {
    crate::common::on_main(move || {
        let _scope = openapp_signals::SignalScope::new();
        let set: fn(bool) = if fps {
            openapp_devtools::set_fps_overlay_enabled
        } else {
            openapp_devtools::set_hit_test_overlay_enabled
        };
        set(false);
        openapp_signals::SignalRuntime::flush();
        assert!(
            !openapp_signals::SignalRuntime::has_pending(),
            "settled precondition"
        );
        set(true);
        assert!(
            openapp_signals::SignalRuntime::has_pending(),
            "shared overlay flag must wake paint without a pane-local Signal"
        );
        openapp_signals::SignalRuntime::flush();
        assert!(!openapp_signals::SignalRuntime::has_pending());
        set(true);
        assert!(
            !openapp_signals::SignalRuntime::has_pending(),
            "setting unchanged state stays idle"
        );
        set(false);
    });
}
#[test]
fn shared_fps_flag_wakes_without_a_pane_signal() {
    shared_flag_wakes(true);
}
#[test]
fn shared_hit_flag_wakes_without_a_pane_signal() {
    shared_flag_wakes(false);
}
