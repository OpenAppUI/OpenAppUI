//! INTENTIONAL RED — Phase 4.12 AP#15 accessibility-payload diagnostic
//! (ax-prog-9; lands on the branch RED by design; un-`#[ignore]`'d).
//!
//! EXPECTED TO FAIL until **Phase 4.12 card <ax-prog-9>** (ProgressBar
//! accessibility — `AxRole::ProgressIndicator` + `ProgressBar::accessibility()`
//! numeric payload) lands. This is the band-aid-immune STRENGTHENING witness
//! for the deferred Phase-4.9 item ax-prog-9: it pins the SEMANTIC payload a
//! real `ProgressBar` must publish THROUGH the production translator — role
//! `ProgressIndicator` AND the navigable numeric value/min/max — so the
//! closure cannot green by emitting any non-empty node.
//!
//! # The gap (file:line)
//!
//! `ProgressBar` ships with NO `accessibility()` override today
//! (`crates/openapp-widgets/src/progress.rs:479-492`): its `impl Widget` block
//! has only `type_name`, and the module doc
//! (`progress.rs:77-88`) records the Phase-4.6 D5 disposition that
//! `accessibility()` returns the framework default `None` and that
//! `openapp-a11y` has **no `AxRole::ProgressIndicator` variant**
//! (`crates/openapp-a11y/src/lib.rs:91-160` — the `AxRole` enum has no
//! `ProgressIndicator`; `ax_role_to_accesskit`, `:294-327`, has no
//! `ProgressIndicator` arm). So a `ProgressBar` publishes nothing: the
//! producer returns `None`, the `round_trip` helper translates a sentinel
//! `Decorative` node instead, and the FAILING line is the genuine
//! band-aid-immune `assert_eq!` on the real translated node's `role()`
//! (`Unknown`, ≠ `ProgressIndicator`) — never a setup-precondition panic.
//!
//! # Why this is RED today, GREENs only on genuine wiring
//!
//! The witness drives the PRODUCTION producer → PRODUCTION translator seam:
//! a real `ProgressBar::new(Signal::new(0.42)).accessibility()` round-tripped
//! through `openapp_a11y::ax_node_to_accesskit`, asserting on the resulting
//! REAL `accesskit::Node` via its public getters (`role()`, `numeric_value()`,
//! `min_numeric_value()`, `max_numeric_value()`). No source-presence grep is
//! load-bearing (TEST DOCTRINE (3)); every assertion reads a real getter on a
//! real translated node — the band-aid-immune observable.
//!
//! - `accesskit::Role::ProgressIndicator` already exists
//!   (`accesskit-0.18.0/src/lib.rs:174`); the getters `numeric_value()` /
//!   `min_numeric_value()` / `max_numeric_value()` already exist
//!   (`accesskit-0.18.0/src/lib.rs:1614-1616`). The additive numeric carrier
//!   `AxNumeric` + the translator's numeric branch
//!   (`openapp-a11y/src/lib.rs:441-454`) already ship (Phase 4.9 ax-num-5).
//!   Only TWO production edits are absent: the `AxRole::ProgressIndicator`
//!   variant + its `ax_role_to_accesskit` arm, and the
//!   `ProgressBar::accessibility()` override populating
//!   `role: AxRole::ProgressIndicator` + `AxNumeric { value: Some(0.42),
//!   min: Some(0.0), max: Some(1.0), step: None }`.
//! - It GREENs ONLY when BOTH ship: the producer must publish a node (else
//!   `round_trip` falls back to the `Decorative` sentinel → `role()` is
//!   `Unknown`) AND that node must translate to the `ProgressIndicator` role
//!   carrying the populated numeric range.
//!
//! Mirrors the sibling ax-num-5 B1 Slider test
//! (`ax_widget_round_through_translation.rs:172-197`), which pins the same
//! role+numeric shape for `Slider`/`AxRole::Slider`; ax-prog-9 is the
//! ProgressBar analogue.
//!
//! # AP#18 — the literal revert that re-REDs this witness
//!
//! After the fix, reverting EITHER (a) the `numeric` population in
//! `ProgressBar::accessibility()` (`progress.rs`) — `numeric_value()` /
//! `min_numeric_value()` / `max_numeric_value()` drop back to `None` — OR
//! (b) the `AxRole::ProgressIndicator => accesskit::Role::ProgressIndicator`
//! arm in `ax_role_to_accesskit` (`openapp-a11y/src/lib.rs`) — `role()` no
//! longer reports `ProgressIndicator` — re-REDs this witness. Removing the
//! whole `accessibility()` override re-REDs it too: the producer falls back to
//! `None`, `round_trip` translates the `Decorative` sentinel, and `role()`
//! reverts to `Unknown` ≠ `ProgressIndicator` (still a genuine-getter failure).
//!
//! DO NOT "fix" this by deleting it, `#[ignore]`-ing it, weakening the
//! numeric/role assertions to a non-empty-node check, or substituting a
//! return-value/trace proxy — it is a TRACKED intentional RED. It flips GREEN
//! ONLY when the production wiring genuinely populates the role + numeric
//! payload. Registry: `docs/build/phase4.12/INDEX.md` § RED-test registry
//! (ax-prog-9).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::on_main;
use openapp_a11y::__private::ax_node_to_accesskit;
use openapp_signals::Signal;
use openapp_widget::Widget;
use openapp_widgets::ProgressBar;

