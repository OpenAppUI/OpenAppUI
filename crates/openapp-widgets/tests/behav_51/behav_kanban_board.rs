#![forbid(unsafe_code)]
use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{headless::HeadlessHarness, Key};
use openapp_signals::{Signal, SignalRuntime};
use openapp_widget::WidgetApp;
use openapp_widgets::*;
use std::{cell::RefCell, rc::Rc};
type Harness = HeadlessHarness<WidgetApp>;
fn document() -> KanbanDocument {
    KanbanDocument::new(
        [(1, "Backlog"), (2, "In progress"), (3, "Done")]
            .into_iter()
            .map(|(id, title)| KanbanColumn::new(KanbanColumnId::new(id), title))
            .collect(),
        [
            (11, 1, "Design review"),
            (12, 1, "Documentation"),
            (13, 2, "Verification"),
        ]
        .into_iter()
        .map(|(id, column, title)| {
            KanbanCard::new(KanbanCardId::new(id), KanbanColumnId::new(column), title)
                .description("A native card")
        })
        .collect(),
    )
}
fn mount(doc: KanbanDocument) -> (Harness, KanbanBoardHandle, Signal<KanbanDocument>) {
    openapp_text::install_default_text_model_registry_factory();
    let source = Signal::new(doc);
    let input = source.clone();
    let capture = Rc::new(RefCell::new(None));
    let output = capture.clone();
    let app = WidgetApp::new_once(move || {
        let board = KanbanBoard::new(input).unwrap();
        *output.borrow_mut() = Some(board.handle());
        WidgetApp::root(board)
    });
    let mut h = Harness::new(
        app,
        Size {
            width: 1000.,
            height: 600.,
        },
    );
    h.tick_until_presented();
    let handle = capture.borrow_mut().take().unwrap();
    (h, handle, source)
}
fn lane(doc: &KanbanDocument, id: u64) -> Vec<u64> {
    doc.cards
        .iter()
        .filter(|c| c.column.get() == id)
        .map(|c| c.id.get())
        .collect()
}
fn native_rect(h: &Harness, id: WidgetId) -> openapp_geo::Rect {
    h.app()
        .runtime(h.window_id())
        .unwrap()
        .native_allocation_for_test(id)
        .expect("unclipped native allocation")
}
fn node(view: &KanbanBoardHandle, id: u64) -> WidgetId {
    view.mounted_cards_for_test()
        .iter()
        .find(|(key, _)| key.get() == id)
        .unwrap()
        .1
}
#[test]
fn validated_moves_have_one_commit_noop_and_original_key_semantics() {
    openapp_widgets_testkit::on_main(|| {
        let (mut h, view, source) = mount(document());
        let writes = Rc::new(RefCell::new(Vec::new()));
        let out = writes.clone();
        let _sub = view
            .applied()
            .subscribe(move |d| out.borrow_mut().push(d.clone()));
        let same = KanbanMove::new(
            KanbanCardId::new(11),
            KanbanColumnId::new(1),
            Some(KanbanCardId::new(12)),
        );
        assert!(!view.move_card(same).unwrap());
        assert!(view
            .move_card(KanbanMove::new(
                KanbanCardId::new(11),
                KanbanColumnId::new(2),
                Some(KanbanCardId::new(13))
            ))
            .unwrap());
        h.tick_until_presented();
        assert_eq!(lane(&source.peek(), 1), vec![12]);
        assert_eq!(lane(&source.peek(), 2), vec![11, 13]);
        assert_eq!(source.peek().revision, 1);
        assert_eq!(writes.borrow().len(), 1);
        assert!(view
            .move_card(KanbanMove::new(
                KanbanCardId::new(11),
                KanbanColumnId::new(3),
                None
            ))
            .unwrap());
        h.tick_until_presented();
        assert_eq!(lane(&source.peek(), 3), vec![11]);
        assert_eq!(source.peek().revision, 2);
        assert_eq!(writes.borrow().len(), 2);
        let before = source.peek();
        assert!(!view
            .move_card(KanbanMove::new(
                KanbanCardId::new(11),
                KanbanColumnId::new(3),
                None
            ))
            .unwrap());
        assert_eq!(source.peek(), before);
    });
}
#[test]
fn stale_removed_locked_and_exhausted_commands_never_change_another_card() {
    openapp_widgets_testkit::on_main(|| {
        let (mut h, view, source) = mount(document());
        let movement = KanbanMove::new(KanbanCardId::new(11), KanbanColumnId::new(2), None);
        source.update(|d| {
            d.cards.remove(0);
            d.revision += 1;
        });
        let before = source.peek();
        assert!(view.move_card_at_revision(movement, 0).is_err());
        assert_eq!(source.peek(), before);
        assert!(view.move_card(movement).is_err());
        assert_eq!(source.peek(), before);
        source.update(|d| {
            d.cards[0].locked = true;
            d.revision += 1;
        });
        assert!(view
            .move_card(KanbanMove::new(
                KanbanCardId::new(12),
                KanbanColumnId::new(2),
                None
            ))
            .is_err());
        source.update(|d| {
            d.cards[0].locked = false;
            d.columns[1].locked = true;
            d.revision += 1;
        });
        assert!(view
            .move_card(KanbanMove::new(
                KanbanCardId::new(12),
                KanbanColumnId::new(2),
                None
            ))
            .is_err());
        source.update(|d| {
            d.columns[1].locked = false;
            d.revision = u64::MAX;
        });
        h.tick_until_presented();
        let before = source.peek();
        assert!(view
            .move_card(KanbanMove::new(
                KanbanCardId::new(12),
                KanbanColumnId::new(2),
                None
            ))
            .is_err());
        assert_eq!(source.peek(), before);
    });
}
#[test]
fn cross_column_move_retains_native_editor_identity_caret_and_composition() {
    openapp_widgets_testkit::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let source = Signal::new(document());
        let input = source.clone();
        let note = Signal::new("draft".to_owned());
        let notes = note.clone();
        let capture = Rc::new(RefCell::new(None));
        let output = capture.clone();
        let editor = Rc::new(RefCell::new(None));
        let editors = editor.clone();
        let app = WidgetApp::new_once(move || {
            let board = KanbanBoard::new(input).unwrap().card_template(
                move |id, _| -> Box<dyn openapp_widget::Widget> {
                    if id == KanbanCardId::new(11) {
                        let field =
                            text_field_bound(notes.clone()).accessibility_label("Review note");
                        *editors.borrow_mut() = Some(field.handle());
                        Box::new(field.build())
                    } else {
                        Box::new(text("Other card"))
                    }
                },
            );
            *output.borrow_mut() = Some(board.handle());
            WidgetApp::root(board)
        });
        let mut h = Harness::new(
            app,
            Size {
                width: 1000.,
                height: 600.,
            },
        );
        h.tick_until_presented();
        let view = capture.borrow_mut().take().unwrap();
        let field = editor.borrow().as_ref().unwrap().clone();
        let before = node(&view, 11);
        h.click_label("Review note");
        h.type_str(" notes");
        field.select(1..3);
        h.compose("あ", None);
        let field_id = field.widget_id();
        let selection = field.selection_signal().get();
        assert!(field.composition_range().is_some());
        assert!(view
            .move_card(KanbanMove::new(
                KanbanCardId::new(11),
                KanbanColumnId::new(2),
                Some(KanbanCardId::new(13))
            ))
            .unwrap());
        h.tick_until_presented();
        assert_eq!(node(&view, 11), before);
        assert_eq!(editor.borrow().as_ref().unwrap().widget_id(), field_id);
        assert_eq!(field.widget_id(), field_id);
        assert_eq!(h.focused_widget(), field_id);
        assert_eq!(field.selection_signal().get(), selection);
        assert!(field.composition_range().is_some());
        h.commit("あ");
        h.tick_until_presented();
        assert_eq!(lane(&source.peek(), 2), vec![11, 13]);
        assert!(note.peek().contains('あ'));
    });
}
#[test]
fn real_pointer_drag_uses_the_same_placement_operation() {
    openapp_widgets_testkit::on_main(|| {
        for direction in [
            openapp_geo::LayoutDirection::Ltr,
            openapp_geo::LayoutDirection::Rtl,
        ] {
            let (mut h, view, source) = mount(document());
            let win = h.window_id();
            h.app_mut().set_layout_direction(win, direction);
            h.tick_until_presented();
            let before = node(&view, 11);
            let origin = native_rect(&h, before);
            let target = native_rect(&h, node(&view, 13));
            let grip_x = if direction == openapp_geo::LayoutDirection::Rtl {
                origin.origin.x + origin.size.width - 25.
            } else {
                origin.origin.x + 25.
            };
            let from = Point::new(grip_x, origin.origin.y + 28.);
            let to = Point::new(
                target.origin.x + target.size.width / 2.,
                target.origin.y + target.size.height - 12.,
            );
            h.drag(from, to, 12);
            h.tick_until_presented();
            assert_eq!(lane(&source.peek(), 1), vec![12]);
            assert_eq!(lane(&source.peek(), 2), vec![13, 11]);
            assert_eq!(source.peek().revision, 1);
            assert_eq!(node(&view, 11), before);
        }
    });
}
#[test]
fn drag_cancel_and_external_revision_reject_without_reordering() {
    openapp_widgets_testkit::on_main(|| {
        let (mut h, view, source) = mount(document());
        let origin = native_rect(&h, node(&view, 11));
        let target = native_rect(&h, node(&view, 13));
        h.mouse_down(Point::new(origin.origin.x + 25., origin.origin.y + 28.));
        h.mouse_move(Point::new(target.origin.x + 100., target.origin.y + 100.));
        h.press_key(Key::Escape);
        h.mouse_up(Point::new(target.origin.x + 100., target.origin.y + 100.));
        h.tick_until_presented();
        assert_eq!(source.peek(), document());
        h.mouse_down(Point::new(origin.origin.x + 25., origin.origin.y + 28.));
        h.mouse_move(Point::new(target.origin.x + 100., target.origin.y + 100.));
        source.update(|d| {
            d.revision += 1;
            d.cards[0].title = "Updated by application".into();
        });
        h.mouse_up(Point::new(target.origin.x + 100., target.origin.y + 100.));
        h.tick_until_presented();
        assert_eq!(lane(&source.peek(), 1), vec![11, 12]);
        assert_eq!(source.peek().revision, 1);
    });
}
#[test]
fn native_move_menu_is_a_non_drag_pointer_alternative() {
    openapp_widgets_testkit::on_main(|| {
        let (mut h, view, source) = mount(document());
        let rect = native_rect(&h, node(&view, 11));
        let hit = h
            .ax_hits()
            .into_iter()
            .find(|hit| {
                hit.announced_label.as_deref() == Some("Move…")
                    && hit.bounds.is_some_and(|b| {
                        b.origin.x >= rect.origin.x
                            && b.origin.y >= rect.origin.y
                            && b.origin.y < rect.origin.y + rect.size.height
                    })
            })
            .expect("card move menu");
        h.click_hit(&hit);
        h.tick_until_presented();
        h.press_key(Key::ArrowDown);
        h.press_key(Key::ArrowRight);
        h.tick_until_presented();
        let hit = h
            .ax_hits()
            .into_iter()
            .find(|hit| {
                hit.announced_label.as_deref() == Some("In progress")
                    && hit.node.role == openapp_a11y::AxRole::MenuItem
            })
            .expect("destination menu entry");
        h.click_hit(&hit);
        h.tick_until_presented();
        assert_eq!(lane(&source.peek(), 2), vec![13, 11]);
        assert_eq!(source.peek().revision, 1);
    });
}
#[test]
fn large_boards_mount_a_visible_band_and_retire_commands_on_teardown() {
    openapp_widgets_testkit::on_main(|| {
        let mut doc = document();
        doc.cards = (1..=1000)
            .map(|i| {
                KanbanCard::new(
                    KanbanCardId::new(100 + i),
                    KanbanColumnId::new(1),
                    format!("Card {i}"),
                )
                .description(String::new())
            })
            .collect();
        let (mut h, view, source) = mount(doc);
        assert!(view.mounted_cards_for_test().len() < 20);
        view.controller().scroll_to_bottom();
        h.tick_until_presented();
        assert!(view.mounted_cards_for_test().len() < 20);
        assert!(view
            .mounted_cards_for_test()
            .iter()
            .any(|(id, _)| id.get() == 1100));
        drop(h);
        SignalRuntime::flush();
        let before = source.peek();
        assert!(view
            .move_card(KanbanMove::new(
                KanbanCardId::new(101),
                KanbanColumnId::new(2),
                None
            ))
            .is_err());
        assert_eq!(source.peek(), before);
    });
}
#[test]
fn host_pipeline_policy_refuses_stage_transition_without_partial_write() {
    openapp_widgets_testkit::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let source = Signal::new(document());
        let input = source.clone();
        let allowed = Signal::new(false);
        let policy = allowed.clone();
        let capture = Rc::new(RefCell::new(None));
        let out = capture.clone();
        let app = WidgetApp::new_once(move || {
            let board = KanbanBoard::new(input)
                .unwrap()
                .move_policy(move |_, movement| {
                    if movement.column == KanbanColumnId::new(3) && !policy.peek() {
                        Err(PropertyError::new(
                            PropertyErrorKind::Rejected,
                            "Approval required",
                        ))
                    } else {
                        Ok(())
                    }
                });
            *out.borrow_mut() = Some(board.handle());
            WidgetApp::root(board)
        });
        let mut h = Harness::new(
            app,
            Size {
                width: 1000.,
                height: 600.,
            },
        );
        h.tick_until_presented();
        let view = capture.borrow_mut().take().unwrap();
        let before = source.peek();
        assert!(view
            .move_card(KanbanMove::new(
                KanbanCardId::new(11),
                KanbanColumnId::new(3),
                None
            ))
            .is_err());
        assert_eq!(source.peek(), before);
        assert_eq!(
            view.error_signal().get().unwrap().message(),
            "Approval required"
        );
        allowed.set(true);
        assert!(view
            .move_card(KanbanMove::new(
                KanbanCardId::new(11),
                KanbanColumnId::new(3),
                None
            ))
            .unwrap());
        assert_eq!(lane(&source.peek(), 3), vec![11]);
    });
}

