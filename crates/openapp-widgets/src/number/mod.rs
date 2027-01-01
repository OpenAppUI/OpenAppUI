//! [`NumberField<T: Number>`] — a text field that edits a typed number.
//!
//! The widget hosts a [`Signal<Option<T>>`] bound to the
//! caller; on every commit-trigger (Enter, blur, stepper click,
//! scroll wheel) it parses the visible text via [`Number::parse`],
//! clamps to `[min, max]`, and writes back through the signal.
//!
//! ## TextField substrate
//!
//! NumberField hosts a `TextField` bound to a derived
//! `Signal<String>` for IME-aware free-text entry. The substrate
//! adopts the FindBar embed seam: the child
//! `TextField<EditHistory<openapp_text::GapBuffer>>` is built at `register_children`
//! time from the FINAL builder config and drained into the arena via
//! `insert_dyn` (whose pre-insert hook fires `register_text_model` →
//! live `Caret` + IME); `Widget::children` exposes the minted id so
//! focus / hit-testing / the connected solve reach it. Placement is
//! the `StructuralContainer` + [`openapp_widget::Widget::
//! structural_placement`] pair (the DisclosureGroup/Toolbar idiom):
//! the field's own node keeps the 120×28 intrinsic; the child is
//! stamped absolutely into the text region left of the steppers.
//!
//! On commit (the embedded field's Enter submit hook, blur via a
//! `has_focus_signal` watcher effect, stepper click, scroll) the
//! visible text parses via [`Number::parse`] with the configured
//! locale, clamps to `[min, max]`, and writes back through the bound
//! `Signal<Option<T>>`; **on parse failure the text reverts to the retained
//! `last_valid` string**. A `root_effect` bridges external
//! `Signal<Option<T>>` writes back into the derived text signal.
//!
//! **Degenerate-harness fallback.** An arena wired to the
//! `NoopTextModelRegistry` (no `openapp-text` factory installed —
//! `openapp-widget`'s own tests and bare paint harnesses) cannot host
//! a real text model (`TextModelToken(0)` panics in
//! `register_text_model`), so `register_children` skips the embed and
//! the widget keeps its pre-substrate LEAF render path: `paint()`
//! draws the formatted value directly and the scroll/stepper/Enter
//! handlers drive the bound `Signal<Option<T>>` — stepping and scrolling
//! behave the same in both modes.
//!
//! ## `Animated<f32>` shake track
//!
//! NumberField consumes the framework animation system for the "brief
//! shake animation on out-of-range clamp": a
//! lazily-minted `Animated<f32>` PROGRESS track (0 → 1 over the
//! `ErrorShake` motion role's length — 300 ms stock —
//! launched by `trigger_shake` on a clamp-moved
//! commit) mapped to a damped-sinusoid x displacement by
//! `shake_offset_curve`. The paint body reads the track with a
//! subscribing `.get()` so every animation tick marks the field
//! paint-dirty (the value-signal paint-subscription idiom). The track's
//! inner `Signal<f32>` cell is minted under a widget-owned disposable
//! [`SignalScope`] (the Toast/CrossFade leak-class idiom).
//!
//! ## Theme cascade
//!
//! `NumberField::paint` reads `ctx.theme.*` per paint. The
//! background + text color are sourced from the cascaded theme; the
//! stepper button regions inherit the surrounding theme background
//! via subtraction (no hardcoded colors).

mod input_policy;
mod number_trait;
pub use input_policy::{NumberInputError, NumberInputErrorKind, NumberInputPolicy};

pub use number_trait::Number;

// C8b (p5i18n-16): the numeric `Locale` carrier is now the geo-homed BCP-47
// type (owned + behavior-driven by `openapp-i18n`), re-exported here for the
// `openapp_widgets::Locale` path that `NumberField::locale(..)` + the umbrella
// `openapp::Locale` reach. SAME `DefId` as `openapp_geo::Locale` — a same-item
// re-export, NOT a distinct enum (the retired stand-in is gone).
pub use openapp_geo::Locale;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::space::Rect;
use openapp_geo::{Alignment, Size, WidgetId};
use openapp_paint::{Paint, ParagraphPlacement as _, TextBox};

// Shake-on-clamp (WIDGETS.md §34 L1376): the framework animation system.
// `animated()` mints the `Animated<f32>` progress track; `SignalScope` owns
// the track's inner `Signal<f32>` cell so it is swept with the widget (the
// Toast `ActiveToast::new` / CrossFade `track_scope` leak-class idiom).
use openapp_signals::SignalScope;

// `Key` for the Enter commit-trigger arm in `Widget::handle` (C67 /
// WIDGETS.md §34 L1376). Sourced from `openapp_platform` per the controls-
// family idiom (combobox.rs / text_field.rs / menu_widget.rs).
use openapp_platform::{Key, MouseButton};

// `root_effect` + `EffectHandle` (§34 substrate): the blur-commit watcher
// and the bound value → text bridge are minted at `register_children` time
// (a transient build scope may be ambient — the `text_field_bound`
// rationale), homed in the never-swept default scope, and DISPOSED by the
// widget-owned handles when the field drops.
use openapp_signals::{guarded_root_effect, EffectHandle, Event, Signal, SignalBinding};

use openapp_signals::ReadSignal;

// `EditHistory` — the undoable `TextModel` the embedded substrate field
// hosts (the FindBar p6-7-20 embed shape; `text_field_bound` seeds it from
// the derived text signal).
use openapp_text::EditHistory;

use openapp_widget::{
    motion_animated, Accessible, Animated, EventCtx, EventResult, MaybeSignal, PaintCtx,
    Renderable, StructuralChildPlacement, StructuralPlacement, UiEvent, Widget, WidgetArena,
};

use crate::text_field::text_field_bound;

// Chrome colors are DERIVED from the theme tokens (design pass B9):
// `openapp_style::defaults::{neutral_fill, hairline}` + the ink pole at the
// alphas declared beside the stepper geometry — no `NUMBER_FIELD_*` constants.

// ─────────────────────────────────────────────────────────────────────
// Shake-on-clamp animation (WIDGETS.md §34 L1376)
// ─────────────────────────────────────────────────────────────────────

/// Peak horizontal shake displacement (logical px). Small enough to
/// stay inside the field's 8px text inset, so the shaken value never
/// clips against the stepper cluster or the field border.
const SHAKE_AMPLITUDE: f32 = 4.0;

/// Number of full sinusoid oscillations across the shake.
const SHAKE_CYCLES: f32 = 3.0;

/// Damped-sinusoid displacement for shake progress `t ∈ [0, 1]`:
/// a `SHAKE_CYCLES`-cycle sine under a linearly-decaying envelope.
/// `0.0` at rest (`t >= 1.0` — the settled animation) and at launch
/// (`sin 0`), symmetric about the resting x. The `Animated<f32>` track
/// carries the PROGRESS scalar; this pure curve maps progress → offset
/// so the envelope/damping shape is unit-testable without ticking a
/// registry.
fn shake_offset_curve(t: f32) -> f32 {
    if !(0.0..1.0).contains(&t) {
        return 0.0;
    }
    SHAKE_AMPLITUDE * (1.0 - t) * (t * SHAKE_CYCLES * std::f32::consts::TAU).sin()
}

/// The lazily-minted shake animation state.
///
/// Field ORDER is load-bearing (the Toast `ActiveToast` idiom,
/// `toast.rs:634-642`): `anim` is declared BEFORE `scope` so the
/// `Animated<f32>`'s `Drop` deregisters its animation-registry tickable
/// before `scope`'s `SignalScope::drop` sweeps the underlying
/// `Signal<f32>` cell — nothing holds a handle to the freed cell at
/// sweep time.
struct ShakeAnim {
    /// Shake PROGRESS track: `0.0` (launch) → `1.0` (settled). The
    /// displacement is derived per-read via [`shake_offset_curve`].
    anim: Animated<f32>,
    /// Owns the `anim`'s inner `Signal<f32>` cell (minted via
    /// `scope.run(..)`) so the cell is swept when this widget drops
    /// instead of leaking into the long-lived per-window runtime scope
    /// (the TOAST-LEAK bug #4 / CrossFade `track_scope` leak class — a
    /// signal cell is reclaimed ONLY by its owning `SignalScope`'s
    /// drop; dropping an `Animated` only deregisters the registry
    /// tickable).
    #[allow(dead_code)]
    scope: SignalScope,
}

// ─────────────────────────────────────────────────────────────────────
// CommitEngine — the shared commit core (§34 State Model)
// ─────────────────────────────────────────────────────────────────────

/// A number field's preparation for a containing form: its commit engine.
struct NumberPreparation<T: Number>(Rc<CommitEngine<T>>);
impl<T: Number> crate::PrepareEditor for NumberPreparation<T> {
    fn prepare(&self) -> Result<(), crate::EditorPreparationError> {
        let engine = &self.0;
        if engine.disabled() {
            return Err(crate::EditorPreparationError::Disabled);
        }
        if engine
            .display_handle
            .borrow()
            .as_ref()
            .is_some_and(|h| h.composition_range().is_some())
        {
            return Err(crate::EditorPreparationError::Composing);
        }
        if engine.rejected.borrow().is_some()
            && engine.text.peek() == *engine.last_valid.borrow()
            && *engine.rejected_display.borrow()
                == engine.display_handle.borrow().as_ref().map(|h| h.text())
        {
            return Err(crate::EditorPreparationError::Invalid);
        }
        // Only PENDING text is parsed: a field whose text is its last
        // committed spelling has nothing to commit, and re-parsing it
        // would overwrite a value the app wrote meanwhile.
        if engine.text.peek() != *engine.last_valid.borrow() {
            engine.commit_text(false);
        }
        if engine.rejected.borrow().is_some() || engine.input_error.peek().is_some() {
            Err(crate::EditorPreparationError::Invalid)
        } else {
            Ok(())
        }
    }
    fn cancel(&self) {
        let reset = &self.0;
        reset.rejected.borrow_mut().take();
        reset.input_error.set_if_changed(None);
        if let Some(handle) = reset.display_handle.borrow().as_ref() {
            handle.abort_composition();
        }
        let shown = reset.shown_text(
            reset.value.peek(),
            &reset.effective_locale(crate::format_locale::ReadMode::Untracked),
        );
        reset.project_text(shown.clone());
        *reset.last_valid.borrow_mut() = shown;
    }
}

/// The commit core every commit trigger converges on: the widget's
/// own scroll/stepper/Enter arms, the embedded TextField's Enter
/// submit hook, and the blur-commit watcher effect.
///
/// Lives behind an `Rc` on the widget so the substrate closures (which
/// outlive any `&self` borrow — they fire from the CHILD widget's
/// dispatch and from `root_effect` ticks) share the exact state the
/// widget's own handlers drive: bounds, locale, the retained
/// `last_valid` string, the shake track, and the user callbacks. The
/// `EffectHandle`s that keep those closures alive are owned by the
/// WIDGET (not this engine) — engine → handle → closure → engine would
/// be an `Rc` cycle.
///
/// Interior mutability shapes: `Cell` for the `Copy` config scalars
/// (builder writes / commit reads), `RefCell` for the callbacks + the
/// retained string + the shake slot.
struct CommitEngine<T: Number> {
    rejected: RefCell<Option<String>>,
    rejected_display: RefCell<Option<openapp_text::TextView>>,
    input_policy: RefCell<NumberInputPolicy<T>>,
    input_error: Signal<Option<String>>,
    binding_disabled: Option<ReadSignal<bool>>,
    display_handle: RefCell<Option<crate::TextFieldHandle<EditHistory<openapp_text::GapBuffer>>>>,
    /// Caller-owned bound value, seen as optional. Reads on paint; writes on
    /// commit-trigger (Enter, blur, stepper click, scroll). A required
    /// binding ([`NumberBinding`] from a `Signal<T>`) never reads `None` and
    /// ignores a `None` write.
    value: SignalBinding<Option<T>>,
    /// Whether the bound value is a plain number (`Signal<T>`): clearing the
    /// field restores the current value instead of writing "no value".
    required: bool,
    /// The derived `Signal<String>` — the text the embedded
    /// TextField two-way binds (via [`text_field_bound`]). Seeded from
    /// the formatted bound value at embed time; the bridge effect
    /// re-formats external `value` writes into it.
    text: Signal<String>,
    min: Cell<Option<T>>,
    origin: Cell<Option<T>>,
    max: Cell<T>,
    step: Cell<T>,
    precision: Cell<Option<u8>>,
    /// The per-field locale OVERRIDE cell. Authoritative ONLY when
    /// `locale_explicit` is set (an explicit [`NumberField::locale`] call);
    /// otherwise it holds the frozen en-US fallback used when no
    /// [`openapp_i18n::LocaleService`] is installed. See
    /// [`Self::effective_locale`].
    locale: RefCell<Locale>,
    /// `true` once the caller pins a locale via [`NumberField::locale`]. An
    /// explicit override is STATIC — it does not track the process-global
    /// reactive locale signal. `false` (the default) makes the field
    /// LOCALE-REACTIVE: it resolves format/parse from
    /// [`openapp_i18n::format_locale_signal`] so an app-wide
    /// `LocaleService::set_locale` reaches a default-locale field.
    locale_explicit: Cell<bool>,
    is_disabled: RefCell<MaybeSignal<bool>>,
    /// **ONE-SHOT: a commit "apply"** — Enter (leaf path or embedded field)
    /// or blur of the embedded field — fired with the post-clamp value.
    /// A lazily-minted `Event<Option<T>>`; minted by
    /// [`NumberField::submitted`].
    submitted: crate::lazy_event::LazyEvent<Option<T>>,
    enter_submitted: crate::lazy_event::LazyEvent<Option<T>>,
    /// The last string that successfully parsed (or was
    /// formatted from a successful commit / external write). The
    /// parse-failure revert target.
    last_valid: RefCell<String>,
    /// The value the text was last derived from or committed as: what the
    /// value→text bridge compares a new read against. A commit records its
    /// own write here, so a subscriber that resets the binding in the same
    /// flush (a one-shot request field) is still seen as a change.
    bridged: Cell<Option<Option<T>>>,
    /// Out-of-range clamp shake. Lazily minted
    /// on the first clamp-moved commit ([`Self::trigger_shake`]); the
    /// same track is re-launched for subsequent shakes. `None` until a
    /// commit actually clamps.
    shake: RefCell<Option<ShakeAnim>>,
    /// The motion scale of the cascade this widget sits in,
    /// stamped on the layout pass; its transitions read their role from it
    /// (`openapp_style::defaults::motion`). Reduce motion arrives as the
    /// `instant` scale.
    motion: std::cell::Cell<openapp_style::MotionScale>,
    /// `true` while the embedded field has focus: the field
    /// shows the number UNGROUPED while it is being edited and grouped at
    /// rest (the ruled policy, on the one formatter).
    editing: Cell<bool>,
}

