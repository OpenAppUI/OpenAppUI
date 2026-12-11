//! Semantic wrappers retain authoritative run IDs and selection routing.
use super::{compose_local_rect, AxTextContent, HashMap, HashSet, HeadingNodeMaps, WidgetId};
use openapp_a11y::AxTextHeading;
use std::ops::Range;

pub(super) fn validated(data: &[AxTextHeading], count: usize) -> Option<Vec<&AxTextHeading>> {
    let mut keys = HashSet::new();
    if data.iter().any(|h| {
        !(1..=6).contains(&h.level)
            || h.runs.start >= h.runs.end
            || h.runs.end > count
            || !keys.insert(h.key)
    }) {
        return None;
    }
    let mut groups: Vec<_> = data.iter().collect();
    groups.sort_by_key(|h| h.runs.start);
    if groups
        .windows(2)
        .any(|pair| pair[0].runs.end > pair[1].runs.start)
    {
        return None;
    }
    Some(groups)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn attach_groups(
    content: &AxTextContent,
    data: &[AxTextHeading],
    runs: &[accesskit::NodeId],
    ids: &mut HashMap<u64, accesskit::NodeId>,
    next: &mut u64,
    bounds: Option<accesskit::Rect>,
    scale: f64,
    dropped: &mut Vec<accesskit::NodeId>,
    nodes: &mut Vec<(accesskit::NodeId, accesskit::Node)>,
) -> Vec<(Range<usize>, accesskit::NodeId)> {
    let groups = validated(data, content.runs.len()).unwrap_or_default();
    let keep: HashSet<_> = groups.iter().map(|h| h.key).collect();
    ids.retain(|key, id| {
        if keep.contains(key) {
            true
        } else {
            dropped.push(*id);
            false
        }
    });
    groups
        .into_iter()
        .map(|heading| {
            let id = *ids.entry(heading.key).or_insert_with(|| {
                let id = accesskit::NodeId(*next);
                *next += 1;
                id
            });
            let mut node = accesskit::Node::new(accesskit::Role::Heading);
            node.set_level(heading.level);
            node.set_children(runs[heading.runs.clone()].to_vec());
            let rect = content.runs[heading.runs.clone()]
                .iter()
                .filter_map(|run| compose_local_rect(bounds, run.bounds, scale))
                .reduce(|a, b| accesskit::Rect {
                    x0: a.x0.min(b.x0),
                    y0: a.y0.min(b.y0),
                    x1: a.x1.max(b.x1),
                    y1: a.y1.max(b.y1),
                });
            if let Some(rect) = rect {
                node.set_bounds(rect);
            }
            nodes.push((id, node));
            (heading.runs.clone(), id)
        })
        .collect()
}

pub(super) fn shed_widget(
    widget: WidgetId,
    maps: &mut HeadingNodeMaps,
    dropped: &mut Vec<accesskit::NodeId>,
) {
    if let Some(old) = maps.remove(&widget) {
        dropped.extend(old.into_values());
    }
}
