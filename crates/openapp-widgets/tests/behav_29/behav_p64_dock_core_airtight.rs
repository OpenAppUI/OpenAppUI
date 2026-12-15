//! Phase 6.4 AIRTIGHT (DOCK-CORE) — RUNTIME-DRIVEN behavioral hardening
//! witnesses for the `DockArea` dock cluster. These mount a REAL `Runtime` and
//! read COMMITTED `WidgetBounds` / drive the production drag lifecycle / read
//! `Signal::peek` — band-aid-immune observables, never source strings.
//!
//! Covered bugs (the interrelated dock cluster — see INDEX card DOCK-CORE):
//!
//!   * #10 (P1) committed-rect arm — a `DockArea` whose tree carries `+Inf`/`1e38`
//!         split weights + a `Float` with a non-finite/negative rect lays out
//!         through the connected solve; EVERY committed rect component must be
//!         finite and the sizes non-negative (a NaN/Inf rect corrupts hit-test /
//!         damage / paint).
//!   * #13 (P1) `move_panel` onto a TAB-GROUPED target must graft the payload
//!         ADJACENT to the target's region (inside the tab group's owning slot),
//!         NOT beside the WHOLE tree (the right-half graft) — and likewise for a
//!         FLOAT's floated panel id.
//!   * #12 (P1) a `Float` panel registered BEFORE a surviving docked panel must
//!         still WIN occlusion (paint + hit-test) — the float is z-promoted, not
//!         occluded by a later-registered docked sibling.
//!   * #29 (P3) removing a tab BEFORE the active index must DECREMENT active so
//!         the SAME visible tab stays visible (not a silent switch to its
//!         neighbor).
//!
//! Plus the named proptests:
//!   * Tabbed active-clamp totality (any panels len>=1, any active incl
//!     usize::MAX → exactly one slot-filling rect at min(active,len-1), no panic).
//!   * LayoutSnapshot resolved-geometry round-trip identity over finite trees.
//!
//! AP#18: revert the carve clamps → #10 re-non-finites; revert the Tabbed/Float
//! match in `try_split_target_with` → #13 re-grafts whole-tree; revert
//! `children()` order → #12 float re-occluded; revert the active decrement →
//! #29 re-shows the neighbor.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::drag::DragEvent;
use openapp_widget::Runtime;
use openapp_widgets::{
    dock_area, dock_panel, DockArea, DockAxis, DockLayout, DockNode, LayoutSnapshot,
};
use proptest::prelude::*;

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box};

const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};

/// Read a `DockPanel`'s resolved arena rect via the p64-03 __test-support accessor.
fn panel_rect(runtime: &Runtime, dock_id: WidgetId, panel: openapp_widgets::DockPanelId) -> Rect {
    let node = DockArea::panel_node_id_for_test_support(runtime, dock_id, panel)
        .expect("DockArea must record a WidgetId for each placed DockPanel");
    runtime
        .bounds_for_test_support()
        .get(node)
        .expect("placed DockPanel must have a resolved arena rect")
}

/// Every component of `r` is finite and the size is non-negative.
fn finite_nonneg<S>(r: openapp_geo::space::Rect<S>) -> bool {
    r.origin.x.is_finite()
        && r.origin.y.is_finite()
        && r.size.width.is_finite()
        && r.size.height.is_finite()
        && r.size.width >= 0.0
        && r.size.height >= 0.0
}

// ── #10 (P1) — committed rects are finite/non-negative under pathological tree ─

