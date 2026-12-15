//! phase6.4-airtight [WIZARD] — COVERAGE (band-aid-immune, BEHAVIORAL) for the
//! `Wizard` chrome + a11y arms NOT already pinned by the `behav_p64_wizard_*` /
//! `harden_p64_wizard_*` witnesses.
//!
//! Every assertion here reads a REAL observable off the live runtime — the
//! caller-owned `Signal<usize>` via `peek()`, the committed `WidgetBounds`
//! rects via `bounds_for_test_support()`, the published `AccessibilityNode`
//! (role / name / live_region) off the mounted root via `Widget::accessibility`,
//! the `children()` count, and the `MockPainter` `fill_rect` op-stream — NEVER
//! a source string. Each test exercises a real branch and would FAIL if that
//! branch misbehaved:
//!
//!   1. `back_at_step_zero_is_a_clamped_no_op` — `do_back`'s `if n > 0` clamp:
//!      firing `__back_for_test()` at step 0 must NOT underflow (a `usize`
//!      underflow would panic or land at `usize::MAX`); the step stays 0 and
//!      page 0 stays the rendered page. (Revert the clamp → underflow panic.)
//!
//!   2. `single_page_validated_advance_stays_on_last_page` — `resolve_advance`'s
//!      `has_next = n + 1 < page_count` term on a ONE-page wizard: the validated
//!      advance resolves `target = n` (no next page), so the public step Signal
//!      stays 0 and never leaves the single page. (Neuter `has_next` → step → 1
//!      out of range.)
//!
//!   3. `cancelled_event_fires_via_live_cancel_button` + `no_cancel_button_without_observer`
//!      — the optional `Cancel` chrome arm: minting `cancelled()` renders a third
//!      chrome button whose LIVE click fires the event; WITHOUT a minted
//!      `cancelled()` no Cancel button is registered (the `children()` count proves it).
//!
//!   4. `ax_label_tracks_app_driven_step_jump` — the `accessibility()` "Step N
//!      of M" label after an APP-DRIVEN `current_step.set(jump)` (not a Next
//!      click): the published name re-reads `current_step.peek().min(n-1)`, so
//!      an in-range jump moves the label and an OUT-OF-RANGE jump clamps it to
//!      the last step. Also pins role == Generic + live_region == Polite.
//!
//!   5. `forget_child_prunes_page_ids_and_ax_denominator` +
//!      `forget_child_prunes_chrome_id` — `forget_child`'s order-preserving
//!      parallel-vec prune: removing a page id via `arena.remove(..)` (which
//!      dispatches `forget_child` on the parent) drops it from `page_ids` AND
//!      the parallel `page_titles`, observed via the shrunk `children()` count
//!      AND the AX "of M" denominator dropping; removing a chrome id prunes
//!      `chrome_ids`.
//!
//!   6. `degenerate_viewport_saturates_content_to_zero` — the
//!      `footer_h = FOOTER_HEIGHT.min(height)` / `content_h = (h - footer_h).max(0)`
//!      saturating arithmetic for a box SHORTER than the footer band: laying out
//!      into a 16-tall box (< FOOTER_HEIGHT = 32) must not panic, the active
//!      page's committed bounds height saturates to 0 (content band collapsed),
//!      and the footer band still sits within the box.
//!
//! These are ADDITIVE to the existing wizard witnesses — none of these arms is
//! pinned by `behav_p64_wizard_next_advances_and_renders_page`,
//! `behav_p64_wizard_failing_validator_blocks_next`,
//! `behav_p64_wizard_live_next_routes_through_shared_gate`, or
//! `harden_p64_wizard_empty_finish_and_content_clamp`.
//!
//! Run (single named target only — never the whole-crate suite, which carries
//! an intentional RED-spec backlog):
//!
//! ```text
//! export CARGO_TARGET_DIR=/tmp/p64-airtight-target
//! cargo test -p openapp-widgets --features __test-support \
//!     --test cov_p64_wizard_chrome_and_a11y
//! ```

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_a11y::AxLiveRegion;
use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{
    AxRole, EventCtx, EventResult, InterceptionStack, PaintCtx, Renderable, Runtime, Widget,
};
use openapp_widgets::{wizard, Wizard, WizardPage};

// ── `on_main` single-worker serializer (canonical crate template, mirrors
//    behav_p64_wizard_next_advances_and_renders_page.rs). The `openapp-signals`
//    runtime is main-thread-pinned (`assert_main_thread`); a single-worker
//    serializer runs every test body on ONE worker thread so the
//    thread-affinity flake (task_7cb0d392) cannot fire. ────────────────────

