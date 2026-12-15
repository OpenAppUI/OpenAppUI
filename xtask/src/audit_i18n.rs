//! Q8 cross-locale `.ftl` validator — `cargo xtask audit-i18n`.
//!
//! Binding **Q8** (`docs/build/Phase5.0-i18n/DECISIONS.md:395-441`, 3-0) +
//! INDEX **ruling R14** (`docs/build/Phase5.0-i18n/INDEX.md:305-306`). Q8
//! DEFERS the `cargo i18n` / XLIFF / `openapp-cli` tooling entirely but folds a
//! minimal cross-locale validator into xtask NOW, to power I18N.md §8's
//! build-time validation modes (`ARCHITECTURE.md:6468`: "missing translations
//! fail the production build (Strict mode) or warn during development").
//!
//! ## What this audit catches
//!
//! For every crate's `i18n/<locale>/<bundle>.ftl` catalog set (the source
//! locale is **en-US**; fr/de/ja/ar are the shipped targets), the validator
//! makes four assertions (binding Q8, `DECISIONS.md:407-410`):
//!
//! 1. **Parse** — every bundle parses with `fluent-syntax = "0.12"`. An
//!    unparsable bundle (recovered-with-`Junk` / hard parser error) is a
//!    structural failure in every mode.
//! 2. **Key completeness** — every source-locale (en-US) message id exists in
//!    every shipped locale OR carries an explicit fallback annotation (a
//!    `# fallback: <reason>` comment immediately above the key in the shipped
//!    bundle, or the en-US message itself is marked `# audit-i18n: optional`).
//! 3. **Param completeness** — every `{ $var }` referenced in a shipped-locale
//!    message exists in that message's en-US source definition (no orphan
//!    interpolation that the call site never supplies).
//! 4. **Plural validity** — every CLDR plural category used as a
//!    select-variant *identifier* key (`[one]`, `[few]`, `[many]`, `[other]`,
//!    …) is a valid CLDR keyword (`zero/one/two/few/many/other`). Explicit
//!    numeric match keys (`[0]`, `[1]`) are exact-value selectors, not plural
//!    categories, and are always valid.
//!
//! ## Modes (the I18N.md §8 gate — binding Q8, `DECISIONS.md:408-411`)
//!
//! - **`--strict`** (DEFAULT, CI-safe) — any missing key / missing param /
//!   invalid plural category / unparsable bundle is a hard failure →
//!   **non-zero process exit**.
//! - **`--warn-fallback`** — a key missing in a shipped locale but present in
//!   the en-US source is a WARNING (not a failure), because it resolves via the
//!   fallback chain; genuine errors (parse failure, missing param, invalid
//!   plural category) still fail.
//! - **`--ignore-fallback`** — fallback-coverable gaps are silent; only
//!   structural errors (parse / param / plural) fail.
//!
//! The mode discriminator ONLY affects the classification of `MissingKey`
//! findings (which are fallback-coverable by definition — the source string
//! resolves via the fallback chain). `Parse`, `MissingParam`, and
//! `BadPluralCategory` are structural errors that block in every mode.
//!
//! ## Scope fences (Q8, `DECISIONS.md:401-411`)
//!
//! Reads ONLY in-repo `.ftl`; emits **NO XLIFF**; creates **NO new crate**;
//! adds **NO runtime dep** (xtask is `publish = false`, a build/test tool).
//! `cargo i18n` / XLIFF export-import-diff / `openapp-cli` / Crowdin-Lokalise
//! sync stay DEFERRED (post-v0.1), recorded by p5i18n-01's C0 spec-refresh.
//!
//! ## Why pure stdlib + `fluent-syntax`
//!
//! No `walkdir` / `regex` dependency — the catalog discovery is a fixed
//! two-level directory walk (`crates/*/i18n/<locale>/<bundle>.ftl`) over a
//! handful of files, and the only parse the validator needs is the Fluent
//! `.ftl` AST itself (`fluent-syntax`, already selected for the `tr!` macro by
//! Q6, `DECISIONS.md:275-277`). `fluent-syntax` is a pure-Rust parser with no
//! ICU / network dependency, so the audit stays:
//!
//! - Buildable on a fresh checkout (no transitive ICU compilation).
//! - Hermetic (no host tooling).
//! - Pre-commit-hook fast (a few `.ftl` files; warm rerun ~ms).
//!
//! The cross-locale-diff walkers (`collect_pattern_vars` etc.) mirror
//! `openapp-i18n-macros/src/lib.rs:326-380` — the same fluent_syntax 0.12 AST
//! traversal the `tr!` macro uses for its single-bundle arg check. Q6 makes the
//! macro do single-bundle key/arg checks only; cross-locale completeness
//! "belongs to the Q8 xtask validator, which has the full cross-locale picture"
//! (`DECISIONS.md:282-284`).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The source locale every shipped locale is diffed against.
pub const SOURCE_LOCALE: &str = "en-US";

