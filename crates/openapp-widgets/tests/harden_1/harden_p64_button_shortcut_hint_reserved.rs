//! Phase 6.4 AIRTIGHT (BUTTON-TOOLTIP #22, P2) — the shortcut hint width
//! must be RESERVED in `Button::layout` so it never overdraws the label at
//! the button's intrinsic size.
//!
//! # The bug this pins (band-aid-immune, BEHAVIORAL geometry)
//!
//! `Button::paint` draws the shortcut hint RIGHT-aligned to `bounds.width`
//! (`button.rs` `bounds.origin.x + bounds.size.width - hint_w - h_pad`), but
//! `Button::layout` (`button_intrinsic_from_label_size_with_padding`) reserves
//! width for ONLY the label (+ icon when present) — NOT the hint. So at the
//! button's INTRINSIC size, the right-aligned hint slides left UNDER the
//! label: the hint paragraph's origin.x lands BEFORE the label's right edge,
//! overdrawing the glyphs.
//!
//! ## Observable — the recorded paragraph geometry (MockPainter)
//!
//! Lay the button out at its INTRINSIC size (loose constraints), paint into
//! exactly that rect, and read the two `DrawParagraph` ops:
//!   - the LABEL paragraph (matched by the independently-shaped label
//!     intrinsic), and
//!   - the HINT paragraph (matched by the independently-shaped `sc.to_string()`
//!     glyph intrinsic at 13.0).
//! The contract: `hint.origin.x >= label.origin.x + label.width` (no overlap).
//! Pre-fix the hint slides left into the label → re-RED.
//!
//! # AP#18 revert-replay
//!
//! Revert the layout-side hint-width reservation arm → the intrinsic shrinks
//! back to label-only → the right-aligned hint overlaps the label →
//! `hint.origin.x < label.origin.x + label.width` → re-RED.
//!
//! Run (single named target only):
//! ```text
//! export CARGO_TARGET_DIR=/tmp/p64-airtight-target
//! cargo test -p openapp-widgets --features __test-support \
//!   --test harden_p64_button_shortcut_hint_reserved
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::{BoxConstraints, Platform, Size};
use openapp_paint::Paragraph;
use openapp_platform::{Key, Modifiers, Shortcut};
use openapp_signals::SignalScope;
use openapp_style::ComputedStyle;
use openapp_text::LaidOutParagraph;

use common::{on_main, paint_into_mock, solved_size};

const LABEL: &str = "Save Changes";
const HINT_FONT_SIZE: f32 = 13.0;

fn cmd_s() -> Shortcut {
    Shortcut::new(Modifiers::CMD, Key::Character("S".into()))
}

#[test]
fn shortcut_hint_does_not_overlap_label_at_intrinsic_size() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let theme = ComputedStyle::root_default();

            // Independently shape the label + the hint glyphs so we can
            // identify each recorded paragraph by its intrinsic size.
            let label_para = LaidOutParagraph::from_simple_string(
                LABEL,
                theme.font_size,
                theme.ink(&openapp_style::Theme::light()),
                openapp_geo::LayoutDirection::Ltr,
            );
            let label_intrinsic = label_para.intrinsic_size();
            let sc = cmd_s();
            // The hint paints the HOST rendering (`Display` is platform-aware
            // since plat-08); the macOS rendering pins the glyphs on every host.
            let hint_glyphs = sc.to_string();
            assert_eq!(
                sc.display_for(Platform::MacOs),
                "⌘S",
                "sanity: ⌘S glyph string"
            );
            let hint_para = LaidOutParagraph::from_simple_string(
                &hint_glyphs,
                HINT_FONT_SIZE,
                openapp_paint::Color::rgba(0, 0, 0, 0xFF),
                openapp_geo::LayoutDirection::Ltr,
            );
            let hint_intrinsic = hint_para.intrinsic_size();
            assert!(
                label_intrinsic.width > 0.0 && hint_intrinsic.width > 0.0,
                "sanity: both reference paragraphs have non-zero width",
            );
            // The label and hint shaped sizes must be distinguishable (so the
            // identify-by-size below is unambiguous).
            assert!(
                (label_intrinsic.width - hint_intrinsic.width).abs() > 1.0,
                "sanity: label ({label_intrinsic:?}) and hint ({hint_intrinsic:?}) \
                 widths must differ so each paragraph is identifiable",
            );

            // Lay the button out at its INTRINSIC size (loose constraints with
            // a generous max — the intrinsic is smaller, so `constrain` returns
            // the intrinsic). This is the exact box a parent flex would give a
            // button hugging its content.
            let button_build = || openapp_widgets::Button::new(LABEL).shortcut(sc.clone());
            let button = button_build();
            let intrinsic = solved_size(
                BoxConstraints::loose(Size {
                    width: 10_000.0,
                    height: 10_000.0,
                }),
                button_build,
            );
            assert!(
                intrinsic.width.is_finite() && intrinsic.width > 0.0,
                "sanity: intrinsic width is finite + positive (got {intrinsic:?})",
            );

            // Paint into EXACTLY the intrinsic rect.
            let bounds = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: intrinsic,
            };
            let mock = paint_into_mock(&button, bounds);

            let eps = 0.75_f32;
            let paragraphs: Vec<(
                openapp_geo::space::Point<openapp_geo::space::Committed>,
                Size,
            )> = mock.paragraph_calls().collect();
            assert_eq!(
                paragraphs.len(),
                2,
                "a shortcut button paints exactly the label + hint paragraphs \
                 (got {})",
                paragraphs.len(),
            );

            // Identify the label paragraph and the hint paragraph by shaped size.
            let label_rec = paragraphs
                .iter()
                .find(|(_, sz)| (sz.width - label_intrinsic.width).abs() <= eps)
                .copied()
                .expect("the label paragraph must be in the op-stream");
            let hint_rec = paragraphs
                .iter()
                .find(|(_, sz)| (sz.width - hint_intrinsic.width).abs() <= eps)
                .copied()
                .expect("the hint paragraph must be in the op-stream");

            let (label_origin, label_sz) = label_rec;
            let (hint_origin, _hint_sz) = hint_rec;
            let label_right = label_origin.x + label_sz.width;

            assert!(
                hint_origin.x >= label_right - eps,
                "at the button's INTRINSIC width ({:.2}) the right-aligned \
                 shortcut hint (origin.x = {:.2}) overdraws the label (right \
                 edge = {:.2}). The hint width is not reserved in \
                 `Button::layout`. Reserve it parallel to the icon arm.",
                intrinsic.width,
                hint_origin.x,
                label_right,
            );
        });
    });
}

