//! [`Avatar`] — an image or initials token, in a circle or a rounded square,
//! that stands for a person or an account.
//!
//! The paint body carries the
//! deterministic-color-from-name background, initials fallback,
//! optional image composition via [`crate::ImageWidget`], status indicator
//! overlay and the shape-derived corner radius.
//!
//! ## Surface
//!
//! ```text
//! pub struct Avatar { /* ... */ }
//!
//! impl Avatar {
//!     pub fn new(name: impl Into<MaybeSignal<String>>) -> Self;
//!     pub fn image(self, source: ImageSource) -> Self;
//!     pub fn size(self, size: f32) -> Self;
//!     pub fn shape(self, shape: AvatarShape) -> Self;
//!     pub fn status(self, status: impl Into<MaybeSignal<AvatarStatus>>) -> Self;
//!     pub fn color_seed(self, seed: u64) -> Self;
//!     pub fn tooltip(self, text: impl Into<MaybeSignal<String>>) -> Self;
//!     pub fn clicked(&self) -> Event<()>;   // a one-shot Event, not a callback
//! }
//! pub fn avatar(name: impl Into<MaybeSignal<String>>) -> Avatar;
//! ```
//!
//! ## Image composition
//!
//! Avatar composes [`crate::ImageWidget`]
//! and [`openapp_paint::ImageSource`]: an avatar with an image draws it
//! through the Image widget.
//!
//! ## Theme discipline
//!
//! **The disc is IDENTITY DATA, not chrome.** Its hue is
//! [`Avatar::computed_background_color`] — `hash(name) % 360` (or
//! `hash(color_seed)`) per `docs/WIDGETS.md` line 1541 — at 60 %
//! saturation / 45 % lightness, and deliberately reads no theme: a
//! person keeps their colour across light / dark / a brand (Apple Mail /
//! Slack). Like a `SheetView` cell's value it belongs to the data, so the
//! style sweeps are TOLD it (the roster's `derived` datum) rather than
//! asked to guess. An app overrides it the two ways the data allows:
//! `.color_seed(seed)` picks another hue deterministically (e.g. from a
//! stable user id, so a rename keeps the colour), and `.image(..)`
//! replaces the disc with a picture.
//!
//! **Everything else is a role of the painting node's theme**
//! (`ctx.app_theme()`): the initials are `on_primary` (the ink made for a
//! saturated fill; white at stock), the status dots are
//! roles (`success` / `warning` / `error` / `on_background_muted`, see
//! [`AvatarStatus`]), and the ring that cuts the dot out of the disc
//! is `background` — the page it is cut out of.

use std::cell::Cell;

use openapp_geo::{Alignment, Insets, Size, WidgetId};
use openapp_paint::{Color, ImageHash, ImageSource, Paint, ParagraphPlacement as _, TextBox};
use openapp_platform::{Key, MouseButton};
use openapp_signals::Event;
use openapp_style::{palette, StyleProps, StyleSlots, StyleTarget, Styleable};

use openapp_widget::{EventCtx, EventResult, MaybeSignal, PaintCtx, Renderable, UiEvent, Widget};

use crate::url_image_loader::{url_image_state, UrlImageState};

// crate::image::ImageWidget is consulted indirectly via the painter's
// `draw_image_cached` method — Avatar composes the Image widget's
// behavior in-place rather than holding a child Image instance, so
// there is no `use crate::image::ImageWidget` here. The AP#11 reachability
// proof is via `Painter::draw_image_cached` consumption, not a Rust-
// level child relationship.

/// Visual shape of the avatar's outer outline.
///
/// `#[non_exhaustive]` per the workspace's enum-stability convention.
/// The corner radius: Circle → radius = size/2; Squircle →
/// radius = size × 0.225 (Apple HIG); Rounded(r) → r.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum AvatarShape {
    /// Perfect circle — corner radius equals half the avatar's size.
    /// Default variant.
    #[default]
    Circle,
    /// Apple-HIG squircle — superellipse approximation via fixed
    /// `radius = size × 0.225`.
    Squircle,
    /// Caller-supplied corner radius in logical pixels.
    Rounded(f32),
}

impl AvatarShape {
    /// Compute the corner radius for this shape given the avatar's
    /// edge length. Pure function; consumed by [`Avatar::paint`].
    fn corner_radius(self, size: f32) -> f32 {
        match self {
            Self::Circle => size * 0.5,
            Self::Squircle => size * 0.225,
            Self::Rounded(r) => r.max(0.0),
        }
    }
}

/// Presence / status indicator overlaid on the avatar.
///
/// `#[non_exhaustive]` per the workspace's enum-stability convention.
/// The status indicator renders as a small filled circle in the
/// bottom-right corner (the convention matches Slack / Discord /
/// Apple Messages). `None` suppresses the overlay entirely.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AvatarStatus {
    /// No status indicator overlay rendered. Default variant.
    #[default]
    None,
    /// Available / online — the `success` role.
    Online,
    /// Away / idle — the `warning` role.
    Away,
    /// Do-not-disturb / busy — the `error` role.
    Busy,
    /// Offline — the `on_background_muted` role.
    Offline,
}

