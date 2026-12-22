//! INTENTIONAL RED (greenfield public API, source-presence + AP#15 CI sweep) —
//! Phase 6.6, stream **A-sizing**: the mechanical full-widget `Sizable` retrofit
//! (`pub trait Sizable` + `pub type Sizing = LayoutStyle` + per-widget `sizing`
//! field + `Sizable` impl + `Widget::layout_style()` delegate), plus the
//! `LayoutStyle.width`/`.height` fields, the `Dimension` ergonomic `From`
//! conversions, and the public-surface re-exports the retrofit relies on.
//!
//! **EXPECTED TO FAIL until phase6.6 card A6 (the mechanical full-widget
//! `Sizable` sweep) lands** the field + trait impl + delegate on EVERY
//! participating `impl Widget for <T>` block under
//! `crates/openapp-widgets/src/`, backed by card A1/A2/A3's upstream primitives
//! (`Sizable` trait, `Sizing` alias, `LayoutStyle.width`/`.height`, `Dimension`
//! `From`).
//!
//! # Gap (file:line — re-derived comment-stripped on the current tree @ HEAD)
//!
//! 1. **No `Sizable` trait exists.** `crates/openapp-widget/src/sizable.rs` does
//!    NOT exist today (planned NEW file). `grep -rn "Sizable" crates/*/src/` ==
//!    0 matches anywhere in production source. The planned trait carries 2
//!    required accessors `fn sizing(&self) -> &Sizing` / `fn sizing_mut(&mut
//!    self) -> &mut Sizing`, 6 default builders (`width` / `height` /
//!    `min_width` / `min_height` / `max_width` / `max_height`, each taking
//!    `impl Into<openapp_style::Dimension>`), and a default `fn
//!    into_layout_style(&self) -> LayoutStyle` returning `*self.sizing()`.
//! 2. **No `Sizing` alias.** `pub type Sizing = LayoutStyle;` (aliasing the
//!    existing struct at `crates/openapp-widget/src/layout.rs:613`) does NOT
//!    exist.
//! 3. **`LayoutStyle` has NO `width` / `height` fields.** The struct at
//!    `layout.rs:613` today carries ONLY `margin` / `min_width` / `min_height`
//!    / `max_width` / `max_height` (verified: `grep -nE "pub (width|height):"
//!    crates/openapp-widget/src/layout.rs` == 0). The retrofit needs
//!    `pub width: Option<openapp_style::Dimension>` + `pub height:
//!    Option<openapp_style::Dimension>`, stamped through the reconciler's W1b
//!    overlay arm (`shadow.rs:1065-1084`).
//! 4. **`Dimension` has NO ergonomic `From` conversions.** `impl From<f32> for
//!    Dimension` / `impl From<i32> for Dimension` (both → `Px`) do NOT exist at
//!    `crates/openapp-style/src/dimension.rs` (verified: `grep -c "impl From"
//!    crates/openapp-style/src/dimension.rs` == 0) — without them the
//!    `impl Into<Dimension>` builders cannot accept a bare `120.0` / `120`.
//! 5. **Public-surface gaps.** `Sizable` / `Dimension` are NOT re-exported
//!    through `crates/openapp-widget/src/lib.rs` (`LayoutStyle` IS, at
//!    lib.rs:168; `Dimension` is NOT). The `openapp` umbrella DOCUMENTS
//!    `Dimension` as deliberately withheld — `crates/openapp/src/lib.rs:512`
//!    ("`Dimension` stays withheld; it is Tier-2 / out of scope") — and THIS
//!    stream is the Tier-2 lift that publishes it.
//! 6. **Every `impl Widget for <T>` block omits the `Sizable` pattern.** With
//!    the trait absent, NO widget carries a `sizing` field, a matching `impl
//!    Sizable for <T>`, or a `fn layout_style(&self) { Sizable::
//!    into_layout_style(self) }` delegate (`grep -rnw "sizing:" …/src` == 0
//!    field decls; all `sizing` occurrences are comment-level).
//!
//! # Why this is RED (not a band-aid-able compile/setup error)
//!
//! SOURCE-PRESENCE + a SOURCE-WALK CI SWEEP — the established house shape for a
//! greenfield public surface with no symbol to link against yet (direct
//! precedent in this crate: `tests/spec_red_p64_button_extras_public_surface.rs`,
//! `tests/spec_red_p61_icon_widget_surface.rs`). Referencing `Sizable` or a
//! `.sizing` field in test code today would be an E0405 / E0599 *compile*
//! error — a setup failure, NOT a right-reason runtime RED. So this witness
//! reads the crate's SOURCE TEXT via `std::fs`, STRIPS line + block comments
//! (so a rustdoc mention of `Sizable` / `sizing` cannot false-green), and
//! asserts the EXACT spec'd symbols are present.
//!
//! **The headline (`all_impl_widget_blocks_participate_in_sizable`) is the
//! band-aid-immune AP#15 CI SWEEP:** it walks EVERY `.rs` under
//! `crates/openapp-widgets/src/`, finds each top-level `impl Widget for <T>`
//! block, and asserts a corresponding `impl Sizable for <T>` exists AND the
//! type `T` carries a `sizing` field — FAILING with a LIST of every `impl
//! Widget` that omits the pattern. Because the `Widget` trait
//! (`crates/openapp-widget/src/widget.rs:92`) has NO `Sizable` supertrait, NO
//! blanket `impl<T: Widget> Sizable for T` is possible — so this per-type
//! source enumeration is the ONLY enforcement that catches a partially-landed
//! sweep (one new widget added later without the field/impl). A future
//! refactor cannot satisfy the sweep with a single blanket impl; it must touch
//! each block, which is exactly the mechanical work card A6 specifies.
//!
//! A missing target file reads as `""` (NOT `.expect()`-ed) so every failure
//! lands at its OWN genuine source-presence claim, never a panic/missing-file
//! setup error. The file references only `std::fs` + `env!("CARGO_MANIFEST_DIR")`,
//! so it COMPILES today and FAILS today.
//!
//! # The genuine BEHAVIORAL observables (sibling RED witnesses author these
//! once the symbols exist — see the card / INDEX RED-registry)
//!
//!   (a) a widget built with `.width(120.0)` lays out / paints at a 120-wide
//!       box through the production reconciler W1b overlay arm
//!       (`shadow.rs:1065-1084`) — a real laid-out rect, not a return value;
//!   (b) `ScrollArea::new(child).width(300.0)` sizes the viewport node via the
//!       `C::ScrollViewport` reconciler arm (`shadow.rs:1565-1632`, the arm
//!       that today EXPLICITLY SUPPRESSES the W1b overlay — so the bare
//!       `layout_style()` delegate is a no-op there and the sizing MUST be
//!       wired into the viewport arm directly);
//!   (c) the resolved/declared width/height/min/max surface in the DevTools
//!       inspector dump (`dump.rs:121`) as `layout::commit` span fields
//!       (`runtime.rs:8050-8055`) — the AP#15-immune inspectability observable
//!       the Phase-6.6 cross-cutting DevTools constraint requires.
//! Those are the band-aid-immune behavioral gates. THIS witness guards the
//! public SHAPE + the full-widget completeness so the surface can't drift or be
//! partially landed.
//!
//! # Production mechanism it greens on (AP#18 revert-replay)
//!
//! Stream A-sizing's cards green this by:
//!   - A1/A2/A3: NEW `crates/openapp-widget/src/sizable.rs` (`pub trait
//!     Sizable` + `pub type Sizing = LayoutStyle`), `width`/`height` on
//!     `LayoutStyle` (`layout.rs:613`) stamped through `shadow.rs:1065-1084`,
//!     `From<f32>`/`From<i32>` for `Dimension` (`dimension.rs`), and the
//!     `Sizable` + `Dimension` re-exports (widget lib + widgets prelude +
//!     umbrella lib.rs:512/732);
//!   - A6: the mechanical sweep adding the `sizing: Sizing` field + 2-line
//!     `impl Sizable for <T>` + 1-line `fn layout_style(&self) { Sizable::
//!     into_layout_style(self) }` delegate to EVERY participating `impl Widget
//!     for <T>` block (ScrollArea routes through the viewport arm per (b)).
//! Reverting the field/impl on ANY single widget re-REDs
//! `all_impl_widget_blocks_participate_in_sizable` (it re-lists that widget) —
//! the AP#18 revert-replay the per-type enumeration guarantees. Reverting the
//! trait / alias / fields / `From` / re-export edits re-REDs the corresponding
//! source-presence assertion below.
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! Committed AP#15 acceptance witness on `main`; RED by design, flips GREEN
//! ONLY when stream A-sizing's cards land the real wiring (read
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are the
//! point").
//!
//! # Registry
//!
//! `docs/build/phase6.6/INDEX.md` (RED-test registry; stream `A-sizing`).
//! Sibling shapes: `tests/spec_red_p64_button_extras_public_surface.rs`,
//! `tests/spec_red_p61_icon_widget_surface.rs`.

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};

