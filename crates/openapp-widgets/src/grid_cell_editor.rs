//! In-cell grid editing: the [`GridCellEditor`] host, a thin wrapper whose
//! single child is a real [`TextField`](crate::TextField) configured for
//! single-line or opt-in multi-line cell editing.
//!
//! # What this IS (the genuine mount, `V02-B2R`)
//!
//! [`GridCellEditor`] is the widget the runtime arena seam mounts while an in-cell
//! edit is live — the single node [`SheetView`](crate::SheetView) declares through
//! [`as_grid_edit_control`](openapp_widget::Widget::as_grid_edit_control) (the
//! `V02-B1` [`Runtime::reconcile_grid_editors`](openapp_widget::Runtime) mount
//! path). It is a **host wrapper**, NOT a text editor: its ONLY child is a genuine
//! [`TextField`] bound to the shared edit buffer [`Signal<String>`], and it owns
//! ONLY the cell-edit LIFECYCLE grammar. The split is strict:
//!
//! - **The child [`TextField`] owns all text editing** — the in-buffer caret,
//!   selection, IME, click-to-position, drag-select, and the actual PAINT of the
//!   text + caret + selection. It is a self-painting arena leaf the runtime's
//!   grid-editor overlay pass ([`Runtime::reconcile_grid_editors`]'s sibling paint
//!   pass) renders and hit-tests at the anchored cell rect. It is focused (via
//!   `.auto_focus(true)`, drained at the layout pass after the seam mounts it), so
//!   its own caret renders and typed input routes into it.
//! - **This host owns ONLY the lifecycle** — the three keys that LEAVE the editor,
//!   routed EXCLUSIVELY through the ONE GR3
//!   [`GridEditController`](openapp_grid::GridEditController) (the RichDocArea
//!   containment doctrine: a parallel edit path is forbidden):
//!     - **Enter** → [`commit`](commit_cell) DOWN (a subscriber of the
//!       child's `submitted()` event);
//!     - **Tab** / **Shift+Tab** → [`commit`](commit_cell) RIGHT / LEFT (the child
//!       takes Tab — `.wants_tab(true)` on the field, `tab_bubbles` on the
//!       multi-line area — and ignores it, so it BUBBLES from the
//!       focused child to this host's [`handle`](GridCellEditor::handle));
//!     - **Esc** → [`cancel`](cancel_cell) (the child ignores Esc, so it likewise
//!       bubbles here).
//!
//! Because this host is the child's parent in the arena, a lifecycle key the
//! focused child IGNORES bubbles up the child→host chain (the child is the
//! detached editor root's descendant, so bubbling stays inside the editor
//! subtree and never leaks to the grid cursor).
//!
//! # How the shipped mount works (V02-B1 runtime seam + the overlay pass)
//!
//! A grid host ([`SheetView`](crate::SheetView)) is a single arena leaf, so it
//! cannot build an editor subtree into the live arena from within its own render.
//! The mount is the runtime seam
//! [`Runtime::reconcile_grid_editors`](openapp_widget::Runtime) (V02-B1): a
//! per-frame reconcile — the analog of `reconcile_modal_dialogs` — that mounts /
//! retargets / unmounts this host's single live editor off the host's declared
//! [`GridEditControl`](openapp_widget::GridEditControl) (returned from
//! [`Widget::as_grid_edit_control`]), builds it via the sanctioned arena path,
//! owns the focus trap, and drives the per-frame overlay anchor. Because the mount
//! keys on the host's `edit_token` (not on window membership), the editor is NEVER
//! torn down by a scroll that windows its cell out — the force-pin outcome,
//! achieved structurally by the seam. The runtime's grid-editor
//! overlay PAINT + HIT-TEST pass (the sibling of the modal `push_overlay_z` pass,
//! `V02-B2R`) then renders this host + its child at the anchored rect and routes
//! pointer events into it.
//!
//! Styled-paragraph (RichDocArea-tier) cell editing is a separate GR5 concern; its
//! editor lives in `rich_doc_area.rs`. Every observable in this
//! module is `TextField`-tier.

