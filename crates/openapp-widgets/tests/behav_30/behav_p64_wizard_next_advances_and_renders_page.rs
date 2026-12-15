//! INTENTIONAL RED — EXPECTED TO FAIL until phase6.4-ProAppStructural
//! p64-07-wizard-foundation.
//!
//! # What this pins (band-aid-immune, BEHAVIORAL — real Signal value + real
//!   committed WidgetBounds rects + real MockPainter fill_rect op-stream)
//!
//! WIDGETS.md specifies a `Wizard` multi-step container: a set of ordered
//! pages, exactly ONE visible at a time (driven by a caller-owned
//! `current_step: Signal<usize>`), with Back / Next / Finish chrome buttons.
//! Advancing (Next) must move to the next page; Back must move to the prior
//! one. This witness drives the GENUINE production connected-tree solve +
//! paint walk — NEVER a return-value / trace / `NextWake` proxy — and asserts
//! BOTH halves of the contract on REAL runtime state:
//!
//! ## Observable A — ADVANCE (Next)
//!
//! 1. **Initial frame** (`current_step == 0`): the production `Runtime::tick`
//!    paint walk (`paint_subtree`, runtime.rs:10761-10787, which walks
//!    `widget.children()` painting each at `bounds.get(id)`) records
//!    `PAGE0_FILL` inside the content region and does NOT record `PAGE1_FILL`
//!    anywhere on-screen. (Page 1 is placed at a degenerate / off-screen zero
//!    rect by `Wizard::structural_placement`, so even if its body paints, no
//!    visible ink lands in the content region.)
//! 2. **After advance**: firing the Wizard's `__advance_for_test()` cfg-test
//!    backdoor (which runs the SAME validated-advance the Next button's
//!    `on_click` runs — mirroring `DisclosureGroup::__toggle_for_test`,
//!    disclosure_group.rs:323) + re-layout + re-tick →
//!      - the caller's `current_step` Signal now reads `1` (read back as a
//!        REAL signal value, NOT a return value);
//!      - `PAGE1_FILL` is now recorded in the content region;
//!      - PAGE 0's COMMITTED `WidgetBounds` rect (read from
//!        `bounds_for_test_support()`) is degenerate / off-screen (zero area
//!        or pushed outside the content box) — the active-page selection is
//!        driven by `structural_placement` reading `current_step.get()`, not a
//!        reactive-swap node (the react-gap P0 fence: a `dynamic`/`show`/
//!        `for_each` swap is DEAD on the real prod mount path).
//!
//! ## Observable B — BACK (symmetric)
//!
//! From `current_step == 1`, firing the Wizard's `__back_for_test()` backdoor
//! (the same step-decrement the Back button's `on_click` runs) + re-layout +
//! re-tick → `current_step` reads `0` AND `PAGE0_FILL` is again the page
//! painted in the content region while PAGE 1's committed bounds is
//! degenerate / off-screen.
//!
//! # Why these are band-aid-immune (a real Signal / rect / ordered op-stream)
//!
//! - The step value is the caller's `Signal<usize>` read back via
//!   `peek()`/`get()` — the very signal `structural_placement` reads to choose
//!   the active page. A `Wizard` that advances by some private counter but
//!   never writes the public step signal re-REDs the `current_step == 1` arm.
//! - The painted page is identified by each page's DISTINCT opaque solid fill
//!   in the recorded `MockPainter` op-stream (geometry-independent), captured
//!   AFTER the production `Runtime::tick` paint walk. A `Wizard` that paints
//!   ALL pages overlapping (no active-page selection) re-REDs the "PAGE1 not
//!   painted in the content region on the initial frame" arm.
//! - The off-screen inactive page is the runtime's COMMITTED `WidgetBounds`
//!   rect — the same sidecar hit-test + paint read. A `structural_placement`
//!   that does NOT collapse the inactive page to a degenerate / off-screen
//!   rect re-REDs the "PAGE0 committed bounds degenerate after advance" arm.
//!
//! ## Why RED today (the gap, re-derived on b6253acc)
//!
//! There is NO `Wizard` / `WizardPage` / `wizard(...)` anywhere under
//! `crates/openapp-widgets/src` (`grep -rn 'Wizard\|WizardPage\|fn wizard'
//! crates/openapp-widgets/src` is empty), and nothing is re-exported from
//! `crates/openapp-widgets/src/lib.rs` (Stack export is at lib.rs:335) nor the
//! umbrella `crates/openapp/src/lib.rs` (top-level pub-use ~:703, `pub mod
//! prelude` ~:1409). So `use openapp_widgets::{wizard, Wizard, WizardPage};`
//! does NOT COMPILE — a RED for the right reason: the production API surface
//! is absent. Once p64-07 adds the `Wizard` struct + `wizard()` free fn +
//! `WizardPage` + the `register_children` / `children` /
//! `taffy_style_contribution` / `structural_placement` (reading
//! `current_step.get()`) seams + the `__advance_for_test` / `__back_for_test`
//! backdoors, this compiles and both observables pass.
//!
//! ## Greens on
//!
//! phase6.4-ProAppStructural p64-07-wizard-foundation:
//!   * NEW `crates/openapp-widgets/src/wizard.rs` defining `pub struct Wizard`
//!     + `pub struct WizardPage` + free fn `wizard(current_step:
//!     Signal<usize>)`;
//!   * `Wizard::register_children` (the form_dialog.rs:1016 / stack.rs:255
//!     idiom) drains the inline pages + the Back/Next/Finish Buttons into the
//!     arena via `arena.insert_dyn`, recording `page_ids` + button ids;
//!   * `Wizard::children` (stack.rs:177 idiom) yields all page ids + button
//!     ids so `paint_subtree` reaches them;
//!   * `Wizard::taffy_style_contribution` → own-size-only
//!     `StructuralContainer { own_size: None, children: [] }` (stack.rs:193);
//!   * `Wizard::structural_placement` reads `current_step.get()` (registering
//!     the `(wizard, current_step, LayoutAffecting)` reactive edge — the
//!     DisclosureGroup Fix-A mechanism, disclosure_group.rs:963) and places
//!     ONLY page[current] at the content rect, every inactive page at a
//!     degenerate / off-screen zero rect, and the chrome Buttons in a footer
//!     band;
//!   * the `__advance_for_test` / `__back_for_test` cfg-test backdoors (the
//!     `DisclosureGroup::__toggle_for_test` idiom, disclosure_group.rs:323),
//!     running the same validated step mutation the Next / Back `on_click`
//!     closures run;
//!   * `mod wizard;` + `pub use wizard::{wizard, Wizard, WizardPage};` in
//!     `crates/openapp-widgets/src/lib.rs`, AND re-export from BOTH the
//!     top-level umbrella pub-use block (~crates/openapp/src/lib.rs:703) AND
//!     the `pub mod prelude` block body (~crates/openapp/src/lib.rs:1409).
//!
//! ## AP#18 revert-replay (verified by the execution maker)
//!
//! - Revert the `current_step.get()`-driven active-page selection in
//!   `Wizard::structural_placement` (place every page at the content rect, or
//!   place page[0] always) → after advance `PAGE1_FILL` is no longer painted
//!   in the content region while page 0's bounds is no longer degenerate →
//!   Observable A re-REDs.
//! - Revert the `current_step.set(n + 1)` write in `__advance_for_test` (mutate
//!   a private counter instead) → the caller's `current_step` Signal stays `0`
//!   → the `current_step == 1` arm re-REDs.
//!
//! GREEN ⇔ Next advances the public step signal AND repaints page[current] in
//! the content region while collapsing the inactive page off-screen; Back is
//! symmetric.
//!
//! DO NOT delete, #[ignore], or weaken this test. Registry:
//! docs/build/phase6.4-ProAppStructural/INDEX.md.
//!
//! Run (single named target only — never the whole-crate suite, which carries
//! an intentional RED-spec backlog):
//!
//! ```text
//! export CARGO_TARGET_DIR=/tmp/p64-target
//! cargo test -p openapp-widgets --test behav_p64_wizard_next_advances_and_renders_page
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};

