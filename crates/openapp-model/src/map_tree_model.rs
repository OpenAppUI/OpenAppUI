//! [`MapTreeModel`] — the HashMap-of-children [`TreeModel`] reference
//! implementation, with a parent back-index for O(1) upward navigation and a
//! caller-supplied **stable `NodeId = K`** (NOT a positional path).
//!
//! `MapTreeModel<K, V>` stores three maps in lock-step:
//!
//! - `children: HashMap<K, Vec<K>>` — a node key → its **ordered** child keys
//!   (insertion order, NOT a sort), the source for [`child`](MapTreeModel::child)
//!   / [`child_count`](MapTreeModel::child_count);
//! - `parent_index: HashMap<K, K>` — the **parent back-index** (child key →
//!   parent key), the O(1) source of truth for [`parent`](MapTreeModel::parent)
//!   — never a linear scan over `children`;
//! - `items: HashMap<K, V>` — a node key → its item value `V`, the source for
//!   [`item`](MapTreeModel::item).
//!
//! The backing maps are an **impl detail behind a stable `NodeId = K`**: callers
//! address nodes by their stable key (a slotmap id / `Arc<Path>` / DB row id),
//! **never** by position. A path-based identity
//! (`[2, 7, 1]`) becomes wrong the instant an unrelated sibling is inserted; a
//! caller-supplied `K` is stable across mutations of unrelated subtrees, which is
//! exactly what the `TreeModel` contract requires.
//!
//! Each structural mutator ([`insert_child`](MapTreeModel::insert_child) /
//! [`remove_subtree`](MapTreeModel::remove_subtree) /
//! [`set_item`](MapTreeModel::set_item)) updates all three maps together, then
//! **synchronously emits** the documented [`TreeChange`] — inside the call,
//! before returning — naming the affected
//! parent's key through [`NodeIdAny`].
//!
//! The model owns one `Notifier<TreeChange>`: its tracked getters subscribe
//! readers to the notifier's signal channel, `subscribe` registers precise
//! listeners on it, and each mutator publishes through it — the same wiring
//! `VecModel` uses.
//!
//! ```
//! use openapp_model::{MapTreeModel, TreeModel, TreeNavigation};
//!
//! // A `u64`-keyed tree: root 0 with one child 1, which has a grandchild 2.
//! let mut tree = MapTreeModel::<u64, String>::new(0, "root".into());
//! tree.insert_child(0, 1, "child".into()).unwrap();      // emits Inserted under 0
//! tree.insert_child(1, 2, "grandchild".into()).unwrap(); // emits Inserted under 1
//!
//! assert_eq!(tree.root(), 0);
//! assert_eq!(tree.child_count(0), 1);
//! assert_eq!(tree.child(0, 0), Some(1));
//! assert_eq!(tree.parent(1), Some(0));   // O(1) back-index, not a scan
//! assert_eq!(tree.parent(0), None);      // root has no parent
//! assert_eq!(tree.item(2).as_deref(), Some("grandchild"));
//! ```

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::Hash;
use std::rc::Rc;

use crate::subscription::Notifier;
use crate::tree::{MovableTreeModel, MoveRefused, NodeIdAny, TreeChange, TreeModel};

/// Why an [`insert_child`](MapTreeModel::insert_child) call inserted **nothing**.
///
/// `insert_child` returns `Result<(), InsertChildError>`: `Ok(())` when the child
/// was attached (a fresh insert or a re-parent), and `Err(_)` — naming which
/// structural rule fired — when the input was rejected and **every map was left
/// untouched** (no fabrication, no emitted [`TreeChange`]). The variants are
/// distinct because they name distinct caller mistakes: [`UnknownParent`] is
/// almost always a stale or typo'd key, whereas the three cycle/root variants are
/// structural logic errors (a move that would corrupt the tree). A caller that
/// only cares *whether* the insert happened can `is_ok()`; one that wants to log
/// or branch on the cause matches the variant. Since the type is a
/// [`Result`] it is `#[must_use]`, so ignoring a rejection is a compiler warning
/// rather than a silent no-op.
///
/// [`UnknownParent`]: InsertChildError::UnknownParent
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertChildError {
    /// `key == parent`: a node cannot be its own parent.
    SelfParent,
    /// `key` is an **ancestor** of `parent` (re-parenting a node under one of its
    /// own descendants) — attaching would close a cycle.
    AncestorCycle,
    /// `key == root`: the implicit root has no `parent_index` entry and must keep
    /// it that way; it can never be re-parented.
    RootReparent,
    /// `parent` has no item entry — it was never inserted, or was removed. The
    /// insert would otherwise fabricate a phantom parent (children but no item and
    /// no back-edge).
    UnknownParent,
}

/// Why a [`remove_subtree`](MapTreeModel::remove_subtree) call removed **nothing**.
///
/// `remove_subtree` returns `Result<(), RemoveSubtreeError>`: `Ok(())` when the
/// node and its descendants were detached and purged, and `Err(_)` — naming why —
/// when nothing was removed and no [`TreeChange`] was emitted. Reporting mirrors
/// [`insert_child`](MapTreeModel::insert_child): a caller whose remove was ignored
/// now gets a signal (and the [`Result`] is `#[must_use]`), rather than silence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoveSubtreeError {
    /// `node == root`: a tree is always non-empty, so the root subtree is never
    /// removed (there is no parent to name).
    Root,
    /// `node` is not in the tree (never inserted, or already removed).
    UnknownNode,
}

/// Why a [`set_item`](MapTreeModel::set_item) call updated **nothing**.
///
/// `set_item` returns `Result<(), SetItemError>`: `Ok(())` when the node's value
/// was replaced (and an [`Updated`](TreeChange::Updated) emitted), and `Err(_)`
/// when the node is unknown so nothing was stored and nothing emitted. This
/// single-variant enum (rather than a bare `bool`) keeps the three mutators'
/// reporting uniform — every one returns `Result<(), _>` naming its rejection —
/// and leaves room to name a second `set_item` rejection in future without
/// another breaking signature change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetItemError {
    /// `node` is not in the tree; the model only updates keys it already holds, so
    /// a typo'd key cannot silently create a parentless, structureless node.
    UnknownNode,
}

impl std::fmt::Display for InsertChildError {
    /// Names WHICH rule refused the insert.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::SelfParent => "insert refused: a node cannot be its own parent",
            Self::AncestorCycle => {
                "insert refused: the new parent lies in the node's own subtree (a cycle)"
            }
            Self::RootReparent => "insert refused: the root cannot be re-parented",
            Self::UnknownParent => "insert refused: the parent is not in the tree",
        })
    }
}

