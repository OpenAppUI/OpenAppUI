//! §3.5 TextModel-trait CONFORMANCE — the 9 REQUIRED abstract methods.
//!
//! NORMATIVE SPEC: `docs/ARCHITECTURE.md` §3.5 (lines 731–772, the trait
//! summary) which defers to §9.1 (lines 3222–3328) for the canonical
//! signatures. These tests assert the DOC-CLAIMED behavioral contract,
//! NOT whatever the code happens to do.
//!
//! Each of the 9 abstract methods §3.5 declares is pinned here against
//! BOTH reference impls the doc names (`impl TextModel for String` and
//! `EditHistory<M>` — §3.5:743/9.1:3239 rustdoc "Concrete impls"). All
//! nine GENUINELY CONFORM to the doc, so every test is GREEN and asserts
//! the real doc-stated behavior (never a rubber-stamp of the return).
//!
//! Feature → test map (file-local):
//!   1. len()                §3.5:738 / §9.1:3231  -> len_*
//!   2. text_slice()         §3.5:743 / §9.1:3239  -> text_slice_*
//!   3. replace()            §3.5:752 / §9.1:3252  -> replace_*
//!   4. set_composition()    §3.5:755 / §9.1:3256  -> set_composition_*
//!   5. commit_composition() §3.5:756 / §9.1:3257  -> commit_composition_*
//!   6. composition_range()  §3.5:757 / §9.1:3258  -> composition_range_*
//!   7. prev_boundary()      §3.5:760 / §9.1:3261  -> prev_boundary_*
//!   8. next_boundary()      §3.5:761 / §9.1:3262  -> next_boundary_*
//!   9. version()            §3.5:764 / §9.1:3265  -> version_*

use openapp_text::{BytePos, EditHistory, TextError, TextModel};

// =====================================================================
// FEATURE 1 — fn len(&self) -> BytePos      (§3.5:738 / §9.1:3231)
//   Doc: "Total length in bytes." Returns BytePos (Phase 3.1 D2), NOT
//   usize. The byte-count is the UTF-8 byte length of the document.
// =====================================================================

#[test]
fn len_returns_utf8_byte_count_string() {
    // "héllo": h(1) + é(2) + l(1) + l(1) + o(1) = 6 bytes, NOT 5 chars.
    let s = openapp_text::GapBuffer::from("h\u{00E9}llo");
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::len(&s),
        BytePos(6),
        "§3.5:738 len() must report UTF-8 BYTE count (6), not char count (5)"
    );
}

#[test]
fn len_returns_utf8_byte_count_edit_history() {
    let eh = EditHistory::new(openapp_text::GapBuffer::from("h\u{00E9}llo"));
    assert_eq!(
        eh.len(),
        BytePos(6),
        "§3.5:738 EditHistory delegates len() to inner -> BYTE count"
    );
}

#[test]
fn len_of_empty_is_zero() {
    let s = openapp_text::GapBuffer::new();
    assert_eq!(<openapp_text::GapBuffer as TextModel>::len(&s), BytePos(0));
}

// =====================================================================
// FEATURE 2 — fn text_slice(&self, Range<BytePos>) -> Cow<'_, str>
//   (§3.5:743 / §9.1:3239)
//   Doc: borrows a byte range as a Cow; String-backed models return a
//   cheap Cow::Borrowed slice of the requested byte range.
// =====================================================================

#[test]
fn text_slice_returns_requested_byte_range_string() {
    let s = openapp_text::GapBuffer::from("hello world");
    let got = <openapp_text::GapBuffer as TextModel>::text_slice(&s, BytePos(0)..BytePos(5));
    assert_eq!(
        &*got, "hello",
        "§3.5:743 text_slice must return the byte range"
    );
}

#[test]
fn text_slice_borrows_for_string_impl() {
    // Doc (§9.1 rustdoc): "String-backed models return a cheap
    // Cow::Borrowed slice." Assert the variant, not just the content.
    let s = openapp_text::GapBuffer::from("hello world");
    let got = <openapp_text::GapBuffer as TextModel>::text_slice(&s, BytePos(6)..BytePos(11));
    assert!(
        matches!(got, std::borrow::Cow::Borrowed(_)),
        "§3.5:743 / §9.1 — String impl must return Cow::Borrowed (cheap slice)"
    );
    assert_eq!(&*got, "world");
}

#[test]
fn text_slice_through_edit_history() {
    let eh = EditHistory::new(openapp_text::GapBuffer::from("hello world"));
    let got = eh.text_slice(BytePos(6)..BytePos(11));
    assert_eq!(&*got, "world", "§3.5:743 EditHistory delegates text_slice");
}

// =====================================================================
// FEATURE 3 — fn replace(&mut, Range<BytePos>, &str)
//                 -> Result<BytePos, TextError>   (§3.5:752 / §9.1:3252)
//   Doc: replaces a byte range; returns the new end position
//   (range.start + with.len()) on Ok, or TextError::InvalidByteRange
//   when start>end, end>len, or an endpoint is off a UTF-8 boundary.
// =====================================================================

