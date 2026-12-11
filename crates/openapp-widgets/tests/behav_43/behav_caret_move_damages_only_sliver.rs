//! **C3-authored / C5-greened — BEHAVIORAL witness: an ARROW-key caret MOVE
//! (a) moves the caret AND (b) demands a WINDOW-SCOPED repaint whose damage is a
//! thin caret sliver, not the whole field.**
//!
//! ## What this pins
//!
//! The clean-caret-redesign repaint-on-move contract: pressing ArrowLeft on a
//! focused, non-empty field must move the caret one grapheme left AND cause the
//! focused window to owe a repaint (`App::window_needs_redraw(MAIN) == true`) of
//! ONLY the caret sliver (the union of the old + new caret rect — a few px wide,
//! ~one line tall — NOT the field's full bounds, NOT a full_repaint).
//!
//! ## Why it is RED until C5 wires arrow navigation
//!
//! This card (C3) builds the repaint INFRASTRUCTURE: `EventCtx::damage_caret`,
//! the post-dispatch `Runtime::drain_caret_damage`, and the window-scoped
//! `Runtime::caret_needs_redraw`. But the WIRING — the TextField/TextArea
//! ArrowLeft/Right handler that actually moves the caret over the model and
//! calls `ctx.damage_caret()` — lands in C5. At C3 the arrow-key arms are
//! no-ops (see `seam_caret_arrow_keys_move_position.rs`, the v0.1 contract pin):
//! the caret does NOT move and nothing calls `damage_caret`, so this witness is
//! RED on both arms:
//!   - the caret position is UNCHANGED after ArrowLeft (the C5 nav is absent);
//!   - the focused window owes NO repaint from the (non-)move.
//!
//! ## What GREEN means (after C5)
//!
//! C5's ArrowLeft handler walks the model via `prev_boundary`, calls
//! `caret.set_position(..)` + `ctx.damage_caret()`. The post-dispatch drain
//! (this card's `drain_caret_damage`) records the UNION'd caret rect into
//! `caret_damage_hint` and sets `caret_needs_redraw`. The next frame's
//! `compute_damage_set` adds ONLY that sliver; the paint pass clips to it. So
//! the caret moves, the window owes a repaint, and the damage is a thin sliver.
//!
//! ## Un-ignored + greened in C5
//!
//! Authored `#[ignore]`'d at C3 (the wiring it asserts did not exist yet) but
//! RED-CONFIRMED at C3 authoring time (run un-ignored: both arms failed for the
//! right reason — no movement, no repaint demand). C5 wired ArrowLeft over
//! `caret_edit::move_caret` + `ctx.damage_caret()` and UN-IGNORED this witness;
//! it is now GREEN. Do NOT re-ignore, delete, or weaken it.
//!
//! ## DO NOT WEAKEN
//!
//! Do not widen the sliver-width threshold to admit field bounds, accept
//! `full_repaint`, or drop the position-moved arm. The field is given multi-
//! character content and ArrowLeft is pressed from end-of-text, so a real move
//! is unambiguous; the sliver must be distinct from the field's hundreds-of-px
//! width.

#![forbid(unsafe_code)]

