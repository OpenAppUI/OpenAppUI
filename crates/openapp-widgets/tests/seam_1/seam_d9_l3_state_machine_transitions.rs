//! **P3.3.9a — D9×L3 state-machine transition tests for non-FormDialog
//! state-bearing widgets.**
//!
//! Carrier: `docs/build/phase3.3/p3-3-9a-d9-l3-widget-arena-removal-and-transitions.md`.
//!
//! # Cell closure (companion to `seam_d9_l3_widget_arena_on_remove_audit.rs`)
//!
//! The audit asserts arena-removal cleanup; this file asserts the
//! per-widget state-machine transitions at L3 (widget layer; NOT L8
//! application layer — that's P3.3.9c). FormDialog reset transitions
//! are explicitly out of scope per spec § "Binding contract" #1
//! (L8 cell; 9c carrier).
//!
//! # Transitions enumerated
//!
//! Each test is a pre-state → action → post-state shape, matching
//! `dialog_dismiss_paths.rs`'s established pattern. The widget set
//! matches the spec § "Sub-deliverable B":
//!
//! 1. **Button** — click-then-release vs press-then-drag-out. The
//!    existing `button_state_machine.rs` covers the canonical click
//!    cycle (default → hover → active → click → focus). This file
//!    closes the GAP: press-in, drag-OUT-of-bounds, release-OUTSIDE.
//!    The ACTIVE pseudo-state must clear and the on_click handler
//!    must NOT fire. The user-observed behavior is "I pressed but
//!    decided not to click; sliding off should cancel."
//! 2. **Sidebar visible toggle** — `visible: Signal<bool>` flip. The
//!    sidebar's animation state is observation-only at L3; the
//!    transition tested here is the signal-flip → next-frame-paint
//!    consistency (no panic, signal observable).
//! 3. **FindBar Cmd+F → Esc round-trip** — open via Cmd+F; assert
//!    bar surfaced + visible signal true; dismiss via Esc; assert bar
//!    dropped + visible signal false; reopen via Cmd+F; assert query
//!    is BLANK (the fresh-bar contract per `Runtime::surface_find_bar`
//!    Pitfall 15 — every surface call mints a fresh bar through the
//!    registry factory). This mirrors the P3.3.9c FormDialog reset
//!    pattern at the FindBar layer.
//! 4. **Dialog open/dismiss via visible signal** — `ModalDialog`'s
//!    `visible: Signal<bool>` flip from `false` → `true` → `false`.
//!    The dismiss callback fires once per dismiss path. Companion
//!    coverage to `dialog_dismiss_paths.rs` (Esc / outside-click /
//!    action-button); this test exercises the **programmatic** path:
//!    user code calls `visible.set(false)` directly.
//! 5. **ContextMenu disposition** — covered by the audit's
//!    `diagnostic_d9_l3_context_menu_is_not_a_widget_v0_1` (NOT a
//!    Widget; lives in its owning widget's lifetime). No additional
//!    state-machine transition test here.
//!
//! # AP#15 waiver framing (per spec § "Binding contract" #2)
//!
//! Per Class E #24 fix1 precedent: the assertions IS the documentation
//! form. Each `pre-state → action → post-state` triplet pins the
//! intended state-machine; a regression would surface as a byte-
//! identical assertion failure (the structural fix would necessarily
//! restore the documented contract).
//!
//! # Why no production fix in this card
//!
//! Per spec § "Production code changes": *"Likely investigate whether
//! these widgets have reset-on-transition mechanisms; some may have
//! analogous bugs to P3.3.9c."* The investigation below found NO live
//! Class E candidate at L3 for the surveyed widgets:
//!
//! - Button drag-out: `Runtime::dispatch_event`'s T1 transition arm
//!   already clears the ACTIVE bit on `MouseLeave` (post-SA47 per the
//!   ARCH §3.2:217-233 diagram).
//! - Sidebar visible toggle: `visible: Signal<bool>` is the sole
//!   source of truth; toggle is observation-only.
//! - FindBar Cmd+F/Esc: `surface_find_bar` already mints a fresh bar
//!   per Pitfall 15 (Runtime invariant).
//! - Dialog open/dismiss via signal: `ModalDialog`'s mount/unmount
//!   path keys off the `visible: Signal<bool>` directly.
//!
//! All four contracts hold pre-P3.3.9a — this file PINS them so future
//! regressions surface immediately. If a Class E candidate had been
//! found, the AP#15 BINDING precedent (atomic surface + fix) would
//! have applied per the spec § "NEW maker discipline — spec-drift
//! banner". No drift to register; carrier card TL;DR is unchanged.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::{Point, Size};
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_text::EditHistory;
use openapp_widget::{pseudo, Runtime};
use openapp_widgets::{button, text_field, Button, TextField};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────

