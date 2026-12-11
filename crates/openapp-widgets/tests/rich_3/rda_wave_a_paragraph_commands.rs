//! S5 native paragraph commands must address the current body/cell story.
use super::rda_wave_a_story_session::{
    cell_text, mounted_cell_with_properties, mounted_cell_with_seed,
};
use openapp_platform::{Key, Modifiers};
use openapp_text::{ListStyle, NumberStyle, ParagraphProps, RichStyle, TextAlign};
use openapp_widgets::RichDocAreaHandle;

fn paragraph_command(apply: impl Fn(&RichDocAreaHandle), expected: ParagraphProps) {
    let (mut h, model, handle, _) = mounted_cell_with_seed(Some(("item", RichStyle::plain())), "");
    let body = model.borrow_untracked().paragraph(0).props();
    let active = handle.active_cell();
    apply(&handle);
    h.tick_until_idle();
    let read = || {
        model
            .borrow_untracked()
            .block(1)
            .as_table()
            .unwrap()
            .cell_or_default(0, 0)
            .paras[0]
            .props
    };
    assert_eq!(
        read(),
        expected,
        "the existing paragraph command addresses the live cell"
    );
    assert_eq!(handle.active_cell(), active);
    assert_eq!(model.borrow_untracked().paragraph(0).props(), body);
    assert_eq!(cell_text(&model), "item");
    assert!(handle.undo());
    h.tick_until_idle();
    assert_eq!(read(), ParagraphProps::default());
    assert_eq!(handle.active_cell(), active);
    assert!(handle.redo());
    h.tick_until_idle();
    assert_eq!(read(), expected);
}

#[test]
fn alignment_command_uses_the_active_story() {
    paragraph_command(
        |h| h.set_alignment(TextAlign::Center),
        ParagraphProps::default().with_align(TextAlign::Center),
    );
}
#[test]
fn line_spacing_command_uses_the_active_story() {
    paragraph_command(
        |h| h.set_line_spacing(2.0),
        ParagraphProps::default().with_line_spacing(2.0),
    );
}
#[test]
fn paragraph_size_command_uses_the_active_story() {
    paragraph_command(
        |h| h.set_paragraph_font_size(Some(24.0)),
        ParagraphProps::default().with_font_size(Some(24.0)),
    );
}
#[test]
fn numbering_command_uses_the_active_story() {
    paragraph_command(
        |h| h.set_number_style(NumberStyle::UpperAlpha),
        ParagraphProps::default().with_number_style(NumberStyle::UpperAlpha),
    );
}
#[test]
fn list_command_uses_the_active_story() {
    paragraph_command(
        |h| h.toggle_list(ListStyle::Bullet),
        ParagraphProps::default().with_list(ListStyle::Bullet),
    );
}

fn list_key(key: Key, modifiers: Modifiers, text: &str, expected: ParagraphProps) {
    let initial = ParagraphProps::default().with_list(ListStyle::Bullet);
    let (mut h, model, handle, _) =
        mounted_cell_with_properties(Some((text, RichStyle::plain())), "", initial);
    let active = handle.active_cell();
    h.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key,
            modifiers,
            repeat: false,
        }
        .build(),
    );
    h.tick_until_idle();
    let read = || {
        model
            .borrow_untracked()
            .block(1)
            .as_table()
            .unwrap()
            .cell_or_default(0, 0)
    };
    assert_eq!(read().paras[0].props, expected);
    assert_eq!(
        read().paras.len(),
        1,
        "paragraph policy runs before split/delete text commands"
    );
    assert_eq!(cell_text(&model), text);
    assert_eq!(handle.active_cell(), active);
    assert_eq!(
        model.borrow_untracked().paragraph(0).props(),
        ParagraphProps::default()
    );
    assert!(handle.undo());
    h.tick_until_idle();
    assert_eq!(read().paras[0].props, initial);
}
#[test]
fn tab_indents_the_active_cell_list_paragraph() {
    list_key(
        Key::Tab,
        Modifiers::NONE,
        "item",
        ParagraphProps::default()
            .with_list(ListStyle::Bullet)
            .with_list_level(1),
    );
}
#[test]
fn backspace_unmarks_the_active_cell_list_at_its_start() {
    // Empty text seeds the native cell caret at byte zero without synthetic state.
    list_key(
        Key::Backspace,
        Modifiers::NONE,
        "",
        ParagraphProps::default(),
    );
}
#[test]
fn enter_exits_an_empty_cell_list_without_splitting_the_paragraph() {
    list_key(Key::Enter, Modifiers::NONE, "", ParagraphProps::default());
}

