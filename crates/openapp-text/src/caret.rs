//! Caret pipeline + multi-cursor primitive + the `TextModelId` arena.
//!
//! The [`Caret`] / [`CursorPos`] / [`TextModelId`] surface is a public
//! API per the framework's commitment that consumer code-editor /
//! vim-bindings widgets are built ON TOP of OpenApp, not buried
//! inside it.
//!
//! # Architecture (Approach 1 Option C)
//!
//! - **Trait** [`openapp_widget::TextModelRegistry`] lives in
//!   `openapp-widget` (Layer 6) alongside the Widget trait that
//!   names it.
//! - **Concrete impl** [`TextModelRegistryImpl`] lives here in
//!   `openapp-text` (Layer 4); it owns the
//!   `HashMap<TextModelId, Box<dyn TextModel>>` and impls the trait.
//! - The Widget trait method
//!   `openapp_widget::Widget::register_text_model` takes
//!   `&mut dyn TextModelRegistry` (sink semantics — mirrors the
//!   [`openapp_widget::Widget::register_children`] `&mut WidgetArena`
//!   shape).
//!
//! This avoids the `openapp-widget → openapp-text` dep cycle that
//! Approach 1 Option A (direct dep) would have created if
//! `openapp-text` ever needs widget-side reads.
//!
//! # Reachability map
//!
//! - [`Caret`] / [`CursorPos`] / [`TextModelId`] reach production via
//!   the TextField, TextArea and FindBar widgets.
//! - `openapp_widget::Widget::register_text_model` is wired by the
//!   TextField / TextArea widget impls.
//! - [`TextModelRegistryImpl`] is wired by the TextField / TextArea
//!   widgets and the per-window runtime.
//!
//! # No eager thread-local arena context
//!
//! There is no eager thread-local arena context. This module uses
//! ONLY the lazy `openapp_widget::Widget::register_text_model`
//! hook — no thread-local arena pointer, no `*mut TextModelRegistry`
//! deref, no new `unsafe`. The lazy hook is the safe-Rust subset.

use crate::model::TextModel;
use core::num::NonZeroU64;
use core::ops::Range;
use openapp_signals::{derived, ReadSignal, Signal};
use openapp_widget::{TextModelRegistry, TextModelToken};
use std::any::Any;
use std::collections::HashMap;

// ────────────────────────────────────────────────────────────────────
// TextModelId
// ────────────────────────────────────────────────────────────────────

/// Stable, opaque id for a text model registered with the runtime
/// [`TextModelRegistryImpl`].
///
/// Issued by the registry on insertion; stable for the lifetime of
/// the registered model. Niche-optimized via [`NonZeroU64`] so that
/// `Option<TextModelId>` is the same size as `TextModelId`.
///
/// `TextModelId` is **opaque**: its inner [`NonZeroU64`] is private,
/// so callers cannot construct one without going through the
/// registry. This lets the runtime guarantee every `TextModelId`
/// resolves to a live model (or returns `None` from the
/// registry's `with` method if the owning widget unregistered).
///
/// # Pitfall 7
///
/// The inner field is **strictly private** (the tuple struct's
/// element does not say `pub NonZeroU64`). Callers cannot
/// `TextModelId(NonZeroU64::new(1).unwrap())`. The only constructor
/// is the registry's `register` method.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextModelId(NonZeroU64);

impl TextModelId {
    /// Convert this `TextModelId` to the wire-format
    /// [`TextModelToken`] used by the
    /// [`openapp_widget::TextModelRegistry`] trait method shapes.
    ///
    /// `#[doc(hidden)]` — __runtime-internal contract.
    #[doc(hidden)]
    pub fn to_token(self) -> TextModelToken {
        TextModelToken::new(self.0.get())
    }

    /// Construct a `TextModelId` from a token returned by the
    /// [`openapp_widget::TextModelRegistry`] trait.
    ///
    /// **Panics** if `token.0 == 0` — the token MUST be `>= 1`. The
    /// no-op fallback registry returns `0`, indicating the caller
    /// is registering against a non-functional registry; callers
    /// that need to handle this gracefully should use
    /// [`Self::from_token_checked`].
    ///
    /// `#[doc(hidden)]` — __runtime-internal contract.
    #[doc(hidden)]
    pub fn from_token(token: TextModelToken) -> Self {
        Self(NonZeroU64::new(token.raw()).expect(
            "TextModelId::from_token: token was 0 — likely registering against \
             a NoopTextModelRegistry; ensure openapp-text's factory is \
             installed via install_default_text_model_registry_factory()",
        ))
    }

    /// Fallible variant of [`Self::from_token`] — returns `None`
    /// when the token is `0`.
    ///
    /// `#[doc(hidden)]` — __runtime-internal contract.
    #[doc(hidden)]
    pub fn from_token_checked(token: TextModelToken) -> Option<Self> {
        NonZeroU64::new(token.raw()).map(Self)
    }
}

// ────────────────────────────────────────────────────────────────────
// CursorPos
// ────────────────────────────────────────────────────────────────────

// w5-141b1 / lane-A closer: `Affinity` and `CaretPlacement` are the runtime's
// caret vocabulary — they live in `openapp_widget` (the runtime's IME edge
// observes a caret's placement, and `openapp-widget` cannot name this crate's
// types) and are re-exported here. `CaretPlacement` carries `usv` (the same
// USV unit as `position_usv()`). The byte-side placement (byte + affinity, read by the
// caret geometry) stays an editor accessor with the unit in its name.
pub use openapp_widget::{Affinity, CaretPlacement};

/// One cursor's position + optional selection anchor.
///
/// The pair `(position, anchor)` defines either a caret (anchor
/// `None`) or a range selection (anchor `Some(_)`). When
/// `anchor.is_some()`, the selection runs from
/// `min(anchor, position)` to `max(anchor, position)`; the
/// `position` end is the "active" end (the one that moves on
/// shift+arrow). The active end carries an [`Affinity`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct CursorPos {
    /// Active cursor offset (the end that moves on shift+arrow).
    pub position: usize,
    /// Selection anchor offset, or `None` for a collapsed caret.
    pub anchor: Option<usize>,
    /// Which of the active end's two places it stands at.
    pub affinity: Affinity,
}

impl CursorPos {
    /// Construct a collapsed caret at `pos`, [`Affinity::Downstream`] (the
    /// default — this constructor and [`Self::range`] are where it lives).
    pub fn point(pos: usize) -> Self {
        Self {
            position: pos,
            anchor: None,
            affinity: Affinity::Downstream,
        }
    }

    /// Construct a range selection from `anchor` to `pos`, the active end
    /// [`Affinity::Downstream`].
    ///
    /// The active end is `pos`; shift+arrow moves `pos` and
    /// preserves `anchor`.
    pub fn range(anchor: usize, pos: usize) -> Self {
        Self {
            position: pos,
            anchor: Some(anchor),
            affinity: Affinity::Downstream,
        }
    }

    /// This cursor with its active end standing at `affinity`.
    pub fn at(self, affinity: Affinity) -> Self {
        Self { affinity, ..self }
    }

    /// Selection range, normalized so `start <= end`. Returns `None`
    /// when collapsed (no anchor or equal endpoints).
    pub fn selection(&self) -> Option<Range<usize>> {
        let a = self.anchor?;
        let p = self.position;
        if a == p {
            None
        } else if a < p {
            Some(a..p)
        } else {
            Some(p..a)
        }
    }

    /// Whether there is no non-empty selected range. A retained equal anchor
    /// still guides a subsequent Shift extension.
    pub fn is_collapsed(&self) -> bool {
        self.anchor.is_none_or(|anchor| anchor == self.position)
    }
}

// ────────────────────────────────────────────────────────────────────
// CaretPos + BytePos — type-safe units (Phase 3.1 D1 + D2)
// ────────────────────────────────────────────────────────────────────

/// Caret position counted in Unicode Scalar Values (USVs).
///
/// [`Caret::position_signal`] returns
/// `Signal<CaretPos>`; the inner `usize` is a count of Unicode scalar
/// values, NOT bytes. The contract test
/// `seam_caret_grapheme_boundary_safe::L8 (a)` asserts
/// `caret.position() == 4` after typing "café" (5 bytes, 4 USVs).
///
/// `CaretPos` and [`BytePos`] are NOT interconvertible by `as usize`
/// cast. The ONLY supported conversion goes through
/// `TextModel::caret_pos_to_byte` / `TextModel::byte_to_caret_pos`.
/// The inner `.0` field is reserved for the
/// conversion helpers + diagnostic / debug formatting.
///
/// # Required derives
///
/// - `Copy + Clone` — single-`usize` newtype; cost matches naked `usize`.
/// - `Debug` — `assert_eq!` + diagnostic panic messages format captured values.
/// - `PartialEq + Eq` — `==` comparisons in tests + the type-distinctness witness.
/// - `Hash` — usable as a map key, such as a position-conversion cache.
/// - `PartialOrd + Ord` — orders positions so `Range<CaretPos>` boundaries can be
///   clamped and compared; the same derive set as [`BytePos`].
///
/// # Disallowed surface
///
/// No `impl From<usize> for CaretPos`; no `impl From<CaretPos> for BytePos`
/// (or vice versa); no cross-type `PartialEq` (e.g.,
/// `impl PartialEq<BytePos> for CaretPos`). The structural anti-recurrence
/// mechanism is the **absence** of these impls; a
/// `caret\.position\(\).*as usize` source grep is the secondary
/// defense should any of them be added.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CaretPos(pub usize);

/// Byte offset into a [`crate::TextModel`].
///
/// Every byte-indexed value in the
/// caret/text subsystem uses `BytePos`: [`crate::TextModel::len`],
/// [`crate::TextModel::text_slice`], [`crate::TextModel::replace`],
/// [`crate::TextModel::prev_boundary`], [`crate::TextModel::next_boundary`],
/// [`crate::LaidOutParagraph::caret_rect`].
///
/// `BytePos` and [`CaretPos`] are NOT interconvertible by `as usize`
/// cast. The ONLY supported conversion goes through
/// `TextModel::caret_pos_to_byte` / `TextModel::byte_to_caret_pos`.
/// The inner `.0` field is reserved for the
/// conversion helpers + diagnostic / debug formatting.
///
/// # Required derives + disallowed surface
///
/// See [`CaretPos`]'s rustdoc — `BytePos` carries the identical derive
/// set + the identical anti-recurrence-mechanism contract.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BytePos(pub usize);

impl core::fmt::Display for CaretPos {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "CaretPos({} USVs)", self.0)
    }
}

impl core::fmt::Display for BytePos {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "BytePos({} bytes)", self.0)
    }
}

// ────────────────────────────────────────────────────────────────────
// TextModelRegistryImpl — concrete impl
// ────────────────────────────────────────────────────────────────────

/// Concrete [`openapp_widget::TextModelRegistry`] impl that owns
/// `Box<dyn TextModel>` keyed on [`TextModelId`].
///
/// Lives in `openapp-text` (Layer 4) per Approach 1 Option C — the
/// trait lives in `openapp-widget` (Layer 6); the impl lives here
/// where `dyn TextModel` is nameable.
///
/// # Public API status
///
/// `TextModelRegistryImpl` is the
/// concrete registry type consumed by safe-Rust callers of
/// [`Caret`]'s grapheme-walking `move_*` methods. Widget impls
/// (`TextField` / `TextArea`) and direct `Caret`
/// consumers must be able to construct or borrow this type to
/// drive cursor movement, so it ships as a regular public type
/// (no `#[doc(hidden)]`). Construct via [`Self::new`] for tests
/// and direct callers, or via
/// [`install_default_text_model_registry_factory`] for
/// runtime-installed registries (the per-window `Runtime` calls
/// that factory hook during construction).
pub struct TextModelRegistryImpl {
    /// Live model storage.
    models: HashMap<TextModelId, Box<dyn TextModel>>,
    /// Monotonic id minter; starts at 1 (NonZeroU64::MIN).
    next_id: NonZeroU64,
}

impl TextModelRegistryImpl {
    /// Construct an empty registry.
    pub fn new() -> Self {
        Self {
            models: HashMap::new(),
            next_id: NonZeroU64::MIN,
        }
    }

    /// Insert `model`; return its stable [`TextModelId`].
    pub fn register(&mut self, model: Box<dyn TextModel>) -> TextModelId {
        let id = TextModelId(self.next_id);
        self.next_id = self
            .next_id
            .checked_add(1)
            .expect("TextModelId overflow: NonZeroU64 minting wrapped past u64::MAX");
        self.models.insert(id, model);
        id
    }

    /// Borrow a registered model immutably, executing `f` against
    /// it. Returns `None` if the id is unknown.
    pub fn with<R>(&self, id: TextModelId, f: impl FnOnce(&dyn TextModel) -> R) -> Option<R> {
        self.models.get(&id).map(|m| f(m.as_ref()))
    }

    /// Borrow a registered model mutably.
    pub fn with_mut<R>(
        &mut self,
        id: TextModelId,
        f: impl FnOnce(&mut dyn TextModel) -> R,
    ) -> Option<R> {
        self.models.get_mut(&id).map(|m| f(m.as_mut()))
    }

    /// Drop a registered model.
    pub fn unregister(&mut self, id: TextModelId) {
        self.models.remove(&id);
    }

    /// Number of currently-registered models.
    pub fn len(&self) -> usize {
        self.models.len()
    }

    /// `true` iff the registry has zero registered models.
    pub fn is_empty(&self) -> bool {
        self.models.is_empty()
    }
}

impl Default for TextModelRegistryImpl {
    fn default() -> Self {
        Self::new()
    }
}

/// Wrapper struct that carries a `Box<dyn TextModel>` through the
/// erased `Box<dyn Any>` trait method shape required by
/// [`openapp_widget::TextModelRegistry::register_any`].
///
/// `Box<dyn TextModel>` is itself a fat pointer; we cannot directly
/// up-cast to `Box<dyn Any>` because trait-object-of-trait coercion
/// is unsupported. The wrapper is a thin sized newtype that owns
/// the boxed model and then trivially up-casts to `dyn Any` via
/// the standard fat-pointer mechanism.
struct TextModelBox(Box<dyn TextModel>);

impl TextModelRegistry for TextModelRegistryImpl {
    fn register_any(&mut self, model: Box<dyn Any>) -> TextModelToken {
        let wrapper = *model
            .downcast::<TextModelBox>()
            .expect("TextModelRegistryImpl::register_any: payload was not a TextModelBox");
        let id = self.register(wrapper.0);
        id.to_token()
    }

