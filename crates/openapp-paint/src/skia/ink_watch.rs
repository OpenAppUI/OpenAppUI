//! Builds a frame's [`InkEvent`] log from the painter's own calls.

use crate::ink::{DeviceRect, InkEvent, InkPhase};

type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
/// What one operation reaches: the pixels it may touch, the rectangle inside
/// them it leaves alone, and the pixels it replaces outright.
pub(crate) type Reach = (DeviceRect, Option<DeviceRect>, Option<DeviceRect>);

/// The shape of one drawing operation, in the coordinates it was issued in.
#[derive(Clone, Copy, Debug)]
pub(crate) enum InkShape {
    /// Nothing is known beyond the owner's declared ink bounds.
    Unknown,
    /// As [`Self::Unknown`], but this rectangle is not touched.
    Around(Rect),
    /// A filled rectangle with one corner radius; `opaque` when it replaces
    /// every interior pixel whatever was there.
    Fill {
        rect: Rect,
        radius: f32,
        opaque: bool,
    },
    /// A stroked rectangle with one corner radius and stroke width.
    Stroke { rect: Rect, radius: f32, width: f32 },
    /// Drawing that stays inside this rectangle and replaces nothing: text
    /// whose bounds its recording measured.
    Within(Rect),
}

#[derive(Clone, Copy, Debug)]
struct State {
    /// `x' = m[0] * x + m[2] * y + m[4]`, `y' = m[1] * x + m[3] * y + m[5]`.
    matrix: [f32; 6],
    /// Left, top, right, bottom of the active clip in device pixels.
    clip: [f32; 4],
    /// Active clips that are not exact axis-aligned rectangles.
    soft: u32,
}

/// Slack around antialiased geometry, in device pixels.
const INK_SLACK: f32 = 1.0;
/// Slack around measured text, in device pixels: glyphs are placed on a
/// fraction of a pixel and antialiased, each of which can move ink by up to
/// one pixel past the measured outline.
const TEXT_SLACK: f32 = 2.0;
/// How far an edge may sit from a whole pixel and still count as on it.
const EDGE_EPSILON: f32 = 1.0 / 512.0;

pub(crate) struct InkWatch {
    events: Vec<InkEvent>,
    state: State,
    saved: Vec<State>,
    owner: u64,
    phase: InkPhase,
    owner_bounds: Option<[f32; 4]>,
    surface: DeviceRect,
    scale: f32,
}

fn round_out(rect: [f32; 4], slack: f32) -> DeviceRect {
    let edge = |v: f32| -> i32 {
        if v.is_nan() {
            0
        } else {
            v.clamp(-1.0e9, 1.0e9) as i32
        }
    };
    DeviceRect::new(
        edge((rect[0] - slack).floor()),
        edge((rect[1] - slack).floor()),
        edge((rect[2] + slack).ceil()),
        edge((rect[3] + slack).ceil()),
    )
}

fn round_in(rect: [f32; 4], inset: f32) -> Option<DeviceRect> {
    if rect.iter().any(|v| !v.is_finite()) {
        return None;
    }
    let rect = DeviceRect::new(
        (rect[0] + inset - EDGE_EPSILON).clamp(-1.0e9, 1.0e9).ceil() as i32,
        (rect[1] + inset - EDGE_EPSILON).clamp(-1.0e9, 1.0e9).ceil() as i32,
        (rect[2] - inset + EDGE_EPSILON)
            .clamp(-1.0e9, 1.0e9)
            .floor() as i32,
        (rect[3] - inset + EDGE_EPSILON)
            .clamp(-1.0e9, 1.0e9)
            .floor() as i32,
    );
    (!rect.is_empty()).then_some(rect)
}

fn exact(rect: [f32; 4]) -> Option<DeviceRect> {
    let mut edges = [0i32; 4];
    for (edge, value) in edges.iter_mut().zip(rect) {
        if !value.is_finite() || (value - value.round()).abs() > EDGE_EPSILON {
            return None;
        }
        *edge = value.round().clamp(-1.0e9, 1.0e9) as i32;
    }
    let rect = DeviceRect::new(edges[0], edges[1], edges[2], edges[3]);
    (!rect.is_empty()).then_some(rect)
}

