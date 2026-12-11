//! Adversarial scenes for the same ordered component-reference API used by the
//! live translation roster. All mutations are actual painter submissions.
use super::canonical_outline_reference::{self as reference, Capture, ComponentSpec};
use openapp_geo::space::{Committed, Local, Rect, Window};
use openapp_geo::{Affine, WidgetId};
use openapp_paint::{Color, Paint, Painter, Stroke};
use openapp_signals::{FieldTag, SignalRuntime};

#[derive(Clone, Copy)]
pub(crate) enum Mutation {
    None,
    Translation,
    Radius,
    Width,
    Paint,
    Alpha,
    Ctm,
    Clip,
    Missing,
    ExtraStroke,
    ExtraNoncandidateInk,
    LaterBorder,
    NaiveFinalOverlay,
    LayerAlpha,
    ForeignLaterBorder,
    ForeignNaiveFinalOverlay,
}
fn owner() -> WidgetId {
    WidgetId::from_raw(std::num::NonZeroU64::new(912_031).unwrap())
}
fn spec(contained: bool) -> ComponentSpec {
    ComponentSpec {
        owner: owner(),
        owner_bounds: Rect::<Committed>::new(0.0, 0.0, 64.0, 48.0),
        native_owner: Rect::<Window>::new(0.0, 0.0, 64.0, 48.0),
        expected_ctm: Affine::IDENTITY,
        expected_clips: Vec::new(),
        expected_raw_clips: Vec::new(),
        expected_layers: Vec::new(),
        target: Rect::<Local>::new(if contained { 10.0 } else { -4.0 }, 8.0, 40.0, 24.0),
        radius: 9.0,
        stroke: Stroke::default().with_width(2.0),
        paint: Paint::Solid(Color::rgb(210, 30, 90)),
        scale_factor: 1.0,
        expected_count: 1,
        expected_owner_stroke_count: 1,
        expected_draw_ordinals: vec![0],
    }
}
fn render(mutation: Mutation, contained: bool) -> Result<Capture, String> {
    let mut recipe = spec(contained);
    if matches!(mutation, Mutation::NaiveFinalOverlay) {
        recipe.expected_draw_ordinals = vec![1];
    }
    // The test scene's owner is the committed origin. This literal arithmetic
    // is the independent producer, not a cast of actual submitted geometry.
    let mut target = Rect::<Committed>::new(if contained { 10.0 } else { -4.0 }, 8.0, 40.0, 24.0);
    let mut radius = 9.0;
    let mut stroke = Stroke::default().with_width(2.0);
    let mut paint = Paint::Solid(Color::rgb(210, 30, 90));
    match mutation {
        Mutation::Translation => target.origin.x += 1.0,
        Mutation::Radius => radius += 1.0,
        Mutation::Width => stroke.width += 1.0,
        Mutation::Paint => paint = Paint::Solid(Color::rgb(20, 170, 90)),
        Mutation::Alpha => paint = Paint::Solid(Color::rgba(210, 30, 90, 128)),
        _ => {}
    }
    reference::capture((64, 48), Color::rgb(242, 242, 242), recipe, move |p| {
        let _owner = SignalRuntime::push_widget_tracking(owner(), FieldTag::PaintOnly);
        p.save();
        if matches!(mutation, Mutation::LayerAlpha) {
            p.push_layer(0.5);
        }
        if matches!(mutation, Mutation::Ctm) {
            p.translate(1.0, 0.0);
        }
        if matches!(mutation, Mutation::Clip) {
            p.clip_rect(Rect::<Committed>::new(3.0, 0.0, 61.0, 48.0));
        }
        let border = |p: &mut dyn Painter| {
            p.fill_rect(
                Rect::<Committed>::new(0.0, 6.0, 40.0, 7.0),
                &Paint::Solid(Color::rgb(15, 25, 35)),
            )
        };
        let foreign_border = |p: &mut dyn Painter| {
            let foreign = WidgetId::from_raw(std::num::NonZeroU64::new(912_032).unwrap());
            let _foreign = SignalRuntime::push_widget_tracking(foreign, FieldTag::PaintOnly);
            border(p);
        };
        if matches!(mutation, Mutation::NaiveFinalOverlay) {
            border(p);
        }
        if matches!(mutation, Mutation::ForeignNaiveFinalOverlay) {
            foreign_border(p);
        }
        if !matches!(mutation, Mutation::Missing) {
            p.stroke_rrect(target, radius, &paint, &stroke);
        }
        if matches!(mutation, Mutation::ExtraStroke) {
            p.stroke_rrect(target, radius, &paint, &stroke);
        }
        if matches!(mutation, Mutation::ExtraNoncandidateInk) {
            p.fill_rect(
                Rect::<Committed>::new(15.0, 7.0, 4.0, 4.0),
                &Paint::Solid(Color::rgb(2, 3, 4)),
            );
        }
        if matches!(mutation, Mutation::LaterBorder) {
            border(p);
        }
        if matches!(mutation, Mutation::ForeignLaterBorder) {
            foreign_border(p);
        }
        if matches!(mutation, Mutation::LayerAlpha) {
            p.pop_layer();
        }
        p.restore();
    })
}
fn pair(a: Result<Capture, String>, b: Result<Capture, String>) -> Result<(), String> {
    let a = a?;
    let b = b?;
    reference::compare(&a, &b, |a, b| a == b)
}
pub(crate) fn rejects(mutation: Mutation) {
    // A malformed baseline is never an acceptable reason for rejection.
    let a = render(Mutation::None, false).expect("canonical unmodified scene must capture");
    let result = render(mutation, false).and_then(|b| reference::compare(&a, &b, |a, b| a == b));
    assert!(
        result.is_err(),
        "the declared outline comparison accepted deliberate corruption"
    );
}
pub(crate) fn rejects_both_missing() {
    assert!(
        render(Mutation::None, false).is_ok(),
        "nonempty canonical premise"
    );
    assert!(
        pair(
            render(Mutation::Missing, false),
            render(Mutation::Missing, false)
        )
        .is_err(),
        "two absent components cannot satisfy declared expected_count=1"
    );
}
pub(crate) fn ordered_occlusion() {
    let first = render(Mutation::LaterBorder, false).expect("ordered later border capture");
    let second = render(Mutation::LaterBorder, false).expect("repeat ordered later border capture");
    assert_eq!(
        first.actual, first.canonical,
        "substitution must occur before the later border"
    );
    assert_ne!(
        first.actual, first.omitted,
        "some real ring ink remains visible"
    );
    reference::compare(&first, &second, |a, b| a == b).expect("identical ordered scenes");
    let naive = render(Mutation::NaiveFinalOverlay, false)
        .expect("valid primitive with deliberately wrong layering");
    assert_eq!(
        first.omitted, naive.omitted,
        "omission alone cannot detect the layering error"
    );
    assert_ne!(
        first.actual, naive.actual,
        "a final-image ring overlay paints over the later opaque border"
    );
    assert!(
        reference::compare(&first, &naive, |a, b| a == b).is_err(),
        "the oracle must reject a ring moved after a later occluding border"
    );
}
fn native_contained() -> Vec<u8> {
    use openapp_paint::test_support::{build_test_painter, drain_test_painter};
    use skia_safe::{surfaces, AlphaType, ColorType, ImageInfo};
    let info = ImageInfo::new_n32_premul((64, 48), None);
    let surface = surfaces::raster(&info, None, None).expect("native reference surface");
    let mut painter = build_test_painter(surface);
    painter.fill_rect(
        Rect::<Committed>::new(0.0, 0.0, 64.0, 48.0),
        &Paint::Solid(Color::rgb(242, 242, 242)),
    );
    painter.stroke_rrect(
        Rect::<Committed>::new(10.0, 8.0, 40.0, 24.0),
        9.0,
        &Paint::Solid(Color::rgb(210, 30, 90)),
        &Stroke::default().with_width(2.0),
    );
    let mut surface = drain_test_painter(painter).expect("native reference readback");
    let mut rgba = vec![0u8; 64 * 48 * 4];
    let info = ImageInfo::new((64, 48), ColorType::RGBA8888, AlphaType::Premul, None);
    assert!(surface.read_pixels(&info, &mut rgba, 64 * 4, (0, 0)));
    rgba
}
pub(crate) fn contained_positive() {
    let a = render(Mutation::None, true).expect("fully contained scene");
    let b = render(Mutation::None, true).expect("fully contained repeat");
    assert_eq!(
        a.actual,
        native_contained(),
        "the helper must preserve the original native drawing bytes"
    );
    assert_eq!(a.actual, a.canonical);
    assert_eq!(
        a.actual, b.actual,
        "fully contained native bytes stay exact"
    );
    assert_ne!(
        a.actual, a.omitted,
        "the positive must contain actual ring ink"
    );
    reference::compare(&a, &b, |a, b| a == b).expect("contained exact-byte comparison");
}

