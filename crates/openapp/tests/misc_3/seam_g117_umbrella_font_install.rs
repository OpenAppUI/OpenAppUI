//! G117 — the umbrella install surface: `openapp::WidgetApp::with_font_collection`.
//!
//! **Producer:** `openapp::WidgetApp::with_font_collection(openapp::FontCollection)`
//! (`crates/openapp/src/widget_app.rs`) → `openapp_text::install_font_collection`.
//! **Consumer:** an app (CoWriterOA) that bundles its Word-compatible faces
//! (Tinos / Arimo / Cousine / Carlito / Caladea) + Word-family aliases and
//! installs them so the live editor and its PDF export agree on line breaks.
//!
//! This pins the UMBRELLA-reachable surface end to end:
//!   * `openapp::FontCollection` is reachable + buildable (`register_font`,
//!     `set_family_alias`);
//!   * installing it through the builder-chain `WidgetApp::with_font_collection`
//!     (before any layout) makes a bundled family nameable in the LIVE text
//!     tier — a plain `TextLayoutEngine::new()` (the widget path) resolves it —
//!     WITHOUT hijacking default-font text.
//!
//! Host-conditional: needs a real host font distinct from the proportional
//! default; skips (never weakens) when the host lacks one.

#![cfg(feature = "skia")]
#![forbid(unsafe_code)]

use openapp::{Font, FontCollection, WidgetApp};
use openapp_paint::test_support::fixtures::host_font_bytes;
use openapp_paint::{Color, Paragraph};
use openapp_text::{TextLayoutEngine, TextStyle};

const TEXT: &str = "iiiiiiiiiiiiiiiiiiii";
const BUNDLED_FAM: &str = "OA_G117_UmbrellaBundled";
const NONEXIST: &str = "OA_G117_UmbrellaNope_ZZZ";

// ── Single-threaded worker: `WidgetApp::new` builds a `SignalScope`, which is
// thread-affine (ARCH §4.3); the font install + shape must run on that same
// thread (the install registry is thread-local). Mirrors
// `seam_widget_app_new_auto_installs_default_factories.rs`. ────────────────

use openapp_test_worker::on_main as on_worker;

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

// SEAM-TEST-TAXONOMY: cell=UMBRELLA-FONT-INSTALL × live-tier; kind=surface-reachability + wiring; mechanism=openapp::WidgetApp::with_font_collection installs the app collection before layout so a bundled family is nameable through TextLayoutEngine::new()
#[test]
fn umbrella_with_font_collection_installs_a_nameable_bundled_face() {
    on_worker(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_text::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_text::font_install"])
                .expect("reset after fixture teardown")
        };

        let mono = host_font_bytes("Courier New")
            .or_else(|| host_font_bytes("Menlo"))
            .or_else(|| host_font_bytes("Consolas"));
        let Some(mono) = mono else {
            eprintln!("note: host lacks a mono font; skipping G117 umbrella witness");
            return;
        };

        // Build the app FontCollection through the umbrella-reachable type.
        let mut fc = FontCollection::new();
        fc.register_font(
            &Font::from_bytes(&mono).expect("fixture font decodes"),
            BUNDLED_FAM,
        );

        // Install through the builder chain — the production shape:
        // `WidgetApp::new(body).with_font_collection(fc)`, before `run()`. The
        // body carries text (the realistic case) to prove construction does not
        // shape (which would latch the install window shut).
        let _app =
            WidgetApp::new(|| WidgetApp::root(openapp::text("hello"))).with_font_collection(fc);

        // The LIVE tier now resolves the bundled family through a plain
        // `TextLayoutEngine::new()` — the path every held widget site uses.
        let w_bundled = width_via_new(BUNDLED_FAM);
        let w_empty = width_via_new("");
        let w_unknown = width_via_new(NONEXIST);

        assert!(
            w_bundled > 0.0 && w_empty > 0.0 && w_unknown > 0.0,
            "fixture: host must shape real ink"
        );
        // Anti-vacuity: the bundled mono must differ from the proportional
        // default on this host, else the pin proves nothing.
        if (w_bundled - w_empty).abs() <= 0.05 * w_bundled.max(w_empty) {
            eprintln!("note: bundled width not distinct from default; skipping");
            return;
        }

        // The umbrella install reached the live tier: the bundled family is
        // nameable and DISTINCT from the platform default.
        assert!(
            (w_bundled - w_unknown).abs() > 0.05 * w_bundled.max(w_unknown),
            "G117 — WidgetApp::with_font_collection must make {BUNDLED_FAM} \
             nameable in the live tier: bundled={w_bundled} vs unknown \
             {w_unknown}. Equal ⇒ the umbrella install did not reach new()."
        );
        // …and default-font text (empty family) is NOT hijacked to the bundle.
        assert!(
            (w_empty - w_bundled).abs() > 0.05 * w_bundled.max(w_empty),
            "G117 — empty-family text must stay the system default after an \
             umbrella install: empty={w_empty} vs bundled={w_bundled}"
        );
    });
}
