//! [`ImageWidget`] — displays a decoded image.
//!
//! The widget paints a lazily decoded image (through
//! [`openapp_paint::ImageCache`]) into an [`ImageFit`]-aware destination rect.
//!
//! ## API shape
//!
//! ```text
//! pub fn image(source: impl Into<MaybeSignal<ImageSource>>) -> ImageWidget;
//!
//! pub struct ImageWidget { /* ... */ }
//!
//! impl ImageWidget {
//!     pub fn new(source: impl Into<MaybeSignal<ImageSource>>) -> Self;
//!     pub fn fit(self, fit: ImageFit) -> Self;
//!     pub fn alignment(self, alignment: Alignment) -> Self;
//!     // The image's natural size and its loading / failure state, read-only.
//!     pub fn metadata_signal(&self) -> ReadSignal<ImageMetadata>;
//!     // The image as the content of a pannable, zoomable scene view.
//!     pub fn into_scene(self) -> SceneView<WidgetSceneNode>;
//! }
//! // CARD A9 — `.opacity(..)` / `.corner_radius(..)` (and `.cursor(..)`, the
//! // whole PROPERTIES vocabulary) come from the `Styled` trait, each taking
//! // `impl Into<MaybeSignal<T>>`, over the one style storage:
//! impl Styleable for ImageWidget { /* two accessors over `slots` + `supports` */ }
//! ```
//!
//! ## `ImageFit` semantics
//!
//! - `Fill` — stretch to fill destination; aspect ratio NOT preserved.
//! - `Contain` — scale to fit entirely; letterbox on minor axis;
//!   aspect ratio preserved; alignment positions content within
//!   letterbox.
//! - `Cover` — scale to cover entirely; crop overflow on major axis;
//!   aspect ratio preserved; alignment ignored (no empty space).
//! - `ScaleDown` — behaves as `Contain` if image is larger than
//!   destination; otherwise renders at native size centered.
//!
//! ## Production caller seam
//!
//! `ImageWidget::paint()` consults [`openapp_paint::ImageCache`] via the
//! [`openapp_paint::Painter::draw_image_cached`] trait method. The
//! per-window [`openapp_paint::WindowPainterState`] retains the LRU
//! across frames so steady-state Avatar / ImageWidget renders hit the cache.

use std::cell::RefCell;

use openapp_signals::{guarded_root_effect, EffectHandle, Signal, SignalSetFallback};

#[cfg(test)]
use openapp_geo::Rect;
use openapp_geo::{Alignment, Insets, Size, WidgetId};
use openapp_paint::{ImageHash, ImageSource, Paint};
use openapp_style::{StyleProps, StyleSlots, StyleTarget, Styleable};
use openapp_widget::{MaybeSignal, PaintCtx, Renderable, Widget};

use crate::url_image_loader::{
    leased_url_image_state, request_url_image, UrlImageLease, UrlImageState,
};

/// ImageWidget-fit policy controlling how the rendered image scales relative
/// to the destination rect.
///
/// `#[non_exhaustive]` per the workspace's enum-stability convention.
/// See the module rustdoc above for per-variant semantics; the
/// destination-rect computation routes through an internal
/// `fit_dest_rect` helper.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImageFit {
    /// Stretch image to fill destination rect exactly. Aspect ratio
    /// NOT preserved.
    Fill,
    /// Scale uniformly so image fits entirely within destination;
    /// letterbox on the minor axis. Aspect ratio preserved.
    #[default]
    Contain,
    /// Scale uniformly so image covers destination entirely; crop
    /// overflow on the major axis. Aspect ratio preserved. An explicit
    /// crop choice for Avatar / hero-image use cases.
    Cover,
    /// Behaves as `Contain` if image is larger than destination;
    /// otherwise renders at native size centered.
    ScaleDown,
}

