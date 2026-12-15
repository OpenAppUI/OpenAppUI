//! The editor substrate — what the text editors share, one copy each: the
//! caret-editing core ([`caret_edit`]: `EditTarget`, click-to-place, arrow
//! navigation, edit-at-caret, the grapheme helpers and the context-menu
//! choice).
//!
//! The four field / area editors (TextField, TextArea, RichTextField,
//! RichTextArea) compose it in full; CodeArea and RichDocArea share its edit
//! gate, document slot, selection gesture and test probe.

pub(crate) mod accessibility;
pub(crate) mod binding;
pub(crate) mod caret;
pub(crate) mod construction;
pub(crate) mod field_scroll;
pub(crate) mod ime;
pub(crate) mod input;
pub(crate) mod metrics;
pub(crate) mod observation;
pub(crate) mod paint;
mod preedit;
pub(crate) use preedit::{DocumentPreedit, DocumentPreeditEvent};
pub(crate) mod caret_edit;
pub(crate) mod clipboard;
#[cfg(any(test, feature = "__test-support"))]
pub(crate) mod probe;
pub(crate) mod reveal;
pub(crate) mod selection;
pub(crate) mod spell;
pub(crate) mod styled_selection;

pub(crate) mod admission;
use openapp_geo::space::{Local, Point};

