//! **P4.15.13 fix2 — production-path focus tab-ring rebuild seam (GREEN
//! seam / `is_red = false`).**
//!
//! ════════════════════════════════════════════════════════════════════
//!  THE SHIM-MASKING TRAP THIS WITNESS FENCES
//! ════════════════════════════════════════════════════════════════════
//!
//! `FocusManager::rebuild_tab_ring` is `pub(crate)`. Its only PUBLIC
//! reach is the two `*_for_test_support` shims —
//! `FocusManager::rebuild_tab_ring_for_test_support` (`focus.rs:599`)
//! and `Runtime::rebuild_focus_tab_ring_for_test_support`
//! (`runtime.rs:1766`). EVERY pre-existing focus-ring integration test
//! (`focus_tab_ring.rs`, the `runtime_dispatch_routing` harness's
//! `render()`) seeds the ring by calling one of those shims directly.
//!
//! That makes them BLIND to the production wiring: a test that calls
//! the shim itself populates the ring, so it stays GREEN even when the
//! PRODUCTION per-frame rebuild inside `Runtime::layout` is absent. The
//! P4.15.13 driver swap (`b3004255`) dropped exactly that production
//! rebuild (pre-swap `cd96ad37` runtime.rs:5655-5657) and NO existing
//! shim-driven test noticed at the unit level.
//!
//! The defect's blast radius (W4 council v2, 2/3 reject): with the ring
//! permanently empty, the Tab arm of `Runtime::dispatch_event`
//! (`:3722`/`:3726` → `focus_next`/`focus_prev`) early-returns on the
//! empty ring (`focus.rs:404-406`) — production Tab navigation is a
//! no-op; P3.12 modal focus-scope filtering (applied INSIDE
//! `rebuild_tab_ring`) never runs; ARCH §5.3:931 "rebuilt once per
//! frame" is broken; the P4.8.4 post-layout focus drain
//! (`app.rs:1446-1464`) has nothing to drain.
//!
//! ════════════════════════════════════════════════════════════════════
//!  HOW THIS WITNESS IS DIFFERENT (and why it cannot be shim-faked)
//! ════════════════════════════════════════════════════════════════════
//!
//! Every leg here drives the **bare production path** —
//!   `Runtime::new` → `arena_mut().insert_dyn(..)` → `set_root(..)` →
//!   `Runtime::layout(viewport)` → `Runtime::dispatch_event(KeyDown{Tab})`
//! — and asserts on `Runtime::focus().focused()`. It NEVER calls
//! `rebuild_tab_ring_for_test_support` /
//! `rebuild_focus_tab_ring_for_test_support`. The ONLY thing that can
//! populate the ring between `set_root` and the Tab dispatch is the
//! production rebuild at the end of `Runtime::layout`. So:
//!
//!   * with the fix2 rebuild PRESENT → ring populated → Tab advances
//!     focus → these asserts pass (GREEN);
//!   * with the fix2 rebuild REMOVED (AP#18 revert-replay) → ring empty
//!     → `focus_next`/`focus_prev` early-return → `focused()` stays at
//!     the seed (or `None`) → these asserts FAIL.
//!
//! A/B-proven by the maker: deleting
//! `self.focus.rebuild_tab_ring(&self.arena, root);` from the tail of
//! `Runtime::layout` turns leg 1 RED (`focused() == None` after Tab),
//! restoring it turns it GREEN. The companion registered witnesses that
//! ALSO regressed RED at HEAD on the same dropped call and green with
//! fix2 (full `WidgetApp` path, not shims):
//! `seam_input_keyboard_tab_cycles_focus`,
//! `seam_p4_8_red_focus_events_redispatched_in_production_frame`.
//!
//! ════════════════════════════════════════════════════════════════════
//!  REGISTRY
//! ════════════════════════════════════════════════════════════════════
//!
//! GREEN seam (`is_red = false`): lands + stays GREEN; the production-
//! path regression fence for the focus tab-ring rebuild. DO NOT
//! `#[ignore]`, weaken, or delete. Registered under Phase 4.15
//! P4.15.13 fix2 (`docs/build/phase4.15/INDEX.md`).
//!
//! Run: `cargo nextest run -p openapp-widget --features __test-support \
//!        -E 'binary(/seam_p415_focus_ring_production_rebuild/)'`

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_platform::{EventResult, Key, Modifiers, UiEvent, WindowId};
use openapp_widget::{EventCtx, PaintCtx, Renderable, Runtime, Widget};