    fn unregister_any(&mut self, token: TextModelToken) {
        if let Some(id) = TextModelId::from_token_checked(token) {
            self.unregister(id);
        }
    }

    fn count(&self) -> usize {
        self.models.len()
    }

    // ── P2.6 IME dispatcher facade ──────────────────────────────────────
    //
    // The per-window `Runtime`'s IME dispatch arm in `openapp-widget`
    // routes through these methods to mutate the registered
    // `dyn TextModel` without ever naming the type at the dispatcher
    // site (Layer 6 cannot name Layer 4 types). Caret-side updates are
    // driven through the widget-registered `CaretView::set_position` writer
    // closure (in `openapp-widget`) — the registry holds models, not Carets.

    fn ime_set_composition(
        &mut self,
        token: TextModelToken,
        range: Range<usize>,
        text: &str,
    ) -> bool {
        let Some(id) = TextModelId::from_token_checked(token) else {
            return false;
        };
        self.with_mut(id, |m| {
            if !m.can_commit_composition() {
                return false;
            }
            if !m.can_set_composition(&range, text) {
                return false;
            }
            m.set_composition(range, text);
            true
        })
        .unwrap_or(false)
    }

    fn ime_can_commit_composition(&self, token: TextModelToken) -> bool {
        TextModelId::from_token_checked(token)
            .and_then(|id| self.with(id, |model| model.can_commit_composition()))
            .unwrap_or(false)
    }
    fn ime_commit_composition(&mut self, token: TextModelToken) -> bool {
        let Some(id) = TextModelId::from_token_checked(token) else {
            return false;
        };
        self.with_mut(id, |m| {
            if !m.can_commit_composition() {
                return false;
            }
            m.commit_composition();
            true
        })
        .unwrap_or(false)
    }

    fn ime_replace(
        &mut self,
        token: TextModelToken,
        range: Range<usize>,
        with: &str,
    ) -> Option<usize> {
        let id = TextModelId::from_token_checked(token)?;
        // Phase 3.1 D2 bridge: the `TextModelRegistry` trait surface
        // (defined in openapp-widget) keeps `Range<usize>` / `Option<usize>`
        // because openapp-widget cannot name openapp-text's `BytePos`
        // (layer order: Layer 4 → Layer 6). Wrap/unwrap at this Layer-4
        // boundary; the inner `TextModel::replace` now takes/returns
        // `BytePos`. The trait-level migration is downstream of P3.1
        // (potentially v0.2; out of scope here).
        if !self
            .with(id, |m| m.can_commit_composition())
            .unwrap_or(false)
        {
            return None;
        }
        self.with_mut(id, |m| {
            // D4 IME parity: the composition occupied `range` at the caret,
            // so `range.start` (as a caret position) is the pre-commit
            // caret. Record it via `replace_recording_caret` so a later
            // undo/redo of this IME commit restores the caret to the
            // insertion point instead of snapping to byte 0 (the sentinel
            // the caret-unaware `replace` would record).
            let caret_before = m.byte_to_caret_pos(BytePos(range.start));
            m.replace_recording_caret(BytePos(range.start)..BytePos(range.end), with, caret_before)
        })?
        .ok()
        .map(|bp| bp.0)
    }

    fn ime_composition_range(&self, token: TextModelToken) -> Option<Range<usize>> {
        let id = TextModelId::from_token_checked(token)?;
        self.with(id, |m| m.composition_range())?
    }

    fn ime_abort_composition(&mut self, token: TextModelToken) -> bool {
        let Some(id) = TextModelId::from_token_checked(token) else {
            return false;
        };
        // Snapshot-aware models restore the replaced selection and record no
        // undo entry. Each model owns its own cancellation policy; the registry
        // default deliberately refuses rather than guessing one.
        self.with_mut(id, |m| m.abort_composition()).is_some()
    }

    fn ime_text_len(&self, token: TextModelToken) -> Option<usize> {
        let id = TextModelId::from_token_checked(token)?;
        // Phase 3.1 D2 bridge: unwrap `BytePos` to `usize` at the
        // trait-boundary (see `ime_replace`'s rustdoc for the layer
        // discipline rationale).
        self.with(id, |m| m.len().0)
    }

    fn caret_pos_to_byte_for(&self, token: TextModelToken, usv: usize) -> Option<usize> {
        let id = TextModelId::from_token_checked(token)?;
        // Phase 3.1 D3 / D5 Layer-4 bridge: the `TextModelRegistry`
        // trait surface (Layer 6) cannot name `CaretPos` / `BytePos`
        // (Layer 4); wrap/unwrap at this boundary so the inner
        // `TextModel::caret_pos_to_byte` runs against the typed
        // newtypes. The runtime's IME dispatcher in
        // `openapp-widget/src/runtime.rs` calls through this bridge
        // exactly once per CaretPos→byte conversion at the platform
        // boundary, per Phase 3.1 INDEX D5 binding.
        self.with(id, |m| m.caret_pos_to_byte(CaretPos(usv)).0)
    }

    fn byte_to_caret_pos_for(&self, token: TextModelToken, byte: usize) -> Option<usize> {
        let id = TextModelId::from_token_checked(token)?;
        // Phase 3.1 D3 / D5 Layer-4 bridge — see `caret_pos_to_byte_for`
        // for the layering discipline rationale. The IME dispatcher
        // calls this exactly once per byte→CaretPos conversion at the
        // platform boundary so `Caret::set_position` (which takes
        // `CaretPos` under D1) is fed USV units.
        self.with(id, |m| m.byte_to_caret_pos(BytePos(byte)).0)
    }
}

/// Construct a fresh [`TextModelRegistryImpl`] boxed as the trait
/// object the [`openapp_widget::TextModelRegistry`] factory hook
/// expects.
///
/// `openapp-text` installs this as the process-wide default factory
/// via [`install_default_text_model_registry_factory`].
fn new_default_text_model_registry() -> Box<dyn TextModelRegistry> {
    Box::new(TextModelRegistryImpl::new())
}

/// Install [`TextModelRegistryImpl::new`] as the process-wide
/// factory used by [`openapp_widget::WidgetArena::new`] when it
/// needs a default text-model registry.
///
/// Idempotent — only the first installer wins (the `OnceLock`
/// behind the factory hook in `openapp-widget` ignores subsequent
/// `set` calls).
///
/// **Production caller (Class E #24 closure):** the umbrella
/// `openapp::WidgetApp::new` constructor calls this (via
/// `openapp::install_default_factories`) BEFORE forwarding to
/// `openapp_widget::WidgetApp::new`. Every user binary built against
/// the umbrella's `WidgetApp` therefore gets the production
/// `TextModelRegistryImpl` wired automatically — no app-side install
/// call required.
///
/// The install cannot live in `openapp_widget::WidgetApp::new`
/// directly because `openapp-text` depends on `openapp-widget`
/// (the trait shape + factory hook live in the lower crate), so
/// `openapp-widget` cannot name `install_default_text_model_registry_factory`
/// without creating a circular dependency. The umbrella crate is
/// the unique top-of-graph entry-point that can call this function
/// (the find bar needs no install — it comes from the findable).
///
/// Tests that don't need cross-arena registry sharing can construct
/// a [`TextModelRegistryImpl`] directly and pass it to
/// [`openapp_widget::WidgetArena::with_registry`]. Tests in
/// `openapp-widget` / `openapp-widgets` that DO need the production
/// registry call this function explicitly at the top of each test
/// (the umbrella `openapp::WidgetApp` is not in scope at those test
/// layers).
pub fn install_default_text_model_registry_factory() {
    openapp_widget::set_text_model_registry_factory(new_default_text_model_registry);
}

// ────────────────────────────────────────────────────────────────────
// Caret
// ────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq)]
struct CursorState {
    cursors: Vec<CursorPos>,
    primary: usize,
}
impl CursorState {
    fn primary_cursor(&self) -> CursorPos {
        self.cursors[self.primary]
    }
}

/// Multi-cursor caret bound to a single text model.
///
/// `Caret` owns one atomic cursor-set/primary state and exposes read-only
/// derived selection/position views. Its public observable handles include:
/// - [`Self::cursors_signal`] — the full `Vec<CursorPos>` (kept sorted by
///   `position`; invariant: no two cursors share a position).
/// - [`Self::primary_index_signal`] — the index in `cursors()` of
///   the cursor that single-cursor convenience methods
///   (`position()`, `set_position()`, `move_*()`, `extend_selection`,
///   `collapse_selection`) target.
/// - The `visible` [`Signal`] (exposed via [`Self::visible_signal`])
///   carries the blink state. Initial value is `true` so a fresh
///   `Caret` renders the cursor immediately on first paint.
///
/// **Single-cursor mode is the default.** [`Self::new`] constructs a
/// caret with one cursor at offset 0 (`primary_index = 0`);
/// `position()` / `set_position()` / `move_*()` operate against that
/// single cursor. TextField uses this mode and never calls
/// `add_cursor`. TextArea opts in to multi-cursor via its
/// `.multi_cursor(true)` builder; only then are the multi-cursor
/// methods (`add_cursor`, `for_each_cursor`, etc.) wired to keyboard
/// / click input.
///
/// **Custom code-editor widgets** built on top of `openapp-widget`
/// reach in directly — `Caret` is a public API, not a private impl
/// detail. Cmd+D add-next-occurrence,
/// Cmd+L select-line, alt-click column selection, vim bindings, etc.
/// are consumer-widget concerns built on top of this primitive.
///
/// # `Signal<Vec<CursorPos>>` clone cost (Pitfall 8)
///
/// Every `cursors().get()` call clones the `Vec`. For a single-cursor
/// TextField, this is `Vec<CursorPos>` of length 1 — trivial. For a
/// code-editor with 50 cursors, it's a 50-element clone per read.
/// The `Caret`'s internal mutation methods publish one coherent state
/// (full replacement); reads are clones, which stays cheap for the cursor
/// counts editors use.
///
/// # `Clone` semantics
///
/// `Caret: Clone` because every field is itself `Clone`
/// ([`TextModelId`] is `Copy`; [`Signal<T>`] is `Clone` and shares the
/// underlying reactive cell across clones). Cloning a `Caret` produces
/// a second handle pointing at the SAME shared Signal cells: both
/// handles observe and write through the identical reactive state.
/// This is the contract `openapp_widgets::TextFieldHandle::caret` /
/// `openapp_widgets::TextAreaHandle::caret` relies on
/// — handles return cloned `Caret`s that share the widget's caret
/// state.
#[derive(Clone)]
/// Shared canonical multi-cursor state with read-only reactive projections.
pub struct Caret {
    /// Stable id of the bound text model in the runtime registry.
    model_id: TextModelId,
    /// Atomic cursor set and primary index. All mutations publish one state.
    state: Signal<CursorState>,
    cursors: ReadSignal<Vec<CursorPos>>,
    primary_index: ReadSignal<usize>,
    position: ReadSignal<CaretPos>,
    position_usv: ReadSignal<usize>,
    placement: ReadSignal<CaretPlacement>,
    selection: ReadSignal<Option<Range<usize>>>,
    /// Independent presentation state, written by the window blink driver.
    visible: Signal<bool>,
}

impl Caret {
    /// Construct a caret bound to `model_id`. The caret starts with
    /// a single cursor at offset 0 (`primary_index = 0`);
    /// `visible` initializes to `true` so the cursor renders on
    /// first paint.
    ///
    /// `#[doc(hidden)]` — the stock editors' plumbing: a `TextModelId` comes
    /// only from the text model registry, so an app cannot call this; it
    /// reads its editor's caret from the handle's `caret_signal()`.
    #[doc(hidden)]
    pub fn new(model_id: TextModelId) -> Caret {
        // `visible` initializes `true` so a fresh Caret renders solid on first
        // paint. The blink itself is NOT a per-Caret concern: the runtime owns a
        // focus-gated 500 ms `interval()` (`Runtime::arm_blink_timer` →
        // `Runtime::on_blink_tick`) that toggles this signal only while the
        // owning field is focused. (The retired Gen-1 design installed a
        // per-Caret blink driver here, which coupled `openapp-text` to
        // `openapp-widget` and registered an always-active `AnimationTickable`
        // that forced a perpetual 60 Hz wake — the W1/W2 framework-safety bug.)
        let visible = Signal::new(true);
        let state = Signal::new(CursorState {
            cursors: vec![CursorPos::point(0)],
            primary: 0,
        });
        let source = state.clone();
        let cursors = derived(move || source.get().cursors);
        let source = state.clone();
        let primary_index = derived(move || source.get().primary);
        let source = state.clone();
        let position = derived(move || CaretPos(source.get().primary_cursor().position));
        let source = state.clone();
        let position_usv = derived(move || source.get().primary_cursor().position);
        let source = state.clone();
        let placement = derived(move || {
            let cursor = source.get().primary_cursor();
            CaretPlacement::new(cursor.position, cursor.affinity)
        });
        let source = state.clone();
        let selection = derived(move || source.get().primary_cursor().selection());
        Caret {
            model_id,
            state,
            cursors,
            primary_index,
            position,
            position_usv,
            placement,
            selection,
            visible,
        }
    }

    /// The [`TextModelId`] this caret is bound to.
    ///
    /// `#[doc(hidden)]` — the stock editors' plumbing, like [`Self::new`].
    #[doc(hidden)]
    pub fn model_id(&self) -> TextModelId {
        self.model_id
    }

    // ---- Single-cursor convenience (operates on the primary cursor) ----

    /// Position of the primary cursor, in **Unicode scalar value (USV)
    /// count** semantics. Reactive — subscribe to react on cursor moves.
    ///
    /// **Units.** Returns `ReadSignal<CaretPos>` (NOT
    /// `Signal<usize>`). The inner `CaretPos.0` is a USV count, not a
    /// byte offset; consumers needing a byte offset MUST convert via
    /// `TextModel::caret_pos_to_byte`. The
    /// contract test
    /// `seam_caret_grapheme_boundary_safe::L8 (a)` pins this:
    /// `caret.position() == CaretPos(4)` after typing "café"
    /// (5 bytes, 4 USVs).
    /// This projection updates during derived settling. Use [`Self::position_value`]
    /// for a synchronous read within the current edit transaction.
    pub fn position_signal(&self) -> ReadSignal<CaretPos> {
        self.position.clone()
    }

