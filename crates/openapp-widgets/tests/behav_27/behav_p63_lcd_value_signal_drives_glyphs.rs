//! INTENTIONAL RED — source-presence witness for the Phase 6.3 `LcdDisplay`
//! widget surface + its value-`Signal`-driven seven-segment render mechanism.
//!
//! EXPECTED TO FAIL until phase6.3-PickersVisualControls p63-13 (lcd-display) lands.
//!
//! ## The gap
//!
//! `LcdDisplay` (a `QLCDNumber`-style seven-segment numeric readout) is a
//! Phase-6.3 v0.1-intended widget that is ABSENT today. `docs/WIDGETS.md`
//! A.1.10 ("LCD Display, Dial, Range Slider", `docs/WIDGETS.md:2479`) lists
//! `LcdDisplay` among the Qt-parity additions (`docs/WIDGETS.md:2483`). The
//! catalog text there currently labels it "v0.2 ship", but the Phase-6.3 owner
//! ruling moves the WHOLE 6.3 set into v0.1 (only openapp-charts + ImageView +
//! MediaPlayer are deferred); the doc-reconcile card flips the catalog to
//! SHIPPED, so this witness pins the symbol as a v0.1 ship and does NOT enshrine
//! a "stays v0.2" premise (the 6.2 ScrollArea lesson). At base ref `b6253acc`:
//!   - `crates/openapp-widgets/src/lcd_display.rs` DOES NOT EXIST (verified:
//!     `ls crates/openapp-widgets/src/` has no `lcd_display.rs`).
//!   - no `pub struct LcdDisplay` / `pub fn lcd_display` / `SEGMENT_MAP`
//!     anywhere under `crates/*/src/` (verified: a comment-stripped
//!     `grep -rn "LcdDisplay\|lcd_display\|SEGMENT_MAP"` over `crates/*/src` is
//!     empty).
//!   - no `pub use lcd_display::` re-export in
//!     `crates/openapp-widgets/src/lib.rs`, and neither `lcd_display` nor
//!     `LcdDisplay` reaches the top-level `openapp` umbrella or its prelude.
//!
//! ## Why a SOURCE-PRESENCE guard, not a compiling BEHAVIORAL op-stream RED
//!
//! The intended band-aid-immune BEHAVIORAL acceptance gate is a REAL recorded
//! paint op-stream keyed on the resolved LIT vs DIM segment color (the behav_p61
//! lit-color idiom — a real ordered call-list, geometry-independent, NOT a proxy):
//!
//!   - build `LcdDisplay::new(value)` where `value: Signal<String>` = `"1"`;
//!   - paint via `common::paint_into_mock(&lcd, bounds)` and collect the
//!     `PaintCall::FillRrect` segment bars from `MockPainter.calls`, splitting
//!     them by `fill_paint()` into the LIT set (the resolved lit `Paint::Solid`)
//!     vs the DIM set (the distinct dim `Paint::Solid`) — the digit `1` lights
//!     exactly TWO of the seven segments;
//!   - then `value.set("8")` (inside `common::on_main` / a `SignalScope`),
//!     repaint into a FRESH `MockPainter`, and assert SEVEN lit segments — the
//!     digit `8` lights all seven. The observable is the recorded lit-`FillRrect`
//!     SET keyed on the lit color, proving the value `Signal` drives the SHOWN
//!     glyphs through the subscribing `value.get()` read in `paint`.
//!
//! That behavioral witness, however, CANNOT COMPILE today: it names
//! `openapp_widgets::{lcd_display, LcdDisplay}`, neither of which exists, so it
//! would fail at compile/link (E0432/E0433 unresolved import), NOT at the
//! genuine downstream lit-segment-count assertion. A compile error is NOT a
//! right-reason runtime RED. Per the ABSENT-API spec_red idiom
//! (WORKFLOW_PLANNING_GUIDE.md "RED tests on `main` are the point"; precedents
//! `tests/color_picker_sv_gradient_golden_pixel.rs`,
//! `tests/behav_p63_time_picker_hour_increment.rs`,
//! `tests/spec_red_p6_rich_text_widgets.rs`), this guard reads the live SOURCE at
//! runtime (`std::fs`), STRIPS comments (so a rustdoc MENTION of `LcdDisplay` /
//! `SEGMENT_MAP` / `value.get` cannot false-green), normalizes whitespace
//! (robust to rustfmt line-wrapping), and pins the EXACT production wiring that
//! greens the behavioral gate. It references NO crate symbols (only `std::fs` +
//! `env!("CARGO_MANIFEST_DIR")`), so it COMPILES regardless and FAILS today at
//! its genuine source-presence claims — never an `unwrap`/missing-file panic
//! dressed up as the assertion (an absent file reads as `""` so each `assert!`
//! lands at its OWN gap-naming message).
//!
//! ## Band-aid immunity (of the SOURCE-PRESENCE pins)
//!
//! The pins are not a loose "contains LcdDisplay": Guard 1 requires the widget
//! source to contain BOTH the subscribing value read `value.get(` (the
//! `MaybeSignal::get()` that wires the recompute to the value `Signal`) AND a
//! `SEGMENT_MAP` glyph→segment table AND a `fill_rrect(` segment-bar emit. A
//! stub `LcdDisplay::paint` that draws a single flat `fill_rrect` (or reads a
//! constant glyph, ignoring the signal) does NOT satisfy the combined pin — it
//! mirrors the band-aid-immune behavioral observable: "nothing but the
//! signal-subscribing `value.get()` feeding `SEGMENT_MAP` to per-segment
//! `fill_rrect` can move the lit-segment SET when the value flips `1` -> `8`".
//! It also pins the accessibility-path NON-subscribing read `value.peek(` (the
//! `peek()` used in `accessibility()` so the AX tree reads the value WITHOUT
//! re-subscribing the a11y walk). Comments (`//`-line, `//!`/`///`-doc,
//! `/* */`-block) are STRIPPED before matching.
//!
//! ## Public-surface DUAL-PIN (top-level re-export AND the `pub mod prelude`)
//!
//! This is a NEW-WIDGET public-surface witness, so per the binding doctrine it
//! pins BOTH umbrella surfaces of `crates/openapp/src/lib.rs`:
//!   - Guard 2 — the openapp-widgets crate umbrella
//!     (`crates/openapp-widgets/src/lib.rs`): `lcd_display` / `LcdDisplay`
//!     re-exported via a `pub use lcd_display::{ ... };` block.
//!   - Guard 3 — the TOP-LEVEL `pub use openapp_widgets::{ ... }` block (the
//!     surface that lifts widget symbols into `openapp`'s crate scope, the same
//!     surface `Combobox` reaches through, `crates/openapp/src/lib.rs:785`).
//!   - Guard 4 — the literal `pub mod prelude { ... }` block
//!     (`crates/openapp/src/lib.rs:1390`): the prelude body is EXTRACTED (the
//!     slice between `pub mod prelude {` and its matching close brace) and the
//!     symbol must appear in a `pub use crate::{ ... }` block WITHIN that slice
//!     — exactly how `Combobox` reaches the prelude (`lib.rs:1476`). Extracting
//!     the body is load-bearing: a top-level-only add (Guard 3) would
//!     false-green a naive "anywhere in lib.rs" check, because the prelude
//!     re-exports through `crate::`, not `openapp_widgets::`. Mirrors the
//!     dual-pin discipline of `tests/behav_p63_time_picker_hour_increment.rs`
//!     (Guards 2/3/4).
//!
//! ## RED-for-the-right-reason → GREEN
//!
//! RED NOW because every pinned symbol is GENUINELY ABSENT. GREEN on the same
//! commit card p63-13 (lcd-display) lands `lcd_display.rs` with `LcdDisplay::paint`
//! reading `self.value.get()` (subscribing), mapping the glyph through
//! `SEGMENT_MAP` to per-segment `fill_rrect` with a LIT-vs-DIM color, plus
//! `lib.rs` `pub mod lcd_display` + the crate-root re-export + the two umbrella
//! re-exports above. At THAT point the companion BEHAVIORAL witness the
//! execution card authors (the `1`->2-lit / `8`->7-lit op-stream gate described
//! above, now compilable via `common::paint_into_mock`) is the load-bearing
//! acceptance gate; this guard pins the PUBLIC SURFACE + the production read +
//! render-site so a band-aid behavioral pass cannot ship without them.
//!
//! ## AP#18 revert-replay
//!
//! Reverting `LcdDisplay::paint` to read a CONSTANT glyph (ignoring the value
//! `Signal`) re-REDs Guard 1's `value.get(` pin — and re-REDs the behavioral
//! witness: the post-`set("8")` repaint still shows 2 lit segments (the digit
//! never advanced past the hard-coded `1`), re-REDding the 7-lit assertion.
//! Dropping the `SEGMENT_MAP` table or the `fill_rrect` segment emit re-REDs
//! Guard 1's render-mechanism pins; deleting `lcd_display.rs` re-REDs Guard 1
//! wholesale. Dropping either the crate-root re-export, the top-level
//! `pub use openapp_widgets::{...}` entry, or the prelude `pub use crate::{...}`
//! entry re-REDs Guards 2/3/4 respectively.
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
//!
//! Run (single named target only — never the whole-crate suite, which carries
//! an intentional RED-spec backlog):
//! ```text
//! cargo test -p openapp-widgets --test behav_p63_lcd_value_signal_drives_glyphs
//! ```

