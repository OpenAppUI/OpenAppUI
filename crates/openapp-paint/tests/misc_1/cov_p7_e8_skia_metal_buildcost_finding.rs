//! Phase 7 — Metal GPU backend — entry **E8** (`gpu-metal` feature plumbing +
//! skia-safe Metal **build-cost** confirmation — user-ruled **D3/D7**).
//! **D6-kind-3 COVERAGE / DOCUMENTATION SEAM (`is_red = false`)** — a
//! mutation-resistant PIN of the empirical **D7 build-cost finding** so it
//! cannot silently rot.
//!
//! ============================================================================
//! WHY THIS IS A GREEN COVERAGE / DOCUMENTATION SEAM, NOT AN `INTENTIONAL RED`
//! ============================================================================
//!
//! Registry: `docs/build/phase7-MetalGPU/INDEX.md` (Phase-7 Metal GPU backend).
//! Binding witness-kind rules + decisions:
//! `docs/build/phase7-MetalGPU/ENTRIES.md` §D6 (kind-3 coverage/live-gate) +
//! §D7 (build-cost finding) + §D3 (metal-rs) + §E8. Sibling source-presence
//! witness (the manifest WIRING, RED until E8 lands):
//! `crates/openapp-paint/tests/p7/p7_e8_gpu_metal_feature_dep_wiring_source_presence.rs`.
//!
//! D7 is, by ENTRIES.md's own framing, an **empirical fact to be CONFIRMED**, not
//! a behavioral gap: *"skia-safe `metal` build cost is CONFIRMED during
//! investigation … Determine empirically (or from the skia-binaries release
//! assets) whether enabling skia-safe 0.97.2's `metal` feature pulls a prebuilt
//! binary (fast) or forces a from-source skia build (~8 min)."* The investigation
//! resolved it: the OpenApp workspace's **lean** skia-safe feature key
//! (`["textlayout", "binary-cache"]` — `textlayout` being the ONLY skia C++
//! feature; `binary-cache` is the cargo *download-if-available* mechanism, not a
//! skia C++ feature) matches **no published rust-skia prebuilt binary** — the
//! published `skia-binaries` release assets are keyed to rust-skia's full DEFAULT
//! feature combination (gl + textlayout + svg + webp-* …), which this pin
//! deliberately does NOT request (`default-features = false`). So skia **already
//! builds from source today**, before any Metal work. Therefore enabling
//! `skia-safe/metal` (E8) adds only the **Ganesh + Metal backend codegen to an
//! already-from-source build** — an incremental cost, NOT the feared **0 → ~8-min
//! cold-compile cliff** (there was never a prebuilt being used for the cliff to
//! exist). That makes the §"Principle 8" <2-min cold-compile concern a
//! pre-existing condition E8 inherits, not one E8 introduces.
//!
//! Because the finding is a documented EMPIRICAL FACT (not a missing production
//! symbol), a behavioral RED on `main` would be the wrong shape — there is no
//! spec-mandated downstream effect for an `INTENTIONAL RED` to fail against, and
//! faking one would be coverage theater (ENTRIES.md §D6: *"honesty over coverage
//! theater"*). And the on-disk realization of the finding — *actually timing a
//! `cargo build -p openapp-paint --features gpu-metal`* — is a **live
//! execution-time gate** (it forces a full from-source Ganesh build; doctrine +
//! D7 forbid a planning witness from enabling the metal feature), NOT something a
//! `cargo test` can do headless. The correct witness kind is the **D6 kind-3
//! coverage / documentation seam**: ship a mutation-resistant GREEN pin of the
//! unit-testable facts (the lean feature key as committed + the finding recorded
//! as a constant) AND name the live-Mac execution gate the seam cannot cover.
//!
//! This file is **GREEN at HEAD** and is the standing anti-rot guard for D7: it
//! ties the recorded finding to the REAL `skia-safe` key in the root `Cargo.toml`,
//! so the finding cannot drift out of sync with the manifest without going RED.
//!
//! ## What it pins (the two unit-testable D7 facts — read from real artifacts)
//!
//!   (a) **The lean skia-safe feature key.** It reads the WORKSPACE-ROOT
//!       `Cargo.toml` (`$CARGO_MANIFEST_DIR/../../Cargo.toml`), isolates the
//!       `[workspace.dependencies]` `skia-safe = { … }` pin, and asserts the
//!       requested skia C++ feature set is exactly `{textlayout}` (the lean key
//!       that matches no prebuilt) — i.e. `textlayout` present; `binary-cache`
//!       present BUT classified as the cargo download mechanism, not a skia C++
//!       feature; and NONE of the heavyweight skia C++ backends/codecs that the
//!       published prebuilts bundle (`gl`, `vulkan`, `metal`, `d3d`, `egl`, `x11`,
//!       `wayland`, `webp`, `webp-encode`, `webp-decode`, `pdf`, `svg`). The
//!       `default-features = false` is asserted too (without it cargo would pull
//!       rust-skia's full default set → a prebuilt WOULD match → the finding's
//!       premise would be false).
//!
//!   (b) **The finding recorded as a committed constant.** The empirical D7
//!       verdict is captured as the `D7_FINDING` constant below (a committed note,
//!       per the task's "doc constant / committed note records that this lean key
//!       matches no published prebuilt and already builds from source"), and the
//!       seam asserts that note names BOTH load-bearing facts — "no … prebuilt"
//!       and "from source" — and the incremental ("only … ganesh", "not …
//!       cliff") framing. If a maker edits the skia key (a) but forgets to revisit
//!       the finding, the key-vs-finding consistency assertion catches the drift.
//!
//! ============================================================================
//! THE MUTATION(S) THAT FLIP THIS SEAM RED  (mutation-resistance contract)
//! ============================================================================
//!
//! The seam reads the REAL root manifest and the committed finding constant, so:
//!   - **add `default-features = true` (or drop `default-features = false`) to the
//!     skia-safe pin** → a published rust-skia prebuilt WOULD then match the
//!     default key and the "already builds from source" premise would be FALSE →
//!     `skia_safe_pin_disables_default_features` RED (the finding's premise is
//!     guarded, not assumed).
//!   - **add a heavyweight skia C++ backend/codec to the key** (e.g. `"gl"`,
//!     `"metal"`, `"d3d"`, `"webp"`) → the lean-key claim is violated →
//!     `skia_safe_feature_key_is_lean_textlayout_only` RED. (This is exactly the
//!     class of edit that would silently change whether a prebuilt matches — the
//!     anti-rot point.)
//!   - **delete/garble the recorded finding** (drop "from source", drop "prebuilt",
//!     drop the incremental framing) → `d7_finding_records_no_prebuilt_from_source`
//!     RED — the finding cannot be silently erased.
//!   - **change the skia key without updating the recorded finding's quoted key**
//!     → `d7_finding_quotes_the_committed_skia_key` RED — finding and manifest
//!     cannot drift apart.
//!
//! AP#18 revert-replay (for the E8 maker): when card E8 lands, the manifest gains
//! `skia-safe?/metal` on the `gpu-metal` FEATURE (not on the base `skia-safe`
//! pin), so THIS seam's base-pin assertions stay GREEN — the base key remains
//! lean and `metal` is only pulled when `--features gpu-metal` is passed. If a
//! maker instead (wrongly) adds `metal` to the BASE `skia-safe` pin (forcing every
//! build to compile the Metal backend), assertion (a) re-flips RED — guarding the
//! D4/D7 contract that the default/fallback build stays lean. Reverting the E8
//! `gpu-metal` body has NO effect on this seam (it pins the base key + the
//! finding, which are E8-independent) — the WIRING revert is owned by the sibling
//! source-presence witness; THIS seam owns the build-cost FINDING.
//!
//! ============================================================================
//! THE LIVE-MAC EXECUTION GATE THIS SEAM CANNOT COVER  (named, per D6 kind-3)
//! ============================================================================
//!
//! The seam pins the feature key + the recorded finding headless; it structurally
//! CANNOT run the build whose timing IS the finding. The E8 card MUST gate that at
//! execution time on a real Mac (precedent: the phase5.0-a11y live-VoiceOver probe
//! — capture the timing/exit code DIRECTLY from the subprocess, NEVER through a
//! `tail`/pipe, which hid a false-green once):
//!   - **E8 LIVE BUILD-COST GATE:** on a real Mac, run a ONE-TIME cold
//!     `time cargo build -p openapp-paint --features gpu-metal` (from a clean
//!     `target/`), capture the wall-clock duration DIRECTLY, and record it in the
//!     E8 card. The finding's claim — "metal adds only the Ganesh backend to an
//!     already-from-source build, not a 0 → ~8-min cliff" — is CONFIRMED iff that
//!     timing is in the same order as the existing from-source skia build (i.e.
//!     the delta over the current `cargo build -p openapp-paint --features skia`
//!     baseline is the incremental Ganesh-codegen cost, not a fresh full skia
//!     build appearing from nothing). This seam asserts the PREMISE (lean key ⇒
//!     no prebuilt ⇒ already from source); only the live run measures the DELTA.
//!     Planning witnesses do NOT enable the metal feature (doctrine + D7), so the
//!     measurement is deliberately deferred to the card's execution-time gate.
//!
//! ============================================================================
//! GAP / SEQUENCING (re-derived against `f69f518bc`)
//! ============================================================================
//!
//! Today: the workspace skia-safe pin is the lean `["textlayout", "binary-cache"]`
//! with `default-features = false` (`Cargo.toml:151`); `gpu-metal = []` is the
//! Phase-0 stub (`crates/openapp-paint/Cargo.toml:149`); there is NO `metal`
//! (metal-rs) dep and NO `name = "metal"` in `Cargo.lock`. E8 is **Wave 1** (the
//! plumbing prerequisite for E1's `MetalSkiaPainter`). This seam is GREEN now and
//! GREEN after E8 — it is the standing D7 anti-rot contract, independent of the
//! WIRING (which the sibling source-presence witness owns and which is RED until
//! E8 lands).
//!
//! ============================================================================
//! DO NOT delete this file. DO NOT `#[ignore]` it. DO NOT weaken its assertions.
//! It is a GREEN coverage / documentation seam, NOT a CI failure. If the lean
//! skia key changes (so a prebuilt would now match), or the recorded D7 finding
//! is erased / drifts from the manifest, this seam goes RED on purpose — that is
//! the anti-rot point. Keeping it GREEN is done only by keeping the lean key + the
//! recorded finding in sync.
//! Registry: `docs/build/phase7-MetalGPU/INDEX.md`.
//! ============================================================================

