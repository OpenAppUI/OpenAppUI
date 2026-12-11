//! [`FormDialog<F: FormFields>`] — a modal dialog over a typed set of form
//! fields.
//!
//! `FormDialog` is a specialization of [`crate::ModalDialog`] for
//! caller-defined form-input structs that implement the [`FormFields`]
//! trait. The form data is compile-time-typed via the
//! `<F: FormFields>` generic parameter — the [`FormDialog::applied`]
//! one-shot carries the caller's own typed payload
//! ([`FormFields::Values`], snapshotted by [`FormFields::values`]), NOT a
//! runtime-keyed `HashMap<String, FormValue>`.
//!
//! # No callback builders
//!
//! A successful Apply and a cancel-class close are ONE-SHOT occurrences
//! whose information the `visible` state does not carry (`visible := false`
//! happens on BOTH; with [`FormDialog::reset_on_apply`] on, the applied
//! values exist only at the moment of Apply), so they are exposed as
//! [`openapp_signals::Event`] accessors — [`FormDialog::applied`]
//! (`Event<F::Values>`) and [`FormDialog::cancelled`] (`Event<()>`) — the
//! consumer hears with [`listen`](openapp_signals::Event::listen) (delivered
//! at the flush, for as long as the scope that listened lives). They are the
//! dialog's only outcome channel.
//!
//! # Public surface
//!
//! - [`FormFields`] — user-implemented trait describing a form's
//!   fields + validation. Required bound: `'static` only (its `Signal` fields
//!   are `!Send + !Sync`).
//! - [`FormField`] — one field's metadata + reactive value kind.
//! - [`FormFieldKind`] — `Text`, `Password`, `Toggle`, `Number`, `Select`,
//!   plus the layout kinds `Note`, `Section` and `Row`.
//! - [`FormError`] — validation failure surface returned by
//!   `FormFields::validate`.
//! - [`FormDialog<F>`] — the generic widget. Mounts a `ModalDialog`-
//!   equivalent + auto-appends Apply / Cancel buttons that route
//!   through the typed `applied` / `cancelled` events.
//!
//! # Production caller
//!
//! The todo example's "Add Item" surface instantiates
//! `FormDialog<TodoItemFields>` (`examples/todo/src/lib.rs`),
//! where `TodoItemFields` is the caller's struct holding
//! `title: Signal<String>`, `important: Signal<bool>`. The
//! the todo example's end-to-end test exercises the production path, where
//! the dialog renders real `TextField` / `Button` children.
//!
//! # Type-erasure trap
//!
//! `FormDialog<F>` is GENERIC over the form struct. It does
//! NOT type-erase via `Box<dyn FormFields>` — doing so would break
//! the `applied() -> Event<F::Values>` typing contract (the caller
//! would have to downcast the payload, defeating the
//! compile-time-typed promise). Type-erasure for arena storage
//! happens at the `Box<dyn Widget>` level, NOT at the `FormFields`
//! level.
//!
//! # Snapshot-at-construction
//!
//! `FormDialog::new(visible, fields)` calls `fields.fields()` EXACTLY
//! ONCE per dialog lifetime. The returned `Vec<FormField>` is stored
//! on the struct and consulted whenever the dialog body needs to
//! enumerate fields (only at construction, when child widgets are eagerly
//! built). The trait's `fn fields(&self) ->
//! Vec<FormField>` signature does not encode this; the framework's contract
//! is that the snapshot taken at construction time is canonical for
//! the dialog's entire lifetime: the fields are fixed at construction, and the
//! contract is mechanically visible (no code site re-reads `fields()` after
//! construction).
//!
//! # Validation-error display
//!
//! The auto-appended Apply button calls `fields.validate()`. On
//! `Ok(())` it fires `applied()` with `fields.values()` then writes
//! `visible.set(false)`. On `Err(FormError)` the dialog STAYS OPEN
//! (does NOT auto-dismiss) and stores the error in the internal
//! `Signal<Option<FormError>>` ([`FormDialog::last_error_signal`]). The
//! dialog renders the error as plain `Text` below the offending field — the
//! field is named by its POSITION in `fields()` (`FormError::field` /
//! `FormError::row_field`: display text is never the identity, a
//! live language change would orphan the error) — or, for
//! `FormError::form`, just above the Apply/Cancel button pair. The error
//! text uses the inherited ink, not a dedicated error color.
mod field_mount;
use field_mount::FieldMount;
use openapp_signals::SignalBinding;

use openapp_widget::ChildSlot;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::bundled_i18n::tr;
#[cfg(test)]
use openapp_geo::{Point, Rect};
use openapp_geo::{Size, WidgetId};
use openapp_signals::{derived, Event, EventSubscription, ReadSignal, Signal};

use openapp_style::Styleable as _;
use openapp_text::EditHistory;
use openapp_widget::{Accessible as _, InkSurfaceStyle, Styled};
use openapp_widget::{
    ClickEvent, MaybeSignal, PaintCtx, Renderable, SelfAlign, Sizable, Widget, WidgetArena,
}; // CARD A7 — Text/field style-PROPERTY builders come from this trait

use crate::button::{button, Button, ButtonVariant};
use crate::checkbox::Checkbox;
use crate::column::{column, Column};
use crate::combobox::Combobox;
use crate::dialog::ModalDialog;
use crate::number::{NumberBinding, NumberField};
use crate::row::row;
use crate::spacer::spacer;
use crate::text::text;
use crate::text_field::TextFieldHandle;

// ─────────────────────────────────────────────────────────────────────────
// Phase 3.5 P3.5.5 — action-row horizontal layout constants (D4×L5 sub-axis)
// ─────────────────────────────────────────────────────────────────────────

// Card `padding-defaults`: the gap between the Apply / Cancel action buttons
// (retired `ACTION_ROW_GAP`, 8 — consumed by the action row's `Row::gap`) is the
// spacing token `SpacingStep::Md`, which follows the covering cascade's ramp.

// Card `padding-defaults`: the inset between the painted card and the form
// wrapper on all four sides (retired `WRAPPER_INSET`, 8 — the dialog backdrop
// draws the outer chrome; the wrapper paints inside) is
// `defaults::form_dialog_inset`, stamped from the covering cascade into
// `FormDialog::wrapper_inset`. Consumed by BOTH the wrapper placement
// ([`FormDialog::inner_rect_of`]) and the G23 fit-height derivation (wrapper
// natural height + `2 × inset` + title band), so the grown card and the placed
// wrapper stay one geometry.

/// **Font size (logical px) for a field's subordinate help text.**
/// Smaller than the 14 px body ([`openapp_style::Theme::font_size_body`]) per
/// the macOS HIG caption / secondary-label tier, so a help line reads as
/// subordinate to its field input. This is the stock Caption size; live help
/// text resolves the current theme role or [`FormDialog::help_style`]'s size.
/// Its color is the theme's subdued `on_background_muted` role.
#[allow(dead_code)] // Retained stock-default constant; live consumers use Caption.
pub const HELP_TEXT_FONT_SIZE: f32 = 11.0;

// **G101** + card `padding-defaults`: the vertical gap inside a
// [`FormFieldKind::Row`] cell (retired `FIELD_CELL_GAP`, 8 — a row cell is a
// bare `column()` stacking its own `[label, input, (help?), error]`, matching
// the field-stack wrapper's own gap so a cell keeps a top-level field's
// label→input→error rhythm) is `SpacingStep::Md`, and the horizontal gap
// between a row's cells (retired `ROW_FIELD_GAP`, 16) is `SpacingStep::Xl`.

// ─────────────────────────────────────────────────────────────────────────
// FormFields trait + supporting types
// ─────────────────────────────────────────────────────────────────────────

/// Caller-implemented trait describing a form's fields + validation.
///
/// `FormFields` is a
/// trait, NOT a runtime schema. Form data is compile-time-typed via
/// `<F: FormFields>`; `FormDialog::applied() -> Event<F::Values>` hands
/// the caller its own typed payload ([`Self::values`]), not a
/// runtime-keyed map.
///
/// # The typed Apply payload — [`Self::Values`] / [`Self::values`]
///
/// The `applied()` event is delivered at the flush, and a dialog built with
/// [`FormDialog::reset_on_apply`] resets every field right after Apply — so
/// the payload is not "read the Signals later": it is a by-value snapshot
/// the dialog takes SYNCHRONOUSLY, before any reset, via [`Self::values`]. `Values: Send`
/// is the `Event<T>` cycle-proof payload rule (a `Signal` is `!Send`, so
/// the snapshot is plain data — `String` / `f64` / `bool` / the caller's
/// own draft struct). A form nobody applies (or whose apply nobody
/// observes) uses `type Values = ();`.
///
/// # Required bounds
///
/// `'static` — the trait body stores the implementor inside
/// `FormDialog<F>` which lives for the dialog's lifetime; the
/// `'static` bound makes the storage well-formed.
///
/// **Not `Send + Sync`.** The trait's intended use case is a struct holding
/// `Signal<T>` fields (`FormFieldKind::Text { value: SignalBinding<String> }`), and
/// `Signal<T>` is `!Send + !Sync` (a `*const T` PhantomData), so a
/// `Send + Sync` bound would make the trait unimplementable for it.
///
/// **One snapshot.** The framework calls
/// `fields()` EXACTLY ONCE per `FormDialog` lifetime (inside
/// `FormDialog::new`). User implementations MAY synthesize new
/// `Signal<T>` handles per call — this is the user's choice — but
/// the framework retains only the first snapshot and never re-reads.
/// The
/// behavioural contract is documented here so user implementations
/// know what guarantee they are providing the framework.
///
/// # Methods
///
/// - [`Self::fields`] — return the form's field metadata. Called
///   ONCE at construction time.
/// - [`Self::validate`] — validate the form's current values
///   (typically by reading each field's `Signal<T>` value via
///   `.peek()`). Called on Apply-button click; on `Err(FormError)`
///   the dialog stays open.
/// - [`Self::values`] — snapshot the typed Apply payload
///   ([`Self::Values`]); called synchronously on a successful Apply,
///   before any opt-in reset.
///
/// User-implementable: required `Values`, `fields`, `values`, `validate`; every other item has a default.
pub trait FormFields: 'static {
    /// The typed Apply payload (see the trait docs). `()` when the caller
    /// observes no apply, else plain by-value data (`Send + 'static`).
    type Values: Send + 'static;

    /// Return the form's field metadata. The framework iterates
    /// this list ONCE inside [`FormDialog::new`]
    /// to build the in-dialog field widgets (`TextField`
    /// for `FormFieldKind::Text`; the real [`crate::Checkbox`] widget
    /// for `FormFieldKind::Toggle`). Each `FormField` references its
    /// underlying `Signal<T>` via [`FormFieldKind`].
    fn fields(&self) -> Vec<FormField>;

    /// Snapshot the current field values into [`Self::Values`]. Called by the
    /// dialog SYNCHRONOUSLY on a successful Apply — after `validate()`
    /// returned `Ok(())`, BEFORE any opt-in reset — and fired through
    /// [`FormDialog::applied`]. Read the field Signals with `peek()` here.
    fn values(&self) -> Self::Values;

    /// Validate the form's current values. Implementations
    /// typically read each field's `Signal<T>` via `.peek()` and
    /// check business rules (required fields non-empty, numeric
    /// fields in range, etc.). On failure, return
    /// `Err(FormError::field(index, message))` (or `row_field` / `form`) —
    /// the dialog renders the message below the offending field and stays
    /// open.
    fn validate(&self) -> Result<(), FormError>;
}

/// One field in a [`FormFields`] form.
///
/// Each entry describes a renderable field — its display label, its
/// reactive value kind, whether validation treats it as required, and an
/// optional subordinate help/description line.
///
/// `#[non_exhaustive]`: build one with its constructors and builders
/// ([`Self::help_text`], …), not a struct literal.
#[non_exhaustive]
pub struct FormField {
    /// Display label rendered above the field input. Reactive: its
    /// `Text` reads it, so a live language change re-labels the field. NOT
    /// the field's identity — a [`FormError`] names a field by position.
    pub label: MaybeSignal<String>,
    /// Reactive value kind.
    pub kind: FormFieldKind,
    /// `true` if the form's validation requires this field to be
    /// non-default (non-empty for `Text`; user-toggled for
    /// `Toggle`). The framework does NOT enforce required-ness
    /// automatically — the user's
    /// [`FormFields::validate`] body reads this bit and emits
    /// `FormError` accordingly. The bit is user-facing so custom validators
    /// decide whether the values satisfy the app's rules. The
    /// framework additionally paints its marker and declares the input required
    /// to AX, without performing required-value validation.
    pub required: bool,
    // The marker is a real styled ink-surface part, defaulting to the label face.
    required_marker_style: InkSurfaceStyle,
    required_marker_text: MaybeSignal<String>,
    /// **Optional subordinate help / description text.**
    /// `None` (the default) renders EXACTLY as before — no extra child,
    /// no reserved empty row. `Some(text)` renders a small
    /// secondary-colored [`crate::Text`] directly UNDER the field input
    /// (above any validation error) and publishes the same text as the
    /// input's AccessKit `described_by` hint (announced after the field's
    /// name). Set via the [`Self::help_text`] builder — e.g. a "Saved on
    /// this Mac in `<path>`" explanation under an API-key field.
    pub help_text: Option<openapp_widget::MaybeSignal<String>>,
}

impl FormField {
    /// Style the required marker's box and label ink. The stock marker inherits
    /// the label face and theme ink; it appears only on a required input field.
    pub fn required_marker_style(mut self, style: InkSurfaceStyle) -> Self {
        self.required_marker_style = style;
        self
    }

    /// Construct a `FormField`. `#[non_exhaustive]` requires the
    /// constructor path for out-of-crate callers. `help_text` defaults
    /// to `None`; attach it with [`Self::help_text`].
    pub fn new(label: impl Into<MaybeSignal<String>>, kind: FormFieldKind, required: bool) -> Self {
        Self {
            label: label.into(),
            kind,
            required,
            help_text: None,
            required_marker_style: InkSurfaceStyle::default(),
            required_marker_text: required_marker_text(),
        }
    }

    /// **Attach subordinate help / description text.** Rendered
    /// as a small [`crate::Text`] in the theme's subdued ink
    /// (`Theme::on_background_muted`) at
    /// `HELP_TEXT_FONT_SIZE`, placed directly BELOW the field input and
    /// ABOVE the per-field validation error (both coexist: the help line is
    /// persistent, the error appears under it on a failed
    /// [`FormFields::validate`]). Also published as the input widget's
    /// AccessKit `described_by` relation so an AT announces it after the
    /// field's name. Non-breaking builder over the `#[non_exhaustive]`
    /// struct; a field with no `help_text` appends no extra child.
    pub fn help_text(mut self, help: impl Into<openapp_widget::MaybeSignal<String>>) -> Self {
        self.help_text = Some(help.into());
        self
    }

