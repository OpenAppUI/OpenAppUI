//! Immutable native UI spans and state reconstruction at composition cuts.
use super::damage::Region;
use super::{
    executor::Caches, viewport::Viewport, Node, NodeId, NodeKind, ResourceId, Resources, Scene,
    Shape,
};
use crate::skia::{
    painter::{DrawParts, NativeLayer, SkiaTarget},
    rounded_coverage::RoundedCoverage,
};
use crate::{BackdropMaterial, CompositionIsolation};
use openapp_geo::{
    space::{Committed, Rect},
    Affine,
};
use skia_safe::{Canvas, Picture, PictureRecorder};

#[derive(Clone)]
pub(crate) enum StateOp {
    Save,
    Restore,
    Translate(f32, f32),
    Scale(f32, f32),
    Rotate(f32),
    Concat(Affine),
    ClipRect(Rect<Committed>),
    ClipRRect(Rect<Committed>, f32),
    ClipPath(skia_safe::Path),
}
impl StateOp {
    fn apply(&self, canvas: &Canvas) {
        match self {
            Self::Save => {
                canvas.save();
            }
            Self::Restore => {
                canvas.restore();
            }
            Self::Translate(x, y) => {
                canvas.translate((*x, *y));
            }
            Self::Scale(x, y) => {
                canvas.scale((*x, *y));
            }
            Self::Rotate(r) => {
                canvas.rotate(r.to_degrees(), None);
            }
            Self::Concat(a) => {
                let [a, b, c, d, e, f] = a.as_array();
                canvas.concat(&skia_safe::Matrix::new_all(a, c, e, b, d, f, 0., 0., 1.));
            }
            Self::ClipRect(r) => {
                canvas.clip_rect(native(*r), None, false);
            }
            Self::ClipRRect(r, radius) => {
                let radius = r.normalized_corner_radius(*radius);
                canvas.clip_rrect(
                    skia_safe::RRect::new_rect_xy(native(*r), radius, radius),
                    None,
                    true,
                );
            }
            Self::ClipPath(path) => {
                canvas.clip_path(path, None, false);
            }
        }
    }
}
fn native(r: Rect<Committed>) -> skia_safe::Rect {
    skia_safe::Rect::from_xywh(r.origin.x, r.origin.y, r.size.width, r.size.height)
}
#[derive(Clone)]
pub(super) enum Content {
    Picture(Picture),
    Material {
        mask: Picture,
        material: BackdropMaterial,
        output: Region,
    },
    Viewport {
        handle: Viewport,
        mask: Picture,
        inverse: Affine,
        bounds: Rect<Committed>,
        size: (u32, u32),
        output: Region,
    },
}
/// One recorded content with its recording identity: minted when the content
/// is recorded, stable across clones of the scene, never derived from the
/// picture's bytes. The UI cache keys on it.
#[derive(Clone)]
enum Item {
    Draw(u64, Content),
    Begin(f32, Option<(u64, Content)>),
    End,
}
thread_local! {
    static NEXT_CONTENT_ID: std::cell::Cell<u64> = const { std::cell::Cell::new(1) };
}
/// A fresh recording identity (per thread; recordings never cross threads).
#[cfg_attr(debug_assertions, inline(never))]
fn mint_content_id() -> u64 {
    NEXT_CONTENT_ID.with(|next| {
        let id = next.get();
        next.set(id.wrapping_add(1).max(1));
        id
    })
}
/// The recorded items as a tree, so groups can be judged by what they hold.
enum Tree {
    Leaf(Item),
    Group {
        opacity: f32,
        material: Option<(u64, Content)>,
        children: Vec<Tree>,
    },
}

/// A group still open while parsing: its opacity, material and children so far.
type OpenGroup = (f32, Option<(u64, Content)>, Vec<Tree>);

