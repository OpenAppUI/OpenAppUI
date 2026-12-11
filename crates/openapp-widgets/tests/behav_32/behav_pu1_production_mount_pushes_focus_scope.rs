//! ╔══════════════════════════════════════════════════════════════════════╗
//! ║ INTENTIONAL RED — DO NOT "FIX", DELETE, #[ignore], OR WEAKEN.         ║
//! ╚══════════════════════════════════════════════════════════════════════╝
//!
//! **EXPECTED TO FAIL until popup-unification `PU-1`.**
//!
//! Popup-unification entry **PU-1** — the production popup-mount route
//! `EventCtx::mount_popup` must establish a FocusManager focus scope
//! (`focus_mut().push_scope(popup_widget_id)`) when it mounts a popup, so
//! the popup content receives (and traps) focus per ARCHITECTURE.md §3.11
//! ("Focus integration": *"Popup content receives focus on push; on
//! dismiss the prior scope's focus is restored."*). Today it does NOT —
//! this witness pins that gap.
//!
//! # The band-aid-immune observable
//!
//! The genuine spec-mandated downstream effect is the **live
//! `FocusManager` scope-stack state**, read through the PUBLIC accessors:
//!
//! - `runtime.focus()` — `pub fn focus(&self) -> &FocusManager`
//!   (`crates/openapp-widget/src/runtime.rs:2392`).
//! - `.scope_stack_depth()` — `#[doc(hidden)] pub fn scope_stack_depth(&self)
//!   -> usize` (`crates/openapp-widget/src/focus.rs:394`).
//! - `.has_active_scope()` — `pub fn has_active_scope(&self) -> bool`
//!   (`crates/openapp-widget/src/focus.rs:366`).
//!
//! The witness drives a REAL `openapp_widgets::Combobox` mounted as the
//! runtime root and opens it via a genuine three-phase primary click
//! (`MouseMove` -> `MouseDown` -> `MouseUp`) on the input field. The
//! MouseDown arm of `Combobox::handle`
//! (`crates/openapp-widgets/src/combobox.rs:1263-1268`) flips its own
//! `is_open` and calls `ctx.mount_popup(self.build_dropdown_popup())`;
//! `Runtime::dispatch_event` then DRAINS the production popup-mount queue
//! (`crates/openapp-widget/src/runtime.rs:6575-6588`), running the
//! hand-rolled mount closure. We assert:
//!
//! ```ignore
//! assert_eq!(runtime.focus().scope_stack_depth(), 1); // 0 -> 1
//! assert!(runtime.focus().has_active_scope());
//! ```
//!
//! This asserts the **genuine FocusManager scope-stack state**, NOT a
//! return value / trace / `NextWake` proxy. The ONLY way to green it is
//! for the production mount to actually call
//! `focus_mut().push_scope(popup_widget_id)`.
//!
//! # Why this cannot false-green on the popup stack alone
//!
//! The production mount ALREADY advances `runtime.popup_stack_depth()`
//! `0 -> 1` today (verified GREEN by the sibling behavioral witness
//! `crates/openapp-widgets/tests/v23_p4_13_fix2_toolbar_overflow_popup_real_content.rs:258-266`
//! and `behav_p62_dropdown_open_mounts_popup.rs`). So this witness pins a
//! DIFFERENT observable — the FOCUS scope stack — which the mount does NOT
//! touch. A `popup_stack_depth() == 1` pre-assert is included ONLY to
//! prove the production route genuinely ran (isolating a right-reason RED
//! at the focus-scope line from a setup failure where nothing mounted at
//! all). The load-bearing assertion is `scope_stack_depth() == 1`.
//!
//! # Gap (re-derived on this tree — origin/main 42b1524c4 / HEAD)
//!
//! The production mount route `EventCtx::mount_popup`
//! (`crates/openapp-widget/src/event.rs:266-326`) queues a
//! `PopupMountClosure` whose body (`event.rs:279-325`) does:
//!   - `arena_mut().insert_dyn(popup_box)` (event.rs:299),
//!   - low-level `rt.push_popup(popup_widget_id, policy, None, on_dismiss)`
//!     (event.rs:305-312),
//!   - optional `bind_popup_dismiss_signal` (event.rs:317-319),
//!   - `with_dirty_bits(..).mark_paint()` (event.rs:322-323),
//!
//! and **NOTHING ELSE** — NO `FocusManager::push_scope`, NO prior-focus
//! snapshot (verified: `grep -n 'push_scope\|focus\|scope'
//! crates/openapp-widget/src/event.rs` finds only the unrelated
//! `request_focus` machinery). All real popups (Combobox open arm
//! `combobox.rs:1263-1268`, Dropdown, Menu, ContextMenu, DatePicker
//! `date_picker.rs:425`, Toolbar-overflow, Breadcrumb `breadcrumb.rs:809`)
//! route through `ctx.mount_popup` -> this closure -> NO focus scope. The
//! ONLY code that pushes a popup focus scope is the TEST-SUPPORT hook
//! `Popup::__p4_3_mount` (`crates/openapp-widget/src/popup.rs:536-546`; the
//! `push_scope` is at `popup.rs:546`), and no §3.11 test drives the
//! production route
//! (`fuzz_s3_11_focus_scope_balance.rs` pins the `__p4_3_mount` hook, not
//! `mount_popup`). So after a REAL Combobox opens through the production
//! route, `runtime.focus().scope_stack_depth()` stays `0`.
//!
//! # Why RED right now
//!
//! The three-phase click mounts the Combobox popup (popup_stack_depth
//! `0 -> 1`), but the production mount closure never calls `push_scope`,
//! so `runtime.focus().scope_stack_depth()` is still `0` and
//! `runtime.focus().has_active_scope()` is still `false`. Both final
//! assertions fail at the genuine downstream observable — NOT a compile /
//! setup / proxy error.
//!
//! # Planned green (PU-1) + AP#18 revert-replay (load-bearing)
//!
//! PU-1 adds a first-class `Runtime::push_popup<W: Widget>(&mut self,
//! popup: Popup<W>) -> PopupId` wrapper that snapshots prior focus,
//! inserts the popup, and calls `self.focus_mut().push_scope(
//! popup_widget_id)`; the `EventCtx::mount_popup` drain closure body
//! collapses to a single call to that wrapper (deleting the hand-rolled
//! duplicate at `event.rs:279-325`). Once that lands, the drained wrapper
//! runs `push_scope`, so `scope_stack_depth()` transitions `0 -> 1` and
//! this witness GREENS.
//!
//! AP#18: reverting the `focus_mut().push_scope(popup_widget_id)` call in
//! the wrapper leaves `scope_stack_depth() == 0` -> this witness re-REDs.
//! It cannot be band-aided by the popup-stack machinery: the popup stack
//! is a DIFFERENT field (`Runtime::popup_stack`) from the focus-scope
//! stack (`FocusManager::scope_stack`); advancing one does not touch the
//! other.
//!
//! # DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken /
//! invert its assertions. Flip it GREEN ONLY by landing the real
//! production wiring the `PU-1` card specifies.
//!
//! # Registry
//!
//! docs/build/popup-unification/INDEX.md

