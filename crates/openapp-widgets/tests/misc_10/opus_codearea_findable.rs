//! CodeArea **Findable** subsystem gates (find / highlight / scroll_to /
//! replace / clear + Replace-All transaction + the find-yellow band).
//!
//! Drives the REAL production path: every find/replace call reaches the
//! `impl Findable for CodeArea<M>` (findable_impls.rs) through the arena's
//! `as_findable()` bridge — the same funnel the ⌘F FindBar uses — not a
//! direct static method call. Two existing gates in
//! `code_area_scaffold_shipgate.rs`
//! (`findable_find_highlight_replace_and_scroll` +
//! `findable_scroll_to_brings_offscreen_match_into_view_without_moving_caret`)
//! cover the happy path; this file adds the option matrix, boundary /
//! multibyte / overlap ordering, offset-freshness after length-changing
//! replaces, the Replace-All ⇒ ONE-undo transaction (with an unbracketed
//! negative control), the read-only rejection, and the stale-band pin.
//!
//! Test files cannot import each other, so the harness helpers below are
//! COPIED from the donor gate (`code_area_scaffold_shipgate.rs`): buffer(),
//! line_y(), key(), WIN, LH, region_has_pixel_like(), is_find_yellow().

use std::cell::RefCell;

use openapp_geo::{Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, WidgetId, WindowId};
use openapp_text::{EditHistory, TextModel};
use openapp_widget::{FindOptions, Findable, WidgetApp};
use openapp_widgets::{code_area_shared, CodeArea};

const WIN: Size = Size {
    width: 900.0,
    height: 600.0,
};
/// The widget's line grid: `font_size 13 × 1.5`.
const LH: f32 = 13.0 * 1.5;

/// Line-0-centered y for line `n`.
fn line_y(n: usize) -> f32 {
    (n as f32 + 0.5) * LH
}

