//! # Document block layout — per-block shape cache + y-offset stack
//!
//! [`DocLayoutIndex`] is the layout half of the RichDocArea tier: it
//! shapes each [`crate::RichDocModel`] paragraph with the styled path
//! ([`crate::TextLayoutEngine::layout_styled`]) at the document wrap
//! width, stacks the results vertically, and — the point of the type —
//! reshapes **only the blocks whose `(BlockId, para_version)` key
//! changed** on the next relayout. It is the block-tier mirror of
//! [`crate::LineShapeCache`]:
//!
//! | concern | LineShapeCache (line tier) | DocLayoutIndex (block tier) |
//! |---------|---------------------------|------------------------------|
//! | cache key | line content hash | `(BlockId, para_version)` |
//! | generation inputs (wholesale flush) | style, tab width | base style, wrap width |
//! | wrap | none (∞ width) | at the document wrap width |
//! | stacking | uniform line height | measured heights + `block_gap` |
//!
//! Content-addressed hashing (the line tier's trick) is deliberately NOT
//! used here: block content is styled (runs would need hashing too) and
//! documents repeat blocks far less than code repeats lines, so identity
//! + version is the cheaper honest key.

use std::any::{Any, TypeId};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::marker::PhantomData;
use std::rc::Rc;

use crate::inline_object::{InlineObject, ObjectMeasureCache, ObjectMeasureCtx};
use crate::layout::ParagraphOptions;
use crate::layout::TextLayoutEngine;
use crate::layout_types::PlaceholderVerticalAlign;
use crate::paragraph::LaidOutParagraph;
use crate::rich_doc::{
    BlockId, CellParagraph, DocBlock, DocTable, ListStyle, NumberStyle, ParagraphProps,
    RichDocModel, StyledParagraphCell, TableSizing,
};
use crate::style::{FontStyle, FontWeight};
use crate::styled_string::ObjectId;
use crate::{Direction, LayoutDirection, TextStyle};
use openapp_model::CellAddr;

mod border_segments;
mod current_cell_span;
mod paragraph_transition;
mod table_spans;
pub use border_segments::PreparedCellBorderSegment;
pub(crate) use paragraph_transition::finite_add;
pub use paragraph_transition::{FirstLineSlot, ParagraphBoundary, PreparedParagraphTransition};
use paragraph_transition::{ParagraphStack, StackOrder};
pub use table_spans::PreparedCellSpan;

mod regions;
mod resources;
pub(crate) use regions::PreparedSection;
pub(crate) mod fields;
pub use fields::{
    DocFieldLabels, DocFieldOccurrence, DocFieldUnresolvedReason, DocFieldValue,
    DocPreeditFieldObjects, DocPreparationError, DocPrintedPage, DocRelativePageValue,
    FieldPreparationError, PreparedDocDestination, PreparedDocField, PreparedDocFieldInputs,
    PreparedDocFields,
};
pub(crate) use regions::{PreparedNoteSource, RegionPreparation};

// Lexical borrowed inputs extend the SAME paragraph/source preparer. No
// cache/model/style owner is added; renderer and source pass lifetimes remain
// independent, and every caller supplies its actual original paragraph origin.
struct NativeStoryInputs<'r, 'm, 's> {
    objects: Option<&'r dyn DocObjectRenderer>,
    origin: Option<crate::DocAddress>,
    fields: Option<&'m mut fields::FieldMeasurePass<'s>>,
    prepared: Option<(&'m fields::PreparedDocFieldInputs, &'m mut bool)>,
}
struct NativeSourceInputs<'r, 'm, 's> {
    width: f32,
    region_width: f32,
    embeds: Option<&'r dyn DocEmbedRenderer>,
    objects: Option<&'r dyn DocObjectRenderer>,
    fields: Option<&'m mut fields::FieldMeasurePass<'s>>,
}

/// App-side renderer for [`DocBlock::Embed`] blocks, OBJECT-SAFE: the
/// document model is non-generic, so payloads travel type-erased
/// (`&dyn Any`). This is the untyped form; most apps implement
/// [`TypedDocEmbedRenderer<P>`] for their payload type `P` and install it with
/// `RichDocArea::embed_renderer_for`, which does the downcast and lets
/// several payload types each have their own renderer.
/// `RichDocArea::embed_renderer` installs one untyped renderer that sees every
/// payload and downcasts itself. Without a renderer, embeds lay out 24
/// logical pixels tall and paint a placeholder outline.
/// App renderers cannot receive the active raw paint context.
/// ```compile_fail
/// struct RawRenderer;
/// impl openapp_text::DocEmbedRenderer for RawRenderer {
///     fn measure(&self, _: &dyn std::any::Any, _: f32) -> f32 { 1.0 }
///     fn paint(&self, _: &dyn std::any::Any, _: &mut openapp_widget::PaintCtx<'_>,
///         _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
/// }
/// ```
///
/// User-implementable: required `measure`, `paint`; every other item has a default.
pub trait DocEmbedRenderer: 'static {
    /// Optional semantic source for this original block. Name is alternative
    /// text; value can describe unavailable content without disabling native
    /// selection/copy. Role and state use the existing accessibility carrier.
    /// The native editor owns identity, ordering, geometry and publication.
    fn accessibility(
        &self,
        payload: &dyn std::any::Any,
    ) -> Option<openapp_widget::AccessibilityNode> {
        let _ = payload;
        None
    }

    /// Exact native provider type and equality-only external metric configuration.
    /// Override configuration when it changes without native source/style/width
    /// changes, including reused same-type storage. MAX conservatively disables
    /// reuse. Payload mutation keeps the native touch/version contract.
    fn layout_key(&self) -> (TypeId, u64) {
        (TypeId::of::<Self>(), 0)
    }

    /// The embed's row height at the document wrap width.
    fn measure(&self, payload: &dyn std::any::Any, wrap_width: f32) -> f32;

    /// Optional intrinsic box at the ACTUAL receiving band width. Native layout
    /// fits it down without upscaling and freezes the result for paint/PDF/AX/hit.
    /// None preserves the existing height-only, full-width row contract. Invalid
    /// boxes fall back to that legacy measure; source Measured intent is unchanged.
    fn intrinsic_size(&self, payload: &dyn std::any::Any, wrap_width: f32) -> Option<Size> {
        let _ = (payload, wrap_width);
        None
    }

    /// Paint in the reserved row's local frame (zero origin, measured size).
    fn paint(
        &self,
        payload: &dyn std::any::Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    );

    /// Mouse events over the embed's row, forwarded BEFORE the editor's
    /// own handling — `bounds` is
    /// the row rect in committed recipient space (paint is separately local), which the
    /// event's `pos` lives in. Return [`DocEmbedEvent::Ignored`] (the
    /// default) to get the editor's behavior — a click then SELECTS the
    /// block (outline + Backspace-deletes); an embed that consumes its
    /// interior clicks should leave some chrome returning `Ignored` so
    /// the block stays selectable. Return `Changed` after mutating the
    /// payload (interior mutability — the payload is shared): the
    /// editor bumps the block's version, so `measure` re-runs (heights
    /// may change) and the row repaints through the version-keyed
    /// cache; plain `Handled` consumes the event with pixels untouched.
    fn handle(
        &self,
        payload: &dyn std::any::Any,
        ctx: &mut openapp_widget::EventCtx<'_>,
        event: &openapp_widget::UiEvent<openapp_geo::space::Committed>,
        bounds: Rect,
    ) -> DocEmbedEvent {
        let _ = (payload, ctx, event, bounds);
        DocEmbedEvent::Ignored
    }

    /// Whether the editor paints and arms its BUILT-IN resize handles — the
    /// four corners of the embed's display box — while it is block-selected.
    /// Default `false` → no handles.
    ///
    /// The question is about the built-in handles, not about whether the
    /// embed CAN be resized: an embed that paints and drives its own handles
    /// (through a `DocChromeLayer` on the editor) answers `false` honestly.
    fn offers_resize_handles(&self, payload: &dyn std::any::Any) -> bool {
        let _ = payload;
        false
    }

    /// The editor's resize-handle drag, as a PURE CLAMP hook.
    /// Given the `requested` display box (the box at the grab grown by the
    /// drag's horizontal AND vertical deltas, signed by the dragged corner)
    /// and the `wrap_width` the row laid out at, inspect the
    /// `payload` (e.g. an aspect ratio), clamp `requested` against the
    /// embed's own min/max and `wrap_width`, and return the ACCEPTED
    /// display size; `None` refuses the step (the editor changes nothing).
    ///
    /// The hook MUST NOT store anything — it is a stateless clamp. The
    /// editor writes the accepted size into the MODEL via
    /// [`crate::RichDocModel::set_embed_display`], so the resized box
    /// rides the derived [`crate::DocHistory`] snapshot and undo restores
    /// the pre-drag geometry in one step.
    fn resize(
        &self,
        payload: &dyn std::any::Any,
        requested: Size,
        wrap_width: f32,
    ) -> Option<Size> {
        let _ = (payload, requested, wrap_width);
        None
    }

    /// The cursor the embed wants over its OWN ink, at `local` — the point in
    /// the embed's DISPLAY BOX space (origin at the box's top-left corner, so
    /// `(0, 0)` is the box's top-left and `(box_w, box_h)` its bottom-right).
    ///
    /// `RichDocArea::cursor_icon` consults this BEFORE its own table-edge / text
    /// classification: return `Some(icon)` to answer over a region
    /// the embed draws itself (a corner handle, a badge); return `None` (the
    /// default) to DECLINE, and the framework's regions answer instead
    /// (table-edge resize, then the text I-beam). This is how an embed shapes
    /// the cursor over its own ink WITHOUT the app having to relay the
    /// framework's table/text cursors for the whole document — the workaround
    /// the whole-widget [`crate::doc_layout`] `Styled::cursor` property forced.
    ///
    /// A pure position → cursor query (no [`openapp_widget::EventCtx`], no
    /// mutation), resolved AFTER the pointer's hover is committed, so it never
    /// lags a mouse-move. A whole-widget `Styled::cursor` declaration still
    /// short-circuits the entire query (the property peek wins), exactly as
    /// it does for the framework's own `cursor_icon`.
    fn cursor_at(&self, payload: &dyn std::any::Any, local: Point) -> Option<CursorIcon> {
        let _ = (payload, local);
        None
    }
}

/// The TYPED registration surface for [`EmbedRendererRegistry`] — the
/// same five hooks as [`DocEmbedRenderer`], but with the payload arriving
/// as `&P` instead of `&dyn Any`.
///
/// This is the trait an app implements for a concrete embed payload
/// (`TypedDocEmbedRenderer<ImagePayload> for ImageRenderer`), and the only
/// thing [`EmbedRendererRegistry::insert`] /
/// `RichDocArea::embed_renderer_for::<P>` accept. Because the registration
/// key and the trait's payload parameter are the SAME `P`, registering a
/// renderer under a foreign payload type is a compile error rather than a
/// silent runtime miss:
///
/// ```compile_fail
/// # use openapp_text::{EmbedRendererRegistry, TypedDocEmbedRenderer};
/// # type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
/// struct ImgPayload;
/// struct EqPayload;
/// struct ImgRenderer;
/// impl TypedDocEmbedRenderer<ImgPayload> for ImgRenderer {
///     fn measure(&self, _p: &ImgPayload, _w: f32) -> f32 { 10.0 }
///     fn paint(&self, _p: &ImgPayload, _c: &mut openapp_widget::LocalPaintCtx<'_, '_>, _b: openapp_geo::space::Rect<openapp_geo::space::Local>) {}
/// }
/// let mut reg = EmbedRendererRegistry::new();
/// reg.insert::<EqPayload>(ImgRenderer); // ERROR: renderer speaks ImgPayload
/// ```
///
/// [`DocEmbedRenderer`] keeps its object-safe `&dyn Any` payload boundary,
/// and the type every `Option<&dyn DocEmbedRenderer>` seam speaks. It is
/// what the untyped FALLBACK slot ([`EmbedRendererRegistry::set_fallback`])
/// takes, since a catch-all serves payloads of every type and has no single
/// `P` to bind to. The registry bridges the two: `insert::<P>` wraps the
/// typed renderer in a private adapter that implements `DocEmbedRenderer`
/// and performs the `&dyn Any → &P` cast at the object-safe boundary — a
/// cast that cannot miss, because the adapter is only ever reached through
/// the `TypeId::of::<P>()` key it was filed under.
///
/// Every method mirrors its [`DocEmbedRenderer`] twin one-for-one; see
/// there for the contracts (`handle`'s `Changed` version bump, `resize`'s
/// stateless-clamp rule, and the rest).
/// App renderers cannot receive the active raw paint context.
/// ```compile_fail
/// struct RawRenderer;
/// impl openapp_text::TypedDocEmbedRenderer<()> for RawRenderer {
///     fn measure(&self, _: &(), _: f32) -> f32 { 1.0 }
///     fn paint(&self, _: &(), _: &mut openapp_widget::PaintCtx<'_>,
///         _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
/// }
/// ```
///
/// User-implementable: required `measure`, `paint`; every other item has a default.
pub trait TypedDocEmbedRenderer<P: 'static>: 'static {
    /// Optional semantic source for this original block. Name is alternative
    /// text; value can describe unavailable content without disabling native
    /// selection/copy. Role and state use the existing accessibility carrier.
    /// The native editor owns identity, ordering, geometry and publication.
    fn accessibility(&self, payload: &P) -> Option<openapp_widget::AccessibilityNode> {
        let _ = payload;
        None
    }

    /// Exact provider type and equality-only external metric configuration.
    /// Forwarded through the native registry, with the same configuration and
    /// MAX no-reuse contract as DocEmbedRenderer::layout_key.
    fn layout_key(&self) -> (TypeId, u64) {
        (TypeId::of::<Self>(), 0)
    }

    /// The embed's row height at the document wrap width. See
    /// [`DocEmbedRenderer::measure`].
    fn measure(&self, payload: &P, wrap_width: f32) -> f32;

    /// Optional native intrinsic-box capability. Same fit, invalid-value and
    /// height-only compatibility contract as DocEmbedRenderer::intrinsic_size.
    fn intrinsic_size(&self, payload: &P, wrap_width: f32) -> Option<Size> {
        let _ = (payload, wrap_width);
        None
    }

    /// Paint in the reserved row's local frame (zero origin, measured size). See
    /// [`DocEmbedRenderer::paint`].
    fn paint(
        &self,
        payload: &P,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    );

    /// Mouse events over the embed's row, forwarded before the editor's own
    /// handling. See [`DocEmbedRenderer::handle`] for the outcome contract.
    fn handle(
        &self,
        payload: &P,
        ctx: &mut openapp_widget::EventCtx<'_>,
        event: &openapp_widget::UiEvent<openapp_geo::space::Committed>,
        bounds: Rect,
    ) -> DocEmbedEvent {
        let _ = (payload, ctx, event, bounds);
        DocEmbedEvent::Ignored
    }

    /// Whether the editor paints and arms its built-in corner resize handles
    /// while the embed is block-selected. See
    /// [`DocEmbedRenderer::offers_resize_handles`].
    fn offers_resize_handles(&self, payload: &P) -> bool {
        let _ = payload;
        false
    }

    /// The stateless clamp for the editor's resize drag. See
    /// [`DocEmbedRenderer::resize`].
    fn resize(&self, payload: &P, requested: Size, wrap_width: f32) -> Option<Size> {
        let _ = (payload, requested, wrap_width);
        None
    }

    /// The cursor over the embed's own ink at `local` (display-box space). See
    /// [`DocEmbedRenderer::cursor_at`] for the contract — consulted before the
    /// editor's table-edge / text classification; `None` (the default)
    /// declines and the framework's regions answer.
    fn cursor_at(&self, payload: &P, local: Point) -> Option<CursorIcon> {
        let _ = (payload, local);
        None
    }
}

/// The bridge from a [`TypedDocEmbedRenderer<P>`] to the object-safe
/// [`DocEmbedRenderer`] the registry stores and every seam speaks.
///
/// Private and un-constructible outside [`EmbedRendererRegistry::insert`],
/// which files it under `TypeId::of::<P>()` — the same `P` its inner
/// renderer is written for. That is what makes [`Self::cast`] infallible:
/// the only path to these methods is a registry lookup that already matched
/// the payload's concrete type.
struct TypedEmbedAdapter<P: 'static, R: TypedDocEmbedRenderer<P>> {
    inner: R,
    /// Binds `P` without owning one. `fn(&P)` keeps the marker `Send`,
    /// `Sync`, and `'static`-for-`P: 'static` while claiming no ownership
    /// for drop-check.
    _payload: PhantomData<fn(&P)>,
}

impl<P: 'static, R: TypedDocEmbedRenderer<P>> TypedEmbedAdapter<P, R> {
    /// The `&dyn Any → &P` cast at the object-safe boundary.
    ///
    /// Unreachable-by-construction: the registry only consults this adapter
    /// after `payload.type_id() == TypeId::of::<P>()`. It can only fail if a
    /// caller takes a renderer handed out by
    /// [`EmbedRendererRegistry::resolve`] for one payload and invokes it
    /// with a DIFFERENT one — a caller bug that must be loud, never a
    /// silently blank embed.
    #[inline]
    fn cast(payload: &dyn Any) -> &P {
        payload.downcast_ref::<P>().unwrap_or_else(|| {
            panic!(
                "embed renderer registered for `{}` was invoked with a payload of \
                 another type. The registry dispatches on TypeId, so this is only \
                 reachable by calling a renderer obtained from \
                 `EmbedRendererRegistry::resolve(a)` with a different payload `b`; \
                 pass each renderer the payload it was resolved for.",
                std::any::type_name::<P>(),
            )
        })
    }
}

impl<P: 'static, R: TypedDocEmbedRenderer<P>> DocEmbedRenderer for TypedEmbedAdapter<P, R> {
    fn intrinsic_size(&self, payload: &dyn Any, wrap_width: f32) -> Option<Size> {
        self.inner.intrinsic_size(Self::cast(payload), wrap_width)
    }
    fn accessibility(&self, payload: &dyn Any) -> Option<openapp_widget::AccessibilityNode> {
        self.inner.accessibility(Self::cast(payload))
    }
    fn layout_key(&self) -> (TypeId, u64) {
        <R as TypedDocEmbedRenderer<P>>::layout_key(&self.inner)
    }

    fn measure(&self, payload: &dyn Any, wrap_width: f32) -> f32 {
        self.inner.measure(Self::cast(payload), wrap_width)
    }

    fn paint(
        &self,
        payload: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
        self.inner.paint(Self::cast(payload), ctx, bounds);
    }

    fn handle(
        &self,
        payload: &dyn Any,
        ctx: &mut openapp_widget::EventCtx<'_>,
        event: &openapp_widget::UiEvent<openapp_geo::space::Committed>,
        bounds: Rect,
    ) -> DocEmbedEvent {
        self.inner.handle(Self::cast(payload), ctx, event, bounds)
    }

    fn offers_resize_handles(&self, payload: &dyn Any) -> bool {
        self.inner.offers_resize_handles(Self::cast(payload))
    }

    fn resize(&self, payload: &dyn Any, requested: Size, wrap_width: f32) -> Option<Size> {
        self.inner
            .resize(Self::cast(payload), requested, wrap_width)
    }

    fn cursor_at(&self, payload: &dyn Any, local: Point) -> Option<CursorIcon> {
        self.inner.cursor_at(Self::cast(payload), local)
    }
}

/// Outcome of [`DocEmbedRenderer::handle`]. See the method docs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocEmbedEvent {
    /// Not consumed — the editor's own behavior applies (block
    /// selection on click).
    Ignored,
    /// Consumed; no payload change (no re-measure / repaint needed
    /// beyond what the embed did through `ctx` itself).
    Handled,
    /// Consumed AND the payload changed — the editor re-measures and
    /// repaints the row (version bump through the block cache).
    Changed,
}

use openapp_geo::{CursorIcon, Size};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
type Point = openapp_geo::space::Point<openapp_geo::space::Local>;

/// Row height for an embed with NO renderer installed (a visible
/// placeholder, not a zero-height hole).
pub const EMBED_FALLBACK_HEIGHT: f32 = 24.0;

/// A registry of app [`DocEmbedRenderer`]s keyed by the CONCRETE Rust
/// type of a [`crate::DocBlock::Embed`] payload, plus one untyped
/// FALLBACK slot — installed on the widget so ONE document can host
/// several embed kinds (images AND display equations AND future
/// callouts), each drawn by its own renderer, instead of a single slot
/// that forces display math to masquerade as a paragraph.
///
/// Typed registrations go in through [`Self::insert`], which takes a
/// [`TypedDocEmbedRenderer<P>`] — a renderer whose own hooks receive `&P`,
/// so the dispatch key and the payload type the renderer is written for
/// cannot diverge (registering a renderer under a foreign key is a compile
/// error, not a silently blank embed). The untyped [`Self::set_fallback`]
/// slot keeps the object-safe [`DocEmbedRenderer`]: a catch-all serves
/// payloads of every type and has no single `P` to bind to.
///
/// Dispatch is by the block payload's `(&dyn Any).type_id()`:
/// [`Self::resolve`] returns the renderer registered for the payload's
/// concrete type, else the fallback, else `None`. The registry itself
/// implements [`DocEmbedRenderer`] with that resolution per method, so
/// it drops straight into [`DocLayoutIndex::relayout_with_embeds`]'s
/// `Option<&dyn DocEmbedRenderer>` seam (via [`Self::seam`]) and every
/// widget interaction call site UNCHANGED; a payload type with NO
/// matching renderer takes the no-renderer path exactly — measure ⇒
/// the 24-pixel fallback height, no resize handles, events [`DocEmbedEvent::Ignored`],
/// no accepted [`DocEmbedRenderer::resize`], no [`DocEmbedRenderer::cursor_at`]
/// (the framework's regions answer the cursor).
///
/// PAINT is the one seam the registry cannot complete alone: the
/// placeholder frame an unknown embed draws is the WIDGET's (filled from
/// the app theme), so [`Self::paint`] is a no-op for an unresolved
/// payload. The widget resolves through [`Self::resolve`] at its paint
/// seam and draws its own placeholder when that is `None`, keeping an
/// unknown-type row byte-identical to the no-renderer path.
#[derive(Clone, Default)]
pub struct EmbedRendererRegistry {
    /// Renderers keyed by their payload's concrete [`TypeId`].
    typed: HashMap<TypeId, Rc<dyn DocEmbedRenderer>>,
    /// The untyped renderer for any payload with no typed registration.
    fallback: Option<Rc<dyn DocEmbedRenderer>>,
    layout_generation: Cell<u64>,
    layout_keys: RefCell<Option<resources::EmbedKeys>>,
}