#![forbid(unsafe_code)]

use std::fs;

/// The empirically-confirmed **D7 build-cost finding** (ENTRIES.md §D7), recorded
/// as a committed constant so it cannot silently rot. This is the "doc constant /
/// committed note" the seam pins: it states (1) the lean skia-safe key the
/// workspace requests, (2) that this key matches NO published rust-skia prebuilt
/// binary, (3) that skia therefore ALREADY builds from source today, and (4) that
/// enabling Metal adds only the Ganesh backend to that already-from-source build —
/// i.e. an incremental cost, not a 0 → ~8-min cold-compile cliff. The actual
/// wall-clock confirmation is the E8 card's live-Mac execution gate (see the
/// module banner); this constant pins the FINDING the gate measures against.
const D7_FINDING: &str = "\
D7 build-cost finding (phase7 E8, ENTRIES.md §D7), CONFIRMED during investigation:

  The OpenApp workspace requests skia-safe with the LEAN feature key
  `default-features = false, features = [\"textlayout\", \"binary-cache\", \"embed-icudtl\"]`
  (Cargo.toml:151). `textlayout` is the ONLY skia C++ feature requested;
  `binary-cache` is the cargo download-if-available mechanism, NOT a skia C++
  feature. `embed-icudtl` packages the Unicode data on the Rust side; it does
  not add a C++ backend/codec or change the native archive feature key.

  This lean key matches NO published rust-skia prebuilt binary: the published
  `skia-binaries` release assets are keyed to rust-skia's full DEFAULT feature
  combination (gl + textlayout + svg + webp + …), which this pin deliberately
  does NOT request (`default-features = false`). With no matching prebuilt, the
  `binary-cache` download finds nothing and skia ALREADY builds from source
  today — before any Metal work.

  Consequence for E8: enabling `skia-safe/metal` adds ONLY the Ganesh + Metal
  backend codegen to an ALREADY-from-source build. It is an incremental cost on
  top of the existing from-source build, NOT a 0 -> ~8-min cold-compile cliff
  (there is no prebuilt-to-source transition for the cliff to come from). The
  §\"Principle 8\" <2-min cold-compile concern is a pre-existing condition E8
  inherits from the lean key, not one E8 introduces.

  Wall-clock confirmation: E8 card live-Mac execution gate — a one-time cold
  `time cargo build -p openapp-paint --features gpu-metal`, timing captured
  directly (never via a pipe; phase5.0-a11y live-probe precedent).";

