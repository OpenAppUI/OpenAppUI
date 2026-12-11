//! SPEC-RED guards for the `widgets-catalog-controls#1` audit chunk.
//!
//! Each test pins a documented-but-missing Phase 0-4 widget surface from
//! `docs/WIDGETS.md` (the cited spec for this chunk). Every finding here has
//! status `missing` — the spec'd builder method or enum type is ABSENT from
//! the owning source file today (verified by grep at authoring time). Per the
//! red-spec protocol these are SOURCE-PRESENCE tests: they read the target
//! source via
//! `std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/<rel>"))`
//! and assert the documented symbol/signature substring is present.
//!
//! Today: each `assert!` FAILS (the substring is absent → HARD-RED).
//! When the widget surface is implemented per `docs/WIDGETS.md`, the
//! substring appears in source and the test turns GREEN.
//!
//! NOTE: `CARGO_MANIFEST_DIR` here is `crates/openapp-widgets`, so the
//! relative source paths are `src/...`.

/// Read a source file under this crate's manifest dir.
fn read_src(rel: &str) -> String {
    let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("failed to read {path}: {e}"))
}

/// Collapse all ASCII whitespace runs to a single space so substring
/// matching is robust to rustfmt line-wrapping of multi-arg signatures.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Scan the whole `src/` tree (recursively) and concatenate normalized
/// contents — used for type-existence checks where the spec does not bind
/// the hosting module file.
fn read_all_src() -> String {
    fn walk(dir: &std::path::Path, out: &mut String) {
        let entries = match std::fs::read_dir(dir) {
            Ok(e) => e,
            Err(_) => return,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                if let Ok(s) = std::fs::read_to_string(&path) {
                    out.push_str(&s);
                    out.push('\n');
                }
            }
        }
    }
    let root = format!("{}/src", env!("CARGO_MANIFEST_DIR"));
    let mut out = String::new();
    walk(std::path::Path::new(&root), &mut out);
    normalize_ws(&out)
}

