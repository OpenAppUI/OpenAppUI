//! INTENTIONAL RED — EXPECTED TO FAIL until phase6.2-AppShellFoundations p62-dropdown.
//!
//! SOURCE-PRESENCE guard pinning the production mechanisms of the
//! documented-but-unbuilt `Dropdown<T>` self-managing closed picker widget
//! (NEW file `crates/openapp-widgets/src/dropdown.rs`, re-exported from
//! `crates/openapp-widgets/src/lib.rs` beside `radio`/`combobox` and from the
//! `openapp` umbrella prelude `crates/openapp/src/lib.rs`).
//!
//! # Why RED today
//! The `Dropdown` widget is ABSENT at base ref `8c0b5cb9`:
//!   - `crates/openapp-widgets/src/dropdown.rs` DOES NOT EXIST (verified: `ls`
//!     of `crates/openapp-widgets/src/` has no `dropdown.rs`; the string
//!     "dropdown" appears ONLY in `combobox.rs` prose/`build_dropdown_popup`
//!     internals, NOT as a standalone `Dropdown` widget).
//!   - no `pub struct Dropdown` / `pub fn dropdown` anywhere under
//!     `crates/openapp-widgets/src/` (verified: `grep -rn 'struct Dropdown'
//!     crates/openapp-widgets/src/` is empty).
//!   - no `pub use dropdown::` re-export in `crates/openapp-widgets/src/lib.rs`
//!     (the controls re-exports stop at `radio`/`segmented_control`/`combobox`),
//!     and no `Dropdown` in the `openapp` umbrella prelude
//!     (`crates/openapp/src/lib.rs:785` group lists `Combobox, ComboboxBody,
//!     DisclosureGroup, ...` — no `Dropdown`).
//!
//! # Why SOURCE-PRESENCE, not (yet) BEHAVIORAL
//! `Dropdown<T>`, `DropdownBody<T>`, and the free fn `dropdown(...)` are ABSENT,
//! so a COMPILING behavioral RED is impossible: referencing `dropdown(sig)` /
//! `Dropdown::<T>::new(..)` in test code would be a COMPILE error (E0433
//! unresolved import), NOT a right-reason runtime RED. Per the ABSENT-API
//! witness idiom (precedent:
//! `crates/openapp-widgets/tests/spec_3/spec_red_p61_stack_api.rs`,
//! `crates/openapp-widgets/tests/spec_red_p5_4_splitter_api.rs`,
//! `crates/openapp-widget/tests/spec_2/spec_red_arch-s3-interaction-primitives.rs`),
//! this guard reads the target source as TEXT via `std::fs`, STRIPS comments
//! (so rustdoc MENTIONS of `selected`/`set`/`get`/`on_change` cannot
//! false-green), strips ALL whitespace (robust to rustfmt punctuation spacing +
//! multiline trailing commas), and asserts the EXACT spec'd production
//! mechanisms are present. The file references no crate symbols (only
//! `std::fs` + `env!("CARGO_MANIFEST_DIR")`), so it COMPILES today and FAILS
//! today: the read of the absent `dropdown.rs` is DEFENSIVE
//! (`unwrap_or_default` → `""`, never a `.expect()`/`panic!`), so each presence
//! `assert!` fires at its OWN genuine source-presence claim with a clear,
//! gap-naming message — NOT a compile/setup/missing-file panic.
//!
//! ## The two pinned production mechanisms (A + B)
//! These are the SAME two the band-aid-immune BEHAVIORAL witness asserts once
//! the type exists; pinning their source presence is the honest greenfield
//! proxy for them:
//!
//!   - **(B) SELECTION WRITE + on_change + T:Eq no-op gate** — `Dropdown::select`
//!     (or `DropdownBody`'s row-select funnel) must `self.selected.set(value)`
//!     (the AP#18-load-bearing single-source-of-truth write) AND invoke
//!     `on_change(&value)`, gated by a `self.selected.peek() == ... { return; }`
//!     re-select no-op (verbatim RadioGroup idiom `radio.rs:296-310`). The
//!     behavioral witness drives a select of option B through that production
//!     `select()` path and asserts `sig.peek() == B` + an `on_change` spy
//!     `Rc<RefCell<Vec<T>>>` recorded exactly `[B]`, then re-selects B and
//!     asserts `sig == B` with the spy unchanged (the `T: Eq` gate).
//!
//!   - **(A) CLOSED-TRIGGER LABEL reads `selected.get()`** — `Dropdown::paint`
//!     must read the bound selection via the SUBSCRIBING `self.selected.get()`
//!     and emit the matching option's label paragraph
//!     (`ctx.painter.draw_paragraph(...)`) on the CLOSED trigger. The behavioral
//!     witness paints the closed trigger with `sig = B` into a `MockPainter`
//!     (`common::paint_into_mock`) and asserts a `PaintCall::DrawParagraph`
//!     exists whose `paragraph_intrinsic_size().width` matches option B's label
//!     width (NOT option A's) — proving paint reads `selected.get()` and renders
//!     the SELECTED option's label. (`MockPainter` does not capture the text
//!     string; `intrinsic_size.width` is the text-dependent proxy, per
//!     `crates/openapp-paint/src/test_support/mock.rs:74-79` / `:125-128`.
//!     Distinguishable labels — e.g. `"a"` vs `"bbbbbbbbbb"` — give distinct
//!     `max_intrinsic_width()` widths, per `paragraph.rs:684-695`.)
//!
//! Reverting EITHER the `selected.set(value)` write OR the `selected.get()`
//! label read re-REDs the behavioral witness (AP#18, below).
//!
//! # Greenability trace (planned wiring → witness observable)
//! Card p62-dropdown builds `dropdown.rs`: `Dropdown<T: Clone + Eq + 'static>`
//! (a self-managing closed picker — NOT a reactive-swap node) + `DropdownBody<T>`
//! (the popup-content selectable list). `selected: Signal<T>` is the
//! caller-owned single source of truth (RadioGroup idiom `radio.rs`); an
//! internal `is_open: Signal<bool>` drives open/close.
//!   - (A) `Dropdown::paint` reads `selected.get()` and emits the matching
//!     option's `draw_paragraph` on the closed trigger → observable via the
//!     `MockPainter` `DrawParagraph` intrinsic-width.
//!   - (B) `DropdownBody` row-click + `Dropdown` keyboard activation route
//!     through `select()` = `selected.set(value)` + `on_change(&value)` +
//!     `is_open.set(false)`, with the `T: Eq` no-op gate (verbatim
//!     `radio.rs:296`).
//!   - (C) open/close: `Dropdown::handle` MouseDown → `is_open.set(true)` +
//!     `ctx.mount_popup(Popup<DropdownBody<T>>)` (the Combobox idiom
//!     `combobox.rs:995-998` via `popup.rs` / `event.rs`); `on_dismiss` flips
//!     `is_open` false. **No reactive-swap mechanism** anywhere — selection- and
//!     open-state-driven rendering is SELF-MANAGING (the widget reads its own
//!     state Signal in its own paint/layout), per the REACTIVE-SWAP P0 caveat
//!     (the `finalize(queue)` enqueuer is DEAD on the prod mount path).
//!   - a11y: `Dropdown::accessibility` → `AxRole::ComboBox` + value(selected
//!     label) + expanded; `DropdownBody` → `ListBox` when open.
//!   - export: `pub use dropdown::{dropdown, Dropdown, DropdownBody};` in
//!     `crates/openapp-widgets/src/lib.rs` (beside `pub use radio::...` @ ~:420)
//!     + the `openapp` umbrella group `crates/openapp/src/lib.rs:785` AND the
//!     umbrella PRELUDE (`pub mod prelude` @ `crates/openapp/src/lib.rs:1390`)
//!     so `use openapp::prelude::*;` (the AP#11 consumer
//!     `examples/widget-showcase/src/lib.rs:90`) reaches `dropdown`/`Dropdown`.
//!     The dedicated guard `dropdown_reachable_from_umbrella_prelude` (added by
//!     Council #1 run-2, public-API lens) extracts ONLY the `pub mod prelude`
//!     block body so a TOP-LEVEL-ONLY re-export cannot false-green prelude
//!     reachability.
//!   - free fn: `pub fn dropdown<T>(selected: Signal<T>) -> Dropdown<T>` (the
//!     RadioGroup idiom `radio.rs:376`).
//!
//! # AP#18 revert-replay
//! Reverting the phase6.2 Dropdown wiring (deleting `dropdown.rs` / its
//! re-export) MUST re-RED this guard: with `dropdown.rs` gone the defensive read
//! returns `""` so the `pub struct Dropdown` / `selected.set` / `selected.get` /
//! `on_change` / re-select-no-op assertions all fail again; dropping the
//! `pub use dropdown::` line re-REDs the re-export assertion. Per the EXECUTION
//! behavioral observable (authored AT EXECUTION once the type exists): reverting
//! the `self.selected.set(value)` write in `Dropdown::select` re-REDs the
//! selection-write + on_change spy arm; reverting the `self.selected.get()` read
//! in `Dropdown::paint` (e.g. painting option 0's label unconditionally) re-REDs
//! the closed-trigger-label intrinsic-width arm.
//!
//! # DO NOT
//! Do NOT add `#[ignore]`, delete this file, comment it out, or weaken/invert
//! the assertions. It is a tracked intentional RED, flipped GREEN only by
//! landing the real production wiring card p62-dropdown specifies. Registry:
//! `docs/build/phase6.2-AppShellFoundations/INDEX.md`.

