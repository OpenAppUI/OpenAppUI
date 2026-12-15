//! **T4 word-processor parity — RichDocArea PAINT gates (real Skia raster).**
//!
//! These are the widget-tier "the run actually renders" witnesses that the
//! T1 fold/text-tier unit tests (`layout::harden_script_fold`,
//! `spec_richstyle_run_overrides`) explicitly deferred to T4. They drive the
//! PRODUCTION `RichDocArea` paint body through `HeadlessHarness`'s real
//! `SkiaPainter` + raster surface and read the framebuffer back:
//!
//! * a `RichStyle.highlight` wash paints a solid background band behind EXACTLY
//!   the highlighted run's glyphs — proven by (a) the wash color appearing in
//!   the frame, (b) the band FOLLOWING the highlighted run (highlight-the-left
//!   run puts the band left; highlight-the-right run puts it right), and (c) an
//!   un-highlighted twin painting NO such color;
//! * a per-run font-SIZE override changes painted geometry — a size-30 run inks
//!   far more pixels than a size-10 run;
//! * a per-run font-FAMILY override changes painted geometry — the same text in
//!   two different families inks to different horizontal extents.
//!
//! Pixel witnesses are self-calibrating (background sampled from a frame
//! corner; comparisons are relative or exact-color), never hard-coded coords.
//!
//! # DO NOT
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions.

#![forbid(unsafe_code)]

use openapp_widget::Styled as _;

use openapp_geo::Size;
use openapp_paint::Color;
use openapp_platform::headless::HeadlessHarness;
use openapp_text::{BytePos, DocCaret, RichDocModel, RichStyle};
use openapp_widget::WidgetApp;
use openapp_widgets::rich_doc_area_shared;

const WIN: Size = Size {
    width: 640.0,
    height: 200.0,
};

/// Opaque magenta highlight wash — a color no glyph ink or theme surface uses,
/// so its presence in the frame is unambiguous. Built via `Color::rgb` (the
/// packed repr is `0xRRGGBBAA`, so a raw literal is error-prone).
const MAGENTA: Color = Color::rgb(0xFF, 0x00, 0xFF);

fn caret_at(block: usize, pos: usize) -> DocCaret {
    DocCaret {
        block,
        pos: BytePos(pos),
    }
}

/// One-paragraph model; `highlight` (if any) is applied over the byte range.
fn model_para(text: &str, highlight: Option<(usize, usize)>) -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.push_paragraph(text, RichStyle::plain());
    if let Some((a, b)) = highlight {
        m.set_run_highlight(caret_at(0, a), caret_at(0, b), Some(MAGENTA));
    }
    openapp_text::SharedRichDocModel::new(m)
}

/// Apply `f` to a fresh model, then mount + settle + return the framebuffer.
fn render(model: openapp_text::SharedRichDocModel) -> (Vec<u8>, u32, u32) {
    let area = rich_doc_area_shared(model).font_size(24.0);
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let (w, h_px) = physical(&h);
    let rgba = frame(&mut h);
    (rgba, w, h_px)
}

fn physical(_h: &HeadlessHarness<WidgetApp>) -> (u32, u32) {
    // scale_factor is 1.0 in the headless harness (no with_scale_factor).
    (WIN.width as u32, WIN.height as u32)
}

fn frame(h: &mut HeadlessHarness<WidgetApp>) -> Vec<u8> {
    h.framebuffer_rgba()
}

fn px(rgba: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    let o = (y as usize * w as usize + x as usize) * 4;
    [rgba[o], rgba[o + 1], rgba[o + 2], rgba[o + 3]]
}

fn close(a: [u8; 4], b: [u8; 4], tol: u8) -> bool {
    (0..4).all(|i| a[i].abs_diff(b[i]) <= tol)
}

/// Bounding box + count of pixels matching `target` within `tol`.
struct Bbox {
    x_lo: u32,
    x_hi: u32,
    y_lo: u32,
    y_hi: u32,
    count: u32,
}

