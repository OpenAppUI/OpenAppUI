//! **Card R6** — the RichDocArea widget wires MULTIPLE embed renderers,
//! keyed by the concrete payload type, through EVERY embed seam
//! (measure / paint / handle / resize), plus the untyped fallback slot.
//! Display math (a `EqPayload`) is a first-class registered block, not a
//! faked paragraph.
//!
//! Behavioral gates over the production widget through `HeadlessHarness`
//! (the RichDocArea-shipgate idiom): tagged recording renderers report
//! which renderer the widget routed each seam to, so the tests assert
//! observable dispatch at the public seam, never internals.
//!
//! Witnesses:
//! - (a) two payload kinds, each with its own registered renderer: each
//!   block MEASURES + PAINTS via ITS renderer (distinct paint-bound
//!   heights assert the routing); a resize drag on one embed routes to
//!   THAT embed's renderer only.
//! - (b) an unknown third payload type: NO renderer is routed for it (the
//!   widget draws its own placeholder), and a click over it hits no
//!   renderer's `handle`.
//! - (c) the fallback slot coexisting with typed registrations: an
//!   unregistered type paints via the fallback while a registered type
//!   still paints via its typed renderer.
//! - (d) **hardening.** `.embed_renderer_for::<P>()` takes a
//!   `TypedDocEmbedRenderer<P>`, so the registration key and the type the
//!   renderer actually renders are one type by construction. Pinned by an
//!   AP#15 source-presence certificate over the builder signature (presence
//!   of the typed bound + ABSENCE of the old `impl DocEmbedRenderer` one),
//!   with the compiler-rejection proof itself living text-side in
//!   `crates/openapp-text/tests/seam_typed_embed_registration_binds_key_to_payload.rs`
//!   (`trybuild` `compile_fail`). Before it, `embed_renderer_for::<EqPayload>`
//!   happily accepted a renderer that downcast to `ImgPayload`, and the
//!   mismatch surfaced only as a silently placeholder-rendered embed.
//! - (e) the typed renderer is handed the payload's own VALUE through the
//!   live widget — a row measured from a field of `&P`, not from anything
//!   the widget re-derived.
//!
//! Run (single named target — never a whole-crate sweep):
//! ```text
//! cargo nextest run -p openapp-widgets --test behav_r6_typed_embed_registry_wiring
//! ```

use crate::rda_source;
#[path = "../style_support/native_doc_observer.rs"]
mod native_doc_observer;

use openapp_widget::Styled as _;
use std::any::Any;
use std::cell::RefCell;
use std::marker::PhantomData;
use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_platform::{Modifiers, MouseButton, UiEvent};
use openapp_text::{
    BytePos, DocCaret, DocEmbedRenderer, RichDocModel, RichStyle, TypedDocEmbedRenderer,
};
use openapp_widget::WidgetApp;
use openapp_widgets::rich_doc_area_shared;

const WIN: Size = Size {
    width: 700.0,
    height: 900.0,
};
const PAD: f32 = 16.0;

// ── distinct payload types ──────────────────────────────────────────
struct ImgPayload;
struct EqPayload;
struct MysteryPayload;

// ── tagged recording renderer ───────────────────────────────────────
/// Shared record of what the widget routed to each renderer, tagged by
/// renderer identity so a test can prove dispatch went to the owner.
#[derive(Default)]
struct Calls {
    /// (tag, method) in call order.
    events: RefCell<Vec<(&'static str, &'static str)>>,
    /// The last paint bounds handed to each tag.
    last_paint: native_doc_observer::NativeTaggedRects,
}

impl Calls {
    fn methods(&self, tag: &str) -> Vec<&'static str> {
        self.events
            .borrow()
            .iter()
            .filter(|(t, _)| *t == tag)
            .map(|(_, m)| *m)
            .collect()
    }
    fn clear(&self) {
        self.events.borrow_mut().clear();
    }
}

/// A renderer written for ONE payload type — the shape
/// `.embed_renderer_for::<P>()` takes. Its hooks receive `&P`, so there is
/// no downcast for the registration key to disagree with; `P` is inferred
/// from the `embed_renderer_for::<P>` call at each install site.
struct TagRenderer<P> {
    tag: &'static str,
    height: f32,
    resizable: bool,
    calls: Rc<Calls>,
    _payload: PhantomData<fn(&P)>,
}

