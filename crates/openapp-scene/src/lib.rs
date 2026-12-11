//! Scene graph for custom 2D graphics — [`SceneNode`] extension trait
//! + [`SceneView<N>`] widget with viewport transform (pan / zoom).
//!
//! [`SceneNode`] is an **extension trait** on top of
//! [`openapp_widget::Widget`]: every `SceneNode` impl is also a `Widget`
//! impl. By default `SceneView<N>` is an arena-leaf canvas whose inline node
//! buffer is the single scene model. Canvas nodes never enter the arena: the
//! view owns their paint, z-order and local input routing. Semantic objects
//! opt into stable virtual accessibility IDs and logical keyboard focus.
//!
//! [`SceneView::with_widget_nodes`] associates real, keyed widget content with
//! semantic objects. Those subtrees use ordinary runtime mapping, clipping,
//! focus, accessibility and IME under the scene transforms. They remain mounted
//! offscreen and retire through the normal keyed lifecycle on object removal.
//!
//! # Public surface
//!
//! - [`SceneNode`] — the extension trait, eight methods. Two are required:
//!   `paint_scene` and `scene_bounds`. The others have defaults:
//!   `scene_hit_test` (the bounds), `z_index` (0), `scene_transform`
//!   (`Affine::IDENTITY`), `handle_scene` (ignores the event),
//!   `scene_semantics` (`None`: a decoration with no keyboard or accessibility
//!   identity) and `activate_scene` (does nothing).
//! - [`SceneView`] — the host widget. Owns a `Vec<N>` of scene nodes plus
//!   a viewport `Signal<Viewport>` (pan, zoom and rotation).
//!   Paint walks nodes bottom-up in z-order; hit-test walks top-down on
//!   the SAME sorted permutation (the paint/hit-test consistency
//!   ship-gate).
//!
//! # Architectural Path
//!
//! `SceneView<N: SceneNode>` is monomorphized over a single node type
//! (Path A). Heterogeneous-shape callers use a sum-type enum
//! (`EditorNode = BoxNode | ConnectorNode | ...`) and write the
//! enum-dispatch by hand. The monomorphized loop is zero-virtual-dispatch
//! in the canvas paint + hit-test hot paths. Semantic payload construction and
//! retained native controls need separate large-graph performance validation.
//!
//! # Production caller
//!
//! `examples/scene-editor` hosts a `SceneView<EditorNode>`, one sum type over
//! its box and connection nodes. With the view focused, the arrow keys pan,
//! `+` / `-` zoom about the view centre, `0` shows the content at actual size
//! (zoom 1, centred, rotation kept), and a click drives `scene_hit_test`.
//! [`SceneView`] lists every key.

#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![deny(unsafe_op_in_unsafe_fn)]
#![cfg_attr(docsrs, feature(doc_cfg))]

mod scene_node;
mod semantics;
pub use semantics::{SceneNodeId, SceneNodeSemantics};
// `MemoEq` / `ReflexiveEq` declarations for this crate's public value types —
// what makes them usable as an `openapp_signals::derived` output. Impl-only
// module; nothing to re-export.
mod memo_eq_impls;
mod scene_view;
mod viewport;

pub use scene_node::SceneNode;
pub use scene_view::{ScenePixelUnit, SceneView, SceneViewHandle, SceneViewMode};
pub use viewport::{ScrollAction, Viewport, ViewportGestures, Zoom, ZoomBounds, ZoomCurve};

mod bundled_i18n;
pub use bundled_i18n::BUNDLED_SCENE_CATALOGS;

mod widget_scene;
pub use widget_scene::{scene_view, WidgetSceneNode};

/// Workspace-only plumbing — **outside semver**, never re-exported by the
/// umbrella: the seam a composite widget in a sibling crate uses to hand out a
/// [`SceneViewHandle`] that exists before its inner [`SceneView`].
#[doc(hidden)]
pub mod __private {
    /// Attach `target` to the view `source` is attached to (a composite
    /// widget's inner SceneView), as that view's own mount would. Nothing
    /// happens when `source` is not attached.
    pub fn attach_view_handle(target: &crate::SceneViewHandle, source: &crate::SceneViewHandle) {
        target.follow(source);
    }
}
