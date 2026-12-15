//! WORKFLOW SEAM (coder-unit `runtime-publish-traced-event`) — the
//! runtime→registry natural-body-height publish is HOOK-FREE + TRACED.
//!
//! # What this pins (band-aid-immune, two contracts in series)
//!
//! The `DisclosureGroup` natural-body-height re-home used to be dispatched
//! through the `Box<dyn Widget>`-forwarded `__commit_disclosure_natural_body_height`
//! hook in a bare runtime loop OUTSIDE the `layout::commit` span (genuinely
//! untraced). This unit re-homed it onto the RS-6 SizeReporter precedent: the
//! runtime resolves the group's arena-registered `Signal<f32>` and publishes
//! the cap-free natural body height into it, change-guarded, inside a NEW
//! first-class `layout::commit_disclosure_natural_body_height` trace event
//! (the de-dundered `commit_scroll_content_size` sibling is the template). The
//! `DisclosureGroup` subscribes via a `root_effect` (unit 3/4) and the old
//! hook is deleted end-to-end (unit 4/4).
//!
//! This witness mirrors the scroll-content-size trace witness
//! (`crates/openapp-widgets/tests/seam_14/seam_p71_t3_scroll_content_size_still_commits_under_prune.rs`)
//! and pins BOTH halves of the contract this unit owns:
//!
//! 1. **Traced attribution (the de-dunder).** Driving a real solve of a
//!    mounted, initially-expanded `DisclosureGroup` with a non-empty body
//!    emits EXACTLY ONE `layout::commit_disclosure_natural_body_height`
//!    Event carrying the group's OWN `WidgetId` in the `widget` field and a
//!    FINITE, strictly-positive `natural_h` (the body's real content height).
//!    A regression that dropped the event (a silent hook re-introduction), or
//!    mis-keyed the id (published against the body / a stale id), or emitted a
//!    garbage / non-finite height flips this RED.
//!
//! 2. **Change-guard / no-spurious-set (goldens byte-exact).** A steady
//!    follow-up solve with nothing dirtied emits ZERO further
//!    `layout::commit_disclosure_natural_body_height` events AND the group's
//!    arena-registered `Signal<f32>` value is UNCHANGED across that second
//!    pass (the runtime's `> 0.5px` change guard rejects the identical
//!    extent, so no redundant `Signal::set` fires — a spurious set would wake
//!    the subscribing effect and re-drive the animation). A regression that
//!    dropped the change guard (published unconditionally) fires a 2nd event /
//!    a redundant set and flips this RED.
//!
//! Plus a behavioral backstop for the load-bearing risk this unit's timing
//! must preserve:
//!
//! 3. **Initially-expanded group SHOWS its body (Fix A, ADR §(f)).** After
//!    the solve settles, the mounted group's rendered body height is NON-ZERO
//!    — the natural-body publish + subscribing effect's wake retarget the
//!    animation so an initially-expanded group does not FREEZE at height 0
//!    (the exact freeze `disclosure_group.rs:882-899` documents). Reduce-motion
//!    is ON so the animation snaps to the natural height in a tight headless
//!    tick loop instead of easing over wall-clock.
//!
//! # Why the HeadlessHarness (production) path, not raw `Runtime`
//!
//! The group's `register_drop_targets` self-registers the `Signal<f32>` AND
//! installs the subscribing `root_effect`; the effect + the natural-measure
//! solve + the traced publish are ALL exercised exactly as production only
//! through `WidgetApp::new` + `HeadlessHarness::tick` (the same path the
//! sibling `seam_disclosure_group_runtime_walk_paints_body.rs` witness uses).
//! The trace `Event` records are captured off a `TestSubscriber` installed
//! AFTER construction (which does not tick) and BEFORE the first tick, so the
//! captured window is exactly the solve we assert over.
//!
//! # AP#18 revert-replay
//!
//! Reverting any of the 4 units flips a specific assertion RED:
//! deleting the arena registry / the runtime publish loop → 0 events (fails
//! #1); dropping the change guard → 2nd event or a moved signal on the steady
//! pass (fails #2); reverting the effect / freeze fix → zero rendered body
//! height (fails #3).

#![forbid(unsafe_code)]
#![allow(clippy::cast_precision_loss)]

#[allow(unused_imports)]
use crate::common;

