//! CARD A2 (widget half) — the TYPE token drives real text measurement.
//!
//! `ComputedStyle::from_theme` seeds the cascade-root `font_size` from
//! `Theme::type_scale.body` (A2). This witness proves that seed is not inert
//! bookkeeping: a bare `text(..)` widget (no per-widget `.font_size` — it
//! INHERITS the cascade) measures a paragraph whose advance scales LINEARLY with
//! the token. Doubling `type_scale.body` doubles the measured intrinsic width.
//!
//! Observable: the intrinsic width of the `draw_paragraph` the production paint
//! walk records through a `MockPainter`, driven by the real `Runtime` layout +
//! paint. The cascade root is installed via `Runtime::set_theme(
//! ComputedStyle::from_theme(&theme))` — the exact conversion `subscribe_theme`
//! performs on a live theme write.
//!
//! Why a RELATIONSHIP, not an absolute: the witness pins `w(2·body) ≈ 2·w(body)`
//! (proportional advance), never a literal pixel width — glyph metrics are the
//! font's, not the framework's. Linearity is the invariant that only holds when
//! the cascade-root `font_size` (token-sourced) actually reaches the shaper.
//!
//! # Band-aid immunity / AP#18
//!
//! A fix that severs the token from the cascade root — e.g. `from_theme`
//! hard-coding `style.font_size = 14.0`, or the text path reading a frozen size —
//! measures BOTH scenes at the same face, collapsing the ratio to ~1.0 and
//! turning this RED. A2 is value-preserving, so at HEAD (post-A1, the accessor
//! already read the token) this is GREEN and stays GREEN under an AP#18 revert of
//! the A2 diff; its teeth are the hard-code band-aid, which it catches.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::test_support::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_style::{ComputedStyle, Theme, ThemeSpec, TypeScale};
use openapp_widget::Runtime;
use openapp_widgets::text;

// ── main-thread serializer (signals are main-thread-pinned) ───────────────
use openapp_widgets_testkit::on_main;

/// Measure the widest `draw_paragraph` intrinsic width for a bare (cascade-
/// inheriting) `text(label)` under a cascade root whose `type_scale.body` is
/// `body`. A wide viewport keeps the single line unwrapped so the intrinsic
/// width reflects the shaped advance, not a wrap.
fn measure_advance(label: &'static str, body: f32) -> f32 {
    let scope = SignalScope::new();
    scope.run(|| {
        let widget = text(label); // no .font_size ⇒ inherits the cascade root
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(42).unwrap()));
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(widget));
        runtime.set_root(root_id);

        let theme = ThemeSpec::light()
            .with_type_scale(TypeScale::baseline().with_body(body))
            .resolve();
        runtime.set_theme(ComputedStyle::from_theme(&theme));

        runtime.layout(Size {
            width: 4000.0,
            height: 400.0,
        });
        let mut spy = MockPainter::default();
        runtime.paint(&mut spy);

        let widest = spy
            .paragraph_calls()
            .map(|(_origin, intrinsic)| intrinsic.width)
            .fold(0.0_f32, f32::max);
        assert!(
            widest > 0.0,
            "text('{label}') must paint a non-empty paragraph at body={body}"
        );
        widest
    })
}

/// A bare `text` widget's measured advance scales LINEARLY with the cascade-root
/// `type_scale.body` — proof the token-sourced cascade-root font size reaches the
/// shaper. Doubling the token doubles the advance (± a small tolerance for
/// sub-pixel hinting / rounding).
#[test]
fn text_advance_scales_linearly_with_type_scale_body() {
    on_main(|| {
        let label = "The quick brown fox 0123456789";
        let base = measure_advance(label, 14.0);
        let doubled = measure_advance(label, 28.0);

        let ratio = doubled / base;
        assert!(
            (ratio - 2.0).abs() < 0.05,
            "doubling type_scale.body must ~double the text advance (cascade-root \
             font size is token-sourced and reaches the shaper): base={base}, \
             doubled={doubled}, ratio={ratio} (expected ~2.0). A ratio near 1.0 \
             means the token is NOT reaching the cascade root."
        );
    });
}

/// Sanity floor: `Theme::light()` and a body-only-overridden theme differ in the
/// measured advance — the token is a live input to measurement, not ignored.
#[test]
fn default_theme_and_larger_body_measure_differently() {
    on_main(|| {
        let label = "MMMMMMMMMM";
        // Theme::light() carries the baseline body (14.0) at the cascade root.
        let default_root = ComputedStyle::from_theme(&Theme::light()).font_size;
        let small = measure_advance(label, default_root);
        let large = measure_advance(label, default_root + 10.0);
        assert!(
            large > small,
            "a larger type_scale.body must yield a wider advance (token drives \
             measurement): small={small}, large={large}"
        );
    });
}