fn scan_color(rgba: &[u8], w: u32, h: u32, target: [u8; 4], tol: u8) -> Option<Bbox> {
    let (mut x_lo, mut y_lo, mut x_hi, mut y_hi) = (u32::MAX, u32::MAX, 0u32, 0u32);
    let mut count = 0u32;
    for y in 0..h {
        for x in 0..w {
            if close(px(rgba, w, x, y), target, tol) {
                x_lo = x_lo.min(x);
                y_lo = y_lo.min(y);
                x_hi = x_hi.max(x);
                y_hi = y_hi.max(y);
                count += 1;
            }
        }
    }
    (count > 0).then_some(Bbox {
        x_lo,
        x_hi,
        y_lo,
        y_hi,
        count,
    })
}

/// Bounding box + count of pixels DIFFERING from `bg` by more than `tol` — the
/// painted ink (glyphs + any washes) region.
fn scan_ink(rgba: &[u8], w: u32, h: u32, bg: [u8; 4], tol: u8) -> Option<Bbox> {
    let (mut x_lo, mut y_lo, mut x_hi, mut y_hi) = (u32::MAX, u32::MAX, 0u32, 0u32);
    let mut count = 0u32;
    for y in 0..h {
        for x in 0..w {
            if !close(px(rgba, w, x, y), bg, tol) {
                x_lo = x_lo.min(x);
                y_lo = y_lo.min(y);
                x_hi = x_hi.max(x);
                y_hi = y_hi.max(y);
                count += 1;
            }
        }
    }
    (count > 0).then_some(Bbox {
        x_lo,
        x_hi,
        y_lo,
        y_hi,
        count,
    })
}

/// The document background color, sampled from a frame corner (the paint body
/// fills `bounds` with `th.background` first).
fn bg_of(rgba: &[u8], w: u32) -> [u8; 4] {
    px(rgba, w, 1, 1)
}

/// The magenta wash as it reads back from an opaque RGBA8888 surface.
const MAG: [u8; 4] = [0xFF, 0x00, 0xFF, 0xFF];

// ── highlight paints behind exactly the highlighted run ──────────────────

#[test]
fn highlight_wash_paints_and_follows_the_highlighted_run() {
    // "HELLO WORLD FRIEND": highlight the LEFT run (0..5) vs the RIGHT run
    // (12..18) vs nothing.
    let (left, w, hpx) = render(model_para("HELLO WORLD FRIEND", Some((0, 5))));
    let (right, _, _) = render(model_para("HELLO WORLD FRIEND", Some((12, 18))));
    let (none, _, _) = render(model_para("HELLO WORLD FRIEND", None));

    let lb =
        scan_color(&left, w, hpx, MAG, 8).expect("left-highlight run must paint a magenta wash");
    let rb =
        scan_color(&right, w, hpx, MAG, 8).expect("right-highlight run must paint a magenta wash");
    assert!(
        scan_color(&none, w, hpx, MAG, 8).is_none(),
        "an un-highlighted paragraph must paint NO magenta wash"
    );

    // Substantial solid band, not a stray anti-aliased speck.
    assert!(
        lb.count > 200,
        "the wash is a solid band, got {} px",
        lb.count
    );
    assert!(
        rb.count > 200,
        "the wash is a solid band, got {} px",
        rb.count
    );

    // The band FOLLOWS its run: highlighting the left run puts the band's
    // centroid left of highlighting the right run's.
    let l_cx = (lb.x_lo + lb.x_hi) / 2;
    let r_cx = (rb.x_lo + rb.x_hi) / 2;
    assert!(
        l_cx < r_cx,
        "left-run wash centroid ({l_cx}) must be left of right-run wash centroid ({r_cx})"
    );
    // And the left band starts near the content's left inset, while the right
    // band starts well to the right of it — "behind exactly that run".
    assert!(
        rb.x_lo > lb.x_hi,
        "the right-run wash (x>={}) must lie entirely right of the left-run wash (x<={})",
        rb.x_lo,
        lb.x_hi
    );

    // Vertical sanity: the wash sits on the text line, not at the frame edges.
    assert!(
        lb.y_lo > 0 && lb.y_hi < hpx - 1,
        "the wash band is within the content, not spanning the frame edges"
    );
}

