//! **CARD B5 — a Styleable STATE slot overlays the Styled PROPERTY.**
//!
//! The text family carries BOTH style axes: the PROPERTIES axis
//! ([`openapp_widget::Styled`] — `.background(..)` / `.corner_radius(..)` /
//! `.border(..)`) and the STATES axis ([`openapp_style::Styleable`] —
//! `.style(..)` / `.hover_style(..)` / `.focus_style(..)` / `.active_style(..)`
//! / `.disabled_style(..)`). B5 pins the ONE canonical precedence between them,
//! defined once in [`openapp_widget::resolve_styled_slots`]:
//!
//! ```text
//! token default pack → cascade → Styled property → Styleable state slot
//! ```
//!
//! i.e. **a state slot for the current pseudo-state beats the resting property**
//! (`focus_style` background beats `.background()` while focused), and **absent a
//! slot for that state the property stands** (a `.background()` with no matching
//! state slot paints on every state).
//!
//! Observable, band-aid-immune: the FIRST solid `FillRrect` a text widget emits
//! is its own background pill (`ctx.painter.fill_rrect(bounds, corner, &computed
//! .background)`), the same fill-color observable the C4 shared-resolver parity
//! witness uses. The marker colors are deliberately off-theme so a captured fill
//! carrying one is unambiguous.
//!
//! ## RED-first
//!
//! `text_field_focus_style_background_beats_property` (+ the sibling arms) is the
//! RED-first arm: pre-B5 the text family resolved chrome as
//! `resolve_reset(props.background, Some(computed.background))` — the PROPERTY
//! winning over the state-slot-composed `computed`, the INVERSE of the canonical
//! order — so a `.focus_style(bg(YELLOW))` was silently dropped when
//! `.background(BLUE)` was also set (the captured focus fill was BLUE). Post-B5
//! the property folds INTO the base beneath the state slots, so the focus overlay
//! wins and the captured fill is YELLOW.
//!
//! ## AP#18 (revert-replay)
//!
//! Reverting the text-family paint hunks to the `resolve_reset(props.*, Some(
//! computed.*))` property-over-slot form re-REDs the `*_beats_property` arms (the
//! captured focus fill reverts to the property color), while the `*_property_
//! stands` / default arms stay green.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::{Style, Styleable, Theme};
use openapp_text::{EditHistory, RichStyle, StyledString};
use openapp_widget::{Runtime, Styled, Widget};
use openapp_widgets::{rich_text_area, rich_text_field, text_area, text_field};

use crate::common::on_main;

const VIEWPORT: Size = Size {
    width: 220.0,
    height: 60.0,
};

/// Off-theme resting property marker (no default text-field palette produces it).
const PROP_BG: Color = Color::rgba(7, 131, 89, 255);
/// Off-theme focus-slot marker, distinct from [`PROP_BG`].
const SLOT_BG: Color = Color::rgba(196, 61, 143, 255);

/// A `Style` whose only set field is a solid `background`.
fn bg(color: Color) -> Style {
    Style::default().with_background(color)
}

/// Mount `build()`'s widget as the `Runtime` root under `Theme::light()`,
/// OPTIONALLY drive the arena FOCUS bit before paint, run a real
/// `Runtime::paint` into a `MockPainter`, and return the solid `FillRrect`
/// colors in record order. Mirrors the C4 shared-resolver-parity harness
/// (`behav_style_slots_shared_resolver_parity`), adding the pre-paint pseudo
/// bit so a state slot's overlay is exercised.
fn paint_fills<F, W>(rt_seed: u64, focus: bool, build: F) -> Vec<Color>
where
    F: FnOnce() -> W + Send + 'static,
    W: Widget + 'static,
{
    on_main(move || {
        openapp_text::install_default_text_model_registry_factory();
        let widget = build();

        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(rt_seed).unwrap()));
        let (root, _h) = runtime.arena_mut().insert(Box::new(widget));
        runtime.set_root(root);

        // Inject the light theme through the production subscribe seam.
        let theme_signal: Signal<Theme> = Signal::new(Theme::light());
        runtime.subscribe_theme(theme_signal);
        SignalRuntime::flush();

        runtime.layout(VIEWPORT);

        if focus {
            // Use the production focus transition.
            runtime.set_focus(Some(root));
        }

        let mut painter = MockPainter::new();
        runtime.paint(&mut painter as &mut dyn Painter);
        let fills: Vec<Color> = painter
            .calls
            .iter()
            .filter_map(|call| match call {
                PaintCall::FillRrect {
                    paint: Paint::Solid(c),
                    ..
                } => Some(*c),
                _ => None,
            })
            .collect();
        assert!(
            !fills.is_empty(),
            "expected at least one solid FillRrect from the field's paint pass; \
             calls = {:?}",
            painter.calls
        );

        drop(runtime);
        SignalRuntime::flush();
        fills
    })
}

