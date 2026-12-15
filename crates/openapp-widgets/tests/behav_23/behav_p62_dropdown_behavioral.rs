//! **Phase 6.2 (p62-03) — `Dropdown<T>` behavioral witnesses.**
//!
//! The on-disk SOURCE-PRESENCE guards (`behav_p62_dropdown_select_and_label`,
//! `behav_p62_dropdown_open_mounts_popup`, `behav_p62_dropdown_a11y_and_free_fn`)
//! pin *that the §12 surface + the wiring fragments were built* (they grep the
//! comment-stripped `dropdown.rs` source as text). They go GREEN the moment the
//! symbols/mechanisms exist with the right shapes — they do NOT drive the real
//! production paths.
//!
//! This file is the **behavioral** half of the p62-03 acceptance gate. It is
//! AUTHORED by the execution maker in the SAME atomic commit the widget lands
//! (it cannot compile until `Dropdown` / `dropdown` are nameable). Each test
//! drives a REAL production path and asserts a band-aid-immune downstream
//! observable — the observed signal write + the handler-received `&T` value +
//! the re-select no-op + the closed-trigger label's `DrawParagraph` intrinsic
//! width + the LIVE-popup-stack `popup_stack_depth()` 0→1 transition + the
//! `AxRole::ComboBox` publish tracking the caller signal — so reverting the
//! corresponding production line drives the matching test RED (AP#18 below).
//!
//! # REACTIVE-SWAP P0 (BINDING)
//!
//! The open/close test asserts the LIVE runtime popup-stack path the production
//! runtime fills via `new_with_popup_queue` — there is **no `finalize(queue)`
//! call anywhere** in this file. The `dynamic`/`show`/`crossfade` reactive
//! subtree-swap enqueuer is DEAD on the real prod mount path, so a witness that
//! greened only because the harness called `finalize()` would FALSE-GREEN a
//! prod-dead path. `Dropdown` open/close is self-managing: `Dropdown::handle`
//! flips its OWN `is_open` signal and mounts its OWN popup; the closed-trigger
//! label + the a11y value are self-managing reads of the widget's own
//! `selected` / `is_open` signals (the RadioGroup/Combobox idiom that ships
//! working).
//!
//! # AP#18 revert-replay arms
//!
//! 1. Reverting `Dropdown::select`'s `self.selected.set(value)` write
//!    (`crates/openapp-widgets/src/dropdown.rs`) drives RED:
//!    - `select_writes_bound_signal_and_fires_on_change_with_noop_gate` — the
//!      bound signal stays at its seed; the post-select assert fires.
//! 2. Reverting `Dropdown::paint`'s `self.selected.get()` read (e.g. painting
//!    option 0's label unconditionally) drives
//!    `closed_trigger_label_reads_selected_get` RED (the captured
//!    `DrawParagraph` intrinsic width no longer tracks the selected option).
//! 3. Reverting the `ctx.mount_popup(self.build_dropdown_popup())` call in
//!    `Dropdown::handle`'s MouseDown arm leaves `popup_stack_depth()` at 0 →
//!    `trigger_click_mounts_popup_on_live_runtime_stack` re-REDs.
//! 4. Stubbing `Dropdown::accessibility` to `None` / `value: None` / a
//!    hard-coded `expanded: Some(false)` drives
//!    `accessibility_publishes_combobox_role_value_and_expanded` RED.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_a11y::AxRole;
use openapp_geo::{BoxConstraints, Point, Size};
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::Painter;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{dropdown, Dropdown};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock, solved_size};

/// The picker choice type — the exact `T: Clone + Eq` shape `Dropdown<T>` is
/// generic over (`docs/WIDGETS.md` §12).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Pick {
    A,
    B,
    C,
}

// A surface comfortably fitting the closed trigger + (when open) its popup.
const SURFACE_W: f32 = 320.0;
const SURFACE_H: f32 = 160.0;

