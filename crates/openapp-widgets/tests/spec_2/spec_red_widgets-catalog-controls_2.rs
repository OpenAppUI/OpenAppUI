//! SPEC-RED guards for the `widgets-catalog-controls#2` audit chunk.
//!
//! Each test pins a documented-but-missing Phase 0-4 widget surface from
//! `docs/WIDGETS.md` (the cited spec for this chunk). Every finding here has
//! status `missing` — the spec'd symbol, signature, or behavior hook is
//! ABSENT from the owning source file today. Per the red-spec protocol these
//! are SOURCE-PRESENCE tests: they read the target source via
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

/// Concatenate every `.rs` file under this crate's `src/` tree. Used by the
/// IconButton retirement guards (C31/C34) to assert a symbol stays ABSENT no
/// matter which module it might reappear in.
fn read_all_src() -> String {
    fn walk(dir: &std::path::Path, out: &mut String) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                if let Ok(s) = std::fs::read_to_string(&p) {
                    out.push_str(&s);
                    out.push('\n');
                }
            }
        }
    }
    let root = format!("{}/src", env!("CARGO_MANIFEST_DIR"));
    let mut out = String::new();
    walk(std::path::Path::new(&root), &mut out);
    out
}

// ─────────────────────────────────────────────────────────────────────────
// C25 — Button::loading builder (status: missing)
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED [Phase 4.6]: Button::loading(self, impl Into<MaybeSignal<bool>>) -> Self
//           — ARCH docs/WIDGETS.md §2 L132
// scheduled in docs/build/phase4.6 (v0.1-committed basic-controls family); stays RED until built (AP#10)
#[test]
fn c25_button_loading_builder_present() {
    // WIDGETS.md §2 declares:
    //   pub fn loading(self, loading: impl Into<MaybeSignal<bool>>) -> Self;
    // Today button.rs rustdoc (L48-55) lists `loading` among the deferred
    // builder methods and no `fn loading` exists in any Button impl block.
    let src = normalize_ws(&read_src("src/button.rs"));
    assert!(
        src.contains("fn loading"),
        "WIDGETS.md §2 L132 requires `Button::loading(...)`; \
         no `fn loading` found in crates/openapp-widgets/src/button.rs"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// C26 — Button::shortcut builder (status: missing)
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED: Button::shortcut(self, shortcut: Shortcut) -> Self
//           — ARCH docs/WIDGETS.md §2 L134
#[test]
fn c26_button_shortcut_builder_present() {
    // WIDGETS.md §2 declares:
    //   pub fn shortcut(self, shortcut: Shortcut) -> Self;
    // Today no `fn shortcut` and no `Shortcut` type is referenced in
    // button.rs (rustdoc L48-55 lists `shortcut` as deferred).
    let src = normalize_ws(&read_src("src/button.rs"));
    assert!(
        src.contains("fn shortcut"),
        "WIDGETS.md §2 L134 requires `Button::shortcut(Shortcut)`; \
         no `fn shortcut` found in crates/openapp-widgets/src/button.rs"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// C27 — Button::tooltip builder (status: missing)
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED: Button::tooltip(self, text: &str) -> Self
//           — ARCH docs/WIDGETS.md §2 L135
#[test]
fn c27_button_tooltip_builder_present() {
    // WIDGETS.md §2 declares:
    //   pub fn tooltip(self, text: &str) -> Self;
    // Today no `fn tooltip` exists in any Button impl block (rustdoc
    // L48-55 lists `tooltip` as deferred).
    let src = normalize_ws(&read_src("src/button.rs"));
    assert!(
        src.contains("fn tooltip"),
        "WIDGETS.md §2 L135 requires `Button::tooltip(&str)`; \
         no `fn tooltip` found in crates/openapp-widgets/src/button.rs"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// C30 — Button :loading style hook (spinner + click disabled)
//        (status: missing — behavior)
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED [Phase 4.6]: Button `:loading` hook shows a spinner and disables click
//           — ARCH docs/WIDGETS.md §2 L151
// scheduled in docs/build/phase4.6 (v0.1-committed basic-controls family); stays RED until built (AP#10)
#[test]
fn c30_button_loading_style_hook_present() {
    // WIDGETS.md §2 "Style Hooks":
    //   :loading — shows spinner, click disabled.
    // This behavior is keyed off an internal `is_loading` state that the
    // paint body (button.rs L646-842) and handle body (L845-956) must
    // consult — a spinner draw on paint and a loading-gated short-circuit
    // in handle. Today the ONLY click-gating in handle is the `is_disabled`
    // short-circuit; there is no `is_loading` field, no `loading` paint
    // branch, and no spinner. The cheapest source-presence witness of the
    // implemented hook is an `is_loading` member feeding both bodies.
    let src = normalize_ws(&read_src("src/button.rs"));
    assert!(
        src.contains("is_loading"),
        "WIDGETS.md §2 L151 `:loading` hook (spinner + click disabled) \
         requires Button to carry/consult an `is_loading` state; \
         `is_loading` not found in crates/openapp-widgets/src/button.rs"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// C31–C34 — IconButton RETIREMENT GUARDS (P4.13 BINDING, WIDGETS.md §3)
// ─────────────────────────────────────────────────────────────────────────
//
// IconButton-the-type was RETIRED by P4.13 (BINDING): "No `IconButton` struct
// and no `icon_button()` free function ever lands" — icon-only toolbar buttons
// are spelled `Button::new(label).variant(ButtonVariant::Toolbar).icon(..)`.
// These four guards were originally "IconButton should exist" spec-red probes
// that could only stay RED-forever; they are re-anchored to the SETTLED binding
// so they turn GREEN today and RED again ONLY if the retired surface reappears
// (i.e. they now ENFORCE the retirement instead of marking it as dead red).

// C31 — the `IconButton` type stays retired (must not reappear in any module).
#[test]
fn c31_iconbutton_type_stays_retired() {
    // Scan the WHOLE src tree (not just lib.rs) so a resurrected type is caught
    // wherever it lands. Match the concrete definition tokens, not the bare word
    // `IconButton`, which legitimately appears in retirement commentary.
    let src = read_all_src();
    assert!(
        !src.contains("pub struct IconButton") && !src.contains("struct IconButton {"),
        "P4.13 BINDING (WIDGETS.md §3): IconButton was RETIRED (folded into \
         `Button::variant(ButtonVariant::Toolbar)`). A `struct IconButton` \
         reappeared in openapp-widgets/src — the retirement has regressed."
    );
}

// C32 — no `icon_button` module ever lands.
#[test]
fn c32_iconbutton_module_stays_retired() {
    let lib = normalize_ws(&read_src("src/lib.rs"));
    assert!(
        !lib.contains("mod icon_button") && !lib.contains("icon_button ::"),
        "P4.13 BINDING (WIDGETS.md §3): no `icon_button` module ever lands; \
         lib.rs must not declare or re-export one."
    );
}

// C33 — the canonical replacement surface (ButtonVariant::Toolbar + Button::icon)
//        ships. This is the POSITIVE half: icon-only toolbar buttons must have a
//        real home now that IconButton is gone.
#[test]
fn c33_icon_only_button_is_buttonvariant_toolbar() {
    let button = normalize_ws(&read_src("src/button.rs"));
    assert!(
        button.contains("pub use openapp_style::ButtonVariant;") && button.contains("fn icon"),
        "toolbar buttons retain the shared variant export and the icon builder"
    );
    let style = syn::parse_file(&read_src("../openapp-style/src/defaults.rs")).unwrap();
    let variant = style
        .items
        .iter()
        .find_map(|item| match item {
            syn::Item::Enum(item) if item.ident == "ButtonVariant" => Some(item),
            _ => None,
        })
        .expect("style owns the button variant");
    assert!(
        variant.variants.iter().any(|item| item.ident == "Toolbar"),
        "the canonical enum must provide the real Toolbar variant"
    );
}

// C34 — the `icon_button()` free fn stays retired.
#[test]
fn c34_icon_button_free_fn_stays_retired() {
    let src = read_all_src();
    assert!(
        !src.contains("pub fn icon_button"),
        "P4.13 BINDING (WIDGETS.md §3): no `icon_button()` free fn ever lands; \
         `pub fn icon_button` must not appear anywhere in openapp-widgets/src."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// C35 — ToggleButton struct exists (status: missing — type)
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED [Phase 4.6]: `pub struct ToggleButton` (v0.1-stable primitive)
//           — ARCH docs/WIDGETS.md §4 L209
// scheduled in docs/build/phase4.6 (v0.1-committed basic-controls family); stays RED until built (AP#10)
#[test]
fn c35_toggle_button_struct_present() {
    // WIDGETS.md §4 declares `pub struct ToggleButton { /* ... */ }`.
    // `ToggleButton` does not appear anywhere in the crate today. Per the
    // crate's export convention an implemented primitive is re-exported from
    // lib.rs, so the identifier `ToggleButton` will appear in lib.rs once
    // built.
    let lib = normalize_ws(&read_src("src/lib.rs"));
    assert!(
        lib.contains("ToggleButton"),
        "WIDGETS.md §4 L209 requires a public `ToggleButton` primitive \
         re-exported from the crate root; `ToggleButton` not exported in \
         crates/openapp-widgets/src/lib.rs"
    );
}