#[test]
fn stationary_edge_scroll_uses_the_controller_and_stops_on_cancel() {
    openapp_widgets_testkit::on_main(|| {
        let mut doc = document();
        doc.cards = (1..=100)
            .map(|id| {
                KanbanCard::new(
                    KanbanCardId::new(id + 100),
                    KanbanColumnId::new(1),
                    format!("Card {id}"),
                )
            })
            .collect();
        let (mut h, view, source) = mount(doc.clone());
        let original = node(&view, 101);
        let rect = native_rect(&h, original);
        let viewport = {
            let rt = h.app().runtime(h.window_id()).unwrap();
            let id = rt
                .bounds_snapshot_for_test()
                .into_iter()
                .find_map(|(id, _)| {
                    (rt.arena()
                        .get(id)
                        .is_some_and(|w| w.type_name() == "ScrollArea"))
                    .then_some(id)
                })
                .unwrap();
            native_rect(&h, id)
        };
        h.mouse_down(Point::new(rect.origin.x + 25., rect.origin.y + 28.));
        let target = Point::new(
            rect.origin.x + 100.,
            viewport.origin.y + viewport.size.height - 8.,
        );
        h.mouse_move(target);
        for _ in 0..40 {
            h.advance(std::time::Duration::from_millis(20));
            h.tick();
        }
        assert!(
            view.controller().offset_signal().get().y > 100.,
            "stationary pointer in the clipped viewport's edge band scrolls"
        );
        assert_eq!(
            node(&view, 101),
            original,
            "drag source stays pinned outside the visible band"
        );
        assert_eq!(source.peek(), doc, "hover scrolling cannot commit a move");
        h.press_key(Key::Escape);
        h.mouse_up(target);
        h.tick_until_presented();
        let offset = view.controller().offset_signal().get();
        for _ in 0..5 {
            h.advance(std::time::Duration::from_millis(40));
            h.tick();
        }
        assert_eq!(
            view.controller().offset_signal().get(),
            offset,
            "cancel stops the shared edge timer"
        );
    });
}

