//! Managed ownership of the native block document model.
use crate::{
    rich_doc::*, DocEditState, DocHistory, ObjectId, RichStyle, TextAlign, TextChange,
    TextChangeKind, TextRevision,
};
use openapp_geo::Size;
use openapp_model::CellAddr;
use openapp_paint::Color;
use openapp_signals::{Event, ReadSignal, SignalRuntime};
use std::{
    any::Any,
    cell::{Cell, OnceCell, Ref, RefCell, RefMut},
    ops::Deref,
    rc::Rc,
};

mod named_styles;
mod preview;
pub use preview::{
    DocCommittedView, DocPreview, DocPreviewError, DocReview, DocReviewAppend, DocReviewDecision,
    DocReviewId, DocReviewStatus,
};

/// Data-only identity of one shared native source owner. It retains no model,
/// signals or callbacks and can cross opaque data transports safely. Only that
/// owner can mint it; equality never equates different document allocations.
#[derive(Clone, Debug)]
pub struct DocSourceToken(std::sync::Arc<()>);
impl PartialEq for DocSourceToken {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for DocSourceToken {}
openapp_geo::reflexive_eq!(DocSourceToken);
struct Inner {
    source_token: DocSourceToken,
    model: RefCell<RichDocModel>,
    render: OnceCell<TextRevision>,
    /// The document's committed PLAIN-TEXT publication
    /// (`text_signal` / `length_signal`), created when a consumer first asks.
    text: OnceCell<RichDocText>,
    changes: OnceCell<Event<TextChange>>,
    next_origin: Cell<u64>,
    foreign: crate::publication::ForeignRevisions,
    last_origin: Cell<u64>,
    preview_owner: Cell<Option<u64>>,
    next_preview: Cell<u64>,
    pending_cancel: RefCell<Option<preview::PendingCancel>>,
    /// The document history's pre-edit capture for writes through a plain
    /// model connection (origin `0`), installed by the editors' shared history.
    external_capture: RefCell<Option<ExternalCapture>>,
    /// Whether the latest published write was recorded as an undo step.
    last_recorded: Cell<bool>,
}
/// Records the pre-edit document of a plain-connection write as one undo
/// step; answers whether it did.
type ExternalCapture = Rc<dyn Fn(&RichDocModel) -> bool>;
/// Shared native [`RichDocModel`] storage with one model-owned revision and deferred edit publisher.
#[derive(Clone)]
pub struct SharedRichDocModel {
    inner: Rc<Inner>,
    origin: u64,
}
impl SharedRichDocModel {
    /// Own a document without flattening its blocks, styles, tables or objects.
    pub fn new(model: RichDocModel) -> Self {
        Self {
            inner: Rc::new(Inner {
                source_token: DocSourceToken(std::sync::Arc::new(())),
                model: RefCell::new(model),
                render: OnceCell::new(),
                text: OnceCell::new(),
                changes: OnceCell::new(),
                next_origin: Cell::new(1),
                foreign: Default::default(),
                last_origin: Cell::new(0),
                preview_owner: Cell::new(None),
                next_preview: Cell::new(1),
                pending_cancel: RefCell::new(None),
                external_capture: RefCell::new(None),
                last_recorded: Cell::new(true),
            }),
            origin: 0,
        }
    }
    /// Whether an uncommitted native preview currently owns this document.
    pub fn has_preview(&self) -> bool {
        self.drain_preview_cancel();
        self.inner.preview_owner.get().is_some()
    }
    /// Start one visible native preview at an explicit authoritative revision.
    pub fn preview(&self, start_revision: u64) -> Result<DocPreview, DocPreviewError> {
        self.start_preview(start_revision)
    }
    /// Start an ordered review queue on the SAME single native preview lease.
    pub fn review_queue(&self, revision: u64) -> Result<DocPreview, DocPreviewError> {
        self.start_preview_config(revision, true, None)
    }
    /// Native editor bridge: use its existing history's initial checkpoint.
    #[doc(hidden)]
    pub fn preview_with_checkpoint(
        &self,
        revision: u64,
        queued: bool,
        checkpoint: crate::DocHistoryCheckpoint,
    ) -> Result<DocPreview, DocPreviewError> {
        self.start_preview_config(revision, queued, Some(checkpoint))
    }