/// HEADLINE #10 — a `DockArea` whose live tree carries `+Inf` + `1e38`
/// (overflow-to-Inf) split weights AND a `Float` with a non-finite / negative
/// rect must commit ONLY finite, non-negative per-panel rects through the
/// connected solve. A non-finite committed rect (the pre-fix carve) corrupts
/// hit-test / damage / paint.
#[test]
fn pathological_tree_commits_only_finite_rects() {
    const P_A: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("1");
    const P_B: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("2");
    const P_C: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("3");
    const P_FLOAT: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("4");
    const P_BASE: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("5");

    let rects = on_main(|| {
        // A horizontal split of three 1e38 weights (sum overflows to +Inf) with
        // an explicit +Inf in the mix, AND a Float whose recorded rect is
        // (NaN, -50, -10, +Inf) — every #10 hazard at once.
        let inner_split = DockLayout::Split {
            axis: DockAxis::Horizontal,
            children: vec![
                DockNode::new(DockLayout::leaf(P_A), 1e38),
                DockNode::new(DockLayout::leaf(P_B), 1e38),
                DockNode::new(DockLayout::leaf(P_C), f32::INFINITY),
            ],
        };
        let tree = DockLayout::Float {
            panel: P_FLOAT,
            rect: openapp_geo::space::Rect::new(f32::NAN, -50.0, -10.0, f32::INFINITY),
            base: Box::new(DockLayout::Split {
                axis: DockAxis::Vertical,
                children: vec![
                    DockNode::new(inner_split, 1e38),
                    DockNode::new(DockLayout::leaf(P_BASE), f32::INFINITY),
                ],
            }),
        };

        // V2-AUDIT: DockLayout carries Signal divider handles (!Send) — mirrors production DockArea::new.
        let sig = Signal::new_shared_payload(tree.clone());
        let window = WindowId::from_raw(NonZeroU64::new(0x6410_F1E5).unwrap());
        let mut runtime = Runtime::new(window);
        let dock = runtime.scope_run(|| {
            dock_area(tree)
                .layout(sig)
                .panel(dock_panel(P_A, test_box(50.0, 50.0)))
                .panel(dock_panel(P_B, test_box(50.0, 50.0)))
                .panel(dock_panel(P_C, test_box(50.0, 50.0)))
                .panel(dock_panel(P_FLOAT, test_box(50.0, 50.0)))
                .panel(dock_panel(P_BASE, test_box(50.0, 50.0)))
        });

        let (dock_id, _h) = runtime.insert_dyn_scoped(Box::new(dock));
        runtime.set_root(dock_id);
        runtime.layout(VIEWPORT);

        [P_A, P_B, P_C, P_FLOAT, P_BASE]
            .iter()
            .map(|&p| (p, panel_rect(&runtime, dock_id, p)))
            .collect::<Vec<_>>()
    });

    for (panel, r) in &rects {
        assert!(
            finite_nonneg(*r),
            "DOCK-CORE #10: panel {panel}'s committed rect must be finite + \
             non-negative through the connected solve, got {r:?}. A +Inf weight \
             / 1e38 overflow / non-finite Float rect must be clamped in \
             carve_regions."
        );
    }
}

// ── #13 (P1) — drag onto a TAB-GROUPED target grafts ADJACENT, not whole-tree ──