/// **The editor core: the caret helpers, one copy.** An editor
/// answers its model, caret slot, paragraph cache and its caret-edit target;
/// the caret's model byte, its line box, its glyph x and arrow navigation are
/// provided here once (were per-editor twins: `caret_model_byte` /
/// `caret_line_box` / `line_box_for_model_byte` on both areas — the latter
/// drifting between an empty-DISPLAY and an empty-MODEL guard, equal by
/// `editor::caret`'s measured leg — `caret_glyph_x` on both fields and
/// `nav_caret` on all four). Every read is untracked.
pub(crate) trait EditorCore<M: openapp_text::TextModel + 'static> {
    /// User mutation policy shared with menu, clipboard and IME adapters.
    fn editor_gate(&self) -> &EditGate;
    /// The bound text model.
    fn editor_model(&self) -> &openapp_text::SharedTextModel<M>;
    /// The caret slot (`None` before the caret is installed).
    fn editor_caret(&self) -> &openapp_signals::Signal<Option<openapp_text::Caret>>;
    /// The last-painted paragraph cache (its display map included).
    fn editor_cache(&self) -> &crate::field_paragraph_cache::FieldParagraphCache;
    /// The editor-ink part (`ink_style`): caret, selection and find inks.
    fn editor_ink(&self) -> &openapp_widget::EditorInkStyle;
    /// The caret-edit target every non-hit-test caret op builds.
    fn edit_target<'a>(&'a self, caret: &'a openapp_text::Caret) -> caret_edit::EditTarget<'a, M>;

    /// Gesture state is shared; anchor/active remain the canonical Caret cells.
    fn selection_model(&self) -> &selection::SelectionModel<usize>;
    fn selection_bounds(&self) -> Option<openapp_geo::space::Rect<openapp_geo::space::Committed>>;
    fn selection_target<'a>(
        &'a self,
        caret: &'a openapp_text::Caret,
    ) -> caret_edit::EditTarget<'a, M> {
        self.edit_target(caret)
    }

    fn extend_to(&self, pos: openapp_geo::space::Point<openapp_geo::space::Committed>) -> bool {
        let guard = self.editor_caret().peek();
        let Some(caret) = guard.as_ref() else {
            return false;
        };
        caret_edit::select_to(&self.selection_target(caret), pos, self.selection_bounds())
    }

    fn select_unit_at(
        &self,
        pos: openapp_geo::space::Point<openapp_geo::space::Committed>,
        granularity: selection::SelectGranularity,
    ) -> bool {
        let guard = self.editor_caret().peek();
        let Some(caret) = guard.as_ref() else {
            return false;
        };
        let Some(origin) = selection::select_granular_at(
            &self.selection_target(caret),
            pos,
            self.selection_bounds(),
            granularity,
        ) else {
            return false;
        };
        self.selection_model().remember_origin(origin);
        true
    }

    fn extend_drag(&self, pos: openapp_geo::space::Point<openapp_geo::space::Committed>) -> bool {
        let state = self.selection_model();
        if !state.left_tolerance(pos) {
            return false;
        }
        let guard = self.editor_caret().peek();
        let Some(caret) = guard.as_ref() else {
            return false;
        };
        let target = self.selection_target(caret);
        if state.granularity() == selection::SelectGranularity::Char {
            return caret_edit::select_to(&target, pos, self.selection_bounds());
        }
        let Some(origin) = state.origin() else {
            return false;
        };
        selection::select_to_granular(
            &target,
            pos,
            self.selection_bounds(),
            state.granularity(),
            origin,
        )
    }

    /// The caret's MODEL byte, `None` without an installed caret (peek: the
    /// preparation subscribes to the caret itself).
    fn caret_model_byte(&self) -> Option<usize> {
        self.caret_placement().map(|(byte, _)| byte)
    }

    /// **The caret's PLACEMENT:** its MODEL byte and which of the
    /// byte's two places it stands at. `None` without an installed caret
    /// (peek, as [`Self::caret_model_byte`]).
    fn caret_placement(&self) -> Option<(usize, openapp_text::Affinity)> {
        let caret_guard = self.editor_caret().peek();
        let placement = caret_guard.as_ref()?.peek_placement();
        Some((
            self.editor_model()
                .borrow_untracked()
                .caret_pos_to_byte(openapp_text::CaretPos(placement.usv))
                .0,
            placement.affinity,
        ))
    }

    /// The visual LINE box `(top, height)` of MODEL `model_byte` standing at
    /// `affinity` (an Upstream byte at a soft wrap stands on the row
    /// above) in paragraph-local coords off `para`, the byte mapped through the
    /// display fold so it indexes the folded paragraph on a real boundary.
    /// `None` for an empty display (exactly an empty model) / an unavailable
    /// line box.
    fn line_box_for_model_byte(
        &self,
        para: &openapp_text::LaidOutParagraph,
        model_byte: usize,
        affinity: openapp_text::Affinity,
    ) -> Option<(f32, f32)> {
        let map = self.editor_cache().display_map(self.editor_model());
        if map.display().is_empty() {
            return None;
        }
        para.line_box_for_byte_at(openapp_text::BytePos(map.to_display(model_byte)), affinity)
    }

    /// The caret's line box (the caret-placement case of
    /// [`Self::line_box_for_model_byte`]); `None` without a caret.
    fn caret_line_box(&self, para: &openapp_text::LaidOutParagraph) -> Option<(f32, f32)> {
        let (model_byte, affinity) = self.caret_placement()?;
        self.line_box_for_model_byte(para, model_byte, affinity)
    }

    /// The caret's x WITHIN `para` (paragraph-local), measured by the SAME
    /// `FieldParagraphCache::caret_x` the drawn caret reads, so the
    /// scroll-to-caret decision and the drawn caret agree. `None` without a
    /// caret.
    fn caret_glyph_x(&self, para: &openapp_text::LaidOutParagraph) -> Option<f32> {
        let (model_byte, affinity) = self.caret_placement()?;
        let map = self.editor_cache().display_map(self.editor_model());
        Some(self.editor_cache().caret_x(
            para,
            openapp_text::BytePos(map.to_display(model_byte)),
            affinity,
        ))
    }

    /// Arrow-key navigation through [`caret_edit::move_caret`] over
    /// [`Self::edit_target`]; `true` when the caret moved (the caller then
    /// damages the caret). `false` without a caret.
    fn nav_caret(&self, dir: caret_edit::NavDir, mods: openapp_platform::Modifiers) -> bool {
        let caret_guard = self.editor_caret().peek();
        let Some(caret) = caret_guard.as_ref() else {
            return false;
        };
        let target = self.edit_target(caret);
        caret_edit::move_caret(&target, dir, mods)
    }
}