    /// **a heading / unattached-hint row.** Construct a
    /// [`FormFieldKind::Section`] field carrying `heading`. Rendered as a
    /// standalone bold [`crate::Text`] in the field stack (no input, no
    /// reset handle, no a11y edge) — the escape hatch for a section title or
    /// a hint line that is not attached to any single field, so a structured
    /// form need not leave the tier. `required` is `false` and `help_text`
    /// is `None` (both meaningless for a heading).
    pub fn section(heading: impl Into<openapp_widget::MaybeSignal<String>>) -> Self {
        Self {
            label: String::new().into(),
            kind: FormFieldKind::Section(heading.into()),
            required: false,
            help_text: None,
            required_marker_style: InkSurfaceStyle::default(),
            required_marker_text: required_marker_text(),
        }
    }

    /// **a read-only notice row.** Construct a [`FormFieldKind::Note`]
    /// carrying `text`. Rendered as a standalone secondary-prose
    /// [`crate::Text`] spanning the field column (no input, no reset handle, no
    /// a11y edge, not in the tab order) — the "display this, do not collect it"
    /// escape hatch so a licence notice or a status line can live ON the form
    /// tier instead of masquerading as a `Select` that commits nothing. The
    /// `text` is a [`MaybeSignal<String>`] so the notice re-renders live when a
    /// bound signal flips; the `Text` leaf publishes its own
    /// [`openapp_a11y::AxRole::Paragraph`] node with the notice as its value.
    /// `required` is `false` and `help_text` is `None` (both meaningless for a
    /// notice).
    pub fn note(text: impl Into<MaybeSignal<String>>) -> Self {
        Self {
            label: String::new().into(),
            kind: FormFieldKind::Note { text: text.into() },
            required: false,
            help_text: None,
            required_marker_style: InkSurfaceStyle::default(),
            required_marker_text: required_marker_text(),
        }
    }

    /// **a horizontal group of fields sharing one line.** Construct a
    /// [`FormFieldKind::Row`] grouping `fields` into cells that lay out side
    /// by side, each cell keeping its own label / help / error / a11y wiring
    /// (see [`FormFieldKind::Row`]). Two rows of two `Number` fields draw a
    /// 2×2 margins grid without leaving the tier.
    ///
    /// A **one-field** row is NORMALIZED to the plain field it wraps: this
    /// returns that field directly (no `Row`, no cell nesting), so a row of
    /// one field is byte-identical to that field — the invariant the dialog
    /// family witness pins. An **empty** row yields a `Row(vec![])`, which
    /// renders an empty line (harmless).
    pub fn row(fields: Vec<FormField>) -> Self {
        let fields = match <[FormField; 1]>::try_from(fields) {
            // A single-field row IS that field — unwrap so it renders and
            // wires identically to a plain top-level field.
            Ok([field]) => return field,
            Err(fields) => fields,
        };
        Self {
            label: String::new().into(),
            kind: FormFieldKind::Row(fields),
            required: false,
            help_text: None,
            required_marker_style: InkSurfaceStyle::default(),
            required_marker_text: required_marker_text(),
        }
    }
}

/// **the row-cell eligibility predicate, single-sourced.** `true`
/// for the simple field kinds a [`FormFieldKind::Row`] cell can render
/// (`Text` / `Password` / `Toggle` / `Number` / `Select`); `false` for a
/// nested `Row` / `Section`. The build loop filters row children once and
/// emits the matching AX mount descriptors, so the widgets it
/// build and the mount descriptors they emit cannot drift out of lockstep.
pub(crate) fn kind_is_row_eligible(kind: &FormFieldKind) -> bool {
    matches!(
        kind,
        FormFieldKind::Text { .. }
            | FormFieldKind::Password { .. }
            | FormFieldKind::Toggle { .. }
            | FormFieldKind::Number { .. }
            | FormFieldKind::Select { .. }
    )
}

/// Reactive value kind for a [`FormField`].
///
/// Value kinds: `Text` (single-line string), `Password`, `Toggle`
/// (boolean), `Number` and `Select`; layout kinds: `Note`, `Section` and
/// `Row`. `#[non_exhaustive]`: a `match` in downstream code needs a
/// `_ => ...` arm.
///
/// # Why `Signal<T>` not `T` directly
///
/// The dialog renders each field as a reactive widget bound to
/// the underlying signal — typing in a Text field writes to the
/// `Signal<String>`; toggling a checkbox writes to the
/// `Signal<bool>`. The `FormFields::validate` body reads these
/// same signals via `.peek()` to compute the validation result.
#[non_exhaustive]
pub enum FormFieldKind {
    /// Single-line text input. `value` is the underlying
    /// `Signal<String>`; `placeholder` is an optional hint
    /// displayed when the value is empty.
    #[non_exhaustive]
    Text {
        /// The underlying string signal.
        value: SignalBinding<String>,
        /// Optional placeholder rendered when `value.peek()` is empty.
        placeholder: Option<MaybeSignal<String>>,
    },
    /// Masked single-line text input — a password / secret field.
    /// Carries the SAME `value: SignalBinding<String>` + `placeholder:
    /// Option<String>` contract as [`FormFieldKind::Text`] and is rendered
    /// as the real shipped [`crate::TextField`] configured
    /// `.password(true)` (`crate::TextField::password`): the visible glyph
    /// stream (and the AccessKit value) redacts to `•` (U+2022) bullets —
    /// one per grapheme cluster — while the MODEL text is never mutated.
    ///
    /// Every non-visual Text-field wire is shared verbatim: the field↔signal
    /// two-way binding (typing round-trips into `value`), the per-field
    /// [`EditHistory<openapp_text::GapBuffer>`] undo history, the opt-in
    /// reset-on-Apply clear, and `FormFields::validate`'s
    /// `.peek()` reads all treat a `Password` field EXACTLY as a `Text`
    /// field — only the DISPLAY (and the AX value) is masked. `placeholder`
    /// still shows (un-masked, as a hint) when `value.peek()` is empty.
    ///
    /// For secrets such as an API key, entered inside the dialog.
    #[non_exhaustive]
    Password {
        /// The underlying secret string signal (masked in the display + AX
        /// value; never redacted in the model, so `validate` reads it whole).
        value: SignalBinding<String>,
        /// Optional placeholder rendered (un-masked, as a hint) when
        /// `value.peek()` is empty.
        placeholder: Option<MaybeSignal<String>>,
    },
    /// Boolean toggle (checkbox / switch). `value` is the
    /// underlying `Signal<bool>`.
    ///
    /// `FormDialog` renders
    /// `FormFieldKind::Toggle` as the real shipped [`crate::Checkbox`]
    /// widget bound to `value` in controlled mode —
    /// `Checkbox::new(label).value(value)`. The checkbox is a
    /// self-managing signal-backed leaf: it reads `value` via `.get()`
    /// in its own paint path and writes the toggled value back through
    /// it in `Checkbox::activate`, so `FormFields::validate`'s `.peek()`
    /// reads see live state. (Pre-6.2 this rendered a
    /// `Button`-with-derived-label `"[x] Label"` / `"[ ] Label"`
    /// string-art bridge, authored before `Checkbox` shipped; that
    /// bridge is now retired.) The `value`-signal contract is
    /// unchanged (non-breaking).
    #[non_exhaustive]
    Toggle {
        /// The underlying bool signal.
        value: SignalBinding<bool>,
    },
    /// Numeric input bound to a `Signal<Option<f64>>`, rendered as a
    /// [`crate::NumberField`] monomorphized on `f64` (`f64` implements
    /// the `crate::Number` trait).
    ///
    /// `min` / `max` / `step` are NORMALIZED before forwarding, so an
    /// absent bounds retain the constructor's open range and omitted step
    /// uses a unit step (see `number_field_for_kind`): a missing lower
    /// bound opens to `f64::MIN`, a missing upper bound to `f64::MAX`, an
    /// inverted caller pair is swapped, and a missing `step` defaults to a
    /// sane `1.0` unit. So a bare [`FormFieldKind::number`]`(value)` is a
    /// fully-editable open-range field whose steppers move by 1.0, while
    /// [`FormFieldKind::with_min`] / [`FormFieldKind::with_max`] /
    /// [`FormFieldKind::with_step`] still express a bounded/stepped field —
    /// mirroring `Text`'s optional placeholder.
    #[non_exhaustive]
    Number {
        /// The bound number: a plain `Signal<f64>` (always a number) or a
        /// `Signal<Option<f64>>` (`None` is an empty numeric field).
        value: NumberBinding<f64>,
        /// Optional inclusive lower clamp bound. `None` opens the lower
        /// bound to `f64::MIN`.
        min: Option<f64>,
        /// Optional inclusive upper clamp bound. `None` opens the upper
        /// bound to `f64::MAX`.
        max: Option<f64>,
        /// Optional step increment. `None` defaults to a `1.0` unit step.
        step: Option<f64>,
    },
    /// Closed-list selection bound to a `Signal<String>` (the current
    /// selection) plus a `Signal<Vec<String>>` (the option set),
    /// rendered as a [`crate::Combobox`] monomorphized on `String`.
    ///
    /// `Combobox::new(selected).options(options)` shares the `selected` signal
    /// as both source AND sink (it is the combobox's internal `text`
    /// signal), so picking an option writes the bound `selected` signal
    /// through the combobox's OWN `self.text.set(..)` — the binding
    /// already round-trips without any extra write-back leg
    /// (`select_redundant_writeback-5`).
    #[non_exhaustive]
    Select {
        /// The underlying selection signal (the current choice).
        selected: SignalBinding<String>,
        /// The selectable option set.
        options: openapp_signals::ReadSignal<Vec<String>>,
    },
    /// **a read-only notice row.** Renders a standalone secondary-prose
    /// [`crate::Text`] (the theme's subdued `on_background_muted` ink)
    /// spanning the whole field column — no input, no reset handle, no
    /// label→input a11y edge, and NOT in the tab order (a `Text` leaf is not
    /// focusable). It says "display this, do not collect it": the tier's
    /// vocabulary (`Text` / `Password` / `Toggle` / `Number` / `Select`) all
    /// COLLECT a value, and [`FormField::help_text`] can only ride UNDER a
    /// control — neither can BE a standalone notice.
    ///
    /// The `text` is a [`MaybeSignal<String>`], so the notice re-renders live
    /// when a bound signal flips (a licence string that recomputes, a status
    /// line). The `Text` leaf publishes its own AccessKit node — role
    /// [`openapp_a11y::AxRole::Paragraph`] with the notice as its `value` (a
    /// paragraph, not a control) — with ZERO caller a11y calls, exactly like a
    /// plain `Text` (`text.rs` name-from-content default). Validation and the
    /// Apply-time reset loop skip it entirely (no reset handle is captured for
    /// it).
    ///
    /// Construct via [`FormField::note`]. The enclosing [`FormField`]'s `label`
    /// / `required` / `help_text` are ignored for a `Note` (the carried `text`
    /// IS the row).
    ///
    /// For example a **Fonts & licences** row — a read-only list of
    /// "face — what it stands in for — licence" that a font licence requires
    /// to accompany redistributed typefaces — renders as the prose it is,
    /// rather than as a dropdown that commits nothing.
    #[non_exhaustive]
    Note {
        /// The reactive notice text. Read live on paint + AX publish, so a
        /// bound signal's change re-renders the prose.
        text: MaybeSignal<String>,
    },
    /// **a heading / unattached-hint row.** Renders a standalone
    /// bold [`crate::Text`] as its own row in the field stack — no input,
    /// no reset handle, no label→input a11y edge. Lets a form group its
    /// fields under a heading (or drop a hint line that is NOT attached to
    /// one field) WITHOUT leaving the tier for a hand-built `ModalDialog`.
    /// Construct via [`FormField::section`]. The carried `String` is the
    /// heading text; the enclosing [`FormField`]'s `label` / `required` /
    /// `help_text` are ignored for a `Section`. Reactive: the
    /// heading's `Text` reads it.
    Section(openapp_widget::MaybeSignal<String>),
    /// **a horizontal group of fields sharing one line.** Each child
    /// [`FormField`] is rendered as its OWN `[label, input, (help?), error]`
    /// cell (a bare `column()` on the same vertical rhythm as a top-level
    /// field), and the cells sit side by side in a shared `row()` — so a
    /// caller can draw a 2×N grid (e.g. four page-margin fields as two rows
    /// of two) while KEEPING every guarantee the tier exists for:
    /// each cell's input still gets its label→input `labelled_by` edge, its
    /// `described_by` help hint, and its own error line under it.
    ///
    /// Construct via [`FormField::row`], which NORMALIZES a one-field row to
    /// the plain field it wraps (so a row of one field is byte-identical to
    /// that field — no cell nesting). Children must be simple field kinds
    /// (`Text` / `Password` / `Toggle` / `Number` / `Select`); a nested
    /// `Row` / `Section` child is unsupported and is skipped by both the
    /// build loop and the a11y-edge walk (they share the
    /// `kind_is_row_eligible` predicate, so they cannot desync).
    Row(Vec<FormField>),
}

/// Constructors and chainable setters. The collecting kinds (`Text`,
/// `Password`, `Toggle`, `Number`, `Select`) are each `#[non_exhaustive]`, so
/// an app builds them here and a new field is not a break; the fields stay
/// public for reading. A setter applies to the kind whose field it names; on
/// any other kind it is a bug, caught by a debug assertion.
impl FormFieldKind {
    /// A single-line [`FormFieldKind::Text`] input bound to `value`, with no
    /// placeholder (chain [`Self::with_placeholder`]).
    pub fn text(value: impl Into<SignalBinding<String>>) -> Self {
        let value: SignalBinding<String> = value.into();
        Self::Text {
            value,
            placeholder: None,
        }
    }

    /// A masked [`FormFieldKind::Password`] input bound to `value`, with no
    /// placeholder (chain [`Self::with_placeholder`]).
    pub fn password(value: impl Into<SignalBinding<String>>) -> Self {
        let value: SignalBinding<String> = value.into();
        Self::Password {
            value,
            placeholder: None,
        }
    }

    /// A [`FormFieldKind::Toggle`] checkbox bound to `value`.
    pub fn toggle(value: impl Into<SignalBinding<bool>>) -> Self {
        let value: SignalBinding<bool> = value.into();
        Self::Toggle { value }
    }

    /// An open-range [`FormFieldKind::Number`] input bound to `value`,
    /// stepping by 1.0 (chain [`Self::with_min`], [`Self::with_max`] and
    /// [`Self::with_step`]).
    pub fn number(value: impl Into<NumberBinding<f64>>) -> Self {
        Self::Number {
            value: value.into(),
            min: None,
            max: None,
            step: None,
        }
    }

    /// A closed-list [`FormFieldKind::Select`]: the current choice `selected`
    /// among `options`.
    pub fn select(
        selected: impl Into<SignalBinding<String>>,
        options: impl Into<openapp_signals::ReadSignal<Vec<String>>>,
    ) -> Self {
        let options = options.into();
        let selected: SignalBinding<String> = selected.into();
        Self::Select { selected, options }
    }

