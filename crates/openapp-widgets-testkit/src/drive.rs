//! Interaction through the receiving window's production dispatcher.
//! Gesture methods already paint one frame; do not tick a second time here.
use openapp_geo::{Point, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_widget::{Visibility, Widget, WidgetApp};

fn target(h: &HeadlessHarness<WidgetApp>, id: WidgetId) -> Point {
    let window = h.window_id();
    let runtime = h
        .app()
        .runtime(window)
        .unwrap_or_else(|| panic!("drive: missing receiving window {window:?}"));
    assert!(
        runtime.arena().get(id).is_some(),
        "drive: no live target {id:?} in {window:?}"
    );
    assert_eq!(
        runtime.arena().visibility(id),
        Visibility::Shown,
        "drive: target {id:?} is not shown in {window:?}"
    );
    let rect = h
        .widget_bounds(id)
        .unwrap_or_else(|| panic!("drive: target {id:?} has no committed bounds in {window:?}"));
    assert!(
        rect.origin.x.is_finite()
            && rect.origin.y.is_finite()
            && rect.size.width.is_finite()
            && rect.size.height.is_finite()
            && rect.size.width > 0.0
            && rect.size.height > 0.0,
        "drive: target {id:?} has unusable bounds {rect:?} in {window:?}"
    );
    let x = rect.origin.x;
    let y = rect.origin.y;
    let w = rect.size.width;
    let ht = rect.size.height;
    let inset = (w.min(ht) * 0.01).min(1.0);
    let points = [
        Point::new(x + w * 0.5, y + ht * 0.5),
        Point::new(x + inset, y + inset),
        Point::new(x + w - inset, y + inset),
        Point::new(x + inset, y + ht - inset),
        Point::new(x + w - inset, y + ht - inset),
    ];
    points.into_iter().find(|point|h.hit_chain(*point).first().is_some_and(|hit|hit.widget==id))
        .unwrap_or_else(||panic!("drive: no probed point actually hits target {id:?} in {window:?}; drive its visible recipient instead"))
}
fn produced(
    h: &HeadlessHarness<WidgetApp>,
    id: WidgetId,
    bit: openapp_widget::PseudoBits,
    name: &str,
) {
    let window = h.window_id();
    assert_ne!(h.app().runtime(window).expect("receiving runtime").arena().pseudo_state_bits(id)&bit,0,
        "drive::{name}: production input did not produce its state on {id:?} in {window:?}; inspect the accepting recipient instead of poking a bit");
}
/// Move the pointer onto a point that actually hits the target and paint one frame.
pub fn hover(h: &mut HeadlessHarness<WidgetApp>, id: WidgetId) {
    let pos = target(h, id);
    h.mouse_move(pos);
    produced(h, id, openapp_widget::pseudo::HOVER, "hover");
}
/// Hold the left pointer button down on the target; no release is sent.
pub fn hold(h: &mut HeadlessHarness<WidgetApp>, id: WidgetId) {
    let pos = target(h, id);
    h.mouse_down(pos);
    produced(h, id, openapp_widget::pseudo::ACTIVE, "hold");
}
/// Focus a live focusable target through Runtime's production choke point.
/// Focusable framework nodes need not have a published accessibility node.
pub fn focus(h: &mut HeadlessHarness<WidgetApp>, id: WidgetId) {
    let _ = h.now();
    let window = h.window_id();
    let runtime = h
        .app()
        .runtime(window)
        .unwrap_or_else(|| panic!("drive::focus: missing receiving window {window:?}"));
    assert!(
        runtime.arena().get(id).is_some() && runtime.arena().visibility(id) == Visibility::Shown,
        "drive::focus: target must be live and shown in {window:?}"
    );
    assert!(
        runtime.arena().get(id).is_some_and(|w| w.is_focusable()),
        "drive::focus: target {id:?} is not focusable in {window:?}"
    );
    h.app_mut().runtime_mut(window).unwrap().set_focus(Some(id));
    h.tick();
    assert_eq!(
        h.focused_widget(),
        Some(id),
        "drive::focus: production focus transition did not reach its target"
    );
    produced(h, id, openapp_widget::pseudo::FOCUS, "focus");
}
/// Build a real disabled ancestor inside the fixture's existing build scope.
pub fn disabled<W: Widget + 'static>(build: impl FnOnce() -> W) -> openapp_widgets::Container {
    openapp_widgets::container().disabled(true).body(build())
}