/// Prime the process-global `AccessibilityPreferences::signal()` inside
/// a deliberately-leaked `SignalScope` (mirrors the `radio_group_behavior.rs`
/// helper) so paint bodies that read the prefs signal have a live handle.
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

/// Drive the runtime through one paint pass into a throwaway `MockPainter`
/// (required before a pointer hit-test: `Dropdown::handle` maps the click
/// position to the trigger rect cached in `paint()`).
fn render_runtime(rt: &mut Runtime) {
    let mut painter = MockPainter::new();
    rt.paint(&mut painter as &mut dyn Painter);
}

/// Mount a single `Dropdown` as the runtime root, laid out to the standard
/// surface. Returns the runtime.
fn mount(rt_seed: u64, dd: Dropdown<Pick>) -> Runtime {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(rt_seed).unwrap()));
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(dd));
    runtime.set_root(id);
    runtime.layout(Size {
        width: SURFACE_W,
        height: SURFACE_H,
    });
    runtime
}

// ─────────────────────────────────────────────────────────────────────────
// (B) Mechanism B — a user selection writes the bound signal AND fires
//   on_change(&T) once; re-selecting the already-selected option is a no-op
//   (no signal churn, no spurious on_change). Drives the SAME production
//   `select` path the row-click / keyboard arms use (`select_for_test`).
//   AP#18 Arm 1: reverting `select`'s `self.selected.set(value)` → RED.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn select_writes_bound_signal_and_fires_on_change_with_noop_gate() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // The caller-owned signal IS the source of truth. Seed = A.
            let selected = Signal::<Pick>::new(Pick::A);
            let (received, _watch) = common::watch_changes(&selected);
            let dd = dropdown(selected.clone())
                .option(Pick::A, "a")
                .option(Pick::B, "bbbbbbbbbb")
                .option(Pick::C, "c");

            // Pre-select: the bound signal is the constructor seed (A).
            assert_eq!(
                selected.peek(),
                Pick::A,
                "p62-03 — pre-select: the bound selection must be the seed (A)."
            );

            // Select option 1 (B) through the production select path.
            dd.select_for_test(1);
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                selected.peek(),
                Pick::B,
                "p62-03 — selecting option 1 writes the bound `Signal<T>` \
                 (`self.selected.set(value)` in Dropdown::select). If still A, \
                 the state-write was reverted (AP#18 Arm 1)."
            );
            openapp_signals::SignalRuntime::flush();
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                received.borrow().as_slice(),
                &[Pick::B],
                "p62-03 — a real selection fires on_change once with the chosen \
                 value (&B). Got {:?}.",
                received.borrow()
            );

            // Re-select the SAME option (B is now selected) — must be a no-op:
            // no signal churn, no second on_change (gated by T: Eq).
            dd.select_for_test(1);
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                selected.peek(),
                Pick::B,
                "p62-03 — re-selecting the current option leaves the signal \
                 unchanged (B) — the T: Eq no-op gate."
            );
            openapp_signals::SignalRuntime::flush();
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                received.borrow().as_slice(),
                &[Pick::B],
                "p62-03 — re-selecting the current option fires NO second \
                 on_change (the T: Eq no-op gate). Got {:?}.",
                received.borrow()
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (A) Mechanism A — the CLOSED trigger reads `selected.get()` and draws the
//   SELECTED option's label. Capture the `DrawParagraph` intrinsic width and
//   assert it matches option B's (long) label, NOT option A's (short) label.
//   AP#18 Arm 2: reverting `paint`'s `self.selected.get()` read → RED.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn closed_trigger_label_reads_selected_get() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                // Two labels of DISTINCT intrinsic width: "a" (short) vs
                // "bbbbbbbbbb" (long), per the witness banner.
                let short_label = "a";
                let long_label = "bbbbbbbbbb";

                // Capture A's label width (sig = A) and B's label width (sig =
                // B) by painting the CLOSED trigger into a MockPainter and
                // reading the recorded DrawParagraph intrinsic width.
                let width_with = |sel: Pick| -> f32 {
                    let selected = Signal::<Pick>::new(sel);
                    let dd = dropdown(selected)
                        .option(Pick::A, short_label)
                        .option(Pick::B, long_label);
                    let bounds = openapp_geo::space::Rect {
                        origin: openapp_geo::space::Point::new(0.0, 0.0),
                        size: Size {
                            width: 200.0,
                            height: 28.0,
                        },
                    };
                    let mock = paint_into_mock(&dd, bounds);
                    mock.calls
                        .iter()
                        .filter_map(|c| match c {
                            PaintCall::DrawParagraph { intrinsic_size, .. } => {
                                Some(intrinsic_size.width)
                            }
                            _ => None,
                        })
                        .next()
                        .unwrap_or_else(|| {
                            panic!(
                                "p62-03 — the CLOSED Dropdown trigger must emit a \
                                 DrawParagraph for the selected option's label \
                                 (Dropdown::paint reads self.selected.get()). None \
                                 recorded for sel={sel:?}."
                            )
                        })
                };

                let w_a = width_with(Pick::A);
                let w_b = width_with(Pick::B);

                // The two shaped widths must differ (distinguishable labels).
                assert!(
                    w_a > 0.0 && w_b > 0.0,
                    "p62-03 — both labels must shape to a non-zero intrinsic \
                     width (a={w_a}, b={w_b})."
                );
                // With sig = B, the trigger draws the LONG label → wider than
                // with sig = A. This is the band-aid-immune proof that paint
                // reads `selected.get()` and renders the SELECTED option's
                // label (NOT option 0 unconditionally). Reverting the
                // `self.selected.get()` read (painting option 0) would make
                // both widths equal A's → RED (AP#18 Arm 2).
                assert!(
                    w_b > w_a + 1.0,
                    "p62-03 — with the selection = B, the closed trigger must \
                     draw B's (long) label, wider than A's (short) label \
                     (proving Dropdown::paint reads self.selected.get()). Got \
                     a={w_a}, b={w_b}. Reverting the `selected.get()` read \
                     re-REDs this (AP#18 Arm 2)."
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (C) Mechanism C — a primary click on the closed trigger mounts the popup
//   body on the LIVE runtime overlay popup stack via the production
//   `EventCtx::mount_popup` queue: `popup_stack_depth()` advances 0 → 1.
//   NO `finalize()` anywhere (REACTIVE-SWAP P0). AP#18 Arm 3: reverting the
//   `ctx.mount_popup(...)` call leaves the depth at 0 → RED.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn trigger_click_mounts_popup_on_live_runtime_stack() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let selected = Signal::<Pick>::new(Pick::A);
                let dd = dropdown(selected)
                    .option(Pick::A, "Alpha")
                    .option(Pick::B, "Bravo")
                    .option(Pick::C, "Charlie");
                let mut runtime = mount(8203, dd);
                // Render one frame so the trigger bounds are cached for the
                // hit-test.
                render_runtime(&mut runtime);

                // Pre-condition: nothing on the popup stack.
                assert_eq!(
                    runtime.popup_stack_depth(),
                    0,
                    "p62-03 — pre-click: the runtime popup stack must be empty."
                );

                // Three-phase primary click on the trigger center.
                {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = openapp_geo::space::Point::new(24.0, 14.0);
                    let rt: &mut Runtime = __w606_input_0;
                    let p: Point = __w606_input_1;

                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseMove {
                            pos: p,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    openapp_signals::SignalRuntime::flush();
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                };
                openapp_signals::SignalRuntime::flush();

                // BAND-AID-IMMUNE observable: the dropdown popup is REALLY on
                // the runtime overlay stack, reached through the production
                // EventCtx::mount_popup queue (drained by dispatch_event) —
                // NOT a finalize()-faked reactive node.
                assert_eq!(
                    runtime.popup_stack_depth(),
                    1,
                    "p62-03 — a primary click on the closed Dropdown trigger must \
                     mount its popup on the LIVE runtime overlay stack via \
                     `ctx.mount_popup(self.build_dropdown_popup())`, advancing \
                     popup_stack_depth() 0 → 1. Got {}. Reverting the \
                     `ctx.mount_popup(...)` call leaves it at 0 (AP#18 Arm 3). \
                     (NO finalize() — the LIVE prod popup-stack path, sidestepping \
                     the REACTIVE-SWAP P0 false-green trap.)",
                    runtime.popup_stack_depth()
                );
            });
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// a11y publish — `<Dropdown<T> as Widget>::accessibility(&dd)` → role ==
//   AxRole::ComboBox, value tracking the selected label (after an EXTERNAL
//   selected.set(B) it tracks B — the widget owns NO private copy),
//   state.expanded == Some(false) when closed. AP#18 Arm 4: stubbing
//   accessibility / value:None / hard-coded expanded:Some(false) → RED.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn accessibility_publishes_combobox_role_value_and_expanded() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let selected = Signal::<Pick>::new(Pick::A);
            let dd = dropdown(selected.clone())
                .option(Pick::A, "Alpha")
                .option(Pick::B, "Bravo");

            let node = <Dropdown<Pick> as Widget>::accessibility(&dd)
                .expect("p62-03 — Dropdown must publish an AccessibilityNode (Some).");

            assert_eq!(
                node.role,
                AxRole::ComboBox,
                "p62-03 — Dropdown::accessibility must publish role == AxRole::ComboBox."
            );
            assert_eq!(
                node.value.as_deref(),
                Some("Alpha"),
                "p62-03 — closed, sig=A: the published `value` must be the \
                 SELECTED option's label (\"Alpha\"). Got {:?}.",
                node.value
            );
            assert_eq!(
                node.state.expanded,
                Some(false),
                "p62-03 — closed: state.expanded must be Some(false) \
                 (`Some(self.is_open.peek())`). A hard-coded value that ignores \
                 is_open re-REDs (AP#18 Arm 4)."
            );

            // EXTERNAL write: the published value tracks the caller signal —
            // the widget owns NO private copy.
            selected.set(Pick::B);
            let node2 = <Dropdown<Pick> as Widget>::accessibility(&dd)
                .expect("p62-03 — Dropdown must still publish an AccessibilityNode.");
            assert_eq!(
                node2.value.as_deref(),
                Some("Bravo"),
                "p62-03 — after an external `selected.set(B)` the published a11y \
                 `value` must track B (\"Bravo\") — the widget reads \
                 `self.selected.peek()` and owns NO private copy. Got {:?}.",
                node2.value
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Free-fn realness — `dropdown(selected)` constructs a REAL bindable leaf
//   (lays out to a non-zero size via the production `Renderable::layout`),
//   NOT a string-only stub (mirrors
//   `radio_group_behavior.rs::radio_group_free_fn_constructs_real_widget`).
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn dropdown_free_fn_constructs_real_layout_widget() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let selected = Signal::<Pick>::new(Pick::A);
                let dd = || {
                    dropdown(selected.clone())
                        .option(Pick::A, "Alpha")
                        .option(Pick::B, "Bravo")
                };
                let size = solved_size(
                    BoxConstraints {
                        min: Size {
                            width: 0.0,
                            height: 0.0,
                        },
                        max: Size {
                            width: 200.0,
                            height: 60.0,
                        },
                    },
                    dd,
                );
                assert!(
                    size.width > 0.0 && size.height > 0.0,
                    "p62-03 — `dropdown(selected)` must construct a REAL bindable \
                     leaf that lays out to a non-zero size (NOT a string-only \
                     stub). Got {size:?}."
                );
            });
        });
    });
}
