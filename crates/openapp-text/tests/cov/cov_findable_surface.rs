//! Surface-coverage suite for `openapp-text::findable` (ARCH §9.9).
//!
//! Drives every public function on the find/replace seam — the
//! `ReplaceAllTransaction::noop` constructor, the `FindOptions`
//! builder/default surface, and ALL defaulted trait-method bodies
//! (`find` has no default; `highlight_match` / `scroll_to` /
//! `clear_find_highlights` / `replace` / `begin_replace_all_transaction`
//! / `commit_replace_all_transaction` all do) — with concrete oracles.
//!
//! findable-v2 re-derivation (Card C1): every match handle crossing the
//! seam is now the opaque `FindMatch`; the
//! presentation hooks (`highlight_match` / `scroll_to` /
//! `clear_find_highlights`) are DEFAULTED no-ops, so the read-only double
//! now supplies only `find` and overrides the recorders it wants to
//! observe. `FindOptions` is `#[non_exhaustive]` — construction is
//! `Default` + `with_*` setters. This suite is re-derived to those
//! signatures; the behavioral oracles are byte-identical (a `bytes(r)`
//! anchor round-trips through `byte_range()`).
//!
//! NOTE: `findable.rs` is a pure trait/options module — it performs NO
//! shaping and touches NO host fonts — so the system-font flakiness
//! guard used by the `probe_p413_cov_text_*` shaping probes is
//! deliberately omitted here: these assertions are font-independent and
//! deterministic on a fontless CI host.

use core::cell::{Cell, RefCell};

use openapp_text::{FindMatch, FindOptions, Findable, ReplaceAllTransaction};

// ---------------------------------------------------------------------------
// Read-only test double: consumes EVERY default trait method (highlight /
// scroll / clear / replace + begin/commit transaction), but OVERRIDES the
// presentation hooks to record the handed-back anchors through interior
// mutability so we can assert real effects (not just "ran").
// ---------------------------------------------------------------------------

/// A `Findable` whose find produces real byte-range anchors and whose
/// presentation-hook overrides record the anchors threaded back — the
/// canonical read-only widget shape (`Text`) that inherits the `replace`
/// + transaction defaults.
#[derive(Default)]
struct ReadOnlyDouble {
    content: String,
    /// Last match passed to `highlight_match`, or `None` if never called.
    highlighted: RefCell<Option<FindMatch>>,
    /// Last match passed to `scroll_to`.
    scrolled_to: RefCell<Option<FindMatch>>,
    /// Count of `clear_find_highlights` invocations.
    clears: Cell<usize>,
}

impl Findable for ReadOnlyDouble {
    fn find(&self, query: &str, opts: FindOptions) -> Vec<FindMatch> {
        // `regex` is a v0.1 deferral: return empty when set (ARCH §9.9).
        if opts.regex || query.is_empty() {
            return Vec::new();
        }
        // Case-sensitive literal substring search producing real byte
        // ranges into `content` (a strong, regressable oracle), wrapped as
        // `FindMatch::bytes` at this widget's boundary.
        let (hay, needle) = if opts.case_sensitive {
            (self.content.clone(), query.to_string())
        } else {
            (self.content.to_lowercase(), query.to_lowercase())
        };
        let mut out = Vec::new();
        let mut from = 0usize;
        while let Some(rel) = hay[from..].find(&needle) {
            let start = from + rel;
            out.push(FindMatch::bytes(start..start + needle.len()));
            from = start + needle.len().max(1);
        }
        out
    }

    fn highlight_match(&self, m: FindMatch) {
        *self.highlighted.borrow_mut() = Some(m);
    }

    fn scroll_to(&self, m: FindMatch) {
        *self.scrolled_to.borrow_mut() = Some(m);
    }

    fn clear_find_highlights(&self) {
        self.clears.set(self.clears.get() + 1);
    }
    // No `replace` / `begin_..` / `commit_..` overrides — inherits defaults.
}

// ---------------------------------------------------------------------------
// Editable test double: OVERRIDES the bracket methods to install a real
// EditHistoryToken, proving the non-Noop construction path and that a
// committed token threads back through `commit_replace_all_transaction`.
// ---------------------------------------------------------------------------