use std::cell::Cell;
use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::WidgetId;
use openapp_grid::__private::{CellWriter, GridEditController};
use openapp_grid::engine::{CellDirection, Selection2D};
use openapp_model::{CellContent, CellValue};
use openapp_platform::{EventResult, Key, UiEvent};
use openapp_signals::{EventSubscription, Signal};
use openapp_text::EditHistory;
use openapp_widget::{
    Accessible, EventCtx, LayoutStyle, PaintCtx, Renderable, Sizable, Widget, WidgetArena,
};

use crate::text_field::text_field_bound;
use crate::{text_area_bound, PlainTextEditorHandle};
use openapp_style::Styleable;
use openapp_widget::Styled; // CARD A7 — style-PROPERTY builders come from this trait

/// **Typed re-inference at commit (GR6 `V02-B2R`).** Map a committed raw buffer
/// string to the [`CellContent`] the cell stores.
///
/// The Excel rule the sheet applies when an edit is committed:
///
/// - a CLEAN [`i64`] (`"42"`) → [`CellValue::Int`];
/// - else a CLEAN, FINITE [`f64`] (`"3.14"`, `"1e3"`) → [`CellValue::Float`]
///   (a non-finite parse like `"inf"`/`"nan"` is NOT a number — it falls to
///   `Text`);
/// - else (any other non-empty string) → [`CellValue::Text`] verbatim;
/// - an EMPTY buffer clears the cell to [`CellContent::Empty`] (committing a
///   deletion).
///
/// "Clean" means the WHOLE (untrimmed) buffer parses — `" 42 "` is `Text`, not
/// `Int` — so the inference never silently reinterprets surrounding whitespace.
#[must_use]
pub(crate) fn infer_committed_content(raw: &str) -> CellContent {
    if raw.is_empty() {
        return CellContent::Empty;
    }
    if let Ok(i) = raw.parse::<i64>() {
        return CellContent::Value(CellValue::Int(i));
    }
    if let Ok(f) = raw.parse::<f64>() {
        if f.is_finite() {
            return CellContent::Value(CellValue::Float(f));
        }
    }
    CellContent::Value(CellValue::Text(raw.to_string()))
}

/// The source text an Enter/F2 edit started from, or `None` when typing began
/// the edit. Shared by the sheet, its edit session and the mounted editor.
pub(crate) type EditSource = Rc<RefCell<Option<String>>>;

/// Write the live buffer to the editing cell and end the edit. A buffer that
/// still equals the cell's own source writes nothing: a cell opened and closed
/// without a change keeps its stored type (the text `007` stays text).
pub(crate) fn commit_buffer(
    controller: &GridEditController,
    model: &dyn CellWriter,
    buffer: &Signal<String>,
    source: &EditSource,
    dir: CellDirection,
) {
    let raw = buffer.peek();
    let unchanged = source.borrow().as_ref() == Some(&raw);
    if !unchanged {
        controller.commit_input(model, &raw, infer_committed_content(&raw), dir);
    }
    controller.cancel_edit();
}

/// **Commit the live buffer to the editing cell, then advance the cursor + END
/// the edit.** The spreadsheet commit shared by the child's `submitted()`
/// subscriber (Enter → DOWN)
/// and this host's Tab (RIGHT / LEFT) grammar.
///
/// Routes through the ONE controller (containment): [`GridEditController::commit_edit`]
/// writes the typed-re-inferred [`CellContent`] into the model
/// ([`CellWriter`]) STRICTLY BEFORE it advances `editing_cell` (commit-before-
/// navigate). [`GridEditController::cancel_edit`] then clears `editing_cell` so
/// the editor unmounts (Enter/Tab RELEASE key control to the grid), and the grid
/// `active` cell moves one step in `dir` so the heavy outline lands on the
/// committed-to cell.
pub(crate) type NavigationBounds =
    Rc<dyn Fn(&Selection2D, CellDirection) -> (openapp_model::CellAddr, bool)>;

pub(crate) type EditorField =
    Rc<RefCell<Option<PlainTextEditorHandle<EditHistory<openapp_text::GapBuffer>>>>>;
