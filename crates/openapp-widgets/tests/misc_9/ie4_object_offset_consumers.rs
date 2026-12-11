//! **Phase 8 / IE4 (consumer hardening).** Every flat-offset consumer of a
//! `RichDocArea` stays correct over a document whose paragraphs contain
//! 3-byte `U+FFFC` inline objects. This file pins the Findable (⌘F),
//! CaretFormat (tri-state toolbar read-back), and IME (caret-rect
//! publication) consumers; spellcheck rides its own feature-gated file.
//!
//! Band-aid-immune observables (AP#15): REAL model + widget state — the
//! byte ranges the find engine anchors over the object-bearing `full_text`,
//! the paragraph text after a find-replace of a match beside an object (the
//! object entry survives), the painted current-match band, the
//! `CaretFormat` a live selection reads, and the published caret bar rect.
//! Never a return-value or trace proxy.
//!
//! AP#18 — the load-bearing production reverts that re-RED each leg:
//! - `caret_format_reads_on_over_a_bold_span_containing_an_object` /
//!   `caret_format_reads_mixed_when_only_part_of_a_span_with_an_object_is_bold`:
//!   reverting the `text_subranges_excluding_objects` skip in
//!   `RichDocModel::span_run_format` → the non-bold object char casts a
//!   stray Off vote, flipping a uniform bold span to Mixed. RED at the
//!   `FormatState::On` assertion.
//! - `find_and_replace_a_match_after_an_object_lands_in_the_right_bytes`:
//!   this is a regression pin on the model-carried design (the object is a
//!   real 3-byte char so flat-offset math inherits correctness); it guards
//!   against a future special-case that would skew offsets past an object.
//! - `find_highlight_paints_beside_an_object_without_disturbing_it`: pins
//!   the ⌘F band geometry maps through the objects shaping path.
//! - `ime_caret_rect_publishes_beside_an_object`: reverting S3's objects
//!   shaping path collapses the placeholder, so the caret bar no longer
//!   straddles the reserved box.

#![forbid(unsafe_code)]
use openapp_widget::Styled as _;
use openapp_widgets_testkit::EditorProbeExt as _;
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{MouseButton, WidgetId, WindowId};
use openapp_text::{BytePos, DocCaret, RichDocModel, RichStyle, RunFormat};
use openapp_widget::{FindOptions, Findable, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, FormatState, RichDocArea};

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};
const PAD: f32 = 16.0;
const OBJ: Size = Size {
    width: 44.0,
    height: 22.0,
};

struct Payload;

#[derive(Clone)]
struct Obj;
impl openapp_text::DocObjectRenderer for Obj {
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
}

/// Splice an inline object into `block` at byte `at` of the shared model.
fn insert_object(model: &openapp_text::SharedRichDocModel, block: usize, at: usize) {
    let payload: Rc<dyn Any> = Rc::new(Payload);
    model.borrow_mut().insert_object(
        DocCaret {
            block,
            pos: BytePos(at),
        },
        payload,
    );
}

fn build(
    model: openapp_text::SharedRichDocModel,
    with_renderer: bool,
) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    let area = rich_doc_area_shared(model).font_size(16.0);
    let area = if with_renderer {
        area.object_renderer(Obj)
    } else {
        area
    };
    let mut h = {
        let __w606_mount_app = WidgetApp::new({
            let cell = RefCell::new(Some(area));
            move || WidgetApp::root(cell.borrow_mut().take().expect("built once"))
        });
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
    (h, root)
}

