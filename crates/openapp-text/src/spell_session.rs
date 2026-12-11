//! Model-independent spell-check scheduling and paragraph result cache.
//!
//! The host forwards flattened UTF-8 text after an edit and executes the owned
//! pass on its worker. Only this session decides what needs scanning and whether
//! a result is current. No provider means no work, including feature-free builds;
//! explicitly injected providers remain usable without the platform feature.
use crate::spellcheck_worker::scan_with_locales;
use crate::{MisspelledSpan, SpellCheckProvider};
use openapp_geo::Locale;
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
/// A resolved language over exact bytes of the immutable proofing projection.
/// The range remains on original UTF-8 boundaries; its locale selects provider
/// and verdict-cache language independently of application translation.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct SpellingLanguageSpan {
    /// Nonempty range contained in its SpellingText source.
    pub range: Range<usize>,
    /// Canonical authored locale, independent of application locale.
    pub locale: Locale,
}

impl SpellingLanguageSpan {
    /// A span of `range` authored in `locale`.
    pub fn new(range: Range<usize>, locale: Locale) -> Self {
        Self { range, locale }
    }
}
/// Immutable text and authored proofing metadata for the existing spell session.
/// Native story provenance stays local; worker passes contain only owned text,
/// locale spans and generation IDs. Private fields prevent invalid byte ranges.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpellingText {
    pub(crate) text: String,
    pub(crate) languages: Vec<SpellingLanguageSpan>,
}
impl SpellingText {
    /// Plain text uses the pass's explicit fallback locale.
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            languages: Vec::new(),
        }
    }
    /// Validate sorted, nonoverlapping complete UTF-8 locale spans.
    pub fn new(text: String, languages: Vec<SpellingLanguageSpan>) -> Option<Self> {
        let mut previous = 0;
        for span in &languages {
            if span.range.start < previous
                || span.range.start >= span.range.end
                || span.range.end > text.len()
                || !text.is_char_boundary(span.range.start)
                || !text.is_char_boundary(span.range.end)
            {
                return None;
            }
            previous = span.range.end;
        }
        Some(Self { text, languages })
    }
    /// Original UTF-8 bytes shared by scanning, menus and source addressing.
    pub fn text(&self) -> &str {
        &self.text
    }
    /// Authored spans; uncovered bytes use the caller's fallback locale.
    pub fn languages(&self) -> &[SpellingLanguageSpan] {
        &self.languages
    }
    /// Effective locale at a source byte, retaining the caller's fallback.
    pub fn locale_at(&self, byte: usize, fallback: &Locale) -> Locale {
        self.languages
            .iter()
            .find(|s| s.range.contains(&byte))
            .map_or_else(|| fallback.clone(), |s| s.locale.clone())
    }
}
static NEXT_SESSION: AtomicU64 = AtomicU64::new(1);

#[derive(Clone)]
struct Paragraph {
    text: String,
    spans: Vec<MisspelledSpan>,
    dirty: bool,
}

/// Engine-owned scheduling, version guard, and paragraph-local spelling cache.
/// A session starts inert; install a provider to request passes.
pub struct SpellSession {
    identity: u64,
    paragraphs: Vec<Paragraph>,
    provider: Option<Arc<dyn SpellCheckProvider + Send + Sync>>,
    enabled: bool,
    version: u64,
    next_pass: u64,
    active: Option<u64>,
    locale: Option<Locale>,
    source: SpellingText,
    verdicts: Arc<Verdicts>,
    /// How many times the text changed, and what the last change kept.
    text_changes: u64,
    last_text_change: SpellTextChange,
}

/// What a change of text kept: the paragraphs before the changed ones and
/// the paragraphs after them. A span in a kept trailing paragraph is the same
/// span after the change, moved by the change's growth.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpellTextChange {
    /// Bytes of unchanged leading paragraphs; the same in both texts.
    pub kept_before: usize,
    /// Where the unchanged trailing paragraphs began in the old text.
    pub old_kept_from: usize,
    /// Where they begin in the new text.
    pub new_kept_from: usize,
}

impl SpellTextChange {
    /// `span` of the old text where it is in the new text, if the change
    /// kept its paragraph.
    pub fn carried(&self, span: MisspelledSpan) -> Option<MisspelledSpan> {
        if span.end <= self.kept_before {
            Some(span)
        } else if span.start >= self.old_kept_from {
            Some(MisspelledSpan {
                start: span.start - self.old_kept_from + self.new_kept_from,
                end: span.end - self.old_kept_from + self.new_kept_from,
            })
        } else {
            None
        }
    }
}