impl<T: Number> CommitEngine<T> {
    /// The text the field shows for `value`: grouped at rest, ungrouped while
    /// it is being edited.
    fn shown_text(&self, value: Option<T>, locale: &Locale) -> String {
        value
            .map(|value| {
                self.input_policy.borrow().format(
                    value,
                    locale,
                    self.precision.get(),
                    !self.editing.get(),
                )
            })
            .unwrap_or_default()
    }
    fn lower_bound(&self) -> T {
        self.min.get().unwrap_or(T::MIN)
    }
    fn declared_origin(&self) -> T {
        self.origin
            .get()
            .or(self.min.get())
            .unwrap_or_else(|| T::from_f64(0.0))
            .clamp_to(self.lower_bound(), self.max.get())
    }

    fn disabled(&self) -> bool {
        self.is_disabled.borrow().get()
            || self
                .binding_disabled
                .as_ref()
                .is_some_and(|disabled| disabled.get())
    }

    /// **Resolve the ACTIVE format/parse locale.**
    ///
    /// - An EXPLICIT `.locale(l)` override (`locale_explicit == true`) is
    ///   authoritative and STATIC: it returns the pinned cell and never reads
    ///   the reactive signal.
    /// - Otherwise the field is LOCALE-REACTIVE: it resolves from the
    ///   process-global [`openapp_i18n::format_locale_signal`], so a live
    ///   `LocaleService::set_locale` reaches the default-locale field. When no
    ///   service is installed it degrades to the frozen en-US cell.
    ///
    /// `subscribe` selects the reactivity edge for the REACTIVE case:
    /// `true` (a `.get()`) records a dependency so a live switch marks the
    /// reader (the leaf-render paint body) dirty; `false` (a `.peek()`) is a
    /// point read for the value-render / commit-time resolution the mid-edit
    /// doctrine pins (an in-progress edit is parsed under the commit-time
    /// locale — never an eager reformat that would clobber a half-typed entry
    /// on a locale flip). At REST the display follows a live switch through the
    /// format-locale bridge.
    fn effective_locale(&self, mode: crate::format_locale::ReadMode) -> Locale {
        let explicit = self
            .locale_explicit
            .get()
            .then(|| self.locale.borrow().clone());
        crate::format_locale::resolve(explicit.as_ref(), || self.locale.borrow().clone(), mode)
    }

    /// Format the CURRENT bound value with the effective locale +
    /// precision (non-subscribing — the value-render/commit-time resolution).
    fn format_current(&self) -> String {
        self.shown_text(
            self.value.peek(),
            &self.effective_locale(crate::format_locale::ReadMode::Untracked),
        )
    }

    // All numeric commit paths honor guarded session bindings. A rejected write
    // must not emit a successful submission or display a value never applied.
    fn apply_value(&self, next: Option<T>) -> bool {
        self.value.set_if_changed(next);
        if !same_optional(next, self.value.peek()) {
            self.input_error.set_if_changed(Some(
                crate::bundled_i18n::tr!("number-field-edit-not-applied").into_owned(),
            ));
            return false;
        }
        self.bridged.set(Some(next));
        self.rejected.borrow_mut().take();
        self.input_error.set_if_changed(None);
        true
    }

    /// **C67 — the value-side commit** (Enter on the leaf path /
    /// callers of [`NumberField::commit`]): re-clamp the bound value to
    /// `[min, max]`, write back ONLY when the clamp
    /// moved it (with the shake), then fire `submitted`.
    fn commit_value(&self, enter: bool) {
        if self.disabled() {
            return;
        }
        let current = self.value.peek();
        let clamped = current.map(|value| value.clamp_to(self.lower_bound(), self.max.get()));
        if !same_optional(clamped, current) {
            self.trigger_shake();
        }
        if !self.apply_value(clamped) {
            return;
        }
        self.submitted.fire(clamped);
        if enter {
            self.enter_submitted.fire(clamped);
        }
    }

    /// **The text-side commit** (the substrate's Enter
    /// submit hook + the blur watcher): parse the derived text with the
    /// configured locale; on success clamp (shaking when the clamp
    /// moves an out-of-range typed value), write the bound `Signal<Option<T>>`,
    /// and re-format the text CANONICALLY (also refreshing
    /// `last_valid`); **on parse failure revert the text to the
    /// retained `last_valid` string** and fire nothing.
    fn project_text(&self, text: String) {
        if let Some(handle) = self.display_handle.borrow().as_ref() {
            handle.project_display_text(&text);
        }
        self.text.set_if_changed(text);
    }

    fn commit_text(&self, enter: bool) {
        if self.disabled() {
            return;
        }
        let raw = self.text.peek();
        // Text nobody edited stands for the bound value, digits the field
        // does not show included: parsing it would round the value.
        let untouched = self.input_error.peek().is_none() && raw == *self.last_valid.borrow();
        self.rejected.borrow_mut().take();
        self.input_error.set_if_changed(None);
        if raw.trim().is_empty() && self.required {
            // An untouched mixed selection has no uniform spelling. Merely
            // leaving it is a no-op, not a missing required value.
            if self.value.peek().is_none() && self.last_valid.borrow().is_empty() {
                return;
            }
            *self.rejected.borrow_mut() = Some(raw.clone());
            if self.input_policy.borrow().retains_invalid() {
                self.input_error.set_if_changed(Some(
                    crate::bundled_i18n::tr!("number-field-value-required").into_owned(),
                ));
                self.trigger_shake();
                return;
            }
            // A plain number has no "no value": an emptied field shows the
            // bound value again and fires nothing (the parse-failure rule).
            let shown = self.shown_text(
                self.value.peek(),
                &self.effective_locale(crate::format_locale::ReadMode::Untracked),
            );
            self.project_text(shown.clone());
            *self.last_valid.borrow_mut() = shown;
            *self.rejected_display.borrow_mut() =
                self.display_handle.borrow().as_ref().map(|h| h.text());
            return;
        }
        if raw.trim().is_empty() {
            if !self.apply_value(None) {
                return;
            }
            self.project_text(String::new());
            self.last_valid.borrow_mut().clear();
            self.submitted.fire(None);
            if enter {
                self.enter_submitted.fire(None);
            }
            return;
        }
        // Card nw11 — resolve the locale ONCE at commit time (the mid-edit
        // doctrine: an in-progress edit is parsed under the COMMIT-TIME
        // locale, and the canonical re-format below must use the SAME locale
        // so a live switch cannot split parse and reformat).
        let locale = self.effective_locale(crate::format_locale::ReadMode::Untracked);
        let parsed = match self.value.peek().filter(|_| untouched) {
            Some(value) => Ok(value),
            None => self.input_policy.borrow().parse(&raw, &locale),
        };
        match parsed {
            Ok(parsed) => {
                let clamped = parsed.clamp_to(self.lower_bound(), self.max.get());
                if !same_value(&clamped, &parsed) {
                    // The user TYPED an out-of-range value: clamp on
                    // commit with the brief shake (§34 L1376).
                    self.trigger_shake();
                }
                if !self.apply_value(Some(clamped)) {
                    return;
                }
                // Canonical re-format + last-valid retention. Runs even
                // when the VALUE didn't move so a non-canonical spelling
                // of the current value ("007", trailing separators)
                // normalizes on commit.
                let canonical = self.shown_text(Some(clamped), &locale);
                if self.text.peek() != canonical {
                    self.project_text(canonical.clone());
                }
                *self.last_valid.borrow_mut() = canonical;
                self.submitted.fire(Some(clamped));
                if enter {
                    self.enter_submitted.fire(Some(clamped));
                }
            }
            Err(error) => {
                *self.rejected.borrow_mut() = Some(raw);
                self.input_error
                    .set_if_changed(Some(error.message().to_owned()));
                // The field's own sign of a refused spelling: the error
                // shake, as for a typed value the bounds clamp.
                self.trigger_shake();
                if !self.input_policy.borrow().retains_invalid() {
                    let last_valid = self.last_valid.borrow().clone();
                    self.project_text(last_valid);
                    *self.rejected_display.borrow_mut() =
                        self.display_handle.borrow().as_ref().map(|h| h.text());
                }
            }
        }
    }

    /// One scroll-tick (see
    /// [`NumberField::apply_scroll_tick`] for the sign convention).
    fn scroll_tick(&self, dy: f32) {
        if self.disabled() {
            return;
        }
        if dy == 0.0 {
            return;
        }
        self.step_value(dy > 0.0);
    }
    /// Increment a present number, or establish the declared origin.
    fn step_up(&self) {
        if !self.disabled() {
            self.step_value(true);
        }
    }
    /// Decrement a present number, or establish the declared origin.
    fn step_down(&self) {
        if !self.disabled() {
            self.step_value(false);
        }
    }
    /// Commit what is being typed, so a step starts from the number on screen.
    fn commit_typed_text(&self) {
        if self.text.peek() != *self.last_valid.borrow() {
            self.commit_text(false);
        }
    }
    fn refresh_valid_text(&self) {
        self.input_error.set_if_changed(None);
        let text = self.format_current();
        self.project_text(text.clone());
        *self.last_valid.borrow_mut() = text;
    }
    fn step_value(&self, up: bool) {
        let current = self.value.peek();
        let next = current
            .map_or_else(
                || self.declared_origin(),
                |value| {
                    if up {
                        value.step_by(self.step.get())
                    } else {
                        self.compute_step_down(value)
                    }
                },
            )
            .clamp_to(self.lower_bound(), self.max.get());
        if self.apply_value(Some(next)) {
            self.refresh_valid_text();
        }
    }
    /// Set a present value from an accessibility action.
    fn set_from_f64(&self, value: f64) {
        if self.disabled() {
            return;
        }
        let next = T::from_f64(value).clamp_to(self.lower_bound(), self.max.get());
        if self.apply_value(Some(next)) {
            self.refresh_valid_text();
        }
    }

    /// Down-step: a real saturating decrement by `step`
    /// ([`Number::step_down_by`]), not a snap to the minimum. The
    /// caller clamps the result to `[min, max]`, so an unbounded-min
    /// field steps down by one `step` (50 → 49) instead of collapsing to
    /// the type minimum (which the [`Number::MIN`] default would have
    /// made catastrophic). Integer impls saturate at the type minimum on
    /// underflow; float impls underflow to `-∞` (then clamp).
    fn compute_step_down(&self, current: T) -> T {
        current.step_down_by(self.step.get())
    }

    /// **The out-of-range clamp shake.** Launch
    /// (or re-launch) the brief damped horizontal shake. The
    /// `Animated<f32>` progress track is minted lazily on the first
    /// clamp inside its own disposable [`SignalScope`] (the Toast
    /// `ActiveToast::new` leak-class idiom) and re-used for every
    /// subsequent shake via `snap_to(0.0)` + `animate_to(1.0)` (the
    /// re-launch shape `Animated::animate_to` documents).
    ///
    /// Reduce-motion: the theme's `instant` motion scale gives the
    /// `ErrorShake` role a zero length, so the track snaps to the settled
    /// target, where [`shake_offset_curve`] reads `0.0` — no motion is
    /// rendered.
    fn trigger_shake(&self) {
        let mut slot = self.shake.borrow_mut();
        let shake = slot.get_or_insert_with(|| {
            let scope = SignalScope::new();
            // Rest value 1.0 = "settled" (zero displacement per
            // `shake_offset_curve`), so a freshly-minted, never-shaken
            // track also reads as no offset.
            let anim = scope.run(|| motion_animated::<f32>(1.0));
            ShakeAnim { anim, scope }
        });
        shake.anim.snap_to(0.0);
        shake.anim.animate_to_with(
            1.0,
            openapp_style::defaults::motion(
                &self.motion.get(),
                openapp_style::defaults::MotionRole::ErrorShake,
            ),
        );
    }

