//! ╔══════════════════════════════════════════════════════════════════╗
//! ║ G117 — an app-wide `FontCollection` install reaches the LIVE tier.  ║
//! ║                                                                    ║
//! ║ `install_font_collection` + `register_font` + `set_family_alias`    ║
//! ║ existed but had ZERO production callers: every widget text path     ║
//! ║ builds `TextLayoutEngine::new()`, which shaped against Skia's bare  ║
//! ║ default `FontMgr` — so a bundled family named in the live editor    ║
//! ║ rendered the platform default while an export driven from the app's ║
//! ║ own collection rendered the bundled face (the pages disagreed on    ║
//! ║ line breaks).                                                       ║
//! ║                                                                    ║
//! ║ G117 makes `TextLayoutEngine::new()` (and the read-only            ║
//! ║ `from_simple_string*` paths) consult an installed collection, so a ║
//! ║ bundled / aliased family is nameable across EVERY tier through the  ║
//! ║ same `new()` the 27 held call sites already use — WITHOUT hijacking ║
//! ║ empty / unknown families away from the system default.              ║
//! ║                                                                    ║
//! ║ Witnesses (AP#18 reverts the `new()` install-consult hunk + the    ║
//! ║ default-family pin in `build_skia_font_collection`):               ║
//! ║  1. distinct bundled faces are nameable through `new()`;            ║
//! ║  2. install does NOT hijack empty / unknown families (the           ║
//! ║     load-bearing default-family fix);                              ║
//! ║  3. an alias resolves a requested family to its installed target;   ║
//! ║  4. baseline — with nothing installed, unknown families are the     ║
//! ║     platform default (the pre-install state 1 flips);              ║
//! ║  5. **D8** — install AFTER the first layout is HONOURED and reaches  ║
//! ║     the live tier (the width changes), and bumps the install        ║
//! ║     generation the widget measure memo reads. This replaces the     ║
//! ║     pre-D8 "late install is rejected" contract (consumer gap G122:   ║
//! ║     the eager build closure shaped text and closed the old window,  ║
//! ║     so the documented `with_font_collection` chain was a no-op).    ║
//! ║                                                                    ║
//! ║ Host-conditional: needs real host fonts distinct from the          ║
//! ║ proportional default; skips (never weakens) when the host lacks     ║
//! ║ them.                                                               ║
//! ╚══════════════════════════════════════════════════════════════════╝
//!
//! Run (single named module only):
//! ```text
//! cargo nextest run -p openapp-text -E 'test(behav_g117_app_wide_font_install::)'
//! ```

#![cfg(feature = "skia")]
#![forbid(unsafe_code)]

use openapp_paint::test_support::fixtures::host_font_bytes;
use openapp_paint::{Color, Paragraph};
use openapp_text::{
    font_install_generation, install_font_collection, layout_started_for_test, FontCollection,
    TextLayoutEngine, TextStyle,
};

/// Many narrow lowercase glyphs — a monospace 'i' advance dwarfs the
/// proportional default 'i', so a bundled mono face moves the width a lot.
const TEXT: &str = "iiiiiiiiiiiiiiiiiiii";
const MONO_FAM: &str = "OA_G117_BundledMono";
const SERIF_FAM: &str = "OA_G117_BundledSerif";
const ALIAS_FROM: &str = "OA_G117_AliasFrom";
const NONEXIST: &str = "OA_G117_NoSuchFamily_ZZZ";

fn any_of(families: &[&str]) -> Option<Vec<u8>> {
    families.iter().find_map(|f| host_font_bytes(f))
}

fn mono_bytes() -> Option<Vec<u8>> {
    any_of(&["Courier New", "Menlo", "Courier", "Consolas"])
}

fn serif_bytes() -> Option<Vec<u8>> {
    any_of(&["Times New Roman", "Georgia", "Times", "Palatino"])
}

/// A distinct mono+serif pair (skips when the host cannot supply two
/// genuinely-different faces — never a weakened assertion).
fn mono_serif_pair() -> Option<(Vec<u8>, Vec<u8>)> {
    let (mono, serif) = (mono_bytes()?, serif_bytes()?);
    (mono != serif).then_some((mono, serif))
}

