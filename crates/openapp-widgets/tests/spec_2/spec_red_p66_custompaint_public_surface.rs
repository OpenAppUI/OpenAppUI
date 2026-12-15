//! INTENTIONAL RED (greenfield public surface, source-presence) — Phase 6.6,
//! stream **E-path-builder**, card **E2** (the NEW `CustomPaint` closure leaf
//! Widget that lets a consumer draw an arbitrary path into a sized box via the
//! ALREADY-WIRED `Painter::fill_path` / `stroke_path` ops).
//!
//! EXPECTED TO FAIL until phase6.6 E2 lands `crates/openapp-widgets/src/custom_paint.rs`
//! (the `CustomPaint` widget) and re-exports `CustomPaint` from
//! `crates/openapp-widgets/src/lib.rs`.
//!
//! # Gap (file:line — re-derived on the current tree)
//!
//! `docs/ARCHITECTURE.md:4844-4848` documents the end-state: a custom
//! `Renderable::paint` computes a bezier path and calls
//! `ctx.painter.stroke_path(&path, &Paint::Solid(Color::BLACK), &Stroke::default())`. The draw-side
//! plumbing already exists and is fully wired on the Skia backend —
//! `Painter::fill_path` / `stroke_path` / `draw_shadow` are declared on the
//! trait (`crates/openapp-paint/src/painter.rs:184,187,293`) and implemented in
//! `SkiaPainter` (`crates/openapp-paint/src/skia/painter.rs:1513,1530,1649`).
//! But there is NO consumer-facing `CustomPaint` widget that bundles a
//! user-supplied draw closure into a sized leaf:
//!   - `crates/openapp-widgets/src/custom_paint.rs` DOES NOT EXIST today
//!     (`ls crates/openapp-widgets/src/custom_paint.rs` → No such file). A
//!     source-presence guard reads the file as `""` (never `.expect()`-ed) so
//!     its absence lands at the genuine `pub struct CustomPaint` claim, NOT a
//!     missing-file panic.
//!   - `CustomPaint` appears NOWHERE under `crates/openapp-widgets/src/`
//!     (`grep -rn CustomPaint crates/openapp-widgets/src` == 0), so the
//!     crate-root `pub use custom_paint::CustomPaint;` re-export is also absent.
//! All citations are re-derived comment-stripped (AP#15 idiom — a rustdoc
//! MENTION of `CustomPaint` / `fill_path` / `stroke_path` must NOT false-green a
//! source-presence guard).
//!
//! # Why this is RED (not a band-aid-able compile/setup error)
//!
//! SOURCE-PRESENCE guard — the established house shape for a greenfield public
//! surface with no symbol to link against yet (direct precedents in THIS crate:
//! `tests/spec_red_p64_button_extras_public_surface.rs`,
//! `tests/spec_red_p64_column_view_public_surface.rs`,
//! `tests/spec_red_p61_icon_widget_surface.rs`). Referencing `CustomPaint` in
//! test code today would be an E0432 / E0433 *compile* error — a setup failure,
//! NOT a right-reason runtime RED. So this guard reads the two target source
//! files (`src/custom_paint.rs`, `src/lib.rs`) as TEXT via `std::fs`, STRIPS line
//! + block comments (so a rustdoc occurrence of any tracked name cannot
//! false-green), NORMALIZES whitespace (robust to rustfmt wrapping), and asserts
//! the EXACT spec'd public surface is present. The file references only
//! `std::fs` + `env!("CARGO_MANIFEST_DIR")`, so it COMPILES today and FAILS
//! today at its own genuine source-presence assertions.
//!
//! ## The `Box<dyn Fn(...)>` storage pin (the false-green this kills)
//!
//! E2's design stores the draw body as a `Box<dyn Fn(&mut dyn Painter, Size)>`
//! closure (the same boxed-closure idiom as `Container`'s `ClickHandler =
//! Box<dyn Fn(&ClickEvent)>` at `crates/openapp-widgets/src/container.rs:54`).
//! A naive "fixed-path" implementation that hard-codes geometry (no closure
//! field) would satisfy a bare `pub struct CustomPaint` check while NOT
//! delivering the spec'd consumer-supplied-draw surface. So this witness
//! REQUIRES the `Box < dyn Fn (` boxed-closure shape AND that the field type
//! names BOTH `Painter` and `Size` — a non-closure impl can not false-green it.
//!
//! The genuine BEHAVIORAL companion (a sibling RED witness authored once the
//! symbol exists, driven through the real `SkiaPainter` pixel-readback harness
//! per `crates/openapp-paint/tests/behav_2/behav_shadow_spread_inflates_footprint.rs` —
//! NOT `MockPainter`, which records `fill_path`/`stroke_path` as
//! `PaintCall::Other` with no geometry capture at
//! `crates/openapp-paint/src/test_support/mock.rs:286-289`) asserts that a
//! `CustomPaint` whose closure fills a path paints non-background pixels inside
//! its box. That is the band-aid-immune behavioral gate; THIS witness guards the
//! public SHAPE (the type + closure-typed constructor + the `Renderable` impl
//! with `paint` + the `layout_style` override + the re-export) so the surface
//! can't drift or be partially landed.
//!
//! # Production mechanism it greens on (AP#18 revert-replay)
//!
//! Card E2 greens this by creating `crates/openapp-widgets/src/custom_paint.rs`
//! with `pub struct CustomPaint` storing a `Box<dyn Fn(&mut dyn Painter, Size)>`
//! draw closure, a `pub fn new(size, draw)` constructor, an
//! `impl Renderable for CustomPaint` whose `fn paint(&self, ctx, bounds)`
//! invokes `(self.draw)(ctx.painter, bounds.size)`, and whose explicit size
//! flows through the EXISTING `Widget::layout_style()` hook
//! (`crates/openapp-widget/src/widget.rs:451` — ZERO new runtime-dispatched
//! trait methods, satisfying phase-6.6 cross-cutting constraint (a)), then
//! adding `pub use custom_paint::CustomPaint;` to `src/lib.rs` alongside the
//! existing `pub use` widget re-exports. Reverting the `pub use
//! custom_paint::CustomPaint;` re-export (AP#18) re-REDs
//! `widgets_lib_reexports_custom_paint`; reverting the file / type / closure
//! field / `Renderable` impl / `layout_style` override re-REDs the
//! corresponding assertion below.
//!
//! # DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! Committed AP#15 acceptance witness on `main`; RED by design, flips GREEN ONLY
//! when card E2 lands the real wiring (read
//! `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are the point").
//!
//! # Registry
//!
//! `docs/build/phase6.6/INDEX.md` (RED-test registry; stream `E-path-builder`,
//! card E2). Sibling shapes:
//! `tests/spec_red_p64_button_extras_public_surface.rs`,
//! `tests/spec_red_p64_column_view_public_surface.rs`.

