//! One expanded-path projection for Tree and TreeGrid. No collapsed subtree is
//! traversed, and every consumer shares its stable-key/position/AX indexes.
use openapp_model::TreeModel;
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    hash::Hash,
    rc::Rc,
};
pub(crate) struct VisibleRows<Id> {
    pub rows: Vec<(Id, usize)>,
    pub index: HashMap<Id, usize>,
    pub ax_index: HashMap<u64, Id>,
    pub revision: u64,
    pub expanded: HashSet<Id>,
}
impl<Id: Copy + Eq + Hash> openapp_widget::RowKeys<Id> for VisibleRows<Id> {
    fn len(&self) -> usize {
        self.rows.len()
    }
    fn key_at(&self, position: usize) -> Option<Id> {
        self.rows.get(position).map(|&(id, _)| id)
    }
    fn position(&self, key: &Id) -> Option<usize> {
        self.index.get(key).copied()
    }
}
pub(crate) type RowCache<Id> = RefCell<Option<Rc<VisibleRows<Id>>>>;
pub(crate) fn project<M: TreeModel>(
    model: &M,
    expanded: HashSet<M::NodeId>,
    cache: &RowCache<M::NodeId>,
) -> (Rc<VisibleRows<M::NodeId>>, bool) {
    let reactivity = model.reactivity();
    reactivity.track_content();
    reactivity.track_geometry();
    project_untracked(model, expanded, cache)
}
pub(crate) fn project_untracked<M: TreeModel>(
    model: &M,
    expanded: HashSet<M::NodeId>,
    cache: &RowCache<M::NodeId>,
) -> (Rc<VisibleRows<M::NodeId>>, bool) {
    let revision = model.reactivity().revision();
    if let Some(rows) = &*cache.borrow() {
        if rows.revision == revision && rows.expanded == expanded {
            return (rows.clone(), false);
        }
    }
    let mut rows = Vec::new();
    let mut stack = vec![(model.root_untracked(), 0)];
    while let Some((id, depth)) = stack.pop() {
        rows.push((id, depth));
        if expanded.contains(&id) {
            for child in model.children_untracked(id).into_iter().rev() {
                stack.push((child, depth + 1));
            }
        }
    }
    let index = rows
        .iter()
        .enumerate()
        .map(|(pos, (id, _))| (*id, pos))
        .collect();
    let ax_index = rows
        .iter()
        .map(|(id, _)| (openapp_widget::ax_key(id), *id))
        .collect();
    let rows = Rc::new(VisibleRows {
        rows,
        index,
        ax_index,
        revision,
        expanded,
    });
    *cache.borrow_mut() = Some(rows.clone());
    (rows, true)
}

/// Expansion is the shared signal write; membership reads load no subtree.
pub(crate) fn set_expanded<Id: Copy + Eq + Hash>(
    signal: &openapp_signals::SignalBinding<HashSet<Id>>,
    id: Id,
    expanded: bool,
) {
    if signal.peek().contains(&id) != expanded {
        signal.update_if_changed(|s| {
            if expanded {
                s.insert(id);
            } else {
                s.remove(&id);
            }
        });
    }
}
