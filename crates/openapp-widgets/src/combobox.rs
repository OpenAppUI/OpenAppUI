//! [`Combobox<T>`] — a text input with a filtered dropdown of options.
//!
//! The dropdown is a [`openapp_widget::PopupWhen`] list anchored
//! [`PopupAnchor::Below`] the field, dismissed by an outside click or Escape.
//!
//! # Enter
//!
//! - With a highlighted row (Arrow-Up / Arrow-Down), Enter picks that row:
//!   [`Combobox::selected`] fires with its option and the field shows its
//!   label.
//! - Otherwise, when the text equals an option's label exactly
//!   (case-sensitive), Enter picks that option the same way.
//! - Otherwise, with [`Combobox::allow_freeform`] on (the default),
//!   [`Combobox::submitted`] fires with the typed text; with it off, Enter
//!   does nothing and the popup stays open.
//!
//! # Options and filtering
//!
//! Options are any `T: Clone + Send + 'static` plus an `option_label`
//! closure, so an app's own type needs no extra trait. Filtering is a
//! case-insensitive substring match over the labels with a stable sort, so the
//! same text always yields the same order.

// The widget closure/callback fields below are genuinely complex boxed
// trait-object types (`Rc<dyn Fn(...) -> ...>` in `RefCell`/`Option`
// wrappers); a type alias per field would not improve clarity. Allow
// the pre-existing shape rather than churn the public-ish field types
// (clippy 1.96 type_complexity, newly reached under the 1.96 gate).
#![allow(clippy::type_complexity)]

use openapp_signals::SignalBinding;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::space::Rect;
use openapp_geo::{Alignment, Size, WidgetId};
use openapp_paint::Color;
use openapp_paint::{ParagraphPlacement as _, TextBox};
use openapp_platform::{EventResult, Key, MouseButton, UiEvent};
use openapp_signals::{Event, ReadSignal, Signal};
use openapp_style::{StyleProps, StyleSlots, StyleTarget, Styleable};
use openapp_text::{EditHistory, LaidOutParagraph};
use openapp_widget::{
    EventCtx, MaybeSignal, PaintCtx, PopupAnchor, PopupFocus, Renderable, Widget, WidgetArena,
};

use crate::text_field::{text_field_bound, TextField};

// Visual constants per WIDGETS.md §41 + macOS HIG conventions.
//
// GAPS G70 — the trigger INPUT text's type size is no longer a private
// constant: it is the cascaded `ComputedStyle::font_size` (a `with_theme`
// scope's size on the built-in-chrome path, or the resolved `computed.font_size`
// — the base slot's override — on the styled-chrome path). The default context
// resolves to the framework `14.0`, the exact value the retired
// `const INPUT_FONT_SIZE: f32 = 14.0` pinned. The DROPDOWN ROW text keeps its
// own Small-role/`row_label_style` source, independent of the trigger.

/// The pre-preparation row pitch: the stock Small row at the
/// regular density, until the geometry resolves the cascade's.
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

/// Default result cap (`max_results` — default 50).
const DEFAULT_MAX_RESULTS: usize = 50;
/// Maximum visible rows before the open results list becomes vertically
/// scrollable. With the default `max_results == 50` a result set beyond
/// 10 rows clamps to this cap and scrolls within the popup viewport (the
/// behav_p62 scroll machinery); a short window can clamp it further.
const MAX_VISIBLE_ROWS: f32 = 10.0;
// Width of the scrollbar thumb painted at the body's right edge on overflow.

// ─────────────────────────────────────────────────────────────────────────
// ComboboxBody<T> — popup-content widget
// ─────────────────────────────────────────────────────────────────────────

/// Match ranking produced by a [`Combobox::matcher`] closure and consumed
/// by a [`Combobox::option_renderer`] closure (the shape the
/// CommandPalette shares).
///
/// A matcher returns `Some(MatchScore::new(score))` (plus
/// [`MatchScore::with_matched_indices`]) to keep an option in the
/// filtered dropdown (higher `score` sorts earlier; ties break on original
/// option order) or `None` to filter it out. The `matched_indices` carry
/// which characters of the option's label matched the query so a custom
/// `option_renderer` can highlight them.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct MatchScore {
    /// Higher = better match. Sorted descending with [`f32::total_cmp`]
    /// (deterministic-filter contract; ties break on original index).
    pub score: f32,
    /// Char positions (0-based, in the case-folded label) of the matched
    /// characters — for highlighting matched chars in a custom renderer.
    pub matched_indices: Vec<usize>,
}

impl MatchScore {
    /// A match ranked `score`, with no matched characters recorded.
    pub fn new(score: f32) -> Self {
        Self {
            score,
            matched_indices: Vec::new(),
        }
    }

    /// This match with `matched_indices` as its highlighted characters
    /// (0-based char positions in the case-folded label).
    pub fn with_matched_indices(mut self, matched_indices: Vec<usize>) -> Self {
        self.matched_indices = matched_indices;
        self
    }
}

/// Rc-shared mutable matcher slot. The matcher is a boxed closure that
/// produces `Some(MatchScore)` for keep + sort, or `None` for filter-out.
/// Higher score sorts earlier. INTERNAL shape: carries a third `label_fn`
/// param so the default substring matcher always sees the CURRENT
/// `option_label` (which may be installed after `new()`); the public
/// [`Combobox::matcher`] builder takes the two-arg
/// `Fn(&T, &str) -> Option<MatchScore>` form and adapts into this slot.
type MatcherFn<T> = Rc<dyn Fn(&T, &str, &dyn Fn(&T) -> String) -> Option<MatchScore>>;

/// Rc-shared custom per-row renderer slot (`Combobox::option_renderer`):
/// maps a row's value + its live [`MatchScore`] to a widget painted
/// into that row's rect (in place of the default label paragraph).
type OptionRendererFn<T> = Rc<dyn Fn(&T, &MatchScore) -> Box<dyn Widget>>;

// Composite hosts reuse the candidate admission/activation owner, but may accept
// a choice into another bound value instead of replacing the query.
type ChoiceCommit<T> = Rc<dyn Fn(&T) -> bool>;
type QueryCommit = Rc<dyn Fn(&str) -> bool>;
type InputField = crate::TextFieldBuilder<EditHistory<openapp_text::GapBuffer>>;
pub(crate) type InputHandle = crate::TextFieldHandle<EditHistory<openapp_text::GapBuffer>>;
type SharedInput = Rc<RefCell<Option<InputHandle>>>;

/// Filter-state slot — recomputed on every `query` / `options` write.
struct FilterState {
    /// Indices into `options` that pass the matcher, in stable order
    /// (sort by score DESC then original-index ASC).
    indices: Vec<usize>,
    /// Per-row [`MatchScore`]s aligned 1:1 with `indices` (scores[i] is
    /// the score of options[indices[i]]) — consumed by the
    /// `option_renderer` paint path. Empty-query rows carry
    /// `MatchScore::default()`.
    scores: Vec<MatchScore>,
}

/// A custom renderer's result rows as MOUNTED
/// nodes: keyed by the option's POOL index, their band the visible window ±
/// the overscan over the first `max_results` matches, re-minted when the
/// options or the query change (the content revision).
struct CustomRows {
    rows: openapp_widget::ItemRows<usize>,
    /// The row pitch the layout resolved, for the window gate.
    pitch: Rc<Cell<f32>>,
    /// The scroll window in rows (unbounded by the result count, which the
    /// layout knows first-hand), re-derived only when it changes — not per
    /// scroll pixel.
    window: ReadSignal<std::ops::Range<usize>>,
    /// The rows' content revision: advanced by every change of the options or
    /// the query (a row is `option_renderer(option, score)`, and `T` offers no
    /// equality to compare).
    content: ReadSignal<u64>,
}

impl CustomRows {
    fn new<T: Clone + Send + 'static>(
        options: ReadSignal<Vec<T>>,
        text: ReadSignal<String>,
        scroll: &openapp_widget::ScrollController,
        text_kind: openapp_paint::TextKind,
    ) -> Self {
        let pitch = Rc::new(Cell::new(0.0f32));
        let window = {
            let (pitch, scroll) = (Rc::clone(&pitch), scroll.clone());
            openapp_signals::derived(move || {
                openapp_layout::rows::FixedRows::new(pitch.get()).visible(
                    usize::MAX,
                    scroll.offset_signal().get().y,
                    scroll.viewport_size_signal().get().height,
                )
            })
        };
        let revision = Cell::new(0u64);
        let content = openapp_signals::derived(move || {
            let _ = options.get();
            let _ = text.get();
            revision.set(revision.get().wrapping_add(1));
            revision.get()
        });
        // The candidates are the picker's own text, in its kind (w5-101).
        Self {
            rows: openapp_widget::ItemRows::with_text_kind(text_kind),
            pitch,
            window,
            content,
        }
    }
}

/// Inner widget rendered as the receiving PopupWhen content. Holds the options
/// snapshot + the active filter state. The popup wraps
/// THIS widget; the popup itself is the popup primitive verbatim.
pub struct ComboboxBody<T: Clone + Send + 'static> {
    text_kind: openapp_paint::TextKind,
    text_slots: StyleSlots<StyleProps>,
    length_context: crate::typography::LengthContext,
    panel_style: Rc<openapp_widget::SurfaceChrome>,
    /// The built-in row label part (resting ink + type size).
    row_label_style: openapp_widget::LabelStyle,
    sizing: openapp_widget::LayoutStyle,
    /// Bound text signal — the input value the user types into.
    /// Shared with the outer `Combobox<T>` handle.
    ///
    /// Written by the trigger's own `TextField` (the trigger IS
    /// the editable field, two-way bound through `text_field_bound`), which
    /// receives keyboard + IME (preedit/commit) as the focused node; the list
    /// only reads it (`recompute_filtered`).
    text: SignalBinding<String>,
    /// Bound options signal — the candidate pool the matcher
    /// filters. Read via `peek()` to snapshot before scoring.
    options: ReadSignal<Vec<T>>,
    option_observer: Rc<openapp_signals::ReadObserver>,
    /// Internal `is_open` flag for the dropdown. The outer Combobox
    /// reads this to flip popup-paint behavior.
    is_open: Signal<bool>,
    /// The highlighted candidate — its POOL index (its index in `options`;
    /// None = no highlight). The option pool IS the
    /// model, so the pointer, the keys and the AX items all name a row by its
    /// pool index, and the highlight follows its candidate as the query
    /// narrows (cleared when the candidate leaves the visible set).
    highlighted_index: Signal<Option<usize>>,
    cursor: crate::row_cursor::RowCursor<'static, usize>,
    row_enabled: Option<Rc<dyn Fn(&T) -> bool>>,
    /// User-supplied label function — converts `&T` to the option's CANONICAL
    /// string: the value a select WRITES BACK into the bound `text` `Signal`
    /// and the value the matcher matches a typed query against. Pinned `Rc` so
    /// the matcher closure + paint body can share.
    option_label: Rc<dyn Fn(&T) -> String>,
    /// Optional per-row DISPLAY function — the string DRAWN on the row and used
    /// as the row's accessible name, DISTINCT from [`Self::option_label`] (the
    /// stored/matched value). `None` (the default) → the row displays its
    /// `option_label`. When `Some(f)`, a row can read e.g. `"Calibri (Carlito)"`
    /// while a select still stores `"Calibri"` — the display never leaks into the
    /// bound `text` `Signal`. A PURE display projection (`Fn(&T) -> String`), not
    /// a callback: it carries no `EventCtx`, produces no side effect, and is
    /// re-read every render, so it stays reactive-by-design.
    option_display: Option<Rc<dyn Fn(&T) -> String>>,
    /// Optional per-row TYPEFACE resolver — maps a row value to the font
    /// FAMILY its label should be shaped in (e.g. the `FontPicker` previews
    /// each family name in its own face). `None` (the default) → every row in
    /// the system-default UI font (the prior behavior). `Some(f)` where `f`
    /// returns `None` for a given row also falls back to the default face.
    option_typeface: Option<Rc<dyn Fn(&T) -> Option<String>>>,
    /// Optional custom per-row renderer (`option_renderer`) — when
    /// `Some(_)`, each visible dropdown row paints the widget the closure
    /// returns for `(row value, row MatchScore)` instead of the default
    /// label paragraph. `None` (default) → the label-paragraph path.
    option_renderer: Option<OptionRendererFn<T>>,
    /// Matcher slot — produces `Some(MatchScore)` for keep, `None` for
    /// filter-out. Default substring case-insensitive; users may
    /// override via [`Combobox::matcher`].
    matcher: RefCell<MatcherFn<T>>,
    /// Max results to display in the dropdown.
    max_results: usize,
    /// Cached filter state — recomputed via `recompute_filtered`.
    filter_state: RefCell<FilterState>,
    /// Per-row bounds captured on the current preparation — consumed by
    /// the MouseUp arm for click-to-select.
    row_bounds: RefCell<Vec<Rect<openapp_geo::space::Committed>>>,
    /// The `option_renderer` rows as mounted
    /// nodes; `None` without a renderer (the body paints its default rows,
    /// F5).
    custom: Option<CustomRows>,
    /// Read-only binding to the runtime's committed bounds.
    geometry_bounds: openapp_widget::GeometryBounds,
    /// Whether the input field accepts freeform text (no
    /// known-option match required for Enter to dispatch a submit).
    /// Default `true`.
    allow_freeform: bool,
    /// **ONE-SHOT: an option was selected** — Enter on text matching a known
    /// option, Enter on a highlighted row, or a row click. A
    /// lazily-minted `Event<T>` slot shared (`Rc`) with the outer
    /// [`Combobox`] so the click arm + key arm reach the same event.
    selected: Rc<crate::lazy_event::LazyEvent<T>>,
    /// **ONE-SHOT: free text was submitted** — Enter when
    /// `allow_freeform == true` AND the text matches no known option.
    submitted: Rc<crate::lazy_event::LazyEvent<String>>,
    choice_commit: Option<ChoiceCommit<T>>,
    query_commit: Option<QueryCommit>,
    input: SharedInput,
    /// Runtime-owned declared scroll viewport.
    scroll: openapp_widget::ScrollController,
    /// Canonical derived local viewport geometry, shared by paint and input; the
    /// `handle` scroll clamp + the highlight-into-view geometry know the
    /// visible extent. `Cell` (an `f32` is `Copy`).
    viewport: Rc<openapp_widget::PreparedGeometry<crate::popup_viewport::PopupViewport>>,
    #[cfg(any(test, feature = "__test-support"))]
    viewport_evaluations: Rc<Cell<usize>>,
    /// The result rows' pointer state — the RUNTIME writes it through this
    /// body's item host (`MountCtx::item_host`), keyed by
    /// DISPLAY slot: the row under the pointer and the row a held press is
    /// on. The host moves `highlighted_index` with it (a hovered row IS the
    /// Enter target; hover and arrow-nav share ONE highlight — NSMenu, Win32
    /// combo dropdowns, Downshift); a pointer-set highlight leaves with the
    /// pointer, a key-set one stays (fork F2).
    // The follow skips the highlight the pointer rests on (hover does not
    // scroll, keys do — read off the runtime's pointer state).
    pointer: openapp_widget::ItemPointerState<usize>,
}