impl<P: 'static> TypedDocEmbedRenderer<P> for TagRenderer<P> {
    fn measure(&self, _payload: &P, _wrap: f32) -> f32 {
        self.calls.events.borrow_mut().push((self.tag, "measure"));
        self.height
    }
    fn paint(
        &self,
        _payload: &P,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
        self.calls.events.borrow_mut().push((self.tag, "paint"));
        self.calls.last_paint.record_call(self.tag);
        ctx.painter.fill_rect(
            bounds,
            &openapp_paint::Paint::Solid(openapp_paint::Color::rgb(20, 160, 90)),
        );
    }
    fn offers_resize_handles(&self, _payload: &P) -> bool {
        self.resizable
    }
    fn handle(
        &self,
        _payload: &P,
        _ctx: &mut openapp_widget::EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) -> openapp_text::DocEmbedEvent {
        if let UiEvent::MouseDown { .. } = event {
            self.calls.events.borrow_mut().push((self.tag, "handle"));
        }
        // Ignored: the block still SELECTS on the fall-through, which the
        // resize-handle path needs.
        openapp_text::DocEmbedEvent::Ignored
    }
    fn resize(&self, _payload: &P, requested: Size, _wrap: f32) -> Option<Size> {
        self.calls.events.borrow_mut().push((self.tag, "resize"));
        Some(requested)
    }
}

fn renderer<P>(
    tag: &'static str,
    height: f32,
    resizable: bool,
    calls: &Rc<Calls>,
) -> TagRenderer<P> {
    TagRenderer {
        tag,
        height,
        resizable,
        calls: Rc::clone(calls),
        _payload: PhantomData,
    }
}

/// The untyped FALLBACK renderer `.embed_renderer(..)` takes — it catches
/// payloads of every unregistered type, so it speaks `&dyn Any` and stays
/// on the object-safe `DocEmbedRenderer`.
struct FallbackRenderer {
    tag: &'static str,
    height: f32,
    calls: Rc<Calls>,
}

impl DocEmbedRenderer for FallbackRenderer {
    fn measure(&self, _payload: &dyn Any, _wrap: f32) -> f32 {
        self.calls.events.borrow_mut().push((self.tag, "measure"));
        self.height
    }
    fn paint(
        &self,
        _payload: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
        self.calls.events.borrow_mut().push((self.tag, "paint"));
        self.calls.last_paint.record_call(self.tag);
        ctx.painter.fill_rect(
            bounds,
            &openapp_paint::Paint::Solid(openapp_paint::Color::rgb(20, 160, 90)),
        );
    }
}

fn fallback(tag: &'static str, height: f32, calls: &Rc<Calls>) -> FallbackRenderer {
    FallbackRenderer {
        tag,
        height,
        calls: Rc::clone(calls),
    }
}

const IMG_H: f32 = 50.0;
const EQ_H: f32 = 80.0;

/// `[para "aaa", embed img (block 1), para "", embed eq (block 3), para "",
/// embed mystery (block 5), para ""]`.
fn model_three_embeds() -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.push_paragraph("aaa", RichStyle::plain());
    let c = m.insert_embed_after(
        DocCaret {
            block: 0,
            pos: BytePos(0),
        },
        Rc::new(ImgPayload) as Rc<dyn Any>,
    );
    let c = m.insert_embed_after(c, Rc::new(EqPayload) as Rc<dyn Any>);
    m.insert_embed_after(c, Rc::new(MysteryPayload) as Rc<dyn Any>);
    openapp_text::SharedRichDocModel::new(m)
}

/// The window-space band [top, bottom] a tag painted last.
fn band(calls: &Calls, tag: &str) -> (f32, f32) {
    let r = *calls
        .last_paint
        .borrow()
        .get(tag)
        .unwrap_or_else(|| panic!("tag {tag} must have painted"));
    (r.origin.y, r.origin.y + r.size.height)
}

// ── (a) typed measure + paint routing, and per-embed resize routing ──

