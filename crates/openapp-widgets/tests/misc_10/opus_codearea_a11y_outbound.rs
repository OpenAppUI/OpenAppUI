//! **CodeArea × A11y (seam #5) — OUTBOUND text-semantics deep gate.**
//!
//! Complements `code_area_a11y_shipgate.rs` (which pins the node role, the
//! run/line shape, and the happy-path consumer acceptance) with the parts
//! that only misbehave under *change over time* and *scale*:
//!
//! - **Stable reserved-range run ids.** The synthetic `Role::TextRun`
//!   children live in `[2^62, 2^63)` and must keep the SAME `NodeId` per
//!   `(widget, run index)` across successive publishes, so an AT client's
//!   reading cursor survives an edit. Shrinking the buffer drops exactly the
//!   excess ids (monotone allocator never recycles them); growing re-mints
//!   FRESH ids above the high-water mark.
//! - **Selection round-trips** — random multibyte buffers × random
//!   boundary-snapped caret/anchor bytes → `(run, character)` → the REAL
//!   `accesskit_consumer` text engine, asserting the consumer's global
//!   USV index and reassembled selection text match the byte truth.
//! - **Geometry legs are gated to the visible band.** Visible runs carry
//!   `bounds`/`character_positions`/`character_widths`; off-screen runs of a
//!   200-line buffer carry NONE — yet selection/line reporting stays exact
//!   for an off-screen caret (the accesskit degradation contract). Run
//!   bounds shift with `scroll_y` after a wheel event; the consumer resolves
//!   non-degenerate bounding boxes for a visible-band range only.
//!
//! AP#18 load-bearing reverts (each test names the product change that REDs
//! it):
//! - Make `attach_text_runs` clear+re-mint `ids` every call → the stability
//!   and shrink-then-grow gates RED (ids churn / dropped ids resurrect).
//! - Delete the `ids.drain(content.runs.len()..)` block → `shrink_then_grow`
//!   REDs (the truncated ids get reused instead of re-minted).
//! - Ungate the geometry legs (publish bounds for every line) → the
//!   `offscreen … carry no geometry` asserts RED.
//! - Drop `- self.scroll_y.peek()` from the run `bounds` y → the scrolled
//!   gate REDs (bounds no longer track scroll).
//! - Break the `position()` byte→(run,char) mapping (e.g. count bytes not
//!   graphemes) → the property round-trips RED on a multibyte buffer.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, UiEvent, WindowId};
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{code_area, code_area_shared};

// ── copied helpers (test files cannot import each other) ──────────────
const WIN: Size = Size {
    width: 900.0,
    height: 600.0,
};
/// The widget's line grid: `font_size 13 × 1.5`.
const LH: f32 = 13.0 * 1.5;
/// Reserved synthetic-`TextRun` NodeId window `[2^62, 2^63)`.
const RUN_ID_LO: u64 = 1u64 << 62;
const RUN_ID_HI: u64 = 1u64 << 63;

fn buffer(lines: usize) -> String {
    (0..lines)
        .map(|i| format!("line {i} of the demo buffer"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn harness_over(
    model: openapp_text::SharedTextModel<openapp_text::GapBuffer>,
) -> HeadlessHarness<WidgetApp> {
    let area = code_area_shared(model);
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
    h
}

// ── local helpers ─────────────────────────────────────────────────────

/// The CodeArea's published node in a full-tree update.
fn editor_node(update: &accesskit::TreeUpdate) -> &accesskit::Node {
    &update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == accesskit::Role::MultilineTextInput)
        .expect("CodeArea publishes a MultilineTextInput node")
        .1
}

/// The editor's synthetic `TextRun` child ids, in reading (line) order.
fn run_ids(update: &accesskit::TreeUpdate) -> Vec<accesskit::NodeId> {
    editor_node(update)
        .children()
        .iter()
        .copied()
        .filter(|id| id.0 >= RUN_ID_LO && id.0 < RUN_ID_HI)
        .collect()
}

fn node_of(update: &accesskit::TreeUpdate, id: accesskit::NodeId) -> Option<&accesskit::Node> {
    update
        .nodes
        .iter()
        .find(|(nid, _)| *nid == id)
        .map(|(_, n)| n)
}

fn full_tree(h: &HeadlessHarness<WidgetApp>) -> accesskit::TreeUpdate {
    h.app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .publish_full_ax_tree()
        .into_accesskit()
}

/// Role-based descent to the editor node in a built consumer tree (the
/// consumer's multi-tree NodeId is not the wire id).
fn find_editor<'a>(n: accesskit_consumer::Node<'a>) -> Option<accesskit_consumer::Node<'a>> {
    if n.role() == accesskit::Role::MultilineTextInput {
        return Some(n);
    }
    n.children().find_map(find_editor)
}

