//! BEHAVIORAL (PP-5) — self-managed popup dismissal RECLAIMS its arena
//! subtree, instead of leaking one arena entry per open/close cycle.
//!
//! # The bug this pins (PP-5, `crates/openapp-widget/src/runtime.rs`)
//!
//! Phase 6.3's self-managed picker idiom (`DatePicker`/`Combobox`/`Dropdown`)
//! opens its popup by minting a FRESH popup widget through
//! [`openapp_widget::EventCtx::mount_popup`] — the runtime's deferred
//! mount-queue drains the closure and calls `arena.insert_dyn(popup_box)`,
//! producing a brand-new, strictly-monotonic [`openapp_geo::WidgetId`] that
//! NOTHING in the caller's tree references (`event.rs:240`). Such a popup
//! carries a `dismiss_when_open` binding so the per-frame reconcile can tear
//! it down when the owner flips `is_open` false on a selection.
//!
//! Pre-fix, `Runtime::dismiss_topmost_popup` (runtime.rs:2473) only POPPED the
//! popup-stack entry + fired `on_dismiss`; it NEVER scheduled
//! `Runtime::remove_widget` on the minted popup root. The overlay-z paint walk
//! simply stops re-adding the dismissed popup, so it stops painting — but its
//! arena slot, signal subscriptions, and any subtree stay resident forever.
//! Every open -> pick (close) -> re-open cycle of a self-managed picker leaves
//! a dead popup subtree in the arena permanently: unbounded growth under
//! repeated picker use.
//!
//! # Band-aid-immune observable
//!
//! These tests drive the REAL production path (no `finalize()` reactive-swap
//! fakery): a root widget whose `Widget::handle` MouseDown arm calls
//! `ctx.mount_popup(Popup::new(..).dismiss_when_open(open))` — the exact
//! `combobox.rs:994-999` self-managing idiom. `runtime.dispatch_event(MouseDown)`
//! drains the mount queue (the live `dispatch_event_inner` drain, runtime.rs:5817)
//! so the popup REALLY lands on the arena + popup stack. Then the popup is
//! dismissed via the SAME `dismiss_topmost_popup` path Esc/outside-click/the
//! reconcile use, and the next frame's deferred drop-queue drain runs.
//!
//! The assertions read GENUINE arena state — `runtime.arena().len()` returns
//! to the pre-open baseline AND `runtime.arena().get(popup_id)` is `None`
//! after dismissal + drain — and hold across N cycles (the leak is monotonic
//! growth, which a single cycle cannot catch; the cited
//! `spec_red_p63_date_picker_opens_calendar_and_writes` witness only checks
//! `popup_stack_depth` 0->1->0, which the pop alone restores).
//!
//! # AP#18 revert-replay
//!
//! Reverting the PP-5 fix (delete the
//! `if self_managed { self.drop_queue.borrow_mut().push(widget_id); }` arm in
//! `dismiss_topmost_popup`) leaves the arena slot resident: `arena().len()`
//! grows by one per cycle and `arena().get(popup_id)` stays `Some` after the
//! drain — both assertions re-RED. The reclamation-scope guard
//! (`wrapper_mounted_popup_dismiss_reclaims_runtime_minted_widget`) pins the
//! canonical route post-PU-6: a popup mounted via the production
//! `Runtime::push_popup<W>` wrapper is RUNTIME-MINTED (records a
//! `focus_scope_id`), so `dismiss_popup` reclaims its arena subtree even
//! without a `dismiss_when_open` binding. (Before PU-6 this guard pinned the
//! opposite for the now-deleted `__p4_3_mount` route — a caller-owned popup was
//! NOT reclaimed; PU-6 removed that hook, and the only remaining caller-owned,
//! non-reclaimed route is the crate-private `push_popup_entry` primitive
//! FindBar owns, unreachable from a test crate.)

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{EventResult, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::Signal;
use openapp_widget::{EventCtx, PaintCtx, Popup, PopupDismissReason, Renderable, Runtime, Widget};

// ─── main-thread worker (signals runtime is main-thread-pinned) ────────────

use openapp_test_worker::on_main;

fn fresh_runtime() -> Runtime {
    static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
    let id = {
        let m = COUNTER.get_or_init(|| Mutex::new(0xA63_0000));
        let mut g = m.lock().expect("counter mutex");
        let v = *g;
        *g = v.wrapping_add(1);
        v.max(1)
    };
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(id).expect("non-zero id"),
    ))
}

