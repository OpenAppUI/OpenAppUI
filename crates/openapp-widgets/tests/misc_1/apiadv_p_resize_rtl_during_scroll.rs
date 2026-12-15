//! **CARD P (adversarial-conformance) — C4 · Resize / RTL DURING an active
//! scroll gesture.** (Wave 3 · P1b front (3) ENVIRONMENT-CHURN-DURING-
//! INTERACTION; census cell "ScrollArea / Sticky / VirtualList-windowing x C4 —
//! window resize (and RTL flip) during an active scroll gesture: offset clamps
//! to the new content extent, sticky recomputes, never points past content".)
//!
//! Card scope glob in the plan is `behav_adv_c4_resize_mid_scroll_*.rs`; the
//! campaign file-naming convention is `apiadv_<letter>_<topic>.rs`, so this one
//! file carries all three widget cells as clearly-separated arms.
//!
//! ## The three cells + their band-aid-immune observables
//!
//! * **P-SA — ScrollArea x C4.** The load-bearing "never points past content"
//!   oracle is the *effective* offset the runtime paint / hit / thumb pipeline
//!   consumes, i.e. `Widget::scroll_offset()` (the SSOT reader, `scroll.rs:1847`,
//!   which `clamp_offset`s against the LIVE content/viewport). Two arms:
//!     - `sa_effective_offset_clamps_to_new_viewport_on_resize` (UNIT): drive a
//!       real `ScrollController` to the bottom, then GROW the viewport
//!       mid-gesture and read `area.mapping().resolve(openapp_geo::LayoutDirection::Ltr, openapp_geo::Rect::default()).scroll` — it must re-clamp to the
//!       new (smaller) max on BOTH axes. No runtime, fully deterministic.
//!     - `sa_resize_mid_scroll_clamps_rendered_top_pixel` (INTEGRATION +
//!       framedump): a real `HeadlessHarness` ScrollArea, scrolled to the bottom
//!       then `resize()`d larger; the top viewport pixel must show the CLAMPED
//!       content (green FILLER_A at content-y≈40), never the un-clamped
//!       past-content band (red FILLER_B at content-y 240).
//!     - `sa_continue_gesture_after_resize_reclamps_reactive_offset` (UNIT,
//!       full idiom): resize mid-gesture then CONTINUE scrolling — the reactive
//!       `controller.offset` itself re-clamps on the next `scroll_by`.
//!
//! * **P-ST — Sticky x C4.** A pinned `sticky(header)` must recompute off the
//!   LIVE (clamped) offset after a resize. Growing the viewport clamps the
//!   effective offset BELOW the header's pin threshold, so the header must
//!   UN-PIN and return to flow — proven by the top pixel flipping from the
//!   pinned header BLUE to the scrolled-content GREEN, with the header BLUE
//!   reappearing lower in flow. `HeadlessHarness` + framedumps.
//!
//! * **P-VL — VirtualList windowing x C4.** The visible-row window
//!   (`first_visible..last_visible`, `virtual_list/widget.rs:410`) must
//!   recompute against the resized viewport and clamp to `model.len()` (never a
//!   built/hit index past content). Observable = the RangeModel recording
//!   template's built-index set + `row_at` (the proven B18-v idiom), driven
//!   through the production `Renderable::paint` at two viewport heights (= the
//!   resize).
//!
//! ## RTL note (documented, not silently skipped)
//!
//! `ScrollArea::scroll_offset()` has **no layout-direction context** — a
//! documented v0.1 limitation (`scroll.rs:611-616` / WIDGETS.md §19: the
//! logical `Start*`/`End*` variants resolve via `Alignment::resolve`'s
//! conservative `Ltr` fallback; `Center` is direction-free). The offset clamp
//! is the direction-agnostic `[0, content − viewport]` per axis. `VirtualList`
//! is fixed-height VERTICAL windowing; RTL flips only intra-row horizontal
//! layout, never the vertical window. So an RTL flip is STRUCTURALLY INERT for
//! both the scroll-offset clamp and the vertical window — there is no
//! RTL-dependent branch it could corrupt. The horizontal-axis clamp arm
//! (`sa_effective_offset_clamps_to_new_viewport_on_resize`) exercises the axis
//! an RTL flip would touch and shows it clamps direction-free.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! CARGO_TARGET_DIR=<adversarial-target> cargo nextest run -p openapp-widgets \
//!   --features __test-support --test apiadv_p_resize_rtl_during_scroll
//! ```
//!
//! **Card `w6-05a` re-point.** `VirtualList::row_at` is retired (the runtime
//! resolves the row under the pointer through the list's item host). The
//! witnesses below read `VirtualList::item_at_for_test` — the SAME keys and
//! geometry the list declares at mount — wherever their prose says `row_at`.

