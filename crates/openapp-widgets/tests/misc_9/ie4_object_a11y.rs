//! **Phase 8 / IE4 (consumer hardening — a11y).** The doc-tier
//! `AxTextRun` a screen reader consumes replaces each inline object's
//! `U+FFFC` char with the renderer-supplied accessible DESCRIPTION
//! (`DocObjectRenderer::describe`), while keeping the object EXACTLY ONE
//! addressable character whose per-grapheme geometry is the placeholder
//! rect. Inbound AT selection across an object counts it as one character,
//! so a `(run, character)` position round-trips to the correct byte.
//!
//! Band-aid-immune observables (AP#15): the REAL published `AxTextContent`
//! — the run's `text` string, its `character_lengths` (one entry per model
//! grapheme, summing to the run bytes), the painted per-character widths,
//! and the round-tripped `(run, character)` selection. Never a return-value
//! or trace proxy.
//!
//! AP#18 — the load-bearing production revert that re-REDs each leg:
//! - `object_char_reads_as_the_renderer_description` /
//!   `character_lengths_keep_the_object_one_addressable_character`:
//!   reverting the IE4 substitution in `accessibility_text` (always
//!   `text.clone()` + `character_lengths(&text, …)`) → the run text carries
//!   the bare `U+FFFC` and the object's `character_lengths` entry is 3, RED
//!   at the description-substring / entry-length assertion.
//! - `no_renderer_still_labels_the_object`: reverting the `None =>
//!   INLINE_OBJECT_AX_LABEL` arm → the object reads as a raw `U+FFFC`, RED.
//! - `visible_object_grapheme_width_is_the_placeholder_box`: reverting the
//!   objects shaping path (S3) OR the substitution's one-character
//!   invariant → the object width collapses / counts desync, RED.
//! - `inbound_selection_after_an_object_maps_to_the_right_byte`: a
//!   regression pin on the model-carried design (the object is ONE
//!   U+FFFC grapheme both directions); reverting the grapheme walk in
//!   `caret_of` would misplace it.

#![forbid(unsafe_code)]
use openapp_widget::Styled as _;
use std::any::Any;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_text::{BytePos, DocCaret, RichDocModel, RichStyle, OBJECT_REPLACEMENT};
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, RichDocArea};

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};

const OBJ: Size = Size {
    width: 40.0,
    height: 20.0,
};
const DESC: &str = "equation x squared";

/// Payload is irrelevant to the a11y substitution — the renderer's
/// `describe` supplies the label from the (type-erased) payload.
struct Payload;

/// A [`DocObjectRenderer`] whose `describe` returns a fixed label.
#[derive(Clone)]
struct Describing;
impl openapp_text::DocObjectRenderer for Describing {
    fn measure(&self, _p: &dyn Any, _ctx: &openapp_text::ObjectMeasureCtx) -> Size {
        OBJ
    }
    fn paint(
        &self,
        _p: &dyn Any,
        _ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
    }
    fn describe(&self, _p: &dyn Any) -> String {
        DESC.to_string()
    }
}

/// One paragraph `"he\u{FFFC}llo"` — an object spliced at byte 2 (6 model
/// graphemes: h, e, object, l, l, o).
fn model_with_object() -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.push_paragraph("hello", RichStyle::plain());
    let payload: Rc<dyn Any> = Rc::new(Payload);
    m.insert_object(
        DocCaret {
            block: 0,
            pos: BytePos(2),
        },
        payload,
    );
    openapp_text::SharedRichDocModel::new(m)
}

fn area_with(renderer: Option<Describing>) -> RichDocArea {
    let a = rich_doc_area_shared(model_with_object()).font_size(16.0);
    match renderer {
        Some(r) => a.object_renderer(r),
        None => a,
    }
}

fn with_area<R>(
    h: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
    f: impl FnOnce(&RichDocArea) -> R,
) -> R {
    let runtime = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let arena = runtime.arena();
    let area = (arena.get(root).expect("root present") as &dyn std::any::Any)
        .downcast_ref::<RichDocArea>()
        .expect("root is a RichDocArea");
    f(area)
}

#[test]
fn object_char_reads_as_the_renderer_description() {
    // The published run text substitutes the object's U+FFFC with the
    // renderer's description — a screen reader announces "equation x
    // squared", never the opaque object char.
    let area = area_with(Some(Describing));
    let content = Widget::accessibility_text(&area).expect("text semantics");
    assert_eq!(content.runs.len(), 1, "one paragraph → one run");
    let run = &content.runs[0];
    assert!(
        run.text.contains(DESC),
        "the object char must read as its description, got {:?}",
        run.text
    );
    assert!(
        !run.text.contains(OBJECT_REPLACEMENT),
        "no bare U+FFFC may survive into the a11y run, got {:?}",
        run.text
    );
    // The surrounding text is intact around the substitution.
    assert_eq!(run.text, format!("he{DESC}llo"));
}

