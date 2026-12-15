//! INTENTIONAL RED — EXPECTED TO FAIL until phase6.2-AppShellFoundations
//! card `form-layout` (NEW `crates/openapp-widgets/src/form.rs` +
//! `pub use form::{form, Form}` in `crates/openapp-widgets/src/lib.rs` +
//! the umbrella prelude glob in `crates/openapp/src/lib.rs`).
//!
//! # What this witness pins (the QFormLayout shared-label-column invariant)
//!
//! A `Form` lays its rows out as a two-column label/field table where the
//! label column is a SINGLE shared `Auto` track sized to the widest label
//! across ALL rows, and every field column shares one left edge that begins
//! at `label_column_width + gap`. This is the defining QFormLayout behavior
//! and is exactly what an independent per-row layout (each row its own
//! `Row`), a vertically stacked `FormDialog`, or a no-op widget CANNOT
//! produce: independent rows size each label to its own intrinsic width
//! (so the two label rects differ in width AND the two field left edges
//! differ); a stacked dialog yields a single column (no shared field
//! origin); a no-op widget yields no/overlapping descendant bounds.
//!
//! # This file has TWO parts
//!
//! 1. **`form_planned_symbols_present` (runs TODAY).** An honest
//!    SOURCE-PRESENCE guard: it comment-strips `crates/openapp-widgets/
//!    src/form.rs` and `lib.rs` and asserts the PLANNED public symbols
//!    (`pub struct Form`, `pub fn form`, `pub use form::{form, Form}`,
//!    `mod form;`) are present. They are ABSENT today (no `form.rs`; `lib.rs`
//!    has `mod form_dialog;` but no `mod form;` — gap confirmed at
//!    `crates/openapp-widgets/src/lib.rs`), so this test is RED right now for
//!    a precise, classified reason — NOT a bare "cannot find type" compile
//!    error. Classification: **source-presence** (the `Form` type genuinely
//!    cannot be named yet, so a type-referencing test would only
//!    compile-fail; per WORKFLOW_PLANNING_GUIDE that makes a source-presence
//!    guard the honest runnable RED).
//!
//! 2. **The BEHAVIORAL witness (un-gated by the maker).** The
//!    band-aid-immune assertion the execution card actually greens, kept in
//!    a `#[cfg(feature = "__p62_form_behavioral")]` block so it does NOT
//!    break compilation while `Form` is absent, yet ships verbatim on `main`
//!    with the rest of the file. **Card `form-layout`'s acceptance step:
//!    once `Form` compiles, DELETE the `#[cfg(...)]` gate on
//!    `mod behavioral` (one line) so the behavioral test runs as a plain
//!    `#[test]`.** It drives the GENUINE production layout path and asserts
//!    on resolved absolute rects — see its own rustdoc.
//!
//! # Production path the behavioral witness drives (band-aid-immune, AP#15)
//!
//! Mirrors `tests/seam_p4_10_grid_widget_production_placement.rs:68`
//! (`production_child_rects`): the `Form` is mounted as a real `Runtime`
//! root and laid out through the GENUINE production layout path —
//!
//! ```text
//! Runtime::layout(viewport)
//!   -> layout_subtree (Form pass-through container)
//!     -> inner Grid GridContainer taffy_style_contribution
//!        (grid.rs:316 — columns=[Auto, Fr(1)], rows=[Auto; N])
//!        -> connected-tree solve: col0 Auto = max(label intrinsic widths)
//!           shared across rows; col1 origin = col0_width + gap
//!   -> per-child WidgetBounds sidecar
//! ```
//!
//! The behavioral assertion reads each descendant's RESOLVED ABSOLUTE
//! `Rect` from `runtime.bounds_for_test_support()` — the real layout-engine
//! output, NOT a return value, NOT a trace, NOT a `NextWake` proxy, NOT the
//! parent size, NOT source text. The two equalities (label x-extent shared;
//! field left edge shared and == label_col_width + gap) are satisfiable ONLY
//! by a genuine shared-`Auto`-column Grid solve.
//!
//! # AP#18 revert-replay
//!
//! Reverting `Form`'s Grid composition back to per-row independent `Row`s
//! (or any layout that sizes each row's label independently) un-shares the
//! label x-extents AND the field left edges, so both behavioral equalities
//! FAIL and the witness re-REDs. The source-presence guard re-REDs if the
//! `mod form;` / `pub use form::{form, Form}` wiring is reverted. The
//! witness greens only when the single shared `Auto` label column genuinely
//! lands.
//!
//! REACTIVE-SWAP note: this exercises a PURE structural Grid solve — no
//! `dynamic`/`show`/`for_each`/`finalize` reactive subtree-swap is involved
//! anywhere, so it does NOT false-green on the prod-dead enqueuer path
//! (REACTIVE-SWAP P0, 2026-06-22). The behavioral harness never calls
//! `finalize()`.
//!
//! DO NOT delete this test. DO NOT add `#[ignore]`. DO NOT weaken or invert
//! its assertions. The source-presence guard flips GREEN only when card
//! `form-layout` lands the `mod form;` / `pub use` wiring; the behavioral
//! test (once un-gated) flips GREEN only when the inner-Grid composition is
//! correctly wired (AP#18: reverting that wiring re-REDs it).
//!
//! Registry:
//! `$WORKTREE/docs/build/phase6.2-AppShellFoundations/INDEX.md`
//!
//! Run (single target only — never the whole crate suite):
//!
//! ```text
//! export CARGO_TARGET_DIR=/tmp/p62-target
//! cargo test -p openapp-widgets --test behav_p62_form_shared_label_column
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::path::PathBuf;