impl<T: Clone + Send + 'static> ComboboxBody<T> {
    /// The result rows as the item host's geometry: the padded content's top
    /// moved by the LIVE scroll offset (clamped as preparation clamps it), at
    /// the prepared row pitch — so a wheel under a still pointer re-resolves
    /// the row now under it (the runtime re-resolves right after the wheel
    /// moved the offset, before any preparation).
    fn item_geometry(&self) -> openapp_widget::ItemGeometry {
        crate::popup_viewport::PopupViewport::items(
            &self.viewport,
            &self.geometry_bounds,
            &self.scroll,
            self.filter_state
                .borrow()
                .indices
                .len()
                .min(self.max_results),
        )
    }

    /// Every candidate the query matches, keyed by its POOL index in display
    /// order (fork F8) — the AX set, whose size is the full match count. A
    /// survivor keeps its key (and its node) when a query moves its display
    /// slot.
    fn candidate_keys(&self) -> crate::row_keys::ItemKeys<usize> {
        crate::row_keys::ItemKeys::new(
            self.filter_state
                .borrow()
                .indices
                .iter()
                .map(|&original| Some(original))
                .collect(),
        )
    }

    /// The VISIBLE candidates (the first `max_results` matches), keyed by
    /// their POOL index in display order — the rows the pointer, the keys
    /// and the paint walk (fork F8: one key per row on this host).
    fn visible_keys(&self) -> crate::row_keys::ItemKeys<usize> {
        crate::row_keys::ItemKeys::new(
            self.filter_state
                .borrow()
                .indices
                .iter()
                .take(self.max_results)
                .map(|&original| Some(original))
                .collect(),
        )
    }

    /// Whether the candidate at POOL index `original` takes the pointer and
    /// the keys (the `row_enabled` predicate over its option).
    fn candidate_is_enabled(&self, original: usize) -> bool {
        self.options
            .peek()
            .get(original)
            .is_some_and(|item| self.option_is_enabled(item))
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

    /// Pool positions are valid only for the observed option revision. All
    /// filtering and activation paths retire the cursor through this check.
    fn reconcile_option_pool(&self) -> bool {
        reconcile_option_pool(
            &self.option_observer,
            &self.options,
            &self.highlighted_index,
        )
    }

    /// Re-run the matcher against the current options and text snapshots.
    fn recompute_filtered_cells(&self) {
        self.reconcile_option_pool();
        let text = self.text.get();
        let options = self.options.get();
        let matcher = self.matcher.borrow();
        let (indices, scores) =
            filter_options(&options, &text, &matcher, self.option_label.as_ref());
        {
            let mut state = self.filter_state.borrow_mut();
            state.indices = indices;
            state.scores = scores;
        }
    }

    fn recompute_filtered(&self) {
        self.recompute_filtered_cells();
        let _ = self.options.get();
        let keys = self.visible_keys();
        let rows: &dyn openapp_widget::RowKeys<usize> = &keys;
        // F8 — the highlight follows its candidate; one that left the visible
        // set is cleared (never retargeted onto another candidate).
        if let Some(highlighted) = self.highlighted_index.peek() {
            if rows.position(&highlighted).is_none() {
                self.highlighted_index.set_if_changed(None);
            }
        }
        self.cursor.reconcile(rows, false, |index| {
            rows.key_at(index)
                .is_some_and(|original| self.candidate_is_enabled(original))
        });
    }

    fn option_is_enabled(&self, item: &T) -> bool {
        self.row_enabled
            .as_ref()
            .is_none_or(|enabled| enabled(item))
    }

    /// Find the first option whose label matches `text` exactly
    /// (case-sensitive). Returns the index in `options` if matched.
    fn find_exact_label_match(&self, text: &str) -> Option<usize> {
        let options = self.options.peek();
        for (i, opt) in options.iter().enumerate() {
            if (self.option_label)(opt) == text {
                return Some(i);
            }
        }
        None
    }

    /// Dispatch Enter (the `allow_freeform` × known-option-match table). Returns
    /// whether the event was handled.
    fn dispatch_enter(&self) -> bool {
        let had_highlight = self.highlighted_index.peek().is_some();
        if self.reconcile_option_pool() && had_highlight {
            return true;
        }
        self.recompute_filtered();
        if had_highlight && self.highlighted_index.peek().is_none() {
            return true;
        }
        // If a row is highlighted, Enter acts on THAT row — never the text
        // exact-match / freeform path (Arrow-Up/Down + Enter contract,
        // regardless of text-match). Re-validate the held highlight against
        // the LIVE `indices` + `options` at dispatch time: if the options
        // shrank below the highlight with no intervening frame to clamp it
        // (`recompute_filtered`), `indices.get(hi)` / `options.get(orig)` is
        // None and Enter is a GUARDED NO-OP — it fires nothing for a phantom
        // row and must NOT fall through to fire an exact-match for a row the
        // user never highlighted. Mirrors `CommandPalette`/`ActionPalette`
        // `select_visual`'s early return on an out-of-range visual index.
        if let Some(hi) = self.highlighted_index.peek() {
            // F8 — the highlight is a POOL index; it acts only while its
            // candidate is still a visible row.
            self.activate_candidate(hi, true);
            // A highlight was set: Enter is fully resolved here (fired above or
            // a guarded no-op for a stale/OOB highlight). Do not fall through.
            return true;
        }
        // No highlighted row — consult the exact-match path.
        let text = self.text.peek();
        if let Some(orig_idx) = self.find_exact_label_match(&text) {
            self.activate_candidate(orig_idx, false);
            return true;
        }
        // No known-option match — branch on allow_freeform.
        if self.allow_freeform {
            self.fire_on_submit(&text);
            return true;
        }
        // allow_freeform=false + no match: no-op (eat the keypress;
        // popup stays open).
        true
    }

    /// One commit for all modalities. Listed candidates must still be visible;
    /// exact text matches preserve the explicit full-pool match contract.
    fn activate_candidate(&self, original: usize, visible_only: bool) -> bool {
        if self.reconcile_option_pool() {
            return false;
        }
        self.recompute_filtered();
        if visible_only
            && openapp_widget::RowKeys::position(&self.visible_keys(), &original).is_none()
        {
            return false;
        }
        let Some(option) = self.options.peek().get(original).cloned() else {
            return false;
        };
        if !self.option_is_enabled(&option) {
            return false;
        }
        if let Some(commit) = &self.choice_commit {
            if !commit(&option) {
                return false;
            }
            self.text.set_if_changed(String::new());
        }
        self.fire_on_select(&option);
        if self.choice_commit.is_none() {
            let label = (self.option_label)(&option);
            // The field takes the label now, so its caret can go behind it.
            if let Some(input) = self.input.borrow().as_ref() {
                input.set_text(&label);
                input.caret_to_end();
            }
            self.text.set_if_changed(label);
        }
        self.is_open.set(false);
        self.highlighted_index.set_if_changed(None);
        true
    }

    fn fire_on_select(&self, opt: &T) {
        self.selected.fire(opt.clone());
    }

    fn fire_on_submit(&self, text: &str) {
        if let Some(commit) = &self.query_commit {
            if !commit(text) {
                return;
            }
            self.text.set_if_changed(String::new());
            self.is_open.set(false);
            self.highlighted_index.set_if_changed(None);
        }
        self.submitted.fire(text.to_string());
    }

    /// **ONE-SHOT event: an option was selected** (the body-side accessor —
    /// the same event the outer [`Combobox::selected`] mints; a directly
    /// constructed `Self::new_for_test` body subscribes here).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn selected(&self) -> Event<T> {
        self.selected.get()
    }

    /// **ONE-SHOT event: free text was submitted** (body-side accessor of
    /// [`Combobox::submitted`]).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn submitted(&self) -> Event<String> {
        self.submitted.get()
    }

    /// Results navigation publishes once and reveals against prepared geometry.
    fn navigate(&self, step: crate::row_cursor::RowStep) {
        self.recompute_filtered_cells();
        let keys = self.visible_keys();
        let rows: &dyn openapp_widget::RowKeys<usize> = &keys;
        let row_height = self.viewport_geometry().row_height;
        let inset_height = self
            .viewport_insets()
            .combined()
            .expand(Size::default())
            .height;
        let viewport = self.viewport_geometry().height();
        let page = crate::row_cursor::page_size(viewport - inset_height, row_height);
        let _ = self.cursor.step(rows, step, page, |index| {
            rows.key_at(index)
                .is_some_and(|original| self.candidate_is_enabled(original))
        });
        // w7-15b — a keyboard highlight is the declared `follow`'s (revealed at
        // this frame's commit).
    }
}

#[cfg(any(test, feature = "__test-support"))]
impl<T: Clone + Send + 'static> ComboboxBody<T> {
    /// Test-only: the current self-managed vertical scroll offset (logical px).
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

    /// Test-only: drive the keyboard highlight (the value the production arrow
    /// arms write) so the highlight-into-view scroll path can be exercised.
    /// `idx` is the candidate's POOL index.
    pub fn set_highlighted_for_test(&self, idx: Option<usize>) {
        self.highlighted_index.set_if_changed(idx);
    }

    /// Test-only: force the body's open flag. The runtime normally shares this
    /// `is_open` `Signal` with the outer [`Combobox`]; a directly-constructed
    /// [`Self::new_for_test`] body starts OPEN, so the a11y coverage witness
    /// uses this to drive the `accessibility()` open/closed emission arms (the
    /// closed body publishes no node).
    pub fn set_open_for_test(&self, open: bool) {
        self.is_open.set(open);
    }

    /// Test-only: the current highlighted visual-row index (the value the
    /// keyboard arrows AND pointer hover share, and that Enter commits). Lets
    /// the menu-tracking hover witness assert the `MouseMove` → highlight map.
    pub fn highlighted_index_for_test(&self) -> Option<usize> {
        self.highlighted_index.peek()
    }

    /// Test-only: the bound input text signal (written to the picked
    /// option's label on a row click), for the scrolled-hit-test witness that
    /// mounts the body and reads which row a dispatched click selected.
    pub fn text_signal_for_test(&self) -> ReadSignal<String> {
        self.text.read_only()
    }
}

#[cfg(any(test, feature = "__test-support"))]
impl ComboboxBody<String> {
    /// Test-only: construct an OPEN results body over `labels` (identity label,
    /// empty filter text so every label matches), with the given `max_results`.
    /// Lets the scroll / highlight-into-view tests drive `paint` / `handle`
    /// without standing up the live Combobox popup mount stack.
    pub fn new_for_test(labels: Vec<String>, max_results: usize) -> Self {
        let n = labels.len();
        let options = Signal::new(labels).read_only();
        let option_observer = Rc::new(openapp_signals::ReadObserver::new());
        option_observer.track(|| {
            let _ = options.get();
        });
        option_observer.acknowledge(option_observer.revision());
        let highlighted_index = Signal::new(None);
        ComboboxBody {
            text_kind: openapp_paint::TextKind::Label,
            text_slots: StyleSlots::default(),
            length_context: Default::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            panel_style: Rc::new(openapp_widget::SurfaceChrome::default()),
            row_label_style: openapp_widget::LabelStyle::new(),
            text: Signal::new(String::new()).into(),
            options,
            option_observer,
            is_open: Signal::new(true),
            cursor: crate::row_cursor::RowCursor::from_signal(highlighted_index.clone(), false)
                .without_initial_previous(),
            highlighted_index,
            row_enabled: None,
            option_label: Rc::new(|s: &String| s.clone()),
            option_display: None,
            option_typeface: None,
            option_renderer: None,
            matcher: RefCell::new(Rc::new(default_substring_matcher)),
            max_results,
            filter_state: RefCell::new(FilterState {
                indices: (0..n).collect(),
                scores: vec![MatchScore::default(); n],
            }),
            row_bounds: RefCell::new(Vec::new()),
            custom: None,
            geometry_bounds: openapp_widget::GeometryBounds::default(),
            allow_freeform: true,
            selected: Rc::new(crate::lazy_event::LazyEvent::new()),
            submitted: Rc::new(crate::lazy_event::LazyEvent::new()),
            choice_commit: None,
            query_commit: None,
            input: Rc::new(RefCell::new(None)),
            scroll: openapp_widget::ScrollController::new(),
            viewport: Rc::new(openapp_widget::PreparedGeometry::default()),
            #[cfg(any(test, feature = "__test-support"))]
            viewport_evaluations: Rc::new(Cell::new(0)),
            pointer: openapp_widget::ItemPointerState::new(),
        }
    }
}

