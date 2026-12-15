//! Test-only exact component reference: three ordered canvases, no pixel mask.
use openapp_geo::{
    space::{Committed, Local, Point, Rect, Window},
    Affine, WidgetId,
};
use openapp_paint::{
    Color, Image, Paint, Painter, Paragraph, Path, RecordedParagraph, Shadow, Stroke,
};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Clip {
    WindowRect(Rect<Window>),
    OwnerRect(Rect<Local>),
    OwnerRRect(Rect<Local>, f32),
    OwnerDamage(Vec<Rect<Local>>),
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ClipGeometry {
    Rect(Rect<Committed>),
    RRect(Rect<Committed>, f32),
    Damage(Vec<Rect<Window>>),
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ClipOp {
    pub ctm: Affine,
    pub geometry: ClipGeometry,
}
#[derive(Clone, Debug)]
pub(crate) struct ComponentSpec {
    pub owner: WidgetId,
    pub owner_bounds: Rect<Committed>,
    pub native_owner: Rect<Window>,
    pub expected_ctm: Affine,
    pub expected_clips: Vec<Clip>,
    pub expected_raw_clips: Vec<ClipOp>,
    pub expected_layers: Vec<f32>,
    /// Unsnapped centreline in owner-local coordinates, independently derived.
    pub target: Rect<Local>,
    pub radius: f32,
    pub stroke: Stroke,
    pub paint: Paint,
    pub scale_factor: f32,
    pub expected_count: usize,
    pub expected_owner_stroke_count: usize,
    /// Owner-local ink-op ordinal of each declared component; order is contractual.
    pub expected_draw_ordinals: Vec<usize>,
}
impl PartialEq for ComponentSpec {
    fn eq(&self, other: &Self) -> bool {
        self.owner == other.owner
            && self.owner_bounds == other.owner_bounds
            && self.native_owner == other.native_owner
            && self.expected_ctm == other.expected_ctm
            && self.expected_clips == other.expected_clips
            && self.expected_raw_clips == other.expected_raw_clips
            && self.expected_layers == other.expected_layers
            && self.target == other.target
            && self.radius == other.radius
            && self.stroke == other.stroke
            && matches!((&self.paint,&other.paint),(Paint::Solid(a),Paint::Solid(b)) if a==b)
            && self.scale_factor == other.scale_factor
            && self.expected_count == other.expected_count
            && self.expected_owner_stroke_count == other.expected_owner_stroke_count
            && self.expected_draw_ordinals == other.expected_draw_ordinals
    }
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum PaintObservation {
    Solid(Color),
    Linear(Point<Local>, Point<Local>, Vec<(f32, Color)>),
    Radial(Point<Local>, f32, Vec<(f32, Color)>),
    Image(
        u32,
        u32,
        Option<Rect<openapp_geo::space::ImagePixels>>,
        Vec<u8>,
    ),
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Observation {
    pub target: Rect<Local>,
    pub radius: f32,
    pub stroke: Stroke,
    pub paint: PaintObservation,
    pub owner_size: openapp_geo::Size,
    pub linear_ctm: [f32; 4],
    pub clips: Vec<Clip>,
    pub draw_ordinal: usize,
    pub global_ordinal: usize,
    pub layers: Vec<f32>,
    pub component: bool,
}
pub(crate) struct Capture {
    pub actual: Vec<u8>,
    pub omitted: Vec<u8>,
    pub canonical: Vec<u8>,
    pub size: (u32, u32),
    pub component_clipped: bool,
    pub submitted: Vec<Observation>,
    pub raw_states: Vec<String>,
    pub relevant_ink: Vec<ink_order::RelevantInk>,
}
#[derive(Clone)]
struct State {
    ctm: Affine,
    clips: Vec<ClipOp>,
    layers: Vec<f32>,
}
enum SavedState {
    Save(State),
    Layer(State),
}
struct Recorder<'a> {
    actual: &'a mut dyn Painter,
    omitted: &'a mut dyn Painter,
    canonical: &'a mut dyn Painter,
    size: (u32, u32),
    spec: Option<ComponentSpec>,
    deferred_damage: bool,
    damage_clips: Vec<Vec<Rect<Window>>>,
    damage_clip_transforms: Vec<Affine>,
    clears: Vec<State>,
    state: State,
    stack: Vec<SavedState>,
    submitted: Vec<Observation>,
    raw_states: Vec<String>,
    submission_damage: Vec<Vec<Vec<Rect<Window>>>>,
    relevant_ink: Vec<ink_order::PendingInk>,
    errors: Vec<String>,
    draw_ordinal: usize,
    global_ordinal: usize,
    component_count: usize,
    owner_stroke_count: usize,
}
macro_rules! forward {($self:ident,$method:ident($($arg:expr),* $(,)?))=>{{
    $self.actual.$method($($arg),*);$self.omitted.$method($($arg),*);$self.canonical.$method($($arg),*);
}};}
fn solid(p: &Paint) -> Result<Color, String> {
    match p {
        Paint::Solid(c) => Ok(*c),
        _ => Err(
            "unrecognized component paint: canonical focus outline must declare solid ink".into(),
        ),
    }
}
fn paint_observation(p: &Paint, owner: Rect<Committed>) -> Result<PaintObservation, String> {
    let local =
        |p: Point<Committed>| Point::<Local>::new(p.x - owner.origin.x, p.y - owner.origin.y);
    match p {
        Paint::Solid(c) => Ok(PaintObservation::Solid(*c)),
        Paint::LinearGradient(g) => Ok(PaintObservation::Linear(
            local(g.start),
            local(g.end),
            g.stops.clone(),
        )),
        Paint::RadialGradient(g) => Ok(PaintObservation::Radial(
            local(g.center),
            g.radius,
            g.stops.clone(),
        )),
        Paint::Image(g) => {
            let (w, h) = (g.image.width(), g.image.height());
            if w == 0 || h == 0 {
                return Ok(PaintObservation::Image(w, h, g.src, Vec::new()));
            }
            let info = skia_safe::ImageInfo::new_n32_premul((w as i32, h as i32), None);
            let mut surface = skia_safe::surfaces::raster(&info, None, None)
                .ok_or("image-reference surface allocation failed")?;
            surface.canvas().clear(skia_safe::Color::TRANSPARENT);
            let mut painter = openapp_paint::test_support::build_test_painter(surface);
            painter.draw_image(&g.image, Rect::new(0.0, 0.0, w as f32, h as f32));
            let mut surface = openapp_paint::test_support::drain_test_painter(painter)
                .ok_or("image-reference surface unavailable")?;
            let info = skia_safe::ImageInfo::new(
                (w as i32, h as i32),
                skia_safe::ColorType::RGBA8888,
                skia_safe::AlphaType::Unpremul,
                None,
            );
            let mut bytes = vec![0; w as usize * h as usize * 4];
            if !surface.read_pixels(&info, &mut bytes, w as usize * 4, (0, 0)) {
                return Err("image-reference pixels unavailable".into());
            }
            Ok(PaintObservation::Image(w, h, g.src, bytes))
        }
        _ => Err("unrecognized stroke paint variant".into()),
    }
}
fn translated(r: Rect<Local>, owner: Rect<Committed>) -> Rect<Committed> {
    Rect::new(
        owner.origin.x + r.origin.x,
        owner.origin.y + r.origin.y,
        r.size.width,
        r.size.height,
    )
}
fn map_point(m: Affine, p: Point<Committed>) -> Point<Window> {
    let [a, b, c, d, e, f] = m.as_array();
    Point::new(a * p.x + c * p.y + e, b * p.x + d * p.y + f)
}
fn quad(m: Affine, r: Rect<Committed>) -> [Point<Window>; 4] {
    [
        r.origin,
        Point::new(r.origin.x + r.size.width, r.origin.y),
        Point::new(r.origin.x + r.size.width, r.origin.y + r.size.height),
        Point::new(r.origin.x, r.origin.y + r.size.height),
    ]
    .map(|p| map_point(m, p))
}
fn window_quad(r: Rect<Window>) -> [Point<Window>; 4] {
    [
        r.origin,
        Point::new(r.origin.x + r.size.width, r.origin.y),
        Point::new(r.origin.x + r.size.width, r.origin.y + r.size.height),
        Point::new(r.origin.x, r.origin.y + r.size.height),
    ]
}
impl Recorder<'_> {
    fn spec(&self) -> &ComponentSpec {
        self.spec
            .as_ref()
            .expect("component scope requires a declaration")
    }
    fn owns(&self) -> bool {
        self.spec.as_ref().is_some_and(|spec| {
            openapp_signals::SignalRuntime::current_widget_tracking()
                .is_some_and(|(id, _)| id == spec.owner)
        })
    }
    fn note(&mut self, kind: &str) {
        self.global_ordinal += 1;
        if !self.owns() {
            return;
        }
        if self
            .spec()
            .expected_draw_ordinals
            .contains(&self.draw_ordinal)
            && kind != "stroke_rrect"
        {
            self.errors.push(format!(
                "unrecognized component op {kind} at declared ordinal{}",
                self.draw_ordinal
            ));
        }
        self.draw_ordinal += 1;
    }
    fn reject_undeclared_stroke(&mut self, kind: &str) {
        if self.owns() {
            self.owner_stroke_count += 1;
            self.errors
                .push(format!("undeclared owned stroke primitive: {kind}"));
        }
    }
    fn canonical_rect(&self) -> Rect<Committed> {
        openapp_paint::snap_stroke_rect(
            translated(self.spec().target, self.spec().owner_bounds),
            self.spec().scale_factor,
            self.spec().stroke.width,
        )
    }
    fn validate_clips(&mut self) -> Vec<Clip> {
        let spec = self.spec().clone();
        // Raw stack is checked first, including redundant viewport intersections.
        let recipe_clips = self
            .state
            .clips
            .iter()
            .filter(|op| !self.deferred_damage || !matches!(op.geometry, ClipGeometry::Damage(_)))
            .cloned()
            .collect::<Vec<_>>();
        if recipe_clips != spec.expected_raw_clips {
            self.errors.push(format!(
                "raw clip stack differs: actual={:?}, expected={:?}",
                self.state.clips, spec.expected_raw_clips
            ));
        }
        let window = Rect::<Window>::new(
            0.0,
            0.0,
            self.actual_size().0 as f32,
            self.actual_size().1 as f32,
        );
        let mut remaining = Vec::new();
        for raw in &self.state.clips {
            if self.deferred_damage && matches!(raw.geometry, ClipGeometry::Damage(_)) {
                continue;
            }
            let (q, radius) = match &raw.geometry {
                ClipGeometry::Rect(r) => (quad(raw.ctm, *r), None),
                ClipGeometry::RRect(r, v) => (quad(raw.ctm, *r), Some(*v)),
                ClipGeometry::Damage(rs) => {
                    if rs.is_empty() {
                        continue;
                    }
                    if rs.len() != 1 {
                        self.errors.push(
                            "unrecognized nonrectangular damage clip in component capture".into(),
                        );
                        continue;
                    }
                    (window_quad(rs[0]), None)
                }
            };
            // Only an exact full native-surface rectangle is an idempotent no-op.
            // Its raw occurrence remains in the mandatory per-placement proof above.
            if radius.is_none() && q == window_quad(window) {
                continue;
            }
            remaining.push((q, radius));
        }
        if remaining.len() != spec.expected_clips.len() {
            self.errors
                .push("canonical clip stack count differs".into());
        }
        for ((q, radius), expected) in remaining.iter().zip(&spec.expected_clips) {
            let (eq, er) = match expected {
                Clip::WindowRect(r) => (window_quad(*r), None),
                Clip::OwnerRect(r) => (
                    quad(spec.expected_ctm, translated(*r, spec.owner_bounds)),
                    None,
                ),
                Clip::OwnerRRect(r, v) => (
                    quad(spec.expected_ctm, translated(*r, spec.owner_bounds)),
                    Some(*v),
                ),
                Clip::OwnerDamage(_) => {
                    self.errors
                        .push("dynamic damage cannot be supplied as a static clip recipe".into());
                    continue;
                }
            };
            if *q != eq || *radius != er {
                self.errors
                    .push("clip geometry disagrees with independent canonical domain".into());
            }
        }
        spec.expected_clips.clone()
    }
    fn actual_size(&self) -> (u32, u32) {
        self.size
    }
    fn validate_submission(
        &mut self,
        r: Rect<Committed>,
        radius: f32,
        p: &Paint,
        s: &Stroke,
        ordinal: usize,
        component: bool,
    ) -> Observation {
        let spec = self.spec().clone();
        let paint = match paint_observation(p, spec.owner_bounds) {
            Ok(p) => p,
            Err(e) => {
                self.errors.push(e);
                PaintObservation::Solid(Color::rgba(0, 0, 0, 0))
            }
        };
        if self.state.ctm != spec.expected_ctm {
            self.errors
                .push("CTM differs from independent owner mapping".into());
        }
        if map_point(spec.expected_ctm, spec.owner_bounds.origin) != spec.native_owner.origin {
            self.errors
                .push("owner mapping does not place declared native owner".into());
        }
        let clips = self.validate_clips();
        if self.state.layers != spec.expected_layers {
            self.errors
                .push("layer opacity stack differs from declared recipe".into());
        }
        let global_ordinal = self.global_ordinal - 1;
        let target = if component {
            if r != self.canonical_rect()
                || radius != spec.radius
                || *s != spec.stroke
                || solid(&spec.paint).ok() != solid(p).ok()
            {
                self.errors.push(format!("component recipe mismatch: rect={r:?} radius={radius} stroke={s:?} paint={p:?}"));
            }
            if !spec.expected_draw_ordinals.contains(&ordinal) {
                self.errors
                    .push("component drawing order differs from recipe".into());
            }
            spec.target
        } else {
            Rect::<Local>::new(
                r.origin.x - spec.owner_bounds.origin.x,
                r.origin.y - spec.owner_bounds.origin.y,
                r.size.width,
                r.size.height,
            )
        };
        let [a, b, c, d, _, _] = self.state.ctm.as_array();
        self.raw_states.push(format!(
            "owner={:?} actual_rect={r:?} actual_ctm={:?} actual_clips={:?}",
            spec.owner, self.state.ctm, self.state.clips
        ));
        Observation {
            target,
            radius,
            stroke: *s,
            paint,
            owner_size: spec.owner_bounds.size,
            linear_ctm: [a, b, c, d],
            clips,
            draw_ordinal: ordinal,
            global_ordinal,
            layers: self.state.layers.clone(),
            component,
        }
    }
}
impl openapp_paint::PainterSealForTest for Recorder<'_> {}
impl Painter for Recorder<'_> {
    fn save(&mut self) {
        self.stack.push(SavedState::Save(self.state.clone()));
        forward!(self, save());
    }
    fn restore(&mut self) {
        match self.stack.pop() {
            Some(SavedState::Save(state)) => self.state = state,
            Some(SavedState::Layer(state)) => {
                self.state = state;
                self.errors.push("restore crossed an active layer".into());
            }
            None => self.errors.push("unbalanced restore".into()),
        }
        forward!(self, restore());
    }
    fn translate(&mut self, x: f32, y: f32) {
        self.state.ctm = self.state.ctm.compose(Affine::translate(x, y));
        forward!(self, translate(x, y));
    }
    fn scale(&mut self, x: f32, y: f32) {
        self.state.ctm = self.state.ctm.compose(Affine::scale(x, y));
        forward!(self, scale(x, y));
    }
    fn rotate(&mut self, r: f32) {
        self.state.ctm = self.state.ctm.compose(Affine::rotate(r));
        forward!(self, rotate(r));
    }
    fn concat(&mut self, m: Affine) {
        self.state.ctm = self.state.ctm.compose(m);
        forward!(self, concat(m));
    }
    fn clip_rect(&mut self, r: Rect<Committed>) {
        self.state.clips.push(ClipOp {
            ctm: self.state.ctm,
            geometry: ClipGeometry::Rect(r),
        });
        forward!(self, clip_rect(r));
    }
    fn clip_rrect(&mut self, r: Rect<Committed>, v: f32) {
        self.state.clips.push(ClipOp {
            ctm: self.state.ctm,
            geometry: ClipGeometry::RRect(r, v),
        });
        forward!(self, clip_rrect(r, v));
    }
    fn fill_rect(&mut self, r: Rect<Committed>, p: &Paint) {
        self.note("fill_rect");
        self.ink_rect("fill_rect", r, None, p, None);
        forward!(self, fill_rect(r, p));
    }
    fn fill_rrect(&mut self, r: Rect<Committed>, v: f32, p: &Paint) {
        self.note("fill_rrect");
        self.ink_rect("fill_rrect", r, Some(v), p, None);
        forward!(self, fill_rrect(r, v, p));
    }
    fn stroke_rect(&mut self, r: Rect<Committed>, p: &Paint, s: &Stroke) {
        self.note("stroke_rect");
        self.reject_undeclared_stroke("stroke_rect");
        self.ink_unknown("stroke_rect", Some(r), ink_order::stroke_reach(*s));
        forward!(self, stroke_rect(r, p, s));
    }
    fn stroke_rrect(&mut self, r: Rect<Committed>, v: f32, p: &Paint, s: &Stroke) {
        let ordinal = self.draw_ordinal;
        self.note("stroke_rrect");
        if self.owns() {
            self.owner_stroke_count += 1;
            let component = self.spec().expected_draw_ordinals.contains(&ordinal)
                || solid(p).ok() == solid(&self.spec().paint).ok();
            // Preserve the damage operator actually active at this emission;
            // a later clip call cannot retroactively constrain an earlier stroke.
            self.submission_damage.push(
                self.state
                    .clips
                    .iter()
                    .filter_map(|clip| match &clip.geometry {
                        ClipGeometry::Damage(rects) => Some(rects.clone()),
                        _ => None,
                    })
                    .collect(),
            );
            let observation = self.validate_submission(r, v, p, s, ordinal, component);
            self.submitted.push(observation);
            if component {
                self.component_count += 1;
                self.ink_component();
                self.actual.stroke_rrect(r, v, p, s);
                // Independent canonical recipe: never substitute the observed op.
                let canonical_rect = self.canonical_rect();
                let spec = self.spec().clone();
                self.canonical
                    .stroke_rrect(canonical_rect, spec.radius, &spec.paint, &spec.stroke);
                return;
            }
        }
        self.ink_rect("stroke_rrect", r, Some(v), p, Some(*s));
        forward!(self, stroke_rrect(r, v, p, s));
    }
    fn fill_path(&mut self, p: &Path, v: &Paint) {
        self.note("fill_path");
        self.ink_unknown("fill_path", p.bounds(), 0.0);
        forward!(self, fill_path(p, v));
    }
    fn stroke_path(&mut self, p: &Path, v: &Paint, s: &Stroke) {
        self.note("stroke_path");
        self.reject_undeclared_stroke("stroke_path");
        self.ink_unknown("stroke_path", p.bounds(), ink_order::stroke_reach(*s));
        forward!(self, stroke_path(p, v, s));
    }
    fn stroke_glyph(&mut self, p: &Path, v: &Paint, s: &Stroke) {
        self.note("stroke_glyph");
        self.reject_undeclared_stroke("stroke_glyph");
        self.ink_unknown("stroke_glyph", p.bounds(), ink_order::stroke_reach(*s));
        forward!(self, stroke_glyph(p, v, s));
    }
    fn fill_circle(&mut self, p: Point<Committed>, r: f32, v: &Paint) {
        self.note("fill_circle");
        self.ink_circle(p, r, v);
        forward!(self, fill_circle(p, r, v));
    }
    fn draw_paragraph(&mut self, p: &dyn Paragraph, o: Point<Committed>) {
        self.note("draw_paragraph");
        let ink = p.ink_bounds();
        self.ink_unknown(
            "draw_paragraph",
            Some(Rect::new(
                o.x + ink.origin.x,
                o.y + ink.origin.y,
                ink.size.width,
                ink.size.height,
            )),
            0.0,
        );
        forward!(self, draw_paragraph(p, o));
    }
    fn draw_recorded_paragraph(&mut self, p: &RecordedParagraph, o: Point<Committed>) {
        self.note("draw_recorded_paragraph");
        let ink = p.ink_bounds();
        self.ink_unknown(
            "draw_recorded_paragraph",
            Some(Rect::new(
                o.x + ink.origin.x,
                o.y + ink.origin.y,
                ink.size.width,
                ink.size.height,
            )),
            0.0,
        );
        forward!(self, draw_recorded_paragraph(p, o));
    }
    fn draw_recorded_paragraph_cached(&mut self, p: RecordedParagraph, o: Point<Committed>) {
        self.note("draw_recorded_paragraph_cached");
        let ink = p.ink_bounds();
        self.ink_unknown(
            "draw_recorded_paragraph_cached",
            Some(Rect::new(
                o.x + ink.origin.x,
                o.y + ink.origin.y,
                ink.size.width,
                ink.size.height,
            )),
            0.0,
        );
        self.actual.draw_recorded_paragraph_cached(p.clone(), o);
        self.omitted.draw_recorded_paragraph_cached(p.clone(), o);
        self.canonical.draw_recorded_paragraph_cached(p, o);
    }
    fn draw_paragraph_cached(&mut self, p: Arc<dyn Paragraph>, o: Point<Committed>) {
        self.note("draw_paragraph_cached");
        let ink = p.ink_bounds();
        self.ink_unknown(
            "draw_paragraph_cached",
            Some(Rect::new(
                o.x + ink.origin.x,
                o.y + ink.origin.y,
                ink.size.width,
                ink.size.height,
            )),
            0.0,
        );
        self.actual.draw_paragraph_cached(p.clone(), o);
        self.omitted.draw_paragraph_cached(p.clone(), o);
        self.canonical.draw_paragraph_cached(p, o);
    }
    fn draw_image(&mut self, i: &Image, r: Rect<Committed>) {
        self.note("draw_image");
        self.ink_unknown("draw_image", Some(r), 0.0);
        forward!(self, draw_image(i, r));
    }
    fn draw_image_cached(
        &mut self,
        key: openapp_paint::ImageHash,
        decoder: &dyn Fn() -> Result<Image, openapp_paint::ImageDecodeError>,
        r: Rect<Committed>,
    ) {
        self.note("draw_image_cached");
        self.ink_unknown("draw_image_cached", Some(r), 0.0);
        // One source decode, shared by the three independent backend caches.
        let decoded = std::cell::OnceCell::new();
        let shared = || match decoded.get_or_init(|| decoder().map_err(|e| e.to_string())) {
            Ok(image) => Ok(image.clone()),
            Err(message) => Err(openapp_paint::ImageDecodeError::Decode(message.clone())),
        };
        self.actual.draw_image_cached(key, &shared, r);
        self.omitted.draw_image_cached(key, &shared, r);
        self.canonical.draw_image_cached(key, &shared, r);
        if let Some(Err(error)) = decoded.get() {
            self.errors.push(format!(
                "image decode failed during ordered capture: {error}"
            ));
        }
    }
    fn push_layer(&mut self, a: f32) {
        if !a.is_finite() || !(0.0..=1.0).contains(&a) {
            self.errors.push("invalid layer opacity".into());
        }
        self.stack.push(SavedState::Layer(self.state.clone()));
        self.state.layers.push(a);
        forward!(self, push_layer(a));
    }
    fn pop_layer(&mut self) {
        match self.stack.pop() {
            Some(SavedState::Layer(state)) => self.state = state,
            Some(SavedState::Save(state)) => {
                self.state = state;
                self.errors.push("pop_layer crossed a save scope".into());
            }
            None => self.errors.push("unbalanced layer".into()),
        }
        forward!(self, pop_layer());
    }
    fn draw_shadow(&mut self, p: &Path, s: &Shadow) {
        self.note("draw_shadow");
        self.ink_unknown("draw_shadow", None, 0.0);
        forward!(self, draw_shadow(p, s));
    }

    fn fill_rect_effect(&mut self, r: Rect<Committed>, p: &openapp_paint::EffectParams) {
        self.note("fill_rect_effect");
        self.ink_unknown("fill_rect_effect", None, 0.0);
        forward!(self, fill_rect_effect(r, p));
    }
    fn clear_active_clip(&mut self, c: Color) {
        self.clears.push(self.state.clone());
        self.note("clear_active_clip");
        self.ink_clear(c);
        forward!(self, clear_active_clip(c));
    }
    fn clip_to_damage_rects(&mut self, r: &[Rect<Window>]) {
        self.damage_clips.push(r.to_vec());
        self.damage_clip_transforms.push(self.state.ctm);
        self.state.clips.push(ClipOp {
            ctm: self.state.ctm,
            geometry: ClipGeometry::Damage(r.to_vec()),
        });
        forward!(self, clip_to_damage_rects(r));
    }
    fn glyph_count_since_frame_start(&self) -> u32 {
        self.actual.glyph_count_since_frame_start()
    }
    fn fill_pixel_count_since_frame_start(&self) -> u64 {
        self.actual.fill_pixel_count_since_frame_start()
    }
    fn target_retains_content(&self) -> bool {
        self.actual.target_retains_content()
    }
}
fn validate_count(
    spec: &ComponentSpec,
    components: usize,
    owner_strokes: usize,
) -> Result<(), String> {
    if spec.expected_count == 0 || spec.expected_draw_ordinals.len() != spec.expected_count {
        return Err(
            "component contract must require a nonzero exact count and insertion order".into(),
        );
    }
    if components != spec.expected_count || owner_strokes != spec.expected_owner_stroke_count {
        return Err(format!(
            "missing/extra stroke: components{components}/{} owner strokes{owner_strokes}/{}",
            spec.expected_count, spec.expected_owner_stroke_count
        ));
    }
    Ok(())
}
pub(crate) fn capture(
    size: (u32, u32),
    background: Color,
    spec: ComponentSpec,
    draw: impl FnOnce(&mut dyn Painter),
) -> Result<Capture, String> {
    if spec.scale_factor != 1.0 {
        return Err("ordered outline fixture requires unit scale".into());
    }
    solid(&spec.paint)?;
    if !spec.scale_factor.is_finite()
        || spec.scale_factor <= 0.0
        || !spec.radius.is_finite()
        || !spec.stroke.width.is_finite()
        || spec.stroke.width <= 0.0
    {
        return Err("invalid canonical stroke metrics".into());
    }
    let make = || {
        openapp_paint::SkiaPainter::begin_test_frame_into(
            openapp_paint::WindowPainterState::new(),
            size,
            spec.scale_factor,
            background,
        )
    };
    let rect = openapp_paint::snap_stroke_rect(
        translated(spec.target, spec.owner_bounds),
        spec.scale_factor,
        spec.stroke.width,
    );
    let reach = spec.stroke.width * 0.5 + 1.0 / spec.scale_factor;
    let footprint = Rect::new(
        rect.origin.x - reach,
        rect.origin.y - reach,
        rect.size.width + 2.0 * reach,
        rect.size.height + 2.0 * reach,
    );
    let component_clipped = quad(spec.expected_ctm, footprint)
        .iter()
        .any(|p| p.x < 0.0 || p.y < 0.0 || p.x > size.0 as f32 || p.y > size.1 as f32);
    let (mut actual, mut omitted, mut canonical) = (make(), make(), make());
    let (submitted, raw_states, relevant_ink) = {
        let mut recorder = Recorder {
            actual: &mut actual,
            omitted: &mut omitted,
            canonical: &mut canonical,
            size,
            spec: Some(spec),
            deferred_damage: false,
            damage_clips: Vec::new(),
            damage_clip_transforms: Vec::new(),
            clears: Vec::new(),
            state: State {
                ctm: Affine::IDENTITY,
                clips: Vec::new(),
                layers: Vec::new(),
            },
            stack: Vec::new(),
            submitted: Vec::new(),
            raw_states: Vec::new(),
            errors: Vec::new(),
            submission_damage: Vec::new(),
            relevant_ink: Vec::new(),
            draw_ordinal: 0,
            global_ordinal: 0,
            component_count: 0,
            owner_stroke_count: 0,
        };
        draw(&mut recorder);
        if !recorder.stack.is_empty() {
            recorder
                .errors
                .push("unbalanced state stack at frame end".into());
        }
        if let Err(error) = validate_count(
            recorder.spec(),
            recorder.component_count,
            recorder.owner_stroke_count,
        ) {
            recorder.errors.push(error);
        }
        if !recorder.errors.is_empty() {
            return Err(recorder.errors.join("; "));
        }
        let relevant_ink =
            ink_order::normalize(recorder.spec(), size, recorder.relevant_ink.clone(), None)?;
        (recorder.submitted, recorder.raw_states, relevant_ink)
    };
    let read = |p: openapp_paint::SkiaPainter<'static>| {
        let mut state = p.end_test_frame_into();
        let surface = state.surface_mut_for_test().expect("reference surface");
        let info = skia_safe::ImageInfo::new(
            (size.0 as i32, size.1 as i32),
            skia_safe::ColorType::RGBA8888,
            skia_safe::AlphaType::Premul,
            None,
        );
        let mut rgba = vec![0; size.0 as usize * size.1 as usize * 4];
        assert!(surface.read_pixels(&info, &mut rgba, size.0 as usize * 4, (0, 0)));
        rgba
    };
    let (actual, omitted, canonical) = (read(actual), read(omitted), read(canonical));
    if actual != canonical {
        return Err("actual frame differs from independently ordered canonical frame".into());
    }
    if actual == omitted {
        return Err("declared component contributed no visible artwork".into());
    }
    Ok(Capture {
        actual,
        omitted,
        canonical,
        size,
        component_clipped,
        submitted,
        raw_states,
        relevant_ink,
    })
}
pub(crate) fn compare(
    a: &Capture,
    b: &Capture,
    original_compare: impl Fn(&[u8], &[u8]) -> bool,
) -> Result<(), String> {
    if a.size != b.size {
        return Err("reference window sizes differ".into());
    }
    if a.submitted != b.submitted {
        return Err(format!("normalized stroke recipe/owner geometry/paint/CTM/clips/count/order differs; left={:?}; right={:?}",a.raw_states,b.raw_states));
    }
    if a.relevant_ink != b.relevant_ink {
        return Err(format!(
            "ordered relevant ink differs; left={:?}; right={:?}",
            a.relevant_ink, b.relevant_ink
        ));
    }
    if a.actual != a.canonical || b.actual != b.canonical {
        return Err("canonical frame equality lost".into());
    }
    if !a.component_clipped && !b.component_clipped && !original_compare(&a.actual, &b.actual) {
        return Err("fully contained frames violate original comparison".into());
    }
    if !original_compare(&a.omitted, &b.omitted) {
        return Err("noncomponent pixels violate original comparison".into());
    }
    Ok(())
}

#[path = "retained_outline_reference.rs"]
mod retained;
pub(crate) use retained::{record_frame, ValidatedFrame};

#[path = "outline_ink_order.rs"]
mod ink_order;
