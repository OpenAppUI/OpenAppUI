//! [`DatePicker`] — a closed trigger field that opens a [`CalendarView`] in a
//! popup.
//!
//! Opening writes one open signal; the popup mounts fresh content on each
//! open and stays anchored to the trigger while it is open.
//!
//! `DatePicker` is the trigger-field-hosting-calendar control: a closed input
//! over a **caller-owned** `Signal<Option<CalendarDate>>` that, on a primary-button
//! MouseDown inside its trigger rect, opens a real [`CalendarView`] in a live
//! [`PopupWhen`](openapp_widget::PopupWhen) overlay (the
//! Combobox idiom — self-managed `is_open`, NOT a reactive node). A day-click
//! in the hosted calendar writes the SHARED signal (the Signal write IS the
//! change notification — the signal is the only change channel) and
//! dismisses the popup; the closed trigger paints the chosen date's
//! i18n-formatted label.
//!
//! # State model (state lives in signals)
//!
//! The bound date is held in a caller-owned `Signal<Option<CalendarDate>>`
//! handle ("no date" is `None`, and the placeholder shows exactly
//! then) —
//! the SAME handle that is shared (by value; signals are `Copy`) into the
//! hosted [`CalendarView`], so a day-click in the popup writes back through the
//! SAME signal the trigger reads. The widget-local `is_open: Signal<bool>` is
//! the self-managed open flag (the Combobox/Dropdown idiom). All three trait
//! methods take `&self`; the widget mutates only its signals.
//!
//! # SELF-MANAGING (REACTIVE-SWAP P0 — BINDING)
//!
//! `DatePicker` reads its `selected` / `is_open` signals in its OWN
//! `paint`/`handle` and opens its calendar through the LIVE `PopupWhen`
//! overlay path — never a `dynamic()`/`show` reactive node. The prod
//! subtree-swap queue is dead on the real mount path, so a reactive-node picker
//! would freeze on its initial arm; the self-managed overlay path is the
//! shipped prod path (the correction-menu precedent).

use std::cell::RefCell;

use openapp_geo::{Alignment, Size};
use openapp_paint::{Paragraph, ParagraphPlacement as _, TextBox};
use openapp_signals::{EventSubscription, Signal};
use openapp_text::LaidOutParagraph;
use openapp_widget::{
    EventCtx, EventResult, MaybeSignal, PaintCtx, Popup, PopupAnchor, Renderable, UiEvent, Widget,
};

use crate::calendar_view::{calendar_view, CalendarDate};

// Visual constants per `docs/WIDGETS.md` §A.1.4 + the Combobox/Dropdown
// closed-trigger conventions (the closed picker is a short input field).

/// A closed trigger field over a caller-owned
/// `Signal<Option<CalendarDate>>` that hosts a [`CalendarView`](crate::CalendarView) in a live popup.
///
/// The bound date is signal-backed (caller-owned `Signal<Option<CalendarDate>>`,
/// bound via [`Self::new`] / [`date_picker`]); the
/// widget holds the signal handle, not a `CalendarDate` field, and all trait
/// methods take `&self`. `paint()` reads the selection via the subscribing
/// [`Signal::get`] (so a day-click re-paints the trigger label);
/// `handle()`'s MouseDown arm opens the calendar via `PopupWhen`.
///
/// Construct via [`date_picker`] (free-fn shorthand) or [`DatePicker::new`].
pub struct DatePicker {
    length_context: crate::typography::LengthContext,
    /// **The ONE style storage** (for the trigger BOX itself): the closed
    /// trigger's fill, border, radius,
    /// shadow, padding and state rungs, resolved over
    /// [`openapp_style::defaults::trigger_slots`] by the one trigger chrome
    /// (`crate::field_chrome`), plus the inherited label properties.
    slots: openapp_style::StyleSlots<openapp_style::StyleProps>,
    calendar_panel_style: openapp_widget::SurfaceChrome,
    /// The trigger's retained shadow / ring reach (the damage of the next
    /// frame), fed by the one trigger chrome.
    effects: openapp_widget::SurfacePaintState,
    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,
    sizing: openapp_widget::LayoutStyle,
    /// The bound date — `None` is "no date". State lives
    /// in a caller-owned `Signal<Option<CalendarDate>>`, NOT
    /// a widget field. This is the single source of truth — `paint()` reads it
    /// (the trigger label) and a day activation in the hosted `CalendarView`
    /// writes `Some(day)` back to it.
    selected: openapp_signals::SignalBinding<Option<CalendarDate>>,