use std::path::PathBuf;

/// Workspace root: walk up from this crate's manifest dir until a `Cargo.toml`
/// declaring `[workspace]` is found.
fn workspace_root() -> PathBuf {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::resolve_workspace_root()
}

/// Absolute path to `crates/openapp-widgets/src/dropdown.rs` — the NEW file
/// card p62-dropdown creates. Absent at base ref `8c0b5cb9`.
fn dropdown_src_path() -> PathBuf {
    workspace_root()
        .join("crates")
        .join("openapp-widgets")
        .join("src")
        .join("dropdown.rs")
}

/// Absolute path to `crates/openapp-widgets/src/lib.rs` (the crate-root
/// re-export site).
fn widgets_lib_path() -> PathBuf {
    workspace_root()
        .join("crates")
        .join("openapp-widgets")
        .join("src")
        .join("lib.rs")
}

/// Absolute path to `crates/openapp/src/lib.rs` (the umbrella prelude
/// re-export site).
fn umbrella_lib_path() -> PathBuf {
    workspace_root()
        .join("crates")
        .join("openapp")
        .join("src")
        .join("lib.rs")
}

/// Strip Rust comments (`//`-line, `///`/`//!`-doc, and `/* … */` block) so
/// that rustdoc/comment MENTIONS of `selected` / `set` / `get` / `on_change`
/// etc. cannot false-green a mechanism-presence assertion. Deliberately simple
/// — sufficient for signature/call presence (the spec'd mechanisms carry no
/// comment tokens). Mirrors the stripper in `spec_red_p61_stack_api.rs`.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Canonicalize for mechanism matching: strip ALL ASCII whitespace, then drop a
/// trailing comma before a close-delim (`,)`/`,>`/`,}`). Robust to rustfmt
/// line-wrapping AND multiline trailing commas. Applied to BOTH the source
/// haystack and every needle. rustfmt emits NO space around `(`/`<`/`:`/`.`, so
/// whitespace-free matching is correct. Mirrors `spec_red_p61_stack_api.rs`.
fn canon(s: &str) -> String {
    let no_ws: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    no_ws
        .replace(",)", ")")
        .replace(",>", ">")
        .replace(",}", "}")
}

