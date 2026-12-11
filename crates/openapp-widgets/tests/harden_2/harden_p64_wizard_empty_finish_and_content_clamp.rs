//! phase6.4-airtight [WIZARD] — band-aid-immune regression witnesses for two
//! confirmed latent `Wizard` bugs.
//!
//! # Bug #23 (P2) — an EMPTY wizard's primary button fires `finished()`
//!
//! `Wizard::build_chrome_buttons` (wizard.rs) computes
//! `last_index = page_ids.len().saturating_sub(1)`, which is `0` for an EMPTY
//! wizard. The primary (Next/Finish) button's inline `on_click` then computes
//! `n = current_step.peek() = 0`, sees `n >= last_index` (`0 >= 0`), and fires
//! `finished()` — on a contentless wizard with ZERO pages. A `Wizard` should
//! never "finish" a flow that has no steps.
//!
//! ## Observable (band-aid-immune)
//!
//! Build `wizard(Signal::new(0)).`finished`(<set a FIRED spy>)` with NO `.page()`,
//! mount it as the connected-tree root, then drive the PRODUCTION click path on
//! every chrome button the wizard registered (`Widget::handle` with a real
//! `UiEvent::MouseUp`, the exact arm `button.rs:2230` runs to fire `on_click`).
//! The `finished()` spy must NOT fire. This survives BOTH legitimate fixes:
//!   * if `build_chrome_buttons` early-returns `Vec::new()` for an empty wizard,
//!     there are no chrome buttons to click → the spy never fires;
//!   * if the `finished()` arm is gated on `!page_ids.is_empty()`, the button
//!     exists + the click fires but the gate blocks `finished()` → spy never fires.
//! PRE-fix the button exists AND clicking it fires `finished()` → spy fires → RED.
//!
//! ## EDGE — a single-page wizard's primary acts as Finish CORRECTLY
//!
//! A ONE-page wizard's primary button IS the Finish button (the only page is the
//! last page). Clicking it once must fire `finished()` exactly once. This pins
//! that the empty-page fix does NOT regress the genuine single-page Finish.
//!
//! ## PROPTEST — `active_index` clamp totality
//!
//! For ANY `current_step` value (incl. `usize::MAX`) and ANY page count
//! `>= 1`, the wizard's active page index (observed via which page's body fill
//! lands in the content region) is in `[0, len - 1]` — never OOB. For
//! `len == 0` the wizard places nothing and never panics.
//!
//! ## PROPTEST — `try_advance` target
//!
//! From any in-range start step `n` over a wizard with `len >= 1` pages (all
//! valid), firing the validated advance leaves `current_step` at exactly `n`
//! (already last) or `n + 1` (advanced) — always in `[0, len - 1]`, never OOB.
//!
//! # Bug #24 (P3) — the active page is NOT clamped into the content band
//!
//! `Wizard::structural_placement` computes `content_h = own_solved_size.height -
//! footer_h` (the upper content band) but, on the present-child path, places the
//! active page at its UNMODIFIED solved `child_size` at `(0, 0)`. A page taller
//! than `content_h` therefore bleeds DOWN into the footer band, inking below the
//! documented content/footer split. The fix clamps the placed height to
//! `content_h` (`size.height = child_size.height.min(content_h)`).
//!
//! ## Observable (band-aid-immune)
//!
//! A page body that solves TALLER than the content band, mounted + painted via
//! the production `Runtime::tick` paint walk, must record NO `fill_rect` ink
//! below `content_h` (= `BOX.height - FOOTER_HEIGHT`). The committed
//! `WidgetBounds` rect of the active page must also have its bottom edge at or
//! above `content_h`. PRE-fix the tall page's fill extends to its full solved
//! height (below `content_h`) → RED.
//!
//! ## PROPTEST — footer/content split totality
//!
//! For any finite box height `>= 0`, the wizard's `footer_h` + `content_h` are
//! both finite + non-negative and sum to the box height within eps — observed
//! via the committed geometry (the active page's clamped bounds + the footer
//! chrome band placement).
//!
//! ## AP#18 revert-replay
//!
//! - Revert the empty-page guard (let an empty wizard build + fire its primary)
//!   → #23's empty-finish arm re-REDs.
//! - Revert the `.min(content_h)` placement clamp → #24's content-bleed arm
//!   re-REDs.
//!
//! Run (single named target only — never the whole-crate suite, which carries
//! an intentional RED-spec backlog):
//!
//! ```text
//! export CARGO_TARGET_DIR=/tmp/p64-airtight-target
//! cargo test -p openapp-widgets --features __test-support \
//!     --test harden_p64_wizard_empty_finish_and_content_clamp
//! ```

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{
    EventCtx, EventResult, InterceptionStack, PaintCtx, Renderable, Runtime, Widget,
};
use openapp_widgets::{wizard, Wizard, WizardPage};
use proptest::prelude::*;

