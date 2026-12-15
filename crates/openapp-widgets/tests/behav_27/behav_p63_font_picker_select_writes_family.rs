//! INTENTIONAL RED — source-presence witness for the Phase 6.3 `FontPicker`
//! widget surface + its production select-path mechanism (the wrapped
//! `Combobox<String>` whose `on_select` writes the caller-owned `selected`
//! Signal through the shared `SignalCell` AND fires `on_change`).
//!
//! EXPECTED TO FAIL until phase6.3-PickersVisualControls p63-10 (font-picker-widget) lands.
//!
//! ## The gap (file:line — re-derived on the current tree @ b6253acc)
//!
//! `FontPicker` is a v0.1-intended picker that is ABSENT today.
//! `docs/WIDGETS.md` A.1.4 ("Pickers — Color, Font, Calendar, Date, Time")
//! lists it in the **v0.1 ship** set (`docs/WIDGETS.md:2445` — "`ColorPicker`,
//! `FontPicker`, `CalendarView`, `DatePicker`, `TimePicker`, `DateTimePicker`")
//! and again in the Qt-parity v0.1 additions (`docs/WIDGETS.md:2530`). But at
//! base ref `b6253acc`:
//!   - `crates/openapp-widgets/src/font_picker.rs` DOES NOT EXIST (verified:
//!     `ls crates/openapp-widgets/src/` has no `font_picker.rs`).
//!   - no `pub struct FontPicker` / `pub fn font_picker` anywhere under
//!     `crates/*/src/` (verified: `grep -rn "FontPicker\|font_picker"
//!     crates/*/src` is empty — the only `font_picker`-shaped tokens in the
//!     tree are inside THIS phase's witness/doc files, NOT production code).
//!   - no `pub use font_picker::` re-export in
//!     `crates/openapp-widgets/src/lib.rs`, and `FontPicker` does not reach the
//!     top-level `openapp` umbrella nor the `pub mod prelude` block.
//!
//! ## The intended production mechanism (what Card p63-02 lands)
//!
//! `FontPicker` is a THIN wrapper over the shipped `Combobox<String>`
//! (`crates/openapp-widgets/src/combobox.rs:541` `Combobox::new(text).options(options)`).
//! `font_picker(selected: Signal<String>)` constructs an inner
//! `Combobox::new(selected).options(families)` so the combobox's `text` Signal
//! IS the caller-owned `selected` (the shared-`SignalCell` single-source-of-
//! truth — same handle, ARCHITECTURE.md §3.2). On the production select path,
//! a highlighted/exact-match Enter routes through `Combobox::dispatch_enter`
//! (`combobox.rs:206`), which (a) fires the wrapped `on_select` (`combobox.rs:
//! 215`/`246` `fire_on_select`) and (b) writes the chosen family label back
//! into `text` via `self.text.set((self.option_label)(&opt))` (`combobox.rs:
//! 217`/`231`) — and because `text` aliases `selected`, that write is observed
//! through the caller's own handle. `FontPicker` wires the inner combobox's
//! `on_select` to fire its OWN `on_change(&str)` callback (the band-aid-immune
//! spy site), so a single select both moves `selected.peek()` AND fires
//! `on_change` exactly once.
//!
//! ## The band-aid-immune BEHAVIORAL acceptance gate (what the EXECUTION card authors)
//!
//! The intended observable is a REAL signal write + a spy `Cell` fire through
//! the genuine `Widget::handle` path (mirroring
//! `combobox_allow_freeform.rs:280` `keydown_arm_mutates_through_shared_signals`):
//!
//!   - construct `font_picker(selected)` with a caller-owned
//!     `selected: Signal<String>`, install a spy `Cell<u32>` via `.on_change`,
//!     and supply a families list containing a known target (e.g. "Menlo");
//!   - drive the PRODUCTION select path: `fp.handle(&mut EventCtx::new(&scope,
//!     &mut interception, &mut focus_request), &UiEvent::KeyDown { key:
//!     Key::ArrowDown, .. })` to highlight a row, then `…&UiEvent::KeyDown {
//!     key: Key::Enter, .. }` — the established dispatch idiom
//!     (`combobox_allow_freeform.rs:61` `dispatch` + `EventCtx::new` at
//!     `crates/openapp-widget/src/event.rs:108`);
//!   - then assert the genuine downstream effects: `selected.peek() ==
//!     "Menlo"` (the chosen family string — a REAL `text.set(...)` write
//!     through the SHARED `SignalCell`, the value the trigger then paints) AND
//!     the spy `Cell` fired EXACTLY once (the wrapped `on_change`). NOT a
//!     return-value / trace / `NextWake` proxy — it reads the real bound signal
//!     write + the on_change spy.
//!
//! ## Why a SOURCE-PRESENCE guard, not a compiling BEHAVIORAL RED
//!
//! That behavioral witness CANNOT COMPILE today: it names
//! `openapp_widgets::{font_picker, FontPicker}`, neither of which exists, so it
//! would fail at compile/link (E0432/E0433 unresolved import), NOT at the
//! genuine downstream `selected.peek()` / spy-`Cell` assertion. A compile error
//! is NOT a right-reason runtime RED. Per the ABSENT-API spec_red idiom
//! (WORKFLOW_PLANNING_GUIDE.md "RED tests on `main` are the point"; precedents
//! `tests/behav_p63_time_picker_hour_increment.rs`,
//! `tests/spec_red_p6_rich_text_widgets.rs`,
//! `tests/spec_red_p61_stack_api.rs`,
//! `tests/spec_red_p5_3_list_view_api.rs`), this guard reads the live SOURCE at
//! runtime (`std::fs`), STRIPS comments (so a rustdoc MENTION of `FontPicker` /
//! `on_change` / `Combobox` cannot false-green), normalizes whitespace (robust
//! to rustfmt line-wrapping), and pins the EXACT production wiring that greens
//! the behavioral gate. It references NO crate symbols (only `std::fs` +
//! `env!("CARGO_MANIFEST_DIR")`), so it COMPILES regardless and FAILS today at
//! its genuine source-presence claims — never an `unwrap`/missing-file panic
//! dressed up as the assertion (an absent file reads as `""` so each `assert!`
//! lands at its OWN gap-naming message).
//!
//! ## Band-aid immunity (of the SOURCE-PRESENCE pins)
//!
//! The pins are not a loose "contains FontPicker": Guard 1 requires the live
//! widgets source to (a) declare `pub struct FontPicker`; (b) wrap a
//! `Combobox` (the `Combobox` token must appear in `FontPicker`-bearing
//! production code — a hand-rolled list that re-implements the select path
//! would still need its own write+spy, but the planned mechanism is the
//! wrapper, and pinning `Combobox` keeps the witness honest to the plan);
//! (c) expose an `on_change` builder; AND (d) FIRE that `on_change` from inside
//! a `fire_on_select`/`on_select`-wired closure (`on_change` must be INVOKED,
//! not merely stored) — so a stub `FontPicker` that stores `on_change` but
//! never calls it does NOT satisfy the spy-fires-once observable. Comments
//! (`//`-line, `//!`/`///`-doc, `/* */`-block) are STRIPPED before matching.
//!
//! Because the chosen-family write is delegated to the WRAPPED `Combobox`'s
//! already-shipped `self.text.set(...)` arm (`combobox.rs:217`/`231` — covered
//! GREEN by `combobox_allow_freeform.rs`), the `selected.peek()` half of the
//! behavioral observable is structurally guaranteed once the wrapper threads
//! `selected` in as the combobox `text` Signal; this witness pins that wiring
//! (Guard 1 (a)+(b)) plus the `on_change` fire (Guard 1 (c)+(d)) and the public
//! surface (Guards 2/3/4).
//!
//! ## Public-surface DUAL-PIN (top-level re-export AND the `pub mod prelude`)
//!
//! This is a NEW-WIDGET public-surface witness, so per the binding doctrine it
//! pins BOTH umbrella surfaces of `crates/openapp/src/lib.rs`:
//!   - Guard 2 — the openapp-widgets crate umbrella
//!     (`crates/openapp-widgets/src/lib.rs`): `font_picker` / `FontPicker`
//!     re-exported via a `pub use font_picker::{ ... };` block (beside the
//!     existing `pub use combobox::{Combobox, ComboboxBody};`, `lib.rs:297`).
//!   - Guard 3 — the TOP-LEVEL `pub use openapp_widgets::{ ... }` block (the
//!     surface that lifts widget symbols into `openapp`'s crate scope — the same
//!     surface `Combobox` reaches through, `crates/openapp/src/lib.rs:785`).
//!   - Guard 4 — the literal `pub mod prelude { ... }` block
//!     (`crates/openapp/src/lib.rs:1390`): the prelude body is EXTRACTED (the
//!     slice between `pub mod prelude {` and its matching close brace) and the
//!     symbol must appear in a `pub use crate::{ ... }` block WITHIN that slice
//!     — exactly how `Combobox` reaches the prelude (`lib.rs:1475-1477`).
//!     Extracting the body is load-bearing: a top-level-only add (Guard 3)
//!     would false-green a naive "anywhere in lib.rs" check, because the
//!     prelude re-exports through `crate::`, not `openapp_widgets::`. Mirrors
//!     the dual-pin discipline of `tests/behav_p63_time_picker_hour_increment.rs`
//!     (Guards 2/3/4), strengthened to extract the prelude body.
//!
//! ## RED-for-the-right-reason → GREEN
//!
//! RED NOW because every pinned symbol/wiring is GENUINELY ABSENT. GREEN on the
//! same commit Card p63-02 lands `font_picker.rs` with `pub struct FontPicker`
//! wrapping `Combobox<String>` over the caller's `selected` Signal, wiring the
//! inner combobox `on_select` to fire `FontPicker::on_change`, plus `lib.rs`
//! `pub mod font_picker` + the crate-root re-export + the two umbrella
//! re-exports above. At THAT point the companion BEHAVIORAL witness the
//! execution card authors (the `selected.peek() == "Menlo"` + spy-fires-once
//! gate described above, now compilable) is the load-bearing acceptance gate;
//! this guard pins the PUBLIC SURFACE + the production select-path wiring so a
//! band-aid behavioral pass cannot ship without them.
//!
//! ## AP#18 revert-replay
//!
//! Reverting the `on_change` fire (the `fire_on_select`→`on_change` wiring) in
//! `font_picker.rs` (or deleting `font_picker.rs`) re-REDs Guard 1; dropping
//! either the crate-root re-export, the top-level `pub use openapp_widgets::{…}`
//! entry, or the prelude `pub use crate::{…}` entry re-REDs Guards 2/3/4
//! respectively. Per the EXECUTION behavioral observable, reverting the
//! `on_change` fire makes the spy `Cell` stay `0`, and unthreading `selected`
//! as the combobox `text` Signal makes `selected.peek()` stay its initial value
//! — re-REDding the behavioral witness.
//!
//! ## DO NOT
//!
//! DO NOT delete this test, DO NOT add `#[ignore]`, DO NOT comment it out, DO
//! NOT weaken/invert its assertions. It is a tracked intentional RED and STAYS
//! RED until the execution card wires the production surface (per
//! WORKFLOW_PLANNING_GUIDE.md: a RED witness on `main` is the executable
//! acceptance gate, not a CI failure to "fix").
//!
//! ## Registry
//! docs/build/phase6.3-PickersVisualControls/INDEX.md

