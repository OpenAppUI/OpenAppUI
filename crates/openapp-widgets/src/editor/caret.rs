//! The text editors' one caret view.
//!
//! An editor hands the runtime its caret through ONE door,
//! [`declaration`]: the caret's blink visibility, its widget-local rect (the blink
//! damage sliver, the IME candidate anchor), the selection's bounding rect,
//! the selection's byte range (an IME commit replaces it), and the caret's
//! position reader / writer — all answered by the editor's [`EditDocument`].
//!
//! The four field / area editors (TextField, TextArea, RichTextField,
//! RichTextArea) PULL: their [`PullDocument`] answers at query time from the
//! shared paragraph cache, the model and the caret, through ONE resolver pair
//! ([`caret_local_rect`] / [`selection_local_rect`]). What differs between
//! them is only where their line box sits — the [`CaretFrame`] each editor's
//! frame closure reports (its insets, its alignment offset, its scroll, the
//! theme's caret width its preparation resolved).
//!
//! CodeArea and RichDocArea PUSH: their preparation stamps the
//! caret rect into a Signal the editor owns (its geometry lifetime), and their
//! [`PushDocument`] reads the stamp.
//!
//! **The one caret rule:** an editor paints its caret iff it
//! has the focus, the blink shows it and no selection hides it —
//! [`paints_caret`], empty or not. **The one width:** the theme's
//! `caret_width` ([`openapp_style::defaults::caret_width`]).

use std::ops::Range;
use std::rc::Rc;

use openapp_geo::space::{Local, Point, Rect};
use openapp_signals::Signal;
use openapp_text::{BytePos, Caret, CaretPos, SharedTextModel, TextModel};

use crate::field_paragraph_cache::FieldParagraphCache;
use crate::typography::EditorShape;

/// What an editor answers about its caret — the ONE caret view's questions.
/// Every answer is read at query time.
pub(crate) trait EditDocument {
    fn rows_at(&self, pos: Point<openapp_geo::space::Committed>) -> Option<usize>;
    fn spelling(&self) -> &dyn super::spell::SpellingDocument;
    fn spell_damage(
        &self,
        before: &[openapp_text::MisspelledSpan],
        after: &[openapp_text::MisspelledSpan],
    ) -> Vec<Rect<Local>>;
    /// Native edit face sharing this caret view's canonical model and selection.
    fn clipboard(&self) -> &dyn super::clipboard::ClipboardDocument;
    /// Apply a resolved paste through that document's native history/publication owner.
    fn paste_apply(&self, content: super::clipboard::ClipboardInput) -> bool {
        self.clipboard().clipboard_apply(content)
    }
    /// The runtime's view of the caret over its ONE blink cell (the
    /// cell never leaves the caret / the editor as a writable getter).
    fn caret_view(
        &self,
        local_rect: Rc<dyn Fn() -> Option<Rect<Local>>>,
    ) -> openapp_widget::CaretView;
    /// The caret bar's widget-local rect (the blink sliver / IME anchor).
    fn caret_local_rect(&self) -> Option<Rect<Local>>;
    /// The selection's widget-local bounding rect (`None` when collapsed).
    fn selection_local_rect(&self) -> Option<Rect<Local>>;
    /// The selection's model byte range (`None` when collapsed): an IME
    /// commit replaces it, as plain typing does.
    fn selection_byte_range(&self) -> Option<Range<usize>>;
    /// The caret's position (USV).
    fn position_usv(&self) -> usize;
    /// The caret PLACEMENT Signal the runtime observes (the mount registers
    /// it): the USV offset and its affinity, so an affinity-only move re-fires
    /// the runtime's IME edge.
    fn position_source(&self) -> openapp_signals::ReadSignal<openapp_widget::CaretPlacement>;
    /// Move the caret (USV) — the full `Caret::set_position` (anchor clear +
    /// visible bump).
    fn set_position(&self, usv: usize);
    /// Bind the view's geometry lifetime: a pull document's rect is published
    /// at the framework's preparation boundary
    /// (`CaretView::with_prepared_geometry`); a push document retires its own
    /// stamped Signal with the mount (`CaretView::with_geometry_lifetime`).
    fn geometry_lifetime(&self, view: openapp_widget::CaretView) -> openapp_widget::CaretView;
}