    /// **SELF-MANAGED open state.** A widget-local `is_open: Signal<bool>`
    /// (default `false`) the picker reads in its own paint/handle/accessibility
    /// — NOT a reactive-swap `dynamic()` node. `handle` flips it true + mounts
    /// the popup; the day-click callback + the popup's dismiss handler flip it
    /// back false.
    is_open: Signal<bool>,
    popup_host: crate::owner_popup::OwnerPopup,

    /// Placeholder text shown on the closed trigger exactly while the bound
    /// value is `None`. Default: none.
    placeholder: Option<MaybeSignal<String>>,

    /// The live subscription to the hosted calendar's
    /// [`CalendarView::day_activated`] event (one per open popup — replaced
    /// on every [`Self::build_calendar_popup`], dropped with the picker).
    /// The subscriber is what writes `Some(day)` + dismisses the popup on a
    /// day click (a RE-click of the current day dismisses too, which the
    /// `selected` Signal alone cannot express).
    popup_sub: std::rc::Rc<RefCell<Option<EventSubscription>>>,
    /// This node's pseudo-state bits as a signal (the arena's
    /// `pseudo_state_source`, taken at mount). Paint reads through it so a
    /// `FOCUS_WITHIN` flip — the popup's content gaining / losing focus, which
    /// the runtime marks nothing dirty for — repaints the trigger's ring
    /// (family 3). `None` until mounted.
    node_states: openapp_widget::MountBound<openapp_widget::PseudoBits>,

    /// Whether the picker is disabled (`.disabled(..)`), the
    /// `impl Into<MaybeSignal<bool>>` builder mirroring the Dropdown sibling.
    /// Default `MaybeSignal::value(false)`.
    disabled: MaybeSignal<bool>,

    /// A name resolved at every publish from the widget catalog —
    /// the DateTimePicker's "Date" / "Time" for its halves — used
    /// when no explicit name was given; resolved inside the tracked publish, so
    /// a live locale change or a hot reload renames the half. Crate-private:
    /// an app names a picker with [`Self::accessibility_label`].
    catalog_name: Option<fn() -> String>,
    /// The explicit locale of [`Self::locale`], or `None` to
    /// follow the format locale live.
    locale: Option<crate::Locale>,

    /// Read-only binding to the runtime's committed bounds.
    geometry_bounds: openapp_widget::GeometryBounds,
}

impl DatePicker {
    /// The closed trigger's text (the formatted date, or the placeholder when
    /// none is set), whether it is the placeholder, and its size — `None` when
    /// there is nothing to show.
    fn trigger_text(&self, theme: &openapp_style::ComputedStyle) -> Option<(String, bool, f32)> {
        let label = self.trigger_label();
        let is_placeholder = label.is_empty();
        let text = if is_placeholder {
            self.placeholder
                .as_ref()
                .map(MaybeSignal::get)
                .unwrap_or_default()
        } else {
            label
        };
        if text.is_empty() {
            return None;
        }
        let size = crate::typography::font_size(
            theme,
            theme.type_scale.body,
            self.style_properties()
                .and_then(|declared| declared.font_size.as_ref())
                .map(|value| value.get()),
        );
        Some((text, is_placeholder, size))
    }

    /// The closed trigger's text as painted, in a window of `direction`.
    fn trigger_paragraph(
        &self,
        theme: &openapp_style::ComputedStyle,
        app_theme: &openapp_style::Theme,
        direction: openapp_geo::LayoutDirection,
    ) -> Option<LaidOutParagraph> {
        let (text, is_placeholder, size) = self.trigger_text(theme)?;
        let color = if is_placeholder {
            app_theme.on_background_muted
        } else {
            theme.ink(app_theme)
        };
        Some(crate::typography::paragraph(
            theme, direction, &text, size, color,
        ))
    }

    /// The closed trigger's text size, for a caller that measures.
    fn trigger_size(&self, theme: &openapp_style::ComputedStyle) -> Option<Size> {
        let (text, _, size) = self.trigger_text(theme)?;
        Some(crate::typography::label_size(theme, &text, size))
    }

