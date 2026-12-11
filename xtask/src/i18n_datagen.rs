//! `cargo xtask i18n-datagen [--check]` — the Phase 5.0-i18n **C5 data
//! story (a)**: generate (and freshness-verify) the committed, build-time
//! filtered ICU4X `.postcard` data blob the number + date formatters load
//! through `BlobDataProvider`.
//!
//! ## Why this exists (DECISIONS.md Q2)
//!
//! ICU4X 2.x defaults to `compiled_data`, which bakes the **full ~600KB
//! CLDR set per data crate** into the binary. The spec'd v0.1 ship
//! constraint is ~80KB filtered to the 5 shipped locales (I18N.md:221
//! "We will filter."; CRATES.md:3017; Dependency_Roadmap.md:167). That
//! target is reachable **only** by build-time filtering: a checked-in blob
//! covering exactly `{en, fr, de, ja, ar}` × the marker families the SHIPPED
//! formatters load, and nothing else.
//!
//! Those families are: number / datetime / calendar / plurals /
//! locale-fallback / **timezone** (Q3/Q5), plus — since the D2 deferral was
//! reversed — the **currency / measurement-unit / relative-time** markers the
//! `format::{currency, unit, relative_time}` formatters load out of
//! `icu_experimental`. The experimental families are selected marker-by-marker
//! rather than by whole slice; see [`FILTER_SPEC`](crate::i18n_datagen::FILTER_SPEC) for why.
//!
//! The blob is **checked in and regenerated only by this xtask step** — the
//! workspace has a hard zero-build-script property (no `build.rs` anywhere
//! under `crates/`), so there is no per-build datagen. A hermetic
//! `check()` mode guards staleness in CI without touching the network.
//!
//! ## Two modes
//!
//! - **`cargo xtask i18n-datagen`** (`run()`) — drives
//!   `icu_provider_export::ExportDriver` → `icu_provider_blob`'s
//!   `BlobExporter`, sourced from `icu_provider_source::SourceDataProvider`
//!   (CLDR/ICU over the network), filtered to `FILTER_SPEC`, and writes:
//!     * `crates/openapp-i18n/data/openapp_i18n_v01.postcard` (the blob), and
//!     * `crates/openapp-i18n/data/openapp_i18n_v01.manifest.json` (the
//!       tri-binding sidecar manifest — `filter_spec_hash` + `datagen_version`
//!       + `blob_sha256`).
//!   This is **feature-gated behind the xtask-only `i18n-datagen` feature**
//!   (D-C5-3) so the heavy datagen tree (`icu_provider_export` /
//!   `icu_provider_source` and their CLDR deps) never enters the default
//!   `cargo xtask audit-all` PR-blocking build graph. The
//!   `.cargo/config.toml` `xtask` alias passes no `--features`, so generation
//!   must be invoked explicitly:
//!   `cargo run -p xtask --features i18n-datagen -- i18n-datagen`.
//!   Producing the blob needs the network (CLDR sources over port 443),
//!   so the one-time generation is a **non-sandboxed / user-side step**
//!   (D-C5-1); the produced blob + manifest are then committed and CI never
//!   regenerates.
//!
//! - **`cargo xtask i18n-datagen --check`** (`check()`) — **NOT feature-gated**
//!   (it must run in the default audit build). Re-reads the committed blob +
//!   manifest from disk, **recomputes** `filter_spec_hash` from the in-code
//!   `FILTER_SPEC` (the single source of truth) and `blob_sha256` from the
//!   on-disk bytes, and returns `Ok(())` iff both bind to the recorded
//!   manifest, else a `FreshnessFault`. This is the tri-binding contract
//!   the C5 freshness witness
//!   (`xtask/tests/misc/spec_c5_i18n_datagen_check_freshness.rs`) pins: silent
//!   drift of any one of the three fields independently is a hard failure
//!   (edit the blob → `blob_sha256` mismatch; edit `FILTER_SPEC` →
//!   `filter_spec_hash` mismatch; hand-edit the manifest to paper over either
//!   → it no longer matches the bytes/const it claims to describe).
//!
//! ## The committed artifacts the witnesses observe
//!
//! `crates/openapp-i18n/data/openapp_i18n_v01.postcard` is the literal byte
//! string `crates/openapp-i18n/src/data_provider.rs` (p5i18n-09) embeds 1:1
//! via `include_bytes!("../data/openapp_i18n_v01.postcard")`, so it **is** the
//! shipped artifact `cargo bloat --release` measures — not a proxy for it. The
//! existence + size-band witness
//! (`crates/openapp-i18n/tests/misc_4/spec_c5_blob_committed_and_size_bounded.rs`)
//! reads these exact bytes off disk.

use std::path::{Path, PathBuf};

/// The canonical committed blob path, fixed by D-C5-2:
/// `<workspace>/crates/openapp-i18n/data/openapp_i18n_v01.postcard`. This is
/// the same file `crates/openapp-i18n/src/data_provider.rs` (p5i18n-09)
/// `include_bytes!`s relative to its own `CARGO_MANIFEST_DIR`, and the same
/// file the existence + size-band witness reads off disk.
pub const BLOB_RELPATH: &str = "crates/openapp-i18n/data/openapp_i18n_v01.postcard";

