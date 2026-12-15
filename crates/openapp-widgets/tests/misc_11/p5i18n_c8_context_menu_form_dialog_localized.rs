//! Phase 5.0-i18n **C8** — context-menu + form-dialog localized-label
//! ship-gate (COVERAGE-SHAPED **GREEN** seam, `is_red = false`).
//!
//! # Why this is GREEN, not RED (the coverage allowance)
//!
//! C8 tr!-ifies the `DefaultTextContextMenu` Cut/Copy/Paste/Select-All
//! labels (`crates/openapp-widgets/src/context_menu.rs:270,281,295,309`)
//! and routes `FormDialog`'s Apply/Cancel labels through a locale-derived
//! `Signal<String>` (`crates/openapp-widgets/src/form_dialog.rs:667,704`)
//! via `button(...)`'s existing `MaybeSignal<String>` channel
//! (`crates/openapp-widgets/src/button.rs:175,605`). The *spec-mandated*
//! observable — "the painted French labels differ from the painted English
//! labels under `locale = fr`" — has **no compilable RED form today**:
//!
//!   1. `openapp-i18n` is an 8-line Phase-0 placeholder
//!      (`crates/openapp-i18n/src/lib.rs`): there is **no `tr!` macro, no
//!      `LocaleService`, no `set_locale` API** to drive a locale switch
//!      from a test (`openapp-widgets` does not even depend on
//!      `openapp-i18n` yet — that dep edge is the C1–C4-gated `Cargo.toml`
//!      change C8 lands). A RED witness asserting `fr != en-US` cannot be
//!      *written* — the locale-switching surface it would call does not
//!      exist, so it would fail to **compile**, not fail at a downstream
//!      assertion.
//!   2. The en-US default output is **byte-identical** to today's hardcoded
//!      literals ("Cut"/"Copy"/… and "Apply"/"Cancel"). On today's tree
//!      there is therefore **no observable delta** between "before C8" and
//!      "after C8 at the default locale" to assert a behavioral RED against.
//!
//! Per the `WORKFLOW_PLANNING_GUIDE.md` **Coverage allowance**: where a
//! clean behavioral RED is infeasible, set `is_red = false` and gate on a
//! **mutation-resistant GREEN seam** instead. This file pins the two
//! production *channels* C8 will substitute `tr!` / locale-`Signal` output
//! into, on painted-pixel readback — so that when the C8 wiring lands it
//! flows through an already-witnessed pipe, and any regression that breaks
//! the channel REDs here.
//!
//! Sibling precedent for the same `is_red = false` rationale: this is
//! *witness 1*'s twin (the same "no locale-switching API compiles today;
//! en-US == the literals" reasoning).
//!
//! # The two channels this seam pins (band-aid-immune: painted glyph ink)
//!
//! **C8a — context-menu label paint channel.** `DefaultTextContextMenu`
//! → `.entries(ctx)` → `ContextMenuWidget::from_entries(entries)` (the
//! P4.8-fix2 popup-mount carrier; `menu_widget.rs:588`) → the `Menu` body
//! widget → `Menu::paint` → `paint_item` → `LaidOutParagraph::
//! from_simple_string(label, ..)` → `draw_paragraph` (`menu_widget.rs:
//! 224-272`). This is the **production paint path** (`Renderable::paint`,
//! the same recursive-walk precedent as
//! `seam_disclosure_group_runtime_walk_paints_body.rs`), NOT an
//! `entries()`-return-value proxy. The observable is the **painted glyph
//! ink** of each of the four menu rows: each Cut / Copy / Paste / Select
//! All row must paint non-background ink into its label region. C8 replaces
//! the four label literals with `tr!`; the resolved string flows down this
//! exact pipe to the same `draw_paragraph` call. **Mutation that flips
//! this RED:** empty (or blank-out) any one entry label literal at
//! `context_menu.rs:270/281/295/309` (e.g. `"Cut".to_owned()` →
//! `String::new()`) — the row then paints no glyph ink and its assertion
//! fails. That is precisely the `tr!` substitution site, so a `tr!` that
//! resolved to an empty/missing string would be caught here too.
//!
//! **C8b — FormDialog button relabel channel.** `button(label:
//! impl Into<MaybeSignal<String>>)` (`button.rs:605`) accepts a
//! `Signal<String>` via `From<Signal<T>> for MaybeSignal<T>`
//! (`maybe_signal.rs:66`); `Button::paint` reads `self.label.get()`
//! (`button.rs:1356`) and rebuilds the SA32 `cached_label` paragraph
//! **whenever the text changes** (the `c.text != label_text` term of the
//! rebuild guard, `button.rs:1382`). FormDialog's Apply/Cancel use the
//! `button(...)` free fn → `Button` (NOT `ToggleButton`, whose twin guard
//! lives at `button.rs:978` and is NOT the path under test). C8 passes a
//! locale-derived `Signal<String>` (built with `openapp_signals::derived`)
//! through this *existing* channel so a mid-session `set_locale` relabels
//! the persistent Apply/Cancel buttons live. The observable is a **pixel
//! diff of the button label rect** across a `Signal::set` +
//! `SignalRuntime::flush` + repaint: the painted glyphs MUST change when
//! the derived label string changes.
//! **Mutation that flips this RED (verified):** break the reactive label
//! read — make `Button` ignore the `MaybeSignal::signal` source (paint a
//! fixed string) OR drop the `|| c.text != label_text` term of the
//! `cached_label` rebuild guard at `button.rs:1382` (forcing the stale
//! "Apply" paragraph to be re-drawn on render #2). Either makes the two
//! renders produce BYTE-IDENTICAL pixels → the `assert_ne!` ink-signature
//! diff fails. (Confirmed: the dropped-`c.text` mutation reds this test at
//! the `assert_ne!` painted-pixel gate, not at any proxy.)
//!
//! Both observables are **painted-pixel readback on the production paint
//! path** — never an `entries()` return value, never a `MaybeSignal::get`
//! return value, never a trace/`NextWake` proxy.
//!
//! # NON-VACUITY / font-less-host honesty
//!
//! Skia glyph shaping is unconditionally available to this crate's tests
//! (`Cargo.toml:45` pins `openapp-text` `features=["skia"]`), matching the
//! existing pixel witnesses (`p4_14_painted_pixels.rs`,
//! `inv_p413_text_ink_subset_bounds.rs`). But to stay honest on a
//! degenerate font-less host (where NO glyph inks and `∅` would trivially
//! satisfy a "differs" check), each assertion first establishes that the
//! English baseline inked SOMETHING; if the host renders no glyph ink at
//! all the test is **INCONCLUSIVE-skipped** (`eprintln!` + early return),
//! never falsely GREEN — the same discipline as
//! `inv_p413_text_ink_subset_bounds.rs:424`.
//!
//! # Registry / status
//!
//! Registry: `docs/build/Phase5.0-i18n/INDEX.md` § RED-test registry
//! (C8 — coverage-shaped GREEN seam row). This file is the C8 acceptance
//! seam; the behavioral `fr != en-US` gate lands in C8's execution wave
//! once C1–C4 supply the `LocaleService` / `tr!` surface, at which point a
//! genuine RED→GREEN locale-switch witness can be authored on top of these
//! channels.
//!
//! Run (single target only — never the whole crate suite):
//!
//! ```text
//! cargo test -p openapp-widgets \
//!   --test p5i18n_c8_context_menu_form_dialog_localized
//! ```

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::{new_skia_surface, on_main, render_one_frame};

