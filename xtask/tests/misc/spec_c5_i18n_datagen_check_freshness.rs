//! # C5 — i18n datagen blob freshness gate (RETARGETED onto the live path)
//!
//! Phase 5.0-i18n entry **C5** ("data story"), blast-radius
//! `docs/build/I18N_BUILDOUT_BLAST_RADIUS.md:241` (cluster table) /
//! `:181-200` (size-gate §); DECISIONS.md Q2 (`docs/build/Phase5.0-i18n/
//! DECISIONS.md:91-132`, the `icu_provider_blob` + `icu4x-datagen`
//! build-time-filtered path) + the recorded **D-C5-1 hermetic freshness
//! mechanism**.
//!
//! ## Originally a GREEN coverage seam — now RETARGETED onto production code
//!
//! When this witness was authored (planning), `xtask::i18n_datagen` did not
//! exist, so a behavioral RED was infeasible and the file pinned the
//! tri-binding *contract* over a self-contained synthetic fixture (its own
//! FNV-1a stand-in + a local `check_tri_binding`). Per its in-file retarget
//! recipe, **p5i18n-08 has now landed `xtask::i18n_datagen`** with the real
//! `check()` (the hermetic tri-binding verifier), the real `sha256` digest,
//! the `Manifest` (de)serializer, and the in-code `FILTER_SPEC` source of
//! truth. This file is therefore **upgraded**: the synthetic fixture +
//! FNV stand-in + local oracle are **deleted**, and every assertion now drives
//! the **live production functions**:
//!
//! - `xtask::i18n_datagen::check_at(root)` — the tri-binding verifier
//!   (`check()` parameterized on the workspace root so the seam is hermetic /
//!   cwd-independent; `check()` is the no-arg production entry that resolves
//!   the real workspace root).
//! - `xtask::i18n_datagen::digest_filter(&fixture_languages(), &FILTER_SPEC)` — the real
//!   `sha256`-of-canonicalized-filter the manifest's `filter_spec_hash` binds.
//! - `xtask::i18n_datagen::sha256_hex(bytes)` — the real `sha256` the
//!   manifest's `blob_sha256` binds.
//! - `xtask::i18n_datagen::Manifest{..}.to_json()` — the real on-disk manifest
//!   serializer, written into a temp-dir fixture beside a real blob and read
//!   back by `check_at`.
//!
//! AP#18 revert-replay: because the contract is now asserted **through** the
//! production `check_at` / `digest_filter` / `sha256_hex` / `Manifest`, reverting
//! any of them (e.g. dropping the blob-leg comparison, mis-hashing the filter,
//! or removing a `FILTER_SPEC` marker family so the recorded digest no longer
//! re-derives) re-REDs this seam. The three drift legs below (M1 blob / M2
//! filter / M3 manifest-forgery) are the executable form of that property —
//! each builds a real on-disk fixture, mutates exactly one source of truth,
//! and asserts the live `check_at` rejects it.
//!
//! ## The invariant this seam pins (the D-C5-1 tri-binding)
//!
//! The committed blob ships with a sidecar **manifest** recording three fields:
//!
//! 1. `filter_spec_hash` — `sha256` of the datagen **filter const** (the
//!    locale set `{en,fr,de,ja,ar}` + the exact marker families:
//!    Decimal/DateTime/calendar/plurals/locale-fallback/timezone, and *only*
//!    those — NO currency/unit/relative-time per D2),
//! 2. `datagen_version` — the `icu4x-datagen` / CLDR provenance string,
//! 3. `blob_sha256` — `sha256` of the on-disk blob bytes.
//!
//! `check()` recomputes the filter + blob digests from (a) the in-code
//! `FILTER_SPEC` and (b) the on-disk blob bytes, and asserts they match the
//! recorded manifest. **Silent drift of any one of the three independently is
//! a hard failure**: edit the blob without regenerating the manifest →
//! `blob_sha256` mismatch (`BlobDrift`); edit the filter const without
//! regenerating → `filter_spec_hash` mismatch (`FilterDrift`); hand-edit the
//! manifest to paper over either → it no longer matches the bytes/const it
//! claims to describe. That tri-binding is what makes the size gate hermetic.
//!
//! ## Relationship to the committed-blob witness
//!
//! The committed-blob existence + size-band witness
//! (`crates/openapp-i18n/tests/spec_c5_blob_committed_and_size_bounded.rs`)
//! reads the REAL `crates/openapp-i18n/data/openapp_i18n_v01.postcard` and stays
//! RED until the (network-only) one-time generation commits the blob. THIS
//! freshness witness pins the `check()` **algorithm** and is GREEN as soon as
//! the production `check_at` / digest / manifest code lands — it does not depend
//! on the committed blob existing (it builds its own real on-disk fixtures), so
//! the freshness contract is verifiable in the default audit build before the
//! blob is generated. Once the blob IS committed, the no-arg production
//! `check()` additionally binds it against its recorded manifest.
//!
//! DO NOT `#[ignore]`, delete, or weaken this seam. It is a coverage gate
//! tracking C5's freshness contract in executable form, now driven through the
//! live `xtask::i18n_datagen` code. AP#18 revert-replay analog: the documented
//! mutations M1–M3 each re-RED it.

