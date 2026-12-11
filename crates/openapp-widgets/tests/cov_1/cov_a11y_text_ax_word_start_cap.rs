//! **Editable text × A11y (a11y-airtight, coverage) — the `word_starts`
//! `> u8::MAX` truncation degrade, driven through a REAL `TextField`.**
//!
//! accesskit packs a run's `word_starts` as a `Vec<u8>` of CHARACTER indices, so
//! a word segment beginning past character index 255 is UNREPRESENTABLE and the
//! list must truncate there (`text_ax::word_starts_for_line:245-246`) — a bare
//! `ci as u8` would WRAP (256 → 0), corrupting VoiceOver word-by-word motion.
//! The witness union's editable-text tests all use short lines, so this break
//! arm was dark. Here a field whose single (non-wrapping) line carries far more
//! than 256 word segments publishes a `word_starts` list that stays STRICTLY
//! INCREASING and bounded ≤ 255 — the load-bearing shape a wrapped cast breaks.
//!
//! Band-aid-immune: the observable is the published run's `word_starts`
//! monotonicity + bound, read off the widget's REAL `accessibility_text`. AP#18:
//! replacing the `if ci > u8::MAX { break }` with `ci as u8` (wrap) injects a
//! non-increasing wrapped value → the monotonic assertion REDs.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::Painter;
use openapp_style::Theme;
use openapp_text::caret::install_default_text_model_registry_factory;
use openapp_text::EditHistory;
use openapp_widget::{Widget, WidgetArena};
use openapp_widgets::{text_field, TextField};

type Model = EditHistory<openapp_text::GapBuffer>;

// Wide enough that a single-line field never wraps (single-line fields shape at
// INFINITY width anyway, but the paint bounds must be finite).
const BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 4000.0,
        height: 60.0,
    },
};

fn paint_once<W: Widget>(widget: &W, scale: f32) {
    let computed = (Theme::light()).clone();
    let arena = WidgetArena::new();
    let id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    let mut painter = MockPainter::new();
    let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
        &mut painter as &mut dyn Painter,
        &computed,
        scale,
        id,
        &arena,
    );
    let mut geometry = common::FixtureGeometry::default();
    geometry.publish_with_theme(
        widget,
        BOUNDS,
        openapp_style::ComputedStyle::from_theme(&computed),
        std::rc::Rc::new(computed.clone()),
        openapp_geo::LayoutDirection::Ltr,
        common::produced_pseudo_state(widget),
    );
    common::refresh_widget_geometry(widget, BOUNDS);
    geometry.paint(&mut ctx, widget);
}

#[test]
fn field_with_over_256_word_segments_truncates_word_starts_monotonically() {
    on_main(|| {
        install_default_text_model_registry_factory();
        // 400 "a" words separated by spaces on ONE line ⇒ ~800 UAX-29 word
        // segments, far past the 256-character u8 ceiling.
        let line = "a ".repeat(400);
        let field = text_field(Model::new(openapp_text::GapBuffer::from(line.clone()))).build();
        paint_once(&field, 1.0);

        let content = <TextField<Model> as Widget>::accessibility_text(&field)
            .expect("a non-secure field publishes text");
        assert_eq!(content.runs.len(), 1, "single-line field → one run");
        let ws = &content.runs[0].word_starts;

        // The run addresses far more than 256 characters (so word segments DO
        // exist past char 255 — the truncation arm is genuinely engaged).
        assert!(
            content.runs[0].character_lengths.len() > 256,
            "the line has > 256 addressable characters"
        );
        assert!(!ws.is_empty(), "some word starts publish");
        // Every published word start is ≤ 255 by TYPE (`word_starts` is a u8
        // vector — representability holds by construction). The load-bearing
        // invariant is that the list is STRICTLY INCREASING — the shape a
        // `ci as u8` wrap (256 → 0) would violate.
        assert!(
            ws.windows(2).all(|w| w[0] < w[1]),
            "word_starts stays strictly increasing — the truncation `break` \
             stops before an index would wrap past u8::MAX, so no wrapped 0 \
             re-appears mid-list"
        );
    });
}
