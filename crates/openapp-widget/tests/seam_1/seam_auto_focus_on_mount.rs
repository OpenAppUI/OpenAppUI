//! **auto-focus-on-mount — production-path seam for the arena
//! `register_initial_focus` hook + its one-shot honoring in `Runtime::layout`
//! (GREEN seam / regression fence).**
//!
//! ════════════════════════════════════════════════════════════════════
//!  WHAT THIS SEAM FENCES
//! ════════════════════════════════════════════════════════════════════
//!
//! There is otherwise NO way to focus a widget at mount:
//! `EventCtx::request_focus` needs a `&mut EventCtx` (unavailable at mount)
//! and the `FocusManager` is reachable only via the private per-window
//! `Runtime`. The seam is the SANCTIONED door (a sibling of
//! `WidgetArena::register_caret_view`): a widget records a one-shot
//! "focus this node on first layout" request via
//! `WidgetArena::register_initial_focus(id)`, and the owning `Runtime`
//! honors it EXACTLY ONCE at the tail of the first `Runtime::layout` pass
//! (right after the per-frame tab-ring rebuild) via `FocusManager::focus`.
//!
//! The contract has two load-bearing halves this witness pins on the
//! **bare production path** — `Runtime::new` → `arena_mut().insert_dyn(..)`
//! → `arena().register_initial_focus(..)` → `set_root(..)` →
//! `Runtime::layout(viewport)`, asserting on `Runtime::focus().focused()`,
//! NEVER a `*_for_test_support` shim:
//!
//!   1. **HONORED on the first frame.** A registered request makes its node
//!      the focused node after ONE pumped layout frame.
//!   2. **ONE-SHOT.** The request is `take`n (cleared) on that first drain,
//!      so a later re-layout does NOT re-grab focus and fight a user who
//!      has since moved it.
//!
//! ════════════════════════════════════════════════════════════════════
//!  AP#18 REVERT-REPLAY ANCHORS (A/B-proven)
//! ════════════════════════════════════════════════════════════════════
//!
//!   * DELETE the honoring block at the tail of `Runtime::layout`
//!     (`let initial_focus = self.arena.borrow().take_initial_focus(); if
//!     let Some(target) = initial_focus { self.focus.focus(..) }`) →
//!     `honored_on_first_layout` flips RED (`focused()` stays `None` after
//!     the pumped frame).
//!   * CHANGE `take_initial_focus` to a NON-clearing read (e.g. `get()`),
//!     so the request is re-honored every frame → `one_shot_does_not_refocus_after_user_moved_focus`
//!     flips RED (the second layout snaps focus back to the auto-focus
//!     target, overriding the user's Tab).
//!
//! GREEN seam: lands + stays GREEN. DO NOT `#[ignore]`, weaken, or delete.
//!
//! Run: `cargo nextest run -p openapp-widget --features __test-support \
//!        -E 'binary(/seam_auto_focus_on_mount/)'`

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_platform::{EventResult, Key, Modifiers, UiEvent, WindowId};
use openapp_widget::{EventCtx, PaintCtx, Renderable, Runtime, Widget};

// ── Fixtures (modeled on `seam_p415_focus_ring_production_rebuild.rs`) ──

/// A focusable leaf (`is_focusable() == true`, so the DFS tab-ring rebuild
/// picks it up and it is a legitimate focus target).
struct Leaf;

impl Renderable for Leaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Leaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 40.0,
            height: 20.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn type_name(&self) -> &'static str {
        "Leaf"
    }
}

type ChildrenStore = Rc<RefCell<Vec<WidgetId>>>;

/// Non-focusable container whose `children()` reads a shared store, so the
/// test can populate the child list AFTER the container is in the arena.
struct Container {
    children: ChildrenStore,
}
impl Renderable for Container {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Container {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Container"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.children.borrow().iter().copied());
    }
}

// ── Helpers ─────────────────────────────────────────────────────────

const VIEWPORT: Size = Size {
    width: 320.0,
    height: 200.0,
};

fn new_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(
        std::num::NonZeroU64::new(seed.max(1)).unwrap(),
    ))
}

fn insert_leaf(rt: &mut Runtime, store: &ChildrenStore) -> WidgetId {
    let id = rt.arena_mut().insert_dyn(Box::new(Leaf)).0;
    store.borrow_mut().push(id);
    id
}

/// Build `root[ leaf... ]` in the REAL arena and set it as root. Returns
/// (root id, leaf ids in declaration order).
fn build_tree(rt: &mut Runtime, n_leaves: usize) -> (WidgetId, Vec<WidgetId>) {
    let store: ChildrenStore = Rc::new(RefCell::new(Vec::new()));
    let root = rt
        .arena_mut()
        .insert_dyn(Box::new(Container {
            children: Rc::clone(&store),
        }))
        .0;
    let leaves: Vec<WidgetId> = (0..n_leaves).map(|_| insert_leaf(rt, &store)).collect();
    rt.set_root(root);
    (root, leaves)
}

fn focused(rt: &Runtime) -> Option<WidgetId> {
    rt.focus().focused().map(|h| h.id())
}

// ════════════════════════════════════════════════════════════════════
//  LEG 1 — a registered request focuses its node after ONE pumped frame.
//  (Primary RED anchor: deleting the `Runtime::layout` honoring block
//  leaves `focused()` == None here.)
// ════════════════════════════════════════════════════════════════════

