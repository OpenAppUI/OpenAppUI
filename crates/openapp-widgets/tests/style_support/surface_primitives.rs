//! **Which `Painter` calls PAINT A SURFACE** — derived from the `Painter`
//! trait itself, not hand-picked (card `styleable-adoption`, family 1).
//!
//! The axis roster asks "does this widget paint a surface but expose no way to
//! change it". That question is only as good as its list of painting calls,
//! and the list used to be two needles — `fill_rect` / `fill_rrect`. A widget
//! that paints its whole control out of CIRCLES escaped it entirely: Radio
//! draws its ring, its dot and its hover halo with `fill_circle` and was never
//! asked for a style axis.
//!
//! So the list is no longer a list. [`CLASSIFICATION`] classifies EVERY method
//! of the `Painter` trait, read out of `openapp-paint/src/painter.rs`, and
//! `conf_style_surface_paint_primitives` fails when the trait grows a method
//! this table does not name. A new primitive therefore cannot quietly reopen
//! the hole — it has to be classified first, in one place, with a reason.
//!
//! **Surface** is "a pixel of the widget's own stock LOOK": fills, strokes,
//! shadows and the two effect surfaces. **Not a surface** is everything whose
//! pixels are either the caller's CONTENT (a paragraph, an image), a
//! compositing or state operation that paints nothing of its own (transforms,
//! clips, layers, counters), or the frame-level clear the runtime owns.

/// How one `Painter` method relates to a widget's stock look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Primitive {
    /// Paints a pixel of the widget's own look — a widget that calls this and
    /// exposes no style axis has a look nobody can change.
    Surface,
    /// Paints no pixel of the widget's own look, with the reason it does not.
    NotSurface(&'static str),
}

/// Every `Painter` method, classified. The completeness arm reconciles this
/// table against the trait's source, so the two cannot drift.
pub(crate) const CLASSIFICATION: &[(&str, Primitive)] = &[
    // ── the surfaces ────────────────────────────────────────────────────────
    ("fill_rect", Primitive::Surface),
    ("fill_rrect", Primitive::Surface),
    ("fill_path", Primitive::Surface),
    ("fill_circle", Primitive::Surface),
    ("stroke_rect", Primitive::Surface),
    ("stroke_rrect", Primitive::Surface),
    ("stroke_path", Primitive::Surface),
    // w5-74 — a glyph the widget strokes (a chevron, a check) is its own look.
    ("stroke_glyph", Primitive::Surface),
    ("draw_shadow", Primitive::Surface),
    ("fill_rect_effect", Primitive::Surface),
    // ── content, not the widget's own look ──────────────────────────────────
    (
        "draw_paragraph",
        Primitive::NotSurface("text the caller supplied; its ink is the typography axis"),
    ),
    (
        "draw_paragraph_cached",
        Primitive::NotSurface("text the caller supplied; its ink is the typography axis"),
    ),
    (
        "draw_recorded_paragraph",
        Primitive::NotSurface("data-only recorded text; its ink is the typography axis"),
    ),
    (
        "draw_recorded_paragraph_cached",
        Primitive::NotSurface("cached data-only recorded text; its ink is the typography axis"),
    ),
    (
        "draw_image",
        Primitive::NotSurface("pixels the caller supplied (an icon, a bitmap), not stock chrome"),
    ),
    (
        "draw_image_cached",
        Primitive::NotSurface("pixels the caller supplied (an icon, a bitmap), not stock chrome"),
    ),
    // ── transform / clip / layer: no pixels of their own ────────────────────
    (
        "save",
        Primitive::NotSurface("pushes painter state; paints no pixel"),
    ),
    (
        "restore",
        Primitive::NotSurface("pops painter state; paints no pixel"),
    ),
    (
        "with_save",
        Primitive::NotSurface("brackets painter state; paints no pixel"),
    ),
    (
        "translate",
        Primitive::NotSurface("moves the coordinate system; paints no pixel"),
    ),
    (
        "scale",
        Primitive::NotSurface("scales the coordinate system; paints no pixel"),
    ),
    (
        "rotate",
        Primitive::NotSurface("rotates the coordinate system; paints no pixel"),
    ),
    (
        "concat",
        Primitive::NotSurface("composes a transform; paints no pixel"),
    ),
    (
        "clip_rect",
        Primitive::NotSurface("narrows what later calls may paint; paints no pixel itself"),
    ),
    (
        "clip_rrect",
        Primitive::NotSurface("narrows what later calls may paint; paints no pixel itself"),
    ),
    (
        "push_layer",
        Primitive::NotSurface("group opacity, composites what is already painted"),
    ),
    (
        "pop_layer",
        Primitive::NotSurface("group opacity, composites what is already painted"),
    ),
    (
        "clip_to_damage_rects",
        Primitive::NotSurface("damage clip, the runtime's"),
    ),
    // PDF semantic bounds add a document link annotation; no glyph, fill,
    // stroke, selection ink or receiving-frame pixel is painted by this call.
    (
        "annotate_link",
        Primitive::NotSurface(
            "document link metadata; annotates accepted bounds without painting pixels",
        ),
    ),
    (
        "annotate_destination",
        Primitive::NotSurface(
            "named PDF destination metadata; records a target point without painting pixels",
        ),
    ),
    (
        "annotate_destination_link",
        Primitive::NotSurface(
            "internal PDF link metadata; annotates accepted bounds without painting pixels",
        ),
    ),
    // ── frame-level: the runtime's, never a widget's look ───────────────────
    (
        "clear_active_clip",
        Primitive::NotSurface("the frame clear, called by the runtime and not by a widget"),
    ),
    (
        "target_retains_content",
        Primitive::NotSurface("target query, paints nothing"),
    ),
    // Test observers read existing owned resources and geometry without painting.
    (
        "cached_image_for_test",
        Primitive::NotSurface("test-only immutable cache observation, paints nothing"),
    ),
    (
        "native_geometry_for_test",
        Primitive::NotSurface("test-only receiving geometry observation, paints nothing"),
    ),
    (
        "glyph_count_since_frame_start",
        Primitive::NotSurface("counter, paints nothing"),
    ),
    (
        "fill_pixel_count_since_frame_start",
        Primitive::NotSurface("counter, paints nothing"),
    ),
];