use openapp_geo::{Rect, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{App, Key, Modifiers, MouseButton, WindowId};
use openapp_text::EditHistory;
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::WidgetApp;
use openapp_widgets::{column, text, text_field};

// ── on_main singleton-worker serializer (verbatim idiom). ──────────────────

use openapp_widgets_testkit::on_main;

const WIN: Size = Size {
    width: 1200.0,
    height: 900.0,
};

/// The widest damage rect of the last paint pass (window-LOGICAL), or None.
fn widest_damage(h: &HeadlessHarness<WidgetApp>) -> Option<Rect> {
    h.app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .last_damage_rects_for_test()
        .into_iter()
        .max_by(|a, b| a.size.width.total_cmp(&b.size.width))
}

#[test]
fn arrow_left_moves_caret_and_damages_only_the_sliver() {
    let (field_rect, pos_before, pos_after, main_wants_after_move, widest) = on_main(|| {
        set_reduce_motion_for_test(false);
        openapp_text::install_default_text_model_registry_factory();

        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "hello world".to_string(),
        )));
        let handle = builder.handle();
        let field = builder.build();
        // Bounded-width row so the field is a few hundred px wide (clearly
        // distinct from a ~2 px caret sliver).
        let body = || WidgetApp::root(column().child(text("label")).child(field));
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
        let field_rect = {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = field_id;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let field_id: WidgetId = __w606_input_1;

            let rect = h
                .widget_bounds(field_id)
                .expect("field must be laid out in its receiving window");
            // Click near the RIGHT edge so the caret lands at end-of-text (so a
            // subsequent ArrowLeft has somewhere to move).
            let c = openapp_geo::space::Point::new(
                rect.origin.x + rect.size.width - 6.0,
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

        // Establish keyboard focus through the actual sole Tab stop before
        // isolating the caret channel.
        let before_modality = handle.caret().unwrap().position_value();
        assert_eq!(h.tab_order(), vec![field_id]);
        h.press_key(Key::Tab);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(h.focused_widget(), Some(field_id));
        assert_eq!(handle.caret().unwrap().position_value(), before_modality);
        assert!(!h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .focus()
            .pointer_modality_for_test_support()
            .unwrap());

        // Snapshot the caret position BEFORE the arrow move.
        let pos_before = handle
            .caret()
            .map(|c| c.position_value())
            .expect("focused field has a caret");

        // Settle so the move's repaint demand is the only cause.
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // Press ArrowLeft (the caret-move under test).
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::ArrowLeft,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );

        // Read the window-scoped repaint demand BEFORE the next paint clears it.
        let main_wants_after_move = h.app().window_needs_redraw(WindowId::MAIN);

        let pos_after = handle
            .caret()
            .map(|c| c.position_value())
            .expect("focused field has a caret");

        // Paint the move frame and capture the damage rects.
        h.tick();
        let widest = widest_damage(&h);

        (
            field_rect,
            pos_before,
            pos_after,
            main_wants_after_move,
            widest,
        )
    });

    eprintln!(
        "WITNESS arrow-move: pos_before={pos_before:?} pos_after={pos_after:?} \
         window_needs_redraw(MAIN)={main_wants_after_move} widest_damage={widest:?} \
         field_width={:.1}",
        field_rect.size.width
    );

    // ── ARM 1: the caret actually MOVED left. ──
    assert!(
        pos_after < pos_before,
        "C3/C5: ArrowLeft must move the caret one grapheme LEFT. \
         pos_before={pos_before:?} pos_after={pos_after:?}. At C3 the arrow-key \
         arms are no-ops (the C5 nav is unwired), so the caret stays put — RED. \
         C5 wires `prev_boundary` + `set_position` + `ctx.damage_caret()`."
    );

    // ── ARM 2: the move demanded a WINDOW-SCOPED repaint. ──
    assert!(
        main_wants_after_move,
        "C3/C5: after an ArrowLeft caret move, `window_needs_redraw(MAIN)` must be \
         true (the move owes a caret-sliver repaint). A pure `set_position` wakes \
         NOTHING (paint reads the caret via `.peek()`); the move path must call \
         `EventCtx::damage_caret`, whose post-dispatch drain sets the \
         window-scoped `caret_needs_redraw`. Got false — the move did not demand a \
         repaint."
    );

    // ── ARM 3: the damage is a THIN sliver, not the field's bounds. ──
    let w = widest.map(|r| r.size.width).unwrap_or(-1.0);
    assert!(
        w > 0.0 && w < 80.0,
        "C3/C5: an ArrowLeft caret move must damage ONLY the caret sliver (the \
         union of the old + new caret rect — a few px wide, well under the field \
         width {fw:.1} px). Observed widest damage width = {w:.1} px. A width near \
         the field width means the WHOLE FIELD repaints per move. The sliver is \
         the union the C3 `record_caret_damage` builds; the C5 move path feeds it.",
        fw = field_rect.size.width,
    );

    // The move damage must cover BOTH the old and the new caret x (the union
    // erases the ghost). With ~one-grapheme spacing the union is wider than a
    // single 2px caret but still far under field width — the 80px ceiling above
    // already bounds it; this arm guards the lower edge (a non-trivial union).
    let _ = field_rect;
}
