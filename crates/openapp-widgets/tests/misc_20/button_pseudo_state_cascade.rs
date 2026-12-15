//! PLAN §8.2 style #2 — pseudo-state additive cascade RUNTIME test
//! against [`Button`].
//!
//! Per Phase 1 INDEX line 102 (Pattern C cross-card seam): P1.2
//! (`openapp-style`) ships the pure cascade-merge function
//! [`openapp_style::apply_pseudo_states`] with unit tests on the
//! function in isolation; **P1.10 (this card) ships the runtime
//! integration test** that drives the function through Button's
//! `is_hovered` / `is_pressed` signals.
//!
//! The "additive" semantics tested here: when both hover and active
//! states are set with overlapping `Some(_)` opacity overrides, the
//! later-in-cascade-order overlay wins per ARCH §8.4:1471–1481
//! (base → hover → focus → active → disabled). A non-additive
//! "winner-takes-all" implementation would always pick a single base;
//! a "mask" implementation would drop overlays entirely. This test
//! refutes both failure modes by pinning the resolved numeric values
//! against the canonical cascade-overlay arithmetic.

use std::num::NonZeroU64;

use openapp_geo::{Point, Size};
use openapp_platform::WindowId;
use openapp_platform::{Modifiers, MouseButton};
use openapp_signals::SignalScope;
use openapp_style::{ComputedStyle, Style, Styleable};
use openapp_widget::UiEvent;
use openapp_widget::{pseudo, Runtime};
use openapp_widgets::{button, Button};

use common::on_main;
#[allow(unused_imports)]
use openapp_widgets_testkit as common;

/// PLAN §8.2 style #2 — pseudo-state additive cascade is `additive`,
/// not winner-takes-all.
///
/// Setup:
/// - base style: opacity 0.5
/// - hover style: opacity 0.6  (overlays onto base when hovered)
/// - active style: opacity 0.7 (overlays onto base+hover when pressed)
///
/// Pinned numeric assertions per ARCH §8.4:1471–1481:
/// - hover only:        opacity == 0.6 (hover overlay wins over base)
/// - hover + active:    opacity == 0.7 (active overlay wins over hover)
///
/// The card verification protocol step 3 mandates that BOTH assertions
/// check NUMERIC opacity values, not just "non-zero" or "different from
/// base." The two numeric pins below satisfy that contract.
/// Helper — drive a Runtime with a sequence of events and return the
/// arena bits observed on the root widget post-dispatch.
///
/// **P3.7b shape.** The test builds two Button instances per case: one
/// is moved into the arena to drive runtime state transitions; the
/// other (constructed identically) stays free-standing so the test can
/// call `computed_style_for_test(&theme, bits, false)` on it — passing
/// the bits observed on the runtime's arena. This decoupling avoids
/// the `Box<dyn Widget>` → `Box<Button>` downcast through a
/// non-existent `into_any` trait method while still asserting on the
/// canonical post-P3.7b state-write path (runtime's 5 transition arms
/// own the arena bits; widgets consume them in paint).
fn drive_runtime_events(
    events: Vec<UiEvent>,
    btn: Button,
    seed: u64,
) -> openapp_widget::PseudoBits {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()));
    let (id, _h) = runtime.arena_mut().insert(Box::new(btn));
    runtime.set_root(id);
    runtime.layout(Size {
        width: 200.0,
        height: 60.0,
    });
    for e in events {
        let _ = runtime.dispatch_event(&e);
    }
    // p7-3-01b: bind the read so the `Ref` guard (a tail-expression
    // temporary) drops before the fn-local `runtime` does.
    runtime.arena().pseudo_state_bits(id)
}

/// Build a styled Button by cloning the field set the test uses.
fn build_styled_button(
    base_opacity: f32,
    hover_opacity: Option<f32>,
    focus_opacity: Option<f32>,
    active_opacity: Option<f32>,
) -> Button {
    let mut b = button("Test").style(Style::default().with_opacity(base_opacity));
    if let Some(o) = hover_opacity {
        b = b.hover_style(Style::default().with_opacity(o));
    }
    if let Some(o) = focus_opacity {
        b = b.focus_style(Style::default().with_opacity(o));
    }
    if let Some(o) = active_opacity {
        b = b.active_style(Style::default().with_opacity(o));
    }
    b
}

/// Build a Button whose `active_style` AND `disabled_style` set BOTH
/// `opacity` and `corner_radius`, with the disabled overlay OMITTING
/// `corner_radius` (`None`). This is the discriminating fixture for the
/// disabled-overrides-active half of the cascade invariant (ARCH §8.4
/// L2656 — disabled applied LAST). The `corner_radius` field is
/// load-bearing: because `disabled_style.corner_radius == None`,
/// `merge_overlay` preserves whatever the prior overlays left there
/// (cascade.rs:249, `unwrap_or(base)`). If the active overlay is NOT
/// suppressed when disabled (the perturbation that drops the
/// `!disabled &&` guard at button.rs:1080-1083), active's
/// `corner_radius = Some(20.0)` leaks through the disabled merge and the
/// resolved `corner_radius` becomes 20.0 instead of the base value.
fn build_disabled_overrides_active_button() -> Button {
    button("Test")
        .style(
            Style::default()
                .with_opacity(0.5)
                // base corner_radius at its explicit none (0.0): a user slot
                // overlays the stock slot per field (state-slot-overlay), so an
                // unset radius would keep the stock pack's radius.
                .with_corner_radius(0.0),
        )
        .active_style(Style::default().with_opacity(0.7).with_corner_radius(20.0))
        // corner_radius deliberately OMITTED (None) — see the doc
        // comment: this is what makes the active overlay's leaked
        // corner_radius observable under the dropped-guard
        // perturbation.
        .disabled_style(Style::default().with_opacity(0.3))
}

