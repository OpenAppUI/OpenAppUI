//! **The FindBar counter reads right-to-left in a right-to-left language**
//! (card `w5-105a`, pair 1).
//!
//! The counter "٣ من ٧" (3 of 7) is a plain label on the stock-label fast
//! path. That path set no base direction, so the current match stood LEFT of
//! "من" and the total RIGHT of it: an Arabic reader read "7 of 3". A
//! right-to-left paragraph puts its first item on the right.
//!
//! The oracle: the counter's three logical items — current, the catalog's
//! word, total — stand right-to-left for ar-EG and ar (Latin digits),
//! left-to-right for en-US and de, read from the paragraph the bar's paint
//! builds (`counter_paragraph_for_test`, the paint's own builder).
//!
//! And WORK: a Button's cached Arabic label is laid out a second time when it
//! is built, and never again on a later frame; a Latin label never.
//!
//! Pair 1b: a label whose cascade takes the ENGINE branch of the text door (a
//! letter spacing) is laid out at infinite width; with Arabic text it painted
//! nothing at all. A checkbox label is the leg (Latin is the control).
//!
//! RED before the card: the fast path never sets a direction; the engine at
//! infinite width positions no right-to-left glyph.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{Locale, Size};
use openapp_text::LaidOutParagraph;
use openapp_widget::{FindBarOverlay, WidgetApp};
use openapp_widgets::{button, find_bar};

use crate::common::on_main;

/// The horizontal extent (min left, max right) of the characters of `text`
/// in `range` (byte range), from the paragraph's glyph boxes.
fn extent(p: &LaidOutParagraph, range: core::ops::Range<usize>) -> (f32, f32) {
    p.glyph_boxes_for_test(range.start, range.end)
        .iter()
        .fold((f32::MAX, f32::MIN), |(l, r), b| (l.min(b.0), r.max(b.2)))
}

/// The byte ranges of the label's logical items: the maximal runs of
/// characters that are neither whitespace, isolates nor '/'.
fn items(text: &str) -> Vec<core::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices() {
        let sep = c.is_whitespace() || c == '/' || matches!(c, '\u{2066}'..='\u{2069}');
        match (sep, start) {
            (false, None) => start = Some(i),
            (true, Some(s)) => {
                out.push(s..i);
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        out.push(s..text.len());
    }
    out
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=the FindBar's painted match counter stands in its language's reading order — current, word, total right-to-left under ar-EG and ar, left-to-right under en-US and de — read from the paragraph the bar's paint builds, at 3 of 7 and 2 of 1234
#[test]
fn the_counter_stands_in_reading_order() {
    on_main(|| {
        let mut failures = Vec::new();
        for (tag, rtl) in [
            ("ar-EG", true),
            ("ar", true),
            ("en-US", false),
            ("de", false),
        ] {
            for (current, total) in [(3usize, 7usize), (2, 1234)] {
                openapp_widgets::install_bundled_widget_catalog();
                let _svc =
                    openapp_i18n::install_locale_service(tag.parse::<Locale>().expect("tag"));
                let mut bar = find_bar().query("foo").build();
                bar.install_match_snapshot_for_test((0..total).map(|i| i * 4..i * 4 + 3).collect());
                for _ in 1..current {
                    bar.find_next_for_test();
                }
                let text = bar.match_counter_label();
                let window = if rtl {
                    openapp_geo::LayoutDirection::Rtl
                } else {
                    openapp_geo::LayoutDirection::Ltr
                };
                let p = bar.counter_paragraph_for_test(window);
                let spans: Vec<(f32, f32)> =
                    items(&text).into_iter().map(|r| extent(&p, r)).collect();
                let in_order = spans.windows(2).all(|w| {
                    if rtl {
                        w[0].0 >= w[1].1 - 0.5
                    } else {
                        w[1].0 >= w[0].1 - 0.5
                    }
                });
                if spans.len() < 2 || !in_order {
                    failures.push(format!(
                        "{tag} {current} of {total}: {:?} — the items (left, right) in logical order are {spans:?}, want {}",
                        text.chars().filter(|c| !matches!(c, '\u{2066}'..='\u{2069}')).collect::<String>(),
                        if rtl { "each LEFT of the one before" } else { "each RIGHT of the one before" }
                    ));
                }
                {
                    let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                    openapp_test_worker::reset_registry::declare(
                        registry,
                        openapp_i18n::__test_resets(),
                    )
                    .expect("register locale owner");
                    registry
                        .reset_selected(&["openapp_i18n::locale_service::signals"])
                        .expect("reset locale after teardown")
                };
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-105a counter]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=WORK — a Button's Arabic label is laid out a second time at its own width when the button first lays out and paints, and never on the five frames after; a Latin label never
#[test]
fn a_cached_label_is_not_laid_out_again_per_frame() {
    on_main(|| {
        let mut got = Vec::new();
        for label in ["حفظ التغييرات", "Save changes"] {
            let app = WidgetApp::new(move || WidgetApp::root(button(label.to_owned())));
            let mut h = {
                let __w606_mount_app = app;
                let __w606_mount_size = Size {
                    width: 320.0,
                    height: 120.0,
                };
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            let _ = LaidOutParagraph::take_right_to_left_relayouts_for_test();
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let first = LaidOutParagraph::take_right_to_left_relayouts_for_test();
            {
                let __w606_frame_count: u64 = 5;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let later = LaidOutParagraph::take_right_to_left_relayouts_for_test();
            got.push((label, first, later));
        }
        let arabic_ok = got[0].1 >= 1 && got[0].2 == 0;
        let latin_ok = got[1].1 == 0 && got[1].2 == 0;
        assert!(
            arabic_ok && latin_ok,
            "[w5-105a cached work] (label, second layouts on the first frame, on the five frames after): {got:?} — \
             want the Arabic label relaid at least once when it is built and never after, the Latin label never"
        );
    });
}

/// Dark pixels the headless frame of `root` paints (a white-ish page).
fn frame_ink(label: &'static str, spaced: bool) -> usize {
    use openapp_widget::Styled as _;
    let app = WidgetApp::new(move || {
        let cb = openapp_widgets::checkbox(label.to_owned(), openapp_signals::Signal::new(false));
        WidgetApp::root(if spaced { cb.letter_spacing(1.5) } else { cb })
    })
    .theme(openapp_signals::Signal::new(openapp_style::Theme::light()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: 360.0,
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
    h.framebuffer_rgba()
        .chunks_exact(4)
        .filter(|px| px[0] < 140 && px[1] < 140 && px[2] < 140)
        .count()
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=a widget label whose cascade takes the engine branch of the text door (a letter spacing) paints its Arabic text — the ink the label adds over the same checkbox with no label is not zero; a Latin label is the control
#[test]
fn an_arabic_label_with_a_letter_spacing_is_painted() {
    on_main(|| {
        let mut got = Vec::new();
        for label in ["حفظ التغييرات", "Save changes"] {
            let text_ink = frame_ink(label, true).saturating_sub(frame_ink("", true));
            got.push((label, text_ink));
        }
        assert!(
            got.iter().all(|&(_, ink)| ink >= 20),
            "[w5-105a engine label] (label, dark pixels the spaced label adds over an empty checkbox): {got:?} — \
             want at least 20 each; the Arabic label with a letter spacing painted nothing"
        );
    });
}
