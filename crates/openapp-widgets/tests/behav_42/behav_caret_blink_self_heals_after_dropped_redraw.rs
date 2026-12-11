//! **INVARIANT C — BEHAVIORAL witness: a focused caret SELF-HEALS after
//! dropped / coalesced redraws.**
//!
//! ## What this pins
//!
//! The live caret flake's root cause is a DROPPED or COALESCED redraw: the OS
//! compositor can drop a `RedrawRequested`, so a fire-and-forget caret damage
//! (pushed once, drained once, off the per-widget model) would be lost forever
//! and the caret would stick. The landed fix makes the blink ride the field's
//! self-healing `paint_dirty` bit (the SAME path typing uses): the bit persists
//! until the field is actually painted, so the very next real frame re-damages
//! the caret and it reaches its correct on/off state.
//!
//! This witness makes that (otherwise non-deterministic) live hazard
//! DETERMINISTIC: `HeadlessHarness::skip_paint_for(n)` drops `n` paint passes
//! (the surface stays byte-identical) while the blink interval keeps firing the
//! toggle + marking the field dirty. On resume the persisted dirty bit forces a
//! repaint and the rendered caret must agree with the caret `visible` signal.
//!
//! ## Honesty caveat
//!
//! This tests the RECOVERY property, NOT OS-compositor non-determinism — the
//! true present-timing race is not reproducible headless. What it pins is: given
//! owed-but-undelivered toggles, the self-healing dirty-bit path DOES recover.
//!
//! ## Why it would be RED without the self-heal path
//!
//! If the blink did NOT mark the field `paint_dirty` (the fire-and-forget
//! explicit-rect path), the toggles owed during the skipped frames would never
//! re-damage on resume — the rendered caret would show the STALE state while the
//! `visible` signal advanced, so the band-vs-signal agreement fails. (AP#18:
//! reverting the `mark_paint_dirty` at runtime.rs `on_blink_tick` re-REDs this.)
//!
//! ## DO NOT WEAKEN
//!
//! Do not `#[ignore]`, do not relax the band-vs-signal equality, do not sample
//! a frame that was never skipped. The caret is placed at end-of-text so the
//! sampled band sits in empty space (no glyph ink to confound the presence
//! check); theme colors are hard-coded (SA31 light: white pill, black caret).

#![forbid(unsafe_code)]

use std::time::Duration;

use openapp_geo::{Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton};
use openapp_text::EditHistory;
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::WidgetApp;
use openapp_widgets::{column, row, text, text_field};

// ── on_main singleton-worker serializer (verbatim idiom). ──────────────────

use openapp_widgets_testkit::on_main;

const WIN: Size = Size {
    width: 1200.0,
    height: 900.0,
};

/// Advance up to 8 blink periods until the caret `visible` signal reads `want`.
/// Returns `true` on success.
fn advance_until_visible(
    h: &mut HeadlessHarness<WidgetApp>,
    visible: &openapp_signals::ReadSignal<bool>,
    want: bool,
) -> bool {
    for _ in 0..8 {
        let _ = h.advance(Duration::from_millis(600));
        if visible.peek() == want {
            return true;
        }
    }
    false
}