/// The valid CLDR plural-category keywords. A select-expression variant whose
/// key is an *identifier* not in this set (and not a recognized non-plural
/// keyword like a gender category) is flagged by assertion 4.
///
/// Per the Unicode CLDR plural rules, the six possible categories are
/// `zero`, `one`, `two`, `few`, `many`, `other`. `other` is the mandatory
/// default branch.
pub const CLDR_PLURAL_CATEGORIES: &[&str] = &["zero", "one", "two", "few", "many", "other"];

/// Validation mode (the I18N.md §8 gate — binding Q8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Default, CI-safe. Any finding blocks (non-zero exit).
    Strict,
    /// A fallback-coverable `MissingKey` is a non-blocking WARNING; structural
    /// errors (parse / param / plural) still block.
    WarnFallback,
    /// Fallback-coverable gaps are silent; only structural errors block.
    IgnoreFallback,
}

impl Mode {
    /// The CLI flag spelling for this mode.
    pub fn flag(self) -> &'static str {
        match self {
            Mode::Strict => "--strict",
            Mode::WarnFallback => "--warn-fallback",
            Mode::IgnoreFallback => "--ignore-fallback",
        }
    }
}

/// A single cross-locale validation finding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Finding {
    /// A bundle file did not parse as Fluent (`.ftl`). Structural — blocks in
    /// every mode.
    Parse {
        /// Workspace-relative path of the unparsable bundle.
        file: PathBuf,
        /// The first parser error's `Debug` rendering.
        detail: String,
    },
    /// A source-locale (en-US) message id is absent from a shipped locale and
    /// carries no fallback annotation. Fallback-coverable — the source string
    /// resolves via the fallback chain — so this is the ONLY finding the mode
    /// discriminator can demote.
    MissingKey {
        /// The source-locale message id that is missing.
        key: String,
        /// The shipped locale missing the key (e.g. `"fr"`).
        locale: String,
        /// The bundle stem the key belongs to (e.g. `"widgets"`).
        bundle: String,
    },
    /// A shipped-locale message references a `{ $var }` that its en-US source
    /// definition does not. Structural — an orphan interpolation the call site
    /// never supplies. Blocks in every mode.
    MissingParam {
        /// The message id.
        key: String,
        /// The orphan variable name.
        param: String,
        /// The shipped locale.
        locale: String,
        /// The bundle stem.
        bundle: String,
    },
    /// A select-expression variant uses an identifier key that is not a valid
    /// CLDR plural category. Structural — blocks in every mode.
    BadPluralCategory {
        /// The message id carrying the bad select expression.
        key: String,
        /// The invalid category identifier.
        category: String,
        /// The locale the bad category is in.
        locale: String,
        /// The bundle stem.
        bundle: String,
    },
}

impl Finding {
    /// True iff this finding is fallback-coverable (a `MissingKey`). Only
    /// fallback-coverable findings can be demoted by `Mode::WarnFallback` /
    /// `Mode::IgnoreFallback`. Every other finding is a structural error.
    pub fn is_fallback_coverable(&self) -> bool {
        matches!(self, Finding::MissingKey { .. })
    }

    /// A one-line human-readable rendering for diagnostics.
    pub fn describe(&self) -> String {
        match self {
            Finding::Parse { file, detail } => {
                format!("PARSE  {} — {}", file.display(), detail)
            }
            Finding::MissingKey {
                key,
                locale,
                bundle,
            } => format!(
                "MISSING-KEY  [{bundle}] key `{key}` present in {SOURCE_LOCALE} but absent in `{locale}`"
            ),
            Finding::MissingParam {
                key,
                param,
                locale,
                bundle,
            } => format!(
                "MISSING-PARAM  [{bundle}] message `{key}` in `{locale}` references `${param}` \
                 not defined in its {SOURCE_LOCALE} source"
            ),
            Finding::BadPluralCategory {
                key,
                category,
                locale,
                bundle,
            } => format!(
                "BAD-PLURAL-CATEGORY  [{bundle}] message `{key}` in `{locale}` uses select variant \
                 `[{category}]` which is not a valid CLDR plural category"
            ),
        }
    }
}

