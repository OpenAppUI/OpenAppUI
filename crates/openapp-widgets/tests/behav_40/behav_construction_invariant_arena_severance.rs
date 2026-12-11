//! INTENTIONAL RED — construction-invariant BEHAVIORAL witness for Phase 7.3
//! (Arena-sole-owner, Tier 2) — architectural_debt Entry 1, entry T2-0.
//!
//! ════════════════════════════════════════════════════════════════════════════
//! EXPECTED TO FAIL until phase7.3 p7-3-00b (POC greens it on the POC widget) /
//! p7-3-01 (T2-1 generalizes to the migrated widgets). RED ON PURPOSE AT HEAD.
//! ════════════════════════════════════════════════════════════════════════════
//!
//! ## What this pins (the construction INVARIANT, read off the LIVE arena)
//!
//! T2-0 (owner ruling 2026-07-09, Option A — ambient build-cx) makes children
//! exist only as arena ids that CONSTRUCTION inserts through the
//! `WidgetArena::insert_dyn` funnel. The behavioral consequence — the invariant
//! this witness pins — is: **a wrapper's child is reachable via the live
//! `children()` walk immediately after construction, with ZERO harness ticks,
//! i.e. before any register / paint / dispatch / rebuild pass.**
//!
//! Subject: a `BadgedWidget` (`crates/openapp-widgets/src/badge.rs:706`) wrapping
//! a `text("marker")`. `BadgedWidget` is a textbook Entry-1 severer — it inherits
//! the default no-op `register_children` (openapp-widget `widget.rs`) and
//! inline-paints its inner via `self.inner.paint` (badge.rs:720), so the inner
//! is NEVER handed to `arena.insert_dyn`: it gets no arena id and no reachable
//! entry. Mounted as the app body, `WidgetApp::new` inserts the `BadgedWidget`
//! and `set_root`s it at construction, but the inner `Text` is severed →
//! `find_by_type_name(arena, root, "Text")` is `None`.
//!
//! ## Paired zero-tick CONTROL (attributes the RED to severance, not timing)
//!
//! `construction_control_bare_text_reachable_at_zero_ticks` mounts a bare
//! `text("marker")` as the root and asserts it IS reachable at ZERO ticks —
//! `WidgetApp::new` runs `insert_dyn` + `set_root` at construction, so the arena
//! id is established before any tick. Because the control is GREEN at zero ticks,
//! the subject's RED is attributable to the wrapper's severance, NOT to
//! harness-timing (the missing tick).
//!
//! ## Distinguished from the 25 existing severance reds
//!
//! The `behav_*_arena_severance.rs` battery reds `tick_n(2)` before walking the
//! arena. THIS witness ticks ZERO times: it asserts that CONSTRUCTION ALONE (the
//! `insert_dyn` inside `WidgetApp::new`) establishes the child's arena id — the
//! stronger claim that a registration-at-construction model satisfies. Either the
//! ambient-cx self-insert OR a Container-style synchronous `register_children`
//! drain fired during `WidgetApp::new`'s construction-time `insert_dyn` (the
//! coexistence path) greens it — this behavioral witness does NOT distinguish the
//! two; the ambient-cx *surface* itself is pinned by the source-presence sibling
//! `construction_api_present_arena_severance.rs`, not by this file. It is
//! band-aid-immune: it reads the genuine reachability off the
//! live `rt.arena()` `children()` walk (never a return-value / trace / flag
//! proxy), reusing the suite's `find_by_type_name` helper + `common::on_main`.
//!
//! ## Compiles TODAY; RED TODAY
//!
//! Uses today's `WidgetApp::new_once(Box::new(...))` API (compiles now). RED now
//! because the severer never registers its child at construction. Greens at
//! p7-3-00b when the POC widget's construction self-inserts its inner through the
//! `arena.insert_dyn` funnel (storing/yielding it as a `Child` id), generalized
//! by T2-1 (p7-3-01) across the migrated widgets.
//!
//! ## AP#18 revert-replay note
//!
//! When the POC widget's construction self-inserts its child, the subject flips
//! GREEN. Reverting that construction self-insert (back to the inline-paint,
//! no-register severer) must RE-RED this witness — that is the falsifiable
//! acceptance gate.
//!
//! ## House rules for this file
//!
//! DO NOT delete this witness. DO NOT `#[ignore]` it. DO NOT weaken/invert the
//! assertions. Its RED status is INTENTIONAL and is the entire mechanism — NOT a
//! CI failure to be "fixed" by editing the test. Green it ONLY by landing the
//! real construction wiring p7-3-00b / p7-3-01 specify.
//!
//! ## Registry
//!
//! docs/build/phase7.3-arena-ownership/INDEX.md

#![forbid(unsafe_code)]
#![allow(clippy::type_complexity)]

