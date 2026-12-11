//! [`DockArea`] layout persistence: the [`LayoutSnapshot`] value and the
//! [`DockLayout::to_snapshot`] / [`DockLayout::restore`] round trip.
//!
//! `WIDGETS.md:2425` mandates "layout persistence to a serializable
//! `LayoutSnapshot` value ... the framework does not dictate where snapshots
//! live". This module ships exactly that: a self-contained, serializable mirror
//! of the [`DockLayout`] `DockNode` tree that the framework PRODUCES
//! ([`DockLayout::to_snapshot`]) and RECONSTRUCTS from ([`DockLayout::restore`]),
//! so an app can save a user's dock arrangement across sessions and restore it at
//! startup.
//!
//! # What round-trips (the load-bearing arrangement state)
//!
//! [`LayoutSnapshot`] is a serializable mirror of the [`DockLayout`] tree
//! ([`super::layout_tree`]). EVERY field that affects the resolved per-panel rects
//! round-trips, or the resolved-geometry behavioral assertion REDs:
//!
//! - `Split { axis, children }` → the split **axis** + each child's **NON-UNIFORM
//!   `weight`** + the recursive child sub-tree (the weights are the per-pane
//!   extent ratios [`DockLayout::carve_regions`] divides by — dropping them
//!   collapses a restore to an even split → rects diverge by the weight delta).
//! - `Tabbed { panels, active }` → the tabified **panel order** + the **`active`
//!   tab index VALUE** (read via `active.peek()` — a pure value read, NOT a
//!   tracking subscription; `to_snapshot` runs outside any layout pass). On
//!   restore a FRESH `Signal::new(active)` is minted (a snapshot can not carry a
//!   live `Signal` handle — it carries the index value).
//! - `Leaf(id)` → the panel identity ([`DockPanelId`]) at that leaf.
//! - `Float { panel, rect, base }` → the float region + which panel floats + the
//!   docked base sub-tree (round-tripped if present; orthogonal to the split/tab
//!   geometry the headline witness drives).
//!
//! # Panel identity (the one genuine design decision)
//!
//! A snapshot can not serialize the panels themselves (they hold app `Widget`
//! content). It serializes the stable per-panel identity — the [`DockPanelId`]
//! (`Copy + Eq`, the SAME id `DragSource`/`DropTarget` use). `restore`
//! reconstructs the tree SHAPE keyed on those ids; the app supplies the same
//! `DockPanel`s (same ids) when building the fresh `DockArea`, so each id re-homes
//! to its saved region. A saved id absent from the rebuilt DockArea (forward/back
//! compat) is simply a leaf the app does not add a panel for — never a panic.
//!
//! # Serialization (self-contained length-prefixed bytes — NO new dep)
//!
//! [`LayoutSnapshot::to_bytes`] / [`LayoutSnapshot::from_bytes`] use the EXACT
//! precedent the `Preferences` store ships (`preferences.rs:206-245`): a
//! hand-written `MAGIC(4) ++ VERSION(1) ++ records` encoder over `Vec<u8>` +
//! `u32::to_le_bytes`, ZERO dependencies. A corrupt blob decodes to
//! [`LayoutSnapshotError::Malformed`] and a blob of another format version to
//! [`LayoutSnapshotError::Unsupported`] (graceful — never a panic), so an app
//! falls back to the DockArea's default arrangement KNOWING why. This
//! keeps `openapp-widgets`
//! serde-free and the snapshot a plain `Vec<u8>` the app stores anywhere (e.g.
//! the `Preferences` KV store under `app_data_dir(app_id)`) — but this
//! module takes **NO hard dependency** on `Preferences` / `persisted_signal`: the
//! framework does not dictate where snapshots live.
//!
//! # Self-managing, NOT a reactive subtree-swap (react-gap P0)
//!
//! This module touches NO rendering path — `to_snapshot` / `restore` /
//! `LayoutSnapshot` are pure value transforms. An app seeds a fresh `DockArea`'s
//! `Signal<DockLayout>` with `DockLayout::restore(&snap)`; the `DockArea`'s
//! `structural_placement` then reads `self.layout.get()` in its OWN layout pass
//! (the self-managing mechanism) to carve the regions. There is no
//! `dynamic()`/`show`/`for_each` reactive-swap node anywhere.

type Rect = openapp_geo::space::Rect<openapp_geo::space::Local>;
use openapp_signals::Signal;

use super::layout_tree::{DockAxis, DockLayout, DockNode, DockPanelId};

/// **A self-contained, serializable snapshot of a [`DockLayout`] arrangement.**
///
/// Captures the FULL tree shape — split axis + NON-UNIFORM weights + tabified-slot
/// panel order + active-tab index + float regions — keyed on the stable
/// [`DockPanelId`]. The framework PRODUCES it ([`DockLayout::to_snapshot`]) and
/// RECONSTRUCTS from it ([`DockLayout::restore`]); the app decides where it lives
/// (serialize with [`LayoutSnapshot::to_bytes`], store the bytes anywhere, decode
/// with [`LayoutSnapshot::from_bytes`]).
#[derive(Clone, Debug, PartialEq)]
pub struct LayoutSnapshot {
    /// The serializable mirror of the live [`DockLayout`] tree root (no `Signal`
    /// handles — the `Tabbed` active index is captured as a plain `usize` value).
    root: SnapshotNode,
}