impl AvatarStatus {
    /// The indicator colour under `theme` — the presence convention (Slack /
    /// Discord / Apple Messages) spelled in ROLES, so a brand, a
    /// `with_theme` scope and increase-contrast reach the dot: Online
    /// `success`, Away `warning`, Busy `error`, Offline
    /// `on_background_muted`. `None` has no dot (the paint returns before
    /// asking), so it answers transparent.
    fn color(self, theme: &openapp_style::Theme) -> Color {
        match self {
            Self::None => palette::NEUTRAL_TRANSPARENT,
            Self::Online => theme.success,
            Self::Away => theme.warning,
            Self::Busy => theme.error,
            Self::Offline => theme.on_background_muted,
        }
    }
}

/// An image or initials token standing for a person or an account.
///
/// Renders a circular (default) / squircle / rounded outline filled
/// with either (a) the supplied image source rendered with
/// `ImageFit::Cover` via the internally-composed [`crate::ImageWidget`]
/// widget, or (b) a deterministic-color background + initials
/// fallback when no image is supplied OR when the image decode fails.
///
/// Avatar is a production caller of the Image widget.
pub struct Avatar {
    geometry_bounds: openapp_widget::GeometryBounds,
    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,
    sizing: openapp_widget::LayoutStyle,
    /// Reactive name signal. Drives both the initials-fallback
    /// rendering and (when `color_seed` is None) the
    /// deterministic-color formula.
    name: MaybeSignal<String>,
    /// Optional image source. When present, the paint body composes an
    /// internal [`crate::ImageWidget`]-style draw; on a `Bytes`/`Path`/`Image`
    /// decode failure the body falls back to initials, and a `Url` source
    /// shows initials while it is `Loading` or after a `Failed` load (it
    /// draws the image once the URL image loader publishes `Ready`).
    image_source: Option<ImageSource>,
    /// Cached image cache key when `image_source` is set. Used for
    /// the image-reachability witness in `test_support`.
    image_cache_key: Option<ImageHash>,
    /// Edge length in logical pixels. Default `32.0`.
    size: f32,
    /// Outer shape. Default [`AvatarShape::Circle`].
    shape: AvatarShape,
    /// Reactive status signal. Default
    /// `MaybeSignal::value(AvatarStatus::None)`.
    status: MaybeSignal<AvatarStatus>,
    /// Optional color seed override. When `Some`, replaces the
    /// hash-of-name lookup with `hash(seed)` per
    /// `docs/WIDGETS.md` line 1541.
    color_seed: Option<u64>,
    /// Optional hover-tooltip text, the [`Self::tooltip`] builder's store,
    /// declared from `mount` through `MountCtx::tooltip`. Empty /
    /// missing shows no bubble.
    tooltip: Option<MaybeSignal<String>>,
    /// **ONE-SHOT: the avatar was activated** (left release / Space / Enter).
    /// An `Event<()>` minted lazily by [`Self::clicked`]; an
    /// avatar nobody listens to is inert (not focusable, ignores clicks) — the
    /// `is_armed()` gate.
    clicked: crate::lazy_event::LazyEvent<()>,
    /// Cached initials paragraph + signature. Rebuilt only
    /// when the resolved name changes; avoids per-frame Skia
    /// allocation.
    cached_initials: Cell<Option<u64>>,
    /// The disc's style slots (`impl Styleable`: `base` only — an
    /// avatar is not a control, so every pointer state is rejected).
    slots: StyleSlots<StyleProps>,
    /// The disc's effect history (the shadow it painted, for the
    /// damage reach).
    chrome: openapp_widget::SurfacePaintState,
    /// Avatar decode status, populated eagerly by
    /// [`Avatar::image`] at construction time (NOT in `paint`).
    ///
    /// `None` — no image source supplied, OR a `Url` source (which loads
    /// asynchronously via the URL image loader, NOT the eager decode; the
    /// paint body's loader-state branch is authoritative). Runs the
    /// initials-fallback path unless the loader is `Ready`.
    /// `Some(true)` — eager decode at construction time succeeded; the
    /// paint body routes through `Painter::draw_image_cached`. The
    /// per-window `ImageCache` amortizes the decode across subsequent
    /// paints (cold-cache miss on first paint; hit thereafter).
    /// `Some(false)` — eager decode failed permanently (invalid bytes or
    /// an I/O error on a `Bytes`/`Path` source); the paint body takes the
    /// initials-fallback branch without retrying the decode every frame.
    ///
    /// This Cell keeps decoding out of paint: the
    /// decode runs ONCE at builder time per Avatar; subsequent paints
    /// branch on this Cell without re-decoding.
    decode_status: Cell<Option<bool>>,
}

impl Avatar {
    /// The Avatar's UNCONSTRAINED intrinsic size — a `self.size` square on
    /// both axes. Theme- and width-independent (the edge length is a
    /// configured field, NOT a content/theme measure), so this is the
    /// pre-measure both [`Renderable::layout`] (then `c.constrain`'d) and
    /// the Mechanism-A [`Widget::taffy_style_contribution`]
    /// ([`openapp_widget::IntrinsicSize::rigid`]) read.
    /// Shared by both so the
    /// first-class style source and the live measure never drift.
    fn natural_size(&self) -> Size {
        Size {
            width: self.size,
            height: self.size,
        }
    }