/// **THE one caret rule**: a caret is painted while its
/// editor has the focus, the blink shows it and no (non-degenerate) selection
/// replaces it — and at no other time, whether the editor is empty or not
/// (macOS's rule). Every editor's caret paint asks this.
pub(crate) fn paints_caret(focused: bool, blink_visible: bool, selection_active: bool) -> bool {
    focused && blink_visible && !selection_active
}

/// Build the sole caret declaration from the document installed by the model
/// factory. Both model and non-model mounts use these exact resolvers.
pub(crate) fn declaration(
    doc: Rc<dyn EditDocument>,
) -> (
    openapp_signals::ReadSignal<openapp_widget::CaretPlacement>,
    openapp_widget::CaretView,
) {
    let position = doc.position_source();
    let rect_doc = Rc::clone(&doc);
    let selection_doc = Rc::clone(&doc);
    let range_doc = Rc::clone(&doc);
    let position_doc = Rc::clone(&doc);
    let writer_doc = Rc::clone(&doc);
    let view = doc
        .geometry_lifetime(doc.caret_view(Rc::new(move || rect_doc.caret_local_rect())))
        .with_position_reader(Rc::new(move || position_doc.position_usv()))
        .with_selection_rect(Rc::new(move || selection_doc.selection_local_rect()))
        .with_selection_byte_range(Rc::new(move || range_doc.selection_byte_range()))
        .with_set_position(openapp_widget::SyncWriter::new(move |usv| {
            writer_doc.set_position(usv)
        }));
    (position, view)
}

/// The two document editors share one owned composition observation adapter.
/// Mutation is delivered to the live recipient's existing handle path by the
/// framework; the adapter only retains the document's actual preedit cell.
pub(crate) struct DocumentIme {
    preedit: Box<dyn Fn() -> Option<String>>,
    current: Box<dyn Fn() -> bool>,
    settlement: Box<dyn Fn() -> bool>,
    edit: Box<DocumentEdit>,
}
/// The receiving editor's own IME editing operation, reached from the live
/// recipient the runtime hands the adapter.
pub(crate) type DocumentEdit = dyn Fn(
    &dyn openapp_widget::Widget,
    &mut openapp_widget::EventCtx<'_>,
    openapp_widget::ImeDocumentEdit<'_>,
) -> openapp_widget::ImeEditOutcome;
impl DocumentIme {
    pub(crate) fn new(
        preedit: impl Fn() -> Option<String> + 'static,
        current: impl Fn() -> bool + 'static,
        edit: Box<DocumentEdit>,
    ) -> Self {
        Self {
            preedit: Box::new(preedit),
            current: Box::new(current),
            settlement: Box::new(|| false),
            edit,
        }
    }
}
impl DocumentIme {
    pub(crate) fn with_settlement(mut self, ready: impl Fn() -> bool + 'static) -> Self {
        self.settlement = Box::new(ready);
        self
    }
}
impl openapp_widget::ImeDocumentAdapter for DocumentIme {
    fn preedit(&self) -> Option<String> {
        (self.preedit)()
    }
    fn composition_is_current(&self) -> bool {
        (self.current)()
    }
    fn can_commit_input(&self) -> bool {
        (self.current)() && (self.settlement)()
    }
    fn edit(
        &self,
        recipient: &dyn openapp_widget::Widget,
        ctx: &mut openapp_widget::EventCtx<'_>,
        edit: openapp_widget::ImeDocumentEdit<'_>,
    ) -> openapp_widget::ImeEditOutcome {
        (self.edit)(recipient, ctx, edit)
    }
}