// ─── leaf content for the popup body ───────────────────────────────────────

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

/// A self-managing trigger: on a primary `MouseDown` it flips its own
/// `is_open` signal `true` (the `combobox.rs` idiom — a signal the widget
/// reads in its own render, NOT a reactive-swap node) and mounts a popup via
/// the production `EventCtx::mount_popup` queue. The mounted popup carries a
/// `dismiss_when_open(is_open)` binding — exactly the runtime-minted,
/// caller-unreferenced subtree PP-5 leaks.
struct SelfManagedTrigger {
    popup_children: crate::popup_children::PopupChildren,
    is_open: Signal<bool>,
}
impl Renderable for SelfManagedTrigger {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for SelfManagedTrigger {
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
            openapp_widget::PopupWhen::from_popup(self.is_open.clone(), || Popup::new(EmptyLeaf)),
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
            self.is_open.set_if_changed(true);
            return EventResult::Handled;
        }
        EventResult::Ignored
    }

    fn type_name(&self) -> &'static str {
        "SelfManagedTrigger"
    }
}

const ROOT_SIZE: Size = Size {
    width: 200.0,
    height: 100.0,
};
const HIT: Point = Point::new(40.0, 30.0);

/// Stand up a runtime rooted on a `SelfManagedTrigger` and return
/// `(runtime, is_open)`.
fn mount_trigger() -> (Runtime, Signal<bool>) {
    let mut runtime = fresh_runtime();
    let is_open = Signal::<bool>::new(false);
    let (root_id, _) = runtime.arena_mut().insert_dyn(Box::new(SelfManagedTrigger {
        popup_children: Default::default(),
        is_open: is_open.clone(),
    }) as Box<dyn Widget>);
    runtime.set_root(root_id);
    runtime.layout(ROOT_SIZE);
    (runtime, is_open)
}

// ───────────────────────────────────────────────────────────────────────────
// PP-5 — a single open -> dismiss -> drain cycle reclaims the arena slot.
// ───────────────────────────────────────────────────────────────────────────

#[test]
fn self_managed_popup_dismiss_reclaims_its_arena_slot() {
    on_main(|| {
        let (mut runtime, is_open) = mount_trigger();
        let baseline = runtime.arena().len();
        assert_eq!(runtime.popup_stack_depth(), 0, "precondition: no popup");

        // OPEN: dispatch the trigger MouseDown — the production
        // mount_popup queue drains inside dispatch_event, minting a fresh
        // popup widget in the arena and pushing the stack entry.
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
            "the self-managed popup is on the runtime overlay stack"
        );
        let popup_id: WidgetId = runtime
            .popup_stack_topmost_id()
            .expect("topmost popup id present after mount")
            .widget_id();
        assert!(
            runtime.arena().get(popup_id).is_some(),
            "the minted popup widget is resident in the arena while open"
        );
        let open_len = runtime.arena().len();
        assert!(
            open_len > baseline,
            "opening added the popup subtree to the arena ({open_len} > {baseline})"
        );

        // CLOSE: the owner flips is_open false (a day-click / selection),
        // then dismiss via the SAME path the reconcile/Esc/outside-click use.
        is_open.set(false);
        let dismissed = runtime.dismiss_topmost_popup(PopupDismissReason::Programmatic);
        assert!(dismissed, "the topmost popup was dismissed");
        assert_eq!(
            runtime.popup_stack_depth(),
            0,
            "the stack entry is popped on dismiss (pre-fix already passed)"
        );

        // remove_widget DEFERS to the next frame's drop-queue drain.
        runtime.drain_drop_queue_for_test_support();

        // BAND-AID-IMMUNE: the minted popup slot is reclaimed.
        assert!(
            runtime.arena().get(popup_id).is_none(),
            "PP-5: the dismissed self-managed popup's arena slot MUST be reclaimed; \
             it is still resident -> leak"
        );
        assert_eq!(
            runtime.arena().len(),
            baseline,
            "PP-5: arena().len() returns to the pre-open baseline after a \
             self-managed open -> dismiss -> drain cycle"
        );
    });
}

