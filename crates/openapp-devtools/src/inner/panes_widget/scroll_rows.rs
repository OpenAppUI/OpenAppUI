//! [`RingRowBuffer`] — the shared ring→`VecModel` row-buffer substrate for the
//! scrollable DevTools console panes ([`super::event_log::EventLogPane`] +
//! [`super::signal_backtrace::SignalBacktracePane`]).
//!
//! # Why this module exists (the de-duplication)
//!
//! `event_log.rs` and `signal_backtrace.rs` were near-verbatim copies of the
//! SAME row-buffer layer: a shared `Rc<VecModel<String>>` (newest-at-index-0),
//! a `ScrollController`, a dev cap toggle, a ring-absorption cursor, and the
//! identical `push_row_inner` / `enforce_cap` / `content_height` /
//! `sync_from_ring` follow-tail machinery. Only TWO things differed between the
//! two panes: the per-record FORMATTER (the Event Log's human row vs
//! `format_backtrace_row`) and the ring PROJECTION (all user events vs the
//! per-signal `signal::set` slice). Both are now supplied as ONE closure each;
//! everything else lives here, single-sourced.
//!
//! # What stays per-pane (NOT extracted)
//!
//! The MOUNT / paint strategy is deliberately left in each pane:
//! `EventLogPane` wraps a runtime-walk `ScrollArea` child (the runtime descends
//! into it and applies the single scroll translate); `SignalBacktracePane`
//! paints its `VirtualList` INLINE with its own controller + translate.
//! This module shares only the BUFFER/MODEL layer (the row data + the
//! leading-insert note the viewport anchors on), never the paint/mount.
//!
//! # Newest-first + follow-tail (LOCKED decisions 1 & 2)
//!
//! Rows are stored newest-at-index-0 (a new record is a PREPEND at index 0).
//! The buffer notes each batch's prepended height (`leading_inserted`); the
//! pane viewport's `anchor_leading` (the scroll engine's) keeps a
//! reader parked at the newest edge (`offset.y == 0`) on the newest rows and
//! moves a scrolled-away reader with the prepended rows, so they stay on the
//! same old rows. Every content write and the leading-insert note is CHANGE-GUARDED
//! (a `Signal::set` always notifies, so an unconditional write during the
//! paint-time sync would self-dirty the layout/paint every frame and starve
//! sibling panes' repaint — the cross-pane isolation hazard).
//!
//! # Bounded per-frame absorption (BUG #2 Part 2)
//!
//! [`RingRowBuffer::sync_from_ring`] absorbs at most [`SYNC_BATCH`] new records
//! per call (the visible window + a small lookahead). A burst can therefore
//! never balloon the model — or the O(n) `insert(0,..)` cost — in a single
//! frame; the remaining tail is absorbed over subsequent frames (the cursor
//! advances by exactly the number absorbed). This also kills the latent
//! per-frame storm the old unbounded `for row in new_rows { .. }` loop carried.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::Size;
use openapp_model::{ListModel, VecModel};
use openapp_signals::Signal;
use openapp_widgets::ScrollController;

use crate::inner::subscriber::DevToolsSubscriber;

/// A thin `ListModel` newtype over a pane's shared `Rc<VecModel<String>>`, so a
/// `VirtualList` reads the SAME model the [`RingRowBuffer`] pushes into.
///
/// `VirtualList::new` takes `M: ListModel` BY VALUE (then `Rc`s it internally),
/// but both console panes already hold the row model behind an `Rc` (shared with
/// this buffer). This newtype is the by-value adapter that forwards every
/// `ListModel` call to the already-shared `Rc` — single-sourced here because it
/// is pure model-layer machinery with ZERO per-pane variation (both panes used a
/// byte-identical copy before the de-duplication). Construct it from the
/// buffer's model: `SharedRowModel(buffer.model().clone())`.
pub(crate) struct SharedRowModel(pub(crate) Rc<VecModel<String>>);

impl ListModel for SharedRowModel {
    type Item = String;

    fn len_untracked(&self) -> usize {
        self.0.len_untracked()
    }

    fn item_untracked(&self, index: usize) -> Option<String> {
        self.0.item_untracked(index)
    }
}

