//! Model-owned dependency publication, independent of precise change delivery.
use openapp_signals::{Signal, SignalRuntime};
use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::VecDeque,
    rc::Rc,
};

/// One recorded row invalidation: (from revision, to revision, changes).
type RowChange = (u64, u64, Vec<crate::ListChange>);

#[derive(Default)]
struct Channels {
    content: OnceCell<Signal<u64>>,
    geometry: OnceCell<Signal<u64>>,
    /// Bumped by EVERY publication, whether or not a reactive reader has
    /// allocated a channel — what [`ModelReactivity::revision`] reports.
    revision: Cell<u64>,
    // Lazily requested invalidation history, not another model subscription.
    rows: RefCell<Option<VecDeque<RowChange>>>,
}

/// Shared reactive publication for a model's content and structural geometry.
///
/// Holds invalidation channels, never a second copy of model data. Clones share
/// one publisher; deep copies of a model should construct a new publisher.
/// Channels are created only when an ordinary read runs under dependency
/// tracking. A model used without reactive consumers allocates no signal cells.
#[derive(Clone, Default)]
pub struct ModelReactivity(Rc<Channels>);

impl ModelReactivity {
    /// Construct an independently owned publication boundary.
    pub fn new() -> Self {
        Self::default()
    }

    /// Track reads of values, ordering, spans and other model content.
    pub fn track_content(&self) {
        Self::track(&self.0.content);
    }

    /// Track reads of cardinality, row/column geometry and structural metadata.
    pub fn track_geometry(&self) {
        Self::track(&self.0.geometry);
    }

    fn track(channel: &OnceCell<Signal<u64>>) {
        if SignalRuntime::is_read_tracking() {
            let _ = channel.get_or_init(|| Signal::new(0)).get();
        }
    }

    fn publish(channel: &OnceCell<Signal<u64>>) {
        if let Some(signal) = channel.get() {
            signal.update(|revision| *revision = revision.wrapping_add(1));
        }
    }

    /// Invalidate content readers after the mutation's data borrows end.
    // Only `Notifier::notify` publishes.
    pub(crate) fn publish_content(&self) {
        self.bump();
        Self::publish(&self.0.content);
    }

    /// Invalidate cardinality/geometry readers after the mutation is committed.
    pub(crate) fn publish_geometry(&self) {
        self.bump();
        Self::publish(&self.0.geometry);
    }

    /// Advance the publication counter ([`Self::revision`]).
    fn bump(&self) {
        self.0.revision.set(self.0.revision.get().wrapping_add(1));
    }

    /// A counter every publication advances, read without tracking and
    /// without allocating a channel. A cache derived from the model's data is
    /// fresh exactly while this is unchanged (for example a view's row keys),
    /// between flushes too — unlike a derived signal, which recomputes only
    /// at the next flush.
    pub fn revision(&self) -> u64 {
        self.0.revision.get()
    }

    /// Recent row edits since an observed revision, in publication order.
    /// Changes describe sequential coordinates; read values from the final model.
    ///
    /// - `Some(vec![])`: `revision` is the current [`revision`](Self::revision),
    ///   so nothing changed. This is also the answer of the very first call
    ///   when it passes the current revision; that call turns the bounded
    ///   history on.
    /// - `Some(changes)`: every publication since `revision` was recorded.
    /// - `None`: rebuild from the model. The history does not reach back to
    ///   `revision` (it predates the first call, or more than 128 publications
    ///   came since), or one of the publications was a reset.
    ///
    /// So a caller takes [`revision`](Self::revision) together with its first
    /// full read, and passes it here on each later pass.
    pub fn row_changes_since(&self, revision: u64) -> Option<Vec<crate::ListChange>> {
        let mut history = self.0.rows.borrow_mut();
        let history = history.get_or_insert_with(VecDeque::new);
        let current = self.revision();
        if revision == current {
            return Some(Vec::new());
        }
        let mut cursor = revision;
        let mut out = Vec::new();
        for (before, after, changes) in history.iter() {
            if *before != cursor {
                continue;
            }
            if changes
                .iter()
                .any(|c| matches!(c, crate::ListChange::Reset))
            {
                return None;
            }
            out.extend(changes.iter().cloned());
            cursor = *after;
        }
        (cursor == current).then_some(out)
    }