#[test]
fn native_list_shortcuts_address_the_same_cell_story() {
    for (key, list) in [
        ("8", ListStyle::Bullet),
        ("*", ListStyle::Bullet),
        ("7", ListStyle::Numbered),
        ("&", ListStyle::Numbered),
    ] {
        let (mut h, model, handle, _) =
            mounted_cell_with_seed(Some(("item", RichStyle::plain())), "");
        let active = handle.active_cell();
        let modifiers = Modifiers::ACCELERATOR
            | Modifiers::accelerator_concrete(openapp_geo::Platform::current())
            | Modifiers::SHIFT;
        h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Character(key.into()),
                modifiers,
                repeat: false,
            }
            .build(),
        );
        h.tick_until_idle();
        assert_eq!(
            model
                .borrow_untracked()
                .block(1)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .paras[0]
                .props
                .list,
            list
        );
        assert_eq!(
            model.borrow_untracked().paragraph(0).props().list,
            ListStyle::None
        );
        assert_eq!(handle.active_cell(), active);
        assert!(handle.undo());
        h.tick_until_idle();
        assert_eq!(
            model
                .borrow_untracked()
                .block(1)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .paras[0]
                .props
                .list,
            ListStyle::None
        );
    }
}

#[test]
fn automatic_cell_lists_share_the_triggering_text_undo_run() {
    for (trigger, list, number) in [
        ("*", ListStyle::Bullet, NumberStyle::Auto),
        ("a.", ListStyle::Numbered, NumberStyle::LowerAlpha),
    ] {
        let (mut h, model, handle, _) = mounted_cell_with_seed(Some(("", RichStyle::plain())), "");
        let active = handle.active_cell();
        {
            let h = &mut h;
            let text: &str = trigger;
            h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: text.into() }.build(),
            );
            h.tick();
        };
        assert_eq!(cell_text(&model), trigger);
        {
            let h = &mut h;
            let text: &str = " ";
            h.dispatch_event(
                &openapp_platform::input_recipe::TextInput { text: text.into() }.build(),
            );
            h.tick();
        };
        let read = || {
            model
                .borrow_untracked()
                .block(1)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .paras[0]
                .props
        };
        assert_eq!(cell_text(&model), "");
        assert_eq!((read().list, read().number_style), (list, number));
        assert_eq!(handle.active_cell(), active);
        assert_eq!(
            model.borrow_untracked().paragraph(0).text().as_str(),
            "unrelated body"
        );
        assert!(handle.undo());
        h.tick_until_idle();
        assert_eq!(cell_text(&model), "");
        assert_eq!(read(), ParagraphProps::default());
        assert!(handle.redo());
        h.tick_until_idle();
        assert_eq!((read().list, read().number_style), (list, number));
    }
}

#[test]
fn selected_cell_paragraphs_share_one_format_history_entry() {
    let (mut h, model, handle, _) =
        mounted_cell_with_properties(None, "left\nright", ParagraphProps::default());
    let active = handle.active_cell();
    handle.select_all();
    h.tick_until_idle();
    handle.set_alignment(TextAlign::Center);
    h.tick_until_idle();
    let read = || {
        model
            .borrow_untracked()
            .block(1)
            .as_table()
            .unwrap()
            .cell_or_default(0, 0)
            .paras
    };
    assert_eq!(read().len(), 2);
    assert!(read().iter().all(|p| p.props.align == TextAlign::Center));
    assert_eq!(cell_text(&model), "left\nright");
    assert_eq!(handle.active_cell(), active);
    assert!(handle.undo());
    h.tick_until_idle();
    assert!(read().iter().all(|p| p.props.align == TextAlign::Start));
    assert_eq!(handle.active_cell(), active);
    assert!(handle.redo());
    h.tick_until_idle();
    assert!(read().iter().all(|p| p.props.align == TextAlign::Center));
}