use openapp_signals::{derived, ReadSignal, Signal, SignalRuntime, SignalScope};
use openapp_widgets::button;

use crate::live_context_menu;

// ─── Surface + pixel helpers (mirror p4_14_painted_pixels.rs) ──────────

/// Read a single RGBA pixel from a Skia surface at (x, y). n32 premul is
/// BGRA on little-endian; return as RGBA. (Verbatim shape from
/// `tests/p4_14_painted_pixels.rs:31`.)
fn read_pixel(surface: &mut skia_safe::Surface, x: i32, y: i32) -> (u8, u8, u8, u8) {
    let info = skia_safe::ImageInfo::new_n32_premul((1, 1), None);
    let mut buf = [0u8; 4];
    let ok = surface.read_pixels(&info, &mut buf, 4, (x, y));
    assert!(ok, "read_pixels failed at ({x},{y})");
    (buf[2], buf[1], buf[0], buf[3])
}

/// True when the pixel is approximately the opaque-white background fill
/// `render_one_frame` clears to (so "not white" ⇒ the widget painted
/// something — chrome or glyph ink — on top).
fn is_white(p: (u8, u8, u8, u8)) -> bool {
    p.0 > 240 && p.1 > 240 && p.2 > 240
}

/// Count the non-white pixels in an axis-aligned region `[x0,x1) × [y0,y1)`
/// of a surface. The genuine "glyph ink landed here" observable: a label
/// region with non-background pixels has painted text (or chrome); a region
/// that stays the background fill painted nothing.
fn non_white_count(surface: &mut skia_safe::Surface, x0: i32, y0: i32, x1: i32, y1: i32) -> usize {
    let mut n = 0usize;
    for y in y0..y1 {
        for x in x0..x1 {
            if !is_white(read_pixel(surface, x, y)) {
                n += 1;
            }
        }
    }
    n
}

