//! **a11y-airtight Wave 3 (coverage)** — close the dark arms of the workhorse
//! incremental publisher `publish_ax_incremental_with_lookup_and_text` +
//! `attach_text_runs` that the a11y witness union never drove:
//!
//!  * **`attach_text_runs` geometry legs** (`accessibility_publish.rs:546-567`):
//!    run `bounds` = `parent_bounds + local·scale`, and `character_positions` /
//!    `character_widths` = `local·scale`. Asserted at `scale = 2.0` against the
//!    published `Role::TextRun` node (the `AXBoundsForRange` / magnifier-caret
//!    source).
//!  * **run-count SHRINK drain** (`attach_text_runs:530-533`): a widget whose
//!    run count drops evicts the excess synthetic run ids from
//!    `ax_text_run_nodes` + `ax_text_run_owner`, and the frame emits only the
//!    surviving runs (the parent's re-published children list is the removal
//!    signal).
//!  * **the `text_of` Some→None stale-drop arm** (`:1181-1189`): a still-
//!    publishing widget whose `accessibility_text()` flips to `None` sheds its
//!    stale run ids.
//!  * **the #05 re-emit-surviving-parent arm** (`:1211-1245`): a RESIDENT child
//!    that stopped publishing (`accessibility()` → `None`) makes the publisher
//!    re-emit its surviving parent with the now-filtered children list — the
//!    only accesskit-0.24 removal signal for the ghost child.
//!
//! Band-aid-immune: every assertion reads a published `accesskit` node/id or a
//! post-publish `WindowAxState` map entry — never a source string. Pure
//! functions over synthetic closures ⇒ no signals runtime ⇒ no `on_main`.
#![forbid(unsafe_code)]

use openapp_widget::AxTextRunDirection as _;
use std::num::NonZeroU64;

use openapp_geo::WidgetId;
use openapp_widget::{publish_ax_incremental_with_lookup_and_text, AxRelations, WindowAxState};
use openapp_widget::{AccessibilityNode, AxItemCollection, AxRole, AxTextContent, AxTextRun};

fn wid(n: u64) -> WidgetId {
    WidgetId::from_raw(NonZeroU64::new(n).unwrap())
}
fn node_id(w: WidgetId) -> accesskit::NodeId {
    accesskit::NodeId(w.raw().get())
}

fn editor_node(value: &str) -> AccessibilityNode {
    AccessibilityNode::new(AxRole::MultilineTextField)
        .with_name(Some("editor".into()))
        .with_value(Some(value.into()))
}

/// A run with the geometry legs populated (widget-local logical px).
fn geo_run(text: &str, bounds: [f32; 4], positions: Vec<f32>, widths: Vec<f32>) -> AxTextRun {
    let character_lengths: Vec<u8> = text.chars().map(|c| c.len_utf8() as u8).collect();
    AxTextRun::new(text, character_lengths)
        .with_layout_direction(openapp_geo::LayoutDirection::Ltr)
        .with_bounds(Some(bounds))
        .with_character_positions(Some(positions))
        .with_character_widths(Some(widths))
}

/// A geometry-less run (only the base run-emit legs).
fn plain_run(text: &str) -> AxTextRun {
    let character_lengths: Vec<u8> = text.chars().map(|c| c.len_utf8() as u8).collect();
    AxTextRun::new(text, character_lengths).with_layout_direction(openapp_geo::LayoutDirection::Ltr)
}

fn text_runs(update: &accesskit::TreeUpdate) -> Vec<&accesskit::Node> {
    update
        .nodes
        .iter()
        .filter(|(_, n)| n.role() == accesskit::Role::TextRun)
        .map(|(_, n)| n)
        .collect()
}

// ── attach_text_runs geometry legs (bounds + positions + widths × scale) ─────

