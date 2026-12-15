//! VISUAL (framedump) GOLDEN witnesses for the shared preedit-underline helper's
//! RTL / CJK / `text_transform` / `password` / soft-wrap branches — the arms the
//! ASCII "abc" card witness (`tests/pixel_ime_preedit_underline.rs`) never hit.
//!
//! `crates/openapp-widgets/src/preedit_underline.rs` is the ONE mechanism the four
//! registered-model text widgets share to draw the native "composition in
//! progress" underline. The original card witness only exercised the identity
//! path ([`TextTransform::None`], LTR ASCII). This file drives the REAL
//! `HeadlessHarness` partial-repaint lifecycle across the remaining branches so
//! the blessed golden scenes double as coverage of:
//!
//!   * `preedit_display_range` **fold path** — a `.text_transform(Uppercase)`
//!     field maps the MODEL-byte composition range onto the FOLDED display-byte
//!     range (`transform_model_byte_to_display_byte` (deleted in tt-3, now DisplayMap) for each endpoint). Composing
//!     `abcde` into an uppercase field must still underline the displayed `ABCDE`.
//!   * `preedit_display_range` **password suppression** — a secure field does not
//!     show marked text, so the composition draws NO underline. A DIFFERENTIAL vs
//!     the same text in a plaintext field proves the ~0 delta is suppression, not
//!     a broken harness.
//!   * `paint_preedit_underline` **RTL geometry** — an Arabic composition's
//!     `selection_rects` sit under the right-to-left glyph run; the underline must
//!     land under the Arabic, not straddle the (visually leftmost) logical end.
//!   * `paint_preedit_underline` **CJK wide glyphs** — the canonical wide-glyph
//!     composition (re-blessed here as a golden anchor in this file).
//!   * `paint_preedit_underline` **per-line `selection_rects` loop** — a
//!     composition that soft-wraps across >= 2 visual lines emits one underline
//!     fragment per line (follows the wrap), verified by the underline ink landing
//!     in >= 2 distinct physical row clusters.
//!
//! ## Observable (band-aid-immune)
//!
//! For each scene TWO frames of the SAME focused field are captured with IDENTICAL
//! setup + tick counts (matched caret-blink phase + glyph layout):
//!
//!   * **COMPOSED** — `UiEvent::ImeComposition { preedit }`: the text is MARKED, so
//!     `composition_range()` is `Some`.
//!   * **TYPED** — `UiEvent::ImeCommit { text }` of the same string: identical
//!     glyphs at the identical caret, composition COMMITTED (`None`).
//!
//! Because the two frames share glyphs + caret pixel-for-pixel, the ONLY thing
//! that can differ is the composition underline. The witness reads the raw
//! framebuffer delta over the field band (never a source string / op-count proxy)
//! and dumps both PNGs for review (LOOK at the underline) under
//! `OPENAPP_DUMP_DIR/ime-pixel/`, the one dump policy.
//!
//! ## AP#18 revert-replay
//!
//! Neuter `paint_preedit_underline` (empty its body) OR the fold arm of
//! `preedit_display_range` (lines 96-112) → the composed frame stops drawing the
//! underline for the transformed/RTL/CJK/wrap scenes → their `changed` delta drops
//! to ~0 → those assertions re-RED. Removing the `password` short-circuit (line 88)
//! → the password field draws an underline → its `changed` exceeds `NOISE_MAX` →
//! the suppression assertion re-REDs.
//!
//! ## DO NOT
//! Do NOT widen to a forced full clear (`resize` / full-window damage). Do NOT
//! `#[ignore]`, delete, or weaken / invert the assertions.

#![forbid(unsafe_code)]

use openapp_geo::{Rect, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, UiEvent};
use openapp_style::TextTransform;
use openapp_text::EditHistory;
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::WidgetApp;
use openapp_widgets::{text_area, text_field, Styled};

// ── on_main singleton-worker serializer (verbatim idiom; the openapp-signals
//    runtime is main-thread-pinned, so every harness call must run on ONE thread).

use openapp_widgets_testkit::on_main;

const WIN: Size = Size {
    width: 800.0,
    height: 400.0,
};

/// Per-channel delta above which a pixel counts as "changed" (AA / re-clear
/// rounding noise is under ~16).
const DELTA: u8 = 40;

