//! **progress-parts — the progress widgets, RangeSlider and Dial take their
//! styling through kind-typed PART builders (AP#15 source-presence).**
//!
//! `docs/build/style-axes/progress-parts.md`. Per-instance styling is ONLY
//! Styled / Styleable / a kind-typed `<part>_style` builder (owner ruling:
//! three axes, no informal builders). Today:
//!
//! - `ProgressBar::color(..)` colors the fill and `ProgressSpinner::color(..)`
//!   the arc — informal, single-color builders on a multi-part anatomy;
//! - `RangeSlider` and `Dial` paint the Slider's anatomy with NO override path
//!   at all.
//!
//! Target surface (Slider's names and kinds where the anatomy is the same):
//!
//! | widget | part builders | kind |
//! |---|---|---|
//! | ProgressBar | `track_style`, `fill_style` | `SurfaceStyle` |
//! | ProgressSpinner | `track_style`, `arc_style` | `RingStyle` (a `HairlineStyle` without inset; api-h3 A31) |
//! | RangeSlider | `track_style`, `track_fill_style`, `thumb_style` | `SurfaceStyle` |
//! | Dial | `track_style`, `indicator_style` | `SurfaceStyle` |
//!
//! The behavior witnesses (part isolation, all-unset identity, live signal
//! repaint, the accent default) need the builders to exist and land with the
//! implementation (`progress_parts_behavior`).
//!
//! AP#18: removing a builder (or re-adding `.color`) re-REDs its arm.

#![forbid(unsafe_code)]

fn src(file: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join(file);
    let raw =
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    // Comment-blind, whitespace-canonical: a doc mention never satisfies a
    // signature, and rustfmt wrapping never breaks one.
    xtask::walk::lex(&raw)
        .expect("source-presence input must lex")
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace("( ", "(")
        .replace(" )", ")")
        .replace(", )", ")")
}

/// `pub fn <name>(mut self, style: <Kind>) -> Self` or the `self` receiver.
fn has_part_builder(code: &str, name: &str, kind: &str) -> bool {
    ["mut self", "self"].iter().any(|recv| {
        code.contains(&format!("pub fn {name}({recv}, style: {kind}) -> Self"))
            || code.contains(&format!(
                "pub fn {name}({recv}, style: openapp_widget::{kind}) -> Self"
            ))
    })
}

fn check(file: &str, parts: &[(&str, &str)]) -> Vec<String> {
    let code = src(file);
    parts
        .iter()
        .filter(|(name, kind)| !has_part_builder(&code, name, kind))
        .map(|(name, kind)| format!("{file}: missing `pub fn {name}(.., style: {kind}) -> Self`"))
        .collect()
}

#[test]
fn progress_widgets_take_kind_typed_parts() {
    let missing = check(
        "progress.rs",
        &[
            ("track_style", "SurfaceStyle"),
            ("fill_style", "SurfaceStyle"),
            ("track_style", "RingStyle"),
            ("arc_style", "RingStyle"),
        ],
    );
    assert!(
        missing.is_empty(),
        "progress-parts:\n  {}",
        missing.join("\n  ")
    );
}

#[test]
fn progress_widgets_have_no_color_builder() {
    let code = src("progress.rs");
    assert!(
        !code.contains("pub fn color("),
        "progress-parts: `ProgressBar::color` / `ProgressSpinner::color` must be \
         deleted — the fill / arc color is the `fill_style` / `arc_style` part"
    );
}

#[test]
fn range_slider_takes_the_slider_parts() {
    let missing = check(
        "range_slider.rs",
        &[
            ("track_style", "SurfaceStyle"),
            ("track_fill_style", "SurfaceStyle"),
            ("thumb_style", "SurfaceStyle"),
        ],
    );
    assert!(
        missing.is_empty(),
        "progress-parts:\n  {}",
        missing.join("\n  ")
    );
}

#[test]
fn dial_takes_track_and_indicator_parts() {
    let missing = check(
        "dial.rs",
        &[
            ("track_style", "SurfaceStyle"),
            ("indicator_style", "SurfaceStyle"),
        ],
    );
    assert!(
        missing.is_empty(),
        "progress-parts:\n  {}",
        missing.join("\n  ")
    );
}