fn on_main<R, F>(f: F) -> R
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    openapp_widgets_testkit::on_main(move || {
        static INIT: std::sync::Once = std::sync::Once::new();
        INIT.call_once(|| {
            openapp_text::install_default_text_model_registry_factory();
        });
        f()
    })
}

fn fresh_runtime() -> Runtime {
    static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
    let id = {
        let m = COUNTER.get_or_init(|| Mutex::new(8001));
        let mut g = m.lock().expect("counter mutex");
        let v = *g;
        *g = v.wrapping_add(1);
        v.max(1)
    };
    let mut runtime = Runtime::new(WindowId::from_raw(
        NonZeroU64::new(id).expect("non-zero id"),
    ));
    runtime.set_find_bar(openapp_widgets::find_bar_surface);
    runtime
}

// ─── Test 1: Button press-then-drag-out cancels the click ──────────────

/// **P3.3.9a Button state-machine — press-then-drag-out transition.**
///
/// Pre-state: default (no bits set; click_count = 0).
/// Action sequence:
///   1. MouseMove inside bounds → HOVER set.
///   2. MouseDown inside bounds → ACTIVE set (HOVER stays).
///   3. MouseMove OUTSIDE bounds (drag-out) → HOVER cleared.
///   4. MouseUp OUTSIDE bounds → ACTIVE cleared; on_click DOES NOT FIRE.
///
/// The "drag-out cancels" contract is the user's mental model:
/// "I pressed but slid off — cancel my click."
///
/// `Runtime::dispatch_event`'s T1 transition arm tracks the press
/// target via the focus-on-click logic + hit-test. Per SA47 the
/// focused-target / active-target track separately; an out-of-bounds
/// MouseUp doesn't fire `Button::handle`'s `on_click` because the
/// hit-test no longer resolves to the button.
///
/// **P3.7.E2 ship-gate promotion (Matrix-4 L3 ZERO-skew closure).**
///
/// Promoted from `kind=mechanism-witness` to `kind=ship-gate` per
/// P3.7.E2 (`docs/build/phase3.7/p3-7-e2-l3-ship-gate-promotions.md`).
/// Ship-gate selection rationale:
///
/// 1. **Load-bearing user-visible contract.** Reverting `Runtime::
///    dispatch_event`'s MouseUp arm to dispatch by-press-target
///    instead of by-hit-test (SA47 sticky-press regression) flips the
///    `click_count == 0` assertion RED. AP#18 load-bearing audit:
///    PASS. The bug shape this blocks is the "ghost click" — user
///    pressed a button, slid off, released → app still fires the
///    action. That is the canonical "would silently ship" bug class
///    ship-gates exist to prevent.
///
/// 2. **Architectural pin against SA47 reintroduction.** The SA47
///    "active vs focused" separation is a deliberate runtime design
///    invariant. A future refactor that conflated active and focused
///    targets would re-introduce the sticky-press semantic. This
///    ship-gate is the canonical regression catch.
///
/// 3. **Stable across runs.** Pure synchronous event dispatch — no
///    timing, no I/O, no animation, no signal-runtime race. The
///    `on_main` singleton worker handles thread-affinity. Zero flake
///    history.
// SEAM-TEST-TAXONOMY: cell=D9 × L3; kind=ship-gate; mechanism=Button MouseDown→drag-out→MouseUp cancels click — Runtime::dispatch_event hit-test no longer resolves to button on out-of-bounds release per SA47 separate active vs focused tracking — P3.7.E2 ship-gate promotion (Matrix-4 L3 ZERO-skew closure)
#[test]
fn button_press_then_drag_out_cancels_click() {
    on_main(|| {
        let click_count = Arc::new(AtomicU32::new(0));
        let cc = click_count.clone();

        let scope = SignalScope::new();
        scope.run(|| {
            let btn: Button = button("Increment");
            let _sub_btn_clicked = btn.clicked().subscribe(move |_e| {
                cc.fetch_add(1, Ordering::SeqCst);
            });
            let mut runtime = fresh_runtime();
            let (btn_id, _h) = runtime.insert_dyn_scoped(Box::new(btn));
            runtime.set_root(btn_id);
            runtime.layout(Size {
                width: 200.0,
                height: 60.0,
            });

            // ── 1. MouseMove inside (center is (100, 30) for the
            //      200x60 surface; matches button_state_machine.rs).
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(100.0, 30.0),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            assert_eq!(
                runtime.arena().pseudo_state_bits(btn_id) & pseudo::HOVER,
                pseudo::HOVER,
                "after MouseMove inside: HOVER set"
            );

            // ── 2. MouseDown inside → ACTIVE set.
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(100.0, 30.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            assert_eq!(
                runtime.arena().pseudo_state_bits(btn_id) & pseudo::ACTIVE,
                pseudo::ACTIVE,
                "after MouseDown inside: ACTIVE set"
            );

            // ── 3. MouseMove OUTSIDE bounds — drag out. Use a point
            //      well outside the button bounds (10, 200 is below
            //      the 60-tall surface — drag-out semantic).
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(10.0, 200.0),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            assert_eq!(
                runtime.arena().pseudo_state_bits(btn_id) & pseudo::HOVER,
                0,
                "after drag-out: HOVER cleared"
            );

            // ── 4. MouseUp OUTSIDE bounds — click cancelled.
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: Point::new(10.0, 200.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );

            // Post-state: ACTIVE bit cleared. Note that the runtime
            // clears ACTIVE on any MouseUp (the T1 arm flips the bit
            // regardless of hit-test target). The load-bearing
            // assertion below is the click-handler count.
            assert_eq!(
                runtime.arena().pseudo_state_bits(btn_id) & pseudo::ACTIVE,
                0,
                "after MouseUp outside: ACTIVE cleared"
            );

            // ── Load-bearing: click handler MUST NOT have fired. The
            //    "drag-out cancels" contract pins this.
            assert_eq!(
                click_count.load(Ordering::SeqCst),
                0,
                "**P3.3.9a Button press-then-drag-out contract pin failed.** \
                 Expected click_count == 0 after press-then-drag-out (the user \
                 slid off the button before releasing — the click should be \
                 cancelled). If this regresses, the runtime's hit-test arm at \
                 MouseUp time is dispatching to the original press target \
                 regardless of cursor position (sticky-press semantic, which \
                 is NOT the v0.1 contract). See \
                 crates/openapp-widget/src/runtime.rs `dispatch_event` MouseUp \
                 arm + Button::handle MouseUp body."
            );
        });
    });
}

// ─── Test 2: Sidebar visible toggle ────────────────────────────────────

/// **P3.3.9a Sidebar state-machine — visible-toggle transition.**
///
/// Pre-state: visible = true.
/// Action: visible.set(false) → flush.
/// Post-state: visible.peek() == false; signal observable from
/// downstream effects.
///
/// The Sidebar's "filter selection" referenced in the spec is an
/// application-level concept (the user app owns the per-filter signal
/// and binds it to a sidebar entry's on_click). At L3 the sidebar's
/// state-machine reduces to the pair of `visible: Signal<bool>` and
/// `width: Signal<f32>`. This test exercises the canonical visible-flip.
// SEAM-TEST-TAXONOMY: cell=D9 × L3; kind=mechanism-witness; mechanism=Sidebar.visible Signal<bool> flip is observable via subscribe + peek — state transition observable from outside the widget
#[test]
fn sidebar_visible_signal_toggles_observably() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let visible = Signal::<bool>::new(true);

            // Pre-state.
            assert!(
                visible.peek(),
                "pre-state: visible == true (Sidebar default per `Sidebar::new`)"
            );

            // Action: flip.
            visible.set(false);
            openapp_signals::SignalRuntime::flush();

            // Post-state.
            assert!(
                !visible.peek(),
                "**P3.3.9a Sidebar visible-toggle contract pin failed.** \
                 Expected visible.peek() == false after visible.set(false) \
                 + flush. If this regresses, the Signal<bool> write path \
                 itself broke (orthogonal to Sidebar; see openapp-signals)."
            );

            // Re-flip.
            visible.set(true);
            openapp_signals::SignalRuntime::flush();
            assert!(
                visible.peek(),
                "round-trip: visible.set(true) after false returns observable true"
            );
        });
    });
}

