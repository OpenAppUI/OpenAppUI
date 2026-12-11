//! **anti-vapor feature-coverage seam — `serde` positive outcome.**
//!
//! The `serde` feature activates `Preferences::get::<T>` / `set::<T>`
//! (typed toml-encoded values over the bytes store). This seam pins the
//! POSITIVE path — a typed struct round-trips to `Some(value)` — named
//! to the `seam_<feature>_*` convention the anti-vapor scanner matches.

use openapp_platform_services::Preferences;

#[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq)]
struct WindowGeom {
    w: u32,
    h: u32,
    title: String,
}

#[test]
fn seam_serde_typed_value_roundtrips_to_some() {
    // `load` with a test-unique app id (isolated store; no collision with
    // other tests in this binary).
    let mut prefs = Preferences::load("openapp-test.seam-serde-roundtrip")
        .expect("a current-format preferences store");
    let geom = WindowGeom {
        w: 1280,
        h: 800,
        title: "seam".to_string(),
    };
    prefs.set("geom", &geom);

    let read: Option<WindowGeom> = prefs.get("geom");
    assert!(
        read.is_some(),
        "a just-set typed value must decode to Some; got None"
    );
    assert_eq!(read.unwrap(), geom, "the round-trip is value-exact");

    // Absent key stays None (guards against a stub get returning a default).
    let absent: Option<WindowGeom> = prefs.get("no-such-key");
    assert!(absent.is_none(), "an absent key must read None");
}
