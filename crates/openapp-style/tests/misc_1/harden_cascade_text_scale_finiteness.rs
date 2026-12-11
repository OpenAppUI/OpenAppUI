//! CARD B fix[2] — `cascade_with_accessibility` MUST never let a
//! non-finite / non-positive `text_scale` produce a garbage
//! `ComputedStyle::font_size`.
//!
//! ROOT DEFECT (worklist fix_items[2], cascade.rs:152): the line
//! `out.font_size *= prefs.text_scale` multiplied by an UNVALIDATED
//! public `f32`. A `text_scale` of `NaN` / `±Inf` / `0.0` / a negative
//! value / `f32::MAX` propagated straight into `ComputedStyle::font_size`
//! (and from there into the unguarded `openapp-text` font-size setter).
//!
//! FIX (defense at the cascade edge):
//! `let scale = if prefs.text_scale.is_finite() && prefs.text_scale > 0.0
//!     { prefs.text_scale } else { 1.0 };`  then multiply.
//!
//! # AP#18 revert-replay
//!
//! At HEAD (before the guard) every hostile case below produces a
//! NON-finite or non-positive font_size → RED. After the guard each
//! falls back to a finite, positive size → GREEN. Reverting the guard
//! re-REDs.
//!
//! The companion `seam_text_scale_font_cascade.rs` proves the guard is a
//! NO-OP for finite scales 1.0 / 1.5 / 2.0 (those stay green), so this
//! file's fallback cannot be a blunt `font_size = default` band-aid.

use openapp_style::{cascade_with_accessibility, AccessibilityPreferences, ComputedStyle, Style};

/// Every hostile `text_scale` must yield a finite, strictly-positive
/// resolved `font_size`. RED at HEAD on every case (the raw multiply
/// emits NaN / ±Inf / 0.0 / negative / a non-finite-on-overflow product).
#[test]
fn cascade_with_accessibility_finitizes_hostile_text_scale() {
    let parent = ComputedStyle::root_default();
    let local = Style::default().with_font_size(openapp_style::FontSize::Px(16.0));

    let hostile = [
        ("NaN", f32::NAN),
        ("+Inf", f32::INFINITY),
        ("-Inf", f32::NEG_INFINITY),
        ("zero", 0.0_f32),
        ("negative", -2.0_f32),
        ("f32::MAX", f32::MAX),
    ];

    for (label, scale) in hostile {
        let mut prefs = AccessibilityPreferences::default();
        prefs.text_scale = scale;
        let computed = cascade_with_accessibility(&parent, &local, prefs);
        assert!(
            computed.font_size.is_finite(),
            "text_scale={label} ({scale}) produced a non-finite \
             font_size={} — cascade_with_accessibility must finitize a \
             hostile text_scale (fix[2])",
            computed.font_size,
        );
        assert!(
            computed.font_size > 0.0,
            "text_scale={label} ({scale}) produced font_size={} (<= 0) — \
             cascade_with_accessibility must clamp a hostile text_scale to \
             a positive fallback (fix[2])",
            computed.font_size,
        );
    }
}

/// The guard's fallback for a hostile scale is exactly `1.0×` (a no-op
/// multiply), NOT a clobber of the resolved size. A `local.font_size =
/// 16.0` resolves to `16.0` and a hostile scale leaves it at `16.0`.
/// This pins that the fallback preserves the *cascaded* size rather than
/// resetting to the root default — distinguishing the correct fix from a
/// blunt `font_size = root_default().font_size` band-aid.
#[test]
fn cascade_with_accessibility_hostile_scale_falls_back_to_unscaled_size() {
    let parent = ComputedStyle::root_default();
    let local = Style::default().with_font_size(openapp_style::FontSize::Px(16.0));
    let plain = openapp_style::cascade(&parent, &local);

    for scale in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0, -1.0] {
        let mut prefs = AccessibilityPreferences::default();
        prefs.text_scale = scale;
        let computed = cascade_with_accessibility(&parent, &local, prefs);
        assert!(
            (computed.font_size - plain.font_size).abs() < 0.001,
            "hostile text_scale={scale} must fall back to the UNSCALED \
             cascade font_size {} (1.0× no-op), got {}",
            plain.font_size,
            computed.font_size,
        );
    }
}
