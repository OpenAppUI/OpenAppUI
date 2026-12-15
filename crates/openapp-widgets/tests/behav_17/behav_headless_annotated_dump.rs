//! hu-04 — annotated frame dumps: `Frame::annotate` + `HeadlessHarness::{annotations, dump_png_annotated}`.
//!
//! A plain dump shows pixels only; a reader cannot tell which widget or damage
//! rect a pixel belongs to. `annotate` draws 1-px overlay outlines into a COPY
//! of the framebuffer — widget bounds grey, damage red, focus blue — so a dump
//! becomes legible. This witness pins the OVERLAY against the rects it is built
//! from, never any counter or return value of the drawing routine:
//!
//! 1. `annotate_draws_three_colored_outlines_layered_and_clipped` — feeds a
//!    HAND-BUILT `Annotations` (overlapping + off-frame rects) to `annotate`
//!    and asserts, pixel-by-pixel, that: every drawn pixel is exactly the
//!    layered color (bounds→damage→focus, last layer wins on an overlap); a
//!    pixel strictly inside a bounds rect is untouched; and an outline is
//!    clipped to the frame (no panic, on-frame portion drawn). This pins the
//!    pure drawing contract independent of any live layout.
//! 2. `annotated_dump_of_a_button_outlines_its_bounds_and_round_trips_png` —
//!    the live integration: mounts one `button("A")`, reads `h.annotations()`,
//!    and asserts every pixel `annotate` changed lies ON an outline derived
//!    INDEPENDENTLY from those rects; that pixels 2 px inside the button's own
//!    bounds are unchanged; and that `dump_png_annotated` writes a PNG whose
//!    decoded bytes equal the annotated frame's RGBA (decoded with the `png`
//!    crate here).
//!
//! AP#18: reverting the production drawing (`Frame::annotate` becomes an
//! unchanged copy) turns BOTH tests RED — the completeness/color assertions
//! find the outline pixels still holding the ORIGINAL framebuffer color.

#[allow(unused_imports)]
use crate::common;

use std::collections::HashSet;

use common::on_main;
use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_platform::headless::{Annotations, Frame};
use openapp_widget::Runtime;
use openapp_widgets::{button, Button};

const GREY: [u8; 4] = [128, 128, 128, 255];
const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 96, 255, 255];

/// Re-derive, INDEPENDENTLY of the production code, the border-ring pixel set
/// of a logical `rect` at scale `s`, clipped to a `w`×`h` physical frame. Must
/// match `Frame::stroke_rect`'s documented rule exactly: the physical rectangle
/// is `[x0, x1) × [y0, y1)` with each edge `(coord * s).round()`; the outline is
/// its top row, bottom row, left column and right column.
fn outline_pixels(rect: Rect, s: f32, w: u32, h: u32) -> HashSet<(u32, u32)> {
    let mut set = HashSet::new();
    let x0 = (rect.origin.x * s).round() as i64;
    let y0 = (rect.origin.y * s).round() as i64;
    let x1 = ((rect.origin.x + rect.size.width) * s).round() as i64;
    let y1 = ((rect.origin.y + rect.size.height) * s).round() as i64;
    if x1 <= x0 || y1 <= y0 {
        return set;
    }
    let mut add = |x: i64, y: i64| {
        if x >= 0 && y >= 0 && (x as u32) < w && (y as u32) < h {
            set.insert((x as u32, y as u32));
        }
    };
    for x in x0..x1 {
        add(x, y0);
        add(x, y1 - 1);
    }
    for y in y0..y1 {
        add(x0, y);
        add(x1 - 1, y);
    }
    set
}