// ── `on_main` single-worker serializer (canonical crate template, mirrors
//    behav_p64_wizard_next_advances_and_renders_page.rs). The `openapp-signals`
//    runtime is main-thread-pinned (`assert_main_thread`); a single-worker
//    serializer runs every test body on ONE worker thread so the
//    thread-affinity flake (task_7cb0d392) cannot fire. ────────────────────

use openapp_widgets_testkit::on_main;

// ── A FIXED-size colored leaf — one Wizard page body. Declares its intrinsic
//    size as a `TaffyStyleContribution::IntrinsicLeaf` and paints a single
//    opaque `fill_rect` body in its marker color so the recorded paint stream
//    carries a distinguishable per-page "body" entry. (Same shape as the
//    `FixedLeaf` in behav_p64_wizard_next_advances_and_renders_page.rs.) ──────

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

// ── Fixed Wizard box. The wizard's footer band is `FOOTER_HEIGHT = 32.0`
//    (wizard.rs), so the documented content band is the UPPER
//    `BOX.height - FOOTER_HEIGHT` strip. Mirrored here so the witness can
//    assert the content/footer split as an OBSERVABLE (the maker owns
//    FOOTER_HEIGHT in the same file; this constant tracks it). ──────────────
const BOX: Size = Size {
    width: 200.0,
    height: 200.0,
};
/// The wizard footer band height (`wizard.rs` `FOOTER_HEIGHT`). The content
/// band is the box less this strip.
const FOOTER_HEIGHT: f32 = 32.0;
/// The documented content-band height — the upper strip the active page is
/// supposed to be clamped into.
const CONTENT_H: f32 = BOX.height - FOOTER_HEIGHT; // 168.0

/// A recorded `fill_rect` of color `want` overlaps `region` with non-zero
/// area — i.e. that page's body paints VISIBLE ink in `region`.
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

/// The lowest y any `fill_rect` of color `want` reaches (bottom edge). `None`
/// if no such fill was recorded.
fn lowest_fill_bottom(calls: &[PaintCall], want: u32) -> Option<f32> {
    calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::FillRect {
                rect,
                paint: Paint::Solid(col),
            } if col.to_rgba_u32() == want => Some(rect.origin.y + rect.size.height),
            _ => None,
        })
        .fold(None, |acc, b| {
            Some(acc.map_or(b, |a: f32| if b > a { b } else { a }))
        })
}

/// Construct an `EventCtx` (the legacy 4-param test entry, the
/// `behav_p5_3_table_view_header_click.rs` idiom) and fire a real left
/// `UiEvent::MouseUp` at the production `Widget::handle` path — the exact
/// arm that fires `Button::on_click` (button.rs:2230).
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
// Bug #23 — empty wizard must NOT fire `finished()`
// ════════════════════════════════════════════════════════════════════════════

