//! `content_panel`'s status strip: its words and a failure's diagnostic are
//! polite live regions, and the strip grows with what it shows instead of
//! spilling over the content under it.
use openapp_a11y::AxLiveRegion;
use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::*;
use std::time::Duration;

/// The published node whose name is exactly `name`.
fn named(h: &HeadlessHarness<WidgetApp>, name: &str) -> openapp_platform::AxHit {
    h.ax_walk()
        .into_iter()
        .find(|hit| hit.node.name.as_deref() == Some(name))
        .unwrap_or_else(|| panic!("no published node named {name:?}: {:?}", h.ax_walk()))
}

#[test]
fn the_status_words_and_the_failure_detail_are_polite_live_regions() {
    openapp_widgets_testkit::on_main(|| {
        let status = Signal::new(ContentStatus::Loading);
        let mut h = crate::common::mount(
            Size {
                width: 400.0,
                height: 300.0,
            },
            {
                let status = status.clone();
                move || content_panel(text("Body"), status.read_only())
            },
        );
        let _ = h.advance(Duration::from_millis(16));
        assert_eq!(
            named(&h, "Loading…").node.state.live_region,
            Some(AxLiveRegion::Polite),
            "the status words are spoken when they change"
        );

        status.set(ContentStatus::Refreshing);
        let _ = h.advance(Duration::from_millis(16));
        assert_eq!(
            named(&h, "Refreshing…").node.state.live_region,
            Some(AxLiveRegion::Polite)
        );

        status.set(ContentStatus::Failed {
            message: "offline".into(),
            has_content: false,
        });
        let _ = h.advance(Duration::from_millis(16));
        for words in ["Could not load", "offline"] {
            assert_eq!(
                named(&h, words).node.state.live_region,
                Some(AxLiveRegion::Polite),
                "`{words}` is spoken when a read fails"
            );
        }
        assert_eq!(
            named(&h, "Body").node.state.live_region,
            None,
            "the content is not part of the status announcement"
        );
    });
}

/// Mount a 400 px panel over `content` (whose first text reads "Body") and
/// check the strip at rest, under a six-line failure, and at rest again.
fn strip_makes_room_for_its_diagnostic<W: openapp_widget::Widget + 'static>(
    content: impl Fn() -> W + 'static,
) {
    let status = Signal::new(ContentStatus::Loading);
    let mut h = crate::common::mount(
        Size {
            width: 400.0,
            height: 400.0,
        },
        {
            let status = status.clone();
            move || content_panel(content(), status.read_only())
        },
    );
    let _ = h.advance(Duration::from_millis(16));
    let top = |h: &HeadlessHarness<WidgetApp>, name: &str| {
        named(h, name).bounds.expect("laid out").origin.y
    };
    let resting = top(&h, "Body");
    assert_eq!(resting, 72.0, "a short status keeps the strip at its 72 px");

    let detail =
        "the server answered with an error\nline two\nline three\nline four\nline five\nline six";
    status.set(ContentStatus::Failed {
        message: detail.into(),
        has_content: false,
    });
    let _ = h.advance(Duration::from_millis(16));
    let message = named(&h, detail).bounds.expect("laid out");
    let message_bottom = message.origin.y + message.size.height;
    assert!(
        message.size.height > 72.0,
        "precondition: the diagnostic alone is taller than the resting strip ({message:?})"
    );
    assert!(
        top(&h, "Body") >= message_bottom,
        "the content starts under the diagnostic (content top {}, diagnostic bottom \
         {message_bottom})",
        top(&h, "Body")
    );

    status.set(ContentStatus::Ready);
    let _ = h.advance(Duration::from_millis(16));
    assert_eq!(top(&h, "Body"), resting, "the strip returns to its 72 px");
}

#[test]
fn a_tall_failure_grows_the_strip_instead_of_covering_the_content() {
    openapp_widgets_testkit::on_main(|| strip_makes_room_for_its_diagnostic(|| text("Body")));
}

#[test]
fn content_taller_than_the_panel_does_not_squeeze_the_strip() {
    openapp_widgets_testkit::on_main(|| {
        strip_makes_room_for_its_diagnostic(|| {
            column()
                .child(text("Body"))
                .child(container().height(2000.0).body(text("far below")))
        });
    });
}