    /// The hint a [`FormFieldKind::Text`] or [`FormFieldKind::Password`]
    /// field shows while its value is empty.
    #[must_use]
    pub fn with_placeholder(mut self, placeholder: impl Into<MaybeSignal<String>>) -> Self {
        match &mut self {
            Self::Text { placeholder: p, .. } | Self::Password { placeholder: p, .. } => {
                *p = Some(placeholder.into());
            }
            _ => debug_assert!(false, "with_placeholder on a kind without a placeholder"),
        }
        self
    }

    /// The inclusive lower bound of a [`FormFieldKind::Number`] (`None`
    /// opens it).
    #[must_use]
    pub fn with_min(mut self, min: impl Into<Option<f64>>) -> Self {
        match &mut self {
            Self::Number { min: m, .. } => *m = min.into(),
            _ => debug_assert!(false, "with_min on a kind other than Number"),
        }
        self
    }

    /// The inclusive upper bound of a [`FormFieldKind::Number`] (`None`
    /// opens it).
    #[must_use]
    pub fn with_max(mut self, max: impl Into<Option<f64>>) -> Self {
        match &mut self {
            Self::Number { max: m, .. } => *m = max.into(),
            _ => debug_assert!(false, "with_max on a kind other than Number"),
        }
        self
    }

    /// The stepper increment of a [`FormFieldKind::Number`] (`None` is a
    /// 1.0 unit step).
    #[must_use]
    pub fn with_step(mut self, step: impl Into<Option<f64>>) -> Self {
        match &mut self {
            Self::Number { step: st, .. } => *st = step.into(),
            _ => debug_assert!(false, "with_step on a kind other than Number"),
        }
        self
    }
}

/// Validation failure returned by [`FormFields::validate`].
///
/// The dialog renders `message` as plain text below the field it targets —
/// named by its POSITION in [`FormFields::fields`] ([`Self::field`]; a
/// [`FormFieldKind::Row`]'s cell by [`Self::row_field`]) — or, for
/// [`Self::form`], above the Apply / Cancel pair. The message is the
/// validator's words at validation time: [`FormDialog::last_error_signal`] is a
/// `Signal`, whose value must be `Send`, so it holds a `String`, not a
/// reactive handle — the next Apply re-validates in the current language.
///
/// `#[non_exhaustive]`: construct it with its constructors, not a struct
/// literal.
#[non_exhaustive]
#[derive(Clone)]
pub struct FormError {
    /// Which field the error belongs to.
    pub target: FormErrorTarget,
    /// Human-readable error message (the validator's words).
    pub message: String,
}

/// What a [`FormError`] is about: the whole form, a top-level field, or one
/// cell of a [`FormFieldKind::Row`] — positions in [`FormFields::fields`].
///
/// A `Field` must name an input field (not a `Section`, a `Note` or a `Row`)
/// and a `RowField` an input cell of a `Row`. Both hosts of a form check it
/// when `validate` returns the error, and panic on a target that names
/// anything else: [`FormDialog`]'s Apply and
/// [`FormDraft::snapshot`](crate::FormDraft::snapshot).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormErrorTarget {
    /// The form as a whole (shown above the Apply / Cancel pair).
    Form,
    /// The top-level field at this position in `fields()`.
    Field(usize),
    /// The cell `.1` of the `Row` at position `.0` in `fields()`.
    RowField(usize, usize),
}

impl FormError {
    /// An error about the top-level field at `index` in [`FormFields::fields`]
    /// (a simple field — not a `Section`, `Note` or `Row`; a row's cell is
    /// [`Self::row_field`]). The message is the validator's words at
    /// validation time; the next Apply re-validates in the current language.
    pub fn field(index: usize, message: impl Into<String>) -> Self {
        Self {
            target: FormErrorTarget::Field(index),
            message: message.into(),
        }
    }

    /// An error about cell `cell` of the `Row` at `row` in [`FormFields::fields`].
    pub fn row_field(row: usize, cell: usize, message: impl Into<String>) -> Self {
        Self {
            target: FormErrorTarget::RowField(row, cell),
            message: message.into(),
        }
    }

    /// An error about the form as a whole.
    pub fn form(message: impl Into<String>) -> Self {
        Self {
            target: FormErrorTarget::Form,
            message: message.into(),
        }
    }

    /// [`Self::check_against`] for a host that keeps no field snapshot
    /// ([`FormDraft::snapshot`](crate::FormDraft::snapshot)): `fields` is read
    /// only for an error that names a field.
    ///
    /// # Panics
    ///
    /// When the target names no input field of `fields()`, as
    /// [`Self::check_against`] does.
    pub(crate) fn check_fields(&self, fields: impl FnOnce() -> Vec<FormField>) {
        if self.target != FormErrorTarget::Form {
            let shape: Vec<FieldShape> = fields().iter().map(FieldShape::of).collect();
            self.check_against(&shape);
        }
    }

    /// The error's target checked against the form's field shape: an index
    /// that names no input field is a programming error at the door — never a
    /// silently dropped or form-wide error.
    fn check_against(&self, shape: &[FieldShape]) {
        match self.target {
            FormErrorTarget::Form => {}
            FormErrorTarget::Field(index) => match shape.get(index) {
                Some(FieldShape::Input) => {}
                Some(_) => panic!(
                    "FormError::field({index}) names a Section / Note / Row — a Row's cell is FormError::row_field(row, cell)"
                ),
                None => panic!("FormError::field({index}) names no field: the form has {} field(s)", shape.len()),
            },
            FormErrorTarget::RowField(row, cell) => match shape.get(row) {
                Some(FieldShape::Row(cells)) if cells.get(cell) == Some(&true) => {}
                Some(FieldShape::Row(cells)) => {
                    panic!("FormError::row_field({row}, {cell}) names no input cell: the row has {} cell(s)", cells.len())
                }
                _ => panic!("FormError::row_field({row}, {cell}): field {row} is not a Row (the form has {} field(s))", shape.len()),
            },
        }
    }
}

/// What each position of `fields()` is, for checking a [`FormError`]'s target.
#[derive(Clone, PartialEq, Eq)]
enum FieldShape {
    Input,
    Other,
    /// A row's cells: `true` for an input cell.
    Row(Vec<bool>),
}

impl FieldShape {
    fn of(field: &FormField) -> Self {
        match &field.kind {
            FormFieldKind::Row(cells) => FieldShape::Row(
                cells
                    .iter()
                    .map(|c| kind_is_row_eligible(&c.kind))
                    .collect(),
            ),
            FormFieldKind::Section(_) | FormFieldKind::Note { .. } => FieldShape::Other,
            _ => FieldShape::Input,
        }
    }
}

impl std::fmt::Debug for FormError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FormError")
            .field("target", &self.target)
            .field("message", &self.message)
            .finish()
    }
}

/// The validator's message, as the dialog shows it.
impl std::fmt::Display for FormError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for FormError {}

// ─────────────────────────────────────────────────────────────────────────
// FormDialog<F: FormFields>
// ─────────────────────────────────────────────────────────────────────────

/// Typed-form modal dialog.
///
/// Generic over a user-defined struct `F` that implements
/// [`FormFields`]. On Apply-button click the dialog validates the
/// form via `fields.validate()`; on `Ok(())` it fires
/// `applied()` with `fields.values()` then writes `visible.set(false)`. On
/// `Err(FormError)` the dialog stays open and renders the error
/// message inline.
///
/// # Real child widget reach
///
/// At construction time [`Self::new`] snapshots `fields.fields()`
/// ONCE and eagerly builds real child widgets per field:
///
/// - One small `Text` widget for the field label (rendered above
///   the input) — for every kind EXCEPT `Toggle`, whose `Checkbox`
///   paints its own adjacent label (so a standalone label would
///   render it twice — `toggle_label_dup-4`).
/// - For `FormFieldKind::Text` — a native editor using the shared two-way
///   `SignalBinding<String>` contract. Changed external values update the
///   editor; sibling-field writes preserve its composition and selection.
/// - For `FormFieldKind::Toggle` — the real [`crate::Checkbox`]
///   widget bound to the underlying `Signal<bool>` in controlled
///   mode (`Checkbox::new(label, value)`). The checkbox
///   reads `value` in its own paint path and writes the toggled
///   value back through it in `Checkbox::activate`. The checkbox
///   OWNS the field label (no standalone column label is appended for
///   Toggle fields).
/// - when [`FormField::help_text`] is set, a small
///   secondary-styled `Text` (smaller `HELP_TEXT_FONT_SIZE` + the theme's
///   `on_background_muted` ink) rendered BELOW the input as
///   subordinate help / description text — and published as the input's
///   AccessKit `described_by` hint. A field without `help_text` appends no
///   such child.
/// - A small `Text` widget rendering the field-scoped validation
///   error (driven by a `derived` signal that reads
///   the dialog's last validation error and emits the message when the
///   error's target is this field's position). Stacked BELOW the help
///   text — the persistent help line and the on-failure error coexist.
///
/// After all per-field widgets are appended, a form-wide error
/// `Text` widget is appended (visible for a [`FormError::form`] error).
/// Finally, an "Apply" + "Cancel" `Button` pair is
/// appended at the bottom of the column.
///
/// All children are stacked in a single `Column` wrapper. The
/// wrapper is migrated to the arena via
/// [`Widget::register_children`]; the wrapper's own
/// `register_children` recursively migrates the per-field
/// children. [`Widget::children`] exposes the wrapper id so the
/// runtime's `paint_subtree` walk reaches every descendant.
///
/// # Auto-appended action buttons
///
/// `FormDialog<F>` auto-appends two action buttons:
///
/// - **Apply** — calls `fields.validate()`; on `Ok(())` fires
///   [`Self::applied`] with `fields.values()` then sets `visible.set(false)`.
///   On `Err(FormError)` displays the error inline (stays open).
///   Implemented via the button's `clicked()` subscriber which mirrors
///   the body of [`Self::try_apply`] (closure-capture pattern
///   — the typed form data is
///   stored as `Rc<F>` so the closure can capture a clone).
/// - **Cancel** — fires [`Self::cancelled`] then sets `visible.set(false)`.
///
/// Validation errors render in the inherited ink, not a dedicated error
/// color.
///
/// The `examples/todo` app's "Add Item" dialog is a complete example.
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct FormDialog<F: FormFields> {
    length_context: crate::typography::LengthContext,
    card_style: openapp_widget::SurfaceChrome,
    /// The panel→wrapper inset, stamped from the covering cascade by
    /// `layout_style_resolved`, layout, geometry preparation and paint so the
    /// cascade-less structural placement and hit-test mapping read it too.
    wrapper_inset: Rc<Cell<f32>>,
    /// The title→content gap (`defaults::dialog_title_gap`), stamped with
    /// [`Self::wrapper_inset`].
    title_gap: Cell<f32>,
    /// The fields' preferred width (`defaults::form_field_band_width`
    /// over the cascade's type ramp), stamped with [`Self::wrapper_inset`]; the
    /// fitted content width floors at it.
    field_band: Cell<f32>,
    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,
    sizing: openapp_widget::LayoutStyle,
    /// The typed form data. Stored as `Rc<F>` so the Apply / Cancel
    /// buttons' `clicked()` subscribers (which must be `'static`) can
    /// capture a clone for `try_apply` / `trigger_cancel` dispatch
    /// without borrowing `&self` across the closure. The Apply snapshot
    /// (`fields.values()`) reads through `&*self.fields`; the `Rc`
    /// indirection is one pointer-dereference and is invisible to callers.
    fields: Rc<F>,
    /// The Apply / Cancel buttons' `clicked()` subscriptions,
    /// owned for exactly this dialog's lifetime — the stock pair's, or a
    /// caller's after [`Self::actions`].
    _action_subs: Vec<EventSubscription>,
    /// The runtime's close notice for this dialog
    /// ([`openapp_widget::ModalCloseNotice`] over the `cancelled` event, handed
    /// over in `as_modal_control`): a foreign close fires `cancelled`; the two
    /// own actions mark their close first.
    close_notice: openapp_widget::ModalCloseNotice,
    /// Clears the validation error on every cancel-class close, foreign ones
    /// included, for as long as this dialog lives (a torn-down dialog's error
    /// signal goes with it).
    _clear_error_on_cancel: EventSubscription,
    /// The Apply body (validate → `applied` + opt-in reset + close, or the
    /// validation error), run by the Apply button, the default action and
    /// [`Self::try_apply`].
    apply_action: Rc<dyn Fn()>,
    /// The Cancel body (`cancelled` + close), run by the Cancel
    /// button and [`Self::trigger_cancel`].
    cancel_action: Rc<dyn Fn()>,
    /// The form's fields column, finished into [`Self::wrapper`] (with
    /// the action row) when the dialog registers its children.
    pending_wrapper: Option<Column>,
    /// The current `(apply, cancel)` pair until the action row is
    /// assembled: the ranked stock pair, or a caller's ([`Self::actions`]).
    action_buttons: Option<(Button, Button)>,
    /// The current Apply button's activation: its arena id is the
    /// initial-focus target on open when the form's body has no focus stop.
    apply_focus: crate::button::ButtonActivation,
    /// The Cancel's activation (its id: the action pair is not part of
    /// the body the initial focus scans).
    cancel_focus: crate::button::ButtonActivation,

    /// Snapshot of `fields.fields()` taken ONCE at construction
    /// time. The framework uses this snapshot
    /// to build child widgets eagerly in [`Self::new`]. After
    /// construction, the dialog body NEVER re-reads
    /// `self.fields.fields()` — the snapshot is the source of truth.
    ///
    /// Retained on the struct for diagnostic / observability use
    /// (e.g., debug dumps reading the field labels post-construction).
    /// The structural contract — single read at construction — does
    /// not depend on this storage, but storing the snapshot keeps
    /// the dialog inspectable without re-invoking the trait method.
    #[allow(dead_code)]
    fields_snapshot: Vec<FormField>,
    field_mounts: Vec<FieldMount>,
    /// Reactive title.
    title: MaybeSignal<String>,
    /// Builder-set source handle shared with eagerly constructed help Texts.
    /// Dynamic updates are carried by the source Signal, not by this slot.
    /// The help lines' LABEL part, shared by every help leaf.
    help_style: Rc<RefCell<openapp_widget::LabelStyle>>,
    /// **ONE-SHOT: a successful Apply** — the lazily-minted
    /// [`Self::applied`] event slot, `Rc`-shared with the Apply button's
    /// `'static` `clicked()` subscriber (which fires it with
    /// `fields.values()`).
    applied: Rc<crate::lazy_event::LazyEvent<F::Values>>,
    /// **ONE-SHOT: a cancel-class close** — the [`Self::cancelled`] slot,
    /// `Rc`-shared with the Cancel button's subscriber AND the
    /// [`Widget::as_modal_control`] every-close relay (foreign closes).
    cancelled: Rc<crate::lazy_event::LazyEvent<()>>,
    /// Caller-owned visibility signal — same shape as `ModalDialog`'s.
    visible: openapp_signals::SignalBinding<bool>,
    /// Validation-error state. `Signal<Option<FormError>>` so the
    /// dialog body re-renders when an Apply attempt produces a
    /// failure. `Some(_)` ⇒ render
    /// the error below the field its target names (or form-wide for
    /// `FormErrorTarget::Form`); `None` ⇒ no error showing.
    last_error: Signal<Option<FormError>>,
    /// Child ownership and mounted references in declaration order.
    wrapper: ChildSlot,
    /// The arena `WidgetId` of the realized wrapper — established at
    /// construction under a live build cx or by the
    /// retained `register_children` drain. `None` while the wrapper is
    /// still value-pending. Exposed via [`Widget::children`] so the
    /// runtime's `paint_subtree` walk reaches the wrapper + its
    /// descendants.
    /// Adopted title-header `Text` child (arena node), present when
    /// [`Self::title`] is set to a non-empty value. The paint-walk draws it in a
    /// reserved header band above the wrapper ([`Self::structural_placement`]);
    /// `Some` when adopted cx-live, else held in [`Self::title_header`]. The
    /// `title` `MaybeSignal` is retained for the a11y name. Mirrors
    /// [`ModalDialog`]'s title header (shared [`crate::dialog::replace_title_header`]).
    /// Child ownership and mounted references in declaration order.
    title_header: ChildSlot,
    /// The title header's LABEL part, shared with the header.
    title_style: Rc<RefCell<openapp_widget::LabelStyle>>,
    #[allow(dead_code)]
    /// One [`TextFieldHandle`] per [`FormFieldKind::Text`] OR
    /// [`FormFieldKind::Password`] entry in the snapshot, in field-declaration
    /// order ([`Self::text_field_handles`]). With [`Self::reset_on_apply`] on,
    /// a successful Apply clears each through its model (`clear()` records an
    /// ordinary edit in the field's own undo history).
    text_field_reset_handles: Vec<TextFieldHandle<EditHistory<openapp_text::GapBuffer>>>,
    /// Whether a successful Apply resets every field ([`Self::reset_on_apply`]).
    /// Default `false`: the values the app bound stay as applied. Shared with
    /// the Apply body, which reads it at Apply time.
    reset_on_apply: Rc<Cell<bool>>,
    /// **Dismiss-on-Esc bit. Default `true`** (platform convention, mirroring
    /// [`crate::ModalDialog::dismiss_on_escape`]). Consumed by the runtime's
    /// modal reconcile via [`Widget::as_modal_control`].
    dismiss_on_escape: bool,
    /// **Dismiss-on-outside-click bit. Default `true`** (mirroring
    /// [`crate::ModalDialog::dismiss_on_outside_click`]).
    dismiss_on_outside_click: bool,
    // G23b — a close the dialog's OWN actions performed must not notify
    // `cancelled` (a successful Apply is not a Cancel; a Cancel press fires it
    // once). The four own-action paths call `close_notice.mark_own_close()`
    // before their `visible.set(false)`; the runtime consumes the mark. Foreign
    // closes carry no mark.
    /// **The resolved fit-panel size, cached same-frame for the READ
    /// sites** (paint + the [`Widget::as_modal_control`] `panel_sizing` feed),
    /// mirroring [`ModalDialog::fit_resolved`]. Written by
    /// [`Widget::structural_placement`] (which runs BEFORE paint + the
    /// outside-click feed each frame) whenever the wrapper's measured natural
    /// size is available; `None` until the first solve (the READ sites then
    /// fall back to the declared/60% [`openapp_widget::dialog_panel_rect`]).
    ///
    /// A `FormDialog` fits ALWAYS, on both axes (fit is the whole tier's
    /// default; the 60 % floor is a caller's explicit `min_*` Percent
    /// declaration) — the framework builds the form content itself, so a panel
    /// too short (or too tall) for its own form is never a caller intent. A fixed
    /// 60% panel would let a tall form's `[Cancel][Apply]` action row overflow
    /// BELOW the panel onto the scrim, where the dialog-stack outside-click arm
    /// eats every click BEFORE hit-testing (the dialog's primary control would
    /// be unreachable by mouse). A declared `.width()`/`.height()` still wins its
    /// axis; `min_*`/`max_*` clamp as ever; the panel never exceeds the window
    /// ([`openapp_widget::dialog_fit_panel_rect`] semantics).
    fit_resolved: Signal<Option<Size>>,
}

