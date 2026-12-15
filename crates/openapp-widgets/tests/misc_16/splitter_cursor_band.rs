//! Phase 5.4 (p5-4-01b) — BEHAVIORAL acceptance witness for the `Splitter`'s
//! per-seam **cursor band** + the drag-isolation contract.
//!
//! # What this drives
//!
//! - **cursor band** — `Widget::cursor_icon` at each of the N−1 seam local
//!   positions returns `EwResize` (Horizontal) / `NsResize` (Vertical); a
//!   pointer in a pane INTERIOR (between seams) returns `None`.
//! - **drag isolation** — a synthesized MouseDown in a pane INTERIOR (not on any
//!   seam) starts NO drag: a subsequent MouseMove does NOT re-solve the rects.
//!
//! # Why band-aid-immune (real observable — NOT a proxy)
//!
//! The cursor arm asserts the ACTUAL `Option<CursorIcon>` the trait method
//! returns at real seam coordinates derived from the solved rects (the exact
//! value the runtime cursor walk forwards to `WindowHandle::set_cursor_icon`).
//! The drag-isolation arm reads the REAL solved rects from the connected arena
//! before/after an interior MouseDown+MouseMove: if an interior press wrongly
//! started a drag, the move would re-split the rects — so byte-equality of the
//! rects is the band-aid-immune proof that `drag_state` stayed `None`.
//!
//! # AP#18 revert-replay
//!
//! Reverting the N−1 cursor loop (e.g. back to a single-seam check) re-REDs the
//! "every seam shows a resize cursor" assertion. Reverting the interior-press
//! `Ignored` (so any in-AABB press starts a drag) re-REDs the drag-isolation
//! assertion. DO NOT delete / `#[ignore]` / weaken. Registry:
//! `docs/build/phase5.4-splitter/INDEX.md` (card `p5-4-01b`).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::{CursorIcon, Modifiers, MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{Orientation, Splitter};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, paint_into_mock, test_box};

const SURFACE_W: f32 = 900.0;
const SURFACE_H: f32 = 300.0;

fn n_panes(n: usize) -> Vec<common::TestBox> {
    (0..n).map(|_| test_box(50.0, 50.0)).collect()
}

/// **Horizontal N=3 — `cursor_icon` returns EwResize at EACH of the 2 seams and
/// None in the pane interiors.**
#[test]
fn horizontal_cursor_is_resize_at_each_seam_none_between() {
    on_main(|| {
        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: SURFACE_W,
                height: SURFACE_H,
            },
        };
        // 3 even panes → 300px each; seams (local) at x = 300, 600.
        let split = openapp_widget::build_arena::paint_build(|| {
            Splitter::new(n_panes(3))
                .orientation(Orientation::Horizontal)
                .sizes(Signal::new(vec![1.0, 1.0, 1.0]))
        });
        // Detached witnesses explicitly publish layout inputs before painting.
        let geometry = Signal::new(Some(bounds));
        split
            .geometry()
            .expect("geometry declaration")
            .bind(geometry.read_only());
        openapp_signals::SignalRuntime::settle_derived();
        let _ = paint_into_mock(&split, bounds);

        let y = SURFACE_H * 0.5;
        // Each seam shows the EwResize cursor.
        for seam_x in [300.0_f32, 600.0] {
            let c = <Splitter as Widget>::cursor_icon(
                &split,
                openapp_geo::space::Point::new(seam_x, y),
            );
            assert_eq!(
                c,
                Some(CursorIcon::EwResize),
                "a Horizontal Splitter must return Some(EwResize) at seam local x={seam_x}; \
                 got {c:?}"
            );
        }
        // Pane interiors (well away from any seam) show no resize cursor.
        for interior_x in [150.0_f32, 450.0, 750.0] {
            let c = <Splitter as Widget>::cursor_icon(
                &split,
                openapp_geo::space::Point::new(interior_x, y),
            );
            assert_eq!(
                c, None,
                "a pane interior (local x={interior_x}, between seams) must return None; \
                 got {c:?}"
            );
        }
    });
}

/// **Vertical N=3 — `cursor_icon` returns NsResize at each seam, None between.**
#[test]
fn vertical_cursor_is_resize_at_each_seam_none_between() {
    on_main(|| {
        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 300.0,
                height: SURFACE_W,
            },
        };
        // 3 even panes on y → 300px each; seams at y = 300, 600.
        let split = openapp_widget::build_arena::paint_build(|| {
            Splitter::new(n_panes(3))
                .orientation(Orientation::Vertical)
                .sizes(Signal::new(vec![1.0, 1.0, 1.0]))
        });
        let geometry = Signal::new(Some(bounds));
        split
            .geometry()
            .expect("geometry declaration")
            .bind(geometry.read_only());
        openapp_signals::SignalRuntime::settle_derived();
        let _ = paint_into_mock(&split, bounds);

        let x = 150.0_f32;
        for seam_y in [300.0_f32, 600.0] {
            let c = <Splitter as Widget>::cursor_icon(
                &split,
                openapp_geo::space::Point::new(x, seam_y),
            );
            assert_eq!(
                c,
                Some(CursorIcon::NsResize),
                "a Vertical Splitter must return Some(NsResize) at seam local y={seam_y}; \
                 got {c:?}"
            );
        }
        for interior_y in [150.0_f32, 450.0, 750.0] {
            let c = <Splitter as Widget>::cursor_icon(
                &split,
                openapp_geo::space::Point::new(x, interior_y),
            );
            assert_eq!(
                c, None,
                "a pane interior (local y={interior_y}) must return None; got {c:?}"
            );
        }
    });
}

/// **Drag isolation — a MouseDown in a pane interior (NOT on any seam) starts NO
/// drag: a subsequent MouseMove leaves the solved rects byte-unchanged.**
#[test]
fn interior_press_starts_no_drag() {
    let (before, after) = on_main(|| {
        let sizes: Signal<Vec<f32>> = Signal::new(vec![1.0, 1.0, 1.0]);
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x543c).unwrap()));
        let split = runtime.scope_run(|| {
            Splitter::new(n_panes(3))
                .orientation(Orientation::Horizontal)
                .sizes(sizes)
        });
        let viewport = Size {
            width: SURFACE_W,
            height: SURFACE_H,
        };
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(split));
        runtime.set_root(root_id);
        runtime.layout(viewport);
        let mut mock = MockPainter::new();
        runtime.paint(&mut mock);

        let read = |rt: &Runtime| -> Vec<Rect> {
            let mut ids: Vec<WidgetId> = Vec::new();
            rt.arena().get(root_id).unwrap().children(&mut ids);
            let b = rt.bounds_for_test_support();
            ids.iter()
                .map(|id| b.get(*id).unwrap_or_default())
                .collect()
        };
        let before = read(&runtime);

        // Press deep INSIDE pane 1 (x=450, far from seams at 300/600) then drag.
        // No seam was hit → no drag started → the move must NOT re-split.
        let interior = openapp_geo::space::Point::new(450.0, SURFACE_H * 0.5);
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: interior,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: openapp_geo::space::Point::new(
                    600.0, // a big move toward a seam — must still not resize
                    SURFACE_H * 0.5,
                ),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: openapp_geo::space::Point::new(600.0, SURFACE_H * 0.5),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        runtime.layout(viewport);
        let after = read(&runtime);
        (before, after)
    });

    assert_eq!(
        before, after,
        "an interior MouseDown (not on any seam) must start NO drag, so the \
         subsequent MouseMove leaves the solved rects BYTE-UNCHANGED. \
         before={before:?}, after={after:?}"
    );
}