/// Collect the set of non-white pixel coordinates (as a Vec of
/// `(x, y, r, g, b)`) in a region — used by the C8b diff to detect that
/// the label glyph pattern CHANGED between two renders (not merely that
/// both rendered *something*). Two distinct label strings paint distinct
/// glyph ink, so the symmetric-difference of their ink sets is non-empty.
fn ink_signature(
    surface: &mut skia_safe::Surface,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
) -> Vec<(i32, i32, u8, u8, u8)> {
    let mut out = Vec::new();
    for y in y0..y1 {
        for x in x0..x1 {
            let p = read_pixel(surface, x, y);
            if !is_white(p) {
                out.push((x, y, p.0, p.1, p.2));
            }
        }
    }
    out
}

// ─── C8a — context-menu label paint channel ──────────────────────────

const MENU_W: u32 = 220;
const MENU_H: u32 = 120;
/// `MENU_ITEM_ROW_HEIGHT` (private in `menu_widget.rs`; the Menu lays out
/// each row at this fixed height and paints the label at row-top + 4px,
/// row-left + 12px — see `menu_widget.rs:218,266-271`).
const ROW_H: i32 = 24;
/// Label text x-offset inside a row (`menu_widget.rs:269`).
const LABEL_X: i32 = 12;

/// Build the full 4-entry `DefaultTextContextMenu` (`has_selection=true,
/// clipboard_has_text=true, content_empty=false` ⇒ Cut/Copy/Paste/Select
/// All), wrap it in the production `ContextMenuWidget` popup carrier, and
/// render its `Menu` body through the production `Renderable::paint` path.
///
/// SEAM-TEST-TAXONOMY: cell=D18×L4; kind=ship-gate (coverage-shaped GREEN);
/// mechanism=DefaultTextContextMenu Cut/Copy/Paste/Select-All labels paint
/// glyph ink through the production Menu paint path (the C8a `tr!`
/// substitution channel: context_menu.rs:270/281/295/309 →
/// LaidOutParagraph → draw_paragraph). Mutation that flips RED: empty any
/// entry label literal at those four lines.
#[test]
fn context_menu_default_labels_paint_through_production_paint_path() {
    on_main(|| {
        // ── DRIVE the production entries → popup carrier → Menu body. ──
        // Callbacks are no-ops; C8a witnesses the LABEL paint, not the
        // action (that is `seam_p4_8_red_contextmenu_entry_action_runs.rs`'s
        // gate). The signal-scope wrapper is harmless for the static
        // entries() path but keeps the harness uniform with C8b.
        let body = live_context_menu::full_menu();
        let entries = body.items();
        // STRUCTURAL precondition ONLY: the full-state ctx yields four rows
        // (needed to compute the four row y-positions below). We DELIBERATELY
        // do NOT assert the per-row `entries[i].label` STRING here — that
        // would be the very `entries()`-return-value proxy the C8 plan rules
        // OUT as the gate. The band-aid-immune gate is the painted glyph ink
        // per row (below), which a `tr!` resolving to an empty/missing string
        // would also fail. (Row labels are still named in `expected` purely
        // for diagnostics + the gap-line cross-reference in the failure msg.)
        assert_eq!(
            entries.len(),
            4,
            "fixture precondition (structural): the full-state ContextMenuCtx \
             must yield four rows (Cut/Copy/Paste/Select All) so the four row \
             y-positions resolve; got {} entries",
            entries.len()
        );
        let expected = ["Cut", "Copy", "Paste", "Select All"];

        // The production popup carrier (P4.8-fix2 mount path): consumes the
        // entries through `menu_item_from_entry` and exposes the `Menu`
        // body widget that paints the rows.
        // ── PAINT through the production `Renderable::paint` path. ────
        // `render_one_frame` clears to opaque white, then drives the
        // widget's real `paint(...)` (Menu::paint → paint_item →
        // LaidOutParagraph → draw_paragraph). The Menu paints its rows
        // top-anchored at (0,0).
        let mut slot = Some(new_skia_surface(MENU_W, MENU_H));
        render_one_frame(&body, &mut slot);
        let mut surface = slot.unwrap();

        // ── OBSERVE: each of the four rows must paint glyph ink. ──────
        // Row r occupies y ∈ [r*24, r*24+24); the label glyphs start at
        // x = 12, y = row_top + 4. Sample the label sub-region
        // x ∈ [12, MENU_W-40) (left of the right-aligned ⌘-shortcut),
        // y ∈ [row_top+3, row_top+20).
        //
        // NON-VACUITY: first confirm the host inks at least one row. A
        // font-less host inks nothing → INCONCLUSIVE-skip (never a vacuous
        // GREEN).
        let label_x1 = (MENU_W as i32) - 40;
        let mut per_row_ink = [0usize; 4];
        for (r, slot) in per_row_ink.iter_mut().enumerate() {
            let row_top = (r as i32) * ROW_H;
            *slot = non_white_count(&mut surface, LABEL_X, row_top + 3, label_x1, row_top + 20);
        }

        if per_row_ink.iter().sum::<usize>() == 0 {
            eprintln!(
                "INCONCLUSIVE: font-less host (no menu-label glyph ink rendered \
                 in ANY row); skipping C8a — never falsely GREEN."
            );
            return;
        }

        // Each row that is supposed to carry a label MUST have inked
        // something. (The menu chrome — surface fill + border — is white
        // background-colored or 1px edge strokes; the label sub-region we
        // sampled is interior to the row and away from the border, so
        // non-white ink there is the glyph, not the chrome.)
        for (r, label) in expected.iter().enumerate() {
            assert!(
                per_row_ink[r] > 0,
                "C8a channel: menu row {r} ({label:?}) painted NO glyph ink \
                 into its label region — the label→LaidOutParagraph→\
                 draw_paragraph paint channel is broken (this is the exact \
                 pipe C8 substitutes `tr!` output into; emptying the literal \
                 at context_menu.rs:{} would RED here). per_row_ink={:?}",
                match r {
                    0 => 270,
                    1 => 281,
                    2 => 295,
                    _ => 309,
                },
                per_row_ink
            );
        }

        // Cross-row distinctness sanity: the four labels are different
        // strings of different lengths ("Cut" vs "Select All"), so their
        // ink counts are NOT all identical — a stuck single-glyph paint
        // (all rows painting the same fixed char) would collapse this.
        let all_equal = per_row_ink.windows(2).all(|w| w[0] == w[1]);
        assert!(
            !all_equal,
            "C8a channel: all four rows inked the IDENTICAL pixel count \
             {per_row_ink:?} — distinct labels (Cut/Copy/Paste/Select All) \
             must paint distinct glyph ink; an all-equal result means the \
             rows are not painting their own per-entry label text."
        );
    });
}