/// House free fn — equivalent to [`FormDialog::new`]. Shipped per the house
/// free-fn convention.
pub fn form_dialog<F: FormFields>(
    visible: impl Into<openapp_signals::SignalBinding<bool>>,
    fields: F,
) -> FormDialog<F> {
    let visible = visible.into();
    FormDialog::new(visible, fields)
}

/// What [`FormDialog::build_field_rows`] hands `new`.
struct FieldRows {
    wrapper: Column,
    mounts: Vec<FieldMount>,
    resets: FieldResets,
}

/// The reset handles a successful Apply re-seeds when `reset_on_apply` is on.
struct FieldResets {
    preparation: Vec<(FormErrorTarget, crate::EditorPreparation)>,
    text: Vec<TextFieldHandle<EditHistory<openapp_text::GapBuffer>>>,
    number: Vec<(NumberBinding<f64>, Option<f64>)>,
    select: Vec<(SignalBinding<String>, String)>,
}

/// What [`FormDialog::form_actions`] hands `new`.
struct FormActions<V: 'static> {
    applied: Rc<crate::lazy_event::LazyEvent<V>>,
    cancelled: Rc<crate::lazy_event::LazyEvent<()>>,
    close_notice: openapp_widget::ModalCloseNotice,
    apply_action: Rc<dyn Fn()>,
    cancel_action: Rc<dyn Fn()>,
}

impl<F: FormFields> FormDialog<F> {
    /// Override this widget's panel background, border, radius and shadow.
    /// Fields are reactive; unset fields retain the existing theme/state defaults.
    /// Content geometry and pointer targets are unchanged.
    pub fn card_style(mut self, style: openapp_widget::SurfaceStyle) -> Self {
        self.card_style = openapp_widget::SurfaceChrome::new(style);
        self
    }

    /// The `FormDialog` label / description
    /// / error wiring.
    ///
    /// The `new()` build loop appends, per field, the row
    /// `[label Text, input, (help Text?), error Text]` — except `Toggle`,
    /// whose `Checkbox` paints its OWN label (no standalone label child, so
    /// the row is `[checkbox, (help Text?), error Text]`). The optional
    /// `help Text` is present exactly when `field.help_text.is_some()`;
    /// construction emits a descriptor of these exact child paths. AX wiring
    /// consumes those descriptors without interpreting the field kinds again:
    /// for each rendered field it stamps:
    ///
    /// - **`labelled_by`** — each non-Toggle input → its label `Text`:
    ///   every `FormDialog` field announces its label with ZERO caller a11y
    ///   calls.
    /// - **`described_by`** — each input (or Toggle `Checkbox`) → its
    ///   help `Text`, when present. The publish path emits the AccessKit
    ///   `described_by` hint (announced after the name), gated OFF while the
    ///   help `Text` is empty (the dangling gate) — this is the first in-tree
    ///   consumer of [`WidgetArena::set_accessibility_described_by`].
    /// - **`error_message`** — each input (or Toggle `Checkbox`) → its error
    ///   `Text`: active only while the error `Text` renders non-empty
    ///   (the publish dangling gate), so it appears exactly while a validation
    ///   error shows. The help + error relations coexist on the same input.
    ///
    /// Trailing children (form-wide error text + Apply/Cancel) are ignored by
    /// the field descriptors; a short child list degrades to a partial wire
    /// (bounds-checked), never a panic.
    fn wire_label_edges(&self, arena: &mut WidgetArena) {
        let Some(wrapper_id) = self.wrapper.id() else {
            return;
        };
        for mount in &self.field_mounts {
            mount.wire(arena, wrapper_id);
        }
    }

    /// **Wrapper-placement geometry.** Given the resolved PANEL
    /// rect, return the wrapper's inner content rect: the panel inset by
    /// the wrapper `inset` on all sides (the dialog backdrop draws the outer
    /// chrome; the wrapper paints inside).
    fn inner_rect_of<S>(
        card: openapp_geo::space::Rect<S>,
        style: &openapp_widget::SurfaceChrome,
        inset: f32,
        spacing: &openapp_style::SpacingScale,
    ) -> openapp_geo::space::Rect<S> {
        style
            .box_insets(
                openapp_geo::Insets::uniform(inset),
                openapp_style::Border::NONE,
                spacing,
            )
            .content_rect(card)
    }

    /// Stamp the panel→wrapper inset from the covering cascade's spacing ramp.
    fn stamp_wrapper_inset(&self, style: &openapp_style::ComputedStyle) {
        self.wrapper_inset
            .set(openapp_style::defaults::form_dialog_inset(&style.spacing));
        self.title_gap
            .set(openapp_style::defaults::dialog_title_gap(&style.spacing));
        self.field_band
            .set(openapp_style::defaults::form_field_band_width(
                &style.type_scale,
            ));
    }

    /// **The centered panel rect for the current frame, for the READ
    /// sites** (paint + [`Self::mapping`]) — the exact
    /// [`ModalDialog::resolved_card_rect`] shape: a warm
    /// [`Self::fit_resolved`] cache (written by
    /// [`Widget::structural_placement`], which runs BEFORE paint + the feed
    /// each frame) centers via the shared [`crate::dialog::center_card_in`];
    /// a cold cache (pre-first-solve) falls back to the declared/60%
    /// [`openapp_widget::dialog_panel_rect`].
    fn resolved_card_rect<S>(
        &self,
        window: openapp_geo::space::Rect<S>,
    ) -> openapp_geo::space::Rect<S> {
        if let Some(size) = self.fit_resolved.peek() {
            return crate::dialog::center_card_in(window, size);
        }
        openapp_widget::dialog_panel_rect(window, &self.sizing)
    }

    /// Construct a `FormDialog<F>` with the given visibility signal +
    /// typed form struct.
    ///
    /// Defaults: empty title, `dismiss_on_escape = true`,
    /// `dismiss_on_outside_click = true` (inherited from `ModalDialog`).
    /// Apply and Cancel report through the [`Self::applied`] and
    /// [`Self::cancelled`] events; nothing is subscribed until the app
    /// subscribes.
    ///
    /// # Snapshot at construction
    ///
    /// This method calls `fields.fields()` EXACTLY ONCE and stores
    /// the result on the struct. The fields are
    /// fixed at construction. Subsequent calls to
    /// `self.fields.fields()` are forbidden by the dialog body — the
    /// snapshot is the source of truth.
    ///
    /// The snapshot drives the eager construction of per-field child
    /// widgets — a `TextField` per `FormFieldKind::Text`, the real
    /// [`crate::Checkbox`] widget per `FormFieldKind::Toggle`,
    /// plus the fixed Apply / Cancel button pair. The constructed
    /// children are stacked in a `Column` wrapper which is migrated
    /// to the arena by `Widget::register_children` when the
    /// `FormDialog` itself is inserted via `WidgetArena::insert_dyn`.
    pub fn new(visible: impl Into<openapp_signals::SignalBinding<bool>>, fields: F) -> Self {
        let visible = visible.into();
        // Phase 3.2 D3 BINDING: take the snapshot ONCE. Every other
        // method body MUST NOT call `self.fields.fields()` again —
        // the snapshot is canonical for the dialog's lifetime.
        let fields_snapshot = fields.fields();
        // Card `w3-21`: one help LABEL part, shared by every help leaf.
        let help_style: Rc<RefCell<openapp_widget::LabelStyle>> = Rc::default();

        // Promote `fields` to `Rc<F>` per Sub-deliverable C / Path
        // C.a — the Apply / Cancel button `on_click` closures must
        // be `'static` and cannot borrow `&self`, so they capture a
        // clone of the `Rc`.
        let fields_rc: Rc<F> = Rc::new(fields);

        // Default validation-error signal. Apply writes through it
        // on validation failure; Cancel resets it on dismissal.
        let last_error: Signal<Option<FormError>> = Signal::new(None);

        let FieldRows {
            mut wrapper,
            mounts: field_mounts,
            resets,
        } = Self::build_field_rows(&fields_snapshot, &last_error, &help_style);

        // Form-wide error text. Visible (non-empty) only when the
        // latest `last_error` targets the form (`FormError::form`). Appended ABOVE the
        // Apply/Cancel buttons so the user sees the message at the
        // bottom of the form, just before the action row.
        let last_error_for_form_wide = last_error.clone();
        let form_wide_error_signal = derived(move || match last_error_for_form_wide.get() {
            Some(FormError {
                target: FormErrorTarget::Form,
                message,
            }) => message,
            _ => String::new(),
        });
        wrapper = wrapper.child(text(form_wide_error_signal));

        // p5i18n-15 (C8a) — locale-derived Apply / Cancel labels. Each label is a
        // `derived` `Signal<String>` that (a) reads the process-global
        // active-locale signal (subscribing, so a mid-session
        // `LocaleService::set_locale` switch + flush recomputes it) and (b)
        // resolves the label through `tr!` against the installed translator. The
        // signal flows into `button(...)`'s existing `MaybeSignal<String>` label
        // channel (button.rs:605/:175); `Button::paint`'s `self.label.get()`
        // subscribes, and its `cached_label` rebuild guard (`c.text !=
        // label_text`, button.rs:1382) rebuilds the laid-out paragraph when the
        // resolved text changes — so the PERSISTENT Apply/Cancel buttons relabel
        // live on a locale switch WITHOUT widget reconstruction. Pre-migration
        // these were `button("Apply")` / `button("Cancel")` literals.
        // w5-120: the lookup itself subscribes this derived to the locale.
        let apply_label: ReadSignal<String> = derived(|| tr!("form-dialog-apply").into_owned());
        let cancel_label: ReadSignal<String> = derived(|| tr!("form-dialog-cancel").into_owned());

        // Apply + Cancel buttons (Sub-deliverable C / Path C.a).
        //
        // `Button::clicked()` subscribers are `'static` closures that
        // cannot borrow `&self` across the builder boundary, so they
        // own their captures. The one-shot `applied` / `cancelled`
        // `LazyEvent` slots are `Rc`-shared between the struct (the
        // public accessors + `try_apply` / `trigger_cancel` / the
        // every-close relay) and the button subscribers, so whichever
        // path runs fires the SAME event the consumer subscribed to.
        //
        // The closure bodies deliberately mirror the bodies of
        // `Self::try_apply` / `Self::trigger_cancel` (preserved on
        // the public surface for __test-support callers per Pitfall
        // 2). The duplication is small (~8 lines per closure) and
        // the alternative — an `Rc<Self>` capture (Path C.b) —
        // requires returning `Rc<Self>` from `new`, a backward-
        // incompatible signature change rejected by Path C.b.
        let reset_on_apply = Rc::new(Cell::new(false));
        let FormActions {
            applied,
            cancelled,
            close_notice,
            apply_action,
            cancel_action,
        } = Self::form_actions(
            &fields_rc,
            &fields_snapshot,
            &visible,
            &last_error,
            &resets,
            &reset_on_apply,
        );
        let text_field_reset_handles = resets.text;

        // w5-62 — the stock pair, RANKED: Apply is the Primary (the default
        // action), Cancel the Secondary.
        let apply_button = button(apply_label).variant(ButtonVariant::Primary);
        let apply_focus = apply_button.activation();
        let cancel_button = button(cancel_label).variant(ButtonVariant::Secondary);
        let cancel_focus = cancel_button.activation();
        let action_subs =
            subscribe_actions(&apply_button, &cancel_button, &apply_action, &cancel_action);
        let clear_error_on_cancel = {
            let last_error = last_error.clone();
            cancelled
                .get()
                .subscribe(move |_: &()| last_error.set(None))
        };

        // w5-62 — the action row is assembled when the dialog REGISTERS its
        // children (`finish_wrapper`), from whichever pair is current then: the
        // stock one above, or a caller's through `Self::actions`.

        Self {
            length_context: Default::default(),
            ax: openapp_widget::AxDecl::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            card_style: openapp_widget::SurfaceChrome::default(),
            wrapper_inset: Rc::new(Cell::new(openapp_style::defaults::form_dialog_inset(
                &openapp_style::SpacingScale::baseline(),
            ))),
            title_gap: Cell::new(openapp_style::defaults::dialog_title_gap(
                &openapp_style::SpacingScale::baseline(),
            )),
            field_band: Cell::new(openapp_style::defaults::form_field_band_width(
                &openapp_style::TypeScale::baseline(),
            )),
            fields: fields_rc,
            fields_snapshot,
            field_mounts,
            title: MaybeSignal::value(String::new()),
            help_style,
            applied,
            cancelled,
            visible: visible.clone(),
            last_error: last_error.clone(),
            wrapper: ChildSlot::default(),

            title_header: ChildSlot::default(),
            title_style: Rc::default(),
            text_field_reset_handles,
            reset_on_apply,

            _action_subs: action_subs,
            close_notice,
            _clear_error_on_cancel: clear_error_on_cancel,
            apply_action,
            cancel_action,
            pending_wrapper: Some(wrapper),
            action_buttons: Some((apply_button, cancel_button)),
            apply_focus,
            cancel_focus,
            // P3.7.8 default `None`; G14 — a non-empty `title` still
            // names + publishes the form dialog (name-from-content).
            // Platform-convention dismiss defaults (mirror ModalDialog).
            dismiss_on_escape: true,
            dismiss_on_outside_click: true,
            // G23 — cold until the first structural-placement solve.
            fit_resolved: Signal::new(None),
        }
    }