    /// Construct a new Avatar bound to the given name.
    ///
    /// The name drives both the initials-fallback rendering (up to 2
    /// uppercase characters from the name's word-boundaries) AND the
    /// deterministic color formula `hsl(hash(name) % 360, 60%, 45%)`
    /// per `docs/WIDGETS.md` line 1541.
    ///
    /// **Signature note.** The name is an
    /// `impl Into<MaybeSignal<String>>` (static or reactive).
    /// `MaybeSignal<T>` lives at `openapp_widget::MaybeSignal`.
    pub fn new(name: impl Into<MaybeSignal<String>>) -> Self {
        Self {
            geometry_bounds: Default::default(),
            ax: openapp_widget::AxDecl::default(),
            sizing: openapp_widget::LayoutStyle::default(),
            name: name.into(),
            image_source: None,
            image_cache_key: None,
            size: 32.0,
            shape: AvatarShape::default(),
            status: MaybeSignal::value(AvatarStatus::None),
            color_seed: None,
            tooltip: None,
            clicked: crate::lazy_event::LazyEvent::new(),
            cached_initials: Cell::new(None),
            slots: StyleSlots::default(),
            chrome: openapp_widget::SurfacePaintState::default(),
            decode_status: Cell::new(None),
        }
    }

    /// Set the image source. When present, the avatar renders the decoded
    /// image with `ImageFit::Cover` + the shape-derived corner radius. On a
    /// `Bytes`/`Path`/`Image` decode failure the avatar falls back silently
    /// to the initials rendering; a `Url` source is loaded asynchronously by
    /// the URL image loader (`crate::url_image_loader`) — the avatar shows
    /// initials while it is `Loading`/`Failed` and draws the image once the
    /// loader publishes `Ready`. **The image is drawn through
    /// [`crate::ImageWidget`].**
    ///
    /// # Eager decode at construction time
    ///
    /// The image source is decoded ONCE here (synchronously, at builder
    /// time) and the success/failure outcome is cached in
    /// `Self::decode_status`. Subsequent paint frames branch on the
    /// cached outcome WITHOUT re-decoding, so a frame never pays for a
    /// decode.
    ///
    /// This eager decode is synchronous (the decoded
    /// `paint::Image` is discarded; only the success/failure bit is
    /// retained, with the painter's per-window `ImageCache` re-decoding
    /// on first paint via the cache-miss path). It applies ONLY to the
    /// `Bytes`/`Path`/`Image` variants — a `Url` source bypasses it
    /// entirely and loads through the async URL image loader
    /// (`crate::url_image_loader`), which fetches the encoded bytes on a
    /// worker and decodes ONCE on the main thread at byte-arrival.
    /// The eager path decodes twice (once here
    /// for status; once again on first paint for the cache); the second
    /// decode amortizes across all subsequent paints via the cache hit
    /// path. Net cost: O(1) decode at startup + O(1) on
    /// first paint, not O(N) per frame.
    pub fn image(mut self, source: ImageSource) -> Self {
        self.image_cache_key = Some(ImageHash::from_source(&source));
        // `Url` sources are loaded ASYNCHRONOUSLY by the URL image loader
        // (`crate::url_image_loader`) — `Avatar::paint` reads the loader Signal
        // and draws the decoded handle once it arrives. There is NO eager
        // `source.decode()` here: a synchronous decode of a `Url` returns
        // `PendingAsync`, which would pin `decode_status = Some(false)` and lock
        // the avatar to the initials fallback forever. `decode_status` stays
        // `None` so the paint body's loader-state branch is authoritative; the
        // `Bytes`/`Path`/`Image` eager-decode F-5 path below is untouched.
        if matches!(source, ImageSource::Url(_)) {
            // Reset to the ctor default so a prior `.image(Bytes|Path|Image)`
            // success (`decode_status = Some(true)`) — or failure (`Some(false)`)
            // — cannot survive this override. A stale `Some(true)` would make the
            // paint body's eager-arm tuple `(Some(Url), Some(key), Some(true))`
            // match, routing the `Url` through `source.decode()` → `PendingAsync`
            // → a no-op `draw_image_cached` while `rendered_image = true` gates out
            // BOTH the async URL-loader arm (so the URL is never fetched) AND the
            // initials fallback — a blank avatar. With `None`, the eager arm cannot
            // match and the URL-loader arm stays authoritative (see paint body).
            self.decode_status = Cell::new(None);
            self.image_source = Some(source);
            return self;
        }
        // Eager decode probe at construction time so per-paint cost is
        // amortized. We discard the decoded `paint::Image` here; the
        // painter's per-window `ImageCache` will re-decode on first
        // paint and cache the result for subsequent paints.
        match source.decode() {
            Ok(_) => {
                self.decode_status = Cell::new(Some(true));
            }
            Err(err) => {
                // Framework quality value 4 — no silent breakage.
                // Surface the decode failure once at builder time so
                // downstream debugging is not silent. `log::warn!` does
                // not panic and matches the `Self::on_click` panic-safe
                // discipline at line 569-571 below.
                log::warn!(
                    target: "openapp::widgets::avatar",
                    "Avatar::image() eager decode failed at construction time \
                     (P4.5-fix1 — decode happens once at builder time, not \
                     per paint frame); falling back to initials rendering: {err}"
                );
                self.decode_status = Cell::new(Some(false));
            }
        }
        self.image_source = Some(source);
        self
    }

