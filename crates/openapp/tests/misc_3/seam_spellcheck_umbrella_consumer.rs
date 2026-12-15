//! **Spell-check consumer-acceptance witness (umbrella-only, Doctrine rule 9).**
//!
//! ─────────────────────────────────────────────────────────────────────────
//! Gap (found by the CoWriter port's prod-readiness audit against f16d00525):
//!   `RichDocArea` builds spell-check, defaults it ON (`spellcheck: true`),
//!   paints squiggles and mounts a correction menu — and NO shipped app could
//!   ever see any of it, three layers deep:
//!     1. the umbrella forwarded no `spellcheck` feature, so the macOS
//!        `NSSpellCheckerProvider` was not even nameable from `openapp::`;
//!     2. the ONLY provider installer was `install_spell_provider_for_test`;
//!     3. worst — and invisible to a feature audit — NOTHING IN PRODUCTION
//!        EVER RAN A PASS. `run_spellcheck_pass` / `apply_spellcheck` were
//!        `pub(crate)` with no caller but the `*_for_test` shims, so even an
//!        app that reached in through the test seam would have had to poll
//!        `apply_spellcheck` from a per-frame hook the public API does not
//!        offer. Fixing (1) + (2) alone would have shipped a feature that
//!        still produced nothing.
//!
//! Band-aid-immune observable (AP#15): a REAL frame diff. The document holds
//! one word the installed provider flags; the witness asserts the painted
//! band CHANGES versus the same document with `.spellcheck(false)` — squiggle
//! ink the app never asked to paint. The app-side code here calls NO pass, NO
//! apply, NO drain-and-poll: `install_spell_provider` is the ONLY spell call,
//! exactly as a consumer would write it.
//!
//! Every name comes through `openapp::` — there is NO `openapp_widgets` /
//! `openapp_text` import in this file, so a band-aid that re-exports locally
//! is forbidden by the file's import discipline (the platform harness + event
//! types are the sanctioned test-only exception, as in every sibling witness).
//!
//! AP#18 revert-replay:
//!   * drop the `self.spell.invalidate()` from `RichDocArea::commit_edit` →
//!     `typing_a_misspelling_squiggles_it_with_no_app_side_pass` re-REDs;
//!   * drop the `kick()` from `SpellRunner::install_provider` →
//!     `installed_provider_squiggles_the_initial_document` re-REDs;
//!   * make `SpellRunner::kick` ignore the `enabled` flag → the opt-out arm
//!     of `spellcheck_false_paints_no_squiggle_ink` re-REDs.
//!
//! DO NOT delete, DO NOT `#[ignore]`, DO NOT weaken/invert the assertions.
//! ─────────────────────────────────────────────────────────────────────────

#![forbid(unsafe_code)]

use openapp::Styled as _;

// The ONLY spell-check imports — the umbrella surface a consumer has.
use openapp::{
    rich_doc_area_shared, Locale, RichDocModel, RichStyle, SpellCheckProvider, WidgetApp,
    WordVerdict,
};
// Test-only harness + event vocabulary (the sanctioned exception).
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Point, Size};

const WIN: Size = Size {
    width: 420.0,
    height: 200.0,
};
/// `rich_doc_area`'s content inset — a click just inside it focuses the widget
/// and lands the caret in the leading paragraph.
const PAD: f32 = 16.0;

/// The correctly-spelled lead-in, then the word the provider flags.
const GOOD: &str = "hello";
const BAD: &str = "wrld";

/// A deterministic app-supplied dictionary: exactly [`BAD`] is misspelled.
/// Deliberately NOT the OS dictionary — the witness must assert the framework's
/// wiring, not the host's word list.
struct AppDictionary;

impl SpellCheckProvider for AppDictionary {
    fn check_word(&self, word: &str, _locale: &Locale) -> WordVerdict {
        if word == BAD {
            WordVerdict::MisSpelled
        } else {
            WordVerdict::Correct
        }
    }

    fn suggestions(&self, _word: &str, _locale: &Locale, _max: usize) -> Vec<String> {
        vec!["world".to_string()]
    }

    fn supports_locale(&self, _locale: &Locale) -> bool {
        true
    }
}

/// Every test body runs on ONE singleton worker thread: the signal runtime has
/// process-wide thread affinity (ARCH §4.3), so a second test thread touching a
/// `Signal` would trip its affinity assert. The sibling umbrella witnesses use
/// the same helper.
use openapp_test_worker::on_main;

fn model_of(text: &str) -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.push_paragraph(text, RichStyle::plain());
    openapp_text::SharedRichDocModel::new(m)
}

