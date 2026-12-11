//! ===========================================================================
//! Adversarial-conformance **Card S — Cell 2/3**: Text (selectable) × C2
//! (content Signal mutated under an ACTIVE pointer selection).
//! ===========================================================================
//!
//! # The adversarial condition (census C2 — snapshot / selection staleness)
//!
//!   > *Text (selectable) × C2 — content Signal changed while a pointer
//!   > selection is active (selection target mutated under the selection).*
//!
//! and the card's witness idiom:
//!
//!   > *Text: change the content Signal while a pointer selection is active.*
//!
//! # What the code does
//!
//! A `.selectable(true)` `Text` stores its selection as raw byte offsets
//! `(anchor, focus)` in a `Signal<Option<(usize, usize)>>`, produced by a live
//! drag over the CURRENT content. `Text::paint` re-derives a fresh
//! `LaidOutParagraph` from `self.content.get()` (the *new* content), then reads
//! `Text::selection_range()` — which returns the STORED offsets **unclamped** —
//! and hands that range to `LaidOutParagraph::selection_rects`.
//!
//! `selection_range()`'s own rustdoc claims: *"the range is valid for
//! `selection_rects` / substring slicing."* That is true only against the
//! content the drag ran over. When the bound content `Signal` is mutated to a
//! SHORTER string while the selection is active, the stored offsets exceed the
//! new content length, and `LaidOutParagraph::selection_rects` fires its
//! `debug_assert!(range.end <= text_len)` (paragraph.rs) — a paint-time panic
//! in debug builds; a silent out-of-bounds clamp in release. Either way the
//! painted selection GEOMETRY is incoherent: the widget never reconciles its
//! stored selection when the content changes underneath it.
//!
//! # Band-aid-immune observable
//!
//! Drive a REAL press+drag through `Runtime::dispatch_event` (the same loop the
//! sibling `harden_p64_text_selectable_live_drag_repaint` witness uses), then
//! mutate the bound `Signal<String>` to a shorter string, then repaint through
//! a `MockPainter`. The oracle is the DOCUMENTED coherence contract: the paint
//! must complete and the painted selection highlight must stay within the new
//! content's geometry. The current code violates it by panicking on the stale
//! out-of-bounds range.
//!
//! # Verdict: **RED_CODE**
//!
//! Divergence from the coherence contract (`selection_range` rustdoc + the
//! paint-time invariant). Doctrine proposal: on a content-`Signal` change a
//! selectable `Text` must CLAMP the stored selection to the new content length
//! (or CLEAR it) before it is threaded to `selection_rects` — mirroring the
//! TextField/CodeArea external-mutation caret-clamp discipline. This witness
//! asserts the documented coherent behavior and STAYS RED; it is the deliverable
//! (do NOT weaken it to green).
//!
//! DO NOT delete / `#[ignore]` / weaken this witness.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::num::NonZeroU64;
use std::panic::{catch_unwind, AssertUnwindSafe};

use openapp_geo::{Point, Size};
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::Runtime;
use openapp_widgets::text;
use openapp_widgets::Styled; // CARD A7 — text-family style-PROPERTY builders come from this trait

use common::on_main;

const LONG: &str = "Selectable content that gets truncated live";
const SHORT: &str = "hi";
const BOX_W: f32 = 320.0;
const BOX_H: f32 = 24.0;
const SURFACE_W: f32 = 360.0;
const SURFACE_H: f32 = 48.0;
const FONT: f32 = 14.0;

/// Total painted selection-highlight width (sum of `fill_rect` widths) in a
/// fresh frame — the geometry of the selection overlay. Glyphs draw as
/// `draw_paragraph`, not `fill_rect`, so a no-selection Text records zero.
fn highlight_span(mock: &MockPainter) -> f32 {
    mock.calls
        .iter()
        .filter_map(|c| c.rect())
        .map(|r| r.size.width.max(0.0))
        .sum()
}

