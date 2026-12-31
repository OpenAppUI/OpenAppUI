//! [`Dropdown<T>`] — a closed-list selector: a trigger that shows the selected
//! option's label and opens a popup listing the options.
//!
//! Opening writes one open signal; the popup mounts fresh content on each
//! open and stays anchored to the trigger while it is open.
//!
//! # Why this is NOT a Combobox wrapper (the settled fork — honor exactly)
//!
//! [`Combobox<T>`](crate::Combobox) is fundamentally a **text-input field**:
//! its paint renders an editable input + placeholder, it accepts
//! `Key::Character` / `Key::Backspace` to mutate a `text: Signal<String>`, and
//! `allow_freeform(false)` only changes ENTER semantics — it does NOT remove
//! the editable-text affordance. A [`Dropdown`] is a **non-editable
//! click-to-open trigger** that DISPLAYS the selected option's label and never
//! accepts typed characters. So Dropdown is an OWN control that REUSES the SAME
//! substrate Combobox uses (the [`Popup`] primitive + `mount_popup` + the
//! RadioGroup signal-selection idiom) without constructing any `Combobox`.
//!
//! # State model (state lives in signals)
//!
//! The selection is held in a caller-owned [`Signal<T>`] handle — the single
//! source of truth (the [`RadioGroup`](crate::RadioGroup) idiom). All three
//! trait methods take `&self`; the widget never mutates its own selection
//! field.
//!
//! - **(A) Closed-trigger label (paint).** `Dropdown::paint` reads the bound
//!   selection via the subscribing [`Signal::get`] (`self.selected.get()`),
//!   finds the matching option, and emits that option's label paragraph via
//!   `ctx.painter.draw_paragraph(..)` on the closed trigger (falling back to
//!   `placeholder` when no option matches). `.get()` (not `.peek()`) registers
//!   the paint-repaint edge so an external `selected.set_if_changed(B)` re-paints the
//!   trigger with B's label (the RadioGroup paint idiom, `radio.rs:489`).
//! - **(B) Selection write (interaction).** A row click / keyboard confirm
//!   routes through [`Dropdown::select`]: it writes `self.selected.set_if_changed(value)`
//!   — the single source of truth, and closes the
//!   popup (`is_open.set(false)`). Re-selecting the already-selected value is a
//!   no-op (gated by `T: Eq`): no `selected.set` (the
//!   verbatim RadioGroup gate, `radio.rs:304-309`).
//! - **(C) Open/close via the LIVE runtime popup stack.** `Dropdown::handle`'s
//!   MouseDown arm flips its OWN `is_open` and mounts a fresh popup via
//!   `is_open.set(true)` (the Combobox idiom,
//!   `combobox.rs:994-999`). `PopupWhen` (`event.rs:207`) is the
//!   production runtime-overlay seam — the runtime fills its queue via
//!   `EventCtx::new` on the real mount path, so the popup
//!   REALLY lands on the overlay stack (`runtime.rs:2358 popup_stack_depth`).
//!   **This is the REACTIVE-SWAP-P0-safe path:** open/close is driven by the
//!   widget's own `is_open` signal + the live popup stack — NOT a
//!   `dynamic()`/`show`/`crossfade` reactive node (the `finalize(queue)`
//!   enqueuer is DEAD on the prod mount path).
//!
//! # Accessibility (no `openapp-a11y` change)
//!
//! [`Dropdown::accessibility`] publishes [`AxRole::ComboBox`] UNCONDITIONALLY
//! (mirroring `Combobox::accessibility` but without an opt-in gate — the closed
//! trigger announces as a combobox whether or not a builder was called), with
//! `value` = the selected option's label read from `self.selected.peek()` (so
//! the published value tracks an external `selected.set_if_changed(B)` — the widget owns
//! NO private copy) and `state.expanded = Some(self.is_open.peek())`.
//! [`DropdownBody::accessibility`] publishes [`AxRole::ListBox`] when open
//! (carrying the selected option's label + 1-based position as its
//! name/value — the `collection_a11y` readout, since the option rows are
//! paint-only and cannot be per-option child nodes) and `None` when closed. The
//! roles
//! `AxRole::ComboBox` / `AxRole::ListBox` already ship with their accesskit
//! mappings — ZERO `openapp-a11y` change.
//!
//! # Construct
//!
//! Via [`dropdown`] (free-fn shorthand, the house convention beside
//! `radio_group` / `combobox`) or [`Dropdown::new`]:
//!
//! ```ignore
//! use openapp_widgets::dropdown;
//! use openapp_signals::Signal;
//!
//! #[derive(Clone, PartialEq, Eq)]
//! enum Pick { Alpha, Bravo }
//!
//! let selected = Signal::new(Pick::Alpha);
//! dropdown(selected)
//!     .option(Pick::Alpha, "Alpha")
//!     .option(Pick::Bravo, "Bravo")
//!     .placeholder("Pick one…");
//! ```

// The change-handler field is a boxed `dyn Fn` trait object; a type alias
// would not improve clarity. Mirror the Combobox/RadioGroup posture.
#![allow(clippy::type_complexity)]

use openapp_signals::SignalBinding;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::space::Rect;
use openapp_geo::{Alignment, Size, WidgetId};
use openapp_paint::{ParagraphPlacement as _, TextBox};
use openapp_platform::{Key, MouseButton};

#[cfg(any(test, feature = "__test-support"))]
use openapp_signals::ReadSignal;
use openapp_signals::Signal;

use openapp_widget::{
    EventCtx, EventResult, MaybeSignal, PaintCtx, Popup, PopupAnchor, Renderable, UiEvent, Widget,
};

/// The pre-preparation row pitch: the stock Small row at the
/// regular density, until the geometry resolves the cascade's. Test-only.
#[cfg(test)]
fn seed_row_pitch() -> f32 {
    openapp_style::defaults::row_pitch(
        openapp_style::TypeScale::baseline().small,
        &openapp_style::Density::regular(),
    )
}
#[cfg(test)]
fn popup_insets() -> openapp_geo::BoxInsets {
    openapp_geo::BoxInsets::new(
        openapp_geo::Insets::uniform(1.0),
        openapp_style::defaults::popup_list_padding(&openapp_style::SpacingScale::baseline()),
    )
}
#[cfg(test)]
use crate::popup_viewport::content_height as popup_content_height;

/// Maximum visible rows before the open popup body becomes vertically
/// scrollable. A taller option list is clamped to this height (also bounded by
/// the viewport in [`DropdownBody::layout`]) and scrolls via the wheel + a thin
/// thumb, so the popup never paints unreachable off-screen rows.
const MAX_VISIBLE_ROWS: f32 = 10.0;
// Width of the scrollbar thumb painted at the body's right edge when the list
// overflows.

/// The closed trigger's trailing disclosure glyph (the macOS pop-up-button
/// "opens a list" affordance) — a template icon: the one
/// place to swap it.
const TRIGGER_CHEVRON: openapp_icons::OpenIcon = openapp_icons::OpenIcon::ChevronDown;
/// The persistent SELECTED-option mark: a checkmark drawn at the selected
/// row's trailing edge (the macOS pop-up-button / NSMenu convention).
/// A mark, not a row wash, so the selection never reads as the
/// pointer-hover wash. A template icon.
const CHECK_MARK: openapp_icons::OpenIcon = openapp_icons::OpenIcon::Check;
/// A glyph's ink width per logical px of its icon box: the down chevron spans
/// 14 of 24 grid units (stroke included), the check mark 18.
const TRIGGER_CHEVRON_INK_PER_SIDE: f32 = 14.0 / 24.0;
/// See [`TRIGGER_CHEVRON_INK_PER_SIDE`].
const CHECK_MARK_INK_PER_SIDE: f32 = 18.0 / 24.0;
/// Trailing inset (logical px) between the checkmark glyph's right edge and the
/// row's trailing edge. Sized so the glyph clears the overflow scrollbar thumb
/// ([`crate::scroll::POPUP_THUMB_WIDTH`] + its 2px inset) when the list scrolls.
const CHECK_TRAILING_PAD: f32 = 6.0;

// ─────────────────────────────────────────────────────────────────────────
// DropdownOption<T> — one (value, label) pair (mirror RadioGroup's option).
// ─────────────────────────────────────────────────────────────────────────

/// One option in a [`Dropdown`]: the bound value + its display label.
///
/// `value` is written to the bound `Signal<T>` when this option is selected
/// (and compared against `selected.get()`/`selected.peek()` to decide which
/// label the closed trigger displays); `label` is the rendered text.
#[derive(Clone)]
struct DropdownOption<T> {
    /// The value written to the bound `Signal<T>` when this option is picked.
    value: T,
    /// The display label rendered on the closed trigger (when selected) and in
    /// the open popup-body row. Reactive: read where painted.
    label: MaybeSignal<String>,
}

// ─────────────────────────────────────────────────────────────────────────
// DropdownBody<T> — popup-content selectable list (mirror ComboboxBody<T>).
// ─────────────────────────────────────────────────────────────────────────

