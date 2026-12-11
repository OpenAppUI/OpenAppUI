//! **API next-wave card nw10 — `ReorderableColumn` row-removed-mid-drag drop
//! gate (validate-at-drop).**
//!
//! `reorderable_column`'s `DragSource` payload is a press-time ROW INDEX
//! snapshot (`usize`), captured when the drag starts and delivered verbatim to
//! the drop handler on release. That index is only meaningful against the list
//! as it stood at press time; an EXTERNAL `Signal<Vec<T>>` mutation mid-drag
//! (a row inserted/removed by other UI) silently invalidates it. The drop arm
//! then reorders on the STALE index, moving the wrong row — or, if the dragged
//! row itself was removed, firing a spurious reorder of the survivors.
//!
//! This mirrors the Tree contains-gate template (commit 854e4014f): validate at
//! drop against the CURRENT model. Because the payload here is an index rather
//! than a stable identity, the gate re-resolves the dragged row by the identity
//! captured at press time (its `key`) against the live order:
//!
//!   * **(a) a NON-dragged row is removed mid-drag** — the dragged row's key is
//!     still present but has shifted; the drop must resolve to the dragged row's
//!     CURRENT index so the gesture stays coherent and lands the DRAGGED row at
//!     a valid slot (NOT whatever unrelated row now sits at the stale index).
//!   * **(b) THE DRAGGED row is removed externally mid-drag** — its key is gone
//!     from the model; the drop is a clean NO-OP: the backing list is untouched
//!     (no spurious reorder of the survivors), the lift elevation/overlay is
//!     released, and the removed row is never reinserted.
//!
//! # Oracle / band-aid immunity
//!
//! Observables are the PUBLIC backing `Signal<Vec<T>>` contents after the drop
//! (the exact resolved order) plus the arena `paint_elevation()` of the row
//! slots — driven through the production `MouseDown → MouseMove → MouseUp`
//! runtime dispatch, exactly the `behav_p2` idiom. No internal flag is asserted,
//! so the witness is immune to a band-aid that flips a private bit.
//!
//! # RED at HEAD
//!
//! Without the gate the drop reorders on the stale press-time index:
//!   * (a) drags the wrong (unrelated) row into place — order diverges from the
//!     dragged-row-at-valid-index oracle;
//!   * (b) fires a spurious reorder of the survivors instead of a no-op.
//!
//! DO NOT weaken or `#[ignore]`.

#![forbid(unsafe_code)]
#![allow(clippy::type_complexity)]

use std::time::Duration;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_widget::{Runtime, Sizable, WidgetApp};
use openapp_widgets::{container, reorderable_column};

// ── on_main single-worker serializer (signals are main-thread-pinned; one
//    worker thread, NEVER two live HeadlessHarnesses cross-thread). ──
use openapp_widgets_testkit::on_main;

const RH: f32 = 40.0;
const PRESS_X: f32 = 20.0;

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// Mount a `reorderable_column` over `items` with 300px-wide rows at [`RH`],
/// animation ON (the production default — exercises the lift/elevation path).
fn mount(items: Signal<Vec<String>>) -> HeadlessHarness<WidgetApp> {
    let body = move || {
        WidgetApp::root(
            reorderable_column(
                items,
                |s: &String| s.clone(),
                |_s: &String| container().width(300.0),
            )
            .row_height(RH)
            .animated(true),
        )
    };
    let app = WidgetApp::new_once(body);
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: 640.0,
            height: 400.0,
        };
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

fn col_origin(h: &HeadlessHarness<WidgetApp>) -> Point {
    let id = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("rt")
        .root()
        .expect("root");
    h.widget_bounds(id).expect("bounds").origin
}
fn children_of(rt: &Runtime, id: WidgetId) -> Vec<WidgetId> {
    let mut v = Vec::new();
    if let Some(w) = rt.arena().get(id) {
        w.children(&mut v);
    }
    v
}
fn row_slot_ids(h: &HeadlessHarness<WidgetApp>) -> Vec<WidgetId> {
    let rt = h.app().runtime(WindowId::MAIN).expect("rt");
    let col = rt.root().expect("root");
    let foreach = *children_of(rt, col).first().expect("for_each child");
    children_of(rt, foreach)
}
fn any_row_elevated(h: &HeadlessHarness<WidgetApp>) -> bool {
    let rt = h.app().runtime(WindowId::MAIN).expect("rt");
    row_slot_ids(h)
        .into_iter()
        .any(|id| rt.arena().get(id).map(|w| w.paint_elevation()).unwrap_or(0) != 0)
}