/// The audit's outcome over a workspace (or fixture) root.
#[derive(Debug, Clone)]
pub struct Report {
    /// Every finding, in discovery order.
    pub findings: Vec<Finding>,
    /// The mode the report was classified under.
    pub mode: Mode,
    /// The shipped-locale bundle files the audit walked (workspace-relative).
    pub bundles_scanned: Vec<PathBuf>,
}

impl Report {
    /// True iff the report should fail the process (non-zero exit) UNDER ITS
    /// MODE. Every structural finding blocks in every mode; a fallback-coverable
    /// `MissingKey` blocks ONLY under `Mode::Strict`.
    ///
    /// This is the witness's primary observable — the Strict = non-zero exit
    /// decision, asserted on the real classifier.
    pub fn is_blocking(&self) -> bool {
        self.findings.iter().any(|f| self.finding_blocks(f))
    }

    /// Whether a single finding blocks under this report's mode.
    fn finding_blocks(&self, finding: &Finding) -> bool {
        if finding.is_fallback_coverable() {
            // Only a fallback-coverable MissingKey is mode-sensitive.
            matches!(self.mode, Mode::Strict)
        } else {
            // Structural errors (parse / param / plural) block in every mode.
            true
        }
    }

    /// The blocking findings under this report's mode.
    pub fn blocking_findings(&self) -> Vec<&Finding> {
        self.findings
            .iter()
            .filter(|f| self.finding_blocks(f))
            .collect()
    }

    /// The findings present but demoted to warnings under this report's mode
    /// (fallback-coverable gaps in `WarnFallback` / `IgnoreFallback`).
    pub fn warning_findings(&self) -> Vec<&Finding> {
        self.findings
            .iter()
            .filter(|f| !self.finding_blocks(f))
            .collect()
    }
}

/// An error in the audit machinery itself (a missing/unreadable i18n tree),
/// distinct from a *validation* `Finding`. An `AuditError` maps to process
/// exit `2`; a non-empty blocking `Report` maps to exit `1`.
#[derive(Debug)]
pub enum AuditError {
    /// A filesystem error reading the crates dir or a catalog file.
    Io(io::Error),
    /// No `crates/*/i18n/` catalog directory exists anywhere under the root.
    /// The audit's contract is that at least one shipped catalog set exists
    /// (p5i18n-15's `crates/openapp-widgets/i18n/`); a root with none is a
    /// configuration error, not a clean pass.
    NoCatalogs {
        /// The root that was searched (for the diagnostic).
        root: PathBuf,
    },
}

impl std::fmt::Display for AuditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AuditError::Io(e) => write!(f, "i/o error: {e}"),
            AuditError::NoCatalogs { root } => write!(
                f,
                "no `crates/*/i18n/` catalog directory found under {} — the audit \
                 expects at least one shipped catalog set (p5i18n-15's \
                 crates/openapp-widgets/i18n/)",
                root.display()
            ),
        }
    }
}

impl From<io::Error> for AuditError {
    fn from(e: io::Error) -> Self {
        AuditError::Io(e)
    }
}

/// An en-US source message: its referenced `{ $var }` set (for the param
/// completeness diff). The key set itself lives in the outer `BTreeMap`.
#[derive(Debug, Default, Clone)]
struct SourceMessage {
    /// Variable names this message references in its en-US definition.
    vars: BTreeSet<String>,
}

/// One catalog file's parsed contents, indexed for cross-locale diffing.
#[derive(Debug, Default)]
struct ParsedBundle {
    /// message id → referenced `{ $var }` set.
    messages: BTreeMap<String, SourceMessage>,
    /// message ids carrying an `# audit-i18n: optional` / `# fallback:` source
    /// annotation (en-US source side) OR a per-key fallback annotation (shipped
    /// side). For en-US these mark keys that need not exist in every locale;
    /// for shipped locales these mark per-key fallback acceptance.
    fallback_annotated: BTreeSet<String>,
    /// (message id, invalid-category, …) — bad CLDR plural categories found
    /// while parsing this bundle.
    bad_plural_categories: Vec<(String, String)>,
}