/// The tri-binding sidecar manifest path, beside the blob (D-C5-1). Records
/// `filter_spec_hash` + `datagen_version` + `blob_sha256` so [`check`] can
/// prove the committed blob is the one [`FILTER_SPEC`] produced.
pub const MANIFEST_RELPATH: &str = "crates/openapp-i18n/data/openapp_i18n_v01.manifest.json";

/// A marker family in [`FILTER_SPEC`]: a human label + the `icu_*::provider`
/// `MARKERS` slice it selects at generation time. The label is the canonical,
/// stable string [`digest_filter`] hashes into `filter_spec_hash`; the
/// generation half ([`run`], feature-gated) maps the label to the live
/// `&[DataMarkerInfo]` slice. Keeping the label here (always compiled) means
/// the freshness contract is verifiable in the default audit build without
/// pulling the icu provider crates.
#[derive(Clone, Copy)]
pub struct MarkerFamily {
    /// Stable canonical label hashed into `filter_spec_hash`.
    pub label: &'static str,
}

/// The single in-code source of truth for the datagen filter: the v0.1 locale
/// set × the marker families the number + date formatters consume.
///
/// **Locales — the catalog table's languages (card `w5-108`).** The languages
/// are NOT listed here: [`catalog_table_languages`] reads them from the widget
/// catalog table (`BUNDLED_WIDGET_CATALOGS`, [`TABLE_RELPATH`]), so a language
/// the framework ships catalogs for cannot lack formatter data. Table order is
/// canonical and load-bearing: [`digest_filter`] hashes the languages in it.
///
/// **Marker families:** the `DecimalFormatter` + `DateTimeFormatter` markers,
/// plus calendar / plurals / locale-fallback / **timezone** (Q3) markers —
/// each selected from its component crate's `provider::MARKERS` slice. The
/// plural-rules markers (Q5) and the timezone markers (Q3) are present **from
/// the first blob (ruling R8)** so p5i18n-10/11 never force a regen mid-wave.
///
/// **The currency / measurement-unit / relative-time families (D2 — REVERSED).**
/// These three were originally parked as "v0.2" by DECISIONS.md D2 and the blob
/// was filtered to exclude them. That deferral was **ruled invalid** (the only
/// legitimate v0.1 deferrals are GPU surfaces, non-macOS platforms, full
/// widget-tree hot reload, and Phase 5.1 tracing), so the trio now SHIPS and its
/// CLDR data is baked in here. Without these entries the formatters compile but
/// panic at runtime on `Missing data` — the filter is what makes them real.
///
/// ICU4X 2.x homes all three in `icu_experimental` (there is no stable
/// `icu_currency` / `icu_units` / `icu_relativetime` at 2.2), so the generation
/// arm below resolves them out of that crate.
///
/// **Why INDIVIDUAL markers, not `icu_experimental::provider::MARKERS`.** Every
/// other family above selects a whole crate `MARKERS` slice, but the experimental
/// slice is a grab-bag: it also carries transliterate, personnames, displaynames,
/// duration, percent, and the categorized unit-name markers, NONE of which any
/// shipped formatter loads. Baking the whole slice would inflate the blob (and its
/// size band) for data nothing can reach. The three entries below therefore name
/// EXACTLY the markers the three formatters' `try_new_unstable` `DataProvider`
/// bounds require — nothing more:
///
/// - currency  → `CurrencyEssentialsV1` (symbol/narrow) + `CurrencyExtendedDataV1`
///   + `CurrencyPatternsDataV1` (the plural-aware `Name` style) + the singleton
///   `CurrencyFractionsV1` (the per-ISO-code default fraction digits — JPY 0,
///   USD 2, BHD 3).
/// - unit      → `UnitsDisplayNamesV1`.
/// - relative  → the 24 `{Long,Short,Narrow}{Second..Year}RelativeV1` markers.
///
/// Their decimal + plural dependencies are already satisfied by the
/// `icu_decimal` / `icu_plurals` families above (Q5's one-CLDR-source rule).
pub const FILTER_SPEC: FilterSpec = FilterSpec {
    marker_families: &[
        // `DecimalFormatter` symbols + digits (number formatting).
        MarkerFamily {
            label: "icu_decimal::provider::MARKERS",
        },
        // `DateTimeFormatter` fieldset / skeleton / names markers.
        MarkerFamily {
            label: "icu_datetime::provider::MARKERS",
        },
        // Calendar systems (Q3 date input types).
        MarkerFamily {
            label: "icu_calendar::provider::MARKERS",
        },
        // CLDR plural rules (Q5) — present from the first blob (R8).
        MarkerFamily {
            label: "icu_plurals::provider::MARKERS",
        },
        // Locale fallback chains (negotiation / fallbacker).
        MarkerFamily {
            label: "icu_locale::provider::MARKERS",
        },
        // Timezone markers (Q3) — present from the first blob (R8).
        MarkerFamily {
            label: "icu_time::provider::MARKERS",
        },
        // ── D2-REVERSED: the shipped currency / unit / relative-time trio ──
        // Explicit marker selections (see the doc above) — NOT the whole
        // `icu_experimental::provider::MARKERS` grab-bag.
        MarkerFamily {
            label: "icu_experimental::dimension::provider::currency (essentials + extended + patterns + fractions)",
        },
        MarkerFamily {
            label: "icu_experimental::dimension::provider::units (display_names)",
        },
        MarkerFamily {
            label: "icu_experimental::relativetime::provider (long/short/narrow x second..year)",
        },
        // ── Card w7-05: the percent and compact-decimal data (owner datagen) ──
        // `PercentFormatter` loads exactly `PercentEssentialsV1`; the compact
        // decimal formatter loads one of the short / long pattern markers.
        // UNUSED for now (coordinator's ruling (c-stays), 2026-10-03): measured
        // on this blob, icu_experimental 0.5's percent essentials lose fr's
        // NARROW no-break space (U+202F) and ar's ARABIC PERCENT SIGN + ALM, so
        // a percent keeps the catalog message (`percent-readout`) around the
        // door's number. Re-measure fr and ar at the next icu bump; no shipped
        // formatter loads the compact pair yet either (Badge keeps "{max}+").
        MarkerFamily {
            label: "icu_experimental::dimension::provider::percent (essentials)",
        },
        MarkerFamily {
            label: "icu_decimal::provider (compact short + long)",
        },
    ],
};

