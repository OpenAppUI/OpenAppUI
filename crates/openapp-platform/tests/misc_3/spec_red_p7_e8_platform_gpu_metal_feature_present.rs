//! INTENTIONAL RED (greenfield, manifest/source-presence) — Phase 7 Metal GPU
//! Backend, entry **E8**'s PLATFORM-LAYER feature reach (the openapp-platform
//! half of the `gpu-metal` Cargo plumbing).
//!
//! **EXPECTED TO FAIL until phase7 card E8 adds a `gpu-metal` feature to
//! `crates/openapp-platform/Cargo.toml`'s `[features]` table that forwards
//! `openapp-paint/wgpu-compositor`, so the platform layer (E2's per-window Metal
//! backend) can REACH the Metal feature its window/present code is gated behind.**
//!
//! # Gap (file:line — re-derived on the current tree @ f69f518bc)
//!
//! Phase 7 (ENTRIES.md §E8, user-ruled D2/D3/D7; serves §E2/§E3) makes Metal the
//! DEFAULT macOS rendering backend. The per-window present backend lives in
//! openapp-platform (`crates/openapp-platform/src/app.rs` — the `surface:
//! softbuffer::Surface<...>` / `sb_context` fields + `redraw()` acquire/present),
//! and E2 introduces a Metal window backend (`CAMetalLayer` attached to the
//! window's `NSView`). For that Metal code to be conditionally compiled, this
//! crate must expose a `gpu-metal` feature that forwards the paint crate's
//! `gpu-metal` feature. It does NOT today:
//!   - `crates/openapp-platform/Cargo.toml` `[features]` (begins at Cargo.toml:234)
//!     declares ONLY `hot-reload`, `file-watch`, `__test-mock-os`, and
//!     `__test-support`. There is NO `gpu-metal` key at all (`grep -c gpu-metal
//!     crates/openapp-platform/Cargo.toml` = 0).
//!   - The paint crate's own `gpu-metal` is still the empty Phase-0 stub
//!     (`crates/openapp-paint/Cargo.toml:149` `gpu-metal = []`), and the umbrella
//!     crate forwards `openapp-paint/wgpu-compositor` directly
//!     (`crates/openapp/Cargo.toml:37`) — SKIPPING the platform layer entirely. So
//!     even once E8 wires the paint crate (the sibling
//!     `crates/openapp-paint/tests/p7/p7_e8_gpu_metal_feature_dep_wiring_source_presence.rs`
//!     witness), the platform layer still has no feature handle to gate its Metal
//!     window backend on — this witness pins THAT gap.
//!
//! # Why this is RED (not a band-aid-able compile/setup error)
//!
//! MANIFEST-PRESENCE guard — the AP#15 source-presence idiom applied to the Cargo
//! manifest text (the spec'd wiring IS the manifest text, so the manifest text is
//! the production path this witness pins). It reads the REAL
//! `crates/openapp-platform/Cargo.toml` via `CARGO_MANIFEST_DIR`, STRIPS `#` TOML
//! line comments first (so a future explanatory comment mentioning "gpu-metal" or
//! "metal" can NOT false-green a substring match — the AP#15 comment-strip),
//! isolates the `[features]` SECTION (so a `gpu-metal` mention anywhere else in the
//! manifest cannot satisfy it), then within that section:
//!   (a) asserts a `gpu-metal = [ ... ]` feature entry EXISTS;
//!   (b) asserts its body FORWARDS `openapp-paint/wgpu-compositor` (so enabling
//!       `--features gpu-metal` on this crate transitively turns on the paint
//!       crate's Metal backend — the contract E2/E3 depend on);
//!   (c) self-checks that `[features]` itself is present and that the four
//!       Phase-0/baseline features (`hot-reload`/`file-watch`/`__test-mock-os`/
//!       `__test-support`) are STILL present, so a "section vanished" misread fails
//!       loudly as a self-check rather than masquerading as the gpu-metal gap.
//!
//! This is strictly STRONGER than a `"gpu-metal"` string search: it pins the entry
//! to the `[features]` section AND pins the forward TARGET
//! (`openapp-paint/wgpu-compositor`). A maker cannot green it by adding a comment, by
//! adding an empty `gpu-metal = []` (that fails (b)), or by forwarding some other
//! crate's feature (that fails (b)). A missing manifest is mapped to `""` (NOT
//! `.expect()`-ed) so each failure lands at its genuine presence claim, never a
//! wrong-reason file-not-found panic.
//!
//! Per D6/D7, this PLANNING witness does NOT enable the `gpu-metal` (or the
//! skia-safe `metal`) Cargo feature — it asserts the ABSENCE of the platform-layer
//! wiring by reading the manifest text, so it builds + runs on the default feature
//! set today and does NOT force a from-source skia/ganesh build. The skia-safe
//! `metal` build-cost (prebuilt-vs-from-source, D7) is an EXECUTION-time finding
//! documented in card E8, NOT something this witness gates.
//!
//! # Production mechanism it greens on (AP#18 revert-replay)
//!
//! Card **E8** greens this by editing `crates/openapp-platform/Cargo.toml`'s
//! `[features]` table to add (currently absent):
//!     gpu-metal = ["openapp-paint/wgpu-compositor"]
//! (the platform layer already depends on `openapp-paint` with `features =
//! ["skia"]` at Cargo.toml:25, so the feature forward is additive). With this in
//! place E2's per-window Metal backend can be gated `#[cfg(feature = "gpu-metal")]`
//! and the umbrella crate can extend its forward to
//! `["openapp-paint/wgpu-compositor", "openapp-platform/gpu-metal"]`. Reverting the edit
//! (removing the `gpu-metal` line) re-REDs assertions (a)+(b) (AP#18
//! revert-replay).
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! Committed AP#15 acceptance witness on `main`; RED by design, flips GREEN ONLY
//! when card E8 lands the real manifest wiring (read
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are the point").
//!
//! # Registry
//!
//! `docs/build/phase7-MetalGPU/INDEX.md` (RED-test registry; entry E8 — the
//! platform-layer feature reach). Binding decisions:
//! `docs/build/phase7-MetalGPU/ENTRIES.md` §§D2/D3/D6/D7 + §§E2/E8. Companion
//! manifest witness (paint crate + workspace lock):
//! `crates/openapp-paint/tests/p7/p7_e8_gpu_metal_feature_dep_wiring_source_presence.rs`.

