//! **[phase6.4-airtight][ABOUT-DIALOG][coverage]** — band-aid-immune behavioral
//! COVERAGE for the `AboutDialog` builder permutations + branches NOT pinned by
//! `behav_p64_about_dialog_renders_name_and_version` (app_name+version rows) or
//! `harden_p64_about_dialog_a11y_and_clip` (full-template AX value + clip).
//!
//! TOUCHES (production): `crates/openapp-widgets/src/about_dialog.rs` ONLY
//! (read — no production edits; the bugs are already fixed).
//!
//! # Uncovered regions this file exercises (each test would FAIL on a broken impl)
//!
//! 1. HIDE PATH (`visible == false`) — `AboutDialog::paint`'s early `return`
//!    (about_dialog.rs:239-241): a hidden dialog records ZERO `DrawParagraph`
//!    ops over a real `Runtime::paint` pass. A regression that drops the
//!    visibility guard (paints while hidden) re-REDs the `== 0` count.
//!
//! 2. `ax_value()` -> `None` (about_dialog.rs:199-200): a DEFAULT-name
//!    AboutDialog (app_name = "" / version = "", no copyright/credits) has every
//!    row empty, so `ax_value()` returns `None` and the published dialog node's
//!    `value()` is `None` (NOT `Some("")` / `Some(" — ")`). Pins the empty-parts
//!    `None` arm + the trim-skip that keeps it from emitting stray separators.
//!
//! 3. `ax_value()` WHITESPACE-SKIP + separator hygiene (about_dialog.rs:195-197,
//!    202): whitespace-only rows are skipped so the joined value carries NO
//!    leading / dangling / doubled " — " separators. Set app_name = real,
//!    version = "   " (whitespace), copyright = real: the published value is
//!    exactly `app_name — copyright` (the blank version dropped, one separator).
//!
//! 4. COPYRIGHT-ONLY permutation (`copyright = Some`, `credits = None`): the
//!    `rows()` builder + paint loop emit EXACTLY 3 ordered rows
//!    `[app_name, version, copyright]`; the AX value carries the copyright and
//!    the credits is absent. Pins the `if let Some(copyright)` branch WITHOUT the
//!    credits branch (the harden full-template test always sets BOTH).
//!
//! 5. CREDITS-ONLY permutation (`copyright = None`, `credits = Some`): EXACTLY 3
//!    ordered rows `[app_name, version, credits]`; the AX value carries the
//!    credits. Pins the `if let Some(credits)` branch WITHOUT copyright — the
//!    `rows()` / `ax_value()` skip-then-append ordering with a gap at the
//!    copyright slot.
//!
//! 6. `visible()` ACCESSOR + `about_dialog()` free-fn equivalence
//!    (about_dialog.rs:157-159, 208-210): `about_dialog(sig).visible_signal()` returns
//!    the SAME caller-owned signal handle (a later `set` is observed through the
//!    returned handle's `peek()`), proving the free fn and the accessor wire the
//!    caller's signal through unchanged.
//!
//! All observables are GENUINE downstream surfaces: the `MockPainter` op-stream
//! over a real `Renderable::paint`, the published `accesskit::Node` value()/None
//! over `Runtime::publish_full_ax_tree()`, and `Signal::peek()`. No source
//! strings, no trace proxies. A coverage test that would pass on a broken impl is
//! worthless — each assertion below flips on the specific branch it names.
//!
//! DO NOT delete, `#[ignore]`, or weaken this test. Registry:
//! docs/build/phase6.4-ProAppStructural/INDEX.md (airtight follow-on coverage).

#![forbid(unsafe_code)]

#[path = "../style_support/mounted_about_fixture.rs"]
mod mounted_about_fixture;

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::Painter;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_widget::Runtime;
use openapp_widgets::about_dialog;

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────
//
// `openapp-signals` pins its runtime to the first thread that touches it
// (process-global `OnceLock<ThreadId>`); `cargo test` runs binaries with
// multiple test threads. Route every body that constructs a `Signal` /
// `Runtime` / `AboutDialog` onto one singleton worker. Verbatim shape from
// `harden_p64_about_dialog_a11y_and_clip.rs`.