/// The editing operation of the mounted `W` the adapter is installed on (a
/// boxed `W` reads through its box); a recipient of another type (the node
/// was replaced) is [`Missing`](openapp_widget::ImeEditOutcome::Missing).
pub(crate) fn document_edit<W: openapp_widget::Widget>(
    apply: fn(
        &W,
        &mut openapp_widget::EventCtx<'_>,
        openapp_widget::ImeDocumentEdit<'_>,
    ) -> openapp_widget::ImeEditOutcome,
) -> Box<DocumentEdit> {
    fn editor<W: openapp_widget::Widget>(recipient: &dyn openapp_widget::Widget) -> Option<&W> {
        let any = recipient as &dyn std::any::Any;
        any.downcast_ref::<W>().or_else(|| {
            any.downcast_ref::<Box<dyn openapp_widget::Widget>>()
                .and_then(|inner| editor::<W>(inner.as_ref()))
        })
    }
    Box::new(move |recipient, ctx, edit| {
        editor::<W>(recipient).map_or(openapp_widget::ImeEditOutcome::Missing, |widget| {
            apply(widget, ctx, edit)
        })
    })
}

/// Where an editor's line box sits at query time: the widget-local origin the
/// caret sliver and the selection rect are offset by, the caret bar's height
/// (the reserved line box) and its width (the theme's `caret_width` the
/// preparation resolved).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CaretFrame {
    pub(crate) origin: Point<Local>,
    pub(crate) caret_height: f32,
    pub(crate) caret_width: f32,
}

/// **The four pull editors' [`EditDocument`]** — one implementation over the
/// shared paragraph cache, the model and the caret; each editor contributes
/// only its [`CaretFrame`] (`frame`) and its [`EditorShape`].
pub(crate) struct PullDocument<M: TextModel + 'static> {
    pub(crate) actions: Rc<super::ModelEditor<M>>,
    pub(crate) model: SharedTextModel<M>,
    /// The editor's caret slot, read at query time.
    pub(crate) caret: Signal<Option<Caret>>,
    /// The caret mounted (its position reader and blink signal).
    pub(crate) mounted: Caret,
    pub(crate) cache: Rc<FieldParagraphCache>,
    pub(crate) shape: EditorShape,
    pub(crate) bounds: Rc<openapp_widget::GeometryBounds>,
    pub(crate) frame: Box<dyn Fn() -> Option<CaretFrame>>,
}

impl<M: TextModel + 'static> EditDocument for PullDocument<M> {
    fn spell_damage(
        &self,
        before: &[openapp_text::MisspelledSpan],
        after: &[openapp_text::MisspelledSpan],
    ) -> Vec<Rect<Local>> {
        let Some(frame) = (self.frame)() else {
            return Vec::new();
        };
        let Some(para) = self.cache.peek() else {
            return Vec::new();
        };
        let map = self.cache.display_map(&self.model);
        super::spell::paragraph_damage(&para, frame.origin, before, after, |byte| {
            map.to_display(byte)
        })
    }

    fn spelling(&self) -> &dyn super::spell::SpellingDocument {
        self.actions.as_ref()
    }
    fn rows_at(&self, pos: Point<openapp_geo::space::Committed>) -> Option<usize> {
        let frame = (self.frame)()?;
        let para = self.cache.peek()?;
        let byte = crate::correction_menu::hit_test_byte_in(
            pos,
            self.bounds.get(),
            frame.origin.x,
            frame.origin.y,
            &para,
        )?;
        Some(self.cache.display_map(&self.model).to_model(byte))
    }
    fn clipboard(&self) -> &dyn super::clipboard::ClipboardDocument {
        self.actions.as_ref()
    }
    fn caret_view(
        &self,
        local_rect: Rc<dyn Fn() -> Option<Rect<Local>>>,
    ) -> openapp_widget::CaretView {
        self.mounted.caret_view(local_rect)
    }

    fn caret_local_rect(&self) -> Option<Rect<Local>> {
        let frame = (self.frame)()?;
        let guard = self.caret.peek();
        caret_local_rect(&self.cache, &self.model, guard.as_ref()?, frame, self.shape)
    }

    fn selection_local_rect(&self) -> Option<Rect<Local>> {
        let frame = (self.frame)()?;
        let guard = self.caret.peek();
        selection_local_rect(&self.cache, &self.model, guard.as_ref()?, frame.origin)
    }

    fn selection_byte_range(&self) -> Option<Range<usize>> {
        let guard = self.caret.peek();
        let model = self.model.borrow();
        let range = super::caret_edit::selection_byte_range(&*model, guard.as_ref()?)?;
        Some(range.start.0..range.end.0)
    }

    fn position_usv(&self) -> usize {
        self.mounted.peek_position().0
    }

    fn position_source(&self) -> openapp_signals::ReadSignal<openapp_widget::CaretPlacement> {
        // Lane-A closer: the caret's placement (USV + affinity).
        self.mounted.placement_signal()
    }

    fn set_position(&self, usv: usize) {
        if let Some(caret) = self.caret.peek().as_ref() {
            caret.set_position(CaretPos(usv));
        }
    }

    fn geometry_lifetime(&self, view: openapp_widget::CaretView) -> openapp_widget::CaretView {
        view.with_prepared_geometry()
    }
}