#[test]
fn text_run_geometry_scales_bounds_positions_and_widths() {
    let editor = wid(10);
    let scale = 2.0;
    let parent_bounds = accesskit::Rect {
        x0: 10.0,
        y0: 20.0,
        x1: 110.0,
        y1: 120.0,
    };
    // Widget-local run rect [x=2, y=3, w=4, h=5]; per-char positions/widths.
    let content = AxTextContent::new(vec![geo_run(
        "abc",
        [2.0, 3.0, 4.0, 5.0],
        vec![0.0, 1.0, 2.0],
        vec![1.0, 1.0, 1.0],
    )]);

    let mut state = WindowAxState::new();
    state.ax_dirty_set_mut().insert(editor);
    let update = publish_ax_incremental_with_lookup_and_text(
        &mut state,
        |id: WidgetId| (id == editor).then(|| editor_node("abc")),
        |_: WidgetId| Vec::<WidgetId>::new(),
        move |_: WidgetId| Some(parent_bounds),
        |_: WidgetId| AxRelations::default(),
        move |id: WidgetId| (id == editor).then(|| content.clone()),
        |_: WidgetId| None::<AxItemCollection>,
        scale,
        Some(editor),
    );

    let runs = text_runs(&update);
    assert_eq!(runs.len(), 1, "exactly one TextRun emitted");
    let run = runs[0];

    // bounds = parent_bounds + local·scale.
    let b = run.bounds().expect("geometry leg attaches run bounds");
    assert_eq!(
        b,
        accesskit::Rect {
            x0: 10.0 + 2.0 * scale,         // 14
            y0: 20.0 + 3.0 * scale,         // 26
            x1: 10.0 + (2.0 + 4.0) * scale, // 22
            y1: 20.0 + (3.0 + 5.0) * scale, // 36
        },
        "run bounds = parent_bounds offset + widget-local rect × scale"
    );
    // positions/widths scale into the same physical units.
    assert_eq!(run.character_positions(), Some(&[0.0, 2.0, 4.0][..]));
    assert_eq!(run.character_widths(), Some(&[2.0, 2.0, 2.0][..]));
}

#[test]
fn text_run_without_parent_bounds_stays_boundless_but_still_emits() {
    // parent_bounds None (not laid out): the geometry legs no-op, the base
    // run-emit still publishes the TextRun (selection/line reporting survive).
    let editor = wid(11);
    let content = AxTextContent::new(vec![geo_run(
        "x",
        [1.0, 1.0, 1.0, 1.0],
        vec![0.0],
        vec![1.0],
    )]);
    let mut state = WindowAxState::new();
    state.ax_dirty_set_mut().insert(editor);
    let update = publish_ax_incremental_with_lookup_and_text(
        &mut state,
        |id: WidgetId| (id == editor).then(|| editor_node("x")),
        |_: WidgetId| Vec::<WidgetId>::new(),
        |_: WidgetId| None, // no committed bounds
        |_: WidgetId| AxRelations::default(),
        move |id: WidgetId| (id == editor).then(|| content.clone()),
        |_: WidgetId| None::<AxItemCollection>,
        1.0,
        Some(editor),
    );
    let runs = text_runs(&update);
    assert_eq!(runs.len(), 1);
    assert!(
        runs[0].bounds().is_none(),
        "no parent bounds ⇒ the run is boundless, not crashed"
    );
}

// ── run-count SHRINK drain ──────────────────────────────────────────────────

