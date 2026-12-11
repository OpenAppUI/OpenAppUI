//! INTENTIONAL RED — EXPECTED TO FAIL until phase6.4-ProAppStructural p64-15-text-selectable.
//!
//! # What this pins (band-aid-immune, behavioral)
//!
//! WIDGETS.md §1 (docs/WIDGETS.md:83, :93) specifies `Text::selectable(bool)`:
//! "`selectable` enables selection highlighting and clipboard copy; caret
//! rendering is off (not editable)."
//!
//! A `.selectable(true)` Text MUST respond to a press-drag-release gesture by
//! building a non-empty selection over the dragged-across glyph range AND
//! painting a selection-highlight overlay for that range. The DOWNSTREAM
//! OBSERVABLE is the **highlight rects the selectable Text paints**: after a
//! left-button drag from the box's left edge to its right edge, `Text::paint`
//! emits one-or-more `fill_rect` highlight calls (the selection overlay,
//! `LaidOutParagraph::selection_rects`); a pre-drag Text paints ZERO
//! highlight rects (only the `draw_paragraph` glyph op).
//!
//! This is a PROD-PATH, SELF-MANAGING witness (REACTIVE-SWAP P0 doctrine):
//! the selection lives in the widget's OWN interior-mutable state, read in
//! its OWN `paint` body — NOT a `dynamic()`/`show` reactive node. The witness
//! drives `Widget::handle` (MouseDown/MouseMove/MouseUp) then `paint`,
//! exactly the live runtime order, with no test-harness `finalize(queue)`.
//! It PAINTS ONCE FIRST so the widget caches its bounds (the
//! Slider/ScrollArea/RadioGroup `cached_bounds: Cell<Rect>` idiom) before the
//! drag maps the window-local pointer into paragraph-local coords.
//!
//! ## Why RED today (the gap, re-derived on b6253acc)
//!
//! - `crates/openapp-widgets/src/text.rs` has NO `fn selectable` builder and
//!   no selection state on `Text` (struct fields end at `measure_memo`).
//! - `impl Widget for Text` (text.rs:~810) returns
//!   `EventResult::Ignored` unconditionally — Text handles no pointer events.
//! - `Text::paint` (text.rs:~785) draws ONLY the paragraph (one
//!   `draw_paragraph_cached`), no selection-highlight `fill_rect`.
//! - The substrate EXISTS but is unused by `Text`:
//!   `LaidOutParagraph::hit_test` (paragraph.rs:276, pointer→byte) +
//!   `selection_rects` (paragraph.rs:470) + the engine's concrete
//!   `LaidOutParagraph`. NOTE the blast: `Text::cached_paragraph` holds
//!   `Arc<dyn Paragraph>` (the trait object), and `hit_test`/`selection_rects`
//!   are CONCRETE `LaidOutParagraph` methods NOT on the `Paragraph` trait —
//!   so p64-15 must retain/re-derive a concrete paragraph for hit-testing.
//!
//! So today `.selectable(true)` does NOT COMPILE (no such builder) — a RED
//! for the right reason: the production API is absent.
//!
//! ## Greens on
//!
//! phase6.4-ProAppStructural p64-15-text-selectable:
//!   * add `Text::selectable(bool)` builder + struct field;
//!   * add interior-mutable selection state (anchor/focus byte offsets in a
//!     `RefCell`) self-managed by the widget, plus a `Cell<Rect>` cached at
//!     paint time so `handle` can map a window-local pointer into
//!     paragraph-local coords;
//!   * `Widget::handle` MouseDown(Left) sets anchor via paragraph
//!     hit_test, MouseMove (while pressed) extends focus, MouseUp finalizes —
//!     returning `EventResult::Handled` for the drag;
//!   * `Text::paint` reads the live selection and paints
//!     `selection_rects(range)` highlight `fill_rect`s UNDER the glyph draw.
//!   (Clipboard copy on Cmd+C is the sibling AC, pinned by the copy witness —
//!   NOT this file.)
//!
//! ## AP#18 revert-replay
//!
//! Reverting the highlight-paint arm in `Text::paint` re-RED's this: the
//! drag still updates selection state but no `fill_rect` highlight is
//! emitted, so `after > 0` fails.
//!
//! DO NOT delete, #[ignore], or weaken this test. Registry:
//! docs/build/phase6.4-ProAppStructural/INDEX.md.

