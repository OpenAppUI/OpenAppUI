//! phase6.4-airtight [WIZARD] — band-aid-immune witness proving the LIVE chrome
//! `Next`/`Finish` button's `on_click` routes through the SHARED validated-advance
//! gate (`resolve_advance` in `wizard.rs`), not a parallel inline copy.
//!
//! # The shape of the bug this fences
//!
//! Before the wiring, `Wizard`'s live `Next`/`Finish` button `on_click` carried
//! its OWN inline copy of the advance gate, while the shared `try_advance` /
//! `back` helpers were reached ONLY through the `cfg(test)` `__try_advance_for_test`
//! backdoor. Two copies of the same gate is exactly the error-prone duplication
//! that caused bug #23. The fix routes BOTH the live `on_click` AND the test
//! backdoor through ONE authority (`resolve_advance` / `do_back`). This witness
//! drives the REAL chrome button (never the backdoor) and pins a gate decision
//! that ONLY the shared `resolve_advance` makes — so a regression that re-grows a
//! parallel inline copy (or weakens the shared gate) re-REDs here.
//!
//! # What this pins (BEHAVIORAL — the REAL chrome button + the REAL step Signal)
//!
//! ## Observable A — LAST-PAGE Finish does NOT over-advance the step Signal
//!
//! On the LAST page (valid → the primary is the enabled `Finish` button), the
//! shared gate's "there is a next page" term (`has_next = n + 1 < page_count`) is
//! FALSE, so `resolve_advance` resolves the target to `n` (stay) even though the
//! page is valid. Driving the GENUINE production click path on the live primary
//! chrome button (`Widget::handle` with a real `UiEvent::MouseUp` — the
//! exact arm `button.rs:2230` runs to fire `Button::on_click`) must therefore
//! leave the caller-owned `current_step` Signal AT the last index — NOT advanced
//! to an out-of-range `page_count`.
//!
//! This is the load-bearing band-aid fence:
//!   * The live `on_click` MUST consult the shared gate's `has_next` term. If it
//!     re-grew a parallel inline copy that advanced unconditionally (or if
//!     `resolve_advance` itself dropped `has_next` so `target = n + 1` always),
//!     the live Finish click would write `current_step = page_count` (out of
//!     range) and Observable A re-REDs. (AP#18: neuter `resolve_advance`'s gate
//!     → `target = n + 1` unconditionally → the live Finish over-advances → RED.)
//!   * The step is the caller's `Signal<usize>` read back via `peek()` — a REAL
//!     signal value, not a return proxy.
//!
//! ## Observable B — VALID Next on a NON-last page DOES advance via the live click
//!
//! On a NON-last valid page the primary is the enabled `Next` button; the shared
//! gate resolves `target = n + 1`. Driving the SAME production click path must
//! advance the caller's `current_step` Signal to `n + 1` AND repaint page `n + 1`
//! in the content region (page `n` collapses off-screen). This pins that the
//! wiring did not BREAK the genuine advance while removing the inline copy —
//! the live click still reaches the shared gate's advance arm. (Reverting the
//! `current_step.set(target)` write re-REDs this.)
//!
//! Together A + B prove the live primary `on_click` runs the SHARED gate: it
//! advances when (and only when) the gate's `active_valid && has_next` holds.
//!
//! DO NOT delete, #[ignore], or weaken this test. Registry:
//! docs/build/phase6.4-ProAppStructural/INDEX.md (airtight follow-on).
//!
//! Run (single named target only — never the whole-crate suite, which carries
//! an intentional RED-spec backlog):
//!
//! ```text
//! export CARGO_TARGET_DIR=/tmp/p64-airtight-target
//! cargo test -p openapp-widgets --features __test-support \
//!     --test behav_p64_wizard_live_next_routes_through_shared_gate
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Rect, Size, WidgetId};
use openapp_paint::test_support::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{
    EventCtx, EventResult, InterceptionStack, PaintCtx, Renderable, Runtime, Widget,
};
use openapp_widgets::{wizard, WizardPage};

// ── `on_main` single-worker serializer (canonical crate template, mirrors
//    behav_p64_wizard_next_advances_and_renders_page.rs). The `openapp-signals`
//    runtime is main-thread-pinned (`assert_main_thread`); a single-worker
//    serializer runs every test body on ONE worker thread so the
//    thread-affinity flake (task_7cb0d392) cannot fire. ────────────────────

use openapp_widgets_testkit::on_main;

// ── A FIXED-size colored leaf — one Wizard page body (same shape as the
//    `FixedLeaf` in behav_p64_wizard_next_advances_and_renders_page.rs). ───────

struct FixedLeaf {
    width: f32,
    height: f32,
    fill: u32,
}
impl FixedLeaf {
    fn new(width: f32, height: f32, fill: u32) -> Self {
        Self {
            width,
            height,
            fill,
        }
    }
}
impl Renderable for FixedLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::from_rgba_u32(self.fill)));
    }
}
impl Widget for FixedLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FixedLeaf"
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: self.width,
            height: self.height,
        }))
    }
}