/// More remembered words than this and the memory starts over.
const REMEMBERED_WORDS: usize = 50_000;

/// The provider's verdicts on words, remembered from pass to pass.
///
/// A keystroke makes its whole paragraph dirty, and a pass checks every
/// word of a dirty paragraph. All but the word being typed were checked a
/// moment ago, so their verdicts are read here and the provider is asked
/// about the new word alone. One memory lasts as long as the verdicts can:
/// [`SpellSession::invalidate_all`] starts a new one.
#[derive(Default)]
struct Verdicts(Mutex<std::collections::HashMap<(Locale, String), crate::WordVerdict>>);

/// A pass's provider: the session's, asked only what is not remembered.
struct Remembering {
    provider: Arc<dyn SpellCheckProvider + Send + Sync>,
    verdicts: Arc<Verdicts>,
    /// Whether the provider checks a locale, asked once a pass.
    locales: std::cell::RefCell<std::collections::HashMap<Locale, bool>>,
}

impl SpellCheckProvider for Remembering {
    fn check_word(&self, word: &str, locale: &Locale) -> crate::WordVerdict {
        let key = (locale.clone(), word.to_owned());
        let remembered = |verdicts: &Verdicts| {
            verdicts
                .0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .get(&key)
                .copied()
        };
        if let Some(verdict) = remembered(&self.verdicts) {
            return verdict;
        }
        // Asked outside the lock: the provider may take its time.
        let verdict = self.provider.check_word(word, locale);
        let mut verdicts = self
            .verdicts
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if verdicts.len() >= REMEMBERED_WORDS {
            verdicts.clear();
        }
        verdicts.insert(key, verdict);
        verdict
    }

    fn suggestions(&self, word: &str, locale: &Locale, max_suggestions: usize) -> Vec<String> {
        self.provider.suggestions(word, locale, max_suggestions)
    }

    fn supports_locale(&self, locale: &Locale) -> bool {
        *self
            .locales
            .borrow_mut()
            .entry(locale.clone())
            .or_insert_with(|| self.provider.supports_locale(locale))
    }
}

/// An owned, `Send` snapshot of just the dirty paragraphs.
pub struct SpellSessionPass {
    identity: u64,
    id: u64,
    version: u64,
    provider: Arc<dyn SpellCheckProvider + Send + Sync>,
    locale: Locale,
    languages: Vec<SpellingLanguageSpan>,
    paragraphs: Vec<(usize, usize, String)>,
    verdicts: Arc<Verdicts>,
}

/// Opaque completion, accepted only by its originating current pass.
pub struct SpellSessionResult {
    identity: u64,
    id: u64,
    version: u64,
    paragraphs: Vec<(usize, Vec<MisspelledSpan>)>,
}

impl SpellSessionPass {
    /// Document byte ranges this pass will check (including paragraph terminators).
    pub fn ranges(&self) -> Vec<Range<usize>> {
        self.paragraphs
            .iter()
            .map(|(_, offset, text)| *offset..offset + text.len())
            .collect()
    }

    /// Run on any thread; no model references or signals cross the worker boundary.
    pub fn run(self) -> SpellSessionResult {
        // One provider/locale snapshot owns one cache across all dirty
        // paragraphs. Borrowing words is safe while this pass owns their text.
        let mut verdicts = std::collections::HashMap::new();
        let provider = Remembering {
            provider: self.provider.clone(),
            verdicts: self.verdicts.clone(),
            locales: Default::default(),
        };
        SpellSessionResult {
            identity: self.identity,
            id: self.id,
            version: self.version,
            paragraphs: self
                .paragraphs
                .iter()
                .map(|(index, offset, text)| {
                    (
                        *index,
                        scan_with_locales(
                            &provider,
                            text,
                            |byte| {
                                self.languages
                                    .iter()
                                    .find(|span| span.range.contains(&(*offset + byte)))
                                    .map_or_else(|| self.locale.clone(), |span| span.locale.clone())
                            },
                            &mut verdicts,
                        ),
                    )
                })
                .collect(),
        }
    }
}

impl SpellSession {
    /// Start a session over any model's flattened UTF-8 text.
    pub fn new(text: &str) -> Self {
        Self {
            identity: NEXT_SESSION.fetch_add(1, Ordering::Relaxed),
            paragraphs: paragraphs(text),
            provider: None,
            enabled: true,
            version: 0,
            next_pass: 0,
            active: None,
            locale: None,
            source: SpellingText::plain(text),
            verdicts: Default::default(),
            text_changes: 0,
            last_text_change: SpellTextChange::default(),
        }
    }

