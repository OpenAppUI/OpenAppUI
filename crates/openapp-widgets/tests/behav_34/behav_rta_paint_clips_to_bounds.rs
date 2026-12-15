//! **Card B (rta-live-damage-fix) — RichTextArea must clip ALL ink to its
//! widget bounds (no glyph ink beyond bounds).**
//!
//! Before this card `RichTextArea::paint` issued the glyph paragraph (and the
//! selection wash / squiggles / preedit / caret) with NO `clip_rect` at all —
//! unlike `TextField` (`clip_rect(bounds)`, text_field.rs) and `CodeArea`
//! (`clip_rect(text_rect)`, code_area.rs), both of which paint their background
//! OUTSIDE the clip and every ink stroke INSIDE it. A word wider than the area's
//! committed width therefore painted its overflow glyphs PAST the right edge,
//! into whatever sat beside the area. That ink lies OUTSIDE the widget's bounds
//! and (since `paint_overflow() == 0`) outside every reachable damage region, so
//! a later live edit that shortens the line can never erase it — the vacated
//! tail persists as an unclearable ghost (the "stale composite" finding).
//!
//! These are RASTER witnesses under the headless harness. A 120px-wide area is
//! mounted (the well is wider, but a container does not stretch its child) and
//! seeded with a 44px word far wider than 120px. The observable is GLYPH INK —
//! dark, near-neutral pixels (`r≈g≈b`, all low) — which appears NOWHERE in the
//! band to the RIGHT of the area's bounds except as escaped ink: that band is
//! the empty container interior (grey window bg ≈ 245) with no other widget.
//!
//! Contract (all arms): ZERO ink pixels outside the area's bounds; the SAME
//! word still paints its in-bounds columns (a non-vacuity guard proving the ink
//! predicate matches real glyphs and the clip did not erase legitimate ink).
//!
//! # DO NOT
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions (e.g. relax the ZERO-outside-ink assertion to a threshold, or
//! drop the in-bounds non-vacuity guard).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use openapp_geo::{Point, Rect, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton};
use openapp_text::caret::install_default_text_model_registry_factory;
use openapp_text::{BytePos, RichStyle, StyledString, StyledTextModel};
use openapp_widget::build_arena::paint_build;
use openapp_widget::Styled;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{column, container, rich_text_area, RichTextArea, RichTextAreaHandle}; // CARD A7 — text-family style-PROPERTY builders come from this trait

type Model = StyledString;
type Handle = RichTextAreaHandle<Model>;

const WINDOW: Size = Size {
    width: 900.0,
    height: 320.0,
};
const INSIDE: Point = Point::new(20.0, 16.0);

/// Mount a `RichTextArea` over `model` at `font_size` in a definite 820x200
/// well, with the RTA's OWN geometry declared at 120×200 (see the pin comment
/// below), so any word wider than 120px overflows its right edge.
fn mount_model(model: Model, font_size: f32) -> (HeadlessHarness<WidgetApp>, Handle) {
    mount_model_at(model, font_size, 120.0)
}

/// [`mount_model`] with the area `width` wide (the in-bounds invariance arm
/// renders the same fixture narrow and wide).
fn mount_model_at(
    model: Model,
    font_size: f32,
    width: f32,
) -> (HeadlessHarness<WidgetApp>, Handle) {
    install_default_text_model_registry_factory();
    let builder = rich_text_area(model).font_size(font_size);
    let handle = builder.handle();
    // Pin the RTA's test geometry DECLARATIVELY at the 120×200 every arm's
    // premise is built on (declared extents defeat fill — CSZ-1/W1b). Post
    // hug-preferred-compose a bare `container()` stretches the fill-typed RTA
    // to its full 820px, which would silently VACATE the clip arms (nothing
    // overflows an 820-wide box) and shift the arm-3 checksum region.
    let area: RichTextArea<Model> = builder.build().width(width).height(200.0);
    let well = paint_build(|| container().width(820.0).height(200.0).body(area));
    let root = move || WidgetApp::root(column().child(well));
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(root);
        let __w606_mount_size = WINDOW;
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
    (h, handle)
}

fn mount(initial: &str, font_size: f32) -> (HeadlessHarness<WidgetApp>, Handle) {
    mount_model(
        StyledString::with_text(initial, RichStyle::plain()),
        font_size,
    )
}

// ── ink detection ────────────────────────────────────────────────────────────

/// A GLYPH-INK pixel: dark and near-neutral (`r≈g≈b`, all low). The field
/// background is white (`≈255`), the container/window bg is grey (`≈245`), and
/// the selection wash (unused here — no selection) is a light blue; none satisfy
/// this. Anti-aliased glyph edges fade toward the bg, but the glyph cores are
/// near-black — a generous `< 120` band captures them while excluding both
/// backgrounds.
fn is_ink(p: [u8; 4]) -> bool {
    let (r, g, b) = (p[0] as i32, p[1] as i32, p[2] as i32);
    r < 120 && g < 120 && b < 120
}

/// Count ink pixels inside the half-open rect `[x0,x1) × [y0,y1)`, clamped to the
/// framebuffer.
fn ink_in_band(
    h: &mut HeadlessHarness<WidgetApp>,
    x0: usize,
    x1: usize,
    y0: usize,
    y1: usize,
) -> u32 {
    let w = WINDOW.width as usize;
    let hpx = WINDOW.height as usize;
    let fb = h.framebuffer_rgba();
    let mut n = 0u32;
    for y in y0..y1.min(hpx) {
        for x in x0..x1.min(w) {
            let o = (y * w + x) * 4;
            if is_ink([fb[o], fb[o + 1], fb[o + 2], fb[o + 3]]) {
                n += 1;
            }
        }
    }
    n
}

/// The area's committed bounds (integer pixel rect), from the arena.
fn bounds(h: &HeadlessHarness<WidgetApp>, handle: &Handle) -> Rect {
    let id = handle.widget_id().expect("area id after first layout");
    h.widget_bounds(id).expect("area bounds after first layout")
}

// ── ARM 1: a single word wider than bounds — right-edge ink clip ─────────────
//
// "WORLD" at 44px is a single unwrappable word ≈170px wide in a 120px box; its
// tail ("LD") overflows the right edge. At HEAD (no clip) that ink paints into
// the container interior past x = bounds.max_x; after the fix ZERO ink survives
// there, while the in-bounds columns ("WOR") still paint.
#[test]
fn long_word_ink_clips_at_right_edge() {
    on_main(|| {
        let (mut h, handle) = mount("WORLD", 44.0);
        let b = bounds(&h, &handle);
        let max_x = (b.origin.x + b.size.width).round() as usize; // 120
        let max_y = (b.origin.y + b.size.height).round() as usize; // 200

        // Non-vacuity: the word paints real ink inside the bounds (the predicate
        // matches glyphs and the clip did not erase legitimate in-bounds ink).
        let inside = ink_in_band(&mut h, 0, max_x, 0, max_y);
        assert!(
            inside > 100,
            "SETUP: the word paints in-bounds ink (got {inside} px)"
        );

        // Contract: NO ink in the band to the right of the bounds edge. The band
        // is the empty container interior — any ink there is escaped glyph ink.
        let outside = ink_in_band(&mut h, max_x + 1, max_x + 200, 0, max_y);
        assert_eq!(
            outside,
            0,
            "a word wider than the area painted {outside} ink pixels PAST its right \
             bounds edge (x >= {}). RichTextArea must clip all glyph ink to its \
             bounds, exactly as TextField (clip_rect(bounds)) and CodeArea \
             (clip_rect(text_rect)) do.",
            max_x + 1
        );
    });
}

// ── ARM 2: a soft-wrapped two-line paragraph — every line clips ─────────────
//
// "HELLO WORLD" at 44px wraps to `HELLO` / `WORLD` (two visual lines), each
// ≈170px wide. Both lines overflow the right edge at HEAD. The fix must clip
// BOTH; and no ink may bleed BELOW the bounds bottom edge either.
#[test]
fn wrapped_lines_clip_at_bounds() {
    on_main(|| {
        let (mut h, handle) = mount("HELLO WORLD", 44.0);
        let b = bounds(&h, &handle);
        let max_x = (b.origin.x + b.size.width).round() as usize; // 120
        let max_y = (b.origin.y + b.size.height).round() as usize; // 200

        let inside = ink_in_band(&mut h, 0, max_x, 0, max_y);
        assert!(
            inside > 100,
            "SETUP: both wrapped lines paint in-bounds ink (got {inside} px)"
        );

        // Right-edge overflow across the FULL height (both wrapped rows).
        let right = ink_in_band(&mut h, max_x + 1, max_x + 200, 0, max_y);
        assert_eq!(
            right, 0,
            "the wrapped lines painted {right} ink pixels past the right bounds edge \
             — every wrapped line's overflow must be clipped, not just the first."
        );

        // Bottom-edge overflow (the band below the bounds, within the x-column).
        // A future vertical overflow (e.g. a shortened `max_rows` scroll) must be
        // clipped too; this locks the vertical clip alongside the horizontal one.
        let below = ink_in_band(&mut h, 0, max_x, max_y + 1, max_y + 100);
        assert_eq!(
            below, 0,
            "no ink may bleed below the area's bottom bounds edge (got {below} px)"
        );
    });
}

// ── ARM 3: in-bounds invariance — the clip must not alter any in-bounds pixel ─
//
// A styled fixture that fits ENTIRELY within the bounds (a small font, short
// text, with a bold run) makes the clip a strict no-op: pre-fix and post-fix
// frames are byte-identical there. The arm pins an FNV-1a checksum over the
// in-bounds region; under AP#18 revert-replay it stays GREEN in BOTH the clipped
// (fixed) and unclipped (reverted) builds — proving the clip touched no in-bounds
// pixel. A single-pixel drift in the styled ink flips the checksum RED.
#[test]
fn styled_in_bounds_render_is_invariant() {
    on_main(|| {
        // "Rich Bold" at 16px ≈ 70px wide, one line ≈ 20px tall — fully inside
        // the 120x200 bounds. "Bold" is a genuinely styled (bold) run.
        let fixture = || {
            let mut model = StyledString::with_text("Rich Bold", RichStyle::plain());
            let mut styled = RichStyle::plain();
            styled.bold = true;
            model.set_style(BytePos(5)..BytePos(9), styled);
            model
        };
        let render = |width: f32| {
            let (mut h, handle) = mount_model_at(fixture(), 16.0, width);
            {
                let __w606_input_0 = &mut h;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: INSIDE,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: INSIDE,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                {
                    let __w606_frame_count: u64 = 1;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let b = bounds(&h, &handle);
            (h, b)
        };
        let (mut narrow, b) = render(120.0);
        let max_x = (b.origin.x + b.size.width).round() as usize;
        let max_y = (b.origin.y + b.size.height).round() as usize;

        // The fixture fits: zero ink escapes either edge (guards the "fully
        // inside" premise — if the font metrics ever grow past the box, the
        // invariance comparison would be measuring clipped content, not a no-op).
        let outside = ink_in_band(&mut narrow, max_x + 1, max_x + 200, 0, max_y)
            + ink_in_band(&mut narrow, 0, max_x, max_y + 1, max_y + 100);
        assert_eq!(
            outside, 0,
            "PREMISE: the styled fixture fits within bounds (got {outside} escaped px)"
        );

        // The clip is a no-op for in-bounds content: the SAME fixture in a
        // 600-wide area — where no clip edge comes near the text — paints the
        // identical pixels over the narrow area's interior (its right-edge
        // border and focus-ring columns excluded; they sit at a different x in
        // the wide render).
        let (mut wide, _) = render(600.0);
        let band_right = max_x.saturating_sub(4);
        let w = WINDOW.width as usize;
        let narrow_fb = narrow.framebuffer_rgba();
        let wide_fb = wide.framebuffer_rgba();
        let mut differing = Vec::new();
        for y in 0..max_y {
            for x in 0..band_right {
                let o = (y * w + x) * 4;
                if narrow_fb[o..o + 4] != wide_fb[o..o + 4] {
                    differing.push((x, y));
                }
            }
        }
        assert!(
            ink_in_band(&mut narrow, 0, band_right, 0, max_y) > 20,
            "non-vacuity: the narrow render paints the styled text in-bounds"
        );
        assert!(
            differing.is_empty(),
            "the in-bounds region changed with the clip edge — clipping to bounds must NOT \
             alter any pixel inside the bounds; {} px differ, first {:?}",
            differing.len(),
            differing.first()
        );
    });
}
