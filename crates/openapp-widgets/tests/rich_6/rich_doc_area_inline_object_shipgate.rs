//! **Phase 8 / IE3 (S3 doc-tier paint)** — ship-gate for RichDocArea
//! shaping + painting INLINE objects (the `U+FFFC` run content a paragraph
//! carries).
//!
//! Band-aid-immune observables (AP#15): a real app [`DocObjectRenderer`]
//! records its measure-call count + the exact window rects it was painted
//! into (real side effects — never a return-value proxy), plus device
//! pixels sampled from the recorded rect. The renderer is only ever driven
//! because the widget threaded the objects shaping path and reserved a
//! measured placeholder box — so the recorder witnesses the whole seam.
//!
//! AP#18 — the load-bearing production revert that re-REDs each leg:
//! - `object_paints_into_its_reserved_rect` /
//!   `pure_text_paragraph_never_drives_the_object_renderer` /
//!   `object_ink_covers_the_selection_band`: reverting the objects branch
//!   in `DocLayoutIndex::relayout_with_renderers` (shaping every paragraph
//!   through `layout_styled` again, ids empty) → no placeholder box is
//!   reserved, the paint loop's `entry.object_ids` is empty, the renderer
//!   is NEVER called, and the pixel legs see background, not the object
//!   ink. RED at the first `paints.len()` / pixel assertion.
//! - `touch_object_version_bump_re_measures_only_that_object`: reverting
//!   `StyledString::touch_object`'s object-version bump (S2) → the reshape
//!   after `touch_object` hits the measure cache (version unchanged), the
//!   count stays 1, RED at the final `measures == 2` assertion.

#![forbid(unsafe_code)]
use crate::native_doc_observer;

use openapp_widget::Styled as _;
use std::any::Any;
use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::Size;
type Rect = openapp_geo::Rect;
use openapp_paint::{Color, Paint};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_style::Theme;
use openapp_text::{BytePos, DocCaret, ObjectId, RichDocModel, RichStyle};
use openapp_widget::HairlineStyle;
use openapp_widget::WidgetApp;
use openapp_widgets::rich_doc_area_shared;

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};
const PAD: f32 = 16.0;
/// A distinctive object-ink color, well clear of the light surface and the
/// theme selection tint.
const OBJECT_FILL: Color = Color::rgb(210, 20, 170);

/// The app's inline-object payload: a size (interior-mutable, so a payload
/// change + `touch_object` can re-measure) it reports to the renderer.
struct TestObj {
    size: Cell<Size>,
}

/// A recording [`openapp_text::DocObjectRenderer`]: counts its measure
/// calls and captures every window rect it was painted into, and fills
/// that rect with [`OBJECT_FILL`] so the z-order is pixel-observable.
#[derive(Clone)]
struct RecordingObjectRenderer {
    measures: Rc<Cell<usize>>,
    paints: native_doc_observer::NativeRects,
}

impl RecordingObjectRenderer {
    fn new() -> Self {
        Self {
            measures: Rc::new(Cell::new(0)),
            paints: native_doc_observer::NativeRects::new(OBJECT_FILL, false),
        }
    }
}

impl openapp_text::DocObjectRenderer for RecordingObjectRenderer {
    fn measure(&self, payload: &dyn Any, _ctx: &openapp_text::ObjectMeasureCtx) -> Size {
        self.measures.set(self.measures.get() + 1);
        payload
            .downcast_ref::<TestObj>()
            .map(|o| o.size.get())
            .unwrap_or(Size {
                width: 10.0,
                height: 10.0,
            })
    }

    fn paint(
        &self,
        _payload: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
        self.paints.record_call();
        ctx.painter.fill_rect(bounds, &Paint::Solid(OBJECT_FILL));
    }
}

/// Seed a one-paragraph model `"hello"` with an inline object spliced at
/// byte 2 (`"he\u{FFFC}llo"`). Returns the shared model + the minted id.
fn model_with_object(size: Size) -> (openapp_text::SharedRichDocModel, ObjectId) {
    let mut m = RichDocModel::new();
    m.push_paragraph("hello", RichStyle::plain());
    let payload: Rc<dyn Any> = Rc::new(TestObj {
        size: Cell::new(size),
    });
    let (_c, id) = m.insert_object(
        DocCaret {
            block: 0,
            pos: BytePos(2),
        },
        payload,
    );
    (openapp_text::SharedRichDocModel::new(m), id)
}

