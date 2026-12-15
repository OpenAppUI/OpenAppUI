//! INTENTIONAL RED — AP#15 RED witness for Phase 4.7-signalgraph card P4.7.SG-1.
//!
//! EXPECTED TO FAIL until Phase 4.7-signalgraph P4.7.SG-1 lands.
//!
//! # What this pins
//!
//! The Signal Graph pane (the Cmd+8 extra surface) must render the REAL
//! old→new values of the inspected app's `signal::set` writes in its was/now
//! columns — NOT the `—` placeholder it hard-codes today.
//!
//! # Why RED at HEAD (the gap file:line)
//!
//! The paint call site hard-codes the was/now cells:
//! `format_row(w.wall_time_ns, w.signal_id, &parent_str, "—", "—")`
//! (`crates/openapp-devtools/src/inner/panes_widget/signal_graph.rs:199`). The
//! module rustdoc (`signal_graph.rs:8-33`) documents this as a per-maker
//! placeholder because `SignalWrite` (`panes.rs:230-237`) carries no value
//! fields and `SignalGraph::writes` (`panes.rs:246-267`) does not read
//! `prev`/`new`. BUT the §15.3 `prev`/`new` Debug payload IS in the ring for
//! `Debug`-typed signals (`crates/openapp-signals/src/signal.rs:531-537`) — the
//! SAME payload the sibling Signal Backtrace pane already renders as `was → now`
//! (`panes.rs:1408-1422`, `field_debug_str` `panes.rs:1240-1254`).
//!
//! So a real `Signal::<i32>::set(41→42)` driven through the production paint
//! walk lands `signal::set { prev: Debug("41"), new: Debug("42") }` in the
//! shared ring, but the Signal Graph pane paints the was/now cells as `—`.
//!
//! # The production fix that greens it (card P4.7.SG-1)
//!
//! Extend `SignalWrite` with `prev`/`new`, populate them in `SignalGraph::writes`
//! via the proven `field_debug_str` read, and pass the real values (not `—`) at
//! the `signal_graph.rs:199` call site. The unchanged `format_row` then paints
//! the real before/after.
//!
//! # Pixel-witness BINDING (§15.5 no-feedback-loop honored)
//!
//! (a) drives a PRODUCTION-shape producer frame (`install_devtools` →
//! `HeadlessHarness` → `openapp_widget::WidgetApp::draw` → `Runtime::tick`) so a REAL
//! `Signal::set` on a non-#1 signal lands a `signal::set` event in the live ring,
//! then (b) paints the Signal Graph pane through the SAME production paint walk
//! (`App::draw → Runtime::tick → SignalGraphPaneWidget::paint`) by mounting the
//! pane AS the App root — the flame-witness `new_pane_harness` pattern
//! (`common/flame_witness.rs:214`, used by every flame pixel witness). This is
//! REQUIRED because the Signal Graph pane is the Cmd+8 EXTRA surface
//! (`window_widget.rs` `EXTRA_SURFACE_LABELS[2]`), which the default
//! `DevToolsRoot` MAIN draw does NOT paint (only the active extra surface is
//! painted, default ≠ SignalGraph) — confirmed empirically: a `DevToolsRoot`
//! App::draw renders the Flame / DirtyDiff / RepaintChain / HitTest / Signal
//! Backtrace panes but NO "Signal Graph — all writes in ring" header. Mounting
//! the pane as root is the production paint path for THIS pane.
//!
//! The assertion is on the RENDERED ROW TEXT — the pane's OWN record of the
//! label it painted, read back via `SignalGraphPaneWidget::painted_nodes()[].label`
//! (the FULL `<source>  was → now  (×n)` string, populated at the SAME draw-site
//! push where the pane emits its `draw_paragraph`). It is NOT a `SignalWrite`
//! field / a ring count / a const. The inspector only READS the shared ring; it
//! never `set`s the inspected signal — §15.5 binding holds. NEVER uses
//! `HeadlessHarness::open_secondary_window`.
//!
//! dr-00 (V5a) note — the pane's DRAWN glyphs are now width-elided to each
//! node's chip (an ellipsis, pinned GREEN by
//! `behav::dr00_signal_graph_labels_elide_within_chip`), so a narrow chip's
//! paint-cache glyph text drops the trailing `→ now`. That is a *display* bound;
//! this witness reads `painted_nodes()` — the pane's authoritative rendered-label
//! record, the SAME surface the sibling `signal_graph_label_elide` witness reads
//! and the surface the production draw site documents this witness keys on. The
//! was/now DATA-correctness invariant is unchanged; only the readback surface was
//! re-pointed from the width-elided paint cache to the pane's full-label record.
//!
//! # Why band-aid-immune
//!
//! The assertion is scoped to the SIGNAL GRAPH PANE's OWN rows (it asserts the
//! pane no longer paints its hard-coded `—  |  —` was/now placeholder pair, AND
//! that a Signal Graph row carries the real before→after). (i) Hard-coding
//! `"41"`/`"42"` fails — the witness discovers the real produced values. (ii)
//! Replacing `—` with a different constant fails the positive value check. (iii)
//! A sibling pane (Signal Backtrace) already rendering `41 → 42` does NOT green
//! this — the pane is mounted in ISOLATION as root, so only its own rows are
//! captured. (iv) Only a genuine read of `prev`/`new` flips it GREEN.
//!
//! # AP#18 revert-replay
//!
//! Reverting the call-site fix (back to `"—", "—"`) re-REDs; reverting the
//! `SignalGraph::writes` `prev`/`new` population re-REDs. Env:
//! `OPENAPP_SG1_WAS_NOW_REVERT=1`.
//!
//! # DO NOT delete, `#[ignore]`, or weaken this witness.
//!
//! It is the P4.7.SG-1 acceptance gate. Registry:
//! `docs/build/phase4.7-signalgraph/INDEX.md`.