fn parse(items: Vec<Item>) -> Result<Vec<Tree>, String> {
    let mut stack: Vec<OpenGroup> = Vec::new();
    let mut roots = Vec::new();
    for item in items {
        match item {
            Item::Begin(opacity, material) => stack.push((opacity, material, Vec::new())),
            Item::End => {
                let (opacity, material, children) =
                    stack.pop().ok_or("unbalanced recorded group")?;
                let group = Tree::Group {
                    opacity,
                    material,
                    children,
                };
                match stack.last_mut() {
                    Some((_, _, siblings)) => siblings.push(group),
                    None => roots.push(group),
                }
            }
            draw => {
                let leaf = Tree::Leaf(draw);
                match stack.last_mut() {
                    Some((_, _, siblings)) => siblings.push(leaf),
                    None => roots.push(leaf),
                }
            }
        }
    }
    if !stack.is_empty() {
        return Err("unclosed recorded group".into());
    }
    Ok(roots)
}

fn picture_of(tree: &Tree) -> Option<&Picture> {
    match tree {
        Tree::Leaf(Item::Draw(_, Content::Picture(picture))) => Some(picture),
        _ => None,
    }
}

/// One picture that draws `pictures` in order, under a Skia layer of
/// `opacity` when one is given. Pictures are referenced, never replayed here.
fn composed(pictures: &[&Picture], opacity: Option<f32>, bounds: skia_safe::Rect) -> Picture {
    let mut recorder = PictureRecorder::new();
    let canvas = recorder.begin_recording(bounds, true);
    if let Some(opacity) = opacity {
        canvas.save_layer_alpha_f(None, opacity);
    }
    for picture in pictures {
        canvas.draw_picture(*picture, None, None);
    }
    if opacity.is_some() {
        canvas.restore();
    }
    recorder
        .finish_recording_as_picture(None)
        .expect("a recording with at least one picture draw")
}

/// Skia composes what Skia can compose: an opacity group that holds only
/// pictures becomes one picture under a Skia layer, and adjacent pictures
/// become one picture. The compositor cuts the recording only where a
/// viewport or a backdrop material needs the GPU between two spans.
fn collapse(nodes: Vec<Tree>, bounds: skia_safe::Rect) -> Vec<Tree> {
    let mut out: Vec<Tree> = Vec::new();
    for node in nodes {
        let node = match node {
            Tree::Group {
                opacity,
                material: None,
                children,
            } => {
                let children = collapse(children, bounds);
                if children.is_empty() {
                    continue;
                }
                if children.iter().all(|c| picture_of(c).is_some()) {
                    let pictures: Vec<&Picture> = children.iter().filter_map(picture_of).collect();
                    Tree::Leaf(Item::Draw(
                        mint_content_id(),
                        Content::Picture(composed(&pictures, Some(opacity), bounds)),
                    ))
                } else {
                    Tree::Group {
                        opacity,
                        material: None,
                        children,
                    }
                }
            }
            Tree::Group {
                opacity,
                material,
                children,
            } => Tree::Group {
                opacity,
                material,
                children: collapse(children, bounds),
            },
            leaf => leaf,
        };
        out.push(node);
    }
    // Merge runs of adjacent pictures into one.
    let mut merged: Vec<Tree> = Vec::with_capacity(out.len());
    let mut run: Vec<Tree> = Vec::new();
    let flush = |run: &mut Vec<Tree>, merged: &mut Vec<Tree>| {
        if run.len() > 1 {
            let pictures: Vec<&Picture> = run.iter().filter_map(picture_of).collect();
            merged.push(Tree::Leaf(Item::Draw(
                mint_content_id(),
                Content::Picture(composed(&pictures, None, bounds)),
            )));
            run.clear();
        } else if let Some(single) = run.pop() {
            merged.push(single);
        }
    };
    for node in out {
        if picture_of(&node).is_some() {
            run.push(node);
        } else {
            flush(&mut run, &mut merged);
            merged.push(node);
        }
    }
    flush(&mut run, &mut merged);
    merged
}

