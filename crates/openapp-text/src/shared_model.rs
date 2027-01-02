//! Shared text storage and its single publication boundary.
use crate::{
    BoundaryInsertionStyle, BytePos, CaretPos, StyledTextModel, TextError, TextModel,
    TextPublication, TextRevision,
};
use openapp_signals::{Event, ReadSignal, SignalRuntime};
use std::{
    borrow::Cow,
    cell::{Cell, OnceCell, Ref, RefCell, RefMut},
    ops::{Deref, Range},
    rc::Rc,
};

/// Cache invalidation shape published by [`SharedTextModel`] after a supported text mutation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextChangeKind {
    /// A byte splice against the immediately preceding model state.
    Splice {
        /// Replaced byte range.
        range: Range<usize>,
        /// Inserted byte length.
        inserted_len: usize,
    },
    /// Formatting changed without a known text splice.
    Style,
    /// Provisional composition changed, committed or was cancelled.
    Composition,
    /// Multiple/opaque changes or history restoration require a fresh snapshot.
    Reset,
}
/// One text replacement in both units an editor keeps its caret in, so another
/// view of the same text can keep its caret on its own text.
#[doc(hidden)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaretSplice {
    /// Replaced range and inserted length in bytes.
    pub bytes: (Range<usize>, usize),
    /// Replaced range and inserted length in characters.
    pub chars: (Range<usize>, usize),
}
impl CaretSplice {
    fn new(model: &impl TextModel, range: Range<usize>, text: &str) -> Self {
        let start = model.byte_to_caret_pos(BytePos(range.start)).0;
        let removed = model
            .text_slice(BytePos(range.start)..BytePos(range.end))
            .chars()
            .count();
        Self {
            chars: (start..start + removed, text.chars().count()),
            bytes: (range, text.len()),
        }
    }
    /// The one replacement that turns `old` into `new`, or `None` when they
    /// are equal.
    pub(crate) fn between(old: &str, new: &str) -> Option<Self> {
        if old == new {
            return None;
        }
        let same = |a: &mut dyn Iterator<Item = (char, char)>| -> usize {
            a.take_while(|(a, b)| a == b)
                .map(|(a, _)| a.len_utf8())
                .sum()
        };
        let start = same(&mut old.chars().zip(new.chars()));
        let (old_rest, new_rest) = (&old[start..], &new[start..]);
        let end = same(&mut old_rest.chars().rev().zip(new_rest.chars().rev()));
        let removed = &old_rest[..old_rest.len() - end];
        let inserted = &new_rest[..new_rest.len() - end];
        let first = old[..start].chars().count();
        Some(Self {
            bytes: (start..start + removed.len(), inserted.len()),
            chars: (
                first..first + removed.chars().count(),
                inserted.chars().count(),
            ),
        })
    }
}
/// Where a position is after `range` was replaced by `inserted` units. One past
/// the replacement keeps its text, and one inside it keeps its distance from
/// the start. `follows` picks the side of text inserted exactly at it.
pub(crate) fn offset_through_splice(
    at: usize,
    follows: bool,
    range: &Range<usize>,
    inserted: usize,
) -> usize {
    if at < range.start || (at == range.start && !(range.is_empty() && follows)) {
        at
    } else if at >= range.end {
        at - range.end + range.start + inserted
    } else {
        at.min(range.start + inserted)
    }
}
/// Where a caret and its selection anchor are after another connection replaced
/// `range` by `inserted` units. Text inserted exactly at a caret or a selection
/// edge stays outside it.
#[doc(hidden)]
pub fn caret_through_splice(
    caret: usize,
    anchor: Option<usize>,
    range: &Range<usize>,
    inserted: usize,
) -> (usize, Option<usize>) {
    let first = anchor.is_some_and(|anchor| caret < anchor);
    let after = offset_through_splice(caret, first, range, inserted);
    let anchor = anchor
        .map(|anchor| offset_through_splice(anchor, anchor < caret, range, inserted))
        .filter(|anchor| *anchor != after);
    (after, anchor)
}
/// One model-owned publication occurrence, delivered through [`Event`] during the normal effect phase.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct TextChange {
    /// Monotonic owner revision, independent of the storage's native version.
    pub revision: u64,
    /// Originating connection; zero denotes external model access.
    pub origin: u64,
    /// Cache invalidation shape.
    pub kind: TextChangeKind,
    /// The replacements this change made, in order, for another view's caret.
    #[doc(hidden)]
    pub splices: Vec<CaretSplice>,
    /// The same for a rich document, whose carets live in paragraphs.
    #[doc(hidden)]
    pub moves: crate::DocMoves,
}
struct Inner<M> {
    document_owner: Rc<()>,
    document_saved: OnceCell<openapp_signals::Signal<Option<std::sync::Arc<str>>>>,
    model: RefCell<M>,
    revision: Cell<u64>,
    render: OnceCell<TextRevision>,
    publication: OnceCell<TextPublication>,
    changes: OnceCell<Event<TextChange>>,
    next_origin: Cell<u64>,
    foreign: crate::publication::ForeignRevisions,
    last_change: RefCell<Option<TextChange>>,
    committed_before_composition: RefCell<Option<String>>,
    committed_revision: Cell<u64>,
    committed_snapshot: RefCell<Option<(u64, Rc<str>)>>,
    live_snapshot: RefCell<Option<(u64, Rc<str>)>>,
}
/// An owning shared text model. Clones share storage, revision and observations.
///
/// Mutation guards expose TextModel/StyledTextModel operations, but deliberately
/// provide no DerefMut to the backing storage. Mutations publish after releasing
/// the storage borrow. Pure unobserved use allocates no signal nodes.
///
/// Inherent mutations cannot bypass the managed boundary:
/// ```compile_fail
/// use openapp_text::SharedTextModel;
/// let model = SharedTextModel::new(String::new());
/// model.borrow_mut().push_str("bypassed");
/// ```
pub struct SharedTextModel<M: TextModel> {
    inner: Rc<Inner<M>>,
    origin: u64,
    observations: Rc<OnceCell<crate::TextObservations>>,
}
impl<M: TextModel> Clone for SharedTextModel<M> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
            origin: self.origin,
            observations: Rc::clone(&self.observations),
        }
    }
}
impl<M: TextModel> SharedTextModel<M> {
    /// Take ownership before starting composition so committed observations have
    /// an unambiguous initial state.
    pub fn new(model: M) -> Self {
        Self {
            inner: Rc::new(Inner {
                document_owner: Rc::new(()),
                document_saved: OnceCell::new(),
                model: RefCell::new(model),
                revision: Cell::new(0),
                render: OnceCell::new(),
                publication: OnceCell::new(),
                changes: OnceCell::new(),
                next_origin: Cell::new(1),
                foreign: Default::default(),
                last_change: RefCell::new(None),
                committed_before_composition: RefCell::new(None),
                committed_revision: Cell::new(0),
                committed_snapshot: RefCell::new(None),
                live_snapshot: RefCell::new(None),
            }),
            origin: 0,
            observations: Rc::new(OnceCell::new()),
        }
    }
    /// Read storage and track the owner revision when dependency tracking is active.
    pub fn borrow(&self) -> Ref<'_, M> {
        if SignalRuntime::is_read_tracking() {
            let _ = self.revision_signal().get();
        }
        self.borrow_untracked()
    }
    pub(crate) fn try_document_borrow(&self) -> Result<Ref<'_, M>, std::cell::BorrowError> {
        if SignalRuntime::is_read_tracking() {
            let _ = self.revision_signal().get();
        }
        self.inner.model.try_borrow()
    }
    /// Read storage without subscribing; for caches that track their own damage.
    pub fn borrow_untracked(&self) -> Ref<'_, M> {
        self.inner.model.borrow()
    }
    /// Whether this actual shared storage can take its normal input writer now.
    /// This grants no persistent authority and mutates no source or publication.
    pub fn input_is_writable(&self) -> bool {
        self.inner.model.try_borrow_mut().is_ok()
    }
    /// Mutate through the model contract. Publication occurs when the guard drops.
    pub fn borrow_mut(&self) -> SharedTextEdit<'_, M> {
        SharedTextEdit {
            model: Some(self.inner.model.borrow_mut()),
            owner: self,
            pending: None,
            text_changed: false,
            splices: Vec::new(),
        }
    }
    /// Whether a view besides this connection may hold a caret in the text.
    fn has_other_views(&self) -> bool {
        self.inner.next_origin.get() > if self.origin == 0 { 1 } else { 2 }
    }
    /// Run a group of supported mutations with one publication after the borrow ends.
    pub fn edit<R>(&self, f: impl FnOnce(&mut SharedTextEdit<'_, M>) -> R) -> R {
        f(&mut self.borrow_mut())
    }
    /// Replace a byte range through the owning mutation boundary.
    pub fn replace(&self, range: Range<BytePos>, text: &str) -> Result<BytePos, TextError> {
        self.borrow_mut().replace(range, text)
    }
    /// Replace the entire storage value while retaining this owner's observers.
    pub fn replace_model(&self, model: M) {
        let splice = self
            .has_other_views()
            .then(|| CaretSplice::between(&self.borrow_untracked().full_text(), &model.full_text()))
            .flatten();
        *self.inner.model.borrow_mut() = model;
        self.publish(TextChangeKind::Reset, true, splice.into_iter().collect());
    }
    /// Perform an opaque storage-specific edit. It conservatively publishes Reset
    /// even when native versions repeat; ordinary edits should use borrow_mut.
    ///
    /// # Panics
    ///
    /// If the model is already borrowed (see [`Self::borrow_mut`]).
    pub fn edit_storage<R>(&self, f: impl FnOnce(&mut M) -> R) -> R {
        let mut edit = self.borrow_mut();
        let before = edit.text_before_restore();
        edit.pending = Some(TextChangeKind::Reset);
        edit.text_changed = true;
        let result = f(edit.model.as_deref_mut().expect("live mutation guard"));
        edit.record_restore(before.as_deref());
        result
    }
    /// A weak reader for subscriptions that must not retain their own publisher.
    #[doc(hidden)]
    pub fn weak_reader(&self) -> impl Fn() -> Option<Self> + use<M> {
        let inner = Rc::downgrade(&self.inner);
        let origin = self.origin;
        move || {
            inner.upgrade().map(|inner| Self {
                inner,
                origin,
                observations: Rc::new(OnceCell::new()),
            })
        }
    }
    /// Return a connection for an independent view, retaining the same owner.
    ///
    /// # Panics
    ///
    /// If the connection-id counter is exhausted.
    #[doc(hidden)]
    pub fn bind_view(&self) -> Self {
        let origin = self.inner.next_origin.get();
        self.inner.next_origin.set(
            origin
                .checked_add(1)
                .expect("text connection ids exhausted"),
        );
        Self {
            inner: self.inner.clone(),
            origin,
            observations: Rc::new(OnceCell::new()),
        }
    }
    /// Return an external mutation handle, independent of a view's local edit path.
    pub fn external_handle(&self) -> Self {
        Self {
            inner: self.inner.clone(),
            origin: 0,
            observations: Rc::new(OnceCell::new()),
        }
    }
    /// The connection id used to distinguish local narrow edits from other writers.
    #[doc(hidden)]
    pub fn origin(&self) -> u64 {
        self.origin
    }
    /// Whether two connections share the same authoritative storage.
    pub fn ptr_eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.inner, &other.inner)
    }
    fn render(&self) -> TextRevision {
        self.inner
            .render
            .get_or_init(|| TextRevision::new(self.inner.revision.get()))
            .clone()
    }
    /// Model-owned render revision; includes composition and formatting changes.
    pub fn revision_signal(&self) -> ReadSignal<u64> {
        self.render().revision_signal()
    }
    /// Current owner revision without attaching a dependency or allocating a signal.
    pub fn revision(&self) -> u64 {
        self.inner.revision.get()
    }
    /// Committed text observations, created only when requested by a consumer.
    pub fn publication(&self) -> crate::TextObservations
    where
        M: 'static,
    {
        let publication = self
            .inner
            .publication
            .get_or_init(|| {
                let read = self.weak_reader();
                let length = self
                    .inner
                    .committed_before_composition
                    .borrow()
                    .as_ref()
                    .map_or_else(|| self.borrow_untracked().len().0, String::len);
                TextPublication::with_reader(
                    self.borrow_untracked().version(),
                    self.inner.committed_revision.get(),
                    length,
                    self.render(),
                    Rc::new(move |revision| {
                        let model = read().expect("text observations retain their model owner");
                        crate::TextView::new(
                            Rc::new(ModelTextSource {
                                model,
                                committed: true,
                            }),
                            revision,
                        )
                    }),
                )
            })
            .clone();
        self.observations
            .get_or_init(|| crate::TextObservations {
                publication,
                _owner: self.inner.clone(),
                text: Rc::new(OnceCell::new()),
            })
            .clone()
    }
    pub(crate) fn document_save_owner(
        &self,
    ) -> (Rc<()>, openapp_signals::Signal<Option<std::sync::Arc<str>>>) {
        let saved = self.inner.document_saved.get_or_init(|| {
            openapp_signals::Signal::new(Some(std::sync::Arc::from(
                self.borrow_untracked().full_text().as_ref(),
            )))
        });
        (self.inner.document_owner.clone(), saved.clone())
    }
    /// Borrow the live buffer, including provisional composition, without copying.
    pub fn text_view(&self) -> crate::TextView
    where
        M: 'static,
    {
        crate::TextView::new(
            Rc::new(ModelTextSource {
                model: Self {
                    inner: Rc::clone(&self.inner),
                    origin: self.origin,
                    observations: Rc::new(OnceCell::new()),
                },
                committed: false,
            }),
            self.revision(),
        )
    }
    /// Current committed text; provisional composition is excluded.
    pub fn text_signal(&self) -> ReadSignal<crate::TextView>
    where
        M: 'static,
    {
        self.publication().text_signal()
    }
    /// Last committed byte length.
    pub fn length_signal(&self) -> ReadSignal<usize>
    where
        M: 'static,
    {
        self.publication().length_signal()
    }
    /// Read-only revision of edits made by other connections. Precise-damage
    /// views subscribe paint here while local edits retain their narrow damage.
    #[doc(hidden)]
    pub fn foreign_revision_signal(&self) -> ReadSignal<u64> {
        self.inner.foreign.observe(self.origin, self.revision())
    }
    /// Edit occurrences, delivered through the signal runtime's effect phase.
    pub fn changes(&self) -> Event<TextChange> {
        self.inner.changes.get_or_init(Event::new).clone()
    }
    /// Exact last edit when the caller is one revision behind; otherwise a reset.
    /// Retained cache metadata makes reads coherent even before Event delivery.
    pub fn change_since(&self, revision: u64) -> Option<TextChangeKind> {
        if revision == self.revision() {
            return None;
        }
        Some(
            self.inner
                .last_change
                .borrow()
                .as_ref()
                .filter(|change| change.revision == revision.wrapping_add(1))
                .map_or(TextChangeKind::Reset, |change| change.kind.clone()),
        )
    }
    fn publish(&self, kind: TextChangeKind, text_changed: bool, splices: Vec<CaretSplice>) {
        let revision = self.inner.revision.get().wrapping_add(1);
        self.inner.revision.set(revision);
        self.inner.foreign.publish(self.origin, revision);
        let committed = self.borrow_untracked().composition_range().is_none();
        if committed {
            self.inner.committed_before_composition.borrow_mut().take();
        }
        if committed && text_changed {
            self.inner.committed_revision.set(revision);
        }
        if let Some(publication) = self.inner.publication.get() {
            publication.publish_owned_revision(
                self.borrow_untracked().version(),
                self.inner.committed_revision.get(),
                self.borrow_untracked().len().0,
                committed && text_changed,
            );
        }
        if let Some(render) = self.inner.render.get() {
            render.publish(revision);
        }
        let change = TextChange {
            revision,
            origin: self.origin,
            kind,
            splices,
            moves: crate::DocMoves::default(),
        };
        *self.inner.last_change.borrow_mut() = Some(change.clone());
        if let Some(changes) = self.inner.changes.get() {
            changes.fire(change);
        }
    }
}
/// Exclusive supported-mutation access to a SharedTextModel.
/// Read-only dereferencing supports storage inspection; mutable dereferencing is
/// intentionally unavailable so inherent storage writes cannot bypass publication.
pub struct SharedTextEdit<'a, M: TextModel> {
    model: Option<RefMut<'a, M>>,
    owner: &'a SharedTextModel<M>,
    pending: Option<TextChangeKind>,
    text_changed: bool,
    splices: Vec<CaretSplice>,
}
impl<M: TextModel> Deref for SharedTextEdit<'_, M> {
    type Target = M;
    fn deref(&self) -> &M {
        self.model.as_deref().expect("live mutation guard")
    }
}
impl<M: TextModel> Drop for SharedTextEdit<'_, M> {
    fn drop(&mut self) {
        drop(self.model.take());
        if let Some(change) = self.pending.take() {
            let splices = std::mem::take(&mut self.splices);
            self.owner.publish(change, self.text_changed, splices);
        }
    }
}
impl<M: TextModel> SharedTextEdit<'_, M> {
    // Opaque undo/redo may alter styling only. With a text consumer, retain
    // the previous revision's shared snapshot once and compare after history.
    // Without one, history never materializes a buffer for publication.
    fn observed_text_before_history(&self) -> Option<Rc<str>> {
        if !self
            .owner
            .inner
            .publication
            .get()
            .is_some_and(TextPublication::has_text_reader)
        {
            return None;
        }
        let revision = self.owner.inner.committed_revision.get();
        let mut cache = self.owner.inner.committed_snapshot.borrow_mut();
        if cache.as_ref().is_none_or(|(seen, _)| *seen != revision) {
            *cache = Some((revision, Rc::from(self.full_text().as_ref())));
        }
        Some(Rc::clone(
            &cache.as_ref().expect("previous committed snapshot").1,
        ))
    }

    fn text_splice_changed(&self, range: &Range<BytePos>, text: &str) -> bool {
        // A gap/rope full_text can materialize the entire buffer for a one-byte
        // edit. Without a committed-text reader, publish metadata only. Native
        // edits validate malformed ranges; record the change only on success.
        if !self
            .owner
            .inner
            .publication
            .get()
            .is_some_and(TextPublication::has_text_reader)
        {
            return true;
        }
        self.full_text()
            .get(range.start.0..range.end.0)
            .is_some_and(|old| old != text)
    }
    /// A replacement about to run, when a view other than the writer may have a
    /// caret to move. `None` for a range the model is going to refuse.
    fn caret_splice(&self, range: &Range<usize>, text: &str) -> Option<CaretSplice> {
        let model = self.deref();
        (self.owner.has_other_views() && model.full_text().get(range.clone()).is_some())
            .then(|| CaretSplice::new(model, range.clone(), text))
    }
    /// The text before an operation that reports no range of its own.
    fn text_before_restore(&self) -> Option<String> {
        self.owner
            .has_other_views()
            .then(|| self.full_text().into_owned())
    }
    fn record_restore(&mut self, before: Option<&str>) {
        if let Some(before) = before {
            let splice = CaretSplice::between(before, &self.full_text());
            self.splices.extend(splice);
        }
    }
    fn storage(&mut self) -> &mut M {
        self.model.as_deref_mut().expect("live mutation guard")
    }
    fn record(&mut self, change: TextChangeKind) {
        self.pending = Some(if self.pending.is_some() {
            TextChangeKind::Reset
        } else {
            change
        });
    }
}
impl<M: TextModel> TextModel for SharedTextEdit<'_, M> {
    fn len(&self) -> BytePos {
        self.deref().len()
    }
    fn text_slice(&self, range: Range<BytePos>) -> Cow<'_, str> {
        self.deref().text_slice(range)
    }
    fn full_text(&self) -> Cow<'_, str> {
        self.deref().full_text()
    }
    fn version(&self) -> u64 {
        self.deref().version()
    }
    fn prev_boundary(&self, pos: BytePos) -> BytePos {
        self.deref().prev_boundary(pos)
    }
    fn next_boundary(&self, pos: BytePos) -> BytePos {
        self.deref().next_boundary(pos)
    }
    fn caret_pos_to_byte(&self, pos: CaretPos) -> BytePos {
        self.deref().caret_pos_to_byte(pos)
    }
    fn byte_to_caret_pos(&self, pos: BytePos) -> CaretPos {
        self.deref().byte_to_caret_pos(pos)
    }
    fn composition_range(&self) -> Option<Range<usize>> {
        self.deref().composition_range()
    }
    fn replace(&mut self, range: Range<BytePos>, text: &str) -> Result<BytePos, TextError> {
        let changed = self.text_splice_changed(&range, text);
        let splice = self.caret_splice(&(range.start.0..range.end.0), text);
        let result = self.storage().replace(range.clone(), text);
        if result.is_ok() {
            self.splices.extend(splice);
            self.text_changed |= changed;
            self.record(TextChangeKind::Splice {
                range: range.start.0..range.end.0,
                inserted_len: text.len(),
            });
        }
        result
    }
    fn replace_recording_caret(
        &mut self,
        range: Range<BytePos>,
        text: &str,
        caret: CaretPos,
    ) -> Result<BytePos, TextError> {
        let changed = self.text_splice_changed(&range, text);
        let splice = self.caret_splice(&(range.start.0..range.end.0), text);
        let result = self
            .storage()
            .replace_recording_caret(range.clone(), text, caret);
        if result.is_ok() {
            self.splices.extend(splice);
            self.text_changed |= changed;
            self.record(TextChangeKind::Splice {
                range: range.start.0..range.end.0,
                inserted_len: text.len(),
            });
        }
        result
    }
    fn can_set_composition(&self, range: &Range<usize>, text: &str) -> bool {
        self.deref().can_set_composition(range, text)
    }

    fn set_composition(&mut self, range: Range<usize>, text: &str) {
        if self.composition_range().is_none() {
            *self.owner.inner.committed_before_composition.borrow_mut() =
                Some(self.full_text().into_owned());
        }
        let before = self.text_before_restore();
        let marked = before.as_ref().map(|before| {
            crate::composition_range::replacement(
                self.composition_range(),
                range.clone(),
                before.len(),
                |byte| before.is_char_boundary(byte),
            )
        });
        let splice = marked.and_then(|marked| self.caret_splice(&marked, text));
        self.storage().set_composition(range, text);
        self.splices.extend(splice);
        self.record(TextChangeKind::Composition);
    }
    fn commit_composition(&mut self) {
        let active = self.composition_range().is_some();
        let changed = active
            && self
                .owner
                .inner
                .committed_before_composition
                .borrow()
                .as_ref()
                .is_some_and(|before| before.as_str() != self.full_text().as_ref());
        self.storage().commit_composition();
        if active {
            self.text_changed |= changed;
            self.record(TextChangeKind::Composition);
        }
    }
    fn abort_composition(&mut self) {
        let active = self.composition_range().is_some();
        let before = active.then(|| self.text_before_restore()).flatten();
        self.storage().abort_composition();
        if active {
            self.record_restore(before.as_deref());
            self.text_changed |= self
                .owner
                .inner
                .committed_before_composition
                .borrow()
                .as_ref()
                .is_some_and(|before| before.as_str() != self.full_text().as_ref());
            self.record(TextChangeKind::Composition);
        }
    }
    fn set_typing_edit(&mut self, typing: bool) -> bool {
        self.storage().set_typing_edit(typing)
    }
    fn break_typing_run(&mut self) {
        self.storage().break_typing_run();
    }
    fn try_begin_transaction(&mut self) -> bool {
        self.storage().try_begin_transaction()
    }
    fn try_commit_transaction(&mut self) -> bool {
        self.storage().try_commit_transaction()
    }
    fn restored_splices(&self, undone: bool) -> Vec<(Range<usize>, usize)> {
        self.deref().restored_splices(undone)
    }
    fn try_undo(&mut self) -> Option<CaretPos> {
        let before = self.observed_text_before_history();
        let old = self.text_before_restore();
        let result = self.storage().try_undo();
        if result.is_some() {
            self.record_restore(old.as_deref());
            self.text_changed |= before
                .as_ref()
                .is_none_or(|before| before.as_ref() != self.full_text().as_ref());
            self.record(TextChangeKind::Reset);
        }
        result
    }
    fn try_redo(&mut self) -> Option<CaretPos> {
        let before = self.observed_text_before_history();
        let old = self.text_before_restore();
        let result = self.storage().try_redo();
        if result.is_some() {
            self.record_restore(old.as_deref());
            self.text_changed |= before
                .as_ref()
                .is_none_or(|before| before.as_ref() != self.full_text().as_ref());
            self.record(TextChangeKind::Reset);
        }
        result
    }
}
impl<M: StyledTextModel> StyledTextModel for SharedTextEdit<'_, M> {
    type Style = M::Style;
    fn runs_in(
        &self,
        range: Range<BytePos>,
    ) -> Box<dyn Iterator<Item = (Range<BytePos>, &Self::Style)> + '_> {
        self.deref().runs_in(range)
    }
    fn style_at(&self, pos: BytePos) -> &Self::Style {
        self.deref().style_at(pos)
    }
    fn boundary_insertion_style(&self, pos: BytePos, mode: BoundaryInsertionStyle) -> Self::Style {
        self.deref().boundary_insertion_style(pos, mode)
    }
    fn replace_styled(&mut self, range: Range<BytePos>, text: &str, style: Self::Style) -> BytePos {
        let changed = self.text_splice_changed(&range, text);
        let splice = self.caret_splice(&(range.start.0..range.end.0), text);
        let result = self.storage().replace_styled(range.clone(), text, style);
        self.splices.extend(splice);
        self.text_changed |= changed;
        self.record(TextChangeKind::Splice {
            range: range.start.0..range.end.0,
            inserted_len: text.len(),
        });
        result
    }
    fn set_style(&mut self, range: Range<BytePos>, style: Self::Style) {
        let before = self.version();
        self.storage().set_style(range, style);
        if self.version() != before {
            self.record(TextChangeKind::Style);
        }
    }
}

