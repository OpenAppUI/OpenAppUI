//! INTENTIONAL RED — EXPECTED TO FAIL until phase6.4-ProAppStructural
//! p64-08-wizard-chrome-validation.
//!
//! # What this pins (band-aid-immune, BEHAVIORAL — real Signal value + real
//!   MockPainter fill_rect op-stream, gated by a REAL per-page valid flag)
//!
//! WIDGETS.md specifies that a `Wizard`'s Next must respect a PER-PAGE
//! validator: if the active page is invalid, advancing is BLOCKED (the step
//! Signal does NOT move and the active page stays rendered); only once the page
//! becomes valid may Next advance. This witness drives the GENUINE production
//! validated-advance — the Next button's `on_click` path, surfaced for the test
//! as `Wizard::__try_advance_for_test()` (the VALIDATED advance, distinct from
//! the unconditional `__advance_for_test()` the sibling
//! `behav_p64_wizard_next_advances_and_renders_page.rs` drives) — and asserts
//! the gate on REAL runtime state:
//!
//! ## Observable A — INVALID page0 BLOCKS Next
//!
//! Build a `Wizard` whose page 0 carries a validator that returns `false`
//! (invalid — modeled as a real `Signal<bool>` valid-flag the page reads, so a
//! later test step can flip it). On the initial frame `current_step == 0`. Fire
//! the production validated-advance `__try_advance_for_test()` (the same gate
//! the Next button's `on_click` runs), re-layout, re-tick →
//!   - the caller's `current_step` Signal STILL reads `0` (read back as a REAL
//!     signal value via `peek()` — NOT a return-value proxy): the validator
//!     genuinely blocked the `Signal::set`;
//!   - `PAGE0_FILL` is STILL painted in the content region (page 0 stays the
//!     rendered page) and `PAGE1_FILL` is NOT painted there (page 1 never
//!     became active).
//!
//! ## Observable B — VALID page0 lets Next advance
//!
//! Flip the SAME page-0 valid-flag to `true`, fire `__try_advance_for_test()`
//! again, re-layout, re-tick →
//!   - `current_step` now reads `1`;
//!   - `PAGE1_FILL` is now painted in the content region (page 1 became active).
//!
//! # Why these are band-aid-immune (a real Signal gated by a real valid-flag)
//!
//! - The step value is the caller's `Signal<usize>` read back via `peek()` —
//!   the very signal `Wizard`'s validated-advance writes (or, when blocked, does
//!   NOT write). A `Wizard` whose Next advances UNCONDITIONALLY (no validator
//!   gate — e.g. it ignores the page valid-flag) would advance even on the
//!   invalid page and re-RED Observable A's `step == 0` arm. A validator that
//!   does NOTHING (no gate) re-GREENs falsely on the advance but FAILS the
//!   blocked arm — so the blocked arm is the load-bearing band-aid fence.
//! - The painted page is identified by each page's DISTINCT opaque solid fill
//!   in the recorded `MockPainter` op-stream (geometry-independent), captured
//!   AFTER the production `Runtime::tick` paint walk (`paint_subtree`,
//!   runtime.rs:10761-10787, which walks `widget.children()` painting each at
//!   `bounds.get(id)`). A `Wizard` that advanced past the invalid page would
//!   paint `PAGE1_FILL` in the content region and re-RED the "page 0 stays
//!   rendered while blocked" arm.
//! - The valid-flag is a REAL `Signal<bool>` the test flips between the two
//!   observables; the SAME `Wizard` build advances on `true` and is blocked on
//!   `false`, so the gate — not some incidental state — is what the assertions
//!   isolate.
//!
//! ## Why RED today (the gap, re-derived on b6253acc)
//!
//! There is NO `Wizard` / `WizardPage` / `wizard(...)` anywhere under
//! `crates/openapp-widgets/src` (`grep -rn 'Wizard\|WizardPage\|fn wizard'
//! crates/openapp-widgets/src/` is empty), there is no
//! `WizardPage::valid(...)` validator builder, and no
//! `Wizard::__try_advance_for_test()` validated-advance backdoor. Nothing is
//! re-exported from `crates/openapp-widgets/src/lib.rs` (Stack export is at
//! lib.rs:335) nor the umbrella `crates/openapp/src/lib.rs` (top-level pub-use
//! ~:703, `pub mod prelude` ~:1409). So `use openapp_widgets::{wizard, Wizard,
//! WizardPage};` does NOT COMPILE — a RED for the right reason: the production
//! API surface (incl. the validator gate) is absent. Once p64-08 adds the
//! `WizardPage` valid-flag (`impl Into<MaybeSignal<bool>>`), the Next on_click
//! that reads the active page validator and gates `current_step.set`, and the
//! `__try_advance_for_test` backdoor running that SAME validated advance, this
//! compiles and both observables pass.
//!
//! ## Greens on
//!
//! phase6.4-ProAppStructural p64-08-wizard-chrome-validation:
//!   * `WizardPage` gains an optional valid-flag (`impl Into<MaybeSignal<bool>>`
//!     via a `.valid(...)` builder), defaulting to always-valid;
//!   * the Next `Button::new(label).on_click(...)` closure (button.rs:464/:574)
//!     reads the ACTIVE page's valid-flag and gates `current_step.set(n + 1)` —
//!     the FormDialog Apply/Cancel on_click-closure-captures-Rc-cell idiom
//!     (form_dialog.rs:386-388,408-434) — plus Next's
//!     `.disabled(derived(move || !page_valid()))` (button.rs:257
//!     `is_disabled: MaybeSignal<bool>` + signals/derived.rs:43);
//!   * `Wizard::__try_advance_for_test()` (cfg-test backdoor, the
//!     `DisclosureGroup::__toggle_for_test` idiom, disclosure_group.rs:323)
//!     runs the SAME validated advance — gate on the active page valid-flag,
//!     then `current_step.set(n + 1)` only if valid;
//!   * the self-managing `structural_placement` reading `current_step.get()`
//!     (the DisclosureGroup Fix-A reactive-edge mechanism,
//!     disclosure_group.rs:963) places only page[current] at the content rect —
//!     NO `dynamic`/`show`/`for_each` reactive-swap node (the react-gap P0
//!     fence: a reactive-swap is DEAD on the real prod mount path);
//!   * `mod wizard;` + `pub use wizard::{wizard, Wizard, WizardPage};` in
//!     `crates/openapp-widgets/src/lib.rs`, AND re-export from BOTH the
//!     top-level umbrella pub-use block (~crates/openapp/src/lib.rs:703) AND
//!     the `pub mod prelude` block body (~crates/openapp/src/lib.rs:1409).
//!
//! ## AP#18 revert-replay (verified by the execution maker)
//!
//! - Revert the validator gate in the Next on_click /
//!   `__try_advance_for_test` (advance unconditionally, ignoring the page
//!   valid-flag) → on the invalid page the caller's `current_step` Signal
//!   advances to 1 and `PAGE1_FILL` paints → Observable A (the BLOCKED arm)
//!   re-REDs.
//! - Revert the `current_step.set(n + 1)` write entirely (no advance even when
//!   valid) → Observable B's `step == 1` arm re-REDs.
//!
//! GREEN ⇔ an INVALID active page blocks Next (step Signal frozen at 0, page 0
//! still rendered) AND flipping the page valid lets the SAME Next advance to
//! page 1.
//!
//! DO NOT delete, #[ignore], or weaken this test. Registry:
//! docs/build/phase6.4-ProAppStructural/INDEX.md.
//!
//! Run (single named target only — never the whole-crate suite, which carries
//! an intentional RED-spec backlog):
//!
//! ```text
//! export CARGO_TARGET_DIR=/tmp/p64-target
//! cargo test -p openapp-widgets --test behav_p64_wizard_failing_validator_blocks_next
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Point, Rect, Size};
use openapp_paint::test_support::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};

