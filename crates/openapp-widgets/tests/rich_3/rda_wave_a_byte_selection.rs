//! S2 native AT selection must address cell bytes and seat the insertion point.
use super::rda_wave_a_story_session::{cell_text, mounted_cell_with_seed};
use openapp_a11y::AxTextPosition;
use openapp_platform::WindowId;
use openapp_text::RichStyle;

fn select(
    harness: &mut openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    anchor: usize,
    focus: usize,
) {
    let runtime = harness.app_mut().runtime_mut(WindowId::MAIN).unwrap();
    let root = runtime.root().unwrap();
    crate::common::queue_ax_selection(
        runtime,
        root,
        AxTextPosition::new(0, anchor),
        AxTextPosition::new(0, focus),
    );
    for _ in 0..2 {
        harness.tick();
    }
}

#[test]
fn basic_at_cell_selection_seats_the_focus_and_replaces_exact_bytes() {
    let (mut harness, model, handle, _) =
        mounted_cell_with_seed(Some(("a\u{301}bc", RichStyle::plain())), "");
    select(&mut harness, 1, 2);
    {
        let h = &mut harness;
        let text: &str = "X";
        h.dispatch_event(&openapp_platform::input_recipe::TextInput { text: text.into() }.build());
        h.tick();
    };
    assert_eq!(cell_text(&model), "a\u{301}Xc");
    assert_eq!(
        model.borrow_untracked().paragraph(0).text().as_str(),
        "unrelated body"
    );
    assert!(handle.active_cell().is_some());
}

#[test]
fn oversized_packed_cell_selection_uses_the_real_native_ax_chunks() {
    let cluster = format!("e{}", "\u{301}".repeat(140));
    let text = format!("{cluster}Z");
    let (mut harness, model, handle, _) =
        mounted_cell_with_seed(Some((&text, RichStyle::plain())), "");
    let content = {
        let runtime = harness.app().runtime(WindowId::MAIN).unwrap();
        runtime
            .arena()
            .get(runtime.root().unwrap())
            .unwrap()
            .accessibility_text()
            .unwrap()
    };
    assert_eq!(content.runs.len(), 1);
    assert_eq!(
        content.runs[0].character_lengths,
        [255, 26, 1],
        "actual cell publication splits the oversized grapheme"
    );
    select(&mut harness, 2, 3);
    {
        let h = &mut harness;
        let text: &str = "Y";
        h.dispatch_event(&openapp_platform::input_recipe::TextInput { text: text.into() }.build());
        h.tick();
    };
    assert_eq!(cell_text(&model), format!("{cluster}Y"), "native AT selected Z after both packed pieces; replacement must preserve the preceding cluster");
    assert_eq!(
        model.borrow_untracked().paragraph(0).text().as_str(),
        "unrelated body"
    );
    assert!(handle.active_cell().is_some());
}

#[test]
fn outbound_cell_caret_counts_published_pieces_at_the_story_end() {
    let text = format!("e{}Z", "\u{301}".repeat(140));
    let (mut harness, _model, _handle, _) =
        mounted_cell_with_seed(Some((&text, RichStyle::plain())), "");
    harness.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key: openapp_platform::Key::End,
            modifiers: Default::default(),
            repeat: false,
        }
        .build(),
    );
    harness.tick();
    let content = {
        let runtime = harness.app().runtime(WindowId::MAIN).unwrap();
        runtime
            .arena()
            .get(runtime.root().unwrap())
            .unwrap()
            .accessibility_text()
            .unwrap()
    };
    assert_eq!(content.runs[0].character_lengths, [255, 26, 1]);
    let (anchor, focus) = content.selection.unwrap();
    assert_eq!(
        (anchor.run, anchor.character, focus.run, focus.character),
        (0, 3, 0, 3),
        "the end caret follows all published packed pieces"
    );
}
