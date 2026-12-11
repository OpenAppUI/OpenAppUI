//! **Card R2.** Style context for [`DocObjectRenderer::measure`] — Option 3:
//! an inline object is styled like the `U+FFFC` character it IS.
//!
//! The style handed to a measure hook is the fully resolved EFFECTIVE style of
//! the object's OWN character range: the block style (widget base + the
//! paragraph's font-size/align overrides) with the object's own run-range
//! [`ResolvedRunStyle`] overrides folded on top — the exact D9 fold every text
//! run gets. NOT the block style alone, NOT a neighbour run's style.
//!
//! Every witness is band-aid-immune (AP#15): the observable is the `font_size`
//! the REAL app renderer receives on its `measure` call (a recording probe),
//! plus the invocation counter that pins cache discipline. Each names the
//! production revert that re-REDs it (AP#18).
//!
//! - `run_font_size_override_flows_into_ctx_style` (a): a run font-size override
//!   over the object's own U+FFFC range re-measures with the run size.
//! - `paragraph_font_size_override_re_measures_object` (b): a paragraph-level
//!   font-size override re-measures the object with the new size.
//! - `unchanged_relayout_measures_each_object_once` (c): relayouting an
//!   unchanged document twice measures each object exactly once.
//! - `base_style_change_re_measures_object` (d): a widget base-style change
//!   re-measures the object under the new base.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::Size;
use openapp_paint::Color;
use openapp_text::{
    BytePos, DocCaret, DocLayoutIndex, DocObjectRenderer, ObjectMeasureCtx, RichDocModel,
    RichStyle, TextStyle,
};

fn base() -> TextStyle {
    TextStyle::plain(14.0, Color::rgb(0, 0, 0))
}

/// A recording [`DocObjectRenderer`]: on every real `measure` call it pushes the
/// received `ctx.style.font_size` and bumps an invocation counter (a cache HIT
/// never calls it). Paint is a no-op — the witnesses drive only layout.
struct StyleProbe {
    calls: Rc<Cell<u32>>,
    sizes: Rc<RefCell<Vec<f32>>>,
}

impl DocObjectRenderer for StyleProbe {
    fn measure(&self, _payload: &dyn Any, ctx: &ObjectMeasureCtx) -> Size {
        self.calls.set(self.calls.get() + 1);
        self.sizes.borrow_mut().push(ctx.style.font_size);
        Size {
            width: 20.0,
            height: 16.0,
        }
    }

    fn paint(
        &self,
        _payload: &dyn Any,
        _ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
    }
}

/// `(probe renderer, measure-call counter, seen font sizes)`.
type ProbeParts = (StyleProbe, Rc<Cell<u32>>, Rc<RefCell<Vec<f32>>>);

fn probe() -> ProbeParts {
    let calls = Rc::new(Cell::new(0u32));
    let sizes = Rc::new(RefCell::new(Vec::new()));
    (
        StyleProbe {
            calls: calls.clone(),
            sizes: sizes.clone(),
        },
        calls,
        sizes,
    )
}

/// A single-paragraph model `"A\u{FFFC}B"` — one inline object at byte 1.
fn model_with_object() -> RichDocModel {
    let mut m = RichDocModel::new();
    m.push_paragraph("AB", RichStyle::plain());
    m.insert_object(
        DocCaret {
            block: 0,
            pos: BytePos(1),
        },
        Rc::new(()) as Rc<dyn Any>,
    );
    m
}