pub(crate) fn foreign_ordered_occlusion() {
    let first =
        render(Mutation::ForeignLaterBorder, false).expect("ordered foreign border capture");
    let second =
        render(Mutation::ForeignLaterBorder, false).expect("repeat ordered foreign border capture");
    reference::compare(&first, &second, |a, b| a == b).expect("identical foreign-owner sequence");
    let naive = render(Mutation::ForeignNaiveFinalOverlay, false)
        .expect("valid owner-local recipe with foreign border moved before it");
    assert_eq!(
        first.omitted, naive.omitted,
        "omission alone loses foreign compositing order"
    );
    assert_ne!(
        first.actual, naive.actual,
        "foreign occlusion must actually change ring pixels"
    );
    assert!(
        reference::compare(&first, &naive, |a, b| a == b).is_err(),
        "a foreign owner's border cannot be moved before the ring invisibly to the oracle"
    );
}

pub(crate) fn declared_clips_and_layers_match_native() {
    use reference::{Clip, ClipGeometry, ClipOp};
    for kind in 0..3 {
        let mut recipe = spec(true);
        let clip = match kind {
            0 => Clip::WindowRect(Rect::<Window>::new(2.0, 3.0, 58.0, 40.0)),
            1 => Clip::OwnerRect(Rect::<Local>::new(2.0, 3.0, 58.0, 40.0)),
            _ => Clip::OwnerRRect(Rect::<Local>::new(2.0, 3.0, 58.0, 40.0), 4.0),
        };
        recipe.expected_clips = vec![clip.clone()];
        let raw_rect = Rect::<Committed>::new(2.0, 3.0, 58.0, 40.0);
        recipe.expected_raw_clips = vec![ClipOp {
            ctm: Affine::IDENTITY,
            geometry: if kind == 2 {
                ClipGeometry::RRect(raw_rect, 4.0)
            } else {
                ClipGeometry::Rect(raw_rect)
            },
        }];
        recipe.expected_layers = vec![0.75];
        let draw = |p: &mut dyn Painter| {
            let _owner = SignalRuntime::push_widget_tracking(owner(), FieldTag::PaintOnly);
            p.save();
            if kind == 2 {
                p.clip_rrect(raw_rect, 4.0);
            } else {
                p.clip_rect(raw_rect);
            }
            p.push_layer(0.75);
            p.save();
            p.stroke_rrect(
                Rect::<Committed>::new(10.0, 8.0, 40.0, 24.0),
                9.0,
                &Paint::Solid(Color::rgb(210, 30, 90)),
                &Stroke::default().with_width(2.0),
            );
            p.restore();
            p.pop_layer();
            p.restore();
            // Outside the declared clip, after both scope restorations. Its
            // opaque bytes prove neither clipping nor layer alpha leaked.
            p.fill_rect(
                Rect::<Committed>::new(0.0, 0.0, 1.0, 1.0),
                &Paint::Solid(Color::rgb(4, 70, 220)),
            );
        };
        let observed =
            reference::capture((64, 48), Color::rgb(242, 242, 242), recipe.clone(), draw)
                .expect("matching independently declared clip and active layer stack");
        let repeated = reference::capture((64, 48), Color::rgb(242, 242, 242), recipe, draw)
            .expect("repeat matching state capture");
        assert_eq!(observed.submitted.len(), 1);
        assert_eq!(observed.submitted[0].clips, vec![clip]);
        assert_eq!(observed.submitted[0].layers, vec![0.75]);
        assert_eq!(observed.submitted[0].draw_ordinal, 0);
        assert_eq!(observed.submitted[0].global_ordinal, 0);
        assert_eq!(observed.actual, observed.canonical);
        assert_ne!(observed.actual, observed.omitted);
        assert_eq!(
            &observed.actual[..4],
            &[4, 70, 220, 255],
            "clip and opacity must restore before later ink"
        );
        reference::compare(&observed, &repeated, |a, b| a == b)
            .expect("exact declared state repeat");

        // Separate unwrapped native path; no recorder's observations or
        // canonical normalizer contribute to this reference.
        use openapp_paint::test_support::{build_test_painter, drain_test_painter};

        use skia_safe::{surfaces, AlphaType, ColorType, ImageInfo};
        let surface =
            surfaces::raster(&ImageInfo::new_n32_premul((64, 48), None), None, None).unwrap();
        let mut native = build_test_painter(surface);
        native.fill_rect(
            Rect::<Committed>::new(0.0, 0.0, 64.0, 48.0),
            &Paint::Solid(Color::rgb(242, 242, 242)),
        );
        draw(&mut native);
        let mut surface = drain_test_painter(native).unwrap();
        let mut bytes = vec![0; 64 * 48 * 4];
        let info = ImageInfo::new((64, 48), ColorType::RGBA8888, AlphaType::Unpremul, None);
        assert!(surface.read_pixels(&info, &mut bytes, 64 * 4, (0, 0)));
        assert_eq!(
            observed.actual, bytes,
            "declared clip/layer forwarding must preserve exact native bytes"
        );
    }
}

