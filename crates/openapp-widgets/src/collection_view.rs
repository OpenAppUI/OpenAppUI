//! A virtualized gallery using the existing selectable native-item collection
//! engine. This alias follows TreeGrid's composition: there is no second mount,
//! selection, scroll or accessibility publisher.
use crate::ListView;
use openapp_model::{ListModel, Selection};
use openapp_signals::ReadSignal;
use openapp_widget::{ItemState, Widget};
use std::hash::Hash;

/// Responsive, keyed tiles on the ListView engine. Use `collection_view` to
/// construct with live item templates; ListView's styling/scroll builders apply.
pub type CollectionView<M, W, K = usize> = ListView<M, W, K>;

/// Construct a gallery over any local or paged ListModel. Each mounted tile
/// receives a read-only live item; None means its record was removed. Binding
/// this projection into native editors is application policy, so unrelated page
/// arrivals never reset a draft. Defaults: 160px minimum width/height, 12px gap.
/// `selection` is a `Signal<Selection<K>>` or any binding to one, as
/// [`ListView::selection`] takes.
pub fn collection_view<M, W, K>(
    model: M,
    selection: impl Into<openapp_signals::SignalBinding<Selection<K>>>,
    key: impl Fn(&M::Item) -> K + 'static,
    template: impl Fn(ReadSignal<Option<M::Item>>, ReadSignal<ItemState>) -> W + 'static,
) -> CollectionView<M, W, K>
where
    M: ListModel,
    M::Item: Clone + 'static,
    W: Widget,
    K: Clone + Eq + Hash + Send + Sync + 'static,
{
    ListView::new_live(model, template)
        .selection(selection, key)
        .tile_size(160.0, 160.0, 12.0)
}

pub(crate) fn spatial_target(
    key: &openapp_platform::Key,
    modifiers: openapp_platform::Modifiers,
    rtl: bool,
    current: Option<usize>,
    count: usize,
    columns: usize,
    page_rows: usize,
) -> Option<usize> {
    use openapp_platform::Key;
    if count == 0 {
        return None;
    }
    let columns = columns.max(1);
    let last = count - 1;
    let index = current.unwrap_or(0).min(last);
    let global = modifiers.is_accelerator_chord(crate::editor::caret_edit::nav_platform());
    let target = match key {
        Key::ArrowLeft if rtl => index.saturating_add(1),
        Key::ArrowRight if rtl => index.saturating_sub(1),
        Key::ArrowLeft => index.saturating_sub(1),
        Key::ArrowRight => index.saturating_add(1),
        Key::ArrowUp => index.saturating_sub(columns),
        Key::ArrowDown => index.saturating_add(columns),
        Key::Home if global => 0,
        Key::End if global => last,
        Key::Home => index / columns * columns,
        Key::End => (index / columns + 1)
            .saturating_mul(columns)
            .saturating_sub(1),
        Key::PageUp => index.saturating_sub(page_rows.max(1).saturating_mul(columns)),
        Key::PageDown => index.saturating_add(page_rows.max(1).saturating_mul(columns)),
        _ => return None,
    };
    Some(if current.is_none() {
        0
    } else {
        target.min(last)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use openapp_platform::{Key, Modifiers};
    #[test]
    fn spatial_targets_match_visual_rows_rtl_and_partial_last_row() {
        let go =
            |key, rtl, current| spatial_target(&key, Modifiers::NONE, rtl, Some(current), 11, 4, 3);
        assert_eq!(go(Key::ArrowDown, false, 7), Some(10));
        assert_eq!(go(Key::Home, false, 6), Some(4));
        assert_eq!(go(Key::End, false, 9), Some(10));
        assert_eq!(go(Key::ArrowRight, true, 5), Some(4));
        assert_eq!(go(Key::ArrowLeft, true, 5), Some(6));
        assert_eq!(go(Key::PageUp, false, 10), Some(0));
        assert_eq!(
            spatial_target(&Key::ArrowDown, Modifiers::NONE, false, None, 0, 0, 0),
            None
        );
    }
}
