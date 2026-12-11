//! INTENTIONAL RED — popup-unification PU-4.
//!
//! EXPECTED TO FAIL until popup-unification PU-4 (`AnchorUnmounted`
//! auto-dismiss lifecycle). Its GREEN depends on PU-2 landing first (the
//! `Runtime::dismiss_popup(id, reason)` by-id teardown that reclaims a
//! runtime-minted subtree) — PU-4 is sequenced AFTER PU-2. See
//! docs/build/popup-unification/ENTRIES.md (PU-2 / PU-4).
//!
//! # The gap this pins (origin/main 42b1524c4)
//!
//! A popup mounted through the production `EventCtx::mount_popup` route with
//! `.anchor_target(anchor_id)` stores that anchor id ONLY on the `Popup<W>`
//! widget (`crates/openapp-widget/src/popup.rs:376`), reachable at paint time
//! via `popup_anchor_target_for_overlay_paint` (popup.rs:701-704). The
//! runtime's popup-stack entry `PopupStackEntry`
//! (crates/openapp-widget/src/runtime.rs:1371-1410) records
//! id / policy / content_bounds / on_dismiss / dismiss_when_open /
//! consume_outside_click — but **no anchor field**. Nothing on the runtime
//! side ever watches the stored `anchor_target`.
//!
//! When the anchor widget is removed from the arena — `Runtime::remove_widget`
//! (runtime.rs:12101) records the intent on the deferred drop-queue, drained at
//! tick Step-1 (runtime.rs:11409-11412) → `remove_widget_now`
//! (runtime.rs:12124) walks the subtree (AX-drop, signal-unregister, Taffy-free,
//! `arena.remove`, focus-blur) — that path NEVER consults `popup_stack`. The
//! realistic trigger is a reactive `Dynamic`/`ForEach` subtree swap, which tears
//! down the old subtree via this SAME deferred `remove_widget` (runtime.rs:6885).
//! So a removed anchor leaves its popup ORPHANED: it stays on the popup stack
//! (`popup_stack_depth() == 1`), its `on_dismiss` never fires, and its
//! runtime-minted subtree stays resident in the arena — a popup lingering over a
//! dead anchor.
//!
//! # The production mechanism that greens this (PU-4, 4 sites)
//!
//!   1. `PopupDismissReason::AnchorUnmounted` variant + its `as_str()` arm
//!      `"anchor_unmounted"` (popup.rs, `#[non_exhaustive]` → additive).
//!   2. An `anchor_target: Option<WidgetId>` field on `PopupStackEntry`
//!      (runtime.rs:1371-1410).
//!   3. `EventCtx::mount_popup`'s drain (event.rs:280-324) captures
//!      `popup.anchor_target_id()` before `Box::new(popup)` and records it on the
//!      freshly-pushed stack entry via a new post-push binder
//!      `Runtime::bind_popup_anchor_target(popup_id, anchor)` (mirroring
//!      `bind_popup_dismiss_signal`, runtime.rs:2788-2800). (If PU-1's typed
//!      `push_popup<W>(Popup<W>)` wrapper lands first it reads
//!      `popup.anchor_target_id()` directly and the binder folds into the wrapper.)
//!   4. A new reconcile `Runtime::reconcile_anchor_unmounted_popups(&mut self)`
//!      called from `tick` immediately AFTER `reconcile_self_managed_popups()`
//!      (runtime.rs:11574) — i.e. after Step-1 removed the anchor this frame,
//!      after `flush_signals`, before layout/paint. It walks the popup stack and
//!      for every entry whose `anchor_target == Some(id)` with
//!      `self.arena.get(id).is_none()`, dismisses that popup by id with reason
//!      `AnchorUnmounted` via PU-2's `dismiss_popup(id, reason)` — which pops the
//!      stack entry (→ depth drops), fires `on_dismiss` (→ spy flips), and (PU-2's
//!      by-id teardown) reclaims the runtime-minted subtree (→ `arena.get(popup_id)`
//!      is `None`).
//!
//! # Why RED today (fails at the genuine downstream observable, not a
//! # compile / setup / proxy error)
//!
//! The witness drives the REAL production path — an `AnchorTrigger` whose
//! `Widget::handle` MouseDown arm calls
//! `ctx.mount_popup(Popup::new(..).anchor_target(anchor_id).on_dismiss(spy))`,
//! and `runtime.dispatch_event(MouseDown)` drains the live `mount_popup` queue
//! (runtime.rs:3030-3038) so the popup REALLY lands on the arena + popup stack.
//! It then `remove_widget(anchor_id)` + runs a REAL
//! `runtime.tick(&[], viewport, &mut MockPainter)`: Step-1 drains the drop-queue
//! (removing the anchor from the arena this frame), then the reconcile would run.
//! At HEAD no reconcile watches the anchor, so the popup stays on the stack:
//! the `popup_stack_depth() == 0` assertion fires RED (confirmed by an identical
//! scratch probe: `left: 1, right: 0`) — a downstream state assertion, NOT a
//! compile or fixture failure. The `on_dismiss` spy `Cell` stays `false` and the
//! minted popup slot stays resident, both of which the band-aid-immune final
//! state also pins.
//!
//! # Band-aid-immune observable
//!
//! Asserts GENUINE end-of-frame state read from the live runtime after the real
//! `tick`: `popup_stack_depth() == 0` (the orphaned popup is gone) AND the
//! shared `on_dismiss` spy `Cell` is `true` (the dismissal actually fired the
//! caller's callback) AND `runtime.arena().get(popup_id).is_none()` (the
//! runtime-minted subtree was reclaimed). No return value, trace, or `NextWake`
//! proxy is inspected. A band-aid cannot green all three without the genuine
//! wiring: merely popping the stack entry would not fire `on_dismiss` nor reclaim
//! the arena slot; merely firing the callback would not empty the stack; and none
//! of it happens at all unless the reconcile actually watches the stored
//! `anchor_target` against arena residency.
//!
//! # AP#18 revert-replay
//!
//! Once PU-4 lands (variant + `anchor_target` field + `bind_popup_anchor_target`
//! + `reconcile_anchor_unmounted_popups` called at Step-4a) this GREENS. Reverting
//! the `reconcile_anchor_unmounted_popups(...)` call site (or the binder that
//! records the anchor on the stack entry) re-REDs it: the stack stays at depth 1,
//! the spy `Cell` stays `false`, and the popup slot stays resident. If it does not
//! re-RED on that revert, the fix was a band-aid, not the genuine wiring.
//!
//! DO NOT delete this test and DO NOT add `#[ignore]` — it is a TRACKED
//! intentional RED. Its RED status on `main` is the executable acceptance gate
//! for PU-4, not a CI failure to be "fixed" by editing the test. It flips GREEN
//! only when the real production wiring lands.
//!
//! Registry: docs/build/popup-unification/INDEX.md.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{EventResult, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_widget::{EventCtx, PaintCtx, Popup, Renderable, Runtime, Widget};