// ─── Source-reading helpers (existing syn parser; no build subprocesses) ─────

/// This crate's `src/` dir (absolute, via the manifest dir env var).
fn widgets_src_dir() -> PathBuf {
    let mut p = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.push("src");
    p
}

/// Read a path RELATIVE to this crate's manifest dir, returning `""` if it does
/// not exist yet (a missing file IS the absence the gap asserts; never
/// `.expect()` / `panic!`).
fn read_rel(rel: &str) -> String {
    let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    path.push(rel);
    fs::read_to_string(&path).unwrap_or_default()
}

/// Strip Rust line + block comments so a doc-comment occurrence of any tracked
/// name (`Sizable` / `Sizing` / `sizing` / `width` / `height`) can NOT
/// false-green a source-presence guard (AP#15 idiom).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse ASCII whitespace runs to a single space (robust to rustfmt
/// wrapping).
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Recursively collect every `.rs` file under `dir`.
fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

/// The whole `openapp-widgets/src/` corpus, comment-stripped per file then
/// concatenated. Used as the search corpus for "does an `impl Sizable for <T>`
/// / a `sizing` field exist ANYWHERE in the crate" — the field/impl may be
/// homed in the same module as the `impl Widget` block or a sibling, so the
/// search is corpus-wide (the per-type name match keeps it precise).
fn widgets_src_corpus() -> String {
    let mut files = Vec::new();
    collect_rs_files(&widgets_src_dir(), &mut files);
    files.retain(|file| !crate::rda_source::is_test_only_module(file));
    files.sort();
    let mut corpus = String::new();
    for f in &files {
        let src = fs::read_to_string(f).unwrap_or_default();
        corpus.push_str(&strip_comments(&src));
        corpus.push('\n');
    }
    corpus
}

