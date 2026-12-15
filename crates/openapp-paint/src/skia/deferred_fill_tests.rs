use super::*;
use crate::skia::painter::{SkiaPainter, SkiaTarget};
use crate::{Color, LinearGradient, Paint, Painter, Shadow, Stroke, WindowPainterState};
use openapp_geo::space::{Point, Rect};

fn rect(l: i32, t: i32, r: i32, b: i32) -> DeviceRect {
    DeviceRect::new(l, t, r, b)
}

fn area(pieces: &[DeviceRect]) -> i64 {
    pieces.iter().map(|p| pixels(*p)).sum()
}

#[test]
fn a_rectangle_without_another_is_the_exact_remainder() {
    let from = rect(0, 0, 10, 10);
    for cut in [
        rect(2, 3, 5, 7),
        rect(-5, -5, 3, 3),
        rect(4, -2, 6, 20),
        rect(0, 0, 10, 10),
        rect(20, 20, 30, 30),
        rect(9, 9, 12, 12),
    ] {
        let mut out = Vec::new();
        without(from, cut, &mut out);
        let shared = from.intersection(cut).map_or(0, pixels);
        assert_eq!(area(&out), 100 - shared, "{cut:?}");
        for (i, a) in out.iter().enumerate() {
            assert!(
                a.intersection(cut).is_none(),
                "{cut:?}: piece inside the cut"
            );
            assert_eq!(a.intersection(from), Some(*a), "{cut:?}: piece outside");
            for b in &out[i + 1..] {
                assert!(a.intersection(*b).is_none(), "{cut:?}: pieces overlap");
            }
        }
    }
}

const SIZE: (u32, u32) = (320, 240);
const BACKDROP: Color = Color::rgb(12, 23, 34);

fn gradient() -> Paint {
    Paint::LinearGradient(LinearGradient::new(
        Point::new(10.0, 0.0),
        Point::new(300.0, 120.0),
        vec![
            (0.0, Color::rgb(0x5E, 0xDE, 0xB6)),
            (1.0, Color::rgb(0x30, 0xAC, 0x9A)),
        ],
    ))
}

/// A frame shaped like an application window: the frame's clear, a gradient
/// workspace, a shadowed page over most of it, and smaller things that touch
/// the workspace beside, across and under the page.
fn scene(p: &mut SkiaPainter<'_>, variant: u32) {
    p.clear_active_clip(BACKDROP);
    p.fill_rect(
        Rect::new(0.0, 0.0, 320.0, 30.0),
        &Paint::Solid(Color::rgb(60, 90, 160)),
    );
    p.fill_rect(Rect::new(0.0, 30.0, 320.0, 210.0), &gradient());
    // A widget that states its bounds, then moves its drawing out of them:
    // an operation of unknown shape lands where the bounds do not say.
    if let Some(watch) = SkiaTarget::ink_watch(p) {
        watch.owner(
            7,
            crate::ink::InkPhase::Body,
            Some(Rect::new(4.0, 60.0, 20.0, 12.0)),
        );
    }
    p.save();
    p.translate(0.0, 90.0);
    p.fill_path(
        &crate::Path::rounded_rect(Rect::new(4.0, 60.0, 20.0, 12.0), 3.0),
        &Paint::Solid(Color::rgb(20, 20, 20)),
    );
    p.restore();
    if let Some(watch) = SkiaTarget::ink_watch(p) {
        watch.owner(0, crate::ink::InkPhase::Body, None);
    }
    // Transparent fills over the workspace: they change nothing.
    p.fill_rect(
        Rect::new(0.0, 30.0, 320.0, 210.0),
        &Paint::Solid(Color::rgba(0, 0, 0, 0)),
    );
    p.fill_rrect(
        Rect::new(0.0, 30.0, 320.0, 210.0),
        0.0,
        &Paint::Solid(Color::rgba(9, 9, 9, 0)),
    );
    // A translucent control on the workspace, before the page.
    p.fill_rrect(
        Rect::new(6.0, 36.0, 20.0, 20.0),
        5.0,
        &Paint::Solid(Color::rgba(255, 255, 255, 90)),
    );
    p.save();
    p.clip_rect(Rect::new(0.0, 30.0, 320.0, 210.0));
    p.translate(0.0, -(variant as f32) * 7.0);
    p.draw_shadow(
        &crate::Path::rounded_rect(Rect::new(40.0, 50.0, 240.0, 260.0), 0.0),
        &Shadow::new(Point::new(0.0, 2.0), 6.0, Color::rgba(0, 0, 0, 80)),
    );
    p.fill_rrect(
        Rect::new(40.0, 50.0, 240.0, 260.0),
        0.0,
        &Paint::Solid(Color::rgb(255, 255, 255)),
    );
    p.fill_rect(
        Rect::new(60.0, 70.0, 200.0, 90.0),
        &Paint::Solid(Color::rgb(40, 100, 230)),
    );
    p.stroke_rect(
        Rect::new(30.5, 40.5, 260.0, 30.0),
        &Paint::Solid(Color::rgb(200, 30, 30)),
        &Stroke::default().with_width(1.0),
    );
    p.restore();
    match variant % 3 {
        0 => {}
        1 => {
            // A translucent layer across page and workspace.
            p.push_layer(0.5);
            p.fill_rect(
                Rect::new(20.0, 100.0, 280.0, 60.0),
                &Paint::Solid(Color::rgb(250, 200, 20)),
            );
            p.pop_layer();
        }
        _ => {
            // A rounded clip with an opaque fill across page and workspace.
            p.save();
            p.clip_rrect(Rect::new(10.0, 120.0, 300.0, 100.0), 24.0);
            p.fill_rect(
                Rect::new(0.0, 100.0, 320.0, 140.0),
                &Paint::Solid(Color::rgb(90, 20, 120)),
            );
            p.restore();
        }
    }
    // A shadow whose box is not filled next: it is drawn whole, over
    // workspace pixels that may still be owed.
    p.draw_shadow(
        &crate::Path::rounded_rect(Rect::new(288.0, 60.0, 26.0, 70.0), 6.0),
        &Shadow::new(Point::new(0.0, 3.0), 8.0, Color::rgba(0, 0, 0, 120)),
    );
    p.save();
    p.translate(1.0, 0.0);
    p.restore();
    // A shadow under a rounded opaque box: drawn around the box only.
    p.draw_shadow(
        &crate::Path::rounded_rect(Rect::new(8.0, 150.0, 26.0, 60.0), 6.0),
        &Shadow::new(Point::new(0.0, 3.0), 8.0, Color::rgba(0, 0, 0, 120)),
    );
    p.fill_rrect(
        Rect::new(8.0, 150.0, 26.0, 60.0),
        6.0,
        &Paint::Solid(Color::rgb(250, 250, 250)),
    );
    // An opaque rounded panel and a bar over everything.
    p.fill_rrect(
        Rect::new(200.0, 150.0, 110.0, 80.0),
        12.0,
        &Paint::Solid(Color::rgb(245, 245, 250)),
    );
    p.fill_rect(
        Rect::new(0.0, 222.0, 320.0, 18.0),
        &Paint::Solid(Color::rgb(60, 90, 160)),
    );
}

