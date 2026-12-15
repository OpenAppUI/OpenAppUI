//! INTENTIONAL RED (greenfield, manifest source-presence) — Phase 7 Metal GPU
//! Backend, entry **E8** (`gpu-metal` feature → skia-safe `metal` + the `metal`
//! / metal-rs optional dependency, target-gated for macOS, per user-ruled
//! D3/D7).
//!
//! **EXPECTED TO FAIL until phase7 card E8 wires the `gpu-metal` Cargo feature
//! in `crates/openapp-paint/Cargo.toml` to skia-safe's `metal` feature AND adds
//! the `metal` (metal-rs, D3) OPTIONAL dependency under a
//! `[target.'cfg(target_os = "macos")'.dependencies]` table — so the
//! `MetalSkiaPainter` core (E1) has a Metal device/queue + GPU `DirectContext`
//! to build against.**
//!
//! # What this witness asserts (the band-aid-immune observable)
//!
//! It reads the REAL `crates/openapp-paint/Cargo.toml` as TEXT via
//! `env!("CARGO_MANIFEST_DIR")`, STRIPS `#` TOML comments first (so the existing
//! stub's `# ... metal-d3d ...` notice — and any future explanatory comment that
//! merely contains the word "metal" — can NOT false-green a substring match; the
//! AP#15 comment-strip), and asserts three genuine manifest-CONTENT facts:
//!
//!   (a) the `gpu-metal` feature value is **NOT `[]`** (no longer the empty
//!       Phase-0 stub);
//!   (b) the `gpu-metal` value contains the substring **`skia-safe/metal`** (so
//!       skia-safe is compiled WITH its Metal Ganesh backend — the source of the
//!       `skia_safe::gpu::DirectContext` the E1 painter wraps) AND the substring
//!       **`dep:metal`** (so the optional metal-rs dep is activated by the
//!       feature, mirroring `skia`'s `dep:skia-safe`);
//!   (c) a **`[target.'cfg(target_os = "macos")'.dependencies]`** table exists
//!       and declares a `metal` dependency (the metal-rs crate, D3) — proving the
//!       dep is target-gated to macOS, never on the default/non-macOS build.
//!
//! This pins manifest CONTENT, not a return value, trace, or `NextWake` proxy.
//! A maker cannot band-aid it: a bare comment is comment-stripped away; flipping
//! `gpu-metal = []` → `gpu-metal = ["metal"]` without the real macOS-gated dep
//! fails (b)+(c) (and Cargo's own validation, since `dep:metal`/`skia-safe/metal`
//! name a feature target that must exist); adding the dep without forwarding
//! skia-safe's `metal` feature fails (b). It does NOT enable the `gpu-metal`
//! feature (no `#[cfg(feature = "gpu-metal")]`), per D6/D7 — a planning witness
//! asserts the ABSENCE of the wiring; enabling `metal` would force a full
//! from-source Ganesh skia build (D7, §"Principle 8" <2-min cold-compile bar).
//!
//! # Gap (file:line — re-derived on the current tree @ f69f518bc)
//!
//!   - `crates/openapp-paint/Cargo.toml:149` declares `gpu-metal = []` — an empty
//!     Phase-0 STUB (its own `# IMPLEMENTED IN: P0.10+ ... metal-d3d enable in
//!     v0.2` comment admits the deferral). The established forwarding shape is one
//!     line up: `skia = ["dep:skia-safe", "dep:softbuffer", "dep:raw-window-handle"]`
//!     (`Cargo.toml:133`) — `gpu-metal` must mirror it.
//!   - `crates/openapp-paint/Cargo.toml` has NO
//!     `[target.'cfg(target_os = "macos")'.dependencies]` table and NO `metal`
//!     (metal-rs) dependency anywhere — the only Metal text in the manifest is the
//!     `gpu-metal = []` stub. (The macOS-target gating shape is established in the
//!     sibling `crates/openapp-platform/Cargo.toml`; this crate has none yet.)
//!   - The crate's `skia-safe` dep (`Cargo.toml:24`) inherits the workspace pin
//!     (`Cargo.toml:151` — `features = ["textlayout", "binary-cache"]`), which has
//!     NO `metal`; the `gpu-metal` forward is the only place it gets turned on.
//!
//! # Production mechanism it greens on (AP#18 revert-replay)
//!
//! Card **E8** greens this by editing `crates/openapp-paint/Cargo.toml`:
//!   - change line 149 from `gpu-metal = []` to
//!     `gpu-metal = ["skia", "skia-safe/metal", "dep:metal"]`;
//!   - add a `[target.'cfg(target_os = "macos")'.dependencies]` table declaring
//!     `metal = { workspace = true, optional = true }` (the metal-rs crate, D3,
//!     with the `metal = "0.32"` pin added to the root `[workspace.dependencies]`).
//! Reverting either edit re-REDs the corresponding assertion below (AP#18
//! revert-replay): restore `gpu-metal = []` → (a)+(b) RED; drop the macOS-target
//! `metal` dep table → (c) RED.
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! Committed AP#15 acceptance witness on `main`; RED by design, flips GREEN ONLY
//! when card E8 lands the real manifest wiring (read
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are the point").
//!
//! # Registry
//!
//! `docs/build/phase7-MetalGPU/INDEX.md` (RED-test registry; entry/card E8).
//! Binding decisions: `docs/build/phase7-MetalGPU/ENTRIES.md` §§D3/D6/D7 + §E8.