fn flatten(nodes: Vec<Tree>, items: &mut Vec<Item>) {
    for node in nodes {
        match node {
            Tree::Leaf(item) => items.push(item),
            Tree::Group {
                opacity,
                material,
                children,
            } => {
                items.push(Item::Begin(opacity, material));
                flatten(children, items);
                items.push(Item::End);
            }
        }
    }
}

fn fold(items: Vec<Item>, bounds: skia_safe::Rect) -> Result<Vec<Item>, String> {
    let tree = collapse(parse(items)?, bounds);
    let mut out = Vec::new();
    flatten(tree, &mut out);
    Ok(out)
}
/// A full immutable scene recording; contains no widget callback or live canvas.
#[derive(Clone)]
pub struct RecordedScene {
    pub(super) extent: (u32, u32),
    pub(super) scale: f32,
    items: Vec<Item>,
}
impl Content {
    pub(super) fn picture(&self) -> &Picture {
        match self {
            Self::Picture(p) => p,
            Self::Material { mask, .. } | Self::Viewport { mask, .. } => mask,
        }
    }
}
impl RecordedScene {
    pub(super) fn visible_viewports(&self) -> std::collections::BTreeSet<u64> {
        let mut stack = vec![true];
        let mut visible = std::collections::BTreeSet::new();
        for item in &self.items {
            match item {
                Item::Begin(opacity, _) => stack.push(*stack.last().unwrap() && *opacity > 0.),
                Item::End => {
                    stack.pop();
                }
                Item::Draw(_, Content::Viewport { handle, output, .. })
                    if *stack.last().unwrap() && !output.empty() =>
                {
                    visible.insert(handle.id());
                }
                _ => (),
            }
        }
        visible
    }

    pub(super) fn contents(&self) -> impl Iterator<Item = &Content> {
        self.items.iter().filter_map(|i| match i {
            Item::Draw(_, c) | Item::Begin(_, Some((_, c))) => Some(c),
            _ => None,
        })
    }