impl EmbedRendererRegistry {
    /// An empty registry — no typed renderers, no fallback (every embed
    /// takes the no-renderer path until something is registered).
    pub fn new() -> Self {
        Self::default()
    }

    /// Register `renderer` for the CONCRETE payload type `P`. Callable
    /// repeatedly for distinct types; a second registration for the SAME
    /// `P` REPLACES the first (last-wins).
    ///
    /// The renderer must be written for `P` itself
    /// ([`TypedDocEmbedRenderer<P>`]), so the dispatch key and the payload
    /// the renderer's own hooks receive are one type by construction —
    /// registering an image renderer under an equation key does not
    /// compile. A renderer that genuinely serves payloads of any type
    /// belongs in the untyped [`Self::set_fallback`] slot.
    pub fn insert<P: 'static>(&mut self, renderer: impl TypedDocEmbedRenderer<P>) {
        self.layout_generation
            .set(self.layout_generation.get().saturating_add(1));
        self.typed.insert(
            TypeId::of::<P>(),
            Rc::new(TypedEmbedAdapter {
                inner: renderer,
                _payload: PhantomData,
            }),
        );
    }

    /// Register `renderer` for `P` only if no typed renderer for `P` is
    /// registered yet; returns whether it was. A framework's built-in
    /// renderer seeds through this so an app's own registration for the same
    /// payload type always wins, whichever comes first.
    pub fn insert_if_absent<P: 'static>(
        &mut self,
        renderer: impl TypedDocEmbedRenderer<P>,
    ) -> bool {
        if self.typed.contains_key(&TypeId::of::<P>()) {
            return false;
        }
        self.insert::<P>(renderer);
        true
    }

    /// Install (or replace) the untyped FALLBACK renderer — the one
    /// consulted for any payload whose concrete type has no typed
    /// registration. Last-wins.
    pub fn set_fallback(&mut self, renderer: impl DocEmbedRenderer) {
        self.fallback = Some(Rc::new(renderer));
        self.layout_generation
            .set(self.layout_generation.get().saturating_add(1));
    }

    /// The renderer that OWNS `payload`: the typed renderer for its
    /// concrete type if one is registered, else the fallback, else
    /// `None`. The widget resolves through this at the paint seam so an
    /// unresolved payload draws the widget's placeholder frame rather
    /// than nothing.
    pub fn resolve(&self, payload: &dyn Any) -> Option<&dyn DocEmbedRenderer> {
        self.typed
            .get(&payload.type_id())
            .map(|r| r.as_ref())
            .or(self.fallback.as_deref())
    }

    /// True when nothing is registered at all (no typed renderer AND no
    /// fallback) — the registry then behaves exactly like no renderer.
    pub fn is_empty(&self) -> bool {
        self.typed.is_empty() && self.fallback.is_none()
    }

    /// The registry as the measure/interaction seam
    /// [`DocLayoutIndex::relayout_with_embeds`] and the widget expect:
    /// `Some(self)` when anything is registered, `None` when the registry
    /// is empty — so an empty registry preserves the exact no-renderer
    /// layout path (never a spurious `Some` routing through the
    /// registry's fallback-height defaults).
    pub fn seam(&self) -> Option<&dyn DocEmbedRenderer> {
        if self.is_empty() {
            None
        } else {
            Some(self)
        }
    }
}

impl DocEmbedRenderer for EmbedRendererRegistry {
    fn intrinsic_size(&self, payload: &dyn Any, wrap_width: f32) -> Option<Size> {
        self.resolve(payload)?.intrinsic_size(payload, wrap_width)
    }
    fn layout_key(&self) -> (TypeId, u64) {
        self.resource_layout_key()
    }

    fn measure(&self, payload: &dyn Any, wrap_width: f32) -> f32 {
        match self.resolve(payload) {
            Some(r) => r.measure(payload, wrap_width),
            None => EMBED_FALLBACK_HEIGHT,
        }
    }

    fn accessibility(&self, payload: &dyn Any) -> Option<openapp_widget::AccessibilityNode> {
        self.resolve(payload)?.accessibility(payload)
    }
    fn paint(
        &self,
        payload: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
        // A resolved renderer paints; an unresolved payload is a NO-OP
        // here — the widget's own placeholder frame (theme-colored) covers
        // that case, reached because the widget resolves through
        // `resolve` at its paint seam.
        if let Some(r) = self.resolve(payload) {
            r.paint(payload, ctx, bounds);
        }
    }

    fn handle(
        &self,
        payload: &dyn Any,
        ctx: &mut openapp_widget::EventCtx<'_>,
        event: &openapp_widget::UiEvent<openapp_geo::space::Committed>,
        bounds: Rect,
    ) -> DocEmbedEvent {
        match self.resolve(payload) {
            Some(r) => r.handle(payload, ctx, event, bounds),
            None => DocEmbedEvent::Ignored,
        }
    }

    fn offers_resize_handles(&self, payload: &dyn Any) -> bool {
        self.resolve(payload)
            .map(|r| r.offers_resize_handles(payload))
            .unwrap_or(false)
    }

    fn resize(&self, payload: &dyn Any, requested: Size, wrap_width: f32) -> Option<Size> {
        self.resolve(payload)
            .and_then(|r| r.resize(payload, requested, wrap_width))
    }

    fn cursor_at(&self, payload: &dyn Any, local: Point) -> Option<CursorIcon> {
        self.resolve(payload)
            .and_then(|r| r.cursor_at(payload, local))
    }
}

/// Side length of an inline OBJECT with no renderer installed — the
/// inline mirror of the 24-pixel embed fallback height: a square placeholder box
/// the paint fills with a visible frame, never a zero-size hole that
/// would collapse the surrounding text onto the object's byte. Crate-private
/// (every reader is this crate's layout).
pub(crate) const INLINE_OBJECT_FALLBACK: f32 = 24.0;

/// The generic accessible label a screen reader
/// announces for an inline object whose renderer does not override
/// [`DocObjectRenderer::describe`] — and the substitute the doc-tier
/// `AxTextRun` uses when NO renderer is installed at all. A never-empty,
/// short (`<= u8::MAX` bytes) stand-in so an object always reads as ONE
/// addressable character rather than a bare, silent `U+FFFC`.
pub const INLINE_OBJECT_AX_LABEL: &str = "object";

/// App-side renderer for INLINE objects — the U+FFFC
/// run content carried in a paragraph's [`crate::StyledString`] object
/// table. The inline mirror of the block-level [`DocEmbedRenderer`], and
/// OBJECT-SAFE for the same reason: the document model is non-generic, so
/// payloads travel type-erased (`&dyn Any`; apps downcast to their own
/// type). Install one on the widget (`RichDocArea::object_renderer`);
/// without one, an object reserves an `INLINE_OBJECT_FALLBACK`-sized box
/// and paints a placeholder frame.
///
/// The renderer is a PURE measurement + closed local paint seam (payload → size, and
/// payload → pixels), exactly the shape of [`DocEmbedRenderer`] and the
/// IE2 `layout_styled_with_objects` measure hook — never an `on_*` event
/// callback, so it honors reactive-by-design. Event handling (forwarding a
/// click to the object before the editor, the `Changed` version-bump
/// mirror) is a LATER slice; v1 is measure + paint only.
/// App renderers cannot receive the active raw paint context.
/// ```compile_fail
/// struct RawRenderer;
/// impl openapp_text::DocObjectRenderer for RawRenderer {
///     fn measure(&self, _: &dyn std::any::Any, _: &openapp_text::ObjectMeasureCtx) -> openapp_geo::Size { openapp_geo::Size::default() }
///     fn paint(&self, _: &dyn std::any::Any, _: &mut openapp_widget::PaintCtx<'_>,
///         _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
/// }
/// ```
///
/// User-implementable: required `measure`, `paint`; every other item has a default.
pub trait DocObjectRenderer: 'static {
    /// Exact native provider type and equality-only external metric configuration.
    /// Override configuration when it changes without native source/style/width
    /// changes, including reused same-type storage. MAX conservatively disables
    /// reuse. Payload mutation keeps the native touch_object contract.
    fn layout_key(&self) -> (TypeId, u64) {
        (TypeId::of::<Self>(), 0)
    }

    /// The object's intrinsic size in `ctx` — the available inline width plus
    /// the fully resolved EFFECTIVE style of the object's OWN `U+FFFC` character
    /// (*an inline object is styled like the character it
    /// is*). `ctx.style` is the block style (widget base + the paragraph's
    /// font-size / align overrides) with the object's own run-range overrides
    /// folded on top — the same fold every text run gets — so an equation in
    /// a 40px run measures against a 40px style and scales with the surrounding
    /// text; a math renderer may read `ctx.style.weight` / `style` (slant) /
    /// `font_family` too. See [`ObjectMeasureCtx`].
    ///
    /// Version-keyed by the editor (an unchanged object is not re-measured — the
    /// [`crate::ObjectMeasureCache`] discipline, whose key now also covers the
    /// resolved style): a payload change the app signals via
    /// [`crate::StyledString::touch_object`] bumps the version and forces a fresh
    /// call on the next relayout, and any style change misses the cache too.
    fn measure(&self, payload: &dyn std::any::Any, ctx: &ObjectMeasureCtx) -> Size;

    /// Paint using the style accepted for this exact prepared occurrence. The
    /// compatibility default forwards to legacy paint; style-aware renderers
    /// override this entry instead of mutating shared payloads in measure.
    fn paint_styled(
        &self,
        payload: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
        _style: &crate::ObjectPaintCtx,
    ) {
        self.paint(payload, ctx, bounds);
    }
    /// Occurrence-qualified internal baseline, evaluated with the same style as
    /// measurement even on cache hits. The default retains the legacy callback.
    fn baseline_offset_styled(
        &self,
        payload: &dyn Any,
        _context: &ObjectMeasureCtx,
    ) -> Option<f32> {
        self.baseline_offset(payload)
    }

    /// The object's accessible DESCRIPTION —
    /// the human-readable text a screen reader announces IN PLACE of the
    /// object's `U+FFFC` character. The doc-tier `AxTextRun` substitutes
    /// this string for the object char (otherwise an opaque OBJECT
    /// REPLACEMENT the AT reads as nothing), keeping the object exactly
    /// ONE addressable character whose geometry stays its placeholder
    /// rect. Default: the generic label `"object"` — override to
    /// describe the payload (`"equation x squared"`, `"image: logo"`).
    /// The doc tier clamps an over-long description to `u8::MAX` bytes so
    /// the object never splits into multiple accesskit characters.
    fn describe(&self, payload: &dyn std::any::Any) -> String {
        let _ = payload;
        INLINE_OBJECT_AX_LABEL.to_string()
    }

    /// The distance, in logical px, from the object's box BOTTOM
    /// UP to the payload's OWN internal baseline — so the object's internal
    /// baseline can rest on the surrounding text's alphabetic baseline instead
    /// of its box bottom.
    ///
    /// `None` (the default) keeps the historical placement: the box BOTTOM sits
    /// on the text baseline (the [`PlaceholderVerticalAlign::Baseline`]
    /// convention). `Some(d)` shifts the reserved box DOWN by `d` so the point
    /// `d` above its bottom lands on the baseline. For an inline equation whose
    /// own glyphs sit a descent `d` below their internal baseline, return that
    /// descent: the equation's baseline then aligns with the text's and its
    /// descenders hang below, exactly like text (offset = descent).
    ///
    /// # Only for `Baseline` alignment
    /// The offset is consulted ONLY when the object lays out with
    /// [`PlaceholderVerticalAlign::Baseline`] (the doc-tier default). The
    /// `Middle` / `Top` / `Bottom` modes anchor the whole box against the line
    /// box and IGNORE this hook (Skia ignores the baseline params for them).
    ///
    /// # Sanitisation (hardened seam)
    /// The returned value is sanitised before it reaches the shaper: a
    /// non-finite offset (`NaN` / `±Inf`) is treated as `None` (box bottom on
    /// baseline), and a finite offset is CLAMPED to `0.0..=height` — a negative
    /// offset clamps to `0` (never lifts the box above its bottom-on-baseline
    /// position) and an offset past the box height clamps to `height` (box top
    /// on the baseline, never higher). So no payload value can push the object
    /// off the line box.
    ///
    /// # Re-queried per RESHAPE, cached with the shape
    /// The editor queries this alongside `measure` whenever the paragraph
    /// RESHAPES (an edit, a [`crate::StyledString::touch_object`] version bump,
    /// or a width/base-style generation flush). The returned offset is baked
    /// into the shaped paragraph, and a paragraph whose shape is REUSED across
    /// a relayout (unchanged block version) keeps the baked value — so a
    /// payload whose internal baseline moves WITHOUT any size or content
    /// change must signal [`crate::StyledString::touch_object`] (or
    /// [`crate::RichDocModel::touch_object`]) to be picked up, exactly like a
    /// `measure`-relevant payload change. (Unlike `measure`, the offset is not
    /// keyed in the [`crate::ObjectMeasureCache`]: on a reshape it is always
    /// re-read, even when the size itself is a cache hit.)
    fn baseline_offset(&self, payload: &dyn std::any::Any) -> Option<f32> {
        let _ = payload;
        None
    }

    /// Paint the object into its reserved local placeholder rect. `bounds` is
    /// a Local rectangle at zero origin with the reserved size. The editor
    /// installs its actual page/scroll/zoom placement before this callback. The object paints ON TOP of
    /// the paragraph's glyphs and the selection / find bands (the settled
    /// z-order — the U+FFFC's own selection rect IS this rect, so a band
    /// tints the area and the object ink then covers it, exactly like an
    /// atomic-block row).
    fn paint(
        &self,
        payload: &dyn std::any::Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    );

    /// A mouse event over the object's
    /// reserved rect, forwarded BEFORE the editor's own handling — the
    /// inline mirror of [`DocEmbedRenderer::handle`]. `bounds` is the
    /// object's committed-space rect (paint receives a separate local frame; the
    /// event's `pos` lives in). The widget drives this on a DOUBLE-click
    /// over the object (interactive objects — an equation opening its
    /// editor, a chip toggling); a single click, or a returned
    /// [`DocEmbedEvent::Ignored`] (the default), falls through to the
    /// editor's SELECT-AS-UNIT behavior (outline + the object becomes a
    /// one-unit text selection). Return [`DocEmbedEvent::Changed`] after
    /// mutating the (shared, interior-mutable) payload: the editor signals
    /// [`crate::RichDocModel::touch_object`], so `measure` re-runs and the
    /// object repaints through the version-keyed cache; plain
    /// [`DocEmbedEvent::Handled`] consumes the event with pixels untouched.
    /// Payload mutations sit OUTSIDE the editor's undo history (the same
    /// contract as [`DocEmbedRenderer::handle`]'s `Changed`).
    fn handle(
        &self,
        payload: &dyn std::any::Any,
        ctx: &mut openapp_widget::EventCtx<'_>,
        event: &openapp_widget::UiEvent<openapp_geo::space::Committed>,
        bounds: Rect,
    ) -> DocEmbedEvent {
        let _ = (payload, ctx, event, bounds);
        DocEmbedEvent::Ignored
    }
}

/// Painted height of a horizontal-rule block's row (the rule line is
/// centered in it; a paragraph-properties story later makes this
/// styleable).
pub const RULE_BLOCK_HEIGHT: f32 = 18.0;

/// Painted height of a forced page/column break's placeholder row in the
/// continuous (un-paginated) view. Deliberately shorter than a rule
/// block's 18-pixel row: the row is a subtle marker (a short dashed
/// hairline), not content. The paginated view consumes the break as a
/// hard break point instead of a row.
pub const BREAK_BLOCK_HEIGHT: f32 = 14.0;

/// A numbered marker in the paragraph's [`NumberStyle`].
///
/// [`NumberStyle::Auto`] keeps the legacy DEPTH-CYCLED convention — decimal /
/// lower-alpha / lower-roman by `level % 3` (`1.` → `a.` → `i.` → `1.` …), so
/// adjacent levels never repeat a numeral shape and existing documents shape
/// byte-identically. Every FIXED style overrides the cycle and is honoured at
/// EVERY depth (Word/Docs "restart-style-per-paragraph" parity): a
/// [`NumberStyle::Decimal`] item reads `1.` whether it nests at level 0 or 5.
pub(crate) fn counter_label(n: u32, style: NumberStyle) -> String {
    if n == 0 {
        return "0".to_owned();
    }
    numbered_marker(u64::from(n), 0, style)
        .trim_end_matches('.')
        .to_owned()
}

fn numbered_marker(n: u64, level: usize, style: NumberStyle) -> String {
    match style {
        NumberStyle::Auto => match level % 3 {
            0 => format!("{n}."),
            1 => format!("{}.", to_alpha(n)),
            _ => format!("{}.", to_roman(n)),
        },
        NumberStyle::Decimal => format!("{n}."),
        NumberStyle::LowerAlpha => format!("{}.", to_alpha(n)),
        NumberStyle::UpperAlpha => format!("{}.", to_upper_alpha(n)),
        NumberStyle::LowerRoman => format!("{}.", to_roman(n)),
        NumberStyle::UpperRoman => format!("{}.", to_roman(n).to_ascii_uppercase()),
    }
}

/// 1 → `a`, 26 → `z`, 27 → `aa` (bijective base-26, lowercase).
fn to_alpha(mut n: u64) -> String {
    let mut out = Vec::new();
    while n > 0 {
        n -= 1;
        out.push(b'a' + (n % 26) as u8);
        n /= 26;
    }
    out.reverse();
    String::from_utf8(out).expect("ascii")
}

/// 1 → `A`, 26 → `Z`, 27 → `AA` (bijective base-26, uppercase — the
/// [`to_alpha`] twin for [`NumberStyle::UpperAlpha`]).
fn to_upper_alpha(mut n: u64) -> String {
    let mut out = Vec::new();
    while n > 0 {
        n -= 1;
        out.push(b'A' + (n % 26) as u8);
        n /= 26;
    }
    out.reverse();
    String::from_utf8(out).expect("ascii")
}

/// Conventional lowercase Roman numerals through 3999. Larger counters use
/// bounded decimal display while retaining their original numeric intent.
fn to_roman(mut n: u64) -> String {
    if n > 3999 {
        return n.to_string();
    }
    const TABLE: [(u64, &str); 13] = [
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ];
    let mut out = String::new();
    for (v, sym) in TABLE {
        while n >= v {
            out.push_str(sym);
            n -= v;
        }
    }
    out
}

// The one native measured-box resolver. Geometry readers never call providers.
fn prepared_embed_size(
    embed: &crate::rich_doc::DocEmbed,
    width: f32,
    provider: Option<&dyn DocEmbedRenderer>,
) -> Option<Size> {
    if let Some(size) = embed.resolved_size(width) {
        return Some(size);
    }
    let size = provider?.intrinsic_size(embed.payload().as_ref(), width)?;
    if !size.width.is_finite()
        || !size.height.is_finite()
        || size.width <= 0.0
        || size.height <= 0.0
    {
        return None;
    }
    openapp_geo::fit_intrinsic_size(
        size,
        Size {
            width: width.max(1.0),
            height: f32::INFINITY,
        },
        true,
    )
}
fn prepared_embed_height(
    embed: &crate::rich_doc::DocEmbed,
    width: f32,
    provider: Option<&dyn DocEmbedRenderer>,
) -> f32 {
    let height = provider.map_or(EMBED_FALLBACK_HEIGHT, |provider| {
        provider.measure(embed.payload().as_ref(), width)
    });
    if height.is_finite() {
        height.max(1.0)
    } else {
        EMBED_FALLBACK_HEIGHT
    }
}

#[cfg(test)]
mod cowriter_counter_bounds {
    use super::*;
    #[test]
    fn roman_overflow_falls_back_without_changing_the_counter() {
        assert_eq!(counter_label(4, NumberStyle::UpperRoman), "IV");
        assert_eq!(counter_label(3999, NumberStyle::LowerRoman), "mmmcmxcix");
        for number in [4000_u64, u64::from(u32::MAX), u64::MAX] {
            for style in [NumberStyle::LowerRoman, NumberStyle::UpperRoman] {
                assert_eq!(numbered_marker(number, 0, style), format!("{number}."));
            }
            assert_eq!(
                numbered_marker(number, 2, NumberStyle::Auto),
                format!("{number}.")
            );
        }
    }
    #[test]
    fn printed_fields_use_the_same_bounded_number_formatter() {
        let number = u32::MAX;
        for style in [
            NumberStyle::LowerRoman,
            NumberStyle::UpperRoman,
            NumberStyle::Decimal,
        ] {
            assert_eq!(
                crate::DocFieldValue::PrintedPage { number, style }.label(),
                u32::MAX.to_string()
            );
        }
    }
}