/// Bitmap image widget.
///
/// The widget reads the [`ImageSource`] supplied at construction,
/// probes native dimensions before layout and rasterizes lazily through
/// [`openapp_paint::ImageCache`] on first paint
/// (via [`openapp_paint::Painter::draw_image_cached`]), and renders
/// into the destination rect according to [`ImageFit`] +
/// [`Alignment`] inside the padded content box. Background, border and shadow
/// decorate the outer box; `.opacity(..)` fades both the image and its chrome
/// (the runtime composites the node as one group layer).
/// Fixed sizing constrains the outer box; native metadata describes content
/// before padding. Typography properties are not consumed.
///
/// ## Theme cascade discipline
///
/// `paint()` reads `ctx.theme.*` per paint — there is no
/// construction-time theme capture. Hardcoded color literals are
/// avoided in the paint body; the `corner_radius` default is `0.0`
/// (sharp corners) and consumers compose the widget with explicit
/// `.corner_radius(r)` for rounded shapes (Avatar's internal ImageWidget
/// composition supplies the shape-derived radius).
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct ImageWidget {
    length_context: crate::typography::LengthContext,
    sizing: openapp_widget::LayoutStyle,
    /// Coherent source identity, metadata and current async image. The owned
    /// effect switches dependencies with the source, so stale completions
    /// cannot resize or repaint a replacement image.
    content: Signal<ImageContent>,
    metadata: Signal<ImageMetadata>,
    _source_effect: EffectHandle,
    /// ImageWidget-fit policy. Default [`ImageFit::Contain`].
    fit: ImageFit,
    /// Alignment within letterbox region (Contain / ScaleDown only).
    /// Default [`Alignment::Center`].
    alignment: Alignment,
    /// **The ONE style storage** (there are no ad-hoc `opacity` /
    /// `corner_radius` fields). `.opacity(..)` /
    /// `.corner_radius(..)` — plus the whole property vocabulary, and
    /// `.cursor(..)` — are the `Styled` builders over it. The box it paints
    /// (fill, padding, border, radius, shadow) resolves through the one
    /// resolver, subscribing at paint so a `set()` repaints. `opacity` is NOT
    /// read here: like every widget's, it is the node's group opacity,
    /// composited by the runtime.
    slots: StyleSlots<StyleProps>,
    /// Last painted halo, retained so removing or shrinking a shadow erases its old pixels.
    chrome: openapp_widget::SurfacePaintState,
    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,
}

/// House free fn — equivalent to [`ImageWidget::new`]. Shipped per the house
/// free-fn convention.
pub fn image(source: impl Into<MaybeSignal<ImageSource>>) -> ImageWidget {
    ImageWidget::new(source)
}

/// Read-only phase of the existing Image source binding.
///
/// `Loading` until the source decodes, then `Ready`, or `Failed` with the reason; read it from an image's metadata signal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImageLoadState {
    /// The current asynchronous source has not completed.
    Loading,
    /// Native dimensions are available and the source is ready for painting.
    Ready,
    /// Loading/decoding failed for the current source.
    Failed(String),
}
/// Coherent metadata for the current source. Pixel dimensions exclude widget
/// padding/borders and are unscaled by the window's device scale.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ImageMetadata {
    /// Current source identity, useful for discarding work for a replaced image.
    pub source_key: ImageHash,
    /// Positive native image dimensions, when available.
    pub natural_size: Option<Size>,
    /// Loading, ready or failure from the existing source owner.
    pub state: ImageLoadState,
}
#[derive(Clone)]
struct ImageContent {
    source: ImageSource,
    url_image: Option<openapp_paint::Image>,
}

fn resolve_image_source(
    source: ImageSource,
    lease: &RefCell<Option<UrlImageLease>>,
) -> (ImageContent, ImageMetadata) {
    let key = ImageHash::from_source(&source);
    let (native, url_image, state) = if matches!(&source, ImageSource::Url(_)) {
        let (state, current_lease) = leased_url_image_state(&source);
        *lease.borrow_mut() = Some(current_lease);
        match state {
            UrlImageState::Ready(image) => {
                let native = Size {
                    width: image.width() as f32,
                    height: image.height() as f32,
                };
                (Some(native), Some(image), ImageLoadState::Ready)
            }
            UrlImageState::Loading => (None, None, ImageLoadState::Loading),
            UrlImageState::Failed(error) => (None, None, ImageLoadState::Failed(error)),
        }
    } else {
        lease.borrow_mut().take();
        let native = source.dimensions();
        let state = if native.is_some() {
            ImageLoadState::Ready
        } else {
            ImageLoadState::Failed(crate::bundled_i18n::tr!("image-source-failed").into_owned())
        };
        (native, None, state)
    };
    (
        ImageContent { source, url_image },
        ImageMetadata {
            source_key: key,
            natural_size: native,
            state,
        },
    )
}

