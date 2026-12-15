//! INTENTIONAL RED — EXPECTED TO FAIL until popup-unification PU-1 (card 01) +
//! PU-2 (card 03a) land together (Wave 1 JOINT witness).
//!
//! ## Registry
//! Popup-unification RED-witness registry: docs/build/popup-unification/INDEX.md
//! Entry: PU-2 — "One canonical teardown: `Runtime::dismiss_popup(id, reason)`
//! + focus-scope balance" (docs/build/popup-unification/ENTRIES.md).
//!
//! ## What this drives — the PRODUCTION mount + canonical dismiss cycle
//! This witness mounts the popup through the REAL production route
//! (`EventCtx::mount_popup` from inside a focusable widget's `Widget::handle`,
//! driven by `Runtime::dispatch_event`'s deferred mount-queue drain) and dismisses
//! it through the ONE canonical teardown `Runtime::dismiss_topmost_popup(reason)`.
//! It touches NO `__p4_3_*` __test-support hook (re-anchored onto production per
//! Council-2 R3 — the plan's own witnesses mount via the live route by design).
//! The harness idiom is copied verbatim from the sibling
//! `behav_pu2_canonical_teardown_restores_prior_focus.rs` (DocField mounts the
//! popup on a `KeyDown`; `dispatch_event` runs the `EventCtx::mount_popup` drain).
//!
//! ## The two observables it pins (band-aid-immune, per AP#15)
//! `FocusManager::scope_stack_depth()` (crates/openapp-widget/src/focus.rs:394)
//! read straight off the LIVE runtime — the genuine focus-scope stack state, NOT
//! a return value, a trace event, or a `NextWake`/`bool` proxy — across TWO seams
//! of one mount/dismiss cycle:
//!   1. **Mount seam (greened by card 01, PU-1).** After the production
//!      `mount_popup` drain runs, `scope_stack_depth()` must be 1 — the canonical
//!      mount wrapper `Runtime::push_popup<W>` pushes the trapping focus scope.
//!   2. **Teardown seam (greened by card 03a, PU-2).** After
//!      `dismiss_topmost_popup(reason)`, `scope_stack_depth()` must return to the
//!      pre-mount depth (0) — the canonical teardown pops that scope exactly once
//!      (guarded on `entry.focus_scope_id.is_some()`).
//! The `dismiss_topmost_popup` return value is already `true` on buggy `main` (the
//! stack pop succeeds), so keying on it would give a false GREEN; this witness
//! instead reads the real `FocusManager` stack. A band-aid that only pops the
//! popup-stack entry cannot green the teardown seam: it can green ONLY by
//! ACTUALLY popping the focus scope inside the canonical teardown.
//!
//! ## Why it is RED on `main` (Wave-1 joint)
//! On `main` the production `mount_popup` drain (`event.rs:279-325`) does
//! `insert_dyn` + the low-level 4-param `push_popup` + dismiss-signal bind +
//! mark-paint — but pushes **no focus scope** (`has_active_scope()` stays `false`,
//! `scope_stack_depth()` stays `0`). So the FIRST assertion below — the mount-seam
//! `scope_stack_depth() == 1` — already fails RED at HEAD (production mount pushes
//! no scope today). That is the RIGHT reason: the witness is a JOINT gate whose
//! mount seam is greened by card 01 (`push_popup<W>` wrapper pushes the scope +
//! records `focus_scope_id` on `PopupStackEntry`) and whose teardown seam is
//! greened by card 03a (the entry-guarded `pop_scope` in the canonical teardown).
//! Once card 01 lands, the mount seam greens (`scope_stack_depth()` 0→1) and the
//! remaining RED is the teardown-scope leak card 03a closes.
//!
//! ## Production mechanism it greens on (PU-1 card 01 + PU-2 card 03a)
//! Card 01 makes the production mount push exactly one trapping focus scope and
//! record its `FocusScopeId` onto the `PopupStackEntry.focus_scope_id` field.
//! Card 03a adds `dismiss_topmost_popup` → the entry-guarded
//! `focus_mut().pop_scope(scope_id)` (guarded on `entry.focus_scope_id.is_some()`,
//! exactly once), restoring `scope_stack_depth()` to the pre-mount depth.
//! FindBar's `push_scope_non_trapping` surface (runtime.rs ~:9808) must keep its
//! non-trapping semantics through the refactor; this witness only pins the
//! trapping-scope balance a builder popup establishes on the production route.
//!
//! ## AP#18 revert-replay
//! Once cards 01+03a green this, deleting the `pop_scope` arm from
//! `dismiss_topmost_popup` (the `entry.focus_scope_id.is_some()` guarded pop)
//! re-orphans the scope: `scope_stack_depth()` stays 1 after dismiss and every
//! teardown assertion re-REDs. Reverting card 01's mount-side `push_scope` re-REDs
//! the mount-seam assertion. Either round-trip is the proof the GREEN is the
//! genuine wiring and not a coincidence.
//!
//! ## Route coverage
//! All three real dismiss routes converge on `dismiss_topmost_popup(reason)`;
//! only the `PopupDismissReason` differs. This file drives that one funnel with
//! each reason a real route supplies — `Escape` (the Esc KeyDown arm),
//! `OutsideClick` (the outside-click MouseDown arm), and `Action` (the
//! self-managed per-frame reconcile, which calls `dismiss_topmost_popup(Action)`
//! at runtime.rs:2860). The scope-pop must hold for ALL of them; the fix lives at
//! the single funnel, so pinning the funnel per-reason pins every route.
//!
//! ## DO NOT
//! DO NOT delete this file, DO NOT add `#[ignore]`, DO NOT comment it out, and
//! DO NOT weaken/invert its assertions to make CI green. Its RED status is an
//! intentional, executable acceptance gate for popup-unification PU-1/PU-2 (see
//! docs/build/WORKFLOW_PLANNING_GUIDE.md — "RED tests on `main` are the point").
//! It flips GREEN ONLY when cards 01 (mount-side scope push) and 03a (teardown
//! scope pop) land the real focus-scope balance on the production route.
//!
//! PERMITTED (pre-authorized, card-03a): when card 03a flips
//! `dismiss_topmost_popup` to `&mut self`, the two non-mut bindings
//! `let runtime = mount_one_scoped_popup();` (in the per-reason funnel helper
//! and the 12-cycle loop) MUST become `let mut runtime` — a binding-mutability
//! edit only. That edit changes ZERO assertions and does NOT count as
//! weakening this witness.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::Size;
use openapp_platform::{EventResult, Key, Modifiers, UiEvent, WindowId};
use openapp_widget::{EventCtx, PaintCtx, Popup, PopupDismissReason, Renderable, Runtime, Widget};