    /// Build the per-field child widgets eagerly from the
    /// snapshot. Each TextField owns its binding synchronization.
    /// The collected TextFieldHandle's drive the
    /// reset-on-Apply path — see `text_field_reset_handles` on
    /// the struct.
    /// A bare `column()`: this field-stack
    /// wrapper defaults its children to cross-`Stretch`, so the per-field
    /// inputs read full-width and the labels stay
    /// left-anchored (`text` leaves); no explicit opt-out.
    ///
    /// Seam (a): the field stack, built ONCE from the
    /// snapshot. OWNS each field's children (simple fields flat, a `Row`'s
    /// cells side by side, `Section` / `Note` rows),
    /// and the reset handles Apply re-seeds.
    fn build_field_rows(
        fields_snapshot: &[FormField],
        last_error: &Signal<Option<FormError>>,
        help_style: &Rc<RefCell<openapp_widget::LabelStyle>>,
    ) -> FieldRows {
        let mut wrapper = column().gap(openapp_style::SpacingStep::Md);
        let mut mounts = Vec::new();
        let mut preparation = Vec::new();
        let mut wrapper_children = 0;
        let mut text_field_reset_handles: Vec<
            TextFieldHandle<EditHistory<openapp_text::GapBuffer>>,
        > = Vec::new();
        // `reset_asymmetry-3` — capture each Number/Select field's
        // construction-time value so the Apply path can re-seed them
        // symmetrically with the Text fields' `.clear()`.
        let mut number_field_reset: Vec<(NumberBinding<f64>, Option<f64>)> = Vec::new();
        let mut select_field_reset: Vec<(SignalBinding<String>, String)> = Vec::new();

        for (index, field) in fields_snapshot.iter().enumerate() {
            match &field.kind {
                // **G101 — a heading / unattached-hint row.** One bold `Text`
                // child, no input / help / error stride, no reset handle.
                FormFieldKind::Section(heading) => {
                    wrapper = wrapper
                        .child(text(heading.clone()).font_weight(openapp_style::FontWeight::Bold));
                    wrapper_children += 1;
                }
                // **G119 — a read-only notice row.** One secondary-prose `Text`
                // child spanning the field column (the field-stack wrapper's
                // cross-`Stretch` default gives it full width). No input, no
                // help/error stride, and — crucially — no reset handle is
                // captured, so Apply's reset loop never touches it. The `Text`
                // leaf is not focusable, so the notice is skipped by the tab
                // order, and it publishes its own `AxRole::Paragraph` node. The
                // bound `MaybeSignal<String>` is read reactively, so the prose
                // updates live when the signal flips.
                FormFieldKind::Note { text: note } => {
                    wrapper = wrapper.child(
                        text(note.clone()).color(openapp_style::ColorRole::OnBackgroundMuted),
                    );
                    wrapper_children += 1;
                }
                // **G101 — a horizontal group of fields.** Each eligible child
                // is built as its OWN `[label, input, (help?), error]` cell (a
                // bare `column()` on the field rhythm, `push_field_children`);
                // the cells sit side by side in a shared `row()`. A cell's
                // Number/Select field pushes its reset handle into the SAME
                // shared vecs as a top-level field, so Apply resets a row field
                // symmetrically. A nested `Row`/`Section` child is skipped (the
                // `kind_is_row_eligible` gate the a11y walk shares).
                FormFieldKind::Row(children) => {
                    let mut row_container = row().gap(openapp_style::SpacingStep::Xl);
                    let mut built_cells = 0;
                    for (cell_index, child) in children.iter().enumerate() {
                        if !kind_is_row_eligible(&child.kind) {
                            continue;
                        }
                        let (cell, mount) = push_field_children(
                            column().gap(openapp_style::SpacingStep::Md),
                            child,
                            FormErrorTarget::RowField(index, cell_index),
                            0,
                            last_error,
                            help_style,
                            &mut text_field_reset_handles,
                            &mut number_field_reset,
                            &mut select_field_reset,
                            &mut preparation,
                        );
                        mounts.push(mount.under(vec![wrapper_children, built_cells]));
                        built_cells += 1;
                        row_container = row_container.child(cell);
                    }
                    wrapper = wrapper.child(row_container);
                    wrapper_children += 1;
                }
                // A simple field: append its `[label, input, (help?), error]`
                // children DIRECTLY to the wrapper (flat), byte-identical to
                // the pre-G101 build loop — top-level structure + goldens are
                // unchanged.
                _ => {
                    let (next_wrapper, mount) = push_field_children(
                        wrapper,
                        field,
                        FormErrorTarget::Field(index),
                        wrapper_children,
                        last_error,
                        help_style,
                        &mut text_field_reset_handles,
                        &mut number_field_reset,
                        &mut select_field_reset,
                        &mut preparation,
                    );
                    wrapper_children += mount.children();
                    mounts.push(mount);
                    wrapper = next_wrapper;
                }
            }
        }
        FieldRows {
            wrapper,
            mounts,
            resets: FieldResets {
                text: text_field_reset_handles,
                number: number_field_reset,
                select: select_field_reset,
                preparation,
            },
        }
    }

    /// The Apply and Cancel BODIES exist once, as values: the stock
    /// buttons, a caller's own pair (`Self::actions`), the default action
    /// (an unconsumed Return, `Widget::handle`) and the public
    /// `try_apply` / `trigger_cancel` all run these same bodies — no mirror
    /// copies to drift.
    ///
    /// Seam (b): the two action bodies and the state they
    /// share. OWNS the one-shot `applied` / `cancelled` events and the
    /// own-action-close latch; Apply captures its reset handles here.
    fn form_actions(
        fields_rc: &Rc<F>,
        fields_snapshot: &[FormField],
        visible: &openapp_signals::SignalBinding<bool>,
        last_error: &Signal<Option<FormError>>,
        resets: &FieldResets,
        reset_on_apply: &Rc<Cell<bool>>,
    ) -> FormActions<F::Values> {
        let applied: Rc<crate::lazy_event::LazyEvent<F::Values>> =
            Rc::new(crate::lazy_event::LazyEvent::new());
        let cancelled: Rc<crate::lazy_event::LazyEvent<()>> =
            Rc::new(crate::lazy_event::LazyEvent::new());
        // G23b — the close notice over `cancelled`: a foreign close fires it;
        // the own-action paths (Apply's Ok arm, Cancel; `try_apply` /
        // `trigger_cancel` run the same two bodies) mark their close first so
        // the runtime consumes the mark instead of firing.
        let close_notice = openapp_widget::ModalCloseNotice::new(cancelled.get());

        let apply_action: Rc<dyn Fn()> = {
            let fields = Rc::clone(fields_rc);
            let applied = Rc::clone(&applied);
            let last_error = last_error.clone();
            let visible = visible.clone();
            // Every text-field handle and Number/Select reset pair, for the
            // opt-in post-Apply reset (`reset_on_apply`).
            let reset = Rc::clone(reset_on_apply);
            let reset_handles: Vec<TextFieldHandle<EditHistory<openapp_text::GapBuffer>>> =
                resets.text.to_vec();
            let number_reset: Vec<(NumberBinding<f64>, Option<f64>)> = resets.number.clone();
            let select_reset: Vec<(SignalBinding<String>, String)> = resets.select.clone();
            let close_notice = close_notice.clone();
            let shape: Vec<FieldShape> = fields_snapshot.iter().map(FieldShape::of).collect();
            let preparations = resets.preparation.clone();
            Rc::new(move || {
                match preparations
                    .iter()
                    .try_for_each(|(target, p)| {
                        p.prepare().map_err(|e| FormError {
                            target: *target,
                            message: e.to_string(),
                        })
                    })
                    .and_then(|()| fields.validate())
                {
                    Ok(()) => {
                        last_error.set(None);
                        // Snapshot the typed payload BEFORE any reset below and fire
                        // the one-shot (delivered at the flush).
                        applied.fire(fields.values());
                        // The bound values are the app's state: they stay as
                        // applied unless the dialog opted into the reset (an
                        // "add item" form). The reset clears each TextField's
                        // model (the editor publishes the clear to the bound
                        // value) and re-seeds the
                        // Number/Select signals to their construction values.
                        if reset.get() {
                            for handle in &reset_handles {
                                handle.clear();
                            }
                            for (binding, initial) in &number_reset {
                                binding.set_if_changed(*initial);
                            }
                            for (signal, initial) in &select_reset {
                                signal.set_if_changed(initial.clone());
                            }
                        }
                        // G23b — this close is the dialog's OWN Apply action: mark it
                        // so the runtime's close notice does not fire `cancelled`
                        // after `applied`.
                        close_notice.mark_own_close();
                        visible.set(false);
                    }
                    Err(err) => {
                        // w5-159: the target names an input field of THIS form, or
                        // the validator is wrong — a plain failure at the door.
                        err.check_against(&shape);
                        // Stay open — visibility is unchanged.
                        last_error.set(Some(err));
                    }
                }
            })
        };
        let cancel_action: Rc<dyn Fn()> = {
            let cancelled = Rc::clone(&cancelled);
            let last_error = last_error.clone();
            let visible = visible.clone();
            let close_notice = close_notice.clone();
            let preparations = resets.preparation.clone();
            Rc::new(move || {
                for (_, preparation) in &preparations {
                    preparation.cancel();
                }
                last_error.set(None);
                cancelled.fire(());
                // G23b — this close already fired `cancelled`: mark it so the
                // runtime's close notice does not fire it a SECOND time.
                close_notice.mark_own_close();
                visible.set(false);
            })
        };
        FormActions {
            applied,
            cancelled,
            close_notice,
            apply_action,
            cancel_action,
        }
    }

    /// **Declare the action pair** the dialog's action row shows,
    /// replacing the stock ranked `[Cancel][Apply]` (catalog labels; Apply
    /// Primary, Cancel Secondary). The buttons are the caller's own, so rank,
    /// label, icon and style are the ordinary [`Button`] API; the dialog runs
    /// its Apply body (validate → `applied` → opt-in reset → close) when `apply` is
    /// activated and its Cancel body when `cancel` is, and Apply stays the
    /// DEFAULT action: an unconsumed Return runs it, and a form whose body
    /// has no focus stop focuses `apply` when it opens.
    pub fn actions(mut self, apply: Button, cancel: Button) -> Self {
        self.apply_focus = apply.activation();
        self.cancel_focus = cancel.activation();
        self._action_subs =
            subscribe_actions(&apply, &cancel, &self.apply_action, &self.cancel_action);
        self.action_buttons = Some((apply, cancel));
        self
    }

    /// Finish the wrapper: the fields column plus THE action row from
    /// the current pair. Runs once, when the dialog registers its children.
    fn finish_wrapper(&mut self) {
        if let (Some(fields), Some((apply, cancel))) =
            (self.pending_wrapper.take(), self.action_buttons.take())
        {
            // Registration runs outside a build session: compose under the
            // pending-mode session (the row and its buttons stay pending
            // values) and let `realize` insert them through the arena funnel.
            let wrapper = openapp_widget::build_arena::paint_build(|| {
                fields.child(form_action_row(cancel, apply))
            });
            self.wrapper = ChildSlot::deferred(wrapper.into_boxed_widget());
        }
    }

    /// Style the fields' help lines — a
    /// [`LabelStyle`](openapp_widget::LabelStyle) part: their ink (unset: the
    /// muted ink) and type size (unset or invalid: the Caption step). Stamped
    /// on every help `Text` as DECLARATIONS it resolves at its own node; static
    /// and reactive fields stay live.
    pub fn help_style(self, style: openapp_widget::LabelStyle) -> Self {
        *self.help_style.borrow_mut() = style;
        self
    }

    /// Style the built-in title header — a
    /// [`LabelStyle`](openapp_widget::LabelStyle) part, as on
    /// [`ModalDialog::title_style`](crate::ModalDialog::title_style).
    pub fn title_style(self, style: openapp_widget::LabelStyle) -> Self {
        *self.title_style.borrow_mut() = style;
        self
    }

    /// Set the dialog's title. Matches [`ModalDialog::title`]'s
    /// signature — `impl Into<MaybeSignal<String>>` per the post-
    /// `d83d9ee` spec hardening.
    ///
    /// **Rendered header (framework-consistent, mirrors [`ModalDialog::title`]).**
    /// A non-empty title is adopted as a real reactive [`crate::Text`] child that
    /// the paint-walk draws in a reserved header band ABOVE the form wrapper; the
    /// `MaybeSignal` is retained for the a11y name. Empty title → no header.
    pub fn title(mut self, title: impl Into<MaybeSignal<String>>) -> Self {
        let ms: MaybeSignal<String> = title.into();
        crate::dialog::replace_title_header(&mut self.title_header, &ms, self.title_style.clone());
        self.title = ms;
        self
    }