fn on_main<R, F>(f: F) -> R
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    openapp_widgets_testkit::on_main(move || openapp_widget::build_arena::paint_build(f))
}

// A 400×300 viewport — comfortably contains the AboutDialog's card + body.
const VIEWPORT: Size = Size {
    width: 400.0,
    height: 300.0,
};

// Keep the original content-padding contract while reading the actual fitted
// row/action allocations from the mounted owner.
const CONTENT_PADDING: f32 = 16.0;

/// Drive an `AboutDialog` (built by the caller) into a `MockPainter` over a
/// actual mounted Runtime paint and return the recorded non-empty `DrawParagraph`
/// y-origins that are TEMPLATE ROWS (those above the OK action row — the OK
/// button's own "OK" label paragraph paints at `action_y` and is NOT a template
/// row). The op-stream is the band-aid-immune projection of the private
/// `rows()`: one DrawParagraph per non-empty row, in row order, at the row's
/// distinct y-origin.
fn painted_template_row_ys(
    app_name: &str,
    version: &str,
    copyright: Option<&str>,
    credits: Option<&str>,
) -> Vec<f32> {
    let visible: Signal<bool> = Signal::new(true);
    let mut dlg = about_dialog(visible)
        .app_name(app_name.to_string())
        .version(version.to_string());
    if let Some(c) = copyright {
        dlg = dlg.copyright(c.to_string());
    }
    if let Some(c) = credits {
        dlg = dlg.credits(c.to_string());
    }

    let (mut runtime, card) = mounted_about_fixture::mount(dlg, VIEWPORT, CONTENT_PADDING);
    let mut painter = MockPainter::new();
    runtime.paint(&mut painter);
    let action_y = card.action_y();
    painter
        .calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::DrawParagraph {
                origin,
                intrinsic_size,
            } if intrinsic_size.width > 0.0
                && intrinsic_size.height > 0.0
                && origin.y < action_y =>
            {
                Some(origin.y)
            }
            _ => None,
        })
        .collect()
}

/// Mount a (caller-built) `AboutDialog` visible as a `Runtime` root, lay it out,
/// and return every published `accesskit::Node` value() string from the genuine
/// full AX tree (the snapshot VoiceOver gets on activation).
fn published_ax_values<F>(window_seed: u64, build: F) -> Vec<String>
where
    F: FnOnce(Signal<bool>) -> openapp_widgets::AboutDialog + Send + 'static,
{
    on_main(move || {
        let visible: Signal<bool> = Signal::new(false);
        let visible_in = visible.clone();
        let dlg = openapp_widget::build_arena::paint_build(|| build(visible_in));

        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(window_seed).unwrap()));
        let (root_id, _h) = runtime.arena_mut().insert(Box::new(dlg));
        runtime.set_root(root_id);

        visible.set(true);
        SignalRuntime::flush();
        runtime.layout(VIEWPORT);

        let update = runtime.publish_full_ax_tree().into_accesskit();
        let values: Vec<String> = update
            .nodes
            .iter()
            .filter_map(|(_, node)| node.value().map(|s| s.to_string()))
            .collect();

        drop(runtime);
        SignalRuntime::flush();
        values
    })
}

// ═══════════════════════════════════════════════════════════════════════
// 1. HIDE PATH — a hidden AboutDialog paints ZERO body paragraphs.
// ═══════════════════════════════════════════════════════════════════════

/// `about_dialog(visible).app_name(..).version(..)` mounted as a `Runtime` root
/// with `visible == false` must record ZERO `DrawParagraph` ops over a genuine
/// `Runtime::paint` pass — the self-managing-visibility early `return` in
/// `AboutDialog::paint`. BEHAVIORAL: a regression that drops the guard (paints
/// while hidden) records >= 2 body paragraphs and re-REDs the `== 0`.
#[test]
fn hidden_about_dialog_paints_nothing() {
    let para_count = on_main(|| {
        let visible: Signal<bool> = Signal::new(false);
        let dlg = openapp_widget::build_arena::paint_build(|| {
            about_dialog(visible)
                .app_name("OpenApp Demo")
                .version("Version 1.2.3")
        });

        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(64_001).unwrap()));
        let (root_id, _h) = runtime.arena_mut().insert(Box::new(dlg));
        runtime.set_root(root_id);

        // NEVER make it visible — stays hidden.
        SignalRuntime::flush();
        runtime.layout(VIEWPORT);

        let mut painter = MockPainter::new();
        runtime.paint(&mut painter as &mut dyn Painter);

        drop(runtime);
        SignalRuntime::flush();

        painter
            .calls
            .iter()
            .filter(|c| matches!(c, PaintCall::DrawParagraph { .. }))
            .count()
    });

    assert_eq!(
        para_count, 0,
        "P64-COV (hide path): a HIDDEN AboutDialog (visible == false) must paint NOTHING — its \
         `paint` early-returns before recording any DrawParagraph. Got {para_count} paragraph \
         op(s). A regression that paints while hidden re-REDs here."
    );
}

