//! audit-2026-09 A5-11 WITNESS — `bidi` is OPT-IN, not a DEFAULT feature, so
//! openapp-i18n's DEFAULT build carries no `openapp-text` edge and its
//! documented Layer-3 position holds.
//!
//! THE BUG: `openapp-i18n/Cargo.toml` had `default = ["bidi"]`, and the `bidi`
//! feature is this crate's SOLE `openapp-text` edge. openapp-text is a Layer-4
//! crate (it depends on openapp-widget / openapp-paint / skia), so a default-on
//! `bidi` inverted the layer direction — every default build of the Layer-3
//! i18n crate pulled Layer-4 openapp-text.
//!
//! THE FIX: `default = []`; `bidi` stays available as an explicit opt-in.
//!
//! Band-aid-immune observable (AP#15, source-presence idiom): this test reads
//! the crate's OWN committed `Cargo.toml` and asserts the `[features]` `default`
//! set does NOT list `bidi` (while the `bidi` feature itself still exists as an
//! opt-in). This is manifest ground truth — independent of which features the
//! test binary happens to be built with. Re-adding `bidi` to `default` turns
//! this RED.
//!
//! (The dependency-tree consequence — `cargo tree -p openapp-i18n` shows no
//! openapp-text by default, `--features bidi` shows it — is verified at the
//! build layer; this witness pins the manifest invariant that drives it.)

use std::path::Path;

/// Read the crate's committed manifest at compile-time-known `CARGO_MANIFEST_DIR`.
fn manifest_text() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("could not read {}: {e}", path.display()))
}

/// Extract the RHS of the first `default = [ ... ]` key inside the `[features]`
/// section (a single-line array, as this manifest writes it).
fn features_default_line(manifest: &str) -> String {
    let mut in_features = false;
    for line in manifest.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with('[') {
            // A new section header: we are in [features] only while the header
            // is exactly that.
            in_features = trimmed.starts_with("[features]");
            continue;
        }
        if in_features && trimmed.starts_with("default") {
            // `default = [...]` — return the whole line for inspection.
            return line.to_string();
        }
    }
    panic!("no `default = ...` key found in the [features] section of Cargo.toml");
}

#[test]
fn bidi_is_not_a_default_feature() {
    let manifest = manifest_text();
    let default_line = features_default_line(&manifest);
    assert!(
        !default_line.contains("bidi"),
        "A5-11: `bidi` must NOT be in openapp-i18n's default feature set (it is \
         the sole openapp-text edge and would invert the crate's Layer-3 \
         position). Found: `{default_line}`"
    );
}

#[test]
fn bidi_feature_still_exists_as_opt_in() {
    let manifest = manifest_text();
    // The opt-in must remain available for consumers that need the
    // base-direction re-export (the umbrella + the widget stack request it).
    assert!(
        manifest
            .lines()
            .any(|l| l.trim_start().starts_with("bidi") && l.contains("dep:openapp-text")),
        "the `bidi = [\"dep:openapp-text\"]` opt-in feature must still exist"
    );
}