    /// Tracked immutable access.
    pub fn borrow(&self) -> Ref<'_, RichDocModel> {
        if SignalRuntime::is_read_tracking() {
            let _ = self.revision_signal().get();
        }
        self.borrow_untracked()
    }
    /// Read without subscribing a paint pass to whole-document damage.
    pub fn borrow_untracked(&self) -> Ref<'_, RichDocModel> {
        self.drain_preview_cancel();
        self.inner.model.borrow()
    }
    /// Fallible immutable access without signal tracking. Atomic edit clients
    /// use this to refuse a currently borrowed owner without panicking.
    pub fn try_borrow_untracked(&self) -> Result<Ref<'_, RichDocModel>, std::cell::BorrowError> {
        self.drain_preview_cancel();
        self.inner.model.try_borrow()
    }
    /// Apply an atomic native batch prepared from `start_revision`.
    ///
    /// The callback edits an isolated native draft. `Err` or unwinding discards
    /// that draft. Entry and commit both check the authoritative revision; an
    /// edit performed through another connection during the callback survives
    /// and makes this batch stale. No history is owned here: an editor records
    /// one native capture only after a changed batch is accepted. The commit
    /// goes through [`Self::try_borrow_mut`], so the history rule of a plain
    /// write applies: on a plain connection with an editor bound, an accepted
    /// changed batch is one undo step.
    pub fn transaction<R, E>(
        &self,
        start_revision: u64,
        f: impl FnOnce(&mut SharedRichDocEdit<'_>) -> Result<R, E>,
    ) -> Result<crate::DocTransactionOutcome<R>, crate::DocTransactionError<E>> {
        use crate::DocTransactionError::{Borrowed, Rejected, StaleRevision};
        self.drain_preview_cancel();
        let draft = {
            let model = self.inner.model.try_borrow().map_err(|_| Borrowed)?;
            if model.version() != start_revision {
                return Err(StaleRevision {
                    expected: start_revision,
                    actual: model.version(),
                });
            }
            Self::new(model.clone())
        };
        let value = f(&mut draft.borrow_mut()).map_err(Rejected)?;
        let changed = draft.revision() != start_revision;
        let revision = {
            let mut model = self.try_borrow_mut().map_err(|_| Borrowed)?;
            if model.version() != start_revision {
                return Err(StaleRevision {
                    expected: start_revision,
                    actual: model.version(),
                });
            }
            if changed {
                // This is the accepted draft of THIS exact live revision, not a
                // historical snapshot. Its native edits have already advanced
                // the same counters and stamped only changed carriers. The
                // commit revision check above prevents a divergent draft from
                // replacing newer source. Keep those stamps so unrelated layout
                // entries survive; historical Undo still uses restore().
                *model.storage() = draft.borrow_untracked().clone();
            }
            model.version()
        };
        Ok(crate::DocTransactionOutcome {
            value,
            changed,
            revision,
        })
    }
    /// Native mutation methods, automatically published when the guard drops.
    /// Same history rule as [`Self::try_borrow_mut`].
    ///
    /// # Panics
    ///
    /// If the document is already borrowed: a nested `borrow_mut`, or one taken while a reader holds it.
    pub fn borrow_mut(&self) -> SharedRichDocEdit<'_> {
        self.try_borrow_mut().expect("document is already borrowed")
    }
    /// Fallible exclusive access, useful for a named application edit bracket.
    ///
    /// History: on a plain connection (the model itself or an external
    /// handle) with an editor bound, each guard that changes the document
    /// becomes one undo step in the editors' document history. A write while
    /// a visible preview is live is not captured: it makes the preview stale,
    /// and the editors reset their history.
    ///
    /// Cost: with an editor bound, the guard copies the document once, at its
    /// first mutating call, so the history can restore the pre-edit state; a
    /// guard that only reads copies nothing. A sync layer that writes often
    /// pays one document copy per changing write.
    pub fn try_borrow_mut(&self) -> Result<SharedRichDocEdit<'_>, std::cell::BorrowMutError> {
        self.drain_preview_cancel();
        let mut model = self.inner.model.try_borrow_mut()?;
        let before = model.version();
        // A plain-connection write keeps the pre-edit document for the
        // document history, copied at the guard's first mutating access and
        // recorded only if the write changes it. A write while a visible
        // preview is live is not captured: it makes the preview stale, and the
        // editors reset their history as before.
        let capture = (self.origin == 0 && self.inner.preview_owner.get().is_none())
            .then(|| self.inner.external_capture.borrow().clone())
            .flatten();
        // Another view's caret follows this write; a lone view needs nothing.
        let others = self.inner.next_origin.get() > if self.origin == 0 { 1 } else { 2 };
        model.start_moves(others);
        Ok(SharedRichDocEdit {
            model: Some(model),
            owner: self,
            before,
            capture,
            pre_edit: None,
        })
    }
    /// Batch supported native edits under one publication boundary.
    pub fn edit<R>(&self, f: impl FnOnce(&mut SharedRichDocEdit<'_>) -> R) -> R {
        f(&mut self.borrow_mut())
    }
    /// Replace content while retaining observers and freshly stamping block caches.
    pub fn replace_model(&self, model: RichDocModel) {
        self.borrow_mut().restore(&model);
    }
    /// Run opaque native edits on a snapshot and restore through the document's
    /// cache-safe restoration path. This conservative path copies the document;
    /// ordinary native operations should use borrow_mut instead. Exclusive
    /// ownership is retained across the callback, so another shared connection
    /// cannot accept an edit that this snapshot would overwrite. Unwinding
    /// discards the draft without changing the live document.
    ///
    /// # Panics
    ///
    /// If the document is already borrowed, or the callback attempts to borrow
    /// the live document. Nested writers can use [`Self::try_borrow_mut`] to
    /// detect the conflict before accepting a mutation.
    pub fn edit_storage<R>(&self, f: impl FnOnce(&mut RichDocModel) -> R) -> R {
        let mut edit = self.borrow_mut();
        let mut snapshot = (*edit).clone();
        let result = f(&mut snapshot);
        edit.restore(&snapshot);
        result
    }
    /// Independent view connection, sharing the authoritative document.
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
                .expect("document connection ids exhausted"),
        );
        Self {
            inner: self.inner.clone(),
            origin,
        }
    }
    /// External writer connection.
    pub fn external_handle(&self) -> Self {
        Self {
            inner: self.inner.clone(),
            origin: 0,
        }
    }
    /// Origin of this connection.
    #[doc(hidden)]
    pub fn origin(&self) -> u64 {
        self.origin
    }
    /// Editor bridge: install the document history's pre-edit capture for
    /// writes through a plain model connection (the model itself or an
    /// [`Self::external_handle`]). Each such write that changes the document
    /// hands `capture` the document as it was before the write; `capture`
    /// answers whether it recorded it as an undo step. A write while a
    /// visible preview is live is never captured. Replaces any earlier
    /// capture; `None` removes it.
    #[doc(hidden)]
    pub fn set_external_write_capture(&self, capture: Option<ExternalCapture>) {
        *self.inner.external_capture.borrow_mut() = capture;
    }
    /// Editor bridge: whether the latest write came through a plain model
    /// connection and no history recorded it (no capture installed, or the
    /// capture declined), so an editor history can no longer restore the
    /// document.
    #[doc(hidden)]
    pub fn last_write_unrecorded(&self) -> bool {
        self.drain_preview_cancel();
        self.inner.last_origin.get() == 0 && !self.inner.last_recorded.get()
    }
    /// Whether two connections share storage.
    pub fn ptr_eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.inner, &other.inner)
    }
    /// Immutable data-only identity for owner-bound query receipts.
    pub fn source_token(&self) -> DocSourceToken {
        self.inner.source_token.clone()
    }
    /// Monotonic owner revision.
    pub fn revision(&self) -> u64 {
        self.borrow_untracked().version()
    }
    /// Shared read-only model revision.
    pub fn revision_signal(&self) -> ReadSignal<u64> {
        self.inner
            .render
            .get_or_init(|| TextRevision::new(self.revision()))
            .revision_signal()
    }
    /// Read-only revision of edits made by other connections. Precise-damage
    /// views subscribe paint here while local edits retain their narrow damage.
    #[doc(hidden)]
    pub fn foreign_revision_signal(&self) -> ReadSignal<u64> {
        self.inner.foreign.observe(self.origin, self.revision())
    }
    /// Borrow the document's plain text ([`RichDocModel::full_text`]) as a
    /// [`crate::TextView`] — the editor handles' shared text read.
    pub fn text_view(&self) -> crate::TextView {
        crate::TextView::new(
            Rc::new(RichDocTextSource {
                owner: self.clone(),
            }),
            self.revision(),
        )
    }
    /// Reactive committed plain text of the document, published at every
    /// managed edit (the same publication the text editors' models carry).
    pub fn text_signal(&self) -> ReadSignal<crate::TextView> {
        self.text_publication().text_signal()
    }
    /// Reactive byte length of the document's plain text.
    pub fn length_signal(&self) -> ReadSignal<usize> {
        self.text_publication().length_signal()
    }
    fn text_publication(&self) -> crate::publication::TextPublication {
        self.inner
            .text
            .get_or_init(|| {
                let revision = self.revision();
                let text = self.borrow_untracked().full_text();
                let length = text.len();
                // A weak model reader: the publication lives in the model's own
                // storage, so it must not own the model (no back edge).
                let weak = Rc::downgrade(&self.inner);
                let publication = crate::publication::TextPublication::with_reader(
                    revision,
                    revision,
                    length,
                    TextRevision::new(revision),
                    Rc::new(move |revision| {
                        let inner = weak
                            .upgrade()
                            .expect("text observations retain their document owner");
                        crate::TextView::new(
                            Rc::new(RichDocTextSource {
                                owner: SharedRichDocModel { inner, origin: 0 },
                            }),
                            revision,
                        )
                    }),
                );
                RichDocText {
                    publication,
                    last: RefCell::new(text),
                }
            })
            .publication
            .clone()
    }
    /// Native document changes delivered through normal Event scheduling.
    pub fn changes(&self) -> Event<TextChange> {
        self.inner.changes.get_or_init(Event::new).clone()
    }
    fn publish(&self) {
        self.publish_recorded(false, crate::DocMoves::default());
    }
    /// Publish a write; `recorded` says whether a plain-connection write was
    /// recorded by the document history's capture.
    fn publish_recorded(&self, recorded: bool, moves: crate::DocMoves) {
        self.inner.last_origin.set(self.origin);
        self.inner.last_recorded.set(recorded);
        let revision = self.revision();
        self.inner.foreign.publish(self.origin, revision);
        if let Some(render) = self.inner.render.get() {
            render.publish(revision);
        }
        if let Some(text) = self.inner.text.get() {
            // Formatting edits move the revision, not the plain text: the text
            // channel fires only when the text itself changed.
            let now = self.borrow_untracked().full_text();
            let changed = *text.last.borrow() != now;
            let length = now.len();
            if changed {
                *text.last.borrow_mut() = now;
            }
            text.publication
                .publish_owned_revision(revision, revision, length, changed);
        }
        if let Some(changes) = self.inner.changes.get() {
            changes.fire(TextChange {
                revision,
                origin: self.origin,
                kind: TextChangeKind::Reset,
                splices: Vec::new(),
                moves,
            });
        }
    }
}
/// The plain-text publication and the text it last published.
struct RichDocText {
    publication: crate::publication::TextPublication,
    last: RefCell<String>,
}
/// The document's plain text as a [`crate::TextView`] source.
struct RichDocTextSource {
    owner: SharedRichDocModel,
}
impl crate::publication::TextSource for RichDocTextSource {
    fn with_text(&self, read: &mut dyn FnMut(&str)) {
        read(&self.owner.borrow_untracked().full_text());
    }
    fn snapshot(&self) -> Rc<str> {
        Rc::from(self.owner.borrow_untracked().full_text().as_str())
    }
    fn identity(&self) -> usize {
        Rc::as_ptr(&self.owner.inner) as usize
    }
}
/// Managed native mutation guard returned by [`SharedRichDocModel::borrow_mut`], with automatic publication.
/// ```compile_fail
/// use openapp_text::{RichDocModel, SharedRichDocModel};
/// let model = SharedRichDocModel::new(RichDocModel::new());
/// *model.borrow_mut() = RichDocModel::new();
/// ```
pub struct SharedRichDocEdit<'a> {
    model: Option<RefMut<'a, RichDocModel>>,
    owner: &'a SharedRichDocModel,
    before: u64,
    /// A plain-connection write's history capture.
    capture: Option<ExternalCapture>,
    /// The pre-edit document, copied at the first mutating access while a
    /// capture is installed.
    pre_edit: Option<RichDocModel>,
}
impl Deref for SharedRichDocEdit<'_> {
    type Target = RichDocModel;
    fn deref(&self) -> &RichDocModel {
        self.model.as_deref().expect("live document edit")
    }
}
impl Drop for SharedRichDocEdit<'_> {
    fn drop(&mut self) {
        let changed = self.model.as_deref().expect("live document edit").version() != self.before;
        let moves = self
            .model
            .as_deref_mut()
            .expect("live document edit")
            .take_moves();
        drop(self.model.take());
        if changed {
            // Recorded before publication, so the history holds the step by
            // the time any observer of the write runs.
            // Every mutation goes through `storage`, which copies the
            // pre-edit document first, so a changed guard with a capture
            // always holds that copy.
            debug_assert!(self.capture.is_none() || self.pre_edit.is_some());
            let recorded = self
                .capture
                .take()
                .zip(self.pre_edit.take())
                .is_some_and(|(capture, before)| capture(&before));
            self.owner.publish_recorded(recorded, moves);
        }
        self.owner.drain_preview_cancel();
    }
}
impl SharedRichDocEdit<'_> {
    /// Reorder original source carriers through the same managed publisher.
    pub fn reorder_blocks(
        &mut self,
        first: DocAddress,
        last: DocAddress,
        target: DocAddress,
        side: crate::DocBoundarySide,
    ) -> Result<bool, crate::DocBlockInsertError> {
        self.storage().reorder_blocks(first, last, target, side)
    }
    /// Apply a closed native block splice through this managed publisher.
    pub fn insert_block_selection(
        &mut self,
        selection: DocSelection,
        placement: crate::DocBlockPlacement,
        kind: crate::DocBlockInsert,
    ) -> Result<(crate::BlockId, DocSelection), crate::DocBlockInsertError> {
        self.storage()
            .insert_block_selection(selection, placement, kind)
    }
    /// Apply the native character rewrite with explicit ordinary-object eligibility.
    pub fn edit_runs_in(
        &mut self,
        selection: DocSelection,
        edit: crate::RunEdit,
        scope: crate::DocCharacterScope,
    ) -> Option<bool> {
        self.storage().edit_runs_in(selection, edit, scope)
    }

    /// Allocate a native explicit list sequence through this publisher.
    pub fn create_list_instance(&mut self) -> crate::ListInstanceId {
        self.storage().create_list_instance()
    }
    /// Allocate the existing native sequence with owned per-level defaults.
    pub fn create_list_instance_with_definition(
        &mut self,
        value: crate::DocListDefinition,
    ) -> crate::ListInstanceId {
        self.storage().create_list_instance_with_definition(value)
    }
    /// Change sequence defaults without rebuilding original paragraph identities.
    pub fn set_list_definition(
        &mut self,
        id: crate::ListInstanceId,
        value: crate::DocListDefinition,
    ) -> Result<bool, crate::DocStyleError> {
        self.storage().set_list_definition(id, value)
    }
    /// Set source-owned list numbering instructions.
    pub fn set_list_numbering(
        &mut self,
        selection: DocSelection,
        instance: Option<crate::ListInstanceId>,
        start: Option<std::num::NonZeroU32>,
    ) -> Result<bool, crate::DocStyleError> {
        self.storage()
            .set_list_numbering(selection, instance, start)
    }
    /// Edit native paragraph style relationships.
    pub fn set_paragraph_style_relations(
        &mut self,
        id: &crate::ParagraphStyleId,
        value: crate::DocParagraphStyleRelations,
    ) -> Result<bool, crate::DocStyleError> {
        self.storage().set_paragraph_style_relations(id, value)
    }
    /// Edit native character style graph relationships.
    pub fn set_character_style_relations(
        &mut self,
        id: &crate::CharacterStyleId,
        value: crate::DocCharacterStyleRelations,
    ) -> Result<bool, crate::DocStyleError> {
        self.storage().set_character_style_relations(id, value)
    }
    /// Edit native printed page numbering.
    pub fn set_page_numbering(
        &mut self,
        value: crate::DocPageNumbering,
    ) -> Result<bool, crate::DocStyleError> {
        self.storage().set_page_numbering(value)
    }
    /// Restore the complete native target graph.
    pub fn restore_target_graph(
        &mut self,
        graph: &crate::DocTargetGraph,
    ) -> Result<crate::DocTargetMapping, crate::DocTargetGraphError> {
        self.storage().restore_target_graph(graph)
    }
    /// Create a named point through the same managed native publisher.
    pub fn create_bookmark(
        &mut self,
        name: &str,
        address: DocAddress,
    ) -> Result<AnchorId, crate::BookmarkError> {
        self.storage().create_bookmark(name, address)
    }
    /// Create a native range on the SAME target/anchor store and publication.
    pub fn create_bookmark_range(
        &mut self,
        name: &str,
        selection: DocSelection,
        start: AnchorGravity,
        end: AnchorGravity,
    ) -> Result<AnchorId, crate::BookmarkError> {
        self.storage()
            .create_bookmark_range(name, selection, start, end)
    }
    /// Rename a named native point without replacing its identity.
    pub fn rename_bookmark(
        &mut self,
        id: AnchorId,
        name: &str,
    ) -> Result<bool, crate::BookmarkError> {
        self.storage().rename_bookmark(id, name)
    }
    /// Remove the named point through the same native anchor owner.
    pub fn remove_bookmark(&mut self, id: AnchorId) -> bool {
        self.storage().remove_bookmark(id)
    }
    /// Create one native edit-stable point through the managed publisher.
    pub fn create_anchor(
        &mut self,
        address: DocAddress,
        gravity: AnchorGravity,
    ) -> Result<AnchorId, AnchorError> {
        self.storage().create_anchor(address, gravity)
    }
    /// Remove one native anchor; an unknown identity is a no-op.
    pub fn remove_anchor(&mut self, id: AnchorId) -> bool {
        self.storage().remove_anchor(id)
    }
    /// Author durable empty-paragraph defaults through the same managed writer.
    pub fn edit_empty_paragraph_defaults(
        &mut self,
        address: DocAddress,
        edits: &[crate::RunEdit],
    ) -> Result<bool, crate::DocStyleError> {
        self.storage().edit_empty_paragraph_defaults(address, edits)
    }
    /// Apply one exact source-addressed native run request through the SAME writer.
    pub fn edit_runs(&mut self, selection: DocSelection, edit: crate::RunEdit) -> Option<bool> {
        self.storage().edit_runs(selection, edit)
    }
    /// Legacy normalized value semantics through the same exact native writer.
    /// New authored choices should use edit_runs, which owns neutral values.
    pub fn edit_runs_normalized(
        &mut self,
        selection: DocSelection,
        edit: crate::RunEdit,
    ) -> Option<bool> {
        self.storage().edit_runs_normalized(selection, edit)
    }
    /// Create shared native header/footer content without a role binding.
    pub fn create_region(
        &mut self,
        content: Vec<RegionParagraphContent>,
    ) -> Result<RegionId, RegionError> {
        self.storage().create_region(content)
    }
    /// Replace shared source content through the same managed native owner.
    pub fn replace_region_content(
        &mut self,
        region: RegionId,
        content: Vec<RegionParagraphContent>,
    ) -> Result<(), RegionError> {
        self.storage().replace_region_content(region, content)
    }
    /// Remove source and its bindings together in the native document.
    pub fn remove_region(&mut self, region: RegionId) -> bool {
        self.storage().remove_region(region)
    }
    /// Bind/unbind one role, with typed validation before publication.
    pub fn set_page_region(
        &mut self,
        role: PageRegionRole,
        binding: Option<PageRegionBinding>,
    ) -> Result<bool, RegionError> {
        self.storage().set_page_region(role, binding)
    }
    /// Insert one semantic native field through the same managed writer.
    pub fn insert_formatted_field_selection(
        &mut self,
        selection: DocSelection,
        kind: crate::DocFieldKind,
        format: Option<crate::NumberStyle>,
    ) -> Result<(DocSelection, ObjectId), crate::FieldInsertError> {
        self.storage()
            .insert_formatted_field_selection(selection, kind, format)
    }
    /// Insert an ordinary native field.
    pub fn insert_field_selection(
        &mut self,
        selection: DocSelection,
        kind: crate::DocFieldKind,
    ) -> Result<(DocSelection, ObjectId), crate::FieldInsertError> {
        self.storage().insert_field_selection(selection, kind)
    }
    /// Insert the existing native reference with relative or numeric presentation.
    pub fn insert_page_reference_selection(
        &mut self,
        selection: DocSelection,
        target: AnchorId,
        display: crate::DocPageReferenceDisplay,
        format: Option<crate::NumberStyle>,
    ) -> Result<(DocSelection, ObjectId), crate::FieldInsertError> {
        self.storage()
            .insert_page_reference_selection(selection, target, display, format)
    }
    /// Change only the native reference semantic display, retaining its ObjectId.
    pub fn set_page_reference_display(
        &mut self,
        address: DocAddress,
        display: crate::DocPageReferenceDisplay,
    ) -> Result<bool, crate::FieldInsertError> {
        self.storage().set_page_reference_display(address, display)
    }

    /// Author one page variant through this same native writer/revision.
    /// Retain latent first/even sources independently from their activation.
    pub fn set_page_region_activation(&mut self, value: crate::PageRegionActivation) -> bool {
        self.storage().set_page_region_activation(value)
    }
    /// Set a root role override without changing its latent activation.
    pub fn set_page_region_override(
        &mut self,
        variant: crate::PageRegionVariant,
        role: PageRegionRole,
        choice: crate::PageRegionOverride,
    ) -> Result<bool, RegionError> {
        self.storage()
            .set_page_region_override(variant, role, choice)
    }
    /// The one mutable door into the document: the first call copies the
    /// pre-edit document for an installed history capture.
    fn storage(&mut self) -> &mut RichDocModel {
        let model = self.model.as_deref_mut().expect("live document edit");
        if self.capture.is_some() && self.pre_edit.is_none() {
            self.pre_edit = Some(model.clone());
        }
        model
    }
    /// Restore one undo entry through the native history contract.
    pub fn undo(&mut self, history: &mut DocHistory, caret: DocCaret) -> Option<DocCaret> {
        history.undo(self.storage(), caret)
    }
    /// Restore one redo entry through the native history contract.
    pub fn redo(&mut self, history: &mut DocHistory, caret: DocCaret) -> Option<DocCaret> {
        history.redo(self.storage(), caret)
    }
    /// Managed shared-story editing; publishes once after the guard drops.
    pub fn edit_text(
        &mut self,
        selection: DocSelection,
        edit: DocTextEdit<'_>,
    ) -> Option<DocSelection> {
        self.storage().edit_text(selection, edit)
    }

    /// Managed paragraph/list editing in the same addressed body or cell story.
    /// Apply a complete typed paragraph plan through the existing publication guard.
    pub fn edit_paragraph_batch(
        &mut self,
        selection: DocSelection,
        plan: &crate::DocParagraphBatch,
    ) -> Result<bool, crate::DocFormatError> {
        self.storage().edit_paragraph_batch(selection, plan)
    }

    /// Apply one canonical paragraph edit through the existing publication guard.
    pub fn edit_paragraphs(
        &mut self,
        selection: DocSelection,
        edit: crate::DocParagraphEdit,
    ) -> bool {
        self.storage().edit_paragraphs(selection, edit)
    }

    /// Set or inherit custom tabs through the same managed publication guard.
    pub fn set_paragraph_tabs(
        &mut self,
        selection: DocSelection,
        tabs: Option<crate::ParagraphTabs>,
    ) -> Result<bool, crate::DocFormatError> {
        self.storage().set_paragraph_tabs(selection, tabs)
    }

    /// Apply one stored format sample through the native addressed story.
    pub fn apply_format(
        &mut self,
        selection: DocSelection,
        sample: &crate::DocFormat,
        scope: crate::DocFormatScope,
    ) -> Option<bool> {
        self.storage().apply_format(selection, sample, scope)
    }
    /// Replace one native story selection using an explicit paste policy.
    pub fn paste_special(
        &mut self,
        selection: DocSelection,
        paste: crate::DocPaste<'_>,
    ) -> Option<DocSelection> {
        self.storage().paste_special(selection, paste)
    }

    /// Continue the current text edit with the common list-trigger conversion.
    pub fn convert_auto_list(&mut self, selection: DocSelection) -> Option<DocSelection> {
        self.storage().convert_auto_list(selection)
    }

    /// Managed native rich replacement in the same body or cell story.
    pub fn paste_selection(
        &mut self,
        selection: DocSelection,
        slice: &DocClipSlice,
    ) -> Option<DocSelection> {
        self.storage().paste_selection(selection, slice)
    }
    /// Insert an object into the addressed body or cell through the common splice.
    pub fn insert_object_selection(
        &mut self,
        selection: DocSelection,
        payload: Rc<dyn Any>,
    ) -> Option<(DocSelection, ObjectId)> {
        self.storage().insert_object_selection(selection, payload)
    }
    /// Invalidate one exact stable body/cell object without another history owner.
    pub fn touch_object_at_address(&mut self, address: crate::DocAddress, id: ObjectId) -> bool {
        self.storage().touch_object_at_address(address, id)
    }
    /// Undo content/session/grid through the same managed native publisher.
    #[doc(hidden)]
    pub fn undo_grid(
        &mut self,
        history: &mut DocHistory,
        current: crate::DocEditState,
        grid: Option<crate::DocGridSelection>,
    ) -> Option<(crate::DocEditState, Option<crate::DocGridSelection>)> {
        history.undo_grid(self.storage(), current, grid)
    }
    /// Redo content/session/grid through the same managed native publisher.
    #[doc(hidden)]
    pub fn redo_grid(
        &mut self,
        history: &mut DocHistory,
        current: crate::DocEditState,
        grid: Option<crate::DocGridSelection>,
    ) -> Option<(crate::DocEditState, Option<crate::DocGridSelection>)> {
        history.redo_grid(self.storage(), current, grid)
    }
    /// Undo content and native addressed session through the same history.
    pub fn undo_state(
        &mut self,
        history: &mut DocHistory,
        state: DocEditState,
    ) -> Option<DocEditState> {
        history.undo_state(self.storage(), state)
    }
    /// Redo content and native addressed session through the same history.
    pub fn redo_state(
        &mut self,
        history: &mut DocHistory,
        state: DocEditState,
    ) -> Option<DocEditState> {
        history.redo_state(self.storage(), state)
    }
    /// Import complete stored paragraph content through this managed publisher.
    pub fn push_stored_paragraph(
        &mut self,
        text: crate::StyledString,
        props: ParagraphProps,
        formatting: crate::ParagraphFormatting,
    ) -> Result<BlockId, crate::DocStyleError> {
        self.storage()
            .push_stored_paragraph(text, props, formatting)
    }
    /// Managed [`RichDocModel::push_paragraph`]; publishes after the borrow ends.
    pub fn push_paragraph(&mut self, text: &str, style: RichStyle) -> BlockId {
        self.storage().push_paragraph(text, style)
    }
    /// Managed [`RichDocModel::push_rule`]; publishes after the borrow ends.
    pub fn push_rule(&mut self) -> BlockId {
        self.storage().push_rule()
    }
    /// Managed [`RichDocModel::push_page_break`]; publishes after the borrow ends.
    pub fn push_page_break(&mut self) -> BlockId {
        self.storage().push_page_break()
    }
    /// Managed [`RichDocModel::push_column_break`]; publishes after the borrow ends.
    pub fn push_column_break(&mut self) -> BlockId {
        self.storage().push_column_break()
    }
    /// Managed [`RichDocModel::push_embed`]; publishes after the borrow ends.
    pub fn push_embed(&mut self, payload: Rc<dyn Any>) -> BlockId {
        self.storage().push_embed(payload)
    }
    /// Managed [`RichDocModel::push_table`]; publishes after the borrow ends.
    pub fn push_table(&mut self, rows: u32, cols: u32) -> BlockId {
        self.storage().push_table(rows, cols)
    }
    /// Managed [`RichDocModel::insert_rule_after`]; publishes after the borrow ends.
    pub fn insert_rule_after(&mut self, caret: DocCaret) -> DocCaret {
        self.storage().insert_rule_after(caret)
    }
    /// Managed [`RichDocModel::insert_rule_after_block`]; publishes after the borrow ends.
    pub fn insert_rule_after_block(&mut self, idx: usize) -> DocCaret {
        self.storage().insert_rule_after_block(idx)
    }
    /// Managed [`RichDocModel::insert_page_break_after`]; publishes after the borrow ends.
    pub fn insert_page_break_after(&mut self, caret: DocCaret) -> DocCaret {
        self.storage().insert_page_break_after(caret)
    }
    /// Managed [`RichDocModel::insert_page_break_after_block`]; publishes after the borrow ends.
    pub fn insert_page_break_after_block(&mut self, idx: usize) -> DocCaret {
        self.storage().insert_page_break_after_block(idx)
    }
    /// Managed [`RichDocModel::insert_column_break_after`]; publishes after the borrow ends.
    pub fn insert_column_break_after(&mut self, caret: DocCaret) -> DocCaret {
        self.storage().insert_column_break_after(caret)
    }
    /// Managed [`RichDocModel::insert_column_break_after_block`]; publishes after the borrow ends.
    pub fn insert_column_break_after_block(&mut self, idx: usize) -> DocCaret {
        self.storage().insert_column_break_after_block(idx)
    }
    /// Managed [`RichDocModel::insert_embed_after`]; publishes after the borrow ends.
    pub fn insert_embed_after(&mut self, caret: DocCaret, payload: Rc<dyn Any>) -> DocCaret {
        self.storage().insert_embed_after(caret, payload)
    }
    /// Managed [`RichDocModel::insert_embed_after_block`]; publishes after the borrow ends.
    pub fn insert_embed_after_block(&mut self, idx: usize, payload: Rc<dyn Any>) -> DocCaret {
        self.storage().insert_embed_after_block(idx, payload)
    }
    /// Managed [`RichDocModel::insert_paragraph_after_block`]; publishes after the borrow ends.
    pub fn insert_paragraph_after_block(&mut self, idx: usize) -> DocCaret {
        self.storage().insert_paragraph_after_block(idx)
    }
    /// Managed [`RichDocModel::remove_atomic`]; publishes after the borrow ends.
    pub fn remove_atomic(&mut self, block: usize) -> DocCaret {
        self.storage().remove_atomic(block)
    }
    /// Managed [`RichDocModel::move_block`]; publishes after the borrow ends.
    pub fn move_block(&mut self, from: usize, to: usize) -> bool {
        self.storage().move_block(from, to)
    }
    /// Managed [`RichDocModel::toggle_run_format`]; publishes after the borrow ends.
    pub fn toggle_run_format(&mut self, a: DocCaret, b: DocCaret, fmt: RunFormat) {
        self.storage().toggle_run_format(a, b, fmt)
    }
    /// Managed [`RichDocModel::set_run_format`]; publishes after the borrow ends.
    pub fn set_run_format(&mut self, a: DocCaret, b: DocCaret, fmt: RunFormat, on: bool) {
        self.storage().set_run_format(a, b, fmt, on)
    }
    /// Managed [`RichDocModel::set_run_color`]; publishes after the borrow ends.
    pub fn set_run_color(&mut self, a: DocCaret, b: DocCaret, color: Option<Color>) {
        self.storage().set_run_color(a, b, color)
    }
    /// Managed [`RichDocModel::set_run_highlight`]; publishes after the borrow ends.
    pub fn set_run_highlight(&mut self, a: DocCaret, b: DocCaret, color: Option<Color>) {
        self.storage().set_run_highlight(a, b, color)
    }
    /// Managed [`RichDocModel::set_run_link`]; publishes after the borrow ends.
    pub fn set_run_link(&mut self, a: DocCaret, b: DocCaret, link: Option<String>) {
        self.storage().set_run_link(a, b, link)
    }
    /// Managed [`RichDocModel::set_run_font_family`]; publishes after the borrow ends.
    pub fn set_run_font_family(&mut self, a: DocCaret, b: DocCaret, family: Option<String>) {
        self.storage().set_run_font_family(a, b, family)
    }
    /// Managed [`RichDocModel::set_run_font_size`]; publishes after the borrow ends.
    pub fn set_run_font_size(&mut self, a: DocCaret, b: DocCaret, size: Option<f32>) {
        self.storage().set_run_font_size(a, b, size)
    }
    /// Managed [`RichDocModel::clear_run_style`]; publishes after the borrow ends.
    pub fn clear_run_style(&mut self, a: DocCaret, b: DocCaret) {
        self.storage().clear_run_style(a, b)
    }
    /// Managed native cell run edit through the same publication owner.
    pub fn set_cell_run_format(
        &mut self,
        table_idx: usize,
        addr: CellAddr,
        lo: usize,
        hi: usize,
        fmt: RunFormat,
        on: bool,
    ) -> bool {
        self.storage()
            .set_cell_run_format(table_idx, addr, lo, hi, fmt, on)
    }
    /// Managed native cell run edit through the same publication owner.
    pub fn toggle_cell_run_format(
        &mut self,
        table_idx: usize,
        addr: CellAddr,
        lo: usize,
        hi: usize,
        fmt: RunFormat,
    ) -> bool {
        self.storage()
            .toggle_cell_run_format(table_idx, addr, lo, hi, fmt)
    }
    /// Managed native cell run edit through the same publication owner.
    pub fn set_cell_run_color(
        &mut self,
        table_idx: usize,
        addr: CellAddr,
        lo: usize,
        hi: usize,
        color: Option<Color>,
    ) -> bool {
        self.storage()
            .set_cell_run_color(table_idx, addr, lo, hi, color)
    }
    /// Managed native cell run edit through the same publication owner.
    pub fn set_cell_run_highlight(
        &mut self,
        table_idx: usize,
        addr: CellAddr,
        lo: usize,
        hi: usize,
        color: Option<Color>,
    ) -> bool {
        self.storage()
            .set_cell_run_highlight(table_idx, addr, lo, hi, color)
    }
    /// Managed native cell run edit through the same publication owner.
    pub fn set_cell_run_font_family(
        &mut self,
        table_idx: usize,
        addr: CellAddr,
        lo: usize,
        hi: usize,
        family: Option<String>,
    ) -> bool {
        self.storage()
            .set_cell_run_font_family(table_idx, addr, lo, hi, family)
    }
    /// Managed native cell run edit through the same publication owner.
    pub fn set_cell_run_font_size(
        &mut self,
        table_idx: usize,
        addr: CellAddr,
        lo: usize,
        hi: usize,
        size: Option<f32>,
    ) -> bool {
        self.storage()
            .set_cell_run_font_size(table_idx, addr, lo, hi, size)
    }
    /// Managed native cell run edit through the same publication owner.
    pub fn clear_cell_run_style(
        &mut self,
        table_idx: usize,
        addr: CellAddr,
        lo: usize,
        hi: usize,
    ) -> bool {
        self.storage().clear_cell_run_style(table_idx, addr, lo, hi)
    }
    /// Managed [`RichDocModel::touch_object`]; publishes after the borrow ends.
    pub fn touch_object(&mut self, block: usize, id: ObjectId) -> bool {
        let Some(paragraph) = self.blocks().nth(block).and_then(DocBlock::as_paragraph) else {
            return false;
        };
        let Some(pos) = paragraph
            .text()
            .objects()
            .find_map(|(found, pos, _)| (found == id).then_some(pos))
        else {
            return false;
        };
        let address = crate::DocAddress::Document {
            block: paragraph.id(),
            pos,
            affinity: crate::Affinity::Downstream,
        };
        self.touch_object_at_address(address, id)
    }
    /// Managed [`RichDocModel::touch_embed`]; publishes after the borrow ends.
    pub fn touch_embed(&mut self, block: usize) -> bool {
        self.storage().touch_embed(block)
    }
    /// Managed [`RichDocModel::set_embed_display`]; publishes after the borrow ends.
    pub fn set_embed_display(&mut self, block: usize, display: Option<Size>) -> bool {
        self.storage().set_embed_display(block, display)
    }
    /// Managed [`RichDocModel::set_embed_x_offset`]; publishes after the borrow ends.
    pub fn set_embed_x_offset(&mut self, block: usize, x: f32) -> bool {
        self.storage().set_embed_x_offset(block, x)
    }
    /// Managed [`RichDocModel::replace_embed_payload`]; publishes after the borrow ends.
    pub fn replace_embed_payload(&mut self, block: usize, payload: Rc<dyn Any>) -> bool {
        self.storage().replace_embed_payload(block, payload)
    }
    /// Managed [`RichDocModel::insert_table_block`]; publishes after the borrow ends.
    pub fn insert_table_block(&mut self, caret: DocCaret, rows: u32, cols: u32) -> DocCaret {
        self.storage().insert_table_block(caret, rows, cols)
    }
    /// Managed [`RichDocModel::insert_table_after_block`]; publishes after the borrow ends.
    pub fn insert_table_after_block(&mut self, idx: usize, rows: u32, cols: u32) -> DocCaret {
        self.storage().insert_table_after_block(idx, rows, cols)
    }
    /// Managed [`RichDocModel::set_table_cell`]; publishes after the borrow ends.
    pub fn set_table_cell(
        &mut self,
        table_idx: usize,
        addr: CellAddr,
        cell: StyledParagraphCell,
    ) -> bool {
        self.storage().set_table_cell(table_idx, addr, cell)
    }
    /// Managed original merge; publishes once after the storage borrow ends.
    pub fn merge_table_cells(&mut self, table_idx: usize, rect: openapp_model::CellRect) -> bool {
        self.storage().merge_table_cells(table_idx, rect)
    }
    /// Managed original unmerge; an absent span is revision-silent.
    pub fn unmerge_table_cell(&mut self, table_idx: usize, addr: CellAddr) -> bool {
        self.storage().unmerge_table_cell(table_idx, addr)
    }
    /// Managed [`RichDocModel::set_table_cell_props`]; publishes after the borrow ends.
    pub fn set_table_cell_props(
        &mut self,
        table_idx: usize,
        addr: CellAddr,
        props: crate::DocCellProps,
    ) -> bool {
        self.storage().set_table_cell_props(table_idx, addr, props)
    }
    /// Managed [`RichDocModel::set_table_header_rows`]; publishes after the borrow ends.
    pub fn set_table_header_rows(&mut self, table_idx: usize, count: u32) -> bool {
        self.storage().set_table_header_rows(table_idx, count)
    }
    /// Managed [`RichDocModel::set_table_row_can_split`]; publishes after the borrow ends.
    pub fn set_table_row_can_split(&mut self, table_idx: usize, row: u32, can_split: bool) -> bool {
        self.storage()
            .set_table_row_can_split(table_idx, row, can_split)
    }
    /// Managed [`RichDocModel::insert_row`]; publishes after the borrow ends.
    pub fn insert_row(&mut self, table_idx: usize, at: u32) -> bool {
        self.storage().insert_row(table_idx, at)
    }
    /// Managed [`RichDocModel::delete_col`]; publishes after the borrow ends.
    pub fn delete_col(&mut self, table_idx: usize, col: u32) -> bool {
        self.storage().delete_col(table_idx, col)
    }
    /// Managed [`RichDocModel::resize_col`]; publishes after the borrow ends.
    pub fn resize_col(&mut self, table_idx: usize, col: u32, width: f32) -> bool {
        self.storage().resize_col(table_idx, col, width)
    }
    /// Managed [`RichDocModel::set_table_columns_px`]; publishes after the borrow ends.
    pub fn set_table_columns_px(
        &mut self,
        table_idx: usize,
        widths: &[f32],
        x_offset: f32,
    ) -> bool {
        self.storage()
            .set_table_columns_px(table_idx, widths, x_offset)
    }
    /// Managed [`RichDocModel::insert_col`]; publishes after the borrow ends.
    pub fn insert_col(&mut self, table_idx: usize, at: u32) -> bool {
        self.storage().insert_col(table_idx, at)
    }
    /// Managed [`RichDocModel::delete_row`]; publishes after the borrow ends.
    pub fn delete_row(&mut self, table_idx: usize, row: u32) -> bool {
        self.storage().delete_row(table_idx, row)
    }
    /// Managed [`RichDocModel::resize_row`]; publishes after the borrow ends.
    pub fn resize_row(&mut self, table_idx: usize, row: u32, min_height: f32) -> bool {
        self.storage().resize_row(table_idx, row, min_height)
    }
    /// Managed [`RichDocModel::restore`]; publishes after the borrow ends.
    pub fn restore(&mut self, snapshot: &RichDocModel) {
        self.storage().restore(snapshot)
    }
    /// Split an exact native body paragraph and retain the new section in
    /// the same shared draft; the caller receives its exact original boundary.
    pub fn split_section(
        &mut self,
        at: crate::DocAddress,
        value: crate::DocSectionProperties,
    ) -> Result<(crate::DocSectionId, crate::DocAddress), crate::DocSectionError> {
        self.storage().split_section(at, value)
    }
    /// Create one original native note without attaching an implicit reference.
    pub fn create_note(
        &mut self,
        kind: crate::DocNoteKind,
        content: Vec<crate::RegionParagraphContent>,
    ) -> Result<crate::DocNoteSource, crate::DocNoteError> {
        self.storage().create_note(kind, content)
    }
    /// Create and attach one scoped note through the existing inline splice.
    pub fn insert_note(
        &mut self,
        selection: DocSelection,
        kind: crate::DocNoteKind,
        content: Vec<crate::RegionParagraphContent>,
    ) -> Result<(DocSelection, crate::DocNoteSource), crate::DocNoteError> {
        self.storage().insert_note(selection, kind, content)
    }
    /// Attach an existing scoped orphan original, retaining its rich source.
    pub fn attach_note(
        &mut self,
        selection: DocSelection,
        source: &crate::DocNoteSource,
    ) -> Result<(DocSelection, ObjectId), crate::DocNoteError> {
        self.storage().attach_note(selection, source)
    }
    /// Explicitly retire one native note source and its original reference.
    pub fn remove_note(
        &mut self,
        source: &crate::DocNoteSource,
    ) -> Result<bool, crate::DocNoteError> {
        self.storage().remove_note(source)
    }
    /// Set document-owned native note counter and placement intent.
    pub fn set_note_policy(
        &mut self,
        value: crate::DocNotePolicy,
    ) -> Result<bool, crate::DocNoteError> {
        self.storage().set_note_policy(value)
    }
    /// Author a closed root-story plan through the same single native writer.
    pub fn author_root_stories(
        &mut self,
        plan: crate::DocRootStoryPlan,
    ) -> Result<Vec<crate::DocRegionSource>, crate::DocStoryPlanError> {
        self.storage().author_root_stories(plan)
    }
    /// Managed closed section-story authoring in the same native draft.
    pub fn author_section_stories(
        &mut self,
        plan: crate::DocSectionStoryPlan,
    ) -> Result<Vec<crate::DocRegionSource>, crate::DocSectionError> {
        self.storage().author_section_stories(plan)
    }
    /// Managed explicit total-page format insertion through the native splice.
    pub fn insert_total_pages_field(
        &mut self,
        selection: DocSelection,
        format: crate::DocFieldNumberFormat,
    ) -> Result<(DocSelection, ObjectId), crate::FieldInsertError> {
        self.storage().insert_total_pages_field(selection, format)
    }
    /// Managed native section creation at an exact original body boundary.
    pub fn create_section(
        &mut self,
        start: crate::DocAddress,
        value: crate::DocSectionProperties,
    ) -> Result<crate::DocSectionId, crate::DocSectionError> {
        self.storage().create_section(start, value)
    }
    /// Managed native section property replacement.
    pub fn set_section_properties(
        &mut self,
        id: &crate::DocSectionId,
        value: crate::DocSectionProperties,
    ) -> Result<bool, crate::DocSectionError> {
        self.storage().set_section_properties(id, value)
    }
    /// Managed native section removal, preserving original body content.
    pub fn remove_section(
        &mut self,
        id: &crate::DocSectionId,
    ) -> Result<bool, crate::DocSectionError> {
        self.storage().remove_section(id)
    }
    /// Managed native table-inset context publication.
    pub fn set_table_inset_defaults(
        &mut self,
        table: BlockId,
        value: Option<crate::DocCellInsets>,
    ) -> Result<bool, crate::DocStyleError> {
        self.storage().set_table_inset_defaults(table, value)
    }
    /// Managed [`RichDocModel::set_page_setup`]; publishes after the borrow ends.
    pub fn set_page_setup(&mut self, setup: PageSetup) -> bool {
        self.storage().set_page_setup(setup)
    }
    /// Managed [`RichDocModel::insert_text`]; publishes after the borrow ends.
    pub fn insert_text(&mut self, caret: DocCaret, text: &str) -> DocCaret {
        self.storage().insert_text(caret, text)
    }
    /// Managed [`RichDocModel::insert_object`]; publishes after the borrow ends.
    pub fn insert_object(&mut self, caret: DocCaret, payload: Rc<dyn Any>) -> (DocCaret, ObjectId) {
        self.storage().insert_object(caret, payload)
    }
    /// Managed [`RichDocModel::delete_backward`]; publishes after the borrow ends.
    pub fn delete_backward(&mut self, caret: DocCaret) -> DocCaret {
        self.storage().delete_backward(caret)
    }
    /// Managed [`RichDocModel::delete_forward`]; publishes after the borrow ends.
    pub fn delete_forward(&mut self, caret: DocCaret) -> DocCaret {
        self.storage().delete_forward(caret)
    }
    /// Managed [`RichDocModel::split_paragraph`]; publishes after the borrow ends.
    pub fn split_paragraph(&mut self, caret: DocCaret) -> DocCaret {
        self.storage().split_paragraph(caret)
    }
    /// Managed [`RichDocModel::delete_range`]; publishes after the borrow ends.
    pub fn delete_range(&mut self, a: DocCaret, b: DocCaret) -> DocCaret {
        self.storage().delete_range(a, b)
    }
    /// Write `text` over `[a, b]` in the look of the first character it replaces.
    #[doc(hidden)]
    pub fn replace_range(&mut self, a: DocCaret, b: DocCaret, text: &str) -> DocCaret {
        self.storage().replace_range(a, b, text)
    }
    /// Managed [`RichDocModel::insert_slice`]; publishes after the borrow ends.
    pub fn insert_slice(&mut self, caret: DocCaret, slice: &DocClipSlice) -> DocCaret {
        self.storage().insert_slice(caret, slice)
    }
    /// Managed [`RichDocModel::insert_styled_text`]; publishes after the borrow ends.
    pub fn insert_styled_text(
        &mut self,
        caret: DocCaret,
        text: &str,
        style: &RichStyle,
    ) -> DocCaret {
        self.storage().insert_styled_text(caret, text, style)
    }
    /// Managed [`RichDocModel::insert_multiline`]; publishes after the borrow ends.
    pub fn insert_multiline(&mut self, caret: DocCaret, text: &str) -> DocCaret {
        self.storage().insert_multiline(caret, text)
    }
    /// Managed [`RichDocModel::set_font_size`]; publishes after the borrow ends.
    pub fn set_font_size(&mut self, a: DocCaret, b: DocCaret, font_size: Option<f32>) {
        self.storage().set_font_size(a, b, font_size)
    }
    /// Managed [`RichDocModel::toggle_list`]; publishes after the borrow ends.
    pub fn toggle_list(&mut self, a: DocCaret, b: DocCaret, style: ListStyle) {
        self.storage().toggle_list(a, b, style)
    }
    /// Managed [`RichDocModel::clear_list`]; publishes after the borrow ends.
    pub fn clear_list(&mut self, caret: DocCaret) {
        self.storage().clear_list(caret)
    }
    /// Managed [`RichDocModel::indent_list`]; publishes after the borrow ends.
    pub fn indent_list(&mut self, a: DocCaret, b: DocCaret) {
        self.storage().indent_list(a, b)
    }
    /// Managed [`RichDocModel::outdent_list`]; publishes after the borrow ends.
    pub fn outdent_list(&mut self, a: DocCaret, b: DocCaret) {
        self.storage().outdent_list(a, b)
    }
    /// Managed [`RichDocModel::set_alignment`]; publishes after the borrow ends.
    pub fn set_alignment(&mut self, a: DocCaret, b: DocCaret, align: TextAlign) {
        self.storage().set_alignment(a, b, align)
    }
    /// Managed [`RichDocModel::set_line_spacing`]; publishes after the borrow ends.
    pub fn set_line_spacing(&mut self, a: DocCaret, b: DocCaret, spacing: f32) {
        self.storage().set_line_spacing(a, b, spacing)
    }
    /// Managed [`RichDocModel::set_number_style`]; publishes after the borrow ends.
    pub fn set_number_style(&mut self, a: DocCaret, b: DocCaret, style: NumberStyle) {
        self.storage().set_number_style(a, b, style)
    }
    /// Managed [`RichDocModel::set_paragraph_props`]; publishes after the borrow ends.
    pub fn set_paragraph_props(&mut self, block: usize, props: ParagraphProps) {
        self.storage().set_paragraph_props(block, props)
    }
    /// Managed [`RichDocModel::merge_with_previous`]; publishes after the borrow ends.
    pub fn merge_with_previous(&mut self, idx: usize) -> DocCaret {
        self.storage().merge_with_previous(idx)
    }
}

