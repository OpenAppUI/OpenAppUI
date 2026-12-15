//! Host font-family enumeration (the `FontPicker` font source).
//!
//! Wraps Skia's platform `FontMgr` to report the set of installed font family
//! names on the running host. This is the **live host enumeration** — distinct
//! from [`crate::FontCollection`], whose fallback chains are the
//! *which-family-to-try* policy (curated names, not verified
//! present on this host).
//!
//! The `FontPicker` widget seeds its `Combobox<String>`
//! options from [`available_font_families`].

/// The deduped + sorted set of font family names installed on the host, as
/// reported by Skia's platform [`skia_safe::FontMgr`]. Powers the
/// FontPicker.
///
/// The returned list is canonical — sorted by name and with adjacent duplicates
/// removed — so a host that reports the same family under multiple style-variant
/// entries contributes that family exactly once. On a genuinely fontless host
/// (no installed families) the returned `Vec` is empty.
pub fn available_font_families() -> Vec<String> {
    let mgr = openapp_paint::__private::default_font_manager();
    let mut families: Vec<String> = mgr.family_names().collect();
    families.sort();
    families.dedup();
    families
}
