// UN-QUARANTINED by P4.7.7 (this card lands the ChromeJson surface):
// `install_chrome_json_file` + `ChromeJsonFileHandle` +
// `ChromeJsonFileSubscriber` now exist in `openapp-devtools`, so the witnesses
// below compile and assert. The `#![cfg(any())]` compile-out line is deleted
// as part of this card's wiring (the gap it guarded is now closed).
//! P4.7.7 — AP#15 RED artifact-witnesses for the ChromeJson v0.1 surface:
//! `install_chrome_json_file` + `ChromeJsonFileSubscriber` +
//! `ChromeJsonFileHandle` (RAII Drop) — the on-disk Chrome Trace Event
//! Format file is the user-visible deliverable, and these witnesses prove
//! the **bytes on disk** (driven by the real producer) parse to a real
//! span tree, NOT that "the subscriber's `on_trace` fired".
//!
//! # The card this proves (P4.7.7)
//!
//! CRATES.md Crate 0c (L301/L303) freezes the v0.1-stable surface:
//!   pub fn install_chrome_json_file<P: AsRef<Path>>(path: P) -> ChromeJsonFileHandle;
//!   pub struct ChromeJsonFileHandle { /* RAII; stops the writer thread + flushes on drop */ }
//! and ARCH §15.4 (Built-in subscribers; the wire-format block drifted to
//! live ~L6120-6140 under the Phase 5.0 async fold — grep
//! `"^\*\*Wire format (committed):\*\*"`) gives the behavioral
//! contract: a `ChromeJsonFileSubscriber` that writes the trace stream as
//! **newline-delimited JSON, one `TraceEvent` object per line, no enclosing
//! array, no trailing comma**, with `name` / `cat` / `ph` / `ts` (µs) /
//! `dur` / `pid:1` / `tid:1` / `args` / `id`, records emitted on `SpanExit`
//! (collapsed `"X"` complete events) and on `Event` (`"i"` instants),
//! buffered (64 KB) and flushed every 100ms **or on Drop** by a background
//! thread fed via channel-poll (§13.3). CRATES.md L333: "If Perfetto can't
//! load the output, the output is wrong."
//!
//! # Why RED at HEAD (the documented spec-gap — A2 / C31 / C32 / C33)
//!
//! At the P4.7.7 base (post-async-fold HEAD `34c0564`, with
//! `phase-5-0-shipped` as ancestor) NONE of the four ChromeJson symbols
//! exist in
//! `crates/openapp-devtools/src/` (verified by grep — no `chrome_json`
//! module, no `install_chrome_json_file` fn, no `ChromeJsonFileSubscriber`
//! / `ChromeJsonFileHandle` type) and `log` is absent from the devtools
//! `[dependencies]`. Therefore each witness below references a symbol that
//! DOES NOT EXIST at HEAD — the test binary CANNOT COMPILE against the HEAD
//! crate. That non-compile IS the empirical proof of THIS card's gap: there
//! is no ChromeJson surface producing a Perfetto-loadable on-disk artifact
//! from the real producer. The witnesses go GREEN only when P4.7.7 lands
//! `install_chrome_json_file` returning a `ChromeJsonFileHandle` whose
//! `Drop` joins+flushes the writer thread, and the subscriber serializes
//! real driven traces to the §15.4 wire format. Same diagnostic-first AP#15
//! shape as P4.7.6 (whose witness references the not-yet-existing
//! `install_devtools_with`).
//!
//! # Why this is an ARTIFACT (rendered-output) witness, not a mechanism one
//!
//! The ChromeJson surface has no pane/pixel of its own; per the phase
//! doctrine (exactly as P4.7.11's non-degenerate dump TEXT is its
//! acceptance) the **on-disk `.json` file IS the rendered output**. Each
//! witness drives a PRODUCTION-SHAPE frame
//! (`HeadlessHarness::new(WidgetApp::new(Box::new(openapp_widget::build_arena::paint_build(DevToolsRoot::new))),
//! DEFAULT_SIZE)` → `harness.tick()` → `WidgetApp::draw` → `Runtime::tick`)
//! so the REAL framework emit sites (`frame`, `layout::solve`/`layout::commit`,
//! `widget::paint`, …) fire real `Trace`s through the installed ChromeJson
//! subscriber — never a hand-synthesized `Trace` fed to the subscriber
//! directly, never `open_secondary_window` (the documented blind spot).
//! Then it `drop`s the handle (forcing the RAII flush) and reads the bytes
//! BACK off disk through a minimal newline-delimited-JSON parser, asserting
//! the recovered span tree is non-degenerate + well-formed. A
//! `ChromeJsonFileSubscriber` that compiled but wrote malformed/empty JSON,
//! or a `Drop` that never flushed, would satisfy the C31-C33 source-presence
//! floor yet FAIL every witness here — that is the green-but-broken gap the
//! doctrine guards against, and these witnesses close it.