/// Translate a widget's production `accessibility()` node through the
/// production translator and return the resulting REAL `accesskit::Node`.
///
/// When the producer publishes a node (the GREEN end-state) the returned
/// node is that node translated by the production translator — the genuine
/// band-aid-immune observable. When the producer publishes NOTHING (today,
/// before `ProgressBar::accessibility()` ships) we translate a sentinel
/// `Decorative` node so the caller's assertion fails on the REAL node getter
/// (`ak.role()` / `ak.numeric_value()`), NOT on a setup-precondition panic.
/// The sentinel maps to `accesskit::Role::Unknown` (`ax_role_to_accesskit`,
/// openapp-a11y/src/lib.rs:313) with no numeric props, so a silent
/// ProgressBar's translated `role()` is `Unknown` (≠ `ProgressIndicator`)
/// and its `numeric_value()` is `None` — the assertions below fail on the
/// genuine translated-node observable.
fn round_trip<W: Widget>(w: &W) -> accesskit::Node {
    let node = w.accessibility().unwrap_or_else(|| {
        // RED-today sentinel: the producer returned None. Translate a node
        // whose REAL getters provably do NOT satisfy the ProgressIndicator
        // + numeric assertions, so the FAILING line is the band-aid-immune
        // `assert_eq!` on the translated node — never a precondition error.
        openapp_widget::AccessibilityNode::new(openapp_a11y::AxRole::Decorative)
    });
    ax_node_to_accesskit(&node)
}

// SEAM-TEST-TAXONOMY: cell=ax-prog-9; kind=diagnostic; mechanism=a real
// ProgressBar::new(Signal::new(0.42)).accessibility() → ax_node_to_accesskit
// produces node.role()==accesskit::Role::ProgressIndicator AND
// numeric_value()==Some(0.42) AND min_numeric_value()==Some(0.0) AND
// max_numeric_value()==Some(1.0) — the SEMANTIC payload (band-aid-immune;
// the existing W5 only asserted a non-empty node, which any node greens).
// RED-on-disk: ProgressBar has no accessibility() (producer returns None →
// the translated sentinel node's role()==Unknown ≠ ProgressIndicator, so the
// FAILING line is the genuine `assert_eq!` on the real accesskit::Node getter)
// and AxRole has no ProgressIndicator arm. AP#18: revert the numeric
// population in progress.rs OR the AxRole::ProgressIndicator translator arm
// → re-RED.
#[test]
fn progress_bar_publishes_progress_indicator_role_and_numeric_value() {
    on_main(|| {
        let progress: Signal<f32> = Signal::new(0.42);
        let bar: ProgressBar = ProgressBar::new(progress);
        let ak = round_trip(&bar);

        assert_eq!(
            ak.role(),
            accesskit::Role::ProgressIndicator,
            "ax-prog-9: a ProgressBar must translate to \
             Role::ProgressIndicator. Today ProgressBar has no \
             accessibility() override (progress.rs:479-492) and AxRole has no \
             ProgressIndicator variant — reverting the \
             AxRole::ProgressIndicator translator arm re-REDs this."
        );
        assert_eq!(
            ak.numeric_value(),
            Some(0.42),
            "ax-prog-9: a ProgressBar must publish its determinate fraction \
             as the navigable numeric value THROUGH translation (not just an \
             opaque string / a bare non-empty node). Reverting the numeric \
             population in ProgressBar::accessibility re-REDs this."
        );
        assert_eq!(
            ak.min_numeric_value(),
            Some(0.0),
            "ax-prog-9: the ProgressBar numeric min (0.0) must survive \
             translation."
        );
        assert_eq!(
            ak.max_numeric_value(),
            Some(1.0),
            "ax-prog-9: the ProgressBar numeric max (1.0) must survive \
             translation."
        );
    });
}
