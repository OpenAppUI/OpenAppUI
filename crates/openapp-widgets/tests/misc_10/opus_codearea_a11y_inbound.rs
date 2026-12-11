//! **CodeArea × A11y — `Action::SetTextSelection` INBOUND (seam #5 leg 3).**
//!
//! Covers the AT-driven selection path end-to-end:
//!   runtime.rs `SetTextSelection` arm  →  `ax_text_run_owner` reverse map
//!   →  `Arena::set_accessibility_text_selection` funnel  →
//!   `Widget::set_accessibility_text_selection` (code_area.rs) — plus the
//!   `impl Widget for Box<dyn Widget>` forwarding blanket (widget.rs:2193).
//!
//! The neighbour gate `code_area_a11y_shipgate.rs` pins the HAPPY path
//! (adapter-handle/router idiom, run-id resolution). THIS file hardens the
//! contract's dark corners: malformed AT requests must NEVER panic and must
//! change NOTHING, and the behavioural edges (character clamp, reverse/collapse
//! byte order, read-only navigation, scroll-into-view, republish) are PINNED to
//! the code's actual behaviour.
//!
//! House idioms honoured:
//!   * AT-thread channel = the `register_action_handler` + `AdapterHandle`
//!     (NoopBackend) idiom copied from the shipgate.
//!   * Run node ids live in the reserved `[1<<62, 1<<63)` band; the window
//!     root is `NodeId(0)`; overlay ids start at `1<<63`.
//!   * `accessibility_text()` emits a run node for EVERY line (geometry only
//!     for the visible band) — so the owner map addresses off-screen lines too.
//!
//! AP#18 load-bearing analysis is stated per-test (which product-code revert
//! REDs it). Tests marked `#[ignore = "BUG: …"]` expose real product defects;
//! the orchestrator owns the fix.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_widget::adapter_handle::{AdapterBackend, AdapterHandle};
use openapp_widget::{register_action_handler, ActionRequestRouter};
use openapp_widget::{AxTextPosition, Widget, WidgetApp};
use openapp_widgets::{code_area, code_area_shared, column};

const WIN: Size = Size {
    width: 900.0,
    height: 600.0,
};
/// Text-run node id band (mirrors `TEXT_RUN_NODE_ID_BASE`).
const RUN_LO: u64 = 1u64 << 62;
const RUN_HI: u64 = 1u64 << 63; // == OVERLAY_NODE_ID_BASE

// ─────────────────────────────────────────────────────────────────────
// Copied helpers (test files cannot import each other).
// ─────────────────────────────────────────────────────────────────────

/// A no-op AT backend — the outbound `update_if_active` is irrelevant to the
/// INBOUND action path we exercise here.
struct NoopBackend;
impl openapp_widget::AdapterBackendSeal for NoopBackend {}
impl AdapterBackend for NoopBackend {
    fn update_if_active(&self, _update: openapp_widget::AxTreeUpdate) {}
}

/// Records every `update_if_active` payload the runtime's step-10 publish
/// forwards — the republish observation point.
struct CapturingBackend {
    updates: Rc<RefCell<Vec<accesskit::TreeUpdate>>>,
}
impl openapp_widget::AdapterBackendSeal for CapturingBackend {}
impl AdapterBackend for CapturingBackend {
    fn update_if_active(&self, update: openapp_widget::AxTreeUpdate) {
        let update = update.into_accesskit();
        self.updates.borrow_mut().push(update);
    }
}

/// Install an AT-thread router + no-op adapter handle on MAIN; return the
/// router clone the test drives with `at_thread_send`.
fn install_at(h: &mut HeadlessHarness<WidgetApp>) -> Arc<ActionRequestRouter> {
    let router = Arc::new(register_action_handler(|_req| {}));
    let router_for_test = Arc::clone(&router);
    h.app_mut()
        .runtime_mut(WindowId::MAIN)
        .unwrap()
        .set_adapter_handle(AdapterHandle::new(Box::new(NoopBackend), router));
    router_for_test
}

/// A real full-tree publish (also (re)populates the run-owner reverse map).
fn full_tree(h: &HeadlessHarness<WidgetApp>) -> accesskit::TreeUpdate {
    h.app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .publish_full_ax_tree()
        .into_accesskit()
}

