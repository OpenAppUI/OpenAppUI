//! **hunt712 C5b — BEHAVIORAL witness: the IME cursor-area publisher must
//! fold ancestor scroll offsets (no mis-anchored candidate window in a
//! scrolled viewport).**
//!
//! ## Defect
//!
//! `Runtime::publish_ime_cursor_area` composes `bounds.origin +
//! CaretView::local_rect()` with NO ancestor walk — but committed `bounds`
//! inside a `ScrollArea` are OFFSET-FREE content-space (the `−offset`
//! translate is a paint-time concern). hunt712 C5 fixed the two caret/
//! selection DAMAGE producers with `map_content_rect_to_window(id, …)`; this
//! third producer feeds `WindowHandle::set_ime_cursor_area` instead, so the
//! OS IME candidate window docks against the caret's UNSCROLLED content
//! position — up to a full scroll offset away from the on-screen caret.
//!
//! ## Arms
//!
//! - **Main (scrolled)** — TextField ~120 px down a vertically scrolled
//!   `ScrollArea` (offset ≈ 108 px). A pure caret move (ArrowLeft) must
//!   publish an IME cursor area inside the field's SCROLLED window band
//!   (`content_y − offset.y`), and NOT inside the unscrolled content band.
//! - **Control (unscrolled)** — offset 0: the published rect sits in the
//!   field's band (window == content when unscrolled — the fix must not
//!   move unscrolled rects).
//!
//! Band-aid-immunity: the expected band is computed from the field's
//! committed bounds + the `ScrollController`'s landed offset (fixture
//! geometry), NOT from the publisher under test; the capture goes through
//! the production `WidgetApp::set_ime_cursor_area_request` slot — the exact
//! closure `WindowHandle::set_ime_cursor_area` hangs off in production. The
//! content band and the scrolled band are ~108 px apart while the field band
//! is ~30 px tall, so the two bands are unambiguously disjoint.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! CARGO_TARGET_DIR=<worktree-local> \
//!   cargo nextest run -p openapp-widget --test behav_hunt712_ime_cursor_area_scroll
//! ```

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_text::EditHistory;
use openapp_widget::WidgetApp;
use openapp_widgets::{column, scroll_area, spacer_of, text_field, ScrollController};

// ── on_main singleton-worker serializer (verbatim house idiom). ────────────

use openapp_widgets_testkit::on_main;

// ── fixture (the hunt712 C5 rig, capture swapped to the IME slot) ──────────

const WIN: Size = Size {
    width: 360.0,
    height: 240.0,
};

/// Field top inside the scroll content (a fixed spacer above it).
const FIELD_TOP_SPACER: f32 = 120.0;

struct Rig {
    h: HeadlessHarness<WidgetApp>,
    handle: openapp_widgets::TextFieldHandle<EditHistory<openapp_text::GapBuffer>>,
    controller: ScrollController,
    field_id: WidgetId,
    /// The field's committed (content-space) bounds.
    field_rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    /// Every rect the step-7 publisher pushed through the production
    /// `set_ime_cursor_area_request` slot.
    published: Rc<RefCell<Vec<Rect>>>,
}

