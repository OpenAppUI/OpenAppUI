//! Shared BCP-47 **truncation fallback** helper for the C4 formatter families.
//!
//! The committed blob ships the languages of the widget catalog table (the
//! datagen reads them from `BUNDLED_WIDGET_CATALOGS`) with their
//! CLDR descendants, and a raw `BlobDataProvider` does NOT fallback at runtime. So a caller locale carrying a region (e.g. `en-US`,
//! `ar-EG`, `de-DE`) would MISS the data on a direct construction — the icu
//! constructor returns a `Missing data` error and the wrapper panics.
//!
//! This module owns the ONE truncation-fallback implementation that both
//! [`crate::format::date`] and [`crate::format::number`] route through (the
//! FORMAT-family `en-US -> en` rule): walk the standard BCP-47
//! truncation chain (`en-US` -> `en`, **preserving the `-u-…` extension** on
//! every step), constructing the formatter on the first data-bearing step. This
//! is the language-data fallback every locale-aware consumer performs; it adds no
//! dependency. Each step builds from a [`StepProvider`] whose requests are silent
//! when a later step of the same language will serve them, so only a
//! language's own miss prints icu_provider's "Missing data" line.
//!
//! The two halves were previously duplicated as `date::fallback_chain` +
//! `date::construct_over_chain`; they are factored here verbatim (the date path
//! stays byte-identical) and the number path is routed through the SAME code so
//! its `decimal_formatter_for` / `cardinal_rules_for` seams stop panicking for a
//! region locale.

use icu_locale::Locale as IcuLocale;
use icu_provider::buf::BufferMarker;
use icu_provider::{DataError, DataMarkerInfo, DataRequest, DataResponse, DynamicDataProvider};
use icu_provider_blob::BlobDataProvider;

/// The data provider one step of the fallback chain builds from:
/// the committed blob, its requests SILENT when a later step of the chain has
/// the same language — that language's own data will serve the request, so the
/// miss is the expected exploratory kind icu_provider's `silent` flag exists
/// for, and it prints no "Missing data" line. A miss of the language itself
/// (no later step of it) stays loud: that is a real data gap.
pub(crate) struct StepProvider {
    blob: BlobDataProvider,
    silent: bool,
}

impl StepProvider {
    /// A step over the committed blob; `silent` when a later step of the same
    /// lookup will serve the request (the region-keyed week-data
    /// chain builds its own steps).
    pub(crate) fn over_blob(silent: bool) -> Self {
        StepProvider {
            blob: crate::data_provider::provider(),
            silent,
        }
    }
}

impl DynamicDataProvider<BufferMarker> for StepProvider {
    fn load_data(
        &self,
        marker: DataMarkerInfo,
        mut req: DataRequest,
    ) -> Result<DataResponse<BufferMarker>, DataError> {
        req.metadata.silent |= self.silent;
        self.blob.load_data(marker, req)
    }
}

/// Does the committed blob carry an EXACT entry for `locale`?
/// The data question behind World English: the datagen exports every CLDR
/// locale as its own entry (`DeduplicationStrategy::None` + `with_descendants`),
/// so an exact entry means CLDR has the locale. A dry load of one locale-keyed
/// marker — a binary search in the blob, nothing deserialized. Extensions do
/// not take part (a data identifier carries none).
pub(crate) fn has_exact_entry(locale: &crate::Locale) -> bool {
    use icu_provider::DynamicDryDataProvider;
    let icu = crate::bridge::to_icu_locale(locale);
    let data_locale = icu_provider::DataLocale::from(&icu);
    let mut metadata = icu_provider::DataRequestMetadata::default();
    metadata.silent = true;
    let req = DataRequest {
        id: icu_provider::DataIdentifierBorrowed::for_locale(&data_locale),
        metadata,
    };
    let marker = <icu_decimal::provider::DecimalSymbolsV1 as icu_provider::DataMarker>::INFO;
    DynamicDryDataProvider::<BufferMarker>::dry_load_data(
        &crate::data_provider::provider(),
        marker,
        req,
    )
    .is_ok()
}

/// For each step of `chain`: is a miss there silent? Decided from the CHAIN — a
/// step is silent iff a LATER step has the same language (`en-US` before `en`,
/// `de-FR` before `de`); the language's own step, and the `en` ultimate
/// fallback for another language, are loud.
pub(crate) fn silent_steps(chain: &[IcuLocale]) -> Vec<bool> {
    chain
        .iter()
        .enumerate()
        .map(|(i, step)| {
            chain[i + 1..]
                .iter()
                .any(|later| later.id.language == step.id.language)
        })
        .collect()
}

