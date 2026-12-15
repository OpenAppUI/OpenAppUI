//! bug #3 (CASCADE-TEXTSCALE), Text-path arm — the SHIPPED `Text` widget must
//! honor the accessibility `text_scale`, applied EXACTLY ONCE, at ANY nesting
//! depth.
//!
//! # The defect (production path)
//!
//! The CASCADE-TEXTSCALE fix made the runtime's per-node STRUCTURAL cascade in
//! `paint_subtree` (runtime.rs) scale-NEUTRAL (bare `cascade`), so a wrapping
//! `Container` no longer multiplies the inherited `font_size` by `text_scale`.
//! That is correct — `text_scale` is the TEXT-RENDERING WIDGET's own
//! responsibility (Button `button.rs:952`, Checkbox `checkbox.rs:383`,
//! TextField `text_field.rs:1191` each call
//! `cascade_with_accessibility(&ctx.theme, &base, prefs)` in their paint body,
//! scaling the inherited root `font_size` EXACTLY ONCE).
//!
//! But `Text` was the ONLY shipped widget that read `theme.font_size` WITHOUT
//! self-applying `cascade_with_accessibility`: `Text::build_text_style`
//! (`text.rs`), `Text::plain_fallback_style`, and `Text::with_cached_paragraph`
//! all did a bare `self.font_size.unwrap_or(theme.font_size)`. So once the
//! structural cascade stopped scaling, a `text_scale = 1.5` user got every
//! `Text` rendered at 1.0× — a silent, user-facing accessibility regression
//! (latent under the default `text_scale = 1.0`, where the multiply is a no-op).
//!
//! On `origin/main` (structural cascade still scaling) the `Text` path was ALSO
//! wrong, just differently: it read 1.0× at depth 0 (no Container), 1.5× under
//! ONE Container, and 2.25× (= 1.5²) under TWO — the Container scale COMPOUNDING
//! per hop (depth-VARIANT). Neither HEAD's "always 1.0×" nor origin/main's
//! "grows with depth" is correct.
//!
//! # The fix (text.rs)
//!
//! `Text` self-applies the accessibility `text_scale` once — `Text::scaled_theme`
//! runs `cascade_with_accessibility(theme, &Style::default(), prefs)` (empty
//! overlay → only `font_size` is multiplied), and the paint, layout, AND
//! measure paths all shape through that scaled theme. The result: the rendered
//! paragraph is `text_scale`× the unscaled size at EVERY depth — depth-INVARIANT
//! and applied EXACTLY ONCE.
//!
//! # The invariant (band-aid-immune observable)
//!
//! This drives the PRODUCTION `Runtime::layout` + `Runtime::paint` walk with a
//! REAL `openapp_widgets::text(..)` leaf wrapped in `depth` plain `Container`s,
//! and reads the width of the `DrawParagraph` the painter recorded
//! (`MockPainter::paragraph_calls`) — the real, on-screen shaped-ink width. The
//! paragraph width is linear in font_size, so at `text_scale = S` the recorded
//! width MUST be exactly `S ×` the `text_scale = 1.0` width, at depth 0, 1, AND
//! 2. The assertions pin (a) the exact `S×` ratio at each depth and (b)
//! depth-invariance.
//!
//! Band-aid immunity:
//! * HEAD (Text never self-scales) reads ratio 1.0 at every depth → RED on the
//!   `≈ S` assertions.
//! * origin/main's depth-compounding (1.0 / 1.5 / 2.25 at S=1.5) violates BOTH
//!   the exact-ratio AND the depth-invariance assertions → RED.
//! * A "scale only at the leaf with no wrapper" patch fails the depth-1/2 arms.
//! Only a once-applied, depth-invariant self-scale greens all of it.
//!
//! # AP#18 revert-replay
//!
//! Reverting ONLY the `text.rs` self-scale (restoring the bare
//! `theme.font_size` reads, structural cascade left scale-neutral) returns the
//! ratio to 1.0 at every depth and the `≈ S` assertions fail again.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::Painter;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_style::{AccessibilityPreferences, ComputedStyle};
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{text, Container};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// UNSCALED base font seeded into the per-window cascade root.
const BASE_FONT: f32 = 16.0;
/// Fixed shaping content; its single-line width scales linearly with font_size.
const CONTENT: &str = "Hello world";
/// Tolerance for the ratio comparison (Skia shaping width is sub-pixel exact at
/// integer font sizes, but a ratio compare wants a small float epsilon).
const EPS: f32 = 0.01;