fn scroll(dy: f32) -> UiEvent {
    UiEvent::Scroll {
        phase: openapp_platform::ScrollPhase::Moved,
        pos: Point::new(400.0, 300.0),
        delta_x: 0.0,
        delta_y: dy,
        modifiers: Modifiers::default(),
    }
}

/// A tiny deterministic LCG — no external RNG crate on the test surface.
struct Rng(u64);
impl Rng {
    fn u32(&mut self) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) as u32
    }
    fn below(&mut self, n: usize) -> usize {
        (self.u32() as usize) % n
    }
}

/// Single-scalar graphemes only (no combining marks) so a `char` boundary IS
/// a grapheme boundary — the widget snaps with `next_boundary` (grapheme),
/// and for this pool that is identical to flooring to `is_char_boundary`.
/// Widths in bytes: ' '/'a'/'b'/'x' = 1, 'é' = 2, '—'/'中' = 3, '🚀' = 4.
const POOL: &[char] = &['a', 'b', 'x', ' ', 'é', '—', '中', '🚀'];

/// Random buffer of `lines` lines, each 1..=6 chars (never empty — an
/// empty trailing run is a distinct edge, probed separately).
fn rand_buffer(rng: &mut Rng, lines: usize) -> String {
    (0..lines)
        .map(|_| {
            let len = 1 + rng.below(6);
            (0..len)
                .map(|_| POOL[rng.below(POOL.len())])
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Floor `b` to a char boundary (== grapheme boundary for `POOL`).
fn snap(s: &str, b: usize) -> usize {
    let mut b = b.min(s.len());
    while !s.is_char_boundary(b) {
        b -= 1;
    }
    b
}

// ══════════════════════════════════════════════════════════════════════
// 1. Widget-level run shape (multibyte, no harness).
// ══════════════════════════════════════════════════════════════════════

/// `character_lengths` must be per-GRAPHEME UTF-8 byte counts that sum to the
/// run's byte length and count to the run's grapheme count — over random
/// multibyte buffers. RED if `position`/run construction counted bytes as
/// characters. Negative control: the em-dash line carries a `3` length.
#[test]
fn character_lengths_are_per_grapheme_and_sum_to_bytes_property() {
    let mut rng = Rng(0xC0DE_A11C);
    for _ in 0..120 {
        let lines = 1 + rng.below(5);
        let buf = rand_buffer(&mut rng, lines);
        let area = code_area(openapp_text::GapBuffer::from(buf.clone()));
        let content = Widget::accessibility_text(&area).expect("text semantics");
        assert_eq!(content.runs.len(), lines, "one run per line");
        // Reassemble the buffer from run texts (they include the breaks).
        let joined: String = content.runs.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(joined, buf, "run texts concatenate to the buffer verbatim");
        for run in &content.runs {
            let sum: usize = run.character_lengths.iter().map(|&l| l as usize).sum();
            assert_eq!(
                sum,
                run.text.len(),
                "character_lengths sum to the run byte length"
            );
            assert_eq!(
                run.character_lengths.len(),
                run.text.chars().count(),
                "one character_length per grapheme (single-scalar pool)"
            );
        }
    }
    // Negative control: a real multibyte grapheme is ONE character of width 3.
    let area = code_area(openapp_text::GapBuffer::from("a—b".to_string()));
    let content = Widget::accessibility_text(&area).unwrap();
    assert_eq!(content.runs[0].character_lengths, vec![1, 3, 1]);
}

// ══════════════════════════════════════════════════════════════════════
// 2. Stable reserved-range run ids across publishes / shrink / grow.
// ══════════════════════════════════════════════════════════════════════

/// The SAME `NodeId` per run index must survive an in-line edit that keeps
/// the line count (the AT reading-cursor stability contract). RED if
/// `attach_text_runs` re-minted ids each publish. Non-vacuous: the run VALUE
/// changes (proving an edit really happened) while the id is unchanged.
#[test]
fn run_ids_are_stable_across_publishes_after_in_line_edit() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(
        "aaa\nbbb\nccc".to_string(),
    ));
    let area = code_area_shared(model);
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

    let before = full_tree(&h);
    let ids_before = run_ids(&before);
    assert_eq!(ids_before.len(), 3);
    assert!(
        ids_before
            .iter()
            .all(|id| id.0 >= RUN_ID_LO && id.0 < RUN_ID_HI),
        "run ids live in the reserved [2^62, 2^63) window"
    );
    assert_eq!(
        node_of(&before, ids_before[1]).unwrap().value(),
        Some("bbb\n")
    );

    // In-line edit of line 1: "bbb" -> "BBBBB". Line count unchanged (3).
    assert!(handle.replace(4..7, "BBBBB").is_ok());
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let after = full_tree(&h);
    let ids_after = run_ids(&after);

    assert_eq!(
        ids_after, ids_before,
        "run ids must be byte-identical per index"
    );
    assert_eq!(
        node_of(&after, ids_after[1]).unwrap().value(),
        Some("BBBBB\n"),
        "same id, fresh value — the edit really landed (not a vacuous pass)"
    );
}

/// A caret move with NO text change must not perturb the run ids.
/// RED if id allocation keyed on anything but (widget, run index).
#[test]
fn selection_only_change_keeps_run_ids_stable() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(
        "one\ntwo\nthree".to_string(),
    ));
    let area = code_area_shared(model);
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

    let ids_before = run_ids(&full_tree(&h));
    handle.set_caret(9); // line 2
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let ids_after = run_ids(&full_tree(&h));
    assert_eq!(
        ids_after, ids_before,
        "moving the caret must not re-mint run ids"
    );
}