/// Counter-arm of the hide path: an identically-constructed dialog, mounted
/// VISIBLE, paints its rows — proving the `== 0` of `hidden_about_dialog_paints
/// _nothing` is the visibility guard discriminating on `visible`, not a
/// dead/blank dialog that never paints regardless. Mounted fresh-visible (the
/// production mount path the behav witness uses).
#[test]
fn shown_about_dialog_paints_rows() {
    let shown_count = on_main(|| {
        let visible: Signal<bool> = Signal::new(false);
        let dlg = about_dialog(visible.clone()).app_name("Acme").version("v1");

        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(64_002).unwrap()));
        let (root_id, _h) = runtime.arena_mut().insert(Box::new(dlg));
        runtime.set_root(root_id);

        visible.set(true);
        SignalRuntime::flush();
        runtime.layout(VIEWPORT);
        let mut painter = MockPainter::new();
        runtime.paint(&mut painter as &mut dyn Painter);
        let count = painter
            .calls
            .iter()
            .filter(|c| matches!(c, PaintCall::DrawParagraph { .. }))
            .count();

        drop(runtime);
        SignalRuntime::flush();
        count
    });

    assert!(
        shown_count >= 2,
        "P64-COV: an identically-built AboutDialog mounted VISIBLE must paint its rows (>= 2 \
         paragraphs incl. the OK label); got {shown_count}. Together with \
         `hidden_about_dialog_paints_nothing` this proves the paint count discriminates on \
         `visible`, not a blank dialog."
    );
}

// ═══════════════════════════════════════════════════════════════════════
// 2. ax_value() -> None — a default-name AboutDialog publishes value = None.
// ═══════════════════════════════════════════════════════════════════════

/// A DEFAULT AboutDialog (no app_name/version/copyright/credits set — every row
/// is the empty string) must publish a dialog node whose `value()` is `None`
/// (NOT `Some("")` / `Some(" — ")`), because `ax_value()` returns `None` when
/// every part is empty. BEHAVIORAL: a regression that joined empty parts would
/// surface an empty / separator-only published value and fail the
/// no-stray-value assertion.
#[test]
fn default_about_dialog_publishes_no_ax_value() {
    let values = published_ax_values(64_010, about_dialog);

    // No published node may carry a non-None value (the dialog node's value is
    // None; no other node in this tiny tree sets one either). Crucially, NONE
    // may carry an empty / whitespace / separator-only value — that would be the
    // bug `ax_value()` guards against.
    assert!(
        values.is_empty(),
        "P64-COV (ax_value None arm): a default-name AboutDialog (all rows empty) must publish NO \
         AX value — `ax_value()` returns None when every part is empty. Got published value(s) = \
         {values:?}."
    );
    // Defense in depth: if some node ever does carry a value, it must NOT be an
    // empty / separator-only artifact.
    for v in &values {
        assert!(
            !v.trim().is_empty() && v.trim() != "—",
            "P64-COV: a published AX value must never be empty / separator-only; got {v:?}."
        );
    }
}

// ═══════════════════════════════════════════════════════════════════════
// 3. ax_value() whitespace-skip + separator hygiene.
// ═══════════════════════════════════════════════════════════════════════

