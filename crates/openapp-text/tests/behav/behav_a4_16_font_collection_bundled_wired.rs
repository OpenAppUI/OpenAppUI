//! ╔══════════════════════════════════════════════════════════════════╗
//! ║ A4-16 — `with_font_collection` WIRES app-bundled typefaces.        ║
//! ║                                                                    ║
//! ║ Pre-A4-16 `TextLayoutEngine::with_font_collection(fc)` was         ║
//! ║ `let _ = fc; Self::new()` — it DISCARDED the collection, so a font ║
//! ║ registered via `FontCollection::register_ttf(bytes, family)` never ║
//! ║ reached the shaper: naming that family in `TextStyle::font_family` ║
//! ║ resolved to Skia's bare default, `register_ttf` was decorative.    ║
//! ║                                                                    ║
//! ║ A4-16 registers the bundled faces on a Skia `TypefaceFontProvider` ║
//! ║ installed as the collection's asset font manager. Now naming a     ║
//! ║ bundled family shapes against the REGISTERED typeface — different  ║
//! ║ glyph advances (the D6 ship-gate observable).                      ║
//! ║                                                                    ║
//! ║ OBSERVABLE: `intrinsic_size().width` of the SAME text under the    ║
//! ║ SAME (novel) family differs between an engine built via            ║
//! ║ `with_font_collection` (registration honored) and a plain engine   ║
//! ║ that never saw the registration (family unknown → default). Pre-   ║
//! ║ A4-16 the two are IDENTICAL (fc discarded) — the AP#18 RED.        ║
//! ║                                                                    ║
//! ║ SCOPE NOTE: this pins the `register_ttf` bundled path. The         ║
//! ║ codepoint-range FALLBACK chain is pinned by                        ║
//! ║ `behav_font_fallback_chain_shapes`.                                ║
//! ║                                                                    ║
//! ║ Host-conditional: needs two genuinely-distinct real host fonts;    ║
//! ║ skips (with a note) only when the host exposes none — never a      ║
//! ║ weakened assertion.                                                ║
//! ╚══════════════════════════════════════════════════════════════════╝
//!
//! Run (single named module only):
//! ```text
//! cargo nextest run -p openapp-text -E 'test(behav_a4_16_font_collection_bundled_wired::)'
//! ```

#![cfg(feature = "skia")]
#![forbid(unsafe_code)]

use openapp_paint::test_support::fixtures::host_font_bytes;
use openapp_paint::{Color, Paragraph};
use openapp_text::{FontCollection, TextLayoutEngine, TextStyle};

const MONO_FAM: &str = "OA_A4_16_BundledMono";
const SERIF_FAM: &str = "OA_A4_16_BundledSerif";
/// Many narrow lowercase glyphs — a monospace 'i' advance dwarfs a
/// proportional/serif 'i', so a registered mono face moves the width a lot.
const TEXT: &str = "iiiiiiiiiiiiiiiiiiii";

fn any_of(families: &[&str]) -> Option<Vec<u8>> {
    families.iter().find_map(|f| host_font_bytes(f))
}

fn width(engine: &TextLayoutEngine, family: &str) -> f32 {
    let mut style = TextStyle::plain(24.0, Color::rgb(0, 0, 0));
    style.font_family = family.to_string();
    engine
        .layout(
            TEXT,
            &style,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        )
        .intrinsic_size()
        .width
}

// SEAM-TEST-TAXONOMY: cell=FONT-COLLECTION × shaping; kind=wiring-witness; mechanism=with_font_collection installs register_ttf'd bundled typefaces as the asset font manager, so naming a bundled family shapes against the registered face (different width) instead of the discarded-fc default
#[test]
fn bundled_family_shapes_against_registered_face_not_default() {
    let (Some(mono), Some(serif)) = (
        any_of(&["Courier New", "Menlo", "Courier", "Consolas"]),
        any_of(&["Times New Roman", "Georgia", "Times", "Palatino"]),
    ) else {
        eprintln!(
            "note: host lacks a distinct mono/serif font pair; skipping A4-16 wiring witness"
        );
        return;
    };
    if mono == serif {
        eprintln!(
            "note: host mono/serif resolved to the SAME bytes; skipping A4-16 wiring witness"
        );
        return;
    }

    // Register the bundled faces under NOVEL families (absent from the host).
    let mut fc = FontCollection::new();
    fc.register_font(
        &openapp_text::Font::from_bytes(&mono).expect("fixture font decodes"),
        MONO_FAM,
    );
    fc.register_font(
        &openapp_text::Font::from_bytes(&serif).expect("fixture font decodes"),
        SERIF_FAM,
    );

    let wired = TextLayoutEngine::with_font_collection(fc);
    let plain = TextLayoutEngine::new(); // never saw the registration

    let w_wired_mono = width(&wired, MONO_FAM);
    let w_plain_mono = width(&plain, MONO_FAM); // unknown family → default face
    let w_wired_serif = width(&wired, SERIF_FAM);

    // Anti-vacuity: shaping produced real ink on this host.
    assert!(
        w_wired_mono > 0.0 && w_plain_mono > 0.0 && w_wired_serif > 0.0,
        "fixture: host must shape real ink; got mono_wired={w_wired_mono}, \
         mono_plain={w_plain_mono}, serif_wired={w_wired_serif}"
    );

    // (1) THE LOAD-BEARING ASSERTION: `with_font_collection` honored the
    // registration — the bundled MONO family shapes differently than the
    // same (unknown) family on a plain engine (which falls to the default).
    // Pre-A4-16 the fc was discarded, so `wired` == `plain` and these were
    // EQUAL. (Monospace vs the proportional default over 20 'i's is a large
    // gap; 5% is a floor comfortably clear of sub-pixel noise.)
    let denom = w_wired_mono.max(w_plain_mono);
    assert!(
        (w_wired_mono - w_plain_mono).abs() > 0.05 * denom,
        "A4-16 — a bundled family registered via `register_ttf` must reach the \
         shaper THROUGH `with_font_collection`: width under {MONO_FAM} was \
         {w_wired_mono} on the wired engine vs {w_plain_mono} on a plain engine \
         (unknown family → default). Equal ⇒ the fc was discarded (the pre-A4-16 \
         `let _ = fc; Self::new()` bug)."
    );

    // (2) Registration is per-family: two differently-registered bundled
    // faces (mono vs serif) shape the same text to different widths on the
    // wired engine — the provider distinguishes them by family name.
    let denom2 = w_wired_mono.max(w_wired_serif);
    assert!(
        (w_wired_mono - w_wired_serif).abs() > 0.05 * denom2,
        "A4-16 — distinct bundled faces must shape distinctly: {MONO_FAM}={w_wired_mono} \
         vs {SERIF_FAM}={w_wired_serif} through the same wired engine"
    );
}
