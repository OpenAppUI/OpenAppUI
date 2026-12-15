//! CONFORMANCE **GREEN SEAM** (NOT a RED witness) — ARCHITECTURE.md §3.11
//! Runtime per-window popup-stack API + dismiss semantics.
//!
//! # This is a MUTATION-RESISTANT GREEN SEAM for popup-unification **PU-6**
//!
//! `is_red = false` — this file passes on `main` **today** and is the
//! band-aid-immune GREEN gate that popup-unification **PU-6** ("delete the
//! `__p4_3_*` hook family; migrate the §3.11 corpus onto the production
//! `push_popup<W>` / `dismiss_popup` API") must keep GREEN as it re-points the
//! mount helper. The whole point of PU-6 is *production parity for free* — the
//! live route must deliver the **same** stack + dismiss semantics the
//! __test-support hook does. This seam pins those semantics so the migration
//! cannot silently regress them.
//!
//! Registry: docs/build/popup-unification/INDEX.md (entry PU-6).
//!
//! ## Band-aid-immune observables (AP#15)
//! Every assertion below reads a **real** downstream effect, never a
//! return-value / trace / `NextWake` proxy:
//!   * the live `runtime.popup_stack_depth()` (real stack length readback),
//!   * an `Rc<Cell<bool>>` **`on_dismiss` spy** that flips only when the
//!     runtime actually invokes the popup's dismiss callback,
//!   * the `EventResult` a real `runtime.dispatch_event(&UiEvent)` returns for
//!     an outside-click / Esc dispatched through the production popup-stack arm.
//!
//! ## Doc features asserted (ARCHITECTURE.md §3.11)
//!   * `set_popup_bounds(id, bounds)` — seeds the outside-click hit-test rect.
//!   * `popup_stack_depth() -> usize` — len of the per-window stack.
//!   * `dismiss_topmost_popup(reason)` — pops the stack **atomically** AND
//!     fires the dismiss callback (§3.11 L1512: "no caller-owned
//!     `visible: Signal<bool>`" round-trip — unlike `ModalDialog`).
//!   * the popup-stack dispatch arm runs and the topmost popup intercepts an
//!     outside-click MouseDown.
//!   * §3.11 L1510: an outside-click ALWAYS consumes the MouseDown (NSPopover
//!     precedent) — REGARDLESS of the dismiss policy.
//!   * §3.11 L1511: Esc **falls through** (non-blocking) when
//!     `dismiss_on_escape` is false, and is claimed when it is true.
//!
//! ## Current production wiring (post-PU-6)
//! The single `mount_popup` fixture helper below drives the first-class
//! production API: the mount arm is `Runtime::push_popup<W>` (the PU-1 wrapper
//! — consumes the built `Popup<W>` by value, does the arena `insert_dyn` +
//! `FocusManager::push_scope` + prior-focus snapshot itself, returns the
//! `PopupId`), the bounds arm is the already-public `Runtime::set_popup_bounds`,
//! and the programmatic teardown is the canonical by-id `Runtime::dismiss_popup`
//! (PU-2). The `dismiss_topmost_popup` / `dispatch_event` assertions drive the
//! genuine production dismiss path (fires `on_dismiss` + pops the stack
//! atomically) and the real `Runtime::dispatch_event` popup-stack arm.
//!
//! ## What PU-6 migrated (the migration this seam gates) — 3 call sites
//! PU-6 deleted the four `#[doc(hidden)] pub fn __p4_3_{mount,unmount,
//! set_content_bounds,is_mounted}` from popup.rs and re-pointed the mount helper
//! onto the production PU-1 / PU-2 API. The **three** call sites in the
//! `mount_popup` fixture below (marked `// PU-6 MIGRATION SITE` inline) are now:
//!   1. `let id = rt.push_popup(popup)`  (PU-1 wrapper — inserts the popup into
//!      the arena ITSELF and returns the `PopupId`; the fixture no longer
//!      pre-inserts a `popup_widget_id` or threads it in),
//!   2. `rt.set_popup_bounds(id, POPUP_RECT)`  (already public, runtime.rs:2770),
//!   3. `rt.dismiss_popup(id, PopupDismissReason::Programmatic)`  (PU-2 teardown).
//! Across that re-point, **every assertion in this file passes unchanged** —
//! that GREEN-through-migration is the deliverable this seam certifies. (The
//! `dismiss_topmost_popup` / `dispatch_event` assertions were already on the
//! production dismiss path and are byte-for-byte unaffected by the mount
//! re-point.)
//!
//! ## Mutation that flips this seam RED (AP#18-style guard)
//! This is a coverage-shaped GREEN seam (`is_red = false`), so — per the
//! WORKFLOW_PLANNING_GUIDE coverage allowance — its rigor is proven by a
//! documented mutation that MUST turn it RED. Apply ANY of these to the
//! production code and this file goes RED, proving the observables are load-
//! bearing (not a rubber stamp):
//!   * **Drop the atomic callback fire.** Delete `(entry.on_dismiss)();`
//!     (runtime.rs:2925) from `dismiss_topmost_popup`
//!     → `dismiss_topmost_popup_pops_atomically_and_fires_callback`,
//!       `outside_click_is_consumed_and_dismisses_when_policy_on`, and
//!       `escape_dismisses_when_dismiss_on_escape_true` all FAIL on the
//!       `fired.get()` spy assertion.
//!   * **Stop popping the stack.** Make `dismiss_topmost_popup` return without
//!     `stack.pop()` → the `popup_stack_depth() == 0` assertions FAIL.
//!   * **Swallow Esc unconditionally.** Make the dispatch Esc arm claim Esc
//!     even when `policy.esc == false`
//!     → `escape_falls_through_when_dismiss_on_escape_false` FAILS (result
//!       becomes `Handled` / depth drops to 0).
//!   * **Stop consuming a policy-off outside-click.** Make the outside-click
//!     arm return `Ignored` when `outside_click == false`
//!     → `outside_click_consumed_even_when_policy_off` FAILS.
//! A PU-6 migration that band-aided any of these (e.g. re-pointed the helper at
//! a stub that never fires `on_dismiss`) would re-RED this seam — that is the
//! immunity.
//!
//! ## DO NOT weaken this seam to make CI green
//! DO NOT `#[ignore]`, delete, comment out, or weaken/invert these tests. This
//! is the acceptance gate that PU-6 preserves production parity. If PU-6's
//! re-point breaks an assertion, the BUG is in the migration (the production
//! wrapper diverged from the hook's semantics), NOT in this test — fix the
//! wiring, never the seam.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::{Point, Rect, Size};
use openapp_platform::{EventResult, Key, Modifiers, MouseButton, WindowId};
use openapp_widget::{PaintCtx, Popup, PopupDismissReason, PopupId, Renderable, Runtime, Widget};

