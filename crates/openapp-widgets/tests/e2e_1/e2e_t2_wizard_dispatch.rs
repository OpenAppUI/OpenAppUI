//! **Card V1 / T2 (audit A3-16)** — the FIRST end-to-end Wizard witness that
//! drives Next / Back / Finish / Cancel through the REAL runtime dispatch stack
//! (`HeadlessHarness` → `Runtime::dispatch_event` → `Widget::handle`), by both
//! POINTER and KEYBOARD, instead of the `widget.handle(..)` /
//! `__advance_for_test` backdoors every pre-existing Wizard test used.
//!
//! # Why this file exists (the coverage hole A3-16 pins)
//!
//! Before this witness, all nine Wizard test files reached the advance/back
//! gate WITHOUT the runtime: they either called `Widget::handle` on a chrome
//! button directly (`behav_p64_wizard_live_next_routes_through_shared_gate`) or
//! poked the `#[cfg(test)]` `__advance_for_test` / `__back_for_test` step
//! backdoors. None dispatched a real `UiEvent` through
//! `Runtime::dispatch_event` — so the hit-test routing, the focus ring, the
//! keyboard-activation path and the published AX tree were never exercised for
//! a Wizard flow. This file closes that: every transition here is a genuine
//! click at the button's laid-out bounds (routed by the production hit-test) or
//! a genuine `KeyDown`/`KeyUp` to the focused button (routed by the production
//! focus manager), and every assertion reads a REAL observable — the
//! caller-owned `current_step` Signal via `peek()`, the wizard's published
//! `AxRole::Generic` "Step N of M" node, the chrome button's live `DISABLED`
//! pseudo-state bit, and the `finished()` / `cancelled()` one-shot Events.
//!
//! # Teeth (AP#18-style mutation — this is a coverage card, so RED-first is
//! against a deliberately broken gate rather than a bug fix)
//!
//! The load-bearing gates are the shared `resolve_advance` authority AND the
//! primary button's reactive `.disabled(derived(|| !valid))` binding (the two
//! sit in defense-in-depth: a valid live click reaches `resolve_advance`, an
//! invalid one is short-circuited by the disabled `Button::handle` gate before
//! `on_click` fires). Two independent mutations were applied to the production
//! gate and this suite reddened, then were reverted:
//!   * dropping the `has_next` term from `resolve_advance` (`target = n + 1`
//!     whenever the page is valid) →
//!     `finish_on_last_page_fires_finished_and_does_not_over_advance` RED (the
//!     live Finish over-advances `current_step` from 1 to an out-of-range 2);
//!   * inverting the primary's `.disabled` predicate (Next never disabled) →
//!     `invalid_page_next_is_inert_and_marks_disabled_pseudo_state` RED (the
//!     invalid page's Next no longer carries the DISABLED pseudo-state bit).
//! (Dropping `active_valid` from `resolve_advance` alone does NOT redden the
//! invalid-page test: the disabled `Button::handle` gate blocks the live click
//! before `resolve_advance` runs — that layering is exactly why the test pins
//! BOTH the unmoved step AND the DISABLED bit, then flips the validity signal
//! true to prove the block is the reactive validator, not a blanket disable.)
//! The RED evidence is recorded in the card result.
//!
//! DO NOT delete, `#[ignore]`, or weaken these tests.
//!
//! Run (single named target; the crate suite carries an intentional RED spec
//! backlog):
//! ```text
//! cargo nextest run -p openapp-widgets --features __test-support \
//!     -E 'test(e2e_t2_wizard_dispatch::)'
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{EventResult, Key, WindowId};
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};
use openapp_widgets::{wizard, WizardPage};

use common::on_main;

const WIN: Size = Size {
    width: 400.0,
    height: 300.0,
};

// ── A non-focusable fixed-size page body ──────────────────────────────────
//
// Page content is deliberately NOT focusable, so the window's Tab ring is
// exactly the chrome buttons ([Back, Next, (Cancel)]) — the keyboard tests can
// Tab straight onto the primary without walking past page widgets.

struct PageLeaf {
    w: f32,
    h: f32,
}
impl Renderable for PageLeaf {
    fn paint(
        &self,
        _c: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for PageLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "PageLeaf"
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: self.w,
            height: self.h,
        }))
    }
}

fn page(w: f32, h: f32) -> PageLeaf {
    PageLeaf { w, h }
}

// ── Spies for the one-shot flow events ────────────────────────────────────

