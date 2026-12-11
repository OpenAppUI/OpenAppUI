//! **C7 — BEHAVIORAL witness: click-drag selects a byte range; Shift+arrow
//! extends; a plain click clears the selection.**
//!
//! ## What this pins (4 arms)
//!
//! 1. **Single-line drag** — a Left `MouseDown` at the glyph-x of byte 2, a
//!    `MouseMove` to the glyph-x of byte 8, then a `MouseUp` at byte-8's x must
//!    leave the caret with `selection() == Some(2..8)`. The x positions are
//!    recovered from the runtime's own caret-window-rect accessor
//!    (`focused_caret_window_rect_for_test`), so the drag inverts the SAME
//!    geometry the painter drew — band-aid-immune. Pre-C7 the `MouseMove` /
//!    `MouseUp` arms are no-ops (the catch-all returns `Handled` without touching
//!    the caret), so the drag produces NO selection → RED.
//!
//! 2. **Multiline drag** — a `RichTextArea` of three hard-broken lines is dragged
//!    from a byte on line 1 to a byte on line 3; the selection must span across
//!    the lines (`start` on line 1, `end` on line 3). This pins that the drag
//!    hit-tests the cached MULTILINE paragraph (line-aware y), not a single-line
//!    `simple_para`.
//!
//! 3. **Shift+arrow extends** — after a plain click collapses the caret at byte
//!    4, pressing `Shift+ArrowRight` twice must grow `selection() == Some(4..6)`
//!    (the anchor stays at 4, the active end advances two graphemes). Pre-C7 the
//!    nav arm always `set_position`s (collapsing) regardless of Shift → no
//!    selection → RED.
//!
//! 4. **Plain click clears a selection** — with a drag-selection active, a plain
//!    Left click at byte 1 must COLLAPSE the caret (`selection() == None`,
//!    `position == 1`). A plain MouseDown→MouseUp at the same point must NOT mint
//!    a degenerate `Some(1..1)` selection (the "a click creates no selection"
//!    contract the v0.1 pin guarded). Pins the `select_to` no-op guard.
//!
//! ## DO NOT WEAKEN
//!
//! Do not relax arm 1/2 to accept `selection().is_some()` without checking the
//! bytes; do not derive the drag x from a hardcoded pixel; do not drop arm 4 (it
//! is the anti-regression that keeps a simple click from creating a selection).

#![forbid(unsafe_code)]

use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_text::{CaretPos, EditHistory, RichStyle, StyledString};
use openapp_widget::WidgetApp;
use openapp_widgets::{column, rich_text_area, text, text_field};

// ── on_main singleton-worker serializer (verbatim idiom). ──────────────────

use openapp_widgets_testkit::on_main;

const WIN: Size = Size {
    width: 1200.0,
    height: 900.0,
};

fn rect_of(h: &mut HeadlessHarness<WidgetApp>, id: WidgetId) -> Rect {
    h.widget_bounds(id)
        .expect("widget must be laid out in its receiving window")
}

fn caret_window_rect(h: &HeadlessHarness<WidgetApp>) -> Rect {
    h.app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .focused_caret_window_rect_for_test()
        .expect("focused field must report a caret window rect")
}

/// Resolve the window-x of `byte` by parking the caret there and reading the
/// painted caret-window rect, then restore the caret to byte 0.
fn x_of_byte(h: &mut HeadlessHarness<WidgetApp>, caret: &openapp_text::Caret, byte: usize) -> f32 {
    caret.set_position(CaretPos(byte));
    h.tick();
    let x = caret_window_rect(h).origin.x;
    caret.set_position(CaretPos(0));
    h.tick();
    x
}

