//! **phase6.3-PickersVisualControls Dial indicator-angle golden — the
//! `Dial` rotary control's angle-dependent indicator render contract
//! (source-presence guard for the not-yet-existing widget).**
//!
//! ┌──────────────────────────────────────────────────────────────────────┐
//! │ //! INTENTIONAL RED — EXPECTED TO FAIL until                          │
//! │ phase6.3-PickersVisualControls p63-12 (dial-rotary-control).          │
//! │                                                                       │
//! │ Gap: the entire `Dial` rotary widget is ABSENT.                       │
//! │   - `crates/openapp-widgets/src/` declares NO `dial.rs`, no           │
//! │     `pub struct Dial`, no `pub fn dial` (a grep for `struct Dial` /   │
//! │     `fn dial` over `crates/openapp-widgets/src/`, comment-stripped,   │
//! │     is empty — the only "Dial"-prefixed token in the crate is        │
//! │     `Dialog`, a DIFFERENT widget, stripped by the word-boundary       │
//! │     check below).                                                     │
//! │   - `crates/openapp-widgets/src/lib.rs` declares no `mod dial;` and   │
//! │     no `dial` / `Dial` re-export (the `Slider` precedent it mirrors   │
//! │     lands at lib.rs:161 `mod slider;` + lib.rs:~426                   │
//! │     `pub use ... Slider ...`).                                        │
//! │   - `crates/openapp/src/lib.rs` re-exports neither `dial` nor `Dial`  │
//! │     from the top-level `pub use openapp_widgets::{..}` blocks NOR     │
//! │     from the `pub mod prelude { .. }` block (~lib.rs:1390).           │
//! │   No `openapp-a11y` edit is needed — `Dial` REUSES the EXISTING       │
//! │   `AxRole::Slider` (openapp-a11y/src/lib.rs:106, already mapping to   │
//! │   `accesskit::Role::Slider`), the Slider precedent (slider.rs:1008).  │
//! │                                                                       │
//! │ Why a SOURCE-PRESENCE guard (greenfield, NOT a behavioral pixel      │
//! │   golden): the authoritative angle-correctness gate is a PIXEL        │
//! │   golden — render a `Dial` twice into a fresh Skia raster surface     │
//! │   (`build_test_painter` + `read_pixels`, the p4_9_2 /                 │
//! │   `p58_group_opacity_composite_pixel.rs` pattern) at two values       │
//! │   whose indicator angles place the indicator at DIFFERENT screen      │
//! │   positions, then sample a pixel at the position the indicator        │
//! │   occupies for value A (indicator-colored) which is bare             │
//! │   track/background for value B, and assert the sampled channel        │
//! │   DIFFERS between the two frames (the indicator painted at the        │
//! │   value's angle MOVED) — plus a companion assert that for a fixed     │
//! │   value the indicator pixel is non-background at the EXPECTED         │
//! │   computed angle position `(cx + r·cosθ, cy + r·sinθ)` so a "paints   │
//! │   at a constant angle" band-aid fails. But a behavioral pixel golden  │
//! │   that CONSTRUCTS `dial(..)` cannot COMPILE today — the symbol does   │
//! │   not exist, so it would fail at link/compile, NOT at a genuine       │
//! │   downstream pixel assertion. Per the GREENFIELD spec_red idiom       │
//! │   (WORKFLOW_PLANNING_GUIDE.md "RED tests on main are the point",      │
//! │   mirror the sibling `color_picker_sv_gradient_golden_pixel.rs` and   │
//! │   `spec_red_p63_datetime_picker_surface.rs`), this witness instead    │
//! │   reads the live `openapp-widgets` / `openapp` SOURCE at runtime,     │
//! │   STRIPS comments, and asserts the FULL spec'd ANGLE-DEPENDENT        │
//! │   render mechanism + self-managing reactive shape + AX publish +      │
//! │   dual public-surface re-export are present in live (comment-         │
//! │   stripped) code. It references NO crate symbols (only `std::fs` +    │
//! │   `env!("CARGO_MANIFEST_DIR")`), so it COMPILES regardless and fails  │
//! │   STRUCTURALLY at the presence assertion — never a compile error nor  │
//! │   a missing-file panic dressed up as the assertion (an absent file    │
//! │   => the guard fails with a clear RED message).                       │
//! │                                                                       │
//! │ The load-bearing PIXEL acceptance (real Skia framebuffer probing      │
//! │   the indicator at two values' angles — the channel-diff + the        │
//! │   computed-angle-position presence) is the behavioral golden the      │
//! │   execution card authors once `dial(..)` can be NAMED                 │
//! │   (`tests/dial_indicator_angle_pixel_behavioral.rs`, painted via      │
//! │   `build_test_painter` on a raster surface like                       │
//! │   `p58_group_opacity_composite_pixel.rs`); THIS guard pins the        │
//! │   PUBLIC SURFACE + the render mechanism so a band-aid behavioral      │
//! │   pass cannot ship without the spec'd `value.get()`→angle→            │
//! │   `(cx+r·cosθ, cy+r·sinθ)` `fill_rrect` indicator placement and       │
//! │   BOTH umbrella re-exports.                                           │
//! │                                                                       │
//! │ Why RED (right reason): the symbols + the angle-dependent render      │
//! │   mechanism do not exist on this tree, so each presence assertion     │
//! │   below fails at its genuine source-presence claim against live,      │
//! │   comment-stripped source — never a compile/setup/link error.         │
//! │                                                                       │
//! │ Greens on: `Dial::paint` reading `self.value.get()` (the subscribing  │
//! │   read) → fraction → an angle θ over a documented sweep → drawing      │
//! │   the indicator (`fill_rrect`) at `center + (r·cosθ, r·sinθ)`,         │
//! │   mirroring `ProgressSpinner`'s blade placement                       │
//! │   (`progress.rs:807-824`: `angle.cos()`/`angle.sin()` → `fill_rrect`); │
//! │   the self-managing `value: Signal<f32>` shape (Slider's exact shape); │
//! │   the `AxRole::Slider` publish; and the `dial` / `Dial` re-export      │
//! │   reaching BOTH the openapp-widgets umbrella AND the top-level         │
//! │   `openapp` prelude block.                                            │
//! │                                                                       │
//! │ AP#18 revert-replay: pinning the indicator angle to a CONSTANT        │
//! │   (reverting the `self.value.get()` read that feeds `cos`/`sin`) →     │
//! │   both frames render the indicator at the same position → the          │
//! │   behavioral golden's channel-diff assert fires RED; at THIS          │
//! │   source-presence layer, deleting the `value.get()`-fed                │
//! │   `cos`/`sin`+`fill_rrect` mechanism, the `Signal<f32>` field, the     │
//! │   `AxRole::Slider` publish, OR either umbrella re-export must re-RED    │
//! │   the corresponding guard below.                                      │
//! │                                                                       │
//! │ DO NOT delete this test. DO NOT `#[ignore]` it. DO NOT comment it     │
//! │   out. DO NOT weaken or invert its assertions. It is a               │
//! │   falsifiable, executable acceptance gate that flips GREEN only       │
//! │   when the real production wiring lands (see                          │
//! │   WORKFLOW_PLANNING_GUIDE.md "RED tests on main are the point").      │
//! │                                                                       │
//! │ Registry: docs/build/phase6.3-PickersVisualControls/INDEX.md         │
//! └──────────────────────────────────────────────────────────────────────┘
//!
//! # What this witness pins (band-aid-immune, comment-stripped source)
//!
//! 1. **The widget type + free builder** (`openapp-widgets`): a `dial.rs`
//!    module declaring `pub struct Dial` + the free constructor `pub fn dial(..)`
//!    (mirroring `slider` / `Slider`).
//! 2. **The self-managing reactive shape** (react-gap-safe, P0): `Dial` holds a
//!    caller-owned `value: Signal<f32>` it reads in its OWN paint/handle — NOT a
//!    `dynamic()`/`show()` reactive subtree-swap node (the prod-dead
//!    finalize(queue) path). It mirrors `Slider`'s `Signal<f32>` SSOT +
//!    `Cell<Rect>` drag state.
//! 3. **The ANGLE-DEPENDENT indicator render mechanism** (the headline,
//!    band-aid-immune): `Dial::paint` reads `self.value.get()` AND positions the
//!    indicator via the polar `(cx + r·cosθ, cy + r·sinθ)` idiom — i.e. it calls
//!    `.cos()` AND `.sin()` AND emits `fill_rrect` for the indicator. The
//!    `value.get()` read, the `cos`/`sin` polar placement, and the `fill_rrect`
//!    indicator must all co-occur in the widget source — a "paints at a constant
//!    angle" band-aid (no value-fed `cos`/`sin`) does NOT satisfy this. This
//!    mirrors `ProgressSpinner`'s blade-ring placement (`progress.rs:807-824`).
//! 4. **The AX publish** (reuse, NOT a net-new role): the widget source
//!    publishes the EXISTING `AxRole::Slider` (the Slider precedent — NO
//!    `openapp-a11y` edit, NO new `AxRole` variant).
//! 5. **The dual public surface**: `dial` / `Dial` re-exported from BOTH the
//!    `openapp-widgets` umbrella (`crates/openapp-widgets/src/lib.rs`) AND the
//!    top-level `openapp` prelude block (`crates/openapp/src/lib.rs`'s
//!    `pub mod prelude { .. }`). The prelude body is EXTRACTED (only the text
//!    inside `pub mod prelude { .. }`) so a top-level `pub use openapp_widgets`
//!    OUTSIDE the prelude cannot false-GREEN the prelude guard.
//!
//! Run (single named target only):
//! ```text
//! cargo test -p openapp-widgets --test dial_indicator_angle_pixel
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