    /// Every content with its recording identity, in recording order.
    pub(super) fn contents_with_ids(&self) -> impl Iterator<Item = (u64, &Content)> {
        self.items.iter().filter_map(|i| match i {
            Item::Draw(id, c) | Item::Begin(_, Some((id, c))) => Some((*id, c)),
            _ => None,
        })
    }
    /// Ordered semantic trace from the same P1 planner used by GPU execution.
    pub fn trace(&self, generation: u64) -> Result<Vec<super::TraceEvent>, String> {
        let (scene, resources) = self.graph(generation)?;
        Ok(super::plan(&scene, &resources)
            .map_err(|e| format!("{e:?}"))?
            .trace()
            .to_vec())
    }
    pub(super) fn graph(&self, generation: u64) -> Result<(Scene, Resources<usize>), String> {
        let shape = Shape::rect(0., 0., self.extent.0 as f32, self.extent.1 as f32);
        let mut nodes: Vec<Node> = Vec::new();
        let mut roots = Vec::new();
        let mut stack: Vec<usize> = Vec::new();
        let mut resources = Resources::new();
        let mut content = 0;
        for item in &self.items {
            if matches!(item, Item::End) {
                if stack.pop().is_none() {
                    return Err("unbalanced recorded group".into());
                }
                continue;
            }
            let id = NodeId {
                slot: nodes.len() as u64 + 1,
                generation: 0,
            };
            let mut node = match item {
                Item::Begin(opacity, material) => {
                    let mut n = Node::new(id, shape, NodeKind::Group(Vec::new()));
                    n.opacity = *opacity;
                    if let Some((_, Content::Material { material, .. })) = material {
                        n.material = *material;
                        content += 1;
                    }
                    n.isolation = CompositionIsolation::Isolate;
                    n
                }
                Item::Draw(_, c) => {
                    let resource = ResourceId {
                        slot: content as u64,
                        generation: 0,
                        device_generation: generation,
                    };
                    resources.insert(resource, content);
                    content += 1;
                    if let Content::Material { material, .. } = c {
                        let mut n = Node::new(id, shape, NodeKind::Group(Vec::new()));
                        n.material = *material;
                        n
                    } else {
                        Node::new(
                            id,
                            shape,
                            if matches!(c, Content::Viewport { .. }) {
                                NodeKind::Viewport(resource)
                            } else {
                                NodeKind::Segment(resource)
                            },
                        )
                    }
                }
                Item::End => unreachable!(),
            };
            // All geometry/clip state lives in immutable pictures and viewport masks.
            node.transform = Affine::IDENTITY;
            if let Some(&parent) = stack.last() {
                if let NodeKind::Group(children) = &mut nodes[parent].kind {
                    children.push(id);
                }
            } else {
                roots.push(id);
            }
            nodes.push(node);
            if matches!(item, Item::Begin(..)) {
                stack.push(nodes.len() - 1);
            }
        }
        if !stack.is_empty() {
            return Err("unclosed recorded group".into());
        }
        Ok((
            Scene {
                width: self.extent.0,
                height: self.extent.1,
                scale: self.scale,
                device_generation: generation,
                roots,
                nodes,
            },
            resources,
        ))
    }
}
/// A full-frame private recorder using the ordinary Skia drawing implementation.
pub struct SceneRecorder {
    recorder: PictureRecorder,
    extent: (u32, u32),
    scale: f32,
    state: Vec<StateOp>,
    saves: Vec<usize>,
    groups: Vec<(usize, usize)>,
    items: Vec<Item>,
    caches: Caches,
    layers: Vec<NativeLayer>,
    error: Option<String>,
}
impl SceneRecorder {
    /// Begin recording physical output with the same logical scale as platform paint.
    pub fn new(extent: (u32, u32), scale: f32) -> Result<Self, String> {
        Self::with_caches(extent, scale, Caches::new())
    }
    /// Begin recording with the window's warm paint caches — decoded images,
    /// shadow rasters, gradient and effect shaders, laid-out paragraphs —
    /// which [`Self::finish_with_caches`] hands back for the next recording.
    pub(super) fn with_caches(
        extent: (u32, u32),
        scale: f32,
        mut caches: Caches,
    ) -> Result<Self, String> {
        if extent.0 == 0 || extent.1 == 0 || !scale.is_finite() || scale <= 0. {
            return Err("invalid recording extent/scale".into());
        }
        caches.glyphs = 0;
        caches.pixels = 0;
        caches.coverage = RoundedCoverage::for_compositor();
        let mut this = Self {
            recorder: PictureRecorder::new(),
            extent,
            scale,
            state: vec![StateOp::Scale(scale, scale)],
            saves: Vec::new(),
            groups: Vec::new(),
            items: Vec::new(),
            caches,
            layers: Vec::new(),
            error: None,
        };
        this.restart();
        Ok(this)
    }
    fn bounds(&self) -> skia_safe::Rect {
        skia_safe::Rect::from_wh(self.extent.0 as f32, self.extent.1 as f32)
    }
    fn restart(&mut self) {
        let bounds = self.bounds();
        // A bounding hierarchy trims the picture's cull rect to what it draws;
        // the compositor sizes the span's texture by it.
        let canvas = self.recorder.begin_recording(bounds, true);
        for op in &self.state {
            op.apply(canvas);
        }
    }
    fn device_bounds(&mut self, bounds: Rect<Committed>) -> Region {
        let canvas = self.recorder.recording_canvas().unwrap();
        let Some(clip) = canvas.device_clip_bounds() else {
            return Region::default();
        };
        let (mapped, _) = canvas.local_to_device_as_3x3().map_rect(native(bounds));
        if ![mapped.left, mapped.top, mapped.right, mapped.bottom]
            .iter()
            .all(|v| v.is_finite())
        {
            return Region::full(self.extent);
        }
        // One extra pixel includes AA/filter sampling at transformed edges.
        let x = (mapped.left.floor() - 1.).max(clip.left as f32).max(0.) as u32;
        let y = (mapped.top.floor() - 1.).max(clip.top as f32).max(0.) as u32;
        let right = (mapped.right.ceil() + 1.).min(clip.right as f32).max(0.) as u32;
        let bottom = (mapped.bottom.ceil() + 1.).min(clip.bottom as f32).max(0.) as u32;
        Region {
            x,
            y,
            width: right.saturating_sub(x),
            height: bottom.saturating_sub(y),
        }
        .intersect(Region::full(self.extent))
    }
    fn cut(&mut self) {
        if let Some(picture) = self.recorder.finish_recording_as_picture(None) {
            if picture.approximate_op_count() > 0 {
                self.items
                    .push(Item::Draw(mint_content_id(), Content::Picture(picture)));
            }
        }
        self.restart();
    }
    /// Finish a balanced immutable recording. Limits fail before any GPU allocation.
    pub fn finish(self) -> Result<RecordedScene, String> {
        self.finish_with_caches().map(|(scene, _)| scene)
    }
    /// [`Self::finish`], handing the warm paint caches back to the window.
    pub(super) fn finish_with_caches(mut self) -> Result<(RecordedScene, Caches), String> {
        self.cut();
        if let Some(error) = self.error {
            return Err(error);
        }
        if !self.groups.is_empty() || !self.saves.is_empty() {
            return Err("unbalanced scene recording".into());
        }
        let items = fold(std::mem::take(&mut self.items), self.bounds())?;
        let recording_bytes: usize = items
            .iter()
            .filter_map(|item| match item {
                Item::Draw(_, c) | Item::Begin(_, Some((_, c))) => {
                    Some(c.picture().approximate_bytes_used())
                }
                _ => None,
            })
            .sum();
        if recording_bytes > 64 * 1024 * 1024 {
            return Err("recordings exceed 64 MiB per-window budget".into());
        }
        if items.len() > 256 {
            return Err("scene exceeds 256 recorded operations".into());
        }
        Ok((
            RecordedScene {
                extent: self.extent,
                scale: self.scale,
                items,
            },
            self.caches,
        ))
    }
}
impl SkiaTarget for SceneRecorder {
    fn record_material(
        &mut self,
        bounds: Rect<Committed>,
        radius: f32,
        material: BackdropMaterial,
        group_opacity: Option<f32>,
    ) -> bool {
        let output = self.device_bounds(bounds);
        self.cut();
        let mut mask = PictureRecorder::new();
        let canvas = mask.begin_recording(self.bounds(), true);
        for op in &self.state {
            op.apply(canvas);
        }
        let mut paint = skia_safe::Paint::default();
        paint.set_color(skia_safe::Color::WHITE);
        let radius = bounds.normalized_corner_radius(radius);
        canvas.draw_rrect(
            skia_safe::RRect::new_rect_xy(native(bounds), radius, radius),
            &paint,
        );
        let content = Content::Material {
            mask: mask.finish_recording_as_picture(None).unwrap(),
            material,
            output,
        };
        if let Some(opacity) = group_opacity {
            self.items
                .push(Item::Begin(opacity, Some((mint_content_id(), content))));
            self.groups.push((self.state.len(), self.saves.len()));
            self.record_state(StateOp::Save);
            self.recorder.recording_canvas().unwrap().save();
        } else {
            self.items.push(Item::Draw(mint_content_id(), content));
        }
        true
    }

