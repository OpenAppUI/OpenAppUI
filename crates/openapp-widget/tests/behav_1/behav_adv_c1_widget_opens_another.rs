//! **Adversarial conformance — Card R: widget-opens-another + deeper effect
//! cascade (cross-widget C1 reentrancy).**
//!
//! Census cell (P1): *"widget-opens-another × C1 — a handler opens/closes a
//! DIFFERENT popup/dialog from inside its own event; 3+ layer effect cascade
//! (deeper than the pinned 2-layer container cascade); assert convergence in
//! one frame, correct ordering, no cascade re-entry panic."*
//!
//! Two independent adversarial facets, each with its own documented oracle:
//!
//! ### Facet A — a WIDGET's own `handle` opens a DIFFERENT widget's modal
//! A focusable "opener" leaf writes the `open: Signal<bool>` that drives a
//! `popup_when` host elsewhere in the tree, *from inside its own event
//! dispatch*. `docs/WIDGETS.md` §"Command-driven popups" pins the contract:
//! any code that does `open.set(true)` mounts a real focus-scoped modal on
//! the frame the write is flushed + laid out. The adversarial angle is that
//! the write originates *inside a widget's `handle`* (a cross-widget C1 open),
//! not from a bare menu command. `docs/ARCHITECTURE.md` §4.2/§4.3 pins that a
//! `Signal::set` "queues invalidation for the next flush; subscribers run on
//! the next flush, **not synchronously**" — so the open is DEFERRED, never a
//! re-entrant mount mid-dispatch. Observables (band-aid-immune, real runtime
//! popup stack + focus scope):
//!   * A1 — after the opener's dispatch + ONE flush + layout, the foreign
//!     modal is mounted (`popup_stack_depth` 0→1) AND a trapping focus scope
//!     was pushed (`scope_stack_depth` 0→1). Convergence in one frame.
//!   * A2 — the mount is DEFERRED, not re-entrant: immediately after
//!     `dispatch_event` returns (before the frame's flush) NO popup is mounted;
//!     it appears only after the single post-dispatch flush+layout. No
//!     re-entrant dispatch, no double-mount, no panic.
//!   * A3 — a WIDGET handler closing a DIFFERENT modal (`open.set(false)` from
//!     inside dispatch) dismisses it in one frame and pops the scope.
//!
//! ### Facet B — a 3-layer effect cascade converges in one flush, in order
//! `docs/ARCHITECTURE.md` §4.3 flush guarantees (S4-G0 delivery, S4-G1
//! converge-before-effects-per-round, S4-G3 bounded work) pin that a single
//! `SignalRuntime::flush()` drives an acyclic effect cascade to quiescence in
//! write rounds, running each effect in dependency order, and that the
//! `FLUSH_ITER_CAP = 8` runaway guard does NOT fire for a cascade shallower
//! than the cap. A 3-effect chain
//! `sig0 → e1 → sig1 → e2 → sig2 → e3 → sig3` is deeper than the pinned
//! 2-layer container cascade yet well inside the cap. Observables:
//!   * B1 — after one `sig0` write + ONE flush, the whole chain has settled
//!     (`sig3` reflects the full 3-hop propagation). Convergence in one frame.
//!   * B2 — the effects ran in dependency order (e1 before e2 before e3),
//!     each exactly once for the single source write. Correct ordering.
//!   * B3 — a redundant flush after settling runs ZERO further effects (the
//!     cascade quiesced; `flush` is idempotent per `runtime.rs` doc). No
//!     cascade re-entry, no cap trip, no panic.
//!
//! ### Facet C — widget opens another THROUGH the deep cascade (the headline)
//! The two facets fused: an opener widget's `handle` writes a `stage` signal;
//! a 3-layer effect cascade `stage → prep → arm → open` carries the intent to
//! the `popup_when` host's `open` signal. Opening a *different* widget is thus
//! mediated by a cascade deeper than two layers, and the whole thing —
//! cascade settle + modal mount — must converge in the ONE post-dispatch
//! frame with no re-entry panic.
//!   * C1 — after the opener's dispatch + ONE flush + layout, every cascade
//!     signal has settled AND the foreign modal is mounted with its focus
//!     scope. One frame, correct order, no panic.
//!
//! All observables are read from the real `Runtime` popup stack / focus scope
//! and from `Signal::peek()` — never no-crash alone.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::{Size, WidgetId};
use openapp_platform::{EventResult, Key, Modifiers, UiEvent, WindowId};
use openapp_signals::{guarded_effect, EffectHandle, Signal, SignalRuntime};
use openapp_widget::{
    popup_when, EventCtx, PaintCtx, Renderable, Runtime, Widget, WidgetArena, WidgetHandle,
};