#[test]
fn honored_on_first_layout() {
    let mut rt = new_runtime(9101);
    let (_root, leaves) = build_tree(&mut rt, 2);
    let (leaf_a, _leaf_b) = (leaves[0], leaves[1]);

    // The widget self-registers its initial-focus request (production: from
    // `register_drop_targets`, before the first layout).
    rt.arena().register_initial_focus(leaf_a);

    // No layout yet → the request is un-drained → nothing focused.
    assert_eq!(
        focused(&rt),
        None,
        "pre-layout: registering a request does not itself focus anything \
         (only the runtime honoring does)"
    );

    // ONE pumped frame: the tail of `Runtime::layout` drains the request and
    // focuses `leaf_a`.
    rt.layout(VIEWPORT);
    assert_eq!(
        focused(&rt),
        Some(leaf_a),
        "after one pumped layout frame the registered node is focused. If this \
         is None, the `Runtime::layout` initial-focus honoring block is missing."
    );
}

// ════════════════════════════════════════════════════════════════════
//  LEG 2 — ONE-SHOT: after the user moves focus away, a SECOND frame does
//  NOT re-grab focus to the auto-focus target.
//  (Second RED anchor: a non-clearing `take_initial_focus` re-honors every
//  frame and snaps focus back to `leaf_a`, overriding the user's Tab.)
// ════════════════════════════════════════════════════════════════════

#[test]
fn one_shot_does_not_refocus_after_user_moved_focus() {
    let mut rt = new_runtime(9102);
    let (_root, leaves) = build_tree(&mut rt, 2);
    let (leaf_a, leaf_b) = (leaves[0], leaves[1]);

    rt.arena().register_initial_focus(leaf_a);

    // Frame 1: auto-focus honored → leaf_a focused.
    rt.layout(VIEWPORT);
    assert_eq!(focused(&rt), Some(leaf_a), "frame 1: auto-focus honored");

    // The USER moves focus away (Tab: leaf_a → leaf_b, over the ring the
    // rebuild produced).
    assert_eq!(
        {
            let __w606_input_0 = &mut rt;
            let rt: &mut Runtime = __w606_input_0;
            rt.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Tab,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            )
        },
        EventResult::Handled,
        "Tab is handled"
    );
    assert_eq!(
        focused(&rt),
        Some(leaf_b),
        "the user's Tab moved focus to leaf_b"
    );

    // Frame 2: a re-layout must NOT fight the user by re-grabbing leaf_a.
    rt.layout(VIEWPORT);
    assert_eq!(
        focused(&rt),
        Some(leaf_b),
        "frame 2: the one-shot request was already drained on frame 1 — the \
         re-layout leaves the user's chosen focus (leaf_b) intact. If this is \
         leaf_a, `take_initial_focus` is not clearing the slot (re-focus bug)."
    );

    // A third frame is likewise inert.
    rt.layout(VIEWPORT);
    assert_eq!(
        focused(&rt),
        Some(leaf_b),
        "frame 3: still no re-grab (the request stays drained)"
    );
}

// ════════════════════════════════════════════════════════════════════
//  LEG 3 — CONTROL: with NO request registered, the layout honoring is
//  inert (auto-focus only fires when a widget opted in).
// ════════════════════════════════════════════════════════════════════

#[test]
fn no_request_means_no_auto_focus() {
    let mut rt = new_runtime(9103);
    let (_root, _leaves) = build_tree(&mut rt, 2);

    // No `register_initial_focus` call.
    rt.layout(VIEWPORT);
    assert_eq!(
        focused(&rt),
        None,
        "with no registered request, the layout pass focuses nothing (the \
         honoring is gated on a pending request, not unconditional)"
    );
}

// ════════════════════════════════════════════════════════════════════
//  LEG 4 — a request whose widget is REMOVED before the first layout does
//  NOT focus a dead id (the `remove` sweep clears the slot, integrated
//  with the runtime honoring).
// ════════════════════════════════════════════════════════════════════

#[test]
fn removed_before_layout_focuses_no_dead_id() {
    let mut rt = new_runtime(9104);
    let store: ChildrenStore = Rc::new(RefCell::new(Vec::new()));
    let root = rt
        .arena_mut()
        .insert_dyn(Box::new(Container {
            children: Rc::clone(&store),
        }))
        .0;
    let leaf_a = insert_leaf(&mut rt, &store);
    let leaf_b = insert_leaf(&mut rt, &store);
    rt.set_root(root);

    // Register initial focus on leaf_a, then remove leaf_a from the tree
    // BEFORE the first layout (drop it from the child store + the arena).
    rt.arena().register_initial_focus(leaf_a);
    store.borrow_mut().retain(|&x| x != leaf_a);
    assert!(
        rt.arena_mut().remove(leaf_a).is_some(),
        "leaf_a existed pre-removal"
    );

    // The first layout finds a swept (empty) request → focuses nothing (it
    // does NOT focus the now-dead leaf_a; leaf_b is not an auto-focus target).
    rt.layout(VIEWPORT);
    assert_eq!(
        focused(&rt),
        None,
        "the removed widget's request was swept — no focus of a dead id, and \
         the surviving leaf_b is not auto-focused"
    );

    // And the ring still works (leaf_b is reachable by Tab) — the removal did
    // not corrupt focus state.
    {
        let __w606_input_0 = &mut rt;
        let rt: &mut Runtime = __w606_input_0;
        rt.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Tab,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        )
    };
    assert_eq!(
        focused(&rt),
        Some(leaf_b),
        "post-removal the ring is intact: Tab focuses the surviving leaf_b"
    );
}
