//! Pure-Rust Hunspell dictionaries and app-private personal words.

use super::{SpellCheckProvider, WordVerdict};
use openapp_geo::Locale;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

#[path = "hunspell_text.rs"]
mod hunspell_text;

#[derive(Default)]
struct State {
    dictionaries: HashMap<String, Option<spellbook::Dictionary>>,
    ignored: HashMap<String, HashSet<String>>,
    learned: HashMap<PathBuf, HashSet<String>>,
}

/// Hunspell-backed provider. Construction is cheap; each locale's dictionary
/// loads lazily on the spellcheck worker and is shared by subsequent passes.
#[derive(Clone)]
pub struct HunspellProvider {
    roots: Arc<Vec<PathBuf>>,
    state: Arc<Mutex<State>>,
    personal_root: Option<PathBuf>,
}

impl HunspellProvider {
    /// Shared provider over DICPATH and the XDG/system Hunspell directories.
    pub fn shared() -> Self {
        static PROVIDER: OnceLock<HunspellProvider> = OnceLock::new();
        PROVIDER
            .get_or_init(|| {
                let mut roots = std::env::var_os("DICPATH")
                    .map(|paths| std::env::split_paths(&paths).collect::<Vec<_>>())
                    .unwrap_or_default();
                if let Some(home) = std::env::var_os("XDG_DATA_HOME")
                    .map(PathBuf::from)
                    .filter(|p| p.is_absolute())
                    .or_else(|| {
                        std::env::var_os("HOME")
                            .map(PathBuf::from)
                            .filter(|p| p.is_absolute())
                            .map(|p| p.join(".local/share"))
                    })
                {
                    roots.push(home.join("hunspell"));
                }
                let data_dirs = std::env::var_os("XDG_DATA_DIRS")
                    .filter(|v| !v.is_empty())
                    .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
                roots.extend(
                    std::env::split_paths(&data_dirs)
                        .filter(|p| p.is_absolute())
                        .map(|p| p.join("hunspell")),
                );
                roots.extend([
                    PathBuf::from("/usr/share/hunspell"),
                    PathBuf::from("/usr/share/myspell"),
                ]);
                Self::from_roots(roots, None)
            })
            .clone()
    }

    fn from_roots(roots: Vec<PathBuf>, personal_root: Option<PathBuf>) -> Self {
        Self {
            roots: Arc::new(roots),
            state: Arc::new(Mutex::new(State::default())),
            personal_root,
        }
    }

    fn dictionary<'a>(
        &self,
        state: &'a mut State,
        locale: &Locale,
    ) -> Option<&'a spellbook::Dictionary> {
        let tag = locale.to_string();
        state.dictionaries.entry(tag.clone()).or_insert_with(|| {
            let names = [tag.replace('-', "_"), locale.language().to_string()];
            for root in self.roots.iter() {
                for name in &names {
                    let Ok(aff) = std::fs::read(root.join(format!("{name}.aff"))) else { continue; };
                    let Ok(dic) = std::fs::read(root.join(format!("{name}.dic"))) else { continue; };
                    let (aff, dic) = hunspell_text::read(&aff, &dic);
                    match spellbook::Dictionary::new(&aff, &dic) {
                        Ok(dict) => return Some(dict),
                        Err(error) => log::warn!("Hunspell dictionary {name} in {}: {error}", root.display()),
                    }
                }
            }
            openapp_trace::event!("spellcheck::linux::dictionary_unavailable", "locale" => tag.as_str());
            None
        }).as_ref()
    }

    fn personal_path(&self, locale: &Locale) -> Option<PathBuf> {
        let root = self.personal_root.clone().or_else(|| {
            let app_id = crate::app_identity::current()?;
            crate::app_data_dir(&app_id).ok()
        })?;
        Some(root.join(format!("spell-{}.txt", locale)))
    }

    fn learned(&self, state: &mut State, word: &str, locale: &Locale) -> bool {
        let Some(path) = self.personal_path(locale) else {
            return false;
        };
        state
            .learned
            .entry(path.clone())
            .or_insert_with(|| {
                std::fs::read_to_string(path)
                    .unwrap_or_default()
                    .lines()
                    .map(str::to_owned)
                    .collect()
            })
            .contains(word)
    }

    /// Learn a word persistently in this application's per-locale word list.
    /// Returns an error when no app identity or writable data directory exists.
    pub fn learn_word(&self, word: &str, locale: &Locale) -> std::io::Result<()> {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        if word.is_empty() || word.contains(['\n', '\r', '\0']) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "invalid personal word",
            ));
        }
        let path = self.personal_path(locale).ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "spellcheck requires an app_id",
            )
        })?;
        std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")))?;
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if self.learned(&mut state, word, locale) {
            return Ok(());
        }
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&path)?;
        writeln!(file, "{word}")?;
        file.sync_data()?;
        state.learned.entry(path).or_default().insert(word.into());
        Ok(())
    }

    /// Ignore a word only for this process session and locale.
    pub fn ignore_word(&self, word: &str, locale: &Locale) {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .ignored
            .entry(locale.to_string())
            .or_default()
            .insert(word.into());
    }
}

