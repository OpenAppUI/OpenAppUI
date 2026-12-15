//! Immutable actual facade submissions; no app, painter, decoder or widget is retained.
use crate::{Color, EffectParams, Image, Paint, Painter, Path, RecordedParagraph, Shadow, Stroke};
use openapp_geo::space::{Committed, Point, Rect};
use openapp_geo::Affine;
#[derive(Clone)]
pub(super) enum Command {
    Save,
    Restore,
    Translate(f32, f32),
    Scale(f32, f32),
    Rotate(f32),
    Concat(Affine),
    ClipRect(Rect<Committed>),
    ClipRounded(Rect<Committed>, f32),
    FillRect(Rect<Committed>, Paint),
    FillRounded(Rect<Committed>, f32, Paint),
    StrokeRect(Rect<Committed>, Paint, Stroke),
    StrokeRounded(Rect<Committed>, f32, Paint, Stroke),
    FillPath(Path, Paint),
    StrokePath(Path, Paint, Stroke),
    StrokeGlyph(Path, Paint, Stroke),
    Circle(Point<Committed>, f32, Paint),
    Paragraph(RecordedParagraph, Point<Committed>),
    Image(Image, Rect<Committed>),
    MissingImage,
    PushLayer(f32),
    PopLayer,
    Shadow(Path, Shadow),
    Material(Rect<Committed>, f32, crate::BackdropMaterial, Option<f32>),
    Effect(Rect<Committed>, EffectParams),
    Clear(Color),
    Damage(Vec<openapp_geo::Rect>),
    Overlay(bool, [f32; 9]),
}
/// Frozen commands from a real draw. Replay only applies explicit owned resources.
#[derive(Clone, Default)]
pub struct RecordedScene {
    pub(super) commands: Vec<Command>,
    pub(super) initial_matrix: Option<[f32; 9]>,
}
#[cfg(any(test, feature = "__test-support"))]
impl RecordedScene {
    /// Number of actual facade submissions, including state and explicit missing resources.
    pub fn operation_count(&self) -> usize {
        self.commands.len()
    }
    /// Actual rounded fill submissions, in order, without replay or callbacks.
    /// Coordinates are the declared inputs; the scene retains their state ops.
    pub fn rounded_fill_inputs(&self) -> impl Iterator<Item = (Rect<Committed>, f32, &Paint)> {
        self.commands.iter().filter_map(|command| match command {
            Command::FillRounded(rect, radius, paint) => Some((*rect, *radius, paint)),
            _ => None,
        })
    }

    /// Actual immutable paragraph submissions, with their declared origins.
    /// Metadata comes from the submitted resource, never from a rebuilt fixture.
    pub fn paragraph_inputs(&self) -> impl Iterator<Item = (&RecordedParagraph, Point<Committed>)> {
        self.commands.iter().filter_map(|command| match command {
            Command::Paragraph(paragraph, origin) => Some((paragraph, *origin)),
            _ => None,
        })
    }

