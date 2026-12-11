//! The `Painter` trait.
//!
//! ## Object safety
//!
//! `Painter` is object-safe. Every method is non-generic except the
//! `with_save<R>` convenience helper, which has `where Self: Sized` per
//! that bound is what keeps `&mut dyn Painter`
//! callable, and it is load-bearing. The unit test
//! [`tests::painter_trait_is_object_safe`] is the object-safety witness.
//!
//! ## Save/restore is hand-paired
//!
//! The one blessed way to bracket canvas state is the manual
//! [`Painter::save`]/[`Painter::restore`] pair through `&mut dyn Painter`
//! (or, on sized impls, the [`Painter::with_save`] closure form). The
//! former `enter_save`/`SaveScope` RAII extension hatch was DELETED
//! (owner-ruled): it had zero production consumers — its sole `SaveScope`
//! constructor was crate-private, so no external `impl Painter` could ever
//! return a real guard, and it only forced every impl to carry a dead,
//! mispairing-prone stub. Its retirement is pinned by
//! `crates/openapp-paint/tests/misc_2/retire_s3_34_savescope_enter_save_hatch.rs`.

use std::sync::Arc;

use openapp_geo::Affine;
type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;

use crate::{
    EffectParams, Image, ImageDecodeError, ImageHash, Paint, Paragraph, Path, Shadow, Stroke,
};

pub(crate) mod sealed {
    /// The seal of [`super::Painter`].
    pub trait Painter {
        /// Internal retained-renderer overlay preparation.
        #[cfg(feature = "__runtime-internal")]
        fn prepare_overlay_target(&mut self, _permit: crate::__private::CompositionPermit) -> bool {
            false
        }
        /// Internal retained-renderer target query.
        #[cfg(feature = "__runtime-internal")]
        fn is_overlay_target(&self, _permit: crate::__private::CompositionPermit) -> bool {
            false
        }

        /// Start this frame's ink log; returns false when the target keeps none.
        #[cfg(feature = "__runtime-internal")]
        fn ink_begin(&mut self, _permit: crate::__private::CompositionPermit) -> bool {
            false
        }
        /// Name the widget entry about to paint and its declared ink bounds.
        #[cfg(feature = "__runtime-internal")]
        fn ink_owner(
            &mut self,
            _permit: crate::__private::CompositionPermit,
            _owner: u64,
            _phase: crate::ink::InkPhase,
            _bounds: Option<openapp_geo::space::Rect<openapp_geo::space::Committed>>,
        ) {
        }
        /// Open (`Some`) or close (`None`) a scroll viewport's content.
        #[cfg(feature = "__runtime-internal")]
        fn ink_scope(&mut self, _permit: crate::__private::CompositionPermit, _key: Option<u64>) {}
        /// Bracket content that stays put inside its scroll viewport.
        #[cfg(feature = "__runtime-internal")]
        fn ink_pinned(&mut self, _permit: crate::__private::CompositionPermit, _on: bool) {}
        /// Take the ink log gathered since [`Self::ink_begin`].
        #[cfg(feature = "__runtime-internal")]
        fn ink_take(
            &mut self,
            _permit: crate::__private::CompositionPermit,
        ) -> Option<Vec<crate::ink::InkEvent>> {
            None
        }
        /// Move the retained pixels of `rect` by whole device pixels, keeping
        /// the result inside `rect`. Returns false when nothing was moved.
        #[cfg(feature = "__runtime-internal")]
        fn shift_pixels(
            &mut self,
            _permit: crate::__private::CompositionPermit,
            _rect: crate::ink::DeviceRect,
            _dx: i32,
            _dy: i32,
        ) -> bool {
            false
        }

        /// Workspace-only style composition; returns true when recorded by the graph.
        #[cfg(feature = "__runtime-internal")]
        fn record_material(
            &mut self,
            _permit: crate::__private::CompositionPermit,
            _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            _radius: f32,
            _material: crate::BackdropMaterial,
            _group_opacity: Option<f32>,
        ) -> bool {
            false
        }

        /// Workspace-only ordered viewport insertion; unsupported painters use fallback.
        #[cfg(all(
            feature = "__wgpu-core",
            any(target_os = "macos", windows, target_os = "linux")
        ))]
        #[cfg(feature = "__runtime-internal")]
        fn record_viewport(
            &mut self,
            _viewport: &crate::__private::compositor::Viewport,
            _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) -> bool {
            false
        }
    }
}

/// Opaque destination index scoped to one native export document. It is not a
/// URI, bookmark name, model address or reusable source identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PdfDestination(u64);
impl PdfDestination {
    /// Allocate by an export's own unique source ordinal; documents own the scope.
    pub fn in_document(ordinal: u64) -> Self {
        Self(ordinal)
    }
    #[cfg(feature = "skia")]
    pub(crate) fn annotation_name(self) -> String {
        format!("OpenAppDestination{}", self.0)
    }
}