    fn is_vector(&self) -> bool {
        true
    }
    /// The compositor rasterizes the recording at the matrix it was recorded
    /// with, so text and hard clips land on the window's pixels exactly as on
    /// the raster surface.
    fn on_pixel_grid(&self) -> bool {
        true
    }
    fn replays_on_gpu(&self) -> bool {
        true
    }
    fn record_state(&mut self, op: StateOp) {
        match op {
            StateOp::Save => {
                self.saves.push(self.state.len());
                self.state.push(op);
            }
            StateOp::Restore => {
                if let Some(index) = self.saves.pop() {
                    self.state.truncate(index);
                } else {
                    self.error = Some("restore escaped recorded state".into());
                }
            }
            _ => self.state.push(op),
        }
    }
    fn record_viewport(&mut self, viewport: &Viewport, bounds: Rect<Committed>) -> bool {
        if bounds.size.width <= 0. || bounds.size.height <= 0. {
            return true;
        }
        let output = self.device_bounds(bounds);
        let matrix = self
            .recorder
            .recording_canvas()
            .unwrap()
            .local_to_device_as_3x3();
        let mut m = [0.; 9];
        matrix.get_9(&mut m);
        let affine = Affine::from_array([m[0], m[3], m[1], m[4], m[2], m[5]]);
        let Some(inverse) = affine.invert() else {
            return false;
        };
        let width = (bounds.size.width * m[0].hypot(m[3])).ceil();
        let height = (bounds.size.height * m[1].hypot(m[4])).ceil();
        if !width.is_finite() || !height.is_finite() || width > 8192. || height > 8192. {
            return false;
        }
        self.cut();
        let mut mask = PictureRecorder::new();
        let canvas = mask.begin_recording(self.bounds(), true);
        for op in &self.state {
            op.apply(canvas);
        }
        let mut paint = skia_safe::Paint::default();
        paint.set_color(skia_safe::Color::WHITE);
        canvas.draw_rect(native(bounds), &paint);
        let mask = mask.finish_recording_as_picture(None).unwrap();
        self.items.push(Item::Draw(
            mint_content_id(),
            Content::Viewport {
                handle: viewport.clone(),
                mask,
                inverse,
                bounds,
                size: (width.max(1.) as u32, height.max(1.) as u32),
                output,
            },
        ));
        true
    }
    fn push_vector_layer(&mut self, opacity: f32) -> bool {
        self.cut();
        self.items.push(Item::Begin(
            if opacity.is_finite() {
                opacity.clamp(0., 1.)
            } else {
                1.
            },
            None,
        ));
        self.groups.push((self.state.len(), self.saves.len()));
        self.record_state(StateOp::Save);
        self.recorder.recording_canvas().unwrap().save();
        true
    }
    fn pop_vector_layer(&mut self) -> bool {
        self.cut();
        self.items.push(Item::End);
        if let Some((state, saves)) = self.groups.pop() {
            self.state.truncate(state);
            self.saves.truncate(saves);
            self.recorder.finish_recording_as_picture(None);
            self.restart();
        } else {
            self.error = Some("pop without recorded group".into());
        }
        true
    }
    fn layers(&mut self) -> &mut Vec<NativeLayer> {
        &mut self.layers
    }