// ─── Singleton main-thread worker ──────────────────────────────────────────
// The `openapp-signals` runtime is main-thread-pinned (`assert_main_thread`,
// keyed to the FIRST thread that touches it). Running every `Runtime` /
// `FocusManager` touch on ONE dedicated worker keeps all signal work
// single-threaded so the thread-affinity flake (task_7cb0d392, shared across
// this crate's witnesses) cannot fire. Canonical template from
// `fuzz_s3_11_focus_scope_balance.rs` / `behav_p63_self_managed_popup_dismiss_reclaims_arena.rs`.

use openapp_test_worker::on_main;

// ─── The popup body content ────────────────────────────────────────────────

/// A minimal leaf standing in for a menu/combobox popup body.
struct PopupBody;
impl Renderable for PopupBody {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for PopupBody {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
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
        "PopupBody"
    }
}

// ─── The document field that mounts a popup via the PRODUCTION route ────────

/// A focusable document field that, on a `KeyDown`, mounts a builder popup via
/// the production `EventCtx::mount_popup` queue — the combobox/menu "open on key"
/// idiom. It flips a spy the FIRST time it mounts (so a re-entrant KeyDown does
/// not double-mount). The field is `is_focusable()` so a `KeyDown` (non-spatial)
/// routes to it without stealing focus.
struct DocField {
    popup_children: crate::popup_children::PopupChildren,
    open: openapp_signals::Signal<bool>,
    mounted: Rc<Cell<bool>>,
}
impl Renderable for DocField {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for DocField {
    fn children(&self, out: &mut Vec<openapp_geo::WidgetId>) {
        self.popup_children.children(out);
    }
    fn forget_child(&mut self, id: openapp_geo::WidgetId) {
        self.popup_children.forget(id);
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.popup_children.contribution()
    }
    fn structural_placement(
        &self,
        _: openapp_geo::LayoutDirection,
        _: &openapp_style::ComputedStyle,
        own: Size,
        _: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        self.popup_children.placement(own)
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        self.popup_children.add(
            arena,
            openapp_widget::PopupWhen::from_popup(self.open.clone(), || {
                Popup::new(PopupBody)
                    .dismiss_on_escape(true)
                    .dismiss_on_outside_click(true)
            }),
        );
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::KeyDown { .. } = event {
            if !self.mounted.get() {
                self.mounted.set(true);
                self.open.set_if_changed(true);
            }
            return EventResult::Handled;
        }
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }

    fn type_name(&self) -> &'static str {
        "DocField"
    }
}

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 100.0,
};

fn fresh_runtime() -> Runtime {
    static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
    let id = {
        let m = COUNTER.get_or_init(|| Mutex::new(0x0B02_0000));
        let mut g = m.lock().expect("counter mutex");
        let v = *g;
        *g = v.wrapping_add(1);
        v.max(1)
    };
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(id).expect("non-zero id"),
    ))
}

