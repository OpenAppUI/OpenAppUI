//! **C4-click — BEHAVIORAL witness: a Left MouseDown positions the caret at the
//! hit-tested byte, against the CACHED MULTILINE paragraph + scroll-offset
//! (`bounds.origin`) term.**
//!
//! ## What this pins (3 arms)
//!
//! 1. **Single-line** — a Left click at a glyph-x derived from the painted
//!    `TextField` paragraph sets `caret.position()` to that exact byte (not a
//!    constant, not unchanged). The x is recovered from the runtime's own
//!    caret-window-rect accessor (`focused_caret_window_rect_for_test`), so the
//!    click must invert the SAME geometry the painter drew — band-aid-immune.
//!
//! 2. **Multiline** — a `RichTextArea` carrying three hard-broken lines is
//!    clicked on the THIRD visual line; the caret lands on a byte that belongs
//!    to line 3 (`>= line-3 start`), NOT line 1. A single-line
//!    `correction_menu::simple_para` hit-test (newlines→spaces, one visual line)
//!    has no line-3 geometry and would map the click into line 1 — so this arm
//!    specifically pins the use of the cached MULTILINE paragraph
//!    (`FieldParagraphCache::peek`).
//!
//! 3. **Scrolled / offset** — the field is pushed far down the window by a tall
//!    column so its `bounds.origin.y` is large and non-zero (the layout/scroll
//!    offset term). A click derived from the field's caret-window-rect (which
//!    adds `bounds.origin`) must still round-trip to the seeded byte, proving
//!    the hit-test subtracts `bounds.origin` (is NOT origin-blind).
//!
//! ## Why it is RED before C4
//!
//! The four widgets' Left-click arms call only `ctx.request_focus(handle)` —
//! they never hit-test the click into a caret position. So a click leaves the
//! caret where it was: every arm seeds the caret at one byte, clicks elsewhere,
//! and asserts the caret MOVED to the clicked byte. Pre-C4 the caret does not
//! move (stays at the seed) → RED. C4 wires `caret_edit::place_at` +
//! `ctx.damage_caret()` into each Left-click arm → GREEN.
//!
//! ## DO NOT WEAKEN
//!
//! Do not relax the multiline arm to accept a line-1 byte, do not derive the
//! click x from a hardcoded pixel, and do not drop the offset arm. The seeds are
//! chosen so the click target is unambiguously distinct from the seed.

#![forbid(unsafe_code)]

