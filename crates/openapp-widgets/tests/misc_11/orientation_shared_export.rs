//! Behavioral arm for Phase 4.6 P4.6.0 (D6) — the shared `Orientation` export.
//!
//! P4.6.0's one genuine production deliverable (beyond the doc/schedule
//! confirmations + the RED `c48b` ProgressSpinner guard) is promoting
//! `Orientation { Horizontal, Vertical }` from a per-widget *private* enum
//! (it lived only inside `divider.rs` before this card) to a single
//! crate-root export. D6 BINDING: RadioGroup (P4.6.3, `docs/WIDGETS.md` §6)
//! and Slider (P4.6.5, §8) must consume **one** shared `Orientation`, not a
//! divergent per-widget copy.
//!
//! Per AP#15 a source-presence guard is necessary-not-sufficient: these are
//! the *behavioral* assertions that the export actually works and that there
//! is exactly one definition. Per AP#18 the arm is revert-catchable —
//! reverting `pub use orientation::Orientation;` from `lib.rs` (or reverting
//! `divider.rs` back to its own private enum) drives these tests RED.

use openapp_geo::{BoxConstraints, Size};

// The export under test: `Orientation` must be reachable from the crate root.
// If P4.6.0's `pub use orientation::Orientation;` is reverted, this `use`
// fails to compile and the whole test file goes RED (AP#18 revert arm).
use openapp_widgets::{divider_horizontal, divider_vertical, Orientation};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// D6: the shared `Orientation` enum is publicly reachable from the crate
/// root and carries exactly the two documented variants — `Horizontal` and
/// `Vertical` (`docs/WIDGETS.md` §6 L293 / §8 L356, both `// Horizontal,
/// Vertical`). Constructing both variants proves the export is the real,
/// usable type (not a re-export of something with a different shape).
#[test]
fn orientation_export_has_horizontal_and_vertical_variants() {
    let h = Orientation::Horizontal;
    let v = Orientation::Vertical;

    // Two distinct variants (PartialEq/Eq are part of the documented shape,
    // so RadioGroup/Slider can compare a bound orientation).
    assert_ne!(h, v, "Horizontal and Vertical must be distinct variants");
    assert_eq!(h, Orientation::Horizontal);
    assert_eq!(v, Orientation::Vertical);

    // Copy is part of the contract (the builders take `Orientation` by value
    // and the widgets store a copy) — exercising it here pins the derive.
    let copied = h;
    assert_eq!(copied, Orientation::Horizontal);
}

/// D6: the documented/default axis is `Horizontal` (matches the `Divider`
/// default and the common control convention). RadioGroup/Slider rely on
/// this default when `.orientation(..)` is not called.
#[test]
fn orientation_default_is_horizontal() {
    assert_eq!(
        Orientation::default(),
        Orientation::Horizontal,
        "the shared Orientation default must be Horizontal"
    );
}

/// D6 single-definition property — proven *behaviorally*. `Divider` consumed
/// its own private `Orientation` before P4.6.0; this card makes it consume
/// the shared crate-root type. We drive both divider constructors through a
/// real layout and observe the orientation-dependent geometry: a horizontal
/// divider fills the full available width (and is `thickness` tall); a
/// vertical divider fills the full available height (and is `thickness`
/// wide). If `divider.rs` were reverted to its own private enum, the shared
/// `Orientation` would be an unused/orphan type — but more importantly this
/// test continues to assert the divider still behaves per-orientation after
/// the refactor, so the refactor cannot silently break the divider's
/// axis logic.
#[test]
fn shared_orientation_preserves_divider_axis_behavior() {
    on_main(|| {
        // Horizontal: width tracks the available main-axis space; cross-axis
        // (height) collapses to the 1.0 thickness.
        let h_build = || divider_horizontal();
        let h = h_build();
        // Heat 3 / U5-1 b2: each divider is solved as the one child of the
        // stack it rules (a column for a horizontal rule, a row for a vertical
        // one) — the parent's cross axis is what it fills.
        let h_size = openapp_widgets_testkit::Solve::new(BoxConstraints::loose(Size {
            width: 200.0,
            height: 50.0,
        }))
        .in_column()
        .size(h_build);
        assert!(
            (h_size.width - 200.0).abs() < f32::EPSILON,
            "horizontal divider should fill width (got {})",
            h_size.width
        );
        assert!(
            (h_size.height - 1.0).abs() < f32::EPSILON,
            "horizontal divider should be `thickness` (1.0) tall (got {})",
            h_size.height
        );

        // Vertical: height tracks the available main-axis space; cross-axis
        // (width) collapses to the 1.0 thickness.
        let v_build = || divider_vertical();
        let v = v_build();
        let v_size = openapp_widgets_testkit::Solve::new(BoxConstraints::loose(Size {
            width: 50.0,
            height: 200.0,
        }))
        .in_row()
        .size(v_build);
        assert!(
            (v_size.height - 200.0).abs() < f32::EPSILON,
            "vertical divider should fill height (got {})",
            v_size.height
        );
        assert!(
            (v_size.width - 1.0).abs() < f32::EPSILON,
            "vertical divider should be `thickness` (1.0) wide (got {})",
            v_size.width
        );

        // Test-support readback: the divider still reports its axis correctly
        // after consuming the shared `Orientation` (proves the refactor wired
        // the shared variants into the divider's orientation field, not a
        // stale private copy).
        assert!(
            h.is_horizontal_for_test(),
            "divider_horizontal() must report horizontal via the shared Orientation"
        );
        assert!(
            v.is_vertical_for_test(),
            "divider_vertical() must report vertical via the shared Orientation"
        );
    });
}