#[allow(unused_imports)]
use openapp_widgets_testkit as common;

use common::on_main;

use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::WindowId;
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{text, Badge, WidgetBadge};

// ─────────────────────────────────────────────────────────────────────────────
// Shared helper — verbatim from the severance suite (`behav_dialog_arena_severance.rs`)
// ─────────────────────────────────────────────────────────────────────────────
fn text_reachable_at_zero_ticks(body: impl FnOnce() -> Box<dyn Widget>) -> bool {
    let app = WidgetApp::new_once(|| WidgetApp::root(body()));
    let harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = DEFAULT_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    // ZERO ticks on purpose — see the fn doc.
    let rt = harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime present");
    let root = rt.root().expect("root mounted in WidgetApp::new");
    // The `Ref` guard is a tail-expression temporary; since edition 2024 it
    // drops before the fn locals (the p7-3-01b `let` binding that used
    // to force that order is no longer needed).
    {
        // mounted: inspect registration reachability independently of layout and visibility.
        rt.find(
            openapp_platform::query::Query::type_name("Text")
                .in_subtree(root)
                .mounted(),
        )
        .first()
        .copied()
    }
    .is_some()
}

// ═════════════════════════════════════════════════════════════════════════════
// CONTROL — zero-tick reachability of a directly-mounted leaf  ·  EXPECTED GREEN
// ═════════════════════════════════════════════════════════════════════════════

/// EXPECTED GREEN (control) — a bare `text("marker")` mounted as the app root IS
/// reachable via the live arena `children()` walk with ZERO harness ticks:
/// `WidgetApp::new` inserts it + `set_root`s it at construction. This anchors the
/// subject RED to the wrapper's severance rather than to the missing tick.
#[test]
fn construction_control_bare_text_reachable_at_zero_ticks() {
    let found = on_main(|| text_reachable_at_zero_ticks(|| Box::new(text("marker"))));
    assert!(
        found,
        "control: a bare Text mounted as root must be reachable via the live \
         arena children() walk with ZERO harness ticks — `WidgetApp::new` runs \
         `insert_dyn` + `set_root` at construction, so the arena id exists before \
         any register / paint / dispatch pass. If THIS control fails, the RED \
         subject below is not attributable to severance — it would be a \
         harness-timing artifact instead."
    );
}

// ═════════════════════════════════════════════════════════════════════════════
// SUBJECT — the construction invariant on a severer  ·  EXPECTED RED (severance)
// ═════════════════════════════════════════════════════════════════════════════

/// EXPECTED RED (severance / construction-invariant) — the `Text` inner of a
/// `BadgedWidget` is NOT reachable via the live arena `children()` walk at ZERO
/// harness ticks: `BadgedWidget` inherits the default no-op `register_children`
/// and inline-paints `self.inner` (badge.rs:720), so the inner is never inserted
/// → no arena id → unreachable. The paired control is GREEN at zero ticks, so
/// this RED is attributable to the wrapper's severance, not harness timing.
/// Greens at p7-3-00b when the POC widget's construction self-inserts its inner
/// through the `arena.insert_dyn` funnel (storing/yielding it as a `Child` id).
#[test]
fn construction_invariant_badged_inner_reachable_at_zero_ticks() {
    let found = on_main(|| {
        // `text(...).badge(...)` yields a `BadgedWidget<Text>` — a textbook
        // Entry-1 severer (default no-op `register_children` + inline
        // `self.inner.paint`). Its inner `Text` is held by value and never
        // handed to `arena.insert_dyn`.
        text_reachable_at_zero_ticks(|| {
            let subject = text("marker").badge(Badge::dot());
            Box::new(subject)
        })
    });
    assert!(
        found,
        "SEVERANCE / CONSTRUCTION-INVARIANT: the Text inner of a BadgedWidget \
         must be reachable via the live arena children() walk with ZERO harness \
         ticks — CONSTRUCTION ALONE (the `insert_dyn` inside `WidgetApp::new`) \
         must establish the inner's arena id, before any register / paint / \
         dispatch / rebuild pass. Today BadgedWidget keeps the default no-op \
         `register_children` and inline-paints `self.inner` (badge.rs:720), so \
         the inner Text is never inserted → no arena id → unreachable. The paired \
         control `construction_control_bare_text_reachable_at_zero_ticks` is \
         GREEN, so this RED is attributable to the wrapper's severance, NOT \
         harness timing. FIX (phase7.3 T2-0 POC p7-3-00b, generalized by T2-1 \
         p7-3-01): the wrapper's construction self-inserts its inner through the \
         ambient build-cx `arena.insert_dyn` funnel and stores/yields it as a \
         `Child` id. AP#18: reverting that construction self-insert re-REDs this. \
         Registry: docs/build/phase7.3-arena-ownership/INDEX.md."
    );
}