    /// Actual immutable image resources and destinations in submission order.
    pub fn image_inputs(&self) -> impl Iterator<Item = (&Image, Rect<Committed>)> {
        self.commands.iter().filter_map(|command| match command {
            Command::Image(image, rect) => Some((image, *rect)),
            _ => None,
        })
    }
    /// Replay the same scene after the receiving painter establishes its placement.
    pub fn replay(&self, p: &mut dyn Painter) {
        fn affine(m: [f32; 9]) -> Affine {
            assert_eq!(
                [m[6], m[7], m[8]],
                [0.0, 0.0, 1.0],
                "scene replay refuses perspective"
            );
            Affine::from_array([m[0], m[3], m[1], m[4], m[2], m[5]])
        }
        let incoming = p
            .native_geometry_for_test()
            .expect("scene replay requires the actual backend");
        let source = affine(
            self.initial_matrix
                .expect("empty actual scene cannot be replayed"),
        );
        let placement = affine(incoming.matrix)
            .compose(source.invert().expect("scene source matrix is singular"));
        for command in &self.commands {
            match command {
                Command::Save => p.save(),
                Command::Restore => p.restore(),
                Command::Translate(x, y) => p.translate(*x, *y),
                Command::Scale(x, y) => p.scale(*x, *y),
                Command::Rotate(r) => p.rotate(*r),
                Command::Concat(m) => p.concat(*m),
                Command::ClipRect(r) => p.clip_rect(*r),
                Command::ClipRounded(r, v) => p.clip_rrect(*r, *v),
                Command::FillRect(r, v) => p.fill_rect(*r, v),
                Command::FillRounded(r, n, v) => p.fill_rrect(*r, *n, v),
                Command::StrokeRect(r, v, s) => p.stroke_rect(*r, v, s),
                Command::StrokeRounded(r, n, v, s) => p.stroke_rrect(*r, *n, v, s),
                Command::FillPath(r, v) => p.fill_path(r, v),
                Command::StrokePath(r, v, s) => p.stroke_path(r, v, s),
                Command::StrokeGlyph(r, v, s) => p.stroke_glyph(r, v, s),
                Command::Circle(o, r, v) => p.fill_circle(*o, *r, v),
                Command::Paragraph(r, o) => p.draw_recorded_paragraph(r, *o),
                Command::Image(i, r) => p.draw_image(i, *r),
                Command::MissingImage => {}
                Command::PushLayer(a) => p.push_layer(*a),
                Command::PopLayer => p.pop_layer(),
                Command::Shadow(r, s) => p.draw_shadow(r, s),
                Command::Material(r, n, v, o) => {
                    crate::__private::begin_composition(p, *r, *n, *v, *o, false)
                }
                Command::Effect(r, v) => p.fill_rect_effect(*r, v),
                Command::Clear(c) => p.clear_active_clip(*c),
                Command::Damage(rs) => p.clip_to_damage_rects(rs),
                Command::Overlay(expected, after) => {
                    assert_eq!(
                        crate::__private::prepare_overlay_target(p),
                        *expected,
                        "recorded scene changed its composite route"
                    );
                    // A real window retarget resets its native matrix/clip to that
                    // window. This replay owns the receiving window projection;
                    // apply that SAME projection to the recorded post-retarget
                    // state, rather than translating only its underlying tree.
                    let current = p
                        .native_geometry_for_test()
                        .expect("actual retargeted canvas");
                    p.concat(
                        affine(current.matrix)
                            .invert()
                            .expect("retarget matrix is singular"),
                    );
                    if let Some([left, top, right, bottom]) = incoming.clip {
                        p.clip_rect(Rect::new(
                            left as f32,
                            top as f32,
                            (right - left) as f32,
                            (bottom - top) as f32,
                        ));
                    } else {
                        p.clip_rect(Rect::new(0.0, 0.0, 0.0, 0.0));
                    }
                    p.concat(placement.compose(affine(*after)));
                }
            }
        }
    }
}