/// Left indent of a list item's text (the marker paints in this
/// gutter). Flat v1; nesting multiplies this later (the document
/// lineage uses (level+1) × a unit).
pub const LIST_INDENT: f32 = 28.0;

/// Content padding inset on ALL FOUR sides of every [`BlockLayoutKind::Table`]
/// cell (the word-processor metric). A cell's text shapes at
/// `col_width − 2 × TABLE_CELL_PADDING` and paints/hit-tests inset by
/// `TABLE_CELL_PADDING` from the cell's slot origin, and each row is
/// `content + 2 × TABLE_CELL_PADDING` tall (before the 20-pixel minimum row
/// height).
pub const TABLE_CELL_PADDING: f32 = 6.0;

/// The stock width of every [`BlockLayoutKind::Table`] grid line — the
/// [`DocLayoutIndex::table_rule_width`] default (a conventional 1px
/// document-editor table border).
pub(crate) const DEFAULT_TABLE_RULE_WIDTH: f32 = 1.0;

/// The minimum height of any laid-out [`BlockLayoutKind::Table`] grid row (K4):
/// a row is never shorter than this even when its content + padding would be,
/// so the grid reads as a word-processor table, not a strip of hairlines.
/// Applied AFTER the content+padding measure and the K3
/// [`crate::rich_doc::DocTable::row_min_height`] (the larger of the three wins).
/// The 20px floor matches the row height a document editor gives a table row.
pub const TABLE_ROW_MIN_HEIGHT: f32 = 20.0;

/// The prepared list inset used before shaping body and cell paragraphs.
fn list_indent(props: ParagraphProps) -> f32 {
    if props.list == ListStyle::None {
        0.0
    } else {
        LIST_INDENT * (props.list_level as f32 + 1.0)
    }
}

/// Physical paragraph origin and wrap policy shared by committed/provisional
/// body text and padded cell text. Raw public props use the model normalization
/// contract too; widen arithmetic so finite signed inputs cannot overflow.
fn paragraph_horizontal(props: ParagraphProps, width: f32) -> (f32, f32) {
    let indents = props.indents.normalized();
    let limit = f32::MAX as f64;
    let origin = (indents.left as f64 + list_indent(props) as f64).clamp(-limit, limit) as f32;
    let width = if width.is_nan() { 1.0 } else { width };
    let wrap = (width as f64 - origin as f64 - indents.right as f64).clamp(1.0, limit) as f32;
    (origin, wrap)
}

// The existing paragraph cascade owns explicit neutral Auto intent. Resolve it
// before consulting sequence defaults, rather than inventing another style bank.
fn list_definition_props(
    model: &RichDocModel,
    raw: ParagraphProps,
    formatting: &crate::ParagraphFormatting,
) -> ParagraphProps {
    let mut props = formatting.effective(raw);
    if props.number_style == NumberStyle::Auto
        && !formatting
            .direct
            .contains(crate::ParagraphStyleField::NumberStyle)
    {
        if let Some(definition) = props.list_instance.and_then(|id| model.list_definition(id)) {
            props.number_style =
                definition.levels[props.list_level.min(crate::MAX_LIST_LEVEL) as usize].format;
        }
    }
    props
}

/// One numbering/bullet policy; callers supply a fresh cursor per text story.
/// `None` represents a non-paragraph body block and breaks the sequence.
#[derive(Default)]
struct ListCounters {
    legacy: Vec<u64>,
    explicit: std::collections::BTreeMap<crate::ListInstanceId, Vec<u64>>,
}
fn list_marker_text(
    state: &mut ListCounters,
    props: Option<ParagraphProps>,
    definition: Option<&crate::DocListDefinition>,
) -> Option<String> {
    let Some(props) = props else {
        state.legacy.clear();
        return None;
    };
    if props.list == ListStyle::None {
        state.legacy.clear();
        return None;
    }
    let counters = match props.list_instance {
        Some(id) => state.explicit.entry(id).or_default(),
        None => &mut state.legacy,
    };
    let level = props.list_level.min(crate::MAX_LIST_LEVEL) as usize;
    let word =
        definition.is_some_and(|d| d.counter_policy == crate::DocListCounterPolicy::WordDefault);
    if word {
        if counters.len() <= level {
            counters.resize(level + 1, 0);
        }
        for (index, value) in counters.iter_mut().enumerate().take(level) {
            if *value == 0 {
                *value = u64::from(
                    definition.expect("Word definition").levels[index]
                        .start
                        .get(),
                );
            }
        }
    }
    match props.list {
        ListStyle::None => {
            counters.clear();
            None
        }
        ListStyle::Bullet => {
            if word {
                counters[level] = props.list_start.map_or_else(
                    || {
                        if counters[level] == 0 {
                            u64::from(
                                definition.expect("Word definition").levels[level]
                                    .start
                                    .get(),
                            )
                        } else {
                            counters[level]
                                .checked_add(1)
                                .expect("native list count exhausted")
                        }
                    },
                    |s| u64::from(s.get()),
                );
                counters.truncate(level + 1);
            } else {
                counters.truncate(level);
            }
            const GLYPHS: [&str; 3] = ["\u{2022}", "\u{25E6}", "\u{25AA}"];
            Some(GLYPHS[level % 3].to_string())
        }
        ListStyle::Numbered => {
            if counters.len() <= level {
                counters.resize(level + 1, 0);
            }
            counters[level] = props.list_start.map_or_else(
                || {
                    if counters[level] == 0 {
                        definition.map_or(1, |d| u64::from(d.levels[level].start.get()))
                    } else {
                        counters[level]
                            .checked_add(1)
                            .expect("native list count exhausted")
                    }
                },
                |start| u64::from(start.get()),
            );
            counters.truncate(level + 1);
            Some(numbered_marker(counters[level], level, props.number_style))
        }
    }
}

/// One prepared paragraph inside a table cell's padded content box.
/// Text origin is `(indent, y)`; its optional marker uses the same list policy
/// as body paragraphs. Authored spacing uses the same prepared owner.
#[derive(Clone)]
#[non_exhaustive]
pub struct TableCellParaLayout {
    /// Common original-story spacing receipt, independent of native line height.
    pub transition: PreparedParagraphTransition,
    /// Original content top including resolved paragraph spacing.
    pub y: f32,
    /// Prepared physical left inset plus list inset; all text geometry consumes it.
    pub indent: f32,
    /// Prepared marker text and shape, absent for a non-list paragraph.
    pub marker: Option<(String, Rc<LaidOutParagraph>)>,
    /// Resolved source label geometry; text and tab geometry remain independent.
    pub list_marker: Option<crate::ListMarkerGeometry>,
    /// Styled text shaped inside the content width minus left/list and right insets.
    pub shaped: Rc<LaidOutParagraph>,
    /// Document-order original object IDs parallel to the native placeholder rects.
    /// Shared paint/resources and the one measure-cache sweep retain this binding.
    pub object_ids: Vec<ObjectId>,
    /// Canonical original UTF-8 source bytes parallel to object_ids.
    /// Inert metadata: no payload, model, shape, callback or new clock owner.
    pub object_bytes: Vec<usize>,
}

/// One laid-out CELL of a [`BlockLayoutKind::Table`] grid row: its stacked
/// shaped paragraphs plus the horizontal slot it occupies within the table
/// block. `x` / `width` are relative to the block's left edge — the geometry
/// `rich_doc_area.rs` offsets by the block's `y` to paint and
/// hit-test the cell.
#[derive(Clone)]
#[non_exhaustive]
pub struct TableCellLayout {
    /// Accepted empty bands separating this cell face from its original track.
    /// Content and border projection share these values; raw source stays in
    /// DocTable. Zero preserves the historical collapsed geometry.
    pub spacing: openapp_geo::Insets,
    /// Independent table perimeter fallback for separated border output.
    pub table_borders: crate::DocCellBorders,
    /// Original stable axes captured by native preparation. None only for
    /// manually constructed low-level layouts without original-source identity.
    pub original: Option<(crate::RowId, crate::ColId)>,
    /// Native resolved original unit-edge overrides on this visible perimeter.
    pub border_segments: Vec<PreparedCellBorderSegment>,
    /// Complete original paragraph stack including terminal authored after;
    /// excludes padding, borders, neighbors and row minimum height.
    pub content_height: f32,
    /// One noncollapsible original content lead, after final row sizing.
    /// Physical paragraph windows already include their consumed portion.
    pub content_origin: f32,
    /// Optional resolved original span; x/width below remain base column slots.
    pub span: Option<PreparedCellSpan>,
    /// Native resolved named/direct decoration captured with this immutable layout.
    pub props: crate::DocCellProps,
    /// Left edge of the cell relative to the table block's left edge (the
    /// prefix sum of the resolved column widths before this column).
    pub x: f32,
    /// The cell's resolved column width — the wrap width its paragraphs were
    /// shaped at (columns SHARE the doc wrap width; see
    /// [`BlockLayoutKind::Table`]).
    pub width: f32,
    /// Original shaped paragraphs and their resolved content origins.
    /// An empty cell still owns one semantic empty shaped paragraph.
    pub paras: Vec<TableCellParaLayout>,
}

/// One laid-out ROW of a [`BlockLayoutKind::Table`] grid: its content-sized
/// height (the tallest measured cell in the row) plus the per-column cells
/// that fill it (document column order, one entry per column).
#[derive(Clone)]
#[non_exhaustive]
pub struct TableRowLayout {
    /// Authored original row policy; false keeps whole-row overflow-once.
    pub can_split: bool,
    /// Authored total row minimum, before content sizing or padding/floor.
    pub minimum_height: f32,
    /// Entry-local content top, including the preceding grid border stride.
    pub top: f32,
    /// The row's height = `max(tallest cell stack + 2 × TABLE_CELL_PADDING,
    /// TABLE_ROW_MIN_HEIGHT, K3 row minimum)` (K4) — the largest of the tallest
    /// cell's padded [`LaidOutParagraph`] stack height, the word-processor row
    /// floor, and the row's [`crate::rich_doc::DocTable::row_min_height`]
    /// (`0.0` = content-sized). So a row with a cell that wraps to two lines, or
    /// one dragged to a taller minimum, grows accordingly — never below the
    /// floor, never a fixed constant.
    pub height: f32,
    /// The row's cells in document column order (one per column).
    pub cells: Vec<TableCellLayout>,
}

/// What a laid-out block's row contains — the per-[`BlockLayout`] payload the
/// widget tier paints and hit-tests. One variant per [`crate::rich_doc::DocBlock`]
/// kind: a shaped [`Paragraph`](Self::Paragraph), a shape-free [`Rule`](Self::Rule)
/// / [`Embed`](Self::Embed), or a [`Table`](Self::Table) carrying its laid-out
/// grid rows.
#[derive(Clone)]
pub enum BlockLayoutKind {
    /// A shaped paragraph (shared with any caller that clones it out).
    Paragraph(Rc<LaidOutParagraph>),
    /// A horizontal rule — fixed-height, shape-free.
    Rule,
    /// An app-defined embed — height from the installed
    /// [`DocEmbedRenderer`] (or the fallback), shape-free.
    Embed,
    /// A **table** — a content-sized 2D grid of styled
    /// paragraphs laid out within the doc wrap width. Carries the laid-out
    /// grid rows (document row order): each [`TableRowLayout`]'s height is
    /// `max(tallest cell's stack + 2 × TABLE_CELL_PADDING, TABLE_ROW_MIN_HEIGHT,
    /// K3 row minimum)`, and the owning [`BlockLayout::height`] is
    /// `Σ row heights + rule × (rows + 1)` (`rule` =
    /// [`DocLayoutIndex::table_rule_width`]).
    /// Columns SHARE the doc wrap width
    /// (the doc tier never scrolls horizontally — resolution gives each column
    /// its K3 [`crate::rich_doc::DocTable::col_width`] weight's proportional
    /// share of `width`), so the widest column can never overflow the
    /// document's measure. Shape-free at the block level: the shaped
    /// paragraphs live per-cell in the carried rows, so
    /// [`BlockLayout::shaped`] reports `None` for a table row (it is not a
    /// single shaped paragraph).
    Table(Vec<TableRowLayout>),
    /// A forced PAGE break's placeholder row (pagination P1) —
    /// fixed-height (14 logical pixels), shape-free. A unit variant
    /// on purpose: a layout consumer (the P2 pagination engine, a page
    /// preview reading the index directly) identifies a hard break point
    /// by matching the kind — no payload, no downcast.
    PageBreak,
    /// A forced COLUMN break's placeholder row (pagination P1) — same
    /// shape as [`Self::PageBreak`], distinct so P2 can carve columns vs
    /// pages without consulting the model.
    ColumnBreak,
}

/// One laid-out block: its [`BlockLayoutKind`] content plus its slot in the
/// document's vertical stack (`y` / `height`), its list-marker gutter, and the
/// inline-object ids its placeholder rects bind back to. The unit
/// [`DocLayoutIndex::entries`] yields — a document app zips these against the
/// model's blocks to paint, hit-test, and place carets.
#[derive(Clone)]
#[non_exhaustive]
pub struct BlockLayout {
    /// Accepted destination-qualified embed box; None for measured/non-embed rows.
    pub embed_size: Option<openapp_geo::Size>,
    /// One resolved original-story spacing policy for continuous/paged flow.
    pub transition: PreparedParagraphTransition,
    /// Which block this entry lays out.
    pub id: BlockId,
    /// The block version the layout was computed under.
    pub para_version: u64,
    /// Top of the block in document space (0 = top of document).
    pub y: f32,
    /// Height of the block's row.
    pub height: f32,
    /// Left indent of the block's TEXT (non-zero for list items; the
    /// marker paints in the gutter). Every x the shaped paragraph
    /// reports is relative to the indented text origin.
    pub indent: f32,
    /// Shaped list marker (`•` / `1.`) to paint in the indent gutter,
    /// with its text. Assigned by the per-relayout marker walk —
    /// numbering is NEIGHBOR-dependent (an insertion renumbers
    /// followers), so marker TEXTS are re-derived every relayout; the
    /// SHAPE is reused from the previous build when the paragraph is
    /// identity-matched and the derived text agrees (see
    /// [`DocLayoutIndex`]'s `assign_list_markers` — under an unchanged
    /// generation the shape is a pure function of the text), else
    /// re-shaped fresh.
    pub marker: Option<(String, Rc<LaidOutParagraph>)>,
    /// Resolved source label geometry; text and tab geometry remain independent.
    pub list_marker: Option<crate::ListMarkerGeometry>,
    /// The row's content.
    pub kind: BlockLayoutKind,
    /// Document-order [`ObjectId`]s of the inline
    /// objects this paragraph reserved placeholder boxes for — parallel
    /// to [`LaidOutParagraph::placeholder_rects`] (one id per reserved
    /// rect, same order). EMPTY for a pure-text paragraph (the
    /// byte-identical path) and for structural rows (rule / embed). The
    /// widget paint pairs this with `shaped().authored_placeholder_rects()` to
    /// bind each reserved rect back to its object payload.
    pub object_ids: Vec<ObjectId>,
    /// Original leading header count for table pagination; zero on other blocks.
    pub table_header_rows: u32,
    /// The table grid-line width this block was laid out with — the
    /// [`DocLayoutIndex::table_rule_width`] in force at its layout, `0.0` on
    /// other blocks. The ONE width every table reader takes (the row stride,
    /// the pagination carve, the painted grid, the hit-test), so a reader can
    /// never pair these rows with a different width.
    pub table_rule: f32,
}

// Both prepared carriers project through this one source geometry policy.
fn list_marker_origin_x(
    indent: f32,
    geometry: Option<crate::ListMarkerGeometry>,
    marker: Option<&(String, Rc<LaidOutParagraph>)>,
) -> f32 {
    use openapp_paint::Paragraph as _;
    let geometry = geometry.unwrap_or_else(|| crate::ListMarkerGeometry::new(-LIST_INDENT));
    let advance = if geometry.alignment == crate::ListMarkerAlignment::Left {
        0.0
    } else {
        marker.map_or(0.0, |(_, shape)| shape.intrinsic_size().width)
    };
    geometry.origin_x(indent, advance)
}
impl TableCellParaLayout {
    /// Native marker left edge relative to the padded cell's content origin.
    pub fn marker_origin_x(&self) -> f32 {
        list_marker_origin_x(self.indent, self.list_marker, self.marker.as_ref())
    }
}
impl BlockLayout {
    /// Native marker left edge relative to the paragraph's column/region origin.
    pub fn marker_origin_x(&self) -> f32 {
        list_marker_origin_x(self.indent, self.list_marker, self.marker.as_ref())
    }

    /// The shaped paragraph, when this row IS a paragraph (`None` for
    /// structural rows — rules, embeds, and tables — which caret-addressed
    /// paths never see, per the model's clamp invariant; a table's shaped
    /// cell paragraphs live per-cell in [`BlockLayoutKind::Table`]).
    pub fn shaped(&self) -> Option<&Rc<LaidOutParagraph>> {
        match &self.kind {
            BlockLayoutKind::Paragraph(p) => Some(p),
            BlockLayoutKind::Rule
            | BlockLayoutKind::Embed
            | BlockLayoutKind::Table(_)
            | BlockLayoutKind::PageBreak
            | BlockLayoutKind::ColumnBreak => None,
        }
    }
}

/// Prepared paragraph policy shared by body, cell, provisional and region
/// consumers. Shapes remain owned until the destination installs its one Rc.
struct PreparedStoryParagraph {
    indent: f32,
    shaped: LaidOutParagraph,
    object_ids: Vec<ObjectId>,
    natural_ratio: f32,
    marker_style: TextStyle,
    // Resolved by the existing one rawProps + Formatting preparation.
    spacing: crate::ParagraphSpacing,
    pagination: crate::ParagraphPagination,
}

/// Lexical native reflow request at an original source boundary.
#[derive(Clone)]
pub(crate) enum NativeFlowWindow {
    Paragraph(usize),
    Table(Vec<CellSourceWindow>),
}
#[derive(Clone)]
pub(crate) struct CellSourceWindow {
    pub row: usize,
    pub column: usize,
    pub paragraph: usize,
    pub byte: usize,
}

struct StoryParagraphLayout<'a> {
    width: f32,
    options: ParagraphOptions,
    tabs: &'a crate::ParagraphTabs,
    context_boundary: Option<usize>,
}

/// Per-block layout cache + vertical stacking for a [`RichDocModel`].
///
/// Call [`Self::relayout`] whenever the model, base style, or wrap
/// width may have changed — it is cheap when nothing changed (version
/// check per block, no reshaping). Query the stacked geometry through
/// [`Self::entries`], [`Self::block_at_y`], [`Self::total_height`].
pub struct DocLayoutIndex {
    /// Shared with the reshape recipes of the paragraphs it shaped, so a
    /// released paragraph shapes again against the same fonts.
    engine: Rc<TextLayoutEngine>,
    /// Generation inputs: a change to either flushes every entry.
    base: Option<TextStyle>,
    width: f32,
    /// Vertical gap painted between adjacent blocks (paragraph
    /// spacing; a future paragraph-properties story moves this
    /// per-block).
    block_gap: f32,
    entries: Vec<BlockLayout>,
    /// Version-keyed inline-object measure cache (the
    /// [`DocLayoutIndex`] discipline applied to inline objects) — owned
    /// here, one per document surface, threaded into every
    /// `layout_styled_with_objects` reshape. A paragraph that reshapes
    /// for a text edit re-measures ONLY the objects whose version bumped;
    /// unchanged objects hit the cache (the hook is not called).
    object_cache: ObjectMeasureCache,
    /// The model version the last GC sweep of `object_cache` ran under —
    /// [`Self::relayout_with_renderers`] re-sweeps only when this changes,
    /// so a steady-state relayout (width/theme churn, no edit) stays
    /// allocation-free.
    gc_doc_version: Option<u64>,
    /// The `block_gap` the current `entries` were STACKED with (`NaN`
    /// before the first relayout — never equal, so the first call always
    /// builds). Part of the no-change early-out fingerprint in
    /// [`Self::relayout_with_renderers`]: a [`Self::set_block_gap`] since
    /// the last build makes the stored `y` stack stale, so the early-out
    /// must not fire until a rebuild restacks under the new gap.
    stacked_gap: f32,
    /// The table grid-line width ([`Self::set_table_rule_width`]): the
    /// stroke of every grid line AND the stride a table block reserves for
    /// each one. A layout input like the block gap.
    table_rule: f32,
    /// The `table_rule` the current table entries were LAID OUT with (`NaN`
    /// before the first relayout): a change since re-lays out every table
    /// and defeats the no-change early-out, as `stacked_gap` does for the gap.
    laid_table_rule: f32,
    /// **RDA-PP C3.** Per-font natural-line-ratio cache: the `line_spacing`
    /// multiplier is Word-parity ("2.0 = truly double the NATURAL advance"),
    /// but Skia's `set_height` sizes the line box as a multiple of FONT SIZE.
    /// The bridge is the font's natural ratio `shaped_height / font_size` of a
    /// one-line probe — SIZE-INVARIANT, so it keys on font IDENTITY (family +
    /// weight + slant) only. An effective paragraph multiplier is then
    /// `line_spacing * ratio`. Populated lazily by [`Self::natural_line_ratio`].
    natural_ratio_cache: HashMap<(String, FontWeight, FontStyle), f32>,
    /// The direction of the window the document is shown in. A
    /// paragraph with NO strong character (empty, digits, punctuation) has no
    /// direction of its own and takes this one; a paragraph with a strong
    /// character keeps its own. A generation input: a change reshapes every
    /// block. Set through [`Self::set_window_direction`].
    window_direction: Direction,
    resources: resources::ResourceContext,
    regions: regions::RegionPreparation,
    // Exact reservations that produced the current native shapes. This is an
    // input of this existing owner, not a second field/source/cache clock.
    field_slots: Option<fields::FieldSlotFrame>,
    field_labels: fields::DocFieldLabels,
    field_request: Option<fields::FieldPreparationKey>,
    // SAME immutable accepted output is shared with pages/resources. Only
    // this existing preparer creates it; no second mutable field cache owner.
    field_frame: Option<Rc<fields::PreparedFieldFrame>>,
    field_error: Option<fields::FieldPreparationError>,
}