/// HEADLINE #13 — dropping a docked panel onto a TAB-GROUPED target must place
/// the payload BESIDE the TAB GROUP'S slot, NOT beside the WHOLE tree (the old
/// `try_split_target_with` Tabbed-arm returns-false → whole-tree right-half
/// graft).
///
/// Layout: horizontal [ DRAGGED(1) | KEEP(1) | Tabbed{T0,T1}(1) ] — THREE equal
/// slots (so removing DRAGGED does NOT collapse the tree to just the tab group).
/// Drop DRAGGED onto the Tabbed target (T0, the active tab filling the right
/// third). After the drop the tree is horizontal [ KEEP(1) | <graft>(1) ] (two
/// equal halves: KEEP at [0,400], the second slot at [400,800]).
///
///   * IN-SLOT graft (the fix): the second slot becomes Split[Tabbed, DRAGGED],
///     so DRAGGED lands in the RIGHT HALF of that slot → origin.x ≈ 600,
///     width ≈ 200.
///   * WHOLE-TREE graft (the bug): wraps the ENTIRE remaining tree, giving
///     DRAGGED a full HALF of the viewport → origin.x ≈ 400, width ≈ 400.
///
/// The two outcomes are cleanly separated on BOTH origin.x and width.
#[test]
fn drop_onto_tabbed_target_grafts_into_target_slot_not_whole_tree() {
    const DRAGGED: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("1");
    const KEEP: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("9");
    const T0: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("2");
    const T1: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("3");

    let (dragged_after, t0_region_origin_x) = on_main(|| {
        let active: Signal<usize> = Signal::new(0); // T0 is the visible tab
        let tree = DockLayout::horizontal(vec![
            DockNode::new(DockLayout::leaf(DRAGGED), 1.0),
            DockNode::new(DockLayout::leaf(KEEP), 1.0),
            DockNode::new(DockLayout::tabbed(vec![T0, T1], active), 1.0),
        ]);
        // V2-AUDIT: DockLayout carries Signal divider handles (!Send) — mirrors production DockArea::new.
        let sig = Signal::new_shared_payload(tree.clone());
        let window = WindowId::from_raw(NonZeroU64::new(0x6413_7AB0).unwrap());
        let mut runtime = Runtime::new(window);
        let dock = runtime.scope_run(|| {
            dock_area(tree)
                .layout(sig)
                .panel(dock_panel(DRAGGED, test_box(50.0, 50.0)))
                .panel(dock_panel(KEEP, test_box(50.0, 50.0)))
                .panel(dock_panel(T0, test_box(50.0, 50.0)))
                .panel(dock_panel(T1, test_box(50.0, 50.0)))
        });

        let (dock_id, _h) = runtime.insert_dyn_scoped(Box::new(dock));
        runtime.set_root(dock_id);
        runtime.layout(VIEWPORT);

        // The tabbed slot (T0 active) starts in the RIGHT third (origin.x ≈ 533).
        let t0_before = panel_rect(&runtime, dock_id, T0);

        // Drop DRAGGED onto the tabbed target's region (the right third). The
        // active tab T0 fills that slot, so T0's on_drop fires → move_panel(
        // DRAGGED, T0).
        let drop_cursor =
            openapp_geo::space::Point::new(VIEWPORT.width * 0.9, VIEWPORT.height * 0.5);
        let header = runtime
            .root()
            .expect("the mounted root is the live drag source");
        runtime.dispatch_drag_event::<openapp_widgets::DockPanelId>(DragEvent::Start {
            source_id: header,
            payload: DRAGGED,
            cursor: drop_cursor,
        });
        runtime.dispatch_drag_event::<openapp_widgets::DockPanelId>(DragEvent::Over {
            cursor: drop_cursor,
        });
        runtime.dispatch_drag_event::<openapp_widgets::DockPanelId>(DragEvent::Drop {
            cursor: drop_cursor,
        });
        let _ = runtime.flush_signals();
        runtime.layout(VIEWPORT);

        let dragged_after = panel_rect(&runtime, dock_id, DRAGGED);
        (dragged_after, t0_before.origin.x)
    });

    // Premise sanity — the tabbed slot was in the right third before the drop.
    assert!(
        t0_region_origin_x > VIEWPORT.width * 0.6,
        "premise: the tabbed slot starts in the right third (origin.x ≈ 533), \
         got {t0_region_origin_x}"
    );

    // THE WITNESS (band-aid-immune): DRAGGED lands in the RIGHT HALF of the tab
    // group's slot (origin.x ≈ 600), NOT in the right HALF of the whole viewport
    // (origin.x ≈ 400). The whole-tree graft (bug) gives origin.x ≈ 400.
    assert!(
        dragged_after.origin.x > VIEWPORT.width * 0.6,
        "DOCK-CORE #13: dropping DRAGGED onto the TAB-GROUPED target must graft \
         it ADJACENT to the tab group's slot (origin.x ≈ 600), NOT beside the \
         whole tree (origin.x ≈ 400 = the right half). Got origin.x={} — the \
         Tabbed arm of try_split_target_with returned false and the payload was \
         grafted onto the whole tree.",
        dragged_after.origin.x
    );
    // And it must NOT have ballooned to ~half the viewport: the in-slot graft
    // gives DRAGGED a quarter (≈200) while the whole-tree graft gives it a half
    // (≈400).
    assert!(
        dragged_after.size.width < VIEWPORT.width * 0.35,
        "DOCK-CORE #13: the in-slot graft keeps DRAGGED to the tab group's \
         half-slot (width ≈ 200), not the half-viewport (≈400) the whole-tree \
         graft would give it; got width={}",
        dragged_after.size.width
    );
}

