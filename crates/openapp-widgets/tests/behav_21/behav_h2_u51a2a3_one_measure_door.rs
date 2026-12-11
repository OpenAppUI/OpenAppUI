//! **Heat 2 / U5-1 a2 + a3 — `measure_context` / `intrinsic_size` are the one
//! leaf-size door, over a `MeasureCtx` carrying theme, direction and scale.**
//!
//! COMPILE-GATED: this module names `openapp_widget::MeasureCtx`, the door a2
//! introduces, so it is registered in `main.rs` with the a2 commit.
//!
//! * a2, direction arm — a measure closure observes the window's resolved
//!   direction and device scale (an RTL window at 2× and the LTR 1× control),
//!   reached through both callers: the leaf measure (a Row child) and the
//!   grid-cell content floor (a Grid cell child). No widths are pinned.
//! * a3, behavioural arm — a custom leaf that declares only `intrinsic_size`
//!   is sized through it in every position that formerly fell to the no-hook
//!   fallback (Row child, Grid cell, full-bleed child, window root); since
//!   heat 3 / U5-1 c there is no `Renderable::layout` to consult. Shape-neutral: the
//!   declared size is the floor everywhere and the exact size in a
//!   Start-aligned Row; whether a parent stretches it is the door's policy
//!   (`IntrinsicSize::new` stretches, `IntrinsicSize::rigid` does not).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::{LayoutDirection, Size, WidgetId};
use openapp_layout::AlignItems;
use openapp_platform::WindowId;
use openapp_widget::{
    MeasureCtx, MeasureInput, Measured, MountCtx, PaintCtx, Renderable, TaffyStyleContribution,
    Widget, WidgetArena,
};
use openapp_widgets::{column, grid, row, text};
use openapp_widgets_testkit::{mount, on_main, MountSpec};

const VIEW: Size = Size {
    width: 640.0,
    height: 480.0,
};
const NATURAL: Size = Size {
    width: 40.0,
    height: 20.0,
};

type Seen = Rc<RefCell<Vec<(LayoutDirection, f32)>>>;

/// A leaf whose measure closure records the direction and scale its
/// `MeasureCtx` carried.
struct DirectionProbe {
    seen: Seen,
}
impl Renderable for DirectionProbe {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for DirectionProbe {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "DirectionProbe"
    }
    fn measure_context(
        &self,
        ctx: &MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(MeasureInput) -> Measured>> {
        let (direction, scale) = (ctx.direction(), ctx.scale_factor());
        let seen = Rc::clone(&self.seen);
        Some(Box::new(move |_| {
            seen.borrow_mut().push((direction, scale));
            Measured::new(NATURAL)
        }))
    }
}

fn observed<W: Widget + 'static>(
    direction: LayoutDirection,
    scale: f32,
    root: fn(DirectionProbe) -> W,
) -> Vec<(LayoutDirection, f32)> {
    on_main(move || {
        let seen: Seen = Rc::default();
        let probe = DirectionProbe {
            seen: Rc::clone(&seen),
        };
        let spec = MountSpec::new(VIEW).scale_factor(scale).configure(
            move |app: &mut openapp_widget::WidgetApp| {
                app.set_layout_direction(WindowId::MAIN, direction)
            },
        );
        let _h = mount(spec, || root(probe));
        seen.take()
    })
}

fn assert_measured_under(
    what: &str,
    direction: LayoutDirection,
    scale: f32,
    seen: Vec<(LayoutDirection, f32)>,
) {
    assert!(
        !seen.is_empty(),
        "[U5-1 a2] {what}: the probe's measure closure never ran"
    );
    let wrong: Vec<_> = seen.iter().filter(|s| **s != (direction, scale)).collect();
    assert!(
        wrong.is_empty(),
        "[U5-1 a2] {what}: the measure door must carry the window's resolved direction {direction:?} \
         and scale {scale}; the closure observed {wrong:?}",
    );
}

