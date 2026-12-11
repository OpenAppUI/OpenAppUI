//! Validation precedes allocation or execution; plans own immutable snapshots.
use super::{
    scene::pixel_count, Node, NodeId, NodeKind, Raster, Resources, Scene, SceneError, Shape,
};
use crate::{BackdropMaterial, CompositionIsolation};
use openapp_geo::{
    space::{Local, Point},
    Affine,
};
use std::collections::{BTreeMap, BTreeSet};

/// Stable semantic trace, independent of input storage order and allocations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TraceEvent {
    /// Sample previously composed pixels in the named enclosing isolated scope.
    Backdrop {
        /// Material owner.
        node: NodeId,
        /// None is the window root.
        scope: Option<NodeId>,
    },
    /// Begin a transparent group, later composited once.
    BeginGroup(NodeId),
    /// Replay one UI span.
    Segment(NodeId),
    /// Read one viewport output.
    Viewport(NodeId),
    /// Composite a group's combined foreground and material once.
    EndGroup(NodeId),
}

#[derive(Clone, Debug)]
pub(super) struct Mask {
    pub shape: Shape,
    pub inverse: Affine,
}
impl Mask {
    pub fn local(&self, x: f32, y: f32) -> Point<Local> {
        self.inverse.transform_point(Point::new(x, y))
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        let p = self.local(x, y);
        let rect = self.shape.bounds;
        if !rect.contains(p) {
            return false;
        }
        let r = self.shape.radius;
        if r == 0. {
            return true;
        }
        let cx =
            p.x.clamp(rect.origin.x + r, rect.origin.x + rect.size.width - r);
        let cy =
            p.y.clamp(rect.origin.y + r, rect.origin.y + rect.size.height - r);
        (p.x - cx).powi(2) + (p.y - cy).powi(2) <= r * r
    }
}
#[derive(Clone, Debug)]
pub(super) struct MaterialPass {
    pub material: BackdropMaterial,
    pub coverage: Vec<Mask>,
}
#[derive(Clone, Debug)]
pub(super) enum Pass<T> {
    Begin {
        opacity: f32,
        backdrop: Option<MaterialPass>,
    },
    Backdrop(MaterialPass),
    Draw {
        resource: T,
        output: Mask,
        coverage: Vec<Mask>,
    },
    End,
}
/// Validated immutable schedule. Construct only with [`plan`].
#[derive(Clone, Debug)]
pub struct Plan<T = Raster> {
    device_generation: u64,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) scale: f32,
    pub(super) passes: Vec<Pass<T>>,
    pub(super) max_layers: usize,
    trace: Vec<TraceEvent>,
}
impl<T> Plan<T> {
    /// Session generation validated with this plan; a GPU executor must compare
    /// it with its current session before using any captured resources.
    pub fn device_generation(&self) -> u64 {
        self.device_generation
    }
    /// Ordered semantic operations suitable for deterministic assertions.
    pub fn trace(&self) -> &[TraceEvent] {
        &self.trace
    }
    /// Maximum simultaneously open isolated groups, excluding the window root.
    pub fn max_isolated_depth(&self) -> usize {
        self.max_layers
    }
}