/// The last of `frames` frames of the scene, and (pixels written from held
/// fills, pixels held) over that frame.
fn frame(hold: bool, frames: u32) -> (Vec<u8>, (i64, i64)) {
    let mut state = WindowPainterState::for_test_raster(SIZE);
    for index in 0..frames {
        let mut p = SkiaPainter::begin_test_frame_into(state, SIZE, 1.0, BACKDROP);
        p.hold_fills = hold;
        assert!(SkiaTarget::ink_begin(&mut p), "the test store logs its ink");
        scene(&mut p, index);
        if index + 1 == frames {
            SkiaTarget::settle_fills(&mut p);
            let tally = p.held_tally_for_test();
            let mut target = crate::test_support::drain_test_painter(p).unwrap();
            let info = skia_safe::ImageInfo::new(
                (SIZE.0 as i32, SIZE.1 as i32),
                skia_safe::ColorType::RGBA8888,
                skia_safe::AlphaType::Premul,
                None,
            );
            let mut out = vec![0; (SIZE.0 * SIZE.1 * 4) as usize];
            assert!(target.read_pixels(&info, &mut out, SIZE.0 as usize * 4, (0, 0)));
            return (out, tally);
        }
        state = p.end_test_frame_into();
    }
    unreachable!("at least one frame")
}

/// Holding fills back changes no pixel, whatever the scene puts over them,
/// and does leave covered pixels unwritten. One frame is a fresh store, whose
/// clear is drawn whole.
#[test]
fn held_fills_leave_every_pixel_as_immediate_drawing_does() {
    for frames in 1..=5 {
        let (expected, (_, none_held)) = frame(false, frames);
        let (actual, (written, held)) = frame(true, frames);
        assert_eq!(none_held, 0, "the oracle holds nothing");
        let differing = expected
            .chunks_exact(4)
            .zip(actual.chunks_exact(4))
            .filter(|(a, b)| a != b)
            .count();
        assert_eq!(differing, 0, "frames={frames}");
        assert!(held > 0, "frames={frames}: the scene's fills are held");
        assert!(
            written * 2 < held,
            "frames={frames}: most held pixels are covered, wrote {written} of {held}"
        );
    }
}

/// The damage of a frame that repaints a tall strip on the left, a wide band
/// crossing the page, and a small piece in the bottom right corner.
const DAMAGE: [(i32, i32, i32, i32); 3] =
    [(0, 30, 60, 240), (60, 100, 320, 140), (250, 200, 320, 240)];

