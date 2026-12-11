//! **INTENTIONAL RED — Phase 4.12 RadioGroup disabled-behavioral-no-op (C2).**
//!
//! EXPECTED TO FAIL until Phase 4.12 <card: radio-disabled-builder>.
//!
//! # What this witnesses
//!
//! A `.disabled(true)` `RadioGroup<T>` mounted in a real [`Runtime`] must
//! IGNORE every selection gesture — a pointer click on an option row AND the
//! roving-focus keyboard arms (Arrow / Space / Enter). The band-aid-immune
//! observable is the bound `Signal<T>` PLUS the user `on_change` spy: after a
//! click and a full Arrow/Space/Enter key burst, the bound selection must
//! still be its seed AND `on_change` must NEVER have fired. This is the C2
//! ship-gate "a disabled control is behaviorally inert" contract — the exact
//! sibling of the Checkbox/Switch C2 witnesses in
//! `p4_9_2_controls_disabled.rs:314-388`, mirrored here onto the RadioGroup,
//! for which Phase 4.9 authored NO disabled behavioral witness (it ROUTED
//! RadioGroup to Phase 4.12 — see `p4_9_2_controls_disabled.rs:22-39`, which
//! records that a RadioGroup C2 witness "can only green with a product fix
//! (add a `.disabled()` builder + paint/handle gate)"). The Runtime mount +
//! `click` helper mirror `radio_group_behavior.rs:75-139`.
//!
//! # Why this is RED today (the gap)
//!
//! GAP: `RadioGroup` has NO `is_disabled` field, NO `pub fn disabled(self,
//! on: bool) -> Self` builder (radio.rs:194-330 — the §6 builder surface stops
//! at `.orientation`), and NO disabled gate in `Widget::handle`
//! (radio.rs:586). The runtime's event router does NOT consult the arena
//! DISABLED pseudo-state bit before dispatching pointer/key events to a leaf's
//! `handle` (verified: no `DISABLED` reference in
//! `openapp-widget/src/{dispatch,hit_test,event}.rs`), and the paint preamble
//! `poll_disabled(ctx.widget_id, false)` (radio.rs:424) actively CLEARS any
//! seeded arena DISABLED bit on every paint. So the only production-feasible
//! disabled gate is a widget-level one keyed on the control's OWN
//! `.disabled()` state — which `RadioGroup` does not yet have. Until the
//! builder + field + `handle` gate land, the `.disabled(true)` call below does
//! not even resolve (the surface is absent); once it lands without the gate, a
//! disabled group still routes its click → `select()` and its Arrow/Space/
//! Enter → `move_selection()`/`select()`, writing the bound `Signal<T>` and
//! firing `on_change` — so the post-burst `assert!` fires at runtime against a
//! REAL bound-signal value + a REAL handler-spy `Vec` (a genuine band-aid-
//! immune observable, NOT a return-value/trace proxy).
//!
//! # Greens ONLY on the genuine production wiring (AP#15)
//!
//! Add an `is_disabled: Cell<bool>` field to `RadioGroup` (default `false`),
//! a `pub fn disabled(self, on: bool) -> Self` builder that sets it, AND the
//! literal gate `if self.is_disabled.get() { return EventResult::Ignored; }`
//! as the FIRST statement of `Widget::handle` (radio.rs:586). Trace
//! end-to-end: builder → `is_disabled` field → on every dispatched MouseUp /
//! KeyDown the gate short-circuits BEFORE the pointer hit-test→`select(i)` arm
//! and BEFORE the Arrow/Space/Enter→`move_selection`/`select` arms → no
//! `self.selected.set(value)` → the bound `Signal<T>` keeps its seed → the
//! `(self.on_change)(&value)` call is never reached → the handler spy stays
//! empty. This is GREENABLE by exactly that mechanism: every selection path in
//! `handle` funnels through `select()`, and the early gate dominates all of
//! them. (For full parity with the C1 paint-dim sibling — the slider witness
//! `p4_12_slider_disabled.rs` — the wiring should ALSO thread
//! `poll_disabled(ctx.widget_id, self.is_disabled.get())` at radio.rs:424 so a
//! disabled group also paints dimmed; that paint change is not required to
//! green THIS behavioral witness, only the `handle` gate is.)
//!
//! # AP#18 — the literal revert that re-REDs this witness
//!
//! After the wiring lands, delete the
//! `if self.is_disabled.get() { return EventResult::Ignored; }` early-return
//! at the top of `RadioGroup::handle` (radio.rs:586). With the gate gone, a
//! disabled group again routes its click and its Arrow/Space/Enter through
//! `select()`/`move_selection()`, writing the bound signal off its seed and/or
//! firing `on_change` → the `!moved && fired.is_empty()` no-op assertion trips
//! RED again. (Reverting the builder/field is the other arm: without
//! `.disabled()` the witness fails to resolve the call, the surface-absent
//! AP#15 RED.)
//!
//! # DO NOT delete or `#[ignore]` this test.
//!
//! It is an honest-RED Phase-4.9-deferred truth-bomb that GREENS when the
//! Phase 4.12 RadioGroup `.disabled()` production wiring (builder + field +
//! `handle` gate) lands. Removing or ignoring it silently drops a ship-gate.
//! Registry pointer: `docs/build/phase4.12/INDEX.md`.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Point, Size};
use openapp_paint::{test_support::mock::MockPainter, Painter};
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::Runtime;
use openapp_widgets::{radio_group, Orientation, RadioGroup};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// The mutually-exclusive choice type — the exact `T: Clone + Eq` shape
/// `RadioGroup<T>` is generic over (`docs/WIDGETS.md` §6 L287/L289).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Pick {
    A,
    B,
    C,
}