impl<T: Clone + Send + 'static> ComboboxBody<T> {
    /// The string a row DRAWS + names itself with: the `option_display`
    /// projection when one is installed, else the canonical `option_label`. The
    /// SELECT write-back and the matcher deliberately do NOT route through this —
    /// they use `option_label` — so a decorated display never corrupts the
    /// stored value.
    fn display_of(&self, opt: &T) -> String {
        match &self.option_display {
            Some(f) => f(opt),
            None => (self.option_label)(opt),
        }
    }

    /// Build a dropdown row's label paragraph, shaped in the per-row FACE when
    /// an `option_typeface` resolver yields a non-empty family (the FontPicker
    /// per-face preview), else the system-default face. Shared by `paint` and
    /// the __test-support observer so a witness sees the EXACT render path.
    fn row_label_paragraph(
        &self,
        opt: &T,
        theme: &openapp_style::ComputedStyle,
        label: &str,
        fg: Color,
        font_size: f32,
        direction: openapp_geo::LayoutDirection,
    ) -> LaidOutParagraph {
        let cascade = crate::typography::picker_text_cascade(
            theme,
            &self.text_slots,
            self.text_kind,
            openapp_style::PseudoStates::default(),
        );
        let theme = &cascade;
        let paragraph = {
            let family = self
                .option_typeface
                .as_ref()
                .and_then(|f| f(opt))
                .unwrap_or_default();
            if family.is_empty() {
                crate::typography::paragraph(theme, direction, label, font_size, fg)
            } else if crate::typography::text_style(theme, font_size, fg)
                == openapp_text::TextStyle::plain(font_size, fg)
                && theme.text_transform == openapp_style::TextTransform::None
                && openapp_style::defaults::line_height(
                    theme,
                    openapp_style::defaults::LineBoxRole::Text,
                )
                .is_none()
            {
                LaidOutParagraph::from_simple_string_in_family(
                    label, font_size, fg, &family, direction,
                )
            } else {
                let mut themed = theme.clone();
                themed.font_family = family;
                crate::typography::paragraph(&themed, direction, label, font_size, fg)
            }
        };
        paragraph.with_text_kind(self.text_kind)
    }

    /// Test-only: the `PaintCacheKey` of a row's label paragraph, built through
    /// the REAL `paint` row-render path ([`Self::row_label_paragraph`]). The key
    /// carries `font_family`, so a witness can assert the row was shaped in its
    /// own face (band-aid-immune — a key built with the named family cannot equal
    /// the default-face key).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn row_label_cache_key_for_test(
        &self,
        opt: &T,
        fg: Color,
    ) -> Option<openapp_paint::PaintCacheKey> {
        use openapp_paint::Paragraph;
        let label = self.display_of(opt);
        self.row_label_paragraph(
            opt,
            &openapp_style::ComputedStyle::root_default(),
            &label,
            fg,
            self.popup_metrics(&openapp_style::ComputedStyle::root_default())
                .font_size,
            // The cache key of a row label in a left-to-right window.
            openapp_geo::LayoutDirection::Ltr,
        )
        .cache_key()
    }
}

impl<T: Clone + Send + 'static> Renderable for ComboboxBody<T> {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.length_context.capture(&ctx.theme);
        let geometry = self.viewport_geometry();
        let (font_size, row_height) = (geometry.font_size, geometry.row_height);
        let popup_content = geometry.content_in(&self.geometry_bounds);
        // The body's own box — the anchor the per-candidate AX item rects are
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

        let state = self.filter_state.borrow();
        // P4.21 #REACT-2 — read via `.get()` so the painting widget's
        // tracking entry (pushed by `paint_subtree`) registers a
        // PaintOnly subscription. Pre-fix these were `.peek()` reads,
        // so external writes to `options` / `highlighted_index` did not
        // mark the widget paint-dirty (INVESTIGATION.md:335-338).
        let options = self.options.get();
        let hi = self.highlighted_index.get();
        let looks = crate::pseudo_state_paint::popup_list_looks(&ctx.theme, ctx.app_theme());

        let content_h = geometry.content_height(state.indices.len().min(self.max_results));
        let viewport_h = geometry.height();
        let max_scroll = (content_h - viewport_h).max(0.0);
        let scroll = self.scroll.offset_signal().get().y.clamp(0.0, max_scroll);
        // Clip the rows to the body interior so scrolled-out rows are hidden
        // (never the unreachable off-screen overdraw of the v0.1 body).
        ctx.painter.save();
        let clip = geometry.clip_in(&self.geometry_bounds);
        ctx.painter.clip_rrect(clip.band, clip.corner_radius);

        let top = bounds.origin.y;
        for (visual_i, &orig_idx) in state.indices.iter().take(self.max_results).enumerate() {
            // In production `prepare_geometry` fills `row_bounds` before paint, so
            // this read is always `Some`. A DETACHED paint (a `PaintCtx` over an
            // arena this body was never prepared into — e.g. the light/dark golden
            // harness that paints the popup content directly) has no preparation
            // pass, so `row_bounds` is empty; fall back to the SAME row-rect
            // formula `prepare_geometry` uses so the option labels still shape and
            // paint (the pre-geometry-unification paint was self-sufficient — b46801d00
            // moved the geometry to preparation and left detached paint blank).
            let row = match self.row_bounds.borrow().get(visual_i).copied() {
                Some(prepared) => prepared,
                None => openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(
                        popup_content.origin.x,
                        popup_content.origin.y - scroll + visual_i as f32 * row_height,
                    ),
                    size: Size {
                        width: popup_content.size.width,
                        height: row_height,
                    },
                },
            };
            let y = row.origin.y;
            // Skip painting rows fully outside the viewport, but still record
            // their (screen-space) rects so the hit-test stays index-aligned.
            let visible = y + row_height > top && y < top + viewport_h;
            // Card `w3-03`: the highlighted row is the SELECTION pair — the
            // accent fill, its label (or custom row) inked `on_selection`. (It
            // was the inherited text ink @ 40.)
            // w6-05b1 — through the one item paint door, as the row's SELECTED
            // item (the highlight: the keys' row or the row under the pointer,
            // one cursor).
            let highlighted = visible && Some(orig_idx) == hi;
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
            if visible {
                if let Some(opt) = options.get(orig_idx) {
                    if self.option_renderer.is_some() {
                        // The row is a mounted node: the runtime paints it
                        // over this wash, in its `ItemRow`'s ink.
                    } else {
                        let label = self.display_of(opt);
                        let para = self.row_label_paragraph(
                            opt,
                            &ctx.theme,
                            &label,
                            fg,
                            font_size,
                            ctx.direction,
                        );
                        ctx.painter.save();
                        ctx.painter.clip_rect(row);
                        let band = openapp_geo::space::Rect {
                            origin: openapp_geo::space::Point::new(
                                row.origin.x + 6.0,
                                row.origin.y,
                            ),
                            size: Size {
                                width: (row.size.width - 6.0).max(0.0),
                                height: row_height,
                            },
                        };
                        // w5-105a: the row's label starts at the window's start.
                        ctx.painter.draw_paragraph(
                            &para,
                            para.origin_in(
                                {
                                    let mut placed = band;
                                    placed.origin.x = row.origin.x
                                        + ctx.direction.leading_offset(
                                            row.size.width - placed.size.width,
                                            placed.origin.x - row.origin.x,
                                        );
                                    placed
                                },
                                TextBox::CapBand,
                                crate::mirror::align(ctx.direction, Alignment::CenterLeft),
                            ),
                        );
                        ctx.painter.restore();
                    }
                }
            }
        }
        ctx.painter.restore();
    }
}

impl<T: Clone + Send + 'static> openapp_widget::Sizable for ComboboxBody<T> {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl<T: Clone + Send + 'static> ComboboxBody<T> {
    fn apply_ax_item(&self, key: u64, action: openapp_a11y::AxItemAction) {
        if self.reconcile_option_pool() {
            return;
        }
        if let openapp_a11y::AxItemAction::Click = action {
            // w6-05b1 — the item names its candidate by `ax_key(original)`
            // among the live candidates (a stale node names none).
            let Some((_, original)) = openapp_widget::row_of_ax_key(&self.candidate_keys(), key)
            else {
                return;
            };
            self.activate_candidate(original, true);
        }
    }
}

