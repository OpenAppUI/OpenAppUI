//! INTENTIONAL RED — EXPECTED TO FAIL until phase6.6 A8 (DevTools-visibility:
//! width/height/min/max fields on the per-node `layout::commit` span).
//!
//! # What this pins (Stream A — Layout sizing § the cross-cutting "sizing MUST
//! be inspectable in DevTools" constraint)
//!
//! Phase 6.6 cross-cutting constraint (b) (`docs/build/phase6.6/INDEX.md`
//! "Stream A — Layout sizing", card A8 line 111-113) is BINDING: the per-widget
//! sizing state MUST be inspectable in DevTools — a witness asserts the widget
//! inspector surfaces width/height/min/max. The real inspector surface for the
//! laid-out tree is [`openapp_devtools::dump_widget_tree`] (`src/inner/dump.rs:121`),
//! which filters the live trace ring to the per-node ADR §(g) `layout::commit`
//! span (`src/inner/dump.rs:136`, the `r.name.starts_with("layout::")` arm) and
//! renders each via the pinned formatter `format_event_log_line`
//! (`src/inner/panes.rs:1841`) — a `[<wall_ns>] kind=SpanEnter name=layout::commit
//! { <key>=<value>, … }` line, one per committed node.
//!
//! A8 wires the node's resolved/declared `width` / `height` / `min_width` /
//! `min_height` / `max_width` / `max_height` as fields on that `layout::commit`
//! span at `crates/openapp-widget/src/runtime.rs:8050` (the
//! `openapp_trace::span_enter!("layout::commit", …)` call). Once they are fields,
//! `format_event_log_line` renders them into the dump line, so a DevTools dump of
//! the laid-out tree carries the sizing — the AP#15-immune observable for the
//! inspectability constraint.
//!
//! # The gap (ground-truth verified on this tree, branch claude/umbrella-reachability)
//!
//! The `layout::commit` `span_enter!` at `crates/openapp-widget/src/runtime.rs:8050-8055`
//! TODAY carries exactly three fields — `"widget"` (the id), `"type_name"`, and
//! `"commit_cache_hit"` — and NO sizing field. So the `dump_widget_tree` line for
//! any committed node renders as
//! `… name=layout::commit {widget=<id>, type_name=Container, commit_cache_hit=<bool>}`
//! with no `width=` / `height=` / `min_width=` token anywhere. The dump genuinely
//! cannot surface the sizing because the producer span does not carry it.
//!
//! # Why a BEHAVIORAL witness (band-aid-immune), and why it COMPILES today
//!
//! The observable — a real DevTools dump STRING of a real layout pass, NOT a
//! return value / trace proxy — is reachable through EXISTING API today:
//! `install_devtools_with` → `WidgetApp::new(Box::new(container()…))` →
//! `HeadlessHarness::tick()` (drives the production `Runtime::layout`, which emits
//! the `layout::commit` spans into the installed ring) → `dump_widget_tree(MAIN)`
//! (the real inspector surface). This is band-aid-immune: it asserts the genuine
//! rendered inspector text, not a getter or a `NextWake` proxy — a stub that
//! returns a fixed string or a field added anywhere but the real span cannot
//! green it.
//!
//! ## Divergence from the A-sizing card's literal observable — and why it is
//! ## the SAME constraint, RED for the SAME reason
//!
//! The A8 card frames the drive tree as
//! `container().width(Px(200)).height(Px(100)).min_width(Px(50))`. The
//! `.width()` / `.height()` builders are part of the SAME Stream A and land at
//! A2/A4 — they do NOT exist on this tree (`Container` has `min_width` /
//! `min_height` / `max_width` / `max_height` builders at
//! `crates/openapp-widgets/src/container.rs:403-424` but NO `width` / `height`;
//! `LayoutStyle` at `crates/openapp-widget/src/layout.rs:613` has NO `width` /
//! `height` fields). A behavioral witness that NAMED `.width(Px(200))` could not
//! COMPILE today (an invalid "RED" — it would fail at the call site, not the
//! genuine inspector assertion). This witness therefore drives the SAME
//! production layout path through the EXISTING `min_width` / `max_width` builders
//! (which already flow through `Widget::layout_style` →
//! `crates/openapp-widget/src/shadow.rs` reconciler → taffy and produce a REAL
//! committed rect), and asserts the inspector dump carries `width=` (the node's
//! RESOLVED size, which A8 reads from the committed rect — available for ANY node
//! regardless of which builder set it), `height=`, and `min_width=` (the declared
//! clamp). That is the EXACT inspectability constraint A8 greens, and it is RED
//! for the EXACT reason A8 fixes (the `layout::commit` span carries no sizing) —
//! no compile dependency on A2/A4. (When A2/A4 also land, the literal
//! `.width(Px(200))` form becomes expressible; this witness's assertions are a
//! subset of what A8 surfaces and stay valid.)
//!
//! # AP#18 revert-replay
//!
//! When A8 lands the `width` / `height` / `min_width` / `min_height` / `max_width`
//! / `max_height` fields on the `layout::commit` `span_enter!` at runtime.rs:8050,
//! `dump_widget_tree` surfaces them and this witness flips GREEN. Reverting that
//! production edit (removing the sizing fields from the span) must RE-RED this
//! witness — the assertion tracks the genuine rendered inspector text, not a
//! proxy. A field added to any OTHER span, or a getter that returns the sizing
//! without threading it through the real `layout::commit` span the dump filters,
//! does NOT green it (band-aid-immune).
//!
//! # DO NOT delete this file. DO NOT add `#[ignore]`. DO NOT weaken/invert the
//! assertions. Its RED status is INTENTIONAL and is the entire mechanism — it is
//! NOT a CI failure to be "fixed" by editing the test. Green it ONLY by landing
//! the real production wiring the A8 card specifies (the sizing fields on the
//! `layout::commit` span at runtime.rs:8050).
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

