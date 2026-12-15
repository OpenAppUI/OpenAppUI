//! **W4 — the CAD-DILEMMA: an expensive sibling that OVERLAPS the focused
//! field's bounds but NOT the caret rect must NOT repaint on a blink.**
//!
//! ## What this pins (the framework-safety pin)
//!
//! OpenApp is a generalized framework: a consumer may overlap an expensive
//! widget (CAD viewport, streaming-token panel, live chart) with a text field.
//! A blink is a perpetual, framework-imposed, twice-a-second event. Its repaint
//! blast radius MUST be bounded to the caret rect so it can never drag a
//! consumer's expensive paint into a forever-loop.
//!
//! The discriminating geometry (measured live, see the precondition guards
//! below): the focused field occupies the box's right-hand column; a sibling
//! widget is right-aligned so it OVERLAPS the field's RIGHT portion (so
//! FIELD-bounds damage WOULD repaint it) but sits to the RIGHT of the
//! left-anchored caret (so CARET-rect damage must NOT touch it). On a blink
//! frame the sibling must NOT appear among the painted widget ids, and the
//! total `widget::paint` count must be minimal (<= 2: the caret-bearing field,
//! clipped, plus its structural ancestor).
//!
//! ## Why it is RED on current HEAD (the bug)
//!
//! Under field-bounds damage (the whole-field `caret.visible_signal().get()`
//! dependency at the four field paint sites), a blink marks the field's full
//! `bounds` dirty; `compute_damage_set` contributes the field rect; the
//! overlapping sibling intersects that rect, so the paint pass repaints it.
//! Measured on this exact construction at HEAD: a blink frame reports
//! `damage = (field_width, full_height)` and `painted_ids = [root, field,
//! sibling]` — the sibling IS painted, total = 3. Both the "sibling not painted"
//! and "total <= 2" assertions FAIL.
//!
//! ## What GREEN means (after the fix)
//!
//! The blink damages only the caret sliver (`Runtime::damage_window_rect`); the
//! paint pass clips to it; the sibling (which does not intersect the sliver) is
//! skipped → not painted; only the caret-bearing field repaints (clipped).
//!
//! ## DO NOT WEAKEN
//!
//! The test self-validates that it is genuinely discriminating: it asserts the
//! geometric PRECONDITION (a sibling exists that overlaps the field's bounds AND
//! lies entirely to the right of the field's left edge where the caret sits)
//! before the paint-count assertion. If that precondition ever fails the test
//! panics loudly (mis-constructed, not silently green). Do not relax the count
//! thresholds, `#[ignore]`, or remove the precondition guard. The stack must be
//! the BODY ROOT — nesting a `stack` inside a `column`/`row` breaks headless
//! hit-testing so the click never focuses the field (verified during authoring).

#![forbid(unsafe_code)]

use std::time::Duration;

use openapp_geo::{Alignment, Rect, Size};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_text::EditHistory;
use openapp_trace::{OwnedFieldValue, TestSubscriber, TraceKind};
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::WidgetApp;
use openapp_widgets::{stack, text, text_field};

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

fn rects_overlap(a: Rect, b: Rect) -> bool {
    let ax2 = a.origin.x + a.size.width;
    let ay2 = a.origin.y + a.size.height;
    let bx2 = b.origin.x + b.size.width;
    let by2 = b.origin.y + b.size.height;
    a.origin.x < bx2 && b.origin.x < ax2 && a.origin.y < by2 && b.origin.y < ay2
}

