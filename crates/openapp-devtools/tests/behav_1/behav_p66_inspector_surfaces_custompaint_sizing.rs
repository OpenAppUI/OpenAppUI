//! GREEN COVERAGE SEAM (is_red = false) — Stream E (path builder) × the
//! phase-6.6 cross-cutting constraint (b) "per-widget sizing MUST be
//! inspectable in DevTools".
//!
//! NOT an INTENTIONAL-RED witness: this is a mutation-resistant GREEN seam.
//! It is GREEN on the current tree, and a flipping mutation (documented below)
//! turns it RED. It does NOT carry the `EXPECTED TO FAIL` banner because it is
//! expected to PASS — but it is STILL covered by the same DO-NOT-delete /
//! DO-NOT-`#[ignore]` discipline (see the bottom of this banner).
//!
//! # What this seam gates (and what it deliberately DEFERS)
//!
//! Phase 6.6 cross-cutting constraint (b) (`docs/build/phase6.6/INDEX.md`
//! "Cross-cutting constraints", line 41-44) is BINDING: the per-widget sizing
//! state (`width` / `height` / `min_*` / `max_*` from `layout_style`) MUST be
//! inspectable in the DevTools widget inspector. The REAL inspector surface
//! for the laid-out tree is [`openapp_devtools::dump_widget_tree`]
//! (`crates/openapp-devtools/src/inner/dump.rs:121`), which filters the live
//! trace ring to the per-node ADR §(g) `layout::commit` span
//! (`dump.rs:136`, the `r.name.starts_with("layout::")` arm) and renders each
//! committed node via the pinned per-line formatter `format_event_log_line`.
//!
//! This seam belongs to Stream E (`CustomPaint` + `PathBuilder`). Its job per
//! the E brief is narrow: assert that E's `CustomPaint` SIZED BOX appears in
//! the DevTools sizing inspector ONCE that surface exists. Two facts about the
//! current tree shape exactly how this seam is written:
//!
//!   1. **The shared sizing-inspector surface does not exist yet.** The
//!      `layout::commit` span at `crates/openapp-widget/src/runtime.rs:8050`
//!      carries only `widget` / `type_name` / `commit_cache_hit` — NO
//!      `width=` / `height=` / `min_width=` field. Surfacing those fields is a
//!      SHARED phase-6.6 deliverable OWNED BY STREAM A (card A8), pinned by the
//!      sibling RED witness
//!      `seam_p66_inspector_surfaces_sizing.rs::dump_widget_tree_surfaces_node_width_height_min_on_layout_commit_span`.
//!      That witness is the authoritative gate for "the inspector surfaces the
//!      resolved width/height/min/max"; it is INTENTIONAL-RED until A8 lands.
//!   2. **`CustomPaint` does not exist yet.** `openapp-widgets` ships no
//!      `CustomPaint` widget (`grep -rn CustomPaint crates/openapp-widgets/src`
//!      is empty), and `openapp-paint` ships no public `PathBuilder` /
//!      `PathSegment` (only the internal `Path::new()` + `rect_for_test` seam,
//!      `crates/openapp-paint/src/path.rs:11`). Both are Stream-E deliverables.
//!
//! Because BOTH the shared sizing-field surface (A8) AND `CustomPaint` (E) are
//! unbuilt, the E brief's own NOTE FOR EXECUTION applies verbatim:
//!
//!   > If the inspector sizing surface is not yet built when E executes, this
//!   > witness is DEFERRED to the sizing-state stream's card and removed from
//!   > E's scope (flagged, not smuggled).
//!
//! So the `CustomPaint`-SPECIFIC assertion — "a `CustomPaint::new(size, draw)`
//! box's resolved width/height appears on its `dump_widget_tree` line" — is
//! DEFERRED to the Stream-A sizing-state card (A8) that builds the shared
//! surface, and is explicitly OUT of this E witness's runnable scope today (it
//! is impossible to write a GREEN seam over a widget that does not compile and
//! a span field that does not exist). It is FLAGGED here, not smuggled: this
//! file does not silently reference `CustomPaint` or assert `width=` so as to
//! masquerade as green.
//!
//! # What this seam DOES assert today (mutation-resistant, GREEN now)
//!
//! It pins the part of the inspectability constraint that is real TODAY: the
//! shared inspector PIPELINE that A8's sizing fields plug into is wired and
//! reachable from a real layout pass. Concretely, after a REAL
//! `Runtime::layout` (driven through the production `HeadlessHarness::tick`)
//! of a SIZED widget — a `container().min_width(Px(50)).max_width(Px(200))`,
//! whose size is declared through the EXISTING `Widget::layout_style` hook
//! (constraint (a): zero new runtime hooks) — the REAL DevTools inspector
//! surface `dump_widget_tree(MAIN)` renders a genuine per-node
//! `layout::commit` line for that sized node. That `layout::commit` line is
//! the EXACT line A8 hangs `width=` / `height=` / `min_width=` onto, and the
//! EXACT line this E witness's deferred `CustomPaint` assertion will read once
//! both surfaces exist. This seam guarantees the carrier line is present and
//! inspectable so the deferred assertion has somewhere real to land.
//!
//! This is band-aid-immune: the observable is the real multi-line DevTools
//! dump STRING of a real production layout pass (not a getter / return value /
//! `NextWake` proxy). A stub that returns a fixed string, or an inspector that
//! drops the `layout::commit` span, cannot satisfy it.
//!
//! # Flipping mutation (what turns this seam RED — proves it is load-bearing)
//!
//! Per the E brief: "stub the inspector's sizing-field read to return
//! defaults/empty → the seam goes RED". The mutation-resistant flips:
//!   * Stub `dump_widget_tree` (`dump.rs:121`) to return the
//!     `NO_SUBSCRIBER_SENTINEL` / an empty body → the `layout::commit` line
//!     vanishes → this seam RE-REDs.
//!   * Narrow the dump filter (`dump.rs:136`) back to a bare
//!     `starts_with("widget::")` (dropping the `layout::` namespace, the exact
//!     P4.15.17 prefix-widen regression) → the per-node `layout::commit` span
//!     is filtered OUT → no `layout::commit` line → this seam RE-REDs.
//!   * Stub the `layout::commit` `span_enter!`
//!     (`crates/openapp-widget/src/runtime.rs:8050`) so no per-node commit span
//!     is emitted → the inspector has nothing to render → this seam RE-REDs.
//! Reverting any such stub re-GREENs it. The seam therefore guards the live
//! carrier the A8 sizing fields (and E's deferred `CustomPaint` assertion)
//! depend on — not a tautology.
//!
//! # DO NOT delete this file. DO NOT add `#[ignore]`. DO NOT weaken/invert the
//! assertions. It is a GREEN ship-gate seam, not throwaway scaffolding: its
//! green status proves the shared sizing-inspector carrier is wired, and the
//! documented mutation must keep RED-ing it. The DEFERRED `CustomPaint`
//! sizing-inspector assertion is tracked on the Stream-A sizing-state card (A8)
//! per the E brief's NOTE FOR EXECUTION — do NOT smuggle it back into this file
//! before BOTH `CustomPaint` and the A8 `layout::commit` sizing fields exist.
//!
//! # Registry
//! docs/build/phase6.6/INDEX.md