#[derive(Clone)]
pub(crate) struct CellEditorOptions {
    pub source: EditSource,
    pub bounds: NavigationBounds,
    pub spellcheck: bool,
    pub multiline: bool,
    pub keys: openapp_widget::MaybeSignal<crate::KeyClaim>,
    pub events: Rc<crate::lazy_event::LazyEvent<openapp_widget::KeyEvent>>,
    pub field: EditorField,
    pub field_version: Signal<u64>,
    pub font_family: Signal<Option<String>>,
    pub font_weight: Signal<Option<openapp_style::FontWeight>>,
    pub font_style: Signal<Option<openapp_style::FontStyle>>,
    pub paragraph_decorations:
        openapp_widget::MaybeSignal<Option<openapp_paint::ParagraphDecorations>>,
}
type BuiltCellField = (
    Box<dyn Widget>,
    PlainTextEditorHandle<EditHistory<openapp_text::GapBuffer>>,
    EventSubscription,
    openapp_signals::Event<openapp_widget::KeyEvent>,
);

fn commit_cell(
    controller: &GridEditController,
    model: &Rc<dyn CellWriter>,
    selection: &openapp_signals::SignalBinding<Selection2D>,
    buffer: &Signal<String>,
    source: &EditSource,
    dir: CellDirection,
    bounds: &NavigationBounds,
) {
    // 1. Durable write FIRST, then END the edit (Excel: Enter/Tab exit edit mode)
    //    — the runtime seam unmounts the editor + restores focus to the host on
    //    the `None` transition.
    commit_buffer(controller, &**model, buffer, source, dir);
    // 2. Advance the VISIBLE grid cursor one step in the same direction, so the
    //    active-cell outline follows the commit.
    selection.update_if_changed(|selection| {
        let (target, retain) = bounds(selection, dir);
        if retain {
            selection.set_active_cell(target);
        } else {
            selection.move_active_to(target, false);
        }
    });
}

/// Cancel the edit — clear `editing_cell` with NO model write (Esc-discard). The
/// grid `active` cell stays put (the edited cell keeps the cursor).
fn cancel_cell(controller: &GridEditController) {
    controller.cancel_edit();
    // cancel_edit writes the controller’s tracked editing-cell source; its
    // receiving host and editor retirement own the resulting paint.
}

