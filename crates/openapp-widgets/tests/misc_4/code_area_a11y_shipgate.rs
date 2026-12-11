//! **CodeArea × A11y (seam #5, focus-mode tier) ship-gate.**
//!
//! Pins the `AccessibilityNode` CodeArea publishes: the net-new
//! `AxRole::MultilineTextField` role (forced into `openapp-a11y` by this
//! seam — `TextField` maps to the single-line `accesskit::Role::TextInput`,
//! which announces an editor as a one-line field), the buffer as `value`,
//! the optional builder name, and — unlike TextArea's P3.7.6 opt-in shape —
//! UNCONDITIONAL publication (an editable surface absent from the AX tree
//! is never the right default).
//!
//! The `AxRole → accesskit::Role` mapping itself is pinned in
//! `openapp-a11y`'s exhaustive-table gates (ROLE_TABLE row
//! `MultilineTextField → MultilineTextInput`); this gate covers the widget
//! side of the contract.
//!
//! AP#18 load-bearing analysis:
//! - Revert `Widget::accessibility()` to the trait default (`None`) → the
//!   unconditional-publication assert panics.
//! - Swap the role back to `AxRole::TextField` → the role assert panics.
//! - Drop `refresh_doc()` from the override → the handle-mutation test
//!   fails (the published value reflects the pre-edit snapshot).

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_widget::{AxRole, Widget, WidgetApp};
use openapp_widgets::Accessible as _;

const WIN2: Size = Size {
    width: 900.0,
    height: 600.0,
};

#[test]
fn code_area_publishes_multiline_text_field_role_value_and_name() {
    crate::common::on_main(|| {
        let area = openapp_widgets::code_area(openapp_text::GapBuffer::from(
            "fn main() {}\nprintln!();".to_string(),
        ))
        .accessibility_label("Source editor");
        let node = crate::common::published_root_node(|| area)
            .expect("CodeArea publishes unconditionally");
        assert_eq!(
            node.role,
            AxRole::MultilineTextField,
            "CodeArea must publish the multiline role, not the single-line TextField"
        );
        assert_eq!(node.name.as_deref(), Some("Source editor"));
        assert_eq!(
            node.value.as_deref(),
            Some("fn main() {}\nprintln!();"),
            "the buffer is the published value (focus-mode contract)"
        );
    });
}

#[test]
fn code_area_publishes_without_builder_opt_in_and_without_name() {
    // Unlike TextArea (P3.7.6 opt-in via `.accessibility(role, name)`),
    // CodeArea is in the AX tree from construction.
    let area = openapp_widgets::code_area(openapp_text::GapBuffer::from("x".to_string()));
    let node = Widget::accessibility(&area)
        .expect("no builder call needed — publication is unconditional");
    assert_eq!(node.role, AxRole::MultilineTextField);
    assert_eq!(node.name, None, "no name unless the builder provides one");
    assert_eq!(node.value.as_deref(), Some("x"));
}

#[test]
fn published_value_follows_handle_mutations() {
    // The override refreshes the doc snapshot first: the publish engine
    // calls accessibility() outside dispatch/paint, so a handle-mutated
    // model must be re-snapshotted, not served stale.
    let model =
        openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from("before".to_string()));
    let area = openapp_widgets::code_area_shared(model.clone());
    let handle = area.handle();
    assert_eq!(
        Widget::accessibility(&area).unwrap().value.as_deref(),
        Some("before")
    );
    assert!(handle.replace(0..6, "after").is_ok());
    assert_eq!(
        Widget::accessibility(&area).unwrap().value.as_deref(),
        Some("after"),
        "a handle edit must be visible in the next published node"
    );
}

// ─────────────────────────────────────────────────────────────────────
// Seam #5 leg 2 — browse-mode text semantics (TextRun children +
// text_selection). Widget-level asserts on `accessibility_text()`, then
// REAL-publish asserts on the TreeUpdate the runtime emits.
// ─────────────────────────────────────────────────────────────────────

#[test]
fn accessibility_text_runs_carry_lines_with_breaks_and_grapheme_lengths() {
    // "a—b" exercises a multibyte char (em-dash, 3 bytes) inside a line.
    let area = openapp_widgets::code_area(openapp_text::GapBuffer::from("a—b\nsecond".to_string()));
    let content = Widget::accessibility_text(&area).expect("CodeArea publishes text semantics");
    assert_eq!(content.runs.len(), 2);
    assert_eq!(
        content.runs[0].text, "a—b\n",
        "run text includes the hard break"
    );
    assert_eq!(
        content.runs[0].character_lengths,
        vec![1, 3, 1, 1],
        "per-character UTF-8 byte lengths; the break is ONE character"
    );
    assert_eq!(content.runs[1].text, "second", "last line has no break");
    assert_eq!(content.runs[1].character_lengths, vec![1; 6]);
    for run in &content.runs {
        assert_eq!(
            run.character_lengths
                .iter()
                .map(|&l| l as usize)
                .sum::<usize>(),
            run.text.len(),
            "character_lengths must sum to the run's byte length"
        );
    }
}

