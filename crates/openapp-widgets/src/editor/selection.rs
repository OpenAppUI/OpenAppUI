//! Shared selection gesture ownership. Positions stay in the document's native
//! coordinate (model bytes or DocCaret); the caret/document owns anchor/active.
use super::caret_edit::{logical_line_bounds, select_to, text_of, EditTarget};
use openapp_geo::space::{Committed, Local, Point, Rect};
use openapp_platform::CursorIcon;
use openapp_text::{BytePos, TextModel};
use openapp_widget::EventCtx;
use std::cell::Cell;
use std::ops::Range;

pub(crate) struct SelectionModel<P: Copy> {
    active: Cell<bool>,
    granularity: Cell<SelectGranularity>,
    origin: Cell<Option<(P, P)>>,
    click: ClickTolerance,
}
impl<P: Copy> Default for SelectionModel<P> {
    fn default() -> Self {
        Self {
            active: Cell::new(false),
            granularity: Cell::new(SelectGranularity::Char),
            origin: Cell::new(None),
            click: ClickTolerance::default(),
        }
    }
}
impl<P: Copy> SelectionModel<P> {
    /// Pure press setup over native positions; hosts resolve address validity,
    /// Shift precedence and units before committing their own caret state.
    pub(crate) fn press(
        &self,
        point: Point<Committed>,
        count: u8,
        shift_anchor: Option<P>,
        hit: P,
        unit: impl FnOnce(P, SelectGranularity) -> Option<(P, P)>,
    ) -> Option<(P, P)> {
        let granularity = if shift_anchor.is_some() {
            SelectGranularity::Char
        } else {
            granularity_for_click_count(count)
        };
        let origin = match shift_anchor {
            Some(anchor) => (anchor, hit),
            None => unit(hit, granularity)?,
        };
        self.arm(point);
        self.set_granularity(granularity);
        self.remember_origin(origin);
        Some(origin)
    }
    pub(crate) fn is_dragging(&self) -> bool {
        self.active.get()
    }
    /// Arm the drag on the press that starts it AND take the runtime gesture
    /// hold, so every way the press can end without its
    /// release reaches the owner's `cancel_pointer_gesture`. The hold carries
    /// the I-beam: a text-selection drag keeps it for the whole drag, past the
    /// widget's edge, as native macOS does.
    pub(crate) fn start_drag(&self, ctx: &mut EventCtx<'_>) {
        ctx.hold_cursor_until_release(CursorIcon::IBeam);
        self.active.set(true);
    }
    pub(crate) fn stop_drag(&self) {
        self.active.set(false);
    }
    pub(crate) fn arm(&self, point: Point<Committed>) {
        self.click.arm(point);
    }
    pub(crate) fn left_tolerance(&self, point: Point<Committed>) -> bool {
        self.click.left_tolerance(point)
    }
    pub(crate) fn granularity(&self) -> SelectGranularity {
        self.granularity.get()
    }
    pub(crate) fn set_granularity(&self, granularity: SelectGranularity) {
        self.granularity.set(granularity);
    }
    pub(crate) fn origin(&self) -> Option<(P, P)> {
        self.origin.get()
    }
    pub(crate) fn remember_origin(&self, origin: (P, P)) {
        self.origin.set(Some(origin));
    }
}

impl<P: Copy + Ord> SelectionModel<P> {
    /// Move and release use the same tolerance and native-position extension.
    /// The document alone resolves geometry, units and canonical anchor/active.
    pub(crate) fn extend(
        &self,
        point: Point<Committed>,
        current: (P, P),
        hit: impl FnOnce() -> Option<P>,
        unit: impl FnOnce(P, SelectGranularity) -> (P, P),
    ) -> Option<(P, P)> {
        if !self.left_tolerance(point) {
            return None;
        }
        let active = hit()?;
        Some(if self.granularity() == SelectGranularity::Char {
            (current.0, active)
        } else {
            extend_span(self.origin()?, unit(active, self.granularity()))
        })
    }
}