    /// Current horizontal shake displacement (logical px), `0.0` when
    /// no shake is in flight. Reads the progress track with a
    /// SUBSCRIBING `.get()` — the caller (`paint` on the leaf path,
    /// `structural_placement` on the substrate path) is thereby
    /// re-run on every animation tick, so the oscillation renders
    /// frame-by-frame.
    fn shake_offset_x(&self) -> f32 {
        let slot = self.shake.borrow();
        match slot.as_ref() {
            Some(shake) => shake_offset_curve(shake.anim.value_signal().get()),
            None => 0.0,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
struct StepperGeometry {
    rects: (
        Rect<openapp_geo::space::Visual>,
        Rect<openapp_geo::space::Visual>,
        Rect<openapp_geo::space::Visual>,
    ),
    stepper_insets: openapp_geo::BoxInsets,
}

fn stepper_geometry(
    size: Size,
    style: &openapp_style::ComputedStyle,
    direction: openapp_geo::LayoutDirection,
    slots: &openapp_style::StyleSlots<openapp_style::StyleProps>,
    stepper: &openapp_widget::SurfaceChrome,
) -> StepperGeometry {
    let insets = crate::field_chrome::box_insets(slots, &style.spacing);
    let content = insets.content_rect(Rect::<openapp_geo::space::Local>::new(
        0.0,
        0.0,
        size.width,
        size.height,
    ));
    let (cluster, _, _) = stepper_rects(content);
    let cluster = direction.visual(content, cluster);
    let stepper_insets = stepper.box_insets(
        openapp_geo::Insets::ZERO,
        openapp_style::Border::NONE,
        &style.spacing,
    );
    let interior = stepper_insets.content_rect(cluster);
    let (up, down) =
        interior.split_edge(openapp_geo::RectEdge::Top, interior.size.height * 0.5, 0.0);
    StepperGeometry {
        rects: (cluster, up, down),
        stepper_insets,
    }
}

/// Numeric input widget bound to a caller-supplied value ([`NumberBinding`]):
/// a plain `Signal<T>` (a number the field always has) or a
/// `Signal<Option<T>>` (a number the user may clear).
///
/// See the [`crate::number`] module documentation for how the field embeds
/// a `TextField`.
///
/// # Examples
///
/// ```ignore
/// use openapp::{number_field, Signal};
///
/// let count = Signal::new(0_i32);
/// let _w = number_field(count.clone())
///     .min(0).max(100).step(1)
///     .show_steppers(true);
/// ```
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct NumberField<T: Number> {
    /// The accessibility declaration (`Accessible`: hidden,
    /// name, role), read once at insert.
    ax: openapp_widget::AxDecl,
    length_context: crate::typography::LengthContext,
    /// The closed-field row around the hosted field's line
    /// box (`field_chrome::trigger_row`), stamped wherever a cascade reaches
    /// the measure (`layout_style_resolved`, `measure_context`, `layout`);
    /// [`Self::intrinsic_size`] reads it.
    row: Cell<f32>,
    stepper_style: Rc<openapp_widget::SurfaceChrome>,
    /// **The field box's style slots**:
    /// fill, border, radius, shadow, padding and the focus / disabled rungs,
    /// resolved over [`openapp_style::defaults::text_field_slots`] (the text
    /// family) by the one field chrome.
    slots: openapp_style::StyleSlots<openapp_style::StyleProps>,
    /// The field box's retained shadow / ring reach (the next frame's damage).
    effects: openapp_widget::SurfacePaintState,
    sizing: openapp_widget::LayoutStyle,
    /// The shared commit core: bound value, derived text signal,
    /// bounds/locale config, `last_valid` retention, shake track, user
    /// callbacks. `Rc`-shared with the embedded TextField's Enter
    /// submit hook and the blur-commit / value-bridge effects.
    engine: Rc<CommitEngine<T>>,
    placeholder: MaybeSignal<String>,
    show_steppers: bool,
    scroll_to_step: bool,

    /// Read-only access to the runtime-owned committed bounds.
    geometry_bounds: openapp_widget::GeometryBounds,
    stepper_geometry: Rc<openapp_widget::PreparedGeometry<StepperGeometry>>,
    #[cfg(any(test, feature = "__test-support"))]
    geometry_evaluations: Rc<Cell<u64>>,
    /// **The embedded TextField's arena id.** `None`
    /// until [`openapp_widget::Widget::register_children`] drains the
    /// built field into the arena (and `None` FOREVER in a
    /// noop-registry harness — the leaf fallback discriminator every
    /// mode-dependent hook reads: `children` / `paint`'s text branch /
    /// `taffy_style_contribution` / `structural_placement` /
    /// `is_focusable`).
    field_id: Cell<Option<WidgetId>>,
    /// This node's pseudo-state bits as a signal (the arena's
    /// `pseudo_state_source`, taken at mount). Paint reads through it so a
    /// `FOCUS_WITHIN` flip — the embedded field gaining / losing focus, which
    /// the runtime marks nothing dirty for — repaints the chrome. `None`
    /// until mounted (paint then reads the arena directly).
    node_states: openapp_widget::MountBound<openapp_widget::PseudoBits>,
    /// The stepper half under the pointer (`Some(true)` = up, `Some(false)` =
    /// down), tracked by the `MouseMove` arm off the SAME `stepper_rects`
    /// geometry the click arm hit-tests (the SegmentedControl idiom). Drives
    /// the per-HALF hover/pressed wash — hovering the stepper must not shade
    /// the whole field (the Support-Desk finding).
    hovered_stepper: Signal<Option<bool>>,
    /// Owns the substrate's `root_effect` handles (the blur-commit
    /// watcher + the `Signal<Option<T>>` → text bridge) so both are DISPOSED
    /// when this widget drops. Held on the WIDGET, not the engine —
    /// the closures hold `Rc<CommitEngine>`, so engine-side ownership
    /// would be an `Rc` cycle (see the `CommitEngine` rustdoc).
    binding_effects: RefCell<Vec<EffectHandle>>,
}

/// What a [`NumberField`] binds: the app's number, as the app holds it.
///
/// - a `Signal<T>` (or a [`SignalBinding<T>`] into a larger value) is a
///   number the field always has: clearing the field and committing shows the
///   bound value again, and nothing is written;
/// - a `Signal<Option<T>>` (or a `SignalBinding<Option<T>>`) is a number the
///   user may clear: an emptied field writes `None`, and `None` shows the
///   field's placeholder.
///
/// - an `AggregateBinding` edits the live selection; an `AggregateEdit` edits
///   its captured selection through preview/accept/cancel;
/// - an `EditSession<T>` previews a single value through the same commit paths.
///
/// Aggregate fields distinguish mixed/empty values with their placeholder and
/// disable empty selections. Session fields disable on completion. A first
/// step from mixed values establishes `origin` uniformly; relative adjustment
/// is explicit through `AggregateEdit::preview_with`.
/// Built by `From`, so `number_field(value)` takes these handles directly. A
/// signal or a signal binding is also taken by reference
/// (`number_field(&value)`), as every other value control takes it.
pub struct NumberBinding<T: Number> {
    value: SignalBinding<Option<T>>,
    required: bool,
    selection: Option<ReadSignal<openapp_signals::AggregateValue<T>>>,
    disabled: Option<ReadSignal<bool>>,
}

impl<T: Number> Clone for NumberBinding<T> {
    fn clone(&self) -> Self {
        Self {
            value: self.value.clone(),
            required: self.required,
            selection: self.selection.clone(),
            disabled: self.disabled.clone(),
        }
    }
}

impl<T: Number> NumberBinding<T> {
    /// A read-only view of the bound value (`None` for optional absence or a
    /// mixed/empty selection). Read the aggregate's state to distinguish them.
    pub fn read_only(&self) -> ReadSignal<Option<T>> {
        self.value.read_only()
    }

    /// The bound value as the field sees it: `Some` for a plain number.
    pub(crate) fn peek(&self) -> Option<T> {
        self.value.peek()
    }

    /// Write `value` back (a form's reset); `None` is ignored by a plain
    /// number.
    pub(crate) fn set_if_changed(&self, value: Option<T>) -> bool {
        self.value.set_if_changed(value)
    }
}

impl<T: Number> From<SignalBinding<T>> for NumberBinding<T> {
    fn from(value: SignalBinding<T>) -> Self {
        let value = value.project(
            |value| Some(*value),
            |value, next: Option<T>| {
                if let Some(next) = next {
                    *value = next;
                }
            },
        );
        Self {
            value,
            required: true,
            selection: None,
            disabled: None,
        }
    }
}

impl<T: Number> From<Signal<T>> for NumberBinding<T> {
    fn from(value: Signal<T>) -> Self {
        SignalBinding::from(value).into()
    }
}

impl<T: Number> From<SignalBinding<Option<T>>> for NumberBinding<T> {
    fn from(value: SignalBinding<Option<T>>) -> Self {
        Self {
            value,
            required: false,
            selection: None,
            disabled: None,
        }
    }
}

impl<T: Number> From<Signal<Option<T>>> for NumberBinding<T> {
    fn from(value: Signal<Option<T>>) -> Self {
        SignalBinding::from(value).into()
    }
}

impl<T: Number> From<&Signal<T>> for NumberBinding<T> {
    fn from(value: &Signal<T>) -> Self {
        value.clone().into()
    }
}

impl<T: Number> From<&SignalBinding<T>> for NumberBinding<T> {
    fn from(value: &SignalBinding<T>) -> Self {
        value.clone().into()
    }
}

impl<T: Number> From<&Signal<Option<T>>> for NumberBinding<T> {
    fn from(value: &Signal<Option<T>>) -> Self {
        value.clone().into()
    }
}

impl<T: Number> From<&SignalBinding<Option<T>>> for NumberBinding<T> {
    fn from(value: &SignalBinding<Option<T>>) -> Self {
        value.clone().into()
    }
}

impl<R, K, T> From<openapp_signals::AggregateBinding<R, K, T>> for NumberBinding<T>
where
    R: Clone + PartialEq + 'static,
    K: Clone + Eq + 'static,
    T: Number,
{
    fn from(value: openapp_signals::AggregateBinding<R, K, T>) -> Self {
        Self::selection(value.uniform_binding(), value.state_signal(), None)
    }
}
impl<K: Clone + Eq + 'static, T: Number> From<openapp_signals::AggregateEdit<K, T>>
    for NumberBinding<T>
{
    fn from(edit: openapp_signals::AggregateEdit<K, T>) -> Self {
        Self::selection(
            edit.binding(),
            edit.state_signal(),
            Some(edit.finished_signal()),
        )
    }
}
impl<T: Number> From<openapp_signals::EditSession<T>> for NumberBinding<T> {
    fn from(edit: openapp_signals::EditSession<T>) -> Self {
        let mut binding: Self = edit.binding().into();
        binding.disabled = Some(edit.finished_signal());
        binding
    }
}
impl<T: Number> NumberBinding<T> {
    fn selection(
        value: SignalBinding<Option<T>>,
        state: ReadSignal<openapp_signals::AggregateValue<T>>,
        finished: Option<ReadSignal<bool>>,
    ) -> Self {
        let availability = state.clone();
        let disabled = openapp_signals::derived(move || {
            matches!(availability.get(), openapp_signals::AggregateValue::Empty)
                || finished.as_ref().is_some_and(|value| value.get())
        });
        Self {
            value,
            required: true,
            selection: Some(state),
            disabled: Some(disabled),
        }
    }
}

/// Free-function constructor — equivalent to [`NumberField::new`].
pub fn number_field<T: Number>(value: impl Into<NumberBinding<T>>) -> NumberField<T> {
    NumberField::new(value)
}

impl<T: Number> NumberField<T> {
    fn paint_to_local_rect(
        &self,
        ctx: &PaintCtx<'_>,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) -> openapp_geo::space::Rect<openapp_geo::space::Local> {
        if self.stepper_geometry.is_reactive() {
            self.geometry_bounds.to_local_rect(rect)
        } else {
            ctx.detached_frame()
                .expect("transient widget paint requires a detached frame")
                .to_local_rect(rect)
        }
    }

    fn paint_visual(
        &self,
        ctx: &PaintCtx<'_>,
        region: openapp_geo::space::Rect<openapp_geo::space::Local>,
        rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) -> openapp_geo::space::Rect<openapp_geo::space::Visual> {
        if self.stepper_geometry.is_reactive() {
            self.geometry_bounds.visual(region, rect)
        } else {
            ctx.direction.visual(region, rect)
        }
    }

    fn paint_to_committed_visual_rect(
        &self,
        ctx: &PaintCtx<'_>,
        rect: openapp_geo::space::Rect<openapp_geo::space::Visual>,
    ) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
        if self.stepper_geometry.is_reactive() {
            self.geometry_bounds.to_committed_visual_rect(rect)
        } else {
            ctx.detached_frame()
                .expect("transient widget paint requires a detached frame")
                .to_committed_visual_rect(rect)
        }
    }

    /// Override the stepper capsule background, border, radius and shadow.
    /// Unset fields retain their defaults; supplied fields can be reactive.
    pub fn stepper_style(mut self, style: openapp_widget::SurfaceStyle) -> Self {
        self.stepper_style = Rc::new(openapp_widget::SurfaceChrome::new(style));
        self
    }

    /// Stamp the closed-field row under `cascade`.
    fn stamp_row(&self, cascade: &openapp_style::ComputedStyle) {
        self.row
            .set(crate::field_chrome::trigger_row(cascade, &self.slots));
    }

    fn frame_insets(&self) -> openapp_geo::BoxInsets {
        crate::field_chrome::box_insets(&self.slots, &self.length_context.cascade().spacing)
    }

    /// **Intrinsic size.** The UNCONSTRAINED intrinsic
    /// size: 120 wide (Apple-HIG NSStepper 18 + field
    /// 102, its stock 1px frame included) × the one closed-field row around the
    /// hosted field's line box (`field_chrome::trigger_row`, 28
    /// at Body), its stock frame distributed inside it — a declared frame adds
    /// its delta. Width-independent, so it is the pre-measure both
    /// [`Renderable::layout`] (then `c.constrain`'d) and the Mechanism-A
    /// [`Widget::taffy_style_contribution`] read.
    fn intrinsic_size(&self) -> Size {
        let row = self.row.get();
        let frame = self.frame_insets();
        let stock_frame = 2.0 * openapp_style::stock_literals::TEXT_FIELD_BORDER_WIDTH;
        let width = frame
            .expand(Size {
                width: 118.0,
                height: 0.0,
            })
            .width;
        Size {
            width,
            height: row + (frame.combined().vertical() - stock_frame),
        }
    }

    /// Construct a new NumberField bound to `value` — a `Signal<T>` or a
    /// `Signal<Option<T>>` ([`NumberBinding`]). The bound value is read on
    /// every paint; commits (Enter, blur, scroll, stepper) write back through
    /// it.
    ///
    /// Defaults: `min` = [`Number::MIN`] and `max` = [`Number::MAX`] —
    /// the type's natural UNBOUNDED sentinels, so a field with no
    /// explicit `.min`/`.max` accepts the type's whole representable
    /// range (a bare or one-sided `.max(v)`-only field never pins a
    /// typed value against the seed). `step` = [`Number::UNIT`] (`1` for
    /// integers, `1.0` for floats), so a field with no `.step(..)` still
    /// increments by a sane unit. Every default is overridable via the
    /// [`Self::min`] / [`Self::max`] / [`Self::step`] builders.
    pub fn new(value: impl Into<NumberBinding<T>>) -> Self {
        let NumberBinding {
            value,
            required,
            selection,
            disabled,
        } = value.into();
        let placeholder = match selection {
            Some(state) => MaybeSignal::from(openapp_signals::derived(move || match state.get() {
                openapp_signals::AggregateValue::Mixed => {
                    crate::bundled_i18n::tr!("number-field-mixed-values").into_owned()
                }
                openapp_signals::AggregateValue::Empty => {
                    crate::bundled_i18n::tr!("number-field-no-selection").into_owned()
                }
                openapp_signals::AggregateValue::Uniform(_) => String::new(),
            })),
            None => MaybeSignal::value(String::new()),
        };
        let engine = CommitEngine {
            rejected: RefCell::new(None),
            rejected_display: RefCell::new(None),
            input_policy: RefCell::new(NumberInputPolicy::default()),
            input_error: Signal::new(None),
            binding_disabled: disabled.clone(),
            value,
            required,
            // §34 derived text signal — seeded properly (formatted from
            // the bound value under the FINAL locale/precision config)
            // at `register_children` time; empty until then.
            text: Signal::new(String::new()),
            // Unbounded-by-default: the type's natural sentinels (a no-op
            // [MIN, MAX] clamp) instead of the old degenerate [seed, seed]
            // that silently pinned the value; explicit .min/.max override.
            min: Cell::new(None),
            origin: Cell::new(None),
            max: Cell::new(T::MAX),
            // A real unit step by default (1 / 1.0) so a bare field's
            // steppers / scroll move the value; explicit .step overrides.
            step: Cell::new(T::UNIT),
            precision: Cell::new(None),
            // Card nw11 — LOCALE-REACTIVE by default. `locale`/`locale_explicit`
            // start as the en-US FALLBACK with NO explicit override: a field
            // with no `.locale()` call resolves format/parse from the
            // process-global `openapp_i18n::format_locale_signal()` (so an
            // app-wide `LocaleService::set_locale` reaches it), degrading to
            // this frozen en-US cell only when no service is installed. An
            // explicit `.locale(l)` flips `locale_explicit` and pins the cell
            // statically. See `CommitEngine::effective_locale`.
            locale: RefCell::new(Locale::EN_US),
            locale_explicit: Cell::new(false),
            is_disabled: RefCell::new(
                disabled
                    .map(MaybeSignal::from)
                    .unwrap_or_else(|| MaybeSignal::value(false)),
            ),
            submitted: crate::lazy_event::LazyEvent::new(),
            enter_submitted: crate::lazy_event::LazyEvent::new(),
            last_valid: RefCell::new(String::new()),
            bridged: Cell::new(None),
            editing: Cell::new(false),
            display_handle: RefCell::new(None),
            shake: RefCell::new(None),
            motion: std::cell::Cell::new(openapp_style::MotionScale::baseline()),
        };
        Self {
            ax: openapp_widget::AxDecl::default(),
            length_context: Default::default(),
            row: Cell::new(openapp_style::stock_literals::CLOSED_FIELD_ROW),
            sizing: openapp_widget::LayoutStyle::default(),
            slots: openapp_style::StyleSlots::default(),
            effects: openapp_widget::SurfacePaintState::default(),
            stepper_style: Rc::new(openapp_widget::SurfaceChrome::default()),
            engine: Rc::new(engine),
            placeholder,
            show_steppers: true,
            scroll_to_step: true,
            geometry_bounds: Default::default(),
            stepper_geometry: Rc::new(Default::default()),
            #[cfg(any(test, feature = "__test-support"))]
            geometry_evaluations: Rc::new(Cell::new(0)),
            field_id: Cell::new(None),
            node_states: openapp_widget::MountBound::new(),
            hovered_stepper: Signal::new(None),
            binding_effects: RefCell::new(Vec::new()),
        }
    }

    /// Override numeric spelling without replacing the commit/step/IME machinery.
    pub fn input_policy(self, policy: NumberInputPolicy<T>) -> Self {
        *self.engine.input_policy.borrow_mut() = policy;
        self
    }

    /// Last parse or rejected-write error. Cleared by the next text commit,
    /// explicit numeric adjustment, or external value update.
    ///
    /// The field paints no message of its own. A refused spelling shows only
    /// as the brief error shake and, under the default policy, as the text
    /// going back to the last valid number. Show this text beside the field,
    /// for example as the error of a [`form_field`](crate::form_field), which
    /// also publishes it to assistive technology.
    pub fn input_error_signal(&self) -> ReadSignal<Option<String>> {
        self.engine.input_error.read_only()
    }

    /// Inclusive lower bound. Clamped on every commit.
    pub fn min(self, min: T) -> Self {
        self.engine.min.set(Some(min));
        self
    }

    /// Value established by the first step from an empty field. Defaults to
    /// the declared minimum, or zero when no minimum is declared.
    pub fn origin(self, origin: T) -> Self {
        self.engine.origin.set(Some(origin));
        self
    }

    /// Inclusive upper bound. Clamped on every commit.
    pub fn max(self, max: T) -> Self {
        self.engine.max.set(max);
        self
    }

    /// Step amount for stepper clicks + scroll-wheel ticks. Negative
    /// step is treated as `0` (no-op).
    pub fn step(self, step: T) -> Self {
        self.engine.step.set(step);
        self
    }

    /// Float precision (decimal places). Integer impls ignore this.
    /// `None` → trailing zeros stripped.
    pub fn precision(self, precision: u8) -> Self {
        self.engine.precision.set(Some(precision));
        self
    }

    /// Pin an EXPLICIT, STATIC locale for parse + format. The locale's CLDR
    /// decimal separator + numbering-system digits drive the editable display:
    /// `fr-FR` renders `,`, an Arabic locale renders
    /// Arabic-Indic digits (`٠١٢٣٤` + `٫`).
    ///
    /// **Reactivity contract.** Calling this is an OVERRIDE: the
    /// field's locale is pinned and does NOT track the process-global
    /// [`openapp_i18n::format_locale_signal`] — a live
    /// `LocaleService::set_locale` will not move it. A field left WITHOUT this
    /// call is locale-REACTIVE and follows the app-wide locale (falling back to
    /// en-US when no [`openapp_i18n::LocaleService`] is installed).
    pub fn locale(self, locale: Locale) -> Self {
        *self.engine.locale.borrow_mut() = locale;
        self.engine.locale_explicit.set(true);
        self
    }

    /// Hint shown for an absent number, including the first frame.
    /// Clearing the embedded field writes `None` to the bound value.
    pub fn placeholder(mut self, placeholder: impl Into<MaybeSignal<String>>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// Show the up/down stepper buttons. Default `true`.
    pub fn show_steppers(mut self, show: bool) -> Self {
        self.show_steppers = show;
        self
    }

    /// Whether scroll-wheel events over the field increment / decrement
    /// the value. Default `true`.
    pub fn scroll_to_step(mut self, scroll: bool) -> Self {
        self.scroll_to_step = scroll;
        self
    }

    /// Disable input. `disabled(true)` blocks scroll / stepper / commit.
    pub fn disabled(self, disabled: impl Into<MaybeSignal<bool>>) -> Self {
        let disabled = disabled.into();
        *self.engine.is_disabled.borrow_mut() = match &self.engine.binding_disabled {
            Some(binding_disabled) => {
                let binding_disabled = binding_disabled.clone();
                openapp_signals::derived(move || disabled.get() || binding_disabled.get()).into()
            }
            None => disabled,
        };
        self
    }

    /// **ONE-SHOT event: a commit "apply"** — Enter on the widget (leaf
    /// path) or in the embedded TextField (substrate path, where a parse
    /// FAILURE reverts the text and fires nothing), and blur of the embedded
    /// field — fired with the post-clamp value: an
    /// [`Event<Option<T>>`] the consumer hears with
    /// [`listen`](Event::listen) (delivered in the flush's effect phase, for
    /// as long as the scope that listened lives). The value itself is
    /// STATE on the bound `Signal<Option<T>>` — this event carries the "apply"
    /// gesture the state does not (a commit of an unchanged value fires it
    /// without writing the Signal).
    pub fn submitted(&self) -> Event<Option<T>>
    where
        T: Send,
    {
        self.engine.submitted.get()
    }

    /// A successfully accepted Enter gesture, after parsing, clamping and
    /// canonical value publication. Blur and programmatic commits do not emit
    /// this event. An unchanged value still emits; an empty value emits `None`;
    /// an invalid spelling reverts without emitting. [`Self::submitted`]
    /// fires for both Enter and blur.
    pub fn enter_submitted(&self) -> Event<Option<T>>
    where
        T: Send,
    {
        self.engine.enter_submitted.get()
    }

    /// Read the currently-bound [`Signal<Option<T>>`]. Useful for test
    /// harnesses that want to observe the post-commit value.
    ///
    /// **Test-support observer**, gated to
    /// `#[cfg(any(test, feature = "__test-support"))]`: an app already holds the
    /// signal it bound.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn value_signal(&self) -> ReadSignal<Option<T>> {
        self.engine.value.read_only()
    }

    /// Read the derived text `Signal<String>` the embedded
    /// TextField binds. Test-support observer (gated like
    /// [`Self::value_signal`]) — production writes flow through the
    /// substrate binding + the commit engine.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn text_signal_for_test(&self) -> ReadSignal<String> {
        self.engine.text.read_only()
    }

    /// **Test-support writer** (owned state goes out read-only).
    /// Stands in for an edit of the embedded field's text.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn set_text_for_test(&self, text: String) {
        self.engine.text.set(text);
    }

