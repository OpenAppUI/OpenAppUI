//! phase7.3 `p7-3-05a` — **ACCEPTANCE GATE** for the reactive-node re-home onto
//! the ambient build-arena cx (ADR §7.2 + §7.5 caveat 3 + §10.2).
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  WHAT THIS PINS (the mechanism re-home, NOT the reactive-swap reds — those
//!  greened at 01c/10/11 via the retained coexistence drain, ADR §10.6)
//! ════════════════════════════════════════════════════════════════════════════
//!
//! 1. **REBUILD path runs BORROW-FREE under the ambient cx.** During a real
//!    `dispatch_rebuild`-driven swap, the user build closure observes
//!    `current_build_arena()` = `Some` (the 5th-sibling scope `dispatch_rebuild`
//!    installs) AND the handle is `try_borrow_mut()`-borrowable — i.e.
//!    `build_child` holds NO `RefMut` across `(self.build)(key)` (the ADR §7.2
//!    drain-to-local discipline). An ambient-model leaf that self-inserts inside
//!    the closure (the `p7-3-06a` destination idiom) therefore lands in the LIVE
//!    window arena, resident + reachable from the root.
//!
//! 2. **The mint lands in the CORRECT window arena.** With a FOREIGN
//!    build-arena scope deliberately installed around the whole tick,
//!    `dispatch_rebuild`'s own innermost handle must win: the swap's subtree
//!    (host + cx-inserted leaf) lands in the runtime's arena and the foreign
//!    arena stays EMPTY.
//!
//! 3. **INITIAL-mint caveat-3 characterization (ADR §7.5 caveat 3 / §10.2).**
//!    The `register_children` realize hook fires inside the `insert_dyn` funnel
//!    under the funnel caller's live `RefCell` guard: the build closure sees the
//!    ambient handle PRESENT but NOT borrowable — the in-funnel bridge
//!    (`mint_child_in_funnel` + value-box fallback). NOTE: `p7-3-04b`/`p7-3-06a`
//!    may DELIBERATELY reconcile the not-borrowable arm when the funnel borrow
//!    is re-scoped; reconcile the pin in the SAME commit, never delete it.
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  AP#18 revert-replay (armed by construction)
//!
//! - Revert the `build_child` ambient re-home (back to a `&mut *ctx.rt()
//!   .arena_mut()` param held across the closure) → the closure observes the cx
//!   present but NOT borrowable → no leaf minted → assertions (1) re-RED.
//! - Revert the `dispatch_rebuild` build-arena 5th sibling → `build_child`'s
//!   `current_build_arena()` resolves to the FOREIGN scope (test 2) or `None`
//!   (test 1) → the swap lands in the wrong arena / panics → (1)+(2) re-RED.
//!
//! DO NOT delete / `#[ignore]` / weaken / invert.

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::build_arena::{current_build_arena, with_build_arena_scope};
use openapp_widget::{
    dynamic, Dynamic, PaintCtx, Renderable, Runtime, Widget, WidgetApp, WidgetArena,
};
use openapp_widgets::container;

// ── `on_main` single-worker serializer (canonical crate template; the runtime
//    is main-thread-pinned via `assert_main_thread`, so every body runs on ONE
//    worker thread to avoid the thread-affinity flake task_7cb0d392). ──────────

use openapp_widgets_testkit::on_main;

// ── Probe widgets ─────────────────────────────────────────────────────────────

/// The AMBIENT-MODEL LEAF stand-in: minted by the REBUILD build closure by
/// self-inserting through `current_build_arena()` (exactly what a `p7-3-06a`
/// leaf constructor does). A distinctive `type_name` lets the live-arena
/// assertions find it unambiguously.
struct ProbeLeaf05a;

impl Renderable for ProbeLeaf05a {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for ProbeLeaf05a {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ProbeLeaf05a"
    }
}

/// The host the rebuild arm returns: reports the cx-inserted leaf as its single
/// arena child (id-storage — the destination construction model), so the leaf
/// is reachable via the live `children()` walk and swept with the subtree.
struct LeafHost05a {
    child: RefCell<Vec<WidgetId>>,
}

impl Renderable for LeafHost05a {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for LeafHost05a {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "LeafHost05a"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.child.borrow().iter().copied());
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.child.borrow_mut().retain(|x| *x != id);
    }
}

// ── Live-arena helpers (the behav_react_swap_real_mount idiom) ───────────────

/// The `type_name()` of the Dynamic node's single child (the swapped type).
fn dynamic_child_type(rt: &Runtime, node_id: WidgetId) -> Option<&'static str> {
    let arena_ref = rt.arena();
    let w = arena_ref.get(node_id)?;
    let mut kids = Vec::new();
    w.children(&mut kids);
    let child = kids.first().copied()?;
    Some(arena_ref.get(child)?.type_name())
}