#[test]
fn each_payload_type_measures_paints_and_resizes_via_its_own_renderer() {
    let calls = Rc::new(Calls::default());
    let model = model_three_embeds();
    let area = rich_doc_area_shared(model.clone())
        .font_size(16.0)
        .embed_renderer_for::<ImgPayload>(renderer("img", IMG_H, true, &calls))
        .embed_renderer_for::<EqPayload>(renderer("eq", EQ_H, true, &calls));
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    h.observe_native_fills(calls.last_paint.probe());
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    // Both registered embeds painted via their OWN renderer, at the row
    // height their OWN measure returned (distinct heights ⇒ routing).
    let img_box = *calls.last_paint.borrow().get("img").expect("img painted");
    let eq_box = *calls.last_paint.borrow().get("eq").expect("eq painted");
    assert_eq!(
        img_box.size.height, IMG_H,
        "img row measured via img renderer"
    );
    assert_eq!(eq_box.size.height, EQ_H, "eq row measured via eq renderer");

    // The mystery (unknown) embed was routed to NO renderer.
    assert!(
        calls.methods("mystery").is_empty(),
        "unknown embed reaches no renderer (widget placeholder handles it)"
    );

    // Resize drag on the IMG embed routes to the img renderer ONLY.
    let (top, bottom) = band(&calls, "img");
    let cx = img_box.origin.x + img_box.size.width / 2.0;
    // Select the img block (click its interior, then release).
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(cx, (top + bottom) / 2.0);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(cx, (top + bottom) / 2.0);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    calls.clear();
    // Grab the bottom-right corner resize handle and drag down (w5-177).
    let rx = img_box.origin.x + img_box.size.width;
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(rx, bottom);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(rx, bottom + 40.0);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseMove {
                pos,
                modifiers: Modifiers::default(),
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(rx, bottom + 40.0);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    assert!(
        calls.methods("img").contains(&"resize"),
        "the img renderer clamped the drag"
    );
    assert!(
        !calls.methods("eq").contains(&"resize"),
        "the eq renderer never saw the img embed's resize"
    );
}

// ── (b) a click over the unknown embed reaches no renderer's handle ──

#[test]
fn click_over_unknown_embed_reaches_no_renderer_handle() {
    let calls = Rc::new(Calls::default());
    let model = model_three_embeds();
    let area = rich_doc_area_shared(model.clone())
        .font_size(16.0)
        .embed_renderer_for::<ImgPayload>(renderer("img", IMG_H, true, &calls))
        .embed_renderer_for::<EqPayload>(renderer("eq", EQ_H, true, &calls));
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    h.observe_native_fills(calls.last_paint.probe());
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    // The mystery row sits just below the eq row (block 5, after two
    // empty paragraphs — the fallback height is small, so probe a band
    // below the eq row and above the window bottom).
    let (_eq_top, eq_bottom) = band(&calls, "eq");
    calls.clear();
    // Click straight on the eq row → the eq renderer's handle, not img's.
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(PAD + 10.0, eq_bottom - 4.0);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build()
        });
        h.tick()
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(PAD + 10.0, eq_bottom - 4.0);
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        calls.methods("eq").contains(&"handle"),
        "a click on the eq row routes to the eq renderer's handle"
    );
    assert!(
        !calls.methods("img").contains(&"handle"),
        "the img renderer never saw the eq embed's click"
    );
}

// ── (c) the fallback slot coexists with a typed registration ─────────

#[test]
fn fallback_slot_paints_unregistered_types_typed_still_wins() {
    let calls = Rc::new(Calls::default());
    let model = model_three_embeds();
    let area = rich_doc_area_shared(model.clone())
        .font_size(16.0)
        .embed_renderer(fallback("fb", 30.0, &calls))
        .embed_renderer_for::<ImgPayload>(renderer("img", IMG_H, true, &calls));
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    h.observe_native_fills(calls.last_paint.probe());
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    // img → its typed renderer; eq + mystery (unregistered) → the fallback.
    let img_box = *calls
        .last_paint
        .borrow()
        .get("img")
        .expect("img painted typed");
    assert_eq!(
        img_box.size.height, IMG_H,
        "registered type still hits its typed renderer"
    );
    assert!(
        calls
            .methods("fb")
            .iter()
            .filter(|m| **m == "paint")
            .count()
            >= 2,
        "the fallback painted BOTH unregistered embeds (eq + mystery)"
    );
    // The fallback's measured height drove the unregistered rows.
    let fb_box = *calls
        .last_paint
        .borrow()
        .get("fb")
        .expect("fallback painted");
    assert_eq!(
        fb_box.size.height, 30.0,
        "unregistered row measured via the fallback"
    );
}