/// The datagen filter spec: the marker families the blob is generated from
/// (the languages come from the catalog table, [`catalog_table_languages`]).
/// With those languages, the canonical source of truth that [`digest_filter`]
/// hashes into the manifest's `filter_spec_hash`.
pub struct FilterSpec {
    /// The marker families selected at generation time (D2-excluded families
    /// are simply absent).
    pub marker_families: &'static [MarkerFamily],
}

/// The sidecar manifest recorded beside the committed blob (D-C5-1). Its three
/// fields are the tri-binding [`check`] re-derives and compares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    /// `sha256` of the canonicalized languages + [`FILTER_SPEC`] (see [`digest_filter`]).
    pub filter_spec_hash: String,
    /// The languages the blob carries data for — the catalog table's at
    /// generation time (card `w5-108`). An old manifest without the field reads
    /// as none, so it covers no language of the table.
    pub locales: Vec<String>,
    /// `icu4x-datagen` / CLDR provenance string recorded at generation time
    /// (e.g. the `SourceDataProvider` tested-versions string). [`check`]
    /// round-trips it; the binding shape — recompute vs. record — is what the
    /// freshness gate pins.
    pub datagen_version: String,
    /// `sha256` of the on-disk blob bytes.
    pub blob_sha256: String,
}

/// The fault [`check`] returns when a freshness leg fails. Each variant is one
/// of the independent drift classes the tri-binding rejects.
#[derive(Debug, PartialEq, Eq)]
pub enum FreshnessFault {
    /// Recorded `blob_sha256` ≠ `sha256` of the on-disk blob bytes (the
    /// witness's M1 / M3-over-blob class — a silent `.postcard` edit, or a
    /// forged `blob_sha256` record).
    BlobDrift {
        /// The `sha256` the manifest claims for the blob.
        recorded: String,
        /// The `sha256` recomputed from the on-disk blob bytes.
        recomputed: String,
    },
    /// Recorded `filter_spec_hash` ≠ `sha256` of the in-code [`FILTER_SPEC`]
    /// (the witness's M2 / M3-over-filter class — an unregenerated filter
    /// edit, e.g. a sneaked-in D2-deferred marker family, or a forged
    /// `filter_spec_hash` record).
    FilterDrift {
        /// The `sha256` the manifest claims for the filter spec.
        recorded: String,
        /// The `sha256` recomputed from the in-code [`FILTER_SPEC`].
        recomputed: String,
    },
    /// The committed blob (or manifest) could not be read off disk — the
    /// artifact is absent or unreadable.
    MissingArtifact {
        /// The path that could not be read.
        path: PathBuf,
        /// The underlying I/O error message.
        message: String,
    },
    /// The catalog table ships a language the blob's manifest does not cover
    /// (card `w5-108`) — the blob must be regenerated (the network step).
    LanguagesUncovered {
        /// The table's languages the manifest does not record.
        missing: Vec<String>,
        /// The languages the manifest records.
        recorded: Vec<String>,
    },
    /// The catalog table could not be read into its languages — a missing or
    /// unparsable file, no `BUNDLED_WIDGET_CATALOGS`, a row of an unknown
    /// shape, or zero rows (card `w5-108`: never an empty or partial list).
    TableUnreadable {
        /// `<path>:<line>` of the problem.
        at: String,
        /// What is wrong there.
        message: String,
    },
    /// The on-disk manifest could not be parsed into the three recorded
    /// fields.
    ManifestMalformed {
        /// The manifest path.
        path: PathBuf,
        /// Why the parse failed.
        message: String,
    },
}

