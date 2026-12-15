//! Behavioral witnesses — KEYBOARD ACTIVATION for two keyboard-dead controls.
//!
//! # Defect (pre-fix)
//!
//! Both `SegmentedControl<T>` and `Chip` are `is_focusable()` — they paint a
//! `:focus` ring and publish an AccessKit role (`AxRole::TabList` /
//! `AxRole::Button`) — yet their `Widget::handle` bodies were a single
//! `MouseUp` arm. A focused control that received an
//! `ArrowLeft`/`ArrowRight`/`ArrowUp`/`ArrowDown`/`Home`/`End`/`Space`/`Enter`
//! `KeyDown` did NOTHING: no selection move, no `on_change`, no `on_click`,
//! no `on_remove`. A keyboard-only user could focus the control (Tab) but
//! never operate it — a HIGH (segmented) / MEDIUM (chip) accessibility bug.
//!
//! # Fix under test
//!
//!  * **SegmentedControl** — a `KeyDown` arm mirroring the sibling
//!    `RadioGroup` roving pattern: `ArrowRight`/`ArrowDown` → next segment,
//!    `ArrowLeft`/`ArrowUp` → previous, `Home`/`End` → first/last, all
//!    CLAMPED at the ends (NO wrap — the macOS `NSSegmentedControl`
//!    convention, deliberately divergent from `RadioGroup`'s roving wrap;
//!    selection-follows-focus: the arrow move writes `selected` immediately).
//!    `Space`/`Enter` re-confirm the focused segment. All gated on
//!    `.disabled(..)`; every write funnels through the SAME no-op-gated
//!    `select_index` path the `MouseUp` arm uses (re-selecting the current
//!    segment fires no `on_change`).
//!
//!  * **Chip** — a `KeyDown` arm: `Space`/`Enter` fire `on_click` when
//!    present, else `on_remove` when removable; `Delete`/`Backspace`
//!    additionally fire `on_remove` on a removable chip (the macOS
//!    token-field convention — a chip with BOTH gets click on Space/Enter,
//!    remove on Delete). Gated on `.disabled(..)`.
//!
//! # Band-aid-immune observables
//!
//! Each test asserts the REAL observable — the bound `selected` value after
//! a `KeyDown` (segmented), or an effectful `on_click`/`on_remove` spy
//! counter (chip) — NOT an internal flag. A mouse-path control arm proves
//! the pointer activation is untouched (no regression).
//!
//! # AP#18 REVERT-REPLAY
//!
//! Reverting the `SegmentedControl::handle` `KeyDown` arm → the arrow /
//! Home/End / Space-Enter tests RED (the bound signal never moves).
//! Reverting the `Chip::handle` `KeyDown` arm → the chip activation tests
//! RED (the spies never fire). Reverting either disabled gate → the
//! `*_disabled_control_ignores_*` tests RED (activation leaks through a
//! disabled control). Do NOT delete, `#[ignore]`, weaken, or invert these.
//!
//! Run (single named target only — never the whole-crate suite):
//!
//! ```text
//! export CARGO_TARGET_DIR=$WORKTREE/target-latch
//! cargo test -p openapp-widgets --features __test-support \
//!     --test behav_keyboard_activation_segmented_chip
//! ```

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::Painter;
use openapp_platform::{Key, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::{guarded_effect, EffectHandle, Signal, SignalScope};
use openapp_widget::{EventCtx, EventResult, InterceptionStack, Renderable, Runtime, Widget};
use openapp_widgets::{chip, segmented_control, Chip, SegmentedControl};

// ── Singleton main-thread worker (signal thread-affinity, P1.1) ───────

use openapp_widgets_testkit::on_main;

const BOUNDS: openapp_geo::space::Rect<openapp_geo::space::Committed> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 240.0,
        height: 28.0,
    },
};

/// Dispatch a synthetic event into a widget's `Widget::handle` via a bare
/// `EventCtx` (the established crate idiom — behav_p5_3_list_view.rs:81).
/// Directly exercises the production `handle` body without the runtime
/// focus-routing dance. Returns the `EventResult`.
fn dispatch<W: Widget + ?Sized>(
    scope: &SignalScope,
    w: &W,
    e: &UiEvent<openapp_geo::space::Committed>,
) -> EventResult {
    let mut interception = InterceptionStack::default();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(scope, &mut interception, &mut focus_request);
    w.handle(&mut ctx, e)
}