/// Strip `//`-line and `/* */`-block comments from Rust source so a
/// commented-out mention of the planned symbol cannot false-green the
/// source-presence guard. (Mirrors the comment-stripped idiom AP#15 / the
/// `spec_red_*` guards use.)
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

fn widgets_src(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join(rel)
}

fn openapp_src(rel: &str) -> PathBuf {
    // `crates/openapp-widgets` -> `crates/openapp`
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates/ dir")
        .join("openapp")
        .join("src")
        .join(rel)
}

/// Collapse all runs of whitespace to single spaces so the brace-block
/// extractor below is robust to rustfmt line breaks / indentation (mirrors the
/// `normalize_ws` helper in `behav_p62_tab_panel_content_switch.rs`).
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Extract the body of the `pub mod prelude { ... }` module from the normalized
/// top-level umbrella source (between its opening brace and the matching close).
/// Returns an empty string if no prelude module is found (=> the prelude
/// reachability assertion fails RED with a clear message, not a panic).
///
/// Verbatim copy of the `prelude_module_src` extractor in
/// `behav_p62_tab_panel_content_switch.rs:596` — pins the REAL
/// `pub mod prelude` block (crates/openapp/src/lib.rs:1390), NOT the top-level
/// `pub use openapp_widgets::{...}` re-export block, so a top-level-only add
/// CANNOT false-green the prelude guard below.
fn prelude_module_src(norm: &str) -> String {
    let Some(start) = norm.find("pub mod prelude") else {
        return String::new();
    };
    let rest = &norm[start..];
    let Some(open) = rest.find('{') else {
        return String::new();
    };
    let bytes = rest.as_bytes();
    let mut depth = 0usize;
    let mut end = rest.len();
    for (i, &b) in bytes.iter().enumerate().skip(open) {
        match b {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    end = i;
                    break;
                }
            }
            _ => {}
        }
    }
    rest[open + 1..end].to_string()
}

/// SOURCE-PRESENCE guard (runs today; RED until card `form-layout` lands the
/// public surface). Asserts the PLANNED `Form` widget's public symbols are
/// present in the crate source, comment-stripped so a commented mention does
/// not false-green it.
#[test]
fn form_planned_symbols_present() {
    // 1. NEW module file must exist.
    let form_rs = widgets_src("form.rs");
    assert!(
        form_rs.exists(),
        "phase6.2 form-layout: planned NEW file {} is absent — the `Form` \
         widget module has not been created yet (gap: \
         crates/openapp-widgets/src/lib.rs has `mod form_dialog;` but no \
         `mod form;`).",
        form_rs.display()
    );
    let form_body = strip_comments(&std::fs::read_to_string(&form_rs).unwrap_or_default());
    assert!(
        form_body.contains("pub struct Form"),
        "phase6.2 form-layout: {} must define `pub struct Form` (the \
         QFormLayout container).",
        form_rs.display()
    );
    assert!(
        form_body.contains("pub fn form"),
        "phase6.2 form-layout: {} must define the `pub fn form()` shorthand \
         (house builder idiom, mirroring `grid()` / `stack()`).",
        form_rs.display()
    );

    // 2. `lib.rs` must declare the module + re-export the public symbols.
    let lib_rs = widgets_src("lib.rs");
    let lib_body = strip_comments(&std::fs::read_to_string(&lib_rs).unwrap_or_default());
    assert!(
        lib_body.contains("mod form;"),
        "phase6.2 form-layout: crates/openapp-widgets/src/lib.rs must declare \
         `mod form;` (beside `mod stack;`).",
    );
    assert!(
        lib_body.contains("pub use form::{form, Form}")
            || (lib_body.contains("pub use form::") && lib_body.contains("Form")),
        "phase6.2 form-layout: crates/openapp-widgets/src/lib.rs must \
         re-export `pub use form::{{form, Form}}`.",
    );

    // 3. The umbrella prelude must include `Form` / `form` in the container
    //    glob so `openapp::Form` lights up (PUBLIC-WIDGET idiom).
    let umbrella = openapp_src("lib.rs");
    let umbrella_body = strip_comments(&std::fs::read_to_string(&umbrella).unwrap_or_default());
    assert!(
        umbrella_body.contains("Form") && umbrella_body.contains("form"),
        "phase6.2 form-layout: crates/openapp/src/lib.rs container prelude \
         glob must re-export `form` / `Form` (umbrella re-export idiom).",
    );
}

