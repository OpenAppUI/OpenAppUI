//! **Card R6** — typed embed-renderer registry: an app registers MULTIPLE
//! [`DocEmbedRenderer`]s keyed by the CONCRETE payload type, plus one
//! untyped FALLBACK slot. Dispatch is by the block payload's
//! `(&dyn Any).type_id()`: the typed renderer wins, else the fallback,
//! else the no-renderer path (`EMBED_FALLBACK_HEIGHT`, not resizable,
//! events ignored, no accepted resize).
//!
//! These witnesses pin the registry's OBSERVABLE routing at the public
//! openapp-text seam — the `EmbedRendererRegistry` type + its
//! `DocEmbedRenderer` impl driving `DocLayoutIndex::relayout_with_embeds`:
//!
//! - (a) two payload kinds, each with its own registered renderer →
//!   each embed row MEASURES via ITS renderer (distinct heights assert
//!   the TypeId routing); `resize` routes to the owning renderer only.
//! - (b) an unknown third payload type → row height `EMBED_FALLBACK_HEIGHT`,
//!   `resolve` is `None`, `resizable` is `false`, `resize` is `None` —
//!   byte-for-byte the no-renderer path.
//! - (c) the fallback slot: `set_fallback` + typed registrations → an
//!   unregistered type hits the fallback while registered types still hit
//!   their typed renderer.
//! - (d) same-type re-registration is LAST-WINS.
//!
//! Run (single named target — never a whole-crate sweep):
//! ```text
//! cargo nextest run -p openapp-text --test behav_r6_embed_renderer_registry
//! ```

#![forbid(unsafe_code)]

use std::any::Any;
use std::cell::RefCell;
use std::marker::PhantomData;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_paint::Color;
use openapp_text::{
    BytePos, DocCaret, DocEmbedRenderer, DocLayoutIndex, EmbedRendererRegistry, RichDocModel,
    RichStyle, TextStyle, TypedDocEmbedRenderer, EMBED_FALLBACK_HEIGHT,
};

// ── distinct payload types ──────────────────────────────────────────
struct ImgPayload;
struct EqPayload;
struct MysteryPayload;

// ── recording renderer ──────────────────────────────────────────────
/// A `TypedDocEmbedRenderer<P>` that reports a fixed row height and records
/// which methods it was routed (tagged), so a test can assert dispatch
/// went to the OWNING renderer and no other.
///
/// It carries its payload type as a parameter — the registration key and
/// the type this renderer speaks are the same `P`, which is what
/// `insert::<P>` now requires. `P` is inferred from the `insert::<P>` call,
/// so the constructor stays turbofish-free at the call sites below.
struct Rec<P> {
    tag: &'static str,
    height: f32,
    resizable: bool,
    log: Rc<RefCell<Vec<String>>>,
    _payload: PhantomData<fn(&P)>,
}

impl<P> Rec<P> {
    fn new(
        tag: &'static str,
        height: f32,
        resizable: bool,
        log: &Rc<RefCell<Vec<String>>>,
    ) -> Self {
        Self {
            tag,
            height,
            resizable,
            log: Rc::clone(log),
            _payload: PhantomData,
        }
    }
}

impl<P: 'static> TypedDocEmbedRenderer<P> for Rec<P> {
    fn measure(&self, _payload: &P, _wrap_width: f32) -> f32 {
        self.log.borrow_mut().push(format!("measure:{}", self.tag));
        self.height
    }
    fn paint(
        &self,
        _payload: &P,
        _ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
        self.log.borrow_mut().push(format!("paint:{}", self.tag));
    }
    fn offers_resize_handles(&self, _payload: &P) -> bool {
        self.resizable
    }
    fn resize(&self, _payload: &P, requested: Size, _wrap_width: f32) -> Option<Size> {
        self.log.borrow_mut().push(format!("resize:{}", self.tag));
        Some(requested)
    }
}

/// The FALLBACK slot's renderer — untyped by nature (it catches payloads of
/// every unregistered type), so it implements the object-safe
/// `DocEmbedRenderer` and takes `&dyn Any`. Same tagged recording.
struct FallbackRec {
    tag: &'static str,
    height: f32,
    log: Rc<RefCell<Vec<String>>>,
}

