//! Immutable inputs and framework-owned scene identities.
use super::{color, LinearRgba};
use crate::{BackdropMaterial, Color, CompositionIsolation};
use openapp_geo::{
    space::{Local, Rect},
    Affine,
};
use std::{collections::BTreeMap, sync::Arc};

/// Mounted identity; recycling a slot requires a new generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct NodeId {
    /// Stable slot within a mounted scene.
    pub slot: u64,
    /// Generation of this mounted slot.
    pub generation: u32,
}
/// Content identity scoped to a device session generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ResourceId {
    /// Stable content slot.
    pub slot: u64,
    /// Content generation; stale recordings cannot alias recycled slots.
    pub generation: u32,
    /// Device generation producing this resource.
    pub device_generation: u64,
}
/// Local shape used for output coverage and explicit clipping.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    /// Bounds in the node's local coordinate system.
    pub bounds: Rect<Local>,
    /// Uniform corner radius, normalized against the bounds during planning.
    pub radius: f32,
}
impl Shape {
    /// A rectangular output shape.
    pub fn rect(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            bounds: Rect::new(x, y, width, height),
            radius: 0.,
        }
    }
}
/// Ordered semantic operation, independent of texture allocation.
#[derive(Clone, Debug)]
pub enum NodeKind {
    /// Immutable raster of a recorded 2D span.
    Segment(ResourceId),
    /// Compositor-owned viewport output, or its declared fallback snapshot.
    Viewport(ResourceId),
    /// Ordered child operations; opacity applies to the combined group once.
    Group(Vec<NodeId>),
}
/// One scene operation. Transforms compose parent-after-local.
#[derive(Clone, Debug)]
pub struct Node {
    /// Unique mounted identity.
    pub id: NodeId,
    /// Leaf output or group allocation bounds. Groups clip to this shape.
    pub shape: Shape,
    /// Transform relative to the enclosing node.
    pub transform: Affine,
    /// Additional local clip; intersected with every ancestor clip.
    pub clip: Option<Shape>,
    /// Whole-operation opacity; normalized exactly like existing style opacity.
    pub opacity: f32,
    /// Backdrop scope policy.
    pub isolation: CompositionIsolation,
    /// Backdrop drawn before this operation's foreground.
    pub material: BackdropMaterial,
    /// Content or ordered group children.
    pub kind: NodeKind,
}
impl Node {
    /// Construct an opaque, untransformed operation with no material or extra clip.
    pub fn new(id: NodeId, shape: Shape, kind: NodeKind) -> Self {
        Self {
            id,
            shape,
            kind,
            transform: Affine::IDENTITY,
            clip: None,
            opacity: 1.,
            isolation: CompositionIsolation::Auto,
            material: BackdropMaterial::NONE,
        }
    }
}
/// One full window's ordered composition input.
#[derive(Clone, Debug)]
pub struct Scene {
    /// Physical output width.
    pub width: u32,
    /// Physical output height.
    pub height: u32,
    /// Logical-to-physical pixel scale.
    pub scale: f32,
    /// Current device generation; all referenced resources must match.
    pub device_generation: u64,
    /// Root operations in paint order, including detached roots/popups.
    pub roots: Vec<NodeId>,
    /// Nodes; storage order does not affect rendering order.
    pub nodes: Vec<Node>,
}
/// Immutable CPU raster used by the reference executor.
#[derive(Clone, Debug)]
pub struct Raster {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) pixels: Arc<[LinearRgba]>,
}
impl Raster {
    /// Decode validated sRGB-encoded premultiplied RGBA bytes exactly once.
    pub fn from_encoded_premultiplied(
        width: u32,
        height: u32,
        pixels: &[[u8; 4]],
    ) -> Result<Self, SceneError> {
        if pixel_count(width, height)? != pixels.len()
            || pixels.iter().any(|p| p[..3].iter().any(|&v| v > p[3]))
        {
            return Err(SceneError::InvalidRaster);
        }
        Ok(Self {
            width,
            height,
            pixels: pixels.iter().copied().map(color::from_encoded).collect(),
        })
    }
    /// An immutable solid-color reference resource.
    pub fn solid(width: u32, height: u32, color: Color) -> Result<Self, SceneError> {
        Ok(Self {
            width,
            height,
            pixels: vec![color::from_color(color); pixel_count(width, height)?].into(),
        })
    }
}
/// Resources keyed by complete identity, never by slot alone.
pub type Resources<T = Raster> = BTreeMap<ResourceId, T>;

/// Deterministic validation or reference-resource failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SceneError {
    /// Invalid size, scale, bounds or radius.
    InvalidGeometry,
    /// Nonfinite, singular or numerically noninvertible transform.
    InvalidTransform(NodeId),
    /// A complete node ID appears more than once in storage.
    DuplicateNode(NodeId),
    /// A child/root names a missing or stale node generation.
    MissingNode(NodeId),
    /// A node was reached twice: a cycle or multiply-owned child.
    ReusedNode(NodeId),
    /// Node storage includes an unreachable operation.
    UnreachableNode(NodeId),
    /// A referenced immutable content resource is absent.
    MissingResource(ResourceId),
    /// Resource belongs to a previous device generation.
    StaleDevice(ResourceId),
    /// Raster dimensions or encoded premultiplication are invalid.
    InvalidRaster,
    /// Explicit reference size, depth, memory or blur-support budget exceeded.
    ResourceLimit,
    /// Invalid frame lifecycle transition or stale session generation.
    InvalidFrameTransition,
}
impl std::fmt::Display for SceneError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for SceneError {}
pub(super) fn pixel_count(width: u32, height: u32) -> Result<usize, SceneError> {
    let count = u64::from(width) * u64::from(height);
    if width == 0 || height == 0 {
        return Err(SceneError::InvalidGeometry);
    }
    if count > 16_777_216 {
        return Err(SceneError::ResourceLimit);
    }
    Ok(count as usize)
}