/// **RDA-PP C3.** Fallback natural-line ratio when the probe engine yields no
/// usable metric — the compile-parity stub reports a shaped height of `0.0`, so
/// the probe ratio is non-positive and this documented constant (a typical
/// Latin line advance ≈ 1.2 × font size) stands in. Never reached on the real
/// Skia backend, where the probe shapes a genuine line.
const FALLBACK_NATURAL_RATIO: f32 = 1.2;

impl DocLayoutIndex {
    /// A fresh index over a new engine (system font collection).
    pub fn new() -> Self {
        Self {
            engine: Rc::new(TextLayoutEngine::new()),
            base: None,
            width: f32::NAN,
            block_gap: 8.0,
            entries: Vec::new(),
            object_cache: ObjectMeasureCache::new(),
            gc_doc_version: None,
            stacked_gap: f32::NAN,
            table_rule: DEFAULT_TABLE_RULE_WIDTH,
            laid_table_rule: f32::NAN,
            natural_ratio_cache: HashMap::new(),
            window_direction: Direction::Ltr,
            resources: resources::ResourceContext::new(),
            regions: regions::RegionPreparation::default(),
            field_slots: None,
            field_labels: fields::DocFieldLabels::default(),
            field_request: None,
            field_frame: None,
            field_error: None,
        }
    }

    /// Supply a frozen localization recipe through the existing preparation
    /// owner. Changing labels retires its live field receipt; already captured
    /// immutable page/export receipts keep their original glyphs and phrases.
    pub fn set_field_labels(&mut self, labels: fields::DocFieldLabels) {
        if self.field_labels != labels {
            self.field_labels = labels;
            self.field_request = None;
            self.field_frame = None;
            self.field_error = None;
        }
    }

    /// Tell the index the direction of the window the document
    /// is shown in (left-to-right until told). A paragraph with no strong
    /// character — empty, digits, punctuation — takes this direction (its
    /// start, its alignment, the empty caret's place); a paragraph with a
    /// strong character keeps its own. A change reshapes every block on the
    /// next relayout; setting the same direction again does nothing.
    pub fn set_window_direction(&mut self, direction: crate::LayoutDirection) {
        let direction = crate::Direction::from(direction);
        if self.window_direction != direction {
            self.window_direction = direction;
            // A generation flush on the next relayout (the stored entries stay
            // readable until then, as after a base-style change).
            self.base = None;
        }
    }

    /// The window direction the index lays its paragraphs out in
    /// (set through [`Self::set_window_direction`]) — the engine fallback a
    /// caller shaping beside the index (the preedit) passes too.
    pub fn window_direction(&self) -> crate::LayoutDirection {
        self.window_direction.into()
    }

    /// The direction a paragraph of `text` is laid out in under
    /// `base`: an explicit base direction wins; otherwise a text with no
    /// strong character takes the window's; otherwise its own (`Auto`).
    fn paragraph_direction(&self, base: &TextStyle, text: &str) -> LayoutDirection {
        if base.direction == LayoutDirection::Auto
            && self.window_direction == Direction::Rtl
            && crate::bidi::first_strong(text).is_none()
        {
            LayoutDirection::Rtl
        } else {
            base.direction
        }
    }

    /// The font's natural line ratio (`shaped_height /
    /// font_size` of a one-line probe), cached by font identity (family +
    /// weight + slant — the ratio is size-invariant). A non-finite / non-
    /// positive probe (the compile-parity stub reports height `0.0`) falls back
    /// to `FALLBACK_NATURAL_RATIO` (1.2).
    fn natural_line_ratio(&mut self, style: &TextStyle) -> f32 {
        let key = (style.font_family.clone(), style.weight, style.style);
        if let Some(&r) = self.natural_ratio_cache.get(&key) {
            return r;
        }
        let probe = self
            .engine
            .layout("Ag", style, f32::INFINITY, self.window_direction.into());
        let h = probe.height();
        let ratio =
            if h.is_finite() && h > 0.0 && style.font_size.is_finite() && style.font_size > 0.0 {
                h / style.font_size
            } else {
                FALLBACK_NATURAL_RATIO
            };
        self.natural_ratio_cache.insert(key, ratio);
        ratio
    }

    /// **RDA-PP C3.** Map a paragraph's (pub, possibly-garbage) `line_spacing`
    /// field + the font's natural `ratio` into the styled-layout
    /// [`ParagraphOptions`].
    ///
    /// The field is `pub`, so it is routed through the
    /// [`finite_positive_line_height`](crate::finite_positive_line_height) SSOT
    /// (a `NaN` / `±Inf` / `<= 0` value falls back to `1.0`) before use.
    /// `1.0` maps to `line_height: None` — no `set_height` override, so a
    /// default paragraph shapes BYTE-IDENTICALLY. Any other multiplier becomes
    /// `Some(spacing * ratio)`: scaling the natural ratio yields Word-parity
    /// spacing (`2.0` = truly double the natural advance).
    fn options_for_spacing(line_spacing: f32, ratio: f32) -> ParagraphOptions {
        let spacing = crate::finite_positive_line_height(Some(line_spacing)).unwrap_or(1.0);
        let line_height = if spacing == 1.0 {
            None
        } else {
            Some(spacing * ratio)
        };
        (ParagraphOptions::default()).with_line_height(line_height)
    }

    /// Shape provisional text with the document's existing paragraph policy.
    /// The document owns shaping policy and engine; the caller caches the result
    /// separately. Changed font/provider inputs invalidate committed preparation;
    /// a subsequent committed relayout rebuilds it with the current resources.
    pub fn layout_provisional_paragraph(
        &mut self,
        text: &crate::StyledString,
        props: crate::ParagraphProps,
        base: &TextStyle,
        width: f32,
    ) -> LaidOutParagraph {
        self.layout_provisional_paragraph_with_objects(text, props, base, width, None)
    }

    /// The same provisional story policy with original object placeholders.
    /// The installed renderer measures object-character style/width through the
    /// committed body/cell cache; no provisional model or second cache is owned.
    pub fn layout_provisional_paragraph_with_objects(
        &mut self,
        text: &crate::StyledString,
        props: crate::ParagraphProps,
        base: &TextStyle,
        width: f32,
        objects: Option<&dyn DocObjectRenderer>,
    ) -> LaidOutParagraph {
        self.layout_provisional_paragraph_formatted(
            text,
            props,
            &crate::ParagraphFormatting::default(),
            base,
            width,
            objects,
        )
    }

    /// Shape provisional text with its original immutable paragraph formatting.
    /// Uses the same resources, run fold and object cache as committed stories.
    pub fn layout_provisional_paragraph_formatted(
        &mut self,
        text: &crate::StyledString,
        props: ParagraphProps,
        formatting: &crate::ParagraphFormatting,
        base: &TextStyle,
        width: f32,
        objects: Option<&dyn DocObjectRenderer>,
    ) -> LaidOutParagraph {
        let update_objects =
            (objects.is_some() || !text.object_positions().is_empty()).then_some(objects);
        self.sync_resources(update_objects, None);
        self.prepare_story_paragraph(
            text,
            props,
            formatting,
            base,
            width,
            NativeStoryInputs {
                objects,
                origin: None,
                fields: None,
                prepared: None,
            },
        )
        .shaped
    }

    /// Number of cached inline-object measures (GC observability): a count
    /// above the document's live object count means retired slots remain (an
    /// [`ObjectId`] never recurs, so a deleted object's measure is dead
    /// weight — swept by the next post-edit [`Self::relayout`]).
    pub fn object_measure_count(&self) -> usize {
        self.object_cache.len()
    }

    /// Set the inter-block gap (logical px). A change restacks on the
    /// next [`Self::relayout`] (stacking is recomputed every relayout
    /// anyway — the gap is not a shape input).
    pub fn set_block_gap(&mut self, gap: f32) {
        self.block_gap = gap.max(0.0);
    }

    /// The inter-block gap (logical px) this index currently stacks blocks
    /// with — the value [`Self::set_block_gap`] last accepted (clamped to
    /// `≥ 0.0`), default `8.0`.
    ///
    /// **Pagination SSOT.** [`crate::DocPageLayout::paginate`] reads this value
    /// off the index it is handed: the engine carves same-column slices with
    /// exactly this spacing, and its incremental repagination fingerprints on
    /// `(setup, block_gap)` equality. It is deliberately NOT a `paginate`
    /// parameter — an earlier signature took one, and a caller passing a
    /// disagreeing gap silently forced a full re-carve every call (defeating the
    /// incremental fast path) *and* yielded page geometry inconsistent with the
    /// index the pages were measured from. To repaginate under a different gap,
    /// change it here ([`Self::set_block_gap`]) and relayout — the index and the
    /// carve then move together.
    pub fn block_gap(&self) -> f32 {
        self.block_gap
    }

    /// Set the table grid-line width (logical px; non-finite or negative
    /// becomes `0`, no line). Every table re-lays out on the next
    /// [`Self::relayout`]: the width is each grid line's stroke AND the
    /// stride its row boundary reserves, so the line, the row stack, the
    /// pagination carve and the hit-test move together. The RichDocArea sets
    /// it from its `table_rule_style` part.
    pub fn set_table_rule_width(&mut self, width: f32) {
        self.table_rule = if width.is_finite() {
            width.max(0.0)
        } else {
            0.0
        };
    }

    /// The table grid-line width ([`Self::set_table_rule_width`], default
    /// `1.0`): a table block's height is `Σ row heights + rule × (rows + 1)`
    /// and each row's `top` sits one rule below its predecessor's bottom.
    /// Each laid-out table carries the width it was laid out with
    /// ([`BlockLayout::table_rule`]) — what the paginator, the paint and the
    /// hit-test read.
    pub fn table_rule_width(&self) -> f32 {
        self.table_rule
    }

    /// Bring the index up to date with `model` under (`base`, `width`).
    ///
    /// Reshapes only blocks whose `(id, para_version)` changed since the
    /// last call; a `base`/`width` change reshapes everything. A call
    /// whose inputs fingerprint-match the current entries (same
    /// generation, same gap, every block identity-matched positionally)
    /// EARLY-OUTS after an O(blocks) integer scan — no drain, no
    /// restack, no marker walk (the redundant-sync hot path); otherwise
    /// the vertical stack (y offsets) is recomputed unconditionally —
    /// O(blocks) arithmetic.
    pub fn relayout(&mut self, model: &RichDocModel, base: &TextStyle, width: f32) {
        self.relayout_with_embeds(model, base, width, None);
    }

    /// [`Self::relayout`] with an app [`DocEmbedRenderer`] measuring
    /// [`DocBlock::Embed`] rows. An embed's row-height precedence is: an
    /// explicit model-set display size ([`crate::rich_doc::DocEmbed::display`])
    /// > the installed renderer's `measure` > 24 logical pixels (no
    /// renderer). Embed heights are version-keyed like paragraph shapes: an
    /// unchanged embed is not re-measured (and a `set_embed_display` change
    /// bumps the block version, so it re-lays-out). Thin forward over
    /// [`Self::relayout_with_renderers`] with no inline-object renderer.
    ///
    /// A [`DocBlock::Table`] row is laid out here too, via
    /// `Self::layout_table`: its columns are resolved as their K3
    /// [`crate::rich_doc::DocTable::col_width`] weights' proportional shares of
    /// the doc wrap width (the doc tier never scrolls horizontally — reading
    /// the [`crate::rich_doc::DocTable`] payload through
    /// [`DocBlock::as_table`]), each cell is measured through the SAME
    /// [`crate::TextLayoutEngine::layout_styled`] path a paragraph uses at its
    /// column width, and the block's [`BlockLayout::height`] is the SUMMED
    /// grid-row heights (each row = `max(tallest cell, K3 row minimum)`) —
    /// version-keyed by the table's block version like every other block.
    pub fn relayout_with_embeds(
        &mut self,
        model: &RichDocModel,
        base: &TextStyle,
        width: f32,
        embeds: Option<&dyn DocEmbedRenderer>,
    ) {
        self.relayout_with_renderers(model, base, width, embeds, None);
    }

    /// [`Self::relayout_with_embeds`] plus an app
    /// [`DocObjectRenderer`] measuring the INLINE objects a paragraph
    /// carries (its `U+FFFC` run content). A paragraph that carries
    /// objects shapes through
    /// [`crate::TextLayoutEngine::layout_styled_with_objects`] (reserving
    /// a measured placeholder box per object, its ids recorded on
    /// [`BlockLayout::object_ids`]); a PURE-TEXT paragraph keeps the
    /// existing [`crate::TextLayoutEngine::layout_styled`] path
    /// byte-identically. With no object renderer installed, an object
    /// still reserves an `INLINE_OBJECT_FALLBACK`-sized box (the paint
    /// draws a placeholder frame) — never a zero-size hole.
    ///
    /// Object measures are version-keyed through the index's owned
    /// [`crate::ObjectMeasureCache`]: an unchanged object hits the cache
    /// on a reshape; a [`crate::StyledString::touch_object`] version bump
    /// forces exactly that object's re-measure.
    #[allow(clippy::too_many_arguments)]
    pub fn relayout_with_renderers(
        &mut self,
        model: &RichDocModel,
        base: &TextStyle,
        width: f32,
        embeds: Option<&dyn DocEmbedRenderer>,
        objects: Option<&dyn DocObjectRenderer>,
    ) {
        self.relayout_native_sources(
            model,
            base,
            width,
            model.page_setup().content_width(),
            embeds,
            objects,
        );
    }

    // The outer accepted-page preparation supplies the CURRENT request's
    // full regional text width independently of the body's column width.
    // Legacy continuous relayout keeps its original model page-setup input.
    #[allow(clippy::too_many_arguments)]
    fn relayout_native_sources(
        &mut self,
        model: &RichDocModel,
        base: &TextStyle,
        width: f32,
        region_width: f32,
        embeds: Option<&dyn DocEmbedRenderer>,
        objects: Option<&dyn DocObjectRenderer>,
    ) {
        self.sync_resources(Some(objects), Some(embeds));
        self.prepare_unpaged_fields(
            model,
            base,
            NativeSourceInputs {
                width,
                region_width,
                embeds,
                objects,
                fields: None,
            },
        );
    }

    // One outer resource request may perform several actual prepare/carve
    // passes. Re-entering the public wrapper here would flush ordinary MAX
    // object measures between passes. Field slots are a borrowed request input.
    fn relayout_native_sources_in_context(
        &mut self,
        model: &RichDocModel,
        base: &TextStyle,
        inputs: NativeSourceInputs<'_, '_, '_>,
    ) {
        let NativeSourceInputs {
            width,
            region_width,
            embeds,
            objects,
            mut fields,
        } = inputs;
        if fields.is_none() {
            self.field_request = None;
            self.field_frame = None;
            self.field_error = None;
        }
        let invalidated = match fields.as_deref() {
            Some(pass) => pass.sources_needing_shape(self.field_slots.as_ref()),
            None => self
                .field_slots
                .as_ref()
                .map(|old| old.source_addresses().collect())
                .unwrap_or_default(),
        };
        self.field_slots = fields
            .as_deref()
            .and_then(|pass| pass.slot_frame().cloned());
        if !invalidated.is_empty() {
            // Remove only affected original body/table receipts from the
            // existing reuse pool. Original versions/IDs are never bumped.
            self.entries.retain(|entry| {
                !invalidated.iter().any(|address| match address {
                    crate::DocAddress::Document { block, .. } => *block == entry.id,
                    crate::DocAddress::Cell { table, .. } => *table == entry.id,
                    crate::DocAddress::Region { .. } => false,
                })
            });
            if invalidated
                .iter()
                .any(|address| matches!(address, crate::DocAddress::Region { .. }))
            {
                self.invalidate_region_resources();
            }
        }
        self.sync_regions(model, base, region_width, objects, fields.as_deref_mut());
        let width = if width.is_finite() && width > 0.0 {
            width
        } else {
            1.0
        };
        let generation_changed = self.base.as_ref() != Some(base) || self.width != width;
        if generation_changed {
            self.entries.clear();
            self.base = Some(base.clone());
            self.width = width;
        }

        // No-change EARLY-OUT (perf: the paged keystroke decomposition showed
        // ~64 redundant relayout calls per frame, each a full drain + rebuild
        // + marker re-shape). The current `entries` are already the exact
        // output for these inputs when the generation (base + width) is
        // unchanged, the stacking gap is the one the stored `y`s were built
        // with, and every block matches its entry by IDENTITY — the same
        // `(BlockId, version)` fingerprint the per-block reuse below keys on
        // (ALL model mutations route through the version bump, see
        // `RichDocModel::touch`), checked positionally so an insert / remove
        // / reorder always misses. The scan is O(blocks) integer compares
        // with zero allocation; renderer measures are version-keyed like
        // every other shape (an unchanged block never re-consults its
        // renderer — the pre-existing reuse semantic), so an equal
        // fingerprint means a byte-identical rebuild and the call returns.
        if !generation_changed
            && self.stacked_gap == self.block_gap
            && self.laid_table_rule == self.table_rule
            && self.entries.len() == model.block_count()
            && self
                .entries
                .iter()
                .zip(model.blocks())
                .all(|(e, b)| e.id == b.id() && e.para_version == b.version())
        {
            self.gc_current_objects(model);
            return;
        }

        // Previous shapes for reuse — POSITIONAL fast path first (a rebuild
        // is almost always a single-block edit, so entry `i` still describes
        // block `i`; taking it by index skips hashing every block id), with a
        // lazily-built identity map as the fallback the moment a block is
        // DISPLACED (insert / remove / reorder shifts every follower, so the
        // remaining slots drain into the map once and stay there).
        struct PrevPool {
            slots: Vec<Option<BlockLayout>>,
            map: Option<HashMap<BlockId, BlockLayout>>,
        }
        impl PrevPool {
            fn take(&mut self, i: usize, id: BlockId) -> Option<BlockLayout> {
                if let Some(slot) = self.slots.get_mut(i) {
                    if slot.as_ref().is_some_and(|e| e.id == id) {
                        return slot.take();
                    }
                }
                self.map
                    .get_or_insert_with(|| {
                        self.slots
                            .iter_mut()
                            .filter_map(|s| s.take())
                            .map(|e| (e.id, e))
                            .collect()
                    })
                    .remove(&id)
            }
        }
        let mut prev = PrevPool {
            slots: std::mem::take(&mut self.entries)
                .into_iter()
                .map(Some)
                .collect(),
            map: None,
        };

        let mut stack = ParagraphStack::new(self.block_gap, StackOrder::Body);
        let mut entries = Vec::with_capacity(model.block_count());
        for (block_i, block) in model.blocks().enumerate() {
            // Marker carried from the previous build for an identity-matched
            // paragraph (version unchanged ⇒ same font_size / line_spacing;
            // generation unchanged ⇒ same base style). `assign_list_markers`
            // re-derives the marker TEXT (numbering is neighbor-dependent)
            // and reuses this shape only when the text agrees — else it
            // re-shapes. A non-carrying arm leaves `None` (fresh shape).
            let mut embed_size = None;
            let mut carried_marker = None;
            let mut spacing = crate::ParagraphSpacing::default();
            let mut pagination = crate::ParagraphPagination::default();
            let (kind, height, object_ids) = match block {
                DocBlock::Paragraph(para) => {
                    let reuse = prev
                        .take(block_i, para.id())
                        .filter(|e| e.para_version == para.version())
                        .and_then(|e| match &e.kind {
                            BlockLayoutKind::Paragraph(p) => Some((
                                Rc::clone(p),
                                e.height,
                                e.object_ids.clone(),
                                e.marker,
                                e.transition.original_spacing(),
                                e.transition.pagination(),
                            )),
                            BlockLayoutKind::Rule
                            | BlockLayoutKind::Embed
                            | BlockLayoutKind::Table(_)
                            | BlockLayoutKind::PageBreak
                            | BlockLayoutKind::ColumnBreak => None,
                        });
                    match reuse {
                        Some((shaped, height, ids, marker, authored_spacing, policy)) => {
                            pagination = policy;
                            spacing = authored_spacing;
                            carried_marker = marker;
                            (BlockLayoutKind::Paragraph(shaped), height, ids)
                        }
                        None => {
                            let prepared = self.prepare_story_paragraph(
                                para.text(),
                                para.props(),
                                para.formatting(),
                                base,
                                width,
                                NativeStoryInputs {
                                    objects,
                                    origin: Some(crate::DocAddress::Document {
                                        block: para.id(),
                                        pos: crate::BytePos(0),
                                        affinity: crate::Affinity::Downstream,
                                    }),
                                    fields: fields.as_deref_mut(),
                                    prepared: None,
                                },
                            );
                            spacing = prepared.spacing;
                            pagination = prepared.pagination;
                            let height = prepared.shaped.height();
                            (
                                BlockLayoutKind::Paragraph(Rc::new(prepared.shaped)),
                                height,
                                prepared.object_ids,
                            )
                        }
                    }
                }
                DocBlock::Rule(_) => (BlockLayoutKind::Rule, RULE_BLOCK_HEIGHT, Vec::new()),
                DocBlock::PageBreak(_) => {
                    (BlockLayoutKind::PageBreak, BREAK_BLOCK_HEIGHT, Vec::new())
                }
                DocBlock::ColumnBreak(_) => {
                    (BlockLayoutKind::ColumnBreak, BREAK_BLOCK_HEIGHT, Vec::new())
                }
                DocBlock::Embed(e) => {
                    let reuse = prev
                        .take(block_i, e.id())
                        .filter(|entry| entry.para_version == e.version())
                        .filter(|entry| matches!(entry.kind, BlockLayoutKind::Embed));
                    let height = if let Some(entry) = reuse {
                        embed_size = entry.embed_size;
                        entry.height
                    } else {
                        embed_size = prepared_embed_size(e, width, embeds);
                        embed_size.map_or_else(
                            || prepared_embed_height(e, width, embeds),
                            |size| size.height.max(1.0),
                        )
                    };
                    (BlockLayoutKind::Embed, height, Vec::new())
                }

                // Phase 7.7 GR5 (p7-7-26): a table block lays out as
                // content-sized grid rows within the doc wrap width. Version-
                // keyed reuse mirrors the embed arm — a table whose block
                // version is unchanged (no structure op since the last
                // relayout) reuses its laid-out rows + height rather than
                // re-shaping every cell. A fresh/bumped table re-measures via
                // `layout_table` (columns share the wrap width; each cell
                // measured through the same `layout_styled` path a paragraph
                // uses; row height = max over cells; block height = Σ rows +
                // intra-table gaps).
                DocBlock::Table(table) => {
                    let rule_unchanged = self.laid_table_rule == self.table_rule;
                    let reuse = prev
                        .take(block_i, table.id())
                        .filter(|le| rule_unchanged && le.para_version == table.version())
                        .and_then(|le| match le.kind {
                            BlockLayoutKind::Table(rows) => Some((rows, le.height)),
                            _ => None,
                        });
                    match reuse {
                        Some((rows, height)) => (BlockLayoutKind::Table(rows), height, Vec::new()),
                        None => {
                            let (rows, height) = self.layout_table(
                                table,
                                base,
                                width,
                                objects,
                                fields.as_deref_mut(),
                            );
                            (BlockLayoutKind::Table(rows), height, Vec::new())
                        }
                    }
                }
            };
            let (y, transition) = stack.push(spacing, height);
            let transition = transition.with_pagination(pagination);
            entries.push(BlockLayout {
                embed_size,
                transition,
                id: block.id(),
                para_version: block.version(),
                y,
                height,
                indent: 0.0,
                marker: carried_marker,
                list_marker: block
                    .as_paragraph()
                    .and_then(|p| p.effective_props().list_marker),
                kind,
                object_ids,
                table_header_rows: match block {
                    DocBlock::Table(table) => table.header_rows(),
                    _ => 0,
                },
                table_rule: match block {
                    DocBlock::Table(_) => self.table_rule,
                    _ => 0.0,
                },
            });
        }
        self.entries = entries;
        self.stacked_gap = self.block_gap;
        self.laid_table_rule = self.table_rule;
        // Phase 8 / IE2 bounded-growth GC: an edit that removed inline
        // objects strands their measure slots (an ObjectId never recurs; an
        // undo that revives one re-measures on the next cache miss). Gated on
        // the document version so a steady-state relayout (width/theme churn,
        // no edit) never allocates the live-id list. Read the completed prepared
        // entries, including original cell paragraphs, rather than a body-only
        // model walk. No dense sparse-grid scan or second object cache.
        self.gc_current_objects(model);
        self.assign_list_markers(model, base);
        // Restack: list indent narrows wrap (heights computed above
        // already used the narrowed wrap via the per-block style path),
        // but marker assignment set `indent` AFTER the y pass — the y
        // stack itself is indent-independent, so no second pass needed.
    }