    fn frame_insets(&self) -> openapp_geo::BoxInsets {
        crate::field_chrome::box_insets(&self.slots, &self.length_context.cascade().spacing)
    }

    fn trigger_height(&self, text: Option<Size>) -> f32 {
        let content_height = crate::field_chrome::row_height(text.map_or(0.0, |t| t.height));
        self.frame_insets()
            .expand(Size {
                width: 0.0,
                height: (content_height - 2.0).max(0.0),
            })
            .height
    }

    /// Override the calendar popup's panel: its background, border, radius,
    /// shadow and padding. The panel always paints; unset fields keep
    /// the popup panel's defaults — the opaque surface floor, the rule-ink
    /// frame, `radius.lg`, the popup padding. Supplied fields can be reactive.
    pub fn calendar_panel_style(mut self, style: openapp_widget::SurfaceStyle) -> Self {
        self.calendar_panel_style = openapp_widget::SurfaceChrome::new(style);
        self
    }

    /// Construct a `DatePicker` bound to the caller-owned `selected` signal —
    /// `None` is "no date" (the placeholder shows), `Some(day)` the date shown.
    ///
    /// The supplied signal IS the source of truth: `paint()` reads it (the
    /// trigger label) and a day activation in the hosted `CalendarView` writes
    /// `Some(day)` back to it. Mirrors `Dropdown::new` / `calendar_view`.
    pub fn new(selected: impl Into<openapp_signals::SignalBinding<Option<CalendarDate>>>) -> Self {
        let selected = selected.into();
        Self {
            length_context: Default::default(),
            slots: openapp_style::StyleSlots::default(),
            ax: openapp_widget::AxDecl::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            effects: openapp_widget::SurfacePaintState::default(),
            calendar_panel_style: openapp_widget::SurfaceChrome::default(),
            selected,
            is_open: Signal::new(false),
            popup_host: Default::default(),
            placeholder: None,
            popup_sub: std::rc::Rc::new(RefCell::new(None)),
            node_states: openapp_widget::MountBound::new(),
            disabled: MaybeSignal::value(false),
            catalog_name: None,
            locale: None,
            geometry_bounds: openapp_widget::GeometryBounds::default(),
        }
    }