#[allow(unused_imports)]
use crate::common;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::{Modifiers, MouseButton};
use openapp_signals::SignalScope;
use openapp_widget::{EventCtx, InterceptionStack, Widget};
use openapp_widgets::text;
use openapp_widgets::Styled; // CARD A7 — text-family style-PROPERTY builders come from this trait

use common::on_main;

const CONTENT: &str = "Selectable text content";
const BOX_W: f32 = 240.0;
const BOX_H: f32 = 24.0;
const FONT: f32 = 14.0;

fn bounds() -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: BOX_W,
            height: BOX_H,
        },
    }
}

/// Count the highlight `fill_rect` calls the widget paints (the selection
/// overlay). The paragraph glyph draw is a `draw_paragraph`, NOT a
/// `fill_rect`, so a Text with no selection records zero rects.
fn highlight_rect_count(
    owner: &openapp_widgets_testkit::FixtureGeometry,
    widget: &openapp_widgets::Text,
) -> usize {
    let mock = owner.paint_into_mock(widget);
    mock.calls.iter().filter(|c| c.rect().is_some()).count()
}

/// Drive a left-button press-drag-release across the full box width through
/// the real `Widget::handle` path (no harness queue), inside a live
/// `SignalScope` (the established bare-EventCtx idiom — see behav_p5_3_list_view
/// / behav_fix58_virtual_list_row_at_floor).
fn drag_full_width(scope: &SignalScope, widget: &openapp_widgets::Text) {
    let m = Modifiers::default();
    let press = openapp_platform::input_recipe::MouseDown {
        pos: openapp_geo::space::Point::new(2.0, BOX_H / 2.0),
        button: MouseButton::Left,
        modifiers: m,
        click_count: 1,
    }
    .build();
    let mov = openapp_platform::input_recipe::MouseMove {
        pos: openapp_geo::space::Point::new(BOX_W - 2.0, BOX_H / 2.0),
        modifiers: m,
    }
    .build();
    let release = openapp_platform::input_recipe::MouseUp {
        pos: openapp_geo::space::Point::new(BOX_W - 2.0, BOX_H / 2.0),
        button: MouseButton::Left,
        modifiers: m,
    }
    .build();
    for e in [press, mov, release] {
        let mut interception = InterceptionStack::default();
        let mut focus_request = openapp_widget::DispatchEffects::default();
        let mut ctx = EventCtx::new(scope, &mut interception, &mut focus_request);
        let _ = widget.handle(&mut ctx, &e);
    }
}

#[test]
fn p64_text_selectable_drag_paints_selection_highlight() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut widget = text(CONTENT).font_size(FONT).selectable(true);
            let mut geometry_owner = openapp_widgets_testkit::FixtureGeometry::default();
            geometry_owner.prepare(&mut widget, bounds());

            // PAINT ONCE FIRST so the widget caches its bounds (the
            // cached_bounds idiom) — handle needs them to hit-test the
            // pointer. Also asserts the pre-drag state: no selection → no
            // highlight rects.
            let before = highlight_rect_count(&geometry_owner, &widget);
            assert_eq!(
                before, 0,
                "a selectable Text with no active selection must paint zero \
                 highlight fill_rects (got {before})"
            );

            // Drive the real prod gesture: press-drag-release across the box.
            drag_full_width(&scope, &widget);

            // After the drag: a non-empty selection exists → the paint body
            // emits selection-highlight fill_rects.
            let after = highlight_rect_count(&geometry_owner, &widget);
            assert!(
                after > 0,
                "P64 WITNESS (INTENDED RED until p64-15 wires Text selection \
                 state + selection_rects highlight paint): a left-button drag \
                 across a .selectable(true) Text must build a non-empty \
                 selection and paint >= 1 highlight fill_rect; got {after} \
                 highlight rects (selection not tracked, or highlight not \
                 painted)."
            );
        });
    });
}
