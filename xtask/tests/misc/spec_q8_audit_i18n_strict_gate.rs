//! # Q8 — `audit-i18n` Strict-gate cross-locale validator (GREEN coverage seam)
//!
//! Phase 5.0-i18n entry **C8 / binding decision Q8** (`DECISIONS.md:395-441`,
//! 3-0) + INDEX **ruling R14** (`INDEX.md:305-306`). The Q8 "fold a minimal
//! cross-locale validator into xtask NOW" clause ships as the `cargo xtask
//! audit-i18n` subcommand (`xtask/src/audit_i18n.rs`). This witness pins the
//! validator's **band-aid-immune observable**: the production
//! `xtask::audit_i18n::audit()` classifier's `Finding` + `is_blocking()`
//! decision over a real parsed `.ftl` catalog tree.
//!
//! ## Why a GREEN coverage seam (NOT a behavioral RED), and why it is rigorous
//!
//! Per its card (`docs/build/Phase5.0-i18n/p5i18n-23-q8-audit-i18n.md` §"Witness
//! classification" / `INDEX.md:431-435`), this is a **spec'd-now /
//! authored-at-execution** witness (W-RT.1 precedent). A test authored at HEAD
//! that called `xtask::audit_i18n::audit(...)` would fail to *compile* (`E0433`
//! — the module did not exist on `main`), which is a setup error, not the
//! genuine downstream assertion — so it is NOT a RED-for-the-right-reason. Per
//! the coverage allowance (`WORKFLOW_PLANNING_GUIDE.md:139-141`) this gate is a
//! mutation-resistant GREEN seam authored at execution against the real
//! `audit()` over a hermetic in-test fixture tree (the `spec_c5` freshness
//! in-process precedent, `xtask/tests/spec_c5_i18n_datagen_check_freshness.rs`).
//!
//! It is band-aid-immune: it drives the **real classifier** (never a test-local
//! oracle), names the **EXACT** seeded-missing key, and asserts the **Strict =
//! blocking** decision on the live `Report`. A clean-fixture arm proves the gate
//! is not vacuously red, and a mode-discriminator arm proves the three I18N.md
//! §8 modes wire to the right block/warn classification.
//!
//! ## AP#18 revert-replay — documented mutations that flip this seam RED
//!
//! Because the observable is the production `audit()` classifier reached over a
//! real on-disk `.ftl` tree, reverting the validator re-REDs this seam. The two
//! recorded mutations (proven by replaying each against this witness before
//! final):
//!
//! - **M1 — gate-blind validator.** Replace the Strict classifier's blocking
//!   decision with a hard-coded "clean" (`Report::is_blocking()` always returns
//!   `false`, OR the en-US-keyed diff loop is stubbed to emit no `MissingKey`).
//!   → the seeded-missing-key arm trips: either no `Finding::MissingKey` for
//!   `find-bar-no-matches`/`fr` is produced, or `is_blocking()` is `false`
//!   under Strict. (PROVEN re-RED at execution.)
//! - **M2 — mode-blind validator.** Make `audit()` ignore its `Mode` argument
//!   (always Strict-classify, OR always demote). → the mode-discriminator arm
//!   trips: a fallback-coverable gap that must be non-blocking under
//!   `WarnFallback` blocks, while the SAME gap must still block under Strict.
//!   (PROVEN re-RED at execution.)
//!
//! DO NOT `#[ignore]`, delete, or weaken this seam. It is a coverage gate
//! tracking Q8's cross-locale-completeness contract in executable form, driven
//! through the live `xtask::audit_i18n` code.
//!
//! SEAM-TEST-TAXONOMY: cell=C8/Q8 × L7; kind=coverage-seam; mechanism=production
//! xtask::audit_i18n::audit() cross-locale classifier (parse + en-US-keyed
//! key/param diff + CLDR plural-category check + Strict/WarnFallback mode
//! classification) returns a Report whose Finding set names the exact missing
//! key and whose is_blocking() decision honors the mode — drives the binding Q8
//! validator over a hermetic on-disk .ftl fixture tree.

