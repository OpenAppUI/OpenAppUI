//! The `labeled(..)` form-row primitive.
//!
//! `labeled("Email", text_field(model))` renders a [`Text`] label above the
//! control (the `FormDialog` visual convention) and wires the control's
//! LABEL-ASSOCIATION edge ([`openapp_widget::Widget::accessibility_labelled_by`])
//! so the publish path emits an AccessKit `labelled_by` NODE RELATION — the
//! web's `<label for=…>`, resolved by the consumer, never a copied string.
//!
//! This is the load-bearing ergonomic move of the campaign: **the
//! visually-obvious way to build a form row IS the accessible way.** A dev
//! who writes `labeled("Email", text_field(..))` has named the field for
//! VoiceOver without knowing accessibility exists; a reactive label rename
//! or locale flip renames the control with zero sync code (the relation
//! points at the label NODE, so the consumer re-resolves).
//!
//! # Construction contract
//!
//! Like every adopting container, `labeled(..)` is SESSION-ONLY — build it
//! inside the app's build closure (`WidgetApp::new(|| ...)`) or another
//! build the runtime drives. The child adoption itself enforces this
//! (it panics otherwise), so by the time the edge is wired the ambient build
//! arena is always present.

use openapp_widget::{MaybeSignal, Widget};

use crate::column::{column, Column};
use crate::text::text;

// Card `padding-defaults`: the vertical gap between the label and the control
// (retired `LABELED_GAP`, 4 — the `FormDialog` label-above-input rhythm) is the
// spacing token `SpacingStep::Sm`, which follows the covering cascade's ramp.

/// Build a labeled form row: a [`Text`](crate::Text) label rendered above `child`, with
/// the child's `labelled_by` accessibility edge wired to the label.
///
/// See the module docs for the contract; returns a plain [`Column`] so the
/// row composes like any other container (`.gap`/`.child` chains on the
/// caller side keep working).
pub fn labeled<W: Widget + 'static>(label: impl Into<MaybeSignal<String>>, child: W) -> Column {
    // Pass the label STRAIGHT THROUGH to `text(..)` (which already accepts an
    // `impl Into<MaybeSignal<String>>`) so a bound `Signal<String>` / locale
    // flip renames the label reactively — making the module doc's
    // "reactive label rename … renames the control with zero sync code"
    // promise true. Static `&str`/`String` callers stay source-compatible via
    // `From<&str>` / the blanket `From<T> for MaybeSignal<T>`.
    // sizing-ssot-33 (S3): bare `column()` — post-`-31` its children default to
    // cross-`Stretch`, so `child` (the control) reads full-width (the intended
    // label-over-full-width-field form rhythm) and the `text(label)` leaf stays
    // left-anchored (glyphs at the leading edge, no smear). Framedump-verified
    // unregressed: 01_labeled.png (session scratchpad/ssot33) — left riding the
    // flip, no explicit `.align(Start)` opt-out needed.
    let col = column()
        .gap(openapp_style::SpacingStep::Sm)
        .child(text(label))
        .child(child);
    let mut col = col;
    associate_form_row(
        &mut col,
        FormAssociation {
            label: 0,
            control: 1,
            help: None,
            error: None,
            validation: None,
        },
    );
    col
}

/// One association for aligned forms, stacked labels and dialog fields. Keep
/// the relation on the declared control so transparent composite wrappers pass
/// it to their published input; the focus destination is the real tab stop.
pub(crate) fn associate_control(
    arena: &mut openapp_widget::WidgetArena,
    label: Option<openapp_geo::WidgetId>,
    help: Option<openapp_geo::WidgetId>,
    control: openapp_geo::WidgetId,
) -> openapp_geo::WidgetId {
    if let Some(label) = label {
        arena.set_accessibility_labelled_by(control, label);
    }
    let focus = openapp_widget::FocusManager::focus_stops_in(arena, control)
        .first()
        .copied()
        .unwrap_or(control);
    if let Some(help) = help {
        arena.set_accessibility_described_by(control, help);
        if focus != control {
            arena.set_accessibility_described_by(focus, help);
        }
    }
    focus
}

/// Associate validation with both the composite and its actual focus stop.
pub(crate) fn associate_error(
    arena: &mut openapp_widget::WidgetArena,
    control: openapp_geo::WidgetId,
    error: openapp_geo::WidgetId,
) {
    arena.set_accessibility_error_message(control, error);
    if let Some(focus) = openapp_widget::FocusManager::focus_stops_in(arena, control)
        .first()
        .copied()
    {
        arena.set_accessibility_error_message(focus, error);
    }
}

/// Child-position metadata survives pending construction; identity relationships
/// are still installed by the one existing association implementation.
pub(crate) struct FormAssociation {
    pub label: usize,
    pub control: usize,
    pub help: Option<usize>,
    pub error: Option<usize>,
    pub validation: Option<crate::FieldValidation>,
}
pub(crate) fn associate_form_row(column: &mut Column, spec: FormAssociation) {
    column.pending_form = Some(spec);
    if let Some(arena) = openapp_widget::build_arena::current_build_arena() {
        if let Ok(mut arena) = arena.try_borrow_mut() {
            column.resolve_form_association(&mut arena);
        }
    }
}

/// One association implementation for generated and explicitly composed fields.
pub(crate) fn associate_validation(
    arena: &mut openapp_widget::WidgetArena,
    control: openapp_geo::WidgetId,
    focus: Option<openapp_geo::WidgetId>,
    invalid: openapp_signals::ReadSignal<bool>,
) {
    arena.set_accessibility_validation(control, invalid.clone());
    if let Some(focus) = focus {
        arena.set_accessibility_validation(focus, invalid);
    }
}