/// The BCP-47 truncation fallback chain for an icu locale, preserving the `-u-…`
/// extension on every step, then terminating at the guaranteed-present `en`:
/// `en-US-u-nu-latn` -> `[en-US-u-nu-latn, en-u-nu-latn, en]`. The shipped blob
/// has only the language-level locales, so this reaches `en` data for an `en-US`
/// request.
///
/// The chain is ordered most-specific first (the full tag), then each successive
/// truncation of the language-script-region prefix, down to the bare language
/// subtag, and finally bare `en` as the **ultimate fallback**.
///
/// # The `en` ultimate fallback (why an unshipped locale no longer panics)
///
/// The truncation steps only reach data for a locale whose LANGUAGE is one of the
/// shipped locales (the blob manifest's `en`/`ja`/`ar`/`de`/`fr`/`es`/`it`) — a
/// request for `th`, `zh`, `hi`, … has
/// no data at any truncation step. A `Locale` is a caller-supplied tag (an OS
/// preference, an `Accept-Language` header, a config value), so a locale outside
/// the shipped set is ordinary input, NOT a corrupt blob — and it must not abort
/// the process. Appending bare `en` (always present — it is one of the shipped
/// locales, guarded by the blob freshness witness) means such a request renders in
/// English rather than panicking on `Missing data`. This is the standard i18n
/// "fall back to a base locale, don't crash" contract (gettext / ICU / browsers all
/// do it).
///
/// Loudness is preserved for the case that IS a fault: if even `en` fails to
/// construct, the caller's panicking [`construct_over_chain`] still fires — a
/// missing `en` marker is a corrupt/mis-filtered blob (a build-artifact fault),
/// where a panic is the honest response and a silent wrong answer would be worse.
///
/// `en` is appended only when the chain does not already reach it (so an `en-*`
/// request does not retry it redundantly).
pub(crate) fn fallback_chain(loc: &IcuLocale) -> Vec<IcuLocale> {
    let tag = loc.to_string();
    let (base, ext) = match tag.split_once("-u-") {
        Some((b, e)) => (b.to_string(), Some(e.to_string())),
        None => (tag.clone(), None),
    };
    let parts: Vec<&str> = base.split('-').collect();
    let mut out = Vec::new();
    for n in (1..=parts.len()).rev() {
        let prefix = parts[..n].join("-");
        let candidate = match &ext {
            Some(e) => format!("{prefix}-u-{e}"),
            None => prefix,
        };
        if let Ok(parsed) = IcuLocale::try_from_str(&candidate) {
            out.push(parsed);
        }
    }
    if out.is_empty() {
        out.push(loc.clone());
    }
    // Ultimate fallback: bare `en`, guaranteed present in the committed blob. This
    // is what turns an unshipped-locale request from a panic into an English
    // rendering (see the doc above). Deduped so an `en-*` request does not append a
    // redundant retry; the extension is intentionally dropped (once the requested
    // language is abandoned entirely, a `-u-nu-thai` override no longer applies).
    if !out.iter().any(|l| l.to_string() == "en") {
        let en = IcuLocale::try_from_str("en").expect("`en` is a valid BCP-47 tag");
        out.push(en);
    }
    out
}

/// Try `build` for each step of the locale's truncation fallback chain (which now
/// terminates at the guaranteed-present `en` — see [`fallback_chain`]), returning
/// the first value that constructs (i.e. has data in the blob).
///
/// Panics with the last error only if EVERY step — including the `en` ultimate
/// fallback — fails. Because `en` is always present in the committed blob, that can
/// no longer happen for a merely-unshipped locale (`th`/`zh`/… now render in
/// English); a panic here therefore means the blob is corrupt or mis-filtered (even
/// `en` is absent), a build-artifact fault the blob freshness witness guards, not a
/// recoverable runtime condition.
///
/// Parameterized over BOTH the constructed value `T` and the builder error `E`
/// (the date path's `DateTimeFormatterLoadError` and the number path's
/// `DataError`) so the ONE chain-walk serves every C4 formatter family. The
/// builder receives the icu preferences derived from each chain step via the
/// caller-supplied `prefs_of` adapter (the icu preference types differ per
/// formatter family — `DateTimeFormatterPreferences` /
/// `DecimalFormatterPreferences` / `PluralRulesPreferences` — and are all
/// `From<&IcuLocale>`).
pub(crate) fn construct_over_chain<P, T, E, FP, FB>(
    icu_locale: &IcuLocale,
    prefs_of: FP,
    build: FB,
) -> T
where
    FP: FnMut(&IcuLocale) -> P,
    FB: FnMut(P, &StepProvider) -> Result<T, E>,
    E: std::fmt::Debug,
{
    match try_construct_over_chain(icu_locale, prefs_of, build) {
        Ok(f) => f,
        Err(last_err) => panic!(
            "openapp-i18n: no committed-blob data for {:?} even after the `en` ultimate fallback \
             (fallback chain {:?}) — the blob is corrupt or mis-filtered (its `en` markers are \
             absent): {:?}",
            icu_locale.to_string(),
            fallback_chain(icu_locale)
                .iter()
                .map(|l| l.to_string())
                .collect::<Vec<_>>(),
            last_err
        ),
    }
}