/// Observable (#23): an EMPTY wizard (no pages) with `finished()` set, when the
/// production click path is fired on EVERY chrome button it registered, must
/// NOT fire `finished()`.
#[test]
fn empty_wizard_primary_button_does_not_fire_finished() {
    let fired = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let fired: Rc<Cell<bool>> = Rc::new(Cell::new(false));
            let step: Signal<usize> = Signal::new(0usize);

            let spy = Rc::clone(&fired);
            // EMPTY wizard — `finished()` observed, ZERO `.page()` calls.
            let w = wizard(step);
            let _finished_sub = w.finished().subscribe(move |_| spy.set(true));

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(2301).unwrap()));
            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(w));
            runtime.set_root(root_id);
            runtime.layout(BOX);
            {
                let mut warmup = MockPainter::default();
                for _ in 0..2 {
                    runtime.tick(&[], BOX, &mut warmup);
                }
            }

            // Collect the wizard's children (an empty wizard yields ONLY chrome
            // ids — `page_ids` is empty so `children()` == `chrome_ids`).
            let mut child_ids: Vec<WidgetId> = Vec::new();
            runtime
                .arena()
                .get(root_id)
                .expect("wizard root present")
                .children(&mut child_ids);

            // Fire the production click path on EVERY chrome button.
            for id in child_ids {
                if let Some(child) = runtime.arena().get(id) {
                    let _ = fire_mouse_up(child, &scope);
                }
            }
            openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush

            fired.get()
        })
    });

    assert!(
        !fired,
        "#23: an EMPTY wizard (no pages) with `finished` set must NOT fire \
         `finished` when its primary chrome button is clicked. Pre-fix \
         build_chrome_buttons computes last_index = 0 for an empty wizard and \
         the primary's on_click sees n (0) >= last_index (0) → fires `finished` \
         on a contentless wizard. (AP#18: reverting the empty-page guard \
         re-fires this.)"
    );
}

/// EDGE (#23): a SINGLE-page wizard's primary button IS the Finish button — its
/// click fires `finished()` exactly once (the only page is the last page). Pins
/// that the empty-page fix does NOT regress the genuine single-page Finish.
#[test]
fn single_page_wizard_primary_fires_finish_exactly_once() {
    let fire_count = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let count: Rc<Cell<u32>> = Rc::new(Cell::new(0));
            let step: Signal<usize> = Signal::new(0usize);

            let spy = Rc::clone(&count);
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(2302).unwrap()));
            let w = runtime.scope_run(|| {
                wizard(step).page(WizardPage::new(
                    "Only",
                    FixedLeaf::new(60.0, 60.0, PAGE0_FILL),
                ))
            });
            // Owner ruling #1: the finish is the `finished()` one-shot.
            let _finished_sub = w.finished().subscribe(move |_| spy.set(spy.get() + 1));

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(w));
            runtime.set_root(root_id);
            runtime.layout(BOX);
            {
                let mut warmup = MockPainter::default();
                for _ in 0..2 {
                    runtime.tick(&[], BOX, &mut warmup);
                }
            }

            // children() == [page_id, Back, primary]. The primary is the LAST
            // chrome button when no Cancel is set; find it by skipping the
            // single page id then taking the SECOND chrome (index after Back).
            let mut child_ids: Vec<WidgetId> = Vec::new();
            runtime
                .arena()
                .get(root_id)
                .expect("wizard root present")
                .children(&mut child_ids);
            // page_ids first (1 page), then chrome [Back, primary]. The primary
            // is child index 2.
            assert!(
                child_ids.len() >= 3,
                "single-page wizard must register the page + Back + primary \
                 chrome buttons, got {} children",
                child_ids.len()
            );
            let primary_id = child_ids[2];
            let arena_ref = runtime.arena();
            let primary = arena_ref
                .get(primary_id)
                .expect("primary chrome button present");
            let _ = fire_mouse_up(primary, &scope);
            openapp_signals::SignalRuntime::flush(); // owner ruling #1: one-shots deliver at the flush

            count.get()
        })
    });

    assert_eq!(
        fire_count, 1,
        "#23 EDGE: a single-page wizard's primary button IS Finish — clicking \
         it once must fire `finished` exactly once (the only page is the last \
         page), got {fire_count}."
    );
}

// ── #23 PROPTESTS — active_index clamp + try_advance target totality. ────────
//
// These drive REAL runtime geometry (which page's body fill lands in the
// content region) for the active-index clamp, and the REAL public step Signal
// for the try_advance target — never a private counter.

