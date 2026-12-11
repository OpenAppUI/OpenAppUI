//! Actual AboutDialog owner and its published row/action allocations.
use openapp_geo::{
    space::{Committed, Rect},
    Size,
};
use openapp_widget::Runtime;
use openapp_widgets::AboutDialog;

pub struct PublishedCard {
    pub content: Rect<Committed>,
    action_y: f32,
}
impl PublishedCard {
    pub fn action_y(&self) -> f32 {
        assert!(
            self.action_y >= self.content.origin.y
                && self.action_y <= self.content.origin.y + self.content.size.height,
            "published action must remain inside the fitted card"
        );
        self.action_y
    }
}
pub fn mount(
    dialog: AboutDialog,
    viewport: Size,
    content_padding: f32,
) -> (Runtime, PublishedCard) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT_WINDOW: AtomicU64 = AtomicU64::new(0x640200);
    let window = openapp_platform::WindowId::from_raw(
        std::num::NonZeroU64::new(NEXT_WINDOW.fetch_add(1, Ordering::Relaxed)).unwrap(),
    );
    let mut runtime = Runtime::new(window);
    let (id, _) = runtime.arena_mut().insert(Box::new(dialog));
    runtime.set_root(id);
    // Native observation consumes the actual receiving-window viewport, which
    // is published by tick, not bare layout. Retain a real repaint for callers.
    runtime.tick(
        &[],
        viewport,
        &mut openapp_paint::test_support::mock::MockPainter::new(),
    );
    assert!(runtime.mark_root_paint_dirty_window_scoped());
    let children = {
        let arena = runtime.arena();
        let mut children = Vec::new();
        arena
            .get(id)
            .expect("actual AboutDialog owner")
            .children(&mut children);
        assert_eq!(
            children.len(),
            3,
            "inner dialog, OK action and actual clipped row subtree"
        );
        assert_eq!(
            arena.get(children[1]).unwrap().type_name(),
            "Button",
            "actual OK action"
        );
        assert_eq!(
            arena.get(children[2]).unwrap().type_name(),
            "Container",
            "actual row clip owner"
        );
        let mut columns = Vec::new();
        arena.get(children[2]).unwrap().children(&mut columns);
        assert_eq!(columns.len(), 1);
        assert_eq!(arena.get(columns[0]).unwrap().type_name(), "Column");
        let mut rows = Vec::new();
        arena.get(columns[0]).unwrap().children(&mut rows);
        assert!(
            rows.len() >= 2,
            "app and version rows remain real mounted children"
        );
        for row in &rows {
            assert_eq!(arena.get(*row).unwrap().type_name(), "Text");
        }
        vec![children[0], children[1], rows[0], children[2]]
    };
    // Pixel sampling below reads committed child coordinates numerically on
    // this isolated native canvas. Prove that premise from each actual owner,
    // rather than assuming that a future mapping remains identity.
    runtime
        .with_geometry_frame_for_test(id, |frame| {
            for (native, expected) in [
                (
                    openapp_geo::Point::new(0.0, 0.0),
                    openapp_geo::space::Point::<Committed>::new(0.0, 0.0),
                ),
                (
                    openapp_geo::Point::new(1.0, 0.0),
                    openapp_geo::space::Point::<Committed>::new(1.0, 0.0),
                ),
                (
                    openapp_geo::Point::new(0.0, 1.0),
                    openapp_geo::space::Point::<Committed>::new(0.0, 1.0),
                ),
            ] {
                assert_eq!(
                    frame.window_to_committed(native),
                    Some(expected),
                    "native pixel oracle requires the actual child's identity mapping"
                );
            }
        })
        .expect("published AboutDialog frame must exist");
    let bounds = runtime.bounds_for_test_support();
    let first_row = bounds
        .get(children[2])
        .expect("published first template row");
    let action = bounds.get(children[1]).expect("published OK action");
    let rows_band = bounds
        .get(children[3])
        .expect("canonical rows-only clip allocation");
    let clip = {
        let arena = runtime.arena();
        arena
            .get(children[3])
            .unwrap()
            .mapping()
            .resolve(openapp_geo::LayoutDirection::Ltr, rows_band)
            .clip
            .expect("actual rows owner must publish a child clip")
    };
    assert_eq!(
        clip.band, rows_band,
        "clip covers the whole allocated rows band"
    );
    assert_eq!(
        rows_band.origin.y + rows_band.size.height,
        action.origin.y,
        "template clip ends exactly at the action band's top"
    );
    assert!(
        clip.contains(openapp_geo::space::Point::new(
            first_row.origin.x + 1.0,
            first_row.origin.y + 1.0
        )),
        "the real first row stays inside the clip"
    );
    assert!(
        !clip.contains(openapp_geo::space::Point::new(
            action.origin.x + action.size.width * 0.5,
            action.origin.y + action.size.height * 0.5
        )),
        "the real OK action remains outside the row clip"
    );
    // The actual topology above contains only the AboutDialog surface,
    // an identity Container/Column row clip, Text and Button. There are no
    // transform or scroll scopes on these paths.
    // The root basis proof plus each actual child Frame's native rectangle
    // therefore checks the translation-only identity premise for pixel reads.
    for (child, committed) in [(children[2], first_row), (children[1], action)] {
        let native = runtime
            .native_bounds_for_test(child)
            .expect("visible native child allocation");
        assert_eq!(
            (native.origin.x, native.origin.y, native.size),
            (committed.origin.x, committed.origin.y, committed.size),
            "native pixel sampling requires the actual direct-child identity mapping"
        );
    }
    // Structural allocation is an independent oracle for the paint clip. The
    // fitted card surrounds its published row column and action with the same
    // caller-pinned padding; no old 60%-of-window allocation is fabricated.
    let x = first_row.origin.x - content_padding;
    let y = first_row.origin.y - content_padding;
    let content = Rect::new(
        x,
        y,
        first_row.size.width + 2.0 * content_padding,
        action.origin.y + action.size.height + content_padding - y,
    );
    assert!(content.size.width > 0.0 && content.size.height > 0.0);
    assert!(
        action.origin.y > first_row.origin.y,
        "nonempty row band precedes action"
    );
    let card = PublishedCard {
        content,
        action_y: action.origin.y,
    };
    (runtime, card)
}
