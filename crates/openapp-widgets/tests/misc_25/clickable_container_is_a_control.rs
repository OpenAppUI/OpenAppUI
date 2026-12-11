//! A `Container` that an app subscribes `clicked()` on is a control: the
//! keyboard reaches it (Tab), activates it (Space / Enter), and assistive
//! technology sees a button it can press — the same contract a `Button` has.
//!
//! Before the fix the container took pointer clicks only: it was not a focus
//! target, published no accessibility node, and had no `Accessible` impl, so
//! an app could not even name it (the settings-panel sidebar rows).
//!
//! Keyboard focus paints the Button's focus ring around the row; a pointer
//! click focuses it without one (the focus-visible discipline).
//!
//! Every observable is behavioural except the last test, which reads the
//! public-API baseline for the `Accessible` impl the app needs to name the
//! container (`.accessibility_label(..)`).
use crate::common;
use openapp_geo::{Size, WidgetId};
use openapp_platform::{headless::HeadlessHarness, query::Query, Key};
use openapp_signals::Signal;
use openapp_widget::{Accessible as _, Sizable as _, Styled as _, WidgetApp};
use openapp_widgets::{button, column, container, text};

/// `Before` button, the clickable row (`Inbox`), `After` button. Returns the
/// harness and the activation counter the row's `clicked()` subscriber bumps.
fn mount() -> (HeadlessHarness<WidgetApp>, Signal<u32>) {
    let clicks = Signal::new(0_u32);
    let counter = clicks.clone();
    let app = WidgetApp::new_once(move || {
        let row = container().padding(8.0);
        row.clicked()
            .listen(move |_| counter.set(counter.peek() + 1));
        WidgetApp::root(
            column()
                .child(button("Before"))
                .child(row.body(text("Inbox")))
                .child(button("After")),
        )
    });
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 400.0,
        height: 300.0,
    })
    .install(app);
    let _ = h.now();
    for _ in 0..3 {
        let _ = h.tick();
    }
    (h, clicks)
}

fn button_id(h: &HeadlessHarness<WidgetApp>, name: &str) -> Option<WidgetId> {
    h.find(Query::role(openapp_a11y::AxRole::Button, Some(name)))
        .unique_ax()
        .and_then(|node| node.widget_id())
}

fn row_id(h: &HeadlessHarness<WidgetApp>) -> WidgetId {
    button_id(h, "Inbox").expect(
        "a clickable Container publishes a Button node named by its content (`Inbox`); \
         none was published",
    )
}

// SEAM-TEST-TAXONOMY: cell=D5 × L4; kind=behavioural; mechanism=a clicked()-subscribed Container publishes a button node named by its content child
#[test]
fn a_clickable_container_publishes_a_button_named_by_its_content() {
    common::on_main(|| {
        let (h, _) = mount();
        let id = row_id(&h);
        let hit = h
            .find(Query::role(openapp_a11y::AxRole::Button, Some("Inbox")))
            .unique_ax()
            .unwrap();
        assert!(
            hit.bounds.is_some(),
            "the row's button node carries its frame"
        );
        assert_ne!(Some(id), button_id(&h, "Before"));
    });
}

// SEAM-TEST-TAXONOMY: cell=D5 × L4; kind=behavioural; mechanism=Tab moves focus from the preceding button onto the clickable Container and on to the next button
#[test]
fn tab_reaches_a_clickable_container() {
    common::on_main(|| {
        let (mut h, _) = mount();
        h.press_key(Key::Tab);
        assert_eq!(h.focused_widget(), button_id(&h, "Before"));
        h.press_key(Key::Tab);
        assert_eq!(
            h.focused_widget(),
            Some(row_id(&h)),
            "Tab from `Before` must land on the clickable row"
        );
        h.press_key(Key::Tab);
        assert_eq!(h.focused_widget(), button_id(&h, "After"));
    });
}

