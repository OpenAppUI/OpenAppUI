//! G117 / D8 acceptance — the EXACT documented expression
//! `WidgetApp::new(body).with_font_collection(fc)` reaches the LIVE PAINTED
//! tier, even when the eager build closure already shaped text (consumer gap
//! G122).
//!
//! **Producer:** `openapp::WidgetApp::with_font_collection` →
//! `openapp_text::install_font_collection` (D8: late installs are honoured).
//! **Consumer:** CoWriterOA — its build constructs a document tree that shapes
//! text BEFORE the `with_font_collection` builder runs, so pre-D8 the install
//! landed in a closed latch and was a silent no-op; the live editor kept the
//! platform default while the PDF export (driven from the app's own
//! collection) used the bundled face, and the two disagreed on line breaks.
//!
//! Unlike the sibling `seam_g117_umbrella_font_install` (which measures the raw
//! `TextLayoutEngine::new()` path), this leg drives the whole stack through the
//! `HeadlessHarness`: it MOUNTS a `Text` naming a bundled family, PAINTS it via
//! the documented chain, and reads the width the user gets from the painted
//! widget's published bounds — CROPPED to the text node (never a whole-frame
//! compare, the consumer's false-witness trap). The build shapes text first
//! (the G122 regime) so the install is genuinely LATE: pre-D8 it would be
//! refused and the painted width would stay the default (RED).
//!
//! Host-conditional: needs a real mono face distinct from the proportional
//! default; skips (never weakens) when the host lacks one.

#![cfg(feature = "skia")]
#![forbid(unsafe_code)]

use openapp::Accessible as _;

use openapp::{row, text, FontCollection, Styled, WidgetApp};
use openapp_geo::Size;
use openapp_paint::test_support::fixtures::host_font_bytes;
use openapp_paint::{Color, Paragraph};
use openapp_text::{TextLayoutEngine, TextStyle};

const TEXT_I: &str = "iiiiiiiiiiiiiiiiiiii";
const BUNDLED_FAM: &str = "OA_G117_D8_PaintedBundled";
const NONEXIST: &str = "OA_G117_D8_PaintedNope_ZZZ";
const PROBE_LABEL: &str = "g117d8-painted-probe";
const FONT_SIZE: f32 = 24.0;
const BLACK: Color = Color::rgb(0, 0, 0);
const WIN: Size = Size {
    width: 900.0,
    height: 200.0,
};

// ── Single-threaded worker: `WidgetApp::new` builds a thread-affine
// `SignalScope` (ARCH §4.3) and the font install registry is thread-local, so
// build + install + paint must run on ONE thread. Mirrors
// `seam_g117_umbrella_font_install.rs`. ─────────────────────────────────────

use openapp_test_worker::on_main as on_worker;

/// Raw-engine width of `TEXT_I` in `family` — the memo-bypassing oracle.
fn engine_width(family: &str) -> f32 {
    let mut style = TextStyle::plain(FONT_SIZE, BLACK);
    style.font_family = family.to_string();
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

fn far(a: f32, b: f32) -> bool {
    (a - b).abs() > 0.05 * a.max(b)
}

// SEAM-TEST-TAXONOMY: cell=UMBRELLA-FONT-INSTALL × painted-live-tier (D8); kind=acceptance + regression-fix-pin; mechanism=WidgetApp::new(body).with_font_collection(fc) honours a LATE install (build shaped first), so the painted Text's published bounds width is the bundled mono face, not the pre-install platform default
#[test]
fn documented_chain_reaches_the_painted_tier_even_when_the_build_shaped_first() {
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
            eprintln!("note: host lacks a mono font; skipping G117/D8 painted-tier acceptance");
            return;
        };

        // Anti-vacuity reference — measured INDEPENDENTLY of the code under test.
        // Install the mono on a CLEAN, pre-layout thread state (always honoured,
        // even under a D8 revert), capture the bundled + default widths, then
        // reset. This is the false-witness guard: reading `engine_width(BUNDLED_FAM)`
        // AFTER the (possibly-refused) documented install would collapse the
        // bundled width onto the default under a revert and vacuously SKIP,
        // hiding the regression. Doing it here keeps the reference honest.
        let (w_bundled, w_default) = {
            let mut probe_fc = FontCollection::new();
            probe_fc.register_font(
                &openapp::Font::from_bytes(&mono).expect("fixture font decodes"),
                BUNDLED_FAM,
            );
            assert!(
                openapp::install_font_collection(&probe_fc),
                "probe: a clean pre-layout install must be honoured"
            );
            let b = engine_width(BUNDLED_FAM);
            let d = engine_width(NONEXIST); // unknown → platform default
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_text::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_text::font_install"])
                    .expect("reset after fixture teardown")
            };
            (b, d)
        };
        assert!(
            w_bundled > 0.0 && w_default > 0.0,
            "fixture: host must shape real ink"
        );
        if !far(w_bundled, w_default) {
            eprintln!("note: host mono not distinct from the default; skipping");
            return;
        }

        let mut fc = FontCollection::new();
        fc.register_font(
            &openapp::Font::from_bytes(&mono).expect("fixture font decodes"),
            BUNDLED_FAM,
        );

        // THE EXACT DOCUMENTED EXPRESSION. The `body` closure SHAPES text during
        // the eager build (as CoWriterOA's document build does) — this latches
        // the pre-D8 install window shut, making `with_font_collection` a LATE
        // install. D8 honours it anyway.
        let app = WidgetApp::new(|| {
            // Simulate a build that shapes text before the builder chain runs:
            // the first `TextLayoutEngine::new()` closes the pre-D8 window.
            let _prime = engine_width("prime-shape-during-build");
            WidgetApp::root(
                row().child(
                    text(TEXT_I)
                        .font_size(FONT_SIZE)
                        .color(BLACK)
                        .font_family(BUNDLED_FAM)
                        // A plain Text publishes NO AX node (P4.4 opt-in), so
                        // name it to make its painted bounds findable.
                        .accessibility_label(PROBE_LABEL),
                ),
            )
        })
        .with_font_collection(fc);

        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // The width the user gets — the painted Text node's published bounds,
        // cropped to the text (the Text hugs its width inside a `row`).
        let node = h
            .find(openapp_platform::query::Query::label(PROBE_LABEL))
            .unique_ax()
            .expect("the named Text must publish a findable AX node once painted");
        let painted = node
            .bounds
            .expect("a laid-out Text node must publish bounds")
            .size
            .width;
        assert!(painted > 0.0, "the painted Text must have a real width");

        // THE LOAD-BEARING ASSERTIONS. The painted width is the BUNDLED face
        // (the late install reached the live painted tier), and is FAR from the
        // platform default the pre-D8 no-op would have left. AP#18 reverting the
        // D8 "honour late install" hunk refuses the install → the build's shape
        // fixed the default face → `painted ≈ w_default` and this trips.
        assert!(
            far(painted, w_default),
            "G117/D8 — the painted text width must CHANGE from the platform \
             default after the documented install: painted={painted}, \
             default={w_default}. Equal ⇒ the late install never reached the \
             painted tier (pre-D8 no-op)."
        );
        // …and it matches the bundled oracle within layout rounding (the width
        // the user actually sees IS the installed mono face).
        assert!(
            (painted - w_bundled).abs() <= 2.0 + 0.03 * w_bundled,
            "G117/D8 — the painted width must be the installed bundled face: \
             painted={painted}, bundled_oracle={w_bundled}"
        );
    });
}