/// **The four pull editors' prepared geometry: ONE struct**.
/// Stored as a
/// [`PreparedGeometry<PreparedEditor>`](openapp_widget::PreparedGeometry),
/// written by the editor's geometry preparation through `set_detached` and
/// never bound to a derived source (the preparation shapes through
/// the Cell-keyed paragraph cache and stamps the alignment / scroll / caret
/// state, so a bound derivation would be a re-architecture).
#[derive(Clone)]
pub(crate) struct PreparedEditor {
    /// The resolved content insets (border + padding) the frame reads.
    pub(crate) insets: openapp_geo::ContentInsets,
    /// The editor's resolved cascade for this paint.
    pub(crate) computed: openapp_style::ComputedStyle,
    /// The editor holds the focus.
    pub(crate) focused: bool,
    /// The reserved line box: the caret bar's height (and its fallback).
    pub(crate) caret_height: f32,
    /// There is no text to draw (the placeholder shows).
    pub(crate) empty: bool,
    /// The paragraph the paint draws and every caret / hit query measures.
    pub(crate) para: std::sync::Arc<openapp_text::LaidOutParagraph>,
    /// Where the text's first line draws, before any content scroll (the
    /// scrolled origin is [`Self::content_origin`]).
    pub(crate) origin: Point<Local>,
    /// How far the content is scrolled up (a `max_rows`-capped area's CARD A
    /// scroll; `0.0` for an editor that does not scroll its content).
    pub(crate) content_scroll: f32,
    /// The first line box's top.
    pub(crate) line_top: f32,
    /// The caret bar's width: the theme's `caret_width` this preparation
    /// resolved.
    pub(crate) caret_width: f32,
}

impl PreparedEditor {
    /// The content anchor every ink site draws against: [`Self::origin`]
    /// moved up by the content scroll.
    pub(crate) fn content_origin(&self) -> Point<Local> {
        Point::new(self.origin.x, self.origin.y - self.content_scroll)
    }
}

/// One user-edit gate, including inherited disabled state at the mounted node.
/// Sources stay shared even when a handle precedes builder configuration.
pub(crate) trait EditRetirement {
    fn retire(&self);
}
pub(crate) struct EditGate {
    pub(crate) max_utf8_bytes: std::cell::Cell<Option<usize>>,
    pub(crate) refusal: openapp_signals::Signal<Option<admission::TextInputRefusal>>,
    read_only: std::cell::RefCell<openapp_signals::MaybeSignal<bool>>,
    disabled: std::cell::RefCell<openapp_signals::MaybeSignal<bool>>,
    pub(crate) states: openapp_widget::MountBound<openapp_widget::PseudoBits>,
    observer: std::cell::RefCell<Option<openapp_signals::EffectHandle>>,
}
impl EditGate {
    pub(crate) fn new() -> std::rc::Rc<Self> {
        std::rc::Rc::new(Self {
            max_utf8_bytes: std::cell::Cell::new(None),
            refusal: openapp_signals::Signal::new(None),
            read_only: std::cell::RefCell::new(false.into()),
            disabled: std::cell::RefCell::new(false.into()),
            states: openapp_widget::MountBound::new(),
            observer: std::cell::RefCell::new(None),
        })
    }
    pub(crate) fn set_read_only(&self, source: openapp_signals::MaybeSignal<bool>) {
        *self.read_only.borrow_mut() = source;
    }
    pub(crate) fn set_disabled(&self, source: openapp_signals::MaybeSignal<bool>) {
        *self.disabled.borrow_mut() = source;
    }
    pub(crate) fn disabled_source(&self) -> openapp_signals::MaybeSignal<bool> {
        self.disabled.borrow().clone()
    }
    pub(crate) fn is_read_only(&self) -> bool {
        self.read_only.borrow().get()
    }
    pub(crate) fn permits_input(&self) -> bool {
        !self.disabled.borrow().get()
            && self
                .states
                .get()
                .is_none_or(|bits| bits & openapp_widget::pseudo::DISABLED == 0)
    }
    pub(crate) fn permits_edit(&self) -> bool {
        !self.is_read_only() && self.permits_input()
    }
    pub(crate) fn attach_mounted(self: &std::rc::Rc<Self>, mount: &openapp_widget::MountCtx<'_>) {
        self.attach_mounted_retirement(mount, None);
    }
    pub(crate) fn attach_mounted_retirement(
        self: &std::rc::Rc<Self>,
        mount: &openapp_widget::MountCtx<'_>,
        retirement: Option<std::rc::Rc<dyn EditRetirement>>,
    ) {
        mount.bind(
            &self.states,
            mount
                .arena()
                .pseudo_state_source(mount.widget_id())
                .expect("mounted pseudo source"),
        );
        self.observer.borrow_mut().take();
        let weak = std::rc::Rc::downgrade(self);
        let repaint = mount.repaint_handle();
        let last = std::cell::Cell::new(None);
        let observer = openapp_signals::guarded_root_effect(move || {
            let Some(gate) = weak.upgrade() else {
                return;
            };
            // Severance removes permission-source subscriptions even if an app
            // retains a handle. RepaintHandle also rejects a retired receiver.
            if gate.states.get().is_none() {
                if let Some(retirement) = &retirement {
                    retirement.retire();
                }
                return;
            }
            let permissions = (gate.is_read_only(), gate.permits_input());
            if last.replace(Some(permissions)) != Some(permissions) {
                if (permissions.0 || !permissions.1)
                    && let Some(retirement) = &retirement
                {
                    retirement.retire();
                }
                repaint.accessibility();
            }
        });
        *self.observer.borrow_mut() = Some(observer);
    }
    /// Document-tier user input still shares the same mutation permission.
    /// Navigation, selection and Copy remain available to read-only viewers.
    pub(crate) fn permits_event(
        &self,
        event: &openapp_platform::UiEvent<openapp_geo::space::Committed>,
    ) -> bool {
        if !self.permits_input() {
            return false;
        }
        if self.permits_edit() {
            return true;
        }
        use openapp_platform::{Key, UiEvent};
        match event {
            UiEvent::TextInput { .. }
            | UiEvent::ImeCommit { .. }
            | UiEvent::ImeComposition { .. } => false,
            UiEvent::KeyDown {
                key: Key::Backspace | Key::Delete | Key::Enter | Key::Tab,
                ..
            } => false,
            // U5-3 — Select All and Copy stay available to a read-only viewer;
            // decoded by the one EditCommand table (Exact).
            // Every other command chord (⌘Z, ⌘B, …) stays blocked.
            UiEvent::KeyDown {
                key: key @ Key::Character(_),
                modifiers,
                ..
            } if modifiers.command() => {
                matches!(
                    openapp_platform::EditCommand::from_key(
                        key,
                        *modifiers,
                        caret_edit::nav_platform()
                    ),
                    Some(
                        openapp_platform::EditCommand::SelectAll
                            | openapp_platform::EditCommand::Copy
                    )
                )
            }
            _ => true,
        }
    }
}