/// `frames - 1` whole frames of the scene, then one more painted under the
/// [`DAMAGE`] clip: its pixels, and (pixels written from held fills, pixels
/// held) over it.
fn damaged_frame(hold: bool, frames: u32) -> (Vec<u8>, (i64, i64)) {
    let mut state = WindowPainterState::for_test_raster(SIZE);
    for index in 0..frames {
        let mut p = SkiaPainter::begin_test_frame_into(state, SIZE, 1.0, BACKDROP);
        p.hold_fills = hold;
        assert!(SkiaTarget::ink_begin(&mut p), "the test store logs its ink");
        if index + 1 == frames {
            let rects: Vec<openapp_geo::Rect> = DAMAGE
                .iter()
                .map(|&(l, t, r, b)| {
                    openapp_geo::Rect::new(l as f32, t as f32, (r - l) as f32, (b - t) as f32)
                })
                .collect();
            p.save();
            p.clip_to_damage_rects(&rects);
            scene(&mut p, index);
            SkiaTarget::settle_fills(&mut p);
            let tally = p.held_tally_for_test();
            p.restore();
            let mut target = crate::test_support::drain_test_painter(p).unwrap();
            let info = skia_safe::ImageInfo::new(
                (SIZE.0 as i32, SIZE.1 as i32),
                skia_safe::ColorType::RGBA8888,
                skia_safe::AlphaType::Premul,
                None,
            );
            let mut out = vec![0; (SIZE.0 * SIZE.1 * 4) as usize];
            assert!(target.read_pixels(&info, &mut out, SIZE.0 as usize * 4, (0, 0)));
            return (out, tally);
        }
        scene(&mut p, index);
        state = p.end_test_frame_into();
    }
    unreachable!("at least one frame")
}

/// A repaint of several rectangles holds fills back like a repaint of one:
/// inside the damage every pixel is what a whole frame of the same scene
/// paints, outside it every pixel is the previous frame's, and covered
/// pixels are left unwritten.
#[test]
fn a_repaint_of_several_rectangles_holds_fills_back_too() {
    let inside = |x: i32, y: i32| {
        DAMAGE
            .iter()
            .any(|&(l, t, r, b)| x >= l && x < r && y >= t && y < b)
    };
    for frames in 2..=5 {
        let (whole, _) = frame(false, frames);
        let (previous, _) = frame(false, frames - 1);
        let (immediate, (_, none_held)) = damaged_frame(false, frames);
        let (actual, (written, held)) = damaged_frame(true, frames);
        assert_eq!(none_held, 0, "the oracle holds nothing");
        for y in 0..SIZE.1 as i32 {
            for x in 0..SIZE.0 as i32 {
                let at = ((y as u32 * SIZE.0 + x as u32) * 4) as usize;
                let expected = if inside(x, y) { &whole } else { &previous };
                assert_eq!(
                    actual[at..at + 4],
                    expected[at..at + 4],
                    "frames={frames} ({x}, {y}) inside={}",
                    inside(x, y)
                );
                assert_eq!(actual[at..at + 4], immediate[at..at + 4], "({x}, {y})");
            }
        }
        assert!(
            held > 0,
            "frames={frames}: fills are held under several rectangles"
        );
        assert!(written < held, "frames={frames}: wrote {written} of {held}");
    }
}

/// A large repaint beside one too small to be worth holding: a window's
/// text area and a status readout.
const UNEVEN: [(i32, i32, i32, i32); 2] = [(0, 0, 512, 300), (400, 420, 470, 450)];

/// Two whole frames of a backdrop under a page, then one painted under
/// `damage` (the whole frame when empty): its pixels and the tally of
/// (pixels written from held fills, pixels held).
fn page_frame(hold: bool, damage: &[(i32, i32, i32, i32)]) -> (Vec<u8>, (i64, i64)) {
    let mut state = WindowPainterState::for_test_raster(WIDE);
    for index in 0..3u8 {
        let mut p = SkiaPainter::begin_test_frame_into(state, WIDE, 1.0, BACKDROP);
        p.hold_fills = hold;
        assert!(SkiaTarget::ink_begin(&mut p), "the test store logs its ink");
        let last = index == 2;
        if last && !damage.is_empty() {
            let rects: Vec<openapp_geo::Rect> = damage
                .iter()
                .map(|&(l, t, r, b)| {
                    openapp_geo::Rect::new(l as f32, t as f32, (r - l) as f32, (b - t) as f32)
                })
                .collect();
            p.save();
            p.clip_to_damage_rects(&rects);
        }
        p.clear_active_clip(BACKDROP);
        // A page over most of the window, a status bar below it, and a
        // mark that differs per frame so the repaint has something to do.
        p.fill_rect(
            Rect::new(0.0, 0.0, 512.0, 400.0),
            &Paint::Solid(Color::rgb(250, 250, 250)),
        );
        p.fill_rect(
            Rect::new(380.0, 410.0, 120.0, 50.0),
            &Paint::Solid(Color::rgb(40, 60, 80)),
        );
        p.fill_rect(
            Rect::new(20.0 + f32::from(index) * 9.0, 40.0, 30.0, 12.0),
            &Paint::Solid(Color::rgb(200, 30, 30)),
        );
        if last {
            SkiaTarget::settle_fills(&mut p);
            let tally = p.held_tally_for_test();
            if !damage.is_empty() {
                p.restore();
            }
            let mut target = crate::test_support::drain_test_painter(p).unwrap();
            let info = skia_safe::ImageInfo::new(
                (WIDE.0 as i32, WIDE.1 as i32),
                skia_safe::ColorType::RGBA8888,
                skia_safe::AlphaType::Premul,
                None,
            );
            let mut out = vec![0; (WIDE.0 * WIDE.1 * 4) as usize];
            assert!(target.read_pixels(&info, &mut out, WIDE.0 as usize * 4, (0, 0)));
            return (out, tally);
        }
        state = p.end_test_frame_into();
    }
    unreachable!("three frames")
}