// ── Fixtures ────────────────────────────────────────────────────────
//
// A focusable leaf (`is_focusable() == true`, so the DFS rebuild walk
// picks it up) and a non-focusable container backed by a shared child
// list so the test can assemble a tree the `children()`-driven rebuild
// walk descends. Modeled on `focus_tab_ring.rs`'s fixtures, but mounted
// into a REAL `Runtime` and laid out via `Runtime::layout` (NOT the
// FocusManager shim).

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

/// Non-focusable container whose `children()` reads a shared store, so
/// the test can populate the child list AFTER the container is in the
/// arena (the arena erases the concrete type). The DFS rebuild skips a
/// non-focusable parent but descends into its children — the exact
/// production traversal shape.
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

fn focused(rt: &Runtime) -> Option<WidgetId> {
    rt.focus().focused().map(|h| h.id())
}

// ════════════════════════════════════════════════════════════════════
//  LEG 1 — production Tab (focus_next) cycles the ring that
//  `Runtime::layout` rebuilt. NO shim seeded the ring.
// ════════════════════════════════════════════════════════════════════

#[test]
fn layout_rebuilds_ring_so_production_tab_advances_focus() {
    let mut rt = new_runtime(7401);
    let store: ChildrenStore = Rc::new(RefCell::new(Vec::new()));

    // Build root[ leaf_a, leaf_b, leaf_c ] in the REAL arena.
    let root = rt
        .arena_mut()
        .insert_dyn(Box::new(Container {
            children: Rc::clone(&store),
        }))
        .0;
    let a = insert_leaf(&mut rt, &store);
    let b = insert_leaf(&mut rt, &store);
    let c = insert_leaf(&mut rt, &store);
    rt.set_root(root);

    // The ONLY ring-populating call: the production rebuild at the tail
    // of `Runtime::layout`. No `*_for_test_support` shim is invoked.
    rt.layout(VIEWPORT);

    // No widget focused yet (fresh runtime; layout's rebuild does not
    // grant focus, only builds the ring).
    assert_eq!(
        focused(&rt),
        None,
        "pre-Tab: a fresh runtime has no focused widget"
    );

    // Tab #1: None → ring[0] = leaf_a. If the production rebuild were
    // missing, the ring would be empty and `focus_next` would early-
    // return (`focus.rs:404-406`), leaving `focused()` == None — this
    // assertion is what turns RED when fix2 is reverted.
    let r = {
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
        r,
        EventResult::Handled,
        "the Tab arm of dispatch_event handles the key"
    );
    assert_eq!(
        focused(&rt),
        Some(a),
        "Tab from None must focus ring[0] (leaf_a). If this is None, \
         `Runtime::layout` did not rebuild the focus tab-ring \
         (P4.15.13 fix2 regression)."
    );

    // Tab #2/#3 advance in declaration order, then wrap.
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
    assert_eq!(focused(&rt), Some(b), "Tab advances leaf_a → leaf_b");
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
    assert_eq!(focused(&rt), Some(c), "Tab advances leaf_b → leaf_c");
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
        Some(a),
        "Tab wraps leaf_c → leaf_a (cyclic ring)"
    );
}

// ════════════════════════════════════════════════════════════════════
//  LEG 2 — production Shift+Tab (focus_prev) over the same rebuilt ring.
// ════════════════════════════════════════════════════════════════════

#[test]
fn layout_rebuilds_ring_so_production_shift_tab_retreats_focus() {
    let mut rt = new_runtime(7402);
    let store: ChildrenStore = Rc::new(RefCell::new(Vec::new()));

    let root = rt
        .arena_mut()
        .insert_dyn(Box::new(Container {
            children: Rc::clone(&store),
        }))
        .0;
    let a = insert_leaf(&mut rt, &store);
    let b = insert_leaf(&mut rt, &store);
    let c = insert_leaf(&mut rt, &store);
    rt.set_root(root);
    rt.layout(VIEWPORT);

    // Shift+Tab from None → ring[last] = leaf_c (focus_prev's "no
    // current focus" branch, `focus.rs:432`). Empty-ring → no-op → None.
    {
        let __w606_input_0 = &mut rt;
        let rt: &mut Runtime = __w606_input_0;
        rt.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Tab,
                modifiers: Modifiers::NONE.with_shift(true),
                repeat: false,
            }
            .build(),
        )
    };
    assert_eq!(
        focused(&rt),
        Some(c),
        "Shift+Tab from None must focus ring[last] (leaf_c). None here \
         means the production layout rebuild is missing (fix2 regression)."
    );
    {
        let __w606_input_0 = &mut rt;
        let rt: &mut Runtime = __w606_input_0;
        rt.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Tab,
                modifiers: Modifiers::NONE.with_shift(true),
                repeat: false,
            }
            .build(),
        )
    };
    assert_eq!(focused(&rt), Some(b), "Shift+Tab retreats leaf_c → leaf_b");
    {
        let __w606_input_0 = &mut rt;
        let rt: &mut Runtime = __w606_input_0;
        rt.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Tab,
                modifiers: Modifiers::NONE.with_shift(true),
                repeat: false,
            }
            .build(),
        )
    };
    assert_eq!(focused(&rt), Some(a), "Shift+Tab retreats leaf_b → leaf_a");
    {
        let __w606_input_0 = &mut rt;
        let rt: &mut Runtime = __w606_input_0;
        rt.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Tab,
                modifiers: Modifiers::NONE.with_shift(true),
                repeat: false,
            }
            .build(),
        )
    };
    assert_eq!(
        focused(&rt),
        Some(c),
        "Shift+Tab wraps leaf_a → leaf_c (cyclic ring)"
    );
}

