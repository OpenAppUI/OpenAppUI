//! **G12 RED witnesses — scrolled text-widget click-to-caret / drag-select
//! ignore the scroll offset (the content-space pointer-delivery defect).**
//!
//! Defect (confirmed at origin/main 40be51769; see `DESIGN_EVENT_SPACE.md`
//! §"Confirmed defect class"): `UiEvent` spatial `pos` payloads are WINDOW-space
//! by contract and `dispatch::dispatch` hands them to `Widget::handle`
//! UNTRANSLATED, but the committed bounds of a child inside a `ScrollArea` are
//! OFFSET-FREE content-space (`shadow.rs::absolute_rects`: content is anchored
//! at the viewport origin, the `−offset` translate is a paint-time concern). So
//! the text widgets' click-to-caret / drag-select math
//! (`caret_edit::place_at` / `select_to`, which compute
//! `local = pos − (bounds.origin + pad)`) is off by exactly the accumulated
//! scroll offset: a click at the on-screen glyph resolves to the byte that sits
//! at that WINDOW point in CONTENT space — i.e. `offset` px away from the glyph
//! actually under the cursor.
//!
//! The hit-test that ROUTES the event to the widget already folds `+offset`
//! (`hit_test.rs`), so the correct widget still receives the press — the leak is
//! only in the `pos` value the widget then compares against its own bounds. The
//! re-contract (Card 1) rewrites the delivered `pos` into the recipient's
//! committed-bounds space (`pos' = pos + off − pin_y`), making the blessed
//! `pos − bounds` idiom correct-by-construction. These witnesses assert the
//! POST-FIX correct behavior and are RED at HEAD for that reason.
//!
//! ## Witnesses (`DESIGN_EVENT_SPACE.md` §"Witness plan" W1/W2)
//!
//! - **W1a** — single-line `TextField` in a VERTICALLY scrolled `ScrollArea`:
//!   a click at the on-screen glyph lands the caret on that glyph. Offset-blind,
//!   the window-y is `offset.y` px ABOVE the field's content-space bounds, so
//!   `local.y < 0` clamps the hit to byte 0 (`hit_test_paragraph`: above the
//!   paragraph → paragraph start).
//! - **W1b** — the same on the X axis: a WIDE single-line field pushed right and
//!   a HORIZONTALLY scrolled `ScrollArea`; offset-blind the window-x lands
//!   `offset.x` px LEFT of the glyph (clamps to the line start).
//! - **W2** — a multi-line text-area widget (`RichTextArea`, the intrinsic-sized
//!   multi-line precedent — the base `TextArea` fills `c.max` and warms no caret
//!   rect inside a MaxContent scroll-content root) in a scrolled `ScrollArea`: a
//!   MouseDown→MouseMove→MouseUp drag selects the byte range under the dragged
//!   SCREEN points. Offset-blind both drag points clamp above the paragraph
//!   (byte 0) so the drag produces NO selection.
//!
//! Each test first runs the SAME gesture UNSCROLLED as a control (GREEN at HEAD
//! — `offset == 0` makes the window/content spaces coincide), proving the
//! fixture + hit-test are sound so the scrolled leg's RED is isolated to the
//! scroll-offset leak, not a fixture bug.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! CARGO_TARGET_DIR=<worktree-local> \
//!   cargo nextest run -p openapp-widgets --features __test-support \
//!   --test redx_g12_scrolled_text_caret
//! ```

#![forbid(unsafe_code)]

use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_text::{
    install_default_text_model_registry_factory, Caret, CaretPos, EditHistory, RichStyle,
    StyledString,
};
use openapp_widget::WidgetApp;
use openapp_widgets::{
    column, rich_text_area, row, scroll_area, spacer_of, text, text_field, ScrollController,
};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ── geometry helpers ───────────────────────────────────────────────────────

/// The widget's laid-out (content-space, offset-free inside a `ScrollArea`)
/// committed bounds.
fn rect_of(h: &HeadlessHarness<WidgetApp>, id: WidgetId) -> Rect {
    h.widget_bounds(id)
        .expect("widget must be laid out after warmup")
}

