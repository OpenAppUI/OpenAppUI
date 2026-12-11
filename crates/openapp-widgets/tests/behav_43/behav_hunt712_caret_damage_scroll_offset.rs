//! **hunt712 C5 — BEHAVIORAL witness: caret/selection damage hints must fold
//! ancestor scroll offsets (no ghost caret in a scrolled viewport).**
//!
//! ## Defect
//!
//! `Runtime::focused_caret_window_rect` / `focused_selection_window_rect`
//! compose `bounds.origin + CaretView::local_rect()` with NO ancestor walk —
//! but committed `bounds` inside a `ScrollArea` are OFFSET-FREE content-space
//! (the `−offset` translate is a paint-time concern). Every other damage
//! contributor is wrapped in `map_content_rect_to_window(id, …)` precisely to
//! fold enclosing scroll offsets; the caret/selection hints are consumed RAW
//! by `compute_damage_set`. On a pure caret move (field not paint-dirty — the
//! hint is the SOLE damage) inside a scrolled `ScrollArea`, the damage points
//! at the UNSCROLLED position: partial repaint clips the wrong region and the
//! on-screen caret ghosts.
//!
//! ## Arms
//!
//! - **Main (caret, scrolled)** — TextField ~120 px down a vertically
//!   scrolled `ScrollArea` (offset ≈ 108 px). ArrowLeft (a pure caret move)
//!   must produce damage in the field's SCROLLED window band
//!   (`content_y − offset.y`), and NO damage in the unscrolled content band.
//! - **Edge (selection, scrolled)** — same fixture, Shift+ArrowLeft (a pure
//!   selection change): the selection damage must land in the scrolled band,
//!   not the content band.
//! - **Control (unscrolled)** — offset 0: an ArrowLeft still damages a thin
//!   sliver at the field's band (window == content when unscrolled — the fix
//!   must not move unscrolled rects).
//!
//! Band-aid-immunity: the expected band is computed from the field's
//! committed bounds + the `ScrollController`'s landed offset (fixture
//! geometry), NOT from the runtime function under test. The content band and
//! the scrolled band are ~108 px apart while the caret band is ~30 px tall,
//! so the two bands are unambiguously disjoint.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! CARGO_TARGET_DIR=<worktree-local> \
//!   cargo nextest run -p openapp-widget --test behav_hunt712_caret_damage_scroll_offset
//! ```

#![forbid(unsafe_code)]

use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_text::EditHistory;
use openapp_widget::WidgetApp;
use openapp_widgets::{column, scroll_area, spacer_of, text_field, ScrollController};

// ── on_main singleton-worker serializer (verbatim house idiom). ────────────

use openapp_widgets_testkit::on_main;

// ── fixture ─────────────────────────────────────────────────────────────────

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
}

/// Build the scroll fixture, warm it up, and click-focus the field near its
/// RIGHT edge (offset 0 — window == content space, so the click needs no
/// mapping) so the caret lands at end-of-text with room to ArrowLeft.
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
        .runtime(h.app().primary_window())
        .expect("receiving runtime")
        .bounds_for_test_support()
        .get(field_id)
        .expect("field must have committed bounds after warmup");
    let native_field_rect = h
        .widget_bounds(field_id)
        .expect("field must have visible native bounds for the focus click");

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

    // Park the caret at end-of-text ("hello world" = 11 bytes) so ArrowLeft /
    // Shift+ArrowLeft have room to move, then settle.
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

    Rig {
        h,
        handle,
        controller,
        field_id,
        field_rect,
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
        .runtime(rig.h.app().primary_window())
        .expect("receiving runtime")
        .bounds_for_test_support()
        .get(rig.field_id)
        .expect("field still has committed bounds after scroll");
    assert!(
        (after.origin.y - rig.field_rect.origin.y).abs() < 0.5,
        "premise: committed bounds must be offset-free content-space \
         (before y={:.1}, after-scroll y={:.1}) — if this moved, the defect's \
         premise is gone and this witness needs re-derivation.",
        rig.field_rect.origin.y,
        after.origin.y
    );
    let native_after = rig
        .h
        .widget_bounds(rig.field_id)
        .expect("scrolled field must still be visible in the receiving window");
    assert!(
        (native_after.origin.y - (after.origin.y - off.y)).abs() < 0.5,
        "fixture: native field top must include the actual scroll offset"
    );
    off
}

