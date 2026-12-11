//! INTENTIONAL RED — EXPECTED TO FAIL until phase6.4-ProAppStructural p64-11
//! (card p64-11-about-dialog).
//!
//! # What this pins (band-aid-immune, behavioral)
//!
//! WIDGETS.md's Dialog family ships a templated `AboutDialog` — the standard
//! macOS "About <App>" panel (app name + version + optional copyright/credits,
//! over the shipped `ModalDialog` chrome substrate). The DEFINING behavior is
//! that mounting it visible paints the app-name row AND the version row as real
//! text ink.
//!
//! The DOWNSTREAM OBSERVABLE is the genuine recorded paint op-stream of a real
//! `Runtime::paint` pass (NOT a return value / trace / `NextWake` proxy — AP#15).
//! `about_dialog(visible).app_name("OpenApp Demo").version("Version 1.2.3")` is
//! mounted as a `Runtime` root (the production mount path — `arena_mut().insert`
//! + `set_root`), `visible.set(true)`, `runtime.layout(VIEWPORT)`, then a real
//! `runtime.paint(&mut MockPainter)` pass is captured. The witness asserts the
//! recorded calls contain AT LEAST TWO `PaintCall::DrawParagraph { origin,
//! intrinsic_size }` entries with NON-ZERO `intrinsic_size` at DISTINCT
//! `origin.y` values — the app-name row and the version row painted by the body
//! Column's `Text` leaves.
//!
//! This is band-aid-immune: it is REAL ink recorded over the production
//! `Runtime::paint` -> `paint_subtree` walk, at DISTINCT y-origins, produced by
//! the genuine `Text::paint` -> `draw_paragraph_cached` -> `draw_paragraph` path
//! (the `MockPainter` records a `DrawParagraph` with the paragraph's
//! `intrinsic_size`, which is non-zero for a shaped non-empty string and zero
//! for an empty `LaidOutParagraph`). A stub `about_dialog` that returns a
//! title-only / empty-body dialog records ZERO body paragraphs and fails the
//! `>= 2` count assertion; a stub that paints both rows at the SAME y fails the
//! distinct-y assertion.
//!
//! ## Why RED today (the gap, re-derived on b6253acc)
//!
//! `AboutDialog` / the `about_dialog()` free fn DO NOT EXIST in
//! `crates/openapp-widgets/src` — there is no `about_dialog.rs` module, no
//! `mod about_dialog;` / `pub use about_dialog::{about_dialog, AboutDialog};` in
//! `crates/openapp-widgets/src/lib.rs` (near :98-108 / :369, alongside the
//! shipped `dialog` / `form_dialog` modules at `lib.rs:98` and `lib.rs:108`),
//! and no `AboutDialog` re-export at the umbrella top-level
//! (`crates/openapp/src/lib.rs:724-726`, the Dialog-family
//! `pub use openapp_widgets::{...}` block) or in the umbrella `pub mod prelude`
//! block (`crates/openapp/src/lib.rs:~1390`, the `pub use crate::{...}` body
//! that already carries `dialog` / `modal_dialog` / `Dialog` / `ModalDialog`).
//!
//! So today this witness DOES NOT COMPILE: `openapp_widgets::{about_dialog,
//! AboutDialog}` are unresolved names (E0432). That is a RED for the right
//! reason — the production widget + its public surface are absent. Once
//! `p64-11-about-dialog` lands the widget + the dual re-export, this compiles
//! and the `>= 2`-distinct-y-paragraph assertion becomes the genuine downstream
//! gate.
//!
//! The two source-presence guards below ALSO pin the public-surface re-export at
//! BOTH umbrella sites independently (the new-widget public-surface idiom): a
//! top-level `pub use openapp_widgets::{AboutDialog, about_dialog}` alone must
//! NOT false-green the witness — the umbrella `pub mod prelude` body must ALSO
//! carry the symbols (the prelude body is extracted and checked on its own so a
//! top-level-only add cannot satisfy it).
//!
//! ## Greens on
//!
//! phase6.4-ProAppStructural about-dialog (card p64-11-about-dialog):
//!   * NEW `crates/openapp-widgets/src/about_dialog.rs`: a NON-generic
//!     `pub struct AboutDialog` (the body widget type is FIXED — a `Column` of
//!     `Text` leaves — and the action type is FIXED — a `Button` — so no `C/A`
//!     params leak to the public surface, the key simplification vs the generic
//!     `ModalDialog<C, A>`) + the free fn
//!     `pub fn about_dialog(visible: Signal<bool>) -> AboutDialog`. It OWNS the
//!     templated state (app_name / version / copyright / credits as
//!     `MaybeSignal<String>`, plus the caller-owned `visible: Signal<bool>`) and
//!     is a thin TEMPLATE over the shipped `ModalDialog` substrate;
//!   * consuming -> Self builders `.app_name(impl Into<MaybeSignal<String>>)`,
//!     `.version(...)`, `.credits(...)`, `.copyright(...)`, optional
//!     `.accessibility(...)` pre-wired to `AxRole::Dialog` / `is_modal: true`;
//!   * self-managing visibility per the REACTIVE-SWAP P0 fence — visibility is
//!     read via the held `ModalDialog`'s `visible.get()`/`peek()` subscription
//!     in its OWN layout/paint body (the existing ModalDialog idiom), NEVER a
//!     `dynamic()`/`show` reactive-swap node (P0-dead on the prod mount path);
//!   * its `Renderable`/`Widget` impls compose a body `Column` of `Text` leaves
//!     (app name + version + optional copyright/credits rows) + an OK/Close
//!     `Button` and reach paint through the held `ModalDialog` chrome substrate
//!     (`dialog::paint_modal_chrome` + the FormDialog-style arena-registered
//!     body so the runtime's `paint_subtree` walk reaches every `Text` leaf and
//!     each `Text::paint` records a `DrawParagraph` per non-empty row);
//!   * the dual re-export: `mod about_dialog;` + `pub use about_dialog::{...}` in
//!     `crates/openapp-widgets/src/lib.rs`, the umbrella top-level
//!     `pub use openapp_widgets::{AboutDialog, about_dialog}` (Dialog-family
//!     block), AND the umbrella `pub mod prelude` `pub use crate::{AboutDialog,
//!     about_dialog}`.
//!
//! ## AP#18 revert-replay
//!
//! Reverting the body-Column assembly (or the `about_dialog` free fn) re-REDs
//! this: a title-only / empty-body dialog records ZERO body `DrawParagraph` ops
//! over the same `Runtime::paint` pass -> the `>= 2` count assertion fails
//! (the witness COMPILES against the surviving public surface and fails at the
//! count — a genuine downstream assertion, not a compile/setup error).
//!
//! DO NOT delete, #[ignore], or weaken this test. Registry:
//! docs/build/phase6.4-ProAppStructural/INDEX.md.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::Painter;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_widgets::{about_dialog, AboutDialog};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────
//
// `openapp-signals` pins its runtime to the first thread that touches it
// (process-global `OnceLock<ThreadId>`); `cargo test` runs binaries with
// multiple test threads. Route every body that constructs a `Signal` /
// `Runtime` / `AboutDialog` onto one singleton worker. Verbatim shape from
// `behav_p57_custom_dialog_theme_recolors_dialog.rs`.