use openapp_geo::{Rect, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_text::{CaretPos, EditHistory, RichStyle, StyledString};
use openapp_widget::WidgetApp;
use openapp_widgets::{column, rich_text_area, text, text_field};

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

/// The focused field's caret window rect (window-logical: `bounds.origin +
/// CaretView::local_rect()`), painted at the CURRENT caret byte.
fn caret_window_rect(h: &HeadlessHarness<WidgetApp>) -> Rect {
    h.app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .focused_caret_window_rect_for_test()
        .expect("focused field must report a caret window rect")
}

// ─────────────────────────────────────────────────────────────────────────
// ARM 1 — single-line TextField: click lands at the hit-tested byte.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn click_positions_caret_single_line_textfield() {
    let (seed, after_click, target_byte) = on_main(|| {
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

        // Focus via a click near the left edge.
        let _ = h.click_at(openapp_geo::space::Point::new(
            field_rect.origin.x + 3.0,
            field_rect.origin.y + field_rect.size.height / 2.0,
        ));
        let caret = handle.caret().expect("focused field has a caret");

        // The target byte is the caret-rect x at byte 7 ("hello w|orld").
        let target_byte = 7usize;
        caret.set_position(CaretPos(target_byte));
        h.tick();
        let target_x = caret_window_rect(&h).origin.x;
        let target_y = field_rect.origin.y + field_rect.size.height / 2.0;

        // Now move the caret AWAY to byte 0 so a no-op click would be detectable.
        caret.set_position(CaretPos(0));
        h.tick();
        let seed = caret.position_value();

        // Click at the byte-7 x: the hit-test must recover byte 7.
        let _ = h.click_at(openapp_geo::space::Point::new(target_x, target_y));
        let after_click = caret.position_value();

        (seed, after_click, target_byte)
    });

    eprintln!(
        "WITNESS single-line: seed={seed:?} after_click={after_click:?} target_byte={target_byte}"
    );
    assert_eq!(seed, CaretPos(0), "precondition: caret seeded at 0");
    assert_eq!(
        after_click,
        CaretPos(target_byte),
        "C4: a Left click at the byte-{target_byte} glyph-x must set the caret to byte \
         {target_byte}. Pre-C4 the click handler only requests focus and never hit-tests \
         the point into a caret position, so the caret stays at the seed (0) — RED."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// ARM 2 — multiline RichTextArea: a click on visual line 3 lands on line 3.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn click_positions_caret_multiline_line_three() {
    // "AAA\nBBB\nCCC": line 1 = bytes 0..3, "\n"=3, line 2 = 4..7, "\n"=7,
    // line 3 = 8..11. A click on visual line 3 must map to a byte >= 8.
    const LINE3_START: usize = 8;

    let (seed, after_click, line3_y, click_x) = on_main(|| {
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
        let area_rect = rect_of(&mut h, area_id);

        // Focus.
        let _ = h.click_at(openapp_geo::space::Point::new(
            area_rect.origin.x + 3.0,
            area_rect.origin.y + 3.0,
        ));
        let caret = handle.caret().expect("focused area has a caret");

        // Derive the line-3 click point from the painted caret rect at byte 9
        // (middle of "CCC" on line 3): its y is the line-3 baseline band, its x
        // is a real glyph column on line 3.
        caret.set_position(CaretPos(9));
        h.tick();
        let l3_rect = caret_window_rect(&h);
        let click_x = l3_rect.origin.x;
        // Click at the vertical CENTER of the line-3 caret rect.
        let line3_y = l3_rect.origin.y + l3_rect.size.height / 2.0;

        // Seed the caret on LINE 1 (byte 1) so a line-1 mis-map is detectable.
        caret.set_position(CaretPos(1));
        h.tick();
        let seed = caret.position_value();

        let _ = h.click_at(openapp_geo::space::Point::new(click_x, line3_y));
        let after_click = caret.position_value();

        (seed, after_click, line3_y, click_x)
    });

    eprintln!(
        "WITNESS multiline: seed={seed:?} after_click={after_click:?} \
         click=({click_x:.1},{line3_y:.1}) line3_start={LINE3_START}"
    );
    assert_eq!(
        seed,
        CaretPos(1),
        "precondition: caret seeded on line 1 (byte 1)"
    );
    assert!(
        after_click.0 >= LINE3_START,
        "C4: a click on visual line 3 of a multiline RichTextArea must land on a \
         line-3 byte (>= {LINE3_START}). Got {after_click:?}. A single-line \
         `simple_para` hit-test (newlines→spaces) has no line-3 geometry and maps \
         the click into line 1 — this arm pins the use of the cached MULTILINE \
         paragraph (`FieldParagraphCache::peek`). Pre-C4: caret stays at seed 1 — RED."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// ARM 3 — scrolled/offset field: the hit-test honors `bounds.origin`.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn click_positions_caret_with_nonzero_origin_offset() {
    let (origin_y, seed, after_click, target_byte) = on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "scrolled field".to_string(),
        )));
        let handle = builder.handle();
        let field = builder.build();
        // Push the field far down the window with many tall label rows, so its
        // `bounds.origin.y` is large (the layout/scroll offset term).
        let body = || {
            let mut col = column().child(text("h0"));
            for i in 1..20 {
                col = col.child(text(format!("spacer row {i}")));
            }
            col = col.child(field);
            WidgetApp::root(col)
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
        let field_rect = rect_of(&mut h, field_id);
        let origin_y = field_rect.origin.y;

        // Focus via a left-edge click (left of the text origin → resolves to no
        // byte and leaves the caret put — just focuses).
        let _ = h.click_at(openapp_geo::space::Point::new(
            field_rect.origin.x + 3.0,
            field_rect.origin.y + field_rect.size.height / 2.0,
        ));
        let caret = handle.caret().expect("focused field has a caret");

        // Target byte 11 ("scrolled fie|ld"); derive its x from the painted rect.
        // (Byte 11 sits safely inside the second word — clear of the word-gap
        // glyph seam where a separate latent Skia `getGlyphPositionAtCoordinate`
        // assert lives; see the commit notes. This arm pins the `bounds.origin`
        // offset term, not the Skia hit-test edge case.)
        let target_byte = 11usize;
        caret.set_position(CaretPos(target_byte));
        h.tick();
        let target = caret_window_rect(&h);
        // A quarter px INSIDE the glyph, not on its leading edge: an x exactly
        // on a glyph boundary can land on the Skia seam that traps in
        // `TextLine::getGlyphPositionAtCoordinate` (SIGILL; which boundary
        // depends on the font's advances). Still nearest to byte 11's edge.
        let target_x = target.origin.x + 0.25;
        let target_y = target.origin.y + target.size.height / 2.0;

        caret.set_position(CaretPos(0));
        h.tick();
        let seed = caret.position_value();

        let _ = h.click_at(openapp_geo::space::Point::new(target_x, target_y));
        let after_click = caret.position_value();

        (origin_y, seed, after_click, target_byte)
    });

    eprintln!(
        "WITNESS offset: field_origin_y={origin_y:.1} seed={seed:?} \
         after_click={after_click:?} target_byte={target_byte}"
    );
    assert!(
        origin_y > 100.0,
        "precondition: the field must be pushed well down the window (got \
         origin_y={origin_y:.1}) so the offset term is non-trivial"
    );
    assert_eq!(seed, CaretPos(0), "precondition: caret seeded at 0");
    assert_eq!(
        after_click,
        CaretPos(target_byte),
        "C4: a click on a field with a large non-zero `bounds.origin` must still \
         resolve to the correct byte ({target_byte}). The click x/y are derived \
         from the field's caret-window-rect (which adds `bounds.origin`), so the \
         hit-test must subtract `bounds.origin` to round-trip. Pre-C4: caret stays \
         at seed 0 — RED."
    );
}