/// The one granular extension rule: keep the press unit selected, and switch
/// anchor edges when the pointer crosses it. Equal/interior units restore it.
pub(crate) fn extend_span<P: Copy + Ord>(origin: (P, P), unit: (P, P)) -> (P, P) {
    if unit.0 < origin.0 {
        (origin.1, unit.0)
    } else if unit.1 > origin.1 {
        (origin.0, unit.1)
    } else {
        origin
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Multi-click selection — word / line granularity (double / triple click)
//
// The click_count → granularity mapping and the granularity-preserving
// select/extend primitives. One shared path: a double-click selects the word
// under the pointer AND a subsequent drag extends word-by-word keeping the
// origin word selected (native macOS); triple-click the same by logical line.
// ─────────────────────────────────────────────────────────────────────────

/// **Click tolerance** — the ONE place an editor decides whether
/// a held press has become a drag. A press released inside the platform click
/// tolerance ([`openapp_widget::drag::DRAG_THRESHOLD_PX`], the runtime's own
/// drag-promote rule) is a CLICK and never extends a selection; once the
/// pointer has left the tolerance the gesture is a drag for good (latched), so
/// a drag that comes back near its press keeps extending.
///
/// Every editor that extends a drag's selection to the pointer (`TextField`,
/// `TextArea`, `RichTextField`, `RichTextArea`) arms it on its Left `MouseDown`
/// and asks [`Self::left_tolerance`] before each extend (`MouseMove` while held
/// and the release). No editor compares a distance itself. Paint never reads it.
#[derive(Debug, Default)]
pub(crate) struct ClickTolerance {
    /// The press point while the pointer is still inside the tolerance; `None`
    /// once it has left (or before any press).
    press: std::cell::Cell<Option<Point<Committed>>>,
}

impl ClickTolerance {
    /// A Left press at `pos` starts a gesture that is a click until it leaves.
    pub(crate) fn arm(&self, pos: Point<Committed>) {
        self.press.set(Some(pos));
    }

    /// Has the gesture left the click tolerance, `pos` included? Latches `true`.
    pub(crate) fn left_tolerance(&self, pos: Point<Committed>) -> bool {
        let Some(press) = self.press.get() else {
            return true;
        };
        let travelled = (pos.x - press.x).abs() + (pos.y - press.y).abs();
        if travelled > openapp_widget::drag::DRAG_THRESHOLD_PX {
            self.press.set(None);
            return true;
        }
        false
    }
}

/// The unit a pointer-selection gesture snaps to, selected from the press's
/// `click_count` (native macOS text gestures): single click → `Char` (place /
/// per-glyph drag), double → `Word`, triple or more → `Line`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum SelectGranularity {
    /// Plain caret place + per-glyph drag (click_count 1).
    #[default]
    Char,
    /// Unicode word segment (double-click).
    Word,
    /// Logical (`\n`-delimited) line, whole doc for single-line fields
    /// (triple-click). A saturated count ≥ 3 stays `Line` — a rapid 4th
    /// click keeps behaving like a triple rather than snapping back.
    Line,
}

/// Map a `UiEvent::MouseDown.click_count` to the gesture granularity.
pub(crate) fn granularity_for_click_count(count: u8) -> SelectGranularity {
    match count {
        0 | 1 => SelectGranularity::Char,
        2 => SelectGranularity::Word,
        _ => SelectGranularity::Line,
    }
}

/// The Unicode word segment containing `byte` (clamped into `text`). It is
/// [`openapp_text::word_range_at`] — THE word walk the Alt+arrow word step
/// reads (one grapheme-snapped boundary set) — so double-click
/// and word-nav agree on what a "word" is, and neither cuts a grapheme
/// cluster. A `byte` on/inside a whitespace or punctuation run selects THAT
/// run (native double-click behavior). Empty text → `0..0`; `byte ==
/// text.len()` → the last segment (a click past the last glyph).
pub(crate) fn word_range_at(text: &str, byte: usize) -> Range<usize> {
    if text.is_empty() {
        return 0..0;
    }
    let byte = byte.min(text.len());
    let probe = if byte == text.len() {
        openapp_text::prev_boundary(text, byte)
    } else {
        byte
    };
    openapp_text::word_range_at(text, probe)
}

/// The logical line containing `byte`, INCLUDING its terminating `\n` when
/// present — so consecutive triple-click-drag line extensions tile the
/// document with no gaps and a line-selection cut removes the whole line
/// (native paragraph-selection behavior). Single-line fields have exactly one
/// "line": the whole document (native: triple-click in a one-line field
/// selects all).
pub(crate) fn line_range_at(text: &str, byte: usize, single_line: bool) -> Range<usize> {
    if single_line {
        return 0..text.len();
    }
    let (start, end) = logical_line_bounds(text, byte.min(text.len()));
    let end_incl = if end < text.len() { end + 1 } else { end };
    start..end_incl
}

/// **Multi-click select.** Hit-test `point` (the same window→paragraph
/// transform as [`place_at`]) and select the `granularity` unit around the
/// hit byte via [`openapp_text::Caret::set_selection`]. Returns the selected BYTE range —
/// the gesture's ORIGIN unit the caller stashes and threads back through
/// [`select_to_granular`] so a drag extends unit-by-unit without ever
/// deselecting the origin — or `None` when the click cannot be resolved
/// (cold cache / no bounds), in which case the caret is left untouched.
///
/// ## Password fields → select all
///
/// A secure field's paragraph is the bullet string — there is no per-word
/// geometry in redacted text, and native secure fields select the WHOLE
/// content on multi-click. Both `Word` and `Line` do the same here.
pub(crate) fn select_granular_at<M: TextModel>(
    target: &EditTarget<'_, M>,
    point: Point<Committed>,
    bounds: Option<Rect<Committed>>,
    granularity: SelectGranularity,
) -> Option<(usize, usize)> {
    let model = target.model.borrow();
    if target.paragraph_cache.masks() {
        let len = model.len();
        let start = model.byte_to_caret_pos(BytePos(0));
        let end = model.byte_to_caret_pos(len);
        drop(model);
        target.caret.set_selection(start..end);
        return Some((0, len.0));
    }
    let bounds = bounds?;
    let para = target.paragraph_cache.peek()?;
    let local = Point::<Local>::new(
        point.x - (bounds.origin.x + target.pad_left),
        point.y - (bounds.origin.y + target.pad_top),
    );
    let display_byte = openapp_text::hit_test_paragraph(&para, local);
    let text = text_of(&*model, model.len());
    // `word_range_at` / `line_range_at` walk the MODEL text, so un-fold the
    // resolved display byte to the model byte scale first (identity for None).
    let model_byte = target
        .paragraph_cache
        .display_map(target.model)
        .to_model(display_byte);
    let range = match granularity {
        // Defensive: callers route Char through `place_at`; a Char here
        // degenerates to a collapsed selection at the hit byte.
        SelectGranularity::Char => model_byte..model_byte,
        SelectGranularity::Word => word_range_at(&text, model_byte),
        SelectGranularity::Line => line_range_at(&text, model_byte, target.single_line),
    };
    let start = model.byte_to_caret_pos(BytePos(range.start));
    let end = model.byte_to_caret_pos(BytePos(range.end));
    drop(model);
    target.caret.set_selection(start..end);
    Some((range.start, range.end))
}

/// **Granularity-preserving drag-extend.** Extend the selection to `point` in
/// units of `granularity`, keeping the gesture's `origin` unit (the
/// double/triple-clicked word/line, in BYTES) inside the selection — native:
/// a double-click-drag grows word-by-word and the anchored word never
/// deselects; the anchor flips to the origin's far edge as the pointer
/// crosses sides. `Char` delegates to the per-glyph [`select_to`]. Returns
/// `true` when the selection actually changed (the caller then damages the
/// selection region).
pub(crate) fn select_to_granular<M: TextModel>(
    target: &EditTarget<'_, M>,
    point: Point<Committed>,
    bounds: Option<Rect<Committed>>,
    granularity: SelectGranularity,
    origin: (usize, usize),
) -> bool {
    if granularity == SelectGranularity::Char {
        return select_to(target, point, bounds);
    }
    if target.paragraph_cache.masks() {
        // Multi-click in a secure field selected ALL; there is nothing a
        // drag can extend (and no per-word geometry to extend by).
        return false;
    }
    let model = target.model.borrow();
    let Some(bounds) = bounds else {
        return false;
    };
    let Some(para) = target.paragraph_cache.peek() else {
        return false;
    };
    let local = Point::<Local>::new(
        point.x - (bounds.origin.x + target.pad_left),
        point.y - (bounds.origin.y + target.pad_top),
    );
    let display_byte = openapp_text::hit_test_paragraph(&para, local);
    let text = text_of(&*model, model.len());
    // Un-fold the resolved display byte to the model byte scale before the
    // MODEL-text word/line walk (identity for None).
    let model_byte = target
        .paragraph_cache
        .display_map(target.model)
        .to_model(display_byte);
    let unit = match granularity {
        SelectGranularity::Word => word_range_at(&text, model_byte),
        SelectGranularity::Line => line_range_at(&text, model_byte, target.single_line),
        SelectGranularity::Char => unreachable!("Char delegated to select_to above"),
    };
    // Union the pointer's unit with the origin unit. The ANCHOR is the origin
    // edge on the far side of the pointer; the ACTIVE end is the pointer's
    // unit edge — so `Caret::position_signal` (the active end) tracks the pointer,
    // exactly as the per-glyph drag does.
    let (anchor_b, active_b) = extend_span(origin, (unit.start, unit.end));
    let before = target.caret.peek_selection();
    let anchor = model.byte_to_caret_pos(BytePos(anchor_b));
    let active = model.byte_to_caret_pos(BytePos(active_b));
    drop(model);
    target.caret.set_selection(anchor..active);
    target.caret.peek_selection() != before
}

/// Native selection endpoints and their sole writer. The shared algorithm owns
/// the operation; adapters only expose a document's extent and canonical cells.
pub(crate) trait AllSelection: Clone + 'static {
    fn after_preedit(&self, command: Box<dyn FnOnce()>) {
        command();
    }
    type Range;
    fn whole_range(&self) -> Self::Range;
    fn apply_range(&self, range: Self::Range);
}

