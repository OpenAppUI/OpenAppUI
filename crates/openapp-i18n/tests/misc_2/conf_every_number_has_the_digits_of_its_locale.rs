//! **A measurement and a relative time have the digits and marks of their
//! locale**, as the plain number beside them has. Their words come from the
//! language alone, and `es` writes 12.345,5 where `es-MX` writes 12,345.5.
#![forbid(unsafe_code)]

use openapp_geo::Locale;
use openapp_i18n::format::relative_time::RelativeTimeUnit;
use openapp_i18n::format::{value, Value};

const PLACES: [&str; 10] = [
    "ar-SA",
    "ar-EG",
    "ar-AE",
    "ar-SA-u-nu-latn",
    "es-MX",
    "es-ES",
    "de-CH",
    "de-AT",
    "en-IN",
    "en-US",
];

#[test]
fn a_number_with_words_is_written_as_the_number_alone() {
    for tag in PLACES {
        let locale = Locale::from_bcp47(tag);
        for n in [25.0, 12_345.5, 1_234_567.0] {
            let alone = value(&Value::number(n, Default::default()), &locale);
            let hour = RelativeTimeUnit::Hour;
            for (what, number) in [
                ("unit", Value::unit(n, "kilometer", Default::default())),
                (
                    "below zero",
                    Value::unit(-n, "kilometer", Default::default()),
                ),
                ("past", Value::relative(-n, hour, Default::default())),
                ("future", Value::relative(n, hour, Default::default())),
            ] {
                let shown = value(&number, &locale);
                assert!(shown.contains(&alone), "{tag} {what}: {shown}, not {alone}");
            }
        }
    }
}
