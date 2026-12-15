//! P4.7.6 — AP#15 RED pixel-witness: the reconciled `install_devtools()`
//! / `install_devtools_with(config)` entry-point pair each produces a
//! *rendering* inspector whose documented default view (the Frame Flame
//! Graph) actually paints pixels into the window body.
//!
//! # The card this proves
//!
//! P4.7.6 reconciles ambiguity A1 — the C28-vs-HEAD signature
//! contradiction. CRATES.md Crate 0c (L286/L339) freezes a no-arg
//! `install_devtools()` as the v0.1-stable zero-ceremony entry point and
//! CRATES.md L289 documents `install_devtools_with(config)` as the
//! configure-then-open variant, with the documented relationship
//! `install_devtools() ≡ install_devtools_with(DevToolsConfig::default())`.
//!
//! At HEAD (`681f177`) the crate exposes a *single* install entry point
//! with the WRONG signature — `pub fn install_devtools(config:
//! DevToolsConfig) -> Result<DevToolsWindowId, InstallError>`
//! (`inner/window.rs:240`) — and `install_devtools_with` does not exist
//! anywhere in `crates/openapp-devtools/src/` (C29 RED).
//!
//! # Why this is a PIXEL WITNESS, not a mechanism witness
//!
//! The C28/C29 guards
//! (`spec_red_arch-s15-devtools-window-views_2.rs:457`,
//! `spec_red_arch-s15-devtools-window-views_1.rs:234`) are
//! source-presence checks (normalized-source string match) — the
//! conformance floor. They prove the *symbols* exist but NOT that
//! calling them yields a *working, rendering* inspector. Per the
//! Phase-4.4 Panes-as-Widgets BINDING and the phase pixel-witness
//! doctrine, a green-but-broken entry point (e.g. one that installs a
//! subscriber but whose default view never paints) must still be caught
//! by a rendered-output witness.
//!
//! These two tests are that witness. Each:
//!   1. Installs the subscriber through the NEW reconciled entry point
//!      (`install_devtools()` no-arg in witness #1;
//!      `install_devtools_with(DevToolsConfig::default())` in witness #2)
//!      — so the canonical SHARED subscriber's 10k ring is live and
//!      `with_current_subscriber` can read the per-widget paint records.
//!   2. Constructs the real `DevToolsRoot` and drives ONE production-
//!      shape frame through `HeadlessHarness::new(WidgetApp::new(...),
//!      DEFAULT_SIZE)` → `harness.tick()` (→ `WidgetApp::draw` →
//!      `Runtime::layout` → `Runtime::paint` → `paint_subtree` recursive
//!      `Widget::children` walk). This is the documented production-shape
//!      drive — NO `open_secondary_window` (documented blind spot).
//!   3. Reads the trace ring's per-widget `widget::paint` companion-Event
//!      records and asserts WHICH pane actually drew pixels into the
//!      window body — the FrameFlameGraphPane paints with
//!      `fill_pixel_count >= 1` and the EventLogPane does NOT paint.
//!
//! The assertion is bound to RENDERED OUTPUT through a driven frame; it
//! is NEVER "the install span fired" / "the signal flipped". The
//! "only the active pane paints" contract (P4.27c-2 fix1) makes the
//! ABSENCE of EventLogPane a real rendered fact, not an inference.
//!
//! # Why RED at HEAD (the documented spec-gap — A1 / C28 / C29)
//!
//! RED at HEAD for THIS card's gap: the entry points these witnesses
//! call DO NOT EXIST at HEAD.
//!   - witness #1 references the no-arg `install_devtools()` — at HEAD
//!     `install_devtools` takes a `DevToolsConfig` argument
//!     (`inner/window.rs:240`), so a zero-argument call is a type error
//!     (E0061: this function takes 1 argument but 0 arguments were
//!     supplied). There is NO no-arg entry point to exercise.
//!   - witness #2 references `install_devtools_with` — at HEAD no such
//!     function exists in `crates/openapp-devtools/src/` (E0425/E0433:
//!     cannot find function `install_devtools_with`).
//!     A signature-reconciliation card delivers a *new callable surface*;
//!     the only way to exercise an entry point that does not yet exist is to
//!     reference it, so the diagnostic-first RED is the unresolved reference
//!     to the not-yet-shipped symbol. This is the card's actual gap (A1: the
//!     divergent install signature), not an unrelated failure.
//!
//! The test goes GREEN only when P4.7.6 Step 1-3 land: split the entry
//! point into a no-arg `install_devtools()` thin wrapper delegating to
//! `install_devtools_with(DevToolsConfig::default())`, re-export both
//! (`lib.rs` + umbrella), and rewire callers. Once both symbols exist,
//! the rendered FrameFlameGraph-is-default assertion (which is already
//! GREEN-able post-P4.7.0) confirms BOTH entry points yield a rendering
//! inspector — and witness #2 confirms the configure-then-open variant
//! at the default config renders the IDENTICAL default view as the
//! zero-arg path.
//!
//! No `open_secondary_window` is used: the witnesses ride the in-process
//! production paint walk through the `HeadlessHarness`, the same proven
//! shape as `p4_7_0_default_view_pixel_witness.rs`.