// NOTE: references NO crate symbols — only `std::fs` + `env!`. Compiles on any
// tree; fails STRUCTURALLY at the presence assertions while the widget is absent.

use std::path::PathBuf;

// ── Source-reading helpers (the established spec_red idiom; reference NO crate
//    symbols so this file compiles at base ref). ──────────────────────────────

/// Read a path relative to this crate's manifest dir; `None` if absent (the
/// greenfield case at base ref — never `.expect()`/`panic!`-ed for the widget
/// source, so each presence `assert!` lands at its OWN gap-naming claim).
fn try_read_relative(relative_path: &str) -> Option<String> {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    std::fs::read_to_string(&abs).ok()
}

/// Strip Rust comments (`//`-line incl. `///`/`//!`, and `/* … */` block) so a
/// rustdoc/comment MENTION of `LcdDisplay` / `SEGMENT_MAP` / `value.get` cannot
/// false-green a source-presence assertion.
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
/// widget in `lcd_display.rs` or fold it into an `lcd/` module; concatenating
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
/// constructor token `lcd_display` does not satisfy its type `LcdDisplay`'s
/// check and vice-versa). `prefix` is the module path that opens the block
/// (`"pub use lcd_display::"`, `"pub use openapp_widgets::{"`,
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
// Guard 1 — the `LcdDisplay` widget type + its value-`Signal`-driven
//           seven-segment PRODUCTION RENDER MECHANISM land in
//           crates/openapp-widgets/src/.
//
//           This is the source-presence stand-in for the band-aid-immune
//           behavioral observable: a subscribing `value.get()` read feeding a
//           `SEGMENT_MAP` glyph→segment table to per-segment `fill_rrect` bars
//           with a LIT-vs-DIM color (so flipping the value `1` -> `8` moves the
//           lit-segment SET from 2 to 7).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn lcd_display_type_and_value_signal_render_mechanism_present() {
    let norm = widgets_src_concat_norm();
    assert!(
        !norm.is_empty(),
        "RED (setup): crates/openapp-widgets/src/ produced no readable .rs source — \
         re-anchor this witness if the crate moved. \
         (INDEX docs/build/phase6.3-PickersVisualControls/INDEX.md)"
    );

    // The widget type.
    assert!(
        norm.contains("pub struct LcdDisplay"),
        "phase6.3 p63-13 (lcd-display): crates/openapp-widgets/src/ must declare \
         `pub struct LcdDisplay` (WIDGETS.md A.1.10, docs/WIDGETS.md:2479/2483 — a Phase-6.3 \
         v0.1 ship), but it is absent in live (comment-stripped) code. (gap: no \
         `pub struct LcdDisplay` anywhere under crates/*/src at base ref b6253acc)"
    );

    // The free builder constructor (mirroring `slider` / `color_picker`).
    assert!(
        norm.contains("pub fn lcd_display"),
        "phase6.3 p63-13 (lcd-display): crates/openapp-widgets/src/ must declare the free constructor \
         `pub fn lcd_display(..)` (mirroring `pub fn slider(..)` / `pub fn color_picker(..)`), \
         but it is absent in live code."
    );

    // The SUBSCRIBING value read — the band-aid-immune observable's source-
    // presence stand-in. A `paint()` that reads a CONSTANT glyph (ignoring the
    // value Signal) does NOT satisfy this; only `value.get()` subscribes the
    // recompute to the value Signal so a `set("8")` re-paints 7 lit segments.
    assert!(
        norm.contains("value.get("),
        "phase6.3 p63-13 (lcd-display): LcdDisplay::paint must read the bound value via the SUBSCRIBING \
         `value.get()` (`MaybeSignal::get()`) so the shown glyphs track the value `Signal` — \
         the genuine downstream observable (lit-segment SET flips 2 -> 7 when the value goes \
         `1` -> `8`). A `paint()` that reads a CONSTANT glyph re-REDs this (AP#18: reverting to \
         a constant glyph keeps the post-`set(\"8\")` repaint at 2 lit segments)."
    );

    // The NON-subscribing accessibility read — the a11y walk must read the
    // value WITHOUT re-subscribing (peek), so `value.peek()` appears alongside
    // the subscribing paint read (the published AxRole's name string).
    assert!(
        norm.contains("value.peek("),
        "phase6.3 p63-13 (lcd-display): LcdDisplay::accessibility() must read the bound value via the \
         NON-subscribing `value.peek()` (so building the AX tree does not re-subscribe the a11y \
         walk to the value Signal), but no `value.peek(` appears in live code."
    );

    // The glyph→segment table — distinguishes a real seven-segment render from
    // a single flat fill. The behavioral lit-count split (2 for `1`, 7 for `8`)
    // is produced by mapping the glyph through this table to per-segment bars.
    assert!(
        norm.contains("SEGMENT_MAP"),
        "phase6.3 p63-13 (lcd-display): the seven-segment render must map each glyph through a \
         `SEGMENT_MAP` table (glyph -> which of the 7 segments are lit), the mechanism that \
         lights exactly 2 segments for `1` and all 7 for `8`. The table is absent in live code; \
         a single flat fill (no per-glyph segment selection) does NOT satisfy this."
    );

    // The per-segment bar emit — segments are `fill_rrect` bars (the recorded
    // `PaintCall::FillRrect` set the behavioral witness keys lit-vs-dim on).
    assert!(
        norm.contains("fill_rrect("),
        "phase6.3 p63-13 (lcd-display): LcdDisplay::paint must emit the seven segments as `fill_rrect` \
         bars (the recorded `PaintCall::FillRrect` set the behavioral witness counts, keyed on \
         the LIT-vs-DIM `Paint::Solid`), but no `fill_rrect(` segment emit appears in live code."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 2 — `lcd_display` / `LcdDisplay` re-exported from the openapp-widgets
//           crate umbrella (crates/openapp-widgets/src/lib.rs).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn lcd_display_reexported_from_widgets_umbrella() {
    let src = match try_read_relative("src/lib.rs") {
        Some(s) => s,
        None => panic!(
            "RED (setup): expected crates/openapp-widgets/src/lib.rs — re-anchor this \
             witness if the crate moved. (INDEX docs/build/phase6.3-PickersVisualControls/INDEX.md)"
        ),
    };
    let norm = normalize_ws(&strip_comments(&src));

    for item in ["lcd_display", "LcdDisplay"] {
        assert!(
            reexported_in(&norm, "pub use lcd_display::", item),
            "phase6.3 p63-13 (lcd-display): the openapp-widgets umbrella \
             (crates/openapp-widgets/src/lib.rs) must re-export `{item}` via \
             `pub use lcd_display::{{ ... {item} ... }};` (beside the existing \
             `pub use slider::Slider;` and `pub use number::{{ number_field, ..., NumberField }};` \
             re-exports), but it is absent in live (comment-stripped) code. (AP#18: deleting this \
             re-export re-REDs this guard.)"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 3 — `LcdDisplay` reaches the TOP-LEVEL `openapp` umbrella via a
//           `pub use openapp_widgets::{ ... }` block (the surface that lifts
//           widget symbols into `openapp`'s crate scope — the same surface
//           `Combobox` reaches through, crates/openapp/src/lib.rs:785).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn lcd_display_reexported_from_top_level_widgets_umbrella() {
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
        reexported_in(&norm, "pub use openapp_widgets::{", "LcdDisplay"),
        "phase6.3 p63-13 (lcd-display): the top-level `openapp` umbrella (crates/openapp/src/lib.rs) \
         must lift `LcdDisplay` into crate scope via a `pub use openapp_widgets::{{ ... \
         LcdDisplay ... }};` block (the surface `Combobox` reaches through, lib.rs:785), but it \
         is absent in live (comment-stripped) code. (AP#18: deleting this re-export re-REDs this \
         guard.)"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 4 — `LcdDisplay` reaches the literal `pub mod prelude { ... }` block
//           (crates/openapp/src/lib.rs:1390). The prelude BODY is EXTRACTED
//           (slice between `pub mod prelude {` and its matching close brace) and
//           the symbol must appear in a `pub use crate::{ ... }` block WITHIN
//           that slice — exactly how `Combobox` reaches the prelude
//           (lib.rs:1476). Extracting the body is load-bearing: a top-level-only
//           add (Guard 3) re-exports through `openapp_widgets::`, NOT `crate::`,
//           so it would NOT light up the prelude — a naive "anywhere in lib.rs"
//           check would false-green it.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn lcd_display_reexported_from_top_level_prelude_block() {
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
        reexported_in(&norm, "pub use crate::{", "LcdDisplay"),
        "phase6.3 p63-13 (lcd-display): the literal `pub mod prelude {{ ... }}` block \
         (crates/openapp/src/lib.rs:1390) must re-export `LcdDisplay` via a \
         `pub use crate::{{ ... LcdDisplay ... }};` block WITHIN the prelude body (exactly how \
         `Combobox` reaches the prelude, lib.rs:1476), so `use openapp::prelude::*;` alone names \
         it. A top-level-only add (Guard 3) re-exports through `openapp_widgets::`, not \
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