// ─── main-thread worker (the signals runtime is main-thread-pinned) ─────────
//
// Matches the crate's thread-affinity convention (see
// behav_p63_self_managed_popup_dismiss_reclaims_arena.rs /
// seam_p4_25_popup_arena_remove_drops_stack_ref.rs): every runtime-touching
// body runs on ONE singleton worker thread so `assert_main_thread` inside the
// openapp-signals runtime is satisfied across all `#[test]` fns.

use openapp_test_worker::on_main;

fn fresh_runtime() -> Runtime {
    static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
    let id = {
        let m = COUNTER.get_or_init(|| Mutex::new(0xB44_0000));
        let mut g = m.lock().expect("counter mutex");
        let v = *g;
        *g = v.wrapping_add(1);
        v.max(1)
    };
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(id).expect("non-zero id"),
    ))
}

// ─── leaf content (anchor widget + popup body) ──────────────────────────────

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

/// A trigger that, on the first primary `MouseDown`, mounts a popup via the
/// production `EventCtx::mount_popup` queue, ANCHORED to `anchor_id` (the exact
/// directional-anchor idiom Combobox/Dropdown/Menu use) and carrying an
/// `on_dismiss` spy. The popup deliberately carries NO `dismiss_when_open`
/// binding — its lifecycle is meant to be governed by the anchor's arena
/// residency, which is precisely what PU-4 wires and this witness pins.
struct AnchorTrigger {
    popup_children: crate::popup_children::PopupChildren,
    open: openapp_signals::Signal<bool>,
    anchor_id: WidgetId,
    spy: Rc<Cell<bool>>,
    mounted: Cell<bool>,
}
impl Renderable for AnchorTrigger {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for AnchorTrigger {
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
        let anchor = self.anchor_id;
        let spy = self.spy.clone();
        self.popup_children.add(
            arena,
            openapp_widget::PopupWhen::from_popup(self.open.clone(), move || {
                let popup = Popup::new(EmptyLeaf)
                    .anchor_target(anchor)
                    .dismiss_on_outside_click(true)
                    .dismiss_on_escape(true);
                let spy = spy.clone();
                popup.dismissed().listen(move |_| spy.set(true));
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
            // Mount exactly once (idempotent across any repeat dispatch).
            if !self.mounted.replace(true) {
                self.open.set_if_changed(true);
            }
            return EventResult::Handled;
        }
        EventResult::Ignored
    }

    fn type_name(&self) -> &'static str {
        "AnchorTrigger"
    }
}

// ─── MockPainter — satisfies `tick`'s painter argument (no real surface). ───

use openapp_paint::test_support::mock::MockPainter;
const ROOT_SIZE: Size = Size {
    width: 200.0,
    height: 100.0,
};
const HIT: Point = Point::new(40.0, 30.0);

// ───────────────────────────────────────────────────────────────────────────
// PU-4 — removing a popup's anchor from the arena auto-dismisses the orphaned
//   popup on the next real tick (via the Step-4a anchor-unmount reconcile).
// ───────────────────────────────────────────────────────────────────────────

#[test]
fn anchor_unmount_auto_dismisses_orphaned_popup() {
    on_main(|| {
        let mut runtime = fresh_runtime();

        // The ANCHOR widget the popup will target. It lives in the arena with
        // its own WidgetId — the id we later remove.
        let (anchor_id, _) = runtime
            .arena_mut()
            .insert_dyn(Box::new(EmptyLeaf) as Box<dyn Widget>);

        // The trigger root. Its MouseDown handler mounts an anchored popup via
        // the production `EventCtx::mount_popup` route, with the spy callback.
        let spy = Rc::new(Cell::new(false));
        let (root_id, _) = runtime.arena_mut().insert_dyn(Box::new(AnchorTrigger {
            popup_children: Default::default(),
            open: openapp_signals::Signal::new(false),
            anchor_id,
            spy: spy.clone(),
            mounted: Cell::new(false),
        }) as Box<dyn Widget>);
        runtime.set_root(root_id);
        runtime.layout(ROOT_SIZE);

        // OPEN: dispatch the trigger MouseDown — the production mount_popup
        // queue drains inside dispatch_event, minting a fresh popup widget in
        // the arena and pushing the stack entry with the anchor_target recorded.
        assert_eq!(
            runtime.dispatch_event(&{
                openapp_platform::input_recipe::MouseDown {
                    pos: HIT,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            }),
            EventResult::Handled,
            "trigger claims the MouseDown and mounts the anchored popup"
        );
        runtime.layout(ROOT_SIZE);
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "precondition: the anchored popup is on the runtime overlay stack"
        );
        let popup_id: WidgetId = runtime
            .popup_stack_topmost_id()
            .expect("topmost popup id present after mount")
            .widget_id();
        assert!(
            runtime.arena().get(popup_id).is_some(),
            "precondition: the runtime-minted popup widget is resident in the arena"
        );
        assert!(
            runtime.arena().get(anchor_id).is_some(),
            "precondition: the anchor widget is resident before removal"
        );
        assert!(!spy.get(), "precondition: on_dismiss has not fired yet");

        // ORPHAN THE POPUP: remove the anchor widget from the arena. This is
        // the realistic trigger — a reactive Dynamic/ForEach subtree swap tears
        // the old anchor down through this SAME deferred `remove_widget` path.
        // The removal is DEFERRED; it takes effect at Step-1 of the next tick.
        runtime.remove_widget(anchor_id);

        // A REAL frame: Step-1 drains the drop-queue (removing the anchor from
        // the arena THIS frame), then — after flush_signals — the Step-4a
        // reconcile must observe the popup's now-dead anchor and auto-dismiss.
        runtime.tick(&[], ROOT_SIZE, &mut MockPainter::default());

        // Sanity: the anchor really left the arena this frame (so the RED below
        // is genuinely the "orphaned popup lingers" gap, not a deferral no-op).
        assert!(
            runtime.arena().get(anchor_id).is_none(),
            "the anchor widget was removed from the arena by the tick Step-1 drain"
        );

        // ── BAND-AID-IMMUNE end-of-frame state ──────────────────────────────

        runtime.layout(ROOT_SIZE);
        assert_eq!(
            runtime.popup_stack_depth(),
            0,
            "PU-4: the popup whose anchor was removed MUST be auto-dismissed — its \
             stack entry is gone. At HEAD nothing watches the stored anchor_target, \
             so the orphaned popup lingers over the dead anchor (depth stays 1). \
             GREENS when `reconcile_anchor_unmounted_popups` runs at tick Step-4a. \
             DO NOT #[ignore] or delete — tracked intentional RED (popup-unification \
             PU-4)."
        );
        // W4: `dismissed()` is an Event — delivered at the flush, not inside the dismissal.
        openapp_signals::SignalRuntime::flush();
        assert!(
            spy.get(),
            "PU-4: the auto-dismiss MUST fire the popup's `on_dismiss` callback (the \
             spy Cell flips true). A band-aid that merely pops the stack without \
             routing through the teardown would leave this false."
        );
        assert!(
            runtime.arena().get(popup_id).is_none(),
            "PU-4: the runtime-minted popup subtree MUST be reclaimed on auto-dismiss \
             (PU-2's by-id teardown). It is still resident in the arena -> the \
             orphaned popup's widget leaked."
        );
    });
}
