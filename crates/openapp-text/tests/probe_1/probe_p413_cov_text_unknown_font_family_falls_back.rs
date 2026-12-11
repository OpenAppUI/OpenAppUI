//! **P4.13 coverage probe [text/shaping] — UNKNOWN font_family name
//! falls back GRACEFULLY (no panic) and still produces REAL glyphs.**
//!
//! POSITIVE-PATH robustness probe for the openapp-text family resolver.
//! When a `TextStyle::font_family` names a typeface that is NOT
//! installed on the host (garbage / typo'd family), Skia's
//! `FontCollection` must resolve the run through its multi-script
//! fallback chain rather than crashing or collapsing to nothing.
//!
//! SEAM (the production path this proves):
//!   - `Text::build_text_style` stamps `self.font_family = Some(garbage)`
//!     into the `TextStyle` (`crates/openapp-widgets/src/text.rs:355`).
//!   - `TextLayoutEngine::layout` → `build_skia_paragraph` calls
//!     `sk_style.set_font_families(&[garbage])` because the family is
//!     non-empty (`crates/openapp-text/src/layout.rs:236-238`).
//!   - Skia's shaper, finding no font of that name, falls to the
//!     collection's default family and then the platform fallback.
//!   - Observables: `LaidOutParagraph::line_count()`
//!     (`paragraph.rs:521`), `intrinsic_size()` height/width (the
//!     `Paragraph` trait impl at `paragraph.rs:635`), and
//!     `notdef_glyph_count()` (`paragraph.rs:580`) for the
//!     real-glyphs-vs-all-notdef guard.
//!
//! CONTRACT (correct behavior pinned):
//!   1. `layout("Hello…", &garbage_family_style, INFINITY)` does NOT
//!      panic (the load-bearing robustness contract).
//!   2. `line_count() >= 1` for non-empty Latin text (the paragraph
//!      shaped to at least one visual line).
//!   3. `intrinsic_size().height` is finite and `> 0` (the line box has
//!      a real height — the family fall-through did not collapse it).
//!   4. Real-glyphs guard (host-conditional): on a host with system
//!      fonts (`intrinsic_size().width > 0`), the fallback chain
//!      resolved to a font that actually COVERS the Latin glyphs —
//!      i.e. NOT every glyph is `.notdef`. We assert
//!      `notdef_glyph_count() < total_chars` (some real glyphs were
//!      emitted). On a host with no system fonts (width == 0) this
//!      comparison is meaningless and we skip it (do NOT fail).
//!
//! Every assertion is band-aid-immune: each would FAIL if the family
//! resolver started panicking on unknown names, or if an unknown family
//! short-circuited to an empty / zero-height paragraph, or if the
//! fallback chain stopped covering Latin (all-notdef).
//!
//! DEDUP: `seam_edge_c15_multi_script_font_fallback.rs` covers SCRIPT
//! fallback (Mongolian/Arabic codepoints out of the default chain) with
//! a default (empty) family — it never names an UNKNOWN FAMILY. The
//! bold/regular probe varies WEIGHT, not family. `text_layout_engine.rs`
//! only ever uses `TextStyle::plain` (empty family). The
//! `Text::font_family(garbage)` resolution path — non-empty,
//! non-existent family for Latin text — is otherwise unprobed. Distinct
//! seam: family-name resolution vs script-codepoint coverage.
//!
//! EXPECTED: GREEN (graceful fallback). If it PANICS or collapses
//! (zero height / zero lines / all-notdef on a font-bearing host) this
//! is an HONEST RED witness of a NEW family-resolver defect — do NOT
//! fix, do NOT weaken, do NOT #[ignore].
//!
//! SEAM-TEST-TAXONOMY: cell=text/shaping; kind=positive-path-robustness;
//! mechanism=unknown-font-family-resolves-through-fallback-chain

#[cfg(test)]
mod tests {
    use openapp_paint::{Color, Paragraph};
    use openapp_text::{TextLayoutEngine, TextStyle};

