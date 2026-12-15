use super::*;
use crate::runtime::tests_support::on_main;
use crate::{
    hit_test::WidgetBounds,
    lifecycle::Transition,
    mapping::{Mapping, MappingValue},
    OverlayKind, PaintCtx, Renderable,
};
use openapp_geo::space::{Committed, Rect};

struct Node(Mapping);
impl Renderable for Node {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Node {
    fn measure_context(
        &self,
        _: &crate::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(crate::MeasureInput) -> crate::Measured>> {
        Some(Box::new(move |_input| {
            crate::Measured::new(openapp_geo::Size::default()).with_first_baseline(None)
        }))
    }
    fn style_properties(&self) -> Option<&crate::StyleProps> {
        None
    }
    fn mapping(&self) -> Mapping {
        self.0.clone()
    }
}
fn node(arena: &mut WidgetArena, bounds: &mut WidgetBounds, mapping: Mapping) -> WidgetId {
    let id = arena.insert_dyn(Box::new(Node(mapping))).0;
    bounds.insert(id, Rect::<Committed>::new(0.0, 0.0, 40.0, 30.0));
    id
}
// Original bounded walk is an independent oracle, including malformed ancestry.
fn uncached(arena: &WidgetArena, id: WidgetId) -> bool {
    if arena.get(id).is_none() || arena.visibility(id) != crate::Visibility::Shown {
        return false;
    }
    let mut current = Some(id);
    let mut hops = 0;
    while let Some(id) = current {
        if !arena.mappings.published_visible(id) {
            return false;
        }
        if matches!(arena.state(id), crate::NodeState::Overlay { .. }) {
            break;
        }
        hops += 1;
        if hops > arena.len() {
            return false;
        }
        current = arena.parent_of(id);
    }
    true
}
fn parity(arena: &WidgetArena, ids: &[WidgetId]) {
    for id in ids.iter().rev().chain(ids).chain(ids.iter().rev()) {
        assert_eq!(
            arena.subtree_visible(*id),
            uncached(arena, *id),
            "node {id:?}"
        );
    }
}

#[test]
fn shared_ancestry_is_resolved_once_and_warm_reads_do_no_walk() {
    on_main(|| {
        let mut arena = WidgetArena::new();
        let mut bounds = WidgetBounds::new();
        let mut ids = Vec::new();
        for _ in 0..128 {
            let id = node(&mut arena, &mut bounds, Mapping::new());
            if let Some(parent) = ids.last() {
                arena.record_parent_link(id, *parent);
            }
            ids.push(id);
        }
        arena.mappings.publish(&arena, &bounds);
        let start = arena.mapping_ancestry_steps.get();
        parity(&arena, &ids);
        assert!(
            arena.mapping_ancestry_steps.get() - start <= ids.len(),
            "shared ancestry must be linear, not one full walk per descendant"
        );
        let warm = arena.mapping_ancestry_steps.get();
        parity(&arena, &ids);
        assert_eq!(
            arena.mapping_ancestry_steps.get(),
            warm,
            "unchanged publication must reuse ancestry answers"
        );
    });
}
#[test]
fn signal_visibility_stays_published_until_full_or_partial_publication() {
    on_main(|| {
        let mut arena = WidgetArena::new();
        let mut bounds = WidgetBounds::new();
        let shown = Signal::new(true);
        let parent = node(
            &mut arena,
            &mut bounds,
            Mapping::new().visible(shown.clone()),
        );
        let child = node(&mut arena, &mut bounds, Mapping::new());
        arena.record_parent_link(child, parent);
        assert!(arena.subtree_visible(child)); // Ordinary unresolved declaration.
        arena.mappings.publish(&arena, &bounds);
        assert!(arena.subtree_visible(child));
        shown.set(false);
        assert!(
            arena.subtree_visible(child),
            "unpublished signal cannot change current geometry"
        );
        let fresh = node(&mut arena, &mut bounds, Mapping::new().visible(false));
        assert!(arena.subtree_visible(fresh));
        arena.mappings.publish_new_subtree(
            &arena,
            &bounds,
            &std::collections::HashSet::from([fresh]),
        );
        assert!(!arena.subtree_visible(fresh));
        assert!(arena.subtree_visible(child));
        assert!(arena.mappings.needs_publication(&bounds));
        arena.mappings.publish(&arena, &bounds);
        assert!(!arena.subtree_visible(child));
        shown.set(true);
        assert!(!arena.subtree_visible(child));
        arena.mappings.publish(&arena, &bounds);
        assert!(arena.subtree_visible(child));
    });
}
#[test]
fn volatile_mapping_is_evaluated_by_publication_not_visibility_readers() {
    on_main(|| {
        let mut arena = WidgetArena::new();
        let mut bounds = WidgetBounds::new();
        let shown = Rc::new(Cell::new(true));
        let calls = Rc::new(Cell::new(0));
        let (source, reads) = (shown.clone(), calls.clone());
        let parent = node(
            &mut arena,
            &mut bounds,
            Mapping::new().visible(MappingValue::computed(move |_| {
                reads.set(reads.get() + 1);
                source.get()
            })),
        );
        let child = node(&mut arena, &mut bounds, Mapping::new());
        arena.record_parent_link(child, parent);
        for expected in [true, false, true, false] {
            shown.set(expected);
            let before = calls.get();
            arena.mappings.publish(&arena, &bounds);
            assert!(calls.get() > before);
            let published = calls.get();
            for _ in 0..8 {
                assert_eq!(arena.subtree_visible(child), expected);
            }
            assert_eq!(
                calls.get(),
                published,
                "readers must not evaluate volatile declarations"
            );
        }
    });
}
#[test]
fn lifecycle_and_overlay_boundaries_do_not_share_mapping_eligibility() {
    on_main(|| {
        let mut arena = WidgetArena::new();
        let mut bounds = WidgetBounds::new();
        let parent = node(&mut arena, &mut bounds, Mapping::new().visible(false));
        let overlay = node(&mut arena, &mut bounds, Mapping::new());
        arena.record_parent_link(overlay, parent);
        let child = node(&mut arena, &mut bounds, Mapping::new());
        arena.record_parent_link(child, overlay);
        arena.mappings.publish(&arena, &bounds);
        assert!(!arena.subtree_visible(child));
        arena.transition(
            overlay,
            Transition::Root {
                kind: OverlayKind::Popup,
                active: true,
            },
        );
        assert!(
            arena.subtree_visible(child),
            "active overlay stops the mapping ancestry walk"
        );
        arena.transition(parent, Transition::Hide { by: parent });
        assert!(arena.subtree_visible(child));
        arena.transition(
            overlay,
            Transition::Root {
                kind: OverlayKind::Popup,
                active: false,
            },
        );
        assert!(!arena.subtree_visible(child));
        arena.transition(
            overlay,
            Transition::Root {
                kind: OverlayKind::Popup,
                active: true,
            },
        );
        assert!(arena.subtree_visible(child));
        arena
            .mappings
            .insert(overlay, Mapping::new().visible(false));
        arena.mappings.publish(&arena, &bounds);
        assert!(
            !arena.subtree_visible(child),
            "overlay's own mapping still participates"
        );
        arena.mappings.remove(overlay);
        assert!(arena.subtree_visible(child));
        arena.transition(overlay, Transition::Unroot);
        assert!(!arena.subtree_visible(child));
        arena.transition(parent, Transition::Reveal);
        assert!(
            !arena.subtree_visible(child),
            "mapping remains hidden independently of lifecycle"
        );
        arena.mappings.remove(parent);
        assert!(arena.subtree_visible(child));
        arena.enqueue_drop(parent);
        assert!(!arena.subtree_visible(child));
    });
}
#[test]
fn reparent_loan_return_removal_and_replacement_invalidate_answers() {
    on_main(|| {
        let mut arena = WidgetArena::new();
        let mut bounds = WidgetBounds::new();
        let parent = node(&mut arena, &mut bounds, Mapping::new());
        let hidden = node(&mut arena, &mut bounds, Mapping::new().visible(false));
        let child = node(&mut arena, &mut bounds, Mapping::new());
        arena.record_parent_link(child, parent);
        arena.mappings.publish(&arena, &bounds);
        assert!(arena.subtree_visible(child));
        arena.record_parent_link(child, hidden);
        assert!(!arena.subtree_visible(child));
        arena.record_parent_link(child, parent);
        assert!(arena.subtree_visible(child));
        assert_eq!(
            arena.lend(child, hidden),
            crate::lifecycle::Outcome::Changed
        );
        assert!(!arena.subtree_visible(child));
        arena.return_lent(child);
        assert!(arena.subtree_visible(child));
        arena.mappings.insert(parent, Mapping::new().visible(false));
        arena.mappings.publish(&arena, &bounds);
        assert!(!arena.subtree_visible(child));
        arena.remove(parent);
        assert!(!arena.subtree_visible(parent));
        assert!(arena.subtree_visible(child));
        let replacement = node(&mut arena, &mut bounds, Mapping::new().visible(false));
        assert_ne!(parent, replacement);
        arena.record_parent_link(child, replacement);
        arena.mappings.publish(&arena, &bounds);
        assert!(!arena.subtree_visible(child));
        arena.mappings.retire();
        assert!(arena.subtree_visible(child));
    });
}
#[test]
fn malformed_parent_cycles_and_missing_nodes_keep_original_hop_limit() {
    on_main(|| {
        let mut arena = WidgetArena::new();
        let mut bounds = WidgetBounds::new();
        let a = node(&mut arena, &mut bounds, Mapping::new());
        let b = node(&mut arena, &mut bounds, Mapping::new());
        arena.record_parent_link(a, b);
        arena.record_parent_link(b, a);
        parity(&arena, &[a, b]);
        assert!(!arena.subtree_visible(a));
        arena.transition(
            b,
            Transition::Root {
                kind: OverlayKind::Popup,
                active: true,
            },
        );
        parity(&arena, &[a, b]);
        assert!(arena.subtree_visible(a));
        arena.transition(b, Transition::Unroot);
        // A real arena-minted identity whose node has retired, so malformed
        // ancestry exercises a missing node without forging a WidgetId.
        let missing = node(&mut arena, &mut bounds, Mapping::new());
        arena
            .remove(missing)
            .expect("the oracle's missing node was resident");
        arena.record_parent_link(b, missing);
        assert!(arena.subtree_visible(b)); // Exactly two non-overlay hops.
        assert!(
            !arena.subtree_visible(a),
            "memo hit must not bypass the original bounded walk"
        );
        parity(&arena, &[a, b, missing]);
    });
}
#[test]
fn mapping_and_lifecycle_permutations_match_original_walk_cold_and_warm() {
    on_main(|| {
        let mut arena = WidgetArena::new();
        let mut bounds = WidgetBounds::new();
        let ids: Vec<_> = (0..16)
            .map(|_| node(&mut arena, &mut bounds, Mapping::new()))
            .collect();
        for iteration in 0..64 {
            for (i, id) in ids.iter().copied().enumerate() {
                arena.transition(id, Transition::Reveal);
                arena.transition(id, Transition::Unroot);
                arena.record_parent_link(id, ids[(i * 7 + iteration * 3) % ids.len()]);
                arena
                    .mappings
                    .insert(id, Mapping::new().visible((iteration + i * 3) % 5 != 0));
                if (iteration + i) % 7 == 0 {
                    arena.transition(
                        id,
                        Transition::Root {
                            kind: OverlayKind::Presenter,
                            active: i % 3 != 0,
                        },
                    );
                }
                if (iteration + i) % 11 == 0 {
                    arena.transition(id, Transition::Hide { by: ids[0] });
                }
            }
            parity(&arena, &ids); // New declarations are unresolved.
            arena.mappings.publish(&arena, &bounds);
            parity(&arena, &ids);
        }
    });
}

#[test]
fn frame_dependent_visibility_and_frozen_publications_preserve_their_boundary() {
    on_main(|| {
        let mut arena = WidgetArena::new();
        let mut bounds = WidgetBounds::new();
        arena.set_owning_window_raw(17);
        let shown = Signal::new(true);
        let parent = node(
            &mut arena,
            &mut bounds,
            Mapping::new().visible(MappingValue::from(shown.clone()).with_frame(|value, _| value)),
        );
        let child = node(&mut arena, &mut bounds, Mapping::new());
        arena.record_parent_link(child, parent);
        assert!(
            !arena.subtree_visible(child),
            "unresolved Frame projection cannot provide visible geometry"
        );
        arena.mappings.publish(&arena, &bounds);
        assert!(arena.subtree_visible(child));
        {
            let _publication = arena.mappings.hold_publication(&arena, &bounds);
            shown.set(false);
            arena.mappings.publish(&arena, &bounds);
            assert!(
                arena.subtree_visible(child),
                "frozen publication retains its visibility decision"
            );
        }
        arena.mappings.publish(&arena, &bounds);
        assert!(!arena.subtree_visible(child));
        shown.set(true);
        arena.mappings.publish(&arena, &bounds);
        assert!(arena.subtree_visible(child));
    });
}
