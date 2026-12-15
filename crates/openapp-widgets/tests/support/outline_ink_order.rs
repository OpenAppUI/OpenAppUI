//! Conservative geometric dependence trace. This never changes a canvas or
//! omits a pixel comparison; only proven-disjoint ink leaves this metadata.
use super::*;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum InkPayload {
    Component,
    Rect(Rect<Local>, PaintObservation),
    // Exact integral native geometry, relative to the declared snapped stroke.
    NativeIntegerRect(Rect<Local>, Color),
    RRect(Rect<Local>, f32, PaintObservation, Option<Stroke>),
    Circle(Point<Local>, f32, PaintObservation),
    NativeBackdrop(Color),
    Clear(Color),
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum InkClip {
    Rect([Point<Local>; 4]),
    RRect([Point<Local>; 4], f32, [f32; 4]),
    Damage(Vec<Rect<Local>>),
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RelevantInk {
    payload: InkPayload,
    owner: bool,
    clips: Vec<InkClip>,
    layers: Vec<f32>,
}
#[derive(Clone)]
pub(super) struct PendingInk {
    payload: InkPayload,
    owner: bool,
    state: State,
}

fn aabb(points: [Point<Window>; 4]) -> Rect<Window> {
    let left = points.iter().map(|p| p.x).fold(f32::INFINITY, f32::min);
    let top = points.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
    let right = points.iter().map(|p| p.x).fold(f32::NEG_INFINITY, f32::max);
    let bottom = points.iter().map(|p| p.y).fold(f32::NEG_INFINITY, f32::max);
    Rect::new(left, top, right - left, bottom - top)
}
pub(super) fn stroke_reach(stroke: Stroke) -> f32 {
    // build_stroke_paint leaves Skia's miter limit at its default. Using a
    // whole width times that limit is conservative for caps/joins as well.
    stroke.width.abs() * skia_safe::Paint::default().stroke_miter().max(1.0)
}
fn finite(r: Rect<Window>) -> bool {
    [r.origin.x, r.origin.y, r.size.width, r.size.height]
        .into_iter()
        .all(f32::is_finite)
        && r.size.width >= 0.0
        && r.size.height >= 0.0
}
fn inflate<S>(r: Rect<S>, reach: f32) -> Rect<S> {
    Rect::new(
        r.origin.x - reach,
        r.origin.y - reach,
        r.size.width + 2.0 * reach,
        r.size.height + 2.0 * reach,
    )
}

/// A convex, strict inner rounded-rectangle containment proof. Insetting by
/// half the stroke PLUS one native AA pixel keeps uncertainty relevant.
fn inside_hole(spec: &ComponentSpec, ink: Rect<Window>) -> bool {
    let [a, b, c, d, _, _] = spec.expected_ctm.as_array();
    if spec.scale_factor != 1.0 || [a, b, c, d] != [1.0, 0.0, 0.0, 1.0] {
        return false;
    }
    let r = openapp_paint::snap_stroke_rect(
        translated(spec.target, spec.owner_bounds),
        1.0,
        spec.stroke.width,
    );
    let reach = spec.stroke.width * 0.5 + 1.0;
    let inner = inflate(r, -reach);
    if inner.size.width <= 0.0 || inner.size.height <= 0.0 {
        return false;
    }
    let inner = aabb(quad(spec.expected_ctm, inner));
    let radius = (r.normalized_corner_radius(spec.radius) - reach).max(0.0);
    window_quad(ink).into_iter().all(|point| {
        if point.x <= inner.origin.x
            || point.y <= inner.origin.y
            || point.x >= inner.origin.x + inner.size.width
            || point.y >= inner.origin.y + inner.size.height
        {
            return false;
        }
        if radius == 0.0 {
            return true;
        }
        let x = point.x.clamp(
            inner.origin.x + radius,
            inner.origin.x + inner.size.width - radius,
        );
        let y = point.y.clamp(
            inner.origin.y + radius,
            inner.origin.y + inner.size.height - radius,
        );
        let dx = point.x - x;
        let dy = point.y - y;
        dx * dx + dy * dy < radius * radius
    })
}

impl Recorder<'_> {
    fn ink_relevant(&mut self, kind: &str, r: Rect<Committed>, outset: f32) -> bool {
        let Some(spec) = self.spec.as_ref() else {
            return false;
        };
        let ink = inflate(aabb(quad(self.state.ctm, inflate(r, outset))), 1.0);
        if !finite(ink) {
            self.errors.push(format!("unprovable {kind} ink bounds"));
            return false;
        }
        let area = retained::footprint(spec);
        let canvas = Rect::<Window>::new(0.0, 0.0, self.size.0 as f32, self.size.1 as f32);
        if !retained::clear_touches(&self.state, area, canvas) {
            return false;
        }
        // Strict separation; touching/uncertain support is always relevant.
        let disjoint = ink.origin.x + ink.size.width < area.origin.x
            || ink.origin.y + ink.size.height < area.origin.y
            || ink.origin.x > area.origin.x + area.size.width
            || ink.origin.y > area.origin.y + area.size.height;
        !disjoint && !inside_hole(spec, ink)
    }
    fn push_ink(&mut self, payload: InkPayload) {
        self.relevant_ink.push(PendingInk {
            payload,
            owner: self.owns(),
            state: self.state.clone(),
        });
    }
    pub(super) fn ink_component(&mut self) {
        self.push_ink(InkPayload::Component);
    }
    fn local_rect(&mut self, kind: &str, r: Rect<Committed>) -> Option<Rect<Local>> {
        let spec = self.spec.as_ref()?;
        if self.state.ctm != spec.expected_ctm {
            self.errors
                .push(format!("unsupported relevant {kind} transform"));
            return None;
        }
        Some(Rect::new(
            r.origin.x - spec.owner_bounds.origin.x,
            r.origin.y - spec.owner_bounds.origin.y,
            r.size.width,
            r.size.height,
        ))
    }
    fn native_integer_rect(&self, r: Rect<Committed>) -> Option<Rect<Local>> {
        let spec = self.spec.as_ref()?;
        let integral = |v: f32| v.is_finite() && v.fract() == 0.0 && v.abs() <= 4_194_304.0;
        let translation = |m: Affine| {
            let [a, b, c, d, x, y] = m.as_array();
            [a, b, c, d] == [1.0, 0.0, 0.0, 1.0] && integral(x) && integral(y)
        };
        if spec.scale_factor != 1.0
            || !translation(self.state.ctm)
            || !translation(spec.expected_ctm)
            || ![r.origin.x, r.origin.y, r.size.width, r.size.height]
                .into_iter()
                .all(integral)
        {
            return None;
        }
        let stroke = openapp_paint::snap_stroke_rect(
            translated(spec.target, spec.owner_bounds),
            1.0,
            spec.stroke.width,
        );
        let basis = map_point(spec.expected_ctm, stroke.origin);
        let native = map_point(self.state.ctm, r.origin);
        if ![
            basis.x,
            basis.y,
            native.x,
            native.y,
            native.x + r.size.width,
            native.y + r.size.height,
        ]
        .into_iter()
        .all(integral)
        {
            return None;
        }
        // Nothing is rounded: all operands and differences are exact integers
        // in f32's representable range. Fractional primitives keep their owner
        // basis; a distinct variant prevents silently mixing the two domains.
        Some(Rect::new(
            native.x - basis.x,
            native.y - basis.y,
            r.size.width,
            r.size.height,
        ))
    }
    pub(super) fn ink_rect(
        &mut self,
        kind: &str,
        r: Rect<Committed>,
        radius: Option<f32>,
        p: &Paint,
        stroke: Option<Stroke>,
    ) {
        if !self.ink_relevant(kind, r, stroke.map_or(0.0, stroke_reach)) {
            return;
        }
        let spec = self.spec.as_ref().unwrap().clone();
        let native = quad(self.state.ctm, r);
        // A native full-window solid backdrop is the same declared operator
        // at every placement; do not translate its rectangle into owner space.
        if radius.is_none()
            && stroke.is_none()
            && native
                == window_quad(Rect::<Window>::new(
                    0.0,
                    0.0,
                    self.size.0 as f32,
                    self.size.1 as f32,
                ))
        {
            if let Paint::Solid(color) = p {
                self.push_ink(InkPayload::NativeBackdrop(*color));
                return;
            }
            self.errors
                .push("unsupported relevant non-solid native backdrop".into());
            return;
        }
        if radius.is_none() && stroke.is_none() {
            if let (Paint::Solid(color), Some(rect)) = (p, self.native_integer_rect(r)) {
                self.push_ink(InkPayload::NativeIntegerRect(rect, *color));
                return;
            }
        }
        let Some(local) = self.local_rect(kind, r) else {
            return;
        };
        let paint = match paint_observation(p, spec.owner_bounds) {
            Ok(p) => p,
            Err(e) => {
                self.errors.push(e);
                return;
            }
        };
        self.push_ink(match radius {
            Some(radius) => InkPayload::RRect(local, radius, paint, stroke),
            None => InkPayload::Rect(local, paint),
        });
    }
    pub(super) fn ink_circle(&mut self, p: Point<Committed>, radius: f32, paint: &Paint) {
        let r = Rect::new(p.x - radius, p.y - radius, radius * 2.0, radius * 2.0);
        if !self.ink_relevant("fill_circle", r, 0.0) {
            return;
        }
        let Some(local) = self.local_rect("fill_circle", r) else {
            return;
        };
        let spec = self.spec.as_ref().unwrap();
        let paint = match paint_observation(paint, spec.owner_bounds) {
            Ok(p) => p,
            Err(e) => {
                self.errors.push(e);
                return;
            }
        };
        self.push_ink(InkPayload::Circle(
            Point::new(local.origin.x + radius, local.origin.y + radius),
            radius,
            paint,
        ));
    }
    pub(super) fn ink_unknown(&mut self, kind: &str, r: Option<Rect<Committed>>, outset: f32) {
        if self.spec.is_none() {
            return;
        }
        if r.is_none_or(|r| self.ink_relevant(kind, r, outset)) {
            self.errors
                .push(format!("unsupported relevant ink operation {kind}"));
        }
    }
    pub(super) fn ink_clear(&mut self, color: Color) {
        if let Some(spec) = self.spec.as_ref() {
            let canvas = Rect::<Window>::new(0.0, 0.0, self.size.0 as f32, self.size.1 as f32);
            if retained::clear_touches(&self.state, retained::footprint(spec), canvas) {
                self.push_ink(InkPayload::Clear(color));
            }
        }
    }
}

pub(super) fn normalize(
    spec: &ComponentSpec,
    size: (u32, u32),
    ink: Vec<PendingInk>,
    published: Option<&[Rect<Window>]>,
) -> Result<Vec<RelevantInk>, String> {
    let window = Rect::<Window>::new(0.0, 0.0, size.0 as f32, size.1 as f32);
    let mut result = Vec::with_capacity(ink.len());
    for ink in ink {
        let active = ink
            .state
            .clips
            .iter()
            .filter_map(|clip| match &clip.geometry {
                ClipGeometry::Damage(r) => Some(r.as_slice()),
                _ => None,
            })
            .collect::<Vec<_>>();
        if let Some(published) = published {
            if !published.is_empty()
                && published != [window]
                && (active.len() != 1 || active[0] != published)
            {
                return Err("published damage not active during relevant ink emission".into());
            }
        }
        let mut clips = Vec::new();
        for raw in &ink.state.clips {
            let (q, radius) = match &raw.geometry {
                ClipGeometry::Damage(rects) => {
                    if rects.as_slice() != [window] {
                        clips.push(InkClip::Damage(retained::damage_operator(spec, rects)?));
                    }
                    continue;
                }
                ClipGeometry::Rect(r) => (quad(raw.ctm, *r), None),
                ClipGeometry::RRect(r, radius) => (quad(raw.ctm, *r), Some(*radius)),
            };
            if radius.is_none() && q == window_quad(window) {
                continue;
            }
            let q = q.map(|p| {
                Point::<Local>::new(
                    p.x - spec.native_owner.origin.x,
                    p.y - spec.native_owner.origin.y,
                )
            });
            clips.push(match radius {
                None => InkClip::Rect(q),
                Some(radius) => {
                    let [a, b, c, d, _, _] = raw.ctm.as_array();
                    InkClip::RRect(q, radius, [a, b, c, d])
                }
            });
        }
        result.push(RelevantInk {
            payload: ink.payload,
            owner: ink.owner,
            clips,
            layers: ink.state.layers,
        });
    }
    Ok(result)
}
