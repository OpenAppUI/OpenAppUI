//! [`Findable`] trait + [`FindOptions`] + [`FindMatch`] +
//! [`ReplaceAllTransaction`] — the cross-widget in-app search seam
//! (Cmd+F).
//!
//! The trait is the cross-widget search
//! seam consumed by `FindBar` — every text-bearing widget
//! implements [`Findable`] so a single Cmd+F dispatcher can drive
//! find/replace against the focused widget without per-app wiring.
//!
//! # Why the trait lives HERE, in `openapp-widget`
//!
//! The [`crate::Widget`] trait must name `Findable` to expose the
//! object-safe [`crate::Widget::as_findable`] hook, and `openapp-widget`
//! cannot name an `openapp-text` item without closing the
//! `openapp-text → openapp-widget` dependency cycle. So the trait (plus
//! [`FindMatch`] / [`FindOptions`] / [`ReplaceAllTransaction`]) lives here,
//! and the runtime reaches a widget's `Findable` view through that hook — no
//! erased registry, no per-widget downcast bridge closure. `openapp-text`
//! RE-EXPORTS all of these at its crate root, so `openapp_text::Findable`
//! (and umbrella `openapp::Findable`) name the same trait.
//!
//! # Foreign-type discipline
//!
//! The trait surface uses only `core::ops::Range<usize>` + `&str` +
//! `bool` + the local opaque [`FindMatch`] / [`ReplaceAllTransaction`].
//! No `openapp_text::*`, `regex::*`, `tracing::*`, or other foreign
//! types appear — which is precisely why the trait can live at this
//! layer. The framework's impls (in `openapp-widgets::findable_impls`) do
//! the text-model work behind this seam.
//!
//! # Making a widget findable — the builder story
//!
//! There are THREE tiers of participation in ⌘F page-scope find; pick the
//! least you need:
//!
//! 1. **Do nothing → automatic accessible-text fallback.** Every
//!    visible widget is findable BY DEFAULT. A widget with no [`Findable`]
//!    view still participates via an engine-synthesized fallback built from
//!    its ACCESSIBLE text (the [`crate::Widget::accessibility`] node's
//!    name/value — the exact source the a11y publisher reads). A plain
//!    labeled `Button` or `Text` is findable with zero extra code.
//!
//! 2. **`impl Findable` + one `as_findable` line → PRECISE byte-range find.**
//!    A text-bearing widget that wants exact match highlighting / replace /
//!    scroll-to implements [`Findable`] (only [`Findable::find`] is required —
//!    every other method defaults, so a read-only widget supplies `find`
//!    alone) and overrides [`crate::Widget::as_findable`] to return `Some(self)`.
//!    That single hook is how the runtime resolves a widget's precise
//!    `&dyn Findable` view — no registry registration, no bridge closure. The
//!    framework's text widgets (`TextField`, `RichTextField`, `TextArea`,
//!    `RichTextArea`, `CodeArea`, `RichDocArea` and `Text`) do exactly this in
//!    `openapp-widgets::findable_impls`.
//!
//! 3. **Opt OUT via [`FindParticipation::Excluded`].** A widget that must NOT
//!    be searched (secret inputs — `TextField::password(true)` — the find
//!    bar's own embedded fields, or any widget a builder marks with
//!    `.find_exclude()`) reports [`FindParticipation::Excluded`] from
//!    [`crate::Widget::find_participation`]; the [`FindScope::Page`] walk
//!    skips it entirely (neither its `as_findable` view nor its accessible
//!    text is searched, and the engine never highlights it).
//!
//! The app-level reach of a single ⌘F is [`FindScope`] (default
//! [`FindScope::Page`] = whole document; [`FindScope::FocusedTarget`] =
//! confined to the focused field), configured per-window via
//! [`openapp_platform::FindBarController::set_scope`].

use core::ops::Range;

/// The reach of a single ⌘F search.
///
/// **Defined in `openapp-platform`** so an app can name it in the
/// per-window scope config ([`openapp_platform::FindBarController::set_scope`]);
/// re-exported here so `openapp_widget::FindScope` (and the umbrella
/// `openapp::FindScope`) stay byte-stable. See
/// [`openapp_platform::FindScope`] for the full contract
/// ([`FindScope::Page`] = the framework default whole-page walk;
/// [`FindScope::FocusedTarget`] = the single-target opt-in).
pub use openapp_platform::FindScope;