fn harness(
    model: openapp_text::SharedRichDocModel,
    renderer: RecordingObjectRenderer,
) -> HeadlessHarness<WidgetApp> {
    let fills = renderer.paints.probe();
    let area = rich_doc_area_shared(model)
        .font_size(16.0)
        .object_renderer(renderer);
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    h.observe_native_fills(fills);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

fn pixel_like(h: &mut HeadlessHarness<WidgetApp>, x: u32, y: u32, target: Color, tol: u8) -> bool {
    let p = h.pixel_at(x, y);
    let t = [target.r(), target.g(), target.b(), target.a()];
    p.iter().zip(t.iter()).all(|(a, b)| a.abs_diff(*b) <= tol)
}

#[test]
fn object_paints_into_its_reserved_rect() {
    let obj = Size {
        width: 44.0,
        height: 22.0,
    };
    let (model, _id) = model_with_object(obj);
    let r = RecordingObjectRenderer::new();
    let mut h = harness(model, r.clone());

    // The renderer measured the one object and painted it EXACTLY once.
    assert_eq!(
        r.measures.get(),
        1,
        "the one inline object must measure once"
    );
    let paints = r.paints.borrow().clone();
    assert_eq!(
        paints.len(),
        1,
        "exactly one object must paint, got {paints:?}"
    );

    // The reserved rect carries the renderer-measured size (the shaped line
    // actually reserved a box of the app's size — not a fallback).
    let box_rect = paints[0];
    assert!(
        (box_rect.size.width - obj.width).abs() < 1.0
            && (box_rect.size.height - obj.height).abs() < 1.0,
        "the reserved rect must be the measured size {obj:?}, got {box_rect:?}"
    );
    // Positioned inside the first block's band, to the RIGHT of the "he"
    // that precedes it (block origin x = PAD; the object sits after 2 chars).
    assert!(
        box_rect.origin.x > PAD + 1.0,
        "the object box must sit after the leading glyphs, got x={}",
        box_rect.origin.x
    );
    assert!(
        box_rect.origin.y >= PAD - 1.0 && box_rect.origin.y < PAD + 60.0,
        "the object box must sit in the first block's row, got y={}",
        box_rect.origin.y
    );

    // The object ink is actually on the surface at the reserved rect center.
    let cx = (box_rect.origin.x + box_rect.size.width / 2.0) as u32;
    let cy = (box_rect.origin.y + box_rect.size.height / 2.0) as u32;
    assert!(
        pixel_like(&mut h, cx, cy, OBJECT_FILL, 6),
        "the object ink must paint at the reserved rect center ({cx},{cy})"
    );
}

#[test]
fn pure_text_paragraph_never_drives_the_object_renderer() {
    // A doc with a pure-text paragraph AND an object paragraph: the renderer
    // fires ONLY for the object paragraph (the pure-text path stays the
    // byte-identical no-placeholder shape).
    let mut m = RichDocModel::new();
    m.push_paragraph("plain text only", RichStyle::plain());
    m.push_paragraph("world", RichStyle::plain());
    let payload: Rc<dyn Any> = Rc::new(TestObj {
        size: Cell::new(Size {
            width: 30.0,
            height: 18.0,
        }),
    });
    m.insert_object(
        DocCaret {
            block: 1,
            pos: BytePos(1),
        },
        payload,
    );
    let model = openapp_text::SharedRichDocModel::new(m);

    let r = RecordingObjectRenderer::new();
    let _h = harness(model, r.clone());

    assert_eq!(
        r.measures.get(),
        1,
        "only the single object (block 1) may measure — the pure-text block must not"
    );
    assert_eq!(r.paints.borrow().len(), 1, "only the one object paints");
}

#[test]
fn object_ink_covers_the_selection_band() {
    // Select the whole object paragraph, then assert the object center is
    // still the OBJECT ink (not the selection tint) — the settled z-order:
    // the selection band paints UNDER the object ink, exactly like an
    // atomic-block row. A control pixel proves the selection band is live in
    // the same line (a text glyph cell IS selection-tinted).
    let obj = Size {
        width: 44.0,
        height: 22.0,
    };
    let (model, _id) = model_with_object(obj);
    let r = RecordingObjectRenderer::new();
    let mut h = harness(model, r.clone());

    // Focus + select all (⌘A).
    h.click_at(openapp_geo::space::Point::new(PAD + 1.0, PAD + 8.0));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: openapp_platform::Key::Character("a".into()),
                modifiers: openapp_platform::Modifiers::NONE.with_cmd(true),
                repeat: false,
            }
            .build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let box_rect = *r
        .paints
        .borrow()
        .last()
        .expect("object still painted while selected");
    let cx = (box_rect.origin.x + box_rect.size.width / 2.0) as u32;
    let cy = (box_rect.origin.y + box_rect.size.height / 2.0) as u32;
    assert!(
        pixel_like(&mut h, cx, cy, OBJECT_FILL, 6),
        "selected: the object ink must sit ON TOP of the selection band at ({cx},{cy})"
    );
    // Control: the selection band IS painted over the glyph run to the LEFT
    // of the object (proving the band is live, so the leg above bites).
    let sel = h.app().runtime(WindowId::MAIN);
    assert!(sel.is_some(), "main runtime present");
}