#[test]
fn accessibility_text_selection_maps_caret_and_anchor_to_run_positions() {
    let model =
        openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from("ab\ncdef".to_string()));
    let area = openapp_widgets::code_area_shared(model);
    let handle = area.handle();
    // Caret collapsed at line 1, after "cd" (byte 5 = 3 + 2).
    handle.set_caret(5);
    let content = Widget::accessibility_text(&area).unwrap();
    let (anchor, focus) = content.selection.expect("caret reported");
    assert_eq!((focus.run, focus.character), (1, 2));
    assert_eq!(
        (anchor.run, anchor.character),
        (1, 2),
        "collapsed: anchor == focus"
    );
    // Active selection spanning the break: bytes 1..4 ("b\nc").
    handle.select(1..4);
    let content = Widget::accessibility_text(&area).unwrap();
    let (anchor, focus) = content.selection.expect("selection reported");
    assert_eq!(
        (anchor.run, anchor.character),
        (0, 1),
        "anchor before 'b' on line 0"
    );
    assert_eq!(
        (focus.run, focus.character),
        (1, 1),
        "focus after 'c' on line 1"
    );
}

/// The REAL publish: a full-tree TreeUpdate must contain the CodeArea's
/// MultilineTextInput node with one `Role::TextRun` child per line (in its
/// children list AND present as nodes with the right value), plus a
/// `text_selection` referencing the caret's run.
#[test]
fn full_tree_publish_expands_text_runs_and_selection() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(
        "one\ntwo\nthree".to_string(),
    ));
    let area = openapp_widgets::code_area_shared(model);
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN2;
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
    handle.set_caret(4); // line 1, character 0
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let update = h
        .app()
        .runtime(openapp_platform::WindowId::MAIN)
        .expect("MAIN runtime")
        .publish_full_ax_tree()
        .into_accesskit();

    let parent = update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == accesskit::Role::MultilineTextInput)
        .expect("CodeArea publishes a MultilineTextInput node");
    let run_ids: Vec<accesskit::NodeId> = parent
        .1
        .children()
        .iter()
        .copied()
        .filter(|id| id.0 >= (1u64 << 62) && id.0 < (1u64 << 63))
        .collect();
    assert_eq!(
        run_ids.len(),
        3,
        "one TextRun child per line, in the reserved id range"
    );

    let run_node = |id: accesskit::NodeId| {
        update
            .nodes
            .iter()
            .find(|(nid, _)| *nid == id)
            .unwrap_or_else(|| panic!("run node {id:?} present in the update"))
    };
    assert_eq!(run_node(run_ids[0]).1.role(), accesskit::Role::TextRun);
    assert_eq!(run_node(run_ids[0]).1.value(), Some("one\n"));
    assert_eq!(run_node(run_ids[2]).1.value(), Some("three"));

    let sel = parent
        .1
        .text_selection()
        .expect("caret published as text_selection");
    assert_eq!(
        sel.focus.node, run_ids[1],
        "focus references line 1's run node"
    );
    assert_eq!(sel.focus.character_index, 0);
}

/// Typing freshness: the seam-#4 hot path raises NO paint-subscribed
/// signal, so this pins the drain→ax_dirty wiring — after a keystroke the
/// INCREMENTAL publish must re-emit the CodeArea node with the new text.
#[test]
fn incremental_publish_after_typing_carries_fresh_runs() {
    let model =
        openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from("abc".to_string()));
    let area = openapp_widgets::code_area_shared(model);
    // G75: this gate drives the TICK's step-10 INCREMENTAL publish (populating
    // `ax_published_nodes` across warmup so the post-keystroke incremental
    // emission re-emits the editor). State that demand explicitly — the
    // harness default is now `Inactive` (VoiceOver-off production parity), under
    // which step-10 builds nothing.
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN2;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    }
    .with_ax_demand(openapp_platform::HeadlessAxDemand::Incremental);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h.click_at(openapp_geo::Point::new(60.0, 10.0));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    // Drain the mount/click dirt so the next publish isolates the keystroke.
    let _ = h
        .app_mut()
        .runtime_mut(openapp_platform::WindowId::MAIN)
        .unwrap()
        .publish_ax()
        .into_accesskit();

    // Dispatch WITHOUT ticking: a tick's internal frame step would run
    // step-10 publish itself and drain the very ax-dirt this gate pins.
    // The damage drains run at end-of-dispatch, so the dirt is set here.
    h.dispatch_event(&openapp_platform::input_recipe::TextInput { text: "Z".into() }.build());
    let update = h
        .app_mut()
        .runtime_mut(openapp_platform::WindowId::MAIN)
        .unwrap()
        .publish_ax()
        .into_accesskit();
    let parent = update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == accesskit::Role::MultilineTextInput)
        .expect("keystroke with no signal write must still AX-dirty the editor (drain wiring)");
    let run_id = parent.1.children()[0];
    let run = update
        .nodes
        .iter()
        .find(|(nid, _)| *nid == run_id)
        .expect("fresh run emitted");
    assert_eq!(
        run.1.value(),
        Some("abcZ"),
        "the published run carries the post-edit text"
    );
}