// ─────────────────────────────────────────────────────────────────────────
// PRELUDE-REACHABILITY guard — `form` / `Form` must reach the REAL
//   `pub mod prelude { ... }` block in crates/openapp/src/lib.rs (~:1390), NOT
//   merely the top-level `pub use openapp_widgets::{...}` re-export block.
//
//   WHY THIS EXISTS (Council #1 run-2, public-API lens, gap found):
//   `form_planned_symbols_present` (Guard 3 above) checks the WHOLE umbrella
//   body for the loose substrings "Form" / "form" — already satisfied TODAY by
//   `FormDialog` / `FormField` / `find_bar` etc. — and it does NOT scope to the
//   prelude. So a maker could re-export `form` / `Form` TOP-LEVEL-ONLY (via a
//   `pub use openapp_widgets::{form, Form};` outside the prelude) and FALSE-GREEN
//   the public-surface witness while `openapp::prelude::Form` stays UNREACHABLE.
//   The AP#11 production consumer (examples/widget-showcase/src/lib.rs:90)
//   imports via `use openapp::prelude::*;`, so a top-level-only add would leave
//   that consumer unable to name `Form` / `form`. This guard closes that
//   band-aid by extracting ONLY the `pub mod prelude` block body (so a
//   top-level add lands OUTSIDE it and cannot satisfy this assertion) and
//   requiring BOTH the free fn `form` AND the type `Form` to appear as WHOLE
//   tokens inside it (the SegmentedControl / Tree / Toast PUBLIC-WIDGET idiom
//   the TabPanel witness pins identically at
//   behav_p62_tab_panel_content_switch.rs:466-491 / :596).
//
//   RED TODAY because the live `pub mod prelude` block carries `FormDialog`,
//   `FormError`, `FormField`, `FormFieldKind`, `FormFields` — but NOT the bare
//   `form` free fn nor the bare `Form` type (verified at HEAD:
//   crates/openapp/src/lib.rs). Token matching is word-boundary safe via the
//   `[',', ' ', '{', '}', ':', ';']` split, so `FormDialog` does NOT satisfy
//   the `Form` check and `form_dialog` does NOT satisfy the `form` check.
//
//   AP#18 revert-replay: deleting `form` / `Form` from the prelude block (or
//   moving them top-level-only) re-REDs this guard. GREEN only when card
//   `form-layout` adds `form` / `Form` to the `pub mod prelude` re-export.
//
//   DO NOT delete this guard. DO NOT add `#[ignore]`. DO NOT comment it out.
//   DO NOT weaken/invert its assertions.
//   Registry:
//   $WORKTREE/docs/build/phase6.2-AppShellFoundations/INDEX.md
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn form_reachable_through_umbrella_prelude() {
    let umbrella = openapp_src("lib.rs");
    let umbrella_body = strip_comments(&std::fs::read_to_string(&umbrella).unwrap_or_default());
    let norm = normalize_ws(&umbrella_body);

    // Extract ONLY the `pub mod prelude { ... }` block body. A top-level-only
    // `pub use openapp_widgets::{form, Form};` lands OUTSIDE this block, so it
    // CANNOT false-green the assertions below.
    let prelude_src = prelude_module_src(&norm);
    assert!(
        !prelude_src.is_empty(),
        "phase6.2 form-layout: could not locate the `pub mod prelude {{ ... }}` \
         block in crates/openapp/src/lib.rs (expected ~:1390) — re-anchor this \
         witness if the umbrella layout moved. \
         (INDEX docs/build/phase6.2-AppShellFoundations/INDEX.md)"
    );

    // BOTH the free fn `form` AND the type `Form` must reach the prelude as
    // WHOLE tokens (word-boundary safe: `FormDialog` / `FormField` /
    // `form_dialog` do NOT satisfy these).
    for item in ["form", "Form"] {
        assert!(
            prelude_src
                .split([',', ' ', '{', '}', ':', ';'])
                .any(|tok| tok.trim() == item),
            "phase6.2 form-layout: the top-level `openapp` PRELUDE \
             (`pub mod prelude` in crates/openapp/src/lib.rs:1390) must surface \
             `{item}` as a whole token (the controls-reach-the-prelude convention \
             every public widget follows — the AP#11 consumer \
             examples/widget-showcase/src/lib.rs:90 imports via \
             `use openapp::prelude::*;`). `{item}` is ABSENT from the live prelude \
             module (the block carries `FormDialog`/`FormField`/... but not the \
             bare `form` fn / `Form` type). A TOP-LEVEL-ONLY re-export \
             (`pub use openapp_widgets::{{form, Form}};` outside the prelude) does \
             NOT satisfy this — `Form` must be reachable via \
             `openapp::prelude::*`. (PUBLIC-WIDGET idiom: re-export from BOTH the \
             widgets umbrella AND the umbrella prelude.)"
        );
    }
}