#[test]
fn annotate_draws_three_colored_outlines_layered_and_clipped() {
    on_main(|| {
        // Any real framebuffer will do — we drive `annotate` with a HAND-BUILT
        // `Annotations`, so the test owns every rect and the exact expected
        // pixel colors, independent of what the window actually painted.
        let mut h = common::mount(
            Size {
                width: 100.0,
                height: 60.0,
            },
            || button("A"),
        );
        let base = h.snapshot();
        let (w, hgt) = (base.width(), base.height());
        assert!(
            w >= 60 && hgt >= 40,
            "sanity: frame is big enough: {w}x{hgt}"
        );

        let bounds_rect = rect(10.0, 10.0, 30.0, 20.0); // [10,40) x [10,30)
        let damage_rect = rect(30.0, 10.0, 30.0, 20.0); // [30,60) x [10,30) — shares the top row [30,40)
        let focus_rect = rect(20.0, 15.0, 10.0, 10.0); // [20,30) x [15,25)
        let clipped_rect = rect(-5.0, -5.0, 20.0, 20.0); // spills off the top-left

        let layers = Annotations {
            bounds: vec![(wid(1), bounds_rect), (wid(2), clipped_rect)],
            damage: vec![damage_rect],
            focus: Some(focus_rect),
        };
        let ann = base.annotate(&layers);

        assert_eq!(
            (ann.width(), ann.height()),
            (w, hgt),
            "annotate preserves the frame size"
        );

        // Independently derive each layer's outline set (scale 1.0 for the
        // default mount).
        let s = 1.0;
        let bounds_o =
            &outline_pixels(bounds_rect, s, w, hgt) | &outline_pixels(clipped_rect, s, w, hgt);
        let damage_o = outline_pixels(damage_rect, s, w, hgt);
        let focus_o = outline_pixels(focus_rect, s, w, hgt);

        // Layered color per pixel: focus > damage > bounds. Every union pixel
        // must hold EXACTLY that color in the annotated frame.
        let union: HashSet<(u32, u32)> = bounds_o
            .union(&damage_o)
            .cloned()
            .collect::<HashSet<_>>()
            .union(&focus_o)
            .cloned()
            .collect();
        for &(x, y) in &union {
            let expected = if focus_o.contains(&(x, y)) {
                BLUE
            } else if damage_o.contains(&(x, y)) {
                RED
            } else {
                GREY
            };
            assert_eq!(
                ann.pixel(x, y),
                expected,
                "outline pixel ({x},{y}) is the layered color"
            );
        }

        // Every pixel annotate CHANGED must be on an outline (soundness).
        let changed = changed_pixels(&base, &ann);
        assert!(!changed.is_empty(), "annotate changed at least one pixel");
        for &p in &changed {
            assert!(
                union.contains(&p),
                "changed pixel {p:?} lies on an annotation outline"
            );
        }

        // The shared top-row pixel (35,10) is on BOTH the bounds and damage
        // outlines — layering puts damage LAST, so it is red, proving the
        // last-layer-wins rule rather than an accidental order.
        assert!(bounds_o.contains(&(35, 10)) && damage_o.contains(&(35, 10)));
        assert_eq!(ann.pixel(35, 10), RED, "damage outline overrides bounds");

        // A pixel strictly INSIDE the bounds rect (not on any outline) is
        // untouched: annotate strokes borders only.
        assert!(!union.contains(&(25, 20)), "sanity: (25,20) is interior");
        assert_eq!(
            ann.pixel(25, 20),
            base.pixel(25, 20),
            "interior pixel is unchanged by annotate"
        );

        // The off-frame rect's on-frame outline portion is drawn (clipped, no
        // panic): its right column x=14 and bottom row y=14 fall inside.
        assert!(
            bounds_o.contains(&(14, 0)),
            "clipped right column reaches the frame"
        );
        assert_eq!(ann.pixel(14, 0), GREY, "clipped outline still drawn grey");
    });
}