/// Evaluate only whether a cfg predicate is definitely false without `test`.
/// Other feature/target predicates stay unknown, so their production branches
/// remain in the census regardless of this test binary's feature selection.
fn cfg_without_test(meta: &syn::Meta) -> Option<bool> {
    match meta {
        syn::Meta::Path(path) if path.is_ident("test") => Some(false),
        syn::Meta::List(list) => {
            let args = list
                .parse_args_with(
                    syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated,
                )
                .expect("valid cfg predicate");
            let values: Vec<_> = args.iter().map(cfg_without_test).collect();
            if list.path.is_ident("all") {
                if values.contains(&Some(false)) {
                    Some(false)
                } else if values.iter().all(|v| *v == Some(true)) {
                    Some(true)
                } else {
                    None
                }
            } else if list.path.is_ident("any") {
                if values.contains(&Some(true)) {
                    Some(true)
                } else if values.iter().all(|v| *v == Some(false)) {
                    Some(false)
                } else {
                    None
                }
            } else if list.path.is_ident("not") && values.len() == 1 {
                values[0].map(|v| !v)
            } else {
                None
            }
        }
        _ => None,
    }
}
fn requires_test(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|attr| {
        attr.path().is_ident("cfg")
            && cfg_without_test(&attr.parse_args::<syn::Meta>().expect("valid cfg attribute"))
                == Some(false)
    })
}

/// Census real impl items in their lexical production scopes. A test-only
/// module/function/impl is excluded by its attribute, never by file/type name.
/// External files are still scanned individually; unrecognized cfg predicates
/// stay included rather than silently reducing coverage.
fn production_widget_types(source: &str) -> Vec<String> {
    use syn::visit::{self, Visit};
    #[derive(Default)]
    struct Widgets(Vec<String>);
    impl<'ast> Visit<'ast> for Widgets {
        fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
            if !requires_test(&item.attrs) {
                visit::visit_item_mod(self, item);
            }
        }
        fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
            if !requires_test(&item.attrs)
                && !item.attrs.iter().any(|attr| attr.path().is_ident("test"))
            {
                visit::visit_item_fn(self, item);
            }
        }
        fn visit_item_impl(&mut self, item: &'ast syn::ItemImpl) {
            if requires_test(&item.attrs) {
                return;
            }
            if item.trait_.as_ref().is_some_and(|(_, path, _)| {
                path.segments
                    .last()
                    .is_some_and(|segment| segment.ident == "Widget")
            }) {
                let syn::Type::Path(ty) = item.self_ty.as_ref() else {
                    panic!("repoint non-path Widget implementation explicitly");
                };
                let name = ty
                    .path
                    .segments
                    .last()
                    .expect("Widget receiver has a name")
                    .ident
                    .to_string();
                if !self.0.contains(&name) {
                    self.0.push(name);
                }
            }
            visit::visit_item_impl(self, item);
        }
    }
    let parsed = syn::parse_file(source).expect("valid Rust source in Widget census");
    let mut widgets = Widgets::default();
    if !requires_test(&parsed.attrs) {
        widgets.visit_file(&parsed);
    }
    widgets.0
}