#[test]
fn shrinking_run_count_evicts_excess_run_ids_from_state_and_update() {
    let editor = wid(20);
    let three = AxTextContent::new(vec![plain_run("a"), plain_run("b"), plain_run("c")]);
    let one = AxTextContent::new(vec![plain_run("a")]);
    let mut state = WindowAxState::new();

    // Frame 1: three runs → three stable synthetic ids minted + owned.
    let publish = |state: &mut WindowAxState, content: AxTextContent| {
        state.ax_dirty_set_mut().insert(editor);
        publish_ax_incremental_with_lookup_and_text(
            state,
            |id: WidgetId| (id == editor).then(|| editor_node("abc")),
            |_: WidgetId| Vec::<WidgetId>::new(),
            |_: WidgetId| None,
            |_: WidgetId| AxRelations::default(),
            move |id: WidgetId| (id == editor).then(|| content.clone()),
            |_: WidgetId| None::<AxItemCollection>,
            1.0,
            Some(editor),
        )
    };
    let _ = publish(&mut state, three);
    assert_eq!(
        state.ax_text_run_nodes().get(&editor).map(|v| v.len()),
        Some(3),
        "three runs mint three stable ids"
    );
    let ids_before = state.ax_text_run_nodes()[&editor].clone();
    assert_eq!(state.ax_text_run_owner().len(), 3, "three owner edges");

    // Frame 2: one run → the two excess ids drain out of both maps, and only the
    // surviving run node is emitted.
    let update = publish(&mut state, one);
    assert_eq!(
        state.ax_text_run_nodes().get(&editor).map(|v| v.len()),
        Some(1),
        "run count shrinks to one in state"
    );
    // The two dropped ids are gone from the owner map…
    assert!(
        !state.ax_text_run_owner().contains_key(&ids_before[1])
            && !state.ax_text_run_owner().contains_key(&ids_before[2]),
        "excess run ids are evicted from ax_text_run_owner"
    );
    // …and the surviving id keeps its owner edge.
    assert!(state.ax_text_run_owner().contains_key(&ids_before[0]));
    assert_eq!(
        text_runs(&update).len(),
        1,
        "only the surviving run is emitted"
    );
    // The drop queue was drained by the end-of-publish eviction.
    assert!(state.ax_dropped_this_frame().is_empty());
}

// ── text_of Some → None stale-drop arm (widget still publishes) ──────────────

#[test]
fn text_flip_to_none_sheds_run_ids_while_the_widget_keeps_publishing() {
    let editor = wid(30);
    let two = AxTextContent::new(vec![plain_run("a"), plain_run("b")]);
    let mut state = WindowAxState::new();

    // Frame 1: two runs.
    state.ax_dirty_set_mut().insert(editor);
    let content = two.clone();
    let _ = publish_ax_incremental_with_lookup_and_text(
        &mut state,
        |id: WidgetId| (id == editor).then(|| editor_node("ab")),
        |_: WidgetId| Vec::<WidgetId>::new(),
        |_: WidgetId| None,
        |_: WidgetId| AxRelations::default(),
        move |id: WidgetId| (id == editor).then(|| content.clone()),
        |_: WidgetId| None::<AxItemCollection>,
        1.0,
        Some(editor),
    );
    assert!(state.ax_text_run_nodes().contains_key(&editor));
    assert_eq!(state.ax_text_run_owner().len(), 2);

    // Frame 2: the widget STILL publishes (lookup Some) but text_of → None.
    state.ax_dirty_set_mut().insert(editor);
    let update = publish_ax_incremental_with_lookup_and_text(
        &mut state,
        |id: WidgetId| (id == editor).then(|| editor_node("ab")),
        |_: WidgetId| Vec::<WidgetId>::new(),
        |_: WidgetId| None,
        |_: WidgetId| AxRelations::default(),
        |_: WidgetId| None, // no text this frame
        |_: WidgetId| None::<AxItemCollection>,
        1.0,
        Some(editor),
    );

    assert!(
        !state.ax_text_run_nodes().contains_key(&editor),
        "stale run ids are shed when text flips to None"
    );
    assert!(state.ax_text_run_owner().is_empty(), "owner edges shed too");
    // The editor node is still emitted (it publishes), now with no TextRun kids.
    assert!(
        update.nodes.iter().any(|(id, _)| *id == node_id(editor)),
        "the editor node is still published"
    );
    assert_eq!(text_runs(&update).len(), 0, "no TextRun children remain");
}

// ── #05 re-emit surviving parent when a resident child stops publishing ──────