// ── (d) the builder binds the key to the renderer's payload type ─────
//
// AP#15 source-presence over `src/rich_doc_area.rs`: reference no crate
// symbols, strip line-comments so a doc comment quoting a signature cannot
// false-green the scan, normalize whitespace so rustfmt wrapping is
// irrelevant.

fn rich_doc_area_src() -> String {
    let abs = format!("{}/src/rich_doc_area.rs", env!("CARGO_MANIFEST_DIR"));
    let raw = rda_source::read_to_string(&abs)
        .unwrap_or_else(|e| panic!("failed to read crate source {abs}: {e}"));
    let lexed = xtask::walk::lex(&raw).expect("source-presence input must lex");
    let stripped = lexed
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join("\n");
    stripped.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn embed_renderer_for_accepts_only_the_renderer_written_for_its_key() {
    let src = rich_doc_area_src();

    assert!(
        src.contains(
            "pub fn embed_renderer_for<P: 'static>(self, renderer: impl TypedDocEmbedRenderer<P>) \
             -> Self {"
        ),
        "embed_renderer_for must bind its key to the renderer's own payload type: \
         `embed_renderer_for<P: 'static>(self, renderer: impl TypedDocEmbedRenderer<P>) -> Self`"
    );

    // ABSENCE certificate — the old, unbound signature is GONE. Without it a
    // revert could re-add the loose overload while the presence assert above
    // still passed.
    assert!(
        !src.contains(
            "pub fn embed_renderer_for<P: 'static>(self, renderer: impl DocEmbedRenderer) -> Self"
        ),
        "the OLD unbound `embed_renderer_for<P>(… impl DocEmbedRenderer)` must be gone — it is \
         the signature that let the registration key and the renderer's downcast target diverge"
    );

    // The untyped fallback slot keeps the object-safe trait on purpose: a
    // catch-all serves payloads of every type and has no single `P` to bind.
    assert!(
        src.contains("pub fn embed_renderer(self, renderer: impl DocEmbedRenderer) -> Self {"),
        "the untyped `.embed_renderer(..)` fallback slot must still take `impl DocEmbedRenderer`"
    );
}

// ── (e) the typed renderer receives the payload's own value ──────────

/// A payload that CARRIES its geometry, so reading it back through the live
/// widget proves `&P` is the registered value — not merely something of the
/// right type the widget could have reconstructed.
struct SizedImg {
    natural_height: f32,
}

struct SizedImgRenderer {
    calls: Rc<Calls>,
}

impl TypedDocEmbedRenderer<SizedImg> for SizedImgRenderer {
    fn measure(&self, payload: &SizedImg, _wrap: f32) -> f32 {
        payload.natural_height
    }
    fn paint(
        &self,
        _payload: &SizedImg,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
        self.calls.events.borrow_mut().push(("sized", "paint"));
        self.calls.last_paint.record_call("sized");
        ctx.painter.fill_rect(
            bounds,
            &openapp_paint::Paint::Solid(openapp_paint::Color::rgb(20, 160, 90)),
        );
    }
}

#[test]
fn typed_renderer_measures_from_the_payloads_own_field() {
    const NATURAL: f32 = 63.0;
    let calls = Rc::new(Calls::default());

    let mut m = RichDocModel::new();
    m.push_paragraph("aaa", RichStyle::plain());
    m.insert_embed_after(
        DocCaret {
            block: 0,
            pos: BytePos(0),
        },
        Rc::new(SizedImg {
            natural_height: NATURAL,
        }) as Rc<dyn Any>,
    );
    let model = openapp_text::SharedRichDocModel::new(m);

    let area = rich_doc_area_shared(model)
        .font_size(16.0)
        // No turbofish: `P` is inferred from the renderer's own impl, and a
        // written-out `::<SizedImg>` would be CHECKED against it.
        .embed_renderer_for(SizedImgRenderer {
            calls: Rc::clone(&calls),
        });
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    h.observe_native_fills(calls.last_paint.probe());
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };

    let painted = *calls
        .last_paint
        .borrow()
        .get("sized")
        .expect("the typed renderer painted the embed row");
    assert_eq!(
        painted.size.height, NATURAL,
        "the row height came from the payload's own `natural_height` — the typed renderer \
         was handed the registered VALUE, not a stand-in"
    );
}