#![forbid(unsafe_code)]
// `Signal<T>` derives `Copy`, so the explicit `.clone()` on the text /
// options handles below is technically redundant — but this crate's
// existing full-runtime witnesses keep the explicit clone for
// move-into-widget readability (see
// `v23_p4_13_fix2_toolbar_overflow_popup_real_content.rs:71-76`).
#![allow(clippy::clone_on_copy)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;

use openapp_geo::{Point, Size};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_widget::{Runtime, Widget};
use openapp_widgets::Combobox;

use std::num::NonZeroU64;
use std::sync::{Mutex, OnceLock};

/// Per-test fresh `WindowId` counter — mirrors the
/// `v23_p4_13_fix2_toolbar_overflow_popup_real_content.rs::fresh_window_id`
/// shape so this test's per-window `Runtime` is independent of any other
/// test's parallel-run `Runtime`.
fn fresh_window_id() -> WindowId {
    static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
    let m = COUNTER.get_or_init(|| Mutex::new(9200));
    let mut g = m.lock().expect("counter mutex poisoned");
    let v = *g;
    *g = v.wrapping_add(1);
    WindowId::from_raw(NonZeroU64::new(v.max(1)).expect("non-zero id"))
}

// SEAM-TEST-TAXONOMY: entry=PU-1; kind=behavioral-ship-gate(band-aid-immune);
//   mechanism=production EventCtx::mount_popup drain must push a FocusManager
//   focus scope (focus_mut().push_scope(popup_widget_id)) when it mounts a
//   popup. Driver = a REAL Combobox opened via a three-phase primary click
//   through Runtime::dispatch_event (the production route). Observable =
//   runtime.focus().scope_stack_depth() 0->1 + has_active_scope()==true (the
//   genuine FocusManager scope-stack state, NOT a return value / trace).
//   AP#18: reverting the wrapper's focus_mut().push_scope call leaves
//   scope_stack_depth()==0 => re-RED. Cannot false-green on the popup stack:
//   the mount already advances popup_stack_depth() 0->1 today, and that is a
//   DIFFERENT field from FocusManager::scope_stack.
#[test]
fn production_combobox_open_pushes_a_focus_scope() {
    on_main(|| {
        // Card CB-combobox-embed-textfield: the combobox dropdown now embeds a
        // real search `TextField` that allocates its live `Caret` from the
        // text-model registry at `insert_dyn` (`register_text_model`) when the
        // dropdown mounts — so the factory MUST be installed before the open.
        openapp_text::caret::install_default_text_model_registry_factory();
        // ── Build a real Combobox over caller-owned signals (the exact
        //    `Combobox::new(text).options(options)` idiom the shipped
        //    `combobox_allow_freeform.rs:75` / `:98` tests use). Options
        //    need not be non-empty for the MOUNT: the open arm flips
        //    `is_open` and mounts the popup regardless.
        let text: Signal<String> = Signal::new(String::new());
        let options: Signal<Vec<String>> = Signal::new(vec![
            String::from("Alpha"),
            String::from("Bravo"),
            String::from("Charlie"),
        ]);
        let combo = Combobox::new(text.clone())
            .options(options.clone())
            .option_label(|s: &String| s.clone());

        // ── Mount the Combobox as the runtime root (the radio_group /
        //    V-23 mount idiom: Runtime::new + arena_mut().insert_dyn +
        //    set_root + layout + paint).
        let mut runtime = Runtime::new(fresh_window_id());
        let combo_box: Box<dyn Widget> = Box::new(combo);
        let (combo_id, _h) = runtime.insert_dyn_scoped(combo_box);
        runtime.set_root(combo_id);

        let viewport = Size {
            width: 320.0,
            height: 160.0,
        };
        runtime.layout(viewport);

        // ── Paint one frame so `Combobox::paint` populates its
        //    `input_bounds` sidecar (`combobox.rs:1148`) — the MouseDown
        //    open arm gates on `input_bounds.contains(pos)`
        //    (`combobox.rs:1245-1246`), so the input rect must be resolved
        //    before the click can open the dropdown. Real Skia surface,
        //    mirroring `v23_p4_13_fix2_..._real_content.rs:309-321`.
        let info = skia_safe::ImageInfo::new_n32_premul(
            (viewport.width as i32, viewport.height as i32),
            None,
        );
        let mut surface =
            skia_safe::surfaces::raster(&info, None, None).expect("PU-1 surface allocation");
        surface
            .canvas()
            .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
        let mut painter = openapp_paint::test_support::build_test_painter(surface);
        runtime.paint(&mut painter);
        let _ = openapp_paint::test_support::drain_test_painter(painter)
            .expect("PU-1 painter yields surface");

        // ── Pre-conditions: nothing on EITHER stack before the click.
        assert_eq!(
            runtime.popup_stack_depth(),
            0,
            "[PU-1 pre] no popup should be mounted before the click"
        );
        assert_eq!(
            runtime.focus().scope_stack_depth(),
            0,
            "[PU-1 pre] the FocusManager scope stack must start empty"
        );
        assert!(
            !runtime.focus().has_active_scope(),
            "[PU-1 pre] no active focus scope before the click"
        );

        // ── Three-phase primary click on the input field center. The input
        //    rect is `origin=bounds.origin, size=(bounds.width, 28)`
        //    (`combobox.rs:1141-1147`); the Combobox lays out at the root
        //    origin (0,0) with width clamped to [120,180]
        //    (`combobox.rs:1119`), so (24,14) is comfortably inside.
        let p = Point::new(24.0, 14.0);
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: p,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: p,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: p,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );

        // ── Proof the PRODUCTION route ran: the popup is really on the
        //    runtime overlay stack (`popup_stack_depth() 0 -> 1`), mounted
        //    through the `EventCtx::mount_popup` queue drained by
        //    `dispatch_event` (`runtime.rs:6575-6588`). This isolates a
        //    right-reason RED at the focus-scope assertion below from a
        //    setup failure where nothing mounted. It is GREEN today.
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "[PU-1 route-proof] the Combobox open arm MUST mount its dropdown popup on the \
             runtime overlay stack via the production EventCtx::mount_popup queue (drained by \
             dispatch_event at runtime.rs:6575-6588). If this is 0 the three-phase click never \
             reached the open arm — fix the setup, not the focus assertion below."
        );

        // ── LOAD-BEARING band-aid-immune observable (PU-1): the production
        //    mount MUST establish a FocusManager focus scope. Today the
        //    hand-rolled `mount_popup` drain closure (event.rs:279-325)
        //    never calls `push_scope`, so this is `0` -> RED. PU-1's
        //    `Runtime::push_popup` wrapper calls
        //    `focus_mut().push_scope(popup_widget_id)`, driving it to `1`.
        assert_eq!(
            runtime.focus().scope_stack_depth(),
            1,
            "[PU-1 — LOAD-BEARING] after a REAL Combobox opens through the production \
             EventCtx::mount_popup route, the FocusManager scope stack MUST advance 0 -> 1 \
             (ARCHITECTURE.md §3.11 Focus integration: 'Popup content receives focus on push'). \
             The hand-rolled mount closure at crates/openapp-widget/src/event.rs:279-325 never \
             calls focus_mut().push_scope(popup_widget_id), so this is 0. PU-1 closes the gap \
             via the Runtime::push_popup<W> wrapper. AP#18: reverting that push_scope call \
             re-REDs this line (the popup stack is a DIFFERENT field, so it cannot band-aid it). \
             got scope_stack_depth() = {}.",
            runtime.focus().scope_stack_depth()
        );

        // ── Companion hardening assert on the same live state via a second
        //    public accessor. Redundant with the depth assert by design —
        //    it pins the boolean `has_active_scope()` reader PU-2's teardown
        //    balance will also consult, so a partial fix that mutated only
        //    one reader cannot slip through.
        assert!(
            runtime.focus().has_active_scope(),
            "[PU-1 — companion] runtime.focus().has_active_scope() MUST be true once the \
             production mount pushes a focus scope for the opened Combobox popup. It is false \
             today because EventCtx::mount_popup's drain closure never calls push_scope."
        );
    });
}