/// Build the child [`TextField`] the host mounts — a REAL, single-line,
/// self-painting editor bound two-way to the shared edit buffer.
///
/// - **Bound to `buffer`** ([`text_field_bound`]): the field shows the seed the
///   host installed before `begin_edit`, and every keystroke writes the buffer
///   back (so [`commit_cell`] reads the live text off the buffer).
/// - **`.auto_focus(true)`** — the field self-registers an initial-focus request,
///   drained at the layout pass right after the seam mounts it, so the field is
///   focused for this frame (its caret renders, typed input routes into it).
/// - **`.caret_to_end_on_focus(true)`** — Excel edit-from-value: the caret lands
///   PAST the seeded content, so a typing-starts edit appends and an Enter/F2 edit
///   resumes at the end. (Belt-and-suspenders alongside the register-time
///   [`crate::TextFieldHandle::caret_to_end`] seed — see [`GridCellEditor::register_children`].)
/// - **`.wants_tab(true)`** (the multi-line area: `tab_bubbles`) — so a Tab
///   reaches the field's dispatch (rather than cycling focus or inserting a tab);
///   the field ignores it, so it BUBBLES to this host as a commit.
/// - **`submitted()` subscribed as commit DOWN** — Enter commits then moves the cursor down.
///
/// Returns the field AND its [`crate::TextFieldHandle`] so the host can seed the caret at
/// end synchronously at mount (the deferred `FocusGained` is one tick late).
fn build_cell_field(
    controller: Rc<GridEditController>,
    model: Rc<dyn CellWriter>,
    selection: openapp_signals::SignalBinding<Selection2D>,
    buffer: Signal<String>,
    font: crate::typography::ContentFontSize,
    options: &CellEditorOptions,
) -> BuiltCellField {
    let bounds = Rc::clone(&options.bounds);
    let source = Rc::clone(&options.source);
    let spellcheck = options.spellcheck;
    let keys = options.keys.clone();
    if options.multiline {
        let builder = text_area_bound(buffer.clone())
            .accessibility_label(openapp_signals::derived(|| {
                crate::bundled_i18n::tr!("sheet-cell-editor").into_owned()
            }))
            // Cell-sized editing has less vertical room than a prose composer.
            .padding(openapp_geo::Insets::symmetric(2.0, 4.0))
            .max_rows(Some(8))
            .spellcheck(spellcheck)
            .keys(keys)
            .alt_enter_newline(true)
            .tab_bubbles()
            .submit_key(openapp_widget::SubmitKey::AnyEnter)
            .text_transform(openapp_style::TextTransform::None)
            .paragraph_decorations(options.paragraph_decorations.clone())
            .font_size(openapp_widget::MaybeSignal::computed(move || font.get()))
            // The runtime paints the single cell-edit frame. A field ring here
            // would add a second, expanded outline around the same cell.
            .border(openapp_style::Border::NONE)
            .focus_style({
                let mut sync_init = openapp_widget::StyleProps::default();
                sync_init.border = Some(openapp_style::Border::NONE.into());
                sync_init.outline = Some(openapp_style::Outline::NONE.into());
                sync_init
            })
            .corner_radius(0.0)
            .auto_focus(true);
        let mut builder = builder;
        if let Some(initial) = options.font_family.peek() {
            let value = options.font_family.clone();
            builder = builder.font_family(openapp_widget::MaybeSignal::computed(move || {
                value.get().unwrap_or_else(|| initial.clone())
            }));
        }
        if let Some(initial) = options.font_weight.peek() {
            let value = options.font_weight.clone();
            builder = builder.font_weight(openapp_widget::MaybeSignal::computed(move || {
                value.get().unwrap_or(initial)
            }));
        }
        if let Some(initial) = options.font_style.peek() {
            let value = options.font_style.clone();
            builder = builder.font_style(openapp_widget::MaybeSignal::computed(move || {
                value.get().unwrap_or(initial)
            }));
        }
        let handle = builder.handle();
        let submit = builder.submitted_key().subscribe(move |key| {
            let dir = if key.modifiers.shift {
                CellDirection::Up
            } else {
                CellDirection::Down
            };
            commit_cell(
                &controller,
                &model,
                &selection,
                &buffer,
                &source,
                dir,
                &bounds,
            );
        });
        let events = builder.key_claimed();
        return (Box::new(builder.build()), handle.into(), submit, events);
    }
    // V2 signals are owning handles (no `Copy`): the `.clone()` is a second
    // handle onto the SAME buffer cell, not a fork.
    let builder = text_field_bound(buffer.clone())
        .accessibility_label(openapp_signals::derived(|| {
            crate::bundled_i18n::tr!("sheet-cell-editor").into_owned()
        }))
        .spellcheck(spellcheck)
        .keys(keys)
        .text_transform(openapp_style::TextTransform::None)
        .paragraph_decorations(options.paragraph_decorations.clone())
        .font_size(openapp_widget::MaybeSignal::computed(move || font.get()))
        // V02-D — SQUARE cell chrome (no rounded pill): the mounted editor fills
        // the square cell, and the heavy cell-edit frame (drawn by the runtime
        // grid-editor overlay pass) reads as a spreadsheet cell being edited, with
        // no rounded-vs-square corner mismatch (the V02-C corner-tick lesson).
        .border(openapp_style::Border::NONE)
        .focus_style({
            let mut sync_init = openapp_widget::StyleProps::default();
            sync_init.border = Some(openapp_style::Border::NONE.into());
            sync_init.outline = Some(openapp_style::Outline::NONE.into());
            sync_init
        })
        .corner_radius(0.0)
        .auto_focus(true)
        .caret_to_end_on_focus(true)
        .wants_tab(true)
        // A spreadsheet cell commits on plain Enter (the Excel grammar): opt the
        // embedded field in under the 2026-09-13 Shift+Enter default.
        .submit_key(openapp_widget::SubmitKey::Enter);
    let mut builder = builder;
    if let Some(initial) = options.font_family.peek() {
        let value = options.font_family.clone();
        builder = builder.font_family(openapp_widget::MaybeSignal::computed(move || {
            value.get().unwrap_or_else(|| initial.clone())
        }));
    }
    if let Some(initial) = options.font_weight.peek() {
        let value = options.font_weight.clone();
        builder = builder.font_weight(openapp_widget::MaybeSignal::computed(move || {
            value.get().unwrap_or(initial)
        }));
    }
    if let Some(initial) = options.font_style.peek() {
        let value = options.font_style.clone();
        builder = builder.font_style(openapp_widget::MaybeSignal::computed(move || {
            value.get().unwrap_or(initial)
        }));
    }
    let handle = builder.handle();
    // Owner ruling #1: Enter is the field's `submitted()` one-shot; the
    // subscription is returned so the editor host owns it for its lifetime.
    let submit_sub = handle.submitted().subscribe(move |_text: &String| {
        commit_cell(
            &controller,
            &model,
            &selection,
            &buffer,
            &source,
            CellDirection::Down,
            &bounds,
        );
    });
    let events = builder.key_claimed();
    (Box::new(builder.build()), handle.into(), submit_sub, events)
}