impl<T: Clone + Send + 'static> Widget for ComboboxBody<T> {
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
        let _ = self.options.get();
        let _ = self.text.get();
        self.recompute_filtered();
        let count = self
            .filter_state
            .borrow()
            .indices
            .len()
            .min(self.max_results);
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

    /// The open results list is a scroll viewport the
    /// runtime drives (`EdgePolicy::Chain`; its chain ends at the overlay
    /// root) and commits: the viewport is the panel, the content the visible
    /// results (capped at `max_results`) plus insets.
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        if let Some(custom) = &self.custom {
            custom.rows.bind(mount);
        }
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
            // w6-05b2-ii — the custom rows are this viewport's children:
            // the runtime translates and clips them by the offset.
            .children()
            .extent(|list: &Self, ctx, bounds| {
                list.recompute_filtered();
                let rows = list
                    .filter_state
                    .borrow()
                    .indices
                    .len()
                    .min(list.max_results);
                Size {
                    width: bounds.size.width,
                    height: list.popup_metrics(ctx.theme).content_height(rows),
                }
            })
            // w7-15b (D3) — the keyboard / query highlight's row, revealed by
            // the engine at its commit when it changes; a pointer-set
            // highlight is not followed ("hover doesn't scroll, keys do").
            .follow(|list: &Self, ctx, bounds| {
                let key = list.highlighted_index.get()?;
                if list.pointer.peek().hovered == Some(key) {
                    return None;
                }
                let highlighted = openapp_widget::RowKeys::position(&list.visible_keys(), &key)?;
                let metrics = list.popup_metrics(ctx.theme);
                let row_height = metrics.row_height;
                let inset = metrics.content_height(0);
                Some(
                    openapp_geo::space::Rect::<openapp_geo::space::Content>::new(
                        0.0,
                        highlighted as f32 * row_height,
                        bounds.size.width,
                        row_height + inset,
                    ),
                )
            }),
        );
        // w6-05b1 — the visible result rows are this body's ITEMS (keyed by
        // POOL index, F8): the runtime resolves the row under the pointer (at
        // the prepared row pitch, across the scroll body) and moves the ONE
        // highlight with it.
        mount.item_host(
            openapp_widget::ItemHost::new(
                &self.pointer,
                |list: &Self| {
                    Rc::new(list.visible_keys()) as Rc<dyn openapp_widget::RowKeys<usize>>
                },
                |list: &Self, _bounds| list.item_geometry(),
            )
            .enabled(|list: &Self, original: &usize| list.candidate_is_enabled(*original))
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
        self.recompute_filtered();
        let state = self.filter_state.borrow();
        // ── Scroll geometry ────────────────────────────────────────────────
        // `n` rows of content shown in a `viewport_h`-tall window.
        let n = state.indices.len().min(self.max_results);
        let content_h = geometry.content_height(n);
        let viewport_h = geometry.height();
        let max_scroll = (content_h - viewport_h).max(0.0);
        // w5-14b — the extents are the declaration's (committed before this
        // preparation, from the same metrics).
        // Wheel offset (subscribing so a scroll re-paints), clamped into range.
        let raw_scroll = self.scroll.offset_signal().get().y;
        let scroll = if raw_scroll.is_finite() {
            raw_scroll.clamp(0.0, max_scroll)
        } else {
            0.0
        };
        *self.row_bounds.borrow_mut() = (0..n)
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
        drop(state);
        // w6-05b2-ii — the custom rows' inks: the highlight is the row's
        // SELECTED state (F3), inked as the paint's selection pair.
        if let Some(custom) = &self.custom {
            let looks = crate::pseudo_state_paint::popup_list_looks(ctx.theme, ctx.app_theme);
            custom.rows.set_inks(
                crate::pseudo_state_paint::RowInks::of(&looks, ctx.app_theme, false)
                    .item_inks(openapp_style::defaults::disabled_opacity(ctx.app_theme)),
            );
        }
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
        if matches!(event, UiEvent::MouseUp { .. }) && self.reconcile_option_pool() {
            return EventResult::Handled;
        }
        // **Card CB-combobox-embed-textfield — the focus-scoped list-nav gate**
        // (command-palette CP precedent). While the dropdown is mounted, the
        // runtime pal-4 non-spatial key router delivers KeyDown / TextInput to
        // THIS body's `handle` FIRST (before the focused-widget walk). The body
        // claims ONLY the LIST-navigation keys (Up / Down / Enter) and YIELDS
        // (`Ignored`) every EDITING key — printable-character `KeyDown`,
        // `Backspace`, and `TextInput` — so the runtime popup-body route's
        // `== Handled` match-guard FAILS and the event falls through to the
        // focused field — the trigger's own `TextField` (the query SSOT). Escape is
        // consumed upstream by the popup-stack Esc dismiss arm, so it never
        // reaches here. IME (`ImeComposition` / `ImeCommit`) never reaches this
        // method at all — the runtime IME pre-dispatch arm routes it straight to
        // the focused field's registered `TextModel`.
        if let UiEvent::KeyDown {
            key,
            modifiers,
            repeat,
            ..
        } = event
        {
            if self
                .input
                .borrow()
                .as_ref()
                .is_some_and(|h| h.composition_range().is_some())
            {
                return EventResult::Ignored;
            }
            if let Some(step) = crate::row_cursor::RowStep::for_key(key, *modifiers, true) {
                self.navigate(step);
                return EventResult::Handled;
            }
            match key {
                // A held Enter chooses or submits once.
                Key::Enter if *repeat => return EventResult::Handled,
                Key::Enter => {
                    self.dispatch_enter();
                    return EventResult::Handled;
                }
                // Editing keys (printable `Character`, `Backspace`) YIELD to the
                // auto-focused embedded field via the popup-body-route
                // fall-through. The bespoke append arms are retired — the field
                // owns the query text.
                _ => return EventResult::Ignored,
            }
        }
        if let UiEvent::MouseUp {
            button: MouseButton::Left,
            ..
        } = event
        {
            // The release commits the row the RUNTIME resolved under the
            // pointer (this body's item host, enabled rows only).
            // F8 — the item key IS the candidate's pool index.
            if let Some(orig_idx) = self.pointer.peek().hovered {
                if self.activate_candidate(orig_idx, true) {
                    return EventResult::Handled;
                }
            }
        }
        EventResult::Ignored
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn type_name(&self) -> &'static str {
        "ComboboxBody"
    }

    /// The custom renderer's MOUNTED rows (none without
    /// a renderer: the body paints its default rows itself, F5).
    fn children(&self, out: &mut Vec<WidgetId>) {
        if let Some(custom) = &self.custom {
            custom.rows.children(out);
        }
    }

    fn forget_child(&mut self, id: WidgetId) {
        if let Some(custom) = &self.custom {
            custom.rows.forget(id);
        }
    }

    /// A structural container sized as the measured
    /// popup body it was ([`Widget::measure_context`]); the rows it places
    /// never size it.
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Measured,
            Vec::new(),
        ))
    }

    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        None
    }

    /// The layout asks for the custom rows' band
    /// (through the band gate) and places each mounted row on its result
    /// band inside the panel's insets, offset-free (the viewport translates
    /// and clips them). Key = the option's POOL index; the highlight is the
    /// row's SELECTED state.
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        let Some(custom) = &self.custom else {
            return Some(openapp_widget::StructuralPlacement::new(Vec::new()));
        };
        let Some(renderer) = self.option_renderer.clone() else {
            return Some(openapp_widget::StructuralPlacement::new(Vec::new()));
        };
        self.length_context.capture(cascade);
        let pitch = self.popup_metrics(cascade).row_height;
        custom.pitch.set(pitch);
        self.recompute_filtered();
        let keys = self.visible_keys();
        let count = openapp_widget::RowKeys::len(&keys);
        let window = custom.window.get();
        let band = openapp_widget::ItemRows::<usize>::band(
            window.start.min(count)..window.end.min(count),
            count,
        );
        let wanted: Vec<usize> = band
            .filter_map(|position| openapp_widget::RowKeys::key_at(&keys, position))
            .collect();
        let scores: std::collections::HashMap<usize, MatchScore> = {
            let state = self.filter_state.borrow();
            state
                .indices
                .iter()
                .copied()
                .zip(state.scores.iter().cloned())
                .collect()
        };
        let highlight = self.highlighted_index.clone();
        let state: openapp_widget::RowState<usize> = Rc::new(move |original: &usize| {
            openapp_widget::ItemState::default().with_selected(highlight.get() == Some(*original))
        });
        let options = self.options.clone();
        let template: openapp_widget::RowTemplate<usize> = Rc::new(
            move |original: &usize, _state| match options.peek().get(*original) {
                Some(option) => {
                    renderer(option, &scores.get(original).cloned().unwrap_or_default())
                }
                None => Box::new(crate::spacer::spacer()) as Box<dyn Widget>,
            },
        );
        custom
            .rows
            .want(wanted, Some(custom.content.get()), &state, &template);
        let content = self
            .popup_metrics(cascade)
            .insets
            .content_rect(openapp_geo::space::Rect::<openapp_geo::space::Visual>::new(
                0.0,
                0.0,
                own_solved_size.width,
                own_solved_size.height,
            ));
        Some(openapp_widget::StructuralPlacement::new(
            custom.rows.placements(|original| {
                openapp_widget::RowKeys::position(&keys, original).map(|position| {
                    openapp_geo::space::Rect::new(
                        content.origin.x,
                        content.origin.y + position as f32 * pitch,
                        content.size.width,
                        pitch,
                    )
                })
            }),
        ))
    }

    /// **AccessKit accessibility-node override (the composition
    /// leg).** Publishes a `ListBox` node when the popup
    /// body is open (`is_open == true`); returns `None` otherwise.
    /// The outer Combobox's `accessibility()` reports the combobox
    /// shell; the popup-stack walk in
    /// `crates/openapp-widget/src/accessibility_publish.rs` attaches
    /// this listbox as a child of the popup root, satisfying the
    /// #COMP-1 contract.
    ///
    /// **The highlight readout.** The candidate rows are paint-only (a
    /// `ComboboxBody` mints no per-row arena children), so per-option
    /// `ListBoxOption` nodes cannot exist; the listbox node instead carries the
    /// live keyboard highlight over the FILTERED candidate list — the
    /// `crate::collection_a11y` pattern shared with the flat collections.
    /// `value` speaks the highlighted row's 1-based position within the current
    /// match set (`"Row 2 of 5"`) or, with nothing highlighted, the match count
    /// (`"5 items"`). The container (`crate::collection_a11y::container_node`)
    /// carries no name and is never selected — the highlighted
    /// candidate is its own `ListBoxOption` item. The reactive
    /// republish rides the body's paint-side subscriptions (`highlighted_index`
    /// / `options` / `text` are `.get()` in `layout`/`paint`), so a
    /// keyboard-nav move or a filter change repaints AND republishes this node;
    /// this method peeks (those paint/layout reads own the edges).
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        if !self.is_open.peek() {
            return None;
        }
        let filter = self.filter_state.borrow();
        let match_count = filter.indices.len();
        // F8 — the highlight is a POOL index: its label is the option's, its
        // place its display slot among the matches.
        let highlighted = self
            .highlighted_index
            .peek()
            .filter(|original| filter.indices.contains(original));
        let position =
            highlighted.and_then(|original| filter.indices.iter().position(|&o| o == original));
        let value = crate::collection_a11y::collection_value(
            usize::from(highlighted.is_some()),
            position,
            match_count,
        );
        // The NS-tier container door (heat 1 / U6-4): the readout in `value`,
        // no name, never selected — the highlighted candidate is its own item.
        Some(crate::collection_a11y::container_node(
            openapp_a11y::AxRole::ListBox,
            Some(value),
        ))
    }

    /// **container-item-nodes (a11y-airtight) — per-candidate `ListBoxOption`
    /// children WHEN OPEN.** The open results body enumerates its FILTERED
    /// candidate window (the same `indices.take(max_results)` rows `paint`
    /// draws) as `ListBoxOption` nodes, each NAMED via `option_label`, carrying
    /// the live keyboard-highlight as its `selected` bit (the SAME
    /// highlight→selected mapping the body's container node uses,
    /// `combobox.rs`) + its 1-based display position within the match set. A
    /// VoiceOver user walks the candidates, hears which is highlighted + "2 of
    /// 5", and presses one to commit it — the developer writes ZERO a11y code.
    ///
    /// Returns `None` when the body is closed, matching the
    /// [`Self::accessibility`] open-gate (the engine then sheds every item id —
    /// no ghost candidate survives a close / a filter that empties the set).
    ///
    /// - `total` = the full filtered match count (`filter_state.indices.len()`),
    ///   stamped `size_of_set`, so an AT hears "of 50" even when only
    ///   `max_results` rows render.
    /// - `position` = the row's 0-based DISPLAY index in the filtered window.
    /// - `key` = the candidate's ORIGINAL option index (a STABLE identity under
    ///   re-filtering — the toast lesson: a survivor keeps its NodeId when the
    ///   query changes its display slot), reused by the inbound routing.
    ///
    /// Peeked (non-subscribing); the paint-side `highlighted_index` / `options`
    /// / `text` `.get()`s own the republish edge.
    ///
    /// **GEOMETRY.** Each candidate's [`openapp_a11y::AxItem::rect`] is its OWN
    /// painted row — the `Self::row_bounds` entry `paint` prepared (indexed by
    /// the same DISPLAY slot `visual_i` this walk uses) and the MouseUp arm
    /// hit-tests — folded to widget-local (the body's own box,
    /// the shared committed bounds) by
    /// `crate::collection_a11y::item_rect_local`. `row_bounds` already carries
    /// the `Self::scroll` viewport offset, so a scrolled list
    /// republishes MOVED frames. Without the rect every candidate node is an
    /// `NSRect::ZERO` element the macOS accessibility cursor skips and Voice
    /// Control cannot click.
    fn accessibility_items(&self) -> Option<openapp_a11y::AxItemCollection> {
        if !self.is_open.peek() {
            return None;
        }
        let highlighted = self.highlighted_index.peek();
        let options = self.options.peek();
        let painted_bounds = self.geometry_bounds.peek().unwrap_or_default();
        let rows = self.row_bounds.borrow();
        // w6-05b1 — through the ONE accessibility-item door (fork F8: the
        // identity is the candidate's ORIGINAL option index, its place its
        // display slot among the live candidates).
        let keys = self.candidate_keys();
        let filter = self.filter_state.borrow();
        let items: Vec<_> = filter
            .indices
            .iter()
            .take(self.max_results)
            .enumerate()
            .filter_map(|(visual_i, &orig_idx)| {
                let opt = options.get(orig_idx)?;
                openapp_widget::ax_item(
                    &keys,
                    &orig_idx,
                    crate::collection_a11y::item_node_full(
                        openapp_a11y::AxRole::ListBoxOption,
                        Some(self.display_of(opt)),
                        Some(orig_idx) == highlighted,
                        None,
                        None,
                    ),
                    // The candidate's OWN frame, from the SAME `row_bounds` row
                    // paint drew the label in and the item host resolves.
                    rows.get(visual_i)
                        .and_then(|r| crate::collection_a11y::item_rect_local(painted_bounds, *r)),
                )
            })
            .collect();
        Some(openapp_widget::ax_items(&keys, items))
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Default matcher — substring case-insensitive
// ─────────────────────────────────────────────────────────────────────────

/// Default matcher: substring case-insensitive. Returns a
/// `Some(MatchScore)` for matches (prefix match scores higher than
/// mid-substring; `matched_indices` = the matched char span), `None` for
/// non-matches. Pure function; consumed by
/// [`ComboboxBody::recompute_filtered`].
fn default_substring_matcher<T>(
    opt: &T,
    query: &str,
    label_fn: &dyn Fn(&T) -> String,
) -> Option<MatchScore> {
    if query.is_empty() {
        return Some(MatchScore::default());
    }
    let label = label_fn(opt);
    let label_lower = label.to_lowercase();
    let q_lower = query.to_lowercase();
    if let Some(pos) = label_lower.find(&q_lower) {
        // Score: 100 if match-at-start, else 50 (mid-substring), minus
        // the position offset so earlier matches sort first. Integer-
        // derived values widened to the §41 `f32` score (deterministic-
        // filter contract holds: exact small integers + total_cmp sort).
        let base = if pos == 0 { 100 } else { 50 };
        let score = (base - (pos as i32).min(40)) as f32;
        // Matched-char span: char positions in the case-folded label
        // (byte offset `pos` mapped to a char index).
        let start_char = label_lower[..pos].chars().count();
        let match_chars = q_lower.chars().count();
        Some(MatchScore {
            score,
            matched_indices: (start_char..start_char + match_chars).collect(),
        })
    } else {
        None
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Combobox<T>
// ─────────────────────────────────────────────────────────────────────────

/// Combobox widget.
///
/// The widget exposes a text input field with a dropdown that lists
/// filtered options from a reactive `Signal<Vec<T>>`. The dropdown
/// is a [`openapp_widget::PopupWhen`] — the popup
/// primitive verbatim.
///
/// Construction:
///
/// ```ignore
/// use openapp_widgets::Combobox;
/// use openapp_signals::Signal;
///
/// let text: Signal<String> = Signal::new(String::new());
/// let options: Signal<Vec<String>> = Signal::new(vec![
///     String::from("Priority Low"),
///     String::from("Priority Medium"),
///     String::from("Priority High"),
/// ]);
/// let combo = Combobox::new(text)
///     .options(options)
///     .option_label(|s: &String| s.clone())
///     .placeholder("Type a priority…")
///     .allow_freeform(true);
/// let _picked = combo.selected().subscribe(|opt: &String| eprintln!("selected: {opt}"));
/// let _typed = combo.submitted().subscribe(|raw: &String| eprintln!("submitted: {raw}"));
/// ```
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct Combobox<T: Clone + Send + 'static> {
    text_kind: openapp_paint::TextKind,
    panel_style: openapp_widget::SurfaceChrome,
    /// The built-in row label part (resting ink + type size).
    row_label_style: openapp_widget::LabelStyle,
    sizing: openapp_widget::LayoutStyle,
    row_enabled: Option<std::rc::Rc<dyn Fn(&T) -> bool>>,
    /// Caller-bound text signal — shared with the dropdown body
    /// via the SAME `SignalCell`. Held on the Combobox so the
    /// chevron-click rebuild can pass the handle into a fresh
    /// body without losing the user-typed value.
    text: SignalBinding<String>,
    /// **The trigger's own editable field.** The trigger IS a
    /// `TextField` (two-way bound to `text`), laid out at the trigger's text
    /// rect: it paints the text, placeholder, caret, selection and IME
    /// preedit, holds focus, and is the tab stop — the `NumberField`
    /// substrate. `None` until [`Widget::register_children`] inserts it (and
    /// on a harness arena without a text-model registry, where the trigger
    /// stays a focusable leaf that paints only its chrome).
    field_id: Cell<Option<WidgetId>>,
    configure_input: Option<Rc<dyn Fn(InputField) -> InputField>>,
    /// The trigger field's USER-edit revision (the field bumps
    /// it for every edit the user makes, never for a write through `text`),
    /// read by `typing_effect` so typing opens the list (the
    /// `min_chars_to_open`: "gates every open path (input click,
    /// ArrowDown/Up, typing)"). A selection write-back or an app write to
    /// `text` is not typing and never opens it.
    edits: Signal<u64>,
    /// The list's host: a [`openapp_widget::PopupWhen`] bound
    /// to `is_open`, inserted as this trigger's child and placed on its text
    /// band. ONE door: every open path (a press, Enter / ArrowDown, typing,
    /// the accessibility Expand action, the menu-bar slide) only writes
    /// `is_open := true`, and the host mounts the list in the next layout pass
    /// (anchored below the trigger box); every close writes `false`
    /// (selection) or is written back by the popup (Esc, outside click).
    list_id: Cell<Option<WidgetId>>,
    /// This trigger's own id (written at mount into the
    /// reactive anchor source): the list anchors to the box that wears
    /// the ring, not to its host on the text band, so it clears the ring.
    self_id: openapp_widget::IdPublication,
    /// The list's effects, owned here (disposed with the
    /// trigger): typing opens the list, and an open list that filters to
    /// empty closes (no empty list, ever).
    list_effects: RefCell<Vec<openapp_signals::EffectHandle>>,
    /// Crate-internal: run by every open path just BEFORE the
    /// open gate (the `submit_hook` precedent; not public). A host whose
    /// options are filled lazily — `FontPicker`'s system-font enumeration —
    /// fills them here, so the gate ("no empty list, ever") sees the real rows
    /// and the list opens in the same gesture.
    before_open: Option<Rc<dyn Fn()>>,
    /// Caller-bound options signal — shared with the dropdown body.
    options: ReadSignal<Vec<T>>,
    option_observer: Rc<openapp_signals::ReadObserver>,
    /// Internal `is_open` flag — shared with the dropdown body.
    is_open: Signal<bool>,
    /// Highlighted index handle — shared with the dropdown body.
    highlighted_index: Signal<Option<usize>>,
    /// **Body-construction parts.**
    /// These Rc/Cell handles are captured once at builder time +
    /// re-injected into every fresh `ComboboxBody` constructed by
    /// the receiving [`Self::build_list_host`]. Mirrors
    /// `Toolbar::child_popup_builders` (per-child closure stash
    /// for popup-content reconstruction).
    option_label: Rc<dyn Fn(&T) -> String>,
    /// Optional per-row DISPLAY projection (see [`Self::option_display`]),
    /// re-injected into every fresh `ComboboxBody`. `None` (default) → each row
    /// displays its `option_label`; the stored/matched value is unaffected.
    option_display: Option<Rc<dyn Fn(&T) -> String>>,
    /// Optional per-row typeface resolver (see [`Self::option_typeface`]),
    /// re-injected into every fresh `ComboboxBody`. `None` (default) → rows in
    /// the system-default UI font.
    option_typeface: Option<Rc<dyn Fn(&T) -> Option<String>>>,
    /// Optional custom per-row renderer (`option_renderer`), re-injected
    /// into every fresh `ComboboxBody`. `None` (default) → label paragraphs.
    option_renderer: Option<OptionRendererFn<T>>,
    matcher: MatcherFn<T>,
    /// The `selected` / `submitted` one-shot slots, shared (`Rc`) into every
    /// fresh `ComboboxBody`.
    selected: Rc<crate::lazy_event::LazyEvent<T>>,
    submitted: Rc<crate::lazy_event::LazyEvent<String>>,
    choice_commit: Option<ChoiceCommit<T>>,
    query_commit: Option<QueryCommit>,
    input: SharedInput,
    max_results: usize,
    /// `min_chars_to_open` — the dropdown popup opens only once the
    /// bound text holds at least this many chars (default 0 = open on
    /// click/arrow as before; e.g. 1 requires typing first).
    min_chars_to_open: usize,
    placeholder: MaybeSignal<String>,
    allow_freeform: bool,
    /// `.disabled(..)` — static or reactive disabled state (the
    /// Dropdown/RadioGroup `MaybeSignal<bool>` idiom). A disabled combobox
    /// ignores all input events and dims its chrome.
    is_disabled: MaybeSignal<bool>,
    /// Read-only binding to the runtime's committed bounds.
    geometry_bounds: openapp_widget::GeometryBounds,
    /// The input band's row (`field_chrome::trigger_row`),
    /// stamped at layout; paint, the press hit-test and the field / list
    /// placement read it.
    trigger_row: Rc<Cell<f32>>,
    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,
    /// **Flat-toolbar styling — the ONE [`StyleSlots`] carrier** (the
    /// `with_theme` C3/C4 adoption, the `MenuButton`/`TextField` precedent).
    /// Written by the shared [`Styleable`] builders; any explicitly-set slot
    /// ([`StyleSlots::any_explicit`]) opts the input trigger OUT of the
    /// built-in surface-fill + border chrome and renders from the resolved
    /// slots instead (`resolve_style_slots` over the
    /// [`StyleSlots::from_text_field_palette`] fallback — a combobox IS an
    /// input field). Empty by default → the bespoke chrome fast path,
    /// byte-identical to pre-adoption.
    slots: StyleSlots<StyleProps>,
    /// focus-outline — the retained outline reach `paint_overflow` reads.
    effects: openapp_widget::SurfacePaintState,
    /// This node's pseudo-state bits as a signal (the arena's
    /// `pseudo_state_source`, taken at mount). Paint reads through it so a
    /// `FOCUS_WITHIN` flip — the popup's search field gaining / losing focus,
    /// which the runtime marks nothing dirty for — repaints the trigger's ring
    /// (family 3). `None` until mounted.
    node_states: openapp_widget::MountBound<openapp_widget::PseudoBits>,
}

impl<T: Clone + Send + 'static> Combobox<T> {
    /// Treat the chosen value and candidates as data text; default is Label.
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

    /// Crate-internal: see the `before_open` field.
    pub(crate) fn before_open(mut self, hook: impl Fn() + 'static) -> Self {
        self.before_open = Some(Rc::new(hook));
        self
    }

    /// Set a live row eligibility predicate. Navigation and activation consult
    /// current row data (or stable node identity), never a child's paint state.
    pub fn row_enabled(mut self, predicate: impl Fn(&T) -> bool + 'static) -> Self {
        self.row_enabled = Some(std::rc::Rc::new(predicate));
        self
    }

    /// Construct a new Combobox bound to the given text signal.
    ///
    /// Defaults:
    /// - `options` = an EMPTY pool — bind the candidate signal via the
    ///   [`Self::options`] builder.
    /// - String and `&'static str` options use their text as the default label.
    ///   Other option types require [`Self::option_label`] before paint.
    /// - `allow_freeform = true`.
    /// - `max_results = 50`.
    /// - `min_chars_to_open = 0`.
    /// - not disabled.
    /// - `placeholder = String::new()`.
    /// - Default matcher: substring case-insensitive.
    pub fn new(text: impl Into<SignalBinding<String>>) -> Self {
        let text: SignalBinding<String> = text.into();
        let options: ReadSignal<Vec<T>> = Signal::new(Vec::new()).read_only();
        let option_observer = Rc::new(openapp_signals::ReadObserver::new());
        option_observer.track(|| {
            let _ = options.get();
        });
        option_observer.acknowledge(option_observer.revision());
        let is_open: Signal<bool> = Signal::new(false);
        let highlighted_index: Signal<Option<usize>> = Signal::new(None);
        let label_fn: Rc<dyn Fn(&T) -> String> = Rc::new(|option: &T| {
            let value = option as &dyn std::any::Any;
            value
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| {
                    value
                        .downcast_ref::<&'static str>()
                        .map(|text| (*text).to_owned())
                })
                .unwrap_or_default()
        });
        let matcher: MatcherFn<T> = Rc::new(default_substring_matcher);
        Self {
            text_kind: openapp_paint::TextKind::Label,
            sizing: openapp_widget::LayoutStyle::default(),
            row_enabled: None,
            panel_style: openapp_widget::SurfaceChrome::default(),
            row_label_style: openapp_widget::LabelStyle::new(),
            text,
            field_id: Cell::new(None),
            configure_input: None,
            edits: Signal::new(0),
            list_id: Cell::new(None),
            self_id: openapp_widget::IdPublication::new(),
            list_effects: RefCell::new(Vec::new()),
            before_open: None,
            options,
            option_observer,
            is_open,
            highlighted_index,
            option_label: label_fn,
            option_display: None,
            option_typeface: None,
            option_renderer: None,
            matcher,
            selected: Rc::new(crate::lazy_event::LazyEvent::new()),
            submitted: Rc::new(crate::lazy_event::LazyEvent::new()),
            choice_commit: None,
            query_commit: None,
            input: Rc::new(RefCell::new(None)),
            max_results: DEFAULT_MAX_RESULTS,
            min_chars_to_open: 0,
            placeholder: MaybeSignal::value(String::new()),
            allow_freeform: true,
            is_disabled: MaybeSignal::value(false),
            geometry_bounds: openapp_widget::GeometryBounds::default(),
            trigger_row: Rc::new(Cell::new(openapp_style::stock_literals::CLOSED_FIELD_ROW)),
            ax: openapp_widget::AxDecl::default(),
            slots: StyleSlots::default(),
            effects: openapp_widget::SurfacePaintState::default(),
            node_states: openapp_widget::MountBound::new(),
        }
    }

    /// **The list's host**, the ONE door the list opens and
    /// closes through: a [`openapp_widget::PopupWhen`] bound to `is_open`
    /// that builds a fresh [`ComboboxBody`] on every open (from a factory
    /// captured after the builder chain) and mounts it in the layout pass
    /// after `is_open` turns `true`, anchored `Below` the trigger box — the
    /// widget that wears the ring, so the list clears it.
    ///
    /// - dismissing on outside-click + Escape, both written
    ///   back into `is_open` by the host;
    /// - form-flow delivery: a dismissing outside-click that lands on a text
    ///   field reaches it (a Combobox IS a text field, so a click from its
    ///   list into the next field is one hop), a click on anything else is
    ///   eaten;
    /// - an ACCESSORY of the trigger's field (`PopupFocus::Accessory`): the
    ///   field keeps focus and its keystrokes while the list is open;
    /// - a selection (`ComboboxBody::dispatch_enter`, a row click) writes
    ///   `is_open := false`, and the host dismisses the list.
    fn build_list_host(&self) -> openapp_widget::PopupWhen {
        let factory = self.body_factory();
        openapp_widget::popup_when(self.is_open.clone(), move || factory.build())
            .anchor(PopupAnchor::below())
            .anchor_target(self.self_id.read_only())
            .dismiss_on_outside_click(true)
            .deliver_outside_click_to_inputs()
            .dismiss_on_escape(true)
            .focus_role(PopupFocus::Accessory)
    }

    /// **The trigger's editable field**, two-way bound to the
    /// shared `text` SSOT (`text_field_bound`).
    ///
    /// - `chromeless`: the trigger paints the one field chrome (surface,
    ///   border, focus ring — the ring through FOCUS_WITHIN), so the field
    ///   must not nest a second frame inside it (the `NumberField` precedent).
    /// - `exclude_from_find` (the find-bar FB4 precedent): the combobox's own
    ///   input is never a ⌘F Findable target.
    /// - `spellcheck(false)`: a combobox value is a pick or a query, not
    ///   prose (the trigger text it replaces never spell-checked either).
    /// - `accessibility_hidden`: the Combobox publishes ONE node — its
    ///   `ComboBox` (name, value = the text, expanded, placeholder) — and the
    ///   field it is made of is suppressed, the `NumberField` shape; focus on
    ///   the field is reported on that node (the runtime's AX focus rule).
    fn build_trigger_field(&self) -> TextField<EditHistory<openapp_text::GapBuffer>> {
        use openapp_widget::Accessible as _;
        let mut field = text_field_bound(self.text.clone())
            .text_kind(self.text_kind)
            .accessibility_hidden()
            .edit_revision(self.edits.clone())
            .exclude_from_find()
            .spellcheck(false)
            .chromeless()
            // w5-172: the trigger's band is taller than the field's line (the
            // closed-field row around R15's line box), so the field CENTRES its
            // line in the band — a closed field's text sits on the band's
            // middle like every control label (conf_style_label_centring).
            .vertical_align(crate::VerticalAlign::Center)
            .placeholder(self.placeholder.clone())
            .disabled(self.is_disabled.clone());
        *field.style_slots_mut() = crate::typography::local_text_slots(&self.slots);
        if let Some(configure) = &self.configure_input {
            field = configure(field);
        }
        *self.input.borrow_mut() = Some(field.handle());
        field.build()
    }

    pub(crate) fn composite_input(&self) -> SharedInput {
        self.input.clone()
    }
    pub(crate) fn composite_commits(
        mut self,
        choice: impl Fn(&T) -> bool + 'static,
        query: impl Fn(&str) -> bool + 'static,
        configure: impl Fn(InputField) -> InputField + 'static,
    ) -> Self {
        self.choice_commit = Some(Rc::new(choice));
        self.query_commit = Some(Rc::new(query));
        self.configure_input = Some(Rc::new(configure));
        self
    }

    /// Install the per-option display-label closure. The closure runs
    /// every paint for every visible row + during matcher evaluation;
    /// should be cheap.
    pub fn option_label(mut self, f: impl Fn(&T) -> String + 'static) -> Self {
        self.option_label = Rc::new(f);
        self
    }

    /// Install a per-row DISPLAY projection, DISTINCT from
    /// [`option_label`](Self::option_label). The closure's string is what each
    /// dropdown row DRAWS and names itself with; [`option_label`](Self::option_label)
    /// stays the value a select WRITES BACK into the bound `text` `Signal` and the
    /// value the matcher matches a query against. So a row can read
    /// `"Calibri (Carlito)"` while a select still stores `"Calibri"` — the
    /// annotation never reaches the model.
    ///
    /// This is a PURE display function (`Fn(&T) -> String`), not a callback: it
    /// takes no [`EventCtx`](openapp_widget::EventCtx), returns only a string,
    /// and is re-read every render — so it is reactive-by-design (state and
    /// intent still travel through the bound Signals; this only projects the
    /// value to a label). Off by default (each row displays its `option_label`).
    /// The closure runs every paint for every visible row + when the row's
    /// accessible name is published; keep it cheap.
    pub fn option_display(mut self, f: impl Fn(&T) -> String + 'static) -> Self {
        self.option_display = Some(Rc::new(f));
        self
    }

    /// Install a per-row TYPEFACE resolver: each dropdown row's label is shaped
    /// in the font FAMILY the closure returns for that row's value (return
    /// `None` to keep the system-default face for that row). This is how the
    /// [`FontPicker`](crate::FontPicker) previews each family name in its own
    /// face. Off by default (every row in the default UI font).
    pub fn option_typeface(mut self, f: impl Fn(&T) -> Option<String> + 'static) -> Self {
        self.option_typeface = Some(Rc::new(f));
        self
    }

    /// Bind the options signal — the candidate pool the matcher filters.
    /// Replaces the pool bound at
    /// construction (the [`combobox`] free function starts with an
    /// empty pool precisely so callers chain this builder).
    ///
    /// Takes `impl Into<ReadSignal<..>>`, so a `derived(..)`-computed pool is
    /// accepted alongside a plain `Signal`; the box only READS the pool.
    /// Updating the pool clears the highlight: indices identify candidates
    /// only within one pool revision. Navigation can then select a new row.
    pub fn options(mut self, options: impl Into<ReadSignal<Vec<T>>>) -> Self {
        self.options = options.into();
        self.option_observer.track(|| {
            let _ = self.options.get();
        });
        self.option_observer
            .acknowledge(self.option_observer.revision());
        self.highlighted_index.set_if_changed(None);
        self
    }

    /// Install a custom per-row renderer. Each visible dropdown row
    /// paints the returned widget into its row rect (in place of the
    /// default label paragraph); the [`MatchScore`] is the live score
    /// the active matcher produced for that row (so a renderer can
    /// highlight `matched_indices`). Runs for visible rows during geometry
    /// preparation; painting reuses those prepared widgets.
    pub fn option_renderer(
        mut self,
        f: impl Fn(&T, &MatchScore) -> Box<dyn Widget> + 'static,
    ) -> Self {
        self.option_renderer = Some(Rc::new(f));
        self
    }

    /// Override the matcher.
    /// The closure receives `(&option, query)` and returns
    /// `Some(MatchScore)` for keep, `None` for filter-out. Higher
    /// `score` sorts earlier (ties break on original option order).
    /// Default: substring case-insensitive with a prefix bonus.
    pub fn matcher(mut self, f: impl Fn(&T, &str) -> Option<MatchScore> + 'static) -> Self {
        // Adapt the public two-arg §41 form into the internal three-arg
        // slot (the extra `label_fn` param exists only for the DEFAULT
        // matcher, which must see the current `option_label`).
        self.matcher = Rc::new(move |opt, query, _label_fn| f(opt, query));
        self
    }

    /// Toggle freeform-submit. Default `true`.
    /// When `false`, Enter without a known-option match is
    /// a no-op (popup stays open).
    pub fn allow_freeform(mut self, allow: bool) -> Self {
        self.allow_freeform = allow;
        self
    }

    /// Set the dropdown's result cap. Default `50`
    /// (the popup viewport shows at most ~10 rows and scrolls within
    /// the cap).
    pub fn max_results(mut self, n: usize) -> Self {
        self.max_results = n.max(1);
        self
    }

    /// Require at least `n` typed chars before the dropdown opens.
    /// Default 0 (opens on click/arrow); e.g. 1 to require
    /// typing first. Gates every open path (input click, ArrowDown/Up,
    /// typing); an already-open dropdown is not force-closed when the
    /// text later shrinks below the threshold (Esc/outside-click close
    /// it as usual).
    pub fn min_chars_to_open(mut self, n: usize) -> Self {
        self.min_chars_to_open = n;
        self
    }

    /// Set the disabled state (`impl Into<MaybeSignal<bool>>`, static or
    /// reactive), mirroring the Dropdown/RadioGroup siblings.
    /// A disabled combobox ignores all input
    /// events (no typing, no dropdown-open) and dims its chrome.
    pub fn disabled(mut self, disabled: impl Into<MaybeSignal<bool>>) -> Self {
        self.is_disabled = disabled.into();
        self
    }

    /// Set the placeholder text shown when `text` is empty.
    pub fn placeholder(mut self, text: impl Into<MaybeSignal<String>>) -> Self {
        self.placeholder = text.into();
        self
    }

    /// **ONE-SHOT event: an option was selected** — Enter on text that
    /// matches a known option, Enter on a highlighted row, or a row click;
    /// fired with the option BY VALUE. An
    /// [`Event<T>`] the consumer hears with [`listen`](Event::listen)
    /// (delivered in the flush's effect phase, for as long as the scope that
    /// listened lives). The option's LABEL is
    /// also written into the bound `text` Signal — that write is state; this
    /// event carries the `T` the state does not.
    pub fn selected(&self) -> Event<T> {
        self.selected.get()
    }

    /// **ONE-SHOT event: free text was submitted** — Enter when
    /// `allow_freeform == true` AND the text matches no known option, fired
    /// with the submitted text. An [`Event<String>`].
    pub fn submitted(&self) -> Event<String> {
        self.submitted.get()
    }

    /// `#[doc(hidden)]` — read the is-open flag.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn is_open_for_test(&self) -> bool {
        self.is_open.peek()
    }

    /// `#[doc(hidden)]` — read the filtered-indices snapshot. Mirrors
    /// `CommandPalette::filtered_for_test`.
    ///
    /// Synthesizes a fresh
    /// `ComboboxBody` to run the filter algorithm against the
    /// current signal state. Since the body is built lazily per
    /// open (the combobox does not hold one permanently), the
    /// test-shape `filtered_for_test()` constructs a one-shot body
    /// and discards it. The returned `Vec<usize>` is identical to
    /// the pre-fix1 read of `self.popup.content.filter_state`
    /// because the recompute is pure-functional against the
    /// signal-snapshot inputs.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn filtered_for_test(&self) -> Vec<usize> {
        let body = self.build_fresh_body();
        body.recompute_filtered();
        body.filter_state.borrow().indices.clone()
    }

    /// **Test-support writer** (owned state goes out read-only).
    /// Production moves the highlight through arrow keys and hover.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn set_highlighted_index_for_test(&self, index: Option<usize>) {
        self.highlighted_index.set(index);
    }

    /// **Test-support detached writer** for the highlighted row: for a
    /// fixture that seeds it after the widget has moved into the tree (the
    /// read side is the read-only getter above).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn highlighted_index_writer_for_test(&self) -> impl Fn(Option<usize>) + 'static + use<T> {
        let cell = self.highlighted_index.clone();
        move |value| cell.set(value)
    }

    /// The combobox's cursor — the highlighted row of the open list, which the
    /// arrows and the pointer both move (read-only). It is not the committed
    /// value: that is the bound text signal.
    /// Test observer: the cursor is internal popup state, not app API.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn cursor_signal(&self) -> openapp_signals::ReadSignal<Option<usize>> {
        self.highlighted_index.read_only()
    }

    /// `#[doc(hidden)]` — fire the Enter dispatch path WITHOUT
    /// constructing a full `EventCtx`. Used by the Enter
    /// test matrix to exercise the four (allow_freeform × text_match)
    /// cells.
    ///
    /// **cfg-gated test backdoor.** The
    /// production path is the `Widget::handle` KeyDown arm at
    /// `Combobox::handle` (Key::Enter → `body.dispatch_enter()`).
    /// The Enter cell-matrix test sub-shape asserts on
    /// `dispatch_enter` in isolation (no full event-loop), so the
    /// backdoor stays — gated with
    /// `#[cfg(any(test, feature = "__test-support"))]`.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn __dispatch_enter_for_test(&self) {
        let body = self.build_fresh_body();
        body.dispatch_enter();
    }

    /// Test-only: a freshly-built popup body (the same `ComboboxBody` the live
    /// popup mounts), so a witness can observe a row's render — e.g. the
    /// per-row typeface via [`ComboboxBody::row_label_cache_key_for_test`].
    #[cfg(any(test, feature = "__test-support"))]
    pub fn fresh_body_for_test(&self) -> ComboboxBody<T> {
        self.build_fresh_body()
    }

    /// Open the real list host's signal for an explicit mounted fixture.
    /// PopupWhen constructs and mounts its body in the receiving runtime.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn __open_dropdown_for_test(&self) {
        self.is_open.set(true);
    }

    /// Private body factory for gated filter/Enter policy fixtures.
    /// Production list rendering uses build_list_host and the same BodyFactory.
    #[cfg(any(test, feature = "__test-support"))]
    fn build_fresh_body(&self) -> ComboboxBody<T> {
        self.body_factory().build()
    }

    /// Everything a fresh list body is built from — shared handles and `Rc`
    /// clones, so the list host can build one per open without `&self`.
    fn body_factory(&self) -> BodyFactory<T> {
        BodyFactory {
            text_kind: self.text_kind,
            text_slots: crate::typography::local_text_slots(&self.slots),
            panel_style: self.panel_style.style.clone(),
            row_label_style: self.row_label_style.clone(),
            text: self.text.clone(),
            options: self.options.clone(),
            option_observer: self.option_observer.clone(),
            is_open: self.is_open.clone(),
            highlighted_index: self.highlighted_index.clone(),
            row_enabled: self.row_enabled.clone(),
            option_label: self.option_label.clone(),
            option_display: self.option_display.clone(),
            option_typeface: self.option_typeface.clone(),
            option_renderer: self.option_renderer.clone(),
            matcher: self.matcher.clone(),
            max_results: self.max_results,
            allow_freeform: self.allow_freeform,
            selected: Rc::clone(&self.selected),
            submitted: Rc::clone(&self.submitted),
            choice_commit: self.choice_commit.clone(),
            query_commit: self.query_commit.clone(),
            input: self.input.clone(),
        }
    }

    /// The open gate — whether the list may open for the CURRENT bound text:
    /// `min_chars_to_open`, and (the datalist contract) at
    /// least one row to show — no empty list, ever. Non-subscribing (`peek`):
    /// consulted by the open paths only.
    fn dropdown_may_open(&self) -> bool {
        if let Some(before_open) = &self.before_open {
            before_open();
        }
        self.text.peek().chars().count() >= self.min_chars_to_open && self.body_factory().has_rows()
    }

    /// `#[doc(hidden)]` — text-signal accessor for tests.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn text_signal(&self) -> ReadSignal<String> {
        self.text.read_only()
    }

    /// `#[doc(hidden)]` — options-signal accessor for tests.
    #[doc(hidden)]
    // AP#11-DEFERRED: test-support introspection accessor — the production caller binds the options signal through the `.options(..)` builder at construct time + retains its own handle (see examples/todo/src/lib.rs::build_todo_body where combobox_options is exposed on TodoState directly). Reserved for future test surfaces that hold a Combobox<T> reference and need to inspect its bound options.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn options_signal(&self) -> ReadSignal<Vec<T>> {
        self.options.clone()
    }
}

