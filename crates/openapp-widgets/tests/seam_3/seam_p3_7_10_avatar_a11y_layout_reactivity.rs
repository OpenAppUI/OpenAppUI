//! **P3.7.10 — Avatar × {A11y + Layout + Reactivity} Matrix-1
//! closure (T9 + T10 + T11).**
//!
//! Audit Matrix-1 row Avatar: Layout ✗ + Interactive ✗ + Reactivity ✗
//! + A11y ✗ pre-Phase-3.7. The P3.7.10 closure (per
//!   `docs/build/phase3.7/p3-7-10-scrollarea-avatar-image-text-findbar-matrix1-closure.md`
//!   §Cell sub-axis row 3) lifts Layout / Reactivity / A11y to `✓` via
//!   the three witnesses below. Avatar × Interactive is flipped to `—`
//!   (N/A) per the spec §2 disposition: Avatar's
//!   [`Widget::handle`] is a thin pass-through that defers focus +
//!   pseudo-state pixel pins to Wave D5
//!   (`d5-scrollarea-avatar-pseudo-state-pixel-matrix`).
//!
//! # AP#18 load-bearing analysis
//!
//! - **T9 (A11y).** Revert `Avatar::accessibility(role, name)` builder
//!   field write → `Widget::accessibility` returns `None` → positive
//!   pin RED.
//! - **T10 (Layout).** Revert `Avatar::layout`'s `c.constrain(Size {
//!   width: self.size, height: self.size })` → intrinsic-size pin RED
//!   (size field no longer drives the reported width/height).
//! - **T11 (Reactivity).** Revert the `name: MaybeSignal<String>`
//!   getter on Avatar to a captured-at-build `String` → the signal-
//!   driven repaint observation flips RED (computed_initials goes
//!   stale after the signal write).

#![forbid(unsafe_code)]