/// The file watch a `Path` source follows under `hot-reload`.
#[cfg(feature = "hot-reload")]
type FileWatch = RefCell<
    Option<(
        std::path::PathBuf,
        openapp_signals::ReadSignal<openapp_style::ImageHandle>,
    )>,
>;

/// Under `hot-reload`, a `Path` source follows its file: the shared watch's
/// decoded image stands in for the path, and every save is a fresh image
/// (a fresh cache key), so the widget re-measures and repaints. The watch
/// is held here and ends with the widget, or when the source moves off the
/// path. A file that cannot be watched or decoded stays a plain `Path`
/// source (painted, or not, exactly as without `hot-reload`).
#[cfg(feature = "hot-reload")]
fn follow_file(source: ImageSource, watch: &FileWatch) -> ImageSource {
    let ImageSource::Path(path) = &source else {
        watch.borrow_mut().take();
        return source;
    };
    let mut watch = watch.borrow_mut();
    if watch.as_ref().is_none_or(|(watched, _)| watched != path) {
        *watch = openapp_style::watched_image(path)
            .ok()
            .map(|image| (path.clone(), image));
    }
    match watch.as_ref() {
        Some((_, image)) => ImageSource::Image(image.get().image().clone()),
        None => source,
    }
}

/// Geometry reads own the request boundary; painting never kicks a load or
/// writes intrinsic metadata. Repeated reads are deduplicated by the cache.
fn image_content_for_layout(content: &Signal<ImageContent>) -> ImageContent {
    let current = content.get();
    if matches!(&current.source, ImageSource::Url(_)) {
        request_url_image(&current.source);
    }
    current
}

impl ImageWidget {
    /// Construct a new ImageWidget widget from the given source.
    ///
    /// Static or reactive source. Static metadata is probed immediately; a URL
    /// request starts at first layout with the app's chosen executor. Pixel decoding routes through
    /// [`openapp_paint::ImageCache::get_or_decode`] consulted via
    /// [`openapp_paint::Painter::draw_image_cached`]. On decode
    /// failure the widget renders nothing (there is no "broken image"
    /// placeholder).
    pub fn new(source: impl Into<MaybeSignal<ImageSource>>) -> Self {
        let source = source.into();
        let lease = RefCell::new(None);
        // Only the owned effect may read URL state. Reading it here would
        // subscribe an enclosing reactive builder and rebuild it on arrival.
        let initial = source.peek();
        let metadata = Signal::new(ImageMetadata {
            source_key: ImageHash::from_source(&initial),
            natural_size: None,
            state: ImageLoadState::Loading,
        });
        let content = Signal::new(ImageContent {
            source: initial,
            url_image: None,
        });
        let sink = content.clone();
        let meta_sink = metadata.clone();
        #[cfg(feature = "hot-reload")]
        let watch = RefCell::new(None);
        let source_effect = guarded_root_effect(move || {
            let source = source.get();
            #[cfg(feature = "hot-reload")]
            let source = follow_file(source, &watch);
            let (content, next_metadata) = resolve_image_source(source, &lease);
            // Both writes complete in this source effect before the runtime
            // runs dependent effects or paints the new source.
            sink.set(content);
            meta_sink.set_if_changed(next_metadata);
        });
        Self {
            length_context: Default::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            content,
            metadata,
            _source_effect: source_effect,
            fit: ImageFit::default(),
            alignment: Alignment::default(),
            slots: StyleSlots::default(),
            chrome: Default::default(),
            ax: openapp_widget::AxDecl::default(),
        }
    }

    /// Observe current dimensions and loading/failure without starting another
    /// loader, retaining another URL entry or exposing a writable signal.
    pub fn metadata_signal(&self) -> openapp_signals::ReadSignal<ImageMetadata> {
        self.metadata.read_only()
    }

