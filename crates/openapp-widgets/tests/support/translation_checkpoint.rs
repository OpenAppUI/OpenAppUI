//! The translation sweep's unchanged gesture/crop protocol, plus its declared
//! ordered focus component. No widget name selects a comparison rule.
use super::{activate, gesture, popups, Placement, BOX, PIXEL_SLACK, SCROLL, WIN};
use crate::observed_translation_app::{ObservedTranslationApp, TranslationApp};
use crate::style_support::roster::CanonicalOutlineRecipe;
use crate::translation_outline_capture::DeclaredViewport;
use crate::translation_outline_capture::{self as outline, StockCapture};
use openapp_geo::{Point, Rect};
use openapp_platform::{headless::HeadlessHarness, Key};
use openapp_widget::WidgetApp;

pub(super) struct TranslationCheckpoint {
    pub result: String,
    pub popups: usize,
    pub elapsed: std::time::Duration,
    pixels: Vec<u8>,
    rect: Rect,
    outline: Option<StockCapture>,
}

/// Same crop arithmetic as the original sweep; the bytes may come from the
/// native harness or a same-size ordered omission canvas.
fn crop(fb: &[u8], size: (u32, u32), r: Rect) -> Vec<u8> {
    let (w, ph) = size;
    assert_eq!(fb.len(), w as usize * ph as usize * 4);
    let scale = w as f32 / WIN.width;
    let (x0, y0) = (
        (r.origin.x * scale).max(0.0) as usize,
        (r.origin.y * scale).max(0.0) as usize,
    );
    let bw = ((r.size.width * scale) as usize).min(w as usize - x0.min(w as usize));
    let bh = ((r.size.height * scale) as usize).min(ph as usize - y0.min(ph as usize));
    let mut out = Vec::with_capacity(bw * bh * 4);
    if bw > 0 {
        for y in y0..y0 + bh {
            let start = (y * w as usize + x0) * 4;
            out.extend_from_slice(&fb[start..start + bw * 4]);
        }
    }
    out
}

pub(super) fn translation_checkpoint<A: TranslationApp>(
    h: &mut HeadlessHarness<A>,
    rect: Rect,
    p: Point,
    base: std::time::Instant,
) -> Result<TranslationCheckpoint, String> {
    let result = gesture(h, rect.origin, p);
    let opened = popups(h);
    // Observe popup count before the original Escape + two ticks. No extra
    // tick, clock advance, or replacement interaction is introduced.
    activate(h);
    let _ = h.press_key(Key::Escape);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let elapsed = h.now().duration_since(base);
    let size = h.physical_size();
    let retained = h.framebuffer_rgba();
    let pixels = crop(&retained, size, rect);
    // Read the actual frame's persistent companions. This does not paint,
    // flush, dirty a node, advance time, or issue another application callback.
    let component = h.app_mut().outline_checkpoint(&retained, size)?;
    Ok(TranslationCheckpoint {
        result,
        popups: opened,
        pixels,
        elapsed,
        rect,
        outline: component,
    })
}

fn differing(a: &[u8], b: &[u8]) -> Result<usize, String> {
    if a.len() != b.len() {
        return Err("the common visible crops have different pixel counts".into());
    }
    // Nearly every pair is equal; telling the pixels apart one by one is slow.
    if a == b {
        return Ok(0);
    }
    Ok(a.chunks_exact(4)
        .zip(b.chunks_exact(4))
        .filter(|(u, v)| {
            u.iter()
                .zip(v.iter())
                .map(|(s, t)| s.abs_diff(*t) as u32)
                .sum::<u32>()
                > 24
        })
        .count())
}

pub(super) fn pixel_difference(
    a: &TranslationCheckpoint,
    b: &TranslationCheckpoint,
) -> Result<usize, String> {
    match (&a.outline, &b.outline) {
        (None, None) => differing(&a.pixels, &b.pixels),
        (Some(a_outline), Some(b_outline)) => {
            let delta = Point::new(
                b.rect.origin.x - a.rect.origin.x,
                b.rect.origin.y - a.rect.origin.y,
            );
            let expected = Rect {
                origin: Point::new(
                    a_outline.native_owner.origin.x + delta.x,
                    a_outline.native_owner.origin.y + delta.y,
                ),
                size: a_outline.native_owner.size,
            };
            if b_outline.native_owner != expected {
                return Err(format!(
                    "the actual focused holder did not translate with its fixture: {:?} vs {:?}",
                    expected, b_outline.native_owner
                ));
            }
            outline::compare(a_outline, b_outline, |left, right| {
                let left = crop(left, a_outline.frame.size, a.rect);
                let right = crop(right, b_outline.frame.size, b.rect);
                differing(&left, &right).is_ok_and(|count| count <= PIXEL_SLACK)
            })?;
            // Return the actual original-threshold omitted crop count, not an
            // unconditional success: every noncomponent pixel remains covered.
            differing(
                &crop(&a_outline.frame.omitted, a_outline.frame.size, a.rect),
                &crop(&b_outline.frame.omitted, b_outline.frame.size, b.rect),
            )
        }
        _ => Err("only one placement has the declared keyboard focus outline".into()),
    }
}

/// Only the declared component cases receive retained observer companions.
/// Ordinary and presented fixtures keep their concrete WidgetApp harness.
pub(super) fn observe(
    app: WidgetApp,
    recipe: CanonicalOutlineRecipe,
    placement: Placement,
) -> ObservedTranslationApp {
    let viewports = match placement {
        Placement::Origin | Placement::Offset => Vec::new(),
        Placement::Scrolled => vec![DeclaredViewport {
            body: openapp_geo::space::Rect::<openapp_geo::space::Committed>::new(
                0.0, 0.0, WIN.width, WIN.height,
            ),
            offset: openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, SCROLL),
        }],
    };
    let label = match placement {
        Placement::Origin => "origin",
        Placement::Offset => "offset",
        Placement::Scrolled => "scrolled",
    };
    ObservedTranslationApp::new(app, recipe, WIN, BOX, viewports, label)
}
