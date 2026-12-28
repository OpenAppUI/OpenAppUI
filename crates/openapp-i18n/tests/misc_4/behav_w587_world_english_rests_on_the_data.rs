//! **World English rests on the data** (card `w5-87`, the owner's ruling).
//!
//! An English strings locale with a known region that is not English's own and
//! has no English pair in CLDR formats as en-001 (World English). Two facts carry
//! the rule, and both are pinned here against the committed blob:
//!
//! - "CLDR has the pair" is an EXACT entry in the blob. That holds only because
//!   the datagen exports every CLDR locale as its own entry
//!   (`DeduplicationStrategy::None` + `DataLocaleFamily::with_descendants`); were
//!   the export deduplicated, en-GB would lose its entry and a British user would
//!   be sent to en-001.
//! - English's own region is ONE constant in the pairing place (production does
//!   not deserialize likely subtags). This file asks the DATA — a
//!   `LocaleExpander` over the blob, a dev-only edge — and asserts the rule treats
//!   the data's answer as English's own region.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use icu_provider::buf::{AsDeserializingBufferProvider, BufferMarker};
use icu_provider::prelude::*;
use icu_provider::DynamicDryDataProvider;
use icu_provider_blob::BlobDataProvider;
use openapp_geo::Locale;

static BLOB: &[u8] = include_bytes!("../../data/openapp_i18n_v01.postcard");

fn blob() -> BlobDataProvider {
    BlobDataProvider::try_new_from_static_blob(BLOB).expect("the committed blob deserializes")
}

fn locale(tag: &str) -> Locale {
    tag.parse()
        .unwrap_or_else(|_| panic!("{tag} is a valid BCP-47 tag"))
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=invariant-arm; mechanism=English's likely region, asked of the blob's likely-subtags data, is the region the World English rule treats as English's own (en + that region keeps en's pair, never en-001); a region without a pair is the control (en-001)
#[test]
fn englishs_own_region_in_the_data_is_the_rules() {
    let p = blob();
    let expander = icu_locale::LocaleExpander::try_new_common_unstable(&p.as_deserializing())
        .expect("the blob carries the likely-subtags data");
    let mut en: icu_locale::LanguageIdentifier = "en".parse().expect("en");
    expander.maximize(&mut en);
    let own = en
        .region
        .expect("the data maximizes en to a region")
        .to_string();
    let mut failures = Vec::new();
    let got = openapp_i18n::format_locale_for(&locale("en"), Some(&own));
    if got.as_bcp47() != format!("en-{own}") {
        failures.push(format!(
            "the data says English's own region is {own}, but format_locale_for(en, {own}) = {} — the rule's constant disagrees with the data",
            got.as_bcp47()
        ));
    }
    let control = openapp_i18n::format_locale_for(&locale("en"), Some("EG"));
    if control.as_bcp47() != "en-001" {
        failures.push(format!(
            "control: format_locale_for(en, EG) = {}, want en-001",
            control.as_bcp47()
        ));
    }
    assert!(
        failures.is_empty(),
        "[w5-87 English's own region]\n{}",
        failures.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=invariant-arm; mechanism=the blob keeps one exact entry per CLDR locale (en-GB, en-CH, en-GU, en-001 present; en-EG, en-SA absent), and the datagen exports with DeduplicationStrategy::None + with_descendants — the ground the pair question stands on
#[test]
fn the_blob_keeps_one_entry_per_cldr_locale() {
    let p = blob();
    let mut failures = Vec::new();
    for (tag, want) in [
        ("en-GB", true),
        ("en-CH", true),
        ("en-GU", true),
        ("en-001", true),
        ("en-EG", false),
        ("en-SA", false),
    ] {
        let dl: DataLocale = tag.parse().expect("tag");
        let mut metadata = DataRequestMetadata::default();
        metadata.silent = true;
        let req = DataRequest {
            id: DataIdentifierBorrowed::for_locale(&dl),
            metadata,
        };
        let has = DynamicDryDataProvider::<BufferMarker>::dry_load_data(
            &p,
            icu_decimal::provider::DecimalSymbolsV1::INFO,
            req,
        )
        .is_ok();
        if has != want {
            failures.push(format!("{tag}: an exact blob entry is {has}, want {want}"));
        }
    }
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../xtask/src/i18n_datagen.rs");
    let source =
        std::fs::read_to_string(&root).unwrap_or_else(|e| panic!("read {}: {e}", root.display()));
    let lexed = openapp_test_source::walk::lex(&source).expect("source-presence input must lex");
    let code: String = lexed
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join("\n");
    for needle in [
        "DeduplicationStrategy::None",
        "DataLocaleFamily::with_descendants",
    ] {
        if !code.contains(needle) {
            failures.push(format!("xtask/src/i18n_datagen.rs no longer exports with `{needle}` — the pair question would lose its ground"));
        }
    }
    assert!(
        failures.is_empty(),
        "[w5-87 one entry per CLDR locale]\n{}",
        failures.join("\n")
    );
}