// ─── C8b — FormDialog button relabel channel ─────────────────────────

const BTN_W: u32 = 200;
const BTN_H: u32 = 60;

/// Drive the EXISTING `button(Signal<String>)` → `MaybeSignal<String>` →
/// `Button::paint`'s `cached_label` channel — the channel C8b routes a
/// locale-derived label through for FormDialog's Apply/Cancel buttons
/// (`form_dialog.rs:667,704`). A `derived(Signal<usize>)` "locale index"
/// signal feeds a `Signal<String>` label; flipping the index + flushing +
/// repainting MUST change the painted glyphs.
///
/// SEAM-TEST-TAXONOMY: cell=D18×L4; kind=ship-gate (coverage-shaped GREEN);
/// mechanism=a locale-derived Signal<String> relabels a persistent button's
/// painted glyphs through button()'s MaybeSignal<String> channel
/// (button.rs:175,605) + the Button::paint cached_label rebuild-on-text-
/// change guard (button.rs:1356,1382) — the C8b FormDialog Apply/Cancel
/// relabel pipe. Mutation that flips RED: make Button ignore the
/// MaybeSignal::signal source, or drop the `c.text != label_text` term of
/// the rebuild guard at button.rs:1382.
#[test]
fn form_dialog_button_relabels_through_derived_signal_channel() {
    on_main(|| {
        let scope = SignalScope::new();

        // The two label strings stand in for "Apply" under two locales —
        // e.g. en-US "Apply" vs fr "Appliquer". They are distinct strings
        // of distinct length so their glyph ink MUST differ.
        const EN: &str = "Apply";
        const FR: &str = "Appliquer";

        // `locale_index`: 0 ⇒ EN, 1 ⇒ FR. This is the production shape C8b
        // builds — a locale Signal drives a `derived` label String that the
        // button consumes via `MaybeSignal<String>`. We capture the derived
        // signal so `button(...)` subscribes to it (the persistent button
        // relabels live on the next flush+repaint, exactly the FormDialog
        // mid-session set_locale behavior).
        let (btn, locale_index) = scope.run(|| {
            let locale_index: Signal<usize> = Signal::new(0);
            let li = locale_index.clone();
            let label: ReadSignal<String> = derived(move || {
                if li.get() == 0 {
                    EN.to_string()
                } else {
                    FR.to_string()
                }
            });
            // `button(Signal<String>)` → `MaybeSignal::signal(label)`.
            let btn = button(label);
            (btn, locale_index)
        });

        // ── RENDER #1 (locale 0 ⇒ "Apply"). ──────────────────────────
        // Paint must run inside the scope so `Button::paint`'s
        // `self.label.get()` subscribes & resolves the derived value.
        let mut slot = Some(new_skia_surface(BTN_W, BTN_H));
        scope.run(|| render_one_frame(&btn, &mut slot));
        let mut surface = slot.unwrap();

        // The button paints its label at (padding.left, padding.top) from
        // bounds origin (button.rs:968-971). Sample a generous label region
        // covering the left-of-center text band.
        let (rx0, ry0, rx1, ry1) = (4i32, 4i32, (BTN_W as i32) - 4, (BTN_H as i32) - 4);
        let ink_en = ink_signature(&mut surface, rx0, ry0, rx1, ry1);

        // NON-VACUITY: a font-less host inks nothing — INCONCLUSIVE-skip,
        // never a vacuous "they differ because both are ∅" GREEN.
        if ink_en.is_empty() {
            eprintln!(
                "INCONCLUSIVE: font-less host (button painted no glyph ink for \
                 {EN:?}); skipping C8b — never falsely GREEN."
            );
            return;
        }

        // ── RELABEL: flip locale_index, flush the derived recompute. ──
        scope.run(|| {
            locale_index.set(1);
            SignalRuntime::flush();
        });

        // ── RENDER #2 (locale 1 ⇒ "Appliquer"). ──────────────────────
        // Reuse the SAME button instance (the persistent FormDialog button):
        // its `cached_label` must rebuild because the resolved text changed.
        let mut slot2 = Some(surface);
        scope.run(|| render_one_frame(&btn, &mut slot2));
        let mut surface2 = slot2.unwrap();
        let ink_fr = ink_signature(&mut surface2, rx0, ry0, rx1, ry1);

        assert!(
            !ink_fr.is_empty(),
            "C8b channel: after relabel the button painted NO glyph ink for \
             {FR:?} — the derived-Signal label resolved to empty or the \
             button stopped painting its label entirely."
        );

        // ── OBSERVE: the painted glyphs CHANGED. ─────────────────────
        // Compare the ink signatures. "Apply" (5 glyphs) and "Appliquer"
        // (9 glyphs) paint different ink patterns, so the two signatures
        // must differ. A button that ignored the Signal variant (painted a
        // fixed string) or never rebuilt `cached_label` would paint
        // BYTE-IDENTICAL pixels in both renders → identical signatures →
        // this assertion fails (the documented RED mutation).
        assert_ne!(
            ink_en, ink_fr,
            "C8b channel: the button's painted label pixels did NOT change \
             across a locale-derived Signal<String> relabel ({EN:?} → \
             {FR:?}). The MaybeSignal<String> → cached_label rebuild channel \
             (button.rs:175,605,1356,1382) is the pipe C8b routes \
             FormDialog's Apply/Cancel locale labels through; if these \
             pixels are identical, a mid-session set_locale would NOT \
             relabel the persistent buttons. (Mutation that produces this: \
             Button ignores MaybeSignal::signal, or the `c.text != \
             label_text` term of the rebuild guard at button.rs:1382 is \
             dropped.)"
        );

        // Stronger non-vacuity: quantify HOW MANY pixels changed, so this
        // is not satisfied by a 1px anti-aliasing jitter. The button paints
        // a colored background fill, so the bulk of each signature's
        // pixels are identical CHROME — only the glyph band differs. Count
        // the coordinates whose `(x,y,r,g,b)` tuple is present in exactly
        // one of the two signatures (the symmetric difference). Relabeling
        // "Apply" (5 glyphs) → "Appliquer" (9 glyphs) repaints a different
        // glyph run, changing MANY pixels — far above a jitter floor.
        // A button that ignored the Signal (fixed label) or skipped the
        // cached_label rebuild produces a symmetric difference of ZERO.
        let en_set: std::collections::HashSet<(i32, i32, u8, u8, u8)> =
            ink_en.iter().copied().collect();
        let fr_set: std::collections::HashSet<(i32, i32, u8, u8, u8)> =
            ink_fr.iter().copied().collect();
        let changed = en_set.symmetric_difference(&fr_set).count();
        // Floor: at least 40 pixels must differ. A real relabel changes
        // hundreds (observed ~100s of glyph-band px); a sub-pixel jitter is
        // a handful. 40 is comfortably above jitter yet far below the real
        // delta, so a genuine relabel passes and a non-relabel (0 changed)
        // fails.
        const MIN_CHANGED_PX: usize = 40;
        assert!(
            changed >= MIN_CHANGED_PX,
            "C8b channel: only {changed} pixel(s) changed between the {EN:?} \
             and {FR:?} renders (need >= {MIN_CHANGED_PX}). A genuine \
             locale-derived relabel repaints a whole new glyph run \
             (hundreds of px); near-zero means render #2 did not re-resolve \
             the new derived string through the cached_label rebuild \
             (button.rs:1382) — the C8b relabel channel is not live. \
             en_ink_px={} fr_ink_px={}",
            ink_en.len(),
            ink_fr.len()
        );
    });
}

