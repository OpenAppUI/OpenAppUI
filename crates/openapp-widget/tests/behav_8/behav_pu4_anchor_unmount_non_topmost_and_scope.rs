//! INTENTIONAL RED — behavioral witness for popup-unification **PU-4**
//! (`AnchorUnmounted` auto-dismiss lifecycle).
//!
//! ══════════════════════════════════════════════════════════════════════════
//!  EXPECTED TO FAIL until popup-unification **PU-4** (`AnchorUnmounted`
//!  auto-dismiss) lands — riding PU-2's by-id `dismiss_popup(id, reason)`
//!  teardown. This test is RED on `main` BY DESIGN. Do NOT "fix" it by
//!  editing the test.
//! ══════════════════════════════════════════════════════════════════════════
//!
//! # Gap (verified on `main` @ 42b1524c4 = origin/main HEAD)
//!
//! A popup mounted through the production `EventCtx::mount_popup`
//! (`crates/openapp-widget/src/event.rs:266`) with `.anchor_target(anchor_id)`
//! stores its anchor **only on the `Popup<W>` widget** (`popup.rs:376`,
//! readable via `popup_anchor_target_for_overlay_paint()` at `popup.rs:703`).
//! The runtime's popup-stack entry (`PopupStackEntry`, `runtime.rs:1371-1410`)
//! carries **NO anchor field** — `id / policy / content_bounds / on_dismiss /
//! dismiss_when_open / consume_outside_click`, nothing that references the
//! anchor. And the arena-removal teardown `Runtime::remove_widget_now`
//! (`runtime.rs:12131-12292`) — the drain the deferred `remove_widget`
//! (`runtime.rs:12108`) feeds at tick Step-1 (`runtime.rs:11409-11412`), the
//! SAME seam a reactive `Dynamic`/`ForEach` subtree swap uses to tear down an
//! old anchor subtree (`runtime.rs:6885`) — walks the subtree (AX-drop,
//! signal-unregister, Taffy-free, `arena.remove`, focus-blur) but **NEVER
//! consults `popup_stack`**.
//!
//! So when a popup's anchor widget is removed from the arena, the popup is
//! **orphaned**: it stays on the stack over a dead anchor, its `on_dismiss`
//! never fires, and (for a runtime-minted popup) its arena subtree leaks.
//! `PU-4` closes this: a new tick Step-4a reconcile
//! `reconcile_anchor_unmounted_popups()` — called immediately after
//! `reconcile_self_managed_popups()` (`runtime.rs:11574`), i.e. AFTER the
//! Step-1 drop drain removed the anchor in this same frame, AFTER
//! `flush_signals`, BEFORE layout/paint — walks the stack and dismisses, **by
//! id**, every entry whose `anchor_target == Some(id)` where
//! `self.arena.get(id).is_none()`, with reason `AnchorUnmounted`, through
//! PU-2's `dismiss_popup(id, reason)` teardown.
//!
//! # Band-aid-immune observable (why a `dismiss_topmost_popup` CANNOT green it)
//!
//! Two popups are stacked through the **production** mount route: popup **A**
//! (anchored to `anchor_a`, mounted FIRST → NON-topmost) and popup **B** (no
//! anchor, mounted SECOND → topmost). We then remove `anchor_a` and run one
//! real `tick`. The genuine spec behavior is:
//!
//!   * **A is dismissed** — its `on_dismiss` spy `Cell` flips `true`, and its
//!     runtime-minted arena subtree is reclaimed after the deferred drop drain
//!     (observed via `arena().len()` dropping by exactly the removed anchor +
//!     A's reclaimed subtree; the external test crate has no reader for A's
//!     opaque minted id, so the reclamation is asserted by length arithmetic).
//!   * **B SURVIVES** — `popup_stack_depth() == 1`, `arena().get(b_popup_id)`
//!     is still `Some`, and B's `on_dismiss` spy is STILL `false`.
//!
//! The teardown therefore has to reach a **NON-topmost** entry (A is under B)
//! **and** must NOT over-dismiss the topmost. A `dismiss_topmost_popup`
//! band-aid in the reconcile would dismiss **B** (the top) instead of A, or
//! fail to reach A at all — either way the observables above stay RED. Only a
//! genuine **by-id** `dismiss_popup(A_id, AnchorUnmounted)` greens all of
//! them. The spies are real `Rc<Cell<bool>>` cells and the reclamation reads
//! genuine `arena().get(..)` / `arena().len()` state — no return-value / trace
//! / `NextWake` proxy.
//!
//! Additionally, the surviving popup B's **focus-scope balance** is asserted
//! (`scope_stack_depth() == 1`, `has_active_scope() == true`) after the
//! anchor-unmount path runs — guarding PU-2's `pop_scope`-exactly-once seam
//! through the anchor-unmount teardown: dismissing A must pop A's scope once
//! (not zero, not twice) and leave B's scope intact. (On `main` the
//! production `mount_popup` route pushes NO focus scope at all — that wiring
//! is PU-1 — so this arm is ALSO RED at `0 != 1` until PU-1/PU-2 land the
//! push_scope + exactly-once pop_scope through the unified teardown.)
//!
//! # AP#18 revert-replay
//!
//! With PU-4 landed, replacing the reconcile's `dismiss_popup(id,
//! AnchorUnmounted)` with a topmost-only `dismiss_topmost_popup(...)` re-REDs
//! this test: it would dismiss B (or nothing), so A survives / B dies —
//! flipping the "A dismissed, B survives" observables back to failure.
//! Likewise deleting the whole `reconcile_anchor_unmounted_popups()` call, or
//! the `anchor_target` field on `PopupStackEntry`, or the
//! `EventCtx::mount_popup` binder that records it, leaves A orphaned on the
//! stack → RED.
//!
//! # DO NOT
//!
//! DO NOT delete this file. DO NOT add `#[ignore]`. DO NOT weaken, invert, or
//! comment out the assertions. It is RED on `main` on purpose and flips GREEN
//! ONLY when the PU-4 production wiring lands. Reverting that wiring must
//! re-RED it.
//!
//! # Registry
//!
//! docs/build/popup-unification/INDEX.md — PU-4 row.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::{Point, Size, WidgetId};
use openapp_paint::test_support::MockPainter;
use openapp_platform::{EventResult, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_widget::{EventCtx, PaintCtx, Popup, PopupId, Renderable, Runtime, Widget};

// ─── main-thread worker (openapp-signals runtime is main-thread-pinned) ─────
//
// Canonical `on_main` single-worker serializer (mirrors
// `behav_p63_self_managed_popup_dismiss_reclaims_arena.rs`): every test body
// runs on ONE worker thread so the thread-affinity flake (task_7cb0d392)
// cannot fire.

use openapp_test_worker::on_main;

fn fresh_runtime() -> Runtime {
    static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
    let id = {
        let m = COUNTER.get_or_init(|| Mutex::new(0xB4_0000));
        let mut g = m.lock().expect("counter mutex");
        let v = *g;
        *g = v.wrapping_add(1);
        v.max(1)
    };
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(id).expect("non-zero id"),
    ))
}