impl SpellCheckProvider for HunspellProvider {
    fn check_word(&self, word: &str, locale: &Locale) -> WordVerdict {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if state
            .ignored
            .get(&locale.to_string())
            .is_some_and(|words| words.contains(word))
            || self.learned(&mut state, word, locale)
        {
            return WordVerdict::Correct;
        }
        match self.dictionary(&mut state, locale) {
            Some(dict) if !dict.check(word) => WordVerdict::MisSpelled,
            _ => WordVerdict::Correct,
        }
    }
    fn suggestions(&self, word: &str, locale: &Locale, max_suggestions: usize) -> Vec<String> {
        if max_suggestions == 0 {
            return Vec::new();
        }
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        let mut suggestions = Vec::new();
        if let Some(dict) = self.dictionary(&mut state, locale) {
            dict.suggest(word, &mut suggestions);
        }
        suggestions.truncate(max_suggestions);
        suggestions
    }
    fn supports_locale(&self, locale: &Locale) -> bool {
        self.dictionary(
            &mut self.state.lock().unwrap_or_else(|p| p.into_inner()),
            locale,
        )
        .is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Dictionaries from before UTF-8, with a flag that is no ASCII letter, as
    /// Polish and Hungarian have them.
    #[test]
    fn a_dictionary_in_another_encoding_is_read() {
        let root = std::env::temp_dir().join(format!("openapp-spell-set-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let write = |name: &str, aff: &[u8], dic: &[u8]| {
            std::fs::write(root.join(format!("{name}.aff")), aff).unwrap();
            std::fs::write(root.join(format!("{name}.dic")), dic).unwrap();
        };
        write(
            "pl_PL",
            b"SET ISO8859-2\nTRY \xbf\xf3\xb3w\nSFX \xb1 Y 1\nSFX \xb1 0 ie .\nSFX \xb2 Y 1\nSFX \xb2 0 em .\n",
            b"2\n\xbf\xf3\xb3w/\xb1\nkot/\xb2\n",
        );
        write(
            "hu_HU",
            b"SET UTF-8\nAF 2\nAF \xc3\xb6\nAF \xb6\nSFX \xc3 Y 1\nSFX \xc3 0 ek .\nSFX \xb6 Y 1\nSFX \xb6 0 et .\n",
            "2\nkönyv/1\nszék/2\n".as_bytes(),
        );
        let provider = HunspellProvider::from_roots(vec![root.clone()], Some(root.join("own")));
        for (tag, right, wrong) in [
            (
                "pl-PL",
                ["żółw", "żółwie", "kotem"],
                ["żółwem", "kotie", "zolw"],
            ),
            (
                "hu-HU",
                ["könyvek", "könyvet", "széket"],
                ["székek", "konyv", "szék1"],
            ),
        ] {
            let locale: Locale = tag.parse().unwrap();
            assert!(provider.supports_locale(&locale), "{tag}");
            let correct = |word: &&str| provider.check_word(word, &locale) == WordVerdict::Correct;
            assert_eq!(
                right.iter().filter(|word| !correct(word)).count(),
                0,
                "{tag}"
            );
            assert_eq!(
                wrong.iter().filter(|word| correct(word)).count(),
                0,
                "{tag}"
            );
        }
        let polish: Locale = "pl-PL".parse().unwrap();
        assert!(provider
            .suggestions("żołw", &polish, 3)
            .contains(&"żółw".to_string()));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn fixture_dictionary_personal_words_and_missing_locales() {
        let root = std::env::temp_dir().join(format!("openapp-spell-{}", std::process::id()));
        let personal = root.join("personal");
        let dictionary =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../openapp-text/test_dictionaries");
        let provider =
            HunspellProvider::from_roots(vec![dictionary.clone()], Some(personal.clone()));
        assert!(provider.supports_locale(&Locale::EN_US));
        assert_eq!(
            provider.check_word("helo", &Locale::EN_US),
            WordVerdict::MisSpelled
        );
        assert!(provider
            .suggestions("helo", &Locale::EN_US, 8)
            .contains(&"hello".to_string()));
        provider.learn_word("helo", &Locale::EN_US).unwrap();
        assert_eq!(
            provider.check_word("helo", &Locale::EN_US),
            WordVerdict::Correct
        );
        let reopened = HunspellProvider::from_roots(vec![dictionary], Some(personal));
        assert_eq!(
            reopened.check_word("helo", &Locale::EN_US),
            WordVerdict::Correct
        );
        provider.ignore_word("helloo", &Locale::EN_US);
        assert_eq!(
            provider.check_word("helloo", &Locale::EN_US),
            WordVerdict::Correct
        );
        assert_eq!(
            reopened.check_word("helloo", &Locale::EN_US),
            WordVerdict::MisSpelled
        );
        let missing: Locale = "zz-ZZ".parse().unwrap();
        assert!(!provider.supports_locale(&missing));
        assert_eq!(
            provider.check_word("anything", &missing),
            WordVerdict::Correct
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
