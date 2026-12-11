//! A3-17 (audit 2026-09-02) — COVERAGE witness for the `DockArea`
//! rearrange / float / re-dock interaction driven END-TO-END through the
//! runtime, asserting the resulting **`DockLayout` TREE TOPOLOGY** (the
//! `DropTarget<DockPanelId>` resolution), NOT resolved pixel geometry.
//!
//! # The coverage hole this closes (A3-17, CONFIRMED medium)
//!
//! Before this witness, 24 dock-mentioning test files existed but NONE pinned
//! the drop's TOPOLOGY outcome: the sibling `behav_p64_dock_float_and_rearrange`
//! witness reads only the resolved arena RECT (`bounds_for_test_support`), so a
//! rearrange that landed the panel in the WRONG region — but still moved its
//! rect — would false-green. This witness reads the caller-owned
//! `Signal<DockLayout>` after each drop and pins the tree SHAPE: which
//! `DockPanelId` the drop resolved into whose region, whether a `Float` node
//! was created / discarded, and that non-accepting / cancelled drops leave the
//! tree byte-identical. The observable is the tree the host re-reads on
//! re-solve — geometry-free, band-aid-immune.
//!
//! # The raw-pointer path vs. the drag-lifecycle seam (a scope note)
//!
//! The audit asks for a "press-drag-release through dispatch". This witness's
//! `real_pointer_press_drag_release_on_content_is_inert` case drives the FULL
//! raw `Runtime::dispatch_event` pointer stream (`MouseDown → MouseMove`
//! threshold-cross `→ MouseUp`) over a panel's CONTENT and pins that it does
//! **not** originate a float/rearrange — the exact dormancy the
//! `Widget::composed_drag_source` doctrine mandates ("dragging inside such a
//! panel's content … would spuriously originate that drag and tear/float the
//! panel"; `widget.rs`). `DockPanel` leaves `composed_drag_source` at its
//! `false` default. This historical module retains lifecycle-seam topology
//! witnesses for chrome-free panels. The complementary
//! `e2e_2/e2e_v2_dock_raw_drag.rs` cases now exercise production
//! `DockPanel::title` handles with real pointer input, including rearrange,
//! float, re-dock and keyboard Escape cancellation.
//!
//! # Falsifiability (band-aid-immunity)
//!
//! * Reverting the region `on_drop`'s `move_panel` edit to a no-op re-REDs
//!   `drag_rearrange_resolves_payload_into_target_region` (payload never joins
//!   the target's split) and `floating_panel_redocks_into_region_on_drop`
//!   (the `Float` node survives).
//! * Reverting the tear `on_drop`'s `float_panel` re-home re-REDs
//!   `tear_to_float_wraps_payload_in_float_node` (no `Float` node appears).
//! * Flipping `DockPanel::composed_drag_source` to `true` re-REDs
//!   `real_pointer_press_drag_release_on_content_is_inert` (the content press
//!   WOULD originate a drag and the release WOULD mutate the tree) — proving
//!   that case exercises the wired origination gate, not a dead path.
//!
//! DO NOT delete, `#[ignore]`, or weaken these assertions.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_widget::drag::DragEvent;
use openapp_widget::Runtime;
use openapp_widgets::{dock_area, dock_panel, DockAxis, DockLayout, DockNode};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box};

const VIEWPORT: Size = Size {
    width: 900.0,
    height: 600.0,
};

// Three stable panel ids — the `DockLayout::Leaf` keys.
const PANEL_A: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("1");
const PANEL_B: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("2");
const PANEL_C: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("3");

// ── raw pointer-stream event constructors (the TabPanel tear-off shape) ─────

// ── geometry-free topology observables over the caller-owned tree ───────────

/// Total placeable panels the tree references (docked leaves + tab members +
/// floated panels), summed over the whole tree.
fn count_panels(t: &DockLayout) -> usize {
    match t {
        DockLayout::Leaf(_) => 1,
        DockLayout::Tabbed { panels, .. } => panels.len(),
        DockLayout::Float { base, .. } => 1 + count_panels(base),
        DockLayout::Split { children, .. } => {
            children.iter().map(|c| count_panels(&c.layout)).sum()
        }
    }
}

/// The panel ids torn off into `Float` overlay nodes, outermost-first.
fn collect_floats(t: &DockLayout, out: &mut Vec<openapp_widgets::DockPanelId>) {
    match t {
        DockLayout::Float { panel, base, .. } => {
            out.push(*panel);
            collect_floats(base, out);
        }
        DockLayout::Split { children, .. } => {
            for c in children {
                collect_floats(&c.layout, out);
            }
        }
        _ => {}
    }
}

