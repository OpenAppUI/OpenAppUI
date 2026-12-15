//! **container-item-nodes (a11y-airtight) — synthetic per-item collection nodes
//! against a REAL `accesskit_consumer::Tree`.**
//!
//! The outbound half of `Widget::accessibility_items`: a collection widget
//! (list / table / tree / virtual list) publishes ONE container node plus its
//! MATERIALIZED (visible) rows as synthetic child nodes keyed on a STABLE
//! per-item identity (NOT the window index — the toast lesson). This drives the
//! REAL publish engine (`build_full_ax_tree_with_lookup_and_text` +
//! `publish_ax_incremental_with_lookup_and_text`, both sharing one
//! `WindowAxState` item allocator, exactly as `Runtime::publish_full_ax_tree` /
//! `Runtime::publish_ax` do) and applies every update through the shared
//! consumer-apply harness — the same `accesskit_consumer::Tree` the macOS
//! `SubclassingAdapter` drives for VoiceOver. It asserts through the consumer's
//! OWN node resolution (`child_ids_of` / `position_in_set_of` / `size_of_set_of`
//! / `has_node`), never the raw update and never a source string.
//!
//! What it pins (the AP#18 load-bearing behaviours of `attach_items` +
//! `shed_widget_items`):
//!
//! * **Parenting.** Each materialized item node is a CHILD of the container node
//!   in the consumer tree (an orphan would panic `Tree::update`, tree.rs:307 —
//!   the P0 overlay crash class generalized to items).
//! * **Set-membership stamps.** Each item carries raw AccessKit
//!   `position_in_set = absolute model index` and `size_of_set = total`; the
//!   CONTAINER carries `size_of_set = total`. Native adapters convert the
//!   zero-based position to an ordinal; this test does not verify speech.
//! * **Stable identity across scroll.** An item whose STABLE key survives a
//!   window shift keeps its exact NodeId (a positional `base + i` scheme would
//!   re-key every survivor and reset the AT's cursor).
//! * **Clean eviction — no ghost across scroll-out (the prove_05 ghost class).**
//!   An item whose key vanishes from the materialized window is GONE from the
//!   consumer tree (its id evicted, the container re-listed without it) — never
//!   a lingering ghost child.
//! * **`Some → None` sheds all.** A collection whose `accessibility_items`
//!   flips to `None` sheds every item id (container goes childless), mirroring
//!   the text-run stale-drop.
//! * **GEOMETRY — every item carries its own frame (item-geometry, NS-tier).**
//!   `AxItem::rect` is a WIDGET-LOCAL logical rect the publish engine composes
//!   with the container's window-mapped, scaled box; the consumer must resolve a
//!   per-item `bounding_box` equal to that composition (and a scrolled window's
//!   items must report their MOVED frames). A frameless item node reports
//!   `NSRect::ZERO` on macOS, and a zero-frame element is skipped by the
//!   accessibility cursor, unclickable by Voice Control and untrackable by the
//!   magnifier — the live-VoiceOver finding this closes.
//!
//! AP#18 reverts that re-RED this file: deleting `attach_items`' geometry leg
//! (the `compose_local_rect` → `set_bounds` call) drops every item node back to
//! frameless → the bounds assertions fail; deleting `attach_items`' child-push
//! severs parenting (orphan → consumer panic on apply); deleting its
//! `position_in_set`/`size_of_set` stamps drops the "N of M" assertions to
//! `None`; keying item ids on the window index instead of `item.key` re-keys
//! the survivor (stable-id assertion fails); deleting `shed_widget_items` /
//! the eviction `retain` leaves ghost item ids resident (the eviction + None
//! assertions fail).
#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::consumer_apply::ConsumerHarness;
use common::on_main;

use std::num::NonZeroU64;

use openapp_geo::WidgetId;
use openapp_widget::{
    build_full_ax_tree_with_lookup_and_text, publish_ax_incremental_with_lookup_and_text,
    AxRelations, WindowAxState,
};
use openapp_widget::{AccessibilityNode, AxItem, AxItemCollection, AxRole};