/// Inner widget rendered as the [`Popup`] content for a [`Dropdown`]: a
/// vertical list of selectable option rows. A row click routes through the
/// SAME `Dropdown::select` mechanism (it shares the `selected` / `is_open`
/// signals), so popup-row selection and any keyboard
/// confirm funnel through one code path. The popup wraps
/// THIS widget; the popup itself is the [`Popup`] primitive verbatim.
pub struct DropdownBody<T: Clone + Eq + 'static> {
    text_kind: openapp_paint::TextKind,
    text_slots: openapp_style::StyleSlots<openapp_style::StyleProps>,
    length_context: crate::typography::LengthContext,
    panel_style: Rc<openapp_widget::SurfaceChrome>,
    /// The built-in row label part (resting ink + type size).
    row_label_style: openapp_widget::LabelStyle,
    sizing: openapp_widget::LayoutStyle,
    /// The options snapshot (value + label), in declaration order. Shared by
    /// value with the outer [`Dropdown`] at popup-build time.
    options: Vec<DropdownOption<T>>,
    /// The caller-owned selection signal — shared with the outer [`Dropdown`]
    /// so a row click writes the SAME single source of truth.
    selected: SignalBinding<T>,
    highlighted_index: Signal<Option<usize>>,
    cursor: crate::row_cursor::RowCursor<'static, usize>,
    row_enabled: Option<std::rc::Rc<dyn Fn(&T) -> bool>>,
    last_committed: Signal<Option<usize>>,
    /// The outer [`Dropdown`]'s `is_open` flag — a row click flips it false so
    /// the trigger chrome restores to the closed state.
    is_open: Signal<bool>,
    /// Per-row rects from the current preparation pass, indexed by option
    /// position. Written by `paint()`, read by `handle()`'s MouseUp hit-test
    /// (the `ComboboxBody::row_bounds` pattern). Recorded in SCREEN space
    /// (already offset by [`Self::scroll`]), so the hit-test stays correct
    /// while scrolled. `RefCell` because `paint`/`handle` are `&self`.
    row_bounds: RefCell<Vec<Rect<openapp_geo::space::Committed>>>,
    /// Read-only binding to the runtime's committed bounds.
    geometry_bounds: openapp_widget::GeometryBounds,
    /// Runtime-owned declared scroll viewport.
    scroll: openapp_widget::ScrollController,
    /// Canonical derived local viewport geometry, shared by paint and input;
    /// live style/model inputs are evaluated once per actual invalidation.
    viewport: Rc<openapp_widget::PreparedGeometry<crate::popup_viewport::PopupViewport>>,
    #[cfg(any(test, feature = "__test-support"))]
    viewport_evaluations: Rc<Cell<usize>>,
    /// The option rows' pointer state — the RUNTIME writes it through this
    /// body's item host (`MountCtx::item_host`): the row under
    /// the pointer and the row a held press is on. A pointer over the panel's
    /// padding or a disabled row is over no row. The host moves
    /// `highlighted_index` with it, so the keys step on from the hovered row;
    /// a pointer-set highlight leaves with the pointer (fork F2).
    pointer: openapp_widget::ItemPointerState<usize>,
}

/// One selection commit for the trigger and popup body. Eligibility precedes
/// both the equality check and dismissal; choosing the current value closes
/// without writing a redundant selection notification.
fn commit_selection<T: Clone + Eq>(
    options: &[DropdownOption<T>],
    enabled: Option<&dyn Fn(&T) -> bool>,
    selected: &SignalBinding<T>,
    is_open: &Signal<bool>,
    index: usize,
) {
    let Some(option) = options.get(index) else {
        return;
    };
    if enabled.is_some_and(|enabled| !enabled(&option.value)) {
        return;
    }
    if selected.peek() != option.value {
        selected.set_if_changed(option.value.clone());
    }
    is_open.set(false);
}

impl<T: Clone + Eq + 'static> DropdownBody<T> {
    /// The option rows as the item host's geometry: the padded content's top
    /// moved by the LIVE scroll offset (clamped as preparation clamps it), at
    /// the prepared row pitch — so a wheel under a still pointer re-resolves
    /// the row now under it (the runtime re-resolves right after the wheel
    /// moved the offset, before any preparation).
    fn item_geometry(&self) -> openapp_widget::ItemGeometry {
        crate::popup_viewport::PopupViewport::items(
            &self.viewport,
            &self.geometry_bounds,
            &self.scroll,
            self.options.len(),
        )
    }

    fn row_is_enabled(&self, index: usize) -> bool {
        self.options.get(index).is_some_and(|option| {
            self.row_enabled
                .as_ref()
                .is_none_or(|enabled| enabled(&option.value))
        })
    }

    fn navigate(&self, step: crate::row_cursor::RowStep) {
        let height = self.viewport_geometry().row_height;
        let inset = self
            .viewport_insets()
            .combined()
            .expand(Size::default())
            .height;
        let viewport = self.viewport_geometry().height();
        let _ = self.cursor.step(
            &crate::row_cursor::IndexRows(self.options.len()),
            step,
            crate::row_cursor::page_size(viewport - inset, height),
            |index| self.row_is_enabled(index),
        );
        // w7-15b — the highlight's row is the viewport's declared follow: the
        // engine reveals it at this frame's commit.
    }

    /// The popup panel's border + padding bands. The padding default is the
    /// stock pack `defaults::popup_list_padding` over the cascade's spacing
    /// ramp; a panel-style `padding` overrides it.
    fn popup_metrics(
        &self,
        theme: &openapp_style::ComputedStyle,
    ) -> crate::popup_viewport::PopupMetrics {
        crate::popup_viewport::PopupMetrics::resolve(
            theme,
            &self.panel_style,
            &self.row_label_style,
        )
    }

    fn viewport_geometry(&self) -> crate::popup_viewport::PopupViewport {
        self.viewport
            .get()
            .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
    }

    fn viewport_insets(&self) -> openapp_geo::BoxInsets {
        self.viewport_geometry().insets
    }

    /// Perform one user selection of option `idx` through the SAME production
    /// `select` mechanism the outer [`Dropdown`] uses: if it is NOT already the
    /// selected value, write the bound signal, then
    /// close the popup. Re-selecting the current option is a no-op (gated by
    /// `T: Eq`). Mirrors [`Dropdown::select`] (so a row click and a
    /// trigger-driven select route through identical wiring).
    fn select(&self, idx: usize) {
        commit_selection(
            &self.options,
            self.row_enabled.as_deref(),
            &self.selected,
            &self.is_open,
            idx,
        );
    }

    /// Test-only: construct an OPEN popup body directly (the runtime normally
    /// builds it via [`Dropdown::build_dropdown_popup`]). Lets the scroll / clip
    /// behavioral tests drive `paint` / `handle` without standing up the live
    /// popup mount stack. Mirrors the `*_for_test` convention.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn new_for_test(options: Vec<(T, String)>, selected: impl Into<SignalBinding<T>>) -> Self {
        let selected: SignalBinding<T> = selected.into();
        let initial = options
            .iter()
            .position(|(value, _)| *value == selected.peek());
        let highlighted_index = Signal::new(initial);
        DropdownBody {
            text_kind: openapp_paint::TextKind::Label,
            text_slots: openapp_style::StyleSlots::default(),
            length_context: Default::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            panel_style: Rc::new(openapp_widget::SurfaceChrome::default()),
            row_label_style: openapp_widget::LabelStyle::new(),
            options: options
                .into_iter()
                .map(|(value, label)| DropdownOption {
                    value,
                    label: label.into(),
                })
                .collect(),
            selected,
            cursor: crate::row_cursor::RowCursor::from_signal(highlighted_index.clone(), false),
            highlighted_index,
            row_enabled: None,
            last_committed: Signal::new(initial),
            is_open: Signal::new(true),
            row_bounds: RefCell::new(Vec::new()),
            geometry_bounds: openapp_widget::GeometryBounds::default(),
            scroll: openapp_widget::ScrollController::new(),
            viewport: Rc::new(openapp_widget::PreparedGeometry::default()),
            #[cfg(any(test, feature = "__test-support"))]
            viewport_evaluations: Rc::new(Cell::new(0)),
            pointer: openapp_widget::ItemPointerState::new(),
        }
    }

    /// Test-only: the current self-managed vertical scroll offset (logical px).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn scroll_offset_for_test(&self) -> f32 {
        self.scroll.offset_signal().peek().y
    }

    /// Test-only: the list's scroll viewport controller — a wheel
    /// witness mounts the body, drives the wheel through the real dispatcher
    /// and reads the offset here.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn scroll_controller_for_test(&self) -> openapp_widget::ScrollController {
        self.scroll.clone()
    }

    /// Test-only: the option index currently under the mouse pointer (the
    /// pointer-hover row), or `None` when the pointer is between rows / off the
    /// list. Lets the hover-highlight witness assert the `MouseMove` → row-index
    /// mapping in isolation without reading the paint stream.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn hovered_row_for_test(&self) -> Option<usize> {
        // w6-05b1 — the runtime's pointer state (the item host's hovered row).
        self.pointer.peek().hovered
    }

    /// Test-only: force the body's open flag. The runtime normally shares this
    /// `is_open` `Signal` with the outer [`Dropdown`] (a row click flips it
    /// false to dismiss the popup); a directly-constructed
    /// [`Self::new_for_test`] body starts OPEN, so the a11y coverage witness
    /// uses this to drive the `accessibility()` open/closed emission arms (the
    /// closed body publishes no node). Mirrors the `*_for_test` convention.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn set_open_for_test(&self, open: bool) {
        self.is_open.set(open);
    }
}