impl openapp_model::ModelPublisher for SharedRowModel {
    type Change = openapp_model::ListChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::ListChange> {
        self.0.notifier()
    }
}

/// The maximum number of new ring records [`RingRowBuffer::sync_from_ring`]
/// absorbs into the model in a SINGLE paint-frame call (BUG #2 Part 2).
///
/// Sized as "a generous visible window + lookahead": the scrollable console
/// panes show on the order of a dozen rows at typical DevTools heights, so a
/// few dozen comfortably covers the visible window plus headroom while still
/// bounding a burst hard. The remaining tail is absorbed on subsequent frames.
pub(crate) const SYNC_BATCH: usize = 32;

/// One pane's ring projection: given the live subscriber, the number of records
/// already absorbed (`absorbed`), and the maximum number of NEW records to
/// format this call (`max_new`), return the next append sequence and bounded
/// new rows with their stable identities, in oldest-first order.
///
/// Folding the query + the formatter into one closure lets each pane format
/// ONLY the bounded new tail (never the whole grown projection each frame) while
/// keeping the projection/formatter the sole per-pane parameters.
pub(crate) struct RingProjection {
    pub next_cursor: usize,
    pub oldest_sequence: usize,
    pub new_rows_oldest_first: Vec<(usize, String)>,
}

impl RingProjection {
    /// Consume only a bounded number of matching rows, preserving their append
    /// identities. An overrun skips evicted records rather than restarting the
    /// model on every frame of a continuous flood.
    pub(crate) fn from_rows(
        sub: &DevToolsSubscriber,
        cursor: usize,
        max_new: usize,
        rows: impl Iterator<Item = (usize, String)>,
    ) -> Self {
        let new_rows_oldest_first: Vec<_> = rows
            .filter(|(seq, _)| *seq >= cursor)
            .take(max_new)
            .collect();
        let next_cursor = if new_rows_oldest_first.len() == max_new {
            new_rows_oldest_first
                .last()
                .map_or(cursor, |(seq, _)| seq + 1)
        } else {
            sub.next_sequence()
        };
        Self {
            next_cursor,
            oldest_sequence: sub.oldest_sequence(),
            new_rows_oldest_first,
        }
    }

    /// [`Self::from_rows`] for rows read from the subscriber's kept activity:
    /// a row expires when the activity drops its record, not when the
    /// ring does.
    pub(crate) fn from_activity_rows(
        sub: &DevToolsSubscriber,
        cursor: usize,
        max_new: usize,
        rows: impl Iterator<Item = (usize, String)>,
    ) -> Self {
        Self {
            oldest_sequence: sub.activity_oldest_sequence(),
            ..Self::from_rows(sub, cursor, max_new, rows)
        }
    }
}

type ProjectFn = Box<dyn Fn(&DevToolsSubscriber, usize, usize) -> RingProjection>;
type VisiblePredicate = Rc<dyn Fn(&str) -> bool>;

/// The shared ring→`VecModel` row buffer: the row model, the scroll controller,
/// the dev cap toggle, the ring-absorption cursor, and the per-pane projection.
/// Owns the newest-first + follow-tail + cap + bounded-absorption policy; the
/// hosting pane supplies only the projection closure and reads `model` /
/// `controller` / `cap` back for its own paint/mount.
pub(crate) struct RingRowBuffer {
    /// The ring→`VecModel` row model. Newest-at-index-0. `Rc` so the pane's
    /// inner `VirtualList` and this buffer share the SAME model.
    model: Rc<VecModel<String>>,
    /// The shared scroll offset / content-size / viewport-size controller.
    controller: ScrollController,
    /// The cumulative height prepended at the newest edge (index 0),
    /// the pane viewport's `anchor_leading`: the engine moves a scrolled-away
    /// offset with it and leaves an offset at the top there.
    leading_inserted: Signal<f64>,
    /// Dev cap toggle. `None` (default) = uncapped (the ring's own 10k FIFO is
    /// the only bound); `Some(n)` bounds the model to its `n` newest rows.
    cap: Signal<Option<usize>>,
    /// Per-row height in logical pixels (the content-extent + leading-insert
    /// unit).
    row_height: f32,
    /// How many ring records the model has already absorbed (the incremental
    /// sync cursor). `Cell` so the `&self` paint-sync path can advance it.
    ring_cursor: Cell<usize>,
    row_sequences: Rc<RefCell<std::collections::VecDeque<Option<usize>>>>,
    visible_view: RefCell<Option<Box<dyn Fn() -> usize>>>,
    visible_predicate: RefCell<Option<VisiblePredicate>>,
    reset_generation: Cell<u64>,
    mutation_revision: Cell<usize>,
    pending: Cell<bool>,
    /// The per-pane ring projection (query + formatter).
    project: ProjectFn,
}