// GREENFIELD: `wizard` / `Wizard` / `WizardPage` do not exist yet. This `use`
// is the compile-RED gap — it greens when p64-07 adds the widget + the
// `openapp-widgets` re-export. (The umbrella re-export — the OTHER public
// surface site this card must wire — is pinned by the source-presence guard
// `umbrella_wizard_reexport_is_present` below, so a widgets-only add cannot
// false-green the full public-surface contract.)
use openapp_widgets::{wizard, Wizard, WizardPage};

// ── `on_main` single-worker serializer (canonical crate template, mirrors
//    behav_p61_stack_overlap_and_paint_order.rs). The `openapp-signals`
//    runtime is main-thread-pinned (`assert_main_thread`); a single-worker
//    serializer runs every test body on ONE worker thread so the
//    thread-affinity flake (task_7cb0d392) cannot fire. ────────────────────

use openapp_widgets_testkit::on_main;

// ── A FIXED-size colored leaf — one Wizard page body. Declares its intrinsic
//    size as a `TaffyStyleContribution::IntrinsicLeaf` (so the own-size-only
//    Wizard lets it solve its intrinsic size IN-FLOW before the post-solve
//    structural-placement pass re-stamps it `Absolute`), and paints a single
//    opaque `fill_rect` body in its marker color so the recorded paint stream
//    carries a distinguishable per-page "body" entry. (Same shape as the
//    `FixedLeaf` in behav_p61_stack_overlap_and_paint_order.rs.) ────────────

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
const PAGE2_FILL: u32 = 0x00_00_FF_FF; // opaque blue  — page 2 (third distinguishable page)

