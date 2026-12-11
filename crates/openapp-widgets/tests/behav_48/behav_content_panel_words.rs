//! `content_panel` shows a catalog word per status unless the app supplies its
//! own, takes reactive overrides, and shows a failed read's diagnostic under
//! the words, without the caller writing a status-to-text closure.
use openapp_geo::Size;
use openapp_signals::Signal;
use openapp_widget::WidgetApp;
use openapp_widgets::*;
use std::time::Duration;

fn ax_text(h: &openapp_platform::headless::HeadlessHarness<WidgetApp>) -> String {
    format!("{:?}", h.ax_walk())
}

#[test]
fn content_panel_words_default_override_and_carry_the_failure_detail() {
    openapp_widgets_testkit::on_main(|| {
        let status = Signal::new(ContentStatus::Loading);
        let empty_words = Signal::new("No records yet".to_owned());
        let mut h = crate::common::mount(
            Size {
                width: 400.0,
                height: 200.0,
            },
            {
                let status = status.clone();
                let empty_words = empty_words.clone();
                move || {
                    content_panel(text("Body"), status.read_only())
                        .empty_text(empty_words)
                        .idle_text("Not started")
                        .ready_text("Up to date")
                }
            },
        );
        let _ = h.advance(Duration::from_millis(16));
        assert!(
            ax_text(&h).contains("Loading…"),
            "a status without an override shows its catalog word: {}",
            ax_text(&h)
        );

        status.set(ContentStatus::Empty);
        let _ = h.advance(Duration::from_millis(16));
        assert!(
            ax_text(&h).contains("No records yet"),
            "the override replaces the catalog word"
        );
        assert!(!ax_text(&h).contains("Nothing here yet"));
        empty_words.set("Still nothing".to_owned());
        let _ = h.advance(Duration::from_millis(16));
        assert!(
            ax_text(&h).contains("Still nothing"),
            "an override is reactive"
        );

        status.set(ContentStatus::Failed {
            message: "offline".into(),
            has_content: false,
        });
        let _ = h.advance(Duration::from_millis(16));
        let failed = ax_text(&h);
        assert!(failed.contains("Could not load"), "{failed}");
        assert!(
            failed.contains("offline"),
            "the diagnostic is shown: {failed}"
        );

        status.set(ContentStatus::Ready);
        let _ = h.advance(Duration::from_millis(16));
        let ready = ax_text(&h);
        assert!(ready.contains("Body"), "content stays mounted");
        assert!(
            ready.contains("Up to date"),
            "`ready_text` gives Ready its words: {ready}"
        );
        status.set(ContentStatus::Idle);
        let _ = h.advance(Duration::from_millis(16));
        assert!(
            ax_text(&h).contains("Not started"),
            "`idle_text` gives Idle its words"
        );
        status.set(ContentStatus::Ready);
        let _ = h.advance(Duration::from_millis(16));
        let ready = ax_text(&h);
        for word in ["Loading…", "Still nothing", "Could not load", "offline"] {
            assert!(
                !ready.contains(word),
                "Ready shows no status words: {ready}"
            );
        }
    });
}

/// The panel is a widget wherever one is expected: as a child with its own
/// size declarations, and boxed by hand (the erased form a `_boxed`
/// constructor takes). Both mount the strip and the content.
#[test]
fn content_panel_mounts_as_a_child_and_boxed_by_hand() {
    openapp_widgets_testkit::on_main(|| {
        let status = Signal::new(ContentStatus::Loading);
        let mut h = crate::common::mount(
            Size {
                width: 400.0,
                height: 400.0,
            },
            {
                let status = status.clone();
                move || {
                    use openapp_widget::Sizable as _;
                    let by_hand: Box<dyn openapp_widget::Widget> = Box::new(
                        content_panel(text("Boxed body"), status.read_only())
                            .loading_text("Boxed loading"),
                    );
                    column()
                        .child(
                            content_panel(text("Child body"), status.read_only())
                                .loading_text("Child loading")
                                .height(160.0),
                        )
                        .child(container().height(160.0).body(by_hand))
                }
            },
        );
        let _ = h.advance(Duration::from_millis(16));
        let seen = ax_text(&h);
        for word in ["Child body", "Child loading", "Boxed body", "Boxed loading"] {
            assert!(seen.contains(word), "`{word}` is mounted: {seen}");
        }
    });
}