struct ModelTextSource<M: TextModel> {
    model: SharedTextModel<M>,
    committed: bool,
}
impl<M: TextModel + 'static> crate::publication::TextSource for ModelTextSource<M> {
    fn with_text(&self, read: &mut dyn FnMut(&str)) {
        if self.committed {
            let committed = self.model.inner.committed_before_composition.borrow();
            if let Some(text) = committed.as_ref() {
                read(text);
                return;
            }
        }
        let model = self.model.borrow_untracked();
        let text = model.full_text();
        read(&text);
    }
    fn snapshot(&self) -> Rc<str> {
        let revision = if self.committed {
            self.model.inner.committed_revision.get()
        } else {
            self.model.revision()
        };
        let cache = if self.committed {
            &self.model.inner.committed_snapshot
        } else {
            &self.model.inner.live_snapshot
        };
        let mut cache = cache.borrow_mut();
        if cache.as_ref().is_none_or(|(seen, _)| *seen != revision) {
            let mut snapshot = None;
            self.with_text(&mut |text| snapshot = Some(Rc::from(text)));
            *cache = Some((revision, snapshot.expect("one authoritative slice")));
        }
        Rc::clone(&cache.as_ref().expect("snapshot installed").1)
    }
    fn identity(&self) -> usize {
        Rc::as_ptr(&self.model.inner) as usize
    }
}