    /// Compose this Image with the generic single-widget scene adapter. Source
    /// pixels define scene units; bounds update through the existing source
    /// metadata when loading completes or the source changes. Starts fitted.
    /// For pixel inspection keep Image padding/borders outside the scene content.
    pub fn into_scene(self) -> openapp_scene::SceneView<openapp_scene::WidgetSceneNode> {
        let metadata = self.metadata_signal();
        let bounds = openapp_signals::MaybeSignal::computed(move || {
            let size = metadata.get().natural_size.unwrap_or_default();
            openapp_geo::space::Rect::new(0., 0., size.width, size.height)
        });
        openapp_scene::scene_view(self, bounds).gestures(
            openapp_scene::ViewportGestures::default()
                .rotate_gesture(true)
                .zoom_bounds(openapp_scene::ZoomBounds::new(0.001, 64.)),
        )
    }

    /// The declared border and padding bands, read for layout.
    fn box_insets(&self) -> openapp_geo::BoxInsets {
        let resolved = crate::pseudo_state_paint::resolve_declared_for_layout(
            &self.length_context.cascade(),
            &self.slots,
        );
        openapp_geo::BoxInsets::new(resolved.declared_border().insets(), resolved.padding)
    }

    /// Set the image-fit policy (see [`ImageFit`]). Default `Contain`.
    pub fn fit(mut self, fit: ImageFit) -> Self {
        self.fit = fit;
        self
    }

    /// Set the alignment of rendered content within any letterbox /
    /// empty space produced by `ImageFit::Contain` or
    /// `ImageFit::ScaleDown`. Ignored for `ImageFit::Fill` /
    /// `ImageFit::Cover` (no empty space to align within). A logical
    /// `Start*` / `End*` anchors at the reading start / end of the window's
    /// direction.
    pub fn alignment(mut self, alignment: Alignment) -> Self {
        self.alignment = alignment;
        self
    }

    // CARD A9 — `.opacity(..)` / `.corner_radius(..)` are now the `Styled`
    // trait's default builders over `self.slots` (same `impl Into<MaybeSignal<T>>`
    // signature, same names — no capability regression), not inherent methods.
    // The 38-ad-hoc-copies-REPLACED-not-aliased doctrine: an inherent method
    // here would SHADOW the trait method and make `.cursor(..)` et al. the only
    // reachable trait builders. See `impl Styleable for ImageWidget` below.
}

/// Compute the destination rect for `image_size` rendered into `dest`
/// under `fit` + `alignment` (the `ImageFit` semantics in the module docs).
/// Pure function — exposed for the
/// `image_decode_bytes_path_url_variants.rs` ship-gate.
pub(crate) fn fit_dest_rect<S>(
    fit: ImageFit,
    alignment: Alignment,
    direction: openapp_geo::LayoutDirection,
    image_size: Size,
    dest: openapp_geo::space::Rect<S>,
) -> openapp_geo::space::Rect<S> {
    // Degenerate cases first — zero-size dest or image is a no-op.
    if dest.size.width <= 0.0 || dest.size.height <= 0.0 {
        return dest;
    }
    if image_size.width <= 0.0 || image_size.height <= 0.0 {
        return dest;
    }
    let dw = dest.size.width;
    let dh = dest.size.height;
    let iw = image_size.width;
    let ih = image_size.height;
    let (rendered_w, rendered_h) = match fit {
        ImageFit::Fill => (dw, dh),
        ImageFit::Contain => {
            // Scale uniformly so image fits entirely within destination.
            let size =
                openapp_geo::fit_intrinsic_size(image_size, dest.size, false).unwrap_or_default();
            (size.width, size.height)
        }
        ImageFit::Cover => {
            // Scale uniformly so image covers destination entirely.
            let scale = (dw / iw).max(dh / ih);
            (iw * scale, ih * scale)
        }
        ImageFit::ScaleDown => {
            // Contain if image is larger than dest; otherwise native.
            let size =
                openapp_geo::fit_intrinsic_size(image_size, dest.size, true).unwrap_or_default();
            (size.width, size.height)
        }
    };
    // Alignment: only meaningful for Contain / ScaleDown (Fill and Cover
    // ignore alignment per the card spec). For Cover the rendered_w/h
    // may exceed dest; the rendered rect is anchored at dest origin and
    // the parent's clip is responsible for the crop. For Contain /
    // ScaleDown the alignment positions the rendered rect within dest.
    let (ox, oy) = match fit {
        ImageFit::Fill => (dest.origin.x, dest.origin.y),
        ImageFit::Cover => {
            // Center-anchor the over-sized rendering so equal crop on
            // both sides; alignment is ignored.
            let dx = (dw - rendered_w) * 0.5;
            let dy = (dh - rendered_h) * 0.5;
            (dest.origin.x + dx, dest.origin.y + dy)
        }
        ImageFit::Contain | ImageFit::ScaleDown => {
            // `(dest − rendered) × anchor`, at the geo home of the contract.
            let offset = alignment.resolve_directed(
                Size {
                    width: dw,
                    height: dh,
                },
                Size {
                    width: rendered_w,
                    height: rendered_h,
                },
                direction,
            );
            (dest.origin.x + offset.x, dest.origin.y + offset.y)
        }
    };
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(ox, oy),
        size: Size {
            width: rendered_w,
            height: rendered_h,
        },
    }
}