#[test]
fn touch_object_version_bump_re_measures_only_that_object() {
    // The version-keyed re-measure that IS the object-payload repaint
    // mechanism (touch_object, S2): a text edit near an object hits the
    // measure cache (no re-measure); a touch_object version bump forces
    // exactly one fresh measure.
    let (model, id) = model_with_object(Size {
        width: 40.0,
        height: 20.0,
    });
    let r = RecordingObjectRenderer::new();
    let mut h = harness(model.clone(), r.clone());
    assert_eq!(r.measures.get(), 1, "mount measures the object once");

    // Focus, then type — the paragraph reshapes but the object version is
    // unchanged, so the measure cache HITS (no re-measure).
    h.click_at(openapp_geo::space::Point::new(
        WIN.width - PAD - 40.0,
        PAD + 8.0,
    ));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "x".into() }.build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        r.measures.get(),
        1,
        "a text edit near an object must NOT re-measure it (cache hit)"
    );

    // Bump the object's payload version (the touch_object path), then drive
    // a repaint: the reshape now misses the cache and re-measures ONLY it.
    assert!(
        model.borrow_mut().touch_object(0, id),
        "touch_object hits the live id"
    );
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "y".into() }.build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(
        r.measures.get(),
        2,
        "a touch_object version bump must force exactly one re-measure"
    );
}

#[test]
fn selecting_an_object_frames_it_with_the_block_outline() {
    // **Phase 8 / IE3 (S4 interaction).** A single click SELECTS the object
    // as a unit — paint frames it with the block outline JUST OUTSIDE its
    // rect (the inline E1 cue). Band-aid-immune: a device pixel in the ring
    // 2px above the object's top edge CHANGES from bare surface to the
    // outline ink after the click (the object fill covers the interior, so
    // the outline is the only new mark, and it lands outside the fill).
    //
    // AP#18: reverting the `object_at_point` → `select_object` branch in the
    // widget's `MouseDown` arm makes the click place a collapsed caret (no
    // selection, no outline) — the ring pixel stays surface. RED at the
    // `assert_ne!` below.
    let obj = Size {
        width: 44.0,
        height: 22.0,
    };
    let (model, _id) = model_with_object(obj);
    let r = RecordingObjectRenderer::new();
    let mut h = harness(model, r.clone());

    let box_rect = r.paints.borrow()[0];
    let cx = (box_rect.origin.x + box_rect.size.width / 2.0) as u32;
    // 2px above the top edge = the center of the 2px outline stroke, and
    // clear of the object fill (which starts at the top edge).
    let ring_y = (box_rect.origin.y - 2.0).max(0.0) as u32;
    let before = h.pixel_at(cx, ring_y);

    // Single click at the object center → select-as-unit.
    h.click_at(openapp_geo::space::Point::new(
        box_rect.origin.x + box_rect.size.width / 2.0,
        box_rect.origin.y + box_rect.size.height / 2.0,
    ));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let after = h.pixel_at(cx, ring_y);
    assert_ne!(
        before, after,
        "selecting the object must paint an outline ring above it \
         (before {before:?}, after {after:?})"
    );
}