pub(crate) fn select_all(document: impl AllSelection) {
    let settled = document.clone();
    document.after_preedit(Box::new(move || {
        let range = settled.whole_range();
        settled.apply_range(range);
    }));
}

pub(crate) struct ModelSelection<M: TextModel + 'static> {
    repaint: Option<openapp_widget::RepaintHandle>,
    model: openapp_text::SharedTextModel<M>,
    caret: openapp_signals::Signal<Option<openapp_text::Caret>>,
}
impl<M: TextModel + 'static> ModelSelection<M> {
    pub(crate) fn new(
        model: openapp_text::SharedTextModel<M>,
        caret: openapp_signals::Signal<Option<openapp_text::Caret>>,
    ) -> Self {
        Self {
            model,
            caret,
            repaint: None,
        }
    }
}
impl<M: TextModel + 'static> Clone for ModelSelection<M> {
    fn clone(&self) -> Self {
        Self {
            model: self.model.clone(),
            caret: self.caret.clone(),
            repaint: self.repaint.clone(),
        }
    }
}
pub(crate) fn model_selection<M: TextModel + 'static>(
    actions: &super::ActionsSlot<M>,
    model: &openapp_text::SharedTextModel<M>,
    caret: &openapp_signals::Signal<Option<openapp_text::Caret>>,
) -> ModelSelection<M> {
    actions.get().map_or_else(
        || ModelSelection::new(model.clone(), caret.clone()),
        |editor| editor.selection_document(),
    )
}
impl<M: TextModel + 'static> super::ModelEditor<M> {
    pub(crate) fn selection_document(&self) -> ModelSelection<M> {
        ModelSelection {
            model: self.model.clone(),
            caret: self.caret.clone(),
            repaint: self.repaint.borrow().clone(),
        }
    }
}
impl<M: TextModel + 'static> AllSelection for ModelSelection<M> {
    fn after_preedit(&self, command: Box<dyn FnOnce()>) {
        if let Some(target) = &self.repaint {
            openapp_widget::editor_after_preedit(target, command);
        } else {
            command();
        }
    }
    type Range = Range<openapp_text::CaretPos>;
    fn whole_range(&self) -> Self::Range {
        let model = self.model.borrow_untracked();
        openapp_text::CaretPos(0)..model.byte_to_caret_pos(model.len())
    }
    fn apply_range(&self, range: Self::Range) {
        if let Some(caret) = self.caret.peek().as_ref() {
            caret.set_selection(range);
        }
    }
}