pub(crate) type DocumentSlot =
    std::rc::Rc<std::cell::RefCell<Option<std::rc::Weak<dyn caret::EditDocument>>>>;
pub(crate) type ActionsSlot<M> = std::rc::Rc<std::cell::OnceCell<std::rc::Rc<ModelEditor<M>>>>;
type SelectionTransfer<M> = fn(&M, &openapp_text::Caret) -> Option<openapp_text::TextTransfer>;
type StyledPaste<M> = fn(
    &mut openapp_text::SharedTextEdit<'_, M>,
    &openapp_text::TextTransfer,
    std::ops::Range<openapp_text::BytePos>,
    openapp_text::CaretPos,
    bool,
    usize,
) -> Option<openapp_text::BytePos>;
/// Owned edit state shared by the widget, handles and default menu. Geometry is
/// unnecessary for mutation; the canonical model and Caret own the edit range.
pub(crate) struct ModelEditor<M: openapp_text::TextModel + 'static> {
    pub(crate) model: openapp_text::SharedTextModel<M>,
    pub(crate) caret: openapp_signals::Signal<Option<openapp_text::Caret>>,
    pub(crate) cache: std::rc::Rc<crate::field_paragraph_cache::FieldParagraphCache>,
    pub(crate) spell: std::rc::Rc<crate::spell_runner::SpellRunner>,
    pub(crate) document_view: DocumentSlot,
    pub(crate) repaint: std::cell::RefCell<Option<openapp_widget::RepaintHandle>>,
    pub(crate) bound_value: Option<openapp_signals::SignalBinding<String>>,
    pub(crate) edit_revision: Option<openapp_signals::Signal<u64>>,
    pub(crate) gate: std::rc::Rc<EditGate>,
    pub(crate) password: bool,
    pub(crate) single_line: bool,
    pub(crate) max_length: Option<usize>,
    pub(crate) extraction: SelectionTransfer<M>,
    pub(crate) styled_paste: Option<StyledPaste<M>>,
}
/// Normalize and cap every settled user replacement, independent of its input route.
pub(crate) fn user_replacement(
    current: usize,
    removed: usize,
    with: &str,
    single_line: bool,
    max_length: Option<usize>,
) -> String {
    let mut normalized = if single_line {
        with.replace(openapp_text::is_hard_break, "")
    } else {
        with.to_owned()
    };
    if let Some(max) = max_length {
        let limit = max.saturating_sub(current.saturating_sub(removed));
        let bytes = caret_edit::truncate_to_graphemes(&normalized, limit).len();
        normalized.truncate(bytes);
    }
    normalized
}

