//! Runtime reference comparisons for role-derived and translucent theme ink.
//! Every successful receipt requires positive sensitivity and exact scope parity.
use super::{brand_a, brand_b, Case};
use crate::style_support::census::ThemeObservation;
use openapp_geo::{Rect, Size};
use openapp_paint::Color;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers};
use openapp_signals::Signal;
use openapp_style::{Theme, ThemeSpec};
use openapp_widget::{Sizable, Styled, WidgetApp};

const CANVAS: Color = Color::rgb(19, 31, 43);
const SIZE: Size = Size {
    width: 360.0,
    height: 420.0,
};
struct Capture {
    rect: Rect,
    pixels: Vec<u8>,
    artwork_pixels: usize,
    artwork: Vec<u8>,
}

fn observed_rect(h: &HeadlessHarness<WidgetApp>, wanted: &str) -> Result<Rect, String> {
    let app = h.app();
    let runtime = app
        .runtime(app.primary_window())
        .ok_or("missing receiving runtime")?;
    let arena = runtime.arena();
    let matches: Vec<_> = runtime
        .bounds_snapshot_for_test()
        .into_iter()
        .filter_map(|(id, _)| {
            let widget = arena.get(id)?;
            let name = widget.type_name().split('<').next()?.rsplit("::").next()?;
            (name == wanted)
                .then(|| {
                    h.widget_bounds(id).map(|rect| {
                        let ink = widget.paint_overflow();
                        Rect::new(
                            rect.origin.x - ink.left,
                            rect.origin.y - ink.top,
                            rect.size.width + ink.left + ink.right,
                            rect.size.height + ink.top + ink.bottom,
                        )
                    })
                })
                .flatten()
        })
        .collect();
    if matches.len() != 1 {
        return Err(format!(
            "{wanted}: expected exactly one real target, got {matches:?}"
        ));
    }
    Ok(matches[0])
}

fn capture(
    case: &Case,
    outer: Theme,
    inner: Option<Theme>,
    remove: bool,
) -> Result<Capture, String> {
    let build = case.build;
    let app = WidgetApp::new(move || {
        let child: Box<dyn openapp_widget::Widget> = if remove {
            Box::new(openapp_widgets::spacer_of(1.0))
        } else {
            build()
        };
        // The scope allocates its child to its full content box. Give every
        // leg the same in-flow host so the observed widget's own fixed sizing
        // remains a child constraint in scoped and reference layouts alike.
        let child: Box<dyn openapp_widget::Widget> =
            Box::new(openapp_widgets::column().child(child));
        let child: Box<dyn openapp_widget::Widget> = match inner.clone() {
            Some(theme) => Box::new(openapp_widgets::with_theme(
                ThemeSpec::from_roles(theme, false),
                child,
            )),
            None => child,
        };
        // The actual theme's background role remains untouched. An explicit
        // opaque fixture canvas makes alpha composition identical in all three
        // captures, so changing the native window clear cannot pass this test.
        WidgetApp::root(
            openapp_widgets::container()
                .background(CANVAS)
                .width(SIZE.width)
                .height(SIZE.height)
                .body(openapp_widgets::column().child(child)),
        )
    })
    .theme(Signal::new(outer));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    if matches!(
        case.observation,
        ThemeObservation::ReferencePixels {
            keyboard_focus: true,
            ..
        }
    ) && !remove
    {
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Tab,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build(),
            );
            h.tick()
        };
        let focused = h
            .focused_widget()
            .ok_or("keyboard fixture did not focus a widget")?;
        let app = h.app();
        let runtime = app
            .runtime(app.primary_window())
            .ok_or("missing focused runtime")?;
        let arena = runtime.arena();
        let widget = arena.get(focused).ok_or("focused widget is absent")?;
        let name = widget
            .type_name()
            .split('<')
            .next()
            .unwrap()
            .rsplit("::")
            .next()
            .unwrap();
        if name != case.type_segment {
            return Err(format!(
                "Tab focused {name}, expected {}",
                case.type_segment
            ));
        }
    }
    let rect = crate::style_support::new_fixture_support::prepare(
        &mut h,
        case.fixture_contract,
        case.type_segment,
    )?
    .map(Ok)
    .unwrap_or_else(|| observed_rect(&h, case.type_segment))?;
    if rect.size.width <= 0.0 || rect.size.height <= 0.0 {
        return Err("reference target has no allocation".into());
    }
    let (width, height) = h.physical_size();
    let x0 = rect.origin.x.floor().max(0.0) as u32;
    let y0 = rect.origin.y.floor().max(0.0) as u32;
    let x1 = (rect.origin.x + rect.size.width).ceil().min(width as f32) as u32;
    let y1 = (rect.origin.y + rect.size.height).ceil().min(height as f32) as u32;
    if x0 >= x1 || y0 >= y1 {
        return Err("reference target is offscreen".into());
    }
    let frame = h.framebuffer_rgba();
    let mut pixels = Vec::new();
    let mut artwork_pixels = 0;
    let mut artwork = Vec::new();
    for y in y0..y1 {
        for x in x0..x1 {
            let offset = (y as usize * width as usize + x as usize) * 4;
            let rgba = &frame[offset..offset + 4];
            pixels.extend_from_slice(rgba);
            // Image fixture declares only a 3px role border. Pixels more than 5px
            // inside it must be actual image content, not border/canvas credit.
            if x > x0 + 5 && x + 5 < x1 && y > y0 + 5 && y + 5 < y1 {
                artwork.extend_from_slice(rgba);
                if rgba[..3] != [CANVAS.r(), CANVAS.g(), CANVAS.b()] {
                    artwork_pixels += 1;
                }
            }
        }
    }
    Ok(Capture {
        rect,
        pixels,
        artwork_pixels,
        artwork,
    })
}