// ── #12 (P1) — float registered FIRST still wins occlusion (hit-test) ─────────

/// HEADLINE #12 — a `Float` panel REGISTERED BEFORE a surviving docked panel
/// must still WIN the overlap hit-test. The bug: `DockArea::children()` yields
/// ids in REGISTRATION order, and hit-test gives the LATER-declared sibling
/// priority on overlap, so a float registered first is occluded by a
/// later-registered docked panel that shares the float's region.
///
/// Observable: hit-test a point inside BOTH the float rect and the docked
/// panel's region; the float's `WidgetId` must be the innermost hit (the float
/// is z-promoted). The pre-fix children() order makes the docked panel (declared
/// later) win → RED.
#[test]
fn float_registered_first_wins_overlap_hit_test() {
    const FLOATER: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("1"); // registered FIRST
    const DOCKED: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("2"); // registered SECOND, occupies the full box

    let (hit_is_floater, float_rect, docked_rect) = on_main(|| {
        // Float { panel=FLOATER, rect=overlay, base=Leaf(DOCKED) }.
        // FLOATER is declared/registered FIRST; DOCKED fills the whole box and is
        // registered SECOND. The default float rect (220,160,360,240) lands well
        // inside the docked full-box region — genuine overlap.
        let tree = DockLayout::Float {
            panel: FLOATER,
            rect: openapp_geo::space::Rect::new(220.0, 160.0, 360.0, 240.0),
            base: Box::new(DockLayout::leaf(DOCKED)),
        };
        // V2-AUDIT: DockLayout carries Signal divider handles (!Send) — mirrors production DockArea::new.
        let sig = Signal::new_shared_payload(tree.clone());
        // Register FLOATER first, DOCKED second (the bug's precondition).
        let window = WindowId::from_raw(NonZeroU64::new(0x6412_F10A).unwrap());
        let mut runtime = Runtime::new(window);
        let dock = runtime.scope_run(|| {
            dock_area(tree)
                .layout(sig)
                .panel(dock_panel(FLOATER, test_box(50.0, 50.0)))
                .panel(dock_panel(DOCKED, test_box(50.0, 50.0)))
        });

        let (dock_id, _h) = runtime.insert_dyn_scoped(Box::new(dock));
        runtime.set_root(dock_id);
        runtime.layout(VIEWPORT);

        let float_rect = panel_rect(&runtime, dock_id, FLOATER);
        let docked_rect = panel_rect(&runtime, dock_id, DOCKED);

        // A point inside BOTH the float overlay and the docked full-box region.
        let p = openapp_geo::space::Point::new(
            float_rect.origin.x + float_rect.size.width * 0.5,
            float_rect.origin.y + float_rect.size.height * 0.5,
        );
        let floater_node =
            DockArea::panel_node_id_for_test_support(&runtime, dock_id, FLOATER).unwrap();
        // Drive the REAL hit-test over the REAL committed bounds + children()
        // order (the production occlusion path). The path's LAST element is the
        // innermost hit; with the fix it is the FLOATER's content/panel, with the
        // bug it is the later-registered DOCKED panel.
        let path = openapp_widget::test_support::hit_test(
            &runtime.arena(),
            runtime.bounds_for_test_support(),
            dock_id,
            p,
        );
        // The float WINS iff the FLOATER's node appears in the hit path AND the
        // DOCKED node does NOT (occlusion: the float's subtree is what the point
        // resolves into, the docked sibling is not visited because the float won
        // the reverse-iteration sibling race).
        let docked_node =
            DockArea::panel_node_id_for_test_support(&runtime, dock_id, DOCKED).unwrap();
        let float_won = path.contains(&floater_node) && !path.contains(&docked_node);
        (float_won, float_rect, docked_rect)
    });

    // Premise: the float overlay genuinely overlaps the docked full-box region.
    assert!(
        docked_rect.contains(openapp_geo::space::Point::new(
            float_rect.origin.x + float_rect.size.width * 0.5,
            float_rect.origin.y + float_rect.size.height * 0.5,
        )),
        "premise: the float overlay must overlap the docked region \
         (float={float_rect:?}, docked={docked_rect:?})"
    );

    // THE WITNESS (band-aid-immune): the float (registered FIRST) WINS the
    // overlap hit-test — it is z-promoted, not occluded by the later-registered
    // docked sibling.
    assert!(
        hit_is_floater,
        "DOCK-CORE #12: a Float panel registered BEFORE a surviving docked panel \
         must still WIN the overlap hit-test (z-promoted). The hit resolved to \
         the docked panel instead — DockArea::children() yields registration \
         order, so the later-registered docked sibling won occlusion."
    );
}

