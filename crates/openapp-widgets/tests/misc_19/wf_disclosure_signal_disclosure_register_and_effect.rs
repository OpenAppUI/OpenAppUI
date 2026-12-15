//! Band-aid-immune behavioral witness for coder-unit 3/4 of the
//! DisclosureGroup natural-body-height de-dunder campaign:
//! "DisclosureGroup registers the Signal + moves cell-write+retarget into a
//! root_effect; neuter the old override to a no-op" (id
//! disclosure-register-and-effect).
//!
//! # What this unit changed
//!
//! The runtime used to re-home each DisclosureGroup's cap-free natural body
//! height through the `Box<dyn Widget>`-forwarded, untraced hook
//! `__commit_disclosure_natural_body_height`, dispatched in a bare loop
//! OUTSIDE the layout::commit span. That hook wrote the `measured_body_height`
//! cell AND conditionally retargeted the live animation (`drive_animation_to`)
//! when expanded + at-rest + `|cur - natural| > 0.5` + `!is_animating`.
//!
//! This unit + its siblings moved the mechanism to the RS-6 SizeReporter
//! precedent: the arena carries a `Signal<f32>` natural-body-height registry;
//! the runtime publishes into it, change-guarded (>0.5px), inside a NEW traced
//! `layout::commit_disclosure_natural_body_height` event; and the
//! DisclosureGroup subscribes to its Signal via a per-widget-lifetime
//! `root_effect` (installed in `register_drop_targets`) that reproduces the old
//! override verbatim (Cell write + at-rest retarget). The `__` hook is deleted
//! end to end.
//!
//! # Why the body carries a `spacer()`
//!
//! The natural-body-height re-home only fires for a body that trips the
//! `__lay_out_children` 10_000-px measurement cap — i.e. a body containing a
//! flex-grow leaf (`spacer()`), the G7 cap-leak shape (see the sibling
//! `redx_p415_disclosure_grow_body_natural_height.rs`). Only THAT body forces
//! the cap-free `MaxContent` natural-measure pass whose result the runtime
//! publishes into the natural-body `Signal<f32>`. A plain (intrinsically
//! sized) body never exercises this unit's path at all, so every arm here uses
//! the spacer body — the shape that actually drives the effect under test.
//!
//! # The two load-bearing failure modes this witness pins (ADR §(f) / Fix A)
//!
//! 1. **The initially-expanded FREEZE (P4.15.15).** A group constructed
//!    `expanded = true` must SHOW its body. The frame-0 `structural_placement`
//!    snapped the animation toward the still-zero measure; only the
//!    natural-measure re-home retargets it to the real height. If the effect's
//!    tracked-`Signal::set` wake is missed/mistimed, the P4.15.15 nothing-dirty
//!    skip gate freezes the body at height 0 forever — the group never shows
//!    its body. Arm 1 ticks an initially-expanded spacer-body group and asserts
//!    the LIVE animated body height (read back off the arena-resident widget) is
//!    NON-ZERO — the exact regression the ADR §(f) / Fix A history documents.
//!
//! 2. **The NO-SPURIOUS-WAKE invariant (goldens byte-exact).** A steady /
//!    no-change solve must fire NO `Signal::set` on the natural-body Signal, or
//!    goldens shift. The traced `layout::commit_disclosure_natural_body_height`
//!    event is emitted EXACTLY when the runtime `sig.set` fires (they are a unit
//!    in the commit walk), so counting that event across a redundant tick is a
//!    direct, band-aid-immune observable for "did a spurious publish/wake
//!    occur?". Arm 2 drives the group to its resting natural height, then
//!    asserts a further redundant tick emits ZERO new such events AND leaves the
//!    animated height byte-stable.
//!
//! Arm 3 pins the animate-toward-natural behavior on the REAL easing driver
//! (reduce-motion OFF, `advance`) — the DEFAULT real-user path. On THIS unit's
//! diff arm 3 is RED: it exposes a regression this unit introduced (the
//! initially-expanded group FREEZES at 0 under reduce-motion-OFF easing, where
//! the base tree eased open to the natural height). See arm 3's own doc block
//! for the measured base-vs-new contrast + root cause. It is the reported
//! finding, NOT a band-aid target — do not weaken it.
//!
//! # Band-aid immunity
//!
//! - Arm 1 reads the LIVE post-insertion widget's animated body height off the
//!   arena (downcast), NOT a value the test itself set — a stub effect that
//!   never retargets leaves the body at 0 and fails.
//! - Arm 2 counts the runtime-emitted traced event, the same signal that keeps
//!   goldens byte-exact — a band-aid that drops the runtime change guard (or an
//!   effect that re-fires on a no-change pass) trips it.
//! - Arm 3 requires genuine advancement toward the natural height under the
//!   real easing driver (`advance`), not an instant snap.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::time::Duration;