// A surface comfortably fitting a 3-option group either axis (mirrors
// `radio_group_behavior.rs`).
const SURFACE_W: f32 = 320.0;
const SURFACE_H: f32 = 160.0;

/// Prime the process-global `AccessibilityPreferences::signal()` inside
/// a deliberately-leaked `SignalScope` so its cached thread-local handle's
/// owning scope never drops — every controls-foundation paint body reads
/// `AccessibilityPreferences::signal().get()`. Mirrors
/// `radio_group_behavior.rs:98-105`.
fn with_primed_prefs<R>(f: impl FnOnce() -> R) -> R {
    let prime = SignalScope::new();
    prime.run(|| {
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
    f()
}

/// Drive the runtime through one paint pass into a throwaway `MockPainter` so
/// the per-option rects the pointer hit-test reads are populated (the group
/// must have painted at least once before a click). Mirrors
/// `radio_group_behavior.rs:75-78`.
fn render_runtime(rt: &mut Runtime) {
    let mut painter = MockPainter::new();
    rt.paint(&mut painter as &mut dyn Painter);
}

/// Mount a single `RadioGroup` as the runtime root, laid out to the standard
/// surface. Returns the runtime. Mirrors `radio_group_behavior.rs:130-139`.
fn mount(rt_seed: u64, rg: RadioGroup<Pick>) -> Runtime {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(rt_seed).unwrap()));
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(rg));
    runtime.set_root(id);
    runtime.layout(Size {
        width: SURFACE_W,
        height: SURFACE_H,
    });
    runtime
}

// ════════════════════════════════════════════════════════════════════════
// === C2 — disabled behavioral no-op (RadioGroup handle-gate)
// ════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=P4.12-C2×RadioGroup; kind=ship-gate; mechanism=a `.disabled(true)` RadioGroup's handle() gate (radio.rs:586 `if self.is_disabled.get() { return Ignored }`) suppresses click + Arrow/Space/Enter selection — the bound Signal<T> stays at its seed and on_change never fires, observed through a real Runtime dispatch (bound-signal value + handler-spy Vec). AP#18: delete the gate → the disabled group selects on click/key → the bound signal moves and/or on_change fires → this no-op assert fires RED.
#[test]
fn disabled_radio_group_ignores_click_and_keys() {
    on_main(|| {
        with_primed_prefs(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                // The caller-owned signal IS the source of truth (seed = A).
                let selected = Signal::<Pick>::new(Pick::A);
                let (fired, _watch) = common::watch_changes(&selected);
                // `.disabled(true)` is the net-new Phase 4.12 builder. Until
                // it lands (with the field + the handle gate), this call does
                // not resolve (surface-absent AP#15 RED); once the builder
                // lands WITHOUT the gate, the disabled group still selects on
                // click/key and the post-burst assertion fires at runtime.
                let rg = radio_group(selected.clone())
                    .option(Pick::A, "Alpha")
                    .option(Pick::B, "Bravo")
                    .option(Pick::C, "Charlie")
                    .orientation(Orientation::Vertical)
                    .disabled(true);

                let mut runtime = mount(0x4120, rg);
                // First paint populates the per-option rects the hit-test reads.
                render_runtime(&mut runtime);

                // (1) Click inside an option row that is NOT the seed (option 1
                // / Bravo sits ~42% down the vertical stack — the same hit
                // point `radio_group_behavior.rs:248-252` uses to land off A).
                // A disabled group MUST ignore it.
                {
                    let __w606_input_0 = &mut runtime;
                    let __w606_input_1 = Point::new(12.0, SURFACE_H * 0.42);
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

                // (2) The full roving-focus keyboard burst: ArrowDown (next),
                // ArrowUp (prev), Space + Enter (re-confirm). Every one of
                // these routes through `select()`/`move_selection()` in
                // `RadioGroup::handle`; a disabled group MUST ignore them all.
                for key in [Key::ArrowDown, Key::ArrowUp, Key::Space, Key::Enter] {
                    let _ = runtime.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key,
                            modifiers: Modifiers::NONE,
                            repeat: false,
                        }
                        .build(),
                    );
                }

                // Band-aid-immune observable: the bound Signal<T> AND the
                // handler-spy Vec. The selection must still be its seed (A) and
                // on_change must never have fired.
                let moved = selected.peek() != Pick::A;
                openapp_signals::SignalRuntime::flush();
                openapp_signals::SignalRuntime::flush();
                assert!(
                    !moved && fired.borrow().is_empty(),
                    "P4.12 C2 — a `.disabled(true)` RadioGroup must IGNORE a \
                     click on an option AND the Arrow/Space/Enter roving-focus \
                     keys: the bound `Signal<T>` must stay at its seed (A) and \
                     `on_change` must never fire (the handle() gate at \
                     radio.rs:586 `if self.is_disabled.get() {{ return Ignored \
                     }}`). Got selected={:?} (moved={moved}), fired={:?}. \
                     AP#18: deleting the gate lets the disabled group select on \
                     click/key → the bound signal moves off A and/or on_change \
                     fires → this no-op assert trips RED.",
                    selected.peek(),
                    fired.borrow()
                );
            });
        });
    });
}