fn buffer(lines: usize) -> String {
    (0..lines)
        .map(|i| format!("line {i} of the demo buffer"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Build a harness over an already-constructed CodeArea, returning the
/// harness + the root widget id (the arena handle for `with_findable`).
fn build<M: TextModel + 'static>(area: CodeArea<M>) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    let mut h = {
        let __w606_mount_app = WidgetApp::new({
            let cell = RefCell::new(Some(area));
            move || WidgetApp::root(cell.borrow_mut().take().expect("built once"))
        });
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let root = h.app().runtime(WindowId::MAIN).unwrap().root().unwrap();
    (h, root)
}

/// Reach the CodeArea's `&dyn Findable` view through the arena — the exact
/// funnel the FindBar uses (bridge downcast in findable_impls.rs), not a
/// static call on the concrete type.
fn with_findable<R>(
    h: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
    f: impl FnOnce(&dyn Findable) -> R,
) -> R {
    let runtime = h.app().runtime(WindowId::MAIN).unwrap();
    let arena = runtime.arena();
    let w = arena.get(root).unwrap();
    let fnd = w.as_findable().expect("CodeArea is findable");
    f(fnd)
}

/// Byte ranges of every match, in the order `find` returned them.
fn find_ranges(
    h: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
    q: &str,
    opts: FindOptions,
) -> Vec<core::ops::Range<usize>> {
    with_findable(h, root, |f| {
        f.find(q, opts)
            .into_iter()
            .map(|m| m.byte_range().unwrap())
            .collect()
    })
}

/// The find band as it lands on screen: `defaults::find_highlight` composited
/// over the editor ground (`defaults::code_area(..).background`) of the
/// light harness theme — COMPUTED from the token (card w3-04 moved the band
/// from a private yellow to the `warning` role), so a retune moves the probe
/// with it. Matches within a small tolerance, which excludes the selection
/// blue and the plain ground.
fn is_find_yellow(p: [u8; 4]) -> bool {
    let theme = openapp_style::Theme::light();
    let band = openapp_style::defaults::find_highlight(&theme);
    let ground = openapp_style::defaults::code_area(&theme).background;
    let a = band.a() as f32 / 255.0;
    let over = |b: u8, g: u8| (b as f32 * a + g as f32 * (1.0 - a)).round() as i16;
    let want = [
        over(band.r(), ground.r()),
        over(band.g(), ground.g()),
        over(band.b(), ground.b()),
    ];
    (0..3).all(|i| (p[i] as i16 - want[i]).abs() <= 6)
}

/// Leftmost x on any scanline holding a find-yellow pixel, `None` if the
/// band is absent.
fn leftmost_find_yellow(
    h: &mut HeadlessHarness<WidgetApp>,
    (x0, x1): (u32, u32),
    (y0, y1): (u32, u32),
) -> Option<u32> {
    (x0..x1).find(|&x| (y0..y1).any(|y| is_find_yellow(h.pixel_at(x, y))))
}

fn any_find_yellow(h: &mut HeadlessHarness<WidgetApp>) -> bool {
    (0..600u32).step_by(3).any(|y| {
        (24..500u32)
            .step_by(3)
            .any(|x| is_find_yellow(h.pixel_at(x, y)))
    })
}

// ─────────────────────────────────────────────────────────────────────
// Options matrix
// ─────────────────────────────────────────────────────────────────────

#[test]
fn find_case_sensitivity_option_toggles_ascii_case_fold() {
    // FindOptions::case_sensitive. Default (false) folds ASCII case, so an
    // upper-case query hits the lower-case buffer; opting in makes it exact.
    // REDs if find_in's `!case_sensitive` ASCII lowercase branch
    // (findable_impls.rs) is dropped.
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(5)));
    let (h, root) = build(code_area_shared(model));

    let insensitive = find_ranges(&h, root, "LINE", FindOptions::default());
    assert_eq!(
        insensitive.len(),
        5,
        "case-insensitive default: 'LINE' matches every 'line'"
    );

    let sensitive = find_ranges(
        &h,
        root,
        "LINE",
        FindOptions::default().with_case_sensitive(true),
    );
    assert!(
        sensitive.is_empty(),
        "case-sensitive: upper-case 'LINE' matches no lower-case 'line'"
    );

    // Negative control: the exact-case query still hits under the sensitive
    // flag — proving the empty result above is case discrimination, not a
    // broken search.
    let exact = find_ranges(
        &h,
        root,
        "line",
        FindOptions::default().with_case_sensitive(true),
    );
    assert_eq!(
        exact.len(),
        5,
        "case-sensitive: exact-case 'line' still matches"
    );
}

#[test]
fn whole_word_option_excludes_adjacent_alphanumerics() {
    // FindOptions::whole_word. "cat" is a whole word only when not glued to
    // an alphanumeric on either side. REDs if whole_word_search's boundary
    // filter is bypassed.
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(
        "cat cats scatter cat_cat cat",
    ));
    let (h, root) = build(code_area_shared(model.clone()));
    let text = model.borrow().to_string();

    let all = find_ranges(&h, root, "cat", FindOptions::default());
    assert_eq!(
        all.len(),
        6,
        "substring 'cat' appears 6× (cat, cats, scatter, cat_cat×2, cat)"
    );

    let words = find_ranges(
        &h,
        root,
        "cat",
        FindOptions::default().with_whole_word(true),
    );
    // Whole words: the leading "cat" (0..3) and the trailing "cat" only.
    // "cats" (trailing s), "scatter" (both sides), "cat_cat" (`_` is a word
    // byte) are all rejected.
    assert_eq!(
        words.len(),
        2,
        "only the two free-standing 'cat' tokens are whole words"
    );
    assert_eq!(&text[words[0].clone()], "cat");
    assert_eq!(words[0].start, 0, "the first whole word is at byte 0");
    assert_eq!(
        words[1].end,
        text.len(),
        "the last whole word ends at the buffer end"
    );
}

#[test]
fn empty_query_returns_no_matches() {
    // The empty-needle guard (substring_search) must not mint a zero-width
    // match per byte. REDs if that guard is removed (N+1 phantom matches).
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(3)));
    let (h, root) = build(code_area_shared(model));
    assert!(find_ranges(&h, root, "", FindOptions::default()).is_empty());
}

// ─────────────────────────────────────────────────────────────────────
// Boundary + multibyte + overlap ordering
// ─────────────────────────────────────────────────────────────────────