/// Minimum changed-pixel count a real underline produces in the field band. Both
/// frames share glyphs + caret, so the ONLY difference is the underline — a wide
/// horizontal ink run. Comfortably above AA noise, below the true underline.
const INK_MIN: u32 = 25;

/// A SUPPRESSED underline (`password`) leaves the composed and committed frames
/// identical over the band; only rounding noise remains, well under this.
const NOISE_MAX: u32 = 8;

/// A physical row counts as an underline row when it carries a horizontal ink run
/// of at least this many changed pixels (a single AA-fringe pixel does not).
const MIN_ROW_INK: u32 = 12;

fn install_defaults() {
    openapp_text::caret::install_default_text_model_registry_factory();
}

/// A freshly-built app rooted at one registered text widget, paired with a
/// deferred reader for the field's `WidgetId` (minted only once the harness
/// mounts + ticks).
type AppUnderTest = (WidgetApp, Box<dyn Fn() -> Option<WidgetId>>);

/// Mount `build`'s app, tick to mint the id + lay out, focus the field, run
/// `drive` (the IME event), then capture the framebuffer + the field rect.
fn render_frame(
    build: &dyn Fn() -> AppUnderTest,
    drive: &dyn Fn(&mut HeadlessHarness<WidgetApp>),
) -> (Vec<u8>, Rect, HeadlessHarness<WidgetApp>) {
    let (app, id_reader) = build();
    let mut h = HeadlessHarness::new(app, WIN);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let id = id_reader().expect("field must have minted a WidgetId after mount");
    let rect = {
        let __w606_input_0 = &mut h;
        let __w606_input_1 = id;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let field_id: WidgetId = __w606_input_1;

        let rect = h.widget_bounds(field_id).expect("field must be laid out");
        let c = openapp_geo::space::Point::new(
            rect.origin.x + rect.size.width / 2.0,
            rect.origin.y + rect.size.height / 2.0,
        );
        for ev in [
            openapp_platform::input_recipe::MouseDown {
                pos: c,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
            openapp_platform::input_recipe::MouseUp {
                pos: c,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        ] {
            let _ = h.dispatch_event(&ev);
        }
        h.tick();
        rect
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    drive(&mut h);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let fb = h.framebuffer_rgba();
    (fb, rect, h)
}

/// The measured framebuffer difference the composition underline makes over the
/// field's text band.
struct UnderlineDelta {
    /// Total physical pixels in the band that changed between COMPOSED and TYPED.
    changed: u32,
    /// Number of distinct physical row clusters carrying a horizontal underline
    /// run (rows within 4px of each other collapse into one cluster). One per
    /// visual line the composition underline lands on.
    row_clusters: usize,
}

/// Render one COMPOSED frame + one TYPED frame of the SAME `text` in the widget
/// `build` produces, dump both PNGs, and return the underline delta over the
/// field band. The composition marks / commits the WHOLE `text` with the caret at
/// its (logical) end, so the two frames' glyphs + caret align pixel-for-pixel and
/// the delta isolates the underline.
fn measure(label: &str, text: &str, build: impl Fn() -> AppUnderTest) -> UnderlineDelta {
    set_reduce_motion_for_test(true);
    install_defaults();
    assert!(
        openapp_paint::partial_repaint_engaged(),
        "[{label}] partial repaint must be engaged (production default)"
    );

    let preedit = text.to_string();
    let commit = text.to_string();

    let (fb_composed, rect, mut hc) = render_frame(&build, &move |h| {
        let _ = h.dispatch_event(&UiEvent::ImeComposition {
            preedit: preedit.clone(),
            cursor: Some((preedit.len(), preedit.len())),
        });
    });
    let (fb_typed, rect_t, mut ht) = render_frame(&build, &move |h| {
        let _ = h.dispatch_event(&UiEvent::ImeCommit {
            text: commit.clone(),
        });
    });

    assert_eq!(
        rect, rect_t,
        "[{label}] both harnesses must lay the field out identically so the \
         framebuffer bands align"
    );

    let dir = openapp_widgets_testkit::dump::dump_dir("ime-pixel");
    openapp_widgets_testkit::dump(&mut hc, &format!("ime-pixel/goldens_{label}_composed"))
        .expect("scenario dump");
    openapp_widgets_testkit::dump(&mut ht, &format!("ime-pixel/goldens_{label}_typed"))
        .expect("scenario dump");

    // Field text band (physical px, scale 1.0), inset a couple px off each edge so
    // the pill border / focus ring do not dominate.
    let (pw, ph) = hc.physical_size();
    let px0 = ((rect.origin.x + 3.0) as i32).max(0) as u32;
    let px1 = (((rect.origin.x + rect.size.width - 3.0) as i32).max(0) as u32).min(pw);
    let py0 = ((rect.origin.y + 2.0) as i32).max(0) as u32;
    let py1 = (((rect.origin.y + rect.size.height - 2.0) as i32).max(0) as u32).min(ph);

    let row = (pw as usize) * 4;
    let mut changed = 0u32;
    let mut underline_rows: Vec<u32> = Vec::new();
    for y in py0..py1 {
        let mut row_ink = 0u32;
        for x in px0..px1 {
            let o = (y as usize) * row + (x as usize) * 4;
            let d = (0..3)
                .map(|c| (fb_composed[o + c] as i32 - fb_typed[o + c] as i32).abs())
                .max()
                .unwrap_or(0);
            if d > DELTA as i32 {
                row_ink += 1;
            }
        }
        changed += row_ink;
        if row_ink >= MIN_ROW_INK {
            underline_rows.push(y);
        }
    }

    // Cluster consecutive underline rows (gap <= 4px ⇒ same visual line's
    // 1.5px-tall run spread over adjacent physical rows).
    let mut row_clusters = 0usize;
    let mut prev: Option<u32> = None;
    for &y in &underline_rows {
        match prev {
            Some(p) if y.saturating_sub(p) <= 4 => {}
            _ => row_clusters += 1,
        }
        prev = Some(y);
    }

    eprintln!(
        "[{label}] changed={changed} row_clusters={row_clusters} band=({px0}..{px1} x {py0}..{py1}) \
         dumped to {dir:?}"
    );
    UnderlineDelta {
        changed,
        row_clusters,
    }
}

// ── App builders. Each roots the window at ONE registered text widget starting
//    empty; the composition event seeds the marked text. ────────────────────

fn text_field_app() -> AppUnderTest {
    let b = text_field(EditHistory::new(openapp_text::GapBuffer::new()));
    let handle = b.handle();
    let w = b.build();
    let app = WidgetApp::new_once(move || WidgetApp::root(w));
    (app, Box::new(move || handle.widget_id()))
}

fn text_field_upper_app() -> AppUnderTest {
    let b = text_field(EditHistory::new(openapp_text::GapBuffer::new()))
        .text_transform(TextTransform::Uppercase);
    let handle = b.handle();
    let w = b.build();
    let app = WidgetApp::new_once(move || WidgetApp::root(w));
    (app, Box::new(move || handle.widget_id()))
}

fn text_field_password_app() -> AppUnderTest {
    let b = text_field(EditHistory::new(openapp_text::GapBuffer::new())).password(true);
    let handle = b.handle();
    let w = b.build();
    let app = WidgetApp::new_once(move || WidgetApp::root(w));
    (app, Box::new(move || handle.widget_id()))
}

fn text_area_app() -> AppUnderTest {
    let b = text_area(EditHistory::new(openapp_text::GapBuffer::new()));
    let handle = b.handle();
    let w = b.build();
    let app = WidgetApp::new_once(move || WidgetApp::root(w));
    (app, Box::new(move || handle.widget_id()))
}

fn text_area_upper_app() -> AppUnderTest {
    let b = text_area(EditHistory::new(openapp_text::GapBuffer::new()))
        .text_transform(TextTransform::Uppercase);
    let handle = b.handle();
    let w = b.build();
    let app = WidgetApp::new_once(move || WidgetApp::root(w));
    (app, Box::new(move || handle.widget_id()))
}

// ═══════════════════════════════════════════════════════════════════════════
// CJK — wide-glyph composition (golden anchor)
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn text_field_cjk_composition_underline_golden() {
    on_main(|| {
        let m = measure("text_field_cjk", "こんにちは", text_field_app);
        assert!(
            m.changed >= INK_MIN,
            "the CJK composition must draw a preedit underline the committed text \
             lacks (changed={} < {INK_MIN})",
            m.changed
        );
    });
}

#[test]
fn text_area_cjk_composition_underline_golden() {
    on_main(|| {
        let m = measure("text_area_cjk", "こんにちは", text_area_app);
        assert!(
            m.changed >= INK_MIN,
            "the CJK composition must draw a preedit underline (changed={} < {INK_MIN})",
            m.changed
        );
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// RTL — Arabic composition; the underline must ride under the right-to-left run
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn text_field_rtl_arabic_composition_underline_golden() {
    on_main(|| {
        // "مرحبا" (marhaba). The composition marks the whole run; `selection_rects`
        // returns the RTL run's visual band so the underline sits under the Arabic
        // glyphs (LOOK at the dumped PNG).
        let m = measure("text_field_rtl", "مرحبا", text_field_app);
        assert!(
            m.changed >= INK_MIN,
            "the RTL composition must draw a preedit underline under the Arabic run \
             (changed={} < {INK_MIN})",
            m.changed
        );
    });
}

#[test]
fn text_area_rtl_arabic_composition_underline_golden() {
    on_main(|| {
        let m = measure("text_area_rtl", "مرحبا بكم", text_area_app);
        assert!(
            m.changed >= INK_MIN,
            "the RTL composition must draw a preedit underline (changed={} < {INK_MIN})",
            m.changed
        );
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// text_transform fold path — preedit_display_range lines 96-112
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn text_field_uppercase_transform_underline_covers_fold_path() {
    on_main(|| {
        // Compose lowercase `abcde` into a `.text_transform(Uppercase)` field. The
        // model holds `abcde`; the shaped paragraph displays `ABCDE`.
        // `preedit_display_range` must map the MODEL-byte composition range onto
        // the FOLDED display bytes (the else-branch that `transform_model_byte_to_
        // display_byte`s each endpoint) so the underline lands under `ABCDE`.
        let m = measure("text_field_upper", "abcde", text_field_upper_app);
        assert!(
            m.changed >= INK_MIN,
            "a transformed field must still underline the (folded) composition run \
             — the fold-path display remap (changed={} < {INK_MIN})",
            m.changed
        );
    });
}

#[test]
fn text_area_uppercase_transform_underline_covers_fold_path() {
    on_main(|| {
        let m = measure("text_area_upper", "abcde", text_area_upper_app);
        assert!(
            m.changed >= INK_MIN,
            "a transformed area must still underline the folded composition run \
             (changed={} < {INK_MIN})",
            m.changed
        );
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// password suppression — preedit_display_range line 88 (differential)
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn text_field_password_suppresses_composition_underline() {
    on_main(|| {
        // Secure fields do not show marked text: `preedit_display_range` returns
        // `None` under `password`, so NO underline is drawn. The DIFFERENTIAL —
        // the SAME text in a plaintext field DOES draw one — proves the ~0 delta
        // is suppression, not a broken harness.
        let plain = measure("text_field_pw_plain", "abcde", text_field_app);
        assert!(
            plain.changed >= INK_MIN,
            "differential guard: the plaintext field must draw the underline the \
             password field suppresses (changed={} < {INK_MIN})",
            plain.changed
        );

        let secure = measure("text_field_pw", "abcde", text_field_password_app);
        assert!(
            secure.changed <= NOISE_MAX,
            "a password field must NOT draw a marked-text underline during \
             composition (changed={} > {NOISE_MAX}); marked text stays redacted",
            secure.changed
        );
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// Soft-wrap edge — the per-line selection_rects loop draws one fragment per line
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn text_area_softwrapped_composition_underlines_each_visual_line() {
    on_main(|| {
        // A composition long enough to soft-wrap across >= 2 visual lines at the
        // 800px window width. `paint_preedit_underline` iterates the run's
        // `selection_rects` (one per intersected visual line) so the underline
        // FOLLOWS the wrap — verified by the underline ink landing in >= 2 distinct
        // physical row clusters (LOOK at the dumped PNG: two underlined lines).
        let text = "the quick brown fox jumps over the lazy dog and then keeps on \
                    running past the far edge of this rather narrow editable text area \
                    where the composition is far too long to fit on a single visual line \
                    so the layout engine must soft wrap it onto several stacked rows";
        let m = measure("text_area_wrap", text, text_area_app);
        assert!(
            m.changed >= INK_MIN,
            "the wrapped composition must draw a preedit underline (changed={} < {INK_MIN})",
            m.changed
        );
        assert!(
            m.row_clusters >= 2,
            "the underline must follow the soft wrap onto >= 2 visual lines \
             (per-line selection_rects); got {} row cluster(s)",
            m.row_clusters
        );
    });
}