/// Build the scroll fixture, warm it up, click-focus the field, park the
/// caret at end-of-text, and install the IME cursor-area capture on the
/// production per-window slot.
fn mount() -> Rig {
    openapp_text::install_default_text_model_registry_factory();

    let controller = ScrollController::new();
    let area_controller = controller.clone();

    let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
        "hello world".to_string(),
    )));
    let handle = builder.handle();
    let field = builder.build();

    let app = WidgetApp::new_once(move || {
        let content = column()
            .child(spacer_of(FIELD_TOP_SPACER))
            .child(field)
            .child(spacer_of(400.0));
        WidgetApp::root(scroll_area(content).with_controller(area_controller))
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
    let field_rect = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("main runtime")
        .bounds_for_test_support()
        .get(field_id)
        .expect("field committed bounds after warmup");
    let native_field_rect = h
        .widget_bounds(field_id)
        .expect("field native bounds after warmup");
    assert_eq!(
        native_field_rect.origin.y, field_rect.origin.y,
        "unscrolled fixture has an identity native mapping"
    );

    // Focus: click near the LEFT edge (the proven G12 idiom — the right edge
    // is shadowed by the ScrollArea's scrollbar gutter), then park the caret
    // at end-of-text programmatically below.
    let p = Point::new(
        native_field_rect.origin.x + 3.0,
        native_field_rect.origin.y + native_field_rect.size.height / 2.0,
    );
    for ev in [
        openapp_platform::input_recipe::MouseDown {
            pos: p,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build(),
        openapp_platform::input_recipe::MouseUp {
            pos: p,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
        }
        .build(),
    ] {
        let _ = h.dispatch_event(&ev);
    }
    h.tick();

    // Park the caret at end-of-text ("hello world" = 11 bytes) so ArrowLeft
    // has room to move, then settle.
    handle
        .caret()
        .expect("click must focus the field (caret registered)")
        .set_position(openapp_text::CaretPos(11));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    // Install the capture on the SAME production slot the SA21 platform glue
    // uses (`WindowHandle::set_ime_cursor_area` forwarding closure).
    let published: Rc<RefCell<Vec<Rect>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = published.clone();
    h.app_mut()
        .runtime_mut(WindowId::MAIN)
        .expect("registered window")
        .bind_window_sink(std::rc::Rc::new(
            openapp_widgets_testkit::RecordingWindowSink::with_observer({
                let callback: std::rc::Rc<dyn Fn(openapp_geo::Rect)> =
                    Rc::new(move |rect: Rect| {
                        sink.borrow_mut().push(rect);
                    });
                std::rc::Rc::new(move |event| match event {
                    openapp_widgets_testkit::WindowSinkEvent::ImeCursorArea(value) => {
                        callback(value);
                        true
                    }
                    _ => true,
                })
            }),
        ));

    Rig {
        h,
        handle,
        controller,
        field_id,
        field_rect,
        published,
    }
}

/// Scroll so the field's top rises to ~12 px below the viewport top; settle;
/// return the landed offset (asserted non-trivial).
fn scroll_field_near_top(rig: &mut Rig) -> openapp_geo::space::Point<openapp_geo::space::Content> {
    rig.controller.scroll_to(
        openapp_geo::space::Point::<openapp_geo::space::Content>::new(
            0.0,
            rig.field_rect.origin.y - 12.0,
        ),
    );
    {
        let __w606_frame_count: u64 = 3;
        let _ = rig.h.now();
        for _ in 0..__w606_frame_count {
            let _ = rig.h.tick();
        }
    };
    let off = rig.controller.offset_signal().get();
    assert!(
        off.y > 40.0,
        "fixture/vacuity: the ScrollArea must actually scroll vertically \
         (landed offset.y = {:.1}; the two bands would not be disjoint).",
        off.y
    );
    // Premise pin: committed bounds are content-space — invariant under scroll.
    let after = rig
        .h
        .app()
        .runtime(WindowId::MAIN)
        .expect("main runtime")
        .bounds_for_test_support()
        .get(rig.field_id)
        .expect("field committed bounds after scroll");
    let native_after = rig
        .h
        .widget_bounds(rig.field_id)
        .expect("field native bounds after scroll");
    assert!(
        (native_after.origin.y - (rig.field_rect.origin.y - off.y)).abs() < 0.5,
        "native field allocation must independently move by the actual scroll offset"
    );
    assert!(
        (after.origin.y - rig.field_rect.origin.y).abs() < 0.5,
        "premise: committed bounds must be offset-free content-space \
         (before y={:.1}, after-scroll y={:.1}) — if this moved, the defect's \
         premise is gone and this witness needs re-derivation.",
        rig.field_rect.origin.y,
        after.origin.y
    );
    off
}

/// Drive a pure caret move (pokes `ime_caret_dirty`), settle one frame, and
/// return the LAST rect the publisher pushed this frame.
fn move_caret_and_capture(rig: &mut Rig) -> Rect {
    let caret = rig.handle.caret().expect("focused field has a caret");
    let pos_before = caret.position_value();
    rig.published.borrow_mut().clear();
    let _ = rig.h.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key: Key::ArrowLeft,
            modifiers: Modifiers::NONE,
            repeat: false,
        }
        .build(),
    );
    let pos_after = caret.position_value();
    assert!(
        pos_after < pos_before,
        "fixture/vacuity: ArrowLeft must move the caret left \
         (before {pos_before:?}, after {pos_after:?})."
    );
    rig.h.tick();
    let rects = rig.published.borrow();
    *rects.last().unwrap_or_else(|| {
        panic!(
            "fixture/vacuity: the caret move must publish an IME cursor \
             area through the production slot (captured: {rects:?})."
        )
    })
}