    /// The retained `last_valid` string (the parse-failure revert
    /// target). Test-support observer.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn last_valid_for_test(&self) -> String {
        self.engine.last_valid.borrow().clone()
    }

    /// Drive the text-side commit (the exact engine path the
    /// embedded field's Enter submit hook + the blur watcher run).
    /// Test-support driver — lets witnesses exercise parse / clamp /
    /// revert without a live text stack.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn commit_text_for_test(&self) {
        self.engine.commit_text(false);
    }

    /// Apply one scroll-tick: `+step` if
    /// `dy > 0`, `-step` if `dy < 0` (the OpenApp wheel convention —
    /// `dy > 0` is "scroll up"). Clamps to
    /// `[min, max]`; writes the bound Signal.
    ///
    /// This method is `pub` for the test harness; the
    /// production caller is `Self::handle()`'s scroll arm.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn apply_scroll_tick(&self, dy: f32) {
        self.apply_scroll_tick_impl(dy);
    }
    fn apply_scroll_tick_impl(&self, dy: f32) {
        if !self.scroll_to_step {
            return;
        }
        // The *sign* of `dy` decides direction; `step` is applied as a
        // positive magnitude. "Up" adds via `step_by`, "down" subtracts
        // via `compute_step_down` (a real saturating `step_down_by`
        // decrement — see its rustdoc), each clamped to `[min, max]`.
        self.engine.scroll_tick(dy);
    }

    /// Increment by `step` (stepper-up
    /// click). Clamps; writes the bound Signal.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn apply_step_up(&self) {
        self.apply_step_up_impl();
    }
    fn apply_step_up_impl(&self) {
        self.engine.step_up();
    }

    /// Decrement by `step` (stepper-down click). Achieved by
    /// computing the "subtraction" via the `Number` trait's
    /// surface — see `CommitEngine::compute_step_down`. Clamps, then writes
    /// the bound signal.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn apply_step_down(&self) {
        self.apply_step_down_impl();
    }
    fn apply_step_down_impl(&self) {
        self.engine.step_down();
    }

    /// Set the value from an AT-driven `f64` (accesskit `Action::SetValue`,
    /// routed here via `Widget::accessibility_adjust_value`). Narrows to
    /// `T`, clamps to `[min, max]`, and writes the bound Signal on movement.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn apply_set_value(&self, value: f64) {
        self.apply_set_value_impl(value);
    }
    fn apply_set_value_impl(&self, value: f64) {
        self.engine.set_from_f64(value);
    }

    // Enter commit trigger: re-read the bound value and re-clamp it to
    // `[min, max]` ("out-of-range values clamp on commit"), writing back and
    // writing the bound signal ONLY when the clamp moved the value, then fire
    // `submitted` (the unconditional "apply" event). Only the test door
    // [`Self::commit_for_test`] calls it: `Self::handle()`'s `KeyDown { Enter }`
    // arm calls `commit_value(true)` itself, and on the substrate path Enter
    // lands in the embedded text field, whose submit hook runs the text-side
    // commit.
    #[cfg(any(test, feature = "__test-support"))]
    pub(crate) fn commit(&self) {
        self.engine.commit_value(false);
    }

    /// Retain a preparation operation for a containing form. It parses pending
    /// text and refuses active composition or an uncorrected rejected edit.
    pub fn preparation(&self) -> crate::EditorPreparation {
        crate::EditorPreparation::new(NumberPreparation(self.engine.clone()))
    }

    /// Test-support door to the Enter commit step (the re-clamp + `submitted`)
    /// without a key event. Gated like [`Self::shake_state_for_test`].
    #[cfg(any(test, feature = "__test-support"))]
    pub fn commit_for_test(&self) {
        self.commit();
    }

    /// Test-support observer for the shake state: `Some((is_animating,
    /// current_offset_x))` once a clamp has minted the track, `None`
    /// before any out-of-range clamp. Gated like [`Self::value_signal`].
    #[cfg(any(test, feature = "__test-support"))]
    pub fn shake_state_for_test(&self) -> Option<(bool, f32)> {
        let slot = self.engine.shake.borrow();
        slot.as_ref().map(|s| {
            (
                s.anim.is_animating(),
                shake_offset_curve(s.anim.value_signal().peek()),
            )
        })
    }

    /// **Build + drain the embedded TextField.** The
    /// FindBar embed shape, built HERE (not in `new`) because
    /// `register_children` runs after every builder call, so the
    /// two-way binding + commit closures capture the FINAL
    /// min/max/locale/precision/callback config through the shared
    /// engine.
    ///
    /// Wiring:
    /// - the field is [`text_field_bound`] to the engine's derived
    ///   `text` signal (seeded from the formatted bound value first),
    /// - its Enter submit hook runs the engine's text-side commit
    ///   (parse → clamp+shake → write-back, or revert to
    ///   `last_valid`),
    /// - a `root_effect` watches the field's `has_focus_signal` and
    ///   runs the same commit on the focused → unfocused edge (the
    ///   "blur" commit trigger),
    /// - a second `root_effect` bridges EXTERNAL `Signal<Option<T>>` writes
    ///   into the text signal (re-format + `last_valid` refresh); the
    ///   `text_field_bound` binding then pushes it into the model.
    ///   Commit-side writes are cycle-free: the engine re-formats
    ///   canonically before the bridge observes the value write, so
    ///   the bridge's guarded `set` is a no-op.
    fn build_embedded_field(
        &self,
    ) -> crate::text_field::TextField<EditHistory<openapp_text::GapBuffer>> {
        let engine = &self.engine;
        // Seed the derived text signal + the last-valid retention from
        // the CURRENT bound value under the final locale/precision.
        let seed = engine.format_current();
        engine.text.set(seed.clone());
        *engine.last_valid.borrow_mut() = seed;

        let builder = text_field_bound(engine.text.clone())
            .accessibility_hidden()
            // The HOST paints the chrome (surface, outline, focus ring) — the
            // embedded field must not nest a second pill + border inside it
            // (the Support-Desk "double-bordered stepper field" finding).
            .chromeless()
            .placeholder(self.placeholder.clone())
            .disabled({
                // Weak: the embedded field owns this derived, and the engine
                // owns the field's handle; a strong capture is a cycle that
                // keeps the whole editor (and its root effects) alive.
                let engine = Rc::downgrade(engine);
                openapp_signals::derived(move || engine.upgrade().is_some_and(|e| e.disabled()))
            })
            // Enter commit (§34): the embedded field's crate-internal SYNCHRONOUS
            // submit seam — the commit parses the text as of the keystroke and
            // writes the bound Signal inside the same dispatch (the NumberField's
            // own public `submitted()` one-shot fires from `commit_text`). NOT a
            // consumer-facing callback.
            .submit_hook({
                let submit_engine = Rc::clone(engine);
                move |_text| submit_engine.commit_text(true)
            })
            // A number box commits on plain Enter (§34 C67): opt the embedded
            // field in to Enter-to-submit under the 2026-09-13 Shift+Enter
            // default so the substrate keeps the leaf-mode contract.
            .submit_key(openapp_widget::SubmitKey::Enter);
        let handle = builder.handle();
        *engine.display_handle.borrow_mut() = Some(handle.clone());

        // Blur commit (§34): fire the text-side commit on the
        // focused → unfocused edge of the child's reactive focus
        // mirror. `root_effect` — NOT `effect` — for the same
        // transient-build-scope reason `text_field_bound` documents;
        // the handle below is disposed when this widget drops.
        let blur_engine = Rc::clone(engine);
        let focus_flag = handle.has_focus_signal();
        let focus_handle = handle.clone();
        let was_focused = Cell::new(focus_flag.peek());
        let blur_effect = guarded_root_effect(move || {
            let focused = focus_flag.get();
            if !was_focused.get() && focused {
                if blur_engine.input_policy.borrow().retains_invalid()
                    && blur_engine.input_error.peek().is_some()
                {
                    blur_engine.editing.set(true);
                    was_focused.set(true);
                    return;
                }
                // Card w5-88 — editing starts: show the number ungrouped.
                blur_engine.editing.set(true);
                let locale =
                    blur_engine.effective_locale(crate::format_locale::ReadMode::Untracked);
                let ungrouped = blur_engine.shown_text(blur_engine.value.peek(), &locale);
                let grouped = focus_handle.text().with(str::to_owned);
                if grouped != ungrouped {
                    // The focusing click placed the caret in the GROUPED text;
                    // carry it (and a selection) to the same digit of the
                    // ungrouped text, which is the grouped text minus its marks.
                    let (anchor, caret) = match focus_handle.caret() {
                        Some(c) => match c.peek_selection() {
                            Some(range) => (range.start, range.end),
                            None => (c.peek_position().0, c.peek_position().0),
                        },
                        None => (0, 0),
                    };
                    let map = |index| index_after_ungrouping(&grouped, &ungrouped, index);
                    focus_handle.project_display_text(&ungrouped);
                    focus_handle.select(map(anchor)..map(caret));
                }
                if blur_engine.text.peek() != ungrouped {
                    blur_engine.text.set(ungrouped.clone());
                }
                *blur_engine.last_valid.borrow_mut() = ungrouped;
            }
            if was_focused.get() && !focused {
                // Editing ends: the commit's canonical text is grouped again.
                blur_engine.editing.set(false);
                blur_engine.commit_text(false);
            }
            was_focused.set(focused);
        });

        // External `Signal<Option<T>>` write → derived text bridge. Guarded
        // `set` (identical text is a no-op) keeps the commit path
        // cycle-free.
        let bridge_engine = Rc::clone(engine);
        let bridge_effect = guarded_root_effect(move || {
            let v = bridge_engine.value.get();
            // A projected binding tracks its entire source. Sibling/unselected
            // edits must not erase this field's draft or validation error.
            if bridge_engine
                .bridged
                .replace(Some(v))
                .is_some_and(|old| same_optional(old, v))
            {
                return;
            }
            bridge_engine.input_error.set_if_changed(None);
            // Card nw11 — resolve the locale NON-subscribingly (`effective_locale(crate::format_locale::ReadMode::Untracked)`).
            // The bridge reformats at each VALUE render under the locale live at
            // that moment; it deliberately does NOT subscribe the locale signal,
            // so a locale switch ALONE does not re-fire this effect and clobber
            // an in-progress edit (the mid-edit doctrine). At rest the separate
            // format-locale bridge below re-formats on the switch (card `w5-87`).
            let formatted = bridge_engine.shown_text(
                v,
                &bridge_engine.effective_locale(crate::format_locale::ReadMode::Untracked),
            );
            if bridge_engine.text.peek() != formatted {
                bridge_engine.text.set(formatted.clone());
            }
            *bridge_engine.last_valid.borrow_mut() = formatted;
        });

        // Card `w5-87` — the format locale → text bridge. A live locale change
        // (the user's region or language) re-formats the field AT REST, so the
        // painted text never disagrees with the AX value (which formats under
        // the live locale). An edit in progress is left untouched: the value
        // bridge above stays non-subscribing (nw11), and the commit formats
        // under the commit-time locale. Revised doctrine: "at rest" is a fact
        // the field knows since w5-88 (`editing`).
        let locale_engine = Rc::clone(engine);
        let locale_effect = guarded_root_effect(move || {
            let locale = locale_engine.effective_locale(crate::format_locale::ReadMode::Tracked);
            if locale_engine.editing.get()
                || (locale_engine.input_policy.borrow().retains_invalid()
                    && locale_engine.input_error.peek().is_some())
            {
                return;
            }
            let formatted = locale_engine.shown_text(locale_engine.value.peek(), &locale);
            if locale_engine.text.peek() != formatted {
                locale_engine.project_text(formatted.clone());
            }
            *locale_engine.last_valid.borrow_mut() = formatted;
        });

        // A clear is absence immediately, rather than a draft that snaps back
        // on blur. This watcher owns no independent numeric state.
        let empty_engine = Rc::clone(engine);
        let empty_effect = guarded_root_effect(move || {
            if empty_engine.text.get().is_empty() && !empty_engine.required {
                empty_engine.value.set_if_changed(None);
                empty_engine.last_valid.borrow_mut().clear();
            }
        });
        self.binding_effects.borrow_mut().extend([
            blur_effect,
            bridge_effect,
            locale_effect,
            empty_effect,
        ]);
        builder.build()
    }
}

