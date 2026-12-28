//! **Embed-registry hardening** — the TYPED registration key and the
//! renderer's own payload type are ONE type by construction.
//!
//! ## The footgun this pins shut
//!
//! `EmbedRendererRegistry::insert::<P>(renderer)` (and its widget mirror
//! `RichDocArea::embed_renderer_for::<P>`) used to take
//! `renderer: impl DocEmbedRenderer` — the OBJECT-SAFE trait, whose methods
//! receive the payload as `&dyn Any` and leave the downcast to the app. The
//! phantom key `P` was therefore statically unrelated to the type the
//! renderer's own body downcasts to. Registering an image renderer under an
//! equation payload —
//!
//! ```ignore
//! reg.insert::<EqPayload>(ImageRenderer);   // renderer downcasts to ImgPayload
//! ```
//!
//! — was accepted everywhere: the registry routed `EqPayload` blocks to
//! `ImageRenderer`, its `downcast_ref::<ImgPayload>()` returned `None`, and
//! the embed SILENTLY rendered through the app's own placeholder arm. No
//! compile error, no panic, no log line. The doc-embed seams train recorded
//! this as a "known accepted tradeoff … the type-erased seam cannot close
//! this without losing object-safety" (CRATES.md, Crate 4). That argument
//! held only for the trait shape as it stood: a TYPED registration trait
//! plus a private object-safe bridge closes it while `DocEmbedRenderer`
//! itself — and every `Option<&dyn DocEmbedRenderer>` seam — stays exactly
//! as object-safe as before.
//!
//! ## The closure
//!
//! [`openapp_text::TypedDocEmbedRenderer<P>`] is the registration surface:
//! its methods take `&P`, so there is NO downcast in app code and no second
//! type to disagree with the key. `insert::<P>` accepts only
//! `impl TypedDocEmbedRenderer<P>` and wraps it in a crate-private adapter
//! that performs the (now infallible) `&dyn Any → &P` cast at the
//! object-safe boundary. Key and payload type are the same `P` because the
//! signature admits nothing else.
//!
//! ## Legs
//!
//! - **Leg 1 (AP#15 source-presence).** The typed trait exists with
//!   `&P`-taking methods, and `insert` names it in its bound. Includes the
//!   ABSENCE certificate for the old `impl DocEmbedRenderer` bound on
//!   `insert`, so a revert cannot false-green the pin.
//! - **Leg 2 (`trybuild` `compile_fail`).** A renderer written for
//!   `ImgPayload` registered under `EqPayload` is REJECTED BY THE COMPILER.
//!   This is the leg that proves the mismatch can no longer reach the
//!   silent-placeholder path at all. The widget builder
//!   `RichDocArea::embed_renderer_for::<P>` forwards to `insert::<P>` with
//!   the same bound; its own signature is pinned widget-side by
//!   `crates/openapp-widgets/tests/behav_47/behav_r6_typed_embed_registry_wiring.rs`.
//! - **Leg 3 (behavioral).** A typed renderer is handed the payload's own
//!   VALUE (not merely something of the right type), and the untyped
//!   fallback slot still takes a plain `DocEmbedRenderer` — the hardening
//!   did not eat the escape hatch a multi-type fallback needs.
//!
//! AP#18 revert-replay: restoring the `impl DocEmbedRenderer` bound on
//! `insert` turns Leg 1's presence asserts RED, the absence certificate
//! RED, and makes Leg 2's fixture COMPILE (a `compile_fail` that compiles
//! is a trybuild failure).
//!
//! Run (single named target — never a whole-crate sweep):
//! ```text
//! cargo nextest run -p openapp-text --test seam_typed_embed_registration_binds_key_to_payload
//! ```

#![forbid(unsafe_code)]

use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::Size;
use openapp_text::{
    DocEmbedRenderer, EmbedRendererRegistry, TypedDocEmbedRenderer, EMBED_FALLBACK_HEIGHT,
};

// ───────────────────────────────────────────────────────────────────
// SOURCE-PRESENCE helpers (the AP#15 idiom — reference no crate symbols,
// always compile, feature-independent). Line-comments are stripped so a
// doc-comment quoting a signature cannot false-green a `contains` scan.
// ───────────────────────────────────────────────────────────────────