/// Drive a wizard with `page_count` valid pages at `initial_step`, paint via
/// the production tick walk, and return `(active_idx_observed, step_after)`
/// where `active_idx_observed` is the index of the page whose body fill lands
/// in the content region (or `None` if none did — e.g. an empty wizard).
fn observe_active_and_advance(
    initial_step: usize,
    page_count: usize,
    raw_window: u64,
    advance: bool,
) -> (Option<usize>, usize) {
    let scope = SignalScope::new();
    scope.run(|| {
        let step: Signal<usize> = Signal::new(initial_step);
        // Build `page_count` pages, each with a UNIQUE fill so the active page
        // is identifiable. Fill encodes the index in the low byte family so
        // each page is distinguishable.
        let mut w = wizard(step.clone());
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(raw_window).unwrap()));
        for i in 0..page_count {
            // Distinct opaque fills: index i → 0xFF in alpha, i+1 in red.
            let fill = 0x00_00_FF_u32 | (((i as u32 + 1) & 0xFF) << 24);
            w = runtime.scope_run(|| {
                w.page(WizardPage::new(
                    format!("Step {i}"),
                    FixedLeaf::new(40.0, 40.0, fill),
                ))
            });
        }

        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(w));
        runtime.set_root(root_id);
        runtime.layout(BOX);
        let mut painter = MockPainter::default();
        for _ in 0..2 {
            runtime.tick(&[], BOX, &mut painter);
        }

        if advance {
            {
                // p7-3-01b: scoped guard — released before the `&mut runtime`
                // layout/tick calls below.
                let arena_ref = runtime.arena();
                let root = arena_ref.get(root_id).expect("root present");
                let wiz = (root as &dyn std::any::Any)
                    .downcast_ref::<Wizard>()
                    .expect("root is Wizard");
                wiz.__try_advance_for_test();
            }
            runtime.layout(BOX);
            let mut p2 = MockPainter::default();
            for _ in 0..2 {
                runtime.tick(&[], BOX, &mut p2);
            }
            painter = p2;
        }

        // Which page's body fill landed in the content band?
        let content = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: BOX.width,
                height: CONTENT_H,
            },
        };
        let mut active = None;
        for i in 0..page_count {
            let fill = 0x00_00_FF_u32 | (((i as u32 + 1) & 0xFF) << 24);
            if fill_paints_in_region(&painter.calls, fill, content) {
                active = Some(i);
                break;
            }
        }
        let step_after = step.peek();
        (active, step_after)
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// #23 PROPTEST — `active_index` clamp: for ANY current_step and ANY page
    /// count >= 1, the observed active page index is in `[0, len - 1]`.
    #[test]
    fn prop_active_index_in_range(
        cur in prop_oneof![0usize..1000, Just(usize::MAX), Just(usize::MAX - 1)],
        len in 1usize..=5,
    ) {
        let (active, _step) = on_main(move || observe_active_and_advance(cur, len, 2310, false));
        // Exactly ONE page is active and it is the clamped index (min(cur, len-1)).
        let expected = cur.min(len - 1);
        prop_assert_eq!(
            active, Some(expected),
            "#23: active page must clamp to min(current_step, len-1) = {} for \
             current_step={}, len={}, got {:?}",
            expected, cur, len, active
        );
    }
}