    fn canvas(&mut self) -> Option<&Canvas> {
        self.recorder.recording_canvas()
    }
    fn draw_parts(&mut self) -> DrawParts<'_> {
        DrawParts {
            canvas: self.recorder.recording_canvas(),
            gradient_cache: &mut self.caches.gradient,
            rounded_coverage: &mut self.caches.coverage,
            effect_cache: &mut self.caches.effect,
            glyph_count: &mut self.caches.glyphs,
            fill_pixel_count: &mut self.caches.pixels,
        }
    }
    fn image_cache(&mut self) -> &mut crate::ImageCache {
        &mut self.caches.image
    }
    fn shadow_cache(&mut self) -> &mut crate::ShadowCache {
        &mut self.caches.shadow
    }
    fn paint_cache(&mut self) -> &mut crate::cache::PaintCache {
        &mut self.caches.paint
    }
    fn glyph_count(&self) -> u32 {
        self.caches.glyphs
    }
    fn fill_pixel_count(&self) -> u64 {
        self.caches.pixels
    }
    fn entry_save_count(&self) -> usize {
        1
    }
    fn needs_full_clear(&self) -> bool {
        false
    }
    fn take_needs_full_clear(&mut self) -> bool {
        false
    }
    fn target_retains_content(&self) -> bool {
        false
    }
    #[cfg(test)]
    fn rounded_coverage_for_test(&self) -> &RoundedCoverage {
        &self.caches.coverage
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Color, Paint, Painter};
    struct Unavailable;
    impl super::super::ViewportFactory for Unavailable {
        fn init(
            &self,
            _: &wgpu::Device,
            _: u64,
        ) -> Result<Box<dyn super::super::ViewportRenderer>, String> {
            Err("not used by recording".into())
        }
    }
    fn viewport() -> Viewport {
        Viewport::new(Unavailable, Color::rgb(30, 60, 90))
    }
    fn pixel(picture: &Picture, x: usize, y: usize) -> [u8; 4] {
        let mut surface = skia_safe::surfaces::raster_n32_premul((64, 64)).unwrap();
        surface.canvas().clear(skia_safe::Color::TRANSPARENT);
        surface.canvas().draw_picture(picture, None, None);
        let info = skia_safe::ImageInfo::new(
            (64, 64),
            skia_safe::ColorType::RGBA8888,
            skia_safe::AlphaType::Premul,
            None,
        );
        let mut bytes = vec![0; 64 * 64 * 4];
        assert!(surface.read_pixels(&info, &mut bytes, 64 * 4, (0, 0)));
        bytes[(y * 64 + x) * 4..(y * 64 + x) * 4 + 4]
            .try_into()
            .unwrap()
    }
    #[test]
    fn cuts_preserve_nested_group_order() {
        let mut r = SceneRecorder::new((64, 64), 1.).unwrap();
        r.push_layer(0.5);
        r.fill_rect(
            Rect::new(0., 0., 40., 40.),
            &Paint::Solid(Color::rgb(255, 0, 0)),
        );
        super::super::draw_viewport(&mut r, &viewport(), Rect::new(0., 0., 20., 20.));
        r.push_layer(0.5);
        r.fill_rect(
            Rect::new(5., 5., 10., 10.),
            &Paint::Solid(Color::rgb(0, 255, 0)),
        );
        r.pop_layer();
        r.pop_layer();
        let trace = r.finish().unwrap().trace(7).unwrap();
        // The outer group holds a viewport and stays a compositor group; the
        // inner group holds only a fill and is composed by Skia inside its span.
        assert_eq!(
            trace
                .iter()
                .filter(|t| matches!(t, super::super::TraceEvent::BeginGroup(_)))
                .count(),
            1
        );
        let viewport = trace
            .iter()
            .position(|t| matches!(t, super::super::TraceEvent::Viewport(_)))
            .unwrap();
        assert!(trace[..viewport]
            .iter()
            .any(|t| matches!(t, super::super::TraceEvent::Segment(_))));
        assert!(trace[viewport + 1..]
            .iter()
            .any(|t| matches!(t, super::super::TraceEvent::Segment(_))));
    }
    #[test]
    fn cut_reconstructs_scale_translation_clip_and_restore() {
        let mut r = SceneRecorder::new((64, 64), 2.).unwrap();
        r.save();
        r.translate(4., 4.);
        r.clip_rrect(Rect::new(0., 0., 12., 12.), 2.);
        super::super::draw_viewport(&mut r, &viewport(), Rect::new(0., 0., 20., 20.));
        r.fill_rect(
            Rect::new(-100., -100., 200., 200.),
            &Paint::Solid(Color::rgb(255, 255, 255)),
        );
        r.restore();
        r.fill_rect(
            Rect::new(22., 22., 2., 2.),
            &Paint::Solid(Color::rgb(255, 0, 0)),
        );
        let scene = r.finish().unwrap();
        let mask = scene
            .contents()
            .find_map(|c| {
                if let Content::Viewport { mask, .. } = c {
                    Some(mask)
                } else {
                    None
                }
            })
            .unwrap();
        assert_eq!(pixel(mask, 14, 14), [255, 255, 255, 255]);
        assert_eq!(pixel(mask, 34, 14), [0, 0, 0, 0]);
        let picture = scene
            .contents()
            .filter_map(|c| {
                if let Content::Picture(p) = c {
                    Some(p)
                } else {
                    None
                }
            })
            .last()
            .unwrap();
        assert_eq!(pixel(picture, 14, 14), [255, 255, 255, 255]);
        assert_eq!(pixel(picture, 34, 14), [0, 0, 0, 0]);
        assert_eq!(pixel(picture, 45, 45), [255, 0, 0, 255]);
    }
    #[test]
    fn unbalanced_scope_is_rejected_before_gpu_work() {
        let mut r = SceneRecorder::new((64, 64), 1.).unwrap();
        r.save();
        assert!(r.finish().is_err());
        let mut r = SceneRecorder::new((64, 64), 1.).unwrap();
        r.push_layer(0.5);
        assert!(r.finish().is_err());
        let mut r = SceneRecorder::new((64, 64), 1.).unwrap();
        r.restore();
        assert!(r.finish().is_err());
    }
    #[test]
    fn viewport_identity_is_stable_and_not_recycled() {
        let first = viewport();
        let clone = first.clone();
        let id = first.id();
        drop(first);
        assert_eq!(id, clone.id());
        assert_ne!(id, viewport().id());
        let before = clone.revision();
        clone.request_frame();
        assert_ne!(before, clone.revision());
    }
    #[test]
    fn immutable_replay_does_not_repeat_user_paint() {
        let calls = std::cell::Cell::new(0);
        let mut r = SceneRecorder::new((64, 64), 1.).unwrap();
        let paint = |r: &mut SceneRecorder| {
            calls.set(calls.get() + 1);
            r.fill_rect(
                Rect::new(0., 0., 64., 64.),
                &Paint::Solid(Color::rgb(30, 60, 90)),
            );
        };
        paint(&mut r);
        let scene = r.finish().unwrap();
        let copy = scene.clone();
        for _ in 0..4 {
            for content in copy.contents() {
                if let Content::Picture(picture) = content {
                    assert_eq!(pixel(picture, 10, 10), [30, 60, 90, 255]);
                }
            }
        }
        assert_eq!(calls.get(), 1);
    }

    /// Release-candidate review (2026-10-29): the recorder paints with the
    /// window's caches and hands them back, so a decoded image survives from
    /// one recording to the next. RED at HEAD: every recording built cold
    /// caches (and a 64-BYTE shadow budget). DO NOT delete / `#[ignore]` / weaken.
    #[test]
    fn warm_caches_survive_across_recordings() {
        let key = crate::ImageHash([7; 32]);
        let decodes = std::cell::Cell::new(0);
        let decoder = || {
            decodes.set(decodes.get() + 1);
            Ok(crate::Image::new_empty())
        };
        let mut caches = Caches::new();
        for _ in 0..2 {
            let mut r = SceneRecorder::with_caches((64, 64), 1., caches).unwrap();
            r.draw_image_cached(key, &decoder, Rect::new(0., 0., 32., 32.));
            let (_scene, returned) = r.finish_with_caches().unwrap();
            caches = returned;
        }
        assert_eq!(
            decodes.get(),
            1,
            "the second recording reuses the decoded image"
        );
        assert_eq!(caches.image.hit_count(), 1);
        assert_eq!(caches.image.miss_count(), 1);
        // The window painter's shadow budget, not an entry count misread as bytes.
        assert_eq!(
            caches.shadow.budget_bytes(),
            crate::ShadowCache::DEFAULT_BUDGET_BYTES
        );
    }

    /// The production scene path records through the warm caches (a
    /// source presence: the live path needs a native window).
    #[test]
    fn the_scene_path_records_through_the_warm_caches() {
        let gpu = include_str!("gpu.rs");
        let body = gpu
            .split("fn scene_inner(")
            .nth(1)
            .expect("precondition: GpuCompositor::scene_inner exists")
            .split("fn frame(")
            .next()
            .expect("the next fn bounds the body");
        assert!(
            body.contains("SceneRecorder::with_caches(") && body.contains("finish_with_caches()"),
            "scene_inner lends the compositor's caches to the recorder and takes them back (RED at HEAD)"
        );
        assert!(
            !body.contains("SceneRecorder::new("),
            "scene_inner must not build a cold recorder (RED at HEAD)"
        );
    }
}
