//! VISUAL (framedump) witness — Card **CR-composition-repaint-and-ax** (P1).
//!
//! The bug is ON SCREEN: under production PARTIAL repaint, an IME composition
//! (marked pre-edit) mutates the focused widget's model but never bumps the
//! widget's repaint anchor — so the clean widget is idle-skipped and the marked
//! preedit is INVISIBLE (0 ink) on all four registered-model text widgets until
//! an unrelated full repaint. `code_area` is unaffected (it damages in its own
//! `Widget::handle`) and is not covered here.
//!
//! ## What this pins (real partial-repaint path — NO forced full clear)
//!
//! Through the REAL `HeadlessHarness` partial-repaint lifecycle (persistent
//! `WindowPainterState`; `partial_repaint_engaged()` asserted true) for each of
//! the four widgets, focused via a production click:
//!   1. Capture the framebuffer of the focused EMPTY field (baseline).
//!   2. Dispatch `UiEvent::ImeComposition { preedit }` and tick ONE partial
//!      frame.
//!   3. Count physical pixels in the field's inner text band that CHANGED vs
//!      the baseline. The marked preedit glyphs — 5 CJK ideographs — paint a
//!      wide swath of ink, so a repaint changes hundreds of pixels; an
//!      idle-skipped (unrepainted) widget changes ~none.
//!
//! Pre-fix: the composition raises no body damage → the partial frame repaints
//! nothing in the field → the changed-pixel count is ~0 → RED. Post-fix: the
//! preedit-notify hook bumps the widget's repaint anchor → the partial frame
//! repaints the field with the marked glyphs → hundreds of changed pixels →
//! GREEN. The assertion reads the raw framebuffer delta (never a source string
//! / op-count proxy) and the harness dumps the post-composition PNG for review.
//!
//! ## DO NOT
//! Do NOT widen to a forced full clear (`resize` / full-window damage) — that
//! would mask the very idle-skip defect. Do NOT `#[ignore]`, delete, or weaken.

#![forbid(unsafe_code)]

use openapp_geo::{Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, UiEvent};
use openapp_signals::Signal;
use openapp_text::EditHistory;
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::WidgetApp;
use openapp_widgets::{rich_text_area_bound, rich_text_field_bound, text_area, text_field};

// ── on_main singleton-worker serializer (verbatim idiom). ──────────────────

use openapp_widgets_testkit::on_main;

const WIN: Size = Size {
    width: 800.0,
    height: 400.0,
};

/// 5 Hiragana — a wide, high-coverage marked composition (the canonical IME
/// trigger). Its glyphs paint a broad ink swath, so a genuine repaint changes
/// hundreds of pixels; an idle-skipped widget changes ~none.
const PREEDIT: &str = "こんにちは";

/// Minimum changed-pixel count in the field's text band that a real repaint of
/// the 5-glyph preedit produces. Empirically the fixed path changes many
/// hundreds; the pre-fix idle-skip changes essentially zero (a stray caret
/// sliver is well under this). Comfortably between the two regimes.
const INK_MIN: u32 = 120;

/// Per-channel delta above which a pixel counts as "changed" (AA / re-clear
/// rounding noise is under ~16).
const DELTA: u8 = 40;

fn install_defaults() {
    openapp_text::caret::install_default_text_model_registry_factory();
}

/// Count physical pixels in the band whose max per-channel delta between the
/// two framebuffers exceeds `DELTA`.
#[allow(clippy::too_many_arguments)]
fn changed_in_band(
    fb_a: &[u8],
    fb_b: &[u8],
    pw: u32,
    px0: u32,
    px1: u32,
    py0: u32,
    py1: u32,
) -> u32 {
    let row = (pw as usize) * 4;
    let mut n = 0u32;
    for y in py0..py1 {
        for x in px0..px1 {
            let o = (y as usize) * row + (x as usize) * 4;
            let d = (0..3)
                .map(|c| (fb_a[o + c] as i32 - fb_b[o + c] as i32).abs())
                .max()
                .unwrap_or(0);
            if d > DELTA as i32 {
                n += 1;
            }
        }
    }
    n
}