    /// How many times the text has changed, and what the last change kept.
    /// A caller that sees the count move by one across its own update knows
    /// which spans merely moved.
    pub fn text_change(&self) -> (u64, SpellTextChange) {
        (self.text_changes, self.last_text_change)
    }

    /// Flattened-document spans; unchanged paragraphs survive edits and shift
    /// with their new byte offsets, so their underlines never point at old bytes.
    pub fn spans(&self) -> Vec<MisspelledSpan> {
        let mut offset = 0;
        let mut spans = Vec::new();
        for p in &self.paragraphs {
            spans.extend(p.spans.iter().map(|s| MisspelledSpan {
                start: offset + s.start,
                end: offset + s.end,
            }));
            offset += p.text.len();
        }
        spans
    }

    /// Synchronize a committed edit. Equal prefix/suffix paragraphs retain their
    /// cache; the changed middle is dirty, including inserted or merged paragraphs.
    pub fn update(&mut self, text: &str) {
        self.update_source(&SpellingText::plain(text));
    }
    /// Synchronize authored locales even when source bytes are unchanged.
    /// Language changes invalidate old completions in the same session.
    pub fn update_source(&mut self, source: &SpellingText) {
        let metadata = self.source.languages != source.languages;
        if self.source == *source {
            return;
        }
        self.update_text(source.text());
        // Into the buffers already held: a document is not allocated anew
        // for every keystroke.
        self.source.text.clone_from(&source.text);
        self.source.languages.clone_from(&source.languages);
        if metadata {
            self.invalidate_all();
        }
    }
    /// Whether this snapshot still names the synchronized bytes and languages.
    pub fn source_matches(&self, source: &SpellingText) -> bool {
        self.source == *source
    }
    /// Monotonic source/dictionary generation used to refuse stale menu actions.
    pub fn generation(&self) -> u64 {
        self.version
    }
    fn update_text(&mut self, text: &str) {
        // The new text is only sliced here. Kept paragraphs stay where they
        // are with their results; text is copied for the changed ones alone.
        let next: Vec<&str> = text.split_inclusive('\n').collect();
        let prefix = self
            .paragraphs
            .iter()
            .zip(&next)
            .take_while(|(a, b)| a.text == **b)
            .count();
        if prefix == self.paragraphs.len() && prefix == next.len() {
            return;
        }
        let suffix = self.paragraphs[prefix..]
            .iter()
            .rev()
            .zip(next[prefix..].iter().rev())
            .take_while(|(a, b)| a.text == **b)
            .count();
        let kept_before: usize = next[..prefix].iter().map(|line| line.len()).sum();
        let kept_after: usize = next[next.len() - suffix..]
            .iter()
            .map(|line| line.len())
            .sum();
        let old_len: usize = self.paragraphs.iter().map(|p| p.text.len()).sum();
        let changed = prefix..self.paragraphs.len() - suffix;
        self.paragraphs.splice(
            changed,
            next[prefix..next.len() - suffix]
                .iter()
                .map(|line| Paragraph {
                    text: (*line).to_owned(),
                    spans: Vec::new(),
                    dirty: true,
                }),
        );
        self.version = self.version.wrapping_add(1);
        self.text_changes += 1;
        self.last_text_change = SpellTextChange {
            kept_before,
            old_kept_from: old_len - kept_after,
            new_kept_from: text.len() - kept_after,
        };
    }

    /// Invalidate dictionary-dependent results even when document bytes match.
    pub fn invalidate_all(&mut self) {
        self.version = self.version.wrapping_add(1);
        // A pass still running keeps the old memory; nothing reads it again.
        self.verdicts = Default::default();
        for p in &mut self.paragraphs {
            p.dirty = true;
            p.spans.clear();
        }
    }

    /// Replace the provider and reject all earlier dictionary results.
    pub fn install_provider(&mut self, provider: Arc<dyn SpellCheckProvider + Send + Sync>) {
        self.provider = Some(provider);
        self.invalidate_all();
    }

    /// The active dictionary for correction menus; disabled sessions expose none.
    pub fn provider(&self) -> Option<Arc<dyn SpellCheckProvider + Send + Sync>> {
        self.enabled.then(|| self.provider.clone()).flatten()
    }

    /// Opt-out clears published results and rejects an outstanding completion.
    pub fn set_enabled(&mut self, enabled: bool) {
        if self.enabled != enabled {
            self.enabled = enabled;
            self.invalidate_all();
        }
    }