    /// Observe the selection read-only: the app holds
    /// the writable signal it passed in, and a user commit writes THAT signal;
    /// this is a view of it, never a second writer.
    /// Test observer: the app holds the signal it passed in;
    /// gated like `NumberField::value_signal`.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn selection_signal(&self) -> openapp_signals::ReadSignal<Option<CalendarDate>> {
        self.selected.read_only()
    }

    /// Set the placeholder shown on the closed trigger exactly while the bound
    /// value is `None`. A `Some(date)` value always shows its
    /// date.
    pub fn placeholder(mut self, text: impl Into<MaybeSignal<String>>) -> Self {
        self.placeholder = Some(text.into());
        self
    }

    /// Pin an EXPLICIT, STATIC locale for this widget's formats
    /// (NumberField's rule): the explicit locale wins over the format
    /// locale and does NOT track it — a live locale or region change will not
    /// move the widget. A widget left WITHOUT this call follows the app-wide
    /// FORMAT locale live (en-US when no `LocaleService` is installed). The
    /// calendar the picker opens formats in the same locale.
    pub fn locale(mut self, locale: crate::Locale) -> Self {
        self.locale = Some(locale);
        self
    }

    /// The locale this picker formats in: the explicit one, else the format
    /// locale (subscribing, DP-2: the paint-driven `trigger_label()` re-paints
    /// on a runtime locale switch; the hosted calendar resolves the SAME way).
    fn active_locale(&self) -> openapp_i18n::Locale {
        crate::format_locale::resolve(
            self.locale.as_ref(),
            Default::default,
            crate::format_locale::ReadMode::Tracked,
        )
    }

    /// Name the picker from the widget catalog at every publish (see
    /// the `catalog_name` field). An explicit
    /// [`Self::accessibility_label`] wins.
    pub(crate) fn accessibility_label_from_catalog(mut self, name: fn() -> String) -> Self {
        self.catalog_name = Some(name);
        self
    }

    /// Set the disabled state (`impl Into<MaybeSignal<bool>>`, static or
    /// reactive), mirroring the Dropdown sibling. A disabled picker never opens.
    pub fn disabled(mut self, disabled: impl Into<MaybeSignal<bool>>) -> Self {
        self.disabled = disabled.into();
        self
    }
    /// Capture final builder data once; PopupWhen builds fresh content on each open.
    /// The host child supplies the live parent target and runtime-owned dismissal.
    fn build_calendar_popup(&self) -> impl Fn() -> Popup + 'static + use<> {
        let calendar_panel_style = self.calendar_panel_style.style.clone();
        let is_open = self.is_open.clone();
        let locale = self.locale.clone();
        let popup_sub = self.popup_sub.clone();
        let selected = self.selected.clone();
        move || {
            let is_open = is_open.clone();
            let selected = selected.clone();
            // w3-38 — the calendar inside stays unstyled; the popup body is the
            // panel wrapped around it, `calendar_panel_style` its override. Its
            // cursor is the bound date, or today while there is none (w7-11).
            let content = calendar_view(selected.project(
                |value: &Option<CalendarDate>| value.unwrap_or_else(CalendarDate::today),
                |value, day| *value = Some(day),
            ))
            .keyboard_confirmation(true);
            // Card `w5-116`: an explicit locale reaches the calendar it opens.
            let content = match &locale {
                Some(locale) => content.locale(locale.clone()),
                None => content,
            };
            // Owner ruling #1: the day click is a ONE-SHOT the calendar exposes as
            // an `Event<CalendarDate>`; subscribe (delivery is in the flush's
            // effect phase, per the Event<T> contract) and keep the EventSubscription
            // alive for the popup's lifetime in `popup_sub`.
            let sub = content
                .day_confirmed()
                .subscribe(move |day: &CalendarDate| {
                    // Activation commits the day even when the calendar's cursor
                    // already showed it (an empty picker's today), which the
                    // calendar's own unchanged-date write suppresses.
                    selected.set_if_changed(Some(*day));
                    is_open.set_if_changed(false);
                });
            *popup_sub.borrow_mut() = Some(sub);
            let content = crate::popup_panel::PopupPanel::new(
                content,
                openapp_widget::SurfaceChrome::new(calendar_panel_style.clone()),
            );
            Popup::new(content)
                .anchor(PopupAnchor::below())
                .dismiss_on_outside_click(true)
                .dismiss_on_escape(true)
                // Family 3 — focus moves INTO the popup (the trapping scope blurs
                // the trigger behind it); the trigger keeps its ring through
                // FOCUS_WITHIN, with the opening modality (a click-opened popup
                // shows no trigger ring, a keyboard-opened one does).
                .autofocus()
            // SELF-MANAGED dismiss: bind the picker's `is_open` so the runtime's
            // per-frame reconcile tears the popup down when the day-click
            // callback above flips it false. This is the bridge that lets the
            // day-click close the popup WITHOUT the callback needing a
            // `&Runtime` (which a widget closure cannot obtain). (c.3) AP#18:
            // reverting the callback's `is_open.set(false)` leaves the flag true
            // → the reconcile never fires → `popup_stack_depth()` stays 1.

            // Outside-click / Escape ALSO flip `is_open` so the closed-trigger
            // chrome restores + a fresh popup mounts on the next trigger click
            // (the Combobox/Dropdown `on_dismiss` rationale).
        }
    }

    /// The label the closed trigger renders. Reads `selected.get()`
    /// (SUBSCRIBING — UNCONDITIONALLY, BEFORE any early return — so an EXTERNAL
    /// write to the bound signal re-paints the trigger; DP-1) and formats it via
    /// the SAME public i18n path the witness's `expected_clicked_label()`
    /// computes, resolving the locale from the reactive i18n locale signal so
    /// the trigger is locale-coherent with the hosted calendar header AND
    /// re-paints on a runtime locale switch (DP-2).
    ///
    /// Returns the EMPTY string (→ the trigger shows the placeholder) exactly
    /// while the bound value is `None`.
    ///
    /// **Load-bearing.** Reverting the unconditional `selected.get()` read
    /// freezes the trigger for an external write → DP-1 relabel-on-external-
    /// write observable re-REDs. Reverting the `active_locale()` resolution
    /// back to a frozen `Locale::default()` → the DP-2 locale-coherence
    /// observable re-REDs.
    fn trigger_label(&self) -> String {
        // Subscribe to `selected` UNCONDITIONALLY (before any early return) so
        // the picker registers as a widget-subscriber of the bound signal —
        // an external `selected.set(..)` then propagates a repaint (DP-1).
        let Some(d) = self.selected.get() else {
            return String::new();
        };
        // Resolve the locale from the reactive i18n FORMAT-locale signal (the
        // SAME source the hosted CalendarView header uses), so the trigger is
        // locale-coherent and re-paints on a locale switch (DP-2). `.get()`
        // subscribes the trigger to the locale signal. Total (card `w5-116`): a
        // year beyond the calendar's range prints through openapp_i18n too.
        openapp_i18n::format::value(
            &openapp_i18n::format::Value::date(d, openapp_i18n::format::date::DateStyle::Medium),
            &self.active_locale(),
        )
    }

    /// Test-only: the cached trigger label the closed picker paints (the
    /// observable the relabel witness reads). Mirrors the `*_for_test` seam
    /// convention.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn trigger_label_for_test(&self) -> String {
        self.trigger_label()
    }
}