impl SharedRichDocEdit<'_> {
    /// Insert complete native page-reference options in this publication guard.
    pub fn insert_page_reference_with_options(
        &mut self,
        selection: DocSelection,
        target: AnchorId,
        options: crate::DocPageReferenceOptions,
    ) -> Result<(DocSelection, crate::ObjectId), crate::FieldInsertError> {
        self.storage()
            .insert_page_reference_with_options(selection, target, options)
    }
    /// Update complete native page-reference options without replacing its ObjectId.
    /// Change native PAGE/NUMPAGES picture intent on the original ObjectId.
    pub fn set_page_field_format(
        &mut self,
        address: DocAddress,
        object: ObjectId,
        format: crate::DocFieldNumberFormat,
    ) -> Result<bool, crate::FieldInsertError> {
        self.storage()
            .set_page_field_format(address, object, format)
    }
    /// Update the original native page-reference options.
    pub fn set_page_reference_options(
        &mut self,
        address: DocAddress,
        options: crate::DocPageReferenceOptions,
    ) -> Result<bool, crate::FieldInsertError> {
        self.storage().set_page_reference_options(address, options)
    }
}

impl SharedRichDocEdit<'_> {
    /// Replace an ordinary object's immutable payload through this native
    /// publication guard, retaining original source identity and formatting.
    pub fn replace_object_payload_at_address(
        &mut self,
        address: crate::DocAddress,
        id: ObjectId,
        payload: Rc<dyn Any>,
    ) -> Result<bool, crate::DocObjectError> {
        self.storage()
            .replace_object_payload_at_address(address, id, payload)
    }
}

