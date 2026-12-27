//! ╔══════════════════════════════════════════════════════════════════════╗
//! ║  INTENTIONAL RED — EXPECTED TO FAIL until phase7 card E3 (the         ║
//! ║  `Backend` enum + `WindowConfig.backend` field/builder + default flip ║
//! ║  to `Backend::Auto`).                                                 ║
//! ╚══════════════════════════════════════════════════════════════════════╝
//!
//! Phase-7 Metal-GPU planning witness for ENTRIES.md **E3** — *Backend election
//! + GPU-init-failure fallback (+ the default flip + doc amendment)*. This file
//! pins the **public-surface half** of E3 (the D6-kind-1 source-presence +
//! D6-kind-2 default-value behavioral observable): the `Backend` enum's full
//! variant set, the `WindowConfig::backend` builder + field, and — the
//! load-bearing observable — that `WindowConfig::default().backend ==
//! Backend::Auto` (the D2 default-flip from softbuffer-by-default to
//! Auto/Metal-by-default on macOS).
//!
//! The election DECISION itself (`Auto -> Metal` on macOS, init-`None` ->
//! `Softbuffer` + `log::warn`) is pinned by the sibling E3 behavioral witnesses
//! `tests/p7_e3_backend_election_auto_to_metal.rs` and
//! `tests/p7_e3_metal_init_failure_falls_back_softbuffer.rs`. This file is the
//! NON-OVERLAPPING third E3 witness: it owns the **default-on flip** (D2) which
//! neither the election witnesses nor the E2 per-window-field witness assert.
//!
//! ## The observable this pins (band-aid-immune)
//!
//! When E3 lands, the following is the GREEN-state behavioral call this witness
//! exists to make true (it does NOT compile today — see the AP#15 note below):
//!
//! ```ignore
//! // The default-flip (D2) — the new default backend is Auto, which resolves to
//! // Metal on the macOS hot path. This is the WHOLE POINT of E3's default flip.
//! assert_eq!(
//!     openapp_platform::WindowConfig::default().backend,
//!     openapp_platform::Backend::Auto,
//! );
//! // The full enum + the per-window builder also compile:
//! let _cfg: openapp_platform::WindowConfig =
//!     openapp_platform::WindowConfig::default()
//!         .backend(openapp_platform::Backend::Metal);     // builder -> Self
//! let _v = [
//!     openapp_platform::Backend::Softbuffer,
//!     openapp_platform::Backend::Metal,
//!     openapp_platform::Backend::Vulkan,
//!     openapp_platform::Backend::Auto,
//! ];
//! ```
//!
//! `WindowConfig::default().backend == Backend::Auto` is the REAL, default-value
//! observable — not a return-value-as-proxy, not a trace proxy, not a `NextWake`
//! proxy. It is the precise public-surface contract D2 mandates: a Mac user who
//! writes `WindowConfig::default()` (the canonical zero-config window) MUST get
//! the GPU path by default. A maker who adds a `backend` field defaulting to
//! `Backend::Softbuffer` would satisfy the E2 field/builder-PRESENCE witness yet
//! FAIL this default-value contract — that is exactly the band-aid this witness
//! exists to forbid.
//!
//! ## Why this is RED today (the gap re-derived on f69f518bc)
//!
//! There is **no `Backend` type and no `WindowConfig.backend` field/builder
//! anywhere in the code** — only documented doc-fiction:
//!   - `docs/ARCHITECTURE.md:2775-2782` documents `#[non_exhaustive] pub enum
//!     Backend { Softbuffer, Metal, Vulkan, Auto }` — prose only.
//!   - `docs/ARCHITECTURE.md:2770` writes `WindowConfig::default().backend(
//!     Backend::Vulkan)` in a doc-comment — i.e. the `.backend(..)` builder is
//!     doc-fiction too.
//!   - `crates/openapp-platform/src/window.rs:188` `pub struct WindowConfig`
//!     has `title/size/position/min_size/resizable/decorations/transparent/
//!     always_on_top/chrome/kind` — NO `backend` field.
//!   - `impl WindowConfig` (window.rs:231) has the `title/size/.../chrome/kind`
//!     builders — NO `backend(..)` builder.
//!   - `impl Default for WindowConfig` (window.rs:338-356) sets every field —
//!     NO `backend:` line (there is no field to set).
//!   - `crate::lib` (lib.rs:105) re-exports `WindowChrome, WindowConfig,
//!     WindowHandle, WindowId, WindowKind, ...` — NO `Backend`.
//!     (`grep -rn "enum Backend" crates/**/src` = ZERO hits;
//!     `grep -n "backend" window.rs` finds only prose like "on most backends".)
//!
//! Because the spec'd `Backend` enum + `WindowConfig.backend` field/builder are
//! genuinely ABSENT, the ```ignore``` behavioral block above cannot itself be a
//! runnable RED test — a missing type / field / method is a **build error, not a
//! runtime failure** (the house rule, stated verbatim at
//! `tests/spec_red_scale_factor_plumbing.rs:128-130`: *"A direct behavioral call
//! cannot be a RED test (a missing method is a build error, not a failure), so
//! this is source-structural"*). Per the repo's AP#15 source-presence idiom
//! (`tests/spec_red_*.rs` family) this witness therefore asserts the contract
//! **structurally**: it reads the production source at runtime (`std::fs`, so a
//! moved file fails loudly), strips comment lines (so the contract cannot be
//! band-aided into a comment), and requires the real declarations — including the
//! `impl Default` body setting `backend: Backend::Auto`, the structural stand-in
//! for the `WindowConfig::default().backend == Backend::Auto` behavioral call.
//! Pin that live call as a real unit test inside the production module when E3
//! wires the field.
//!
//! ## Distinct from the sibling E2 / E3 witnesses (no overlap, no redundancy)
//!
//!   * `p7_e2_per_window_backend_field_source_presence.rs` pins that the enum +
//!     field + builder + `OwnedWindow`/`redraw` dispatch EXIST (presence), and
//!     pins THREE variants (Metal/Softbuffer/Auto). It does NOT assert the
//!     `Vulkan` variant, and it does NOT assert the DEFAULT VALUE.
//!   * `p7_e3_backend_election_auto_to_metal.rs` pins the `resolve_backend`
//!     election fn + the `Auto -> Metal`-on-macOS decision.
//!   * `p7_e3_metal_init_failure_falls_back_softbuffer.rs` pins the init-`None`
//!     -> `Softbuffer` + `log::warn` fallback decision.
//!   * THIS file owns: the **complete 4-variant set** (incl. `Vulkan`, ARCH:2779)
//!     AND the **`WindowConfig::default().backend == Backend::Auto` default-flip**
//!     — D2's public-surface consequence that none of the others assert.
//!
//! ## Greenability trace (the wiring that flips this GREEN — E3 card)
//!
//! E3 adds, in `openapp-platform`:
//!   1. `#[non_exhaustive] pub enum Backend { Softbuffer, Metal, Vulkan, Auto }`
//!      (verbatim per D2 / ARCH §7.7:2775-2782) — a new `src/backend.rs` module
//!      re-exported from `src/lib.rs` (D1: election is a platform/window-creation
//!      concern, NOT openapp-paint; the painter-type swap is E1/E2's job).
//!   2. `pub backend: Backend` field on `pub struct WindowConfig` (window.rs:188)
//!      + a `pub fn backend(mut self, b: Backend) -> Self` builder in
//!      `impl WindowConfig` (window.rs:231), the positional twin of
//!      `kind(WindowKind) -> Self`.
//!   3. `impl Default for WindowConfig` (window.rs:338) gains `backend:
//!      Backend::Auto,` — THE default flip (D2): the new default is `Auto`,
//!      which resolves to Metal on macOS via E3's `resolve_backend`.
//!   4. The D2 §7.7 (opt-in -> default-on) / §3.1 (ship criteria) / §6 (risk
//!      matrix) doc amendments land in the SAME commit (anti-pattern #7).
//! Tracing it to the observable: the `impl Default` `backend: Backend::Auto`
//! line is read by `WindowConfig::default()`; the resulting config's `backend`
//! field flows into `create_window_with_id`, is handed to `resolve_backend`, and
//! drives the per-window present backend (E2) read in `redraw()`. This witness
//! pins the SOURCE of that flow — the default value — which is the public
//! contract every zero-config macOS window depends on.
//!
//! ## AP#18 revert-replay
//!
//! After E3 lands: deleting the `Backend` enum, dropping the `Vulkan` variant,
//! removing the `WindowConfig.backend` field or `backend(..)` builder, OR
//! rewriting the `impl Default` line to `backend: Backend::Softbuffer` (the exact
//! band-aid that keeps the softbuffer default D2 forbids) each turns this witness
//! RED again. The comment-strip guard means writing any of these only in a
//! doc-comment cannot green it. The companion live behavioral call (the
//! ```ignore``` block) re-REDs on the same revert.
//!
//! ## DO-NOT
//!
//! DO-NOT delete this file. DO-NOT add `#[ignore]`. DO-NOT comment it out,
//! weaken, or invert its assertions. It is an executable acceptance gate that is
//! SUPPOSED to be RED on `main` until phase7 card E3 lands the production wiring.
//! It flips GREEN only by landing that wiring — never by editing the test.
//!
//! ## Registry
//!
//! Phase-7 Metal-GPU RED-witness registry / INDEX:
//! `docs/build/phase7-MetalGPU/INDEX.md` (entry E3).
//!
//! Per house convention this file is dependency-free (std-only) and ungated so it
//! always runs. Note: planning witnesses do NOT enable the `metal` feature — they
//! assert the ABSENCE of Metal wiring.

