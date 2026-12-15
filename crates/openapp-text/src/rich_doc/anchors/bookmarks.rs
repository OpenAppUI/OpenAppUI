//! Named targets use the existing native anchor identity, edits and history.
use super::{AnchorError, AnchorGravity, AnchorId, AnchorState};
use crate::{DocAddress, DocSelection, ResolvedDocAddress, RichDocModel};
use std::fmt;

/// A bookmark mutation rejected before changing native content or allocation.
/// Names are validated before mutation; failures preserve existing bookmarks and report any
/// underlying anchor-creation refusal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BookmarkError {
    /// A name is empty after trimming Unicode boundary whitespace.
    EmptyName,
    /// Finish active composition or pointer input before changing a bookmark.
    InputBusy,
    /// Another bookmark owns the exact canonical name.
    NameTaken,
    /// The identity is missing or denotes an unnamed application anchor.
    UnknownBookmark,
    /// Endpoints do not belong to one native text story. Discontiguous table
    /// column ranges are explicitly unavailable rather than converted to points.
    UnsupportedScope,
    /// The underlying native point could not be created.
    Anchor(AnchorError),
}
impl fmt::Display for BookmarkError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyName => formatter.write_str("bookmark name is empty"),
            Self::InputBusy => formatter.write_str("bookmark editing is busy with active input"),
            Self::NameTaken => formatter.write_str("bookmark name already exists"),
            Self::UnknownBookmark => formatter.write_str("bookmark does not exist"),
            Self::UnsupportedScope => {
                formatter.write_str("bookmark endpoints require one supported native text story")
            }
            Self::Anchor(error) => write!(formatter, "bookmark target rejected: {error}"),
        }
    }
}
impl std::error::Error for BookmarkError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Anchor(error) => Some(error),
            _ => None,
        }
    }
}
/// Why a native reference cannot currently resolve or navigate.
/// It separates unavailable targets and views from busy input or exclusive model borrowing, so
/// navigation can be refused without moving the selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReferenceError {
    /// The target was removed or was never registered in this document.
    UnknownTarget,
    /// The target's original text owner was deleted.
    DetachedTarget,
    /// Attached target has no navigable occurrence in this presentation.
    UnavailableView,
    /// Active native composition or a pointer gesture must settle first.
    InputBusy,
    /// The shared native document is held by an exclusive writer.
    Borrowed,
}
impl fmt::Display for ReferenceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::UnknownTarget => "reference target does not exist",
            Self::DetachedTarget => "reference target owner was deleted",
            Self::UnavailableView => "reference target is unavailable in this presentation",
            Self::InputBusy => "reference navigation is busy with active input",
            Self::Borrowed => "reference document is currently borrowed",
        })
    }
}
impl std::error::Error for ReferenceError {}
fn canonical_name(name: &str) -> Result<&str, BookmarkError> {
    let name = name.trim();
    if name.is_empty() {
        Err(BookmarkError::EmptyName)
    } else {
        Ok(name)
    }
}
impl RichDocModel {
    /// Create a named native point. Names trim boundary whitespace and otherwise
    /// compare exactly, including Unicode and case. Insertion at the point
    /// follows the inserted text (After gravity). This is one native mutation.
    ///
    /// # Panics
    ///
    /// Only on a broken internal invariant: the anchor store losing the anchor it just created.
    pub fn create_bookmark(
        &mut self,
        name: &str,
        address: DocAddress,
    ) -> Result<AnchorId, BookmarkError> {
        let name = canonical_name(name)?;
        if self.bookmark(name).is_some() {
            return Err(BookmarkError::NameTaken);
        }
        let name = name.to_owned();
        let id = self
            .create_anchor(address, AnchorGravity::After)
            .map_err(BookmarkError::Anchor)?;
        self.anchors
            .entries
            .get_mut(&id)
            .expect("new native anchor")
            .bookmark_name = Some(name);
        Ok(id)
    }
    // One exact native story/address validation for creation, graph restore and
    // selection. Source identity order, not affinity or guessed text offsets,
    // determines a range after original blocks have moved.
    pub(super) fn ordered_bookmark_selection(
        &self,
        a: DocAddress,
        b: DocAddress,
    ) -> Result<DocSelection, BookmarkError> {
        let exact = |address| {
            self.resolve_address(address)
                .filter(|resolved| self.address_of(*resolved) == Some(address))
                .ok_or(BookmarkError::Anchor(AnchorError::InvalidAddress))
        };
        let order = match (exact(a)?, exact(b)?) {
            (
                ResolvedDocAddress::Document { caret: x, .. },
                ResolvedDocAddress::Document { caret: y, .. },
            ) => x.cmp(&y),
            (
                ResolvedDocAddress::Cell { caret: x, .. },
                ResolvedDocAddress::Cell { caret: y, .. },
            ) if (x.block, x.row, x.col) == (y.block, y.row, y.col) => x.pos.cmp(&y.pos),
            (
                ResolvedDocAddress::Region {
                    region: x,
                    paragraph: p,
                    pos: i,
                    ..
                },
                ResolvedDocAddress::Region {
                    region: y,
                    paragraph: q,
                    pos: j,
                    ..
                },
            ) if x == y => (p, i).cmp(&(q, j)),
            _ => return Err(BookmarkError::UnsupportedScope),
        };
        let (start, end) = if order.is_gt() { (b, a) } else { (a, b) };
        Ok(DocSelection {
            caret: end,
            anchor: (!order.is_eq()).then_some(start),
        })
    }
    /// Create one native named text range using the existing anchor identity,
    /// primitive edit transforms and history. Body paragraphs, one original cell
    /// and one region source are supported; cross-story/column ranges refuse.
    /// Endpoints are ordered before the chosen boundary gravities are assigned.
    /// A zero-length extent is a point; deleting all its text collapses it.
    ///
    /// # Panics
    ///
    /// Only on a broken internal invariant: the anchor store losing the bookmark it just created.
    pub fn create_bookmark_range(
        &mut self,
        name: &str,
        selection: DocSelection,
        start_gravity: AnchorGravity,
        end_gravity: AnchorGravity,
    ) -> Result<AnchorId, BookmarkError> {
        let selection = self.ordered_bookmark_selection(
            selection.caret,
            selection.anchor.unwrap_or(selection.caret),
        )?;
        let start = selection.anchor.unwrap_or(selection.caret);
        let end = selection.caret;
        let id = self.create_bookmark(name, start)?;
        let record = self
            .anchors
            .entries
            .get_mut(&id)
            .expect("new native bookmark");
        record.gravity = start_gravity;
        if selection.anchor.is_some() {
            record.state = AnchorState::Range {
                start,
                end,
                end_gravity,
            };
        }
        Ok(id)
    }

