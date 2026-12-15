//! ===========================================================================
//! **Card Z5 / A3-10** — copy-pasted private-helper dedup, SOURCE-PRESENCE audit.
//! ===========================================================================
//!
//! OWNER RULING #9 (audit 2026-09): one canonical home per helper, every copy
//! deleted, behavior byte-identical. At the 2026-09-02 audit these pure helpers
//! had been copy-pasted — and already drifted — across the widget tier:
//!
//!   * `with_opacity(Color, f32) -> Color` ×14
//!   * `contrast_of(Color) -> Color` ×7
//!   * `solid_of(&Paint) -> Option<Color>` ×6
//!   * `rect_contains(Rect, Point) -> bool` ×6 (one drifted with a redundant
//!     zero-size guard — `date_time_picker.rs`)
//!   * `finitize_length(f32) -> f32` ×2 (in `openapp-widgets`; the geo home
//!     already exists)
//!
//! Canonical homes, picked by dependency direction:
//!   * the three color/paint helpers → `openapp_paint::{with_opacity,
//!     contrast_of, solid_of}` (they operate only on `Color` / `Paint`, both
//!     defined in `openapp-paint`, which every widget already depends on);
//!   * `rect_contains` → the pre-existing `openapp_geo::Rect::contains`
//!     (half-open `[origin, origin+size)` — a zero-size rect contains no point,
//!     so the drifted explicit guard was redundant);
//!   * `finitize_length` → the pre-existing `openapp_geo::finitize_length`.
//!
//! This module is a SOURCE-PRESENCE audit (the AP#15 RED-witness idiom — it
//! walks each committed `.rs` under `openapp-widgets/src` and asserts NO line
//! DEFINES one of the retired private helpers). It is comment-blind: a
//! definition is matched only on a `trim_start`ed line START, so a tombstone
//! or doc-comment mentioning a retired helper never counts.
//!
//! ## Why RED before Z5
//!
//! Pre-dedup the walk finds 14 `fn with_opacity(`, 7 `fn contrast_of(`,
//! 6 `fn solid_of(`, 6 `fn rect_contains(`, 2 `fn finitize_length(` — each a
//! failing offender here.
//!
//! ## AP#18 revert-replay
//!
//! Restoring any single private copy re-REDs the walk — it reads the live
//! source, so a re-added `fn with_opacity(` reappears among the offenders.
//!
//! ## DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_paint::{solid_of, with_opacity, Color, Paint};
use std::fs;
use std::path::{Path, PathBuf};

/// The private free-fn helpers that must have exactly ZERO definitions left in
/// `openapp-widgets/src` — each now lives at a single canonical home.
const RETIRED_HELPERS: &[&str] = &[
    "with_opacity",
    "contrast_of",
    "solid_of",
    "rect_contains",
    "finitize_length",
];

/// `true` iff a trimmed line DEFINES a private free fn `fn <name>(` for one of
/// the retired helpers. Matched on the line START and requiring the `(`
/// immediately after the name, so `fn with_opacity_for_test(` (a distinct test
/// seam) and any doc-comment / call site never count.
fn defines_retired_helper(line: &str) -> Option<String> {
    let t = line.trim_start();
    let rest = t.strip_prefix("fn ")?;
    for name in RETIRED_HELPERS {
        if let Some(after) = rest.strip_prefix(name) {
            if after.starts_with('(') {
                return Some((*name).to_string());
            }
        }
    }
    None
}