    /// **ONE-SHOT event: a successful Apply** — fires once per Apply whose
    /// `fields.validate()` returned `Ok(())` (the painted Apply button and
    /// [`Self::try_apply`] alike), carrying the caller's typed payload
    /// snapshotted by [`FormFields::values`] BEFORE any opt-in reset.
    /// An [`Event`] the consumer `listen`s to
    /// (delivered in the flush's effect phase; `subscribe` returns a guard for
    /// a listener that must end before its scope). Every call returns a handle to the SAME event;
    /// take it before handing the dialog to the tree (`&self` accessor —
    /// composes with the builder chain). The `visible` falling edge is NOT a
    /// substitute: it happens on Cancel too.
    pub fn applied(&self) -> Event<F::Values> {
        self.applied.get()
    }

    /// **ONE-SHOT event: a cancel-class close** — fires EXACTLY ONCE per
    /// Cancel-button click, Esc, outside-click, or app-side
    /// `visible.set(false)` while mounted (the nw2 every-close contract,
    /// relayed through [`Widget::as_modal_control`]). A SUCCESSFUL Apply's
    /// own close does NOT fire it (Apply is not a Cancel; the
    /// own-action-close latch suppresses the every-close relay for the
    /// dialog's own action paths). The payload is `()` — what the state
    /// lacks is the DISCRIMINATION (Apply vs Cancel), not a value; it does not
    /// say WHY (button / Esc / scrim / programmatic). Same handle-identity
    /// + delivery rules as [`Self::applied`].
    ///
    /// # Subscribe from a scope that OUTLIVES the dialog
    ///
    /// A `EventSubscription` is anchored in an effect owned by the scope that is
    /// current at `subscribe()`, and a scope drop disposes its effects. A
    /// dialog mounted through `dynamic(visible)` lives in the dynamic's
    /// per-build scope — the scope that dies with the very close this event
    /// reports — so a subscription made inside that build closure is gone
    /// before the flush delivers the close (a programmatic
    /// `visible.set(false)` is the arm that loses it). Register the listener
    /// under a longer-lived scope instead (`outer_scope.run(|| dialog
    /// .cancelled().subscribe(..))`, keeping the handle there), exactly as
    /// `effect`'s lifetime docs prescribe for any effect that must outlive its
    /// creation scope.
    pub fn cancelled(&self) -> Event<()> {
        self.cancelled.get()
    }

    /// Configure the dismiss-on-Esc bit. Default `true` (platform
    /// convention). Mirrors [`crate::ModalDialog::dismiss_on_escape`]. Pass
    /// `false` for a "must click Apply / Cancel" form dialog.
    pub fn dismiss_on_escape(mut self, dismiss: bool) -> Self {
        self.dismiss_on_escape = dismiss;
        self
    }

    /// Configure the dismiss-on-outside-click bit. Default `true`. Mirrors
    /// [`crate::ModalDialog::dismiss_on_outside_click`]. A click outside the
    /// panel (including the dimmed scrim) fires the cancel path; `false`
    /// swallows outside clicks without closing.
    pub fn dismiss_on_outside_click(mut self, dismiss: bool) -> Self {
        self.dismiss_on_outside_click = dismiss;
        self
    }

    /// Reset every field after a successful Apply. Default `false`: the
    /// signals the app bound keep the applied values, so an app that keeps its
    /// state in them (a settings form) reads them after the dialog closes.
    ///
    /// Pass `true` for an "add item" form that should open blank next time:
    /// after [`Self::applied`] fires, each text and password field clears
    /// (writing `""` into its bound signal) and each number and select field
    /// returns to the value its signal held when the dialog was built.
    pub fn reset_on_apply(self, reset: bool) -> Self {
        self.reset_on_apply.set(reset);
        self
    }

    /// Borrow the typed form data — useful for tests that want to
    /// inspect field signals after construction.
    ///
    /// Returns a borrow through the internal `Rc<F>` indirection.
    /// The `Rc` deref is transparent to callers.
    pub fn fields(&self) -> &F {
        &self.fields
    }

    /// Reference to the validation-error signal. Tests assert on
    /// this to verify the validation-failure display path fires.
    ///
    /// `Signal<Option<FormError>>` is not `Copy` (the `Option`
    /// variant carries a `String`-bearing payload), so this clones.
    pub fn last_error_signal(&self) -> ReadSignal<Option<FormError>> {
        self.last_error.read_only()
    }

    /// **Test-support writer** (owned state goes out read-only).
    /// Production writes it from the validation pass.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn set_last_error_for_test(&self, error: Option<FormError>) {
        self.last_error.set(error);
    }

    /// Borrow the visibility signal. `Signal<bool>` is an owning
    /// handle; the returned `clone()` shares the same cell.
    pub fn visible_signal(&self) -> ReadSignal<bool> {
        self.visible.read_only()
    }

    /// **Trigger Apply.** The Apply action (the ONE body the Apply
    /// button — stock or a caller's [`Self::actions`] — and the default action
    /// on Return run too), callable directly.
    /// Validates the form; on `Ok(())` fires [`Self::applied`] with
    /// `fields.values()`, resets the fields when [`Self::reset_on_apply`] is
    /// on (the bound values are kept otherwise), then sets
    /// `visible.set(false)`. On `Err(FormError)` writes the error to
    /// `last_error` and stays open with the user's input intact.
    pub fn try_apply(&self) {
        // w5-62 — THE Apply body (the Apply button and the default action run
        // the same value).
        (self.apply_action)();
    }

    /// Returns the per-text-field [`TextFieldHandle<EditHistory<openapp_text::GapBuffer>>`]
    /// handles in field-declaration order (one per
    /// [`FormFieldKind::Text`] OR [`FormFieldKind::Password`] entry in
    /// the snapshot). Each handle shares
    /// the field's underlying `EditHistory` model, so `handle.set_text(..)`
    /// mutates the same state the field's keystroke / IME paths do and
    /// `handle.text()` reads it back — the programmatic sibling of typing
    /// into the field.
    ///
    /// Most callers only need the field's bound `SignalBinding<String>`;
    /// reach for the handles
    /// when driving or inspecting the dialog's fields directly (the todo
    /// example captures them as a wiring witness).
    ///
    /// Test observer, not app API: an app binds its fields through `FormFields`.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn text_field_handles(&self) -> &[TextFieldHandle<EditHistory<openapp_text::GapBuffer>>] {
        &self.text_field_reset_handles
    }

    /// **Trigger Cancel.** The Cancel action (the ONE body the Cancel
    /// button — stock or a caller's [`Self::actions`] — runs too). Fires
    /// [`Self::cancelled`] then sets `visible.set(false)`.
    pub fn trigger_cancel(&self) {
        // w5-62 — THE Cancel body (the Cancel button runs the same value).
        (self.cancel_action)();
    }
}

impl<F: FormFields> Renderable for FormDialog<F> {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.length_context.capture(&ctx.theme);
        self.stamp_wrapper_inset(&ctx.theme);
        // V27-OK: this body paints ONLY the 3-layer modal chrome; the
        // field-label `Text` children (and every other per-field widget)
        // paint through the runtime's normal `paint_subtree` walk
        // reaching `self.wrapper.id()` — no in-body dispatch for the
        // detector to see. The `:401` rustdoc sentence the audit reads
        // as a text claim ("paints its own adjacent label") describes
        // CHECKBOX's label, not this paint body. See the P3.5.4 chrome
        // closure note below.
        if !self.visible.peek() {
            return;
        }
        // G23 — the same resolved card the wrapper placement + outside-click
        // feed use: a warm fit cache (written by `structural_placement`, which
        // runs BEFORE paint each frame) centers the grown card; a cold cache
        // falls back to the declared/60% `dialog_panel_rect`. One rect for
        // paint, placement and the dismiss boundary — they cannot desync.
        let content_rect = ctx
            .mapping(self, bounds)
            .surface
            .expect("dialog declares its card surface");

        // **Phase 3.5 P3.5.4 (D5×L5 + D7×L5 sub-axes — FormDialog /
        // ModalDialog scrim + card chrome closure).** Per Pitfall 4 /
        // Path A, FormDialog inherits the 3-layer chrome from the
        // shared paint surfaces in `crate::dialog`. The typed-form
        // path paints (a) a scrim across the full bounds — the
        // canonical modal cinematic shape; (b) a drop shadow under
        // the card; (c) a rounded card surface at `content_rect`
        // sourced (Phase 5.7 / p57-07) from the resolved `dialog`
        // sub-theme `ctx.app_theme().dialog.base.background` via the
        // shared `paint_card_chrome_around` helper. Per-field widgets
        // paint via the runtime's normal `paint_subtree` walk reaching
        // `self.wrapper.id()`.
        //
        // Pre-P3.5.4 (main HEAD `82be6fa`) the body painted only a
        // flat opaque content-rect fill reading `ctx.theme.background`.
        // The chrome paints AROUND the existing `content_rect`, so
        // `dialog_content_rect` stays byte-identical and the wrapper-
        // inset layout math at `__lay_out_children` is unchanged
        // (V-23 sample-point constants do NOT shift; see
        // `docs/build/phase3.5/p3-5-4-*.md` Pitfall 6).
        crate::dialog::paint_modal_chrome(ctx, bounds, content_rect, &self.card_style);
    }
}

impl<F: FormFields> openapp_widget::Sizable for FormDialog<F> {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl<F: FormFields> FormDialog<F> {}

/// The shared accessibility builder (`accessibility_hidden`)
/// writes this widget's declaration; the arena reads it once at insert.
impl<F: FormFields> openapp_widget::Accessible for FormDialog<F> {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl<F: FormFields> Widget for FormDialog<F> {
    /// The DEFAULT ACTION: an unconsumed plain Return (from a
    /// focused single-line field, or with focus on the dialog's chrome) runs
    /// Apply. A focused button or a multi-line editor consumes Return first.
    fn handle(
        &self,
        _ctx: &mut openapp_widget::EventCtx<'_>,
        event: &openapp_platform::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_platform::EventResult {
        if crate::dialog::is_default_action_key(event) && self.visible.peek() {
            self.try_apply();
            return openapp_platform::EventResult::Handled;
        }
        openapp_platform::EventResult::Ignored
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::prepare())
    }
    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.length_context.capture(ctx.theme);
        self.stamp_wrapper_inset(ctx.theme);
        if self.visible.get() {
            self.card_style.prepare_box(
                ctx,
                self.resolved_card_rect(bounds),
                self.card_style.box_insets(
                    openapp_geo::Insets::uniform(self.wrapper_inset.get()),
                    openapp_style::Border::NONE,
                    &self.length_context.cascade().spacing,
                ),
                ctx.app_theme.elevation.dialog,
            );
        }
    }

    fn paint_overflow(&self) -> openapp_geo::Insets {
        self.card_style
            .overflow(openapp_style::palette::DIALOG_SHADOW_SOFT)
    }

    /// focus-outline — the ink outside the bounds RIGHT NOW (the painted
    /// ring / shadow), the skip side of `paint_overflow`'s armed reach.
    fn ink_overflow(&self) -> openapp_geo::Insets {
        self.card_style.ink_overflow()
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    /// A mounted `FormDialog` is WINDOW-anchored — its own box is always the
    /// full-window SCRIM. Its declared `LayoutStyle` describes the CARD (consumed by
    /// [`openapp_widget::dialog_panel_rect`] in paint + `structural_placement` +
    /// the runtime outside-click feed), NOT the scrim box, so this override
    /// returns the fill-window DEFAULT rather than delegating to
    /// `Sizable::into_layout_style` (exporting the panel size to taffy would
    /// double-apply it). See [`ModalDialog`](crate::ModalDialog)'s twin.
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::LayoutStyle::default()
    }

    fn layout_style_resolved(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        self.length_context.capture(cascade);
        self.stamp_wrapper_inset(cascade);
        self.layout_style().resolve_spacing(&cascade.spacing)
    }

    fn type_name(&self) -> &'static str {
        "FormDialog"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        // Phase 3.2 D3 BINDING: the single wrapper id (when
        // populated post-registration) is the only direct child of
        // `FormDialog`. The wrapper's own `children` method exposes
        // the per-field + Apply/Cancel buttons.
        //
        // NOTE: `children()` is UNCONDITIONAL (NOT gated on `visible`).
        // The dialog starts closed (`visible=false`); if a closed dialog
        // returned no children the wrapper subtree would never enter the
        // shadow tree, and the reconcile does not add a subtree when
        // `children()` later grows on a visibility flip — so the fields
        // would never render on open. The per-field widgets therefore
        // STAY in the layout tree at all times (opening is a cheap paint,
        // not a subtree rebuild); the closed-dialog PAINT leak is
        // suppressed paint-side instead — see `clip_children`.
        //
        // The title header (when present) is reported FIRST — it renders in the
        // top band above the wrapper.
        if let Some(child) = &self.title_header.child() {
            out.push(child.id());
        }
        if let Some(id) = self.wrapper.id() {
            out.push(id);
        }
    }
    /// Suppress the CLOSED dialog's per-field paint (the field-leak fix).
    ///
    /// `paint` already guards the dialog's own scrim/panel behind `!visible`
    /// (:1176), but the per-field widgets (Title `TextField`, `Checkbox`,
    /// Apply/Cancel `Button`s) paint THEMSELVES down the runtime's
    /// `paint_subtree` walk — so a closed dialog's fields rendered at rest
    /// (frame-dump-proven in the todo example). This clips the child
    /// subtree to an EMPTY band while hidden, so that walk draws nothing
    /// for them; when visible it returns `None` and they paint normally.
    ///
    /// PAINT-ONLY by design. `children()` stays unconditional (the fields
    /// remain in the shadow/layout tree) so a visibility flip is a cheap
    /// re-paint, not a subtree rebuild — critical because the dialog starts
    /// closed and the reconcile does not add a subtree that appears on a
    /// later `children()` growth. The HIT-TEST counterpart is
    /// [`Self::mapping`]: a closed dialog fills the window in the
    /// layout tree (`layout` returns `c.constrain(c.max)` regardless of
    /// visibility), so without that hook it would swallow every click meant
    /// for the content beneath it. `clip_children` suppresses PAINT;
    /// `hit_test_skip` suppresses hit-testing; together they make a closed
    /// dialog fully transparent so an app can leave it mounted and just toggle
    /// `visible`.
    fn mapping(&self) -> openapp_widget::Mapping {
        let surface = openapp_widget::MappingValue::<Option<Size>>::from(self.fit_resolved.clone())
            .zip::<openapp_widget::LayoutStyle>(self.sizing)
            .zip::<bool>(true)
            .with_bounds(|((fit, sizing), enabled), bounds| {
                Some(match fit.filter(|_| enabled) {
                    Some(size) => crate::dialog::center_card_in(bounds, size),
                    None => openapp_widget::dialog_panel_rect(bounds, &sizing),
                })
            });
        let border = self
            .card_style
            .style
            .border
            .clone()
            .unwrap_or_else(|| openapp_style::Border::NONE.into());
        let inset = {
            let cell = Rc::clone(&self.wrapper_inset);
            MaybeSignal::computed(move || cell.get())
        };
        let clip = surface
            .clone()
            .zip::<openapp_style::Border>(border)
            .zip::<f32>(inset)
            .with_bounds(|((surface, border), inset), _| {
                surface.map(|card| {
                    openapp_widget::box_overflow_clip(
                        card,
                        openapp_geo::BoxInsets::new(
                            border.insets(),
                            openapp_geo::Insets::uniform(inset),
                        ),
                    )
                    .unwrap_or_else(|| openapp_widget::ChildClip::square(card))
                })
            });
        openapp_widget::Mapping::new()
            .surface(surface)
            .visible(self.visible.read_only())
            .clip(clip)
    }