/// Read `dropdown.rs` as comment-stripped, fully-canonicalized text. Reads
/// DEFENSIVELY: an absent file (the greenfield case at base ref — `dropdown.rs`
/// does not exist yet) reads as `""` (NOT `.expect()`/`panic!`-ed), so each
/// individual presence `assert!` below lands at its OWN genuine source-presence
/// claim with a clear, gap-naming message — not a generic file-read panic. That
/// is the right-reason RED (mirrors `spec_red_p61_stack_api.rs`'s
/// `stack_canon`).
fn dropdown_canon() -> String {
    let raw = std::fs::read_to_string(dropdown_src_path()).unwrap_or_default();
    canon(&strip_comments(&raw))
}

/// Read `crates/openapp-widgets/src/lib.rs` as comment-stripped, canonicalized
/// text (defensive: an absent file reads as `""` so the re-export assertion
/// fails at its genuine presence claim, not a read panic — though `lib.rs`
/// exists today).
fn widgets_lib_canon() -> String {
    let raw = std::fs::read_to_string(widgets_lib_path()).unwrap_or_default();
    canon(&strip_comments(&raw))
}

/// Read `crates/openapp/src/lib.rs` (umbrella) as comment-stripped, canonicalized
/// text (defensive — see [`widgets_lib_canon`]).
fn umbrella_lib_canon() -> String {
    let raw = std::fs::read_to_string(umbrella_lib_path()).unwrap_or_default();
    canon(&strip_comments(&raw))
}