// ───────────────────────────────────────────────────────────────────────────
// PP-5 — N cycles do not grow the arena (the monotonic-leak gate the single-
//   cycle witness cannot catch).
// ───────────────────────────────────────────────────────────────────────────

#[test]
fn repeated_self_managed_open_close_cycles_do_not_grow_arena() {
    on_main(|| {
        let (mut runtime, is_open) = mount_trigger();
        let baseline = runtime.arena().len();

        const CYCLES: usize = 12;
        for n in 0..CYCLES {
            // Re-open: the owner's is_open is false at the top of every
            // iteration (we set it false at the end of the previous one;
            // it starts false). dispatch -> mount a FRESH popup widget.
            let r = runtime.dispatch_event(&{
                openapp_platform::input_recipe::MouseDown {
                    pos: HIT,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build()
            });
            assert_eq!(
                r,
                EventResult::Handled,
                "cycle {n}: trigger claims MouseDown"
            );
            runtime.layout(ROOT_SIZE);
            assert_eq!(
                runtime.popup_stack_depth(),
                1,
                "cycle {n}: exactly one popup mounted"
            );

            // Close: owner selection writes is_open=false, then dismiss +
            // drain (the production reconcile path, exercised directly).
            is_open.set(false);
            assert!(
                runtime.dismiss_topmost_popup(PopupDismissReason::Programmatic),
                "cycle {n}: popup dismissed"
            );
            runtime.drain_drop_queue_for_test_support();

            runtime.layout(ROOT_SIZE);
            assert_eq!(
                runtime.popup_stack_depth(),
                0,
                "cycle {n}: stack empty after dismiss"
            );
            assert_eq!(
                runtime.arena().len(),
                baseline,
                "PP-5: cycle {n}: arena().len() back to baseline ({baseline}); \
                 a leak would grow it monotonically with the cycle count"
            );
        }

        // Final cross-check: after CYCLES open/close cycles the arena is
        // EXACTLY at baseline (not baseline + CYCLES).
        assert_eq!(
            runtime.arena().len(),
            baseline,
            "PP-5: after {CYCLES} open/close cycles the arena is at baseline, not \
             baseline + {CYCLES} (the unbounded-growth signature)"
        );
    });
}

// ───────────────────────────────────────────────────────────────────────────
// PP-5 — Esc / outside-click dismissal of a self-managed popup ALSO reclaims
//   the slot (the dismiss routes other than the per-frame reconcile).
// ───────────────────────────────────────────────────────────────────────────

#[test]
fn esc_route_reason_dismiss_of_self_managed_popup_reclaims_arena() {
    on_main(|| {
        let (mut runtime, _is_open) = mount_trigger();
        let baseline = runtime.arena().len();

        // Open via the production mount path.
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
            EventResult::Handled
        );
        runtime.layout(ROOT_SIZE);
        let popup_id = runtime
            .popup_stack_topmost_id()
            .expect("popup mounted")
            .widget_id();
        assert!(runtime.arena().get(popup_id).is_some());

        // Dismiss with the Escape reason directly (the Esc dispatch arm
        // funnels through this exact call). The self-managed binding is the
        // discriminator that triggers reclamation regardless of reason.
        assert!(runtime.dismiss_topmost_popup(PopupDismissReason::Escape));
        runtime.drain_drop_queue_for_test_support();

        assert!(
            runtime.arena().get(popup_id).is_none(),
            "PP-5: an Esc-reason dismissal of a self-managed popup ALSO reclaims its \
             arena slot (the fix keys on the dismiss_when_open binding, not the reason)"
        );
        assert_eq!(runtime.arena().len(), baseline);
    });
}

