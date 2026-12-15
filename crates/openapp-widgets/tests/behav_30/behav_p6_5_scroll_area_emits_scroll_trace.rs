//! INTENTIONAL RED — phase6.5-devtools-scroll · card p6-5-01 (B3 trace gate).
//!
//! EXPECTED TO FAIL until phase6.5-devtools-scroll p6-5-01 lands the net-new
//! `openapp_trace::event!("scroll_area::scroll", ...)` emission at the
//! `ScrollArea::handle` wheel arm.
//!
//! GAP (re-derived against the current tree):
//!   `crates/openapp-widgets/src/scroll.rs:1099-1107` — the `UiEvent::Scroll`
//!   arm in `ScrollArea::<C>::handle` calls `self.controller.scroll_by(...)` +
//!   `self.rearm_scrollbar()` and returns `EventResult::Handled` but emits NO
//!   trace. There is ZERO production `scroll_area::scroll` emission site in the
//!   whole workspace (grep-confirmed: the only references are in this file and
//!   the pre-written DevTools cross-cut gate
//!   `crates/openapp-devtools/tests/p4_7/p4_26n_b_red_cross_cut_scrollarea.rs`).
//!
//! WHY RED (for the RIGHT reason — a genuine downstream-effect assertion, not a
//! compile/setup/proxy error):
//!   This witness drives the REAL production wheel path — it mounts a
//!   `scroll_area(...)` over an overflowing child into a live
//!   `openapp_widget::Runtime`, installs an `openapp_trace::TestSubscriber` as
//!   the genuine global trace sink (the same pipeline the DevTools subscriber
//!   reads), and dispatches a `UiEvent::Scroll` through `Runtime::tick` so the
//!   event hit-tests into the registered ScrollArea and reaches its
//!   `Widget::handle` wheel arm. It then asserts the sink captured ≥1
//!   record with `kind == Event && name == "scroll_area::scroll"` carrying
//!   field `axis == "vertical"`. At HEAD the wheel arm emits nothing, so the
//!   sink holds ZERO such records and the assertion fails at the genuine
//!   downstream observable (the emitted trace record) — NOT at a return value,
//!   a `NextWake`, or a compile/setup error. The trace record IS the
//!   spec-mandated downstream effect here: the B3 cross-cut gate
//!   (`p4_26n_b_red_cross_cut_scrollarea.rs`) demands this exact
//!   `scroll_area::scroll` Event with an `axis` field, so the trace is the
//!   contract, not a stand-in for a hidden state. The companion
//!   `offset_y`-positive leg confirms the emission reflects post-scroll
//!   controller state (`controller.offset.get().y > 0`), so a hollow
//!   always-emit stub that omits the live offset still fails.
//!
//! GREENS ON: phase6.5-devtools-scroll p6-5-01 — net-new
//!   `openapp_trace::event!("scroll_area::scroll", "axis" => "vertical",
//!    "delta_y" => ..., "offset_y" => self.controller.offset.get().y as f64)`
//!   immediately after `controller.scroll_by(...)` / `rearm_scrollbar()` at
//!   `scroll.rs:1099-1107` (and the keyboard arm at :1110-1137). The emission
//!   lives in `openapp-widgets`, gated NOWHERE behind devtools, so ANY
//!   ScrollArea (DevTools or app) emits it.
//!
//! AP#18 (revert-replay): deleting the `event!("scroll_area::scroll", ...)`
//!   emit re-REDs this witness — the sink returns to ZERO matching records.
//!   GREEN ⇔ the wheel arm emits the trace.
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken /
//! invert its assertions. It is a committed, un-`#[ignore]`'d acceptance gate
//! that STAYS RED until the production wiring lands. Its RED status is NOT a CI
//! failure to be "fixed" by editing the test — flip it GREEN only by landing
//! the real emission the card specifies.
//!
//! Registry: `docs/build/phase6.5-devtools-scroll/INDEX.md`.
//!
//! Run (single named target only; no extra features — the dev-deps already
//! enable `openapp-trace/testing` + `openapp-paint/__test-support`):
//! ```text
//! cargo test --manifest-path \
//!   $WORKTREE/Cargo.toml \
//!   -p openapp-widgets --test behav_p6_5_scroll_area_emits_scroll_trace
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Point, Size};
use openapp_paint::{Color, Paint};
use openapp_platform::{UiEvent, WindowId};
use openapp_signals::SignalScope;
use openapp_trace::{OwnedFieldValue, TestSubscriber, TraceKind};
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::{scroll_area, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Viewport the runtime lays the ScrollArea out into.
const VIEWPORT: Size = Size {
    width: 200.0,
    height: 300.0,
};
/// Natural extent of the child — taller than the viewport so the vertical axis
/// has real scroll range (`max_y = 900 - 300 = 600 > 0`), so a +delta_y wheel
/// notch advances `controller.offset.y` past 0 and the emitted `offset_y`
/// field is positive.
const NATURAL: Size = Size {
    width: 200.0,
    height: 900.0,
};

/// Intrinsically tall leaf — reports its natural extent verbatim (ignores the
/// incoming height constraint) so the wrapping ScrollArea sees vertical
/// overflow. Mirrors the `BigLeaf` fixture in
/// `hscroll_d1_wheel_2d_input.rs` / `behav_p62_scrollarea_horizontal_*`.
struct TallLeaf {
    natural: Size,
}

impl Renderable for TallLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgba(0, 0, 0, 255)));
    }
}

