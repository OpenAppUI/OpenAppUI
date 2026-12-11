//! **The find chords fire when the OS reports the letter in upper case.**
//!
//! A keyboard reports a shifted letter as its upper-case character: on macOS
//! winit reads `charactersIgnoringModifiers`, which keeps Shift, so
//! Cmd+Shift+G arrives as `Key::Character("G")`. Caps Lock does the same to an
//! unshifted Cmd+G and Cmd+F. The physical-key fallback only rewrites
//! non-ASCII characters, so the runtime sees the upper-case letter as is.
//!
//! The find-previous chord compared the character with a lower-case `"g"`, so
//! Cmd+Shift+G never stepped back; Cmd+G and Cmd+F under Caps Lock were inert
//! the same way. Every key below is fed through the real input translator
//! (`HeadlessHarness::raw_key`) exactly as winit hands it over.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::sync::Once;

use openapp::{column, spacer_of, text_field, EditHistory, WidgetApp, WindowId};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::{Key, Modifiers, Point};
use openapp_test_worker::on_main;

fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(openapp::install_default_factories);
}

fn ticks(harness: &mut HeadlessHarness<WidgetApp>, n: usize) {
    for _ in 0..n {
        let _ = harness.tick();
    }
}

/// Press and release `letter` with `mods` through the real translator; `text`
/// is what winit puts in `KeyEvent::text` (nothing for a command chord).
fn chord(harness: &mut HeadlessHarness<WidgetApp>, letter: &str, mods: Modifiers) {
    let _ = harness.raw_key(Key::Character(letter.to_string()), true, mods, None);
    let _ = harness.raw_key(Key::Character(letter.to_string()), false, mods, None);
}

fn accel() -> Modifiers {
    Modifiers::NONE.with_cmd(true).with_accelerator(true)
}

fn bar_index(harness: &mut HeadlessHarness<WidgetApp>) -> Option<Option<usize>> {
    harness
        .app_mut()
        .inner_mut()
        .runtime_mut(WindowId::MAIN)
        .expect("runtime for MAIN")
        .find_bar_view()
        .map(|view| view.current_match_index_for_test())
}

/// A document with three matches for "a", focused, the find bar surfaced by
/// the chord `surface` and the query set (match index 0).
fn three_matches(surface: (&str, Modifiers)) -> HeadlessHarness<WidgetApp> {
    install_defaults();
    let doc = text_field(EditHistory::new(openapp::GapBuffer::from(
        "a a a".to_string(),
    )))
    .build();
    let app = WidgetApp::new_once(|| WidgetApp::root(column().child(spacer_of(500.0)).child(doc)));
    let mut harness = openapp_widgets_testkit::MountSpec::new(DEFAULT_SIZE)
        .unpainted()
        .install(app);
    ticks(&mut harness, 3);
    let _ = harness.click_at(Point::new(20.0, 512.0));
    ticks(&mut harness, 2);
    assert!(
        harness
            .app()
            .inner()
            .runtime(WindowId::MAIN)
            .and_then(|rt| rt.find_target_id_for_test())
            .is_some(),
        "fixture: the clicked document field must be the find target"
    );
    chord(&mut harness, surface.0, surface.1);
    ticks(&mut harness, 1);
    {
        let rt = harness
            .app_mut()
            .inner_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("runtime for MAIN");
        let mut view = rt.find_bar_view().unwrap_or_else(|| {
            panic!(
                "the find chord {:?} (with {:?}) must surface the find bar",
                surface.0, surface.1
            )
        });
        view.set_search_query("a");
        assert_eq!(
            view.match_count_for_test(),
            3,
            "fixture: 'a' matches three times in 'a a a'"
        );
        assert_eq!(
            view.current_match_index_for_test(),
            Some(0),
            "fixture: a new query starts at match 0"
        );
    }
    ticks(&mut harness, 2);
    harness
}

/// Cmd+Shift+G arrives as "G": it must step back from the first match to the
/// last (find previous wraps).
#[test]
fn cmd_shift_g_reported_upper_case_finds_previous() {
    on_main(|| {
        let mut harness = three_matches(("f", accel()));
        chord(&mut harness, "G", accel().with_shift(true));
        assert_eq!(
            bar_index(&mut harness),
            Some(Some(2)),
            "Cmd+Shift+G (reported as \"G\") must run find previous: from match 0 it wraps to \
             the last match (index 2). It stayed put: the chord compared with a lower-case \"g\""
        );
        // The lower-case spelling a synthetic event might carry still works.
        chord(&mut harness, "g", accel().with_shift(true));
        assert_eq!(
            bar_index(&mut harness),
            Some(Some(1)),
            "Cmd+Shift+g must also find previous"
        );
    });
}

/// Caps Lock: Cmd+G arrives as "G" without Shift and must find next.
#[test]
fn cmd_g_under_caps_lock_finds_next() {
    on_main(|| {
        let mut harness = three_matches(("f", accel()));
        chord(&mut harness, "G", accel());
        assert_eq!(
            bar_index(&mut harness),
            Some(Some(1)),
            "Cmd+G reported as \"G\" (Caps Lock) must run find next (index 0 -> 1)"
        );
    });
}

/// Caps Lock: Cmd+F arrives as "F" and must surface the find bar.
#[test]
fn cmd_f_under_caps_lock_surfaces_the_find_bar() {
    on_main(|| {
        let mut harness = three_matches(("F", accel()));
        assert_eq!(
            bar_index(&mut harness),
            Some(Some(0)),
            "the bar Cmd+F (\"F\") surfaced is live"
        );
    });
}