use std::fs;
use std::path::{Path, PathBuf};

/// Resolve a path under this crate's `src/` directory.
fn src_path(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(rel)
}

/// Read a file under this crate's `src/` directory. Panics with a re-anchoring
/// hint if the file moved — that is itself a signal the witness must be re-aimed,
/// never deleted.
fn src_file(rel: &str) -> String {
    let path = src_path(rel);
    fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("src/{rel} must be readable at {}: {e}", path.display()))
}

/// Drop every line whose first non-whitespace token starts a line comment
/// (`//`, `///`, `//!`). Makes the structural assertions band-aid immune: writing
/// the spec'd code in a COMMENT cannot green these tests — only real code can.
/// (Mirrors `tests/spec_red_scale_factor_plumbing.rs`.)
fn strip_comment_lines(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse runs of whitespace to single spaces (after stripping comments) so a
/// multi-line / reformatted declaration still matches a single-line needle.
fn normalize(src: &str) -> String {
    strip_comment_lines(src)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Slice `src` from the first occurrence of `start_marker` up to (not including)
/// the next occurrence of `end_marker`; to end-of-input if the end marker never
/// appears. Panics with a re-anchoring hint if the start marker is gone.
fn slice_between<'a>(src: &'a str, file: &str, start_marker: &str, end_marker: &str) -> &'a str {
    let start = src.find(start_marker).unwrap_or_else(|| {
        panic!(
            "structural anchor {start_marker:?} not found in src/{file} — the \
             region this Phase 7 E3 source-presence witness pins was renamed or \
             moved. Re-anchor the witness to the new shape; do NOT delete it."
        )
    });
    let rest = &src[start..];
    match rest.find(end_marker) {
        Some(end) => &rest[..end],
        None => rest,
    }
}