#[derive(Clone, Copy)]
pub(crate) enum OccludedStroke {
    Rect,
    Path,
    Glyph,
}
fn draw_occluded_scene(p: &mut dyn Painter, extra: Option<OccludedStroke>, cover: bool) {
    let _owner = SignalRuntime::push_widget_tracking(owner(), FieldTag::PaintOnly);
    p.stroke_rrect(
        Rect::<Committed>::new(-4.0, 8.0, 40.0, 24.0),
        9.0,
        &Paint::Solid(Color::rgb(210, 30, 90)),
        &Stroke::default().with_width(2.0),
    );
    if let Some(extra) = extra {
        let rect = Rect::<Committed>::new(17.0, 17.0, 4.0, 4.0);
        let ink = Paint::Solid(Color::rgb(2, 3, 4));
        let stroke = Stroke::default().with_width(2.0);
        match extra {
            OccludedStroke::Rect => p.stroke_rect(rect, &ink, &stroke),
            OccludedStroke::Path => {
                p.stroke_path(&openapp_paint::Path::rounded_rect(rect, 1.0), &ink, &stroke)
            }
            OccludedStroke::Glyph => {
                p.stroke_glyph(&openapp_paint::Path::rounded_rect(rect, 1.0), &ink, &stroke)
            }
        }
    }
    if cover {
        p.fill_rect(
            Rect::<Committed>::new(14.0, 14.0, 12.0, 12.0),
            &Paint::Solid(Color::rgb(242, 242, 242)),
        );
    }
}
fn native_occluded_scene(extra: Option<OccludedStroke>, cover: bool) -> Vec<u8> {
    use openapp_paint::test_support::{build_test_painter, drain_test_painter};
    use skia_safe::{surfaces, AlphaType, ColorType, ImageInfo};
    let surface = surfaces::raster(&ImageInfo::new_n32_premul((64, 48), None), None, None).unwrap();
    let mut native = build_test_painter(surface);
    native.fill_rect(
        Rect::<Committed>::new(0.0, 0.0, 64.0, 48.0),
        &Paint::Solid(Color::rgb(242, 242, 242)),
    );
    draw_occluded_scene(&mut native, extra, cover);
    let mut surface = drain_test_painter(native).unwrap();
    let mut bytes = vec![0; 64 * 48 * 4];
    let info = ImageInfo::new((64, 48), ColorType::RGBA8888, AlphaType::Unpremul, None);
    assert!(surface.read_pixels(&info, &mut bytes, 64 * 4, (0, 0)));
    bytes
}
pub(crate) fn rejects_occluded_stroke(extra: OccludedStroke) {
    let native_reference = native_occluded_scene(None, true);
    assert_ne!(
        native_occluded_scene(Some(extra), false),
        native_occluded_scene(None, false),
        "the extra primitive must really paint before the later occluder"
    );
    assert_eq!(native_occluded_scene(Some(extra), true), native_reference,
        "opaque later ink must hide every extra pixel, leaving metadata as the discriminating proof");
    let first = reference::capture((64, 48), Color::rgb(242, 242, 242), spec(false), |p| {
        draw_occluded_scene(p, None, true)
    })
    .expect("declared ring with later opaque cover");
    assert_eq!(first.actual, native_reference);
    let result = reference::capture((64, 48), Color::rgb(242, 242, 242), spec(false), |p| {
        draw_occluded_scene(p, Some(extra), true)
    })
    .and_then(|corrupted| {
        assert_eq!(
            corrupted.actual, first.actual,
            "final image alone cannot reveal the extra owned stroke"
        );
        assert_eq!(
            corrupted.omitted, first.omitted,
            "omission image cannot reveal it either"
        );
        reference::compare(&first, &corrupted, |a, b| a == b)
    });
    assert!(
        result.is_err(),
        "metadata accepted an undeclared, fully occluded owned stroke"
    );
}