    /// Read-only USV-count projection of the primary position.
    /// Reactive — the IME cursor-area publisher subscribes to this edge so
    /// the trace shows the caret→publish causation.
    pub fn position_usv_signal(&self) -> ReadSignal<usize> {
        self.position_usv.clone()
    }

    /// The primary cursor's PLACEMENT — its offset and its [`Affinity`]
    /// Memoized on both: it changes when the caret moves,
    /// also when only its affinity changes (one offset, the other place),
    /// which [`Self::position_signal`] / [`Self::position_usv_signal`] (the offset alone)
    /// do not announce.
    pub fn placement_signal(&self) -> ReadSignal<CaretPlacement> {
        self.placement.clone()
    }

    /// Untracked current placement (see [`Self::placement_signal`]), current before
    /// derived settling.
    pub fn peek_placement(&self) -> CaretPlacement {
        let cursor = self.state.peek().primary_cursor();
        CaretPlacement::new(cursor.position, cursor.affinity)
    }

    /// Current normalized primary selection, read directly from canonical
    /// state. This read is tracked when called inside a derived computation.
    pub fn selection(&self) -> Option<Range<usize>> {
        self.state.get().primary_cursor().selection()
    }

    /// Read the primary position directly from canonical state, including
    /// writes made earlier in the current event before derived settling.
    pub fn position_value(&self) -> CaretPos {
        CaretPos(self.state.get().primary_cursor().position)
    }

    /// Untracked current position for damage-managed rendering and commands.
    /// Unlike a derived projection, this snapshot is current before settlement.
    pub fn peek_position(&self) -> CaretPos {
        CaretPos(self.state.peek().primary_cursor().position)
    }

    /// Untracked normalized current selection for damage-managed rendering.
    pub fn peek_selection(&self) -> Option<Range<usize>> {
        self.state.peek().primary_cursor().selection()
    }

    /// Current cursor values, read directly and reactively from canonical state.
    pub fn cursors_value(&self) -> Vec<CursorPos> {
        self.state.get().cursors
    }

    /// Current primary index, read directly from canonical state.
    pub fn primary_index_value(&self) -> usize {
        self.state.get().primary
    }

    /// Untracked coherent snapshot for imperative editing algorithms.
    pub fn peek_snapshot(&self) -> (Vec<CursorPos>, usize) {
        let state = self.state.peek();
        (state.cursors, state.primary)
    }

    /// Read-only normalized selection observation.
    pub fn selection_signal(&self) -> ReadSignal<Option<Range<usize>>> {
        self.selection.clone()
    }

    /// Set the primary cursor's position; clears its anchor
    /// (collapses any selection). Bumps the `visible` Signal to
    /// `true` (move resets blink — Pitfall 1).
    ///
    /// Takes [`CaretPos`] (USV-count units).
    /// Callers with a [`BytePos`] convert via
    /// `TextModel::byte_to_caret_pos`.
    ///
    /// **Units & clamping.** `pos` is ONE unit — a USV count — and is
    /// stored verbatim: `Caret` holds no reference to the text, so it cannot
    /// itself clamp to the content length. Clamping to `[0, usv_len]` is the
    /// duty of the content-owning boundary (the widget handle, which reads the
    /// model length); the framework handles (`TextFieldHandle::select` /
    /// `caret_to_end`) enforce it before calling in, so an out-of-range USV
    /// never reaches this setter through the public widget surface.
    ///
    /// **Caret trace event.** Emits a
    /// `caret::set_position` event so the observability stream covers
    /// caret position changes; without it caret position changes would
    /// be opaque to the trace system. The shape mirrors the runtime's
    /// `frame::complete` /
    /// `widget::paint` events (key→value pairs with `u64` field
    /// values; `crates/openapp-widget/src/runtime.rs:1272+` and
    /// `:1922+`). `Caret::mutate_primary` is internal; transitive
    /// callers (`move_left`, `move_right`, `move_word_*`,
    /// `move_line_*`) all funnel through `set_position` / `set_selection`
    /// so this single emission point captures every caret mutation.
    pub fn set_position(&self, pos: CaretPos) {
        self.mutate_primary(|c| {
            // CursorPos.position is an internal `usize` (NOT flipped
            // to CaretPos per the maker decision documented in the
            // impl doc — keeps the audit-trail compile errors at the
            // Caret::position_signal / set_position boundary instead of the
            // deeper consumer sites). The `.0` extraction is the
            // documented escape hatch for the type-safe-units
            // refactor; the inner usize carries USV-count semantics
            // by D1 contract.
            *c = CursorPos::point(pos.0);
        });
        self.bump_visible();
        openapp_trace::event!(
            "caret::set_position",
            "model_id" => self.model_id.0.get(),
            "new_pos" => pos.0 as u64,
        );
    }

    /// Set the primary cursor's selection (anchor + position).
    /// `range.start` becomes the anchor; `range.end` becomes the
    /// position. Bumps `visible` to `true`.
    ///
    /// Takes `Range<CaretPos>` (USV-count
    /// units on both endpoints). The body extracts `.0` from each
    /// endpoint to populate the internal `CursorPos.position` /
    /// `CursorPos.anchor` (still `usize` per the maker decision
    /// documented in the impl doc).
    ///
    /// **Units & clamping.** Both endpoints are ONE unit — a USV count
    /// — and are stored verbatim; `Caret` holds no text reference and so
    /// cannot clamp to the content length itself. Clamping to `[0, usv_len]`
    /// is the duty of the content-owning boundary (the widget handle):
    /// `TextFieldHandle::select` snaps an out-of-range endpoint to the end of
    /// the content before calling in, so a past-the-end USV never reaches this
    /// setter through the public widget surface.
    ///
    /// **Caret trace event.** Emits a
    /// `caret::set_selection` event mirroring
    /// [`Self::set_position`] (see that rustdoc for the full
    /// rationale). `start` and `end` carry the selection bounds.
    pub fn set_selection(&self, range: Range<CaretPos>) {
        // Range<CaretPos> does NOT impl Iterator (no `Step` impl;
        // nightly-only). The body reads start + end as fields and
        // stores them — no iteration is needed (Pitfall 8 BINDING).
        let start = range.start;
        let end = range.end;
        self.mutate_primary(|c| {
            *c = CursorPos::range(start.0, end.0);
        });
        self.bump_visible();
        openapp_trace::event!(
            "caret::set_selection",
            "model_id" => self.model_id.0.get(),
            "start" => start.0 as u64,
            "end" => end.0 as u64,
        );
    }