/// The (first) `MultilineTextInput` node's TextRun child ids, in line order.
fn editor_run_ids(update: &accesskit::TreeUpdate) -> Vec<accesskit::NodeId> {
    update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == accesskit::Role::MultilineTextInput)
        .expect("editor node present")
        .1
        .children()
        .iter()
        .copied()
        .filter(|id| id.0 >= RUN_LO && id.0 < RUN_HI)
        .collect()
}

/// Every editor's run-id vector, in tree-emission order.
fn all_editor_run_ids(update: &accesskit::TreeUpdate) -> Vec<Vec<accesskit::NodeId>> {
    update
        .nodes
        .iter()
        .filter(|(_, n)| n.role() == accesskit::Role::MultilineTextInput)
        .map(|(_, n)| {
            n.children()
                .iter()
                .copied()
                .filter(|id| id.0 >= RUN_LO && id.0 < RUN_HI)
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Look a node up by id in an update.
fn node_bounds(update: &accesskit::TreeUpdate, id: accesskit::NodeId) -> Option<accesskit::Rect> {
    update
        .nodes
        .iter()
        .find(|(nid, _)| *nid == id)
        .and_then(|(_, n)| n.bounds())
}

/// Build a `SetTextSelection` request. `data` present.
fn sel_req(
    target: accesskit::NodeId,
    anchor: (accesskit::NodeId, usize),
    focus: (accesskit::NodeId, usize),
) -> accesskit::ActionRequest {
    accesskit::ActionRequest {
        action: accesskit::Action::SetTextSelection,
        target_tree: accesskit::TreeId::ROOT,
        target_node: target,
        data: Some(accesskit::ActionData::SetTextSelection(
            accesskit::TextSelection {
                anchor: accesskit::TextPosition {
                    node: anchor.0,
                    character_index: anchor.1,
                },
                focus: accesskit::TextPosition {
                    node: focus.0,
                    character_index: focus.1,
                },
            },
        )),
    }
}

// ─────────────────────────────────────────────────────────────────────
// 1. Malformed: MISSING data payload → drop, no panic, no change.
// ─────────────────────────────────────────────────────────────────────

/// REDs if the runtime arm's `let Some(..) = req.data else { continue }` guard
/// is replaced by an `.unwrap()`/`.expect()` (→ panic on the empty payload).
#[test]
fn missing_data_payload_is_dropped_without_changing_selection() {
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
    let _ = full_tree(&h);
    let router = install_at(&mut h);

    handle.select(0..2); // known, valid selection to preserve
    router.at_thread_send(accesskit::ActionRequest {
        action: accesskit::Action::SetTextSelection,
        target_tree: accesskit::TreeId::ROOT,
        target_node: accesskit::NodeId(RUN_LO), // plausible run id, but…
        data: None,                             // …no payload → must drop
    });
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    }; // step-1a drains + routes (must NOT panic)

    assert_eq!(
        handle.selection(),
        Some(0..2),
        "a payload-less request must not touch the selection"
    );
    assert_eq!(handle.caret(), 2);
}

// ─────────────────────────────────────────────────────────────────────
// 2. Unresolved targets: NodeId(0) (window root) and an overlay-band id.
// ─────────────────────────────────────────────────────────────────────

/// The reverse owner map holds ONLY run ids; the synthesized window root and
/// overlay ids resolve to `None` → drop. REDs if the `owner.get(..) → else
/// { continue }` guard is removed (unwrap of a `None` owner → panic).
#[test]
fn window_root_and_overlay_ids_resolve_to_nothing_and_are_dropped() {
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
    let _ = full_tree(&h);
    let router = install_at(&mut h);

    handle.select(3..6);

    // NodeId(0): the synthesized window root — never a run.
    router.at_thread_send(sel_req(
        accesskit::NodeId(0),
        (accesskit::NodeId(0), 0),
        (accesskit::NodeId(0), 0),
    ));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        handle.selection(),
        Some(3..6),
        "window-root target must be dropped"
    );

    // Overlay-band id (== OVERLAY_NODE_ID_BASE): outside the run band.
    router.at_thread_send(sel_req(
        accesskit::NodeId(RUN_HI),
        (accesskit::NodeId(RUN_HI), 0),
        (accesskit::NodeId(RUN_HI + 7), 1),
    ));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        handle.selection(),
        Some(3..6),
        "overlay-band ids must be dropped"
    );
    assert_eq!(handle.caret(), 6);
}