use std::fs;
use std::path::{Path, PathBuf};

use xtask::audit_i18n::{audit, Finding, Mode};

/// The seeded gap: a key present in the en-US source bundle, deliberately
/// omitted from the `fr` shipped bundle. The witness asserts the validator
/// NAMES this exact key (a count-only assertion is a rejected proxy).
const SEEDED_MISSING_KEY: &str = "find-bar-no-matches";

/// Hand-rolled tempdir guard (no `tempfile` dep — mirrors the `spec_c5` seam +
/// the audit-family self-tests). Cleans up best-effort on drop.
struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Write `contents` to `root/i18n/<locale>/widgets.ftl`, creating parents.
fn write_bundle(root: &Path, locale: &str, contents: &str) {
    let dir = root.join("i18n").join(locale);
    fs::create_dir_all(&dir).expect("create locale dir");
    fs::write(dir.join("widgets.ftl"), contents).expect("write bundle");
}

/// Build a unique hermetic fixture root under the temp dir. The caller writes
/// the catalog bundles into it. `audit()` discovers a root-level `i18n/`
/// directory (the hermetic-fixture shape its `discover_catalog_roots` honors).
fn make_fixture_root(unique: &str) -> (TempDirGuard, PathBuf) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let pid = std::process::id();
    let root = std::env::temp_dir().join(format!("openapp_audit_i18n_seam_{pid}_{n}_{unique}"));
    if root.exists() {
        let _ = fs::remove_dir_all(&root);
    }
    fs::create_dir_all(&root).expect("create fixture root");
    fs::create_dir(root.join("src")).expect("create fixture source");
    fs::write(root.join("src/lib.rs"), "pub fn catalog_fixture() {}\n").unwrap();
    fs::write(
        root.join("Cargo.toml"),
        "[package]\nname='catalog-fixture'\nversion='0.1.0'\nedition='2024'\n[workspace]\n",
    )
    .unwrap();
    let guard = TempDirGuard(root.clone());
    (guard, root)
}

/// The en-US source bundle (the source of truth every locale is diffed
/// against). Two keys; the second is the one the gap fixtures omit from `fr`.
const EN_US_SOURCE: &str = "\
greeting = Hello
find-bar-no-matches = No matches
";

/// A COMPLETE `fr` bundle — every en-US key present. Used by the clean arm.
const FR_COMPLETE: &str = "\
greeting = Bonjour
find-bar-no-matches = Aucun résultat
";

/// A `fr` bundle MISSING `find-bar-no-matches` (the seeded gap), no fallback
/// annotation. Used by the missing-key + mode-discriminator arms.
const FR_MISSING_NO_ANNOTATION: &str = "\
greeting = Bonjour
";

/// True iff `report.findings` contains a `MissingKey` naming `key` in `locale`.
fn names_missing_key(findings: &[Finding], key: &str, locale: &str) -> bool {
    findings.iter().any(|f| {
        matches!(
            f,
            Finding::MissingKey { key: k, locale: l, .. }
                if k == key && l == locale
        )
    })
}