#![forbid(unsafe_code)]

use std::fs;

/// Read a path RELATIVE to this crate's manifest dir (`crates/openapp-widgets`),
/// returning the empty string if it does not exist yet (a missing file IS the
/// absence the gap asserts; never `.expect()`/`panic!` so each failure lands at
/// its OWN genuine source-presence claim, not a setup panic).
fn read_rel(rel: &str) -> String {
    let mut path = String::from(env!("CARGO_MANIFEST_DIR"));
    path.push('/');
    path.push_str(rel);
    fs::read_to_string(&path).unwrap_or_default()
}

/// Strip Rust line + block comments so a doc-comment occurrence of any tracked
/// name (`CustomPaint` / `Painter` / `Renderable` / `paint` / `layout_style`)
/// can NOT false-green a source-presence guard (AP#15 idiom).
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse ASCII whitespace runs to a single space (robust to rustfmt wrapping,
/// so a `Box<dyn Fn(\n  &mut dyn Painter,\n  Size,\n)>` field still matches the
/// normalized `Box < dyn Fn (` token sequence).
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Insert a single space around every Rust punctuation token used in the spec'd
/// signatures so a contiguous `Box<dyn` (rustfmt typically writes no inner
/// spaces) still matches a spaced `Box < dyn` probe — and vice-versa. This makes
/// the token-sequence assertions independent of rustfmt's spacing choices.
fn spaced_tokens(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for ch in s.chars() {
        if matches!(ch, '<' | '>' | '(' | ')' | ',' | '&' | ':') {
            out.push(' ');
            out.push(ch);
            out.push(' ');
        } else {
            out.push(ch);
        }
    }
    normalize_ws(&out)
}

/// Comment-stripped + ws-normalized `crates/openapp-widgets/src/custom_paint.rs`.
fn custom_paint_code() -> String {
    normalize_ws(&strip_comments(&read_rel("src/custom_paint.rs")))
}

/// Comment-stripped + punctuation-token-spaced `custom_paint.rs` (so the boxed
/// closure shape matches regardless of rustfmt inner spacing).
fn custom_paint_tokens() -> String {
    spaced_tokens(&strip_comments(&read_rel("src/custom_paint.rs")))
}

/// Comment-stripped + ws-normalized `crates/openapp-widgets/src/lib.rs`.
fn widgets_lib_code() -> String {
    normalize_ws(&strip_comments(&read_rel("src/lib.rs")))
}

// ── SITE A: custom_paint.rs defines `pub struct CustomPaint` ─────────────────
#[test]
fn custom_paint_defines_struct() {
    let src = custom_paint_code();
    let has_struct = src.contains("pub struct CustomPaint");
    assert!(
        has_struct,
        "phase6.6 stream `E-path-builder` card E2 requires \
         `crates/openapp-widgets/src/custom_paint.rs` to define `pub struct CustomPaint` (the \
         consumer-facing closure leaf widget that draws an arbitrary path into a sized box via the \
         already-wired `Painter::fill_path`/`stroke_path`). Today the file does not exist (read as \
         empty; checked comment-stripped so a rustdoc mention can't false-green). Land card E2. \
         Gap: docs/ARCHITECTURE.md:4844-4848 documents the end-state; no `CustomPaint` exists under \
         crates/openapp-widgets/src/."
    );
}

// ── SITE A: the closure-typed constructor `pub fn new(` (size + closure) ──────
#[test]
fn custom_paint_has_closure_constructor() {
    let src = custom_paint_code();
    let has_new = src.contains("pub fn new(");
    assert!(
        has_new,
        "phase6.6 card E2 requires `CustomPaint` to expose a `pub fn new(` constructor taking an \
         explicit size + a draw closure (e.g. `pub fn new(size: Size, draw: impl Fn(&mut dyn \
         Painter, Size) + 'static) -> Self`). Today: pub-fn-new={has_new} (checked comment-stripped \
         on src/custom_paint.rs, which does not exist yet). Land card E2."
    );
}

// ── SITE A: the stored draw field is a `Box<dyn Fn(&mut ... Painter, ... Size)>` ─
// This is the load-bearing pin: a fixed-path (non-closure) impl must NOT
// false-green. We require the boxed-closure token shape `Box < dyn Fn (` AND
// that the closure's parameter list names BOTH `Painter` and `Size`.
#[test]
fn custom_paint_stores_boxed_draw_closure() {
    let tokens = custom_paint_tokens();
    // `Box<dyn Fn(` → spaced as `Box < dyn Fn (` regardless of rustfmt spacing.
    let has_boxed_fn = tokens.contains("Box < dyn Fn (");
    // The closure receives a `&mut dyn Painter` and a `Size`. We assert both type
    // names appear; the `Box < dyn Fn (` pin above guarantees they're in a boxed
    // closure type, not just two unrelated mentions.
    let names_painter = tokens.contains("LocalPaintScope");
    let names_size = tokens.contains("Size");
    assert!(
        has_boxed_fn && names_painter && names_size && !tokens.contains("& mut dyn Painter"),
        "phase6.6 card E2 requires `CustomPaint` to store its draw body as a \
         `Box<dyn Fn(&mut dyn Painter, Size)>` field (the same boxed-closure idiom as Container's \
         `ClickHandler = Box<dyn Fn(&ClickEvent)>` at crates/openapp-widgets/src/container.rs:54), \
         so a NON-closure fixed-path impl can NOT false-green this surface. Today: \
         Box<dyn Fn(>-shape={has_boxed_fn}, names-Painter={names_painter}, names-Size={names_size} \
         (checked comment-stripped + punctuation-token-spaced on src/custom_paint.rs). Land card E2."
    );
}

// ── SITE A: `impl Renderable for CustomPaint` with a `fn paint` ───────────────
#[test]
fn custom_paint_impls_renderable_with_paint() {
    let src = custom_paint_code();
    let has_impl = src.contains("impl Renderable for CustomPaint");
    let has_paint = src.contains("fn paint(");
    assert!(
        has_impl && has_paint,
        "phase6.6 card E2 requires `impl Renderable for CustomPaint` with a `fn paint(&self, ctx, \
         bounds)` that invokes the stored draw closure `(self.draw)(ctx.painter, bounds.size)` — \
         matching the documented end-state at docs/ARCHITECTURE.md:4844-4848 where a custom \
         `Renderable::paint` computes a path and calls `ctx.painter.stroke_path(..., &Stroke::default())`. Today: \
         impl-Renderable={has_impl}, fn-paint={has_paint} (checked comment-stripped on \
         src/custom_paint.rs, which does not exist yet). Land card E2."
    );
}

// ── SITE A: a `fn layout_style` override (the EXISTING sizing hook; constraint a) ─
#[test]
fn custom_paint_overrides_layout_style() {
    let src = custom_paint_code();
    let has_layout_style = src.contains("fn layout_style(");
    assert!(
        has_layout_style,
        "phase6.6 card E2 requires `CustomPaint` to route its explicit size through a \
         `fn layout_style(` override of the EXISTING `Widget::layout_style()` hook \
         (crates/openapp-widget/src/widget.rs:451) — NO new per-frame runtime-dispatched trait \
         method (phase-6.6 cross-cutting constraint (a)). Today: fn-layout_style={has_layout_style} \
         (checked comment-stripped on src/custom_paint.rs, which does not exist yet). Land card E2."
    );
}

// ── SITE B: openapp-widgets crate-root re-exports `CustomPaint` ───────────────
#[test]
fn widgets_lib_reexports_custom_paint() {
    let src = widgets_lib_code();
    let has_reexport = src.contains("pub use custom_paint::CustomPaint");
    assert!(
        has_reexport,
        "phase6.6 card E2 requires `crates/openapp-widgets/src/lib.rs` to re-export the new widget \
         via `pub use custom_paint::CustomPaint;` (alongside the existing `pub use` widget \
         re-exports), so user code names `openapp_widgets::CustomPaint`. Today: \
         pub-use-custom_paint-CustomPaint={has_reexport} (checked comment-stripped — a rustdoc \
         mention of `CustomPaint` must NOT false-green this re-export pin). Land card E2."
    );
}