/// A NON-1.0 backing scale so the item-geometry composition proves the `×
/// scale` fold, not just the translate (the Wave-3 text-run lesson).
const SCALE: f64 = 2.0;

/// The container's committed box as the publishers' `bounds_of` hands it over:
/// ALREADY window-mapped and ALREADY scaled into physical px. Item rects are
/// WIDGET-LOCAL logical px composed against this.
const CONTAINER_BOUNDS: accesskit::Rect = accesskit::Rect {
    x0: 40.0,
    y0: 60.0,
    x1: 40.0 + 320.0,
    y1: 60.0 + 240.0,
};

/// Widget-local logical row band for window slot `slot` (rows are 20 logical px
/// tall, full 160-logical-px width) — the shape a flat collection publishes
/// from its row-rect SSOT.
fn row_rect(slot: usize) -> [f32; 4] {
    [0.0, slot as f32 * 20.0, 160.0, 20.0]
}

/// The physical-px frame `row_rect(slot)` MUST compose to under
/// [`CONTAINER_BOUNDS`] + [`SCALE`] — computed here from the SAME inputs the
/// engine receives, so this is the composition contract, not a transcription of
/// the engine's output.
fn expected_frame(slot: usize) -> accesskit::Rect {
    let [x, y, w, h] = row_rect(slot);
    accesskit::Rect {
        x0: CONTAINER_BOUNDS.x0 + x as f64 * SCALE,
        y0: CONTAINER_BOUNDS.y0 + y as f64 * SCALE,
        x1: CONTAINER_BOUNDS.x0 + (x + w) as f64 * SCALE,
        y1: CONTAINER_BOUNDS.y0 + (y + h) as f64 * SCALE,
    }
}

/// The single collection widget under test (a `ListBox` container). Real
/// WidgetId so the publish walk treats it as an AX-publishing widget.
fn container() -> WidgetId {
    WidgetId::from_raw(NonZeroU64::new(1).unwrap())
}

/// The container's own node (role `ListBox` — a container role, so the items,
/// not the container, are the operable/focusable surface).
fn container_node() -> AccessibilityNode {
    AccessibilityNode::new(AxRole::ListBox).with_name(Some("Notes".into()))
}

/// Build a materialized-window `AxItemCollection`: `total` full items, of which
/// `window` (each `(key, absolute_position, name)`) are visible. Item role is
/// `ListItem` (activatable ⇒ `Action::Click` declared on each).
fn collection(total: usize, window: &[(u64, usize, &str)]) -> AxItemCollection {
    collection_with(total, window, |slot| Some(row_rect(slot)))
}

/// [`collection`] with an explicit per-slot rect policy, so a suite can drive
/// BOTH the framed (every real collection) and the frameless (`rect: None`
/// degradation) arms through the same publish path.
fn collection_with(
    total: usize,
    window: &[(u64, usize, &str)],
    rect_of: impl Fn(usize) -> Option<[f32; 4]>,
) -> AxItemCollection {
    AxItemCollection::new(
        total,
        window
            .iter()
            .enumerate()
            .map(|(slot, &(key, position, name))| {
                AxItem::new(
                    key,
                    position,
                    AccessibilityNode::new(AxRole::ListItem).with_name(Some(name.into())),
                )
                .with_rect(rect_of(slot))
            })
            .collect(),
    )
}