// ─────────────────────────────────────────────────────────────────────────
// ARM 1 — single-line TextField: MouseDown@b2 -> Move@b8 -> Up selects 2..8.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn drag_selects_range_single_line() {
    let selection = on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "hello world".to_string(),
        )));
        let handle = builder.handle();
        let field = builder.build();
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
        let fr = rect_of(&mut h, field_id);
        let midy = fr.origin.y + fr.size.height / 2.0;

        // Focus.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = openapp_geo::space::Point::new(fr.origin.x + 3.0, midy);
            let __w606_input_2 = Modifiers::NONE;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;
            let mods: Modifiers = __w606_input_2;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: mods,
                    click_count: 1,
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = openapp_geo::space::Point::new(fr.origin.x + 3.0, midy);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        h.tick();
        let caret = handle.caret().expect("focused field has a caret");

        let x2 = x_of_byte(&mut h, &caret, 2);
        let x8 = x_of_byte(&mut h, &caret, 8);

        // Drag from byte-2 x to byte-8 x.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = openapp_geo::space::Point::new(x2, midy);
            let __w606_input_2 = Modifiers::NONE;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;
            let mods: Modifiers = __w606_input_2;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: mods,
                    click_count: 1,
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = openapp_geo::space::Point::new(x8, midy);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: p,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = openapp_geo::space::Point::new(x8, midy);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        h.tick();

        caret.selection()
    });

    eprintln!("WITNESS arm1 drag selection = {selection:?}");
    assert_eq!(
        selection,
        Some(2..8),
        "C7: a Left MouseDown at byte 2's x, a MouseMove to byte 8's x, then a \
         MouseUp must leave selection() == Some(2..8). Pre-C7 the MouseMove/MouseUp \
         arms are no-ops, so the drag produces no selection → RED. Got {selection:?}."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// ARM 2 — multiline RichTextArea: drag from line 1 to line 3 spans both.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn drag_selects_range_multiline() {
    // "AAA\nBBB\nCCC": line1=0..3, "\n"=3, line2=4..7, "\n"=7, line3=8..11.
    const LINE1_BYTE: usize = 1;
    const LINE3_BYTE: usize = 9;

    let selection = on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let model = StyledString::with_text("AAA\nBBB\nCCC", RichStyle::default());
        let builder = rich_text_area(model);
        let handle = builder.handle();
        let area = builder.build();
        let body = || WidgetApp::root(column().child(text("label")).child(area));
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

        let area_id = handle.widget_id().expect("area minted a WidgetId");
        let ar = rect_of(&mut h, area_id);

        // Focus.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 =
                openapp_geo::space::Point::new(ar.origin.x + 3.0, ar.origin.y + 3.0);
            let __w606_input_2 = Modifiers::NONE;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;
            let mods: Modifiers = __w606_input_2;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: mods,
                    click_count: 1,
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 =
                openapp_geo::space::Point::new(ar.origin.x + 3.0, ar.origin.y + 3.0);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        h.tick();
        let caret = handle.caret().expect("focused area has a caret");

        // Resolve the (x, y) of a byte on line 1 and a byte on line 3 from the
        // painted caret rects.
        caret.set_position(CaretPos(LINE1_BYTE));
        h.tick();
        let r1 = caret_window_rect(&h);
        let p1 = openapp_geo::space::Point::new(r1.origin.x, r1.origin.y + r1.size.height / 2.0);

        caret.set_position(CaretPos(LINE3_BYTE));
        h.tick();
        let r3 = caret_window_rect(&h);
        let p3 = openapp_geo::space::Point::new(r3.origin.x, r3.origin.y + r3.size.height / 2.0);

        caret.set_position(CaretPos(0));
        h.tick();

        // Drag from line-1 byte to line-3 byte.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = p1;
            let __w606_input_2 = Modifiers::NONE;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;
            let mods: Modifiers = __w606_input_2;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: mods,
                    click_count: 1,
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = p3;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: p,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = p3;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        h.tick();

        caret.selection()
    });

    eprintln!("WITNESS arm2 multiline drag selection = {selection:?}");
    let sel = selection.expect(
        "C7 multiline: dragging from a line-1 byte to a line-3 byte MUST create a \
         selection. Pre-C7 the drag arms are no-ops → None → RED.",
    );
    assert!(
        sel.start <= LINE1_BYTE && sel.end >= 8,
        "C7 multiline: the drag selection must span from line 1 (start <= {LINE1_BYTE}) \
         across to line 3 (end >= 8, the line-3 start). A single-line hit-test would \
         map the line-3 click into line 1 and never reach byte 8. Got {sel:?}."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// ARM 3 — Shift+ArrowRight extends the selection from the collapsed caret.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn shift_arrow_extends_selection() {
    let selection = on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "hello world".to_string(),
        )));
        let handle = builder.handle();
        let field = builder.build();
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
        let fr = rect_of(&mut h, field_id);
        let midy = fr.origin.y + fr.size.height / 2.0;

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = openapp_geo::space::Point::new(fr.origin.x + 3.0, midy);
            let __w606_input_2 = Modifiers::NONE;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;
            let mods: Modifiers = __w606_input_2;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: mods,
                    click_count: 1,
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = openapp_geo::space::Point::new(fr.origin.x + 3.0, midy);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        h.tick();
        let caret = handle.caret().expect("focused field has a caret");

        // Collapse the caret at byte 4.
        caret.set_position(CaretPos(4));
        h.tick();

        // Shift+ArrowRight twice — extend two graphemes (4 -> 6).
        for _ in 0..2 {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::ArrowRight,
                    modifiers: Modifiers::SHIFT,
                    repeat: false,
                }
                .build(),
            );
        }
        h.tick();

        caret.selection()
    });

    eprintln!("WITNESS arm3 shift+arrow selection = {selection:?}");
    assert_eq!(
        selection,
        Some(4..6),
        "C7: Shift+ArrowRight twice from a collapsed caret at byte 4 must extend \
         selection() to Some(4..6) (anchor stays at 4, active end advances 2 \
         graphemes). Pre-C7 the nav arm always set_position()s (collapsing) \
         regardless of Shift → no selection → RED. Got {selection:?}."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// ARM 4 — a plain click CLEARS a selection and does NOT mint a degenerate one.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn plain_click_clears_selection() {
    let (after_drag, after_click_sel, after_click_pos) = on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "hello world".to_string(),
        )));
        let handle = builder.handle();
        let field = builder.build();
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
        let fr = rect_of(&mut h, field_id);
        let midy = fr.origin.y + fr.size.height / 2.0;

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = openapp_geo::space::Point::new(fr.origin.x + 3.0, midy);
            let __w606_input_2 = Modifiers::NONE;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;
            let mods: Modifiers = __w606_input_2;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: mods,
                    click_count: 1,
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = openapp_geo::space::Point::new(fr.origin.x + 3.0, midy);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        h.tick();
        let caret = handle.caret().expect("focused field has a caret");

        let x2 = x_of_byte(&mut h, &caret, 2);
        let x8 = x_of_byte(&mut h, &caret, 8);
        let x1 = x_of_byte(&mut h, &caret, 1);

        // Establish a drag-selection 2..8.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = openapp_geo::space::Point::new(x2, midy);
            let __w606_input_2 = Modifiers::NONE;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;
            let mods: Modifiers = __w606_input_2;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: mods,
                    click_count: 1,
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = openapp_geo::space::Point::new(x8, midy);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: p,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = openapp_geo::space::Point::new(x8, midy);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        h.tick();
        let after_drag = caret.selection();

        // Plain click at byte 1 (single MouseDown -> MouseUp at the same point).
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = openapp_geo::space::Point::new(x1, midy);
            let __w606_input_2 = Modifiers::NONE;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;
            let mods: Modifiers = __w606_input_2;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: mods,
                    click_count: 1,
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = openapp_geo::space::Point::new(x1, midy);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        h.tick();

        (after_drag, caret.selection(), caret.position_value())
    });

    eprintln!(
        "WITNESS arm4 after_drag={after_drag:?} after_click_sel={after_click_sel:?} \
         after_click_pos={after_click_pos:?}"
    );
    assert_eq!(
        after_drag,
        Some(2..8),
        "precondition: the drag established selection 2..8"
    );
    assert_eq!(
        after_click_sel, None,
        "C7: a plain Left click must COLLAPSE the selection (select nothing). A \
         simple MouseDown->MouseUp at the same point must NOT mint a degenerate \
         Some(1..1) — the `select_to` no-op guard prevents it. Got {after_click_sel:?}."
    );
    assert_eq!(
        after_click_pos,
        CaretPos(1),
        "C7: the plain click moves the collapsed caret to the hit byte (1)."
    );
}