#![forbid(unsafe_code)]

use std::fs;

/// Read this crate's own `Cargo.toml` (via `CARGO_MANIFEST_DIR` =
/// `crates/openapp-paint`), returning the empty string if it somehow does not
/// exist — mapped to `""` rather than `.expect()`-ed so an absent file fails at
/// the genuine presence claim, never a wrong-reason file-not-found panic.
fn paint_manifest_raw() -> String {
    let mut path = String::from(env!("CARGO_MANIFEST_DIR"));
    path.push_str("/Cargo.toml");
    fs::read_to_string(&path).unwrap_or_default()
}

/// Strip TOML line comments (`# ...` to end-of-line) so a comment containing the
/// word "metal" (the existing stub's `# ... metal-d3d ...` notice, or any future
/// explanatory comment) can NOT false-green a substring/section match. Mirrors
/// the AP#15 comment-strip idiom used by the sibling `.rs` source-presence
/// witnesses, adapted to TOML's `#` comment syntax. A `#` inside a quoted string
/// is rare in a Cargo manifest and absent from the spans this guard inspects, so
/// a deliberately simple line-oriented strip is exact here.
fn strip_toml_comments(src: &str) -> String {
    src.lines()
        .map(|line| match line.find('#') {
            Some(pos) => &line[..pos],
            None => line,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Comment-stripped text of `crates/openapp-paint/Cargo.toml`.
fn paint_manifest() -> String {
    strip_toml_comments(&paint_manifest_raw())
}

/// Extract the body of a single-line `<name> = [ ... ]` feature/array entry from
/// a comment-stripped manifest, normalizing internal whitespace. Returns `None`
/// if the key is absent. The Phase-7 `gpu-metal` entry is single-line both as the
/// `gpu-metal = []` stub and in the planned
/// `gpu-metal = ["skia", "skia-safe/metal", "dep:metal"]` form, so a
/// line-oriented extractor is exact; it tolerates the aligned-`=` style this
/// manifest uses (`gpu-metal   = [...]`).
fn array_value_body(manifest: &str, key: &str) -> Option<String> {
    for line in manifest.lines() {
        let trimmed = line.trim_start();
        // Skip (do NOT short-circuit-`?`-return) a non-matching line — otherwise
        // an earlier feature line would abort the scan before reaching the key.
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
        // Take up to the closing `]` on this line (single-line array form).
        let close = open.find(']').unwrap_or(open.len());
        let body = &open[..close];
        return Some(body.split_whitespace().collect::<Vec<_>>().join(" "));
    }
    None
}

// ---------------------------------------------------------------------------
// SPEC-RED (a): the `gpu-metal` feature value is NOT `[]` (no longer the empty
// Phase-0 stub at `crates/openapp-paint/Cargo.toml:149`).
// ---------------------------------------------------------------------------
#[test]
fn gpu_metal_feature_value_is_not_empty_per_e8() {
    let manifest = paint_manifest();
    let body = array_value_body(&manifest, "gpu-metal").unwrap_or_else(|| {
        panic!(
            "phase7 E8 (ENTRIES.md §E8): `crates/openapp-paint/Cargo.toml` must declare a \
             `gpu-metal = [...]` feature entry — none found (re-derive the citation; it was the \
             empty stub `gpu-metal = []` at Cargo.toml:149)."
        )
    });
    assert!(
        !body.trim().is_empty(),
        "phase7 E8 (ENTRIES.md §E8, D3/D7) requires the `gpu-metal` Cargo feature value to be \
         NON-empty (it must FORWARD to skia-safe's Metal backend + activate the metal-rs dep) — \
         but it is the empty Phase-0 stub `gpu-metal = []` at \
         `crates/openapp-paint/Cargo.toml:149`. Change line 149 to \
         `gpu-metal = [\"skia\", \"skia-safe/metal\", \"dep:metal\"]` (mirroring the `skia` \
         feature one line up at Cargo.toml:133). Land card E8. (Observed value: `[{body}]`.)"
    );
}
