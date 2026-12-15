//! **C5-nav — BEHAVIORAL witness: keyboard caret navigation MOVES the caret AND
//! repaints ONLY the caret sliver, for ArrowLeft/Right (grapheme), Home/End
//! (line/doc bounds), and TextArea ArrowUp/Down (visual line).**
//!
//! ## What this pins (the C5 navigation contract)
//!
//! 1. **`arrow_left_right_move_and_damage_only_sliver`** — a focused, non-empty
//!    `TextField` seeded with the caret at end-of-text. ArrowLeft moves the
//!    caret one grapheme LEFT *and* the focused window owes a repaint
//!    (`window_needs_redraw(MAIN)`), whose widest damage rect:
//!      - is NON-zero width (a real sliver, the move was painted),
//!      - is FAR under the field's full width (≈ a 2px caret + one-grapheme
//!        union, not the whole field — never a `full_repaint`),
//!      - INTERSECTS the post-move caret window rect (the damage covers where
//!        the caret now is), and
//!      - is a SUBSET of the (old ∪ new caret) bounding box (the union the C3
//!        `record_caret_damage` builds erases the OLD glyph — no ghost).
//!    Then ArrowRight moves the caret back one grapheme RIGHT (round-trip),
//!    again sliver-only.
//!
//! 2. **`home_end_land_at_line_and_doc_bounds`** — a single-line `TextField`
//!    ("hello world"): End lands at the doc end (USV length), Home lands at 0.
//!    A multi-line `TextArea` ("abc\ndef\nghi") with the caret on the MIDDLE
//!    line: Home lands at that line's START (byte 4 → CaretPos 4), End lands at
//!    that line's END before the trailing `\n` (byte 7 → CaretPos 7) — line
//!    bounds, NOT doc bounds (so they are distinct from 0 / total length).
//!
//! 3. **`textarea_arrow_up_down_move_by_visual_line`** — a `TextArea`
//!    ("abc\ndef\nghi"): from the middle line, ArrowDown moves to the THIRD
//!    line (caret byte in 8..=11) and ArrowUp moves back to the FIRST line
//!    (caret byte in 0..=3), staying near the same visual column — vertical
//!    navigation over the laid-out paragraph, not a no-op self-write.
//!
//! ## Why it is RED before C5
//!
//! At C4 (HEAD) the four widgets have NO ArrowLeft/Right/Home/End handlers, and
//! TextArea's ArrowUp/ArrowDown arms are structural no-ops
//! (`set_position(same_pos)` — see `seam_caret_arrow_keys_move_position.rs`, the
//! v0.1 pin). So every arm here is RED: the caret does not move (positions
//! unchanged) and the move path never calls `EventCtx::damage_caret`, so the
//! window owes no repaint and there is no sliver damage. C5 wires
//! `caret_edit::move_caret` + `ctx.damage_caret()` into all four widgets.
//!
//! ## DO NOT WEAKEN
//!
//! Do not widen the sliver ceiling to admit field bounds, accept a
//! `full_repaint`, drop the position-moved arms, or relax the line-bounds
//! asserts to doc bounds. The seeds make every target unambiguous.

#![forbid(unsafe_code)]