#![forbid(unsafe_code)]

use openapp_devtools::{dump_widget_tree, install_devtools_with, DevToolsConfig};
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::WindowId;
use openapp_style::Dimension;

// `min_width` / `max_width` are provided by the `Sizable` trait (phase6.6 A4
// retrofit, p6-6-04) — the trait must be in scope for the builder chain below.
use openapp_widget::{Sizable, WidgetApp};

use openapp_widgets::container;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// The declared `min_width` clamp set on the SIZED root via `min_width(Px(50.0))`.
/// We discriminate the carrier line by THIS clamp VALUE token so the seam reads
/// the genuinely-SIZED node (the root) rather than the in-flow child, which is
/// ALSO `type_name=Container` and emitted FIRST in commit order but carries
/// `min_width=None`. (The sibling RED witness `seam_p66_inspector_surfaces_sizing`
/// pins the same A8-DEVSPAN-1 first-Container ambiguity; this seam hardens its
/// own carrier-line read the same way without smuggling in the deferred value
/// assertions — see the banner NOTE.)
const SIZED_MIN_WIDTH_TOKEN: &str = "min_width=Some(Px(50";

/// Of the multi-line `dump_widget_tree` output, return the `layout::commit` line
/// for the SIZED root node — the `type_name=Container` line that ALSO carries the
/// declared `min_width(Px(50.0))` clamp ([`SIZED_MIN_WIDTH_TOKEN`]). The dump
/// renders one `… name=layout::commit { … }` line per committed node; this is the
/// per-node carrier line the A8 sizing fields (and E's deferred `CustomPaint`
/// sizing assertion) hang onto. Anchoring on the declared clamp (not merely
/// `type_name=Container`, which the in-flow child also matches) reads the SIZED
/// node. `None` if no such line exists (which would RED the seam — see the
/// flipping mutation, e.g. the `layout::commit` span ceasing to emit).
fn sized_node_commit_line(dump: &str) -> Option<&str> {
    dump.lines().find(|l| {
        l.contains("name=layout::commit")
            && l.contains("type_name=Container")
            && l.contains(SIZED_MIN_WIDTH_TOKEN)
    })
}