#[test]
fn caret_self_heals_after_two_dropped_redraws() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        openapp_text::install_default_text_model_registry_factory();

        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::new()));
        let handle = builder.handle();
        let field = builder.build();
        let body = || {
            WidgetApp::root(
                column().child(text("label")).child(
                    row()
                        .child(field)
                        .child(text("                                   ")),
                ),
            )
        };
        let app = WidgetApp::new_once(body);
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let field_id = handle.widget_id().expect("field minted a WidgetId");
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = field_id;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let field_id: WidgetId = __w606_input_1;

            let rect = h
                .widget_bounds(field_id)
                .expect("field must be laid out in its receiving window");
            let c = openapp_geo::space::Point::new(
                rect.origin.x + rect.size.width / 2.0,
                rect.origin.y + rect.size.height / 2.0,
            );
            for ev in [
                openapp_platform::input_recipe::MouseDown {
                    pos: c,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
                openapp_platform::input_recipe::MouseUp {
                    pos: c,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            ] {
                let _ = h.dispatch_event(&ev);
            }
            h.tick();
            rect
        };
        // Caret ends at end-of-text → the caret column sits in empty space to
        // the RIGHT of every glyph, so the sampled band is glyph-free.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "hello world";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let s: &str = __w606_input_1;

            for ch in s.chars() {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Character(ch.to_string()),
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput {
                        text: ch.to_string(),
                    }
                    .build(),
                );
            }
            h.tick();
        };

        let caret = handle.caret().expect("focused field has a Caret");
        let visible = caret.visible_signal();
        let (pw, _ph) = h.physical_size();

        // Capture REFERENCE framebuffers for the two real caret phases. The ONLY
        // thing that differs between an ON and an OFF frame is the caret ink, so
        // the differing pixels ARE the caret column (glyph ink is identical in
        // both, so it cancels out — no fragile glyph-vs-caret discrimination).
        assert!(
            advance_until_visible(&mut h, &visible, true),
            "caret must reach the visible=true phase"
        );
        let ref_on = h.framebuffer_rgba();

        assert!(
            advance_until_visible(&mut h, &visible, false),
            "caret must reach the visible=false phase"
        );
        let ref_off = h.framebuffer_rgba();

        // The caret column = the pixel indices that STRONGLY differ (>32/ch)
        // between the ON and OFF references — the caret ink flip (white pill ↔
        // black caret). A strong threshold excludes the ~1-LSB re-clear/AA noise
        // that ripples across the redrawn band frame-to-frame. There MUST be
        // some (the caret blinks).
        let strong = |a: &[u8], b: &[u8], i: usize| -> bool {
            (0..3)
                .map(|c| (a[i + c] as i32 - b[i + c] as i32).unsigned_abs())
                .max()
                .unwrap_or(0)
                > 32
        };
        let caret_pixels: Vec<usize> = (0..ref_on.len())
            .step_by(4)
            .filter(|&i| strong(&ref_on, &ref_off, i))
            .collect();
        assert!(
            !caret_pixels.is_empty(),
            "sanity: ON and OFF reference frames have no strong difference — the \
             caret never rendered, so the self-heal check would be vacuous"
        );
        // Diagnostic context: the caret column's x-range (physical).
        let (mut minx, mut maxx) = (u32::MAX, 0u32);
        for &i in &caret_pixels {
            let x = ((i / 4) % pw as usize) as u32;
            minx = minx.min(x);
            maxx = maxx.max(x);
        }

        // Helper: at the caret pixels, is `fb` CLOSE (≤32/ch, absorbing AA
        // noise) to `reference` everywhere? The caret pixels differ strongly
        // between the two references, so `fb` can be close to AT MOST one of
        // them — the one whose caret state it actually rendered.
        let close = |a: &[u8], b: &[u8], i: usize| -> bool {
            (0..3)
                .map(|c| (a[i + c] as i32 - b[i + c] as i32).unsigned_abs())
                .max()
                .unwrap_or(0)
                <= 32
        };
        let matches_ref = |fb: &[u8], reference: &[u8]| -> bool {
            caret_pixels.iter().all(|&i| close(fb, reference, i))
        };

        // Park the caret in a known ON phase, then DROP TWO redraws. The blink
        // interval still fires inside advance() (BEFORE the skipped tick),
        // toggling the signal + marking the field paint_dirty each time, but the
        // surface is frozen — the owed toggles accumulate.
        assert!(
            advance_until_visible(&mut h, &visible, true),
            "re-settle ON before the skip"
        );
        let v_before_skip = visible.peek();
        h.skip_paint_for(2);
        let _ = h.advance(Duration::from_millis(600));
        let _ = h.advance(Duration::from_millis(600));
        let v_after_skips = visible.peek();
        assert_eq!(
            v_before_skip, v_after_skips,
            "two toggles should return the signal to its pre-skip parity"
        );

        // Resume: a real (non-skipped) frame. The persisted paint_dirty bit
        // forces a repaint; the caret reaches its CURRENT visible state.
        let _ = h.advance(Duration::from_millis(600));
        let v_now = visible.peek();
        let fb_now = h.framebuffer_rgba();

        let on_match = matches_ref(&fb_now, &ref_on);
        let off_match = matches_ref(&fb_now, &ref_off);
        let rendered_visible = if on_match && !off_match {
            true
        } else if off_match && !on_match {
            false
        } else {
            panic!(
                "INVARIANT C — after dropped redraws the resumed caret column \
                 matched NEITHER reference cleanly (on_match={on_match}, \
                 off_match={off_match}); the caret painted a partial/garbled state. \
                 caret x-range=[{minx},{maxx}], signal={v_now}"
            )
        };

        assert_eq!(
            rendered_visible, v_now,
            "INVARIANT C — after dropped redraws, the RENDERED caret must SELF-HEAL \
             to match the `visible` signal. signal={v_now}, rendered={rendered_visible}, \
             caret x-range=[{minx},{maxx}]. If these disagree the caret stuck on the \
             stale frame — the self-healing paint_dirty path (mark_paint_dirty in \
             Runtime::on_blink_tick) is not recovering the owed toggles."
        );
    });
}
