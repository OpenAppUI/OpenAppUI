//! Interaction adapter for positional radio/tab choices. Presentation and AX
//! roles belong to each host; the item runtime remains the geometry owner.
use crate::row_cursor::{IndexRows, RowCursor, RowStep};
use openapp_geo::{
    space::{Committed, Rect},
    Orientation,
};
use openapp_widget::{EventCtx, EventResult, UiEvent, Widget};
use std::rc::Rc;

pub(crate) trait ItemChoice: Widget + Sized {
    fn pointer(&self) -> &openapp_widget::ItemPointerState<usize>;
    fn count(&self) -> usize;
    fn rects(&self) -> Rc<[Rect<Committed>]>;
    fn disabled(&self) -> bool;
    fn axis(&self) -> Orientation;
    fn current(&self) -> usize;
    fn choose(&self, index: usize);
    fn wraps(&self) -> bool;
    /// Radio groups consume recognized keys even when no options are present;
    /// empty tab lists let their parent handle them.
    fn accepts_empty_keys(&self) -> bool {
        false
    }
}
pub(crate) fn mount<W: ItemChoice>(view: &W, mount: &openapp_widget::MountCtx<'_>) {
    mount.item_host(
        openapp_widget::ItemHost::new(
            view.pointer(),
            |view: &W| {
                Rc::new(crate::row_keys::PositionKeys(view.count()))
                    as Rc<dyn openapp_widget::RowKeys<usize>>
            },
            |view: &W, _| openapp_widget::ItemGeometry::rects(view.rects()),
        )
        .enabled::<W>(|view, _| !view.disabled()),
    );
}
pub(crate) fn click<W: ItemChoice>(view: &W, key: u64) {
    if view.disabled() {
        return;
    }
    if let Some((index, _)) =
        openapp_widget::row_of_ax_key(&crate::row_keys::PositionKeys(view.count()), key)
    {
        view.choose(index);
    }
}
pub(crate) fn actions<W: ItemChoice>(
    view: &W,
    target: openapp_widget::AxActionTarget,
) -> openapp_widget::AxActionTable<'_> {
    let openapp_widget::AxActionTarget::Item(key) = target else {
        return openapp_widget::AxActionTable::default();
    };
    openapp_widget::AxActionTable::default().click(move |_| click(view, key))
}
pub(crate) fn step<W: ItemChoice>(view: &W, step: RowStep) {
    let cursor = RowCursor::bind(
        |_| Some(view.current()),
        |next| {
            if let Some(index) = next {
                view.choose(index);
            }
        },
        view.wraps(),
    );
    cursor.step(&IndexRows(view.count()), step, 1, |_| true);
}
pub(crate) fn handle<W: ItemChoice>(
    view: &W,
    ctx: &EventCtx<'_>,
    event: &UiEvent<Committed>,
) -> EventResult {
    if view.disabled() {
        return EventResult::Ignored;
    }
    match event {
        UiEvent::MouseUp {
            button: openapp_platform::MouseButton::Left,
            ..
        } => {
            if !ctx.press_released_outside() {
                if let Some(index) = view.pointer().peek().hovered {
                    view.choose(index);
                    return EventResult::Handled;
                }
            }
            EventResult::Ignored
        }
        UiEvent::KeyDown { key, repeat, .. } => {
            // A held arrow keeps stepping; a held Space or Enter chooses once.
            if let Some(direction) =
                RowStep::for_axis_key(&ctx.direction().horizontal_key(key), view.axis())
            {
                if view.count() == 0 && !view.accepts_empty_keys() {
                    return EventResult::Ignored;
                }
                step(view, direction);
                return EventResult::Handled;
            }
            if !*repeat && crate::control_activation::ActivationKeys::SpaceEnter.accepts(key) {
                view.choose(view.current());
                return if view.count() == 0 && !view.accepts_empty_keys() {
                    EventResult::Ignored
                } else {
                    EventResult::Handled
                };
            }
            EventResult::Ignored
        }
        _ => EventResult::Ignored,
    }
}
/// Hosts supply role-specific state and their prepared bounds. Key packaging is
/// identical for radio and tab choices, including the empty collection gate.
pub(crate) fn accessibility_items(
    count: usize,
    mut item: impl FnMut(usize) -> (openapp_a11y::AccessibilityNode, Option<[f32; 4]>),
) -> Option<openapp_a11y::AxItemCollection> {
    if count == 0 {
        return None;
    }
    let keys = crate::row_keys::PositionKeys(count);
    let items = (0..count).filter_map(|index| {
        let (node, rect) = item(index);
        openapp_widget::ax_item(&keys, &index, node, rect)
    });
    Some(openapp_widget::ax_items(&keys, items))
}