fn paint_frame(runtime: &mut Runtime) -> MockPainter {
    let mut mock = MockPainter::new();
    runtime.paint(&mut mock);
    mock
}

#[test]
fn selectable_text_selection_stays_coherent_when_content_signal_shrinks() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Bind the selectable Text to a MUTABLE content Signal.
            let content = Signal::new(LONG.to_string());
            let widget = text(content.clone()).font_size(FONT).selectable(true);

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(9711).unwrap()));
            let (id, _h) = runtime.insert_dyn_scoped(Box::new(widget));
            runtime.set_root(id);
            runtime.layout(Size {
                width: SURFACE_W,
                height: SURFACE_H,
            });

            // Frame 0: paint once so the widget caches its bounds + laid-out
            // paragraph (the drag hit-test reads them) and subscribes the
            // selection signal. No selection yet → zero highlight.
            let f0 = paint_frame(&mut runtime);
            assert_eq!(
                highlight_span(&f0),
                0.0,
                "pre-drag selectable Text must paint zero highlight width"
            );

            // Press near the left edge, then drag to the right edge → select
            // (approximately) the WHOLE long string.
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
            let _ = runtime.dispatch_event(&{
                let __w606_input_0 = BOX_W / 2.0;
                let x: f32 = __w606_input_0;

                openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(x, BOX_H / 2.0),
                    modifiers: Modifiers::default(),
                }
                .build()
            });
            runtime.drain_pending_signal_dirty();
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
            let _ = runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: Point::new(BOX_W - 4.0, BOX_H / 2.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            runtime.drain_pending_signal_dirty();

            // A wide selection is now active (byte offsets spanning the long
            // content). Confirm the highlight is really painted before the
            // adversity — non-vacuity.
            let before = paint_frame(&mut runtime);
            let before_width = highlight_span(&before);
            assert!(
                before_width > 0.0,
                "precondition: an active selection must paint a highlight over \
                 the long content before the content mutation (got {before_width})"
            );

            // ── ADVERSITY: mutate the bound content Signal to a MUCH shorter
            // string WHILE the selection (byte offsets valid only against the
            // long content) is still active. ──────────────────────────────────
            content.set(SHORT.to_string());
            runtime.drain_pending_signal_dirty();

            // The documented coherence contract: the next paint must complete
            // and the painted selection must stay within the NEW content's
            // geometry. The current code threads the STALE (pre-mutation) byte
            // range into `LaidOutParagraph::selection_rects`, which is
            // out-of-bounds for the shrunk content.
            let after = catch_unwind(AssertUnwindSafe(|| paint_frame(&mut runtime)));

            assert!(
                after.is_ok(),
                "RED_CODE (C2 selection staleness): painting a selectable Text \
                 after its bound content Signal shrank UNDER an active selection \
                 panicked. The stored selection byte offsets — valid only \
                 against the pre-mutation content — were handed to \
                 LaidOutParagraph::selection_rects out of bounds \
                 (debug_assert!(range.end <= text_len)). Text::selection_range() \
                 returns the offsets unclamped and the widget never reconciles \
                 the selection on a content-Signal change, so the painted \
                 selection geometry is incoherent. selection_range()'s rustdoc \
                 (\"the range is valid for selection_rects / substring \
                 slicing\") is violated. Fix: clamp/clear the selection to the \
                 new content length on a content change."
            );

            // If the paint did NOT panic (release-mode silent clamp), the
            // coherence half still must hold: the highlight cannot exceed the
            // new (2-char) content's plausible width. A stale span the width of
            // the long string here would be the same defect surfacing visually.
            let after = after.expect("checked is_ok above");
            let after_width = highlight_span(&after);
            assert!(
                after_width <= 60.0,
                "RED_CODE (C2 selection staleness): after the content shrank to \
                 {SHORT:?}, the painted selection highlight is {after_width}px \
                 wide — far wider than the new 2-char content. The selection was \
                 not reconciled to the mutated content."
            );
        });
    });
}