pub(crate) fn rejects_compensating_foreign_reorder() {
    let scene = |reversed: bool| {
        reference::capture((64, 48), Color::rgb(242, 242, 242), spec(false), move |p| {
            let foreign = WidgetId::from_raw(std::num::NonZeroU64::new(912_032).unwrap());
            let border = |p: &mut dyn Painter| {
                p.fill_rect(
                    Rect::<Committed>::new(0.0, 6.0, 40.0, 7.0),
                    &Paint::Solid(Color::rgb(15, 25, 35)),
                )
            };
            let disjoint = |p: &mut dyn Painter| {
                p.fill_rect(
                    Rect::<Committed>::new(50.0, 40.0, 3.0, 3.0),
                    &Paint::Solid(Color::rgb(30, 60, 90)),
                )
            };
            {
                let _foreign = SignalRuntime::push_widget_tracking(foreign, FieldTag::PaintOnly);
                if reversed {
                    border(p);
                } else {
                    disjoint(p);
                }
            }
            {
                let _owner = SignalRuntime::push_widget_tracking(owner(), FieldTag::PaintOnly);
                p.stroke_rrect(
                    Rect::<Committed>::new(-4.0, 8.0, 40.0, 24.0),
                    9.0,
                    &Paint::Solid(Color::rgb(210, 30, 90)),
                    &Stroke::default().with_width(2.0),
                );
            }
            {
                let _foreign = SignalRuntime::push_widget_tracking(foreign, FieldTag::PaintOnly);
                if reversed {
                    disjoint(p);
                } else {
                    border(p);
                }
            }
        })
        .expect("both legs have the declared stroke and valid native state")
    };
    let correct = scene(false);
    let reversed = scene(true);
    assert_eq!(
        correct.submitted[0].draw_ordinal,
        reversed.submitted[0].draw_ordinal
    );
    assert_eq!(
        correct.submitted[0].global_ordinal, reversed.submitted[0].global_ordinal,
        "compensating foreign ink keeps the global ordinal unchanged too"
    );
    assert_eq!(
        correct.omitted, reversed.omitted,
        "disjoint foreign fills commute without the ring"
    );
    assert_ne!(
        correct.actual, reversed.actual,
        "their order around the ring changes actual occlusion"
    );
    assert!(
        reference::compare(&correct, &reversed, |a, b| a == b).is_err(),
        "equal candidate ordinals must not hide compensating foreign ink reordered across it"
    );
}