fn impl_widget_type_names() -> Vec<String> {
    let mut files = Vec::new();
    collect_rs_files(&widgets_src_dir(), &mut files);
    files.retain(|file| !crate::rda_source::is_test_only_module(file));
    files.sort();
    let mut names: Vec<String> = Vec::new();
    for file in files {
        let source = fs::read_to_string(file).expect("read Widget source");
        for name in production_widget_types(&source) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    names
}

// ── HEADLINE: the AP#15 CI SWEEP — every `impl Widget` must carry the Sizable pattern ─

/// **The band-aid-immune full-widget completeness sweep.** Walks every `.rs`
/// under `crates/openapp-widgets/src/`, enumerates each top-level `impl Widget
/// for <T>` block, and requires for EACH `<T>` that the crate source contains
/// BOTH `impl Sizable for <T>` AND a `sizing` field. Fails listing every
/// non-participating widget. No blanket impl can satisfy this (the `Widget`
/// trait at `widget.rs:92` has no `Sizable` supertrait), so this per-type
/// enumeration is the SOLE enforcement against a partially-landed sweep.
#[test]
fn all_impl_widget_blocks_participate_in_sizable() {
    let corpus = widgets_src_corpus();
    let widget_types = impl_widget_type_names();

    // Sanity: the corpus must contain a healthy population of `impl Widget`
    // blocks (the brief counts ~63 today). An empty enumeration would mean the
    // scan misread — surface that explicitly rather than vacuously passing.
    assert!(
        widget_types.len() >= 40,
        "internal: expected to find dozens of `impl Widget for <T>` blocks under \
         crates/openapp-widgets/src/, found only {} ({:?}). The source walk / impl-header \
         parse misread — a vacuous pass here would defeat the sweep.",
        widget_types.len(),
        widget_types,
    );

    // For each widget type, demand the Sizable participation pattern. One
    // space per gap, so an impl header rustfmt breaks after `Sizable` reads
    // the same.
    let flat = corpus.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut offenders: Vec<String> = Vec::new();
    for ty in &widget_types {
        // Heat 1 / U6-15 — self-placing overlay chrome owns its geometry; it is
        // exempt here and must carry NO Sizable (`self_placing_overlay_chrome_…`).
        if SELF_PLACING_OVERLAY_CHROME.iter().any(|e| e.ty == ty) {
            continue;
        }
        // `impl Sizable for <T>` (the base name; generic params may follow on
        // the impl, but the trait+for+base-name substring is the anchor).
        let has_sizable_impl = flat.contains(&format!("impl Sizable for {ty}"))
            || flat.contains(&format!("Sizable for {ty} "))
            || flat.contains(&format!("Sizable for {ty}<"))
            || flat.contains(&format!("Sizable for {ty}{{"));
        // A `sizing` field on the struct: `sizing :` or `sizing:` (post-strip).
        // We require the field token to exist in the corpus alongside the
        // Sizable impl (the per-type Sizable impl is what binds the field to
        // THIS type; the field name is shared across all widgets by design).
        let has_sizing_field = corpus.contains("sizing :") || corpus.contains("sizing:");
        if !(has_sizable_impl && has_sizing_field) {
            offenders.push(ty.clone());
        }
    }

    assert!(
        offenders.is_empty(),
        // The arm checks only that an `impl Sizable for <T>` exists; the
        // delegate and the field are the per-type arms
        // `every_sizable_impl_reaches_layout_through_its_delegate` and
        // `every_sizable_type_carries_its_own_sizing_field`.
        "phase6.6 stream `A-sizing` requires EVERY `impl Widget for <T>` under \
         crates/openapp-widgets/src/ (except the typed SELF_PLACING_OVERLAY_CHROME list) to ALSO \
         carry an `impl Sizable for <T>`. {} of {} widget types have none (no blanket impl is \
         possible: `Widget` has no `Sizable` supertrait). Widgets without a Sizable impl:\n  {}",
        offenders.len(),
        widget_types.len(),
        offenders.join("\n  "),
    );
}

// ── A1: the NEW `Sizable` trait + `Sizing` alias in openapp-widget/src/sizable.rs ─

// RE-POINTED (card api-root-only). The alias is retired (two root
// names for one type); the carrier is the existing `LayoutStyle` struct itself.
#[test]
fn sizable_trait_over_the_layout_style_carrier_exists() {
    let src = normalize_ws(&strip_comments(&read_rel(
        "../openapp-widget/src/sizable.rs",
    )));
    let compact: String = src.chars().filter(|c| !c.is_whitespace()).collect();
    let has_trait = src.contains("pub trait Sizable");
    let has_carrier = compact.contains("fnsizing(&self)->&LayoutStyle");
    let no_alias = !compact.contains("pubtypeSizing");
    assert!(
        has_trait && has_carrier && no_alias,
        "phase6.6 stream `A-sizing` (card A1) requires \
         crates/openapp-widget/src/sizable.rs to define `pub trait Sizable` whose \
         `sizing(&self)` borrows the existing `LayoutStyle` struct \
         (crates/openapp-widget/src/layout.rs), with no `Sizing` alias (card \
         api-root-only). Today: pub-trait-Sizable={has_trait}, \
         layout-style-carrier={has_carrier}, no-sizing-alias={no_alias}."
    );
}

#[test]
fn sizable_trait_carries_required_accessors_and_builders() {
    let src = normalize_ws(&strip_comments(&read_rel(
        "../openapp-widget/src/sizable.rs",
    )));
    // 2 required accessors.
    let has_sizing = src.contains("fn sizing(&self)");
    let has_sizing_mut = src.contains("fn sizing_mut(&mut self)");
    // 6 default builders, each taking `impl Into<…Dimension>`.
    let has_width = src.contains("fn width(");
    let has_height = src.contains("fn height(");
    let has_min_width = src.contains("fn min_width(");
    let has_min_height = src.contains("fn min_height(");
    let has_max_width = src.contains("fn max_width(");
    let has_max_height = src.contains("fn max_height(");
    let has_into_dimension = src.contains("impl Into < Dimension >")
        || src.contains("impl Into<Dimension>")
        || src.contains("impl Into < openapp_style :: Dimension >")
        || src.contains("impl Into<openapp_style::Dimension>");
    // default `into_layout_style()` runtime bridge.
    let has_into_layout = src.contains("fn into_layout_style(&self)");
    assert!(
        has_sizing
            && has_sizing_mut
            && has_width
            && has_height
            && has_min_width
            && has_min_height
            && has_max_width
            && has_max_height
            && has_into_dimension
            && has_into_layout,
        "phase6.6 stream `A-sizing` (card A1) requires the `Sizable` trait to carry the 2 required \
         accessors (`fn sizing(&self) -> &LayoutStyle`, `fn sizing_mut(&mut self) -> &mut LayoutStyle`), the \
         6 default builders (`width`/`height`/`min_width`/`min_height`/`max_width`/`max_height`, \
         each `impl Into<Dimension>`), and the default `fn into_layout_style(&self) -> LayoutStyle` \
         bridge to the EXISTING `Widget::layout_style()` hook (widget.rs:451 — the SOLE runtime \
         read point; NO new per-frame trait method). Today: sizing={has_sizing}, \
         sizing_mut={has_sizing_mut}, width={has_width}, height={has_height}, \
         min_width={has_min_width}, min_height={has_min_height}, max_width={has_max_width}, \
         max_height={has_max_height}, into-Dimension-arg={has_into_dimension}, \
         into_layout_style={has_into_layout}. Land card A1."
    );
}

// ── A2: LayoutStyle gains `width` + `height` fields ──────────────────────────

#[test]
fn layout_style_gains_width_and_height_fields() {
    let src = normalize_ws(&strip_comments(&read_rel(
        "../openapp-widget/src/layout.rs",
    )));
    // The two NEW Option<Dimension> fields on the struct (today it has ONLY
    // margin / min_* / max_*). Comment-stripped so the existing `min_width:` /
    // `max_width:` rustdoc cannot false-green a bare `width:` search.
    let has_width = src.contains("pub width : Option")
        || src.contains("pub width: Option<openapp_style::Dimension>");
    let has_height = src.contains("pub height : Option")
        || src.contains("pub height: Option<openapp_style::Dimension>");
    assert!(
        has_width && has_height,
        "phase6.6 stream `A-sizing` (card A2) requires the `LayoutStyle` struct \
         (crates/openapp-widget/src/layout.rs:613) to gain `pub width: Option<Dimension>` + \
         `pub height: Option<Dimension>` (today it carries ONLY margin / min_width / min_height / \
         max_width / max_height — verified comment-stripped). These are Some-gated through the \
         reconciler W1b overlay arm (shadow.rs:1065-1084), so unset = byte-identical to HEAD. \
         Today: pub-width={has_width}, pub-height={has_height}. Land card A2."
    );
}

// ── A3: Dimension ergonomic `From<f32>` / `From<i32>` conversions ────────────

#[test]
fn dimension_gains_from_f32_and_i32() {
    let src = normalize_ws(&strip_comments(&read_rel(
        "../openapp-style/src/dimension.rs",
    )));
    let has_from_f32 = src.contains("impl From < f32 > for Dimension")
        || src.contains("impl From<f32> for Dimension");
    let has_from_i32 = src.contains("impl From < i32 > for Dimension")
        || src.contains("impl From<i32> for Dimension");
    assert!(
        has_from_f32 && has_from_i32,
        "phase6.6 stream `A-sizing` (card A3) requires \
         crates/openapp-style/src/dimension.rs to add `impl From<f32> for Dimension` + \
         `impl From<i32> for Dimension` (both → `Px`), so the `impl Into<Dimension>` Sizable \
         builders accept a bare `120.0` / `120`. Neither exists today (verified comment-stripped: \
         `grep -c 'impl From' dimension.rs` == 0). Today: from-f32={has_from_f32}, \
         from-i32={has_from_i32}. Land card A3."
    );
}

// ── A4/A5: public-surface re-exports (Sizable + Dimension) ───────────────────

#[test]
fn openapp_widget_lib_reexports_sizable_and_dimension() {
    let src = normalize_ws(&strip_comments(&read_rel("../openapp-widget/src/lib.rs")));
    // `Sizable` re-exported from the new module; `Dimension` re-exported
    // alongside the existing `LayoutStyle` re-export (lib.rs:168).
    let names_sizable = src.contains("Sizable");
    let names_dimension = src.contains("Dimension");
    assert!(
        names_sizable && names_dimension,
        "phase6.6 stream `A-sizing` requires `crates/openapp-widget/src/lib.rs` to re-export BOTH \
         `Sizable` (from the new sizable.rs module) AND `Dimension` (alongside the existing \
         `LayoutStyle` re-export at lib.rs:168 — `Dimension` is NOT re-exported today). Today: \
         names-Sizable={names_sizable}, names-Dimension={names_dimension} (checked \
         comment-stripped). Land the A-sizing re-export edits."
    );
}

#[test]
fn umbrella_reexports_dimension_lifting_the_withheld_note() {
    // The umbrella (`crates/openapp/src/lib.rs`) DOCUMENTS `Dimension` as
    // deliberately withheld (lib.rs:512 — "`Dimension` stays withheld; it is
    // Tier-2 / out of scope"). This stream is that Tier-2 lift. Reading the FULL
    // (un-stripped) source, `Dimension` appears today ONLY inside comments; this
    // pin requires it in COMMENT-STRIPPED source (a real `pub use`), so the
    // existing withheld-note comment cannot false-green it.
    let stripped = normalize_ws(&strip_comments(&read_rel("../openapp/src/lib.rs")));
    let names_dimension_in_code = stripped.contains("Dimension");
    assert!(
        names_dimension_in_code,
        "phase6.6 stream `A-sizing` requires the `openapp` umbrella (crates/openapp/src/lib.rs) to \
         re-export `Dimension` — lifting the Tier-2 withheld note at lib.rs:512/732 (`Dimension` \
         stays withheld; it is Tier-2 / out of scope`). Today `Dimension` appears in the umbrella \
         ONLY inside comments; this pin checks COMMENT-STRIPPED source, so the withheld-note \
         comment cannot false-green it. Land the A-sizing umbrella re-export."
    );
}

// ── A-sizing ScrollArea: the motivating viewport-arm wiring is in place ───────

#[test]
fn scroll_area_impl_participates_and_viewport_arm_wired() {
    // ScrollArea (impl Widget for ScrollArea<C> at scroll.rs:1313) is the
    // MOTIVATING collapse: the W1b overlay EXPLICITLY SUPPRESSES ScrollViewport
    // (shadow.rs:674-680), so a bare `layout_style()` delegate is a silent
    // no-op. The sweep above ALREADY requires `impl Sizable for ScrollArea` +
    // the `sizing` field; this pin additionally requires ScrollArea to expose
    // the per-axis sizing builders so a user can call `.width(300.0)` on the
    // builder/widget (the inherent or trait-routed builders), the API surface
    // that the viewport-arm wiring (shadow.rs:1565-1632) makes effective.
    let scroll_src = normalize_ws(&strip_comments(&read_rel("src/scroll.rs")));
    let has_sizable_for_scrollarea = scroll_src.contains("Sizable for ScrollArea")
        || widgets_src_corpus().contains("Sizable for ScrollArea");
    assert!(
        has_sizable_for_scrollarea,
        "phase6.6 stream `A-sizing` requires `ScrollArea` (impl Widget at \
         crates/openapp-widgets/src/scroll.rs:1313) to participate in `Sizable` — it is the \
         MOTIVATING collapse. The W1b overlay EXPLICITLY SUPPRESSES ScrollViewport \
         (shadow.rs:674-680), so a bare `layout_style()` delegate is a silent no-op; the sizing \
         MUST be wired into the `C::ScrollViewport` reconciler arm (shadow.rs:1565-1632). \
         ScrollArea has NO width/height/min/max builders + NO layout_style override today \
         (a clean greenfield add). Today: Sizable-for-ScrollArea={has_sizable_for_scrollarea}. \
         Land stream A-sizing's ScrollArea wiring."
    );
}

#[test]
fn fixture_classification_is_exact_and_requires_test_module_evidence() {
    let source = r##"
        impl Widget for DirectProbe {}
        #[cfg(test)] mod renamed_tests {
            struct TargetBinding;
            impl Widget for TargetBinding {}
            mod nested { impl Widget for NestedFixture {} }
        }
        mod ordinary { impl Widget for TargetBinding {} }
        #[cfg(test)] impl Widget for DirectlyGatedFixture {}
        #[cfg(all(test, feature = "extra"))] mod gated { impl Widget for AllFixture {} }
        #[cfg(any(test, feature = "extra"))] mod feature { impl Widget for FeatureWidget {} }
        #[cfg(not(test))] impl Widget for ProductionOnly {}
        #[test] fn fixture_fn() { impl Widget for LocalFixture {} }
        fn production_factory() { impl Widget for LocalProduction {} }
        impl<T> openapp_widget::Widget for Qualified<T> {}
        const DECOY: &str = "#[cfg(test)] mod fake { impl Widget for StringFake {} }";
        // #[cfg(test)] mod fake { impl Widget for CommentFake {} }
    "##;
    assert_eq!(
        production_widget_types(source),
        [
            "DirectProbe",
            "TargetBinding",
            "FeatureWidget",
            "ProductionOnly",
            "LocalProduction",
            "Qualified"
        ]
    );
    assert_eq!(
        production_widget_types("mod tests { impl Widget for DespiteItsName {} }"),
        ["DespiteItsName"]
    );
    assert!(production_widget_types("#![cfg(test)] impl Widget for FileFixture {}").is_empty());
    // Removing the real attribute must expose the exact same fixture type.
    let guarded = "#[cfg(test)] mod fixtures { impl Widget for ActualBinding {} }";
    assert!(production_widget_types(guarded).is_empty());
    assert_eq!(
        production_widget_types(&guarded.replace("#[cfg(test)]", "")),
        ["ActualBinding"]
    );
}

