//! Card `w7-15a` — a reveal CHAINS outward through nested viewports, and the
//! engine owns the own-viewport reveal and the viewport keys.
//!
//! **(b) The chained reveal.** The reveal walk used to stop at the nearest
//! enclosing viewport (`reveal_in_nearest_viewport`, "nearest-only") because
//! the inner viewport's post-scroll offset was thought to be a later frame's
//! fact. It is not: the inner reveal writes the offset synchronously, so the
//! rect the target now occupies inside the inner viewport's BOX is known in
//! the same walk and can be revealed in the next viewport out. Fixture: an
//! inner 200 px viewport placed BELOW the outer viewport's fold, holding a
//! focusable button below ITS fold. Focusing the button must bring it on
//! screen: the inner viewport scrolls, AND the outer one scrolls its inner box
//! into view. Ltr and Rtl.
//!
//! The opposite shape stays pinned by
//! `behav_scroll_focus_into_view::b4_*`: an inner viewport already inside the
//! outer one leaves the outer at rest (the box-relative rect is visible).
//!
//! **(c), (d) — the doors.** `MountedNode::reveal_content` (a rect of the
//! node's OWN viewport content: a painted row, line or cell) and
//! `ScrollViewport::keyboard()` (the engine's PageUp / PageDown / Home / End
//! / arrows after the host leaves the key `Ignored`). Source-presence arms
//! (the AP#15 idiom) until they exist; their behaviour legs land with them.
//! (The reset door is the controller's existing clamped `scroll_to_top` /
//! `scroll_to_bottom` — no second name for it.)
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::space::{Committed, Content, Rect};
use openapp_geo::{LayoutDirection, Size};
use openapp_platform::{EventResult, Key, UiEvent};
use openapp_widget::{
    EdgePolicy, EventCtx, MountCtx, MountedNode, PaintCtx, Renderable, ScrollAxes, ScrollViewport,
    Sizable, Widget, WidgetHandle,
};
use openapp_widgets::{button, column, container, scroll_area, spacer_of, ScrollController};

use crate::common;
use common::on_main;

const WINDOW: Size = Size {
    width: 300.0,
    height: 200.0,
};

/// The outer viewport is the 200 px window; its content is a 600 px spacer,
/// then a 200 px box holding the INNER viewport (an 800 px spacer, then the
/// button), then 1000 px more. Both start at offset 0: the inner box is below
/// the outer fold and the button below the inner one.
fn nested(
    dir: LayoutDirection,
) -> (
    openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    ScrollController,
    ScrollController,
) {
    let inner = ScrollController::new();
    let outer = ScrollController::new();
    let (ic, oc) = (inner.clone(), outer.clone());
    let mut h = common::mount(WINDOW, move || {
        scroll_area(
            column()
                .child(spacer_of(600.0))
                .child(
                    container().height(200.0).body(
                        scroll_area(column().child(spacer_of(800.0)).child(button("Deep")))
                            .with_controller(ic),
                    ),
                )
                .child(spacer_of(1000.0)),
        )
        .with_controller(oc)
    });
    let window = h.window_id();
    h.app_mut().set_layout_direction(window, dir);
    h.tick_until_idle();
    (h, inner, outer)
}

fn deep_button(
    h: &mut openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
) -> openapp_geo::WidgetId {
    let window = h.window_id();
    let runtime = h
        .app_mut()
        .runtime_mut(window)
        .expect("the harness window's runtime");
    let ids = runtime.find(openapp_platform::query::Query::type_name("Button"));
    assert_eq!(ids.len(), 1, "one button in the fixture");
    ids[0]
}

fn assert_on_screen(
    h: &openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    id: openapp_geo::WidgetId,
    inner: &ScrollController,
    outer: &ScrollController,
    case: &str,
) {
    // `widget_bounds` is the on-screen WINDOW rect: every ancestor offset
    // applied and every ancestor clip intersected — a button scrolled out of
    // any viewport has an empty rect.
    let rect = h.widget_bounds(id).expect("the button is laid out");
    let (i, o) = (inner.offset_signal().get().y, outer.offset_signal().get().y);
    assert!(
        i > 0.0,
        "{case}: the inner viewport reveals the button (inner offset.y {i})"
    );
    assert!(
        rect.size.height > 0.0 && rect.origin.y >= -0.5 && rect.origin.y + rect.size.height <= WINDOW.height + 0.5,
        "{case}: the button must be ON SCREEN after the reveal — the outer viewport has to bring the \
         inner box into view (inner offset.y {i}, outer offset.y {o}, on-screen rect {rect:?}); \
         a nearest-only walk leaves the outer at 0 and the button clipped away below the fold"
    );
}

#[test]
fn focusing_a_field_in_an_inner_viewport_below_the_outer_fold_brings_it_on_screen() {
    on_main(|| {
        for dir in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let (mut h, inner, outer) = nested(dir);
            let id = deep_button(&mut h);
            let window = h.window_id();
            h.app_mut()
                .runtime_mut(window)
                .expect("the runtime")
                .focus_mut()
                .focus(WidgetHandle::<dyn Widget>::from_id(id));
            h.tick_until_idle();
            assert_on_screen(&h, id, &inner, &outer, &format!("focus door, {dir:?}"));
        }
    });
}

#[test]
fn the_source_carries_the_own_viewport_reveal_and_the_engine_keys() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../openapp-widget/src/");
    let mounted =
        std::fs::read_to_string(format!("{root}mounted_node.rs")).expect("mounted_node.rs");
    let viewport =
        std::fs::read_to_string(format!("{root}scroll_viewport.rs")).expect("scroll_viewport.rs");
    let mut missing = Vec::new();
    if !mounted.contains("pub fn reveal_content(") {
        missing.push("openapp-widget/src/mounted_node.rs: `MountedNode::reveal_content(Rect<Content>)` — the one clamped own-viewport reveal (G1)");
    }
    if !viewport.contains("pub fn keyboard(") {
        missing.push("openapp-widget/src/scroll_viewport.rs: `ScrollViewport::keyboard()` — the engine's viewport keys after the host leaves them Ignored (G3)");
    }
    assert!(
        missing.is_empty(),
        "w7-15a engine doors missing:\n  {}",
        missing.join("\n  ")
    );
}