// ─── main-thread worker (crate thread-affinity convention) ─────────────
//
// The `openapp-signals` runtime `Popup`/`Runtime` sit on is main-thread-pinned
// (`assert_main_thread`), and `cargo test` runs each `#[test]` on a fresh OS
// thread. Serialize every runtime touch onto ONE long-lived worker thread so
// the pin holds — the idiom shared across the §3.11 corpus.

use openapp_test_worker::on_main;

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

fn fresh_runtime() -> Runtime {
    static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
    let id = {
        let m = COUNTER.get_or_init(|| Mutex::new(1));
        let mut g = m.lock().expect("counter mutex");
        let v = *g;
        *g = v.wrapping_add(1);
        v.max(1)
    };
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(id).expect("non-zero id"),
    ))
}

const POPUP_RECT: Rect = Rect {
    origin: Point::new(100.0, 130.0),
    size: Size {
        width: 200.0,
        height: 100.0,
    },
};

/// Mount a single popup with the given dismiss policies + a witness
/// `on_dismiss` spy. Returns the runtime, the mounted popup, its widget id, and
/// the `Rc<Cell<bool>>` spy that flips when the runtime fires the dismiss
/// callback.
///
/// **PU-6 migration seam.** This helper is the SINGLE mount fixture the whole
/// file shares; the three `// PU-6 MIGRATION SITE` lines below are the three
/// call sites PU-6 re-points onto the production `push_popup<W>` /
/// `set_popup_bounds` / `dismiss_popup` API (see the module banner "What PU-6
/// changes"). Post-migration the helper hands out a `PopupId` from
/// `rt.push_popup(popup)` instead of pre-inserting `popup_widget_id`, and every
/// downstream assertion must remain GREEN.
fn mount_popup(dismiss_outside: bool, dismiss_esc: bool) -> (Runtime, PopupId, Rc<Cell<bool>>) {
    let mut runtime = fresh_runtime();
    let (root_id, _) = runtime
        .arena_mut()
        .insert_dyn(Box::new(EmptyLeaf) as Box<dyn Widget>);
    runtime.set_root(root_id);

    let fired = Rc::new(Cell::new(false));
    let flag = fired.clone();
    let popup: Popup = Popup::new(EmptyLeaf)
        .dismiss_on_outside_click(dismiss_outside)
        .dismiss_on_escape(dismiss_esc);
    popup.dismissed().listen(move |_reason| flag.set(true));

    // PU-6 MIGRATION SITE 1: `let id = runtime.push_popup(popup)` (PU-1 wrapper —
    // consumes the built `Popup<W>` by value, does the `insert_dyn` +
    // `push_scope` + prior-focus snapshot itself, and returns the `PopupId`).
    let id = runtime.push_popup(popup, openapp_widget::OverlayOrigin::Window);
    // PU-6 MIGRATION SITE 2: `runtime.set_popup_bounds(id, POPUP_RECT)` (the
    // already-public setter that seeds the outside-click hit-test rect).
    runtime.set_popup_bounds(id, POPUP_RECT);
    (runtime, id, fired)
}