/// The candidate homes for E3's `Backend` enum: a dedicated `src/backend.rs`
/// module (the planned home per D1), or inlined into `window.rs` / re-exported
/// via `lib.rs`. Concatenate whichever exist so the witness greens regardless of
/// which file E3 chooses, without weakening the contract. If E3 places the enum
/// elsewhere, ADD the file here — do NOT delete the witness.
fn backend_enum_source() -> String {
    let mut combined = String::new();
    for rel in ["backend.rs", "window.rs", "lib.rs"] {
        let path = src_path(rel);
        if path.exists() {
            combined.push('\n');
            combined.push_str(&src_file(rel));
        }
    }
    assert!(
        !combined.is_empty(),
        "none of src/{{backend.rs,window.rs,lib.rs}} exist under {} — the \
         openapp-platform source tree moved; re-anchor this E3 witness, do NOT \
         delete it.",
        src_path(".").display()
    );
    combined
}

// ─────────────────────────────────────────────────────────────────────────
// E3 (enum) — the `Backend` enum exists with the FULL spec'd variant set
//   (Softbuffer | Metal | Vulkan | Auto) — ARCH §7.7:2775-2782. This file is the
//   ONLY E3/E2 witness that pins the `Vulkan` variant.
// ─────────────────────────────────────────────────────────────────────────