use openapp_geo::{Platform, Rect, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{App, Key, Modifiers, WindowId};
use openapp_text::{CaretPos, EditHistory};
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::WidgetApp;
use openapp_widgets::{caret_nav_platform_for_test, column, text, text_area, text_field};

// ── on_main singleton-worker serializer (verbatim idiom). ──────────────────

use openapp_widgets_testkit::on_main;

const WIN: Size = Size {
    width: 1200.0,
    height: 900.0,
};

/// Window-logical rect of `id` from the post-layout bounds snapshot.
fn rect_of(h: &mut HeadlessHarness<WidgetApp>, id: WidgetId) -> Rect {
    h.widget_bounds(id)
        .expect("widget must be laid out in its receiving window")
}

/// The focused field's caret window rect (window-logical), at the CURRENT byte.
fn caret_window_rect(h: &HeadlessHarness<WidgetApp>) -> Rect {
    h.app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .focused_caret_window_rect_for_test()
        .expect("focused field must report a caret window rect")
}

/// The widest damage rect of the last paint pass (window-LOGICAL), or None.
fn widest_damage(h: &HeadlessHarness<WidgetApp>) -> Option<Rect> {
    h.app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .last_damage_rects_for_test()
        .into_iter()
        .max_by(|a, b| a.size.width.total_cmp(&b.size.width))
}

/// `true` iff `a` and `b` overlap (open-interval intersection on both axes).
fn rects_intersect(a: Rect, b: Rect) -> bool {
    a.origin.x < b.origin.x + b.size.width
        && b.origin.x < a.origin.x + a.size.width
        && a.origin.y < b.origin.y + b.size.height
        && b.origin.y < a.origin.y + a.size.height
}

/// `true` iff `inner` is contained in `outer` (with a small slop for f32 + the
/// caret-width union the runtime grows the rect by).
fn rect_contains(outer: Rect, inner: Rect, slop: f32) -> bool {
    inner.origin.x >= outer.origin.x - slop
        && inner.origin.y >= outer.origin.y - slop
        && inner.origin.x + inner.size.width <= outer.origin.x + outer.size.width + slop
        && inner.origin.y + inner.size.height <= outer.origin.y + outer.size.height + slop
}

// ─────────────────────────────────────────────────────────────────────────
// ARM 1 — ArrowLeft/Right move the caret AND damage only the caret sliver.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn arrow_left_right_move_and_damage_only_sliver() {
    struct Cap {
        field_width: f32,
        pos_start: CaretPos,
        // ArrowLeft.
        pos_after_left: CaretPos,
        main_wants_after_left: bool,
        rect_before_left: Rect,
        rect_after_left: Rect,
        widest_left: Option<Rect>,
        // ArrowRight.
        pos_after_right: CaretPos,
        main_wants_after_right: bool,
        widest_right: Option<Rect>,
    }

    let cap = on_main(|| {
        set_reduce_motion_for_test(false);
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
        let field_rect = rect_of(&mut h, field_id);
        let field_width = field_rect.size.width;

        // Focus via a left-edge click, then seed the caret at end-of-text.
        h.click_at(openapp_geo::space::Point::new(
            field_rect.origin.x + 3.0,
            field_rect.origin.y + field_rect.size.height / 2.0,
        ));
        let caret = handle.caret().expect("focused field has a caret");
        caret.set_position(CaretPos(11)); // "hello world" = 11 USV, caret at end
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        // Isolate caret damage after the independent pointer-to-keyboard modality
        // transition.
        let before_modality = caret.position_value();
        assert_eq!(
            h.tab_order(),
            vec![field_id],
            "fixture has one real keyboard stop"
        );
        h.press_key(Key::Tab);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(h.focused_widget(), Some(field_id));
        assert_eq!(
            caret.position_value(),
            before_modality,
            "focus acquisition cannot move the caret"
        );
        assert!(!h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .focus()
            .pointer_modality_for_test_support()
            .unwrap());
        let pos_start = caret.position_value();
        let rect_before_left = caret_window_rect(&h);

        // ── ArrowLeft ──
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::ArrowLeft,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        let main_wants_after_left = h.app().window_needs_redraw(WindowId::MAIN);
        let pos_after_left = caret.position_value();
        h.tick();
        let widest_left = widest_damage(&h);
        let rect_after_left = caret_window_rect(&h);

        // Settle so the next move's repaint demand is solely its own.
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // ── ArrowRight ──
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::ArrowRight,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        let main_wants_after_right = h.app().window_needs_redraw(WindowId::MAIN);
        let pos_after_right = caret.position_value();
        h.tick();
        let widest_right = widest_damage(&h);

        Cap {
            field_width,
            pos_start,
            pos_after_left,
            main_wants_after_left,
            rect_before_left,
            rect_after_left,
            widest_left,
            pos_after_right,
            main_wants_after_right,
            widest_right,
        }
    });

    eprintln!(
        "WITNESS arrow-LR: start={:?} after_left={:?} after_right={:?} \
         main_wants_left={} main_wants_right={} widest_left={:?} widest_right={:?} \
         field_width={:.1}",
        cap.pos_start,
        cap.pos_after_left,
        cap.pos_after_right,
        cap.main_wants_after_left,
        cap.main_wants_after_right,
        cap.widest_left,
        cap.widest_right,
        cap.field_width,
    );

    assert_eq!(
        cap.pos_start,
        CaretPos(11),
        "precondition: caret seeded at end-of-text (byte 11)"
    );

    // ── ArrowLeft: moved LEFT. ──
    assert_eq!(
        cap.pos_after_left,
        CaretPos(10),
        "C5: ArrowLeft from end must move the caret ONE grapheme left (11 → 10). \
         Got {:?}. Pre-C5 the arrow arms are no-ops — RED.",
        cap.pos_after_left
    );

    // ── ArrowLeft: demanded a window-scoped repaint. ──
    assert!(
        cap.main_wants_after_left,
        "C5: after an ArrowLeft move, window_needs_redraw(MAIN) must be true (the \
         move owes a caret-sliver repaint via EventCtx::damage_caret). A pure \
         set_position wakes nothing. Got false."
    );

    // ── ArrowLeft: damage is a NON-zero, sliver-width rect (not full bounds). ──
    let wl = cap
        .widest_left
        .expect("C5: ArrowLeft must produce at least one damage rect");
    assert!(
        wl.size.width > 0.0,
        "C5: the ArrowLeft damage width must be > 0 (a real painted sliver). Got {:.2}.",
        wl.size.width
    );
    assert!(
        wl.size.width < 80.0 && wl.size.width < cap.field_width * 0.5,
        "C5: the ArrowLeft damage must be the caret SLIVER (well under the field \
         width {:.1}px and under an 80px ceiling), NOT the whole field / a \
         full_repaint. Got width {:.2}.",
        cap.field_width,
        wl.size.width
    );

    // ── ArrowLeft: damage INTERSECTS the post-move caret rect. ──
    assert!(
        rects_intersect(wl, cap.rect_after_left),
        "C5: the ArrowLeft damage {:?} must intersect the post-move caret rect \
         {:?} (the damage covers where the caret now is).",
        wl,
        cap.rect_after_left
    );

    // ── ArrowLeft: damage is a SUBSET of (old ∪ new caret) — erases the ghost. ──
    let union = {
        let min_x = cap
            .rect_before_left
            .origin
            .x
            .min(cap.rect_after_left.origin.x);
        let min_y = cap
            .rect_before_left
            .origin
            .y
            .min(cap.rect_after_left.origin.y);
        let max_x = (cap.rect_before_left.origin.x + cap.rect_before_left.size.width)
            .max(cap.rect_after_left.origin.x + cap.rect_after_left.size.width);
        let max_y = (cap.rect_before_left.origin.y + cap.rect_before_left.size.height)
            .max(cap.rect_after_left.origin.y + cap.rect_after_left.size.height);
        openapp_geo::space::Rect::new(min_x, min_y, max_x - min_x, max_y - min_y)
    };
    assert!(
        rect_contains(union, wl, 2.0),
        "C5: the ArrowLeft damage {:?} must be a subset of the (old ∪ new caret) \
         union {:?} (the move erases the OLD glyph; it must not paint beyond that \
         union). The union covers both caret x positions.",
        wl,
        union
    );

    // ── ArrowRight: moved back RIGHT, sliver-only repaint. ──
    assert_eq!(
        cap.pos_after_right,
        CaretPos(11),
        "C5: ArrowRight must move the caret ONE grapheme right (10 → 11, round-trip). \
         Got {:?}.",
        cap.pos_after_right
    );
    assert!(
        cap.main_wants_after_right,
        "C5: an ArrowRight move must also demand a window-scoped repaint. Got false."
    );
    let wr = cap
        .widest_right
        .expect("C5: ArrowRight must produce at least one damage rect");
    assert!(
        wr.size.width > 0.0 && wr.size.width < 80.0 && wr.size.width < cap.field_width * 0.5,
        "C5: the ArrowRight damage must be the caret sliver (0 < w < min(80, half \
         field {:.1})). Got {:.2}.",
        cap.field_width,
        wr.size.width
    );
}

