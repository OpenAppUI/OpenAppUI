//! INTENTIONAL RED — phase5.8-StyleCascade entry "node-opacity-channel".
//!
//! EXPECTED TO FAIL until phase5.8-StyleCascade <node-opacity-channel card>.
//!
//! ## What this witnesses
//! Phase 5.8 introduces a per-node group-opacity composite bracket in the
//! runtime paint walk. Per the investigation (docs/build/phase5.8-StyleCascade/
//! INVESTIGATION.md) the runtime resolves each node's opacity from
//! `cascade(parent, widget.style_override().unwrap_or_default()).opacity` and brackets
//! the body + child recursion in push_layer/pop_layer. BUT today
//! `cascade.rs:86` does `opacity: local.opacity.unwrap_or(1.0)` and NO concrete
//! production widget overrides `Widget::style_override()` — every node resolves to
//! opacity==1.0, so the composite bracket would be a permanent no-op. SOMETHING
//! must declare a node's group opacity.
//!
//! The CHOSEN channel for THIS card is a `Container::opacity(f32)` builder that
//! surfaces its opacity through an EXISTING `Widget::style_override()` trait override
//! (NOT a new trait reader, NOT a broad style() migration). With it landed,
//! `container().opacity(0.5).style_override()` returns `Some(Style{opacity:Some(0.5)})`,
//! so `cascade(..).opacity == 0.5` and the runtime bracket fires with 0.5.
//!
//! ## Why RED today (the gap)
//! `crates/openapp-widgets/src/container.rs` ships NEITHER half of the channel:
//!   - GAP A — no `pub fn opacity(mut self, opacity: f32) -> Self` builder
//!     (confirmed: zero `opacity` token anywhere in container.rs today).
//!   - GAP B — no `fn style_override(&self) -> Option<&Style>` override inside
//!     `impl Widget for Container` (container.rs:555–636; confirmed: zero
//!     `fn style` token anywhere in container.rs today). The crate's only
//!     `fn style` methods are BUILDERS `pub fn style(mut self, style: Style)
//!     -> Self` on other widgets (button.rs:549, text_field.rs:568, …); the
//!     trait override exists nowhere in `openapp-widgets/src`.
//! Container's `impl Widget` block currently ships only `children`,
//! `type_name`, `taffy_style_contribution`, `register_children`, etc.
//!
//! ## Why this is the load-bearing, band-aid-immune RED (AP#15)
//! This is a NET-NEW ABSENT public API — you cannot call a nonexistent symbol
//! in compiling code, so the house AP#15 idiom for an absent net-new API is the
//! SOURCE-PRESENCE assert: read `src/container.rs`, STRIP line-comments (drop
//! every line whose trimmed text starts with `//`, so a doc-comment mentioning
//! the signature cannot false-green it), normalize whitespace, then assert the
//! FULL spec'd signatures are present in REAL CODE. A band-aid that merely
//! documents the intent in a comment is stripped away before the assert. The
//! `style()` half is checked INSIDE the isolated `impl Widget for Container`
//! block, so a same-named consuming BUILDER (`fn style(mut self, …)`) elsewhere
//! in the file cannot satisfy it — only the genuine trait override does.
//!
//! It greens on THIS card ALONE (no dependency needed): the card adds the
//! builder + the trait override to container.rs. The downstream opacity-
//! composite card then consumes the channel, but that card is not required for
//! this witness to flip GREEN.
//!
//! ## AP#18 revert-replay
//! After the card lands GREEN, removing the `fn style_override(&self) -> Option<&Style>`
//! override (or the `pub fn opacity(..)` builder) from container.rs re-REDs the
//! corresponding assert here — the witness tracks the genuine wiring, not a
//! proxy.
//!
//! ## DO NOT delete / DO NOT `#[ignore]` this test.
//! Per docs/build/WORKFLOW_PLANNING_GUIDE.md ("RED tests on main are the
//! point"): this RED is committed to `main` UN-`#[ignore]`'d and STAYS RED
//! until the execution phase lands the production wiring. Do NOT add
//! `#[ignore]`, comment it out, weaken/invert the assertion, or "fix" the RED
//! by editing the test. Flip it GREEN only by landing the real channel in
//! `crates/openapp-widgets/src/container.rs`.
//!
//! Registry: docs/build/phase5.8-StyleCascade/INDEX.md (RED-test registry).
//! Gap: crates/openapp-widgets/src/container.rs (struct @73, Container::new
//! @163, import @41, impl Widget for Container @555–636).

/// Read a source file under this crate's manifest dir (`crates/openapp-widgets`).
fn read_src(rel: &str) -> String {
    let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("failed to read {path}: {e}"))
}