/// CONSUMER ACCEPTANCE — the assert that distinguishes "one AX element,
/// text engine live" (correct: the macOS adapter's `common_filter`
/// excludes `Role::TextRun` children from the ELEMENT tree by design —
/// native text areas are ONE element, with line access via the
/// parameterized text attributes) from "one AX element, flat value blob"
/// (broken: `supports_text_ranges()` false, VoiceOver reads the whole
/// buffer in one gulp). Feeds the REAL full-tree publish into
/// `accesskit_consumer` and drives its text engine.
#[test]
fn consumer_accepts_published_tree_and_exposes_text_ranges() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(
        "one\ntwo\nthree".to_string(),
    ));
    let area = openapp_widgets::code_area_shared(model);
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN2;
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
    handle.set_caret(4); // line 1, character 0
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let update = h
        .app()
        .runtime(openapp_platform::WindowId::MAIN)
        .expect("MAIN runtime")
        .publish_full_ax_tree()
        .into_accesskit();
    let tree = accesskit_consumer::Tree::new(update, true);
    // Role-based walk (the consumer's multi-tree NodeId is not the
    // accesskit wire id): find the editor under the synthesized window
    // root.
    fn find_editor<'a>(n: accesskit_consumer::Node<'a>) -> Option<accesskit_consumer::Node<'a>> {
        if n.role() == accesskit::Role::MultilineTextInput {
            return Some(n);
        }
        n.children().find_map(find_editor)
    }
    let node = find_editor(tree.state().root()).expect("editor node accepted by the consumer");
    assert!(
        node.supports_text_ranges(),
        "the consumer's text engine must accept the published run structure \
         — this is the gate for EVERY macOS AX* text attribute"
    );
    assert_eq!(
        node.document_range().text(),
        "one\ntwo\nthree",
        "document text reassembled from the runs (AXStringForRange source)"
    );
    let sel = node
        .text_selection_focus()
        .expect("caret visible to the consumer");
    assert_eq!(
        sel.to_line_index(),
        1,
        "caret reports line 1 (AXInsertionPointLineNumber source)"
    );
}

// ─────────────────────────────────────────────────────────────────────
// Compliance legs: run geometry (AXBoundsForRange source) + AT-driven
// selection (Action::SetTextSelection inbound).
// ─────────────────────────────────────────────────────────────────────

/// Geometry: visible runs carry bounds + character_positions/widths, and
/// the CONSUMER can compute non-empty bounding boxes for a text range —
/// the exact query AXBoundsForRange / magnifier caret-tracking makes.
#[test]
fn visible_runs_carry_geometry_and_bounding_boxes_resolve() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(
        "one\ntwo\nthree".to_string(),
    ));
    let area = openapp_widgets::code_area_shared(model);
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN2;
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

    let update = h
        .app()
        .runtime(openapp_platform::WindowId::MAIN)
        .expect("MAIN runtime")
        .publish_full_ax_tree()
        .into_accesskit();

    // TreeUpdate-level: every visible run carries the geometry triple.
    for (_, n) in update
        .nodes
        .iter()
        .filter(|(_, n)| n.role() == accesskit::Role::TextRun)
    {
        assert!(n.bounds().is_some(), "visible run must carry bounds");
        assert_eq!(
            n.character_positions().map(|p| p.len()),
            Some(n.character_lengths().len()),
            "positions parallel character_lengths"
        );
        assert_eq!(
            n.character_widths().map(|w| w.len()),
            Some(n.character_lengths().len()),
            "widths parallel character_lengths"
        );
    }

    // Consumer-level: the whole-document range resolves to real pixels.
    let tree = accesskit_consumer::Tree::new(update, true);
    fn find_editor<'a>(n: accesskit_consumer::Node<'a>) -> Option<accesskit_consumer::Node<'a>> {
        if n.role() == accesskit::Role::MultilineTextInput {
            return Some(n);
        }
        n.children().find_map(find_editor)
    }
    let node = find_editor(tree.state().root()).expect("editor accepted");
    let boxes = node.document_range().bounding_boxes();
    assert_eq!(boxes.len(), 3, "one bounding box per visible line run");
    assert!(
        boxes.iter().all(|b| b.width() > 0.0 && b.height() > 0.0),
        "bounding boxes must be non-degenerate"
    );
}