// SEAM-WITNESS-REVERT-ENV: OPENAPP_SG1_WAS_NOW_REVERT=1
// SEAM-TEST-TAXONOMY: cell=C16×L5; kind=ap15-red-witness; mechanism=SignalGraphPaneWidget (Cmd+8 extra surface), painted in isolation as the App root through the production App::draw walk, renders the inspected app's real signal::set value-before→after in its was/now columns instead of the hard-coded `—`; asserts the pane no longer paints its `—  |  —` placeholder pair AND a row carries the real before/after

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use openapp_devtools::panes::SignalGraph;
use openapp_devtools::{install_devtools_with, with_current_subscriber, DevToolsConfig};
use openapp_paint::{Color, Paint};
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_signals::Signal;
use openapp_widget::{PaintCtx, Renderable, Widget};

// ════════════════════════════════════════════════════════════════════════
//  Producer root that performs a REAL Signal::<i32>::set during paint.
// ════════════════════════════════════════════════════════════════════════

struct SetDuringPaintRoot {
    sig: Signal<i32>,
}

impl SetDuringPaintRoot {
    fn new(initial: i32) -> Self {
        let _decoy: Signal<i32> = Signal::new(0);
        Self {
            sig: Signal::new(initial),
        }
    }
}

impl Renderable for SetDuringPaintRoot {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let prev = self.sig.get();
        self.sig.set(prev + 1);
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgb(0x20, 0x20, 0x28)));
    }
}

impl Widget for SetDuringPaintRoot {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "SetDuringPaintRoot"
    }
}

// ════════════════════════════════════════════════════════════════════════
//  Data-row readback — the pane's OWN record of the labels it rendered.
// ════════════════════════════════════════════════════════════════════════

/// The Signal Graph pane's own DATA rows: each node label carries the
/// `was → now` value pair (the `→` arrow `node_label` emits). Scoping on the
/// arrow is robust across the label format — post-Card-B the identity leads
/// with `<file>:<line>` (falling back to `sig#<id>` only when no caller-site
/// was captured), so the old `sig#`-token filter no longer selects the
/// source-led labels. The header / column-heading rows carry no `→`.
fn signal_graph_data_rows(labels: &[String]) -> Vec<&String> {
    labels.iter().filter(|t| t.contains('→')).collect()
}

// ════════════════════════════════════════════════════════════════════════
//  harness helpers
// ════════════════════════════════════════════════════════════════════════

/// Drive ≥3 production-shape producer frames so the root's in-paint
/// `Signal::set` lands `signal::set` events with genuine before→after pairs
/// (41→42, 42→43). Returns the real signal id (discovered from the ring).
fn drive_producer_frames(
    initial: i32,
) -> (
    openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    u64,
) {
    let _ = install_devtools_with(DevToolsConfig::default());
    let app = openapp_widget::WidgetApp::new_once(|| {
        openapp_widget::WidgetApp::root(SetDuringPaintRoot::new(initial))
    });
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = DEFAULT_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    for _ in 0..3 {
        let _ = harness.tick();
    }
    let sid = {
        let rt = harness.app().runtime(harness.window_id()).unwrap();
        let arena = rt.arena();
        let root = (arena.get(rt.root().unwrap()).unwrap() as &dyn std::any::Any)
            .downcast_ref::<SetDuringPaintRoot>()
            .unwrap();
        root.sig.id().as_u64()
    };
    (harness, sid)
}