/// Where `index` (in chars) of `grouped` lands in `ungrouped`, the
/// same text with its group marks removed: the count of `grouped`'s chars before
/// `index` that `ungrouped` keeps, matched in order.
fn index_after_ungrouping(grouped: &str, ungrouped: &str, index: usize) -> usize {
    let mut kept = ungrouped.chars().peekable();
    let mut mapped = 0;
    for ch in grouped.chars().take(index) {
        if kept.peek() == Some(&ch) {
            kept.next();
            mapped += 1;
        }
    }
    mapped
}

/// PartialOrd-based equality stand-in for `T: !PartialEq`. Two
/// values are "the same" if neither is greater than the other.
//
// The `!(a < b) && !(a > b)` shape is DELIBERATE and must not be
// rewritten to `a >= b && a <= b` (clippy 1.96 neg_cmp_op_on_partial_ord):
// for a partial order the two are NOT equivalent. With incomparable
// values (e.g. NaN) `!(a < b) && !(a > b)` is `true` (treated as "same"),
// whereas `a >= b && a <= b` is `false`. We want the former so an
// unchanged NaN field does not register as a spurious value change.
fn same_optional<T: Number>(left: Option<T>, right: Option<T>) -> bool {
    match (left, right) {
        (None, None) => true,
        (Some(left), Some(right)) => same_value(&left, &right),
        _ => false,
    }
}
#[allow(clippy::neg_cmp_op_on_partial_ord)]
fn same_value<T: PartialOrd>(a: &T, b: &T) -> bool {
    !(a < b) && !(a > b)
}

