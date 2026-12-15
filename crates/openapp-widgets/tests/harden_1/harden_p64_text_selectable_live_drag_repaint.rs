//! **phase6.4-airtight [TEXT] bug #14 (P1) — selectable drag highlight
//! repaints LIVE during the drag.** RED-first, band-aid-immune.
//!
//! # The bug
//!
//! A `.selectable(true)` Text's drag-highlight never repaints LIVE during the
//! drag: the `MouseMove` arm writes a plain `RefCell` selection and returns
//! `Handled`, but never marks paint-dirty / writes a `Signal`, so the runtime
//! schedules NO repaint on a same-widget `MouseMove` (it only repaints on the
//! `MouseDown`/`MouseUp` that flip pseudo-state bits). The highlight is frozen
//! at the press position and only "snaps" to the final selection after a later
//! frame is forced by some other cause.
//!
//! # The fix (the Slider precedent)
//!
//! Back the selection with a `Signal<Option<(usize, usize)>>` read via
//! `.get()` in `paint` (so the drag write subscribes/dirties) and `.set()` in
//! the `MouseMove` arm — exactly like `Slider`'s drag writing `self.value
//! .set()`.
//!
//! # Band-aid-immune observable — the REAL Runtime event loop
//!
//! This drives a press + several `MouseMove`s through the GENUINE
//! `Runtime::dispatch_event` loop (NOT bare `EventCtx` + one manual paint).
//! The load-bearing, band-aid-immune assertion is:
//!   * On a `MouseMove` that does NOT flip any pseudo-state bit (the second
//!     and later moves of a held drag — the pressed widget's `ACTIVE` bit is
//!     already set, so the runtime's own HOVER/ACTIVE transition no longer
//!     marks paint-dirty), `Runtime::needs_redraw()` MUST still be TRUE,
//!     because the selection extension wrote a subscribed `Signal::set` that
//!     dirtied the widget. Pre-fix the plain `RefCell` write enqueues no
//!     signal-dirty, the stable-`ACTIVE` move marks nothing, so
//!     `needs_redraw()` is FALSE — a real app would never repaint the growing
//!     highlight mid-drag.
//!
//! Corroborating (non-vacuity) checks: a highlight IS painted mid-drag, and
//! it GROWS across the moves. (The grow check alone is NOT band-aid-immune —
//! a frame painted manually re-reads the `RefCell` — so it backs, not
//! replaces, the `needs_redraw()` scheduling seam.)
//!
//! `needs_redraw()` reads the arena's `paint_dirty`/`layout_dirty` bits, which
//! `apply_pending_signal_dirty` flips ONLY from a subscribed `Signal::set`.
//! So a band-aid that just re-reads the `RefCell` in paint (the pre-fix shape)
//! cannot green the stable-`ACTIVE`-move assertion.
//!
//! # AP#18 revert-replay
//!
//! Reverting the selection→Signal (back to a plain `RefCell` written without a
//! `.set()`) re-freezes the highlight: `needs_redraw()` is false after a
//! `MouseMove`, so assertion (1) re-fails.
//!
//! DO NOT delete, #[ignore], or weaken this test.

#[allow(unused_imports)]
use crate::common;

use std::num::NonZeroU64;

use openapp_geo::{Point, Size};
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::SignalScope;
use openapp_widget::Runtime;
use openapp_widgets::text;
use openapp_widgets::Styled; // CARD A7 — text-family style-PROPERTY builders come from this trait

use common::on_main;

// The content must be WIDER than `BOX_W` (14px font ⇒ this ~66-char line shapes
// past 320px) so the three drag moves below (at BOX_W/3, 5·BOX_W/6, BOX_W-4)
// each land on a DISTINCT glyph byte INSIDE the text. The selection write is
// `Signal::set_if_changed` (selection-lane standardization, 80967540b), and
// docs/selection-unification-plan.md is explicit: "No-op movement inside the
// same selection must not enqueue paint/work." A shorter line (the pre-D9
// "Selectable text content for live drag" was ~218px) let the 5·BOX_W/6 and
// BOX_W-4 moves BOTH clamp past the text end to the SAME final byte, so move #3
// was a legitimate no-op that correctly scheduled no repaint — the witness was
// asserting the retired unconditional-`set` wake. Widening the line keeps the
// REAL contract intact (a move that CHANGES the selection schedules a repaint
// and grows the highlight live) while honoring the documented no-op-skip.
const CONTENT: &str = "Selectable text content that runs on well past the visible box width here";
const BOX_W: f32 = 320.0;
const BOX_H: f32 = 24.0;
const SURFACE_W: f32 = 360.0;
const SURFACE_H: f32 = 48.0;
const FONT: f32 = 14.0;