/// Is `target` reachable from `id` via the live arena `children()` walk?
fn reachable_from(rt: &Runtime, id: WidgetId, target: WidgetId) -> bool {
    if id == target {
        return true;
    }
    let mut kids = Vec::new();
    {
        let arena_ref = rt.arena();
        let Some(w) = arena_ref.get(id) else {
            return false;
        };
        w.children(&mut kids);
    }
    kids.into_iter().any(|k| reachable_from(rt, k, target))
}

/// What the probe build closure recorded, per arm.
struct Recorded {
    initial_cx_present: bool,
    initial_cx_borrowable: bool,
    rebuild_cx_present: bool,
    rebuild_cx_borrowable: bool,
    leaf_id: Option<WidgetId>,
}

/// Build the probe reactive root: key 0 (the INITIAL in-funnel mint) records the
/// caveat-3 observables and returns a plain `Container`; any other key (the
/// REBUILD arm, run under `dispatch_rebuild`) records the ambient-cx observables,
/// SELF-INSERTS a `ProbeLeaf05a` through `current_build_arena()` (the
/// ambient-model leaf idiom), and returns a `LeafHost05a` reporting it.
#[allow(clippy::type_complexity)]
fn build_probe_root() -> (
    Box<dyn Widget>,
    Signal<i32>,
    Rc<Cell<bool>>,
    Rc<Cell<bool>>,
    Rc<Cell<bool>>,
    Rc<Cell<bool>>,
    Rc<Cell<Option<WidgetId>>>,
) {
    let key = Signal::new(0i32);
    let initial_present = Rc::new(Cell::new(false));
    let initial_borrowable = Rc::new(Cell::new(false));
    let rebuild_present = Rc::new(Cell::new(false));
    let rebuild_borrowable = Rc::new(Cell::new(false));
    let leaf_id: Rc<Cell<Option<WidgetId>>> = Rc::new(Cell::new(None));

    let (ip, ib, rp, rb, lc) = (
        Rc::clone(&initial_present),
        Rc::clone(&initial_borrowable),
        Rc::clone(&rebuild_present),
        Rc::clone(&rebuild_borrowable),
        Rc::clone(&leaf_id),
    );
    let root = dynamic(key.clone(), (), move |k: &i32, _| -> Box<dyn Widget> {
        let cx = current_build_arena();
        if *k == 0 {
            // INITIAL mint — fires inside the `insert_dyn` funnel (the realize
            // hook) under the funnel caller's live `RefCell` guard (caveat 3).
            ip.set(cx.is_some());
            ib.set(
                cx.as_ref()
                    .map(|rc| rc.try_borrow_mut().is_ok())
                    .unwrap_or(false),
            );
            Box::new(container())
        } else {
            // REBUILD arm — runs under `dispatch_rebuild`'s 5-sibling scope
            // nest with NO arena borrow held (the p7-3-05a contract).
            rp.set(cx.is_some());
            let mut minted = None;
            if let Some(rc) = cx {
                if let Ok(mut arena) = rc.try_borrow_mut() {
                    rb.set(true);
                    let (id, _h) = arena.insert_dyn(Box::new(ProbeLeaf05a));
                    minted = Some(id);
                }
            }
            lc.set(minted);
            Box::new(LeafHost05a {
                child: RefCell::new(minted.into_iter().collect()),
            })
        }
    });
    (
        Box::new(root) as Box<dyn Widget>,
        key,
        initial_present,
        initial_borrowable,
        rebuild_present,
        rebuild_borrowable,
        leaf_id,
    )
}

/// Mount the probe root, drive the swap through REAL harness ticks, and return
/// the recorded observables + the post-swap live-arena facts.
#[allow(clippy::type_complexity)]
fn drive_swap(
    foreign: Option<Rc<RefCell<WidgetArena>>>,
) -> (
    Recorded,
    Option<&'static str>, // dynamic child type after the swap
    Option<&'static str>, // type_name at leaf_id in the MAIN arena
    bool,                 // leaf reachable from the root in the MAIN arena
    usize,                // foreign arena widget count after the swap (0 if none)
) {
    let (root, key, ip, ib, rp, rb, lc) = build_probe_root();
    let app = WidgetApp::new_once(move || WidgetApp::root(root));
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = DEFAULT_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    // Warm up: mint the initial arm + let registration-time effects settle.
    {
        let __w606_frame_count: u64 = 2;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };

    // Flip the key and pump REAL frames (the swap lands one frame after the
    // write). Optionally with a FOREIGN build-arena scope deliberately wrapped
    // around the whole pump — `dispatch_rebuild`'s own innermost handle must
    // still win.
    key.set(1);
    let foreign_count = match &foreign {
        Some(f) => {
            with_build_arena_scope(f, || {
                let __w606_frame_count: u64 = 5;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            });
            f.borrow().len()
        }
        None => {
            {
                let __w606_frame_count: u64 = 5;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };
            0
        }
    };

    let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let root_id = rt.root().expect("root mounted");
    let node_id = rt
        .find(openapp_platform::query::Query::of::<Dynamic<i32>>())
        .first()
        .copied()
        .expect("Dynamic<i32> node mounted");
    let child_type = dynamic_child_type(rt, node_id);
    let leaf = lc.get();
    let leaf_resident_type = leaf.and_then(|id| {
        let arena_ref = rt.arena();
        arena_ref.get(id).map(|w| w.type_name())
    });
    let leaf_reachable = leaf
        .map(|id| reachable_from(rt, root_id, id))
        .unwrap_or(false);
    (
        Recorded {
            initial_cx_present: ip.get(),
            initial_cx_borrowable: ib.get(),
            rebuild_cx_present: rp.get(),
            rebuild_cx_borrowable: rb.get(),
            leaf_id: leaf,
        },
        child_type,
        leaf_resident_type,
        leaf_reachable,
        foreign_count,
    )
}

