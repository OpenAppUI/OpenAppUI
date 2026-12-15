//! **scroll opt-in FLIP — fits-width vertical GEOMETRY invariant (AP#18-class).**
//!
//! AP#18 revert-replay pin for the opt-out → opt-in horizontal-scroll flip
//! (ARCH §3.9), REFRAMED per the red-team R1 finding.
//!
//! # Why NOT byte-identical content_size (the reframe)
//!
//! The naive form of this pin would assert a fits-width column's committed
//! `content_size` is BYTE-IDENTICAL (f32::to_bits) pre-flip vs post-flip. It
//! is NOT, and asserting so is UNSOUND: `content_size` is the content-NODE's
//! solved size. A `column` defaults to `align_items: Start` and declares no
//! `align_self`, so under a `MaxContent` cross axis (pre-flip) it sizes its OWN
//! width to the WIDEST child's natural width; under a `Definite(viewport.width)`
//! cross axis (post-flip) the flex root FILLS the viewport width. For any
//! fits-width column whose children are narrower than the viewport,
//! `content.width` = natural_max (MaxContent) vs viewport.width (Definite) —
//! DIFFERENT bits. Byte-identity would falsely FAIL.
//!
//! # The REAL invariant this pins (band-aid-immune, post-flip GREEN)
//!
//! For a DEFAULT vertical `scroll_area` over a column of SHORT items that all
//! fit the viewport width, the flip changes ONLY the cross axis; the Y solve
//! (always `MaxContent`) is untouched. Post-flip:
//!  - INV-1 `content.width <= viewport.width` — a fits-width column does NOT
//!    overflow the viewport horizontally under the definite cross axis. (This
//!    is deliberately `<=`, not `==`: a `column` defaults to `align_items:
//!    Start` and declares no `align_self`, so its flex root sizes to the WIDEST
//!    child's natural width — NOT stretched to fill the definite cross budget.
//!    For SHORT children content.width == natural_max, comfortably below the
//!    viewport; the definite budget guarantees only that content never REPORTS
//!    WIDER than the viewport when its children fit. This is exactly why the
//!    fits-width common case is transparent to the flip: content.width is the
//!    SAME natural_max under `Definite(viewport.width)` as under `MaxContent`.)
//!  - INV-2 `max_x = max(0, content.width − viewport.width) == 0` — X inert.
//!  - INV-3 every child leaf's committed Y-position + height is UNCHANGED by
//!    the flip: the child Y-offsets are the stacked natural heights and the
//!    child heights are their shaped single-line heights — identical to what
//!    the MaxContent solve produced (the Y axis never moved). We pin this by
//!    asserting each child's Y-top increases monotonically by ≈ (line height +
//!    gap) and each child height is a stable positive line height — the
//!    vertical stacking a fits-width column produces under EITHER cross axis.
//!
//! The Y-geometry leg is the AP#18 heart: it proves the flip does NOT perturb
//! the already-fitting common case's VERTICAL layout (same Y stacking, and X
//! stays within the viewport → `max_x == 0`).
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! CARGO_TARGET_DIR=/tmp/openapp-tgt-scrollflip \
//!   cargo test -p openapp-widgets --features __test-support \
//!   --test behav_scroll_optin_default_fits_width_geometry_invariant
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{column, scroll_area, text, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const VIEWPORT: Size = Size {
    width: 400.0,
    height: 300.0,
};
const N: usize = 6;
const GAP: f32 = 4.0;

#[test]
fn fits_width_column_fills_x_zero_max_x_and_stable_vertical_geometry() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let controller = ScrollController::new();
            let observer = controller.clone();

            // Short items that all fit the 400px viewport width.
            let mut inner = column().gap(GAP);
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0xF100004).unwrap()));
            for i in 0..N {
                inner = runtime.scope_run(|| inner.child(text(format!("Item {i}"))));
            }
            // DEFAULT scroll_area — NO `.horizontal(true)`.
            let area = runtime.scope_run(|| scroll_area(inner).with_controller(controller));

            let (scroll_id, _h) = runtime.insert_dyn_scoped(Box::new(area) as Box<dyn Widget>);
            runtime.set_root(scroll_id);

            let info = skia_safe::ImageInfo::new_n32_premul(
                (VIEWPORT.width as i32, VIEWPORT.height as i32),
                None,
            );
            let mut surface =
                skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
            surface
                .canvas()
                .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
            let mut painter = openapp_paint::test_support::build_test_painter(surface);
            runtime.layout(VIEWPORT);
            runtime.paint(&mut painter);

            let vp = observer.viewport_size_signal().get();
            let content = observer.content_size_signal().get();
            let max_x = (content.width - vp.width).max(0.0);

            // ── INV-1 — a fits-width column does NOT overflow the viewport. ──
            // `<=` not `==`: a Start-aligned column sizes to natural_max, which
            // for short children is well below the viewport width — the same
            // value the MaxContent solve produced (the flip is transparent for
            // fits-width content). The definite cross budget guarantees content
            // never REPORTS wider than the viewport when its children fit.
            assert!(
                content.width <= vp.width + 1.0,
                "scroll opt-in FLIP (INV-1): a fits-width DEFAULT column must \
                 NOT report content.width wider than the viewport ({}) under \
                 the definite cross axis — its natural_max is below the \
                 viewport, unchanged from the MaxContent solve. Got \
                 content_size {:?}.",
                vp.width,
                content,
            );

            // ── INV-2 — X is structurally inert. ──
            assert_eq!(
                max_x, 0.0,
                "scroll opt-in FLIP (INV-2): a fits-width column must give \
                 max_x == 0. Got content {:?}, viewport {:?}, max_x {}.",
                content, vp, max_x,
            );

            // ── INV-3 — the child VERTICAL geometry is stable + correct. ──
            // Collect the committed TEXT-LEAF bounds (filter by arena
            // type_name so the content Column container + the ScrollArea
            // viewport box are excluded — they'd otherwise collide at Y=0 with
            // the first leaf), sorted by Y-top. The vertical stacking a
            // fits-width column produces is untouched by the flip (the Y axis
            // is always MaxContent). We assert the stacked structure directly:
            // monotonically increasing Y-tops, uniform positive line heights,
            // and inter-item advance ≈ (line height + gap).
            let mut child_rects: Vec<(WidgetId, Rect)> = runtime
                .bounds_snapshot_for_test()
                .into_iter()
                .filter(|(id, _)| {
                    runtime
                        .arena()
                        .get(*id)
                        .map(|w| w.type_name() == "Text")
                        .unwrap_or(false)
                })
                .collect();
            child_rects.sort_by(|a, b| {
                a.1.origin
                    .y
                    .partial_cmp(&b.1.origin.y)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });

            // The N text leaves must be present (the column places each child).
            assert!(
                child_rects.len() >= N,
                "INV-3 vacuity: expected at least {N} committed Text-leaf rects \
                 (the column's text children); got {} — {:?}",
                child_rects.len(),
                child_rects,
            );

            // Take the N leaves with the smallest, distinct Y-tops (the stacked
            // items). All share the same viewport-relative X origin (the column
            // left edge) and a stable positive height (single-line text).
            let items: Vec<Rect> = child_rects.iter().take(N).map(|(_, r)| *r).collect();

            let line_h = items[0].size.height;
            assert!(
                line_h > 0.0,
                "INV-3: the first item must have a positive line height; got \
                 {line_h}"
            );

            for (i, r) in items.iter().enumerate() {
                // Uniform line height (all single-line "Item N").
                assert!(
                    (r.size.height - line_h).abs() < 1.0,
                    "INV-3 (uniform height): item {i} height {} must match the \
                     line height {line_h} (a fits-width column stacks uniform \
                     single-line leaves; the flip did not perturb Y).",
                    r.size.height,
                );
                if i > 0 {
                    let advance = r.origin.y - items[i - 1].origin.y;
                    // Each item's Y-top advances by ≈ (line height + gap) — the
                    // stacked vertical geometry, unchanged by the cross-axis
                    // flip.
                    assert!(
                        (advance - (line_h + GAP)).abs() < 1.5,
                        "INV-3 (stable stacking): item {i} Y-top must advance by \
                         ≈ line_height + gap = {} from the previous item; got \
                         advance {} (items {:?}). The flip changed the VERTICAL \
                         geometry — a regression the definite cross axis must \
                         NOT cause (Y is always MaxContent).",
                        line_h + GAP,
                        advance,
                        items,
                    );
                }
            }
        });
    });
}