// openapp-widgets is the host crate (CARGO_MANIFEST_DIR). Every render /
// struct / AX guard scans the DEDICATED `dial.rs` module (via `dial_module_norm`)
// rather than a whole-crate concat, so a sibling (Slider / Dialog /
// ProgressSpinner) cannot false-GREEN any of them; the two re-export guards read
// the exact `lib.rs` files.

/// Whole-token membership: does `needle` appear in `hay` bounded by non-
/// identifier characters on BOTH sides? Identifier chars are `[A-Za-z0-9_]`.
/// This is the critical guard against the `Dial` vs `Dialog` / `dial` vs
/// `dialog` PREFIX collision — a bare `hay.contains("pub struct Dial")` would
/// false-GREEN on `pub struct Dialog`, and `hay.contains("pub fn dial")` would
/// false-GREEN on `pub fn dialog` / `pub fn dialog_content_rect` (both present
/// in dialog.rs on this tree). We tokenize on the LAST identifier run of the
/// needle so e.g. `pub struct Dial` requires `Dial` to END at a non-ident char.
fn contains_token(hay: &str, needle: &str) -> bool {
    let is_ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let nb = needle.as_bytes();
    let hb = hay.as_bytes();
    let nlen = nb.len();
    if nlen == 0 || hb.len() < nlen {
        return false;
    }
    // Whether the needle's first / last char is an identifier char — only those
    // ends need a boundary check (e.g. a needle ending in `(` needs no trailing
    // boundary).
    let needle_starts_ident = needle.chars().next().map(is_ident).unwrap_or(false);
    let needle_ends_ident = needle.chars().last().map(is_ident).unwrap_or(false);
    let mut i = 0usize;
    while i + nlen <= hb.len() {
        if &hb[i..i + nlen] == nb {
            let left_ok = !needle_starts_ident
                || i == 0
                || !is_ident(hay[..i].chars().next_back().unwrap_or(' '));
            let right_ok = !needle_ends_ident
                || i + nlen == hb.len()
                || !is_ident(hay[i + nlen..].chars().next().unwrap_or(' '));
            if left_ok && right_ok {
                return true;
            }
        }
        i += 1;
    }
    false
}