/// Width of `TEXT` in `family` shaped through a FRESH `TextLayoutEngine::new()`
/// — the exact path every held widget call site uses.
fn width_via_new(family: &str) -> f32 {
    let mut style = TextStyle::plain(24.0, Color::rgb(0, 0, 0));
    style.font_family = family.to_string();
    TextLayoutEngine::new()
        .layout(
            TEXT,
            &style,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        )
        .intrinsic_size()
        .width
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 0.001 * a.abs().max(b.abs()).max(1.0)
}

fn far(a: f32, b: f32) -> bool {
    (a - b).abs() > 0.05 * a.max(b)
}

// SEAM-TEST-TAXONOMY: cell=FONT-INSTALL × live-tier; kind=wiring-witness; mechanism=install_font_collection registers bundled faces so TextLayoutEngine::new() (the held widget path) resolves each named family to its own registered typeface, distinctly
#[test]
fn a_bundled_face_is_nameable_in_the_live_text_tier() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_text::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_text::font_install"])
            .expect("reset after fixture teardown")
    };
    let Some((mono, serif)) = mono_serif_pair() else {
        eprintln!("note: host lacks a distinct mono/serif pair; skipping G117 nameable witness");
        return;
    };

    // Install two distinct bundled faces under NOVEL families, BEFORE any layout.
    let mut fc = FontCollection::new();
    fc.register_font(
        &openapp_text::Font::from_bytes(&mono).expect("fixture font decodes"),
        MONO_FAM,
    );
    fc.register_font(
        &openapp_text::Font::from_bytes(&serif).expect("fixture font decodes"),
        SERIF_FAM,
    );
    assert!(
        install_font_collection(&fc),
        "install before any layout must take effect (class-A install-before-first-new)"
    );

    // The LIVE tier: a plain `TextLayoutEngine::new()` — the path the 27 held
    // widget sites use — resolves EACH named bundled family to its OWN face.
    let w_mono = width_via_new(MONO_FAM);
    let w_serif = width_via_new(SERIF_FAM);
    assert!(
        w_mono > 0.0 && w_serif > 0.0,
        "fixture: host must shape real ink; got mono={w_mono}, serif={w_serif}"
    );

    // THE LOAD-BEARING ASSERTION. Pre-G117 `new()` ignored the install, so BOTH
    // families fell to the same default (EQUAL). G117 resolves them to their
    // distinct registered faces. AP#18 reverting the `new()` consult collapses
    // them back to equal.
    assert!(
        far(w_mono, w_serif),
        "G117 — distinct bundled families must be nameable through \
         TextLayoutEngine::new() with distinct widths: {MONO_FAM}={w_mono} vs \
         {SERIF_FAM}={w_serif}. Equal ⇒ new() ignored the install (pre-G117)."
    );
}