/// Reads a file relative to this crate's manifest dir (crates/openapp-text).
fn read_crate_source(relative_path: &str) -> String {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    std::fs::read_to_string(&abs)
        .unwrap_or_else(|e| panic!("failed to read crate source {abs}: {e}"))
}

/// Collapse whitespace runs to one space so signature matching survives
/// rustfmt line-wrapping.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Drop every line whose trimmed start is `//`.
fn strip_line_comments(s: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(s)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

fn doc_layout_src() -> String {
    normalize_ws(&strip_line_comments(&read_crate_source(
        "src/doc_layout.rs",
    )))
}

// ═══════════════════════════════════════════════════════════════════
// Leg 1 — source-presence: the typed trait + the `insert` bound.
// ═══════════════════════════════════════════════════════════════════

#[test]
fn typed_doc_embed_renderer_trait_takes_the_payload_by_typed_reference() {
    let src = doc_layout_src();

    assert!(
        src.contains("pub trait TypedDocEmbedRenderer<P: 'static>: 'static {"),
        "doc_layout.rs must declare the typed registration trait \
         `pub trait TypedDocEmbedRenderer<P: 'static>: 'static`"
    );

    // Every method takes `&P` — no `&dyn Any` anywhere in the typed trait,
    // which is what removes the app-side downcast the key could disagree with.
    for sig in [
        "fn measure(&self, payload: &P, wrap_width: f32) -> f32;",
        // rustfmt wraps this one; `normalize_ws` leaves the wrapped shape.
        "fn paint( &self, payload: &P, ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>, bounds: openapp_geo::space::Rect<openapp_geo::space::Local>, );",
        "fn offers_resize_handles(&self, payload: &P) -> bool {",
        "fn resize(&self, payload: &P, requested: Size, wrap_width: f32) -> Option<Size> {",
    ] {
        assert!(
            src.contains(sig),
            "TypedDocEmbedRenderer must declare `{sig}` (payload arrives TYPED, never as `&dyn Any`)"
        );
    }
    assert!(
        src.contains(
            "fn handle( &self, payload: &P, ctx: &mut openapp_widget::EventCtx<'_>, \
             event: &openapp_widget::UiEvent<openapp_geo::space::Committed>, bounds: Rect, ) -> DocEmbedEvent {"
        ),
        "TypedDocEmbedRenderer::handle must take the payload as `&P`"
    );
}

#[test]
fn registry_insert_accepts_only_the_renderer_written_for_its_key() {
    let src = doc_layout_src();

    assert!(
        src.contains(
            "pub fn insert<P: 'static>(&mut self, renderer: impl TypedDocEmbedRenderer<P>)"
        ),
        "EmbedRendererRegistry::insert must bind the key `P` to the renderer's own \
         payload type: `insert<P: 'static>(&mut self, renderer: impl TypedDocEmbedRenderer<P>)`"
    );

    // ABSENCE certificate — the old, unbound signature is GONE. Without this
    // a revert would leave the presence assert above satisfiable by an added
    // overload while the footgun stayed reachable.
    assert!(
        !src.contains("pub fn insert<P: 'static>(&mut self, renderer: impl DocEmbedRenderer)"),
        "the OLD unbound `insert<P>(… impl DocEmbedRenderer)` must be gone — it is the \
         signature that let the registration key and the renderer's downcast target diverge"
    );

    // The untyped FALLBACK slot deliberately keeps the object-safe trait: it
    // serves payloads of every type and has no single `P` to bind to.
    assert!(
        src.contains("pub fn set_fallback(&mut self, renderer: impl DocEmbedRenderer)"),
        "the untyped fallback slot must still accept a plain `impl DocEmbedRenderer`"
    );

    // The `Option<&dyn DocEmbedRenderer>` seams are untouched — the registry
    // itself is still the object-safe renderer every call site expects.
    assert!(
        src.contains("impl DocEmbedRenderer for EmbedRendererRegistry {"),
        "the registry must still implement the object-safe `DocEmbedRenderer`"
    );
    assert!(
        src.contains("pub fn seam(&self) -> Option<&dyn DocEmbedRenderer> {"),
        "the `Option<&dyn DocEmbedRenderer>` seam accessor must be unchanged"
    );
}

// ═══════════════════════════════════════════════════════════════════
// Leg 2 — trybuild: the mismatch is a COMPILE ERROR.
// ═══════════════════════════════════════════════════════════════════

#[test]
fn registering_a_renderer_under_a_foreign_payload_type_is_a_compile_error() {
    let t = trybuild::TestCases::new();
    t.compile_fail("tests/ui_typed_embed/embed_renderer_for_type_mismatch_fail.rs");
}

// ═══════════════════════════════════════════════════════════════════
// Leg 3 — behavioral: the typed renderer receives the payload's VALUE.
// ═══════════════════════════════════════════════════════════════════

struct ImgPayload {
    /// Distinctive enough that reading it back proves identity, not just type.
    natural_height: f32,
}
struct EqPayload;

/// A renderer written against `ImgPayload` — no `Any`, no downcast.
struct ImgRenderer {
    seen: Rc<RefCell<Vec<f32>>>,
}

impl TypedDocEmbedRenderer<ImgPayload> for ImgRenderer {
    fn measure(&self, payload: &ImgPayload, _wrap_width: f32) -> f32 {
        self.seen.borrow_mut().push(payload.natural_height);
        payload.natural_height
    }
    fn paint(
        &self,
        _payload: &ImgPayload,
        _ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
    }
    fn offers_resize_handles(&self, _payload: &ImgPayload) -> bool {
        true
    }
    fn resize(&self, payload: &ImgPayload, requested: Size, _wrap_width: f32) -> Option<Size> {
        // A clamp that reads the payload — proves `&P` is the real value.
        Some(Size {
            width: requested.width,
            height: requested.height.min(payload.natural_height),
        })
    }
}

/// The untyped fallback still speaks `&dyn Any` — the escape hatch a
/// heterogeneous catch-all needs, unchanged by the hardening.
struct Fallback;

impl DocEmbedRenderer for Fallback {
    fn measure(&self, _payload: &dyn Any, _wrap_width: f32) -> f32 {
        7.0
    }
    fn paint(
        &self,
        _payload: &dyn Any,
        _ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
    }
}

#[test]
fn typed_renderer_is_handed_the_registered_payload_itself() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let mut reg = EmbedRendererRegistry::new();
    reg.insert::<ImgPayload>(ImgRenderer {
        seen: Rc::clone(&seen),
    });

    let img: Rc<dyn Any> = Rc::new(ImgPayload {
        natural_height: 137.0,
    });
    assert_eq!(
        reg.measure(img.as_ref(), 400.0),
        137.0,
        "the typed renderer measured the payload it was registered for"
    );
    assert_eq!(
        *seen.borrow(),
        vec![137.0],
        "the renderer read the payload's OWN field — `&P` is the value, not a re-derived stand-in"
    );

    // The clamp hook is typed too, and still routes through the object-safe seam.
    let clamped = reg.resize(
        img.as_ref(),
        Size {
            width: 200.0,
            height: 900.0,
        },
        400.0,
    );
    assert_eq!(
        clamped.map(|s| s.height),
        Some(137.0),
        "resize clamped against the payload's own natural height"
    );
    assert!(
        reg.offers_resize_handles(img.as_ref()),
        "resizable routed typed too"
    );
}

#[test]
fn unregistered_type_still_takes_the_fallback_then_placeholder_path() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let mut reg = EmbedRendererRegistry::new();
    reg.insert::<ImgPayload>(ImgRenderer {
        seen: Rc::clone(&seen),
    });

    let eq: Rc<dyn Any> = Rc::new(EqPayload);

    // No fallback yet → the placeholder path, byte-identical to no-renderer.
    assert_eq!(
        reg.measure(eq.as_ref(), 400.0),
        EMBED_FALLBACK_HEIGHT,
        "an unregistered payload type takes the no-renderer path"
    );
    assert!(
        seen.borrow().is_empty(),
        "the ImgPayload renderer was never handed a foreign payload"
    );

    // With a fallback installed the unregistered type routes there — and the
    // typed slot still wins for its own type.
    reg.set_fallback(Fallback);
    assert_eq!(reg.measure(eq.as_ref(), 400.0), 7.0, "fallback took over");
    let img: Rc<dyn Any> = Rc::new(ImgPayload {
        natural_height: 42.0,
    });
    assert_eq!(
        reg.measure(img.as_ref(), 400.0),
        42.0,
        "the typed registration still outranks the fallback"
    );
}
