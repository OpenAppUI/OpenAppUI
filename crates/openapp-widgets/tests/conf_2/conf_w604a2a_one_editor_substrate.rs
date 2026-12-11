//! **w6-04a2a — `openapp_widgets::editor` is born: one `PreparedEditor`, one
//! `EditDocument`, one caret mount for the four pull editors.**
//!
//! TextField, TextArea, RichTextField and RichTextArea each stored their own
//! prepared struct (`Prepared{TextField,TextArea,RichTextField,RichTextArea}`
//! — one field set under four names with drifting membership, in a
//! `RefCell<Option<_>>`), built their own ~100-line `CaretView` closure set in
//! `mount`, and carried their own caret / selection rect resolver pair (eight
//! free functions). The editors' shared home, `caret_edit.rs`, sat beside them
//! rather than under one editor module.
//!
//! The rule (w6-04a2's ruling G1): ONE `PreparedEditor` as w6-01b's
//! `PreparedGeometry<PreparedEditor>`, ONE `EditDocument` the four implement,
//! ONE resolver pair, ONE caret mount (`editor::caret::declaration`), and the shared
//! home under `editor/`, with the caret helpers (model byte, line box, glyph
//! x, arrow navigation) provided once by `EditorCore`. CodeArea and
//! RichDocArea join in w6-04a2b.
//!
//! The stage's one behaviour change (w5-189, closed into it) is witnessed by
//! `conf_w604a1_one_editor_typography::the_reading_scale_grows_each_rows_bounded_areas_measured_box`.
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken /
//! invert its assertions.

#![forbid(unsafe_code)]

const PULL_EDITORS: [&str; 4] = [
    "text_field.rs",
    "text_area.rs",
    "rich_text_field.rs",
    "rich_text_area.rs",
];

fn src_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

/// A source file with its `//` comment lines dropped (a tombstone naming a
/// deleted item is not a definition).
fn code(path: &std::path::Path) -> String {
    xtask::walk::lex(
        &std::fs::read_to_string(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display())),
    )
    .expect("source-presence input must lex")
    .without_comments()
    .lines()
    .collect::<Vec<_>>()
    .join("\n")
}