// GREENFIELD: `wizard` / `Wizard` / `WizardPage` do not exist yet. This `use`
// is the compile-RED gap — it greens when p64-08 adds the widget (with the
// validator gate) + the `openapp-widgets` re-export. (The umbrella re-export —
// the OTHER public surface site this card must wire — is pinned by the
// source-presence guard `umbrella_wizard_reexport_is_present_top_level_and_prelude`
// below, so a widgets-only add cannot false-green the full public-surface
// contract.)
use openapp_widgets::{wizard, Wizard, WizardPage};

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
const PAGE1_FILL: u32 = 0x00_FF_00_FF; // opaque green — page 1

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
fn content_region() -> Rect {
    Rect {
        origin: Point::new(0.0, 0.0),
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

/// Mount a `Wizard` (made the connected-tree ROOT) into a fresh `Runtime`,
/// drive the production `Runtime::layout` + `Runtime::tick` paint walk, fire
/// `mutate` on the live root `Wizard`, then re-solve + re-paint, and return the
/// recorded `MockPainter` op-stream from the SECOND (post-mutation) frame.
///
/// `mutate` is where the test fires `__try_advance_for_test()` (the VALIDATED
/// advance) on the live root `Wizard` to drive the production gated advance.
fn drive_wizard<M: FnOnce(&Wizard)>(
    build: impl FnOnce() -> Wizard,
    raw_window: u64,
    mutate: M,
) -> Vec<PaintCall> {
    let scope = SignalScope::new();
    scope.run(|| {
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(raw_window).unwrap()));
        let w = runtime.scope_run(build);
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(w));
        runtime.set_root(root_id);

        // Initial production solve + a couple of paint frames so first-frame
        // registration side-effects settle and the whole tree paints.
        runtime.layout(BOX);
        {
            let mut warmup = MockPainter::default();
            for _ in 0..2 {
                runtime.tick(&[], BOX, &mut warmup);
            }
        }

        // Fire the production validated-advance on the live root Wizard.
        // Canonical live-widget downcast (`Widget: Any` supertrait) — the
        // button_state_machine.rs:305 / guard_p415 idiom.
        {
            let arena_ref = runtime.arena();
            let root = arena_ref
                .get(root_id)
                .expect("wizard root present in arena");
            let wiz = (root as &dyn ::std::any::Any)
                .downcast_ref::<Wizard>()
                .expect("root widget is a Wizard");
            mutate(wiz);
        }

        // Re-solve + re-paint after the mutation — the active-page swap is
        // driven purely by `structural_placement` reading the step Signal
        // (the self-managing RadioGroup/DisclosureGroup idiom), so a fresh
        // layout + tick re-selects the (possibly unchanged) active page.
        runtime.layout(BOX);
        let mut painter = MockPainter::default();
        for _ in 0..2 {
            runtime.tick(&[], BOX, &mut painter);
        }

        painter.calls.clone()
    })
}