use openapp_widgets_testkit::on_main;

// ── A FIXED-size colored leaf — one Wizard page body. Same shape as the
//    `FixedLeaf` in the sibling wizard witnesses: declares its intrinsic size
//    as a `TaffyStyleContribution::IntrinsicLeaf` and paints a single opaque
//    `fill_rect` in its marker color. ─────────────────────────────────────────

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
//    the recorded paint stream by its solid color, independent of geometry. ──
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
/// `behav_p64_wizard_live_next_routes_through_shared_gate.rs` idiom) and fire a
/// real left `UiEvent::MouseUp` at the production `Widget::handle` path —
/// the exact arm that fires `Button::on_click` (button.rs:2230).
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

// ════════════════════════════════════════════════════════════════════════════
// 1. Back at step 0 is a clamped no-op (no usize underflow).
//    (`do_back`'s `if n > 0` clamp — the SAME decrement the live Back button +
//     `Wizard::back` run, surfaced via the `__back_for_test` backdoor.)
// ════════════════════════════════════════════════════════════════════════════

/// A committed rect is "degenerate / off-screen" — the inactive-page contract:
/// zero (or near-zero) area, OR placed entirely outside the content box.
/// (Mirrors `is_degenerate_or_offscreen` in the sibling foundation witness.)
fn is_degenerate_or_offscreen(r: Rect, box_size: Size) -> bool {
    let zero_area = r.size.width.abs() < 0.5 || r.size.height.abs() < 0.5;
    let off_box = r.origin.x >= box_size.width
        || r.origin.y >= box_size.height
        || (r.origin.x + r.size.width) <= 0.0
        || (r.origin.y + r.size.height) <= 0.0;
    zero_area || off_box
}