/// RED until E3: the production `Backend` enum must exist and declare ALL FOUR
/// spec'd variants — `Softbuffer`, `Metal`, `Vulkan`, `Auto` — per
/// `docs/ARCHITECTURE.md:2775-2782`. Doc-fiction only today.
///
/// Band-aid-immune: the variant names are checked inside the comment-stripped
/// `Backend` enum BODY (not anywhere in the file), so a doc-comment mention or an
/// unrelated identifier elsewhere cannot satisfy it.
#[test]
fn backend_enum_declares_all_four_spec_variants() {
    let combined = backend_enum_source();
    let norm = normalize(&combined);
    assert!(
        norm.contains("enum Backend"),
        "CONTRACT (E3 / D2 / ARCH §7.7:2775): production code must declare \
         `#[non_exhaustive] pub enum Backend {{ Softbuffer, Metal, Vulkan, Auto }}` \
         in openapp-platform. It is doc-fiction only today \
         (docs/ARCHITECTURE.md:2775-2782); `grep -rn \"enum Backend\" \
         crates/**/src` = ZERO. RED until E3 lands the enum. DO-NOT \
         delete/ignore — green it by wiring."
    );

    // Pin the variants inside the enum BODY (comments stripped) so an identifier
    // that merely appears elsewhere in the file cannot green this.
    let body = strip_comment_lines(slice_between(
        &combined,
        "backend.rs/window.rs/lib.rs",
        "enum Backend",
        "\n}",
    ));
    for variant in ["Softbuffer", "Metal", "Vulkan", "Auto"] {
        assert!(
            body.contains(variant),
            "CONTRACT (E3 / ARCH §7.7:2778-2781): `pub enum Backend` must declare \
             the `{variant}` variant. All four (Softbuffer / Metal / Vulkan / \
             Auto) are spec'd; THIS witness is the one that pins `Vulkan` (the E2 \
             witness pins only 3). Found enum body: {body:?}. RED until E3 lands \
             the full variant set. (Comments stripped; only a real variant \
             satisfies it.)"
        );
    }
}