#![forbid(unsafe_code)]

use openapp_widgets::Styled;

use openapp_geo::Size;
use openapp_paint::{Color, Paint};
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::SignalScope;
use openapp_widget::{
    EventCtx, EventResult, PaintCtx, Renderable, Sizable, UiEvent, Widget, WidgetApp,
};
use openapp_widgets::{
    column, container, scroll_area, sticky, virtual_list, Container, Dimension, ScrollController,
};

use openapp_model::RangeModel;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ── Geometry + colors ──────────────────────────────────────────────────
const WIDTH: f32 = 200.0;
const A_H: f32 = 100.0; // FILLER_A (green)   content y   0..100
const S_H: f32 = 40.0; //  HEADER   (blue)    content y 100..140  ← sticky
const B_H: f32 = 400.0; // FILLER_B (red)     content y 140..540
const CONTENT_H: f32 = A_H + S_H + B_H; // 540

const A_COLOR: Color = Color::rgba(0x10, 0xC0, 0x30, 0xFF); // green
const S_COLOR: Color = Color::rgba(0x20, 0x40, 0xE0, 0xFF); // blue
const B_COLOR: Color = Color::rgba(0xE0, 0x40, 0x20, 0xFF); // red

fn box_of(color: Color, h: f32) -> Container {
    container()
        .width(Dimension::Px(WIDTH))
        .height(Dimension::Px(h))
        .background(Paint::Solid(color))
}

fn rgb_within(a: [u8; 4], b: [u8; 4], tol: u8) -> bool {
    a[0].abs_diff(b[0]) <= tol && a[1].abs_diff(b[1]) <= tol && a[2].abs_diff(b[2]) <= tol
}

fn rgb(c: Color) -> [u8; 4] {
    [c.r(), c.g(), c.b(), 0xFF]
}