impl Renderable for ImageWidget {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.length_context.capture(&ctx.theme);
        // Theme cascade discipline (INDEX D9): the paint body reads
        // `ctx.theme.*` per paint. ImageWidget's paint flow does NOT consume
        // theme colors (the image is the visual content) but the
        // corner-radius clip respects the cascaded values that the parent
        // (Avatar) computes from `ctx.theme`. SUBSCRIBING `.get()` (P3.6
        // auto-track, NOT `.peek()`) so a bound `corner_radius.set(..)`
        // repaints (the box resolves through the one resolver; an undeclared
        // field is its cascade-reset default). `.opacity(..)` is NOT read here:
        // the runtime composites this node — chrome and image — as ONE group
        // layer at its opacity (`paint_subtree`).
        let resolved = crate::pseudo_state_paint::resolve_declared(&ctx.theme, &self.slots);
        let radius = resolved.corner_radius;
        let background = resolved.fill(ctx.app_theme());
        let border = resolved.border(ctx.app_theme());
        let shadow = resolved.shadow(ctx.app_theme());
        let insets = openapp_geo::BoxInsets::new(border.insets(), resolved.padding);
        let content = insets.content_rect(bounds);
        self.chrome.paint_shadow(ctx, bounds, radius, shadow);
        if !matches!(&background, Paint::Solid(c) if c.a() == 0) {
            ctx.painter.fill_rrect(bounds, radius, &background);
        }
        // Padding clips Cover-mode overflow to the content box; the outer
        // rounded clip continues to bound the bitmap at the box corners. With
        // zero padding the content box IS `bounds`, so the inner rect clip is
        // omitted: a rounded or Cover image emits one save + clip_rrect +
        // restore bracket, never a redundant inner clip. Cover needs the outer
        // clip even at radius zero because its fitted bitmap can exceed bounds.
        let padded = content != bounds;
        let clipped = radius > 0.0 || padded || self.fit == ImageFit::Cover;
        if clipped {
            ctx.painter.save();
            ctx.painter.clip_rrect(bounds, radius);
            if padded {
                ctx.painter.clip_rect(content);
            }
        }

        let content_source = self.content.get();
        // Unknown metadata paints no guessed-ratio bitmap. A successful source
        // publication wakes layout first; painting only fits its solved box.
        let metadata = self.metadata.get();
        if let Some(native) = metadata.natural_size {
            let dest = fit_dest_rect(self.fit, self.alignment, ctx.direction, native, content);
            if let Some(image) = content_source.url_image {
                // Keyed by the picture that arrived, not by its address: the
                // address may give another one later (`invalidate`).
                let key = ImageHash::from_source(&ImageSource::Image(image.clone()));
                let decoder = move || Ok(image.clone());
                ctx.painter.draw_image_cached(key, &decoder, dest);
            } else if !matches!(&content_source.source, ImageSource::Url(_)) {
                let source = content_source.source;
                let decoder = move || source.decode();
                ctx.painter
                    .draw_image_cached(metadata.source_key, &decoder, dest);
            }
        }

        if clipped {
            ctx.painter.restore();
        }
        // Stroke inside the outer box, after the bitmap, so an opaque image
        // cannot cover the border and border changes need no outside damage.
        self.chrome.paint_border(ctx, bounds, radius, border);
    }
}

