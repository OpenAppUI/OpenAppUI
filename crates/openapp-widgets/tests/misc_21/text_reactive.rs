//! P1.9 — `text(derived(move || count.get().to_string()))` reactive
//! update test (PLAN §8.2 widgets #2).
//!
//! Drives the widget through 100 distinct values, paints each frame to a
//! 200×40 Skia raster surface via the `test_support` golden harness, and
//! asserts:
//!
//! 1. **The derived signal recomputed exactly 100 times** — observed via
//!    the canonical `derived::recompute` named trace event emitted by
//!    `openapp-signals` at the recompute site (per ARCH §15.2 + PLAN
//!    §8.2 #1, wired in P1.5.2). This replaces the P1.9 sentinel-effect
//!    counter workaround per Q43 (Staff Adj 8 → P1.5.2 binding).
//! 2. The final-frame surface byte-matches a committed golden at
//!    `tests/goldens/text_count_100.png`.
//!
//! Per the P1.9 card §"Failure escalation", Skia text rasterization can
//! drift across hosts; this test uses `GoldenMode::LocalChange` with a
//! 1 % tolerance to absorb AA / hinting noise.

#[allow(unused_imports)]
use openapp_widgets_testkit as common;

use common::{new_skia_surface, on_main, render_one_frame};
use openapp_paint::{
    test_support::golden::{assert_painted_goldens, GoldenMode},
    Color, Paint, Painter,
};
use openapp_signals::{derived, ReadSignal, Signal, SignalRuntime, SignalScope};
use openapp_trace::TestSubscriber;
use openapp_widgets::text;
use openapp_widgets::Styled; // CARD A7 — text-family style-PROPERTY builders come from this trait

/// PLAN §8.2 widgets #2 — Text reactive update.
///
/// 100 writes to `count`; each write retriggers `display = derived(|| count
/// .get().to_string())` because the integer-to-string mapping is
/// injective. The `openapp-signals` `derived::recompute` named trace
/// event fires once per re-evaluation; a `TestSubscriber` records each
/// emission, and the post-loop count is asserted == 100. The final
/// frame (count == 100) is asserted against the committed golden.
#[test]
fn text_reactive_update_writes_100_times_and_final_golden_matches() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
                                                      // Install the named-event TestSubscriber FIRST so the
                                                      // registration-time recompute `derived(...)` performs is
                                                      // captured. We drain the pre-loop events right after building
                                                      // the derived so the post-loop assertion is exactly == 100.
        let mut installed = TestSubscriber::install();

        let scope = SignalScope::new();
        scope.run(|| {
            // ── Reactive state ──────────────────────────────────────────
            //
            // `Signal<T>` is `Copy` only when `T: Copy` (P1.1 derives
            // `Copy` so the bound flows from `T`). `Signal<String>` is
            // therefore `Clone` but not `Copy`; we clone before moving
            // into the text widget.
            let count: Signal<i32> = Signal::new(0);
            let display: ReadSignal<String> = derived({
                let count = count.clone();
                move || count.get().to_string()
            });

            // Drain the pre-loop events: `derived(...)` runs once at
            // registration to populate the output cell + capture the
            // dep set; `Signal::new(0)` emits a `signal::set` we also
            // don't want counted.
            let registration = installed.subscriber_mut().drain();
            let ids: Vec<_> = registration
                .iter()
                .filter_map(display_recompute_id)
                .collect();
            assert_eq!(
                ids.len(),
                1,
                "display registration must identify one real computation"
            );
            let display_comp_id = ids[0];

            let widget = text(display).font_size(20.0).color(Color::rgb(0, 0, 0));

            let mut surface_slot: Option<skia_safe::Surface> = Some(new_skia_surface(200, 40));

            // ── Drive: 100 distinct writes, paint each frame ────────────
            for i in 1..=100 {
                count.set(i);
                SignalRuntime::flush();
                render_one_frame(&widget, &mut surface_slot);
            }
            assert!(surface_slot.is_some(), "surface dropped");

            // ── Assertion 1: derived recomputed 100 times ───────────────
            //
            // P1.5.2 wires `derived::recompute` at the canonical site
            // in `openapp-signals::graph::run_computation`. One
            // emission per re-execution of a `Derived` computation;
            // the integer-to-string mapping is injective so every
            // `count.set(i)` triggers a re-compute. P1.1's
            // `T: PartialEq` memoization (Q31) guarantees no spurious
            // re-fires.
            let recomputes = installed
                .subscriber()
                .records()
                .iter()
                .filter(|record| display_recompute_id(record) == Some(display_comp_id))
                .count();
            assert_eq!(
                recomputes, 100,
                "derived::recompute span count: expected 100 \
                 (one SpanEnter per `count.set(i)` for i in 1..=100); got {recomputes}"
            );

            // ── Assertion 2: final-frame golden match ───────────────────
            //
            // Per card §"Failure escalation", Skia text rasterization
            // drifts across hosts (font hinting / AA varies). Use
            // Shared local-change comparison; local text changes cannot be diluted.
            let result =
                assert_painted_goldens("text_count_100", (200, 40), GoldenMode::LocalChange, |p| {
                    paint_frame(p, &widget, 200.0, 40.0)
                });
            if let Err(e) = result {
                panic!("final-frame golden mismatch: {e}");
            }
        });
        // `installed` drops here — restores the prior subscriber.
        drop(installed);
    });
}

/// One frame as [`render_one_frame`] paints it: a white `width`×`height`
/// backdrop under `widget` in the light theme.
fn paint_frame(
    painter: &mut dyn Painter,
    widget: &dyn openapp_widget::Widget,
    width: f32,
    height: f32,
) {
    let bounds = openapp_geo::space::Rect::new(0.0, 0.0, width, height);
    painter.fill_rect(bounds, &Paint::Solid(Color::rgba(0xFF, 0xFF, 0xFF, 0xFF)));
    common::paint_prepared_fixture(
        (
            widget,
            bounds,
            &common::PaintFixture::new(&openapp_style::Theme::light()),
        ),
        painter,
    );
}

fn display_recompute_id(record: &openapp_trace::TraceRecord) -> Option<u64> {
    if record.kind != openapp_trace::TraceKind::SpanEnter || record.name != "derived::recompute" {
        return None;
    }
    record
        .fields
        .iter()
        .find_map(|(key, value)| match (key.as_str(), value) {
            ("comp_id", openapp_trace::OwnedFieldValue::U64(id)) => Some(*id),
            _ => None,
        })
}

#[test]
fn display_identity_controls_reject_other_missing_and_wrong_kind_records() {
    on_main(|| {
        let installed = TestSubscriber::install();
        let value = openapp_signals::Signal::new(1u32);
        let _display = derived(move || value.get().to_string());
        let mut record = installed
            .subscriber()
            .records()
            .into_iter()
            .find(|record| display_recompute_id(record).is_some())
            .expect("actual registration span");
        let expected = display_recompute_id(&record).unwrap();
        assert_ne!(display_recompute_id(&record), Some(expected + 1));
        let fields = record.fields.clone();
        record.fields.clear();
        assert_eq!(display_recompute_id(&record), None);
        record.fields = fields;
        record.kind = openapp_trace::TraceKind::SpanExit;
        assert_eq!(display_recompute_id(&record), None);
        record.kind = openapp_trace::TraceKind::SpanEnter;
        record.name = "effect::run".into();
        assert_eq!(display_recompute_id(&record), None);
    });
}