// ── PROPTEST — button intrinsic is monotonic in padding, never non-finite /
//    negative; ControlSize::metrics strictly Small < Medium < Large. ──
mod proptests {
    use super::*;
    use openapp_widgets::{Button, ControlSize};
    use proptest::prelude::*;

    fn intrinsic_for(size: ControlSize, with_shortcut: bool, label: &str) -> Size {
        let l = label.to_string();
        on_main(move || {
            let scope = SignalScope::new();
            scope.run(|| {
                let build = || {
                    let b = Button::new(l.clone()).size(size);
                    if with_shortcut {
                        b.shortcut(cmd_s())
                    } else {
                        b
                    }
                };
                solved_size(
                    BoxConstraints::loose(Size {
                        width: 10_000.0,
                        height: 10_000.0,
                    }),
                    build,
                )
            })
        })
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(48))]

        /// The intrinsic size is always finite + strictly positive, for any
        /// label, any size, with or without a shortcut.
        #[test]
        fn intrinsic_is_finite_positive(
            label in "[A-Za-z ]{1,24}",
            big in any::<bool>(),
            with_sc in any::<bool>(),
        ) {
            let size = if big { ControlSize::Large } else { ControlSize::Small };
            let s = intrinsic_for(size, with_sc, &label);
            prop_assert!(s.width.is_finite() && s.height.is_finite(), "finite");
            prop_assert!(s.width > 0.0 && s.height > 0.0, "positive: {s:?}");
        }

        /// Larger padding ⇒ strictly larger intrinsic box (Large > Small on
        /// BOTH axes), shortcut held constant.
        #[test]
        fn intrinsic_monotonic_in_size(
            label in "[A-Za-z ]{1,24}",
            with_sc in any::<bool>(),
        ) {
            let small = intrinsic_for(ControlSize::Small, with_sc, &label);
            let large = intrinsic_for(ControlSize::Large, with_sc, &label);
            prop_assert!(large.width > small.width, "Large.w {} > Small.w {}", large.width, small.width);
            prop_assert!(large.height > small.height, "Large.h {} > Small.h {}", large.height, small.height);
        }

        /// Adding a shortcut never SHRINKS the intrinsic width (the reservation
        /// is additive) — and for a non-empty hint it strictly grows it.
        #[test]
        fn shortcut_widens_or_keeps_intrinsic(
            label in "[A-Za-z ]{1,24}",
        ) {
            let without = intrinsic_for(ControlSize::Medium, false, &label);
            let with = intrinsic_for(ControlSize::Medium, true, &label);
            prop_assert!(
                with.width >= without.width,
                "with-shortcut width {} must be >= without {}",
                with.width, without.width,
            );
        }
    }

    /// ControlSize::metrics ordering is reflected in the resolved intrinsic:
    /// Small < Medium < Large width AND height (same label, no shortcut).
    #[test]
    fn button_size_strict_ordering() {
        let s = intrinsic_for(ControlSize::Small, false, "Go");
        let m = intrinsic_for(ControlSize::Medium, false, "Go");
        let l = intrinsic_for(ControlSize::Large, false, "Go");
        assert!(
            s.width < m.width && m.width < l.width,
            "width Small<Medium<Large: {s:?} {m:?} {l:?}"
        );
        assert!(
            s.height < m.height && m.height < l.height,
            "height Small<Medium<Large"
        );
    }
}