    /// Set the avatar's edge length in logical pixels. Default `32.0`.
    pub fn size(mut self, size: f32) -> Self {
        self.size = size.max(0.0);
        self
    }

    /// Set the outer shape. See [`AvatarShape`] for variants and the
    /// per-variant corner-radius formula.
    pub fn shape(mut self, shape: AvatarShape) -> Self {
        self.shape = shape;
        self
    }

    /// Set the presence / status indicator overlay. See
    /// [`AvatarStatus`] for variants.
    ///
    /// **Signature note.** The status is an
    /// `impl Into<MaybeSignal<AvatarStatus>>` (static or reactive).
    pub fn status(mut self, status: impl Into<MaybeSignal<AvatarStatus>>) -> Self {
        self.status = status.into();
        self
    }

    /// Override the hash-of-name colour with an explicit seed: the seed is
    /// the hue in degrees (`seed % 360`).
    ///
    /// Either way the colour is stable: the same name, or the same seed,
    /// gives the same colour on every toolchain and host (the name hash is
    /// a fixed-output 64-bit FNV-1a over the name's UTF-8 bytes).
    pub fn color_seed(mut self, seed: u64) -> Self {
        self.color_seed = Some(seed);
        self
    }

    /// Set the hover-tooltip text, shown by the window's tooltip overlay
    /// after the hover dwell (the [`crate::Button::tooltip`] path). An empty
    /// text shows no bubble. Reactive: a `Signal` / `derived` text
    /// follows a live language change.
    pub fn tooltip(mut self, text: impl Into<MaybeSignal<String>>) -> Self {
        self.tooltip = Some(text.into());
        self
    }

    /// **ONE-SHOT event: the avatar was activated** — a left release inside
    /// the bounds, or Space/Enter on the focused avatar. It is
    /// an [`Event<()>`] the consumer hears with [`listen`](Event::listen)
    /// (delivered in the flush's effect phase, for as long as the scope that
    /// listened lives). Minting the
    /// event (calling this) is what makes the avatar interactive: it joins the
    /// Tab ring, publishes `AxRole::Button`, and consumes clicks — an avatar
    /// nobody listens to is inert.
    pub fn clicked(&self) -> Event<()> {
        self.clicked.get()
    }

    /// `#[doc(hidden)]` accessor returning the
    /// current resolved name (`self.name.get()`). Used by a
    /// reactivity-witness test
    /// to assert that a Signal<String> write surfaces through the
    /// widget's name read. Production callers should use the rendered
    /// initials / paint output instead.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn __name_now(&self) -> String {
        self.name.get()
    }

    /// `#[doc(hidden)]` accessor for the image-reachability witnesses.
    /// Returns the cached [`ImageHash`]
    /// when an image source has been set; `None` otherwise.
    ///
    /// Caller:
    /// `crates/openapp-widgets/src/test_support.rs::avatar_image_paint_path_hits_image_cache`
    /// — the diagnostic witness for the Avatar/Image/ImageCache
    /// three-layer composition.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn __image_cache_key(&self) -> Option<ImageHash> {
        self.image_cache_key
    }

    /// `#[doc(hidden)]` accessor for the image-reachability witness.
    ///
    /// Callers:
    /// `crates/openapp-widgets/src/test_support.rs::avatar_image_paint_path_hits_image_cache`
    /// + `crates/openapp-widgets/tests/misc_19/avatar_initials_fallback_on_decode_failure.rs`.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn __image_source(&self) -> Option<&ImageSource> {
        self.image_source.as_ref()
    }

    /// The background colour for a (name, seed) pair: `hsl(hue, 60%, 45%)`
    /// with `hue = seed % 360`, or FNV-1a-64(name) `% 360` without a seed.
    /// Both are fixed-output, so the colour is the same on every toolchain
    /// and host. Pure function, read by the paint path.
    /// Test observer for the paint path, not app API.
    #[doc(hidden)]
    pub fn computed_background_color(name: &str, color_seed: Option<u64>) -> Color {
        let hue = match color_seed {
            Some(seed) => seed % 360,
            None => fnv1a_64(name.as_bytes()) % 360,
        };
        hsl_to_rgb(hue as f32, 0.60, 0.45)
    }

    /// Compute the initials string for a given name per
    /// `docs/WIDGETS.md` line 1541. Pure function — consumed by
    /// [`Self::paint`] AND the
    /// `avatar_initials_fallback_on_decode_failure.rs` ship-gate.
    /// Test observer for the paint path, not app API.
    #[doc(hidden)]
    pub fn computed_initials(name: &str) -> String {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return String::new();
        }
        let words: Vec<&str> = trimmed.split_whitespace().collect();
        match words.len() {
            0 => String::new(),
            1 => words[0]
                .chars()
                .next()
                .map(|c| c.to_uppercase().to_string())
                .unwrap_or_default(),
            _ => {
                let first = words[0].chars().next().unwrap_or(' ');
                let last = words[words.len() - 1].chars().next().unwrap_or(' ');
                format!("{}{}", first.to_uppercase(), last.to_uppercase())
            }
        }
    }
}