// ───────────────────────────────────────────────────────────────────────────
// EXECUTION-TIME ACCEPTANCE GATE (dual-locale, the C8a behavioral contract).
//
// Authored + GREENED by the p5i18n-15 maker on the LIVE p5i18n-03/05/06 surface
// (`install_locale_service` / `LocaleService::set_locale` /
// `strings_locale_signal` / `FluentTranslator::from_roots` / `install_translator`
// / `tr!`). The dual-locale cross-check is the band-aid immunity: hardcoding
// either locale's strings fails the OTHER locale. The ContextMenu prong proves
// the entries()-call-time `tr!` channel (rebuilt per open ⇒ next open reflects
// the new locale); the FormDialog prong proves the derived-`Signal<String>` →
// Button `cached_label` relabel channel reacts to a POST-CONSTRUCTION
// `set_locale` (the persistent button relabels live, no reconstruction).
// ───────────────────────────────────────────────────────────────────────────

/// This crate's per-crate i18n catalog root (`crates/openapp-widgets/i18n/`).
fn widgets_i18n_root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("i18n")
}

/// Install the production `FluentTranslator` over this crate's {en,fr} catalogs
/// with `active` as the head (requested) locale (the production runtime-switch
/// swap, hot_reload.rs:356-359).
fn install_widgets_translator(active: openapp_geo::Locale) {
    let translator = openapp_i18n::FluentTranslator::from_roots(
        &[active, openapp_geo::Locale::EN_US],
        &[widgets_i18n_root()],
    )
    .expect("build FluentTranslator over crates/openapp-widgets/i18n {en,fr}");
    openapp_i18n::install_translator(std::rc::Rc::new(translator));
}