/// Paint the Signal Graph pane through the production `App::draw → Runtime::tick
/// → SignalGraphPaneWidget::paint` walk by mounting it AS the App root (the
/// flame-witness `new_pane_harness` pattern), then read back the pane's OWN
/// record of the labels it rendered — `painted_nodes()[].label`. Reads the SAME
/// shared ring the producer wrote to.
///
/// dr-00 (V5a) reconciliation — the pane now width-elides the DRAWN glyphs to
/// each node's own chip (an ellipsis, not a mid-word clip; pinned by the
/// `behav::dr00_signal_graph_labels_elide_within_chip` pixel witness), so the
/// paint-cache glyph text of a NARROW chip no longer carries the trailing
/// `→ now`. That is a *display* bound. The was/now DATA-correctness invariant
/// this witness pins reads the pane's authoritative rendered-label record
/// `painted_nodes()[].label` — the FULL `<source>  was → now  (×n)` string the
/// pane renders, the SAME surface the sibling `signal_graph_label_elide` witness
/// reads and the EXACT surface the production draw site documents this witness
/// keys on (`signal_graph.rs`: "painted_nodes still records the FULL label …
/// the was_now witnesses key on the untruncated `→ now`"). Reverting the
/// call-site prev/new fix still re-REDs — `painted_nodes` records `format_row`'s
/// output, which carries `—  |  —` when the fix is reverted (AP#18 preserved).
fn painted_signal_graph_labels(
    producer: &mut openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
) -> Vec<String> {
    common::with_owned_signal_graph(producer, |pane| {
        pane.painted_nodes()
            .into_iter()
            .map(|node| node.label)
            .collect()
    })
}

// ════════════════════════════════════════════════════════════════════════
//  RED witness — the Signal Graph pane renders real was/now values
// ════════════════════════════════════════════════════════════════════════

#[test]
fn signal_graph_pane_renders_real_was_now_values() {
    on_main(|| {
        // 1. Drive the real producer (41 → 41→42, 42→43) and discover its id.
        let (mut producer, sid) = drive_producer_frames(41);
        assert_ne!(
            sid, 1,
            "[P4.7.SG-1 RED] precondition: the inspected producer signal must \
             be id != 1. Got sid=1 — witness inconclusive."
        );

        // 2. Paint the Signal Graph pane in isolation (its production paint path)
        //    and read back its OWN record of the labels it rendered.
        let labels = painted_signal_graph_labels(&mut producer);

        // (a) Non-vacuity: the pane painted its own DATA rows (the `was → now`
        //     value pair). Proves the producer's writes reached the pane through
        //     the ring and the harness is sound — rules out a broken-harness
        //     false RED.
        let data_rows = signal_graph_data_rows(&labels);
        assert!(
            !data_rows.is_empty(),
            "[P4.7.SG-1 RED] the Signal Graph pane must paint ≥1 data row \
             (a `<source>  was → now` row) for the producer's writes. None found \
             — the harness/ring wiring is broken, not the placeholder gap. \
             Painted: {}",
            labels.join(" | ")
        );

        // (b) RED FACT — NO Signal Graph data row may still carry the hard-coded
        //     `—  |  —` was/now placeholder PAIR once a real Debug write exists.
        //     `format_row` (signal_graph.rs:122) renders the was/now cells as
        //     `…  |  {before:>4}  |  {after:>4}`; at HEAD both are `—`, so every
        //     data row's tail is `  |     —  |     —`. The `—  |` substring (a
        //     padded em-dash directly before a column separator) is the
        //     placeholder fingerprint — present at HEAD, ABSENT once real values
        //     fill the cells.
        let any_placeholder_was_now = data_rows.iter().any(|r| r.contains("—  |"));
        assert!(
            !any_placeholder_was_now,
            "[P4.7.SG-1 RED — ARCH §15.5] the Signal Graph pane must NOT render \
             the hard-coded `—` was/now placeholder once the inspected signal \
             (sid={sid}) has real §15.3 prev/new payload in the ring. RED at \
             HEAD: the paint call site passes `\"—\", \"—\"` for was/now \
             (signal_graph.rs:199). GREEN when P4.7.SG-1 reads prev/new (via \
             field_debug_str, panes.rs:1240) and passes the real values. \
             Painted data rows: {}",
            data_rows
                .iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join(" || ")
        );

        // (c) Positive: a Signal Graph data row carries the real before→after of
        //     the inspected write (41 and 42, OR 42 and 43, in the same row).
        //     Reinforces (b): the placeholder is gone BECAUSE the real values
        //     are there (not merely deleted). Scoped to the pane's own rows.
        // Pin the complete latest actual value-bearing write.
        let expected = with_current_subscriber(|sub| {
            SignalGraph
                .writes(sub)
                .into_iter()
                .filter(|write| write.signal_id == sid)
                .max_by_key(|write| write.wall_time_ns)
                .map(|write| (write.prev.unwrap(), write.new.unwrap()))
        })
        .flatten()
        .unwrap();
        assert_ne!(expected.0, expected.1, "producer changes an actual value");
        let renders_real_pair = data_rows
            .iter()
            .any(|row| row.contains(&format!("{} → {}", expected.0, expected.1)));

        assert!(
            renders_real_pair,
            "[P4.7.SG-1 RED — ARCH §15.5] a Signal Graph data row must carry the \
             inspected write's real value-before AND value-after (sid={sid}, \
             41→42 / 42→43) in the was/now columns. RED at HEAD (cells are `—`). \
             GREEN when P4.7.SG-1 surfaces the real prev/new. Painted data \
             rows: {}",
            data_rows
                .iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join(" || ")
        );
    });
}
