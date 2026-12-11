//! **public-widget-API airtight — Wave 4 MUTATION-KILL (hostile
//! accessibility `text_scale` × an explicit `Text::font_size` override).**
//!
//! `Text::resolved_font_size` multiplies an EXPLICIT `.font_size(..)`
//! override by the live accessibility `text_scale`, guarded by
//! `prefs.text_scale.is_finite() && prefs.text_scale > 0.0` (the
//! `cascade.rs` finiteness-SSOT: a non-finite / non-positive scale falls
//! back to `1.0`). The `> 0.0` half is exercised by the typography sweeps;
//! the `is_finite()` half was NOT — dropping it left the `Text` /
//! `TextField` / `TextArea` / rich typography suites entirely green,
//! because `NaN > 0.0` and `-Inf > 0.0` are already `false`. Only `+Inf`
//! discriminates, and nothing fed it.
//!
//! `AccessibilityPreferences::signal()` is a public, process-global
//! `Signal` any app (or a platform backend reading a garbage
//! `AppleAccessibilityFontSizeScale`) can write, so a `+Inf` scale is
//! reachable: it turns an overridden `font_size(20.0)` into a `+Inf`
//! shaping size — the paragraph the painter records goes degenerate and the
//! reserved line box with it.
//!
//! Observable (band-aid-immune): the width of the `DrawParagraph` the
//! PRODUCTION `Runtime::layout` + `Runtime::paint` walk recorded on the
//! `MockPainter` — the real shaped-ink width, the same observable
//! `behav_text_widget_self_scales_text_scale.rs` uses.
//!
//! AP#18: dropping the `is_finite()` half of the `resolved_font_size` scale
//! guard (`text.rs`) re-REDs the `+Inf` leg here.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::Painter;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_style::{AccessibilityPreferences, ComputedStyle};
use openapp_widget::{Runtime, Widget};
use openapp_widgets::text;
use openapp_widgets::Styled; // CARD A7 — text-family style-PROPERTY builders come from this trait

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// UNSCALED base font seeded into the per-window cascade root.
const BASE_FONT: f32 = 16.0;
/// The EXPLICIT override under test (the arm that multiplies by hand).
const OVERRIDE_FONT: f32 = 20.0;
/// Fixed shaping content; its single-line width scales linearly with
/// `font_size`.
const CONTENT: &str = "Hello world";
/// Ratio tolerance (Skia shaping is sub-pixel exact at integer sizes).
const EPS: f32 = 0.02;

fn root_with_base_font() -> ComputedStyle {
    let mut cs = ComputedStyle::root_default();
    cs.font_size = BASE_FONT;
    cs
}

/// Lay out + paint a REAL `text(CONTENT).font_size(OVERRIDE_FONT)` leaf
/// through the production runtime and return the recorded `DrawParagraph`
/// width.
fn paragraph_width(seed: u64) -> f32 {
    let node: Box<dyn Widget> = Box::new(text(CONTENT).font_size(OVERRIDE_FONT));
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    runtime.set_theme(root_with_base_font());
    let (root_id, _h) = runtime.insert_dyn_scoped(node);
    runtime.set_root(root_id);
    runtime.layout(Size {
        width: 4000.0,
        height: 200.0,
    });
    let mut painter = MockPainter::new();
    runtime.paint(&mut painter as &mut dyn Painter);
    let widths: Vec<f32> = painter
        .paragraph_calls()
        .map(|(_, size)| size.width)
        .collect();
    *widths.first().unwrap_or_else(|| {
        panic!("no DrawParagraph recorded — the runtime did not paint the Text leaf")
    })
}

/// Render at the given live `text_scale`, then reset the process-global
/// prefs so sibling tests on the shared worker do not inherit it.
fn width_at_scale(scale: f32, seed: u64) -> f32 {
    let mut prefs = AccessibilityPreferences::default();
    prefs.text_scale = scale;
    AccessibilityPreferences::set_system_for_test(prefs);
    let w = paragraph_width(seed);
    AccessibilityPreferences::set_system_for_test(AccessibilityPreferences::default());
    w
}

/// **THE KILL.** A hostile `text_scale` — `+Inf` above all, but also the
/// `NaN` / `-Inf` / non-positive shapes — must fall back to `1.0×`: the
/// overridden `Text` shapes at exactly its unscaled width, and the recorded
/// paragraph geometry stays finite.
#[test]
fn hostile_text_scale_falls_back_to_1x_for_an_overridden_font_size() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };

            let base = width_at_scale(1.0, 0x4A10);
            assert!(
                base.is_finite() && base > 1.0,
                "degenerate reference width {base} — the Text leaf did not shape \
                 and the assertions below would be vacuous"
            );

            for bad in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN, 0.0, -2.0] {
                let w = width_at_scale(bad, 0x4A11);
                assert!(
                    w.is_finite(),
                    "text_scale={bad} produced a NON-FINITE shaped paragraph width \
                     {w} for a .font_size({OVERRIDE_FONT}) Text (AP#18: the \
                     resolved_font_size is_finite() scale guard was dropped)"
                );
                assert!(
                    (w - base).abs() <= EPS * base,
                    "text_scale={bad} must fall back to 1.0× for an explicit \
                     .font_size({OVERRIDE_FONT}) override: expected the unscaled \
                     width {base}, got {w}"
                );
            }
        });
    });
}

/// CONTROL (non-vacuity): a VALID `text_scale` still multiplies the
/// overridden size, so the fallback assertions above are a real consequence
/// of the guard and not of a dead multiply.
#[test]
fn valid_text_scale_still_multiplies_an_overridden_font_size() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            let base = width_at_scale(1.0, 0x4A20);
            let scaled = width_at_scale(1.5, 0x4A21);
            let ratio = scaled / base;
            assert!(
                (ratio - 1.5).abs() < EPS,
                "a .font_size({OVERRIDE_FONT}) Text at text_scale=1.5 must shape \
                 1.5× as wide; got ratio {ratio} ({scaled} vs {base})"
            );
        });
    });
}