/// Rendering backend abstraction. Object-safe — every method is non-
/// generic except [`Painter::with_save`], which has `where Self: Sized`.
///
/// Most user code paints through `&mut dyn Painter` (the widget `PaintCtx`
/// hands one out). Code that holds a concrete painter — e.g. an example
/// app — may use the generic [`Painter::with_save`] convenience helper.
///
/// ```
/// use openapp_paint::Painter;
/// // The trait is object-safe: it can be coerced into `&mut dyn Painter`
/// // and `Box<dyn Painter>`.
/// fn _takes_dyn(_p: &mut dyn Painter) {}
/// fn _takes_box(_p: Box<dyn Painter>) {}
/// ```
///
/// Sealed: the framework's painters (Skia raster and GPU, the recorders) are
/// the implementations, so a new drawing call may land in any release.
pub trait Painter: sealed::Painter {
    /// Push the current canvas state (transform, clip, layer) onto the
    /// internal stack. Pair with [`Painter::restore`].
    ///
    /// This hand-paired `save`/`restore` is the common widget case, because
    /// most widget code paints through `&mut dyn Painter` and must call
    /// `transform`/`clip`/`draw` on the *same* painter between the save and
    /// the restore. See the live example `draw_glyph_maybe_mirrored` in
    /// `openapp-widgets/src/mirror.rs` (the RTL icon mirror). Code that holds
    /// a *sized* painter may instead use the [`Painter::with_save`] closure
    /// form, which threads `&mut Self` into the closure — but that is
    /// unreachable through `&mut dyn Painter`.
    ///
    /// `save`/`restore` are also exposed for backends that need to bridge
    /// foreign APIs that already do their own pairing.
    fn save(&mut self);

    /// Pop one frame from the canvas state stack. Pair with
    /// [`Painter::save`].
    fn restore(&mut self);

    /// Generic convenience helper — brackets `f` in a `save`/`restore` pair
    /// and forwards `f`'s return value. Available only on sized impls: it
    /// threads `&mut Self` into the closure, so code may paint inside the
    /// scope, but the `where Self: Sized` bound means it is unreachable
    /// through `&mut dyn Painter`, which is how most widget code paints.
    /// Such code hand-pairs [`Painter::save`]/[`Painter::restore`] instead.
    ///
    /// `where Self: Sized` is what keeps the trait object-safe — a
    /// `dyn Painter` can't call this method, but it doesn't need to.
    fn with_save<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R
    where
        Self: Sized,
    {
        // Inline the save/restore pairing directly: `f(self)` needs the
        // painter's `&mut` for its body, so a guard that held the borrow
        // for its whole lifetime could not coexist with the call. The
        // pair below is the observable contract — save brackets f, f's
        // value is forwarded, the stack is balanced.
        self.save();
        let result = f(self);
        self.restore();
        result
    }

    /// Translate the current transform by `(dx, dy)` logical pixels.
    ///
    /// Transforms only take effect inside a save scope. Widgets should
    /// declare transforms via `Widget::transform()` so the runtime can
    /// compose the hit-test transform tree; painter-level transforms
    /// are for leaf-drawing within a widget's own bounds.
    fn translate(&mut self, dx: f32, dy: f32);

    /// Scale the current transform by `(sx, sy)`. Negative scales mirror.
    fn scale(&mut self, sx: f32, sy: f32);

    /// Rotate the current transform by `radians` clockwise around the
    /// current origin.
    fn rotate(&mut self, radians: f32);