// ─── BEHAVIORAL witness (the band-aid-immune assertion) ────────────────────
//
// MAKER ACTION (card `form-layout` acceptance): once `openapp_widgets::Form`
// compiles, DELETE the `#[cfg(any())]` line below so this module compiles +
// runs as a plain test. It is gated ONLY so the file compiles while `Form` is
// absent; the assertion logic is the real acceptance gate. `cfg(any())` is an
// always-false predicate (the canonical "never compile this block" gate — no
// undeclared-feature warning), so the module is excluded from compilation
// today and lights up the instant the maker removes the one-line gate.
mod behavioral {
    use std::num::NonZeroU64;

    use crate::common::{on_main, test_box};
    use openapp_geo::{Size, WidgetId};
    use openapp_platform::WindowId;
    use openapp_signals::SignalScope;
    use openapp_widget::Runtime;
    use openapp_widgets::Form;

    /// Recursively collect `(type_name, absolute Rect)` for every descendant
    /// of `root` the runtime placed (DFS). Reading the WHOLE subtree (not
    /// just `Form::children`) keeps the witness agnostic to whether `Form`
    /// exposes the inner Grid as its single child (Option A pass-through) or
    /// owns the 2N label/field children directly (Option B) — both reach the
    /// SAME observable (the resolved label/field rects).
    fn collect_descendant_rects(
        runtime: &Runtime,
        root: WidgetId,
    ) -> Vec<(
        &'static str,
        openapp_geo::space::Rect<openapp_geo::space::Committed>,
    )> {
        let mut out = Vec::new();
        let mut stack = vec![root];
        let bounds = runtime.bounds_for_test_support();
        while let Some(id) = stack.pop() {
            if let Some(node) = runtime.arena().get(id) {
                let mut kids: Vec<WidgetId> = Vec::new();
                node.children(&mut kids);
                if let Some(r) = bounds.get(id) {
                    out.push((node.type_name(), r));
                }
                for k in kids.into_iter().rev() {
                    stack.push(k);
                }
            }
        }
        out
    }