#![forbid(unsafe_code)]

use openapp_devtools::{
    install_chrome_json_file, install_devtools_with, with_current_subscriber, ChromeJsonFileHandle,
    DevToolsConfig, DevToolsRoot,
};
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::WindowId;
use openapp_widget::WidgetApp;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ─── Minimal newline-delimited-JSON reader (NO serde) ────────────────────
//
// The §15.4 wire format is a flat object per line — so a tiny hand-rolled
// reader is sufficient to prove "Perfetto could load this". We do NOT
// validate every Chrome semantic; we assert the load-bearing facts: each
// non-empty line is a `{ ... }` object (no enclosing array / trailing
// comma), carrying the committed scalar fields, and at least one is a
// `frame`-named `"X"` complete event produced by the driven runtime.

/// One parsed Trace Event line — only the fields the §15.4 contract pins.
#[derive(Debug, Clone, Default)]
struct ChromeEvent {
    name: Option<String>,
    ph: Option<String>,
    ts: Option<i64>,
    dur: Option<i64>,
    pid: Option<i64>,
    tid: Option<i64>,
    has_args: bool,
}

/// Extract the string value of a top-level `"key": "value"` pair, if the
/// value is a JSON string. Naive but sufficient for the flat §15.4 object.
fn json_str_field(line: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let kpos = line.find(&needle)?;
    let after = &line[kpos + needle.len()..];
    let colon = after.find(':')?;
    let rest = after[colon + 1..].trim_start();
    let mut chars = rest.char_indices();
    // value must be a quoted string
    if chars.next()?.1 != '"' {
        return None;
    }
    let mut out = String::new();
    let mut escaped = false;
    for (_, c) in chars {
        if escaped {
            out.push(c);
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == '"' {
            return Some(out);
        } else {
            out.push(c);
        }
    }
    None
}

/// Extract the integer value of a top-level `"key": <int>` pair.
fn json_int_field(line: &str, key: &str) -> Option<i64> {
    let needle = format!("\"{key}\"");
    let kpos = line.find(&needle)?;
    let after = &line[kpos + needle.len()..];
    let colon = after.find(':')?;
    let rest = after[colon + 1..].trim_start();
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || c == '-'))
        .unwrap_or(rest.len());
    rest[..end].parse::<i64>().ok()
}

fn parse_chrome_event(line: &str) -> ChromeEvent {
    ChromeEvent {
        name: json_str_field(line, "name"),
        ph: json_str_field(line, "ph"),
        ts: json_int_field(line, "ts"),
        dur: json_int_field(line, "dur"),
        pid: json_int_field(line, "pid"),
        tid: json_int_field(line, "tid"),
        has_args: line.contains("\"args\""),
    }
}

/// Parse the written file as newline-delimited JSON; assert the framing
/// contract (no enclosing array, no trailing comma) and return the parsed
/// events. Panics with a diagnostic if the framing is violated.
fn parse_ndjson_file(path: &std::path::Path) -> Vec<ChromeEvent> {
    let bytes = std::fs::read(path)
        .unwrap_or_else(|e| panic!("ChromeJson artifact unreadable at {path:?}: {e}"));
    let text = String::from_utf8(bytes).expect("ChromeJson artifact must be valid UTF-8");
    let trimmed = text.trim_start();
    assert!(
        !trimmed.starts_with('['),
        "§15.4 wire format is newline-delimited JSON with NO enclosing array, \
         but the file begins with '[' (file: {path:?})"
    );
    let mut events = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        assert!(
            line.starts_with('{') && line.ends_with('}'),
            "§15.4 wire format is one `TraceEvent` object per line (no trailing \
             comma, no array wrapper), but found a non-object line: {line:?}"
        );
        assert!(
            !line.ends_with("},"),
            "§15.4 wire format forbids a trailing comma between records, found: {line:?}"
        );
        events.push(parse_chrome_event(line));
    }
    events
}

/// A process-unique temp path so parallel test binaries / re-runs don't
/// collide. Avoids adding a `tempfile` dev-dep (the witness must compile
/// against the existing dev-dep set so its ONLY build failure at HEAD is
/// the missing ChromeJson production surface).
fn unique_tmp_json(tag: &str) -> PathBuf {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    std::env::temp_dir().join(format!("openapp_p4_7_7_{tag}_{pid}_{n}.json"))
}