/// Shrinking the buffer shortens the parent's run-children list to exactly
/// the surviving line count, and the survivors are the id PREFIX (ids 0..k
/// of the original). RED if the shrink path re-parented survivors.
#[test]
fn shrink_shortens_children_and_survivors_are_the_id_prefix() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(5)));
    let area = code_area_shared(model);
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

    let ids5 = run_ids(&full_tree(&h));
    assert_eq!(ids5.len(), 5);

    handle.set_text(&buffer(3)); // 5 -> 3 lines
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let shrunk = full_tree(&h);
    let ids3 = run_ids(&shrunk);

    assert_eq!(
        ids3.len(),
        3,
        "children list shortened to the surviving line count"
    );
    assert_eq!(ids3, ids5[..3], "survivors keep the original prefix ids");
    // The two dropped ids are gone from the published node set.
    for dropped in &ids5[3..] {
        assert!(
            node_of(&shrunk, *dropped).is_none(),
            "dropped run id {dropped:?} must not appear as a node after shrink"
        );
    }
}

/// Growing the buffer keeps the surviving prefix stable and mints FRESH ids
/// (above the previous high-water mark) for the new lines, all in the
/// reserved window. RED if grow reused stale slots.
#[test]
fn grow_remints_fresh_reserved_ids_for_new_lines() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(3)));
    let area = code_area_shared(model);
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

    let ids3 = run_ids(&full_tree(&h));
    assert_eq!(ids3.len(), 3);
    let hi_water = ids3.iter().map(|id| id.0).max().unwrap();

    handle.set_text(&buffer(5)); // 3 -> 5 lines
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let ids5 = run_ids(&full_tree(&h));

    assert_eq!(ids5.len(), 5);
    assert_eq!(&ids5[..3], &ids3[..], "prefix stable across growth");
    for fresh in &ids5[3..] {
        assert!(
            fresh.0 > hi_water,
            "new-line ids are minted above the high-water mark"
        );
        assert!(
            fresh.0 >= RUN_ID_LO && fresh.0 < RUN_ID_HI,
            "fresh ids stay reserved"
        );
    }
    // All five ids distinct.
    let mut sorted: Vec<u64> = ids5.iter().map(|id| id.0).collect();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), 5, "all run ids distinct");
}