/// A piece of the repaint too small to hold is drawn on its own, and the
/// large piece beside it is still held back: every pixel is what a whole
/// frame paints, and the clear under the page is never written.
#[test]
fn a_small_piece_of_a_repaint_does_not_draw_the_large_ones() {
    let (whole, _) = page_frame(false, &[]);
    let (immediate, (_, none_held)) = page_frame(false, &UNEVEN);
    let (actual, (written, held)) = page_frame(true, &UNEVEN);
    assert_eq!(none_held, 0, "the oracle holds nothing");
    assert!(
        actual == whole,
        "a repaint of both pieces is the whole frame"
    );
    assert!(actual == immediate, "holding changes no pixel");
    let (l, t, r, b) = UNEVEN[0];
    let large = i64::from(r - l) * i64::from(b - t);
    assert!(large >= WORTHWHILE);
    let (l, t, r, b) = UNEVEN[1];
    assert!(i64::from(r - l) * i64::from(b - t) < WORTHWHILE);
    // The small piece adds nothing to what is held, and nothing more is
    // written from held fills than when the large piece is repainted alone.
    let (_, alone) = page_frame(true, &UNEVEN[..1]);
    assert_eq!((written, held), alone);
    assert!(written < held, "wrote {written} of {held}");
}

const WIDE: (u32, u32) = (512, 512);

/// Translucent fills over backgrounds: over one held colour, over two, over
/// a gradient, over pixels that were already written, rounded, and off the
/// pixel grid.
fn tinted_scene(p: &mut SkiaPainter<'_>, variant: u32) {
    let whole = Rect::new(0.0, 0.0, 512.0, 512.0);
    let upper = Rect::new(0.0, 0.0, 512.0, 256.0);
    let lower = Rect::new(0.0, 256.0, 512.0, 256.0);
    p.clear_active_clip(BACKDROP);
    // Over the frame's clear alone.
    p.fill_rect(whole, &Paint::Solid(Color::rgba(240, 60, 20, 70)));
    // An opaque half, then one translucent fill across both colours.
    p.fill_rect(
        Rect::new(0.0, 0.0, 256.0, 512.0),
        &Paint::Solid(Color::rgb(30, 140, 90)),
    );
    p.fill_rrect(whole, 0.0, &Paint::Solid(Color::rgba(10, 20, 250, 131)));
    // Something small is drawn: the pixels under it are written, and a
    // translucent fill across them is drawn the ordinary way.
    p.stroke_rect(
        Rect::new(100.5, 40.5 + variant as f32, 300.0, 20.0),
        &Paint::Solid(Color::rgb(250, 250, 250)),
        &Stroke::default().with_width(1.0),
    );
    p.fill_rect(upper, &Paint::Solid(Color::rgba(255, 255, 255, 40)));
    // Still held below: tinted again, twice.
    p.fill_rect(lower, &Paint::Solid(Color::rgba(0, 0, 0, 200)));
    p.fill_rrect(lower, 0.0, &Paint::Solid(Color::rgba(255, 200, 0, 1)));
    // Rounded, and off the pixel grid: the inside stays held, the edge is
    // drawn.
    p.fill_rrect(
        Rect::new(10.3, 262.6, 480.0, 240.2),
        7.0,
        &Paint::Solid(Color::rgba(90, 0, 160, 30)),
    );
    p.fill_rect(
        Rect::new(30.25, 280.5, 440.5, 200.75),
        &Paint::Solid(Color::rgba(0, 190, 60, 77)),
    );
    if variant % 2 == 1 {
        // Over a held gradient: drawn the ordinary way.
        p.fill_rect(whole, &gradient());
        p.fill_rect(whole, &Paint::Solid(Color::rgba(20, 20, 20, 99)));
    }
}

/// The last of `frames` frames, the pixels written from held fills over
/// that frame, and the pixels kept held under translucent fills over it.
fn tinted_frame(hold: bool, frames: u32) -> (Vec<u8>, i64, i64) {
    let mut state = WindowPainterState::for_test_raster(WIDE);
    for index in 0..frames {
        let mut p = SkiaPainter::begin_test_frame_into(state, WIDE, 1.0, BACKDROP);
        p.hold_fills = hold;
        assert!(SkiaTarget::ink_begin(&mut p), "the test store logs its ink");
        if index + 1 == frames {
            p.reset_held_tally_for_test();
        }
        tinted_scene(&mut p, index);
        if index + 1 == frames {
            SkiaTarget::settle_fills(&mut p);
            let (written, _) = p.held_tally_for_test();
            let tinted = p.held_tinted_for_test();
            let mut target = crate::test_support::drain_test_painter(p).unwrap();
            let info = skia_safe::ImageInfo::new(
                (WIDE.0 as i32, WIDE.1 as i32),
                skia_safe::ColorType::RGBA8888,
                skia_safe::AlphaType::Premul,
                None,
            );
            let mut out = vec![0; (WIDE.0 * WIDE.1 * 4) as usize];
            assert!(target.read_pixels(&info, &mut out, WIDE.0 as usize * 4, (0, 0)));
            return (out, written, tinted);
        }
        state = p.end_test_frame_into();
    }
    unreachable!("at least one frame")
}