#[test]
fn back_at_step_zero_is_a_clamped_no_op() {
    // `step_after` is the load-bearing observable: a missing `if n > 0` clamp in
    // `do_back` would compute `0 - 1` → `usize` underflow (debug panic / release
    // wrap to usize::MAX), so reaching this assertion at all + reading 0 proves
    // the clamp held. `page0_rect` / `page1_rect` are the committed bounds AFTER
    // the no-op back: page 0 stays the ACTIVE (in-content, non-degenerate) page
    // and page 1 stays collapsed off-screen — the active-page selection is
    // unchanged because the step did not move. (A clamped no-op writes no signal,
    // so it does NOT re-mark the layout dirty / repaint; the persistent committed
    // bounds — not a fresh repaint — is the right observable for "page 0 is still
    // the active page".)
    let (step_after, page0_rect, page1_rect) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let step: Signal<usize> = Signal::new(0usize);
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(6601).unwrap()));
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

            // Fire the SAME step-decrement the live Back button runs, AT step 0.
            {
                let arena_ref = runtime.arena();
                let root = arena_ref.get(root_id).expect("root present");
                let wiz = (root as &dyn std::any::Any)
                    .downcast_ref::<Wizard>()
                    .expect("root is Wizard");
                wiz.__back_for_test();
            }

            runtime.layout(BOX);
            {
                let mut painter = MockPainter::default();
                for _ in 0..2 {
                    runtime.tick(&[], BOX, &mut painter);
                }
            }

            let mut child_ids: Vec<WidgetId> = Vec::new();
            runtime
                .arena()
                .get(root_id)
                .expect("root present")
                .children(&mut child_ids);
            let bounds = runtime.bounds_for_test_support();
            let page0_rect = bounds.get(child_ids[0]).unwrap_or_default();
            let page1_rect = bounds.get(child_ids[1]).unwrap_or_default();

            (step.peek(), page0_rect, page1_rect)
        })
    });

    assert_eq!(
        step_after, 0,
        "Back at step 0 must clamp (the `do_back` `if n > 0` guard) — the \
         caller-owned current_step Signal stays 0, never underflowing to \
         usize::MAX. Got {step_after}."
    );
    // Page 0 (still active) — non-degenerate, inside the content box.
    assert!(
        !is_degenerate_or_offscreen(page0_rect, BOX),
        "after a clamped Back at step 0, page 0 must STAY the active page — its \
         committed bounds must be non-degenerate and inside the content box, \
         got {page0_rect:?}."
    );
    // Page 1 (still inactive) — collapsed off-screen.
    assert!(
        is_degenerate_or_offscreen(page1_rect, BOX),
        "after a clamped Back at step 0, page 1 must STAY inactive (collapsed \
         off-screen), got {page1_rect:?}."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// 2. A SINGLE-page wizard's VALIDATED advance stays on the last page.
//    (`resolve_advance`'s `has_next = n + 1 < page_count` term: with one page
//     there is no next page, so target = n. Distinct from the harden witness,
//     which pins `finished` FIRING; this pins the step Signal NOT moving.)
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn single_page_validated_advance_stays_on_last_page() {
    let (step_after, page0_painted) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let step: Signal<usize> = Signal::new(0usize);
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(6602).unwrap()));
            let w = runtime.scope_run(|| {
                wizard(step.clone()).page(WizardPage::new(
                    "Only",
                    FixedLeaf::new(PAGE_SIZE.width, PAGE_SIZE.height, PAGE0_FILL),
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

            // The SAME validated advance the live Next/Finish button runs. On a
            // single (= last) page, `has_next` is false → target = n → no move.
            {
                let arena_ref = runtime.arena();
                let root = arena_ref.get(root_id).expect("root present");
                let wiz = (root as &dyn std::any::Any)
                    .downcast_ref::<Wizard>()
                    .expect("root is Wizard");
                wiz.__try_advance_for_test();
            }

            runtime.layout(BOX);
            let mut painter = MockPainter::default();
            for _ in 0..2 {
                runtime.tick(&[], BOX, &mut painter);
            }

            (
                step.peek(),
                fill_paints_in_region(&painter.calls, PAGE0_FILL, content_region()),
            )
        })
    });

    assert_eq!(
        step_after, 0,
        "a single-page wizard's validated advance must leave current_step at 0 \
         — `resolve_advance`'s `has_next` term is false (no next page), so \
         target = n. Got {step_after} (an out-of-range over-advance means \
         `has_next` was dropped)."
    );
    assert!(
        page0_painted,
        "the single page ({PAGE0_FILL:#010x}) must still render after the \
         no-op validated advance."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// 3. The optional `Cancel` chrome button: a minted `cancelled()` renders a third
//    chrome button whose LIVE click fires the event; without it no Cancel
//    button is registered.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn cancelled_event_fires_via_live_cancel_button() {
    let (cancel_fired, finish_fired, child_count) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let cancelled: Rc<Cell<bool>> = Rc::new(Cell::new(false));
            let finished: Rc<Cell<bool>> = Rc::new(Cell::new(false));
            let step: Signal<usize> = Signal::new(0usize);

            let cspy = Rc::clone(&cancelled);
            let fspy = Rc::clone(&finished);
            // Two pages so the primary is `Next` (not `Finish`) — clicking Cancel
            // must fire `cancelled` and NOT `finished`.
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(6603).unwrap()));
            let w = runtime.scope_run(|| {
                wizard(step)
                    .page(WizardPage::new(
                        "Step 1",
                        FixedLeaf::new(PAGE_SIZE.width, PAGE_SIZE.height, PAGE0_FILL),
                    ))
                    .page(WizardPage::new(
                        "Step 2",
                        FixedLeaf::new(PAGE_SIZE.width, PAGE_SIZE.height, PAGE1_FILL),
                    ))
            });
            // Owner ruling #1: the one-shots are Events. Minting `cancelled()`
            // BEFORE the wizard enters the tree is what renders the Cancel
            // chrome button (the successor of the old `on_cancel.is_some()`).
            let _finished_sub = w.finished().subscribe(move |_| fspy.set(true));
            let _cancelled_sub = w.cancelled().subscribe(move |_| cspy.set(true));

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(w));

            runtime.set_root(root_id);
            runtime.layout(BOX);
            {
                let mut warmup = MockPainter::default();
                for _ in 0..2 {
                    runtime.tick(&[], BOX, &mut warmup);
                }
            }

            // children() == [page0, page1, Back, primary, Cancel]. With 2 pages +
            // a minted `cancelled()`, the Cancel button is the THIRD chrome (index
            // page_count + 2 = 4), the LAST child.
            let mut child_ids: Vec<WidgetId> = Vec::new();
            runtime
                .arena()
                .get(root_id)
                .expect("wizard root present")
                .children(&mut child_ids);
            let child_count = child_ids.len();
            assert_eq!(
                child_count, 5,
                "a 2-page wizard WITH a minted `cancelled()` must register 2 pages + \
                 [Back, primary, Cancel] = 5 children, got {child_count}"
            );

            // Fire the GENUINE production click on the LIVE Cancel button (the
            // last child).
            let cancel_id = child_ids[4];
            let arena_ref = runtime.arena();
            let cancel = arena_ref
                .get(cancel_id)
                .expect("Cancel chrome button present");
            let res = fire_mouse_up(cancel, &scope);
            assert_eq!(
                res,
                EventResult::Handled,
                "the enabled Cancel button must HANDLE the MouseUp (fire its \
                 on_click)."
            );

            openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush
            (cancelled.get(), finished.get(), child_count)
        })
    });

    assert!(
        cancel_fired,
        "clicking the LIVE Cancel button must fire `cancelled`."
    );
    assert!(
        !finish_fired,
        "clicking Cancel must NOT fire `finished` — they are distinct chrome \
         buttons with distinct events."
    );
    assert_eq!(child_count, 5, "sanity: 5 children (2 pages + 3 chrome)");
}