/// RED until E3: the `Backend` enum must be re-exported on the public crate
/// surface from `crate::lib` so a consumer can name `openapp_platform::Backend`
/// (sibling to the existing `WindowChrome / WindowConfig / WindowKind` re-export
/// at lib.rs:105). The ```ignore``` behavioral block's `openapp_platform::Backend`
/// paths depend on this re-export.
#[test]
fn backend_enum_is_public_on_the_crate_surface() {
    let lib_rs = strip_comment_lines(&src_file("lib.rs"));
    assert!(
        lib_rs.contains("Backend"),
        "CONTRACT (E3 / D2): `crate::lib` must re-export `Backend` on the public \
         surface (sibling to `WindowChrome, WindowConfig, WindowHandle, WindowId, \
         WindowKind` at lib.rs:105) so a consumer can write \
         `openapp_platform::Backend`. Today lib.rs never mentions `Backend` (the \
         only hit is the unrelated `SystemThemeBackend` doc string at lib.rs:72). \
         RED until E3. (Comments stripped; only a real re-export satisfies it.)"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// E3 (config builder + field) — WindowConfig gains `pub backend: Backend` and a
//   `backend(Backend) -> Self` builder. ARCH:2770 writes `.backend(Backend::..)`.
// ─────────────────────────────────────────────────────────────────────────

/// RED until E3: `pub struct WindowConfig` (window.rs:188) must carry a
/// `pub backend: Backend` field — the per-window half of the abstraction the
/// `backend(..)` builder mutates. The struct has `chrome`/`kind` but no `backend`
/// today.
#[test]
fn window_config_has_pub_backend_field() {
    let window_rs = src_file("window.rs");
    let block = strip_comment_lines(slice_between(
        &window_rs,
        "window.rs",
        "pub struct WindowConfig {",
        // The struct body ends before the `impl WindowConfig` block.
        "impl WindowConfig {",
    ));
    assert!(
        block.contains("backend:"),
        "CONTRACT (E3): `pub struct WindowConfig` must carry a `pub backend: \
         Backend` field so a created window records which render backend (Metal / \
         Softbuffer / Auto) to use. Today the struct has `chrome`/`kind` but no \
         `backend` field (window.rs:188-229). RED until E3. (Comment lines are \
         stripped; only a real field satisfies it.)"
    );
}

/// RED until E3: `impl WindowConfig` must expose a `pub fn backend(self, b:
/// Backend) -> Self` builder, sibling to `kind(WindowKind) -> Self`. ARCH:2770
/// already writes `WindowConfig::default().backend(Backend::Vulkan)` as the
/// intended call shape (doc-fiction today).
#[test]
fn window_config_exposes_backend_builder_returning_self() {
    let window_rs = src_file("window.rs");
    let impl_block = strip_comment_lines(slice_between(
        &window_rs,
        "window.rs",
        "impl WindowConfig {",
        "impl Default for WindowConfig",
    ));
    assert!(
        impl_block.contains("fn backend"),
        "CONTRACT (E3): `impl WindowConfig` must expose a `pub fn backend(mut \
         self, b: Backend) -> Self` builder (sibling to the existing \
         `kind(WindowKind) -> Self`) so the runtime / a user can request a render \
         backend per window — ARCH:2770 writes the exact call \
         `WindowConfig::default().backend(Backend::Vulkan)`. Absent today. RED \
         until E3. (Comments stripped; only a real builder satisfies it.)"
    );
    // The builder must return `Self` to be chainable like every sibling builder.
    // Normalize the impl block so a multi-line signature still matches.
    let impl_norm = normalize(slice_between(
        &window_rs,
        "window.rs",
        "impl WindowConfig {",
        "impl Default for WindowConfig",
    ));
    assert!(
        impl_norm.contains("fn backend") && impl_norm.contains("-> Self"),
        "CONTRACT (E3): the `backend(..)` builder must return `Self` (chainable \
         like `title`/`kind`), i.e. its comment-stripped signature must contain \
         both `fn backend` and `-> Self`. RED until E3. (Comments stripped.)"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// E3 (THE default flip — D2) — `WindowConfig::default().backend == Backend::Auto`
//   This is the load-bearing observable: the public-surface consequence of D2 no
//   other E2/E3 witness asserts. Structural stand-in for the live behavioral call
//   `assert_eq!(WindowConfig::default().backend, Backend::Auto)`.
// ─────────────────────────────────────────────────────────────────────────

/// RED until E3: `impl Default for WindowConfig` (window.rs:338-356) must set
/// `backend: Backend::Auto` — the D2 default-flip. This is the structural
/// stand-in for the live behavioral assertion
/// `WindowConfig::default().backend == Backend::Auto`, which cannot compile today
/// (no `backend` field, no `Backend` type — a build error, not a runtime
/// failure; AP#15).
///
/// Band-aid-immune: a maker who adds a `backend` field defaulting to
/// `Backend::Softbuffer` (keeping the softbuffer-by-default behavior D2 forbids)
/// satisfies the field/builder-presence witnesses above but FAILS this one — the
/// `impl Default` body would lack `Backend::Auto`. The check reads the
/// comment-stripped `impl Default for WindowConfig` body specifically (not the
/// whole file), so an `Auto` mention elsewhere cannot green it.
#[test]
fn window_config_default_backend_is_auto_the_d2_default_flip() {
    let window_rs = src_file("window.rs");
    let default_block = strip_comment_lines(slice_between(
        &window_rs,
        "window.rs",
        "impl Default for WindowConfig",
        // The Default impl ends before the next free fn `validate_chrome`.
        "pub fn validate_chrome",
    ));
    let default_norm = default_block
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");

    // The default body must SET a `backend` field at all (otherwise there is no
    // default value to flip).
    assert!(
        default_norm.contains("backend:"),
        "CONTRACT (E3 / D2): `impl Default for WindowConfig` (window.rs:338-356) \
         must set a `backend:` field in its returned struct literal — there is no \
         default backend value today because the field does not exist. RED until \
         E3. The live behavioral form this stands in for is \
         `assert_eq!(WindowConfig::default().backend, Backend::Auto)`. \
         DO-NOT delete/ignore. (Comments stripped.) Default body: {default_block:?}"
    );

    // THE default flip: the default backend must be `Auto`, NOT `Softbuffer`.
    // Accept `Backend::Auto` / `Auto` with normalized spacing.
    let defaults_to_auto = default_norm.contains("backend: Backend::Auto")
        || default_norm.contains("backend: Backend :: Auto")
        || default_norm.contains("backend: Auto");
    assert!(
        defaults_to_auto,
        "CONTRACT (E3 / D2 — THE default flip, ARCH §7.7:2775-2782): \
         `impl Default for WindowConfig` must set `backend: Backend::Auto` so \
         that `WindowConfig::default().backend == Backend::Auto`. Auto resolves \
         to Metal on the macOS hot path (D2) — a zero-config window MUST get the \
         GPU path by default; this is the whole point of E3's default flip away \
         from softbuffer-by-default. A default of `Backend::Softbuffer` is the \
         exact band-aid D2 forbids and would FAIL here while passing the \
         field/builder-presence witnesses. Today no `backend` default exists at \
         all (the runtime hard-wires softbuffer; the only `backend:` tokens in \
         app.rs are the string literals `backend: \"softbuffer\"` at \
         app.rs:842/1559). RED until E3 lands `backend: Backend::Auto`. The live \
         behavioral equivalent is `WindowConfig::default().backend == \
         Backend::Auto`. DO-NOT delete/ignore — green it by wiring, never by \
         editing the test. (Comments stripped.) Default body: {default_block:?}"
    );
}