impl std::fmt::Display for FreshnessFault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FreshnessFault::BlobDrift {
                recorded,
                recomputed,
            } => write!(
                f,
                "blob drift: manifest records blob_sha256={recorded} but the on-disk blob hashes \
                 to {recomputed}. The committed .postcard was edited without re-running \
                 `cargo run -p xtask --features i18n-datagen -- i18n-datagen`."
            ),
            FreshnessFault::FilterDrift {
                recorded,
                recomputed,
            } => write!(
                f,
                "filter drift: manifest records filter_spec_hash={recorded} but the in-code \
                 FILTER_SPEC hashes to {recomputed}. The locale/marker filter was edited (or a \
                 D2-excluded family was added) without regenerating the blob + manifest."
            ),
            FreshnessFault::MissingArtifact { path, message } => write!(
                f,
                "missing artifact `{}`: {message}. Run \
                 `cargo run -p xtask --features i18n-datagen -- i18n-datagen` (needs network) to \
                 generate + commit the blob and manifest.",
                path.display()
            ),
            FreshnessFault::ManifestMalformed { path, message } => {
                write!(f, "malformed manifest `{}`: {message}.", path.display())
            }
            FreshnessFault::LanguagesUncovered { missing, recorded } => {
                let missing: Vec<String> = missing.iter().map(|l| format!("`{l}`")).collect();
                write!(
                    f,
                    "languages uncovered: the catalog table ships {} but the blob's manifest records \
                     {recorded:?} — no formatter data for them. Regenerate the blob + manifest: \
                     `cargo run -p xtask --features i18n-datagen -- i18n-datagen` (needs network).",
                    missing.join(", ")
                )
            }
            FreshnessFault::TableUnreadable { at, message } => {
                write!(f, "unreadable catalog table at {at}: {message}")
            }
        }
    }
}

impl std::error::Error for FreshnessFault {}

/// Resolve the workspace root from `CARGO_MANIFEST_DIR` (xtask's manifest dir
/// is `xtask/`, so the parent is the root). Mirrors the sibling audit modules'
/// resolver so the blob/manifest paths are stable regardless of the invoking
/// cwd.
pub fn resolve_workspace_root() -> PathBuf {
    if let Ok(manifest_dir) = std::env::var("CARGO_MANIFEST_DIR") {
        let manifest = PathBuf::from(&manifest_dir);
        let mut p: &Path = &manifest;
        loop {
            if p.join("Cargo.toml").exists() && p.join("xtask").is_dir() {
                return p.to_path_buf();
            }
            match p.parent() {
                Some(parent) => p = parent,
                None => break,
            }
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

/// The committed blob's absolute path under `root`.
pub fn blob_path(root: &Path) -> PathBuf {
    root.join(BLOB_RELPATH)
}

/// The sidecar manifest's absolute path under `root`.
pub fn manifest_path(root: &Path) -> PathBuf {
    root.join(MANIFEST_RELPATH)
}

// ───────────────────────────────────────────────────────────────────────────
// Digest — real sha256 (D-C5-1). `sha2` is a workspace dep already in the
// lockfile (used by openapp-workspace-tests); adding the edge to xtask keeps
// `check()` in the DEFAULT (non-`i18n-datagen`) build graph so it runs in the
// PR-blocking audit. The freshness witness ships its own FNV-1a stand-in (it
// must add no hasher dep); `check()` uses this real sha256.
// ───────────────────────────────────────────────────────────────────────────

/// `sha256` of arbitrary bytes, lowercase-hex. The real digest [`check`] uses
/// for `blob_sha256`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let out = hasher.finalize();
    let mut s = String::with_capacity(out.len() * 2);
    for b in out {
        use std::fmt::Write as _;
        let _ = write!(s, "{b:02x}");
    }
    s
}

/// Canonicalize [`FilterSpec`] into a deterministic byte string and `sha256`
/// it. Order-sensitive and field-separated so adding / removing / reordering a
/// locale or marker family changes the digest (the witness's M2 drift class).
/// This is the **single** place the filter is hashed; both [`run`] (when it
/// records the manifest) and [`check`] (when it re-derives) call it, so the
/// recorded and recomputed hashes can only agree on an unchanged filter.
pub fn digest_filter(languages: &[String], filter: &FilterSpec) -> String {
    let mut buf = String::new();
    buf.push_str("openapp-i18n-datagen-filter-v1\n");
    buf.push_str("locales:");
    for l in languages {
        buf.push_str(l);
        buf.push(',');
    }
    buf.push_str("\nmarkers:");
    for m in filter.marker_families {
        buf.push_str(m.label);
        buf.push(',');
    }
    buf.push('\n');
    sha256_hex(buf.as_bytes())
}

// ───────────────────────────────────────────────────────────────────────────
// Manifest (de)serialization — a tiny dependency-free JSON shape so `check()`
// stays in the default build graph (no serde/json dep added to the audit
// build). Three flat string fields; the writer emits canonical JSON and the
// reader does a minimal field extraction.
// ───────────────────────────────────────────────────────────────────────────

impl Manifest {
    /// Serialize to canonical pretty JSON (the on-disk sidecar form).
    pub fn to_json(&self) -> String {
        // Three flat string fields; values are hex digests / a provenance
        // string with no characters needing JSON escaping beyond the basics,
        // but escape defensively all the same.
        let locales: Vec<String> = self
            .locales
            .iter()
            .map(|l| format!("\"{}\"", json_escape(l)))
            .collect();
        format!(
            "{{\n  \"filter_spec_hash\": \"{}\",\n  \"locales\": [{}],\n  \"datagen_version\": \"{}\",\n  \"blob_sha256\": \"{}\"\n}}\n",
            json_escape(&self.filter_spec_hash),
            locales.join(", "),
            json_escape(&self.datagen_version),
            json_escape(&self.blob_sha256),
        )
    }

    /// Parse the on-disk sidecar JSON. Minimal extractor (no json dep): finds
    /// each `"key": "value"` flat string field. Returns
    /// [`FreshnessFault::ManifestMalformed`] if any of the three fields is
    /// absent.
    pub fn from_json(path: &Path, text: &str) -> Result<Manifest, FreshnessFault> {
        let filter_spec_hash = extract_json_string(text, "filter_spec_hash").ok_or_else(|| {
            FreshnessFault::ManifestMalformed {
                path: path.to_path_buf(),
                message: "missing `filter_spec_hash` field".to_string(),
            }
        })?;
        let datagen_version = extract_json_string(text, "datagen_version").ok_or_else(|| {
            FreshnessFault::ManifestMalformed {
                path: path.to_path_buf(),
                message: "missing `datagen_version` field".to_string(),
            }
        })?;
        let blob_sha256 = extract_json_string(text, "blob_sha256").ok_or_else(|| {
            FreshnessFault::ManifestMalformed {
                path: path.to_path_buf(),
                message: "missing `blob_sha256` field".to_string(),
            }
        })?;
        let locales = extract_json_string_list(text, "locales").unwrap_or_default();
        Ok(Manifest {
            filter_spec_hash,
            locales,
            datagen_version,
            blob_sha256,
        })
    }
}

/// Escape a string for embedding in a JSON double-quoted scalar.
fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

/// Extract a flat `"key": "value"` string field from minimal JSON. Returns the
/// unescaped value, or `None` if the key/value pair is absent. Handles the
/// basic escapes [`json_escape`] emits.
fn extract_json_string(text: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let key_pos = text.find(&needle)?;
    let after_key = &text[key_pos + needle.len()..];
    let colon = after_key.find(':')?;
    let after_colon = &after_key[colon + 1..];
    let open = after_colon.find('"')?;
    let value_region = &after_colon[open + 1..];
    // Walk to the closing unescaped quote, un-escaping as we go.
    let mut out = String::new();
    let mut chars = value_region.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                other => out.push(other),
            },
            c => out.push(c),
        }
    }
    None
}