impl<M: openapp_text::TextModel + 'static> ModelEditor<M> {
    /// Find replacement, its undo checkpoint and editor publication share one
    /// operation for plain and styled fields/areas. The model retains its own
    /// history semantics (including history-less models).
    pub(crate) fn replace_for_find(
        &self,
        range: std::ops::Range<usize>,
        with: &str,
    ) -> Result<usize, openapp_text::TextError> {
        use openapp_text::{BytePos, TextModel};
        self.gate.admit_non_ime(&self.model)?;
        {
            let m = self.model.borrow_untracked();
            if range.start > range.end || range.end > m.len().0 {
                return Err(openapp_text::TextError::InvalidByteRange);
            }
            self.gate
                .admit_bytes(m.len().0, range.end - range.start, with, self.single_line)?;
        }
        let caret_before = self
            .caret
            .peek()
            .as_ref()
            .map(|caret| caret.peek_position())
            .unwrap_or_else(|| {
                self.model
                    .borrow_untracked()
                    .byte_to_caret_pos(BytePos(range.start))
            });
        let result = {
            let mut model = self.model.borrow_mut();
            let text = model.text_slice(BytePos(0)..model.len());
            let Some(removed) = text.get(range.clone()) else {
                return Err(openapp_text::TextError::InvalidByteRange);
            };
            let with = user_replacement(
                caret_edit::grapheme_count(&text),
                caret_edit::grapheme_count(removed),
                with,
                self.single_line,
                self.max_length,
            );
            drop(text);
            model.replace_recording_caret(
                BytePos(range.start)..BytePos(range.end),
                &with,
                caret_before,
            )
        };
        // The model guard has dropped before bound-value/spelling publication.
        if result.is_ok() {
            self.publish();
        }
        result.map(|byte| byte.0)
    }

    pub(crate) fn copy(&self) -> bool {
        clipboard::command(
            self.document_view
                .borrow()
                .as_ref()
                .and_then(std::rc::Weak::upgrade),
            self,
            clipboard::ClipboardCommand::Copy,
        )
    }
    pub(crate) fn cut(&self) -> bool {
        clipboard::command(
            self.document_view
                .borrow()
                .as_ref()
                .and_then(std::rc::Weak::upgrade),
            self,
            clipboard::ClipboardCommand::Cut,
        )
    }
    pub(crate) fn paste(&self) -> bool {
        clipboard::command(
            self.document_view
                .borrow()
                .as_ref()
                .and_then(std::rc::Weak::upgrade),
            self,
            clipboard::ClipboardCommand::Paste,
        )
    }
    pub(crate) fn publish(&self) {
        self.publish_change(true);
    }
    /// Synchronize handle writes without reporting them as user typing.
    pub(crate) fn publish_programmatic(&self) {
        self.publish_change(false);
    }
    fn publish_change(&self, user_edit: bool) {
        if let Some(bound) = &self.bound_value {
            self.model.publication().text_signal().peek().with(|text| {
                if bound.peek() != text {
                    bound.set_if_changed(text.to_owned());
                }
            });
        }
        if user_edit {
            if let Some(revision) = &self.edit_revision {
                revision.update(|v| *v = v.wrapping_add(1));
            }
        }
        self.spell.invalidate();
    }
    pub(crate) fn target<'a>(
        &'a self,
        caret: &'a openapp_text::Caret,
    ) -> caret_edit::EditTarget<'a, M> {
        caret_edit::EditTarget {
            model: &self.model,
            caret,
            paragraph_cache: &self.cache,
            single_line: self.single_line,
            styled: self.styled_paste.is_some(),
            pad_left: 0.0,
            pad_top: 0.0,
        }
    }
}
impl<M: openapp_text::TextModel + 'static> crate::context_menu::TextEditOps for ModelEditor<M> {
    fn can_edit(&self) -> bool {
        self.gate.permits_edit()
    }
    fn copy(&self) {
        let _ = ModelEditor::copy(self);
    }
    fn cut(&self) {
        let _ = ModelEditor::cut(self);
    }
    fn paste(&self) {
        let _ = ModelEditor::paste(self);
    }
    fn select_all(&self) {
        selection::select_all(self.selection_document());
    }
}