/// Recursively collect every `.rs` file under `dir`.
fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rs(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

/// The whole crate's `src/` must define ZERO copies of the retired helpers —
/// each is deduplicated to its canonical home (OWNER RULING #9 / A3-10).
#[test]
fn no_duplicate_private_helpers_survive_in_widgets_src() {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    assert!(
        src.is_dir(),
        "expected {} to be the crate src dir",
        src.display()
    );
    let mut files = Vec::new();
    collect_rs(&src, &mut files);
    files.sort();
    assert!(
        !files.is_empty(),
        "walked {} and found no .rs files — audit is not reading source",
        src.display()
    );

    let mut offenders: Vec<String> = Vec::new();
    for path in &files {
        let Ok(text) = fs::read_to_string(path) else {
            continue;
        };
        let rel = path
            .strip_prefix(&src)
            .unwrap_or(path)
            .display()
            .to_string();
        for (i, line) in text.lines().enumerate() {
            if let Some(name) = defines_retired_helper(line) {
                offenders.push(format!("{rel}:{}  fn {name}(", i + 1));
            }
        }
    }

    assert!(
        offenders.is_empty(),
        "OWNER RULING #9 (A3-10): NO private copy of a deduplicated helper may \
         survive in openapp-widgets/src — with_opacity/contrast_of/solid_of live \
         in openapp_paint, rect_contains is openapp_geo::Rect::contains, \
         finitize_length is openapp_geo::finitize_length. Surviving copies:\n  {}",
        offenders.join("\n  ")
    );
}

/// The three color/paint helpers are reachable at their canonical home and
/// behave exactly as the deleted copies did (byte-identical fold).
#[test]
fn canonical_color_helpers_behave_identically() {
    // with_opacity: alpha scaled, clamped, rounded; RGB untouched; 1.0 identity.
    let c = Color::rgba(0x10, 0x20, 0x30, 0xFF);
    assert_eq!(with_opacity(c, 1.0), c, "opacity 1.0 is the identity");
    assert_eq!(
        with_opacity(c, 0.5),
        Color::rgba(0x10, 0x20, 0x30, 128),
        "0xFF * 0.5 rounds to 128; RGB untouched"
    );
    assert_eq!(
        with_opacity(c, 2.0),
        c,
        "opacity clamps to 1.0 (no alpha overflow)"
    );
    assert_eq!(
        with_opacity(c, -1.0),
        Color::rgba(0x10, 0x20, 0x30, 0),
        "negative opacity clamps to 0.0 → fully transparent"
    );

    assert_eq!(
        (Color::rgba(0xFF, 0xFF, 0xFF, 0xFF)).pole(),
        Color::rgba(0, 0, 0, 0xFF),
        "white → opaque black"
    );
    assert_eq!(
        (Color::rgba(0, 0, 0, 0xFF)).pole(),
        Color::rgba(0xFF, 0xFF, 0xFF, 0xFF),
        "black → opaque white"
    );

    // solid_of: Some for a solid fill, None otherwise.
    let solid = Color::rgba(1, 2, 3, 4);
    assert_eq!(solid_of(&Paint::Solid(solid)), Some(solid));
}

/// The drift decision for `rect_contains`: `date_time_picker.rs` had grown an
/// explicit `size.width > 0.0 && size.height > 0.0` zero-size guard the five
/// sibling copies lacked. The canonical `openapp_geo::Rect::contains` uses
/// half-open `[origin, origin+size)` semantics, under which a zero-size rect
/// ALREADY contains no point (`p.x >= origin.x && p.x < origin.x` is
/// impossible) — so the guard was redundant, and adopting `Rect::contains`
/// preserves the guarded behavior for every caller. This pins that invariant.
#[test]
fn zero_size_rect_contains_no_point_via_canonical() {
    use openapp_geo::{Point, Rect};

    // Zero-size rect at the origin: even its own corner is excluded.
    let zero = Rect::new(10.0, 20.0, 0.0, 0.0);
    assert!(
        !zero.contains(Point::new(10.0, 20.0)),
        "a zero-size rect contains no point — the drifted guard was redundant"
    );

    // Zero-WIDTH (nonzero height) is likewise empty along x.
    let zero_w = Rect::new(10.0, 20.0, 0.0, 5.0);
    assert!(!zero_w.contains(Point::new(10.0, 21.0)));

    // A normal rect keeps half-open membership: origin in, far corner out.
    let r = Rect::new(0.0, 0.0, 10.0, 10.0);
    assert!(r.contains(Point::new(0.0, 0.0)), "origin included");
    assert!(r.contains(Point::new(9.9, 9.9)), "interior included");
    assert!(
        !r.contains(Point::new(10.0, 10.0)),
        "far corner excluded (half-open)"
    );
}

/// **A4-14 — the per-widget `AsAnyMutForUndo` `Any`-coercion trait is retired.**
///
/// It was copy-pasted into the field widgets (`text_area` + `rich_text_area`
/// were the two survivors after the earlier funnel migration removed the other
/// three). The remaining downcast sites — `TextArea`'s multi-cursor transaction
/// bracket and `RichTextArea`'s rich-splice bracket — now coerce the bound model
/// to `&mut dyn Any` via the single crate-wide `crate::caret_edit::AsAnyMutForEdit`
/// shim (whose blanket impl over `T: TextModel` also covers every
/// `StyledTextModel`). No widget file may DEFINE its own `AsAnyMutForUndo`.
#[test]
fn no_per_widget_as_any_mut_for_undo_trait_survives() {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    collect_rs(&src, &mut files);
    files.sort();
    assert!(!files.is_empty(), "audit is not reading source");

    let mut offenders: Vec<String> = Vec::new();
    for path in &files {
        let Ok(text) = fs::read_to_string(path) else {
            continue;
        };
        let rel = path
            .strip_prefix(&src)
            .unwrap_or(path)
            .display()
            .to_string();
        for (i, line) in text.lines().enumerate() {
            let t = line.trim_start();
            // A definition, matched on the line START so a tombstone / doc
            // comment mentioning the retired trait never counts.
            if t.starts_with("trait AsAnyMutForUndo")
                || t.starts_with("pub trait AsAnyMutForUndo")
                || t.starts_with("pub(crate) trait AsAnyMutForUndo")
            {
                offenders.push(format!("{rel}:{}  {t}", i + 1));
            }
        }
    }

    assert!(
        offenders.is_empty(),
        "A4-14: NO per-widget `AsAnyMutForUndo` trait may survive in \
         openapp-widgets/src — the model->Any coercion is the single crate-wide \
         `crate::caret_edit::AsAnyMutForEdit`. Surviving copies:\n  {}",
        offenders.join("\n  ")
    );
}

/// **A4-14 — the four field widgets no longer inline the `EditTarget` literal.**
///
/// At the 2026-09-02 audit each field widget assembled the identical
/// `crate::caret_edit::EditTarget { .. }` struct literal at ~9 caret-op call
/// sites (`grep -c 'EditTarget {'` → 9 each), a byte-identical copy the
/// spell-check wave replicated per widget. Every caret op now funnels through a
/// single named builder on the widget — `edit_target(&self, caret)` (plain edit
/// / nav) and, for the two multi-line areas, `point_target(&self, caret)` (the
/// hit-test variant that folds the visual scroll / align inset). So NO caret-op
/// site may construct an `EditTarget` into a local binding: construction lives
/// ONLY inside a `*_target` builder body.
///
/// Pre-dedup the walk finds 9 `let target = crate::caret_edit::EditTarget {`
/// per widget file (36 offenders) — each a failing inline copy here. Restoring
/// any single inlined literal (AP#18) re-REDs the walk.
///
/// Comment-blind: an inline construction is matched only on a `trim_start`ed
/// line that STARTS `let <ident> = crate::caret_edit::EditTarget {`, so a
/// builder body (`crate::caret_edit::EditTarget {` with no `let` binding, or a
/// `..self.edit_target(caret)` struct update) and any doc-comment never count.
#[test]
fn no_field_widget_inlines_the_edit_target_literal() {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    collect_rs(&src, &mut files);
    files.sort();
    assert!(!files.is_empty(), "audit is not reading source");

    let mut offenders: Vec<String> = Vec::new();
    for path in &files {
        let Ok(text) = fs::read_to_string(path) else {
            continue;
        };
        let rel = path
            .strip_prefix(&src)
            .unwrap_or(path)
            .display()
            .to_string();
        for (i, line) in text.lines().enumerate() {
            let t = line.trim_start();
            // Inline construction into a local binding: `let <ident> = crate::caret_edit::EditTarget {`.
            if let Some(rest) = t.strip_prefix("let ") {
                if let Some(eq) = rest.find(" = ") {
                    let ident = &rest[..eq];
                    let value = rest[eq + 3..].trim_start();
                    if ident.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                        && !ident.is_empty()
                        && value.starts_with("crate::caret_edit::EditTarget {")
                    {
                        offenders.push(format!("{rel}:{}  {t}", i + 1));
                    }
                }
            }
        }
    }

    assert!(
        offenders.is_empty(),
        "A4-14: NO field widget may inline the `EditTarget` literal at a caret-op \
         site — construction funnels through the per-widget `edit_target` / \
         `point_target` builder so click / drag / nav / edit geometry can never \
         drift apart. Surviving inline copies:\n  {}",
        offenders.join("\n  ")
    );
}

// ===========================================================================
// w5-18 / U3-18 — the finitize policies have ONE home: openapp-geo.
// ===========================================================================
//
// The literal-name walk above sees only `openapp-widgets/src` and only the
// name `finitize_length`; renamed copies (`finite_nonneg`,
// `sanitize_flex_factor`, `finitize_width`, a second `finite_or`, the inner
// `sanitize` of the keep-+Inf policy) and copies in other crates passed it.
// This walk parses every `crates/*/src` file and flags any `f32` fn whose BODY
// has the shape of one of the three policies, whatever its name:
//   * finitize_length — NaN / ±Inf / negative → 0.0;
//   * finite_or — non-finite → the caller's fallback, finite passes;
//   * finitize_keep_inf — NaN / negative → 0.0, +Inf kept;
//   * finitize_for_clamp — NaN → the caller's fallback, ±Inf kept (for a
//     two-sided clamp, which bounds ±Inf but passes NaN through);
// plus the floor variant (non-finite → floor, finite → max(floor)), which is
// `finite_or(v, floor).max(floor)` at its call sites. Only the canonical
// definitions in openapp-geo/src/constraints.rs may carry a shape.
// RED by file:line until w5-18 lands. DO NOT delete / `#[ignore]` / weaken.

mod finitize_shapes {
    use proc_macro2::{Delimiter, TokenStream, TokenTree};
    use std::path::Path;
    use std::str::FromStr;
    use syn::visit::Visit;

    const CANONICAL: &str = "openapp-geo/src/constraints.rs";
    const CANONICAL_NAMES: &[&str] = &[
        "finitize_length",
        "finite_or",
        "finitize_keep_inf",
        "finitize_for_clamp",
    ];

    /// (policy, parameter names, body) — the shapes found in the tree at the
    /// U3-18 audit and their negated spellings.
    const SHAPES: &[(&str, &[&str], &str)] = &[
        (
            "finitize_length",
            &["v"],
            "if v.is_finite() { v.max(0.0) } else { 0.0 }",
        ),
        (
            "finitize_length",
            &["v"],
            "if v.is_finite() && v >= 0.0 { v } else { 0.0 }",
        ),
        (
            "finitize_length",
            &["v"],
            "if !v.is_finite() { 0.0 } else { v.max(0.0) }",
        ),
        (
            "finite_or",
            &["v", "f"],
            "if v.is_finite() { v } else { f }",
        ),
        (
            "finite_or",
            &["v", "f"],
            "if !v.is_finite() { f } else { v }",
        ),
        (
            "finitize_keep_inf",
            &["v"],
            "if v.is_nan() || v < 0.0 { 0.0 } else { v }",
        ),
        (
            "finitize_for_clamp",
            &["v", "f"],
            "if v.is_nan() { f } else { v }",
        ),
        (
            "finitize_for_clamp",
            &["v", "f"],
            "if !v.is_nan() { v } else { f }",
        ),
        (
            "finite_or(v, floor).max(floor)",
            &["v", "f"],
            "if v.is_finite() { v.max(f) } else { f }",
        ),
    ];

    /// Tokens with the parameters renamed by position and float literals
    /// normalised (`0.`, `0.0_f32`, `0f32` → `0.0`).
    pub fn normalise(params: &[String], body: &str) -> Vec<String> {
        fn walk(ts: TokenStream, params: &[String], out: &mut Vec<String>) {
            for tt in ts {
                match tt {
                    TokenTree::Ident(i) => {
                        let s = i.to_string();
                        out.push(
                            params
                                .iter()
                                .position(|p| *p == s)
                                .map_or(s, |n| format!("${n}")),
                        );
                    }
                    TokenTree::Punct(p) => out.push(p.as_char().to_string()),
                    TokenTree::Literal(l) => {
                        let s = l.to_string();
                        let n = s.trim_end_matches("f32").trim_end_matches('_');
                        out.push(n.parse::<f64>().map_or(s.clone(), |x| format!("{x:?}")));
                    }
                    TokenTree::Group(g) => {
                        let (o, c) = match g.delimiter() {
                            Delimiter::Parenthesis => ("(", ")"),
                            Delimiter::Brace => ("{", "}"),
                            Delimiter::Bracket => ("[", "]"),
                            Delimiter::None => ("", ""),
                        };
                        out.push(o.into());
                        walk(g.stream(), params, out);
                        out.push(c.into());
                    }
                }
            }
        }
        let mut out = Vec::new();
        walk(
            TokenStream::from_str(body).expect("lexable body"),
            params,
            &mut out,
        );
        out
    }

    /// The policy a `(f32[, f32]) -> f32` body copies, if any.
    pub fn policy(params: &[String], body: &str) -> Option<&'static str> {
        let tokens = normalise(params, body);
        SHAPES.iter().find_map(|(name, ps, shape)| {
            let ps: Vec<String> = ps.iter().map(|p| p.to_string()).collect();
            (ps.len() == params.len() && normalise(&ps, shape) == tokens).then_some(*name)
        })
    }

    struct Fns<'a> {
        text: &'a str,
        found: Vec<(usize, String, &'static str)>,
    }
    impl Fns<'_> {
        fn check(&mut self, sig: &syn::Signature, block: &syn::Block) {
            let f32_ty = |t: &syn::Type| matches!(t, syn::Type::Path(p) if p.path.is_ident("f32"));
            let mut params = Vec::new();
            for input in &sig.inputs {
                let syn::FnArg::Typed(pt) = input else { return };
                let syn::Pat::Ident(id) = &*pt.pat else {
                    return;
                };
                if !f32_ty(&pt.ty) {
                    return;
                }
                params.push(id.ident.to_string());
            }
            let returns_f32 = matches!(&sig.output, syn::ReturnType::Type(_, t) if f32_ty(t));
            if params.is_empty() || params.len() > 2 || !returns_f32 {
                return;
            }
            let (s, e) = (
                block.brace_token.span.open().end(),
                block.brace_token.span.close().start(),
            );
            let lines: Vec<&str> = self.text.lines().collect();
            let mut body = String::new();
            for l in s.line..=e.line {
                let chars: Vec<char> = lines[l - 1].chars().collect();
                let from = if l == s.line { s.column } else { 0 };
                let to = if l == e.line { e.column } else { chars.len() };
                body.extend(&chars[from.min(chars.len())..to.min(chars.len())]);
                body.push('\n');
            }
            if let Some(p) = policy(&params, &body) {
                self.found
                    .push((sig.ident.span().start().line, sig.ident.to_string(), p));
            }
        }
    }
    impl<'ast> Visit<'ast> for Fns<'_> {
        fn visit_item_fn(&mut self, f: &'ast syn::ItemFn) {
            self.check(&f.sig, &f.block);
            syn::visit::visit_item_fn(self, f);
        }
        fn visit_impl_item_fn(&mut self, f: &'ast syn::ImplItemFn) {
            self.check(&f.sig, &f.block);
            syn::visit::visit_impl_item_fn(self, f);
        }
    }

    /// Every finitize-shaped fn under `src`, as `crate/src/path:line fn name — policy`.
    pub fn copies_in(crates: &Path) -> Vec<String> {
        let mut files = Vec::new();
        for entry in std::fs::read_dir(crates).expect("crates dir").flatten() {
            super::collect_rs(&entry.path().join("src"), &mut files);
        }
        files.sort();
        assert!(
            files.len() > 300,
            "the workspace src trees are readable ({} files)",
            files.len()
        );
        let mut out = Vec::new();
        for path in &files {
            let text = std::fs::read_to_string(path).expect("readable source");
            let file = syn::parse_file(&text).unwrap_or_else(|e| {
                panic!(
                    "{}: not parseable ({e}) — the walk would skip it",
                    path.display()
                )
            });
            let mut v = Fns {
                text: &text,
                found: Vec::new(),
            };
            v.visit_file(&file);
            let rel = path
                .strip_prefix(crates)
                .unwrap_or(path)
                .to_string_lossy()
                .replace(std::path::MAIN_SEPARATOR, "/");
            for (line, name, p) in v.found {
                if rel == CANONICAL && CANONICAL_NAMES.contains(&name.as_str()) && name == p {
                    continue;
                }
                out.push(format!("{rel}:{line} fn {name} — the {p} policy"));
            }
        }
        out
    }
}

