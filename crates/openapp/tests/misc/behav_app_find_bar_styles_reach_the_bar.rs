//! **An app styles the find bar it opens on ⌘F.**
//!
//! `FindBarStyles` (the bar's panel, fields, buttons and counter) was public
//! with no public consumer: only the per-window runtime took it, and the
//! runtime is not app API. An app could style the bar only by writing its own
//! presenter. The door is `WidgetApp::find_bar_styles`: every window's bar,
//! including bars opened later, takes the parts.
//!
//! The observable is the painted size of the query the user types into the
//! bar's search field: the part's type size reaches paint.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::sync::Once;

use openapp::{
    column, text_field, EditHistory, FindBarStyles, InkSurfaceStyle, WidgetApp, WindowId,
};
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::{Key, Modifiers, Point, Size};
use openapp_test_worker::on_main;

const QUERY_SIZE: f32 = 26.0;

fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(openapp::install_default_factories);
}

fn ticks(harness: &mut HeadlessHarness<WidgetApp>, n: usize) {
    for _ in 0..n {
        let _ = harness.tick();
    }
}

/// The painted type size of the paragraph reading `query` inside the find
/// bar's search field (a full frame: a 1 px viewport change and back repaints
/// every node).
fn painted_query_size(harness: &mut HeadlessHarness<WidgetApp>, query: &str) -> Option<f32> {
    openapp_signals::SignalRuntime::flush();
    let rt = harness
        .app_mut()
        .inner_mut()
        .runtime_mut(WindowId::MAIN)
        .expect("runtime for MAIN");
    let view = Size {
        width: DEFAULT_SIZE.width,
        height: DEFAULT_SIZE.height,
    };
    let mut painter = MockPainter::default();
    rt.tick(
        &[],
        Size {
            width: view.width,
            height: view.height + 1.0,
        },
        &mut painter,
    );
    let mut painter = MockPainter::default();
    rt.tick(&[], view, &mut painter);
    let field =
        rt.find_bar_region_rect_for_test(openapp_widget::FindBarRegion::SearchField, true)?;
    painter
        .paragraph_records
        .iter()
        .filter(|r| {
            r.origin.x >= field.origin.x - 1.0 && r.origin.x < field.origin.x + field.size.width
        })
        .filter_map(|r| r.cache_key.as_ref())
        .find(|k| k.paragraph_inputs_for_test().0 == query)
        .map(|k| k.paragraph_inputs_for_test().2 as f32 / 100.0)
}

fn open_bar_and_type(styles: Option<FindBarStyles>) -> Option<f32> {
    install_defaults();
    let doc = text_field(EditHistory::new(openapp::GapBuffer::from(
        "a haystack".to_string(),
    )))
    .build();
    let app = WidgetApp::new_once(|| WidgetApp::root(column().child(doc)));
    let app = match styles {
        Some(styles) => app.find_bar_styles(styles),
        None => app,
    };
    let mut harness = openapp_widgets_testkit::MountSpec::new(DEFAULT_SIZE)
        .unpainted()
        .install(app);
    ticks(&mut harness, 3);
    let _ = harness.click_at(Point::new(20.0, 12.0));
    ticks(&mut harness, 2);
    let accel = Modifiers::NONE.with_cmd(true).with_accelerator(true);
    let _ = harness.raw_key(Key::Character("f".to_string()), true, accel, None);
    let _ = harness.raw_key(Key::Character("f".to_string()), false, accel, None);
    ticks(&mut harness, 2);
    harness
        .app_mut()
        .inner_mut()
        .runtime_mut(WindowId::MAIN)
        .expect("runtime for MAIN")
        .find_bar_view()
        .expect("fixture: ⌘F surfaces the find bar")
        .set_search_query("a");
    ticks(&mut harness, 3);
    painted_query_size(&mut harness, "a")
}

#[test]
fn the_app_find_bar_styles_reach_the_bar_it_opens() {
    on_main(|| {
        let stock = open_bar_and_type(None)
            .expect("control: the stock bar paints the query in its search field");
        assert_ne!(
            stock, QUERY_SIZE,
            "control: the stock query size is not the probe size"
        );
        let styled = open_bar_and_type(Some(
            FindBarStyles::default()
                .with_search_field(InkSurfaceStyle::new().font_size(QUERY_SIZE)),
        ));
        assert_eq!(
            styled,
            Some(QUERY_SIZE),
            "the search-field part set through WidgetApp::find_bar_styles must reach the bar ⌘F opens"
        );
    });
}