/// Editing overlays share one paint home. Hosts supply already-prepared native
/// row geometry; they invoke selection before glyphs and underlines/caret after
/// glyphs, inside their existing continuous/page-fragment clips.
pub(crate) enum EditingLayer<'a> {
    /// An arbitrary span band, such as the active find result.
    Band(
        &'a openapp_text::LaidOutParagraph,
        std::ops::Range<usize>,
        openapp_geo::space::Point<openapp_geo::space::Committed>,
        openapp_paint::Color,
    ),
    Selection(
        &'a openapp_text::LaidOutParagraph,
        std::ops::Range<usize>,
        openapp_geo::space::Point<openapp_geo::space::Committed>,
        openapp_paint::Color,
    ),
    Spelling(
        &'a openapp_text::LaidOutParagraph,
        openapp_geo::space::Point<openapp_geo::space::Committed>,
        &'a [std::ops::Range<usize>],
        openapp_paint::Color,
    ),
    Preedit(
        &'a openapp_text::LaidOutParagraph,
        openapp_geo::space::Point<openapp_geo::space::Committed>,
        std::ops::Range<usize>,
        openapp_paint::Color,
    ),
    Rect(
        openapp_geo::space::Rect<openapp_geo::space::Committed>,
        openapp_paint::Color,
    ),
    PublishedCaret(
        Option<openapp_geo::WidgetId>,
        openapp_geo::space::Rect<openapp_geo::space::Committed>,
        openapp_paint::Color,
    ),
}
pub(crate) fn paint_editing_layers(
    ctx: &mut openapp_widget::PaintCtx<'_>,
    layer: EditingLayer<'_>,
) -> bool {
    match layer {
        EditingLayer::Selection(para, range, origin, color)
        | EditingLayer::Band(para, range, origin, color) => {
            crate::selection_paint::paint_selection_highlight(ctx, para, range, origin, color)
        }
        EditingLayer::Spelling(para, origin, ranges, color) => {
            crate::squiggle::paint_misspelled_squiggles(ctx, para, origin, ranges, color)
        }
        EditingLayer::Preedit(para, origin, range, color) => {
            crate::preedit_underline::paint_preedit_underline(ctx, para, origin, range, color)
        }
        EditingLayer::Rect(rect, color) => ctx
            .painter
            .fill_rect(rect, &openapp_paint::Paint::Solid(color)),
        EditingLayer::PublishedCaret(editor, bounds, color) => {
            return caret_edit::paint_published_caret(ctx, editor, bounds, color)
        }
    }
    true
}

/// The current FindBar band uses the prepared DISPLAY paragraph's selection
/// geometry. Model bytes pass through the same fold as glyphs and selection;
/// a stale range clamps/drops before it reaches paragraph geometry.
pub(crate) fn paint_find_highlight(
    ctx: &mut openapp_widget::PaintCtx<'_>,
    paragraph: &openapp_text::LaidOutParagraph,
    range: Option<core::ops::Range<usize>>,
    map: &openapp_text::DisplayMap,
    origin: openapp_geo::space::Point<openapp_geo::space::Committed>,
    color: openapp_paint::Color,
) {
    let Some(range) = range else {
        return;
    };
    let start = map.to_display(range.start).min(paragraph.text_byte_len());
    let end = map.to_display(range.end).min(paragraph.text_byte_len());
    if start < end {
        paint_editing_layers(
            ctx,
            EditingLayer::Selection(paragraph, start..end, origin, color),
        );
    }
}