#![forbid(unsafe_code)]

use std::fs;

/// Read a path relative to `CARGO_MANIFEST_DIR` (= `crates/openapp-platform`),
/// returning the empty string if it does not exist (mapped to `""` rather than
/// `.expect()`-ed so an absent file fails at the genuine presence claim, not a
/// wrong-reason file-not-found panic).
fn read_rel(rel: &str) -> String {
    let mut path = String::from(env!("CARGO_MANIFEST_DIR"));
    path.push('/');
    path.push_str(rel);
    fs::read_to_string(&path).unwrap_or_default()
}

/// Strip TOML line comments (`# ...` to end-of-line) so a comment containing the
/// word "gpu-metal" / "metal" can NOT false-green a substring/section match.
/// Mirrors the AP#15 comment-strip idiom used by the sibling `.rs` source-presence
/// witnesses, adapted to TOML's `#` comment syntax. A `#` inside a quoted string is
/// rare in a Cargo manifest and not present in the spans this guard inspects; we
/// keep this deliberately simple and line-oriented.
fn strip_toml_comments(src: &str) -> String {
    src.lines()
        .map(|line| match line.find('#') {
            Some(pos) => &line[..pos],
            None => line,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Comment-stripped text of `crates/openapp-platform/Cargo.toml` (this crate's own
/// manifest). Empty only if the manifest vanished (would itself be a real defect,
/// caught by the `[features]` self-check below).
fn platform_manifest() -> String {
    strip_toml_comments(&read_rel("Cargo.toml"))
}

/// Slice the `[features]` SECTION body (from the `[features]` header to the next
/// top-level `[section]` header) out of a comment-stripped manifest, so a
/// `gpu-metal` mention anywhere ELSE in the manifest cannot satisfy the feature
/// assertions. Returns `None` if there is no `[features]` header at all.
fn features_section(manifest: &str) -> Option<String> {
    let header = "[features]";
    let start = manifest.find(header)?;
    let after = &manifest[start + header.len()..];
    // Next line whose trimmed start is `[` (the following section header).
    let len = after
        .match_indices('\n')
        .find_map(|(idx, _)| {
            let line_start = idx + 1;
            after[line_start..]
                .trim_start()
                .starts_with('[')
                .then_some(line_start)
        })
        .unwrap_or(after.len());
    Some(after[..len].to_string())
}

/// Extract the body of a single-line `<key> = [ ... ]` feature entry from a
/// comment-stripped section, normalizing internal whitespace. Returns `None` if the
/// key is absent. The planned `gpu-metal = ["openapp-paint/wgpu-compositor"]` entry is
/// single-line, so a line-oriented extractor is exact; it tolerates the
/// aligned-equals style this manifest uses (`gpu-metal = [...]`).
fn feature_body(section: &str, key: &str) -> Option<String> {
    for line in section.lines() {
        let trimmed = line.trim_start();
        let Some(rest) = trimmed.strip_prefix(key) else {
            continue;
        };
        let rest = rest.trim_start();
        let Some(after_eq) = rest.strip_prefix('=') else {
            continue;
        };
        let after_eq = after_eq.trim_start();
        let Some(open) = after_eq.strip_prefix('[') else {
            continue;
        };
        let close = open.find(']').unwrap_or(open.len());
        let body = &open[..close];
        return Some(body.split_whitespace().collect::<Vec<_>>().join(" "));
    }
    None
}

// ---------------------------------------------------------------------------
// SELF-CHECK: the `[features]` section exists and still carries its baseline
// feature keys. If this fails, the manifest is being misread (wrong path /
// section vanished) — distinct from the gpu-metal gap below. (Card w5-84
// removed the empty Phase-0 stubs `hot-reload` / `file-watch`, dead public
// surface; the self-check reads the keys the section still declares.)
// ---------------------------------------------------------------------------
#[test]
fn features_section_is_intact_self_check() {
    let manifest = platform_manifest();
    let section = features_section(&manifest).unwrap_or_else(|| {
        panic!(
            "self-check: `crates/openapp-platform/Cargo.toml` must have a `[features]` section — \
             not found (re-derive: it begins at Cargo.toml:234). The gpu-metal assertions below \
             would be meaningless against a missing/misread section."
        )
    });
    for expected in ["skia", "__test-mock-os", "__test-support"] {
        assert!(
            feature_body(&section, expected).is_some(),
            "self-check: baseline feature `{expected}` is absent from `[features]` in \
             `crates/openapp-platform/Cargo.toml` — the section is being misread (this is NOT the \
             gpu-metal gap; fix the read path)."
        );
    }
}

// ---------------------------------------------------------------------------
// SPEC-RED (a): the `[features]` table declares a `gpu-metal` feature entry
// (currently wholly ABSENT — only hot-reload/file-watch/__test-mock-os/__test-support
// exist at Cargo.toml:234+).
// ---------------------------------------------------------------------------
#[test]
fn platform_gpu_metal_feature_exists_per_e8() {
    let manifest = platform_manifest();
    let section = features_section(&manifest).unwrap_or_default();
    let body = feature_body(&section, "gpu-metal");
    assert!(
        body.is_some(),
        "phase7 E8 (ENTRIES.md §E8, D2/D3): `crates/openapp-platform/Cargo.toml` must declare a \
         `gpu-metal` feature in its `[features]` table so the platform layer's per-window Metal \
         backend (E2) can be conditionally compiled. The table currently declares ONLY \
         `hot-reload`, `file-watch`, `__test-mock-os`, `__test-support` (Cargo.toml:234+) — no \
         `gpu-metal` key at all (`grep -c gpu-metal crates/openapp-platform/Cargo.toml` = 0). \
         Add `gpu-metal = [\"openapp-paint/wgpu-compositor\"]`. Land card E8."
    );
}

// ---------------------------------------------------------------------------
// SPEC-RED (b): the platform `gpu-metal` feature FORWARDS `openapp-paint/wgpu-compositor`
// — so enabling it transitively turns on the paint crate's Metal backend. This is
// strictly stronger than a bare presence check: an empty `gpu-metal = []` (or a
// forward to the wrong crate) fails here.
// ---------------------------------------------------------------------------
#[test]
fn platform_gpu_metal_forwards_openapp_paint_per_e8() {
    let manifest = platform_manifest();
    let section = features_section(&manifest).unwrap_or_default();
    let body = feature_body(&section, "gpu-metal").unwrap_or_default();
    assert!(
        body.contains("openapp-paint/wgpu-compositor"),
        "phase7 E8 (ENTRIES.md §E8, D2/D3) requires the platform `gpu-metal` feature to FORWARD \
         `openapp-paint/wgpu-compositor` (e.g. `gpu-metal = [\"openapp-paint/wgpu-compositor\"]`) so enabling \
         `--features gpu-metal` on openapp-platform transitively builds the paint crate's Metal \
         backend (the `skia_safe::gpu::DirectContext` E1's `MetalSkiaPainter` wraps). The platform \
         crate already depends on `openapp-paint` (Cargo.toml:25), so the forward is additive. \
         Land card E8. (Observed `gpu-metal` body: `[{body}]`.)"
    );
}