/// Stepper-cluster geometry SSOT — `(cluster, up_half, down_half)` in window
/// space, shared by paint, the `MouseUp` step hit-test, and the `MouseMove`
/// hover tracking so the three can never drift. The cluster is ONE capsule
/// inset [`STEPPER_INSET`] from the field's top/right/bottom edges.
fn stepper_rects<S>(bounds: Rect<S>) -> (Rect<S>, Rect<S>, Rect<S>) {
    let inner = openapp_geo::ContentInsets::new(openapp_geo::Insets {
        top: STEPPER_INSET,
        bottom: STEPPER_INSET,
        right: STEPPER_INSET,
        left: 0.0,
    })
    .content_rect(bounds);
    let cluster = inner
        .split_edge(openapp_geo::RectEdge::Right, STEPPER_WIDTH, 0.0)
        .0;
    let (up, down) = cluster.split_edge(openapp_geo::RectEdge::Top, cluster.size.height * 0.5, 0.0);
    (cluster, up, down)
}

/// Stepper capsule width (logical px).
const STEPPER_WIDTH: f32 = 18.0;
/// Capsule inset from the field's top/right/bottom edges (logical px).
const STEPPER_INSET: f32 = 3.0;
const STEPPER_UP: openapp_icons::OpenIcon = openapp_icons::OpenIcon::ChevronUp;
const STEPPER_DOWN: openapp_icons::OpenIcon = openapp_icons::OpenIcon::ChevronDown;
// Design pass B9 — the number field's chrome is DERIVED from the tokens: the
// outline and disabled chrome are the derived border ink (`defaults::border`,
// the field's only silhouette), the stepper separator the derived rule ink
// (`defaults::rule`), the stepper cluster is `defaults::neutral_fill` (the
// `secondary` role) and the chevron glyphs are THE secondary ink on it,
// `defaults::muted_ink(theme, Secondary)`.

impl<T: Number> Renderable for NumberField<T> {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.length_context.capture(&ctx.theme);
        // P4.22 §3.3 AP#15 BINDING — pseudo-state-bit read at the top
        // of the paint body (canonical `button.rs:585-590` pattern).
        // Substrate mode: the embedded CHILD field owns keyboard focus, so the
        // host's own FOCUS bit stays clear while the runtime's FOCUS_WITHIN is
        // set — the host's focus look is focus OR focus inside (family 3).
        // Read through the node's source: the flip repaints this chrome. The
        // child is `chromeless()` and paints no ring of its own. DISABLED is
        // the runtime's bit (own `.disabled(..)` OR an ancestor's, w3-05).
        let psr = crate::pseudo_state_paint::read_pseudo_state_source(ctx, &self.node_states)
            .with_focus_within();
        // §34 substrate discriminator: with the TextField embedded the
        // CHILD renders the text (+ caret / selection / IME preedit) at
        // the `structural_placement` rect — this paint body draws only
        // the chrome (surface, outline, steppers). On the leaf fallback
        // the value text is drawn here exactly as pre-substrate.
        let embedded = self.field_id.get().is_some();
        // `.get()`, NOT `.peek()` (the aa97261c4 / bughunt-58 #11 idiom):
        // paint must SUBSCRIBE the field to its value signal so an EXTERNAL
        // `value.set(..)` (this is a controlled binding — the primary write
        // path is the caller's) marks it paint-dirty and the new number
        // paints under ENGAGED partial repaint. With `.peek()` the set
        // established no reactive edge, seeded no damage, and the painted
        // number went stale. Matches the TimePicker / ProgressBar paint-side
        // `.get()` subscriptions. (Subscribed in BOTH modes — the chrome
        // repaint is cheap and the edge keeps leaf-mode behavior
        // byte-identical.)
        let value = self.engine.value.get();
        // Card nw11 — resolve the display locale via `effective_locale(crate::format_locale::ReadMode::Tracked)`: a
        // reactive (non-explicit) field SUBSCRIBES the process-global locale
        // signal here, so a live `LocaleService::set_locale` marks the field
        // paint-dirty and the leaf-mode display re-formats on the next frame
        // (the DatePicker `active_locale().get()` idiom). An explicit `.locale()`
        // override resolves statically and records no locale-signal edge.
        let formatted = value
            .map(|value| {
                self.engine.shown_text(
                    Some(value),
                    &self
                        .engine
                        .effective_locale(crate::format_locale::ReadMode::Tracked),
                )
            })
            .unwrap_or_else(|| self.placeholder.get());

        // Family 3 — THE field box: the slots over the text family's pack
        // through the one resolver, painted by the one field chrome (the
        // `surface` fill, the derived border band, the ring on ANY focus —
        // focus inside, the embedded field, included). A disabled field keeps
        // its look: the disabled dim is the runtime's one layer (card w3-03).
        // The text family has no pointer rungs: hover feedback lives on the
        // stepper halves only (the retired no-pointer `chrome_overlay`
        // fallback was a second wash path).
        let (computed, fallback) = crate::field_chrome::resolve(
            ctx,
            &self.slots,
            openapp_style::defaults::text_field_slots,
            crate::pseudo_state_paint::trigger_states(
                psr,
                crate::pseudo_state_paint::FocusRingOn::AnyFocus,
            ),
        );
        crate::field_chrome::paint(
            ctx,
            &self.effects,
            bounds,
            &self.slots,
            &computed,
            &fallback,
        );

        // Text region (left side; reserve space on the right for steppers).
        let stepper_w = if self.show_steppers { 18.0 } else { 0.0 };
        let content = self.frame_insets().content_rect(bounds);
        let text_region = openapp_geo::ContentInsets::new(openapp_geo::Insets {
            left: 7.0,
            right: 7.0 + stepper_w,
            top: 0.0,
            bottom: 0.0,
        })
        .content_rect(content);
        let text_region = self.paint_to_committed_visual_rect(
            ctx,
            self.paint_visual(
                ctx,
                self.paint_to_local_rect(ctx, content),
                self.paint_to_local_rect(ctx, text_region),
            ),
        );
        // Render the formatted value — LEAF fallback only; the embedded
        // TextField owns the text (its edit buffer, caret, selection, IME
        // preedit, and the placeholder).
        let text_to_paint = &formatted;
        if !embedded && !text_to_paint.is_empty() {
            let font_size = ctx.theme.font_size;
            let text_color = ctx.theme.ink(ctx.app_theme());
            let paragraph = crate::typography::paragraph(
                &ctx.theme,
                ctx.direction,
                text_to_paint,
                font_size,
                text_color,
            );
            // Center vertically within the field; small left-pad. The
            // x offset carries the out-of-range clamp shake (§34
            // L1376): zero at rest, a damped oscillation while the
            // shake track animates (whose per-tick `Signal<f32>` set
            // marks this widget paint-dirty via the subscribing read
            // inside `shake_offset_x`).
            let mut text_origin = paragraph.origin_in(
                text_region,
                TextBox::CapBand,
                if ctx.direction.is_rtl() {
                    Alignment::CenterRight
                } else {
                    Alignment::CenterLeft
                },
            );
            text_origin.x += self.engine.shake_offset_x();
            ctx.painter.save();
            ctx.painter.clip_rect(text_region);
            ctx.painter.draw_paragraph(&paragraph, text_origin);
            ctx.painter.restore();
        }

        // Steppers — ONE capsule cluster at the right edge (macOS NSStepper
        // adjacency): a rounded surface inset from the field chrome, split by
        // a hairline into an up and a down half, each carrying a canonical
        // chevron icon. Geometry comes from the `stepper_rects` SSOT the hit-test
        // + hover arms share.
        if self.show_steppers {
            let (cluster, up_rect, down_rect) = self
                .stepper_geometry
                .get()
                .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
                .rects;
            let cluster = self.paint_to_committed_visual_rect(ctx, cluster);
            let up_rect = self.paint_to_committed_visual_rect(ctx, up_rect);
            let down_rect = self.paint_to_committed_visual_rect(ctx, down_rect);
            // Family 3 — the stepper PART over its stock pack through the one
            // resolver: the pack answers the capsule's fill / radius and the
            // half's wash; `stepper_style` layers over them. The pointer rungs
            // are live only while a HALF is hovered (the wash is that half's).
            let hovered_half = self.hovered_stepper.get();
            let (stepper, _) = crate::field_chrome::resolve(
                ctx,
                &openapp_style::StyleSlots::default(),
                openapp_style::defaults::stepper_slots,
                openapp_style::PseudoStates::new()
                    .with_hover(hovered_half.is_some() && psr.hovered())
                    .with_pressed(hovered_half.is_some() && psr.pressed()),
            );
            let stepper_radius = stepper.corner_radius;
            let radius = self.stepper_style.radius(stepper_radius, &ctx.theme.radius);
            let background = self
                .stepper_style
                .background(stepper.fill(ctx.app_theme()), ctx.app_theme());
            self.stepper_style
                .paint_shadow(ctx, cluster, radius, openapp_paint::Shadow::NONE);
            ctx.painter.fill_rrect(cluster, radius, &background);
            // Per-HALF hover/pressed wash (clipped to the capsule so the
            // wash keeps the rounded corners): the pack's resolved state layer
            // on the `secondary` ground, painted on the hovered half only.
            if let Some(up) = hovered_half {
                let tint = stepper.wash_ink(ctx.app_theme());
                if tint.a() != 0 {
                    ctx.painter.save();
                    ctx.painter.clip_rrect(cluster, radius);
                    ctx.painter
                        .fill_rect(if up { up_rect } else { down_rect }, &Paint::Solid(tint));
                    ctx.painter.restore();
                }
            }
            let border = self
                .stepper_style
                .resolved_border(openapp_style::Border::NONE, ctx.app_theme());
            self.stepper_style
                .paint_border(ctx, cluster, radius, border);
            let clip = self.stepper_style.content_clip(
                cluster,
                stepper_radius,
                openapp_style::Border::NONE,
                &ctx.theme.radius,
            );
            ctx.painter.save();
            ctx.painter.clip_rrect(clip.band, clip.corner_radius);
            // Hairline separator between the halves.
            let sep = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(
                    cluster.origin.x + 2.0,
                    down_rect.origin.y - 0.5,
                ),
                size: Size {
                    width: (cluster.size.width - 4.0).max(0.0),
                    height: 1.0,
                },
            };
            ctx.painter.fill_rect(
                sep,
                &Paint::Solid(openapp_style::defaults::rule(ctx.app_theme())),
            );
            // Card `w3-03`: the chevrons are THE secondary ink on the
            // stepper's `secondary` ground (they were `on_secondary` at a
            // private alpha).
            let glyph_color = openapp_style::defaults::muted_ink(
                ctx.app_theme(),
                openapp_style::GroundRole::Secondary,
            )
            .resolve(ctx.app_theme());
            let side = crate::glyph_icon::glyph_side(computed.font_size);
            for (rect, glyph) in [(up_rect, STEPPER_UP), (down_rect, STEPPER_DOWN)] {
                crate::glyph_icon::draw_glyph_icon(
                    ctx.painter,
                    ctx.scale_factor,
                    glyph,
                    openapp_geo::space::Point::new(
                        rect.origin.x + rect.size.width * 0.5,
                        rect.origin.y + rect.size.height * 0.5,
                    ),
                    side,
                    glyph_color,
                    false,
                );
            }
            ctx.painter.restore();
        }
    }
}

impl<T: Number> openapp_widget::Sizable for NumberField<T> {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl<T: Number> NumberField<T> {}

/// Family 3 — the field box is this widget's primary surface, styled through
/// its slots over [`openapp_style::defaults::text_field_slots`]. The stepper is
/// a PART (`stepper_style`).
impl<T: Number> openapp_style::Styleable for NumberField<T> {
    fn style_slots(&self) -> &openapp_style::StyleSlots<openapp_style::StyleProps> {
        &self.slots
    }

    fn style_slots_mut(&mut self) -> &mut openapp_style::StyleSlots<openapp_style::StyleProps> {
        &mut self.slots
    }

    /// Every box target and the focus / disabled rungs. NOT hover / active:
    /// the field box is the text family's (no pointer rungs — the pointer
    /// lands on the embedded field; the stepper halves carry their own wash),
    /// and NOT selected (no persistent ON state).
    fn supports(&self, target: openapp_style::StyleTarget) -> bool {
        !matches!(
            target,
            openapp_style::StyleTarget::Hover
                | openapp_style::StyleTarget::Active
                | openapp_style::StyleTarget::Selected
        )
    }
}

/// The shared accessibility builders (`accessibility_hidden`,
/// `accessibility_label`, `accessibility_role`) write this widget's declaration;
/// the arena reads it once at insert.
impl<T: Number> openapp_widget::Accessible for NumberField<T> {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl<T: Number> NumberField<T> {
    fn apply_ax_value(&self, action: openapp_a11y::AxValueAction) {
        match action {
            openapp_a11y::AxValueAction::Increment => self.apply_step_up_impl(),
            openapp_a11y::AxValueAction::Decrement => self.apply_step_down_impl(),
            openapp_a11y::AxValueAction::SetValue(v) => self.apply_set_value_impl(v),
        }
    }
}

impl<T: Number> Widget for NumberField<T> {
    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        if target != openapp_widget::AxActionTarget::Node
            || self
                .accessibility()
                .is_none_or(|node| node.state.numeric.is_none())
        {
            return openapp_widget::AxActionTable::default();
        }
        openapp_widget::AxActionTable::default().values(|action, _ctx| self.apply_ax_value(action))
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    fn layout_style_resolved(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        self.length_context.capture(cascade);
        self.stamp_row(cascade);
        // Card `w3-25` — stamp the cascade's motion scale for the shake.
        self.engine.motion.set(cascade.motion);
        self.layout_style().resolve_spacing(&cascade.spacing)
    }

