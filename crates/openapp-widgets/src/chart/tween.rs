//! Marks tween between models on a data change; off under the
//! reduce-motion accessibility preference.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::space::{Local, Point, Rect};
use openapp_widget::{motion_animated, Animated};

use super::model::{ChartModel, MarkShape};
use super::Chart;

/// The tween between the model shown before a data change and the new one.
#[derive(Default)]
pub(crate) struct TweenState {
    /// 0 at the old model, 1 at the new one.
    progress: RefCell<Option<Animated<f32>>>,
    /// The model the tween starts from (what was on screen at the change).
    from: RefCell<Option<Rc<ChartModel>>>,
    /// The model the tween runs to.
    to: RefCell<Option<Rc<ChartModel>>>,
}

/// After a model rebuild (`prepare_geometry`): retarget the tween to
/// `model`; jumps under reduce-motion (`motion` from the theme).
pub(crate) fn retarget(chart: &Chart, model: &Rc<ChartModel>, motion: &openapp_style::MotionScale) {
    let state = &chart.interact.tween;
    let Some(to) = state.to.borrow().clone() else {
        // The first model: nothing on screen to tween from.
        settle(chart, model);
        return;
    };
    if Rc::ptr_eq(&to, model) {
        return;
    }
    if same_data(&to, model) {
        // A rebuild that changed no datum — a resize, a theme or locale
        // change, a re-layout — moves the marks at once: only a data change
        // tweens.
        settle(chart, model);
        return;
    }
    // What is on screen now (mid-tween: the blend) is where the new tween starts.
    let shown = displayed(chart, &to);
    *state.from.borrow_mut() = Some(shown);
    *state.to.borrow_mut() = Some(Rc::clone(model));
    let mut progress = state.progress.borrow_mut();
    let progress = progress.get_or_insert_with(|| motion_animated(1.0_f32));
    progress.snap_to(0.0);
    // Reduce motion snaps: the scale is `instant` and the animation honours
    // the preference itself.
    progress.animate_to_with(
        1.0,
        openapp_style::defaults::motion(
            motion,
            openapp_style::defaults::MotionRole::ExpandCollapse,
        ),
    );
}

/// Whether `a` and `b` show the same data: the same kind, the same marks
/// (key, value, share, size, in order) and the same series visibility.
fn same_data(a: &ChartModel, b: &ChartModel) -> bool {
    a.kind == b.kind
        && a.series
            .iter()
            .map(|s| (&s.key, s.hidden))
            .eq(b.series.iter().map(|s| (&s.key, s.hidden)))
        && a.marks.marks.len() == b.marks.marks.len()
        && a.marks.marks.iter().zip(&b.marks.marks).all(|(x, y)| {
            x.key == y.key
                && x.value.to_bits() == y.value.to_bits()
                && x.share == y.share
                && x.size == y.size
        })
}

/// The model the KIND paint draws this frame (the tween's current value; the
/// target itself when idle). Legend and overlay keep the target model.
pub(crate) fn displayed(chart: &Chart, model: &Rc<ChartModel>) -> Rc<ChartModel> {
    let state = &chart.interact.tween;
    let Some(from) = state.from.borrow().clone() else {
        return Rc::clone(model);
    };
    // A tracked read: each tick repaints the kind.
    let Some(t) = state
        .progress
        .borrow()
        .as_ref()
        .map(|progress| progress.value_signal().get())
    else {
        return Rc::clone(model);
    };
    let current = state
        .to
        .borrow()
        .as_ref()
        .is_some_and(|to| Rc::ptr_eq(to, model));
    if t >= 1.0 || !current {
        return Rc::clone(model);
    }
    Rc::new(blend(&from, model, t))
}