    /// Post-multiply the current transform by the full affine `transform`
    /// (translation **and** the linear part — rotation, scale, shear).
    ///
    /// This is the general-affine companion to [`Painter::translate`] /
    /// [`Painter::scale`] / [`Painter::rotate`]: those three express only a
    /// subset of `Affine`, so consumers that hold a composed `Affine` (e.g.
    /// `openapp-scene`'s `SceneView`, which composes `viewport · node_transform`
    /// and must apply it to paint exactly as it inverts it for hit-test) would
    /// otherwise have to hand-decompose — and silently drop the components the
    /// primitives can't carry. `concat` carries the whole matrix.
    ///
    /// Like the other transform methods, it only takes effect inside a save
    /// scope.
    ///
    /// # Default implementation
    ///
    /// The object-safe default decomposes `transform` into a
    /// translate-then-rotate-then-scale-then-rotate sequence via the existing
    /// primitives (a closed-form 2×2 SVD of the linear part). Two rotations
    /// bracketing a diagonal scale can express **any** 2×2 matrix — rotation,
    /// non-uniform scale, reflection, AND shear — so the default reproduces
    /// every affine exactly, matching the production
    /// `SkiaPainter` override (the `skia` feature; a single `Canvas::concat`).
    /// Recording / no-op painters that model only the primitive ops therefore
    /// see the same transform the real backend applies, so a sheared
    /// `Widget::transform` no longer diverges between mock/golden runs and
    /// production.
    fn concat(&mut self, transform: Affine) {
        let [a, b, c, d, e, f] = transform.as_array();
        // The affine translation is additive and unconditional.
        self.translate(e, f);
        // Decompose the 2×2 linear part `M = [[a, c], [b, d]]` (M maps
        // `x' = a·x + c·y`, `y' = b·x + d·y`) into `R(θ_l) · diag(sx, sy) · R(θ_r)`
        // via the closed-form 2×2 SVD (Blinn, "Consider the Lowly 2×2 Matrix").
        // The two bracketing rotations carry rotation AND shear; a negative
        // `sy` absorbs any reflection. Post-multiplied through the primitives
        // this rebuilds the exact linear part — shear included — where a plain
        // translate·rotate·scale (a single rotation) cannot.
        let e_half = (a + d) * 0.5;
        let f_half = (a - d) * 0.5;
        let g_half = (b + c) * 0.5;
        let h_half = (b - c) * 0.5;
        let q = (e_half * e_half + h_half * h_half).sqrt();
        let r = (f_half * f_half + g_half * g_half).sqrt();
        let sx = q + r;
        let sy = q - r;
        let a1 = g_half.atan2(f_half);
        let a2 = h_half.atan2(e_half);
        let theta_l = (a2 + a1) * 0.5;
        let theta_r = (a2 - a1) * 0.5;
        self.rotate(theta_l);
        self.scale(sx, sy);
        self.rotate(theta_r);
    }

    /// Intersect the current clip with `rect`.
    fn clip_rect(&mut self, rect: Rect);

    /// Associate a URL with an actually visible content rectangle. Screen
    /// backends may ignore it; document backends preserve the current clip.
    fn annotate_link(&mut self, _rect: Rect, _url: &str) {}
    /// Attach a same-document native destination to content under this CTM/clip.
    fn annotate_destination_link(&mut self, _rect: Rect, _destination: PdfDestination) {}
    /// Mark a native point in the same export document under this CTM.
    fn annotate_destination(&mut self, _point: Point, _destination: PdfDestination) {}

    /// Intersect the current clip with a uniformly-rounded rectangle.
    /// Resolve its radius with [`Rect::normalized_corner_radius`].
    fn clip_rrect(&mut self, rect: Rect, radius: f32);

    /// Fill an axis-aligned rectangle with the given paint.
    fn fill_rect(&mut self, rect: Rect, paint: &Paint);

    /// Fill a uniformly-rounded rectangle with the given paint.
    /// Resolve its radius with [`Rect::normalized_corner_radius`].
    fn fill_rrect(&mut self, rect: Rect, radius: f32, paint: &Paint);

    /// Stroke an axis-aligned rectangle with the given paint and
    /// [`Stroke`] parameters (width / cap / join). Pass
    /// [`Stroke::default`] for the 1-pixel butt-miter default.
    fn stroke_rect(&mut self, rect: Rect, paint: &Paint, stroke: &Stroke);

    /// Stroke a uniformly-rounded rectangle with the given paint and
    /// radius resolved by [`Rect::normalized_corner_radius`], using
    /// [`Stroke`] parameters. Pass [`Stroke::default`] for the 1-pixel
    /// butt-miter default.
    /// The Skia implementation uses canonical area coverage. Rectangular
    /// dashed/dotted strokes retain their width-relative phase; a positive
    /// rounded radius with either pattern refuses explicitly before coverage
    /// allocation. It never delegates unsupported coverage to a native path.
    fn stroke_rrect(&mut self, rect: Rect, radius: f32, paint: &Paint, stroke: &Stroke);

    /// Fill an arbitrary path with the given paint.
    fn fill_path(&mut self, path: &Path, paint: &Paint);

    /// Stroke an arbitrary path with the given paint and [`Stroke`]
    /// parameters. Pass [`Stroke::default`] for the 1-pixel butt-miter
    /// default.
    fn stroke_path(&mut self, path: &Path, paint: &Paint, stroke: &Stroke);

    /// **Stroke a GLYPH** — a path that is a glyph a widget
    /// draws in place of a font glyph (a submenu chevron, a check mark, a
    /// stepper arrow). A glyph is INK — the text colour, inherited like a
    /// label's — never a border or rule (those are hairline / border ROLES).
    /// The call carries that role to the paint stream; it draws exactly what
    /// [`Self::stroke_path`] draws, which is the default. A painter that
    /// FORWARDS to another painter forwards this call as itself, so the role
    /// survives the wrapper.
    fn stroke_glyph(&mut self, path: &Path, paint: &Paint, stroke: &Stroke) {
        self.stroke_path(path, paint, stroke);
    }

    /// Fill a circle centered at `center` with `radius` logical pixels.
    fn fill_circle(&mut self, center: Point, radius: f32, paint: &Paint);

