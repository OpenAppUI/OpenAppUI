//! The erased text model protocol shared by the editor mount and runtime.
//!
//! `ImeBinding::model` owns a boxed model payload until the receiving arena
//! allocates the editor node. `EditorMount::ime` registers that payload, then
//! passes the actual token to the owned caret factory. The model and caret
//! retire with that node's mounted capability record.
//!
//! The trait lives in openapp-widget; openapp-text supplies its concrete model
//! registry through the installed factory. Payload erasure avoids naming the
//! downstream TextModel protocol here: openapp-text packs a `Box<dyn TextModel>`
//! into its concrete Any wrapper and the registry unpacks that same wrapper.
//!
//! The arena's private borrowing facade permits post-ID registration through
//! MountCtx while preserving the existing registry read surface for caret and
//! runtime callers. Registry/model ownership is per-window and main-thread only.

use core::any::Any;
use core::ops::Range;
use std::sync::OnceLock;

/// A model operation; all ranges and returned positions are model UTF-8 bytes.
#[derive(Clone, Debug)]
pub enum ImeModelEdit<'a> {
    /// Update marked input, retaining the model's cancellation snapshot.
    Preedit {
        /// UTF-8 byte range in the model.
        range: Range<usize>,
        /// Text to insert into that range.
        text: &'a str,
    },
    /// Replace and commit one input transaction.
    Commit {
        /// UTF-8 byte range in the model.
        range: Range<usize>,
        /// Text to insert into that range.
        text: &'a str,
    },
    /// Settle existing marked text, applying the model's commit policy.
    Finish,
    /// Restore the model's pre-composition state.
    Cancel,
}
/// Model application result. A caret is returned only for an accepted operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImeModelResult {
    /// Explicit lifecycle outcome.
    pub outcome: crate::ImeEditOutcome,
    /// Actual resulting model byte, never a guessed insertion length.
    pub caret_byte: Option<usize>,
}

/// Opaque registration token returned by
/// [`TextModelRegistry::register_any`].
///
/// The wire format is a `u64`. `openapp-text` lifts this into its
/// `TextModelId(NonZeroU64)` opaque newtype. The two values share
/// numeric identity — the registry mints them, and the only
/// constructor accepting one is the registry's own [`Self::with_any`]
/// / [`Self::with_any_mut`] / [`Self::unregister_any`] methods on the
/// concrete impl side.
///
/// **Discipline:** the `u64` representation is `>= 1` (strict
/// non-zero) so `openapp-text`'s `NonZeroU64::new(...).expect(...)`
/// upgrade is total. The concrete impl mints from `1u64` and
/// monotonically increments via `checked_add(1)`.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextModelToken(u64);

impl TextModelToken {
    /// Wrap a raw registry token.
    pub const fn new(raw: u64) -> Self {
        Self(raw)
    }

    /// The raw token ([`Self::new`]'s inverse).
    pub const fn raw(self) -> u64 {
        self.0
    }
}

/// The runtime arena that owns registered text models.
///
/// Registration occurs through the owned [`crate::EditorMount::ime`] factory
/// during post-ID mount. This is the __runtime-internal contract between that
/// declaration and the Caret's grapheme-walking methods.
///
/// # Object safety
///
/// All methods take `&self` or `&mut self`; the closure parameter is
/// erased behind `&mut dyn FnMut(&mut dyn Any) -> Box<dyn Any>` so
/// the trait stays object-safe (a generic FnOnce closure would
/// break it).
#[doc(hidden)]
pub trait TextModelRegistry {
    /// Insert `model` (an erased `Box<dyn TextModel>` re-typed as
    /// `Box<dyn Any>` per the Layer-4-vs-Layer-6 split documented in
    /// the module docs); return its stable [`TextModelToken`].
    ///
    /// **Caller contract** (`openapp-text` only): `model` is the
    /// concrete `Box<dyn TextModel>` cast to `Box<dyn Any>` via the
    /// `coerce-then-up-cast` idiom. The concrete impl downcasts
    /// infallibly.
    fn register_any(&mut self, model: Box<dyn Any>) -> TextModelToken;

    /// Drop a registered model. Called by widgets on drop to release
    /// the model from the registry. No-op if the token is already
    /// unregistered.
    fn unregister_any(&mut self, token: TextModelToken);

    /// Number of currently-registered models. Diagnostic only.
    ///
    /// **Note:** named `count` rather than `len` to avoid clashing
    /// with the inherent `len` methods on the concrete impl
    /// (`TextModelRegistryImpl::len` lives in `openapp-text`); the
    /// trait method is the cross-crate-erased view.
    fn count(&self) -> usize;