#[test]
fn match_at_byte_zero_and_at_buffer_end() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(3)));
    let len = model.borrow().to_string().len();
    let (h, root) = build(code_area_shared(model));

    let head = find_ranges(&h, root, "line", FindOptions::default());
    assert_eq!(head[0], 0..4, "the first match anchors at byte 0");

    let tail = find_ranges(&h, root, "buffer", FindOptions::default());
    let last = tail.last().expect("'buffer' matches");
    assert_eq!(
        last.end, len,
        "the final match's end lands exactly on the buffer length"
    );
}

#[test]
fn multibyte_query_accent_and_emoji_yield_scalar_aligned_byte_ranges() {
    // "é" is 2 UTF-8 bytes, "😀" is 4. Every returned range must be a valid
    // scalar boundary (slicing must not panic) and carry the query's byte
    // length. REDs if a match offset were computed in chars/columns.
    let text = String::from("café résumé 😀 café");
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(text.clone()));
    let (h, root) = build(code_area_shared(model));

    let accents = find_ranges(&h, root, "é", FindOptions::default());
    assert_eq!(accents.len(), 4, "café + résumé(×2) + café = four é");
    for r in &accents {
        assert_eq!(r.len(), "é".len(), "each é match spans exactly 2 bytes");
        assert_eq!(
            &text[r.clone()],
            "é",
            "the range slices out exactly 'é' (scalar boundary)"
        );
    }
    // Ranges are strictly ascending (document order).
    assert!(
        accents.windows(2).all(|w| w[0].start < w[1].start),
        "matches in document order"
    );

    let emoji = find_ranges(&h, root, "😀", FindOptions::default());
    assert_eq!(emoji.len(), 1);
    assert_eq!(
        emoji[0].len(),
        "😀".len(),
        "the emoji match spans its 4 bytes"
    );
    assert_eq!(&text[emoji[0].clone()], "😀");
}

#[test]
fn overlapping_candidates_are_returned_non_overlapping_in_document_order() {
    // Substring search is non-overlapping (str::match_indices semantics):
    // "aa" over "aaaa" yields 0..2 and 2..4, NOT 0,1,2. Pins that contract.
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from("aaaa"));
    let (h, root) = build(code_area_shared(model));
    let m = find_ranges(&h, root, "aa", FindOptions::default());
    assert_eq!(
        m,
        vec![0..2, 2..4],
        "non-overlapping matches, earliest first"
    );

    // "aba" over "ababa": the second candidate (bytes 2..5) overlaps the
    // first (0..3), so match_indices skips it — one match only.
    let model2 = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from("ababa"));
    let (h2, root2) = build(code_area_shared(model2));
    assert_eq!(
        find_ranges(&h2, root2, "aba", FindOptions::default()),
        vec![0..3],
        "an overlapping second candidate is not returned"
    );
}

// ─────────────────────────────────────────────────────────────────────
// Replace + offset freshness
// ─────────────────────────────────────────────────────────────────────

#[test]
fn replace_with_longer_text_then_a_second_find_sees_fresh_offsets() {
    // Replace shifts every following byte; a re-find must report the NEW
    // offsets, not the stale ones. REDs if replace bypassed the model splice.
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from("cat cat cat"));
    let (h, root) = build(code_area_shared(model.clone()));

    // Replace the FIRST "cat" (0..3) with a longer word.
    let ok = with_findable(&h, root, |f| {
        let m = f.find("cat", FindOptions::default()).remove(0);
        f.replace(m, "elephant")
    });
    assert!(ok, "replace succeeds on the editable String model");
    assert_eq!(*model.borrow(), "elephant cat cat");

    // Second find: the remaining two "cat"s are at their fresh (shifted)
    // offsets, not the original 4 & 8.
    let again = find_ranges(&h, root, "cat", FindOptions::default());
    assert_eq!(
        again,
        vec![9..12, 13..16],
        "re-find reflects the +5-byte insertion"
    );
}

