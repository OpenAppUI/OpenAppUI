//! **Card P4 (GAPS G76) — the incremental AX publish is damage/dirty-scoped.**
//!
//! With an ACTIVE AccessKit adapter (VoiceOver on) a book-scale keystroke cost
//! 6.02 ms against 2.29 ms inactive; the publish was +3.7 ms and its two
//! dominant terms were `LaidOutParagraph::caret_rect` (29% of the frame) and
//! `attach_text_runs` / `ax_text_run_to_accesskit` (14% + 11%) — the per-frame
//! rebuild of the WHOLE document's text-run geometry + accesskit nodes on every
//! keystroke, even though one paragraph changed.
//!
//! These witnesses pin the two named hotspots to the CHANGED region, not the
//! document size, via the two __test-support counters:
//!
//!  * [`RichDocArea::ax_caret_rect_calls_for_test`] — per-grapheme `caret_rect`
//!    queries in the AX geometry loop (already block-version-keyed by the shape
//!    cache; this locks that in).
//!  * [`openapp_widget::test_support::ax_text_run_node_builds_for_test`] —
//!    synthetic `Role::TextRun` node builds in `attach_text_runs` (the P4 fix:
//!    the incremental publisher keeps an unchanged run's node instead of
//!    rebuilding one per document block).
//!
//! And the BAND-AID KILLER: the incremental-driven consumer's text-run node set
//! is FIELD-IDENTICAL (raw `accesskit::Node` `PartialEq`) to a from-scratch full
//! rebuild after the same edit — a skip that ever ships a stale node (missing a
//! geometry-shift, an alt-text splice, a wrap change) REDs this even though the
//! counters would still look "scoped".
//!
//! Band-aid-immune: every assertion reads a published `accesskit` node/counter,
//! never a source string; the equivalence routes through a real
//! `accesskit_consumer` (orphan/crash caught) AND compares resolved node fields.
#![forbid(unsafe_code)]

use openapp_widget::Styled as _;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_text::{RichDocModel, RichStyle};
use openapp_widget::adapter_handle::AdapterDemand;
use openapp_widget::test_support::{ax_text_run_node_builds_for_test, MockAccessKitAdapter};
use openapp_widget::WidgetApp;
use openapp_widgets::{rich_doc_area_shared, RichDocArea};

#[allow(unused_imports)]
use crate::common;
use common::consumer_apply::ConsumerHarness;

const WIN: Size = Size {
    width: 900.0,
    height: 700.0,
};

/// ~130-char body paragraph with per-block variation so no two shapes dedupe.
fn body(i: usize) -> String {
    // Card `w5-141c`: every odd paragraph is ONE line. A soft-wrapped paragraph
    // publishes no AX geometry (card `w5-165`'s degrade), so the geometry legs
    // below need single-line paragraphs to discriminate; the long, wrapping
    // ones stay the document's load.
    if i % 2 == 1 {
        return format!("Paragraph {i}: a short line.");
    }
    format!(
        "Paragraph {i}: the quick brown fox jumps over the lazy dog while the \
         pagination engine carves columns and reuses every unchanged shape."
    )
}

fn build(blocks: usize) -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    for i in 0..blocks {
        m.push_paragraph(&body(i), RichStyle::plain());
    }
    openapp_text::SharedRichDocModel::new(m)
}

struct Mounted {
    h: HeadlessHarness<WidgetApp>,
    mock: MockAccessKitAdapter,
}