impl<T: Clone + Eq + 'static> Renderable for DropdownBody<T> {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.length_context.capture(&ctx.theme);
        let geometry = self.viewport_geometry();
        let (font_size, row_height) = (geometry.font_size, geometry.row_height);
        // The body's own box — the anchor the per-option AX item rects are
        // expressed relative to (see `cached_bounds`).
        // Card `w3-21`: the row LABEL part's ink overrides the resting rows'.
        let fg = self
            .row_label_style
            .resolve_color(ctx.theme.ink(ctx.app_theme()), ctx.app_theme());
        // THE occluding popup panel (w3-38): the opaque floor, the rule-ink
        // frame, `radius.lg` — `panel_style` overrides it.
        self.panel_style.paint(
            ctx,
            bounds,
            crate::surface_fallback::popup_panel_default(ctx.app_theme()),
        );

        // Subscribe to the selection so the open list re-paints when it
        // changes (e.g. an external write while the popup is open).
        let selected_val = self.selected.get();

        // The lit row is the cursor — moved by the keys and by the pointer
        // (the item host's `moves_cursor`; a pointer-set highlight leaves with
        // the pointer).
        let looks = crate::pseudo_state_paint::popup_list_looks(&ctx.theme, ctx.app_theme());
        let highlighted_index = self.highlighted_index.get();

        let viewport_h = geometry.height();
        // Clip the rows to the popup interior so a scrolled-out row is hidden
        // (never the unreachable off-screen overdraw of the v0.1 body).
        ctx.painter.save();
        let clip = geometry.clip_in(&self.geometry_bounds);
        ctx.painter.clip_rrect(clip.band, clip.corner_radius);

        let top = bounds.origin.y;
        for (idx, opt) in self.options.iter().enumerate() {
            let Some(row) = self.row_bounds.borrow().get(idx).copied() else {
                continue;
            };
            let y = row.origin.y;
            // Skip painting rows fully outside the viewport, but still record
            // their (screen-space) rects so the hit-test indexing stays aligned
            // with `self.options` — an off-screen rect can never contain a
            // click delivered inside the popup bounds.
            if y + row_height > top && y < top + viewport_h {
                ctx.painter.save();
                ctx.painter.clip_rect(row);
                // The row FILL is the highlight — the cursor's row — painted
                // through the one item
                // paint door as the row's SELECTED item (card `w3-03`: the
                // focused selection pair, its label and checkmark inked
                // `on_selection`). The committed option is marked separately by
                // the trailing checkmark (below), never a fill.
                let highlighted = self.row_is_enabled(idx) && highlighted_index == Some(idx);
                openapp_widget::paint_item(
                    ctx,
                    row,
                    0.0,
                    openapp_widget::ItemState::default().with_selected(highlighted),
                    &looks,
                    |_| {},
                );
                let fg = if highlighted {
                    looks.selected.ink(ctx.app_theme())
                } else {
                    fg
                };
                // The label is CLAMPED to one ellipsized line inside the band
                // the trailing checkmark zone leaves — an unbounded
                // `from_simple_string` let a long label run underneath the
                // right-aligned selected-mark (the Support-Desk requester
                // finding). The reservation is constant-width (glyph + pads)
                // so unselected rows truncate at the same x as the selected
                // one and the column of labels stays ragged-free.
                let check_side = crate::glyph_icon::glyph_side(font_size);
                let check_ink_w = check_side * CHECK_MARK_INK_PER_SIDE;
                let check_reserve = check_ink_w + CHECK_TRAILING_PAD + 6.0;
                let label_w = (row.size.width - 6.0 - check_reserve).max(0.0);
                let para = crate::typography::paragraph_with_options(
                    &crate::typography::picker_text_cascade(
                        &ctx.theme,
                        &self.text_slots,
                        self.text_kind,
                        openapp_style::PseudoStates::default(),
                    ),
                    &opt.label.get(),
                    font_size,
                    fg,
                    label_w,
                    openapp_text::ParagraphOptions::default()
                        .with_max_lines(Some(1))
                        .with_ellipsis(true),
                    ctx.direction,
                )
                .with_text_kind(self.text_kind);
                ctx.painter.save();
                ctx.painter.clip_rect(
                    self.geometry_bounds.to_committed_visual_rect(
                        self.geometry_bounds.visual(
                            self.geometry_bounds.to_local_rect(row),
                            self.geometry_bounds
                                .to_local_rect(openapp_geo::space::Rect::new(
                                    row.origin.x + 6.0,
                                    row.origin.y,
                                    label_w,
                                    row_height,
                                )),
                        ),
                    ),
                );
                let band = openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(row.origin.x + 6.0, row.origin.y),
                    size: Size {
                        width: label_w,
                        height: row_height,
                    },
                };
                let band =
                    self.geometry_bounds
                        .to_committed_visual_rect(self.geometry_bounds.visual(
                            self.geometry_bounds.to_local_rect(row),
                            self.geometry_bounds.to_local_rect(band),
                        ));
                ctx.painter.draw_paragraph(
                    &para,
                    para.origin_in(
                        band,
                        TextBox::CapBand,
                        if ctx.direction.is_rtl() {
                            Alignment::CenterRight
                        } else {
                            Alignment::CenterLeft
                        },
                    ),
                );
                ctx.painter.restore();
                // Persistent SELECTED mark: a checkmark flush against the
                // row's trailing edge (macOS pop-up-button / NSMenu convention),
                // its INK right-aligned clear of the overflow scrollbar thumb.
                if opt.value == selected_val {
                    crate::glyph_icon::draw_glyph_icon(
                        ctx.painter,
                        ctx.scale_factor,
                        CHECK_MARK,
                        openapp_geo::space::Point::new(
                            self.geometry_bounds
                                .to_committed_visual_rect(self.geometry_bounds.visual(
                                    self.geometry_bounds.to_local_rect(row),
                                    self.geometry_bounds.to_local_rect(
                                        openapp_geo::space::Rect::new(
                                            row.origin.x + row.size.width
                                                - CHECK_TRAILING_PAD
                                                - check_ink_w * 0.5,
                                            row.origin.y,
                                            0.0,
                                            0.0,
                                        ),
                                    ),
                                ))
                                .origin
                                .x,
                            row.origin.y + row_height * 0.5,
                        ),
                        check_side,
                        fg,
                        false,
                    );
                }
                ctx.painter.restore();
            }
        }
        ctx.painter.restore();

        // The popup ListBox itself holds keyboard focus. Its ring follows
        // the same stock focus-visible contract as other collection holders,
        // inside the panel so it never changes anchor/overflow geometry.
        let (ring, _) = crate::pseudo_state_paint::default_focus_ring(
            crate::pseudo_state_paint::read_pseudo_state(ctx),
            ctx.app_theme(),
        );
        let radius = ctx.app_theme().radius.lg;
        self.panel_style.paint_outline(
            ctx,
            bounds,
            radius,
            ring.inside(),
            openapp_geo::Insets::ZERO,
        );
    }
}

impl<T: Clone + Eq + 'static> openapp_widget::Sizable for DropdownBody<T> {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl<T: Clone + Eq + 'static> DropdownBody<T> {
    fn apply_ax_item(&self, key: u64, action: openapp_a11y::AxItemAction) {
        if let openapp_a11y::AxItemAction::Click = action {
            // w6-05b1 — the item names its option by `ax_key(position)` (a
            // stale node names none).
            if let Some((index, _)) = openapp_widget::row_of_ax_key(
                &crate::row_keys::PositionKeys(self.options.len()),
                key,
            ) {
                self.select(index);
            }
        }
    }
}