/// The monotone-allocator gate: after shrink THEN grow, the re-added lines
/// get BRAND-NEW ids — the shrunk ids are dropped for good, never recycled.
/// RED if the `ids.drain(content.runs.len()..)` block is removed (the stale
/// ids would be resurrected instead of re-minted).
#[test]
fn shrink_then_grow_remints_rather_than_resurrecting_dropped_ids() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(5)));
    let area = code_area_shared(model);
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

    let ids5 = run_ids(&full_tree(&h));
    assert_eq!(ids5.len(), 5);

    handle.set_text(&buffer(3)); // shrink 5 -> 3 (drops ids5[3], ids5[4])
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(run_ids(&full_tree(&h)).len(), 3);

    handle.set_text(&buffer(5)); // grow 3 -> 5
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let regrown = run_ids(&full_tree(&h));

    assert_eq!(regrown.len(), 5);
    assert_eq!(
        &regrown[..3],
        &ids5[..3],
        "the never-dropped prefix is still stable"
    );
    // Lines 3,4 must NOT be the original ids5[3],ids5[4] — those were dropped.
    assert_ne!(
        regrown[3], ids5[3],
        "dropped id must not be resurrected on line 3"
    );
    assert_ne!(
        regrown[4], ids5[4],
        "dropped id must not be resurrected on line 4"
    );
    assert!(
        regrown[3].0 > ids5[4].0 && regrown[4].0 > ids5[4].0,
        "re-minted ids are strictly above the old high-water mark"
    );
}

// ══════════════════════════════════════════════════════════════════════
// 3. Selection mapping round-trips through the REAL consumer text engine.
// ══════════════════════════════════════════════════════════════════════

/// Property: a random boundary-snapped caret byte maps through
/// `(run, character)` to the SAME global USV (scalar) index and line the
/// consumer computes from the buffer truth — over random multibyte buffers.
/// RED if `position()` miscounts multibyte graphemes. A single reused
/// harness (set_text between cases) keeps this fast.
#[test]
fn caret_byte_round_trips_to_consumer_global_index_property() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::new());
    let area = code_area_shared(model);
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

    let mut rng = Rng(0x5EED_1234);
    for _ in 0..90 {
        let lines = 1 + rng.below(4);
        let buf = rand_buffer(&mut rng, lines);
        handle.set_text(&buf);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let caret = snap(&buf, rng.below(buf.len() + 1));
        handle.set_caret(caret);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let update = full_tree(&h);
        let tree = accesskit_consumer::Tree::new(update, true);
        let node = find_editor(tree.state().root()).expect("editor accepted");
        let focus = node
            .text_selection_focus()
            .expect("caret visible to consumer");

        let expect_usv = buf[..caret].chars().count();
        assert_eq!(
            focus.to_global_usv_index(),
            expect_usv,
            "buf={buf:?} caret={caret}: consumer USV index must match the byte truth"
        );
        let expect_line = buf[..caret].matches('\n').count();
        assert_eq!(
            focus.to_line_index(),
            expect_line,
            "buf={buf:?} caret={caret}: consumer line index must match newline count before caret"
        );
    }
}

/// Property: a random boundary-snapped selection RANGE reassembles, through
/// the consumer, to exactly the buffer slice — and the anchor/focus USV
/// indices match the endpoint byte truth. RED if the run/character mapping
/// or the run VALUES are wrong (e.g. breaks dropped from run text).
#[test]
fn selection_range_round_trips_to_consumer_text_property() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::new());
    let area = code_area_shared(model);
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

    let mut rng = Rng(0xA5A5_F00D);
    for _ in 0..90 {
        let lines = 1 + rng.below(4);
        let buf = rand_buffer(&mut rng, lines);
        handle.set_text(&buf);
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let p = snap(&buf, rng.below(buf.len() + 1));
        let q = snap(&buf, rng.below(buf.len() + 1));
        let (lo, hi) = (p.min(q), p.max(q));
        handle.select(lo..hi); // anchor = lo, caret = hi
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        let update = full_tree(&h);
        let tree = accesskit_consumer::Tree::new(update, true);
        let node = find_editor(tree.state().root()).expect("editor accepted");

        let sel = node.text_selection().expect("selection published");
        assert_eq!(
            sel.text(),
            buf[lo..hi],
            "buf={buf:?} [{lo}..{hi}]: consumer must reassemble exactly the byte slice"
        );
        let anchor = node.text_selection_anchor().unwrap().to_global_usv_index();
        let focus = node.text_selection_focus().unwrap().to_global_usv_index();
        assert_eq!(
            anchor,
            buf[..lo].chars().count(),
            "anchor USV == chars before lo"
        );
        assert_eq!(
            focus,
            buf[..hi].chars().count(),
            "focus USV == chars before hi"
        );
    }
}