impl Widget for TallLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(self.natural))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "TallLeaf"
    }
}

/// A throwaway raster painter so `tick`'s paint pass has somewhere to draw —
/// we inspect the captured trace records, not pixels.
fn fresh_painter() -> openapp_paint::SkiaPainter<'static> {
    let info =
        skia_safe::ImageInfo::new_n32_premul((VIEWPORT.width as i32, VIEWPORT.height as i32), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
    openapp_paint::test_support::build_test_painter(surface)
}

/// **B3 acceptance witness — the production ScrollArea wheel path emits a
/// `scroll_area::scroll` trace Event with `axis="vertical"`.**
///
/// Band-aid-immune: the observable is the EMITTED trace record captured by a
/// real `TestSubscriber` installed as the global trace sink (the same pipeline
/// the DevTools subscriber reads) — not a return value, a `NextWake`, or an
/// internal flag. The wheel is dispatched through `Runtime::tick`, so it
/// traverses the genuine `dispatch_event` → hit-test → `Widget::handle`
/// wheel arm at `scroll.rs:1099-1107`.
#[test]
fn scroll_area_wheel_emits_scroll_trace_with_axis_vertical() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let controller = ScrollController::new();
            let observer = controller.clone();
            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0x65_00_01).unwrap()));
            let area = runtime.scope_run(|| {
                scroll_area(TallLeaf { natural: NATURAL }).with_controller(controller)
            });

            let (scroll_id, _h) = runtime.insert_dyn_scoped(Box::new(area) as Box<dyn Widget>);
            runtime.set_root(scroll_id);

            // Warmup tick — layout + paint populate viewport_size, content_size,
            // and last_bounds so the hit-test + offset clamp are live for the
            // wheel event below. Done BEFORE the subscriber install so the
            // warmup frame's traces are not counted.
            {
                let mut p = fresh_painter();
                runtime.tick(&[], VIEWPORT, &mut p);
            }

            // Install the global trace sink AFTER warmup so the captured stream
            // starts at zero. Held alive until the end of the test so the
            // global slot is not restored mid-assertion (and so the Drop, which
            // restores the prior slot, runs on this same `on_main` worker
            // thread per the openapp-trace thread-affinity contract).
            let installed = TestSubscriber::install();

            // One vertical wheel notch at the viewport centroid (deep inside the
            // registered ScrollArea so the hit-test routes it to the ScrollArea
            // `handle`). Positive delta_y = scroll down (per
            // `openapp-platform/src/event.rs` Scroll doc).
            {
                let mut p = fresh_painter();
                runtime.tick(
                    &[UiEvent::Scroll {
                        phase: openapp_platform::ScrollPhase::Moved,
                        pos: Point::new(VIEWPORT.width / 2.0, VIEWPORT.height / 2.0),
                        delta_x: 0.0,
                        delta_y: 30.0,
                        modifiers: Default::default(),
                    }],
                    VIEWPORT,
                    &mut p,
                );
            }

            // ── VACUITY — the wheel reached the controller (offset advanced). ──
            // Guards the witness against a setup miss: if the hit-test did NOT
            // route the wheel into the ScrollArea, offset.y would still be 0 and
            // the trace assertion below would be untrustworthy (a no-emit could
            // be blamed on the wheel never landing rather than on the missing
            // emit). After a +30 delta_y notch on a fixture with max_y = 600,
            // offset.y must be 30.
            let off = observer.offset_signal().get();
            assert!(
                off.y > 0.0,
                "VACUITY (setup, not the gap): a +30 delta_y wheel notch must \
                 advance controller.offset.y past 0 (max_y = 600 here), proving \
                 the wheel reached the ScrollArea `handle` wheel arm. Got offset \
                 {off:?}. (If RED here, the test harness — not the production \
                 emit — is broken: the hit-test never routed the wheel.)",
            );

            // ── THE B3 OBSERVABLE — a real `scroll_area::scroll` Event in the
            //    sink, carrying `axis == "vertical"`. ──
            let records = installed.subscriber().records();
            let vertical_scroll_events = records
                .iter()
                .filter(|r| r.kind == TraceKind::Event && r.name == "scroll_area::scroll")
                .filter(|r| {
                    r.fields.iter().any(|(k, v)| {
                        k == "axis" && matches!(v, OwnedFieldValue::Str(s) if s == "vertical")
                    })
                })
                .count();

            assert!(
                vertical_scroll_events >= 1,
                "[phase6.5-devtools-scroll RED — greens on p6-5-01] the production \
                 ScrollArea wheel path must emit ≥1 `scroll_area::scroll` trace \
                 Event with field axis=\"vertical\" after a wheel dispatch on an \
                 overflowing pane. At HEAD the wheel arm \
                 (crates/openapp-widgets/src/scroll.rs:1099-1107) calls \
                 controller.scroll_by(...) + rearm_scrollbar() but emits NO trace \
                 — ZERO `scroll_area::scroll` emission exists in production (grep- \
                 confirmed). The B3 cross-cut gate \
                 (crates/openapp-devtools/tests/p4_7/p4_26n_b_red_cross_cut_scrollarea.rs) \
                 demands exactly this Event + axis field. Got \
                 vertical_scroll_events={vertical_scroll_events} \
                 (total records captured={}).",
                records.len(),
            );

            // ── POST-SCROLL STATE — the emitted `offset_y` field reflects the
            //    live controller offset (> 0), so a hollow always-emit stub that
            //    omits the post-scroll offset still fails. ──
            let off_after = observer.offset_signal().get();
            let emitted_positive_offset_y = records.iter().any(|r| {
                r.kind == TraceKind::Event
                    && r.name == "scroll_area::scroll"
                    && r.fields.iter().any(|(k, v)| {
                        k == "offset_y" && matches!(v, OwnedFieldValue::F64(n) if *n > 0.0)
                    })
            });
            assert!(
                emitted_positive_offset_y,
                "[phase6.5-devtools-scroll RED — greens on p6-5-01] the emitted \
                 `scroll_area::scroll` Event must carry an `offset_y` field whose \
                 value is the POST-SCROLL controller offset (> 0 — here the live \
                 controller.offset.y is {}), proving the emit reads the real \
                 post-scroll state rather than a placeholder. At HEAD no such \
                 record exists.",
                off_after.y,
            );

            // Hold the sink alive until the end so the global subscriber slot is
            // not restored mid-assertion; its Drop runs on this worker thread.
            drop(installed);
        });
    });
}
