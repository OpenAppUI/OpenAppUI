//! **W3 — BEHAVIORAL witness: a caret blink damages ONLY the caret's own thin
//! rect, not the whole field (and not the window).**
//!
//! ## What this pins
//!
//! The architect's invariant #3 (the spatial fix): a blink toggle must produce
//! a `paint::damage_rect` that is a THIN caret sliver — width < ~5 px, height ≈
//! one text line — with `full_repaint == false`. It must NOT be the field's
//! bounds (≈ field width × ~28 px) and must NOT be the window. This is the
//! non-negotiable framework-safety bound: a twice-a-second framework-imposed
//! blink must never re-damage an arbitrarily expensive consumer widget that
//! overlaps the field.
//!
//! ## Why it is RED on current HEAD (the bug)
//!
//! The field paint reads `caret.visible_signal().get()` (rich_text_field.rs:766
//! / text_field.rs:1447 / the area mirrors), which registers a reactive paint
//! dependency on the WHOLE field. Every blink toggle marks the field's
//! `paint_dirty` bit, so `compute_damage_set` contributes the field's full
//! `bounds` → the damage rect is the FIELD's width × ~28 px. The throwaway
//! probe `tests/_probe_blink_damage.rs` measures exactly this: on HEAD a blink
//! frame reports `damage = (field_width, 27.6)` (e.g. 292×27.6 in the redesign,
//! 1200×27.6 for a full-width field) — the whole field, NOT a caret sliver. So
//! the `damage.width < 5` assertion FAILS on HEAD.
//!
//! ## What GREEN means (after the fix)
//!
//! The four field caret-paint reads switch `.get()` → `.peek()` (no whole-field
//! dependency), and the focus-gated blink timer calls a new
//! `Runtime::damage_window_rect(caret_window_rect)` that folds ONLY the caret
//! rect into the DamageSet. The paint pass clips to that sliver, so the
//! `paint::damage_rect` reports a thin caret-sized rect.
//!
//! ## DO NOT WEAKEN
//!
//! Do not widen the width threshold to admit field bounds, accept
//! `full_repaint`, `#[ignore]`, or measure a non-blink frame. The field is
//! placed in a bounded-width row so "caret sliver" (~2 px) is unambiguously
//! distinct from "field bounds" (hundreds of px). Damage must be measured on a
//! frame whose ONLY repaint trigger is the blink toggle.

#![forbid(unsafe_code)]

use std::time::Duration;

use openapp_geo::{Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton};
use openapp_text::EditHistory;
use openapp_trace::{OwnedFieldValue, TestSubscriber, TraceKind};
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::WidgetApp;
use openapp_widgets::{column, row, text, text_field};

// ── on_main singleton-worker serializer (verbatim idiom). ──────────────────

use openapp_widgets_testkit::on_main;

const WIN: Size = Size {
    width: 1200.0,
    height: 900.0,
};

fn f64f(fields: &[(String, OwnedFieldValue)], k: &str) -> Option<f64> {
    fields
        .iter()
        .find(|(kk, _)| kk == k)
        .and_then(|(_, v)| match v {
            OwnedFieldValue::F64(n) => Some(*n),
            OwnedFieldValue::U64(n) => Some(*n as f64),
            OwnedFieldValue::I64(n) => Some(*n as f64),
            _ => None,
        })
}

/// Advance one blink period (advance() also paints) and capture that frame's
/// `paint::damage_rect` (w, h, full_repaint).
fn measure_blink_damage(
    h: &mut HeadlessHarness<WidgetApp>,
    sub: &mut TestSubscriber,
) -> Option<(f64, f64, bool, u64)> {
    let _ = sub.drain();
    let _ = h.advance(Duration::from_millis(600));
    let recs = sub.records();
    let dmg = recs
        .iter()
        .find(|r| r.kind == TraceKind::Event && r.name == "paint::damage_rect")?;
    let w = f64f(&dmg.fields, "w").unwrap_or(-1.0);
    let hgt = f64f(&dmg.fields, "h").unwrap_or(-1.0);
    let full = f64f(&dmg.fields, "full_repaint").unwrap_or(0.0) != 0.0;
    let rc = f64f(&dmg.fields, "rect_count").unwrap_or(0.0) as u64;
    Some((w, hgt, full, rc))
}

#[test]
fn blink_damages_only_a_thin_caret_sliver_not_the_field() {
    let (field_rect, samples) = on_main(|| {
        set_reduce_motion_for_test(false);
        openapp_text::install_default_text_model_registry_factory();
        let mut installed = TestSubscriber::install();

        // Place the field in a bounded row so its width is a few hundred px and
        // clearly distinct from a ~2 px caret sliver. A sibling spacer keeps the
        // field from stretching to the full window width.
        let builder = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "hello world".to_string(),
        )));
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
        let field_rect = {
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

        // Measure several blink frames so a transient first-frame artifact does
        // not decide the verdict.
        let mut samples = Vec::new();
        for _ in 0..4 {
            if let Some(s) = measure_blink_damage(&mut h, installed.subscriber_mut()) {
                samples.push(s);
            }
        }
        (field_rect, samples)
    });

    assert!(
        !samples.is_empty(),
        "no `paint::damage_rect` event captured on any blink frame — the blink \
         produced no damage at all (field rect = {field_rect:?})"
    );

    // Take the last sample (steady-state blink frame).
    let (w, hgt, full, rc) = *samples.last().unwrap();

    assert!(
        !full,
        "FRAMEWORK-SAFETY BUG (W3): a blink frame reported full_repaint=true — \
         the whole window repaints per blink. Damage must be a caret sliver. \
         (samples={samples:?})"
    );

    assert!(
        w > 0.0 && w < 5.0,
        "FRAMEWORK-SAFETY BUG (W3): a blink toggle of a focused field must damage \
         ONLY the caret's thin rect (width < ~5 px). Observed damage width = \
         {w:.1} px (height={hgt:.1}, rect_count={rc}). The field's own bounds are \
         {fw:.1}×{fh:.1} px — a damage width near the field width means the WHOLE \
         FIELD repaints per blink (the `caret.visible_signal().get()` whole-field \
         paint dependency at the four field paint sites). The fix flips those \
         reads to `.peek()` and damages only the caret rect via \
         `Runtime::damage_window_rect`. samples={samples:?}",
        w = w,
        hgt = hgt,
        rc = rc,
        fw = field_rect.size.width,
        fh = field_rect.size.height,
    );

    // Height should be ≈ one text line (the caret is ~1.4× the font size, ~28 px
    // at the default size). Pin it to "roughly one line", not the window height.
    assert!(
        hgt > 5.0 && hgt < 60.0,
        "W3: caret damage height {hgt:.1} px is outside the ~one-line band \
         (expected ~10–40 px). samples={samples:?}"
    );
}