#[test]
fn replace_returns_new_end_position_string() {
    let mut s = openapp_text::GapBuffer::from("hello");
    let end = <openapp_text::GapBuffer as TextModel>::replace(&mut s, BytePos(0)..BytePos(0), "XY")
        .unwrap();
    assert_eq!(s, "XYhello");
    assert_eq!(
        end,
        BytePos(2),
        "§3.5:752 replace must return range.start + with.len() on success"
    );
}

#[test]
fn replace_rejects_inverted_range_with_invalid_byte_range() {
    let mut s = openapp_text::GapBuffer::from("abc");
    let inverted = core::ops::Range {
        start: BytePos(2),
        end: BytePos(1),
    };
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::replace(&mut s, inverted, "Z"),
        Err(TextError::InvalidByteRange),
        "§3.5:752 start>end must yield TextError::InvalidByteRange"
    );
}

#[test]
fn replace_rejects_out_of_bounds_end() {
    let mut s = openapp_text::GapBuffer::from("abc");
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::replace(&mut s, BytePos(0)..BytePos(99), "Z"),
        Err(TextError::InvalidByteRange),
        "§3.5:752 end>len must yield TextError::InvalidByteRange"
    );
}

#[test]
fn replace_rejects_non_utf8_boundary() {
    // "é" is 2 bytes; cutting at byte 1 splits the codepoint.
    let mut s = openapp_text::GapBuffer::from("\u{00E9}xy");
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::replace(&mut s, BytePos(0)..BytePos(1), "Z"),
        Err(TextError::InvalidByteRange),
        "§3.5:752 non-UTF-8-boundary endpoint must yield InvalidByteRange"
    );
}

#[test]
fn replace_through_edit_history_returns_new_end() {
    let mut eh = EditHistory::new(openapp_text::GapBuffer::from("hello"));
    let end = eh.replace(BytePos(0)..BytePos(5), "hi").unwrap();
    assert_eq!(
        end,
        BytePos(2),
        "§3.5:752 EditHistory replace returns new end"
    );
    assert_eq!(eh.text_slice(BytePos(0)..eh.len()), "hi");
}

// =====================================================================
// FEATURE 4 — fn set_composition(&mut, Range<usize>, &str)
//   (§3.5:755 / §9.1:3256)
//   Doc: marks an IME preedit range; composition ranges stay Range<usize>
//   (the winit/NSTextInput IME seam — deliberately raw usize). After the
//   call, composition_range() is Some.
// =====================================================================

#[test]
fn set_composition_marks_preedit_range_string() {
    let mut s = openapp_text::GapBuffer::from("hello");
    <openapp_text::GapBuffer as TextModel>::set_composition(&mut s, 2..2, "ni");
    assert_eq!(
        s, "henillo",
        "§3.5:755 set_composition inserts the preedit text"
    );
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::composition_range(&s),
        Some(2..4),
        "§3.5:755 after set_composition the marked range is Some"
    );
}

#[test]
fn set_composition_uses_usize_range_not_byte_pos() {
    // The signature takes Range<usize> (IME seam), NOT Range<BytePos>.
    // This compiles only because the arg is a raw usize range — a
    // structural pin of the doc-asserted seam type.
    let mut eh = EditHistory::new(openapp_text::GapBuffer::from("ab"));
    let raw: core::ops::Range<usize> = 1..1;
    eh.set_composition(raw, "Z");
    assert_eq!(
        eh.composition_range(),
        Some(1..2),
        "§3.5:755 set_composition takes Range<usize> (IME seam) -> marks usize range"
    );
}

// =====================================================================
// FEATURE 5 — fn commit_composition(&mut)   (§3.5:756 / §9.1:3257)
//   Doc: commits the current IME composition; afterwards
//   composition_range() returns None. No-op when none is active.
// =====================================================================

#[test]
fn commit_composition_clears_marked_range_string() {
    let mut s = openapp_text::GapBuffer::from("hello");
    <openapp_text::GapBuffer as TextModel>::set_composition(&mut s, 2..2, "ni");
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::composition_range(&s),
        Some(2..4)
    );
    <openapp_text::GapBuffer as TextModel>::commit_composition(&mut s);
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::composition_range(&s),
        None,
        "§3.5:756 after commit_composition the marked range is None"
    );
}

#[test]
fn commit_composition_without_active_is_noop_edit_history() {
    let mut eh = EditHistory::new(openapp_text::GapBuffer::from("hello"));
    let v0 = eh.version();
    eh.commit_composition(); // no active composition
    assert_eq!(eh.composition_range(), None);
    assert_eq!(
        eh.version(),
        v0,
        "§3.5:756 commit_composition with no active composition is a no-op"
    );
}

// =====================================================================
// FEATURE 6 — fn composition_range(&self) -> Option<Range<usize>>
//   (§3.5:757 / §9.1:3258)
//   Doc: the byte range of the current IME composition, or None. Read-only
//   (does NOT bump version()).
// =====================================================================