use openapp_widgets_testkit::on_main;

// A 400×300 viewport — comfortably contains the AboutDialog's card + body.
const VIEWPORT: Size = Size {
    width: 400.0,
    height: 300.0,
};

/// Collect every `DrawParagraph` op recorded by the mock as
/// `(origin.y, intrinsic_size.is_non_zero)`.
fn body_paragraphs(painter: &MockPainter) -> Vec<(f32, bool)> {
    painter
        .calls
        .iter()
        .filter_map(|call| match call {
            PaintCall::DrawParagraph {
                origin,
                intrinsic_size,
            } => Some((
                origin.y,
                intrinsic_size.width > 0.0 && intrinsic_size.height > 0.0,
            )),
            _ => None,
        })
        .collect()
}

// ─────────────────────────────────────────────────────────────────────
// p64-11-about-dialog — a visible AboutDialog paints the app-name row AND
// the version row as two distinct-y, non-empty text paragraphs.
// ─────────────────────────────────────────────────────────────────────

/// `about_dialog(visible).app_name("OpenApp Demo").version("Version 1.2.3")`,
/// mounted as a `Runtime` root with `visible == true`, must paint AT LEAST
/// TWO `DrawParagraph` ops with non-zero intrinsic size at DISTINCT y-origins
/// (the app-name row and the version row from the body Column's `Text`
/// leaves) over a genuine `Runtime::paint` pass.
///
/// AP#18: reverting the body-Column assembly (or the `about_dialog` free fn)
/// records ZERO body paragraphs -> the `>= 2` count assertion re-REDs.
#[test]
fn p64_about_dialog_renders_name_and_version_rows() {
    on_main(|| {
        // Caller-owned visibility signal (the ModalDialog idiom). Created in
        // the AMBIENT process-global scope (no nested SignalScope) so a later
        // test's teardown cannot hit a dropped-scope read — mirrors the
        // behav_p57 dialog witness's cross-test isolation note.
        let visible: Signal<bool> = Signal::new(false);

        let mut runtime =
            openapp_widget::Runtime::new(WindowId::from_raw(NonZeroU64::new(64).unwrap()));
        let dlg: AboutDialog = runtime.scope_run(|| {
            about_dialog(visible.clone())
                .app_name("OpenApp Demo")
                .version("Version 1.2.3")
        });

        // Mount the about-dialog as the window root via the production mount
        // path.
        let (root_id, _h) = runtime.arena_mut().insert(Box::new(dlg));
        runtime.set_root(root_id);

        // Make it visible, then run the production solve + paint passes.
        visible.set(true);
        SignalRuntime::flush();

        runtime.layout(VIEWPORT);

        let mut painter = MockPainter::new();
        runtime.paint(&mut painter as &mut dyn Painter);

        // Settle the reactive graph + tear down so the worker stays clean for
        // any sibling test on this binary.
        drop(runtime);
        SignalRuntime::flush();

        let paragraphs = body_paragraphs(&painter);

        // Only NON-EMPTY rows count as real text ink (an empty
        // `LaidOutParagraph` reports a zero intrinsic size).
        let non_empty: Vec<f32> = paragraphs
            .iter()
            .filter(|(_, non_zero)| *non_zero)
            .map(|(y, _)| *y)
            .collect();

        assert!(
            non_empty.len() >= 2,
            "P64 WITNESS (INTENDED RED until about-dialog composes a body Column of \
             Text(app_name)+Text(version) and paints it through the ModalDialog chrome \
             substrate): a visible `about_dialog(visible).app_name(\"OpenApp Demo\")\
             .version(\"Version 1.2.3\")` mounted as a Runtime root must record AT LEAST \
             TWO non-empty DrawParagraph ops (the app-name row + the version row) over its \
             Runtime::paint pass. Got {} non-empty paragraph(s). A title-only / empty-body \
             dialog records ZERO body paragraphs. All recorded paragraphs (origin.y, \
             non_zero_intrinsic) = {:?}",
            non_empty.len(),
            paragraphs
        );

        // The two rows must be at DISTINCT y-origins — proof they are SEPARATE
        // stacked rows in the body Column, not one row counted twice (and not
        // the same paragraph re-recorded). A stub that paints both at the same
        // y fails here even if it somehow emits two ops.
        let distinct_ys = {
            let mut ys = non_empty.clone();
            ys.sort_by(|a, b| a.partial_cmp(b).unwrap());
            ys.dedup_by(|a, b| (*a - *b).abs() < f32::EPSILON);
            ys.len()
        };
        assert!(
            distinct_ys >= 2,
            "P64 WITNESS: the app-name row and the version row must paint at DISTINCT \
             y-origins (separate stacked rows of the body Column), got {distinct_ys} distinct \
             y value(s) among the non-empty paragraphs {non_empty:?}. Both rows painting at the \
             same y means the body is not a real vertically-stacked Column of Text leaves."
        );
    });
}