/// (a) AP#18: revert the run-range resolution (make `effective_object_style`
/// return `base` unconditionally) and the object measures at the 14px base
/// instead of the 40px run it lives in — the assertion REDs.
///
/// The object's OWN character carries the run style it INHERITED at insertion
/// (the left-bias boundary style — object bytes are immutable to `set_run_*`).
/// So a 40px run is established first, THEN the object is inserted into it,
/// giving the object char a 40px run style. Measuring it must see 40, not the
/// 14px widget base (Option 3 vs block-style-only).
#[test]
fn run_font_size_override_flows_into_ctx_style() {
    let mut m = RichDocModel::new();
    m.push_paragraph("AB", RichStyle::plain());
    // Make "A" a 40px run, so an object inserted right after it inherits 40px.
    m.set_run_font_size(
        DocCaret {
            block: 0,
            pos: BytePos(0),
        },
        DocCaret {
            block: 0,
            pos: BytePos(1),
        },
        Some(40.0),
    );
    m.insert_object(
        DocCaret {
            block: 0,
            pos: BytePos(1),
        },
        Rc::new(()) as Rc<dyn Any>,
    );

    let mut idx = DocLayoutIndex::new();
    let (p, _calls, sizes) = probe();
    idx.relayout_with_renderers(&m, &base(), 400.0, None, Some(&p));

    assert_eq!(sizes.borrow().len(), 1, "the object is measured once");
    let got = sizes.borrow()[0];
    assert!(
        (got - 40.0).abs() < 0.01,
        "the object's own (inherited) run font-size must flow into ctx.style.font_size — \
         the object is styled like its character (40px), not the widget base (14px); got {got}"
    );
}

/// (b) AP#18: same revert as (a) — a paragraph-level size override bumps the
/// PARAGRAPH version (not the object's), so without `style_hash` in the key the
/// object cache HITS and the re-measure never runs; the last size stays at 14.
#[test]
fn paragraph_font_size_override_re_measures_object() {
    let mut m = model_with_object();
    let mut idx = DocLayoutIndex::new();
    let (p, _calls, sizes) = probe();

    idx.relayout_with_renderers(&m, &base(), 400.0, None, Some(&p));
    assert!((sizes.borrow()[0] - 14.0).abs() < 0.01);

    // Paragraph-level override (props.font_size) → block style size 30.
    m.set_font_size(
        DocCaret {
            block: 0,
            pos: BytePos(0),
        },
        DocCaret {
            block: 0,
            pos: BytePos(3),
        },
        Some(30.0),
    );
    idx.relayout_with_renderers(&m, &base(), 400.0, None, Some(&p));

    let last = *sizes.borrow().last().unwrap();
    assert!(
        (last - 30.0).abs() < 0.01,
        "a paragraph font-size override must re-measure the object at the new size (got {last})"
    );
}

/// (c) Cache discipline: relayouting an unchanged document twice measures the
/// object exactly ONCE (the second relayout reuses the shaped block / hits the
/// object cache). AP#18: a key that ignores version/width/style would still
/// pass here — this pins the "no spurious re-measure" half.
#[test]
fn unchanged_relayout_measures_each_object_once() {
    let m = model_with_object();
    let mut idx = DocLayoutIndex::new();
    let (p, calls, _sizes) = probe();

    idx.relayout_with_renderers(&m, &base(), 400.0, None, Some(&p));
    assert_eq!(calls.get(), 1, "first layout measures the object once");
    idx.relayout_with_renderers(&m, &base(), 400.0, None, Some(&p));
    assert_eq!(
        calls.get(),
        1,
        "an unchanged relayout must NOT re-measure the object"
    );
}

/// (d) AP#18: drop `style_hash` from the cache key — a base-size change bumps
/// the generation (clears entries) but NOT the object version/width, so the
/// object cache HITS and the re-measure returns the stale 14px style; the last
/// recorded size stays 14 instead of 22.
#[test]
fn base_style_change_re_measures_object() {
    let m = model_with_object();
    let mut idx = DocLayoutIndex::new();
    let (p, _calls, sizes) = probe();

    idx.relayout_with_renderers(&m, &base(), 400.0, None, Some(&p));
    assert!((sizes.borrow()[0] - 14.0).abs() < 0.01);

    let mut bigger = base();
    bigger.font_size = 22.0;
    idx.relayout_with_renderers(&m, &bigger, 400.0, None, Some(&p));

    let last = *sizes.borrow().last().unwrap();
    assert!(
        (last - 22.0).abs() < 0.01,
        "a widget base-size change must re-measure the object under the new base (got {last})"
    );
}