/// **A push editor's caret: its offset and the affinity it stands
/// at** (CodeArea's byte, RichDocArea's `DocCaret`, the table cell caret's
/// byte). ONE value in ONE signal per caret, so a writer can never move the
/// offset and leave a stale affinity behind; [`Self::down`] is the one default
/// (`CursorPos::point`'s rule), [`Self::new`] is a placed write (a hit, an
/// arrow, End). Equality is the placement: offset AND affinity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Placed<T> {
    pub(crate) at: T,
    pub(crate) affinity: openapp_text::Affinity,
}

impl<T: Eq> openapp_signals::ReflexiveEq for Placed<T> {}

impl<T> Placed<T> {
    /// `at`, standing downstream — the default every unplaced writer takes.
    pub(crate) fn down(at: T) -> Self {
        Self {
            at,
            affinity: openapp_text::Affinity::Downstream,
        }
    }

    /// `at`, standing at `affinity` (already normalised by the caller against
    /// the painted paragraph).
    pub(crate) fn new(at: T, affinity: openapp_text::Affinity) -> Self {
        Self { at, affinity }
    }
}

/// Finish a push editor's dispatch from its actual before/after placement.
/// Refresh must publish current geometry before runtime damage drains read it.
pub(crate) fn post_dispatch<T: Copy + Ord>(
    ctx: &mut openapp_widget::EventCtx<'_>,
    before: Placed<T>,
    before_anchor: Option<T>,
    after: Placed<T>,
    after_anchor: Option<T>,
    refresh: impl FnOnce(),
) {
    if before == after && before_anchor == after_anchor {
        return;
    }
    refresh();
    ctx.damage_caret();
    let selection = |caret: T, anchor: Option<T>| {
        anchor
            .filter(|anchor| *anchor != caret)
            .map(|anchor| (anchor.min(caret), anchor.max(caret)))
    };
    if selection(before.at, before_anchor) != selection(after.at, after_anchor) {
        ctx.damage_selection();
    }
}

/// Reuse the mount-attributed repaint channel for context-free editor work.
pub(crate) fn repaint(target: &std::cell::RefCell<Option<openapp_widget::RepaintHandle>>) {
    if let Some(target) = target.borrow().as_ref() {
        target.paint();
    }
}