use std::fs;
use std::path::PathBuf;

use xtask::i18n_datagen::{check_at, digest_filter, sha256_hex, FreshnessFault, Manifest};
use xtask::i18n_datagen::{BLOB_RELPATH, FILTER_SPEC, MANIFEST_RELPATH};

/// The fixture's catalog table rows (w5-108): the languages its blob covers.
const FIXTURE_TABLE: &[&str] = &["en-US", "fr", "de", "ja", "ar"];

/// The fixture table's languages, in table order (`en-US` → `en`).
fn fixture_languages() -> Vec<String> {
    vec![
        "en".into(),
        "fr".into(),
        "de".into(),
        "ja".into(),
        "ar".into(),
    ]
}

/// Hand-rolled tempdir guard (no `tempfile` dep — mirrors the audit seam
/// self-tests). Cleans up best-effort on drop.
struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Build a workspace-shaped fixture under `temp_dir/<unique>` holding a real
/// blob at `BLOB_RELPATH` + a real manifest at `MANIFEST_RELPATH`, both written
/// through the **production** `digest_*` / `Manifest::to_json` so the fixture is
/// fresh by construction (the recorded digests are the live functions' digests
/// of the very bytes/const on disk). Returns the guard + the fixture root.
fn make_fresh_fixture(unique: &str, blob_bytes: &[u8]) -> (TempDirGuard, PathBuf) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let pid = std::process::id();
    let root = std::env::temp_dir().join(format!(
        "openapp_i18n_datagen_freshness_seam_{}_{}_{}",
        pid, n, unique
    ));
    if root.exists() {
        let _ = fs::remove_dir_all(&root);
    }
    let blob = root.join(BLOB_RELPATH);
    let manifest = root.join(MANIFEST_RELPATH);
    fs::create_dir_all(blob.parent().expect("blob has parent")).expect("create data dir");

    fs::write(&blob, blob_bytes).expect("write fixture blob");
    // w5-108: the languages come from the catalog table under the root.
    write_table(&root, &table_source(FIXTURE_TABLE));

    // Record the manifest through the PRODUCTION digest + serializer, binding
    // the exact on-disk filter const + blob bytes → fresh by construction.
    let recorded = Manifest {
        filter_spec_hash: digest_filter(&fixture_languages(), &FILTER_SPEC),
        locales: fixture_languages(),
        datagen_version: "icu_provider_source 2.2 / CLDR-tested-versions".to_string(),
        blob_sha256: sha256_hex(blob_bytes),
    };
    fs::write(&manifest, recorded.to_json()).expect("write fixture manifest");

    let guard = TempDirGuard(root.clone());
    (guard, root)
}

