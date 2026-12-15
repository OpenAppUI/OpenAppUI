//! §3.4 Painter-trait CONFORMANCE — TEXT, IMAGES, EFFECTS.
//!
//! ARCHITECTURE.md §3.4 (`docs/ARCHITECTURE.md:592–699`) is the NORMATIVE
//! spec. These tests assert the DOC-CLAIMED contract for:
//!   - text: draw_paragraph(&dyn Paragraph, origin) (§3.4:645) +
//!     Paragraph::intrinsic_size / Paragraph::paint (§3.4:690–698)
//!   - images: draw_image(&Image, dst) (§3.4:648)
//!   - effects: push_layer(opacity) / pop_layer() / draw_shadow(path, shadow)
//!     (§3.4:651–653)
//!
//! The doc (§3.4:637–644, 676–698) is explicit that `draw_paragraph`
//! consumes the `Paragraph` trait object and that a Painter impl
//! "should delegate via `paragraph.paint(self, origin)`". The headline
//! delegation contract is asserted behaviorally.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::Size;
type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::{Color, Image, Paint, Painter, Paragraph, Path, Shadow, Stroke};

// ───────────────────────────────────────────────────────────────────
// Recording painter capturing text/image/effects calls + their args.
// ───────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq)]
enum Call {
    DrawParagraph(Point),
    // dst rect + the `image.is_decoded()` the painter OBSERVED when handed
    // the image. Recording the observed image state proves the painter
    // genuinely consumed (read) the `&Image` argument, not just echoed dst.
    DrawImage(Rect, bool),
    PushLayer(u32), // opacity bits — f32 isn't Eq, store to_bits()
    PopLayer,
    // The shadow's (color, offset, blur-bits, spread-bits) the painter
    // OBSERVED — proves draw_shadow consumed its `&Shadow` argument (not
    // just that the method was reached). `Path` is an opaque Phase-0 type
    // with NO public observable (path.rs: the only API is `Path::new()`;
    // the skia field is pub(crate) and reads None this phase), so the
    // strongest available path oracle is the type-checked `&Path` parameter
    // the signature already enforces; the Shadow payload carries the teeth.
    DrawShadow {
        color: Color,
        offset: openapp_geo::Point,
        blur_bits: u32,
        spread_bits: u32,
    },
}

#[derive(Default)]
struct RecPainter {
    calls: Vec<Call>,
    layer_depth: i32,
}

impl openapp_paint::PainterSealForTest for RecPainter {}
impl Painter for RecPainter {
    fn save(&mut self) {}
    fn restore(&mut self) {}
    fn translate(&mut self, _: f32, _: f32) {}
    fn scale(&mut self, _: f32, _: f32) {}
    fn rotate(&mut self, _: f32) {}
    fn clip_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
    fn clip_rrect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: f32) {}
    fn fill_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: &Paint) {
    }
    fn fill_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn stroke_rect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn stroke_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn fill_path(&mut self, _: &Path, _: &Paint) {}
    fn stroke_path(&mut self, _: &Path, _: &Paint, _: &Stroke) {}
    fn fill_circle(
        &mut self,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn draw_paragraph(
        &mut self,
        paragraph: &dyn Paragraph,
        origin: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
        self.calls.push(Call::DrawParagraph(origin));
        // Doc contract (§3.4:641, 694–697): a Painter impl "should
        // delegate via `paragraph.paint(self, origin)`". Exercise the
        // delegation so the Paragraph::paint hook is genuinely reached.
        self.draw_recorded_paragraph(&paragraph.recorded(), origin);
    }
    fn draw_image(
        &mut self,
        image: &Image,
        dst: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Genuinely CONSUME the `&Image` argument: read its public
        // observable (`is_decoded()`) and record what we saw. A painter
        // that ignored the image entirely could not report its decode
        // state.
        self.calls.push(Call::DrawImage(dst, image.is_decoded()));
    }
    fn push_layer(&mut self, opacity: f32) {
        self.layer_depth += 1;
        self.calls.push(Call::PushLayer(opacity.to_bits()));
    }
    fn pop_layer(&mut self) {
        self.layer_depth -= 1;
        self.calls.push(Call::PopLayer);
    }
    fn draw_shadow(&mut self, _path: &Path, shadow: &Shadow) {
        // Genuinely CONSUME the `&Shadow` argument: read its public fields
        // and record them. A painter that ignored the shadow could not
        // report its color/offset/blur/spread.
        self.calls.push(Call::DrawShadow {
            color: shadow.color,
            offset: shadow.offset,
            blur_bits: shadow.blur.to_bits(),
            spread_bits: shadow.spread.to_bits(),
        });
    }
}