    /// Build a `TextStyle` identical to `plain(32, black)` but with a
    /// deliberately non-existent `font_family` name. This is the exact
    /// shape the `Text` widget produces via `.font_family("…")`.
    fn style_with_family(family: &str) -> TextStyle {
        let mut s = TextStyle::plain(32.0, Color::rgb(0, 0, 0));
        s.font_family = family.to_owned();
        s
    }

    /// The mechanism witness: an unknown family name for Latin text
    /// resolves through the fallback chain — no panic, a real line box,
    /// and (on a font-bearing host) real glyphs rather than all-notdef.
    #[test]
    fn unknown_font_family_resolves_through_fallback_chain_for_latin_text() {
        let engine = TextLayoutEngine::new();

        // Latin text + a family name no host could have installed.
        let text = "Hello world";
        let garbage_family = "NoSuchFontFamilyXYZ";
        let style = style_with_family(garbage_family);

        // (1) No panic on shaping with the unknown family. INFINITY
        // width => single-line, no-wrap shaping. If `set_font_families`
        // with an unknown name could trip the shaper, this would crash
        // here — the load-bearing robustness contract.
        let mut para = engine.layout(
            text,
            &style,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        );

        // (2) The paragraph shaped to at least one visual line. A
        // non-empty Latin string MUST produce >= 1 line; a regression
        // that short-circuited unknown families to an empty paragraph
        // would report 0 here.
        let line_count = para.line_count();
        assert!(
            line_count >= 1,
            "unknown family '{garbage_family}' for non-empty Latin text \
             '{text}' must shape to >= 1 line (fallback chain resolved); \
             got line_count = {line_count}"
        );

        // (3) The line box has a real, finite height. A zero / NaN /
        // infinite height would mean the family fall-through collapsed
        // the line metrics.
        let size = para.intrinsic_size();
        assert!(
            size.height.is_finite() && size.height > 0.0,
            "unknown family '{garbage_family}' must yield a finite, \
             positive line height (fallback font supplies real metrics); \
             got height = {}",
            size.height
        );
        // Width must at least be finite (>= 0); we don't yet require it
        // be positive — that's the host-conditional guard below.
        assert!(
            size.width.is_finite() && size.width >= 0.0,
            "intrinsic width must be finite & non-negative; got {}",
            size.width
        );

        // (4) Real-glyphs guard — host-conditional. On a host with no
        // system fonts the shaper reports zero-width advances; the
        // notdef comparison is meaningless there, so skip (do NOT fail).
        if size.width == 0.0 {
            eprintln!(
                "skipping real-glyphs (all-notdef) guard: host produced \
                 zero-width shaping (no system font available); the \
                 no-panic + line_count + finite-height contract above \
                 still held."
            );
            return;
        }

        // On a font-bearing host: the fallback chain resolved to a font
        // that actually COVERS the Latin glyphs. `glyph_count()` is the
        // source-text char count (v0.1 approximation, paragraph.rs:701);
        // `notdef_glyph_count()` counts glyph-id-0 substitutions. If the
        // unknown family had silently dropped us to a no-coverage font,
        // EVERY glyph would be `.notdef` (notdef == total). The
        // load-bearing assertion: NOT every glyph is notdef — real
        // glyphs were emitted via the fallback chain.
        let total_chars = para.glyph_count() as usize;
        let notdef = para.notdef_glyph_count();
        assert!(
            total_chars > 0,
            "non-empty Latin text must report > 0 total chars; got {total_chars}"
        );
        assert!(
            notdef < total_chars,
            "unknown family '{garbage_family}' on a font-bearing host \
             (width = {}) must fall back to a font that COVERS Latin \
             glyphs — i.e. NOT every glyph is .notdef. Got notdef = \
             {notdef} of total {total_chars} (all-notdef => fallback \
             chain failed to cover Latin).",
            size.width
        );
    }
}
