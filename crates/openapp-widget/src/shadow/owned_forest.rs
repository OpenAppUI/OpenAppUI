//! Independent ownership/attachment validation above the per-root raw-node contract.
//! A local tree cannot establish that its external child root exists elsewhere.
use openapp_geo::WidgetId;
use std::collections::{HashMap, VecDeque};

#[derive(Clone)]
pub(crate) struct OwnedRootFacts {
    pub registered: WidgetId,
    pub root: WidgetId,
    pub anchored_by: Option<WidgetId>,
    pub members: Vec<WidgetId>,
    pub children: Vec<(WidgetId, WidgetId)>,
    pub preflight_work: super::commit_geometry::GeometryWork,
}
#[derive(Default, Debug)]
pub(crate) struct ForestWork {
    pub root_visits: usize,
    pub member_visits: usize,
    pub edge_visits: usize,
    pub queue_visits: usize,
    pub source_steps: usize,
    pub max_queue_len: usize,
}
impl ForestWork {
    #[cfg(test)]
    pub(crate) fn steps(&self) -> usize {
        self.root_visits
            + self.member_visits
            + self.edge_visits
            + self.queue_visits
            + self.source_steps
    }
}
/// Membership comes from raw owner maps, edges from declaring viewport records,
/// and anchored_by from actual RootStamp. Candidate geometry supplies none of them.
pub(crate) fn validate_owned_forest(
    roots: &[OwnedRootFacts],
) -> (Result<Vec<usize>, String>, ForestWork) {
    let mut work = ForestWork::default();
    let result = (|| {
        let mut by_root = HashMap::new();
        let mut by_member = HashMap::new();
        for (index, root) in roots.iter().enumerate() {
            work.root_visits += 1;
            work.source_steps += root.preflight_work.steps;
            if root.registered != root.root {
                return Err(format!(
                    "InvalidInput: registered root {:?} owns a different raw root {:?}",
                    root.registered, root.root
                ));
            }
            if by_root.insert(root.root, index).is_some() {
                return Err(format!(
                    "InvalidInput: duplicate owned root {:?}",
                    root.root
                ));
            }
            let mut contains_root = false;
            for &member in &root.members {
                work.member_visits += 1;
                contains_root |= member == root.root;
                if let Some(other) = by_member.insert(member, index) {
                    return Err(format!(
                        "InvalidInput: WidgetId {} has duplicate owners {:?} and {:?}",
                        member.raw().get(),
                        roots[other].root,
                        root.root
                    ));
                }
            }
            if !contains_root {
                return Err(format!(
                    "InvalidInput: root {:?} has no raw content mapping",
                    root.root
                ));
            }
        }
        let mut parent = vec![None; roots.len()];
        let mut children = vec![Vec::new(); roots.len()];
        for (index, root) in roots.iter().enumerate() {
            work.root_visits += 1;
            for &(viewport, content) in &root.children {
                work.edge_visits += 1;
                if by_member.get(&viewport) != Some(&index) {
                    return Err(format!(
                        "InvalidInput: viewport {:?} is not owned by declaring root {:?}",
                        viewport, root.root
                    ));
                }
                let Some(&child) = by_root.get(&content) else {
                    return Err(format!(
                        "InvalidInput: viewport {:?} declares missing owned content root {:?}",
                        viewport, content
                    ));
                };
                if roots[child].anchored_by != Some(viewport) {
                    return Err(format!(
                        "InvalidInput: root {:?} is not stamped by its declaring viewport {:?}",
                        content, viewport
                    ));
                }
                if parent[child].replace(index).is_some() {
                    return Err(format!(
                        "InvalidInput: content root {:?} has more than one attachment",
                        content
                    ));
                }
                children[index].push(child);
            }
        }
        for (index, root) in roots.iter().enumerate() {
            work.root_visits += 1;
            if root.anchored_by.is_some() != parent[index].is_some() {
                return Err(format!(
                    "InvalidInput: root {:?} has an orphan ScrollContent stamp",
                    root.root
                ));
            }
        }
        let mut queue = VecDeque::new();
        for (index, owner) in parent.iter().enumerate() {
            work.root_visits += 1;
            if owner.is_none() {
                queue.push_back(index);
            }
        }
        work.max_queue_len = queue.len();
        let mut order = Vec::with_capacity(roots.len());
        while let Some(index) = queue.pop_front() {
            work.queue_visits += 1;
            order.push(index);
            for &child in &children[index] {
                work.edge_visits += 1;
                queue.push_back(child);
                work.max_queue_len = work.max_queue_len.max(queue.len());
            }
        }
        if order.len() != roots.len() {
            let reached: std::collections::HashSet<_> = order
                .iter()
                .copied()
                .inspect(|_| work.root_visits += 1)
                .collect();
            let involved = roots
                .iter()
                .enumerate()
                .find(|(index, _)| {
                    work.root_visits += 1;
                    !reached.contains(index)
                })
                .unwrap()
                .1
                .root;
            return Err(format!(
                "InvalidInput: owned root attachment cycle; WidgetId {}",
                involved.raw().get()
            ));
        }
        Ok(order)
    })();
    (result, work)
}

#[cfg(debug_assertions)]
pub(crate) fn assert_valid(result: Result<(), String>) {
    if let Err(error) = result {
        panic!("OWNED ROOT CONTRACT VIOLATION: {}", error);
    }
}