/// Edge: internal BLANK lines (empty content but a real terminator) — each
/// blank run carries value "\n", so the consumer round-trips the buffer and
/// a caret on a blank line reports the right line. RED if a blank line
/// dropped its run or its terminator.
#[test]
fn blank_internal_lines_round_trip() {
    let buf = "alpha\n\n\nomega".to_string(); // lines: "alpha","","","omega"
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buf.clone()));
    let area = code_area_shared(model);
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

    // Caret at the start of the second blank line (byte 7: "alpha\n" =6, "\n"=1).
    handle.set_caret(7);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let update = full_tree(&h);
    assert_eq!(
        run_ids(&update).len(),
        4,
        "four runs incl. the two blank lines"
    );

    let tree = accesskit_consumer::Tree::new(update, true);
    let node = find_editor(tree.state().root()).expect("editor accepted");
    assert_eq!(
        node.document_range().text(),
        buf,
        "buffer reassembles across blank runs"
    );
    let focus = node.text_selection_focus().unwrap();
    assert_eq!(
        focus.to_line_index(),
        2,
        "caret sits on the second blank line (index 2)"
    );
}

// ══════════════════════════════════════════════════════════════════════
// 4. Geometry legs — gated to the visible band; exact selection off-screen.
// ══════════════════════════════════════════════════════════════════════

/// Over a 200-line buffer, VISIBLE runs carry the full geometry triple
/// (bounds + parallel character_positions/widths) while OFF-SCREEN runs
/// carry none — yet every run still carries text (`character_lengths`).
/// RED if the geometry gate is removed (all 200 runs would carry bounds).
#[test]
fn visible_runs_carry_geometry_offscreen_runs_do_not() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(200)));
    let h = harness_over(model);
    let update = full_tree(&h);
    let ids = run_ids(&update);
    assert_eq!(ids.len(), 200, "one run per line even for a large buffer");

    // ~600px / 19.5px ≈ 31 (+1 overscan) visible.
    let with_bounds = ids
        .iter()
        .filter(|id| node_of(&update, **id).and_then(|n| n.bounds()).is_some())
        .count();
    assert!(
        (1..=40).contains(&with_bounds),
        "only the visible band (~32 lines) carries bounds, got {with_bounds} of 200"
    );

    // Line 0 is visible: full geometry, parallel arrays.
    let r0 = node_of(&update, ids[0]).unwrap();
    assert!(r0.bounds().is_some(), "visible run 0 carries bounds");
    let clen0 = r0.character_lengths().len();
    assert_eq!(
        r0.character_positions().map(|p| p.len()),
        Some(clen0),
        "positions parallel"
    );
    assert_eq!(
        r0.character_widths().map(|w| w.len()),
        Some(clen0),
        "widths parallel"
    );

    // Line 150 is off-screen: NO geometry, but text semantics intact.
    let r150 = node_of(&update, ids[150]).unwrap();
    assert!(r150.bounds().is_none(), "off-screen run carries no bounds");
    assert!(
        r150.character_positions().is_none(),
        "off-screen run carries no positions"
    );
    assert!(
        r150.character_widths().is_none(),
        "off-screen run carries no widths"
    );
    assert!(
        !r150.character_lengths().is_empty(),
        "off-screen run STILL carries its text"
    );
    assert_eq!(
        r150.value(),
        Some("line 150 of the demo buffer\n"),
        "off-screen value intact"
    );
}