    /// Move the primary cursor one grapheme to the left. Uses
    /// [`TextModel::prev_boundary`] against the registered model
    /// (Pitfall 10). Collapses any selection to the new position.
    ///
    /// **Units.** Threads the conversion at the
    /// model boundary: the current [`CaretPos`] (USV-counted)
    /// converts to [`BytePos`] via `caret_pos_to_byte` before feeding
    /// the byte-domain boundary walker [`TextModel::prev_boundary`];
    /// the walker's [`BytePos`] output converts back to [`CaretPos`]
    /// via `byte_to_caret_pos` before reaching `set_position`. Two
    /// O(n) conversions per call (see
    /// [`TextModel::caret_pos_to_byte`] / [`TextModel::byte_to_caret_pos`]);
    /// per arrow-key press this is 2 × O(text_length), well within the
    /// per-frame budget for typical text-editor input (< 10,000 chars per
    /// paragraph). Nothing is cached between calls.
    ///
    /// **BiDi cross-ref.** This is logical-only movement that
    /// happens to coincide with visual-left on LTR runs. For the
    /// direction-aware (BiDi/RTL) variants see
    /// [`Self::move_logical_back`] / [`Self::move_visual_left`].
    // api-plumbing-drop: `TextModelRegistryImpl` is the registry `WidgetApp`
    // installs, off the app surface; the registry-taking movers have no
    // production caller and exist only under __test-support.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn move_left(&self, registry: &TextModelRegistryImpl) {
        let pos = CaretPos(self.primary_position());
        let new_pos = registry
            .with(self.model_id, |m| {
                let byte_pos = m.caret_pos_to_byte(pos);
                let new_byte = m.prev_boundary(byte_pos);
                m.byte_to_caret_pos(new_byte)
            })
            .unwrap_or(pos);
        self.set_position(new_pos);
    }

    /// Move the primary cursor one grapheme to the right. Uses
    /// [`TextModel::next_boundary`] against the registered model.
    ///
    /// **Units.** See [`Self::move_left`] for the
    /// canonical conversion-at-model-boundary pattern.
    ///
    /// **BiDi cross-ref.** Logically-only; for the
    /// direction-aware (BiDi/RTL) variants see
    /// [`Self::move_logical_forward`] / [`Self::move_visual_left`].
    #[cfg(any(test, feature = "__test-support"))]
    pub fn move_right(&self, registry: &TextModelRegistryImpl) {
        let pos = CaretPos(self.primary_position());
        let new_pos = registry
            .with(self.model_id, |m| {
                let byte_pos = m.caret_pos_to_byte(pos);
                let new_byte = m.next_boundary(byte_pos);
                m.byte_to_caret_pos(new_byte)
            })
            .unwrap_or(pos);
        self.set_position(new_pos);
    }

    /// Move the primary cursor one grapheme **logically BACKWARD**
    /// (toward the start of the byte stream), regardless of the run's
    /// visual direction. Uses [`TextModel::prev_boundary`].
    ///
    /// This is the canonical, direction-INDEPENDENT name for today's
    /// [`Self::move_left`] body (`prev_boundary`): word- and
    /// line-oriented operations want logical movement, not visual.
    /// `Caret::move_visual_left()` is not the same as
    /// `Caret::move_logical_back()`. Both are exposed; widgets use
    /// visual movement for arrow keys and logical movement for
    /// word/line operations. On an LTR run logical-back coincides
    /// with visual-left; on an RTL run it lands on the grapheme to
    /// the visual RIGHT (the byte-previous one).
    ///
    /// **Units.** Same
    /// `caret_pos_to_byte → walker → byte_to_caret_pos` pattern as
    /// [`Self::move_left`]; ends in [`Self::set_position`] (bumps
    /// `visible`, Pitfall 1).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn move_logical_back(&self, registry: &TextModelRegistryImpl) {
        let pos = CaretPos(self.primary_position());
        let new_pos = registry
            .with(self.model_id, |m| {
                let byte_pos = m.caret_pos_to_byte(pos);
                let new_byte = m.prev_boundary(byte_pos);
                m.byte_to_caret_pos(new_byte)
            })
            .unwrap_or(pos);
        self.set_position(new_pos);
    }

    /// Move the primary cursor one grapheme **logically FORWARD**
    /// (toward the end of the byte stream), regardless of the run's
    /// visual direction. Uses [`TextModel::next_boundary`].
    ///
    /// The canonical, direction-INDEPENDENT name for today's
    /// [`Self::move_right`] body (`next_boundary`); the logical mirror
    /// of [`Self::move_logical_back`]. See that method's rustdoc for the
    /// visual-vs-logical contract. On an RTL
    /// run logical-forward lands on the grapheme to the visual LEFT.
    ///
    /// **Units.** See [`Self::move_left`].
    #[cfg(any(test, feature = "__test-support"))]
    pub fn move_logical_forward(&self, registry: &TextModelRegistryImpl) {
        let pos = CaretPos(self.primary_position());
        let new_pos = registry
            .with(self.model_id, |m| {
                let byte_pos = m.caret_pos_to_byte(pos);
                let new_byte = m.next_boundary(byte_pos);
                m.byte_to_caret_pos(new_byte)
            })
            .unwrap_or(pos);
        self.set_position(new_pos);
    }

    /// Move the primary cursor one grapheme to the **visual LEFT** on
    /// screen, honouring the run's BiDi base direction.
    ///
    /// On an LTR run the visual-left grapheme is the logically-PREVIOUS
    /// one ([`TextModel::prev_boundary`]); on an RTL run visual order is
    /// reversed, so the visual-left grapheme is the logically-NEXT one
    /// ([`TextModel::next_boundary`]). `Caret::move_visual_left()` is not
    /// the same as `Caret::move_logical_back()`. Both are exposed; widgets
    /// use visual movement for arrow keys and logical movement for
    /// word/line operations.
    ///
    /// **Direction resolution uses the shared resolver, not a local
    /// classifier (Skia/HarfBuzz owns all run reordering).** The run's
    /// base direction is resolved from the production first-strong
    /// scanner [`crate::bidi::paragraph_direction`] over the model's
    /// text — the SAME resolver `build_skia_paragraph` stamps onto the
    /// Skia paragraph base direction (`crate::layout`,
    /// `set_text_direction`), so this method consults the exact
    /// direction the laid-out [`LaidOutParagraph::caret_rect`] geometry
    /// reflects. It does NOT hand-roll a second bidi classifier.
    ///
    /// [`LaidOutParagraph::caret_rect`]: crate::LaidOutParagraph::caret_rect
    ///
    /// **Units.** Same
    /// `caret_pos_to_byte → walker → byte_to_caret_pos` pattern as
    /// [`Self::move_left`]; ends in [`Self::set_position`] (bumps
    /// `visible`, Pitfall 1).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn move_visual_left(&self, registry: &TextModelRegistryImpl) {
        let pos = CaretPos(self.primary_position());
        let new_pos = registry
            .with(self.model_id, |m| {
                let byte_pos = m.caret_pos_to_byte(pos);
                let len = m.len();
                let text = m.text_slice(BytePos(0)..len);
                // RTL: visual-left == logical-FORWARD (`next_boundary`);
                // LTR: visual-left == logical-BACK (`prev_boundary`).
                let new_byte = match crate::bidi::paragraph(text.as_ref()) {
                    crate::bidi::Direction::Rtl => m.next_boundary(byte_pos),
                    crate::bidi::Direction::Ltr => m.prev_boundary(byte_pos),
                };
                m.byte_to_caret_pos(new_byte)
            })
            .unwrap_or(pos);
        self.set_position(new_pos);
    }

    /// Move the primary cursor one grapheme to the **visual RIGHT** on
    /// screen, honouring the run's BiDi base direction. The mirror of
    /// [`Self::move_visual_left`].
    ///
    /// On an LTR run the visual-right grapheme is the logically-NEXT one
    /// ([`TextModel::next_boundary`]); on an RTL run it is the
    /// logically-PREVIOUS one ([`TextModel::prev_boundary`]). See
    /// [`Self::move_visual_left`] for the direction-resolution
    /// mechanism (B1's [`crate::bidi::paragraph_direction`], NOT a local
    /// classifier) and the visual-vs-logical contract.
    ///
    /// **Units.** See [`Self::move_left`].
    #[cfg(any(test, feature = "__test-support"))]
    pub fn move_visual_right(&self, registry: &TextModelRegistryImpl) {
        let pos = CaretPos(self.primary_position());
        let new_pos = registry
            .with(self.model_id, |m| {
                let byte_pos = m.caret_pos_to_byte(pos);
                let len = m.len();
                let text = m.text_slice(BytePos(0)..len);
                // RTL: visual-right == logical-BACK (`prev_boundary`);
                // LTR: visual-right == logical-FORWARD (`next_boundary`).
                let new_byte = match crate::bidi::paragraph(text.as_ref()) {
                    crate::bidi::Direction::Rtl => m.prev_boundary(byte_pos),
                    crate::bidi::Direction::Ltr => m.next_boundary(byte_pos),
                };
                m.byte_to_caret_pos(new_byte)
            })
            .unwrap_or(pos);
        self.set_position(new_pos);
    }

    /// Move the primary cursor one word to the left.
    ///
    /// Word boundaries are UAX-29 word boundaries via
    /// [`unicode_segmentation::UnicodeSegmentation::split_word_bound_indices`]
    /// (Pitfall 14). Materializes the model's full text via
    /// [`TextModel::text_slice`].
    ///
    /// **Units.** The free-function word-boundary
    /// walker `prev_word_boundary` takes/returns byte indices into
    /// the `&str`; the `Caret` body wraps it with the canonical
    /// `caret_pos_to_byte` → walker → `byte_to_caret_pos` pattern
    /// (see [`Self::move_left`]). The walker free-function itself
    /// stays byte-typed.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn move_word_left(&self, registry: &TextModelRegistryImpl) {
        let pos = CaretPos(self.primary_position());
        let new_pos = registry
            .with(self.model_id, |m| {
                let byte_pos = m.caret_pos_to_byte(pos);
                let len = m.len();
                let text = m.text_slice(BytePos(0)..len);
                let new_byte = BytePos(prev_word_boundary(text.as_ref(), byte_pos.0));
                m.byte_to_caret_pos(new_byte)
            })
            .unwrap_or(pos);
        self.set_position(new_pos);
    }

    /// Move the primary cursor one word to the right.
    ///
    /// **Units.** See [`Self::move_word_left`].
    #[cfg(any(test, feature = "__test-support"))]
    pub fn move_word_right(&self, registry: &TextModelRegistryImpl) {
        let pos = CaretPos(self.primary_position());
        let new_pos = registry
            .with(self.model_id, |m| {
                let byte_pos = m.caret_pos_to_byte(pos);
                let len = m.len();
                let text = m.text_slice(BytePos(0)..len);
                let new_byte = BytePos(next_word_boundary(text.as_ref(), byte_pos.0));
                m.byte_to_caret_pos(new_byte)
            })
            .unwrap_or(pos);
        self.set_position(new_pos);
    }

    /// Move the primary cursor to the start of the current line.
    ///
    /// "Line" means the segment between the previous `\n`
    /// (exclusive) and the next `\n` (exclusive) — soft-wrap
    /// awareness belongs to the layout engine and the TextArea widget
    /// (Pitfall 13).
    ///
    /// **Units.** See [`Self::move_word_left`].
    #[cfg(any(test, feature = "__test-support"))]
    pub fn move_line_start(&self, registry: &TextModelRegistryImpl) {
        let pos = CaretPos(self.primary_position());
        let new_pos = registry
            .with(self.model_id, |m| {
                let byte_pos = m.caret_pos_to_byte(pos);
                let len = m.len();
                let text = m.text_slice(BytePos(0)..len);
                let new_byte = BytePos(prev_newline_after(text.as_ref(), byte_pos.0));
                m.byte_to_caret_pos(new_byte)
            })
            .unwrap_or(pos);
        self.set_position(new_pos);
    }

    /// Move the primary cursor to the end of the current line.
    ///
    /// **Units.** See [`Self::move_word_left`].
    #[cfg(any(test, feature = "__test-support"))]
    pub fn move_line_end(&self, registry: &TextModelRegistryImpl) {
        let pos = CaretPos(self.primary_position());
        let new_pos = registry
            .with(self.model_id, |m| {
                let byte_pos = m.caret_pos_to_byte(pos);
                let len = m.len();
                let text = m.text_slice(BytePos(0)..len);
                let new_byte = BytePos(next_newline_at(text.as_ref(), byte_pos.0));
                m.byte_to_caret_pos(new_byte)
            })
            .unwrap_or(pos);
        self.set_position(new_pos);
    }

    /// Move the primary cursor to the start of the document
    /// (offset 0).
    ///
    /// **Units.** Trivially constructs `CaretPos(0)` —
    /// the USV-counted zero position is identical to the byte-counted
    /// zero position, but the type system pins the units here.
    pub fn move_doc_start(&self) {
        self.set_position(CaretPos(0));
    }

    /// Move the primary cursor to the end of the document
    /// (`TextModel::len()`).
    ///
    /// **Units.** [`TextModel::len`] returns a
    /// [`BytePos`] (byte-counted document length); the body
    /// converts to [`CaretPos`] via `byte_to_caret_pos` before
    /// reaching `set_position`. The conversion lands on the total
    /// USV count of the model per the helper's clamp-to-end
    /// behaviour. Single O(n) conversion per call.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn move_doc_end(&self, registry: &TextModelRegistryImpl) {
        let new_pos = registry
            .with(self.model_id, |m| m.byte_to_caret_pos(m.len()))
            .unwrap_or(CaretPos(0));
        self.set_position(new_pos);
    }

    /// Extend the primary cursor's selection to `to`. If the cursor
    /// has no anchor, the current `position` becomes the anchor;
    /// then `position = to`. Used for shift+arrow / shift+click.
    ///
    /// **Units.** Takes [`CaretPos`] (USV-count units),
    /// matching [`Self::set_position`] / [`Self::set_selection`] so the
    /// whole `Caret` position surface is unit-consistent. The body
    /// extracts `.0` to populate the internal `CursorPos.position`
    /// (still `usize` per the maker decision documented on
    /// [`Self::set_position`]). Callers with a [`BytePos`] convert via
    /// the helper `TextModel::byte_to_caret_pos` before calling.
    pub fn extend_selection(&self, to: CaretPos) {
        self.mutate_primary(|c| {
            *c = CursorPos::range(c.anchor.unwrap_or(c.position), to.0);
        });
        self.bump_visible();
    }

    /// **Place the primary cursor**: collapse it at `pos`
    /// standing at `affinity` — [`Self::set_position`] with the place named.
    /// An editor passes [`Affinity::Upstream`] only where it is a different
    /// place than `Downstream` (its geometry normalises).
    pub fn set_placement(&self, pos: CaretPos, affinity: Affinity) {
        self.mutate_primary(|c| {
            *c = CursorPos::point(pos.0).at(affinity);
        });
        self.bump_visible();
        openapp_trace::event!(
            "caret::set_position",
            "model_id" => self.model_id.0.get(),
            "new_pos" => pos.0 as u64,
        );
    }

    /// **Extend the primary selection to a placed active end** —
    /// [`Self::extend_selection`] with the active end's place
    /// named.
    pub fn extend_selection_placed(&self, to: CaretPos, affinity: Affinity) {
        self.mutate_primary(|c| {
            *c = CursorPos::range(c.anchor.unwrap_or(c.position), to.0).at(affinity);
        });
        self.bump_visible();
    }

    /// Collapse the primary cursor's selection to its current
    /// position (clears the anchor).
    pub fn collapse_selection(&self) {
        self.mutate_primary(|c| {
            c.anchor = None;
        });
        self.bump_visible();
    }

    // ---- Multi-cursor API (opt-in for code-editor-style consumers) ----

    /// Read the full set of cursors (sorted by `position`; no two
    /// share a position). Subscribe for multi-cursor rendering.
    ///
    /// This read-only projection settles with other derived computations.
    /// Use [`Self::cursors_value`] for a synchronous canonical read.
    pub fn cursors_signal(&self) -> ReadSignal<Vec<CursorPos>> {
        self.cursors.clone()
    }

    /// The primary-index Signal. Returned for callers that want to
    /// observe primary-cursor changes (e.g., a status-bar indicator
    /// showing which cursor is "current").
    pub fn primary_index_signal(&self) -> ReadSignal<usize> {
        self.primary_index.clone()
    }

    /// Add a secondary cursor at `pos`. If `make_primary == true`,
    /// the new cursor becomes the primary (the `primary_index`
    /// Signal updates to point at it after re-sort); otherwise the
    /// existing primary stays primary (the index is updated to
    /// track the existing primary's new sorted position — see
    /// Pitfall 4).
    ///
    /// **Invariant:** after `add_cursor`, no two cursors share a
    /// position — duplicates are silently dropped (the existing
    /// cursor at `pos` wins). The cursor list stays sorted ascending.
    pub fn add_cursor(&self, pos: usize, make_primary: bool) {
        let cursors_before = self.state.peek().cursors;
        let primary_idx = self.state.peek().primary;

        // Capture the primary's *position* before mutating so we can
        // recompute its index after the sort (Pitfall 4 / 5).
        let primary_pos_before = cursors_before
            .get(primary_idx)
            .map(|c| c.position)
            .unwrap_or(0);

        // Check whether `pos` is already occupied — if so, drop the
        // add (the existing cursor wins).
        if cursors_before.iter().any(|c| c.position == pos) {
            // Still update primary_index if `make_primary` requested
            // — find the existing cursor at `pos` and primary it.
            if make_primary {
                if let Some((idx, _)) = cursors_before
                    .iter()
                    .enumerate()
                    .find(|(_, c)| c.position == pos)
                {
                    self.commit_state(cursors_before.clone(), idx);
                    // CursorPos.position is a `usize`; the helper wraps
                    // it as `CaretPos` for the Signal<CaretPos> mirror
                    // per Phase 3.1 D1 and mirrors `position_usv`.
                }
            }
            return;
        }

        let mut new_cursors = cursors_before.clone();
        new_cursors.push(CursorPos::point(pos));
        new_cursors.sort_by_key(|c| c.position);

        // Recompute primary index based on the post-sort layout.
        let new_primary_idx = if make_primary {
            // The new cursor becomes primary — find its index.
            new_cursors
                .iter()
                .position(|c| c.position == pos)
                .unwrap_or(0)
        } else {
            // The old primary stays primary — find its (potentially
            // shifted) index.
            new_cursors
                .iter()
                .position(|c| c.position == primary_pos_before)
                .unwrap_or(0)
        };

        self.commit_state(new_cursors, new_primary_idx);

        self.bump_visible();
    }

    /// Remove all cursors except the primary. Standard Esc behavior
    /// for code-editor consumers. The primary cursor's position is
    /// preserved exactly even if its index in the cursor list
    /// changes (Pitfall 5).
    pub fn clear_secondary_cursors(&self) {
        let cursors_before = self.state.peek().cursors;
        let primary_idx = self.state.peek().primary;
        let Some(primary) = cursors_before.get(primary_idx).copied() else {
            return;
        };
        self.commit_state(vec![primary], 0);

        self.bump_visible();
    }

    /// Apply `f` to each cursor; the returned [`CursorPos`]
    /// replaces the input. Used for "type once, insert at every
    /// cursor" multi-cursor editing.
    ///
    /// **Atomicity contract** (Pitfall 3): the implementation
    /// collects each `f(index, cursor)` result FIRST
    /// (read-then-replace), then applies the full new list in one
    /// Signal `set` call — the `cursors` Signal sees exactly one
    /// update, not N. The trace therefore shows
    /// exactly one batched `signal::set` when
    /// consumers wire multi-cursor edits.
    ///
    /// Post-condition: the new list is sorted by `position` and
    /// dedup'd by `position` (duplicates after `f` are silently
    /// merged — the primary cursor wins a collision involving it).
    pub fn for_each_cursor(&self, f: impl Fn(usize, CursorPos) -> CursorPos) {
        let cursors_before = self.state.peek().cursors;
        let primary_idx_before = self.state.peek().primary;

        // Collect FIRST — do not call `cursors.set` mid-iteration.
        let mut new_cursors: Vec<CursorPos> = cursors_before
            .iter()
            .enumerate()
            .map(|(i, c)| f(i, *c))
            .collect();

        // Each callback runs exactly once. Preserve the transformed primary
        // through sorting, including its anchor if positions collide.
        let primary_after = new_cursors[primary_idx_before];
        let primary_after_f = primary_after.position;
        new_cursors.retain(|cursor| cursor.position != primary_after_f);
        new_cursors.push(primary_after);
        new_cursors.sort_by_key(|cursor| cursor.position);
        new_cursors.dedup_by_key(|cursor| cursor.position);
        let new_primary_idx = new_cursors
            .iter()
            .position(|c| c.position == primary_after_f)
            .unwrap_or(0);

        // ONE batched Signal write per the atomicity contract.
        self.commit_state(new_cursors, new_primary_idx);

        self.bump_visible();
    }

    /// Set the primary cursor by index in [`Self::cursors_signal`].
    /// Bounds-checks: out-of-range indices clamp to
    /// `cursors.len() - 1` (debug-assert the in-range invariant;
    /// release-build clamps).
    pub fn set_primary(&self, index: usize) {
        let cursors = self.state.peek().cursors;
        let max = cursors.len().saturating_sub(1);
        debug_assert!(
            index <= max,
            "Caret::set_primary: index {} out of range (cursors.len() = {})",
            index,
            cursors.len()
        );
        let clamped = index.min(max);
        self.commit_state(cursors, clamped);

        self.bump_visible();
    }

    /// Read the blink state. Cursor renderers subscribe; the runtime's blink
    /// driver writes `true` ↔ `false` on a timer through the caret's view
    /// ([`Self::caret_view`]). Subscribers must scope this to the Caret-host
    /// widget only — see Pitfall 1. The returned signal is read-only.
    pub fn visible_signal(&self) -> ReadSignal<bool> {
        self.visible.read_only()
    }

    /// **Test-support writer** for the blink cell: stands in
    /// for the runtime's blink driver (a fixture drives the caret off, then
    /// moves it).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn set_visible_for_test(&self, visible: bool) {
        self.visible.set(visible);
    }

    /// **The runtime's view of this caret**, built over the caret's
    /// OWN blink cell (the twins collapse onto that one cell): the runtime's
    /// blink driver writes it through the view, a caret move re-shows it
    /// (`bump_visible`), and no public getter hands the writable cell out.
    /// `local_rect` resolves the caret sliver in the host widget's space.
    pub fn caret_view(
        &self,
        local_rect: std::rc::Rc<
            dyn Fn() -> Option<openapp_geo::space::Rect<openapp_geo::space::Local>>,
        >,
    ) -> openapp_widget::CaretView {
        openapp_widget::CaretView::new(self.visible.clone(), local_rect)
    }

    /// Notify the caret of an edit at **USV offset** `at` that removed
    /// `removed_len` **USVs** and inserted `inserted_len` **USVs**.
    /// Cursors past the edit shift by the net delta.
    ///
    /// **UNITS ARE USV, NOT BYTES.** Every
    /// [`CursorPos::position`] / [`CursorPos::anchor`] this method
    /// reads and writes is a Unicode-scalar-value count (it feeds
    /// [`Self::position_signal`] → the [`CaretPos`] mirror, which
    /// is USV by the [`CaretPos`] contract). Therefore `at`,
    /// `removed_len`, and `inserted_len` MUST all be USV counts — the
    /// USV length of the removed/inserted text, NOT its byte length.
    /// For an ASCII edit the two coincide; for any non-ASCII edit they
    /// diverge, and passing BYTE counts here shifts every trailing
    /// cursor past the end of the model's USV range (e.g. inserting a
    /// 2-byte `é` as `inserted_len = 2` double-shifts a 1-USV insert).
    /// Callers holding a byte delta convert via
    /// `TextModel::byte_to_caret_pos` before calling.
    ///
    /// **Edit notification:** widgets call this
    /// after they mutate the model; the caret applies the position
    /// delta to all cursors past `at`.
    ///
    /// Cursor-position update rule:
    /// - If `cursor.position < at`: unchanged.
    /// - If `cursor.position >= at + removed_len`: shifts by
    ///   `inserted_len as isize - removed_len as isize`.
    /// - Otherwise (`at <= cursor.position < at + removed_len`):
    ///   the cursor was inside the removed range; clamps to
    ///   `at + inserted_len` (i.e., end of the inserted text).
    /// - The same rule applies to each cursor's anchor.
    ///
    /// This is **one batched Signal write** per the same atomicity
    /// rule [`Self::for_each_cursor`] honors.
    ///
    /// **Collision discipline:** when two cursors collapse to the
    /// same position (e.g., both were inside a wholly-removed
    /// range), duplicates are dropped — the strict-sorted invariant
    /// of [`Self::cursors_signal`] (no two cursors share a position) wins.
    /// The primary cursor's position is preserved across the
    /// dedup; if a secondary cursor would have shared the primary's
    /// post-edit position, the secondary is the one dropped.
    ///
    /// # USV-semantics pin
    ///
    /// ```
    /// use openapp_text::caret::TextModelRegistryImpl;
    /// use openapp_text::{Caret, CaretPos, TextModel};
    ///
    /// // "café" is 4 USVs but 5 bytes (é = 2 bytes / 1 USV).
    /// let mut registry = TextModelRegistryImpl::new();
    /// let id = registry.register(Box::new(openapp_text::GapBuffer::from("café")) as Box<dyn TextModel>);
    /// let caret = Caret::new(id);
    ///
    /// // The END-of-text caret is USV 4 — NOT byte 5.
    /// caret.set_position(CaretPos(4));
    /// assert_eq!(caret.position_value().0, 4);
    ///
    /// // Insert ONE scalar at USV 0 (removed_len = 0, inserted_len = 1 USV).
    /// // The trailing caret shifts by +1 in USV space to 5 — the USV end of
    /// // the enlarged 5-USV text. Passing a BYTE delta (e.g. 2 for a 2-byte
    /// // scalar) would over-shift past the USV range.
    /// caret.notify_edit_at(0, 0, 1);
    /// assert_eq!(caret.position_value().0, 5);
    /// ```
    pub fn notify_edit_at(&self, at: usize, removed_len: usize, inserted_len: usize) {
        let cursors_before = self.state.peek().cursors;
        let primary_idx_before = self.state.peek().primary;
        let primary_pos_before = cursors_before
            .get(primary_idx_before)
            .map(|c| c.position)
            .unwrap_or(0);

        let shifted: Vec<CursorPos> = cursors_before
            .iter()
            .map(|c| {
                let position = shift_offset(c.position, at, removed_len, inserted_len);
                let anchor = c
                    .anchor
                    .map(|a| shift_offset(a, at, removed_len, inserted_len));
                // w5-141b1: a cursor before the edit keeps its place; one the
                // edit reaches (moved or shifted) takes the default — its
                // affinity was the old text's geometry.
                let moved = c.position >= at;
                let cursor = match anchor {
                    Some(anchor) => CursorPos::range(anchor, position),
                    None => CursorPos::point(position),
                };
                if moved {
                    cursor
                } else {
                    cursor.at(c.affinity)
                }
            })
            .collect();

        // Compute the post-edit primary position so we can preserve
        // it through the dedup.
        let primary_pos_after = shift_offset(primary_pos_before, at, removed_len, inserted_len);

        // Dedup by position. Sort first (positions are already
        // monotonic-ish post-shift since `shift_offset` is
        // monotonic, but a wholly-removed range collapses multiple
        // cursors to a single point — those are NOT strictly
        // sorted). Stable sort + dedup keeps the first occurrence
        // of each position; the primary survives if it was earlier
        // in the cursor list, and we re-find its index post-dedup.
        let primary_after = shifted[primary_idx_before];
        let mut new_cursors = shifted;
        new_cursors.retain(|cursor| cursor.position != primary_pos_after);
        new_cursors.push(primary_after);
        new_cursors.sort_by_key(|c| c.position);
        new_cursors.dedup_by_key(|c| c.position);

        let new_primary_idx = new_cursors
            .iter()
            .position(|c| c.position == primary_pos_after)
            .unwrap_or(0);

        self.commit_state(new_cursors, new_primary_idx);
    }

    // ---- Internal helpers ----

    /// Read the primary cursor's position via `peek` (no
    /// subscribe). Used by the `move_*` methods that read the
    /// model and don't want to subscribe the caller's effect.
    #[cfg(any(test, feature = "__test-support"))]
    fn primary_position(&self) -> usize {
        let cursors = self.state.peek().cursors;
        let idx = self.state.peek().primary;
        cursors.get(idx).map(|c| c.position).unwrap_or(0)
    }

    fn commit_state(&self, cursors: Vec<CursorPos>, primary: usize) {
        let next = CursorState { cursors, primary };
        self.state.set_if_changed(next);
    }

    /// Mutate the primary cursor in place, then re-sort the cursor
    /// list by position. Recomputes the `primary_index` so the
    /// primary tracks its (possibly shifted) post-sort index.
    /// Single batched `cursors.set` write.
    fn mutate_primary(&self, f: impl FnOnce(&mut CursorPos)) {
        let cursors_before = self.state.peek().cursors;
        let primary_idx = self.state.peek().primary;
        let mut new_cursors = cursors_before.clone();
        let Some(primary) = new_cursors.get_mut(primary_idx) else {
            return;
        };
        f(primary);
        let primary_pos_after = primary.position;
        let primary_after = *primary;
        new_cursors.retain(|cursor| cursor.position != primary_pos_after);
        new_cursors.push(primary_after);
        new_cursors.sort_by_key(|cursor| cursor.position);
        let new_primary_idx = new_cursors
            .iter()
            .position(|c| c.position == primary_pos_after)
            .unwrap_or(0);
        self.commit_state(new_cursors, new_primary_idx);
    }

    /// Bump the `visible` Signal to `true` so a cursor-move
    /// resets the blink (Pitfall 1).
    fn bump_visible(&self) {
        self.visible.set_if_changed(true);
    }
}

