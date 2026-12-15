//! POSIX environment locale preferences.

use openapp_geo::Locale;
use openapp_signals::Signal;

/// Convert a POSIX locale name to a BCP-47 tag. C/POSIX have no language.
pub fn posix_locale_to_bcp47(value: &str) -> Option<String> {
    let (name, modifier) = value.split_once('@').unwrap_or((value, ""));
    let name = name.split('.').next()?.trim();
    if name.is_empty() || name.eq_ignore_ascii_case("C") || name.eq_ignore_ascii_case("POSIX") {
        return None;
    }
    let mut parts = name.split('_');
    let language = parts.next()?;
    let script = match modifier {
        "latin" => Some("Latn"),
        "cyrillic" => Some("Cyrl"),
        _ => None,
    };
    Some(
        std::iter::once(language)
            .chain(script)
            .chain(parts)
            .collect::<Vec<_>>()
            .join("-"),
    )
}

/// Read the GNU LANGUAGE list followed by the effective POSIX locale.
/// Empty variables are ignored; LANGUAGE is ignored in the C/POSIX locale.
pub fn preferred_locales(env: impl Fn(&str) -> Option<String>) -> Vec<Locale> {
    let effective = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .find_map(|key| env(key).filter(|s| !s.is_empty()));
    let Some(base) = effective.as_deref().and_then(posix_locale_to_bcp47) else {
        return vec![Locale::EN_US];
    };
    let mut tags = env("LANGUAGE")
        .unwrap_or_default()
        .split(':')
        .filter_map(posix_locale_to_bcp47)
        .collect::<Vec<_>>();
    tags.push(base);
    crate::locale::parse_preferred_tags(tags.iter().map(String::as_str))
}

/// Effective POSIX numeric-format region, independently of LANGUAGE ordering.
pub fn formatting_region(env: impl Fn(&str) -> Option<String>) -> Option<String> {
    let value = ["LC_ALL", "LC_NUMERIC", "LANG"]
        .into_iter()
        .find_map(|key| env(key).filter(|value| !value.is_empty()))?;
    crate::locale::formatting_region_from_tag(&posix_locale_to_bcp47(&value)?)
}

/// Linux's static per-login language preference source.
pub struct LinuxLocaleSource {
    locales: Signal<Vec<Locale>>,
    region: Signal<Option<String>>,
}

impl LinuxLocaleSource {
    /// Capture preferences from the current process environment.
    pub fn new() -> Self {
        Self {
            locales: Signal::new(preferred_locales(|key| openapp_env::var(key).ok())),
            region: Signal::new(formatting_region(|key| openapp_env::var(key).ok())),
        }
    }
}

impl Default for LinuxLocaleSource {
    fn default() -> Self {
        Self::new()
    }
}

impl crate::LocaleSource for LinuxLocaleSource {
    fn locales_signal(&self) -> Signal<Vec<Locale>> {
        self.locales.clone()
    }
    fn region_signal(&self) -> Signal<Option<String>> {
        self.region.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn posix_names_and_language_precedence() {
        assert_eq!(
            posix_locale_to_bcp47("de_DE.UTF-8").as_deref(),
            Some("de-DE")
        );
        assert_eq!(
            posix_locale_to_bcp47("sr_RS@latin").as_deref(),
            Some("sr-Latn-RS")
        );
        assert_eq!(
            posix_locale_to_bcp47("sr_RS@cyrillic").as_deref(),
            Some("sr-Cyrl-RS")
        );
        for name in ["", "C", "POSIX", "C.UTF-8"] {
            assert_eq!(posix_locale_to_bcp47(name), None);
        }
        let read = |key: &str| match key {
            "LANGUAGE" => Some("fr:en_GB:fr".into()),
            "LANG" => Some("de_DE.UTF-8".into()),
            _ => None,
        };
        let expected = crate::locale::parse_preferred_tags(["fr", "en-GB", "de-DE"]);
        assert_eq!(preferred_locales(read), expected);
        assert_eq!(
            preferred_locales(|key| if key == "LC_ALL" {
                Some("C.UTF-8".into())
            } else {
                read(key)
            }),
            vec![Locale::EN_US]
        );
        assert_eq!(preferred_locales(|_| None), vec![Locale::EN_US]);
    }
}
