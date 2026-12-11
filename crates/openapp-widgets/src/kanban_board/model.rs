//! Application data and pure, validated board placement.
use crate::{PropertyError, PropertyErrorKind};
use std::collections::HashSet;
/// A kanban card's durable identity, in 1..=(u64::MAX-2)/3.
///
/// Names a [`KanbanCard`](crate::KanbanCard) in a [`KanbanMove`](crate::KanbanMove) and in the board handle's commands.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(transparent)]
pub struct KanbanCardId(u64);
impl KanbanCardId {
    /// The identity stored as `id`.
    pub const fn new(id: u64) -> Self {
        Self(id)
    }
    /// The stored number.
    pub const fn get(self) -> u64 {
        self.0
    }
}
impl std::fmt::Display for KanbanCardId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&self.0, f)
    }
}
/// A kanban column's durable identity, in 1..=(u64::MAX-2)/3.
///
/// Names a [`KanbanColumn`](crate::KanbanColumn), the column a [`KanbanCard`](crate::KanbanCard) belongs to.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(transparent)]
pub struct KanbanColumnId(u64);
impl KanbanColumnId {
    /// The identity stored as `id`.
    pub const fn new(id: u64) -> Self {
        Self(id)
    }
    /// The stored number.
    pub const fn get(self) -> u64 {
        self.0
    }
}
impl std::fmt::Display for KanbanColumnId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&self.0, f)
    }
}
/// An ordered board lane. Locked lanes refuse moves in either direction.
///
/// Passed to [`KanbanDocument::new`](crate::KanbanDocument::new) in display order.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct KanbanColumn {
    /// Durable application identity, in 1..=(u64::MAX-2)/3.
    pub id: KanbanColumnId,
    /// Visible and accessible title.
    pub title: String,
    /// Refuse moving kanban cards into or out of this lane.
    pub locked: bool,
}
/// A kanban card. Its position among kanban cards with the same column is its lane order.
///
/// Passed to [`KanbanDocument::new`](crate::KanbanDocument::new).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct KanbanCard {
    /// Durable application identity, in 1..=(u64::MAX-2)/3.
    pub id: KanbanCardId,
    /// Existing owning column.
    pub column: KanbanColumnId,
    /// Visible and accessible title.
    pub title: String,
    /// Optional description shown by the default kanban card; custom payload stays application-owned.
    pub description: String,
    /// Refuse this kanban card's moves.
    pub locked: bool,
}
/// Authoritative board data. There are no separately writable per-lane
/// vectors of kanban cards.
///
/// `revision` counts the document's changes. The board advances it by one with
/// each move it applies, and refuses a move prepared against another revision.
/// Advance it yourself only when your own code changes the document outside
/// the board (a reload, a remote change), so a move in flight is refused as
/// stale instead of overwriting that change.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct KanbanDocument {
    /// The change count compared before a move applies; see the type's docs.
    pub revision: u64,
    /// Lane order.
    pub columns: Vec<KanbanColumn>,
    /// The kanban card order; filtering by column gives each lane's order.
    pub cards: Vec<KanbanCard>,
}
impl crate::document_session::RevisionedDocument for KanbanDocument {
    fn revision(&self) -> u64 {
        self.revision
    }
    fn set_revision(&mut self, revision: u64) {
        self.revision = revision
    }
}
/// One placement command, shared by dragging, menus and application commands.
///
/// Applied through the [`KanbanBoardHandle`](crate::KanbanBoardHandle); a refused move changes nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct KanbanMove {
    /// Existing kanban card identity, not a press-time array index.
    pub card: KanbanCardId,
    /// Existing destination lane.
    pub column: KanbanColumnId,
    /// Insert before this kanban card in the destination, or append when None.
    pub before: Option<KanbanCardId>,
}
impl KanbanColumn {
    /// An unlocked lane with a durable ID. The board validates references/IDs.
    pub fn new(id: KanbanColumnId, title: impl Into<String>) -> Self {
        Self {
            id,
            title: title.into(),
            locked: false,
        }
    }
    /// Refuse moves into or out of this lane.
    pub fn locked(mut self, locked: bool) -> Self {
        self.locked = locked;
        self
    }
}
impl KanbanCard {
    /// An unlocked kanban card in an existing lane.
    pub fn new(id: KanbanCardId, column: KanbanColumnId, title: impl Into<String>) -> Self {
        Self {
            id,
            column,
            title: title.into(),
            description: String::new(),
            locked: false,
        }
    }
    /// Default kanban card content; custom application payload remains outside the board.
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
        self
    }
    /// Refuse moving this kanban card.
    pub fn locked(mut self, locked: bool) -> Self {
        self.locked = locked;
        self
    }
}
impl KanbanMove {
    /// Place a kanban card before a durable destination ID, or append when None.
    pub fn new(card: KanbanCardId, column: KanbanColumnId, before: Option<KanbanCardId>) -> Self {
        Self {
            card,
            column,
            before,
        }
    }
}
impl KanbanDocument {
    /// A revision-zero document. The board constructor validates its contents.
    pub fn new(columns: Vec<KanbanColumn>, cards: Vec<KanbanCard>) -> Self {
        Self {
            revision: 0,
            columns,
            cards,
        }
    }

