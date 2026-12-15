//! §3.10 CONFORMANCE — Seam-map row 149: `phase3_dirty_tracking_at_
//! scale` cross-crate ship-gate — DamageSet trace emission + bounded
//! bbox.
//!
//! NORMATIVE SOURCE: docs/ARCHITECTURE.md §3.10 "Seam map (v0.1)",
//! row 149.
//!
//! DOC-CLAIMED CONTRACT (row 149 producer/consumer/test columns):
//! "Producer: `Runtime::paint` calls `compute_damage_set(viewport)` and
//! emits `paint::damage_rect` trace events with `w`, `h`,
//! `full_repaint`, `rect_count` attributes when `bounding_rect()`
//! returns `Some(_)`. Consumer: 50-button + 1-text column body driven
//! through `run_synthetic` for 10 ticks; `TestSubscriber` accumulator
//! records every `paint::damage_rect` event. Assert: ≥1 trace event
//! observed; non-zero bbox width AND height; bbox `<= 2× viewport` in
//! each axis."
//!
//! This is the cross-crate Wave-B convergence seam: openapp-widget
//! (read-tracking + dirty bits + DamageSet computation) → openapp-paint
//! (DamageSet) → openapp-trace (`paint::damage_rect` event) → openapp-
//! platform (`run_synthetic` driver). CONFORMANT → GREEN.

use openapp::{
    button, column, derived, text, Modifiers, MouseButton, Point, ReadSignal, Signal, Size,
};
use openapp::{UiEvent, WidgetApp, WindowConfig};
use openapp_platform::run_synthetic::run_synthetic;
use openapp_trace::{OwnedFieldValue, TestSubscriber, TraceKind};

const WINDOW_W: f32 = 800.0;
const WINDOW_H: f32 = 600.0;

/// Row 149 — DOC FEATURE: a 50-button + 1-text column driven through
/// `run_synthetic` emits ≥1 `paint::damage_rect` event carrying a
/// non-zero, bounded (≤ 2× viewport) bounding box.
///
/// CONFORMANT → GREEN. `Runtime::paint` emits `paint::damage_rect` at
/// `crates/openapp-widget/src/runtime.rs:5751` whenever the DamageSet's
/// `bounding_rect()` is `Some`.
#[test]
fn s149_damage_rect_events_fire_with_bounded_bbox() {
    let installed = TestSubscriber::install();

    let counter = Signal::new(0_i32);
    let display: ReadSignal<String> = derived(move || format!("Count: {}", counter.get()));
    let col = openapp_widget::build_arena::paint_build(|| {
        let mut col = column().child(text(display));
        for i in 0..50 {
            col = col.child(button(format!("Btn {i}")));
        }
        col
    });
    let app = WidgetApp::new_once(|| WidgetApp::root(col));

    // Benign mouse-moves: the first tick's layout dirties every newly
    // inserted widget (DirtyBits::new_dirty) → viewport-sized damage.
    let events: Vec<UiEvent> = (0..3)
        .map(|_| {
            openapp_platform::input_recipe::MouseMove {
                pos: Point::new(WINDOW_W - 1.0, WINDOW_H - 1.0),
                modifiers: Modifiers::NONE,
            }
            .build()
        })
        .chain(std::iter::once(
            openapp_platform::input_recipe::MouseUp {
                pos: Point::new(WINDOW_W - 1.0, WINDOW_H - 1.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        ))
        .collect();

    run_synthetic(
        app,
        WindowConfig::default().size(Size {
            width: WINDOW_W,
            height: WINDOW_H,
        }),
        events,
        10,
    )
    .expect("ARCH §3.10 row 149: run_synthetic MUST drive the tick mix without error");

    let sub = installed.subscriber();
    let damage_events: Vec<_> = sub
        .records()
        .into_iter()
        .filter(|r| r.kind == TraceKind::Event && r.name == "paint::damage_rect")
        .collect();

    assert!(
        !damage_events.is_empty(),
        "ARCH §3.10 row 149: the DamageSet plumbing MUST emit ≥1 `paint::damage_rect` \
         trace event during the synthetic run (compute_damage_set → bounding_rect Some)"
    );

    // Non-zero AND bounded bbox in each axis (≤ 2× viewport — the
    // structural-impossibility ceiling).
    let mut saw_nonzero_bbox = false;
    for ev in &damage_events {
        let mut w = 0.0_f64;
        let mut h = 0.0_f64;
        for (k, v) in &ev.fields {
            match (k.as_str(), v) {
                ("w", OwnedFieldValue::F64(f)) => w = *f,
                ("h", OwnedFieldValue::F64(f)) => h = *f,
                _ => {}
            }
        }
        if w > 0.0 && h > 0.0 {
            saw_nonzero_bbox = true;
            assert!(
                w <= 2.0 * f64::from(WINDOW_W) && h <= 2.0 * f64::from(WINDOW_H),
                "ARCH §3.10 row 149: damage bbox MUST stay ≤ 2× viewport in each axis \
                 (structural-impossibility ceiling). Got w={w}, h={h}"
            );
        }
    }
    assert!(
        saw_nonzero_bbox,
        "ARCH §3.10 row 149: at least one `paint::damage_rect` event MUST report a \
         non-zero (w>0 && h>0) bounding box"
    );
}
