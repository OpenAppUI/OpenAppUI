//! SPEC-RED guards for the `widgets-catalog-controls#4` audit chunk.
//!
//! Each test pins a documented-but-missing Phase 0-4 widget surface from
//! `docs/WIDGETS.md`. Every finding in this chunk has status `missing` —
//! the spec'd symbol, signature, or documented behavior is ABSENT from the
//! owning source file today. Per the red-spec protocol these are
//! SOURCE-PRESENCE tests: they read the target source via
//! `std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/<rel>"))`
//! and assert the documented symbol / signature / behavior-marker substring
//! is present.
//!
//! Today: each `assert!` FAILS (the substring is absent).
//! When the feature is implemented per `docs/WIDGETS.md`, the substring
//! appears in source and the test turns GREEN.
//!
//! NOTE: `CARGO_MANIFEST_DIR` here is `crates/openapp-widgets`, so the
//! relative source paths are `src/...`.
//!
//! We deliberately do NOT reference the nonexistent symbols (`Slider`,
//! `ProgressBar`, `SegmentedControl::segment_with_icon`, `ControlSize`,
//! ...) in compiling code — doing so would be a compile error that breaks
//! the whole crate's test build. Source-presence keeps every test compiling
//! while still failing today.

use std::fs;
use std::path::Path;

/// Read a single source file under this crate's manifest dir.
fn read_src(rel: &str) -> String {
    let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("failed to read {path}: {e}"))
}

/// Recursively concatenate every `.rs` file under `src/`. Used for
/// missing-TYPE findings where the eventual file location is not fixed by
/// the spec (a new `Slider`/`ProgressBar` widget could land in its own
/// module file). The concatenation is whitespace-normalized so substring
/// matching is robust to rustfmt line-wrapping.
fn read_all_src() -> String {
    fn walk(dir: &Path, out: &mut String) {
        let entries = match fs::read_dir(dir) {
            Ok(e) => e,
            Err(e) => panic!("failed to read dir {}: {e}", dir.display()),
        };
        for entry in entries {
            let entry = entry.expect("dir entry");
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().and_then(|s| s.to_str()) == Some("rs") {
                out.push_str(&fs::read_to_string(&path).expect("read .rs"));
                out.push('\n');
            }
        }
    }
    let src_root = format!("{}/src", env!("CARGO_MANIFEST_DIR"));
    let mut out = String::new();
    walk(Path::new(&src_root), &mut out);
    out
}