impl InkWatch {
    /// A watch for a frame whose canvas maps by `matrix` into a store of
    /// `width` x `height` device pixels at `scale` device pixels per unit.
    pub(crate) fn new(matrix: [f32; 6], width: i32, height: i32, scale: f32) -> Self {
        Self {
            events: Vec::new(),
            state: State {
                matrix,
                clip: [0.0, 0.0, width as f32, height as f32],
                soft: 0,
            },
            saved: Vec::new(),
            owner: 0,
            phase: InkPhase::Body,
            owner_bounds: None,
            surface: DeviceRect::new(0, 0, width, height),
            scale,
        }
    }

    /// Whether a widget entry is currently named.
    pub(crate) fn has_owner(&self) -> bool {
        self.owner != 0
    }

    pub(crate) fn take(&mut self) -> Vec<InkEvent> {
        std::mem::take(&mut self.events)
    }

    pub(crate) fn save(&mut self) {
        self.saved.push(self.state);
    }

    pub(crate) fn restore(&mut self) {
        if let Some(state) = self.saved.pop() {
            self.state = state;
        }
    }

    pub(crate) fn concat(&mut self, [a, b, c, d, e, f]: [f32; 6]) {
        let m = self.state.matrix;
        self.state.matrix = [
            m[0] * a + m[2] * b,
            m[1] * a + m[3] * b,
            m[0] * c + m[2] * d,
            m[1] * c + m[3] * d,
            m[0] * e + m[2] * f + m[4],
            m[1] * e + m[3] * f + m[5],
        ];
    }

    fn axis_aligned(&self) -> bool {
        let m = self.state.matrix;
        m[1] == 0.0 && m[2] == 0.0 && m[0] > 0.0 && m[3] > 0.0 && m.iter().all(|v| v.is_finite())
    }

    /// The device bounding box of `rect` under the current transform.
    fn map(&self, rect: Rect) -> [f32; 4] {
        let m = self.state.matrix;
        let (x0, y0) = (rect.origin.x, rect.origin.y);
        let (x1, y1) = (x0 + rect.size.width, y0 + rect.size.height);
        let mut out = [
            f32::INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
        ];
        for (x, y) in [(x0, y0), (x1, y0), (x0, y1), (x1, y1)] {
            let dx = m[0] * x + m[2] * y + m[4];
            let dy = m[1] * x + m[3] * y + m[5];
            if !dx.is_finite() || !dy.is_finite() {
                return [-1.0e9, -1.0e9, 1.0e9, 1.0e9];
            }
            out = [
                out[0].min(dx),
                out[1].min(dy),
                out[2].max(dx),
                out[3].max(dy),
            ];
        }
        out
    }

    fn clip_to(&mut self, rect: Rect) {
        let mapped = self.map(rect);
        let clip = &mut self.state.clip;
        *clip = [
            clip[0].max(mapped[0]),
            clip[1].max(mapped[1]),
            clip[2].min(mapped[2]),
            clip[3].min(mapped[3]),
        ];
    }

    pub(crate) fn clip_rect(&mut self, rect: Rect) {
        if !self.axis_aligned() {
            self.state.soft += 1;
        }
        self.clip_to(rect);
    }

    pub(crate) fn clip_rrect(&mut self, rect: Rect, radius: f32) {
        if radius > 0.0 || !self.axis_aligned() {
            self.state.soft += 1;
        }
        self.clip_to(rect);
    }

    /// Name the widget entry about to paint, with the ink bounds it declares
    /// in the current coordinates. Zero names ink no widget owns.
    pub(crate) fn owner(&mut self, owner: u64, phase: InkPhase, bounds: Option<Rect>) {
        self.owner = owner;
        self.phase = phase;
        self.owner_bounds = bounds.map(|rect| self.map(rect));
        if owner != 0 {
            self.events.push(InkEvent::Dispatch { owner, phase });
        }
    }

    pub(crate) fn pinned(&mut self, on: bool) {
        // A bracket nothing happened in is not logged.
        if !on && self.events.last() == Some(&InkEvent::Pinned(true)) {
            self.events.pop();
            return;
        }
        self.events.push(InkEvent::Pinned(on));
    }