    /// Look up an exact canonical name after trimming boundary whitespace.
    /// Detached named targets remain discoverable until explicitly removed.
    pub fn bookmark(&self, name: &str) -> Option<AnchorId> {
        let name = name.trim();
        self.bookmarks()
            .find_map(|(id, candidate)| (candidate == name).then_some(id))
    }
    /// Read the immutable canonical name on an existing named native point.
    pub fn bookmark_name(&self, id: AnchorId) -> Option<&str> {
        self.anchors.entries.get(&id)?.bookmark_name.as_deref()
    }
    /// Enumerate immutable names in stable native identity order.
    pub fn bookmarks(&self) -> impl Iterator<Item = (AnchorId, &str)> + '_ {
        self.anchors
            .entries
            .iter()
            .filter_map(|(&id, record)| record.bookmark_name.as_deref().map(|name| (id, name)))
    }
    /// Rename without changing target identity. Identical canonical names are
    /// version-silent; a detached target may still be renamed.
    ///
    /// # Panics
    ///
    /// Only on a broken internal invariant: a validated bookmark id without its named anchor.
    pub fn rename_bookmark(&mut self, id: AnchorId, name: &str) -> Result<bool, BookmarkError> {
        let old = self
            .bookmark_name(id)
            .ok_or(BookmarkError::UnknownBookmark)?;
        let name = canonical_name(name)?;
        if old == name {
            return Ok(false);
        }
        if self.bookmark(name).is_some() {
            return Err(BookmarkError::NameTaken);
        }
        self.anchors
            .entries
            .get_mut(&id)
            .expect("existing named anchor")
            .bookmark_name = Some(name.to_owned());
        self.version += 1;
        Ok(true)
    }
    /// Remove a named point through the same native anchor mutation. Missing
    /// identities and unnamed application points remain unchanged.
    pub fn remove_bookmark(&mut self, id: AnchorId) -> bool {
        if self.bookmark_name(id).is_none() {
            return false;
        }
        self.remove_anchor(id)
    }
    /// Resolve the same registered native point. No copied/clamped location or
    /// guessed surviving target is substituted for a removed/deleted owner.
    pub fn reference_target(&self, id: AnchorId) -> Result<DocAddress, ReferenceError> {
        let selection = self.reference_selection(id)?;
        Ok(selection.anchor.unwrap_or(selection.caret))
    }
    /// Read an exact point or ordered text range from the SAME native target
    /// record. Removed and detached targets stay explicit. A range's endpoints
    /// follow original source identities; source reordering never creates an
    /// application selection mirror or changes the external target identity.
    pub fn reference_selection(&self, id: AnchorId) -> Result<DocSelection, ReferenceError> {
        match self.anchor(id) {
            None => Err(ReferenceError::UnknownTarget),
            Some(AnchorState::Detached) => Err(ReferenceError::DetachedTarget),
            Some(AnchorState::Attached(address)) => self
                .ordered_bookmark_selection(address, address)
                .map_err(|_| ReferenceError::DetachedTarget),
            Some(AnchorState::Range { start, end, .. }) => self
                .ordered_bookmark_selection(start, end)
                .map_err(|_| ReferenceError::DetachedTarget),
        }
    }
}