// SEAM-TEST-TAXONOMY: cell=C5 × L7; kind=coverage-seam; mechanism=production xtask::i18n_datagen::check_at tri-binding (filter_spec_hash + blob_sha256 recomputed from FILTER_SPEC + on-disk bytes vs recorded manifest) returns Ok on a fresh fixture and Err on any independent blob/filter/manifest drift — drives the live D-C5-1 hermetic contract through the real sha256 digest + Manifest (de)serializer
#[test]
fn fresh_fixture_passes_tri_binding_and_each_drift_class_is_caught() {
    // A deterministic stand-in for the real ~80KB postcard blob. The freshness
    // binding is size-agnostic (it gates provenance, not content — that is the
    // committed-blob content witness owned by p5i18n-09); the digest only needs
    // *some* real bytes to bind.
    let blob_bytes = b"OPENAPP_I18N_V01_POSTCARD_FIXTURE_BLOB_BYTES".as_slice();

    // ── The GREEN assertion: a correctly-recorded fixture is FRESH. ─────────
    // Drives the LIVE production `check_at` against a real on-disk blob +
    // manifest. This is the exact contract `xtask::i18n_datagen::check()` must
    // satisfy: recompute filter_spec_hash from FILTER_SPEC + blob_sha256 from
    // the on-disk bytes, Ok iff both bind to the recorded manifest.
    {
        let (_guard, root) = make_fresh_fixture("fresh", blob_bytes);
        assert_eq!(
            check_at(&root),
            Ok(()),
            "a freshly-recorded manifest MUST pass the live tri-binding freshness check \
             (xtask::i18n_datagen::check_at); if this fails, the production digest/manifest \
             code no longer re-derives its own recorded digests from FILTER_SPEC + the blob"
        );
    }

    // ── M1 — blob drift. ────────────────────────────────────────────────────
    // Alter a blob byte AFTER the manifest recorded the ORIGINAL blob digest.
    // The live `check_at` must reject it as `BlobDrift` (silent .postcard edit
    // without regenerating — the production failure class).
    {
        let (_guard, root) = make_fresh_fixture("blobdrift", blob_bytes);
        // Append one byte to the on-disk blob, leaving the manifest stale.
        let blob = root.join(BLOB_RELPATH);
        let mut drifted = blob_bytes.to_vec();
        drifted.push(0xFF);
        fs::write(&blob, &drifted).expect("rewrite drifted blob");

        match check_at(&root) {
            Err(FreshnessFault::BlobDrift {
                recorded,
                recomputed,
            }) => assert_ne!(
                recorded, recomputed,
                "BlobDrift must report differing recorded vs recomputed blob_sha256"
            ),
            other => panic!(
                "blob drift MUST be caught by the live check_at as BlobDrift (a silent .postcard \
                 edit without regenerating the manifest is the M1 failure class); got: {other:?}"
            ),
        }
    }

    // ── M2 — filter drift. ──────────────────────────────────────────────────
    // The in-code FILTER_SPEC is the single source of truth `check_at` re-hashes.
    // Forge the manifest's recorded filter_spec_hash so it no longer equals the
    // live `digest_filter(&fixture_languages(), &FILTER_SPEC)` — the executable analog of editing the
    // marker/locale filter (e.g. sneaking in a D2-forbidden currency family)
    // without regenerating. The live `check_at` must reject it as `FilterDrift`.
    {
        let (_guard, root) = make_fresh_fixture("filterdrift", blob_bytes);
        let manifest_path = root.join(MANIFEST_RELPATH);
        // A correctly-recorded fixture is fresh; now stale the FILTER leg only.
        let stale = Manifest {
            // A filter digest that is NOT digest_filter(&fixture_languages(), &FILTER_SPEC) — stands in
            // for a filter edit that was not regenerated into the manifest.
            filter_spec_hash: sha256_hex(b"a-different-filter-spec-no-currency-removed"),
            locales: fixture_languages(),
            datagen_version: "icu_provider_source 2.2 / CLDR-tested-versions".to_string(),
            blob_sha256: sha256_hex(blob_bytes),
        };
        // Sanity: the forged digest must actually differ from the live one, else
        // the test is vacuous.
        assert_ne!(
            stale.filter_spec_hash,
            digest_filter(&fixture_languages(), &FILTER_SPEC),
            "fixture precondition: the stale filter digest must differ from the live FILTER_SPEC \
             digest"
        );
        fs::write(&manifest_path, stale.to_json()).expect("rewrite stale-filter manifest");

        match check_at(&root) {
            Err(FreshnessFault::FilterDrift {
                recorded,
                recomputed,
            }) => assert_ne!(
                recorded, recomputed,
                "FilterDrift must report differing recorded vs recomputed filter_spec_hash"
            ),
            other => panic!(
                "filter drift MUST be caught by the live check_at as FilterDrift (editing the \
                 marker/locale filter without regenerating is the M2 failure class; the D2 \
                 no-currency/unit/relative-time exclusion is enforced by FILTER_SPEC); got: {other:?}"
            ),
        }
    }

    // ── M3 — manifest forgery. ──────────────────────────────────────────────
    // Hand-edit the recorded blob_sha256 so it no longer matches the (unchanged,
    // correct) on-disk blob bytes. The live `check_at` must catch it as
    // `BlobDrift` against the real blob — papering over drift by editing the
    // sidecar manifest cannot pass the gate.
    {
        let (_guard, root) = make_fresh_fixture("forgery", blob_bytes);
        let manifest_path = root.join(MANIFEST_RELPATH);
        let forged = Manifest {
            filter_spec_hash: digest_filter(&fixture_languages(), &FILTER_SPEC),
            locales: fixture_languages(),
            datagen_version: "icu_provider_source 2.2 / CLDR-tested-versions".to_string(),
            // A blob digest that is NOT sha256_hex(blob_bytes).
            blob_sha256: sha256_hex(b"forged-blob-digest-not-of-the-real-bytes"),
        };
        fs::write(&manifest_path, forged.to_json()).expect("rewrite forged manifest");

        match check_at(&root) {
            Err(FreshnessFault::BlobDrift { .. }) => { /* forgery caught */ }
            other => panic!(
                "manifest forgery MUST be caught by the live check_at (papering over drift by \
                 editing the sidecar manifest is the M3 failure class); got: {other:?}"
            ),
        }
    }

    // ── Manifest round-trip through the production serializer. ──────────────
    // Provenance field round-trips opaquely through to_json/from_json (the
    // binding shape — recompute vs. record — is what the gate pins).
    {
        let original = Manifest {
            filter_spec_hash: digest_filter(&fixture_languages(), &FILTER_SPEC),
            locales: fixture_languages(),
            datagen_version: "icu4x-datagen 2.2 / CLDR 48".to_string(),
            blob_sha256: sha256_hex(blob_bytes),
        };
        let json = original.to_json();
        let parsed =
            Manifest::from_json(std::path::Path::new("<fixture>"), &json).expect("manifest parses");
        assert_eq!(
            parsed, original,
            "the production Manifest serializer must round-trip all three fields"
        );
    }
}