/// Drive ONE production-shape frame through a `DevToolsRoot` root so the
/// real runtime emit sites fire (`frame` + `layout::solve`/`layout::commit` +
/// `widget::paint` descendants; ADR §(g)). Identical drive shape to the P4.4 flame
/// witness + P4.7.0 default-view witness — never `open_secondary_window`,
/// never a hand-built `Trace`.
fn drive_one_production_frame() {
    let app = openapp_devtools::in_instrument_palette(WidgetApp::new(|| {
        WidgetApp::root(openapp_widget::build_arena::paint_build(|| {
            DevToolsRoot::new_for_test(
                openapp_platform::WindowId::MAIN,
                openapp_platform::WindowId::MAIN,
            )
        }))
    }));
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = DEFAULT_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    // App::draw(MAIN, ...) → Runtime::tick → Runtime::layout/paint →
    // paint_subtree recursive Widget::children walk. This opens a real
    // `frame` span and emits its widget descendants.
    let _ = harness.tick();
    // Drive a couple more so a COMPLETED frame (SpanEnter+SpanExit pair,
    // i.e. a "X" complete event) is guaranteed on disk, not just the
    // in-flight one. (See flame_witness.rs "in-flight-frame fact".)
    let _ = harness.tick();
    let _ = harness.tick();
    // Keep the harness alive to here so the runtime + its emit sites stay
    // installed for the whole drive.
    let _ = harness.app().runtime(WindowId::MAIN);
}

// ─── Witness #1 — real-producer → ChromeJson → file → parse-back round-trip
//
// AC-1. RED at HEAD: `install_chrome_json_file` does not exist, so this
// test cannot compile against the HEAD crate (the documented gap). When
// the surface lands, the file MUST contain ≥1 valid `TraceEvent` line and
// a `frame`-named `"X"` complete event carrying `pid:1`/`tid:1`/`ts` — the
// real-producer trace stream serialized to a Perfetto-loadable artifact.
#[test]
fn witness_chrome_json_file_round_trips_real_frame() {
    on_main(|| {
        let path = unique_tmp_json("roundtrip");

        // Install the ChromeJson file subscriber BEFORE the drive so the
        // real emit sites route through it.
        let handle: ChromeJsonFileHandle = install_chrome_json_file(&path);

        drive_one_production_frame();

        // Drop the handle → RAII stop+flush → the writer thread joins and
        // the 64 KB buffer is flushed to disk (CRATES.md L303).
        drop(handle);

        let events = parse_ndjson_file(&path);
        assert!(
            !events.is_empty(),
            "§15.4 / CRATES.md L333: a driven production frame must serialize \
             ≥1 newline-delimited TraceEvent to the ChromeJson artifact, but the \
             file at {path:?} parsed to ZERO events (degenerate/empty output)"
        );

        // Every event must carry the always-present scalar contract.
        for ev in &events {
            assert_eq!(
                ev.pid,
                Some(1),
                "§15.4: every TraceEvent has pid:1 (single-process), got {:?}",
                ev.pid
            );
            assert_eq!(
                ev.tid,
                Some(1),
                "§15.4: every TraceEvent has tid:1 (single-threaded runtime), got {:?}",
                ev.tid
            );
            assert!(
                ev.ts.is_some(),
                "§15.4: every TraceEvent has a `ts` (µs) field, missing in {ev:?}"
            );
            assert!(
                ev.name.is_some(),
                "§15.4: every TraceEvent has a `name`, missing in {ev:?}"
            );
            assert!(
                ev.has_args,
                "§15.4: every TraceEvent carries an `args` object, missing in {ev:?}"
            );
        }

        // The real producer emits a `frame` span per tick; on SpanExit it
        // collapses to ONE `"X"` complete event carrying a `dur`. Its
        // presence proves the SpanEnter+SpanExit collapse + the real-frame
        // origin (NOT a synthesized record).
        let frame_x = events
            .iter()
            .find(|e| e.name.as_deref() == Some("frame") && e.ph.as_deref() == Some("X"));
        assert!(
            frame_x.is_some(),
            "§15.4: the driven runtime's `frame` span must serialize as a \"X\" \
             complete event (collapsed SpanEnter+SpanExit), but no frame/\"X\" line \
             was found among {} parsed events: {events:?}",
            events.len()
        );
        assert!(
            frame_x.and_then(|e| e.dur).is_some(),
            "§15.4: a \"X\" complete event carries a `dur` (µs); the `frame` record \
             had none — the SpanExit duration did not reach the wire format"
        );

        let _ = std::fs::remove_file(&path);
    });
}

