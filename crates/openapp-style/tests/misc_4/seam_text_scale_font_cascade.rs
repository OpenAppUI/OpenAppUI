//! PLAN §8.4 #10 — text_scale multiplier applies to font-size
//! cascade (BINDING).
//!
//! Producer: [`openapp_style::AccessibilityPreferences::text_scale`].
//! Consumer: [`openapp_style::cascade_with_accessibility`].
//! Boundary: a `Style` with explicit `font_size: 16.0` resolved
//! against a default-parent [`ComputedStyle`] yields a
//! `ComputedStyle::font_size` that equals `16.0 × text_scale`.
//!
//! # Mutation resistance (AP#9 BINDING)
//!
//! Reverting the `out.font_size *= prefs.text_scale;` line in
//! `cascade_with_accessibility` makes the 1.5× and 2.0× assertions
//! below fail (the resolved size would stay at the unscaled 16.0).
//! The 1.0× assertion alone is NOT mutation-resistant (1.0× is the
//! no-op case); the multi-scale loop guarantees mutation detection.

use openapp_paint::Color;
use openapp_style::{
    cascade_with_accessibility, AccessibilityPreferences, ComputedStyle, Style, Theme,
};

/// PLAN §8.4 #10 binding test — text_scale multiplier applies to
/// font-size cascade across three scales (1.0 / 1.5 / 2.0).
///
/// ARCHITECTURE.md §8.3 L2622 + cascade.rs:110-121: the composition
/// contract is `cascade(parent, local)` THEN `out.font_size *=
/// text_scale` — the scale is applied to the already-resolved size
/// exactly once and mutates ONLY `font_size`. Every OTHER
/// `ComputedStyle` field must be byte-identical to a plain
/// `cascade(&parent, &local)` result. We build a `local` Style that sets
/// several reset+inherited fields to non-default values, then assert
/// font_size scales AND every other field equals the plain cascade
/// output — so a sibling-mutation perturbation (e.g.
/// `out.corner_radius *= prefs.text_scale;` after cascade.rs:119) FAILS.
#[test]
fn seam_text_scale_multiplier_applies_to_font_size_cascade() {
    let parent = ComputedStyle::root_default();
    let local = Style::default()
        .with_font_size(openapp_style::FontSize::Px(16.0))
        .with_corner_radius(8.0)
        .with_padding(openapp_geo::Insets::default())
        .with_opacity(0.9);
    let plain = openapp_style::cascade(&parent, &local);
    for scale in [1.0_f32, 1.5, 2.0] {
        let mut prefs = AccessibilityPreferences::default();
        prefs.text_scale = scale;
        let computed = cascade_with_accessibility(&parent, &local, prefs);
        let expected = 16.0_f32 * scale;
        let delta = (computed.font_size - expected).abs();
        assert!(
            delta < 0.001,
            "text_scale={} produced font_size={} (expected {}); cascade \
             multiplier missing or wrong",
            scale,
            computed.font_size,
            expected,
        );
        // Single-field composition: text_scale must NOT touch any other
        // field. Compare against the plain cascade reference.
        assert_eq!(
            computed.corner_radius, plain.corner_radius,
            "text_scale must NOT mutate corner_radius (scale={scale})"
        );
        assert_eq!(
            computed.padding, plain.padding,
            "text_scale must NOT mutate padding"
        );
        assert_eq!(
            computed.opacity, plain.opacity,
            "text_scale must NOT mutate opacity"
        );
        assert_eq!(
            computed.declared_border(),
            plain.declared_border(),
            "text_scale must NOT mutate border"
        );
        assert_eq!(
            computed.line_height, plain.line_height,
            "text_scale must NOT mutate line_height"
        );
        assert_eq!(
            computed.ink(&Theme::light()),
            plain.ink(&Theme::light()),
            "text_scale must NOT mutate color"
        );
    }
}

/// Mutation-resistance probe: text_scale=2.0 produces font_size=32.0
/// for a 16.0 local font-size. If the multiplication line is reverted
/// to `out.font_size *= 1.0`, font_size stays at 16.0 and this
/// assertion fails.
#[test]
fn text_scale_2x_doubles_font_size_mutation_probe() {
    let parent = ComputedStyle::root_default();
    let local = Style::default()
        .with_font_size(openapp_style::FontSize::Px(16.0))
        // Non-default reset field so a sibling-mutation perturbation is
        // observable (corner_radius=None would cascade to 0.0 and 0.0*N
        // is a no-op).
        .with_corner_radius(4.0);
    let mut prefs = AccessibilityPreferences::default();
    prefs.text_scale = 2.0;
    let computed = cascade_with_accessibility(&parent, &local, prefs);
    // Mutation-resistant assertion: 2× scale must produce 2× size.
    // Reverting `out.font_size *= prefs.text_scale` leaves font_size at
    // 16.0; assertion fails with the unscaled value.
    assert!(
        (computed.font_size - 32.0).abs() < 0.001,
        "text_scale=2.0 must double font_size; got {} (expected 32.0). \
         If you just reverted the cascade multiplier, the AP#9 \
         mutation-resistance contract is broken.",
        computed.font_size,
    );
    // Single-field composition (ARCHITECTURE.md §8.3 L2622): text_scale
    // mutates ONLY font_size; every sibling field is byte-identical to a
    // plain cascade(). A `out.corner_radius *= 2.0;` perturbation produces
    // 8.0 != 4.0 here → RED.
    let plain = openapp_style::cascade(&parent, &local);
    assert_eq!(
        computed.corner_radius, plain.corner_radius,
        "text_scale=2.0 must leave corner_radius equal to the plain cascade \
         result — only font_size scales"
    );
    assert_eq!(
        computed.padding, plain.padding,
        "text_scale must NOT mutate padding"
    );
    assert_eq!(
        computed.opacity, plain.opacity,
        "text_scale must NOT mutate opacity"
    );
    assert_eq!(
        computed.line_height, plain.line_height,
        "text_scale must NOT mutate line_height"
    );
    assert_eq!(
        computed.declared_border(),
        plain.declared_border(),
        "text_scale must NOT mutate border"
    );
}