impl openapp_widget::Sizable for ImageWidget {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

/// CARD A9 / `style-one-storage` — ImageWidget's one style storage; the property
/// builders come with it. It CONSUMES its box (fill, padding, border, corner
/// radius, shadow — through the one resolver), `opacity` (the node's group
/// opacity, composited by the runtime) and the `cursor` (surfaced through
/// [`Widget::style_properties`](openapp_widget::Widget::style_properties)).
/// It paints no outline and resolves no pseudo-state, so those are rejected.
/// Typography properties remain unread because an image renders no text.
impl Styleable for ImageWidget {
    fn style_slots(&self) -> &StyleSlots<StyleProps> {
        &self.slots
    }

    fn style_slots_mut(&mut self) -> &mut StyleSlots<StyleProps> {
        &mut self.slots
    }

    fn supports(&self, target: StyleTarget) -> bool {
        matches!(
            target,
            StyleTarget::Background
                | StyleTarget::Padding
                | StyleTarget::Border
                | StyleTarget::CornerRadius
                | StyleTarget::Shadow
        )
    }
}

/// The shared accessibility builder (`accessibility_hidden`)
/// writes this widget's declaration; the arena reads it once at insert.
impl openapp_widget::Accessible for ImageWidget {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl Widget for ImageWidget {
    fn paint_overflow(&self) -> Insets {
        // A paint-only field: the layout read peeks it (no subscription here).
        let shadow = *crate::pseudo_state_paint::resolve_declared_for_layout(
            &self.length_context.cascade(),
            &self.slots,
        )
        .declared_shadow();
        self.chrome.shadow_reach(&shadow)
    }

    /// focus-outline — the ink outside the bounds RIGHT NOW (the painted
    /// ring / shadow), the skip side of `paint_overflow`'s armed reach.
    fn ink_overflow(&self) -> Insets {
        self.chrome.painted_shadow_reach()
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        self.slots
            .declares_box_geometry()
            .then(openapp_widget::GeometryMount::prepare)
    }

    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.length_context.capture(ctx.theme);
        let resolved = crate::pseudo_state_paint::resolve_declared(ctx.theme, &self.slots);
        self.chrome.prepare_box(
            ctx,
            bounds,
            openapp_geo::BoxInsets::new(resolved.declared_border().insets(), resolved.padding),
            resolved.shadow(ctx.app_theme),
        );
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.slots.base.as_ref()
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        let mut style = openapp_widget::Sizable::into_layout_style(self);
        style
            .max_width
            .get_or_insert(openapp_style::Dimension::Percent(1.0));
        // Adoption reads declaration shape inside the caller's build scope.
        // Resolved geometry below owns the tracked metadata dependency.
        if let Some(native) = self.metadata.peek().natural_size {
            if native.width > 0.0 && native.height > 0.0 {
                style.aspect_ratio = Some(native.width / native.height);
                style.aspect_ratio_insets = Some(self.box_insets().combined().edges());
            }
        }
        style
    }

    fn layout_style_resolved(
        &self,
        _cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        self.length_context.capture(_cascade);
        // Container adoption also reads layout_style. Start work only when the
        // reconciler resolves geometry, after the app has chosen its executor.
        let _ = image_content_for_layout(&self.content);
        self.layout_style().resolve_spacing(&_cascade.spacing)
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {
        // Leaf widget — no children.
    }

    fn type_name(&self) -> &'static str {
        "Image"
    }