/// Mount a single builder popup through the PRODUCTION route so it pushes EXACTLY
/// one focus scope + one popup-stack entry, asserting the pre-mount depths were
/// both 0 and the post-mount depths are both 1. Returns the runtime with the
/// popup mounted.
///
/// The mount runs entirely through `EventCtx::mount_popup` (invoked from the
/// DocField handler) + `Runtime::dispatch_event`'s deferred mount-queue drain —
/// the exact production path PU-1 folds the scope-push into. The mount-seam
/// assertion (`scope_stack_depth() == 1`) is RED on HEAD (production mount pushes
/// no scope) and greened by card 01; the teardown seam (dismiss returns it to 0)
/// is greened by card 03a.
fn mount_one_scoped_popup() -> Runtime {
    let mut runtime = fresh_runtime();

    let mounted = Rc::new(Cell::new(false));
    let (doc_id, doc_handle) = runtime.arena_mut().insert_dyn(Box::new(DocField {
        popup_children: Default::default(),
        open: openapp_signals::Signal::new(false),
        mounted: Rc::clone(&mounted),
    }) as Box<dyn Widget>);
    runtime.set_root(doc_id);
    runtime.layout(VIEWPORT);

    // Focus the doc field so the non-spatial KeyDown routes to it.
    runtime.focus_mut().focus(doc_handle);

    // Pre-mount baseline — the pre-existing depth this teardown must restore.
    assert_eq!(
        runtime.focus().scope_stack_depth(),
        0,
        "precondition: no focus scope active before mount"
    );
    assert_eq!(
        runtime.popup_stack_depth(),
        0,
        "precondition: no popup on the stack before mount"
    );

    // ── MOUNT via the PRODUCTION route: a KeyDown routes to the focused doc
    //    field, whose handle calls `ctx.mount_popup(..)`; `dispatch_event`'s
    //    deferred mount-queue drain runs the `EventCtx::mount_popup` closure —
    //    the popup lands on the arena + popup stack. ─────────────────────────
    let r = runtime.dispatch_event(&{
        // A non-spatial, non-Left-Mouse event: it resolves to the FOCUSED widget and
        // does NOT trigger the click-to-focus auto-fallback, so the doc field keeps
        // focus through the dispatch and the production mount drain runs on its
        // handler's `ctx.mount_popup(..)` call.
        openapp_platform::input_recipe::KeyDown {
            key: Key::Character("f".to_string()),
            modifiers: Modifiers::NONE,
            repeat: false,
        }
        .build()
    });
    assert_eq!(r, EventResult::Handled, "the doc field claims the KeyDown");
    runtime.layout(VIEWPORT);
    assert!(
        mounted.get(),
        "setup: the doc field's handle mounted the popup on the KeyDown"
    );

    // Mount pushed EXACTLY one popup-stack entry (true on HEAD already).
    assert_eq!(
        runtime.popup_stack_depth(),
        1,
        "mount pushed exactly one popup-stack entry"
    );

    // MOUNT SEAM (card 01, PU-1) — the production mount MUST push exactly one
    // trapping focus scope. RED on HEAD: the production `mount_popup` drain
    // (event.rs:279-325) pushes no scope, so `scope_stack_depth()` stays 0.
    assert_eq!(
        runtime.focus().scope_stack_depth(),
        1,
        "PU-1 (card 01): the PRODUCTION mount (`EventCtx::mount_popup` drain) MUST \
         push exactly one trapping focus scope, so `scope_stack_depth()` goes 0→1. \
         origin/main leaves it at 0 — the drain (event.rs:279-325) does insert_dyn \
         + the low-level 4-param `push_popup` + dismiss-signal bind + mark-paint \
         but NO `push_scope`. Fix: the canonical `push_popup<W>` wrapper pushes the \
         scope + records `focus_scope_id` on `PopupStackEntry`."
    );

    runtime
}