// ─────────────────────────────────────────────────────────────────────────
// C8 — Text::line_height builder (status: missing)
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED [Phase 2]: Text::line_height(self, h: f32) -> Self — ARCH docs/WIDGETS.md §1 L82
#[test]
fn c8_text_line_height_builder_present() {
    // WIDGETS.md §1 declares `line_height` on Text. The capability is the
    // SHARED `Styled::line_height` (openapp-widget/src/styled.rs): Text opts in
    // with `impl Styleable for Text`, and must NOT carry an inherent copy (it would
    // shadow the trait method — owner ruling: no informal style builders).
    let text_src = normalize_ws(&read_src("src/text.rs"));
    let styled_src = normalize_ws(&read_src("../openapp-widget/src/styled.rs"));
    assert!(
        text_src.contains("impl Styleable for Text"),
        "WIDGETS.md §1 requires `line_height` on Text; Text must `impl Styled`"
    );
    assert!(
        styled_src.contains("fn line_height"),
        "`Styled` must provide `fn line_height` (openapp-widget/src/styled.rs)"
    );
    assert!(
        !text_src.contains("pub fn line_height("),
        "text.rs re-grew an inherent `pub fn line_height(` — it shadows `Styled::line_height`"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// C9 — Text::selectable builder (status: missing)
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED [Phase 2]: Text::selectable(self, selectable: bool) -> Self — ARCH docs/WIDGETS.md §1 L83
#[test]
fn c9_text_selectable_builder_present() {
    // WIDGETS.md §1 declares:
    //   pub fn selectable(self, selectable: bool) -> Self;
    // Today text.rs rustdoc (L9-11) lists `selectable` as deferred to Phase 2;
    // no `fn selectable` exists in the file.
    let src = normalize_ws(&read_src("src/text.rs"));
    assert!(
        src.contains("fn selectable"),
        "WIDGETS.md §1 L83 requires `Text::selectable(self, selectable: bool) -> Self`; \
         no `fn selectable` found in crates/openapp-widgets/src/text.rs"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// C10 — Text::max_lines builder (status: missing)
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED [Phase 2]: Text::max_lines(self, n: usize) -> Self — ARCH docs/WIDGETS.md §1 L84
#[test]
fn c10_text_max_lines_builder_present() {
    // WIDGETS.md §1 declares:
    //   pub fn max_lines(self, n: usize) -> Self;
    // Today text.rs rustdoc (L9-11) lists `max_lines` as deferred to Phase 2;
    // no `fn max_lines` exists in the file.
    let src = normalize_ws(&read_src("src/text.rs"));
    assert!(
        src.contains("fn max_lines"),
        "WIDGETS.md §1 L84 requires `Text::max_lines(self, n: usize) -> Self`; \
         no `fn max_lines` found in crates/openapp-widgets/src/text.rs"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// C11 — Text::truncation builder + TruncationMode enum (status: missing)
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED [Phase 2]: Text::truncation(self, mode: TruncationMode) -> Self — ARCH docs/WIDGETS.md §1 L85
#[test]
fn c11_text_truncation_builder_present() {
    // WIDGETS.md §1 declares:
    //   pub fn truncation(self, mode: TruncationMode) -> Self;
    // (used in the §1 example via `.truncation(TruncationMode::Ellipsis)`).
    // Today text.rs rustdoc (L9-11) lists `truncation` as deferred to Phase 2;
    // neither `fn truncation` nor a `TruncationMode` type exists in the crate.
    let src = normalize_ws(&read_src("src/text.rs"));
    assert!(
        src.contains("fn truncation"),
        "WIDGETS.md §1 L85 requires `Text::truncation(self, mode: TruncationMode) -> Self`; \
         no `fn truncation` found in crates/openapp-widgets/src/text.rs"
    );
}

// SPEC-RED [Phase 2]: enum `TruncationMode` exists — ARCH docs/WIDGETS.md §1 L85/L102
#[test]
fn c11_truncation_mode_enum_present() {
    // The `truncation()` builder takes a `TruncationMode`, and the §1 example
    // names `TruncationMode::Ellipsis`. No `TruncationMode` definition exists
    // anywhere under crates/openapp-widgets/src today. Scan the whole src tree
    // for the enum definition to be robust to whichever module hosts it.
    let all = read_all_src();
    assert!(
        all.contains("enum TruncationMode"),
        "WIDGETS.md §1 L85 requires a `TruncationMode` enum backing \
         `Text::truncation(..)`; no `enum TruncationMode` found anywhere in \
         crates/openapp-widgets/src"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// C17 — Button::icon builder (status: missing)
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED [Phase 4]: Button::icon(self, icon: Icon) -> Self — ARCH docs/WIDGETS.md §2 L125
#[test]
fn c17_button_icon_builder_present() {
    // WIDGETS.md §2 declares:
    //   pub fn icon(self, icon: Icon) -> Self;
    // Today button.rs module rustdoc (L48-55) states 'No icon ... builder
    // methods' and no `fn icon` exists in any Button impl block.
    let src = normalize_ws(&read_src("src/button.rs"));
    assert!(
        src.contains("fn icon"),
        "WIDGETS.md §2 L125 requires `Button::icon(self, icon: Icon) -> Self`; \
         no `fn icon` found in crates/openapp-widgets/src/button.rs"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// C18 — Button::icon_position builder (status: missing)
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED [Phase 4]: Button::icon_position(self, pos: IconPosition) -> Self — ARCH docs/WIDGETS.md §2 L126
#[test]
fn c18_button_icon_position_builder_present() {
    // WIDGETS.md §2 declares:
    //   pub fn icon_position(self, pos: IconPosition) -> Self;  // Leading, Trailing
    // Today no `fn icon_position` exists in button.rs (rustdoc L48-55 lists it
    // among the deferred methods).
    let src = normalize_ws(&read_src("src/button.rs"));
    assert!(
        src.contains("fn icon_position"),
        "WIDGETS.md §2 L126 requires `Button::icon_position(self, pos: IconPosition) -> Self`; \
         no `fn icon_position` found in crates/openapp-widgets/src/button.rs"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// C19 — IconPosition enum with Leading/Trailing (status: missing)
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED [Phase 4]: enum `IconPosition { Leading, Trailing }` — ARCH docs/WIDGETS.md §2 L126
#[test]
fn c19_icon_position_enum_present() {
    // WIDGETS.md §2 L126 documents `IconPosition` with variants Leading and
    // Trailing (the inline comment `// Leading, Trailing`). No `IconPosition`
    // type exists anywhere under crates/openapp-widgets/src today. Scan the
    // whole src tree for the enum definition.
    let all = read_all_src();
    assert!(
        all.contains("enum IconPosition"),
        "WIDGETS.md §2 L126 requires an `IconPosition` enum (Leading, Trailing) \
         backing `Button::icon_position(..)`; no `enum IconPosition` found \
         anywhere in crates/openapp-widgets/src"
    );
}

// SPEC-RED [Phase 4]: IconPosition variants Leading + Trailing — ARCH docs/WIDGETS.md §2 L126
#[test]
fn c19_icon_position_variants_present() {
    // Beyond the enum existing, §2 L126 binds its two variants by name. Bare
    // `Leading`/`Trailing` already occur in the crate (BadgePosition,
    // ChevronPosition), so we require the *qualified* forms that only exist
    // once `IconPosition` is defined with the documented variants: either an
    // `IconPosition::Leading` reference or a `Leading,`/`Trailing,` variant
    // line co-located with the `enum IconPosition` definition. Today there is
    // no `IconPosition::Leading` / `IconPosition::Trailing` anywhere.
    let all = read_all_src();
    assert!(
        all.contains("IconPosition::Leading") && all.contains("IconPosition::Trailing"),
        "WIDGETS.md §2 L126 requires `IconPosition` variants `Leading` and \
         `Trailing` (qualified `IconPosition::Leading`/`IconPosition::Trailing`); \
         absent from crates/openapp-widgets/src"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// C22 — Button::size builder (status: missing)
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED [Phase 4]: Button::size(self, size: ControlSize) -> Self — ARCH docs/WIDGETS.md §2 L129
#[test]
fn c22_button_size_builder_present() {
    // WIDGETS.md §2 declares:
    //   pub fn size(self, size: ControlSize) -> Self;  // Small, Medium, Large
    // Today no `fn size` exists in any Button impl block (rustdoc L48-55 lists
    // `size` among the deferred methods).
    let src = normalize_ws(&read_src("src/button.rs"));
    assert!(
        src.contains("fn size"),
        "WIDGETS.md §2 L129 requires `Button::size(self, size: ControlSize) -> Self`; \
         no `fn size` found in crates/openapp-widgets/src/button.rs"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// C23 — ControlSize enum with Small/Medium/Large (status: missing)
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED [Phase 4]: enum `ControlSize { Small, Medium, Large }` — ARCH docs/WIDGETS.md §2 L129
#[test]
fn c23_button_size_enum_present() {
    let source = read_src("../openapp-style/src/defaults.rs");
    let widget = normalize_ws(&read_src("src/button.rs"));
    assert!(
        source.contains("pub enum ControlSize"),
        "style owns the semantic size enum"
    );
    assert!(
        widget.contains("use openapp_style::ControlSize;"),
        "the button takes the identical size type"
    );
    assert!(
        !widget.contains("pub enum ControlSize"),
        "widget must not mirror the style enum"
    );
}

// SPEC-RED [Phase 4]: ControlSize variants Small + Medium + Large — ARCH docs/WIDGETS.md §2 L129
#[test]
fn c23_button_size_variants_present() {
    let source = syn::parse_file(&read_src("../openapp-style/src/defaults.rs")).unwrap();
    let variants: Vec<_> = source
        .items
        .iter()
        .find_map(|item| match item {
            syn::Item::Enum(item) if item.ident == "ControlSize" => Some(
                item.variants
                    .iter()
                    .map(|variant| variant.ident.to_string())
                    .collect(),
            ),
            _ => None,
        })
        .expect("style must define ControlSize");
    assert_eq!(
        variants,
        ["Small", "Medium", "Large"],
        "inspect the canonical enum, never doc-comment mentions"
    );
}