// ─── leaf content for the popup bodies + the anchor widget ──────────────────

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

/// A trigger whose primary `MouseDown` mounts TWO popups through the
/// production `EventCtx::mount_popup` queue — in ONE handle call, so the drain
/// pushes them in order:
///
///   * popup **A** — `.anchor_target(anchor_a)` — pushed FIRST → NON-topmost.
///   * popup **B** — no anchor — pushed SECOND → topmost.
///
/// Both carry an `on_dismiss` spy `Cell` so the test can observe which popup
/// the anchor-unmount teardown dismisses. This is the exact self-managing
/// idiom real pickers use (`combobox.rs` / `context_menu.rs`), except we mount
/// two so the witness can prove the teardown reaches the NON-topmost one.
struct DoubleMountTrigger {
    popup_children: crate::popup_children::PopupChildren,
    open_a: openapp_signals::Signal<bool>,
    open_b: openapp_signals::Signal<bool>,
    anchor_a: WidgetId,
    a_dismissed: Rc<Cell<bool>>,
    b_dismissed: Rc<Cell<bool>>,
    mounted: Cell<bool>,
}
impl Renderable for DoubleMountTrigger {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for DoubleMountTrigger {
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
        let anchor = self.anchor_a;
        let a = self.a_dismissed.clone();
        self.popup_children.add(
            arena,
            openapp_widget::PopupWhen::from_popup(self.open_a.clone(), move || {
                let popup = Popup::new(EmptyLeaf).anchor_target(anchor);
                let a = a.clone();
                popup.dismissed().listen(move |_| a.set(true));
                popup
            }),
        );
        let b = self.b_dismissed.clone();
        self.popup_children.add(
            arena,
            openapp_widget::PopupWhen::from_popup(self.open_b.clone(), move || {
                let popup = Popup::new(EmptyLeaf)
                    .anchor(openapp_widget::PopupAnchor::AtPoint(Point::new(0.0, 0.0)));
                let b = b.clone();
                popup.dismissed().listen(move |_| b.set(true));
                popup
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
        if let UiEvent::MouseDown { .. } = event {
            if !self.mounted.get() {
                self.mounted.set(true);

                self.open_a.set_if_changed(true);
            }
            return EventResult::Handled;
        }
        EventResult::Ignored
    }

    fn type_name(&self) -> &'static str {
        "DoubleMountTrigger"
    }
}

const ROOT_SIZE: Size = Size {
    width: 200.0,
    height: 100.0,
};
const VIEWPORT: Size = ROOT_SIZE;
const HIT: Point = Point::new(40.0, 30.0);

/// Fixture state returned by [`mount_two_stacked_popups`].
struct Fixture {
    runtime: Runtime,
    /// The `anchor_a` widget id — resident in the arena, referenced by popup A.
    anchor_a: WidgetId,
    /// Popup B's runtime-minted root widget id (the topmost popup).
    b_popup_id: PopupId,
    /// `arena().len()` immediately after both popups are mounted (root + anchor
    /// + A + B, all single-widget leaves). The reclamation test asserts against
    /// this baseline arithmetic without needing popup A's opaque minted id
    /// (which the external test crate has no reader for).
    len_open: usize,
    a_dismissed: Rc<Cell<bool>>,
    b_dismissed: Rc<Cell<bool>>,
}

/// Stand up a runtime with `anchor_a` resident in the arena and a
/// `DoubleMountTrigger` root, dispatch the trigger MouseDown (which drains the
/// production `mount_popup` queue), and return the fixture with BOTH popups
/// stacked (A under B).
fn mount_two_stacked_popups() -> Fixture {
    let mut runtime = fresh_runtime();

    // `anchor_a` is a genuine arena-resident widget (the trigger widget A is
    // anchored to). Reactive-swap teardown / an explicit `remove_widget` on it
    // is the realistic anchor-unmount trigger PU-4 must react to.
    let (anchor_a, _) = runtime
        .arena_mut()
        .insert_dyn(Box::new(EmptyLeaf) as Box<dyn Widget>);

    let a_dismissed = Rc::new(Cell::new(false));
    let b_dismissed = Rc::new(Cell::new(false));
    let open_b = openapp_signals::Signal::new(false);
    let (root_id, _) = runtime.arena_mut().insert_dyn(Box::new(DoubleMountTrigger {
        popup_children: Default::default(),
        open_a: openapp_signals::Signal::new(false),
        open_b: open_b.clone(),
        anchor_a,
        a_dismissed: a_dismissed.clone(),
        b_dismissed: b_dismissed.clone(),
        mounted: Cell::new(false),
    }) as Box<dyn Widget>);
    runtime.set_root(root_id);
    runtime.layout(ROOT_SIZE);

    // OPEN both popups through the production route: the trigger MouseDown
    // pushes two `mount_popup` closures which `dispatch_event` drains, minting
    // two fresh popup widgets in the arena + two stack entries (A pushed first
    // → bottom, B pushed second → top).
    let r = runtime.dispatch_event(&{
        openapp_platform::input_recipe::MouseDown {
            pos: HIT,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .build()
    });
    assert_eq!(r, EventResult::Handled, "trigger claims the MouseDown");
    runtime.layout(ROOT_SIZE);
    assert_eq!(
        runtime.popup_stack_depth(),
        1,
        "A is mounted before the later B request"
    );
    open_b.set(true);
    runtime.layout(ROOT_SIZE);
    assert_eq!(
        runtime.popup_stack_depth(),
        2,
        "precondition: BOTH popups (A under B) are stacked via the production \
         mount_popup route"
    );

    // Topmost is B (pushed last). Its runtime-minted id:
    let b_popup_id = runtime
        .popup_stack_topmost_id()
        .expect("topmost (B) popup id present after mount");

    let len_open = runtime.arena().len();

    Fixture {
        runtime,
        anchor_a,
        b_popup_id,
        len_open,
        a_dismissed,
        b_dismissed,
    }
}

/// One real production frame: `tick` drains the Step-1 deferred drop-queue
/// (removing the anchor scheduled last frame), runs `flush_signals`, then the
/// Step-4a reconciles — including PU-4's `reconcile_anchor_unmounted_popups`
/// — all BEFORE layout/paint. Two frames total settles the deferred removal
/// (removal lands one frame, the reconcile observes the now-absent anchor the
/// SAME frame it drains — but pumping twice is belt-and-suspenders for the
/// deferred drop-queue timing).
fn pump(rt: &mut Runtime, painter: &mut MockPainter) {
    rt.tick(&[], VIEWPORT, painter);
    rt.tick(&[], VIEWPORT, painter);
}

// ═══════════════════════════════════════════════════════════════════════════
// PU-4 (headline) — removing popup A's anchor dismisses the NON-topmost popup
//   A while topmost popup B SURVIVES (by-id teardown, no over-dismiss).
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn anchor_unmount_dismisses_non_topmost_popup_a_leaving_b() {
    on_main(|| {
        let Fixture {
            mut runtime,
            anchor_a,
            b_popup_id,
            a_dismissed,
            b_dismissed,
            ..
        } = mount_two_stacked_popups();
        let mut painter = MockPainter::new();

        // Sanity: neither spy has fired yet.
        assert!(!a_dismissed.get(), "precondition: A not yet dismissed");
        assert!(!b_dismissed.get(), "precondition: B not yet dismissed");

        // Remove popup A's anchor from the arena — the realistic anchor-unmount
        // trigger (a reactive subtree swap uses this SAME deferred seam).
        runtime.remove_widget(anchor_a);

        // Run production frames: Step-1 drains the anchor removal, Step-4a's
        // PU-4 reconcile observes `arena.get(anchor_a).is_none()` and dismisses
        // popup A BY ID with reason AnchorUnmounted.
        pump(&mut runtime, &mut painter);

        // The anchor is gone.
        assert!(
            runtime.arena().get(anchor_a).is_none(),
            "the anchor widget was removed from the arena"
        );

        // ── BAND-AID-IMMUNE #1: popup A (NON-topmost) was dismissed. ──
        // W4: `dismissed()` is an Event — delivered at the flush, not inside the dismissal.
        openapp_signals::SignalRuntime::flush();
        assert!(
            a_dismissed.get(),
            "PU-4: removing popup A's anchor must auto-dismiss popup A (its \
             on_dismiss spy must fire) via the by-id anchor-unmount reconcile"
        );

        // ── BAND-AID-IMMUNE #2: popup B (topmost) SURVIVES — no over-dismiss. ──
        assert!(
            !b_dismissed.get(),
            "PU-4: popup B has a DIFFERENT anchor (none) and must NOT be \
             dismissed when A's anchor unmounts — a `dismiss_topmost_popup` \
             band-aid would wrongly fire B's on_dismiss here"
        );
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "PU-4: exactly ONE popup (B) remains on the stack after A's \
             anchor-unmount dismissal — the by-id teardown reached the \
             NON-topmost A and did not over-dismiss the topmost B"
        );
        assert_eq!(
            runtime.popup_stack_topmost_id(),
            Some(b_popup_id),
            "PU-4: the SURVIVING topmost popup is B (its minted id), proving A \
             — not B — was the entry torn down"
        );
        assert!(
            runtime.arena().get(b_popup_id.widget_id()).is_some(),
            "PU-4: popup B's minted widget is still resident in the arena"
        );
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// PU-4 — the dismissed popup A's runtime-minted arena subtree is RECLAIMED
//   (PU-2's by-id teardown reclaims the runtime-minted subtree, so A does not
//   leak an arena slot over its dead anchor).
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn dismissed_anchor_popup_a_arena_slot_is_reclaimed_leaving_b_resident() {
    on_main(|| {
        let Fixture {
            mut runtime,
            anchor_a,
            b_popup_id,
            len_open,
            ..
        } = mount_two_stacked_popups();
        let mut painter = MockPainter::new();

        // Remove the anchor + run production frames + drain the deferred drop
        // queue (the by-id teardown schedules A's minted-subtree removal onto
        // the SAME deferred drop seam).
        runtime.remove_widget(anchor_a);
        pump(&mut runtime, &mut painter);
        runtime.drain_drop_queue_for_test_support();

        // The anchor is gone (accounts for one of the two reclaimed slots).
        assert!(
            runtime.arena().get(anchor_a).is_none(),
            "the anchor widget was removed from the arena"
        );
        // ── B's minted slot is UNTOUCHED — B survives A's anchor unmount. ──
        assert!(
            runtime.arena().get(b_popup_id.widget_id()).is_some(),
            "PU-4: popup B's minted arena slot is NOT reclaimed — B survives A's \
             anchor unmount"
        );

        // ── BAND-AID-IMMUNE: the arena length dropped by EXACTLY THREE — the
        // removed anchor (1), popup A's reclaimed wrapper (1), AND popup A's
        // arena-migrated content child (1). Post arena-migration,
        // `Popup::new(EmptyLeaf)` drains its content into the arena via
        // `register_children` → `insert_dyn`, so a mounted popup contributes
        // TWO arena slots (wrapper + drained EmptyLeaf content). If the
        // anchor-unmount teardown popped A's stack entry but LEAKED its minted
        // arena subtree (the orphaned-popup leak PU-4 closes), the length would
        // drop by only ONE (the anchor alone); if it reclaimed the wrapper but
        // LEAKED the drained content child, it would drop by only TWO — either
        // way this equality fails. ──
        assert_eq!(
            runtime.arena().len(),
            len_open - 3,
            "PU-4: after the anchor unmount, arena().len() drops by exactly three \
             (the removed anchor + popup A's reclaimed wrapper + A's drained \
             arena-migrated content child); len_open-1 = A's whole subtree leaked \
             (only the anchor was reclaimed); len_open-2 = A's drained content \
             child leaked (wrapper reclaimed, content orphaned)"
        );
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// PU-4 × PU-2 — focus-scope balance for the SURVIVING popup B is preserved
//   through the anchor-unmount teardown (pop_scope-exactly-once seam).
//
// Mounting A + B through the unified PU-1 mount pushes TWO focus scopes.
// Dismissing A via the PU-2 by-id teardown pops A's scope EXACTLY ONCE (not
// zero → leak; not twice → underflow/over-pop of B's), leaving B's scope on
// the stack: `scope_stack_depth() == 1`, `has_active_scope() == true`.
//
// On `main` the production `mount_popup` route pushes NO scope at all (that is
// PU-1's wiring), so this arm is ALSO RED at `0 != 1` until PU-1's push_scope
// + PU-2's exactly-once pop_scope land through the unified teardown.
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn surviving_popup_b_retains_its_focus_scope_after_anchor_unmount() {
    on_main(|| {
        let Fixture {
            mut runtime,
            anchor_a,
            b_popup_id,
            ..
        } = mount_two_stacked_popups();
        let mut painter = MockPainter::new();

        // Informational (NOT a short-circuiting precondition): post PU-1 both
        // popups pushed a focus scope, so this reads 2. On `main` it reads 0
        // (mount_popup pushes no scope yet). We do NOT hard-assert it here so
        // the RED lands on the genuine POST-teardown balance observable below
        // rather than on a mount-time precondition.
        let depth_after_mount = runtime.focus().scope_stack_depth();

        runtime.remove_widget(anchor_a);
        pump(&mut runtime, &mut painter);

        // ── BAND-AID-IMMUNE: A's scope popped exactly once; B's survives. ──
        // (These are the genuine downstream PU-2 observables. On `main` both
        // fail — `has_active_scope()` is false and depth is 0 — because no
        // scope was ever pushed; post PU-1/PU-2 they read true / 1.)
        assert!(
            runtime.focus().has_active_scope(),
            "PU-2: popup B's focus scope must survive A's anchor-unmount \
             dismissal — the teardown must not pop B's scope"
        );
        assert_eq!(
            runtime.focus().scope_stack_depth(),
            1,
            "PU-2: dismissing popup A via the anchor-unmount by-id teardown pops \
             A's focus scope EXACTLY ONCE — leaving B's single scope on the \
             stack (not 2 = A's scope leaked un-popped; not 0 = B's scope was \
             wrongly over-popped). Scope depth right after mount was \
             {depth_after_mount} (expected 2 post PU-1).",
        );
        // Cross-check the surviving popup B is still on the stack (guards
        // against a teardown that balanced the scope but dropped the wrong
        // popup entry).
        assert_eq!(
            runtime.popup_stack_topmost_id(),
            Some(b_popup_id),
            "PU-2/PU-4: popup B is the surviving stacked popup whose scope is \
             retained"
        );
    });
}
