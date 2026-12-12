//! **Every locale of a bundled catalog directory defines what `en-US` defines.**
//!
//! Card `w5-103` checks the widget catalog TABLE for completeness. This is the
//! directory sweep beside it: every `crates/<crate>/i18n/<locale>/` is compared
//! with the crate's `en-US` directory — the same `.ftl` files, and per file the
//! same message ids, the same attributes on each message and the same terms.
//! A locale that lacks a file, a message added to `en-US` alone (the
//! PrintPreview `preview-*` keys, 2026-11-06: 43 ids in `en-US` only, six
//! locales showing raw key names) and a message left over in one locale are
//! each a named finding. No table is consulted, so a catalog directory a crate
//! adds later is swept without enrolment; catalogs under a crate's `tests/`
//! are fixtures, not bundled catalogs, and are not walked.
//!
//! The arms:
//! - parity — no findings over the repository's `crates/*/i18n` directories;
//! - the detector self-test — the sweep names a missing locale file, a missing
//!   message, an extra message, a changed attribute set and a missing term;
//! - the sweep sees the catalogs — `openapp-widgets` and `openapp-scene` are
//!   among the directories walked, so an empty walk cannot pass as green.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use fluent_syntax::ast::Entry;

/// The source language every other locale is compared with.
const SOURCE: &str = "en-US";

/// What one catalog defines: each message with its attribute names, and the terms.
#[derive(Debug, Default, PartialEq, Eq)]
struct Ids {
    messages: BTreeMap<String, BTreeSet<String>>,
    terms: BTreeSet<String>,
}

/// The ids of one catalog text — or why it does not parse.
fn ids(ftl: &str) -> Result<Ids, String> {
    let resource =
        fluent_syntax::parser::parse(ftl).map_err(|(_, errors)| format!("{errors:?}"))?;
    let mut out = Ids::default();
    for entry in &resource.body {
        match entry {
            Entry::Message(message) => {
                let attributes = message
                    .attributes
                    .iter()
                    .map(|attribute| attribute.id.name.to_string())
                    .collect();
                out.messages.insert(message.id.name.to_string(), attributes);
            }
            Entry::Term(term) => {
                out.terms.insert(term.id.name.to_string());
            }
            _ => {}
        }
    }
    Ok(out)
}

fn read_ids(path: &Path) -> Result<Ids, String> {
    let text =
        std::fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    ids(&text).map_err(|e| format!("{} does not parse: {e}", path.display()))
}

/// The names of the entries of `dir` that `keep` admits, sorted.
fn entries(dir: &Path, keep: impl Fn(&Path) -> bool) -> BTreeSet<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return BTreeSet::new();
    };
    entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| keep(path))
        .filter_map(|path| path.file_name().map(|n| n.to_string_lossy().into_owned()))
        .collect()
}

/// Every `crates/<crate>/i18n` directory under `crates`, sorted. Only a crate's
/// own `i18n` directory is a catalog home; `tests/fixtures/i18n` is not.
fn catalog_homes(crates: &Path) -> Vec<PathBuf> {
    entries(crates, |p| p.is_dir())
        .into_iter()
        .map(|name| crates.join(name).join("i18n"))
        .filter(|home| home.is_dir())
        .collect()
}

