//! A mounted list's rows, observed through the runtime.
//!
//! A ListView / VirtualList row is a MOUNTED node: a detached
//! list (`paint_into_mock`, `prepare_widget_geometry`) mounts none, so a
//! witness over "which rows does the list build / paint" mounts the list in
//! the production runtime and reads its rows here. A fixture row records
//! `(index, its node)` from `Widget::mount`; [`RowMounts::live`] answers with
//! the rows still under the list and their WINDOW rects (the runtime's own
//! committed rect projected through the list's scroll translate), so the
//! oracle is the runtime's geometry, never the list's window math.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{Rect, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_widget::WidgetApp;

/// The node a fixture row is mounted as, read through the one identity door
/// (`MountCtx::publish_id`; the arena clears the publication at severance).
pub fn mount_id(mount: &openapp_widget::MountCtx<'_>) -> WidgetId {
    let publication = openapp_widget::IdPublication::new();
    mount.publish_id(&publication);
    publication
        .read_only()
        .peek()
        .expect("a mount publishes its identity")
}

/// The shared log fixture rows write their mounts into. Clone it into the
/// row template; the clones share one log.
#[derive(Clone, Default)]
pub struct RowMounts(Rc<RefCell<Vec<(usize, WidgetId)>>>);

impl RowMounts {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record that the row for `index` mounted as `id` (call it from the
    /// fixture row's `Widget::mount`).
    pub fn record(&self, index: usize, id: WidgetId) {
        self.0.borrow_mut().push((index, id));
    }

    /// Every mount recorded so far, in mount order (a re-minted index shows
    /// twice).
    pub fn all(&self) -> Vec<(usize, WidgetId)> {
        self.0.borrow().clone()
    }

    /// Forget the recorded mounts (the rows themselves stay mounted).
    pub fn clear(&self) {
        self.0.borrow_mut().clear();
    }

    /// The recorded rows still mounted under `list`, with their window rects,
    /// top to bottom. A row recorded and since dropped is not under the list.
    pub fn live(&self, h: &HeadlessHarness<WidgetApp>, list: WidgetId) -> Vec<(usize, Rect)> {
        let rt = h.app().runtime(h.window_id()).expect("the app's runtime");
        let under: std::collections::HashSet<WidgetId> = rt.descendants(list).into_iter().collect();
        let bounds = rt.bounds_for_test_support();
        let mut rows: Vec<(usize, Rect)> = self
            .0
            .borrow()
            .iter()
            .filter(|(_, id)| under.contains(id))
            .filter_map(|(index, id)| {
                Some((
                    *index,
                    rt.committed_rect_to_window_for_test(*id, bounds.get(*id)?)?,
                ))
            })
            .collect();
        rows.sort_by(|a, b| a.1.origin.y.total_cmp(&b.1.origin.y));
        rows
    }

    /// The live rows a viewer sees: those whose window rect overlaps `list`'s
    /// own rect by more than a hairline, top to bottom.
    pub fn visible(&self, h: &HeadlessHarness<WidgetApp>, list: WidgetId) -> Vec<usize> {
        let frame = h.widget_bounds(list).expect("the list is laid out");
        self.visible_in(h, list, frame)
    }

    /// The live rows whose window rect overlaps the window rect `frame` (a
    /// wrapping scroll area's viewport, for a list its parent scrolls).
    pub fn visible_in(
        &self,
        h: &HeadlessHarness<WidgetApp>,
        list: WidgetId,
        frame: Rect,
    ) -> Vec<usize> {
        let (top, bottom) = (frame.origin.y, frame.origin.y + frame.size.height);
        self.live(h, list)
            .into_iter()
            .filter(|(_, r)| r.origin.y + r.size.height > top + 0.5 && r.origin.y < bottom - 0.5)
            .map(|(index, _)| index)
            .collect()
    }

    /// The index of the live row whose window rect contains window `y`.
    pub fn at(&self, h: &HeadlessHarness<WidgetApp>, list: WidgetId, y: f32) -> Option<usize> {
        self.live(h, list)
            .into_iter()
            .find(|(_, r)| y >= r.origin.y && y < r.origin.y + r.size.height)
            .map(|(index, _)| index)
    }
}