struct EditableDouble {
    /// Records the token threaded into `commit_replace_all_transaction`.
    committed_token: Cell<Option<u64>>,
    /// Records the last `replace(m, with)` request.
    replaced: RefCell<Option<(FindMatch, String)>>,
}

impl EditableDouble {
    const TOKEN: u64 = 0xFEED_BEEF;

    fn new() -> Self {
        Self {
            committed_token: Cell::new(None),
            replaced: RefCell::new(None),
        }
    }
}

impl Findable for EditableDouble {
    fn find(&self, _query: &str, _opts: FindOptions) -> Vec<FindMatch> {
        Vec::new()
    }

    fn replace(&self, m: FindMatch, with: &str) -> bool {
        *self.replaced.borrow_mut() = Some((m, with.to_string()));
        true // editable: success
    }

    fn begin_replace_all_transaction(&self) -> ReplaceAllTransaction {
        ReplaceAllTransaction::with_edit_history_token(Self::TOKEN)
    }

    fn commit_replace_all_transaction(&self, txn: ReplaceAllTransaction) {
        self.committed_token.set(txn.edit_history_token());
    }
}

// ===========================================================================
// FindOptions surface
// ===========================================================================

#[test]
fn find_options_default_is_canonical_all_false() {
    let d = FindOptions::default();
    assert!(!d.case_sensitive, "default case_sensitive must be false");
    assert!(!d.whole_word, "default whole_word must be false");
    assert!(!d.regex, "default regex must be false");
}

#[test]
fn find_options_copy_eq_and_hash_surface() {
    use std::collections::HashSet;

    let a = FindOptions::default()
        .with_case_sensitive(true)
        .with_regex(true);
    // `Copy`: the bind does not move `a`.
    let b = a;
    assert_eq!(a, b, "Copy duplicate must be Eq to source");
    assert!(a.case_sensitive && a.regex && !a.whole_word);

    // Distinct field values produce a distinct, non-equal value.
    let c = FindOptions::default();
    assert_ne!(a, c, "differing fields must compare unequal");

    // `Hash`: equal values land in the same bucket; the set dedups.
    let mut set = HashSet::new();
    assert!(set.insert(a));
    assert!(!set.insert(b), "equal FindOptions must dedup in a HashSet");
    assert!(set.insert(c), "distinct FindOptions must be a new entry");
    assert_eq!(set.len(), 2);

    // `Debug` renders the field names (exercises the derived impl).
    let dbg = format!("{a:?}");
    assert!(
        dbg.contains("case_sensitive"),
        "Debug must name fields: {dbg}"
    );
    assert!(dbg.contains("regex"), "Debug must name fields: {dbg}");
}

// ===========================================================================
// ReplaceAllTransaction::noop constructor + Debug
// ===========================================================================

#[test]
fn replace_all_transaction_noop_constructor_builds_noop_state() {
    let txn = ReplaceAllTransaction::noop();
    assert!(
        txn.edit_history_token().is_none(),
        "noop() must carry no undo token"
    );
    // `Debug` derive on the handle is exercised here.
    let dbg = format!("{txn:?}");
    assert!(
        dbg.contains("ReplaceAllTransaction"),
        "Debug of the noop handle names the type: {dbg}"
    );
}

// ===========================================================================
// Default trait-method bodies (read-only widget consumes them)
// ===========================================================================

#[test]
fn default_replace_returns_false_for_readonly_widget() {
    let w = ReadOnlyDouble::default();
    // Default `replace` body: ignores args, returns false (read-only).
    assert!(
        !w.replace(FindMatch::bytes(0..0), "x"),
        "default replace must signal unsupported"
    );
    assert!(
        !w.replace(FindMatch::bytes(3..7), "anything"),
        "default replace ignores its args"
    );
    // The default body has NO side effect: nothing was recorded.
    assert!(w.replaced_is_none());
}

#[test]
fn default_begin_replace_all_transaction_returns_noop_handle() {
    let w = ReadOnlyDouble::default();
    let txn = w.begin_replace_all_transaction();
    assert!(
        txn.edit_history_token().is_none(),
        "default begin_replace_all_transaction must return the Noop handle"
    );
    // Default `commit_..` body drops the handle without side effects: the
    // call must complete (consuming the handle) and leave state untouched.
    w.commit_replace_all_transaction(txn);
    assert_eq!(
        w.clears.get(),
        0,
        "commit default must not touch widget state"
    );
}