use openapp_geo::{Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_trace::{TestSubscriber, TraceKind, TraceRecord};
use openapp_widget::WidgetApp;
use openapp_widgets::{column, spacer, text, DisclosureGroup};

const HARNESS_SIZE: Size = Size {
    width: 400.0,
    height: 300.0,
};
fn count_natural_body_commit_events(records: &[TraceRecord], owner_id: WidgetId) -> usize {
    let raw = owner_id.raw().get();
    records
        .iter()
        .filter(|r| {
            r.kind == TraceKind::Event && r.name == "layout::commit_disclosure_natural_body_height"
        })
        .filter(|r| {
            r.fields.iter().any(|(k, v)| {
                k == "widget" && matches!(v, openapp_trace::OwnedFieldValue::U64(n) if *n == raw)
            })
        })
        .count()
}

/// Build a `column().child(DisclosureGroup(spacer body))` root app + return the
/// harness. Wrapping the group in a column (rather than making it the app root)
/// keeps the group from stretching to the viewport, matching the
/// painted-frame/redx witnesses — so the body's natural content height is the
/// meaningful (finite, sub-viewport) value, not a viewport stretch.
fn build_spacer_group(expanded: Signal<bool>) -> HeadlessHarness<WidgetApp> {
    // phase7.3 (p7-3-06a): construction is build-session-only, so build the
    // whole tree INSIDE the `WidgetApp::new` closure.
    let app = WidgetApp::new_once(move || {
        let body = column()
            .child(text("Filter A"))
            .child(spacer())
            .child(text("Filter B"));
        let dg = DisclosureGroup::new("Section", expanded).body(body);
        WidgetApp::root(column().child(dg))
    });
    {
        let __w606_mount_app = app;
        let __w606_mount_size = HARNESS_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    }
}

/// Resolve the arena-resident DisclosureGroup id (post `WidgetApp::new`
/// insertion).
fn group_id(harness: &HeadlessHarness<WidgetApp>) -> WidgetId {
    let runtime = harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime must exist after WidgetApp::new");
    let rid = runtime.root().expect("MAIN runtime root must be set");
    let _arena = runtime.arena();
    runtime
        .find(openapp_platform::query::Query::type_name("DisclosureGroup").in_subtree(rid))
        .first()
        .copied()
        .expect("DisclosureGroup must be arena-resident after WidgetApp::new")
}

/// Read the LIVE (arena-resident, post-insertion) DisclosureGroup's current
/// animated body height by downcasting it back out of the arena. This is the
/// USER-VISIBLE body height — the value the effect's retargeted animation
/// drove, NOT anything this test set.
fn live_current_height(harness: &HeadlessHarness<WidgetApp>, group: WidgetId) -> f32 {
    let runtime = harness.app().runtime(WindowId::MAIN).unwrap();
    let arena = runtime.arena();
    let widget = arena.get(group).expect("group in arena");
    (widget as &dyn std::any::Any)
        .downcast_ref::<DisclosureGroup>()
        .expect("arena entry downcasts to DisclosureGroup")
        .__current_height_for_test()
}

// ─── Arm 1 — the P4.15.15 initially-expanded FREEZE regression guard. ───────
//
// The load-bearing wake: an initially-expanded spacer-body group MUST reach a
// non-zero body height after solve+flush+paint. If the root_effect's wake is
// missed/mistimed the body freezes at 0 forever.
#[test]
fn initially_expanded_group_shows_nonzero_body_height() {
    common::on_main(|| {
        // Reduce-motion ON: the effect's retarget SNAPS to the natural height
        // rather than easing over wall-clock, so a tight headless tick loop
        // deterministically reaches the resting height (the same technique the
        // sibling seam witness uses). The FREEZE bug is independent of easing —
        // a missed wake never even starts the drive — so snapping does not
        // weaken the guard.
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        openapp_widget::animation::set_reduce_motion_for_test(true);

        let expanded = Signal::new(true);
        let mut harness = build_spacer_group(expanded);
        let group = group_id(&harness);

        // Also confirm the natural-body publish path actually fires for this
        // shape (defends against a future silent-skip of the whole mechanism).
        let sub = TestSubscriber::install();

        // Several ticks: frame-0 snaps to the stale 0 measure, then the
        // natural-measure re-home publishes the real height into the Signal,
        // the root_effect fires, retargets, and the group re-solves at height.
        {
            let __w606_frame_count: u64 = 6;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let publishes = count_natural_body_commit_events(&sub.subscriber().records(), group);
        assert!(
            publishes >= 1,
            "[unit3 arm1] the runtime must publish at least one \
             `layout::commit_disclosure_natural_body_height` event for the \
             spacer-body group (the natural-measure re-home path). Got \
             {publishes}. If 0, the group did not register its Signal / the \
             natural-measure pass never ran — the whole mechanism is dark."
        );

        let current = live_current_height(&harness, group);
        // THE FREEZE GUARD: the visible animated body height must be NON-ZERO —
        // driven up by the effect's retarget. A frozen (missed-wake) group sits
        // at 0 here.
        assert!(
            current > 5.0,
            "[unit3 arm1 — P4.15.15 FREEZE GUARD] an initially-expanded group MUST \
             show a non-zero body height after solve+flush+paint. Got \
             current_height={current}. A value of ~0 is the ADR §(f)/Fix-A \
             freeze: the root_effect's tracked Signal::set wake was \
             missed/mistimed, the P4.15.15 nothing-dirty skip gate never \
             re-solved, and the group never showed its body."
        );

        let _ = expanded;
        openapp_widget::animation::set_reduce_motion_for_test(false);
    });
}

// ─── Arm 2 — the NO-SPURIOUS-WAKE invariant (goldens byte-exact). ───────────
//
// Once the group is at its resting natural height, a redundant solve must fire
// NO further natural-body Signal publish (the runtime >0.5px change guard
// holds) — so no `Signal::set`, no effect re-schedule, goldens byte-exact.
#[test]
fn steady_pass_fires_no_spurious_natural_body_publish() {
    common::on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        openapp_widget::animation::set_reduce_motion_for_test(true);

        let expanded = Signal::new(true);
        let mut harness = build_spacer_group(expanded);
        let group = group_id(&harness);

        // Drive to the resting natural height first.
        {
            let __w606_frame_count: u64 = 6;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // Sanity: it reached a non-zero resting height (else arm 2 would pass
        // vacuously — a group that never published anything also "fires no
        // spurious publish").
        let resting = live_current_height(&harness, group);
        assert!(
            resting > 5.0,
            "[unit3 arm2 precondition] the group must reach a non-zero resting \
             height before the steady-pass check is meaningful. Got {resting}."
        );

        // NOW install the subscriber and run REDUNDANT steady ticks. Nothing
        // has changed (no toggle, no resize, no model mutation) and the group
        // is already at its natural height, so the runtime's >0.5px change
        // guard must suppress any publish → zero traced events → no Signal::set.
        let test_sub = TestSubscriber::install();
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let records = test_sub.subscriber().records();
        let spurious = count_natural_body_commit_events(&records, group);
        assert_eq!(
            spurious, 0,
            "[unit3 arm2 — NO-SPURIOUS-WAKE] a steady/no-change pass must fire ZERO \
             `layout::commit_disclosure_natural_body_height` publishes for the \
             resting group. Got {spurious}. Each such event is a `Signal::set` \
             that would re-schedule the effect and can shift goldens — the exact \
             byte-exactness invariant the ADR requires the runtime's >0.5px \
             change guard to preserve."
        );

        // The animated body height must be byte-stable across the redundant
        // ticks (nothing re-drove it).
        let after = live_current_height(&harness, group);
        assert_eq!(
            resting.to_bits(),
            after.to_bits(),
            "[unit3 arm2] the animated body height must be byte-stable across a \
             redundant steady pass. before={resting} after={after}. A change here \
             means a spurious re-drive fired despite no state change."
        );

        let _ = expanded;
        openapp_widget::animation::set_reduce_motion_for_test(false);
    });
}

// ─── Arm 3 — REGRESSION WITNESS: the initially-expanded FREEZE under the
//     DEFAULT (reduce-motion OFF) easing path. ──────────────────────────────
//
// Arm 1 pins the freeze guard under reduce-motion ON (instant SNAP). But
// reduce-motion OFF is the DEFAULT a real user runs, and there the retarget is
// gated `!is_animating()`. This arm drives an initially-expanded spacer-body
// group open under the REAL easing driver (`advance`) and requires the body to
// come to rest at its natural content height — exactly what a user sees.
//
// MEASURED base-vs-new contrast (AP#18 revert-replay, run at authoring):
//   * BASE tree (parent ac5425d37, with the `__commit_disclosure_natural_body_height`
//     override dispatched EVERY commit-walk pass): the body eases open and
//     settles at its natural height (~28 px): advances 0 → 10 → 18 → 24 → 27 → 28.
//   * THIS unit's tree (effect-only, gated on Signal-CHANGE): the body eases
//     toward the STALE frame-0 target 0 and FREEZES at 0 forever — it never
//     shows its body.
//
// Root cause: the runtime publishes the natural height ONCE (change-guarded);
// the root_effect runs while the initial ease-to-0 curve is still animating, so
// its `!is_animating()` retarget gate SUPPRESSES the drive-to-28; the Signal
// never changes again, so the effect never re-runs after the curve settles, and
// the once-per-pass retarget opportunity the old unconditional override had is
// gone. This is the ADR §(f)/Fix-A freeze re-introduced under the default path.
//
// This arm is EXPECTED RED on this unit's diff — it is the reported finding, NOT
// a band-aid target. Do NOT weaken it to force green; it greens only when the
// effect re-acquires a settled-animation retarget opportunity equivalent to the
// old every-pass override (e.g. the effect also subscribing to / re-evaluating
// on the animation-settled edge, or the runtime re-publishing on settle).
#[test]
fn expanded_body_eases_open_to_natural_height_reduce_motion_off() {
    common::on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        // Reduce-motion OFF — the DEFAULT real-user easing curve.
        openapp_widget::animation::set_reduce_motion_for_test(false);

        let expanded = Signal::new(true);
        let app = WidgetApp::new_once(move || {
            let body = column()
                .child(text("Filter A"))
                .child(spacer())
                .child(text("Filter B"));
            let dg = DisclosureGroup::new("Section", expanded).body(body);
            WidgetApp::root(column().child(dg))
        })
        .theme(Signal::new(motion_300(Theme::system())));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = HARNESS_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        let group = group_id(&harness);

        // First tick establishes the group + publishes the natural height +
        // starts the easing curve from 0.
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // Run WELL past the 300 ms curve (10 × 60 ms = 600 ms) so any genuine
        // ease-open fully settles at its natural height.
        for _ in 0..10 {
            harness.advance(Duration::from_millis(60));
        }
        let h_rest = live_current_height(&harness, group);

        // THE FREEZE GUARD under the default path: the body must be open at its
        // natural content height (~28 px on the base tree). A value of ~0 is the
        // regression this unit introduced — the initially-expanded group never
        // shows its body for a reduce-motion-OFF user.
        assert!(
            h_rest > 5.0,
            "[unit3 arm3 — REGRESSION: reduce-motion-OFF FREEZE] an initially-expanded \
             spacer-body group MUST ease open to its natural body height under the \
             DEFAULT (reduce-motion OFF) path. Got h_rest={h_rest}. The BASE tree \
             settles at ~28 px; this unit's effect-only retarget (gated \
             !is_animating, fed by a once-published change-guarded Signal) is \
             suppressed while the initial ease-to-0 curve runs and never re-fires \
             after it settles — the body FREEZES at 0 and the group never shows its \
             body. This is the ADR §(f)/Fix-A freeze re-introduced. See file header."
        );

        let _ = expanded;
    });
}

/// Card `w3-25`: the disclosure's length is the theme's `ExpandCollapse`
/// motion role, so the 300 ms curve is the app theme's `standard` step at
/// 300 ms.
fn motion_300(mut theme: Theme) -> Theme {
    theme.motion.standard = Duration::from_millis(300);
    theme
}