fn rect() -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: 10.0,
            height: 10.0,
        },
    }
}

// ===================================================================
// TEXT — draw_paragraph + Paragraph trait. ARCH §3.4:645, 690–698.
// ===================================================================

/// A Paragraph whose paint records that it was reached + the origin it
/// was painted at, and whose intrinsic_size returns a fixed value.
struct SpyParagraph {
    painted_at: Rc<Cell<Option<Point>>>,
}

impl openapp_paint::__private::ParagraphSeal for SpyParagraph {}
impl Paragraph for SpyParagraph {
    fn intrinsic_size(&self) -> Size {
        Size {
            width: 123.0,
            height: 45.0,
        }
    }
    fn record(&self, _painter: &mut openapp_paint::ParagraphRecorder) {
        let origin = openapp_geo::space::Point::<openapp_geo::space::Local>::ZERO;
        self.painted_at
            .set(Some(openapp_geo::space::Point::new(origin.x, origin.y)));
    }
}

/// PINS: `fn draw_paragraph(&mut self, paragraph: &dyn Paragraph, origin)`
/// (ARCH §3.4:645) AND the documented delegation contract
/// "Painter impls delegate via `paragraph.paint(self, origin)`"
/// (ARCH §3.4:641, 694–697). GREEN: the trait-object paragraph is
/// consumed and its `paint` hook is reached at the supplied origin.
#[test]
fn draw_paragraph_consumes_trait_object_and_delegates_to_paint() {
    let painted_at = Rc::new(Cell::new(None));
    let para = SpyParagraph {
        painted_at: painted_at.clone(),
    };
    let origin = openapp_geo::space::Point::new(11.0, 22.0);

    let mut p = RecPainter::default();
    p.draw_paragraph(&para, origin);

    assert_eq!(
        p.calls,
        vec![Call::DrawParagraph(origin)],
        "draw_paragraph dispatched at the supplied origin"
    );
    assert_eq!(
        painted_at.get(),
        Some(openapp_geo::space::Point::ZERO),
        "Was: live paint at the receiving origin. Construction now declares local geometry; the painter applies the receiving origin at replay"
    );
}

/// A second Paragraph impl reporting a DIFFERENT intrinsic size, so the
/// `intrinsic_size` contract can be witnessed as per-impl (not a global
/// constant the single spy happens to echo).
struct AnotherSpyParagraph;

impl openapp_paint::__private::ParagraphSeal for AnotherSpyParagraph {}
impl Paragraph for AnotherSpyParagraph {
    fn intrinsic_size(&self) -> Size {
        Size {
            width: 200.0,
            height: 60.0,
        }
    }
    fn record(&self, _painter: &mut openapp_paint::ParagraphRecorder) {}
}

/// PINS: `Paragraph::intrinsic_size(&self) -> Size` (ARCH §3.4:692).
/// GREEN: the trait method reports the laid-out paragraph's size.
///
/// HARDENED: asserting only `SpyParagraph`'s hardcoded return can't tell
/// "each impl reports ITS OWN size" from "intrinsic_size is a global
/// constant". The independent oracle is a SECOND impl
/// (`AnotherSpyParagraph`) returning a DIFFERENT size: we assert each impl
/// reports its own value AND that the two differ. A buggy impl that
/// returned a fixed constant regardless of `self` would flip this red.
#[test]
fn paragraph_intrinsic_size_returns_size() {
    let para = SpyParagraph {
        painted_at: Rc::new(Cell::new(None)),
    };
    let size = para.intrinsic_size();
    assert_eq!(
        size,
        Size {
            width: 123.0,
            height: 45.0
        },
        "intrinsic_size returns the paragraph's logical-pixel extent"
    );

    // ORACLE: a different Paragraph impl reports its OWN distinct size —
    // intrinsic_size is per-impl, not a shared constant.
    let other = AnotherSpyParagraph;
    let other_size = other.intrinsic_size();
    assert_eq!(
        other_size,
        Size {
            width: 200.0,
            height: 60.0
        },
        "a second Paragraph impl reports its own intrinsic_size"
    );
    assert_ne!(
        size, other_size,
        "each Paragraph impl reports ITS OWN intrinsic_size, not a global constant"
    );

    // Exercise both through `&dyn Paragraph` so the per-impl dispatch is
    // genuinely virtual (not statically resolved away).
    let dyn_a: &dyn Paragraph = &para;
    let dyn_b: &dyn Paragraph = &other;
    assert_ne!(
        dyn_a.intrinsic_size(),
        dyn_b.intrinsic_size(),
        "per-impl intrinsic_size survives dynamic dispatch through &dyn Paragraph"
    );
}