// SEAM-TEST-TAXONOMY: cell=D5 × L4; kind=behavioural; mechanism=Space and Enter on the focused clickable Container fire its clicked() event once each
#[test]
fn space_and_enter_activate_a_focused_clickable_container() {
    common::on_main(|| {
        for key in [Key::Space, Key::Enter] {
            let (mut h, clicks) = mount();
            h.press_key(Key::Tab);
            h.press_key(Key::Tab);
            assert_eq!(
                h.focused_widget(),
                Some(row_id(&h)),
                "precondition: the row is focused"
            );
            h.press_key(key.clone());
            h.tick_until_idle();
            assert_eq!(
                clicks.peek(),
                1,
                "{key:?} on the focused row fires clicked() once"
            );
        }
    });
}

// SEAM-TEST-TAXONOMY: cell=D5 × L4; kind=behavioural; mechanism=an assistive-technology press on the clickable Container's node fires clicked()
#[test]
fn assistive_press_activates_a_clickable_container() {
    common::on_main(|| {
        let (mut h, clicks) = mount();
        // The row's Button node, not its `Inbox` text: both carry the name.
        let target = openapp_platform::AxTarget::Widget(row_id(&h));
        let window = h.window_id();
        assert!(
            openapp_platform::App::ax_perform(
                h.app_mut(),
                window,
                target,
                openapp_platform::AxGesture::Press
            ),
            "the row's button node takes an assistive press"
        );
        h.tick_until_idle();
        assert_eq!(
            clicks.peek(),
            1,
            "the screen-reader press fires clicked() once"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D5 × L4; kind=behavioural; mechanism=a pointer click on the row still fires clicked() exactly once (the keyboard arm adds no second activation)
#[test]
fn a_pointer_click_still_fires_once() {
    common::on_main(|| {
        let (mut h, clicks) = mount();
        let id = row_id(&h);
        let bounds = h.widget_bounds(id).expect("row bounds");
        let centre = openapp_geo::Point::new(
            bounds.origin.x + bounds.size.width / 2.0,
            bounds.origin.y + bounds.size.height / 2.0,
        );
        h.click_at(centre);
        h.tick_until_idle();
        assert_eq!(clicks.peek(), 1);
    });
}

/// A plain structural Container (no `clicked()` subscriber, no key claim) stays
/// out of the Tab ring and publishes nothing: the control contract is opt-in
/// by subscribing.
// SEAM-TEST-TAXONOMY: cell=D5 × L4; kind=behavioural; mechanism=Tab skips a Container nobody clicks
#[test]
fn a_plain_container_is_not_a_control() {
    common::on_main(|| {
        let app = WidgetApp::new_once(|| {
            WidgetApp::root(
                column()
                    .child(button("Before"))
                    .child(container().padding(8.0).body(text("Static")))
                    .child(button("After")),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 400.0,
            height: 300.0,
        })
        .install(app);
        h.tick_until_idle();
        h.press_key(Key::Tab);
        h.press_key(Key::Tab);
        assert_eq!(h.focused_widget(), button_id(&h, "After"));
        assert!(button_id(&h, "Static").is_none());
    });
}

/// An icon-only clickable row has no text to be named by: the app names it
/// through the shared `Accessible` builders, and the press still reaches it.
// SEAM-TEST-TAXONOMY: cell=D5 × L4; kind=behavioural; mechanism=accessibility_label on a clickable Container names its button node and an assistive press on that name fires clicked()
#[test]
fn an_app_names_an_icon_only_clickable_container() {
    common::on_main(|| {
        let clicks = Signal::new(0_u32);
        let counter = clicks.clone();
        let app = WidgetApp::new_once(move || {
            let row = container().padding(8.0).accessibility_label("Compose");
            row.clicked()
                .listen(move |_| counter.set(counter.peek() + 1));
            WidgetApp::root(column().child(row.body(container().width(16.0).height(16.0))))
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 400.0,
            height: 300.0,
        })
        .install(app);
        h.tick_until_idle();
        assert!(
            button_id(&h, "Compose").is_some(),
            "the declared name names the row's button"
        );
        h.ax_press("Compose")
            .expect("the named row offers a press action");
        h.tick_until_idle();
        assert_eq!(clicks.peek(), 1);
    });
}

/// The app can name a clickable container whose content does not name it (an
/// icon row): `Container` carries the shared `Accessible` builders.
#[test]
fn container_implements_accessible() {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../api/openapp.txt");
    let api =
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    assert!(
        api.lines().any(|line| line == "openapp::Container: impl openapp::Accessible for openapp::Container"),
        "the public baseline has no `impl Accessible for Container`: an app cannot name or hide a container"
    );
}

/// `Before` button and the clickable row (`Inbox`), stacked with room on their
/// left for the ring band.
fn mount_inset() -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new_once(|| {
        let inbox = container().padding(8.0);
        inbox.clicked().listen(|_| {});
        WidgetApp::root(
            column().child(openapp_widgets::spacer_of(24.0)).child(
                openapp_widgets::row()
                    .child(openapp_widgets::spacer_of(24.0))
                    .child(
                        column()
                            .gap(24.0)
                            .child(button("Before"))
                            .child(inbox.body(text("Inbox"))),
                    ),
            ),
        )
    });
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 400.0,
        height: 300.0,
    })
    .install(app);
    h.tick_until_idle();
    h
}

/// The pixel inside the stock ring band, left of `id`'s bounds at its
/// vertical middle (the band spans `offset .. offset + width` outside).
fn ring_band(h: &mut HeadlessHarness<WidgetApp>, id: WidgetId) -> [u8; 3] {
    let theme = openapp_style::Theme::light();
    let ring = openapp_style::defaults::focus_outline(&theme).resolve(&theme);
    let r = h.widget_bounds(id).expect("the widget has bounds");
    let x = r.origin.x.floor() - (ring.offset + ring.width * 0.5).ceil();
    let y = (r.origin.y + r.size.height * 0.5).floor();
    let (w, _) = h.physical_size();
    let rgba = h.framebuffer_rgba();
    let o = ((y as usize) * w as usize + x as usize) * 4;
    [rgba[o], rgba[o + 1], rgba[o + 2]]
}

fn close(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 2)
}

// SEAM-TEST-TAXONOMY: cell=D5 × L4; kind=behavioural; mechanism=Tab focuses the clickable Container and its ring band shows the same ring pixels a Tab-focused Button shows; a pointer click focuses it with no ring
#[test]
fn keyboard_focus_rings_a_clickable_container_like_a_button() {
    common::on_main(|| {
        let mut h = mount_inset();
        let row = row_id(&h);
        let before = button_id(&h, "Before").expect("the Before button");
        let row_rest = ring_band(&mut h, row);
        let before_rest = ring_band(&mut h, before);

        h.press_key(Key::Tab);
        h.tick_until_idle();
        assert_eq!(h.focused_widget(), Some(before));
        let button_ring = ring_band(&mut h, before);
        assert!(
            !close(button_ring, before_rest),
            "fixture: a Tab-focused Button paints its ring"
        );

        h.press_key(Key::Tab);
        h.tick_until_idle();
        assert_eq!(
            h.focused_widget(),
            Some(row),
            "Tab lands on the clickable row"
        );
        let got = ring_band(&mut h, row);
        assert!(
            close(got, button_ring),
            "keyboard focus must paint the Button's ring around the row: got {got:?}, the Button's ring {button_ring:?}, at rest {row_rest:?}"
        );
        openapp_widgets_testkit::dump(&mut h, "clickable-container-keyboard-ring")
            .expect("frame dump");
    });
}

// SEAM-TEST-TAXONOMY: cell=D5 × L4; kind=behavioural; mechanism=a pointer click focuses the clickable Container and its ring band keeps its resting pixels
#[test]
fn a_pointer_click_focuses_a_clickable_container_without_a_ring() {
    common::on_main(|| {
        let mut h = mount_inset();
        let row = row_id(&h);
        let row_rest = ring_band(&mut h, row);
        let r = h.widget_bounds(row).expect("the row has bounds");
        h.click_at(openapp_geo::Point::new(
            r.origin.x + r.size.width * 0.5,
            r.origin.y + r.size.height * 0.5,
        ));
        h.tick_until_idle();
        assert_eq!(
            h.focused_widget(),
            Some(row),
            "fixture: the click focuses the row"
        );
        let got = ring_band(&mut h, row);
        assert!(
            close(got, row_rest),
            "a pointer-focused row shows no ring: got {got:?}, at rest {row_rest:?}"
        );
    });
}