// ── Fixed Wizard box (the viewport the root Wizard fills via the root →
//    viewport size-unpin rule). Tall enough that the footer button band does
//    NOT overlap the page content region. ───────────────────────────────────
const BOX: Size = Size {
    width: 200.0,
    height: 200.0,
};
// Each page body is a 60×60 leaf — small enough to sit inside the content
// region of the 200×200 box and distinct from the box.
const PAGE_SIZE: Size = Size {
    width: 60.0,
    height: 60.0,
};

/// The content region the ACTIVE page is placed within — the upper band of
/// the box, above the footer button band. A page-body fill is "in the content
/// region" iff its recorded `fill_rect` overlaps this rect with non-zero area.
/// (Generous: the exact content/footer split is the maker's to choose; this
/// only needs to exclude a degenerate/off-screen inactive page, which lands
/// at a zero rect or outside the box entirely.)
fn content_region() -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: BOX.width,
            height: BOX.height,
        },
    }
}

/// A recorded `fill_rect` of color `want` overlaps `region` with non-zero
/// area — i.e. that page's body paints VISIBLE ink in the content region.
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

/// The Send-safe observation bundle a wizard drive returns. (`Signal<usize>`
/// is `!Send` — it must never cross the `on_main` worker boundary — so we read
/// the step value to a plain `usize` and return only Send primitives.)
struct WizardObservation {
    /// Recorded paint-op stream of the INITIAL frame (before the mutation).
    initial_calls: Vec<PaintCall>,
    /// Recorded paint-op stream AFTER the mutation + re-layout + re-tick.
    after_calls: Vec<PaintCall>,
    /// The caller-owned `current_step` Signal value read back AFTER the
    /// mutation — a REAL signal value (`.peek()`), not a return proxy.
    step_after: usize,
    /// Committed `WidgetBounds` rects of the first `page_count` children
    /// (the page bodies), in `children()` declaration order, read AFTER the
    /// mutation.
    page_rects: Vec<Rect>,
}