/// A translucent fill over held pixels keeps them held, and leaves exactly
/// the pixels that drawing everything at once leaves.
#[test]
fn a_translucent_fill_over_held_pixels_keeps_them_held() {
    for frames in 2..=5 {
        let (expected, _, none_tinted) = tinted_frame(false, frames);
        let (actual, written, tinted) = tinted_frame(true, frames);
        assert_eq!(none_tinted, 0, "the oracle holds nothing");
        let differing = expected
            .chunks_exact(4)
            .zip(actual.chunks_exact(4))
            .filter(|(a, b)| a != b)
            .count();
        assert_eq!(differing, 0, "frames={frames}");
        let window = i64::from(WIDE.0) * i64::from(WIDE.1);
        // Two fills of the whole window and two of its lower half stay
        // held in full, and the insides of the rounded and the off-grid
        // one: together more than six tenths of a window.
        assert!(
            tinted * 10 > window * 36,
            "frames={frames}: kept {tinted} pixels held of a {window} pixel window"
        );
        // A pixel is written when the stroke or a fill across written
        // pixels needs it, or at the end: once, plus the gradient frame's
        // own. Drawn at once, the upper half alone is written four times.
        let limit = if frames % 2 == 0 { window * 2 } else { window };
        assert!(
            written <= limit,
            "frames={frames}: wrote {written} pixels of a {window} pixel window"
        );
    }
}

/// Glyphs frozen into a recording. Its stated size and ink are wrong on
/// purpose: what a text draw reaches is measured from the recording.
fn words(text: &str, size: f32, italic: bool, shadow: bool) -> crate::RecordedParagraph {
    let style = if italic {
        skia_safe::FontStyle::italic()
    } else {
        skia_safe::FontStyle::normal()
    };
    let typeface = skia_safe::FontMgr::default()
        .legacy_make_typeface(None, style)
        .expect("a default typeface");
    let font = skia_safe::Font::from_typeface(typeface, size);
    let mut ink = skia_safe::Paint::default();
    ink.set_anti_alias(true);
    ink.set_color(skia_safe::Color::from_argb(255, 250, 240, 200));
    crate::RecordedParagraph::compose(
        openapp_geo::Size {
            width: 1.0,
            height: 1.0,
        },
        openapp_geo::space::Rect::new(0.0, 0.0, 1.0, 1.0),
        (0.0, 0.0),
        |recorder| {
            recorder.native_drawing_for_test(|canvas| {
                let baseline = (0.0, size);
                if shadow {
                    let mut soft = skia_safe::Paint::default();
                    soft.set_anti_alias(true);
                    soft.set_color(skia_safe::Color::from_argb(200, 0, 0, 0));
                    soft.set_mask_filter(skia_safe::MaskFilter::blur(
                        skia_safe::BlurStyle::Normal,
                        2.5,
                        None,
                    ));
                    canvas.draw_str(text, (baseline.0 + 3.0, baseline.1 + 4.0), &font, &soft);
                }
                canvas.draw_str(text, baseline, &font, &ink);
                if italic {
                    // An underline.
                    let (width, _) = font.measure_str(text, Some(&ink));
                    canvas.draw_rect(
                        skia_safe::Rect::from_xywh(0.0, size + 2.0, width, 1.5),
                        &ink,
                    );
                }
            });
        },
    )
    .expect("valid composition")
}

/// Text on a held background, most of which is covered afterwards.
fn text_scene(p: &mut SkiaPainter<'_>, variant: u32) {
    p.clear_active_clip(BACKDROP);
    let shift = variant as f32 * 0.37;
    p.draw_recorded_paragraph(
        &words("Ångström fjord gypsy", 19.0, false, false),
        Point::new(12.3 + shift, 9.6),
    );
    p.draw_recorded_paragraph(
        &words("jumping quickly", 23.5, true, false),
        Point::new(8.0, 44.2 + shift),
    );
    p.draw_recorded_paragraph(
        &words("shadowed", 28.0, false, true),
        Point::new(260.4, 12.0),
    );
    // Scaled, moved and clipped text.
    p.save();
    p.clip_rect(Rect::new(20.0, 90.0, 300.0, 22.0));
    p.translate(24.5, 80.25);
    p.scale(1.7, 1.3);
    p.draw_recorded_paragraph(&words("Wy fj Qg", 16.0, true, true), Point::new(0.0, 0.0));
    p.restore();
    // An opaque panel over the rest: the background under it is never
    // needed.
    p.fill_rect(
        Rect::new(0.0, 128.0, 512.0, 384.0),
        &Paint::Solid(Color::rgb(240, 240, 244)),
    );
    // Text on the panel, and text across the panel's edge.
    p.draw_recorded_paragraph(
        &words("on the panel", 21.0, false, false),
        Point::new(40.0, 300.5),
    );
    p.draw_recorded_paragraph(
        &words("gypsy across", 26.0, true, false),
        Point::new(300.0, 112.0 + shift),
    );
}