/// Convert HSL to RGB per the canonical algorithm. Inputs:
/// `hue` in degrees `[0, 360)`, `saturation` + `lightness` in `[0, 1]`.
/// Output: opaque RGBA color.
/// 64-bit FNV-1a: a fixed-output hash (no per-toolchain or per-process
/// seed), so a name maps to the same hue everywhere.
fn fnv1a_64(bytes: &[u8]) -> u64 {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    bytes
        .iter()
        .fold(OFFSET, |h, b| (h ^ u64::from(*b)).wrapping_mul(PRIME))
}

fn hsl_to_rgb(hue: f32, saturation: f32, lightness: f32) -> Color {
    let c = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let h_prime = hue / 60.0;
    let x = c * (1.0 - (h_prime % 2.0 - 1.0).abs());
    let (r1, g1, b1) = match h_prime as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = lightness - c * 0.5;
    let r = ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    let g = ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    let b = ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    Color::rgba(r, g, b, 255)
}

/// Shorthand free fn — equivalent to [`Avatar::new`].
///
/// Per `docs/WIDGETS.md` line 1536 (BINDING — quoted verbatim):
/// `pub fn avatar(name: impl Into<MaybeSignal<String>>) -> Avatar;`
pub fn avatar(name: impl Into<MaybeSignal<String>>) -> Avatar {
    Avatar::new(name)
}

impl Renderable for Avatar {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let bounds = bounds.centered_square(self.size);
        if bounds.size.width <= 0.0 {
            return;
        }
        let name = self.name.get();
        let status = self.status.get();
        let bg_color = Self::computed_background_color(&name, self.color_seed);

        // The disc — resolved through the avatar's slots over its stock pack
        // (w5-65): the deterministic hash-of-name colour in the shape's
        // radius. THE STOCK FILL IS THE THEME-BLIND DECISION documented in the
        // module rustdoc — it does NOT consume `ctx.theme.background`; a
        // declared `.background(..)` / border / radius / shadow replaces it.
        let computed = openapp_style::resolve_style_slots(
            &ctx.theme,
            &self.slots,
            &avatar_pack(bg_color, self.shape.corner_radius(bounds.size.width)),
            openapp_style::AccessibilityPreferences::default(),
            openapp_style::PseudoStates::default(),
        );
        let radius = computed.corner_radius;
        let mut disc = openapp_widget::ResolvedSurface::of(&computed, ctx.app_theme());
        // The shadow paints through the retained effect history (its reach is
        // this widget's damage), so the one sequence below draws none.
        self.chrome.paint_shadow(ctx, bounds, radius, disc.shadow);
        disc.shadow = openapp_paint::Shadow::NONE;
        openapp_widget::paint_resolved_surface(ctx, bounds, radius, &disc);

        // P4.5-fix1 — image rendering path now branches on the cached
        // `decode_status` populated eagerly by `Avatar::image(source)`
        // at construction time, NOT a per-paint `source.decode()`
        // probe. This closes §10.14 F-5 (the widget-showcase 5-Avatar
        // gallery's first-paint pushing past the 2500ms SMOKE_DURATION
        // budget due to per-paint decode cost). The painter's per-
        // window `ImageCache` further amortizes the cache-miss path:
        // first paint runs the decoder closure once (the cache populate
        // step); subsequent paints hit the cache and skip the decoder.
        let mut rendered_image = false;
        if let (Some(source), Some(key), Some(true)) = (
            &self.image_source,
            self.image_cache_key,
            self.decode_status.get(),
        ) {
            // Eager decode at builder time succeeded → route through
            // the cache-aware painter method. The decoder closure runs
            // at most once per (painter, key) pair via the painter's
            // per-window ImageCache. Cloning `source` is cheap
            // (Arc<[u8]> or PathBuf reference).
            ctx.painter.save();
            ctx.painter.clip_rrect(bounds, radius);
            let src_for_render = source.clone();
            let decoder = move || src_for_render.decode();
            ctx.painter.draw_image_cached(key, &decoder, bounds);
            ctx.painter.restore();
            rendered_image = true;
        }
        // `decode_status == Some(false)` (eager decode failed
        // permanently — invalid bytes / I/O error) falls through to the
        // initials-fallback branch below WITHOUT retrying the decode every
        // frame. This is the load-bearing shape that closes the F-5 regression.

