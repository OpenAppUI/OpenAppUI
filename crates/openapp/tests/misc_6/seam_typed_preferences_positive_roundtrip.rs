//! The umbrella's `typed-preferences` feature, positive outcome: a typed value
//! round-trips through `openapp::Preferences` to `Some(value)`, and the value's
//! serde derive is named through `openapp::serde` alone. An umbrella-only app
//! needs no serde dependency of its own to use typed preferences.

use openapp::Preferences;

#[derive(openapp::serde::Serialize, openapp::serde::Deserialize, Debug, PartialEq)]
#[serde(crate = "openapp::serde")]
struct WindowGeom {
    w: u32,
    h: u32,
    title: String,
}

#[test]
fn seam_typed_preferences_value_roundtrips_to_some_through_the_umbrella() {
    // A test-unique app id, so the store is isolated from every other test.
    let app_id = "openapp-test.seam-typed-preferences-umbrella";
    let mut prefs = Preferences::reset(app_id);
    let geom = WindowGeom {
        w: 1280,
        h: 800,
        title: "umbrella".to_string(),
    };
    prefs.set("geom", &geom);

    let read: Option<WindowGeom> = prefs.get("geom");
    assert_eq!(
        read,
        Some(geom),
        "a just-set typed value decodes to Some, value-exact"
    );

    // Absent key stays None (guards against a stub get answering a default).
    let absent: Option<WindowGeom> = prefs.get("no-such-key");
    assert!(absent.is_none(), "an absent key must read None");

    Preferences::reset(app_id);
}