/// Drop every full-line `//` comment (line whose TRIMMED text starts with
/// `//`). This defeats the doc-comment / `//`-comment false-green: a comment
/// mentioning the spec'd signature must NOT satisfy a source-presence assert —
/// only real code may. (Trailing `// …` comments after code on the same line
/// are left intact; they cannot manufacture a whole signature substring.)
fn strip_line_comments(s: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(s)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse all ASCII whitespace runs to a single space so substring matching
/// is robust to rustfmt line-wrapping of multi-arg / multi-line signatures.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Source of `src/container.rs` with full-line comments stripped and whitespace
/// normalized — the canonical form every assert below matches against.
fn container_code() -> String {
    normalize_ws(&strip_line_comments(&read_src("src/container.rs")))
}

/// Isolate the `impl Widget for Container { … }` block body from the
/// comment-stripped source via brace matching, so the `style()` assert can be
/// scoped to the TRAIT-OVERRIDE block and a same-named consuming builder
/// elsewhere in the file cannot false-green it. Returns the brace-balanced
/// block text (header + body) with comments stripped, or `None` if the block
/// header is absent. (Char-counting `{`/`}` is sufficient here: full-line
/// comments — the only place a stray brace could hide — were already removed,
/// and container.rs uses no brace-bearing string/char literals.)
fn impl_widget_for_container_block() -> Option<String> {
    let stripped = strip_line_comments(&read_src("src/container.rs"));
    let header = "impl Widget for Container";
    let start = stripped.find(header)?;
    let rest = &stripped[start..];
    let open_rel = rest.find('{')?;
    let mut depth = 0i32;
    let bytes = rest.as_bytes();
    let mut end_rel = None;
    for (i, &b) in bytes.iter().enumerate().skip(open_rel) {
        match b {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    end_rel = Some(i + 1);
                    break;
                }
            }
            _ => {}
        }
    }
    let end_rel = end_rel?;
    Some(normalize_ws(&rest[..end_rel]))
}

// ─────────────────────────────────────────────────────────────────────────
// GAP A — Container::opacity(mut self, opacity: f32) -> Self builder
// ─────────────────────────────────────────────────────────────────────────

/// SPEC-RED: `pub fn opacity(mut self, opacity: f32) -> Self` on `Container`.
///
/// The node-opacity channel needs a way to DECLARE a node's group opacity.
/// This card adds the builder (mirroring `Image::opacity`, image.rs:208):
/// clamp to `[0.0, 1.0]`, set `self.style.opacity = Some(clamped)`. Today the
/// builder is ABSENT (zero `opacity` token in container.rs) → the FULL
/// normalized signature substring is missing → RED.
///
/// Band-aid immunity: full-line comments are stripped before matching, so a
/// rustdoc line spelling out the signature cannot green this.
///
/// Re-pointed by card `container-opacity`: the declaring channel is now the
/// ordinary `Styled::opacity` PROPERTY (reactive `impl Into<MaybeSignal<f32>>`),
/// written into Container's `StyleProps` — `impl Styleable for Container` — and the
/// inherent build-time `opacity(f32)` builder that shadowed it must not return.
#[test]
fn gap_a_container_opacity_builder_present() {
    let code = container_code();
    assert!(
        code.contains("impl Styleable for Container"),
        "node-opacity-channel: a Container declares its group opacity through the \
         `Styled::opacity` property, which requires `impl Styleable for Container` in \
         REAL CODE in crates/openapp-widgets/src/container.rs (comments stripped)."
    );
    assert!(
        !code.contains("pub fn opacity("),
        "node-opacity-channel: an inherent `Container::opacity` builder shadows the \
         reactive `Styled::opacity` property (card `container-opacity` deleted it); \
         crates/openapp-widgets/src/container.rs declares one again."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// GAP B — fn style_override(&self) -> Option<&Style> override on impl Widget for Container
// ─────────────────────────────────────────────────────────────────────────

/// SPEC-RED: `fn style_override(&self) -> Option<&Style>` override INSIDE
/// `impl Widget for Container`.
///
/// The runtime per-node resolver reads `widget.style_override().unwrap_or_default()`
/// (runtime.rs paint_subtree → `cascade(parent, …)`). The trait default
/// (openapp-widget/src/widget.rs:106) returns `None`, so a Container's opacity
/// never reaches the cascade unless Container OVERRIDES `Widget::style_override()` to
/// return a borrow of its stored `Style` (precedent: StyledLeaf at
/// openapp-widget/tests/seam_style_cursor_opt_in.rs:116–120). Today no such
/// override exists in container.rs (zero `fn style` token) → RED.
///
/// Band-aid immunity #1: full-line comments are stripped before matching.
/// Band-aid immunity #2: the assert is scoped to the brace-isolated
/// `impl Widget for Container` block, so the crate-wide consuming BUILDER
/// pattern `pub fn style(mut self, style: Style) -> Self` (button.rs:549 et al.)
/// cannot satisfy it — only the genuine `&self`-borrow trait override does.
///
/// Re-pointed by card `container-opacity`: the runtime reads a node's group
/// opacity from the node's OWN `StyleProps` — `Widget::style_properties()` — so
/// Container must surface its property storage there, and the retired
/// `style_override` `Style`-overlay channel must not come back.
#[test]
fn gap_b_container_style_trait_override_present() {
    let block = impl_widget_for_container_block().unwrap_or_else(|| {
        panic!(
            "`impl Widget for Container` block not found in \
             crates/openapp-widgets/src/container.rs — the witness cannot scope \
             the style_properties() assert; investigate before treating this as the RED."
        )
    });
    assert!(
        block.contains("fn style_properties(&self) -> Option<&openapp_widget::StyleProps>")
            && block.contains("self.slots.base.as_ref()"),
        "node-opacity-channel: Container must surface its `StyleProps` (where \
         `Styled::opacity` writes the group opacity) through \
         `fn style_properties(&self)` returning `self.slots.base.as_ref()` INSIDE \
         `impl Widget for Container`; not found (comments stripped, block \
         brace-isolated)."
    );
    assert!(
        !block.contains("fn style_override("),
        "node-opacity-channel: the `style_override` Style-overlay channel is retired \
         (card `container-opacity`); `impl Widget for Container` declares one again."
    );
}
