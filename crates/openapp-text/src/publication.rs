//! Signal publication at a shared editor/model binding's edit boundary.
//!
//! Storage stays authoritative. These channels publish invalidation and the last
//! committed text, which intentionally differs from the live buffer during IME
//! composition. They never flush signals or choose a damage region.

use crate::TextModel;
use openapp_signals::{ReadSignal, Signal};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

/// Shared revision channel for an editor's model binding.
///
/// Clones share the channel. Read it under the consumer's normal dependency
/// context; editors owning precise damage may peek it for cache keys instead.
/// There is no full-document snapshot or allocation proportional to text size.
#[derive(Clone)]
pub struct TextRevision(Signal<u64>);

impl TextRevision {
    /// Seed a revision channel from the bound model.
    pub fn new(revision: u64) -> Self {
        Self(Signal::new(revision))
    }

    /// Publish an authoritative model revision, suppressing unchanged writes.
    pub fn publish(&self, revision: u64) {
        self.0.set_if_changed(revision);
    }

    /// Invalidate a binding whose edit or presentation change has no model
    /// revision (for example an external edit notification or a cache reset).
    /// This is deliberately separate from publishing an unchanged model.
    pub fn invalidate(&self) {
        self.0
            .update(|revision| *revision = revision.wrapping_add(1));
    }

    /// Read-only observation of the publication channel.
    pub fn revision_signal(&self) -> ReadSignal<u64> {
        self.0.read_only()
    }
}

/// A borrowed text view. Cloning this handle never copies its buffer. `with`
/// lends the current authoritative text for the callback; use `snapshot` for a
/// retained immutable value. The publication stamp compares revisions.
#[derive(Clone)]
pub struct TextView {
    source: Rc<dyn TextSource>,
    revision: u64,
}
pub(crate) trait TextSource {
    fn with_text(&self, read: &mut dyn FnMut(&str));
    fn snapshot(&self) -> Rc<str>;
    fn identity(&self) -> usize;
}
impl TextView {
    pub(crate) fn new(source: Rc<dyn TextSource>, revision: u64) -> Self {
        Self { source, revision }
    }
    /// Borrow the live/committed slice selected by this view, without copying it.
    ///
    /// # Panics
    ///
    /// If the view's text source does not call back exactly once with one slice.
    pub fn with<R>(&self, read: impl FnOnce(&str) -> R) -> R {
        let mut read = Some(read);
        let mut result = None;
        self.source.with_text(&mut |text| {
            result = Some(read.take().expect("one text slice")(text));
        });
        result.expect("text source supplies one slice")
    }
    /// Retain an immutable snapshot, shared by all readers at this revision.
    /// Materialized only on this explicit owned read, once per source revision.
    pub fn snapshot(&self) -> Rc<str> {
        self.source.snapshot()
    }
    /// Current byte length, read by borrowing the authoritative slice.
    pub fn len(&self) -> usize {
        self.with(str::len)
    }
    /// Whether the authoritative slice is empty.
    pub fn is_empty(&self) -> bool {
        self.with(str::is_empty)
    }
}
/// An owned snapshot as a view: what a read that has no shared model behind it
/// (a selection's extracted text) hands out, in the same shape as a model's
/// borrowed text.
impl From<String> for TextView {
    fn from(text: String) -> Self {
        Self::new(
            Rc::new(OwnedText {
                text: RefCell::new(text),
                revision: Cell::new(0),
                snapshot: RefCell::new(None),
            }),
            0,
        )
    }
}
impl PartialEq for TextView {
    fn eq(&self, other: &Self) -> bool {
        self.source.identity() == other.source.identity() && self.revision == other.revision
    }
}
impl Eq for TextView {}
impl openapp_signals::ReflexiveEq for TextView {}
impl PartialEq<str> for TextView {
    fn eq(&self, other: &str) -> bool {
        self.with(|text| text == other)
    }
}
impl PartialEq<&str> for TextView {
    fn eq(&self, other: &&str) -> bool {
        self.with(|text| text == *other)
    }
}
impl PartialEq<String> for TextView {
    fn eq(&self, other: &String) -> bool {
        self.with(|text| text == other)
    }
}
impl PartialEq<TextView> for String {
    fn eq(&self, other: &TextView) -> bool {
        other == self
    }
}
impl PartialEq<TextView> for &str {
    fn eq(&self, other: &TextView) -> bool {
        other == self
    }
}
impl std::fmt::Debug for TextView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.with(|text| std::fmt::Debug::fmt(text, f))
    }
}
impl std::fmt::Display for TextView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.with(|text| f.write_str(text))
    }
}