    /// Draw owned paragraph commands at the receiving origin. The source
    /// records in local coordinates; its construction context has no frame access.
    fn draw_paragraph(&mut self, paragraph: &dyn Paragraph, origin: Point);

    /// Replay immutable drawing data without activating a Paragraph backend callback.
    fn draw_recorded_paragraph(&mut self, paragraph: &crate::RecordedParagraph, origin: Point) {
        paragraph.replay(self, origin);
    }
    /// Replay an owned cached resource. Its commands were recorded once by the
    /// shape owner; cloning/replaying it does not re-run shaping or recording.
    fn draw_recorded_paragraph_cached(
        &mut self,
        paragraph: crate::RecordedParagraph,
        origin: Point,
    ) {
        self.draw_recorded_paragraph(&paragraph, origin);
    }

    /// **Cache-aware paragraph paint.** Cache-aware variant of [`Self::draw_paragraph`]
    /// for callers that hold an `Arc<dyn Paragraph>` and want the
    /// per-Painter LRU to amortize laid-out-paragraph cost across
    /// frames.
    ///
    /// On painters that maintain a per-painter paint-cache LRU
    /// (canonically `SkiaPainter`, the `skia` feature), the override consults
    /// the cache via
    /// [`Paragraph::cache_key`]: hits paint the cached entry and skip
    /// the caller's freshly-built paragraph; misses paint the supplied
    /// paragraph AND insert it for next-frame reuse.
    ///
    /// **Default impl** delegates to
    /// [`Self::draw_paragraph`] — non-Skia painters and test stubs
    /// inherit the cache-bypass path with no behavioral change. The
    /// `Arc<dyn Paragraph>` argument is `Sized` (the `Arc` wrapper
    /// is — only `dyn Paragraph` itself is unsized) so the trait
    /// stays object-safe; the
    /// `tests::painter_trait_is_object_safe` regression guard
    /// witnesses the property.
    ///
    /// `paragraph` takes `Arc<dyn Paragraph>` (not `&dyn Paragraph`)
    /// so cache-aware overrides can clone the `Arc` into the cache
    /// without re-allocating; non-cache impls drop the `Arc` after
    /// the delegated paint call.
    ///
    /// The text widgets paint through this method, so the per-window
    /// persistent painter retains the LRU across frames.
    fn draw_paragraph_cached(&mut self, paragraph: Arc<dyn Paragraph>, origin: Point) {
        // Default: delegate to draw_paragraph (cache-bypass).
        self.draw_paragraph(&*paragraph, origin);
    }

    /// Draw an image into the destination rectangle.
    fn draw_image(&mut self, image: &Image, dst: Rect);

    /// **Cache-aware image paint.** Cache-aware variant of [`Self::draw_image`] for
    /// callers that hold an [`ImageHash`] cache key and want the
    /// per-Painter [`crate::ImageCache`] to amortize decoded-image
    /// retention across frames.
    ///
    /// On painters that maintain a per-painter [`crate::ImageCache`]
    /// (canonically `SkiaPainter` via `WindowPainterState`, the `skia`
    /// feature), the override consults the cache
    /// via `image_cache.get_or_decode(key, decoder)`: hits paint the
    /// cached entry and skip the caller's decoder; misses invoke the
    /// `decoder` closure, insert the result, and paint.
    ///
    /// **Default impl** delegates: it invokes `decoder` directly and
    /// paints the result (cache-bypass). Non-Skia painters and test
    /// stubs inherit the cache-bypass path with no behavioral change.
    ///
    /// The `Image` widget paints through this method, so the per-window
    /// persistent `WindowPainterState` retains the LRU across
    /// frames.
    /// `openapp_widgets::Avatar`'s internal Image composition (the
    /// Avatar/Image composition) routes through this method
    /// transitively. The widget-showcase entries for `Avatar` exercise
    /// the cache-hit path on the second frame (the
    /// reachability witness).
    fn draw_image_cached(
        &mut self,
        _key: ImageHash,
        decoder: &dyn Fn() -> Result<Image, ImageDecodeError>,
        dst: Rect,
    ) {
        // Default: invoke decoder directly + paint (cache-bypass).
        // Non-Skia painters and test stubs degenerate to one decode per
        // call — observably equivalent to draw_image with the
        // freshly-decoded handle. The error case maps to a no-op paint
        // (the placeholder image is what gets drawn anyway since its
        // `skia: None` field short-circuits the Skia draw call).
        let img = decoder().unwrap_or_else(|_| Image::default());
        self.draw_image(&img, dst);
    }

    /// Push a transparent compositing layer with the given opacity.
    /// Pair with [`Painter::pop_layer`].
    fn push_layer(&mut self, opacity: f32);

    /// Pop a layer pushed by [`Painter::push_layer`].
    fn pop_layer(&mut self);

    /// Draw a drop shadow underneath `path`.
    fn draw_shadow(&mut self, path: &Path, shadow: &Shadow);

