//! Two umbrella rules, read from the source:
//!
//! * nothing the documented umbrella exports is unconstructible: `Caret`
//!   stays (every text editor handle returns it from `caret_signal()`), but
//!   its constructor, its model-id accessor and the opaque `TextModelId` they
//!   name are editor plumbing, hidden from the documented surface;
//! * a default the umbrella's rustdoc names is something an app can reach: the
//!   stock `ViewportGestures::zoom_rate` is stated as a value, not as a link to
//!   a constant the app cannot name (a tuning constant is never public).

fn read(rel: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

#[test]
fn caret_stays_but_its_model_id_plumbing_is_hidden() {
    let lib = read("src/lib.rs");
    assert!(
        lib.contains("install_default_text_model_registry_factory, Caret, CursorPos"),
        "`Caret` stays: the editor handles return it from `caret_signal()`"
    );
    assert!(
        lib.contains("#[doc(hidden)]\npub use openapp_text::TextModelId;"),
        "`TextModelId` has no public constructor: its umbrella line is hidden"
    );
    assert_eq!(
        lib.matches("pub use openapp_text::TextModelId;").count(),
        1,
        "exactly one (hidden) umbrella line names `TextModelId`"
    );
    let caret = read("../openapp-text/src/caret.rs");
    for signature in [
        "pub fn new(model_id: TextModelId) -> Caret",
        "pub fn model_id(&self) -> TextModelId",
    ] {
        assert!(
            caret.contains(&format!("#[doc(hidden)]\n    {signature}")),
            "`{signature}` names `TextModelId` and is hidden from the app surface"
        );
    }
}

#[test]
fn the_default_zoom_rate_is_stated_not_linked_to_an_unreachable_constant() {
    let viewport = read("../openapp-scene/src/viewport.rs");
    assert!(
        !viewport.contains("[`DEFAULT_ZOOM_RATE`]"),
        "the `zoom_rate` rustdoc names no constant the app cannot reach"
    );
    assert!(
        !viewport.contains("pub const DEFAULT_ZOOM_RATE"),
        "the stock zoom rate is no public tuning constant"
    );
    assert!(viewport.contains("Default `0.01`"));
}