/// Run the audit against `root` in `mode`, returning a classified `Report`.
///
/// `root` is a workspace root (production: the real workspace; witness: a
/// hermetic temp-dir fixture). The audit:
///
/// 1. discovers every `crates/*/i18n/` catalog directory under `root`;
/// 2. for each, indexes the en-US **source** bundle set, then diffs each
///    shipped locale (`fr`/`de`/`ja`/`ar`/…) against it;
/// 3. emits `Finding`s for the four assertions;
/// 4. classifies them by `mode` into the returned `Report`.
///
/// # Errors
///
/// Returns `AuditError::NoCatalogs` if no `crates/*/i18n/` directory exists
/// (a configuration error, exit 2), or `AuditError::Io` on a filesystem error.
pub fn audit(root: &Path, mode: Mode) -> Result<Report, AuditError> {
    let mut findings: Vec<Finding> = Vec::new();
    let mut bundles_scanned: Vec<PathBuf> = Vec::new();

    let catalog_roots = discover_catalog_roots(root)?;
    if catalog_roots.is_empty() {
        return Err(AuditError::NoCatalogs {
            root: root.to_path_buf(),
        });
    }

    for i18n_dir in &catalog_roots {
        audit_catalog_root(i18n_dir, root, &mut findings, &mut bundles_scanned)?;
    }

    Ok(Report {
        findings,
        mode,
        bundles_scanned,
    })
}

/// Audit a single `i18n/` catalog directory (one crate's catalog set).
fn audit_catalog_root(
    i18n_dir: &Path,
    workspace_root: &Path,
    findings: &mut Vec<Finding>,
    bundles_scanned: &mut Vec<PathBuf>,
) -> Result<(), AuditError> {
    let source_dir = i18n_dir.join(SOURCE_LOCALE);
    if !source_dir.is_dir() {
        // A catalog root with no en-US source locale has no source of truth to
        // diff against. Skip it (it cannot drive any cross-locale assertion);
        // a missing source locale is out of scope for this validator (p5i18n-15
        // always ships en-US first).
        return Ok(());
    }

    // Index the en-US source bundles: stem → parsed-source.
    let mut source_bundles: BTreeMap<String, ParsedBundle> = BTreeMap::new();
    let mut paths = Vec::new();
    crate::walk::collect_files(i18n_dir, &["ftl"], &mut paths)?;
    for path in paths
        .iter()
        .filter(|path| path.parent() == Some(source_dir.as_path()))
    {
        if path.extension().and_then(|e| e.to_str()) != Some("ftl") {
            continue;
        }
        let stem = bundle_stem(path);
        let rel = workspace_relative(path, workspace_root);
        bundles_scanned.push(rel.clone());
        let parsed = parse_bundle(path, &rel, findings)?;
        source_bundles.insert(stem, parsed);
    }

    // For each shipped locale dir (every locale dir except en-US), diff.
    for path in paths.iter().filter(|path| {
        path.parent() != Some(source_dir.as_path())
            && path.parent().and_then(Path::parent) == Some(i18n_dir)
    }) {
        let locale_dir = path.parent().expect("bundle parent");
        let locale = locale_dir
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "non-UTF8 locale name"))?
            .to_owned();
        let stem = bundle_stem(path);
        let rel = workspace_relative(path, workspace_root);
        bundles_scanned.push(rel.clone());

        let shipped = parse_bundle(path, &rel, findings)?;

        // Assertion 4 (plural validity) applies per-bundle regardless of
        // the source — flag every bad CLDR category in this shipped bundle.
        for (key, category) in &shipped.bad_plural_categories {
            findings.push(Finding::BadPluralCategory {
                key: key.clone(),
                category: category.clone(),
                locale: locale.clone(),
                bundle: stem.clone(),
            });
        }

        let Some(source) = source_bundles.get(&stem) else {
            // A shipped locale has a bundle with no en-US source counterpart.
            // There is no source of truth to diff key/param completeness
            // against; the plural check above still ran. Skip the diff.
            continue;
        };

        // Assertion 2 (key completeness): every source key present here OR
        // annotated as fallback-coverable.
        for key in source.messages.keys() {
            let present = shipped.messages.contains_key(key);
            let source_optional = source.fallback_annotated.contains(key);
            let shipped_fallback = shipped.fallback_annotated.contains(key);
            if !present && !source_optional && !shipped_fallback {
                findings.push(Finding::MissingKey {
                    key: key.clone(),
                    locale: locale.clone(),
                    bundle: stem.clone(),
                });
            }
        }

        // Assertion 3 (param completeness): every var referenced in a
        // shipped message must exist in its en-US source message's var set.
        for (key, shipped_msg) in &shipped.messages {
            if let Some(source_msg) = source.messages.get(key) {
                for var in &shipped_msg.vars {
                    if !source_msg.vars.contains(var) {
                        findings.push(Finding::MissingParam {
                            key: key.clone(),
                            param: var.clone(),
                            locale: locale.clone(),
                            bundle: stem.clone(),
                        });
                    }
                }
            }
        }
    }

    Ok(())
}