/// The focused caret's window rect. NOTE (hunt712 C5): the runtime composes
/// `bounds.origin + CaretView::local_rect()` and folds every enclosing scroll
/// viewport's offset through `map_content_rect_to_window` — so this is the
/// glyph's ON-SCREEN (window-space) position: at offset 0 it coincides with
/// the content-space rect, and under scroll it shifts by exactly `−offset`
/// (the witnesses below pin that shift as their premise).
fn caret_window_rect(h: &HeadlessHarness<WidgetApp>) -> Rect {
    h.app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .focused_caret_window_rect_for_test()
        .expect("focused text widget must report a caret window rect")
}

/// Park the caret at `byte`, paint, and read the resulting ON-SCREEN caret
/// rect (the SAME geometry the painter drew — already the point to click).
fn window_rect_for_byte(h: &mut HeadlessHarness<WidgetApp>, caret: &Caret, byte: usize) -> Rect {
    caret.set_position(CaretPos(byte));
    h.tick();
    caret_window_rect(h)
}

fn center_y(r: Rect) -> f32 {
    r.origin.y + r.size.height / 2.0
}

// w5-198: the local `drag` (down, one move, up, frame) is gone — the harness's `drag(from, to, 1)` is that gesture, a frame per step.

/// Approximate rect equality (sub-pixel recompute jitter tolerance).
fn rects_close(a: Rect, b: Rect) -> bool {
    (a.origin.x - b.origin.x).abs() < 1.5 && (a.origin.y - b.origin.y).abs() < 1.5
}

