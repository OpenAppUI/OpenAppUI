//! **P3.5.3 mechanism witness — `Container::background` reactive (`MaybeSignal<Paint>`).**
//!
//! Maps 1-to-1 to
//! `docs/build/phase3.5/p3-5-3-container-background-reactive.md`.
//! Cell sub-axis: **D5 × L3 — reactive-surface** + **D7 × L5 — cascade**.
//!
//! # Closure-sharing protocol §5 — flipped GREEN
//!
//! Pre-P3.5.3 (main HEAD `d7371b5` / `96cdcd1`): `Container::background`
//! accepted a STATIC `Paint` only — a `Signal<Paint>` argument failed
//! to compile (the body was `#[cfg(any())]`-gated; the function
//! `panic!`'d at runtime to assert the carrier flip). This file landed
//! that pre-fix RED state per AP#15 BINDING.
//!
//! Post-P3.5.3: the builder accepts `impl Into<MaybeSignal<Paint>>`;
//! the paint body reads via `MaybeSignal::get()` which subscribes the
//! P3.6 auto-tracking edge; a `set()` on the underlying signal flips
//! the widget's paint-dirty bit and the next paint reads the new
//! value. The cascade pin below is load-bearing per AP#18 — a
//! hypothetical revert of `.get()` to `.peek()` (Pitfall 4) would
//! flip this test RED; a hypothetical revert of the field type to
//! `Option<Paint>` would fail compilation.

#![forbid(unsafe_code)]

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::{
    test_support::mock::{MockPainter, PaintCall},
    Color, Paint,
};
use openapp_signals::Signal;
use openapp_widgets::container;
use openapp_widgets::Styled;

#[allow(unused_imports)]
use openapp_widgets_testkit as common;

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

// SEAM-TEST-TAXONOMY: cell=D5×L3; kind=mechanism-witness; mechanism=container-background-maybe-signal-cascades-on-theme-signal-flip
#[test]
fn seam_p3_5_3_container_background_repaints_on_signal_flip() {
    // The signal-flip cascade pin. Constructs a `Signal<Paint>` set
    // to white (#FFFFFF — `Theme::light().surface`), wraps a
    // `Container` around it, paints frame 1 (witness: backdrop is
    // #FFFFFF), then calls `signal.set(Paint::Solid(#2C2C2E))` —
    // emulating `theme.set(Theme::dark())` cascading through a
    // `Signal<Paint>` source — and paints frame 2 (witness: backdrop
    // is #2C2C2E — the auto-tracking edge fired and the next paint
    // read the new value).
    //
    // Pre-P3.5.3 the builder didn't accept `Signal<Paint>` (compile
    // error); the static field never re-read on signal flip. Post-fix
    // both branches pass.
    let (frame_1_color, frame_2_color) = on_main(|| {
        let bg: Signal<Paint> = Signal::new(Paint::Solid(Color::rgb(0xFF, 0xFF, 0xFF)));
        let container_widget = container().background(bg.clone()).corner_radius(0.0);

        // Frame 1 — backdrop reads `#FFFFFF` (Theme::light().surface).
        let painter_1 = paint_into_mock(&container_widget, BOUNDS);
        let c1 = first_fill_rrect_color(&painter_1);

        // Flip the signal mid-test — emulates the cascade-write path
        // a `theme.set(Theme::dark())` would drive through a derived
        // `Signal<Paint>`.
        bg.set(Paint::Solid(Color::rgb(0x2C, 0x2C, 0x2E)));

        // Frame 2 — backdrop reads `#2C2C2E` (Theme::dark().surface).
        // Pre-fix: the static `Option<Paint>` captured the prior
        // value at construction time; frame 2 would paint `#FFFFFF`.
        // Post-fix: the `MaybeSignal::get()` re-reads through the
        // signal; the new value lands.
        let painter_2 = paint_into_mock(&container_widget, BOUNDS);
        let c2 = first_fill_rrect_color(&painter_2);

        (c1, c2)
    });

    assert_eq!(
        frame_1_color,
        Color::rgb(0xFF, 0xFF, 0xFF),
        "P3.5.3 frame 1: container backdrop must read the initial signal value `#FFFFFF`"
    );
    assert_eq!(
        frame_2_color,
        Color::rgb(0x2C, 0x2C, 0x2E),
        "P3.5.3 frame 2: container backdrop must reflect the post-set signal value `#2C2C2E`. \
         Got {:?}. If this is `#FFFFFF` the cascade is broken — either `.peek()` is used \
         instead of `.get()` (Pitfall 4) or the field reverted to a static capture.",
        frame_2_color
    );
}