/// Read the dedicated `dial.rs` module body (comment-stripped, ws-normalized) if
/// present. The angle-mechanism guard intersects the whole-crate concat with the
/// presence of this module so the `cos`/`sin`/`fill_rrect` co-occurrence is
/// pinned to the Dial source, not satisfied by ProgressSpinner's blade ring
/// elsewhere in the crate.
fn dial_module_norm() -> Option<String> {
    try_read_relative("src/dial.rs").map(|s| normalize_ws(&strip_comments(&s)))
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 1 — the widget type + free builder constructor: a `dial.rs` module
//           declaring `pub struct Dial` + `pub fn dial(..)`, mirroring
//           `slider` / `Slider`.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn dial_struct_and_free_constructor_present() {
    // Scan the DEDICATED `dial.rs` module — NOT the whole-crate concat — so a
    // sibling cannot satisfy these, AND use whole-token matching so `pub struct
    // Dial` is NOT satisfied by `pub struct Dialog` (dialog.rs:181) nor `pub fn
    // dial` by `pub fn dialog` / `pub fn dialog_content_rect` (dialog.rs:299/987).
    let dial = dial_module_norm().unwrap_or_default();
    assert!(
        !dial.is_empty(),
        "phase6.3 p63-12 (dial-rotary-control): crates/openapp-widgets/src/dial.rs must exist and declare \
         the widget type + free constructor, but the module is absent (or empty) \
         in live (comment-stripped) code. (gap: no crates/openapp-widgets/src/dial.rs \
         on this tree.) (INDEX docs/build/phase6.3-PickersVisualControls/INDEX.md)"
    );

    assert!(
        contains_token(&dial, "pub struct Dial"),
        "phase6.3 p63-12 (dial-rotary-control): crates/openapp-widgets/src/dial.rs must declare \
         `pub struct Dial` as a WHOLE token (a self-managing rotary widget \
         mirroring Slider in polar coords), but it is absent in live \
         (comment-stripped) code. (Whole-token check — `pub struct Dialog` does \
         NOT satisfy this.)"
    );
    assert!(
        contains_token(&dial, "pub fn dial"),
        "phase6.3 p63-12 (dial-rotary-control): crates/openapp-widgets/src/dial.rs must declare the free \
         constructor `pub fn dial(value) -> Dial` as a WHOLE token (mirroring \
         `pub fn slider(..)`), but it is absent in live code. (Whole-token check \
         — `pub fn dialog` / `pub fn dialog_content_rect` do NOT satisfy this.)"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 2 — the self-managing reactive shape (react-gap-safe, P0): `Dial`
//           holds a caller-owned `Signal<f32>` it reads in its OWN paint/handle
//           — NOT a dynamic()/show() reactive subtree-swap node (the prod-dead
//           finalize(queue) path). Mirrors Slider's `Signal<f32>` SSOT.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn dial_holds_caller_owned_value_signal() {
    // Scan the DEDICATED `dial.rs` module — NOT the whole-crate concat — so
    // Slider's own `value: Signal<f32>` field (slider.rs:144) cannot false-GREEN
    // this guard.
    let dial = dial_module_norm().unwrap_or_default();
    assert!(
        !dial.is_empty(),
        "phase6.3 p63-12 (dial-rotary-control): crates/openapp-widgets/src/dial.rs must exist and hold the \
         caller-owned value signal, but the module is absent (or empty) in live \
         (comment-stripped) code. \
         (INDEX docs/build/phase6.3-PickersVisualControls/INDEX.md)"
    );

    // Pin the `value: Signal<f32>` field type IN dial.rs. The Dial reads it in
    // its own paint (self-managing, react-gap-safe), exactly as Slider does —
    // NOT via a reactive node on the dead finalize(queue) swap path.
    assert!(
        dial.contains("value: SignalBinding<f32>"),
        "phase6.3 p63-12 (dial-rotary-control): Dial must hold a caller-owned `value: Signal<f32>` it \
         reads in its own paint/handle (self-managing, react-gap-safe — NOT a \
         dynamic()/show() reactive node on the prod-dead finalize(queue) path), \
         mirroring Slider's `value: Signal<f32>` (slider.rs:144). That field is \
         absent in crates/openapp-widgets/src/dial.rs (comment-stripped)."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 3 — the ANGLE-DEPENDENT indicator render mechanism (the headline,
//           band-aid-immune). `Dial::paint` must read `self.value.get()` AND
//           position the indicator via the polar `cos`/`sin` idiom AND emit
//           `fill_rrect` — so a "paints at a constant angle" band-aid (no
//           value-fed `cos`/`sin`) fails. Pinned to the dedicated `dial.rs`
//           module so ProgressSpinner's blade ring elsewhere cannot false-GREEN.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn dial_paint_positions_indicator_by_value_angle_via_cos_sin_fill_rrect() {
    let dial = dial_module_norm().unwrap_or_default();
    assert!(
        !dial.is_empty(),
        "phase6.3 p63-12 (dial-rotary-control): crates/openapp-widgets/src/dial.rs must exist and carry \
         the angle-dependent indicator render mechanism, but the module is absent \
         (or empty) in live (comment-stripped) code. The authoritative gate is a \
         PIXEL golden (render at two values → the indicator MOVES); this \
         source-presence guard pins the mechanism that makes it pass. \
         (INDEX docs/build/phase6.3-PickersVisualControls/INDEX.md)"
    );

    // (a) the subscribing value read — the input that makes the indicator angle
    //     VARY with the value. A constant-angle band-aid omits this.
    assert!(
        dial.contains("self.value.get()") || dial.contains("value.get()"),
        "phase6.3 p63-12 (dial-rotary-control): Dial::paint must read the bound value (`self.value.get()`) \
         to derive the indicator angle — without this read the indicator paints \
         at a CONSTANT angle and the pixel golden's two-value channel-diff fails. \
         The value read is absent in dial.rs (comment-stripped). (gap: \
         crates/openapp-widgets/src/dial.rs.)"
    );

    // (b) the polar placement — BOTH `cos()` and `sin()` must appear (the
    //     `(cx + r·cosθ, cy + r·sinθ)` idiom). Mirrors ProgressSpinner
    //     progress.rs:808-809 (`angle.cos()` / `angle.sin()`).
    assert!(
        dial.contains(".cos()") && dial.contains(".sin()"),
        "phase6.3 p63-12 (dial-rotary-control): Dial::paint must place the indicator in polar coords — \
         `center + (r·cos θ, r·sin θ)` — so BOTH `.cos()` and `.sin()` must \
         appear in dial.rs (mirroring ProgressSpinner's blade ring, \
         progress.rs:808-809). At least one is absent in live (comment-stripped) \
         code, so the indicator is NOT positioned by a computed angle."
    );

    // (c) the indicator is a `fill_rrect` (NOT only fill_circle/path) so the
    //     op-stream companion in dial_behavior.rs can record its moving
    //     geometry via MockPainter (progress.rs:824 establishes this rationale).
    assert!(
        dial.contains("fill_rrect"),
        "phase6.3 p63-12 (dial-rotary-control): the Dial INDICATOR must be drawn as a `fill_rrect` \
         rounded-rect (so MockPainter records its moving geometry lo-vs-hi, the \
         op-stream companion gate — see ProgressSpinner progress.rs:811-824), but \
         `fill_rrect` is absent in dial.rs (comment-stripped)."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 4 — the AX publish (REUSE, not a net-new role): the widget source
//           publishes the EXISTING `AxRole::Slider` (the Slider precedent,
//           slider.rs:1008 — NO openapp-a11y edit, NO new AxRole variant).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn dial_publishes_existing_ax_role_slider() {
    let dial = dial_module_norm().unwrap_or_default();
    assert!(
        !dial.is_empty(),
        "phase6.3 p63-12 (dial-rotary-control): crates/openapp-widgets/src/dial.rs must exist and publish \
         the AX role, but the module is absent (or empty) in live \
         (comment-stripped) code. \
         (INDEX docs/build/phase6.3-PickersVisualControls/INDEX.md)"
    );

    // Reuse the existing `AxRole::Slider` (it already maps to
    // `accesskit::Role::Slider` at openapp-a11y/src/lib.rs:106) — Dial is a
    // rotary "value over a numeric range" control, the Slider role exactly.
    assert!(
        dial.contains("AxRole::Slider"),
        "phase6.3 p63-12 (dial-rotary-control): Dial's `accessibility()` must publish the EXISTING \
         `AxRole::Slider` (the Slider precedent slider.rs:1008 — NO new AxRole \
         variant, NO openapp-a11y edit; `AxRole::Slider` already exists at \
         openapp-a11y/src/lib.rs:106), but the publish is absent in dial.rs \
         (comment-stripped)."
    );
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 5 — the openapp-widgets umbrella re-export: `dial` / `Dial` reach
//           `crates/openapp-widgets/src/lib.rs` via a `pub use <mod>::{ ... };`
//           block (the same-crate idiom, mirroring `pub use slider::{slider, …}`).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn dial_reexported_from_widgets_umbrella() {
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
    // brace-list block (word-boundary safe — `dial` does not satisfy `Dial`'s
    // check and vice-versa; `Dialog` does not satisfy `Dial`).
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

    for item in ["dial", "Dial"] {
        assert!(
            reexported(item),
            "phase6.3 p63-12 (dial-rotary-control): the openapp-widgets umbrella \
             (crates/openapp-widgets/src/lib.rs) must re-export `{item}` via a \
             `pub use <mod>::{{ ... {item} ... }};` block (mirroring \
             `pub use slider::{{ slider, Slider }};`), but it is absent in live \
             (comment-stripped) code. (AP#18: deleting this re-export must re-RED \
             this guard.)"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Guard 6 — the TOP-LEVEL `openapp` PRELUDE re-export. `dial` / `Dial` must
//           reach the literal `pub mod prelude { .. }` block in
//           crates/openapp/src/lib.rs (the surface where `Slider` reaches app
//           code via `use openapp::prelude::*;`). The prelude BODY is EXTRACTED
//           so a top-level `pub use openapp_widgets` OUTSIDE the prelude (there
//           are several) cannot false-GREEN this guard.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn dial_reexported_from_top_level_prelude_block() {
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
    // matching (the prelude nests braces in `pub use crate::{ .. }` blocks).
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

    for item in ["dial", "Dial"] {
        assert!(
            reexported_in_prelude(item),
            "phase6.3 p63-12 (dial-rotary-control): the top-level `openapp` PRELUDE block \
             (`pub mod prelude {{ .. }}`, crates/openapp/src/lib.rs:~1390 — DISTINCT \
             from the top-level `pub use openapp_widgets` blocks OUTSIDE the prelude) \
             must re-export `{item}` via `pub use crate::{{ ... {item} ... }};` (or \
             `pub use openapp_widgets::{{ .. }}`), the surface where `Slider` reaches \
             app code via `use openapp::prelude::*;`, but it is absent from the \
             prelude BODY in live code. (AP#18: deleting the prelude re-export must \
             re-RED this guard — a top-level-only add does NOT satisfy it.)"
        );
    }
}

/// Return the brace-balanced body that follows `marker` (the text between its
/// first `{` and the matching `}`), or `None` if absent / unbalanced. Operates
/// on already-comment-stripped, whitespace-normalized input so brace counting is
/// not fooled by braces inside comments (the prelude block contains none in
/// practice).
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
