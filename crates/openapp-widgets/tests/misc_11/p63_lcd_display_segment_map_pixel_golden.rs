//! **phase6.3-PickersVisualControls LcdDisplay seven-segment SEGMENT_MAP
//! pixel golden — the per-glyph segment-lighting render contract
//! (source-presence guard for the not-yet-existing widget).**
//!
//! ┌──────────────────────────────────────────────────────────────────────┐
//! │ //! INTENTIONAL RED — EXPECTED TO FAIL until                          │
//! │ phase6.3-PickersVisualControls p63-13 (lcd-display).                  │
//! │                                                                       │
//! │ Gap: the entire `LcdDisplay` seven-segment widget + its SEGMENT_MAP   │
//! │   glyph→segment table are ABSENT.                                     │
//! │   - `crates/openapp-widgets/src/` declares NO `lcd_display.rs`, no    │
//! │     `pub struct LcdDisplay`, no `pub fn lcd_display`, and no          │
//! │     `SEGMENT_MAP` table (a comment-stripped grep for `LcdDisplay` /   │
//! │     `SEGMENT_MAP` over the whole crate `src/` tree is empty).         │
//! │   - `crates/openapp-widgets/src/lib.rs` has NO `mod lcd_display;` and │
//! │     NO `pub use lcd_display::{ lcd_display, LcdDisplay };` re-export.  │
//! │   - `crates/openapp/src/lib.rs`'s `pub mod prelude { .. }` block      │
//! │     (~lib.rs:1390) does NOT name `lcd_display` / `LcdDisplay`.        │
//! │                                                                       │
//! │ Why a SOURCE-PRESENCE guard (greenfield, NOT a behavioral pixel       │
//! │   golden): the SEGMENT_MAP lighting contract IS a PIXEL golden — the  │
//! │   planned execution witness renders `LcdDisplay::new("8")` into a     │
//! │   real Skia raster surface via `common::{new_skia_surface,           │
//! │   render_one_frame, read_pixel}`, samples the 7 canonical            │
//! │   segment-center pixels (all 7 must be lit / non-white), then        │
//! │   renders `LcdDisplay::new("1")` and asserts EXACTLY the two         │
//! │   right-side (b,c) segment centers are lit while the other 5 are     │
//! │   background/dim — the lit/dim decision per center pixel read from    │
//! │   the rasterized surface (read_pixel BGRA→RGBA,                      │
//! │   p4_14_painted_pixels.rs:31), NOT a return value. But a behavioral  │
//! │   pixel golden that CONSTRUCTS `LcdDisplay::new("8")` cannot COMPILE  │
//! │   today — the symbol does not exist, so it fails at link/compile,    │
//! │   NOT at a genuine downstream pixel assertion. Per the GREENFIELD     │
//! │   spec_red idiom (WORKFLOW_PLANNING_GUIDE.md "RED tests on main are   │
//! │   the point"; mirror the sibling `color_picker_sv_gradient_golden_   │
//! │   pixel.rs`), this witness instead reads the live `openapp-widgets` / │
//! │   `openapp` SOURCE at runtime, STRIPS comments, and asserts the FULL  │
//! │   spec'd render mechanism — the SEGMENT_MAP table, the per-segment    │
//! │   `fill_rrect` bar paint, the self-managing `MaybeSignal` read, and   │
//! │   BOTH public-surface re-exports — are present in live                │
//! │   (comment-stripped) code. It references NO crate symbols (only      │
//! │   `std::fs` + `env!("CARGO_MANIFEST_DIR")`), so it COMPILES           │
//! │   regardless and fails STRUCTURALLY at the presence assertion —      │
//! │   never a compile error nor a missing-file panic dressed up as the    │
//! │   assertion (an absent file => the assertion fails with a clear RED   │
//! │   message).                                                           │
//! │                                                                       │
//! │ The load-bearing PIXEL acceptance (real Skia framebuffer probing the  │
//! │   7 segment-center pixels: '8'=all-7-lit; '1'=exactly-b,c-lit /       │
//! │   other-5-dim) is the behavioral golden the execution card authors    │
//! │   once `LcdDisplay` / `lcd_display` can be NAMED                      │
//! │   (`tests/p63_lcd_display_segment_map_pixel.rs`, painted via          │
//! │   `common::render_one_frame` on a raster surface, mirroring           │
//! │   `p4_14_painted_pixels.rs`); THIS guard pins the SEGMENT_MAP         │
//! │   observable + the bar-paint render-mechanism source + BOTH umbrella  │
//! │   re-exports so a band-aid behavioral pass cannot ship without the    │
//! │   spec'd glyph→segment table driving per-segment `fill_rrect` bars.   │
//! │                                                                       │
//! │ Greens on: adding `crates/openapp-widgets/src/lcd_display.rs` with    │
//! │   the `SEGMENT_MAP` glyph→7-segment table + a `LcdDisplay` whose      │
//! │   paint emits per-segment `fill_rrect` bars at the 7 canonical        │
//! │   positions (consulting `SEGMENT_MAP[glyph]` so '8' lights all 7 and  │
//! │   '1' lights exactly segments b,c), the value read via a              │
//! │   `MaybeSignal` in paint (self-managing, react-gap-safe — NOT a       │
//! │   `dynamic()`/`show()` reactive subtree-swap node on the prod-dead    │
//! │   finalize(queue) path), re-exported from BOTH the openapp-widgets    │
//! │   umbrella AND the top-level `openapp` prelude block.                 │
//! │                                                                       │
//! │ AP#18 revert-replay: reverting the SEGMENT_MAP lookup (lighting all   │
//! │   segments unconditionally, or none) re-REDs the behavioral golden —  │
//! │   '1' would then light 7 (or 0) at the sampled centers; and deleting  │
//! │   the SEGMENT_MAP table, the per-segment `fill_rrect` bar paint, or   │
//! │   EITHER umbrella re-export must re-RED THIS source-presence guard.   │
//! │                                                                       │
//! │ DO NOT delete this test. DO NOT `#[ignore]` it. DO NOT comment it     │
//! │   out. DO NOT weaken or invert its assertions. It is a               │
//! │   falsifiable, executable acceptance gate that flips GREEN only       │
//! │   when the real production wiring lands (see                          │
//! │   WORKFLOW_PLANNING_GUIDE.md "RED tests on main are the point").      │
//! │                                                                       │
//! │ Registry: docs/build/phase6.3-PickersVisualControls/INDEX.md          │
//! └──────────────────────────────────────────────────────────────────────┘
//!
//! # What this witness pins (band-aid-immune, comment-stripped source)
//!
//! 1. **The widget + free builder** (`openapp-widgets`): a `lcd_display.rs`
//!    module declaring `pub struct LcdDisplay` + a free constructor
//!    `pub fn lcd_display(..)` (mirroring `pub fn slider(..)` / `pub struct
//!    Slider`).
//! 2. **The SEGMENT_MAP observable** (`openapp-widgets`): a `SEGMENT_MAP`
//!    glyph→seven-segment table — the per-glyph segment-lighting decision the
//!    pixel golden samples (which of the 7 segment-center pixels are lit for a
//!    given character). A widget that lights ALL segments unconditionally (no
//!    table) is the AP#18 revert arm — '1' would light all 7 — so the table
//!    token must be present.
//! 3. **The seven-segment BAR render mechanism** (`openapp-widgets`): the
//!    `LcdDisplay` paint body emits per-segment `fill_rrect` bars (the lit
//!    segments), NOT a single flat fill / a text glyph. Pin the `fill_rrect`
//!    call alongside the table so the segments are drawn as the spec'd
//!    rounded bars.
//! 4. **The self-managing reactive shape** (react-gap-safe, P0): `LcdDisplay`
//!    holds a caller-supplied `MaybeSignal` value it reads in its OWN paint
//!    (via `.get()`) and peeks in `accessibility()` (via `.peek()`) — NOT a
//!    `dynamic()`/`show()` reactive subtree-swap node (the prod-dead
//!    finalize(queue) path). Pin the `MaybeSignal` field type + the
//!    `impl Into<MaybeSignal` builder idiom.
//! 5. **The dual public surface**: `lcd_display` / `LcdDisplay` re-exported
//!    from BOTH the `openapp-widgets` umbrella (`crates/openapp-widgets/src/lib.rs`)
//!    AND the top-level `openapp` prelude block (`crates/openapp/src/lib.rs`'s
//!    `pub mod prelude { .. }`). The prelude body is EXTRACTED (only the text
//!    inside `pub mod prelude { .. }`) so a top-level `pub use openapp_widgets`
//!    OUTSIDE the prelude cannot false-GREEN the prelude guard.
//!
//! Run (single named target only):
//! ```text
//! cargo test -p openapp-widgets --test p63_lcd_display_segment_map_pixel_golden
//! ```