// ─── depth + set_popup_bounds ──────────────────────────────────────────

// §3.11: popup_stack_depth() reports the per-window stack length; the mount
// helper seeds the hit-test rect via set_popup_bounds. depth 0 -> 1 -> 0 across
// mount + unmount is the real stack readback (mutation-flip: stop popping in
// the teardown path and the post-unmount `== 0` assertion FAILS).
#[test]
fn popup_stack_depth_tracks_mount_and_dismiss() {
    on_main(|| {
        let (mut runtime, id, _fired) = mount_popup(true, true);
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "§3.11: depth == 1 after a single mount"
        );
        // PU-6 MIGRATION SITE 3: `runtime.dismiss_popup(id, PopupDismissReason::Programmatic)`
        // (PU-2 — the canonical by-id teardown pops the stack entry + focus scope).
        runtime.dismiss_popup(id, PopupDismissReason::Programmatic);
        assert_eq!(
            runtime.popup_stack_depth(),
            0,
            "§3.11: depth == 0 after unmount"
        );
    });
}

// ─── dismiss_topmost_popup pops atomically + fires the callback ────────

// §3.11 L1488 + L1512: dismiss_topmost_popup pops the stack AND fires the
// dismiss callback ATOMICALLY — no deferred-via-signal pop like ModalDialog.
// This drives the genuine PRODUCTION dismiss path (runtime.rs:2918); PU-2's
// `dismiss_popup(id, reason)` subsumes it and must keep the identical
// atomic-fire semantics. The `fired` spy is the band-aid-immune observable.
#[test]
fn dismiss_topmost_popup_pops_atomically_and_fires_callback() {
    on_main(|| {
        let (mut runtime, _id, fired) = mount_popup(true, true);
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "precondition: one popup mounted"
        );
        // W4: `dismissed()` is an Event — delivered at the flush, not inside the dismissal.
        openapp_signals::SignalRuntime::flush();
        assert!(!fired.get(), "precondition: callback not yet fired");

        let dismissed = runtime.dismiss_topmost_popup(PopupDismissReason::Programmatic);
        assert!(
            dismissed,
            "§3.11 L1488: dismiss_topmost_popup returns true when it dismissed a popup"
        );
        assert_eq!(
            runtime.popup_stack_depth(),
            0,
            "§3.11 L1488/L1512: the stack is popped atomically by the dismiss call"
        );
        // W4: `dismissed()` is an Event — delivered at the flush, not inside the dismissal.
        openapp_signals::SignalRuntime::flush();
        assert!(
            fired.get(),
            "§3.11 L1512: the dismiss callback fires immediately on dismissal (no \
             caller-owned visible: Signal<bool> round-trip)"
        );

        // Empty stack → false.
        assert!(
            !runtime.dismiss_topmost_popup(PopupDismissReason::Programmatic),
            "§3.11 L1488: dismiss on an empty stack returns false"
        );
    });
}

// ─── outside-click consumed + dismisses ───────────────────────────────