/// Seed a per-window cascade root whose `font_size` is the UNSCALED `BASE_FONT`.
fn root_with_base_font() -> ComputedStyle {
    let mut cs = ComputedStyle::root_default();
    cs.font_size = BASE_FONT;
    cs
}

/// Build a `Runtime` rooted at `depth` nested plain `Container`s wrapping a REAL
/// `text(CONTENT)` leaf, run a production layout+paint pass, and return the
/// width of the FIRST recorded `DrawParagraph` (the shaped-ink width — the real
/// on-screen size). `depth == 0` is the bare `Text` (no wrapper).
fn paragraph_width_at_depth(seed: u64, depth: usize) -> f32 {
    let mut node: Box<dyn Widget> = Box::new(text(CONTENT));
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    for _ in 0..depth {
        node = runtime.scope_run(|| Box::new(Container::new().body(node)));
    }

    runtime.set_theme(root_with_base_font());
    let (root_id, _h) = runtime.insert_dyn_scoped(node);
    runtime.set_root(root_id);

    runtime.layout(Size {
        width: 400.0,
        height: 200.0,
    });
    let mut painter = MockPainter::new();
    runtime.paint(&mut painter as &mut dyn Painter);

    let widths: Vec<f32> = painter
        .paragraph_calls()
        .map(|(_, size)| size.width)
        .collect();
    *widths.first().unwrap_or_else(|| {
        panic!(
            "no DrawParagraph recorded at depth {depth} — the runtime did not \
             reach / paint the Text leaf (layout/placement broke, NOT the scale)."
        )
    })
}

/// Set the live accessibility `text_scale`, render the real `Text` at `depth`,
/// then reset the prefs (so sibling tests on the shared worker don't inherit).
fn width_at(scale: f32, seed: u64, depth: usize) -> f32 {
    let mut prefs = AccessibilityPreferences::default();
    prefs.text_scale = scale;
    AccessibilityPreferences::set_system_for_test(prefs);
    let w = paragraph_width_at_depth(seed, depth);
    AccessibilityPreferences::set_system_for_test(AccessibilityPreferences::default());
    w
}