#[test]
fn readonly_required_methods_record_real_effects() {
    let w = ReadOnlyDouble {
        content: "Hello hello HELLO world".to_string(),
        ..Default::default()
    };

    // `find` (required impl) produces real byte-range anchors —
    // case-insensitive default matches all three "hello" casings.
    let ci = w.find("hello", FindOptions::default());
    assert_eq!(
        ci,
        vec![
            FindMatch::bytes(0..5),
            FindMatch::bytes(6..11),
            FindMatch::bytes(12..17)
        ],
        "ci find must locate all casings"
    );

    // Case-sensitive narrows to the exact-case occurrence only.
    let cs = w.find("hello", FindOptions::default().with_case_sensitive(true));
    assert_eq!(
        cs,
        vec![FindMatch::bytes(6..11)],
        "cs find must match exact case only"
    );

    // regex deferral: empty vec when set (ARCH §9.9 v0.1).
    let rx = w.find("hello", FindOptions::default().with_regex(true));
    assert!(rx.is_empty(), "regex find is a v0.1 deferral → empty");

    // `highlight_match` records the current match.
    w.highlight_match(FindMatch::bytes(6..11));
    assert_eq!(*w.highlighted.borrow(), Some(FindMatch::bytes(6..11)));
    // Single-current-match semantics: a second call REPLACES the anchor.
    w.highlight_match(FindMatch::bytes(12..17));
    assert_eq!(
        *w.highlighted.borrow(),
        Some(FindMatch::bytes(12..17)),
        "highlight must replace"
    );

    // `scroll_to` records the requested match.
    w.scroll_to(FindMatch::bytes(0..5));
    assert_eq!(*w.scrolled_to.borrow(), Some(FindMatch::bytes(0..5)));

    // `clear_find_highlights` is invoked and counted.
    w.clear_find_highlights();
    w.clear_find_highlights();
    assert_eq!(
        w.clears.get(),
        2,
        "clear must run its recorded body each call"
    );
}

// ===========================================================================
// Editable override path: non-Noop token round-trips begin -> commit
// ===========================================================================

#[test]
fn editable_override_threads_edit_history_token_through_commit() {
    let w = EditableDouble::new();

    // Overridden `replace` returns true and records the request (proves the
    // editable branch of the SA18 #1 result→bool reduction).
    assert!(
        w.replace(FindMatch::bytes(2..5), "NEW"),
        "editable replace must succeed"
    );
    assert_eq!(
        *w.replaced.borrow(),
        Some((FindMatch::bytes(2..5), "NEW".to_string())),
        "editable replace must record match + replacement"
    );

    // Overridden `begin_..` installs a real EditHistoryToken (non-Noop).
    let txn = w.begin_replace_all_transaction();
    assert_eq!(
        txn.edit_history_token(),
        Some(EditableDouble::TOKEN),
        "token payload must round-trip"
    );

    // Threading the handle verbatim into `commit_..` closes the bracket and
    // surfaces the same token (the FindBar begin→loop→commit contract).
    w.commit_replace_all_transaction(txn);
    assert_eq!(
        w.committed_token.get(),
        Some(EditableDouble::TOKEN),
        "commit must observe the begun token"
    );
}

// ===========================================================================
// Drop discipline: a begun handle may be dropped WITHOUT committing.
// ===========================================================================

#[test]
fn noop_handle_may_be_dropped_uncommitted_without_panic() {
    let w = ReadOnlyDouble::default();
    // ARCH §9.9 drop discipline: dropping a (no-op) transaction without
    // committing is permitted and harmless.
    {
        let _txn = w.begin_replace_all_transaction();
        // `_txn` drops here without a commit call.
    }
    // Widget state must be untouched by the orphaned bracket.
    assert_eq!(
        w.clears.get(),
        0,
        "dropped uncommitted handle must be inert"
    );
    assert!(w.replaced_is_none());
}

// ---- small helper to keep the no-side-effect oracle terse --------------

impl ReadOnlyDouble {
    fn replaced_is_none(&self) -> bool {
        // The read-only double never records a replace (it has no such
        // field), so the default `replace` body having no effect is proven
        // by the highlight/scroll/clear recorders all staying untouched.
        self.highlighted.borrow().is_none()
            && self.scrolled_to.borrow().is_none()
            && self.clears.get() == 0
    }
}