    /// Open a scroll viewport's content. `direct` is false when the content
    /// does not draw straight into the window store.
    pub(crate) fn scope_begin(&mut self, key: u64, direct: bool) {
        let m = self.state.matrix;
        let plain = self.axis_aligned() && m[0] == self.scale && m[3] == self.scale;
        let clip = (direct && plain && self.state.soft == 0)
            .then(|| exact(self.state.clip))
            .flatten()
            .filter(|clip| self.surface.contains(*clip));
        self.events.push(InkEvent::ScopeBegin { key, clip });
    }

    pub(crate) fn scope_end(&mut self) {
        self.events.push(InkEvent::ScopeEnd);
    }

    /// Log one drawing operation. `direct` is false when it lands in an
    /// offscreen layer, where it cannot be said to replace window pixels.
    ///
    /// Returns what the operation reaches: the pixels it may touch, the
    /// rectangle inside them it leaves alone, and the pixels it replaces.
    /// `None` when the active clip leaves it nothing to touch.
    pub(crate) fn op(&mut self, shape: InkShape, direct: bool) -> Option<Reach> {
        let clip = self.state.clip;
        let clip_out = round_out(clip, 0.0);
        let aligned = self.axis_aligned();
        let declared = match self.owner_bounds {
            Some(bounds) if self.owner != 0 => round_out(bounds, INK_SLACK),
            _ => self.surface,
        };
        let (outer, hole, cover) = match shape {
            InkShape::Unknown => (declared, None, None),
            InkShape::Around(rect) => (
                declared,
                aligned
                    .then(|| round_in(self.map(rect), INK_SLACK))
                    .flatten(),
                None,
            ),
            InkShape::Fill {
                rect,
                radius,
                opaque,
            } => {
                let mapped = self.map(rect);
                // A square fill replaces every whole pixel inside it; a
                // rounded one only inside its corner insets.
                let inset = if !aligned {
                    f32::INFINITY
                } else if radius > 0.0 {
                    radius * self.state.matrix[0].max(self.state.matrix[3]) + INK_SLACK
                } else {
                    0.0
                };
                let cover = (opaque && direct && aligned && self.state.soft == 0)
                    .then(|| round_in(mapped, inset))
                    .flatten()
                    .and_then(|cover| round_in(clip, 0.0)?.intersection(cover));
                // A fill stays inside its own rectangle, so an axis-aligned
                // one touches no pixel beyond the ones it overlaps.
                let slack = if aligned { 0.0 } else { INK_SLACK };
                (round_out(mapped, slack), None, cover)
            }
            InkShape::Within(rect) => (round_out(self.map(rect), TEXT_SLACK), None, None),
            InkShape::Stroke {
                rect,
                radius,
                width,
            } => {
                let mapped = self.map(rect);
                let scale = self.state.matrix[0]
                    .abs()
                    .max(self.state.matrix[1].abs())
                    .max(self.state.matrix[2].abs())
                    .max(self.state.matrix[3].abs());
                // A stroke is centred on the outline: half its width lies on
                // each side. The whole width is allowed for, both ways.
                let reach = width.max(0.0) * scale;
                let hole = aligned
                    .then(|| round_in(mapped, reach + radius.max(0.0) * scale + INK_SLACK))
                    .flatten();
                (round_out(mapped, reach), hole, None)
            }
        };
        // What the caller may rely on. An operation of unknown shape is
        // logged with its owner's declared bounds, which the owner states
        // before it positions its drawing and which this log only reports;
        // the reach is what the clip itself guarantees.
        let reach = match shape {
            InkShape::Unknown | InkShape::Around(_) => self.surface,
            InkShape::Fill { .. } | InkShape::Stroke { .. } | InkShape::Within(_) => outer,
        }
        .intersection(clip_out);
        let outer = outer.intersection(clip_out)?;
        self.events.push(InkEvent::Op {
            owner: self.owner,
            phase: self.phase,
            outer,
            hole,
            cover,
        });
        reach.map(|reach| (reach, hole, cover))
    }
}

#[cfg(test)]
#[path = "ink_watch_tests.rs"]
mod tests;