/// A host that paints its own 2000 px content (rows that are not nodes) in a
/// 200 px viewport it declares — the shape of a dropdown, a list, a sheet.
struct Host {
    scroll: ScrollController,
    keys: bool,
    consumes_page_down: bool,
    node: Rc<Cell<Option<MountedNode>>>,
}
impl Renderable for Host {
    fn paint(&self, _: &mut PaintCtx<'_>, _: Rect<Committed>) {}
}
impl Widget for Host {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 100.0,
            height: 200.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "W715Host"
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn handle(&self, _: &mut EventCtx<'_>, event: &UiEvent<Committed>) -> EventResult {
        match event {
            UiEvent::KeyDown {
                key: Key::PageDown, ..
            } if self.consumes_page_down => EventResult::Handled,
            _ => EventResult::Ignored,
        }
    }
    fn mount(&self, mount: &MountCtx<'_>) {
        let mut viewport =
            ScrollViewport::new(&self.scroll, ScrollAxes::Vertical, EdgePolicy::Chain)
                .extent::<Host>(|_, _, _| Size {
                    width: 100.0,
                    height: 2000.0,
                });
        if self.keys {
            viewport = viewport.keyboard();
        }
        mount.scroll_viewport(viewport);
        self.node.set(Some(mount.mounted_node()));
    }
}

fn host(
    keys: bool,
    consumes_page_down: bool,
) -> (Host, ScrollController, Rc<Cell<Option<MountedNode>>>) {
    let scroll = ScrollController::new();
    let node = Rc::new(Cell::new(None));
    (
        Host {
            scroll: scroll.clone(),
            keys,
            consumes_page_down,
            node: Rc::clone(&node),
        },
        scroll,
        node,
    )
}

/// (c) A painted row of the host's OWN viewport, revealed from outside through
/// `MountedNode::reveal_content`: the host scrolls it into its body, and the
/// outer viewport (the host sits below its fold) brings the host into view. A
/// second reveal of the now-visible row moves nothing. Ltr and Rtl.
#[test]
fn reveal_content_scrolls_the_hosts_own_viewport_and_chains_outward() {
    on_main(|| {
        for dir in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let (widget, inner, node) = host(false, false);
            let outer = ScrollController::new();
            let oc = outer.clone();
            let mut h = common::mount(WINDOW, move || {
                scroll_area(
                    column()
                        .child(spacer_of(600.0))
                        .child(container().height(200.0).body(widget))
                        .child(spacer_of(1000.0)),
                )
                .with_controller(oc)
            });
            let window = h.window_id();
            h.app_mut().set_layout_direction(window, dir);
            h.tick_until_idle();
            let node = node.take().expect("the host mounted");
            node.reveal_content(Rect::<Content>::new(0.0, 1500.0, 100.0, 20.0));
            h.tick_until_idle();
            let (i, o) = (inner.offset_signal().get().y, outer.offset_signal().get().y);
            assert!(
                (i - 1320.0).abs() <= 0.5,
                "{dir:?}: the row 1500..1520 shows at the bottom of the host's 200 px body (inner offset.y {i})"
            );
            assert!(
                (o - 600.0).abs() <= 0.5,
                "{dir:?}: the outer viewport brings the host's box (600..800) into its 200 px window (outer offset.y {o})"
            );
            node.reveal_content(Rect::<Content>::new(0.0, 1500.0, 100.0, 20.0));
            h.tick_until_idle();
            assert_eq!(
                (inner.offset_signal().get().y, outer.offset_signal().get().y),
                (i, o),
                "{dir:?}: a reveal of a visible row moves nothing"
            );
        }
    });
}

/// (d) A `keyboard()` viewport scrolls one body height on PageDown when its
/// handle leaves the key `Ignored`, to the end on End, back on Home; a host
/// that consumes PageDown itself keeps the engine out.
#[test]
fn a_keyboard_viewport_scrolls_on_the_keys_its_handle_leaves_ignored() {
    on_main(|| {
        for (consumes, expect_page) in [(false, 200.0), (true, 0.0)] {
            let (widget, scroll, _) = host(true, consumes);
            let mut h = common::mount(WINDOW, move || widget);
            let window = h.window_id();
            let id = h
                .app_mut()
                .runtime_mut(window)
                .expect("the runtime")
                .find(openapp_platform::query::Query::type_name("W715Host"))[0];
            h.app_mut()
                .runtime_mut(window)
                .expect("the runtime")
                .focus_mut()
                .focus(WidgetHandle::<dyn Widget>::from_id(id));
            h.tick_until_idle();
            h.press_key(Key::PageDown);
            h.tick_until_idle();
            let y = scroll.offset_signal().get().y;
            assert!(
                (y - expect_page).abs() <= 0.5,
                "PageDown (handle consumes it: {consumes}) → offset.y {expect_page}, got {y}"
            );
            if !consumes {
                h.press_key(Key::End);
                h.tick_until_idle();
                assert!(
                    (scroll.offset_signal().get().y - 1800.0).abs() <= 0.5,
                    "End → the last page (1800)"
                );
                h.press_key(Key::Home);
                h.tick_until_idle();
                assert!(
                    scroll.offset_signal().get().y.abs() <= 0.5,
                    "Home → the top"
                );
            }
        }
    });
}