/// The candidate filter — the ONE computation of which options the list shows
/// for `text`, and in what order: every option for an empty query, else the
/// options the matcher accepts, score DESC then original index ASC (`f32`
/// scores sorted with `total_cmp`: fully deterministic). Shared by the list
/// body and by the open gate (no empty list, ever).
fn filter_options<T>(
    options: &[T],
    text: &str,
    matcher: &MatcherFn<T>,
    label_fn: &dyn Fn(&T) -> String,
) -> (Vec<usize>, Vec<MatchScore>) {
    if text.is_empty() {
        return (
            (0..options.len()).collect(),
            vec![MatchScore::default(); options.len()],
        );
    }
    let mut scored: Vec<(MatchScore, usize)> = Vec::with_capacity(options.len());
    for (i, opt) in options.iter().enumerate() {
        if let Some(s) = (matcher)(opt, text, label_fn) {
            scored.push((s, i));
        }
    }
    scored.sort_by(|(s1, i1), (s2, i2)| s2.score.total_cmp(&s1.score).then(i1.cmp(i2)));
    scored.into_iter().map(|(s, idx)| (idx, s)).unzip()
}

// The one option-revision consumer, shared by the live body and its closed
// host. A closed list has no row query to serve this observer, but the existing
// list effect still owns current pool/cursor reconciliation. Never acknowledge
// another observer or an invalidation arriving during this exact tracked read.
fn reconcile_option_pool<T: Clone + Send + 'static>(
    observer: &openapp_signals::ReadObserver,
    options: &ReadSignal<Vec<T>>,
    highlighted: &Signal<Option<usize>>,
) -> bool {
    if !observer.is_dirty() {
        return false;
    }
    let revision = observer.revision();
    observer.track(|| {
        let _ = options.get();
    });
    observer.acknowledge(revision);
    highlighted.set_if_changed(None);
    true
}