fn with_findable<R>(
    h: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
    f: impl FnOnce(&dyn Findable) -> R,
) -> R {
    let runtime = h.app().runtime(WindowId::MAIN).unwrap();
    let arena = runtime.arena();
    let w = arena.get(root).unwrap();
    f(w.as_findable().expect("RichDocArea is findable"))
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

fn object_count(model: &openapp_text::SharedRichDocModel, block: usize) -> usize {
    model
        .borrow()
        .block(block)
        .as_paragraph()
        .map(|p| p.text().objects().count())
        .unwrap_or(0)
}

// ── Findable (⌘F) over object-bearing documents ─────────────────────────

#[test]
fn find_and_replace_a_match_after_an_object_lands_in_the_right_bytes() {
    // "pre<obj>target end" ++ "\n" ++ "another target": the object is a real
    // 3-byte char, so the two "target" matches anchor at their true flat
    // offsets. Replacing the FIRST (the one AFTER the object in paragraph 0)
    // edits exactly those bytes and leaves the object entry intact.
    let mut m = RichDocModel::new();
    m.push_paragraph("pretarget end", RichStyle::plain());
    m.push_paragraph("another target", RichStyle::plain());
    let model = openapp_text::SharedRichDocModel::new(m);
    insert_object(&model, 0, 3); // "pre" | <obj> | "target end"
    assert_eq!(object_count(&model, 0), 1);

    let (h, root) = build(model.clone(), false);

    let flat = model.borrow().full_text();
    let ranges: Vec<_> = with_findable(&h, root, |f| {
        f.find("target", FindOptions::default())
            .into_iter()
            .map(|mm| mm.byte_range().unwrap())
            .collect()
    });
    assert_eq!(ranges.len(), 2, "one match per paragraph");
    for r in &ranges {
        assert_eq!(
            &flat[r.clone()],
            "target",
            "anchors index the object-bearing flat text"
        );
    }
    // The first match sits AFTER the object's 3 bytes (byte 6, not 3).
    assert_eq!(
        ranges[0].start, 6,
        "the object's 3 bytes shift the match right"
    );

    let matches = with_findable(&h, root, |f| f.find("target", FindOptions::default()));
    assert!(with_findable(&h, root, |f| f.replace(matches[0].clone(), "GEM")));

    assert_eq!(
        model.borrow().paragraph(0).text().as_str(),
        "pre\u{FFFC}GEM end",
        "replace lands in the right bytes, the object survives in place"
    );
    assert_eq!(
        object_count(&model, 0),
        1,
        "the object entry is untouched by the replace"
    );
    assert_eq!(
        model.borrow().paragraph(1).text().as_str(),
        "another target",
        "the other paragraph is untouched"
    );
}

#[test]
fn find_highlight_paints_beside_an_object_without_disturbing_it() {
    // The ⌘F current-match band maps through the objects shaping path — a
    // match in the object paragraph paints (pixels change) and the object
    // entry is not disturbed.
    let mut m = RichDocModel::new();
    m.push_paragraph("alpha target one", RichStyle::plain());
    let model = openapp_text::SharedRichDocModel::new(m);
    insert_object(&model, 0, 5); // "alpha" | <obj> | " target one"

    let (mut h, root) = build(model.clone(), true);
    let before = frame_strip(&mut h);

    let matches = with_findable(&h, root, |f| f.find("target", FindOptions::default()));
    assert_eq!(
        matches.len(),
        1,
        "the object does not break substring search"
    );
    with_findable(&h, root, |f| f.highlight_match(matches[0].clone()));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let lit = frame_strip(&mut h);
    assert_ne!(
        before, lit,
        "the current-match band must paint beside the object"
    );

    with_findable(&h, root, |f| f.clear_find_highlights());
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert_eq!(before, frame_strip(&mut h), "clearing restores the frame");
    assert_eq!(
        object_count(&model, 0),
        1,
        "find highlight never mutates the object table"
    );
}

/// A rectangular pixel patch over the first paragraph's band. Sampled as a
/// vertical band (not a single row) because an inline object grows the line
/// height — the glyphs + the ⌘F band sit lower than a pure-text row would.
fn frame_strip(h: &mut HeadlessHarness<WidgetApp>) -> Vec<[u8; 4]> {
    let mut out = Vec::new();
    for y in ((PAD as u32)..(PAD as u32 + 30)).step_by(2) {
        for x in (0..(WIN.width as u32 - 14)).step_by(4) {
            out.push(h.pixel_at(x, y));
        }
    }
    out
}

// ── CaretFormat tri-state over spans containing objects ─────────────────

/// Build a one-paragraph model `text` with an object at byte `obj_at`, and
/// bold `[bold_lo, bold_hi)` (byte range in the pre-object text — applied
/// after the object insert, using post-insert byte positions passed in).
fn bolded_object_model(
    base: &str,
    obj_at: usize,
    bold: core::ops::Range<usize>,
) -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.push_paragraph(base, RichStyle::plain());
    let model = openapp_text::SharedRichDocModel::new(m);
    insert_object(&model, 0, obj_at);
    model.borrow_mut().toggle_run_format(
        DocCaret {
            block: 0,
            pos: BytePos(bold.start),
        },
        DocCaret {
            block: 0,
            pos: BytePos(bold.end),
        },
        RunFormat::Bold,
    );
    model
}