/// The activation full-tree snapshot: the container widget at the root,
/// publishing `collection` as its synthetic items (item ids minted into
/// `state`'s shared allocator so the incremental publisher reuses them).
fn full_snapshot(
    state: &mut WindowAxState,
    collection: Option<AxItemCollection>,
) -> accesskit::TreeUpdate {
    let roots = [container()];
    let (__ax_runs, __ax_items, _) = state.allocators_for_test();
    build_full_ax_tree_with_lookup_and_text(
        &roots,
        |id: WidgetId| (id == container()).then(container_node),
        |_id: WidgetId| -> Vec<WidgetId> { Vec::new() },
        |id: WidgetId| -> Option<accesskit::Rect> {
            (id == container()).then_some(CONTAINER_BOUNDS)
        },
        |_id: WidgetId| AxRelations::default(),
        |_id: WidgetId| None,
        Some(__ax_runs),
        {
            let c = collection.clone();
            move |id: WidgetId| (id == container()).then(|| c.clone()).flatten()
        },
        Some(__ax_items),
        SCALE,
        None,
    )
    .into_accesskit()
}

/// One incremental publish frame reflecting `collection` (the container is
/// always marked dirty via the `bounds`-less republish path — a collection
/// whose window scrolled republishes its parent + item children).
fn incremental(
    state: &mut WindowAxState,
    collection: Option<AxItemCollection>,
) -> accesskit::TreeUpdate {
    state.ax_dirty_set_mut().insert(container());
    publish_ax_incremental_with_lookup_and_text(
        state,
        |id: WidgetId| (id == container()).then(container_node),
        |_id: WidgetId| -> Vec<WidgetId> { Vec::new() },
        |id: WidgetId| -> Option<accesskit::Rect> {
            (id == container()).then_some(CONTAINER_BOUNDS)
        },
        |_id: WidgetId| AxRelations::default(),
        |_id: WidgetId| None,
        move |id: WidgetId| (id == container()).then(|| collection.clone()).flatten(),
        SCALE,
        None,
    )
    .into_accesskit()
}

/// The minted NodeId for `(container, key)` after a publish (the production
/// reverse-identity map — reading it is band-aid-immune: it is the same id the
/// engine emitted + the inbound owner map keys on).
fn item_id(state: &WindowAxState, key: u64) -> Option<accesskit::NodeId> {
    state.ax_item_nodes().get(&(container(), key)).copied()
}

/// The container's NodeId in an update (the sole `ListBox`).
fn container_id(update: &accesskit::TreeUpdate) -> accesskit::NodeId {
    update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == accesskit::Role::ListBox)
        .map(|(id, _)| *id)
        .expect("container ListBox node present")
}