/// Whether a widget participates in ⌘F page-scope find.
///
/// The framework default is **opt-out**: every visible widget is
/// findable by default. A widget with an explicit [`crate::Widget::as_findable`]
/// view is searched through its own precise byte-range path; a widget WITHOUT
/// one still participates via an engine-synthesized DEFAULT findable view built
/// from its ACCESSIBLE text (the [`crate::Widget::accessibility`] node's
/// name/value — the exact source the a11y publisher reads). This enum is the
/// per-widget OPT-OUT knob the [`crate::FindScope::Page`] walk consults BEFORE
/// deciding precise-vs-fallback:
///
/// - [`FindParticipation::Auto`] (the framework **default**): the widget
///   participates — precise if it exposes an `as_findable` view, else via the
///   engine's accessible-text fallback.
/// - [`FindParticipation::Excluded`]: the widget is skipped ENTIRELY by the
///   page walk — neither its `as_findable` view nor its accessible text is
///   searched, and the engine never highlights it. Secret inputs
///   (`TextField::password(true)` / `RichTextField::password(true)`) and the
///   find bar's own embedded fields default to `Excluded`; a widget-builder
///   opts a specific widget out with `.find_exclude()` (e.g. `Button`).
///
/// # `#[non_exhaustive]`
///
/// Future participation modes (e.g. a `ContentOnly` that searches accessible
/// text but suppresses the engine ring) append without a breaking change;
/// downstream `match` arms keep a catch-all.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum FindParticipation {
    /// The framework default: the widget participates in the page walk — via
    /// its precise [`crate::Widget::as_findable`] view when it has one, else via
    /// the engine's accessible-text fallback.
    #[default]
    Auto,
    /// The widget is skipped entirely by the page-scope find walk (secret
    /// inputs, the find bar's own fields, or any `.find_exclude()`-opted widget).
    Excluded,
}

/// Canonical per-window and per-matcher search options.
pub use openapp_platform::FindOptions;

/// Opaque anchor identifying ONE match produced by a widget's
/// [`Findable::find`] — the freeze-critical v2 match handle.
///
/// # Round-trip contract
///
/// A `FindMatch` is produced by a widget's [`Findable::find`] and handed
/// back ONLY to that SAME widget (via [`Findable::highlight_match`] /
/// [`Findable::scroll_to`] / [`Findable::replace`]). The find engine (the
/// `FindBar`) never interprets an anchor — it stores the vec, walks it by
/// position, and threads each handle back verbatim. This lets a widget
/// choose whatever anchor representation fits its content model:
///
/// - text-bearing widgets (`TextField` / `TextArea` / `RichTextArea` /
///   `Text`) anchor by byte range → [`FindMatch::bytes`], recovered at
///   their own boundary via [`Self::byte_range`];
/// - future virtualized widgets may anchor by row index
///   ([`FindMatch::index`]) or a stable key ([`FindMatch::keyed`]) without
///   the engine changing.
///
/// # Opacity / append-freedom
///
/// All fields are private; the internal anchor enum is private too, so new
/// anchor kinds can be appended forever without a breaking change (no
/// downstream `match` observes the variants). Read a projection back with
/// [`Self::byte_range`] / [`Self::as_index`] / [`Self::as_keyed`]; each
/// returns `Some` only for the matching anchor kind and `None` otherwise
/// (the engine never coerces a non-byte anchor into a byte range).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FindMatch {
    anchor: Anchor,
}

/// Private anchor representation for [`FindMatch`]. Private so appending
/// variants is forever-free (no downstream exhaustive `match` exists).
#[derive(Clone, Debug, PartialEq, Eq)]
enum Anchor {
    /// Byte range into the widget's `TextModel` (text widgets).
    Bytes(Range<usize>),
    /// Row / item index (virtualized widgets — future).
    Index(usize),
    /// Stable per-item key (keyed collections — future).
    Keyed(u64),
    Data(DataAnchor),
}