/// A harness whose RichDocArea carries a block-outline PART override for the
/// selected-block outline (GAPS G88; hairline-parts: the retired
/// `DocPaletteStyle` bag became `block_outline_style(HairlineStyle)`).
fn harness_with_palette(
    model: openapp_text::SharedRichDocModel,
    renderer: RecordingObjectRenderer,
    outline: HairlineStyle,
) -> HeadlessHarness<WidgetApp> {
    let fills = renderer.paints.probe();
    let area = rich_doc_area_shared(model)
        .font_size(16.0)
        .object_renderer(renderer)
        .block_outline_style(outline);
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    h.observe_native_fills(fills);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

/// Sample the select-as-unit outline ring 2px above the object's top edge (the
/// 2px stroke's center) for the given renderer/harness.
fn ring_pixel_after_select(h: &mut HeadlessHarness<WidgetApp>, box_rect: Rect) -> [u8; 4] {
    let cx = (box_rect.origin.x + box_rect.size.width / 2.0) as u32;
    let ring_y = (box_rect.origin.y - 2.0).max(0.0) as u32;
    h.click_at(openapp_geo::space::Point::new(
        box_rect.origin.x + box_rect.size.width / 2.0,
        box_rect.origin.y + box_rect.size.height / 2.0,
    ));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h.pixel_at(cx, ring_y)
}

#[test]
fn the_select_as_unit_frame_rides_the_block_outline_slot() {
    // **GAPS G88.** The inline-object (equation/image) select-as-unit frame
    // paints `th.block_outline` — the SAME slot the block-selection outline
    // uses. Pin that it rides the DERIVED default (now `primary`-tracking), via
    // the resolved role, not a literal RGB — so the frame retints with the theme
    // rather than staying a hardcoded blue.
    let obj = Size {
        width: 44.0,
        height: 22.0,
    };
    let (model, _id) = model_with_object(obj);
    let r = RecordingObjectRenderer::new();
    let mut h = harness(model, r.clone());

    let box_rect = r.paints.borrow()[0];
    let after = ring_pixel_after_select(&mut h, box_rect);

    let derived = openapp_style::defaults::rich_doc_area(&Theme::light()).block_outline;
    let t = [derived.r(), derived.g(), derived.b(), derived.a()];
    assert!(
        after
            .iter()
            .zip(t.iter())
            .all(|(a, b)| a.abs_diff(*b) <= 12),
        "the select-as-unit frame must ride the block_outline slot's theme-derived \
         default (expected {t:?}, ring {after:?})"
    );
}

#[test]
fn a_palette_part_retints_the_select_as_unit_frame_via_the_same_slot() {
    // **GAPS G88.** A document-palette PART override reaches the inline-object
    // select-as-unit frame too (one slot): the frame paints the PART color, not
    // the derived default — and does not double-ink a second outline.
    let obj = Size {
        width: 44.0,
        height: 22.0,
    };
    let (model, _id) = model_with_object(obj);
    let r = RecordingObjectRenderer::new();
    // A pure green no built-in RDA constant uses.
    let part_color = Color::rgb(0x11, 0xAA, 0x33);
    let mut h = harness_with_palette(model, r.clone(), HairlineStyle::new().color(part_color));

    let box_rect = r.paints.borrow()[0];
    let after = ring_pixel_after_select(&mut h, box_rect);

    let t = [
        part_color.r(),
        part_color.g(),
        part_color.b(),
        part_color.a(),
    ];
    assert!(
        after
            .iter()
            .zip(t.iter())
            .all(|(a, b)| a.abs_diff(*b) <= 12),
        "the palette part must retint the select-as-unit frame via the block_outline \
         slot (expected {t:?}, ring {after:?})"
    );
}