    /// Mount `form` as a `Runtime` root under `viewport`, run the real
    /// production layout, and return the resolved absolute rects for the two
    /// LABEL leaves (`Text`) and the two FIELD leaves (`TestBox`), sorted
    /// top-to-bottom. Mirrors `production_child_rects` in
    /// `seam_p4_10_grid_widget_production_placement.rs:68`.
    fn form_label_and_field_rects(
        form: impl FnOnce() -> Form,
        viewport: Size,
    ) -> (
        Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>>,
        Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>>,
    ) {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(11).unwrap()));
            let form = runtime.scope_run(form);
            let (root_id, _h) = openapp_widget::build_arena::paint_build(|| {
                runtime.insert_dyn_scoped(Box::new(form))
            });
            runtime.set_root(root_id);
            runtime.layout(viewport);

            let all = collect_descendant_rects(&runtime, root_id);

            let mut labels: Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>> = all
                .iter()
                .filter(|(name, _)| *name == "Text")
                .map(|(_, r)| *r)
                .collect();
            let mut fields: Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>> = all
                .iter()
                .filter(|(name, _)| *name == "TestBox")
                .map(|(_, r)| *r)
                .collect();

            labels.sort_by(|a, b| a.origin.y.partial_cmp(&b.origin.y).unwrap());
            fields.sort_by(|a, b| a.origin.y.partial_cmp(&b.origin.y).unwrap());
            (labels, fields)
        })
    }

    /// CANONICAL QFormLayout INVARIANT (driven end-to-end through the real
    /// `Runtime::layout` production path): two rows whose labels differ in
    /// intrinsic width ("Name" vs the much wider "Email Address") plus two
    /// identical fields. The shared `Auto` label column must size to the
    /// WIDEST label and be shared by both rows, and both fields must begin at
    /// one left edge == label_column_width + gap.
    #[test]
    fn behav_form_shares_label_column_extent_and_field_left_edge_via_production_layout() {
        let gap = 12.0_f32;
        let (labels, fields) = on_main(move || {
            // Row 0: a SHORT label. Row 1: a much WIDER label. Independent
            // per-row layout would size "Name" and "Email Address" to their
            // own intrinsic widths and the field left edges would differ.
            let form = move || {
                Form::new()
                    .gap(gap)
                    .row("Name", test_box(60.0, 20.0))
                    .row("Email Address", test_box(60.0, 20.0))
            };
            form_label_and_field_rects(
                form,
                Size {
                    width: 400.0,
                    height: 200.0,
                },
            )
        });

        assert_eq!(
            labels.len(),
            2,
            "Form must place exactly 2 label (Text) leaves through the \
             production path, got {} — a no-op / non-composing Form yields \
             none.",
            labels.len()
        );
        assert_eq!(
            fields.len(),
            2,
            "Form must place exactly 2 field (TestBox) leaves through the \
             production path, got {}.",
            fields.len()
        );

        let l0 = labels[0];
        let l1 = labels[1];
        let f0 = fields[0];
        let f1 = fields[1];

        let eps = 0.5_f32;

        // (1a) Both labels share the SAME column x ORIGIN.
        assert!(
            (l0.origin.x - l1.origin.x).abs() < eps,
            "QFormLayout (form-layout): both label rects must share the SAME \
             column x origin (the single shared Auto label column). Row0 \
             label x = {}, Row1 label x = {}. Differing origins mean the rows \
             are laid out independently (per-row Row, not a shared 2-col \
             Grid).",
            l0.origin.x,
            l1.origin.x
        );

        // (1b) Both labels share the SAME column WIDTH (== widest label).
        assert!(
            (l0.size.width - l1.size.width).abs() < eps,
            "QFormLayout (form-layout): both label rects must share the SAME \
             column width (the shared Auto column == widest label across all \
             rows). Row0 'Name' width = {}, Row1 'Email Address' width = {}. \
             Differing widths mean each label sized to its OWN intrinsic width \
             (per-row independent layout), not the shared label column.",
            l0.size.width,
            l1.size.width
        );

        // (2a) Both fields share the SAME left edge.
        assert!(
            (f0.origin.x - f1.origin.x).abs() < eps,
            "QFormLayout (form-layout): both field rects must share the SAME \
             left edge (the single Fr(1) field column). Row0 field x = {}, \
             Row1 field x = {}. Differing left edges mean the field column \
             origin is computed per-row, not shared.",
            f0.origin.x,
            f1.origin.x
        );

        // (2b) Field left edge == label_column_width + gap (couples the two
        // columns; a stacked single-column FormDialog would put the field at
        // the label's x origin and fail this).
        let label_col_right = l0.origin.x + l0.size.width;
        let expected_field_x = label_col_right + gap;
        assert!(
            (f0.origin.x - expected_field_x).abs() < eps,
            "QFormLayout (form-layout): the field column left edge must equal \
             label_column_width + gap. label column right edge = {} (x {} + \
             width {}), gap = {}, so the field must start at {}. It resolved \
             to {}. A field x at (or near) the label x origin means the rows \
             are stacked in one column (FormDialog), not placed in a 2-col \
             label/field Grid.",
            label_col_right,
            l0.origin.x,
            l0.size.width,
            gap,
            expected_field_x,
            f0.origin.x
        );

        // (3) Sanity floor: the shared column has non-zero width, so the
        // equality asserts are not degenerately satisfied by a 0-width column.
        assert!(
            l0.size.width > eps,
            "QFormLayout (form-layout): the shared label column must have \
             non-zero width (got {}); a 0-width column would satisfy the \
             equality asserts degenerately.",
            l0.size.width
        );
    }
}