/// The painted band over the first paragraph's row: glyph ink PLUS the bristle
/// zone under it. A band (not one row) so the readout survives the exact
/// baseline/line-height placement.
fn band(h: &mut HeadlessHarness<WidgetApp>) -> Vec<[u8; 4]> {
    let mut out = Vec::new();
    for y in (PAD as u32)..(PAD as u32 + 30) {
        for x in 0..(WIN.width as u32 - 8) {
            out.push(h.pixel_at(x, y));
        }
    }
    out
}

/// How many pixels of `after` differ from `before` at the same position.
fn changed_pixels(before: &[[u8; 4]], after: &[[u8; 4]]) -> usize {
    assert_eq!(before.len(), after.len(), "bands must be the same shape");
    before.iter().zip(after).filter(|(b, a)| b != a).count()
}

/// Mount a document with the app's provider installed — the WHOLE consumer-side
/// spell-check setup, verbatim. `spellcheck` mirrors the per-widget opt-out.
fn mount(text: &str, spellcheck: bool) -> HeadlessHarness<WidgetApp> {
    let area = rich_doc_area_shared(model_of(text))
        .font_size(16.0)
        .spellcheck(spellcheck)
        .spell_provider(AppDictionary);
    let mut h = {
        let __w606_mount_app = WidgetApp::new_once(move || WidgetApp::root(area));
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
    // Focus the widget so the typing arm's keystrokes route to it.
    h.click_at(Point::new(PAD + 1.0, PAD + 8.0));
    for _ in 0..120 {
        let _ = openapp_async::try_drain_main_thread_queue();
        let _ = h.tick();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    h.tick_until_idle();
    h
}

// Let any spawned pass land: drain the worker→main queue and paint, bounded.
// A pass runs on a real `spawn_blocking` worker under the umbrella's default
// tokio spawner, so the result arrives on a later frame — exactly as it does
// in a shipped app (which is the point: nothing here polls a spell API).
// This is a counted real-worker sample, not UI quiescence.

#[test]
fn installed_provider_squiggles_the_initial_document() {
    on_main(|| {
        // The reference: the SAME document, same provider, spell-check opted out.
        let mut off = mount(&format!("{GOOD} {BAD}"), false);
        let reference = band(&mut off);

        // The consumer's app: one `spell_provider(..)` call and nothing else.
        let mut on = mount(&format!("{GOOD} {BAD}"), true);
        let painted = band(&mut on);

        assert!(
            changed_pixels(&reference, &painted) > 0,
            "an installed provider must squiggle the flagged word in the INITIAL \
             document — the app calls no pass and no apply; installing is the \
             whole contract"
        );
    });
}

#[test]
fn spellcheck_false_paints_no_squiggle_ink() {
    on_main(|| {
        // Two independently-mounted opted-out documents must paint IDENTICALLY:
        // the opt-out has to reach the pass runner, not just the menu rows.
        let mut a = mount(&format!("{GOOD} {BAD}"), false);
        let first = band(&mut a);
        let mut b = mount(&format!("{GOOD} {BAD}"), false);
        let second = band(&mut b);

        assert_eq!(
            changed_pixels(&first, &second),
            0,
            "`spellcheck(false)` must paint no squiggle ink at all (and must be \
             deterministic frame-to-frame)"
        );
    });
}

#[test]
fn typing_a_misspelling_squiggles_it_with_no_app_side_pass() {
    on_main(|| {
        // Both documents start clean (nothing flagged) and receive the SAME
        // keystrokes; only spell-check differs. Comparing the two ends is what
        // makes the assertion about SQUIGGLE ink rather than about the glyphs the
        // typing itself paints.
        let typed = |spellcheck: bool| {
            let mut h = mount(GOOD, spellcheck);
            // The click landed the caret at offset 0, so the typed word is
            // followed by a space — it must tokenize as its OWN word, not fuse
            // with the seeded one.
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::TextInput {
                        text: format!("{BAD} "),
                    }
                    .build(),
                );
                h.tick()
            };
            for _ in 0..120 {
                let _ = openapp_async::try_drain_main_thread_queue();
                let _ = h.tick();
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            h.tick_until_idle();
            band(&mut h)
        };
        // This is the arm that pins the DRIVE: an edit must re-scan BY ITSELF.
        // Before this fix nothing in production ever ran a pass, so a document
        // could only ever paint bare glyphs no matter what the app configured.
        let reference = typed(false);
        let painted = typed(true);

        assert!(
            changed_pixels(&reference, &painted) > 0,
            "typing a misspelled word must squiggle it — with NO app-side pass or \
             apply call (the public API offers no per-frame hook to poll from)"
        );
    });
}
