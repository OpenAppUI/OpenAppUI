//! **BUG 3 — BEHAVIORAL witness: a drag-select / Shift+arrow extend damages the
//! WHOLE selection-highlight region, not just the moving caret sliver.**
//!
//! ## The live-only defect this pins
//!
//! Drag-select reaches the field and `select_to` sets the selection — but the
//! drag arms (`text_field.rs` MouseMove/MouseUp + siblings) call ONLY
//! `ctx.damage_caret()`, which damages the caret SLIVER (`caret_damage_hint`).
//! Live, the runtime repaints every frame, so each MouseMove advances the
//! painted caret by one glyph and `last_caret_rect` only ever lags by one step;
//! the caret-union damage is therefore ~one-glyph wide near the ACTIVE end. The
//! selection highlight FILL from the anchor to the active end is never in the
//! damage clip, so `paint_subtree`'s intersection-based skip leaves the
//! highlight unpainted — the user sees NO selection. Headless witnesses that
//! drive a whole drag in one tick miss it (the caret-union then spans the whole
//! sweep by accident).
//!
//! ## How these tests reproduce the live timing (band-aid-immune)
//!
//! Each MouseMove is followed by `h.tick()` (a real paint), exactly as the live
//! event loop repaints between pointer moves. After the FINAL one-glyph move the
//! caret-sliver damage covers only the last step (near the active end); the
//! selection region spans the whole anchor..active range. The witness asserts
//! the last frame's damage bbox COVERS the selection's ANCHOR-side x (the
//! highlight start), which the caret sliver near the active end does NOT.
//!
//! All x positions are recovered from the runtime's own
//! `focused_caret_window_rect_for_test` (the SAME geometry the painter draws),
//! so the witness inverts real geometry — no hardcoded pixels.
//!
//! ## DO NOT WEAKEN
//!
//! Do not relax the bbox-covers-anchor assertion to a bare `is_some()`; do not
//! derive the selection x from a hardcoded pixel; do not drop the per-move tick
//! (it is what reproduces the one-glyph-lag the live bug exploits); do not drop
//! the shrink arm (it pins that the OLD highlight clears).

#![forbid(unsafe_code)]

use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_text::{CaretPos, EditHistory};
use openapp_widget::WidgetApp;
use openapp_widgets::{column, text, text_field};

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