// ── w5-108: the blob's languages are the catalog table's ─────────────────────
//
// The generator and the hermetic check read their languages from the widget
// catalog table (`BUNDLED_WIDGET_CATALOGS` in `crates/openapp-widgets/src/
// bundled_i18n.rs`), never from a literal list, so a bundled language cannot
// lack formatter data again (es and it did, w5-103). RED before the card: the
// locales were a literal, and `check` never looked at the table.

/// The catalog table's path under a workspace root.
const TABLE_RELPATH: &str = "crates/openapp-widgets/src/bundled_i18n.rs";

/// A catalog table in the shape `bundled_i18n.rs` declares it.
fn table_source(tags: &[&str]) -> String {
    let rows: String = tags
        .iter()
        .map(|tag| {
            format!(
                "    (\"{tag}\", WIDGET_CATALOG_{}),\n",
                tag.replace('-', "_").to_uppercase()
            )
        })
        .collect();
    format!("//! A fixture catalog table.\n\npub const BUNDLED_WIDGET_CATALOGS: &[(&str, &str)] = &[\n{rows}];\n")
}

fn write_table(root: &std::path::Path, source: &str) {
    let path = root.join(TABLE_RELPATH);
    fs::create_dir_all(path.parent().expect("table has a parent")).expect("create the table's dir");
    fs::write(&path, source).expect("write the fixture table");
}

// SEAM-TEST-TAXONOMY: cell=C5 × L7; kind=coverage-seam; mechanism=the hermetic check reads the catalog table: a table that ships a language the blob's manifest does not cover is a named fault
#[test]
fn check_rejects_a_blob_that_lacks_a_language_of_the_catalog_table() {
    let (_guard, root) = make_fresh_fixture("w5108_table_drift", b"fixture blob bytes");
    write_table(
        &root,
        &table_source(&["en-US", "ja", "ar", "de", "fr", "es", "it"]),
    );
    match check_at(&root) {
        Ok(()) => panic!(
            "[w5-108 drift] the catalog table ships `es` and `it`, the fixture blob's manifest does not \
             cover them, and check_at answered Ok — it does not read the table"
        ),
        Err(fault) => {
            let text = fault.to_string();
            assert!(
                text.contains("`es`") && text.contains("`it`"),
                "[w5-108 drift] the fault must name the uncovered languages `es` and `it`: {text}"
            );
        }
    }
}