#[test]
fn child_that_stops_publishing_forces_reemission_of_its_surviving_parent() {
    let parent = wid(40);
    let child = wid(41);

    // Frame 1: parent + child both publish; parent lists child as its AX child.
    // This stamps ax_parent_of[child] = parent.
    let mut state = WindowAxState::new();
    state.ax_dirty_set_mut().insert(parent);
    state.ax_dirty_set_mut().insert(child);
    let _ = publish_ax_incremental_with_lookup_and_text(
        &mut state,
        |id: WidgetId| {
            if id == parent {
                Some(AccessibilityNode::new(AxRole::Generic).with_name(Some("group".into())))
            } else if id == child {
                Some(AccessibilityNode::new(AxRole::Button).with_name(Some("ok".into())))
            } else {
                None
            }
        },
        // AX-publishing children of parent (frame 1: child publishes).
        move |id: WidgetId| {
            if id == parent {
                vec![child]
            } else {
                Vec::new()
            }
        },
        |_: WidgetId| None,
        |_: WidgetId| AxRelations::default(),
        |_: WidgetId| None,
        |_: WidgetId| None::<AxItemCollection>,
        1.0,
        None,
    );
    assert_eq!(
        state.ax_parent_of().get(&child),
        Some(&parent),
        "frame 1 stamps the child→parent reverse edge"
    );
    assert!(state.ax_published_nodes().contains_key(&child));

    // Frame 2: ONLY the child is dirty, and it has STOPPED publishing
    // (accessibility() → None). The parent is NOT dirty. The publisher must
    // re-emit the parent with its now-filtered (empty) children list — the only
    // removal signal for the ghost child.
    state.ax_dirty_set_mut().insert(child);
    let update = publish_ax_incremental_with_lookup_and_text(
        &mut state,
        |id: WidgetId| {
            // parent still publishes; child does NOT.
            (id == parent)
                .then(|| AccessibilityNode::new(AxRole::Generic).with_name(Some("group".into())))
        },
        // child no longer publishes ⇒ parent's AX children filter to empty.
        |_: WidgetId| Vec::<WidgetId>::new(),
        |_: WidgetId| None,
        |_: WidgetId| AxRelations::default(),
        |_: WidgetId| None,
        |_: WidgetId| None::<AxItemCollection>,
        1.0,
        None,
    );

    // The surviving parent is RE-EMITTED (it was not in the dirty set — the #05
    // arm re-published it), and its children list is now empty (child removed).
    let (_, parent_node) = update
        .nodes
        .iter()
        .find(|(id, _)| *id == node_id(parent))
        .expect("the surviving parent is re-emitted as the child-removal signal");
    assert!(
        parent_node.children().is_empty(),
        "re-emitted parent no longer lists the now-unpublishing child"
    );
    // The child itself is NOT emitted (it returned None) and its reverse edge is
    // dropped so it cannot dangle.
    assert!(
        !update.nodes.iter().any(|(id, _)| *id == node_id(child)),
        "the unpublishing child emits no node"
    );
    assert!(
        !state.ax_parent_of().contains_key(&child),
        "the child's stale reverse edge is dropped"
    );
    assert!(
        !state.ax_published_nodes().contains_key(&child),
        "the child is evicted from ax_published_nodes"
    );
}

// ── debug_warn_unnamed_interactive (debug-only audit hook) ───────────────────