/// Core assertion: a preedit dispatched to the focused field must paint ink in
/// the field's text band under partial repaint.
fn assert_preedit_paints_ink(label: &str, h: &mut HeadlessHarness<WidgetApp>, field_id: WidgetId) {
    assert!(
        openapp_paint::partial_repaint_engaged(),
        "[{label}] partial repaint must be engaged for the idle-skip defect to be meaningful"
    );

    let field = {
        let __w606_input_0 = &mut *h;
        let __w606_input_1 = field_id;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let field_id: WidgetId = __w606_input_1;

        let rect = h.widget_bounds(field_id).expect("field must be laid out");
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
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    // Baseline: the focused EMPTY field.
    let fb_before = h.framebuffer_rgba();

    // Dispatch the marked composition + ONE partial-repaint tick.
    let _ = h.dispatch_event(&UiEvent::ImeComposition {
        preedit: PREEDIT.to_string(),
        cursor: Some((PREEDIT.len(), PREEDIT.len())),
    });
    h.tick();
    let fb_after = h.framebuffer_rgba();

    // Dump the post-composition frame for review (LOOK at the glyphs).
    let path = openapp_widgets_testkit::dump(h, &format!("ime-pixel/ime_preedit_{label}"))
        .expect("scenario dump")
        .directory
        .join("frame.png");

    // The field's inner text band (physical px, scale 1.0), inset a couple px
    // off each edge so the pill border / focus ring do not dominate.
    let (pw, ph) = h.physical_size();
    let px0 = ((field.origin.x + 3.0) as i32).max(0) as u32;
    let px1 = ((field.origin.x + field.size.width - 3.0) as i32).max(0) as u32;
    let px1 = px1.min(pw);
    let py0 = ((field.origin.y + 2.0) as i32).max(0) as u32;
    let py1 = ((field.origin.y + field.size.height - 2.0) as i32).max(0) as u32;
    let py1 = py1.min(ph);

    let changed = changed_in_band(&fb_before, &fb_after, pw, px0, px1, py0, py1);
    assert!(
        changed >= INK_MIN,
        "[{label}] IME preedit produced only {changed} changed pixels in the \
         field text band (need >= {INK_MIN}). Under partial repaint the marked \
         preedit '{PREEDIT}' must repaint the field body — a version/caret bump \
         from the ime_preedit_notify hook. 0-ish changed = the widget was \
         idle-skipped (the bug). PNG dumped to {path:?}.",
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// One arm per registered-model widget.
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn text_field_preedit_paints_under_partial_repaint() {
    on_main(|| {
        set_reduce_motion_for_test(true);
        install_defaults();
        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::new()));
        let handle = builder.handle();
        let field = builder.build();
        let app = WidgetApp::new_once(move || WidgetApp::root(field));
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
        let id = handle.widget_id().expect("field minted a WidgetId");
        assert_preedit_paints_ink("text_field", &mut h, id);
    });
}

#[test]
fn text_area_preedit_paints_under_partial_repaint() {
    on_main(|| {
        set_reduce_motion_for_test(true);
        install_defaults();
        let builder = text_area(EditHistory::new(openapp_text::GapBuffer::new()));
        let handle = builder.handle();
        let area = builder.build();
        let app = WidgetApp::new_once(move || WidgetApp::root(area));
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
        let id = handle.widget_id().expect("area minted a WidgetId");
        assert_preedit_paints_ink("text_area", &mut h, id);
    });
}

#[test]
fn rich_text_field_preedit_paints_under_partial_repaint() {
    on_main(|| {
        set_reduce_motion_for_test(true);
        install_defaults();
        let sig = Signal::new(String::new());
        let builder = rich_text_field_bound(sig);
        let handle = builder.handle();
        let field = builder.build();
        let app = WidgetApp::new_once(move || WidgetApp::root(field));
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
        let id = handle.widget_id().expect("rich field minted a WidgetId");
        assert_preedit_paints_ink("rich_text_field", &mut h, id);
    });
}

#[test]
fn rich_text_area_preedit_paints_under_partial_repaint() {
    on_main(|| {
        set_reduce_motion_for_test(true);
        install_defaults();
        let sig = Signal::new(String::new());
        let builder = rich_text_area_bound(sig);
        let handle = builder.handle();
        let area = builder.build();
        let app = WidgetApp::new_once(move || WidgetApp::root(area));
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
        let id = handle.widget_id().expect("rich area minted a WidgetId");
        assert_preedit_paints_ink("rich_text_area", &mut h, id);
    });
}