use openapp_a11y::AxRole;
use openapp_geo::{BoxConstraints, Size};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{MaybeSignal, Widget};
use openapp_widgets::Accessible as _;
use openapp_widgets::{avatar, Avatar};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ─── T9: A11y opt-in shape ────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=Avatar::accessibility() returns AccessibilityNode { role, name: builder-supplied-or-name-fallback, value: None, state: default } when accessibility(role, name) was called — per crates/openapp-widgets/src/avatar.rs Widget::accessibility impl
#[test]
fn avatar_publishes_accesskit_node_when_opted_in_with_explicit_name() {
    crate::common::on_main(|| {
        let av = avatar("Alice Cooper")
            .accessibility_role(AxRole::Generic)
            .accessibility_label("User: Alice");
        let node = crate::common::published_root_node(|| av)
            .expect("Avatar::accessibility(...) builder was called → Some(node)");
        assert_eq!(node.role, AxRole::Generic);
        assert_eq!(node.name.as_deref(), Some("User: Alice"));
        assert!(
            node.value.is_none(),
            "P3.7.10 — Avatar AccessibilityNode.value must be None (avatars \
             have no semantic AT value; presence indicator semantics route \
             through the framework's existing publish_ax pipeline). Got \
             {:?}.",
            node.value,
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=Avatar::accessibility(role, None) falls back to self.name.get() so AT clients announce the rendered name when no explicit accessibility-name override is supplied
#[test]
fn avatar_accessibility_name_falls_back_to_avatar_name_when_unspecified() {
    crate::common::on_main(|| {
        let av = avatar("Bob").accessibility_role(AxRole::Generic);
        let node = crate::common::published_root_node(|| av).expect("opted-in → Some(node)");
        assert_eq!(
            node.name.as_deref(),
            Some("Bob"),
            "P3.7.10 — when accessibility(role, None) is called, the AT \
             name must fall back to the Avatar's `name` (the rendered \
             label drives the AT-announced label). Got {:?}.",
            node.name,
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=Avatar::accessibility() names + publishes itself from the rendered name with NO builder (GAPS G14 name-from-content); only a truly-empty avatar with no builder returns None
// RE-DERIVED for the GAPS G14 name-from-content flip. The old opt-in-silent
// pin (`avatar("Alice Cooper")` → `None`) is the deliberate contract the
// flip changes: a named avatar now announces its rendered name to AT with
// ZERO a11y calls, exactly like Button/Chip/Text. The empty-avatar arm
// preserves the "nothing to name → None" negative.
#[test]
fn avatar_names_itself_from_rendered_name_and_empty_stays_none() {
    let av = avatar("Alice Cooper");
    let node = <Avatar as Widget>::accessibility(&av)
        .expect("GAPS G14 — a named Avatar publishes itself with no a11y call");
    assert_eq!(
        node.name.as_deref(),
        Some("Alice Cooper"),
        "name-from-content: the rendered name drives the AT label"
    );
    assert_eq!(node.role, AxRole::Image, "natural default role is Image");
    assert!(node.value.is_none(), "avatars still carry no AT value");
    // A truly-empty avatar with no builder has nothing to name → None.
    let empty = avatar("");
    assert!(
        <Avatar as Widget>::accessibility(&empty).is_none(),
        "GAPS G14 — an empty Avatar with no a11y builder publishes None"
    );
}

// ─── T10: Layout intrinsic-size pin ───────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D2×L3; kind=mechanism-witness; mechanism=Avatar::layout reports c.constrain(Size { width: self.size, height: self.size }) — the size() builder drives the intrinsic Size on both axes
#[test]
fn avatar_layout_reports_size_field_as_intrinsic_dimensions() {
    on_main(|| {
        let av = || avatar("X").size(48.0);
        let constraints = BoxConstraints {
            min: Size::default(),
            max: Size {
                width: 200.0,
                height: 200.0,
            },
        };
        let reported = openapp_widgets_testkit::Solve::new(constraints).size(av);
        assert!(
            (reported.width - 48.0).abs() < 0.01,
            "P3.7.10 — Avatar::layout must report size() as intrinsic \
             width when within constraints. Got width = {w}.",
            w = reported.width,
        );
        assert!(
            (reported.height - 48.0).abs() < 0.01,
            "P3.7.10 — Avatar::layout must report size() as intrinsic \
             height when within constraints. Got height = {h}.",
            h = reported.height,
        );
    });
}

// ─── T11: Reactivity — MaybeSignal<String> name update is observable ───

// SEAM-TEST-TAXONOMY: cell=D7×L3; kind=mechanism-witness; mechanism=Avatar::__name_now reads through self.name.get() (the MaybeSignal); signal writes propagate to subsequent reads and thence to the rendered initials at paint time
#[test]
fn avatar_name_signal_write_propagates_to_computed_initials() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let name: Signal<String> = Signal::new("Alice Cooper".to_string());
            let av = avatar(MaybeSignal::signal(name.read_only()));

            // Pre-write: the widget's name reads through the Signal,
            // so __name_now reports "Alice Cooper".
            let pre_name = av.__name_now();
            let pre_initials = Avatar::computed_initials(&pre_name);
            assert_eq!(
                pre_initials, "AC",
                "P3.7.10 — pre-write initials for 'Alice Cooper' must \
                 be 'AC'. Got {pre_initials:?}.",
            );

            // Write a new name through the signal — the SAME Signal
            // backing both the test scope binding AND the Avatar.
            name.set("Bob Dylan".to_string());

            // Post-write: __name_now reflects the new signal value
            // because Avatar reads `self.name.get()` per access.
            let post_name = av.__name_now();
            assert_eq!(
                post_name, "Bob Dylan",
                "P3.7.10 — post-write Avatar::__name_now must reflect \
                 the Signal<String> write. The MaybeSignal-driven name \
                 read at paint time is the reactivity surface. Got \
                 {post_name:?}.",
            );
            let post_initials = Avatar::computed_initials(&post_name);
            assert_eq!(
                post_initials, "BD",
                "P3.7.10 — post-write computed_initials must reflect \
                 the new name → 'BD'. Got {post_initials:?}.",
            );
        });
    });
}