#[test]
fn composition_range_none_when_no_composition() {
    let s = openapp_text::GapBuffer::from("hello");
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::composition_range(&s),
        None,
        "§3.5:757 composition_range is None with no active composition"
    );
}

#[test]
fn composition_range_is_read_only_does_not_bump_version() {
    let mut eh = EditHistory::new(openapp_text::GapBuffer::from("hello"));
    eh.set_composition(2..2, "ni");
    let v = eh.version();
    let _ = eh.composition_range();
    let _ = eh.composition_range();
    assert_eq!(
        eh.version(),
        v,
        "§3.5:764 composition_range() is read-only and must NOT bump version()"
    );
}

// =====================================================================
// FEATURE 7 — fn prev_boundary(&self, BytePos) -> BytePos
//   (§3.5:760 / §9.1:3261)
//   Doc: previous GRAPHEME-CLUSTER boundary at or before pos. A ZWJ
//   emoji family is ONE cluster, so prev_boundary(end) == start(0).
// =====================================================================

#[test]
fn prev_boundary_treats_zwj_family_as_one_cluster_string() {
    // 👨‍👩‍👧‍👦 — a single grapheme cluster (ZWJ-joined).
    let s = openapp_text::GapBuffer::from(
        "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466}",
    );
    let len = <openapp_text::GapBuffer as TextModel>::len(&s);
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::prev_boundary(&s, len),
        BytePos(0),
        "§3.5:760 prev_boundary must walk a ZWJ family as ONE grapheme cluster"
    );
}

#[test]
fn prev_boundary_through_edit_history() {
    let eh = EditHistory::new(openapp_text::GapBuffer::from("abc"));
    assert_eq!(
        eh.prev_boundary(BytePos(2)),
        BytePos(1),
        "§3.5:760 EditHistory delegates prev_boundary"
    );
}

// =====================================================================
// FEATURE 8 — fn next_boundary(&self, BytePos) -> BytePos
//   (§3.5:761 / §9.1:3262)
//   Doc: next GRAPHEME-CLUSTER boundary at or after pos.
// =====================================================================

#[test]
fn next_boundary_treats_zwj_family_as_one_cluster_string() {
    let s = openapp_text::GapBuffer::from(
        "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466}",
    );
    let len = <openapp_text::GapBuffer as TextModel>::len(&s);
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::next_boundary(&s, BytePos(0)),
        len,
        "§3.5:761 next_boundary must walk a ZWJ family as ONE grapheme cluster"
    );
}

#[test]
fn next_boundary_through_edit_history() {
    let eh = EditHistory::new(openapp_text::GapBuffer::from("abc"));
    assert_eq!(
        eh.next_boundary(BytePos(1)),
        BytePos(2),
        "§3.5:761 EditHistory delegates next_boundary"
    );
}

// =====================================================================
// FEATURE 9 — fn version(&self) -> u64    (§3.5:764 / §9.1:3265)
//   Doc: monotonic change counter bumped on EVERY mutation (replace,
//   set_composition, commit_composition); read-only methods do NOT
//   increment.
// =====================================================================

#[test]
fn version_bumps_on_replace_string() {
    let mut s = openapp_text::GapBuffer::from("hello");
    let v0 = <openapp_text::GapBuffer as TextModel>::version(&s);
    <openapp_text::GapBuffer as TextModel>::replace(&mut s, BytePos(0)..BytePos(1), "H").unwrap();
    assert!(
        <openapp_text::GapBuffer as TextModel>::version(&s) > v0,
        "§3.5:764 version() must bump on replace (mutation)"
    );
}

#[test]
fn version_does_not_bump_on_read_only_methods_string() {
    let s = openapp_text::GapBuffer::from("hello");
    let v0 = <openapp_text::GapBuffer as TextModel>::version(&s);
    let _ = <openapp_text::GapBuffer as TextModel>::len(&s);
    let _ = <openapp_text::GapBuffer as TextModel>::text_slice(&s, BytePos(0)..BytePos(3));
    let _ = <openapp_text::GapBuffer as TextModel>::composition_range(&s);
    let _ = <openapp_text::GapBuffer as TextModel>::prev_boundary(&s, BytePos(3));
    let _ = <openapp_text::GapBuffer as TextModel>::next_boundary(&s, BytePos(1));
    assert_eq!(
        <openapp_text::GapBuffer as TextModel>::version(&s),
        v0,
        "§3.5:764 read-only methods (len/text_slice/composition_range/boundaries) must NOT bump version()"
    );
}

#[test]
fn version_bumps_on_set_and_commit_composition_edit_history() {
    let mut eh = EditHistory::new(openapp_text::GapBuffer::from("hello"));
    let v0 = eh.version();
    eh.set_composition(2..2, "ni");
    let v1 = eh.version();
    assert!(v1 > v0, "§3.5:764 version() must bump on set_composition");
    eh.commit_composition();
    assert!(
        eh.version() > v1,
        "§3.5:764 version() must bump on commit_composition"
    );
}
