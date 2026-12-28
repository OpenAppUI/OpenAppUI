//! HARD-RED architecture-conformance guards for shard
//! `arch-s15-devtools-window-views#2`.
//!
//! Every finding in this chunk is a documented-but-missing or
//! documented-but-divergent DevTools behavior. For the `missing`
//! finding the symbol is ABSENT from `crates/openapp-devtools/src/`;
//! for the `partial` findings the owning type/function EXISTS but the
//! SPECIFIC documented field / signature / structure the spec mandates
//! is absent — so referencing the spec'd piece in compiling code is
//! impossible without breaking the crate's whole test build.
//!
//! Per the red-spec protocol both cases therefore become SOURCE-PRESENCE
//! guards: each test reads the crate's `src/` tree via `std::fs` and
//! asserts the documented symbol / signature / structure substring is
//! present. These tests COMPILE today (they touch no crate symbols, only
//! the filesystem) and FAIL today (the documented shapes are absent or
//! divergent). They turn GREEN when the feature is implemented per
//! `docs/ARCHITECTURE.md` / `docs/CRATES.md`.
//!
//! NOTE: deliberately NOT gated behind any cargo feature. A filesystem
//! scan needs no crate symbols and no feature, so these guards run under
//! the default test build (they never silently skip).

use std::fs;
use std::path::{Path, PathBuf};

// Shared signals-runtime worker-thread router. `openapp_widget::build_arena::paint_build(DevToolsRoot::new)`
// allocates scope-local `Signal<T>`s (DirtyDiff / RepaintChain panes),
// so the C8 behavioral guard below must construct it on the singleton
// worker thread via `on_main` — exactly like every other DevToolsRoot
// test in this crate (`tests/seam_widget_body_devtools_root_constructs.rs`).
// `common/mod.rs` is std-only (`#![allow(dead_code)]`), so the module
// compiles under the default build even though `on_main` is only used
// under `--features widget-body`.
#[allow(unused_imports)]
use crate::common;

#[cfg(feature = "widget-body")]
use common::on_main;

/// Recursively collect every `.rs` file path under
/// `crates/openapp-devtools/src/`. `CARGO_MANIFEST_DIR` points at
/// `crates/openapp-devtools/`.
fn devtools_src_files() -> Vec<PathBuf> {
    let src_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    let mut stack = vec![src_root];
    while let Some(dir) = stack.pop() {
        let entries =
            fs::read_dir(&dir).unwrap_or_else(|e| panic!("read_dir {} failed: {e}", dir.display()));
        for entry in entries {
            let entry = entry.expect("dir entry readable");
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                files.push(path);
            }
        }
    }
    files
}

/// Concatenate every `.rs` file under `crates/openapp-devtools/src/`
/// (recursively) so a source-presence assertion greens no matter which
/// module the implementer chooses for the new symbol.
fn devtools_src_concat() -> String {
    let mut out = String::new();
    for path in devtools_src_files() {
        let body = fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("read {} failed: {e}", path.display()));
        out.push_str(&body);
        out.push('\n');
    }
    out
}

/// Read one specific `src/` file relative to `CARGO_MANIFEST_DIR`.
fn read_src(rel: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {} failed: {e}", path.display()))
}