impl std::error::Error for InsertChildError {}

impl std::fmt::Display for RemoveSubtreeError {
    /// Names WHICH rule refused the removal.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Root => "remove refused: the root cannot be removed",
            Self::UnknownNode => "remove refused: the node is not in the tree",
        })
    }
}

impl std::error::Error for RemoveSubtreeError {}

impl std::fmt::Display for SetItemError {
    /// Names WHICH rule refused the update.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::UnknownNode => "update refused: the node is not in the tree",
        })
    }
}

impl std::error::Error for SetItemError {}

/// A reactive, HashMap-of-children [`TreeModel`] over caller-supplied stable
/// node keys.
///
/// The canonical "a key-addressed tree driving a `TreeView`" backing:
/// construct with
/// [`MapTreeModel::new`]`(root_key, root_value)`, then grow it with
/// [`insert_child`](MapTreeModel::insert_child) /
/// [`remove_subtree`](MapTreeModel::remove_subtree) /
/// [`set_item`](MapTreeModel::set_item). Each structural mutator emits the
/// documented [`TreeChange`] **synchronously, inside the call** to every
/// listener registered via [`subscribe`](crate::ModelChannels::subscribe).
///
/// # Stable `NodeId = K`, not a positional path
///
/// Identity is the **caller-supplied stable key** `K`, stored in
/// `parent_index` / `children` / `items`. A mutation of one subtree never
/// aliases another subtree's entries, so a key captured deep in subtree A still
/// resolves to the same node — with the same item, parent, and child count —
/// after an unrelated subtree B is mutated. A positional `Vec<usize>` path
/// is **rejected**: a sibling insert in B would shift
/// A's path.
///
/// # The parent back-index is the `parent()` source of truth
///
/// [`parent`](MapTreeModel::parent) reads `parent_index: HashMap<K, K>` in O(1).
/// It is **not** computed by scanning every `children` vec. The
/// back-index is written in lock-step with `children` inside every mutator, so
/// `parent(child(n, i)) == Some(n)` holds for every reachable node.
///
/// # Two channels
///
/// `MapTreeModel` owns one [`Notifier<TreeChange>`](Notifier). Its tracked
/// getters subscribe a reader running under dependency tracking (a derived
/// signal, an effect, a widget's paint) to the model's
/// [`reactivity`](crate::ModelChannels::reactivity) channel, and every
/// structural mutation publishes that channel and then delivers the precise
/// [`TreeChange`] to [`subscribe`](crate::ModelChannels::subscribe) listeners.
/// The notifier queues a re-entrant change and delivers it after the current
/// pass; on this model, though, re-entry is unreachable by construction — the
/// structural mutators take `&mut self`, so a listener holding a shared
/// `&MapTreeModel` cannot call one from inside its callback.
///
/// # `Clone` — a shared handle, not a deep copy
///
/// `MapTreeModel` is [`Clone`] with **shared-handle** semantics (the same
/// contract a `Signal` or a [`Notifier`] handle carries): a clone is another
/// **handle to the same interior** — the same three lock-step maps **and** the
/// same notifier — reached by cloning a single [`Rc`]. It is not a deep copy
/// of the data. Cloning is O(1) (one `Rc` refcount bump), and a mutation
/// through **any** handle is observed — exactly once — by a subscriber
/// registered through **any** handle, and is visible to the read surface of
/// every handle. This is what lets a `MapTreeModel` live in `Clone`
/// application state and be handed **by value** to a `ColumnView` while a
/// sibling clone drives the mutations the view observes.
///
/// The interior (`Inner`) is deliberately **not** `Clone`, so the *only* way
/// to duplicate a `MapTreeModel` is the `Rc` handle-clone. The "two data
/// stores, one notifier" footgun (a deep copy of the maps sharing one
/// notifier, so the handles' data silently diverge) is therefore
/// unrepresentable, not merely discouraged.
///
/// [`Subscription`]: crate::Subscription
pub struct MapTreeModel<K: Copy + Eq + Hash + Send + Sync + 'static, V: Clone + 'static> {
    /// The single shared interior. Cloning a `MapTreeModel` bumps this `Rc`'s
    /// refcount — every clone is a handle to the **same** [`Inner`] (same data,
    /// same notifier). The structural mutators keep their `&mut self` receiver
    /// (re-entry on the tree channel stays unreachable through a shared
    /// `&MapTreeModel`); interior mutability of
    /// the maps is provided by the [`RefCell`] inside `Inner`, not by the
    /// receiver.
    inner: Rc<Inner<K, V>>,
}

/// The shared interior of a [`MapTreeModel`]: the three lock-step maps (behind a
/// single [`RefCell`] so the `&mut self` mutators can write them through an
/// `Rc`-shared handle) plus the model-owned [`Notifier`]. Held behind an
/// [`Rc`] so a clone is a handle to the **same** interior.
///
/// Not `Clone`, which is the structural guarantee that a `MapTreeModel` can
/// only be duplicated as a shared handle.
struct Inner<K, V> {
    /// The implicit root node's stable key. Immutable after construction, so it
    /// lives outside the `RefCell` (read without a borrow).
    root: K,
    /// The three lock-step maps behind one `RefCell`. A mutator takes a single
    /// `borrow_mut()`, performs all three-map edits, then **drops the borrow
    /// before `notify`** so a listener may freely read the model.
    maps: RefCell<TreeMaps<K, V>>,
    /// The listener registry + re-entrant guard (consumed, not
    /// redefined here). `subscribe` delegates to it; each mutator drives its
    /// `notify`. Shared across every handle via the enclosing `Rc<Inner>`.
    notifier: Notifier<TreeChange>,
}

/// The three lock-step backing maps (DD-B/DD-F), grouped behind one
/// [`RefCell`] in [`Inner`].
struct TreeMaps<K, V> {
    /// Node key → its **ordered** child keys (insertion order). The source for
    /// [`child`](MapTreeModel::child) / [`child_count`](MapTreeModel::child_count).
    children: HashMap<K, Vec<K>>,
    /// The **parent back-index**: child key → parent key. The O(1) source of
    /// truth for [`parent`](MapTreeModel::parent) (DD-B), written in lock-step
    /// with `children`. The root has no entry here.
    parent_index: HashMap<K, K>,
    /// Node key → its item value `V`. The source for
    /// [`item`](MapTreeModel::item).
    items: HashMap<K, V>,
}