fn damage_rects(h: &HeadlessHarness<WidgetApp>) -> Vec<Rect> {
    h.app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .last_damage_rects_for_test()
}

/// Does any damage rect vertically intersect the band `[top, bottom]`
/// (inflated by `tol`)?
fn any_rect_in_band(rects: &[Rect], top: f32, bottom: f32, tol: f32) -> bool {
    rects.iter().any(|r| {
        let r_top = r.origin.y;
        let r_bottom = r.origin.y + r.size.height;
        r_bottom >= top - tol && r_top <= bottom + tol
    })
}

const BAND_TOL: f32 = 4.0;

// ═══════════════════════════════════════════════════════════════════════════
// MAIN ARM — scrolled caret move damages the SCROLLED window band.
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn scrolled_caret_move_damage_folds_scroll_offset() {
    let (off_y, content_band, rects, pos_before, pos_after) = on_main(|| {
        let mut rig = mount();
        let off = scroll_field_near_top(&mut rig);

        let caret = rig.handle.caret().expect("focused field has a caret");
        let pos_before = caret.position_value();

        // Pure caret move — the field is NOT paint-dirty, so the caret damage
        // hint is the SOLE damage contribution of the next frame.
        let _ = rig.h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::ArrowLeft,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        let pos_after = caret.position_value();
        rig.h.tick();

        let rects = damage_rects(&rig.h);
        let content_band = (
            rig.field_rect.origin.y,
            rig.field_rect.origin.y + rig.field_rect.size.height,
        );
        (off.y, content_band, rects, pos_before, pos_after)
    });

    eprintln!(
        "MAIN: off_y={off_y:.1} content_band={content_band:?} \
         pos_before={pos_before:?} pos_after={pos_after:?} rects={rects:?}"
    );

    // Non-vacuity: the arrow actually moved the caret.
    assert!(
        pos_after < pos_before,
        "fixture/vacuity: ArrowLeft must move the caret left \
         (before {pos_before:?}, after {pos_after:?})."
    );
    assert!(
        !rects.is_empty(),
        "fixture/vacuity: the caret move must produce SOME damage \
         (the C3/C5 drain records the caret rect + wakes the window)."
    );

    let scrolled_band = (content_band.0 - off_y, content_band.1 - off_y);

    // THE DEFECT PIN: the damage must cover the caret where it is ON SCREEN
    // (content y − scroll offset), …
    assert!(
        any_rect_in_band(&rects, scrolled_band.0, scrolled_band.1, BAND_TOL),
        "GHOST CARET (hunt712 C5): a caret move inside a ScrollArea scrolled by \
         {off_y:.1} px must damage the caret's SCROLLED window band \
         [{:.1}, {:.1}] — the on-screen position. Damage rects: {rects:?}. \
         The caret/selection hints must fold ancestor scroll offsets \
         (map_content_rect_to_window), like every other damage contributor.",
        scrolled_band.0,
        scrolled_band.1,
    );
    // … and must NOT sit at the unscrolled content-space position (the wrong
    // region partial repaint would clip to, leaving the real caret ghosted).
    assert!(
        !any_rect_in_band(&rects, content_band.0, content_band.1, BAND_TOL),
        "GHOST CARET (hunt712 C5): the caret-move damage sits in the UNSCROLLED \
         content band [{:.1}, {:.1}] — bounds.origin composed raw, no ancestor \
         scroll fold. Damage rects: {rects:?}.",
        content_band.0,
        content_band.1,
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// EDGE ARM — scrolled SELECTION change damages the SCROLLED window band.
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn scrolled_selection_change_damage_folds_scroll_offset() {
    let (off_y, content_band, rects, sel_after) = on_main(|| {
        let mut rig = mount();
        let off = scroll_field_near_top(&mut rig);

        // Pure selection change: Shift+ArrowLeft extends the selection one
        // grapheme left of end-of-text (no model edit — no paint-dirty).
        let _ = rig.h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::ArrowLeft,
                modifiers: Modifiers::NONE.with_shift(true),
                repeat: false,
            }
            .build(),
        );
        let sel_after = rig
            .handle
            .caret()
            .expect("focused field has a caret")
            .selection();
        rig.h.tick();

        let rects = damage_rects(&rig.h);
        let content_band = (
            rig.field_rect.origin.y,
            rig.field_rect.origin.y + rig.field_rect.size.height,
        );
        (off.y, content_band, rects, sel_after)
    });

    eprintln!(
        "EDGE-SEL: off_y={off_y:.1} content_band={content_band:?} sel={sel_after:?} rects={rects:?}"
    );

    // Non-vacuity: the shift-arrow actually minted a selection.
    assert!(
        sel_after.is_some(),
        "fixture/vacuity: Shift+ArrowLeft from end-of-text must create a \
         selection (got None)."
    );
    assert!(
        !rects.is_empty(),
        "fixture/vacuity: the selection change must produce SOME damage."
    );

    let scrolled_band = (content_band.0 - off_y, content_band.1 - off_y);
    assert!(
        any_rect_in_band(&rects, scrolled_band.0, scrolled_band.1, BAND_TOL),
        "GHOST HIGHLIGHT (hunt712 C5): a selection change inside a ScrollArea \
         scrolled by {off_y:.1} px must damage the highlight's SCROLLED window \
         band [{:.1}, {:.1}]. Damage rects: {rects:?}.",
        scrolled_band.0,
        scrolled_band.1,
    );
    assert!(
        !any_rect_in_band(&rects, content_band.0, content_band.1, BAND_TOL),
        "GHOST HIGHLIGHT (hunt712 C5): the selection damage sits in the \
         UNSCROLLED content band [{:.1}, {:.1}] — the selection hint skipped \
         the ancestor scroll fold. Damage rects: {rects:?}.",
        content_band.0,
        content_band.1,
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// CONTROL ARM — unscrolled: the fix must NOT move offset-0 damage.
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn unscrolled_caret_move_damage_unchanged() {
    let (content_band, rects, pos_before, pos_after) = on_main(|| {
        let mut rig = mount();
        // NO scroll — offset stays 0; window space == content space.
        assert!(
            rig.controller.offset_signal().get().y.abs() < 0.5,
            "control premise: the fixture must start unscrolled."
        );

        let caret = rig.handle.caret().expect("focused field has a caret");
        // The unscrolled caret-only control must isolate the caret movement
        // itself.
        let before_modality = caret.position_value();
        let before_offset = rig.controller.offset_signal().peek();
        assert_eq!(rig.h.tab_order(), vec![rig.field_id]);
        rig.h.press_key(Key::Tab);
        {
            let __w606_frame_count: u64 = 2;
            let _ = rig.h.now();
            for _ in 0..__w606_frame_count {
                let _ = rig.h.tick();
            }
        };
        assert_eq!(rig.h.focused_widget(), Some(rig.field_id));
        assert_eq!(caret.position_value(), before_modality);
        assert_eq!(
            rig.controller.offset_signal().peek(),
            before_offset,
            "keyboard setup must not scroll this control"
        );
        assert!(!rig
            .h
            .app()
            .runtime(rig.h.window_id())
            .unwrap()
            .focus()
            .pointer_modality_for_test_support()
            .unwrap());
        let pos_before = caret.position_value();
        let _ = rig.h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::ArrowLeft,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        let pos_after = caret.position_value();
        rig.h.tick();

        let rects = damage_rects(&rig.h);
        let content_band = (
            rig.field_rect.origin.y,
            rig.field_rect.origin.y + rig.field_rect.size.height,
        );
        (content_band, rects, pos_before, pos_after)
    });

    eprintln!(
        "CONTROL: content_band={content_band:?} pos_before={pos_before:?} \
         pos_after={pos_after:?} rects={rects:?}"
    );

    assert!(
        pos_after < pos_before,
        "fixture/vacuity: ArrowLeft must move the caret left."
    );
    // Unscrolled, window == content: damage stays at the field's band (the
    // fix's ancestor fold is the identity at offset 0).
    assert!(
        any_rect_in_band(&rects, content_band.0, content_band.1, BAND_TOL),
        "CONTROL: at offset 0 the caret-move damage must sit at the field's \
         band [{:.1}, {:.1}] (window == content). Damage rects: {rects:?}.",
        content_band.0,
        content_band.1,
    );
    // And it stays a thin sliver, not a viewport-wide repaint (the fix must
    // not degrade the offset-0 path into over-damage).
    let widest = rects.iter().map(|r| r.size.width).fold(0.0_f32, f32::max);
    assert!(
        widest > 0.0 && widest < 80.0,
        "CONTROL: the offset-0 caret-move damage must remain a thin sliver \
         (widest = {widest:.1} px)."
    );
}