/// Framework functions that paint a surface THROUGH the painter rather than
/// being painter methods themselves.
///
/// A source scan keys on the call it can SEE. When card `w3-13` routed the
/// pack-driven fills through one shared sequence, `fill_rrect` vanished from
/// those paint bodies and every source-scanning arm went blind to them at once
/// — `every_selection_painting_source_file_has_a_case` caught it by reporting
/// `button.rs` and `split_button.rs` as no longer candidates. A shared painter
/// must therefore be NAMED here, or routing a widget silently exempts it.
///
/// These are not `Painter` methods, so they are deliberately outside
/// [`CLASSIFICATION`] (which is reconciled against the painter trait); they are
/// unioned into the needles below.
pub(crate) const SURFACE_ROUTERS: &[&str] = &[
    "paint_resolved_surface(",
    "paint_styled_surface(",
    ".paint_box(",
    ".paint_box_with_border(",
    ".fill_rule(",
    "chrome.paint(",
    "panel_chrome.paint(",
    // w6-05a — the one item paint door (a row's selected band, then its
    // pointer wash): an item host naming it paints the row's surface fill.
    "paint_item(",
];

/// Painting helpers that are deliberately NOT routers, keyed `(file, fn)` with
/// the reason — the [`Primitive::NotSurface`] discipline applied one level up.
///
/// A helper belongs here when a caller naming it is NOT thereby painting a
/// surface FILL: it paints one piece of chrome that has its own single painter
/// (a shadow, a ring), or it is unreachable from widget code. Listing such a
/// helper as a router instead would widen every "does this widget paint a
/// surface" scan to things that are not surfaces.
pub(crate) const NOT_ROUTERS: &[(&str, &str, &str)] = &[
    (
        "parts.rs",
        "paint_box_sequence",
        "crate-private: THE sequence the routers delegate to. No widget source line          can name it, so no scan can miss a widget because of it.",
    ),
    (
        "surface_chrome.rs",
        "paint_shadow",
        "a shadow silhouette and its retained reach — a shadow is not a surface fill, and \
         a caller naming it has not thereby filled anything",
    ),
    (
        "surface_chrome.rs",
        "paint_outline",
        "the retained wrapper around THE outline painter: a ring outside the box, not a \
         surface fill (see `paint_outline_ring` below)",
    ),
    (
        "runtime.rs",
        "tick",
        "the frame loop itself. It reaches a fill only through the runtime's own frame \
         clear, and no widget calls it",
    ),
    (
        "surface_chrome.rs",
        "paint_outline_ring",
        "THE outline painter — a ring outside the box, not a surface fill; it has its          own single painter and its own arm (`conf_style_one_focus_ring_painter`)",
    ),
    (
        "runtime.rs",
        "paint",
        "the frame-level clear the RUNTIME owns, never a widget's look — the same          reason `clear_active_clip` is not a surface in CLASSIFICATION",
    ),
];