#[test]
fn production_presenters_remain_in_the_sizable_census() {
    let names = impl_widget_type_names();
    for name in [
        "ToastQueue",
        "ToastRow",
        "ToastPill",
        "TooltipOverlay",
        "TooltipBubble",
    ] {
        assert!(
            names.iter().any(|found| found == name),
            "the production presenter {name} must retain its Sizable obligation"
        );
    }
    // Inspect the actual mounted source fixture rather than a file-name exception.
    let tooltip = read_rel("src/tooltip.rs");
    assert!(
        tooltip.contains("struct TargetBinding"),
        "the actual mounted identity fixture must exist"
    );
    assert!(!production_widget_types(&tooltip)
        .iter()
        .any(|name| name == "TargetBinding"));
}

// ── Heat 1 / U6-15 — every Sizable impl is LIVE; self-placing chrome has none ─

/// One self-placing overlay chrome type: it places itself (an anchored root,
/// a drawer chip laid out by its host) and so has no `layout_style` sizing for
/// a `Sizable` builder to reach. A `Sizable` impl on it compiles and changes
/// nothing — a dead public door.
struct SelfPlacing {
    ty: &'static str,
    why: &'static str,
}

/// The typed exemption list (heat 1, U6-15). An entry must name a real
/// production `impl Widget` and that type must carry NO `Sizable` impl and NO
/// `sizing` field (`self_placing_overlay_chrome_carries_no_sizable`).
const SELF_PLACING_OVERLAY_CHROME: &[SelfPlacing] = &[
    SelfPlacing {
        ty: "FindBar",
        why: "the find bar is placed by its anchored overlay root (8b5ea17044); \
        its width is BAR_WIDTH clamped to the viewport",
    },
    SelfPlacing {
        ty: "ToolbarOverflowChip",
        why: "the toolbar's private overflow chip is laid out by \
        its Toolbar host's overflow drawer",
    },
];