/// PLAN §8.2 style #2 — pseudo-state additive cascade is `additive`,
/// not winner-takes-all (P3.7b migration to runtime-driven flow).
///
/// Setup:
/// - base style: opacity 0.5
/// - hover style: opacity 0.6  (overlays onto base when hovered)
/// - active style: opacity 0.7 (overlays onto base+hover when pressed)
///
/// Pinned numeric assertions per ARCH §8.4:1471–1481:
/// - hover only:        opacity == 0.6 (hover overlay wins over base)
/// - hover + active:    opacity == 0.7 (active overlay wins over hover)
///
/// **P3.7b migration.** Pre-P3.7b this test called
/// `<Button as Widget>::handle(&btn, ..., MouseEnter)` directly
/// then read `btn.is_hovered_for_test()`. Post-P3.7b the canonical
/// state writers are the runtime's 5 transition arms, NOT Button's
/// own `handle` — Button no longer holds the state. The migration
/// drives MouseMove inside the button bounds (which flips HOVER) and
/// MouseDown (which flips ACTIVE), then reads the arena bits and
/// passes them into the P3.7b shape of `computed_style_for_test(parent,
/// bits, disabled)`.
/// The node's state-rung opacity for `bits` (card `w3-03`): what the runtime
/// composites the button's layer at — `Widget::state_opacity` over the stock
/// light pack and the button's own slots, `1.0` when no rung declares one.
fn rung_opacity(button: &Button, bits: openapp_widget::PseudoBits) -> f32 {
    openapp_widget::Widget::state_opacity(
        button,
        &openapp_style::Theme::light(),
        openapp_widget::PseudoStateRead::from_bits(bits),
    )
    .unwrap_or(1.0)
}

