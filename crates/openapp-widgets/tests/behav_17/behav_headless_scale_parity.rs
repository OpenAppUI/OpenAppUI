//! **hu-13 — cross-scale parity via `common::assert_scale_parity`.**
//!
//! Layout must be scale-independent: mounting a tree at device scale `1.0` and
//! at `2.0` must produce the SAME id-sorted logical widget bounds, and the `2×`
//! framebuffer must be exactly twice the `1×` framebuffer in each physical
//! dimension (pixel parity is NOT claimed — text rasterises differently at 2×).
//! The observable is genuine downstream widget/frame state — the laid-out
//! logical bounds and the physical frame dimensions — never the mechanism's own
//! return value:
//!
//! - **(a) a real settings surface passes.** `column[button, text_field,
//!   slider, scroll_area]` driven by a click+type+scroll script lays out to
//!   byte-identical logical bounds at scale 1.0 and 2.0, and the 2× frame is
//!   exactly `2 × (w, h)` of the 1× frame — `assert_scale_parity` returns
//!   cleanly. This proves the check does NOT false-positive on a genuinely
//!   scale-independent tree.
//!
//! - **(b) a planted scale-leaking widget fails, naming its id.** A leaf whose
//!   `layout` folds `ctx.scale_factor` into its logical width lays out one
//!   logical pixel WIDER at 2.0 than at 1.0, so the id-sorted bounds diverge.
//!   `assert_scale_parity` PANICS, and the panic names the first divergent
//!   widget's `WidgetId` (the id the leaf's own `paint` recorded through
//!   `ctx.widget_id`).
//!
//! - **(c) the scale pin reaches paint.** The same planted leaf records the
//!   `PaintCtx.scale_factor` it last observed into a spy `Cell`; after the
//!   (b) panic the cell holds `2.0` — the 2× run's paint context carried the
//!   pinned scale, not a stale `1.0`.
//!
//! AP#18: reverting the production body of `assert_scale_parity` (restoring the
//! no-op skeleton, keeping this witness) removes the bounds comparison, so the
//! planted-scale-leak run no longer panics → `(b)`'s `catch_unwind(...).is_err()`
//! goes false → RED at its genuine assertion.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::cell::Cell;
use std::rc::Rc;

use common::{assert_scale_parity, on_main};
use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::event::Key;
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_text::EditHistory;
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};
use openapp_widgets::{button, column, row, scroll_area, text_field, Slider};

const WINDOW: Size = Size {
    width: 240.0,
    height: 180.0,
};

// ── (a) A real, scale-independent settings surface ───────────────────────────

/// The input script both scale runs replay. Coordinate-/key-based only (no
/// captured per-instance `WidgetId`), so it drives the 2.0 mount exactly as it
/// drove the 1.0 mount — click into the field band, type, then wheel-scroll the
/// scroll area. Logical coordinates are scale-independent (the harness converts
/// to physical internally), so the SAME points land on the SAME widgets in both
/// runs.
fn settings_script(h: &mut HeadlessHarness<WidgetApp>) {
    let _ = h.click_at(Point::new(120.0, 60.0)); // into the field band
    h.type_str("hi");
    let _ = h.press_key(Key::Tab);
    let _ = h.scroll_at(Point::new(120.0, 150.0), 0.0, -40.0); // wheel the scroll area
    let _ = h.scroll_at(Point::new(120.0, 150.0), 0.0, -40.0);
}

#[test]
fn real_settings_surface_holds_scale_parity() {
    on_main(|| {
        // `button` / `text_field` / `slider` / `scroll_area` — a small settings
        // surface. None of them fold the device scale into their LOGICAL layout,
        // so their logical bounds must coincide across scale 1.0 and 2.0, and
        // the 2× framebuffer must be exactly twice the 1× framebuffer.
        assert_scale_parity(
            WINDOW,
            || {
                let field = text_field(EditHistory::new(openapp_text::GapBuffer::new())).build();
                // A scroll area over content taller than its band, so the
                // wheel-scroll in the script actually moves it.
                let tall = column()
                    .child(button("row 1"))
                    .child(button("row 2"))
                    .child(button("row 3"))
                    .child(button("row 4"))
                    .child(button("row 5"))
                    .child(button("row 6"));
                column()
                    .child(button("Add"))
                    .child(field)
                    .child(Slider::new(Signal::new(3.0_f32)).range(0.0, 10.0))
                    .child(scroll_area(tall))
            },
            settings_script,
        );
    });
}

// ── (b) + (c) A planted scale-leaking widget ─────────────────────────────────

/// The base logical width the planted leaf claims before it (illegitimately)
/// folds in the device scale. Kept well inside the window so the leaked width —
/// `BASE + scale_factor` — is never clamped by the constraints.
const LEAK_BASE_WIDTH: f32 = 50.0;

/// Spy state the planted leaf writes through its layout/paint contexts, read
/// back by the test AFTER `assert_scale_parity` panics.
#[derive(Default)]
struct ScaleSpy {
    /// The `PaintCtx.scale_factor` the leaf last painted with — `2.0` proves
    /// the pin reached paint in the (last-run) 2× mount.
    last_paint_scale: Cell<Option<f32>>,
    /// The `LayoutCtx.scale_factor` the leaf last laid out with — `2.0` proves
    /// the pin reaches LAYOUT (hu-14).
    last_layout_scale: Cell<Option<f32>>,
    /// The `PaintCtx.widget_id` the leaf last painted with — the id the parity
    /// panic must name.
    last_widget_id: Cell<Option<WidgetId>>,
}