#![forbid(unsafe_code)]

// NOTE: `install_devtools` is imported with NO call-arg expectation —
// witness #1 calls it with zero arguments (the reconciled no-arg shape).
// `install_devtools_with` does not exist at HEAD; importing it is part of
// what makes this file RED (unresolved import) until P4.7.6 lands.
use openapp_devtools::{install_devtools, install_devtools_with, DevToolsConfig, DevToolsRoot};

use openapp_geo::WidgetId;
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::WindowId;
use openapp_trace::{OwnedFieldValue, TraceKind};
use openapp_widget::WidgetApp;
use std::num::NonZeroU64;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// The two pane `type_name` strings these witnesses discriminate
/// between. Source of truth: each pane Widget's `Widget::type_name`
/// impl — `FrameFlameGraphPane` (`flame_graph.rs`), `EventLogPane`
/// (`event_log.rs`). `FrameFlameGraphPane` is `TAB_LABELS[1]`, the
/// §15.5-mandated default view; `EventLogPane` is `TAB_LABELS[0]`.
const FRAME_FLAME_GRAPH_PANE: &str = "FrameFlameGraphPane";
const EVENT_LOG_PANE: &str = "EventLogPane";

/// All 8 canonical pane `type_name` strings, in `active_tab` order, so
/// "some pane painted" can be recognized robustly (defensive guard
/// against a silently-broken harness/filter that would otherwise make
/// the EventLog-absent assertion pass vacuously).
const PANE_TYPE_NAMES: [&str; 8] = [
    "EventLogPane",            // 0 — EventLog
    "FrameFlameGraphPane",     // 1 — FrameFlameGraph — §15.5 default
    "SignalBacktracePane",     // 2 — SignalBacktrace
    "HitTestPaneWidget",       // 3 — HitTest
    "HitTestReplayPaneWidget", // 4 — HitTestReplay
    "DirtyDiffPaneWidget",     // 5 — DirtyDiff
    "SignalGraphPaneWidget",   // 6 — SignalGraph
    "RepaintChainPaneWidget",  // 7 — RepaintChain
];

/// One painted-pane observation extracted from the trace ring for a
/// single frame: the pane's resolved `type_name` plus the real pixel
/// work (`fill_pixel_count`) the runtime attributed to that pane's
/// `paint()` body during the frame.
struct PanePaint {
    type_name: String,
    fill_pixel_count: u64,
}

/// Drive ONE paint frame through the production runtime path for a
/// freshly-constructed `DevToolsRoot` — WITHOUT calling `set_active_tab`
/// — and return the list of pane paints the trace ring shows occurred
/// during this frame (post-`baseline` records).
///
/// Mirrors `default_view_pane_paints` in
/// `p4_7_0_default_view_pixel_witness.rs`: it exercises the CONSTRUCTED
/// DEFAULT view, the user-visible "what pane does a freshly-opened
/// DevTools window show". The caller installs the subscriber through the
/// reconciled entry point under test BEFORE invoking this, so the
/// SHARED subscriber's ring captures the paint records.
fn default_view_pane_paints() -> Vec<PanePaint> {
    let root = || {
        WidgetApp::root(openapp_widget::build_arena::paint_build(|| {
            DevToolsRoot::new_for_test(
                openapp_platform::WindowId::MAIN,
                openapp_platform::WindowId::MAIN,
            )
        }))
    };
    let app = openapp_devtools::in_instrument_palette(WidgetApp::new(root));
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = DEFAULT_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };

    // Snapshot the ring's record count BEFORE the frame so we compute the
    // delta caused by THIS tick (the shared subscriber accumulates across
    // all tests in the process — install_devtools' OnceLock idempotency).
    let baseline =
        openapp_devtools::with_current_subscriber(|sub| sub.records().count()).unwrap_or(0);

    // Drive one production frame:
    //   App::draw(MAIN, ...) → Runtime::layout → Runtime::paint →
    //   paint_subtree(root) → paint_subtree(active_pane via children()).
    let _ = harness.tick();

    let runtime = harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("WidgetApp::new always seeds the MAIN runtime");
    let arena = runtime.arena();

    openapp_devtools::with_current_subscriber(|sub| {
        sub.records()
            .skip(baseline)
            // COMPANION Event record (runtime.rs widget::paint emit), NOT
            // the unconditional SpanEnter — the Event carries the
            // per-widget `fill_pixel_count` delta, so it witnesses REAL
            // drawing (a pane that is merely WALKED shows fill 0).
            .filter(|r| r.kind == TraceKind::Event && r.name == "widget::paint")
            .filter_map(|r| {
                let widget_id_field = r.fields.iter().find_map(|(k, v)| {
                    if k == "widget_id" {
                        if let OwnedFieldValue::U64(n) = v {
                            return NonZeroU64::new(*n);
                        }
                    }
                    None
                })?;
                let fill_pixel_count = r
                    .fields
                    .iter()
                    .find_map(|(k, v)| {
                        if k == "fill_pixel_count" {
                            if let OwnedFieldValue::U64(n) = v {
                                return Some(*n);
                            }
                        }
                        None
                    })
                    .unwrap_or(0);
                let widget_id = WidgetId::from_raw(widget_id_field);
                let widget = arena.get(widget_id)?;
                let name = widget.type_name();
                if PANE_TYPE_NAMES.contains(&name) {
                    Some(PanePaint {
                        type_name: name.to_string(),
                        fill_pixel_count,
                    })
                } else {
                    None
                }
            })
            .collect::<Vec<PanePaint>>()
    })
    .unwrap_or_default()
}