/// Extract the BODY of the `pub mod prelude { ... }` module from the
/// comment-stripped, fully-canonicalized umbrella source (between its opening
/// brace and the matching close brace). Mirrors the `prelude_module_src`
/// extractor in `behav_p62_tab_panel_content_switch.rs:592-621`, adapted to the
/// `canon` (all-whitespace-stripped) idiom this file uses — so the needle is the
/// whitespace-free `pubmodprelude` token, not `pub mod prelude`. Comments are
/// already stripped, so the `pub mod prelude` MENTIONS in the umbrella's own
/// `//`-line commentary (lib.rs:1070-1184) cannot be matched; only the real
/// `pub mod prelude {` declaration at lib.rs:1390 remains.
///
/// Returns an empty string if no prelude module is found (=> the prelude
/// reachability assertion fails RED with a clear message, not a panic) — the
/// same defensive posture as the file's other readers.
fn umbrella_prelude_body_canon() -> String {
    let norm = umbrella_lib_canon();
    let Some(start) = norm.find("pubmodprelude") else {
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

/// True iff `item` appears as a WHOLE TOKEN inside the canonicalized prelude
/// body (split on the punctuation a `pub use crate::{ ... };` re-export uses:
/// `,` `{` `}` `:` `;` `(` `)` `<` `>`). Word-boundary safe: `dropdown` does NOT
/// satisfy a `Dropdown` check and `Dropdown` does NOT satisfy a `DropdownBody`
/// check.
fn prelude_body_has_token(prelude_body: &str, item: &str) -> bool {
    prelude_body
        .split([',', '{', '}', ':', ';', '(', ')', '<', '>'])
        .any(|tok| tok == item)
}

// ─────────────────────────────────────────────────────────────────────────
// (B) SELECTION WRITE + on_change + T:Eq no-op gate.
//
// Pins that `dropdown.rs` carries the production selection mechanism the
// behavioral witness drives: a `select` funnel that writes the bound
// `Signal<T>` (`self.selected.set(value)`), fires `on_change(&value)`, and is
// guarded by a `self.selected.peek() == ... { return; }` re-select no-op (the
// `T: Eq` gate, verbatim RadioGroup `radio.rs:296-310`). Reverting the
// `self.selected.set(value)` write re-REDs the behavioral witness's
// `sig.peek() == B` + `on_change` spy `== [B]` assertions (AP#18 Arm 1).
// ─────────────────────────────────────────────────────────────────────────

/// SPEC-RED: `Dropdown` carries the production selection-write mechanism
/// (`self.selected.set(..)`), the `on_change(&value)` notify, and the
/// `selected.peek()`-gated re-select no-op.
#[test]
fn dropdown_selection_writes_signal_and_fires_on_change_with_noop_gate() {
    let code = dropdown_canon();

    // The widget type must exist (the closed self-managing picker).
    assert!(
        code.contains(&canon("pub struct Dropdown")),
        "phase6.2-AppShellFoundations p62-dropdown: dropdown.rs must declare \
         `pub struct Dropdown` — the self-managing closed picker (gap = no \
         `pub struct Dropdown` anywhere under crates/openapp-widgets/src at base \
         ref 8c0b5cb9; only `combobox.rs` mentions \"dropdown\" in prose)."
    );

    // The single-source-of-truth selection write — `self.selected.set(value)`
    // (AP#18-load-bearing, verbatim RadioGroup `radio.rs:308`). This is the
    // exact line whose revert re-REDs the behavioral selection arm.
    assert!(
        code.contains(&canon(
            "commit_selection(&self.options,self.row_enabled.as_deref(),&self.selected"
        )) && code.contains(&canon("selected.set_if_changed(option.value.clone())")),
        "phase6.2-AppShellFoundations p62-dropdown: Dropdown's select path must \
         write the bound signal via `self.selected.set(value)` (the single \
         source of truth, AP#18-load-bearing — RadioGroup idiom radio.rs:308). \
         The behavioral witness drives a select of option B through this \
         production path and asserts `sig.peek() == B`."
    );

    // Owner ruling #1 (audit 2026-09, A6-15): NO `on_change` handler — the
    // `self.selected.set(value)` write above IS the change channel.
    assert!(
        !code.contains(&canon("pub fn on_change(")),
        "owner ruling #1: Dropdown must NOT carry an `on_change` callback builder — \
         the selection write to the bound `selected` Signal is the change channel \
         (observe it with an `effect`); a resurrected builder re-REDs this."
    );

    // The `T: Eq` re-select no-op gate — `self.selected.peek() == ... return;`
    // (verbatim RadioGroup `radio.rs:304-306`). Pins BOTH the non-subscribing
    // current-value read AND the early-return gate that makes re-selecting the
    // current option a no-op (no signal churn, no spurious on_change).
    assert!(
        code.contains(&canon("selected.peek() != option.value"))
            && code.contains(&canon("selected.set_if_changed(option.value.clone())")),
        "phase6.2-AppShellFoundations p62-dropdown: Dropdown's select path must \
         gate re-selection with a non-subscribing `self.selected.peek() == \
         opt.value {{ return; }}` no-op (the `T: Eq` gate, verbatim RadioGroup \
         radio.rs:304-306) — the behavioral witness re-selects B and asserts \
         `sig == B` with the on_change spy unchanged."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// (A) CLOSED-TRIGGER LABEL reads `selected.get()`.
//
// Pins that `Dropdown::paint` reads the bound selection via the SUBSCRIBING
// `self.selected.get()` and emits a label paragraph (`draw_paragraph`) on the
// closed trigger. Reverting the `self.selected.get()` read (e.g. painting
// option 0's label unconditionally) re-REDs the behavioral witness's
// closed-trigger intrinsic-width assertion (AP#18 Arm 2).
// ─────────────────────────────────────────────────────────────────────────

/// SPEC-RED: `Dropdown::paint` reads the bound selection via the subscribing
/// `self.selected.get()` and emits the selected option's label paragraph.
#[test]
fn dropdown_paint_reads_selected_get_and_draws_label() {
    let code = dropdown_canon();

    // The subscribing selection read in paint (NOT `peek` — `get()` registers
    // the paint-repaint edge so an external `selected.set(..)` re-paints the
    // closed trigger with the new label, verbatim RadioGroup `radio.rs:489`).
    assert!(
        code.contains(&canon("self.selected.get()")),
        "phase6.2-AppShellFoundations p62-dropdown: Dropdown::paint must read the \
         bound selection via the SUBSCRIBING `self.selected.get()` (RadioGroup \
         idiom radio.rs:489) so the closed trigger renders the SELECTED option's \
         label — the behavioral witness sets `sig = B`, paints the closed \
         trigger into a MockPainter, and asserts a `DrawParagraph` whose \
         intrinsic width matches B's label (NOT A's). Reverting this read \
         re-REDs that arm (AP#18)."
    );

    // The closed-trigger label paragraph emit (`ctx.painter.draw_paragraph`),
    // the op the MockPainter records as `PaintCall::DrawParagraph` (whose
    // `intrinsic_size.width` is the text-dependent behavioral proxy).
    assert!(
        code.contains(&canon("draw_paragraph(")),
        "phase6.2-AppShellFoundations p62-dropdown: Dropdown::paint must emit the \
         selected option's label paragraph via `ctx.painter.draw_paragraph(..)` \
         — the op the MockPainter records as `PaintCall::DrawParagraph` (its \
         `paragraph_intrinsic_size().width` is the closed-trigger-label \
         behavioral proxy, mock.rs:74-79/125-128)."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// (C) Open/close + a11y + public surface (self-managing, NOT reactive-swap).
//
// Pins the open/close `mount_popup(..)` wiring (the Combobox idiom
// `combobox.rs:995-998`), the `is_open` self-managed state Signal, the free fn
// + both re-exports, and the published `AxRole::ComboBox`. These are the
// remaining maker-ready production mechanisms; together with (A)+(B) above they
// pin the whole card surface. The REACTIVE-SWAP P0 caveat is enforced here: the
// open/close render is driven by the widget's OWN `is_open` Signal read in its
// own paint/handle, NOT a `dynamic()`/`show`/`for_each` reactive-node.
// ─────────────────────────────────────────────────────────────────────────

/// SPEC-RED: `Dropdown` carries the self-managing open/close popup mechanism,
/// the free-fn constructor + crate-root re-export + umbrella re-export, and the
/// published `AxRole::ComboBox`.
#[test]
fn dropdown_open_close_a11y_and_public_surface_present() {
    let code = dropdown_canon();

    // Self-managed open state — an internal `is_open: Signal<bool>` the widget
    // reads in its OWN paint/handle (NOT a reactive-swap node). Pins the field
    // type, so a `dynamic()`-backed swap (the prod-DEAD path) cannot satisfy it.
    assert!(
        code.contains(&canon("is_open")) && code.contains(&canon("Signal<bool>")),
        "phase6.2-AppShellFoundations p62-dropdown: Dropdown must hold an internal \
         `is_open: Signal<bool>` it reads in its own paint/handle (the \
         self-managing Combobox idiom — NOT a reactive-swap `dynamic()` node, \
         which is DEAD on the prod mount path per the REACTIVE-SWAP P0 caveat)."
    );

    // The open mechanism — `ctx.mount_popup(..)` (the Combobox D4 idiom
    // combobox.rs:996-998). Reverting it leaves the popup unmounted.
    assert!(
        code.contains(&canon("is_open.set(true)"))
            && code.contains(&canon("PopupWhen::from_popup(self.is_open.clone(), factory)"))
            && code.contains(&canon("self.popup_host.register(arena,"))
            && !code.contains(&canon("ctx.mount_popup(")),
        "Dropdown owns one is_open Signal and one registered PopupWhen factory; the retired context mount must not survive."
    );

    // The popup-content selectable list.
    assert!(
        code.contains(&canon("pub struct DropdownBody")),
        "phase6.2-AppShellFoundations p62-dropdown: dropdown.rs must declare \
         `pub struct DropdownBody` — the popup-content selectable list."
    );

    // The published combobox a11y role (closed trigger announces as a combobox).
    assert!(
        code.contains(&canon("AxRole::ComboBox")),
        "phase6.2-AppShellFoundations p62-dropdown: Dropdown::accessibility must \
         publish `AxRole::ComboBox` (+ the selected label as value + expanded \
         state) so AT clients announce the closed trigger as a combobox."
    );

    // The free-fn constructor — `pub fn dropdown<T>(selected) -> Dropdown<T>`
    // (the RadioGroup idiom radio.rs:376). PROMOTED from the source-presence
    // text needle to the BEHAVIORAL realness proof now that `dropdown` is
    // nameable: the text needle `pub fn dropdown(` is unsatisfiable for a
    // GENERIC free fn (the `<T:…>` list sits between `dropdown` and `(`, the
    // same reason the shipped generic free fn `radio_group` is pinned as
    // `pub fn radio_group` WITHOUT the paren at
    // spec_red_widgets-catalog-controls_3.rs:242). The genuine surface is
    // `pub fn dropdown<T: Clone + Eq + 'static>(selected: Signal<T>) ->
    // Dropdown<T>` (the witness banner / the a11y witness error message both
    // document exactly this). This construction-by-use PROVES the free fn
    // exists AND returns a real `Dropdown` — strictly stronger than the text
    // grep (a string-only stub could not construct + publish an AT node).
    // AP#18: deleting the `pub fn dropdown` free fn (or its `Dropdown::new`
    // delegate) breaks compilation → RED.
    let probe: openapp_signals::Signal<u8> = openapp_signals::Signal::new(0u8);
    let dd: openapp_widgets::Dropdown<u8> = openapp_widgets::dropdown(probe).option(0, "a");
    assert_eq!(
        <openapp_widgets::Dropdown<u8> as openapp_widget::Widget>::type_name(&dd),
        "Dropdown",
        "phase6.2-AppShellFoundations p62-dropdown: the free fn `dropdown(selected) \
         -> Dropdown<T>` must construct a REAL `Dropdown` (house convention, \
         RadioGroup idiom radio.rs:376) — a string-only stub does not satisfy this."
    );
    // The return-type token still appears in source (distinguishes the free fn
    // from the inherent `new`).
    assert!(
        code.contains(&canon("-> Dropdown")),
        "phase6.2-AppShellFoundations p62-dropdown: dropdown.rs's free fn must \
         return `Dropdown<T>` (the `-> Dropdown` return-type token, RadioGroup \
         idiom radio.rs:376)."
    );

    // The crate-root re-export beside `pub use radio::...` (lib.rs ~:420).
    let widgets_lib = widgets_lib_canon();
    assert!(
        widgets_lib.contains(&canon("pub use dropdown::")) && widgets_lib.contains("Dropdown"),
        "phase6.2-AppShellFoundations p62-dropdown: crates/openapp-widgets/src/\
         lib.rs must re-export the Dropdown surface, e.g. `pub use dropdown::\
         {{dropdown, Dropdown, DropdownBody}};` beside `pub use radio::{{radio_\
         group, RadioGroup}};` (lib.rs:420)."
    );

    // The umbrella prelude re-export (crates/openapp/src/lib.rs:785 group) so
    // users see `openapp::Dropdown`.
    let umbrella = umbrella_lib_canon();
    assert!(
        umbrella.contains("Dropdown"),
        "phase6.2-AppShellFoundations p62-dropdown: the `openapp` umbrella prelude \
         (crates/openapp/src/lib.rs:785 group `pub use openapp_widgets::{{..}};`) \
         must re-export `Dropdown` so `openapp::Dropdown` lights up (mirrors the \
         `Combobox, ComboboxBody, DisclosureGroup, ...` group)."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// (D) PRELUDE REACHABILITY — the band-aid the council #1 (public-API lens,
//     run 2) found: the umbrella re-export guard above
//     (`dropdown_open_close_a11y_and_public_surface_present`) asserts only that
//     `Dropdown` appears SOMEWHERE in the WHOLE comment-stripped umbrella
//     `crates/openapp/src/lib.rs` — which the top-level
//     `pub use openapp_widgets::{ ... };` re-export block alone satisfies. A
//     maker could re-export Dropdown TOP-LEVEL-ONLY and false-GREEN that guard
//     while `openapp::prelude::Dropdown` stays UNREACHABLE — yet the AP#11
//     production consumer (`examples/widget-showcase/src/lib.rs:90`) imports via
//     `use openapp::prelude::*;`, so a top-level-only re-export does NOT light
//     the widget up for real callers. This guard closes that gap by extracting
//     ONLY the `pub mod prelude { ... }` block body (so a top-level add CANNOT
//     satisfy it) and requiring BOTH the free fn `dropdown` AND the type
//     `Dropdown` to appear INSIDE the prelude. Mirrors the TabPanel prelude
//     guard at behav_p62_tab_panel_content_switch.rs:466-491 + its
//     `prelude_module_src` extractor at :592-621.
//
// PUBLIC-WIDGET idiom (Doctrine rule 9 — "reachability is BOTH crates"): a new
// widget is re-exported from BOTH the widgets umbrella AND the umbrella prelude.
// AP#18: deleting the prelude `dropdown` / `Dropdown` entry re-REDs this guard
// even if the top-level `pub use openapp_widgets::{...}` entry survives.
// ─────────────────────────────────────────────────────────────────────────

/// SPEC-RED: BOTH the free fn `dropdown` AND the type `Dropdown` are surfaced
/// from the `openapp` umbrella PRELUDE (`pub mod prelude` in
/// crates/openapp/src/lib.rs:1390), so the AP#11 production consumer reaches
/// them via `use openapp::prelude::*;` alone — NOT only from the top-level
/// `pub use openapp_widgets::{...}` re-export block.
#[test]
fn dropdown_reachable_from_umbrella_prelude() {
    let prelude_body = umbrella_prelude_body_canon();

    // Defensive: if the prelude module vanished/moved, fail RED at THIS claim
    // with a clear message (not a downstream false-pass on an empty body).
    assert!(
        !prelude_body.is_empty(),
        "RED (setup): could not locate the `pub mod prelude {{ ... }}` block in \
         crates/openapp/src/lib.rs (expected at lib.rs:1390) — re-anchor this \
         witness if the umbrella prelude moved. \
         (INDEX docs/build/phase6.2-AppShellFoundations/INDEX.md)"
    );

    // The free-fn constructor `dropdown` must reach the prelude (the controls
    // convention every public widget follows — `button`/`radio_group`/`switch`
    // are all named in the `pub use crate::{ ... };` prelude block).
    assert!(
        prelude_body_has_token(&prelude_body, "dropdown"),
        "phase6.2-AppShellFoundations p62-dropdown: the `openapp` umbrella PRELUDE \
         (`pub mod prelude` in crates/openapp/src/lib.rs:1390) must surface the \
         free fn `dropdown` (the controls-reach-the-prelude convention — \
         `button`/`radio_group`/`switch` are all in the prelude block; Doctrine \
         rule 9 'reachability is BOTH crates'), but `dropdown` is ABSENT from the \
         live (comment-stripped) prelude module body. A TOP-LEVEL-ONLY \
         `pub use openapp_widgets::{{ dropdown }}` re-export does NOT satisfy this \
         — the AP#11 consumer (examples/widget-showcase/src/lib.rs:90) imports via \
         `use openapp::prelude::*;`. (PUBLIC-WIDGET idiom: re-export from BOTH the \
         widgets umbrella AND the umbrella prelude. AP#18: deleting the prelude \
         entry re-REDs this guard. INDEX \
         docs/build/phase6.2-AppShellFoundations/INDEX.md)"
    );

    // The widget TYPE `Dropdown` must reach the prelude too (word-boundary safe:
    // a prelude `dropdown` free fn alone does NOT satisfy this, nor would a
    // `DropdownBody`-only entry).
    assert!(
        prelude_body_has_token(&prelude_body, "Dropdown"),
        "phase6.2-AppShellFoundations p62-dropdown: the `openapp` umbrella PRELUDE \
         (`pub mod prelude` in crates/openapp/src/lib.rs:1390) must surface the \
         type `Dropdown` (alongside `Button`/`RadioGroup`/`Switch` in the prelude \
         block; Doctrine rule 9 'reachability is BOTH crates'), but `Dropdown` is \
         ABSENT from the live (comment-stripped) prelude module body. A \
         TOP-LEVEL-ONLY `pub use openapp_widgets::{{ Dropdown }}` re-export does \
         NOT satisfy this — the AP#11 consumer \
         (examples/widget-showcase/src/lib.rs:90) imports via \
         `use openapp::prelude::*;`. (PUBLIC-WIDGET idiom: re-export from BOTH the \
         widgets umbrella AND the umbrella prelude. AP#18: deleting the prelude \
         entry re-REDs this guard. INDEX \
         docs/build/phase6.2-AppShellFoundations/INDEX.md)"
    );
}