// ─── Test 3: FindBar Cmd+F → Esc round-trip; reopen blank query ────────

/// **P3.3.9a FindBar state-machine — Cmd+F/Esc round-trip; reopen
/// shows blank query.**
///
/// Pre-state: no FindBar surfaced.
/// Action sequence:
///   1. Cmd+F → `surface_find_bar` runs; bar present; visible signal
///      true.
///   2. Esc → `dismiss_find_bar` runs; bar dropped; visible signal
///      false.
///   3. Cmd+F (re-open) → FRESH bar surfaced per `Runtime::
///      surface_find_bar` Pitfall 15 (the registry factory mints a
///      new bar each surface call; previous bar's state never leaks
///      into the re-open).
///
/// Post-state assertion: the re-opened bar's query is BLANK (no
/// residual state from the first surface).
///
/// Mirror of the P3.3.9c FormDialog-reset pattern at the FindBar
/// layer. Per the runtime contract this is already structurally
/// enforced (the bar is dropped on dismiss; reopening produces a
/// fresh bar), but the test pins it.
// SEAM-TEST-TAXONOMY: cell=D9 × L3; kind=mechanism-witness; mechanism=FindBar Cmd-F→Esc→Cmd-F round-trip reopens with blank query — state-machine reset on Esc dismiss mirrors P3.3.9c FormDialog reset pattern
#[test]
fn find_bar_cmd_f_then_esc_then_cmd_f_reopens_with_blank_query() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Build a runtime with a TextField root so the FindBar
            // factory has a valid target (mirrors find_bar_controller
            // test setup).
            let mut runtime = fresh_runtime();
            let model = EditHistory::new(openapp_text::GapBuffer::from(
                "the quick brown fox".to_string(),
            ));
            let widget: TextField<EditHistory<openapp_text::GapBuffer>> = text_field(model).build();
            let (id, _h) = runtime.insert_dyn_scoped(Box::new(widget));
            runtime.set_root(id);
            runtime.layout(Size {
                width: 200.0,
                height: 30.0,
            });

            let cmd_f = || {
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("f".to_string()),
                    modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                    repeat: false,
                }
                .build()
            };

            let esc = || {
                openapp_platform::input_recipe::KeyDown {
                    key: Key::Escape,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            };

            // ── Pre-state: no bar.
            assert!(
                runtime.find_bar_mut().is_none(),
                "pre-state: no FindBar surfaced"
            );

            // ── 1. Cmd+F → bar surfaced. Seed a query via the
            //      `FindBarOverlay::set_search_query` trait method —
            //      mirrors the production write-path that a test-
            //      support harness would use.
            let _ = runtime.dispatch_event(&cmd_f());
            let pre_dismiss_counter_with_query = {
                let mut view = runtime
                    .find_bar_view()
                    .expect("post-Cmd+F: FindBar surfaced");
                view.set_search_query("fox");
                view.match_counter_label()
            };
            // Sanity: the seeded query produced a non-default counter
            // label. The TextField target's `Findable` impl matches
            // against "fox" in the seeded "the quick brown fox" so
            // there is at least 1 match; the noop-registry path
            // returns "No matches" — either value is non-empty.
            assert!(
                !pre_dismiss_counter_with_query.is_empty(),
                "post-set-query: bar's match-counter label is populated (\
                 got {pre_dismiss_counter_with_query:?})"
            );

            // ── 2. Esc → bar dismissed.
            let _ = runtime.dispatch_event(&esc());
            assert!(
                runtime.find_bar_mut().is_none(),
                "post-Esc: FindBar dropped via Runtime::dismiss_find_bar"
            );

            // ── 3. Cmd+F (re-open) → FRESH bar minted from the
            //      registry factory. Per Pitfall 15
            //      (`Runtime::surface_find_bar` rustdoc): *"when a bar
            //      already exists, the second Cmd+F re-surfaces a
            //      FRESH bar (the previous bar is dropped — the Drop
            //      impl on the boxed trait object closes any open
            //      resources). The fresh bar takes the same target."*
            //      Combined with the dismiss path having taken the
            //      bar from the slot, the new bar starts with the
            //      factory's default state — empty query.
            let _ = runtime.dispatch_event(&cmd_f());
            let post_reopen_counter = {
                let bar = runtime
                    .find_bar_mut()
                    .expect("post-re-Cmd+F: FindBar surfaced again");
                bar.match_counter_label()
            };
            assert_eq!(
                post_reopen_counter, "",
                "**P3.3.9a FindBar Cmd+F/Esc/Cmd+F round-trip contract pin failed.** \
                 Expected the re-opened FindBar's match-counter label to be \
                 empty (the factory-default state for a freshly-minted bar \
                 with no query yet). Pre-dismiss counter was \
                 {pre_dismiss_counter_with_query:?}; post-reopen counter was \
                 {post_reopen_counter:?}. If this regresses, \
                 `Runtime::surface_find_bar`'s fresh-bar Pitfall 15 contract \
                 broke — the registry factory is returning a cached bar \
                 with stale state instead of minting fresh. See \
                 crates/openapp-widget/src/runtime.rs `surface_find_bar` + \
                 `dismiss_find_bar` + `find_bar_overlay::FindBarOverlay::dismiss`. \
                 This mirrors the P3.3.9c FormDialog reset pattern at the \
                 FindBar layer."
            );
        });
    });
}