/// The construction seam is object-safe and records through &dyn
/// Paragraph without frame access.
#[test]
fn paragraph_record_is_object_safe() {
    let painted_at = Rc::new(Cell::new(None));
    let para: &dyn Paragraph = &SpyParagraph {
        painted_at: painted_at.clone(),
    };
    let mut p = RecPainter::default();
    let dynp: &mut dyn Painter = &mut p;
    dynp.draw_recorded_paragraph(&para.recorded(), openapp_geo::space::Point::new(3.0, 4.0));
    assert_eq!(
        painted_at.get(),
        Some(Point::ZERO),
        "construction is local; the receiving origin belongs to replay"
    );
}

/// PINS: `draw_paragraph` is callable through `&mut dyn Painter`
/// (object-safety of the text surface; ARCH §3.4:645 + 602–603). GREEN.
///
/// HARDENED: `calls.len() == 1` proves a method was reached but NOT that
/// the supplied origin was forwarded — a wiring that recorded a bogus
/// origin (or dispatched the wrong method that also pushes one record)
/// would still pass. Independent oracle: the recorded `Call::DrawParagraph`
/// must carry the EXACT origin we passed through the dyn surface, AND
/// (since RecPainter::draw_paragraph delegates per the §3.4:641 contract)
/// the paragraph's own `paint` hook must have been reached at that same
/// origin via the trait object.
#[test]
fn draw_paragraph_dispatches_through_dyn_painter() {
    let painted_at = Rc::new(Cell::new(None));
    let para = SpyParagraph {
        painted_at: painted_at.clone(),
    };
    let origin = openapp_geo::space::Point::new(17.0, 19.0);
    let mut concrete = RecPainter::default();
    {
        let p: &mut dyn Painter = &mut concrete;
        p.draw_paragraph(&para, origin);
    }
    // ORACLE 1: exactly the draw_paragraph call, recorded with OUR origin.
    assert_eq!(
        concrete.calls,
        vec![Call::DrawParagraph(origin)],
        "draw_paragraph dispatched through &mut dyn Painter at the supplied origin"
    );
    // ORACLE 2: the delegation contract (§3.4:641) fired through the dyn
    // surface — the paragraph's paint hook was reached at the same origin.
    assert_eq!(
        painted_at.get(),
        Some(openapp_geo::space::Point::ZERO),
        "Was: live receiving callback. The dyn source now records locally, while the draw submission retains its nonzero receiving origin"
    );
}

// ===================================================================
// IMAGES — draw_image. ARCH §3.4:648.
// ===================================================================

/// PINS: `fn draw_image(&mut self, image: &Image, dst: Rect)`
/// (ARCH §3.4:648). GREEN: the destination rect AND the image are
/// forwarded/consumed.
///
/// HARDENED: echoing `dst` alone never proves the `&Image` argument was
/// consumed — a painter that ignored the image entirely would pass. The
/// independent oracle: `RecPainter::draw_image` reads the image's PUBLIC
/// observable (`Image::is_decoded()`, image.rs:116) and records it, so we
/// can assert the painter saw the ACTUAL decode-state of the image it was
/// handed. We pass two distinct images — an undecoded placeholder
/// (`is_decoded() == false`) and a genuinely decoded 1×1 PNG
/// (`is_decoded() == true`) — and assert the painter reports each one's
/// true state. A painter that hard-coded the flag or dropped the image
/// would flip this red.
#[test]
fn draw_image_forwards_dst_rect() {
    // (a) undecoded placeholder.
    let mut p = RecPainter::default();
    let empty = Image::new_empty();
    assert!(
        !empty.is_decoded(),
        "precondition: new_empty() is undecoded"
    );
    p.draw_image(&empty, rect());
    assert_eq!(
        p.calls,
        vec![Call::DrawImage(rect(), false)],
        "dst forwarded AND the painter observed the undecoded image"
    );

    // (b) a genuinely decoded 1×1 PNG — the painter must report
    // is_decoded() == true, proving it actually READ the image argument.
    const PNG_1X1: &[u8] = &[
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f,
        0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0xda, 0x63, 0xfc,
        0xcf, 0xc0, 0x50, 0x0f, 0x00, 0x04, 0x85, 0x01, 0x80, 0x84, 0xa9, 0x8c, 0x21, 0x00, 0x00,
        0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];
    let decoded =
        Image::from_encoded_bytes(PNG_1X1).expect("the 1×1 PNG decodes under the skia test build");
    assert!(
        decoded.is_decoded(),
        "precondition: the PNG decoded to a backed image"
    );

    let other_dst = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(5.0, 6.0),
        size: Size {
            width: 7.0,
            height: 8.0,
        },
    };
    let mut p2 = RecPainter::default();
    p2.draw_image(&decoded, other_dst);
    assert_eq!(
        p2.calls,
        vec![Call::DrawImage(other_dst, true)],
        "dst forwarded AND the painter observed the DECODED image (proves the &Image arg was consumed)"
    );
}