/// Mount a paged (or continuous) `RichDocArea` over a `blocks`-paragraph doc
/// with an installed, ACTIVE (Incremental-demand) mock adapter, land a caret
/// mid-document, and warm the AX caches with a short typing burst.
fn mount(blocks: usize, paged: bool) -> Mounted {
    let model = build(blocks);
    let area = rich_doc_area_shared(model.clone())
        .font_size(16.0)
        .paged(paged);
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let mock = MockAccessKitAdapter::new();
    h.app_mut()
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime")
        .set_adapter_handle(mock.clone().into_adapter_handle());
    mock.set_demand(AdapterDemand::Incremental);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    // Land mid-document (steady typing path, not a doc-start checkpoint).
    if blocks > 8 {
        handle.scroll_to_page(usize::MAX / 2);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let pages = handle.current_page().map(|p| p + 1).unwrap_or(0);
        handle.scroll_to_page(pages / 2);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }
    h.click_at(Point::new(WIN.width / 2.0, WIN.height / 2.0));
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    // Warmup — fill the per-block text/geometry caches AND the incremental
    // publisher's per-run emit-version store (first incremental emits every
    // run; the rest skip the unchanged ones).
    for _ in 0..6 {
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: "w".into() }.build(),
            );
            h.tick()
        };
    }
    Mounted { h, mock }
}

/// The (caret_rect, node_builds) a single steady-state keystroke incurs on a
/// `blocks`-paragraph doc, measured with the two __test-support counters.
fn one_keystroke_counts(blocks: usize, paged: bool) -> (u64, u64) {
    let mut m = mount(blocks, paged);
    m.mock.clear_recorded_updates();
    // Reset both counters immediately before the ONE measured keystroke.
    let _ = RichDocArea::ax_caret_rect_calls_for_test();
    let _ = ax_text_run_node_builds_for_test();
    {
        let _ = m.h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "x".into() }.build(),
        );
        m.h.tick()
    };
    let caret = RichDocArea::ax_caret_rect_calls_for_test();
    let builds = ax_text_run_node_builds_for_test();
    (caret, builds)
}

/// **Node-build re-attach is O(changed region), not O(document).** A one-char
/// edit in a 300-paragraph book rebuilds essentially as many synthetic
/// `TextRun` nodes as the same edit in a 3-paragraph doc — NOT one per block.
///
/// Pre-P4 the incremental publisher rebuilt one node per document block every
/// keystroke (300 for the book vs 3 for the small doc); this asserts the book
/// count does not scale with block count.
#[test]
fn text_run_node_builds_scale_with_changed_region_not_document_size() {
    for paged in [false, true] {
        let (_c_small, small_builds) = one_keystroke_counts(3, paged);
        let (_c_book, book_builds) = one_keystroke_counts(300, paged);
        // The book is 100× the blocks; a per-document rebuild would be ~300.
        // Allow a small constant slack over the small-doc count for a wrap /
        // page-boundary reflow, but forbid any scaling with block count.
        assert!(
            book_builds <= small_builds + 4,
            "paged={paged}: incremental keystroke rebuilt {book_builds} TextRun nodes at \
             300 paragraphs vs {small_builds} at 3 — the re-attach is scaling with the \
             DOCUMENT, not the changed region (G76 attach_text_runs / \
             ax_text_run_to_accesskit hotspot)"
        );
        // Absolute ceiling: a scoped keystroke touches a handful of runs, never
        // hundreds. (Independent of the small-doc baseline so a regression that
        // inflated BOTH still trips.)
        assert!(
            book_builds < 16,
            "paged={paged}: {book_builds} TextRun node builds for one keystroke is not a \
             changed-region re-attach"
        );
    }
}

/// **The `caret_rect` geometry recomputation is O(changed region).** The
/// block-version-keyed shape cache already scopes it; this locks it in — a
/// regression that recomputed every visible/whole-document paragraph's
/// per-grapheme geometry each keystroke would make the book count scale with
/// block count.
#[test]
fn ax_caret_rect_queries_scale_with_changed_region_not_document_size() {
    for paged in [false, true] {
        let (small_caret, _b) = one_keystroke_counts(3, paged);
        let (book_caret, _b) = one_keystroke_counts(300, paged);
        // The book has 100× the paragraphs; an O(document) geometry recompute
        // would cost ~100× the queries. A scoped recompute costs the edited
        // paragraph's grapheme count regardless of doc size — a small constant
        // multiple (paged boundary neighbours) of the small-doc count, never a
        // multiplicative blow-up. `< 3×` forbids any scaling with block count
        // while tolerating that constant.
        assert!(
            book_caret < small_caret * 3,
            "paged={paged}: {book_caret} caret_rect queries at 300 paragraphs vs \
             {small_caret} at 3 — the AX geometry recompute is scaling with the DOCUMENT, \
             not the edited paragraph (G76 caret_rect hotspot)"
        );
    }
}