impl RingRowBuffer {
    /// Build a buffer over the supplied `controller`, seeding the model ONCE
    /// from the live projection (newest-first) and priming the controller's
    /// content extent. `project` is the per-pane query+formatter (see
    /// [`RingProjection`]); `row_height` is the per-row pixel height.
    pub(crate) fn new(controller: ScrollController, row_height: f32, project: ProjectFn) -> Self {
        // Seed from the full current projection (absorbed=0, unbounded), then
        // reverse to newest-first so model index 0 == newest.
        let (seed, sequences, cursor, generation, revision) =
            crate::with_current_subscriber(|sub| {
                let projection = project(sub, 0, usize::MAX);
                let (sequences, seed): (Vec<_>, Vec<_>) = projection
                    .new_rows_oldest_first
                    .into_iter()
                    .rev()
                    .map(|(seq, row)| (Some(seq), row))
                    .unzip();
                (
                    seed,
                    sequences,
                    projection.next_cursor,
                    sub.reset_generation(),
                    sub.mutation_revision(),
                )
            })
            .unwrap_or_default();
        let model = Rc::new(VecModel::from(seed));

        Self {
            model,
            controller,
            leading_inserted: Signal::new(0.0),
            cap: Signal::new(None),
            row_height,
            ring_cursor: Cell::new(cursor),
            row_sequences: Rc::new(RefCell::new(sequences.into())),
            visible_view: RefCell::new(None),
            visible_predicate: RefCell::new(None),
            reset_generation: Cell::new(generation),
            mutation_revision: Cell::new(revision),
            pending: Cell::new(false),
            project,
        }
    }

    /// The ring→`VecModel` row model (newest-at-index-0). The cap-toggle
    /// observable: `model().len()` reflects the active cap.
    pub(crate) fn model(&self) -> &Rc<VecModel<String>> {
        &self.model
    }

    /// The dev cap-toggle `Signal` (`None` = uncapped, default).
    pub(crate) fn cap(&self) -> Signal<Option<usize>> {
        self.cap.clone()
    }

    /// The cumulative leading-insert height, for a pane whose
    /// viewport is a `ScrollArea` (`ScrollArea::anchor_leading`).
    pub(crate) fn leading_inserted(&self) -> openapp_signals::ReadSignal<f64> {
        self.leading_inserted.read_only()
    }

    /// The shared scroll controller (the offset / content-size / viewport-size
    /// handle the hosting pane's layout/paint/structural-placement reads).
    pub(crate) fn controller(&self) -> &ScrollController {
        &self.controller
    }

    /// Toggle the dev row cap and apply it immediately so `model().len()`
    /// reflects the cap at once (the declared extent follows `content_height`).
    pub(crate) fn set_cap(&self, cap: Option<usize>) {
        self.cap.set(cap);
        self.enforce_cap();
    }

    /// Push ONE new formatted row into the model (newest-first PREPEND at index
    /// 0), applying the cap bound (the declared extent follows), then noting
    /// the SINGLE prepended row's height for the viewport's leading anchor.
    pub(crate) fn push_row(&self, row: String) {
        let visible = self.row_is_visible(&row);
        self.insert_row(row, None);
        self.note_leading_insert(isize::from(visible));
    }

    /// Prepend ONE row at index 0 + apply the cap bound (the declared content
    /// extent follows) — WITHOUT noting the leading insert. The shared inner
    /// of [`Self::push_row`] (single-row) and [`Self::sync_from_ring`] (batch,
    /// which notes the batch's height ONCE — BUG #2 Part 3b).
    fn insert_row(&self, row: String, sequence: Option<usize>) {
        self.row_sequences.borrow_mut().push_front(sequence);
        self.model.insert(0, row);
        self.enforce_cap();
    }