fn float_panels(t: &DockLayout) -> Vec<openapp_widgets::DockPanelId> {
    let mut v = Vec::new();
    collect_floats(t, &mut v);
    v
}

/// `true` iff some `Split` node in the tree carries BOTH `Leaf(a)` and
/// `Leaf(b)` among its DIRECT children — i.e. `a` and `b` share one split's
/// region, the invariant `move_panel(payload, target)` establishes between the
/// moved payload and its resolved target.
fn share_immediate_split(
    t: &DockLayout,
    a: openapp_widgets::DockPanelId,
    b: openapp_widgets::DockPanelId,
) -> bool {
    match t {
        DockLayout::Split { children, .. } => {
            let direct: Vec<openapp_widgets::DockPanelId> = children
                .iter()
                .filter_map(|c| match &c.layout {
                    DockLayout::Leaf(id) => Some(*id),
                    _ => None,
                })
                .collect();
            if direct.contains(&a) && direct.contains(&b) {
                return true;
            }
            children
                .iter()
                .any(|c| share_immediate_split(&c.layout, a, b))
        }
        DockLayout::Float { base, .. } => share_immediate_split(base, a, b),
        _ => false,
    }
}

/// A geometry-free structural fingerprint of the tree, used only for the
/// "unchanged" (dormancy / non-target / cancel) assertions. The starting trees
/// for those cases carry no `Float` node, so the fingerprint holds no rect.
fn fingerprint(t: &DockLayout) -> String {
    format!("{t:?}")
}

/// Mount a horizontal N-leaf dock as the runtime root; returns the runtime, the
/// dock's arena id, and the caller-owned `Signal<DockLayout>` to observe.
fn mount_dock(
    window_raw: u64,
    ids: &[openapp_widgets::DockPanelId],
) -> (Runtime, WidgetId, Signal<DockLayout>) {
    let tree = DockLayout::Split {
        axis: DockAxis::Horizontal,
        children: ids
            .iter()
            .map(|&id| DockNode::new(DockLayout::leaf(id), 1.0))
            .collect(),
    };
    // V2-AUDIT: DockLayout carries Signal divider handles (!Send) — mirrors
    // production DockArea::new; the caller-owned signal is what the drop edits.
    let sig = Signal::new_shared_payload(tree.clone());
    let window = WindowId::from_raw(NonZeroU64::new(window_raw).unwrap());
    let mut runtime = Runtime::new(window);
    let sig_in = sig.clone();
    let ids_owned = ids.to_vec();
    let dock = runtime.scope_run(move || {
        let mut d = dock_area(tree).layout(sig_in);
        for id in ids_owned {
            d = d.panel(dock_panel(id, test_box(50.0, 50.0)));
        }
        d
    });
    let (dock_id, _h) = runtime.insert_dyn_scoped(Box::new(dock));
    runtime.set_root(dock_id);
    runtime.layout(VIEWPORT);
    (runtime, dock_id, sig)
}

/// A synthetic drag origin id — `dispatch_drag_event::Start` records it but the
/// drop resolution is by hit-tested cursor, so any non-zero id serves (the
/// sibling `behav_p64_dock_float_and_rearrange` idiom).
// ── RAW pointer stream: content interaction is inert (the dormancy contract) ─
#[test]
fn real_pointer_press_drag_release_on_content_is_inert() {
    on_main(|| {
        let (mut runtime, _dock_id, sig) = mount_dock(0xA317_0001, &[PANEL_A, PANEL_B, PANEL_C]);
        let before = fingerprint(&sig.peek());

        // A full raw pointer stream over PANEL_A's CONTENT: press in the left
        // third, cross the 4-px threshold, drag across into the right third
        // (PANEL_C's region), release. In the v0.1 core the panel content fills
        // the region and `DockPanel::composed_drag_source` is `false`, so this
        // must NOT originate a drag — dragging inside a panel must not tear or
        // rearrange it (the `composed_drag_source` doctrine).
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = 120.0;
            let __w606_input_1 = 300.0;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseDown {
                pos: Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = 140.0;
            let __w606_input_1 = 300.0;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseMove {
                pos: Point::new(x, y),
                modifiers: Modifiers::NONE,
            }
            .build()
        });
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = 750.0;
            let __w606_input_1 = 300.0;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseMove {
                pos: Point::new(x, y),
                modifiers: Modifiers::NONE,
            }
            .build()
        });
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = 750.0;
            let __w606_input_1 = 300.0;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseUp {
                pos: Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build()
        });
        let _ = runtime.flush_signals();
        runtime.layout(VIEWPORT);

        let after = &sig.peek();
        assert!(
            float_panels(after).is_empty(),
            "a raw pointer drag INSIDE a panel's content must not tear it into \
             a Float overlay, but the tree grew a Float node: {after:?}"
        );
        assert_eq!(
            fingerprint(after),
            before,
            "a raw pointer press-drag-release over panel CONTENT must leave the \
             dock topology byte-identical (the composed_drag_source dormancy \
             contract), but it changed: {before} -> {after:?}"
        );
    });
}