    // One native live union, including region-only edit/early-return paths.
    fn gc_current_objects(&mut self, model: &RichDocModel) {
        let doc_version = model.version();
        if self.gc_doc_version != Some(doc_version) {
            self.gc_doc_version = Some(doc_version);
            if !self.object_cache.is_empty() {
                // Prepared entries are the current live union, including reused
                // cell shapes. Duplicate occurrences of one ID cannot mask dead
                // slots, so always sweep rather than comparing occurrence counts.
                let mut live = Vec::new();
                for entry in &self.entries {
                    live.extend(entry.object_ids.iter().copied());
                    if let BlockLayoutKind::Table(rows) = &entry.kind {
                        for row in rows {
                            for cell in &row.cells {
                                for para in &cell.paras {
                                    live.extend(para.object_ids.iter().copied());
                                }
                            }
                        }
                    }
                }
                // A selected source stays live even when its raw metrics are
                // invalid. Keep those original measure slots for truthful
                // typed errors on cache hits; no failed geometry is published.
                for &region in self.regions.sources.keys() {
                    let source = model
                        .region(region)
                        .expect("current potential region source");
                    for paragraph in source.paragraphs() {
                        live.extend(paragraph.text().objects().map(|(id, _, _)| id));
                    }
                }
                self.object_cache.retain_live(&live);
            }
        }
    }

    /// One pure-text/object-placeholder policy and one cache for body and cells.
    /// Apply paragraph style, physical insets, line spacing and original
    /// inline objects once through the existing native shape/cache owner.
    fn prepare_story_paragraph(
        &mut self,
        text: &crate::StyledString,
        raw: ParagraphProps,
        formatting: &crate::ParagraphFormatting,
        base: &TextStyle,
        width: f32,
        inputs: NativeStoryInputs<'_, '_, '_>,
    ) -> PreparedStoryParagraph {
        self.prepare_story_paragraph_window(text, raw, formatting, base, (width, 0), inputs)
    }

    fn prepare_story_paragraph_window(
        &mut self,
        original: &crate::StyledString,
        raw: ParagraphProps,
        formatting: &crate::ParagraphFormatting,
        base: &TextStyle,
        (width, start): (f32, usize),
        inputs: NativeStoryInputs<'_, '_, '_>,
    ) -> PreparedStoryParagraph {
        let context;
        let text = if start > 0 {
            let mut value = original.clone();
            crate::TextModel::replace(
                &mut value,
                crate::BytePos(start)..crate::BytePos(start),
                "\u{2028}",
            )
            .expect("native source boundary");
            context = value;
            &context
        } else {
            original
        };
        let mut inputs = inputs;
        if start > 0 {
            if let Some(
                crate::DocAddress::Document { pos, .. }
                | crate::DocAddress::Cell { pos, .. }
                | crate::DocAddress::Region { pos, .. },
            ) = &mut inputs.origin
            {
                pos.0 = pos.0.saturating_sub(start);
            }
        }
        let props = formatting.effective(raw);
        let defaults = formatting.character_defaults(raw);
        let style = TextStyle {
            align: props.align,
            font_size: base.own_size(props.font_size),
            direction: self.paragraph_direction(base, original.as_str()),
            ..base.clone()
        };
        use crate::ShapedRunStyle as _;
        let marker_style = crate::layout::resolved_over_base(&defaults.resolve(), &style);
        let natural_ratio = self.natural_line_ratio(&marker_style);
        let mut options = Self::options_for_spacing(props.line_spacing, natural_ratio);
        options.overflow_wrap = props.overflow_wrap;
        options.first_line = crate::layout_types::normalized_first_line(props.indents.first_line);
        let (indent, wrap) = paragraph_horizontal(props, width);
        let tabs = formatting.effective_tabs();
        let layout = StoryParagraphLayout {
            width: wrap,
            options,
            tabs: &tabs,
            context_boundary: (start > 0).then_some(start),
        };
        let (shaped, object_ids) =
            self.shape_story_paragraph(text, &defaults, (formatting, raw), &style, layout, inputs);
        let object_bytes: Vec<_> = text.objects().map(|(_, byte, _)| byte.0).collect();
        let shaped = shaped
            .with_context_boundary(original.as_str(), start, &object_bytes)
            .expect("native original context projection");
        PreparedStoryParagraph {
            indent,
            shaped,
            object_ids,
            natural_ratio,
            marker_style,
            spacing: props.spacing,
            pagination: props.pagination.normalized(),
        }
    }

    fn shape_story_paragraph(
        &mut self,
        text: &crate::StyledString,
        defaults: &crate::RichStyle,
        source: (&crate::ParagraphFormatting, ParagraphProps),
        style: &TextStyle,
        layout: StoryParagraphLayout<'_>,
        inputs: NativeStoryInputs<'_, '_, '_>,
    ) -> (LaidOutParagraph, Vec<ObjectId>) {
        let StoryParagraphLayout {
            width: wrap,
            options,
            tabs,
            context_boundary,
        } = layout;
        let NativeStoryInputs {
            objects: renderer,
            origin,
            mut fields,
            mut prepared,
        } = inputs;
        let objects: Vec<InlineObject> = text
            .objects()
            .map(|(id, pos, payload)| InlineObject {
                id,
                pos,
                version: text.object_version(id).unwrap_or(0),
                // Semantic fields obtain size AND baseline atomically from the
                // accepted native reservation, before the ordinary object cache.
                // The opaque application baseline callback must never see them.
                baseline_offset: None,
                payload,
                align: PlaceholderVerticalAlign::Baseline,
            })
            .collect();
        let engine = &self.engine;
        let fallback = self.window_direction;
        let mut field_measure = |id,
                                 byte: crate::BytePos,
                                 payload: &Rc<dyn Any>,
                                 context: &ObjectMeasureCtx,
                                 run: &crate::ResolvedRunStyle| {
            if context_boundary.is_some_and(|start| byte.0 < start) {
                return Some((
                    Size {
                        width: 0.0,
                        height: 0.0,
                    },
                    Some(0.0),
                ));
            }
            let byte = crate::BytePos(
                context_boundary
                    .filter(|start| byte.0 >= *start + 3)
                    .map_or(byte.0, |_| byte.0 - 3),
            );
            if let Some(fields) = fields.as_deref_mut() {
                return fields.measure(
                    origin,
                    fields::FieldMeasureInput {
                        object: id,
                        local: byte,
                        payload,
                        context,
                        run,
                    },
                    engine,
                    fallback,
                );
            }
            if let Some((inputs, available)) = prepared.as_mut() {
                if !payload.is::<crate::rich_doc::NativeFieldSource>() {
                    return None;
                }
                if let Some(metrics) = inputs.measure(id, payload, context, run) {
                    return Some(metrics);
                }
                **available = false;
                return Some((
                    Size {
                        width: 0.0,
                        height: 0.0,
                    },
                    Some(0.0),
                ));
            }
            // No accepted physical context: a semantic field stays unavailable
            // and never escapes to an opaque application renderer/cache.
            payload
                .is::<crate::rich_doc::NativeFieldSource>()
                .then_some((
                    Size {
                        width: 0.0,
                        height: 0.0,
                    },
                    Some(0.0),
                ))
        };
        let transient_measure: Option<crate::inline_object::TransientObjectMeasure<'_>> =
            if context_boundary.is_some()
                || objects
                    .iter()
                    .any(|object| object.payload.is::<crate::rich_doc::NativeFieldSource>())
            {
                Some(&mut field_measure)
            } else {
                None
            };
        let mut baseline = |payload: &Rc<dyn Any>, context: &ObjectMeasureCtx| {
            if payload.is::<crate::rich_doc::NativeFieldSource>() {
                None
            } else {
                renderer
                    .and_then(|renderer| renderer.baseline_offset_styled(payload.as_ref(), context))
            }
        };
        let shaped = self.engine.layout_native_with_objects(
            text,
            defaults,
            source,
            crate::inline_object::ObjectLayoutRequest {
                objects: &objects,
                base: style,
                width: wrap,
                opts: options,
                cache: &mut self.object_cache,
                transient_measure,
                baseline: Some(&mut baseline),
                measure: |_id, payload: &Rc<dyn Any>, ctx: &ObjectMeasureCtx| {
                    renderer.map_or(
                        Size {
                            width: INLINE_OBJECT_FALLBACK,
                            height: INLINE_OBJECT_FALLBACK,
                        },
                        |r| r.measure(payload.as_ref(), ctx),
                    )
                },
                fallback: self.window_direction,
            },
            tabs,
        );
        let ids = shaped.object_ids().to_vec();
        let paragraph = shaped.into_paragraph().with_wrap_request(wrap);
        if !objects.is_empty()
            || context_boundary.is_some()
            || crate::TextModel::composition_range(text).is_some()
        {
            // Inline objects and fields are measured through the caller's
            // renderers, a source window is remapped after shaping, and a
            // composition is input in flight: none can be repeated from
            // here, so these stay shaped.
            return (paragraph, ids);
        }
        // Plain styled text: the shaping call above depends only on values
        // that can be kept, so the paragraph may release its shaped state
        // and repeat the call when it is read again.
        let engine = Rc::clone(&self.engine);
        // The source alone: a clone would carry the string's undo history.
        let (text, defaults, formatting, raw) = (
            text.capture_source(),
            defaults.clone(),
            source.0.clone(),
            source.1,
        );
        let (style, tabs, fallback) = (style.clone(), tabs.clone(), self.window_direction);
        let reshape = move || {
            engine
                .layout_native_with_objects(
                    &crate::StyledString::from_source(text.clone()),
                    &defaults,
                    (&formatting, raw),
                    crate::inline_object::ObjectLayoutRequest {
                        objects: &[],
                        base: &style,
                        width: wrap,
                        opts: options,
                        cache: &mut ObjectMeasureCache::new(),
                        transient_measure: None,
                        baseline: None,
                        measure: |_id, _payload: &Rc<dyn Any>, _ctx: &ObjectMeasureCtx| Size {
                            width: INLINE_OBJECT_FALLBACK,
                            height: INLINE_OBJECT_FALLBACK,
                        },
                        fallback,
                    },
                    &tabs,
                )
                .into_paragraph()
                .with_wrap_request(wrap)
        };
        (paragraph.with_reshape(Rc::new(reshape)), ids)
    }