/// House free fn — equivalent to [`DatePicker::new`]. The documented
/// constructor surface, shipped per the house free-fn convention alongside
/// `dropdown()` / `combobox()` / `calendar_view()` (every shipped
/// `openapp-widgets` widget ships a lowercase free fn next to `Type::new`).
pub fn date_picker(
    selected: impl Into<openapp_signals::SignalBinding<Option<CalendarDate>>>,
) -> DatePicker {
    DatePicker::new(selected)
}

impl Renderable for DatePicker {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.length_context.capture(&ctx.theme);
        // **Disabled.** The runtime's DISABLED bit (card w3-05: the own
        // `.disabled(..)` input OR a disabled ancestor). A disabled picker
        // paints its enabled look; the runtime composites it once at the
        // theme's `disabled_opacity` (card w3-03).
        // Family 3 — focus inside (the open calendar) counts as focus.
        let psr = crate::pseudo_state_paint::read_pseudo_state_source(ctx, &self.node_states)
            .with_focus_within();
        let paragraph = self.trigger_paragraph(&ctx.theme, ctx.app_theme(), ctx.direction);
        let trigger_height = self.trigger_height(paragraph.as_ref().map(|p| p.intrinsic_size()));

        // The closed trigger chrome. The trigger field is a short input band at
        // the top of whatever bounds the surface allots; its HIT area is the
        // whole allotted `bounds` (a click anywhere on the picker opens the
        // calendar — the self-managing root-filling trigger), so the cached
        // hit-rect is the full `bounds` while the painted chrome is the top
        // band. (When the surface allots exactly the trigger height the two
        // coincide.)
        let trigger_rect = bounds
            .split_edge(openapp_geo::RectEdge::Top, trigger_height, 0.0)
            .0;
        // Hit area = the full allotted bounds (the witness clicks the rect's
        // vertical center, which is well below the painted top band when the
        // surface allots the full window to the root picker).
        // Family 3 — THE trigger chrome: the slots over the one trigger pack,
        // through the one resolver; the text family's ring shows on any focus
        // (owner's variant D), focus inside (the open calendar) included.
        let (computed, fallback) = crate::field_chrome::resolve(
            ctx,
            &self.slots,
            TRIGGER_PACK,
            crate::pseudo_state_paint::trigger_states(
                psr,
                crate::pseudo_state_paint::FocusRingOn::AnyFocus,
            ),
        );
        crate::field_chrome::paint(
            ctx,
            &self.effects,
            trigger_rect,
            &self.slots,
            &computed,
            &fallback,
        );

        if let Some(para) = paragraph {
            // A caller-constrained field retains its declared size and clips
            // its text; the full allotted widget bounds still own activation.
            ctx.painter.save();
            let clip = crate::field_chrome::content_clip(trigger_rect, &computed);
            ctx.painter.clip_rrect(clip.band, clip.corner_radius);
            let content = openapp_geo::ContentInsets::new(
                openapp_style::defaults::trigger_padding(&ctx.theme.spacing),
            )
            .content_rect(self.frame_insets().content_rect(trigger_rect));
            // w5-105a: the trigger's text starts at the window's start.
            ctx.painter.draw_paragraph(
                &para,
                para.origin_in(
                    content,
                    TextBox::CapBand,
                    crate::mirror::align(ctx.direction, Alignment::CenterLeft),
                ),
            );
            ctx.painter.restore();
        }
    }
}