/// **The shipped in-cell editor host (GR6 `V02-B2R`).** A thin arena wrapper the
/// runtime mounts (through
/// [`SheetView::as_grid_edit_control`](crate::SheetView), the `V02-B1`
/// [`Runtime::reconcile_grid_editors`](openapp_widget::Runtime) seam) while an
/// edit is live. Its ONLY child is a REAL [`TextField`]; it owns ONLY the cell-
/// edit lifecycle grammar (Enter via the child's `submitted()`; Tab / Esc bubbled
/// from the focused child). See the [module docs](self) for the full split.
pub(crate) struct GridCellEditor {
    /// Layout sizing hints (the `Sizable` surface every `openapp-widgets` widget
    /// carries). The host's on-screen bounds are committed by the runtime
    /// `anchor_grid_editors` pass from the host's cell rect, so this stays the
    /// default; it exists to satisfy the mechanical `Sizable` participation.
    sizing: LayoutStyle,
    /// The ONE edit controller (shared with the [`SheetView`](crate::SheetView)
    /// host) — the SSOT every commit/cancel routes through.
    controller: Rc<GridEditController>,
    /// The grid model, the [`CellWriter`] sink `commit_edit` writes into (shared
    /// `Rc` with the sheet).
    model: Rc<dyn CellWriter>,
    /// The sheet's 2D grid selection — a commit advances the ACTIVE cell.
    selection: openapp_signals::SignalBinding<Selection2D>,
    /// The shared live edit buffer the child [`TextField`] is bound to; a commit
    /// reads the current text off it.
    buffer: Signal<String>,
    source: EditSource,
    bounds: NavigationBounds,
    /// The child field's `submitted()` subscription — the
    /// Enter → commit-DOWN grammar, owned for exactly this host's lifetime.
    _submit_sub: EventSubscription,
    _key_sub: EventSubscription,
    /// The child [`TextField`], held inline until [`Self::register_children`]
    /// drains it into the arena. `RefCell<Option<…>>` so the `&mut self` register
    /// hook can `take` it exactly once.
    field: RefCell<Option<Box<dyn Widget>>>,
    /// The child field's handle — used at `register_children` to seed the caret at
    /// end synchronously (post-insert, so the caret is installed).
    handle: PlainTextEditorHandle<EditHistory<openapp_text::GapBuffer>>,
    /// The child's arena id, stamped at `register_children`. `Cell` for the `&self`
    /// [`Self::children`] read.
    field_id: Cell<Option<WidgetId>>,
}

