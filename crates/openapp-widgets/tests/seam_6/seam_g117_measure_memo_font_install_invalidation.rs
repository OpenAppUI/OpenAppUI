//! ╔══════════════════════════════════════════════════════════════════╗
//! ║ G117 / D8 — a LATE app-wide font install INVALIDATES the widget     ║
//! ║ measure memo.                                                       ║
//! ║                                                                    ║
//! ║ D8 removes the pre-install-only refusal in                          ║
//! ║ `openapp_text::install_font_collection`: a late install is now      ║
//! ║ HONOURED (so the umbrella's documented                              ║
//! ║ `WidgetApp::new(body).with_font_collection(fc)` chain works even    ║
//! ║ though the eager build already shaped text — consumer gap G122).    ║
//! ║ Honouring a late install re-introduces the straddle the old         ║
//! ║ refusal prevented UNLESS the widget-side measure memo               ║
//! ║ (`crate::measure_memo::MeasureMemo`, whose key cannot carry the     ║
//! ║ owned-by-`openapp-text` collection identity) drops what it cached   ║
//! ║ under the previous face. It does: `shape_with` reads                ║
//! ║ `openapp_text::font_install_generation()` and clears its table when ║
//! ║ the generation changed.                                             ║
//! ║                                                                    ║
//! ║ THIS witness drives the REAL production measure path                ║
//! ║ (`Text::layout` -> `memo_routed_measure` -> `MeasureMemo::          ║
//! ║ shape_with`) on the SAME `Text` widget across a face-changing       ║
//! ║ install and asserts the measured width CHANGES to the newly-bundled ║
//! ║ face. Band-aid-immune:                                              ║
//! ║   * revert the D8 memo-generation clear in `shape_with` -> the      ║
//! ║     second measure HITS the stale default entry -> width unchanged  ║
//! ║     -> RED;                                                          ║
//! ║   * revert the D8 "honour late install" hunk in `font_install.rs`   ║
//! ║     -> the install is refused, the generation stays 0, and the      ║
//! ║     width never changes -> RED.                                      ║
//! ║                                                                    ║
//! ║ Host-conditional: needs a real mono face distinct from the          ║
//! ║ proportional default; skips (never weakens) when the host lacks it. ║
//! ╚══════════════════════════════════════════════════════════════════╝
//!
//! Run (single named module only):
//! ```text
//! cargo nextest run -p openapp-widgets -E 'test(seam_g117_measure_memo_font_install_invalidation::)'
//! ```

#![cfg(feature = "skia")]

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_geo::{BoxConstraints, Size};
use openapp_paint::test_support::fixtures::host_font_bytes;
use openapp_paint::Color;
use openapp_text::{
    font_install_generation, install_font_collection, layout_started_for_test, FontCollection,
    TextLayoutEngine, TextStyle,
};
use openapp_widgets::Styled;
use openapp_widgets::{text, Text};

/// Many narrow lowercase glyphs — a monospace 'i' advance dwarfs the
/// proportional default 'i', so a bundled mono face moves the width a lot.
const TEXT_I: &str = "iiiiiiiiiiiiiiiiiiii";
const MONO_FAM: &str = "OA_G117_D8_BundledMono";
const NONEXIST: &str = "OA_G117_D8_NoSuchFamily_ZZZ";
const FONT_SIZE: f32 = 24.0;
const BLACK: Color = Color::rgb(0, 0, 0);
/// Wide budget — `TEXT_I` fits on a single line (no wrap clamp interferes).
const WIDE: f32 = 10_000.0;
/// Measure rounds to whole px (Taffy `use_rounding`); the mono/proportional
/// separation is many px, far above this re-shape agreement window.
const AGREE_WINDOW: f32 = 2.0;

fn mono_bytes() -> Option<Vec<u8>> {
    ["Courier New", "Menlo", "Courier", "Consolas"]
        .iter()
        .find_map(|f| host_font_bytes(f))
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 0.001 * a.abs().max(b.abs()).max(1.0)
}

fn far(a: f32, b: f32) -> bool {
    (a - b).abs() > 0.05 * a.max(b)
}

/// Drive the PRODUCTION measure path once on a fresh `LayoutCtx` — the same
/// vehicle `seam_p415_measure_memo.rs` uses. The memo lives on the `Text`
/// widget (not the ctx), so reusing `widget` across calls consults the SAME
/// memo (a hit-or-invalidate sequence).
fn measure_fresh_ctx(widget: impl FnOnce() -> Text, max_width: f32) -> Size {
    openapp_widgets_testkit::Solve::new(BoxConstraints {
        min: Size {
            width: 0.0,
            height: 0.0,
        },
        max: Size {
            width: max_width,
            height: 10_000.0,
        },
    })
    .size(widget)
}