trait MatchData:
    std::any::Any + std::fmt::Debug + Send + Sync + std::panic::RefUnwindSafe + std::panic::UnwindSafe
{
    fn as_any(&self) -> &dyn std::any::Any;
    fn same(&self, other: &dyn MatchData) -> bool;
}
impl<
        T: std::any::Any
            + std::fmt::Debug
            + Eq
            + Send
            + Sync
            + std::panic::RefUnwindSafe
            + std::panic::UnwindSafe,
    > MatchData for T
{
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn same(&self, other: &dyn MatchData) -> bool {
        other.as_any().downcast_ref::<T>() == Some(self)
    }
}
#[derive(Clone, Debug)]
struct DataAnchor {
    value: std::sync::Arc<dyn MatchData>,
    bytes: Option<Range<usize>>,
}
impl PartialEq for DataAnchor {
    fn eq(&self, other: &Self) -> bool {
        self.bytes == other.bytes && self.value.same(other.value.as_ref())
    }
}
impl Eq for DataAnchor {}
impl FindMatch {
    /// Carry an immutable typed data receipt across the existing Findable
    /// boundary. The engine stores/returns it unchanged; it executes no edit,
    /// renderer or callback from the receipt. Equality is the data type's Eq.
    pub fn data<
        T: std::any::Any
            + std::fmt::Debug
            + Eq
            + Send
            + Sync
            + std::panic::RefUnwindSafe
            + std::panic::UnwindSafe,
    >(
        data: T,
    ) -> Self {
        Self {
            anchor: Anchor::Data(DataAnchor {
                value: std::sync::Arc::new(data),
                bytes: None,
            }),
        }
    }
    /// Attach a widget-proven byte projection to a typed data receipt. This
    /// preserves existing byte observers while edit authority stays in the
    /// original typed receipt. Generated/read-only labels should use `data`.
    pub fn data_in_bytes<
        T: std::any::Any
            + std::fmt::Debug
            + Eq
            + Send
            + Sync
            + std::panic::RefUnwindSafe
            + std::panic::UnwindSafe,
    >(
        data: T,
        bytes: Range<usize>,
    ) -> Self {
        Self {
            anchor: Anchor::Data(DataAnchor {
                value: std::sync::Arc::new(data),
                bytes: Some(bytes),
            }),
        }
    }
    /// Borrow data only at its originating widget's typed boundary. Other
    /// anchor kinds/types return None; there is no global keyed-match registry.
    pub fn data_ref<T: std::any::Any>(&self) -> Option<&T> {
        match &self.anchor {
            Anchor::Data(data) => data.value.as_ref().as_any().downcast_ref(),
            _ => None,
        }
    }

    /// Anchor a match by byte range into the widget's `TextModel`.
    ///
    /// The text-widget construction path; recover the range at the
    /// widget's own boundary via [`Self::byte_range`].
    #[must_use]
    pub fn bytes(range: Range<usize>) -> Self {
        Self {
            anchor: Anchor::Bytes(range),
        }
    }

    /// Anchor a match by row / item index (virtualized widgets).
    #[must_use]
    pub fn index(index: usize) -> Self {
        Self {
            anchor: Anchor::Index(index),
        }
    }

    /// Anchor a match by a stable per-item key (keyed collections).
    #[must_use]
    pub fn keyed(key: u64) -> Self {
        Self {
            anchor: Anchor::Keyed(key),
        }
    }

    /// The byte range this match anchors, or `None` when the anchor is
    /// not a byte range.
    ///
    /// Text widgets call `.byte_range().expect(..)` at their own boundary
    /// (they only ever produce [`FindMatch::bytes`] anchors, so the
    /// `expect` never fires for a same-widget round-trip). Returns `None`
    /// for index / keyed anchors — the engine never interprets a non-byte
    /// anchor as a byte range.
    #[must_use]
    pub fn byte_range(&self) -> Option<Range<usize>> {
        match &self.anchor {
            Anchor::Bytes(range) => Some(range.clone()),
            Anchor::Data(data) => data.bytes.clone(),
            _ => None,
        }
    }

    /// The row / item index this match anchors, or `None` for other
    /// anchor kinds.
    ///
    /// (Named `as_index` rather than `index` because [`Self::index`] is
    /// the constructor.)
    #[must_use]
    pub fn as_index(&self) -> Option<usize> {
        match &self.anchor {
            Anchor::Index(i) => Some(*i),
            _ => None,
        }
    }