    /// Lay out a [`DocTable`] block as content-sized grid
    /// rows within the doc wrap `width`, returning `(rows, block_height)`.
    ///
    /// **G86 — auto-fill vs. explicit width.** By default ([`DocTable::width`]
    /// is `None`) the table fills the whole wrap, described below. Once an
    /// outer-border drag gives the table an EXPLICIT
    /// [`width`](crate::rich_doc::DocTable::width) it lays out at THAT width
    /// (columns share it, not the wrap), offset from the content-left by
    /// [`x_offset`](crate::rich_doc::DocTable::x_offset) and clamped so
    /// `x_offset + width <= wrap`. Everything below is the shared-the-wrap
    /// resolution, which is exactly the explicit path with the table width
    /// equal to the wrap and a zero offset.
    ///
    /// Columns SHARE the resolved table width (the doc tier NEVER scrolls horizontally):
    /// resolution reads the K3 per-column WEIGHTS
    /// ([`crate::rich_doc::DocTable::col_width`], the width SSOT) and gives each
    /// column its weight's proportional share of `width`, so the widest column
    /// can never overflow the document's measure. When the stored weight sum
    /// equals the wrap width the resolved widths are px-EXACT (uniform default
    /// weights reproduce the historic even split byte-for-byte); otherwise they
    /// scale proportionally. A degenerate weight total (non-finite or `<= 0`)
    /// falls back to an even split, and every resolved width is floored at
    /// `1.0` (the sub-pixel-wrap guard). Every cell — read from the wrapped GR1
    /// [`crate::rich_doc::DocTable::grid`], an unset cell defaulting to an empty
    /// [`StyledParagraphCell`] — is measured through the SAME
    /// [`crate::TextLayoutEngine::layout_styled`] path a `DocBlock::Paragraph`
    /// uses (its per-cell alignment / font-size override applied over `base`,
    /// mirroring the paragraph arm's `block_style` build), at its resolved
    /// column width. Each grid row's height is
    /// `max(tallest cell, K3 row minimum)` (the consumer's row-divider drag,
    /// [`crate::rich_doc::DocTable::row_min_height`]; `0.0` = content-sized); the
    /// block height is `Σ row heights + rule × (rows + 1)` (`rule` =
    /// [`Self::table_rule_width`]) — so a cell that wraps to two lines, or a row dragged
    /// to a taller minimum, makes its row (and the block) taller. Each row
    /// carries `content + 2 × TABLE_CELL_PADDING`, floored at the 20-pixel
    /// minimum row height.
    fn layout_table(
        &mut self,
        dt: &DocTable,
        base: &TextStyle,
        width: f32,
        objects: Option<&dyn DocObjectRenderer>,
        fields: Option<&mut fields::FieldMeasurePass<'_>>,
    ) -> (Vec<TableRowLayout>, f32) {
        self.layout_table_window(dt, base, width, objects, fields, &[])
    }
    fn layout_table_window(
        &mut self,
        dt: &DocTable,
        base: &TextStyle,
        width: f32,
        objects: Option<&dyn DocObjectRenderer>,
        mut fields: Option<&mut fields::FieldMeasurePass<'_>>,
        windows: &[CellSourceWindow],
    ) -> (Vec<TableRowLayout>, f32) {
        let col_count = dt.cols() as usize;
        let row_count = dt.rows() as usize;
        if col_count == 0 || row_count == 0 {
            return (Vec::new(), 0.0);
        }
        // K4 COLUMNS: columns share the wrap `width` PROPORTIONALLY to their K3
        // weights ([`DocTable::col_width`], the SSOT). Sum the weights; a
        // degenerate total (non-finite or `<= 0`) falls back to the historic even
        // split (`width / col_count`). Each column's resolved px width is its
        // weight's share of the wrap, floored at `1.0` (the same
        // degenerate-narrow-doc floor the even split used); `x` is the prefix
        // sum. When the stored weight sum EQUALS the wrap width the resolved
        // widths are px-exact (and exactly tile the wrap); otherwise they scale
        // proportionally — either way the columns share the wrap with no
        // horizontal overflow (the doc tier never scrolls horizontally), except
        // where the `1.0` floor binds on a sub-pixel wrap.
        // U5-20 — the table's laid-out extent follows its [`TableSizing`].
        // FILL (the default) shares the whole `width` wrap byte-for-byte as
        // before, the column widths read as weights. FIXED lays the table out
        // at its own `Σ col_width` px and FIT-CONTENT at `Σ` of its columns'
        // natural content widths, both offset from the content-left by
        // [`DocTable::x_offset`] and CLAMPED so `x_offset + table_w <= wrap`
        // (the heat-3 ruling: the columns scale down proportionally, the grid
        // never overflows the measure), floored at `1.0`. A degenerate column
        // total falls back to filling the wrap (the sanitation boundary).
        // Raw signed offsets survive replay. Positive offsets beyond the frame
        // are projected back inside it, without normalizing authored source.
        // Negative offsets intentionally outdent the leading edge. All sizing
        // modes share this same origin and trailing budget, including RTL.
        let x_off = dt.x_offset().min((width - width.min(1.0)).max(0.0));
        let avail = (f64::from(width) - f64::from(x_off)).min(f64::from(f32::MAX)) as f32;
        let weights: Vec<f32> = match dt.sizing() {
            TableSizing::FitContent => self.natural_column_widths(dt, base, avail, objects),
            _ => (0..col_count).map(|c| dt.col_width(c as u32)).collect(),
        };
        let outer = dt.outer_spacing();
        let gaps = f64::from(outer) * (col_count as f64 + 1.0);
        let total: f64 = weights.iter().map(|w| f64::from(*w)).sum();
        let use_weights = total.is_finite() && total > 0.0;
        let table_w = match dt.sizing() {
            TableSizing::Fill => avail,
            _ if use_weights => ((total + gaps).min(f64::from(avail))) as f32,
            _ => avail,
        };
        let mut col_x = Vec::with_capacity(col_count);
        let mut col_w = Vec::with_capacity(col_count);
        // Columns tile `table_w` (not the wrap); `x` starts at `x_off` so a
        // table with a left inset paints/hit-tests shifted right — every
        // downstream cell rect reads `cell.x`, so the whole grid follows.
        // One coherent scale for natural fixed/fit tracks and their outside
        // gaps. Fill reserves gaps first; pathological lengths consume at most
        // half its measure, retaining finite content and exact source bytes.
        let gap_scale = if gaps == 0.0 {
            1.0
        } else {
            match dt.sizing() {
                TableSizing::Fill => (f64::from(table_w) * 0.5 / gaps).min(1.0),
                _ => (f64::from(table_w) / (total + gaps)).min(1.0),
            }
        };
        let gap = gaps * gap_scale;
        let content_measure = (f64::from(table_w) - gap).max(0.0);
        let mut prefix = 0.0f64;
        for (column, &w) in weights.iter().enumerate() {
            let gap_before = f64::from(outer)
                * gap_scale
                * (column as f64 + if column == 0 { 0.0 } else { 0.5 });
            let left = f64::from(x_off) + content_measure * prefix + gap_before;
            prefix += if use_weights {
                f64::from(w) / total
            } else {
                1.0 / col_count as f64
            };
            let right = if column + 1 == col_count {
                f64::from(x_off) + f64::from(table_w)
            } else {
                f64::from(x_off)
                    + content_measure * prefix.min(1.0)
                    + f64::from(outer) * gap_scale * (column as f64 + 1.5)
            };
            col_x.push(left as f32);
            // Track geometry has no artificial per-column floor: a narrow
            // historical track must not enlarge its table. Text shaping keeps
            // its own safe positive measure and clips to the accepted track.
            col_w.push((right - left).max(0.0) as f32);
        }
        // w5-184 — under a right-to-left window the grid MIRRORS within the
        // wrap: the logical column 0 sits at the trailing (right) edge and the
        // columns run leftward, and `x_offset` is measured from the LEADING
        // (right) edge — so a direction flip keeps the table on its leading
        // margin. Mirroring the column boxes is the whole engine fact; the cell
        // TEXT keeps its own paragraph direction (shaped below as before).
        if self.window_direction == Direction::Rtl {
            for (x, w) in col_x.iter_mut().zip(&col_w) {
                *x = width - *x - *w;
            }
        }
        let mut rows = Vec::with_capacity(row_count);
        let rule = self.table_rule;
        let mut row_top = rule;
        for r in 0..row_count {
            let mut cells = Vec::with_capacity(col_count);
            let mut row_h = 0.0f32;
            for c in 0..col_count {
                let cw = col_w[c];
                let (raw_gap, inside) = dt.row_spacing_at(r as u32).expect("original spacing");
                let resolved_gap = if inside {
                    raw_gap
                } else {
                    (f64::from(raw_gap) * gap_scale) as f32
                };
                let span_source = dt.span_at(CellAddr::new(r as u32, c as u32));
                let first_col = span_source.map_or(c, |s| s.anchor.col as usize);
                let last_col = span_source.map_or(c + 1, |s| (s.anchor.col + s.cols) as usize);
                let first_row = span_source.map_or(r, |s| s.anchor.row as usize);
                let last_row = span_source.map_or(r + 1, |s| (s.anchor.row + s.rows) as usize);
                let horizontal_gap = if inside {
                    resolved_gap.min(cw * 0.25)
                } else {
                    resolved_gap
                };
                let (leading, trailing) = (
                    horizontal_gap * if first_col == 0 { 1.0 } else { 0.5 },
                    horizontal_gap * if last_col == col_count { 1.0 } else { 0.5 },
                );
                let (left_gap, right_gap) = if self.window_direction == Direction::Ltr {
                    (leading, trailing)
                } else {
                    (trailing, leading)
                };
                let spacing = openapp_geo::Insets {
                    left: left_gap,
                    right: right_gap,
                    top: resolved_gap * if first_row == 0 { 1.0 } else { 0.5 },
                    bottom: resolved_gap * if last_row == row_count { 1.0 } else { 0.5 },
                };
                let table_borders = dt.separated_table_borders(self.window_direction);
                let span = table_spans::resolve(dt, r, c, &col_x, &col_w);
                if span.is_some_and(|span| span.covered) {
                    cells.push(TableCellLayout {
                        spacing,
                        table_borders,
                        original: dt.row_id(r as u32).zip(dt.col_id(c as u32)),
                        border_segments: Vec::new(),
                        content_height: 0.0,
                        content_origin: 0.0,
                        span,
                        props: Default::default(),
                        x: col_x[c],
                        width: cw,
                        paras: Vec::new(),
                    });
                    continue;
                }
                let cell: StyledParagraphCell = dt.cell_or_default(r as u32, c as u32);
                // An empty `paras` is tolerated as one empty paragraph (the
                // field is public — harden, don't assume). Shape EVERY paragraph
                // (per-paragraph props applied over `base`, mirroring the single-
                // paragraph arm's `block_style` build) and stack them vertically
                // with NO intra-cell gap; the cell height is the sum of the
                // shaped heights.
                let empty_fallback = [CellParagraph::default()];
                let paras_src: &[CellParagraph] = if cell.paras.is_empty() {
                    &empty_fallback
                } else {
                    &cell.paras
                };
                let mut counters = ListCounters::default();
                let mut para_layouts = Vec::with_capacity(paras_src.len());
                let mut stack = ParagraphStack::new(0.0, StackOrder::Linear);
                // K4 CELL PADDING: the text shapes inside the cell's content box
                // — the column slot minus a `TABLE_CELL_PADDING` inset on each
                // side (floored at `1.0` so a degenerate/narrow column still
                // shapes). Paint and hit-test add the same inset back (the
                // widget owns that geometry); the layout stores the FULL column
                // slot `width` so the cell's boundaries stay the column's.
                let props = dt
                    .resolve_cell_props_in(
                        CellAddr::new(r as u32, c as u32),
                        cell.props,
                        self.window_direction,
                    )
                    .expect("validated original cell");
                let insets = props.insets.resolved();
                let content_w = (span.map_or(cw, |span| span.width)
                    - insets.left
                    - insets.right
                    - spacing.left
                    - spacing.right)
                    .max(1.0);
                let mut flat = 0usize;
                for (paragraph_ordinal, p) in paras_src.iter().enumerate() {
                    let start = windows
                        .iter()
                        .find(|window| {
                            window.row == r
                                && window.column == c
                                && window.paragraph == paragraph_ordinal
                        })
                        .map_or(0, |window| window.byte);
                    let origin = dt
                        .row_id(r as u32)
                        .zip(dt.col_id(c as u32))
                        .map(|(row, col)| crate::DocAddress::Cell {
                            table: dt.id(),
                            row,
                            col,
                            pos: crate::BytePos(flat + start),
                            affinity: crate::Affinity::Downstream,
                        });
                    let prepared = self.prepare_story_paragraph_window(
                        &p.text,
                        p.props,
                        &p.formatting,
                        base,
                        (content_w, start),
                        NativeStoryInputs {
                            objects,
                            origin,
                            fields: fields.as_deref_mut(),
                            prepared: None,
                        },
                    );
                    // Existing cell source convention: UTF8 bytes plus one
                    // newline separator, never character-count indexing.
                    flat += p.text.as_str().len() + 1;
                    let marker = list_marker_text(&mut counters, Some(p.effective_props()), None)
                        .filter(|_| start == 0)
                        .map(|text| {
                            let shaped = Self::shape_list_marker(
                                &self.engine,
                                &text,
                                &prepared.marker_style,
                                p.effective_props(),
                                prepared.natural_ratio,
                                self.window_direction,
                            );
                            (text, shaped)
                        });
                    let h = prepared.shaped.height();
                    let (y, transition) = stack.push(prepared.spacing, h);
                    let transition = transition.with_pagination(prepared.pagination);
                    let object_bytes = p.text.objects().map(|(_, byte, _)| byte.0).collect();
                    para_layouts.push(TableCellParaLayout {
                        y,
                        transition,
                        indent: prepared.indent,
                        marker,
                        list_marker: p.effective_props().list_marker,
                        shaped: Rc::new(prepared.shaped),
                        object_ids: prepared.object_ids,
                        object_bytes,
                    });
                }
                let content_height = stack.finish();
                if span.is_none_or(|span| span.rows == 1) {
                    row_h = row_h.max(finite_add(
                        content_height,
                        insets.top + insets.bottom + spacing.top + spacing.bottom,
                    ));
                }
                cells.push(TableCellLayout {
                    spacing,
                    table_borders,
                    original: dt.row_id(r as u32).zip(dt.col_id(c as u32)),
                    border_segments: border_segments::prepare(
                        dt,
                        CellAddr::new(r as u32, c as u32),
                        self.window_direction,
                    ),
                    content_height,
                    content_origin: 0.0,
                    span,
                    props,
                    x: col_x[c],
                    width: cw,
                    paras: para_layouts,
                });
            }
            // K4 ROWS: the row height is `content + 2 × TABLE_CELL_PADDING`
            // (a padding above and below the tallest cell's paragraph stack),
            // clamped UP to the larger of the `TABLE_ROW_MIN_HEIGHT` floor and
            // the K3 minimum ([`DocTable::row_min_height`], the consumer's
            // row-header divider drag; `0.0` = content-sized). The word-
            // processor metric: even an empty row reads as a real grid row.
            let row_h = row_h
                .max(TABLE_ROW_MIN_HEIGHT)
                .max(dt.row_min_height(r as u32));
            rows.push(TableRowLayout {
                can_split: dt.row_can_split(r as u32),
                minimum_height: dt.row_min_height(r as u32),
                top: row_top,
                height: row_h,
                cells,
            });
            row_top = finite_add(row_top, finite_add(row_h, rule));
        }
        // K4 BLOCK HEIGHT: `Σ row heights + rule × (rows + 1)` — one
        // hairline per interior row boundary PLUS the two outer edges. NO
        // inter-row gap: the grid is one contiguous bordered block.
        let height = table_spans::finish(&mut rows, rule);
        (rows, height)
    }

    /// Each column's natural width for [`TableSizing::FitContent`]:
    /// the widest of its single-column cells' paragraphs, unwrapped (shaped
    /// through the same [`Self::prepare_story_paragraph`] the cells lay out
    /// with, read as the paragraph's max intrinsic width plus its indent),
    /// plus that cell's resolved horizontal insets, floored at 8 logical pixels.
    /// A merged cell spanning several columns does not size them.
    fn natural_column_widths(
        &mut self,
        dt: &DocTable,
        base: &TextStyle,
        wrap: f32,
        objects: Option<&dyn DocObjectRenderer>,
    ) -> Vec<f32> {
        let mut widths = vec![0.0f32; dt.cols() as usize];
        for (c, natural) in widths.iter_mut().enumerate() {
            for r in 0..dt.rows() {
                let addr = CellAddr::new(r, c as u32);
                if dt.span_at(addr).is_some_and(|span| span.cols > 1) {
                    continue;
                }
                let cell = dt.cell_or_default(r, c as u32);
                let insets = dt
                    .resolve_cell_props(addr, cell.props)
                    .expect("validated original cell")
                    .insets
                    .resolved();
                let horizontal = finite_add(insets.left, insets.right);
                *natural = natural.max(horizontal);
                for p in &cell.paras {
                    let prepared = self.prepare_story_paragraph(
                        &p.text,
                        p.props,
                        &p.formatting,
                        base,
                        wrap,
                        NativeStoryInputs {
                            objects,
                            origin: None,
                            fields: None,
                            prepared: None,
                        },
                    );
                    let w = openapp_paint::Paragraph::intrinsic_size(&prepared.shaped).width
                        + prepared.indent.max(0.0);
                    if w.is_finite() {
                        *natural = natural.max(finite_add(w, horizontal));
                    }
                }
            }
            *natural = natural.max(crate::TABLE_COL_MIN_WIDTH);
        }
        widths
    }

    /// Shared marker style/spacing shape policy; body may retain a carried
    /// shape when its text and already-versioned style still agree.
    fn shape_list_marker(
        engine: &TextLayoutEngine,
        text: &str,
        base: &TextStyle,
        props: ParagraphProps,
        natural_ratio: f32,
        fallback: Direction,
    ) -> Rc<LaidOutParagraph> {
        let style = TextStyle {
            align: crate::style::TextAlign::Start,
            ..base.clone()
        };
        let opts = Self::options_for_spacing(props.line_spacing, natural_ratio);
        Rc::new(engine.layout_with_paragraph_options(
            text,
            &style,
            f32::INFINITY,
            opts,
            fallback.into(),
        ))
    }

    /// The per-relayout marker walk (the document lineage's
    /// `assign_list_markers`): numbering counts consecutive Numbered
    /// items PER NESTING LEVEL (a deeper sublist never resets its
    /// parent's counter; returning to a shallower level drops the
    /// deeper counters); any non-list block resets everything. Bullet
    /// glyphs cycle •/◦/▪ by `level % 3` (the document convention).
    /// Every marker is shaped with the SAME line-spacing opts as
    /// its owning paragraph (RDA-PP C3) — so its line box scales
    /// identically and stays flush with the first text line at
    /// `line_spacing != 1.0`. The number format follows the paragraph's
    /// [`NumberStyle`].
    ///
    /// **Shape reuse (perf: the paged-keystroke decomposition — marker
    /// re-shaping was 63% of a no-op-edit relayout at book scale).** The
    /// rebuild carries an identity-matched paragraph's previous marker
    /// into its fresh entry (see `relayout_with_renderers`); this walk
    /// still re-derives every marker TEXT (numbering is
    /// neighbor-dependent — an insertion renumbers followers, which no
    /// per-block key can see) and reuses the carried SHAPE only when
    /// that text agrees. Correctness: a carried marker implies the
    /// paragraph's version (⇒ its `font_size` / `line_spacing`) and the
    /// generation (⇒ `base`, and so the probe ratio) are unchanged, so
    /// the shape is a pure function of the marker text — equal text ⇒
    /// byte-identical shape. Any disagreement re-shapes fresh.
    fn assign_list_markers(&mut self, model: &RichDocModel, base: &TextStyle) {
        // Prepare each paragraph's marker font identity and cached natural
        // ratio before borrowing entries; named character defaults can change
        // family/weight/slant as well as size, through the same native fold.
        use crate::ShapedRunStyle as _;
        let marker_styles: Vec<_> = model
            .blocks()
            .map(|block| {
                block.as_paragraph().map(|paragraph| {
                    let props = paragraph.effective_props();
                    let style = TextStyle {
                        font_size: base.own_size(props.font_size),
                        ..base.clone()
                    };
                    let style = crate::layout::resolved_over_base(
                        &paragraph
                            .formatting()
                            .character_defaults(paragraph.props())
                            .resolve(),
                        &style,
                    );
                    let ratio = self.natural_line_ratio(&style);
                    (style, ratio)
                })
            })
            .collect();
        // counters[L] = the running number at nesting level L.
        // One source-order pass supplies explicit sequences across original
        // body and table cells. Legacy cells still start their own counters.
        let mut counters = ListCounters::default();
        let mut body_labels = Vec::new();
        let mut cell_updates = Vec::new();
        for (entry, block) in model.blocks().enumerate() {
            body_labels.push(match block.as_paragraph() {
                Some(p) => {
                    let props = list_definition_props(model, p.props(), p.formatting());
                    list_marker_text(
                        &mut counters,
                        Some(props),
                        props.list_instance.and_then(|id| model.list_definition(id)),
                    )
                }
                None => list_marker_text(&mut counters, None, None),
            });
            let Some(table) = block.as_table() else {
                continue;
            };
            let BlockLayoutKind::Table(rows) = &self.entries[entry].kind else {
                continue;
            };
            let mut updates = Vec::new();
            for (row, prepared) in rows.iter().enumerate() {
                for (col, native) in prepared.cells.iter().enumerate() {
                    counters.legacy.clear();
                    if native.is_covered() {
                        continue;
                    }
                    let cell = table.cell_or_default(row as u32, col as u32);
                    for (paragraph, p) in cell.paras.iter().enumerate() {
                        let props = list_definition_props(model, p.props, &p.formatting);
                        let label = list_marker_text(
                            &mut counters,
                            Some(props),
                            props.list_instance.and_then(|id| model.list_definition(id)),
                        );
                        updates.push((
                            row,
                            col,
                            paragraph,
                            label,
                            props,
                            p.props,
                            p.formatting.clone(),
                        ));
                    }
                }
            }
            counters.legacy.clear();
            for (row, col, paragraph, label, props, raw, formatting) in updates {
                let style = TextStyle {
                    font_size: base.own_size(props.font_size),
                    ..base.clone()
                };
                let style = crate::layout::resolved_over_base(
                    &formatting.character_defaults(raw).resolve(),
                    &style,
                );
                let ratio = if label.is_some() {
                    self.natural_line_ratio(&style)
                } else {
                    0.0
                };
                cell_updates.push((entry, row, col, paragraph, label, props, style, ratio));
            }
        }
        for (entry, row, col, paragraph, label, props, style, ratio) in cell_updates {
            let BlockLayoutKind::Table(rows) = &mut self.entries[entry].kind else {
                continue;
            };
            let Some(native) = rows[row].cells[col].paras.get_mut(paragraph) else {
                continue;
            };
            if native.marker.as_ref().map(|(text, _)| text) == label.as_ref() {
                continue;
            }
            native.marker = label.map(|text| {
                let shape = Self::shape_list_marker(
                    &self.engine,
                    &text,
                    &style,
                    props,
                    ratio,
                    self.window_direction,
                );
                (text, shape)
            });
        }
        let blocks: Vec<&DocBlock> = model.blocks().collect();
        for (i, e) in self.entries.iter_mut().enumerate() {
            // Take the carried shape up front: every non-reuse path below
            // must leave `e.marker` freshly assigned (or `None`), never a
            // stale carry-over.
            let carried = e.marker.take();
            let props = match blocks.get(i).copied() {
                Some(DocBlock::Paragraph(paragraph)) => Some(paragraph.effective_props()),
                _ => None,
            };
            e.indent = props.map_or(0.0, |props| paragraph_horizontal(props, self.width).0);
            let Some(text) = body_labels[i].clone() else {
                continue;
            };
            let props = props.expect("a marker has an owning paragraph");
            // Text-keyed shape reuse (see the method doc): a carried shape
            // whose text matches is byte-identical — skip the re-shape.
            if let Some((prev_text, shaped)) = carried {
                if prev_text == text {
                    e.marker = Some((prev_text, shaped));
                    continue;
                }
            }
            let shaped = Self::shape_list_marker(
                &self.engine,
                &text,
                &marker_styles[i].as_ref().expect("paragraph marker style").0,
                props,
                marker_styles[i].as_ref().expect("paragraph marker style").1,
                self.window_direction,
            );
            e.marker = Some((text, shaped));
        }
    }

    /// The laid-out blocks in document order (empty before the first
    /// [`Self::relayout`]).
    pub fn entries(&self) -> &[BlockLayout] {
        &self.entries
    }

    /// Complete original extent including terminal authored after, no legacy trailing gap.
    pub fn total_height(&self) -> f32 {
        match self.entries.last() {
            Some(last) => finite_add(
                finite_add(last.y, last.height),
                last.transition.terminal_after(),
            ),
            None => 0.0,
        }
    }

    /// The sanitized wrap width this index's entries were last laid out at
    /// (`f32::NAN` before the first relayout).
    ///
    /// The **pagination-tier coupling check**: the P2/P3 pipeline shapes
    /// paragraphs at [`crate::PageSetup::column_width`] so their line boxes
    /// carve correctly across columns. This getter lets a caller / witness
    /// assert that the width the index was generated under matches the column
    /// width the pagination ran with — the two must agree for a split to land
    /// on the visual row the reader sees.
    pub fn layout_width(&self) -> f32 {
        self.width
    }

    /// The index of the block containing document-space `y`, clamping
    /// into the nearest block (before-first → 0, past-last → last).
    /// `None` only before the first relayout.
    pub fn block_at_y(&self, y: f32) -> Option<usize> {
        if self.entries.is_empty() {
            return None;
        }
        if y <= 0.0 {
            return Some(0);
        }
        // Gaps attribute to the block above (clicks in the gap land at
        // the end of the previous paragraph — the document convention).
        let idx = self
            .entries
            .partition_point(|e| e.y + e.height + self.block_gap <= y)
            .min(self.entries.len() - 1);
        Some(idx)
    }

    /// The contiguous range of block indices intersecting the viewport
    /// band `[scroll_y, scroll_y + viewport_h)` (paint culling).
    pub fn visible_blocks(&self, scroll_y: f32, viewport_h: f32) -> std::ops::Range<usize> {
        if self.entries.is_empty() || viewport_h <= 0.0 {
            return 0..0;
        }
        let first = self.entries.partition_point(|e| e.y + e.height < scroll_y);
        let past = self
            .entries
            .partition_point(|e| e.y < scroll_y + viewport_h);
        first..past.max(first)
    }
}

impl Default for DocLayoutIndex {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::caret::BytePos;
    use crate::rich_doc::DocCaret;
    use crate::rich_style::RichStyle;
    use openapp_paint::Color;

    fn base() -> TextStyle {
        TextStyle::plain(14.0, Color::rgb(0, 0, 0))
    }

    fn three_para_model() -> RichDocModel {
        let mut m = RichDocModel::new();
        m.push_paragraph("alpha", RichStyle::plain());
        m.push_paragraph("beta", RichStyle::plain());
        m.push_paragraph("gamma", RichStyle::plain());
        m
    }

    #[test]
    fn relayout_stacks_blocks_with_gap() {
        let m = three_para_model();
        let mut idx = DocLayoutIndex::new();
        idx.relayout(&m, &base(), 400.0);
        let e = idx.entries();
        assert_eq!(e.len(), 3);
        assert_eq!(e[0].y, 0.0);
        assert!(e[1].y >= e[0].height, "second block below first");
        assert!(idx.total_height() > 0.0);
        assert!(
            (e[1].y - (e[0].y + e[0].height + 8.0)).abs() < 0.01,
            "default 8px gap between blocks"
        );
    }

    #[test]
    fn set_block_gap_restacks_on_next_relayout_and_clamps_negative() {
        let m = three_para_model();
        let mut idx = DocLayoutIndex::new();
        idx.relayout(&m, &base(), 400.0);
        let default_y1 = idx.entries()[1].y;

        idx.set_block_gap(20.0);
        idx.relayout(&m, &base(), 400.0);
        let e = idx.entries();
        assert!(
            (e[1].y - (e[0].y + e[0].height + 20.0)).abs() < 0.01,
            "widened gap restacks the second block"
        );
        assert!(e[1].y > default_y1);

        idx.set_block_gap(-5.0);
        idx.relayout(&m, &base(), 400.0);
        let e = idx.entries();
        assert!(
            (e[1].y - (e[0].y + e[0].height)).abs() < 0.01,
            "a negative gap clamps to zero"
        );
    }