    /// Start from a stored revision instead of zero.
    pub fn revision(mut self, revision: u64) -> Self {
        self.revision = revision;
        self
    }

    /// Validate identity, column references and namespace bounds.
    /// # Errors
    /// Refuses duplicate/out-of-range IDs and missing column references.
    pub fn validate(&self) -> Result<(), PropertyError> {
        let mut columns = HashSet::new();
        let mut cards = HashSet::new();
        let valid = |id: u64| id > 0 && id <= (u64::MAX - 2) / 3;
        if self
            .columns
            .iter()
            .any(|c| !valid(c.id.get()) || !columns.insert(c.id))
            || self
                .cards
                .iter()
                .any(|c| !valid(c.id.get()) || !cards.insert(c.id) || !columns.contains(&c.column))
        {
            return Err(error(PropertyErrorKind::Invalid, "kanban-invalid-source"));
        }
        Ok(())
    }
    pub(super) fn admits(&self, movement: KanbanMove) -> Result<(), PropertyError> {
        self.validate()?;
        let card = self
            .cards
            .iter()
            .find(|c| c.id == movement.card)
            .ok_or_else(|| error(PropertyErrorKind::Missing, "kanban-card-missing"))?;
        let destination = self
            .columns
            .iter()
            .find(|c| c.id == movement.column)
            .ok_or_else(|| error(PropertyErrorKind::Missing, "kanban-column-missing"))?;
        if card.locked
            || destination.locked
            || self.columns.iter().any(|c| c.id == card.column && c.locked)
        {
            return Err(error(PropertyErrorKind::Locked, "kanban-locked"));
        }
        if movement.before.is_some_and(|id| {
            !self
                .cards
                .iter()
                .any(|c| c.id == id && c.column == movement.column)
        }) {
            return Err(error(PropertyErrorKind::Missing, "kanban-target-missing"));
        }
        Ok(())
    }
    pub(super) fn place(&mut self, movement: KanbanMove) -> Result<(), PropertyError> {
        self.admits(movement)?;
        let from = self
            .cards
            .iter()
            .position(|c| c.id == movement.card)
            .ok_or_else(|| error(PropertyErrorKind::Missing, "kanban-card-missing"))?;
        if movement.before == Some(movement.card) {
            return Ok(());
        }
        let lane = self
            .cards
            .iter()
            .filter(|c| c.column == movement.column)
            .map(|c| c.id)
            .collect::<Vec<_>>();
        // Same-lane placement at the existing successor/last boundary is quiet,
        // even if other lanes interleave in the authoritative flat vector.
        if self.cards[from].column == movement.column {
            let index = lane.iter().position(|id| *id == movement.card).unwrap_or(0);
            if lane.get(index + 1).copied() == movement.before {
                return Ok(());
            }
        }
        let boundary = movement
            .before
            .and_then(|id| self.cards.iter().position(|c| c.id == id))
            .unwrap_or_else(|| {
                self.cards
                    .iter()
                    .rposition(|c| c.column == movement.column)
                    .map_or(self.cards.len(), |i| i + 1)
            });
        let to = crate::item_move::move_before(&mut self.cards, from, boundary)
            .ok_or_else(|| error(PropertyErrorKind::Missing, "kanban-target-missing"))?;
        self.cards[to].column = movement.column;
        Ok(())
    }
}
pub(super) fn error(kind: crate::PropertyErrorKind, key: &str) -> PropertyError {
    PropertyError::new(kind, crate::bundled_i18n::message(key))
}