fn damage_timing_frame(late: bool) -> (Result<Capture, String>, Vec<u8>) {
    use openapp_paint::test_support::{build_test_painter, drain_test_painter};
    use skia_safe::{surfaces, AlphaType, ColorType, ImageInfo};
    let make = || {
        let surface =
            surfaces::raster(&ImageInfo::new_n32_premul((64, 48), None), None, None).unwrap();
        let mut painter = build_test_painter(surface);
        painter.fill_rect(
            Rect::<Committed>::new(0.0, 0.0, 64.0, 48.0),
            &Paint::Solid(Color::rgb(242, 242, 242)),
        );
        painter
    };
    let (mut actual, mut omitted, mut canonical) = (make(), make(), make());
    let recipe = spec(false);
    // Independent published frame damage is identical in both legs. Only
    // when the actual painter installs it relative to the stroke changes.
    let damage = [Rect::<Window>::new(0.0, 0.0, 22.0, 48.0)];
    let receipt = reference::record_frame(
        (64, 48),
        true,
        Some(recipe.clone()),
        &mut actual,
        &mut omitted,
        &mut canonical,
        |p| {
            p.save();
            if !late {
                p.clip_to_damage_rects(&damage);
            }
            {
                let _owner = SignalRuntime::push_widget_tracking(owner(), FieldTag::PaintOnly);
                p.stroke_rrect(
                    Rect::<Committed>::new(-4.0, 8.0, 40.0, 24.0),
                    9.0,
                    &Paint::Solid(Color::rgb(210, 30, 90)),
                    &Stroke::default().with_width(2.0),
                );
            }
            if late {
                p.clip_to_damage_rects(&damage);
            }
            p.restore();
        },
    );
    let read = |p| {
        let mut surface = drain_test_painter(p).unwrap();
        let mut bytes = vec![0; 64 * 48 * 4];
        let info = ImageInfo::new((64, 48), ColorType::RGBA8888, AlphaType::Premul, None);
        assert!(surface.read_pixels(&info, &mut bytes, 64 * 4, (0, 0)));
        bytes
    };
    let (actual, omitted, canonical) = (read(actual), read(omitted), read(canonical));
    assert_eq!(
        actual, canonical,
        "each ordered replay is locally faithful even for the faulty clip timing"
    );
    let pixels = actual.clone();
    let result = receipt
        .validate(Some(&recipe), &damage, None)
        .and_then(|validated| {
            validated
                .ok_or_else(|| "declared ring must produce a receipt".to_owned())?
                .capture(actual, omitted, canonical)
        });
    (result, pixels)
}
pub(crate) fn rejects_damage_clip_installed_after_stroke() {
    let (early, early_pixels) = damage_timing_frame(false);
    let early = early.expect("damage installed before the component is valid");
    let (late, late_pixels) = damage_timing_frame(true);
    assert_ne!(
        early_pixels, late_pixels,
        "the independently declared cut must actually clip the ring"
    );
    let result = late.and_then(|late| {
        assert_eq!(early.omitted, late.omitted);
        reference::compare(&early, &late, |a, b| a == b)
    });
    assert!(
        result.is_err(),
        "a later frame clip cannot be assigned retroactively to an earlier stroke"
    );
}