/// A leaf whose LOGICAL layout width depends on `ctx.scale_factor` — the exact
/// scale-dependence cross-scale parity exists to catch. Since hu-14 the
/// main-tree custom-leaf measure hands `LayoutCtx` the live scale, so at 1.0
/// the leaf is `BASE + 1.0` wide and at 2.0 `BASE + 2.0` → the id-sorted
/// bounds diverge. Its `layout` records the scale it saw and its `paint`
/// records the paint scale + its own id into the shared spy.
struct ScaleLeakingLeaf {
    spy: Rc<ScaleSpy>,
}

impl Renderable for ScaleLeakingLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Record the scale the pin delivered to PAINT (the (c) observable) and
        // this widget's id (so the test can assert the (b) panic names it).
        self.spy.last_paint_scale.set(Some(ctx.scale_factor));
        self.spy.last_widget_id.set(Some(ctx.widget_id()));
    }
}

impl Widget for ScaleLeakingLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    // Heat 3 / U5-1 — was `Renderable::layout` reading `LayoutCtx::scale_factor`;
    // the one size door carries the live scale too (`MeasureCtx::scale_factor`).
    fn intrinsic_size(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        // The DEFECT: the device scale leaks into a LOGICAL dimension. A
        // scale-independent widget would ignore `ctx.scale_factor()` here.
        self.spy.last_layout_scale.set(Some(ctx.scale_factor()));
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: LEAK_BASE_WIDTH + ctx.scale_factor(),
            height: 40.0,
        }))
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn type_name(&self) -> &'static str {
        "ScaleLeakingLeaf"
    }
}

#[test]
fn planted_scale_leak_fails_parity_naming_its_id_and_pin_reaches_paint() {
    on_main(|| {
        // Shared spy: written by whichever run paints last (the 2× run, mounted
        // and painted after the 1× run is fully dropped). It only OBSERVES —
        // it never feeds back into layout/paint output, so it cannot couple the
        // two runs the way a shared behavioural `Signal` would.
        let spy = Rc::new(ScaleSpy::default());
        let spy_for_build = Rc::clone(&spy);
        // The parity check must PANIC — the leaf lays out wider at 2.0 than 1.0.
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            assert_scale_parity(
                WINDOW,
                || {
                    // Inside a row so the leaf's OWN width is committed: a root's
                    // committed bounds are the window regardless of its returned
                    // size, and a column stretches its child across the width.
                    row().child(ScaleLeakingLeaf {
                        spy: Rc::clone(&spy_for_build),
                    })
                },
                |h| {
                    {
                        let __w606_frame_count: u64 = 1;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                },
            );
        }));
        let payload = caught.expect_err(
            "assert_scale_parity must PANIC on a widget whose LOGICAL layout \
             width folds in ctx.scale_factor (wider at 2.0 than 1.0); it \
             returned cleanly",
        );
        assert_eq!(
            spy.last_layout_scale.get(),
            Some(2.0),
            "the planted leaf's LayoutCtx.scale_factor in the 2× run must be 2.0 \
             — hu-14: the scale pin reaches the main-tree layout path"
        );

        // (b) The panic must NAME the first divergent widget's id — the id the
        // leaf recorded through its own PaintCtx in the 2× run.
        let msg = payload
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| payload.downcast_ref::<&str>().copied())
            .unwrap_or("<non-string panic payload>");
        let leaf_id = spy
            .last_widget_id
            .get()
            .expect("the planted leaf must have painted at least once");
        assert!(
            msg.contains(&format!("{leaf_id:?}")),
            "the parity failure must name the first divergent widget's id \
             {leaf_id:?}; panic message was: {msg:?}"
        );

        // (c) The scale pin reached PAINT in the 2× run: the leaf last painted
        // with scale 2.0 (not a stale 1.0). This is the last write to the shared
        // cell because the 2× run mounts + paints after the 1× run is dropped.
        assert_eq!(
            spy.last_paint_scale.get(),
            Some(2.0),
            "the planted leaf's PaintCtx.scale_factor in the 2× run must be 2.0 \
             — the harness scale pin must reach paint"
        );
    });
}

/// hu-14 — the direct contract witness: a main-tree custom leaf laid out under
/// `with_scale_factor(.., 2.0)` sees `LayoutCtx.scale_factor == 2.0`, and
/// under 1.0 sees 1.0. Before hu-14 the custom-leaf measure hardcoded 1.0.
#[test]
fn layout_ctx_carries_the_pinned_scale_for_a_main_tree_leaf() {
    on_main(|| {
        for scale in [1.0_f32, 2.0] {
            let spy = Rc::new(ScaleSpy::default());
            let leaf_spy = Rc::clone(&spy);
            let app = WidgetApp::new_once(move || {
                WidgetApp::root(row().child(ScaleLeakingLeaf { spy: leaf_spy }))
            });
            let mut h = {
                let __w606_mount_app = app;
                let __w606_mount_size = WINDOW;
                let __w606_mount_scale = scale;
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .scale_factor(__w606_mount_scale)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            assert_eq!(
                spy.last_layout_scale.get(),
                Some(scale),
                "LayoutCtx.scale_factor must carry the pinned scale {scale} into a \
                 main-tree custom leaf's layout"
            );
            assert_eq!(
                spy.last_paint_scale.get(),
                Some(scale),
                "and PaintCtx agrees"
            );
        }
    });
}