/// The inputs of one fresh [`ComboboxBody`] (see
/// [`Combobox::body_factory`]).
struct BodyFactory<T: Clone + Send + 'static> {
    text_kind: openapp_paint::TextKind,
    text_slots: StyleSlots<StyleProps>,
    panel_style: openapp_widget::SurfaceStyle,
    /// The built-in row label part (resting ink + type size).
    row_label_style: openapp_widget::LabelStyle,
    text: SignalBinding<String>,
    options: ReadSignal<Vec<T>>,
    option_observer: Rc<openapp_signals::ReadObserver>,
    is_open: Signal<bool>,
    highlighted_index: Signal<Option<usize>>,
    row_enabled: Option<std::rc::Rc<dyn Fn(&T) -> bool>>,
    option_label: Rc<dyn Fn(&T) -> String>,
    option_display: Option<Rc<dyn Fn(&T) -> String>>,
    option_typeface: Option<Rc<dyn Fn(&T) -> Option<String>>>,
    option_renderer: Option<OptionRendererFn<T>>,
    matcher: MatcherFn<T>,
    max_results: usize,
    allow_freeform: bool,
    selected: Rc<crate::lazy_event::LazyEvent<T>>,
    submitted: Rc<crate::lazy_event::LazyEvent<String>>,
    choice_commit: Option<ChoiceCommit<T>>,
    query_commit: Option<QueryCommit>,
    input: SharedInput,
}

impl<T: Clone + Send + 'static> BodyFactory<T> {
    /// Whether the list would show at least one row for the
    /// current text (non-subscribing): the open gate's "no empty list".
    fn has_rows(&self) -> bool {
        let options = self.options.peek();
        let (indices, _) = filter_options(
            &options,
            &self.text.peek(),
            &self.matcher,
            self.option_label.as_ref(),
        );
        indices.len().min(self.max_results) > 0
    }

    fn build(&self) -> ComboboxBody<T> {
        let initial_indices: Vec<usize> = (0..self.options.peek().len()).collect();
        let scroll = openapp_widget::ScrollController::new();
        let custom = self.option_renderer.as_ref().map(|_| {
            CustomRows::new(
                self.options.clone(),
                self.text.read_only(),
                &scroll,
                self.text_kind,
            )
        });
        ComboboxBody {
            text_kind: self.text_kind,
            text_slots: self.text_slots.clone(),
            length_context: Default::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            panel_style: Rc::new(openapp_widget::SurfaceChrome::new(self.panel_style.clone())),
            row_label_style: self.row_label_style.clone(),
            text: self.text.clone(),
            options: self.options.clone(),
            option_observer: self.option_observer.clone(),
            is_open: self.is_open.clone(),
            highlighted_index: self.highlighted_index.clone(),
            cursor: crate::row_cursor::RowCursor::from_signal(
                self.highlighted_index.clone(),
                false,
            )
            .without_initial_previous(),
            row_enabled: self.row_enabled.clone(),
            option_label: self.option_label.clone(),
            option_display: self.option_display.clone(),
            option_typeface: self.option_typeface.clone(),
            option_renderer: self.option_renderer.clone(),
            matcher: RefCell::new(self.matcher.clone()),
            max_results: self.max_results,
            filter_state: RefCell::new(FilterState {
                scores: vec![MatchScore::default(); initial_indices.len()],
                indices: initial_indices,
            }),
            row_bounds: RefCell::new(Vec::new()),
            custom,
            geometry_bounds: openapp_widget::GeometryBounds::default(),
            allow_freeform: self.allow_freeform,
            selected: Rc::clone(&self.selected),
            submitted: Rc::clone(&self.submitted),
            choice_commit: self.choice_commit.clone(),
            query_commit: self.query_commit.clone(),
            input: self.input.clone(),
            scroll,
            viewport: Rc::new(openapp_widget::PreparedGeometry::default()),
            #[cfg(any(test, feature = "__test-support"))]
            viewport_evaluations: Rc::new(Cell::new(0)),
            pointer: openapp_widget::ItemPointerState::new(),
        }
    }
}