impl FallbackRec {
    fn new(tag: &'static str, height: f32, log: &Rc<RefCell<Vec<String>>>) -> Self {
        Self {
            tag,
            height,
            log: Rc::clone(log),
        }
    }
}

impl DocEmbedRenderer for FallbackRec {
    fn measure(&self, _payload: &dyn Any, _wrap_width: f32) -> f32 {
        self.log.borrow_mut().push(format!("measure:{}", self.tag));
        self.height
    }
    fn paint(
        &self,
        _payload: &dyn Any,
        _ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
        self.log.borrow_mut().push(format!("paint:{}", self.tag));
    }
    fn offers_resize_handles(&self, _payload: &dyn Any) -> bool {
        true
    }
    fn resize(&self, _payload: &dyn Any, requested: Size, _wrap_width: f32) -> Option<Size> {
        self.log.borrow_mut().push(format!("resize:{}", self.tag));
        Some(requested)
    }
}

fn base() -> TextStyle {
    TextStyle::plain(14.0, Color::rgb(0, 0, 0))
}

/// `[para "p", embed A (img), para "", embed B (eq), para "", embed C
/// (mystery), para ""]` — the embeds land at block indices 1, 3, 5.
fn doc_three_embeds() -> RichDocModel {
    let mut m = RichDocModel::new();
    m.push_paragraph("p", RichStyle::plain());
    let c = m.insert_embed_after(
        DocCaret {
            block: 0,
            pos: BytePos(0),
        },
        Rc::new(ImgPayload) as Rc<dyn Any>,
    );
    let c = m.insert_embed_after(c, Rc::new(EqPayload) as Rc<dyn Any>);
    m.insert_embed_after(c, Rc::new(MysteryPayload) as Rc<dyn Any>);
    m
}

const IMG_H: f32 = 50.0;
const EQ_H: f32 = 80.0;

// ── (a) two payload kinds route to their own renderers by TypeId ─────

#[test]
fn typed_registry_routes_each_payload_to_its_renderer() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut reg = EmbedRendererRegistry::new();
    reg.insert::<ImgPayload>(Rec::new("img", IMG_H, true, &log));
    reg.insert::<EqPayload>(Rec::new("eq", EQ_H, true, &log));

    let m = doc_three_embeds();
    let mut idx = DocLayoutIndex::new();
    idx.relayout_with_embeds(&m, &base(), 400.0, reg.seam());

    // Distinct heights ⇒ the Img row measured via the img renderer and
    // the Eq row via the eq renderer — TypeId dispatch, not a single slot.
    assert_eq!(
        idx.entries()[1].height,
        IMG_H,
        "img embed measures via img renderer"
    );
    assert_eq!(
        idx.entries()[3].height,
        EQ_H,
        "eq embed measures via eq renderer"
    );
}

#[test]
fn resize_routes_to_the_owning_renderer_only() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut reg = EmbedRendererRegistry::new();
    reg.insert::<ImgPayload>(Rec::new("img", IMG_H, true, &log));
    reg.insert::<EqPayload>(Rec::new("eq", EQ_H, true, &log));

    let req = Size {
        width: 100.0,
        height: 60.0,
    };
    // Resizing an Img payload consults the img renderer and no other.
    let accepted = reg.resize(&ImgPayload as &dyn Any, req, 400.0);
    assert_eq!(
        accepted,
        Some(req),
        "img resize accepted by the img renderer"
    );
    assert_eq!(
        *log.borrow(),
        vec!["resize:img".to_string()],
        "ONLY the img renderer's resize ran"
    );
}

// ── (b) unknown payload type = the no-renderer path, exactly ─────────