/// `path` relative to `base`, its parts joined by `/` on every host (a
/// displayed Windows path joins them with `\`).
fn label_of(path: &Path, base: &Path) -> String {
    path.strip_prefix(base)
        .unwrap_or(path)
        .components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// The parity findings over every catalog home under `crates`.
fn parity_findings(crates: &Path) -> Vec<String> {
    let mut findings = Vec::new();
    for home in catalog_homes(crates) {
        let label = label_of(&home, crates);
        let locales = entries(&home, |p| p.is_dir());
        if !locales.contains(SOURCE) {
            findings.push(format!("{label}: no `{SOURCE}` directory"));
            continue;
        }
        let source_dir = home.join(SOURCE);
        let is_ftl = |p: &Path| p.is_file() && p.extension().is_some_and(|e| e == "ftl");
        let source_files = entries(&source_dir, is_ftl);
        for locale in locales.iter().filter(|l| l.as_str() != SOURCE) {
            let locale_dir = home.join(locale);
            let locale_files = entries(&locale_dir, is_ftl);
            for file in source_files.difference(&locale_files) {
                findings.push(format!("{label}/{locale}: lacks `{file}`"));
            }
            for file in locale_files.difference(&source_files) {
                findings.push(format!("{label}/{locale}: `{file}` has no `{SOURCE}` twin"));
            }
            for file in source_files.intersection(&locale_files) {
                let (source, other) = match (
                    read_ids(&source_dir.join(file)),
                    read_ids(&locale_dir.join(file)),
                ) {
                    (Ok(s), Ok(o)) => (s, o),
                    (Err(e), _) | (_, Err(e)) => {
                        findings.push(e);
                        continue;
                    }
                };
                let at = format!("{label}/{locale}/{file}");
                for (id, attributes) in &source.messages {
                    match other.messages.get(id) {
                        None => findings.push(format!("{at}: lacks `{id}`")),
                        Some(got) if got != attributes => findings.push(format!(
                            "{at}: `{id}` has the attributes {got:?}, `{SOURCE}` has {attributes:?}"
                        )),
                        Some(_) => {}
                    }
                }
                for id in other.messages.keys() {
                    if !source.messages.contains_key(id) {
                        findings.push(format!("{at}: `{id}` is not in `{SOURCE}`"));
                    }
                }
                for term in source.terms.difference(&other.terms) {
                    findings.push(format!("{at}: lacks the term `-{term}`"));
                }
                for term in other.terms.difference(&source.terms) {
                    findings.push(format!("{at}: the term `-{term}` is not in `{SOURCE}`"));
                }
            }
        }
    }
    findings
}

/// The repository's `crates` directory, two levels above this crate's manifest.
fn crates_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates")
}

// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=source-arm; mechanism=every locale directory of every crate's i18n home has the en-US files, and per file the en-US message ids, attribute sets and terms, no more and no less
#[test]
fn every_locale_defines_what_en_us_defines() {
    let findings = parity_findings(&crates_dir());
    assert!(
        findings.is_empty(),
        "[catalog-parity] {} findings:\n{}",
        findings.len(),
        findings.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=source-arm; mechanism=the walk reaches the widget and scene catalog homes and skips test fixtures, so an empty walk is never a green
#[test]
fn the_sweep_reaches_the_bundled_catalog_homes() {
    let crates = crates_dir();
    let homes: Vec<String> = catalog_homes(&crates)
        .iter()
        .map(|h| label_of(h, &crates))
        .collect();
    for want in ["openapp-widgets/i18n", "openapp-scene/i18n"] {
        assert!(
            homes.contains(&want.to_string()),
            "the sweep walks {want}: {homes:?}"
        );
    }
    assert!(
        homes.iter().all(|h| !h.contains("tests")),
        "fixtures are not catalog homes: {homes:?}"
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=detector-self-test; mechanism=the sweep names a missing file, a missing message, an extra message, a changed attribute set and a missing term, each once
#[test]
fn the_parity_check_names_each_kind_of_gap() {
    let root = std::env::temp_dir().join(format!(
        "openapp-catalog-parity-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    let write = |rel: &str, text: &str| {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        std::fs::write(path, text).expect("write");
    };
    write(
        "planted/i18n/en-US/a.ftl",
        "-brand = Planted\nhello = Hello\n    .title = Title\nbye = Bye { -brand }\n",
    );
    write("planted/i18n/en-US/b.ftl", "only = Only\n");
    write(
        "planted/i18n/de/a.ftl",
        "hello = Hallo\n    .title = Titel\n    .extra = Mehr\nleft = Übrig\n",
    );
    write("planted/i18n/de/c.ftl", "stray = Streuner\n");
    // A fixture home under `tests/` is never walked, whatever it contains.
    write("planted/tests/fixtures/i18n/en-US/z.ftl", "z = Z\n");
    write("planted/tests/fixtures/i18n/de/z.ftl", "");
    // A locale-complete crate beside it adds no finding.
    write("clean/i18n/en-US/w.ftl", "w = W\n");
    write("clean/i18n/fr/w.ftl", "w = W\n");

    let findings = parity_findings(&root);
    let _ = std::fs::remove_dir_all(&root);
    let joined = findings.join("\n");
    for want in [
        "planted/i18n/de: lacks `b.ftl`",
        "planted/i18n/de: `c.ftl` has no `en-US` twin",
        "planted/i18n/de/a.ftl: lacks `bye`",
        "planted/i18n/de/a.ftl: `left` is not in `en-US`",
        "planted/i18n/de/a.ftl: `hello` has the attributes {\"extra\", \"title\"}, `en-US` has {\"title\"}",
        "planted/i18n/de/a.ftl: lacks the term `-brand`",
    ] {
        assert!(joined.contains(want), "the check does not report {want:?}; it reports:\n{joined}");
    }
    assert_eq!(findings.len(), 6, "exactly the six planted gaps:\n{joined}");
}