#[test]
fn empty_wizard_places_nothing_and_never_panics() {
    // len == 0 → no active page, no panic, step untouched.
    let (active, step) = on_main(|| observe_active_and_advance(0, 0, 2311, false));
    assert_eq!(active, None, "#23: an empty wizard places no active page");
    assert_eq!(
        step, 0,
        "#23: empty wizard leaves the step at its initial value"
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// #23 PROPTEST — `try_advance` target: from an in-range start step over a
    /// wizard of `len >= 1` valid pages, the validated advance leaves the
    /// public step at exactly `n` (already last) or `n + 1` (advanced) — always
    /// in `[0, len - 1]`.
    #[test]
    fn prop_try_advance_target_in_range(
        len in 1usize..=6,
        start in 0usize..6,
    ) {
        let n = start.min(len - 1); // an in-range start
        let (_active, step_after) = on_main(move || observe_active_and_advance(n, len, 2312, true));
        let expected = if n + 1 < len { n + 1 } else { n };
        prop_assert_eq!(
            step_after, expected,
            "#23: validated advance from n={} over len={} must target {} \
             (exactly n or n+1, always in range), got {}",
            n, len, expected, step_after
        );
        prop_assert!(step_after < len, "advance target must stay in [0,len-1]");
    }
}

// ════════════════════════════════════════════════════════════════════════════
// Bug #24 — the active page must be clamped into the content band
// ════════════════════════════════════════════════════════════════════════════

/// The Send-safe observation bundle the tall-page drive returns.
struct ClampObs {
    /// Recorded paint stream of the active (tall) page.
    calls: Vec<PaintCall>,
    /// Committed `WidgetBounds` rect of the active page.
    active_rect: Rect,
    /// Committed `WidgetBounds` rect of the FIRST chrome button (the footer
    /// band's top is observable from its origin.y).
    first_chrome_rect: Rect,
}

/// Mount a wizard whose ACTIVE page solves TALLER than the content band, paint
/// it via the production tick walk, and return the recorded paint stream + the
/// committed active-page rect + the first chrome button rect.
fn drive_tall_page(raw_window: u64) -> ClampObs {
    let scope = SignalScope::new();
    scope.run(|| {
        let step: Signal<usize> = Signal::new(0usize);
        // The active page solves to height 190 — TALLER than CONTENT_H (168),
        // so pre-fix it bleeds into the footer band.
        let tall_h = 190.0_f32;
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(raw_window).unwrap()));
        let w = runtime.scope_run(|| {
            wizard(step).page(WizardPage::new(
                "Tall",
                FixedLeaf::new(120.0, tall_h, PAGE0_FILL),
            ))
        });

        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(w));
        runtime.set_root(root_id);
        runtime.layout(BOX);
        let mut painter = MockPainter::default();
        for _ in 0..2 {
            runtime.tick(&[], BOX, &mut painter);
        }

        // children() == [page_id, Back, primary].
        let mut child_ids: Vec<WidgetId> = Vec::new();
        runtime
            .arena()
            .get(root_id)
            .expect("root present")
            .children(&mut child_ids);
        let bounds = runtime.bounds_for_test_support();
        let active_rect = bounds.get(child_ids[0]).unwrap_or_default();
        // The first chrome button is the SECOND child (after the single page).
        let first_chrome_rect = child_ids
            .get(1)
            .and_then(|id| bounds.get(*id))
            .unwrap_or_default();

        ClampObs {
            calls: painter.calls.clone(),
            active_rect,
            first_chrome_rect,
        }
    })
}

/// Observable (#24): a page taller than the content band does NOT ink below
/// `content_h`, and its committed bounds bottom edge is at or above `content_h`.
#[test]
fn tall_active_page_does_not_bleed_into_footer_band() {
    let obs = on_main(|| drive_tall_page(2401));

    // The active page IS painted in the content region.
    let content = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: BOX.width,
            height: CONTENT_H,
        },
    };
    assert!(
        fill_paints_in_region(&obs.calls, PAGE0_FILL, content),
        "#24 sanity: the active page must still paint in the content region. \
         Calls: {:?}",
        obs.calls
    );

    // NO page-body ink reaches below the content band (content_h = 168).
    let bottom = lowest_fill_bottom(&obs.calls, PAGE0_FILL)
        .expect("the active page must record at least one body fill");
    assert!(
        bottom <= CONTENT_H + 0.5,
        "#24: a page taller than the content band must be CLAMPED to \
         content_h ({CONTENT_H}) — its painted ink must not reach below it, but \
         the lowest page fill bottom was {bottom}. Pre-fix \
         structural_placement places the active page at its unmodified solved \
         height ({}), bleeding into the footer band. (AP#18: reverting the \
         .min(content_h) clamp re-REDs this.)",
        obs.active_rect.size.height
    );

    // The committed bounds bottom edge is at or above content_h.
    let rect_bottom = obs.active_rect.origin.y + obs.active_rect.size.height;
    assert!(
        rect_bottom <= CONTENT_H + 0.5,
        "#24: the active page's COMMITTED bounds bottom edge ({rect_bottom}) \
         must be clamped to the content band top ({CONTENT_H}); got rect {:?}.",
        obs.active_rect
    );

    // The footer chrome band sits BELOW the content band (no overlap with the
    // clamped page) — the paint <-> placement contract.
    assert!(
        obs.first_chrome_rect.origin.y >= CONTENT_H - 0.5,
        "#24: the footer chrome band must start at/below content_h \
         ({CONTENT_H}); first chrome rect {:?}.",
        obs.first_chrome_rect
    );
}