    // Card `w3-05`: the storage `.disabled(..)` writes, handed to the runtime's
    // DISABLED producer (focus, input, cursor, AX and paint read its bit).
    fn disabled_source(&self) -> Option<openapp_widget::MaybeSignal<bool>> {
        Some(self.engine.is_disabled.borrow().clone())
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        // Family 3: paint reads this node's PRODUCED bits through their
        // source, so a FOCUS_WITHIN flip repaints the chrome.
        if let Some(source) = mount.arena().pseudo_state_source(mount.widget_id()) {
            mount.bind(&self.node_states, source);
        }
    }
    fn paint_overflow(&self) -> openapp_geo::Insets {
        openapp_widget::union_overflow(
            crate::field_chrome::overflow(&self.effects, &self.slots),
            self.stepper_style.overflow(openapp_paint::Shadow::NONE),
        )
    }

    /// focus-outline — the ink outside the bounds RIGHT NOW (the painted
    /// ring / shadow), the skip side of `paint_overflow`'s armed reach.
    fn ink_overflow(&self) -> openapp_geo::Insets {
        openapp_widget::union_overflow(
            crate::field_chrome::ink_overflow(&self.effects),
            self.stepper_style.ink_overflow(),
        )
    }

    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.length_context.capture(ctx.theme);
        self.effects.prepare_box(
            ctx,
            bounds,
            self.frame_insets(),
            openapp_paint::Shadow::NONE,
        );
        let cluster = if let Some(frame) = ctx
            .detached_frame()
            .filter(|_| !self.stepper_geometry.is_reactive())
        {
            let geometry = stepper_geometry(
                bounds.size,
                ctx.theme,
                ctx.direction,
                &self.slots,
                &self.stepper_style,
            );
            self.stepper_geometry.set_detached(geometry);
            frame.to_committed_visual_rect(geometry.rects.0)
        } else {
            let geometry = self
                .stepper_geometry
                .get()
                .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
            self.geometry_bounds
                .to_committed_visual_rect(geometry.rects.0)
        };
        let geometry = self
            .stepper_geometry
            .get()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
        self.stepper_style.prepare_box(
            ctx,
            cluster,
            geometry.stepper_insets,
            openapp_paint::Shadow::NONE,
        );
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        let inputs = self.geometry_bounds.clone();
        let slots = self.slots.clone();
        let stepper = self.stepper_style.clone();
        #[cfg(any(test, feature = "__test-support"))]
        let evaluations = self.geometry_evaluations.clone();
        Some(
            openapp_widget::GeometryMount::bounds(&self.geometry_bounds).and(
                openapp_widget::GeometryMount::derived(&self.stepper_geometry, move |bounds| {
                    openapp_signals::derived_with_eq(
                        |a, b| a == b,
                        move || {
                            #[cfg(any(test, feature = "__test-support"))]
                            evaluations.set(evaluations.get() + 1);
                            let bounds = bounds.get()?;
                            let style = inputs.style()?;
                            let direction = inputs.direction()?;
                            Some(stepper_geometry(
                                bounds.size,
                                &style,
                                direction,
                                &slots,
                                &stepper,
                            ))
                        },
                    )
                }),
            ),
        )
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.slots.base.as_ref()
    }

    // Card `w3-03` / family 3: this node's state-rung opacity — its
    // declaration over the SAME pack and states its paint resolves.
    fn state_opacity(
        &self,
        theme: &openapp_style::Theme,
        state: openapp_widget::PseudoStateRead,
    ) -> Option<f32> {
        let psr = state.with_focus_within();
        crate::pseudo_state_paint::state_opacity_of(
            &self.slots,
            &openapp_style::defaults::text_field_slots(theme),
            crate::pseudo_state_paint::trigger_states(
                psr,
                crate::pseudo_state_paint::FocusRingOn::AnyFocus,
            ),
        )
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if self.engine.disabled() {
            return EventResult::Ignored;
        }
        match event {
            UiEvent::KeyDown {
                key: Key::Enter, ..
            } if self.field_id.get().is_none() => {
                // C67 (WIDGETS.md §34 L1376): Enter is a commit trigger
                // — re-clamp the bound value + fire on_submit.
                //
                // LEAF MODE ONLY (the `field_id` guard): with the §34
                // substrate embedded, Enter belongs to the focused
                // child TextField, whose `on_submit` runs the FULL
                // text-side commit (locale parse-back + `last_valid`
                // revert). A `KeyDown` skips the capture phase (focus
                // then bubble, `dispatch.rs`, 2026-07-20), so the field
                // sees Enter first and consumes it; this parent sees it
                // only if the field ever declines it (bubble), and must
                // not then run the value-side re-clamp in place of the
                // field's commit. (Before 2026-07-20 keys were delivered
                // to this parent in CAPTURE, where an unguarded arm
                // swallowed the child's Enter — caught by the substrate
                // visual smoke; pinned by
                // `behav_number_field_substrate_dispatch`.)
                self.engine.commit_value(true);
                EventResult::Handled
            }
            // The embedded field has no line above or below, so it lets the
            // vertical arrows through: they step the value being typed.
            UiEvent::KeyDown {
                key: key @ (Key::ArrowUp | Key::ArrowDown),
                modifiers: openapp_platform::Modifiers::NONE,
                ..
            } => {
                self.engine.commit_typed_text();
                if *key == Key::ArrowUp {
                    self.apply_step_up_impl();
                } else {
                    self.apply_step_down_impl();
                }
                EventResult::Handled
            }
            // A field that does not step on the wheel leaves it to the page.
            UiEvent::Scroll { delta_y, .. } if self.scroll_to_step && !ctx.recipient_disabled() => {
                if *delta_y != 0.0 {
                    self.engine.commit_typed_text();
                }
                self.apply_scroll_tick_impl(*delta_y);
                EventResult::Handled
            }
            // A3-01: only a LEFT release drives a stepper (mirrors `radio.rs`).
            UiEvent::MouseUp {
                button: MouseButton::Left,
                pos,
                ..
            } => {
                // Stepper hit-test off the SAME `stepper_rects` SSOT paint
                // uses (top half = up, bottom = down).
                if !self.show_steppers {
                    return EventResult::Ignored;
                }
                // `prepared_stepper` is direction-mapped Visual geometry (origin
                // zero); `pos` is window-space. Translate by the committed
                // window origin before the region test — through the one door,
                // `GeometryBounds::to_local` (b46801d00 moved the SSOT to local
                // space but left the hit-test comparing raw window pos against
                // local rects, so a field not at the window origin never hit).
                // A mounted field reads its authoritative committed origin; an
                // origin-anchored detached fixture reads `(0,0)`, a no-op.
                let local = self.geometry_bounds.to_local(*pos);
                let (_, up_rect, down_rect) = self
                    .stepper_geometry
                    .get()
                    .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
                    .rects;
                if self.geometry_bounds.visual_contains(up_rect, local) {
                    self.engine.commit_typed_text();
                    self.apply_step_up_impl();
                } else if self.geometry_bounds.visual_contains(down_rect, local) {
                    self.engine.commit_typed_text();
                    self.apply_step_down_impl();
                } else {
                    return EventResult::Ignored;
                }
                EventResult::Handled
            }
            UiEvent::MouseMove { pos, .. } => {
                // Per-half hover tracking (the SegmentedControl idiom) off the
                // SSOT geometry; guarded sets repaint only on change. Always
                // Ignored — hover consumes nothing.
                // Same window→local translate as the MouseUp step hit-test:
                // the SSOT rects are local-space; `pos` is window-space.
                let local = self.geometry_bounds.to_local(*pos);
                let (_, up_rect, down_rect) = self
                    .stepper_geometry
                    .get()
                    .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
                    .rects;
                let half = if !self.show_steppers {
                    None
                } else if self.geometry_bounds.visual_contains(up_rect, local) {
                    Some(true)
                } else if self.geometry_bounds.visual_contains(down_rect, local) {
                    Some(false)
                } else {
                    None
                };
                if self.hovered_stepper.peek() != half {
                    self.hovered_stepper.set(half);
                }
                EventResult::Ignored
            }
            _ => EventResult::Ignored,
        }
    }

    fn is_focusable(&self) -> bool {
        // §34 substrate: the embedded TextField is the tab stop (it
        // owns the caret + keyboard commit path) — the parent chrome
        // yielding avoids a double stop on one visual control. On the
        // leaf fallback the widget itself is the stop, as
        // pre-substrate.
        !self.engine.disabled() && self.field_id.get().is_none()
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        let mut ls = openapp_widget::Sizable::into_layout_style(self);
        // G23 — floor the HEIGHT at the intrinsic row height. The embedded-field
        // arm is a `StructuralContainer { own_size: Fixed(120×28) }`, which the
        // reconcile deliberately keeps flex-SHRINK-capable (the Phase 7.1 F1-D
        // outer-pressure rule) — but with no min floor an over-full flex column
        // compressed the field to HEIGHT 0: the stepper chrome painted
        // negative-height rects and the embedded TextField painted outside its
        // parent, overlapping the next row (measured in the FormDialog
        // page-setup repro). The SWEEP-01 `StructuralContainer` arm composes a
        // declared `min_height` into the taffy node, so this floor caps the
        // compression at a usable row while leaving width-shrink (legitimate
        // narrow-row fitting) and the F1-D shrink semantics untouched. A
        // caller-declared `.min_height(..)` wins.
        if ls.min_height.is_none() {
            ls.min_height = Some(openapp_style::Dimension::Px(self.intrinsic_size().height));
        }
        // w3-34 — the fill band's floor (120) is the node's minimum width.
        crate::flex_helper::floor_min_width(ls, crate::flex_helper::FIELD_BAND_FLOOR)
    }

    /// Expose the drained TextField to the
    /// connected solve / focus collection / hit-testing. Pushes
    /// nothing before the drain (leaf fallback).
    fn children(&self, out: &mut Vec<WidgetId>) {
        if let Some(id) = self.field_id.get() {
            out.push(id);
        }
    }

    /// **Build + insert the embedded TextField into
    /// the arena at construction-time** (the FindBar
    /// `overlay_register_children` pattern): `insert_dyn`'s pre-insert
    /// hook fires the field's `register_text_model`, the ONLY path that
    /// gives it a live `Caret` (+ IME). Idempotent — once realized,
    /// re-registration no-ops.
    ///
    /// **The RETAINED realize hook (arena-sole-owner).** This IS the
    /// construction-time insert for the
    /// substrate: it fires during the NumberField's OWN `insert_dyn` (its
    /// adoption by a parent under a live cx, or the boxed
    /// `WidgetApp::new`→`insert_dyn_scoped` drain), so the field's arena id
    /// exists at ZERO harness ticks in every mount path. Unlike a value-box
    /// host (`SelectableRow`/`Container`), the field is **synthesized here,
    /// not passed at `new`**: `build_embedded_field` MUST run after the whole
    /// builder chain so the seed (`format_current`), placeholder, and
    /// disabled flag capture the FINAL min/max/locale/precision/callback
    /// config through the shared engine (moving the build to `new` would
    /// capture stale config + reorder the caret/text-model registration the
    /// substrate-dispatch anchor pins). Because the field is config-gated to
    /// its latest possible build point, there is no earlier cx-live adoption
    /// boundary — this retained hook is the substrate's construction-time
    /// realize path, and it uses the funnel-passed `&mut WidgetArena` (the
    /// in-funnel insert, never a TLS re-borrow).
    ///
    /// **Noop-registry fallback:** a harness arena without a real
    /// text-model registry cannot host the model
    /// (`TextModelToken(0)` panics in `register_text_model`), so the
    /// embed is SKIPPED and the widget keeps the pre-substrate leaf
    /// path (see the module rustdoc "Degenerate-harness fallback").
    fn register_children(&mut self, arena: &mut WidgetArena) {
        if self.field_id.get().is_some() {
            return;
        }
        if arena.text_registry_is_noop() {
            return;
        }
        let field = self.build_embedded_field();
        let (id, _handle) = arena.insert_dyn(Box::new(field));
        self.field_id.set(Some(id));
    }

    /// Prune the embedded field's id when the arena drops its slot —
    /// the register/forget lockstep contract. The widget falls back to
    /// leaf rendering (a fresh registration would re-embed).
    fn forget_child(&mut self, id: WidgetId) {
        if self.field_id.get() == Some(id) {
            self.field_id.set(None);
        }
    }

    fn type_name(&self) -> &'static str {
        "NumberField"
    }