fn text_frame(hold: bool, frames: u32) -> (Vec<u8>, i64) {
    let mut state = WindowPainterState::for_test_raster(WIDE);
    for index in 0..frames {
        let mut p = SkiaPainter::begin_test_frame_into(state, WIDE, 1.0, BACKDROP);
        p.hold_fills = hold;
        assert!(SkiaTarget::ink_begin(&mut p), "the test store logs its ink");
        if index + 1 == frames {
            p.reset_held_tally_for_test();
        }
        text_scene(&mut p, index);
        if index + 1 == frames {
            SkiaTarget::settle_fills(&mut p);
            let (written, _) = p.held_tally_for_test();
            let mut target = crate::test_support::drain_test_painter(p).unwrap();
            let info = skia_safe::ImageInfo::new(
                (WIDE.0 as i32, WIDE.1 as i32),
                skia_safe::ColorType::RGBA8888,
                skia_safe::AlphaType::Premul,
                None,
            );
            let mut out = vec![0; (WIDE.0 * WIDE.1 * 4) as usize];
            assert!(target.read_pixels(&info, &mut out, WIDE.0 as usize * 4, (0, 0)));
            return (out, written);
        }
        state = p.end_test_frame_into();
    }
    unreachable!("at least one frame")
}

/// Text reaches the pixels its recording measured and no others: fills held
/// under it are written there, stay held elsewhere, and every pixel comes
/// out as immediate drawing leaves it, whatever the text's stated bounds.
#[test]
fn text_reaches_only_its_measured_bounds() {
    for frames in 2..=5 {
        let (expected, _) = text_frame(false, frames);
        let (actual, written) = text_frame(true, frames);
        let differing = expected
            .chunks_exact(4)
            .zip(actual.chunks_exact(4))
            .filter(|(a, b)| a != b)
            .count();
        assert_eq!(differing, 0, "frames={frames}");
        // The text is in the picture.
        assert!(
            expected
                .chunks_exact(4)
                .filter(|pixel| pixel[..3] == [250, 240, 200])
                .count()
                > 500,
            "frames={frames}: no text was drawn"
        );
        // The clear under the panel is never written, and the panel itself
        // once: text that reached its whole clip would write the clear whole
        // and the panel on top, a window and three quarters.
        let window = i64::from(WIDE.0) * i64::from(WIDE.1);
        assert!(
            written <= window,
            "frames={frames}: wrote {written} pixels of a {window} pixel window"
        );
    }
}

/// Shadowed panels on a flat background that is still held back.
fn shadow_scene(p: &mut SkiaPainter<'_>, variant: u32) {
    let soft = Shadow::new(Point::new(0.0, 4.0), 14.0, Color::rgba(0, 0, 0, 90));
    let card = |p: &mut SkiaPainter<'_>, rect: Rect<_>, radius: f32, color: Color| {
        p.draw_shadow(&crate::Path::rounded_rect(rect, radius), &soft);
        p.fill_rrect(rect, radius, &Paint::Solid(color));
    };
    p.clear_active_clip(BACKDROP);
    let shift = variant as f32 * 3.0;
    // Two cards whose shadows overlap each other and the first card.
    card(
        p,
        Rect::new(40.0, 40.0 + shift, 180.0, 120.0),
        10.0,
        Color::rgb(250, 250, 252),
    );
    card(
        p,
        Rect::new(236.0, 52.0, 200.0, 110.0),
        0.0,
        Color::rgb(235, 240, 250),
    );
    // A second flat colour: a shadow across the border between the two.
    p.fill_rect(
        Rect::new(0.0, 256.0, 512.0, 256.0),
        &Paint::Solid(Color::rgb(70, 90, 120)),
    );
    card(
        p,
        Rect::new(60.0, 200.0, 260.0, 130.0),
        16.0,
        Color::rgb(255, 255, 255),
    );
    // Cards on a rounded panel that is off the pixel grid: its inside is
    // held like a flat background, its edge drawn.
    p.fill_rrect(
        Rect::new(15.3, 305.6, 480.0, 200.2),
        18.0,
        &Paint::Solid(Color::rgb(225, 228, 236)),
    );
    card(
        p,
        Rect::new(200.0, 372.0 + shift, 90.0, 70.0),
        9.0,
        Color::rgb(255, 255, 255),
    );
    // A shadow whose box is translucent, one whose box is never filled, and
    // one cut by a clip.
    p.draw_shadow(
        &crate::Path::rounded_rect(Rect::new(350.0, 200.0 + shift, 130.0, 90.0), 8.0),
        &soft,
    );
    p.fill_rrect(
        Rect::new(350.0, 200.0 + shift, 130.0, 90.0),
        8.0,
        &Paint::Solid(Color::rgba(255, 255, 255, 120)),
    );
    p.draw_shadow(
        &crate::Path::rounded_rect(Rect::new(60.0, 380.0, 120.0, 80.0), 12.0),
        &soft,
    );
    p.stroke_rect(
        Rect::new(10.5, 500.5, 20.0, 6.0),
        &Paint::Solid(Color::rgb(1, 2, 3)),
        &Stroke::default().with_width(1.0),
    );
    p.save();
    p.clip_rect(Rect::new(300.0, 360.0, 120.0, 100.0));
    card(
        p,
        Rect::new(260.0, 340.0, 200.0, 90.0),
        6.0,
        Color::rgb(250, 240, 230),
    );
    p.restore();
}