/// The private serializable mirror of one [`DockLayout`] node. A plain value tree
/// (no `Signal<usize>` handle: the `Tabbed` active index is a `usize` value, minted
/// into a FRESH `Signal::new` on restore).
#[derive(Clone, Debug, PartialEq)]
enum SnapshotNode {
    /// Mirror of [`DockLayout::Leaf`].
    Leaf(DockPanelId),
    /// Mirror of [`DockLayout::Split`] — axis + per-child `(sub-node, weight)`.
    Split {
        axis: DockAxis,
        children: Vec<(SnapshotNode, f32)>,
    },
    /// Mirror of [`DockLayout::Tabbed`] — the panel order + the active index VALUE.
    Tabbed {
        panels: Vec<DockPanelId>,
        active: usize,
    },
    /// Mirror of [`DockLayout::Float`] — the floated panel + its float rect + the
    /// docked base sub-tree.
    Float {
        panel: DockPanelId,
        rect: Rect,
        base: Box<SnapshotNode>,
    },
}

impl LayoutSnapshot {
    /// Encode the snapshot into a self-contained `Vec<u8>` an app stores anywhere
    /// (e.g. `Preferences::set_bytes("dock_layout", snap.to_bytes())`).
    ///
    /// The format is the `Preferences` length-prefixed precedent
    /// (`preferences.rs:206`): `MAGIC(4) ++ VERSION(1) ++ encoded-tree`, pure
    /// `Vec<u8>` + `u32`/`f32`/`u64` little-endian — ZERO dependencies.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(SNAPSHOT_MAGIC);
        out.push(SNAPSHOT_VERSION);
        encode_node(&self.root, &mut out);
        out
    }

    /// Decode a snapshot from bytes produced by [`Self::to_bytes`]. Never panics.
    ///
    /// - A blob of another format version is
    ///   [`LayoutSnapshotError::Unsupported`], and the
    ///   `dock::snapshot_unsupported` trace event records it (fields `found`,
    ///   `supported`), so a layout reset is visible rather than silent.
    /// - A short, foreign, truncated or corrupt blob is
    ///   [`LayoutSnapshotError::Malformed`].
    ///
    /// Either way the app falls back to the DockArea's default arrangement.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, LayoutSnapshotError> {
        // Header: 4-byte magic + 1-byte version. Too short or the wrong magic is
        // not a dock snapshot at all ⇒ Malformed.
        if bytes.len() < 5 || &bytes[0..4] != SNAPSHOT_MAGIC {
            return Err(LayoutSnapshotError::Malformed);
        }
        if bytes[4] != SNAPSHOT_VERSION {
            openapp_trace::event!("dock::snapshot_unsupported",
                "level" => "warn", "found" => u64::from(bytes[4]), "supported" => u64::from(SNAPSHOT_VERSION));
            return Err(LayoutSnapshotError::Unsupported {
                found: bytes[4],
                supported: SNAPSHOT_VERSION,
            });
        }
        let mut cursor = 5usize;
        // Seed the recursion depth at 0; `decode_node` increments at each
        // recursive descent and bails to `None` past `MAX_DECODE_DEPTH` so an
        // attacker blob of deeply-nested `Split`/`Float` records can NOT
        // stack-overflow the process (the documented "corrupt blob ⇒ None, never
        // a panic" contract — DOCK-CORE #1).
        let root = decode_node(bytes, &mut cursor, 0).ok_or(LayoutSnapshotError::Malformed)?;
        if cursor != bytes.len() {
            return Err(LayoutSnapshotError::Malformed);
        }
        Ok(LayoutSnapshot { root })
    }
}

/// Why [`LayoutSnapshot::from_bytes`] did not produce a snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutSnapshotError {
    /// The blob is a dock layout in a format version this build does not read.
    /// The app restores its default arrangement; the CHANGELOG records each
    /// version bump and whether it migrates or resets.
    #[non_exhaustive]
    Unsupported {
        /// The version byte the blob carries.
        found: u8,
        /// The version this build reads and writes.
        supported: u8,
    },
    /// The bytes are not a dock layout snapshot, or are truncated or corrupt.
    Malformed,
}

impl std::fmt::Display for LayoutSnapshotError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported { found, supported } => write!(
                f,
                "dock layout snapshot version {found} is not supported (this build reads version {supported})"
            ),
            Self::Malformed => f.write_str("not a dock layout snapshot, or a truncated or corrupt one"),
        }
    }
}

impl std::error::Error for LayoutSnapshotError {}

impl DockLayout {
    /// Edit a persisted snapshot directly through the existing layout binding:
    /// the adapter behind [`DockArea::layout_snapshot`](crate::DockArea::layout_snapshot),
    /// the one public door (a writable binding over the caller's state never
    /// leaves the crate). `snapshot` can be a field projected from a workspace
    /// model. Structural
    /// edits and active-tab writes update that model synchronously, without a
    /// mirrored live-layout signal or a save effect. Sibling model fields remain
    /// intact. Restoring a snapshot with [`Self::restore`] still creates independent
    /// live state; this adapter deliberately keeps the snapshot authoritative.
    ///
    /// Retained tab bindings refuse writes if their path no longer identifies
    /// the same ordered panel group. Newly read layouts bind the new structure.
    /// Gesture ownership and write refusals are delegated to the source binding.
    pub(crate) fn bind_snapshot(
        snapshot: impl Into<openapp_signals::SignalBinding<LayoutSnapshot>>,
    ) -> openapp_signals::SignalBinding<Self> {
        use openapp_signals::{SignalBinding, SignalEdit};
        let source = snapshot.into();
        let tracked = source.clone();
        let untracked = source.clone();
        let writer = source.clone();
        SignalBinding::with_accessors(
            move || restore_bound_node(&tracked.get().root, &tracked, &mut Vec::new()),
            move || restore_bound_node(&untracked.peek().root, &untracked, &mut Vec::new()),
            move |layout: Self| writer.set_if_changed(layout.to_snapshot()),
        )
        .with_edit(move || {
            let edit = source.begin_edit()?;
            let binding = Self::bind_snapshot(edit.binding().clone());
            Some(SignalEdit::new(binding, move |commit| {
                if commit {
                    edit.commit();
                } else {
                    edit.cancel();
                }
            }))
        })
    }