/// Discover every `crates/<crate>/i18n/` directory under `root`. Returns them
/// sorted for deterministic output.
fn discover_catalog_roots(root: &Path) -> Result<Vec<PathBuf>, AuditError> {
    let roster = crate::roster::load(root)?;
    let mut roots = Vec::new();
    for member in &roster.members {
        let path = member.directory.join("i18n");
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_dir() => roots.push(path),
            Ok(_) => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "catalog root is not a directory",
                )
                .into())
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    roots.sort();
    Ok(roots)
}

/// Parse a single `.ftl` bundle, indexing its messages + referenced vars +
/// fallback annotations + bad plural categories. A parse failure pushes a
/// `Finding::Parse` and returns an empty `ParsedBundle` (the diff against an
/// empty bundle then surfaces every missing key — but the structural `Parse`
/// finding blocks regardless of mode, so the bundle's content is moot).
fn parse_bundle(
    path: &Path,
    rel: &Path,
    findings: &mut Vec<Finding>,
) -> Result<ParsedBundle, AuditError> {
    let src = fs::read_to_string(path)?;
    let resource = match fluent_syntax::parser::parse(src.as_str()) {
        Ok(r) => r,
        Err((_, errors)) => {
            let detail = errors
                .first()
                .map(|e| format!("{e:?}"))
                .unwrap_or_else(|| "unknown parse error".to_string());
            findings.push(Finding::Parse {
                file: rel.to_path_buf(),
                detail,
            });
            return Ok(ParsedBundle::default());
        }
    };

    let annotated = collect_fallback_annotations(&src);

    let mut bundle = ParsedBundle::default();
    for entry in &resource.body {
        if let fluent_syntax::ast::Entry::Message(message) = entry {
            let id = message.id.name.to_string();
            let mut vars = BTreeSet::new();
            let mut bad_cats: Vec<String> = Vec::new();
            if let Some(pattern) = &message.value {
                collect_pattern_vars(pattern, &mut vars);
                collect_bad_plural_categories(pattern, &mut bad_cats);
            }
            for attr in &message.attributes {
                collect_pattern_vars(&attr.value, &mut vars);
                collect_bad_plural_categories(&attr.value, &mut bad_cats);
            }
            for cat in bad_cats {
                bundle.bad_plural_categories.push((id.clone(), cat));
            }
            if annotated.contains(&id) {
                bundle.fallback_annotated.insert(id.clone());
            }
            bundle.messages.insert(id, SourceMessage { vars });
        }
    }
    Ok(bundle)
}

/// Collect the set of message ids carrying an explicit fallback annotation:
/// a `# fallback: …` or `# audit-i18n: optional` comment on the line
/// immediately preceding the `key =` definition. fluent_syntax discards
/// standalone comments from message attachment in the parsed AST shape we use,
/// so we recover the annotation by a lightweight source-line scan: the comment
/// line(s) directly above a `<key> =` line annotate that key.
fn collect_fallback_annotations(src: &str) -> BTreeSet<String> {
    let mut annotated = BTreeSet::new();
    let lines: Vec<&str> = src.lines().collect();
    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim_start();
        if !is_fallback_comment(trimmed) {
            continue;
        }
        // Walk downward past any further comment / blank lines to the next
        // `key =` definition; annotate that key.
        for next in &lines[idx + 1..] {
            let nt = next.trim_start();
            if nt.is_empty() || nt.starts_with('#') {
                continue;
            }
            if let Some(key) = message_key_of_line(nt) {
                annotated.insert(key);
            }
            break;
        }
    }
    annotated
}