/// Every `Role::TextRun` node in an update, by id.
fn text_run_nodes(update: &accesskit::TreeUpdate) -> Vec<(accesskit::NodeId, accesskit::Node)> {
    update
        .nodes
        .iter()
        .filter(|(_, n)| n.role() == accesskit::Role::TextRun)
        .cloned()
        .collect()
}

/// **BAND-AID KILLER — the incremental-driven text-run tree equals a full
/// rebuild.** Seed a real `accesskit_consumer` from the activation snapshot,
/// apply each keystroke's incremental update (which SKIPS unchanged runs),
/// then assert the folded (last-wins) node the consumer holds for every
/// `TextRun` id is FIELD-IDENTICAL to what a from-scratch full rebuild produces
/// after the same edits. A skip that shipped a stale node — a geometry shift,
/// an alt-text splice, a wrap change the version fold missed — diverges here.
#[test]
fn incremental_text_runs_are_field_identical_to_a_full_rebuild() {
    let mut m = mount(300, true);
    // Activation snapshot: seed the consumer + the folded node map. (This also
    // resets the incremental emit-version store, so the next keystroke
    // re-establishes the baseline before steady-state skipping resumes.)
    let activation =
        m.h.app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime")
            .publish_full_ax_tree()
            .into_accesskit();
    let mut folded: HashMap<accesskit::NodeId, accesskit::Node> =
        activation.nodes.iter().cloned().collect();
    let mut harness = ConsumerHarness::seed(activation);

    // A run of keystrokes; each keystroke's incremental update is applied to the
    // consumer AND folded into the node map (last-wins = what the AT client
    // holds). After the first (baseline) keystroke the publisher skips unchanged
    // runs, so the folded map keeps the activation node for every untouched
    // paragraph — exactly the case the equivalence must survive.
    let mut saw_a_skip = false;
    for _ in 0..5 {
        m.mock.clear_recorded_updates();
        {
            let _ = m.h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: "z".into() }.build(),
            );
            m.h.tick()
        };
        let updates = m.mock.recorded_updates();
        assert!(
            !updates.is_empty(),
            "a keystroke under an active adapter must forward at least one \
             incremental TreeUpdate (the VoiceOver text-change / caret-move event)"
        );
        for u in updates {
            let run_count = text_run_nodes(&u).len();
            if run_count < 50 {
                // Far fewer than the ~document's worth of runs ⇒ the skip fired.
                saw_a_skip = true;
            }
            harness
                .apply(u.clone())
                .expect("incremental keystroke frame must not crash the consumer");
            for (id, node) in u.nodes {
                folded.insert(id, node);
            }
        }
    }
    assert!(
        saw_a_skip,
        "no keystroke ever emitted a scoped (sub-document) run set — the skip \
         path never engaged, so this equivalence would not be discriminating"
    );

    // A from-scratch full rebuild AFTER the same edits — the oracle.
    let full =
        m.h.app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime")
            .publish_full_ax_tree()
            .into_accesskit();
    let full_runs = text_run_nodes(&full);
    assert!(
        full_runs.len() > 100,
        "the book's full rebuild should carry a run per block (sanity: {} runs)",
        full_runs.len()
    );

    // Every text-run node the full rebuild produces must be exactly what the
    // incremental-driven client is holding.
    let full_run_ids: HashSet<accesskit::NodeId> = full_runs.iter().map(|(id, _)| *id).collect();
    for (id, full_node) in &full_runs {
        let inc = folded.get(id).unwrap_or_else(|| {
            panic!(
                "full rebuild has TextRun {id:?} the incremental client never \
                 received (a dropped/never-emitted run)"
            )
        });
        assert!(
            inc == full_node,
            "TextRun {id:?} diverges: the incremental-driven client holds a node \
             the full rebuild disagrees with (a stale skip shipped to VoiceOver).\n \
             full = {full_node:?}\n incr = {inc:?}"
        );
    }
    // And the incremental client must not be holding a stale TextRun the full
    // rebuild dropped (folded ⊇ full over the run role).
    let folded_run_ids: HashSet<accesskit::NodeId> = folded
        .iter()
        .filter(|(_, n)| n.role() == accesskit::Role::TextRun)
        .map(|(id, _)| *id)
        .collect();
    assert_eq!(
        folded_run_ids, full_run_ids,
        "the incremental client's live TextRun id set must equal the full \
         rebuild's (no orphaned/stale run kept, none missing)"
    );
}