    #[test]
    fn unchanged_blocks_reuse_shapes_across_relayout() {
        let mut m = three_para_model();
        let mut idx = DocLayoutIndex::new();
        idx.relayout(&m, &base(), 400.0);
        // Hold the Rcs alive so a freed-then-reallocated shape can't
        // alias an old address and fake a cache hit.
        let before: Vec<Rc<LaidOutParagraph>> = idx
            .entries()
            .iter()
            .map(|e| Rc::clone(e.shaped().expect("paragraph row")))
            .collect();

        // Edit only the middle paragraph.
        m.insert_text(
            DocCaret {
                block: 1,
                pos: BytePos(0),
            },
            "x",
        );
        idx.relayout(&m, &base(), 400.0);
        let after = idx.entries();

        assert!(
            Rc::ptr_eq(&before[0], after[0].shaped().expect("paragraph row")),
            "block 0 shape reused (cache hit)"
        );
        assert!(
            !Rc::ptr_eq(&before[1], after[1].shaped().expect("paragraph row")),
            "block 1 reshaped (version bumped)"
        );
        assert!(
            Rc::ptr_eq(&before[2], after[2].shaped().expect("paragraph row")),
            "block 2 shape reused (cache hit)"
        );
    }

    #[test]
    fn width_change_flushes_generation() {
        let m = three_para_model();
        let mut idx = DocLayoutIndex::new();
        idx.relayout(&m, &base(), 400.0);
        let before = Rc::clone(idx.entries()[0].shaped().expect("paragraph row"));
        idx.relayout(&m, &base(), 300.0);
        assert!(
            !Rc::ptr_eq(&before, idx.entries()[0].shaped().expect("paragraph row")),
            "wrap-width change reshapes everything"
        );
    }

    #[test]
    fn split_reuses_head_reshapes_head_and_tail_only() {
        let mut m = three_para_model();
        let mut idx = DocLayoutIndex::new();
        idx.relayout(&m, &base(), 400.0);
        let before: Vec<Rc<LaidOutParagraph>> = idx
            .entries()
            .iter()
            .map(|e| Rc::clone(e.shaped().expect("paragraph row")))
            .collect();

        m.split_paragraph(DocCaret {
            block: 1,
            pos: BytePos(2),
        });
        idx.relayout(&m, &base(), 400.0);
        let e = idx.entries();
        assert_eq!(e.len(), 4);
        assert!(
            Rc::ptr_eq(&before[0], e[0].shaped().unwrap()),
            "block above split reused"
        );
        assert!(
            Rc::ptr_eq(&before[2], e[3].shaped().unwrap()),
            "block below split reused"
        );
    }

    #[test]
    fn block_at_y_maps_tops_gaps_and_overshoot() {
        let m = three_para_model();
        let mut idx = DocLayoutIndex::new();
        idx.relayout(&m, &base(), 400.0);
        let e: Vec<BlockLayout> = idx.entries().to_vec();
        assert_eq!(idx.block_at_y(-5.0), Some(0));
        assert_eq!(idx.block_at_y(e[1].y + 0.1), Some(1));
        // A y inside the gap under block 0 attributes to block 0.
        assert_eq!(idx.block_at_y(e[0].height + 1.0), Some(0));
        assert_eq!(idx.block_at_y(idx.total_height() + 100.0), Some(2));
    }

    // The assertion measures native shaper alignment, not stub compile parity.
    #[cfg(feature = "skia")]
    #[test]
    fn centered_alignment_moves_the_caret_rect_inward() {
        use crate::style::TextAlign;
        let mut m = RichDocModel::new();
        m.push_paragraph("short", RichStyle::plain());
        m.push_paragraph("short", RichStyle::plain());
        m.set_alignment(
            DocCaret {
                block: 1,
                pos: BytePos(0),
            },
            DocCaret {
                block: 1,
                pos: BytePos(0),
            },
            TextAlign::Center,
        );
        let mut idx = DocLayoutIndex::new();
        idx.relayout(&m, &base(), 400.0);
        let left_x = idx.entries()[0]
            .shaped()
            .unwrap()
            .caret_rect(BytePos(0))
            .origin
            .x;
        let center_x = idx.entries()[1]
            .shaped()
            .unwrap()
            .caret_rect(BytePos(0))
            .origin
            .x;
        assert!(
            center_x > left_x + 50.0,
            "centered start caret must sit well inward (left {left_x}, centered {center_x})"
        );
    }

    // Requires real font metrics; the compile-parity stub does not shape.
    #[cfg(feature = "skia")]
    #[test]
    fn paragraph_font_size_override_grows_the_shaped_height() {
        let mut m = RichDocModel::new();
        m.push_paragraph("normal", RichStyle::plain());
        m.push_paragraph("heading", RichStyle::plain());
        m.set_font_size(
            DocCaret {
                block: 1,
                pos: BytePos(0),
            },
            DocCaret {
                block: 1,
                pos: BytePos(0),
            },
            Some(34.0),
        );
        let mut idx = DocLayoutIndex::new();
        idx.relayout(&m, &base(), 400.0);
        let normal_h = idx.entries()[0].height;
        let heading_h = idx.entries()[1].height;
        assert!(
            heading_h > normal_h * 1.5,
            "a 34px paragraph must lay out visibly taller than 14px base (got {normal_h} vs {heading_h})"
        );
    }

    #[test]
    fn list_markers_number_consecutively_and_reset_at_breaks() {
        use crate::rich_doc::ListStyle;
        let mut m = RichDocModel::new();
        m.push_paragraph("one", RichStyle::plain());
        m.push_paragraph("two", RichStyle::plain());
        m.push_paragraph("break", RichStyle::plain());
        m.push_paragraph("three", RichStyle::plain());
        let c = |b: usize| DocCaret {
            block: b,
            pos: BytePos(0),
        };
        m.toggle_list(c(0), c(1), ListStyle::Numbered);
        m.toggle_list(c(3), c(3), ListStyle::Numbered);

        let mut idx = DocLayoutIndex::new();
        idx.relayout(&m, &base(), 400.0);
        let marker = |i: usize| idx.entries()[i].marker.as_ref().map(|(t, _)| t.clone());
        assert_eq!(marker(0).as_deref(), Some("1."));
        assert_eq!(marker(1).as_deref(), Some("2."));
        assert_eq!(marker(2), None, "non-list block carries no marker");
        assert_eq!(
            marker(3).as_deref(),
            Some("1."),
            "numbering resets after the break"
        );
        assert!(idx.entries()[0].indent > 0.0, "list items are indented");
        assert_eq!(idx.entries()[2].indent, 0.0);

        // Deleting item 1 renumbers the follower on the next relayout.
        m.delete_range(
            c(0),
            DocCaret {
                block: 1,
                pos: BytePos(0),
            },
        );
        idx.relayout(&m, &base(), 400.0);
        let marker = |i: usize| idx.entries()[i].marker.as_ref().map(|(t, _)| t.clone());
        assert_eq!(marker(0).as_deref(), Some("1."), "survivor renumbers to 1.");
    }

    #[test]
    fn visible_blocks_culls_to_band() {
        let mut m = RichDocModel::new();
        for i in 0..50 {
            m.push_paragraph(&format!("para {i}"), RichStyle::plain());
        }
        let mut idx = DocLayoutIndex::new();
        idx.relayout(&m, &base(), 400.0);
        let all = idx.visible_blocks(0.0, idx.total_height() + 1.0);
        assert_eq!(all, 0..50);
        let band = idx.visible_blocks(
            idx.entries()[10].y,
            idx.entries()[13].y - idx.entries()[10].y,
        );
        assert!(
            band.start >= 9 && band.start <= 10,
            "band starts near block 10, got {band:?}"
        );
        assert!(
            band.end >= 13 && band.end <= 14,
            "band ends near block 13, got {band:?}"
        );
        assert!(band.len() < 8, "culled to the band, not the whole doc");
    }

    #[test]
    fn nested_list_markers_indent_and_number_per_level() {
        use crate::caret::BytePos;
        use crate::rich_doc::{DocCaret, ListStyle};
        let mut m = RichDocModel::new();
        for t in ["one", "sub a", "sub b", "two", "bullet"] {
            m.push_paragraph(t, crate::RichStyle::plain());
        }
        let at = |b: usize| DocCaret {
            block: b,
            pos: BytePos(0),
        };
        // one / two numbered at level 0; sub a / sub b numbered level 1;
        // bullet at level 1 (glyph ◦).
        m.toggle_list(at(0), at(3), ListStyle::Numbered);
        m.indent_list(at(1), at(2));
        m.toggle_list(at(4), at(4), ListStyle::Bullet);
        m.indent_list(at(4), at(4));

        let mut index = DocLayoutIndex::new();
        let base = crate::TextStyle::plain(16.0, openapp_paint::Color::rgb(0, 0, 0));
        index.relayout(&m, &base, 400.0);
        let marker = |i: usize| index.entries()[i].marker.as_ref().unwrap().0.clone();
        assert_eq!(marker(0), "1.", "level-0 numbering starts");
        assert_eq!(
            marker(1),
            "a.",
            "a deeper sublist numbers from a. (per-level format)"
        );
        assert_eq!(marker(2), "b.", "…and continues at its level");
        assert_eq!(
            marker(3),
            "2.",
            "returning to level 0 CONTINUES the parent count (the sublist never reset it)"
        );
        assert_eq!(
            marker(4),
            "\u{25E6}",
            "level-1 bullets use the hollow glyph"
        );
        assert_eq!(
            index.entries()[1].indent,
            2.0 * LIST_INDENT,
            "level 1 = double indent"
        );
        assert_eq!(
            index.entries()[0].indent,
            LIST_INDENT,
            "level 0 = single indent"
        );
    }

    // ---- K4: layout honors the DocTable width SSOT + row min-heights ----

    /// A fresh model whose block 1 is a `rows`×`cols` table (block 0 is the
    /// mandatory leading empty paragraph).
    fn table_model(rows: u32, cols: u32) -> RichDocModel {
        let mut m = RichDocModel::new();
        m.insert_table_block(
            DocCaret {
                block: 0,
                pos: BytePos(0),
            },
            rows,
            cols,
        );
        m
    }

    /// The laid-out grid rows of the table at `block`.
    fn table_rows(idx: &DocLayoutIndex, block: usize) -> Vec<TableRowLayout> {
        match &idx.entries()[block].kind {
            BlockLayoutKind::Table(rows) => rows.clone(),
            _ => panic!("block {block} is not a laid-out table"),
        }
    }

    // (a) width-honoring: a resized column claims its proportional share of the
    // wrap, its neighbor the rest, and the neighbor starts at its right edge.
    #[test]
    fn layout_table_honors_resized_column_widths() {
        let mut m = table_model(1, 2);
        // Neighbor-scaling preserves the pair sum (default 96+96 = 192); a 128
        // target yields a 2:1 weight split (128:64) -> 2/3 : 1/3 of the wrap. A
        // literal "2× default" (192) would saturate against the neighbor's 8px
        // floor, so we target the weight that yields the 2/3:1/3 geometry.
        assert!(m.resize_col(1, 0, 128.0));
        let mut idx = DocLayoutIndex::new();
        let wrap = 300.0;
        idx.relayout(&m, &base(), wrap);
        let rows = table_rows(&idx, 1);
        let cells = &rows[0].cells;
        assert!(
            (cells[0].width - wrap * 2.0 / 3.0).abs() < 0.5,
            "col0 gets 2/3 of the wrap, got {}",
            cells[0].width
        );
        assert!(
            (cells[1].x - cells[0].width).abs() < 0.5,
            "col1 starts at col0's right edge (prefix sum)"
        );
        assert!(
            (cells[1].width - wrap / 3.0).abs() < 0.5,
            "col1 gets 1/3 of the wrap, got {}",
            cells[1].width
        );
        assert!(
            (cells[0].width + cells[1].width - wrap).abs() < 0.01,
            "columns exactly share the full wrap (stored sum == wrap → px-exact)"
        );
    }

    // (b) an untouched table (uniform default weights) is an EXACT even split —
    // the K4 proportional formula must reproduce today's geometry byte-for-byte.
    #[test]
    fn layout_table_untouched_is_exact_even_split() {
        let m = table_model(1, 3);
        let mut idx = DocLayoutIndex::new();
        let wrap = 300.0;
        idx.relayout(&m, &base(), wrap);
        let rows = table_rows(&idx, 1);
        let cells = &rows[0].cells;
        for (i, c) in cells.iter().enumerate() {
            assert!(
                (c.width - wrap / 3.0).abs() < 0.01,
                "col {i} even-split width, got {}",
                c.width
            );
            assert!(
                (c.x - (wrap / 3.0) * i as f32).abs() < 0.01,
                "col {i} even-split x, got {}",
                c.x
            );
        }
        let sum: f32 = cells.iter().map(|c| c.width).sum();
        assert!(
            (sum - wrap).abs() < 0.01,
            "even split shares the full wrap exactly"
        );
    }

    // (c) insert_col on a NON-uniform table scales every column proportionally
    // and the columns still exactly sum to the wrap (no re-evening).
    #[test]
    fn layout_table_insert_col_scales_all_columns_proportionally() {
        let mut m = table_model(1, 2);
        assert!(m.resize_col(1, 0, 128.0)); // weights 128:64 (non-uniform)
        assert!(m.insert_col(1, 2)); // append a mean-weight (96) column -> 128:64:96
        let mut idx = DocLayoutIndex::new();
        let wrap = 300.0;
        idx.relayout(&m, &base(), wrap);
        let rows = table_rows(&idx, 1);
        let cells = &rows[0].cells;
        assert_eq!(cells.len(), 3, "the inserted column laid out");
        let total = 128.0 + 64.0 + 96.0;
        assert!(
            (cells[0].width - wrap * 128.0 / total).abs() < 0.5,
            "col0 keeps its larger share, got {}",
            cells[0].width
        );
        assert!(
            (cells[1].width - wrap * 64.0 / total).abs() < 0.5,
            "col1 keeps its smaller share, got {}",
            cells[1].width
        );
        assert!(
            (cells[2].width - wrap * 96.0 / total).abs() < 0.5,
            "the inserted mean-weight column, got {}",
            cells[2].width
        );
        let sum: f32 = cells.iter().map(|c| c.width).sum();
        assert!(
            (sum - wrap).abs() < 0.01,
            "all columns still share the full wrap"
        );
        assert!(
            cells[0].width > cells[2].width && cells[2].width > cells[1].width,
            "proportions preserved, NOT re-evened to a uniform split"
        );
    }

    // (d) a row min-height above content grows the row; below content, content
    // wins.
    #[test]
    fn layout_table_row_height_honors_min_above_content_content_wins_below() {
        let m0 = table_model(2, 1);
        let mut idx0 = DocLayoutIndex::new();
        idx0.relayout(&m0, &base(), 300.0);
        let content_h = table_rows(&idx0, 1)[0].height;
        assert!(
            content_h > 0.0,
            "an empty cell still has one line of height"
        );

        let mut m = table_model(2, 1);
        assert!(m.resize_row(1, 0, content_h + 200.0)); // far above content
        assert!(m.resize_row(1, 1, 1.0)); // below content
        let mut idx = DocLayoutIndex::new();
        idx.relayout(&m, &base(), 300.0);
        let rows = table_rows(&idx, 1);
        assert!(
            (rows[0].height - (content_h + 200.0)).abs() < 0.5,
            "min above content -> the row grows to the min, got {}",
            rows[0].height
        );
        assert!(
            (rows[1].height - content_h).abs() < 0.5,
            "min below content -> content wins, got {}",
            rows[1].height
        );
    }

    // (e) degenerate geometry (0 columns, sub-pixel wrap) stays finite and does
    // not panic.
    #[test]
    fn layout_table_degenerate_geometry_is_finite() {
        // 0 columns: empty rows, zero finite height.
        let m0 = table_model(2, 0);
        let mut idx = DocLayoutIndex::new();
        idx.relayout(&m0, &base(), 300.0);
        assert!(
            matches!(&idx.entries()[1].kind, BlockLayoutKind::Table(r) if r.is_empty()),
            "a 0-column table lays out to no rows"
        );
        assert_eq!(idx.entries()[1].height, 0.0);
        assert!(idx.entries()[1].height.is_finite());

        // Sub-pixel wrap: finite positive tracks partition the accepted width;
        // a per-column floor must not expand a 0.5-wide table to 3.0.
        let m1 = table_model(1, 3);
        let mut idx1 = DocLayoutIndex::new();
        let wrap = 0.5;
        idx1.relayout(&m1, &base(), wrap);
        let cells = table_rows(&idx1, 1)[0].cells.clone();
        assert_eq!(cells.len(), 3);
        let mut edge = 0.0;
        for (i, c) in cells.iter().enumerate() {
            assert!(
                c.width.is_finite() && c.width > 0.0 && c.width <= wrap,
                "col {i} has a finite positive width inside the table, got {}",
                c.width
            );
            assert!(c.x.is_finite(), "col {i} x is finite, got {}", c.x);
            assert!(
                (c.width - wrap / 3.0).abs() < 1e-6,
                "equal original weights retain equal sub-pixel shares"
            );
            assert!(
                (c.x - edge).abs() < 1e-6,
                "col {i} begins at the previous accepted track edge"
            );
            edge = c.x + c.width;
        }
        assert!(
            (edge - wrap).abs() < 1e-6,
            "all tracks exactly cover the accepted width without growing it"
        );
    }

    // (f) a multi-paragraph cell (K1) stacks its paragraphs under a resized
    // (wider) column, and the row height covers the stack.
    // The tallest-cell premise requires shaped paragraph heights above the empty-cell floor.
    #[cfg(feature = "skia")]
    #[test]
    fn layout_table_multiparagraph_cell_stacks_under_resized_column() {
        let mut m = table_model(1, 2);
        let dt = m.blocks().nth(1).unwrap().as_table().unwrap();
        let mut cell =
            StyledParagraphCell::with_text("first paragraph of the cell", RichStyle::plain());
        cell.paras.push(CellParagraph {
            formatting: Default::default(),
            props: crate::rich_doc::ParagraphProps::default(),
            text: crate::styled_string::StyledString::with_text(
                "a considerably longer second paragraph that will wrap across lines",
                RichStyle::plain(),
            ),
        });
        dt.grid().set_cell(CellAddr::new(0, 0), cell);
        assert!(m.resize_col(1, 0, 128.0)); // widen col0 -> 2/3 of the wrap
        let mut idx = DocLayoutIndex::new();
        let wrap = 300.0;
        idx.relayout(&m, &base(), wrap);
        let rows = table_rows(&idx, 1);
        let c0 = &rows[0].cells[0];
        assert!(
            (c0.width - wrap * 2.0 / 3.0).abs() < 0.5,
            "the cell shaped at the resized (wider) column width, got {}",
            c0.width
        );
        assert_eq!(c0.paras.len(), 2, "both paragraphs laid out");
        assert_eq!(c0.paras[0].y, 0.0, "first paragraph at the cell top");
        let p0h = c0.paras[0].shaped.height();
        assert!(
            (c0.paras[1].y - p0h).abs() < 0.01,
            "the second paragraph stacks directly below the first (no intra-cell gap)"
        );
        let stacked = c0.paras[1].y + c0.paras[1].shaped.height();
        // K4: the row is the stacked content PLUS a padding above and below.
        let expected = stacked + 2.0 * TABLE_CELL_PADDING;
        assert!(
            (rows[0].height - expected).abs() < 0.5,
            "the row height covers the stacked paragraphs + 2 × TABLE_CELL_PADDING \
             (the multi-para cell is the tallest), got {} vs {}",
            rows[0].height,
            expected
        );
    }

    #[test]
    fn table_cell_list_markers_have_independent_story_counters_and_shared_line_metrics() {
        let mut model = table_model(1, 2);
        let entries = [
            (ListStyle::Numbered, 0, NumberStyle::UpperAlpha, Some("A.")),
            (ListStyle::Numbered, 1, NumberStyle::LowerRoman, Some("i.")),
            (ListStyle::Numbered, 1, NumberStyle::LowerRoman, Some("ii.")),
            (ListStyle::Bullet, 1, NumberStyle::Auto, Some("\u{25e6}")),
            (ListStyle::Numbered, 0, NumberStyle::UpperAlpha, Some("B.")),
            (ListStyle::None, 0, NumberStyle::Auto, None),
            (ListStyle::Numbered, 0, NumberStyle::UpperAlpha, Some("A.")),
        ];
        let cell = StyledParagraphCell {
            props: Default::default(),
            paras: entries
                .iter()
                .enumerate()
                .map(|(index, (list, level, style, _))| CellParagraph {
                    formatting: Default::default(),
                    props: (ParagraphProps::default())
                        .with_list(*list)
                        .with_list_level(*level)
                        .with_number_style(*style)
                        .with_font_size((index == 2).then_some(20.0))
                        .with_line_spacing(if index == 2 { 2.0 } else { 1.0 }),
                    text: crate::styled_string::StyledString::with_text("item", RichStyle::plain()),
                })
                .collect(),
        };
        assert!(model.set_table_cell(1, CellAddr::new(0, 0), cell.clone()));
        assert!(model.set_table_cell(1, CellAddr::new(0, 1), cell));
        let before = (model.version(), model.full_text());
        let mut index = DocLayoutIndex::new();
        index.relayout(&model, &base(), 600.0);
        let rows = table_rows(&index, 1);
        for cell in &rows[0].cells {
            assert_eq!(cell.paras.len(), entries.len());
            for (paragraph, (_, level, _, expected)) in cell.paras.iter().zip(entries) {
                assert_eq!(paragraph.marker.as_ref().map(|(text,_)|text.as_str()),expected,
                    "nested lists preserve parent numbering and reset after plain paragraphs, independently in each cell");
                assert_eq!(
                    paragraph.indent,
                    if expected.is_some() {
                        LIST_INDENT * (level as f32 + 1.0)
                    } else {
                        0.0
                    }
                );
                if let Some((text, marker)) = &paragraph.marker {
                    assert_eq!(
                        marker.text_byte_len(),
                        text.len(),
                        "prepared marker has actual shaped text"
                    );
                    assert!(
                        (marker.height() - paragraph.shaped.height()).abs() < 0.01,
                        "one-line marker and text use the same size and spacing metrics"
                    );
                }
            }
        }
        assert_eq!(
            (model.version(), model.full_text()),
            before,
            "markers are prepared view data, never cell model text"
        );
    }