/// Every `pub` / `pub(crate)` fn of `openapp-widget` that takes a painter and
/// paints — directly through a [`Primitive::Surface`] call, or TRANSITIVELY by
/// calling another such helper. Returned as `(file, fn name)`.
///
/// Transitive on purpose: `paint_resolved_surface` emits no primitive of its
/// own (it delegates to `paint_box_sequence`), and a rule that only saw direct
/// calls would miss exactly the shared entry points this roster exists for.
pub(crate) fn painting_helpers() -> Vec<(String, String)> {
    let src = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../openapp-widget/src");
    let mut fns: Vec<(String, String, String)> = Vec::new();
    let mut stack = vec![src.clone()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let file = path
                    .strip_prefix(&src)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .into_owned();
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                for (name, body) in public_fns(&text) {
                    fns.push((file.clone(), name, body));
                }
            }
        }
    }
    let direct: Vec<String> = CLASSIFICATION
        .iter()
        .filter(|(_, kind)| *kind == Primitive::Surface)
        .map(|(name, _)| format!(".{name}("))
        .collect();
    let takes_painter = |body: &str| {
        let head = body.split('{').next().unwrap_or("");
        head.contains("PaintCtx") || head.contains("painter:")
    };
    let mut painting: Vec<(String, String)> = Vec::new();
    // Fixed point: seed with the direct primitive callers, then add anything
    // that calls one of them, until nothing new appears.
    loop {
        let before = painting.len();
        for (file, name, body) in &fns {
            if painting.iter().any(|(f, n)| f == file && n == name) || !takes_painter(body) {
                continue;
            }
            let calls_primitive = direct.iter().any(|n| body.contains(n.as_str()));
            let calls_helper = painting
                .iter()
                .any(|(_, n)| n != name && body.contains(&format!("{n}(")));
            if calls_primitive || calls_helper {
                painting.push((file.clone(), name.clone()));
            }
        }
        if painting.len() == before {
            break;
        }
    }
    painting.sort();
    painting
}

/// `(fn name, whole item text)` for every `pub` / `pub(crate)` fn in `src`.
fn public_fns(src: &str) -> Vec<(String, String)> {
    // The braces are counted in the one lexer's comment-blanked view (`xtask::walk`).
    let lexed = xtask::walk::lex(src).expect("source-presence input must lex");
    let code_lines: Vec<&str> = lexed.without_comments().lines().collect();
    let lines: Vec<&str> = src.lines().collect();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < lines.len() {
        let trimmed = lines[i].trim_start();
        let head = trimmed
            .strip_prefix("pub(crate) fn ")
            .or_else(|| trimmed.strip_prefix("pub fn "));
        let Some(rest) = head else {
            i += 1;
            continue;
        };
        let name: String = rest
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        let (mut depth, mut started, mut body) = (0usize, false, String::new());
        while i < lines.len() {
            let code = code_lines[i];
            depth += code.matches('{').count();
            if depth > 0 {
                started = true;
            }
            depth = depth.saturating_sub(code.matches('}').count());
            body.push_str(lines[i]);
            body.push('\n');
            i += 1;
            if started && depth == 0 {
                break;
            }
        }
        if !name.is_empty() {
            out.push((name, body));
        }
    }
    out
}

/// The call needles a source scan looks for: `.<method>(` for every method
/// classified [`Primitive::Surface`], plus the shared [`SURFACE_ROUTERS`].
pub(crate) fn surface_call_needles() -> Vec<String> {
    CLASSIFICATION
        .iter()
        .filter(|(_, kind)| *kind == Primitive::Surface)
        .map(|(name, _)| format!(".{name}("))
        .chain(SURFACE_ROUTERS.iter().map(|r| (*r).to_string()))
        .collect()
}

/// Does this production line call a surface primitive?
pub(crate) fn line_paints_a_surface(line: &str) -> bool {
    surface_call_needles()
        .iter()
        .any(|n| line.contains(n.as_str()))
}

/// Every method declared by `pub trait Painter` in openapp-paint's source.
pub(crate) fn painter_trait_methods() -> Vec<String> {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../openapp-paint/src/painter.rs");
    let src =
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    painter_methods_in(&src)
}

pub(crate) fn painter_methods_in(source: &str) -> Vec<String> {
    let file = syn::parse_file(source).expect("painter source must parse");
    let traits: Vec<_> = file
        .items
        .iter()
        .filter_map(|item| match item {
            syn::Item::Trait(item) if item.ident == "Painter" => Some(item),
            _ => None,
        })
        .collect();
    assert_eq!(
        traits.len(),
        1,
        "one public Painter trait at the module root"
    );
    traits[0]
        .items
        .iter()
        .filter_map(|item| match item {
            syn::TraitItem::Fn(method) => Some(method.sig.ident.to_string()),
            _ => None,
        })
        .collect()
}