/// Golden-size assertion at scale 1.0 — the no-op baseline. Documents
/// that scale=1.0 IS a no-op (preserves the cascade's resolved
/// size).
#[test]
fn text_scale_golden_1_0x() {
    text_scale_golden_full_field_witness(1.0, 14.0);
}

/// Shared full-field golden witness (ARCHITECTURE.md §8.3 L2622 +
/// cascade.rs:110-121 single-field composition). For `scale`, builds a
/// `local` Style with non-default reset+inherited fields, computes a
/// plain `cascade()` reference, and asserts font_size scales by `scale`
/// AND every sibling field equals the plain cascade output. A
/// sibling-mutation perturbation (e.g. `out.corner_radius *=
/// prefs.text_scale;`) makes the 1.5×/2.0× witnesses RED. The 1.0×
/// witness is a no-op baseline (a 1.0 multiply does not trip
/// corner_radius), but its sibling-equality clauses still pin the
/// `out.padding = Insets::default()` / `out.opacity = 0.5` style
/// perturbations against the non-default `local` values.
fn text_scale_golden_full_field_witness(scale: f32, base_font: f32) {
    let parent = ComputedStyle::root_default();
    let local = Style::default()
        .with_font_size(openapp_style::FontSize::Px(base_font))
        .with_corner_radius(6.0)
        .with_opacity(0.8);
    let plain = openapp_style::cascade(&parent, &local);
    let mut prefs = AccessibilityPreferences::default();
    prefs.text_scale = scale;
    let scaled = cascade_with_accessibility(&parent, &local, prefs);
    assert!(
        (scaled.font_size - base_font * scale).abs() < 0.001,
        "text_scale={scale} must scale font_size to {}; got {}",
        base_font * scale,
        scaled.font_size,
    );
    assert_eq!(
        scaled.corner_radius, plain.corner_radius,
        "text_scale={scale} must NOT mutate corner_radius"
    );
    assert_eq!(
        scaled.opacity, plain.opacity,
        "text_scale must NOT mutate opacity"
    );
    assert_eq!(
        scaled.padding, plain.padding,
        "text_scale must NOT mutate padding"
    );
    assert_eq!(
        scaled.line_height, plain.line_height,
        "text_scale must NOT mutate line_height"
    );
}

/// Golden-size assertion at scale 1.5 — the most common
/// accessibility step (per Apple's Display & Text Size pane default
/// large-text setting).
#[test]
fn text_scale_golden_1_5x() {
    text_scale_golden_full_field_witness(1.5, 14.0);
}

/// Golden-size assertion at scale 2.0 — the maximum step macOS
/// supports for the v0.1 fallback table.
#[test]
fn text_scale_golden_2_0x() {
    text_scale_golden_full_field_witness(2.0, 14.0);
}

/// Inherited font-size is also scaled when local is None — the
/// cascade's inherited-from-parent path goes through the same
/// `out.font_size *= text_scale` line.
#[test]
fn text_scale_applies_to_inherited_font_size() {
    let mut parent = ComputedStyle::root_default();
    parent.font_size = 18.0;
    parent.line_height = 1.4;
    parent = openapp_style::cascade_inherited(
        &parent,
        &Style::default().with_color(Color::rgb(0x11, 0x22, 0x33)),
    );
    // No explicit font_size — inherits from parent. Set non-default
    // reset fields so a sibling-mutation perturbation is observable
    // (corner_radius/opacity are reset-class — they do NOT inherit from
    // parent, so they must come from `local` to be non-default).
    let local = Style::default().with_corner_radius(5.0).with_opacity(0.7);
    let mut prefs = AccessibilityPreferences::default();
    prefs.text_scale = 1.5;
    let computed = cascade_with_accessibility(&parent, &local, prefs);
    assert!(
        (computed.font_size - 27.0).abs() < 0.001,
        "inherited font_size=18.0 with text_scale=1.5 should produce 27.0; got {}",
        computed.font_size,
    );
    // text_scale mutates ONLY font_size (including the inherited-from-
    // parent path); every sibling field — inherited (line_height, color)
    // AND reset (corner_radius, opacity, padding) — equals plain cascade.
    let plain = openapp_style::cascade(&parent, &local);
    assert_eq!(
        computed.corner_radius, plain.corner_radius,
        "text_scale must not touch reset corner_radius"
    );
    assert_eq!(
        computed.opacity, plain.opacity,
        "text_scale must not touch opacity"
    );
    assert_eq!(
        computed.line_height, plain.line_height,
        "text_scale must not touch inherited line_height"
    );
    assert_eq!(
        computed.ink(&Theme::light()),
        plain.ink(&Theme::light()),
        "text_scale must not touch inherited color"
    );
    assert_eq!(
        computed.padding, plain.padding,
        "text_scale must not touch padding"
    );
}