    pub(crate) fn record_rows(
        &self,
        before: u64,
        changes: impl FnOnce() -> Vec<crate::ListChange>,
    ) {
        let after = self.revision();
        if after == before {
            return;
        }
        if let Some(history) = self.0.rows.borrow_mut().as_mut() {
            if history.len() == 128 {
                history.pop_front();
            }
            history.push_back((before, after, changes()));
        }
    }

    /// Invalidate both categories for structural or conservatively broad changes.
    pub(crate) fn publish_all(&self) {
        self.publish_content();
        self.publish_geometry();
    }
}

/// The change types a [`crate::Notifier`] carries: [`crate::ListChange`],
/// [`crate::TableChange`], [`crate::GridChange`] and [`crate::TreeChange`].
///
/// Sealed: each change type knows which read categories it invalidates
/// (content, geometry or both), and [`crate::Notifier::notify`] publishes
/// exactly that before it delivers the change to the listeners — so the two
/// channels a model offers (the tracked reads behind
/// [`ModelReactivity`] and the structured deltas behind `subscribe`) are fed by
/// one call and cannot drift apart.
pub trait ModelChange: sealed::Sealed {}

pub(crate) mod sealed {
    /// The crate-private half of [`super::ModelChange`]: the publication rule.
    pub trait Sealed {
        /// Publish the read categories this change invalidates.
        fn publish(&self, reactivity: &super::ModelReactivity);
        /// Rebuild when a delta no longer describes the observable data.
        fn reset() -> Self;
        fn rows(&self) -> Vec<crate::ListChange> {
            vec![crate::ListChange::Reset]
        }
    }
}
impl ModelChange for crate::ListChange {}
impl sealed::Sealed for crate::ListChange {
    fn rows(&self) -> Vec<crate::ListChange> {
        vec![self.clone()]
    }
    fn reset() -> Self {
        Self::Reset
    }
    fn publish(&self, r: &ModelReactivity) {
        use crate::ListChange::*;
        match self {
            Inserted { len: 0, .. } | Removed { len: 0, .. } | Updated { len: 0, .. } => {}
            Moved { from, to, len } if from == to || *len == 0 => {}
            Updated { .. } | Moved { .. } => r.publish_content(),
            _ => r.publish_all(),
        }
    }
}
impl ModelChange for crate::TableChange {}
impl sealed::Sealed for crate::TableChange {
    fn rows(&self) -> Vec<crate::ListChange> {
        use crate::{ListChange as L, TableChange::*};
        vec![match self {
            RowsInserted { start, len } => L::Inserted {
                start: *start,
                len: *len,
            },
            RowsRemoved { start, len } => L::Removed {
                start: *start,
                len: *len,
            },
            RowsUpdated { start, len } => L::Updated {
                start: *start,
                len: *len,
            },
            CellUpdated { row, .. } => L::Updated {
                start: *row,
                len: 1,
            },
            ColumnsChanged | Reset => L::Reset,
        }]
    }
    fn reset() -> Self {
        Self::Reset
    }
    fn publish(&self, r: &ModelReactivity) {
        use crate::TableChange::*;
        match self {
            RowsInserted { len: 0, .. }
            | RowsRemoved { len: 0, .. }
            | RowsUpdated { len: 0, .. } => {}
            RowsUpdated { .. } | CellUpdated { .. } => r.publish_content(),
            _ => r.publish_all(),
        }
    }
}
impl ModelChange for crate::GridChange {}
impl sealed::Sealed for crate::GridChange {
    fn reset() -> Self {
        Self::Reset
    }
    fn publish(&self, r: &ModelReactivity) {
        use crate::GridChange::*;
        match self {
            CellUpdated { .. } | CellsUpdated { .. } => r.publish_content(),
            GeometryChanged => r.publish_geometry(),
            _ => r.publish_all(),
        }
    }
}
impl ModelChange for crate::TreeChange {}
impl sealed::Sealed for crate::TreeChange {
    fn reset() -> Self {
        Self::Reset
    }
    fn publish(&self, r: &ModelReactivity) {
        r.publish_all();
    }
}
