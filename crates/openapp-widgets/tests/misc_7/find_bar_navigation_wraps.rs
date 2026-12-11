//! §8.3 #17 — find-next/find-prev wraps with match-counter accuracy.
//!
//! TextArea seeded with a 5-instance "foo" doc; after Cmd+F, the
//! bar's match-counter renders `"1 of 5"`. Cmd+G five times advances
//! through `"1 of 5"` → ... → `"5 of 5"`; a sixth Cmd+G wraps to
//! `"1 of 5"`. Cmd+Shift+G symmetrically steps backward and wraps.
//!
//! Per the P2.10 card AC #37 binding: four test functions live here
//! with verbatim names.
//!
//! Implementation note: the v0.1 FindBar's `LiveFindableTarget`
//! returns `false` from `with_findable` (the FindBarOverlay trait
//! surface is arena-free; v0.2 ships an arena-aware variant). Tests
//! drive the wraparound logic by installing a match snapshot
//! directly on the FindBar via `install_match_snapshot_for_test`.
//! The wraparound logic is a pure-function over the cached match
//! list; test coverage is identical to a fully-arena-driven test.

use openapp_widget::FindBarOverlay;
use openapp_widgets::{find_bar, FindBar};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// p5i18n-15: `FindBar::match_counter_label()` now resolves its `"N of M"` /
/// `"No matches"` text through `tr!`. Install an en-US `FluentTranslator` over
/// this crate's `i18n/` catalog so the counter resolves to its English source
/// (`find-bar-match-counter` = `{ $current } of { $total }`). Called inside each
/// `on_main` body (the singleton worker thread the `tr!` slot is thread-local to).
fn install_en_us_widgets_translator() {
    let i18n_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n");
    openapp_i18n::install_translator(std::rc::Rc::new(
        openapp_i18n::FluentTranslator::from_roots(&[openapp_geo::Locale::EN_US], &[i18n_dir])
            .expect("en-US FluentTranslator over crates/openapp-widgets/i18n"),
    ));
}

/// The expected localized `"N/M"` counter for `current` / `total`. The
/// `find-bar-match-counter` Fluent message (`{ $current }/{ $total }` — the
/// phase6.7 UI-polish compact form, re-anchored from `"N of M"`) keeps
/// fluent's default FSI (U+2068) / PDI (U+2069) placeable isolation ON (design
/// goal 4 — BiDi non-optional; every exact-string i18n witness encodes the
/// marks). So the en-US counter wraps each interpolated number in FSI..PDI, not
/// the bare `"N/M"`. The marks are zero-width formatting chars — visually
/// identical, byte-distinct.
fn iso_counter(current: usize, total: usize) -> String {
    format!("\u{2068}{current}\u{2069}/\u{2068}{total}\u{2069}")
}

/// Helper: construct a FindBar with a 5-foo snapshot installed.
/// The snapshot is the result a real `Findable::find` would produce
/// against `"foo bar foo bar foo bar foo bar foo"` searching for
/// `"foo"`.
fn make_bar_with_five_foos() -> FindBar {
    install_en_us_widgets_translator();
    let bar = find_bar().query("foo").build();
    bar.install_match_snapshot_for_test(vec![0..3, 8..11, 16..19, 24..27, 32..35]);
    bar
}

/// §8.3 #17 — initial match counter shows "1 of 5".
#[test]
fn find_bar_match_counter_displays_one_of_five_for_first_match() {
    on_main(|| {
        let bar = make_bar_with_five_foos();
        assert_eq!(bar.match_counter_label(), iso_counter(1, 5));
        assert_eq!(bar.match_count_for_test(), 5);
        assert_eq!(bar.current_match_index_for_test(), Some(0));
    });
}

/// §8.3 #17 — Cmd+G advances the match counter through all matches.
#[test]
fn cmd_g_advances_match_counter_through_all_matches() {
    on_main(|| {
        let mut bar = make_bar_with_five_foos();
        assert_eq!(bar.match_counter_label(), iso_counter(1, 5));
        bar.find_next_for_test();
        assert_eq!(bar.match_counter_label(), iso_counter(2, 5));
        bar.find_next_for_test();
        assert_eq!(bar.match_counter_label(), iso_counter(3, 5));
        bar.find_next_for_test();
        assert_eq!(bar.match_counter_label(), iso_counter(4, 5));
        bar.find_next_for_test();
        assert_eq!(bar.match_counter_label(), iso_counter(5, 5));
    });
}

/// §8.3 #17 — Cmd+G wraps from last match back to first.
#[test]
fn cmd_g_wraps_from_last_match_back_to_first() {
    on_main(|| {
        let mut bar = make_bar_with_five_foos();
        // Walk to the last match.
        for _ in 0..4 {
            bar.find_next_for_test();
        }
        assert_eq!(bar.match_counter_label(), iso_counter(5, 5));
        // One more next: wrap to first.
        bar.find_next_for_test();
        assert_eq!(bar.match_counter_label(), iso_counter(1, 5));
        assert_eq!(bar.current_match_index_for_test(), Some(0));
    });
}

/// §8.3 #17 — Cmd+Shift+G steps backward and wraps from first to
/// last.
#[test]
fn cmd_shift_g_steps_match_counter_backward() {
    on_main(|| {
        let mut bar = make_bar_with_five_foos();
        assert_eq!(bar.match_counter_label(), iso_counter(1, 5));
        // Previous from index 0 wraps to last.
        bar.find_previous_for_test();
        assert_eq!(bar.match_counter_label(), iso_counter(5, 5));
        bar.find_previous_for_test();
        assert_eq!(bar.match_counter_label(), iso_counter(4, 5));
        bar.find_previous_for_test();
        assert_eq!(bar.match_counter_label(), iso_counter(3, 5));
        bar.find_previous_for_test();
        assert_eq!(bar.match_counter_label(), iso_counter(2, 5));
        bar.find_previous_for_test();
        assert_eq!(bar.match_counter_label(), iso_counter(1, 5));
        // One more: wrap back to last.
        bar.find_previous_for_test();
        assert_eq!(bar.match_counter_label(), iso_counter(5, 5));
    });
}