/// Strip `//`-style line comments so a symbol mentioned only in a doc
/// comment (audit-trail notes, spec-quote rustdoc, etc.) does NOT
/// false-green the guard — only a real code-level definition / re-export
/// / structure should count.
fn strip_line_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse all ASCII whitespace runs to a single space so substring
/// matches survive rustfmt reflow / spacing differences.
fn normalize_ws(src: &str) -> String {
    src.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ─────────────────────────────────────────────────────────────────────
// SPEC-RED [Phase 4 (v0.2+)]: ChromeJsonFileHandle RAII Drop (stop writer thread + flush)
//           — CRATES.md Crate 0c L301
//
// Finding C33 (status: missing, kind: behavior). This guard stays RED and is
// retagged Phase 4 (v0.2+) per AP#10 (ChromeJsonFile = Phase-4 backlog, PLAN §8.5).
// CRATES.md Crate 0c L301:
//   pub struct ChromeJsonFileHandle { /* RAII; stops the writer thread
//   + flushes on drop */ }
// The type does not exist anywhere in the crate, so neither the handle
// nor its writer-thread-stopping / flush-on-drop `Drop` impl can exist.
// This guard pins BOTH the type AND a `Drop` impl for it (the RAII
// stop+flush mechanism), distinct from chunk #1's C31 which pins the
// `install_chrome_json_file` constructor + the bare type name.
// ─────────────────────────────────────────────────────────────────────
#[test]
fn arch_s15_c33_chrome_json_file_handle_has_drop_impl() {
    let code = strip_line_comments(&devtools_src_concat());
    let ws = normalize_ws(&code);
    let has_type = ws.contains("struct ChromeJsonFileHandle");
    // The RAII contract is realised by a `Drop` impl on the handle that
    // stops the writer thread and flushes. After whitespace-normalization
    // an `impl Drop for ChromeJsonFileHandle { ... }` collapses to this
    // substring regardless of formatting.
    let has_drop = ws.contains("impl Drop for ChromeJsonFileHandle");
    assert!(
        has_type && has_drop,
        "CRATES.md Crate 0c L301 mandates `pub struct ChromeJsonFileHandle {{ /* RAII; stops the \
         writer thread + flushes on drop */ }}` — an RAII handle whose `Drop` impl stops the \
         Chrome-JSON writer thread and flushes. Present in crates/openapp-devtools/src/: \
         struct ChromeJsonFileHandle={has_type}, impl Drop for ChromeJsonFileHandle={has_drop} \
         (both must exist)"
    );
}

// ─────────────────────────────────────────────────────────────────────
// SPEC: DevToolsSubscriber ring held as a `Vec` of trace records in DevTools'
//       scope — ARCH §15.5 L5806
//
// Finding C6 (status: partial, kind: data-flow).
// ARCH §15.5 L5806: the DevTools widgets read trace records from the
// DevToolsSubscriber's ring buffer, a `Vec<Arc<TraceRecord>>` in DevTools'
// scope (the A5-14 head-index ring, not a `VecDeque` inside a Box::leak'd
// Mutex). Was `Vec<TraceRecord>`: every pane snapshot copied every record.
// Referencing the private field in compiling code is impossible, so this is
// a source-presence guard on the documented representation.
// ─────────────────────────────────────────────────────────────────────
#[test]
fn arch_s15_c6_subscriber_ring_is_a_vec_of_tracerecord() {
    let code = strip_line_comments(&read_src("src/inner/subscriber.rs"));
    let compact: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    assert!(
        compact.contains("ring:Vec<Arc<TraceRecord>>"),
        "ARCH §15.5 L5806: the DevToolsSubscriber ring buffer is a `Vec<Arc<TraceRecord>>` in \
         DevTools' scope, but crates/openapp-devtools/src/inner/subscriber.rs declares no \
         `ring: Vec<Arc<TraceRecord>>` field."
    );
}

// ─────────────────────────────────────────────────────────────────────
// SPEC-RED: exactly four DevTools core panes — ARCH §15.5 (4-core)
//
// Finding C7 (status: partial, kind: structure).
// Phase 5.4 (decision #1, CLOSED) reconciles §15.5 DOWN to the live
// 4-PANE core: Frame Flame Graph, Dirty Diff, Repaint Chain, Signal
// Backtrace (Hit-Test Replay was rehomed to the Cmd+N extra-surface
// popup — it is NOT a core pane). The live `TAB_LABELS` is already
// `[&str; 4]` (`window_widget.rs`), so this guard pins the reconciled
// arity: the tab-label table MUST have exactly four entries. (Re-tagged
// from the pre-5.4 `[&str; 5]` claim in LOCKSTEP with the §15.5 doc
// reconcile + the geometry swap to the flat 2D `Splitter` — re-expanding
// `TAB_LABELS` is forbidden, as it would re-add a pane.)
// ─────────────────────────────────────────────────────────────────────
#[test]
fn arch_s15_c7_exactly_five_devtools_panes() {
    let code = strip_line_comments(&read_src("src/inner/window_widget.rs"));
    let ws = normalize_ws(&code);
    // du-03 (Graphite Rail) deleted the vestigial `TAB_LABELS` strip along with
    // the extra-surface band; the reconciled 4-core structure is now pinned
    // where it actually lives — the panes `build_core_split_view` mounts. The
    // §15.5 invariant is unchanged: EXACTLY four co-resident core panes, with
    // the emphasized leading slot carrying the Frame Flame Graph (behind the
    // du-04 [Flame | Frames] switch in `PerformanceLeftSlot`) and the trailing
    // stack carrying Dirty Diff, Repaint Chain and Signal Backtrace. Hit-Test
    // Replay is NOT a core pane (it lives in the Input workspace).
    let core: Vec<&str> = vec![
        "PerformanceLeftSlot",
        "DirtyDiffPaneWidget",
        "RepaintChainPaneWidget",
        "SignalBacktracePane",
    ];
    let split = ws
        .split("fn build_core_split_view")
        .nth(1)
        .unwrap_or("")
        .split("fn ")
        .next()
        .unwrap_or("");
    let missing: Vec<&&str> = core.iter().filter(|p| !split.contains(**p)).collect();
    assert!(
        missing.is_empty(),
        "ARCH §15.5 (Phase 5.4 4-core reconcile, decision #1) mandates EXACTLY four DevTools core \
         panes co-resident in `build_core_split_view` (Frame Flame Graph — behind the \
         PerformanceLeftSlot [Flame | Frames] switch — Dirty Diff, Repaint Chain, Signal \
         Backtrace; Hit-Test Replay lives in the Input workspace, not the core). Missing from \
         build_core_split_view: {missing:?}"
    );
    assert!(
        !split.contains("HitTestReplayPane"),
        "Hit-Test Replay must NOT be a co-resident core pane (ARCH §15.5 — it is an Input-workspace \
         surface); build_core_split_view mounts it."
    );
    // The rail's five tool GROUPS are a different arity from the four core
    // panes — pin it so a group cannot be silently added or dropped.
    assert!(
        ws.contains("GROUP_LABELS : [&str; 5]")
            || ws.contains("GROUP_LABELS: [&str; 5]")
            || ws.contains("GROUP_LABELS : [& str ; 5]")
            || ws.contains("GROUP_LABELS: [& str; 5]"),
        "The Graphite Rail carries exactly five tool groups (Performance / Signals / Input / \
         Environment / Accessibility), so GROUP_LABELS must be `[&str; 5]`."
    );
}

// ─────────────────────────────────────────────────────────────────────
// SPEC-RED: Frame Flame Graph is the DEFAULT view — ARCH §15.5 (grep
// `^\*\*Frame Flame Graph\.\*\* The default view` in docs/ARCHITECTURE.md;
// live L6150 — the absolute L5810 cited here pre-drift is now §15.2 macro
// prose, so the grep anchor is authoritative).
//
// Finding C8 (status: partial, kind: behavior).
// ARCH §15.5 (grep `^\*\*Frame Flame Graph\.\*\* The default view`):
// "Frame Flame Graph. The default view." The
// `DevToolsRoot` Widget EXISTS and exposes `active_tab() -> usize` (the
// index of the currently-EMPHASIZED pane in the canonical tab strip). At
// HEAD `openapp_widget::build_arena::paint_build(DevToolsRoot::new)` defaulted `active_tab` to 0 = "EventLog"
// (8-tab strip); the FrameFlameGraph pane sat at TAB_LABELS index 1, so
// the freshly-constructed window opened on EventLog, NOT the Frame Flame
// Graph the spec mandates as the default view.
//
// P4.7.9a-1 MIGRATION: the HYBRID `SplitView` mount collapsed `TAB_LABELS`
// from `[&str; 8]` to `[&str; 5]` in canonical §15.5 order
// (FrameFlameGraph, DirtyDiff, RepaintChain, HitTestReplay,
// SignalBacktrace), so the FrameFlameGraph pane is now the canonical
// index 0 (the outermost leading / default-emphasis split region — see
// `window_widget.rs` `FRAME_FLAME_GRAPH_TAB_INDEX = 0` /
// `build_core_split_view`). Under the simultaneous-five layout
// `active_tab` is the EMPHASIS selector (all five core panes paint), and
// C8 pins that the default-emphasized pane is the FrameFlameGraph. The
// guard's index constant is updated 1→0 to track the new canonical strip;
// the BEHAVIORAL assertion (FrameFlameGraph IS the default view) is
// unchanged. C7 (above) pins the strip is now `[&str; 5]`, so this index
// must be 0 to remain consistent.
//
// BEHAVIORAL upgrade: construct the real `openapp_widget::build_arena::paint_build(DevToolsRoot::new)` and call
// the real `active_tab()` accessor, asserting the default-emphasized pane
// is the FrameFlameGraph view (TAB_LABELS index 0 in the canonical
// five-pane strip). It greens only when the implementation actually
// defaults the active tab to the Frame Flame Graph pane per the spec.
//
// `openapp_widget::build_arena::paint_build(DevToolsRoot::new)` allocates scope-local `Signal<T>`s for its
// stateful child panes (DirtyDiff / RepaintChain), so — like every
// behavioral DevToolsRoot test in this crate (e.g.
// `tests/seam_widget_body_devtools_root_constructs.rs`) — it must run
// on the signals-runtime worker thread via `common::on_main`, and is
// gated on `widget-body` (the feature that compiles the `DevToolsRoot`
// surface). The fn-level cfg keeps the surrounding source-presence
// guards compiling under the default `cargo test` build.
//
// The FrameFlameGraph slot index (0) is the canonical position of the
// pane in the 5-tab strip; the spec pins WHICH pane is default, and
// asserting the default index lands on that pane is the strongest
// observable-through-public-API behavioral check (the tab-label table
// itself is module-private).
// ─────────────────────────────────────────────────────────────────────
#[cfg(feature = "widget-body")]
const FRAME_FLAME_GRAPH_TAB_INDEX: usize = 0;

#[cfg(feature = "widget-body")]
#[test]
fn arch_s15_c8_frame_flame_graph_is_default_view() {
    use openapp_devtools::DevToolsRoot;

    let default_tab = on_main(|| {
        openapp_widget::build_arena::paint_build(|| {
            DevToolsRoot::new_for_test(
                openapp_platform::WindowId::MAIN,
                openapp_platform::WindowId::MAIN,
            )
        })
        .active_tab()
    });

    assert_eq!(
        default_tab, FRAME_FLAME_GRAPH_TAB_INDEX,
        "ARCH §15.5 L5810 mandates the Frame Flame Graph is the DEFAULT DevTools view. A \
         freshly-constructed `DevToolsRoot` must therefore open with `active_tab()` resolving to \
         the FrameFlameGraph pane (canonical tab-strip index {FRAME_FLAME_GRAPH_TAB_INDEX}). At \
         HEAD `openapp_widget::build_arena::paint_build(|| DevToolsRoot::new_for_test(openapp_platform::WindowId::MAIN, openapp_platform::WindowId::MAIN))` defaults `active_tab` to 0 = \"EventLog\", so it opens on the \
         Event Log pane, not the Frame Flame Graph. active_tab()={default_tab}."
    );
}

// ─────────────────────────────────────────────────────────────────────
// SPEC-RED: 16.6ms reference line drawn red ONLY when a frame exceeds it
//           — ARCH §15.5 L5810
//
// Finding C10 (status: partial, kind: behavior).
// ARCH §15.5 L5810: "The 16.6ms reference line draws in red WHEN A FRAME
// EXCEEDS IT." At HEAD `flame_graph.rs` draws the reference line
// unconditionally in systemRed at the fixed 95%-width mark; the
// frame-budget constant `FRAME_BUDGET_NS` is used only for x-axis
// scaling, never in an over-budget comparison guarding the red line.
// The documented conditional ("when a frame exceeds it") is therefore
// absent. This guard pins that the flame-graph paint compares a frame's
// measured duration against the budget to drive the red reference line.
// ─────────────────────────────────────────────────────────────────────
#[test]
fn arch_s15_c10_reference_line_red_only_when_over_budget() {
    // [Phase 4.7 P4.7.9a-2 follow-up] The pane-LOC extraction split the
    // flame-graph paint loop out of flame_graph.rs into sibling
    // flame_graph_paint.rs / flame_graph_layout.rs. The over-budget comparison
    // that drives the red reference line now lives in flame_graph_paint.rs, so
    // scan the whole flame_graph_* paint cluster (robust to future
    // intra-cluster moves) rather than a single hard-coded file path.
    let code = strip_line_comments(
        &[
            "src/inner/panes_widget/flame_graph.rs",
            "src/inner/panes_widget/flame_graph_paint.rs",
            "src/inner/panes_widget/flame_graph_layout.rs",
        ]
        .iter()
        .map(|rel| read_src(rel))
        .collect::<Vec<_>>()
        .join("\n"),
    );
    let ws = normalize_ws(&code);
    // An over-budget conditional compares a duration against the frame
    // budget. Accept either the named constant or the literal budget in
    // a `>`/`>=` comparison expression.
    let compares_budget = ws.contains("> FRAME_BUDGET_NS")
        || ws.contains(">= FRAME_BUDGET_NS")
        || ws.contains("> 16_666_666")
        || ws.contains(">= 16_666_666")
        || ws.contains("> 16666666")
        || ws.contains(">= 16666666");
    assert!(
        compares_budget,
        "ARCH §15.5 L5810 mandates the 16.6ms reference line draws in red WHEN A FRAME EXCEEDS \
         the budget. The flame-graph paint cluster (flame_graph.rs + flame_graph_paint.rs + \
         flame_graph_layout.rs) draws the line unconditionally and only uses FRAME_BUDGET_NS for \
         x-axis scaling — there is no `> FRAME_BUDGET_NS` (over-budget) comparison guarding the \
         red reference line."
    );
}

// ─────────────────────────────────────────────────────────────────────
// RETIRED [Phase 4.7 P4.7.4]: the frozen impossible-tree guard
//   `arch_s15_c13_repaint_chain_recognizes_effect_run_cascade_root`
// — ARCH §15.5 (re-anchored live L6154; was L5814).
//
// Finding C13. The original guard
// hand-built the IMPOSSIBLE direct-parent tree `frame { effect::run {
// widget::paint } }` and asserted `DirtyDiff::walk_ancestors(widget::paint)`
// TERMINATES at `effect::run`. P4.7.0 corrected §15.5/§15.3/PLAN#40/
// CRATES#324 to the honest CORRELATION model: on a production frame the
// cascade-root spans (`event::dispatch` step 1; `effect::run` /
// `derived::recompute` step 4) and `widget::paint` (step 8) are
// temporally-ordered SIBLINGS under `frame`, so a literal parent walk from
// `widget::paint` reaches only `paint::pass → frame` and the cascade root
// can ONLY be reconstructed by correlation (Edge A: the §12.3
// dirty-attribution edge widget::paint ⇽ signal::set; Edge B: that
// signal::set's within-step parent → the cascade root). The impossible
// direct-parent premise this guard pinned cannot occur in production, so
// the guard is RETIRED here (per this card's intro: P4.7.4 "RETIRES the
// frozen impossible-tree guard"; architectural_debt Entry 23).
//
// REPLACEMENT (the honest correlation guard, RED at HEAD, greened by this
// card): `arch_s15_c13_repaint_chain_reconstructs_cascade_root_by_correlation`
// in `tests/spec_red_arch_s15_c13_views2_cascade_correlation.rs`, which
// drives the production-shape SIBLING topology and asserts the Repaint
// Chain RECONSTRUCTS the `event::dispatch` cascade root by correlation.
// The production-shape real-frame pixel/structure proof is P4.7.4's W1
// (`tests/p4_7_4_repaint_chain_cascade_root_by_correlation.rs`).
// ─────────────────────────────────────────────────────────────────────

// ─────────────────────────────────────────────────────────────────────
// SPEC-RED: Signal Backtrace shows value-before + value-after
//           — ARCH §15.5 L5818
//
// Finding C16 (status: partial, kind: behavior).
// ARCH §15.5 L5818: the Signal Backtrace pane shows recent writes with
// `wall_time_ns`, parent span, VALUE-BEFORE, and VALUE-AFTER. At HEAD
// `SignalBacktraceEntry` carries only signal_id / wall_time_ns / parent
// / file / line — NO value-before / value-after; the impl explicitly
// notes "old/new value is not in the trace schema". Referencing a
// nonexistent struct field in compiling code is impossible, so this is
// a source-presence guard on the two documented value fields.
// ─────────────────────────────────────────────────────────────────────
#[test]
fn arch_s15_c16_signal_backtrace_carries_value_before_after() {
    let code = strip_line_comments(&read_src("src/inner/panes.rs"));
    let ws = normalize_ws(&code);
    // Locate the SignalBacktraceEntry struct body and require both a
    // value-before and a value-after field. Accept the canonical
    // snake_case names or the spec-text `was` / `now` shorthand.
    let entry_pos = ws
        .find("struct SignalBacktraceEntry")
        .expect("SignalBacktraceEntry struct present in panes.rs");
    let body = &ws[entry_pos..];
    let close = body.find('}').map(|i| entry_pos + i).unwrap_or(ws.len());
    let struct_body = &ws[entry_pos..close];
    let has_before = struct_body.contains("value_before")
        || struct_body.contains("was :")
        || struct_body.contains("was:");
    let has_after = struct_body.contains("value_after")
        || struct_body.contains("now :")
        || struct_body.contains("now:");
    assert!(
        has_before && has_after,
        "ARCH §15.5 L5818 mandates the Signal Backtrace entry carry VALUE-BEFORE + VALUE-AFTER. \
         At HEAD `SignalBacktraceEntry` in crates/openapp-devtools/src/inner/panes.rs carries only \
         signal_id / wall_time_ns / parent / file / line. Present: value-before={has_before}, \
         value-after={has_after}"
    );
}

// ─────────────────────────────────────────────────────────────────────
// SPEC-RED: install_devtools() no-arg signature — CRATES.md Crate 0c L255,L284
//
// Finding C28 (status: partial, kind: api-signature).
// CRATES.md Crate 0c L284: `pub fn install_devtools();` — a NO-ARG
// entry-point that installs the subscriber AND opens the inspector
// window, a no-op unless the `devtools` feature is enabled. At HEAD the
// function is `pub fn install_devtools(config: DevToolsConfig) ->
// Result<DevToolsWindowId, InstallError>` — it takes a config argument
// and returns a Result, and does NOT itself open the inspector window.
// This guard pins the documented no-arg signature.
// ─────────────────────────────────────────────────────────────────────
#[test]
fn arch_s15_c28_install_devtools_is_no_arg() {
    let code = strip_line_comments(&devtools_src_concat());
    let ws = normalize_ws(&code);
    // The documented shape is `pub fn install_devtools()` — empty
    // parameter list. The HEAD shape `install_devtools(config: ...)` has
    // a non-empty parameter list, so an empty-paren declaration is
    // absent today.
    let has_no_arg = ws.contains("fn install_devtools ( )") || ws.contains("fn install_devtools()");
    assert!(
        has_no_arg,
        "CRATES.md Crate 0c L255,L284 mandates the entry-point `pub fn install_devtools();` (NO \
         arguments — installs the subscriber AND opens the inspector window). At HEAD it is \
         `pub fn install_devtools(config: DevToolsConfig) -> Result<DevToolsWindowId, \
         InstallError>` (takes a config arg). No no-arg `install_devtools()` exists in \
         crates/openapp-devtools/src/"
    );
}

// ─────────────────────────────────────────────────────────────────────
// SPEC-RED: window module provides App-impl + main split layout
//           — CRATES.md Crate 0c L267
//
// The inspector's split layout constructs the framework's one divider widget,
// `Splitter`.
// ─────────────────────────────────────────────────────────────────────
#[test]
fn arch_s15_c38_inspector_window_uses_split_layout() {
    let code = strip_line_comments(&devtools_src_concat());
    assert!(
        code.contains("Splitter::"),
        "CRATES.md Crate 0c mandates a framework split layout for the inspector; \
         W7-14 retires SplitView in favor of Splitter. No Splitter constructor \
         is referenced in crates/openapp-devtools/src/"
    );
}