#[test]
fn native_cell_list_indentation_moves_text_caret_and_paints_its_marker() {
    use openapp_platform::WindowId;
    use openapp_widgets::RichDocArea;
    let props = ParagraphProps::default().with_list(ListStyle::Bullet);
    let (mut h, model, handle, root) =
        mounted_cell_with_properties(Some(("item", RichStyle::plain())), "", props);
    let cell = {
        let rt = h.app().runtime(WindowId::MAIN).unwrap();
        let arena = rt.arena();
        let area = (arena.get(root).unwrap() as &dyn std::any::Any)
            .downcast_ref::<RichDocArea>()
            .unwrap();
        area.table_cell_rect_for_test(1, 0, 0).unwrap()
    };
    let owner = h.widget_bounds(root).unwrap();
    let ax = |h: &openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>| {
        let rt = h.app().runtime(WindowId::MAIN).unwrap();
        let arena = rt.arena();
        arena
            .get(root)
            .unwrap()
            .accessibility_text()
            .expect("actual native cell text")
    };
    let before_ax_x = ax(&h).runs[0]
        .bounds
        .expect("prepared native cell AX bounds")[0];
    let before_caret = handle
        .caret_rect_signal()
        .peek()
        .expect("prepared native cell caret");
    let before_frame = h.framebuffer_rgba();
    let dump = |h: &mut openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
                name: &str| {
        if let Some(directory) = std::env::var_os("OPENAPP_RDA_D_EVIDENCE_DIR") {
            let directory = std::path::PathBuf::from(directory);
            std::fs::create_dir_all(&directory).unwrap();
            openapp_widgets_testkit::dump::dump_with_traces(
                h,
                &directory.join(format!("s5-cell-list-{name}")),
                None,
            )
            .expect("evidence dump");
        }
    };
    dump(&mut h, "before");
    h.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key: Key::Tab,
            modifiers: Modifiers::NONE,
            repeat: false,
        }
        .build(),
    );
    h.tick_until_idle();
    let cell_model = model
        .borrow_untracked()
        .block(1)
        .as_table()
        .unwrap()
        .cell_or_default(0, 0);
    assert_eq!(
        cell_model.paras[0].props.list_level, 1,
        "precondition: the actual addressed list command completed"
    );
    let after_caret = handle
        .caret_rect_signal()
        .peek()
        .expect("prepared native indented caret");
    let after_frame = h.framebuffer_rgba();
    dump(&mut h, "after");
    assert!((after_caret.origin.x - before_caret.origin.x - openapp_text::LIST_INDENT).abs() < 0.0001,
        "native cell text/caret must move by the existing list indent: {before_caret:?} -> {after_caret:?}");
    let after_ax_x = ax(&h).runs[0]
        .bounds
        .expect("prepared indented native AX bounds")[0];
    assert!(
        (after_ax_x - before_ax_x - openapp_text::LIST_INDENT).abs() < 0.0001,
        "native AX bounds consume the same paragraph inset exactly once"
    );
    assert_eq!(cell_model.flat_text(), "item");
    assert_eq!(
        model.borrow_untracked().paragraph(0).text().as_str(),
        "unrelated body"
    );
    let ink = |frame: &[u8], level: usize| {
        assert_eq!(
            frame.len(),
            640 * 360 * 4,
            "the actual mounted framebuffer size"
        );
        let x = (owner.origin.x + cell.origin.x + 6.0 + openapp_text::LIST_INDENT * level as f32)
            .ceil() as usize;
        let y = (owner.origin.y + cell.origin.y + 6.0).ceil() as usize;
        // Nested levels use a hollow bullet. Its antialiased outline need
        // not contain an opaque black pixel; compare with the empty gutter
        // on this same selected row instead of assuming a black interior.
        (y..(y + 20).min(360))
            .map(|row| {
                let background = (row * 640 + (x + 27).min(639)) * 4;
                (x + 1..(x + 27).min(640))
                    .filter(|col| {
                        let at = (row * 640 + col) * 4;
                        (0..3).any(|channel| {
                            frame[at + channel].abs_diff(frame[background + channel]) > 24
                        })
                    })
                    .count()
            })
            .sum::<usize>()
    };
    assert!(
        ink(&before_frame, 0) > 0,
        "the initial bullet is real raster ink in its gutter"
    );
    assert_eq!(
        ink(&after_frame, 0),
        0,
        "indentation clears the previous gutter rather than leaving text or a marker behind"
    );
    assert!(
        ink(&after_frame, 1) > 0,
        "the nested bullet is actually painted in the next gutter"
    );
    let point = openapp_geo::Point::new(
        owner.origin.x + cell.origin.x + 6.0 + 2.0 * openapp_text::LIST_INDENT + 1.0,
        owner.origin.y + cell.origin.y + 16.0,
    );
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: point,
            button: openapp_platform::MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build(),
    );
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseUp {
            pos: point,
            button: openapp_platform::MouseButton::Left,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    h.tick_until_idle();
    let (anchor, focus) = ax(&h)
        .selection
        .expect("actual native selection after a real indented text press");
    assert_eq!(
        (anchor.run, anchor.character, focus.run, focus.character),
        (0, 0, 0, 0),
        "hit testing subtracts the same prepared inset before resolving the cell byte"
    );
}