/// The exact skia C++ features the lean key may request. `textlayout` is the only
/// skia C++ feature; the finding's premise rests on the ABSENCE of every
/// heavyweight backend/codec that the published prebuilts bundle.
const ALLOWED_SKIA_CPP_FEATURES: &[&str] = &["textlayout"];

/// `binary-cache` is the cargo *download-if-available* mechanism (it pulls a
/// prebuilt IFF one matches the requested skia C++ feature key) — NOT a skia C++
/// feature. It is allowed in the key but does NOT count toward the skia C++
/// feature set, and its presence is exactly why the finding is non-trivial: even
/// WITH `binary-cache` on, the lean key matches no prebuilt so the cache is a
/// no-op and skia builds from source.
const CARGO_CACHE_MECHANISM: &str = "binary-cache";

/// Rust-side ICU data packaging. This embeds the same archive's `icudtl.dat`
/// in the executable; it does not enable a Skia C++ backend or codec and does
/// not change the published native archive key (build-06 native regression).
const RUST_DATA_PACKAGING: &str = "embed-icudtl";

/// Heavyweight skia C++ backends/codecs that the published rust-skia prebuilts
/// bundle (the full DEFAULT combination). If ANY of these appears in the workspace
/// key, a prebuilt could match (or the from-source build would no longer be
/// "lean") and the D7 finding's premise breaks — so their ABSENCE is asserted.
const FORBIDDEN_HEAVYWEIGHT_SKIA_FEATURES: &[&str] = &[
    "gl",
    "vulkan",
    "metal",
    "d3d",
    "egl",
    "x11",
    "wayland",
    "webp",
    "webp-encode",
    "webp-decode",
    "pdf",
    "svg",
];