use std::cell::RefCell;

/// on_change spy — records each fired value. Created + consumed entirely
/// inside a single `on_main` worker closure (never crosses threads, so the
/// non-`Send` `Rc<RefCell<..>>` is fine).
type Spy = Rc<RefCell<Vec<i32>>>;

fn new_spy() -> Spy {
    Rc::new(RefCell::new(Vec::new()))
}

/// A 3-segment control seeded to segment 0 with an on_change spy that records
/// each fired value.
fn three_segment(spy: Spy) -> (SegmentedControl<i32>, Signal<i32>, EffectHandle) {
    let selected: Signal<i32> = Signal::new(0);
    let watch = watch_into(&selected, spy);
    let ctrl = segmented_control(selected.clone())
        .segment(0, "All")
        .segment(1, "Active")
        .segment(2, "Done");
    (ctrl, selected, watch)
}

/// Owner ruling #1: the selection is STATE — record every write of the bound
/// Signal into `spy` with an effect (registration run skipped), exactly where
/// the old `on_change` spy recorded values. Keep the returned handle alive.
fn watch_into(selected: &Signal<i32>, spy: Spy) -> EffectHandle {
    let sig = selected.clone();
    let first = std::cell::Cell::new(true);
    guarded_effect(move || {
        let v = sig.get();
        if first.replace(false) {
            return;
        }
        spy.borrow_mut().push(v);
    })
}