/// Extract a flat `"key": ["a", "b"]` list of plain strings (no escapes) from
/// minimal JSON; `None` when the key is absent.
fn extract_json_string_list(text: &str, key: &str) -> Option<Vec<String>> {
    let needle = format!("\"{key}\"");
    let after_key = &text[text.find(&needle)? + needle.len()..];
    let open = after_key.find('[')?;
    let close = after_key.find(']')?;
    let inner = after_key.get(open + 1..close)?;
    Some(
        inner
            .split('"')
            .skip(1)
            .step_by(2)
            .map(str::to_owned)
            .collect(),
    )
}

// ───────────────────────────────────────────────────────────────────────────
// The catalog table — the languages the blob must carry (card `w5-108`).
// ───────────────────────────────────────────────────────────────────────────

/// The widget catalog table under a workspace root: the file that declares
/// `BUNDLED_WIDGET_CATALOGS`, whose rows' tags name the languages the blob
/// must carry data for.
pub const TABLE_RELPATH: &str = "crates/openapp-widgets/src/bundled_i18n.rs";

/// The languages of the catalog table: each row's tag's language subtag, in
/// table order, first occurrence kept (`en-US` → `en`). Read with `syn` (xtask
/// cannot link openapp-widgets, which pulls Skia).
///
/// Fails LOUDLY with the file and line — never an empty or partial list — on a
/// file it cannot read or parse, a missing `BUNDLED_WIDGET_CATALOGS`, a row
/// that is not a `("tag", source)` tuple, or zero rows.
pub fn catalog_table_languages(root: &Path) -> Result<Vec<String>, FreshnessFault> {
    use syn::spanned::Spanned as _;
    let path = root.join(TABLE_RELPATH);
    let at = |line: usize| format!("{}:{line}", TABLE_RELPATH);
    let fault = |line: usize, message: String| FreshnessFault::TableUnreadable {
        at: at(line),
        message,
    };
    let source = std::fs::read_to_string(&path)
        .map_err(|e| fault(1, format!("cannot read `{}`: {e}", path.display())))?;
    let file = syn::parse_file(&source)
        .map_err(|e| fault(e.span().start().line, format!("does not parse: {e}")))?;
    let table = file
        .items
        .iter()
        .find_map(|item| match item {
            syn::Item::Const(c) if c.ident == "BUNDLED_WIDGET_CATALOGS" => Some(c),
            _ => None,
        })
        .ok_or_else(|| fault(1, "declares no `BUNDLED_WIDGET_CATALOGS`".to_owned()))?;
    let table_line = table.span().start().line;
    let mut expr = &*table.expr;
    if let syn::Expr::Reference(reference) = expr {
        expr = &reference.expr;
    }
    let syn::Expr::Array(rows) = expr else {
        return Err(fault(
            table_line,
            "`BUNDLED_WIDGET_CATALOGS` is not `&[ … ]` — an unknown table shape".to_owned(),
        ));
    };
    if rows.elems.is_empty() {
        return Err(fault(
            table_line,
            "`BUNDLED_WIDGET_CATALOGS` has zero rows".to_owned(),
        ));
    }
    let mut languages: Vec<String> = Vec::new();
    for row in &rows.elems {
        let line = row.span().start().line;
        let tag = match row {
            syn::Expr::Tuple(tuple) if tuple.elems.len() == 2 => match tuple.elems.first() {
                Some(syn::Expr::Lit(syn::ExprLit {
                    lit: syn::Lit::Str(tag),
                    ..
                })) => tag.value(),
                _ => {
                    return Err(fault(
                        line,
                        "a row whose first field is not a string tag".to_owned(),
                    ))
                }
            },
            _ => {
                return Err(fault(
                    line,
                    "a row that is not a `(\"tag\", source)` tuple — an unknown row shape"
                        .to_owned(),
                ))
            }
        };
        let language = tag
            .split('-')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        if language.is_empty() || !language.chars().all(|c| c.is_ascii_alphabetic()) {
            return Err(fault(
                line,
                format!("the tag `{tag}` has no language subtag"),
            ));
        }
        if !languages.contains(&language) {
            languages.push(language);
        }
    }
    Ok(languages)
}