/// Per production file: the types with an `impl Sizable for T`, the types
/// whose own non-Sizable impls READ their sizing (`into_layout_style(self)` or
/// `self.sizing`), and the structs that declare a `sizing` field.
#[derive(Default)]
struct SizableCensus {
    sizable: Vec<String>,
    delegating: Vec<String>,
    sizing_field: Vec<String>,
    embedded: Vec<(String, String)>,
}

fn last_ident(ty: &syn::Type) -> Option<String> {
    let syn::Type::Path(p) = ty else { return None };
    p.path.segments.last().map(|s| s.ident.to_string())
}

fn sizable_census(source: &str) -> SizableCensus {
    use syn::visit::{self, Visit};
    /// Whether a body READS its own sizing: calls `Sizable::into_layout_style(self)`
    /// (any path) / `self.into_layout_style()`, or reads the field `self.sizing`.
    struct Reads(bool);
    impl<'ast> Visit<'ast> for Reads {
        fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
            let is_self =
                |e: &syn::Expr| matches!(e, syn::Expr::Path(p) if p.path.is_ident("self"));
            if let syn::Expr::Path(f) = call.func.as_ref() {
                if f.path
                    .segments
                    .last()
                    .is_some_and(|s| s.ident == "into_layout_style")
                    && call.args.first().is_some_and(is_self)
                {
                    self.0 = true;
                }
            }
            visit::visit_expr_call(self, call);
        }
        fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
            if call.method == "into_layout_style"
                && matches!(call.receiver.as_ref(), syn::Expr::Path(p) if p.path.is_ident("self"))
            {
                self.0 = true;
            }
            visit::visit_expr_method_call(self, call);
        }
        fn visit_expr_field(&mut self, field: &'ast syn::ExprField) {
            if matches!(&field.member, syn::Member::Named(m) if m == "sizing")
                && matches!(field.base.as_ref(), syn::Expr::Path(p) if p.path.is_ident("self"))
            {
                self.0 = true;
            }
            visit::visit_expr_field(self, field);
        }
    }
    struct V(SizableCensus);
    impl<'ast> Visit<'ast> for V {
        fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
            if !requires_test(&item.attrs) {
                visit::visit_item_mod(self, item);
            }
        }
        fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
            if !requires_test(&item.attrs) && !item.attrs.iter().any(|a| a.path().is_ident("test"))
            {
                visit::visit_item_fn(self, item);
            }
        }
        fn visit_item_struct(&mut self, item: &'ast syn::ItemStruct) {
            if requires_test(&item.attrs) {
                return;
            }
            if let syn::Fields::Named(fields) = &item.fields {
                for field in &fields.named {
                    if let Some(child) = last_ident(&field.ty) {
                        self.0.embedded.push((item.ident.to_string(), child));
                    }
                }
                if fields
                    .named
                    .iter()
                    .any(|f| f.ident.as_ref().is_some_and(|i| i == "sizing"))
                {
                    self.0.sizing_field.push(item.ident.to_string());
                }
            }
        }
        fn visit_item_impl(&mut self, item: &'ast syn::ItemImpl) {
            if requires_test(&item.attrs) {
                return;
            }
            let trait_name = item
                .trait_
                .as_ref()
                .and_then(|(_, path, _)| path.segments.last().map(|s| s.ident.to_string()));
            if let (Some(name), Some(ty)) = (trait_name.as_deref(), last_ident(&item.self_ty)) {
                if name == "Sizable" {
                    self.0.sizable.push(ty.clone());
                }
            }
            // Any OTHER impl of T (inherent, Widget, Renderable, …) that reads
            // its sizing makes the Sizable door live: a `layout_style`
            // delegate, a `layout_style_resolved` that starts from it, or a
            // dialog card that reads `self.sizing` for its panel rect.
            if let Some(ty) = last_ident(&item.self_ty) {
                if trait_name.as_deref() != Some("Sizable") {
                    let mut r = Reads(false);
                    for it in &item.items {
                        r.visit_impl_item(it);
                    }
                    if r.0 && !self.0.delegating.contains(&ty) {
                        self.0.delegating.push(ty);
                    }
                }
            }
            visit::visit_item_impl(self, item);
        }
    }
    let parsed = syn::parse_file(source).expect("valid Rust source in Sizable census");
    let mut v = V(SizableCensus::default());
    if !requires_test(&parsed.attrs) {
        v.visit_file(&parsed);
    }
    v.0
}