    /// `true` iff this registry is the degenerate no-op fallback
    /// ([`NoopTextModelRegistry`] — installed when `openapp-text` is
    /// not linked / no factory was installed). Widgets that OPTIONALLY
    /// embed a text-editing child (NumberField's TextField
    /// substrate) read this at `register_children` time to fall back
    /// to their leaf render path instead of registering a model the
    /// no-op registry would hand a `TextModelToken(0)` sentinel (which
    /// `TextModelId::from_token` rejects by panic). A REAL registry's
    /// default `false` is the embed go-ahead.
    fn is_noop(&self) -> bool {
        false
    }

    // ── P2.6 IME dispatcher facade ──────────────────────────────────────
    //
    // These methods route from the per-window `Runtime`'s IME dispatch
    // arm into the registered `dyn TextModel` via token lookup. The
    // trait-level shape avoids naming `dyn TextModel` (Layer 4) here
    // (Layer 6) — the concrete impl in `openapp-text` resolves the
    // token to its `Box<dyn TextModel>` and forwards.
    //
    // Caret-side IME plumbing (set_position after preedit) is driven
    // through the widget-registered `CaretView::set_position` writer
    // closure — `Caret` (in Layer 4) is owned by widget impls, not by
    // the registry.

    /// Run [`openapp_text::TextModel::set_composition`] against the
    /// model behind `token`. Returns `true` when a live model accepted the operation.
    ///
    /// `range` is the caller-supplied "intended preedit segment" on
    /// the first call; subsequent calls let the model's stored
    /// composition range carry forward (per the second-call invariant
    /// — the second `set_composition` REPLACES the previously marked
    /// range, not the caller's `range`).
    fn ime_set_composition(
        &mut self,
        token: TextModelToken,
        range: Range<usize>,
        text: &str,
    ) -> bool;

    /// Run [`openapp_text::TextModel::commit_composition`] against the
    /// model behind `token`. Returns `true` when a live model accepted the operation.
    ///
    /// Drops the composition marker, applying any final model input policy.
    /// The runtime's IME dispatcher uses this on
    /// [`openapp_platform::ImeTransition::Commit`] **after** replacing
    /// the marked range with the canonical commit text.
    fn ime_commit_composition(&mut self, token: TextModelToken) -> bool;
    /// Current registered model can accept native composition settlement.
    /// Registries which do not implement readiness conservatively refuse quit.
    fn ime_can_commit_composition(&self, _token: TextModelToken) -> bool {
        false
    }

    /// Run [`openapp_text::TextModel::replace`] against the model
    /// behind `token`. Returns the new end-byte on success, `None` if
    /// the token is unknown OR the underlying replace failed (range
    /// invalid / not on a UTF-8 boundary).
    fn ime_replace(
        &mut self,
        token: TextModelToken,
        range: Range<usize>,
        with: &str,
    ) -> Option<usize>;

    /// Read [`openapp_text::TextModel::composition_range`] for the
    /// model behind `token`. Returns `None` if the token is unknown
    /// OR no composition is active.
    fn ime_composition_range(&self, token: TextModelToken) -> Option<Range<usize>>;

    /// Restore pre-composition state without creating an undo entry.
    /// The default refuses: registries must opt into their own cancellation implementation.
    fn ime_abort_composition(&mut self, _token: TextModelToken) -> bool {
        // A registry must explicitly support cancellation. Deleting marked text
        // and committing cannot restore the selection it replaced.
        false
    }

