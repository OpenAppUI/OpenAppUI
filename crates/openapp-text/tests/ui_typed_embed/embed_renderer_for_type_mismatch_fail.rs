//! `trybuild` `compile_fail` fixture — the embed-registry hardening.
//!
//! `ImgRenderer` is written for `ImgPayload`. Registering it under the
//! UNRELATED key `EqPayload` used to compile (the key was a phantom type
//! parameter, statically unrelated to the type the renderer's own body
//! downcast its `&dyn Any` to) and the mismatch surfaced only at runtime,
//! silently, as the placeholder-render path. With `insert::<P>` bound to
//! `impl TypedDocEmbedRenderer<P>`, the mismatch is `E0277`:
//! `ImgRenderer: TypedDocEmbedRenderer<EqPayload>` is not satisfied.
//!
//! Driven by `t.compile_fail(...)` in
//! `tests/seam_typed_embed_registration_binds_key_to_payload.rs`.
//!
//! AP#18: restoring the old `renderer: impl DocEmbedRenderer` bound on
//! `insert` makes this fixture COMPILE → a `compile_fail` that compiles is a
//! trybuild failure → RED.

use openapp_geo::Size;
use openapp_text::{EmbedRendererRegistry, TypedDocEmbedRenderer};

struct ImgPayload;
struct EqPayload;

struct ImgRenderer;

impl TypedDocEmbedRenderer<ImgPayload> for ImgRenderer {
    fn measure(&self, _payload: &ImgPayload, _wrap_width: f32) -> f32 {
        10.0
    }
    fn paint(&self, _payload: &ImgPayload, _ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>, _bounds: openapp_geo::space::Rect<openapp_geo::space::Local>) {
    }
    fn resize(&self, _payload: &ImgPayload, requested: Size, _wrap_width: f32) -> Option<Size> {
        Some(requested)
    }
}

fn main() {
    let mut reg = EmbedRendererRegistry::new();
    // The renderer speaks ImgPayload; the key says EqPayload.
    reg.insert::<EqPayload>(ImgRenderer);
}