fn shadow_frame(hold: bool, frames: u32) -> (Vec<u8>, i64, i64) {
    let mut state = WindowPainterState::for_test_raster(WIDE);
    for index in 0..frames {
        let mut p = SkiaPainter::begin_test_frame_into(state, WIDE, 1.0, BACKDROP);
        p.hold_fills = hold;
        assert!(SkiaTarget::ink_begin(&mut p), "the test store logs its ink");
        if index + 1 == frames {
            p.reset_held_tally_for_test();
        }
        shadow_scene(&mut p, index);
        if index + 1 == frames {
            SkiaTarget::settle_fills(&mut p);
            let copied = p.held_tinted_for_test();
            let (_, held) = p.held_tally_for_test();
            let mut target = crate::test_support::drain_test_painter(p).unwrap();
            let info = skia_safe::ImageInfo::new(
                (WIDE.0 as i32, WIDE.1 as i32),
                skia_safe::ColorType::RGBA8888,
                skia_safe::AlphaType::Premul,
                None,
            );
            let mut out = vec![0; (WIDE.0 * WIDE.1 * 4) as usize];
            assert!(target.read_pixels(&info, &mut out, WIDE.0 as usize * 4, (0, 0)));
            return (out, copied, held);
        }
        state = p.end_test_frame_into();
    }
    unreachable!("at least one frame")
}

/// A shadow over a flat background that is still held back is copied ready
/// blended, and every pixel comes out as blending it in place leaves it.
#[test]
fn a_shadow_over_a_held_flat_background_is_copied_ready_blended() {
    for frames in 2..=5 {
        let (expected, none_copied, _) = shadow_frame(false, frames);
        let (actual, copied, held) = shadow_frame(true, frames);
        assert_eq!(none_copied, 0, "the oracle holds nothing");
        let differing = expected
            .chunks_exact(4)
            .zip(actual.chunks_exact(4))
            .filter(|(a, b)| a != b)
            .count();
        assert_eq!(differing, 0, "frames={frames}");
        // Shadows are in the picture: pixels darker than the backdrop.
        assert!(
            expected
                .chunks_exact(4)
                .filter(|pixel| pixel[0] < 12 && pixel[1] < 23 && pixel[2] < 34)
                .count()
                > 2000,
            "frames={frames}: no shadow was drawn"
        );
        // The clear, the lower half and the inside of the rounded panel are
        // held: a window, half a window, and more than a fifth of one.
        let window = i64::from(WIDE.0) * i64::from(WIDE.1);
        assert!(
            held * 10 > window * 17,
            "frames={frames}: held {held} pixels of a {window} pixel window"
        );
        // Each of the six shadows has some ten thousand pixels with shadow
        // in them around its box (a template stops where its shadow has
        // faded out), most of them over a held background.
        assert!(
            copied > 60_000,
            "frames={frames}: copied {copied} shadow pixels ready blended"
        );
    }
}

/// A translucent layer over a small part of a held background, most of
/// which is covered afterwards.
fn layer_scene(p: &mut SkiaPainter<'_>, variant: u32) {
    p.clear_active_clip(BACKDROP);
    p.save();
    p.clip_rect(Rect::new(20.0, 20.0 + variant as f32, 120.0, 40.0));
    p.push_layer(0.5);
    p.fill_rect(
        Rect::new(0.0, 0.0, 512.0, 512.0),
        &Paint::Solid(Color::rgb(250, 200, 20)),
    );
    p.fill_rrect(
        Rect::new(30.0, 25.0, 60.0, 20.0),
        6.0,
        &Paint::Solid(Color::rgb(20, 60, 200)),
    );
    p.pop_layer();
    p.restore();
    // An opaque panel over the rest: the background under it is never
    // needed.
    p.fill_rect(
        Rect::new(0.0, 96.0, 512.0, 416.0),
        &Paint::Solid(Color::rgb(240, 240, 244)),
    );
    // A layer the panel is under, and one cut to nothing.
    p.save();
    p.clip_rect(Rect::new(300.0, 200.0, 100.0, 60.0));
    p.push_layer(0.3);
    p.fill_rect(
        Rect::new(280.0, 180.0, 200.0, 200.0),
        &Paint::Solid(Color::rgb(200, 20, 60)),
    );
    p.pop_layer();
    p.clip_rect(Rect::new(0.0, 0.0, 10.0, 10.0));
    p.push_layer(0.7);
    p.fill_rect(
        Rect::new(0.0, 0.0, 512.0, 512.0),
        &Paint::Solid(Color::rgb(0, 0, 0)),
    );
    p.pop_layer();
    p.restore();
}