fn down(h: &mut HeadlessHarness<WidgetApp>, y: f32) {
    let o = col_origin(h);
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: openapp_geo::space::Point::new(o.x + PRESS_X, o.y + y),
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build(),
    );
}
fn mv(h: &mut HeadlessHarness<WidgetApp>, y: f32) {
    let o = col_origin(h);
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseMove {
            pos: openapp_geo::space::Point::new(o.x + PRESS_X, o.y + y),
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
}
fn up(h: &mut HeadlessHarness<WidgetApp>, y: f32) {
    let o = col_origin(h);
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseUp {
            pos: openapp_geo::space::Point::new(o.x + PRESS_X, o.y + y),
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
}
/// Column-local center y of row `i` (rows start at local y=0, uniform [`RH`]).
fn center(i: usize) -> f32 {
    (i as f32 + 0.5) * RH
}

// ═══════════════════════════════════════════════════════════════════════════
// (a) NON-DRAGGED row removed mid-drag — the drag stays coherent and drops the
//     DRAGGED row at a valid index.
//
// [A,B,C,D]; press C (row 2, from-snapshot = 2). While dragging, an external
// mutation removes A (a row BEFORE the dragged one), shifting the list to
// [B,C,D] — C now sits at index 1, and the stale press-time index 2 now points
// at the UNRELATED row D. Dropping onto row 0's band must move the DRAGGED row
// C to the front ⇒ [C,B,D], NOT move whatever now sits at the stale index.
// ═══════════════════════════════════════════════════════════════════════════
#[test]
fn nondragged_row_before_removed_mid_drag_drops_dragged_row_at_valid_index() {
    let result = on_main(|| {
        let items = Signal::new(strings(&["A", "B", "C", "D"]));
        let mut h = mount(items.clone());

        // Pick up row 2 (C); move up past the 4px threshold to arm the drag —
        // the payload snapshot (index 2) + the dragged identity (C) are captured
        // here, against the [A,B,C,D] order.
        down(&mut h, center(2));
        mv(&mut h, center(1));
        h.advance(Duration::from_millis(30));

        // ADVERSITY — external removal of A (a NON-dragged row BEFORE C).
        items.update(|v| {
            v.remove(0);
        });
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // Continue + release onto row 0's band.
        mv(&mut h, center(0));
        up(&mut h, center(0));
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        items.get()
    });
    assert_eq!(
        result,
        strings(&["C", "B", "D"]),
        "after a NON-dragged row (A) is removed mid-drag, dropping the dragged \
         row C onto row 0 must move the DRAGGED row (re-resolved to its current \
         index 1) to the front ⇒ [C,B,D]; a stale-index drop moves the unrelated \
         row D instead ⇒ [D,B,C]"
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// (b) THE DRAGGED row removed externally mid-drag — validate at drop: clean
//     no-op, elevation/overlay released, no reinsertion.
//
// [A,B,C,D]; press C (row 2). While dragging, an external mutation removes C
// itself ⇒ [A,B,D]. The dragged identity is gone from the model, so the drop
// must be a NO-OP: the list stays [A,B,D] (no spurious reorder of A/B/D), no
// row is left paint-elevated, and C never reappears.
// ═══════════════════════════════════════════════════════════════════════════
#[test]
fn dragged_row_removed_mid_drag_is_clean_noop() {
    let (result, elevated_after) = on_main(|| {
        let items = Signal::new(strings(&["A", "B", "C", "D"]));
        let mut h = mount(items.clone());

        // Pick up row 2 (C); arm the drag (snapshot index 2, identity C).
        down(&mut h, center(2));
        mv(&mut h, center(1));
        h.advance(Duration::from_millis(30));

        // ADVERSITY — external removal of the DRAGGED row C itself.
        items.update(|v| {
            v.remove(2);
        });
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // Continue + release onto row 0's band; let any settle/collapse run.
        mv(&mut h, center(0));
        up(&mut h, center(0));
        h.advance(Duration::from_millis(300));

        (items.get(), any_row_elevated(&h))
    });
    assert_eq!(
        result,
        strings(&["A", "B", "D"]),
        "when the DRAGGED row C is removed mid-drag the drop must be a clean \
         NO-OP — the survivors stay [A,B,D]; an ungated stale-index drop fires a \
         spurious reorder ⇒ [D,A,B]"
    );
    assert!(
        !result.contains(&"C".to_string()),
        "the externally-removed dragged row C must never be reinserted; got {result:?}"
    );
    assert!(
        !elevated_after,
        "after a no-op drop the lift elevation/overlay must be released — no row \
         may remain paint-elevated"
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// (c) STALE `pressed_key` after a completed drop — a LATER bare drop-delivery
//     seam call must resolve by its PAYLOAD INDEX, not the prior live drag's
//     captured identity.
//
// The validate-at-drop gate re-resolves the dragged row by the identity captured
// at PRESS time (`pressed_key`, held on the container-owned `AnimState`). That
// capture happens ONLY on the live-mouse press path (`register_drag_sources`); a
// BARE orchestrator-seam drop that never ran the press snapshot carries NO fresh
// identity and MUST fall back to its payload index (`resolved_from`'s `None`
// arm). But `pressed_key` is never cleared at drop end, so a completed LIVE drag
// leaves its stale identity resident for the NEXT drop through this container.
//
// The reorderable registers an ERASED `DropTarget<usize>` sidecar (not the typed
// registry), so its `on_drop` is delivered by the runtime's erased Drop mirror —
// `WidgetArena::invoke_drop_target_erased`, the exact call the live MouseUp arm
// AND the `Runtime::dispatch_drag_event<usize>::Drop` arm both funnel a payload
// through (runtime.rs). A BARE invocation of that seam (no press snapshot, no
// `register_drag_sources` capture) is the standalone drop-delivery contract: it
// must move the payload row.
//
// [A,B,C,D]; a live SELF-drop of row 0 (A) captures `pressed_key = "A"` at press
// (from==to ⇒ no reorder, order stays [A,B,C,D]). Then a BARE erased drop of
// PAYLOAD index 1 (B) onto row 3's band must resolve by its payload index ⇒ move
// B to the end ⇒ [A,C,D,B]. With the stale "A" still resident the drop resolves
// the PRIOR identity (index 0, move A) ⇒ [B,C,D,A] (RED).
//
// # Oracle / band-aid immunity
//
// The observable is the PUBLIC backing `Signal<Vec<T>>` after the seam drop,
// driven through the real production `MouseDown → MouseMove → MouseUp` live path
// (Phase 1) + the real `WidgetArena::invoke_drop_target_erased` payload-delivery
// seam (Phase 2). No private bit is asserted — a band-aid that flips an internal
// flag cannot green it.
//
// DO NOT weaken or `#[ignore]`.
// ═══════════════════════════════════════════════════════════════════════════
#[test]
fn bare_seam_drop_after_live_drag_resolves_payload_index_not_stale_identity() {
    use std::any::Any;

    let result = on_main(|| {
        let items = Signal::new(strings(&["A", "B", "C", "D"]));
        let mut h = mount(items.clone());

        // ── Phase 1: a COMPLETE live drag — press row 0 (A), arm past the 4px
        //    threshold, then self-drop back on row 0. from==to ⇒ no reorder; the
        //    order stays [A,B,C,D] but the press snapshot captured
        //    `pressed_key = "A"` on the container's `AnimState`.
        down(&mut h, center(0));
        mv(&mut h, center(1));
        h.advance(Duration::from_millis(30));
        mv(&mut h, center(0));
        up(&mut h, center(0));
        h.advance(Duration::from_millis(30));

        // Premise: the live row-0 self-drop left the order untouched.
        assert_eq!(
            items.get(),
            strings(&["A", "B", "C", "D"]),
            "premise: a row-0 self-drop must not reorder"
        );

        // ── Phase 2: a BARE erased drop-delivery seam — payload index 1 (B),
        //    dropped onto row 3's band. This NEVER runs the press snapshot, so it
        //    carries no fresh identity and must fall back to its payload index.
        //    The drop position is target-LOCAL (the column is rooted at origin).
        let root = h
            .app()
            .runtime(WindowId::MAIN)
            .expect("rt")
            .root()
            .expect("root");
        let local_drop = openapp_geo::space::Point::new(PRESS_X, center(3));
        let payload: Box<dyn Any> = Box::new(1usize);
        let fired = h
            .app()
            .runtime(WindowId::MAIN)
            .expect("rt")
            .arena()
            .invoke_drop_target::<usize>(
                root,
                *(payload)
                    .downcast::<usize>()
                    .expect("fixture offered the declared payload"),
                local_drop,
            );
        assert!(
            fired,
            "premise: the reorderable's erased DropTarget<usize> sidecar must \
             receive the bare drop-delivery seam call"
        );
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        items.get()
    });
    assert_eq!(
        result,
        strings(&["A", "C", "D", "B"]),
        "a bare drop-delivery seam after a completed live drag must resolve by \
         its PAYLOAD index (1 ⇒ move B to the end ⇒ [A,C,D,B]); a stale \
         un-cleared `pressed_key` from the prior drag resolves the PRIOR identity \
         instead (index 0 ⇒ move A ⇒ [B,C,D,A])"
    );
}
