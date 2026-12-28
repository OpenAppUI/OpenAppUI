//! **`Widget::paint_elevation` — raised child paints LAST (composites on top).**
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  WHAT THIS BATTERY PROVES (behavioral; drives the real paint walk)
//! ════════════════════════════════════════════════════════════════════════════
//!
//! `runtime::paint_subtree` STABLE-sorts a parent's child list by
//! [`Widget::paint_elevation`] before descending, so a child returning a value
//! `> 0` paints AFTER its lower-elevation siblings and thus composites ON TOP of
//! them. This is the framework primitive `reorderable_column`'s v0.2 drag-lift
//! rides: the picked row returns `1` while dragging so it floats over the
//! neighbors it crosses.
//!
//! The observable is the ORDER of the runtime's per-widget `widget::paint`
//! trace EVENTS (each carries the painted `widget_id`), captured through a
//! `TestSubscriber` while a real `WidgetApp` paints through the production
//! `HeadlessHarness` tick. A behavioral witness (drives real paint + asserts an
//! observable ordering), not a return-value proxy.
//!
//! # AP#18 revert-replay
//!
//! The root-cause line is the `child_buf.sort_by_key(|&c| ... paint_elevation())`
//! in `runtime::paint_subtree`. Comment it out (children paint in `children()`
//! declaration order) and `raised_middle_child_paints_last` goes RED (the
//! elevated middle child paints 2nd of 3, not last); restore it and it goes
//! GREEN. `all_zero_elevation_preserves_declaration_order` stays GREEN either
//! way (the stable sort is a no-op when every key is `0`) — it pins the
//! byte-identical off-the-drag-path guarantee. DO NOT delete / `#[ignore]` /
//! weaken / invert.

#![forbid(unsafe_code)]
#![allow(clippy::type_complexity)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_trace::{OwnedFieldValue, TestSubscriber};
use openapp_widget::{
    AlignItems, FlexDirection, PaintCtx, Renderable, TaffyStyleContribution, Widget, WidgetApp,
    WidgetArena,
};

// ── `on_main` single-worker serializer (signals are main-thread-pinned). ──

use openapp_test_worker::on_main;

// ── Fixtures: a flex `Column` parent draining 3 leaf children, one of which
//    carries a configurable `paint_elevation`. ──────────────────────────────

struct ElevLeaf {
    elevation: i32,
}