pub(super) fn observe(case: &Case) -> Result<(usize, usize), String> {
    let a = capture(case, brand_a(), None, false)?;
    let b = capture(case, brand_b(), None, false)?;
    let scoped = capture(case, brand_a(), Some(brand_b()), false)?;
    let result = compare(&a, &b, &scoped)?;
    if capture(case, brand_a(), Some(brand_b()), true).is_ok() {
        return Err("removed target incorrectly passed observation".into());
    }
    if matches!(
        case.observation,
        ThemeObservation::ReferencePixels {
            image_content: true,
            ..
        }
    ) {
        if a.artwork_pixels == 0 || b.artwork_pixels == 0 || scoped.artwork_pixels == 0 {
            return Err("image fixture lacks interior artwork".into());
        }
        if a.artwork != b.artwork || b.artwork != scoped.artwork {
            return Err("scope recolored caller-owned image interior".into());
        }
    }
    Ok(result)
}

fn compare(a: &Capture, b: &Capture, scoped: &Capture) -> Result<(usize, usize), String> {
    if a.rect != b.rect || b.rect != scoped.rect {
        return Err(format!(
            "color-only reference changed target geometry: {:?}, {:?}, {:?}",
            a.rect, b.rect, scoped.rect
        ));
    }
    if a.pixels.len() != b.pixels.len() || b.pixels.len() != scoped.pixels.len() {
        return Err("reference raster dimensions differ".into());
    }
    let changed = a
        .pixels
        .chunks_exact(4)
        .zip(b.pixels.chunks_exact(4))
        .filter(|(a, b)| a != b)
        .count();
    if changed == 0 {
        return Err("reference fixture did not expose any actual theme reader".into());
    }
    if scoped.pixels != b.pixels {
        return Err(format!(
            "scoped paint differs from the actual brand-B reference in {} pixels",
            scoped
                .pixels
                .chunks_exact(4)
                .zip(b.pixels.chunks_exact(4))
                .filter(|(a, b)| a != b)
                .count()
        ));
    }
    // The unchanged window theme is the concrete wrong-scope control, not a
    // synthetic zero count. Missing actual target identity is independently red.
    if scoped.pixels == a.pixels {
        return Err("wrong-scope window reference passed".into());
    }
    Ok((changed, b.pixels.len() / 4))
}

#[cfg(test)]
mod controls {
    use super::*;
    fn sample(bytes: [u8; 8]) -> Capture {
        Capture {
            rect: Rect::new(10.0, 20.0, 2.0, 1.0),
            pixels: bytes.to_vec(),
            artwork_pixels: 0,
            artwork: Vec::new(),
        }
    }
    #[test]
    fn reference_comparator_rejects_invariance_wrong_scope_and_one_bad_pixel() {
        let a = sample([10, 20, 30, 255, 40, 50, 60, 255]);
        let b = sample([70, 80, 90, 255, 40, 50, 60, 255]);
        assert_eq!(compare(&a, &b, &b).unwrap(), (1, 2));
        assert!(
            compare(&a, &a, &a).is_err(),
            "invariant content supplies no positive theme observation"
        );
        assert!(
            compare(&a, &b, &a).is_err(),
            "window-brand routing must fail"
        );
        let damaged = sample([70, 80, 90, 255, 40, 51, 60, 255]);
        assert!(
            compare(&a, &b, &damaged).is_err(),
            "a single changed channel must fail exact scope parity"
        );
    }
}