    /// Native outer size, independent of the offered width. The engine owns
    /// aspect derivation inside the same reserved box bands used by paint.
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        self.length_context.capture(ctx.theme());
        let content = self.content.clone();
        let metadata = self.metadata.read_only();
        let insets = self.box_insets();
        Some(Box::new(move |_: openapp_widget::MeasureInput| {
            let size = {
                insets.expand({
                    image_content_for_layout(&content);
                    metadata.get().natural_size.unwrap_or_default()
                })
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: size.height,
            })
        }))
    }

    /// AccessKit accessibility-node override.
    ///
    /// Returns `Some(_)` only when a role or name was declared (`Accessible`)
    /// to opt the widget into AT publishing. Mirrors the opt-in shape
    /// of `Button::accessibility` per
    /// `crates/openapp-widgets/src/button.rs:885-902`.
    ///
    /// The published `name` is taken verbatim from
    /// the declared name (no fallback to the [`ImageSource`] path —
    /// see [`ImageWidget::accessibility`] rustdoc). `value` is `None`.
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        // GAPS G14 — opt-in via EITHER a declared role (`Accessible::accessibility_role`) OR the
        // `.accessibility_label(name)` shorthand: publish when a role OR a name
        // was set, defaulting the role to `AxRole::Image` (the informative-
        // image role — alt-texted imagery announces "name, image", not the
        // pre-fix "name, group") when only a name was supplied. A plain
        // `ImageWidget` with no a11y builder still returns `None` — decorative-by-
        // default, the documented dev-supplies-alt-text exception (the
        // P3.7.10 opt-in contract holds; no name auto-derived from the
        // source path).
        if !self.ax.opted_in() {
            return None;
        }
        let role = openapp_a11y::AxRole::Image;
        Some(openapp_widget::AccessibilityNode::new(role))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openapp_geo::Point;

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect {
            origin: Point::new(x, y),
            size: Size {
                width: w,
                height: h,
            },
        }
    }

    fn size(w: f32, h: f32) -> Size {
        Size {
            width: w,
            height: h,
        }
    }

    #[test]
    fn fill_stretches_to_dest_exactly() {
        let dest = rect(0.0, 0.0, 100.0, 50.0);
        let img = size(200.0, 200.0);
        let out = fit_dest_rect(
            ImageFit::Fill,
            Alignment::Center,
            openapp_geo::LayoutDirection::Ltr,
            img,
            dest,
        );
        assert!((out.size.width - 100.0).abs() < f32::EPSILON);
        assert!((out.size.height - 50.0).abs() < f32::EPSILON);
    }

    #[test]
    fn contain_preserves_aspect_ratio_with_letterbox() {
        // 200×100 image into 100×100 dest: scale 0.5 → 100×50 centered.
        let dest = rect(0.0, 0.0, 100.0, 100.0);
        let img = size(200.0, 100.0);
        let out = fit_dest_rect(
            ImageFit::Contain,
            Alignment::Center,
            openapp_geo::LayoutDirection::Ltr,
            img,
            dest,
        );
        assert!((out.size.width - 100.0).abs() < 0.01);
        assert!((out.size.height - 50.0).abs() < 0.01);
        // Centered vertically: origin.y = (100 - 50) * 0.5 = 25.
        assert!((out.origin.y - 25.0).abs() < 0.01);
    }

    #[test]
    fn cover_scales_up_and_crops_overflow() {
        // 200×100 image into 100×100 dest: scale (1.0 vs 0.5) → 1.0,
        // rendered 200×100 anchored to center → origin.x = -50.
        let dest = rect(0.0, 0.0, 100.0, 100.0);
        let img = size(200.0, 100.0);
        let out = fit_dest_rect(
            ImageFit::Cover,
            Alignment::Center,
            openapp_geo::LayoutDirection::Ltr,
            img,
            dest,
        );
        assert!((out.size.width - 200.0).abs() < 0.01);
        assert!((out.size.height - 100.0).abs() < 0.01);
        assert!((out.origin.x + 50.0).abs() < 0.01);
    }

    #[test]
    fn scaledown_uses_native_when_smaller() {
        let dest = rect(0.0, 0.0, 100.0, 100.0);
        let img = size(50.0, 50.0);
        let out = fit_dest_rect(
            ImageFit::ScaleDown,
            Alignment::TopLeft,
            openapp_geo::LayoutDirection::Ltr,
            img,
            dest,
        );
        assert!((out.size.width - 50.0).abs() < f32::EPSILON);
        assert!((out.size.height - 50.0).abs() < f32::EPSILON);
        // TopLeft anchor with rendered 50×50 in 100×100 dest.
        assert!((out.origin.x - 0.0).abs() < f32::EPSILON);
    }

    // ARCHITECTURE.md §3.2 L138-145 — fit_dest_rect geometry. Cover
    // center-anchors and IGNORES alignment (image.rs:295-301): the
    // over-sized rendering must be centered regardless of the Alignment
    // argument, so the parent clip crops equally on both sides. The
    // existing `cover_scales_up_and_crops_overflow` only exercises
    // Alignment::Center, where honoring vs ignoring alignment is
    // indistinguishable; this pins the alignment-ignoring contract.
    #[test]
    fn cover_ignores_alignment() {
        // 200×100 into 100×100 dest → scale max(0.5, 1.0) = 1.0,
        // rendered 200×100, center-anchored → origin.x = -50, origin.y = 0.
        let img = size(200.0, 100.0);
        let dest = rect(0.0, 0.0, 100.0, 100.0);
        let with_top_left = fit_dest_rect(
            ImageFit::Cover,
            Alignment::TopLeft,
            openapp_geo::LayoutDirection::Ltr,
            img,
            dest,
        );
        let with_bottom_right = fit_dest_rect(
            ImageFit::Cover,
            Alignment::BottomRight,
            openapp_geo::LayoutDirection::Ltr,
            img,
            dest,
        );
        // Cover ignores alignment → identical center-anchored origin for
        // ANY alignment. FAILS if Cover routes through alignment_offsets.
        assert!(
            (with_top_left.origin.x + 50.0).abs() < 0.01,
            "Cover must center-anchor (origin.x == -50) regardless of alignment; got {}",
            with_top_left.origin.x
        );
        assert!(
            (with_top_left.origin.y - 0.0).abs() < 0.01,
            "Cover origin.y centered; got {}",
            with_top_left.origin.y
        );
        assert!(
            (with_top_left.origin.x - with_bottom_right.origin.x).abs() < 0.01
                && (with_top_left.origin.y - with_bottom_right.origin.y).abs() < 0.01,
            "Cover origin must be identical for TopLeft and BottomRight (alignment ignored); \
             TopLeft={:?} BottomRight={:?}",
            with_top_left.origin,
            with_bottom_right.origin
        );
    }

    // Cover uses max(scale) (image.rs:275) so the image always covers the
    // dest. FAILS if max is flipped to min.
    #[test]
    fn cover_uses_max_scale() {
        // 100×200 into 100×100 dest → scale max(1.0, 0.5) = 1.0,
        // rendered 100×200, center-anchored → origin.y = (100-200)*0.5 = -50.
        // The min-scale perturbation yields scale 0.5 → rendered 50×100,
        // origin.y = 0.
        let img = size(100.0, 200.0);
        let dest = rect(0.0, 0.0, 100.0, 100.0);
        let out = fit_dest_rect(
            ImageFit::Cover,
            Alignment::Center,
            openapp_geo::LayoutDirection::Ltr,
            img,
            dest,
        );
        assert!(
            (out.size.height - 200.0).abs() < 0.01,
            "Cover must use max-scale (rendered height 200); got {}",
            out.size.height
        );
        assert!(
            (out.origin.y + 50.0).abs() < 0.01,
            "Cover center-anchors the max-scaled height → origin.y == -50; got {}",
            out.origin.y
        );
    }

    // The 9-way Alignment→(ax,ay) table positions Contain's rendered rect
    // within dest (`fit_dest_rect` through `Alignment::resolve`).
    // FAILS if the anchor collapses to (0,0) for all variants.
    #[test]
    fn alignment_table_nine_way() {
        // 100×100 into 200×100 dest → Contain scale min(2.0, 1.0) = 1.0,
        // rendered 100×100, horizontal slack 100 → origin.x = 100 * ax.
        let img = size(100.0, 100.0);
        let dest = rect(0.0, 0.0, 200.0, 100.0);
        // (alignment, expected ax) — left=0.0, center=0.5, right=1.0.
        let cases: [(Alignment, f32); 9] = [
            (Alignment::TopLeft, 0.0),
            (Alignment::CenterLeft, 0.0),
            (Alignment::BottomLeft, 0.0),
            (Alignment::TopCenter, 0.5),
            (Alignment::Center, 0.5),
            (Alignment::BottomCenter, 0.5),
            (Alignment::TopRight, 1.0),
            (Alignment::CenterRight, 1.0),
            (Alignment::BottomRight, 1.0),
        ];
        for (align, ax) in cases {
            let out = fit_dest_rect(
                ImageFit::Contain,
                align,
                openapp_geo::LayoutDirection::Ltr,
                img,
                dest,
            );
            let expected_x = 100.0 * ax; // dest.origin.x (0) + slack(100) * ax
            assert!(
                (out.origin.x - expected_x).abs() < 0.01,
                "Contain origin.x for {:?} must be {} (slack 100 * ax {}); got {}",
                align,
                expected_x,
                ax,
                out.origin.x
            );
        }
    }
}