#[test]
fn replace_with_shorter_text_then_a_second_find_sees_fresh_offsets() {
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from("cat cat cat"));
    let (h, root) = build(code_area_shared(model.clone()));

    let ok = with_findable(&h, root, |f| {
        let m = f.find("cat", FindOptions::default()).remove(0);
        f.replace(m, "x") // shorter
    });
    assert!(ok);
    assert_eq!(*model.borrow(), "x cat cat");

    let again = find_ranges(&h, root, "cat", FindOptions::default());
    assert_eq!(
        again,
        vec![2..5, 6..9],
        "re-find reflects the -2-byte deletion"
    );
}

// ─────────────────────────────────────────────────────────────────────
// Replace-All transaction ⇒ ONE undo (EditHistory)
// ─────────────────────────────────────────────────────────────────────

#[test]
fn replace_all_via_transaction_collapses_into_one_undo_that_restores_everything() {
    // The SA23 Fix-3 contract: begin_replace_all_transaction opens ONE
    // EditHistory<openapp_text::GapBuffer> undo bracket around the whole right-to-left replace
    // loop, so a single undo reverts every replacement. The unbracketed
    // control below proves the bracket is load-bearing.
    //
    // REDs if begin_/commit_replace_all_transaction stop downcasting to
    // EditHistory<openapp_text::GapBuffer> (fall through to Noop): undo_depth would be N.
    let original = String::from("cat cat cat cat");
    let model = openapp_text::SharedTextModel::new(EditHistory::new(
        openapp_text::GapBuffer::from(original.clone()),
    ));
    let (h, root) = build(code_area_shared(model.clone()));
    assert_eq!(model.borrow().undo_depth(), 0, "clean history at start");

    with_findable(&h, root, |f| {
        let txn = f.begin_replace_all_transaction();
        // Right-to-left keeps the earlier (lower) offsets valid across the
        // length-changing edits — the FindBar's own Replace-All order.
        let matches = f.find("cat", FindOptions::default());
        for m in matches.into_iter().rev() {
            assert!(f.replace(m, "DOG"), "each in-range replace succeeds");
        }
        f.commit_replace_all_transaction(txn);
    });

    assert_eq!(
        model.borrow().inner(),
        "DOG DOG DOG DOG",
        "all four replaced"
    );
    assert_eq!(
        model.borrow().undo_depth(),
        1,
        "the four replacements collapse into ONE undo transaction"
    );

    // ONE undo restores the pre-Replace-All buffer byte-for-byte.
    model.borrow_mut().try_undo();
    assert_eq!(
        model.borrow().inner(),
        &original,
        "a single undo reverts the whole Replace-All"
    );

    // Negative control: the SAME edits WITHOUT the transaction bracket push
    // one undo entry PER replace — proving the bracket above did the work.
    let model2 = openapp_text::SharedTextModel::new(EditHistory::new(
        openapp_text::GapBuffer::from("cat cat cat cat"),
    ));
    let (h2, root2) = build(code_area_shared(model2.clone()));
    with_findable(&h2, root2, |f| {
        let matches = f.find("cat", FindOptions::default());
        for m in matches.into_iter().rev() {
            f.replace(m, "DOG");
        }
    });
    assert_eq!(
        model2.borrow().undo_depth(),
        4,
        "unbracketed replaces record FOUR separate undo entries (control)"
    );
}

// ─────────────────────────────────────────────────────────────────────
// Read-only rejection
// ─────────────────────────────────────────────────────────────────────

#[test]
fn replace_on_a_read_only_code_area_returns_false_and_leaves_the_model_untouched() {
    // read_only mode rejects the Findable replace path (replace_for_findable
    // early-returns Err ⇒ is_ok() == false) while find still works.
    // REDs if the `if self.read_only { return Err(()) }` guard is removed.
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from("cat cat cat"));
    let (h, root) = build(code_area_shared(model.clone()).read_only(true));

    let (found, replaced) = with_findable(&h, root, |f| {
        let matches = f.find("cat", FindOptions::default());
        let n = matches.len();
        let m = matches.into_iter().next().unwrap();
        (n, f.replace(m, "DOG"))
    });
    assert_eq!(found, 3, "find still works on a read-only widget");
    assert!(!replaced, "replace returns false in read-only mode");
    assert_eq!(
        *model.borrow(),
        "cat cat cat",
        "the model is untouched by the rejected replace"
    );
}