#[test]
fn no_cancel_button_without_observer() {
    let child_count = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let step: Signal<usize> = Signal::new(0usize);
            // `cancelled()` never minted — NO Cancel chrome button must be registered.
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(6604).unwrap()));
            let w = runtime.scope_run(|| {
                wizard(step)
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
            child_ids.len()
        })
    });

    assert_eq!(
        child_count, 4,
        "a 2-page wizard WITHOUT a minted `cancelled()` must register 2 pages + \
         [Back, primary] = 4 children (NO Cancel), got {child_count}."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// 4. The "Step N of M" AX label tracks an APP-DRIVEN `current_step.set(jump)`.
//    (`accessibility()` re-reads `current_step.peek().min(n-1)` — distinct from
//     a Next click; an OUT-OF-RANGE jump clamps to the last step.)
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn ax_label_tracks_app_driven_step_jump() {
    let (name_initial, name_jumped, name_oob, role, polite) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let step: Signal<usize> = Signal::new(0usize);
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(6605).unwrap()));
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
                    .page(WizardPage::new(
                        "Step 3",
                        FixedLeaf::new(PAGE_SIZE.width, PAGE_SIZE.height, PAGE0_FILL),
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

            // Read the published AccessibilityNode off the mounted root (the SAME
            // method the runtime publish path invokes, runtime.rs / accessibility
            // publish). The name re-reads current_step.peek().min(n-1).
            let read_node = |rt: &Runtime| {
                let arena_ref = rt.arena();
                let root = arena_ref.get(root_id).expect("root present");
                let wiz = (root as &dyn std::any::Any)
                    .downcast_ref::<Wizard>()
                    .expect("root is Wizard");
                let mut node =
                    <Wizard as Widget>::accessibility(wiz).expect("wizard publishes an AT node");
                // The step name is the catalog's `wizard-step-of` (w5-160): its
                // numbers are bidi-isolated placeables (FSI … PDI), compared bare.
                node.name = node
                    .name
                    .map(|name| name.replace(['\u{2068}', '\u{2069}'], ""));
                node
            };

            // Initial: current_step == 0 → "Step 1 of 3".
            let node0 = read_node(&runtime);
            let name_initial = node0.name.clone();
            let role = node0.role;
            let polite = node0.state.live_region == Some(AxLiveRegion::Polite);

            // APP-DRIVEN jump to step 2 (NOT a Next click) → "Step 3 of 3".
            step.set(2);
            let name_jumped = read_node(&runtime).name.clone();

            // OUT-OF-RANGE app-driven jump → clamps to the last step ("Step 3 of 3").
            step.set(99);
            let name_oob = read_node(&runtime).name.clone();

            (name_initial, name_jumped, name_oob, role, polite)
        })
    });

    assert_eq!(
        name_initial.as_deref(),
        // The name carries the active page's title.
        Some("Step 1 of 3: Step 1"),
        "the initial AX label (current_step == 0, 3 pages) must read \
         'Step 1 of 3', got {name_initial:?}."
    );
    assert_eq!(
        name_jumped.as_deref(),
        // The name carries the active page's title.
        Some("Step 3 of 3: Step 3"),
        "after an APP-DRIVEN current_step.set(2), the AX label must re-read the \
         step and report 'Step 3 of 3' (the label is driven by the public \
         Signal, not only by Next clicks), got {name_jumped:?}."
    );
    assert_eq!(
        name_oob.as_deref(),
        // The name carries the active page's title.
        Some("Step 3 of 3: Step 3"),
        "an OUT-OF-RANGE current_step.set(99) must CLAMP the AX numerator to \
         the last step ('Step 3 of 3'), never report a step past M, got \
         {name_oob:?}."
    );
    assert_eq!(
        role,
        AxRole::Generic,
        "the Wizard publishes role AxRole::Generic (no AxRole::Wizard variant)."
    );
    assert!(
        polite,
        "the Wizard's AX state must carry live_region == Some(Polite) so AT \
         clients announce the step change when idle."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// 5. `forget_child` prunes the parallel vecs in lockstep with the arena.
//    Removing a PAGE id drops it from `page_ids` AND the parallel `page_titles`
//    (observed via the shrunk children() count AND the AX "of M" denominator);
//    removing a CHROME id prunes `chrome_ids`.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn forget_child_prunes_page_ids_and_ax_denominator() {
    let (count_before, count_after, denom_before, denom_after) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let step: Signal<usize> = Signal::new(0usize);
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(6606).unwrap()));
            let w = runtime.scope_run(|| {
                wizard(step)
                    .page(WizardPage::new(
                        "Step 1",
                        FixedLeaf::new(PAGE_SIZE.width, PAGE_SIZE.height, PAGE0_FILL),
                    ))
                    .page(WizardPage::new(
                        "Step 2",
                        FixedLeaf::new(PAGE_SIZE.width, PAGE_SIZE.height, PAGE1_FILL),
                    ))
                    .page(WizardPage::new(
                        "Step 3",
                        FixedLeaf::new(PAGE_SIZE.width, PAGE_SIZE.height, PAGE0_FILL),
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

            let read_children = |rt: &Runtime| {
                let mut ids: Vec<WidgetId> = Vec::new();
                rt.arena()
                    .get(root_id)
                    .expect("root present")
                    .children(&mut ids);
                ids
            };
            let read_denominator = |rt: &Runtime| -> usize {
                let arena_ref = rt.arena();
                let root = arena_ref.get(root_id).expect("root present");
                let wiz = (root as &dyn std::any::Any)
                    .downcast_ref::<Wizard>()
                    .expect("root is Wizard");
                // Parse the "of M" denominator out of the published "Step N of M".
                let name = <Wizard as Widget>::accessibility(wiz)
                    .expect("wizard publishes an AT node")
                    .name
                    .expect("wizard AX node carries a name");
                // The catalog's `wizard-step-of` (w5-160): bidi-isolated
                // numbers (FSI … PDI), parsed bare.
                // The name is "Step N of M: <title>" — the count before the
                // colon.
                name.replace(['\u{2068}', '\u{2069}'], "")
                    .split(':')
                    .next()
                    .unwrap_or_default()
                    .rsplit(' ')
                    .next()
                    .and_then(|m| m.parse::<usize>().ok())
                    .expect("AX label ends in the page count M")
            };

            let before = read_children(&runtime);
            // 3 pages + [Back, primary] = 5 children. The SECOND page is a page id.
            let count_before = before.len();
            let denom_before = read_denominator(&runtime);

            // Remove the SECOND page (index 1, a middle page) via the arena. The
            // arena dispatches `forget_child` on the parent Wizard, which must
            // order-preservingly prune `page_ids` AND the parallel `page_titles`.
            let middle_page = before[1];
            let _removed = runtime.arena_mut().remove(middle_page);

            let after = read_children(&runtime);
            let count_after = after.len();
            let denom_after = read_denominator(&runtime);

            // The removed id must no longer appear in children().
            assert!(
                !after.contains(&middle_page),
                "the removed page id must be pruned from children(), but it \
                 still appears: {after:?}"
            );

            (count_before, count_after, denom_before, denom_after)
        })
    });

    assert_eq!(
        count_before, 5,
        "3 pages + [Back, primary] = 5 children before the prune"
    );
    assert_eq!(
        count_after, 4,
        "after removing one page, children() must shrink by exactly 1 (to 4) — \
         `forget_child` order-preservingly prunes `page_ids`, got {count_after}."
    );
    assert_eq!(
        denom_before, 3,
        "the AX 'of M' denominator must be 3 before the prune"
    );
    assert_eq!(
        denom_after, 2,
        "after removing one page, the AX 'of M' denominator (= page_titles.len) \
         must drop to 2 — `forget_child` prunes the PARALLEL page_titles vec in \
         lockstep, not just page_ids. A stale denominator (still 3) means the \
         parallel-vec prune was skipped. Got {denom_after}."
    );
}

