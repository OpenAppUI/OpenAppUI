//! **A find bar comes from the window — no process-wide factory** (card
//! `w5-148`).
//!
//! The find bar used to be built through a process-wide factory that an app had
//! to install before its first window (`openapp::WidgetApp::new` did; a bare
//! `openapp_widget::WidgetApp` — every widgets test, a custom `App` — did not).
//! Without it the arena's registry was a no-op twin, and ⌘F mounted a bar that
//! painted nothing in a window-sized box: an invisible popup that took the
//! window.
//!
//! Find is a WINDOW capability (findable-v2 C4: every visible widget is
//! searchable), so the bar has one source — the window
//! (`WidgetApp::with_find_bar`):
//! - a focused TextArea, ⌘F → its bar, at its anchored rect, inked;
//! - a TextArea never focused, ⌘F → the no-target bar (Pitfall 16: it still
//!   surfaces), inked;
//! - a window with no find bar, ⌘F → no popup at all, and the chord is not
//!   handled (it propagates);
//! - the same window given the framework's bar → a bar that counts the
//!   button's "OK" (C4: a labeled button is searchable).
//!
//! Nothing here installs anything process-wide: every app is the bare
//! `openapp_widget` one.
//!
//! RED before the card: the no-bar window mounts the invisible window-sized
//! bar and handles ⌘F.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{Rect, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{EventResult, Key, Modifiers};
use openapp_text::EditHistory;
use openapp_widget::WidgetApp;
use openapp_widgets::{button, column, find_bar_surface, text_area};

use crate::common::on_main;

const W: Size = Size {
    width: 640.0,
    height: 360.0,
};

fn install_catalog() {
    let i18n_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n");
    openapp_i18n::install_translator(std::rc::Rc::new(
        openapp_i18n::FluentTranslator::from_roots(&[openapp_geo::Locale::EN_US], &[i18n_dir])
            .expect("en-US catalog"),
    ));
}

/// The bar's committed rect, if a find bar is surfaced.
fn bar_rect(h: &HeadlessHarness<WidgetApp>) -> Option<Rect> {
    h.app()
        .runtime(h.window_id())
        .expect("rt")
        .find_bar_content_bounds_for_test()
}

/// ⌘F in `app` (after `focus` focuses its first focusable, if asked): the
/// problem, if any, with the bar the window shows.
fn opens_an_inked_bar(name: &str, app: WidgetApp, focus: bool) -> Option<String> {
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = W;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    if focus {
        h.press_key(Key::Tab);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }
    let before = h.snapshot();
    h.dispatch_event(&{
        openapp_platform::input_recipe::KeyDown {
            key: Key::Character("f".to_string()),
            modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
            repeat: false,
        }
        .build()
    });
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let after = h.snapshot();
    let Some(bar) = bar_rect(&h) else {
        return Some(format!("{name}: ⌘F surfaced no find bar"));
    };
    if bar.size.width >= W.width - 1.0 || bar.size.height >= W.height - 1.0 {
        return Some(format!(
            "{name}: the find bar takes {bar:?} — the window, not its anchored rect"
        ));
    }
    match before.diff(&after).bbox_logical() {
        Some(ink) if ink.intersects(bar) => None,
        other => Some(format!(
            "{name}: the find bar at {bar:?} painted nothing there (changed: {other:?})"
        )),
    }
}

// SEAM-TEST-TAXONOMY: cell=D4 × L5; kind=finding; mechanism=bare openapp_widget::WidgetApp apps, nothing installed process-wide: a focused and a never-focused TextArea in a window given the framework's bar (`with_find_bar(find_bar_surface)`), ⌘F → a find bar at its anchored rect (not the window), inked (the no-target bar for the never-focused one, Pitfall 16); a window with NO bar, ⌘F → no popup and the chord unhandled (it propagates); the same window given the bar → the bar counts the button's "OK" (C4); RED before w5-148 — the no-op registry mounted an invisible window-sized bar and handled ⌘F — closed by w5-148
#[test]
fn a_find_bar_comes_from_the_window_without_a_factory() {
    on_main(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
        install_catalog();
        let mut out = Vec::new();
        let area = || {
            WidgetApp::new(|| {
                WidgetApp::root(
                    text_area(EditHistory::new(openapp_text::GapBuffer::from(
                        "the quick the".to_owned(),
                    )))
                    .build(),
                )
            })
            .with_find_bar(find_bar_surface)
        };
        out.extend(opens_an_inked_bar("a focused TextArea", area(), true));
        out.extend(opens_an_inked_bar(
            "a never-focused TextArea",
            area(),
            false,
        ));
        let buttons = || WidgetApp::new(|| WidgetApp::root(column().child(button("OK"))));
        // No find bar: no popup at all, and ⌘F propagates.
        let mut h = HeadlessHarness::new(buttons(), W);
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let result = h.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        if result == EventResult::Handled {
            out.push("no find bar: ⌘F was handled — it must propagate".to_owned());
        }
        if let Some(bar) = bar_rect(&h) {
            out.push(format!(
                "no find bar: ⌘F still surfaced a find bar at {bar:?}"
            ));
        }
        let popups = h.mounted_popup_ids();
        if !popups.is_empty() {
            out.push(format!(
                "no find bar: ⌘F left {} popup(s) on the stack",
                popups.len()
            ));
        }
        // The same window given the framework's bar: the button is searchable.
        let mut h = HeadlessHarness::new(buttons().with_find_bar(find_bar_surface), W);
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        h.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let window = h.window_id();
        match h.app_mut().runtime_mut(window).expect("rt").find_bar_view() {
            None => out.push("a window given the bar: ⌘F surfaced none".to_owned()),
            Some(mut view) => {
                view.set_search_query("OK");
                if view.match_count_for_test() != 1 {
                    out.push(format!(
                        "a window given the bar: \"OK\" counts {} match(es) — the button's label is one (C4)",
                        view.match_count_for_test()
                    ));
                }
            }
        }
        assert!(
            out.is_empty(),
            "[w5-148] {} problem(s):\n{}",
            out.len(),
            out.join("\n")
        );
    });
}
