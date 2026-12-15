//! F6c original owner witness; no future bookmark API imports.
use syn::{GenericArgument, Item, PathArguments, Type};
fn unconditional(attrs: &[syn::Attribute]) -> bool {
    !attrs
        .iter()
        .any(|attr| attr.path().is_ident("cfg") || attr.path().is_ident("cfg_attr"))
}
fn field_type<'a>(file: &'a syn::File, owner: &str, field: &str) -> Option<&'a Type> {
    file.items.iter().find_map(|item| match item {
        Item::Struct(item) if item.ident == owner && unconditional(&item.attrs) => item
            .fields
            .iter()
            .find(|candidate| {
                candidate.ident.as_ref().is_some_and(|name| name == field)
                    && unconditional(&candidate.attrs)
            })
            .map(|field| &field.ty),
        _ => None,
    })
}
fn constructor(ty: &Type, name: &str, arguments: &[&str]) -> bool {
    let Type::Path(path) = ty else {
        return false;
    };
    let Some(last) = path.path.segments.last() else {
        return false;
    };
    if path.qself.is_some() || last.ident != name {
        return false;
    }
    if arguments.is_empty() {
        return matches!(last.arguments, PathArguments::None);
    }
    let PathArguments::AngleBracketed(actual) = &last.arguments else {
        return false;
    };
    actual.args.len() == arguments.len() && actual.args.iter().zip(arguments).all(|(actual, name)| {
        matches!(actual, GenericArgument::Type(actual) if constructor(actual, name, &[]))
    })
}
fn native_name_owner(root: &str, anchors: &str) -> bool {
    let root = syn::parse_file(root).expect("root syntax");
    let anchors = syn::parse_file(anchors).expect("anchor syntax");
    field_type(&root, "RichDocModel", "anchors")
        .is_some_and(|ty| constructor(ty, "AnchorStore", &[]))
        && field_type(&anchors, "AnchorStore", "entries")
            .is_some_and(|ty| constructor(ty, "BTreeMap", &["AnchorId", "AnchorRecord"]))
        && field_type(&anchors, "AnchorRecord", "bookmark_name")
            .is_some_and(|ty| constructor(ty, "Option", &["String"]))
}
#[test]
fn canonical_bookmark_name_lives_in_actual_native_anchor_record() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../openapp-text/src");
    let model = std::fs::read_to_string(root.join("rich_doc.rs")).unwrap();
    let anchors = std::fs::read_to_string(root.join("rich_doc/anchors.rs")).unwrap();
    assert!(
        native_name_owner(&model, &anchors),
        "F6c: canonical bookmark name must be value-owned by the actual native anchor record"
    );
}
#[test]
fn owner_detector_rejects_disconnected_conditional_shared_and_literal_placebos() {
    let root = "struct RichDocModel { anchors: AnchorStore }";
    let entries = "struct AnchorStore { entries: BTreeMap<AnchorId, AnchorRecord> }";
    let record = "struct AnchorRecord { bookmark_name: Option<String> }";
    assert!(native_name_owner(root, &format!("{entries} {record}")));
    for fake_root in [
        "struct Other { anchors: AnchorStore }",
        "#[cfg(test)] struct RichDocModel { anchors: AnchorStore }",
        "struct RichDocModel { anchors: Rc<AnchorStore> }",
        "struct RichDocModel { #[cfg(test)] anchors: AnchorStore }",
        "struct RichDocModel { anchors: &AnchorStore }",
        "// struct RichDocModel { anchors: AnchorStore }\n",
    ] {
        assert!(
            !native_name_owner(fake_root, &format!("{entries} {record}")),
            "root placebo {fake_root}"
        );
    }
    for fake_record in [
        "struct Other { bookmark_name: Option<String> }",
        "#[cfg(test)] struct AnchorRecord { bookmark_name: Option<String> }",
        "struct AnchorRecord { #[cfg(test)] bookmark_name: Option<String> }",
        "struct AnchorRecord { bookmark_name: Rc<String> }",
        "struct AnchorRecord { bookmark_name: Option<&str> }",
        "const DECOY: &str = \"struct AnchorRecord { bookmark_name: Option<String> }\";",
        "fn helper() { struct AnchorRecord { bookmark_name: Option<String> } }",
    ] {
        assert!(
            !native_name_owner(root, &format!("{entries} {fake_record}")),
            "record placebo {fake_record}"
        );
    }
    assert!(!native_name_owner(
        root,
        &format!("struct AnchorStore {{ entries: Rc<AnchorRecord> }} {record}")
    ));
    assert!(!native_name_owner(
        root,
        &format!("struct AnchorStore {{ entries: BTreeMap<AnchorId, Other> }} {record}")
    ));
}