/// Is `y` inside the vertical band `[top, bottom]` (inflated by `tol`)?
fn in_band(y: f32, top: f32, bottom: f32, tol: f32) -> bool {
    y >= top - tol && y <= bottom + tol
}

const BAND_TOL: f32 = 4.0;

// ═══════════════════════════════════════════════════════════════════════════
// MAIN ARM — scrolled caret move publishes the SCROLLED window band.
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn scrolled_ime_cursor_area_folds_scroll_offset() {
    let (off_y, content_band, rect) = on_main(|| {
        let mut rig = mount();
        let off = scroll_field_near_top(&mut rig);
        let rect = move_caret_and_capture(&mut rig);
        let content_band = (
            rig.field_rect.origin.y,
            rig.field_rect.origin.y + rig.field_rect.size.height,
        );
        (off.y, content_band, rect)
    });

    let scrolled_band = (content_band.0 - off_y, content_band.1 - off_y);

    // THE DEFECT PIN: the published cursor area must sit where the caret is
    // ON SCREEN (content y − scroll offset), …
    assert!(
        in_band(rect.origin.y, scrolled_band.0, scrolled_band.1, BAND_TOL),
        "MIS-ANCHORED IME CANDIDATE WINDOW (hunt712 C5b): with the ScrollArea \
         scrolled by {off_y:.1} px, the published IME cursor area must sit in \
         the caret's SCROLLED window band [{:.1}, {:.1}] — the on-screen \
         position. Published rect: {rect:?}. `publish_ime_cursor_area` must \
         fold ancestor scroll offsets (map_content_rect_to_window) like the \
         caret/selection damage producers fixed in hunt712 C5.",
        scrolled_band.0,
        scrolled_band.1,
    );
    // … and NOT in the unscrolled content band (disjoint by construction).
    assert!(
        !in_band(rect.origin.y, content_band.0, content_band.1, BAND_TOL),
        "MIS-ANCHORED IME CANDIDATE WINDOW (hunt712 C5b): the published rect \
         {rect:?} sits in the UNSCROLLED content band [{:.1}, {:.1}] — the \
         candidate window would dock {off_y:.1} px below the on-screen caret.",
        content_band.0,
        content_band.1,
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// CONTROL ARM — unscrolled: window == content; the fix must not move rects.
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn unscrolled_ime_cursor_area_stays_at_field_band() {
    let (content_band, rect) = on_main(|| {
        let mut rig = mount();
        let rect = move_caret_and_capture(&mut rig);
        let content_band = (
            rig.field_rect.origin.y,
            rig.field_rect.origin.y + rig.field_rect.size.height,
        );
        (content_band, rect)
    });

    assert!(
        in_band(rect.origin.y, content_band.0, content_band.1, BAND_TOL),
        "CONTROL (hunt712 C5b): unscrolled, the published IME cursor area \
         must sit in the field's band [{:.1}, {:.1}] (window == content \
         space) — the scroll fold must be the identity at offset 0. \
         Published rect: {rect:?}.",
        content_band.0,
        content_band.1,
    );
}