// ─────────────────────────────────────────────────────────────────────
// Paint: scroll_to offscreen → highlight paints the find-yellow band →
// clear erases it. Alpha-aware yellow probe.
// ─────────────────────────────────────────────────────────────────────

#[test]
fn scroll_to_offscreen_match_paints_the_find_band_and_clear_erases_it() {
    // A match on the LAST line of a 400-line buffer is far below the fold.
    // scroll_to must bring it on-screen so the highlight_match band actually
    // paints; clear_find_highlights erases it. REDs if
    // scroll_match_into_view_for_findable no-ops, or the find-band paint
    // branch (code_area.rs) is dropped.
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(400)));
    let (mut h, root) = build(code_area_shared(model.clone()));

    // Precondition: nothing yellow before we highlight.
    assert!(!any_find_yellow(&mut h), "no find band before highlight");

    with_findable(&h, root, |f| {
        // "line 399 " is the last line (unique — 39/399 disambiguated by the
        // trailing space).
        let m = f.find("line 399 ", FindOptions::default()).remove(0);
        f.scroll_to(m.clone());
        f.highlight_match(m);
    });
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        any_find_yellow(&mut h),
        "the offscreen match must scroll in and paint the find band"
    );

    with_findable(&h, root, |f| f.clear_find_highlights());
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        !any_find_yellow(&mut h),
        "clear_find_highlights must erase the band"
    );
}

// ─────────────────────────────────────────────────────────────────────
// Pinned behavior: a find highlight is a transient byte range — it does
// NOT remap across a subsequent buffer edit (unlike Decorations). The
// FindBar re-runs find after edits, so the framework leaves the band at
// its recorded bytes; this test PINS that recorded behavior.
// ─────────────────────────────────────────────────────────────────────

#[test]
fn highlight_then_edit_leaves_a_stale_band_that_does_not_follow_the_text() {
    openapp_text::test_font::install_test_font(); // dev-05b: bundled faces, host-independent
                                                  // Highlight "demo" on line 0, then insert 3 chars at line start. If the
                                                  // band remapped with the text it would slide 3 columns right; the
                                                  // recorded behavior is that it stays put (fixed byte range 14..18), so
                                                  // the band's left edge x is UNCHANGED. This documents current behavior
                                                  // — a future remap feature would flip the equality assert (which is the
                                                  // "right reason" this would RED).
    let model = openapp_text::SharedTextModel::new(openapp_text::GapBuffer::from(buffer(3)));
    let demo = model.borrow().to_string().find("demo").unwrap();
    let (mut h, root) = build(code_area_shared(model.clone()));

    with_findable(&h, root, |f| {
        let m = f.find("demo", FindOptions::default()).remove(0);
        assert_eq!(m.byte_range().unwrap(), demo..demo + 4);
        f.highlight_match(m);
    });
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let x_before = leftmost_find_yellow(&mut h, (24, 600), (2, 18)).expect("band paints on line 0");

    // Focus line 0, caret to its start, insert "XYZ" — shifts every later
    // byte (incl. the real "demo") three columns right.
    h.click_at(Point::new(60.0, line_y(0)));
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(&{
            let __w606_input_0 = Key::Home;
            let __w606_input_1 = Modifiers::default();
            let k: Key = __w606_input_0;
            let modifiers: Modifiers = __w606_input_1;
            openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers,
                repeat: false,
            }
            .build()
        });
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput { text: "XYZ".into() }.build(),
        );
        h.tick()
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    assert!(
        model.borrow().to_string().starts_with("XYZline 0"),
        "the edit landed"
    );

    let x_after = leftmost_find_yellow(&mut h, (24, 600), (2, 18))
        .expect("the stale band still paints after the edit");
    assert!(
        x_after.abs_diff(x_before) <= 2,
        "PINNED: the find band stays at its recorded byte range (x {x_before} -> {x_after}); \
         it does NOT follow the shifted text (a remap feature would move it ~+3 columns)"
    );
}