    /// Apply one IME operation and report its actual acceptance and caret.
    /// Primitive methods must return false/None when the target refuses input.
    fn ime_apply(&mut self, token: TextModelToken, edit: ImeModelEdit<'_>) -> ImeModelResult {
        use crate::ImeEditOutcome::{Applied, Missing, Rejected, Unchanged};
        let mut result = ImeModelResult {
            outcome: Missing,
            caret_byte: None,
        };
        if self.ime_text_len(token).is_none() {
            return result;
        }
        result.outcome = match edit {
            ImeModelEdit::Preedit { range, text } => {
                if self.ime_set_composition(token, range, text) {
                    Applied
                } else {
                    Rejected
                }
            }
            ImeModelEdit::Commit { range, text } => match self.ime_replace(token, range, text) {
                Some(end) => {
                    result.caret_byte = Some(end);
                    if self.ime_commit_composition(token) {
                        Applied
                    } else {
                        Rejected
                    }
                }
                None => Rejected,
            },
            ImeModelEdit::Finish | ImeModelEdit::Cancel
                if self.ime_composition_range(token).is_none() =>
            {
                Unchanged
            }
            ImeModelEdit::Finish => {
                let before = self.ime_text_len(token).unwrap_or(0);
                let suffix = before
                    .saturating_sub(self.ime_composition_range(token).map_or(before, |r| r.end));
                if self.ime_commit_composition(token) {
                    if let Some(after) = self.ime_text_len(token).filter(|after| *after != before) {
                        result.caret_byte = Some(after.saturating_sub(suffix));
                    }
                    Applied
                } else {
                    Rejected
                }
            }
            ImeModelEdit::Cancel => {
                let start = self.ime_composition_range(token).map(|r| r.start);
                if self.ime_abort_composition(token) {
                    result.caret_byte = start;
                    Applied
                } else {
                    Rejected
                }
            }
        };
        if !matches!(result.outcome, Applied) {
            result.caret_byte = None;
        }
        result
    }

    /// Read [`openapp_text::TextModel::len`] for the model behind
    /// `token`. Returns `None` if the token is unknown.
    fn ime_text_len(&self, token: TextModelToken) -> Option<usize>;

    // ── Phase 3.1 D3 / D5 — TextModel unit-conversion bridges ────────
    //
    // The Phase 3.1 D5 binding ("IME path converts at the platform
    // boundary") requires the runtime's IME dispatcher to convert between
    // byte-offset arithmetic (the platform layer's native unit per
    // Cocoa NSTextInputClient + winit `Ime::Preedit` documented
    // contracts) and USV-counted [`openapp_text::CaretPos`] (the unit
    // [`Caret::set_position`] consumes per D1). The conversion helpers
    // ([`openapp_text::TextModel::caret_pos_to_byte`] +
    // [`openapp_text::TextModel::byte_to_caret_pos`]) are defined on the
    // Layer-4 [`openapp_text::TextModel`] trait, which the Layer-6
    // `openapp-widget` dispatcher cannot name directly (Layer 6 →
    // Layer 4 would close a build cycle; see
    // `crates/openapp-text/Cargo.toml:51-57` for the explicit
    // architectural commitment).
    //
    // These two bridge methods sit on `TextModelRegistry` (Layer 6)
    // alongside the existing `ime_text_len` / `ime_composition_range`
    // / `ime_replace` bridges. The concrete `TextModelRegistryImpl` in
    // `openapp-text` resolves the token to its `&dyn TextModel` and
    // forwards to the underlying conversion helpers; the type-safe
    // `BytePos` / `CaretPos` wrapping happens at the Layer-4 boundary
    // inside the impl body, mirroring the
    // [`Self::ime_replace`] Layer-4 bridge pattern documented at
    // `crates/openapp-text/src/caret.rs:408-420`.
    //
    // The trait surface stays `usize`-typed for the same Layer-6
    // layering reason that keeps `ime_text_len` at `Option<usize>` —
    // the trait cannot name `BytePos` / `CaretPos`. Per Phase 3.1 P3.1.3
    // §"Sub-deliverable F" the bridge methods are the only structurally
    // viable resolution of D5's "conversion at the platform boundary"
    // binding within the current Layer 4 / Layer 6 split. The dispatcher
    // call sites carry one-line `// BYTES per <source>` / `// USV per
    // <source>` comments at every conversion call per Phase 3.1 P3.1.3
    // §"Pitfall 1" verification step so the audit trail is written.

    /// Convert a USV-counted caret position to a UTF-8 byte offset
    /// against the model behind `token`. Returns `None` if the token
    /// is unknown.
    ///
    /// The `usv` parameter is the inner-`usize` of a
    /// [`openapp_text::CaretPos`]; the return value is the inner-`usize`
    /// of a [`openapp_text::BytePos`]. Wrapping into the typed newtypes
    /// happens at the Layer-4 bridge inside the
    /// `TextModelRegistryImpl` body. Out-of-range USV counts clamp to
    /// the model's byte length per
    /// [`openapp_text::TextModel::caret_pos_to_byte`]'s contract.
    ///
    /// **Why on the registry rather than as a free function** — the
    /// helper needs access to the model's text content (to walk
    /// `char_indices`) and the registry is the canonical Layer-6 entry
    /// point that holds the `Box<dyn TextModel>` keyed by token.
    /// Re-using the registry surface keeps the IME dispatcher's
    /// conversion path co-located with the other model-routing calls
    /// (`ime_set_composition`, `ime_replace`, `ime_composition_range`)
    /// rather than requiring a parallel access path.
    fn caret_pos_to_byte_for(&self, token: TextModelToken, usv: usize) -> Option<usize>;

