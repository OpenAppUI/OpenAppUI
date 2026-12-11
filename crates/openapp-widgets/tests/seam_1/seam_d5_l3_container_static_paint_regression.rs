//! **P3.5.3 mechanism witness — static-paint backward-compat regression pin.**
//!
//! Maps to `docs/build/phase3.5/p3-5-3-container-background-reactive.md`
//! §5 "NEW T1." Cell sub-axis: **D5 × L3 — reactive-surface**.
//!
//! Asserts that the existing static-paint call shape —
//! `container().background(Paint::Solid(Color::rgb(R, G, B)))` — still
//! works post-fix. The `impl Into<MaybeSignal<Paint>>` builder
//! signature accepts a bare `Paint` via the
//! `impl<T> From<T> for MaybeSignal<T>` blanket
//! (`crates/openapp-widget/src/maybe_signal.rs:60-64`); the paint body
//! reads via `MaybeSignal::value` `.get()` which clones the held
//! value — no signal subscription, no auto-tracking edge — identical
//! observable behavior to the pre-fix `Option<Paint>::Some(paint)`
//! shape.
//!
//! **Load-bearing per AP#18.** A hypothetical revert of the builder
//! signature to `pub fn background(mut self, paint: Paint)` (no
//! `Into<MaybeSignal<Paint>>`) would still allow this call site to
//! compile (Paint matches Paint directly); the regression-pin
//! load-bearing-ness is that the recorded `Paint::Solid(R, G, B)`
//! pixel-tuple matches expectations across the upgrade. A hypothetical
//! revert of the field type to `Option<Paint>` while keeping
//! `impl Into<MaybeSignal<Paint>>` would fail to compile (the field
//! initializer would not match). Together these pins close the static
//! call shape backward-compat.

#![forbid(unsafe_code)]

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::{
    test_support::mock::{MockPainter, PaintCall},
    Color, Paint,
};
use openapp_widgets::container;
use openapp_widgets::Styled;

#[allow(unused_imports)]
use crate::common;

use common::{on_main, paint_into_mock};

/// Extract the [`Color`] recorded on the first `FillRrect` call of a
/// [`MockPainter`]. Panics if no `FillRrect` was emitted or the
/// recorded paint was not [`Paint::Solid`].
fn first_fill_rrect_color(painter: &MockPainter) -> Color {
    for call in &painter.calls {
        if let PaintCall::FillRrect {
            paint: Paint::Solid(c),
            ..
        } = call
        {
            return *c;
        }
    }
    panic!(
        "expected at least one FillRrect call with Paint::Solid; \
         got {:?}",
        painter.calls
    )
}

const BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 100.0,
        height: 60.0,
    },
};

// SEAM-TEST-TAXONOMY: cell=D5×L3; kind=mechanism-witness; mechanism=container-background-static-paint-backward-compat-via-from-blanket-into-maybe-signal
#[test]
fn seam_d5_l3_container_static_paint_renders_unchanged() {
    // The static-paint regression pin. A `container().background(Paint::Solid(...))`
    // call site — the canonical pre-fix shape preserved verbatim in
    // every existing workspace call site (`examples/todo`,
    // `examples/widget-showcase`, `examples/text-playground`, the
    // container_paint integration tests) — MUST still paint the
    // same Paint::Solid color on the recorded fill_rrect call.
    let recorded_color = on_main(|| {
        let container_widget = container().background(Paint::Solid(Color::rgb(0xAA, 0xBB, 0xCC)));
        let painter = paint_into_mock(&container_widget, BOUNDS);
        first_fill_rrect_color(&painter)
    });

    assert_eq!(
        recorded_color,
        Color::rgb(0xAA, 0xBB, 0xCC),
        "Container::background(Paint::Solid(#AABBCC)) (static-paint call shape) must paint \
         #AABBCC unchanged post-P3.5.3. Got {:?}. If the recorded color differs the \
         `impl<T> From<T> for MaybeSignal<T>` blanket coercion or the `MaybeSignal::value` \
         clone-read path is broken.",
        recorded_color
    );
}

// SEAM-TEST-TAXONOMY: cell=D5×L3; kind=mechanism-witness; mechanism=container-default-background-transparent-short-circuits-fill-rrect
#[test]
fn seam_d5_l3_container_default_background_skips_fill_rrect() {
    // The transparent-sentinel short-circuit pin. The default
    // `MaybeSignal::value(Paint::TRANSPARENT)` (alpha == 0) MUST
    // skip the `fill_rrect` call entirely — identical observable
    // behavior to the pre-fix `Option<Paint>::None` "no fill"
    // sentinel. Pre-fix: `container_paints_background_when_set`'s
    // second assertion (no `.background` → no `fill_rrect`) pinned
    // the same shape against `Option<Paint>::None`. This test pins
    // the equivalent against the new transparent-paint sentinel.
    let recorded_fill_count = on_main(|| {
        let container_widget = container();
        let painter = paint_into_mock(&container_widget, BOUNDS);
        painter
            .calls
            .iter()
            .filter(|c| matches!(c, PaintCall::FillRrect { .. }))
            .count()
    });

    assert_eq!(
        recorded_fill_count, 0,
        "Container with default `MaybeSignal::value(Paint::TRANSPARENT)` background MUST NOT \
         emit a `fill_rrect` call (the transparent-sentinel short-circuit at \
         `is_fully_transparent`). Got {} fill_rrect call(s). If non-zero the short-circuit \
         is broken — the default constructor would paint zero-alpha black on every frame, \
         leaking the upgrade as a perf regression even though the user-visible pixels are \
         unchanged.",
        recorded_fill_count
    );
}
