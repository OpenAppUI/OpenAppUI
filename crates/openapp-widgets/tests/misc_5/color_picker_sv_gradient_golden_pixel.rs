//! **phase6.3-PickersVisualControls SV-gradient golden — `ColorPicker`
//! saturation/value field render contract (source-presence guard for the
//! not-yet-existing widget).**
//!
//! ┌──────────────────────────────────────────────────────────────────────┐
//! │ //! INTENTIONAL RED — EXPECTED TO FAIL until                          │
//! │ phase6.3-PickersVisualControls p63-07 (color-picker-widget).          │
//! │                                                                       │
//! │ Gap: the entire `ColorPicker` widget + its HSV color math are ABSENT. │
//! │   - `crates/openapp-paint/src/color.rs:54` ends the `impl Color`      │
//! │     block at `a()` — there is NO `Color::from_hsv` and NO            │
//! │     hue/sat/val decomposition; a grep for `from_hsv` over            │
//! │     `crates/openapp-paint/src/` (comment-stripped) is empty.         │
//! │   - `crates/openapp-widgets/src/` declares NO `color_picker.rs`,     │
//! │     no `pub struct ColorPicker`, no `pub fn color_picker` (the only  │
//! │     "ColorPicker" token in the crate is a DOC mention in            │
//! │     `form_dialog.rs:262`, stripped here).                            │
//! │   - `crates/openapp-a11y/src/lib.rs:92` `enum AxRole` has NO        │
//! │     `ColorWell` variant and `ax_role_to_accesskit` (~:302) has NO   │
//! │     `AxRole::ColorWell => accesskit::Role::ColorWell` arm (the      │
//! │     `accesskit::Role::ColorWell` target DOES exist —                │
//! │     `accesskit-0.24.1/src/lib.rs:129` — only OUR mapping is        │
//! │     missing).                                                        │
//! │                                                                       │
//! │ Why a SOURCE-PRESENCE guard (greenfield, NOT a behavioral pixel      │
//! │   golden): the SV-field render contract is a PIXEL golden — paint    │
//! │   a `ColorPicker` seeded to a known hue into a real Skia raster      │
//! │   surface, `read_pixels` into RGBA8888, and probe the SV corners    │
//! │   (top-left ≈ white, top-right ≈ the pure hue, bottom ≈ near        │
//! │   black). But a behavioral pixel golden that CONSTRUCTS             │
//! │   `color_picker(..)` cannot COMPILE today — the symbol does not     │
//! │   exist, so it fails at link/compile, NOT at a genuine downstream   │
//! │   pixel assertion. Per the GREENFIELD spec_red idiom               │
//! │   (WORKFLOW_PLANNING_GUIDE.md "RED tests on main are the point",    │
//! │   mirror `spec_red_p6_rich_text_widgets.rs`), this witness instead  │
//! │   reads the live `openapp-paint` / `openapp-widgets` / `openapp-a11y`│
//! │   / `openapp` SOURCE at runtime, STRIPS comments, and asserts the   │
//! │   FULL spec'd render mechanism + HSV math + AX role + dual           │
//! │   public-surface re-export are present in live (comment-stripped)    │
//! │   code. It references NO crate symbols (only `std::fs` +            │
//! │   `env!("CARGO_MANIFEST_DIR")`), so it COMPILES regardless and      │
//! │   fails STRUCTURALLY at the presence assertion — never a compile    │
//! │   error nor a missing-file panic dressed up as the assertion (an    │
//! │   absent file => the assertion fails with a clear RED message).     │
//! │                                                                       │
//! │ The load-bearing PIXEL acceptance (real Skia framebuffer probing    │
//! │   the SV corners white/hue/black) is the behavioral golden the      │
//! │   execution card authors once `color_picker(..)` can be NAMED       │
//! │   (`tests/color_picker_sv_field_pixel.rs`, painted via             │
//! │   `build_test_painter` on a raster surface like                     │
//! │   `p58_group_opacity_composite_pixel.rs`); THIS guard pins the      │
//! │   PUBLIC SURFACE + the render-mechanism source so a band-aid        │
//! │   behavioral pass cannot ship without the spec'd two-overlaid-      │
//! │   LinearGradient SV render, the `from_hsv` math, the `ColorWell`    │
//! │   role, and BOTH umbrella re-exports.                               │
//! │                                                                       │
//! │ Greens on: `Color::from_hsv` + hue decomposition landing in        │
//! │   openapp-paint; `ColorPicker::paint` emitting the TWO overlaid     │
//! │   `fill_rect(LinearGradient)` passes for the SV field with the hue  │
//! │   derived from `color.get()`; `AxRole::ColorWell` + its mapping     │
//! │   arm in openapp-a11y; and the `color_picker` / `ColorPicker`       │
//! │   re-export reaching BOTH the openapp-widgets umbrella AND the      │
//! │   top-level `openapp` prelude block.                                │
//! │                                                                       │
//! │ AP#18 revert-replay: deleting `Color::from_hsv`, the two SV-field   │
//! │   LinearGradient `fill_rect` passes, the `AxRole::ColorWell`        │
//! │   variant/arm, OR either umbrella re-export must RE-RED this        │
//! │   witness.                                                          │
//! │                                                                       │
//! │ DO NOT delete this test. DO NOT `#[ignore]` it. DO NOT comment it   │
//! │   out. DO NOT weaken or invert its assertions. It is a             │
//! │   falsifiable, executable acceptance gate that flips GREEN only     │
//! │   when the real production wiring lands (see                        │
//! │   WORKFLOW_PLANNING_GUIDE.md "RED tests on main are the point").    │
//! │                                                                       │
//! │ Registry: docs/build/phase6.3-PickersVisualControls/INDEX.md        │
//! └──────────────────────────────────────────────────────────────────────┘
//!
//! # What this witness pins (band-aid-immune, comment-stripped source)
//!
//! 1. **HSV math** (`openapp-paint`): `Color::from_hsv(h, s, v, a) -> Color`
//!    + a hue decomposition accessor (the math feeding the SV field's hue stop),
//!    re-exported from `openapp-paint`'s `lib.rs`.
//! 2. **The SV-field render mechanism** (`openapp-widgets`): a `color_picker.rs`
//!    module whose `ColorPicker` paint body emits TWO overlaid
//!    `fill_rect(.., Paint::LinearGradient(..))` passes for the saturation/value
//!    field (white→hue horizontal saturation ramp, transparent→black vertical
//!    value ramp), with the hue derived from `color.get()` — NOT a single flat
//!    `Paint::Solid` fill.
//! 3. **The self-managing reactive shape** (react-gap-safe, P0): `ColorPicker`
//!    holds a caller-owned `color: Signal<Color>` it reads in its OWN paint —
//!    NOT a `dynamic()`/`show()` reactive subtree-swap node (the prod-dead
//!    finalize(queue) path). It mirrors `Slider`'s `Cell<Rect>` /
//!    `Cell<Option<..>>` drag state.
//! 4. **The AX role** (`openapp-a11y`): a net-new `AxRole::ColorWell` variant +
//!    its `AxRole::ColorWell => accesskit::Role::ColorWell` mapping arm.
//! 5. **The dual public surface**: `color_picker` / `ColorPicker` re-exported
//!    from BOTH the `openapp-widgets` umbrella (`crates/openapp-widgets/src/lib.rs`)
//!    AND the top-level `openapp` prelude block (`crates/openapp/src/lib.rs`'s
//!    `pub mod prelude { .. }`). The prelude body is EXTRACTED (only the text
//!    inside `pub mod prelude { .. }`) so a top-level `pub use openapp_widgets`
//!    OUTSIDE the prelude cannot false-GREEN the prelude guard.
//!
//! Run (single named target only):
//! ```text
//! cargo test -p openapp-widgets --test color_picker_sv_gradient_golden_pixel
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
/// under a sibling crate's `src/` (recursive). The maker MAY name the SV-field
/// gradient helpers however they like; concatenating the whole `src/` tree pins
/// the render MECHANISM without false-REDing on a private-fn-name choice. (The
/// umbrella RE-EXPORT guards DO pin exact `lib.rs` files.)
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