    /// Prepare at most one outstanding pass. Further edits coalesce until its
    /// completion releases the slot. Disabled/provider-free sessions do no work.
    pub fn begin_pass(&mut self, locale: Locale) -> Option<SpellSessionPass> {
        let provider = self.provider()?;
        if self.locale.as_ref() != Some(&locale) {
            self.locale = Some(locale.clone());
            self.invalidate_all();
        }
        if self.active.is_some() {
            return None;
        }
        let mut offset = 0;
        let mut work = Vec::new();
        for (i, p) in self.paragraphs.iter().enumerate() {
            if p.dirty {
                work.push((i, offset, p.text.clone()));
            }
            offset += p.text.len();
        }
        if work.is_empty() {
            return None;
        }
        self.next_pass = self.next_pass.wrapping_add(1);
        self.active = Some(self.next_pass);
        Some(SpellSessionPass {
            identity: self.identity,
            id: self.next_pass,
            version: self.version,
            provider,
            locale,
            languages: self.source.languages.clone(),
            paragraphs: work,
            verdicts: self.verdicts.clone(),
        })
    }

    /// Accept only the active pass over the current model/dictionary version.
    /// Returns whether it landed; a stale result leaves dirty paragraphs pending.
    pub fn finish(&mut self, result: SpellSessionResult) -> bool {
        self.finish_accepting(result, |_, _| false)
    }

    /// Accept provider candidates through a UI-thread dictionary. The callback
    /// receives the exact candidate bytes and the same authored locale used by
    /// its provider pass; only a current pass may invoke it. Returns false for
    /// a stale pass, without consulting or publishing dictionary verdicts.
    pub fn finish_accepting(
        &mut self,
        mut result: SpellSessionResult,
        mut accepted: impl FnMut(&str, &Locale) -> bool,
    ) -> bool {
        if result.identity != self.identity || self.active != Some(result.id) {
            return false;
        }
        self.active = None;
        if !self.enabled || self.version != result.version {
            return false;
        }
        let fallback = self.locale.clone().unwrap_or_default();
        let mut offset = 0;
        for (index, paragraph) in self.paragraphs.iter().enumerate() {
            if let Some((_, spans)) = result.paragraphs.iter_mut().find(|(i, _)| *i == index) {
                spans.retain(|span| {
                    paragraph.text.get(span.start..span.end).is_none_or(|word| {
                        !accepted(word, &self.source.locale_at(offset + span.start, &fallback))
                    })
                });
            }
            offset += paragraph.text.len();
        }
        for (index, spans) in result.paragraphs {
            self.paragraphs[index].spans = spans;
            self.paragraphs[index].dirty = false;
        }
        true
    }

    /// Deterministic host/test path; supersedes any outstanding worker without
    /// replacing the installed dictionary used for future asynchronous passes.
    pub fn scan_blocking(
        &mut self,
        provider: &(dyn SpellCheckProvider + Send + Sync),
        locale: &Locale,
    ) {
        if !self.enabled {
            return;
        }
        self.version = self.version.wrapping_add(1);
        self.active = None;
        self.locale = Some(locale.clone());
        let mut verdicts = std::collections::HashMap::new();
        let mut offset = 0;
        for p in &mut self.paragraphs {
            p.spans = scan_with_locales(
                provider,
                &p.text,
                |byte| self.source.locale_at(offset + byte, locale),
                &mut verdicts,
            );
            p.dirty = false;
            offset += p.text.len();
        }
    }

    /// Seed document-coordinate ranges for geometry consumers and invalidate
    /// older worker completions. Invalid/out-of-document ranges are ignored.
    pub fn set_spans(&mut self, spans: Vec<MisspelledSpan>) {
        if !self.enabled {
            return;
        }
        self.version = self.version.wrapping_add(1);
        let mut offset = 0;
        for p in &mut self.paragraphs {
            p.spans = spans
                .iter()
                .filter(|s| s.start >= offset && s.end <= offset + p.text.len() && s.start <= s.end)
                .map(|s| MisspelledSpan {
                    start: s.start - offset,
                    end: s.end - offset,
                })
                .collect();
            p.dirty = false;
            offset += p.text.len();
        }
    }
}

fn paragraphs(text: &str) -> Vec<Paragraph> {
    text.split_inclusive('\n')
        .map(|text| Paragraph {
            text: text.to_owned(),
            spans: Vec::new(),
            dirty: true,
        })
        .collect()
}