// SEAM-TEST-TAXONOMY: cell=FONT-INSTALL × default-preservation; kind=regression-fix-pin; mechanism=build_skia_font_collection pins the system default family on the default manager so an EMPTY / unknown font_family resolves to the system default, NOT the first asset (bundled) face
#[test]
fn install_does_not_hijack_default_or_unknown_families() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_text::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_text::font_install"])
            .expect("reset after fixture teardown")
    };
    // Two DISTINCT bundled faces: the anti-vacuity check (`mono != serif`) is
    // then independent of the hijack bug — the guard cannot be fooled into a
    // vacuous skip when the bug makes an empty family collapse onto a face.
    let Some((mono, serif)) = mono_serif_pair() else {
        eprintln!("note: host lacks a distinct mono/serif pair; skipping G117 default-preservation witness");
        return;
    };

    // Install two bundled faces. If the default manager carried no default
    // family, Skia would resolve EMPTY / unknown families to one of these
    // ASSET faces — silently repainting all default-font app text in a bundled
    // face.
    let mut fc = FontCollection::new();
    fc.register_font(
        &openapp_text::Font::from_bytes(&mono).expect("fixture font decodes"),
        MONO_FAM,
    );
    fc.register_font(
        &openapp_text::Font::from_bytes(&serif).expect("fixture font decodes"),
        SERIF_FAM,
    );
    assert!(install_font_collection(&fc), "install must take effect");

    let w_mono = width_via_new(MONO_FAM); // named → bundled mono
    let w_serif = width_via_new(SERIF_FAM); // named → bundled serif
    let w_empty = width_via_new(""); // default-font text (most widgets)
    let w_unknown = width_via_new(NONEXIST); // a family the host lacks

    assert!(
        w_mono > 0.0 && w_serif > 0.0 && w_empty > 0.0 && w_unknown > 0.0,
        "fixture: host must shape real ink"
    );
    // Anti-vacuity: the two bundled faces are genuinely distinct (proving both
    // resolved to their own registered typeface, not a shared default). This is
    // independent of the empty/unknown resolution the load-bearing asserts pin.
    assert!(
        far(w_mono, w_serif),
        "fixture: bundled mono/serif must be distinct: {w_mono} vs {w_serif}"
    );

    // THE LOAD-BEARING ASSERTIONS (the default-family fix). Empty and unknown
    // families must resolve to the SYSTEM DEFAULT — NOT a bundled asset face.
    // Under the pre-fix `set_default_font_manager(.., None)`, Skia falls to an
    // asset face, so `w_empty` / `w_unknown` collapse onto `w_mono` (or
    // `w_serif`), which these trip.
    assert!(
        !close(w_empty, w_mono) && !close(w_empty, w_serif),
        "G117 — an EMPTY font_family must resolve to the system default after an \
         install, NOT a bundled face: empty={w_empty}, mono={w_mono}, \
         serif={w_serif}. Matching a bundled face ⇒ the asset manager hijacked \
         default-font text (missing default-family pin)."
    );
    assert!(
        !close(w_unknown, w_mono) && !close(w_unknown, w_serif),
        "G117 — an UNKNOWN font_family must fall to the platform default, NOT a \
         bundled face: unknown={w_unknown}, mono={w_mono}, serif={w_serif}"
    );
    // Empty and unknown both take the same system default.
    assert!(
        close(w_empty, w_unknown),
        "G117 — empty and unknown families must both resolve to the same system \
         default: empty={w_empty} vs unknown={w_unknown}"
    );
}

// SEAM-TEST-TAXONOMY: cell=FONT-INSTALL × alias; kind=substitution-witness; mechanism=set_family_alias(from,to) registers the `to` face under the `from` name so naming `from` shapes identically to `to` and distinctly from a different bundled face
#[test]
fn an_alias_resolves_a_requested_family_to_its_installed_target() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_text::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_text::font_install"])
            .expect("reset after fixture teardown")
    };
    let Some((mono, serif)) = mono_serif_pair() else {
        eprintln!("note: host lacks a distinct mono/serif pair; skipping G117 alias witness");
        return;
    };

    // Bundle mono under MONO_FAM and serif under SERIF_FAM; alias
    // ALIAS_FROM -> SERIF_FAM. The alias must resolve to the SERIF target.
    let mut fc = FontCollection::new();
    fc.register_font(
        &openapp_text::Font::from_bytes(&mono).expect("fixture font decodes"),
        MONO_FAM,
    );
    fc.register_font(
        &openapp_text::Font::from_bytes(&serif).expect("fixture font decodes"),
        SERIF_FAM,
    );
    fc.set_family_alias(ALIAS_FROM, SERIF_FAM);
    assert!(install_font_collection(&fc), "install must take effect");

    let w_alias = width_via_new(ALIAS_FROM);
    let w_target = width_via_new(SERIF_FAM);
    let w_other = width_via_new(MONO_FAM);
    assert!(
        w_alias > 0.0 && w_target > 0.0 && w_other > 0.0,
        "fixture: host must shape real ink"
    );

    // (1) The alias renders IDENTICALLY to its installed target (serif).
    assert!(
        close(w_alias, w_target),
        "G117 — an aliased family must shape identically to its target: \
         {ALIAS_FROM}={w_alias} vs {SERIF_FAM}={w_target}"
    );
    // (2) …and DISTINCTLY from the other bundled face — proving the alias
    // diverted to its declared target, not a coincidence.
    assert!(
        far(w_alias, w_other),
        "G117 — the alias must resolve to its declared target (serif), not the \
         other bundled face (mono): {ALIAS_FROM}={w_alias} vs {MONO_FAM}={w_other}"
    );
}

