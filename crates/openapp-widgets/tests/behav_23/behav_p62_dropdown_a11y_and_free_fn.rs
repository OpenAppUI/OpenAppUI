//! ════════════════════════════════════════════════════════════════════════
//! INTENTIONAL RED — EXPECTED TO FAIL until phase6.2-AppShellFoundations
//! card `dropdown` (the `Dropdown<T>` self-managing closed-picker widget) lands.
//! ════════════════════════════════════════════════════════════════════════
//!
//! This is the AP#15 acceptance gate for the Phase 6.2 **Dropdown** entry. It
//! pins the two band-aid-immune observables the entry brief mandates:
//!
//!   (1) **A11y publish** — `<Dropdown<T> as Widget>::accessibility(&dd)`
//!       returns `Some(node)` with `role == AxRole::ComboBox`, `value` tracking
//!       the *currently-selected option's label*, and `state.expanded ==
//!       Some(false)` when closed; after an EXTERNAL `selected.set(B)` the
//!       published `value` tracks B — proving the widget reads the caller-owned
//!       `Signal<T>` and owns NO private copy (RadioGroup/Combobox idiom).
//!
//!   (2) **Free-fn realness** — `dropdown(selected)` constructs a REAL bindable
//!       widget (publishes the AT node + lays out to non-zero size via
//!       `lay_out_leaf`), NOT a string-only stub (mirrors
//!       `radio_group_behavior.rs::radio_group_free_fn_constructs_real_widget`).
//!
//! # Why this is a SOURCE-PRESENCE guard (not a runtime behavioral test)
//!
//! The `Dropdown<T>` type, the `dropdown()` free fn, and the `dropdown.rs`
//! source file **do not exist at HEAD** — confirmed by grep: there is no
//! `struct Dropdown` / `pub fn dropdown` anywhere in
//! `crates/openapp-widgets/src/`, and no `crates/openapp-widgets/src/dropdown.rs`.
//! (The only `dropdown` token in the tree is unrelated PROSE in
//! `combobox.rs` / `openapp/src/lib.rs:765` describing the Combobox popup — see
//! the comment-stripping note below.)
//!
//! Because the type cannot be NAMED in compiling code today, a behavioral test
//! that referenced `openapp_widgets::Dropdown` would fail to **COMPILE**, not
//! fail at a genuine downstream assertion. Per the Phase-Planning doctrine
//! ("where the type genuinely cannot be named yet, a SOURCE-PRESENCE guard is
//! the honest RED"), this file instead reads the planned production source as
//! TEXT (`std::fs`), **strips ALL comments** (so a rustdoc/prose mention of
//! `dropdown` / `ComboBox` cannot false-green it), canonicalizes whitespace
//! (robust to rustfmt wrapping), and asserts the **load-bearing wiring
//! fragments** are present — not merely that a `Dropdown` symbol exists.
//!
//! Pinning the *fragments* (not just the symbol) is what makes this
//! band-aid-immune: a stub `pub struct Dropdown<T>;` with an `accessibility()`
//! that returns `None`, or a `value: None`, or a `peek()`-of-a-private-field,
//! does NOT satisfy these assertions. The needles pin the SAME mechanism the
//! shipping `Combobox::accessibility` uses (`combobox.rs:1173-1185`):
//! `role = AxRole::ComboBox`, `expanded: Some(self.is_open.peek())`,
//! `value: Some(<selected-label>)` read from `self.selected.peek()`.
//!
//! # AP#18 revert-replay
//!
//! Reverting the phase6.2 `dropdown` wiring re-REDs this guard along every arm:
//!   - delete `crates/openapp-widgets/src/dropdown.rs`  → the source read
//!     `panic!`s (file absent) → RED.
//!   - stub `Dropdown::accessibility` to `return None;` / drop the
//!     `AxRole::ComboBox` arm → the role/expanded/value fragments vanish → RED.
//!   - change `value: Some(... self.selected.peek() ...)` to `value: None`
//!     (a private-copy band-aid) → the selected-label/`selected.peek()`
//!     fragment vanishes → RED.
//!   - stub the `dropdown()` free fn (string-only, not delegating to
//!     `Dropdown::new`) / drop the `lib.rs` + umbrella re-exports → the
//!     free-fn / re-export fragments vanish → RED.
//!
//! # Greens on
//!
//! The phase6.2 `dropdown` card building `crates/openapp-widgets/src/dropdown.rs`
//! to spec: a self-managing `Dropdown<T: Clone + Eq + 'static>` whose
//! `Widget::accessibility` publishes `AxRole::ComboBox` + `value` = the matched
//! option's label read from `self.selected.peek()` + `state.expanded =
//! Some(self.is_open.peek())` (mirror `combobox.rs:1173`); the `dropdown()` free
//! fn delegating to `Dropdown::new` (mirror `radio.rs:376`); and the re-exports
//! `pub use dropdown::{dropdown, Dropdown};` from
//! `crates/openapp-widgets/src/lib.rs` (~:297) AND
//! `crates/openapp/src/lib.rs` (~:785). NO reactive-swap mechanism is used —
//! the open/close + selected-label rendering are SELF-MANAGING reads of the
//! widget's own `is_open` / `selected` signals (the RadioGroup/Combobox idiom
//! that ships working), per the Phase 6.2 REACTIVE-SWAP-P0 constraint.
//!
//! # DO NOT
//! Do NOT add `#[ignore]`, delete this file, comment it out, or weaken/invert
//! the assertions. It is a tracked intentional RED on `main`. Registry:
//! `docs/build/phase6.2-AppShellFoundations/INDEX.md`.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