    /// **C1 (runtime-effect fill).** Fill an axis-aligned `rect` by evaluating
    /// a small custom Skia **SkSL shader** per pixel, with the per-call uniforms
    /// carried by `params` (see [`EffectParams`]).
    ///
    /// This is the generic runtime-effect substrate — a rect filled through a
    /// caller-supplied shader with per-call uniforms. The disk-treemap example's
    /// per-rect cushion shading (a parabolic surface light) is the first
    /// consumer, but nothing in this op is cushion-specific.
    ///
    /// # Backend behavior
    ///
    /// - The Skia backend (the `SkiaTarget` blanket in
    ///   `crate::skia`) compiles `params.sksl` **once per distinct source**
    ///   through a per-window [`crate::EffectCache`] (a failing compile is
    ///   reported once via [`crate::PaintError::ShaderCompilation`], never
    ///   cached, never per-frame spam) and draws the rect with the resulting
    ///   runtime shader; on a compile failure or a uniform-block size mismatch
    ///   it degrades to the [`EffectParams::fallback`] solid fill.
    /// - This **object-safe default** — for non-Skia painters and recording
    ///   stubs — fills the rect with [`EffectParams::fallback`] via
    ///   [`Painter::fill_rect`]. It is a **visible, representative** fill, NOT a
    ///   silent no-op (mirroring the material opaque-fallback safe
    ///   floor and the gradient base-color degrade): a backend that cannot run a
    ///   custom shader still renders a colored rect.
    /// - Recording painters (canonically the `test_support` `MockPainter`)
    ///   override this to capture the op verbatim so headless tests can assert
    ///   that a runtime effect — not a plain fill — was issued.
    ///
    /// Object-safe: non-generic, no `where Self: Sized` — callable through
    /// `&mut dyn Painter` (the `PaintCtx` surface).
    fn fill_rect_effect(&mut self, rect: Rect, params: &EffectParams) {
        // Visible fallback safe floor (NOT a silent no-op): fill with the
        // params' fallback solid color. The Skia blanket overrides this to
        // compile + run the SkSL; recording painters override to capture it.
        self.fill_rect(rect, &Paint::Solid(params.fallback));
    }

    /// Test-only immutable image already resolved by the actual cache call. No decode or LRU mutation.
    #[cfg(any(feature = "__test-support", all(test, feature = "skia")))]
    fn cached_image_for_test(&mut self, _key: ImageHash) -> Option<Image> {
        None
    }

    /// Test-only actual backend matrix, clip envelope and save-depth metadata.
    /// This returns owned data, never a canvas, frame or callback.
    #[cfg(any(feature = "__test-support", all(test, feature = "skia")))]
    fn native_geometry_for_test(&mut self) -> Option<crate::test_support::NativeGeometry> {
        None
    }

    /// **Outcome-trace surface.** Cumulative glyph count emitted
    /// by `draw_paragraph` calls since this painter was constructed.
    ///
    /// The widget runtime samples this before and after each
    /// `Renderable::paint` call to attribute per-widget glyph emission
    /// to the `widget::paint` outcome-trace event.
    ///
    /// Default impl returns `0` so non-Skia painters and test stubs
    /// don't have to track counters; the canonical Skia raster
    /// painter (the `SkiaPainter` type, gated behind the `skia`
    /// feature) overrides this to return the running counter value.
    fn glyph_count_since_frame_start(&self) -> u32 {
        0
    }

    /// **Outcome-trace surface.** Cumulative fill-pixel count
    /// (sum of `rect.area().ceil() as u64` across `fill_*` /
    /// `draw_paragraph` calls) since this painter was constructed.
    ///
    /// Used in tandem with [`Self::glyph_count_since_frame_start`] to
    /// detect "invisible widget" silent-render-failure regressions.
    ///
    /// Default impl returns `0` so non-Skia painters and test stubs
    /// don't have to track counters; the canonical Skia raster
    /// painter (the `SkiaPainter` type, gated behind the `skia`
    /// feature) overrides this to return the running counter value.
    fn fill_pixel_count_since_frame_start(&self) -> u64 {
        0
    }