/// PRIMARY witness — a real `Text` honors `text_scale = 1.5` applied EXACTLY
/// ONCE, depth-invariant across plain `Container` nesting.
#[test]
fn text_widget_self_scales_text_scale_1_5x_at_every_depth() {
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

            let scale = 1.5_f32;

            // Unscaled (text_scale = 1.0) reference widths at each depth.
            let base_d0 = width_at(1.0, 0xA001, 0);
            let base_d1 = width_at(1.0, 0xA002, 1);
            let base_d2 = width_at(1.0, 0xA003, 2);

            // Scaled widths at each depth.
            let scaled_d0 = width_at(scale, 0xA011, 0);
            let scaled_d1 = width_at(scale, 0xA012, 1);
            let scaled_d2 = width_at(scale, 0xA013, 2);

            let r0 = scaled_d0 / base_d0;
            let r1 = scaled_d1 / base_d1;
            let r2 = scaled_d2 / base_d2;

            eprintln!(
                "[CASCADE-TEXTSCALE/Text] scale={scale} ratios: d0={r0:.4} \
                 d1={r1:.4} d2={r2:.4} (base widths {base_d0}/{base_d1}/{base_d2})"
            );

            // Sanity: the base widths must be non-degenerate (the leaf shaped).
            assert!(
                base_d0 > 1.0 && base_d1 > 1.0 && base_d2 > 1.0,
                "degenerate base paragraph width(s): {base_d0}/{base_d1}/{base_d2} \
                 — the Text leaf did not shape; the ratio assertions would be vacuous",
            );

            // EXACT once-applied scale at depth 0 (no wrapper). HEAD reads 1.0
            // here — the Text widget never self-scales.
            assert!(
                (r0 - scale).abs() < EPS,
                "depth-0 (bare Text): a `text()` leaf at text_scale={scale} must \
                 render a paragraph {scale}× as wide as at text_scale=1.0 \
                 (scale applied ONCE by the widget's self-cascade); got ratio \
                 {r0} (width {scaled_d0} vs {base_d0}). 1.0 means Text ignores \
                 text_scale — it reads theme.font_size without \
                 cascade_with_accessibility.",
            );
            // EXACT once-applied scale under ONE Container. origin/main read
            // 1.5 here by COMPOUNDING through the Container; this fix reads 1.5
            // by the widget's own single self-scale (structural cascade neutral).
            assert!(
                (r1 - scale).abs() < EPS,
                "depth-1 (one Container): a `text()` leaf under one plain \
                 Container at text_scale={scale} must render {scale}× as wide \
                 as unscaled; got ratio {r1} (width {scaled_d1} vs {base_d1}).",
            );
            // EXACT once-applied scale under TWO Containers. origin/main read
            // 2.25 (= 1.5²) here — the Container scale compounded per hop. The
            // fix is depth-INVARIANT: still exactly 1.5×.
            assert!(
                (r2 - scale).abs() < EPS,
                "depth-2 (two Containers): a `text()` leaf under two nested \
                 plain Containers at text_scale={scale} must render {scale}× as \
                 wide as unscaled — NOT {scale}² (compounding); got ratio {r2} \
                 (width {scaled_d2} vs {base_d2}).",
            );
            // Depth-INVARIANCE: identical scaled width at every depth (the base
            // widths are equal too, so the scaled widths must be equal).
            assert!(
                (scaled_d0 - scaled_d1).abs() < EPS && (scaled_d1 - scaled_d2).abs() < EPS,
                "text_scale must be depth-INVARIANT for `Text`: the scaled \
                 paragraph width must be identical at depth 0 ({scaled_d0}), \
                 1 ({scaled_d1}), and 2 ({scaled_d2}). They differ — the scale \
                 grows with Container nesting depth (compounding).",
            );
        });
    });
}

/// Mutation-resistance pin at `text_scale = 2.0` (depth 2), where a compounding
/// regression is dramatic: correct = exactly 2.0× the unscaled width at every
/// depth; an origin/main-style compound would read 2.0³ = 8.0× at depth 2.
#[test]
fn text_widget_self_scales_text_scale_2x_two_containers_deep() {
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

            let scale = 2.0_f32;
            let base_d2 = width_at(1.0, 0xA021, 2);
            let scaled_d2 = width_at(scale, 0xA022, 2);
            let r2 = scaled_d2 / base_d2;

            eprintln!(
                "[CASCADE-TEXTSCALE/Text 2x] depth-2 ratio={r2:.4} \
                 (scaled {scaled_d2} vs base {base_d2})"
            );

            assert!(base_d2 > 1.0, "degenerate base width {base_d2}");
            assert!(
                (r2 - scale).abs() < EPS,
                "two Containers deep at text_scale=2.0: the `text()` leaf must \
                 render exactly 2.0× the unscaled width (applied ONCE); got ratio \
                 {r2} (width {scaled_d2} vs {base_d2}). A value near 8.0 means the \
                 scale compounded across both Container hops AND the widget; 1.0 \
                 means Text ignores text_scale entirely.",
            );
        });
    });
}

/// Negative control — at default `text_scale = 1.0` the self-scale is a no-op,
/// so the bare-Text width equals the under-Container width (guards a fix that
/// accidentally scales when it should not, or stops shaping).
#[test]
fn text_widget_text_scale_1x_is_noop_and_depth_invariant() {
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
            AccessibilityPreferences::set_system_for_test(AccessibilityPreferences::default()); // text_scale = 1.0

            let d0 = paragraph_width_at_depth(0xA031, 0);
            let d1 = paragraph_width_at_depth(0xA032, 1);
            let d2 = paragraph_width_at_depth(0xA033, 2);

            assert!(
                d0 > 1.0 && (d0 - d1).abs() < EPS && (d1 - d2).abs() < EPS,
                "text_scale=1.0 must leave the paragraph width depth-invariant \
                 and non-degenerate; got d0={d0}, d1={d1}, d2={d2}",
            );
        });
    });
}