// ─────────────────────────────────────────────────────────────────────────
// SEG (A) — ArrowRight/ArrowDown advance the selection and CLAMP at the last
//   segment; each real move fires on_change exactly once; the terminal
//   clamp (already-last) is a no-op (no on_change).
// ─────────────────────────────────────────────────────────────────────────
// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=SegmentedControl::handle KeyDown(ArrowRight/ArrowDown) → select_index(next.clamp) writes the bound signal — observed selected value + on_change spy; AP#18: revert the KeyDown arm → RED
#[test]
fn seg_arrow_right_advances_and_clamps_at_end() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let spy = new_spy();
            let (ctrl, selected, _watch) = three_segment(spy.clone());

            // ArrowRight: 0 → 1.
            let r = dispatch(&scope, &ctrl, &{
                let __w606_input_0 = Key::ArrowRight;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            openapp_signals::SignalRuntime::flush();
            assert_eq!(r, EventResult::Handled, "SEG-A: ArrowRight is Handled");
            assert_eq!(
                selected.peek(),
                1,
                "SEG-A: ArrowRight on a focused SegmentedControl advances the \
                 selection (0→1). Pre-fix `handle` had only a MouseUp arm — the \
                 KeyDown did NOTHING. AP#18: revert the KeyDown arm → RED."
            );
            // U4-10: an out-of-axis arrow is ignored and preserves selection.
            assert_eq!(
                dispatch(
                    &scope,
                    &ctrl,
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::ArrowDown,
                        modifiers: Modifiers::NONE,
                        repeat: false
                    }
                    .build()
                ),
                EventResult::Ignored
            );
            assert_eq!(selected.peek(), 1);
            // ArrowRight advances again on the declared axis: 1 → 2.
            let _ = dispatch(&scope, &ctrl, &{
                let __w606_input_0 = Key::ArrowRight;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            openapp_signals::SignalRuntime::flush();
            assert_eq!(selected.peek(), 2, "SEG-A: ArrowRight advances 1→2");
            // ArrowRight at the LAST segment CLAMPS (no wrap): stays 2.
            let r = dispatch(&scope, &ctrl, &{
                let __w606_input_0 = Key::ArrowRight;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                r,
                EventResult::Handled,
                "SEG-A: ArrowRight at the last segment is still Handled (the \
                 control owns the key even on a clamp no-op)"
            );
            assert_eq!(
                selected.peek(),
                2,
                "SEG-A: ArrowRight at the LAST segment CLAMPS (stays 2, no wrap \
                 to 0) — the macOS NSSegmentedControl convention."
            );

            // on_change fired exactly once per REAL change (0→1, 1→2); the
            // terminal clamp fired nothing (no-op gate).
            assert_eq!(
                spy.borrow().as_slice(),
                &[1, 2],
                "SEG-A: on_change fires exactly once per change; the terminal \
                 clamp is a no-op. Got {:?}.",
                spy.borrow()
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// SEG (B) — ArrowLeft/ArrowUp retreat and CLAMP at the first segment.
// ─────────────────────────────────────────────────────────────────────────
// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=SegmentedControl::handle KeyDown(ArrowLeft/ArrowUp) → select_index(prev.saturating) — observed selected value; AP#18: revert the KeyDown arm → RED
#[test]
fn seg_arrow_left_retreats_and_clamps_at_start() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let spy = new_spy();
            let (ctrl, selected, _watch) = three_segment(spy.clone());
            // Jump to the end first via End.
            let _ = dispatch(&scope, &ctrl, &{
                let __w606_input_0 = Key::End;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            openapp_signals::SignalRuntime::flush();
            assert_eq!(selected.peek(), 2, "SEG-B: End jumps to the last segment");

            // ArrowLeft: 2 → 1.
            let _ = dispatch(&scope, &ctrl, &{
                let __w606_input_0 = Key::ArrowLeft;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            openapp_signals::SignalRuntime::flush();
            assert_eq!(selected.peek(), 1, "SEG-B: ArrowLeft retreats 2→1");
            // U4-10: an out-of-axis arrow is ignored and preserves selection.
            assert_eq!(
                dispatch(
                    &scope,
                    &ctrl,
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::ArrowUp,
                        modifiers: Modifiers::NONE,
                        repeat: false
                    }
                    .build()
                ),
                EventResult::Ignored
            );
            assert_eq!(selected.peek(), 1);
            // ArrowLeft retreats again on the declared axis: 1 → 0.
            let _ = dispatch(&scope, &ctrl, &{
                let __w606_input_0 = Key::ArrowLeft;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            openapp_signals::SignalRuntime::flush();
            assert_eq!(selected.peek(), 0, "SEG-B: ArrowLeft retreats 1→0");
            // ArrowLeft at the FIRST segment CLAMPS (no wrap): stays 0.
            let _ = dispatch(&scope, &ctrl, &{
                let __w606_input_0 = Key::ArrowLeft;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                selected.peek(),
                0,
                "SEG-B: ArrowLeft at the FIRST segment CLAMPS (stays 0, no wrap \
                 to last)."
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// SEG (C) — Home/End jump to first/last.
// ─────────────────────────────────────────────────────────────────────────
// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=SegmentedControl::handle KeyDown(Home/End) → select_index(0 / last) — observed selected value; AP#18: revert the KeyDown arm → RED
#[test]
fn seg_home_end_jump_to_first_and_last() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let spy = new_spy();
            let (ctrl, selected, _watch) = three_segment(spy.clone());
            // End → last (2).
            let r = dispatch(&scope, &ctrl, &{
                let __w606_input_0 = Key::End;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            openapp_signals::SignalRuntime::flush();
            assert_eq!(r, EventResult::Handled, "SEG-C: End is Handled");
            assert_eq!(
                selected.peek(),
                2,
                "SEG-C: End jumps to the last segment (2)"
            );
            // Home → first (0).
            let r = dispatch(&scope, &ctrl, &{
                let __w606_input_0 = Key::Home;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            openapp_signals::SignalRuntime::flush();
            assert_eq!(r, EventResult::Handled, "SEG-C: Home is Handled");
            assert_eq!(
                selected.peek(),
                0,
                "SEG-C: Home jumps to the first segment (0)"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// SEG (D) — a `.disabled(true)` control IGNORES arrows (inert).
// ─────────────────────────────────────────────────────────────────────────
// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=SegmentedControl::handle disabled gate (self.is_disabled.get()) blocks the KeyDown arm — observed selected value unchanged + EventResult::Ignored; AP#18: revert the disabled gate → RED
#[test]
fn seg_disabled_control_ignores_arrows() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let spy = new_spy();
            let selected: Signal<i32> = Signal::new(0);
            let _watch = watch_into(&selected, spy.clone());
            let ctrl = segmented_control(selected.clone())
                .segment(0, "All")
                .segment(1, "Active")
                .segment(2, "Done")
                .disabled(true);

            let r = dispatch(&scope, &ctrl, &{
                let __w606_input_0 = Key::ArrowRight;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                r,
                EventResult::Ignored,
                "SEG-D: a disabled SegmentedControl IGNORES an ArrowRight KeyDown"
            );
            assert_eq!(
                selected.peek(),
                0,
                "SEG-D: a disabled control's selection stays put under ArrowRight. \
                 AP#18: revert the disabled gate → this RE-REDs."
            );
            assert!(
                spy.borrow().is_empty(),
                "SEG-D: a disabled control fires no on_change. Got {:?}.",
                spy.borrow()
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// SEG (E) — MOUSE-PATH CONTROL ARM (no regression): a MouseUp on a
//   different segment still selects it through the real runtime pipeline.
// ─────────────────────────────────────────────────────────────────────────
// SEAM-TEST-TAXONOMY: kind=regression-guard; mechanism=SegmentedControl::handle MouseUp arm still selects the hit segment — observed selected value through runtime dispatch; AP#18: n/a (guards the pre-existing pointer path)
#[test]
fn seg_mouse_path_still_selects_no_regression() {
    on_main(|| {
        let runtime_seed = NonZeroU64::new(7711).unwrap();
        let mut runtime = Runtime::new(WindowId::from_raw(runtime_seed));
        let spy = new_spy();
        let (ctrl, selected, _watch) = runtime.scope_run(|| {
            let selected: Signal<i32> = Signal::new(0);
            let watch = watch_into(&selected, spy.clone());
            let ctrl: SegmentedControl<i32> = segmented_control(selected.clone())
                .segment(0, "All")
                .segment(1, "Active")
                .segment(2, "Done");
            (ctrl, selected, watch)
        });
        let (id, _h) = runtime.insert_dyn_scoped(Box::new(ctrl));
        runtime.set_root(id);
        runtime.layout(Size {
            width: 240.0,
            height: 28.0,
        });
        let mut painter = MockPainter::new();
        runtime.paint(&mut painter as &mut dyn Painter);

        // Click segment 2: seg_width = 240/3 = 80, so x ∈ [160, 240); pick 200.
        let p = openapp_geo::space::Point::new(200.0, 14.0);
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: p,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        openapp_signals::SignalRuntime::flush();
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: p,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        openapp_signals::SignalRuntime::flush();
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: p,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            selected.peek(),
            2,
            "SEG-E: a MouseUp on segment 2 still selects it (pointer path \
             untouched by the KeyDown addition)."
        );
        assert_eq!(
            spy.borrow().as_slice(),
            &[2],
            "SEG-E: the mouse selection fires on_change exactly once. Got {:?}.",
            spy.borrow()
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// SEG (F) — a real ArrowRight KeyDown routed through the runtime to the
//   focused control moves the selection (proves the KeyDown arm is wired
//   into the live dispatch pipeline, not just reachable via a bare EventCtx).
// ─────────────────────────────────────────────────────────────────────────
// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=SegmentedControl::handle KeyDown(ArrowRight) reached through runtime key routing to the focused control — observed selected value advances; AP#18: revert the KeyDown arm → RED
#[test]
fn seg_runtime_arrow_right_moves_selection() {
    on_main(|| {
        let runtime_seed = NonZeroU64::new(7712).unwrap();
        let mut runtime = Runtime::new(WindowId::from_raw(runtime_seed));
        let (ctrl, selected) = runtime.scope_run(|| {
            let selected: Signal<i32> = Signal::new(0);
            let ctrl: SegmentedControl<i32> = segmented_control(selected.clone())
                .segment(0, "All")
                .segment(1, "Active")
                .segment(2, "Done");
            (ctrl, selected)
        });
        let (id, _h) = runtime.insert_dyn_scoped(Box::new(ctrl));
        runtime.set_root(id);
        runtime.layout(Size {
            width: 240.0,
            height: 28.0,
        });
        let mut painter = MockPainter::new();
        runtime.paint(&mut painter as &mut dyn Painter);

        // Click the CURRENT segment 0 (a no-op select, but MouseDown focuses
        // the control). Segment 0 is x ∈ [0, 80); pick 40.
        let p = openapp_geo::space::Point::new(40.0, 14.0);
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: p,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        openapp_signals::SignalRuntime::flush();
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: p,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        openapp_signals::SignalRuntime::flush();
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: p,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            selected.peek(),
            0,
            "SEG-F: click on segment 0 is a no-op select"
        );

        // ArrowRight routed to the focused control → 0 → 1.
        let _ = runtime.dispatch_event(&{
            let __w606_input_0 = Key::ArrowRight;
            let k: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            selected.peek(),
            1,
            "SEG-F: an ArrowRight KeyDown routed through the runtime to the \
             focused SegmentedControl advances the selection (0→1)."
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// CHIP (A) — Space/Enter on a clickable chip fires on_click.
// ─────────────────────────────────────────────────────────────────────────
// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=Chip::handle KeyDown(Space/Enter) fires on_click — observed spy counter; AP#18: revert the KeyDown arm → RED
#[test]
fn chip_space_enter_fires_on_click() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let clicks = Rc::new(Cell::new(0u32));
            let c = clicks.clone();
            let ch = chip("work".to_string());
            let _sub_ch_clicked = ch.clicked().subscribe(move |_| c.set(c.get() + 1));

            let r = dispatch(&scope, &ch, &{
                let __w606_input_0 = Key::Space;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                r,
                EventResult::Handled,
                "CHIP-A: Space on a clickable chip is Handled"
            );
            assert_eq!(
                clicks.get(),
                1,
                "CHIP-A: Space fires on_click. Pre-fix `Chip::handle` had only a \
                 MouseUp arm. AP#18: revert the KeyDown arm → RED."
            );
            let _ = dispatch(&scope, &ch, &{
                let __w606_input_0 = Key::Enter;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            openapp_signals::SignalRuntime::flush();
            assert_eq!(clicks.get(), 2, "CHIP-A: Enter also fires on_click");
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// CHIP (B) — Space/Enter on a removable, NON-clickable chip fires on_remove
//   (primary activation falls back to remove).
// ─────────────────────────────────────────────────────────────────────────
// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=Chip::handle KeyDown(Space/Enter) falls back to on_remove when no on_click — observed spy counter; AP#18: revert the KeyDown arm → RED
#[test]
fn chip_space_enter_fires_remove_when_not_clickable() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let removes = Rc::new(Cell::new(0u32));
            let r = removes.clone();
            let ch = chip("tag".to_string()).removable(true);
            let _sub_ch_removed = ch.removed().subscribe(move |_| r.set(r.get() + 1));

            let res = dispatch(&scope, &ch, &{
                let __w606_input_0 = Key::Enter;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            openapp_signals::SignalRuntime::flush();
            assert_eq!(res, EventResult::Handled, "CHIP-B: Enter is Handled");
            assert_eq!(
                removes.get(),
                1,
                "CHIP-B: Space/Enter on a removable NON-clickable chip fires \
                 on_remove (primary activation falls back to remove)."
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// CHIP (C) — Delete/Backspace fires on_remove on a removable chip that ALSO
//   has on_click (Space/Enter → click; Delete → remove — token-field convention).
// ─────────────────────────────────────────────────────────────────────────
// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=Chip::handle KeyDown(Delete/Backspace) fires on_remove even when on_click owns Space/Enter — observed dual spies; AP#18: revert the KeyDown arm → RED
#[test]
fn chip_delete_fires_remove_while_space_fires_click() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let clicks = Rc::new(Cell::new(0u32));
            let removes = Rc::new(Cell::new(0u32));
            let c = clicks.clone();
            let r = removes.clone();
            let ch = chip("token".to_string()).removable(true);
            let _sub_ch_removed = ch.removed().subscribe(move |_| r.set(r.get() + 1));
            let _sub_ch_clicked = ch.clicked().subscribe(move |_| c.set(c.get() + 1));

            // Space → click (primary), NOT remove.
            let _ = dispatch(&scope, &ch, &{
                let __w606_input_0 = Key::Space;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                clicks.get(),
                1,
                "CHIP-C: Space fires on_click (primary action)"
            );
            assert_eq!(removes.get(), 0, "CHIP-C: Space does NOT fire on_remove");

            // Delete → remove.
            let res = dispatch(&scope, &ch, &{
                let __w606_input_0 = Key::Delete;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            openapp_signals::SignalRuntime::flush();
            assert_eq!(res, EventResult::Handled, "CHIP-C: Delete is Handled");
            assert_eq!(removes.get(), 1, "CHIP-C: Delete fires on_remove");
            // Backspace → remove.
            let _ = dispatch(&scope, &ch, &{
                let __w606_input_0 = Key::Backspace;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            openapp_signals::SignalRuntime::flush();
            assert_eq!(removes.get(), 2, "CHIP-C: Backspace also fires on_remove");
            assert_eq!(
                clicks.get(),
                1,
                "CHIP-C: Delete/Backspace never fire on_click"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// CHIP (D) — a `.disabled(true)` chip IGNORES Space/Enter/Delete (inert).
// ─────────────────────────────────────────────────────────────────────────
// SEAM-TEST-TAXONOMY: kind=ship-gate; mechanism=Chip::handle disabled gate blocks the KeyDown arm — observed spies stay 0 + EventResult::Ignored; AP#18: revert the disabled gate → RED
#[test]
fn chip_disabled_control_ignores_keys() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let clicks = Rc::new(Cell::new(0u32));
            let removes = Rc::new(Cell::new(0u32));
            let c = clicks.clone();
            let r = removes.clone();
            let ch = chip("x".to_string()).removable(true).disabled(true);
            let _sub_ch_removed = ch.removed().subscribe(move |_| r.set(r.get() + 1));
            let _sub_ch_clicked = ch.clicked().subscribe(move |_| c.set(c.get() + 1));

            let res = dispatch(&scope, &ch, &{
                let __w606_input_0 = Key::Space;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                res,
                EventResult::Ignored,
                "CHIP-D: a disabled chip IGNORES Space"
            );
            let _ = dispatch(&scope, &ch, &{
                let __w606_input_0 = Key::Delete;
                let k: Key = __w606_input_0;
                openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()
            });
            openapp_signals::SignalRuntime::flush();
            assert_eq!(clicks.get(), 0, "CHIP-D: a disabled chip fires no on_click");
            assert_eq!(
                removes.get(),
                0,
                "CHIP-D: a disabled chip fires no on_remove"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// CHIP (E) — MOUSE-PATH CONTROL ARM (no regression): a MouseUp on the chip
//   body still fires on_click.
// ─────────────────────────────────────────────────────────────────────────
// SEAM-TEST-TAXONOMY: kind=regression-guard; mechanism=Chip::handle MouseUp body arm still fires on_click — observed spy through a bare EventCtx MouseUp after a paint; AP#18: n/a (guards the pre-existing pointer path)
#[test]
fn chip_mouse_path_still_clicks_no_regression() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let clicks = Rc::new(Cell::new(0u32));
            let c = clicks.clone();
            let mut ch = chip("hit".to_string());
            let _sub_ch_clicked = ch.clicked().subscribe(move |_| c.set(c.get() + 1));

            // b46801d00 moved the chip's MouseUp body hit-test off the
            // paint-stamped bounds and onto the runtime-published
            // `geometry_bounds` signal (chip_widget.rs:693, `local_peek`). A
            // detached fixture that only paints never binds it, so the body
            // hit-test read an empty rect and the release bubbled (Ignored).
            // Bind + prepare geometry the sanctioned way
            // (docs/geometry-implementation-report.md) before painting.
            // Assertions unchanged.
            let _bounds_source = crate::common::prepare_widget_geometry(&mut ch, BOUNDS);

            // Paint to populate cached_bounds (the MouseUp body hit-test reads it).
            let arena = openapp_widget::WidgetArena::new();
            let theme = openapp_style::Theme::light();
            let mut painter = MockPainter::new();
            {
                let wid = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
                let mut pctx = openapp_widgets_testkit::themed_paint_ctx(
                    &mut painter as &mut dyn Painter,
                    &theme,
                    1.0,
                    wid,
                    &arena,
                );
                ch.paint(&mut pctx, BOUNDS);
            }
            // MouseUp squarely inside the chip body.
            let up = openapp_platform::input_recipe::MouseUp {
                pos: openapp_geo::space::Point::new(20.0, 14.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build();
            let res = dispatch(&scope, &ch, &up);
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                res,
                EventResult::Handled,
                "CHIP-E: a body MouseUp is Handled"
            );
            assert_eq!(
                clicks.get(),
                1,
                "CHIP-E: a MouseUp on the chip body still fires on_click (pointer \
                 path untouched by the KeyDown addition)."
            );
        });
    });
}

// Anchor the `Chip` type import (used only in type-annotated bindings above
// through the free `chip(..)` constructor).
#[allow(dead_code)]
fn _chip_type_anchor(_c: Chip) {}
