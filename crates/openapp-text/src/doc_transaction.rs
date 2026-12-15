//! Revision-checked atomic document edits over the native shared model.
use crate::{DocAddress, DocEditState, ResolvedDocAddress, RichDocModel};

/// Why an atomic native document batch was not applied.
/// Rejected drafts are discarded, and stale revisions or invalid returned selection prevent
/// publication of partial document edits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocTransactionError<E> {
    /// Another edit changed the document before entry or before publication.
    StaleRevision {
        /// Revision supplied by the caller.
        expected: u64,
        /// Current authoritative document revision.
        actual: u64,
    },
    /// The authoritative model is already exclusively borrowed, or cannot be
    /// exclusively borrowed for commit. The callback is not retried.
    Borrowed,
    /// The batch rejected its own operations. Earlier draft edits are discarded.
    Rejected(E),
    /// The proposed editing state contains a deleted, clamped or cross-story
    /// address, or the live session changed while the batch was prepared.
    InvalidEditState,
    /// The native editor's read-only or disabled gate refused the batch.
    EditDenied,
}

impl<E: std::fmt::Debug> std::fmt::Display for DocTransactionError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::StaleRevision { expected, actual } => write!(
                f,
                "the document changed: expected revision {expected}, found {actual}"
            ),
            Self::Borrowed => f.write_str("the document model is already borrowed"),
            Self::Rejected(reason) => write!(f, "the batch rejected its operations: {reason:?}"),
            Self::InvalidEditState => {
                f.write_str("the proposed editing state is not valid for this document")
            }
            Self::EditDenied => f.write_str("the editor is read-only or disabled"),
        }
    }
}

impl<E: std::fmt::Debug> std::error::Error for DocTransactionError<E> {}

/// Result of an accepted native batch. Unchanged drafts do not publish or
/// consume history; a changed batch publishes exactly once.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct DocTransactionOutcome<R> {
    /// Value returned by the batch callback.
    pub value: R,
    /// Whether the native document actually changed.
    pub changed: bool,
    /// Authoritative revision after commit, or the unchanged start revision.
    pub revision: u64,
}

impl<R> DocTransactionOutcome<R> {
    /// An outcome carrying the callback `value`, whether the document `changed`, and the resulting `revision`.
    pub fn new(value: R, changed: bool, revision: u64) -> Self {
        Self {
            value,
            changed,
            revision,
        }
    }
}

impl DocEditState {
    /// Whether every address resolves exactly in this document and the two
    /// selection endpoints belong to one body or one stable cell story.
    /// Clamped UTF-8 offsets and a deleted body-return paragraph are refused.
    pub fn is_valid_in(self, model: &RichDocModel) -> bool {
        let exact = |address| {
            model
                .resolve_address(address)
                .filter(|resolved| model.address_of(*resolved) == Some(address))
        };
        let Some(caret) = exact(self.selection.caret) else {
            return false;
        };
        if self.region_occurrence.is_some() && !matches!(caret, ResolvedDocAddress::Region { .. }) {
            return false;
        }
        if let Some(id) = self.selected_atomic
            && (!matches!(caret, ResolvedDocAddress::Document { .. })
                || !model
                    .blocks()
                    .any(|block| block.id() == id && block.is_atomic()))
        {
            return false;
        }
        if !matches!(
            exact(self.body_return),
            Some(ResolvedDocAddress::Document { .. })
        ) {
            return false;
        }
        let Some(anchor) = self.selection.anchor else {
            return !matches!(caret, ResolvedDocAddress::Atomic { .. });
        };
        if exact(anchor).is_none() {
            return false;
        }
        match (self.selection.caret, anchor) {
            (DocAddress::Region { region: a, .. }, DocAddress::Region { region: b, .. }) => a == b,
            (DocAddress::Document { .. }, DocAddress::Document { .. }) => true,
            (
                DocAddress::Cell {
                    table: t,
                    row: r,
                    col: c,
                    ..
                },
                DocAddress::Cell {
                    table: a,
                    row: b,
                    col: d,
                    ..
                },
            ) => (t, r, c) == (a, b, d),
            _ => false,
        }
    }
}