fn crate_sources() -> Vec<(String, String)> {
    fn walk(dir: &std::path::Path, root: &std::path::Path, out: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(dir).expect("read src dir") {
            let path = entry.expect("dir entry").path();
            if path.is_dir() {
                walk(&path, root, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let rel = path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .display()
                    .to_string();
                out.push((rel, code(&path)));
            }
        }
    }
    let mut out = Vec::new();
    let root = src_dir();
    walk(&root, &root, &mut out);
    out
}

#[test]
fn the_four_pull_editors_share_one_prepared_editor_one_document_and_one_caret_mount() {
    let mut findings = Vec::new();
    let sources = crate_sources();

    // (a) no per-editor prepared struct; one PreparedEditor over w6-01b's container.
    let prepared = regex_free_find(
        &sources,
        &[
            "struct PreparedTextField",
            "struct PreparedTextArea",
            "struct PreparedRichTextField",
            "struct PreparedRichTextArea",
        ],
    );
    for (file, item) in prepared {
        findings.push(format!(
            "src/{file}: declares `{item}` — the four share ONE `PreparedEditor`"
        ));
    }
    for one in [
        "struct PreparedEditor",
        "trait EditDocument",
        "PreparedGeometry<PreparedEditor>",
    ] {
        let n: usize = sources.iter().map(|(_, s)| s.matches(one).count()).sum();
        let want_exactly_one = !one.starts_with("PreparedGeometry");
        if (want_exactly_one && n != 1) || (!want_exactly_one && n == 0) {
            findings.push(format!(
                "`{one}` appears {n} times in openapp-widgets/src — {}",
                if want_exactly_one {
                    "exactly one declaration"
                } else {
                    "the prepared editor is w6-01b's `PreparedGeometry`"
                }
            ));
        }
    }

    // (b′) the four construct no CaretView; each mounts through the one caret mount.
    for file in PULL_EDITORS {
        let src = code(&src_dir().join(file));
        for built in ["CaretView::new(", "CaretView {"] {
            if src.contains(built) {
                findings.push(format!("{file}: constructs its own caret view (`{built}…`) — the four mount through `editor::caret::declaration`"));
            }
        }
        if !src.contains("editor::ime::binding(") {
            findings.push(format!("{file}: never calls `editor::ime::binding(…)` — the shared binding owns the one caret mount"));
        }
    }

    let binding = code(&src_dir().join("editor/ime.rs"));
    assert_eq!(
        binding.matches("super::caret::declaration(").count(),
        1,
        "the shared binding calls the one caret declaration exactly once"
    );

    // w5-189 (closed into this stage): no stored row height feeds layout. The
    // rows reservation and the hug measure derive the row height from the
    // cascade at layout; the paint-stamped `caret_height` cell feeds the caret
    // fallback only.
    for file in ["text_area.rs", "rich_text_area.rs"] {
        let src = code(&src_dir().join(file));
        if src.contains("fn resolved_row_box_height") {
            findings.push(format!("{file}: `fn resolved_row_box_height` — the row height reads a paint-stamped cell (w5-189)"));
        }
        for layout_fn in [
            "fn layout_style(",
            "fn layout_style_resolved(",
            "fn rows_layout_style(",
            "fn measure_context(",
            "fn row_box_height(",
        ] {
            for body in fn_bodies(&src, layout_fn) {
                if body.contains("caret_height") {
                    findings.push(format!("{file}: `{layout_fn}…` reads `caret_height` — no stored row height feeds layout (w5-189)"));
                }
            }
        }
    }

    // Ruling (A): `PreparedGeometry<PreparedEditor>` is written from the
    // editor's prepare (`set_detached`), never a bound derivation — the
    // prepare shapes through the Cell-keyed paragraph cache and stamps align /
    // scroll / caret state, so a halfway `GeometryMount::derived` would be a
    // re-architecture (a measured input on w6-01b's census / w6-04c).
    for file in PULL_EDITORS {
        if code(&src_dir().join(file)).contains("GeometryMount::derived(") {
            findings.push(format!("{file}: binds a `GeometryMount::derived` — PreparedEditor is written from prepare (ruling A)"));
        }
    }

    // One resolver pair: the eight per-editor free resolvers are gone.
    for editor in [
        "text_field",
        "text_area",
        "rich_text_field",
        "rich_text_area",
    ] {
        for kind in ["caret", "selection"] {
            let decl = format!("fn {editor}_{kind}_local_rect");
            for (file, s) in &sources {
                if s.contains(&decl) {
                    findings.push(format!("src/{file}: declares `{decl}` — ONE caret / selection resolver pair serves the four"));
                }
            }
        }
    }

    // The hand-over caret helpers (w6-04a1's): one copy each, provided by the
    // editor core the four implement — TextArea's and RichTextArea's
    // `line_box_for_model_byte` drifted (an empty-display vs an empty-model
    // guard; equal by `editor::caret`'s measured leg).
    for file in PULL_EDITORS {
        let src = code(&src_dir().join(file));
        for helper in [
            "fn caret_model_byte(",
            "fn line_box_for_model_byte(",
            "fn caret_line_box(",
            "fn caret_glyph_x(",
            "fn nav_caret(",
        ] {
            if src.contains(helper) {
                findings.push(format!("{file}: declares its own `{helper}…)` — the editor core (`EditorCore`) provides it once"));
            }
        }
        if !src.contains("EditorCore<M> for ") {
            findings.push(format!(
                "{file}: does not implement `EditorCore` — the four share one editor core"
            ));
        }
    }
    let cores: usize = sources
        .iter()
        .map(|(_, s)| s.matches("trait EditorCore").count())
        .sum();
    if cores != 1 {
        findings.push(format!("`trait EditorCore` appears {cores} times in openapp-widgets/src — exactly one declaration"));
    }

    // a1's hoisting missed one twin under another name: TextField's private
    // `fn shape(…)` was `field_paragraph_cache::shape_single_line` verbatim
    // (newline fold + an unbounded single-line layout). One copy.
    for file in PULL_EDITORS {
        if code(&src_dir().join(file)).contains("    fn shape(") {
            findings.push(format!("{file}: declares `fn shape(…)` — a single line shapes through `field_paragraph_cache::shape_single_line`"));
        }
    }

    // (d) the shared home lives under `editor/`.
    if src_dir().join("caret_edit.rs").exists() {
        findings.push(
            "src/caret_edit.rs exists — the editors' shared home is `editor/caret_edit.rs`"
                .to_owned(),
        );
    }
    if !src_dir().join("editor").join("caret_edit.rs").exists() {
        findings.push(
            "src/editor/caret_edit.rs is missing — the shared home moves under `editor/`"
                .to_owned(),
        );
    }

    assert!(
        findings.is_empty(),
        "w6-04a2a — one editor substrate for the four pull editors:\n  {}",
        findings.join("\n  ")
    );
}

/// Every `(file, needle)` whose source contains `needle`.
fn regex_free_find(
    sources: &[(String, String)],
    needles: &[&'static str],
) -> Vec<(String, &'static str)> {
    let mut out = Vec::new();
    for (file, s) in sources {
        for needle in needles {
            // `struct PreparedTextArea` must not match inside `struct PreparedTextAreaX`.
            let hit = s.match_indices(needle).any(|(i, _)| {
                !s[i + needle.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '_')
            });
            if hit {
                out.push((file.clone(), *needle));
            }
        }
    }
    out
}

/// The bodies of every fn whose signature starts with `decl` (brace-matched).
fn fn_bodies(src: &str, decl: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(i) = src[from..].find(decl) {
        let start = from + i;
        let Some(open) = src[start..].find('{') else {
            break;
        };
        let mut depth = 0usize;
        let mut end = start + open;
        for (j, c) in src[start + open..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        end = start + open + j;
                        break;
                    }
                }
                _ => {}
            }
        }
        out.push(src[start..=end].to_owned());
        from = end + 1;
    }
    out
}