// ─────────────────────────────────────────────────────────────────────────
// ARM 2 — Home/End land at line bounds (Area) / doc bounds (Field).
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn home_end_land_at_line_and_doc_bounds() {
    // ── Single-line TextField: Home = 0, End = doc length. ──
    let (field_end, field_home) = on_main(|| {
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
        let field_rect = rect_of(&mut h, field_id);
        h.click_at(openapp_geo::space::Point::new(
            field_rect.origin.x + 3.0,
            field_rect.origin.y + field_rect.size.height / 2.0,
        ));
        let caret = handle.caret().expect("focused field has a caret");
        // Seed mid-text, then End → doc end, Home → 0.
        caret.set_position(CaretPos(4));
        h.tick();
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::End,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        let field_end = caret.position_value();
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Home,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        let field_home = caret.position_value();
        (field_end, field_home)
    });

    eprintln!("WITNESS home/end field: end={field_end:?} home={field_home:?}");
    assert_eq!(
        field_end,
        CaretPos(11),
        "C5: TextField End lands at the doc end (USV length 11). Got {field_end:?}."
    );
    assert_eq!(
        field_home,
        CaretPos(0),
        "C5: TextField Home lands at 0. Got {field_home:?}."
    );

    // ── Multi-line TextArea: Home/End on the MIDDLE line = line bounds. ──
    // "abc\ndef\nghi": line 1 = 0..3, "\n"@3, line 2 = 4..7, "\n"@7, line 3 = 8..11.
    let (area_home, area_end) = on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let builder = text_area(EditHistory::new(openapp_text::GapBuffer::from(
            "abc\ndef\nghi".to_string(),
        )));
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
        let area_rect = rect_of(&mut h, area_id);
        h.click_at(openapp_geo::space::Point::new(
            area_rect.origin.x + 3.0,
            area_rect.origin.y + 3.0,
        ));
        let caret = handle.caret().expect("focused area has a caret");
        // Seed in the MIDDLE of line 2 (byte 5 → 'e').
        caret.set_position(CaretPos(5));
        h.tick();
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Home,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        let area_home = caret.position_value();
        // Re-seed mid-line-2, then End.
        caret.set_position(CaretPos(5));
        h.tick();
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::End,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        let area_end = caret.position_value();
        (area_home, area_end)
    });

    eprintln!("WITNESS home/end area(line2): home={area_home:?} end={area_end:?}");
    assert_eq!(
        area_home,
        CaretPos(4),
        "C5: TextArea Home on line 2 lands at the LINE start (byte 4), NOT doc start \
         (0). Got {area_home:?}."
    );
    assert_eq!(
        area_end,
        CaretPos(7),
        "C5: TextArea End on line 2 lands at the LINE end before the trailing \\n \
         (byte 7), NOT doc end (11). Got {area_end:?}."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// ARM 3 — TextArea ArrowUp/Down move by visual line.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn textarea_arrow_up_down_move_by_visual_line() {
    // "abc\ndef\nghi": line 1 = 0..3, line 2 = 4..7, line 3 = 8..11.
    let (start, after_down, after_up) = on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let builder = text_area(EditHistory::new(openapp_text::GapBuffer::from(
            "abc\ndef\nghi".to_string(),
        )));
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
        let area_rect = rect_of(&mut h, area_id);
        h.click_at(openapp_geo::space::Point::new(
            area_rect.origin.x + 3.0,
            area_rect.origin.y + 3.0,
        ));
        let caret = handle.caret().expect("focused area has a caret");
        // Seed on the MIDDLE line, column 1 (byte 5 → 'e' in "def").
        caret.set_position(CaretPos(5));
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let start = caret.position_value();

        // ArrowDown → line 3.
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::ArrowDown,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        h.tick();
        let after_down = caret.position_value();

        // ArrowUp from line 3 → back toward line 2; ArrowUp again from there
        // would reach line 1. We seed back on the middle line and press Up once
        // to land on line 1 deterministically.
        caret.set_position(CaretPos(5));
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::ArrowUp,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        h.tick();
        let after_up = caret.position_value();

        (start, after_down, after_up)
    });

    eprintln!(
        "WITNESS area up/down: start={start:?} after_down={after_down:?} after_up={after_up:?}"
    );
    assert_eq!(
        start,
        CaretPos(5),
        "precondition: caret seeded on the middle line (byte 5)"
    );
    // Line 3 = bytes 8..=11. ArrowDown from line 2 must land on line 3.
    assert!(
        (8..=11).contains(&after_down.0),
        "C5: TextArea ArrowDown from the middle line must move to the THIRD visual \
         line (caret byte in 8..=11). Got {after_down:?}. Pre-C5 ArrowDown is a \
         no-op (set_position(same)) — RED."
    );
    // Line 1 = bytes 0..=3. ArrowUp from line 2 must land on line 1.
    assert!(
        (0..=3).contains(&after_up.0),
        "C5: TextArea ArrowUp from the middle line must move to the FIRST visual line \
         (caret byte in 0..=3). Got {after_up:?}. Pre-C5 ArrowUp is a no-op — RED."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// ARM 4 — Alt+Arrow = word, Cmd+Arrow = line/doc bound (native macOS parity).
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn alt_word_and_cmd_line_navigation() {
    // "hello world brave" — Unicode word boundaries (split_word_bound_indices,
    // the SAME walker openapp-text's `Caret::move_word_*` uses) sit at
    // {0,5,6,11,12,17} (word starts AND the space runs between them). From end
    // (17): Alt+Left → 12 (start of "brave"); a second Alt+Left → 11 (the space
    // boundary before "brave"). Cmd+Left → 0 (line start == doc start for a
    // single-line field); Cmd+Right → 17 (doc end).
    let (alt1, alt2, cmd_left, cmd_right) = on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        // The macOS caret-navigation map (⌥ = word, ⌘ = line bound) on every
        // host; the Ctrl arm off macOS is witnessed in behav_46 (plat-09,
        // linux-port lplat-09). The pin is per thread and `on_main`'s thread
        // is shared, so it is released below.
        caret_nav_platform_for_test(Some(Platform::MacOs));

        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "hello world brave".to_string(),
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
        let field_rect = rect_of(&mut h, field_id);
        h.click_at(openapp_geo::space::Point::new(
            field_rect.origin.x + 3.0,
            field_rect.origin.y + field_rect.size.height / 2.0,
        ));
        let caret = handle.caret().expect("focused field has a caret");
        caret.set_position(CaretPos(17)); // end of "hello world brave"
        h.tick();

        // Alt+Left twice (word-left).
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::ArrowLeft,
                modifiers: Modifiers::ALT,
                repeat: false,
            }
            .build(),
        );
        let alt1 = caret.position_value();
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::ArrowLeft,
                modifiers: Modifiers::ALT,
                repeat: false,
            }
            .build(),
        );
        let alt2 = caret.position_value();

        // Cmd+Left → line/doc start (0).
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::ArrowLeft,
                modifiers: Modifiers::CMD,
                repeat: false,
            }
            .build(),
        );
        let cmd_left = caret.position_value();

        // Cmd+Right → line/doc end (17).
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::ArrowRight,
                modifiers: Modifiers::CMD,
                repeat: false,
            }
            .build(),
        );
        let cmd_right = caret.position_value();
        caret_nav_platform_for_test(None);

        (alt1, alt2, cmd_left, cmd_right)
    });

    eprintln!(
        "WITNESS alt/cmd nav: alt1={alt1:?} alt2={alt2:?} cmd_left={cmd_left:?} \
         cmd_right={cmd_right:?}"
    );
    assert_eq!(
        alt1,
        CaretPos(12),
        "C5: Alt+Left from end (17) lands at the start of the last word \"brave\" \
         (byte 12). Got {alt1:?}."
    );
    assert_eq!(
        alt2,
        CaretPos(11),
        "C5: a second Alt+Left lands at the next Unicode word boundary before 12 \
         (the space at byte 11), matching openapp-text's `prev_word_boundary` \
         walker. Got {alt2:?}."
    );
    assert_eq!(
        cmd_left,
        CaretPos(0),
        "C5: Cmd+Left lands at the line start == doc start for a single-line field \
         (0). Got {cmd_left:?}."
    );
    assert_eq!(
        cmd_right,
        CaretPos(17),
        "C5: Cmd+Right lands at the line end == doc end (17). Got {cmd_right:?}."
    );
}