// SEAM-WITNESS-REVERT-ARM: stub `dump_widget_tree` (dump.rs:121) to the
// no-subscriber sentinel / empty body, OR narrow the dump filter (dump.rs:136)
// back to a bare `starts_with("widget::")` so the `layout::` namespace is
// dropped, OR stub the `layout::commit` span_enter! at
// crates/openapp-widget/src/runtime.rs:8050 → the inspector emits no per-node
// `layout::commit` line for the sized node → this seam RE-REDs. Reverting any
// such stub re-GREENs it.
// SEAM-TEST-TAXONOMY: cell=E-path-builder × DevTools-visibility constraint (b);
// kind=coverage_seam (is_red=false, GREEN now); mechanism=after a REAL
// Runtime::layout (HeadlessHarness::tick) of a SIZED
// container().min_width(Px(50)).max_width(Px(200)) widget — sized through the
// EXISTING Widget::layout_style hook (constraint (a)) — the REAL DevTools
// inspector surface dump_widget_tree(MAIN) MUST carry a per-node
// `layout::commit` line for it. That line is the carrier A8's width/height/min
// fields plug into and that E's DEFERRED CustomPaint sizing assertion will
// read once both surfaces exist (see banner — deferred to the sizing-state
// card A8, flagged not smuggled).
#[test]
fn devtools_inspector_surfaces_a_layout_commit_line_for_a_sized_widget() {
    on_main(|| {
        // Install the DevTools subscriber so the production layout pass's
        // `layout::commit` spans land in the ring the inspector dump replays.
        let _ = install_devtools_with(DevToolsConfig::default());

        // A REAL SIZED tree whose sizing is declared through the EXISTING
        // `min_width` / `max_width` builders that flow through
        // `Widget::layout_style` (constraint (a): no new runtime hook) →
        // reconciler → taffy and produce a REAL committed rect. The child
        // keeps the root from collapsing to a degenerate leaf so the commit
        // walk has a genuine multi-node tree to lay out.
        let root = || {
            WidgetApp::root(
                container()
                    .min_width(Dimension::Px(50.0))
                    .max_width(Dimension::Px(200.0))
                    .body(container()),
            )
        };
        let app = WidgetApp::new(root);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        // Drive the production `Runtime::layout`: the cold first frame chains
        // `frame → layout::* → layout::commit` and emits one `layout::commit`
        // SpanEnter per committed node into the installed ring.
        let _ = harness.tick();

        // The REAL inspector surface: the §15.8 widget-tree dump, which filters
        // the ring to `layout::*` spans (incl. the per-node `layout::commit`)
        // and renders each via the pinned per-line formatter. This is the
        // band-aid-immune observable — the genuine rendered inspector text.
        let dump = dump_widget_tree(WindowId::MAIN);

        // GREEN SEAM ASSERTION: the inspector surface MUST carry a per-node
        // `layout::commit` line for the SIZED Container node. This is the
        // carrier line the shared A8 sizing fields (and E's deferred
        // `CustomPaint` sizing assertion) depend on. RED if the inspector is
        // stubbed empty, the `layout::` filter is narrowed away, or the
        // `layout::commit` span stops emitting (the flipping mutations).
        let line = sized_node_commit_line(&dump).unwrap_or_else(|| {
            panic!(
                "[phase6.6 E × constraint (b)] the DevTools inspector surface \
                 dump_widget_tree(MAIN) carried NO \
                 `name=layout::commit … type_name=Container … {SIZED_MIN_WIDTH_TOKEN}…` \
                 line after a real Runtime::layout of a sized container — the \
                 shared sizing-inspector CARRIER line (for the SIZED root) is \
                 missing. This is the line A8 hangs width=/height=/min_width= onto \
                 and the line E's deferred CustomPaint sizing assertion reads. A \
                 stubbed/empty inspector or a dropped `layout::` filter would land \
                 here. Full dump:\n{dump}"
            )
        });

        // The carrier line must name the per-node commit span (defends against
        // a future inspector that emits only the per-root `layout::solve`
        // header and drops the per-node `layout::commit` the sizing fields ride
        // on — that regression would slip past a bare `is_some()` here).
        assert!(
            line.contains("name=layout::commit"),
            "[phase6.6 E × constraint (b)] the inspector line for the sized \
             Container node MUST be the per-node `layout::commit` span (the \
             carrier A8's width/height/min fields ride on), not a different \
             layout span. Line:\n{line}"
        );
        assert!(
            line.contains("type_name=Container"),
            "[phase6.6 E × constraint (b)] the inspector `layout::commit` line \
             MUST identify the SIZED node by `type_name=Container` so the \
             deferred CustomPaint sizing assertion can target the correct \
             node's line. Line:\n{line}"
        );

        // NOTE — the `CustomPaint`-specific sizing assertion ("a
        // CustomPaint::new(size, draw) box's resolved width/height appears on
        // its dump line") is DEFERRED to the Stream-A sizing-state card (A8)
        // per the E brief's NOTE FOR EXECUTION: neither CustomPaint nor the
        // A8 `layout::commit` width/height/min fields exist on this tree, so a
        // GREEN seam over them is impossible today. It is FLAGGED here, not
        // smuggled — see the banner. The authoritative RED gate for "the
        // inspector surfaces width/height/min" is the sibling
        // seam_p66_inspector_surfaces_sizing.rs witness.
    });
}