impl<K, V> TreeMaps<K, V>
where
    K: Copy + Eq + Hash + Send + Sync + 'static,
{
    /// Push `n`'s child keys onto `stack` (the `remove_subtree` DFS step).
    ///
    /// KEEP+EXCLUDE (mtcf/close, coverage): the `if let Some(kids)` no-entry
    /// (`None`) arm is **structurally unreachable**. Every key that ever reaches
    /// this method is a live tree node — the DFS seeds the stack with `node`
    /// (already proven present via its `parent_index` entry) and thereafter only
    /// pushes keys drawn from some node's `children` vec; and `insert_child`
    /// gives **every** node a `children` entry via
    /// `children.entry(key).or_default()` (the structural invariant), as does
    /// `new` for the root. So `self.children.get(&n)` is `Some` for every `n`
    /// the DFS visits — the `None` arm cannot be taken by any input. It is KEPT
    /// (not `expect`-panicked) so a future invariant-violating refactor degrades
    /// to "no descendants" rather than UB/panic. `#[coverage(off)]` (cfg-gated
    /// to nightly coverage runs only, so 1.96 still builds) carves the
    /// unreachable `None` branch out of the coverage count at the function
    /// granularity the attribute requires.
    ///
    /// Operates on the already-borrowed maps (called with the mutator's
    /// `borrow_mut()` in hand) so it never re-borrows the `RefCell`.
    #[cfg_attr(coverage_nightly, coverage(off))]
    fn push_children_onto(&self, n: K, stack: &mut Vec<K>) {
        if let Some(kids) = self.children.get(&n) {
            stack.extend(kids.iter().copied());
        }
    }

    /// Whether `node` is `ancestor` itself or lies in its subtree — an upward
    /// walk over the parent back-index, O(depth), no descent. Re-parenting
    /// `ancestor` under such a node would close a cycle.
    fn is_self_or_descendant(&self, node: K, ancestor: K) -> bool {
        let mut cur = Some(node);
        while let Some(n) = cur {
            if n == ancestor {
                return true;
            }
            cur = self.parent_index.get(&n).copied();
        }
        false
    }

    /// The `(old_parent, old_index)` of a valid move of `node` to child number
    /// `index` of `parent` (its final position), or the [`MoveRefused`] rule
    /// that makes it impossible: `node` is the root ([`Root`](MoveRefused::Root))
    /// or unknown ([`UnknownNode`](MoveRefused::UnknownNode)), `parent` is
    /// unknown ([`UnknownParent`](MoveRefused::UnknownParent)), `parent` is
    /// `node` or lies in its subtree ([`Cycle`](MoveRefused::Cycle)), or `index`
    /// is past the end of `parent`'s children once `node` has left them
    /// ([`IndexPastEnd`](MoveRefused::IndexPastEnd)).
    fn move_plan(
        &self,
        root: K,
        node: K,
        parent: K,
        index: usize,
    ) -> Result<(K, usize), MoveRefused> {
        if node == root {
            return Err(MoveRefused::Root);
        }
        let old_parent = self
            .parent_index
            .get(&node)
            .copied()
            .ok_or(MoveRefused::UnknownNode)?;
        if !self.items.contains_key(&parent) {
            return Err(MoveRefused::UnknownParent);
        }
        if self.is_self_or_descendant(parent, node) {
            return Err(MoveRefused::Cycle);
        }
        let old_index = self
            .children
            .get(&old_parent)
            .and_then(|kids| kids.iter().position(|&k| k == node))
            .ok_or(MoveRefused::UnknownNode)?;
        let len = self.children.get(&parent).map_or(0, Vec::len);
        let len_after_leaving = if old_parent == parent { len - 1 } else { len };
        if index > len_after_leaving {
            return Err(MoveRefused::IndexPastEnd);
        }
        Ok((old_parent, old_index))
    }
}

/// Shared-handle [`Clone`]: another handle to the **same** `Inner` (same data
/// + same notifier), reached by an O(1) `Rc` refcount bump — **not** a deep
/// copy. Implemented by hand (rather than derived) so the handle-share is
/// explicit and the impl carries no incidental `K: Clone` / `V: Clone` bound
/// beyond the struct's own (`Rc<T>: Clone` holds for any `T`).
impl<K: Copy + Eq + Hash + Send + Sync + 'static, V: Clone + 'static> Clone for MapTreeModel<K, V> {
    fn clone(&self) -> Self {
        MapTreeModel {
            inner: Rc::clone(&self.inner),
        }
    }
}

impl<K: Copy + Eq + Hash + Send + Sync + 'static, V: Clone + 'static> MapTreeModel<K, V> {
    /// Construct a tree with a single root node carrying `root_value`.
    ///
    /// A tree is always non-empty (`docs/MODEL_VIEW.md:200-202`): the root
    /// always exists, with zero children until [`insert_child`] grows it. The
    /// root key has **no** `parent_index` entry, so [`parent`]`(root)` is `None`.
    /// No change is emitted at construction (there is no subscriber to observe
    /// it).
    ///
    /// [`insert_child`]: MapTreeModel::insert_child
    /// [`parent`]: MapTreeModel::parent
    pub fn new(root_key: K, root_value: V) -> Self {
        let mut items = HashMap::new();
        items.insert(root_key, root_value);
        let mut children = HashMap::new();
        // The root starts with an empty child list so `child_count(root) == 0`
        // is served directly. (`child_count` also tolerates a missing entry, but
        // seeding it keeps the structural invariant explicit.)
        children.insert(root_key, Vec::new());
        MapTreeModel {
            inner: Rc::new(Inner {
                root: root_key,
                maps: RefCell::new(TreeMaps {
                    children,
                    parent_index: HashMap::new(),
                    items,
                }),
                notifier: Notifier::new(),
            }),
        }
    }