fn damage_bbox(h: &HeadlessHarness<WidgetApp>) -> Rect {
    h.app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .last_damage_bbox_for_test()
        .expect("the last frame must have produced damage")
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

fn focus_field(h: &mut HeadlessHarness<WidgetApp>, fr: Rect, midy: f32) {
    let p = openapp_geo::space::Point::new(fr.origin.x + 3.0, midy);
    {
        let __w606_input_0 = &mut *(h);
        let __w606_input_1 = p;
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
        let __w606_input_0 = &mut *(h);
        let __w606_input_1 = p;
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
}

// ─────────────────────────────────────────────────────────────────────────
// ARM 1 — drag-select damages the selection region (not just the caret sliver).
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn behav_caret_drag_damages_selection_region() {
    let (bbox, x2, x4, x6, x8, sel) = on_main(|| {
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

        focus_field(&mut h, fr, midy);
        let caret = handle.caret().expect("focused field has a caret");

        let x2 = x_of_byte(&mut h, &caret, 2);
        let x4 = x_of_byte(&mut h, &caret, 4);
        let x6 = x_of_byte(&mut h, &caret, 6);
        let x8 = x_of_byte(&mut h, &caret, 8);

        // Anchor the drag at byte 2 and tick (paints the collapsed caret there;
        // `last_caret_rect` becomes the byte-2 sliver).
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
        h.tick();
        // Drag the active end rightward ONE glyph at a time, ticking (=painting)
        // after each move — exactly as the live loop repaints between pointer
        // moves. Each step's caret-union spans only that single glyph.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = openapp_geo::space::Point::new(x4, midy);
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
        h.tick();
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = openapp_geo::space::Point::new(x6, midy);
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
        h.tick();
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
        h.tick();

        let bbox = damage_bbox(&h);
        let sel = caret.selection();
        (bbox, x2, x4, x6, x8, sel)
    });

    eprintln!("WITNESS drag: damage bbox={bbox:?} x2={x2} x4={x4} x6={x6} x8={x8} sel={sel:?}");
    assert_eq!(
        sel,
        Some(2..8),
        "precondition: the one-glyph-at-a-time drag established selection 2..8"
    );

    // The selection highlight spans x2..x8. The FINAL move was byte6 -> byte8, so
    // the caret-sliver damage (last_caret_rect == byte-6 sliver, new == byte-8)
    // covers only ~x6..x8. A correct damage_selection covers the full highlight,
    // so the bbox's LEFT edge must reach the anchor (selection-start) x2.
    let bbox_right = bbox.origin.x + bbox.size.width;
    assert!(
        bbox.origin.x <= x2 + 2.0,
        "BUG 3: after a one-glyph-at-a-time drag selecting bytes 2..8, the last \
         frame's damage must COVER the selection-highlight start (x2={x2}). With only \
         `damage_caret`, the damage is the one-glyph caret sliver near the active end \
         (~x6={x6}..x8={x8}) and the highlight fill from x2 is never repainted → the \
         selection shows no highlight. Got bbox.left={} (must be <= {}).",
        bbox.origin.x,
        x2 + 2.0
    );
    assert!(
        bbox_right >= x8 - 2.0,
        "BUG 3: the damage must also reach the active end x8={x8} (the moving edge). \
         Got bbox.right={bbox_right}."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// ARM 2 — a drag-back (shrink) damages the union so the OLD highlight clears.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn behav_caret_drag_shrink_clears_old_highlight() {
    let (bbox, x2, x6, x10, sel) = on_main(|| {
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

        focus_field(&mut h, fr, midy);
        let caret = handle.caret().expect("focused field has a caret");

        let x2 = x_of_byte(&mut h, &caret, 2);
        let x6 = x_of_byte(&mut h, &caret, 6);
        let x10 = x_of_byte(&mut h, &caret, 10);

        // Grow the selection 2..10 (anchor 2, active end out at byte 10), ticking
        // so the wide highlight is painted and snapshotted.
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
        h.tick();
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = openapp_geo::space::Point::new(x10, midy);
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
        h.tick();

        // Now SHRINK: drag the active end back to byte 6. The deselected region
        // x6..x10 must be damaged so the stale highlight pixels there clear.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = openapp_geo::space::Point::new(x6, midy);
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
        h.tick();

        let bbox = damage_bbox(&h);
        let sel = caret.selection();
        (bbox, x2, x6, x10, sel)
    });

    eprintln!("WITNESS shrink: damage bbox={bbox:?} x2={x2} x6={x6} x10={x10} sel={sel:?}");
    assert_eq!(
        sel,
        Some(2..6),
        "precondition: grow to 2..10 then shrink the active end back to byte 6 -> 2..6"
    );

    // The shrink frame must damage out to x10 (the now-deselected far edge) so the
    // OLD highlight clears, AND must NOT have collapsed to a one-glyph sliver. The
    // selection-damage drain unions OLD (x2..x10) and NEW (x2..x6) regions.
    let bbox_right = bbox.origin.x + bbox.size.width;
    assert!(
        bbox_right >= x10 - 2.0,
        "BUG 3: shrinking the selection from 2..10 to 2..6 must damage the \
         now-deselected far edge (x10={x10}) so its stale highlight pixels clear. With \
         only `damage_caret` the damage is the one-glyph sliver near the new active \
         end (~x6={x6}) and the highlight at x6..x10 is never erased → a GHOST \
         highlight. Got bbox.right={bbox_right} (must be >= {}).",
        x10 - 2.0
    );
    assert!(
        bbox.origin.x <= x2 + 2.0,
        "BUG 3: the union must still cover the anchor side x2={x2}. Got bbox.left={}.",
        bbox.origin.x
    );
}

// ─────────────────────────────────────────────────────────────────────────
// ARM 3 — Shift+ArrowRight extends and damages the selection region.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn behav_caret_shift_arrow_damages_selection() {
    let (bbox, x2, x8, sel) = on_main(|| {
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

        focus_field(&mut h, fr, midy);
        let caret = handle.caret().expect("focused field has a caret");

        let x2 = x_of_byte(&mut h, &caret, 2);
        let x8 = x_of_byte(&mut h, &caret, 8);

        // Collapse at byte 2 and tick (paints the collapsed caret; last_caret_rect
        // becomes the byte-2 sliver).
        caret.set_position(CaretPos(2));
        h.tick();

        // Shift+ArrowRight six times, ticking after EACH so the painted caret
        // advances one glyph per frame (last_caret_rect lags by one step).
        for _ in 0..6 {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::ArrowRight,
                    modifiers: Modifiers::SHIFT,
                    repeat: false,
                }
                .build(),
            );
            h.tick();
        }

        let bbox = damage_bbox(&h);
        let sel = caret.selection();
        (bbox, x2, x8, sel)
    });

    eprintln!("WITNESS shift-arrow: damage bbox={bbox:?} x2={x2} x8={x8} sel={sel:?}");
    assert_eq!(
        sel,
        Some(2..8),
        "precondition: Shift+ArrowRight x6 from byte 2 selects 2..8"
    );

    assert!(
        bbox.origin.x <= x2 + 2.0,
        "BUG 3: Shift+ArrowRight extending the selection to bytes 2..8 (one glyph per \
         frame) must damage the whole highlight back to the anchor x2={x2}. With only \
         `damage_caret` the per-frame damage is the one-glyph caret sliver near the \
         active end and the highlight fill from x2 is never painted. Got bbox.left={} \
         (must be <= {}).",
        bbox.origin.x,
        x2 + 2.0
    );
    let bbox_right = bbox.origin.x + bbox.size.width;
    assert!(
        bbox_right >= x8 - 2.0,
        "BUG 3: the damage must also reach the active end x8={x8}. Got bbox.right={bbox_right}."
    );
}