/// Free-function constructor — the lowercase shorthand every catalog
/// sibling ships.
///
/// Starts with an EMPTY options pool; chain [`Combobox::options`] to bind
/// the candidate signal (the construction idiom):
///
/// ```ignore
/// combobox::<Repo>(query.clone())
///     .options(repos.clone())
///     .option_label(|r| format!("{}/{}", r.owner, r.name))
/// ```
pub fn combobox<T: Clone + Send + 'static>(text: impl Into<SignalBinding<String>>) -> Combobox<T> {
    let text: SignalBinding<String> = text.into();
    Combobox::new(text)
}

// The body-construction parts (`option_label`, `matcher`, `on_select`,
// `on_submit`, `max_results`, `placeholder`, `allow_freeform`) live directly
// on `Combobox<T>`, so each builder method writes through `&mut self`. The
// body is constructed lazily on each dropdown-open via its receiving
// PopupWhen list host and shared BodyFactory.

impl<T: Clone + Send + 'static> Renderable for Combobox<T> {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // P4.22 §3.9 AP#15 BINDING — pseudo-state-bit read at the top
        // of the paint body. Per INVESTIGATION.md #D-PSEUDO-1 / line
        // 452: "Combobox (no input-field focus ring)" — this fix adds
        // the canonical four-state read.
        //
        // OWNER RULING #3 (A3-03) — ONE pseudo-state view for the whole paint
        // body. DISABLED is the runtime's (card w3-05: the own
        // `.disabled(..)` input OR a disabled ancestor, produced before paint).
        //
        // Family 3 — focus inside counts as focus: while the trigger's own
        // field holds focus the trigger keeps its ring (FOCUS_WITHIN flows from
        // the field — and from the open list — to the node that declared it).
        // Read through the node's source so the flip repaints the ring.
        let psr = crate::pseudo_state_paint::read_pseudo_state_source(ctx, &self.node_states)
            .with_focus_within();
        // Input field box + hit-test cache — style-independent.
        let input_rect = input_rect_for_bounds(bounds, self.trigger_row.get());

        // Family 3 — THE trigger chrome, ONE path: the slots over the one
        // trigger pack through the one resolver (the retired bespoke /
        // styled fork painted two different triggers). The text family's
        // ring shows on any focus, focus inside (the trigger's own field, the
        // open list) included. The text, placeholder, caret and IME preedit
        // are the trigger's field's own paint (card `w3-33`).
        self.paint_trigger(ctx, input_rect, psr);
    }
}

impl<T: Clone + Send + 'static> Combobox<T> {
    /// Paint the trigger's box through the one field chrome. Everything
    /// inside it — the text or placeholder, the caret, the selection, the IME
    /// preedit underline — is the trigger's own `TextField`, painted after
    /// this as its child.
    fn paint_trigger(
        &self,
        ctx: &mut PaintCtx<'_>,
        input_rect: Rect<openapp_geo::space::Committed>,
        psr: crate::pseudo_state_paint::PseudoStateRead,
    ) {
        let (computed, fallback) = crate::field_chrome::resolve(
            ctx,
            &self.slots,
            FIELD_PACK,
            crate::pseudo_state_paint::trigger_states(
                psr,
                crate::pseudo_state_paint::FocusRingOn::AnyFocus,
            ),
        );
        crate::field_chrome::paint(
            ctx,
            &self.effects,
            input_rect,
            &self.slots,
            &computed,
            &fallback,
        );
        // The dropdown is NOT painted here: it is mounted on the runtime popup
        // stack by its receiving PopupWhen list host; the overlay pass paints it.
    }
}

/// Family 3 — the trigger is this widget's primary surface, styled through
/// its one [`StyleSlots`] carrier over the TEXT FAMILY's pack
/// [`openapp_style::defaults::text_field_slots`] (the trigger IS
/// an editable field; see `Combobox::paint_trigger`). A declaration layers
/// over the stock box per field: a flat toolbar combobox drops the stock
/// border with `.border(Border::NONE)`.
impl<T: Clone + Send + 'static> Styleable for Combobox<T> {
    fn style_slots(&self) -> &StyleSlots<StyleProps> {
        &self.slots
    }

    fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> {
        &mut self.slots
    }

    fn supports(&self, target: StyleTarget) -> bool {
        // Its box fill, border band, corner radius, shadow and focus ring, in
        // the pseudo-states it resolves. NOT padding: the text inset is the
        // field's own stock padding, never a declared one.
        //
        // `Hover` / `Active` are REJECTED (card `w3-33`): the trigger IS an
        // editable text field, and the text family never responds visually to
        // pointer hover or mouse-active (`NumberField` gives the same answer).
        // The pointer sits on the trigger's field, a child, so this node never
        // carries the leaf HOVER / ACTIVE bits. It DOES carry HOVER_WITHIN over
        // its field (card w5-56), and still paints no wash, three ways: the
        // text family's stock pack has no pointer rung, this rejection refuses
        // a declared one, and the box does not read HOVER_WITHIN
        // (`with_hover_within`). It is the text family's rule, not a missing
        // feature: do not "fix" it by opting the box into HOVER_WITHIN with a
        // pointer-rung pack (the negative control of conf_2
        // `hover_within_over_the_field_paints_no_wash`).
        //
        // `Selected` is REJECTED (card `w3-13`). The trigger's resolve passes
        // `selected: false` unconditionally — a combobox has no persistent ON
        // state of its own, and the `selected` bit its ACCESSIBILITY node
        // publishes is the highlighted OPTION inside the open list, a different
        // node entirely. Accepting the target stored a declaration nothing
        // would ever paint; saying no at the builder is the same answer
        // `MenuButton` gives `:active`, for the same reason.
        !matches!(
            target,
            StyleTarget::Padding | StyleTarget::Selected | StyleTarget::Hover | StyleTarget::Active
        )
    }
}

impl<T: Clone + Send + 'static> openapp_widget::Sizable for Combobox<T> {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

/// The shared accessibility builder (`accessibility_hidden`)
/// writes this widget's declaration; the arena reads it once at insert.
impl<T: Clone + Send + 'static> openapp_widget::Accessible for Combobox<T> {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

/// The field's stock box pack — ONE value for its paint and its geometry
/// preparation (the armed ring both compute must not drift).
const FIELD_PACK: crate::field_chrome::Pack = openapp_style::defaults::text_field_slots;

impl<T: Clone + Send + 'static> Combobox<T> {
    fn input_press(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if self.is_disabled.get() {
            return EventResult::Ignored;
        }
        // Input field — MouseDown opens the dropdown.
        if let UiEvent::MouseDown {
            pos,
            button: MouseButton::Left,
            ..
        } = event
        {
            let row = self.trigger_row.get();
            if let Some(input_rect) = self
                .geometry_bounds
                .peek()
                .map(|b| input_rect_for_bounds(b, row))
            {
                if input_rect.contains(*pos) {
                    // The real list host observes is_open; its receiving
                    // runtime owns mount, readiness, session and dismissal.
                    // §41 `min_chars_to_open` — the click is consumed
                    // either way, but the dropdown opens only once the
                    // bound text passes the threshold.
                    if self.dropdown_may_open() && !self.is_open.peek() {
                        // GAPS G95 — join / take over the menu-bar tracking
                        // session before opening (a no-op unless this
                        // combobox is enrolled in a `menu_bar_group`).
                        self.open_popup(ctx);
                    }
                    // Card `w3-33` — the SAME press goes on to the trigger's
                    // field (this arm runs in the capture phase, on the way
                    // down to it), which takes focus and places its caret
                    // under the pointer. A trigger without a field (no text
                    // model registry) is itself the target and claims it.
                    return if self.field_id.get().is_some() {
                        EventResult::Ignored
                    } else {
                        EventResult::Handled
                    };
                }
            }
        }
        EventResult::Ignored
    }

    fn open_popup(&self, ctx: &mut EventCtx<'_>) {
        if self.dropdown_may_open() && !self.is_open.peek() {
            ctx.begin_menu_bar_session();
            self.is_open.set(true);
        }
    }
}

