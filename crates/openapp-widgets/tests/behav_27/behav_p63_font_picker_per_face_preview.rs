//! **Phase 6.3 — FontPicker per-face preview (FP-1, v0.2-feature pulled into
//! v0.1).** Each family row's label is shaped in the FACE it names — "Menlo"
//! drawn in Menlo, "Arial" in Arial — via the new `Combobox::option_typeface`
//! per-row hook + the text layer's `font_family` shaping
//! (`LaidOutParagraph::from_simple_string_in_family`).
//!
//! Band-aid-immune observable: the painted row paragraph's `PaintCacheKey`
//! carries `font_family` (the 5-tuple `(text, family, size, color, width)`). The
//! body's `row_label_cache_key_for_test` builds the paragraph through the EXACT
//! `paint` row-render path, so the key it returns is what the widget actually
//! draws. A key built with the named family CANNOT equal the default-face (`""`)
//! key, so this cannot be left false-green.
//!
//! AP#18: reverting the `.option_typeface(..)` wiring in `FontPicker::new`
//! (or the `option_typeface` branch in `ComboboxBody::row_label_paragraph`)
//! drops the rows back to the default face → the named-family asserts re-RED.
#![forbid(unsafe_code)]

use openapp_paint::{Color, PaintCacheKey};
use openapp_signals::{Signal, SignalScope};
use openapp_widgets::{font_picker, Combobox};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const ROW_FONT_SIZE: f32 = 13.0; // mirrors combobox.rs ROW_FONT_SIZE

fn expected_key(text: &str, family: &str, c: Color) -> PaintCacheKey {
    let mut style = openapp_text::TextStyle::plain(ROW_FONT_SIZE, c);
    style.font_family = family.to_owned();
    openapp_text::ShapingKey::new(
        &style,
        &openapp_text::ParagraphOptions::default(),
        openapp_geo::LayoutDirection::Ltr,
    )
    .paint_cache_key(text, f32::INFINITY)
}

#[test]
fn combobox_option_typeface_shapes_each_row_in_its_named_face() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let color = Color::rgb(0, 0, 0);
            let selected = Signal::new(String::new());
            let options = Signal::new(vec!["Menlo".to_string(), "Arial".to_string()]);
            // The mechanism: a per-row typeface = the row value itself.
            let cb = Combobox::new(selected)
                .options(options)
                .option_label(|s: &String| s.clone())
                .option_typeface(|s: &String| Some(s.clone()));
            let body = cb.fresh_body_for_test();

            for fam in ["Menlo", "Arial"] {
                let key = body
                    .row_label_cache_key_for_test(&fam.to_string(), color)
                    .expect("row paragraph stamps a PaintCacheKey");
                assert_eq!(
                    key,
                    expected_key(fam, fam, color),
                    "row '{fam}' must be shaped in the '{fam}' face (per-row typeface)"
                );
                // And explicitly NOT the system-default face.
                assert_ne!(
                    key,
                    expected_key(fam, "", color),
                    "row '{fam}' must NOT fall back to the default face"
                );
            }
        });
    });
}

#[test]
fn font_picker_rows_preview_in_their_own_family() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let color = Color::rgb(0, 0, 0);
            // FontPicker pulls families from the host enumeration; assert the
            // FIRST available family's row renders in that family's face — the
            // FP-1 wiring. (Skia's platform FontMgr reports system fonts here.)
            let families = openapp_text::available_font_families();
            if families.is_empty() {
                return; // fontless host — nothing to preview
            }
            let first = families[0].clone();

            let selected = Signal::new(String::new());
            let fp = font_picker(selected);
            let body = fp.fresh_body_for_test();

            let key = body
                .row_label_cache_key_for_test(&first, color)
                .expect("row paragraph stamps a PaintCacheKey");
            assert_eq!(
                key,
                expected_key(&first, &first, color),
                "FontPicker row '{first}' must preview in the '{first}' face (FP-1 wiring)"
            );
            assert_ne!(
                key,
                expected_key(&first, "", color),
                "FontPicker row '{first}' must NOT render in the default face \
                 (reverting .option_typeface(..) in FontPicker::new — AP#18)"
            );
        });
    });
}