/// Build a `current_step` Signal + a `Wizard` (closing over that signal), mount
/// the wizard as the connected-tree ROOT, drive the production
/// `Runtime::layout` + `Runtime::tick` paint walk, fire `mutate` on the live
/// root wizard, then re-layout + re-tick. Returns a Send-safe
/// [`WizardObservation`].
///
/// EVERYTHING touching the `!Send` `Signal` stays inside this one closure
/// (called from a single `on_main`); only Send primitives leave.
///
/// `build` receives the freshly-created `current_step` Signal so the wizard +
/// page bodies can capture it. `mutate` fires `__advance_for_test()` /
/// `__back_for_test()` on the live root `Wizard` (downcast from the arena).
fn drive_wizard<M: FnOnce(&Wizard)>(
    initial_step: usize,
    page_count: usize,
    raw_window: u64,
    build: impl FnOnce(Signal<usize>) -> Wizard,
    mutate: M,
) -> WizardObservation {
    let scope = SignalScope::new();
    scope.run(|| {
        let current_step: Signal<usize> = Signal::new(initial_step);
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(raw_window).unwrap()));
        let w = runtime.scope_run(|| build(current_step.clone()));
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(w));
        runtime.set_root(root_id);

        // Initial production solve + a couple of paint frames so first-frame
        // registration side-effects settle and the whole tree paints. Capture
        // the INITIAL op-stream (pre-mutation).
        runtime.layout(BOX);
        let mut initial_painter = MockPainter::default();
        for _ in 0..2 {
            runtime.tick(&[], BOX, &mut initial_painter);
        }
        let initial_calls = initial_painter.calls.clone();

        // Fire the production mutation on the live root Wizard.
        {
            let arena_ref = runtime.arena();
            let root = arena_ref
                .get(root_id)
                .expect("wizard root present in arena");
            // Canonical live-widget downcast: the `Widget: Any` supertrait
            // upcast `(&dyn Widget) as &dyn Any` (widget.rs:1547), the same
            // form the toolbar/sidebar/disclosure post-mount tests use.
            let wiz = (root as &dyn ::std::any::Any)
                .downcast_ref::<Wizard>()
                .expect("root widget is a Wizard");
            mutate(wiz);
        }

        // Re-solve + re-paint after the mutation — the active-page swap is
        // driven purely by `structural_placement` reading the step Signal
        // (the self-managing RadioGroup/DisclosureGroup idiom), so a fresh
        // layout + tick re-selects the new active page.
        runtime.layout(BOX);
        let mut painter = MockPainter::default();
        for _ in 0..2 {
            runtime.tick(&[], BOX, &mut painter);
        }
        let after_calls = painter.calls.clone();

        // Read the PUBLIC step Signal back — a real signal value (`.peek()`).
        let step_after = current_step.peek();

        // Collect the committed page rects (by `children()` order, which is
        // page_ids-first per the Stack/FormDialog children idiom). We read the
        // FIRST `page_count` child ids as the page bodies.
        let mut child_ids: Vec<WidgetId> = Vec::new();
        runtime
            .arena()
            .get(root_id)
            .expect("wizard root present")
            .children(&mut child_ids);
        let bounds = runtime.bounds_for_test_support();
        let page_rects = child_ids
            .iter()
            .take(page_count)
            .map(|id| bounds.get(*id).unwrap_or_default())
            .collect::<Vec<_>>();

        WizardObservation {
            initial_calls,
            after_calls,
            step_after,
            page_rects,
        }
    })
}

/// A committed rect is "degenerate / off-screen" — the inactive-page contract:
/// zero (or near-zero) area, OR placed entirely outside the content box.
fn is_degenerate_or_offscreen(r: Rect, box_size: Size) -> bool {
    let zero_area = r.size.width.abs() < 0.5 || r.size.height.abs() < 0.5;
    let off_box = r.origin.x >= box_size.width
        || r.origin.y >= box_size.height
        || (r.origin.x + r.size.width) <= 0.0
        || (r.origin.y + r.size.height) <= 0.0;
    zero_area || off_box
}