// SEAM-TEST-TAXONOMY: cell=FONT-INSTALL × baseline; kind=pre-install-pin; mechanism=with nothing installed, new() falls to the platform default so distinct unknown families shape identically (the pre-G117 state the (a) witness flips)
#[test]
fn without_install_bundle_only_families_are_the_platform_default() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_text::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_text::font_install"])
            .expect("reset after fixture teardown")
    };
    let Some((_mono, _serif)) = mono_serif_pair() else {
        eprintln!("note: host lacks a distinct mono/serif pair; skipping G117 baseline witness");
        return;
    };

    // Deliberately do NOT install. The two family names the install witness
    // makes DISTINCT both fall to the platform default here — byte-identical.
    let w_mono_fam = width_via_new(MONO_FAM);
    let w_serif_fam = width_via_new(SERIF_FAM);
    assert!(
        w_mono_fam > 0.0 && w_serif_fam > 0.0,
        "fixture: host must shape real ink"
    );
    assert!(
        close(w_mono_fam, w_serif_fam),
        "G117 baseline — with NOTHING installed, both bundle-only families must \
         resolve to the platform default (equal): {MONO_FAM}={w_mono_fam} vs \
         {SERIF_FAM}={w_serif_fam}. This is the pre-install state the install \
         witness flips."
    );
}

// SEAM-TEST-TAXONOMY: cell=FONT-INSTALL × late-install-honoured (D8); kind=regression-fix-pin; mechanism=install_font_collection no longer refuses after the first shape — it installs the collection and bumps font_install_generation, so a fresh TextLayoutEngine::new() resolves the newly-bundled family (the width changes) and the widget measure memo invalidates
#[test]
fn install_after_first_layout_is_honoured_and_reaches_the_live_tier() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_text::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_text::font_install"])
            .expect("reset after fixture teardown")
    };
    // Two DISTINCT faces so the post-install width change cannot be a
    // coincidence: MONO_FAM must resolve to the bundled mono (far from the
    // proportional default it fell to before the install).
    let Some((mono, serif)) = mono_serif_pair() else {
        eprintln!(
            "note: host lacks a distinct mono/serif pair; skipping G117 late-install witness"
        );
        return;
    };
    let _ = &serif; // documented pair; only the mono face is installed here

    assert!(
        !layout_started_for_test(),
        "precondition: no layout has started after reset"
    );
    assert_eq!(
        font_install_generation(),
        0,
        "precondition: no install has happened after reset"
    );

    // Force a layout FIRST — the pre-D8 install window closer. MONO_FAM is not
    // yet bundled, so it falls to the proportional platform default.
    let w_before = width_via_new(MONO_FAM);
    assert!(w_before > 0.0, "fixture: host must shape real ink");
    assert!(
        layout_started_for_test(),
        "the first TextLayoutEngine::new() must latch layout-started — this test \
         exercises the POST-first-layout install path (the G122 regime)"
    );

    // D8: the LATE install is HONOURED (pre-D8 this returned false — a no-op —
    // and the documented `with_font_collection` chain silently kept the default
    // face). It also bumps the install generation the widget measure memo reads.
    let mut fc = FontCollection::new();
    fc.register_font(
        &openapp_text::Font::from_bytes(&mono).expect("fixture font decodes"),
        MONO_FAM,
    );
    assert!(
        install_font_collection(&fc),
        "G117/D8 — install after the first layout must be HONOURED (not the \
         pre-D8 no-op that made WidgetApp::with_font_collection a no-op whenever \
         the eager build shaped text)"
    );
    assert_eq!(
        font_install_generation(),
        1,
        "G117/D8 — a honoured install must bump the install generation so the \
         widget measure memo drops entries cached under the previous face"
    );

    // THE LOAD-BEARING ASSERTION. A fresh TextLayoutEngine::new() — the live
    // widget path — now resolves MONO_FAM to the bundled mono, so the width
    // CHANGED from the pre-install default. AP#18 reverting the D8 "honour late
    // install" hunk collapses this back to `close` (the install was refused).
    let w_after = width_via_new(MONO_FAM);
    assert!(w_after > 0.0, "fixture: host must shape real ink");
    assert!(
        far(w_after, w_before),
        "G117/D8 — a late install must reach the live tier and CHANGE the width: \
         before(default)={w_before}, after(bundled)={w_after}. Equal ⇒ the late \
         install was ignored (pre-D8 no-op)."
    );
}