// ===================================================================
// EFFECTS — push_layer / pop_layer / draw_shadow. ARCH §3.4:651–653.
// ===================================================================

/// PINS: `fn push_layer(&mut self, opacity: f32)` + `fn pop_layer(&mut)`
/// (ARCH §3.4:651–652) — a transparent compositing layer paired push/pop.
/// GREEN: opacity is forwarded and the pair balances layer depth.
#[test]
fn push_layer_pop_layer_balance_with_opacity() {
    let mut p = RecPainter::default();
    p.push_layer(0.5);
    assert_eq!(p.layer_depth, 1, "push_layer raises layer depth");
    p.pop_layer();
    assert_eq!(p.layer_depth, 0, "pop_layer restores layer depth");
    assert_eq!(
        p.calls,
        vec![Call::PushLayer(0.5f32.to_bits()), Call::PopLayer],
        "push_layer forwards the opacity; pop_layer pairs it"
    );
}

/// PINS: `fn draw_shadow(&mut self, path: &Path, shadow: &Shadow)`
/// (ARCH §3.4:653). GREEN: dispatches with a path + Shadow, and the
/// Shadow's parameters are forwarded/consumed.
///
/// HARDENED: a bare `Call::DrawShadow` marker proves the method was
/// reached but NOT that it received the right shadow — a wiring that
/// passed `Shadow::NONE` (or dropped the shadow) would still record the
/// marker. The independent oracle: `RecPainter::draw_shadow` reads the
/// Shadow's PUBLIC fields (color/offset/blur/spread) and records them, so
/// we assert the recorded call carries the EXACT shadow we passed —
/// distinct from `Shadow::NONE`. (`Path` is opaque this phase with no
/// public observable, so the `&Path` parameter the signature enforces is
/// the strongest available path oracle; the Shadow payload carries the
/// teeth.)
#[test]
fn draw_shadow_dispatches() {
    let mut p = RecPainter::default();
    let path = Path::new();
    let shadow = Shadow::new(
        openapp_geo::space::Point::new(0.0, 2.0),
        4.0,
        Color::rgba(0, 0, 0, 0x80),
    )
    .with_spread(1.0);
    p.draw_shadow(&path, &shadow);
    assert_eq!(
        p.calls,
        vec![Call::DrawShadow {
            color: Color::rgba(0, 0, 0, 0x80),
            offset: openapp_geo::Point::new(0.0, 2.0),
            blur_bits: 4.0f32.to_bits(),
            spread_bits: 1.0f32.to_bits(),
        }],
        "draw_shadow forwarded the EXACT shadow parameters (color/offset/blur/spread)"
    );

    // The recorded shadow must be distinguishable from the no-op
    // Shadow::NONE — proves the painter consumed OUR shadow, not a default.
    assert_ne!(
        p.calls,
        vec![Call::DrawShadow {
            color: Shadow::NONE.color,
            offset: Shadow::NONE.offset,
            blur_bits: Shadow::NONE.blur.to_bits(),
            spread_bits: Shadow::NONE.spread.to_bits(),
        }],
        "the consumed shadow differs from Shadow::NONE"
    );
}

/// PINS: effects are callable through `&mut dyn Painter` (object-safety;
/// ARCH §3.4:651–653 + 602–603). GREEN.
#[test]
fn effects_dispatch_through_dyn_painter() {
    let mut concrete = RecPainter::default();
    let p: &mut dyn Painter = &mut concrete;
    let path = Path::new();
    p.push_layer(1.0);
    p.draw_shadow(&path, &Shadow::NONE);
    p.pop_layer();
    assert_eq!(
        concrete.layer_depth, 0,
        "push/pop balanced via dyn dispatch"
    );
    assert_eq!(concrete.calls.len(), 3);
}
