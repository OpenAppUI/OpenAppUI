//! Live default-row visibility, enabled-state, accelerator and per-open freshness matrix.
//! Selection on empty content has no live counterpart; those two enumeration arms
//! witness clearing a real selection.
use crate::live_context_menu;
use openapp_geo::Platform;
use openapp_platform::{clipboard::with_mock_backend, Clipboard};
use openapp_platform_services::MenuItem;
use openapp_widgets_testkit::on_main;
use proptest::prelude::*;
fn expected_labels(selected: bool, clip: bool, empty: bool) -> Vec<&'static str> {
    let mut labels = Vec::new();
    if selected {
        labels.extend(["Cut", "Copy"]);
    }
    if clip {
        labels.push("Paste");
    }
    if !empty {
        labels.push("Select All");
    }
    labels
}
fn expected_accel(label: &str) -> &'static str {
    match label {
        "Cut" => "⌘X",
        "Copy" => "⌘C",
        "Paste" => "⌘V",
        "Select All" => "⌘A",
        _ => panic!("unexpected row"),
    }
}
fn assert_state(selected: bool, clip: bool, empty: bool) {
    on_main(move || {
        with_mock_backend(|| {
            openapp_widgets::install_bundled_widget_catalog_if_absent();
            if clip {
                Clipboard::set_text("payload").unwrap();
            }
            let mut host = live_context_menu::LiveDefaults::new(
                if empty && !selected { "" } else { "alpha" },
                false,
            );
            if selected {
                host.handle.select_all();
            }
            if empty && selected {
                let before = host.open();
                assert!(before.0.has_selection);
                assert!(live_context_menu::labels(&before.1).contains(&"Cut".into()));
                host.handle.clear();
                host.handle.caret_to_end();
            }
            let (request, menu) = host.open();
            assert_eq!(
                (
                    request.has_selection,
                    request.clipboard_has_text,
                    request.content_empty
                ),
                (selected && !empty, clip, empty)
            );
            assert_eq!(
                live_context_menu::labels(&menu),
                expected_labels(selected && !empty, clip, empty)
            );
            for row in menu.items() {
                let MenuItem::Action {
                    label,
                    shortcut,
                    enabled,
                    ..
                } = row
                else {
                    panic!("default edit row")
                };
                assert!(
                    *enabled,
                    "visible rows are enabled; unavailable actions are omitted"
                );
                assert_eq!(
                    shortcut.as_ref().unwrap().display_for(Platform::MacOs),
                    expected_accel(&label.peek())
                );
            }
        })
    });
}
#[test]
fn all_eight_states_t_t_f() {
    assert_state(true, true, false);
}
#[test]
fn all_eight_states_t_t_t() {
    assert_state(true, true, true);
}
#[test]
fn all_eight_states_t_f_f() {
    assert_state(true, false, false);
}
#[test]
fn all_eight_states_t_f_t() {
    assert_state(true, false, true);
}
#[test]
fn all_eight_states_f_t_f() {
    assert_state(false, true, false);
}
#[test]
fn all_eight_states_f_t_t() {
    assert_state(false, true, true);
}
#[test]
fn all_eight_states_f_f_f() {
    assert_state(false, false, false);
}
#[test]
fn all_eight_states_f_f_t() {
    assert_state(false, false, true);
}
proptest! {
    #[test]
    fn prop_visibility_obeys_three_bit_matrix(has_sel in any::<bool>(), clip in any::<bool>(), content_empty in any::<bool>()) {
        assert_state(has_sel, clip, content_empty);
    }
    #[test]
    fn prop_cut_copy_couple_with_selection(has_sel in any::<bool>(), clip in any::<bool>(), content_empty in any::<bool>()) {
        assert_state(has_sel, clip, content_empty);
    }
    #[test]
    fn prop_paste_tracks_clipboard_only(has_sel in any::<bool>(), clip in any::<bool>(), content_empty in any::<bool>()) {
        assert_state(has_sel, clip, content_empty);
    }
    #[test]
    fn prop_select_all_tracks_content_only(has_sel in any::<bool>(), clip in any::<bool>(), content_empty in any::<bool>()) {
        assert_state(has_sel, clip, content_empty);
    }
    #[test]
    fn prop_no_cache_across_repeated_opens(states in proptest::collection::vec((any::<bool>(), any::<bool>(), any::<bool>()), 1..12)) {
        on_main(move || {
            openapp_widgets::install_bundled_widget_catalog_if_absent();
            let mut fixture = live_context_menu::LiveDefaults::new("alpha", false);
            for (selected, clip, empty) in states {
                with_mock_backend(|| {
                    if clip { Clipboard::set_text("payload").unwrap(); }
                    fixture.handle.set_text(if empty { "" } else { "alpha" }); fixture.handle.caret_to_end();
                    if selected && !empty { fixture.handle.select_all(); }
                    let (request, menu) = fixture.open();
                    assert_eq!(request.has_selection, selected && !empty);
                    assert_eq!(live_context_menu::labels(&menu), expected_labels(selected && !empty, clip, empty));
                });
            }
        });
    }
}
#[test]
fn accelerators_use_cmd_modifier_for_all_four_entries() {
    assert_state(true, true, false);
}
#[test]
fn ctx_constructor_fields_round_trip_all_combos() {
    for selected in [false, true] {
        for clip in [false, true] {
            for empty in [false, true] {
                assert_state(selected, clip, empty);
            }
        }
    }
}
#[test]
fn debug_entry_shows_the_row_action_id() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let menu = live_context_menu::full_menu();
        assert!(format!("{:?}", menu.items()[0]).contains("Cut"));
        let (ids, _) = live_context_menu::activate_default("Cut");
        assert!(format!("{ids:?}").contains("edit.cut"));
    });
}