impl SharedRichDocEdit<'_> {
    /// Insert an ordinary object with ordered native pending typography through
    /// this publication guard, retaining the one addressed source splice.
    pub fn insert_object_selection_with_edits(
        &mut self,
        selection: crate::DocSelection,
        payload: Rc<dyn Any>,
        edits: &[crate::RunEdit],
    ) -> Option<(crate::DocSelection, ObjectId)> {
        self.storage()
            .insert_object_selection_with_edits(selection, payload, edits)
    }
}

impl SharedRichDocEdit<'_> {
    /// Managed authoring setter; Fill inputs are normalized relative weights.
    pub fn set_table_sizing(
        &mut self,
        index: usize,
        sizing: crate::TableSizing,
        widths: &[f32],
    ) -> bool {
        self.storage().set_table_sizing(index, sizing, widths)
    }
    /// Managed future-table defaults; existing tables are unchanged.
    pub fn set_table_defaults(&mut self, value: crate::DocTableDefaults) -> bool {
        self.storage().set_table_defaults(value)
    }
    /// Managed exact source replay, distinct from the authoring setter.
    pub fn restore_table_geometry(
        &mut self,
        table: BlockId,
        value: &crate::DocTableGeometry,
    ) -> bool {
        self.storage().restore_table_geometry(table, value)
    }
    /// Managed offset-only mutation preserving sizing policy and inactive widths.
    pub fn set_table_offset(&mut self, table: BlockId, value: f32) -> bool {
        self.storage().set_table_offset(table, value)
    }
    /// Managed direct table padding above named source, below original cells.
    /// Replace original table/row spacing through this managed native writer.
    pub fn set_table_spacing(
        &mut self,
        table: BlockId,
        value: &crate::DocTableSpacing,
    ) -> Result<bool, crate::DocStyleError> {
        self.storage().set_table_spacing(table, value)
    }
    /// Set direct table padding through the existing managed source writer.
    pub fn set_table_direct_insets(
        &mut self,
        table: BlockId,
        value: Option<crate::DocCellInsets>,
    ) -> Result<bool, crate::DocStyleError> {
        self.storage().set_table_direct_insets(table, value)
    }
}