// ─── main-thread worker (the signals runtime is main-thread-pinned) ────────

use openapp_test_worker::on_main;

fn fresh_runtime() -> Runtime {
    static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
    let id = {
        let m = COUNTER.get_or_init(|| Mutex::new(0xC1_0000));
        let mut g = m.lock().expect("counter mutex");
        let v = *g;
        *g = v.wrapping_add(1);
        v.max(1)
    };
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(id).expect("non-zero id"),
    ))
}

const SIZE: Size = Size {
    width: 400.0,
    height: 300.0,
};

// ─── leaves + a minimal container ──────────────────────────────────────────

/// Non-focusable popup content (pointer-only picker shape).
struct EmptyLeaf;
impl Renderable for EmptyLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for EmptyLeaf {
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
        "EmptyLeaf"
    }
}

/// A focusable "opener" widget whose `handle` writes a DIFFERENT widget's
/// signal from inside its own dispatch (the cross-widget C1 shape). The
/// closure it runs on `KeyDown` is supplied by the test — it may set the
/// foreign `open` signal directly (facet A) or write a `stage` signal that
/// feeds an effect cascade (facet C).
struct Opener {
    on_key: Box<dyn Fn()>,
}
impl Renderable for Opener {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Opener {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if matches!(e, UiEvent::KeyDown { .. }) {
            // Write a DIFFERENT widget's driver signal from inside this
            // widget's own dispatch. Per ARCH §4.2 this only QUEUES the
            // invalidation — it does NOT synchronously re-enter dispatch.
            (self.on_key)();
            return EventResult::Handled;
        }
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn type_name(&self) -> &'static str {
        "Opener"
    }
}

/// Minimal multi-child structural container (mirrors the real `Container`
/// child-registration discipline so the arena parents each child).
struct Container {
    inline: Option<Vec<Box<dyn Widget>>>,
    ids: Vec<WidgetId>,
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

    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(kids) = self.inline.take() {
            for k in kids {
                let (id, _h) = arena.insert_dyn(k);
                self.ids.push(id);
            }
        }
    }
    fn type_name(&self) -> &'static str {
        "Container"
    }
}

/// Stand up a runtime rooted on a `Container` over `children`, run one layout
/// pass (so the reactive subscriptions register), and return `(runtime,
/// child_ids)`.
fn build(children: Vec<Box<dyn Widget>>) -> (Runtime, Vec<WidgetId>) {
    let mut runtime = fresh_runtime();
    let container = Container {
        inline: Some(children),
        ids: Vec::new(),
    };
    let (root_id, _) = runtime.arena_mut().insert_dyn(Box::new(container));
    runtime.set_root(root_id);
    runtime.layout(SIZE);
    let mut ids = Vec::new();
    runtime
        .arena()
        .get(root_id)
        .expect("root registered")
        .children(&mut ids);
    (runtime, ids)
}

/// One frame: flush the signal graph to quiescence, then lay out (so
/// `popup_when` observes the settled `open`).
fn frame(runtime: &mut Runtime) {
    SignalRuntime::flush();
    runtime.layout(SIZE);
}