// Proposed-API acceptance preparation ONLY; append after original RED and API review.
use openapp_model::CellAddr;

use openapp_text::{
    Affinity, AnchorError, AnchorGravity, AnchorState, BookmarkError, BytePos, CellCaret,
    DocAddress, DocCaret, DocSelection, DocTransactionError, ReferenceError, ResolvedDocAddress,
    RichDocModel, RichStyle, SharedRichDocModel, StyledParagraphCell,
};
fn at(block: usize, byte: usize) -> DocCaret {
    DocCaret {
        block,
        pos: BytePos(byte),
    }
}
fn body(doc: &RichDocModel, block: usize, byte: usize) -> DocAddress {
    doc.address_of(ResolvedDocAddress::Document {
        caret: at(block, byte),
        affinity: Affinity::Upstream,
    })
    .unwrap()
}
fn cell(doc: &RichDocModel, row: u32, byte: usize) -> DocAddress {
    doc.address_of(ResolvedDocAddress::Cell {
        caret: CellCaret::new(1, row, 0, BytePos(byte)),
        affinity: Affinity::Upstream,
    })
    .unwrap()
}
fn seeded() -> RichDocModel {
    let mut doc = RichDocModel::new();
    doc.insert_text(at(0, 0), "aé🙂z");
    doc
}
fn table() -> RichDocModel {
    let mut doc = seeded();
    doc.push_table(2, 1);
    for row in 0..2 {
        assert!(doc.set_table_cell(
            1,
            CellAddr::new(row, 0),
            StyledParagraphCell::with_text("cell", RichStyle::plain()),
        ));
    }
    doc
}
#[test]
fn canonical_names_are_trimmed_exact_unicode_and_enumerated_by_native_id() {
    let mut doc = seeded();
    let address = body(&doc, 0, 3);
    let first = doc.create_bookmark("  résumé\u{2003}", address).unwrap();
    let second = doc.create_bookmark("Résumé", address).unwrap();
    let third = doc
        .create_bookmark("re\u{301}sume\u{301}", address)
        .unwrap();
    assert_eq!(doc.bookmark("\u{2003}résumé "), Some(first));
    assert_eq!(doc.bookmark_name(first), Some("résumé"));
    assert_eq!(
        doc.bookmarks().collect::<Vec<_>>(),
        vec![
            (first, "résumé"),
            (second, "Résumé"),
            (third, "re\u{301}sume\u{301}")
        ]
    );
    assert_eq!(doc.anchor_gravity(first), Some(AnchorGravity::After));
    assert_eq!(doc.reference_target(first), Ok(address));
}
#[test]
fn invalid_names_duplicates_and_non_utf8_addresses_reject_without_revision_or_allocation() {
    let mut doc = seeded();
    let address = body(&doc, 0, 0);
    let revision = doc.version();
    assert_eq!(
        doc.create_bookmark(" \u{2003}\n", address),
        Err(BookmarkError::EmptyName)
    );
    let DocAddress::Document {
        block, affinity, ..
    } = address
    else {
        unreachable!()
    };
    assert_eq!(
        doc.create_bookmark(
            "bad",
            DocAddress::Document {
                block,
                pos: BytePos(2),
                affinity
            }
        ),
        Err(BookmarkError::Anchor(AnchorError::InvalidAddress))
    );
    assert_eq!(doc.version(), revision);
    let first = doc.create_bookmark("one", address).unwrap();
    assert_eq!(first.get(), 0);
    let revision = doc.version();
    assert_eq!(
        doc.create_bookmark(" one ", address),
        Err(BookmarkError::NameTaken)
    );
    assert_eq!(doc.version(), revision);
    let second = doc.create_bookmark("two", address).unwrap();
    assert_eq!(second.get(), first.get() + 1);
}
#[test]
fn rename_preserves_reference_identity_and_identical_name_is_a_noop() {
    let mut doc = seeded();
    let address = body(&doc, 0, 3);
    let id = doc.create_bookmark("old", address).unwrap();
    let other = doc.create_bookmark("taken", address).unwrap();
    let version = doc.version();
    assert_eq!(doc.rename_bookmark(id, " old "), Ok(false));
    assert_eq!(
        doc.rename_bookmark(id, " taken "),
        Err(BookmarkError::NameTaken)
    );
    assert_eq!(doc.rename_bookmark(id, " "), Err(BookmarkError::EmptyName));
    assert_eq!(doc.version(), version);
    assert_eq!(doc.rename_bookmark(id, "new"), Ok(true));
    assert_eq!(doc.version(), version + 1);
    assert_eq!(doc.bookmark("old"), None);
    assert_eq!(doc.bookmark("new"), Some(id));
    assert_eq!(doc.reference_target(id), Ok(address));
    assert_eq!(doc.bookmark_name(other), Some("taken"));
}
#[test]
fn bookmark_targets_follow_native_utf8_split_merge_and_block_reorder() {
    let mut doc = seeded();
    let id = doc.create_bookmark("target", body(&doc, 0, 3)).unwrap();
    doc.insert_text(at(0, 3), "漢");
    assert_eq!(doc.reference_target(id), Ok(body(&doc, 0, 6)));
    doc.split_paragraph(at(0, 3));
    assert_eq!(doc.reference_target(id), Ok(body(&doc, 1, 3)));
    doc.merge_with_previous(1);
    assert_eq!(doc.reference_target(id), Ok(body(&doc, 0, 6)));
    doc.push_paragraph("other", RichStyle::plain());
    let address = doc.reference_target(id).unwrap();
    assert!(doc.move_block(0, 1));
    assert_eq!(doc.reference_target(id), Ok(address));
    assert!(
        matches!(doc.resolve_address(address),Some(ResolvedDocAddress::Document {caret,..}) if caret.block==1 && caret.pos==BytePos(6))
    );
}
#[test]
fn deleted_text_collapses_named_target_while_deleted_cell_owner_detaches_without_retargeting() {
    let mut doc = seeded();
    let id = doc.create_bookmark("target", body(&doc, 0, 3)).unwrap();
    doc.delete_range(at(0, 1), at(0, 7));
    assert_eq!(doc.reference_target(id), Ok(body(&doc, 0, 1)));
    let mut doc = table();
    let target = cell(&doc, 1, 2);
    let id = doc.create_bookmark("cell", target).unwrap();
    assert!(doc.insert_row(1, 0));
    assert_eq!(doc.reference_target(id), Ok(target));
    assert!(doc.delete_row(1, 2));
    assert_eq!(doc.anchor(id), Some(AnchorState::Detached));
    assert_eq!(
        doc.reference_target(id),
        Err(ReferenceError::DetachedTarget)
    );
    assert_eq!(doc.bookmark("cell"), Some(id));
    assert_eq!(doc.rename_bookmark(id, "detached"), Ok(true));
    assert_eq!(
        doc.reference_target(id),
        Err(ReferenceError::DetachedTarget)
    );
}
#[test]
fn removing_named_and_raw_anchors_uses_one_native_owner_and_never_reuses_ids() {
    let mut doc = seeded();
    let address = body(&doc, 0, 1);
    let raw = doc.create_anchor(address, AnchorGravity::Before).unwrap();
    let version = doc.version();
    assert!(!doc.remove_bookmark(raw));
    assert_eq!(
        doc.rename_bookmark(raw, "raw"),
        Err(BookmarkError::UnknownBookmark)
    );
    assert_eq!(doc.version(), version);
    assert_eq!(doc.reference_target(raw), Ok(address));
    let named = doc.create_bookmark("name", address).unwrap();
    assert!(doc.remove_anchor(named));
    assert_eq!(doc.bookmark("name"), None);
    assert_eq!(doc.bookmark_name(named), None);
    assert_eq!(
        doc.reference_target(named),
        Err(ReferenceError::UnknownTarget)
    );
    let fresh = doc.create_bookmark("name", address).unwrap();
    assert!(fresh.get() > named.get());
    assert!(doc.remove_bookmark(fresh));
    assert_eq!(doc.anchor(fresh), None);
    assert_eq!(doc.bookmark("name"), None);
    let version = doc.version();
    assert!(!doc.remove_bookmark(fresh));
    assert_eq!(doc.version(), version);
}
#[test]
fn native_restore_restores_same_name_id_and_target_with_allocation_highwater() {
    let mut doc = seeded();
    let address = body(&doc, 0, 3);
    let id = doc.create_bookmark("before", address).unwrap();
    let snapshot = doc.clone();
    doc.rename_bookmark(id, "after").unwrap();
    let future = doc.create_bookmark("future", address).unwrap();
    doc.remove_bookmark(id);
    doc.insert_text(at(0, 0), "Q");
    doc.restore(&snapshot);
    assert_eq!(doc.bookmark("before"), Some(id));
    assert_eq!(doc.bookmark("after"), None);
    assert_eq!(doc.bookmark("future"), None);
    assert_eq!(doc.reference_target(id), Ok(address));
    let next = doc.create_bookmark("next", address).unwrap();
    assert!(next.get() > future.get());
}
#[test]
fn managed_bookmark_and_text_batch_is_one_history_step_and_rejection_preserves_redo() {
    let shared = SharedRichDocModel::new(seeded());
    let handle = openapp_widgets::rich_doc_area_shared(shared.clone()).handle();
    let initial = shared.borrow_untracked().full_text();
    let result = handle
        .transaction(shared.revision(), |draft, _| {
            let address = body(draft, 0, 3);
            let id = draft.create_bookmark("before", address).unwrap();
            draft.insert_text(at(0, 0), "Q");
            draft.rename_bookmark(id, "after").unwrap();
            Ok::<_, ()>(id)
        })
        .unwrap();
    let id = result.value;
    assert_eq!(shared.borrow_untracked().bookmark("after"), Some(id));
    assert!(handle.undo());
    assert_eq!(shared.borrow_untracked().full_text(), initial);
    assert_eq!(shared.borrow_untracked().bookmark("after"), None);
    assert!(!handle.undo());
    let revision = shared.revision();
    let rejected = handle.transaction(revision, |draft, _| {
        draft.create_bookmark("discard", body(draft, 0, 0)).unwrap();
        Err::<(), _>("cancel")
    });
    assert!(matches!(
        rejected,
        Err(DocTransactionError::Rejected("cancel"))
    ));
    assert_eq!(shared.revision(), revision);
    assert_eq!(shared.borrow_untracked().bookmark("discard"), None);
    assert!(handle.redo());
    assert_eq!(shared.borrow_untracked().bookmark("after"), Some(id));
}
#[test]
fn reference_navigation_crosses_body_cell_body_without_content_revision_or_undo_step() {
    let mut doc = table();
    let body_address = body(&doc, 0, 3);
    let cell_address = cell(&doc, 1, 2);
    let body_id = doc.create_bookmark("body", body_address).unwrap();
    let cell_id = doc.create_bookmark("cell", cell_address).unwrap();
    let shared = SharedRichDocModel::new(doc);
    let area = openapp_widgets::rich_doc_area_shared(shared.clone());
    let handle = area.handle();
    let revision = shared.revision();
    let text = shared.borrow_untracked().full_text();
    assert_eq!(handle.go_to_reference(body_id), Ok(()));
    assert_eq!(
        handle.edit_state().selection,
        DocSelection::new(body_address)
    );
    assert_eq!(handle.go_to_reference(cell_id), Ok(()));
    assert_eq!(
        handle.edit_state().selection,
        DocSelection::new(cell_address)
    );
    assert_eq!(handle.edit_state().body_return, body_address);
    assert_eq!(handle.go_to_reference(body_id), Ok(()));
    assert_eq!(
        handle.edit_state().selection,
        DocSelection::new(body_address)
    );
    assert_eq!(shared.revision(), revision);
    assert_eq!(shared.borrow_untracked().full_text(), text);
    assert!(!handle.undo());
}
#[test]
fn reference_navigation_refuses_detached_and_removed_targets_before_session_changes() {
    let mut doc = table();
    let cell_id = doc.create_bookmark("cell", cell(&doc, 1, 1)).unwrap();
    let gone = doc.create_bookmark("gone", body(&doc, 0, 1)).unwrap();
    doc.remove_bookmark(gone);
    assert!(doc.delete_row(1, 1));
    let shared = SharedRichDocModel::new(doc);
    let handle = openapp_widgets::rich_doc_area_shared(shared.clone()).handle();
    let before = handle.edit_state();
    let revision = shared.revision();
    assert_eq!(
        handle.go_to_reference(cell_id),
        Err(ReferenceError::DetachedTarget)
    );
    assert_eq!(handle.edit_state(), before);
    assert_eq!(
        handle.go_to_reference(gone),
        Err(ReferenceError::UnknownTarget)
    );
    assert_eq!(handle.edit_state(), before);
    assert_eq!(shared.revision(), revision);
    assert!(!handle.undo());
}