/// Raw-engine width of `TEXT_I` in `family` — the memo-BYPASSING oracle.
fn engine_width(family: &str) -> f32 {
    let mut style = TextStyle::plain(FONT_SIZE, BLACK);
    style.font_family = family.to_string();
    use openapp_paint::Paragraph;
    TextLayoutEngine::new()
        .layout(
            TEXT_I,
            &style,
            f32::INFINITY,
            openapp_geo::LayoutDirection::Ltr,
        )
        .intrinsic_size()
        .width
}

// SEAM-TEST-TAXONOMY: cell=MEASURE-MEMO × late-font-install (D8); kind=invalidation-witness; mechanism=MeasureMemo::shape_with reads font_install_generation() and clears its (content,style,width,options)->Size table when a honoured late install bumps it, so the same Text re-shapes against the newly-installed face instead of serving the entry cached under the previous face
#[test]
fn a_late_font_install_invalidates_the_widget_measure_memo() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_text::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_text::font_install"])
                .expect("reset after fixture teardown")
        };
        let Some(mono) = mono_bytes() else {
            eprintln!("note: host lacks a mono font; skipping G117/D8 memo-invalidation witness");
            return;
        };

        assert_eq!(
            font_install_generation(),
            0,
            "precondition: no install after reset"
        );

        // A `Text` naming a family the host does NOT yet have — it falls to the
        // proportional platform default. Its measure memo is seeded to the
        // current install generation (0) at construction.
        let widget = || {
            text(TEXT_I)
                .font_size(FONT_SIZE)
                .color(BLACK)
                .font_family(MONO_FAM)
        };

        // FIRST measure — populates the memo with the DEFAULT-face width for the
        // `(TEXT_I, MONO_FAM-style, WIDE)` key, and (via the engine's first
        // `new()`) latches layout-started: we are now in the post-first-layout
        // regime the pre-D8 code refused installs in.
        let s_before = measure_fresh_ctx(widget, WIDE);
        if s_before.width <= 0.0 {
            eprintln!("note: degenerate host shape (no glyph advances); skipping");
            return;
        }
        assert!(
            layout_started_for_test(),
            "the first production measure must have shaped (layout-started latched)"
        );

        // D8: install the mono face under MONO_FAM AFTER the memo populated —
        // honoured, and bumps the generation.
        let mut fc = FontCollection::new();
        fc.register_font(
            &openapp_text::Font::from_bytes(&mono).expect("fixture font decodes"),
            MONO_FAM,
        );
        assert!(
            install_font_collection(&fc),
            "G117/D8 — a late install must be honoured (not the pre-D8 no-op)"
        );
        assert_eq!(
            font_install_generation(),
            1,
            "G117/D8 — the honoured install must bump the install generation"
        );

        // Anti-vacuity: the bundled mono must genuinely differ from the default
        // this host resolved MONO_FAM to before the install — otherwise the
        // width-change pin proves nothing. Measured via the memo-bypassing
        // engine oracle.
        let oracle_bundled = engine_width(MONO_FAM);
        assert!(oracle_bundled > 0.0, "fixture: host must shape real ink");
        if close(oracle_bundled, s_before.width) {
            eprintln!(
                "note: host mono not distinct from the default MONO_FAM fell to \
                 (bundled={oracle_bundled}, default={}); skipping",
                s_before.width
            );
            return;
        }

        // SECOND measure — same widget, same memo. THE LOAD-BEARING ASSERTION:
        // with D8 the changed generation clears the memo, so this re-shapes
        // against the installed mono and the width CHANGES. Without the clear
        // it would HIT the stale default entry and equal `s_before`.
        let s_after = measure_fresh_ctx(widget, WIDE);
        assert!(
            far(s_after.width, s_before.width),
            "G117/D8 — a late install must invalidate the measure memo: the same \
             Text must re-measure WIDER (bundled mono) than the pre-install \
             default. before={} after={} — equal ⇒ the memo served the stale \
             default entry (missing generation invalidation).",
            s_before.width,
            s_after.width
        );
        // …and the re-shaped width agrees with the memo-bypassing bundled oracle
        // (proving it re-shaped against the INSTALLED face, not some third
        // value): measure rounds to whole px, so within a small window.
        assert!(
            (s_after.width - oracle_bundled).abs() <= AGREE_WINDOW + 0.02 * oracle_bundled,
            "G117/D8 — the re-measured width must match the installed mono face: \
             memo={} oracle={}",
            s_after.width,
            oracle_bundled
        );

        // Guard: an install must NOT hijack the widget's default-font text — an
        // UNKNOWN family still falls to the platform default (the build_skia
        // default-family pin, witness 2 in the openapp-text behav file). Here we
        // only assert the unknown family is NOT the bundled mono width.
        let w_unknown = engine_width(NONEXIST);
        assert!(
            far(w_unknown, oracle_bundled) || close(w_unknown, s_before.width),
            "G117 — an unknown family must not resolve to the bundled face after \
             an install: unknown={w_unknown} bundled={oracle_bundled}"
        );
    });
}
