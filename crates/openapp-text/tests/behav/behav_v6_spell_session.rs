//! V6 model parity, incremental paragraph work, and stale completion witnesses.
use openapp_geo::Locale;
use openapp_text::rich_doc::RichDocModel;
use openapp_text::{
    GapBuffer, MisspelledSpan, RichStyle, SpellCheckProvider, SpellSession, StyledString,
    WordVerdict,
};
use std::sync::{Arc, Mutex};

struct Dictionary(Arc<Mutex<Vec<String>>>);
impl SpellCheckProvider for Dictionary {
    fn check_word(&self, word: &str, _: &Locale) -> WordVerdict {
        self.0.lock().unwrap().push(word.to_owned());
        if word == "good" {
            WordVerdict::Correct
        } else {
            WordVerdict::MisSpelled
        }
    }
    fn suggestions(&self, _: &str, _: &Locale, _: usize) -> Vec<String> {
        vec![]
    }
    fn supports_locale(&self, _: &Locale) -> bool {
        true
    }
}
fn session(text: &str) -> (SpellSession, Arc<Mutex<Vec<String>>>) {
    let calls = Arc::new(Mutex::new(vec![]));
    let mut session = SpellSession::new(text);
    session.install_provider(Arc::new(Dictionary(Arc::clone(&calls))));
    (session, calls)
}
fn run(session: &mut SpellSession) {
    let pass = session
        .begin_pass(Locale::EN_US)
        .expect("dirty paragraphs schedule a pass");
    assert!(session.finish(pass.run()), "the current pass must land");
}
#[test]
fn only_touched_paragraph_is_checked_and_suffix_offsets_shift() {
    let (mut s, calls) = session("teh\ngood\nwrng");
    run(&mut s);
    calls.lock().unwrap().clear();
    s.update("teh\nlongwrong\nwrng");
    assert_eq!(
        s.spans(),
        vec![
            MisspelledSpan { start: 0, end: 3 },
            MisspelledSpan { start: 14, end: 18 }
        ]
    );
    let pass = s.begin_pass(Locale::EN_US).unwrap();
    assert_eq!(pass.ranges(), vec![4..14]);
    assert!(s.finish(pass.run()));
    assert_eq!(*calls.lock().unwrap(), vec!["longwrong"]);
    assert_eq!(
        s.spans(),
        vec![
            MisspelledSpan { start: 0, end: 3 },
            MisspelledSpan { start: 4, end: 13 },
            MisspelledSpan { start: 14, end: 18 }
        ]
    );
    assert!(s.begin_pass(Locale::EN_US).is_none());
}
#[test]
fn stale_completion_is_discarded_and_edits_coalesce() {
    let (mut s, _) = session("teh\ngood");
    let stale = s.begin_pass(Locale::EN_US).unwrap();
    s.update("good\ngood");
    s.update("good\nwrng");
    assert!(
        s.begin_pass(Locale::EN_US).is_none(),
        "only one worker may be outstanding"
    );
    assert!(!s.finish(stale.run()), "old bytes must never publish");
    assert_eq!(s.spans(), vec![]);
    run(&mut s);
    assert_eq!(s.spans(), vec![MisspelledSpan { start: 5, end: 9 }]);
}
#[test]
fn opt_out_and_missing_provider_do_zero_work_and_reject_inflight() {
    let mut inert = SpellSession::new("teh");
    assert!(inert.begin_pass(Locale::EN_US).is_none());
    assert_eq!(inert.spans(), vec![]);
    let (mut s, calls) = session("teh");
    s.set_enabled(false);
    s.set_spans(vec![MisspelledSpan { start: 0, end: 3 }]);
    assert_eq!(
        s.spans(),
        vec![],
        "disabled sessions cannot publish seeded spans"
    );
    assert!(s.begin_pass(Locale::EN_US).is_none());
    assert_eq!(*calls.lock().unwrap(), Vec::<String>::new());
    s.set_enabled(true);
    let pass = s.begin_pass(Locale::EN_US).unwrap();
    s.set_enabled(false);
    assert!(!s.finish(pass.run()));
    assert_eq!(s.spans(), vec![]);
    s.set_enabled(true);
    run(&mut s);
    assert_eq!(s.spans(), vec![MisspelledSpan { start: 0, end: 3 }]);
}
#[test]
fn paragraph_split_merge_empty_and_utf8_boundaries() {
    let (mut s, _) = session("érr\ngood\nwrng");
    run(&mut s);
    s.update("érrgood\nwrng");
    run(&mut s);
    assert_eq!(
        s.spans(),
        vec![
            MisspelledSpan { start: 0, end: 8 },
            MisspelledSpan { start: 9, end: 13 }
        ]
    );
    s.update("érr\ngood\nwrng");
    run(&mut s);
    assert_eq!(
        s.spans(),
        vec![
            MisspelledSpan { start: 0, end: 4 },
            MisspelledSpan { start: 10, end: 14 }
        ]
    );
    s.update("");
    assert_eq!(s.spans(), vec![]);
    assert!(s.begin_pass(Locale::EN_US).is_none());
}
#[test]
fn result_from_another_session_cannot_release_or_publish() {
    let (mut a, _) = session("teh");
    let (mut b, _) = session("good\nwrng");
    let a_pass = a.begin_pass(Locale::EN_US).unwrap();
    let foreign = b.begin_pass(Locale::EN_US).unwrap().run();
    assert!(!a.finish(foreign));
    assert!(
        a.begin_pass(Locale::EN_US).is_none(),
        "foreign completion cannot release active slot"
    );
    assert!(a.finish(a_pass.run()));
    assert_eq!(a.spans(), vec![MisspelledSpan { start: 0, end: 3 }]);
}
#[test]
fn string_gap_styled_and_rich_doc_models_have_identical_ranges() {
    use openapp_text::TextModel;
    let plain = "teh\ngood\nwrng";
    let gap = GapBuffer::from(plain);
    let styled = StyledString::with_text(plain, RichStyle::plain());
    let mut doc = RichDocModel::new();
    for text in plain.split('\n') {
        doc.push_paragraph(text, RichStyle::plain());
    }
    let snapshots = [
        plain.to_string(),
        gap.text_slice(openapp_text::BytePos(0)..gap.len())
            .into_owned(),
        styled.as_str().to_owned(),
        doc.full_text(),
    ];
    for text in snapshots {
        assert_eq!(text, plain);
        let (mut s, _) = session(&text);
        run(&mut s);
        assert_eq!(
            s.spans(),
            vec![
                MisspelledSpan { start: 0, end: 3 },
                MisspelledSpan { start: 9, end: 13 }
            ]
        );
    }
}