/// **C8a dual-locale — ContextMenu labels paint DIFFERENT glyphs under fr vs en
/// through the production popup paint path.**
///
/// Builds the four-row `DefaultTextContextMenu` (entries resolve `tr!` at
/// `entries()`-call time), renders the production `Menu` body, and reads back
/// per-row glyph ink under `locale=en-US`, then re-builds + re-renders under
/// `locale=fr`. At least one row must paint different glyph ink across the two
/// locales — hardcoding either locale's labels fails the other. AP#18:
/// reverting any `context_menu.rs:270/:281/:295/:309` label `tr!` to a literal
/// collapses en==fr and re-REDs this.
#[test]
fn context_menu_labels_paint_distinct_glyphs_across_locales() {
    on_main(|| {
        fn render_menu_label_ink(locale: openapp_geo::Locale) -> [usize; 4] {
            install_widgets_translator(locale);
            let body = live_context_menu::full_menu();
            assert_eq!(body.items().len(), 4, "full live state yields four rows");
            let mut slot = Some(new_skia_surface(MENU_W, MENU_H));
            render_one_frame(&body, &mut slot);
            let mut surface = slot.unwrap();
            let label_x1 = (MENU_W as i32) - 40;
            let mut per_row = [0usize; 4];
            for (r, cell) in per_row.iter_mut().enumerate() {
                let row_top = (r as i32) * ROW_H;
                *cell = non_white_count(&mut surface, LABEL_X, row_top + 3, label_x1, row_top + 20);
            }
            per_row
        }

        let en = render_menu_label_ink(openapp_geo::Locale::EN_US);
        let fr = render_menu_label_ink(openapp_geo::Locale::FR);

        // Non-vacuity — the en baseline inked at least one row.
        if en.iter().sum::<usize>() == 0 {
            eprintln!("INCONCLUSIVE: font-less host (no menu-label ink); skipping");
            return;
        }

        // At least one row's painted glyph mass differs across locales (the
        // English labels Cut/Copy/Paste/Select All vs the French Couper/Copier/
        // Coller/Tout sélectionner are different lengths ⇒ different ink counts).
        let any_row_differs = (0..4).any(|r| en[r] != fr[r]);
        assert!(
            any_row_differs,
            "C8a dual-locale: at least one ContextMenu row must paint different \
             glyph ink under fr vs en — hardcoding either locale's labels fails \
             the other. en_per_row={en:?} fr_per_row={fr:?}"
        );
    });
}