// ─── Witness #2 — RAII Drop flushes COMPLETELY (Drop-bound, not time-bound)
//
// AC-2. RED at HEAD: `ChromeJsonFileHandle` does not exist, so the test
// cannot name the type to drop it. When the surface lands, reading the file
// IMMEDIATELY after `drop(handle)` (no intervening sleep) MUST already show
// the driven frame's records — proving the `impl Drop` joins the writer
// thread and flushes the 64 KB buffer, rather than relying on the 100ms
// timer (if the flush were time-bound, a no-sleep read would miss them).
#[test]
fn witness_chrome_json_handle_drop_flushes_completely() {
    on_main(|| {
        let path = unique_tmp_json("dropflush");

        let handle: ChromeJsonFileHandle = install_chrome_json_file(&path);
        drive_one_production_frame();

        // NO sleep here. Drop forces the flush.
        drop(handle);

        // Read with no intervening sleep: if the flush were only on the
        // 100ms timer, the buffered last-frame records would be absent.
        let events = parse_ndjson_file(&path);
        assert!(
            !events.is_empty(),
            "CRATES.md L303 RAII contract: dropping ChromeJsonFileHandle must JOIN \
             the writer thread and FLUSH the 64 KB buffer so the artifact is COMPLETE \
             at the drop point — but an immediate (no-sleep) read of {path:?} found \
             ZERO records. A Drop that does not flush (or only the 100ms timer flushes) \
             fails this. The `impl Drop for ChromeJsonFileHandle` source-presence floor \
             (C33) is necessary but not sufficient; the Drop must actually flush."
        );
        let has_frame = events.iter().any(|e| e.name.as_deref() == Some("frame"));
        assert!(
            has_frame,
            "the last-driven frame's records must be on disk immediately after \
             drop(handle) (Drop-bound flush), but no `frame` record was present in \
             the {} events read with no sleep",
            events.len()
        );

        let _ = std::fs::remove_file(&path);
    });
}

// ─── Witness #3 — composition: installing the file dump after DevTools does
//     NOT clobber the in-window inspector (§15.6 "install both")
//
// AC-3. RED at HEAD: both `install_chrome_json_file` and the composition
// (prior-subscriber forwarding) path are absent. When the surface lands,
// installing `install_devtools()` FIRST then `install_chrome_json_file(tmp)`
// and driving a production-shape frame MUST have BOTH sinks observe it: the
// DevTools ring still grows (the in-window inspector still has live records
// to render its default FrameFlameGraph pane through a driven frame) AND the
// `.json` file contains the frame's records. Proves the §15.6 prior-subscriber
// forwarding, not a silent clobber. NEVER uses open_secondary_window.
#[test]
fn witness_chrome_json_composes_with_devtools_no_clobber() {
    on_main(|| {
        let path = unique_tmp_json("compose");

        // Install DevTools FIRST (the in-window inspector subscriber +
        // shared ring). install_devtools is the HEAD signature here; AC-3
        // is signature-agnostic (P4.7.6 may split it, either composes).
        let _ = install_devtools_with(DevToolsConfig::default());

        // Snapshot the DevTools ring length BEFORE installing the file dump
        // + driving — the shared ring accumulates across tests, so we assert
        // a DELTA (the §15.5 no-feedback delta-shape discipline).
        let before = with_current_subscriber(|sub| sub.records().count()).unwrap_or(0);

        // Now install the ChromeJson file dump SECOND. The §15.6 "install
        // both" contract requires this to forward each Trace to the prior
        // (DevTools) subscriber rather than clobber it.
        let handle: ChromeJsonFileHandle = install_chrome_json_file(&path);

        drive_one_production_frame();

        // Sink A — the DevTools ring still grew (the inspector still has
        // the driven frame's records to render its default pane). If the
        // ChromeJson install had CLOBBERED the DevTools subscriber, the
        // shared ring would NOT grow on this drive.
        let after = with_current_subscriber(|sub| sub.records().count()).unwrap_or(0);
        assert!(
            after > before,
            "§15.6 'install both': after install_devtools() THEN \
             install_chrome_json_file(), a driven frame must STILL grow the DevTools \
             ring (records {before} -> {after}). No growth means installing the file \
             dump CLOBBERED the in-window inspector subscriber — the prior-subscriber \
             forwarding is missing."
        );

        // Sink B — the file dump captured the same frame.
        drop(handle);
        let events = parse_ndjson_file(&path);
        assert!(
            events.iter().any(|e| e.name.as_deref() == Some("frame")),
            "§15.6 'install both': the ChromeJson file at {path:?} must ALSO contain \
             the driven frame's records (both sinks observe the frame), but no `frame` \
             record was found among {} events",
            events.len()
        );

        let _ = std::fs::remove_file(&path);
    });
}