    /// Note a batch of `prepended` visible rows (negative: rows that left the
    /// filter above the reader) as leading-edge content height, ONCE per
    /// batch — the pane viewport's `anchor_leading` keeps a scrolled-away
    /// reader on the same rows and leaves a reader at the top on the newest.
    fn note_leading_insert(&self, prepended: isize) {
        if prepended != 0 {
            let height = prepended as f64 * f64::from(self.row_height);
            self.leading_inserted.update(|total| *total += height);
        }
    }

    /// Bound the model to the active cap (`Some(n)`) by dropping the OLDEST rows
    /// (the TAIL, newest-at-index-0) via `remove`. A `None` cap is a no-op.
    fn enforce_cap(&self) {
        if let Some(n) = self.cap.get() {
            self.model.truncate(n);
            self.row_sequences.borrow_mut().truncate(n);
        }
    }

    /// The rows' content height: the (post-cap, visible) row count ×
    /// the row pitch, read tracked (a pane's declared viewport commits it).
    pub(crate) fn content_height(&self) -> f32 {
        let len = self
            .visible_view
            .borrow()
            .as_ref()
            .map_or_else(|| self.model.len(), |view| view());
        len as f32 * self.row_height
    }

    pub(crate) fn set_visible_view<M: ListModel + 'static>(
        &self,
        view: Rc<M>,
        predicate: VisiblePredicate,
    ) {
        *self.visible_view.borrow_mut() = Some(Box::new(move || view.len()));
        *self.visible_predicate.borrow_mut() = Some(predicate);
    }

    pub(crate) fn sequence_map(&self) -> Rc<RefCell<std::collections::VecDeque<Option<usize>>>> {
        self.row_sequences.clone()
    }

    fn row_is_visible(&self, row: &str) -> bool {
        self.visible_predicate
            .borrow()
            .as_ref()
            .is_none_or(|predicate| predicate(row))
    }

    pub(crate) fn refresh_view_extent(&self) {}
    pub(crate) fn reset_generation(&self) -> u64 {
        self.reset_generation.get()
    }
    #[cfg(test)]
    pub(crate) fn row_sequence(&self, index: usize) -> Option<usize> {
        self.row_sequences.borrow().get(index).copied().flatten()
    }
    #[cfg(test)]
    pub(crate) fn contains_sequence(&self, sequence: usize) -> bool {
        self.row_sequences.borrow().contains(&Some(sequence))
    }

    pub(crate) fn next_sequence(&self) -> usize {
        self.ring_cursor.get()
    }

    /// Reset an identity-dependent projection even when its record count did
    /// not change (for example switching to another signal's backtrace).
    pub(crate) fn invalidate_projection(&self) {
        self.ring_cursor.set(0);
        self.model.clear();
        self.row_sequences.borrow_mut().clear();
        self.controller.scroll_to_top();
    }

    /// Rebuild the rows from the whole current projection at once (the
    /// projection itself changed — e.g. the Event Log's pointer-motion toggle),
    /// instead of re-absorbing it a batch per frame.
    pub(crate) fn reseed(&self) {
        self.invalidate_projection();
        let snapshot = crate::with_current_subscriber(|sub| {
            (
                sub.reset_generation(),
                sub.mutation_revision(),
                (self.project)(sub, 0, usize::MAX),
            )
        });
        if let Some((generation, revision, projection)) = snapshot {
            self.reset_generation.set(generation);
            self.apply_projection(generation, revision, projection, false);
        }
    }

    /// Incrementally sync the model with the live ring during paint: absorb at
    /// most [`SYNC_BATCH`] new records that arrived since the last sync
    /// (newest-first), advancing the cursor by exactly the number absorbed.
    ///
    /// BUG #2 Part 2 — the per-frame absorption is BOUNDED to `SYNC_BATCH`, so a
    /// burst can never balloon the model / insert-cost in a single frame; the
    /// remaining tail is absorbed over subsequent frames.
    pub(crate) fn sync_from_ring(&self) {
        let snapshot = crate::with_current_subscriber(|sub| self.project_snapshot(sub));
        if let Some((generation, revision, projection, pending)) = snapshot {
            self.apply_projection(generation, revision, projection, pending);
        }
    }

    pub(crate) fn has_backlog(&self) -> bool {
        self.pending.get()
    }

    fn project_snapshot(&self, sub: &DevToolsSubscriber) -> (u64, usize, RingProjection, bool) {
        let generation = sub.reset_generation();
        let mut cursor = if generation == self.reset_generation.get() {
            self.ring_cursor.get()
        } else {
            0
        };
        // A folded mouse move updates the existing tail rather than appending.
        if generation == self.reset_generation.get()
            && sub.mutation_revision() != self.mutation_revision.get()
            && cursor == sub.next_sequence()
            && cursor > sub.oldest_sequence()
        {
            cursor -= 1;
        }
        let projection = (self.project)(sub, cursor, SYNC_BATCH);
        let pending = projection.next_cursor < sub.next_sequence();
        (generation, sub.mutation_revision(), projection, pending)
    }

    fn apply_projection(
        &self,
        generation: u64,
        revision: usize,
        projection: RingProjection,
        pending: bool,
    ) {
        self.mutation_revision.set(revision);
        self.pending.set(pending);
        if generation != self.reset_generation.get() {
            self.reset_generation.set(generation);
            self.invalidate_projection();
        }
        // Evicted rows cannot remain selectable or exportable. Keep injected
        // fixture rows (None); production rows always have append identities.
        let expired = self
            .row_sequences
            .borrow()
            .iter()
            .rev()
            .take_while(|seq| seq.is_some_and(|seq| seq < projection.oldest_sequence))
            .count();
        if expired > 0 {
            let retained = self.model.len() - expired;
            self.model.truncate(retained);
            self.row_sequences.borrow_mut().truncate(retained);
        }
        let mut added = 0;
        for (sequence, row) in projection.new_rows_oldest_first {
            let visible = self.row_is_visible(&row);
            let existing = {
                let sequences = self.row_sequences.borrow();
                if sequences
                    .front()
                    .copied()
                    .flatten()
                    .is_some_and(|newest| sequence <= newest)
                {
                    sequences.iter().position(|seq| *seq == Some(sequence))
                } else {
                    None
                }
            };
            if let Some(index) = existing {
                let was_visible = self
                    .model
                    .item(index)
                    .is_some_and(|old| self.row_is_visible(&old));
                self.model.update(index, row);
                added += isize::from(visible) - isize::from(was_visible);
            } else {
                self.insert_row(row, Some(sequence));
                added += isize::from(visible);
            }
        }
        self.note_leading_insert(added);
        self.ring_cursor.set(projection.next_cursor);
    }
}

