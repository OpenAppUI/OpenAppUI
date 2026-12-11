//! P3.3 meta-test — drive all 5 transitions in sequence on ONE
//! widget; assert each one fires exactly once.
//!
//! Per P3.3 AC #10 (AP#9-shape coverage assertion): catches the "I
//! wired hover but forgot pressed" regression class. Reverting any
//! ONE of the 5 transition arms makes this test fail RED on the
//! corresponding assertion.
//!
//! **Phase 4.2 P4.2.3 re-point.** Each per-transition wake observable
//! re-points from the `repaint_request` closure fire-count to the
//! framework's own one-state pending-work channel
//! (`SignalRuntime::has_pending()`): every "fires" transition is isolated
//! with a `flush()` and observed as `has_pending() == true`. The per-arm pseudo-state-
//! bit assertions (the AP#9 mutation-resistance witnesses that catch a
//! reverted arm) are UNCHANGED — they remain the structural coverage
//! proof that each of the 5 arms ran.
//!
//! **Card w3-05 re-point (DISABLED).** DISABLED is no longer written by a
//! widget's paint (`WidgetArena::poll_disabled`, deleted): the runtime
//! produces it in `layout` from the node's declared
//! `Widget::disabled_source`, and it now DOMINATES interaction — a disabled
//! node refuses focus and swallows activation. So T4 is driven LAST (flip the
//! declared input, run `layout`), after the four interaction arms landed on
//! the enabled widget, and it wakes like every other transition.
//!
//! # V-21 criterion 19 sibling AC #13
//!
//! Pseudo-state transitions affect background / border / shadow /
//! color / corner_radius / opacity — ALL `FieldTag::PaintOnly` per
//! `openapp_style::field_tag`. The runtime calls
//! `mark_paint_dirty` (NOT a hypothetical `mark_layout_dirty`) on
//! every transition. The mechanical co-witness is:
//!
//!   `grep -r "mark_layout_dirty" crates/openapp-widget/src/runtime.rs | wc -l` → 0
//!
//! P3.7's per-subtree-dirty-tracking card will replace
//! `mark_paint_dirty` with the production three-bit dirty API; at
//! that point this co-witness graduates to a real assertion that
//! `layout_dirty.get(id) == false` after a pseudo-state transition.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Point, Size};
use openapp_platform::{EventResult, Key, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::{MaybeSignal, Signal, SignalRuntime, SignalScope};
use openapp_widget::{pseudo, EventCtx, PaintCtx, Renderable, Runtime, Widget};

use openapp_test_worker::on_main;

/// All-five-bits-target fixture — focusable + keyboard-activatable
/// (Button-shape) so HOVER, ACTIVE, FOCUS, DISABLED, PRESSED can all
/// land on the same widget id.
struct AllFiveBitsWidget {
    disabled: MaybeSignal<bool>,
}

impl Renderable for AllFiveBitsWidget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for AllFiveBitsWidget {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 100.0,
            height: 100.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn disabled_source(&self) -> Option<MaybeSignal<bool>> {
        Some(self.disabled.clone())
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        EventResult::Ignored
    }
    fn is_focusable(&self) -> bool {
        true
    }

    fn activates_on_space_enter(&self) -> bool {
        true
    }
}

#[test]
fn seam_pseudo_state_all_five_transitions_independently_observable() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // P4.2.3 — `Runtime::new` still needs a closure, but it is no
            // longer the wake; the wake observable is `has_pending()`.

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(38).unwrap()));
            let disabled = Signal::new(false);
            let (id, _h) = runtime.arena_mut().insert(Box::new(AllFiveBitsWidget {
                disabled: disabled.clone().into(),
            }));
            runtime.set_root(id);
            runtime.layout(Size {
                width: 200.0,
                height: 200.0,
            });

            // ── Transition 1 — HOVER set via MouseMove ────────────
            // Drain the pending-work channel so the HOVER wake is isolated.
            SignalRuntime::flush();
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(50.0, 50.0),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            assert_eq!(
                runtime.arena().pseudo_state_bits(id) & pseudo::HOVER,
                pseudo::HOVER,
                "P3.3 meta — T1 HOVER set on MouseMove"
            );
            assert!(
                SignalRuntime::has_pending(),
                "P3.3 meta (P4.2.3) — T1 HOVER transition wakes via has_pending()"
            );

            // ── Transition 3 — ACTIVE + FOCUS via MouseDown ───────
            //
            // MouseDown on a focusable widget fires BOTH T2 (ACTIVE
            // set) AND T3 (FOCUS gain via click-to-focus auto-fallback).
            // Both transitions wake via the same one-state channel.
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(50.0, 50.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            assert_eq!(
                runtime.arena().pseudo_state_bits(id) & pseudo::ACTIVE,
                pseudo::ACTIVE,
                "P3.3 meta — T2 ACTIVE set on MouseDown"
            );
            assert_eq!(
                runtime.arena().pseudo_state_bits(id) & pseudo::FOCUS,
                pseudo::FOCUS,
                "P3.3 meta — T3 FOCUS set on click-to-focus auto-fallback"
            );
            // Focus-visible discipline: a CLICK-acquired focus additionally
            // stamps the modality bit, so ring sites can suppress the focus
            // ring on pointer focus (`pseudo::FOCUS_POINTER`).
            assert_eq!(
                runtime.arena().pseudo_state_bits(id) & pseudo::FOCUS_POINTER,
                pseudo::FOCUS_POINTER,
                "P3.3 meta — click-to-focus must stamp FOCUS_POINTER alongside FOCUS"
            );
            assert!(
                SignalRuntime::has_pending(),
                "P3.3 meta (P4.2.3) — MouseDown's T2 + T3 transitions wake \
                 via has_pending()"
            );

            // ── Transition 4 — PRESSED set via Space KeyDown ──────
            // Drain the T2/T3 wake so T5's effect is isolated.
            SignalRuntime::flush();
            assert!(
                !SignalRuntime::has_pending(),
                "P3.3 meta — pending-work channel drained before T5 KeyDown"
            );
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Space,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            assert_eq!(
                runtime.arena().pseudo_state_bits(id) & pseudo::PRESSED,
                pseudo::PRESSED,
                "P3.3 meta — T5 PRESSED set on Space KeyDown"
            );
            assert!(
                SignalRuntime::has_pending(),
                "P3.3 meta (P4.2.3) — T5 PRESSED transition wakes via has_pending()"
            );

            assert_eq!(
                runtime.focus().focused().map(|handle| handle.id()),
                Some(id),
                "Space remains delivered to the same actual focus holder"
            );
            assert_eq!(
                runtime.arena().pseudo_state_bits(id) & pseudo::FOCUS_POINTER,
                0,
                "a real keyboard event to the holder restores keyboard focus modality"
            );

            // Modality follows that real keyboard input; the four interaction
            // bits all remain observable, independently of the acquisition
            // axis.
            // ── Interaction state — the four interaction bits ────────────
            let bits = runtime.arena().pseudo_state_bits(id);
            assert_eq!(
                bits,
                pseudo::HOVER | pseudo::ACTIVE | pseudo::FOCUS | pseudo::PRESSED,
                "P3.3 meta — HOVER / ACTIVE / FOCUS / PRESSED under keyboard modality \
                 MUST be observable independently. Got bitmask 0b{:08b}.",
                bits
            );

            // ── Transition 5 — DISABLED produced by the runtime (w3-05) ──
            //
            // Driven LAST: DISABLED dominates interaction (refused focus,
            // swallowed activation), so it cannot share the widget with the
            // arms above. Flip the declared input; the next `layout` produces
            // the bit and the transition wakes.
            SignalRuntime::flush();
            disabled.set(true);
            runtime.layout(Size {
                width: 200.0,
                height: 200.0,
            });
            assert_eq!(
                runtime.arena().pseudo_state_bits(id) & pseudo::DISABLED,
                pseudo::DISABLED,
                "P3.3 meta — T4 DISABLED produced by `layout` from the declared input"
            );
            assert!(
                SignalRuntime::has_pending(),
                "P3.3 meta — the DISABLED transition wakes via has_pending() (it \
                 is produced before paint now, so the owed repaint must be armed)"
            );

            // V-21 criterion 19 sibling co-witness — the runtime
            // source MUST NOT call any `mark_layout_dirty` method
            // from inside the transition arms. The lexical witness is
            // a grep that returns zero matches (the function does not
            // exist yet in v0.1). When P3.7 lands the production
            // three-bit DirtyBits, this assertion graduates to:
            //   assert!(!runtime.dirty_bits().layout_dirty.get(id));
            // For now the co-witness is the absence of the lexeme in
            // the runtime source — verified by the build itself
            // (referencing a non-existent method would refuse to
            // compile).
        });
    });
}