// ── #24 PROPTEST — footer/content split totality. ───────────────────────────
//
// For any finite box height >= 0, observe the committed geometry: the active
// page's clamped bounds height (= content_h within eps when the page is at
// least content_h tall) and the footer chrome top (= content_h). Their relation
// pins footer_h + content_h == box_height within eps, both non-negative finite.

/// Mount a wizard with a page that solves to a fixed large height into a box of
/// height `box_h`, paint via the production tick, and return
/// `(content_top_of_footer, footer_chrome_bottom)`: the footer band top (first
/// chrome origin.y) and the active page's committed bottom edge.
fn observe_split(box_h: f32, raw_window: u64) -> (f32, f32) {
    let scope = SignalScope::new();
    scope.run(|| {
        let step: Signal<usize> = Signal::new(0usize);
        // A page that solves taller than any reasonable content band so the
        // clamp is always exercised.
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(raw_window).unwrap()));
        let w = runtime.scope_run(|| {
            wizard(step).page(WizardPage::new(
                "P",
                FixedLeaf::new(40.0, 10_000.0, PAGE0_FILL),
            ))
        });
        let box_size = Size {
            width: 200.0,
            height: box_h,
        };
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(w));
        runtime.set_root(root_id);
        runtime.layout(box_size);
        let mut painter = MockPainter::default();
        for _ in 0..2 {
            runtime.tick(&[], box_size, &mut painter);
        }
        let mut child_ids: Vec<WidgetId> = Vec::new();
        runtime
            .arena()
            .get(root_id)
            .expect("root present")
            .children(&mut child_ids);
        let bounds = runtime.bounds_for_test_support();
        let page_bottom = bounds
            .get(child_ids[0])
            .map(|r| r.origin.y + r.size.height)
            .unwrap_or(0.0);
        let footer_top = child_ids
            .get(1)
            .and_then(|id| bounds.get(*id))
            .map(|r| r.origin.y)
            .unwrap_or(0.0);
        (footer_top, page_bottom)
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// #24 PROPTEST — footer/content split: for any finite box height >= 0, the
    /// content band (page clamped bottom) is finite, non-negative, and the
    /// footer band top equals the content band height — so content_h + footer_h
    /// reconstruct the box height within eps (footer_h = FOOTER_HEIGHT clamped
    /// to box height).
    #[test]
    fn prop_footer_content_split_finite(box_h in 0.0f32..2000.0) {
        let (footer_top, page_bottom) = on_main(move || observe_split(box_h, 2410));
        // content_h = box_h - min(FOOTER_HEIGHT, box_h), clamped to >= 0.
        let footer_h = FOOTER_HEIGHT.min(box_h);
        let content_h = (box_h - footer_h).max(0.0);

        prop_assert!(content_h.is_finite() && content_h >= 0.0, "content_h must be finite & non-negative");
        prop_assert!(footer_h.is_finite() && footer_h >= 0.0, "footer_h must be finite & non-negative");
        prop_assert!((content_h + footer_h - box_h).abs() <= 0.5, "content_h + footer_h must sum to box_h");

        // The page is clamped to the content band (its bottom must not exceed
        // content_h + eps).
        prop_assert!(
            page_bottom <= content_h + 0.5,
            "page clamped bottom {} must be <= content_h {} for box_h {}",
            page_bottom, content_h, box_h
        );
        // The footer band top equals the content band height (within eps).
        prop_assert!(
            (footer_top - content_h).abs() <= 0.5,
            "footer top {} must equal content_h {} for box_h {}",
            footer_top, content_h, box_h
        );
        prop_assert!(footer_top.is_finite(), "footer top must be finite");
    }
}