    /// The stable key this match anchors, or `None` for other anchor
    /// kinds.
    ///
    /// (Named `as_keyed` rather than `keyed` because [`Self::keyed`] is
    /// the constructor.)
    #[must_use]
    pub fn as_keyed(&self) -> Option<u64> {
        match &self.anchor {
            Anchor::Keyed(k) => Some(*k),
            _ => None,
        }
    }
}

/// Per-widget find/replace seam.
///
/// Every text-bearing widget (`TextField`, `TextArea`, `RichTextArea`,
/// `Text`) implements this trait so the framework's standard Cmd+F
/// dispatcher (`FindBar`) can drive find/replace against the
/// currently-focused widget without per-app wiring. A widget exposes its
/// `Findable` view to the runtime by overriding
/// [`crate::Widget::as_findable`] — no registry
/// registration or bridge closure is required for resolution.
///
/// All methods take `&self` (the runtime mutates widget state through
/// signal writes inside the body — the same `&self`-via-interior-
/// mutability discipline as the rest of the widget trait surface).
///
/// # Default `replace`
///
/// The trait provides a default `replace` impl that returns `false`
/// (signaling "this widget does not support replace"); read-only
/// widgets like `Text` keep the default. Editable widgets
/// (`TextField`, `TextArea`) override and propagate `TextModel::replace`'s
/// `Result<BytePos, TextError>` to `bool` (`Err` → `false`).
///
/// # Replace-All atomicity
///
/// Replace All is a logical undo unit: a single Cmd+Z must restore the
/// pre-Replace-All document byte-for-byte (a ship-gate pins this with a
/// 1000-replacement undo round trip). Editable widgets
/// (`TextField`, `TextArea`) bound to an `EditHistory<M>` open an
/// undo transaction at [`Self::begin_replace_all_transaction`] and
/// commit it at [`Self::commit_replace_all_transaction`]. Widgets
/// without an undo history make both methods no-ops; the
/// bracket pair is harmless.
///
/// # Append-only by construction
///
/// [`Self::find`] is the ONLY required method. Every OTHER method —
/// present and future — MUST ship with a default body, so a brand-new
/// widget becomes `Findable` by supplying `find` alone and no future
/// method addition can break an existing implementor. All match handles
/// crossing this seam are the opaque [`FindMatch`]: a widget's `find`
/// mints them and the framework hands them back to that SAME widget
/// verbatim (see [`FindMatch`]'s round-trip contract). The engine reads
/// nothing from an anchor but [`FindMatch::byte_range`] (to skip empty
/// matches and to place the next match after a Replace).
///
/// User-implementable: required `find`; every other item has a default.
pub trait Findable {
    /// Validate this provider's own query grammar without changing source/input.
    /// Default is deliberately Unavailable for unknown custom grammars. Native
    /// text providers share their existing prepared compiler result.
    fn query_status(&self, _query: &str, _opts: FindOptions) -> openapp_platform::FindQueryStatus {
        openapp_platform::FindQueryStatus::Unavailable
    }

    /// Find matches for `query` in this widget's content.
    ///
    /// Returns a vec of opaque [`FindMatch`] anchors in document order
    /// (earliest match first). Text widgets anchor by byte range
    /// ([`FindMatch::bytes`]); beyond reading [`FindMatch::byte_range`] (to
    /// skip empty matches and to place the next match after a Replace) the
    /// framework does not interpret the anchors — it threads each one back to
    /// THIS widget via
    /// [`Self::highlight_match`] / [`Self::scroll_to`] /
    /// [`Self::replace`].
    ///
    /// `opts.regex == true` asks for `query` to be interpreted as a
    /// regular expression rather than a literal substring. The
    /// framework's own text-widget impls use a Unicode-aware regex engine.
    /// A pattern that fails to compile yields an empty vec (incremental
    /// typing must not panic). See [`FindOptions::regex`].
    fn find(&self, query: &str, opts: FindOptions) -> Vec<FindMatch>;

    /// Monotone content revision for cached matches. Return None when unavailable;
    /// the find controller then rechecks matches before display/navigation/mutation.
    fn find_revision(&self) -> Option<u64> {
        None
    }

    /// Length of the byte coordinate space, when matches expose byte ranges.
    /// Used to advance past the actual accepted replacement (including input limits).
    fn find_text_len(&self) -> Option<usize> {
        None
    }

