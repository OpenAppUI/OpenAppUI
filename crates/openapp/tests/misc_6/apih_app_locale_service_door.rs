//! The app's own `LocaleService` is reachable from `WidgetApp`.
//!
//! `WidgetApp::new` builds the app-global locale service, binds the window
//! direction of every `Auto` window and the OS-language bridge to it, and used
//! to keep it private. An app that wanted an in-app language switch had to
//! install a second service, which moved the strings but left window direction
//! and OS changes on the hidden one. The door pinned here is
//! `WidgetApp::locale_service`, which hands out the app's own service (a handle
//! sharing its signals), so `set_locale` on it switches strings AND direction.
//!
//! The observable is the rendered public-API baseline `api/openapp.txt`; the
//! behavioural witness for the same door is
//! `behav_app_locale_service_switches_strings_and_direction`.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::path::PathBuf;

fn baseline() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../api/openapp.txt");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

#[test]
fn widget_app_hands_out_its_own_locale_service() {
    let api = baseline();
    let wanted = "openapp::WidgetApp::locale_service: fn(&self) -> openapp::LocaleService";
    assert!(
        api.lines().any(|line| line == wanted),
        "api/openapp.txt has no line `{wanted}`; lines for the item: {:?}",
        api.lines()
            .filter(|l| l.starts_with("openapp::WidgetApp::locale_service"))
            .collect::<Vec<_>>()
    );
}