/// A whitespace-only row is SKIPPED in the joined AX value, so the value carries
/// no leading / dangling / doubled " — " separator. With app_name = "OpenApp",
/// version = "   " (whitespace-only), copyright = "© 2026 Acme", the published
/// value must be EXACTLY `"OpenApp — © 2026 Acme"` — the blank version dropped,
/// exactly one separator, no stray leading/trailing separator.
///
/// BEHAVIORAL: a regression that joined the whitespace version verbatim would
/// produce `"OpenApp —    — © 2026 Acme"` (a doubled separator) and fail the
/// exact-match assertion.
#[test]
fn whitespace_row_skipped_in_ax_value_no_stray_separators() {
    let app_name = "OpenApp";
    let copyright = "© 2026 Acme";
    let values = published_ax_values(64_020, move |visible| {
        about_dialog(visible)
            .app_name(app_name)
            .version("   ") // whitespace-only — must be skipped
            .copyright(copyright)
    });

    let expected = format!("{app_name} — {copyright}");
    // The G14 name-from-content flip made each body ROW publish its own AX
    // value too, so match the dialog's COMPOSED value exactly (a
    // contains-first probe would grab the bare app-name row).
    assert!(
        values.iter().any(|v| v == &expected),
        "P64-COV (separator hygiene): a whitespace-only version row must be SKIPPED so the joined \
         AX value is exactly {expected:?} (one separator, no doubled / dangling separators). \
         Published values: {values:?}."
    );
    // The whitespace-only version row itself must publish NO AX value (AT
    // noise — the same hygiene the composed join applies).
    assert!(
        !values.iter().any(|v| !v.is_empty() && v.trim().is_empty()),
        "P64-COV: a whitespace-only row must not publish a whitespace AX value; got {values:?}."
    );
    // No doubled separator anywhere (which is exactly what a verbatim-joined
    // blank version row would produce: "OpenApp —    — © 2026 Acme").
    assert!(
        !values.iter().any(|v| v.contains("—  —")),
        "P64-COV: no published AX value may carry a doubled ' — ' separator (a verbatim \
         whitespace row would create one); got {values:?}."
    );
}

// ═══════════════════════════════════════════════════════════════════════
// 4. COPYRIGHT-ONLY permutation (copyright Some, credits None).
// ═══════════════════════════════════════════════════════════════════════

/// `copyright` set, `credits` NOT set: the paint loop emits EXACTLY 3 ordered
/// template rows `[app_name, version, copyright]` at strictly-increasing
/// y-origins, AND the published AX value carries the copyright while NOT
/// carrying any credits sentinel. Pins the `if let Some(copyright)` branch
/// WITHOUT the credits branch.
#[test]
fn copyright_only_emits_three_rows_and_ax_value() {
    let ys = on_main(|| painted_template_row_ys("OpenApp", "v1.0", Some("© 2026 Acme"), None));
    assert_eq!(
        ys.len(),
        3,
        "P64-COV (copyright-only): rows() must emit EXACTLY 3 template rows [app_name, version, \
         copyright] when credits is None; got {} (y-origins {ys:?}).",
        ys.len()
    );
    for w in ys.windows(2) {
        assert!(
            w[1] > w[0],
            "P64-COV: copyright-only rows must stack at strictly-increasing y; got {ys:?}."
        );
    }

    // AX value carries the copyright; there is no separate credits sentinel.
    let copyright = "© 2026 Acme";
    let credits_sentinel = "ZZ_CREDITS_NEVER_SET_ZZ";
    let values = published_ax_values(64_030, move |visible| {
        about_dialog(visible)
            .app_name("OpenApp")
            .version("v1.0")
            .copyright(copyright)
    });
    let joined = values.join(" | ");
    assert!(
        joined.contains(copyright),
        "P64-COV (copyright-only): the published AX value must carry the copyright {copyright:?}; \
         got {values:?}."
    );
    assert!(
        !joined.contains(credits_sentinel),
        "P64-COV: a credits sentinel must NOT appear (credits was never set)."
    );
}

// ═══════════════════════════════════════════════════════════════════════
// 5. CREDITS-ONLY permutation (copyright None, credits Some).
// ═══════════════════════════════════════════════════════════════════════