fn crate_sizable_census() -> SizableCensus {
    let mut files = Vec::new();
    collect_rs_files(&widgets_src_dir(), &mut files);
    files.retain(|file| !crate::rda_source::is_test_only_module(file));
    files.sort();
    let mut all = SizableCensus::default();
    for file in files {
        let c = sizable_census(&fs::read_to_string(&file).expect("read widget source"));
        all.sizable.extend(c.sizable);
        all.delegating.extend(c.delegating);
        all.sizing_field.extend(c.sizing_field);
        all.embedded.extend(c.embedded);
    }
    all
}

#[test]
fn every_sizable_impl_is_read_by_its_own_type() {
    let census = crate_sizable_census();
    assert!(
        census.sizable.len() >= 40,
        "internal: only {} Sizable impls found — the census misread",
        census.sizable.len()
    );
    let dead: Vec<&String> = census
        .sizable
        .iter()
        .filter(|t| !reads_sizing(&census, t, &mut Vec::new()))
        .collect();
    assert!(dead.is_empty(),
        "[U6-15] {} `impl Sizable for <T>` whose own code never reads the sizing (no \
         `Sizable::into_layout_style(self)`, no `self.sizing` outside the Sizable impl) — its `.width(..)` / `.min_height(..)` builders compile and \
         change nothing (a dead public door; delete it, or list a self-placing type in \
         SELF_PLACING_OVERLAY_CHROME):\n  {}",
        dead.len(), dead.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("\n  "));
}