// ─────────────────────────────────────────────────────────────────────
// 3. Stale run ids (from BEFORE a shrink) are pruned + then dropped.
// ─────────────────────────────────────────────────────────────────────

/// A run id minted for a line that later vanished (buffer shrank) is removed
/// from the owner map on the next publish (`attach_text_runs` drain →
/// `owner.remove`), so the AT's later reference to it resolves to `None`.
/// REDs (panics / mis-selects) only if BOTH the prune AND the widget-level
/// `run >= line_count` guard regress; the assert pins the observable
/// invariant: a stale reference never mutates the live selection.
#[test]
fn stale_run_id_after_shrink_is_dropped() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(
        (0..10)
            .map(|i| format!("row {i}"))
            .collect::<Vec<_>>()
            .join("\n"),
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
    let stale_ids = editor_run_ids(&before);
    assert_eq!(stale_ids.len(), 10, "10 line runs published");
    let stale_line8 = stale_ids[8];

    // Shrink to 2 lines and republish — prunes lines 2..10 from the owner map.
    handle.set_text("a\nb");
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let after = full_tree(&h);
    assert_eq!(
        editor_run_ids(&after).len(),
        2,
        "owner map + run children pruned to 2"
    );

    let router = install_at(&mut h);
    handle.select(0..1); // known selection to preserve
    router.at_thread_send(sel_req(stale_line8, (stale_line8, 0), (stale_line8, 0)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    assert_eq!(
        handle.selection(),
        Some(0..1),
        "a stale run id must not move the caret"
    );
    assert_eq!(
        handle.text(),
        "a\nb",
        "SetTextSelection never mutates the buffer"
    );
}

// ─────────────────────────────────────────────────────────────────────
// 4. Cross-widget anchor/focus (two CodeAreas in a column) → dropped.
// ─────────────────────────────────────────────────────────────────────

/// Anchor from editor A, focus from editor B: `aw != fw` → the whole request
/// is dropped. REDs if the runtime arm's `if aw != fw { continue }` guard is
/// removed — then A's selection is corrupted with B's run index.
/// Negative control: a within-A request in the same test DOES move A.
#[test]
fn cross_widget_anchor_and_focus_is_dropped() {
    let m_a = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from("aaa".to_string())); // 1 line
    let a = code_area_shared(m_a);
    let ha = a.handle();
    let m_b =
        openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from("bbb\nccc".to_string())); // 2 lines
    let b = code_area_shared(m_b);
    let hb = b.handle();

    let mut h = {
        let __w606_mount_app =
            WidgetApp::new_once(move || WidgetApp::root(column().child(a).child(b)));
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
    let update = full_tree(&h);
    let editors = all_editor_run_ids(&update);
    assert_eq!(
        editors.len(),
        2,
        "two CodeAreas publish two MultilineTextInput nodes"
    );
    // Distinguish by run count: A has 1 line, B has 2.
    let (runs_a, runs_b) = if editors[0].len() == 1 {
        (&editors[0], &editors[1])
    } else {
        (&editors[1], &editors[0])
    };
    assert_eq!(runs_a.len(), 1);
    assert_eq!(runs_b.len(), 2);

    let router = install_at(&mut h);
    ha.select(0..1);
    hb.select(0..1);

    // Cross-widget: anchor in A, focus in B.
    router.at_thread_send(sel_req(runs_a[0], (runs_a[0], 0), (runs_b[1], 1)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        ha.selection(),
        Some(0..1),
        "cross-widget request must not touch A"
    );
    assert_eq!(hb.selection(), Some(0..1), "…nor B");

    // Negative control: a within-A request DOES land (proves the channel is live).
    router.at_thread_send(sel_req(runs_a[0], (runs_a[0], 0), (runs_a[0], 3)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(ha.selection(), Some(0..3), "same-widget request lands");
    assert_eq!(hb.selection(), Some(0..1), "B stays put");
}

// ─────────────────────────────────────────────────────────────────────
// 5. character_index beyond the run → clamps to the run END. PIN.
// ─────────────────────────────────────────────────────────────────────

/// `byte_of` walks `character` grapheme boundaries but breaks at
/// `at >= text.len()` — where `text` is the line INCLUDING its trailing '\n'.
/// So an over-large index on a non-last line clamps to the NEXT line's start
/// (the newline is the run's final character), and on the last line to the
/// buffer end. REDs if the `if at >= text.len() { break }` clamp is removed
/// (panic on OOB boundary walk) or changed.
#[test]
fn character_index_beyond_run_clamps_to_run_end() {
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
    let run_ids = editor_run_ids(&full_tree(&h));
    let router = install_at(&mut h);

    // Line 0 = "one\n" (4 bytes incl. break). character 999 → clamp to byte 4
    // (= start of line 1), the run end INCLUDING the newline.
    router.at_thread_send(sel_req(run_ids[0], (run_ids[0], 999), (run_ids[0], 999)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        handle.caret(),
        4,
        "over-run index on a non-last line clamps to next-line start"
    );
    assert_eq!(handle.selection(), None, "collapsed → bare caret");

    // Line 2 = "three" (5 bytes, no break, starts at byte 8). 999 → byte 13.
    router.at_thread_send(sel_req(run_ids[2], (run_ids[2], 999), (run_ids[2], 999)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        handle.caret(),
        13,
        "over-run index on the last line clamps to buffer end"
    );
}

// ─────────────────────────────────────────────────────────────────────
// 6. collapse / expand / reverse — byte order PIN.
// ─────────────────────────────────────────────────────────────────────

/// Pins the three shapes the AT can send:
///   * expand: anchor<focus → normalized anchor..focus, caret at focus.
///   * reverse: anchor>focus (focus FIRST) → SAME normalized range, but the
///     caret lands at the LOWER byte (the focus), anchor at the higher.
///   * collapse: anchor==focus → selection cleared, caret at that byte.
/// REDs if `set_accessibility_text_selection` stops distinguishing
/// anchor/focus (e.g. it always min/maxes both into the anchor).
#[test]
fn selection_expand_reverse_collapse_byte_order() {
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
    let r = editor_run_ids(&full_tree(&h));
    let router = install_at(&mut h);

    // Expand: anchor line0 char1 (byte1) → focus line1 char2 (byte6).
    router.at_thread_send(sel_req(r[0], (r[0], 1), (r[1], 2)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        handle.selection(),
        Some(1..6),
        "forward selection normalizes to 1..6"
    );
    assert_eq!(handle.caret(), 6, "caret at the focus (higher) byte");

    // Reverse: anchor line1 char2 (byte6) → focus line0 char1 (byte1).
    router.at_thread_send(sel_req(r[1], (r[1], 2), (r[0], 1)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        handle.selection(),
        Some(1..6),
        "backwards selection: SAME normalized range"
    );
    assert_eq!(
        handle.caret(),
        1,
        "…but the caret lands at the focus (LOWER) byte"
    );

    // Collapse: anchor == focus at line2 char0 (byte8).
    router.at_thread_send(sel_req(r[2], (r[2], 0), (r[2], 0)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        handle.selection(),
        None,
        "collapsed AT selection clears the anchor"
    );
    assert_eq!(handle.caret(), 8, "caret at line-2 start (byte 8)");
}

// ─────────────────────────────────────────────────────────────────────
// 7. read_only(true): SetTextSelection STILL navigates (it is not a mutation).
// ─────────────────────────────────────────────────────────────────────

/// A read-only editor rejects EDITS but must still honour AT-driven caret /
/// selection moves — 508 §502.3.11-13 selection is navigation. REDs if a
/// `if self.read_only { return }` guard is ever added to
/// `set_accessibility_text_selection`. Negative control: a real keystroke is
/// blocked (proves read_only is genuinely active).
#[test]
fn read_only_editor_still_accepts_at_selection() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(
        "one\ntwo\nthree".to_string(),
    ));
    let area = code_area_shared(model).read_only(true);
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
    let r = editor_run_ids(&full_tree(&h));
    let router = install_at(&mut h);

    // Negative control: a keystroke into the (focused) read-only editor is a no-op.
    h.click_at(Point::new(60.0, 30.0));
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "X".into() }.build(),
        );
        h.tick()
    };
    assert_eq!(
        handle.text(),
        "one\ntwo\nthree",
        "read_only must block real edits"
    );

    // AT selection: anchor line0 char1 (byte1) → focus line1 char2 (byte6).
    router.at_thread_send(sel_req(r[0], (r[0], 1), (r[1], 2)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        handle.selection(),
        Some(1..6),
        "read_only does NOT block AT navigation"
    );
    assert_eq!(handle.caret(), 6);
    assert_eq!(
        handle.text(),
        "one\ntwo\nthree",
        "…and navigation never mutates the buffer"
    );
}

// ─────────────────────────────────────────────────────────────────────
// 8. scroll_caret_into_view fires: an off-screen target scrolls into view.
// ─────────────────────────────────────────────────────────────────────

/// The owner map addresses off-screen lines (run nodes are emitted for every
/// line), so the AT can select a line below the fold. The widget's
/// `scroll_caret_into_view()` then brings it on-screen — observed via the
/// bounds FLIP: the target run gains bounds, line 0 loses them.
/// REDs if `self.scroll_caret_into_view()` is dropped from
/// `set_accessibility_text_selection` (target stays boundless / off-screen).
#[test]
fn offscreen_at_selection_scrolls_the_target_into_view() {
    let text = (0..60)
        .map(|i| format!("line {i} of the demo buffer"))
        .collect::<Vec<_>>()
        .join("\n");
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(text));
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

    let before = full_tree(&h);
    let r = editor_run_ids(&before);
    assert_eq!(
        r.len(),
        60,
        "one run node per line (visible AND off-screen)"
    );
    // Sanity: initially line 0 is visible, line 55 is not.
    assert!(
        node_bounds(&before, r[0]).is_some(),
        "line 0 visible at scroll top"
    );
    assert!(
        node_bounds(&before, r[55]).is_none(),
        "line 55 is below the fold — no geometry"
    );

    let router = install_at(&mut h);
    // Collapsed selection on line 55 (off-screen).
    router.at_thread_send(sel_req(r[55], (r[55], 0), (r[55], 0)));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let after = full_tree(&h);
    assert!(
        node_bounds(&after, r[55]).is_some(),
        "the off-screen target was scrolled into view (now carries geometry)"
    );
    assert!(
        node_bounds(&after, r[0]).is_none(),
        "line 0 scrolled OUT — the viewport actually moved (not merely grew)"
    );
}

// ─────────────────────────────────────────────────────────────────────
// 9. The AX REPUBLISH after the action carries the new selection.
// ─────────────────────────────────────────────────────────────────────

/// The arm sets `ax_dirty_set.insert(aw)` (when published), so the tick's
/// step-10 incremental publish re-emits the editor node with the fresh
/// `text_selection`. Observed by capturing the adapter's `update_if_active`
/// payload. REDs if the arm's `ax_dirty_set.insert(aw)` is removed (the
/// republish never carries the change → editor node absent / stale).
#[test]
fn ax_republish_after_action_carries_new_selection() {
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
    // Focus the editor so the incremental publisher records it in
    // `ax_published_nodes` — the `has_published_ax(aw)` gate the arm's
    // `ax_dirty_set.insert` depends on. (The scaffold-shipgate idiom.)
    h.click_at(Point::new(60.0, 10.0));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let r = editor_run_ids(&full_tree(&h));

    // Capturing adapter — records every step-10 publish forwarded to the OS.
    let captured = Rc::new(RefCell::new(Vec::new()));
    let router = Arc::new(register_action_handler(|_req| {}));
    let router_for_test = Arc::clone(&router);
    h.app_mut()
        .runtime_mut(WindowId::MAIN)
        .unwrap()
        .set_adapter_handle(AdapterHandle::new(
            Box::new(CapturingBackend {
                updates: captured.clone(),
            }),
            router,
        ));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    }; // establish "published" state + flush baseline dirt
    captured.borrow_mut().clear();

    // AT selects bytes 1..6.
    router_for_test.at_thread_send(sel_req(r[0], (r[0], 1), (r[1], 2)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    }; // routes the action AND runs step-10 publish → capture

    assert_eq!(
        handle.selection(),
        Some(1..6),
        "end-to-end: the selection landed"
    );

    // The captured republish must carry the editor node with the new selection.
    let updates = captured.borrow();
    let sel = updates
        .iter()
        .rev()
        .find_map(|u| {
            u.nodes
                .iter()
                .find(|(_, n)| n.role() == accesskit::Role::MultilineTextInput)
                .and_then(|(_, n)| n.text_selection())
        })
        .expect("republish re-emitted the editor node with a text_selection");
    assert_eq!(
        sel.anchor.node, r[0],
        "republished anchor references line-0 run"
    );
    assert_eq!(sel.anchor.character_index, 1);
    assert_eq!(
        sel.focus.node, r[1],
        "republished focus references line-1 run"
    );
    assert_eq!(sel.focus.character_index, 2);
}

// ─────────────────────────────────────────────────────────────────────
// 10. The `Box<dyn Widget>` forwarding blanket (widget.rs:2193).
// ─────────────────────────────────────────────────────────────────────

/// The arena dyn-dispatches through `impl Widget for Box<dyn Widget>`. This
/// drives that blanket directly: a boxed CodeArea must forward
/// `set_accessibility_text_selection` to the inner widget verbatim. REDs if
/// the blanket forwards incorrectly (e.g. swaps anchor/focus) or reverts to
/// the trait default no-op (→ selection stays None).
#[test]
fn box_dyn_widget_forwarding_blanket_forwards_set_selection() {
    let area = code_area(openapp_text::GapBuffer::from("one\ntwo\nthree".to_string()));
    let handle = area.handle();
    let boxed: Box<dyn Widget> = Box::new(area);

    // anchor line0 char1 (byte1), focus line1 char2 (byte6).
    // Drive the published AT route.
    let mut ax_fixture = openapp_widgets_testkit::AxFixture::new(boxed);
    ax_fixture.selection(AxTextPosition::new(0, 1), AxTextPosition::new(1, 2));
    assert_eq!(
        handle.selection(),
        Some(1..6),
        "the blanket forwards to the inner widget"
    );
    assert_eq!(
        handle.caret(),
        6,
        "focus endpoint becomes the caret through the blanket"
    );
}

// ─────────────────────────────────────────────────────────────────────
// 11. Widget-level guard: a run index past line_count is a no-op (no panic).
// ─────────────────────────────────────────────────────────────────────

/// The direct trait path bypasses the runtime's owner-map filter, so the
/// widget's OWN `if pos.run >= count { return None }` guard is the last line of
/// defence. REDs (panics via `line_range(5)` OOB) if that guard is removed.
#[test]
fn direct_call_with_run_index_past_line_count_is_a_noop() {
    let area = code_area(openapp_text::GapBuffer::from("one\ntwo".to_string())); // 2 lines
    let handle = area.handle();
    handle.select(0..1); // known selection to preserve

    // Drive the published AT route.
    let mut ax_fixture = openapp_widgets_testkit::AxFixture::new(area);
    ax_fixture.selection(
        AxTextPosition::new(5, 0), // no such line
        AxTextPosition::new(5, 0),
    );
    assert_eq!(
        handle.selection(),
        Some(0..1),
        "an out-of-range run must be a no-op"
    );
    assert_eq!(handle.caret(), 1);
}

// ─────────────────────────────────────────────────────────────────────
// 12. Mixed valid/invalid endpoints: one unresolved endpoint drops the whole
//     request (partial application would corrupt the selection).
// ─────────────────────────────────────────────────────────────────────

/// If ONE endpoint resolves and the other does not (a stale/garbage id), the
/// runtime's `(Some, Some)` let-else drops the request wholesale — never a
/// half-applied selection. REDs if the arm applies whichever endpoint
/// resolved. Negative control: the fully-valid twin request lands.
#[test]
fn one_unresolved_endpoint_drops_the_whole_request() {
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
    let r = editor_run_ids(&full_tree(&h));
    let router = install_at(&mut h);

    handle.select(2..3);
    // Valid anchor, garbage focus (an id in no owner map).
    router.at_thread_send(sel_req(r[0], (r[0], 1), (accesskit::NodeId(0), 2)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        handle.selection(),
        Some(2..3),
        "a half-resolved request must be dropped whole"
    );

    // Negative control: both endpoints valid → lands.
    router.at_thread_send(sel_req(r[0], (r[0], 1), (r[1], 2)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(handle.selection(), Some(1..6), "the fully-valid twin lands");
}