/// A row pane's rows region (`body` of its bounds) as a
/// scroll viewport the runtime drives (`EdgePolicy::Chain`) and commits: the
/// rows' content height from the pane's [`RingRowBuffer`].
pub(crate) fn declare_rows_viewport<W: openapp_widget::Widget>(
    mount: &openapp_widget::MountCtx<'_>,
    scroll: &openapp_widgets::ScrollController,
    body: fn(
        openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) -> openapp_geo::space::Rect<openapp_geo::space::Committed>,
    buffer_of: fn(&W) -> &RingRowBuffer,
    mode: openapp_widget::ScrollbarMode,
    parts: fn(&W) -> &crate::inner::chrome_fallback::GraphiteBar,
) {
    // w7-15b — through `pane_viewport`, so a row pane's keys are the engine's
    // `keyboard()` too.
    // w6-05b2-i — the content is the pane's arena children (its list): the
    // runtime translates them by the offset and cuts them to the body.
    mount.scroll_viewport(super::environment::pane_bar(
        super::environment::pane_viewport(scroll, openapp_widget::ScrollAxes::Vertical)
            .children()
            .anchor_leading(move |pane: &W| buffer_of(pane).leading_inserted.get())
            .viewport(move |_: &W, _ctx, bounds| body(bounds))
            .extent(move |pane: &W, _ctx, bounds| Size {
                width: body(bounds).size.width,
                height: buffer_of(pane).content_height(),
            }),
        mode,
        parts,
    ));
}