    /// **Pointer-transparency when closed (the closed-dialog click-swallow
    /// fix).** A CLOSED `FormDialog` left mounted in the tree still occupies
    /// full-window committed bounds (`layout` returns `c.constrain(c.max)`
    /// unconditionally) and its per-field children are still hit-testable, so
    /// hit-testing would resolve every click to the invisible dialog (or
    /// auto-focus a hidden field) instead of the content beneath — the editor
    /// goes dead. Returning `!visible` here makes `hit_test`'s `visit` skip
    /// the closed dialog and its subtree entirely, so clicks fall through to
    /// the siblings underneath. An OPEN dialog returns `false` so its scrim
    /// captures clicks modally. The paint-side twin is [`Self::mapping`].
    /// **Modal lifecycle opt-in.** Returns the
    /// reactive state the runtime's per-frame
    /// [`openapp_widget::Runtime::reconcile_modal_dialogs`] needs to mount /
    /// unmount this form dialog off its `visible` signal. The `dismissed`
    /// every-close relay reuses **cancel semantics** — it clears the
    /// validation error and fires [`Self::cancelled`] (the reconcile's
    /// pushed dialog-stack closure sets `visible.set(false)` first), so an
    /// Esc / outside-click dismissal routes identically to a Cancel-button
    /// click ([`Self::trigger_cancel`]). The panel `sizing` is this dialog's
    /// declared panel `LayoutStyle`; the runtime feeds it through
    /// [`openapp_widget::dialog_panel_rect`] to the SAME centered panel the paint
    /// + wrapper placement use.
    fn as_modal_control(&self) -> Option<openapp_widget::ModalControl> {
        Some(
            openapp_widget::ModalControl::new(self.visible.clone())
                .dismiss_on_escape(self.dismiss_on_escape)
                .dismiss_on_outside_click(self.dismiss_on_outside_click)
                .close_notice(self.close_notice.clone())
                .initial_focus({
                    let body = self.wrapper.id();
                    let apply = self.apply_focus.clone();
                    let cancel = self.cancel_focus.clone();
                    Rc::new(move |arena: &WidgetArena| {
                        let actions = [apply.focus_target(), cancel.focus_target()];
                        body.and_then(|body| {
                            openapp_widget::FocusManager::focus_stops_in(arena, body)
                                .into_iter()
                                .find(|stop| !actions.contains(&Some(*stop)))
                        })
                        .or_else(|| apply.focus_target())
                    })
                }),
        )
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.finish_wrapper();
        self.title_header.realize(arena);
        self.wrapper.realize(arena);
        self.wire_label_edges(arena);
    }

    fn forget_child(&mut self, id: WidgetId) {
        self.title_header.forget(id);
        self.wrapper.forget(id);
    }
    /// A SCRIM: this box is the window's, not its parent's, so there is
    /// nothing for a content floor to hold up. Measured: it takes the window box like its
    /// `ModalDialog` sibling.
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        Some(openapp_widget::ContentFloor::window_rooted(
            "a form dialog is a modal scrim; the card is centred in the window box, not sized by the parent it was declared in",
        ))
    }
    /// **Declare FormDialog as a structural
    /// container.** FormDialog is PERSISTENT (not an ephemeral overlay
    /// `__bypass_sidecar` solve): it registers its wrapper into the arena
    /// (`register_children`) and exposes it via [`Self::children`], so the
    /// connected per-window tree wires the wrapper as a real taffy child of
    /// the FormDialog node. Its single wrapper child is placed at an
    /// imperative dialog-content rect (a function of the FormDialog's own
    /// solved box), so — exactly like the a1 structural families — it returns
    /// an own-size-only `StructuralContainer` here (children EMPTY) and
    /// supplies the wrapper placement POST-solve via
    /// [`Self::structural_placement`].
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        // Only a structural container once the wrapper is arena-registered;
        // pre-registration there is no child to place.
        if self.wrapper.id().is_none() {
            // Heat 3 / U5-1 c — empty, it fills the box its parent gives it.
            return Some(openapp_widget::TaffyStyleContribution::IntrinsicFill);
        }
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }

    /// **Stop the cross-axis stretch so `solved_children` reports each
    /// child's TRUE intrinsic size** (mirrors [`ModalDialog`]'s fit-mode
    /// override): the title header's line height AND the wrapper's
    /// natural form height, which the fit-panel derivation in
    /// [`Widget::structural_placement`] measures. Under the default taffy
    /// `Stretch` the wrapper would report the full-window cross extent, not
    /// its intrinsic. Inert once the children are re-stamped `Absolute` by
    /// the post-solve pass — it affects ONLY the `solved_children` measure.
    fn structural_children_align(&self) -> Option<openapp_widget::AlignItems> {
        Some(openapp_widget::AlignItems::Start)
    }

    /// **Driver-independent wrapper placement.**
    /// The connected solve assigns FormDialog its own box (`own_solved_size`,
    /// the overlay area); this hook derives the wrapper's inner rect from it
    /// via the UNCHANGED `dialog_content_rect` + 8px-inset geometry the old
    /// `__lay_out_children` body used. The post-window-solve structural-placement
    /// pass re-stamps the wrapper `Absolute` at this rect.
    ///
    /// **Title header (mirrors [`ModalDialog::structural_placement`]).** When a
    /// title is set, its measured header height + title gap (`defaults::dialog_title_gap`) is
    /// reserved as a BAND at the top of the inner rect (header placed there) and
    /// the wrapper is shifted DOWN by the band so the two never overlap.
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        let wrapper_id = self.wrapper.id()?;
        // Heat 1 / U5-14 — the card→wrapper inset, the title gap and the field
        // band are the HANDED cascade's (the `Widget::structural_placement`
        // contract), not the cells `stamp_wrapper_inset` last wrote nor the
        // `LengthContext` stash.
        let spacing = &cascade.spacing;
        let inset = openapp_style::defaults::form_dialog_inset(spacing);
        let title_gap = openapp_style::defaults::dialog_title_gap(spacing);
        let field_band = openapp_style::defaults::form_field_band_width(&cascade.type_scale);
        let bounds = openapp_geo::space::Rect::<openapp_geo::space::Local> {
            origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(0.0, 0.0),
            size: own_solved_size,
        };
        let solved = |id: WidgetId| {
            solved_children
                .iter()
                .find(|child| child.id == id)
                .map(|child| child.size)
        };
        let title_h = self
            .title_header
            .child()
            .as_ref()
            .and_then(|t| solved(t.id()))
            .map(|s| s.height)
            .unwrap_or(0.0);
        let title_band = if self.title_header.child().is_some() {
            title_h + title_gap
        } else {
            0.0
        };

        // ── G23 — grow the card to FIT the measured form (height axis). ──
        // The wrapper's in-flow solved size (genuine intrinsic via the
        // `structural_children_align` `Start` override) + the chrome insets +
        // the title band is the height the form actually needs; feed it as
        // the unset fallback into `dialog_fit_panel_rect` (w5-62 R1: fit on
        // both axes, no 60 % floor — a tall form's card grows so the action
        // row stays INSIDE it, pre-G23 it overflowed onto the scrim where the
        // outside-click arm made it unclickable; w5-62 R2: an axis the form
        // solved GREEDY keeps the 60 % card, `crate::dialog::greedy_axes`). A declared
        // `.width()`/`.height()` wins its axis; `min_*`/`max_*` clamp; the
        // card never exceeds the window. The resolved size is cached into
        // `fit_resolved` for the same-frame READ sites (paint +
        // `panel_sizing`, so the painted card == the dismiss boundary). An
        // unmeasured wrapper (e.g. the persistent-tree pass while the
        // mounted modal's descendants are detach-pruned) does NOT clobber a
        // warm cache — the anchor pass's ephemeral solve is the writer.
        let card = match solved(wrapper_id) {
            Some(natural) => {
                // w5-62 (R1) — FIT is the tier's default on BOTH axes: the card
                // is the measured form + chrome, never a 60 % card with an empty
                // band under its action row. A caller who wants the old floor
                // declares it through the size builders
                // (`.min_width(Dimension::Percent(0.6))` / `.min_height(..)`).
                let fit = self
                    .card_style
                    .box_insets(
                        openapp_geo::Insets::uniform(inset),
                        openapp_style::Border::NONE,
                        spacing,
                    )
                    .expand(Size {
                        // w5-62 — the fields' band: the form is at least as wide as
                        // its preferred field width, so a fitted form is never a
                        // card of minimum-width fields.
                        width: natural.width.max(field_band),
                        height: natural.height + title_band,
                    });
                let greedy = crate::dialog::greedy_axes(natural, solved_children, own_solved_size);
                let card = openapp_widget::dialog_fit_panel_rect(
                    bounds,
                    &self.sizing,
                    crate::dialog::cap_greedy(fit, greedy, bounds.size),
                );
                self.fit_resolved.set_if_changed(Some(card.size));
                card
            }
            None => self.resolved_card_rect(bounds),
        };
        let inner = Self::inner_rect_of(card, &self.card_style, inset, spacing);
        let mut children = Vec::new();

        // Title header at the top of the inner rect (its own measured height).
        if let Some(t) = &self.title_header.child() {
            children.push(openapp_widget::StructuralChildPlacement::new(
                t.id(),
                openapp_geo::space::Rect::<openapp_geo::space::Local> {
                    origin: inner.origin,
                    size: Size {
                        width: inner.size.width,
                        height: title_h,
                    },
                },
            ));
        }

        // Wrapper below the title band.
        children.push(openapp_widget::StructuralChildPlacement::new(
            wrapper_id,
            openapp_geo::space::Rect::<openapp_geo::space::Local> {
                origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(
                    inner.origin.x,
                    inner.origin.y + title_band,
                ),
                size: Size {
                    width: inner.size.width,
                    height: (inner.size.height - title_band).max(0.0),
                },
            },
        ));
        Some(openapp_widget::StructuralPlacement::new(children))
    }

    /// AccessKit accessibility-node override.
    ///
    /// Returns `Some(_)` when a declared role /
    /// [`FormDialog::accessibility_label`] opted the form dialog into AT
    /// publishing **OR the dialog has a visible `title`**
    /// (name-from-content, sweep — a titled form dialog names
    /// itself with zero a11y calls). The published node carries
    /// `state.is_modal = true` per the AccessKit modal-flag semantic.
    /// FormDialog publishes the
    /// wrapper-level `AxRole::Dialog` only; per-field input roles are owned
    /// by the form-field children.
    ///
    /// The announced name resolves in priority: the explicit
    /// [`FormDialog::accessibility_label`] override FIRST, else the
    /// dialog's `title` (empty-aware), else `None`. A truly-untitled
    /// `FormDialog` with no a11y builder still publishes nothing (nothing
    /// to name; `a11y_audit` flags it).
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        crate::dialog::dialog_node(self.title.get(), self.ax.opted_in(), true)
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Private helpers (Sub-deliverables B.1 + B.2)
// ─────────────────────────────────────────────────────────────────────────

/// The ordered child `WidgetId`s of `id` in `arena` (empty if `id` is gone).
/// Returns an OWNED `Vec` so the immutable arena borrow is released before a
/// caller mutates the arena (the a11y-edge walk reads a container's children,
/// then stamps relations on them).
fn children_of(arena: &WidgetArena, id: WidgetId) -> Vec<WidgetId> {
    let mut out = Vec::new();
    arena.structural_children(id, &mut out);
    out
}

/// **append ONE simple field's children to a flex column.** Appends,
/// in order, `[label (skipped for `Toggle`), input, (help?), error]` — the
/// EXACT per-field stride the earlier build loop appended inline — to `col`
/// and returns it. Used TWICE so the two placements build byte-identical
/// per-field child sequences: the top-level build loop passes the dialog's
/// field-stack `wrapper` (flat layout preserved, goldens unchanged), and a
/// [`FormFieldKind::Row`] cell passes a fresh `column()` so the field stacks
/// inside its own side-by-side cell.
///
/// A `Number`/`Select` field pushes its `(signal, initial)` reset entry into
/// the shared `number_field_reset` / `select_field_reset` vecs, so Apply
/// re-seeds a row field symmetrically with a top-level one. `col` MUST carry
/// a simple field kind (`kind_is_row_eligible`); a `Section`/`Row` reaches
/// the `debug_assert!(false)` arm and appends nothing.
fn required_marker_text() -> MaybeSignal<String> {
    MaybeSignal::computed(|| tr!("form-field-required-marker").into_owned())
}

fn required_marker(field: &FormField) -> crate::Container {
    let part = &field.required_marker_style;
    // These are declarations, not resolved/snapshotted paints. The stock
    // Container/Text path resolves every property at the part's own node.
    let mut props = openapp_style::StyleProps::default();
    props.background = part.surface.background.clone();
    props.border = part.surface.border.clone();
    props.corner_radius = part
        .surface
        .corner_radius
        .clone()
        .map(|radius| radius.map(Into::into));
    props.shadow = part.surface.shadow.clone();
    props.padding = part.surface.padding.clone();
    props.color = part.color.clone();
    props.font_size = part
        .font_size
        .clone()
        .map(openapp_style::IntoFontSize::into_font_size);
    crate::container::container()
        .body(text(field.required_marker_text.clone()).accessibility_hidden())
        .style(props)
}