/// Validate the entire scene and freeze its schedule and resource references.
/// No GPU work, user callbacks or reference pixel allocations occur here.
pub fn plan<T: Clone>(scene: &Scene, resources: &Resources<T>) -> Result<Plan<T>, SceneError> {
    pixel_count(scene.width, scene.height)?;
    if !scene.scale.is_finite() || scene.scale <= 0. {
        return Err(SceneError::InvalidGeometry);
    }
    if scene.nodes.len() > 10_000 {
        return Err(SceneError::ResourceLimit);
    }
    let mut nodes = BTreeMap::new();
    for node in &scene.nodes {
        if nodes.insert(node.id, node).is_some() {
            return Err(SceneError::DuplicateNode(node.id));
        }
    }
    let mut builder = Builder {
        scene,
        resources,
        nodes,
        seen: BTreeSet::new(),
        out: Plan {
            device_generation: scene.device_generation,
            width: scene.width,
            height: scene.height,
            scale: scene.scale,
            passes: Vec::new(),
            trace: Vec::new(),
            max_layers: 0,
        },
    };
    for &root in &scene.roots {
        builder.visit(
            root,
            Affine::scale(scene.scale, scene.scale),
            &[],
            None,
            0,
            0,
        )?;
    }
    if let Some(id) = builder.nodes.keys().find(|id| !builder.seen.contains(id)) {
        return Err(SceneError::UnreachableNode(*id));
    }
    Ok(builder.out)
}
struct Builder<'a, T> {
    scene: &'a Scene,
    resources: &'a Resources<T>,
    nodes: BTreeMap<NodeId, &'a Node>,
    seen: BTreeSet<NodeId>,
    out: Plan<T>,
}
impl<T: Clone> Builder<'_, T> {
    fn visit(
        &mut self,
        id: NodeId,
        parent: Affine,
        ancestors: &[Mask],
        scope: Option<NodeId>,
        depth: usize,
        layers: usize,
    ) -> Result<(), SceneError> {
        if depth > 128 {
            return Err(SceneError::ResourceLimit);
        }
        if !self.seen.insert(id) {
            return Err(SceneError::ReusedNode(id));
        }
        let node = *self.nodes.get(&id).ok_or(SceneError::MissingNode(id))?;
        let world = parent.compose(node.transform);
        let [a, b, c, d, _, _] = world.as_array();
        if !world.as_array().iter().all(|v| v.is_finite()) || !(a * d - b * c).is_finite() {
            return Err(SceneError::InvalidTransform(id));
        }
        let inverse = world
            .invert()
            .filter(|m| m.as_array().iter().all(|v| v.is_finite()))
            .ok_or(SceneError::InvalidTransform(id))?;
        let output = Mask {
            shape: valid_shape(node.shape)?,
            inverse,
        };
        let mut coverage = ancestors.to_vec();
        coverage.push(output.clone());
        if let Some(clip) = node.clip {
            coverage.push(Mask {
                shape: valid_shape(clip)?,
                inverse,
            });
        }
        let opacity = if node.opacity.is_nan() {
            1.
        } else {
            node.opacity.clamp(0., 1.)
        };
        let isolated = opacity != 1. || node.isolation == CompositionIsolation::Isolate;
        let backdrop = node.material.is_enabled().then(|| MaterialPass {
            material: node.material,
            coverage: coverage.clone(),
        });
        if backdrop.is_some() {
            self.out
                .trace
                .push(TraceEvent::Backdrop { node: id, scope });
        }
        if isolated {
            self.out.trace.push(TraceEvent::BeginGroup(id));
            self.out.passes.push(Pass::Begin { opacity, backdrop });
            self.out.max_layers = self.out.max_layers.max(layers + 1);
        } else if let Some(material) = backdrop {
            self.out.passes.push(Pass::Backdrop(material));
        }
        match &node.kind {
            NodeKind::Group(children) => {
                for &child in children {
                    self.visit(
                        child,
                        world,
                        &coverage,
                        if isolated { Some(id) } else { scope },
                        depth + 1,
                        layers + usize::from(isolated),
                    )?;
                }
            }
            NodeKind::Segment(resource) | NodeKind::Viewport(resource) => {
                if resource.device_generation != self.scene.device_generation {
                    return Err(SceneError::StaleDevice(*resource));
                }
                let raster = self
                    .resources
                    .get(resource)
                    .ok_or(SceneError::MissingResource(*resource))?
                    .clone();
                self.out.trace.push(match node.kind {
                    NodeKind::Segment(_) => TraceEvent::Segment(id),
                    _ => TraceEvent::Viewport(id),
                });
                self.out.passes.push(Pass::Draw {
                    resource: raster,
                    output,
                    coverage,
                });
            }
        }
        if isolated {
            self.out.passes.push(Pass::End);
            self.out.trace.push(TraceEvent::EndGroup(id));
        }
        Ok(())
    }
}
fn valid_shape(mut shape: Shape) -> Result<Shape, SceneError> {
    let b = shape.bounds;
    if ![
        b.origin.x,
        b.origin.y,
        b.size.width,
        b.size.height,
        shape.radius,
        b.origin.x + b.size.width,
        b.origin.y + b.size.height,
    ]
    .iter()
    .all(|v| v.is_finite())
        || b.size.width < 0.
        || b.size.height < 0.
        || shape.radius < 0.
    {
        return Err(SceneError::InvalidGeometry);
    }
    shape.radius = b.normalized_corner_radius(shape.radius);
    Ok(shape)
}