impl Renderable for ElevLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ElevLeaf {
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        Some(Box::new(|input| {
            openapp_widget::Measured::new(Size {
                width: input.width.unwrap_or(0.0),
                height: 40.0,
            })
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ElevLeaf"
    }
    fn paint_elevation(&self) -> i32 {
        self.elevation
    }
}

struct ElevParent {
    inline: RefCell<Vec<Box<dyn Widget>>>,
    /// Written at `register_children` with the minted child ids, in declaration
    /// order — the test reads this to map painted `widget_id`s back to c0/c1/c2.
    child_ids: Rc<RefCell<Vec<WidgetId>>>,
}

impl Renderable for ElevParent {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ElevParent {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ElevParent"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.child_ids.borrow().iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        let drained = std::mem::take(&mut *self.inline.borrow_mut());
        let mut ids = self.child_ids.borrow_mut();
        for child_box in drained {
            let (id, _h) = arena.insert_dyn(child_box);
            ids.push(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::flex(FlexDirection::Column).with_align(AlignItems::Start))
    }
}

/// Mount an `ElevParent` with 3 leaves whose elevations are `elevs`; return the
/// harness + the shared child-id list (populated after the first tick).
fn mount(elevs: [i32; 3]) -> (HeadlessHarness<WidgetApp>, Rc<RefCell<Vec<WidgetId>>>) {
    let child_ids: Rc<RefCell<Vec<WidgetId>>> = Rc::new(RefCell::new(Vec::new()));
    let child_ids_for_body = Rc::clone(&child_ids);
    let body = move || {
        let parent = ElevParent {
            inline: RefCell::new(vec![
                Box::new(ElevLeaf {
                    elevation: elevs[0],
                }) as Box<dyn Widget>,
                Box::new(ElevLeaf {
                    elevation: elevs[1],
                }) as Box<dyn Widget>,
                Box::new(ElevLeaf {
                    elevation: elevs[2],
                }) as Box<dyn Widget>,
            ]),
            child_ids: Rc::clone(&child_ids_for_body),
        };
        WidgetApp::root(parent)
    };
    let app = WidgetApp::new(body);
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = DEFAULT_SIZE;
        openapp_widget::test_support::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
    (harness, child_ids)
}

/// The ordered sequence of `widget_id`s from the `widget::paint` EVENTS captured
/// this frame (paint order — the runtime emits one per painted widget in walk
/// order).
fn paint_order(subscriber: &TestSubscriber) -> Vec<u64> {
    subscriber
        .find("widget::paint", &[])
        .into_iter()
        .filter_map(|rec| {
            rec.fields.iter().find_map(|(k, v)| match (k.as_str(), v) {
                ("widget_id", OwnedFieldValue::U64(n)) => Some(*n),
                _ => None,
            })
        })
        .collect()
}

/// Index of `id` within a paint-order sequence (first occurrence).
fn pos(order: &[u64], id: WidgetId) -> usize {
    order
        .iter()
        .position(|&n| n == id.raw().get())
        .unwrap_or_else(|| panic!("widget {id:?} was never painted this frame"))
}

// ═══════════════════════════════════════════════════════════════════════════
// (a) RAISED child paints LAST — the middle child (elevation 1) composites over
//     BOTH its declaration-order siblings.
// ═══════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=paint-elevation × L7; kind=mechanism-witness; mechanism=a parent's MIDDLE child returning paint_elevation()==1 paints AFTER both siblings in the runtime paint walk (widget::paint event order) despite being declared 2nd — pins the paint_subtree stable-sort-by-elevation that lets a drag-lifted row float on top.
#[test]
fn raised_middle_child_paints_last() {
    on_main(|| {
        let guard = TestSubscriber::install();
        let subscriber = guard.subscriber();

        // Middle child (index 1) elevated; the outer two at rest.
        let (mut harness, child_ids) = mount([0, 1, 0]);
        let ids = child_ids.borrow().clone();
        assert_eq!(ids.len(), 3, "parent must have drained exactly 3 children");
        let (c0, c1, c2) = (ids[0], ids[1], ids[2]);

        // Repaint under the subscriber.
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let order = paint_order(subscriber);

        let (p0, p1, p2) = (pos(&order, c0), pos(&order, c1), pos(&order, c2));
        assert!(
            p1 > p0 && p1 > p2,
            "the elevated MIDDLE child (declared 2nd) must paint LAST of the \
             three — paint order positions were c0={p0}, c1={p1}, c2={p2}"
        );
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// (b) ALL-ZERO elevation preserves declaration order — the stable sort is a
//     byte-identical no-op off the drag path (the non-breaking guarantee).
// ═══════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=paint-elevation × L7; kind=invariant-witness; mechanism=with every child at the default elevation 0 the paint order equals declaration order c0<c1<c2 — pins that the stable sort-by-elevation changes NOTHING for the universal all-zero tree (the byte-identical non-breaking guarantee AP#18 leaves GREEN).
#[test]
fn all_zero_elevation_preserves_declaration_order() {
    on_main(|| {
        let guard = TestSubscriber::install();
        let subscriber = guard.subscriber();

        let (mut harness, child_ids) = mount([0, 0, 0]);
        let ids = child_ids.borrow().clone();
        let (c0, c1, c2) = (ids[0], ids[1], ids[2]);

        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let order = paint_order(subscriber);

        let (p0, p1, p2) = (pos(&order, c0), pos(&order, c1), pos(&order, c2));
        assert!(
            p0 < p1 && p1 < p2,
            "with every child at the default elevation 0 the paint order must \
             equal declaration order — got c0={p0}, c1={p1}, c2={p2}"
        );
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// (c) The LAST-declared child can still be out-elevated — a raised FIRST child
//     paints after a rest last child (proves it is the KEY, not position).
// ═══════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=paint-elevation × L7; kind=mechanism-witness; mechanism=the FIRST-declared child returning elevation 2 paints after the rest-elevation last child — pins that paint order is governed by the elevation KEY, not declaration position.
#[test]
fn elevated_first_child_paints_after_rest_last_child() {
    on_main(|| {
        let guard = TestSubscriber::install();
        let subscriber = guard.subscriber();

        let (mut harness, child_ids) = mount([2, 0, 0]);
        let ids = child_ids.borrow().clone();
        let (c0, c2) = (ids[0], ids[2]);

        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let order = paint_order(subscriber);

        assert!(
            pos(&order, c0) > pos(&order, c2),
            "the elevated FIRST child must paint after the rest-elevation LAST \
             child (elevation is the key, not declaration position)"
        );
    });
}