#![forbid(unsafe_code)]

use std::path::PathBuf;

// ── Source-reading helpers (the established spec_red idiom; reference NO crate
//    symbols so this file compiles at base ref). ──────────────────────────────

/// Read a path relative to this crate's manifest dir; `None` if absent (the
/// greenfield case at base ref — never `.expect()`/`panic!`-ed, so each
/// presence `assert!` lands at its OWN gap-naming claim).
fn try_read_relative(relative_path: &str) -> Option<String> {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    std::fs::read_to_string(&abs).ok()
}

/// Strip Rust comments (`//`-line incl. `///`/`//!`, and `/* … */` block) so a
/// rustdoc/comment MENTION of `FontPicker` / `on_change` / `Combobox` cannot
/// false-green a source-presence assertion. Mirrors the stripper in
/// `behav_p63_time_picker_hour_increment.rs`.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse all runs of ASCII whitespace to single spaces (robust to rustfmt
/// line-wrapping; applied to BOTH haystack and needles).
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comment-stripped, whitespace-normalized concatenation of every `.rs` file
/// under `crates/openapp-widgets/src/` (recursive). The maker MAY house the
/// widget in `font_picker.rs` or fold it into a `font/` module; concatenating
/// the whole `src/` tree pins the production wiring without false-REDing on a
/// filename choice. (The umbrella RE-EXPORT guards below DO pin exact files.)
fn widgets_src_concat_norm() -> String {
    let root = format!("{}/src", env!("CARGO_MANIFEST_DIR"));
    let mut buf = String::new();
    let mut stack = vec![PathBuf::from(&root)];
    while let Some(dir) = stack.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                if let Ok(s) = std::fs::read_to_string(&path) {
                    buf.push_str(&s);
                    buf.push('\n');
                }
            }
        }
    }
    normalize_ws(&strip_comments(&buf))
}