/// A caret on an OFF-SCREEN line still reports its exact global index and
/// line to the consumer — the accesskit degradation contract (geometry may
/// be absent; text semantics may not). RED if selection reporting leaned on
/// the (absent) geometry.
#[test]
fn offscreen_caret_selection_reporting_stays_exact() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(200)));
    let area = code_area_shared(model.clone());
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

    // Byte offset of line 150's start in the buffer.
    let buf = model.borrow().to_string();
    let mut byte = 0usize;
    for _ in 0..150 {
        byte += buf[byte..].find('\n').unwrap() + 1;
    }
    handle.set_caret(byte);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let update = full_tree(&h);
    // Confirm the caret's run really is geometry-less (off-screen).
    let ids = run_ids(&update);
    assert!(
        node_of(&update, ids[150]).unwrap().bounds().is_none(),
        "caret line is off-screen"
    );

    let tree = accesskit_consumer::Tree::new(update, true);
    let node = find_editor(tree.state().root()).expect("editor accepted");
    let focus = node
        .text_selection_focus()
        .expect("off-screen caret still visible to consumer");
    assert_eq!(
        focus.to_line_index(),
        150,
        "off-screen caret reports its exact line"
    );
    assert_eq!(
        focus.to_global_usv_index(),
        buf[..byte].chars().count(),
        "off-screen caret reports its exact global index"
    );
}

/// Wheel-scrolling the view shifts every visible run's `bounds` up by the
/// scroll delta (x unchanged), and run ids stay stable across the republish.
/// RED if the run `bounds` y dropped its `- scroll_y` term.
#[test]
fn run_bounds_shift_up_with_scroll_y_after_wheel() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(200)));
    let mut h = harness_over(model);

    let before = full_tree(&h);
    let ids_before = run_ids(&before);
    let b0 = node_of(&before, ids_before[8])
        .unwrap()
        .bounds()
        .expect("line 8 visible before");

    // Scroll down two lines (~39px); line 8 stays visible (band ≈ 2..34).
    {
        let _ = h.dispatch_event(&scroll(2.0 * LH));
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let after = full_tree(&h);
    let ids_after = run_ids(&after);
    assert_eq!(
        ids_after, ids_before,
        "ids stable across a scroll republish"
    );
    let a0 = node_of(&after, ids_after[8])
        .unwrap()
        .bounds()
        .expect("line 8 still visible after");

    assert!(
        a0.y0 < b0.y0 - 1.0,
        "run bounds must move UP after scrolling down (before y0={}, after y0={})",
        b0.y0,
        a0.y0
    );
    let dy = b0.y0 - a0.y0;
    assert!(
        (25.0..=55.0).contains(&dy),
        "vertical shift ≈ the 2-line scroll delta (~39px), got {dy}"
    );
    assert!(
        (a0.x0 - b0.x0).abs() < 0.5,
        "a vertical scroll must not move x"
    );
}

/// The consumer resolves NON-DEGENERATE bounding boxes for a visible-band
/// range, but returns EMPTY for a whole-document range that spans off-screen
/// (geometry-less) runs — the exact AXBoundsForRange gate: the tree can
/// answer for what is on screen and declines the rest. RED if geometry were
/// (wrongly) published for off-screen runs (the doc-wide query would then
/// resolve non-empty).
#[test]
fn consumer_bounding_boxes_resolve_on_visible_band_only() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(200)));
    let h = harness_over(model);
    let update = full_tree(&h);
    let tree = accesskit_consumer::Tree::new(update, true);
    let node = find_editor(tree.state().root()).expect("editor accepted");

    // Whole-document range spans off-screen runs → the consumer cannot
    // compute boxes (a geometry-less run short-circuits it to empty).
    assert!(
        node.document_range().bounding_boxes().is_empty(),
        "doc-wide bounding boxes must be empty while off-screen runs lack geometry"
    );

    // A range inside the visible first line resolves to real pixels.
    let start = node.document_start();
    let mut end = start;
    for _ in 0..5 {
        end = end.forward_to_character_end();
    }
    let mut range = start.to_degenerate_range();
    range.set_end(end);
    let boxes = range.bounding_boxes();
    assert!(
        !boxes.is_empty(),
        "a visible-band range resolves to bounding boxes"
    );
    assert!(
        boxes.iter().all(|b| b.width() > 0.0 && b.height() > 0.0),
        "visible-band bounding boxes are non-degenerate"
    );
}