/// The shared band-aid-immune assertion, parameterized on the dismiss reason a
/// given real route supplies. Every route funnels through
/// `dismiss_topmost_popup(reason)`; the scope-pop must hold for ALL of them.
fn canonical_teardown_pops_focus_scope(reason: PopupDismissReason) {
    let mut runtime = mount_one_scoped_popup();

    // Dismiss through the CANONICAL teardown funnel — the exact call the
    // Escape arm, the outside-click arm, and the per-frame reconcile all reach.
    let dismissed = runtime.dismiss_topmost_popup(reason);
    assert!(
        dismissed,
        "{reason:?}: the canonical teardown reports it dismissed the topmost popup \
         (already true on buggy main — the popup-stack pop succeeds; this bool is \
         NOT the observable under test)"
    );

    // The popup-stack entry pops on buggy main already — this is the proxy a
    // band-aid could hide behind, asserted only to localize the leak to the
    // FOCUS scope (below), not to gate on it.
    assert_eq!(
        runtime.popup_stack_depth(),
        0,
        "{reason:?}: the popup-stack entry is popped by the canonical teardown"
    );

    // TEARDOWN SEAM (card 03a, PU-2) — the LIVE FocusManager scope stack MUST
    // return to the pre-mount depth (0). Once card 01 pushes the mount-side
    // scope, this is where the teardown-leak REDs: the canonical teardown makes
    // no `pop_scope` call, orphaning the scope. RED here at the genuine
    // downstream observable is the whole point.
    assert_eq!(
        runtime.focus().scope_stack_depth(),
        0,
        "PU-2 (card 03a): after mounting a popup that pushed exactly one focus \
         scope (card 01) and dismissing it through the canonical \
         `dismiss_topmost_popup` teardown ({reason:?} route), the focus-scope \
         stack MUST return to its pre-mount depth (0). origin/main leaves it at 1 \
         — `dismiss_topmost_popup` (runtime.rs:2918) pops the popup-stack entry \
         but never calls `FocusManager::pop_scope`, so the scope leaks on every \
         dismiss route. Fix: pop the entry's focus scope in the canonical teardown \
         (guarded on `entry.focus_scope_id.is_some()`, exactly once)."
    );
    assert!(
        !runtime.focus().has_active_scope(),
        "{reason:?}: no focus scope may remain active after the canonical teardown \
         (the corroborating boolean view of the same leak)"
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// (1) Escape route — the Esc KeyDown dispatch arm funnels through
//     `dismiss_topmost_popup(PopupDismissReason::Escape)`.
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn escape_route_teardown_pops_focus_scope() {
    on_main(|| canonical_teardown_pops_focus_scope(PopupDismissReason::Escape));
}

// ═══════════════════════════════════════════════════════════════════════════
// (2) Outside-click route — the outside-click MouseDown dispatch arm funnels
//     through `dismiss_topmost_popup(PopupDismissReason::OutsideClick)`.
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn outside_click_route_teardown_pops_focus_scope() {
    on_main(|| canonical_teardown_pops_focus_scope(PopupDismissReason::OutsideClick));
}

// ═══════════════════════════════════════════════════════════════════════════
// (3) Self-managed reconcile route — the per-frame reconcile
//     (`reconcile_self_managed_popups`) funnels through
//     `dismiss_topmost_popup(PopupDismissReason::Programmatic)`
//     (renamed from `Action` by popup-unification PU-3).
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn reconcile_action_route_teardown_pops_focus_scope() {
    on_main(|| canonical_teardown_pops_focus_scope(PopupDismissReason::Programmatic));
}

// ═══════════════════════════════════════════════════════════════════════════
// (4) Balance across REPEATED mount/dismiss cycles — the scope leak is
//     monotonic, so N canonical-teardown cycles must NOT accumulate scopes.
//     A single cycle proves the leak; N proves the fix restores balance every
//     time (no residual, no double-pop underflow the other direction).
//
//     Each cycle re-mounts through the PRODUCTION route on a fresh doc-field
//     root (a fresh runtime per cycle keeps the mount driver simple: one
//     KeyDown-driven `mount_popup` drain per cycle). The balance invariant is
//     read on the LIVE FocusManager scope stack.
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn repeated_canonical_teardown_cycles_keep_scope_stack_balanced() {
    on_main(|| {
        const CYCLES: usize = 12;
        for n in 0..CYCLES {
            // Mount through the production route (asserts baseline 0 → mount 1).
            let mut runtime = mount_one_scoped_popup();
            let baseline_scope = 0;
            assert_eq!(
                runtime.focus().scope_stack_depth(),
                1,
                "cycle {n}: production mount pushed exactly one focus scope"
            );

            // Vary the reason across cycles so no single route is favored.
            let reason = match n % 3 {
                0 => PopupDismissReason::Escape,
                1 => PopupDismissReason::OutsideClick,
                _ => PopupDismissReason::Programmatic,
            };
            assert!(
                runtime.dismiss_topmost_popup(reason),
                "cycle {n}: canonical teardown dismissed the popup"
            );

            assert_eq!(
                runtime.focus().scope_stack_depth(),
                baseline_scope,
                "PU-2 (card 03a): cycle {n} ({reason:?}): the focus-scope stack must \
                 return to baseline ({baseline_scope}) after each canonical teardown; \
                 origin/main leaks one scope per cycle because `dismiss_topmost_popup` \
                 never pops the scope.",
            );

            // Corroborate no scope is active after the cycle's teardown.
            assert!(
                !runtime.focus().has_active_scope(),
                "cycle {n} ({reason:?}): no focus scope active after the canonical teardown"
            );
        }
    });
}