/// Whether `ty`'s sizing is read: by its own code, or by the code of an embedded struct that
/// holds the sizing for it (the modal dialogs' `ModalCard`). A child widget's own sizing does not
/// count, so an embedded `Sizable` is not followed.
fn reads_sizing(census: &SizableCensus, ty: &str, visited: &mut Vec<String>) -> bool {
    if census.delegating.iter().any(|t| t == ty) {
        return true;
    }
    if visited.iter().any(|t| t == ty) {
        return false;
    }
    visited.push(ty.to_owned());
    census
        .embedded
        .iter()
        .filter(|(owner, child)| owner == ty && !census.sizable.contains(child))
        .any(|(_, child)| reads_sizing(census, child, visited))
}

#[test]
fn sizing_is_read_through_its_embedded_holder_but_not_through_a_child_widget() {
    let census = sizable_census(
        r##"
        struct Holder { sizing: LayoutStyle }
        impl Holder { fn rect(&self) -> Rect { panel_rect(&self.sizing) } }
        struct Inner { holder: Holder }
        struct Dialog { inner: Inner }
        impl Sizable for Dialog { fn sizing(&self) -> &LayoutStyle { &self.inner.holder.sizing } }
        struct Child { sizing: LayoutStyle }
        impl Sizable for Child {}
        impl Child { fn size(&self) -> Size { measure(&self.sizing) } }
        struct Dead { child: Child }
        impl Sizable for Dead {}
        "##,
    );
    assert!(reads_sizing(&census, "Dialog", &mut Vec::new()));
    assert!(!reads_sizing(&census, "Dead", &mut Vec::new()));
}

fn owns_sizing(census: &SizableCensus, ty: &str, visited: &mut Vec<String>) -> bool {
    if census.sizing_field.iter().any(|owner| owner == ty) {
        return true;
    }
    if visited.iter().any(|owner| owner == ty) {
        return false;
    }
    visited.push(ty.to_owned());
    census
        .embedded
        .iter()
        .filter(|(owner, _)| owner == ty)
        .any(|(_, child)| owns_sizing(census, child, visited))
}

#[test]
fn sizing_ownership_follows_embedded_storage_but_not_unrelated_types() {
    let census = sizable_census("struct Shared { sizing: LayoutStyle } struct Host { config: Shared } struct Empty; struct Cycle { next: Cycle }");
    assert!(owns_sizing(&census, "Host", &mut Vec::new()));
    assert!(!owns_sizing(&census, "Empty", &mut Vec::new()));
    assert!(!owns_sizing(&census, "Cycle", &mut Vec::new()));
}

#[test]
fn every_sizable_type_owns_sizing_storage() {
    let census = crate_sizable_census();
    let missing: Vec<&String> = census
        .sizable
        .iter()
        .filter(|t| !owns_sizing(&census, t, &mut Vec::new()))
        .collect();
    assert!(missing.is_empty(),
        "[U6-15] {} `impl Sizable for <T>` without owned `sizing` storage on T or an embedded struct (was a corpus-wide \
         `sizing:` substring, satisfied by any other widget's field):\n  {}",
        missing.len(), missing.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("\n  "));
}

#[test]
fn self_placing_overlay_chrome_carries_no_sizable() {
    let census = crate_sizable_census();
    let widgets = impl_widget_type_names();
    let mut found = Vec::new();
    for e in SELF_PLACING_OVERLAY_CHROME {
        if !widgets.iter().any(|w| w == e.ty) {
            found.push(format!(
                "{}: listed but no production `impl Widget for {}` exists",
                e.ty, e.ty
            ));
        }
        if census.sizable.iter().any(|t| t == e.ty) {
            found.push(format!(
                "{}: carries a dead `impl Sizable` ({})",
                e.ty, e.why
            ));
        }
        if census.sizing_field.iter().any(|t| t == e.ty) {
            found.push(format!(
                "{}: carries a dead `sizing` field ({})",
                e.ty, e.why
            ));
        }
    }
    assert!(
        found.is_empty(),
        "[U6-15] self-placing overlay chrome keeps a dead Sizable door:\n  {}",
        found.join("\n  ")
    );
}

#[test]
fn sizable_census_reads_delegates_and_own_fields() {
    let c = sizable_census(
        r##"
        struct Live { sizing: LayoutStyle }
        impl openapp_widget::Sizable for Live {}
        impl Widget for Live { fn layout_style(&self) -> LayoutStyle { openapp_widget::Sizable::into_layout_style(self) } }
        struct Card { sizing: LayoutStyle }
        impl Sizable for Card { fn sizing(&self) -> &LayoutStyle { &self.sizing } }
        impl Card { fn card(&self) -> Rect { panel_rect(&self.sizing) } }
        struct Dead { sizing: LayoutStyle }
        impl Sizable for Dead { fn sizing(&self) -> &LayoutStyle { &self.sizing } }
        impl Widget for Dead {}
        struct NoField;
        impl<T> Sizable for Generic<T> {}
        #[cfg(test)] mod fixtures { struct Fx { sizing: LayoutStyle } impl Sizable for Fx {} }
        // impl Sizable for CommentFake {}
    "##,
    );
    assert_eq!(c.sizable, ["Live", "Card", "Dead", "Generic"]);
    assert_eq!(c.delegating, ["Live", "Card"]);
    assert_eq!(c.sizing_field, ["Live", "Card", "Dead"]);
}