/// **BAND-AID KILLER (P4.fix1) — a backing-SCALE change between two incremental
/// publishes re-emits every visible run's geometry; the skip key is NOT the
/// producer version alone.**
///
/// The equivalence above holds `scale` (and `parent_bounds`) FIXED, so it can
/// only exercise the version leg of the skip key. But a run's emitted absolute
/// `bounds` + scaled `character_positions`/`character_widths` are finished at
/// PUBLISH time from the OS backing `scale` and the widget's window-mapped box —
/// inputs the producer's `version` fold structurally cannot see. A version-only
/// skip therefore strands a stale-geometry node in the AT client whenever the
/// backing scale moves (a VoiceOver user dragging the window between a Retina
/// and a non-Retina monitor at the same logical size) with the producer version
/// unchanged — the steady-state Incremental path, not a full rebuild.
///
/// This drives exactly that: populate the skip store at scale 1, FLIP the live
/// backing scale to 2, then one keystroke's incremental publish must leave the
/// consumer field-identical to a from-scratch rebuild AT scale 2. A version-only
/// key keeps every unchanged run's scale-1 node (half-scale positions/widths,
/// stale absolute bounds) → this REDs; the full `(version, scale, parent-origin)`
/// key re-emits them at scale 2 → GREEN.
#[test]
fn incremental_text_runs_survive_a_backing_scale_change() {
    use std::cell::Cell;
    let mut m = mount(300, true);

    // A live, mutable backing scale. The runtime reads `scale_factor()` fresh on
    // every publish, so flipping this cell changes the scale the NEXT publish
    // composes run geometry at (mount warmed everything at 1.0).
    let scale_cell = Rc::new(Cell::new(1.0f32));
    {
        let sc = Rc::clone(&scale_cell);
        let runtime =
            m.h.app_mut()
                .runtime_mut(WindowId::MAIN)
                .expect("registered window");
        runtime.set_headless_scale_factor(None);
        runtime.bind_window_sink(std::rc::Rc::new(
            openapp_widgets_testkit::RecordingWindowSink::with_scale_provider(Rc::new(move || {
                sc.get()
            })),
        ));
    }

    // Activation snapshot at scale 1 → seed the consumer + folded map. (This
    // CLEARS the skip store; the next keystrokes re-establish it at scale 1.)
    let activation =
        m.h.app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime")
            .publish_full_ax_tree()
            .into_accesskit();
    // Capture the scale-1 visible-run geometry BEFORE the snapshot is consumed —
    // the self-guard below proves scale 2 genuinely moves it.
    let scale1_runs: HashMap<accesskit::NodeId, accesskit::Node> =
        text_run_nodes(&activation).into_iter().collect();
    let mut folded: HashMap<accesskit::NodeId, accesskit::Node> =
        activation.nodes.iter().cloned().collect();
    let mut harness = ConsumerHarness::seed(activation);

    // Two steady-state keystrokes at scale 1: the first re-establishes the store
    // baseline post-activation, the second exercises the skip (unchanged runs
    // keep their scale-1 node). The store is now fully populated AT scale 1.
    for _ in 0..2 {
        m.mock.clear_recorded_updates();
        {
            let _ = m.h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: "z".into() }.build(),
            );
            m.h.tick()
        };
        for u in m.mock.recorded_updates() {
            harness
                .apply(u.clone())
                .expect("scale-1 keystroke must not crash the consumer");
            for (id, node) in u.nodes {
                folded.insert(id, node);
            }
        }
    }

    // FLIP the backing scale (the DPI change).
    scale_cell.set(2.0);

    // One keystroke at the new scale → an incremental publish that composes run
    // geometry at scale 2. A version-only skip keeps every unchanged run's
    // scale-1 node here; the full emit key re-emits them at scale 2.
    m.mock.clear_recorded_updates();
    {
        let _ = m.h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "z".into() }.build(),
        );
        m.h.tick()
    };
    let scale2_updates = m.mock.recorded_updates();
    assert!(
        !scale2_updates.is_empty(),
        "a keystroke under an active adapter must forward at least one \
         incremental TreeUpdate (the caret-move / text-change event)"
    );
    for u in scale2_updates {
        harness
            .apply(u.clone())
            .expect("scale-2 keystroke must not crash the consumer");
        for (id, node) in u.nodes {
            folded.insert(id, node);
        }
    }

    // Oracle: a from-scratch full rebuild AT scale 2.
    let full =
        m.h.app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime")
            .publish_full_ax_tree()
            .into_accesskit();
    let full_runs = text_run_nodes(&full);
    assert!(
        full_runs.len() > 100,
        "the book's full rebuild should carry a run per block (sanity: {} runs)",
        full_runs.len()
    );

    // Self-guard: scale 2 GENUINELY moves geometry for an UNCHANGED-text run —
    // find a run whose character_lengths match the scale-1 activation (same
    // text, i.e. NOT the edited paragraph) but whose character_positions differ.
    // Without this, a vacuous test (scale flip silently ignored) could pass; its
    // existence proves a version-only skip of such a run WOULD strand stale
    // geometry, so the equivalence below is discriminating for the scale leg.
    let scale_moved_an_unchanged_run = full_runs.iter().any(|(id, n2)| {
        let Some(n1) = scale1_runs.get(id) else {
            return false;
        };
        n1.character_lengths() == n2.character_lengths()
            && n1.character_positions() != n2.character_positions()
            && n2.character_positions().is_some()
    });
    assert!(
        scale_moved_an_unchanged_run,
        "no unchanged-text run's geometry moved between scale 1 and scale 2 — the \
         backing-scale flip did not take, so this witness cannot discriminate a \
         stale-geometry skip"
    );

    // Every TextRun the incremental-driven client holds must be field-identical
    // to the scale-2 rebuild — the stale-skip catcher.
    let full_run_ids: HashSet<accesskit::NodeId> = full_runs.iter().map(|(id, _)| *id).collect();
    for (id, full_node) in &full_runs {
        let inc = folded.get(id).unwrap_or_else(|| {
            panic!(
                "scale-2 full rebuild has TextRun {id:?} the incremental client \
                 never received"
            )
        });
        assert!(
            inc == full_node,
            "TextRun {id:?} diverges after a backing-scale change: the \
             incremental-driven client holds a STALE-geometry node the scale-2 \
             full rebuild disagrees with (a version-only skip shipped scale-1 \
             bounds/positions to VoiceOver).\n full = {full_node:?}\n incr = {inc:?}"
        );
    }
    let folded_run_ids: HashSet<accesskit::NodeId> = folded
        .iter()
        .filter(|(_, n)| n.role() == accesskit::Role::TextRun)
        .map(|(id, _)| *id)
        .collect();
    assert_eq!(
        folded_run_ids, full_run_ids,
        "the incremental client's live TextRun id set must equal the scale-2 \
         full rebuild's"
    );
}