#[test]
fn pseudo_state_cascade_is_additive_not_winner_takes_all() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Cascade root: theme parent.
            let theme = ComputedStyle::root_default();

            // ── 1. Hover only ─────────────────────────────────────────
            let btn_in_arena = build_styled_button(0.5, Some(0.6), None, Some(0.7));
            let btn_free = build_styled_button(0.5, Some(0.6), None, Some(0.7));
            let bits = drive_runtime_events(
                vec![openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(100.0, 30.0),
                    modifiers: Modifiers::NONE,
                }
                .build()],
                btn_in_arena,
                2001,
            );
            assert_eq!(
                bits & pseudo::HOVER,
                pseudo::HOVER,
                "MouseMove should set arena HOVER bit"
            );
            // Card `w3-03`: a rung's opacity is the node's STATE layer, answered
            // by `Widget::state_opacity` over the same pack + bits the paint
            // resolves (the computed style carries none).
            let rung = rung_opacity(&btn_free, bits);
            assert!(
                (rung - 0.6).abs() < 0.001,
                "hover-only opacity should be 0.6, got {rung}"
            );

            // ── 2. Hover + active (MouseDown without leaving hover) ───
            let btn_in_arena2 = build_styled_button(0.5, Some(0.6), None, Some(0.7));
            let btn_free2 = build_styled_button(0.5, Some(0.6), None, Some(0.7));
            let bits = drive_runtime_events(
                vec![
                    openapp_platform::input_recipe::MouseMove {
                        pos: Point::new(100.0, 30.0),
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                    openapp_platform::input_recipe::MouseDown {
                        pos: Point::new(100.0, 30.0),
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                ],
                btn_in_arena2,
                2002,
            );
            assert_eq!(
                bits & pseudo::ACTIVE,
                pseudo::ACTIVE,
                "MouseDown should set arena ACTIVE bit"
            );
            assert_eq!(
                bits & pseudo::HOVER,
                pseudo::HOVER,
                "MouseDown does not clear HOVER bit"
            );
            let rung = rung_opacity(&btn_free2, bits);
            assert!(
                (rung - 0.7).abs() < 0.001,
                "hover+active opacity should be 0.7 (active later in cascade), got {rung}"
            );

            // ── 3. Focus + active overlap — active wins. ─────────────
            let scope_b = SignalScope::new();
            scope_b.run(|| {
                // Focus only: auto-focus via MouseDown (SA47 click-to-
                // focus path). Plain `UiEvent::FocusGained` dispatch
                // doesn't move the runtime's FocusManager — the
                // post-dispatch focus-comparison arm only flips the
                // FOCUS bit when `focus.focused()` actually changed,
                // which auto-focus-on-MouseDown drives.
                let btn2_arena = build_styled_button(0.50, None, Some(0.65), Some(0.80));
                let btn2_free = build_styled_button(0.50, None, Some(0.65), Some(0.80));
                let bits = drive_runtime_events(
                    vec![
                        // MouseDown + MouseUp completes the click cycle
                        // and lands focus on the Button via SA47.
                        openapp_platform::input_recipe::MouseDown {
                            pos: Point::new(100.0, 30.0),
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                        openapp_platform::input_recipe::MouseUp {
                            pos: Point::new(100.0, 30.0),
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    ],
                    btn2_arena,
                    2003,
                );
                assert_eq!(
                    bits & pseudo::FOCUS,
                    pseudo::FOCUS,
                    "Auto-focus-on-MouseDown should set arena FOCUS bit \
                     (SA47 click-to-focus). got bits = 0x{:02X}",
                    bits
                );
                let rung_f = rung_opacity(&btn2_free, bits);
                assert!(
                    (rung_f - 0.65).abs() < 0.001,
                    "focus-only opacity should be 0.65, got {rung_f}"
                );

                // Focus + active: MouseDown alone sets both ACTIVE and
                // FOCUS (auto-focus-on-MouseDown). Don't issue MouseUp
                // so ACTIVE stays set.
                let btn2b_arena = build_styled_button(0.50, None, Some(0.65), Some(0.80));
                let btn2b_free = build_styled_button(0.50, None, Some(0.65), Some(0.80));
                let bits = drive_runtime_events(
                    vec![
                        openapp_platform::input_recipe::MouseMove {
                            pos: Point::new(100.0, 30.0),
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                        openapp_platform::input_recipe::MouseDown {
                            pos: Point::new(100.0, 30.0),
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    ],
                    btn2b_arena,
                    2004,
                );
                assert_eq!(
                    bits & pseudo::ACTIVE,
                    pseudo::ACTIVE,
                    "MouseDown should set ACTIVE on focused button"
                );
                let rung_fa = rung_opacity(&btn2b_free, bits);
                assert!(
                    (rung_fa - 0.80).abs() < 0.001,
                    "focus+active opacity should be 0.80 (active later), got {rung_fa}"
                );

                // ── 4. disabled OVERRIDES active (ARCH §8.4 L2656). ──────
                // The first three subcases only ever pass `disabled=false`,
                // so the `!disabled &&` short-circuit guards at
                // button.rs:1080-1083 (and the disabled-applied-last fold
                // at cascade.rs:206-210) are never exercised. This subcase
                // drives ACTIVE into the arena bits, then resolves with
                // `disabled=true`, and asserts that the active overlay was
                // SUPPRESSED. The discriminator is `corner_radius`, NOT
                // opacity: because `disabled_style` sets `opacity=0.3` the
                // resolved opacity is 0.3 whether or not active ran first,
                // but `disabled_style` OMITS `corner_radius`, so if the
                // active overlay (`corner_radius=Some(20.0)`) is NOT
                // suppressed it leaks through the disabled merge.
                let btn_dis_arena = build_disabled_overrides_active_button();
                let btn_dis_free = build_disabled_overrides_active_button();
                let bits = drive_runtime_events(
                    vec![
                        openapp_platform::input_recipe::MouseMove {
                            pos: Point::new(100.0, 30.0),
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                        openapp_platform::input_recipe::MouseDown {
                            pos: Point::new(100.0, 30.0),
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    ],
                    btn_dis_arena,
                    2005,
                );
                assert_eq!(
                    bits & pseudo::ACTIVE,
                    pseudo::ACTIVE,
                    "MouseDown must set the arena ACTIVE bit so the \
                     disabled-overrides-active path is actually exercised"
                );
                let computed_dis =
                    btn_dis_free.computed_style_for_test(&theme, bits, /*disabled=*/ true);
                // Opacity collapses to the disabled overlay value (0.3)
                // regardless — disabled is applied last and sets opacity.
                let rung_dis = rung_opacity(&btn_dis_free, bits | pseudo::DISABLED);
                assert!(
                    (rung_dis - 0.3).abs() < 0.001,
                    "disabled overlay opacity (0.3) must win when disabled=true, got {rung_dis}"
                );
                // THE LOAD-BEARING GUARD: corner_radius must remain the
                // base/disabled value (0.0). If the `!disabled &&` active
                // guard is dropped, the active overlay's corner_radius
                // (20.0) leaks through the disabled merge (whose
                // corner_radius is None → preserve) and this fails.
                assert!(
                    (computed_dis.corner_radius - 0.0).abs() < 0.001,
                    "disabled=true must SUPPRESS the active overlay: \
                     corner_radius must stay the base value 0.0 (active's \
                     20.0 must NOT leak through the disabled-last merge). \
                     Got {}. A non-zero value means the `!disabled &&` \
                     active guard at button.rs:1080-1083 was dropped — \
                     ARCH §8.4 L2656 (disabled applied last) is violated.",
                    computed_dis.corner_radius
                );
            });
        });
    });
}