    /// Convert a UTF-8 byte offset to a USV-counted caret position
    /// against the model behind `token`. Returns `None` if the token
    /// is unknown.
    ///
    /// The `byte` parameter is the inner-`usize` of a
    /// [`openapp_text::BytePos`]; the return value is the inner-`usize`
    /// of a [`openapp_text::CaretPos`]. Wrapping into the typed
    /// newtypes happens at the Layer-4 bridge inside the
    /// `TextModelRegistryImpl` body. Mid-codepoint byte offsets
    /// snap-toward-zero per
    /// [`openapp_text::TextModel::byte_to_caret_pos`]'s contract.
    fn byte_to_caret_pos_for(&self, token: TextModelToken, byte: usize) -> Option<usize>;
}

/// The arena's private borrowing facade keeps the registry read surface stable
/// while a receiving MountCtx registers an owned model after node allocation.
pub(crate) struct MountedTextRegistry(std::cell::RefCell<Box<dyn TextModelRegistry>>);
impl MountedTextRegistry {
    pub(crate) fn new(registry: Box<dyn TextModelRegistry>) -> Self {
        Self(std::cell::RefCell::new(registry))
    }
    pub(crate) fn register_mounted(&self, payload: Box<dyn Any>) -> TextModelToken {
        self.0.borrow_mut().register_any(payload)
    }
}
impl TextModelRegistry for MountedTextRegistry {
    fn register_any(&mut self, model: Box<dyn Any>) -> TextModelToken {
        self.0.borrow_mut().register_any(model)
    }
    fn unregister_any(&mut self, token: TextModelToken) {
        self.0.borrow_mut().unregister_any(token)
    }
    fn count(&self) -> usize {
        self.0.borrow().count()
    }
    fn is_noop(&self) -> bool {
        self.0.borrow().is_noop()
    }
    fn ime_set_composition(
        &mut self,
        token: TextModelToken,
        range: Range<usize>,
        text: &str,
    ) -> bool {
        self.0.borrow_mut().ime_set_composition(token, range, text)
    }
    fn ime_commit_composition(&mut self, token: TextModelToken) -> bool {
        self.0.borrow_mut().ime_commit_composition(token)
    }
    fn ime_can_commit_composition(&self, token: TextModelToken) -> bool {
        self.0
            .try_borrow()
            .is_ok_and(|registry| registry.ime_can_commit_composition(token))
    }
    fn ime_replace(
        &mut self,
        token: TextModelToken,
        range: Range<usize>,
        with: &str,
    ) -> Option<usize> {
        self.0.borrow_mut().ime_replace(token, range, with)
    }
    fn ime_composition_range(&self, token: TextModelToken) -> Option<Range<usize>> {
        self.0.borrow().ime_composition_range(token)
    }
    fn ime_abort_composition(&mut self, token: TextModelToken) -> bool {
        self.0.borrow_mut().ime_abort_composition(token)
    }
    fn ime_text_len(&self, token: TextModelToken) -> Option<usize> {
        self.0.borrow().ime_text_len(token)
    }
    fn caret_pos_to_byte_for(&self, token: TextModelToken, usv: usize) -> Option<usize> {
        self.0.borrow().caret_pos_to_byte_for(token, usv)
    }
    fn byte_to_caret_pos_for(&self, token: TextModelToken, byte: usize) -> Option<usize> {
        self.0.borrow().byte_to_caret_pos_for(token, byte)
    }
}

/// Type alias for the factory function `openapp-text` installs at
/// startup so [`crate::WidgetArena::new`] can construct a default
/// registry without naming the concrete type.
pub type TextModelRegistryFactory = fn() -> Box<dyn TextModelRegistry>;

/// Process-wide registry-factory hook. `openapp-text` calls
/// [`set_text_model_registry_factory`] from a static-initializer-style
/// path so the very first [`crate::WidgetArena::new`] call already
/// has access to the concrete factory; if no factory has been
/// installed (e.g., tests in `openapp-widget` that don't link
/// `openapp-text`), the arena falls back to
/// [`NoopTextModelRegistry`].
///
/// `OnceLock` semantics: write-once, read-many. Subsequent
/// `set_text_model_registry_factory` calls are no-ops (the first
/// installer wins). The default-factory pattern matches
/// [`crate::WidgetArena::default`].
static TEXT_MODEL_REGISTRY_FACTORY: OnceLock<TextModelRegistryFactory> = OnceLock::new();