// ── per-run font SIZE changes painted geometry ───────────────────────────

#[test]
fn per_run_font_size_changes_painted_ink() {
    let big = {
        let mut m = RichDocModel::new();
        m.push_paragraph("MMMMMMMM", RichStyle::plain());
        m.set_run_font_size(caret_at(0, 0), caret_at(0, 8), Some(30.0));
        render(openapp_text::SharedRichDocModel::new(m))
    };
    let small = {
        let mut m = RichDocModel::new();
        m.push_paragraph("MMMMMMMM", RichStyle::plain());
        m.set_run_font_size(caret_at(0, 0), caret_at(0, 8), Some(10.0));
        render(openapp_text::SharedRichDocModel::new(m))
    };
    let (bg_b, wb, hb) = (bg_of(&big.0, big.1), big.1, big.2);
    let (bg_s, _, _) = (bg_of(&small.0, small.1), small.1, small.2);
    let ink_big = scan_ink(&big.0, wb, hb, bg_b, 24).expect("size-30 run inks");
    let ink_small = scan_ink(&small.0, small.1, small.2, bg_s, 24).expect("size-10 run inks");
    assert!(
        ink_big.count > ink_small.count * 3,
        "a size-30 run must ink FAR more pixels than size-10 (big={}, small={})",
        ink_big.count,
        ink_small.count
    );
    // Taller ink too.
    let big_h = ink_big.y_hi - ink_big.y_lo;
    let small_h = ink_small.y_hi - ink_small.y_lo;
    assert!(
        big_h > small_h,
        "size-30 ink is taller ({big_h}) than size-10 ({small_h})"
    );
}

// ── per-run font FAMILY changes painted geometry ─────────────────────────

#[test]
fn per_run_font_family_changes_painted_ink() {
    openapp_text::test_font::install_test_font(); // dev-05b: bundled faces, host-independent
    let text = "iiiiiiiiii";
    let mono = {
        let mut m = RichDocModel::new();
        m.push_paragraph(text, RichStyle::plain());
        m.set_run_font_family(
            caret_at(0, 0),
            caret_at(0, text.len()),
            Some("Menlo".to_string()),
        );
        render(openapp_text::SharedRichDocModel::new(m))
    };
    let prop = {
        let mut m = RichDocModel::new();
        m.push_paragraph(text, RichStyle::plain());
        m.set_run_font_family(
            caret_at(0, 0),
            caret_at(0, text.len()),
            Some("Helvetica Neue".to_string()),
        );
        render(openapp_text::SharedRichDocModel::new(m))
    };
    let (bg_m, wm, hm) = (bg_of(&mono.0, mono.1), mono.1, mono.2);
    let (bg_p, wp, hp) = (bg_of(&prop.0, prop.1), prop.1, prop.2);
    let ink_m = scan_ink(&mono.0, wm, hm, bg_m, 24).expect("Menlo inks");
    let ink_p = scan_ink(&prop.0, wp, hp, bg_p, 24).expect("Helvetica inks");
    let width_m = ink_m.x_hi - ink_m.x_lo;
    let width_p = ink_p.x_hi - ink_p.x_lo;
    // Monospace 'i' reserves an em-ish advance each; proportional 'i' is narrow.
    // The two families MUST shape the same text to visibly different extents.
    assert!(
        width_m.abs_diff(width_p) > 10,
        "two font families must ink '{text}' to visibly different widths \
         (Menlo={width_m}, Helvetica={width_p})"
    );
}