#[derive(Clone, Default)]
struct Spies {
    finished: Rc<Cell<u32>>,
    cancelled: Rc<Cell<u32>>,
}
impl Spies {
    fn finished(&self) -> u32 {
        self.finished.get()
    }
    fn cancelled(&self) -> u32 {
        self.cancelled.get()
    }
}

/// One page spec: a title + an optional validity signal (None = always valid).
type PageSpec = (&'static str, Option<openapp_signals::Signal<bool>>);

/// Build a live `HeadlessHarness` over a wizard with the given pages, driven by
/// the caller-owned `step` signal. `observe_cancel` mints `cancelled()` before
/// mount so the optional Cancel chrome button is rendered. Both flow events are
/// subscribed INSIDE the build closure (under the app's scope) and `persist`ed
/// so the spies stay live for the harness's lifetime.
fn build(
    step: openapp_signals::Signal<usize>,
    pages: Vec<PageSpec>,
    observe_cancel: bool,
) -> (HeadlessHarness<WidgetApp>, Spies) {
    let spies = Spies::default();
    let app = WidgetApp::new_once({
        let step = step.clone();
        let spies = spies.clone();
        move || {
            let mut w = wizard(step.clone());
            for (title, valid) in pages {
                let body = page(120.0, 80.0);
                let p = match valid {
                    Some(sig) => WizardPage::new(title, body).valid(sig),
                    None => WizardPage::new(title, body),
                };
                w = w.page(p);
            }
            // Mint + subscribe the one-shots. Minting `cancelled()` is what
            // renders the Cancel chrome button, so it MUST happen before the
            // wizard is inserted (register_children reads `cancelled.is_armed()`).
            {
                let fin = spies.finished.clone();
                w.finished().listen(move |_| fin.set(fin.get() + 1));
            }
            if observe_cancel {
                let can = spies.cancelled.clone();
                w.cancelled().listen(move |_| can.set(can.get() + 1));
            }
            WidgetApp::root(w)
        }
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    (h, spies)
}

/// The chrome button `WidgetId` announced to AT as `label` ("Back" / "Next" /
/// "Finish" / "Cancel"), or `None` when no such node is published. Reads the REAL AX tree.
fn chrome_id(h: &HeadlessHarness<WidgetApp>, label: &str) -> Option<WidgetId> {
    h.find(openapp_platform::query::Query::label(label))
        .unique_ax()
        .and_then(|hit| hit.widget_id())
}

/// The wizard's own `AxRole::Generic` "Step N of M" announced label — the
/// load-bearing a11y signal a screen reader reads for the flow's position.
fn wizard_step_label(h: &HeadlessHarness<WidgetApp>) -> Option<String> {
    h.ax_hits()
        .into_iter()
        .find(|hit| {
            hit.node.role == openapp_a11y::AxRole::Generic
                && hit
                    .announced_label
                    .as_deref()
                    .is_some_and(|l| l.starts_with("Step "))
        })
        .and_then(|hit| hit.announced_label)
        // The step name is the catalog's `wizard-step-of` (w5-160): its two
        // numbers are placeables, which the bundle wraps in Unicode bidi
        // isolates (FSI … PDI, the find-counter precedent). Compared bare.
        .map(|label| label.replace(['\u{2068}', '\u{2069}'], ""))
}

/// The wizard's own arena id (via its published "Step N of M" node).
fn wizard_id(h: &HeadlessHarness<WidgetApp>) -> WidgetId {
    h.ax_hits()
        .into_iter()
        .find(|hit| {
            hit.node.role == openapp_a11y::AxRole::Generic
                && hit
                    .announced_label
                    .as_deref()
                    .is_some_and(|l| l.starts_with("Step "))
        })
        .and_then(|hit| hit.widget_id())
        .expect("wizard publishes a Step N of M node with a backing widget id")
}

/// The wizard's page-body ids in declaration order (the first `page_count`
/// children; chrome buttons follow). Read from the REAL arena.
fn page_ids(h: &HeadlessHarness<WidgetApp>, page_count: usize) -> Vec<WidgetId> {
    let wid = wizard_id(h);
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let arena = rt.arena();
    let mut kids = Vec::new();
    arena
        .get(wid)
        .expect("wizard resident in arena")
        .children(&mut kids);
    kids.truncate(page_count);
    kids
}

/// Is `id`'s committed bound an on-screen, non-degenerate rect (the ACTIVE
/// page)? An inactive page is collapsed to a zero-area / off-box rect by
/// `Wizard::structural_placement`.
fn page_on_screen(h: &HeadlessHarness<WidgetApp>, id: WidgetId) -> bool {
    match h.widget_bounds(id) {
        Some(b) => {
            b.size.width > 1.0
                && b.size.height > 1.0
                && b.origin.x < WIN.width
                && b.origin.y < WIN.height
        }
        None => false,
    }
}

/// Exactly the page at `expect_active` is on-screen; every other page is
/// collapsed. Pins the self-managing active-page swap after a transition.
fn assert_only_active_visible(
    h: &HeadlessHarness<WidgetApp>,
    page_count: usize,
    expect_active: usize,
) {
    let ids = page_ids(h, page_count);
    for (i, id) in ids.iter().enumerate() {
        let on = page_on_screen(h, *id);
        if i == expect_active {
            assert!(
                on,
                "page {i} must be on-screen when current_step == {expect_active}"
            );
        } else {
            assert!(
                !on,
                "page {i} must be collapsed off-screen when current_step == {expect_active}"
            );
        }
    }
}

/// Tab from the current focus until `target` owns focus, or panic after a
/// bounded number of presses. Drives the REAL focus ring through dispatch.
fn tab_to(h: &mut HeadlessHarness<WidgetApp>, target: WidgetId) {
    if h.focused_widget() == Some(target) {
        return;
    }
    for _ in 0..8 {
        let _ = h.press_key(Key::Tab);
        if h.focused_widget() == Some(target) {
            return;
        }
    }
    panic!(
        "could not Tab focus onto {target:?}; tab_order = {:?}, focused = {:?}",
        h.tab_order(),
        h.focused_widget()
    );
}

// ════════════════════════════════════════════════════════════════════════
// 1 — Next by POINTER advances the step Signal + swaps the active page + moves
//     the published "Step N of M" a11y label.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn next_button_pointer_click_advances_page_and_moves_ax_label() {
    on_main(|| {
        let step = openapp_signals::Signal::new(0usize);
        let (mut h, _spies) = build(
            step.clone(),
            vec![("One", None), ("Two", None), ("Three", None)],
            false,
        );

        assert_eq!(step.peek(), 0, "starts on page 0");
        // The name carries the active page's title.
        assert_eq!(wizard_step_label(&h).as_deref(), Some("Step 1 of 3: One"));
        assert_only_active_visible(&h, 3, 0);

        let next = chrome_id(&h, "Next").expect("Next chrome button published to AT");
        let res = h.click(next);
        assert_eq!(
            res,
            EventResult::Handled,
            "the enabled Next button handles the routed MouseUp"
        );

        assert_eq!(
            step.peek(),
            1,
            "a real pointer click through dispatch advances current_step 0 -> 1"
        );
        assert_eq!(
            wizard_step_label(&h).as_deref(),
            // The name carries the active page's title.
            Some("Step 2 of 3: Two"),
            "the published a11y step label follows the advance"
        );
        assert_only_active_visible(&h, 3, 1);

        // A second click advances again; a third lands on the last page.
        let next = chrome_id(&h, "Next").expect("Next still published");
        let _ = h.click(next);
        assert_eq!(step.peek(), 2, "second click advances 1 -> 2 (last page)");
        // The name carries the active page's title.
        assert_eq!(wizard_step_label(&h).as_deref(), Some("Step 3 of 3: Three"));
        assert_only_active_visible(&h, 3, 2);
    });
}

// ════════════════════════════════════════════════════════════════════════
// 2 — Next by KEYBOARD (Tab-to-focus + Space, and + Enter) advances.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn next_button_keyboard_space_and_enter_advance_page() {
    // Space
    on_main(|| {
        let step = openapp_signals::Signal::new(0usize);
        let (mut h, _s) = build(
            step.clone(),
            vec![("One", None), ("Two", None), ("Three", None)],
            false,
        );
        let next = chrome_id(&h, "Next").expect("Next published");
        tab_to(&mut h, next);
        assert_eq!(h.focused_widget(), Some(next), "Next owns focus after Tab");
        let res = h.press_key(Key::Space);
        assert_eq!(
            res,
            EventResult::Handled,
            "Space on the focused Next button is handled"
        );
        assert_eq!(
            step.peek(),
            1,
            "Space activation advances 0 -> 1 via dispatch"
        );
        // The name carries the active page's title.
        assert_eq!(wizard_step_label(&h).as_deref(), Some("Step 2 of 3: Two"));
    });

    // Enter
    on_main(|| {
        let step = openapp_signals::Signal::new(0usize);
        let (mut h, _s) = build(
            step.clone(),
            vec![("One", None), ("Two", None), ("Three", None)],
            false,
        );
        let next = chrome_id(&h, "Next").expect("Next published");
        tab_to(&mut h, next);
        let res = h.press_key(Key::Enter);
        assert_eq!(
            res,
            EventResult::Handled,
            "Enter on the focused Next is handled"
        );
        assert_eq!(
            step.peek(),
            1,
            "Enter activation advances 0 -> 1 via dispatch"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
// 3 — Back by POINTER and by KEYBOARD returns the step (never validated).
// ════════════════════════════════════════════════════════════════════════
#[test]
fn back_button_pointer_and_keyboard_returns_page() {
    on_main(|| {
        let step = openapp_signals::Signal::new(0usize);
        let (mut h, _s) = build(
            step.clone(),
            vec![("One", None), ("Two", None), ("Three", None)],
            false,
        );

        // Advance to page 2 with two pointer Next clicks.
        let next = chrome_id(&h, "Next").unwrap();
        let _ = h.click(next);
        let next = chrome_id(&h, "Next").unwrap();
        let _ = h.click(next);
        assert_eq!(step.peek(), 2, "advanced to last page");

        // Back by pointer: 2 -> 1.
        let back = chrome_id(&h, "Back").expect("Back chrome button published");
        let res = h.click(back);
        assert_eq!(res, EventResult::Handled, "Back handles the routed MouseUp");
        assert_eq!(step.peek(), 1, "pointer Back returns 2 -> 1");
        // The name carries the active page's title.
        assert_eq!(wizard_step_label(&h).as_deref(), Some("Step 2 of 3: Two"));
        assert_only_active_visible(&h, 3, 1);

        // Back by keyboard: 1 -> 0.
        let back = chrome_id(&h, "Back").unwrap();
        tab_to(&mut h, back);
        let _ = h.press_key(Key::Space);
        assert_eq!(step.peek(), 0, "keyboard Back returns 1 -> 0");
        // The name carries the active page's title.
        assert_eq!(wizard_step_label(&h).as_deref(), Some("Step 1 of 3: One"));

        // Back on page 0 is a clamped no-op (never advances below 0).
        let back = chrome_id(&h, "Back").unwrap();
        let _ = h.click(back);
        assert_eq!(step.peek(), 0, "Back on page 0 clamps at 0");
    });
}

// ════════════════════════════════════════════════════════════════════════
// 4 — An INVALID active page makes Next inert AND marks the DISABLED pseudo-
//     state; flipping the validity signal true re-enables the live advance.
//     (AP#18: dropping `active_valid` from resolve_advance reddens the "did
//     not advance" assertion.)
// ════════════════════════════════════════════════════════════════════════
#[test]
fn invalid_page_next_is_inert_and_marks_disabled_pseudo_state() {
    on_main(|| {
        let valid = openapp_signals::Signal::new(false);
        let step = openapp_signals::Signal::new(0usize);
        let (mut h, _s) = build(
            step.clone(),
            vec![("One", Some(valid.clone())), ("Two", None)],
            false,
        );

        let next = chrome_id(&h, "Next").expect("Next published even when disabled");

        // The DISABLED pseudo-state bit is set on the primary (produced by the
        // runtime from the reactive `.disabled(derived(|| !valid))` input —
        // card w3-05).
        let disabled_bit = |h: &HeadlessHarness<WidgetApp>| -> bool {
            let rt = h.app().runtime(WindowId::MAIN).unwrap();
            rt.arena().pseudo_state_bits(next) & openapp_widget::pseudo::DISABLED != 0
        };
        assert!(
            disabled_bit(&h),
            "an invalid active page marks the Next button DISABLED"
        );

        // Disabled Next ignores activation; no ancestor consumes this release.
        let res = h.click(next);
        assert_eq!(res, EventResult::Ignored, "disabled Next ignores the click");
        assert_eq!(step.peek(), 0, "blocked Next leaves current_step at 0");
        assert_eq!(
            wizard_step_label(&h).as_deref(),
            // The name carries the active page's title.
            Some("Step 1 of 2: One"),
            "the a11y label does not move on a blocked advance"
        );
        assert_only_active_visible(&h, 2, 0);

        // Keyboard activation is equally inert: a disabled control is not
        // Tab-reachable (card w3-05), so Space cannot reach it.
        assert!(
            !h.tab_order().contains(&next),
            "a disabled Next is not in the tab ring"
        );
        let _ = h.press_key(Key::Space);
        assert_eq!(step.peek(), 0, "Space never activates a disabled Next");

        // Flip the page valid -> the SAME live Next now advances (proves the
        // gate is the validator, not a blanket block).
        valid.set(true);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(
            !disabled_bit(&h),
            "page now valid -> Next no longer DISABLED"
        );
        let next = chrome_id(&h, "Next").unwrap();
        assert!(
            h.tab_order().contains(&next),
            "a re-enabled Next rejoins the tab ring"
        );
        let res = h.click(next);
        assert_eq!(
            res,
            EventResult::Handled,
            "re-enabled Next handles the click"
        );
        assert_eq!(step.peek(), 1, "the now-valid page advances 0 -> 1");
    });
}

// ════════════════════════════════════════════════════════════════════════
// 5 — Finish on the LAST page fires finished() exactly once and does NOT
//     over-advance the step; a non-last advance does NOT fire finished().
//     (AP#18: dropping `has_next` reddens both halves.)
// ════════════════════════════════════════════════════════════════════════
#[test]
fn finish_on_last_page_fires_finished_and_does_not_over_advance() {
    on_main(|| {
        let step = openapp_signals::Signal::new(0usize);
        let (mut h, spies) = build(step.clone(), vec![("One", None), ("Two", None)], false);

        // Advance off page 0 -> the finished() one-shot must NOT fire here.
        let next = chrome_id(&h, "Next").unwrap();
        let _ = h.click(next);
        assert_eq!(step.peek(), 1, "advanced to the last page (index 1)");
        assert_eq!(
            spies.finished(),
            0,
            "a non-last Next advance must NOT fire finished()"
        );

        // On the LAST page the primary reads and is announced "Finish" (w5-155:
        // the label follows the step).
        let next = chrome_id(&h, "Finish").expect("primary published as Finish on the last page");
        let res = h.click(next);
        assert_eq!(
            res,
            EventResult::Handled,
            "the enabled Finish handles the click"
        );
        assert_eq!(
            step.peek(),
            1,
            "Finish must NOT over-advance the step past the last index"
        );
        assert_eq!(
            spies.finished(),
            1,
            "clicking Finish on the valid last page fires finished() exactly once"
        );

        // Clicking again fires it again (one-shot per click) but still never
        // over-advances. (w5-155: the last page's primary is "Finish"; was "Next".)
        let next = chrome_id(&h, "Finish").unwrap();
        let _ = h.click(next);
        assert_eq!(step.peek(), 1, "still clamped at the last index");
        assert_eq!(
            spies.finished(),
            2,
            "a second Finish click fires finished() again"
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
// 6 — Cancel fires cancelled() by pointer and by keyboard; the button is only
//     rendered when cancelled() is observed.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn cancel_button_fires_cancelled_by_pointer_and_keyboard() {
    on_main(|| {
        let step = openapp_signals::Signal::new(0usize);
        let (mut h, spies) = build(
            step.clone(),
            vec![("One", None), ("Two", None)],
            true, // observe cancelled() -> Cancel button rendered
        );

        let cancel = chrome_id(&h, "Cancel").expect("Cancel rendered when cancelled() observed");
        let res = h.click(cancel);
        assert_eq!(
            res,
            EventResult::Handled,
            "Cancel handles the routed MouseUp"
        );
        assert_eq!(
            spies.cancelled(),
            1,
            "pointer Cancel fires cancelled() once"
        );
        assert_eq!(step.peek(), 0, "Cancel does not move the step");

        // Keyboard Cancel fires it again.
        let cancel = chrome_id(&h, "Cancel").unwrap();
        tab_to(&mut h, cancel);
        let _ = h.press_key(Key::Space);
        assert_eq!(
            spies.cancelled(),
            2,
            "keyboard Cancel fires cancelled() again"
        );
    });
}

#[test]
fn cancel_button_absent_when_unobserved() {
    on_main(|| {
        let step = openapp_signals::Signal::new(0usize);
        let (h, _s) = build(
            step.clone(),
            vec![("One", None), ("Two", None)],
            false, // do NOT observe cancelled()
        );
        assert!(
            chrome_id(&h, "Cancel").is_none(),
            "no Cancel chrome button is published when cancelled() is never observed"
        );
        // Back + Next still present.
        assert!(chrome_id(&h, "Back").is_some(), "Back present");
        assert!(chrome_id(&h, "Next").is_some(), "Next present");
    });
}