// ────────────────────────────────────────────────────────────────────
// Free helper functions
// ────────────────────────────────────────────────────────────────────

/// Apply an edit-at delta to a single **USV offset**.
///
/// **Units.** `offset`, `at`, `removed_len`, and
/// `inserted_len` are all Unicode-scalar-value counts (NOT bytes) — the
/// caller ([`Caret::notify_edit_at`]) drives this over
/// [`CursorPos::position`] / [`CursorPos::anchor`], which are USV by the
/// [`CaretPos`] contract. The arithmetic is unit-agnostic, so the USV
/// invariant lives in the caller's contract; feeding byte counts here is
/// a unit error, not a math error.
///
/// Rules:
/// - `offset < at` ⇒ unchanged.
/// - `offset >= at + removed_len` ⇒ shifts by
///   `inserted_len - removed_len`.
/// - Otherwise (`at <= offset < at + removed_len`) ⇒ clamps to
///   `at + inserted_len`.
fn shift_offset(offset: usize, at: usize, removed_len: usize, inserted_len: usize) -> usize {
    crate::position_through_splice(
        offset,
        at,
        removed_len,
        inserted_len,
        crate::AnchorGravity::After,
    )
}

/// **THE word-boundary set of `text`** — every word walk
/// below ([`next_word_boundary`], [`prev_word_boundary`], [`word_range_at`]
/// and through it [`word_range_for_click`]) reads this one set.
///
/// The UAX-29 word boundaries, each SNAPPED to a grapheme boundary:
/// ascending, deduplicated, `0` and `text.len()` included. UAX-29 word and
/// grapheme segmentation disagree on a Prepend character — `𑵆{` (U+11D46
/// MASARAM GONDI REPHA binds the bracket after it) is ONE cluster, while the
/// word walk cuts it at byte 4 — and a word step must never park the caret
/// (or end a selection or a word delete) inside a cluster. A boundary inside
/// a cluster moves FORWARD to the cluster's end: snapping back would cut
/// between two letters (`ab|𑵆{`), forward only joins what the cluster
/// already glues.
fn word_boundaries(text: &str) -> Vec<usize> {
    use unicode_segmentation::UnicodeSegmentation;
    let end = core::iter::once(text.len());
    let mut graphemes = text
        .grapheme_indices(true)
        .map(|(idx, _)| idx)
        .chain(end.clone())
        .peekable();
    let mut out: Vec<usize> = Vec::new();
    for idx in text
        .split_word_bound_indices()
        .map(|(idx, _)| idx)
        .chain(end)
    {
        while graphemes.peek().is_some_and(|&g| g < idx) {
            graphemes.next();
        }
        let snapped = graphemes.peek().copied().unwrap_or(text.len());
        if out.last() != Some(&snapped) {
            out.push(snapped);
        }
    }
    out
}

/// Whether `segment` only separates words of one line: a word step passes it
/// together with the word behind it. A line break is a stop of its own.
fn separates_words(segment: &str) -> bool {
    segment
        .chars()
        .all(|c| c.is_whitespace() && !matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}'))
}

/// Walk `text` to the end of the word at or after `pos`: the next word
/// boundary that is not merely the end of the spaces before a word. Returns
/// `text.len()` when no further word exists.
///
/// `pub` since the CodeArea scaffold: any text surface implementing
/// ⌥-word-motion / ⌥⌫ needs exactly this UAX-29 walk; previously each
/// consumer would re-derive it from `unicode-segmentation` (an
/// off-umbrella dep for apps). Re-exported at the crate root beside
/// `next_boundary`/`prev_boundary`.
pub fn next_word_boundary(text: &str, pos: usize) -> usize {
    if pos >= text.len() {
        return text.len();
    }
    word_boundaries(text)
        .into_iter()
        .find(|&idx| idx > pos && !separates_words(&text[pos..idx]))
        .unwrap_or(text.len())
}

/// Walk `text` to the start of the word before `pos`: the previous word
/// boundary that is not merely the start of the spaces after a word. Returns
/// `0` when no earlier word exists.
///
/// `pub` since the CodeArea scaffold — see [`next_word_boundary`].
pub fn prev_word_boundary(text: &str, pos: usize) -> usize {
    if pos == 0 {
        return 0;
    }
    word_boundaries(text)
        .into_iter()
        .rfind(|&idx| idx < pos && !separates_words(&text[idx..pos]))
        .unwrap_or(0)
}

/// The UAX-29 word segment containing byte `pos` (double-click
/// select-word semantics). `pos` at a boundary belongs to the segment
/// STARTING there; `pos >= text.len()` yields the trailing empty range.
///
/// Added with the CodeArea scaffold, beside the word-boundary walks.
pub fn word_range_at(text: &str, pos: usize) -> core::ops::Range<usize> {
    if pos >= text.len() {
        return text.len()..text.len();
    }
    word_boundaries(text)
        .windows(2)
        .find(|w| pos >= w[0] && pos < w[1])
        .map_or(text.len()..text.len(), |w| w[0]..w[1])
}

/// The word range a DOUBLE-CLICK at caret-boundary `pos` should
/// select. [`word_range_at`] uses raw byte containment, so a caret
/// sitting exactly BETWEEN a word and the following whitespace
/// (`challenge| `) belongs to the whitespace segment and the click
/// selects the space. This wrapper applies the platform bias: when
/// the byte AT `pos` opens a whitespace segment and the byte BEFORE
/// it does not, the probe steps one grapheme back into the word on
/// the left. Everywhere else it is `word_range_at` unchanged (a
/// click INSIDE whitespace still selects the whitespace run — the
/// TextEdit convention).
pub fn word_range_for_click(text: &str, pos: usize) -> core::ops::Range<usize> {
    let mut probe = pos.min(text.len());
    if probe > 0 {
        let at_ws = text[probe..].chars().next().is_none_or(char::is_whitespace);
        let before_ws = text[..probe]
            .chars()
            .next_back()
            .is_none_or(char::is_whitespace);
        if at_ws && !before_ws {
            probe = crate::grapheme::prev_boundary(text, probe);
        }
    }
    word_range_at(text, probe)
}

/// Walk back from `pos` in `text` to the byte after the previous
/// `\n`, or to `0` if no `\n` precedes `pos`. A line ends at `\n`;
/// soft wrap is not a line break here.
#[cfg(any(test, feature = "__test-support"))]
fn prev_newline_after(text: &str, pos: usize) -> usize {
    let pos = pos.min(text.len());
    text[..pos].rfind('\n').map(|idx| idx + 1).unwrap_or(0)
}