    /// Attach a child node `key` (carrying `value`) under `parent`, appending it
    /// to `parent`'s ordered child list.
    ///
    /// # Contract
    ///
    /// `insert_child` has three documented cases, all preserving the W-31.1
    /// child↔parent↔count all-pairs invariant (`parent(child(n, i)) == Some(n)`
    /// for every reachable triple, and every parented key appears in **exactly
    /// one** child vec):
    ///
    /// 1. **Fresh insert** — `parent` is a real node (has an `items` entry) and
    ///    `key` is not already parented. Pushes `key` onto `children[parent]`,
    ///    sets `parent_index[key] = parent`, inserts `items[key] = value`, and
    ///    gives `key` an empty `children` entry so it can be grown (DD-B,
    ///    lock-step). Then **synchronously emits**
    ///    [`TreeChange::Inserted`]`{ parent, start, len: 1 }` — `start` being the
    ///    new child's index (the pre-push length of `children[parent]`) — inside
    ///    the call, before returning (DD-C). The emitted `parent` names the
    ///    **affected** node (W-31.2).
    ///
    /// 2. **Re-parent** — `parent` is real and `key` is **already parented** under
    ///    some `old_parent`. This is a supported *move*, performed **correctly**:
    ///    `key` is first **detached** from `children[old_parent]` (so it is never
    ///    left double-parented — the precise bug this guards), then attached under
    ///    the new `parent`. `key`'s own subtree (its `children` / descendants)
    ///    travels with it untouched — only the back-edge to its parent changes,
    ///    and `items[key]` is refreshed to `value`. Two changes are emitted in
    ///    order: [`TreeChange::Removed`]`{ parent: old_parent, start: old_index,
    ///    len: 1 }` then [`TreeChange::Inserted`]`{ parent, start, len: 1 }`, so a
    ///    view can track the move as a detach-then-attach. Re-parenting `key`
    ///    under its *current* parent is still a real move (detach + re-append),
    ///    landing `key` at the new tail. Re-parenting `key` under ITSELF or one
    ///    of its descendants would close a cycle, and the root has no parent to
    ///    leave: both are **rejected** (nothing changes, nothing is emitted) and
    ///    REPORTED — [`SelfParent`](InsertChildError::SelfParent),
    ///    [`AncestorCycle`](InsertChildError::AncestorCycle),
    ///    [`RootReparent`](InsertChildError::RootReparent) (the error names which
    ///    rule fired instead of a silent no-op).
    ///
    /// 3. **Non-existent parent — rejected, reports
    ///    [`UnknownParent`](InsertChildError::UnknownParent)** — if `parent` has
    ///    **no `items` entry** (it was never inserted, or was removed), the call
    ///    fabricates nothing (no phantom `children` entry, no `key` node) and
    ///    emits no change. This mirrors
    ///    [`set_item`](MapTreeModel::set_item)'s "only touch keys the model already
    ///    holds" rule — a typo'd or stale parent key cannot smuggle a phantom
    ///    parent (a node with children but no item / no back-edge) into the tree.
    ///    The implicit root always has an `items` entry, so inserting under the
    ///    root is always case 1 or 2.
    ///
    /// # Returns
    ///
    /// `Ok(())` on a fresh insert or re-parent; `Err(_)` naming the rejection
    /// otherwise, with the tree byte-for-byte unchanged. The [`Result`] is
    /// `#[must_use]`, so an ignored rejection is a compiler warning, not a
    /// silent no-op.
    ///
    /// `start` is computed from **live state** at the moment of insertion, so the
    /// emitted index is exact for the post-insert `children[parent]`.
    ///
    /// # Panics
    ///
    /// Only on a broken internal invariant: a parented key whose parent has no `children` entry. The model's own operations never produce one.
    pub fn insert_child(&mut self, parent: K, key: K, value: V) -> Result<(), InsertChildError> {
        // All three-map edits happen under ONE `borrow_mut()`, which is dropped
        // at the end of this block — BEFORE `notify` — so a listener may read the
        // model from its callback (matching `VecModel`'s scoped-borrow-then-emit
        // discipline). The change(s) to emit are captured out of the block.
        let (detached_from, start) = {
            let mut maps = self.inner.maps.borrow_mut();

            // CASE 3 — phantom-parent guard. A real node always has an `items`
            // entry (the root is seeded in `new`; every inserted node gets one).
            // If `parent` has none, it is a ghost: inserting under it would
            // `or_default` a phantom `children[parent]` vec for a node with no
            // item and no back-edge. Reject as a documented no-op — fabricate
            // nothing, emit nothing. Returning here drops the borrow and skips
            // `notify`.
            if !maps.items.contains_key(&parent) {
                return Err(InsertChildError::UnknownParent);
            }
            // The root as `key`, `key` as its own parent, or `parent` inside
            // `key`'s subtree (a cycle): rejected — fabricate nothing, emit
            // nothing — and reported by the rule that fired.
            if key == self.inner.root {
                return Err(InsertChildError::RootReparent);
            }
            if key == parent {
                return Err(InsertChildError::SelfParent);
            }
            if maps.is_self_or_descendant(parent, key) {
                return Err(InsertChildError::AncestorCycle);
            }

            // CASE 2 — re-parent: if `key` is already parented, detach it from
            // its OLD parent's child vec BEFORE attaching it to the new parent,
            // so it is never left in two child vecs (the all-pairs invariant:
            // each key in exactly one parent's vec). Capture the old index for
            // the `Removed` emission. `key`'s own subtree (its `children` entry
            // and descendants) is left intact — only the back-edge moves.
            let detached_from = if let Some(old_parent) = maps.parent_index.get(&key).copied() {
                // `old_parent` must have a child-vec containing `key` (back-index
                // invariant). Remove `key` from it, capturing the index it held.
                let old_siblings = maps
                    .children
                    .get_mut(&old_parent)
                    .expect("old parent must have a children entry if it parents `key`");
                let old_index = old_siblings
                    .iter()
                    .position(|&k| k == key)
                    .expect("key must appear in its old parent's child vec (back-index invariant)");
                old_siblings.remove(old_index);
                Some((old_parent, old_index))
            } else {
                None
            };

            // Attach under the new parent. `parent`'s child-vec is guaranteed
            // present (it has an `items` entry, and every node is seeded an empty
            // `children` entry on insertion / in `new`); `entry().or_default()`
            // is belt-and-braces and never fabricates a phantom (the guard above
            // already ensured `parent` is real).
            let start = maps.children.entry(parent).or_default().len();
            maps.children
                .get_mut(&parent)
                .expect("parent child-vec was just ensured present")
                .push(key);
            maps.parent_index.insert(key, parent);
            maps.items.insert(key, value);
            // Ensure the (possibly brand-new) child has a `children` entry so it
            // can be grown and `child_count(key) == 0` is served directly. On a
            // re-parent this entry already exists (with `key`'s descendants) and
            // `or_default` leaves it untouched.
            maps.children.entry(key).or_default();

            (detached_from, start)
        };

        // Emit the documented change(s), now that the borrow is released. A
        // re-parent emits `Removed` at the OLD parent FIRST (detach), then
        // `Inserted` at the new parent (attach), in that order; a fresh insert
        // emits only the `Inserted`.
        if let Some((old_parent, old_index)) = detached_from {
            self.inner.notifier.notify(&TreeChange::Removed {
                parent: NodeIdAny::new(old_parent),
                start: old_index,
                len: 1,
            });
        }
        self.inner.notifier.notify(&TreeChange::Inserted {
            parent: NodeIdAny::new(parent),
            start,
            len: 1,
        });
        Ok(())
    }