#[test]
fn reference_navigation_remains_available_in_read_only_editor() {
    let mut doc = table();
    let address = cell(&doc, 1, 2);
    let target = doc.create_bookmark("cell", address).unwrap();
    let shared = SharedRichDocModel::new(doc);
    let area = openapp_widgets::rich_doc_area_shared(shared.clone()).read_only(true);
    let handle = area.handle();
    let revision = shared.revision();
    assert_eq!(handle.go_to_reference(target), Ok(()));
    assert_eq!(handle.edit_state().selection, DocSelection::new(address));
    assert_eq!(shared.revision(), revision);
}

// Future acceptance preparation only; source freeze and model AP gate retained.
fn native_reference_fixture() -> (
    openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    SharedRichDocModel,
    openapp_widgets::RichDocAreaHandle,
    openapp_text::AnchorId,
    openapp_geo::WidgetId,
) {
    let mut doc = table();
    let body_address = body(&doc, 0, 3);
    let target_address = cell(&doc, 1, 2);
    let body_id = doc.create_bookmark("body", body_address).unwrap();
    let target = doc.create_bookmark("cell", target_address).unwrap();
    let shared = SharedRichDocModel::new(doc);
    let area = openapp_widgets::rich_doc_area_shared(shared.clone());
    let handle = area.handle();
    handle.go_to_reference(body_id).unwrap();
    let mut harness = openapp_widgets_testkit::MountSpec::new(openapp_geo::Size {
        width: 420.0,
        height: 220.0,
    })
    .unpainted()
    .install(openapp_widget::WidgetApp::new_once(move || {
        openapp_widget::WidgetApp::root(area)
    }));
    for _ in 0..3 {
        harness.tick();
    }
    let runtime = harness
        .app_mut()
        .runtime_mut(openapp_platform::WindowId::MAIN)
        .unwrap();
    let root = runtime.root().unwrap();
    runtime.set_focus(Some(root));
    harness.tick();
    (harness, shared, handle, target, root)
}
#[test]
fn native_reference_refusal_preserves_composition_and_commit_at_original_story() {
    use openapp_platform::{UiEvent, WindowId};
    let (mut harness, shared, handle, target, root) = native_reference_fixture();
    harness.dispatch_event(&UiEvent::ImeComposition {
        preedit: "候".into(),
        cursor: Some((0, 3)),
    });
    harness.tick_until_idle();
    let state = handle.edit_state();
    let revision = shared.revision();
    let native_text =
        |h: &openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>| {
            let runtime = h.app().runtime(WindowId::MAIN).unwrap();
            let arena = runtime.arena();
            arena
                .get(root)
                .unwrap()
                .accessibility_text()
                .unwrap()
                .runs
                .into_iter()
                .map(|run| run.text)
                .collect::<String>()
        };
    let composed = native_text(&harness);
    assert!(composed.contains("aé候🙂z"));
    assert_eq!(
        handle.go_to_reference(target),
        Err(ReferenceError::InputBusy)
    );
    assert_eq!(handle.edit_state(), state);
    assert_eq!(shared.revision(), revision);
    assert_eq!(native_text(&harness), composed);
    assert!(matches!(
        harness.app().runtime(WindowId::MAIN).unwrap().ime_state(),
        openapp_platform::ImeState::Composing { .. }
    ));
    openapp_widgets_testkit::dump(&mut harness, "f6c-refused-during-native-composition").unwrap();
    harness.dispatch_event(&UiEvent::ImeCommit { text: "Q".into() });
    harness.tick_until_idle();
    assert_eq!(
        shared.borrow_untracked().paragraph(0).text().as_str(),
        "aéQ🙂z"
    );
    assert_eq!(
        shared
            .borrow_untracked()
            .block(1)
            .as_table()
            .unwrap()
            .cell_or_default(1, 0)
            .flat_text(),
        "cell"
    );
    assert_eq!(handle.go_to_reference(target), Ok(()));
    harness.tick_until_idle();
    assert!(matches!(
        handle.edit_state().selection.caret,
        DocAddress::Cell { .. }
    ));
    assert!(harness
        .app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .focused_caret_window_rect_for_test()
        .is_some());
    openapp_widgets_testkit::dump(&mut harness, "f6c-cell-reference-after-native-commit").unwrap();
    assert!(handle.undo());
    harness.tick_until_idle();
    assert_eq!(
        shared.borrow_untracked().paragraph(0).text().as_str(),
        "aé🙂z"
    );
}
#[test]
fn native_reference_refusal_preserves_pointer_gesture_until_release() {
    use openapp_platform::{Modifiers, MouseButton, WindowId};
    let (mut harness, shared, handle, target, _root) = native_reference_fixture();
    let rect = harness
        .app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .focused_caret_window_rect_for_test()
        .unwrap();
    let point =
        openapp_geo::Point::new(rect.origin.x + 1.0, rect.origin.y + rect.size.height / 2.0);
    harness.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: point,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build(),
    );
    let state = handle.edit_state();
    let revision = shared.revision();
    assert_eq!(
        handle.go_to_reference(target),
        Err(ReferenceError::InputBusy)
    );
    assert_eq!(handle.edit_state(), state);
    assert_eq!(shared.revision(), revision);
    harness.dispatch_event(
        &openapp_platform::input_recipe::MouseUp {
            pos: point,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    harness.tick_until_idle();
    assert_eq!(handle.go_to_reference(target), Ok(()));
    harness.tick_until_idle();
    assert!(matches!(
        handle.edit_state().selection.caret,
        DocAddress::Cell { .. }
    ));
    openapp_widgets_testkit::dump(&mut harness, "f6c-cell-reference-after-pointer-release")
        .unwrap();
}

#[test]
fn borrowed_native_owner_refuses_reference_without_panicking_or_changing_session() {
    let mut doc = table();
    let id = doc.create_bookmark("cell", cell(&doc, 1, 2)).unwrap();
    let shared = SharedRichDocModel::new(doc);
    let handle = openapp_widgets::rich_doc_area_shared(shared.clone()).handle();
    let state = handle.edit_state();
    let revision = shared.revision();
    let guard = shared.borrow_mut();
    assert_eq!(handle.go_to_reference(id), Err(ReferenceError::Borrowed));
    assert_eq!(handle.edit_state(), state);
    assert_eq!(guard.version(), revision);
    drop(guard);
    assert_eq!(shared.revision(), revision);
    assert!(!handle.undo());
    assert_eq!(handle.go_to_reference(id), Ok(()));
}

#[test]
fn selected_body_focus_becomes_the_cell_navigation_return_point() {
    let mut doc = table();
    doc.push_paragraph("tail", RichStyle::plain());
    let id = doc.create_bookmark("cell", cell(&doc, 1, 2)).unwrap();
    let shared = SharedRichDocModel::new(doc);
    let handle = openapp_widgets::rich_doc_area_shared(shared.clone()).handle();
    handle
        .transaction(shared.revision(), |draft, state| {
            draft.insert_text(at(0, 0), "Q");
            state.selection =
                DocSelection::new(body(draft, 2, 4)).with_anchor(Some(body(draft, 0, 0)));
            Ok::<_, ()>(())
        })
        .unwrap();
    let selected = handle.edit_state();
    assert!(selected.selection.anchor.is_some());
    assert!(matches!(
        selected.selection.caret,
        DocAddress::Document { .. }
    ));
    assert_ne!(
        selected.body_return, selected.selection.caret,
        "fixture needs a body selection newer than its parked point"
    );
    let revision = shared.revision();
    assert_eq!(handle.go_to_reference(id), Ok(()));
    let after = handle.edit_state();
    assert_eq!(after.body_return, selected.selection.caret);
    assert_eq!(
        after.selection.caret,
        shared.borrow_untracked().reference_target(id).unwrap()
    );
    assert!(after.is_valid_in(&shared.borrow_untracked()));
    assert_eq!(shared.revision(), revision);
    assert!(
        handle.undo(),
        "only the earlier native text transaction is undone"
    );
    assert!(
        !handle.undo(),
        "reference navigation must add no history step"
    );
}

#[test]
fn external_deletion_of_parked_body_preserves_valid_selected_body_to_cell_jump() {
    let mut doc = RichDocModel::new();
    for text in ["head", "retired", "tail"] {
        doc.push_paragraph(text, RichStyle::plain());
    }
    doc.push_table(2, 1);
    assert!(doc.set_table_cell(
        3,
        CellAddr::new(1, 0),
        StyledParagraphCell::with_text("cell", RichStyle::plain()),
    ));
    doc.push_paragraph("end", RichStyle::plain());
    let target = doc
        .address_of(ResolvedDocAddress::Cell {
            caret: CellCaret::new(3, 1, 0, BytePos(2)),
            affinity: Affinity::Upstream,
        })
        .unwrap();
    let id = doc.create_bookmark("cell", target).unwrap();
    let shared = SharedRichDocModel::new(doc);
    let handle = openapp_widgets::rich_doc_area_shared(shared.clone()).handle();
    handle.set_caret(at(1, 2));
    handle
        .transaction(shared.revision(), |draft, state| {
            draft.insert_text(at(0, 0), "Q");
            state.selection =
                DocSelection::new(body(draft, 4, 3)).with_anchor(Some(body(draft, 0, 0)));
            Ok::<_, ()>(())
        })
        .unwrap();
    let previous_return = handle.edit_state().body_return;
    shared.borrow_mut().delete_range(at(0, 5), at(2, 0));
    assert!(shared
        .borrow_untracked()
        .resolve_address(previous_return)
        .is_none());
    let revision = shared.revision();
    assert_eq!(handle.go_to_reference(id), Ok(()));
    let after = handle.edit_state();
    assert_eq!(after.selection.caret, target);
    assert!(after.is_valid_in(&shared.borrow_untracked()));
    assert_ne!(after.body_return, previous_return);
    assert_eq!(shared.revision(), revision);
}