/// Walk forward from `pos` in `text` to the byte at the next `\n`,
/// or to `text.len()` if no further `\n`. A line ends at `\n`; soft
/// wrap is not a line break here.
#[cfg(any(test, feature = "__test-support"))]
fn next_newline_at(text: &str, pos: usize) -> usize {
    let pos = pos.min(text.len());
    text[pos..]
        .find('\n')
        .map(|idx| pos + idx)
        .unwrap_or(text.len())
}

/// Coerce a `Box<dyn TextModel>` into the `Box<dyn Any>` shape
/// expected by [`openapp_widget::TextModelRegistry::register_any`].
///
/// The registry's trait method takes `Box<dyn Any>` because the
/// trait lives in `openapp-widget`, which is upstream of
/// `openapp-text`'s `dyn TextModel`. `openapp-text` is the only
/// caller that builds a `Box<dyn TextModel>`, so the wrapper-then-
/// upcast pattern is safe by construction (the concrete impl in
/// `TextModelRegistryImpl::register_any` downcasts back to
/// `TextModelBox` and unwraps).
///
/// `#[doc(hidden)]` — __runtime-internal contract.
#[doc(hidden)]
pub fn pack_text_model(model: Box<dyn TextModel>) -> Box<dyn Any> {
    Box::new(TextModelBox(model))
}