    // ---- R4: model-owned embed display size drives the row height, and the
    //          renderer measure is skipped when an explicit size is set. ----

    /// A [`DocEmbedRenderer`] that COUNTS its `measure` calls and reports a
    /// fixed height — the precedence probe (measure called ⇔ the renderer was
    /// consulted).
    struct CountingEmbed {
        calls: std::cell::Cell<usize>,
        height: f32,
    }

    impl DocEmbedRenderer for CountingEmbed {
        fn measure(&self, _payload: &dyn std::any::Any, _wrap_width: f32) -> f32 {
            self.calls.set(self.calls.get() + 1);
            self.height
        }
        fn paint(
            &self,
            _payload: &dyn std::any::Any,
            _ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
            _bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
        ) {
        }
    }

    /// `[para "p", embed, para ""]` — the embed sits at entry index 1.
    fn doc_with_embed() -> RichDocModel {
        let mut m = RichDocModel::new();
        m.push_paragraph("p", RichStyle::plain());
        m.insert_embed_after(
            DocCaret {
                block: 0,
                pos: BytePos(0),
            },
            Rc::new(1u32),
        );
        m
    }

    #[test]
    fn explicit_display_size_drives_row_height_and_skips_measure() {
        // Precedence (d) + honour (a): an explicit display size sets the row
        // height and the renderer's `measure` is NEVER consulted.
        let mut m = doc_with_embed();
        assert!(m.set_embed_display(
            1,
            Some(Size {
                width: 120.0,
                height: 90.0,
            }),
        ));
        let probe = CountingEmbed {
            calls: std::cell::Cell::new(0),
            height: 24.0,
        };

        let mut idx = DocLayoutIndex::new();
        idx.relayout_with_embeds(&m, &base(), 400.0, Some(&probe));
        assert_eq!(
            idx.entries()[1].height,
            90.0,
            "row height = explicit display height"
        );
        assert_eq!(
            probe.calls.get(),
            0,
            "an explicit size skips renderer.measure"
        );
    }

    #[test]
    fn no_display_consults_the_renderer() {
        // Precedence (d): display=None falls through to renderer.measure.
        let m = doc_with_embed();
        let probe = CountingEmbed {
            calls: std::cell::Cell::new(0),
            height: 37.0,
        };

        let mut idx = DocLayoutIndex::new();
        idx.relayout_with_embeds(&m, &base(), 400.0, Some(&probe));
        assert_eq!(
            idx.entries()[1].height,
            37.0,
            "row height = renderer measure"
        );
        assert_eq!(
            probe.calls.get(),
            1,
            "display=None consults the renderer exactly once"
        );
    }

    #[test]
    fn explicit_display_survives_generation_flushes() {
        // Honour (a): the explicit display height SURVIVES a plain relayout, a
        // width-change generation flush, AND a base-style generation flush (the
        // user-mandated witness) — and each survival re-reads the model, never
        // the renderer.
        let mut m = doc_with_embed();
        assert!(m.set_embed_display(
            1,
            Some(Size {
                width: 120.0,
                height: 72.0,
            }),
        ));
        let probe = CountingEmbed {
            calls: std::cell::Cell::new(0),
            height: 24.0,
        };

        let mut idx = DocLayoutIndex::new();
        // Plain relayout.
        idx.relayout_with_embeds(&m, &base(), 400.0, Some(&probe));
        assert_eq!(
            idx.entries()[1].height,
            72.0,
            "plain relayout honours display"
        );
        // Width-change generation flush (clears the shape cache).
        idx.relayout_with_embeds(&m, &base(), 300.0, Some(&probe));
        assert_eq!(
            idx.entries()[1].height,
            72.0,
            "width-change flush keeps display height"
        );
        // Base-style generation flush (the user-mandated witness).
        let bigger = TextStyle::plain(20.0, Color::rgb(0, 0, 0));
        idx.relayout_with_embeds(&m, &bigger, 300.0, Some(&probe));
        assert_eq!(
            idx.entries()[1].height,
            72.0,
            "base-style flush keeps display height"
        );
        assert_eq!(probe.calls.get(), 0, "no flush ever consulted the renderer");
    }

    #[test]
    fn changing_display_relayouts_the_embed_row() {
        // Version-keyed reuse is not stale: a set op bumps the block version, so
        // an explicit-size change re-lays-out the row on the next relayout.
        let mut m = doc_with_embed();
        assert!(m.set_embed_display(
            1,
            Some(Size {
                width: 120.0,
                height: 50.0,
            }),
        ));
        let probe = CountingEmbed {
            calls: std::cell::Cell::new(0),
            height: 24.0,
        };
        let mut idx = DocLayoutIndex::new();
        idx.relayout_with_embeds(&m, &base(), 400.0, Some(&probe));
        assert_eq!(idx.entries()[1].height, 50.0);
        assert!(m.set_embed_display(
            1,
            Some(Size {
                width: 120.0,
                height: 140.0,
            }),
        ));
        idx.relayout_with_embeds(&m, &base(), 400.0, Some(&probe));
        assert_eq!(
            idx.entries()[1].height,
            140.0,
            "a display change re-lays-out the row"
        );
    }

    /// Perf contract (paged-keystroke decomposition, fix 1): a relayout whose
    /// inputs fingerprint-match the current entries EARLY-OUTS — every shaped
    /// paragraph AND every shaped marker keeps its exact `Rc` (pointer
    /// identity), and the y stack is untouched. Band-aid-immune: pointer
    /// identity can only survive if the drain/rebuild genuinely did not run
    /// (the rebuild path would re-insert fresh `BlockLayout`s and, pre-fix,
    /// re-shape every marker).
    #[test]
    fn no_change_relayout_early_outs_preserving_shape_and_marker_identity() {
        use crate::rich_doc::ParagraphProps;
        let mut m = three_para_model();
        // Blocks (the seed is replaced): 0 "alpha", 1 "beta", 2 "gamma".
        m.set_paragraph_props(
            1,
            (ParagraphProps::default()).with_list(ListStyle::Numbered),
        );
        let mut idx = DocLayoutIndex::new();
        idx.relayout(&m, &base(), 400.0);
        let shaped_before: Vec<_> = idx
            .entries()
            .iter()
            .map(|e| e.shaped().map(Rc::as_ptr))
            .collect();
        let marker_before: Vec<_> = idx
            .entries()
            .iter()
            .map(|e| e.marker.as_ref().map(|(t, rc)| (t.clone(), Rc::as_ptr(rc))))
            .collect();
        let ys_before: Vec<f32> = idx.entries().iter().map(|e| e.y).collect();
        idx.relayout(&m, &base(), 400.0);
        let shaped_after: Vec<_> = idx
            .entries()
            .iter()
            .map(|e| e.shaped().map(Rc::as_ptr))
            .collect();
        let marker_after: Vec<_> = idx
            .entries()
            .iter()
            .map(|e| e.marker.as_ref().map(|(t, rc)| (t.clone(), Rc::as_ptr(rc))))
            .collect();
        let ys_after: Vec<f32> = idx.entries().iter().map(|e| e.y).collect();
        assert_eq!(shaped_before, shaped_after, "shapes keep Rc identity");
        assert_eq!(marker_before, marker_after, "markers keep Rc identity");
        assert_eq!(ys_before, ys_after, "y stack untouched");
        assert!(
            marker_before[1].is_some(),
            "sanity: the numbered paragraph carries a marker"
        );
    }

    /// Fix-1 guard: the early-out must MISS after an edit — the edited block
    /// reshapes (new `Rc`) while its unedited neighbors still reuse theirs,
    /// and unedited markers keep their shaped `Rc` through the rebuild (the
    /// fix-3 carry path — pre-fix every marker re-shaped on every rebuild).
    #[test]
    fn edit_rebuilds_only_the_edited_block_and_carries_unedited_markers() {
        use crate::rich_doc::ParagraphProps;
        let mut m = three_para_model();
        // Blocks (the seed is replaced): 0 "alpha", 1 "beta" (numbered),
        // 2 "gamma".
        m.set_paragraph_props(
            1,
            (ParagraphProps::default()).with_list(ListStyle::Numbered),
        );
        let mut idx = DocLayoutIndex::new();
        idx.relayout(&m, &base(), 400.0);
        let alpha_ptr = idx.entries()[0].shaped().map(Rc::as_ptr);
        let beta_marker_ptr = idx.entries()[1]
            .marker
            .as_ref()
            .map(|(_, rc)| Rc::as_ptr(rc))
            .expect("numbered marker shaped");
        // Edit "gamma" (block 2) — versions of 0..=1 stay put.
        m.insert_text(
            DocCaret {
                block: 2,
                pos: BytePos(0),
            },
            "x",
        );
        idx.relayout(&m, &base(), 400.0);
        assert_eq!(
            idx.entries()[0].shaped().map(Rc::as_ptr),
            alpha_ptr,
            "unedited paragraph reuses its shape through the rebuild"
        );
        assert_eq!(
            idx.entries()[1]
                .marker
                .as_ref()
                .map(|(_, rc)| Rc::as_ptr(rc)),
            Some(beta_marker_ptr),
            "unedited list marker reuses its shape through the rebuild"
        );
        assert!(
            idx.entries()[2].shaped().is_some(),
            "edited paragraph re-shaped"
        );
    }

    /// Fix-3 correctness floor: marker reuse is TEXT-keyed, so an insertion
    /// that renumbers followers must re-derive their marker texts — the
    /// carried shape never wins over a disagreeing text.
    #[test]
    fn renumbering_insert_refreshes_follower_marker_texts() {
        use crate::rich_doc::ParagraphProps;
        let mut m = RichDocModel::new();
        m.push_paragraph("one", RichStyle::plain());
        m.push_paragraph("two", RichStyle::plain());
        let numbered = (ParagraphProps::default()).with_list(ListStyle::Numbered);
        // Blocks (the seed is replaced): 0 "one", 1 "two".
        m.set_paragraph_props(0, numbered);
        m.set_paragraph_props(1, numbered);
        let mut idx = DocLayoutIndex::new();
        idx.relayout(&m, &base(), 400.0);
        let texts: Vec<_> = idx
            .entries()
            .iter()
            .map(|e| e.marker.as_ref().map(|(t, _)| t.clone()))
            .collect();
        assert_eq!(texts[0].as_deref(), Some("1."));
        assert_eq!(texts[1].as_deref(), Some("2."));
        // Split "one" at its start: a NEW numbered item lands above the two
        // existing ones (warm index) — followers renumber.
        let caret = m.clamp(DocCaret {
            block: 0,
            pos: BytePos(0),
        });
        m.split_paragraph(caret);
        idx.relayout(&m, &base(), 400.0);
        let texts: Vec<_> = idx
            .entries()
            .iter()
            .map(|e| e.marker.as_ref().map(|(t, _)| t.clone()))
            .collect();
        let numbers: Vec<_> = texts.iter().flatten().cloned().collect();
        assert_eq!(
            numbers,
            vec!["1.".to_string(), "2.".to_string(), "3.".to_string()],
            "followers renumber through the warm (carrying) index"
        );
    }
}

#[cfg(all(test, feature = "skia"))]
#[path = "doc_layout/story_preparation_tests.rs"]
mod story_preparation_tests;

#[cfg(all(test, feature = "skia"))]
#[path = "doc_layout/spacing_placement_tests.rs"]
mod spacing_placement_tests;

#[cfg(all(test, feature = "skia"))]
#[path = "doc_layout/spacing_quality_tests.rs"]
mod spacing_quality_tests;

#[cfg(test)]
#[path = "doc_layout/f9c_preparation_recovery_tests.rs"]
mod f9c_preparation_recovery_tests;
// These tests draw through Skia.
#[cfg(all(test, feature = "skia"))]
#[path = "doc_layout/shape_release_tests.rs"]
mod shape_release_tests;

#[cfg(all(test, feature = "skia"))]
#[path = "doc_layout/f9c_current_span_tests.rs"]
mod f9c_current_span_tests;

mod embed_provider_bindings;
pub use embed_provider_bindings::EmbedProviderBindings;

#[cfg(test)]
#[path = "doc_layout/f9d_existing_span_native_originals.rs"]
mod f9d_existing_span_native_originals;

impl TableCellLayout {
    /// Effective physical insets from the sole native table-property receipt.
    pub fn content_insets(&self) -> openapp_geo::Insets {
        let v = self.props.insets.resolved();
        openapp_geo::Insets {
            left: v.left + self.spacing.left,
            right: v.right + self.spacing.right,
            top: v.top + self.spacing.top,
            bottom: v.bottom + self.spacing.bottom,
        }
    }
    /// Cell face inside the same accepted original track/span allocation.
    /// The source-edge flags suppress spacing at internal continuation cuts.
    pub fn face_rect(
        &self,
        top: f32,
        height: f32,
        edges: (bool, bool),
    ) -> openapp_geo::space::Rect<openapp_geo::space::Local> {
        let above = if edges.0 { self.spacing.top } else { 0.0 };
        let below = if edges.1 { self.spacing.bottom } else { 0.0 };
        openapp_geo::space::Rect::new(
            self.display_x() + self.spacing.left,
            top + above,
            (self.display_width() - self.spacing.left - self.spacing.right).max(0.0),
            (height - above - below).max(0.0),
        )
    }
    /// Decoration charged once on every emitted physical cell fragment.
    pub fn vertical_inset(&self) -> f32 {
        let v = self.content_insets();
        v.top + v.bottom
    }
}
impl TableRowLayout {
    /// Shared row decoration envelope; each cell receives the difference back
    /// in its own content budget, so unlike sides never add across peers.
    pub(crate) fn vertical_inset(&self) -> f32 {
        self.cells
            .iter()
            .filter(|cell| !cell.is_covered())
            .map(TableCellLayout::vertical_inset)
            .fold(0.0, f32::max)
    }
}

impl DocLayoutIndex {
    pub(crate) fn prepare_flow_source(
        &mut self,
        model: &RichDocModel,
        base: &TextStyle,
        block: BlockId,
        (window, width): (&NativeFlowWindow, f32),
        (objects, embeds): (
            Option<&dyn DocObjectRenderer>,
            Option<&dyn DocEmbedRenderer>,
        ),
        fields: Option<&mut fields::FieldMeasurePass<'_>>,
    ) -> Option<Rc<BlockLayout>> {
        let source = model.blocks().find(|entry| entry.id() == block)?;
        if let Some(embed) = source.as_embed() {
            let mut entry = self.entries.iter().find(|entry| entry.id == block)?.clone();
            entry.embed_size = prepared_embed_size(embed, width, embeds);
            entry.height = entry.embed_size.map_or_else(
                || prepared_embed_height(embed, width, embeds),
                |size| size.height.max(1.0),
            );
            return Some(Rc::new(entry));
        }
        if width == self.width
            && match window {
                NativeFlowWindow::Paragraph(start) => *start == 0,
                NativeFlowWindow::Table(windows) => windows.is_empty(),
            }
        {
            return self
                .entries
                .iter()
                .find(|entry| entry.id == block)
                .cloned()
                .map(Rc::new);
        }
        if let NativeFlowWindow::Table(windows) = window {
            let DocBlock::Table(table) = source else {
                return None;
            };
            let mut entry = self.entries.iter().find(|entry| entry.id == block)?.clone();
            let (rows, height) =
                self.layout_table_window(table, base, width, objects, fields, windows);
            entry.height = height;
            entry.kind = BlockLayoutKind::Table(rows);
            return Some(Rc::new(entry));
        }
        let NativeFlowWindow::Paragraph(start) = *window else {
            return None;
        };
        let paragraph = source.as_paragraph()?;
        if !paragraph.text().as_str().is_char_boundary(start) {
            return None;
        }
        let mut entry = self.entries.iter().find(|entry| entry.id == block)?.clone();
        let prepared = self.prepare_story_paragraph_window(
            paragraph.text(),
            paragraph.props(),
            paragraph.formatting(),
            base,
            (width, start),
            NativeStoryInputs {
                objects,
                origin: Some(crate::DocAddress::Document {
                    block,
                    pos: crate::BytePos(start),
                    affinity: crate::Affinity::Downstream,
                }),
                fields,
                prepared: None,
            },
        );
        entry.indent = prepared.indent;
        entry.height = prepared.shaped.height();
        entry.object_ids = prepared.object_ids;
        entry.kind = BlockLayoutKind::Paragraph(Rc::new(prepared.shaped));
        if start > 0 {
            entry.marker = None;
        }
        Some(Rc::new(entry))
    }
}

impl DocLayoutIndex {
    pub(crate) fn prepare_flow_table_windows(
        &mut self,
        model: &RichDocModel,
        base: &TextStyle,
        full: &Rc<BlockLayout>,
        windows: &[CellSourceWindow],
        objects: Option<&dyn DocObjectRenderer>,
        mut fields: Option<&mut fields::FieldMeasurePass<'_>>,
    ) -> Option<Rc<BlockLayout>> {
        if windows.is_empty() {
            return Some(Rc::clone(full));
        }
        let table = model
            .blocks()
            .find(|block| block.id() == full.id)?
            .as_table()?;
        let mut entry = (**full).clone();
        let BlockLayoutKind::Table(rows) = &mut entry.kind else {
            return None;
        };
        for window in windows {
            let source = table.cell_or_default(window.row as u32, window.column as u32);
            let paragraph = source.paras.get(window.paragraph)?;
            if !paragraph.text.as_str().is_char_boundary(window.byte) {
                return None;
            }
            let cell = rows.get_mut(window.row)?.cells.get_mut(window.column)?;
            let insets = cell.content_insets();
            let width = (cell.display_width() - insets.left - insets.right).max(1.0);
            let flat = source
                .paras
                .iter()
                .take(window.paragraph)
                .map(|paragraph| paragraph.text.as_str().len() + 1)
                .sum::<usize>();
            let origin = table
                .row_id(window.row as u32)
                .zip(table.col_id(window.column as u32))
                .map(|(row, col)| crate::DocAddress::Cell {
                    table: table.id(),
                    row,
                    col,
                    pos: crate::BytePos(flat + window.byte),
                    affinity: crate::Affinity::Downstream,
                });
            let prepared = self.prepare_story_paragraph_window(
                &paragraph.text,
                paragraph.props,
                &paragraph.formatting,
                base,
                (width, window.byte),
                NativeStoryInputs {
                    objects,
                    origin,
                    fields: fields.as_deref_mut(),
                    prepared: None,
                },
            );
            let target = cell.paras.get_mut(window.paragraph)?;
            target.shaped = Rc::new(prepared.shaped);
            target.indent = prepared.indent;
            target.object_ids = prepared.object_ids;
            target.object_bytes = paragraph
                .text
                .objects()
                .map(|(_, byte, _)| byte.0)
                .collect();
            if window.byte > 0 {
                target.marker = None;
            }
        }
        Some(Rc::new(entry))
    }
}

#[cfg(test)]
mod cowriter_g265_intrinsic_checks {
    use super::*;
    struct Provider(Size);
    impl DocEmbedRenderer for Provider {
        fn measure(&self, _: &dyn std::any::Any, width: f32) -> f32 {
            width / 4.0
        }
        fn intrinsic_size(&self, _: &dyn std::any::Any, _: f32) -> Option<Size> {
            Some(self.0)
        }
        fn paint(
            &self,
            _: &dyn std::any::Any,
            _: &mut openapp_widget::LocalPaintCtx<'_, '_>,
            _: openapp_geo::space::Rect<openapp_geo::space::Local>,
        ) {
        }
    }
    #[test]
    fn g265_intrinsic_metrics_fit_each_receiving_band_and_invalid_boxes_preserve_legacy_measure() {
        let mut m = RichDocModel::new();
        m.push_embed(Rc::new(7_u32));
        let e = m.blocks().find_map(crate::DocBlock::as_embed).unwrap();
        let natural = Provider(Size {
            width: 600.0,
            height: 300.0,
        });
        assert_eq!(
            prepared_embed_size(e, 200.0, Some(&natural)),
            Some(Size {
                width: 200.0,
                height: 100.0
            })
        );
        assert_eq!(
            prepared_embed_size(e, 400.0, Some(&natural)),
            Some(Size {
                width: 400.0,
                height: 200.0
            })
        );
        assert_eq!(
            prepared_embed_size(e, 900.0, Some(&natural)),
            Some(natural.0)
        );
        for bad in [
            Size {
                width: f32::NAN,
                height: 20.0,
            },
            Size {
                width: 0.0,
                height: 20.0,
            },
            Size {
                width: 20.0,
                height: f32::INFINITY,
            },
        ] {
            let provider = Provider(bad);
            assert_eq!(prepared_embed_size(e, 200.0, Some(&provider)), None);
            assert_eq!(prepared_embed_height(e, 200.0, Some(&provider)), 50.0);
        }
        assert_eq!(e.sizing(), crate::DocEmbedSizing::Measured);
    }
}