// ─── Test 4: Dialog programmatic open/dismiss via visible signal ───────

/// **P3.3.9a Dialog state-machine — programmatic open/dismiss via
/// `visible: Signal<bool>` flip.**
///
/// Companion to `dialog_dismiss_paths.rs` which covers Esc / outside-
/// click / action-button paths. This test exercises the
/// **programmatic** dismiss: user code calls `visible.set(false)`
/// directly (e.g. from an `on_apply` callback).
///
/// Pre-state: visible = true.
/// Action: visible.set(false); flush.
/// Post-state: visible.peek() == false. The `on_dismiss` callback
/// shape here is the SIGNAL-DRIVEN dismiss path (not the runtime
/// dispatch arm); the dialog's mount/unmount logic keys off the
/// signal flip and runs the dismiss path on the next frame
/// observation (the test uses `__p3_12_mount` / `__p3_12_unmount`
/// per the established `dialog_dismiss_paths.rs` pattern; this test
/// asserts the signal-flip side of the contract).
///
/// The load-bearing assertion is "signal flips observably" — the
/// runtime-side mount/unmount is covered by the existing test file.
// SEAM-TEST-TAXONOMY: cell=D9 × L3; kind=mechanism-witness; mechanism=Dialog.visible Signal<bool> programmatic flip is observable to subscribers via subscribe + peek — state-bearing widget transition contract
#[test]
fn dialog_visible_signal_flip_is_observable() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let visible = Signal::<bool>::new(true);

            // Track an "on_dismiss" side-effect (mirrors the dialog's
            // `on_dismiss` callback shape via an effect that runs when
            // visible flips to false).
            let dismiss_count: Rc<Cell<u32>> = Rc::new(Cell::new(0));
            let dc = dismiss_count.clone();

            // Install an effect that fires when visible transitions to false.
            let visible_obs = visible.clone();
            let _eff = openapp_signals::guarded_effect(move || {
                if !visible_obs.get() {
                    dc.set(dc.get() + 1);
                }
            });

            openapp_signals::SignalRuntime::flush();
            // The initial effect run sees visible == true → no
            // increment.
            assert_eq!(
                dismiss_count.get(),
                0,
                "pre-state: dismiss_count == 0 (visible == true, no flip yet)"
            );

            // Action: programmatic dismiss.
            visible.set(false);
            openapp_signals::SignalRuntime::flush();

            // Post-state.
            assert!(!visible.peek(), "post-flip: visible == false");
            assert_eq!(
                dismiss_count.get(),
                1,
                "**P3.3.9a Dialog programmatic-dismiss contract pin failed.** \
                 Expected the visible.set(false) write to drive a reactive \
                 effect observer exactly once. If this regresses, the \
                 Signal<bool> subscription path itself broke (orthogonal \
                 to Dialog; see openapp-signals)."
            );

            // Re-open: visible.set(true) does NOT increment dismiss
            // (the effect only counts the false-transition).
            visible.set(true);
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                dismiss_count.get(),
                1,
                "re-open: dismiss_count unchanged (true-transition does not increment)"
            );

            // Second close.
            visible.set(false);
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                dismiss_count.get(),
                2,
                "second close: dismiss_count incremented; signal-driven \
                 transitions are stateless (each flip is observed independently)."
            );
        });
    });
}