/// Total painted selection-highlight width (sum of fill_rect widths) in a
/// fresh frame. The paragraph glyph draw is a `draw_paragraph`, not a
/// `fill_rect`, so a Text with no selection records zero highlight width.
fn highlight_span(runtime: &mut Runtime) -> f32 {
    let mut mock = MockPainter::new();
    runtime.paint(&mut mock);
    mock.calls
        .iter()
        .filter_map(|c| c.rect())
        .map(|r| r.size.width.max(0.0))
        .sum()
}

#[test]
fn p64_selectable_drag_schedules_repaint_and_grows_highlight_live() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let widget = text(CONTENT).font_size(FONT).selectable(true);

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(9614).unwrap()));
            let (id, _h) = runtime.insert_dyn_scoped(Box::new(widget));
            runtime.set_root(id);
            runtime.layout(Size {
                width: SURFACE_W,
                height: SURFACE_H,
            });

            // Frame 0: paint once so the widget caches its bounds + subscribes
            // its selection signal under this window's owner. No selection yet.
            let h0 = highlight_span(&mut runtime);
            assert_eq!(
                h0, 0.0,
                "pre-drag selectable Text must paint zero highlight width; got {h0}"
            );

            // PRESS near the left edge: anchor the selection (empty so far).
            // This sets the pressed widget's ACTIVE pseudo-state bit.
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(4.0, BOX_H / 2.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );
            runtime.drain_pending_signal_dirty();
            let _press_frame = highlight_span(&mut runtime);

            // MOVE #1: drag to ~1/3 across. This move may ALSO flip the
            // runtime's own HOVER/ACTIVE transition (the FIRST move after the
            // press), which marks paint-dirty independently of our selection
            // signal — so we do NOT assert needs_redraw() here (it is not
            // band-aid-immune on the transition move). We only establish that
            // a highlight is now painted mid-drag.
            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = BOX_W / 3.0;
                let x: f32 = __w606_input_0;

                openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(x, BOX_H / 2.0),
                    modifiers: Modifiers::default(),
                }
                .build()
            });
            runtime.drain_pending_signal_dirty();
            let h1 = highlight_span(&mut runtime);
            assert!(
                h1 > 0.0,
                "BUG #14 WITNESS: a highlight must be painted MID-drag (after \
                 MouseMove #1), not only after MouseUp; got highlight width {h1}"
            );

            // MOVE #2: drag further (~5/6 across). The pressed widget's ACTIVE
            // bit is ALREADY set, so the runtime's own HOVER/ACTIVE transition
            // marks NOTHING on this move — the ONLY thing that can dirty the
            // widget is the selection `Signal::set`. THE LOAD-BEARING,
            // BAND-AID-IMMUNE SEAM: needs_redraw() must be true.
            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = BOX_W * 5.0 / 6.0;
                let x: f32 = __w606_input_0;

                openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(x, BOX_H / 2.0),
                    modifiers: Modifiers::default(),
                }
                .build()
            });
            runtime.drain_pending_signal_dirty();
            assert!(
                runtime.needs_redraw(),
                "BUG #14 WITNESS (a stable-ACTIVE drag MouseMove must schedule \
                 a repaint): after the second MouseMove of a held selectable \
                 Text drag — where no pseudo-state bit flips — the runtime \
                 reports needs_redraw()==false. The selection write is a plain \
                 RefCell that marks no widget dirty, so a real app would never \
                 repaint the growing highlight mid-drag."
            );
            let h2 = highlight_span(&mut runtime);
            assert!(
                h2 > h1 + 1.0,
                "BUG #14 WITNESS (highlight must GROW live across the drag): \
                 MouseMove #2 painted total highlight width {h2}, not wider \
                 than MouseMove #1's {h1} — the live drag is not extending the \
                 painted selection."
            );

            // MOVE #3: nudge once more (still stable ACTIVE). Reconfirm the
            // scheduling seam on a second stable-ACTIVE move so the assertion
            // is not a one-off.
            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = BOX_W - 4.0;
                let x: f32 = __w606_input_0;

                openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(x, BOX_H / 2.0),
                    modifiers: Modifiers::default(),
                }
                .build()
            });
            runtime.drain_pending_signal_dirty();
            assert!(
                runtime.needs_redraw(),
                "BUG #14 WITNESS: a third (stable-ACTIVE) drag MouseMove must \
                 also schedule a repaint (needs_redraw()==true)."
            );
            let h3 = highlight_span(&mut runtime);
            assert!(
                h3 >= h2 - 1.0,
                "the highlight must not shrink as the drag extends further; \
                 got h3={h3} < h2={h2}"
            );

            // RELEASE: finalize. The selection (and its highlight) persists.
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: Point::new(BOX_W - 4.0, BOX_H / 2.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            runtime.drain_pending_signal_dirty();
            let h_final = highlight_span(&mut runtime);
            assert!(
                (h_final - h3).abs() <= 2.0,
                "after release the highlight must persist at the final span \
                 (~{h3}px); got {h_final}px"
            );
        });
    });
}