    /// **Capture the FULL current arrangement into a serializable
    /// [`LayoutSnapshot`].**
    ///
    /// Walks the live [`DockLayout`] tree, capturing axis + NON-UNIFORM weights for
    /// every `Split`, panel order + the active index VALUE (`active.peek()`) for
    /// every `Tabbed`, and the `DockPanelId` for every `Leaf`/`Float`. A pure
    /// value→value transform — no mount, no `Runtime`, no `Signal` write, and no
    /// tracking subscription (`peek()`, not `get()`).
    pub fn to_snapshot(&self) -> LayoutSnapshot {
        LayoutSnapshot {
            root: snapshot_node(self),
        }
    }

    /// **Reconstruct a [`DockLayout`] from a [`LayoutSnapshot`].**
    ///
    /// Associated constructor (NOT `&mut self`) so a FRESH `DockArea` can be built
    /// from a saved snapshot at startup: the caller passes the result to
    /// [`dock_area`](crate::dock_area) (or binds it with
    /// [`DockArea::layout`](crate::DockArea::layout)). Rebuilds the tree SHAPE (axis,
    /// NON-UNIFORM weights, tab order, AND active tab) keyed on [`DockPanelId`].
    /// Each `Tabbed` slot's `active` is a
    /// [`SignalBinding<usize>`](openapp_signals::SignalBinding) over a new signal
    /// that holds the saved index: a snapshot carries the index value, never a
    /// live binding, so the restored tree shares no tab state with the tree the
    /// snapshot was taken from.
    pub fn restore(snapshot: &LayoutSnapshot) -> DockLayout {
        restore_node(&snapshot.root)
    }
}

/// Walk the live [`DockLayout`] tree into its serializable [`SnapshotNode`] mirror
/// (the `to_snapshot` recursion). Reads the `Tabbed` active index via
/// `active.peek()` — the read-WITHOUT-subscribe path (a snapshot capture must not
/// register a tracking edge; it runs outside any layout pass).
fn snapshot_node(node: &DockLayout) -> SnapshotNode {
    match node {
        DockLayout::Leaf(id) => SnapshotNode::Leaf(*id),
        DockLayout::Split { axis, children } => SnapshotNode::Split {
            axis: *axis,
            children: children
                .iter()
                .map(|child| (snapshot_node(&child.layout), child.weight))
                .collect(),
        },
        DockLayout::Tabbed { panels, active } => SnapshotNode::Tabbed {
            panels: panels.clone(),
            // VALUE capture — `peek()` reads the active index without subscribing
            // (the hand-written `DockLayout::Debug`/`PartialEq` use the same path).
            active: active.peek(),
        },
        DockLayout::Float { panel, rect, base } => SnapshotNode::Float {
            panel: *panel,
            rect: *rect,
            base: Box::new(snapshot_node(base)),
        },
    }
}

/// Rebuild a live [`DockLayout`] from its serializable [`SnapshotNode`] mirror (the
/// `restore` recursion). Each `Tabbed` slot mints a FRESH `Signal::new(active)`
/// from the saved index value.
fn restore_node(snap: &SnapshotNode) -> DockLayout {
    match snap {
        SnapshotNode::Leaf(id) => DockLayout::Leaf(*id),
        SnapshotNode::Split { axis, children } => DockLayout::Split {
            axis: *axis,
            children: children
                .iter()
                .map(|(child, weight)| DockNode::new(restore_node(child), *weight))
                .collect(),
        },
        SnapshotNode::Tabbed { panels, active } => DockLayout::Tabbed {
            panels: panels.clone(),
            // FRESH signal holding the saved active-tab index — so the restored
            // DockArea's carve activates the SAME tab the snapshot captured (a stub
            // that dropped `active` and activated tab #0 would diverge the visible
            // panel's rect → re-RED, AP#18).
            active: Signal::new(*active).into(),
        },
        SnapshotNode::Float { panel, rect, base } => DockLayout::Float {
            panel: *panel,
            rect: *rect,
            base: Box::new(restore_node(base)),
        },
    }
}

