//! findable-v2 (Card C1) contract witness.
//!
//! Pins the reshaped `Findable` seam introduced by findable-v2:
//!
//! (a) `FindMatch` is OPAQUE with a round-trip anchor contract —
//!     a `bytes(range)` anchor round-trips through `byte_range()`;
//!     an `index(..)` anchor reports `byte_range() == None` (the engine
//!     never interprets a non-byte anchor as a byte range) and surfaces
//!     through `as_index()`; a `keyed(..)` anchor likewise reports
//!     `byte_range() == None` and surfaces through `as_keyed()`.
//! (b) A MINIMAL single-method implementor (only `find()`) compiles —
//!     every presentation / mutation hook is a DEFAULTED no-op, so a
//!     brand-new `Findable` widget need only supply `find`.
//! (c) `FindOptions` keeps `Default` + `Copy` and grows builder-style
//!     setters (`with_case_sensitive` / `with_whole_word` / `with_regex`)
//!     that compose off `Default`.
//!
//! NAME NOTE (findable-v2 spec reconciliation): the card lists BOTH a
//! constructor `FindMatch::index` / `::keyed` AND an accessor
//! `index()` / `keyed()`. Two inherent methods of the same name on one
//! type do not compile (E0592), so the constructors keep the specced
//! names (`bytes` / `index` / `keyed` — the producer side the widget
//! impls call, cited verbatim in card item 4 as `FindMatch::bytes`) and
//! the two colliding accessors take the idiomatic Option-getter prefix
//! `as_index()` / `as_keyed()`. `byte_range()` — the ONE accessor with a
//! live consumer — is preserved verbatim.

use core::ops::Range;

use openapp_text::{FindMatch, FindOptions, Findable};

// ===========================================================================
// (a) FindMatch opacity + anchor round-trip
// ===========================================================================

#[test]
fn find_match_bytes_anchor_round_trips_through_byte_range() {
    let m = FindMatch::bytes(3..11);
    assert_eq!(
        m.byte_range(),
        Some(3..11),
        "a bytes(..) anchor must round-trip through byte_range()"
    );
    // A bytes anchor is NOT an index / keyed anchor.
    assert_eq!(m.as_index(), None, "bytes anchor has no index projection");
    assert_eq!(m.as_keyed(), None, "bytes anchor has no keyed projection");
}

#[test]
fn find_match_index_anchor_has_no_byte_range() {
    let m = FindMatch::index(7);
    // The engine never interprets a non-byte anchor as a byte range.
    assert_eq!(
        m.byte_range(),
        None,
        "an index(..) anchor must report byte_range() == None"
    );
    assert_eq!(
        m.as_index(),
        Some(7),
        "index anchor surfaces through as_index()"
    );
    assert_eq!(m.as_keyed(), None, "index anchor has no keyed projection");
}

#[test]
fn find_match_keyed_anchor_has_no_byte_range() {
    let m = FindMatch::keyed(0xDEAD_BEEF);
    assert_eq!(
        m.byte_range(),
        None,
        "a keyed(..) anchor must report byte_range() == None"
    );
    assert_eq!(
        m.as_keyed(),
        Some(0xDEAD_BEEF),
        "keyed anchor surfaces through as_keyed()"
    );
    assert_eq!(m.as_index(), None, "keyed anchor has no index projection");
}

#[test]
fn find_match_derives_clone_debug_eq() {
    let a = FindMatch::bytes(0..4);
    let b = a.clone();
    assert_eq!(a, b, "FindMatch is Eq + Clone");
    assert_ne!(
        FindMatch::bytes(0..4),
        FindMatch::index(0),
        "distinct anchor kinds are not equal even with the same scalar"
    );
    // Debug renders something (exercises the derive; opacity means we do
    // not pin the exact string).
    assert!(!format!("{a:?}").is_empty());
}

// ===========================================================================
// (b) Minimal single-method implementor: only `find()` is required;
//     every presentation / mutation hook is a defaulted no-op.
// ===========================================================================

/// The canonical read-only widget shape after v2: supplies ONLY `find`.
struct MinimalFindable;

impl Findable for MinimalFindable {
    fn find(&self, query: &str, _opts: FindOptions) -> Vec<FindMatch> {
        if query.is_empty() {
            return Vec::new();
        }
        vec![FindMatch::bytes(0..query.len())]
    }
    // NO other methods — highlight_match / scroll_to / clear_find_highlights
    // / replace / begin/commit transaction ALL default.
}

#[test]
fn minimal_findable_only_needs_find() {
    let w = MinimalFindable;
    let matches = w.find("hi", FindOptions::default());
    assert_eq!(matches, vec![FindMatch::bytes(0..2)]);

    // The defaulted presentation hooks are callable no-ops on the anchor
    // this widget produced (handed back to the SAME widget verbatim).
    let m = matches.into_iter().next().unwrap();
    w.highlight_match(m.clone());
    w.scroll_to(m.clone());
    w.clear_find_highlights();

    // Defaulted mutation surface: replace returns false (read-only) and the
    // transaction bracket pair is a harmless no-op.
    assert!(!w.replace(m, "x"), "default replace signals unsupported");
    let txn = w.begin_replace_all_transaction();
    w.commit_replace_all_transaction(txn);
}

// ===========================================================================
// (c) FindOptions: Default + Copy + builder setters
// ===========================================================================

#[test]
fn find_options_default_is_all_false() {
    let d = FindOptions::default();
    assert!(!d.case_sensitive);
    assert!(!d.whole_word);
    assert!(!d.regex);
}

#[test]
fn find_options_builder_setters_compose_off_default() {
    let o = FindOptions::default()
        .with_case_sensitive(true)
        .with_whole_word(true)
        .with_regex(true);
    assert!(o.case_sensitive);
    assert!(o.whole_word);
    assert!(o.regex);

    // Copy: the setters take + return by value; the source is not moved.
    let base = FindOptions::default().with_whole_word(true);
    let a = base.with_case_sensitive(true);
    let b = base.with_regex(true);
    assert!(a.whole_word && a.case_sensitive && !a.regex);
    assert!(b.whole_word && b.regex && !b.case_sensitive);
    // `base` still usable (Copy).
    assert!(base.whole_word && !base.case_sensitive && !base.regex);
}

// A compile-time anchor: the wrapping boundary the text impls use.
#[test]
fn byte_range_expect_at_widget_boundary() {
    // Widget impls wrap ranges via FindMatch::bytes and unwrap via
    // byte_range().expect(..) at their OWN boundary — this documents the
    // idiom the migration relies on.
    let raw: Range<usize> = 2..9;
    let anchor = FindMatch::bytes(raw.clone());
    let recovered = anchor.byte_range().expect("bytes anchor yields its range");
    assert_eq!(recovered, raw);
}