/// True if `trimmed` is a fallback-annotation comment.
fn is_fallback_comment(trimmed: &str) -> bool {
    if let Some(rest) = trimmed.strip_prefix('#') {
        let body = rest.trim_start();
        body.starts_with("fallback:") || body.starts_with("audit-i18n: optional")
    } else {
        false
    }
}

/// Extract the message id from a `<key> = …` definition line, if it is one.
/// A Fluent message line is `identifier = …` or `identifier =` (multiline);
/// attribute lines (`.attr = …`) and term lines (`-term = …`) are NOT messages.
fn message_key_of_line(trimmed: &str) -> Option<String> {
    if trimmed.starts_with('.') || trimmed.starts_with('-') {
        return None;
    }
    let eq = trimmed.find('=')?;
    let key = trimmed[..eq].trim();
    if key.is_empty() {
        return None;
    }
    // A Fluent identifier: letters, digits, `_`, `-`, starting with a letter.
    let mut chars = key.chars();
    let first = chars.next()?;
    if !first.is_ascii_alphabetic() {
        return None;
    }
    if key
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        Some(key.to_string())
    } else {
        None
    }
}

/// The bundle stem (filename without the `.ftl` extension).
fn bundle_stem(path: &Path) -> String {
    path.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("<unknown>")
        .to_string()
}

/// Make `path` workspace-relative for diagnostics (best-effort).
fn workspace_relative(path: &Path, workspace_root: &Path) -> PathBuf {
    path.strip_prefix(workspace_root)
        .unwrap_or(path)
        .to_path_buf()
}

// ─── fluent_syntax 0.12 AST walkers ────────────────────────────────────────
// Mirror `openapp-i18n-macros/src/lib.rs:326-380` (the `tr!` macro's
// single-bundle var collector) so the cross-locale param diff sees exactly the
// same `{ $var }` set the macro validates against.

/// Collect every `{ $var }` reference name in a Fluent pattern.
fn collect_pattern_vars(pattern: &fluent_syntax::ast::Pattern<&str>, out: &mut BTreeSet<String>) {
    use fluent_syntax::ast::PatternElement;
    for element in &pattern.elements {
        if let PatternElement::Placeable { expression } = element {
            collect_expr_vars(expression, out);
        }
    }
}

fn collect_expr_vars(expr: &fluent_syntax::ast::Expression<&str>, out: &mut BTreeSet<String>) {
    use fluent_syntax::ast::Expression;
    match expr {
        Expression::Inline(inline) => collect_inline_vars(inline, out),
        Expression::Select { selector, variants } => {
            collect_inline_vars(selector, out);
            for variant in variants {
                collect_pattern_vars(&variant.value, out);
            }
        }
    }
}

fn collect_inline_vars(
    inline: &fluent_syntax::ast::InlineExpression<&str>,
    out: &mut BTreeSet<String>,
) {
    use fluent_syntax::ast::InlineExpression;
    match inline {
        InlineExpression::VariableReference { id } => {
            out.insert(id.name.to_string());
        }
        InlineExpression::FunctionReference { arguments, .. } => {
            for pos in &arguments.positional {
                collect_inline_vars(pos, out);
            }
            for named in &arguments.named {
                collect_inline_vars(&named.value, out);
            }
        }
        InlineExpression::TermReference { arguments, .. } => {
            if let Some(args) = arguments {
                for pos in &args.positional {
                    collect_inline_vars(pos, out);
                }
                for named in &args.named {
                    collect_inline_vars(&named.value, out);
                }
            }
        }
        InlineExpression::Placeable { expression } => collect_expr_vars(expression, out),
        InlineExpression::StringLiteral { .. }
        | InlineExpression::NumberLiteral { .. }
        | InlineExpression::MessageReference { .. } => {}
    }
}