impl SharedRichDocEdit<'_> {
    /// Managed active embed sizing source; legacy display writes select Explicit
    /// or Measured, and this door also supports destination-qualified ScaleDown.
    pub fn set_embed_sizing(&mut self, block: usize, value: crate::DocEmbedSizing) -> bool {
        self.storage().set_embed_sizing(block, value)
    }
}

impl SharedRichDocEdit<'_> {
    /// Managed placement source write through the canonical document publisher.
    pub fn set_embed_placement(
        &mut self,
        block: crate::BlockId,
        value: crate::DocEmbedPlacement,
    ) -> bool {
        self.storage().set_embed_placement(block, value)
    }
}

impl SharedRichDocEdit<'_> {
    /// Managed mapped native source transformation for one addressed selection.
    pub fn transform_text(
        &mut self,
        selection: crate::DocSelection,
        fold: openapp_style::TextTransform,
    ) -> Option<crate::DocSelection> {
        self.storage().transform_text(selection, fold)
    }
}

impl SharedRichDocEdit<'_> {
    /// Apply explicit authored case policy through this same managed publisher.
    pub fn transform_text_with(
        &mut self,
        selection: crate::DocSelection,
        request: crate::DocCaseEdit,
    ) -> Option<crate::DocSelection> {
        self.storage().transform_text_with(selection, request)
    }
}