#[cfg(test)]
mod controls {
    use super::super::SceneProbe;
    use super::*;
    use crate::{ImageHash, ImageSource, Paragraph, ParagraphRecorder};
    use openapp_geo::{space::Local, Size};
    const SIZE: (u32, u32) = (180, 120);
    struct Glyph;
    impl crate::__private::ParagraphSeal for Glyph {}
    impl Paragraph for Glyph {
        fn intrinsic_size(&self) -> Size {
            Size {
                width: 28.0,
                height: 8.0,
            }
        }
        fn glyph_count(&self) -> u32 {
            4
        }
        fn record(&self, r: &mut ParagraphRecorder) {
            r.fill_rect(
                Rect::<Local>::new(0.0, 0.0, 28.0, 8.0),
                &Paint::<Local>::Solid(Color::rgb(250, 250, 250)),
            );
        }
    }
    fn bytes(state: &mut crate::WindowPainterState) -> Vec<u8> {
        let info = skia_safe::ImageInfo::new(
            (SIZE.0 as i32, SIZE.1 as i32),
            skia_safe::ColorType::RGBA8888,
            skia_safe::AlphaType::Premul,
            None,
        );
        let mut result = vec![0; SIZE.0 as usize * SIZE.1 as usize * 4];
        assert!(state.surface_mut_for_test().unwrap().read_pixels(
            &info,
            &mut result,
            SIZE.0 as usize * 4,
            (0, 0)
        ));
        result
    }
    fn actual() -> (RecordedScene, Vec<u8>) {
        let encoded = crate::test_support::fixtures::sample_png_bytes(4, 4, [230, 40, 90, 255]);
        let key = ImageHash::from_source(&ImageSource::Bytes(encoded.clone().into()));
        let image = Image::from_encoded_bytes(&encoded).unwrap();
        let state = crate::WindowPainterState::for_test_raster(SIZE);
        let mut p =
            crate::SkiaPainter::begin_test_frame_into(state, SIZE, 1.0, Color::rgba(0, 0, 0, 0));
        // Warm the ACTUAL cache. The recorded hit must neither decode again
        // nor increment its hit/miss counters beyond the original draw call.
        p.draw_image_cached(key, &|| Ok(image.clone()), Rect::new(1.0, 1.0, 4.0, 4.0));
        let probe = SceneProbe::default();
        probe.observe_frame(&mut p, SIZE, 1.0, false, |p| {
            p.clear_active_clip(Color::rgb(10, 20, 30));
            p.save();
            p.concat(Affine::IDENTITY);
            p.fill_rrect(
                Rect::new(8.25, 8.5, 120.0, 88.0),
                16.0,
                &Paint::Solid(Color::rgb(70, 110, 150)),
            );
            p.stroke_rrect(
                Rect::new(8.25, 8.5, 120.0, 88.0),
                16.0,
                &Paint::Solid(Color::rgb(230, 230, 230)),
                &Stroke::default(),
            );
            p.clip_rrect(Rect::new(16.0, 16.0, 96.0, 64.0), 8.0);
            p.draw_paragraph(&Glyph, Point::new(28.0, 30.0));
            p.draw_image_cached(
                key,
                &|| panic!("a captured cache hit cannot invoke its decoder"),
                Rect::new(62.5, 40.5, 16.0, 16.0),
            );
            p.restore();
        });
        assert_eq!(p.image_cache().hit_count(), 1);
        assert_eq!(p.image_cache().miss_count(), 1);
        let scene = probe.frame().scene.clone();
        let mut state = p.end_test_frame_into();
        (scene, bytes(&mut state))
    }
    fn render(scene: &RecordedScene) -> Vec<u8> {
        let state = crate::WindowPainterState::for_test_raster(SIZE);
        let mut p =
            crate::SkiaPainter::begin_test_frame_into(state, SIZE, 1.0, Color::rgba(0, 0, 0, 0));
        scene.replay(&mut p);
        let mut state = p.end_test_frame_into();
        bytes(&mut state)
    }
    #[test]
    fn actual_recording_freezes_resources_and_preserves_cached_image_calls() {
        let (scene, expected) = actual();
        assert!(scene.operation_count() > 0);
        let images = scene.image_inputs().collect::<Vec<_>>();
        assert_eq!(
            images.len(),
            1,
            "the actual cached image submission is retained once"
        );
        assert_eq!(images[0].1, Rect::new(62.5, 40.5, 16.0, 16.0));
        assert_eq!((images[0].0.width(), images[0].0.height()), (4, 4));
        assert_eq!(render(&scene), expected);
        assert_eq!(render(&scene), expected);
    }
    #[test]
    fn exact_scene_oracle_rejects_missing_extra_geometry_material_clip_and_matrix() {
        let (scene, expected) = actual();
        let count = scene.operation_count();
        let mut variants = Vec::new();
        let mut changed = scene.clone();
        let index = changed
            .commands
            .iter()
            .position(|c| matches!(c, Command::FillRounded(..)))
            .unwrap();
        if let Command::FillRounded(rect, _, _) = &mut changed.commands[index] {
            rect.origin.x += 1.0;
        }
        variants.push(("one-pixel translation", changed));
        let mut changed = scene.clone();
        if let Command::FillRounded(_, radius, _) = &mut changed.commands[index] {
            *radius += 3.0;
        }
        variants.push(("radius", changed));
        let mut changed = scene.clone();
        if let Command::FillRounded(_, _, paint) = &mut changed.commands[index] {
            *paint = Paint::Solid(Color::rgb(70, 111, 150));
        }
        variants.push(("material", changed));
        let mut changed = scene.clone();
        let index = changed
            .commands
            .iter()
            .position(|c| matches!(c, Command::StrokeRounded(..)))
            .unwrap();
        if let Command::StrokeRounded(_, _, _, stroke) = &mut changed.commands[index] {
            stroke.width += 1.0;
        }
        variants.push(("stroke width", changed));
        let mut changed = scene.clone();
        let index = changed
            .commands
            .iter()
            .position(|c| matches!(c, Command::Concat(_)))
            .unwrap();
        changed.commands[index] = Command::Concat(Affine::translate(1.0, 0.0));
        variants.push(("matrix", changed));
        let mut changed = scene.clone();
        let index = changed
            .commands
            .iter()
            .position(|c| matches!(c, Command::ClipRounded(..)))
            .unwrap();
        if let Command::ClipRounded(rect, _) = &mut changed.commands[index] {
            rect.origin.x += 40.0;
        }
        variants.push(("receiving clip", changed));
        let mut changed = scene.clone();
        changed
            .commands
            .retain(|c| !matches!(c, Command::Paragraph(..)));
        variants.push(("missing glyph submission", changed));
        let mut changed = scene.clone();
        let index = changed
            .commands
            .iter()
            .position(|c| matches!(c, Command::Paragraph(..)))
            .unwrap();
        changed
            .commands
            .insert(index, changed.commands[index].clone());
        variants.push(("extra glyph submission", changed));
        let mut changed = scene.clone();
        let index = changed
            .commands
            .iter()
            .position(|c| matches!(c, Command::Image(..)))
            .unwrap();
        changed.commands[index] = Command::MissingImage;
        variants.push(("missing image artwork", changed));
        for (name, changed) in variants {
            assert!(
                changed.operation_count() != count || render(&changed) != expected,
                "{name}: the exact scene oracle accepted the negative control"
            );
        }
    }
    #[test]
    fn an_empty_scene_is_an_explicit_refusal() {
        let scene = RecordedScene::default();
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| render(&scene))).is_err());
    }
}
