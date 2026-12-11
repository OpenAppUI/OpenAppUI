//! **A label with no strong character takes the window's direction** (card
//! `w5-105a`, pair 2a).
//!
//! A paragraph's base direction comes from its CONTENT (UAX-9 first strong).
//! A text with no strong character — numbers and punctuation, "1 – 2",
//! "12:30 – 13:45" — has no content direction; openapp-text's `Auto` falls back
//! to left-to-right. The widgets' text door knows the window's layout direction
//! and falls back to THAT: in a right-to-left window "1 – 2" reads right to
//! left (the 1 on the right), as a right-to-left paragraph orders two numbers.
//! A strong character still wins over the window: a Latin label stays
//! left-to-right in a right-to-left window, an Arabic label right-to-left in a
//! left-to-right one.
//!
//! Read from the paragraph THE text door builds
//! (`label_paragraph_for_test`), on its fast path and on its engine branch (a
//! letter spacing).
//!
//! RED before the card: the door takes no direction.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::LayoutDirection;
use openapp_text::LaidOutParagraph;

use crate::common::on_main;

/// The horizontal extents of the label's logical items (maximal runs of
/// characters that are neither whitespace nor isolates), in logical order.
fn item_extents(p: &LaidOutParagraph, text: &str) -> Vec<(String, f32, f32)> {
    let mut ranges = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices() {
        let sep = c.is_whitespace() || matches!(c, '\u{2066}'..='\u{2069}');
        match (sep, start) {
            (false, None) => start = Some(i),
            (true, Some(s)) => {
                ranges.push(s..i);
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        ranges.push(s..text.len());
    }
    ranges
        .into_iter()
        .map(|r| {
            let (l, rr) = p
                .glyph_boxes_for_test(r.start, r.end)
                .iter()
                .fold((f32::MAX, f32::MIN), |(l, rr), b| (l.min(b.0), rr.max(b.2)));
            (text[r].to_owned(), l, rr)
        })
        .collect()
}

/// Whether the items stand in `rtl` reading order.
fn in_order(items: &[(String, f32, f32)], rtl: bool) -> bool {
    items.len() >= 2
        && items.windows(2).all(|w| {
            if rtl {
                w[0].1 >= w[1].2 - 0.5
            } else {
                w[1].1 >= w[0].2 - 0.5
            }
        })
}

fn check(
    failures: &mut Vec<String>,
    direction: LayoutDirection,
    text: &str,
    want_rtl: bool,
    why: &str,
) {
    for spaced in [false, true] {
        let p = openapp_widgets::label_paragraph_for_test(direction, text, spaced);
        let items = item_extents(&p, text);
        if !in_order(&items, want_rtl) {
            failures.push(format!(
                "{direction:?} window, {}: {text:?} — items (text, left, right) {items:?}; want {} ({why})",
                if spaced { "engine branch (letter spacing)" } else { "fast path" },
                if want_rtl { "right-to-left" } else { "left-to-right" },
            ));
        }
    }
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=behavioural; mechanism=a label with no strong character ("1 – 2", "12:30 – 13:45") built by the widgets' text door takes the window's direction — right-to-left in a right-to-left window, left-to-right in a left-to-right one — on the fast path and on the engine branch
#[test]
fn a_label_with_no_strong_character_takes_the_windows_direction() {
    on_main(|| {
        let mut failures = Vec::new();
        for text in ["1 \u{2013} 2", "12:30 \u{2013} 13:45"] {
            check(
                &mut failures,
                LayoutDirection::Rtl,
                text,
                true,
                "no strong character: the window's direction",
            );
            check(
                &mut failures,
                LayoutDirection::Ltr,
                text,
                false,
                "no strong character: the window's direction",
            );
        }
        assert!(
            failures.is_empty(),
            "[w5-105a neutral fallback]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=behavioural; mechanism=a strong character wins over the window — a Latin label stays left-to-right in a right-to-left window and an Arabic label right-to-left in a left-to-right window, through the widgets' text door on both branches
#[test]
fn a_strong_character_wins_over_the_window() {
    on_main(|| {
        let mut failures = Vec::new();
        check(
            &mut failures,
            LayoutDirection::Rtl,
            "Save changes.",
            false,
            "Latin content",
        );
        check(
            &mut failures,
            LayoutDirection::Ltr,
            "حفظ التغييرات",
            true,
            "Arabic content",
        );
        check(
            &mut failures,
            LayoutDirection::Ltr,
            "الصف \u{2068}٣\u{2069} من \u{2068}٧\u{2069}",
            true,
            "Arabic content with numbers",
        );
        assert!(
            failures.is_empty(),
            "[w5-105a content wins]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=a widget's cached label carries the window direction in its fingerprint — a live change to a right-to-left window rebuilds the cached "1 – 2" (one right-to-left settle on the frames after the change), and frames with no change rebuild nothing
#[test]
fn a_direction_change_rebuilds_a_cached_label() {
    on_main(|| {
        use openapp_text::LaidOutParagraph;
        let app = openapp_widget::WidgetApp::new(|| {
            openapp_widget::WidgetApp::root(openapp_widgets::checkbox(
                "1 \u{2013} 2".to_owned(),
                openapp_signals::Signal::new(false),
            ))
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = openapp_geo::Size {
                width: 320.0,
                height: 80.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let _ = LaidOutParagraph::take_right_to_left_relayouts_for_test();
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let steady_ltr = LaidOutParagraph::take_right_to_left_relayouts_for_test();
        h.app_mut()
            .set_layout_direction(openapp_platform::WindowId::MAIN, LayoutDirection::Rtl);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let after_change = LaidOutParagraph::take_right_to_left_relayouts_for_test();
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let steady_rtl = LaidOutParagraph::take_right_to_left_relayouts_for_test();
        assert!(
            steady_ltr == 0 && after_change >= 1 && steady_rtl == 0,
            "[w5-105a cache fingerprint] right-to-left settles: {steady_ltr} on idle Ltr frames (want 0), {after_change} on the frames after the change to Rtl \
             (want ≥ 1: the cached label is rebuilt for the new window), {steady_rtl} on idle Rtl frames (want 0)"
        );
    });
}