fn layer_frame(hold: bool, frames: u32) -> (Vec<u8>, i64) {
    let mut state = WindowPainterState::for_test_raster(WIDE);
    for index in 0..frames {
        let mut p = SkiaPainter::begin_test_frame_into(state, WIDE, 1.0, BACKDROP);
        p.hold_fills = hold;
        assert!(SkiaTarget::ink_begin(&mut p), "the test store logs its ink");
        if index + 1 == frames {
            p.reset_held_tally_for_test();
        }
        layer_scene(&mut p, index);
        if index + 1 == frames {
            SkiaTarget::settle_fills(&mut p);
            let (written, _) = p.held_tally_for_test();
            let mut target = crate::test_support::drain_test_painter(p).unwrap();
            let info = skia_safe::ImageInfo::new(
                (WIDE.0 as i32, WIDE.1 as i32),
                skia_safe::ColorType::RGBA8888,
                skia_safe::AlphaType::Premul,
                None,
            );
            let mut out = vec![0; (WIDE.0 * WIDE.1 * 4) as usize];
            assert!(target.read_pixels(&info, &mut out, WIDE.0 as usize * 4, (0, 0)));
            return (out, written);
        }
        state = p.end_test_frame_into();
    }
    unreachable!("at least one frame")
}

/// A layer needs the pixels it is composited onto and no others: fills held
/// outside its clip stay held, and every pixel comes out as immediate
/// drawing leaves it.
#[test]
fn a_layer_needs_only_the_pixels_it_is_composited_onto() {
    for frames in 2..=5 {
        let (expected, _) = layer_frame(false, frames);
        let (actual, written) = layer_frame(true, frames);
        let differing = expected
            .chunks_exact(4)
            .zip(actual.chunks_exact(4))
            .filter(|(a, b)| a != b)
            .count();
        assert_eq!(differing, 0, "frames={frames}");
        // The clear under the panel is never written and the panel once: a
        // layer that settled everything would write the clear whole first,
        // a window and four fifths in all.
        let window = i64::from(WIDE.0) * i64::from(WIDE.1);
        assert!(
            written <= window,
            "frames={frames}: wrote {written} pixels of a {window} pixel window"
        );
    }
}

fn flat(shade: u8) -> Ink {
    Ink::Flat([shade, shade, shade, 255])
}

/// The first pixel's bytes at `(x, y)` of `surface`.
fn pixel_at(surface: &mut Surface, x: i32, y: i32) -> [u8; 4] {
    let pixels = surface.peek_pixels().expect("raster surface");
    let at = y as usize * pixels.row_bytes() + x as usize * 4;
    let bytes = pixels.bytes().expect("readable pixels");
    [bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]
}

#[test]
fn a_fill_the_next_one_covers_is_dropped_before_any_is_written_out() {
    let mut surface = skia_safe::surfaces::raster_n32_premul((64, 64)).expect("surface");
    let mut held = DeferredFills::default();
    // As many fills as are kept at once, the oldest under everything.
    held.hold(&mut surface, rect(0, 0, 64, 64), flat(10));
    for (i, shade) in [20u8, 30, 40].into_iter().enumerate() {
        let left = i as i32 * 8;
        held.hold(&mut surface, rect(left, 0, left + 8, 8), flat(shade));
    }
    assert_eq!(held.tally.get().0, 0, "premise: nothing written yet");
    // One more, over the whole of the oldest: the oldest owes nothing and
    // goes without a pixel written, where writing it out to make room would
    // have written all it still owed.
    held.hold(&mut surface, rect(0, 0, 64, 64), flat(50));
    assert_eq!(
        held.tally.get().0,
        0,
        "a covered fill was written before it was dropped"
    );
    held.settle(&mut surface);
    assert_eq!(held.tally.get().0, 64 * 64, "each pixel is written once");
    assert_eq!(pixel_at(&mut surface, 3, 3), [50, 50, 50, 255]);
    assert_eq!(pixel_at(&mut surface, 60, 60), [50, 50, 50, 255]);
}

#[test]
fn one_colour_held_again_takes_no_place_of_its_own() {
    let mut surface = skia_safe::surfaces::raster_n32_premul((64, 64)).expect("surface");
    let mut held = DeferredFills::default();
    held.hold(&mut surface, rect(0, 0, 64, 64), flat(10));
    // Stripes of two colours: far more rectangles than fills are kept.
    for row in 0..8 {
        let top = row * 8;
        held.hold(
            &mut surface,
            rect(0, top, 64, top + 8),
            flat(if row % 2 == 0 { 200 } else { 220 }),
        );
    }
    assert_eq!(
        held.tally.get().0,
        0,
        "stripes of one colour pushed an older fill out"
    );
    held.settle(&mut surface);
    assert_eq!(held.tally.get().0, 64 * 64, "each pixel is written once");
    assert_eq!(pixel_at(&mut surface, 5, 4), [200, 200, 200, 255]);
    assert_eq!(pixel_at(&mut surface, 5, 12), [220, 220, 220, 255]);
    assert_eq!(pixel_at(&mut surface, 63, 63), [220, 220, 220, 255]);
}