use std::any::Any;

use openapp_geo::{Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_trace::{OwnedFieldValue, TestSubscriber, TraceKind, TraceRecord};
use openapp_widget::WidgetApp;
use openapp_widgets::{column, text, DisclosureGroup};

const EVENT_NAME: &str = "layout::commit_disclosure_natural_body_height";

/// Every `layout::commit_disclosure_natural_body_height` Event record in
/// `records` whose `widget` field equals `target_id.raw().get()`.
fn natural_body_events_for(records: &[TraceRecord], target_id: WidgetId) -> Vec<&TraceRecord> {
    let target_raw = target_id.raw().get();
    records
        .iter()
        .filter(|r| r.kind == TraceKind::Event && r.name == EVENT_NAME)
        .filter(|r| {
            r.fields.iter().any(|(k, v)| {
                k == "widget" && matches!(v, OwnedFieldValue::U64(n) if *n == target_raw)
            })
        })
        .collect()
}

/// Read the `natural_h` F64 field off a natural-body event record.
fn natural_h_of(record: &TraceRecord) -> Option<f64> {
    record.fields.iter().find_map(|(k, v)| {
        if k == "natural_h" {
            if let OwnedFieldValue::F64(n) = v {
                return Some(*n);
            }
        }
        None
    })
}

/// The rendered body height read off the LIVE mounted group in the arena via
/// an `Any` downcast of the root widget (the group is `Widget: Any`; the
/// sibling scroll witness downcasts `ScrollArea<..>` the same way).
fn live_body_height(harness: &HeadlessHarness<WidgetApp>, root_id: WidgetId) -> f32 {
    let runtime = harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime must exist");
    let arena = runtime.arena();
    let w = arena.get(root_id).expect("root resident in arena");
    let dg = (w as &dyn Any)
        .downcast_ref::<DisclosureGroup>()
        .expect("root widget is a DisclosureGroup");
    dg.__current_height_for_test()
}

// SEAM-TEST-TAXONOMY: cell=D2 × L4; kind=mechanism-witness; mechanism=runtime publishes the cap-free natural body height into the arena's Signal<f32> registry inside the traced layout::commit_disclosure_natural_body_height event, change-guarded (hook-free de-dunder — RS-6 precedent)
#[test]
fn runtime_publishes_natural_body_height_in_traced_change_guarded_event() {
    common::on_main(|| {
        // ── Construct: an initially-EXPANDED group with a non-empty body. ──
        // Reduce-motion ON so the connected-path animation snaps to the
        // natural body height in one pass (a tight headless tick loop never
        // advances wall-clock easing), matching the sibling paint witness.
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
        let app = WidgetApp::new_once(move || {
            let body = column().child(text("Filter A")).child(text("Filter B"));
            let dg = DisclosureGroup::new("Section", expanded).body(body);
            WidgetApp::root(dg)
        });
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 400.0,
                height: 300.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        // The group's OWN arena id (the natural-body publish is keyed by the
        // group, `owner_id` — NOT the body). `WidgetApp::new` eagerly inserted
        // the group as MAIN's root.
        let group_id = harness
            .app()
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime")
            .root()
            .expect("MAIN root is the DisclosureGroup id");

        // The SAME `Signal<f32>` the group self-registered into the arena's
        // natural-body-height registry (`register_drop_targets`). Reading it
        // back via the arena's `pub` getter is the change-guard probe: the
        // runtime `set`s THIS signal (clone-shares-state) on a genuine change.
        let signal_probe = harness
            .app()
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime")
            .arena()
            .natural_body_height_signal(group_id)
            .expect(
                "the mounted DisclosureGroup must have self-registered its natural-body \
                 Signal<f32> into the arena registry from register_drop_targets — if this \
                 is None the registry/self-registration was reverted",
            );

        // ── Install the subscriber AFTER construction (which does not tick),
        //    BEFORE the first tick, so the captured window is exactly the
        //    first real solve. ─────────────────────────────────────────────
        let test_sub = TestSubscriber::install();

        // ── Pass 1: the first real solve. The natural-measure pass solves the
        //    body cap-free; the runtime resolves the registry Signal and
        //    publishes the natural height inside the traced event (0.0 →
        //    natural_h is a genuine change, so it fires exactly once). ───────
        let _ = harness.tick();

        let records_after_pass1 = test_sub.subscriber().records();
        let events_pass1 = natural_body_events_for(&records_after_pass1, group_id);

        // ── CONTRACT 1 (traced attribution): EXACTLY one event, keyed to the
        //    group, carrying a finite strictly-positive natural height. ─────
        assert_eq!(
            events_pass1.len(),
            1,
            "[unit runtime-publish-traced-event] the first solve of an initially-expanded \
             DisclosureGroup with a non-empty body must emit EXACTLY ONE \
             `{EVENT_NAME}` event attributed to the group (WidgetId={}), got {}. \
             0 = the traced runtime publish / arena registry was reverted (or the natural \
             body never solved); >1 = the change guard is missing (a single solve fired the \
             publish more than once). Do NOT relax to `>= 1`.",
            group_id.raw().get(),
            events_pass1.len(),
        );

        let natural_h = natural_h_of(events_pass1[0]).expect(
            "the natural-body event must carry a `natural_h` F64 field (the §15.3 \
             spelling); if absent the trace event lost its payload",
        );
        assert!(
            natural_h.is_finite() && natural_h > 0.0,
            "[unit runtime-publish-traced-event] the published `natural_h` must be finite \
             and strictly positive (a non-empty body has real content height), got \
             {natural_h}. A non-finite / <= 0 value means the finiteness guard was reverted \
             or a degenerate solve leaked through.",
        );

        // The published value must equal what actually reached the registered
        // Signal (the runtime `set` the same Signal the event describes).
        let signal_after_pass1 = signal_probe.peek();
        assert!(
            (f64::from(signal_after_pass1) - natural_h).abs() < 1.0,
            "[unit runtime-publish-traced-event] the arena-registered Signal<f32> value \
             ({signal_after_pass1}) must match the traced `natural_h` ({natural_h}) after \
             pass 1 — the traced event and the Signal::set must describe the SAME publish. \
             A mismatch means the event and the set diverged.",
        );

        // ── CONTRACT 3 (behavioral freeze backstop): the initially-expanded
        //    group SHOWS its body. Settle the snap over a couple more ticks
        //    (reduce-motion → snap), then the rendered body height is non-zero.
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let body_height = live_body_height(&harness, group_id);
        assert!(
            body_height > 0.0,
            "[unit runtime-publish-traced-event] an initially-expanded DisclosureGroup must \
             SHOW its body — rendered body height must be > 0 after the solve settles, got \
             {body_height}. Height 0 is the P4.15.15 freeze the natural-body publish + the \
             subscribing root_effect's wake exist to prevent (ADR §(f) / Fix A).",
        );

        // ── CONTRACT 2 (change-guard / no-spurious-set): a STEADY pass with
        //    nothing dirtied fires NO further event and does NOT move the
        //    Signal. Baseline the counters just before an isolated steady
        //    tick, then diff. ───────────────────────────────────────────────
        let signal_before_steady = signal_probe.peek();
        let events_before_steady =
            natural_body_events_for(&test_sub.subscriber().records(), group_id).len();

        let _ = harness.tick();

        let events_after_steady =
            natural_body_events_for(&test_sub.subscriber().records(), group_id).len();
        let steady_event_delta = events_after_steady - events_before_steady;
        let signal_after_steady = signal_probe.peek();

        assert_eq!(
            steady_event_delta, 0,
            "[unit runtime-publish-traced-event] a STEADY no-change solve must emit ZERO \
             further `{EVENT_NAME}` events (the runtime's > 0.5px change guard rejects the \
             identical natural height), got {steady_event_delta}. A non-zero delta means the \
             change guard was dropped — the publish would fire a redundant Signal::set every \
             pass, spuriously waking the subscribing effect and breaking byte-exact goldens.",
        );
        assert_eq!(
            signal_after_steady, signal_before_steady,
            "[unit runtime-publish-traced-event] the arena-registered Signal<f32> value must \
             be UNCHANGED across a steady no-change pass (before = {signal_before_steady}, \
             after = {signal_after_steady}) — a redundant Signal::set on an identical extent \
             is the exact spurious wake the change guard forbids.",
        );

        openapp_widget::animation::set_reduce_motion_for_test(false);
        let _ = expanded;
    });
}