impl GridCellEditor {
    /// Build the host over the sheet's shared controller / model / selection /
    /// edit buffer. Called by the runtime mount seam's `build_editor` closure once
    /// per newly-live cell; the buffer has ALREADY been seeded by the host's begin
    /// grammar (`SheetView::begin_edit_seeded`), so the child field shows the seed.
    pub(crate) fn new(
        controller: Rc<GridEditController>,
        model: Rc<dyn CellWriter>,
        selection: impl Into<openapp_signals::SignalBinding<Selection2D>>,
        buffer: Signal<String>,
        font: crate::typography::ContentFontSize,
        options: CellEditorOptions,
    ) -> Self {
        let selection = selection.into();
        let (text_field, handle, submit_sub, key_events) = build_cell_field(
            Rc::clone(&controller),
            Rc::clone(&model),
            selection.clone(),
            buffer.clone(),
            font,
            &options,
        );
        *options.field.borrow_mut() = Some(handle.clone());
        options.field_version.update(|n| *n += 1);
        let events = Rc::clone(&options.events);
        let key_sub = key_events.subscribe(move |key| events.fire(key.clone()));
        Self {
            sizing: LayoutStyle::default(),
            controller,
            model,
            selection,
            buffer,
            source: options.source,
            bounds: options.bounds,
            _submit_sub: submit_sub,
            _key_sub: key_sub,
            field: RefCell::new(Some(text_field)),
            handle,
            field_id: Cell::new(None),
        }
    }
}

impl Renderable for GridCellEditor {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Intentionally EMPTY: the child `TextField` paints the live text + caret
        // + selection itself (through the runtime's grid-editor overlay pass,
        // which descends into this host's children). The host is a lifecycle
        // wrapper, not a painter.
    }
}

impl Sizable for GridCellEditor {
    fn sizing(&self) -> &LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut LayoutStyle {
        &mut self.sizing
    }
}

impl Widget for GridCellEditor {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        // This lifecycle wrapper adds no chrome or inset. Its actual TextField
        // occupies the cell box assigned to the editor root, including when the
        // cell is narrower or shorter than the field's intrinsic preference.
        Some(openapp_widget::TaffyStyleContribution::fill().with_full_bleed_child(true))
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn layout_style(&self) -> LayoutStyle {
        Sizable::into_layout_style(self)
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        if let Some(id) = self.field_id.get() {
            out.push(id);
        }
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        // Idempotent — never double-insert the child field.
        if self.field_id.get().is_some() {
            return;
        }
        if let Some(field) = self.field.borrow_mut().take() {
            let (id, _handle) = arena.insert_dyn(field);
            self.field_id.set(Some(id));
            // Seed the caret at the END of the seeded buffer SYNCHRONOUSLY, now
            // that insertion has installed the caret. The field's
            // `caret_to_end_on_focus` fires on `FocusGained`, but that dispatch is
            // deferred (the runtime's tick-top focus drain runs BEFORE this frame's
            // initial-focus grant), so it lands a tick late — after the next typed
            // char would have inserted at caret 0. This post-insert seed makes the
            // Excel caret-at-end hold for the very first follow-on keystroke.
            self.handle.caret_to_end();
        }
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        // The focused child is the `TextField`; a lifecycle key it IGNORES bubbles
        // up here (child → host chain). The host owns ONLY these three keys — every
        // text-editing key (printable / arrows / Home / End / Backspace / Delete /
        // IME) is consumed by the child and never reaches this host.
        match event {
            UiEvent::KeyDown {
                key: Key::Tab,
                modifiers,
                ..
            } => {
                let dir = if modifiers.shift {
                    CellDirection::Left
                } else {
                    CellDirection::Right
                };
                commit_cell(
                    &self.controller,
                    &self.model,
                    &self.selection,
                    &self.buffer,
                    &self.source,
                    dir,
                    &self.bounds,
                );
                EventResult::Handled
            }
            UiEvent::KeyDown {
                key: Key::Escape, ..
            } => {
                cancel_cell(&self.controller);
                EventResult::Handled
            }
            _ => EventResult::Ignored,
        }
    }

    fn is_focusable(&self) -> bool {
        // The host is NOT the focus target — focus routes to the child `TextField`
        // (via its `.auto_focus`), so its caret renders and typed input reaches it.
        false
    }

    fn type_name(&self) -> &'static str {
        "GridCellEditor"
    }
}