fn integer_background_at_fractional_owner(shift: (f32, f32), move_background: f32) -> Capture {
    let mut recipe = spec(false);
    recipe.owner_bounds.origin.x = shift.0;
    recipe.owner_bounds.origin.y = 85.6 + shift.1;
    recipe.native_owner.origin.x = recipe.owner_bounds.origin.x;
    recipe.native_owner.origin.y = recipe.owner_bounds.origin.y;
    let target = openapp_paint::snap_stroke_rect(
        Rect::<Committed>::new(
            recipe.owner_bounds.origin.x + recipe.target.origin.x,
            recipe.owner_bounds.origin.y + recipe.target.origin.y,
            recipe.target.size.width,
            recipe.target.size.height,
        ),
        1.0,
        recipe.stroke.width,
    );
    reference::capture((400, 450), Color::rgb(242, 242, 242), recipe, |p| {
        let foreign = WidgetId::from_raw(std::num::NonZeroU64::new(912_032).unwrap());
        {
            let _foreign = SignalRuntime::push_widget_tracking(foreign, FieldTag::PaintOnly);
            p.fill_rect(
                Rect::<Committed>::new(shift.0 + move_background, shift.1, 150.0, 300.0),
                &Paint::Solid(Color::rgb(15, 25, 35)),
            );
        }
        let _owner = SignalRuntime::push_widget_tracking(owner(), FieldTag::PaintOnly);
        p.stroke_rrect(
            target,
            9.0,
            &Paint::Solid(Color::rgb(210, 30, 90)),
            &Stroke::default().with_width(2.0),
        );
    })
    .expect("independently declared fractional owner and integral parent paint")
}
pub(crate) fn integral_ink_uses_exact_declared_raster_basis() {
    let origin = integer_background_at_fractional_owner((0.0, 0.0), 0.0);
    let placed = integer_background_at_fractional_owner((150.0, 110.0), 0.0);
    assert_eq!(origin.relevant_ink,placed.relevant_ink,
        "integral paint must not acquire a fractional error by subtracting an unsnapped owner origin");
}
pub(crate) fn integral_ink_one_pixel_translation_stays_visible() {
    let origin = integer_background_at_fractional_owner((0.0, 0.0), 0.0);
    let moved = integer_background_at_fractional_owner((0.0, 0.0), 1.0);
    assert_ne!(
        origin.actual, moved.actual,
        "control must actually move visible paint"
    );
    assert_ne!(
        origin.relevant_ink, moved.relevant_ink,
        "a one-pixel parent-paint error must remain in the primary order proof"
    );
}