    /// Remove `node` and its **entire descendant subtree**, detaching it from its
    /// parent.
    ///
    /// Removing a node must also remove every descendant's `children` /
    /// `parent_index` / `items` entry (DD-F) — otherwise orphaned entries would
    /// dangle and a child's `parent` would point at a removed node, breaking
    /// the W-31.1 invariant. The descendant set is gathered by a DFS over
    /// `children` from `node` **before** the maps are mutated.
    ///
    /// `node`'s key is also removed from its parent's `children` vec (the back
    /// edge is read from `parent_index` before deletion). Then **synchronously
    /// emits** [`TreeChange::Removed`]`{ parent, start: removed_index, len: 1 }`
    /// naming `node`'s former parent and the index `node` occupied in that
    /// parent's child vec — inside the call, before returning (DD-C).
    ///
    /// The **root** is never removed (a tree is always non-empty; there is no
    /// parent to name): the call removes nothing, emits nothing and returns
    /// [`Err(RemoveSubtreeError::Root)`](RemoveSubtreeError::Root). An
    /// **unknown** node likewise removes nothing and returns
    /// [`Err(RemoveSubtreeError::UnknownNode)`](RemoveSubtreeError::UnknownNode).
    ///
    /// # Panics
    ///
    /// Only on a broken internal invariant: a parented node whose parent has no `children` entry. The model's own operations never produce one.
    pub fn remove_subtree(&mut self, node: K) -> Result<(), RemoveSubtreeError> {
        // All map edits happen under ONE `borrow_mut()`, dropped at the end of
        // this block — BEFORE `notify`. The `Removed` to emit (parent + index)
        // is captured out of the block.
        let (parent, removed_index) = {
            let mut maps = self.inner.maps.borrow_mut();

            // The root is never removed from the tree (a tree is always
            // non-empty, `docs/MODEL_VIEW.md:200-202`); there is no parent to
            // name. Treat a root-removal request as a subtree clear of the
            // root's descendants is out of scope for v0.1 — the documented
            // contract is "no parent → no emission". We early-return (dropping
            // the borrow, skipping `notify`) so the root stays the implicit root.
            if node == self.inner.root {
                return Err(RemoveSubtreeError::Root);
            }

            // Look up the parent BEFORE mutating. If the node is unknown (no
            // back-index entry), there is nothing to remove — reported, no emission.
            let parent = match maps.parent_index.get(&node).copied() {
                Some(p) => p,
                None => return Err(RemoveSubtreeError::UnknownNode),
            };

            // Gather the whole descendant set (including `node` itself) by a DFS
            // over `children`, BEFORE mutating any map (DD-F). The child lookup
            // is funnelled through `TreeMaps::push_children_onto` whose `if let
            // Some(kids)` no-entry arm is a KEEP+EXCLUDE structurally-unreachable
            // guard (see that helper).
            let mut to_remove: Vec<K> = Vec::new();
            let mut stack: Vec<K> = vec![node];
            while let Some(n) = stack.pop() {
                to_remove.push(n);
                maps.push_children_onto(n, &mut stack);
            }

            // Detach `node` from its parent's child vec, capturing the index it
            // occupied (the `start` of the emitted `Removed`).
            let removed_index = {
                let siblings = maps
                    .children
                    .get_mut(&parent)
                    .expect("parent must have a children entry if it parents `node`");
                let pos = siblings
                    .iter()
                    .position(|&k| k == node)
                    .expect("node must appear in its parent's child vec (back-index invariant)");
                siblings.remove(pos);
                pos
            };

            // Drop every descendant's entries across all three maps (DD-F).
            for k in &to_remove {
                maps.children.remove(k);
                maps.parent_index.remove(k);
                maps.items.remove(k);
            }

            (parent, removed_index)
        };

        self.inner.notifier.notify(&TreeChange::Removed {
            parent: NodeIdAny::new(parent),
            start: removed_index,
            len: 1,
        });
        Ok(())
    }

    /// Replace the item value of `node` in place; structure is unchanged.
    ///
    /// Updates `items[node] = value` and **synchronously emits**
    /// [`TreeChange::Updated`]`{ node }` naming `node` — inside the call, before
    /// returning (DD-C). Calling on an **unknown** node updates nothing, emits
    /// nothing and returns [`Err(SetItemError::UnknownNode)`](SetItemError::UnknownNode)
    /// — the model only updates keys it already holds, so a typo'd key cannot
    /// silently create a parentless, structureless node.
    pub fn set_item(&mut self, node: K, value: V) -> Result<(), SetItemError> {
        {
            let mut maps = self.inner.maps.borrow_mut();
            // Only update a key the model already holds; an unknown key is a
            // no-op (it would otherwise create a node with no
            // `children`/`parent_index` entry, violating the structural
            // invariant). Returning drops the borrow and skips `notify`.
            if !maps.items.contains_key(&node) {
                return Err(SetItemError::UnknownNode);
            }
            maps.items.insert(node, value);
            // Borrow dropped here, before `notify`.
        }
        self.inner.notifier.notify(&TreeChange::Updated {
            node: NodeIdAny::new(node),
        });
        Ok(())
    }
}

impl<K: Copy + Eq + Hash + Send + Sync + 'static, V: Clone + 'static> crate::TreeNavigation
    for MapTreeModel<K, V>
{
    type NodeId = K;
    fn root_untracked(&self) -> K {
        // Immutable after construction — read straight off `Inner`, no borrow.
        self.inner.root
    }
    fn child_count_untracked(&self, node: K) -> usize {
        // A missing entry (an unknown or leaf node) reports zero children.
        self.inner
            .maps
            .borrow()
            .children
            .get(&node)
            .map_or(0, Vec::len)
    }
    fn child_untracked(&self, node: K, index: usize) -> Option<K> {
        // `Vec::get` returns `None` for any `index >= len` (and `usize::MAX`),
        // and a missing `node` entry yields `None` via `and_then`.
        self.inner
            .maps
            .borrow()
            .children
            .get(&node)
            .and_then(|c| c.get(index))
            .copied()
    }
    fn child_slots_untracked(&self, node: Self::NodeId) -> crate::TreeChildren<Self::NodeId> {
        crate::TreeChildren::dense(
            self.inner
                .maps
                .borrow()
                .children
                .get(&node)
                .cloned()
                .unwrap_or_default(),
        )
    }
}