/// **The push editors' [`EditDocument`]** (CodeArea, RichDocArea): the
/// editor's preparation stamps its caret rect into `stamp` — a Signal the
/// editor owns, in the editor's own space `S` (CodeArea `Local`, RichDocArea
/// its content space) — and `caret_rect` / `selection_rect` / `position` read
/// the stamps. The view retires `stamp` with the mount.
///
/// Neither editor registers an IME text model, so the runtime's IME
/// dispatcher returns before it would ask for a selection byte range or move
/// the caret (its `ime_text_model_for` guard): those two answers are `None`
/// and a no-op, as the view's defaults were before this stage.
pub(crate) struct PushDocument<S: 'static> {
    pub(crate) spell_damage: crate::spell_runner::SquiggleDamageMapper,
    pub(crate) spelling: Rc<dyn super::spell::SpellingDocument>,
    pub(crate) rows_at: Box<dyn Fn(Point<openapp_geo::space::Committed>) -> Option<usize>>,
    pub(crate) actions: Rc<dyn super::clipboard::ClipboardDocument>,
    pub(crate) visible: Signal<bool>,
    pub(crate) stamp: Signal<Option<Rect<S>>>,
    pub(crate) caret_rect: Box<dyn Fn() -> Option<Rect<Local>>>,
    pub(crate) selection_rect: Box<dyn Fn() -> Option<Rect<Local>>>,
    /// The caret placement Signal the runtime observes — USV offset, and
    /// the caret's affinity.
    pub(crate) position_source: openapp_signals::ReadSignal<openapp_widget::CaretPlacement>,
    /// The canonical position reader, in USV (lane-A closer — CodeArea: its
    /// caret byte converted through its model; RichDocArea: the
    /// document-global caret USV offset).
    pub(crate) position: Box<dyn Fn() -> usize>,
}

impl<S: 'static> EditDocument for PushDocument<S> {
    fn spell_damage(
        &self,
        before: &[openapp_text::MisspelledSpan],
        after: &[openapp_text::MisspelledSpan],
    ) -> Vec<Rect<Local>> {
        (self.spell_damage)(before, after)
    }
    fn spelling(&self) -> &dyn super::spell::SpellingDocument {
        self.spelling.as_ref()
    }
    fn rows_at(&self, pos: Point<openapp_geo::space::Committed>) -> Option<usize> {
        (self.rows_at)(pos)
    }
    fn clipboard(&self) -> &dyn super::clipboard::ClipboardDocument {
        self.actions.as_ref()
    }
    fn caret_view(
        &self,
        local_rect: Rc<dyn Fn() -> Option<Rect<Local>>>,
    ) -> openapp_widget::CaretView {
        openapp_widget::CaretView::new(self.visible.clone(), local_rect)
    }

    fn caret_local_rect(&self) -> Option<Rect<Local>> {
        (self.caret_rect)()
    }

    fn selection_local_rect(&self) -> Option<Rect<Local>> {
        (self.selection_rect)()
    }

    fn selection_byte_range(&self) -> Option<Range<usize>> {
        None // unreached: no IME text model (see the type's doc).
    }

    fn position_usv(&self) -> usize {
        (self.position)()
    }

    fn position_source(&self) -> openapp_signals::ReadSignal<openapp_widget::CaretPlacement> {
        self.position_source.clone()
    }

    fn set_position(&self, _usv: usize) {
        // unreached: no IME text model (see the type's doc).
    }

    fn geometry_lifetime(&self, view: openapp_widget::CaretView) -> openapp_widget::CaretView {
        view.with_geometry_lifetime(self.stamp.clone())
    }
}

/// **THE caret resolver** of the pull editors: the caret bar's widget-local
/// rect, measured off the SAME cached paragraph the paint drew (the model
/// caret byte mapped through the cache's display map), offset by the editor's
/// [`CaretFrame`]. A [`EditorShape::Block`] editor reads the line box at the
/// caret byte (`line_aware`); a single line spans the frame's caret height.
pub(crate) fn caret_local_rect<M: TextModel + 'static>(
    cache: &FieldParagraphCache,
    model: &SharedTextModel<M>,
    caret: &Caret,
    frame: CaretFrame,
    shape: EditorShape,
) -> Option<Rect<Local>> {
    // w5-141b1: the caret's PLACEMENT — at a direction boundary or a soft
    // wrap the affinity says which of the byte's two places it stands at.
    let placement = caret.peek_placement();
    let model_byte = model
        .borrow()
        .caret_pos_to_byte(openapp_text::CaretPos(placement.usv));
    let caret_byte = BytePos(cache.display_map(model).to_display(model_byte.0));
    crate::field_paragraph_cache::caret_sliver_local_lined(
        cache,
        caret_byte,
        placement.affinity,
        frame.origin.x,
        frame.origin.y,
        frame.caret_width,
        frame.caret_height,
        shape == EditorShape::Block,
    )
}