#[allow(clippy::too_many_arguments)]
fn push_field_children(
    mut col: Column,
    field: &FormField,
    target: FormErrorTarget,
    base: usize,
    last_error: &Signal<Option<FormError>>,
    help_style: &Rc<RefCell<openapp_widget::LabelStyle>>,
    text_field_reset_handles: &mut Vec<TextFieldHandle<EditHistory<openapp_text::GapBuffer>>>,
    number_field_reset: &mut Vec<(NumberBinding<f64>, Option<f64>)>,
    select_field_reset: &mut Vec<(SignalBinding<String>, String)>,
    preparation: &mut Vec<(FormErrorTarget, crate::EditorPreparation)>,
) -> (Column, FieldMount) {
    let mut mount = FieldMount::plan(field, target, base);
    // Label first (small Text widget above the field input) — for every kind
    // EXCEPT `Toggle`. A `Checkbox` paints its OWN label paragraph beside the
    // box (checkbox.rs:540-553), so appending a standalone `text(field.label)`
    // ABOVE it as well would render the label twice (toggle_label_dup-4). The
    // checkbox owns the Toggle label (it also gives the click-the-label
    // affordance); the standalone column label is for the label-less input
    // kinds.
    if mount.has_label() {
        if mount.wraps_label() {
            col = col.child(
                row()
                    .gap(openapp_style::SpacingStep::Xs)
                    .child(text(field.label.clone()))
                    .child(required_marker(field)),
            );
        } else {
            col = col.child(text(field.label.clone()));
        }
    }

    // Per-field input widget — branch on the kind.
    match &field.kind {
        FormFieldKind::Text { value, placeholder } => {
            let (input, handle) = text_field_for_signal(value.clone(), placeholder.clone(), false);
            col = col.child(input);
            preparation.push((target, handle.preparation()));
            text_field_reset_handles.push(handle);
        }
        FormFieldKind::Password { value, placeholder } => {
            // G45 — the masked sibling of `Text`. IDENTICAL plumbing: the SAME
            // two-way `text_field_for_signal` bridge and reset handle;
            // only `password = true` flips
            // the TextField into masked display. So the write-back round-trip,
            // per-field undo, reset-on-Apply, and `validate` `.peek()` reads
            // are shared verbatim with `Text`; only the visible glyphs (+ the
            // AX value) redact to bullets.
            let (input, handle) = text_field_for_signal(value.clone(), placeholder.clone(), true);
            col = col.child(input);
            preparation.push((target, handle.preparation()));
            text_field_reset_handles.push(handle);
        }
        FormFieldKind::Toggle { value } => {
            // Render the real shipped `Checkbox` widget (Phase 4.6 §5) in
            // controlled mode: `.value(*value)` installs the caller-owned
            // `Signal<bool>` as the single source of truth. `Checkbox::paint`
            // reads it via `.get()` and `Checkbox::activate` writes the
            // toggled value back through it (checkbox.rs:236 + :283-296) —
            // reproducing, through the real self-managing widget, the read+flip
            // semantics the historical Button-string bridge faked. `Signal<bool>`
            // is an owning handle; `clone()` shares the same cell, handing that
            // signal to the checkbox without an `Rc`.
            let checkbox = Checkbox::new(field.label.clone(), value.clone());
            if mount.wraps_control() {
                col = col.child(
                    row()
                        .gap(openapp_style::SpacingStep::Xs)
                        .child(checkbox)
                        .child(required_marker(field)),
                );
            } else {
                col = col.child(checkbox);
            }
        }
        FormFieldKind::Number {
            value,
            min,
            max,
            step,
        } => {
            // `reset_asymmetry-3` — snapshot the initial value ONCE for the
            // symmetric Apply-time reset.
            number_field_reset.push((value.clone(), value.peek()));
            let number_input = number_field_for_kind(value.clone(), *min, *max, *step);
            preparation.push((target, number_input.preparation()));
            col = col.child(number_input);
        }
        FormFieldKind::Select { selected, options } => {
            // `reset_asymmetry-3` — snapshot the initial selection ONCE for the
            // symmetric Apply-time reset.
            select_field_reset.push((selected.clone(), selected.peek()));
            let combobox = select_combobox_for_kind(selected.clone(), options.clone());
            col = col.child(combobox);
        }
        FormFieldKind::Section(_) | FormFieldKind::Note { .. } | FormFieldKind::Row(_) => {
            // Structural / display-only kinds are dispatched by the build loop
            // / filtered by `kind_is_row_eligible` before reaching here — never
            // a simple field's stride.
            debug_assert!(
                false,
                "push_field_children called with a non-simple FormFieldKind"
            );
        }
    }

    // **v0.2 / G62 — subordinate help text UNDER the input.** Appended ONLY
    // when `help_text` is `Some` — a `None` field adds no child, so a
    // help-less field's row is byte-identical to the pre-v0.2 shape (no
    // reserved empty row). Rendered smaller ([`HELP_TEXT_FONT_SIZE`]) +
    // subdued ink (the theme's `on_background_muted`) so it reads as
    // subordinate to the input, and placed BEFORE the per-field error `Text`
    // below — the persistent help line stacks above the validation error,
    // which appears under it on a failed `validate` (the two coexist; the
    // stacking is pinned by the K12 witness + the `wire_label_edges` rustdoc).
    // The mount descriptor plans this optional child once; both construction
    // and AX wiring consume that same decision.
    if mount.has_help() {
        let help = field
            .help_text
            .as_ref()
            .expect("the field mount planned its help child");
        col = col.child(
            // Card `w3-21`: the `help_style` part's size and ink as
            // DECLARATIONS the line resolves at its own node; the stock ink is
            // the muted one.
            text(help.clone()).semantic_label(
                openapp_style::TypeStep::Caption,
                help_style.clone(),
                Some(openapp_style::ColorRole::OnBackgroundMuted.into()),
            ),
        );
    }

    // Per-field error text. A `derived` signal computes the error message when
    // the latest `last_error` targets THIS field's position;
    // otherwise empty. Empty-string `Text` widgets render zero pixels, so the
    // dialog stays compact while validation is clean. The derived signal
    // subscribes to `last_error` (read via `.get()`), so a fresh Apply that
    // flips the error re-runs the derivation and the next paint frame shows the
    // new message.
    // w5-159: matched by POSITION (`target`), never by the display label.
    let last_error_for_derived = last_error.clone();
    let target = mount.target();
    let error_text_signal = derived(move || match last_error_for_derived.get() {
        Some(err) if err.target == target => err.message,
        _ => String::new(),
    });
    mount.validation(error_text_signal.clone());
    col = col.child(text(error_text_signal));
    (col, mount)
}

/// Wire an `(apply, cancel)` pair to the dialog's two bodies.
fn subscribe_actions(
    apply: &Button,
    cancel: &Button,
    apply_action: &Rc<dyn Fn()>,
    cancel_action: &Rc<dyn Fn()>,
) -> Vec<EventSubscription> {
    let on_apply = Rc::clone(apply_action);
    let on_cancel = Rc::clone(cancel_action);
    vec![
        apply
            .clicked()
            .subscribe(move |_ev: &ClickEvent| on_apply()),
        cancel
            .clicked()
            .subscribe(move |_ev: &ClickEvent| on_cancel()),
    ]
}

/// THE FormDialog action row: `[ flex spacer ][ Cancel ][ Apply ]`.
///
/// **Not as separate `Column` children:**
///
/// ```ignore
/// wrapper = wrapper.child(apply_button).child(cancel_button);
/// ```
///
/// Column lays children vertically, so Apply would land at row N and
/// Cancel at row N+1 (`Apply.center.y < Cancel.center.y`).
///
/// Instead both buttons sit in a `Row` with a LEADING
/// [`spacer`] that consumes the leftover main-axis space, pushing
/// the pair to the right edge of the row's content rect. Cancel
/// before Apply in the child list per HIG (Cancel left of the
/// primary action). The result:
///
///   `[ flex spacer ][ Cancel ][ 8px ][ Apply ]`
///
/// - `Apply.center.x > Cancel.center.x`  — Apply right of Cancel
/// - `Apply.center.y == Cancel.center.y` — same vertical baseline
/// - Right-aligned at the wrapper's content-rect right edge
///
/// Cancel-then-Apply declaration order is load-bearing
/// — swapping the order would render Apply left of Cancel, which
/// violates the HIG.
fn form_action_row(cancel: Button, apply: Button) -> crate::row::Row {
    row()
        .gap(openapp_style::SpacingStep::Md)
        // ── P4.15.18-d (ruling #22(c)) — the action Row opts into
        //    cross-fill. ───────────────────────────────────────────────
        //
        // This explicit `.align_self(Stretch)` makes the action Row span
        // the wrapper's content width so its leading flex-spacer reclaims
        // its main-axis role and the `[ spacer ][ Cancel ][ 8px ][ Apply ]`
        // pair right-aligns at the content-rect right edge (P3.5.5).
        // Pre-14-a the old per-container driver cross-filled the action Row
        // here; the bridge retirement dropped it (`Apply.right` collapsed
        // 480 → 272), and this explicit stretch restored it.
        //
        // sizing-ssot-33 (S3): the `-31` bare-`column()` cross-default
        // flipped Start → Stretch, so the wrapper (`column().gap(8.0)` at
        // the top of this fn) now defaults ALL its children to cross-fill —
        // the per-field inputs read full-width (the intended C4 outcome;
        // labels are `text` leaves that stay left-anchored, no smear) and
        // this `.align_self(Stretch)` is now REDUNDANT-but-kept (harmless:
        // it documents the right-align intent and pins the detached path).
        // Framedump-verified unregressed: 02_form_dialog.png (buttons
        // right-aligned at normal height, fields full-width) — session
        // scratchpad/ssot33.
        .align_self(SelfAlign::Stretch)
        .child(spacer())
        .child(cancel)
        .child(apply)
}

/// Build the shared two-way bound text editor; the editor owns binding effects
/// and history. The dialog retains only its reset/preparation handle.
fn text_field_for_signal(
    value: SignalBinding<String>,
    placeholder: Option<MaybeSignal<String>>,
    password: bool,
) -> (
    impl Widget,
    TextFieldHandle<EditHistory<openapp_text::GapBuffer>>,
) {
    let mut builder = crate::text_field_bound(value).password(password);
    if let Some(placeholder) = placeholder {
        builder = builder.placeholder(placeholder);
    }
    let handle = builder.handle();
    (builder.build(), handle)
}

/// Build the optional numeric control for a [`FormFieldKind::Number`] field.
/// Supplied inverted bounds are swapped; omitted bounds retain NumberField's
/// open range and missing step uses a unit step. Only supplied bounds are
/// declared, so stepping an absent unbounded value still establishes zero.
///
/// NumberField's constructor is unbounded by default, and the form forwards
/// the same binding.
fn number_field_for_kind(
    value: NumberBinding<f64>,
    min: Option<f64>,
    max: Option<f64>,
    step: Option<f64>,
) -> NumberField<f64> {
    // Normalize the bound pair: an absent bound opens to the type sentinel
    // for comparison only; declare only supplied bounds. An inverted
    // caller-supplied pair is swapped so `min <= max` always holds — never
    // forward an incoherent `[hi, lo]` clamp (number_partial_bound-1).
    let mut lo = min.unwrap_or(f64::MIN);
    let mut hi = max.unwrap_or(f64::MAX);
    if lo > hi {
        std::mem::swap(&mut lo, &mut hi);
    }
    // A bare field (step None) gets a sane unit step so its steppers move the
    // value.
    let s = step.unwrap_or(1.0);
    let mut field = NumberField::new(value).step(s);
    if min.is_some() {
        field = field.min(lo);
    }
    if max.is_some() {
        field = field.max(hi);
    }
    field
}

/// Build the `Combobox<String>` for a [`FormFieldKind::Select`] field.
///
/// `Combobox::new`'s first argument IS the bound selection-text
/// `Signal<String>`, which the combobox stores as its internal `text` signal
/// (`combobox.rs:541/:548`) — so `text` and `selected` are the SAME signal and
/// the binding is already two-way: every pick path
/// (`combobox.rs:217/:231/:367`) writes the chosen label back through
/// `selected` via the combobox's own `self.text.set(..)`. The
/// `.option_label` closure renders each `String` option verbatim (the
/// combobox's default label closure returns the empty string).
///
/// **No select write-back.** An earlier
/// shape wrote the pick back from a (since-retired) select callback, but because the
/// combobox already round-trips the pick through the shared `selected`/`text`
/// signal, that closure wrote the SAME signal a SECOND time per pick — a dead,
/// redundant write. With the identity `option_label` here the two writes agreed
/// so the final value was correct, but the redundant leg was a maintenance
/// hazard: trusting it as load-bearing could mask a removal of the combobox's
/// own write, and a future non-identity `option_label` would produce a
/// divergent double-write (the raw option vs. its label). The leg is dropped;
/// the binding round-trips correctly through `selected` alone.
///
/// The widget is self-managing: it reads its own `is_open` / `text` /
/// `options` signals in its own layout/paint (no reactive-swap node).
fn select_combobox_for_kind(
    selected: SignalBinding<String>,
    options: openapp_signals::ReadSignal<Vec<String>>,
) -> Combobox<String> {
    Combobox::new(selected)
        .options(options)
        .option_label(|s: &String| s.clone())
}

// `ModalDialog` is referenced by `FormDialog`'s doc comments — keep
// the import alive at module scope so rustdoc resolves the link.
#[allow(dead_code)]
fn _modal_dialog_doc_anchor(m: ModalDialog) -> ModalDialog {
    m
}

#[cfg(test)]
mod direct_region_contract {
    use super::*;
    struct Empty;
    impl FormFields for Empty {
        type Values = ();
        fn fields(&self) -> Vec<FormField> {
            vec![]
        }
        fn values(&self) {}
        fn validate(&self) -> Result<(), FormError> {
            Ok(())
        }
    }
    fn bounds(w: f32, h: f32) -> Rect {
        Rect {
            origin: Point::new(17.0, 23.0),
            size: Size {
                width: w,
                height: h,
            },
        }
    }
    fn inside(parent: Rect, child: Rect) {
        assert!(child.origin.x >= parent.origin.x && child.origin.y >= parent.origin.y);
        assert!(child.size.width >= 0.0 && child.size.height >= 0.0);
        assert!(child.origin.x + child.size.width <= parent.origin.x + parent.size.width + 0.001);
        assert!(child.origin.y + child.size.height <= parent.origin.y + parent.size.height + 0.001);
    }

    #[test]
    fn direct_region_form_default() {
        let b = bounds(200.0, 100.0);
        let c = FormDialog::<Empty>::inner_rect_of(
            b,
            &openapp_widget::SurfaceChrome::default(),
            openapp_style::defaults::form_dialog_inset(&openapp_style::SpacingScale::baseline()),
            &openapp_style::SpacingScale::baseline(),
        );
        assert_eq!(c.origin, Point::new(25.0, 31.0));
        assert_eq!(
            c.size,
            Size {
                width: 184.0,
                height: 84.0
            }
        );
        inside(b, c);
    }
    #[test]
    fn direct_region_form_tiny() {
        for n in [0.0, 1.0, 8.0, 16.0] {
            let b = bounds(n, n);
            inside(
                b,
                FormDialog::<Empty>::inner_rect_of(
                    b,
                    &openapp_widget::SurfaceChrome::default(),
                    openapp_style::defaults::form_dialog_inset(
                        &openapp_style::SpacingScale::baseline(),
                    ),
                    &openapp_style::SpacingScale::baseline(),
                ),
            );
        }
    }
}