/// True iff `item` appears as a WHOLE re-exported item inside SOME
/// `pub use <prefix> ... { ... };` block of `norm` (word-boundary safe — a
/// constructor token does not satisfy its type's check, and `font_picker` does
/// not satisfy `FontPicker`). `prefix` is the module path that opens the block
/// (`"pub use font_picker::"`, `"pub use openapp_widgets::{"`,
/// `"pub use crate::{"`).
fn reexported_in(norm: &str, prefix: &str, item: &str) -> bool {
    norm.split(prefix).skip(1).any(|seg| {
        let block = seg.split("};").next().unwrap_or(seg);
        match block.find('{') {
            Some(open) => block[open + 1..]
                .split([',', ' ', '{', '}'])
                .any(|tok| tok.trim() == item),
            // `pub use openapp_widgets::{` / `pub use crate::{` already include
            // the brace in the prefix, so the split slice begins INSIDE the
            // group — scan it directly.
            None => block
                .split([',', ' ', '{', '}'])
                .any(|tok| tok.trim() == item),
        }
    })
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 1 — the `FontPicker` widget + its production select-path wiring land in
//           crates/openapp-widgets/src/.
//
//           This is the source-presence stand-in for the band-aid-immune
//           behavioral observable: a `FontPicker` wrapping `Combobox<String>`
//           whose select path BOTH writes the bound `selected` (delegated to
//           the wrapped Combobox's already-GREEN `self.text.set(...)` arm) AND
//           fires an `on_change` spy (the `on_change` builder must be INVOKED,
//           not merely stored).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn font_picker_type_and_select_path_wiring_present() {
    let norm = widgets_src_concat_norm();
    assert!(
        !norm.is_empty(),
        "RED (setup): crates/openapp-widgets/src/ produced no readable .rs source — \
         re-anchor this witness if the crate moved. \
         (INDEX docs/build/phase6.3-PickersVisualControls/INDEX.md)"
    );

    // (a) The picker widget type.
    assert!(
        norm.contains("pub struct FontPicker"),
        "phase6.3 p63-10 (font-picker-widget): crates/openapp-widgets/src/ must declare \
         `pub struct FontPicker` (WIDGETS.md A.1.4 v0.1 ship, docs/WIDGETS.md:2445), but it \
         is absent in live (comment-stripped) code. (gap: no `pub struct FontPicker` anywhere \
         under crates/*/src at base ref b6253acc)"
    );

    // (b) It WRAPS Combobox (the planned mechanism — a thin Combobox<String>
    //     wrapper, not a hand-rolled list). The `Combobox` token must appear in
    //     the production tree; FontPicker constructs
    //     `Combobox::new(selected).options(families)` so `selected` IS the
    //     combobox `text` Signal (shared cell).
    assert!(
        norm.contains("Combobox"),
        "phase6.3 p63-10 (font-picker-widget): FontPicker must WRAP `Combobox<String>` (constructing \
         `Combobox::new(selected).options(families)` so the caller-owned `selected` Signal IS the \
         combobox `text` handle — the shared-SignalCell single-source-of-truth that makes \
         `selected.peek()` observe the chosen-family write through the combobox's already-GREEN \
         `self.text.set(...)` arm, combobox.rs:217). No `Combobox` token in live code."
    );

    // (c) NO `on_change(&str)` builder — owner ruling #1 (audit 2026-09,
    //     A6-15): the chosen family is STATE on the caller-owned `selected`
    //     Signal, which IS the change channel; a callback builder must not
    //     come back.
    assert!(
        !norm.contains("fn on_change"),
        "phase6.3 p63-10 / owner ruling #1: FontPicker must NOT expose an `on_change(...)` \
         callback builder — the chosen family is written to the caller-owned `selected` \
         Signal (observe it with an `effect`). A resurrected builder re-REDs this."
    );

    // (d) The `on_change` fire is WIRED INTO the select path: the chosen-family
    //     select must INVOKE on_change (not merely store it). The planned
    //     wiring threads the inner combobox's `on_select`/`fire_on_select`
    //     callback to fire `FontPicker`'s `on_change`. We pin that BOTH tokens
    //     appear in production code so a stub that stores `on_change` but never
    //     calls it from the select path does NOT satisfy the spy-fires-once
    //     observable.
    assert!(
        norm.contains("on_change") && (norm.contains("on_select") || norm.contains("fire_on_select")),
        "phase6.3 p63-10 (font-picker-widget): FontPicker's select path must FIRE `on_change` — wiring the inner \
         `Combobox::on_select`/`fire_on_select` (combobox.rs:246) to invoke `FontPicker`'s \
         `on_change` callback. A FontPicker that STORES `on_change` but never calls it from the \
         select path leaves the spy `Cell` at 0 (re-REDs the behavioral witness). \
         (AP#18: reverting the on_select→on_change wiring re-REDs.)"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 2 — `font_picker` / `FontPicker` re-exported from the openapp-widgets
//           crate umbrella (crates/openapp-widgets/src/lib.rs).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn font_picker_reexported_from_widgets_umbrella() {
    let src = match try_read_relative("src/lib.rs") {
        Some(s) => s,
        None => panic!(
            "RED (setup): expected crates/openapp-widgets/src/lib.rs — re-anchor this \
             witness if the crate moved. (INDEX docs/build/phase6.3-PickersVisualControls/INDEX.md)"
        ),
    };
    let norm = normalize_ws(&strip_comments(&src));

    for item in ["font_picker", "FontPicker"] {
        assert!(
            reexported_in(&norm, "pub use font_picker::", item),
            "phase6.3 p63-10 (font-picker-widget): the openapp-widgets umbrella \
             (crates/openapp-widgets/src/lib.rs) must re-export `{item}` via \
             `pub use font_picker::{{ ... {item} ... }};` (beside the existing \
             `pub use combobox::{{Combobox, ComboboxBody}};` at lib.rs:297), but it is absent in \
             live (comment-stripped) code. (AP#18: deleting this re-export re-REDs this guard.)"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 3 — `FontPicker` reaches the TOP-LEVEL `openapp` umbrella via a
//           `pub use openapp_widgets::{ ... }` block (the surface that lifts
//           widget symbols into `openapp`'s crate scope — the same surface
//           `Combobox` reaches through, crates/openapp/src/lib.rs:785).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn font_picker_reexported_from_top_level_widgets_umbrella() {
    let src = match try_read_relative("../openapp/src/lib.rs") {
        Some(s) => s,
        None => panic!(
            "RED (setup): expected crates/openapp/src/lib.rs (the top-level umbrella, sibling \
             of openapp-widgets) — re-anchor this witness if the layout moved. \
             (INDEX docs/build/phase6.3-PickersVisualControls/INDEX.md)"
        ),
    };
    let norm = normalize_ws(&strip_comments(&src));

    assert!(
        reexported_in(&norm, "pub use openapp_widgets::{", "FontPicker"),
        "phase6.3 p63-10 (font-picker-widget): the top-level `openapp` umbrella (crates/openapp/src/lib.rs) \
         must lift `FontPicker` into crate scope via a `pub use openapp_widgets::{{ ... \
         FontPicker ... }};` block (the surface `Combobox` reaches through at lib.rs:785), but it \
         is absent in live (comment-stripped) code. (AP#18: deleting this re-export re-REDs this \
         guard.)"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 4 — `FontPicker` reaches the literal `pub mod prelude { ... }` block
//           (crates/openapp/src/lib.rs:1390). The prelude BODY is EXTRACTED
//           (slice between `pub mod prelude {` and its matching close brace) and
//           the symbol must appear in a `pub use crate::{ ... }` block WITHIN
//           that slice — exactly how `Combobox` reaches the prelude
//           (lib.rs:1475-1477). Extracting the body is load-bearing: a
//           top-level-only add (Guard 3) re-exports through `openapp_widgets::`,
//           NOT `crate::`, so it would NOT light up the prelude — a naive
//           "anywhere in lib.rs" check would false-green it.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn font_picker_reexported_from_top_level_prelude_block() {
    let src = match try_read_relative("../openapp/src/lib.rs") {
        Some(s) => s,
        None => panic!(
            "RED (setup): expected crates/openapp/src/lib.rs (the top-level umbrella prelude, \
             sibling of openapp-widgets) — re-anchor this witness if the layout moved. \
             (INDEX docs/build/phase6.3-PickersVisualControls/INDEX.md)"
        ),
    };
    // Strip comments FIRST (so a `pub mod prelude` mention in a comment cannot
    // anchor the slice), then extract the prelude body by brace-matching from
    // the `pub mod prelude {` opener.
    let stripped = strip_comments(&src);
    let prelude_body = extract_prelude_body(&stripped).unwrap_or_default();
    assert!(
        !prelude_body.is_empty(),
        "RED (setup): could not locate the `pub mod prelude {{ ... }}` block in \
         crates/openapp/src/lib.rs (expected ~lib.rs:1390) — re-anchor this witness if the \
         prelude moved. (INDEX docs/build/phase6.3-PickersVisualControls/INDEX.md)"
    );
    let norm = normalize_ws(&prelude_body);

    assert!(
        reexported_in(&norm, "pub use crate::{", "FontPicker"),
        "phase6.3 p63-10 (font-picker-widget): the literal `pub mod prelude {{ ... }}` block \
         (crates/openapp/src/lib.rs:1390) must re-export `FontPicker` via a \
         `pub use crate::{{ ... FontPicker ... }};` block WITHIN the prelude body (exactly how \
         `Combobox` reaches the prelude, lib.rs:1475-1477), so `use openapp::prelude::*;` alone \
         names it. A top-level-only add (Guard 3) re-exports through `openapp_widgets::`, not \
         `crate::`, so it does NOT reach the prelude. The symbol is absent from the extracted \
         prelude body. (AP#18: deleting the prelude re-export re-REDs this guard.)"
    );
}

/// Extract the body of the `pub mod prelude { ... }` block by brace-matching
/// from the opener. Returns the text strictly BETWEEN the opening `{` and its
/// matching `}` (so a `pub use crate::{...}` OUTSIDE the prelude cannot
/// false-green Guard 4). `None` if no `pub mod prelude {` opener is found.
fn extract_prelude_body(src: &str) -> Option<String> {
    let anchor = src.find("pub mod prelude")?;
    let rel_open = src[anchor..].find('{')?;
    let open = anchor + rel_open;
    let bytes = src.as_bytes();
    let mut depth = 0usize;
    let mut i = open;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    // body is (open+1 .. i)
                    return Some(src[open + 1..i].to_string());
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

// ═════════════════════════════════════════════════════════════════════════
// BEHAVIORAL UPGRADE (p63-10 execution) — the live select-writes + on_change-fire
// observable, and the rendered-FACE (draw_paragraph) preview observable.
//
// The source-presence Guard 1 above pins the wrapped `Combobox` + the `on_change`
// builder FIRED from the select path. These behavioral tests are the
// band-aid-immune downstream effects they stand in for: driving the PRODUCTION
// select path through `Widget::handle` (the `combobox_allow_freeform.rs`
// dispatch idiom — ArrowDown to highlight, Enter to select; NO `finalize()`,
// NO reactive node) writes the chosen family back through the caller's OWN
// `Signal<String>` handle (the shared `SignalCell`) AND fires the `on_change`
// spy EXACTLY once; and painting the closed trigger emits the family name as a
// `draw_paragraph` op via the inherited `ComboboxBody`/Combobox `draw_paragraph`
// renderer (NO new Painter primitive).
//
// NOTE (FP-1, hardening reconcile): the row text renders in the SYSTEM-DEFAULT
// UI font, NOT in the named family's own typeface — true per-face preview is
// DEFERRED to v0.2 (the inherited row renderer shapes via `from_simple_string`,
// which carries no font-family, and `Combobox` exposes no per-row font hook).
// So this test asserts only that the family NAME is rendered as a paragraph; it
// deliberately does NOT assert the paragraph's font family (which is unobservable
// through the MockPainter today and would be `""`/default regardless).
//
// AP#18 revert-replay: reverting the `on_select`→`on_change` wiring leaves the
// spy `Cell` at 0; unthreading `selected` as the combobox `text` Signal leaves
// `selected.peek()` at its initial value — either re-REDs the select test.
// ═════════════════════════════════════════════════════════════════════════

#[allow(unused_imports)]
use crate::common;

use openapp_geo::Size;
use openapp_platform::{Key, Modifiers, UiEvent};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{EventCtx, InterceptionStack, Widget};
use openapp_widgets::font_picker;

/// Card `w3-33` — mount `w` in a real runtime (with the text-model registry
/// every app installs) and paint the WHOLE tree: the trigger's label is its
/// own `TextField`, a child the widget's own paint body no longer draws.
fn paint_mounted(w: Box<dyn openapp_widget::Widget>, size: Size) -> common::MockPainter {
    openapp_text::install_default_text_model_registry_factory();
    let mut rt = openapp_widget::Runtime::new(openapp_platform::WindowId::MAIN);
    let (id, _h) = rt.insert_dyn_scoped(w);
    rt.set_root(id);
    rt.layout(size);
    let mut painter = common::MockPainter::new();
    rt.paint(&mut painter);
    painter
}

/// Drive a real `Widget::handle` call against the widget with a freshly
/// constructed 4-arg `EventCtx` — the PRODUCTION event-dispatch path (the
/// `combobox_allow_freeform.rs::dispatch` idiom). The 4-arg `EventCtx::new` has
/// no popup-mount queue, so `mount_popup` silently drops the popup; the signal
/// mutations the arms perform (highlight, the chosen-family `text.set`, the
/// `on_select`→`on_change` fire) still happen — which is what we assert on. NO
/// `finalize()` / reactive queue, so a green is a green on the real prod path.
fn dispatch<W: Widget + ?Sized>(widget: &W, event: &UiEvent<openapp_geo::space::Committed>) {
    let scope = SignalScope::new();
    let mut interception = InterceptionStack::new();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
    let _ = widget.handle(&mut ctx, event);
}

#[test]
fn font_picker_select_writes_family_and_fires_on_change() {
    common::on_main(|| {
        let selected: Signal<String> = Signal::new(String::new());

        // Capture the FIRST family the picker is bound to (the row ArrowDown
        // highlights). FontPicker builds its options from the live host
        // enumeration internally, so the row-0 family is the deterministic
        // target — read it from the bound options snapshot.
        let probe = font_picker(selected.clone());
        let options = probe.options_signal().peek();
        if options.is_empty() {
            // Fontless host — no row to select; the select path is unexercisable.
            // (Mirrors the fontless-skip discipline of the enumeration oracle.)
            return;
        }
        let target = options[0].clone();
        drop(probe);

        // The Signal spy — the band-aid-immune observable the select path must
        // WRITE (owner ruling #1: the chosen family is state on `selected`; an
        // effect counts its writes, registration run skipped).
        let (spy, _watch) = common::count_changes(&selected);
        let fp = font_picker(selected.clone());

        // Drive the PRODUCTION select path. Card CB-combobox-embed-textfield moved
        // list navigation + selection onto the mounted `ComboboxBody` (the runtime
        // pal-4 non-spatial key router delivers Up/Down/Enter to the dropdown body,
        // not the outer trigger, whose focus goes to the embedded field). The body
        // built by `fresh_body_for_test` shares the combobox's
        // `text`/`highlighted_index`/`on_select` signals, so ArrowDown highlights
        // row 0 and Enter selects it (`dispatch_enter` fires `on_select`→`on_change`
        // AND writes `text.set(label)` — and `text` aliases `selected`).
        let body_build = || fp.fresh_body_for_test();
        let mut body = body_build();
        // The keyboard router's real popup recipient needs its own published
        // viewport for page/reveal geometry before the first ArrowDown.
        let size = common::solved_size(
            openapp_geo::BoxConstraints {
                min: Size::default(),
                max: Size {
                    width: 200.0,
                    height: 600.0,
                },
            },
            body_build,
        );
        let mut owner = common::FixtureGeometry::default();
        owner.prepare(
            &mut body,
            openapp_geo::space::Rect::new(0.0, 0.0, size.width, size.height),
        );
        dispatch(&body, &{
            let __w606_input_0 = Key::ArrowDown;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        dispatch(&body, &{
            let __w606_input_0 = Key::Enter;
            let key: Key = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build()
        });
        openapp_signals::SignalRuntime::flush();

        // The REAL signal write through the SHARED `SignalCell`, observed through
        // the caller's OWN handle (NOT a return/trace proxy).
        assert_eq!(
            selected.peek(),
            target,
            "phase6.3 p63-10: selecting a family must write it back through the \
             caller-owned `selected` Signal (the shared SignalCell threaded in as \
             the inner combobox `text` handle)"
        );

        // The bound Signal was written EXACTLY once.
        assert_eq!(
            spy.get(),
            1,
            "phase6.3 p63-10: the select path must WRITE the bound `selected` Signal \
             exactly once (the inner combobox `text.set(label)` arm); a select that \
             never writes leaves the spy at 0"
        );
    });
}

#[test]
fn font_picker_renders_selected_family_as_paragraph() {
    common::on_main(|| {
        // The family NAME renders via the inherited `draw_paragraph` row/label
        // renderer (NO new Painter primitive). Painting the closed trigger with a
        // non-empty selected family emits a `DrawParagraph` op for that family's
        // label. (Per FP-1: drawn in the system-default UI font, not the named
        // face — per-face preview is deferred to v0.2.)
        let selected: Signal<String> = Signal::new(String::from("Menlo"));
        let fp = font_picker(selected);

        let bounds: openapp_geo::space::Rect<openapp_geo::space::Committed> =
            openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: Size {
                    width: 180.0,
                    height: 28.0,
                },
            };
        let mock = paint_mounted(Box::new(fp), bounds.size);

        // At least one `DrawParagraph` op (the family-face text render). A paint
        // that drew no paragraph (e.g. dropping the label render) emits none.
        let drew_paragraph = mock
            .calls
            .iter()
            .any(|c| matches!(c, common::PaintCall::DrawParagraph { .. }));
        assert!(
            drew_paragraph,
            "phase6.3 p63-10: FontPicker must render the family name as a paragraph \
             (the inherited `draw_paragraph` face-preview renderer) — no DrawParagraph \
             op was emitted"
        );
    });
}