// ─────────────────────────────────────────────────────────────────────────
// P-SA arm 1 (UNIT) — `scroll_offset()` re-clamps to the new content extent
// when the viewport GROWS mid-scroll, on BOTH axes (the horizontal axis is the
// one an RTL flip would touch; it clamps direction-free).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn sa_effective_offset_clamps_to_new_viewport_on_resize() {
    // w5-14b: the area is MOUNTED — the runtime commits its extents (the
    // declaration) and publishes the clamped child translation the paint,
    // hit-test and accessibility read; the window resize is the viewport growth.
    fn published(
        h: &HeadlessHarness<openapp_widget::WidgetApp>,
    ) -> openapp_geo::space::Point<openapp_geo::space::Content> {
        let rt = h
            .app()
            .runtime(openapp_platform::WindowId::MAIN)
            .expect("MAIN runtime");
        let id = *rt
            .find(openapp_platform::query::Query::type_name("ScrollArea"))
            .first()
            .expect("the area is mounted");
        rt.published_child_scroll_for_test(id)
            .expect("a declared ScrollArea publishes an offset")
    }
    on_main(|| {
        // ── Vertical axis ────────────────────────────────────────────
        // content 540 tall, viewport 300 → max_y 240; scroll to the bottom.
        let ctrl = ScrollController::new();
        let obs = ctrl.clone();
        let mut h = common::mount(
            Size {
                width: WIDTH,
                height: 300.0,
            },
            move || scroll_area(box_of(A_COLOR, CONTENT_H)).with_controller(ctrl),
        );
        obs.scroll_to(openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 240.0));
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // Pre-resize the effective offset IS the bottom (240).
        let before = published(&h);
        assert!(
            (before.y - 240.0).abs() < 0.5,
            "vacuity: at viewport 300 the effective offset must sit at the bottom \
             (240); got {before:?}",
        );

        // ── C4: viewport GROWS to 500 mid-scroll → new max_y = 40. ──
        h.resize(Size {
            width: WIDTH,
            height: 500.0,
        });
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let after = published(&h);
        assert!(
            (after.y - 40.0).abs() < 0.5,
            "P-SA/C4 (the oracle): after the viewport grows 300→500 mid-scroll the \
             EFFECTIVE offset the runtime paints must re-clamp to the new content \
             extent (max_y = 540−500 = 40) — it must NOT point past content at the \
             stale 240. The declared viewport's translation re-clamps against the \
             LIVE viewport; got {after:?}.",
        );
        assert!(
            after.y <= CONTENT_H - 500.0 + 0.5,
            "P-SA/C4: the effective offset must never exceed the new max extent 40; \
             got {after:?}",
        );

        // ── Horizontal axis (the RTL-touched axis). ─
        // content 1000 wide, viewport 400 → max_x 600; scroll to the right end.
        let hctrl = ScrollController::new();
        let hobs = hctrl.clone();
        let mut h = common::mount(
            Size {
                width: 400.0,
                height: 50.0,
            },
            move || {
                scroll_area(
                    container()
                        .width(Dimension::Px(1000.0))
                        .height(Dimension::Px(50.0))
                        .background(Paint::Solid(A_COLOR)),
                )
                .horizontal(true)
                .with_controller(hctrl)
            },
        );
        hobs.scroll_to(openapp_geo::space::Point::<openapp_geo::space::Content>::new(600.0, 0.0));
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let hbefore = published(&h);
        assert!(
            (hbefore.x - 600.0).abs() < 0.5,
            "vacuity(h): at viewport-width 400 the effective x-offset must sit at the \
             right end (600); got {hbefore:?}",
        );
        // Viewport WIDTH grows 400→700 → new max_x = 1000−700 = 300.
        h.resize(Size {
            width: 700.0,
            height: 50.0,
        });
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let hafter = published(&h);
        assert!(
            (hafter.x - 300.0).abs() < 0.5,
            "P-SA/C4 (horizontal, RTL-touched axis): after the viewport-width grows \
             400→700 mid-scroll the effective x-offset must re-clamp to the new \
             max_x (1000−700 = 300). Got {hafter:?}.",
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// P-SA arm 2 (INTEGRATION + framedump) — the CLAMP renders: a real ScrollArea
// scrolled to the bottom then `resize()`d larger shows the CLAMPED content at
// the viewport top, not the un-clamped past-content band.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn sa_resize_mid_scroll_clamps_rendered_top_pixel() {
    on_main(move || {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };

        let ctrl = ScrollController::new();
        let obs = ctrl.clone();
        let ctrl_app = ctrl.clone();
        let app = WidgetApp::new(move || {
            let content = column()
                .gap(0.0)
                .child(box_of(A_COLOR, A_H))
                .child(box_of(S_COLOR, S_H))
                .child(box_of(B_COLOR, B_H));
            WidgetApp::root(scroll_area(content).with_controller(ctrl_app.clone()))
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: WIDTH,
                height: 300.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 20;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // Scroll to the bottom (max_y = 240 at viewport 300).
        obs.scroll_to(openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 240.0));
        {
            let __w606_frame_count: u64 = 6;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        // Before: content-y 240 = FILLER_B (red) at the viewport top.
        let top_before = h.pixel_at_logical(100.0, 8.0);
        openapp_widgets_testkit::dump(
            &mut h,
            "adversarial_framedumps/P/sa_1_before_resize_scrolled_bottom_top_red",
        )
        .expect("scenario dump");
        assert!(
            rgb_within(top_before, rgb(B_COLOR), 10),
            "vacuity: at viewport 300 scrolled to the bottom (offset 240) the top pixel \
             shows content-y 240 = FILLER_B red {:?}; got {top_before:?}",
            rgb(B_COLOR),
        );

        // ── C4: GROW the viewport 300→500 mid-scroll. New max_y = 40, so the
        //    effective offset clamps 240→40; content-y 40 = FILLER_A (green) now
        //    sits at the top. ──
        h.resize(Size {
            width: WIDTH,
            height: 500.0,
        });
        {
            let __w606_frame_count: u64 = 6;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let top_after = h.pixel_at_logical(100.0, 8.0);
        openapp_widgets_testkit::dump(
            &mut h,
            "adversarial_framedumps/P/sa_2_after_resize_grow_top_clamps_to_green",
        )
        .expect("scenario dump");
        assert!(
            rgb_within(top_after, rgb(A_COLOR), 10),
            "P-SA/C4 (the oracle, rendered): after the viewport grows 300→500 the \
             effective offset must clamp 240→40, so the top pixel shows content-y 40 = \
             FILLER_A GREEN {:?}. A RED top pixel would mean the paint pipeline still \
             translated by the un-clamped 240 — pointing past the new content extent. \
             Got {top_after:?}.",
            rgb(A_COLOR),
        );
        assert!(
            !rgb_within(top_after, rgb(B_COLOR), 10),
            "P-SA/C4: the post-resize top must NOT still be the past-content FILLER_B \
             red; got {top_after:?}",
        );

        // Characterization (prose-only, not a hard directional assert): the RAW
        // reactive `controller.offset` signal is NOT re-clamped by a viewport
        // resize (only controller methods clamp — `scroll.rs:96-102`), so a
        // consumer reading `controller().offset` reactively observes the stale
        // 240 until the next scroll gesture. The RENDERED/effective offset above
        // is the load-bearing "never points past content" guarantee and it holds.
        let reactive = obs.offset_signal().get();
        eprintln!(
            "P-SA/C4 characterization: rendered/effective offset clamped to ~40 (GREEN \
             top pixel), while the raw reactive controller.offset = {reactive:?} \
             (stale-past-max until the next scroll — documented 'only controller \
             methods clamp').",
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// P-SA arm 3 (UNIT, full idiom) — resize mid-gesture then CONTINUE scrolling:
// the reactive `controller.offset` itself re-clamps on the next `scroll_by`
// (the "continue Changed then Ended" tail of the witness idiom).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn sa_continue_gesture_after_resize_reclamps_reactive_offset() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let ctrl = ScrollController::new();
            ctrl.set_content_size_for_test(Size {
                width: WIDTH,
                height: CONTENT_H,
            });
            ctrl.set_viewport_size_for_test(Size {
                width: WIDTH,
                height: 300.0,
            });
            // Gesture: Started + Moved drive the offset to the bottom (max_y 240).
            ctrl.scroll_by(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 1000.0),
            );
            assert!(
                (ctrl.offset_signal().get().y - 240.0).abs() < 0.5,
                "vacuity: the gesture reaches the bottom (240) at viewport 300",
            );

            // C4: viewport GROWS to 500 mid-gesture → new max_y 40. The raw offset
            // is momentarily stale at 240 (resize does not re-clamp it)...
            ctrl.set_viewport_size_for_test(Size {
                width: WIDTH,
                height: 500.0,
            });

            // ...but the gesture CONTINUES (one more Moved): `scroll_by` clamps
            // against the LIVE viewport, so the reactive offset re-clamps to 40.
            ctrl.scroll_by(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 10.0),
            );
            let settled = ctrl.offset_signal().get();
            assert!(
                (settled.y - 40.0).abs() < 0.5,
                "P-SA/C4 (full idiom): after the viewport grows mid-gesture and the \
                 gesture continues, the reactive controller.offset must re-clamp to the \
                 new content extent (max_y 40) — it must never settle past content. \
                 Got {settled:?}.",
            );
            assert!(
                settled.y <= CONTENT_H - 500.0 + 0.5,
                "P-SA/C4: settled offset must not exceed the new max 40; got {settled:?}",
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// P-ST (INTEGRATION + framedump) — a pinned `sticky(header)` RECOMPUTES off the
// live clamped offset after a resize. Growing the viewport clamps the effective
// offset below the header's pin threshold, so the header UN-PINS and returns to
// flow (top pixel flips pinned-BLUE → scrolled-GREEN; header BLUE reappears
// lower in flow).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn sticky_header_recomputes_and_unpins_when_resize_clamps_below_threshold() {
    on_main(move || {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };

        let ctrl = ScrollController::new();
        let obs = ctrl.clone();
        let ctrl_app = ctrl.clone();
        let app = WidgetApp::new(move || {
            let content = column()
                .gap(0.0)
                .child(box_of(A_COLOR, A_H))
                .child_boxed(Box::new(sticky(box_of(S_COLOR, S_H))))
                .child(box_of(B_COLOR, B_H));
            WidgetApp::root(scroll_area(content).with_controller(ctrl_app.clone()))
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: WIDTH,
                height: 300.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 20;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // Scroll past the header's content-top (100) so it PINS at screen y 0..40.
        obs.scroll_to(openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 200.0));
        {
            let __w606_frame_count: u64 = 6;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let pinned_top = h.pixel_at_logical(100.0, 8.0);
        openapp_widgets_testkit::dump(
            &mut h,
            "adversarial_framedumps/P/st_1_before_resize_header_pinned_top_blue",
        )
        .expect("scenario dump");
        assert!(
            rgb_within(pinned_top, rgb(S_COLOR), 10),
            "vacuity: scrolled to 200 (past the header content-top 100) at viewport 300, \
             the sticky header must PIN at the viewport top — pixel (100,8) = header \
             BLUE {:?}; got {pinned_top:?}",
            rgb(S_COLOR),
        );

        // ── C4: GROW the viewport 300→500. New max_y = 40, so the effective
        //    offset clamps 200→40. 40 < the header content-top 100, so the header
        //    is NO LONGER scrolled past its top — it must UN-PIN and return to
        //    flow. Now content-y 40 = FILLER_A (green) at the top, and the header
        //    BLUE reappears in flow at screen y (100−40)=60 .. 100. ──
        h.resize(Size {
            width: WIDTH,
            height: 500.0,
        });
        {
            let __w606_frame_count: u64 = 6;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let top_after = h.pixel_at_logical(100.0, 8.0);
        let header_in_flow = h.pixel_at_logical(100.0, 80.0);
        openapp_widgets_testkit::dump(
            &mut h,
            "adversarial_framedumps/P/st_2_after_resize_header_unpins_returns_to_flow",
        )
        .expect("scenario dump");

        assert!(
            rgb_within(top_after, rgb(A_COLOR), 10),
            "P-ST/C4 (the oracle): after the viewport grows 300→500 the effective offset \
             clamps 200→40 — below the header's pin threshold (100) — so the header must \
             RECOMPUTE and UN-PIN. The top pixel must show content-y 40 = FILLER_A GREEN \
             {:?}. A still-BLUE top would mean the pin used the STALE raw offset (200) \
             instead of the live clamped offset. Got {top_after:?}.",
            rgb(A_COLOR),
        );
        assert!(
            rgb_within(header_in_flow, rgb(S_COLOR), 10),
            "P-ST/C4: the un-pinned header must reappear IN FLOW at screen y≈80 \
             (content-y 120) after the resize — pixel (100,80) = header BLUE {:?}; got \
             {header_in_flow:?}. (If not blue here, the header vanished rather than \
             returning to flow.)",
            rgb(S_COLOR),
        );
        assert!(
            !rgb_within(top_after, header_in_flow, 10),
            "P-ST/C4: the top band (green FILLER_A) and the in-flow header (blue) must \
             DIFFER — proving the header moved OUT of the pinned top position; top \
             {top_after:?}, header {header_in_flow:?}",
        );
    });
}

// ── VirtualList recording-template row (the B18-v spy idiom) ────────────
//
// Card `w6-05b2-i` re-point. A row is
// a MOUNTED node now: a detached list mounts none, and a mounted list mints its
// band once. The list mounted in the production runtime, a window resize
// for the viewport resize, and the rows a viewer sees read from the runtime's
// committed geometry (`RowMounts::visible`).
struct RecRow {
    index: usize,
    mounts: crate::common::RowMounts,
}
impl Renderable for RecRow {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgba(0x30, 0x60, 0xA0, 0xFF)));
    }
}
impl Widget for RecRow {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _c: &mut EventCtx<'_>,
        _e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        EventResult::Ignored
    }
    fn type_name(&self) -> &'static str {
        "RecRow"
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        self.mounts
            .record(self.index, openapp_widgets_testkit::mount_id(mount));
    }
}

const VL_ROW_H: f32 = 22.0;
const VL_N: usize = 100; // 100 rows × 22 = 2200px content

/// A VirtualList over `RangeModel(0..VL_N)` (`item(i) == i`, so a row's VALUE
/// is its index) mounted as the root of a `WIDTH × height` window, scrolled to
/// content-y `offset_y`. Returns `(probe, controller, mounts)`.
fn mounted_vlist(
    height: f32,
    offset_y: f32,
) -> (
    crate::common::runtime_probe::RuntimeProbe,
    ScrollController,
    crate::common::RowMounts,
) {
    let mounts = crate::common::RowMounts::new();
    let m = mounts.clone();
    let ctrl = ScrollController::new();
    let vlist = virtual_list(RangeModel::new(0..VL_N), move |value: &usize, _| RecRow {
        index: *value,
        mounts: m.clone(),
    })
    .row_height(VL_ROW_H)
    .scroll(ctrl.clone());
    let mut probe = crate::common::runtime_probe::RuntimeProbe::mount(
        vlist,
        Size {
            width: WIDTH,
            height,
        },
        openapp_style::Theme::light(),
    );
    let _ = probe.harness_mut().tick_until_idle();
    ctrl.scroll_to(openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, offset_y));
    let _ = probe.harness_mut().tick_until_idle();
    (probe, ctrl, mounts)
}

/// Resize the window (the list fills it) to `WIDTH × height`.
fn resize(probe: &mut crate::common::runtime_probe::RuntimeProbe, height: f32) {
    probe.harness_mut().resize(Size {
        width: WIDTH,
        height,
    });
    let _ = probe.harness_mut().tick_until_idle();
}

// ─────────────────────────────────────────────────────────────────────────
// P-VL arm 1 — the visible-row WINDOW RECOMPUTES against the resized viewport:
// growing the viewport height mid-scroll widens the shown window (more rows),
// anchored at the SAME first row (the scroll offset is unchanged).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn virtuallist_window_recomputes_on_viewport_resize() {
    on_main(|| {
        // Scroll to content-y 1000 (row 45.45). first_visible = 45.
        // Viewport 300 tall → window [45, ceil(1300/22)=60).
        let (mut probe, _ctrl, mounts) = mounted_vlist(300.0, 1000.0);
        let list = probe.root_id();
        let win_300 = mounts.visible(probe.harness_mut(), list);

        // ── C4: viewport GROWS to 600 tall mid-scroll → window [45,
        //    ceil(1600/22)=73). Same first row, MORE rows. ──
        resize(&mut probe, 600.0);
        let win_600 = mounts.visible(probe.harness_mut(), list);

        // First visible row is the SAME (offset unchanged).
        assert_eq!(
            win_300.first().copied(),
            Some(45),
            "vacuity: at offset 1000 the first shown row must be 45; got {win_300:?}",
        );
        assert_eq!(
            win_600.first().copied(),
            win_300.first().copied(),
            "P-VL/C4: a viewport resize must NOT shift the first visible row (the \
             scroll offset is unchanged) — 300-tall first {:?} vs 600-tall first \
             {:?}",
            win_300.first(),
            win_600.first(),
        );
        // The window RECOMPUTED to the taller viewport: strictly more rows,
        // reaching a higher last index.
        assert!(
            win_600.len() > win_300.len(),
            "P-VL/C4 (the oracle): growing the viewport 300→600 mid-scroll must \
             RECOMPUTE the window to cover more rows — 300-tall showed {} rows, \
             600-tall showed {} rows. A stale window would show the same count. \
             win_300 {win_300:?}, win_600 {win_600:?}",
            win_300.len(),
            win_600.len(),
        );
        assert!(
            win_600.last().copied().unwrap() > win_300.last().copied().unwrap(),
            "P-VL/C4: the taller viewport must reach a higher last visible row; \
             300-tall last {:?}, 600-tall last {:?}",
            win_300.last(),
            win_600.last(),
        );
        // Sanity: still O(visible), nowhere near len() — the live rows (the
        // band: window plus overscan) too.
        let live = mounts.live(probe.harness_mut(), list).len();
        assert!(
            win_600.len() < 40 && live < 40,
            "P-VL/C4: the window must stay O(visible) after resize — shows \
             {} rows, {live} mounted (must be far below len()={VL_N}); {win_600:?}",
            win_600.len(),
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// P-VL arm 2 — resize near the tail CLAMPS the window to `model.len()`: growing
// the viewport past the remaining content mounts NO row index at or past
// `len()`, and `row_at` past the content resolves to None (never a hit index
// pointing past content).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn virtuallist_resize_near_tail_clamps_window_to_model_no_oob() {
    on_main(|| {
        // Scroll near the tail: content-y 1900 (row 86.4). Content is 2200.
        // Viewport 300 → window [86, 100).
        let (mut probe, ctrl, mounts) = mounted_vlist(300.0, 1900.0);
        let list = probe.root_id();
        let win_300 = mounts.visible(probe.harness_mut(), list);

        // ── C4: GROW the viewport to 600 — the runtime re-clamps the offset
        //    to the new range (1600), and every mounted row stays below len().
        resize(&mut probe, 600.0);
        let win_600 = mounts.visible(probe.harness_mut(), list);
        let live: Vec<usize> = mounts
            .live(probe.harness_mut(), list)
            .into_iter()
            .map(|(i, _)| i)
            .collect();

        assert!(
            !win_300.is_empty() && !win_600.is_empty(),
            "vacuity: both frames must show the tail window; win_300 {win_300:?}, \
             win_600 {win_600:?}",
        );
        // NO mounted index is at or past len() — the resize-grown window clamps
        // to the model, never pointing past content.
        assert!(
            live.iter().all(|&i| i < VL_N),
            "P-VL/C4 (the oracle): growing the viewport past the remaining content \
             must CLAMP the band's upper bound to model.len()={VL_N} — no mounted \
             row index may be >= {VL_N}. Got {live:?}.",
        );
        assert_eq!(
            win_600.last().copied(),
            Some(VL_N - 1),
            "P-VL/C4: the clamped tail window must reach exactly the last row \
             {} (len−1), never overshoot; got last {:?}",
            VL_N - 1,
            win_600.last(),
        );

        // `row_at` after the resize: a window-local y just past the content's
        // end resolves to None (never a hit index past the model).
        let offset = ctrl.offset_signal().peek().y;
        let content_end = VL_N as f32 * VL_ROW_H - offset;
        let (past, inside) = probe.with_widget(
            list,
            |vlist: &openapp_widgets::VirtualList<RangeModel, RecRow>| {
                (
                    vlist.item_at_for_test(content_end + 10.0),
                    vlist.item_at_for_test(10.0),
                )
            },
        );
        assert_eq!(
            past,
            None,
            "P-VL/C4: after the resize, row_at at a window-local y past the content \
             ({} → content-y {} ≥ {}) must resolve to None, never an OOB index; got {past:?}",
            content_end + 10.0,
            content_end + 10.0 + offset,
            VL_N as f32 * VL_ROW_H,
        );
        // ...while a valid y inside the tail resolves within [0, len).
        assert!(
            matches!(inside, Some(i) if i < VL_N),
            "P-VL/C4: a valid window-local y (10) must resolve to an in-range row; got {inside:?}",
        );
    });
}