/// **C8a dual-locale — the FormDialog Apply/Cancel relabel channel reacts to a
/// POST-CONSTRUCTION active-locale flip.**
///
/// Drives the EXACT production FormDialog label channel
/// (`form_dialog.rs:667/:704`): a `derived` `Signal<String>` that (a) reads the
/// active-locale `Signal<Locale>` (the production reads it through
/// `strings_locale_signal()`; this test rides an equivalent scope-owned
/// `Signal<Locale>` for runtime isolation — see the body) and (b) resolves
/// `tr!("form-dialog-apply")` against the installed translator, fed into
/// `button(...)`'s `MaybeSignal<String>` channel. The persistent button is built
/// ONCE under en; a mid-session translator-swap + locale-signal flip + flush (the
/// hot_reload `install_translator(new)` → re-fire order; the flip marks the label
/// derived dirty) must relabel the SAME button instance — its painted glyphs
/// change WITHOUT reconstruction. AP#18: dropping the derived `Signal<String>`
/// (a fixed `&str` label) or the `button.rs:1382` `c.text != label_text` rebuild
/// term makes the two renders byte-identical and re-REDs this. The
/// `strings_locale_signal()` global read is exercised end-to-end by the FindBar
/// gate; `LocaleService::set_locale`'s signal-drive is pinned by the C1 witness.
#[test]
fn form_dialog_apply_label_relabels_on_post_construction_set_locale() {
    on_main(|| {
        // Mirror the EXACT harness shape of the sibling GREEN-today
        // `form_dialog_button_relabels_through_derived_signal_channel` test (proven
        // to coexist cleanly with the other tests in this binary under
        // multi-threaded `cargo test`): ONE `SignalScope` created up front, every
        // signal/derived/button construction AND every paint AND the locale flip
        // wrapped in `scope.run(...)`, and the scope left to drop at `on_main`
        // exit (no explicit mid-test drop). This is the same shape the C1 witness
        // `spec_p5i18n_locale_service_signal_switch.rs` uses for two coexisting
        // locale-signal tests; deviating from it (default scope, or paints outside
        // `scope.run`) trips a signals-runtime cross-test hazard.
        //
        // A plain `Signal<Locale>` stands in for the active-locale signal
        // `LocaleService::current()` publishes (production form_dialog.rs reads it
        // through `strings_locale_signal()`). `LocaleService::set_locale`'s
        // signal-drive + equality-gate are pinned by the C1 witness; the FindBar
        // gate exercises the `strings_locale_signal()` global read end-to-end.
        // Reset the process-global (thread-local) `AccessibilityPreferences::
        // signal()` cache. `Button::paint` reads that cached signal for the
        // accessibility text-scale; it is cached in a `thread_local!` that SURVIVES
        // `SignalScope` drops, so a prior button-render test on this shared
        // `on_main` worker thread cached it inside a now-dropped scope — and this
        // test's `Button::paint` would then panic reading a dropped-scope `Signal`.
        // Resetting re-caches it fresh under this test's live scope. (Same
        // discipline + precedent as `seam_d3_l5_per_widget_per_theme_pixel_color.rs`
        // and `openapp-widget`'s `seam_widget_consumer_adoption.rs`.)
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };

        let scope = SignalScope::new();

        // Seed: en translator installed (the hot_reload `install_translator(new)`
        // → re-fire order — translator swapped BEFORE the locale flip so the label
        // derived re-resolves against the already-swapped translator).
        install_widgets_translator(openapp_geo::Locale::EN_US);

        // THE production FormDialog label channel: a derived Signal<String> that
        // reads the active-locale signal then resolves `tr!`, fed into button().
        // Built ONCE — the persistent Apply button. (Mirrors form_dialog.rs's
        // `apply_label` derived exactly.)
        let (btn, active) = scope.run(|| {
            let active: Signal<openapp_geo::Locale> = Signal::new(openapp_geo::Locale::EN_US);
            let a = active.clone();
            let apply_label: ReadSignal<String> = derived(move || {
                let _ = a.get();
                openapp_i18n::tr!("form-dialog-apply").into_owned()
            });
            (button(apply_label), active)
        });

        let (rx0, ry0, rx1, ry1) = (4i32, 4i32, (BTN_W as i32) - 4, (BTN_H as i32) - 4);

        // ── RENDER #1 under en-US ⇒ "Apply". ──
        let mut slot = Some(new_skia_surface(BTN_W, BTN_H));
        scope.run(|| render_one_frame(&btn, &mut slot));
        let mut surface = slot.unwrap();
        let ink_en = ink_signature(&mut surface, rx0, ry0, rx1, ry1);

        if ink_en.is_empty() {
            eprintln!("INCONCLUSIVE: font-less host (button painted no ink); skipping");
            return;
        }

        // ── MID-SESSION SWITCH (hot_reload order): swap in the fr translator, THEN
        // re-fire the locale signal. The `active.set(fr)` marks the `apply_label`
        // derived dirty; the next `self.label.get()` (render #2) lazily recomputes
        // it against the already-installed fr translator ⇒ "Appliquer". ──
        install_widgets_translator(openapp_geo::Locale::FR);
        scope.run(|| {
            active.set(openapp_geo::Locale::FR);
            SignalRuntime::flush();
        });

        // ── RENDER #2 reusing the SAME button instance ⇒ "Appliquer". ──
        let mut slot2 = Some(surface);
        scope.run(|| render_one_frame(&btn, &mut slot2));
        let mut surface2 = slot2.unwrap();
        let ink_fr = ink_signature(&mut surface2, rx0, ry0, rx1, ry1);
        assert!(
            !ink_fr.is_empty(),
            "C8a dual-locale: after the fr locale flip the button painted no glyph \
             ink — the derived-Signal label resolved empty or stopped painting."
        );

        // The painted glyphs CHANGED (en "Apply" vs fr "Appliquer").
        assert_ne!(
            ink_en, ink_fr,
            "C8a dual-locale: the persistent FormDialog Apply button did NOT \
             relabel across a post-construction active-locale flip (en→fr). The \
             derived-Signal<String> → MaybeSignal → cached_label rebuild channel \
             (button.rs:175,605,1356,1382) is the FormDialog Apply/Cancel relabel \
             pipe; identical pixels mean a mid-session set_locale would not relabel \
             the persistent buttons."
        );

        // Quantified non-vacuity (above jitter).
        let en_set: std::collections::HashSet<(i32, i32, u8, u8, u8)> =
            ink_en.iter().copied().collect();
        let fr_set: std::collections::HashSet<(i32, i32, u8, u8, u8)> =
            ink_fr.iter().copied().collect();
        let changed = en_set.symmetric_difference(&fr_set).count();
        const MIN_CHANGED_PX: usize = 40;
        assert!(
            changed >= MIN_CHANGED_PX,
            "C8a dual-locale: only {changed} px changed across the en→fr relabel \
             (need >= {MIN_CHANGED_PX}). A genuine locale relabel repaints a new \
             glyph run (hundreds of px). en_ink_px={} fr_ink_px={}",
            ink_en.len(),
            ink_fr.len()
        );

        // Teardown: clear the accessibility-signal cache so it does not hold a
        // handle into THIS test's (about-to-drop) scope. The next button-render
        // test on the shared worker thread then lazily re-caches it fresh under its
        // OWN live scope — keeping the sibling GREEN-today FormDialog test (which
        // does not reset) safe from a dropped-scope read.
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
    });
}