// ───────────────────────────────────────────────────────────────────────────
// check() — the tri-binding freshness verifier. NOT feature-gated: it must run
// in the default `cargo xtask audit-*` build, with no datagen tree. Recomputes
// each leg from its source of truth and compares to the recorded manifest.
// ───────────────────────────────────────────────────────────────────────────

/// Verify the committed blob + manifest are fresh against the in-code
/// [`FILTER_SPEC`] and the on-disk blob bytes (the D-C5-1 tri-binding).
///
/// Returns `Ok(())` iff:
/// 1. the blob + manifest both exist and the manifest parses, and
/// 2. `sha256(FILTER_SPEC)` == the recorded `filter_spec_hash`, and
/// 3. `sha256(blob bytes)` == the recorded `blob_sha256`.
///
/// Any single independent drift is a hard failure — see [`FreshnessFault`].
/// This is the exact contract the C5 freshness witness pins.
pub fn check() -> Result<(), FreshnessFault> {
    let root = resolve_workspace_root();
    check_at(&root)
}

/// [`check`] against an explicit workspace root (testable / cwd-independent).
pub fn check_at(root: &Path) -> Result<(), FreshnessFault> {
    let blob = blob_path(root);
    let manifest = manifest_path(root);

    let blob_bytes = std::fs::read(&blob).map_err(|e| FreshnessFault::MissingArtifact {
        path: blob.clone(),
        message: e.to_string(),
    })?;
    let manifest_text =
        std::fs::read_to_string(&manifest).map_err(|e| FreshnessFault::MissingArtifact {
            path: manifest.clone(),
            message: e.to_string(),
        })?;

    let recorded = Manifest::from_json(&manifest, &manifest_text)?;

    // Leg 0 (w5-108): every language of the catalog table has data in the blob.
    let languages = catalog_table_languages(root)?;
    let missing: Vec<String> = languages
        .iter()
        .filter(|l| !recorded.locales.contains(l))
        .cloned()
        .collect();
    if !missing.is_empty() {
        return Err(FreshnessFault::LanguagesUncovered {
            missing,
            recorded: recorded.locales,
        });
    }

    // Leg 1: filter binding — recompute from the table's languages + the
    // in-code marker families.
    let recomputed_filter = digest_filter(&languages, &FILTER_SPEC);
    if recomputed_filter != recorded.filter_spec_hash {
        return Err(FreshnessFault::FilterDrift {
            recorded: recorded.filter_spec_hash,
            recomputed: recomputed_filter,
        });
    }

    // Leg 2: blob binding — recompute from the on-disk bytes.
    let recomputed_blob = sha256_hex(&blob_bytes);
    if recomputed_blob != recorded.blob_sha256 {
        return Err(FreshnessFault::BlobDrift {
            recorded: recorded.blob_sha256,
            recomputed: recomputed_blob,
        });
    }

    Ok(())
}

// ───────────────────────────────────────────────────────────────────────────
// run() — the generation half. Feature-gated behind `i18n-datagen` so the
// heavy datagen tree never enters the default audit build graph (D-C5-3).
// Needs network (CLDR sources via SourceDataProvider over port 443), so the
// one-time generation is a user-side / non-sandboxed step (D-C5-1).
// ───────────────────────────────────────────────────────────────────────────