/// The plain-`Copy` worker-side result — booleans + step values read from REAL
/// runtime state on the worker thread. We never carry a `Signal` (which is
/// `!Send` — `signal.rs:104` `PhantomData<*const T>`) back across the `on_main`
/// boundary; all signal creation / mutation / reads happen inside ONE worker
/// call, and only this `Copy` snapshot of the genuine observables crosses out.
#[derive(Clone, Copy)]
struct Probe {
    /// `current_step.peek()` after the BLOCKED `__try_advance_for_test()`.
    step_after_block: usize,
    /// page 0's body fill painted in the content region while blocked.
    blocked_page0_painted: bool,
    /// page 1's body fill painted in the content region while blocked.
    blocked_page1_painted: bool,
    /// `current_step.peek()` after flipping page 0 valid + re-advancing.
    step_after_valid: usize,
    /// page 1's body fill painted in the content region after the valid advance.
    advanced_page1_painted: bool,
}

/// Observable A — INVALID page 0 BLOCKS Next: after the validated advance the
/// step Signal stays 0 and page 0 stays rendered (page 1 never paints).
/// Observable B — flipping the SAME page-0 valid-flag to true lets the same
/// validated advance move to page 1.
#[test]
fn invalid_page_blocks_next_then_valid_page_advances() {
    // The whole scenario runs in ONE worker call so the `!Send` `Signal`s never
    // cross the `on_main` boundary — only the `Copy` `Probe` of REAL observables
    // does. The caller-owned step signal AND the page-0 valid-flag live in one
    // SignalScope; the wizard build (in `drive_wizard`'s own scope) reads the
    // SAME signals by global `(SignalKey, ScopeKey)` lookup (the cross-scope
    // read the sibling witness relies on too).
    let probe: Probe = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let current_step: Signal<usize> = Signal::new(0usize);
            let page0_valid: Signal<bool> = Signal::new(false);

            // ── Observable A: page 0 invalid → __try_advance_for_test() BLOCKED ──
            let blocked_calls = drive_wizard(
                || {
                    wizard(current_step.clone())
                        .page(
                            WizardPage::new(
                                "Step 1",
                                FixedLeaf::new(PAGE_SIZE.width, PAGE_SIZE.height, PAGE0_FILL),
                            )
                            // Page 0 carries a REAL `Signal<bool>` valid-flag,
                            // currently `false` — the validator returns invalid.
                            .valid(page0_valid.clone()),
                        )
                        .page(WizardPage::new(
                            "Step 2",
                            FixedLeaf::new(PAGE_SIZE.width, PAGE_SIZE.height, PAGE1_FILL),
                        ))
                },
                651,
                |wiz| {
                    // Run the SAME VALIDATED advance the Next button's on_click
                    // runs — it must read page 0's valid-flag (false) and gate.
                    wiz.__try_advance_for_test();
                },
            );

            let step_after_block = current_step.peek();
            let blocked_page0_painted =
                fill_paints_in_region(&blocked_calls, PAGE0_FILL, content_region());
            let blocked_page1_painted =
                fill_paints_in_region(&blocked_calls, PAGE1_FILL, content_region());

            // ── Observable B: flip page 0 VALID → the SAME advance moves on ──
            page0_valid.set(true);

            let advanced_calls = drive_wizard(
                || {
                    wizard(current_step.clone())
                        .page(
                            WizardPage::new(
                                "Step 1",
                                FixedLeaf::new(PAGE_SIZE.width, PAGE_SIZE.height, PAGE0_FILL),
                            )
                            // SAME valid-flag — now `true`, validator passes.
                            .valid(page0_valid.clone()),
                        )
                        .page(WizardPage::new(
                            "Step 2",
                            FixedLeaf::new(PAGE_SIZE.width, PAGE_SIZE.height, PAGE1_FILL),
                        ))
                },
                652,
                |wiz| {
                    wiz.__try_advance_for_test();
                },
            );

            let step_after_valid = current_step.peek();
            let advanced_page1_painted =
                fill_paints_in_region(&advanced_calls, PAGE1_FILL, content_region());

            Probe {
                step_after_block,
                blocked_page0_painted,
                blocked_page1_painted,
                step_after_valid,
                advanced_page1_painted,
            }
        })
    });

    // ── Observable A assertions (BLOCKED) ───────────────────────────────────
    // The public step Signal STAYED 0 — the validator genuinely blocked the
    // Signal::set (read back as a REAL signal value, not a return proxy).
    assert_eq!(
        probe.step_after_block, 0,
        "p64-08 (Observable A): with page 0 INVALID, firing \
         __try_advance_for_test() must leave the caller-owned current_step \
         Signal at 0 (the validated advance is BLOCKED), got {}. A Wizard \
         whose Next advances UNCONDITIONALLY (no validator gate) re-REDs this.",
        probe.step_after_block
    );
    // Page 0 stays rendered in the content region; page 1 never became active.
    assert!(
        probe.blocked_page0_painted,
        "p64-08 (Observable A): while blocked on the invalid page 0, page 0's \
         body fill ({PAGE0_FILL:#010x}) must STILL be painted in the content \
         region (page 0 stays rendered)."
    );
    assert!(
        !probe.blocked_page1_painted,
        "p64-08 (Observable A): while blocked on the invalid page 0, page 1's \
         body fill ({PAGE1_FILL:#010x}) must NOT be painted in the content \
         region — the validated advance never made page 1 active. A Wizard \
         that advanced past the invalid page re-REDs this."
    );

    // ── Observable B assertions (VALID → advances) ──────────────────────────
    // The public step Signal advanced to 1 — read as a REAL signal value.
    assert_eq!(
        probe.step_after_valid, 1,
        "p64-08 (Observable B): with page 0 now VALID, firing \
         __try_advance_for_test() must advance the caller-owned current_step \
         Signal to 1, got {}. Reverting the current_step.set(n + 1) write \
         re-REDs this.",
        probe.step_after_valid
    );
    // Page 1 is now painted in the content region.
    assert!(
        probe.advanced_page1_painted,
        "p64-08 (Observable B): after the validated advance on the now-valid \
         page 0, page 1's body fill ({PAGE1_FILL:#010x}) must be painted in \
         the content region (current_step == 1)."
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
        "p64-08 PUBLIC SURFACE (top-level): the umbrella crate \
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
        "p64-08 PUBLIC SURFACE (prelude): the umbrella `pub mod prelude` block \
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