// NOTE: references NO crate symbols — only `std::fs` + `env!`. Compiles on any
// tree; fails STRUCTURALLY at the presence assertions while the widget is absent.

fn try_read_relative(relative_path: &str) -> Option<String> {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    std::fs::read_to_string(&abs).ok()
}

/// Strip `/* */` block comments AND `//` line comments so a doc-comment, a
/// `//!` module-doc mention, or a commented-out stub cannot false-GREEN any
/// guard below.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comment-stripped, whitespace-normalized concatenation of every `.rs` file
/// under a sibling crate's `src/` (recursive). The maker MAY name the
/// segment-bar geometry helpers however they like; concatenating the whole
/// `src/` tree pins the render MECHANISM (the SEGMENT_MAP table + the
/// `fill_rrect` bars + the `MaybeSignal` read) without false-REDing on a
/// private-fn-name choice. (The umbrella RE-EXPORT guards DO pin exact
/// `lib.rs` files.)
fn crate_src_concat_norm(crate_rel: &str) -> String {
    let root = format!("{}/{}/src", env!("CARGO_MANIFEST_DIR"), crate_rel);
    let mut buf = String::new();
    let mut stack = vec![std::path::PathBuf::from(&root)];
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

// openapp-widgets is the host crate (CARGO_MANIFEST_DIR).
fn widgets_src_norm() -> String {
    crate_src_concat_norm(".")
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 1 — the widget type + free builder constructor + the self-managing
//           `MaybeSignal` reactive shape (react-gap-safe). A `lcd_display.rs`
//           module declaring `pub struct LcdDisplay` + `pub fn lcd_display`,
//           holding a caller-supplied `MaybeSignal` value (read in its OWN
//           paint), NOT a dynamic()/show() reactive subtree-swap node.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn lcd_display_widget_type_builder_and_self_managing_signal_present() {
    let w = widgets_src_norm();
    assert!(
        !w.is_empty(),
        "RED (setup): crates/openapp-widgets/src/ produced no readable .rs source — \
         re-anchor this witness if the crate moved. \
         (INDEX docs/build/phase6.3-PickersVisualControls/INDEX.md)"
    );

    // The widget type + free builder constructor (mirroring `slider` / `Slider`).
    assert!(
        w.contains("pub struct LcdDisplay"),
        "phase6.3 p63-13 (lcd-display): crates/openapp-widgets/src/ must declare \
         `pub struct LcdDisplay` (a self-managing seven-segment widget), but it is \
         absent in live (comment-stripped) code. (gap: no lcd_display.rs in \
         crates/openapp-widgets/src/.)"
    );
    assert!(
        w.contains("pub fn lcd_display"),
        "phase6.3 p63-13 (lcd-display): crates/openapp-widgets/src/ must declare the free \
         constructor `pub fn lcd_display(..)` (mirroring `pub fn slider(..)`), but \
         it is absent in live code."
    );

    // React-gap-safe shape: a caller-supplied `MaybeSignal` value the widget
    // reads in its OWN paint — NOT a dynamic()/show() reactive subtree-swap node
    // (the prod-dead finalize(queue) path). Pin the `MaybeSignal` field type +
    // the `impl Into<MaybeSignal` builder idiom (the public-widget consuming
    // builder convention).
    assert!(
        w.contains("MaybeSignal"),
        "phase6.3 p63-13 (lcd-display): LcdDisplay must hold a caller-supplied `MaybeSignal` \
         value it reads in its own paint via `.get()` (self-managing, \
         react-gap-safe — NOT a dynamic()/show() reactive node on the prod-dead \
         finalize(queue) path), mirroring Slider's signal-backed state. The \
         `MaybeSignal` type is absent in live code."
    );
    assert!(
        w.contains("impl Into<MaybeSignal"),
        "phase6.3 p63-13 (lcd-display): the LcdDisplay value builder must take \
         `impl Into<MaybeSignal<..>>` (the public-widget consuming-builder idiom \
         the catalog uses, e.g. checkbox.rs `is_disabled`), so callers can pass a \
         static string OR a live signal, but the builder bound is absent in live \
         code."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 2 — the SEGMENT_MAP observable + the seven-segment BAR render
//           mechanism: a `SEGMENT_MAP` glyph→7-segment table (the per-glyph
//           lighting decision the pixel golden samples) driving per-segment
//           `fill_rrect` bars (NOT a single flat fill / a text glyph). A
//           widget that lights all segments unconditionally (no table) is the
//           AP#18 revert arm — '1' would light all 7 — so the table token
//           must be present alongside the bar-paint call.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn lcd_display_segment_map_table_and_fill_rrect_bars_present() {
    let w = widgets_src_norm();
    assert!(
        !w.is_empty(),
        "RED (setup): crates/openapp-widgets/src/ produced no readable .rs source — \
         re-anchor this witness if the crate moved. \
         (INDEX docs/build/phase6.3-PickersVisualControls/INDEX.md)"
    );

    // The SEGMENT_MAP glyph→segment table — the band-aid-immune observable. The
    // lit/dim decision per segment-center pixel that the behavioral golden
    // samples is THIS table. A flat "light everything" render (the AP#18 revert)
    // carries no SEGMENT_MAP — '8' and '1' would render identically. Pin the
    // table token.
    assert!(
        w.contains("SEGMENT_MAP"),
        "phase6.3 p63-13 (lcd-display): crates/openapp-widgets/src/ must declare the \
         `SEGMENT_MAP` glyph→seven-segment lighting table — the per-glyph \
         segment-lighting observable the pixel golden samples (so '8' lights all 7 \
         and '1' lights exactly segments b,c). It is absent in live \
         (comment-stripped) code. (AP#18: a render that lights all segments \
         unconditionally — no SEGMENT_MAP — would make '1' light all 7; the table \
         token is what forbids that band-aid.)"
    );

    // The seven-segment BAR render mechanism: per-segment `fill_rrect` bars (the
    // lit segments are drawn as rounded bars, NOT a flat fill nor a text glyph).
    assert!(
        w.contains("fill_rrect"),
        "phase6.3 p63-13 (lcd-display): LcdDisplay::paint must draw the lit segments as \
         per-segment `fill_rrect` bars (consulting SEGMENT_MAP for which to light), \
         but the `fill_rrect` call is absent in live code. (A single flat fill or a \
         text glyph is the wrong/cheap render; the golden probes the 7 \
         segment-center pixels.)"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 3 — the openapp-widgets umbrella re-export: `lcd_display` /
//           `LcdDisplay` reach `crates/openapp-widgets/src/lib.rs` via a
//           `pub use <mod>::{ ... };` block (the same-crate idiom), plus the
//           `mod lcd_display;` declaration.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn lcd_display_reexported_from_widgets_umbrella() {
    let src = match try_read_relative("src/lib.rs") {
        Some(s) => s,
        None => panic!(
            "RED (setup): expected crates/openapp-widgets/src/lib.rs — re-anchor \
             this witness if the crate moved. \
             (INDEX docs/build/phase6.3-PickersVisualControls/INDEX.md)"
        ),
    };
    let norm = normalize_ws(&strip_comments(&src));

    // The module must be declared (`mod lcd_display;` — possibly `pub mod`).
    assert!(
        norm.contains("mod lcd_display"),
        "phase6.3 p63-13 (lcd-display): crates/openapp-widgets/src/lib.rs must declare \
         `mod lcd_display;` (mirroring `mod slider;`), but it is absent in live \
         (comment-stripped) code."
    );

    // Each symbol must appear as a whole item in SOME `pub use <mod>::{ ... };`
    // brace-list block (word-boundary safe — `lcd_display` does not satisfy
    // `LcdDisplay`'s check and vice-versa).
    let reexported = |item: &str| -> bool {
        norm.split("pub use ").skip(1).any(|seg| {
            let block = seg.split("};").next().unwrap_or(seg);
            match block.find('{') {
                Some(open) => block[open + 1..]
                    .split([',', ' ', '{', '}'])
                    .any(|tok| tok.trim() == item),
                None => false,
            }
        })
    };

    for item in ["lcd_display", "LcdDisplay"] {
        assert!(
            reexported(item),
            "phase6.3 p63-13 (lcd-display): the openapp-widgets umbrella \
             (crates/openapp-widgets/src/lib.rs) must re-export `{item}` via a \
             `pub use lcd_display::{{ ... {item} ... }};` block, but it is absent in \
             live (comment-stripped) code. (AP#18: deleting this re-export must \
             re-RED this guard.)"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 4 — the TOP-LEVEL `openapp` PRELUDE re-export. `lcd_display` /
//           `LcdDisplay` must reach the literal `pub mod prelude { .. }` block
//           in crates/openapp/src/lib.rs (the surface where `slider` / `Slider`
//           reach app code via `use openapp::prelude::*;`). The prelude BODY is
//           EXTRACTED so a top-level `pub use openapp_widgets` OUTSIDE the
//           prelude (there are several) cannot false-GREEN this guard.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn lcd_display_reexported_from_top_level_prelude_block() {
    let src = match try_read_relative("../openapp/src/lib.rs") {
        Some(s) => s,
        None => panic!(
            "RED (setup): expected crates/openapp/src/lib.rs (the top-level umbrella, \
             sibling of openapp-widgets) — re-anchor this witness if the layout \
             moved. (INDEX docs/build/phase6.3-PickersVisualControls/INDEX.md)"
        ),
    };
    let norm = normalize_ws(&strip_comments(&src));

    // Extract ONLY the body inside `pub mod prelude { .. }` via brace-depth
    // matching (the prelude may nest braces in `pub use crate::{ .. }` blocks).
    let prelude_body = extract_brace_block(&norm, "pub mod prelude");
    assert!(
        prelude_body.is_some(),
        "RED (setup): crates/openapp/src/lib.rs must contain a `pub mod prelude {{ .. }}` \
         block (~lib.rs:1390) — it was not found in live (comment-stripped) code. \
         The dual-pin contract requires the prelude block to exist so a top-level-only \
         add cannot false-GREEN. (INDEX docs/build/phase6.3-PickersVisualControls/INDEX.md)"
    );
    let prelude_body = prelude_body.unwrap();

    // Within the prelude body, each symbol must appear as a whole item inside
    // SOME `pub use ...::{ ... };` brace-list block.
    let reexported_in_prelude = |item: &str| -> bool {
        prelude_body.split("pub use ").skip(1).any(|seg| {
            let block = seg.split("};").next().unwrap_or(seg);
            match block.find('{') {
                Some(open) => block[open + 1..]
                    .split([',', ' ', '{', '}'])
                    .any(|tok| tok.trim() == item),
                None => false,
            }
        })
    };

    for item in ["lcd_display", "LcdDisplay"] {
        assert!(
            reexported_in_prelude(item),
            "phase6.3 p63-13 (lcd-display): the top-level `openapp` PRELUDE block \
             (`pub mod prelude {{ .. }}`, crates/openapp/src/lib.rs:~1390 — DISTINCT \
             from the top-level `pub use openapp_widgets` blocks OUTSIDE the prelude) \
             must re-export `{item}` via `pub use crate::{{ ... {item} ... }};` (or \
             `pub use openapp_widgets::{{ .. }}`), the surface where `slider` / \
             `Slider` reach app code via `use openapp::prelude::*;`, but it is absent \
             from the prelude BODY in live code. (AP#18: deleting the prelude \
             re-export must re-RED this guard — a top-level-only add does NOT \
             satisfy it.)"
        );
    }
}

/// Return the brace-balanced body that follows `marker` (the text between its
/// first `{` and the matching `}`), or `None` if absent / unbalanced. Operates
/// on already-comment-stripped, whitespace-normalized input so brace counting is
/// not fooled by braces inside comments or string/char literals (the prelude
/// block contains none in practice).
fn extract_brace_block(src: &str, marker: &str) -> Option<String> {
    let start = src.find(marker)?;
    let after = &src[start + marker.len()..];
    let open_rel = after.find('{')?;
    let bytes = after.as_bytes();
    let mut depth = 0usize;
    let mut i = open_rel;
    let body_start = open_rel + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(after[body_start..i].to_string());
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}