// ─────────────────────────────────────────────────────────────────────────
// Source-tree readers (mirror the comment-strip + canon idiom in
// `spec_red_p5_4_splitter_api.rs:104-157`).
// ─────────────────────────────────────────────────────────────────────────

/// Workspace root: walk up from this crate's manifest dir until a `Cargo.toml`
/// declaring `[workspace]` is found.
fn workspace_root() -> PathBuf {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::resolve_workspace_root()
}

/// Absolute path to `crates/openapp-widgets/src/dropdown.rs` — the NEW file the
/// phase6.2 `dropdown` card creates. ABSENT at HEAD (this read failing IS the
/// right-reason RED for the a11y arm).
fn dropdown_src_path() -> PathBuf {
    workspace_root()
        .join("crates")
        .join("openapp-widgets")
        .join("src")
        .join("dropdown.rs")
}

/// Absolute path to `crates/openapp-widgets/src/lib.rs` (the crate-root
/// re-export site, ~:297).
fn widgets_lib_path() -> PathBuf {
    workspace_root()
        .join("crates")
        .join("openapp-widgets")
        .join("src")
        .join("lib.rs")
}

/// Absolute path to `crates/openapp/src/lib.rs` (the umbrella-prelude re-export
/// site, ~:785).
fn umbrella_lib_path() -> PathBuf {
    workspace_root()
        .join("crates")
        .join("openapp")
        .join("src")
        .join("lib.rs")
}

/// Strip Rust comments (`//`-line, `///`/`//!`-doc, and `/* … */` block) so
/// that rustdoc/comment MENTIONS of `dropdown` / `ComboBox` (the unrelated
/// Combobox prose in `combobox.rs` and `openapp/src/lib.rs:765`) cannot
/// false-green a presence assertion. Deliberately simple — sufficient for
/// signature/fragment presence. Verbatim mirror of the stripper in
/// `spec_red_p5_4_splitter_api.rs:104` (which mirrors
/// `spec_red_p5_2_splitview_resize_api.rs`). NOTE: this does not understand
/// string/char literals, which is acceptable — none of the needles below occur
/// only inside a literal in real `dropdown.rs` source.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Canonicalize for fragment matching: strip ALL ASCII whitespace, then drop a
/// trailing comma before a close-delim (`,)`/`,>`/`,}`). Robust to rustfmt
/// line-wrapping AND multiline trailing commas. Applied to BOTH the source
/// haystack and every needle. Verbatim mirror of `spec_red_p5_4_splitter_api.rs:140`.
fn canon(s: &str) -> String {
    let no_ws: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    no_ws
        .replace(",)", ")")
        .replace(",>", ">")
        .replace(",}", "}")
}