/// Observable A — ADVANCE. Initial frame paints page 0 (not page 1) in the
/// content region; after `__advance_for_test()`, the public step Signal reads
/// 1, page 1 is painted, and page 0's committed bounds is degenerate /
/// off-screen.
#[test]
fn wizard_next_advances_step_signal_and_repaints_active_page() {
    // Everything touching the `!Send` `Signal` stays inside ONE `on_main`
    // closure; only the Send `WizardObservation` leaves the worker boundary.
    let obs = on_main(|| {
        drive_wizard(
            0, // initial current_step
            2, // page_count
            641,
            |current_step| {
                wizard(current_step)
                    .page(WizardPage::new(
                        "Step 1",
                        FixedLeaf::new(PAGE_SIZE.width, PAGE_SIZE.height, PAGE0_FILL),
                    ))
                    .page(WizardPage::new(
                        "Step 2",
                        FixedLeaf::new(PAGE_SIZE.width, PAGE_SIZE.height, PAGE1_FILL),
                    ))
            },
            |wiz| {
                // Run the SAME validated-advance the Next button's on_click
                // runs (the DisclosureGroup::__toggle_for_test idiom).
                wiz.__advance_for_test();
            },
        )
    });

    // ── Initial frame: page 0 painted, page 1 NOT in the content region ──
    assert!(
        fill_paints_in_region(&obs.initial_calls, PAGE0_FILL, content_region()),
        "p64-07 (Observable A, initial frame): page 0's body fill \
         ({PAGE0_FILL:#010x}) must be painted in the content region on the \
         initial frame (current_step == 0). Calls: {:?}",
        obs.initial_calls
    );
    assert!(
        !fill_paints_in_region(&obs.initial_calls, PAGE1_FILL, content_region()),
        "p64-07 (Observable A, initial frame): page 1's body fill \
         ({PAGE1_FILL:#010x}) must NOT be painted in the content region while \
         current_step == 0 — only the ACTIVE page renders there. A Wizard \
         that paints every page overlapping (no active-page selection in \
         structural_placement) re-REDs this. Calls: {:?}",
        obs.initial_calls
    );

    // ── After advance: the PUBLIC step Signal advanced to 1 (real value). ──
    assert_eq!(
        obs.step_after, 1,
        "p64-07 (Observable A): after __advance_for_test() the caller-owned \
         current_step Signal must read 1 (real signal value, not a return \
         proxy), got {}. A Wizard advancing a PRIVATE counter without writing \
         the public step signal re-REDs this.",
        obs.step_after
    );

    // Page 1 is now painted in the content region.
    assert!(
        fill_paints_in_region(&obs.after_calls, PAGE1_FILL, content_region()),
        "p64-07 (Observable A): after advance, page 1's body fill \
         ({PAGE1_FILL:#010x}) must be painted in the content region \
         (current_step == 1). Calls: {:?}",
        obs.after_calls
    );

    // Page 0's committed bounds is degenerate / off-screen.
    assert_eq!(obs.page_rects.len(), 2, "expected 2 committed page rects");
    assert!(
        is_degenerate_or_offscreen(obs.page_rects[0], BOX),
        "p64-07 (Observable A): after advance, the INACTIVE page 0's committed \
         WidgetBounds rect must be degenerate / off-screen (zero area or \
         outside the content box), got {:?}. A structural_placement that does \
         NOT collapse the inactive page off-screen re-REDs this.",
        obs.page_rects[0]
    );
}

/// Observable B — BACK (symmetric). From current_step == 1, firing
/// `__back_for_test()` returns to page 0: the public step Signal reads 0, page
/// 0 is painted in the content region, and page 1's committed bounds is
/// degenerate / off-screen.
#[test]
fn wizard_back_returns_step_signal_and_repaints_prior_page() {
    let obs = on_main(|| {
        drive_wizard(
            1, // initial current_step
            3, // page_count
            643,
            |current_step| {
                wizard(current_step)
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
                        FixedLeaf::new(PAGE_SIZE.width, PAGE_SIZE.height, PAGE2_FILL),
                    ))
            },
            |wiz| {
                // Run the SAME step-decrement the Back button's on_click runs.
                wiz.__back_for_test();
            },
        )
    });

    assert_eq!(
        obs.step_after, 0,
        "p64-07 (Observable B): after __back_for_test() from step 1 the \
         caller-owned current_step Signal must read 0 (real signal value), got \
         {}.",
        obs.step_after
    );

    assert!(
        fill_paints_in_region(&obs.after_calls, PAGE0_FILL, content_region()),
        "p64-07 (Observable B): after Back, page 0's body fill \
         ({PAGE0_FILL:#010x}) must be painted in the content region \
         (current_step == 0). Calls: {:?}",
        obs.after_calls
    );
    assert!(
        !fill_paints_in_region(&obs.after_calls, PAGE1_FILL, content_region()),
        "p64-07 (Observable B): after Back to step 0, page 1's body fill \
         ({PAGE1_FILL:#010x}) must NOT be painted in the content region. \
         Calls: {:?}",
        obs.after_calls
    );

    // Page 1 (the now-inactive prior page) is off-screen.
    assert_eq!(obs.page_rects.len(), 3, "expected 3 committed page rects");
    assert!(
        is_degenerate_or_offscreen(obs.page_rects[1], BOX),
        "p64-07 (Observable B): after Back, the now-INACTIVE page 1's \
         committed WidgetBounds rect must be degenerate / off-screen, got {:?}.",
        obs.page_rects[1]
    );
}