// Paths address structure, while the expected ordered panel IDs protect retained
// tab handles from redirecting writes when that structure is replaced.
fn snapshot_at_path_mut<'a>(
    node: &'a mut SnapshotNode,
    path: &[usize],
) -> Option<&'a mut SnapshotNode> {
    let Some((&index, tail)) = path.split_first() else {
        return Some(node);
    };
    match node {
        SnapshotNode::Split { children, .. } => {
            snapshot_at_path_mut(&mut children.get_mut(index)?.0, tail)
        }
        SnapshotNode::Float { base, .. } if index == 0 => snapshot_at_path_mut(base, tail),
        _ => None,
    }
}
fn snapshot_at_path<'a>(node: &'a SnapshotNode, path: &[usize]) -> Option<&'a SnapshotNode> {
    let Some((&index, tail)) = path.split_first() else {
        return Some(node);
    };
    match node {
        SnapshotNode::Split { children, .. } => snapshot_at_path(&children.get(index)?.0, tail),
        SnapshotNode::Float { base, .. } if index == 0 => snapshot_at_path(base, tail),
        _ => None,
    }
}
fn restore_bound_node(
    node: &SnapshotNode,
    source: &openapp_signals::SignalBinding<LayoutSnapshot>,
    path: &mut Vec<usize>,
) -> DockLayout {
    match node {
        SnapshotNode::Leaf(id) => DockLayout::Leaf(*id),
        SnapshotNode::Split { axis, children } => DockLayout::Split {
            axis: *axis,
            children: children
                .iter()
                .enumerate()
                .map(|(i, (child, weight))| {
                    path.push(i);
                    let layout = restore_bound_node(child, source, path);
                    path.pop();
                    DockNode::new(layout, *weight)
                })
                .collect(),
        },
        SnapshotNode::Tabbed { panels, active } => {
            let read_path = path.clone();
            let write_path = path.clone();
            let read_panels = panels.clone();
            let write_panels = panels.clone();
            let fallback = *active;
            let active = source.project(
                move |snapshot| match snapshot_at_path(&snapshot.root, &read_path) {
                    Some(SnapshotNode::Tabbed { panels, active }) if panels == &read_panels => {
                        *active
                    }
                    _ => fallback,
                },
                move |snapshot, value| {
                    if let Some(SnapshotNode::Tabbed { panels, active }) =
                        snapshot_at_path_mut(&mut snapshot.root, &write_path)
                    {
                        if panels == &write_panels {
                            *active = value;
                        }
                    }
                },
            );
            DockLayout::Tabbed {
                panels: panels.clone(),
                active,
            }
        }
        SnapshotNode::Float { panel, rect, base } => {
            path.push(0);
            let base = restore_bound_node(base, source, path);
            path.pop();
            DockLayout::Float {
                panel: *panel,
                rect: *rect,
                base: Box::new(base),
            }
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Self-contained length-prefixed encode/decode (the `preferences.rs:206-245`
// precedent: MAGIC ++ VERSION ++ records, pure Vec<u8> + little-endian — NO dep).
//
// Tag bytes discriminate the node variants. `from_bytes` degrades a
// corrupt/truncated/unknown blob to `None` (every read is bounds-checked; a short
// read short-circuits with `?`), so a stale/foreign snapshot never panics.
// ─────────────────────────────────────────────────────────────────────────

/// 4-byte magic identifying a `LayoutSnapshot` blob (`b"OADK"` — OpenApp DocK).
const SNAPSHOT_MAGIC: &[u8; 4] = b"OADK";
/// Format version.
///
/// Version policy (audit decision 12; docs/CRATES.md, "Persisted formats"): it
/// stays `1` while the encoding stays the same bytes. An encoding change bumps
/// it, and the bump either keeps a decoder for the old version (migration) or is
/// a CHANGELOG "Persisted formats" line documenting the reset. A blob of any
/// other version decodes to [`LayoutSnapshotError::Unsupported`] with a
/// `dock::snapshot_unsupported` trace event, never a silent default.
/// (`DockPanelId` became a newtype over the same `u64`, so its encoding, and
/// this version, did not change.)
const SNAPSHOT_VERSION: u8 = 1;

// Node-variant tag bytes.
const TAG_LEAF: u8 = 0;
const TAG_SPLIT: u8 = 1;
const TAG_TABBED: u8 = 2;
const TAG_FLOAT: u8 = 3;

// Axis tag bytes.
const AXIS_HORIZONTAL: u8 = 0;
const AXIS_VERTICAL: u8 = 1;

/// Encode one [`SnapshotNode`] (recursive). Counts are `u32`, panel ids `u64`,
/// weights/rect components `f32`, all little-endian (the `preferences.rs` style).
fn encode_node(node: &SnapshotNode, out: &mut Vec<u8>) {
    match node {
        SnapshotNode::Leaf(id) => {
            out.push(TAG_LEAF);
            out.extend_from_slice(&id.encoded().to_le_bytes());
        }
        SnapshotNode::Split { axis, children } => {
            out.push(TAG_SPLIT);
            out.push(encode_axis(*axis));
            out.extend_from_slice(&(children.len() as u32).to_le_bytes());
            for (child, weight) in children {
                out.extend_from_slice(&weight.to_le_bytes());
                encode_node(child, out);
            }
        }
        SnapshotNode::Tabbed { panels, active } => {
            out.push(TAG_TABBED);
            out.extend_from_slice(&(*active as u64).to_le_bytes());
            out.extend_from_slice(&(panels.len() as u32).to_le_bytes());
            for &p in panels {
                out.extend_from_slice(&p.encoded().to_le_bytes());
            }
        }
        SnapshotNode::Float { panel, rect, base } => {
            out.push(TAG_FLOAT);
            out.extend_from_slice(&panel.encoded().to_le_bytes());
            out.extend_from_slice(&rect.origin.x.to_le_bytes());
            out.extend_from_slice(&rect.origin.y.to_le_bytes());
            out.extend_from_slice(&rect.size.width.to_le_bytes());
            out.extend_from_slice(&rect.size.height.to_le_bytes());
            encode_node(base, out);
        }
    }
}

/// Decode one [`SnapshotNode`] from `bytes` at `*cursor`, advancing the cursor.
/// Returns `None` on any truncation / unknown tag / non-finite numeric / depth
/// overflow (graceful degrade — never a panic).
///
/// `depth` is the current nesting level; each recursive descent into a child
/// (`Split` child / `Float` base) is entered at `depth + 1`. Once `depth`
/// exceeds [`MAX_DECODE_DEPTH`] the decode bails to `None` BEFORE recursing, so
/// an attacker-controlled blob of deeply-nested records can NOT overflow the
/// stack and abort the process (DOCK-CORE #1). The bound is generous (far above
/// any realistic user arrangement, far below the ~150k overflow point), so it
/// rejects ONLY pathological depth.
fn decode_node(bytes: &[u8], cursor: &mut usize, depth: usize) -> Option<SnapshotNode> {
    // Depth gate — refuse to recurse past the bound (the #1 stack-overflow
    // defense). Checked at ENTRY so the very first over-deep frame short-circuits
    // before any further `decode_node` call is made.
    if depth > MAX_DECODE_DEPTH {
        return None;
    }
    let tag = read_u8(bytes, cursor)?;
    match tag {
        TAG_LEAF => Some(SnapshotNode::Leaf(DockPanelId::from_encoded(read_u64(
            bytes, cursor,
        )?))),
        TAG_SPLIT => {
            let axis = decode_axis(read_u8(bytes, cursor)?)?;
            let n = read_u32(bytes, cursor)? as usize;
            let mut children = Vec::with_capacity(n.min(MAX_DECODE_CHILDREN));
            for _ in 0..n {
                let weight = read_f32(bytes, cursor)?;
                // Reject a non-finite weight (a +Inf/NaN round-trip would drive a
                // NaN-positioned panel — DOCK-CORE #11). Graceful None per the
                // documented contract.
                if !weight.is_finite() {
                    return None;
                }
                let child = decode_node(bytes, cursor, depth + 1)?;
                children.push((child, weight));
            }
            Some(SnapshotNode::Split { axis, children })
        }
        TAG_TABBED => {
            let active = read_u64(bytes, cursor)? as usize;
            let n = read_u32(bytes, cursor)? as usize;
            let mut panels = Vec::with_capacity(n.min(MAX_DECODE_CHILDREN));
            for _ in 0..n {
                panels.push(DockPanelId::from_encoded(read_u64(bytes, cursor)?));
            }
            Some(SnapshotNode::Tabbed { panels, active })
        }
        TAG_FLOAT => {
            let panel = DockPanelId::from_encoded(read_u64(bytes, cursor)?);
            let x = read_f32(bytes, cursor)?;
            let y = read_f32(bytes, cursor)?;
            let w = read_f32(bytes, cursor)?;
            let h = read_f32(bytes, cursor)?;
            // Reject a non-finite rect component (a NaN/Inf origin or size would
            // NaN-position a float — DOCK-CORE #11). Graceful None.
            if !x.is_finite() || !y.is_finite() || !w.is_finite() || !h.is_finite() {
                return None;
            }
            let base = Box::new(decode_node(bytes, cursor, depth + 1)?);
            Some(SnapshotNode::Float {
                panel,
                rect: Rect::new(x, y, w, h),
                base,
            })
        }
        // Unknown tag — a corrupt/foreign/future blob ⇒ graceful None.
        _ => None,
    }
}

/// Cap the up-front `Vec::with_capacity` reservation a decode performs from an
/// untrusted count, so a corrupt blob claiming a huge child count cannot trigger a
/// giant allocation before the loop's bounded reads short-circuit on truncation.
/// (The loop still runs `n` times, but each iteration's read returns `None` once
/// the bytes are exhausted, so it terminates promptly on a truncated/oversized
/// claim.)
const MAX_DECODE_CHILDREN: usize = 1024;

/// Cap the recursion depth a decode descends to from an untrusted blob, so a
/// deeply-nested `Split`/`Float` chain can NOT stack-overflow the process
/// (DOCK-CORE #1 — the headline P0). The bound is GENEROUS: a real dock
/// arrangement nests only a handful of levels, while the native recursion
/// overflows around ~150k frames, so `512` rejects ONLY a pathological /
/// malicious blob and never a legitimate (even deeply-nested) user tree. Past
/// this depth `decode_node` returns `None` (graceful degrade — the same
/// contract as a truncated/unknown blob).
const MAX_DECODE_DEPTH: usize = 512;

fn encode_axis(axis: DockAxis) -> u8 {
    match axis {
        DockAxis::Horizontal => AXIS_HORIZONTAL,
        DockAxis::Vertical => AXIS_VERTICAL,
    }
}

fn decode_axis(tag: u8) -> Option<DockAxis> {
    match tag {
        AXIS_HORIZONTAL => Some(DockAxis::Horizontal),
        AXIS_VERTICAL => Some(DockAxis::Vertical),
        _ => None,
    }
}

fn read_u8(bytes: &[u8], cursor: &mut usize) -> Option<u8> {
    let b = *bytes.get(*cursor)?;
    *cursor += 1;
    Some(b)
}

fn read_u32(bytes: &[u8], cursor: &mut usize) -> Option<u32> {
    let end = cursor.checked_add(4)?;
    let slice = bytes.get(*cursor..end)?;
    *cursor = end;
    Some(u32::from_le_bytes(slice.try_into().ok()?))
}

fn read_u64(bytes: &[u8], cursor: &mut usize) -> Option<u64> {
    let end = cursor.checked_add(8)?;
    let slice = bytes.get(*cursor..end)?;
    *cursor = end;
    Some(u64::from_le_bytes(slice.try_into().ok()?))
}

fn read_f32(bytes: &[u8], cursor: &mut usize) -> Option<f32> {
    let end = cursor.checked_add(4)?;
    let slice = bytes.get(*cursor..end)?;
    *cursor = end;
    Some(f32::from_le_bytes(slice.try_into().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A representative non-trivial tree exercising the `Leaf`/`Split`/`Float`
    /// variants with non-uniform weights + a nested vertical split. (The `Tabbed`
    /// variant carries a `Signal<usize>` whose constructor asserts the main thread,
    /// so its round-trip is exercised by the main-thread integration witness
    /// `behav_p64_dock_layout_snapshot_roundtrip.rs`, NOT these bare-thread unit
    /// tests — these cover the dependency-free encode/decode + graceful-degrade
    /// byte paths.)
    fn sample_tree() -> DockLayout {
        DockLayout::Split {
            axis: DockAxis::Horizontal,
            children: vec![
                DockNode::new(DockLayout::Leaf(DockPanelId::named("1")), 0.7),
                DockNode::new(DockLayout::Leaf(DockPanelId::named("7")), 0.2),
                DockNode::new(
                    DockLayout::Float {
                        panel: DockPanelId::named("5"),
                        rect: Rect::new(12.0, 34.0, 56.0, 78.0),
                        base: Box::new(DockLayout::Split {
                            axis: DockAxis::Vertical,
                            children: vec![DockNode::new(
                                DockLayout::Leaf(DockPanelId::named("6")),
                                1.0,
                            )],
                        }),
                    },
                    0.1,
                ),
            ],
        }
    }

    #[test]
    fn snapshot_roundtrip_preserves_split_float_variants() {
        let tree = sample_tree();
        let snap = tree.to_snapshot();
        let restored = DockLayout::restore(&snap);
        // The hand-written PartialEq compares axis + weights + float rect + base
        // recursively — equality proves the full mirror round-tripped.
        assert_eq!(tree, restored);
    }

    #[test]
    fn bytes_roundtrip_is_value_stable() {
        let snap = sample_tree().to_snapshot();
        let bytes = snap.to_bytes();
        let decoded = LayoutSnapshot::from_bytes(&bytes).expect("well-formed blob decodes");
        assert_eq!(snap, decoded);
        // Encoding is deterministic — re-encode equals the first encode.
        assert_eq!(bytes, decoded.to_bytes());
    }

    #[test]
    fn from_bytes_rejects_bad_header() {
        // Too short.
        assert!(LayoutSnapshot::from_bytes(&[]).is_err());
        assert!(LayoutSnapshot::from_bytes(b"OAD").is_err());
        // Wrong magic.
        let mut bad_magic = b"ZZZZ".to_vec();
        bad_magic.push(SNAPSHOT_VERSION);
        assert!(LayoutSnapshot::from_bytes(&bad_magic).is_err());
        // Wrong version.
        let mut bad_ver = SNAPSHOT_MAGIC.to_vec();
        bad_ver.push(SNAPSHOT_VERSION.wrapping_add(1));
        assert_eq!(
            LayoutSnapshot::from_bytes(&bad_ver),
            Err(LayoutSnapshotError::Unsupported {
                found: SNAPSHOT_VERSION.wrapping_add(1),
                supported: SNAPSHOT_VERSION
            })
        );
    }

    #[test]
    fn from_bytes_rejects_truncated_body() {
        let good = sample_tree().to_snapshot().to_bytes();
        // Drop bytes from the tail at several offsets — every truncation degrades
        // to None (graceful), never a panic.
        for cut in 1..good.len().min(40) {
            let truncated = &good[..good.len() - cut];
            assert!(
                LayoutSnapshot::from_bytes(truncated).is_err(),
                "truncating {cut} byte(s) must be an error"
            );
        }
    }

    #[test]
    fn from_bytes_rejects_unknown_node_tag() {
        // A valid header followed by an unknown variant tag (99) ⇒ None.
        let mut blob = SNAPSHOT_MAGIC.to_vec();
        blob.push(SNAPSHOT_VERSION);
        blob.push(99);
        assert!(LayoutSnapshot::from_bytes(&blob).is_err());
    }
}

/// Deterministic repairs applied to a stored dock tree before publishing it.
/// Restoring a [`DockLayout`] against today's panel catalog reports what it changed here,
/// so an application can log or surface a layout it could not restore verbatim.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct DockRepairReport {
    /// Unknown panel identities removed.
    pub unavailable: Vec<DockPanelId>,
    /// Repeated identities removed after their first occurrence.
    pub duplicates: Vec<DockPanelId>,
    /// Required catalog panels added to a trailing group.
    pub added: Vec<DockPanelId>,
    /// Invalid weights, rectangles or active selections corrected.
    pub corrected_values: usize,
}
impl DockLayout {
    /// Restore against today's panel catalog. Depth-first first occurrences win;
    /// empty groups disappear, singleton groups collapse, active tabs retain their
    /// identity where possible. Missing required panels join a trailing split.
    pub fn restore_repaired(
        snapshot: &LayoutSnapshot,
        available: &[DockPanelId],
        required: &[DockPanelId],
    ) -> (Self, DockRepairReport) {
        use std::collections::HashSet;
        struct Repair<'a> {
            available: &'a [DockPanelId],
            seen: HashSet<DockPanelId>,
            report: DockRepairReport,
        }
        impl Repair<'_> {
            fn panel(&mut self, id: DockPanelId) -> bool {
                if !self.available.contains(&id) {
                    self.report.unavailable.push(id);
                    false
                } else if !self.seen.insert(id) {
                    self.report.duplicates.push(id);
                    false
                } else {
                    true
                }
            }
            fn node(&mut self, node: &SnapshotNode) -> Option<SnapshotNode> {
                match node {
                    SnapshotNode::Leaf(id) => self.panel(*id).then_some(SnapshotNode::Leaf(*id)),
                    SnapshotNode::Tabbed { panels, active } => {
                        let selected = panels
                            .get((*active).min(panels.len().saturating_sub(1)))
                            .copied();
                        let panels: Vec<_> = panels
                            .iter()
                            .copied()
                            .filter(|id| self.panel(*id))
                            .collect();
                        if panels.is_empty() {
                            return None;
                        }
                        let index = selected
                            .and_then(|id| panels.iter().position(|p| *p == id))
                            .unwrap_or(0);
                        if selected != panels.get(index).copied() || *active != index {
                            self.report.corrected_values += 1;
                        }
                        if panels.len() == 1 {
                            Some(SnapshotNode::Leaf(panels[0]))
                        } else {
                            Some(SnapshotNode::Tabbed {
                                panels,
                                active: index,
                            })
                        }
                    }
                    SnapshotNode::Split { axis, children } => {
                        let mut children: Vec<_> = children
                            .iter()
                            .filter_map(|(node, weight)| {
                                let node = self.node(node)?;
                                let weight = if weight.is_finite() && *weight >= 0.0 {
                                    *weight
                                } else {
                                    self.report.corrected_values += 1;
                                    1.0
                                };
                                Some((node, weight))
                            })
                            .collect();
                        // Preserve valid weights exactly. Only normalize when their sum
                        // would overflow the layout engine's f32 arithmetic.
                        if !children.iter().map(|(_, w)| *w).sum::<f32>().is_finite() {
                            let max = children.iter().map(|(_, w)| *w).fold(1.0f32, f32::max);
                            for (_, weight) in &mut children {
                                *weight /= max;
                            }
                            self.report.corrected_values += 1;
                        }
                        match children.len() {
                            0 => None,
                            1 => Some(children.remove(0).0),
                            _ => Some(SnapshotNode::Split {
                                axis: *axis,
                                children,
                            }),
                        }
                    }
                    SnapshotNode::Float { panel, rect, base } => {
                        let keep = self.panel(*panel);
                        let base = self.node(base);
                        if !keep {
                            return base;
                        }
                        let Some(base) = base else {
                            return Some(SnapshotNode::Leaf(*panel));
                        };
                        let mut rect = *rect;
                        if !rect.origin.x.is_finite()
                            || !rect.origin.y.is_finite()
                            || !rect.size.width.is_finite()
                            || !rect.size.height.is_finite()
                            || rect.size.width <= 0.0
                            || rect.size.height <= 0.0
                        {
                            rect = Rect::new(0.0, 0.0, 320.0, 240.0);
                            self.report.corrected_values += 1;
                        }
                        Some(SnapshotNode::Float {
                            panel: *panel,
                            rect,
                            base: Box::new(base),
                        })
                    }
                }
            }
        }
        let mut repair = Repair {
            available,
            seen: HashSet::new(),
            report: DockRepairReport::default(),
        };
        let mut root = repair.node(&snapshot.root);
        for &id in required {
            if available.contains(&id) && repair.seen.insert(id) {
                repair.report.added.push(id);
                root = Some(match root {
                    None => SnapshotNode::Leaf(id),
                    Some(base) => SnapshotNode::Split {
                        axis: DockAxis::Horizontal,
                        children: vec![(base, 1.0), (SnapshotNode::Leaf(id), 1.0)],
                    },
                });
            }
        }
        let root = root.unwrap_or(SnapshotNode::Tabbed {
            panels: vec![],
            active: 0,
        });
        (restore_node(&root), repair.report)
    }
}

#[cfg(test)]
mod repair_regressions {
    use super::*;

    #[test]
    fn valid_split_weights_survive_repair_and_serialization_exactly() {
        let ids = [DockPanelId::named("first"), DockPanelId::named("second")];
        for weights in [[2.0, 6.0], [1e-12, 1.0], [0.0, 1.0], [1e38, 1e38]] {
            let snapshot = LayoutSnapshot {
                root: SnapshotNode::Split {
                    axis: DockAxis::Horizontal,
                    children: ids
                        .iter()
                        .zip(weights)
                        .map(|(id, w)| (SnapshotNode::Leaf(*id), w))
                        .collect(),
                },
            };
            let bytes = snapshot.to_bytes();
            let decoded = LayoutSnapshot::from_bytes(&bytes).unwrap();
            let (layout, report) = DockLayout::restore_repaired(&decoded, &ids, &[]);
            assert_eq!(report.corrected_values, 0);
            assert_eq!(layout.to_snapshot().to_bytes(), bytes);
            let mut regions = Vec::new();
            layout.carve_regions(Rect::new(0.0, 0.0, 1000.0, 600.0), &mut regions);
            let expected = 1000.0 * (weights[0] as f64 / (weights[0] as f64 + weights[1] as f64));
            assert!((regions[0].1.size.width as f64 - expected).abs() < 0.001);
        }
    }

    /// PR #230 note 13: an out-of-range active tab is clamped to the last panel
    /// and counted as a corrected value, like the weight repair beside it; an
    /// in-range active tab is not.
    #[test]
    fn clamped_active_tab_is_reported_as_a_corrected_value() {
        let ids = [
            DockPanelId::named("first"),
            DockPanelId::named("second"),
            DockPanelId::named("third"),
        ];
        let tabbed = |active| LayoutSnapshot {
            root: SnapshotNode::Tabbed {
                panels: ids.to_vec(),
                active,
            },
        };
        for active in [3, 7, usize::MAX] {
            let (layout, report) = DockLayout::restore_repaired(&tabbed(active), &ids, &[]);
            assert_eq!(report.corrected_values, 1, "active {active}");
            assert!(
                matches!(
                    layout.to_snapshot().root,
                    SnapshotNode::Tabbed { active: 2, .. }
                ),
                "active {active} clamps to the last panel"
            );
        }
        for active in 0..3 {
            let (_, report) = DockLayout::restore_repaired(&tabbed(active), &ids, &[]);
            assert_eq!(report.corrected_values, 0, "in-range active {active}");
        }
    }
}

/// The snapshot adapter behind `DockArea::layout_snapshot`, driven directly
/// (moved from openapp misc_6 when the adapter became crate-private, PR #230).
#[cfg(test)]
mod bound_snapshot {
    use super::*;
    use crate::{DockAxis, DockNode};
    use openapp_signals::{Signal, SignalBinding, SignalEdit};

    #[test]
    fn tab_and_structural_edits_preserve_siblings_and_retire_stale_tabs() {
        let editor = DockPanelId::named("editor");
        let inspector = DockPanelId::named("inspector");
        let model = Signal::new((
            DockLayout::tabbed(vec![editor, inspector], Signal::new(1_usize)).to_snapshot(),
            42_u64,
        ));
        let binding =
            DockLayout::bind_snapshot(model.project(|m| m.0.clone(), |m, value| m.0 = value));
        let DockLayout::Tabbed { active, .. } = binding.get() else {
            panic!()
        };
        model.update(|m| m.1 = 123);
        active.set(0);
        let DockLayout::Tabbed { active: saved, .. } = DockLayout::restore(&model.peek().0) else {
            panic!()
        };
        assert_eq!(saved.peek(), 0);
        assert_eq!(model.peek().1, 123);
        assert!(binding.update_if_changed(
            |layout| layout.float_panel(inspector, Rect::new(10.0, 20.0, 300.0, 200.0),)
        ));
        assert!(matches!(
            DockLayout::restore(&model.peek().0),
            DockLayout::Float { .. }
        ));
        assert_eq!(model.peek().1, 123);
        assert!(
            !active.set_if_changed(1),
            "obsolete tab groups cannot write into replacement structure"
        );
    }

    #[test]
    fn tracks_external_updates_and_nested_tabs_without_redirecting_stale_writes() {
        let a = DockPanelId::named("a");
        let b = DockPanelId::named("b");
        let c = DockPanelId::named("c");
        let tabs = || DockLayout::tabbed(vec![a, b], Signal::new(0));
        let snapshot = Signal::new(
            DockLayout::Split {
                axis: DockAxis::Horizontal,
                children: vec![
                    DockNode::new(DockLayout::Leaf(c), 2.0),
                    DockNode::new(tabs(), 3.0),
                ],
            }
            .to_snapshot(),
        );
        let binding = DockLayout::bind_snapshot(snapshot.clone());
        let DockLayout::Split { children, .. } = binding.get() else {
            panic!()
        };
        let DockLayout::Tabbed { active, .. } = &children[1].layout else {
            panic!()
        };
        active.set(1);
        let DockLayout::Split { children, .. } = DockLayout::restore(&snapshot.peek()) else {
            panic!()
        };
        let DockLayout::Tabbed { active: saved, .. } = &children[1].layout else {
            panic!()
        };
        assert_eq!(saved.peek(), 1);
        // Replacing the same path with a different panel group invalidates the old writer.
        snapshot.set(
            DockLayout::Split {
                axis: DockAxis::Horizontal,
                children: vec![
                    DockNode::new(DockLayout::Leaf(a), 2.0),
                    DockNode::new(DockLayout::tabbed(vec![b, c], Signal::new(0)), 3.0),
                ],
            }
            .to_snapshot(),
        );
        let replacement = snapshot.peek();
        assert!(!active.set_if_changed(2));
        assert_eq!(snapshot.peek(), replacement);
        let DockLayout::Split { children, .. } = binding.get() else {
            panic!()
        };
        let DockLayout::Tabbed { panels, active } = &children[1].layout else {
            panic!()
        };
        assert_eq!(panels, &vec![b, c]);
        active.set(1);
        assert_ne!(snapshot.peek(), replacement);
    }

    #[test]
    fn delegates_edit_cancellation_and_retires_preview_writers() {
        let snapshot = Signal::new(
            DockLayout::tabbed(
                vec![
                    DockPanelId::named("editor"),
                    DockPanelId::named("inspector"),
                ],
                Signal::new(1_usize),
            )
            .to_snapshot(),
        );
        let source: SignalBinding<LayoutSnapshot> = snapshot.clone().into();
        let backing = snapshot.clone();
        let source = source.with_edit(move || {
            let before = backing.peek();
            let rollback = backing.clone();
            Some(SignalEdit::new(backing.clone().into(), move |commit| {
                if !commit {
                    rollback.set(before);
                }
            }))
        });
        let binding = DockLayout::bind_snapshot(source);
        let before = snapshot.peek();
        let edit = binding.begin_edit().unwrap();
        let DockLayout::Tabbed { active, .. } = edit.binding().get() else {
            panic!()
        };
        assert!(active.set_if_changed(0));
        assert_ne!(snapshot.peek(), before);
        edit.cancel();
        assert_eq!(snapshot.peek(), before);
        assert!(
            !active.set_if_changed(0),
            "preview writer must retire with its parent edit"
        );
        assert_eq!(snapshot.peek(), before);
        let edit = binding.begin_edit().unwrap();
        let DockLayout::Tabbed { active, .. } = edit.binding().get() else {
            panic!()
        };
        active.set(0);
        edit.commit();
        assert_ne!(snapshot.peek(), before);
        assert!(!active.set_if_changed(1));
    }
}