    /// Highlight a specific match (the "current" match while the
    /// FindBar walks via Cmd+G / Cmd+Shift+G).
    ///
    /// Single-current-match semantics: subsequent calls REPLACE the
    /// highlighted match; calling [`Self::clear_find_highlights`]
    /// clears it. `m` is an anchor THIS widget produced via
    /// [`Self::find`].
    ///
    /// Defaulted no-op: presentation is opt-in — read-only
    /// / non-highlighting widgets inherit the empty body.
    fn highlight_match(&self, m: FindMatch) {
        let _ = m;
    }

    /// Scroll to bring the given match into view.
    ///
    /// The multi-line editors (`TextArea`, `RichTextArea`, `CodeArea`,
    /// `RichDocArea`) scroll the match into view; the single-line fields and
    /// `Text` have no scroll of their own, so for them this is a no-op.
    ///
    /// Defaulted no-op: scroll-to is opt-in.
    fn scroll_to(&self, m: FindMatch) {
        let _ = m;
    }

    /// Replace a matched anchor with new text.
    ///
    /// Returns `true` on success; `false` when the widget is
    /// read-only OR when `TextModel::replace` returns
    /// `TextError::InvalidByteRange` (the `Result<BytePos, TextError>` shape
    /// propagates to `bool` via
    /// the editable-widget impl's `result.is_ok()` reduction).
    ///
    /// Default returns `false` — read-only widgets (`Text`) consume
    /// the default; editable widgets (`TextField`, `TextArea`) override.
    fn replace(&self, m: FindMatch, with: &str) -> bool {
        let _ = (m, with);
        false
    }

    /// Clear the current find highlight (called when the FindBar
    /// closes or the user clears the search field).
    ///
    /// Defaulted no-op: widgets with no painted highlight
    /// surface inherit the empty body.
    fn clear_find_highlights(&self) {}

    /// Begin an atomic Replace-All transaction.
    ///
    /// Editable widgets bound to an `EditHistory<M>` open an undo
    /// bracket so a single Cmd+Z reverts every replacement performed
    /// inside the loop atomically. Widgets without an undo history
    /// return [`ReplaceAllTransaction::noop`]; the returned handle is
    /// opaque — the FindBar threads it back to
    /// [`Self::commit_replace_all_transaction`] verbatim.
    ///
    /// Default returns the no-op handle. Editable widgets override.
    fn begin_replace_all_transaction(&self) -> ReplaceAllTransaction {
        ReplaceAllTransaction::noop()
    }

    /// Commit the atomic Replace-All transaction begun via
    /// [`Self::begin_replace_all_transaction`].
    ///
    /// Editable widgets bound to an `EditHistory<M>` close the undo
    /// bracket here (one undo step on the history). Bare-`String`
    /// impls drop the no-op handle and return without side effects.
    /// Default no-op.
    fn commit_replace_all_transaction(&self, txn: ReplaceAllTransaction) {
        let _ = txn;
    }
}

/// The handle [`Findable::begin_replace_all_transaction`] returns and
/// [`Findable::commit_replace_all_transaction`] consumes.
///
/// A handle is either a no-op ([`Self::noop`], for widgets without an undo
/// history) or carries the undo token the widget chose when it opened a
/// real edit-history transaction ([`Self::with_edit_history_token`]). The
/// token means something only to the widget that chose it: the find bar
/// carries the handle from `begin` to `commit` without reading it, and the
/// widget reads its own token back at commit through
/// [`Self::edit_history_token`].
///
/// # What it carries
///
/// The handle carries NO `openapp-text` types (only the `u64` token), so it
/// lives cleanly below `openapp-text`. The editable-widget impls key their
/// real `EditHistory<M>` / `StyledString` transaction off the bound model at
/// commit time; this handle only records "a transaction was opened", as that
/// token.
///
/// # Drop discipline
///
/// Dropping a [`ReplaceAllTransaction`] without committing it is
/// permitted (the bracket pair is harmless on widgets without an undo
/// history); editable-widget impls that own a real `EditHistory<M>`
/// transaction commit explicitly via the FindBar's call-site, so the
/// path is always closed under normal flow.
#[derive(Debug)]
pub struct ReplaceAllTransaction {
    /// `None` for the no-op handle, else the widget's undo token.
    token: Option<u64>,
}