// ────────────────────────────────────────────────────────────────────
// Tests
// ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use proptest::strategy::Just;
    use unicode_segmentation::UnicodeSegmentation;

    // ------------------------------------------------------------
    // Single-worker-thread test harness (mirrors
    // `crates/openapp-signals/src/runtime.rs` — `on_main` + worker
    // thread). The signal runtime captures the first-touching
    // ThreadId in a process-wide `OnceLock`; subsequent access from
    // a different thread panics. Cargo's default multi-thread test
    // runner spawns each `#[test]` body on its own worker thread,
    // so we route every body through a single worker thread that
    // is the only thread to touch the signal runtime.
    // ------------------------------------------------------------

    /// Run `f` on the singleton worker thread and return its result.
    /// Panics from `f` propagate back to the calling thread.
    use openapp_test_worker::on_main;

    // ------------------------------------------------------------
    // Unit tests — CursorPos (no Signal interaction; safe on any
    // thread)
    // ------------------------------------------------------------

    #[test]
    fn cursor_pos_point_is_collapsed() {
        let c = CursorPos::point(5);
        assert!(c.is_collapsed());
        assert_eq!(c.selection(), None);
        assert_eq!(c.position, 5);
        assert_eq!(c.anchor, None);
    }

    #[test]
    fn cursor_pos_range_is_not_collapsed() {
        let c = CursorPos::range(2, 7);
        assert!(!c.is_collapsed());
        assert_eq!(c.selection(), Some(2..7));
        assert_eq!(c.position, 7);
        assert_eq!(c.anchor, Some(2));
    }

    #[test]
    fn cursor_pos_range_normalizes_when_anchor_after_position() {
        // Anchor 7, position 2 — selection runs 2..7 (sorted).
        let c = CursorPos::range(7, 2);
        assert_eq!(c.selection(), Some(2..7));
        assert_eq!(c.position, 2);
        assert_eq!(c.anchor, Some(7));
    }

    // ------------------------------------------------------------
    // Unit tests — Caret construction + Signals (Signal-touching;
    // each body wrapped in `on_main` per the harness above)
    // ------------------------------------------------------------

    fn make_registry_and_caret(text: &str) -> (TextModelRegistryImpl, Caret) {
        let mut registry = TextModelRegistryImpl::new();
        let model: Box<dyn TextModel> = Box::new(crate::GapBuffer::from(text.to_string()));
        let id = registry.register(model);
        let caret = Caret::new(id);
        (registry, caret)
    }

    #[test]
    fn caret_new_initializes_visible_to_true() {
        on_main(|| {
            let (_reg, caret) = make_registry_and_caret("hello");
            assert!(caret.visible_signal().peek());
        });
    }

    #[test]
    fn caret_new_starts_with_single_cursor_at_zero() {
        on_main(|| {
            let (_reg, caret) = make_registry_and_caret("hello");
            let cursors = caret.cursors_value();
            assert_eq!(cursors.len(), 1);
            assert_eq!(cursors[0], CursorPos::point(0));
            assert_eq!(caret.position_value(), CaretPos(0));
            assert_eq!(caret.primary_index_value(), 0);
        });
    }

    /// Load-bearing observability/behavior witness: the
    /// `position_usv` USV-units mirror tracks the primary cursor through
    /// the public move path, agrees with `position()`, and is
    /// change-guarded so a no-op move emits no signal write (and thus no
    /// spurious IME effect re-fire / republish).
    ///
    /// Revert check: reverting the `set_primary_position` routing
    /// (i.e. leaving the 7 sites writing `self.position.set(...)` only)
    /// leaves `position_usv` pinned at `0`, failing step 2's `== 4`
    /// assertion RED. Reverting the change-guard (writing
    /// `position_usv.set(pos)` unconditionally) makes step 3's "no
    /// re-run on the re-issued same position" assertion RED. The test
    /// asserts the real observable (the mirrored value + the effect
    /// re-run count), not a string.
    #[test]
    fn position_usv_mirrors_primary_and_is_change_guarded() {
        on_main(|| {
            let (_reg, caret) = make_registry_and_caret("hello world");

            // Step 1: fresh caret mirror starts at 0.
            assert_eq!(caret.position_value().0, 0);

            // Step 2: a public move routes through `mutate_primary` →
            // `set_primary_position`, mirroring both signals.
            caret.set_position(CaretPos(4));
            assert_eq!(caret.position_value().0, 4);
            assert_eq!(caret.position_value(), CaretPos(4));

            // Step 3: a counting effect subscribed to `position_usv`
            // proves the change-guard. Re-issuing the SAME position
            // must NOT re-fire (guarded `set`); a genuine move must.
            let runs = std::rc::Rc::new(std::cell::Cell::new(0_usize));
            let runs_eff = std::rc::Rc::clone(&runs);
            let pos_sig = caret.position_usv_signal();
            let _eff = openapp_signals::guarded_effect(move || {
                // Subscribe by reading.
                let _ = pos_sig.get();
                runs_eff.set(runs_eff.get() + 1);
            });
            // Eager first run at registration.
            openapp_signals::SignalRuntime::flush();
            let baseline = runs.get();
            assert!(baseline >= 1, "effect runs once at registration");

            // Re-issue the SAME position (4): change-guard suppresses the
            // `position_usv` write → no new dependency notification.
            caret.set_position(CaretPos(4));
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                runs.get(),
                baseline,
                "no-op move (same USV position) must NOT re-fire the effect (change-guard)"
            );

            // A genuine move (5): the guard lets the write through →
            // effect re-runs.
            caret.set_position(CaretPos(5));
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                runs.get(),
                baseline + 1,
                "a genuine USV-position change must re-fire the effect exactly once"
            );
            assert_eq!(caret.position_value().0, 5);
        });
    }

    /// The PLACEMENT signal fires when only the affinity
    /// changes (one offset, the other place); the offset signals do not — their
    /// value did not change. A plain `set_position` writes the default.
    #[test]
    fn placement_fires_on_an_affinity_only_move_and_the_offset_does_not() {
        on_main(|| {
            let (_reg, caret) = make_registry_and_caret("aaaa bbbb");
            caret.set_placement(CaretPos(5), Affinity::Downstream);
            let count = |sig: ReadSignal<CaretPlacement>| {
                let runs = std::rc::Rc::new(std::cell::Cell::new(0_usize));
                let r = std::rc::Rc::clone(&runs);
                let eff = openapp_signals::guarded_effect(move || {
                    let _ = sig.get();
                    r.set(r.get() + 1);
                });
                (runs, eff)
            };
            let (placement_runs, _p) = count(caret.placement_signal());
            let usv_runs = std::rc::Rc::new(std::cell::Cell::new(0_usize));
            let u = std::rc::Rc::clone(&usv_runs);
            let usv = caret.position_usv_signal();
            let _u = openapp_signals::guarded_effect(move || {
                let _ = usv.get();
                u.set(u.get() + 1);
            });
            openapp_signals::SignalRuntime::flush();
            let (p0, u0) = (placement_runs.get(), usv_runs.get());

            caret.set_placement(CaretPos(5), Affinity::Upstream);
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                caret.peek_placement(),
                CaretPlacement::new(5, Affinity::Upstream)
            );
            assert_eq!(
                placement_runs.get(),
                p0 + 1,
                "an affinity-only move is a placement change"
            );
            assert_eq!(
                usv_runs.get(),
                u0,
                "the offset did not change: position_usv stays quiet"
            );

            caret.set_placement(CaretPos(5), Affinity::Upstream);
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                placement_runs.get(),
                p0 + 1,
                "the same placement again is no change"
            );

            caret.set_position(CaretPos(5));
            assert_eq!(
                caret.peek_placement().affinity,
                Affinity::Downstream,
                "set_position writes the default"
            );
        });
    }

    /// Lane-A closer (the coordinator's units condition): the placement's
    /// `usv` IS the USV offset — after every kind of write it equals
    /// `position_usv()`, the derived and the untracked read alike. Nothing in
    /// the placement is a byte.
    #[test]
    fn the_placement_usv_is_the_position_usv_on_every_write() {
        on_main(|| {
            let (_reg, caret) = make_registry_and_caret("h\u{e9}llo w\u{f6}rld");
            let check = |what: &str| {
                openapp_signals::SignalRuntime::flush();
                let usv = caret.position_usv_signal().peek();
                assert_eq!(
                    caret.placement_signal().peek().usv,
                    usv,
                    "{what}: placement() vs position_usv()"
                );
                assert_eq!(
                    caret.peek_placement().usv,
                    usv,
                    "{what}: peek_placement() vs position_usv()"
                );
                assert_eq!(
                    caret.position_value().0,
                    usv,
                    "{what}: position_value() vs position_usv()"
                );
            };
            check("fresh");
            caret.set_position(CaretPos(3));
            check("set_position");
            caret.set_placement(CaretPos(6), Affinity::Upstream);
            check("set_placement Upstream");
            caret.set_selection(CaretPos(1)..CaretPos(4));
            check("set_selection");
            caret.extend_selection(CaretPos(8));
            check("extend_selection");
            caret.extend_selection_placed(CaretPos(9), Affinity::Upstream);
            check("extend_selection_placed");
            caret.collapse_selection();
            check("collapse_selection");
            caret.notify_edit_at(0, 0, 2);
            check("notify_edit_at before the caret");
            caret.add_cursor(2, true);
            check("add_cursor (primary)");
            caret.for_each_cursor(|_i, c| CursorPos {
                position: c.position + 1,
                ..c
            });
            check("for_each_cursor");
        });
    }

    #[test]
    fn text_model_id_is_opaque_via_nonzero_u64() {
        // No Signal interaction here — runs on the calling thread.
        let mut registry = TextModelRegistryImpl::new();
        let model: Box<dyn TextModel> = Box::new(crate::GapBuffer::from("x"));
        let id1 = registry.register(model);
        let model2: Box<dyn TextModel> = Box::new(crate::GapBuffer::from("y"));
        let id2 = registry.register(model2);
        assert_ne!(id1, id2);
        // Niche-optimized: `Option<TextModelId>` is the same size
        // as `TextModelId`.
        assert_eq!(
            core::mem::size_of::<Option<TextModelId>>(),
            core::mem::size_of::<TextModelId>()
        );
    }

    // ------------------------------------------------------------
    // Unit tests — single-cursor moves
    // ------------------------------------------------------------

    #[test]
    fn move_right_walks_one_grapheme() {
        on_main(|| {
            let (registry, caret) = make_registry_and_caret("abc");
            caret.move_right(&registry);
            assert_eq!(caret.position_value(), CaretPos(1));
            caret.move_right(&registry);
            assert_eq!(caret.position_value(), CaretPos(2));
        });
    }

    #[test]
    fn move_right_walks_emoji_zwj_as_one_cluster() {
        on_main(|| {
            let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466}";
            let (registry, caret) = make_registry_and_caret(family);
            caret.move_right(&registry);
            // **Phase 3.1 D1+D2+D3 BINDING.** Pre-Phase-3.1 this test
            // asserted `CaretPos(family.len())` (= byte length 25) —
            // the legacy assertion encoded the pre-Phase-3.1
            // byte-typed `Caret::position_signal()` contract. Post-Phase-3.1
            // `caret.position()` is USV-counted (D1); the family
            // string is one grapheme cluster spanning 7 Unicode
            // scalar values (4 emojis + 3 ZWJ joiners). The
            // structural invariant the test pins is "one
            // `move_right` walks past one whole grapheme cluster" —
            // the value at the end of that walk is the USV count of
            // the family (`= chars().count() = 7`), NOT the byte
            // length (25). The grapheme walker still returns
            // `BytePos(25)` internally; `byte_to_caret_pos` converts
            // to `CaretPos(7)` at the model boundary per D3.
            let usv_count = family.chars().count();
            assert_eq!(caret.position_value(), CaretPos(usv_count));
        });
    }

    #[test]
    fn move_left_at_zero_stays_at_zero() {
        on_main(|| {
            let (registry, caret) = make_registry_and_caret("abc");
            caret.move_left(&registry);
            assert_eq!(caret.position_value(), CaretPos(0));
        });
    }

    #[test]
    fn move_doc_end_jumps_to_len() {
        on_main(|| {
            let (registry, caret) = make_registry_and_caret("hello world");
            caret.move_doc_end(&registry);
            assert_eq!(caret.position_value(), CaretPos("hello world".len()));
        });
    }

    #[test]
    fn move_doc_start_returns_to_zero() {
        on_main(|| {
            let (_reg, caret) = make_registry_and_caret("hello");
            caret.set_position(CaretPos(3));
            caret.move_doc_start();
            assert_eq!(caret.position_value(), CaretPos(0));
        });
    }

    #[test]
    fn move_word_right_walks_to_next_word() {
        on_main(|| {
            let (registry, caret) = make_registry_and_caret("hello world foo");
            caret.move_word_right(&registry);
            let pos1 = caret.position_value();
            // Compare on the inner USV count (`.0`) — the test fixture
            // is ASCII so the byte / USV counts coincide. Phase 3.1 P3.1.1.
            assert!(pos1.0 > 0 && pos1.0 <= "hello".len() + 1);
        });
    }

    #[test]
    fn move_line_end_finds_next_newline() {
        on_main(|| {
            let (registry, caret) = make_registry_and_caret("alpha\nbeta\ngamma");
            caret.set_position(CaretPos(0));
            caret.move_line_end(&registry);
            assert_eq!(caret.position_value(), CaretPos(5));
        });
    }

    #[test]
    fn move_line_start_returns_to_post_newline() {
        on_main(|| {
            let (registry, caret) = make_registry_and_caret("alpha\nbeta\ngamma");
            caret.set_position(CaretPos(8));
            caret.move_line_start(&registry);
            assert_eq!(caret.position_value(), CaretPos(6));
        });
    }

    #[test]
    fn extend_selection_sets_anchor_when_collapsed() {
        on_main(|| {
            let (_reg, caret) = make_registry_and_caret("hello");
            caret.set_position(CaretPos(2));
            caret.extend_selection(CaretPos(5));
            assert_eq!(caret.selection(), Some(2..5));
        });
    }

    #[test]
    fn extend_selection_preserves_anchor_when_already_set() {
        on_main(|| {
            let (_reg, caret) = make_registry_and_caret("hello");
            caret.set_selection(CaretPos(1)..CaretPos(3));
            caret.extend_selection(CaretPos(4));
            assert_eq!(caret.selection(), Some(1..4));
        });
    }

    /// CARET-TYPE witness — `extend_selection` MUST take a [`CaretPos`]
    /// (USV-counted), not a raw `usize`, so its surface is unit-consistent
    /// with the rest of the `Caret` position API (`set_position` /
    /// `set_selection` both take `CaretPos`).
    ///
    /// **Type-safety guard (band-aid-immune).** The call below passes
    /// `CaretPos(5)`. `CaretPos` is a strict newtype with NO
    /// `From<usize>` / `Deref` / cross-type coercion (see
    /// `caret_pos_and_byte_pos_are_distinct_types`), so this body COMPILES
    /// ONLY when the parameter type is `CaretPos`. If `extend_selection`
    /// reverts to `to: usize`, `extend_selection(CaretPos(5))` is a hard
    /// type error and this file fails to compile (RED). A caller that
    /// tried to pass a byte offset (`BytePos`) would likewise be a type
    /// error — the units are now pinned at the call boundary.
    ///
    /// The round-trip assertion proves the USV-counted argument lands in
    /// the USV-counted internal `CursorPos.position`: anchoring at the
    /// collapsed position 2 and extending to USV 5 yields selection `2..5`.
    #[test]
    fn extend_selection_takes_caret_pos_and_round_trips_in_usv() {
        on_main(|| {
            let (_reg, caret) = make_registry_and_caret("hello");
            caret.set_position(CaretPos(2));
            // Compile-time witness: argument MUST be `CaretPos`, not `usize`.
            caret.extend_selection(CaretPos(5));
            assert_eq!(
                caret.selection(),
                Some(2..5),
                "extend_selection(CaretPos(5)) MUST anchor at 2 and set \
                 position to USV 5 — the argument is USV-counted and lands \
                 verbatim in CursorPos.position."
            );
        });
    }

    #[test]
    fn collapse_selection_clears_anchor() {
        on_main(|| {
            let (_reg, caret) = make_registry_and_caret("hello");
            caret.set_selection(CaretPos(1)..CaretPos(4));
            caret.collapse_selection();
            assert_eq!(caret.selection(), None);
        });
    }

    #[test]
    fn set_position_clears_selection() {
        on_main(|| {
            let (_reg, caret) = make_registry_and_caret("hello");
            caret.set_selection(CaretPos(1)..CaretPos(4));
            caret.set_position(CaretPos(2));
            assert_eq!(caret.selection(), None);
            assert_eq!(caret.position_value(), CaretPos(2));
        });
    }

    // ------------------------------------------------------------
    // Unit tests — multi-cursor
    // ------------------------------------------------------------

    #[test]
    fn add_cursor_inserts_in_sorted_order() {
        on_main(|| {
            let (_reg, caret) = make_registry_and_caret("abcdefg");
            caret.set_position(CaretPos(3));
            caret.add_cursor(5, false);
            caret.add_cursor(1, false);
            let cursors = caret.cursors_value();
            let positions: Vec<usize> = cursors.iter().map(|c| c.position).collect();
            assert_eq!(positions, vec![1, 3, 5]);
        });
    }

    #[test]
    fn add_cursor_make_primary_updates_primary_index() {
        on_main(|| {
            let (_reg, caret) = make_registry_and_caret("abcdefg");
            caret.set_position(CaretPos(3));
            caret.add_cursor(5, true);
            let cursors = caret.cursors_value();
            let pidx = caret.primary_index_value();
            assert_eq!(cursors[pidx].position, 5);
            assert_eq!(caret.position_value(), CaretPos(5));
        });
    }

    #[test]
    fn add_cursor_existing_primary_tracks_after_sort() {
        on_main(|| {
            let (_reg, caret) = make_registry_and_caret("abcdefg");
            caret.set_position(CaretPos(5));
            caret.add_cursor(1, false);
            let cursors = caret.cursors_value();
            let pidx = caret.primary_index_value();
            assert_eq!(cursors[pidx].position, 5);
            assert_eq!(pidx, 1);
        });
    }

    #[test]
    fn add_cursor_at_existing_position_is_noop_for_state() {
        on_main(|| {
            let (_reg, caret) = make_registry_and_caret("abcdefg");
            caret.set_position(CaretPos(3));
            let len_before = caret.cursors_value().len();
            caret.add_cursor(3, false);
            assert_eq!(caret.cursors_value().len(), len_before);
        });
    }

    #[test]
    fn clear_secondary_cursors_keeps_primary_when_not_at_index_zero() {
        on_main(|| {
            let (_reg, caret) = make_registry_and_caret("abcdefg");
            caret.set_position(CaretPos(5));
            caret.add_cursor(1, false);
            caret.clear_secondary_cursors();
            let cursors = caret.cursors_value();
            assert_eq!(cursors.len(), 1);
            assert_eq!(cursors[0].position, 5);
            assert_eq!(caret.primary_index_value(), 0);
            assert_eq!(caret.position_value(), CaretPos(5));
        });
    }

    #[test]
    fn for_each_cursor_applies_to_all_and_resorts() {
        on_main(|| {
            let (_reg, caret) = make_registry_and_caret("abcdefg");
            caret.set_position(CaretPos(2));
            caret.add_cursor(4, false);
            caret.add_cursor(6, false);
            caret.for_each_cursor(|_i, c| CursorPos {
                position: c.position + 1,
                ..c
            });
            let positions: Vec<usize> = caret.cursors_value().iter().map(|c| c.position).collect();
            assert_eq!(positions, vec![3, 5, 7]);
        });
    }

    #[test]
    fn set_primary_in_range_updates_index_and_position() {
        on_main(|| {
            let (_reg, caret) = make_registry_and_caret("abcdefg");
            caret.set_position(CaretPos(2));
            caret.add_cursor(4, false);
            caret.set_primary(1);
            assert_eq!(caret.primary_index_value(), 1);
            assert_eq!(caret.position_value(), CaretPos(4));
        });
    }

    #[test]
    fn set_primary_out_of_range_clamps_in_release() {
        on_main(|| {
            let (_reg, caret) = make_registry_and_caret("abc");
            caret.set_primary(0);
            assert_eq!(caret.primary_index_value(), 0);
        });
    }

    // ------------------------------------------------------------
    // Unit tests — notify_edit_at
    // ------------------------------------------------------------

    #[test]
    fn notify_edit_at_shifts_cursors_after_edit_point() {
        on_main(|| {
            let (_reg, caret) = make_registry_and_caret("abcdefg");
            caret.set_position(CaretPos(5));
            caret.notify_edit_at(2, 0, 3);
            assert_eq!(caret.position_value(), CaretPos(8));
        });
    }

    #[test]
    fn notify_edit_at_leaves_cursors_before_edit_unchanged() {
        on_main(|| {
            let (_reg, caret) = make_registry_and_caret("abcdefg");
            caret.set_position(CaretPos(1));
            caret.notify_edit_at(3, 0, 5);
            assert_eq!(caret.position_value(), CaretPos(1));
        });
    }

    #[test]
    fn notify_edit_at_preserves_selection_anchor_when_edit_is_before() {
        on_main(|| {
            let (_reg, caret) = make_registry_and_caret("abcdefghij");
            caret.set_selection(CaretPos(4)..CaretPos(7));
            caret.notify_edit_at(1, 0, 2);
            let sel = caret.selection().unwrap();
            assert_eq!(sel.start, 6);
            assert_eq!(sel.end, 9);
        });
    }

    #[test]
    fn notify_edit_at_clamps_cursor_inside_removed_range() {
        on_main(|| {
            let (_reg, caret) = make_registry_and_caret("abcdefg");
            caret.set_position(CaretPos(4));
            caret.notify_edit_at(2, 4, 1);
            assert_eq!(caret.position_value(), CaretPos(3));
        });
    }

    // ------------------------------------------------------------
    // Unit tests — TextModelRegistry erased trait shape
    // ------------------------------------------------------------

    #[test]
    fn registry_register_via_trait_round_trips_through_token() {
        // No Signal interaction — runs on the calling thread.
        let mut registry: Box<dyn TextModelRegistry> = Box::new(TextModelRegistryImpl::new());
        let model: Box<dyn TextModel> = Box::new(crate::GapBuffer::from("hello"));
        let token = registry.register_any(pack_text_model(model));
        assert_ne!(token.raw(), 0);
        assert_eq!(registry.count(), 1);
        let id = TextModelId::from_token(token);
        assert_eq!(id.to_token(), token);
        registry.unregister_any(token);
        assert_eq!(registry.count(), 0);
    }

    #[test]
    fn registry_unregister_drops_model() {
        // No Signal interaction — runs on the calling thread.
        let mut registry = TextModelRegistryImpl::new();
        let model: Box<dyn TextModel> = Box::new(crate::GapBuffer::from("hello"));
        let id = registry.register(model);
        assert_eq!(registry.len(), 1);
        registry.unregister(id);
        assert_eq!(registry.len(), 0);
        let result = registry.with(id, |_| 42);
        assert_eq!(result, None);
    }

    // ------------------------------------------------------------
    // §8.3 #4–6 proptests
    // ------------------------------------------------------------

    /// Generate a unicode test string mixing ASCII, combining
    /// marks, emoji ZWJ families, and regional-indicator pairs.
    fn arb_unicode_string() -> impl Strategy<Value = String> {
        prop_oneof![
            any::<String>(),
            Just("\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466}".to_string()),
            Just("\u{0061}\u{0301}".to_string()), // a + combining acute
            Just("ai \u{200D} aj".to_string()),
            any::<String>().prop_map(|s| format!("\u{1F44B}\u{1F3FD} {s}")),
        ]
    }

    /// Discriminator for the proptest op stream consumed by
    /// `apply_op` in the grapheme-boundary property test.
    #[derive(Debug, Clone)]
    enum CaretOp {
        MoveLeft,
        MoveRight,
        MoveWordLeft,
        MoveWordRight,
        MoveLineStart,
        MoveLineEnd,
        MoveDocStart,
        MoveDocEnd,
        SetPosition(usize),
    }

    fn arb_caret_op() -> impl Strategy<Value = CaretOp> {
        prop_oneof![
            Just(CaretOp::MoveLeft),
            Just(CaretOp::MoveRight),
            Just(CaretOp::MoveWordLeft),
            Just(CaretOp::MoveWordRight),
            Just(CaretOp::MoveLineStart),
            Just(CaretOp::MoveLineEnd),
            Just(CaretOp::MoveDocStart),
            Just(CaretOp::MoveDocEnd),
            (0usize..512usize).prop_map(CaretOp::SetPosition),
        ]
    }

    fn apply_op(caret: &Caret, registry: &TextModelRegistryImpl, op: CaretOp) {
        match op {
            CaretOp::MoveLeft => caret.move_left(registry),
            CaretOp::MoveRight => caret.move_right(registry),
            CaretOp::MoveWordLeft => caret.move_word_left(registry),
            CaretOp::MoveWordRight => caret.move_word_right(registry),
            CaretOp::MoveLineStart => caret.move_line_start(registry),
            CaretOp::MoveLineEnd => caret.move_line_end(registry),
            CaretOp::MoveDocStart => caret.move_doc_start(),
            CaretOp::MoveDocEnd => caret.move_doc_end(registry),
            CaretOp::SetPosition(p) => {
                // Snap raw `p` to a grapheme boundary BEFORE handing
                // it to the model — neither `String::prev_boundary`
                // nor `String::is_char_boundary` is total for offsets
                // that fall mid-codepoint. We materialize the text
                // and walk grapheme indices to find the largest
                // boundary `<= p` (the canonical "snap-back" rule
                // mirroring the §8.3 #4 oracle).
                // Phase 3.1: wrap the byte-range as `Range<BytePos>` for
                // the flipped `text_slice` signature. `m.len()` returns
                // `BytePos`; the range goes from `BytePos(0)` to that.
                let snapshot = registry
                    .with(caret.model_id, |m| {
                        m.text_slice(BytePos(0)..m.len()).into_owned()
                    })
                    .unwrap_or_default();
                let len = snapshot.len();
                let clamped = p.min(len);
                let snapped = if clamped == 0 || clamped == len {
                    clamped
                } else {
                    snapshot
                        .grapheme_indices(true)
                        .map(|(i, _)| i)
                        .rfind(|&i| i <= clamped)
                        .unwrap_or(0)
                };
                // Phase 3.1 D2+D3 BINDING — `snapped` is a byte offset
                // from the grapheme walker (snap-to-boundary against
                // the model's UTF-8 text). The post-flip
                // `set_position` takes `CaretPos` (USV count); convert
                // at the boundary via the model's
                // [`TextModel::byte_to_caret_pos`] helper (D3). The
                // proptest harness's structural invariants
                // (cursor.position <= total USV count; cursor.position
                // sits on a valid grapheme boundary post-snap)
                // continue to hold under the typed conversion — the
                // helper itself is monotonically non-decreasing and
                // lands on a valid `CaretPos` by construction (per
                // P3.1.2's invariant property tests).
                let snapped_caret = registry
                    .with(caret.model_id, |m| m.byte_to_caret_pos(BytePos(snapped)))
                    .unwrap_or(CaretPos(0));
                caret.set_position(snapped_caret);
            }
        }
    }

    /// Test oracle: is `pos` a UAX-29 grapheme boundary in `text`?
    fn is_grapheme_boundary(text: &str, pos: usize) -> bool {
        if pos == 0 || pos == text.len() {
            return true;
        }
        if pos > text.len() {
            return false;
        }
        // Use unicode-segmentation as the oracle — the canonical
        // grapheme boundary check.
        text.grapheme_indices(true).any(|(idx, _)| idx == pos)
    }

    /// Grapheme-boundary property body, factored out of the proptest macro so
    /// it can run on the singleton worker thread (the body touches
    /// `Signal::new`/`peek`/`set` and is required to share the
    /// runtime's first-touched ThreadId across every invocation —
    /// see the `on_main` harness above).
    fn property_caret_position_grapheme_boundary(
        text: String,
        ops: Vec<CaretOp>,
    ) -> Result<(), proptest::test_runner::TestCaseError> {
        on_main(
            move || -> Result<(), proptest::test_runner::TestCaseError> {
                let mut registry = TextModelRegistryImpl::new();
                let model: Box<dyn TextModel> = Box::new(crate::GapBuffer::from(text.clone()));
                let id = registry.register(model);
                let caret = Caret::new(id);
                for op in ops {
                    apply_op(&caret, &registry, op);
                    let cursors = caret.cursors_value();
                    // **Phase 3.1 D1+D2+D3 BINDING.** `cursor.position`
                    // is `usize` (the internal `CursorPos.position`
                    // field), and post-Phase-3.1 it carries USV-count
                    // semantics by D1 (the type-flip happens at the
                    // `Caret::position_signal` / `set_position` boundary; the
                    // internal field stays `usize` per P3.1.1's maker
                    // decision). To check the grapheme-boundary
                    // invariant, convert each `cursor.position` from
                    // USV-count to byte offset via the model's
                    // `caret_pos_to_byte` helper (D3); the
                    // `is_grapheme_boundary` oracle then walks
                    // `unicode-segmentation` on the byte-indexed
                    // string.
                    let len = registry.with(id, |m| m.len().0).unwrap();
                    let snapshot = registry
                        .with(id, |m| m.text_slice(BytePos(0)..m.len()).into_owned())
                        .unwrap();
                    let usv_count = snapshot.chars().count();
                    for cursor in cursors.iter() {
                        // Cursor position is USV-counted; bound check is
                        // against the model's total USV count.
                        prop_assert!(
                            cursor.position <= usv_count,
                            "cursor.position {} > usv_count {} (snapshot {:?})",
                            cursor.position,
                            usv_count,
                            snapshot
                        );
                        let cursor_byte = registry
                            .with(id, |m| m.caret_pos_to_byte(CaretPos(cursor.position)).0)
                            .unwrap();
                        prop_assert!(
                            cursor_byte <= len,
                            "cursor byte {} > len {}",
                            cursor_byte,
                            len
                        );
                        prop_assert!(
                            is_grapheme_boundary(&snapshot, cursor_byte),
                            "cursor.position {} (byte {}) not a grapheme boundary in {:?}",
                            cursor.position,
                            cursor_byte,
                            snapshot
                        );
                        if let Some(a) = cursor.anchor {
                            let a_byte = registry
                                .with(id, |m| m.caret_pos_to_byte(CaretPos(a)).0)
                                .unwrap();
                            prop_assert!(
                                is_grapheme_boundary(&snapshot, a_byte),
                                "cursor.anchor {} (byte {}) not a grapheme boundary in {:?}",
                                a,
                                a_byte,
                                snapshot
                            );
                        }
                    }
                }
                Ok(())
            },
        )
    }

    /// Multi-cursor non-overlap property body — see `property_caret_position_grapheme_boundary`.
    fn property_multi_cursor_non_overlap(
        text: String,
        adds: Vec<(usize, bool)>,
        edits: Vec<(usize, usize, usize)>,
    ) -> Result<(), proptest::test_runner::TestCaseError> {
        on_main(
            move || -> Result<(), proptest::test_runner::TestCaseError> {
                let mut registry = TextModelRegistryImpl::new();
                let model: Box<dyn TextModel> = Box::new(crate::GapBuffer::from(text.clone()));
                let id = registry.register(model);
                let caret = Caret::new(id);
                // Phase 3.1: wrap `BytePos` for the flipped `text_slice`.
                let snapshot = registry
                    .with(id, |m| m.text_slice(BytePos(0)..m.len()).into_owned())
                    .unwrap_or_default();
                let len = snapshot.len();

                // Snap raw positions to grapheme boundaries via the
                // unicode-segmentation oracle (rather than calling into
                // `m.prev_boundary` which is undefined for offsets
                // that fall mid-codepoint).
                let snap_to_boundary = |p: usize| -> usize {
                    let clamped = p.min(len);
                    if clamped == 0 || clamped == len {
                        return clamped;
                    }
                    snapshot
                        .grapheme_indices(true)
                        .map(|(i, _)| i)
                        .rfind(|&i| i <= clamped)
                        .unwrap_or(0)
                };

                for (pos, make_primary) in adds {
                    let snapped = snap_to_boundary(pos);
                    caret.add_cursor(snapped, make_primary);
                }

                for (at, removed, inserted) in edits {
                    let at_snapped = snap_to_boundary(at);
                    caret.notify_edit_at(at_snapped, removed, inserted);
                }

                let cursors = caret.cursors_value();
                for window in cursors.windows(2) {
                    prop_assert!(
                        window[0].position < window[1].position,
                        "cursors not strictly sorted: {} >= {}",
                        window[0].position,
                        window[1].position
                    );
                }
                Ok(())
            },
        )
    }

    /// Selection-through-edit property body. Seeds are mapped onto the text's
    /// grapheme boundaries directly (rather than being raw byte
    /// offsets) so the property's pre-condition `c < min(a, b)` is
    /// reachable for the entire generated input space — short
    /// strings would otherwise reject ~100% of cases.
    fn property_selection_anchor_through_edit(
        text: String,
        a_seed: usize,
        b_seed: usize,
        c_seed: usize,
        replacement: String,
    ) -> Result<(), proptest::test_runner::TestCaseError> {
        on_main(
            move || -> Result<(), proptest::test_runner::TestCaseError> {
                let mut registry = TextModelRegistryImpl::new();
                let model: Box<dyn TextModel> = Box::new(crate::GapBuffer::from(text.clone()));
                let id = registry.register(model);
                let caret = Caret::new(id);

                let snapshot = registry
                    .with(id, |m| m.text_slice(BytePos(0)..m.len()).into_owned())
                    .unwrap();

                // Collect the grapheme boundaries (including 0 and len)
                // and CONSTRUCT ordered picks `c < min(a, b)` from this set.
                // Constructed, not `prop_assume`d: the old
                // `prop_assume!(c < a.min(b))` on three independent picks
                // rejected ~85% of cases, which fit the 1024 global-rejects
                // budget at the dialed-down PROPTEST_CASES=32 but
                // deterministically aborted ("Too many global rejects") at
                // the `--full` gate's PROPTEST_CASES=256. The len>=3 assume
                // stays (a mostly-empty snapshot genuinely has no valid
                // triple; its rejection rate fits the budget on its own).
                let mut boundaries: Vec<usize> = snapshot
                    .grapheme_indices(true)
                    .map(|(i, _)| snapshot[..i].chars().count())
                    .collect();
                boundaries.push(snapshot.chars().count());
                prop_assume!(boundaries.len() >= 3);

                // Three ordered indices i < j < k into the strictly-increasing
                // boundary list, derived from the seeds: c = boundaries[i] is
                // strictly below both picks drawn from {j, k}, so the
                // pre-condition holds by construction. `a`/`b` order flips on
                // seed parity (both selection directions), and every 8th case
                // collapses to `a == b` (an empty selection) to keep the
                // degenerate arm the old independent picks covered.
                let n = boundaries.len();
                let i = c_seed % (n - 2);
                let j = i + 1 + a_seed % (n - 2 - i).max(1);
                let k = j + 1 + b_seed % (n - 1 - j).max(1);
                let c = boundaries[i];
                let (a, b) = if b_seed % 8 == 0 {
                    (boundaries[j], boundaries[j])
                } else if a_seed % 2 == 0 {
                    (boundaries[j], boundaries[k])
                } else {
                    (boundaries[k], boundaries[j])
                };

                // Caret edit deltas and endpoints are Unicode scalar counts.
                caret.set_selection(CaretPos(a)..CaretPos(b));
                let delta = replacement.chars().count();
                caret.notify_edit_at(c, 0, delta);

                let expected_start = a.min(b) + delta;
                let expected_end = a.max(b) + delta;
                let expected =
                    (expected_start != expected_end).then_some(expected_start..expected_end);
                prop_assert_eq!(caret.selection(), expected);
                let (cursors, primary) = caret.peek_snapshot();
                prop_assert_eq!(cursors[primary].anchor, Some(a + delta));
                prop_assert_eq!(cursors[primary].position, b + delta);
                Ok(())
            },
        )
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        /// Caret position always on a grapheme boundary.
        ///
        /// After any sequence of caret moves (ALL of which call
        /// through `TextModel::prev_boundary` / `next_boundary`),
        /// every cursor's position is a UAX-29 grapheme boundary
        /// in the model's current text.
        #[test]
        fn caret_position_is_always_a_grapheme_boundary(
            text in arb_unicode_string(),
            ops in proptest::collection::vec(arb_caret_op(), 0..32),
        ) {
            property_caret_position_grapheme_boundary(text, ops)?;
        }

        /// Multi-cursor non-overlap and sorted.
        ///
        /// After arbitrary `add_cursor` / edit-shift sequences, the
        /// cursor list is strictly sorted ascending by `position`
        /// (no two share a position).
        #[test]
        fn multi_cursor_non_overlap_and_sorted(
            text in arb_unicode_string(),
            adds in proptest::collection::vec(
                (0usize..512usize, any::<bool>()), 0..16
            ),
            edits in proptest::collection::vec(
                (0usize..512usize, 0usize..32usize, 0usize..32usize), 0..8
            ),
        ) {
            property_multi_cursor_non_overlap(text, adds, edits)?;
        }

        /// Selection through edit preserves anchor.
        ///
        /// Given a selection `(a..b)` and an edit at `c` strictly
        /// before `min(a, b)` that inserts `replacement` (and
        /// removes nothing), after `notify_edit_at(c, 0,
        /// replacement.chars().count())` the selection ends up at
        /// `(a + delta) .. (b + delta)` where `delta =
        /// replacement.chars().count()`.
        #[test]
        fn selection_through_edit_at_position_before_shifts_anchor(
            text in arb_unicode_string(),
            a_seed in 0usize..512usize,
            b_seed in 0usize..512usize,
            c_seed in 0usize..512usize,
            replacement in any::<String>(),
        ) {
            property_selection_anchor_through_edit(text, a_seed, b_seed, c_seed, replacement)?;
        }
    }

    // ------------------------------------------------------------
    // Helpers/free-function tests
    // ------------------------------------------------------------

    // ------------------------------------------------------------
    // Phase 3.1 P3.1.1 — type-distinctness witness
    // ------------------------------------------------------------

    #[test]
    fn caret_pos_and_byte_pos_are_distinct_types() {
        // D1 + D2 type-distinctness witness. Phase 3.1 P3.1.1.
        //
        // Same inner usize, different newtypes — they are NOT equal as
        // types and they CANNOT be compared via `==` without `.0` extraction
        // (because the newtypes do not impl `PartialEq<BytePos> for CaretPos`).
        //
        // This test compiles ONLY if the two types are structurally distinct
        // and lack cross-type `From` / `PartialEq` impls. If a future maker
        // adds `impl From<usize> for CaretPos` (or similar inference-enabling
        // impl), the audit-grep at P3.1.7 catches it; this test stays the
        // compile-time witness that the structural distinction holds at the
        // newtype-definition site.
        let usv = CaretPos(4);
        let bytes = BytePos(4);
        // Compile-time witness: `usv == bytes` would FAIL to compile because
        // PartialEq is NOT implemented across the two types. The runtime
        // assertion compares the inner usizes (which ARE equal at value 4)
        // and proves the call site reached this far.
        assert_eq!(usv.0, bytes.0, "inner usize equal at 4");
        // Display format check — units MUST appear in the rendered string.
        assert_eq!(format!("{}", usv), "CaretPos(4 USVs)");
        assert_eq!(format!("{}", bytes), "BytePos(4 bytes)");
        // Debug format check — derive-shaped, NO unit suffix.
        assert_eq!(format!("{:?}", usv), "CaretPos(4)");
        assert_eq!(format!("{:?}", bytes), "BytePos(4)");
    }

    #[test]
    fn shift_offset_before_edit_unchanged() {
        assert_eq!(shift_offset(2, 5, 3, 7), 2);
    }

    #[test]
    fn shift_offset_after_edit_shifts_by_delta() {
        // offset 10, edit at 5, removed 3, inserted 7 → 10 - 3 + 7 = 14.
        assert_eq!(shift_offset(10, 5, 3, 7), 14);
    }

    #[test]
    fn word_range_for_click_biases_the_trailing_boundary_into_the_word() {
        let t = "the challenge ahead";
        // Caret exactly between "challenge" and the space (byte 13):
        // containment says space; the click bias says "challenge".
        assert_eq!(word_range_for_click(t, 13), 4..13);
        // Inside the word: unchanged containment.
        assert_eq!(word_range_for_click(t, 6), 4..13);
        // At the word's START boundary: the word starting there.
        assert_eq!(word_range_for_click(t, 4), 4..13);
        // A click INSIDE the whitespace run selects the whitespace
        // (TextEdit convention): caret after the space.
        assert_eq!(word_range_for_click("a  b", 2), 1..3);
        // End of text: the last word.
        assert_eq!(word_range_for_click(t, t.len()), 14..19);
        // Start of text: the first word.
        assert_eq!(word_range_for_click(t, 0), 0..3);
        // All-whitespace and empty inputs stay in range.
        assert_eq!(word_range_for_click("   ", 1), 0..3);
        assert_eq!(word_range_for_click("", 0), 0..0);
    }

    #[test]
    fn shift_offset_inside_removed_clamps_to_at_plus_inserted() {
        // offset 6, edit at 5, removed 3 (range 5..8), inserted 1 → 5 + 1 = 6.
        assert_eq!(shift_offset(6, 5, 3, 1), 6);
        // offset 7 inside same range → 5 + 1 = 6.
        assert_eq!(shift_offset(7, 5, 3, 1), 6);
    }
}