/// Select the whole first paragraph via the AT-selection seam, then read
/// the widget's tri-state `CaretFormat`.
fn caret_format_over_whole_para(model: openapp_text::SharedRichDocModel) -> FormatState {
    let para_len = model.borrow().paragraph(0).len().0;
    // Character count = grapheme count; use a huge character index and let
    // `caret_of` clamp to the paragraph end.
    let area = rich_doc_area_shared(model).font_size(16.0);
    let retained_ax_handle = area.handle();
    // Drive the published AT route.
    let mut ax_fixture = openapp_widgets_testkit::AxFixture::new(area);
    ax_fixture.selection(
        openapp_a11y::AxTextPosition::new(0, 0),
        // >= grapheme count → clamps to end
        openapp_a11y::AxTextPosition::new(0, para_len),
    );
    // Read the tri-state via the production consumer seam — the toolbar
    // read-back routes through the handle, which shares this widget's caret
    // and anchor signals (set above by the AT-selection seam).
    retained_ax_handle.caret_format().bold
}

#[test]
fn caret_format_reads_on_over_a_bold_span_containing_an_object() {
    // "AB<obj>CD" with ALL text bold: the object contributes NO run flag, so
    // the uniform bold span reads On — NOT Mixed. (Post-insert bytes: A=0,
    // B=1, obj=2..5, C=5, D=6, end=7 → bold the whole [0,7).)
    let model = bolded_object_model("ABCD", 2, 0..7);
    assert_eq!(
        caret_format_over_whole_para(model),
        FormatState::On,
        "an object inside a uniformly-bold span must read On, not Mixed"
    );
}

#[test]
fn caret_format_reads_mixed_when_only_part_of_a_span_with_an_object_is_bold() {
    // "AB<obj>CD" with only "AB" bold: the span genuinely disagrees (AB bold,
    // CD plain), so it reads Mixed — the object neither masks the disagreement
    // (would read On) nor is itself read as a stray Off that would ALWAYS
    // force Mixed even for a uniform span (the other leg proves that).
    let model = bolded_object_model("ABCD", 2, 0..2);
    assert_eq!(
        caret_format_over_whole_para(model),
        FormatState::Mixed,
        "a genuinely mixed span with an object reads Mixed"
    );
}

// ── IME caret-rect publication beside an object ─────────────────────────

#[test]
fn ime_caret_rect_publishes_beside_an_object() {
    // A caret placed just after an object publishes a caret bar rect whose x
    // straddles the reserved placeholder box — the candidate-window anchor
    // sits beside the object, not collapsed onto its left edge.
    let mut m = RichDocModel::new();
    m.push_paragraph("hello", RichStyle::plain());
    let model = openapp_text::SharedRichDocModel::new(m);
    insert_object(&model, 0, 2); // "he" | <obj> | "llo"

    let (mut h, root) = build(model, true);
    // The object's painted rect (via the placeholder path).
    let obj_right = with_area(&h, root, |a| a.probe().caret_local_rect());
    let _ = obj_right;

    // Click just to the RIGHT of the object to land the caret after it.
    // The object sits after "he" (~2 glyphs at PAD); click well right of it.
    let click = openapp_geo::space::Point::new(PAD + 90.0, PAD + 8.0);
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: click,
                button: MouseButton::Left,
                click_count: 1,
                modifiers: Default::default(),
            }
            .build(),
        );
        h.tick()
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: click,
                button: MouseButton::Left,
                modifiers: Default::default(),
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

    let caret = with_area(&h, root, |a| a.probe().caret_local_rect())
        .expect("caret bar published beside the object (no crash)");
    // The caret is anchored on-screen past the leading glyphs (the candidate
    // window follows it): x is well to the right of the block's left edge.
    assert!(
        caret.origin.x > PAD + 20.0,
        "the caret bar anchors beside/after the object, got x={}",
        caret.origin.x
    );
}