#[test]
fn annotated_dump_of_a_button_outlines_its_bounds_and_round_trips_png() {
    on_main(|| {
        let mut h = common::mount(
            Size {
                width: 100.0,
                height: 60.0,
            },
            || button("A"),
        );

        // The button's id + its laid-out bounds are INDEPENDENT facts to
        // cross-check the overlay against.
        let button_id: WidgetId = {
            let rt: &Runtime = h
                .app()
                .runtime(openapp_platform::WindowId::MAIN)
                .expect("MAIN runtime");
            let buttons = rt.find(openapp_platform::query::Query::of::<Button>());
            assert_eq!(buttons.len(), 1, "exactly one button mounted");
            buttons[0]
        };
        let button_bounds = h
            .widget_bounds(button_id)
            .expect("the button is laid out after mount");

        // Read the live overlay layers, then annotate a snapshot with them.
        let layers = h.annotations();
        assert!(
            layers.bounds.iter().any(|(id, _)| *id == button_id),
            "the bounds layer includes the button's own id"
        );
        let plain = h.snapshot();
        let ann = plain.annotate(&layers);
        let (w, hgt) = (plain.width(), plain.height());

        // Independently re-derive the union of ALL outline pixels from the
        // rects `annotations()` returned (scale 1.0 for the default mount).
        let s = 1.0;
        let mut union: HashSet<(u32, u32)> = HashSet::new();
        for (_, r) in &layers.bounds {
            union.extend(outline_pixels(*r, s, w, hgt));
        }
        for r in &layers.damage {
            union.extend(outline_pixels(*r, s, w, hgt));
        }
        if let Some(r) = layers.focus {
            union.extend(outline_pixels(r, s, w, hgt));
        }

        // Every changed pixel is on an outline (soundness) …
        let changed = changed_pixels(&plain, &ann);
        assert!(
            !changed.is_empty(),
            "annotating the button's bounds changes at least one pixel"
        );
        for &p in &changed {
            assert!(
                union.contains(&p),
                "changed pixel {p:?} lies on a rect from annotations()"
            );
        }

        // … and the button's own outline was genuinely drawn: every pixel of
        // its border ring now holds an annotation color (grey, or blue if the
        // focus layer coincides with it), never the original framebuffer color
        // — this is the assertion that goes RED if `annotate` stops drawing.
        let button_o = outline_pixels(button_bounds, s, w, hgt);
        assert!(
            !button_o.is_empty(),
            "the button has a non-degenerate outline"
        );
        let ann_colors: HashSet<[u8; 4]> = [GREY, RED, BLUE].into_iter().collect();
        for &(x, y) in &button_o {
            assert!(
                ann_colors.contains(&ann.pixel(x, y)),
                "button outline pixel ({x},{y}) holds an annotation color; got {:?}",
                ann.pixel(x, y)
            );
        }

        // Pixels strictly INSIDE the button's bounds (2 px in from every edge)
        // are unchanged: annotate strokes a 1-px border, never the fill.
        let bx0 = (button_bounds.origin.x * s).round() as i64 + 2;
        let by0 = (button_bounds.origin.y * s).round() as i64 + 2;
        let bx1 = ((button_bounds.origin.x + button_bounds.size.width) * s).round() as i64 - 2;
        let by1 = ((button_bounds.origin.y + button_bounds.size.height) * s).round() as i64 - 2;
        assert!(
            bx1 > bx0 && by1 > by0,
            "the button is big enough to have an interior"
        );
        for y in by0..by1 {
            for x in bx0..bx1 {
                let (px, py) = (x as u32, y as u32);
                assert_eq!(
                    ann.pixel(px, py),
                    plain.pixel(px, py),
                    "interior button pixel ({px},{py}) is unchanged"
                );
            }
        }

        // The test door's bundle carries exactly the annotated frame: decode
        // its `frame.annotated.png` and compare bytes to `ann.rgba()`.
        let path = openapp_widgets_testkit::dump(
            &mut h,
            &format!(
                "behav_headless_annotated_dump/hu04_annotated_{}",
                std::process::id()
            ),
        )
        .expect("scenario dump")
        .directory
        .join("frame.annotated.png");

        let decoder = png::Decoder::new(std::fs::File::open(&path).expect("open dumped PNG"));
        let mut reader = decoder.read_info().expect("PNG header");
        let mut buf = vec![0u8; reader.output_buffer_size()];
        let info = reader.next_frame(&mut buf).expect("PNG frame");
        buf.truncate(info.buffer_size());
        assert_eq!(info.color_type, png::ColorType::Rgba, "the dump is RGBA8");
        assert_eq!(
            (info.width, info.height),
            (w, hgt),
            "the dumped PNG has the frame's dimensions"
        );
        assert_eq!(
            buf,
            ann.rgba(),
            "the decoded PNG bytes equal the annotated frame's RGBA"
        );

        let _ = std::fs::remove_dir_all(path.parent().expect("bundle dir"));
    });
}

// ── helpers ────────────────────────────────────────────────────────────────

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect {
        origin: Point::new(x, y),
        size: Size {
            width: w,
            height: h,
        },
    }
}

fn wid(raw: u64) -> WidgetId {
    WidgetId::from_raw(std::num::NonZeroU64::new(raw).unwrap())
}

/// The set of physical pixels whose RGBA differs between `a` and `b` (same
/// size). Computed directly from the buffers — `Frame::diff` only reports a
/// count + bbox, so this test enumerates the changed set itself.
fn changed_pixels(a: &Frame, b: &Frame) -> HashSet<(u32, u32)> {
    assert_eq!((a.width(), a.height()), (b.width(), b.height()));
    let w = a.width();
    let mut set = HashSet::new();
    // Sanity: `diff` agrees there is a change (or not).
    let d = a.diff(b);
    for (i, (pa, pb)) in a
        .rgba()
        .chunks_exact(4)
        .zip(b.rgba().chunks_exact(4))
        .enumerate()
    {
        if pa != pb {
            let x = (i as u32) % w;
            let y = (i as u32) / w;
            set.insert((x, y));
        }
    }
    assert_eq!(
        d.changed_pixels(),
        set.len(),
        "diff's changed count matches the enumerated set"
    );
    set
}