// SEAM-TEST-TAXONOMY: cell=C5 × L7; kind=coverage-seam; mechanism=the catalog-table reader fails loudly: an unknown row shape, zero rows, or no table is an error with the file and line, never an empty or partial list
#[test]
fn check_rejects_a_catalog_table_it_cannot_read() {
    let shapes = [
        (
            "rows that are not (tag, source) tuples",
            "pub const BUNDLED_WIDGET_CATALOGS: &[(&str, &str)] = &[\n    EN_ROW,\n    JA_ROW,\n];\n",
        ),
        ("zero rows", "pub const BUNDLED_WIDGET_CATALOGS: &[(&str, &str)] = &[\n];\n"),
        ("no table", "//! The table moved.\npub const OTHER: u8 = 0;\n"),
        ("a source that does not parse", "pub const BUNDLED_WIDGET_CATALOGS: &[(&str, &str)] = &[\n    (\"en-US\", X\n"),
    ];
    let mut failures = Vec::new();
    for (what, source) in shapes {
        let (_guard, root) = make_fresh_fixture("w5108_table_shape", b"fixture blob bytes");
        write_table(&root, source);
        match check_at(&root) {
            Ok(()) => failures.push(format!("{what}: check_at answered Ok")),
            Err(fault) => {
                let text = fault.to_string();
                if !text.contains(TABLE_RELPATH) || !text.contains(&format!("{TABLE_RELPATH}:")) {
                    failures.push(format!(
                        "{what}: the fault does not name the table's file and line: {text}"
                    ));
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "[w5-108 table reader]\n{}",
        failures.join("\n")
    );
}

/// The languages of the real catalog table, read by a scan independent of the
/// production reader (the lockstep oracle): the first string literal of each
/// row between `BUNDLED_WIDGET_CATALOGS` and its closing `];`, its language
/// subtag, first occurrence kept.
fn table_languages_by_scan(source: &str) -> Vec<String> {
    let start = source
        .find("pub const BUNDLED_WIDGET_CATALOGS")
        .expect("the table is declared");
    let body = &source[start..];
    let end = body.find("];").expect("the table closes");
    let mut languages: Vec<String> = Vec::new();
    for line in body[..end].lines().skip(1) {
        let Some(open) = line.find("(\"") else {
            continue;
        };
        let rest = &line[open + 2..];
        let tag = &rest[..rest.find('"').expect("the tag closes")];
        let language = tag
            .split('-')
            .next()
            .expect("a tag has a language")
            .to_owned();
        if !languages.contains(&language) {
            languages.push(language);
        }
    }
    languages
}

// SEAM-TEST-TAXONOMY: cell=C5 × L7; kind=invariant-arm; mechanism=the committed blob's manifest covers every language of the catalog table, and the hermetic check passes on the committed tree
#[test]
fn the_committed_blob_covers_every_language_of_the_catalog_table() {
    let root = xtask::i18n_datagen::resolve_workspace_root();
    let table = fs::read_to_string(root.join(TABLE_RELPATH)).expect("read the catalog table");
    let languages = table_languages_by_scan(&table);
    assert!(
        languages.len() >= 5,
        "[w5-108] the scan found only {languages:?}"
    );
    let manifest = fs::read_to_string(root.join(MANIFEST_RELPATH)).expect("read the manifest");
    let recorded: Vec<String> = match manifest.find("\"locales\"") {
        None => Vec::new(),
        Some(at) => {
            let list = &manifest[at..];
            let list =
                &list[list.find('[').expect("a list")..=list.find(']').expect("a list closes")];
            list.split('"')
                .skip(1)
                .step_by(2)
                .map(str::to_owned)
                .collect()
        }
    };
    let missing: Vec<&String> = languages.iter().filter(|l| !recorded.contains(l)).collect();
    assert!(
        missing.is_empty(),
        "[w5-108 blob] the catalog table ships {languages:?}; the blob's manifest records {recorded:?} — \
         no formatter data for {missing:?} (regenerate: the owner's network step)"
    );
    if let Err(fault) = xtask::i18n_datagen::check() {
        panic!("[w5-108 blob] the hermetic check fails on the committed tree: {fault}");
    }
}

// SEAM-TEST-TAXONOMY: cell=C5 × L1; kind=source-arm; mechanism=the generator and the hermetic check take their languages from the catalog-table reader; the datagen source holds no literal locale list
#[test]
fn the_datagen_takes_its_languages_from_the_catalog_table() {
    let root = xtask::i18n_datagen::resolve_workspace_root();
    let source =
        fs::read_to_string(root.join("xtask/src/i18n_datagen.rs")).expect("read i18n_datagen.rs");
    let mut findings = Vec::new();
    for (n, line) in source.lines().enumerate() {
        let code = line.split("//").next().unwrap_or("");
        if code.contains("locales:") && code.contains("&[") && code.contains('"') {
            findings.push(format!(
                "i18n_datagen.rs:{}: a literal locale list `{}`",
                n + 1,
                line.trim()
            ));
        }
    }
    for function in ["pub fn run()", "pub fn check_at("] {
        let at = source
            .find(function)
            .unwrap_or_else(|| panic!("i18n_datagen.rs declares `{function}`"));
        let body = &source[at..];
        let body = &body[..body[1..].find("\npub fn ").map_or(body.len(), |e| e + 1)];
        if !body.contains("catalog_table_languages(") {
            findings.push(format!(
                "`{function}` does not read its languages through `catalog_table_languages(`"
            ));
        }
    }
    assert!(
        findings.is_empty(),
        "[w5-108 source]\n{}",
        findings.join("\n")
    );
}