/// w5-18: no crate's `src` defines a finitize-policy body outside openapp-geo.
#[test]
fn finitize_policies_have_one_home_in_openapp_geo() {
    let crates = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let crates = crates.canonicalize().expect("crates dir");
    let copies = finitize_shapes::copies_in(&crates);
    assert!(
        copies.is_empty(),
        "{} finitize-policy copies outside openapp_geo::{{finitize_length, finite_or, \
         finitize_keep_inf, finitize_for_clamp}} (w5-18 / U3-18) — call the geo fn:\n  {}",
        copies.len(),
        copies.join("\n  ")
    );
}

/// The shape matcher's own rules: renamed parameters and literal spellings
/// still match; a body that also transforms the value does not.
#[test]
fn finitize_shape_matcher_sees_through_names_and_literals() {
    let p = |names: &[&str], body: &str| {
        finitize_shapes::policy(
            &names.iter().map(|n| n.to_string()).collect::<Vec<_>>(),
            body,
        )
    };
    assert_eq!(
        p(
            &["width"],
            "if width.is_finite() { width.max(0.0_f32) } else { 0. }"
        ),
        Some("finitize_length")
    );
    assert_eq!(
        p(&["n"], "if n.is_finite() && n >= 0.0 { n } else { 0.0 }"),
        Some("finitize_length")
    );
    assert_eq!(
        p(
            &["x", "fallback"],
            "if x.is_finite() { x } else { fallback }"
        ),
        Some("finite_or")
    );
    assert_eq!(
        p(&["v"], "if v.is_nan() || v < 0.0 { 0.0 } else { v }"),
        Some("finitize_keep_inf")
    );
    assert_eq!(
        p(
            &["v", "floor"],
            "if v.is_finite() { v.max(floor) } else { floor }"
        ),
        Some("finite_or(v, floor).max(floor)")
    );
    assert_eq!(
        p(&["w", "min"], "if w.is_nan() { min } else { w }"),
        Some("finitize_for_clamp")
    );
    assert_eq!(
        p(
            &["v", "fallback"],
            "if v.is_nan() { fallback } else { v * 2.0 }"
        ),
        None
    );
    assert_eq!(
        p(&["v"], "if v.is_finite() { v.max(0.0) * 2.0 } else { 0.0 }"),
        None
    );
}