/// The declared `min_width` clamp we set on the SIZED root via
/// `min_width(Px(50.0))`. We match the `layout::commit` line by THIS clamp
/// VALUE token (not the first `type_name=Container`) so the assertion is anchored
/// to the one node that actually carries the declared sizing — the root. The
/// in-flow child carries `min_width=None`, so without this discriminator
/// `.find(type_name=Container)` would read the WRONG node (HashMap commit order
/// emits the child first) and `contains("min_width=")` would pass on the
/// key alone against `min_width=None`, defeating the witness (A8-DEVSPAN-1).
const SIZED_MIN_WIDTH_TOKEN: &str = "min_width=Some(Px(50";

/// Of the multi-line `dump_widget_tree` output, return the `layout::commit` line
/// for the SIZED root node — the Container line that ALSO carries our declared
/// `min_width(Px(50.0))` clamp ([`SIZED_MIN_WIDTH_TOKEN`]). Matching on the
/// declared-clamp VALUE (not merely `type_name=Container`, which both the root
/// AND the in-flow child satisfy) anchors every assertion to the node whose
/// declared sizing we are pinning, so the AP#18 revert (dropping the real
/// `layout_style()` read → every node reports `min_width=None`) makes this line
/// VANISH and RE-REDs the witness. The resolved `width=`/`height=` we then assert
/// come from that same committed line. `None` if no such line exists.
fn sized_root_commit_line(dump: &str) -> Option<&str> {
    dump.lines().find(|l| {
        l.contains("name=layout::commit")
            && l.contains("type_name=Container")
            && l.contains(SIZED_MIN_WIDTH_TOKEN)
    })
}