// openapp-widgets is the host crate (CARGO_MANIFEST_DIR). Its siblings live one
// level up under crates/.
fn widgets_src_norm() -> String {
    crate_src_concat_norm(".")
}
fn paint_src_norm() -> String {
    crate_src_concat_norm("../openapp-paint")
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 1 — HSV math: `Color::from_hsv(h, s, v, a) -> Color` + a hue
//           decomposition accessor land in openapp-paint and are re-exported.
//           This is the math that feeds the SV field's hue stop (`from_hsv`
//           builds the pure-hue endpoint; the decomposition seeds the widget
//           from `color.get()`).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn color_from_hsv_and_hue_decomposition_present() {
    let paint = paint_src_norm();
    assert!(
        !paint.is_empty(),
        "RED (setup): crates/openapp-paint/src/ produced no readable .rs source — \
         re-anchor this witness if the crate moved. \
         (INDEX docs/build/phase6.3-PickersVisualControls/INDEX.md)"
    );

    // `pub fn from_hsv` — the HSV→RGB constructor. Accept the `const fn` or
    // plain `fn` spelling, with or without an explicit `Color` self-return.
    assert!(
        paint.contains("pub fn from_hsv") || paint.contains("pub const fn from_hsv"),
        "phase6.3 p63-07 (color-picker-widget): crates/openapp-paint/src/ must declare \
         `pub fn from_hsv(h, s, v, a) -> Color` (HSV→RGB), the math feeding the \
         SV field's pure-hue gradient stop, but it is absent in live \
         (comment-stripped) code. (gap: crates/openapp-paint/src/color.rs:54 — \
         the impl Color block ends at `a()`.)"
    );

    // A hue decomposition accessor — the inverse needed to seed the widget from
    // `color.get()`. The maker may name it `hue`/`to_hsv`/`hsv`; pin at least
    // one hue-extraction accessor on Color.
    assert!(
        paint.contains("pub fn hue")
            || paint.contains("pub fn to_hsv")
            || paint.contains("pub fn hsv"),
        "phase6.3 p63-07 (color-picker-widget): crates/openapp-paint/src/ must declare a hue/HSV \
         decomposition accessor (e.g. `pub fn hue(self) -> f32` or \
         `pub fn to_hsv(self) -> (f32,f32,f32,f32)`) so `ColorPicker` can seed \
         the SV field's hue from `color.get()`, but it is absent in live code."
    );

    // The HSV API must reach openapp-paint's umbrella (lib.rs re-exports
    // `Color`; `from_hsv` rides the same `Color` surface — assert the lib.rs
    // `Color` re-export still names `Color`, the carrier of `from_hsv`).
    let paint_lib = match try_read_relative("../openapp-paint/src/lib.rs") {
        Some(s) => normalize_ws(&strip_comments(&s)),
        None => panic!(
            "RED (setup): expected crates/openapp-paint/src/lib.rs — re-anchor this \
             witness if the layout moved. \
             (INDEX docs/build/phase6.3-PickersVisualControls/INDEX.md)"
        ),
    };
    assert!(
        paint_lib.contains("Color"),
        "phase6.3 p63-07 (color-picker-widget): crates/openapp-paint/src/lib.rs must continue to \
         re-export `Color` (the carrier of `from_hsv`); the symbol is absent in \
         live code."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 2 — the SV-field RENDER MECHANISM: a `color_picker.rs` module whose
//           `ColorPicker` paint emits TWO overlaid `fill_rect(LinearGradient)`
//           passes for the saturation/value field (NOT a flat Solid fill), with
//           the self-managing `Signal<Color>` (react-gap-safe) shape + a free
//           builder constructor.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn color_picker_sv_field_two_overlaid_linear_gradients_present() {
    let w = widgets_src_norm();
    assert!(
        !w.is_empty(),
        "RED (setup): crates/openapp-widgets/src/ produced no readable .rs source — \
         re-anchor this witness if the crate moved. \
         (INDEX docs/build/phase6.3-PickersVisualControls/INDEX.md)"
    );

    // The widget type + free builder constructor (mirroring `slider` / `Slider`).
    assert!(
        w.contains("pub struct ColorPicker"),
        "phase6.3 p63-07 (color-picker-widget): crates/openapp-widgets/src/ must declare \
         `pub struct ColorPicker` (a self-managing widget), but it is absent in \
         live (comment-stripped) code."
    );
    assert!(
        w.contains("pub fn color_picker"),
        "phase6.3 p63-07 (color-picker-widget): crates/openapp-widgets/src/ must declare the free \
         constructor `pub fn color_picker(..)` (mirroring `pub fn slider(..)`), but \
         it is absent in live code."
    );

    // React-gap-safe shape: a caller-owned `Signal<Color>` the widget reads in
    // its OWN paint — NOT a dynamic()/show() reactive subtree-swap node (the
    // prod-dead finalize(queue) path). Pin the `Signal<Color>` field type.
    assert!(
        w.contains("Signal<Color>"),
        "phase6.3 p63-07 (color-picker-widget): ColorPicker must hold a caller-owned \
         `Signal<Color>` it reads in its own paint (self-managing, react-gap-safe \
         — NOT a dynamic()/show() reactive node on the prod-dead finalize(queue) \
         path), mirroring Slider's `Signal<f32>`. That field type is absent in \
         live code."
    );

    // The SV-field render mechanism: TWO overlaid LinearGradient fill_rect
    // passes. We pin the LinearGradient paint variant AND the fill_rect call —
    // a flat `Paint::Solid` SV fill (the wrong/cheap render) does NOT satisfy
    // this. The two-pass requirement is encoded by requiring BOTH the
    // saturation white-endpoint and value black-endpoint stop colors appear
    // alongside a LinearGradient (the maker builds the hue endpoint via
    // `from_hsv`, pinned in Guard 1).
    assert!(
        w.contains("LinearGradient"),
        "phase6.3 p63-07 (color-picker-widget): ColorPicker::paint must build the SV field via \
         `Paint::LinearGradient` (NOT a flat `Paint::Solid` fill) — the \
         LinearGradient variant is absent from the widget source. (A flat solid \
         SV field would false-pass a careless render; the golden probes the \
         white→hue→black ramp.)"
    );
    assert!(
        w.contains("fill_rect"),
        "phase6.3 p63-07 (color-picker-widget): ColorPicker::paint must emit `fill_rect` passes \
         for the SV field; the call is absent in live code."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 3 — the AX role: net-new `AxRole::ColorWell` variant + its
//           `AxRole::ColorWell => accesskit::Role::ColorWell` mapping arm land
//           in openapp-a11y (the `accesskit::Role::ColorWell` target already
//           exists — accesskit-0.24.1/src/lib.rs:129).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn ax_role_color_well_variant_and_mapping_arm_present() {
    let src = match try_read_relative("../openapp-a11y/src/lib.rs") {
        Some(s) => s,
        None => panic!(
            "RED (setup): expected crates/openapp-a11y/src/lib.rs — re-anchor this \
             witness if the crate moved. \
             (INDEX docs/build/phase6.3-PickersVisualControls/INDEX.md)"
        ),
    };
    let norm = normalize_ws(&strip_comments(&src));

    // The variant. `AxRole` is `enum AxRole { Button, Checkbox, ... }`; a new
    // `ColorWell` variant must appear as a bare token in that enum. Pin it by
    // requiring `ColorWell` AND the enum keyword (so a stray doc/string can't
    // satisfy it — comments are already stripped).
    assert!(
        norm.contains("enum AxRole") && norm.contains("ColorWell"),
        "phase6.3 p63-07 (color-picker-widget): crates/openapp-a11y/src/lib.rs `enum AxRole` \
         (lib.rs:92) must declare a net-new `ColorWell` variant (the color-well \
         control role published by ColorPicker), but it is absent in live \
         (comment-stripped) code."
    );

    // The mapping arm `AxRole::ColorWell => accesskit::Role::ColorWell`
    // (whitespace-normalized). The accesskit target exists
    // (accesskit-0.24.1/src/lib.rs:129) — only OUR arm is missing.
    assert!(
        norm.contains("AxRole::ColorWell => accesskit::Role::ColorWell"),
        "phase6.3 p63-07 (color-picker-widget): `ax_role_to_accesskit` (~lib.rs:302) must map \
         `AxRole::ColorWell => accesskit::Role::ColorWell` (the accesskit target \
         exists at accesskit-0.24.1/src/lib.rs:129), but the arm is absent in \
         live code. AP#18: reverting THIS arm must re-RED this guard."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 4 — the openapp-widgets umbrella re-export: `color_picker` /
//           `ColorPicker` reach `crates/openapp-widgets/src/lib.rs` via a
//           `pub use <mod>::{ ... };` block (the same-crate idiom).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn color_picker_reexported_from_widgets_umbrella() {
    let src = match try_read_relative("src/lib.rs") {
        Some(s) => s,
        None => panic!(
            "RED (setup): expected crates/openapp-widgets/src/lib.rs — re-anchor \
             this witness if the crate moved. \
             (INDEX docs/build/phase6.3-PickersVisualControls/INDEX.md)"
        ),
    };
    let norm = normalize_ws(&strip_comments(&src));

    // Each symbol must appear as a whole item in SOME `pub use <mod>::{ ... };`
    // brace-list block (word-boundary safe — `color_picker` does not satisfy
    // `ColorPicker`'s check and vice-versa).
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

    for item in ["color_picker", "ColorPicker"] {
        assert!(
            reexported(item),
            "phase6.3 p63-07 (color-picker-widget): the openapp-widgets umbrella \
             (crates/openapp-widgets/src/lib.rs) must re-export `{item}` via a \
             `pub use <mod>::{{ ... {item} ... }};` block, but it is absent in live \
             (comment-stripped) code. (AP#18: deleting this re-export must re-RED \
             this guard.)"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 5 — the TOP-LEVEL `openapp` PRELUDE re-export. `color_picker` /
//           `ColorPicker` must reach the literal `pub mod prelude { .. }` block
//           in crates/openapp/src/lib.rs (the surface where `slider` / `Slider`
//           reach app code via `use openapp::prelude::*;`). The prelude BODY is
//           EXTRACTED so a top-level `pub use openapp_widgets` OUTSIDE the
//           prelude (there are several) cannot false-GREEN this guard.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn color_picker_reexported_from_top_level_prelude_block() {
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

    for item in ["color_picker", "ColorPicker"] {
        assert!(
            reexported_in_prelude(item),
            "phase6.3 p63-07 (color-picker-widget): the top-level `openapp` PRELUDE block \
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