/// Focus the opener and deliver a keystroke that runs its handler (the handler
/// writes a foreign widget's signal).
fn press_opener(runtime: &mut Runtime, opener: WidgetId) -> EventResult {
    runtime.rebuild_focus_tab_ring_for_test_support();
    runtime
        .focus_mut()
        .focus(WidgetHandle::<dyn Widget>::from_id(opener));
    assert_eq!(
        runtime.focus().focused().map(|h| h.id()),
        Some(opener),
        "precondition: the opener widget holds focus"
    );
    runtime.dispatch_event(&{
        let __w606_input_0 = "o";
        let c: &str = __w606_input_0;
        openapp_platform::input_recipe::KeyDown {
            key: Key::Character(c.to_string()),
            modifiers: Modifiers::NONE,
            repeat: false,
        }
        .build()
    })
}

// ═══════════════════════════════════════════════════════════════════════════
// Facet A — a WIDGET's own handle opens/closes a DIFFERENT widget's modal.
// ═══════════════════════════════════════════════════════════════════════════

/// A1 — a widget handler that writes a foreign `popup_when`'s `open` signal
/// mounts the modal (with its focus scope) in the ONE post-dispatch frame.
#[test]
fn widget_handler_opens_foreign_modal_converges_in_one_frame() {
    on_main(|| {
        let open = Signal::new(false);
        let open_c = open.clone();
        // Tree: [opener (focusable), popup_when host bound to `open`]. The
        // opener and the modal are DIFFERENT widgets — a cross-widget open.
        let (mut runtime, ids) = build(vec![
            Box::new(Opener {
                on_key: Box::new(move || open_c.set(true)),
            }),
            Box::new(popup_when(open.clone(), || EmptyLeaf)),
        ]);
        let opener = ids[0];

        assert_eq!(runtime.popup_stack_depth(), 0, "closed: no modal");
        assert_eq!(runtime.focus().scope_stack_depth(), 0, "closed: no scope");

        // The opener's OWN handle writes the foreign `open` signal.
        let r = press_opener(&mut runtime, opener);
        assert_eq!(r, EventResult::Handled, "the opener handled the keystroke");

        // Exactly ONE frame after the dispatch.
        frame(&mut runtime);
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "a widget handler opening a DIFFERENT widget's modal mounts it in \
             one post-dispatch frame (open.set(true) from inside dispatch)"
        );
        assert_eq!(
            runtime.focus().scope_stack_depth(),
            1,
            "the foreign modal pushed its trapping focus scope"
        );
        assert!(
            open.peek(),
            "the two-way `open` signal reads true while shown"
        );
    });
}

/// A2 — the cross-widget open is DEFERRED, never a re-entrant mount
/// mid-dispatch. Immediately after `dispatch_event` returns (before the
/// frame's flush + layout) NO modal is mounted; it appears only on the
/// single post-dispatch frame. No re-entrant dispatch, no double-mount.
#[test]
fn open_write_inside_dispatch_is_deferred_not_reentrant() {
    on_main(|| {
        let open = Signal::new(false);
        let open_c = open.clone();
        let (mut runtime, ids) = build(vec![
            Box::new(Opener {
                on_key: Box::new(move || open_c.set(true)),
            }),
            Box::new(popup_when(open.clone(), || EmptyLeaf)),
        ]);
        let opener = ids[0];

        press_opener(&mut runtime, opener);

        // IMMEDIATELY after dispatch returns — the write was only QUEUED
        // (ARCH §4.2: "subscribers run on the next flush, not synchronously").
        // No re-entrant flush/layout happened inside dispatch, so the modal is
        // NOT yet mounted.
        assert_eq!(
            runtime.popup_stack_depth(),
            0,
            "the open write is deferred: no re-entrant mount during dispatch"
        );

        // The single post-dispatch frame realizes it — and exactly once.
        frame(&mut runtime);
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "the deferred open mounts exactly one modal on the next frame"
        );

        // A further frame with `open` still true does NOT stack a second copy
        // (idempotent reconcile — no double-mount from the cross-widget write).
        frame(&mut runtime);
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "still exactly one modal — no double-mount"
        );
    });
}

