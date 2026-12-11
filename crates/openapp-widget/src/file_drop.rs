//! [`DroppedFiles`] — the payload an OS file drop (Finder / Explorer / any
//! OS-native file source) delivers to a widget.
//!
//! OS file drops travel the ONE drop path in-app drags take. A
//! widget receives them by declaring `DropDecl<DroppedFiles>` through
//! [`crate::MountCtx::drop_target`] (or a container's `drop_target` builder):
//!
//! - `resolve` is the filter: a `None` verdict refuses the paths, so the
//!   target neither enters nor commits;
//! - the hover is balanced one-for-one (enter, then exactly one leave):
//!   `DropDecl::hovered` follows it, and the runtime paints the same drop
//!   feedback it paints for in-app drags;
//! - the handler is the commit, called once per drop with the owned paths.
//!
//! The runtime's `UiEvent::FileHovered` / `FileHoveredCancelled` / `FileDrop`
//! arms map onto that path. `FileHovered` arms the drag carrier with a
//! `DroppedFiles` payload and resolves the hover. `FileHoveredCancelled` is the
//! terminal leave. `FileDrop` is the terminal leave plus the leaf→root commit
//! walk at the drop point.
//!
//! ```ignore
//! mount.drop_target(
//!     DropDecl::new(|files: DroppedFiles, _pos| dropped.set(files.paths))
//!         .resolve(|files: &DroppedFiles, _pos| (!files.paths.is_empty()).then_some(DropPlacement::Accept))
//!         .hovered(highlight.clone()),
//! );
//! ```

use std::path::PathBuf;

/// The paths of one OS file drag, in the order the OS supplied them.
///
/// Never empty when the runtime delivers it: the platform translator only
/// emits `FileHovered` / `FileDrop` with at least one path.
///
/// A file drag offers every operation: the platform does not say which ones
/// the source application permits, and receiving paths takes nothing from the
/// source. The target's own set ([`DropDecl::new`](crate::DropDecl::new):
/// move only; [`DropDecl::operations`](crate::DropDecl::operations);
/// [`DropDecl::with_operation`](crate::DropDecl::with_operation): all) and the
/// modifiers held decide the operation, as for a drag inside the app: with no
/// modifier, the first of move, copy, link the target permits.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct DroppedFiles {
    /// The dragged file paths.
    pub paths: Vec<PathBuf>,
}