    /// **Partial-repaint companion.** Fill the painter's current
    /// active clip region with `color`, in source-replace mode.
    ///
    /// On the Skia backend this maps to `canvas.clear(color)`, which
    /// per skia-safe 0.93's `Canvas::clear` doc "Fills clip with color
    /// `color` using `BlendMode::Src`" — replacing every pixel inside
    /// the active clip with the given color, ignoring any prior
    /// content there. The default impl is a **no-op**: non-Skia
    /// painters and test stubs that don't track pixels degrade
    /// gracefully (the caller's downstream draws still emit; the
    /// initial pixel state is implementation-defined).
    ///
    /// **Why this exists separately from `fill_rect`.** `fill_rect`
    /// draws a rectangle of pixels — it does NOT replace pixels
    /// outside its rect AND it respects blend modes. The clear path
    /// must (a) cover the entire active clip without needing to know
    /// the clip's extent and (b) use source-replace so the prior
    /// frame's pixels are overwritten cleanly. The two cannot share
    /// implementation on Skia.
    ///
    /// **Partial-repaint usage pattern.** The
    /// Runtime applies the multi-clip BEFORE calling
    /// this method so the clear AND the subsequent widget paints are
    /// both restricted to the damage region. Outside the damage
    /// region, the canvas retains the previous frame's pixels (the
    /// persistent `RasterSurface` cross-frame contract). When no damage
    /// tracking is active,
    /// this method is called BEFORE applying any clip, so it clears
    /// the entire canvas.
    fn clear_active_clip(&mut self, _color: crate::Color) {
        // Default: no-op. Test stubs and non-Skia painters degenerate
        // to "implementation-defined initial pixel state".
    }

    /// **Damage-rect multi-clip path.** Apply a damage-rect set as
    /// the active canvas clip — the union of `rects` becomes the
    /// painter's clipped region; pixels outside this union are NOT
    /// painted on subsequent draw calls.
    ///
    /// Pair with [`Painter::save`] / [`Painter::restore`] so the multi-
    /// clip's effects are scoped to one paint pass:
    ///
    /// ```text
    /// painter.save();
    /// painter.clip_to_damage_rects(&damage_rects);
    /// // ... widget paint walk ...
    /// painter.restore();
    /// ```
    ///
    /// The Skia override (`SkiaPainter::clip_to_damage_rects`) builds a
    /// single `SkPath` via `add_rect` per disjoint region and calls
    /// `canvas.clip_path(&path, ClipOp::Intersect, true)` so the
    /// resulting clip composes correctly with the baseline whole-canvas
    /// clip from `begin_frame_into`. The default impl is a **no-op**
    /// (non-Skia painters degenerate to whole-canvas paint, preserving
    /// compatibility for callers
    /// that don't drive damage tracking).
    ///
    /// **Semantics of `rects`.** A non-empty slice means "clip to the
    /// union of these disjoint rectangles" (one SkPath with multiple
    /// `add_rect` calls). An empty slice is a documented no-op:
    /// callers wanting "no damage = skip paint entirely" should not
    /// invoke this method at all; callers wanting full-repaint should
    /// pass either an empty slice (no-op, falls back to baseline clip)
    /// or skip the call. The full-repaint path is encoded by the
    /// caller's decision NOT to call this method, NOT by passing
    /// `&[Rect::ZERO]`.
    fn clip_to_damage_rects(&mut self, _rects: &[openapp_geo::Rect]) {
        // Default: no-op. Phase 1.x callers and non-Skia painters
        // degenerate to whole-canvas paint.
    }