#[test]
fn rtl_large_text_uses_logical_scroll_offsets_for_visibility_and_reveal() {
    openapp_widgets_testkit::on_main(|| {
        let (mut h, board, source) = mount(document());
        h.resize(Size {
            width: 700.,
            height: 600.,
        });
        let mut prefs = openapp_style::AccessibilityPreferences::default();
        prefs.text_scale = 2.;
        h.env().set_accessibility_prefs(prefs);
        let win = h.window_id();
        h.app_mut()
            .set_layout_direction(win, openapp_geo::LayoutDirection::Rtl);
        h.tick_until_presented();
        assert_eq!(board.controller().offset_signal().peek().x, 0.);
        let first = native_rect(&h, node(&board, 11));
        assert!(
            first.origin.x >= 0. && first.origin.x + first.size.width <= 700.,
            "{first:?}"
        );
        board.select(KanbanCardId::new(13));
        h.tick_until_presented();
        assert!(board.controller().offset_signal().peek().x > 0.);
        let second = native_rect(&h, node(&board, 13));
        assert!(
            second.origin.x >= -1. && second.origin.x + second.size.width <= 701.,
            "{second:?}"
        );
        board.select(KanbanCardId::new(11));
        h.tick_until_presented();
        assert_eq!(board.controller().offset_signal().peek().x, 0.);
        source.update(|doc| {
            doc.cards.clear();
            doc.revision += 1;
        });
        h.tick_until_presented();
        assert_eq!(board.controller().offset_signal().peek().y, 0.);
        assert!(
            h.ax_hits().iter().any(|hit| {
                hit.announced_label.as_deref() == Some("Backlog")
                    && hit.bounds.is_some_and(|r| r.size.height >= 30.)
            }),
            "empty board must keep its lane heading visible"
        );
    });
}

#[test]
fn repeated_board_moves_and_teardown_release_owned_signals_and_effects() {
    openapp_widgets_testkit::on_main(|| {
        drop(mount(document()));
        SignalRuntime::flush();
        let before = (SignalRuntime::signal_count(), SignalRuntime::effect_count());
        for _ in 0..3 {
            let (mut h, board, source) = mount(document());
            board
                .move_card(KanbanMove::new(
                    KanbanCardId::new(11),
                    KanbanColumnId::new(2),
                    None,
                ))
                .unwrap();
            h.tick_until_presented();
            board
                .move_card(KanbanMove::new(
                    KanbanCardId::new(11),
                    KanbanColumnId::new(1),
                    Some(KanbanCardId::new(12)),
                ))
                .unwrap();
            h.tick_until_presented();
            drop(h);
            drop(board);
            drop(source);
            SignalRuntime::flush();
            assert_eq!(
                (SignalRuntime::signal_count(), SignalRuntime::effect_count()),
                before
            );
        }
    });
}