// ── rearrange: the drop resolves the payload INTO the target's region ───────
#[test]
fn drag_rearrange_resolves_payload_into_target_region() {
    on_main(|| {
        let (mut runtime, _dock_id, sig) = mount_dock(0xA317_0002, &[PANEL_A, PANEL_B, PANEL_C]);

        // Premise: A, B, C are all direct siblings of one split — A shares an
        // immediate split with BOTH B and C.
        {
            let t = sig.peek();
            assert!(
                share_immediate_split(&t, PANEL_A, PANEL_B)
                    && share_immediate_split(&t, PANEL_A, PANEL_C),
                "premise: A/B/C start as co-siblings of one split, got {t:?}"
            );
        }

        // Drag A onto C's region (the right third, x in [600, 900)).
        let c_region = Point::new(750.0, 300.0);
        runtime.dispatch_drag_event::<openapp_widgets::DockPanelId>(DragEvent::Start {
            source_id: runtime
                .root()
                .expect("the mounted root is the live drag source"),
            payload: PANEL_A,
            cursor: c_region,
        });
        runtime.dispatch_drag_event::<openapp_widgets::DockPanelId>(DragEvent::Over {
            cursor: c_region,
        });
        runtime.dispatch_drag_event::<openapp_widgets::DockPanelId>(DragEvent::Drop {
            cursor: c_region,
        });
        let _ = runtime.flush_signals();
        runtime.layout(VIEWPORT);

        let after = &sig.peek();
        // THE WITNESS (topology / DropTarget resolution): A now shares an
        // immediate split with the RESOLVED TARGET C, and NO LONGER with B —
        // the drop resolved into C's region, not B's, not the whole tree.
        assert!(
            share_immediate_split(after, PANEL_A, PANEL_C),
            "rearrange: A must be re-homed into target C's region (share a \
             split with C), got {after:?}"
        );
        assert!(
            !share_immediate_split(after, PANEL_A, PANEL_B),
            "rearrange: A must have LEFT its old co-region with B (the drop \
             resolved to C, not B), got {after:?}"
        );
        assert!(
            float_panels(after).is_empty(),
            "rearrange is a re-dock, not a float — no Float node may appear, \
             got {after:?}"
        );
        assert_eq!(
            count_panels(after),
            3,
            "rearrange must neither drop nor duplicate a panel, got {after:?}"
        );
    });
}

// ── float: the tear wraps the payload in a Float overlay node ───────────────
#[test]
fn tear_to_float_wraps_payload_in_float_node() {
    on_main(|| {
        let (mut runtime, _dock_id, sig) = mount_dock(0xA317_0003, &[PANEL_A, PANEL_B]);
        assert!(
            float_panels(&sig.peek()).is_empty(),
            "premise: the dock starts fully docked (no Float)"
        );

        // Drag A onto its OWN interior (the tear/float zone): press+drop over
        // A's own region (the left half, x in [0, 450)).
        let a_region = Point::new(150.0, 300.0);
        runtime.dispatch_drag_event::<openapp_widgets::DockPanelId>(DragEvent::Start {
            source_id: runtime
                .root()
                .expect("the mounted root is the live drag source"),
            payload: PANEL_A,
            cursor: a_region,
        });
        runtime.dispatch_drag_event::<openapp_widgets::DockPanelId>(DragEvent::Drop {
            cursor: a_region,
        });
        let _ = runtime.flush_signals();
        runtime.layout(VIEWPORT);

        let after = &sig.peek();
        assert_eq!(
            float_panels(after),
            vec![PANEL_A],
            "tear: dropping A onto its own interior must wrap it in a Float \
             overlay node (panel == A), got {after:?}"
        );
        assert_eq!(
            count_panels(after),
            2,
            "tear must not drop or duplicate a panel, got {after:?}"
        );
    });
}