/// Collapse all ASCII whitespace runs to a single space so substring
/// matching is robust to rustfmt line-wrapping of multi-arg signatures.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ─────────────────────────────────────────────────────────────────────────
// C46 — public `struct Slider` (status: missing)
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED [Phase 4.6]: public `struct Slider` (v0.1-stable numeric-drag primitive)
//           — ARCH docs/WIDGETS.md §8 L328
//           scheduled in docs/build/phase4.6 (v0.1-committed basic-controls
//           family); stays RED until built (AP#10)
#[test]
fn c46_slider_struct_exists() {
    // WIDGETS.md §8 documents `pub struct Slider { /* ... */ }` as a v0.1
    // "Stable from v0.1" primitive. No `struct Slider` exists anywhere in
    // crates/openapp-widgets/src today.
    let src = normalize_ws(&read_all_src());
    assert!(
        src.contains("pub struct Slider"),
        "WIDGETS.md §8 L328 requires `pub struct Slider`; not found anywhere \
         under crates/openapp-widgets/src"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// C47 — `Slider` builder API (status: missing)
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED [Phase 4.6]: `Slider` builder methods new/range/step/on_change/ticks/
//           show_value/orientation — ARCH docs/WIDGETS.md §8 L331-337
//           scheduled in docs/build/phase4.6 (v0.1-committed basic-controls
//           family); stays RED until built (AP#10)
#[test]
fn c47_slider_builder_api_present() {
    // WIDGETS.md §8 documents the full Slider impl:
    //   pub fn new(value: Signal<f32>) -> Self;
    //   pub fn range(self, min: f32, max: f32) -> Self;
    //   pub fn step(self, step: f32) -> Self;
    //   pub fn on_change(self, handler: impl Fn(f32) + 'static) -> Self;
    //   pub fn ticks(self, ticks: Vec<f32>) -> Self;
    //   pub fn show_value(self, show: bool) -> Self;
    //   pub fn orientation(self, orientation: Orientation) -> Self;
    // The type itself is absent (C46), so its impl block cannot exist.
    // We assert each method name appears in source near a Slider impl.
    let src = normalize_ws(&read_all_src());

    // Anchor: the impl block must exist.
    assert!(
        src.contains("impl Slider"),
        "WIDGETS.md §8 requires an `impl Slider` block; not found in src"
    );
    for needle in [
        "fn range (self , min : f32 , max : f32)",
        "fn step (self , step : f32)",
        "fn ticks (self , ticks : Vec < f32 >)",
        "fn show_value (self , show : bool)",
        "fn orientation (self , orientation : Orientation)",
    ] {
        assert!(
            src.contains(needle),
            "WIDGETS.md §8 L331-337 requires Slider builder `{needle}`; \
             not found in src"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────
// C48 — public `struct ProgressBar` (status: missing)
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED [Phase 4.6]: public `struct ProgressBar` (v0.1-stable progress primitive)
//           — ARCH docs/WIDGETS.md §9 L354
//           scheduled in docs/build/phase4.6 (v0.1-committed basic-controls
//           family); stays RED until built (AP#10)
#[test]
fn c48_progress_bar_struct_exists() {
    // WIDGETS.md §9 documents `pub struct ProgressBar { /* ... */ }` plus
    //   pub fn new(progress: Signal<f32>) -> Self;  // 0.0..=1.0
    //   (w7-11: indeterminate is `Progress::Indeterminate`, not a builder)
    //   pub fn color(self, color: Color) -> Self;
    //   pub fn height(self, height: f32) -> Self;
    // as a v0.1 "Stable from v0.1" primitive. No `struct ProgressBar`
    // exists anywhere under crates/openapp-widgets/src today.
    let src = normalize_ws(&read_all_src());
    assert!(
        src.contains("pub struct ProgressBar"),
        "WIDGETS.md §9 L354 requires `pub struct ProgressBar`; not found \
         anywhere under crates/openapp-widgets/src"
    );
    // Card `w7-11` re-point: the bar's value is ONE `Progress`
    // (`Indeterminate` | `Fraction(f32)`) — the `indeterminate()` builder is gone.
    assert!(
        src.contains("pub enum Progress {"),
        "w7-11: ProgressBar's value is one `pub enum Progress {{ .. }}`; \
         not found in src"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// C48b — public `struct ProgressSpinner` (status: missing)
//        Added by Phase 4.6 P4.6.0 (D3): the suite pinned ProgressBar via
//        c48 but had NO ProgressSpinner guard. ProgressSpinner is the HARD
//        prerequisite for Button `:loading` (the `:loading` hook "shows
//        spinner", WIDGETS.md §2 L156; C30), so it must be RED-on-disk like
//        every sibling before P4.6.6 builds it.
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED [Phase 4.6]: public `struct ProgressSpinner` (v0.1-stable progress
//           primitive) — ARCH docs/WIDGETS.md §9 L382-388
//           scheduled in docs/build/phase4.6 (v0.1-committed basic-controls
//           family); stays RED until built (AP#10). Greens at P4.6.6
//           alongside ProgressBar (co-homed in progress.rs, CRATES.md L1731;
//           D7).
#[test]
fn c48b_progress_spinner_struct_exists() {
    // WIDGETS.md §9 documents `pub struct ProgressSpinner { /* ... */ }` plus
    //   pub fn new() -> Self;
    //   pub fn size(self, size: f32) -> Self;
    //   pub fn color(self, color: Color) -> Self;
    // as a v0.1 "Stable from v0.1" primitive. No `struct ProgressSpinner`
    // exists anywhere under crates/openapp-widgets/src today.
    //
    // We assert a ProgressSpinner-UNIQUE method substring (`size(self, size:
    // f32)`) in addition to the struct, so this guard cannot green off the
    // sibling ProgressBar (whose distinctive builder is `height`, not
    // `size`). Mirrors the c48 ProgressBar shape (struct + a distinctive
    // method).
    let src = normalize_ws(&read_all_src());
    assert!(
        src.contains("pub struct ProgressSpinner"),
        "WIDGETS.md §9 L382 requires `pub struct ProgressSpinner`; not found \
         anywhere under crates/openapp-widgets/src"
    );
    assert!(
        src.contains("fn size (self , size : f32)"),
        "WIDGETS.md §9 L386 requires `ProgressSpinner::size(self, size: f32) -> Self`; \
         not found in src (ProgressBar has `height`, not `size` — this \
         substring is unique to ProgressSpinner)"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// C68 — NumberField parse-failure reverts to last valid string
//        (status: missing, kind: behavior)
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED: NumberField reverts to last-valid string on parse failure
//           — ARCH docs/WIDGETS.md §34 L1376
#[test]
fn c68_number_field_reverts_to_last_valid_string_on_parse_failure() {
    // WIDGETS.md §34 State Model L1376: "On commit ... parses with locale;
    // on parse failure, reverts to the last valid string." The v0.1 widget
    // ships as a leaf with NO free-text input substrate (module rustdoc
    // L9-22), so there is no parse-failure path and no last-valid-string
    // retention. The implementing seam must keep the last successfully
    // parsed/formatted string and restore it on a failed parse — witnessed
    // by a `last_valid` retention field/binding in number/mod.rs.
    let src = normalize_ws(&read_src("src/number/mod.rs"));
    assert!(
        src.contains("last_valid"),
        "WIDGETS.md §34 L1376 requires NumberField to revert to the last \
         valid string on parse failure; no `last_valid` retention path \
         exists in src/number/mod.rs (the v0.1 leaf has no free-text input)"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// C69 — NumberField out-of-range clamp-on-commit shows shake animation
//        (status: missing, kind: behavior)
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED: NumberField clamps out-of-range on commit with a shake animation
//           — ARCH docs/WIDGETS.md §34 L1376
#[test]
fn c69_number_field_out_of_range_clamp_has_shake_animation() {
    // WIDGETS.md §34 State Model L1376: "Out-of-range values clamp on commit
    // with a brief shake animation." The module rustdoc L24-29 explicitly
    // marks the shake animation OUT OF SCOPE for v0.1; `clamp_to` runs on
    // step/scroll but there is no shake feedback. The implementing seam must
    // drive a shake animation on the out-of-range clamp — witnessed by a
    // `shake` animation symbol in the NumberField implementation (not just a
    // rustdoc mention of it being deferred).
    let raw = read_src("src/number/mod.rs");
    // Strip line-comments so a doc/comment mention of "shake" (the current
    // OUT-OF-SCOPE note) does not green this guard — only real code counts.
    let lexed = xtask::walk::lex(&raw).expect("source-presence input must lex");
    let code_only: String = lexed
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join("\n");
    let src = normalize_ws(&code_only);
    assert!(
        src.contains("shake"),
        "WIDGETS.md §34 L1376 requires a brief shake animation on out-of-range \
         clamp-on-commit; no `shake` animation exists in NumberField code \
         (the only mention is the OUT-OF-SCOPE rustdoc note)"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// C74 — SegmentedControl::segment_with_icon (status: missing api-signature)
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED: `SegmentedControl::segment_with_icon(self, value, icon, label)`
//           — ARCH docs/WIDGETS.md §35 L1407
#[test]
fn c74_segmented_control_segment_with_icon_present() {
    // WIDGETS.md §35 L1407 documents:
    //   pub fn segment_with_icon(self, value: T, icon: Icon, label: impl Into<String>) -> Self;
    // The v0.1 surface is text-only (mod.rs rustdoc L61-64: "Icon support
    // lands alongside Phase 5"); the impl block has segment/segment_full but
    // no `segment_with_icon`.
    let src = normalize_ws(&read_src("src/segmented_control/mod.rs"));
    assert!(
        src.contains("fn segment_with_icon"),
        "WIDGETS.md §35 L1407 requires \
         `segment_with_icon(self, value: T, icon: Icon, label: impl Into<String>) -> Self`; \
         not found in src/segmented_control/mod.rs"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// C75 — SegmentedControl::segment_icon_only (status: missing api-signature)
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED: `SegmentedControl::segment_icon_only(self, value, icon, a11y_label)`
//           — ARCH docs/WIDGETS.md §35 L1408
#[test]
fn c75_segmented_control_segment_icon_only_present() {
    // WIDGETS.md §35 L1408 documents:
    //   pub fn segment_icon_only(self, value: T, icon: Icon, accessibility_label: impl Into<String>) -> Self;
    // No `segment_icon_only` exists in segmented_control/mod.rs.
    let src = normalize_ws(&read_src("src/segmented_control/mod.rs"));
    assert!(
        src.contains("fn segment_icon_only"),
        "WIDGETS.md §35 L1408 requires \
         `segment_icon_only(self, value: T, icon: Icon, accessibility_label: impl Into<String>) -> Self`; \
         not found in src/segmented_control/mod.rs"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// C77 — w4-10: the unused equal_widths toggle is retired; equal layout remains.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn c77_segmented_control_equal_widths_present() {
    let src = read_src("src/segmented_control/mod.rs");
    assert!(
        !src.contains("pub fn equal_widths("),
        "SegmentedControl::equal_widths must remain retired"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// C78 — SegmentedControl::size + ControlSize enum (status: missing)
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED: `SegmentedControl::size(self, size: ControlSize) -> Self` +
//           `enum ControlSize { Small, Medium, Large }`
//           — ARCH docs/WIDGETS.md §35 L1413
#[test]
fn c78_segmented_control_size_and_control_size_enum_present() {
    let module = read_src("src/segmented_control/mod.rs");
    assert_eq!(
        super::source_declarations::method_signature(&module, "SegmentedControl", "size"),
        (
            true,
            vec![("size".into(), "ControlSize".into())],
            "Self".into()
        )
    );
    // The one size step every sized control takes lives beside the stock
    // size recipes in openapp-style (the segmented control re-exports it).
    let defaults = read_src("../openapp-style/src/defaults.rs");
    let parsed = syn::parse_file(&defaults).expect("valid production module");
    let variants = parsed
        .items
        .iter()
        .find_map(|i| match i {
            syn::Item::Enum(e) if e.ident == "ControlSize" => Some(
                e.variants
                    .iter()
                    .map(|v| v.ident.to_string())
                    .collect::<Vec<_>>(),
            ),
            _ => None,
        })
        .expect("ControlSize enum");
    assert_eq!(variants, ["Small", "Medium", "Large"]);
}