/// Assert that a driven production-shape frame painted the Frame Flame
/// Graph (the §15.5 default view) into the window body and did NOT paint
/// the Event Log — the rendered fact that proves the inspector the entry
/// point installed actually renders its documented default.
fn assert_default_view_renders_frame_flame_graph(entry_point_label: &str) {
    let painted = default_view_pane_paints();
    let painted_names: Vec<&str> = painted.iter().map(|p| p.type_name.as_str()).collect();

    // Defensive guard against a vacuously-passing test: SOME pane must
    // have painted through the runtime walk. If zero panes are recorded
    // the harness/filter is broken and the EventLog-absent assertion
    // would pass for the wrong reason.
    assert!(
        !painted.is_empty(),
        "[{entry_point_label}] no DevTools pane painted through the production runtime walk — \
         the harness/filter is broken, not the entry-point default-view behavior. \
         Painted list: {painted_names:?}"
    );

    // (1) The §15.5 default view is the pane actually DRAWING PIXELS into
    //     a freshly-opened DevTools window body installed via the
    //     reconciled entry point.
    let flame_fill: u64 = painted
        .iter()
        .filter(|p| p.type_name.as_str() == FRAME_FLAME_GRAPH_PANE)
        .map(|p| p.fill_pixel_count)
        .sum();
    assert!(
        flame_fill >= 1,
        "[P4.7.6 / {entry_point_label}] the reconciled entry point must yield a RENDERING \
         inspector: a freshly-constructed DevToolsRoot driven through the production frame must \
         PAINT the Frame Flame Graph pane (the §15.5 default view) into the window body — expected \
         {FRAME_FLAME_GRAPH_PANE} with fill_pixel_count >= 1, got fill={flame_fill}. \
         Painted list: {painted_names:?}"
    );

    // (2) The window does NOT open on Event Log. With the "only the
    //     active pane paints" contract the ABSENCE of EventLogPane in the
    //     frame's painted-pane records is a real rendered fact.
    let event_log_painted = painted
        .iter()
        .any(|p| p.type_name.as_str() == EVENT_LOG_PANE);
    assert!(
        !event_log_painted,
        "[P4.7.6 / {entry_point_label}] the inspector installed via the reconciled entry point \
         must NOT open on the Event Log: {EVENT_LOG_PANE} painted into the window body on the \
         default frame. §15.5 mandates the Frame Flame Graph (TAB_LABELS[1]) as the default view. \
         Painted list: {painted_names:?}"
    );
}

// AP#15 RED pixel-witness #1 for P4.7.6. RED at HEAD: the no-arg
// `install_devtools()` does not exist (HEAD `install_devtools` takes a
// `DevToolsConfig` arg, inner/window.rs:240), so the zero-argument call
// below is a type error and the file does not compile. GREEN when Step 1
// adds the no-arg `install_devtools()` wrapper and the rendered
// FrameFlameGraph-is-default assertion holds (post-P4.7.0).
#[test]
fn witness_install_devtools_no_arg_renders_default_flame_graph() {
    on_main(|| {
        // The card's deliverable: the v0.1-stable zero-ceremony entry
        // point. Calling it installs the canonical SHARED subscriber so
        // the production-shape paint walk's records are captured.
        let _handle = install_devtools();

        assert_default_view_renders_frame_flame_graph("install_devtools()");
    });
}

// AP#15 RED pixel-witness #2 for P4.7.6. RED at HEAD: `install_devtools_with`
// does not exist anywhere in crates/openapp-devtools/src/ (C29 RED), so
// the reference below is an unresolved-import / unknown-function error and
// the file does not compile. GREEN when Step 1 adds `install_devtools_with`
// + the re-exports, proving the configure-then-open variant at the default
// config renders the IDENTICAL default view as the zero-arg path
// (install_devtools() ≡ install_devtools_with(DevToolsConfig::default()),
// CRATES.md L289).
#[test]
fn witness_install_devtools_with_default_matches_no_arg() {
    on_main(|| {
        // The configure-then-open variant at the DEFAULT config — the
        // documented behavioral equivalent of the no-arg path.
        let _handle = install_devtools_with(DevToolsConfig::default());

        assert_default_view_renders_frame_flame_graph(
            "install_devtools_with(DevToolsConfig::default())",
        );
    });
}