/// Shared primary-pointer selection lifecycle. The host supplies hit placement
/// and its pointer-follow checkpoint; runtime cancellation still retires the hold.
pub(crate) fn handle_pointer<M: openapp_text::TextModel + 'static>(
    editor: &impl super::EditorCore<M>,
    ctx: &mut openapp_widget::EventCtx<'_>,
    event: &openapp_platform::UiEvent<openapp_geo::space::Committed>,
    place: impl FnOnce(openapp_geo::space::Point<openapp_geo::space::Committed>) -> bool,
    pressed: impl FnOnce(),
) -> openapp_widget::EventResult {
    use openapp_platform::{MouseButton, UiEvent};
    let state = editor.selection_model();
    let moved = match event {
        UiEvent::MouseDown {
            button: MouseButton::Left,
            pos,
            modifiers,
            click_count,
            ..
        } => {
            if let Some(id) = ctx.widget_id() {
                ctx.request_focus(
                    openapp_widget::WidgetHandle::<dyn openapp_widget::Widget>::from_id(id),
                );
            }
            let gran = if modifiers.shift {
                SelectGranularity::Char
            } else {
                granularity_for_click_count(*click_count)
            };
            let moved = if modifiers.shift {
                editor.extend_to(*pos)
            } else if gran == SelectGranularity::Char {
                place(*pos)
            } else {
                editor.select_unit_at(*pos, gran)
            };
            pressed();
            state.set_granularity(gran);
            state.start_drag(ctx);
            state.arm(*pos);
            moved
        }
        UiEvent::MouseMove { pos, .. } => state.is_dragging() && editor.extend_drag(*pos),
        UiEvent::MouseUp {
            button: MouseButton::Left,
            pos,
            ..
        } => {
            let moved = state.is_dragging() && editor.extend_drag(*pos);
            state.stop_drag();
            moved
        }
        _ => return openapp_widget::EventResult::Ignored,
    };
    if moved {
        ctx.damage_caret();
        ctx.damage_selection();
    }
    openapp_widget::EventResult::Handled
}