/// Collect every select-variant *identifier* key that is NOT a valid CLDR
/// plural category (assertion 4). Numeric variant keys (`[0]`, `[1]`) are
/// exact-value selectors and always valid, so they are skipped.
fn collect_bad_plural_categories(
    pattern: &fluent_syntax::ast::Pattern<&str>,
    out: &mut Vec<String>,
) {
    use fluent_syntax::ast::PatternElement;
    for element in &pattern.elements {
        if let PatternElement::Placeable { expression } = element {
            collect_bad_plural_in_expr(expression, out);
        }
    }
}

fn collect_bad_plural_in_expr(expr: &fluent_syntax::ast::Expression<&str>, out: &mut Vec<String>) {
    use fluent_syntax::ast::{Expression, VariantKey};
    match expr {
        Expression::Inline(inline) => collect_bad_plural_in_inline(inline, out),
        Expression::Select { selector, variants } => {
            collect_bad_plural_in_inline(selector, out);
            for variant in variants {
                if let VariantKey::Identifier { name } = &variant.key {
                    if !CLDR_PLURAL_CATEGORIES.contains(name) {
                        out.push((*name).to_string());
                    }
                }
                // Recurse into the variant body (nested selects).
                collect_bad_plural_categories(&variant.value, out);
            }
        }
    }
}

fn collect_bad_plural_in_inline(
    inline: &fluent_syntax::ast::InlineExpression<&str>,
    out: &mut Vec<String>,
) {
    use fluent_syntax::ast::InlineExpression;
    if let InlineExpression::Placeable { expression } = inline {
        collect_bad_plural_in_expr(expression, out);
    }
}

// ─── CLI entry + reporting ─────────────────────────────────────────────────

/// Parse the post-subcommand token slice into a `Mode`. Default is
/// `Mode::Strict` (CI-safe). Follows the `audit_anti_vapor::run` flag-scan
/// precedent. The LAST mode flag wins.
fn parse_mode(args: &[String]) -> Mode {
    let mut mode = Mode::Strict;
    for a in args {
        match a.as_str() {
            "--strict" => mode = Mode::Strict,
            "--warn-fallback" => mode = Mode::WarnFallback,
            "--ignore-fallback" => mode = Mode::IgnoreFallback,
            _ => {}
        }
    }
    mode
}

fn print_help() {
    eprintln!(
        "usage: cargo xtask audit-i18n [--strict | --warn-fallback | --ignore-fallback]\n\
         \n\
         Q8 cross-locale `.ftl` validator. Walks every `crates/*/i18n/<locale>/<bundle>.ftl`\n\
         catalog set and makes four assertions against the en-US source locale:\n\
         \n\
         1. Parse           — every bundle parses with fluent-syntax 0.12.\n\
         2. Key completeness — every en-US key exists in every shipped locale OR\n\
            carries a `# fallback: <reason>` / `# audit-i18n: optional` annotation.\n\
         3. Param completeness — every `{{ $var }}` in a shipped message exists in\n\
            its en-US source definition.\n\
         4. Plural validity  — every select-variant identifier key is a valid CLDR\n\
            plural category (zero/one/two/few/many/other).\n\
         \n\
         Modes (I18N.md §8):\n\
           --strict           (DEFAULT) any finding fails → exit 1.\n\
           --warn-fallback    a fallback-coverable missing key WARNS (exit 0);\n\
                              parse/param/plural errors still fail.\n\
           --ignore-fallback  fallback-coverable gaps are silent; only structural\n\
                              errors fail.\n\
           -h, --help         Show this message.\n\
         \n\
         Exit codes:\n\
           0 — no blocking findings under the active mode\n\
           1 — at least one blocking finding\n\
           2 — audit error (no catalogs found / filesystem error)"
    );
}

/// Print a `Report` to stderr in a human-readable form.
pub fn print_report(report: &Report) {
    eprintln!(
        "[audit-i18n] mode={} — scanned {} bundle(s)",
        report.mode.flag(),
        report.bundles_scanned.len()
    );

    let warnings = report.warning_findings();
    if !warnings.is_empty() {
        eprintln!(
            "[audit-i18n] {} warning(s) (fallback-coverable under {}):",
            warnings.len(),
            report.mode.flag()
        );
        for f in &warnings {
            eprintln!("  WARN  {}", f.describe());
        }
    }

    let blocking = report.blocking_findings();
    if blocking.is_empty() {
        eprintln!("[audit-i18n] PASS — no blocking findings");
    } else {
        eprintln!(
            "[audit-i18n] FAIL — {} blocking finding(s):",
            blocking.len()
        );
        for f in &blocking {
            eprintln!("  {}", f.describe());
        }
        eprintln!();
        eprintln!(
            "[audit-i18n] To fix: add the missing translation(s) to the shipped \
             locale catalog(s), or annotate a deliberately-fallback key with a \
             `# fallback: <reason>` comment above its en-US definition (then run \
             --warn-fallback in development). Parse / param / plural errors are \
             structural and must be fixed."
        );
    }
}