/// Generate the committed blob + tri-binding manifest by driving
/// [`icu_provider_export::ExportDriver`] → `BlobExporter`, sourced from
/// [`icu_provider_source::SourceDataProvider`] (CLDR/ICU over the network),
/// filtered to [`FILTER_SPEC`].
///
/// **Network step (D-C5-1):** `SourceDataProvider::new()` downloads CLDR/ICU
/// data from GitHub (port 443). The sandboxed audit/CI environment cannot
/// reach the network, so this runs as a one-time user-side / non-sandboxed
/// step; the produced blob + manifest are then committed and CI verifies
/// hermetically via [`check`].
#[cfg(feature = "i18n-datagen")]
pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    use icu_provider_blob::export::BlobExporter;
    use icu_provider_export::{DataLocaleFamily, DeduplicationStrategy, ExportDriver};
    use icu_provider_source::SourceDataProvider;
    use std::io::Cursor;

    let root = resolve_workspace_root();
    let blob = blob_path(&root);
    let manifest = manifest_path(&root);

    if let Some(parent) = blob.parent() {
        std::fs::create_dir_all(parent)?;
    }

    // CLDR/ICU source provider — the `networking` feature (activated by the
    // `i18n-datagen` feature) lets `new()` download the tested-versions data
    // set from GitHub. The provenance string recorded in the manifest's
    // `datagen_version` field is derived from this provider's pinned versions.
    let provider = SourceDataProvider::new();

    // The fallbacker the ExportDriver uses to compute fallback chains for the
    // requested locale families (sourced from the same provider).
    let fallbacker = icu_locale::LocaleFallbacker::try_new_unstable(&provider)?;

    // Locale families (w5-108): each language of the catalog table plus its
    // descendants, so the blob carries the full fallback subtree of every
    // language the framework ships catalogs for.
    let languages = catalog_table_languages(&root)?;
    let locale_families: Vec<DataLocaleFamily> = languages
        .iter()
        .map(|tag| {
            let loc: icu_locale_core::DataLocale =
                tag.parse().expect("a catalog-table language parses");
            DataLocaleFamily::with_descendants(loc)
        })
        .collect();

    // Resolve each marker family label to the live markers it selects. The label
    // set here is bound to FILTER_SPEC; adding a family to FILTER_SPEC without a
    // matching arm here is a runtime-detectable gap (the `other` arm below).
    //
    // The six core families each select a whole crate `provider::MARKERS` slice.
    // The three D2-reversed families (currency / unit / relative-time) select
    // INDIVIDUAL markers out of `icu_experimental` — its `MARKERS` slice is a
    // grab-bag (transliterate / personnames / displaynames / duration / percent /
    // categorized unit names) that no shipped formatter loads, so baking it whole
    // would inflate the blob for unreachable data. See the FILTER_SPEC doc.
    use icu_experimental::dimension::provider::currency::{
        essentials::CurrencyEssentialsV1, extended::CurrencyExtendedDataV1,
        fractions::CurrencyFractionsV1, patterns::CurrencyPatternsDataV1,
    };

    use icu_experimental::dimension::provider::units::display_names::UnitsDisplayNamesV1;
    use icu_experimental::relativetime::provider as rt;

    // `<Marker>::INFO` is an associated const of the `DataMarker` trait, so the trait
    // must be in scope for the per-marker selections below to resolve. (The six core
    // families select whole `MARKERS` slices and so never needed it.)
    use icu_provider::DataMarker;

    let mut markers: Vec<icu_provider::DataMarkerInfo> = Vec::new();
    for family in FILTER_SPEC.marker_families {
        let selected: Vec<icu_provider::DataMarkerInfo> = match family.label {
            "icu_decimal::provider::MARKERS" => icu_decimal::provider::MARKERS.to_vec(),
            "icu_datetime::provider::MARKERS" => icu_datetime::provider::MARKERS.to_vec(),
            "icu_calendar::provider::MARKERS" => icu_calendar::provider::MARKERS.to_vec(),
            "icu_plurals::provider::MARKERS" => icu_plurals::provider::MARKERS.to_vec(),
            "icu_locale::provider::MARKERS" => icu_locale::provider::MARKERS.to_vec(),
            "icu_time::provider::MARKERS" => icu_time::provider::MARKERS.to_vec(),

            // `format::currency` — `CurrencyFormatter` (Symbol/Narrow) loads
            // Essentials; `LongCurrencyFormatter` (the plural-aware `Name` style)
            // loads Extended + Patterns; the singleton Fractions marker carries the
            // per-ISO-code default fraction digits (JPY 0 / USD 2 / BHD 3).
            l if l.starts_with("icu_experimental::dimension::provider::currency") => vec![
                CurrencyEssentialsV1::INFO,
                CurrencyExtendedDataV1::INFO,
                CurrencyPatternsDataV1::INFO,
                CurrencyFractionsV1::INFO,
            ],

            // `format::unit` — `UnitsFormatter` loads exactly this one marker
            // (its decimal + cardinal-plural deps are already in the blob).
            l if l.starts_with("icu_experimental::dimension::provider::units") => {
                vec![UnitsDisplayNamesV1::INFO]
            }

            // `format::relative_time` — one marker per (style x unit) pair; ICU4X
            // splits relative-time data across 24 separate markers and the
            // constructor for each pair loads only its own.
            l if l.starts_with("icu_experimental::relativetime::provider") => vec![
                rt::LongSecondRelativeV1::INFO,
                rt::LongMinuteRelativeV1::INFO,
                rt::LongHourRelativeV1::INFO,
                rt::LongDayRelativeV1::INFO,
                rt::LongWeekRelativeV1::INFO,
                rt::LongMonthRelativeV1::INFO,
                rt::LongQuarterRelativeV1::INFO,
                rt::LongYearRelativeV1::INFO,
                rt::ShortSecondRelativeV1::INFO,
                rt::ShortMinuteRelativeV1::INFO,
                rt::ShortHourRelativeV1::INFO,
                rt::ShortDayRelativeV1::INFO,
                rt::ShortWeekRelativeV1::INFO,
                rt::ShortMonthRelativeV1::INFO,
                rt::ShortQuarterRelativeV1::INFO,
                rt::ShortYearRelativeV1::INFO,
                rt::NarrowSecondRelativeV1::INFO,
                rt::NarrowMinuteRelativeV1::INFO,
                rt::NarrowHourRelativeV1::INFO,
                rt::NarrowDayRelativeV1::INFO,
                rt::NarrowWeekRelativeV1::INFO,
                rt::NarrowMonthRelativeV1::INFO,
                rt::NarrowQuarterRelativeV1::INFO,
                rt::NarrowYearRelativeV1::INFO,
            ],

            // `format::value` percent (card w7-05) — `PercentFormatter` loads
            // exactly this one marker (its decimal deps are in the blob above).
            l if l.starts_with("icu_experimental::dimension::provider::percent") => {
                vec![icu_experimental::dimension::provider::percent::PercentEssentialsV1::INFO]
            }

            // Compact decimal (card w7-05) — "1.2K" / "1,2 Tsd." patterns, short and
            // long. Behind icu_decimal's `unstable` feature (xtask/Cargo.toml).
            l if l.starts_with("icu_decimal::provider (compact") => vec![
                icu_decimal::provider::DecimalCompactShortV1::INFO,
                icu_decimal::provider::DecimalCompactLongV1::INFO,
            ],

            other => {
                return Err(format!(
                    "FILTER_SPEC marker family `{other}` has no generation arm in \
                     i18n_datagen::run — add the matching marker mapping"
                )
                .into());
            }
        };
        markers.extend(selected);
    }
    // With icu_decimal's `unstable` feature its `MARKERS` slice also lists the
    // compact pair the explicit w7-05 family names: export each marker once.
    let mut unique: Vec<icu_provider::DataMarkerInfo> = Vec::with_capacity(markers.len());
    for m in markers {
        if !unique.contains(&m) {
            unique.push(m);
        }
    }
    let markers = unique;

    // Export into an in-memory sink so we can hash the bytes for the manifest
    // before writing the blob to disk (the manifest's blob_sha256 must bind
    // the exact bytes we commit).
    let mut sink: Vec<u8> = Vec::new();
    {
        let exporter = BlobExporter::new_with_sink(Box::new(Cursor::new(&mut sink)));
        ExportDriver::new(
            locale_families,
            DeduplicationStrategy::None.into(),
            fallbacker,
        )
        .with_markers(markers)
        .export(&provider, exporter)?;
    }

    // Write the blob, then the manifest binding the exact committed bytes.
    std::fs::write(&blob, &sink)?;

    let datagen_version = format!(
        "icu_provider_source {} / CLDR-tested-versions",
        env!("CARGO_PKG_VERSION")
    );
    let recorded = Manifest {
        filter_spec_hash: digest_filter(&languages, &FILTER_SPEC),
        locales: languages.clone(),
        datagen_version,
        blob_sha256: sha256_hex(&sink),
    };
    std::fs::write(&manifest, recorded.to_json())?;

    eprintln!(
        "[i18n-datagen] wrote {} ({} bytes) + {}",
        blob.display(),
        sink.len(),
        manifest.display()
    );
    // Sanity: the freshly-written pair must pass check().
    check_at(&root).map_err(|f| -> Box<dyn std::error::Error> { Box::new(f) })?;
    eprintln!("[i18n-datagen] freshness check OK");
    Ok(())
}

/// `run()` is only built with the `i18n-datagen` feature. In the default audit
/// build it is unavailable; the dispatch arm prints the feature-passing
/// command (see `main.rs`). This stub exists so a default-feature caller that
/// reaches the generate arm gets a clear diagnostic rather than a missing
/// symbol.
#[cfg(not(feature = "i18n-datagen"))]
pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    Err(
        "`i18n-datagen` generation requires the xtask-only `i18n-datagen` feature \
         (the heavy datagen tree is kept out of the default audit build, D-C5-3). \
         Run: cargo run -p xtask --features i18n-datagen -- i18n-datagen"
            .into(),
    )
}