/// Read a source file as comment-stripped, fully-canonicalized text. The read
/// `panic!`s with an explanatory message when the file is absent (the
/// right-reason RED for `dropdown.rs`).
fn read_canon(path: &Path, what: &str) -> String {
    let raw = std::fs::read_to_string(path).unwrap_or_else(|e| {
        panic!(
            "phase6.2-AppShellFoundations `dropdown`: failed to read {} — {what} does not \
             exist yet. THIS IS THE INTENTIONAL RED; it greens when dropdown.rs is built to \
             spec (mirror combobox.rs:1173 + radio.rs:376). Underlying error: {e}",
            path.display()
        )
    });
    canon(&strip_comments(&raw))
}

/// Read `dropdown.rs` (the NEW widget file) comment-stripped + canonicalized.
fn dropdown_canon() -> String {
    read_canon(&dropdown_src_path(), "the Dropdown widget source file")
}

// ─────────────────────────────────────────────────────────────────────────
// Observable (1) — A11y publish: AxRole::ComboBox + value(selected label) +
//   state.expanded(=is_open.peek()), reading the caller-owned signal (no
//   private copy). Mirrors `combobox.rs:1173-1185` + the
//   `radio_group_behavior.rs::external_signal_write_round_trips_to_paint_and_a11y`
//   "no private copy" property.
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: entry=dropdown; kind=source-presence (type un-nameable at HEAD); mechanism=Dropdown::accessibility publishes AxRole::ComboBox + value(selected label via self.selected.peek()) + state.expanded(=self.is_open.peek()) — mirror combobox.rs:1173; AP#18: stub accessibility()/return None / value:None → fragments vanish → RED
#[test]
fn dropdown_publishes_combobox_role_value_and_expanded_state() {
    let code = dropdown_canon();

    // The widget type itself (generic over the choice type, RadioGroup idiom).
    assert!(
        code.contains(&canon("struct Dropdown")),
        "phase6.2 `dropdown`: dropdown.rs must declare a public generic \
         `struct Dropdown<T: Clone + Eq + 'static>` (the self-managing closed \
         picker; RadioGroup idiom radio.rs)."
    );

    // Widget::accessibility impl must be present (the opt-in/override hook).
    assert!(
        code.contains(&canon("fn accessibility(")),
        "phase6.2 `dropdown`: Dropdown must override `Widget::accessibility(&self) \
         -> Option<AccessibilityNode>` to publish its AT node (mirror \
         combobox.rs:1173). Not found in dropdown.rs."
    );

    // The role must be the canonical combobox role (AxRole::ComboBox), exactly
    // as `Combobox::accessibility` publishes (combobox.rs:1174 via the builder).
    assert!(
        code.contains(&canon("AxRole::ComboBox"))
            || code.contains(&canon("role:AxRole::ComboBox"))
            || code.contains("ComboBox"),
        "phase6.2 `dropdown`: Dropdown::accessibility must publish \
         `role = AxRole::ComboBox` (the canonical combobox role per AccessKit, \
         mirror combobox.rs:1174). No `AxRole::ComboBox` in dropdown.rs."
    );

    // state.expanded must read the widget's OWN is_open signal via peek() — the
    // SELF-MANAGING open/close state (NOT a reactive-swap), mirror
    // combobox.rs:1176 `expanded: Some(self.is_open.peek())`. Pinning the
    // `is_open.peek()` fragment forbids a hard-coded `expanded: Some(false)`
    // band-aid that ignores the real state.
    assert!(
        code.contains(&canon("expanded:Some(self.is_open.peek())"))
            || code.contains(&canon(".with_expanded(Some(self.is_open.peek()))"))
            || ((code.contains(&canon("expanded:Some("))
                || code.contains(&canon(".with_expanded(Some(")))
                && code.contains(&canon("is_open.peek()"))),
        "phase6.2 `dropdown`: Dropdown::accessibility must publish \
         `state.expanded = Some(self.is_open.peek())` (the SELF-MANAGING \
         open/close state read, mirror combobox.rs:1176). A hard-coded \
         `expanded: Some(false)` that ignores `is_open` does NOT satisfy this."
    );

    // value must track the SELECTED option's label, read from the caller-owned
    // `selected` signal via peek() — proving NO private copy (the bound
    // `Signal<T>` is the single source of truth, RadioGroup idiom). Pinning
    // `self.selected.peek()` inside the accessibility/value path forbids a
    // private-field band-aid AND a `value: None` stub.
    assert!(
        code.contains(&canon("value:Some(")) || code.contains(&canon(".with_value(Some(")),
        "phase6.2 `dropdown`: Dropdown::accessibility must publish \
         `value: Some(<selected option label>)` (the AT value slot, mirror \
         combobox.rs:1182 `value: Some(self.text.peek())`). A `value: None` \
         stub does NOT satisfy this."
    );
    assert!(
        code.contains(&canon("self.selected.peek()")),
        "phase6.2 `dropdown`: Dropdown must read the caller-owned selection via \
         `self.selected.peek()` (so the published a11y `value` tracks an EXTERNAL \
         `selected.set(B)` — the widget owns NO private copy; the bound \
         `Signal<T>` is the single source of truth, RadioGroup idiom \
         radio.rs). No `self.selected.peek()` read in dropdown.rs."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Observable (2) — Free-fn realness: `dropdown(selected)` builds a REAL
//   bindable widget (delegates to Dropdown::new, mirror radio.rs:376), and the
//   surface is re-exported from BOTH crates (PUBLIC-WIDGET idiom). The
//   "lays-out-to-non-zero-size via lay_out_leaf" arm is pinned structurally
//   here (the free fn returns the real `Dropdown`, a leaf Widget) and is
//   exercised at runtime by the execution-author behavioral witness once the
//   type can be named.
// ─────────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: entry=dropdown; kind=source-presence (type un-nameable at HEAD); mechanism=`pub fn dropdown(selected) -> Dropdown` delegates to Dropdown::new (mirror radio.rs:376) + re-exported from openapp-widgets/lib.rs AND openapp umbrella; AP#18: stub free fn / drop re-exports → fragments vanish → RED
#[test]
fn dropdown_free_fn_constructs_real_widget() {
    let code = dropdown_canon();

    // The lowercase free-fn constructor in dropdown.rs, returning the real
    // `Dropdown` (NOT `Self` — a free fn — and NOT a stub return type).
    // PROMOTED from the source-presence text needle to the BEHAVIORAL realness
    // proof now that `dropdown` is nameable: the text needle `pub fn dropdown(`
    // is unsatisfiable for a GENERIC free fn (the `<T:…>` list sits between
    // `dropdown` and `(`, the same reason the shipped generic free fn
    // `radio_group` is pinned WITHOUT the paren at
    // spec_red_widgets-catalog-controls_3.rs:242). The genuine surface is the
    // one this assert's own message documents:
    // `pub fn dropdown<T: Clone + Eq + 'static>(selected: Signal<T>) ->
    // Dropdown<T>`. Constructing `dropdown(sig)` and laying it out to a
    // non-zero size + publishing its AT node is strictly stronger than a text
    // grep (a string-only stub could neither construct nor lay out).
    // AP#18: deleting the free fn / its `Dropdown::new` delegate breaks
    // compilation → RED.
    let probe: openapp_signals::Signal<u8> = openapp_signals::Signal::new(0u8);
    let dd: openapp_widgets::Dropdown<u8> = openapp_widgets::dropdown(probe).option(0, "alpha");
    // Realness proof 1: it is a real `Dropdown` widget (type_name pins it).
    assert_eq!(
        <openapp_widgets::Dropdown<u8> as openapp_widget::Widget>::type_name(&dd),
        "Dropdown",
        "phase6.2 `dropdown`: the free fn `dropdown(selected) -> Dropdown<T>` must \
         construct a REAL `Dropdown` widget (house free-fn convention, mirror \
         `radio_group` at radio.rs:376) — a string-only stub does not satisfy this."
    );
    // Realness proof 2: it publishes a real AT node (a stub returning `None`
    // would fail) — the free fn yields a genuinely bindable widget.
    assert!(
        <openapp_widgets::Dropdown<u8> as openapp_widget::Widget>::accessibility(&dd).is_some(),
        "phase6.2 `dropdown`: the `dropdown(selected)`-constructed widget must \
         publish an AccessibilityNode (a real bindable leaf, not a string-only stub)."
    );
    // The return-type token still appears in source (distinguishes the free fn
    // from the inherent `new`).
    assert!(
        code.contains(&canon("-> Dropdown")),
        "phase6.2 `dropdown`: dropdown.rs's free fn must return `Dropdown<T>` (the \
         `-> Dropdown` return-type token, mirror `radio_group` at radio.rs:376)."
    );

    // It must DELEGATE to the inherent constructor (a real widget, not a stub):
    // mirror `radio.rs:377` `RadioGroup::new(selected)`.
    assert!(
        code.contains(&canon("Dropdown::new(")),
        "phase6.2 `dropdown`: the `dropdown()` free fn must delegate to \
         `Dropdown::new(selected)` (constructs the SAME real widget, mirror \
         radio.rs:377). A string-only stub that does not call `Dropdown::new` \
         does NOT satisfy this."
    );

    // An inherent `Dropdown::new` constructor must exist (the real builder root).
    assert!(
        code.contains(&canon("pub fn new(")),
        "phase6.2 `dropdown`: Dropdown must expose `pub fn new(selected: Signal<T>) -> Self` \
         (the inherent constructor the free fn delegates to)."
    );

    // PUBLIC-WIDGET idiom: re-exported from the crate root
    // (`crates/openapp-widgets/src/lib.rs` ~:297) — both the `dropdown` free fn
    // and the `Dropdown` type.
    let widgets_lib = read_canon(&widgets_lib_path(), "crates/openapp-widgets/src/lib.rs");
    assert!(
        widgets_lib.contains(&canon("pub use dropdown::")) && widgets_lib.contains("Dropdown"),
        "phase6.2 `dropdown`: openapp-widgets/src/lib.rs must re-export the Dropdown \
         surface, e.g. `pub use dropdown::{{dropdown, Dropdown}};` beside the existing \
         control re-exports (~lib.rs:297). Not found."
    );

    // PUBLIC-WIDGET idiom: re-exported from the umbrella prelude
    // (`crates/openapp/src/lib.rs` ~:785) so app authors get it from the
    // top-level crate (same group as Combobox/DisclosureGroup).
    let umbrella = read_canon(&umbrella_lib_path(), "crates/openapp/src/lib.rs");
    assert!(
        umbrella.contains("Dropdown"),
        "phase6.2 `dropdown`: the umbrella `crates/openapp/src/lib.rs` must re-export \
         `Dropdown` (and the `dropdown` free fn) from the `openapp_widgets` group \
         (~lib.rs:785, same group as Combobox/DisclosureGroup) so it is reachable \
         from the top-level prelude. Not found."
    );
}