#[test]
fn forget_child_prunes_chrome_id() {
    let (count_before, count_after) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let step: Signal<usize> = Signal::new(0usize);
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(6607).unwrap()));
            let w = runtime.scope_run(|| {
                wizard(step).page(WizardPage::new(
                    "Only",
                    FixedLeaf::new(PAGE_SIZE.width, PAGE_SIZE.height, PAGE0_FILL),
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

            let read_children = |rt: &Runtime| {
                let mut ids: Vec<WidgetId> = Vec::new();
                rt.arena()
                    .get(root_id)
                    .expect("root present")
                    .children(&mut ids);
                ids
            };

            let before = read_children(&runtime);
            // [page0, Back, primary] = 3 children. The LAST child is a chrome id.
            let count_before = before.len();
            let chrome = *before.last().expect("at least one chrome child");

            let _removed = runtime.arena_mut().remove(chrome);
            let after = read_children(&runtime);
            let count_after = after.len();
            assert!(
                !after.contains(&chrome),
                "the removed chrome id must be pruned from children(), still \
                 present: {after:?}"
            );

            (count_before, count_after)
        })
    });

    assert_eq!(count_before, 3, "1 page + [Back, primary] = 3 children");
    assert_eq!(
        count_after, 2,
        "after removing one chrome button, children() must shrink to 2 — \
         `forget_child`'s second arm order-preservingly prunes `chrome_ids`, \
         got {count_after}."
    );
}

