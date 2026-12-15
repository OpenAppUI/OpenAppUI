//! Seam #6 — LaidOutParagraph → Button label (boundary test).
//!
//! **Producer:** `LaidOutParagraph::from_simple_string` at
//! `crates/openapp-text/src/paragraph.rs:137`.
//! **Consumer:** Button label paint body at
//! `crates/openapp-widgets/src/button.rs::paint` (post-SA32).
//!
//! Per STAFF_GUIDE anti-pattern #9 + ARCH §3.10 seam map, the seam
//! test asserts the spy painter records ≥1 `draw_paragraph` call
//! whose paragraph has a NON-ZERO intrinsic size (the canonical
//! `Paragraph` trait surface for "this paragraph contains glyphs").
//!
//! ## SA32 regression target — empty-paragraph defect
//!
//! Pre-SA32, `Button::paint` constructed
//! `LaidOutParagraph::new_empty()` and discarded the label string.
//! `new_empty()`'s intrinsic_size is zero. Post-SA32 the body routes
//! through `LaidOutParagraph::from_simple_string(label, font_size,
//! color)` and the resulting paragraph has a non-zero intrinsic_size.
//!
//! ## Why intrinsic_size, not glyph_count
//!
//! The object-safe [`openapp_paint::Paragraph`] trait surface exposes
//! `intrinsic_size()` as the canonical "this paragraph has shaped
//! content" indicator (`new_empty()` returns `Size::default()` →
//! zero, while a real shaped paragraph returns a non-zero size). The
//! card pseudocode names `glyph_count() > 0`; that method exists only
//! as an inherent on `LaidOutParagraph` (not on the trait). The spy
//! painter receives `&dyn Paragraph` and can only call trait methods.
//! Asserting `intrinsic_size > 0` carries the same SA32 regression
//! signal — both fire on an empty paragraph and both pass on a
//! shaped one.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::test_support::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::Runtime;
use openapp_widgets::button;

// ── Singleton worker ──────────────────────────────────────────────────

use openapp_widgets_testkit::on_main;

/// SEAM #6 — Button paints a non-empty paragraph for its label.
///
/// Builds a button with a known-non-empty label (`"Increment"`),
/// drives layout + paint through the production runtime, asserts the
/// spy painter recorded ≥1 `draw_paragraph` call with non-zero
/// intrinsic size.
#[test]
fn seam_paragraph_to_button_label_paints_nonempty_glyphs() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let widget = button("Increment");

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(6).unwrap()));
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(widget));
            runtime.set_root(root_id);
            runtime.layout(Size {
                width: 200.0,
                height: 60.0,
            });

            let mut spy = MockPainter::default();
            runtime.paint(&mut spy);

            let paragraph_intrinsic_sizes: Vec<Size> = spy
                .paragraph_calls()
                .map(|(_origin, intrinsic)| intrinsic)
                .collect();
            assert!(
                !paragraph_intrinsic_sizes.is_empty(),
                "LaidOutParagraph→Button-label seam: button must paint at \
                 least one paragraph for its label. Recorded paragraph \
                 calls: 0. Pre-SA32 regression target — pre-SA32 button \
                 paint discarded the label."
            );
            for (i, sz) in paragraph_intrinsic_sizes.iter().enumerate() {
                assert!(
                    sz.width > 0.0 && sz.height > 0.0,
                    "LaidOutParagraph→Button-label seam: paragraph[{}] \
                     intrinsic_size = {:?} must be non-zero (SA32 \
                     empty-paragraph regression target — pre-SA32 \
                     button paint constructed LaidOutParagraph::\
                     new_empty() whose intrinsic_size is zero).",
                    i,
                    sz
                );
            }
        });
    })
}