#[test]
fn strict_gate_names_seeded_missing_key_and_blocks_while_clean_passes_and_mode_demotes() {
    // ── ARM 1 — seeded-missing-key fixture ⇒ Strict NAMES the key + BLOCKS. ──
    // Drives the LIVE production `audit()` over a real on-disk `.ftl` tree:
    // en-US source has `find-bar-no-matches`; the `fr` bundle deliberately omits
    // it with NO fallback annotation. The real classifier MUST (a) produce a
    // `Finding::MissingKey` naming the EXACT key in locale `fr`, and (b) decide
    // `is_blocking() == true` under `Mode::Strict` (the Strict = non-zero exit
    // gate semantics, asserted on the real classifier — not a process spawn).
    {
        let (_guard, root) = make_fixture_root("missing");
        write_bundle(&root, "en-US", EN_US_SOURCE);
        write_bundle(&root, "fr", FR_MISSING_NO_ANNOTATION);

        let report = audit(&root, Mode::Strict).expect("audit runs over the fixture tree");

        assert!(
            names_missing_key(&report.findings, SEEDED_MISSING_KEY, "fr"),
            "the live audit() MUST emit a Finding::MissingKey naming the exact seeded key \
             `{SEEDED_MISSING_KEY}` in locale `fr` (a count-only assertion is a rejected proxy). \
             Findings were: {:?}",
            report.findings
        );
        assert!(
            report.is_blocking(),
            "under Mode::Strict the seeded missing key MUST make the Report block (the Strict = \
             non-zero exit decision). If this is false, the Strict classifier no longer gates on \
             a fallback-coverable missing key — the M1 (gate-blind) mutation."
        );
    }

    // ── ARM 2 — COMPLETE fixture ⇒ Strict does NOT block (not vacuously red). ─
    // `fr` has every en-US key. The gate must NOT fire on a clean tree, proving
    // the red in ARM 1 is caused by the seeded gap, not by the gate always
    // firing.
    {
        let (_guard, root) = make_fixture_root("complete");
        write_bundle(&root, "en-US", EN_US_SOURCE);
        write_bundle(&root, "fr", FR_COMPLETE);

        let report = audit(&root, Mode::Strict).expect("audit runs over the clean fixture tree");

        assert!(
            !names_missing_key(&report.findings, SEEDED_MISSING_KEY, "fr"),
            "a COMPLETE fr bundle must NOT yield a MissingKey for `{SEEDED_MISSING_KEY}`; \
             findings: {:?}",
            report.findings
        );
        assert!(
            !report.is_blocking(),
            "under Mode::Strict a COMPLETE catalog set MUST NOT block — the gate is not vacuously \
             red. Findings: {:?}",
            report.findings
        );
    }

    // ── ARM 3 — mode discriminator: WarnFallback demotes, Strict blocks. ──────
    // The SAME seeded gap (a fallback-coverable missing key) must be:
    //   - NON-blocking under Mode::WarnFallback (it resolves via the fallback
    //     chain — a development-time warning), AND
    //   - blocking under Mode::Strict (the CI gate).
    // This pins the mode discriminator (`DECISIONS.md:408-411`). A mode-blind
    // validator (M2) that always Strict-classifies — or always demotes — trips
    // exactly one of these two assertions.
    {
        let (_guard, root) = make_fixture_root("modes");
        write_bundle(&root, "en-US", EN_US_SOURCE);
        write_bundle(&root, "fr", FR_MISSING_NO_ANNOTATION);

        let warn = audit(&root, Mode::WarnFallback).expect("audit runs (warn-fallback)");
        // The finding is still PRODUCED (the gap is real) ...
        assert!(
            names_missing_key(&warn.findings, SEEDED_MISSING_KEY, "fr"),
            "WarnFallback must still DISCOVER the gap (it only demotes its blocking decision); \
             findings: {:?}",
            warn.findings
        );
        // ... but DEMOTED to a non-blocking warning under WarnFallback.
        assert!(
            !warn.is_blocking(),
            "under Mode::WarnFallback a fallback-coverable missing key MUST be a non-blocking \
             warning (exit 0). If this blocks, audit() is ignoring its Mode argument — the M2 \
             (mode-blind) mutation."
        );

        let strict = audit(&root, Mode::Strict).expect("audit runs (strict)");
        assert!(
            strict.is_blocking(),
            "under Mode::Strict the SAME fallback-coverable gap MUST block — the mode discriminator \
             must distinguish Strict from WarnFallback (M2 re-RED arm)."
        );
    }
}