/// Committed text observations and one render stamp. Shared model publications
/// carry only metadata and a weak text signal; the view retains its actual owner.
#[derive(Clone)]
pub struct TextPublication(Rc<PublicationState>);
struct PublicationState {
    model_revision: Cell<u64>,
    committed_revision: Cell<u64>,
    revision: TextRevision,
    text: RefCell<Option<openapp_signals::WeakSignal<TextView>>>,
    length: Signal<usize>,
    view: Rc<dyn Fn(u64) -> TextView>,
    owned: Option<Rc<OwnedText>>,
}
struct OwnedText {
    text: RefCell<String>,
    revision: Cell<u64>,
    snapshot: RefCell<Option<(u64, Rc<str>)>>,
}
impl TextSource for OwnedText {
    fn with_text(&self, read: &mut dyn FnMut(&str)) {
        read(&self.text.borrow());
    }
    fn snapshot(&self) -> Rc<str> {
        let revision = self.revision.get();
        let mut cache = self.snapshot.borrow_mut();
        if cache.as_ref().is_none_or(|(seen, _)| *seen != revision) {
            *cache = Some((revision, Rc::from(self.text.borrow().as_str())));
        }
        Rc::clone(&cache.as_ref().expect("snapshot installed").1)
    }
    fn identity(&self) -> usize {
        self as *const Self as usize
    }
}
impl TextPublication {
    /// Explicit snapshot adapter for callers without a shared model owner.
    /// The supplied String is its authoritative storage; `publish` copies an
    /// explicit replacement only when that storage differs from the model.
    pub fn new(revision: u64, text: String) -> Self {
        let length = text.len();
        let source = Rc::new(OwnedText {
            text: RefCell::new(text),
            revision: Cell::new(0),
            snapshot: RefCell::new(None),
        });
        let view_source = Rc::clone(&source);
        Self::from_parts(
            revision,
            0,
            length,
            TextRevision::new(0),
            Rc::new(move |revision| TextView::new(view_source.clone(), revision)),
            Some(source),
        )
    }
    fn from_parts(
        model_revision: u64,
        committed_revision: u64,
        length: usize,
        revision: TextRevision,
        view: Rc<dyn Fn(u64) -> TextView>,
        owned: Option<Rc<OwnedText>>,
    ) -> Self {
        Self(Rc::new(PublicationState {
            model_revision: Cell::new(model_revision),
            committed_revision: Cell::new(committed_revision),
            revision,
            text: RefCell::new(None),
            length: Signal::new(length),
            view,
            owned,
        }))
    }
    pub(crate) fn with_reader(
        model_revision: u64,
        committed_revision: u64,
        length: usize,
        render: TextRevision,
        view: Rc<dyn Fn(u64) -> TextView>,
    ) -> Self {
        Self::from_parts(
            model_revision,
            committed_revision,
            length,
            render,
            view,
            None,
        )
    }
    /// Render-only publication includes provisional composition and formatting.
    pub fn publish_render(&self, revision: u64) {
        self.0.model_revision.set(revision);
        self.0.revision.invalidate();
    }
    /// Update an explicit snapshot adapter; shared owners publish revisions.
    ///
    /// # Panics
    ///
    /// On the publication of a shared model, which is read-only (shared owners publish their own revisions).
    pub fn publish<M: TextModel + ?Sized>(&self, model: &M) -> bool {
        let revision = model.version();
        if model.composition_range().is_some() {
            self.publish_render(revision);
            return false;
        }
        let owned = self
            .0
            .owned
            .as_ref()
            .expect("shared model publication is read-only");
        let text = model.full_text();
        let changed = owned.text.borrow().as_str() != text.as_ref();
        let revision_changed = self.0.model_revision.replace(revision) != revision;
        if changed {
            *owned.text.borrow_mut() = text.into_owned();
            let stamp = owned.revision.get().wrapping_add(1);
            owned.revision.set(stamp);
            self.publish_owned_revision(revision, stamp, owned.text.borrow().len(), true);
        }
        if changed || revision_changed {
            self.0.revision.invalidate();
        }
        changed
    }
    pub(crate) fn has_text_reader(&self) -> bool {
        self.0
            .text
            .borrow()
            .as_ref()
            .and_then(openapp_signals::WeakSignal::upgrade)
            .is_some()
    }
    pub(crate) fn publish_owned_revision(
        &self,
        model_revision: u64,
        committed_revision: u64,
        length: usize,
        changed: bool,
    ) {
        self.0.model_revision.set(model_revision);
        if !changed {
            return;
        }
        self.0.committed_revision.set(committed_revision);
        self.0.length.set_if_changed(length);
        let signal = self
            .0
            .text
            .borrow()
            .as_ref()
            .and_then(openapp_signals::WeakSignal::upgrade);
        if let Some(signal) = signal {
            signal.set_if_changed((self.0.view)(committed_revision));
        }
    }
    /// Render invalidation, including preedit and styling.
    pub fn render_revision_signal(&self) -> ReadSignal<u64> {
        self.0.revision.revision_signal()
    }
    /// Current committed text as a borrowed view; preedit is excluded.
    pub fn text_signal(&self) -> ReadSignal<TextView> {
        let current = self
            .0
            .text
            .borrow()
            .as_ref()
            .and_then(openapp_signals::WeakSignal::upgrade);
        let signal = current.unwrap_or_else(|| {
            // Deliberate owner-bearing payload: the owner stores only WeakSignal,
            // and this factory captures a weak model reader, so there is no back edge.
            let signal = Signal::new_shared_payload((self.0.view)(self.0.committed_revision.get()));
            *self.0.text.borrow_mut() = Some(signal.downgrade());
            signal
        });
        signal.read_only()
    }
    /// Last committed byte length, without building an owned snapshot.
    pub fn length_signal(&self) -> ReadSignal<usize> {
        self.0.length.read_only()
    }
}
/// Read-only channels retaining the model that supplies their borrowed slices.
/// ```compile_fail
/// use openapp_text::SharedTextModel;
/// let model = SharedTextModel::new(String::new());
/// model.publication().publish_render(123);
/// ```
#[derive(Clone)]
pub struct TextObservations {
    pub(crate) publication: TextPublication,
    pub(crate) _owner: Rc<dyn std::any::Any>,
    pub(crate) text: Rc<std::cell::OnceCell<ReadSignal<TextView>>>,
}
impl TextObservations {
    /// Shared render revision, including provisional composition and styling.
    pub fn render_revision_signal(&self) -> ReadSignal<u64> {
        self.publication.render_revision_signal()
    }
    /// Current committed text through a borrowed view.
    pub fn text_signal(&self) -> ReadSignal<TextView> {
        self.text
            .get_or_init(|| self.publication.text_signal())
            .clone()
    }
    /// Last committed byte length.
    pub fn length_signal(&self) -> ReadSignal<usize> {
        self.publication.length_signal()
    }
}
/// Model-owned view projections. Writes are synchronous so multi-window paint
/// attribution exists before the frame's effect phase. Occurrences still use Event.
#[derive(Default)]
pub(crate) struct ForeignRevisions(
    std::cell::RefCell<Vec<(u64, openapp_signals::WeakSignal<u64>)>>,
);
impl ForeignRevisions {
    pub(crate) fn observe(&self, origin: u64, revision: u64) -> ReadSignal<u64> {
        let mut observers = self.0.borrow_mut();
        if let Some(signal) = observers
            .iter()
            .find_map(|(id, weak)| (*id == origin).then(|| weak.upgrade()).flatten())
        {
            return signal.read_only();
        }
        let signal = Signal::new(revision);
        observers.push((origin, signal.downgrade()));
        signal.read_only()
    }
    pub(crate) fn publish(&self, origin: u64, revision: u64) {
        self.0.borrow_mut().retain(|(id, weak)| {
            let Some(signal) = weak.upgrade() else {
                return false;
            };
            if *id != origin {
                signal.set_if_changed(revision);
            }
            true
        });
    }
}