impl<T: Clone + Eq + 'static> Widget for DropdownBody<T> {
    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        let openapp_widget::AxActionTarget::Item(key) = target else {
            return openapp_widget::AxActionTable::default();
        };
        openapp_widget::AxActionTable::default()
            .click(move |_ctx| self.apply_ax_item(key, openapp_a11y::AxItemAction::Click))
    }

    fn layout_style_resolved(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        self.length_context.capture(cascade);
        self.layout_style().resolve_spacing(&cascade.spacing)
    }

    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let theme = ctx.theme();
        self.length_context.capture(theme);
        let metrics = self.popup_metrics(theme);
        let count = self.options.len();
        let height = metrics.content_height(count.min(MAX_VISIBLE_ROWS as usize));
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let width = input.width;
            let size = {
                Size {
                    width: width.unwrap_or(220.0).clamp(120.0, 220.0),
                    height,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: size.height,
            })
        }))
    }

    fn paint_overflow(&self) -> openapp_geo::Insets {
        self.panel_style.overflow(openapp_paint::Shadow::NONE)
    }

    /// focus-outline — the ink outside the bounds RIGHT NOW (the painted
    /// ring / shadow), the skip side of `paint_overflow`'s armed reach.
    fn ink_overflow(&self) -> openapp_geo::Insets {
        self.panel_style.ink_overflow()
    }

    /// The open list is a scroll viewport the runtime
    /// drives (`EdgePolicy::Chain`; its chain ends at the overlay root) and
    /// commits: the viewport is the panel, the content its rows plus insets.
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.scroll_viewport(
            openapp_widget::ScrollViewport::new(
                &self.scroll,
                openapp_widget::ScrollAxes::Vertical,
                openapp_widget::EdgePolicy::Chain,
            )
            .scrollbar(
                openapp_widget::ScrollbarKind::Indicator,
                openapp_widget::ScrollbarMode::Always,
            )
            .extent(|list: &Self, ctx, bounds| Size {
                width: bounds.size.width,
                height: list
                    .popup_metrics(ctx.theme)
                    .content_height(list.options.len()),
            })
            // w7-15b — the highlighted (on open: the selected) row, with
            // the list's insets, is kept in view by the engine: revealed
            // when it changes, never re-revealed against the user's wheel.
            .follow(|list: &Self, ctx, bounds| {
                let index = list.highlighted_index.get()?;
                // w6-05b1 — "hover doesn't scroll, keys do": the row the
                // pointer rests on (the pointer moved the highlight there)
                // is not followed.
                if list.pointer.peek().hovered == Some(index) {
                    return None;
                }
                let metrics = list.popup_metrics(ctx.theme);
                let row_height = metrics.row_height;
                let inset = metrics.content_height(0);
                Some(
                    openapp_geo::space::Rect::<openapp_geo::space::Content>::new(
                        0.0,
                        index as f32 * row_height,
                        bounds.size.width,
                        row_height + inset,
                    ),
                )
            }),
        );
        // w6-05b1 — the option rows are this body's ITEMS: the runtime
        // resolves the row under the pointer (inside the panel's clipped
        // interior, at the prepared row pitch) and moves the ONE highlight
        // with it.
        mount.item_host(
            openapp_widget::ItemHost::new(
                &self.pointer,
                |list: &Self| {
                    Rc::new(crate::row_keys::PositionKeys(list.options.len()))
                        as Rc<dyn openapp_widget::RowKeys<usize>>
                },
                |list: &Self, _bounds| list.item_geometry(),
            )
            .enabled(|list: &Self, row: &usize| list.row_is_enabled(*row))
            .moves_cursor(&self.highlighted_index),
        );
    }

    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.length_context.capture(ctx.theme);
        let geometry = self.viewport_geometry();
        self.panel_style
            .prepare_box(ctx, bounds, geometry.insets, openapp_paint::Shadow::NONE);
        let row_height = geometry.row_height;
        let popup_content = geometry.content_in(&self.geometry_bounds);
        let selected_val = self.selected.get();
        let committed = self
            .options
            .iter()
            .position(|option| option.value == selected_val);
        if self.last_committed.peek() != committed {
            self.last_committed.set_if_changed(committed);
            self.highlighted_index.set_if_changed(committed);
        }
        // F2 / F9 — the cursor is seeded with the committed option on open
        // (above); a cursor the pointer took back stays empty.
        self.cursor.reconcile(
            &crate::row_cursor::IndexRows(self.options.len()),
            false,
            |index| self.row_is_enabled(index),
        );
        // Scroll geometry: the content is `content_h` tall, the visible window
        // is `viewport_h`. Clamp the self-managed offset into range (the list
        // may have shrunk since the last scroll), subscribing so a wheel scroll
        // re-paints.
        let content_h = geometry.content_height(self.options.len());
        let viewport_h = geometry.height();
        let max_scroll = (content_h - viewport_h).max(0.0);
        // w5-14b — the extents are the declaration's (committed before this
        // preparation, from the same metrics).
        let raw_scroll = self.scroll.offset_signal().get().y;
        let scroll = if raw_scroll.is_finite() {
            raw_scroll.clamp(0.0, max_scroll)
        } else {
            0.0
        };

        *self.row_bounds.borrow_mut() = (0..self.options.len())
            .map(|index| openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(
                    popup_content.origin.x,
                    popup_content.origin.y - scroll + index as f32 * row_height,
                ),
                size: Size {
                    width: popup_content.size.width,
                    height: row_height,
                },
            })
            .collect();
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(crate::popup_viewport::PopupViewport::binding(
            &self.geometry_bounds,
            &self.viewport,
            self.panel_style.clone(),
            self.row_label_style.clone(),
            #[cfg(any(test, feature = "__test-support"))]
            self.viewport_evaluations.clone(),
        ))
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        match event {
            UiEvent::KeyDown {
                key,
                modifiers,
                repeat,
                ..
            } => {
                if let Some(step) = crate::row_cursor::RowStep::for_key(key, *modifiers, false) {
                    self.navigate(step);
                    return EventResult::Handled;
                }
                if matches!(key, Key::Enter | Key::Space) {
                    // The key that opened the list may still be held: only a
                    // fresh press chooses.
                    if *repeat {
                        return EventResult::Handled;
                    }
                    self.cursor.reconcile(
                        &crate::row_cursor::IndexRows(self.options.len()),
                        false,
                        |index| self.row_is_enabled(index),
                    );
                    // The cursor's row — after a hover, the hovered row (F1).
                    if let Some(index) = self.highlighted_index.peek() {
                        self.select(index);
                    }
                    return EventResult::Handled;
                }
                EventResult::Ignored
            }
            // The release selects the row the RUNTIME resolved under the
            // pointer (this body's item host, before this dispatch).
            UiEvent::MouseUp {
                button: MouseButton::Left,
                ..
            } => {
                if let Some(i) = self.pointer.peek().hovered {
                    self.select(i);
                    return EventResult::Handled;
                }
                EventResult::Ignored
            }
            _ => EventResult::Ignored,
        }
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn type_name(&self) -> &'static str {
        "DropdownBody"
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}

    /// Family 3 — the open list is a focusable LISTBOX: the popup autofocuses
    /// it, so keyboard focus lives inside the popup (the trapping scope blurs
    /// the trigger) and the trigger rings through FOCUS_WITHIN. Its keys still
    /// arrive through the runtime's non-spatial popup key router.
    fn is_focusable(&self) -> bool {
        true
    }

    /// Publishes a [`AxRole::ListBox`](openapp_a11y::AxRole::ListBox) node when the popup body is open
    /// (`is_open == true`); returns `None` otherwise. The outer [`Dropdown`]'s
    /// `accessibility()` reports the combobox shell; the popup-stack walk
    /// attaches this listbox as a child of the popup root.
    ///
    /// **The selection readout.** The option rows are paint-only (a
    /// `DropdownBody` mints no per-row arena children, so per-option
    /// `ListBoxOption` nodes cannot exist without destroying the shared-body
    /// idiom); the listbox node instead carries the live selection audibly, the
    /// `crate::collection_a11y` pattern shared with the flat collections. The
    /// container (`crate::collection_a11y::container_node`)
    /// carries no name and is never selected; its `value` speaks the selected
    /// option's 1-based position within the option set (`"Row 2 of 5"`), and
    /// the selected option is its own `ListBoxOption` item. The
    /// `.peek()` is non-subscribing (the paint-side read owns the edge); the
    /// body's paint reads `self.selected.get()` to highlight the
    /// selected row, so a selection flip repaints AND republishes this node.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        if !self.is_open.peek() {
            return None;
        }
        let selected_val = self.selected.peek();
        let selected_idx = self.options.iter().position(|o| o.value == selected_val);
        let value = crate::collection_a11y::collection_value(
            usize::from(selected_idx.is_some()),
            selected_idx,
            self.options.len(),
        );
        // The NS-tier container door (heat 1 / U6-4): the readout in `value`,
        // no name, never selected — the selected option is its own item.
        Some(crate::collection_a11y::container_node(
            openapp_a11y::AxRole::ListBox,
            Some(value),
        ))
    }

    /// **container-item-nodes (a11y-airtight) — per-option `ListBoxOption`
    /// children WHEN OPEN.** The open popup body enumerates its options as
    /// `ListBoxOption` nodes (trivial names — options are their own labels),
    /// each carrying the live selected verdict + its 1-based position, so a
    /// VoiceOver user walks the options, hears which is selected + "2 of 5", and
    /// presses one to commit it — the developer writes ZERO a11y code.
    ///
    /// Returns `None` when the body is closed (`is_open == false`), matching the
    /// [`Self::accessibility`] open-gate — the publish engine then sheds every
    /// item id this body owns (no ghost options survive a close). `key` =
    /// `position` = the option's declaration index (the position-keyed
    /// `Self::select` path the pointer arm uses). Peeked (non-subscribing).
    ///
    /// **GEOMETRY.** Each option's [`openapp_a11y::AxItem::rect`] is its OWN
    /// painted row — the `Self::row_bounds` entry preparation produced and the
    /// MouseUp/MouseMove arms hit-test — folded to widget-local (the body's own
    /// box, the shared committed bounds) by
    /// `crate::collection_a11y::item_rect_local`. Because `row_bounds` is
    /// already offset by the `Self::scroll` viewport, a scrolled list
    /// republishes MOVED frames, so the AT cursor box tracks the rows it reads.
    /// A row scrolled fully out of the body keeps a real (off-viewport) frame —
    /// honest geometry the ScrollIntoView leg can act on — while an UNPAINTED
    /// body (no rects cached yet) publishes frameless.
    fn accessibility_items(&self) -> Option<openapp_a11y::AxItemCollection> {
        if !self.is_open.peek() {
            return None;
        }
        let selected_val = self.selected.peek();
        let selected_idx = self.options.iter().position(|o| o.value == selected_val);
        let painted_bounds = self.geometry_bounds.peek().unwrap_or_default();
        let rows = self.row_bounds.borrow();
        // w6-05b1 — through the ONE accessibility-item door.
        let keys = crate::row_keys::PositionKeys(self.options.len());
        let items: Vec<_> = self
            .options
            .iter()
            .enumerate()
            .filter_map(|(i, opt)| {
                openapp_widget::ax_item(
                    &keys,
                    &i,
                    crate::collection_a11y::item_node_full(
                        openapp_a11y::AxRole::ListBoxOption,
                        Some(opt.label.peek()),
                        selected_idx == Some(i),
                        None,
                        None,
                    ),
                    // The option's OWN frame, from the SAME `row_bounds` row paint
                    // drew the label in and the item host resolves.
                    rows.get(i)
                        .and_then(|r| crate::collection_a11y::item_rect_local(painted_bounds, *r)),
                )
            })
            .collect();
        Some(openapp_widget::ax_items(&keys, items))
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Dropdown<T> — the closed-list selector (the trigger surface).
// ─────────────────────────────────────────────────────────────────────────

/// A self-managing closed-list selector over a generic
/// value type `T`. The closed trigger DISPLAYS the
/// currently-selected option's label; a click mounts a [`Popup`]
/// listing the options. Selection is signal-backed
/// (caller-owned [`Signal<T>`], bound via [`Self::new`] / [`dropdown`]);
/// the widget holds the signal handle, not a `T` field,
/// and all trait methods take `&self`.
///
/// `T: Clone + Eq + 'static`: `Eq` makes the re-select no-op gate
/// (`self.selected.peek() == opt.value`) and the closed-trigger label lookup
/// decidable; `Clone` lets each `.option(value, …)` own its `T` and lets the
/// handler receive `&T` (verbatim the RadioGroup bound, `radio.rs:157`).
///
/// Construct via [`dropdown`] (free-fn shorthand) or [`Dropdown::new`]. NOT a
/// [`Combobox`](crate::Combobox) wrapper — see the module docs.
pub struct Dropdown<T: Clone + Eq + 'static> {
    text_kind: openapp_paint::TextKind,
    panel_style: openapp_widget::SurfaceChrome,
    /// The built-in row label part (resting ink + type size).
    row_label_style: openapp_widget::LabelStyle,
    sizing: openapp_widget::LayoutStyle,
    row_enabled: Option<std::rc::Rc<dyn Fn(&T) -> bool>>,
    highlighted_index: Signal<Option<usize>>,
    cursor: crate::row_cursor::RowCursor<'static, usize>,
    /// focus-outline — the retained outline reach `paint_overflow` reads.
    effects: openapp_widget::SurfacePaintState,
    /// This node's pseudo-state bits as a signal (the arena's
    /// `pseudo_state_source`, taken at mount). Paint reads through it so a
    /// `FOCUS_WITHIN` flip — the popup's content gaining / losing focus, which
    /// the runtime marks nothing dirty for — repaints the trigger's ring
    /// (family 3). `None` until mounted.
    node_states: openapp_widget::MountBound<openapp_widget::PseudoBits>,
    /// The options, in declaration order. Immutable post-construction (each
    /// `.option(..)` appends).
    options: Vec<DropdownOption<T>>,

    /// The selected value. State lives in a caller-owned
    /// `SignalBinding<T>` into the caller's source. This is the single source
    /// of truth — `paint()` reads it (which label the closed trigger shows) and
    /// `select()` writes the chosen option's value back to it.
    selected: SignalBinding<T>,

    /// **SELF-MANAGED open state.** An internal `is_open: Signal<bool>`
    /// (default `false`) the widget reads in its own paint/handle/accessibility
    /// — NOT a reactive-swap `dynamic()` node (which is DEAD on the prod mount
    /// path per the REACTIVE-SWAP P0 caveat). `handle` flips it true + mounts
    /// the popup; the popup's dismiss handler flips it back false.
    is_open: Signal<bool>,
    popup_host: crate::owner_popup::OwnerPopup,

    /// Placeholder text shown on the closed trigger when no option matches the
    /// bound value.
    placeholder: Option<MaybeSignal<String>>,

    /// Whether the dropdown is disabled (`.disabled(..)`), the
    /// `impl Into<MaybeSignal<bool>>` builder mirroring the RadioGroup sibling.
    /// Default `MaybeSignal::value(false)`.
    is_disabled: MaybeSignal<bool>,

    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,

    /// Read-only binding to the runtime's committed bounds.
    geometry_bounds: openapp_widget::GeometryBounds,

    /// The trigger's row (`field_chrome::trigger_row`),
    /// stamped at layout; paint and the press hit-test read it.
    trigger_row: Rc<Cell<f32>>,

    /// **The closed trigger's style slots** — resolved over
    /// [`openapp_style::defaults::trigger_slots`] by the one
    /// resolver, for the trigger box, its label ink and label size.
    slots: openapp_style::StyleSlots<openapp_style::StyleProps>,
}