// ── re-dock: dropping a FLOATING panel onto a region discards the Float ──────
#[test]
fn floating_panel_redocks_into_region_on_drop() {
    on_main(|| {
        let (mut runtime, _dock_id, sig) = mount_dock(0xA317_0004, &[PANEL_A, PANEL_B, PANEL_C]);

        // Tear A out to float first (its own left-third region).
        let a_region = Point::new(120.0, 300.0);
        runtime.dispatch_drag_event::<openapp_widgets::DockPanelId>(DragEvent::Start {
            source_id: runtime
                .root()
                .expect("the mounted root is the live drag source"),
            payload: PANEL_A,
            cursor: a_region,
        });
        runtime.dispatch_drag_event::<openapp_widgets::DockPanelId>(DragEvent::Drop {
            cursor: a_region,
        });
        let _ = runtime.flush_signals();
        runtime.layout(VIEWPORT);
        assert_eq!(
            float_panels(&sig.peek()),
            vec![PANEL_A],
            "premise: A is floating before the re-dock"
        );

        // Now drag the FLOATING A back onto C's docked region. The docked base
        // (B | C) carves the whole box, so C's region is the right half
        // (x in [450, 900)).
        let c_region = Point::new(750.0, 300.0);
        runtime.dispatch_drag_event::<openapp_widgets::DockPanelId>(DragEvent::Start {
            source_id: runtime
                .root()
                .expect("the mounted root is the live drag source"),
            payload: PANEL_A,
            cursor: c_region,
        });
        runtime.dispatch_drag_event::<openapp_widgets::DockPanelId>(DragEvent::Over {
            cursor: c_region,
        });
        runtime.dispatch_drag_event::<openapp_widgets::DockPanelId>(DragEvent::Drop {
            cursor: c_region,
        });
        let _ = runtime.flush_signals();
        runtime.layout(VIEWPORT);

        let after = &sig.peek();
        assert!(
            float_panels(after).is_empty(),
            "re-dock: dropping the floating A onto a docked region must DISCARD \
             the Float node, got {after:?}"
        );
        assert!(
            share_immediate_split(after, PANEL_A, PANEL_C),
            "re-dock: A must land in target C's region (share a split with C), \
             got {after:?}"
        );
        assert_eq!(
            count_panels(after),
            3,
            "re-dock must not drop or duplicate a panel, got {after:?}"
        );
    });
}

// ── non-target: a drop where no panel is hit leaves the tree unchanged ───────
#[test]
fn drop_on_non_target_leaves_topology_unchanged() {
    on_main(|| {
        let (mut runtime, _dock_id, sig) = mount_dock(0xA317_0005, &[PANEL_A, PANEL_B]);
        let before = fingerprint(&sig.peek());

        // Start a drag, then release FAR outside the dock (no widget under the
        // cursor ⇒ the leaf→root drop walk finds no DropTarget). The payload
        // drops unconsumed; the tree must not change.
        let outside = Point::new(5_000.0, 5_000.0);
        runtime.dispatch_drag_event::<openapp_widgets::DockPanelId>(DragEvent::Start {
            source_id: runtime
                .root()
                .expect("the mounted root is the live drag source"),
            payload: PANEL_A,
            cursor: outside,
        });
        runtime.dispatch_drag_event::<openapp_widgets::DockPanelId>(DragEvent::Drop {
            cursor: outside,
        });
        let _ = runtime.flush_signals();
        runtime.layout(VIEWPORT);

        assert_eq!(
            fingerprint(&sig.peek()),
            before,
            "a drop over no drop target must leave the dock topology unchanged, \
             got {:?}",
            sig.peek()
        );
    });
}

// ── cancel: a cancel mid-drag discards the payload; a later Drop is inert ────
#[test]
fn cancel_mid_drag_leaves_topology_unchanged() {
    on_main(|| {
        let (mut runtime, _dock_id, sig) = mount_dock(0xA317_0006, &[PANEL_A, PANEL_B]);
        let before = fingerprint(&sig.peek());

        // Start a drag over B's region, then CANCEL (the terminal that clears
        // the in-flight payload WITHOUT invoking any on_drop). A subsequent
        // Drop over that same region must be inert — the payload is gone.
        let b_region = Point::new(700.0, 300.0);
        runtime.dispatch_drag_event::<openapp_widgets::DockPanelId>(DragEvent::Start {
            source_id: runtime
                .root()
                .expect("the mounted root is the live drag source"),
            payload: PANEL_A,
            cursor: b_region,
        });
        runtime.dispatch_drag_event::<openapp_widgets::DockPanelId>(DragEvent::Cancel);
        runtime.dispatch_drag_event::<openapp_widgets::DockPanelId>(DragEvent::Drop {
            cursor: b_region,
        });
        let _ = runtime.flush_signals();
        runtime.layout(VIEWPORT);

        assert_eq!(
            fingerprint(&sig.peek()),
            before,
            "a cancel mid-drag must discard the payload so a later drop cannot \
             mutate the tree, got {:?}",
            sig.peek()
        );
        assert!(
            float_panels(&sig.peek()).is_empty(),
            "a cancelled drag must not tear any panel to float"
        );
    });
}