/// `to` with every mark `from` also has moved `t` of the way from its old
/// geometry; a new mark grows in; a gone one is no longer drawn.
fn blend(from: &ChartModel, to: &ChartModel, t: f32) -> ChartModel {
    let mut out = to.clone();
    for mark in &mut out.marks.marks {
        mark.shape = match from.marks.marks.iter().find(|old| old.key == mark.key) {
            Some(old) => lerp_shape(old.shape, mark.shape, t),
            None => grow(mark.shape, t),
        };
    }
    out
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp_point(a: Point<Local>, b: Point<Local>, t: f32) -> Point<Local> {
    Point::new(lerp(a.x, b.x, t), lerp(a.y, b.y, t))
}

/// The shape `t` of the way from `a` to `b`; a change of kind jumps to `b`.
fn lerp_shape(a: MarkShape, b: MarkShape, t: f32) -> MarkShape {
    match (a, b) {
        (MarkShape::Rect(a), MarkShape::Rect(b)) => MarkShape::Rect(Rect::new(
            lerp(a.origin.x, b.origin.x, t),
            lerp(a.origin.y, b.origin.y, t),
            lerp(a.size.width, b.size.width, t),
            lerp(a.size.height, b.size.height, t),
        )),
        (
            MarkShape::Circle {
                center: ca,
                radius: ra,
            },
            MarkShape::Circle {
                center: cb,
                radius: rb,
            },
        ) => MarkShape::Circle {
            center: lerp_point(ca, cb, t),
            radius: lerp(ra, rb, t),
        },
        (MarkShape::Vertex(a), MarkShape::Vertex(b)) => MarkShape::Vertex(lerp_point(a, b, t)),
        (
            MarkShape::Wedge {
                center: ca,
                inner: ia,
                outer: oa,
                start: sa,
                sweep: wa,
            },
            MarkShape::Wedge {
                center: cb,
                inner: ib,
                outer: ob,
                start: sb,
                sweep: wb,
            },
        ) => MarkShape::Wedge {
            center: lerp_point(ca, cb, t),
            inner: lerp(ia, ib, t),
            outer: lerp(oa, ob, t),
            start: lerp(sa, sb, t),
            sweep: lerp(wa, wb, t),
        },
        (_, b) => b,
    }
}

/// A new mark growing in: a bar or a dot from its centre, a slice from its start.
fn grow(shape: MarkShape, t: f32) -> MarkShape {
    match shape {
        MarkShape::Rect(r) => {
            let (cx, cy) = (
                r.origin.x + r.size.width / 2.0,
                r.origin.y + r.size.height / 2.0,
            );
            MarkShape::Rect(Rect::new(
                cx - r.size.width * t / 2.0,
                cy - r.size.height * t / 2.0,
                r.size.width * t,
                r.size.height * t,
            ))
        }
        MarkShape::Circle { center, radius } => MarkShape::Circle {
            center,
            radius: radius * t,
        },
        MarkShape::Wedge {
            center,
            inner,
            outer,
            start,
            sweep,
        } => MarkShape::Wedge {
            center,
            inner,
            outer,
            start,
            sweep: sweep * t,
        },
        other => other,
    }
}

/// Show `model` at once, with no tween from what was on screen.
pub(crate) fn settle(chart: &Chart, model: &Rc<ChartModel>) {
    let state = &chart.interact.tween;
    *state.from.borrow_mut() = None;
    *state.to.borrow_mut() = Some(Rc::clone(model));
}

#[cfg(any(test, feature = "__test-support"))]
impl Chart {
    /// A data change to `next` (the rebuild path's retarget at the light theme's motion).
    #[doc(hidden)]
    pub fn retarget_for_test(&self, next: ChartModel) {
        let next = Rc::new(next);
        *self.model.borrow_mut() = Some(Rc::clone(&next));
        retarget(
            self,
            &next,
            &openapp_style::ComputedStyle::from_theme(&openapp_style::Theme::light()).motion,
        );
    }

    /// The model the kind would paint this frame.
    #[doc(hidden)]
    pub fn displayed_for_test(&self) -> Rc<ChartModel> {
        let model = self
            .model
            .borrow()
            .clone()
            .expect("a chart from from_model_for_test has a model");
        displayed(self, &model)
    }
}