// SEAM-WITNESS-REVERT-ARM: remove the width/height/min_width fields from the
// `layout::commit` span_enter! at crates/openapp-widget/src/runtime.rs → the
// sized root's dump line drops the `width=`/`height=`/`min_width=` tokens → this
// witness RE-REDs (the value asserts below fail / the carrier line vanishes).
// Re-adding the span fields re-GREENs. THE DECLARED-CLAMP TEETH: neuter the real
// declared-sizing read — replace `let ls = widget_ref.map(|w| w.layout_style())
// .unwrap_or_default();` (runtime.rs:8177) with `let ls =
// crate::layout::LayoutStyle::default();` → every node reports
// `min_width=None`/`max_width=None` → the sized-root carrier line
// (matched on `min_width=Some(Px(50`) VANISHES → `sized_root_commit_line`
// returns None → the witness panics RED. The PRIOR key-only asserts stayed
// false-GREEN under this exact mutation (A8-DEVSPAN-1); the VALUE asserts here
// kill it. Restoring the real read re-GREENs.
// SEAM-TEST-TAXONOMY: cell=A-sizing × DevTools-visibility; kind=ship-gate;
// mechanism=after a REAL Runtime::layout (HeadlessHarness::tick) of a
// container().min_width(Px(50)).max_width(Px(200)) tree, the REAL DevTools
// inspector surface dump_widget_tree(MAIN) MUST carry the node's resolved
// width/height + declared min on its per-node layout::commit line (phase6.6 A8,
// cross-cutting constraint (b) — sizing MUST be inspectable in DevTools).
#[test]
fn dump_widget_tree_surfaces_node_width_height_min_on_layout_commit_span() {
    on_main(|| {
        // Install the DevTools subscriber so the production layout pass's
        // `layout::commit` spans land in the ring the dump replays.
        let _ = install_devtools_with(DevToolsConfig::default());

        // A REAL tree whose sizing is declared through the EXISTING builders
        // that flow through `Widget::layout_style` → reconciler → taffy. The
        // child keeps the root from collapsing to a degenerate leaf so the
        // commit walk has a genuine multi-node tree to lay out.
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
        // the ring to `layout::commit` spans and renders each via the pinned
        // per-line formatter. This is the band-aid-immune observable.
        let dump = dump_widget_tree(WindowId::MAIN);

        // Sanity: the dump must actually carry the SIZED ROOT's `layout::commit`
        // line — the Container line that carries our declared `min_width(Px(50))`
        // clamp (proves the production layout pass ran, the dump filtered it, AND
        // the declared clamp was threaded onto the SIZED node, not just any
        // Container). A missing-line case fails LOUDLY here rather than silently
        // passing the field checks below on the WRONG (clamp-free child) line —
        // the A8-DEVSPAN-1 false-green this rewrite closes. This is ALSO the AP#18
        // teeth: dropping the real `layout_style()` read at runtime.rs:8177
        // (→ every node reports `min_width=None`) makes this line VANISH and the
        // witness RE-REDs here.
        let line = sized_root_commit_line(&dump).unwrap_or_else(|| {
            panic!(
                "[phase6.6 A8] dump_widget_tree(MAIN) carried no \
                 `name=layout::commit … type_name=Container … {SIZED_MIN_WIDTH_TOKEN}…` \
                 line — either the production layout pass / dump filter did not run \
                 as expected, OR the declared `min_width(Px(50))` clamp did not \
                 surface on the SIZED node's commit span (the A8 sizing read at \
                 runtime.rs is gone/neutered). Full dump:\n{dump}"
            )
        });

        // ── The greening assertions (A8) — VALUE-pinning, not key-presence.
        //    Each pins the actual surfaced sizing on the SIZED root's
        //    `layout::commit` line. Asserting the VALUE (e.g. `min_width=Some(Px(50`)
        //    not the bare key (`min_width=`, which `min_width=None` also contains)
        //    is what makes the AP#18 revert RE-RED: a neutered `layout_style()`
        //    read renders `min_width=None`, which fails `contains("Some(Px(50")`.
        //    ────────────────────────────────────────────────────────────────────

        // Resolved size from the committed rect. Pinned to the concrete resolved
        // values (`width=200` / `height=600` at DEFAULT_SIZE, the max_width(200)
        // clamp + full-height fill) so the `width=`/`height=` KEY-collision with
        // `min_width=`/`max_width=` / `min_height=`/`max_height=` cannot satisfy
        // them — only the resolved-rect token can.
        assert!(
            line.contains("width=200"),
            "[phase6.6 A8 — DevTools-visibility constraint (b)] the sized root's \
             `layout::commit` dump line MUST surface the node's RESOLVED \
             `width=200` (clamped by the declared max_width(Px(200))) so per-widget \
             sizing is inspectable in DevTools. Line:\n{line}"
        );
        assert!(
            line.contains("height=600"),
            "[phase6.6 A8 — DevTools-visibility constraint (b)] the sized root's \
             `layout::commit` dump line MUST surface the node's RESOLVED \
             `height=600` (full-viewport fill at DEFAULT_SIZE). Line:\n{line}"
        );

        // Declared clamps from `layout_style()`. VALUE tokens — the load-bearing
        // A8 assertions. `min_width=Some(Px(50` / `max_width=Some(Px(200` prove
        // the DECLARED clamp value surfaced (not just the field key); the
        // `*_height=None` pair pins the full declared set so a stale read that
        // surfaced the wrong axis would also be caught.
        assert!(
            line.contains("min_width=Some(Px(50"),
            "[phase6.6 A8 — DevTools-visibility constraint (b)] the sized root's \
             `layout::commit` dump line MUST surface the DECLARED `min_width` \
             VALUE `Some(Px(50.0))` (set via the existing `min_width(Px(50))` \
             builder, which flows through `Widget::layout_style`). A neutered \
             sizing read would render `min_width=None`, which this VALUE assert \
             rejects (unlike the prior key-only `contains(\"min_width=\")`). \
             Line:\n{line}"
        );
        assert!(
            line.contains("max_width=Some(Px(200"),
            "[phase6.6 A8 — DevTools-visibility constraint (b)] the sized root's \
             `layout::commit` dump line MUST surface the DECLARED `max_width` \
             VALUE `Some(Px(200.0))` (set via the existing `max_width(Px(200))` \
             builder). Line:\n{line}"
        );
        assert!(
            line.contains("min_height=None"),
            "[phase6.6 A8 — DevTools-visibility constraint (b)] the sized root's \
             `layout::commit` dump line MUST surface the UN-declared `min_height` \
             as `None` (we declared no min_height), pinning the full declared set. \
             Line:\n{line}"
        );
        assert!(
            line.contains("max_height=None"),
            "[phase6.6 A8 — DevTools-visibility constraint (b)] the sized root's \
             `layout::commit` dump line MUST surface the UN-declared `max_height` \
             as `None` (we declared no max_height), pinning the full declared set. \
             Line:\n{line}"
        );
    });
}