// ════════════════════════════════════════════════════════════════════════
// Parenting + "N of M" stamps, resolved THROUGH the live consumer.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn materialized_items_are_parented_with_position_and_size_through_consumer() {
    on_main(|| {
        let mut state = WindowAxState::new();
        // A virtualized window: 3 rows out of 30, at absolute model indices
        // 3,4,5 (NOT anchored at 0 — exercises the honest ordinal).
        let col = collection(30, &[(10, 3, "row-d"), (11, 4, "row-e"), (12, 5, "row-f")]);
        let mut harness = ConsumerHarness::seed(full_snapshot(&mut state, Some(col)));

        let id_d = item_id(&state, 10).expect("row-d minted");
        let id_e = item_id(&state, 11).expect("row-e minted");
        let id_f = item_id(&state, 12).expect("row-f minted");

        // All three items are resident in the consumer tree.
        assert!(harness.has_node(id_d), "row-d resident");
        assert!(harness.has_node(id_e), "row-e resident");
        assert!(harness.has_node(id_f), "row-f resident");

        // Raw AccessKit position: absolute model index, container-wide size.
        assert_eq!(
            harness.position_in_set_of(id_d),
            Some(3),
            "row-d at model index 3 carries raw AccessKit position 3"
        );
        assert_eq!(
            harness.position_in_set_of(id_e),
            Some(4),
            "row-e raw AccessKit position 4"
        );
        assert_eq!(
            harness.position_in_set_of(id_f),
            Some(5),
            "row-f raw AccessKit position 5"
        );
        assert_eq!(
            harness.size_of_set_of(id_d),
            Some(30),
            "each item carries the honest full size 30 (virtualized window)"
        );

        // Re-publish once incrementally to obtain the container id in an update
        // shape, then assert the container's consumer-resolved children are
        // exactly the three item ids in window order (parenting through the
        // live consumer).
        let col2 = collection(30, &[(10, 3, "row-d"), (11, 4, "row-e"), (12, 5, "row-f")]);
        let u = incremental(&mut state, Some(col2));
        let cid = container_id(&u);
        harness.apply(u).expect("steady republish must not crash");

        assert_eq!(
            harness.child_ids_of(cid),
            vec![id_d, id_e, id_f],
            "the container's consumer-resolved children are exactly the three \
             materialized item nodes, in window order (parenting proven through \
             the live consumer)"
        );
        assert_eq!(
            harness.size_of_set_of(cid),
            Some(30),
            "the CONTAINER node also advertises the honest full size 30"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
// Scroll: survivor keeps its NodeId; scrolled-out items are evicted clean —
// no ghost child (the prove_05 ghost class), no consumer panic.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn scroll_out_evicts_items_clean_and_keeps_survivor_id_stable() {
    on_main(|| {
        let mut state = WindowAxState::new();
        // Frame 0 window: keys 10,11,12 at positions 3,4,5.
        let col0 = collection(30, &[(10, 3, "row-d"), (11, 4, "row-e"), (12, 5, "row-f")]);
        let mut harness = ConsumerHarness::seed(full_snapshot(&mut state, Some(col0)));
        let id12_before = item_id(&state, 12).expect("row-f minted at seed");

        // Frame 1: scroll down one row — window becomes keys 11,12,13 at
        // positions 4,5,6. Key 10 scrolls OUT; key 13 is NEW; keys 11,12
        // survive (must keep their ids).
        let id10_before = item_id(&state, 10).expect("row-d minted at seed");
        let col1 = collection(30, &[(11, 4, "row-e"), (12, 5, "row-f"), (13, 6, "row-g")]);
        let u = incremental(&mut state, Some(col1));
        let cid = container_id(&u);
        harness
            .apply(u)
            .expect("scroll frame must not crash the consumer (no orphan/ghost)");

        // Survivor stability: key 12 kept its exact NodeId across the scroll.
        let id12_after = item_id(&state, 12).expect("row-f still materialized");
        assert_eq!(
            id12_before, id12_after,
            "a surviving item MUST keep its NodeId across a window shift (stable \
             per-key identity — a positional scheme would re-key it)"
        );

        // Scrolled-out key 10 is EVICTED from the consumer — no ghost child.
        assert!(
            !harness.has_node(id10_before),
            "the scrolled-out item (key 10) must be GONE from the consumer tree \
             (evicted, container re-listed without it) — not a lingering ghost"
        );
        // …and evicted from the publisher's own allocator + reverse-owner maps
        // (the `retain` drop + `owner.remove`): the map must not grow unbounded
        // across scrolls, and a stale inbound action on the scrolled-out id has
        // no reverse edge left to mis-route through.
        assert!(
            !state.ax_item_nodes().contains_key(&(container(), 10)),
            "the scrolled-out key 10 must be dropped from the item allocator map \
             (no unbounded growth across scrolls)"
        );
        assert!(
            !state.ax_item_owner().contains_key(&id10_before),
            "the scrolled-out item's reverse owner edge must be removed (a stale \
             inbound action on it cannot mis-route)"
        );

        // The container's consumer children are exactly the new window, in
        // order — the ghost id10 is absent.
        let id11 = item_id(&state, 11).unwrap();
        let id12 = item_id(&state, 12).unwrap();
        let id13 = item_id(&state, 13).unwrap();
        assert_eq!(
            harness.child_ids_of(cid),
            vec![id11, id12, id13],
            "the container lists exactly the scrolled window (keys 11,12,13) — \
             no ghost of the scrolled-out key 10, and the new key 13 is present"
        );
        // The new item's raw AccessKit position reflects its absolute model index.
        assert_eq!(
            harness.position_in_set_of(id13),
            Some(6),
            "the newly-materialized key 13 at model index 6 carries raw position 6"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
// accessibility_items flips to None ⇒ every item id shed, container childless.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn items_flip_to_none_sheds_all_item_nodes() {
    on_main(|| {
        let mut state = WindowAxState::new();
        let col = collection(3, &[(10, 0, "a"), (11, 1, "b"), (12, 2, "c")]);
        let mut harness = ConsumerHarness::seed(full_snapshot(&mut state, Some(col)));
        let id10 = item_id(&state, 10).unwrap();
        let id11 = item_id(&state, 11).unwrap();
        let id12 = item_id(&state, 12).unwrap();
        assert!(harness.has_node(id10) && harness.has_node(id11) && harness.has_node(id12));

        // The collection stops publishing items (still a live container widget).
        let u = incremental(&mut state, None);
        let cid = container_id(&u);
        harness
            .apply(u)
            .expect("shedding all items must not crash the consumer");

        assert!(
            state.ax_item_nodes().is_empty(),
            "flipping accessibility_items to None must shed every minted item id \
             from the allocator map"
        );
        assert!(
            state.ax_item_owner().is_empty(),
            "…and the inbound owner map (no dangling reverse edges)"
        );
        assert!(
            !harness.has_node(id10) && !harness.has_node(id11) && !harness.has_node(id12),
            "no item node survives in the consumer tree after the flip to None"
        );
        assert!(
            harness.child_ids_of(cid).is_empty(),
            "the container is childless after shedding its items"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
// GEOMETRY (item-geometry, NS-tier) — every materialized item resolves a
// per-item bounding box through the consumer, composed from the container's
// window box + the item's WIDGET-LOCAL rect × scale.
//
// This is the frameless-node defect the live-VoiceOver session found: every
// synthetic item published `bounds = None`, so macOS reported NSRect::ZERO and
// the accessibility cursor could not reach a single row / radio option.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn materialized_items_carry_composed_bounds_through_consumer() {
    on_main(|| {
        let mut state = WindowAxState::new();
        let col = collection(30, &[(10, 3, "row-d"), (11, 4, "row-e"), (12, 5, "row-f")]);
        let mut harness = ConsumerHarness::seed(full_snapshot(&mut state, Some(col)));

        for (slot, key) in [(0usize, 10u64), (1, 11), (2, 12)] {
            let id = item_id(&state, key).expect("item minted");
            let got = harness.bounding_box_of(id).unwrap_or_else(|| {
                panic!(
                    "item key {key} (window slot {slot}) must carry a bounding box — a \
                     frameless item node reports NSRect::ZERO on macOS and is skipped by \
                     the accessibility cursor / Voice Control / the magnifier"
                )
            });
            assert_eq!(
                got,
                expected_frame(slot),
                "item key {key} (slot {slot}) must report the container box + its \
                 widget-local rect x scale ({SCALE})"
            );
        }

        // The SECOND builder must compose identically — an incremental
        // republish of the same window re-emits the same frames (a one-sided
        // geometry graft would diverge here, exactly as the full-vs-incremental
        // equivalence proptest asserts over arbitrary forests).
        let col2 = collection(30, &[(10, 3, "row-d"), (11, 4, "row-e"), (12, 5, "row-f")]);
        let u = incremental(&mut state, Some(col2));
        harness.apply(u).expect("steady republish must not crash");
        let id_e = item_id(&state, 11).unwrap();
        assert_eq!(
            harness.bounding_box_of(id_e),
            Some(expected_frame(1)),
            "the INCREMENTAL publisher must compose the identical item frame the \
             activation snapshot did"
        );
    });
}

/// A scroll re-publishes the visible window; a SURVIVING item that moved up a
/// slot must report its NEW frame (the AT's cursor box follows the row), and
/// the container-relative convention is what makes that true: a self-
/// translating virtualizer shifts its rows' local `y` by `−scroll`.
#[test]
fn scrolled_items_report_their_moved_frames() {
    on_main(|| {
        let mut state = WindowAxState::new();
        let col0 = collection(30, &[(10, 3, "row-d"), (11, 4, "row-e"), (12, 5, "row-f")]);
        let mut harness = ConsumerHarness::seed(full_snapshot(&mut state, Some(col0)));
        let id11 = item_id(&state, 11).expect("row-e minted");
        assert_eq!(
            harness.bounding_box_of(id11),
            Some(expected_frame(1)),
            "precondition: key 11 starts in window slot 1"
        );

        // Scroll one row: keys 11,12,13 now occupy slots 0,1,2.
        let col1 = collection(30, &[(11, 4, "row-e"), (12, 5, "row-f"), (13, 6, "row-g")]);
        harness
            .apply(incremental(&mut state, Some(col1)))
            .expect("scroll frame must not crash the consumer");

        assert_eq!(
            item_id(&state, 11),
            Some(id11),
            "precondition: the survivor kept its NodeId across the scroll"
        );
        assert_eq!(
            harness.bounding_box_of(id11),
            Some(expected_frame(0)),
            "the surviving item MOVED up one row band, so its published frame must \
             move with it (a stale frame would strand VoiceOver's cursor box / the \
             magnifier one row below the row it is reading)"
        );
    });
}

/// The documented degradation: `AxItem::rect == None` publishes a FRAMELESS
/// node. The accesskit contract permits it — the node stays resident, parented
/// and enumerable, and nothing panics — but it is exactly the state the live
/// session found, so it is pinned as an explicit opt-in, never as the default a
/// real collection falls into.
#[test]
fn item_without_a_rect_publishes_frameless_but_stays_enumerable() {
    on_main(|| {
        let mut state = WindowAxState::new();
        let col = collection_with(3, &[(10, 0, "a"), (11, 1, "b")], |slot| {
            (slot == 0).then(|| row_rect(slot))
        });
        let harness = ConsumerHarness::seed(full_snapshot(&mut state, Some(col)));
        let framed = item_id(&state, 10).unwrap();
        let frameless = item_id(&state, 11).unwrap();

        assert_eq!(
            harness.bounding_box_of(framed),
            Some(expected_frame(0)),
            "the item WITH a rect is framed"
        );
        assert_eq!(
            harness.bounding_box_of(frameless),
            None,
            "an item with `rect: None` degrades to a frameless node (accesskit \
             permits it; macOS then reports NSRect::ZERO)"
        );
        // …and it is still a resident, parented, ordinal-stamped child.
        assert!(harness.has_node(frameless), "frameless != absent");
        assert_eq!(harness.position_in_set_of(frameless), Some(1));

        // A boundless CONTAINER cannot anchor a child: with no parent box the
        // composition yields `None` for every item, framed or not.
        let mut bare = WindowAxState::new();
        let bare_col = collection(3, &[(10, 0, "a")]);
        bare.ax_dirty_set_mut().insert(container());
        let u = publish_ax_incremental_with_lookup_and_text(
            &mut bare,
            |id: WidgetId| (id == container()).then(container_node),
            |_id: WidgetId| -> Vec<WidgetId> { Vec::new() },
            |_id: WidgetId| -> Option<accesskit::Rect> { None },
            |_id: WidgetId| AxRelations::default(),
            |_id: WidgetId| None,
            move |id: WidgetId| (id == container()).then(|| bare_col.clone()),
            SCALE,
            None,
        )
        .into_accesskit();
        let item_node = u
            .nodes
            .iter()
            .find(|(_, n)| n.role() == accesskit::Role::ListItem)
            .map(|(_, n)| n)
            .expect("the item node was emitted");
        assert_eq!(
            item_node.bounds(),
            None,
            "a container with no committed bounds cannot anchor its items — the \
             composition yields None rather than a rect anchored at the origin"
        );
    });
}