// ── #29 (P3) — removing a tab BEFORE active decrements active (no silent switch)

/// HEADLINE #29 — with `Tabbed [A,B,C]` active=1 (B visible), `move_panel(A,D)`
/// removes A (the tab BEFORE active). active must DECREMENT to 0 so B STAYS the
/// visible tab — not silently switch to C (which is what leaving active=1 does
/// after A is dropped and B,C shift down to indices 0,1).
#[test]
fn removing_tab_before_active_keeps_same_visible_tab() {
    const A: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("1");
    const B: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("2");
    const C: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("3");
    const D: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("4");
    const OTHER: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("5");

    let (visible_panel_id, panels_after, active_after) = on_main(|| {
        let active: Signal<usize> = Signal::new(1); // B is visible
                                                    // A Tabbed slot [A,B,C] beside a sibling leaf OTHER, so move_panel(A,D)
                                                    // has a real `D` target to splice A's slot beside (D = OTHER's neighbor).
                                                    // We move A onto OTHER so A leaves the tab group; the tab group's active
                                                    // must decrement.
        let tree = DockLayout::horizontal(vec![
            DockNode::new(DockLayout::tabbed(vec![A, B, C], active), 1.0),
            DockNode::new(DockLayout::leaf(OTHER), 1.0),
        ]);

        // Drive the removal directly through the structural mutator (the same
        // path the drop body calls): move A onto OTHER. This removes A from the
        // tab group [A,B,C] → [B,C].
        let mut t = tree;
        t.move_panel(A, OTHER);

        // Read the resulting Tabbed slot's panels + active.
        // Walk the tree to find the Tabbed node.
        fn find_tabbed(node: &DockLayout) -> Option<(Vec<openapp_widgets::DockPanelId>, usize)> {
            match node {
                DockLayout::Tabbed { panels, active } => Some((panels.clone(), active.peek())),
                DockLayout::Split { children, .. } => {
                    children.iter().find_map(|c| find_tabbed(&c.layout))
                }
                DockLayout::Float { base, .. } => find_tabbed(base),
                DockLayout::Leaf(_) => None,
            }
        }
        let (panels, act) = find_tabbed(&t).expect("a Tabbed node must survive");
        // The visible tab id = panels[min(act, len-1)].
        let idx = act.min(panels.len().saturating_sub(1));
        let visible = panels[idx];
        let _ = D; // D is conceptual; the move re-homes A onto OTHER's region.
        (visible, panels, act)
    });

    // After removing A from [A,B,C] the panels are [B,C].
    assert_eq!(
        panels_after,
        vec![B, C],
        "premise: A removed from the tab group leaves [B,C]"
    );
    // THE WITNESS (band-aid-immune): the SAME tab (B) stays visible. With the
    // bug (active not decremented), active stays 1 → B,C shifted down → index 1
    // is now C → the visible tab silently SWITCHED to C.
    assert_eq!(
        active_after, 0,
        "DOCK-CORE #29: removing a tab BEFORE active must DECREMENT active \
         (1 → 0) so the same panel stays visible; active stayed {active_after}"
    );
    assert_eq!(
        visible_panel_id, B,
        "DOCK-CORE #29: panel B must STAY the visible tab after A (before it) is \
         removed; the visible tab silently switched to {visible_panel_id}"
    );
}

// ── PROPTEST: Tabbed active-clamp totality ────────────────────────────────────

