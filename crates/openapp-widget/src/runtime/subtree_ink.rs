//! One rectangle per node that holds everything its subtree paints.
//!
//! The paint walk skips a widget's body when its declared ink misses the
//! frame's damage, but still descends into every child. With a rectangle for
//! the whole subtree it can leave the subtree alone instead.
//!
//! The rectangle rests on the contract partial repaint already rests on:
//! every node paints inside its committed rectangle grown by its declared
//! overflow. It is in the coordinates committed rectangles are in, so the
//! scroll offsets above a node move it as they move the node's own rectangle.
//! Where the contract does not say where a subtree paints (a transform, a
//! sticky edge, a remapped child list or surface), the subtree has no
//! rectangle and the walk descends as before.

use super::Runtime;
use crate::hit_test::WidgetBounds;
use crate::widget_id_map::WidgetIdMap;
use crate::WidgetArena;
use openapp_geo::space::{Committed, Rect as SpaceRect};
use openapp_geo::{Insets, WidgetId};

type CommittedRect = SpaceRect<Committed>;

/// What a subtree contributes to the rectangle of the node above it.
#[derive(Clone, Copy)]
enum Ink {
    /// Nothing is painted.
    Nothing,
    /// Everything painted lies inside left, top, right, bottom.
    Within([f32; 4]),
    /// Where it paints cannot be told from committed geometry.
    Unknown,
}

impl Ink {
    fn of(rect: CommittedRect) -> Self {
        let edges = [
            rect.origin.x,
            rect.origin.y,
            rect.origin.x + rect.size.width,
            rect.origin.y + rect.size.height,
        ];
        if edges.iter().any(|edge| !edge.is_finite()) {
            Ink::Unknown
        } else if edges[2] > edges[0] && edges[3] > edges[1] {
            Ink::Within(edges)
        } else {
            Ink::Nothing
        }
    }

    fn union(self, other: Self) -> Self {
        match (self, other) {
            (Ink::Unknown, _) | (_, Ink::Unknown) => Ink::Unknown,
            (Ink::Nothing, ink) | (ink, Ink::Nothing) => ink,
            (Ink::Within(a), Ink::Within(b)) => Ink::Within([
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[2].max(b[2]),
                a[3].max(b[3]),
            ]),
        }
    }

    /// The part inside `clip`; an unknown extent is at most the clip.
    fn clipped(self, clip: CommittedRect) -> Self {
        let Ink::Within(c) = Ink::of(clip) else {
            return match Ink::of(clip) {
                Ink::Unknown => self,
                _ => Ink::Nothing,
            };
        };
        match self {
            Ink::Nothing => Ink::Nothing,
            Ink::Unknown => Ink::Within(c),
            Ink::Within(a) => {
                let cut = [
                    a[0].max(c[0]),
                    a[1].max(c[1]),
                    a[2].min(c[2]),
                    a[3].min(c[3]),
                ];
                if cut[2] > cut[0] && cut[3] > cut[1] {
                    Ink::Within(cut)
                } else {
                    Ink::Nothing
                }
            }
        }
    }
}

/// The subtree rectangles of every node under `root` that has one.
pub(super) fn measure(
    arena: &WidgetArena,
    bounds: &WidgetBounds,
    root: WidgetId,
) -> WidgetIdMap<CommittedRect> {
    let mut out = WidgetIdMap::default();
    let mut children = Vec::new();
    visit(arena, bounds, root, &mut children, &mut out);
    out
}

/// `scratch` is the walk's one child list: each level uses the part it
/// appended and truncates it again.
fn visit(
    arena: &WidgetArena,
    bounds: &WidgetBounds,
    id: WidgetId,
    scratch: &mut Vec<WidgetId>,
    out: &mut WidgetIdMap<CommittedRect>,
) -> Ink {
    // The walk returns at once for these: nothing below is painted.
    if !arena.subtree_visible(id) {
        return Ink::Nothing;
    }
    let (Some(widget), Some(rect)) = (arena.get(id), bounds.get(id)) else {
        return Ink::Nothing;
    };
    let mapping = arena.mapping_for(id, rect);
    let (own, halo) = (widget.ink_overflow(), widget.paint_overflow());
    let grow = |a: f32, b: f32| a.max(b).max(0.0);
    let own = Ink::of(Runtime::inflate_by_overflow(
        rect,
        Insets {
            top: grow(own.top, halo.top),
            right: grow(own.right, halo.right),
            bottom: grow(own.bottom, halo.bottom),
            left: grow(own.left, halo.left),
        },
    ));
    let from = scratch.len();
    arena.structural_children(id, scratch);
    let mut below = Ink::Nothing;
    let mut at = from;
    while at < scratch.len() {
        let child = scratch[at];
        at += 1;
        // The walk passes over these.
        if matches!(arena.state(child), crate::NodeState::Overlay { .. })
            || arena.visibility(child) != crate::Visibility::Shown
        {
            continue;
        }
        let ink = stacker::maybe_grow(64 * 1024, 2 * 1024 * 1024, || {
            visit(arena, bounds, child, scratch, out)
        });
        below = below.union(ink);
    }
    scratch.truncate(from);
    // Children that do not paint where their rectangles say.
    if !mapping.transform.is_identity()
        || mapping.skip
        || mapping.surface.is_some()
        || (mapping.scroll.is_none() && !arena.mappings.paints_in_place(id))
    {
        below = Ink::Unknown;
    }
    // A viewport paints its content, moved by its offset, inside its clip;
    // a clipping node paints its children inside its band.
    if mapping.scroll.is_some() {
        let clip = crate::paint::scroll_clip(arena, id, rect).unwrap_or_else(|bounds| bounds);
        below = Ink::Unknown.clipped(clip);
    } else if let Some(clip) = mapping.clip {
        below = below.clipped(clip.band);
    }
    // A sticky node is painted by the viewport above it, at its pinned place.
    let ink = if mapping.sticky.is_some() {
        Ink::Unknown
    } else {
        own.union(below)
    };
    if let Ink::Within([left, top, right, bottom]) = ink {
        out.insert(
            id,
            CommittedRect::new(left, top, right - left, bottom - top),
        );
    }
    ink
}