impl ReplaceAllTransaction {
    /// Construct a no-op transaction handle — used by
    /// widgets that do not support undo.
    ///
    /// The returned handle is harmless to commit; the bracket pair
    /// performs no side effects.
    pub fn noop() -> Self {
        Self { token: None }
    }

    /// Construct a handle carrying an opaque undo `token` — used by
    /// editable-widget `Findable` impls that opened a real model transaction.
    /// The token is the widget's own representation; the framework does not
    /// interpret it.
    pub fn with_edit_history_token(token: u64) -> Self {
        Self { token: Some(token) }
    }

    /// The undo token this handle was opened with, or `None` for the no-op
    /// handle. A widget reads it in
    /// [`Findable::commit_replace_all_transaction`] to close its transaction.
    pub fn edit_history_token(&self) -> Option<u64> {
        self.token
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_options_default_is_all_false() {
        let opts = FindOptions::default();
        assert!(!opts.case_sensitive);
        assert!(!opts.whole_word);
        assert!(!opts.regex);
    }

    #[test]
    fn find_options_is_clone_copy_default() {
        let opts = FindOptions::default()
            .with_case_sensitive(true)
            .with_whole_word(true);
        let opts2 = opts;
        // `Copy` covers the duplicate; explicit binding documents that
        // multiple owners can hold a single `FindOptions` simultaneously.
        let opts3 = opts2;
        assert_eq!(opts, opts2);
        assert_eq!(opts, opts3);
        // Default constructs all-false.
        let d = FindOptions::default();
        assert!(!d.case_sensitive && !d.whole_word && !d.regex);
    }

    /// Compile-only test: the default `replace` impl returns `false`
    /// without forcing implementors to override. A widget that wants
    /// to be `Findable` but is read-only (`Text`) just omits the
    /// `replace` body.
    #[test]
    fn findable_default_replace_returns_false() {
        struct ReadOnlyDouble;
        impl Findable for ReadOnlyDouble {
            fn find(&self, _q: &str, _o: FindOptions) -> Vec<FindMatch> {
                Vec::new()
            }
            // findable-v2: highlight_match / scroll_to / clear_find_highlights
            // all default — a read-only widget supplies only `find`.
        }
        let d = ReadOnlyDouble;
        assert!(!d.replace(FindMatch::bytes(0..0), "x"));
    }

    /// The default `begin_replace_all_transaction`
    /// returns the no-op handle, so a read-only Findable impl that
    /// never overrides the bracket methods stays compatible with the
    /// FindBar's `begin -> loop -> commit` call-pattern.
    #[test]
    fn findable_default_begin_replace_all_transaction_is_noop() {
        struct ReadOnlyDouble;
        impl Findable for ReadOnlyDouble {
            fn find(&self, _q: &str, _o: FindOptions) -> Vec<FindMatch> {
                Vec::new()
            }
        }
        let d = ReadOnlyDouble;
        let txn = d.begin_replace_all_transaction();
        // The handle is the Noop variant.
        assert_eq!(txn.edit_history_token(), None);
        // Commit is harmless.
        d.commit_replace_all_transaction(txn);
    }

    /// The public no-op constructor builds the canonical handle that
    /// editable-widget impls also use as the seed before deciding to
    /// install an EditHistory token.
    #[test]
    fn replace_all_transaction_noop_constructor() {
        let txn = ReplaceAllTransaction::noop();
        assert_eq!(txn.edit_history_token(), None);
    }
}

#[cfg(test)]
mod g251_contract_checks {
    use super::*;
    #[test]
    fn find_match_retains_existing_thread_and_unwind_contract() {
        fn contract<T: Send + Sync + std::panic::RefUnwindSafe + std::panic::UnwindSafe>(
            _: Option<T>,
        ) {
        }
        contract::<FindMatch>(None);
        let receipt = FindMatch::data_in_bytes((7_u64, 42_usize), 2..4);
        assert_eq!(receipt.data_ref::<(u64, usize)>(), Some(&(7, 42)));
        assert_eq!(
            std::panic::catch_unwind(move || receipt.byte_range()).unwrap(),
            Some(2..4)
        );
    }
}