impl<T: Clone + Send + 'static> Widget for Combobox<T> {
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
        if !expanded && !self.dropdown_may_open() {
            return openapp_widget::AxActionTable::default();
        }
        let table =
            openapp_widget::AxActionTable::default().expansion(
                expanded,
                |action, ctx| match action {
                    openapp_a11y::AxExpandAction::Expand => self.open_popup(ctx),
                    openapp_a11y::AxExpandAction::Collapse => self.is_open.set(false),
                },
            );
        if !expanded && self.dropdown_may_open() {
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
    // Card `w3-03`: this node's state-rung opacity — its declaration over the
    // SAME pack and states its paint resolves — for the runtime's state layer.
    fn state_opacity(
        &self,
        theme: &openapp_style::Theme,
        state: openapp_widget::PseudoStateRead,
    ) -> Option<f32> {
        // Family 3: the same focus-or-focus-inside view the paint resolves.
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
        crate::field_chrome::prepare_ring(&self.effects, &self.slots, FIELD_PACK, ctx.app_theme);
    }

    /// The trigger's shadow and focus ring reach outside it (the one field
    /// chrome's damage reach).
    fn paint_overflow(&self) -> openapp_geo::Insets {
        crate::field_chrome::overflow(&self.effects, &self.slots)
    }

    /// The list anchors past the ring the field is ARMED with under
    /// this frame's theme (prepared above), not past the damage union.
    fn anchor_reach(&self) -> openapp_geo::Insets {
        crate::field_chrome::anchor_reach(&self.effects, &self.slots)
    }

    /// The ink outside the bounds RIGHT NOW (the painted ring / shadow), the
    /// skip side of `paint_overflow`'s armed reach.
    fn ink_overflow(&self) -> openapp_geo::Insets {
        crate::field_chrome::ink_overflow(&self.effects)
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.slots.base.as_ref()
    }

    fn capture(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        // The opener observes the press before the mounted field positions
        // its caret. It never claims a descendant's event.
        let _ = self.input_press(ctx, event);
        EventResult::Ignored
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        // §41 `.disabled(..)` — a disabled combobox ignores ALL input
        // (no typing, no dropdown-open, no Enter dispatch). Subscribing
        // read mirroring the Dropdown sibling (dropdown.rs `is_disabled`
        // gate) so a reactive disabled toggle re-evaluates.
        if self.is_disabled.get()
            || self
                .input
                .borrow()
                .as_ref()
                .is_some_and(|h| h.composition_range().is_some())
        {
            return EventResult::Ignored;
        }
        // **GAPS G95 — menu-bar hover-slide.** When this combobox is enrolled in
        // a `menu_bar_group` and the runtime resolved THIS `MouseMove` to it
        // while another session member's popup is open, open the dropdown (its
        // `begin_menu_bar_session` takeover dismisses the prior chain, so the
        // open popup SLIDES here). Respects `min_chars_to_open`, and the open is
        // a SIDE EFFECT — never claimed, so the move keeps flowing to the
        // runtime's hover / cursor plumbing (the `MenuButton` G64 idiom).
        if let UiEvent::MouseMove { .. } = event {
            if ctx.menu_bar_slide_armed() && !self.is_open.peek() && self.dropdown_may_open() {
                self.open_popup(ctx);
            }
            return EventResult::Ignored;
        }
        // A field-less trigger is itself the target. Mounted field presses
        // are opened by explicit capture, then handled by the field.
        if self.field_id.get().is_none() {
            let result = self.input_press(ctx, event);
            if result == EventResult::Handled {
                return result;
            }
        }
        // **Family 3 — the trigger opens from the keyboard.** Enter / ArrowDown
        // with the list closed open it exactly as a click does (the same
        // `dropdown_may_open` gate). They arrive here in the BUBBLE phase from
        // the trigger's focused field, which declines them (a single-line
        // field has no line to move to, and plain Enter is not its submit
        // key); focus stays in the field. Space is NOT an opener (card
        // `w3-33`): the trigger is an editable field, and Space types a space.
        if let UiEvent::KeyDown {
            key,
            modifiers,
            repeat: false,
            ..
        } = event
        {
            let opens = matches!(key, Key::Enter | Key::ArrowDown)
                && !(openapp_platform::Shortcut::accelerator_class(
                    *modifiers,
                    crate::editor::caret_edit::nav_platform(),
                ));
            if opens && !self.is_open.peek() {
                if self.dropdown_may_open() {
                    self.open_popup(ctx);
                } else if matches!(key, Key::Enter) {
                    // Card `w3-33` — no empty list, ever: a query with no row
                    // to show keeps the list closed, and Enter on it is
                    // resolved by the list's ONE Enter semantics — an exact
                    // label match selects, else a freeform query submits
                    // (`allow_freeform`) — with no row highlighted (a closed
                    // list has none).
                    self.highlighted_index.set_if_changed(None);
                    let _ = self.body_factory().build().dispatch_enter();
                }
                return EventResult::Handled;
            }
        }
        // **Card `w3-33` — the trigger's own field owns text input.**
        //   * typed / composed / backspaced text targets the FOCUSED field (the
        //     focused-widget three-phase walk + the runtime IME pre-dispatch arm),
        //     which two-way-binds `self.text` — the query SSOT;
        //   * list navigation (ArrowUp / ArrowDown / Enter) is delivered to the
        //     mounted `ComboboxBody` FIRST by the runtime pal-4 non-spatial key
        //     router (`ComboboxBody::handle`'s nav arms), and Escape is consumed by
        //     the popup-stack Esc dismiss arm.
        // The bespoke outer KeyDown `Character` / `Backspace` / arrow / Enter arms
        // (which mutated a bare `Signal<String>` only under a DIRECT `handle()`
        // call and were UNREACHABLE in production — the trigger is not focusable)
        // are RETIRED; the trigger's `handle` owns only the click- and key-to-open
        // paths above. The direct-`handle` nav witnesses moved onto `ComboboxBody`.
        EventResult::Ignored
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    /// The band's floor (`crate::flex_helper::FIELD_BAND_FLOOR`) is
    /// the node's minimum: a declared `.width(..)` below it gets the floor (a
    /// `.min_width(..)` wins). The height twin: its input row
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
        "Combobox"
    }

    /// The trigger's field is the tab stop (the
    /// `NumberField` substrate: one stop per visual control); a trigger
    /// without a field (no text-model registry) is itself the stop. A disabled
    /// combobox leaves the ring through the runtime's DISABLED bit.
    fn is_focusable(&self) -> bool {
        self.field_id.get().is_none()
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        openapp_widget::__private::register_widget_probes::<Self>();
        mount.publish_id(&self.self_id);
        // Family 3: paint reads this node's PRODUCED bits through their
        // source, so a FOCUS_WITHIN flip repaints the ring.
        if let Some(source) = mount.arena().pseudo_state_source(mount.widget_id()) {
            mount.bind(&self.node_states, source);
        }
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }
    /// The list host, then the trigger's field (drawn and hit
    /// OVER the host, which shares its band and paints nothing).
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.list_id.get());
        out.extend(self.field_id.get());
    }

    /// Insert the trigger's field at construction time (the
    /// `NumberField` substrate): `insert_dyn`'s pre-insert hook registers
    /// its text model, the only path that gives it a live caret and IME. It is
    /// built here, after the whole builder chain, so it captures the final
    /// placeholder and disabled input. Idempotent. A harness arena without a
    /// text-model registry cannot host the model, so the trigger stays a
    /// focusable leaf there.
    ///
    /// The list host (`Self::build_list_host`) is inserted in every arena:
    /// it is the one door the list opens through. With the field comes the
    /// typing effect: a user edit of the field (never a write through `text`)
    /// opens the closed list once the text holds `min_chars_to_open`
    /// characters.
    fn register_children(&mut self, arena: &mut WidgetArena) {
        if self.list_id.get().is_none() {
            let (id, _handle) = arena.insert_dyn(Box::new(self.build_list_host()));
            self.list_id.set(Some(id));
            // No empty list, ever: an open list whose filter comes up empty
            // (the text or the options changed) closes.
            let (probe, is_open, text, options) = (
                self.body_factory(),
                self.is_open.clone(),
                self.text.clone(),
                self.options.clone(),
            );
            self.list_effects
                .borrow_mut()
                .push(openapp_signals::guarded_root_effect(move || {
                    let _ = (text.get(), options.get());
                    let open = is_open.get();
                    if open && !probe.has_rows() {
                        is_open.set(false);
                    }
                    // Only the closed host serves here. Open-body event guards
                    // still see pool invalidation before stale row activation.
                    if !is_open.peek() {
                        reconcile_option_pool(
                            &probe.option_observer,
                            &options,
                            &probe.highlighted_index,
                        );
                    }
                }));
        }
        if self.field_id.get().is_some() || arena.text_registry_is_noop() {
            return;
        }
        let (id, _handle) = arena.insert_dyn(Box::new(self.build_trigger_field()));
        self.field_id.set(Some(id));
        // Typing opens the closed list once the text holds
        // `min_chars_to_open` characters AND the list has a row to show.
        let (probe, edits, is_open, text, min, before_open) = (
            self.body_factory(),
            self.edits.clone(),
            self.is_open.clone(),
            self.text.clone(),
            self.min_chars_to_open,
            self.before_open.clone(),
        );
        let seen = Cell::new(edits.peek());
        self.list_effects
            .borrow_mut()
            .push(openapp_signals::guarded_root_effect(move || {
                let revision = edits.get();
                if seen.replace(revision) != revision
                    && !is_open.peek()
                    && text.peek().chars().count() >= min
                {
                    if let Some(before_open) = &before_open {
                        before_open();
                    }
                    if probe.has_rows() {
                        is_open.set(true);
                    }
                }
            }));
    }

    /// Prune a child's id when the arena drops its slot.
    fn forget_child(&mut self, id: WidgetId) {
        if self.field_id.get() == Some(id) {
            self.field_id.set(None);
        }
        if self.list_id.get() == Some(id) {
            self.list_id.set(None);
        }
    }

    /// With its field the trigger is a structural container
    /// whose OWN box is its measured band ([`openapp_widget::OwnSize::Measured`]:
    /// laid out exactly as the leaf it was, by [`Self::measure_context`]); the
    /// field is placed inside it by [`Self::structural_placement`]. Without a
    /// field it is that leaf.
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        (self.field_id.get().is_some() || self.list_id.get().is_some()).then(|| {
            openapp_widget::TaffyStyleContribution::structural(
                openapp_widget::OwnSize::Measured,
                Vec::new(),
            )
        })
    }

    /// No child floor: the trigger's box is its own measured
    /// band ([`openapp_widget::OwnSize::Measured`]), which is its floor, and
    /// the field it places inside never sizes it.
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        None
    }

    /// The field fills the trigger's text band (the input rect,
    /// the stamped input row tall at the top of the box) INSIDE the trigger's border
    /// band: the field is chromeless (the trigger paints the one frame), so
    /// it reserves no border of its own, and placing it inside the frame's
    /// band is what lands its text exactly where a framed `TextField`'s sits
    /// (the `NumberField` placement). Its own stock padding insets the
    /// text within.
    ///
    /// The list host covers the whole band (under the field): the list is
    /// anchored below the host's rect, i.e. below the trigger's band.
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        // Padding is not a Combobox target (`supports`), so only the
        // resolved border band insets the field; the spacing ramp is unread.
        let frame =
            crate::field_chrome::box_insets(&self.slots, &openapp_style::SpacingScale::baseline());
        let band = input_rect_for_bounds(
            openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                0.0,
                0.0,
                own_solved_size.width,
                own_solved_size.height,
            ),
            self.trigger_row.get(),
        );
        let children: Vec<_> = self
            .list_id
            .get()
            .map(|id| openapp_widget::StructuralChildPlacement::new(id, band))
            .into_iter()
            .chain(self.field_id.get().map(|id| {
                openapp_widget::StructuralChildPlacement::new(id, frame.content_rect(band))
            }))
            .collect();
        (!children.is_empty()).then_some(openapp_widget::StructuralPlacement::new(children))
    }

    /// **Mechanism B.** The (closed) Combobox trigger box's
    /// width tracks the available width clamped to `[120, 180]`: 120
    /// is its minimum, 180 its width when the parent gives none; a stretching
    /// or tight parent at or above 120 wins (the band is no cap). The height:
    /// the input row (`field_chrome::trigger_row`)
    /// is its minimum and its height when the parent gives
    /// none. So it is width-DEPENDENT and sources its
    /// first-class connected-tree size from a `width→Size` closure (the
    /// connected-tree size contract) reproducing `Size{ c.max.width.clamp(120,180),
    /// row }` — `None` (max-content) clamps to the 180 ceiling.
    /// (The popup BODY is excluded and is not wired here.)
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
                    width: width.map_or(180.0, |w| w.clamp(120.0, 180.0)),
                    height: row,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: size.height,
            })
        }))
    }

    /// **AccessKit accessibility-node override.** Returns `Some(_)` only when
    /// a role or name was declared (`Accessible`). Path A: maps to
    /// `AxRole::ComboBox`. `state.expanded = Some(self.is_open.peek())`
    /// — AT clients announce expand/collapse state per the AccessKit
    /// `set_expanded(bool)` mapping. The popup-body's listbox publishes
    /// as a descendant via the popup-stack walk (see
    /// `crates/openapp-widget/src/popup.rs` + ComboboxBody's own
    /// `accessibility()` impl).
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        // a11y-default-names Card F — pickers PUBLISH BY DEFAULT (web
        // parity: a <select>/combobox is always in the a11y tree). Name
        // ladder: explicit > labelled_by relation (consumer-resolved) >
        // unnamed (a11y_audit flags).
        //
        // a11y-airtight NS-tier — the placeholder is NO LONGER a name rung; it
        // is a HINT, published on the dedicated accesskit Placeholder channel
        // via `state.placeholder` (folding it into `name` made VoiceOver
        // announce the picker's label as its placeholder).
        let role = openapp_a11y::AxRole::ComboBox;
        let name = None;
        let state = openapp_widget::AxState::default()
            .with_expanded(Some(self.is_open.peek()))
            // §41 `.disabled(..)` — announce the widget-level disabled
            // state (the Dropdown sibling idiom) so AT clients report
            // a `.disabled(true)` combobox as dimmed/disabled.
            .with_disabled(self.is_disabled.get())
            .with_placeholder(Some(self.placeholder.peek()).filter(|p| !p.is_empty()));
        Some(
            openapp_widget::AccessibilityNode::new(role)
                .with_name(name)
                .with_value(Some(self.text.peek()))
                .with_state(state),
        )
    }
}

impl<T: Clone + Send + 'static> openapp_widget::__private::WidgetProbes for Combobox<T> {
    /// **a popup-trigger capability.** A `Combobox` opens its list
    /// popup on a primary press, so it is a menu-bar session PARTICIPANT when
    /// enrolled in a [`menu_bar_group`](crate::menu_bar_group) scope. A
    /// lone/ungrouped combobox is NOT a member — unchanged.
    fn opens_popup_on_press(&self) -> bool {
        true
    }
}

/// The input band atop `bounds`: `row` tall (the stamped input row).
fn input_rect_for_bounds<S>(bounds: Rect<S>, row: f32) -> Rect<S> {
    bounds.split_edge(openapp_geo::RectEdge::Top, row, 0.0).0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_matcher_keeps_substring_matches() {
        let label_fn: Box<dyn Fn(&String) -> String> = Box::new(|s: &String| s.clone());
        let opt = String::from("Priority High");
        let s = default_substring_matcher(&opt, "pri", label_fn.as_ref());
        assert!(s.is_some());
    }

    #[test]
    fn default_matcher_rejects_non_matches() {
        let label_fn: Box<dyn Fn(&String) -> String> = Box::new(|s: &String| s.clone());
        let opt = String::from("Priority High");
        let s = default_substring_matcher(&opt, "xyz", label_fn.as_ref());
        assert!(s.is_none());
    }

    #[test]
    fn default_matcher_prefix_outscores_midmatch() {
        let label_fn: Box<dyn Fn(&String) -> String> = Box::new(|s: &String| s.clone());
        let pri_high = String::from("Priority High");
        let alphabet = String::from("Alphapri test");
        let s_prefix = default_substring_matcher(&pri_high, "pri", label_fn.as_ref()).unwrap();
        let s_mid = default_substring_matcher(&alphabet, "pri", label_fn.as_ref()).unwrap();
        assert!(s_prefix.score > s_mid.score);
    }

    #[test]
    fn default_matcher_reports_matched_char_span() {
        let label_fn: Box<dyn Fn(&String) -> String> = Box::new(|s: &String| s.clone());
        let opt = String::from("Priority High");
        // "hig" matches at char 9 ("Priority Hig…") case-insensitively.
        let s = default_substring_matcher(&opt, "hig", label_fn.as_ref()).unwrap();
        assert_eq!(s.matched_indices, vec![9, 10, 11]);
    }
}

#[cfg(test)]
mod content_region_characterization {
    use super::*;
    #[test]
    fn region_baseline_input_keeps_origin_and_caps_height() {
        let row = openapp_style::stock_literals::CLOSED_FIELD_ROW;
        assert_eq!(
            input_rect_for_bounds(
                Rect::<openapp_geo::space::Local>::new(7.0, 9.0, 100.0, 70.0),
                row
            ),
            Rect::new(7.0, 9.0, 100.0, row)
        );
        assert_eq!(
            input_rect_for_bounds(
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
                let mut body = ComboboxBody::new_for_test(vec!["one".into(), "two".into()], 10);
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

#[cfg(test)]
mod g279_closed_pool_checks {
    use super::*;
    #[test]
    fn closed_pool_replacement_and_closed_popup_return_to_native_idle() {
        openapp_widgets_testkit::on_main(|| {
            let options = Signal::new(vec![String::from("one"), String::from("two")]);
            let query = Signal::new(String::new());
            let combo = Combobox::new(query).options(options.clone());
            let cursor = combo.highlighted_index.clone();
            let open = combo.is_open.clone();
            let mut h = openapp_widgets_testkit::MountSpec::new(openapp_geo::Size {
                width: 400.,
                height: 200.,
            })
            .install(openapp_widget::WidgetApp::new_once(move || {
                openapp_widget::WidgetApp::root(combo)
            }));
            h.tick_until_idle();
            cursor.set(Some(1));
            options.set(vec![String::from("replacement")]);
            h.tick_until_idle();
            assert_eq!(cursor.peek(), None);
            assert!(!open.peek());
            open.set(true);
            h.tick_until_idle();
            options.set(vec![]);
            open.set(false);
            h.tick_until_idle();
            assert_eq!(cursor.peek(), None);
            assert!(!open.peek());
            let unrelated = Signal::new(0_u32);
            let observer = openapp_signals::ReadObserver::new();
            observer.track(|| unrelated.get());
            observer.acknowledge(observer.revision());
            unrelated.set(1);
            options.set(vec![String::from("three")]);
            openapp_signals::SignalRuntime::flush();
            assert!(
                observer.is_dirty(),
                "closed pool reconciliation cannot serve unrelated work"
            );
            let revision = observer.revision();
            assert_eq!(observer.track(|| unrelated.get()), 1);
            observer.acknowledge(revision);
            h.tick_until_idle();
        });
    }
}