// §3.11 L1510: an outside-click ALWAYS consumes the MouseDown via the
// production popup-stack dispatch arm (NSPopover precedent); with the policy on
// it also dismisses. Driven through the real `Runtime::dispatch_event`.
#[test]
fn outside_click_is_consumed_and_dismisses_when_policy_on() {
    on_main(|| {
        let (mut runtime, _id, fired) = mount_popup(true, true);
        let outside = openapp_platform::input_recipe::MouseDown {
            pos: Point::new(5.0, 5.0), // well outside POPUP_RECT
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .build();
        let result = runtime.dispatch_event(&outside);
        assert_eq!(
            result,
            EventResult::Handled,
            "§3.11 L1510: the popup-stack arm consumes the outside-click MouseDown"
        );
        assert_eq!(
            runtime.popup_stack_depth(),
            0,
            "§3.11 L1510: outside-click with policy on dismisses the popup"
        );
        // W4: `dismissed()` is an Event — delivered at the flush, not inside the dismissal.
        openapp_signals::SignalRuntime::flush();
        assert!(
            fired.get(),
            "§3.11 L1512: dismiss callback fired on outside-click"
        );
    });
}

// §3.11 L1510: outside-click is consumed even when the dismiss policy is OFF
// (the popup stays open AND swallows the click — NSPopover semantics).
#[test]
fn outside_click_consumed_even_when_policy_off() {
    on_main(|| {
        let (mut runtime, _id, _fired) = mount_popup(false, true);
        let outside = openapp_platform::input_recipe::MouseDown {
            pos: Point::new(5.0, 5.0),
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .build();
        let result = runtime.dispatch_event(&outside);
        assert_eq!(
            result,
            EventResult::Handled,
            "§3.11 L1510: outside-click is consumed REGARDLESS of dismiss policy"
        );
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "§3.11 L1510: with the outside-click policy off, the popup stays open \
             but the click is still swallowed"
        );
    });
}

// ─── Esc fall-through (non-blocking) when policy off ───────────────────

// §3.11 L1511: with `dismiss_on_escape=false`, an Esc KeyDown is NOT swallowed
// by the popup arm — it falls through (popups are non-blocking, unlike
// ModalDialog which always swallows Esc). Real `dispatch_event` + real depth.
#[test]
fn escape_falls_through_when_dismiss_on_escape_false() {
    on_main(|| {
        let (mut runtime, _id, fired) = mount_popup(true, false);
        let esc = openapp_platform::input_recipe::KeyDown {
            key: Key::Escape,
            modifiers: Modifiers::default(),
            repeat: false,
        }
        .build();
        let result = runtime.dispatch_event(&esc);
        assert_ne!(
            result,
            EventResult::Handled,
            "§3.11 L1511: with dismiss_on_escape=false the popup arm does NOT \
             swallow Esc — it falls through (non-blocking)"
        );
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "§3.11 L1511: the popup stays open when its esc policy is off"
        );
        // W4: `dismissed()` is an Event — delivered at the flush, not inside the dismissal.
        openapp_signals::SignalRuntime::flush();
        assert!(
            !fired.get(),
            "§3.11 L1511: no dismiss callback fires on an Esc the popup doesn't claim"
        );
    });
}

// §3.11 L1511 (positive arm): with `dismiss_on_escape=true`, Esc IS claimed by
// the popup arm and dismisses (fires the callback).
#[test]
fn escape_dismisses_when_dismiss_on_escape_true() {
    on_main(|| {
        let (mut runtime, _id, fired) = mount_popup(true, true);
        let esc = openapp_platform::input_recipe::KeyDown {
            key: Key::Escape,
            modifiers: Modifiers::default(),
            repeat: false,
        }
        .build();
        let result = runtime.dispatch_event(&esc);
        assert_eq!(
            result,
            EventResult::Handled,
            "§3.11 L1511: with dismiss_on_escape=true the popup arm claims Esc"
        );
        assert_eq!(
            runtime.popup_stack_depth(),
            0,
            "§3.11 L1511: Esc dismisses the popup when its esc policy is on"
        );
        // W4: `dismissed()` is an Event — delivered at the flush, not inside the dismissal.
        openapp_signals::SignalRuntime::flush();
        assert!(
            fired.get(),
            "§3.11 L1512: dismiss callback fired on Esc-dismiss"
        );
    });
}