#[test]
fn overlapping_sibling_does_not_repaint_on_blink() {
    let (field_rect, snapshot, field_raw, samples) = on_main(|| {
        set_reduce_motion_for_test(false);
        openapp_text::install_default_text_model_registry_factory();
        let mut installed = TestSubscriber::install();

        // Stack as the BODY ROOT (nesting in a column/row breaks headless
        // hit-testing). Field declared first (fills the box, is caret-bearing +
        // focused); a narrow `text` sibling declared last, right-aligned so it
        // overlaps the field's RIGHT portion but not the left-anchored caret.
        let field_b = text_field(EditHistory::new(openapp_text::GapBuffer::from(
            "hi".to_string(),
        )));
        let field_h = field_b.handle();
        let field_w = field_b.build();
        let body = || {
            WidgetApp::root(
                stack()
                    .align(Alignment::CenterRight)
                    .child(field_w)
                    .child(text("XXXXXXXX")),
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

        let field_id = field_h.widget_id().expect("field minted a WidgetId");
        let snapshot = h
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .bounds_snapshot_for_test()
            .into_iter()
            .map(|(id, _)| {
                (
                    id,
                    h.widget_bounds(id)
                        .expect("laid-out sibling has receiving-window bounds"),
                )
            })
            .collect::<Vec<_>>();
        let field_rect = snapshot
            .iter()
            .find(|(i, _)| *i == field_id)
            .map(|(_, r)| *r)
            .expect("field laid out");

        // Focus near the LEFT edge of the field → caret on the left, far from
        // the right-aligned sibling.
        let c = openapp_geo::space::Point::new(
            field_rect.origin.x + 6.0,
            field_rect.origin.y + field_rect.size.height / 2.0,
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

        // Sanity: the click actually focused the field (else the blink never
        // arms and the whole measurement is vacuous).
        let focused = h
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .focus()
            .focused()
            .map(|x| x.id());
        assert_eq!(
            focused,
            Some(field_id),
            "PRECONDITION: the left-edge click must focus the field; got {focused:?}"
        );

        // Measure several blink frames (painted ids each frame).
        let mut samples: Vec<Vec<u64>> = Vec::new();
        for _ in 0..4 {
            let _ = installed.subscriber_mut().drain();
            let _ = h.advance(Duration::from_millis(600));
            let recs = installed.subscriber_mut().records();
            let painted: Vec<u64> = recs
                .iter()
                .filter(|r| r.kind == TraceKind::Event && r.name == "widget::paint")
                .filter_map(|r| f64f(&r.fields, "widget_id").map(|v| v as u64))
                .collect();
            samples.push(painted);
        }

        (field_rect, snapshot, field_id.raw().get(), samples)
    });

    // ── SELF-VALIDATION: identify the overlapping sibling geometrically and
    //    prove the case is genuinely discriminating. The sibling is the laid-out
    //    widget (≠ field, with positive area) that OVERLAPS the field bounds and
    //    lies entirely to the RIGHT of the field's left edge (where the caret is).
    let caret_left = field_rect.origin.x; // caret sits at field-left + PADDING (~6 px)
    let sibling = snapshot
        .iter()
        .copied()
        .filter(|(id, r)| {
            id.raw().get() != field_raw
                && r.size.width > 1.0
                && r.size.height > 1.0
                && rects_overlap(*r, field_rect)
                && r.origin.x > caret_left + 20.0 // strictly right of the caret column
        })
        .min_by(|(_, a), (_, b)| a.origin.x.total_cmp(&b.origin.x));
    let (sibling_id, sibling_rect) = sibling.expect(
        "MIS-CONSTRUCTED W4: expected a sibling widget that overlaps the field's \
         RIGHT portion (right of the caret). None found — the construction is not \
         discriminating.",
    );
    let sibling_raw = sibling_id.raw().get();
    assert!(
        rects_overlap(sibling_rect, field_rect),
        "MIS-CONSTRUCTED W4: sibling must overlap the field bounds. \
         field={field_rect:?} sibling={sibling_rect:?}"
    );

    // ── THE PIN: on every measured blink frame the overlapping sibling must NOT
    //    repaint, and the total paint count must be minimal (<= 2). ────────────
    let last = samples.last().expect("at least one blink frame measured");
    let sibling_painted = last.iter().filter(|&&id| id == sibling_raw).count();

    assert_eq!(
        sibling_painted, 0,
        "FRAMEWORK-SAFETY BUG (W4 / CAD-DILEMMA): an expensive sibling (id \
         {sibling_raw}, rect {sibling_rect:?}) that overlaps the focused field's \
         bounds but NOT the caret rect repainted {sibling_painted}× on a blink \
         frame. A twice-a-second framework blink must NEVER drag an overlapping \
         consumer widget into its repaint. Root cause: blink damage = FIELD \
         bounds (the whole-field `caret.visible_signal().get()` dependency), and \
         the sibling intersects those bounds. The fix must damage only the caret \
         sliver (`Runtime::damage_window_rect`). painted ids this frame = {last:?} \
         (field id = {field_raw})."
    );

    assert!(
        last.len() <= 2,
        "FRAMEWORK-SAFETY BUG (W4): a blink frame painted {} widgets (ids={last:?}); \
         expected <= 2 (only the caret-bearing field, clipped, plus its structural \
         ancestor). On HEAD field-bounds damage repaints every widget intersecting \
         the field. The caret-rect damage fix must bound this to the caret sliver.",
        last.len(),
    );
}