impl<T: Clone + Eq + 'static> Dropdown<T> {
    /// Treat the chosen value and candidate labels as data text; default is Label.
    pub fn content(mut self) -> Self {
        self.text_kind = openapp_paint::TextKind::Content;
        self
    }

    /// Style the built-in popup rows' label — a
    /// [`LabelStyle`](openapp_widget::LabelStyle) part: the resting rows' ink
    /// (a highlighted row keeps the selection pair's) and the rows' type size
    /// (unset or invalid: the Small step), read by the rows' measure AND paint.
    /// The trigger's text keeps its own typography.
    pub fn row_label_style(mut self, style: openapp_widget::LabelStyle) -> Self {
        self.row_label_style = style;
        self
    }

    /// Override the popup panel background, border, radius and shadow.
    /// Unset fields retain their defaults; supplied fields can be reactive.
    pub fn panel_style(mut self, style: openapp_widget::SurfaceStyle) -> Self {
        self.panel_style = openapp_widget::SurfaceChrome::new(style);
        self
    }

    /// Set a live row eligibility predicate. Navigation and activation consult
    /// current row data (or stable node identity), never a child's paint state.
    pub fn row_enabled(mut self, predicate: impl Fn(&T) -> bool + 'static) -> Self {
        self.row_enabled = Some(std::rc::Rc::new(predicate));
        self
    }

    /// The dropdown's cursor — the open list's highlighted row, which the
    /// arrows and the pointer both move (read-only). It is not the committed
    /// value: that is `Self::selection_signal`.
    /// Test observer: the cursor is internal popup state, not app API.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn cursor_signal(&self) -> ReadSignal<Option<usize>> {
        self.highlighted_index.read_only()
    }

    /// **Test-support detached writer** for the highlighted row: for a
    /// fixture that seeds it after the widget has moved into the tree (the
    /// read side is the read-only getter above).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn highlighted_index_writer_for_test(&self) -> impl Fn(Option<usize>) + 'static + use<T> {
        let cell = self.highlighted_index.clone();
        move |value| cell.set(value)
    }

    /// Construct a `Dropdown` bound to the caller-owned `selected` signal.
    ///
    /// Accept a whole Signal or an existing SignalBinding projection. The
    /// binding is the source of truth: `paint()` reads it (which
    /// label the closed trigger shows) and `select()` writes the chosen
    /// option's value back to it. Append options via [`Self::option`].
    pub fn new(selected: impl Into<SignalBinding<T>>) -> Self {
        let selected: SignalBinding<T> = selected.into();
        let highlighted_index = Signal::new(None);
        Self {
            text_kind: openapp_paint::TextKind::Label,
            effects: openapp_widget::SurfacePaintState::default(),
            node_states: openapp_widget::MountBound::new(),
            sizing: openapp_widget::LayoutStyle::default(),
            row_enabled: None,
            cursor: crate::row_cursor::RowCursor::from_signal(highlighted_index.clone(), true),
            highlighted_index,
            panel_style: openapp_widget::SurfaceChrome::default(),
            row_label_style: openapp_widget::LabelStyle::new(),
            options: Vec::new(),
            selected,
            is_open: Signal::new(false),
            popup_host: Default::default(),
            placeholder: None,
            is_disabled: MaybeSignal::value(false),
            // GAPS G14 — no AT-name override by default (announces via value).
            ax: openapp_widget::AxDecl::default(),
            geometry_bounds: openapp_widget::GeometryBounds::default(),
            trigger_row: Rc::new(Cell::new(openapp_style::stock_literals::CLOSED_FIELD_ROW)),
            // CARD B6 — no trigger override by default (identity → token defaults).
            slots: openapp_style::StyleSlots::default(),
        }
    }

    /// Access the authoritative selection signal; clones share the same state.
    /// Test observer: the app holds the signal it passed in;
    /// gated like `NumberField::value_signal`.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn selection_signal(&self) -> ReadSignal<T> {
        self.selected.read_only()
    }

    /// Append an option with the given `value` + display `label`.
    pub fn option(mut self, value: T, label: impl Into<MaybeSignal<String>>) -> Self {
        self.options.push(DropdownOption {
            value,
            label: label.into(),
        });
        self
    }

    /// Set the full options list at once (replacing any appended via
    /// [`Self::option`]). Each label is reactive:
    /// a `Signal` / `derived` label follows a live language change.
    pub fn options(mut self, options: Vec<(T, MaybeSignal<String>)>) -> Self {
        self.options = options
            .into_iter()
            .map(|(value, label)| DropdownOption { value, label })
            .collect();
        self
    }

    /// Set the placeholder shown on the closed trigger when no option matches
    /// the bound value.
    pub fn placeholder(mut self, text: impl Into<MaybeSignal<String>>) -> Self {
        self.placeholder = Some(text.into());
        self
    }

    /// Set the disabled state (`impl Into<MaybeSignal<bool>>`, static or
    /// reactive), mirroring the RadioGroup sibling.
    pub fn disabled(mut self, disabled: impl Into<MaybeSignal<bool>>) -> Self {
        self.is_disabled = disabled.into();
        self
    }

    /// **(B) Mechanism B — selection write + `T: Eq` no-op gate.**
    ///
    /// Perform one user selection of option `idx`: if it is NOT already the
    /// selected value, write `self.    /// truth and close the popup. Re-selecting the
    /// current option is a no-op (no signal write), gated by
    /// `T: Eq` (verbatim RadioGroup `radio.rs:296-310`). Shared by a
    /// trigger-driven keyboard confirm and (via the shared funnel) the
    /// [`DropdownBody`] row click.
    ///
    /// **Load-bearing.** Reverting the `self.selected.set_if_changed(value)` write
    /// drives the selection round-trip behavioral tests RED.
    fn select(&self, idx: usize) {
        commit_selection(
            &self.options,
            self.row_enabled.as_deref(),
            &self.selected,
            &self.is_open,
            idx,
        );
    }
    /// Capture final builder data once; PopupWhen builds fresh content on each open.
    /// The host child supplies the live parent target and runtime-owned dismissal.
    fn build_dropdown_popup(&self) -> impl Fn() -> Popup + 'static + use<T> {
        let cursor = self.cursor.clone();
        let highlighted_index = self.highlighted_index.clone();
        let is_open = self.is_open.clone();
        let options = self.options.clone();
        let panel_style = self.panel_style.style.clone();
        let row_enabled = self.row_enabled.clone();
        let row_label_style = self.row_label_style.clone();
        let selected = self.selected.clone();
        let slots = self.slots.clone();
        let text_kind = self.text_kind;
        move || {
            let chosen = selected.peek();
            let initial = options.iter().position(|option| option.value == chosen);
            highlighted_index.set_if_changed(initial);
            let body = DropdownBody {
                text_kind,
                text_slots: crate::typography::local_text_slots(&slots),
                length_context: Default::default(),
                sizing: openapp_widget::LayoutStyle::default(),
                panel_style: Rc::new(openapp_widget::SurfaceChrome::new(panel_style.clone())),
                row_label_style: row_label_style.clone(),
                options: options.clone(),
                selected: selected.clone(),
                highlighted_index: highlighted_index.clone(),
                cursor: cursor.with_wrap(false),
                row_enabled: row_enabled.clone(),
                last_committed: Signal::new(initial),
                is_open: is_open.clone(),
                row_bounds: RefCell::new(Vec::new()),
                geometry_bounds: openapp_widget::GeometryBounds::default(),
                scroll: openapp_widget::ScrollController::new(),
                viewport: Rc::new(openapp_widget::PreparedGeometry::default()),
                #[cfg(any(test, feature = "__test-support"))]
                viewport_evaluations: Rc::new(Cell::new(0)),
                pointer: openapp_widget::ItemPointerState::new(),
            };
            // The `Below` anchor auto-targets this trigger: `PopupWhen`
            // defaults a directional popup's `anchor_target` to the mounting widget,
            // so the option list drops below the LIVE trigger rect with no
            // per-widget id plumbing.
            Popup::new(body)
                .anchor(PopupAnchor::below())
                .dismiss_on_outside_click(true)
                // Form-flow delivery: the dismissing outside-click focuses the next
                // control in ONE click WHEN it lands on a text field (a widget with
                // a CaretView) — so tabbing through a form's fields + selects doesn't
                // stutter — but a click onto a button / empty space is still eaten,
                // so no action fires by accident. (A click onto ANOTHER field also
                // drops the caret where clicked, via the normal field MouseDown.)
                .deliver_outside_click_to_inputs()
                .dismiss_on_escape(true)
                // Family 3 — focus moves INTO the popup (the trapping scope blurs
                // the trigger behind it); the trigger keeps its ring through
                // FOCUS_WITHIN, with the opening modality (a click-opened popup
                // shows no trigger ring, a keyboard-opened one does).
                .autofocus()
            // SELF-MANAGED dismiss (the `date_picker.rs` idiom): bind the
            // dropdown's `is_open` so the runtime's per-frame
            // `reconcile_self_managed_popups` tears the popup down when a row
            // click routes through `DropdownBody::select` (which flips
            // `is_open` false). The select path runs in a widget closure with
            // no `&Runtime`, so this binding is the ONLY route from
            // `is_open.set(false)` to the actual popup teardown — without it
            // the option list stays mounted (and painting) after a selection,
            // breaking the module-doc "closes the popup" contract (hunt712 C1).
        }
    }

    /// Index of the currently-selected option (the one whose `value ==
    /// selected.peek()`), or `None` if no option matches the bound value.
    /// Non-subscribing (`peek`).
    fn selected_index(&self) -> Option<usize> {
        let cur = self.selected.peek();
        self.options.iter().position(|o| o.value == cur)
    }

    /// Closed navigation wraps as policy; only this path commits each step.
    fn move_selection(&self, step: crate::row_cursor::RowStep) {
        let next = self.cursor.step_from(
            self.selected_index(),
            &crate::row_cursor::IndexRows(self.options.len()),
            step,
            MAX_VISIBLE_ROWS as usize,
            |index| {
                self.row_enabled
                    .as_ref()
                    .is_none_or(|enabled| enabled(&self.options[index].value))
            },
        );
        if let Some(index) = next {
            self.select(index);
        }
    }

    /// Test-only: synthesize a selection of option `idx` through the SAME
    /// production `select` path the pointer/keyboard arms use (writes the signal
    ///, with the re-select no-op gate). Mirrors
    /// `RadioGroup::select_for_test`.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn select_for_test(&self, idx: usize) {
        self.select(idx);
    }
}