impl openapp_widget::Sizable for DatePicker {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl DatePicker {}

/// Family 3 — the closed trigger is this widget's primary surface: its box
/// (fill, border, radius, shadow, padding) and its hover / focus / press /
/// disabled rungs resolve over [`openapp_style::defaults::trigger_slots`];
/// `.color` / `.font_*` reach the label.
impl openapp_style::Styleable for DatePicker {
    fn style_slots(&self) -> &openapp_style::StyleSlots<openapp_style::StyleProps> {
        &self.slots
    }

    fn style_slots_mut(&mut self) -> &mut openapp_style::StyleSlots<openapp_style::StyleProps> {
        &mut self.slots
    }

    /// Every box target and every state rung but SELECTED: a trigger has no
    /// persistent ON state (its open calendar is focus inside, not a latch).
    fn supports(&self, target: openapp_style::StyleTarget) -> bool {
        !matches!(target, openapp_style::StyleTarget::Selected)
    }
}

/// The shared accessibility builder (`accessibility_hidden`)
/// writes this widget's declaration; the arena reads it once at insert.
impl openapp_widget::Accessible for DatePicker {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

/// The trigger's stock box pack — ONE value for its paint and its geometry
/// preparation (the armed ring both compute must not drift).
const TRIGGER_PACK: crate::field_chrome::Pack = openapp_style::defaults::trigger_slots;

impl DatePicker {
    fn open_popup(&self, _ctx: &mut EventCtx<'_>) {
        if !self.is_open.peek() {
            self.is_open.set(true);
        }
    }
}

impl Widget for DatePicker {
    fn children(&self, out: &mut Vec<openapp_geo::WidgetId>) {
        self.popup_host.children(out);
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        if !self.popup_host.registered() {
            let factory = self.build_calendar_popup();
            self.popup_host.register(
                arena,
                openapp_widget::PopupWhen::from_popup(self.is_open.clone(), factory),
            );
        }
    }
    fn forget_child(&mut self, id: openapp_geo::WidgetId) {
        self.popup_host.forget(id);
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.popup_host.contribution()
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own: Size,
        _children: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        self.popup_host.placement(own.width)
    }

    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        if target != openapp_widget::AxActionTarget::Node {
            return openapp_widget::AxActionTable::default();
        }
        let Some(expanded) = self.accessibility().and_then(|node| node.state.expanded) else {
            return openapp_widget::AxActionTable::default();
        };
        let table =
            openapp_widget::AxActionTable::default().expansion(
                expanded,
                |action, ctx| match action {
                    openapp_a11y::AxExpandAction::Expand => self.open_popup(ctx),
                    openapp_a11y::AxExpandAction::Collapse => self.is_open.set(false),
                },
            );
        if !expanded {
            table.click(|ctx| {
                self.open_popup(ctx);
            })
        } else {
            table
        }
    }

    /// The band's floor (`crate::flex_helper::FIELD_BAND_FLOOR`) is
    /// the node's minimum: a declared `.width(..)` below it gets the floor (a
    /// `.min_width(..)` wins).
    ///
    /// The height twin: the trigger's height (the stock 28, or the
    /// text's when taller — the measure's own) is the minimum height.
    fn layout_style_resolved(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        self.length_context.capture(cascade);
        crate::flex_helper::floor_min_height(
            crate::flex_helper::floor_min_width(
                self.layout_style().resolve_spacing(&cascade.spacing),
                crate::flex_helper::FIELD_BAND_FLOOR,
            ),
            self.trigger_height(self.trigger_size(cascade)),
        )
    }

    // Card `w3-05`: the storage `.disabled(..)` writes, handed to the runtime's
    // DISABLED producer (focus, input, cursor, AX and paint read its bit).
    fn disabled_source(&self) -> Option<openapp_widget::MaybeSignal<bool>> {
        Some(self.disabled.clone())
    }
    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.length_context.capture(ctx.theme);
        let height = self.trigger_height(self.trigger_size(ctx.theme));
        let trigger = bounds.split_edge(openapp_geo::RectEdge::Top, height, 0.0).0;
        self.effects.prepare_box(
            ctx,
            trigger,
            self.frame_insets(),
            openapp_paint::Shadow::NONE,
        );
        // w5-145 — the armed ring under the frame's theme, before the calendar
        // anchors (the same slots over the same pack the paint resolves).
        crate::field_chrome::prepare_ring(&self.effects, &self.slots, TRIGGER_PACK, ctx.app_theme);
    }