        // `Url` sources bypass the eager `decode_status` (which stays `None`
        // for them; see `Avatar::image`) and read the async URL image loader
        // Signal instead (`crate::url_image_loader`). Reading the Signal here
        // registers a paint-read subscription: the loader's `Ready`/`Failed`
        // `Signal::set` at byte-arrival wakes the frame loop and this avatar
        // repaints, flipping initials → image with no callback. The decode
        // happened ONCE, on the main thread, at arrival — this frame only
        // draws an already-decoded handle (R9: no per-frame decode).
        if !rendered_image {
            if let Some(source @ ImageSource::Url(_)) = &self.image_source {
                if let UrlImageState::Ready(img) = url_image_state(source) {
                    // Keyed by the picture that arrived, not by its address:
                    // the address may give another one later (`invalidate`).
                    let key = ImageHash::from_source(&ImageSource::Image(img.clone()));
                    // Ready → draw clipped + Cover, the SAME shape as the eager
                    // `Some(true)` arm above. Cloning the handle is a refcount
                    // bump, never a skia decode.
                    ctx.painter.save();
                    ctx.painter.clip_rrect(bounds, radius);
                    let decoder =
                        move || -> Result<openapp_paint::Image, openapp_paint::ImageDecodeError> {
                            Ok(img.clone())
                        };
                    ctx.painter.draw_image_cached(key, &decoder, bounds);
                    ctx.painter.restore();
                    rendered_image = true;
                }
                // `Loading` | `Failed` → leave `rendered_image = false` → fall
                // through to the deterministic-color + initials fallback below.
            }
        }

        // Initials fallback — rendered when no image was successfully
        // composed, inked `on_primary`: the role made for ink on a
        // saturated fill, which the 45 %-lightness identity disc is.
        if !rendered_image {
            let initials = Self::computed_initials(&name);
            if !initials.is_empty() {
                // Font size: avatar size × 0.4 is the typical Slack /
                // Mail convention — GEOMETRY, not a type step: the
                // initials scale with the disc (the style roster's
                // `resized` datum checks exactly that).
                let font_size = (bounds.size.width * 0.4)
                    .max(10.0)
                    .min(bounds.size.width * 0.6);
                // The ink made for a saturated fill (card w3-04; white at
                // stock, so no pixel moved).
                let text_color = ctx.app_theme().on_primary;
                // Build the paragraph; cache invalidation is a hash
                // of (initials, font_size_centipx, color_rgba_u32).
                let font_size_centipx = (font_size * 100.0).round() as u32;
                let color_rgba = ((text_color.r() as u32) << 24)
                    | ((text_color.g() as u32) << 16)
                    | ((text_color.b() as u32) << 8)
                    | (text_color.a() as u32);
                let sig = {
                    use std::hash::{Hash, Hasher};
                    let mut h = std::collections::hash_map::DefaultHasher::new();
                    initials.hash(&mut h);
                    font_size_centipx.hash(&mut h);
                    color_rgba.hash(&mut h);
                    h.finish()
                };
                self.cached_initials.set(Some(sig));
                let paragraph = crate::typography::paragraph(
                    &ctx.theme,
                    ctx.direction,
                    &initials,
                    font_size,
                    text_color,
                );
                // Center the initials on the avatar's bounds off the
                // MEASURED paragraph metrics — NOT a hardcoded inset.
                // `Paragraph::intrinsic_size()` reports the shaped
                // (width, height) of the laid-out box — the SAME metric
                // `tab_panel` centers its header labels with
                // (`(header_rect.size.height - intr.height) * 0.5`). The
                // pre-fix `size * 0.25` inset only lands centered when the
                // glyph box is exactly `size * 0.5` on an axis; for 2-char
                // initials (e.g. "MC") at font `size * 0.4` the shaped
                // width exceeds `size * 0.5`, shoving the glyphs
                // up-and-right, while a single narrow glyph ("A") lands
                // left-of-center — a fixed inset cannot satisfy both.
                // Geometric box-centering on both axes (mirroring
                // tab_panel's vertical centering, no baseline fudge) is
                // width-invariant and lands the box center on the avatar
                // center exactly.
                // Initials are a graphic, not running text: what the eye
                // sees — the INK — takes the disc's centre on both axes, so a
                // wide pair and a lone narrow glyph both land on it.
                let disc = openapp_geo::space::Rect {
                    origin: bounds.origin,
                    size: Size {
                        width: bounds.size.width,
                        height: bounds.size.width,
                    },
                };
                let origin = paragraph.origin_in(disc, TextBox::Ink, Alignment::Center);
                ctx.painter.draw_paragraph(&paragraph, origin);
            }
        }

        // Status indicator overlay. Renders a small filled circle in
        // the bottom-right corner. `None` suppresses the overlay
        // (early return).
        if status != AvatarStatus::None {
            let dot_radius = (bounds.size.width * 0.15)
                .max(3.0)
                .min(bounds.size.width * 0.5);
            let center = openapp_geo::space::Point::new(
                crate::prepared_paint::place_committed(
                    ctx,
                    &self.geometry_bounds,
                    self.geometry_bounds.is_bound(),
                    bounds,
                    openapp_geo::space::Rect::new(
                        bounds.origin.x + bounds.size.width - dot_radius,
                        bounds.origin.y,
                        0.0,
                        0.0,
                    ),
                )
                .origin
                .x,
                bounds.origin.y + bounds.size.width - dot_radius,
            );
            // The ring cuts the dot out of the disc — it is the PAGE the
            // avatar sits on, the `background` role (card w3-04: it was the
            // mode-selected `AVATAR_OUTLINE_{LIGHT,DARK}` pair).
            let outline_color = ctx.app_theme().background;
            ctx.painter
                .fill_circle(center, dot_radius + 1.5, &Paint::Solid(outline_color));
            ctx.painter.fill_circle(
                center,
                dot_radius,
                &Paint::Solid(status.color(ctx.app_theme())),
            );
        }
    }
}