#[test]
fn unknown_payload_behaves_like_no_renderer() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut reg = EmbedRendererRegistry::new();
    reg.insert::<ImgPayload>(Rec::new("img", IMG_H, true, &log));
    reg.insert::<EqPayload>(Rec::new("eq", EQ_H, true, &log));

    // resolve is None for a type with no typed renderer + no fallback.
    assert!(
        reg.resolve(&MysteryPayload as &dyn Any).is_none(),
        "unregistered type resolves to nothing"
    );
    // The registry's own DocEmbedRenderer impl mirrors the no-renderer
    // path for the unknown type: fallback height, not resizable, no resize.
    assert_eq!(
        reg.measure(&MysteryPayload as &dyn Any, 400.0),
        EMBED_FALLBACK_HEIGHT,
        "unknown measure = EMBED_FALLBACK_HEIGHT"
    );
    assert!(
        !reg.offers_resize_handles(&MysteryPayload as &dyn Any),
        "unknown is not resizable"
    );
    assert_eq!(
        reg.resize(
            &MysteryPayload as &dyn Any,
            Size {
                width: 10.0,
                height: 10.0
            },
            400.0
        ),
        None,
        "unknown resize refuses"
    );

    // End-to-end through relayout: the unknown embed's row is the
    // fallback height, same as an embed with no renderer at all.
    let m = doc_three_embeds();
    let mut idx = DocLayoutIndex::new();
    idx.relayout_with_embeds(&m, &base(), 400.0, reg.seam());
    assert_eq!(
        idx.entries()[5].height,
        EMBED_FALLBACK_HEIGHT,
        "unknown embed row = EMBED_FALLBACK_HEIGHT"
    );

    // Parity anchor: the SAME model with NO renderer installed lays the
    // unknown row out at the same height.
    let mut bare = DocLayoutIndex::new();
    bare.relayout_with_embeds(&m, &base(), 400.0, None);
    assert_eq!(
        idx.entries()[5].height,
        bare.entries()[5].height,
        "registry-with-unknown row height == no-renderer row height"
    );
}

// ── (c) the untyped fallback slot ───────────────────────────────────

#[test]
fn fallback_slot_catches_unregistered_types() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut reg = EmbedRendererRegistry::new();
    reg.insert::<ImgPayload>(Rec::new("img", IMG_H, true, &log));
    // Fallback measures a distinct height so routing is observable.
    const FB_H: f32 = 99.0;
    reg.set_fallback(FallbackRec::new("fb", FB_H, &log));

    // The unregistered Mystery type now resolves to the fallback...
    assert!(
        reg.resolve(&MysteryPayload as &dyn Any).is_some(),
        "fallback catches the unregistered type"
    );

    let m = doc_three_embeds();
    let mut idx = DocLayoutIndex::new();
    idx.relayout_with_embeds(&m, &base(), 400.0, reg.seam());
    assert_eq!(
        idx.entries()[1].height,
        IMG_H,
        "registered type still hits its typed renderer"
    );
    assert_eq!(
        idx.entries()[5].height,
        FB_H,
        "unregistered type falls through to the fallback slot"
    );

    // resize of the unknown routes to the FALLBACK; resize of img to img.
    log.borrow_mut().clear();
    let _ = reg.resize(
        &MysteryPayload as &dyn Any,
        Size {
            width: 1.0,
            height: 1.0,
        },
        400.0,
    );
    let _ = reg.resize(
        &ImgPayload as &dyn Any,
        Size {
            width: 1.0,
            height: 1.0,
        },
        400.0,
    );
    assert_eq!(
        *log.borrow(),
        vec!["resize:fb".to_string(), "resize:img".to_string()],
        "unknown→fallback, img→img"
    );
}

// ── (d) same-type re-registration is last-wins ──────────────────────

#[test]
fn same_type_reregistration_is_last_wins() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut reg = EmbedRendererRegistry::new();
    reg.insert::<ImgPayload>(Rec::new("img-old", 50.0, true, &log));
    reg.insert::<ImgPayload>(Rec::new("img-new", 51.0, true, &log));

    let m = doc_three_embeds();
    let mut idx = DocLayoutIndex::new();
    idx.relayout_with_embeds(&m, &base(), 400.0, reg.seam());
    assert_eq!(
        idx.entries()[1].height,
        51.0,
        "the LAST registration for ImgPayload wins"
    );
    assert!(
        log.borrow().iter().all(|e| e != "measure:img-old"),
        "the superseded renderer is never consulted"
    );
}