/// Install the process-wide default-registry factory.
///
/// Called once by `openapp-text` (typically from a path the runtime
/// hits before the first [`crate::WidgetArena::new`] call — e.g.,
/// `openapp-text`'s public-API surface includes a
/// `pub fn install_default_text_model_registry_factory()` that the
/// per-window runtime invokes during construction).
///
/// Re-installation is allowed but only the first installer wins;
/// callers that need to change the factory mid-process construct a
/// custom registry directly via [`crate::WidgetArena::with_registry`].
pub fn set_text_model_registry_factory(factory: TextModelRegistryFactory) {
    let _ = TEXT_MODEL_REGISTRY_FACTORY.set(factory);
}

/// Construct a default [`TextModelRegistry`] using the
/// [`set_text_model_registry_factory`]-installed factory, or
/// [`NoopTextModelRegistry`] if none is installed (test-only scenario).
pub fn make_text_model_registry_default() -> Box<dyn TextModelRegistry> {
    if let Some(factory) = TEXT_MODEL_REGISTRY_FACTORY.get() {
        factory()
    } else {
        Box::new(NoopTextModelRegistry)
    }
}

/// No-op registry used when `openapp-text` is not linked.
///
/// Every method is a degenerate stub:
/// - `register_any` returns `TextModelToken(0)` — a sentinel value
///   `openapp-text`'s `NonZeroU64::new(0)` rejects, so callers that
///   actually try to register against this fallback get an explicit
///   error rather than a silent loss of identity.
/// - `with_any` / `with_any_mut` always return `false`.
/// - `unregister_any` is a no-op.
/// - `len` returns `0`.
///
/// Intended only for `openapp-widget`'s own tests where text models
/// are never registered.
#[doc(hidden)]
pub struct NoopTextModelRegistry;

impl TextModelRegistry for NoopTextModelRegistry {
    fn register_any(&mut self, _model: Box<dyn Any>) -> TextModelToken {
        // Sentinel `0` token — `openapp-text` upgrades to
        // `NonZeroU64::new(token.0).expect(...)` which panics on `0`,
        // catching the "you tried to register against a no-op
        // registry" misuse explicitly.
        TextModelToken(0)
    }

    fn unregister_any(&mut self, _token: TextModelToken) {}

    fn count(&self) -> usize {
        0
    }

    fn is_noop(&self) -> bool {
        true
    }

    // ── P2.6 IME facade — degenerate stubs ─────────────────────────────

    fn ime_set_composition(
        &mut self,
        _token: TextModelToken,
        _range: Range<usize>,
        _text: &str,
    ) -> bool {
        false
    }

    fn ime_commit_composition(&mut self, _token: TextModelToken) -> bool {
        false
    }

    fn ime_replace(
        &mut self,
        _token: TextModelToken,
        _range: Range<usize>,
        _with: &str,
    ) -> Option<usize> {
        None
    }

    fn ime_composition_range(&self, _token: TextModelToken) -> Option<Range<usize>> {
        None
    }

    fn ime_text_len(&self, _token: TextModelToken) -> Option<usize> {
        None
    }

    fn caret_pos_to_byte_for(&self, _token: TextModelToken, _usv: usize) -> Option<usize> {
        None
    }

    fn byte_to_caret_pos_for(&self, _token: TextModelToken, _byte: usize) -> Option<usize> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noop_registry_token_is_zero() {
        let mut reg = NoopTextModelRegistry;
        let tok = reg.register_any(Box::new(()));
        assert_eq!(tok.0, 0);
    }

    #[test]
    fn noop_registry_count_is_zero() {
        let reg = NoopTextModelRegistry;
        assert_eq!(reg.count(), 0);
    }

    #[test]
    fn noop_registry_unregister_is_noop() {
        let mut reg = NoopTextModelRegistry;
        reg.unregister_any(TextModelToken(1));
        assert_eq!(reg.count(), 0);
    }

    #[test]
    fn make_default_returns_some_registry() {
        // Without a factory installed (tests only), the noop fallback
        // is used; either way `count() == 0` initially.
        let reg = make_text_model_registry_default();
        assert_eq!(reg.count(), 0);
    }
}