proptest! {
    /// Any panels (len >= 1) + ANY active index (incl usize::MAX) → the carve
    /// emits exactly ONE slot-filling rect (at min(active, len-1)) and never
    /// panics / indexes OOB. Drives carve_regions directly (the clamp site).
    #[test]
    fn tabbed_active_clamp_total(
        len in 1usize..8,
        active in prop::num::usize::ANY,
    ) {
        // Tabbed needs a Signal; route the whole body through on_main so the
        // signals runtime stays on its singleton thread.
        let len_c = len;
        let active_c = active;
        on_main(move || {
            let panels: Vec<openapp_widgets::DockPanelId> = (0..len_c).map(|n| openapp_widgets::DockPanelId::named(&n.to_string())).collect();
            let sig: Signal<usize> = Signal::new(active_c);
            let tree = DockLayout::tabbed(panels, sig);
            let region = openapp_geo::space::Rect::<openapp_geo::space::Local>::new(0.0, 0.0, 400.0, 300.0);
            let mut out = Vec::new();
            tree.carve_regions(region, &mut out);

            // Exactly `len` rects, exactly one slot-filling (≈ region), the rest
            // zero-size; the slot-filling one is at min(active, len-1).
            assert_eq!(out.len(), len_c);
            let expected_active = active_c.min(len_c - 1);
            let filling: Vec<usize> = out
                .iter()
                .enumerate()
                .filter(|(_, (_, r))| r.size.width > 1.0 && r.size.height > 1.0)
                .map(|(i, _)| i)
                .collect();
            assert_eq!(
                filling,
                vec![expected_active],
                "exactly one slot-filling rect, at the clamped active index"
            );
            // Every rect is finite/non-negative (no OOB, no panic, no NaN).
            for (_, r) in &out {
                assert!(finite_nonneg(*r));
            }
        });
    }
}

// ── PROPTEST: LayoutSnapshot resolved-geometry round-trip identity ────────────

/// A finite, signal-free `DockLayout` generator (Leaf/Split/Float) for the
/// round-trip identity proptest. No `Tabbed` (its `Signal` makes value-equality
/// handle-independent but it cannot be generated off the signals thread cheaply;
/// the headline behavioral round-trip witness already covers Tabbed).
fn finite_snapshot_tree() -> impl Strategy<Value = DockLayout> {
    let leaf = (0u64..16)
        .prop_map(|n| DockLayout::leaf(openapp_widgets::DockPanelId::named(&n.to_string())));
    leaf.prop_recursive(4, 24, 3, |inner| {
        prop_oneof![
            (
                prop::bool::ANY,
                prop::collection::vec((inner.clone(), 0.1f32..8.0), 1..=3),
            )
                .prop_map(|(vert, kids)| {
                    let children = kids
                        .into_iter()
                        .map(|(layout, w)| DockNode::new(layout, w))
                        .collect();
                    if vert {
                        DockLayout::vertical(children)
                    } else {
                        DockLayout::horizontal(children)
                    }
                }),
            (
                (0u64..16).prop_map(|n| openapp_widgets::DockPanelId::named(&n.to_string())),
                -50.0f32..50.0,
                -50.0f32..50.0,
                1.0f32..400.0,
                1.0f32..400.0,
                inner,
            )
                .prop_map(|(panel, x, y, w, h, base)| DockLayout::Float {
                    panel,
                    rect: openapp_geo::space::Rect::<openapp_geo::space::Local>::new(x, y, w, h),
                    base: Box::new(base),
                }),
        ]
    })
}

proptest! {
    /// `restore(from_bytes(to_bytes(to_snapshot(t)))) == t` for any finite
    /// Leaf/Split/Float tree (the snapshot is a faithful value round-trip across
    /// a real serialize→deserialize boundary). The hand-written `PartialEq`
    /// compares axis + weights + float rect + base recursively.
    #[test]
    fn snapshot_bytes_roundtrip_identity(tree in finite_snapshot_tree()) {
        let snap = tree.to_snapshot();
        let bytes = snap.to_bytes();
        let decoded = LayoutSnapshot::from_bytes(&bytes)
            .expect("a well-formed snapshot blob must decode");
        let restored = DockLayout::restore(&decoded);
        prop_assert_eq!(
            tree, restored,
            "a finite Leaf/Split/Float tree must survive to_snapshot → to_bytes \
             → from_bytes → restore unchanged"
        );
    }
}