    /// The trigger's shadow and focus ring reach outside it (the one field
    /// chrome's damage reach).
    fn paint_overflow(&self) -> openapp_geo::Insets {
        crate::field_chrome::overflow(&self.effects, &self.slots)
    }

    /// The calendar anchors past the ring the trigger is ARMED with
    /// under this frame's theme (prepared above), not past the damage union.
    fn anchor_reach(&self) -> openapp_geo::Insets {
        crate::field_chrome::anchor_reach(&self.effects, &self.slots)
    }

    /// The ink outside the bounds RIGHT NOW (the painted ring / shadow), the
    /// skip side of `paint_overflow`'s armed reach.
    fn ink_overflow(&self) -> openapp_geo::Insets {
        crate::field_chrome::ink_overflow(&self.effects)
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
            &openapp_style::defaults::trigger_slots(theme),
            crate::pseudo_state_paint::trigger_states(
                psr,
                crate::pseudo_state_paint::FocusRingOn::AnyFocus,
            ),
        )
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.geometry_bounds))
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.slots.base.as_ref()
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        crate::control_activation::popup_trigger(
            event,
            self.disabled.peek(),
            self.is_open.peek(),
            || self.geometry_bounds.get(),
            false,
            || self.open_popup(ctx),
        )
        .unwrap_or(EventResult::Ignored)
    }

    fn is_focusable(&self) -> bool {
        true
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        // Family 3: paint reads this node's PRODUCED bits through their
        // source, so a FOCUS_WITHIN flip repaints the ring.
        if let Some(source) = mount.arena().pseudo_state_source(mount.widget_id()) {
            mount.bind(&self.node_states, source);
        }
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn type_name(&self) -> &'static str {
        "DatePicker"
    }

    /// The closed DatePicker trigger box's width tracks the available width
    /// clamped to `[120, 220]`: 120 is its minimum, 220 its width
    /// when the parent gives none; a stretching or tight parent at or above
    /// 120 wins (the band is no cap). Height fits the text with the stock
    /// 28px floor. It is
    /// width-DEPENDENT, so it sources its first-class connected-tree size from a
    /// `width→Size` closure (mirror `Dropdown::measure_context`).
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let theme = ctx.theme();
        self.length_context.capture(theme);
        let height = self.trigger_height(self.trigger_size(theme));
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let width = input.width;
            let size = {
                Size {
                    width: width.map_or(220.0, |w| w.clamp(120.0, 220.0)),
                    height,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: size.height,
            })
        }))
    }

    /// DatePicker consents to keyboard activation (Space/Enter on a focused
    /// trigger reaches the runtime's activation arm). Same contract as
    /// [`crate::Dropdown`] / [`crate::Combobox`].
    fn activates_on_space_enter(&self) -> bool {
        true
    }

    /// **AccessKit accessibility-node override.** Publishes
    /// [`AxRole::ComboBox`](openapp_a11y::AxRole::ComboBox) (the closed-trigger
    /// field role — REUSES the existing variant, no a11y-crate edit), mirroring
    /// `Combobox::accessibility`. `state.expanded = Some(self.is_open.peek())`
    /// reads the widget's OWN self-managing open state; `value` =
    /// `Some(<trigger label>)`.
    ///
    /// Stubbing this to `None` fails the umbrella seam's role
    /// assertion (a name-only stub cannot pass).
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        // a11y-default-names Card F — pickers PUBLISH BY DEFAULT. Default
        // role ComboBox (a dropdown-style date trigger — the Dropdown /
        // Combobox sibling shape); name = explicit > labelled_by relation
        // (consumer-resolved) > unnamed (a11y_audit flags); value stays
        // the localized trigger label.
        let role = openapp_a11y::AxRole::ComboBox;
        let state = openapp_widget::AxState::default().with_expanded(Some(self.is_open.peek()));
        Some(
            openapp_widget::AccessibilityNode::new(role)
                .with_name(self.catalog_name.map(|name| name()))
                .with_value(Some(self.trigger_label()))
                .with_state(state),
        )
    }
}