#[test]
fn first_arrow_after_pointer_focus_preserves_holder_and_exact_any_focus_pixels() {
    on_main(|| {
        set_reduce_motion_for_test(false);
        openapp_text::install_default_text_model_registry_factory();
        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "hello world".to_string(),
        )));
        let handle = builder.handle();
        let field = builder.build();
        let mut h = {
            let __w606_mount_app = WidgetApp::new_once(move || {
                WidgetApp::root(column().child(text("label")).child(field))
            });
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
        let id = handle.widget_id().unwrap();
        let field_rect = rect_of(&mut h, id);
        h.click_at(openapp_geo::Point::new(
            field_rect.origin.x + 3.0,
            field_rect.origin.y + field_rect.size.height / 2.0,
        ));
        let caret = handle.caret().unwrap();
        caret.set_position(CaretPos(11));
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(h.focused_widget(), Some(id));
        assert_ne!(
            h.app()
                .runtime(h.window_id())
                .unwrap()
                .arena()
                .pseudo_state_bits(id)
                & openapp_widget::pseudo::FOCUS_POINTER,
            0,
            "mixed-transition control must begin with actual pointer focus"
        );
        let old_caret = caret_window_rect(&h);
        let before = h.framebuffer_rgba();
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::ArrowLeft,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            h.tick()
        };
        assert_eq!(h.focused_widget(), Some(id));
        assert_eq!(caret.position_value(), CaretPos(10));
        assert!(!h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .focus()
            .pointer_modality_for_test_support()
            .unwrap());
        let new_caret = caret_window_rect(&h);
        let after = h.framebuffer_rgba();
        let (width, height) = h.physical_size();
        assert_eq!(h.app().runtime(h.window_id()).unwrap().scale_factor(), 1.0);
        assert_eq!(before.len(), (width as usize) * (height as usize) * 4);
        assert_eq!(after.len(), before.len());
        let mut changed = 0;
        for y in 0..height {
            for x in 0..width {
                let index = ((y * width + x) * 4) as usize;
                if before[index..index + 4] != after[index..index + 4] {
                    changed += 1;
                    assert!([old_caret,new_caret].iter().any(|r|
                    (x as f32)>=(r.origin.x-1.0).floor()&&(x as f32)<(r.origin.x+r.size.width+1.0).ceil()
                    &&(y as f32)>=(r.origin.y-1.0).floor()&&(y as f32)<(r.origin.y+r.size.height+1.0).ceil()),
                    "stock any-focus chrome, including its ring, must remain pixel-identical outside the moved caret at{x},{y}");
                }
            }
        }
        assert!(
            changed > 0,
            "the caret must visibly move on that first Arrow"
        );
        let window = h.window_id();
        assert!(h
            .app()
            .runtime(window)
            .unwrap()
            .mark_root_paint_dirty_window_scoped());
        h.tick();
        assert_eq!(
            h.framebuffer_rgba(),
            after,
            "mixed modality/caret transition matches an independent full redraw at the same clock"
        );
    });
}