// ════════════════════════════════════════════════════════════════════════════
// 6. A degenerate viewport (height < FOOTER_HEIGHT) saturates content_h to 0.
//    (`footer_h = FOOTER_HEIGHT.min(height)` + `content_h = (h-footer_h).max(0)`
//     — no panic, the active page's committed bounds height collapses to 0, the
//     footer band still sits within the box.)
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn degenerate_viewport_saturates_content_to_zero() {
    // A box SHORTER than FOOTER_HEIGHT (= 32). footer_h clamps to the box height,
    // content_h = (16 - 16).max(0) = 0, so the active page is placed at a
    // zero-height (degenerate) rect and nothing panics.
    const SHORT_BOX: Size = Size {
        width: 200.0,
        height: 16.0,
    };

    let (page_rect, footer_top) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let step: Signal<usize> = Signal::new(0usize);
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(6608).unwrap()));
            let w = runtime.scope_run(|| {
                wizard(step).page(WizardPage::new("P", FixedLeaf::new(60.0, 60.0, PAGE0_FILL)))
            });

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(w));
            runtime.set_root(root_id);
            // Lay out + tick into the DEGENERATE viewport — must not panic.
            runtime.layout(SHORT_BOX);
            let mut painter = MockPainter::default();
            for _ in 0..2 {
                runtime.tick(&[], SHORT_BOX, &mut painter);
            }

            let mut child_ids: Vec<WidgetId> = Vec::new();
            runtime
                .arena()
                .get(root_id)
                .expect("root present")
                .children(&mut child_ids);
            let bounds = runtime.bounds_for_test_support();
            let page_rect = bounds.get(child_ids[0]).unwrap_or_default();
            // The first chrome button (Back) — the footer band top.
            let footer_top = child_ids
                .get(1)
                .and_then(|id| bounds.get(*id))
                .map(|r| r.origin.y)
                .unwrap_or_default();

            (page_rect, footer_top)
        })
    });

    // content_h saturated to 0 → the active page's committed bounds height is
    // clamped to 0 (the `child_size.height.min(content_h)` clamp with
    // content_h == 0). The page must NOT have a positive height that bleeds over
    // the whole box.
    assert!(
        page_rect.size.height <= 0.5,
        "with a viewport SHORTER than FOOTER_HEIGHT, content_h saturates to 0, \
         so the active page's committed bounds height must collapse to ~0 (the \
         `.min(content_h)` clamp), got rect {page_rect:?}."
    );
    // The footer band top sits at content_h (= 0) and within the box — finite,
    // non-negative, not past the box bottom.
    assert!(
        footer_top.is_finite() && (0.0..=SHORT_BOX.height + 0.5).contains(&footer_top),
        "the footer band top must be finite and within the degenerate box \
         [0, {}], got {footer_top}.",
        SHORT_BOX.height
    );
}