#[test]
fn a_row_child_measures_under_the_windows_direction_and_scale() {
    for (direction, scale) in [(LayoutDirection::Rtl, 2.0), (LayoutDirection::Ltr, 1.0)] {
        let seen = observed(direction, scale, |p| row().child(text("x")).child(p));
        assert_measured_under("Row child (leaf measure)", direction, scale, seen);
    }
}

#[test]
fn a_grid_cell_child_measures_under_the_windows_direction_and_scale() {
    for (direction, scale) in [(LayoutDirection::Rtl, 2.0), (LayoutDirection::Ltr, 1.0)] {
        let seen = observed(direction, scale, |p| grid().child(p));
        assert_measured_under("Grid cell child (content floor)", direction, scale, seen);
    }
}

// ── a3 ───────────────────────────────────────────────────────────────────────

/// A custom leaf that declares only `intrinsic_size`. (Heat 3 / U5-1 c:
/// `Renderable::layout` is gone, so "its layout is never consulted for size"
/// is structural; the layout counter this fixture carried is retired.)
struct IntrinsicOnly {
    id: Rc<Cell<Option<WidgetId>>>,
}
impl Renderable for IntrinsicOnly {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for IntrinsicOnly {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "IntrinsicOnly"
    }
    fn intrinsic_size(&self, _: &MeasureCtx<'_>) -> Option<openapp_widget::IntrinsicSize> {
        Some(NATURAL.into())
    }
    fn mount(&self, mount: &MountCtx<'_>) {
        self.id.set(Some(mount.widget_id()));
    }
}

/// Mount `root(leaf)`; return the leaf's committed size.
fn sized<W: Widget + 'static>(root: fn(IntrinsicOnly) -> W) -> Size {
    on_main(move || {
        let id = Rc::new(Cell::new(None));
        let leaf = IntrinsicOnly { id: Rc::clone(&id) };
        let h = mount(VIEW, || root(leaf));
        let id = id.get().expect("the leaf mounted");
        let rt = h.app().runtime(WindowId::MAIN).expect("main runtime");
        let rect = rt
            .bounds_snapshot_for_test()
            .into_iter()
            .find(|(w, _)| *w == id)
            .expect("leaf bounds")
            .1;
        rect.size
    })
}

/// A position: its name, the root it builds around the leaf, and the exact
/// size it commits (when the position pins one).
type Position = (
    &'static str,
    fn(IntrinsicOnly) -> Box<dyn Widget>,
    Option<Size>,
);

#[test]
fn an_intrinsic_only_leaf_is_sized_through_the_door_in_every_position() {
    let positions: [Position; 4] = [
        (
            "Row child",
            |l| Box::new(row().align(AlignItems::Start).child(l)),
            Some(NATURAL),
        ),
        ("Grid cell child", |l| Box::new(grid().child(l)), None),
        (
            "full-bleed child",
            |l| Box::new(column().child(FullBleed::new(l))),
            None,
        ),
        ("window root", |l| Box::new(l), None),
    ];
    for (what, root, natural) in positions {
        let size = sized(root);
        assert!(
            size.width >= NATURAL.width && size.height >= NATURAL.height,
            "[U5-1 a3] {what}: the declared intrinsic is the leaf's floor (a stretching parent may grow it); got {size:?}",
        );
        if let Some(natural) = natural {
            assert_eq!(
                size, natural,
                "[U5-1 a3] {what}: the committed size is the declared intrinsic"
            );
        }
    }
}

/// A single-child parent declaring the full-bleed fill.
struct FullBleed {
    inline: Option<Box<dyn Widget>>,
    child: Option<WidgetId>,
}
impl FullBleed {
    fn new(child: impl Widget + 'static) -> Self {
        Self {
            inline: Some(Box::new(child)),
            child: None,
        }
    }
}
impl Renderable for FullBleed {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FullBleed {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "FullBleed"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.child);
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(child) = self.inline.take() {
            self.child = Some(arena.insert_dyn(child).0);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::fill().with_full_bleed_child(true))
    }
}