// ════════════════════════════════════════════════════════════════════
//  LEG 3 — P3.12 modal focus-scope filtering applies through the
//  PRODUCTION layout rebuild. A pushed scope confines the ring to the
//  scope's subtree; the rebuild that honors the scope is the one inside
//  `Runtime::layout` — NOT a shim.
// ════════════════════════════════════════════════════════════════════

#[test]
fn layout_rebuild_honors_modal_focus_scope_filter() {
    let mut rt = new_runtime(7403);
    let outer_store: ChildrenStore = Rc::new(RefCell::new(Vec::new()));
    let modal_store: ChildrenStore = Rc::new(RefCell::new(Vec::new()));

    // root[ bg_a, modal[ m_a, m_b ] ] — `bg_a` is a background-window
    // focusable OUTSIDE the modal subtree; `m_a`/`m_b` are inside.
    let root = rt
        .arena_mut()
        .insert_dyn(Box::new(Container {
            children: Rc::clone(&outer_store),
        }))
        .0;
    let bg_a = insert_leaf(&mut rt, &outer_store);
    let modal = rt
        .arena_mut()
        .insert_dyn(Box::new(Container {
            children: Rc::clone(&modal_store),
        }))
        .0;
    outer_store.borrow_mut().push(modal);
    let m_a = insert_leaf(&mut rt, &modal_store);
    let m_b = insert_leaf(&mut rt, &modal_store);
    rt.set_root(root);

    // Sanity (no scope yet): the full-window ring includes bg_a.
    rt.layout(VIEWPORT);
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
        Some(bg_a),
        "no-scope: full-window ring starts at bg_a"
    );

    // Push a modal focus scope rooted at the modal subtree. The NEXT
    // production layout rebuild must filter the ring to ONLY the modal
    // subtree (P3.12, applied inside `rebuild_tab_ring` via
    // `top_scope_root()` — `focus.rs:508`). bg_a (focused, now outside
    // the scope) is dropped from the ring on rebuild.
    let scope = rt.focus_mut().push_scope(modal);
    rt.layout(VIEWPORT);

    // The rebuild filtered the ring AND dropped bg_a's focus (it is no
    // longer in the scoped ring). Tab now cycles ONLY m_a → m_b → m_a.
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
        Some(m_a),
        "modal scope: Tab focuses the first IN-SCOPE focusable (m_a). \
         If this is bg_a, the scope filter did not apply — the \
         production layout rebuild (which runs the P3.12 filter) is \
         missing."
    );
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
    assert_eq!(focused(&rt), Some(m_b), "modal scope: Tab m_a → m_b");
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
        Some(m_a),
        "modal scope: Tab wraps m_b → m_a; bg_a is unreachable while \
         the scope is active"
    );

    // The ring NEVER includes the out-of-scope bg_a while scoped: across
    // a full cycle the focused id is always in {m_a, m_b}.
    for _ in 0..4 {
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
        let f = focused(&rt);
        assert!(
            f == Some(m_a) || f == Some(m_b),
            "modal scope: focus must stay inside the modal subtree; \
             got {f:?}"
        );
    }

    // Pop the scope + relayout: the full-window ring is restored and
    // bg_a is reachable again (proves the rebuild re-derives scope state
    // each pass, not once).
    assert!(rt.focus_mut().pop_scope(scope), "scope pops cleanly");
    rt.layout(VIEWPORT);
    // From whatever in-modal id is focused, walk forward until we reach
    // bg_a — reachable again only because the post-pop rebuild restored
    // the full-window ring.
    let mut reached_bg = false;
    for _ in 0..8 {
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
        if focused(&rt) == Some(bg_a) {
            reached_bg = true;
            break;
        }
    }
    assert!(
        reached_bg,
        "post-pop: the full-window ring is restored, so bg_a is \
         reachable again by Tab"
    );
}