/// Shorthand free fn — equivalent to [`Dropdown::new`], beside
/// `radio_group` and `combobox`.
pub fn dropdown<T: Clone + Eq + 'static>(selected: impl Into<SignalBinding<T>>) -> Dropdown<T> {
    let selected: SignalBinding<T> = selected.into();
    Dropdown::new(selected)
}
impl<T: Clone + Eq + 'static> Renderable for Dropdown<T> {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // **(C1) Disabled.** The runtime's DISABLED bit (card w3-05: the own
        // `.disabled(..)` input OR a disabled ancestor). A disabled trigger
        // paints its enabled look and the runtime composites it once at the
        // theme's `disabled_opacity` (card w3-03) — so a `.disabled(true)`
        // dropdown is VISUALLY distinct from an enabled one.
        // Family 3 — focus inside (the open list) counts as focus.
        let psr = crate::pseudo_state_paint::read_pseudo_state_source(ctx, &self.node_states)
            .with_focus_within();
        // Family 3 — THE trigger chrome: the widget's slots over the one
        // trigger pack, through the one resolver. The ring is keyboard-only
        // (the focus-visible discipline), and focus inside (the open list)
        // counts — with the opening modality.
        let (computed, fallback) = crate::field_chrome::resolve(
            ctx,
            &self.slots,
            TRIGGER_PACK,
            crate::pseudo_state_paint::trigger_states(
                psr,
                crate::pseudo_state_paint::FocusRingOn::Keyboard,
            ),
        );
        let fg = computed.ink(ctx.app_theme());
        // The label size: a declared `.font_size(..)` over the cascade, with
        // the process accessibility prefs (the Body step when undeclared).
        let trigger_font_size =
            crate::pseudo_state_paint::resolve_declared(&ctx.theme, &self.slots).font_size;
        let trigger_rect = trigger_rect_for_bounds(bounds, self.trigger_row.get());
        crate::field_chrome::paint(
            ctx,
            &self.effects,
            trigger_rect,
            &self.slots,
            &computed,
            &fallback,
        );

        // **(A) Mechanism A — closed-trigger label reads `selected.get()`.**
        // Read the bound selection via the SUBSCRIBING `self.selected.get()`
        // (RadioGroup idiom `radio.rs:489`) so an external `selected.set_if_changed(B)`
        // re-paints the trigger with B's label. Find the matching option's
        // label; fall back to the placeholder when no option matches.
        let selected_val = self.selected.get();
        let selected_label = self
            .options
            .iter()
            .find(|o| o.value == selected_val)
            .map(|o| o.label.get());
        // theme-roles: the placeholder inks the painting theme's
        // `on_background_muted` — the one placeholder ink every editor and
        // picker shares — dimmed with the control; a selected label keeps `fg`.
        let label_ink = if selected_label.is_some() {
            fg
        } else {
            ctx.app_theme().on_background_muted
        };
        let display_text: String = selected_label
            .or_else(|| self.placeholder.as_ref().map(MaybeSignal::get))
            .unwrap_or_default();

        // Trailing DISCLOSURE CHEVRON — the pop-up-button affordance that
        // tells the user this field opens a list (the closed trigger was
        // previously indistinguishable from a plain text box). A template
        // icon (card glyph-icons); its INK width clamps the label band, and it
        // is drawn after the label.
        let chevron_side = crate::glyph_icon::glyph_side(trigger_font_size);
        let chevron_w = chevron_side * TRIGGER_CHEVRON_INK_PER_SIDE;
        // Card `padding-defaults`: the trigger padding (retired
        // `TRIGGER_HORIZ_PAD`, 8) and the label↔chevron gap (6 = `half(lg)`)
        // come from the cascade's spacing ramp.
        let trigger_content = openapp_geo::ContentInsets::new(
            openapp_style::defaults::trigger_padding(&ctx.theme.spacing),
        )
        .content_rect(trigger_rect);
        let (chevron_rect, label_rect) = trigger_content.split_edge(
            openapp_geo::RectEdge::Right,
            chevron_w,
            openapp_style::SpacingScale::half(ctx.theme.spacing.lg),
        );

        let chevron_rect = crate::prepared_paint::place_committed(
            ctx,
            &self.geometry_bounds,
            self.geometry_bounds.is_bound(),
            trigger_content,
            chevron_rect,
        );
        let label_rect = crate::prepared_paint::place_committed(
            ctx,
            &self.geometry_bounds,
            self.geometry_bounds.is_bound(),
            trigger_content,
            label_rect,
        );

        if !display_text.is_empty() {
            // Ellipsize into the band the chevron leaves (the popup-row
            // truncation twin) so a long selected label never runs beneath
            // the disclosure glyph.
            let label_w = label_rect.size.width;
            let para = crate::typography::paragraph_with_options(
                &crate::typography::picker_text_cascade(
                    &ctx.theme,
                    &crate::typography::local_text_slots(&self.slots),
                    self.text_kind,
                    openapp_style::PseudoStates::default(),
                ),
                &display_text,
                trigger_font_size,
                label_ink,
                label_w,
                openapp_text::ParagraphOptions::default()
                    .with_max_lines(Some(1))
                    .with_ellipsis(true),
                ctx.direction,
            )
            .with_text_kind(self.text_kind);
            ctx.painter.draw_paragraph(
                &para,
                para.origin_in(
                    label_rect,
                    TextBox::CapBand,
                    if ctx.direction.is_rtl() {
                        Alignment::CenterRight
                    } else {
                        Alignment::CenterLeft
                    },
                ),
            );
        }

        // Card `w3-03`: THE secondary ink on the trigger's `surface` ground —
        // it was the inherited text ink @ 0xB0.
        let chevron_ink =
            openapp_style::defaults::muted_ink(ctx.app_theme(), openapp_style::GroundRole::Surface)
                .resolve(ctx.app_theme());
        crate::glyph_icon::draw_glyph_icon(
            ctx.painter,
            ctx.scale_factor,
            TRIGGER_CHEVRON,
            openapp_geo::space::Point::new(
                chevron_rect.origin.x + chevron_rect.size.width * 0.5,
                trigger_rect.origin.y + self.trigger_row.get() * 0.5,
            ),
            chevron_side,
            chevron_ink,
            ctx.direction.is_rtl(),
        );
    }
}