/// The FALLIBLE half of [`construct_over_chain`]: walk the same truncation chain,
/// but hand the last error back instead of panicking.
///
/// [`construct_over_chain`] is right for the closed-world formatters (`date`,
/// `number`), whose only variable is the locale — the shipped locale set is fixed
/// and blob-guaranteed, so a miss there is a corrupt-blob fault and panicking is
/// the honest response.
///
/// It is WRONG for [`crate::format::currency`]'s `Name` style and
/// [`crate::format::unit`], because those load data keyed by a **marker attribute**
/// derived from a CALLER-SUPPLIED string (the ISO-4217 code / the CLDR unit
/// identifier). Those sets are open, so a typo or an exotic-but-valid identifier is
/// an ordinary miss, not a corrupt blob — and turning it into a panic deep inside
/// ICU would be exactly the kind of error-prone surface a total API must not have.
/// Those two paths route through THIS function and degrade deterministically (see
/// their module docs) instead.
pub(crate) fn try_construct_over_chain<P, T, E, FP, FB>(
    icu_locale: &IcuLocale,
    mut prefs_of: FP,
    mut build: FB,
) -> Result<T, E>
where
    FP: FnMut(&IcuLocale) -> P,
    FB: FnMut(P, &StepProvider) -> Result<T, E>,
    E: std::fmt::Debug,
{
    let chain = fallback_chain(icu_locale);
    let mut last_err = None;
    for (step, silent) in chain.iter().zip(silent_steps(&chain)) {
        let prefs = prefs_of(step);
        let provider = StepProvider {
            blob: crate::data_provider::provider(),
            silent,
        };
        match build(prefs, &provider) {
            Ok(f) => return Ok(f),
            Err(e) => last_err = Some(e),
        }
    }
    // `fallback_chain` never returns an empty chain (it falls back to the input
    // locale itself), so at least one `build` ran and `last_err` is populated.
    Err(last_err.expect("fallback_chain is never empty, so build() ran at least once"))
}

#[cfg(test)]
mod silence_tests {
    use super::{fallback_chain, silent_steps};
    use icu_locale::Locale as IcuLocale;

    fn steps(tag: &str) -> Vec<(String, bool)> {
        let chain = fallback_chain(&IcuLocale::try_from_str(tag).expect("a valid tag"));
        chain
            .iter()
            .map(ToString::to_string)
            .zip(silent_steps(&chain))
            .collect()
    }

    /// Silence is decided from the chain: a step a later step of
    /// the same language will serve is silent; the language's own step and the
    /// `en` fallback of another language are loud.
    #[test]
    fn a_step_is_silent_when_its_language_comes_later() {
        let silent = |s: &str| (s.to_owned(), true);
        let loud = |s: &str| (s.to_owned(), false);
        assert_eq!(steps("en-US"), vec![silent("en-US"), loud("en")]);
        assert_eq!(
            steps("de-FR"),
            vec![silent("de-FR"), loud("de"), loud("en")]
        );
        assert_eq!(steps("es"), vec![loud("es"), loud("en")]);
        assert_eq!(
            steps("sr-Latn-RS"),
            vec![
                silent("sr-Latn-RS"),
                silent("sr-Latn"),
                loud("sr"),
                loud("en")
            ]
        );
        assert_eq!(
            steps("ar-EG-u-nu-latn"),
            vec![silent("ar-EG-u-nu-latn"), loud("ar-u-nu-latn"), loud("en")]
        );
    }
}