/// Inbound: an AT-thread Action::SetTextSelection routes through the
/// step-1a drain, resolves run NodeIds via the reverse owner map, and
/// lands as the widget's anchor/caret (508 §502.3.11-13 — the AT can
/// MODIFY the selection).
#[test]
fn at_driven_set_text_selection_updates_the_widget_selection() {
    use openapp_widget::adapter_handle::{AdapterBackend, AdapterHandle};
    use openapp_widget::register_action_handler;
    use std::sync::Arc;

    struct NoopBackend;
    impl openapp_widget::AdapterBackendSeal for NoopBackend {}
    impl AdapterBackend for NoopBackend {
        fn update_if_active(&self, _update: openapp_widget::AxTreeUpdate) {}
    }

    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(
        "one\ntwo\nthree".to_string(),
    ));
    let area = openapp_widgets::code_area_shared(model);
    let handle = area.handle();
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN2;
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

    // Grab the stable run ids from a real publish.
    let update = h
        .app()
        .runtime(openapp_platform::WindowId::MAIN)
        .unwrap()
        .publish_full_ax_tree()
        .into_accesskit();
    let run_ids: Vec<accesskit::NodeId> = update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == accesskit::Role::MultilineTextInput)
        .expect("editor node")
        .1
        .children()
        .iter()
        .copied()
        .filter(|id| id.0 >= (1u64 << 62) && id.0 < (1u64 << 63))
        .collect();
    assert_eq!(run_ids.len(), 3);

    // AT-thread channel: install an adapter handle whose router the test
    // also holds (the seam_p4_11 idiom).
    let router = Arc::new(register_action_handler(|_req| {}));
    let router_for_test = Arc::clone(&router);
    h.app_mut()
        .runtime_mut(openapp_platform::WindowId::MAIN)
        .unwrap()
        .set_adapter_handle(AdapterHandle::new(Box::new(NoopBackend), router));

    // "Select from line 0 char 1 to line 1 char 2" — bytes 1..6.
    router_for_test.at_thread_send(accesskit::ActionRequest {
        action: accesskit::Action::SetTextSelection,
        target_tree: accesskit::TreeId::ROOT,
        target_node: run_ids[0],
        data: Some(accesskit::ActionData::SetTextSelection(
            accesskit::TextSelection {
                anchor: accesskit::TextPosition {
                    node: run_ids[0],
                    character_index: 1,
                },
                focus: accesskit::TextPosition {
                    node: run_ids[1],
                    character_index: 2,
                },
            },
        )),
    });
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    }; // step-1a drains + routes

    assert_eq!(
        handle.selection(),
        Some(1..6),
        "the AT-driven selection must land as the widget's anchor..caret"
    );
    assert_eq!(handle.caret(), 6, "focus endpoint becomes the caret");

    // Collapse via the same channel: anchor == focus → caret only.
    router_for_test.at_thread_send(accesskit::ActionRequest {
        action: accesskit::Action::SetTextSelection,
        target_tree: accesskit::TreeId::ROOT,
        target_node: run_ids[2],
        data: Some(accesskit::ActionData::SetTextSelection(
            accesskit::TextSelection {
                anchor: accesskit::TextPosition {
                    node: run_ids[2],
                    character_index: 0,
                },
                focus: accesskit::TextPosition {
                    node: run_ids[2],
                    character_index: 0,
                },
            },
        )),
    });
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
    assert_eq!(handle.caret(), 8, "caret at line 2 start (byte 8)");
}
#[test]
fn direct_dispatch_probe() {
    use openapp_widget::AxTextPosition;
    let area =
        openapp_widgets::code_area(openapp_text::GapBuffer::from("one\ntwo\nthree".to_string()));
    let handle = area.handle();
    // Drive the published AT route.
    let mut ax_fixture = openapp_widgets_testkit::AxFixture::new(area);
    ax_fixture.selection(AxTextPosition::new(0, 1), AxTextPosition::new(1, 2));
    assert_eq!(
        handle.selection(),
        Some(1..6),
        "direct trait call must land"
    );
}