/// **THE selection resolver** of the pull editors: the selection's bounding
/// rect over the cached paragraph (display-mapped), offset by `origin`;
/// `None` for a collapsed caret.
pub(crate) fn selection_local_rect<M: TextModel + 'static>(
    cache: &FieldParagraphCache,
    model: &SharedTextModel<M>,
    caret: &Caret,
    origin: Point<Local>,
) -> Option<Rect<Local>> {
    let sel = caret.peek_selection()?; // None ⇒ collapsed caret, no highlight.
    let (start, end) = {
        let model = model.borrow();
        (
            model.caret_pos_to_byte(CaretPos(sel.start)).0,
            model.caret_pos_to_byte(CaretPos(sel.end)).0,
        )
    };
    let map = cache.display_map(model);
    let para = cache.peek()?;
    crate::text_field::selection_bbox_local(
        &para,
        map.to_display(start),
        map.to_display(end),
        origin.x,
        origin.y,
    )
}

/// Paint fallback and document geometry use the same prepared frame and cache
/// resolver, including placeholder starts, transforms and caret affinity.
pub(crate) fn prepared_rect<M: TextModel + 'static>(
    cache: &FieldParagraphCache,
    model: &SharedTextModel<M>,
    caret: &Caret,
    prepared: &super::PreparedEditor,
    shape: EditorShape,
) -> Option<Rect<Local>> {
    let mut origin = prepared.content_origin();
    if shape == EditorShape::SingleLine {
        origin.y = prepared.line_top;
    }
    caret_local_rect(
        cache,
        model,
        caret,
        CaretFrame {
            origin,
            caret_height: prepared.caret_height,
            caret_width: prepared.caret_width,
        },
        shape,
    )
}

#[cfg(test)]
mod tests {
    use openapp_style::TextTransform;
    use openapp_text::{DisplayFold, DisplayMap};

    /// **The measured equality leg** behind the one
    /// [`EditorCore::line_box_for_model_byte`](crate::editor::EditorCore::line_box_for_model_byte):
    /// TextArea guarded on an empty DISPLAY, RichTextArea on an empty MODEL. The
    /// two agree iff no fold empties a non-empty model (nor fills an empty
    /// one) — measured over every fold and a corpus of case-expanding,
    /// case-contracting, combining, emoji and caseless text.
    #[test]
    fn the_display_is_empty_exactly_when_the_model_is() {
        let corpus = [
            "",
            "a",
            " ",
            "\n",
            "ß",
            "ﬀ",
            "İ",
            "ǅ",
            "ΣΑΣ",
            "e\u{301}",
            "\u{301}",
            "👍🏽",
            "🇩🇪",
            "中文",
            "\u{200d}",
            "\u{feff}",
            "hello world\nline two",
        ];
        let folds = [
            DisplayFold::Identity,
            DisplayFold::Mask,
            DisplayFold::Case(TextTransform::None),
            DisplayFold::Case(TextTransform::Uppercase),
            DisplayFold::Case(TextTransform::Lowercase),
            DisplayFold::Case(TextTransform::Capitalize),
        ];
        for model in corpus {
            for fold in folds {
                let map = DisplayMap::new(model, fold);
                assert_eq!(
                    map.display().is_empty(),
                    model.is_empty(),
                    "{fold:?} over {model:?}: display {:?}",
                    map.display()
                );
            }
        }
    }
}