impl<T: Clone + Eq + 'static> openapp_widget::Sizable for Dropdown<T> {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

/// Family 3 — the closed trigger is this widget's primary surface, styled
/// through its slots over [`openapp_style::defaults::trigger_slots`].
impl<T: Clone + Eq + 'static> openapp_style::Styleable for Dropdown<T> {
    fn style_slots(&self) -> &openapp_style::StyleSlots<openapp_style::StyleProps> {
        &self.slots
    }

    fn style_slots_mut(&mut self) -> &mut openapp_style::StyleSlots<openapp_style::StyleProps> {
        &mut self.slots
    }

    /// The trigger's fill, border band, radius, shadow, focus ring and the
    /// hover / focus / press / disabled rungs. NOT padding (the label inset is
    /// the stock `trigger_padding`, never a declared one) and NOT selected (a
    /// trigger has no persistent ON state; its open list is focus inside).
    fn supports(&self, target: openapp_style::StyleTarget) -> bool {
        !matches!(
            target,
            openapp_style::StyleTarget::Padding | openapp_style::StyleTarget::Selected
        )
    }
}

/// The shared accessibility builder (`accessibility_hidden`)
/// writes this widget's declaration; the arena reads it once at insert.
impl<T: Clone + Eq + 'static> openapp_widget::Accessible for Dropdown<T> {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

/// The trigger's stock box pack — ONE value for its paint and its geometry
/// preparation (the armed ring both compute must not drift).
const TRIGGER_PACK: crate::field_chrome::Pack = openapp_style::defaults::trigger_slots;

impl<T: Clone + Eq + 'static> Dropdown<T> {
    fn open_popup(&self, _ctx: &mut EventCtx<'_>) {
        if !self.is_open.peek() {
            self.is_open.set(true);
        }
    }
}

impl<T: Clone + Eq + 'static> Widget for Dropdown<T> {
    fn children(&self, out: &mut Vec<openapp_geo::WidgetId>) {
        self.popup_host.children(out);
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        if !self.popup_host.registered() {
            let factory = self.build_dropdown_popup();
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

    // Card `w3-05`: the storage `.disabled(..)` writes, handed to the runtime's
    // DISABLED producer (focus, input, cursor, AX and paint read its bit).
    fn disabled_source(&self) -> Option<openapp_widget::MaybeSignal<bool>> {
        Some(self.is_disabled.clone())
    }
    /// The trigger's shadow and focus ring reach outside it (the one field
    /// chrome's damage reach).
    fn paint_overflow(&self) -> openapp_geo::Insets {
        crate::field_chrome::overflow(&self.effects, &self.slots)
    }

    /// The ink outside the bounds RIGHT NOW (the painted ring / shadow), the
    /// skip side of `paint_overflow`'s armed reach.
    fn ink_overflow(&self) -> openapp_geo::Insets {
        crate::field_chrome::ink_overflow(&self.effects)
    }

    /// The list anchors past the ring the trigger is ARMED with under
    /// this frame's theme (prepared below), not past the damage union.
    fn anchor_reach(&self) -> openapp_geo::Insets {
        crate::field_chrome::anchor_reach(&self.effects, &self.slots)
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.geometry_bounds))
    }

    /// Record the armed ring under the frame's theme before the list
    /// anchors (the same slots over the same pack the paint resolves).
    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        crate::field_chrome::prepare_ring(&self.effects, &self.slots, TRIGGER_PACK, ctx.app_theme);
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
            &openapp_style::defaults::trigger_slots(theme),
            crate::pseudo_state_paint::trigger_states(
                psr,
                crate::pseudo_state_paint::FocusRingOn::Keyboard,
            ),
        )
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        let hover_armed = ctx.menu_bar_slide_armed();
        if let Some(result) = crate::control_activation::popup_trigger(
            event,
            self.is_disabled.get(),
            self.is_open.peek(),
            || {
                self.geometry_bounds
                    .peek()
                    .map(|bounds| trigger_rect_for_bounds(bounds, self.trigger_row.get()))
            },
            hover_armed,
            || self.open_popup(ctx),
        ) {
            return result;
        }
        // Open navigation belongs to the popup; closed arrows retain wrap.
        if let UiEvent::KeyDown {
            key,
            modifiers,
            repeat,
            ..
        } = event
        {
            if !*repeat && !self.is_open.peek() {
                if let Some(step) = crate::row_cursor::RowStep::for_key(key, *modifiers, false) {
                    self.move_selection(step);
                    return EventResult::Handled;
                }
            }
        }
        EventResult::Ignored
    }

    fn is_focusable(&self) -> bool {
        true
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        openapp_widget::__private::register_widget_probes::<Self>();
        // Family 3: paint reads this node's PRODUCED bits through their
        // source, so a FOCUS_WITHIN flip repaints the ring.
        if let Some(source) = mount.arena().pseudo_state_source(mount.widget_id()) {
            mount.bind(&self.node_states, source);
        }
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    /// The band's floor (`crate::flex_helper::FIELD_BAND_FLOOR`) is
    /// the node's minimum: a declared `.width(..)` below it gets the floor (a
    /// `.min_width(..)` wins). The height twin: its trigger row
    /// (`field_chrome::trigger_row`) is the minimum height (a
    /// shorter tight parent or a declared `.height(..)` overflows; a
    /// `.min_height(..)` wins).
    fn layout_style_resolved(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        let row = crate::field_chrome::trigger_row(cascade, &self.slots);
        self.trigger_row.set(row);
        crate::flex_helper::floor_min_height(
            crate::flex_helper::floor_min_width(
                self.layout_style().resolve_spacing(&cascade.spacing),
                crate::flex_helper::FIELD_BAND_FLOOR,
            ),
            row,
        )
    }

    fn type_name(&self) -> &'static str {
        "Dropdown"
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    /// The closed Dropdown trigger box's width tracks the available width
    /// clamped to `[120, 220]`: 120 is its minimum, 220 its width
    /// when the parent gives none; a stretching or tight parent at or above
    /// 120 wins (the band is no cap). The height: the trigger row
    /// (`field_chrome::trigger_row`)
    /// is its minimum and its height when the parent gives
    /// none. It is
    /// width-DEPENDENT, so it sources its first-class connected-tree size from a
    /// `width→Size` closure (mirror `Combobox::measure_context`,
    /// `combobox.rs:1154`). The popup BODY is excluded (it mounts on the overlay
    /// stack, not the main tree).
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let theme = ctx.theme();
        let row = crate::field_chrome::trigger_row(theme, &self.slots);
        self.trigger_row.set(row);
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let width = input.width;
            let size = {
                Size {
                    width: width.map_or(220.0, |w| w.clamp(120.0, 220.0)),
                    height: row,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: size.height,
            })
        }))
    }

    /// Dropdown consents to keyboard activation (Space/Enter on a focused
    /// trigger reaches the runtime's activation arm). Same contract as
    /// [`crate::Button`] / [`crate::RadioGroup`].
    fn activates_on_space_enter(&self) -> bool {
        true
    }

    /// **AccessKit accessibility-node override.** Publishes [`AxRole::ComboBox`](openapp_a11y::AxRole::ComboBox)
    /// UNCONDITIONALLY (the closed trigger = a value-display-plus-popup
    /// selector), mirroring `Combobox::accessibility` (`combobox.rs:1173`) but
    /// WITHOUT the opt-in gate. `state.expanded = Some(self.is_open.peek())`
    /// reads the widget's OWN self-managing open state; `value` =
    /// `Some(<selected option label>)` read from `self.selected.peek()` so the
    /// published value tracks an EXTERNAL `selected.set_if_changed(B)` — the widget owns NO
    /// private copy (the bound `Signal<T>` is the single source of truth).
    ///
    /// Stubbing this to `None` / a `value: None` / a hard-coded
    /// `expanded: Some(false)` fails the a11y witness.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        let state = openapp_widget::AxState::default()
            // **(C3) Disabled consumer — a11y carry.** Publish the widget's OWN
            // disabled state so AccessKit/VoiceOver announces a `.disabled(true)`
            // dropdown as inoperable (the RadioGroup mirror, radio.rs:787
            // `disabled: self.is_disabled.get()`). `MaybeSignal::get` is the read
            // surface (there is no `MaybeSignal::peek`). A `..AxState::default()`
            // that left `disabled` at `false` would advertise a disabled control
            // as operable to assistive technology (a WCAG defect).
            .with_disabled(self.is_disabled.get())
            .with_expanded(Some(self.is_open.peek()));
        let selected_label = self
            .selected_index()
            .map(|i| self.options[i].label.peek())
            .unwrap_or_default();
        Some(
            openapp_widget::AccessibilityNode::new(openapp_a11y::AxRole::ComboBox)
                // Unnamed unless declared (`Accessible::accessibility_label`, folded
                // by the runtime) — it announces via `value`.
                .with_name(None)
                .with_value(Some(selected_label))
                .with_state(state),
        )
    }
}