    /// **A fill field, measured like a `TextField`.** Width = the
    /// width the parent proposes floored at
    /// `crate::flex_helper::FIELD_BAND_FLOOR` (a max-content proposal ⇒
    /// 120); height = the intrinsic row. Unlike a `TextField` (a measure LEAF,
    /// which takes a loose column's offered width) it is a measured CONTAINER
    /// — its box is one measure-proxy child — so a row and a loose column,
    /// which ask a container for max-content, get its 120 floor; a tight or
    /// stretching parent fills it. With the
    /// `TextField` embedded the node is a `StructuralContainer` whose OWN box
    /// is that measure ([`openapp_widget::OwnSize::Measured`], the Combobox
    /// shape) and the field rides [`Widget::structural_placement`]; without it,
    /// a measured leaf.
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.field_id.get().is_some().then(|| {
            openapp_widget::TaffyStyleContribution::structural(
                openapp_widget::OwnSize::Measured,
                Vec::new(),
            )
        })
    }

    /// See [`Self::taffy_style_contribution`].
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let theme = ctx.theme();
        self.length_context.capture(theme);
        self.stamp_row(theme);
        let height = self.intrinsic_size().height;
        let floor = crate::flex_helper::FIELD_BAND_FLOOR;
        let frame = self.frame_insets();
        let theme_spacing = theme.spacing.clone();
        let display = self.engine.text.get();
        let hint = self.placeholder.get();
        let text = if display.is_empty() { &hint } else { &display };
        // The embedded field is chromeless and uses the inherited Text role.
        // Shape and place its first line through the same helpers as TextField.
        let resolved = crate::typography::editor_cascade(
            theme,
            &openapp_style::StyleSlots::default(),
            openapp_paint::TextKind::Label,
        );
        let style = crate::typography::editor_text_style(
            &resolved,
            openapp_paint::Color::default(),
            crate::typography::EditorShape::SingleLine,
        );
        let display = crate::typography::display_text(&resolved, text);
        let paragraph = crate::field_paragraph_cache::shape_single_line(
            &display,
            &style,
            openapp_text::ParagraphOptions::default().with_line_height(
                openapp_style::defaults::line_height(
                    &resolved,
                    openapp_style::defaults::LineBoxRole::Text,
                ),
            ),
            crate::typography::MEASURE_FALLBACK,
        );
        let line_box = crate::typography::line_box(
            theme,
            openapp_style::defaults::LineBoxRole::Text,
            resolved.font_size,
        );
        Some(Box::new(move |input| {
            let size = Size {
                width: input.width.map_or(floor, |w| w.max(floor)),
                height,
            };
            let content =
                frame.content_rect(openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                    0.0,
                    0.0,
                    size.width,
                    size.height,
                ));
            let (_, origin) = crate::field_paragraph_cache::single_line_origins(
                &paragraph,
                content.size,
                openapp_style::defaults::field_padding(&theme_spacing),
                line_box,
                0.0,
                crate::VerticalAlign::Top,
            );
            openapp_widget::Measured::new(size).with_first_baseline(
                openapp_paint::Paragraph::first_baseline(&paragraph)
                    .map(|baseline| content.origin.y + origin + baseline),
            )
        }))
    }

    /// No child floor: the field's box is its own measured band
    /// ([`openapp_widget::OwnSize::Measured`]), which is its floor (the
    /// hugging-parent zero fixpoint cannot occur
    /// for a measured box), and the embedded `TextField` placed inside never
    /// sizes it.
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        None
    }

    /// **The embedded field's per-pass rect.** A pure
    /// function of the solved box: the text region inset inside the
    /// chrome, reserving the stepper cluster on the right, x-shifted
    /// by the live shake displacement. The shake read inside
    /// `shake_offset_x` is a SUBSCRIBING `.get()` under the
    /// reconcile's `LayoutAffecting` tracking guard (the
    /// DisclosureGroup animation-driving precedent), so every
    /// animation tick re-solves and the child oscillates in lockstep
    /// with the leaf-mode paint offset.
    ///
    /// No own-size pin: the box is the measured band.
    fn structural_placement(
        &self,
        direction: openapp_geo::LayoutDirection,
        cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        let field_id = self.field_id.get()?;
        // Heat 1 / U5-14 — the frame insets resolve over the HANDED cascade's
        // ramp.
        let frame = crate::field_chrome::box_insets(&self.slots, &cascade.spacing);
        let stepper_w = if self.show_steppers { 18.0 } else { 0.0 };
        // Mirror the paint-side geometry: 4px stepper right-margin,
        // 2px border clearance top/bottom + left so the child's own
        // text padding lands the glyphs at the legacy 8px inset.
        let content =
            frame.content_rect(openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                0.0,
                0.0,
                own_solved_size.width,
                own_solved_size.height,
            ));
        let rect = openapp_geo::ContentInsets::new(openapp_geo::Insets {
            left: 1.0,
            right: stepper_w + 5.0,
            top: 0.0,
            bottom: 0.0,
        })
        .content_rect(content);
        let mut rect = direction.visual(content, rect);
        rect.origin.x += self.engine.shake_offset_x();
        // w3-34 — no pin: the measured box never collapses.
        Some(StructuralPlacement::new(vec![
            StructuralChildPlacement::visual(field_id, rect, false),
        ]))
    }

    /// **Accessibility node** — published by default: an
    /// `AxRole::SpinButton` whose `value` field carries the current numeric value
    /// formatted per the configured locale; `state.disabled` follows
    /// `is_disabled` (non-subscribing peek per the existing
    /// Button/TextField pattern).
    ///
    /// The numeric range (value/min/max/step) is
    /// ALSO published via [`openapp_widget::AxNumeric`] so VoiceOver
    /// announces the SpinButton as a navigable numeric control (not just
    /// the opaque formatted string). The string `value` is retained for the
    /// spoken readout (the two coexist). `step` is published only when
    /// positive — a caller that sets a non-positive step gets no step prop.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        // a11y-default-names Card B — numeric inputs PUBLISH BY DEFAULT.
        // Name ladder: explicit override > labelled_by relation (consumer-
        // resolved) > unnamed (a11y_audit flags). The embedded TextField
        // substrate is ax-suppressed (composite hosts own the semantics) so
        // this SpinButton is the ONLY node.
        //
        // a11y-airtight NS-tier — the placeholder is NO LONGER a name rung; it
        // is a HINT, published on the dedicated accesskit Placeholder channel
        // via `state.placeholder` (folding it into `name` made VoiceOver
        // announce the field's label as its placeholder).
        let role = openapp_a11y::AxRole::SpinButton;
        let name = None;
        // `peek()` is non-subscribing — the per-frame accessibility
        // dirty path runs through the existing paint signal-write
        // subscription. Mirrors Text::accessibility.
        let raw = self.engine.value.peek();
        let formatted = self.engine.format_current();
        // Card `w7-05`: the one numeric-AX construction (Slider, RangeSlider,
        // Dial and NumberField).
        let numeric = raw.map(|raw| {
            crate::numeric_domain::numeric_ax(
                raw.to_f64(),
                self.engine.lower_bound().to_f64(),
                self.engine.max.get().to_f64(),
                self.engine.step.get().to_f64(),
            )
        });
        let state = openapp_widget::AxState::default()
            .with_disabled(self.engine.disabled())
            .with_numeric(numeric)
            .with_placeholder(Some(self.placeholder.peek()).filter(|p| !p.is_empty()));
        Some(
            openapp_widget::AccessibilityNode::new(role)
                .with_name(name)
                .with_value(raw.map(|_| formatted))
                .with_state(state),
        )
    }
}

#[cfg(test)]
mod shake_curve_tests {
    use super::{shake_offset_curve, SHAKE_AMPLITUDE};

    /// The curve is zero at launch (`sin 0`), at settle (`t >= 1`), and
    /// outside the progress domain — the widget renders at its resting
    /// x in every non-animating state.
    #[test]
    fn zero_at_rest_and_launch() {
        assert_eq!(shake_offset_curve(0.0), 0.0);
        assert_eq!(shake_offset_curve(1.0), 0.0);
        assert_eq!(shake_offset_curve(1.5), 0.0);
        assert_eq!(shake_offset_curve(-0.25), 0.0);
        assert_eq!(shake_offset_curve(f32::NAN), 0.0);
    }

    /// Mid-shake the displacement is non-zero (the visible oscillation)
    /// and never exceeds the decaying `SHAKE_AMPLITUDE * (1 - t)`
    /// envelope — the shake DAMPS toward rest instead of oscillating at
    /// constant amplitude.
    #[test]
    fn oscillates_inside_decaying_envelope() {
        let mut saw_positive = false;
        let mut saw_negative = false;
        for i in 1..100 {
            let t = i as f32 / 100.0;
            let offset = shake_offset_curve(t);
            let envelope = SHAKE_AMPLITUDE * (1.0 - t);
            assert!(
                offset.abs() <= envelope + f32::EPSILON,
                "offset {offset} at t={t} escapes the damping envelope {envelope}"
            );
            saw_positive |= offset > 0.5;
            saw_negative |= offset < -0.5;
        }
        assert!(
            saw_positive && saw_negative,
            "the shake must oscillate BOTH directions about the resting x"
        );
    }
}

#[cfg(test)]
mod content_region_characterization {
    use super::*;
    #[test]
    fn region_baseline_stepper_halves_partition_cluster() {
        let (cluster, up, down) = stepper_rects(Rect::<openapp_geo::space::Local>::new(
            10.0, 20.0, 100.0, 30.0,
        ));
        assert_eq!(cluster.origin.x, 89.0);
        assert_eq!(cluster.origin.y, 23.0);
        assert_eq!(up.size.height + down.size.height, cluster.size.height);
        assert_eq!(down.origin.y, up.origin.y + up.size.height);
    }
    #[test]
    fn region_baseline_stepper_tiny_bounds_have_no_negative_origin() {
        let (cluster, up, down) =
            stepper_rects(Rect::<openapp_geo::space::Local>::new(0.0, 0.0, 4.0, 4.0));
        for r in [cluster, up, down] {
            assert!(r.origin.x >= 0.0 && r.origin.y >= 0.0);
            assert!(r.origin.x + r.size.width <= 4.0);
            assert!(r.origin.y + r.size.height <= 4.0);
        }
    }
}

impl<T: Number> NumberField<T> {
    /// Test-only: current direction-resolved stepper geometry from its real source.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn stepper_rects_for_test(
        &self,
    ) -> (
        Rect<openapp_geo::space::Visual>,
        Rect<openapp_geo::space::Visual>,
        Rect<openapp_geo::space::Visual>,
    ) {
        self.stepper_geometry
            .get()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
            .rects
    }
    /// Test-only: actual evaluations of the bound geometry derivation.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn geometry_evaluations_for_test(&self) -> u64 {
        self.geometry_evaluations.get()
    }
}

#[cfg(test)]
mod ungrouping_map_tests {
    use super::index_after_ungrouping;
    use openapp_geo::Locale;
    use openapp_i18n::format::number::{symbols, NumberOptions};

    /// A number through the one format door.
    fn format(value: f64, loc: &Locale, options: NumberOptions) -> String {
        openapp_i18n::format::value(&openapp_i18n::format::Value::number(value, options), loc)
    }

    /// The mapping carries every index of the grouped text to the
    /// same digit of the ungrouped text: both ends, and the index after every
    /// group mark, for fr (a multi-byte narrow no-break space) and ar-EG
    /// (Arabic-Indic digits and marks).
    #[test]
    fn every_index_lands_before_the_same_digit() {
        for tag in ["fr", "ar-EG"] {
            let loc: Locale = tag.parse().expect("a valid tag");
            let group = symbols(&loc).group.expect("these locales group");
            let options = |grouping| NumberOptions::frac(2, 2).with_grouping(grouping);
            let grouped = format(1_234_567.891, &loc, options(true));
            let ungrouped = format(1_234_567.891, &loc, options(false));
            let chars: Vec<char> = grouped.chars().collect();
            let marks: Vec<usize> = (0..chars.len()).filter(|&i| chars[i] == group).collect();
            assert!(
                marks.len() >= 2,
                "{tag}: {grouped:?} carries its group mark {group:?} twice"
            );
            assert!(
                group.len_utf8() > 1,
                "{tag}: the group mark {group:?} is wider than one byte"
            );
            assert_eq!(
                index_after_ungrouping(&grouped, &ungrouped, 0),
                0,
                "{tag}: the start"
            );
            assert_eq!(
                index_after_ungrouping(&grouped, &ungrouped, chars.len()),
                ungrouped.chars().count(),
                "{tag}: the end of {grouped:?}"
            );
            for index in marks.iter().map(|m| m + 1).chain(0..=chars.len()) {
                let digits: String = chars[..index].iter().filter(|c| **c != group).collect();
                let mapped = index_after_ungrouping(&grouped, &ungrouped, index);
                let before: String = ungrouped.chars().take(mapped).collect();
                assert_eq!(
                    before, digits,
                    "{tag}: index {index} of {grouped:?} maps to {mapped} of {ungrouped:?}"
                );
            }
        }
    }
}