#[cfg(test)]
mod live_ring_tests {
    use super::*;
    use openapp_trace::{FieldValue, Subscriber, Trace};

    fn buffer() -> RingRowBuffer {
        RingRowBuffer::new(
            ScrollController::new(),
            18.0,
            Box::new(|sub, cursor, max| {
                RingProjection::from_rows(
                    sub,
                    cursor,
                    max,
                    sub.sequenced_records()
                        .filter(move |(seq, _)| *seq >= cursor)
                        .map(|(seq, row)| (seq, format!("{} {:?}", row.name, row.fields))),
                )
            }),
        )
    }
    fn emit(sub: &mut DevToolsSubscriber) {
        sub.on_trace(Trace::Event {
            name: "identical",
            parent: None,
            fields: &[],
            wall_time_ns: 7,
        });
    }
    fn sync(buffer: &RingRowBuffer, sub: &DevToolsSubscriber) {
        let (generation, revision, projection, pending) = buffer.project_snapshot(sub);
        assert!(projection.new_rows_oldest_first.len() <= SYNC_BATCH);
        buffer.apply_projection(generation, revision, projection, pending);
    }

    #[test]
    fn identical_full_ring_arrivals_replace_evicted_identities_and_clear_refill() {
        let mut sub = DevToolsSubscriber::with_capacity(8);
        let buffer = buffer();
        for _ in 0..8 {
            emit(&mut sub);
        }
        sync(&buffer, &sub);
        assert_eq!(buffer.row_sequence(0), Some(7));
        for _ in 0..8 {
            emit(&mut sub);
        }
        sync(&buffer, &sub);
        assert_eq!(buffer.model.len(), 8);
        assert_eq!(buffer.row_sequence(0), Some(15));
        assert!(!buffer.contains_sequence(7));
        sub.clear();
        for _ in 0..8 {
            emit(&mut sub);
        }
        sync(&buffer, &sub);
        assert_eq!(buffer.row_sequence(0), Some(23));
        assert!(!buffer.contains_sequence(15));
        assert_eq!(buffer.reset_generation(), 1);
    }

    #[test]
    fn continuous_overrun_makes_progress_then_bounded_backlog_drains() {
        let mut sub = DevToolsSubscriber::with_capacity(SYNC_BATCH * 4);
        let buffer = buffer();
        let mut cursor = 0;
        for _ in 0..10 {
            for _ in 0..SYNC_BATCH * 2 {
                emit(&mut sub);
            }
            sync(&buffer, &sub);
            assert!(buffer.next_sequence() > cursor);
            cursor = buffer.next_sequence();
            assert!(buffer.model.len() <= sub.capacity());
        }
        assert!(buffer.has_backlog());
        for _ in 0..4 {
            sync(&buffer, &sub);
        }
        assert!(!buffer.has_backlog());
        assert_eq!(buffer.next_sequence(), sub.next_sequence());
        assert_eq!(buffer.model.len(), sub.len());
        let newest = buffer.row_sequence(0);
        sync(&buffer, &sub);
        assert_eq!(buffer.row_sequence(0), newest);
        assert!(!buffer.has_backlog());
    }

    #[test]
    fn folded_tail_refreshes_in_place_without_duplicating_identity() {
        let mut sub = DevToolsSubscriber::with_capacity(8);
        let buffer = buffer();
        let movement = |sub: &mut DevToolsSubscriber| {
            sub.on_trace(Trace::Event {
                name: "runtime::dispatch_event",
                parent: None,
                fields: &[
                    ("event_kind", FieldValue::Str("mouse_move")),
                    ("window_id", FieldValue::U64(1)),
                ],
                wall_time_ns: 1,
            })
        };
        movement(&mut sub);
        sync(&buffer, &sub);
        let before = buffer.model.item(0).unwrap();
        movement(&mut sub);
        sync(&buffer, &sub);
        assert_eq!(buffer.model.len(), 1);
        assert_eq!(buffer.row_sequence(0), Some(0));
        assert_ne!(buffer.model.item(0).unwrap(), before);
        assert!(buffer.model.item(0).unwrap().contains("coalesced"));
    }
}