impl<K: Copy + Eq + Hash + Send + Sync + 'static, V: Clone + 'static> crate::ModelPublisher
    for MapTreeModel<K, V>
{
    type Change = crate::TreeChange;

    fn notifier(&self) -> crate::Notifier<crate::TreeChange> {
        self.inner.notifier.clone()
    }
}

impl<K: Copy + Eq + Hash + Send + Sync + 'static, V: Clone + 'static> TreeModel
    for MapTreeModel<K, V>
{
    type Item = V;

    fn parent_untracked(&self, node: K) -> Option<K> {
        // O(1) back-index read — the source of truth (DD-B), NOT a linear scan
        // over `children`. The root has no entry, so `parent(root) == None`.
        self.inner.maps.borrow().parent_index.get(&node).copied()
    }

    fn item_untracked(&self, node: K) -> Option<V> {
        // The owned item, cloned (requires `V: Clone`; DD-G). A missing key
        // yields `None`.
        self.inner.maps.borrow().items.get(&node).cloned()
    }

    // `is_expandable()` is NOT overridden: the trait default `child_count(node)
    // > 0` (`docs/MODEL_VIEW.md:209-213`) is correct for an eager map-backed tree
    // (DD-G's eager-store convention).
}

/// The stock model moves: a Tree over a `MapTreeModel` can be
/// made `reorderable`, and a program can move a node with its subtree.
impl<K: Copy + Eq + Hash + Send + Sync + 'static, V: Clone + 'static> MovableTreeModel
    for MapTreeModel<K, V>
{
    /// Refuses exactly the moves [`move_node`](Self::move_node) would not
    /// commit: the root, an unknown node or parent, a cycle, an index past
    /// the end.
    fn can_move(&self, node: K, parent: K, index: usize) -> bool {
        self.inner
            .maps
            .borrow()
            .move_plan(self.inner.root, node, parent, index)
            .is_ok()
    }

    /// Detach `node` (with its subtree) and attach it as child number `index`
    /// of `parent`; emits `Removed` at the old parent, then `Inserted` at the
    /// new one, and returns `Ok(())`. A move to the slot `node` already holds is
    /// `Ok(())` and emits nothing. An impossible move (see
    /// [`can_move`](Self::can_move)) changes nothing, emits nothing and returns
    /// the [`MoveRefused`] rule that refused it.
    fn move_node(&mut self, node: K, parent: K, index: usize) -> Result<(), MoveRefused> {
        let (old_parent, old_index) = {
            let mut maps = self.inner.maps.borrow_mut();
            let (old_parent, old_index) = maps.move_plan(self.inner.root, node, parent, index)?;
            if old_parent == parent && old_index == index {
                return Ok(());
            }
            maps.children
                .get_mut(&old_parent)
                .expect("the old parent's child vec exists (move_plan read it)")
                .remove(old_index);
            maps.children.entry(parent).or_default().insert(index, node);
            maps.parent_index.insert(node, parent);
            (old_parent, old_index)
        };
        self.inner.notifier.notify(&TreeChange::Removed {
            parent: NodeIdAny::new(old_parent),
            start: old_index,
            len: 1,
        });
        self.inner.notifier.notify(&TreeChange::Inserted {
            parent: NodeIdAny::new(parent),
            start: index,
            len: 1,
        });
        Ok(())
    }
}