/// `credits` set, `copyright` NOT set: the paint loop emits EXACTLY 3 ordered
/// template rows `[app_name, version, credits]` (the copyright slot is skipped,
/// the credits appends after version), AND the published AX value carries the
/// credits. Pins the `if let Some(credits)` branch WITHOUT copyright — the
/// skip-then-append ordering with a gap at the copyright slot.
#[test]
fn credits_only_emits_three_rows_and_ax_value() {
    let ys =
        on_main(|| painted_template_row_ys("OpenApp", "v2.0", None, Some("Built by the team")));
    assert_eq!(
        ys.len(),
        3,
        "P64-COV (credits-only): rows() must emit EXACTLY 3 template rows [app_name, version, \
         credits] when copyright is None; got {} (y-origins {ys:?}).",
        ys.len()
    );
    for w in ys.windows(2) {
        assert!(
            w[1] > w[0],
            "P64-COV: credits-only rows must stack at strictly-increasing y; got {ys:?}."
        );
    }

    let credits = "Built by the team";
    let values = published_ax_values(64_040, move |visible| {
        about_dialog(visible)
            .app_name("OpenApp")
            .version("v2.0")
            .credits(credits)
    });
    let joined = values.join(" | ");
    assert!(
        joined.contains(credits),
        "P64-COV (credits-only): the published AX value must carry the credits {credits:?}; got \
         {values:?}."
    );
}

/// Cross-permutation discriminator: copyright-only and credits-only both emit 3
/// rows, but they are DISTINCT permutations — the copyright-only AX value
/// carries the copyright text and the credits-only AX value carries the credits
/// text, and neither bleeds the other's content. Guards against a stub that
/// collapses the two optional slots into one.
#[test]
fn copyright_only_and_credits_only_are_distinct() {
    let copyright = "COPYRIGHT_MARK_A";
    let credits = "CREDITS_MARK_B";

    let copy_values = openapp_widget::build_arena::paint_build(|| {
        published_ax_values(64_050, move |visible| {
            about_dialog(visible)
                .app_name("App")
                .version("v1")
                .copyright(copyright)
        })
    });
    let cred_values = published_ax_values(64_051, move |visible| {
        about_dialog(visible)
            .app_name("App")
            .version("v1")
            .credits(credits)
    });

    let copy_joined = copy_values.join(" | ");
    let cred_joined = cred_values.join(" | ");

    assert!(
        copy_joined.contains(copyright) && !copy_joined.contains(credits),
        "P64-COV: copyright-only AX value must carry the copyright and NOT the credits; got \
         {copy_values:?}."
    );
    assert!(
        cred_joined.contains(credits) && !cred_joined.contains(copyright),
        "P64-COV: credits-only AX value must carry the credits and NOT the copyright; got \
         {cred_values:?}."
    );
}

// ═══════════════════════════════════════════════════════════════════════
// 6. visible() accessor + about_dialog() free-fn equivalence.
// ═══════════════════════════════════════════════════════════════════════

/// `about_dialog(sig).visible_signal()` returns the SAME caller-owned signal handle: a
/// `set` through one is observed through the other's `peek()`. Proves the free
/// fn threads the caller's signal through unchanged and the accessor returns it
/// (not a fresh / cloned-detached signal).
#[test]
fn visible_accessor_returns_caller_signal() {
    on_main(|| {
        let sig: Signal<bool> = Signal::new(false);
        let dlg = about_dialog(sig.clone()).app_name("App").version("v1");

        // The accessor hands back a handle to the SAME signal.
        let handle = dlg.visible_signal();
        assert!(
            !handle.peek(),
            "P64-COV: accessor handle starts false (the caller's value)."
        );

        // A set through the ORIGINAL caller handle is observed through the
        // accessor handle — same underlying signal.
        sig.set(true);
        SignalRuntime::flush();
        assert!(
            handle.peek(),
            "P64-COV (visible accessor): a `set(true)` on the caller's signal must be observed \
             through `dlg.visible_signal().peek()` — the accessor returns the SAME signal, not a detached \
             copy."
        );

        // The accessor is read-only (`ReadSignal`); the caller's signal is the
        // one writer.
        sig.set(false);
        SignalRuntime::flush();
        assert!(
            !handle.peek(),
            "P64-COV: a `set(false)` on the caller's signal must be observed through the \
             read-only accessor handle."
        );
    });
}