// ═══════════════════════════════════════════════════════════════════════════
// W1a — VERTICAL scroll, single-line TextField.
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn w1a_vertical_scroll_click_lands_on_screen_glyph() {
    // "hello world": target byte 7 ('w' of "world"). Distinct from the
    // offset-blind clamp target (byte 0), so the RED value is unambiguous.
    const TARGET: usize = 7;
    const WIN: Size = Size {
        width: 360.0,
        height: 220.0,
    };

    let (field_top, landed_y, control, scrolled) = on_main(|| {
        install_default_text_model_registry_factory();

        let controller = ScrollController::new();
        let observer = controller.clone();

        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "hello world".to_string(),
        )));
        let handle = builder.handle();
        let field = builder.build();

        // A vertical ScrollArea (default = Y-only). The field sits ~120px down
        // the content (a fixed top spacer, visible in the 220px viewport at
        // offset 0) with a tall bottom spacer giving genuine Y scroll range.
        // phase7.3 a2 idiom — composite adoption runs INSIDE the build closure.
        let app = WidgetApp::new_once(move || {
            let content = column()
                .child(spacer_of(120.0))
                .child(field)
                .child(spacer_of(300.0));
            WidgetApp::root(scroll_area(content).with_controller(controller))
        });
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
        let fr = rect_of(&h, field_id);
        let field_top = fr.origin.y;

        // Focus (offset 0 → content == window): click the field's left edge.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(fr.origin.x + 3.0, center_y(fr));
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            h.tick();
        };
        let caret = handle.caret().expect("focused field has a caret");

        // On-screen x/y of the target glyph (offset 0 → window == content).
        let rect_t = window_rect_for_byte(&mut h, &caret, TARGET);

        // ── CONTROL (offset 0) — the click at the glyph lands on TARGET. ──
        caret.set_position(CaretPos(0));
        h.tick();
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(rect_t.origin.x, center_y(rect_t));
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            h.tick();
        };
        let control = caret.position_value();

        // ── Scroll DOWN so the field rises to ~12px below the viewport top. ──
        observer.scroll_to(
            openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, field_top - 12.0),
        );
        h.tick();
        let landed = observer.offset_signal().get();

        // hunt712 C5 premise: the caret WINDOW rect folds the scroll offset —
        // scrolled, the glyph's on-screen rect sits exactly `landed.y` above
        // its offset-0 position (window space, matching the painted glyph).
        let rect_t2 = window_rect_for_byte(&mut h, &caret, TARGET);
        let expected_t2 = Rect::new(
            rect_t.origin.x,
            rect_t.origin.y - landed.y,
            rect_t.size.width,
            rect_t.size.height,
        );
        assert!(
            rects_close(expected_t2, rect_t2),
            "premise (hunt712 C5): the caret window rect must shift by exactly \
             −offset under scroll — offset-0 {rect_t:?}, expected scrolled \
             {expected_t2:?}, got {rect_t2:?}."
        );

        // ── SCROLLED — click at the glyph's ON-SCREEN point (the window rect). ──
        caret.set_position(CaretPos(0));
        h.tick();
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(rect_t2.origin.x, center_y(rect_t2));
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            h.tick();
        };
        let scrolled = caret.position_value();

        (field_top, landed.y, control, scrolled)
    });

    eprintln!(
        "W1a field_top={field_top:.1} landed_y={landed_y:.1} \
         control={control:?} scrolled={scrolled:?}"
    );
    assert!(
        field_top > 40.0,
        "fixture: the field must be pushed down the content (got field_top={field_top:.1})"
    );
    assert!(
        landed_y > 1.0,
        "fixture/vacuity: the ScrollArea must actually scroll vertically (landed_y={landed_y:.1})"
    );
    assert_eq!(
        control,
        CaretPos(TARGET),
        "control (offset 0): the click at the glyph must land on byte {TARGET} — \
         proves the fixture + hit-test are sound (window == content when unscrolled)."
    );
    assert_eq!(
        scrolled,
        CaretPos(TARGET),
        "G12 W1a: with the ScrollArea scrolled down by {landed_y:.1}px, a click at \
         the glyph's ON-SCREEN point (content − offset) must land the caret on byte \
         {TARGET}. At HEAD the handler compares the WINDOW-space pos against the \
         field's OFFSET-FREE content bounds, so `local.y` is ~{landed_y:.0}px above \
         the paragraph → `hit_test_paragraph` clamps to byte 0. Got {scrolled:?}."
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// W1b — HORIZONTAL scroll, wide single-line TextField.
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn w1b_horizontal_scroll_click_lands_on_screen_glyph() {
    const TARGET: usize = 7;
    const WIN: Size = Size {
        width: 360.0,
        height: 220.0,
    };

    let (field_left, landed_x, max_x, control, scrolled) = on_main(|| {
        install_default_text_model_registry_factory();

        let controller = ScrollController::new();
        let observer = controller.clone();

        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "hello world".to_string(),
        )));
        let handle = builder.handle();
        let field = builder.build();

        // A HORIZONTAL ScrollArea. A left-gutter text pushes the field right
        // (~visible in the 360px viewport at offset 0); a long right-gutter text
        // makes the row wider than the viewport → genuine X scroll range.
        // phase7.3 a2 idiom — composite adoption runs INSIDE the build closure.
        let app = WidgetApp::new_once(move || {
            let content = row()
                .child(text("left gutter spacer"))
                .child(field)
                .child(text(
                    "right gutter spacer wide enough to overflow the viewport horizontally",
                ));
            WidgetApp::root(
                scroll_area(content)
                    .with_controller(controller)
                    .horizontal(true),
            )
        });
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
        let fr = rect_of(&h, field_id);
        let field_left = fr.origin.x;

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(fr.origin.x + 3.0, center_y(fr));
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            h.tick();
        };
        let caret = handle.caret().expect("focused field has a caret");

        let rect_t = window_rect_for_byte(&mut h, &caret, TARGET);

        // ── CONTROL (offset 0). ──
        caret.set_position(CaretPos(0));
        h.tick();
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(rect_t.origin.x, center_y(rect_t));
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            h.tick();
        };
        let control = caret.position_value();

        let content_w = observer.content_size_signal().get().width;
        let viewport_w = observer.viewport_size_signal().get().width;
        let max_x = (content_w - viewport_w).max(0.0);

        // ── Scroll RIGHT so the field slides to ~12px from the viewport left. ──
        observer.scroll_to(
            openapp_geo::space::Point::<openapp_geo::space::Content>::new(field_left - 12.0, 0.0),
        );
        h.tick();
        let landed = observer.offset_signal().get();

        // hunt712 C5 premise: scrolled right, the on-screen (window) caret
        // rect sits exactly `landed.x` left of its offset-0 position.
        let rect_t2 = window_rect_for_byte(&mut h, &caret, TARGET);
        let expected_t2 = Rect::new(
            rect_t.origin.x - landed.x,
            rect_t.origin.y,
            rect_t.size.width,
            rect_t.size.height,
        );
        assert!(
            rects_close(expected_t2, rect_t2),
            "premise (hunt712 C5): the caret window rect must shift by exactly \
             −offset under scroll — offset-0 {rect_t:?}, expected scrolled \
             {expected_t2:?}, got {rect_t2:?}."
        );

        // ── SCROLLED — click at the glyph's ON-SCREEN point (the window rect). ──
        caret.set_position(CaretPos(0));
        h.tick();
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(rect_t2.origin.x, center_y(rect_t2));
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            h.tick();
        };
        let scrolled = caret.position_value();

        (field_left, landed.x, max_x, control, scrolled)
    });

    eprintln!(
        "W1b field_left={field_left:.1} landed_x={landed_x:.1} max_x={max_x:.1} \
         control={control:?} scrolled={scrolled:?}"
    );
    assert!(
        field_left > 40.0,
        "fixture: the field must be pushed right in the content (got field_left={field_left:.1})"
    );
    assert!(
        max_x > 1.0 && landed_x > 1.0,
        "fixture/vacuity: the ScrollArea must actually scroll horizontally \
         (max_x={max_x:.1}, landed_x={landed_x:.1})"
    );
    assert_eq!(
        control,
        CaretPos(TARGET),
        "control (offset 0): the click at the glyph must land on byte {TARGET}."
    );
    assert_eq!(
        scrolled,
        CaretPos(TARGET),
        "G12 W1b: with the ScrollArea scrolled right by {landed_x:.1}px, a click at \
         the glyph's ON-SCREEN point (content − offset) must land the caret on byte \
         {TARGET}. At HEAD the handler compares the WINDOW-space pos against the \
         field's OFFSET-FREE content bounds, so `local.x` is ~{landed_x:.0}px LEFT of \
         the glyph → `hit_test_paragraph` clamps to the line start (byte 0). Got \
         {scrolled:?}."
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// W2 — VERTICAL scroll, multi-line TextArea drag-select.
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn w2_vertical_scroll_drag_selects_screen_range() {
    // "AAA\nBBB\nCCC": line1 = 0..3, '\n'=3, line2 = 4..7, '\n'=7, line3 = 8..11.
    const LINE1_BYTE: usize = 1;
    const LINE3_BYTE: usize = 9;
    const LINE3_START: usize = 8;
    const WIN: Size = Size {
        width: 360.0,
        height: 260.0,
    };

    let (area_top, landed_y, control, scrolled) = on_main(|| {
        install_default_text_model_registry_factory();

        let controller = ScrollController::new();
        let observer = controller.clone();

        // Multi-line text-area widget. `RichTextArea` is used (not the base
        // `TextArea`) because it is INTRINSIC-sized: the base `TextArea::layout`
        // returns `c.max` (fill), which in a MaxContent scroll-content root
        // yields no warm paragraph cache / caret rect. RichTextArea is the
        // proven multi-line caret+drag precedent and exercises the IDENTICAL
        // offset-blind `caret_edit::{place_at,select_to}` path under test.
        let builder = rich_text_area(StyledString::with_text(
            "AAA\nBBB\nCCC",
            RichStyle::default(),
        ));
        let handle = builder.handle();
        let area_widget = builder.build();

        // phase7.3 a2 idiom — composite adoption runs INSIDE the build closure.
        let app = WidgetApp::new_once(move || {
            let content = column()
                .child(spacer_of(120.0))
                .child(area_widget)
                .child(spacer_of(300.0));
            WidgetApp::root(scroll_area(content).with_controller(controller))
        });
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

        let area_id = handle.widget_id().expect("area minted a WidgetId");
        let ar = rect_of(&h, area_id);
        let area_top = ar.origin.y;

        // Focus the area.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(ar.origin.x + 3.0, ar.origin.y + 3.0);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            h.tick();
        };
        let caret = handle.caret().expect("focused area has a caret");

        // On-screen points on line 1 and line 3 (offset 0 → window == content).
        let r1 = window_rect_for_byte(&mut h, &caret, LINE1_BYTE);
        let p1_content = Point::new(r1.origin.x, center_y(r1));
        let r3 = window_rect_for_byte(&mut h, &caret, LINE3_BYTE);
        let p3_content = Point::new(r3.origin.x, center_y(r3));

        // ── CONTROL (offset 0) — drag line 1 → line 3 spans both lines. ──
        caret.set_position(CaretPos(0));
        h.tick();
        let _ = h.drag(p1_content, p3_content, 1);
        let control = caret.selection();

        // ── Scroll DOWN so the area rises near the viewport top. ──
        observer.scroll_to(
            openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, area_top - 12.0),
        );
        h.tick();
        let landed = observer.offset_signal().get();

        // Re-derive the ON-SCREEN points post-scroll — the caret window rect
        // now folds the scroll offset (hunt712 C5), so the rects ARE the
        // screen points (no manual −offset).
        let r1b = window_rect_for_byte(&mut h, &caret, LINE1_BYTE);
        let r3b = window_rect_for_byte(&mut h, &caret, LINE3_BYTE);
        assert!(
            rects_close(
                Rect::new(
                    r1.origin.x,
                    r1.origin.y - landed.y,
                    r1.size.width,
                    r1.size.height
                ),
                r1b
            ),
            "premise (hunt712 C5): the caret window rect must shift by exactly \
             −offset under scroll — offset-0 {r1:?}, got {r1b:?} (offset.y = \
             {:.1}).",
            landed.y
        );
        let p1_screen = Point::new(r1b.origin.x, center_y(r1b));
        let p3_screen = Point::new(r3b.origin.x, center_y(r3b));

        // ── SCROLLED — drag the ON-SCREEN line-1 → line-3 points. ──
        caret.set_position(CaretPos(0));
        h.tick();
        let _ = h.drag(p1_screen, p3_screen, 1);
        let scrolled = caret.selection();

        (area_top, landed.y, control, scrolled)
    });

    eprintln!(
        "W2 area_top={area_top:.1} landed_y={landed_y:.1} control={control:?} scrolled={scrolled:?}"
    );
    assert!(
        area_top > 40.0,
        "fixture: the area must be pushed down the content (got area_top={area_top:.1})"
    );
    assert!(
        landed_y > 1.0,
        "fixture/vacuity: the ScrollArea must actually scroll vertically (landed_y={landed_y:.1})"
    );
    // Control: the UNSCROLLED drag spans line 1 → line 3 (proves the fixture +
    // multiline hit-test + drag-select all work when window == content).
    let cs = control.expect(
        "control (offset 0): dragging line 1 → line 3 must create a selection — \
         proves the multiline hit-test + drag path are sound.",
    );
    assert!(
        cs.start <= LINE1_BYTE && cs.end >= LINE3_START,
        "control (offset 0): the drag selection must span line 1 (start <= {LINE1_BYTE}) \
         through line 3 (end >= {LINE3_START}). Got {cs:?}."
    );
    // Subject: the SCROLLED drag must span the SAME screen range.
    let ss = scrolled.expect(
        "G12 W2: with the ScrollArea scrolled, dragging the on-screen line-1 → line-3 \
         points MUST create a selection. At HEAD the handler compares the WINDOW-space \
         drag points against the area's OFFSET-FREE content bounds, so BOTH points land \
         above the paragraph (`local.y < 0` → byte 0) and the drag produces NO selection \
         (`None`) — RED.",
    );
    assert!(
        ss.start <= LINE1_BYTE && ss.end >= LINE3_START,
        "G12 W2: the scrolled drag's selection must span line 1 (start <= {LINE1_BYTE}) \
         through line 3 (end >= {LINE3_START}), matching the dragged SCREEN range. At \
         HEAD it is empty/collapsed at byte 0 (offset-blind). Got {ss:?}."
    );
}