#[test]
fn unnamed_interactive_control_publishes_without_panicking_in_default_warn_mode() {
    // The #[cfg(debug_assertions)] audit hook warns (does not panic, absent
    // OPENAPP_A11Y_STRICT) on an interactive control with no accessible name.
    // Drive it: a nameless Button must still publish its node.
    let button = wid(50);
    let mut state = WindowAxState::new();
    state.ax_dirty_set_mut().insert(button);
    let update = publish_ax_incremental_with_lookup_and_text(
        &mut state,
        |id: WidgetId| {
            (id == button).then(|| {
                AccessibilityNode::new(AxRole::Button)
                    // unnamed interactive ⇒ exercises the audit hook
                    .with_value(None)
            })
        },
        |_: WidgetId| Vec::<WidgetId>::new(),
        |_: WidgetId| None,
        |_: WidgetId| AxRelations::default(),
        |_: WidgetId| None,
        |_: WidgetId| None::<AxItemCollection>,
        1.0,
        None,
    );
    assert!(
        update.nodes.iter().any(|(id, _)| *id == node_id(button)),
        "the unnamed interactive node still publishes (warn, not drop)"
    );
}

#[test]
fn removed_child_and_dirty_parent_emit_one_complete_parent_in_either_order() {
    for child_first in [true, false] {
        let mut state = WindowAxState::new();
        state.ax_dirty_set_mut().extend([wid(70), wid(71)]);
        // Assign roles from this set's actual order; exercise both branches
        // deterministically without depending on HashSet's randomized seed.
        let order: Vec<_> = state.ax_dirty_set().iter().copied().collect();
        let (removed, parent) = if child_first {
            (order[0], order[1])
        } else {
            (order[1], order[0])
        };
        let survivor = wid(72);
        // The previous consumer tree contains all three real nodes. This frame
        // removes one child while its parent independently needs publication.
        for id in [parent, removed, survivor] {
            state.ax_published_nodes_mut().insert(id, node_id(id));
        }
        state.ax_parent_of_mut().insert(removed, parent);
        state.ax_parent_of_mut().insert(survivor, parent);
        let bounds = accesskit::Rect {
            x0: 10.0,
            y0: 20.0,
            x1: 90.0,
            y1: 50.0,
        };
        let update = publish_ax_incremental_with_lookup_and_text(
            &mut state,
            |id| (id == parent).then(|| editor_node("retained text")),
            |id| {
                if id == parent {
                    vec![survivor]
                } else {
                    Vec::new()
                }
            },
            |id| (id == parent).then_some(bounds),
            |id| {
                if id == parent {
                    AxRelations::default().with_labelled_by(survivor)
                } else {
                    AxRelations::default()
                }
            },
            |id| (id == parent).then(|| AxTextContent::new(vec![plain_run("retained text")])),
            |_| None::<AxItemCollection>,
            1.0,
            None,
        );
        let parents: Vec<_> = update
            .nodes
            .iter()
            .filter(|(id, _)| *id == node_id(parent))
            .collect();
        assert_eq!(
            parents.len(),
            1,
            "child_first={child_first}: duplicate parent on wire"
        );
        let parent_node = &parents[0].1;
        assert_eq!(parent_node.bounds(), Some(bounds));
        assert_eq!(parent_node.labelled_by(), &[node_id(survivor)]);
        assert_eq!(
            parent_node.children().len(),
            2,
            "real survivor and synthetic text remain"
        );
        assert!(parent_node.children().contains(&node_id(survivor)));
        let runs = text_runs(&update);
        assert_eq!(
            runs.len(),
            1,
            "normal parent publication must retain text payload"
        );
        assert_eq!(runs[0].value(), Some("retained text"));
        let mut wire_ids = std::collections::HashSet::new();
        let mut wire_children = std::collections::HashSet::new();
        for (id, node) in &update.nodes {
            assert!(wire_ids.insert(*id), "duplicate emitted node {id:?}");
            for child in node.children() {
                assert!(
                    wire_children.insert(*child),
                    "duplicate child edge {child:?}"
                );
            }
        }
        assert_eq!(
            state.ax_published_nodes().get(&survivor),
            Some(&node_id(survivor))
        );
        assert_eq!(state.ax_parent_of().get(&survivor), Some(&parent));
        assert!(!state.ax_published_nodes().contains_key(&removed));
        assert!(!state.ax_parent_of().contains_key(&removed));
        assert!(state.ax_dirty_set().is_empty());
    }
}