// ── Distinct opaque marker fills so each page's body draw is identifiable in
//    the recorded paint stream by its solid color, independent of geometry. ─
const PAGE0_FILL: u32 = 0xFF_00_00_FF; // opaque red   — page 0
const PAGE1_FILL: u32 = 0x00_FF_00_FF; // opaque green — page 1

const BOX: Size = Size {
    width: 200.0,
    height: 200.0,
};
const PAGE_SIZE: Size = Size {
    width: 60.0,
    height: 60.0,
};

/// The content region the ACTIVE page is placed within — the upper band.
fn content_region() -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: BOX.width,
            height: BOX.height,
        },
    }
}

/// A recorded `fill_rect` of color `want` overlaps `region` with non-zero area.
fn fill_paints_in_region(calls: &[PaintCall], want: u32, region: Rect) -> bool {
    calls.iter().any(|c| match c {
        PaintCall::FillRect {
            rect,
            paint: Paint::Solid(col),
        } if col.to_rgba_u32() == want => {
            let ox = rect.origin.x.max(region.origin.x);
            let oy = rect.origin.y.max(region.origin.y);
            let ex = (rect.origin.x + rect.size.width).min(region.origin.x + region.size.width);
            let ey = (rect.origin.y + rect.size.height).min(region.origin.y + region.size.height);
            (ex - ox) > 0.5 && (ey - oy) > 0.5
        }
        _ => false,
    })
}