fn eh() -> EditHistory<openapp_text::GapBuffer> {
    EditHistory::new(openapp_text::GapBuffer::new())
}

fn styled() -> StyledString {
    StyledString::with_text("", RichStyle::default())
}

// ── The default surface (no property, no slot) — the byte-identical floor. ──

#[test]
fn text_field_default_paints_theme_surface_not_markers() {
    let fills = paint_fills(0xB501, false, || text_field(eh()).build());
    assert!(
        !fills.contains(&PROP_BG) && !fills.contains(&SLOT_BG),
        "a default TextField must paint its themed surface, never a marker. \
         Fills: {fills:?}"
    );
}

// ── property STANDS (no matching state slot) — GREEN before AND after B5. ──

#[test]
fn text_field_property_stands_without_slot_resting() {
    let fills = paint_fills(0xB502, false, || {
        text_field(eh()).background(Paint::Solid(PROP_BG)).build()
    });
    assert_eq!(
        fills[0], PROP_BG,
        "a resting TextField with ONLY `.background(PROP_BG)` must paint the \
         property (no state slot competes). Fills: {fills:?}"
    );
}

#[test]
fn text_field_property_stands_on_focus_without_focus_slot() {
    // `.background(PROP_BG)` + a NON-background focus slot: the focus overlay
    // does not touch background, so the property still paints while focused.
    let fills = paint_fills(0xB503, true, || {
        text_field(eh())
            .background(Paint::Solid(PROP_BG))
            .focus_style(Style::default().with_corner_radius(9.0))
            .build()
    });
    assert_eq!(
        fills[0], PROP_BG,
        "a focused TextField whose focus slot sets only corner_radius must keep \
         the `.background(PROP_BG)` property fill (absent a background slot, the \
         property stands). Fills: {fills:?}"
    );
}

// ── the slot WINS for its state (RED-first) — focus_style bg beats property. ──

#[test]
fn text_field_focus_style_background_beats_property() {
    let resting = paint_fills(0xB504, false, || {
        text_field(eh())
            .background(Paint::Solid(PROP_BG))
            .focus_style(bg(SLOT_BG))
            .build()
    });
    assert_eq!(
        resting[0], PROP_BG,
        "unfocused: the resting property stands (focus slot inert). Fills: {resting:?}"
    );

    let focused = paint_fills(0xB505, true, || {
        text_field(eh())
            .background(Paint::Solid(PROP_BG))
            .focus_style(bg(SLOT_BG))
            .build()
    });
    assert_eq!(
        focused[0], SLOT_BG,
        "focused: the `.focus_style(bg(SLOT_BG))` STATE slot must beat the \
         `.background(PROP_BG)` PROPERTY (canonical order: property → state \
         slot). Pre-B5 the property won (resolve_reset over the resolved \
         slots) and this captured PROP_BG — the right-reason RED. Fills: {focused:?}"
    );
}

#[test]
fn text_area_focus_style_background_beats_property() {
    let focused = paint_fills(0xB506, true, || {
        text_area(eh())
            .background(Paint::Solid(PROP_BG))
            .focus_style(bg(SLOT_BG))
            .build()
    });
    assert_eq!(
        focused[0], SLOT_BG,
        "TextArea: focus slot beats the background property. Fills: {focused:?}"
    );
}

#[test]
fn rich_text_field_focus_style_background_beats_property() {
    let focused = paint_fills(0xB507, true, || {
        rich_text_field(styled())
            .background(Paint::Solid(PROP_BG))
            .focus_style(bg(SLOT_BG))
            .build()
    });
    assert_eq!(
        focused[0], SLOT_BG,
        "RichTextField: focus slot beats the background property. Fills: {focused:?}"
    );
}

#[test]
fn rich_text_area_focus_style_background_beats_property() {
    let focused = paint_fills(0xB508, true, || {
        rich_text_area(styled())
            .background(Paint::Solid(PROP_BG))
            .focus_style(bg(SLOT_BG))
            .build()
    });
    assert_eq!(
        focused[0], SLOT_BG,
        "RichTextArea: focus slot beats the background property. Fills: {focused:?}"
    );
}