/// A3 — a widget handler CLOSING a different already-open modal dismisses it
/// and pops the scope in one frame.
#[test]
fn widget_handler_closes_foreign_modal_in_one_frame() {
    on_main(|| {
        let open = Signal::new(false);
        let open_c = open.clone();
        // The opener toggles the foreign modal's `open` to FALSE on keypress.
        let (mut runtime, ids) = build(vec![
            Box::new(Opener {
                on_key: Box::new(move || open_c.set(false)),
            }),
            Box::new(popup_when(open.clone(), || EmptyLeaf)),
        ]);
        let opener = ids[0];

        // Pre-open the modal from outside (command path).
        open.set(true);
        frame(&mut runtime);
        assert_eq!(runtime.popup_stack_depth(), 1, "pre-condition: modal open");
        assert_eq!(runtime.focus().scope_stack_depth(), 1, "scope pushed");

        // The opener's own handle closes the DIFFERENT widget's modal.
        let r = press_opener(&mut runtime, opener);
        assert_eq!(r, EventResult::Handled);
        frame(&mut runtime);
        assert_eq!(
            runtime.popup_stack_depth(),
            0,
            "a widget handler closing a foreign modal dismisses it in one frame"
        );
        assert_eq!(
            runtime.focus().scope_stack_depth(),
            0,
            "the focus scope is popped on the cross-widget dismiss"
        );
        assert!(!open.peek(), "the two-way `open` reads false after dismiss");
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// Facet B — a 3-layer effect cascade converges in one flush, in order.
// ═══════════════════════════════════════════════════════════════════════════

/// Build a 3-effect chain `sig0 → e1 → sig1 → e2 → sig2 → e3 → sig3`, each
/// effect propagating `+1` and recording its run into `log` (change-guarded so
/// a settled graph does not spuriously re-dirty — the realistic write-only-on-
/// change effect shape, which makes the convergence/ordering observable clean).
/// Returns `(sig0, sig3, handles, log)`; handles must be held to keep the
/// effects alive (dropping an `EffectHandle` disposes the effect — ARCH §4.4).
#[allow(clippy::type_complexity)]
fn build_cascade() -> (
    Signal<i32>,
    Signal<i32>,
    Vec<EffectHandle>,
    Rc<RefCell<Vec<&'static str>>>,
) {
    let sig0 = Signal::new(0);
    let sig1 = Signal::new(0);
    let sig2 = Signal::new(0);
    let sig3 = Signal::new(0);
    let log: Rc<RefCell<Vec<&'static str>>> = Rc::new(RefCell::new(Vec::new()));

    // V2 signals are owning handles (no `Copy`): each effect body takes its own
    // clone of the SAME cells it reads/writes, so the cascade still runs over one
    // shared set of cells and the returned `sig0`/`sig3` are those very cells.
    let (sig0_e, sig1_e) = (sig0.clone(), sig1.clone());
    let l1 = log.clone();
    let e1 = guarded_effect(move || {
        let v = sig0_e.get() + 1;
        l1.borrow_mut().push("e1");
        // PEEK-IN-SCOPE-OK: change-guard on this effect's OWN output (`sig1`) — a `get()` here would self-subscribe the effect to its own write (feedback loop). The tracked dependency is `sig0.get()` above.
        if sig1_e.peek() != v {
            sig1_e.set(v);
        }
    });
    let (sig1_e2, sig2_e2) = (sig1.clone(), sig2.clone());
    let l2 = log.clone();
    let e2 = guarded_effect(move || {
        let v = sig1_e2.get() + 1;
        l2.borrow_mut().push("e2");
        // PEEK-IN-SCOPE-OK: change-guard on this effect's OWN output (`sig2`) — a `get()` here would self-subscribe the effect to its own write (feedback loop). The tracked dependency is `sig1.get()` above.
        if sig2_e2.peek() != v {
            sig2_e2.set(v);
        }
    });
    let (sig2_e3, sig3_e3) = (sig2.clone(), sig3.clone());
    let l3 = log.clone();
    let e3 = guarded_effect(move || {
        let v = sig2_e3.get() + 1;
        l3.borrow_mut().push("e3");
        // PEEK-IN-SCOPE-OK: change-guard on this effect's OWN output (`sig3`) — a `get()` here would self-subscribe the effect to its own write (feedback loop). The tracked dependency is `sig2.get()` above.
        if sig3_e3.peek() != v {
            sig3_e3.set(v);
        }
    });

    (sig0, sig3, vec![e1, e2, e3], log)
}

/// B1 + B2 — one `sig0` write + ONE flush settles the whole 3-layer cascade
/// (`sig3` reflects the full 3-hop propagation), and the effects ran in
/// dependency order, each exactly once for the source write.
#[test]
fn three_layer_effect_cascade_converges_and_orders_in_one_flush() {
    on_main(|| {
        let (sig0, sig3, _handles, log) = build_cascade();
        // Drain the registration-time cascade to a clean baseline.
        SignalRuntime::flush();
        assert_eq!(
            sig3.peek(),
            3,
            "baseline: registration settled 0 → +1 → +1 → +1 = 3"
        );
        log.borrow_mut().clear();

        // ADVERSARIAL: one source write, then exactly ONE flush.
        sig0.set(10);
        SignalRuntime::flush();

        // B1 — convergence in one frame: the whole 3-hop chain settled.
        assert_eq!(
            sig3.peek(),
            13,
            "a single flush drove the 3-layer cascade to quiescence \
             (10 → 11 → 12 → 13) — convergence in one frame"
        );

        // B2 — correct ordering: e1 before e2 before e3, each exactly once.
        let runs = log.borrow().clone();
        assert_eq!(
            runs,
            vec!["e1", "e2", "e3"],
            "the acyclic cascade ran each effect once, in dependency order \
             (S4-G1 converge-before-effects-per-round). Got {runs:?}"
        );
    });
}

/// B3 — after the cascade settles, a redundant flush runs ZERO further
/// effects (quiesced; `flush` idempotent) and never trips the runaway
/// `FLUSH_ITER_CAP` guard — no cascade re-entry panic.
#[test]
fn settled_cascade_redundant_flush_is_a_noop_no_cap_trip() {
    on_main(|| {
        let (sig0, sig3, _handles, log) = build_cascade();
        SignalRuntime::flush();
        sig0.set(7);
        SignalRuntime::flush();
        assert_eq!(sig3.peek(), 10, "settled 7 → 8 → 9 → 10");
        log.borrow_mut().clear();

        // A redundant flush with NO intervening write must run nothing and
        // must not panic (the cascade is 3 deep, far below FLUSH_ITER_CAP=8).
        SignalRuntime::flush();
        assert!(
            log.borrow().is_empty(),
            "a redundant flush ran effects {:?} — the cascade did not quiesce \
             (should be idempotent per runtime.rs flush doc)",
            log.borrow()
        );
        assert_eq!(sig3.peek(), 10, "no value drift on the redundant flush");
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// Facet C — a WIDGET opens ANOTHER through the deep cascade (the headline).
// ═══════════════════════════════════════════════════════════════════════════

/// C1 — an opener widget's handle writes `stage`; a 3-layer effect cascade
/// `stage → prep → arm → open` carries the intent to a DIFFERENT widget's
/// `popup_when` modal. The cascade settle AND the modal mount both converge
/// in the ONE post-dispatch frame, in order, with no re-entry panic.
#[test]
fn widget_opens_another_through_three_layer_cascade_one_frame() {
    on_main(|| {
        let stage = Signal::new(0_i32);
        let prep = Signal::new(false);
        let arm = Signal::new(false);
        let open = Signal::new(false);

        let order: Rc<RefCell<Vec<&'static str>>> = Rc::new(RefCell::new(Vec::new()));

        // Layer 1: stage>=1 ⇒ prep=true.
        // V2 signals are owning handles (no `Copy`): each closure below takes
        // its own clone of the SAME cells, so every assertion outside still
        // observes exactly what the closures write.
        let (stage_e, prep_e) = (stage.clone(), prep.clone());
        let o1 = order.clone();
        let e1 = guarded_effect(move || {
            let ready = stage_e.get() >= 1;
            // PEEK-IN-SCOPE-OK: change-guard on this effect's OWN output (`prep`) — a `get()` here would self-subscribe the effect to its own write (feedback loop). The tracked dependency is `stage.get()` above.
            if prep_e.peek() != ready {
                o1.borrow_mut().push("prep");
                prep_e.set(ready);
            }
        });
        // Layer 2: prep ⇒ arm.
        let (prep_e2, arm_e2) = (prep.clone(), arm.clone());
        let o2 = order.clone();
        let e2 = guarded_effect(move || {
            let a = prep_e2.get();
            // PEEK-IN-SCOPE-OK: change-guard on this effect's OWN output (`arm`) — a `get()` here would self-subscribe the effect to its own write (feedback loop). The tracked dependency is `prep.get()` above.
            if arm_e2.peek() != a {
                o2.borrow_mut().push("arm");
                arm_e2.set(a);
            }
        });
        // Layer 3: arm ⇒ open (opens the DIFFERENT widget's modal).
        let (arm_e3, open_e3) = (arm.clone(), open.clone());
        let o3 = order.clone();
        let e3 = guarded_effect(move || {
            let o = arm_e3.get();
            // PEEK-IN-SCOPE-OK: change-guard on this effect's OWN output (`open`) — a `get()` here would self-subscribe the effect to its own write (feedback loop). The tracked dependency is `arm.get()` above.
            if open_e3.peek() != o {
                o3.borrow_mut().push("open");
                open_e3.set(o);
            }
        });

        // Opener widget writes `stage` from inside its own dispatch.
        let stage_c = stage.clone();
        let (mut runtime, ids) = build(vec![
            Box::new(Opener {
                on_key: Box::new(move || stage_c.set(1)),
            }),
            Box::new(popup_when(open.clone(), || EmptyLeaf)),
        ]);
        let opener = ids[0];

        // Settle the registration baseline (nothing armed yet).
        frame(&mut runtime);
        assert_eq!(runtime.popup_stack_depth(), 0, "baseline: modal closed");
        assert!(!open.peek(), "baseline: open false");
        order.borrow_mut().clear();

        // The opener's OWN handle nudges `stage`; the cascade must carry it all
        // the way to the foreign modal in ONE frame.
        let r = press_opener(&mut runtime, opener);
        assert_eq!(r, EventResult::Handled);
        frame(&mut runtime);

        // C1 — the whole cascade settled AND the modal mounted, one frame.
        assert!(prep.peek(), "layer 1 settled: prep true");
        assert!(arm.peek(), "layer 2 settled: arm true");
        assert!(open.peek(), "layer 3 settled: open true");
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "the widget opened a DIFFERENT widget's modal through a 3-layer \
             effect cascade, converging in one post-dispatch frame"
        );
        assert_eq!(
            runtime.focus().scope_stack_depth(),
            1,
            "the foreign modal pushed its trapping focus scope"
        );

        // Correct ordering through the deep cascade.
        let runs = order.borrow().clone();
        assert_eq!(
            runs,
            vec!["prep", "arm", "open"],
            "the deep cascade fired in dependency order. Got {runs:?}"
        );

        // Keep the effect handles alive to the end (dropping disposes them).
        drop((e1, e2, e3));
    });
}