// ── PUBLIC-SURFACE source-presence guard (the SECOND re-export site). ───────
//
// The `use openapp_widgets::{wizard, Wizard, WizardPage};` at the top pins the
// `openapp-widgets`-level re-export (lib.rs:335 idiom). But a new-widget
// public-surface contract requires the umbrella `openapp` crate to re-export
// the family too — from BOTH the top-level pub-use block AND the `pub mod
// prelude` block body (the DISTINCT prelude site — a top-level-only add must
// NOT false-green the prelude requirement). The umbrella is a separate crate
// this test does not depend on, so we pin its source presence directly (the
// AP#15 source-presence idiom for a cross-crate re-export). Comment-stripped
// so a mention in a `//`-comment cannot false-green; the prelude body is
// extracted by brace-matching from the `pub mod prelude {` opener so a
// top-level `pub use ...Wizard...` outside the prelude cannot satisfy the
// prelude arm.
#[test]
fn umbrella_wizard_reexport_is_present_top_level_and_prelude() {
    let src = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../openapp/src/lib.rs"
    ))
    .expect("read crates/openapp/src/lib.rs");

    // Strip `//` line comments and `/* */` block comments so a mention inside
    // a comment cannot false-green the guard.
    let code = strip_comments(&src);

    // (1) Top-level umbrella re-export: `Wizard` named in a `pub use
    //     openapp_widgets::{ ... }` block (the ~:703 site).
    let top_level_has_wizard =
        code.match_indices("pub use openapp_widgets::{")
            .any(|(start, _)| {
                // Read to the closing brace of THIS pub-use block.
                let rest = &code[start..];
                rest.find('}')
                    .map(|end| rest[..end].contains("Wizard"))
                    .unwrap_or(false)
            });
    assert!(
        top_level_has_wizard,
        "p64-07 PUBLIC SURFACE (top-level): the umbrella crate \
         (crates/openapp/src/lib.rs ~:703) must re-export `Wizard` from a \
         `pub use openapp_widgets::{{ ... }}` block. Today no such re-export \
         exists (greenfield) — this is the umbrella top-level gap."
    );

    // (2) Prelude re-export: `Wizard` named INSIDE the `pub mod prelude {`
    //     block body (the ~:1409 site) — extracted by brace matching so a
    //     top-level-only add cannot false-green this arm.
    let prelude_body = extract_brace_block(&code, "pub mod prelude")
        .expect("crates/openapp/src/lib.rs must contain a `pub mod prelude { ... }` block");
    assert!(
        prelude_body.contains("Wizard"),
        "p64-07 PUBLIC SURFACE (prelude): the umbrella `pub mod prelude` block \
         body (crates/openapp/src/lib.rs ~:1409) must re-export `Wizard` so \
         `use openapp::prelude::*;` reaches it. Today it does not (greenfield) \
         — and a top-level-only re-export must NOT satisfy this prelude arm."
    );
}

/// Strip `//` line comments and `/* ... */` block comments (non-nested,
/// sufficient for this guard) so a symbol mention inside a comment cannot
/// false-green the source-presence assertions.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Extract the `{ ... }` body that follows the first occurrence of `header`
/// in `code`, by matching balanced braces. Returns the inner body (excluding
/// the outermost braces). `None` if `header` or a balanced block is absent.
fn extract_brace_block(code: &str, header: &str) -> Option<String> {
    let h = code.find(header)?;
    // Find the first '{' after the header.
    let brace_start = code[h..].find('{')? + h;
    let mut depth = 0usize;
    let body_bytes = code.as_bytes();
    let mut i = brace_start;
    let mut body_open = brace_start + 1;
    while i < body_bytes.len() {
        match body_bytes[i] {
            b'{' => {
                depth += 1;
                if depth == 1 {
                    body_open = i + 1;
                }
            }
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(code[body_open..i].to_string());
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}