    /// `true` ⟺ the target retains the previous frame's pixels outside the
    /// damage region — the precondition for partial repaint. `false` (e.g. a
    /// fresh rotating GPU drawable that is fully cleared each frame) forces a
    /// full-tree repaint.
    ///
    /// **Why this gates partial-repaint ENGAGEMENT (RC1).** Partial repaint
    /// (damage-clip + per-widget `skip_self` + steady-idle skip) is only
    /// correct when the render target keeps the pixels OUTSIDE the damage
    /// region from the previous frame. That holds for the softbuffer raster
    /// backend (`SkiaPainter`, a persistent `RasterSurface`) but is FALSE for
    /// a GPU target that draws straight into a freshly acquired swap-chain
    /// image, which retains nothing and is cleared every frame. On such a target a
    /// damage-clipped / idle-skipped frame leaves everything outside the
    /// damage rect at the clear color — the white-typing-flash bug. The
    /// runtime ANDs this into its partial-repaint gate so a non-retaining
    /// target full-walks every frame (cheap on the GPU).
    ///
    /// Default `true` keeps every existing `Painter` impl (and the softbuffer
    /// arm) byte-unchanged — partial repaint engages exactly as before.
    fn target_retains_content(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Test-only painter that records save/restore depth and is a no-op
    /// for everything else. Object-safety witness for the `Painter` trait.
    struct NoopPainter {
        save_depth: u32,
    }

    impl crate::painter::sealed::Painter for NoopPainter {}
    impl Painter for NoopPainter {
        fn save(&mut self) {
            self.save_depth += 1;
        }
        fn restore(&mut self) {
            self.save_depth = self.save_depth.saturating_sub(1);
        }
        fn translate(&mut self, _: f32, _: f32) {}
        fn scale(&mut self, _: f32, _: f32) {}
        fn rotate(&mut self, _: f32) {}
        fn clip_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
        fn clip_rrect(
            &mut self,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            _: f32,
        ) {
        }
        fn fill_rect(
            &mut self,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            _: &Paint,
        ) {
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
            _: &dyn Paragraph,
            _: openapp_geo::space::Point<openapp_geo::space::Committed>,
        ) {
        }
        fn draw_image(
            &mut self,
            _: &Image,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
        fn push_layer(&mut self, _: f32) {}
        fn pop_layer(&mut self) {}
        fn draw_shadow(&mut self, _: &Path, _: &Shadow) {}
        // skia_scope: take the default — returns None.
    }

    /// Object-safety witness AND regression check for the hand-paired
    /// `save`/`restore` state-stack contract.
    ///
    /// The `with_save<R>` generic
    /// method has `where Self: Sized`, which keeps the trait callable
    /// through `&mut dyn Painter`. If the bound were dropped,
    /// the `&mut dyn Painter` coercion below would not compile and
    /// this test would fail to build.
    ///
    /// The save/restore pairing is asserted by the post-block
    /// `save_depth == 0` check: `save` increments to 1, the matching
    /// `restore` brings it back to 0.
    #[test]
    fn painter_trait_is_object_safe() {
        let mut p = NoopPainter { save_depth: 0 };

        // Coerce to a trait object — the load-bearing line. If
        // `Painter` lost object safety, this would not compile.
        let dyn_p: &mut dyn Painter = &mut p;

        // Hand-paired save/restore through the trait object — the one
        // blessed bracketing path now that the `enter_save`/`SaveScope`
        // hatch is retired.
        dyn_p.save();
        dyn_p.restore();

        // P1.9.3 extension: witness that `draw_paragraph_cached`
        // (the new trait method introduced by QW3) is callable
        // through `&mut dyn Painter`. `Arc<dyn Paragraph>` is
        // `Sized` (the `Arc` wrapper itself is — only `dyn Paragraph`
        // inside is unsized) so the trait method has no
        // `where Self: Sized` bound and stays object-safe. If a
        // future maker accidentally drops the property — e.g. by
        // adding a generic parameter or returning `Self` — this
        // line stops compiling and the verifier escalates per the
        // P1.9.3 staff amendment 3.
        struct DefaultParagraph;
        impl crate::__private::ParagraphSeal for DefaultParagraph {}
        impl Paragraph for DefaultParagraph {
            fn intrinsic_size(&self) -> openapp_geo::Size {
                openapp_geo::Size::default()
            }
            fn record(&self, _: &mut crate::ParagraphRecorder) {}
        }
        let para: std::sync::Arc<dyn Paragraph> = std::sync::Arc::new(DefaultParagraph);
        dyn_p.draw_paragraph_cached(para, Point::new(0.0, 0.0));

        assert_eq!(
            p.save_depth, 0,
            "hand-paired save/restore must balance (save_depth back to 0)"
        );
    }

    /// Painter that tracks the current transform matrix by composing the
    /// primitive transform ops. It does NOT override `concat`, so it
    /// exercises the trait's DEFAULT TRS-decomposition body.
    struct CtmPainter {
        ctm: Affine,
    }

    impl crate::painter::sealed::Painter for CtmPainter {}
    impl Painter for CtmPainter {
        fn save(&mut self) {}
        fn restore(&mut self) {}
        fn translate(&mut self, dx: f32, dy: f32) {
            self.ctm = self.ctm.compose(Affine::translate(dx, dy));
        }
        fn scale(&mut self, sx: f32, sy: f32) {
            self.ctm = self.ctm.compose(Affine::scale(sx, sy));
        }
        fn rotate(&mut self, radians: f32) {
            self.ctm = self.ctm.compose(Affine::rotate(radians));
        }
        // `concat` intentionally NOT overridden — inherit the default.
        fn clip_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
        fn clip_rrect(
            &mut self,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            _: f32,
        ) {
        }
        fn fill_rect(
            &mut self,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            _: &Paint,
        ) {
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
            _: &dyn Paragraph,
            _: openapp_geo::space::Point<openapp_geo::space::Committed>,
        ) {
        }
        fn draw_image(
            &mut self,
            _: &Image,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
        fn push_layer(&mut self, _: f32) {}
        fn pop_layer(&mut self) {}
        fn draw_shadow(&mut self, _: &Path, _: &Shadow) {}
    }

    /// The default `concat` decomposition reproduces any NON-SHEARED affine
    /// (orthogonal column basis — i.e. translate ∘ rotate ∘ scale, which is
    /// every transform the scene graph produces) exactly.
    #[test]
    fn default_concat_reproduces_non_sheared_affine() {
        // translate(7,-4) ∘ rotate(0.6 rad) ∘ scale(2,3): a non-trivial
        // transform with translation, rotation, AND non-uniform scale.
        let m = Affine::translate(7.0, -4.0)
            .compose(Affine::rotate(0.6))
            .compose(Affine::scale(2.0, 3.0));

        let mut p = CtmPainter {
            ctm: Affine::IDENTITY,
        };
        p.concat(m);

        let got = p.ctm.as_array();
        let want = m.as_array();
        for (i, (g, w)) in got.iter().zip(want.iter()).enumerate() {
            assert!(
                (g - w).abs() < 1e-4,
                "default concat must reproduce a non-sheared affine exactly; \
                 component[{i}] got {g}, want {w} (full: got {got:?}, want {want:?})"
            );
        }
    }

    /// A pure y-scale has a degenerate x-basis after rotation extraction
    /// (`a = b = 0` would divide by a zero `sx`); the default's fallback must
    /// still carry the scale rather than producing NaN.
    #[test]
    fn default_concat_handles_zero_x_basis() {
        // [a,b,c,d,e,f] = [0, 0, 0, 4, 0, 0] — a singular-ish linear part with
        // a == b == 0 (the `sx ≈ 0` branch). Must not yield NaN.
        let m = Affine::from_array([0.0, 0.0, 0.0, 4.0, 0.0, 0.0]);
        let mut p = CtmPainter {
            ctm: Affine::IDENTITY,
        };
        p.concat(m);
        assert!(
            p.ctm.as_array().iter().all(|c| c.is_finite()),
            "default concat must not produce NaN/inf on a degenerate x-basis; \
             got {:?}",
            p.ctm.as_array()
        );
    }

    /// The default `concat` must reproduce a **sheared** affine
    /// exactly, matching `SkiaPainter::concat` (a single `Canvas::concat`).
    /// A translate·rotate·scale decomposition CANNOT express shear, so this
    /// pins the SVD-style (rotate·scale·rotate) decomposition the default
    /// now uses. Before the fix the default silently collapsed a pure
    /// horizontal shear to the identity (shear term `c` dropped), so a
    /// sheared `Widget::transform` diverged between MockPainter/golden runs
    /// and the production Skia backend.
    #[test]
    fn default_concat_reproduces_sheared_affine() {
        // Pure horizontal shear `x' = x + k·y` — array [1, 0, k, 1, 0, 0],
        // determinant 1, no rotation or scale. The old TRS default extracts
        // θ = atan2(0,1) = 0, sx = 1, sy = det/sx = 1 → identity, dropping k.
        let k = 0.75_f32;
        let sheared = Affine::from_array([1.0, 0.0, k, 1.0, 0.0, 0.0]);
        let mut p = CtmPainter {
            ctm: Affine::IDENTITY,
        };
        p.concat(sheared);

        let got = p.ctm.as_array();
        let want = sheared.as_array();
        for (i, (g, w)) in got.iter().zip(want.iter()).enumerate() {
            assert!(
                (g - w).abs() < 1e-4,
                "default concat must reproduce a sheared affine exactly; \
                 component[{i}] got {g}, want {w} (full: got {got:?}, want {want:?})"
            );
        }
    }

    /// Edge — a general affine carrying translation, rotation,
    /// non-uniform scale AND shear together must round-trip through the
    /// default decomposition (the SVD path must not regress the composite
    /// case, and must carry the shear component the TRS path dropped).
    #[test]
    fn default_concat_reproduces_general_sheared_affine() {
        // translate(10,20) ∘ rotate(0.4) ∘ scale(1.5,0.8) ∘ shear(0.6).
        let m = Affine::translate(10.0, 20.0)
            .compose(Affine::rotate(0.4))
            .compose(Affine::scale(1.5, 0.8))
            .compose(Affine::from_array([1.0, 0.0, 0.6, 1.0, 0.0, 0.0]));
        let mut p = CtmPainter {
            ctm: Affine::IDENTITY,
        };
        p.concat(m);

        let got = p.ctm.as_array();
        let want = m.as_array();
        for (i, (g, w)) in got.iter().zip(want.iter()).enumerate() {
            assert!(
                (g - w).abs() < 1e-4,
                "default concat must reproduce a general sheared affine exactly; \
                 component[{i}] got {g}, want {w} (full: got {got:?}, want {want:?})"
            );
        }
    }

    /// Edge — a reflection (negative determinant) must round-trip:
    /// the SVD decomposition absorbs the reflection into a negative `sy`.
    #[test]
    fn default_concat_reproduces_reflection() {
        // [a,b,c,d,e,f] = [2, 0, 0, -3, 0, 0] — a mirror + non-uniform scale,
        // det = -6 < 0.
        let m = Affine::from_array([2.0, 0.0, 0.0, -3.0, 0.0, 0.0]);
        let mut p = CtmPainter {
            ctm: Affine::IDENTITY,
        };
        p.concat(m);
        let got = p.ctm.as_array();
        let want = m.as_array();
        for (i, (g, w)) in got.iter().zip(want.iter()).enumerate() {
            assert!(
                (g - w).abs() < 1e-4,
                "default concat must reproduce a reflection exactly; \
                 component[{i}] got {g}, want {w} (full: got {got:?}, want {want:?})"
            );
        }
    }
}