#[test]
fn dictionary_and_locale_changes_invalidate_cached_results() {
    let (mut s, calls) = session("teh\nwrng");
    run(&mut s);
    calls.lock().unwrap().clear();
    s.invalidate_all();
    assert_eq!(s.spans(), vec![]);
    run(&mut s);
    assert_eq!(*calls.lock().unwrap(), vec!["teh", "wrng"]);
    let locale_pass = s.begin_pass(Locale::from_bcp47("fr-FR")).unwrap();
    assert_eq!(locale_pass.ranges(), vec![0..4, 4..8]);
    s.install_provider(Arc::new(openapp_text::NoOpSpellChecker));
    assert!(!s.finish(locale_pass.run()));
    run(&mut s);
    assert_eq!(s.spans(), vec![]);
}

#[test]
fn a_pass_reuses_verdicts_across_paragraphs_but_never_across_passes() {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    struct Learnable {
        calls: AtomicUsize,
        learned: AtomicBool,
    }
    impl SpellCheckProvider for Learnable {
        fn check_word(&self, word: &str, _: &Locale) -> WordVerdict {
            self.calls.fetch_add(1, Ordering::SeqCst);
            if self.learned.load(Ordering::SeqCst) && word == "teh" {
                WordVerdict::Correct
            } else {
                WordVerdict::MisSpelled
            }
        }
        fn suggestions(&self, _: &str, _: &Locale, _: usize) -> Vec<String> {
            vec![]
        }
        fn supports_locale(&self, _: &Locale) -> bool {
            true
        }
    }
    let provider = Arc::new(Learnable {
        calls: AtomicUsize::new(0),
        learned: AtomicBool::new(false),
    });
    let mut s = SpellSession::new("teh\nteh\nteh");
    s.install_provider(provider.clone());
    run(&mut s);
    assert_eq!(
        s.spans(),
        vec![
            MisspelledSpan { start: 0, end: 3 },
            MisspelledSpan { start: 4, end: 7 },
            MisspelledSpan { start: 8, end: 11 }
        ]
    );
    assert_eq!(
        provider.calls.load(Ordering::SeqCst),
        1,
        "one provider verdict for one word across all dirty paragraphs"
    );

    provider.learned.store(true, Ordering::SeqCst);
    s.invalidate_all();
    run(&mut s);
    assert_eq!(s.spans(), vec![], "a new pass observes the learned word");
    assert_eq!(
        provider.calls.load(Ordering::SeqCst),
        2,
        "new pass owns a fresh verdict cache"
    );

    s.update("teh\nwrng wrng\nteh");
    let pass = s.begin_pass(Locale::EN_US).unwrap();
    assert_eq!(
        pass.ranges(),
        vec![4..14],
        "only changed paragraph is scanned"
    );
    assert!(s.finish(pass.run()));
    assert_eq!(
        s.spans(),
        vec![
            MisspelledSpan { start: 4, end: 8 },
            MisspelledSpan { start: 9, end: 13 }
        ]
    );
    assert_eq!(provider.calls.load(Ordering::SeqCst), 3);
    s.scan_blocking(&*provider, &Locale::EN_US);
    assert_eq!(
        provider.calls.load(Ordering::SeqCst),
        5,
        "blocking scan shares verdicts across paragraphs too"
    );
    s.scan_blocking(&*provider, &Locale::EN_US);
    assert_eq!(
        provider.calls.load(Ordering::SeqCst),
        7,
        "blocking scans also own fresh caches"
    );
}

/// Typing in a paragraph asks the provider about the word being typed
/// alone: the paragraph's other words were judged a pass ago and are
/// remembered. A dictionary change forgets them all.
#[test]
fn a_keystroke_asks_the_provider_about_the_new_word_only() {
    let (mut s, calls) = session("teh good wrng words in one paragraph\nother good");
    run(&mut s);
    calls.lock().unwrap().clear();
    let edited = "teh good wrng words in one paragraphs\nother good";
    s.update(edited);
    run(&mut s);
    assert_eq!(*calls.lock().unwrap(), vec!["paragraphs"]);
    // The remembered verdicts give the spans a fresh check gives.
    let (mut fresh, _) = session(edited);
    run(&mut fresh);
    assert_eq!(s.spans(), fresh.spans());
    // A word seen in another paragraph is remembered too.
    calls.lock().unwrap().clear();
    s.update("teh good wrng words in one paragraphs\nother good teh");
    run(&mut s);
    assert!(calls.lock().unwrap().is_empty());
    // Dictionary-dependent results are dropped with everything else.
    s.invalidate_all();
    calls.lock().unwrap().clear();
    run(&mut s);
    let mut asked = calls.lock().unwrap().clone();
    asked.sort();
    assert_eq!(
        asked,
        [
            "good",
            "in",
            "one",
            "other",
            "paragraphs",
            "teh",
            "words",
            "wrng"
        ]
    );
}