impl<T: Clone + Eq + 'static> openapp_widget::__private::WidgetProbes for Dropdown<T> {
    /// **a popup-trigger capability.** A `Dropdown` opens its list
    /// popup on a primary press, so it is a menu-bar session PARTICIPANT when
    /// enrolled in a [`menu_bar_group`](crate::menu_bar_group) scope: a click on
    /// it switches the band's open popup, and a hover slides it here. A
    /// lone/ungrouped dropdown is NOT a member — unchanged.
    fn opens_popup_on_press(&self) -> bool {
        true
    }
}

/// The trigger band atop `bounds`: `row` tall (the stamped trigger row).
fn trigger_rect_for_bounds<S>(bounds: Rect<S>, row: f32) -> Rect<S> {
    bounds.split_edge(openapp_geo::RectEdge::Top, row, 0.0).0
}

#[cfg(test)]
mod content_region_characterization {
    use super::*;
    #[test]
    fn region_baseline_trigger_keeps_origin_and_caps_height() {
        let row = openapp_style::stock_literals::CLOSED_FIELD_ROW;
        let r = trigger_rect_for_bounds(
            Rect::<openapp_geo::space::Local>::new(7.0, 9.0, 100.0, 70.0),
            row,
        );
        assert_eq!(r, Rect::new(7.0, 9.0, 100.0, row));
        assert_eq!(
            trigger_rect_for_bounds(
                Rect::<openapp_geo::space::Local>::new(0.0, 0.0, 4.0, 3.0),
                row
            )
            .size
            .height,
            3.0
        );
    }
}

#[cfg(test)]
mod direct_region_contract {
    use super::*;
    use openapp_geo::space::Point;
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
    fn direct_region_popup_default() {
        let b = bounds(200.0, 80.0);
        let c = popup_insets().content_rect(b);
        assert_eq!(c.origin, Point::new(22.0, 28.0));
        assert_eq!(
            c.size,
            Size {
                width: 190.0,
                height: 70.0
            }
        );
        inside(b, c);
    }
    #[test]
    fn direct_region_popup_tiny() {
        for n in [0.0, 1.0, 4.0, 8.0] {
            let b = bounds(n, n);
            inside(b, popup_insets().content_rect(b));
        }
    }
    #[test]
    fn direct_region_popup_measurement() {
        assert_eq!(
            popup_content_height(popup_insets(), 0, seed_row_pitch()),
            10.0
        );
        assert_eq!(
            popup_content_height(popup_insets(), 3, seed_row_pitch()),
            3.0 * seed_row_pitch() + 10.0
        );
    }
}

#[cfg(test)]
mod viewport_derivation_controls {
    use super::*;
    use openapp_geo::space::{Committed, Point as SpacePoint, Rect as SpaceRect};
    use openapp_signals::{SignalRuntime, SignalScope};
    #[test]
    fn viewport_tracks_bounds_style_radius_and_font_without_prepare_or_controller_writes() {
        openapp_widgets_testkit::on_main(|| {
            SignalScope::new().run(|| {
                openapp_text::install_default_text_model_registry_factory();
                let prior_preferences = openapp_style::AccessibilityPreferences::signal().peek();
                openapp_style::AccessibilityPreferences::set_system_for_test(
                    openapp_style::AccessibilityPreferences::default(),
                );
                let mut body = DropdownBody::new_for_test(
                    vec![
                        ("one".to_string(), "One".into()),
                        ("two".to_string(), "Two".into()),
                    ],
                    Signal::new("one".to_string()),
                );
                let font = Signal::new(13.0_f32);
                body.row_label_style = openapp_widget::LabelStyle::new().font_size(font.clone());
                let declared = SpaceRect::<Committed>::new(30.25, 40.5, 200.0, 100.0);
                let bounds = Signal::new(Some(declared));
                let direction = Signal::new(openapp_geo::LayoutDirection::Ltr);
                let theme = Rc::new(openapp_style::Theme::light());
                let style = Signal::new(Some(openapp_style::ComputedStyle::from_theme(&theme)));
                let app_theme = Signal::new_shared_payload(Some(theme.clone()));
                let bits = Signal::new(0_u16);
                let _binding = body.geometry().unwrap().bind(
                    openapp_widget::GeometryBinding::detached_with_theme(
                        bounds.read_only(),
                        direction.read_only(),
                        style.read_only(),
                        app_theme.read_only(),
                        bits.read_only(),
                    ),
                );
                body.scroll
                    .offset_for_test_set(openapp_geo::space::Point::new(0.0, 7.0)); // deliberately not clamped until the approved prepare seam
                SignalRuntime::settle_derived();
                let first = body.viewport_geometry();
                assert_eq!(
                    first.bounds.origin,
                    SpacePoint::ZERO,
                    "output stays owner-local"
                );
                assert_eq!(first.height(), 100.0);
                assert_eq!(
                    body.scroll.offset_signal().peek().y,
                    7.0,
                    "derivation does not clamp the controller"
                );
                assert!(
                    body.row_bounds.borrow().is_empty(),
                    "row cache remains owned by preparation"
                );
                let expected_clip = body.panel_style.content_clip(
                    declared,
                    theme.radius.lg,
                    crate::surface_fallback::popup_panel_frame(),
                    &theme.radius,
                );
                assert_eq!(first.clip_in(&body.geometry_bounds), expected_clip);
                let centre = SpacePoint::new(130.25, 90.5);
                let corner = SpacePoint::new(31.35, 41.6);
                // Card `w6-05b1` RE-POINT: the input-path query is the derived
                // clip itself (the rows' containment is the runtime's item host
                // over the scroll body, fork F5).
                let clip = first.clip_in(&body.geometry_bounds);
                assert!(clip.contains(centre));
                assert!(
                    !clip.contains(corner),
                    "rounded corner is outside, not just rectangular containment"
                );
                let count = body.viewport_evaluations.get();
                for _ in 0..32 {
                    let _ = body.viewport_geometry();
                    let _ = body
                        .viewport_geometry()
                        .clip_in(&body.geometry_bounds)
                        .contains(centre);
                }
                assert_eq!(
                    body.viewport_evaluations.get(),
                    count,
                    "clean queries perform no geometry evaluation"
                );
                bounds.set(Some(SpaceRect::new(60.25, 80.5, 260.0, 140.0)));
                SignalRuntime::settle_derived();
                let resized = body.viewport_geometry();
                assert_eq!(resized.height(), 140.0);
                assert_eq!(
                    body.viewport_evaluations.get(),
                    count + 1,
                    "one changed bound, one derived evaluation"
                );
                assert_eq!(
                    resized.clip_in(&body.geometry_bounds).band.origin.x,
                    61.25,
                    "actual owner origin added once"
                );
                let mut scoped = style.peek().unwrap();
                scoped.spacing.sm += 11.0;
                let before = body.viewport_evaluations.get();
                style.set(Some(scoped));
                SignalRuntime::settle_derived();
                let restyled = body.viewport_geometry();
                assert_eq!(restyled.content.origin.x - resized.content.origin.x, 11.0);
                assert_eq!(
                    body.viewport_evaluations.get(),
                    before + 1,
                    "style-only publication, unchanged bounds"
                );
                let before = body.viewport_evaluations.get();
                font.set(32.0);
                SignalRuntime::settle_derived();
                let enlarged = body.viewport_geometry();
                // The declared row type × the cascade's density.
                assert_eq!(
                    enlarged.row_height,
                    openapp_style::defaults::row_pitch(32.0, &style.peek().unwrap().density)
                );
                assert_eq!(
                    body.viewport_evaluations.get(),
                    before + 1,
                    "live row font, no preparation snapshot"
                );
                let mut rounded = (*theme).clone();
                rounded.radius.lg += 9.0;
                let before_clip = enlarged.clip_in(&body.geometry_bounds);
                app_theme.set(Some(Rc::new(rounded)));
                SignalRuntime::settle_derived();
                assert_ne!(
                    body.viewport_geometry()
                        .clip_in(&body.geometry_bounds)
                        .corner_radius,
                    before_clip.corner_radius
                );
                assert_eq!(body.scroll.offset_signal().peek().y, 7.0);
                assert!(body.row_bounds.borrow().is_empty());
                bounds.set(None);
                SignalRuntime::settle_derived();
                assert!(body.viewport.get().is_none());
                let retired = body.viewport_evaluations.get();
                font.set(99.0);
                style.update(|value| value.as_mut().unwrap().spacing.sm += 1.0);
                SignalRuntime::settle_derived();
                assert_eq!(
                    body.viewport_evaluations.get(),
                    retired,
                    "withdrawn geometry unsubscribes its style/font readers"
                );
                openapp_style::AccessibilityPreferences::set_system_for_test(prior_preferences);
            })
        });
    }
}