/// Resolve the workspace root from the current process environment. Walks
/// parents from `CARGO_MANIFEST_DIR` until a dir containing `Cargo.toml` +
/// `xtask/` is found (the `audit_sketches::resolve_workspace_root` precedent).
pub fn resolve_workspace_root() -> PathBuf {
    crate::walk::resolve_workspace_root()
}

/// Run the audit + print + return a process-exit-style code.
///
/// `0` = no blocking findings under the active mode. `1` = at least one
/// blocking finding. `2` = audit error (no catalogs / filesystem error).
///
/// `args` is the slice of CLI tokens after the subcommand (the mode flag +
/// `-h`/`--help`), the `audit_anti_vapor::run` precedent.
pub fn run(args: &[String]) -> i32 {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        print_help();
        return 0;
    }
    let mode = parse_mode(args);
    let root = resolve_workspace_root();
    eprintln!("[audit-i18n] workspace root: {}", root.display());

    match audit(&root, mode) {
        Ok(report) => {
            print_report(&report);
            if report.is_blocking() {
                1
            } else {
                0
            }
        }
        Err(e) => {
            eprintln!("[audit-i18n] ERROR: {e}");
            2
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_mode_defaults_to_strict() {
        assert_eq!(parse_mode(&[]), Mode::Strict);
        assert_eq!(
            parse_mode(&["--warn-fallback".to_string()]),
            Mode::WarnFallback
        );
        assert_eq!(
            parse_mode(&["--ignore-fallback".to_string()]),
            Mode::IgnoreFallback
        );
        // Last flag wins.
        assert_eq!(
            parse_mode(&["--warn-fallback".to_string(), "--strict".to_string()]),
            Mode::Strict
        );
    }

    #[test]
    fn message_key_of_line_skips_attributes_and_terms() {
        assert_eq!(
            message_key_of_line("find-bar-no-matches = No matches"),
            Some("find-bar-no-matches".to_string())
        );
        assert_eq!(message_key_of_line(".tooltip = hi"), None);
        assert_eq!(message_key_of_line("-brand-name = X"), None);
        assert_eq!(message_key_of_line("not a definition"), None);
    }

    #[test]
    fn fallback_comment_recognized() {
        assert!(is_fallback_comment("# fallback: ja keeps en"));
        assert!(is_fallback_comment("#fallback: tight"));
        assert!(is_fallback_comment("# audit-i18n: optional"));
        assert!(!is_fallback_comment("# just a normal comment"));
        assert!(!is_fallback_comment("key = value"));
    }

    #[test]
    fn bad_plural_category_detected_in_select() {
        // A select with an invalid identifier category.
        let src = "n = { $count ->\n    [one] one\n    [bogus] nope\n   *[other] other\n}\n";
        let resource = fluent_syntax::parser::parse(src).expect("parses");
        let mut bad = Vec::new();
        for entry in &resource.body {
            if let fluent_syntax::ast::Entry::Message(m) = entry {
                if let Some(p) = &m.value {
                    collect_bad_plural_categories(p, &mut bad);
                }
            }
        }
        assert_eq!(bad, vec!["bogus".to_string()]);
    }

    #[test]
    fn numeric_variant_keys_are_valid() {
        // Explicit numeric match keys are NOT plural categories.
        let src = "n = { $count ->\n    [0] none\n    [1] one\n   *[other] many\n}\n";
        let resource = fluent_syntax::parser::parse(src).expect("parses");
        let mut bad = Vec::new();
        for entry in &resource.body {
            if let fluent_syntax::ast::Entry::Message(m) = entry {
                if let Some(p) = &m.value {
                    collect_bad_plural_categories(p, &mut bad);
                }
            }
        }
        assert!(bad.is_empty(), "numeric keys must not be flagged: {bad:?}");
    }
}