/// Construct an `EventCtx` (the legacy 4-param test entry, the
/// `harden_p64_wizard_empty_finish_and_content_clamp.rs` /
/// `behav_p5_3_table_view_header_click.rs` idiom) and fire a real left
/// `UiEvent::MouseUp` at the production `Widget::handle` path — the exact
/// arm that fires `Button::on_click` (button.rs:2230). This is the LIVE chrome
/// button's click, NOT the `__try_advance_for_test` backdoor.
fn fire_mouse_up(w: &dyn Widget, signals: &SignalScope) -> EventResult {
    let mut interception = InterceptionStack::new();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let event = openapp_platform::input_recipe::MouseUp {
        pos: openapp_geo::space::Point::new(0.0, 0.0),
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
    .build();
    let mut ctx = EventCtx::new(signals, &mut interception, &mut focus_request);
    w.handle(&mut ctx, &event)
}

/// The primary (`Next`/`Finish`) chrome button's arena id for a wizard with
/// `page_count` pages and NO `on_cancel`: `children()` yields the page ids first
/// (declaration order), then the chrome `[Back, primary]` — so the primary is
/// the SECOND chrome id, i.e. `child_ids[page_count + 1]`.
fn primary_chrome_id(child_ids: &[WidgetId], page_count: usize) -> WidgetId {
    assert!(
        child_ids.len() >= page_count + 2,
        "wizard with {page_count} pages must register page ids + [Back, primary] \
         chrome, got {} children",
        child_ids.len()
    );
    child_ids[page_count + 1]
}

// ════════════════════════════════════════════════════════════════════════════
// Observable A — LAST-PAGE Finish does NOT over-advance the public step Signal.
// (The live primary `on_click` consults the shared gate's `has_next` term; a
//  parallel inline copy / a neutered gate would over-advance to `page_count`.)
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn live_finish_on_last_page_does_not_over_advance_step() {
    let step_after_finish = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // 2-page wizard, START on the LAST page (index 1), BOTH pages valid
            // (default always-valid) — so the primary is the ENABLED `Finish`
            // button: the click reaches `on_click` (a disabled button would
            // short-circuit in `Button::handle` before firing).
            let step: Signal<usize> = Signal::new(1usize);
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(6401).unwrap()));
            let w = runtime.scope_run(|| {
                wizard(step.clone())
                    .page(WizardPage::new(
                        "Step 1",
                        FixedLeaf::new(PAGE_SIZE.width, PAGE_SIZE.height, PAGE0_FILL),
                    ))
                    .page(WizardPage::new(
                        "Step 2",
                        FixedLeaf::new(PAGE_SIZE.width, PAGE_SIZE.height, PAGE1_FILL),
                    ))
            });

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(w));
            runtime.set_root(root_id);
            runtime.layout(BOX);
            {
                let mut warmup = MockPainter::default();
                for _ in 0..2 {
                    runtime.tick(&[], BOX, &mut warmup);
                }
            }

            let mut child_ids: Vec<WidgetId> = Vec::new();
            runtime
                .arena()
                .get(root_id)
                .expect("wizard root present")
                .children(&mut child_ids);
            let primary_id = primary_chrome_id(&child_ids, 2);

            // Drive the GENUINE production click on the LIVE primary chrome
            // button — NOT the test backdoor.
            let arena_ref = runtime.arena();
            let primary = arena_ref
                .get(primary_id)
                .expect("primary chrome button present in arena");
            let res = fire_mouse_up(primary, &scope);
            assert_eq!(
                res,
                EventResult::Handled,
                "the enabled last-page Finish button must HANDLE the MouseUp \
                 (fire its on_click) — a disabled button would Ignore it and \
                 this witness would not exercise the gate."
            );

            // Read the PUBLIC step Signal back — a REAL signal value.
            step.peek()
        })
    });

    // The shared gate's `has_next` term keeps the step at the last index (1):
    // there is no page 2 to advance to. A live on_click that re-grew a parallel
    // inline copy advancing unconditionally — or a neutered `resolve_advance`
    // (`target = n + 1` always) — writes `current_step = 2` (out of range).
    assert_eq!(
        step_after_finish, 1,
        "phase6.4-airtight WIZARD: clicking the LIVE `Finish` button on the \
         last page (index 1 of a 2-page wizard) must leave the caller-owned \
         current_step Signal AT the last index (1) — the shared gate \
         `resolve_advance` resolves target = n because `has_next` is false. \
         Got {step_after_finish}: the live on_click over-advanced \
         (out-of-range), meaning it did NOT consult the shared gate's `has_next` \
         term (a parallel inline copy re-grew, or `resolve_advance` was \
         neutered to advance unconditionally — AP#18)."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// Observable B — VALID `Next` on a NON-last page advances via the LIVE click,
// repainting page n+1 in the content region (the wiring did not break the
// genuine advance arm while removing the inline copy).
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn live_next_on_valid_nonlast_page_advances_and_repaints() {
    let (step_after_next, page1_painted, page0_painted) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // 2-page wizard, START on the FIRST page (index 0), BOTH valid →
            // the primary is the ENABLED `Next` button.
            let step: Signal<usize> = Signal::new(0usize);
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(6402).unwrap()));
            let w = runtime.scope_run(|| {
                wizard(step.clone())
                    .page(WizardPage::new(
                        "Step 1",
                        FixedLeaf::new(PAGE_SIZE.width, PAGE_SIZE.height, PAGE0_FILL),
                    ))
                    .page(WizardPage::new(
                        "Step 2",
                        FixedLeaf::new(PAGE_SIZE.width, PAGE_SIZE.height, PAGE1_FILL),
                    ))
            });

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(w));
            runtime.set_root(root_id);
            runtime.layout(BOX);
            {
                let mut warmup = MockPainter::default();
                for _ in 0..2 {
                    runtime.tick(&[], BOX, &mut warmup);
                }
            }

            let mut child_ids: Vec<WidgetId> = Vec::new();
            runtime
                .arena()
                .get(root_id)
                .expect("wizard root present")
                .children(&mut child_ids);
            let primary_id = primary_chrome_id(&child_ids, 2);

            // Drive the GENUINE production click on the LIVE `Next` button.
            let arena_ref = runtime.arena();
            let primary = arena_ref
                .get(primary_id)
                .expect("primary chrome button present in arena");
            let res = fire_mouse_up(primary, &scope);
            assert_eq!(
                res,
                EventResult::Handled,
                "the enabled `Next` button must HANDLE the MouseUp."
            );
            // p7-3-01b: release the arena guard before the `&mut runtime`
            // layout/tick calls below.
            drop(arena_ref);

            // Re-solve + re-paint so the active-page swap (driven by
            // structural_placement reading the now-advanced step Signal) takes
            // effect, then capture the post-advance op-stream.
            runtime.layout(BOX);
            let mut painter = MockPainter::default();
            for _ in 0..2 {
                runtime.tick(&[], BOX, &mut painter);
            }
            let calls = painter.calls.clone();

            (
                step.peek(),
                fill_paints_in_region(&calls, PAGE1_FILL, content_region()),
                fill_paints_in_region(&calls, PAGE0_FILL, content_region()),
            )
        })
    });

    assert_eq!(
        step_after_next, 1,
        "phase6.4-airtight WIZARD: clicking the LIVE `Next` button on the valid \
         non-last page 0 must advance the caller-owned current_step Signal to 1 \
         (the shared gate's advance arm: `active_valid && has_next`). Got \
         {step_after_next} — reverting the `current_step.set(target)` write \
         re-REDs this."
    );
    assert!(
        page1_painted,
        "phase6.4-airtight WIZARD: after the live Next advance, page 1's body \
         fill ({PAGE1_FILL:#010x}) must be painted in the content region \
         (current_step == 1)."
    );
    assert!(
        !page0_painted,
        "phase6.4-airtight WIZARD: after the live Next advance, page 0's body \
         fill ({PAGE0_FILL:#010x}) must NOT be painted in the content region — \
         page 0 collapsed off-screen."
    );
}