/// Read a path relative to `CARGO_MANIFEST_DIR` (= `crates/openapp-paint`),
/// returning the empty string if it does not exist — mapped to `""` (NOT
/// `.expect()`-ed) so an absent file fails at the genuine presence claim rather
/// than a wrong-reason file-not-found panic. Mirrors the sibling E8 source-presence
/// witness's `read_rel`.
fn read_rel(rel: &str) -> String {
    let mut path = String::from(env!("CARGO_MANIFEST_DIR"));
    path.push('/');
    path.push_str(rel);
    fs::read_to_string(&path).unwrap_or_default()
}

/// Strip TOML line comments (`# …` to end-of-line) so a comment containing the
/// word "metal"/"gl"/etc. (the manifest is heavily commented) can NOT false-green
/// or false-red a substring match. Mirrors the AP#15 comment-strip idiom of the
/// sibling E8 source-presence witness, adapted to TOML's `#` syntax. A `#` inside
/// a quoted string is not present in the spans this guard inspects.
fn strip_toml_comments(src: &str) -> String {
    src.lines()
        .map(|line| match line.find('#') {
            Some(pos) => &line[..pos],
            None => line,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Comment-stripped text of the WORKSPACE-ROOT `Cargo.toml`
/// (`$CARGO_MANIFEST_DIR/../../Cargo.toml`) — where `[workspace.dependencies]`
/// declares the canonical `skia-safe` pin (the SSOT for the feature key; per-crate
/// `skia-safe = { workspace = true, optional = true }` only inherits it).
fn workspace_manifest() -> String {
    strip_toml_comments(&read_rel("../../Cargo.toml"))
}

/// Isolate the single-line `skia-safe = { … }` workspace-dependency pin's brace
/// body (normalized whitespace). Returns `None` if absent. The pin is single-line
/// in this manifest (`Cargo.toml:151`); a line-oriented extractor is exact and
/// tolerant of a maker reformatting the inline table on the same logical line.
fn skia_safe_pin_body(manifest: &str) -> Option<String> {
    for line in manifest.lines() {
        let trimmed = line.trim_start();
        let Some(rest) = trimmed.strip_prefix("skia-safe") else {
            continue;
        };
        let rest = rest.trim_start();
        let Some(after_eq) = rest.strip_prefix('=') else {
            continue;
        };
        let after_eq = after_eq.trim_start();
        let Some(open) = after_eq.strip_prefix('{') else {
            continue;
        };
        let close = open.find('}').unwrap_or(open.len());
        let body = &open[..close];
        return Some(body.split_whitespace().collect::<Vec<_>>().join(" "));
    }
    None
}

/// Extract the requested feature list (the `features = [ … ]` array entries) from
/// the `skia-safe` pin body, as a `Vec<String>` of bare feature names (quotes +
/// whitespace stripped). Returns an empty vec if no `features = [...]` is present.
fn skia_safe_features(pin_body: &str) -> Vec<String> {
    let Some(feat_start) = pin_body.find("features") else {
        return Vec::new();
    };
    let after = &pin_body[feat_start..];
    let Some(open) = after.find('[') else {
        return Vec::new();
    };
    let after_open = &after[open + 1..];
    let close = after_open.find(']').unwrap_or(after_open.len());
    let inner = &after_open[..close];
    inner
        .split(',')
        .map(|tok| tok.trim().trim_matches('"').trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

// ===========================================================================
// (a) THE LEAN SKIA-SAFE FEATURE KEY — exactly the skia C++ feature set that
//     matches no published prebuilt. textlayout-only; binary-cache is the cargo
//     mechanism (not a skia feature); none of the heavyweight backends/codecs.
// ===========================================================================

/// **GREEN seam (D6 kind-3).** Reads the REAL workspace-root `Cargo.toml`
/// `skia-safe` pin and asserts the requested skia C++ feature set is exactly the
/// lean `{textlayout}` (plus the `binary-cache` cargo mechanism), with NONE of the
/// heavyweight backends/codecs the published prebuilts bundle. This is the
/// load-bearing PREMISE of the D7 finding: a lean key ⇒ no matching prebuilt ⇒
/// already from source.
///
/// Mutation that flips it RED: adding any heavyweight skia C++ feature (`gl`,
/// `metal`, `d3d`, `webp`, …) to the BASE `skia-safe` pin — exactly the edit that
/// would silently change whether a prebuilt matches (the anti-rot target).
#[test]
fn skia_safe_feature_key_is_lean_textlayout_only() {
    let manifest = workspace_manifest();
    let body = skia_safe_pin_body(&manifest).unwrap_or_else(|| {
        panic!(
            "phase7 E8 (ENTRIES.md §D7): the workspace-root `Cargo.toml` must declare a \
             `[workspace.dependencies]` `skia-safe = {{ … }}` pin — none found (re-derive the \
             citation; it was at Cargo.toml:151). This is the SSOT for the skia feature key the \
             D7 build-cost finding rests on."
        )
    });
    let features = skia_safe_features(&body);
    assert!(
        !features.is_empty(),
        "phase7 E8 (ENTRIES.md §D7): could not extract a `features = [...]` list from the \
         `skia-safe` pin (observed pin body: `{{{body}}}`). The lean key the D7 finding rests on \
         must be readable."
    );

    // `textlayout` (the one allowed skia C++ feature) must be present — it is the
    // ONLY skia C++ feature the framework needs (the lean key).
    for must in ALLOWED_SKIA_CPP_FEATURES {
        assert!(
            features.iter().any(|f| f == must),
            "phase7 E8 (ENTRIES.md §D7): the `skia-safe` key must request `{must}` (the one skia \
             C++ feature OpenApp needs). Observed features: {features:?}. If this changed, the \
             lean-key premise of the D7 finding changed — revisit the finding."
        );
    }

    // The cargo download mechanism must still be present (its presence is what
    // makes the finding non-trivial: even WITH binary-cache on, the lean key
    // matches no prebuilt, so skia builds from source).
    assert!(
        features.iter().any(|f| f == CARGO_CACHE_MECHANISM),
        "phase7 E8 (ENTRIES.md §D7): the `skia-safe` key must keep `{CARGO_CACHE_MECHANISM}` — the \
         cargo download-if-available mechanism. Its presence is exactly why the finding is \
         non-trivial: even with the cache ON, the lean key matches no published prebuilt, so skia \
         builds from source. Observed features: {features:?}."
    );

    // NONE of the heavyweight skia C++ backends/codecs (a prebuilt could match, or
    // the build would no longer be lean — either way the D7 premise breaks).
    for forbidden in FORBIDDEN_HEAVYWEIGHT_SKIA_FEATURES {
        assert!(
            !features.iter().any(|f| f == forbidden),
            "phase7 E8 (ENTRIES.md §D7): the BASE `skia-safe` pin must NOT request the heavyweight \
             skia C++ feature `{forbidden}` — it would change whether a published prebuilt matches \
             (breaking the 'lean key ⇒ no prebuilt ⇒ from source' premise of the D7 finding) and, \
             for `metal`, force EVERY build (incl. the no-Metal softbuffer fallback, D4) to compile \
             the Metal backend. The Metal feature is forwarded by the `gpu-metal` FEATURE \
             (`skia-safe?/metal`) — NOT added to the base pin. Observed features: {features:?}."
        );
    }

    // The lean skia C++ feature set is EXACTLY {textlayout} — assert no UNKNOWN
    // skia feature crept in (beyond the allowed skia features + the cargo cache
    // mechanism). This is the strict "exactly textlayout-only" claim: any extra
    // entry must be deliberately classified, not silently admitted.
    let mut unexpected: Vec<&String> = Vec::new();
    for f in &features {
        let is_allowed_skia = ALLOWED_SKIA_CPP_FEATURES.contains(&f.as_str());
        let is_cache = f == CARGO_CACHE_MECHANISM;
        let is_data_packaging = f == RUST_DATA_PACKAGING;
        if !is_allowed_skia && !is_cache && !is_data_packaging {
            unexpected.push(f);
        }
    }
    assert!(
        unexpected.is_empty(),
        "phase7 E8 (ENTRIES.md §D7): the `skia-safe` key gained UNEXPECTED feature(s) {unexpected:?} \
         beyond the lean skia C++ set {ALLOWED_SKIA_CPP_FEATURES:?} + the `{CARGO_CACHE_MECHANISM}` \
         cargo mechanism. Any new skia feature can change whether a published prebuilt matches — \
         classify it (and revisit the D7 build-cost finding) rather than silently admitting it. \
         Observed features: {features:?}."
    );
}

/// **GREEN seam (D6 kind-3).** The `skia-safe` pin must carry `default-features =
/// false`. Without it, cargo would request rust-skia's FULL default feature set —
/// which a published prebuilt DOES match — and the "already builds from source"
/// premise of the D7 finding would be FALSE. This guards the finding's premise
/// rather than assuming it.
#[test]
fn skia_safe_pin_disables_default_features() {
    let manifest = workspace_manifest();
    let body = skia_safe_pin_body(&manifest).unwrap_or_default();
    let disables_defaults =
        body.contains("default-features = false") || body.contains("default-features=false");
    assert!(
        disables_defaults,
        "phase7 E8 (ENTRIES.md §D7): the `skia-safe` workspace pin must set \
         `default-features = false`. WITH defaults on, cargo requests rust-skia's full default \
         feature combination — which a published prebuilt binary matches — so skia would NOT build \
         from source, falsifying the D7 finding's premise. Observed pin body: `{{{body}}}`."
    );
}

// ===========================================================================
// (b) THE FINDING, RECORDED — a committed constant that names BOTH load-bearing
//     facts (no prebuilt / from source) + the incremental framing, and stays in
//     sync with the manifest key.
// ===========================================================================

/// **GREEN seam (D6 kind-3).** The committed `D7_FINDING` note must record BOTH
/// load-bearing facts — that the lean key matches no published prebuilt AND that
/// skia already builds from source — plus the incremental ("only … ganesh", "not …
/// cliff") framing that distinguishes the real (incremental) cost from the feared
/// 0 → 8-min cliff. This pins the finding so it cannot be silently erased or
/// hollowed out.
///
/// Mutation that flips it RED: deleting/garbling the finding (dropping "from
/// source", "prebuilt", or the incremental framing).
#[test]
fn d7_finding_records_no_prebuilt_from_source() {
    let finding = D7_FINDING.to_ascii_lowercase();

    // Fact 1: matches no published prebuilt.
    assert!(
        finding.contains("prebuilt"),
        "phase7 E8 (ENTRIES.md §D7): the recorded D7 finding must state the lean key matches NO \
         published rust-skia PREBUILT binary — the word is absent. Do not hollow out the finding."
    );
    assert!(
        finding.contains("no published prebuilt")
            || finding.contains("matches no")
            || finding.contains("no matching prebuilt"),
        "phase7 E8 (ENTRIES.md §D7): the recorded D7 finding must state the lean key matches NO \
         published prebuilt (e.g. 'matches no published prebuilt'). The negation is the \
         load-bearing premise — it cannot be softened away."
    );

    // Fact 2: skia already builds from source.
    assert!(
        finding.contains("from source"),
        "phase7 E8 (ENTRIES.md §D7): the recorded D7 finding must state skia ALREADY builds FROM \
         SOURCE today — the phrase is absent. This is the second load-bearing fact."
    );

    // The incremental framing: metal adds ONLY ganesh; it is NOT a 0->8-min cliff.
    assert!(
        finding.contains("ganesh"),
        "phase7 E8 (ENTRIES.md §D7): the recorded D7 finding must state Metal adds only the \
         Ganesh backend codegen — 'ganesh' is absent."
    );
    assert!(
        finding.contains("not") && finding.contains("cliff"),
        "phase7 E8 (ENTRIES.md §D7): the recorded D7 finding must frame the cost as INCREMENTAL — \
         'not a 0 -> ~8-min cold-compile cliff'. The 'not … cliff' framing distinguishes the real \
         incremental cost from the feared cliff; it cannot be dropped."
    );
}

/// **GREEN seam (D6 kind-3) — the anti-rot consistency tie.** The recorded
/// `D7_FINDING` must quote the SAME lean skia C++ feature(s) that the REAL root
/// `Cargo.toml` `skia-safe` pin requests. If a maker changes the manifest key but
/// forgets to revisit the finding (or vice versa), the two drift apart and THIS
/// assertion catches it — pinning the finding to the manifest so it cannot
/// silently rot (the entire point of the seam).
///
/// Mutation that flips it RED: changing the skia key in `Cargo.toml` without
/// updating the finding's quoted key (or editing the finding's quoted key away
/// from the manifest).
#[test]
fn d7_finding_quotes_the_committed_skia_key() {
    let manifest = workspace_manifest();
    let body = skia_safe_pin_body(&manifest).unwrap_or_default();
    let features = skia_safe_features(&body);
    let finding = D7_FINDING.to_ascii_lowercase();

    // Every skia C++ feature the manifest requests (the lean set) must be named in
    // the finding's recorded key — so the finding describes the ACTUAL key.
    for skia_feat in &features {
        // The cargo cache mechanism is named separately in the finding; both the
        // skia feature(s) and the cache mechanism are required to appear.
        assert!(
            finding.contains(&skia_feat.to_ascii_lowercase()),
            "phase7 E8 (ENTRIES.md §D7): the recorded D7 finding must quote the committed \
             `skia-safe` feature `{skia_feat}` (the manifest requests it, but the finding does not \
             name it). The finding and the manifest key must not drift apart — update the finding \
             when the key changes. Manifest features: {features:?}."
        );
    }

    // And the finding must quote the canonical lean array form so a reader sees the
    // exact key the build-cost verdict is about.
    assert!(
        finding.contains("textlayout") && finding.contains("binary-cache"),
        "phase7 E8 (ENTRIES.md §D7): the recorded D7 finding must quote the canonical lean key \
         (`textlayout` + `binary-cache`) so the build-cost verdict is unambiguously tied to it. \
         Manifest features: {features:?}."
    );
}