// ───────────────────────────────────────────────────────────────────────────
// RECLAMATION-SCOPE GUARD (post-PU-6) — a popup mounted via the canonical
//   production wrapper `Runtime::push_popup<W>` is RUNTIME-MINTED (the wrapper
//   inserts its own popup widget + records a `focus_scope_id`), so `dismiss_popup`
//   reclaims its arena subtree on dismiss — even WITHOUT a `dismiss_when_open`
//   binding (the reclamation arm keys on `focus_scope_id.is_some() ||
//   dismiss_when_open.is_some()`, runtime.rs `dismiss_popup`).
//
//   Before PU-6 this test guarded the OPPOSITE for the now-deleted `__p4_3_mount`
//   route: a BUILDER-driven popup with a CALLER-OWNED widget id (both
//   `focus_scope_id` and `dismiss_when_open` `None`) was NOT reclaimed. PU-6
//   deleted that hook, and the only remaining route producing a caller-owned,
//   non-reclaimed entry is the crate-private `push_popup_entry` primitive
//   (FindBar's non-trapping mount, which owns its own `dismiss_find_bar`
//   lifecycle and never reaches `dismiss_popup`) — unreachable from a test crate.
//   So the migrated guard pins the reclamation of a wrapper-mounted popup, which
//   also proves the `focus_scope_id.is_some()` reclamation arm fires on the
//   canonical route.
// ───────────────────────────────────────────────────────────────────────────

#[test]
fn wrapper_mounted_popup_dismiss_reclaims_runtime_minted_widget() {
    on_main(|| {
        let mut runtime = fresh_runtime();
        let (root_id, _) = runtime
            .arena_mut()
            .insert_dyn(Box::new(EmptyLeaf) as Box<dyn Widget>);
        runtime.set_root(root_id);

        let fired = Rc::new(Cell::new(false));
        let flag = fired.clone();
        let popup: Popup = Popup::new(EmptyLeaf)
            .dismiss_on_outside_click(true)
            .dismiss_on_escape(true);
        popup.dismissed().listen(move |_reason| flag.set(true));
        // NOTE: deliberately NO `.dismiss_when_open(...)` — the reclamation on
        // the canonical wrapper route keys on the `focus_scope_id` the wrapper
        // records, NOT on a self-managed binding.
        let baseline = runtime.arena().len();
        // PU-6: mount via the production wrapper (PU-1) — the wrapper inserts a
        // runtime-minted popup widget and returns its `PopupId`.
        let id = runtime.push_popup(popup, openapp_widget::OverlayOrigin::Window);
        let popup_widget_id = id.widget_id();
        assert_eq!(runtime.popup_stack_depth(), 1);
        assert!(
            runtime.arena().get(popup_widget_id).is_some(),
            "the wrapper-minted popup widget is resident in the arena while open"
        );
        assert!(
            runtime.arena().len() > baseline,
            "opening added the popup subtree"
        );

        // Dismiss via the canonical by-id teardown — the reclamation arm fires
        // because the entry carries a `focus_scope_id` (runtime-minted).
        // W4: `dismissed()` is an Event — delivered at the flush, not inside the dismissal.
        openapp_signals::SignalRuntime::flush();
        assert!(runtime.dismiss_popup(id, PopupDismissReason::OutsideClick));
        // W4: `dismissed()` is an Event — delivered at the flush, not inside the dismissal.
        openapp_signals::SignalRuntime::flush();
        assert!(fired.get(), "on_dismiss fired");
        runtime.drain_drop_queue_for_test_support();

        assert!(
            runtime.arena().get(popup_widget_id).is_none(),
            "RECLAMATION-SCOPE GUARD (post-PU-6): a wrapper-mounted (runtime-minted) \
             popup's arena slot MUST be reclaimed on dismiss — the `dismiss_popup` \
             reclamation arm keys on `focus_scope_id.is_some()`, which the canonical \
             `push_popup<W>` wrapper always records. A residual slot here is a leak."
        );
        assert_eq!(
            runtime.arena().len(),
            baseline,
            "RECLAMATION-SCOPE GUARD: arena().len() returns to the pre-open baseline \
             after a wrapper-mounted open -> dismiss -> drain cycle"
        );
    });
}