fn assert_rebuild_contract(
    rec: &Recorded,
    child_type: Option<&'static str>,
    leaf_resident_type: Option<&'static str>,
    leaf_reachable: bool,
) {
    // (3) INITIAL-mint caveat-3 characterization: the realize hook ran with the
    //     ambient handle PRESENT (the funnel scope nest) but NOT borrowable
    //     (the funnel caller's live guard — the §10.2 in-funnel bridge).
    //     `p7-3-04b`/`p7-3-06a` may deliberately reconcile the not-borrowable
    //     arm when the funnel borrow is re-scoped (reconcile in-commit).
    assert!(
        rec.initial_cx_present,
        "INITIAL mint: the ambient build-arena scope must be live inside the \
         insert_dyn funnel (insert_dyn_scoped installs it)"
    );
    assert!(
        !rec.initial_cx_borrowable,
        "INITIAL mint (caveat-3 pin): the ambient handle is NOT borrowable under \
         the funnel caller's live RefCell guard — if this flipped, the funnel \
         borrow was re-scoped (p7-3-04b/06a work); reconcile this pin in the \
         same commit"
    );

    // (1) REBUILD path: the build closure ran under a PRESENT + BORROWABLE
    //     ambient cx — i.e. `build_child` sourced `current_build_arena()` and
    //     held NO RefMut across `(self.build)(key)`.
    assert!(
        rec.rebuild_cx_present,
        "REBUILD: the build closure must observe current_build_arena() = Some — \
         dispatch_rebuild's build-arena 5th sibling installs this window's arena"
    );
    assert!(
        rec.rebuild_cx_borrowable,
        "REBUILD (the p7-3-05a re-home): the ambient handle must be BORROWABLE \
         inside the build closure — build_child must hold NO RefMut across \
         (self.build)(key) (ADR §7.2 drain-to-local). A held guard (the pre-\
         re-home `&mut *ctx.rt().arena_mut()` shape) re-REDs this"
    );

    // The swap itself must have landed off the LIVE arena (band-aid-immune).
    assert_eq!(
        child_type,
        Some("LeafHost05a"),
        "the Dynamic's live-arena child must have swapped Container -> LeafHost05a"
    );

    // The ambient-model leaf minted INSIDE the closure must be resident in the
    // window's arena and reachable from the root.
    assert!(
        rec.leaf_id.is_some(),
        "the rebuild closure must have minted the ProbeLeaf05a through the \
         ambient cx"
    );
    assert_eq!(
        leaf_resident_type,
        Some("ProbeLeaf05a"),
        "the cx-minted leaf must be resident in THIS window's arena under its \
         recorded id"
    );
    assert!(
        leaf_reachable,
        "the cx-minted leaf must be reachable from the root via the live \
         children() walk (host -> leaf)"
    );
}

#[test]
fn rebuild_build_closure_runs_borrow_free_under_ambient_cx() {
    let (rec, child_type, leaf_resident_type, leaf_reachable, _foreign) =
        on_main(|| drive_swap(None));
    assert_rebuild_contract(&rec, child_type, leaf_resident_type, leaf_reachable);
}

#[test]
fn rebuild_mints_into_own_window_arena_not_foreign_scope() {
    let (rec, child_type, leaf_resident_type, leaf_reachable, foreign_count) = on_main(|| {
        let foreign: Rc<RefCell<WidgetArena>> = Rc::new(RefCell::new(WidgetArena::new()));
        drive_swap(Some(foreign))
    });
    // The full re-home contract must hold IDENTICALLY under a foreign scope…
    assert_rebuild_contract(&rec, child_type, leaf_resident_type, leaf_reachable);
    // …and the foreign arena must have received NOTHING: `dispatch_rebuild`
    // pushes THIS window's arena as the innermost handle, so the swap's whole
    // subtree (host + cx-minted leaf) lands in the window arena. Reverting the
    // 5th sibling makes `current_build_arena()` resolve to the foreign scope —
    // the subtree lands there and this (plus the residency asserts above)
    // re-REDs.
    assert_eq!(
        foreign_count, 0,
        "a deliberately-installed FOREIGN build-arena scope must receive no \
         widgets from the rebuild — dispatch_rebuild's own innermost handle wins"
    );
}
