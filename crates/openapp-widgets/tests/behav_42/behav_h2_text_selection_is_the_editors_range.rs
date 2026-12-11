//! Heat 2 lane C — hunt U6-7 (RED-first, compile-gated until the door lands).
//!
//! A `.selectable(true)` Text under an uppercase transform (`ß` → `SS`, the
//! display is longer than the model in characters) over `"aßé日本z"`, dragged
//! BACKWARDS from past the end of the line into its first word:
//!
//! 1. the app's `Signal<Option<Range<usize>>>` holds a NORMALIZED range
//!    (`lo < hi`) in MODEL Unicode scalar values: it ends at the model's
//!    character count (the drag began past the end) and starts inside the
//!    line, and `content.chars().skip(lo).take(hi - lo)` is exactly what a
//!    Cmd+C of the same selection copies (the display→model map the copy path
//!    already owns);
//! 2. the published AX tree carries TextRun children for the Text, and its
//!    `text_selection` covers exactly that range (consumer USV indices and
//!    text).
//!
//! RED at base: `Text::selection` takes `Signal<Option<(usize, usize)>>` (an
//! unordered display-byte pair: a backward drag stores `(hi, lo)`, and under
//! the fold the bytes do not index the model), and Text publishes no
//! `accessibility_text` — this module does not compile until the U6-7 commit
//! registers it.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::ops::Range;

use openapp_geo::{Point, Size};
use openapp_platform::clipboard::with_mock_backend;
use openapp_platform::{Clipboard, Key, Modifiers};
use openapp_signals::{Signal, SignalScope};
use openapp_style::TextTransform;
use openapp_widgets::{text, Styled as _};
use openapp_widgets_testkit::{mount, on_main};

const WIN: Size = Size {
    width: 360.0,
    height: 40.0,
};
const CONTENT: &str = "aßé日本z";

fn find_text_node<'a>(n: accesskit_consumer::Node<'a>) -> Option<accesskit_consumer::Node<'a>> {
    if n.supports_text_ranges() {
        return Some(n);
    }
    n.children().find_map(find_text_node)
}

#[test]
fn a_backward_drag_under_a_fold_reads_as_a_normalized_model_usv_range_in_signal_and_ax() {
    on_main(|| {
        with_mock_backend(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                let selection: Signal<Option<Range<usize>>> = Signal::new(None);
                let bound = selection.clone();
                let mut h = mount(WIN, move || {
                    text(CONTENT)
                        .selection(bound)
                        .text_transform(TextTransform::Uppercase)
                });
                let y = 10.0;
                // Backwards: from past the end of the line into its first word.
                let _ = h.drag(Point::new(WIN.width - 4.0, y), Point::new(20.0, y), 6);
                let _ = h.tick();

                let chars = CONTENT.chars().count();
                let range = selection.peek().expect("a drag over the text selects");
                assert!(
                    range.start < range.end,
                    "the binding is normalized (lo < hi): {range:?}"
                );
                assert_eq!(
                    range.end, chars,
                    "the drag began past the end: the range ends at the MODEL char count"
                );
                assert!(range.start > 0, "the drag ended inside the line: {range:?}");
                let dragged: String = CONTENT
                    .chars()
                    .skip(range.start)
                    .take(range.end - range.start)
                    .collect();

                // The copy path's own display→model map is the oracle for the dragged span.
                let _ = Clipboard::set_text("__U6_7_SENTINEL__");
                let _ = h.chord(
                    Modifiers::NONE.with_accelerator(true),
                    Key::Character("c".to_string()),
                );
                assert_eq!(
                    Clipboard::get_text().unwrap_or_default(),
                    dragged,
                    "the USV range indexes the model text the user dragged over"
                );

                let window = h.window_id();
                let update = h
                    .app()
                    .runtime(window)
                    .unwrap()
                    .publish_full_ax_tree()
                    .into_accesskit();
                let runs = update
                    .nodes
                    .iter()
                    .filter(|(_, n)| n.role() == accesskit::Role::TextRun)
                    .count();
                assert!(
                    runs >= 1,
                    "a selectable Text publishes TextRun children (accessibility_text)"
                );
                let tree = accesskit_consumer::Tree::new(update, true);
                let node =
                    find_text_node(tree.state().root()).expect("the Text supports text ranges");
                let published = node
                    .text_selection()
                    .expect("the Text publishes its selection");
                assert_eq!(
                    published.text(),
                    dragged,
                    "the AX selection reads the dragged model text"
                );
                assert_eq!(
                    (
                        published.start().to_global_usv_index(),
                        published.end().to_global_usv_index()
                    ),
                    (range.start, range.end),
                    "the AX selection is the binding's range"
                );
            });
        });
    });
}