#[test]
fn character_lengths_keep_the_object_one_addressable_character() {
    // The object is EXACTLY ONE character whose byte length is the
    // description's — the char COUNT stays 6 (h, e, object, l, l, o), so
    // outbound positions and inbound AT selection index the same units.
    let area = area_with(Some(Describing));
    let content = Widget::accessibility_text(&area).expect("text semantics");
    let run = &content.runs[0];
    assert_eq!(
        run.character_lengths.len(),
        6,
        "6 model graphemes → 6 accesskit characters (object counts as one)"
    );
    // character_lengths sum to the run's bytes (the accesskit contract).
    let sum: usize = run.character_lengths.iter().map(|&l| l as usize).sum();
    assert_eq!(sum, run.text.len(), "character_lengths sum to run bytes");
    // The object character (index 2) carries the whole description length.
    assert_eq!(
        run.character_lengths[2] as usize,
        DESC.len(),
        "the object is one character spanning the full description"
    );
    // The neighbours are single-byte ASCII graphemes.
    assert_eq!(run.character_lengths[0], 1);
    assert_eq!(run.character_lengths[1], 1);
    assert_eq!(run.character_lengths[3], 1);
}

#[test]
fn no_renderer_still_labels_the_object() {
    // With NO object_renderer installed the object still reads as the
    // generic label — never a silent, bare U+FFFC.
    let area = area_with(None);
    let content = Widget::accessibility_text(&area).expect("text semantics");
    let run = &content.runs[0];
    assert!(
        !run.text.contains(OBJECT_REPLACEMENT),
        "no-renderer object must still carry a label, got {:?}",
        run.text
    );
    assert!(
        run.text.contains(openapp_text::INLINE_OBJECT_AX_LABEL),
        "no-renderer object reads as the generic label, got {:?}",
        run.text
    );
    // Still exactly one character for the object.
    assert_eq!(run.character_lengths.len(), 6);
}

#[test]
fn visible_object_grapheme_width_is_the_placeholder_box() {
    // Painted: the object character carries real geometry — its width is
    // the reserved placeholder box (≈ the renderer-measured 40px), NOT a
    // thin glyph advance, and positions/widths align 1:1 with the
    // character count.
    let area = area_with(Some(Describing));
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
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
    let root = h.app().runtime(WindowId::MAIN).unwrap().root().unwrap();

    let (lens, positions, widths) = with_area(&h, root, |a| {
        let c = Widget::accessibility_text(a).expect("text semantics");
        let run = &c.runs[0];
        (
            run.character_lengths.len(),
            run.character_positions
                .clone()
                .expect("visible run has positions"),
            run.character_widths
                .clone()
                .expect("visible run has widths"),
        )
    });
    assert_eq!(
        positions.len(),
        lens,
        "positions align with character count"
    );
    assert_eq!(widths.len(), lens, "widths align with character count");
    // The object character (index 2) is the placeholder box width — clearly
    // wider than a 16px 'e' glyph, close to the measured 40px.
    assert!(
        widths[2] > 24.0,
        "the object grapheme width must be the placeholder box (~{}px), got {}",
        OBJ.width,
        widths[2]
    );
    // The object occupies horizontal space: the next character starts to
    // its right by roughly the box width.
    assert!(
        positions[3] - positions[2] > 24.0,
        "the character after the object starts past the reserved box (pos2={}, pos3={})",
        positions[2],
        positions[3]
    );
}

#[test]
fn inbound_selection_after_an_object_maps_to_the_right_byte() {
    // Inbound AT selection whose focus is the character AFTER the object
    // (character index 3 = h,e,object then the caret) round-trips: the
    // grapheme walk counts the object as ONE character both directions, so
    // the caret lands right after the object's U+FFFC (byte 5) and reads
    // back as character 3.
    let area = area_with(Some(Describing));
    // Drive the published AT route.
    let mut ax_fixture = openapp_widgets_testkit::AxFixture::new(area);
    ax_fixture.selection(
        openapp_a11y::AxTextPosition::new(0, 0),
        openapp_a11y::AxTextPosition::new(0, 3),
    );
    let content = ax_fixture.text().expect("text semantics");
    let (anchor, focus) = content.selection.expect("selection published");
    assert_eq!((anchor.run, anchor.character), (0, 0), "anchor adopted");
    assert_eq!(
        (focus.run, focus.character),
        (0, 3),
        "focus AFTER the object round-trips as one character past it"
    );
}