#[cfg(test)]
// KEEP+EXCLUDE (mtcf/close, coverage): this in-source test module is
// SCAFFOLDING, not production. `#[coverage(off)]` (cfg-gated to nightly
// coverage runs only, so 1.96 still builds) keeps its test-only branches
// (never-fire subscriber closures, `_ => panic!()`/`if let Variant` capture
// arms) out of the PRODUCTION branch/region count. The production code these
// tests EXERCISE is instrumented elsewhere and still counted.
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;
    use crate::ModelChannels;
    use crate::TreeNavigation;
    use std::cell::RefCell;
    use std::rc::Rc;

    /// `new` seeds a single-node tree: the root exists, has zero children, no
    /// parent, and its item resolves.
    #[test]
    fn new_seeds_a_single_root_node() {
        let tree = MapTreeModel::<u64, String>::new(0, "root".into());
        assert_eq!(tree.root(), 0);
        assert_eq!(tree.child_count(0), 0);
        assert_eq!(tree.child(0, 0), None);
        assert_eq!(tree.parent(0), None, "root has no parent");
        assert_eq!(tree.item(0), Some("root".into()));
        // An unknown node resolves to nothing.
        assert_eq!(tree.item(99), None);
        assert_eq!(tree.child_count(99), 0);
        assert_eq!(tree.parent(99), None);
    }

    /// `insert_child` wires `children` + `parent_index` + `items` in lock-step
    /// and emits `Inserted { parent, start, len: 1 }` with `start` = the new
    /// child's index, naming the touched parent.
    #[test]
    fn insert_child_wires_maps_and_emits_inserted() {
        let mut tree = MapTreeModel::<u64, String>::new(0, "root".into());

        let captured: Rc<RefCell<Vec<(u64, usize, usize)>>> = Rc::new(RefCell::new(Vec::new()));
        let buf = captured.clone();
        let _sub = tree.subscribe(move |c: &TreeChange| {
            if let TreeChange::Inserted { parent, start, len } = c {
                let p = parent.downcast_ref::<u64>().copied().expect("u64 parent");
                buf.borrow_mut().push((p, *start, *len));
            }
        });

        tree.insert_child(0, 1, "a".into()).unwrap();
        tree.insert_child(0, 2, "b".into()).unwrap();

        // Read side: structure + back-index.
        assert_eq!(tree.child_count(0), 2);
        assert_eq!(tree.child(0, 0), Some(1));
        assert_eq!(tree.child(0, 1), Some(2));
        assert_eq!(tree.parent(1), Some(0));
        assert_eq!(tree.parent(2), Some(0));
        assert_eq!(tree.item(1), Some("a".into()));
        assert_eq!(tree.item(2), Some("b".into()));

        // Emission side: two `Inserted` under 0 at indices 0 then 1.
        assert_eq!(*captured.borrow(), vec![(0, 0, 1), (0, 1, 1)]);
    }

    /// `remove_subtree` deletes the node AND its descendants, detaches it from
    /// its parent, and emits `Removed { parent, start, len: 1 }`.
    #[test]
    fn remove_subtree_deletes_descendants_and_emits_removed() {
        let mut tree = MapTreeModel::<u64, String>::new(0, "root".into());
        tree.insert_child(0, 1, "a".into()).unwrap();
        tree.insert_child(0, 2, "b".into()).unwrap();
        tree.insert_child(1, 10, "a.0".into()).unwrap();
        tree.insert_child(1, 11, "a.1".into()).unwrap();
        tree.insert_child(10, 100, "a.0.0".into()).unwrap();

        let captured: Rc<RefCell<Vec<(u64, usize, usize)>>> = Rc::new(RefCell::new(Vec::new()));
        let buf = captured.clone();
        let _sub = tree.subscribe(move |c: &TreeChange| {
            if let TreeChange::Removed { parent, start, len } = c {
                let p = parent.downcast_ref::<u64>().copied().expect("u64 parent");
                buf.borrow_mut().push((p, *start, *len));
            }
        });

        // Remove subtree rooted at 1 (index 0 under root); descendants 10, 11,
        // 100 must all go too.
        tree.remove_subtree(1).unwrap();

        // 1 and its descendants are gone everywhere.
        for gone in [1u64, 10, 11, 100] {
            assert_eq!(tree.item(gone), None, "{gone} item removed");
            assert_eq!(tree.parent(gone), None, "{gone} back-index removed");
            assert_eq!(tree.child_count(gone), 0, "{gone} children removed");
        }
        // 1 is detached from root; only 2 remains under root, now at index 0.
        assert_eq!(tree.child_count(0), 1);
        assert_eq!(tree.child(0, 0), Some(2));
        assert_eq!(tree.parent(2), Some(0));

        // Emission: one `Removed` naming parent 0 at the index 1 occupied (0).
        assert_eq!(*captured.borrow(), vec![(0, 0, 1)]);
    }

    /// `set_item` replaces the value in place and emits `Updated { node }`;
    /// structure is untouched. The unknown-key guard refuses with
    /// `Err(SetItemError::UnknownNode)` — nothing updated, nothing inserted,
    /// nothing emitted, no structural entry minted.
    ///
    /// MTCF — band-aid-immune kill of the `set_item` `!` guard
    /// (`map_tree_model.rs:378`). Deleting the `!` inverts the guard so that
    /// *known* keys return early (no update, no emission) while *unknown* keys
    /// fall through to `items.insert(node, value) + notify(Updated)` — minting a
    /// `children`/`parent_index`-less node and a spurious `Updated`. Every arm
    /// below pins an OBSERVABLE that flips under that mutation:
    ///
    /// - KNOWN key: the value MUST change (`item(1) == Some("new")`) and exactly
    ///   ONE `Updated{1}` must fire. Deleting `!` returns early → value stays
    ///   `"old"` and the emission log stays empty: both assertions go RED.
    /// - UNKNOWN key: the value MUST NOT appear (`item(999) == None`), NO new
    ///   emission may fire (`Updated` log unchanged), and — the structural
    ///   invariant the `!` actually guards — NO `children` / `parent_index`
    ///   entry may be minted for it (`child_count(999) == 0`, `parent(999) ==
    ///   None`, total node population unchanged). Deleting `!` inserts `999` and
    ///   emits `Updated{999}`: `item(999)` becomes `Some`, the log gains a
    ///   second entry, and `999` becomes a parentless/childless ghost node — all
    ///   caught here.
    #[test]
    fn set_item_replaces_value_and_emits_updated() {
        let mut tree = MapTreeModel::<u64, String>::new(0, "root".into());
        tree.insert_child(0, 1, "old".into()).unwrap();

        // Capture EVERY emitted node id for any `Updated` change, in order.
        let captured: Rc<RefCell<Vec<u64>>> = Rc::new(RefCell::new(Vec::new()));
        let buf = captured.clone();
        let _sub = tree.subscribe(move |c: &TreeChange| {
            if let TreeChange::Updated { node } = c {
                buf.borrow_mut()
                    .push(node.downcast_ref::<u64>().copied().expect("u64 node"));
            }
        });

        // --- KNOWN key: in-place update + exactly one Updated{1}. ---
        tree.set_item(1, "new".into()).unwrap();
        assert_eq!(
            tree.item(1),
            Some("new".into()),
            "a known key's value is replaced in place"
        );
        // Structure unchanged by the update.
        assert_eq!(tree.child_count(0), 1);
        assert_eq!(tree.parent(1), Some(0));
        assert_eq!(
            *captured.borrow(),
            vec![1],
            "updating a known key emits exactly one Updated naming that node"
        );

        // --- UNKNOWN key: refused, and nothing changes. ---
        // `999` is not in the tree. The guard must reject it: no value stored,
        // no emission, and — the invariant the `!` protects — NO `children` /
        // `parent_index` entry minted (it would otherwise be a ghost node with
        // no structure). Deleting the `!` flips EACH of these observables.
        assert_eq!(
            tree.set_item(999, "ignored".into()),
            Err(SetItemError::UnknownNode),
            "set_item on an unknown key reports UnknownNode and stores nothing"
        );
        assert_eq!(
            tree.item(999),
            None,
            "an unknown key is not inserted by set_item"
        );
        assert_eq!(
            *captured.borrow(),
            vec![1],
            "an unknown set_item emits nothing — the log is unchanged"
        );
        // The structural-invariant proof: `999` minted no `children` entry
        // (would report children / be non-leaf) and no `parent_index` entry.
        assert_eq!(
            tree.child_count(999),
            0,
            "an unknown key gains no children entry"
        );
        assert_eq!(
            tree.parent(999),
            None,
            "an unknown key gains no parent_index entry"
        );
        // And the known node is wholly untouched by the rejected unknown call.
        assert_eq!(tree.item(1), Some("new".into()), "known node value intact");
    }

    /// `remove_subtree` on an unknown node is refused with `UnknownNode` (no
    /// emission); removing the root is refused with `Root` (no parent to name).
    #[test]
    fn remove_subtree_noops_are_silent() {
        let mut tree = MapTreeModel::<u64, String>::new(0, "root".into());
        tree.insert_child(0, 1, "a".into()).unwrap();

        let count: Rc<RefCell<usize>> = Rc::new(RefCell::new(0));
        let c = count.clone();
        let _sub = tree.subscribe(move |_| *c.borrow_mut() += 1);

        assert_eq!(
            tree.remove_subtree(999),
            Err(RemoveSubtreeError::UnknownNode),
            "removing an unknown node reports UnknownNode"
        );

        assert_eq!(
            tree.remove_subtree(0),
            Err(RemoveSubtreeError::Root),
            "removing the root reports Root"
        );
        assert_eq!(*count.borrow(), 0, "unknown/root removals emit nothing");
        // The tree is intact.
        assert_eq!(tree.child_count(0), 1);
        assert_eq!(tree.child(0, 0), Some(1));
    }

    /// The default `is_expandable` reads `child_count`.
    #[test]
    fn is_expandable_default_reads_child_count() {
        let mut tree = MapTreeModel::<u64, String>::new(0, "root".into());
        tree.insert_child(0, 1, "leaf".into()).unwrap();
        assert!(tree.is_expandable(0), "root with a child is expandable");
        assert!(!tree.is_expandable(1), "a leaf is not expandable");
    }

    /// CARD D (finding S4) — `MapTreeModel` is `Clone` with **shared-handle**
    /// semantics: a clone is another handle to the **same** data + notifier
    /// (like a `Signal` / a `Notifier` handle), NOT a
    /// deep copy of the data. This lets the model live in `Clone` app-state and
    /// be handed **by value** to a `ColumnView` while a sibling clone drives the
    /// mutations the view observes.
    ///
    /// Band-aid-immune, and specifically immune to the "two data stores, one
    /// notifier" footgun. Every arm pins an observable that
    /// flips under a wrong impl:
    ///
    /// - **SOURCE-PRESENCE**: `m.clone()` must compile. At HEAD (no `Clone`
    ///   impl) the crate does not compile → RED (source-presence idiom).
    /// - **SHARED NOTIFIER**: a subscriber registered on the ORIGINAL `m` fires
    ///   when the clone `m2` mutates. A per-clone (unshared / fresh) notifier
    ///   would leave the original's log empty.
    /// - **EXACTLY ONCE — no duplicate**: the subscriber fires **exactly once**
    ///   per mutation; a double-notify or two-notifier wiring would over-count.
    /// - **SHARED DATA**: reading structure through `m` reflects the mutation
    ///   done through `m2` (`child_count` / `child` / `parent` / `item`). The
    ///   deep-copy-data + shared-notifier footgun fires the subscriber but
    ///   leaves `m`'s data stale → the data assertions go RED, rejecting it.
    /// - **SYMMETRIC**: a subscriber on the clone `m2` also sees a mutation made
    ///   through the original `m`, again exactly once.
    #[test]
    fn clone_is_a_shared_handle_same_data_and_notifier() {
        let mut m = MapTreeModel::<u64, String>::new(0, "root".into());

        // Capture EVERY change on a subscriber registered on the ORIGINAL
        // handle, as (tag, key, index): 'I' = Inserted{parent, start},
        // 'U' = Updated{node}, 'R' = Removed{parent, start}. The full ordered
        // log proves both cardinality (exactly-once, no duplicate) and payload.
        let m_log: Rc<RefCell<Vec<(char, u64, usize)>>> = Rc::new(RefCell::new(Vec::new()));
        let m_log_in = m_log.clone();
        let _sub_m = m.subscribe(move |c: &TreeChange| match c {
            TreeChange::Inserted { parent, start, .. } => m_log_in.borrow_mut().push((
                'I',
                parent.downcast_ref::<u64>().copied().expect("u64 parent"),
                *start,
            )),
            TreeChange::Updated { node } => m_log_in.borrow_mut().push((
                'U',
                node.downcast_ref::<u64>().copied().expect("u64 node"),
                0,
            )),
            TreeChange::Removed { parent, start, .. } => m_log_in.borrow_mut().push((
                'R',
                parent.downcast_ref::<u64>().copied().expect("u64 parent"),
                *start,
            )),
            _ => {}
        });

        // SHARED-HANDLE clone — a cheap handle-clone, NOT a deep copy.
        let mut m2 = m.clone();

        // Mutate through the CLONE.
        m2.insert_child(0, 1, "a".into()).unwrap();

        // SHARED NOTIFIER + EXACTLY ONCE: the original's subscriber saw exactly
        // one Inserted{parent 0, start 0} and nothing duplicated.
        assert_eq!(
            *m_log.borrow(),
            vec![('I', 0, 0)],
            "a mutation through the clone notifies the ORIGINAL's subscriber exactly once (shared notifier, no duplicate)"
        );

        // SHARED DATA: reading through the ORIGINAL reflects the clone's write.
        assert_eq!(
            m.child_count(0),
            1,
            "shared data: original sees the clone's insert"
        );
        assert_eq!(m.child(0, 0), Some(1));
        assert_eq!(m.parent(1), Some(0));
        assert_eq!(m.item(1), Some("a".into()));

        // SYMMETRIC: a subscriber on the CLONE sees a mutation through the
        // original, also exactly once.
        let m2_log: Rc<RefCell<Vec<(char, u64, usize)>>> = Rc::new(RefCell::new(Vec::new()));
        let m2_log_in = m2_log.clone();
        let _sub_m2 = m2.subscribe(move |c: &TreeChange| {
            if let TreeChange::Updated { node } = c {
                m2_log_in.borrow_mut().push((
                    'U',
                    node.downcast_ref::<u64>().copied().expect("u64 node"),
                    0,
                ));
            }
        });

        m.set_item(1, "b".into()).unwrap();

        assert_eq!(
            *m2_log.borrow(),
            vec![('U', 1, 0)],
            "a mutation through the original notifies the CLONE's subscriber exactly once"
        );
        assert_eq!(
            m2.item(1),
            Some("b".into()),
            "shared data: clone sees the original's update"
        );

        // The original's subscriber ALSO recorded the update exactly once more
        // (still shared, still exactly-once): the full ordered log is
        // [Inserted{0,0}, Updated{1}] — no duplicate of either event.
        assert_eq!(
            *m_log.borrow(),
            vec![('I', 0, 0), ('U', 1, 0)],
            "both handles' subscribers fire on every shared mutation, each exactly once"
        );
    }
}