// ── Public-surface guards: pin the dual re-export at BOTH sites independently ─
//
// The behavioral test above already requires `openapp_widgets::{AboutDialog,
// about_dialog}` to resolve. These source-presence guards additionally pin the
// UMBRELLA surface: the top-level `pub use openapp_widgets::{...}` re-export AND
// the umbrella `pub mod prelude` block must BOTH carry `AboutDialog` +
// `about_dialog`. The prelude body is EXTRACTED and checked on its own, so a
// top-level-only add cannot false-green the prelude guard (the new-widget
// public-surface idiom). Comments are stripped before matching so a mention in
// a `//` comment does not count.

/// Read the umbrella crate's `lib.rs`, comment-stripped (whole-line `//`
/// comments removed), so source-presence checks pin REAL `pub use` lines, not
/// prose.
fn umbrella_lib_rs_no_comments() -> String {
    let src = include_str!("../../../openapp/src/lib.rs");
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join("\n")
}

/// Extract just the body of the umbrella `pub mod prelude { ... }` block so a
/// top-level re-export elsewhere in the file cannot satisfy the prelude guard.
fn umbrella_prelude_body() -> String {
    let src = umbrella_lib_rs_no_comments();
    let start = src
        .find("pub mod prelude")
        .expect("umbrella lib.rs must declare `pub mod prelude`");
    // Walk braces from the first `{` after the declaration to its match.
    let after = &src[start..];
    let open = after.find('{').expect("prelude block opening brace");
    let bytes = after.as_bytes();
    let mut depth = 0usize;
    let mut end = open;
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
    after[open + 1..end].to_string()
}

#[test]
fn p64_about_dialog_reexported_at_umbrella_top_level() {
    let src = umbrella_lib_rs_no_comments();
    assert!(
        src.contains("AboutDialog"),
        "P64 WITNESS (public-surface, INTENDED RED until about-dialog lands the umbrella \
         re-export): the umbrella crate `crates/openapp/src/lib.rs` must re-export `AboutDialog` \
         from `openapp_widgets` at the top level (the Dialog-family \
         `pub use openapp_widgets::{{...}}` block)."
    );
    assert!(
        src.contains("about_dialog"),
        "P64 WITNESS (public-surface): the umbrella crate must also re-export the `about_dialog` \
         free fn at the top level."
    );
}

#[test]
fn p64_about_dialog_in_umbrella_prelude_block() {
    let prelude = umbrella_prelude_body();
    assert!(
        prelude.contains("AboutDialog"),
        "P64 WITNESS (public-surface, INTENDED RED until about-dialog lands the prelude \
         re-export): the umbrella `pub mod prelude {{ ... }}` block body must carry `AboutDialog` \
         so `use openapp::prelude::*;` reaches it. A top-level-only re-export does NOT satisfy \
         this — the prelude body is extracted and checked on its own."
    );
    assert!(
        prelude.contains("about_dialog"),
        "P64 WITNESS (public-surface): the umbrella prelude block body must also carry the \
         `about_dialog` free fn."
    );
}