/// Apply a public model-handle range in scalar units, preserving its direction.
pub(crate) fn select_model_range<M: TextModel + 'static>(
    model: &openapp_text::SharedTextModel<M>,
    caret: &openapp_signals::Signal<Option<openapp_text::Caret>>,
    range: Range<usize>,
) {
    let length = {
        let model = model.borrow_untracked();
        model.byte_to_caret_pos(model.len()).0
    };
    if let Some(caret) = caret.peek().as_ref() {
        caret.set_selection(
            openapp_text::CaretPos(range.start.min(length))
                ..openapp_text::CaretPos(range.end.min(length)),
        );
    }
}

#[cfg(test)]
mod press_tests {
    use super::*;
    #[test]
    fn shift_precedence_and_multiclick_origin_keep_native_position_units() {
        let gesture = SelectionModel::<usize>::default();
        let point = Point::new(12.0, 14.0);
        assert_eq!(
            gesture.press(point, 3, Some(9), 2, |_, _| panic!(
                "Shift never queries a unit"
            )),
            Some((9, 2))
        );
        assert_eq!(gesture.granularity(), SelectGranularity::Char);
        assert_eq!(
            gesture.press(point, 2, None, 7, |_, granularity| {
                assert_eq!(granularity, SelectGranularity::Word);
                Some((5, 11))
            }),
            Some((5, 11))
        );
        assert_eq!(gesture.origin(), Some((5, 11)));
        assert!(!gesture.left_tolerance(point));
        assert_eq!(
            gesture.press(point, 8, None, 7, |_, granularity| {
                assert_eq!(granularity, SelectGranularity::Line);
                None
            }),
            None
        );
        assert_eq!(
            gesture.origin(),
            Some((5, 11)),
            "failed hit preserves the prior gesture"
        );
    }
}