impl openapp_widget::Sizable for Avatar {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl Avatar {}

/// The shared accessibility builder (`accessibility_hidden`)
/// writes this widget's declaration; the arena reads it once at insert.
/// The disc's stock pack: the hash-of-name colour (theme-blind by
/// design) in the shape's radius. No state rungs: an avatar is not a control.
fn avatar_pack(disc: openapp_paint::Color, radius: f32) -> StyleSlots {
    StyleSlots::default().with_base(
        openapp_style::Style::default()
            .with_background(disc)
            .with_corner_radius(radius),
    )
}

/// The disc's STYLE axis. `base` only: `Background` / `Border` /
/// `CornerRadius` / `Shadow` (an avatar is not a control, so a pointer or
/// focus state builder is rejected loudly, never stored and ignored).
impl Styleable for Avatar {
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
                | StyleTarget::Border
                | StyleTarget::CornerRadius
                | StyleTarget::Shadow
        )
    }
}

impl openapp_widget::Accessible for Avatar {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl Widget for Avatar {
    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        if target == openapp_widget::AxActionTarget::Node && self.clicked.is_armed() {
            openapp_widget::AxActionTable::default().click(|_ctx| {
                self.clicked.fire(());
            })
        } else {
            openapp_widget::AxActionTable::default()
        }
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.geometry_bounds))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.slots.base.as_ref()
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if self.clicked.is_armed() {
            // A3-01: only a LEFT release activates (mirrors `radio.rs`); a
            // non-left `MouseUp` routed here by fresh hit-test must not click.
            // A3-02: Space/Enter on a focused clickable avatar activate it,
            // matching `Chip`/`Button` (WCAG 2.1.1) — a clickable avatar joins
            // the Tab ring and publishes `AxRole::Button`, so it must be
            // keyboard-operable.
            let activate = match event {
                UiEvent::MouseUp {
                    button: MouseButton::Left,
                    ..
                } => true,
                UiEvent::KeyDown { key, repeat, .. }
                    if !*repeat && matches!(key, Key::Space | Key::Enter) =>
                {
                    true
                }
                _ => false,
            };
            if activate {
                // Pressed, slid off and released outside: a cancelled click.
                if ctx.press_released_outside() {
                    return EventResult::Handled;
                }
                // Fire the one-shot; no user code runs
                // inside dispatch (the old catch_unwind wrap went with the
                // closure — a subscriber panic follows the effect panic
                // policy at the flush, ARCH §14.2).
                self.clicked.fire(());
                return EventResult::Handled;
            }
        }
        EventResult::Ignored
    }

    fn is_focusable(&self) -> bool {
        // Avatars nobody listens to are not interactive; those with a
        // `clicked()` listener accept keyboard focus per Apple HIG
        // / common UX (clickable avatars in member lists).
        self.clicked.is_armed()
    }

    /// A clickable avatar consents to keyboard activation — Space/Enter on a
    /// focused avatar drive the runtime's PRESSED transition arm (visual) AND
    /// reach the KeyDown arm above (fire `clicked`). Same contract as
    /// [`crate::Button`] / [`crate::Chip`] (WCAG 2.1.1).
    fn activates_on_space_enter(&self) -> bool {
        self.clicked.is_armed()
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {
        // Leaf widget — the internal Image composition is rendered
        // directly in `paint()`, NOT registered as an arena child.
    }

    /// The tooltip the avatar declares, through the one door.
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        if let Some(text) = &self.tooltip {
            mount.tooltip(text.clone());
        }
    }

    fn type_name(&self) -> &'static str {
        "Avatar"
    }

    /// DAMAGE-COMPLETE (bug #16) — the status-dot OUTLINE ring
    /// (`fill_circle(center, dot_radius + 1.5, …)`) is anchored at
    /// `center = bounds.origin + (size − dot_radius)`, so its outline extends
    /// `1.5` px PAST the avatar's bottom-right corner — OUTSIDE `bounds`.
    /// Override the default focus-ring outset to a value that comfortably
    /// covers that ring (plus a rounding margin) so the partial-repaint damage
    /// rect re-covers the dot halo on a status change; otherwise a dot
    /// appear/disappear / recolor leaves a stale outline ghost. The dot only
    /// renders for a non-`None` status, but returning a constant outset here is
    /// the conservative, allocation-free choice (a damage rect a couple px
    /// larger than the body is harmless when the dot is absent).
    fn paint_overflow(&self) -> Insets {
        // w5-65 — plus a declared disc shadow's reach.
        self.slots
            .declared_shadows()
            .fold(Insets::uniform(3.0), |reach, shadow| {
                openapp_widget::union_overflow(reach, self.chrome.shadow_reach(&shadow))
            })
    }

    /// The status ring's constant halo plus the disc shadow painted
    /// last frame (the ink outside the bounds right now).
    fn ink_overflow(&self) -> Insets {
        openapp_widget::union_overflow(Insets::uniform(3.0), self.chrome.painted_shadow_reach())
    }

    /// **A rigid intrinsic.** The avatar circle
    /// is a `self.size` square, theme- and width-independent; its box is
    /// exactly that size — a stretching parent does not grow it — answered
    /// through the one leaf-size door. The `Size` is `Self::natural_size`,
    /// the SAME pre-measure `Renderable::layout` uses.
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(self.natural_size()))
    }

    /// AccessKit accessibility-node override.
    ///
    /// Name from content: an avatar names and publishes itself from its
    /// rendered `name` (e.g. "Alice Cooper") with no accessibility call.
    /// Returns `None` only when there is nothing to name: no explicit role,
    /// no explicit name, AND an empty rendered name.
    ///
    /// The natural role is `AxRole::Image`; a clickable avatar (one whose
    /// [`Avatar::clicked`] event was taken) is operable and publishes
    /// `AxRole::Button`. The explicit `.accessibility_label(..)` /
    /// `.accessibility_role(role)` declarations always win. `value` is
    /// `None` (avatars have no value semantic).
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        // `MaybeSignal::get` is non-subscribing here: the `publish_ax`
        // call site runs with no `push_widget_tracking` guard active
        // (same disposition as `Text::accessibility`).
        let content = self.name.get();
        // NAME-FROM-CONTENT gate: publish when a role OR an explicit name
        // was set, OR the avatar has a visible rendered name; a truly-empty
        // avatar with no builder has nothing to name → `None`.
        if !self.ax.opted_in() && content.is_empty() {
            return None;
        }
        // Natural role: an inert avatar IS imagery — `AxRole::Image` maps
        // through `accesskit::Role::Image` to `AXImage`, so VoiceOver
        // announces "Alice Cooper, image". A clickable avatar is in the Tab
        // ring and takes Space / Enter, so it is announced as the control it
        // is: `AxRole::Button` (with the Click action bound above). A declared
        // role (`Accessible::accessibility_role`) still wins.
        let role = if self.clicked.is_armed() {
            openapp_a11y::AxRole::Button
        } else {
            openapp_a11y::AxRole::Image
        };
        // The explicit `.accessibility_label(..)` override wins; else the
        // rendered name (`self.name.get()`) drives the AT label (unchanged).
        let name = Some(content.clone());
        Some(openapp_widget::AccessibilityNode::new(role).with_name(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every status dot is a ROLE of the reading theme — the
    /// dot follows a brand that moves the role, under both modes.
    #[test]
    fn every_status_dot_is_a_role_of_the_reading_theme() {
        use openapp_style::Theme;
        let mut brand = Theme::dark();
        brand.success = Color::rgb(0x01, 0x02, 0x03);
        brand.warning = Color::rgb(0x04, 0x05, 0x06);
        brand.error = Color::rgb(0x07, 0x08, 0x09);
        brand.on_background_muted = Color::rgb(0x0A, 0x0B, 0x0C);
        for t in [Theme::light(), Theme::dark(), brand] {
            assert_eq!(AvatarStatus::Online.color(&t), t.success);
            assert_eq!(AvatarStatus::Away.color(&t), t.warning);
            assert_eq!(AvatarStatus::Busy.color(&t), t.error);
            assert_eq!(AvatarStatus::Offline.color(&t), t.on_background_muted);
            assert_eq!(AvatarStatus::None.color(&t).a(), 0, "no dot, no ink");
        }
    }

    #[test]
    fn computed_initials_two_words_takes_first_chars() {
        assert_eq!(Avatar::computed_initials("Alice Cooper"), "AC");
    }

    #[test]
    fn computed_initials_single_word_takes_first_char() {
        assert_eq!(Avatar::computed_initials("Alice"), "A");
    }

    #[test]
    fn computed_initials_three_words_takes_first_and_last() {
        assert_eq!(Avatar::computed_initials("Alice Bob Cooper"), "AC");
    }

    #[test]
    fn computed_initials_empty_returns_empty() {
        assert_eq!(Avatar::computed_initials(""), "");
        assert_eq!(Avatar::computed_initials("   "), "");
    }

    #[test]
    fn computed_background_color_is_deterministic() {
        let c1 = Avatar::computed_background_color("Alice Cooper", None);
        let c2 = Avatar::computed_background_color("Alice Cooper", None);
        assert_eq!(c1, c2);
    }

    #[test]
    fn computed_background_color_seed_overrides_name() {
        let from_seed = Avatar::computed_background_color("ignored", Some(42));
        let from_seed2 = Avatar::computed_background_color("different", Some(42));
        assert_eq!(from_seed, from_seed2);
    }

    #[test]
    fn shape_circle_radius_is_half_size() {
        let r = AvatarShape::Circle.corner_radius(40.0);
        assert!((r - 20.0).abs() < f32::EPSILON);
    }

    #[test]
    fn shape_squircle_radius_is_apple_hig_ratio() {
        let r = AvatarShape::Squircle.corner_radius(100.0);
        assert!((r - 22.5).abs() < f32::EPSILON);
    }
}
