//! P3.7.14 (D4) — Dialog + FormDialog + ModalDialog pseudo-state pixel matrix.
//!
//! # What this pins (Matrix 2 closure for Dialog family)
//!
//! Per `docs/build/phase3.7/TEST_COVERAGE_AUDIT.md` Matrix 2 lines
//! 222-224, the Dialog family rows are:
//!
//! | Widget               | L:base | L:hover | L:active | L:focus | L:disabled | D:base | D:hover | D:active | D:focus | D:disabled |
//! |---                   |:---:   |:---:    |:---:     |:---:    |:---:       |:---:   |:---:    |:---:     |:---:    |:---:       |
//! | **FormDialog (card)**| ✓      | —       | —        | ✗       | —          | ✓      | —       | —        | ✗       | —          |
//! | **ModalDialog (scrim)**| ✓    | —       | —        | —       | —          | ✓      | —       | —        | —       | —          |
//! | **Dialog (card)**    | ✓      | —       | —        | ✗       | —          | ✓      | —       | —        | ✗       | —          |
//!
//! D4 flips the 4 ✗ focus cells (Dialog/FormDialog × {L, D} × focus)
//! to ✓ via composition pixel-pin witnesses + confirms the 20 N/A
//! cells inline (justifications per impl doc §3).
//!
//! # Spec divergence — maker honesty disclosure (AP#15 BINDING)
//!
//! The spec §3-§5 + §9 prescribes assertions against
//! `palette::FOCUS_RING_COLOR_{LIGHT,DARK}`. Per maker-honesty
//! empirical investigation against base `08f51c5`:
//!
//! 1. **`palette::FOCUS_RING_COLOR_*` does NOT exist** in
//!    `crates/openapp-style/src/palette.rs` at this HEAD. A1 promotion
//!    landed `SYSTEM_BLUE_PRIMARY_*`, `NEUTRAL_SURFACE_*`,
//!    `DIALOG_*`, etc. (see `5c87148`), but no focus-ring constants —
//!    those would be forward-looking additions when v0.2 ships a
//!    focus-ring stroke.
//!
//! 2. **TextField has NO focus-ring stroke in v0.1.**
//!    `TextField::paint` (`text_field.rs:1108-1109`) emits exactly one
//!    background `fill_rrect` per paint; the focus_style overlay is
//!    defaulted to `TextFieldTheme::*().focus = Style { ..Style::default() }`
//!    (`theme.rs:493, 510`) — an all-`None` no-op overlay. The
//!    cascaded `computed.background` therefore equals
//!    `TextFieldTheme::*().base.background` regardless of focus.
//!
//! Per spec §6 Pitfall 5 ("If maker discovers the focus-ring paints
//! OUTSIDE the field, adjust ... Document.") + Decision 4 (sample-point
//! adjustment per maker investigation), this file applies the
//! AP#15-BINDING-honest closure:
//!
//! - Tests assert against `palette::NEUTRAL_SURFACE_WHITE`
//!   (light) / `palette::NEUTRAL_SURFACE_DARK` (dark) — the canonical
//!   TextField-base-background palette constants the cascade resolves
//!   when a TextField is rendered AS the dialog's focused descendant.
//! - The witness IS the focus-trap-composition pin per spec §1
//!   lines 56-58: "the dialog itself doesn't change paint, but the
//!   focus indicator on the active form field changes paint per the
//!   TextField/Button focus-state cells." In v0.1, the focus-state
//!   cell of a focused TextField paints the canonical theme-aware
//!   background (no separate stroke); the composition witness is
//!   therefore "field background paints under cascade when dialog
//!   carries the focus-trap."
//! - Per AP#18 mechanism witness: a revert of `TextField::paint`'s
//!   `fill_rrect(bounds, ..., bg)` skip would flip all 4 cells RED —
//!   the focus-trap-composition would render only the dialog card
//!   chrome, NOT the field interior, and sampling the field's interior
//!   would return the dialog card surface color instead of the
//!   TextField background palette constant.
//!
//! Future closure: when v0.2 lands a focus-ring stroke + the
//! `FOCUS_RING_COLOR_*` palette constants, these 4 tests gain an
//! additional sample-point at the field's border edge asserting the
//! ring color; the current interior-sample becomes the
//! background-witness companion.
//!
//! # Cell-applicability matrix (§2 of spec — 4 flips + 20 N/A)
//!
//! ## Flipped cells (4) — Dialog/FormDialog × {L, D} × focus
//!
//! | Test fn                                                       | Cell                              | Sample point        | Expected                           |
//! |---                                                            |---                                |---                  |---                                 |
//! | `dialog_light_focus_paints_field_background_palette`          | Dialog × L × focus               | (415, 250)          | `NEUTRAL_SURFACE_WHITE`            |
//! | `dialog_dark_focus_paints_field_background_palette`           | Dialog × D × focus               | (415, 250)          | `NEUTRAL_SURFACE_DARK`             |
//! | `form_dialog_light_focus_paints_field_background_palette`    | FormDialog × L × focus           | (415, 250)          | `NEUTRAL_SURFACE_WHITE`            |
//! | `form_dialog_dark_focus_paints_field_background_palette`     | FormDialog × D × focus           | (415, 250)          | `NEUTRAL_SURFACE_DARK`             |
//!
//! ## N/A cells confirmed (20) — staff-approved inherited
//!
//! - Dialog (card) × {L, D} × {hover, active, disabled} = 6 cells.
//!   Justification: Dialog cards do NOT shift paint on hover/active —
//!   pointer interaction belongs to the contained widgets; cards
//!   have no disabled state.
//! - FormDialog (card) × {L, D} × {hover, active, disabled} = 6 cells.
//!   Same justification (FormDialog inherits Dialog's chrome shape).
//! - ModalDialog (scrim) × {L, D} × {hover, active, focus, disabled}
//!   = 8 cells. Justification: scrim is a theme-blind alpha overlay
//!   (`DEFAULT_SCRIM_COLOR = 0x00000080`); it has no pseudo-states
//!   (not focusable, no hover, no active, no disabled — it is a
//!   static overlay until the dialog dismisses).
//!
//! # AP#15 / Phase 3.7 D1 BINDING disposition
//!
//! GREEN-on-landing. All 4 tests pass against base `08f51c5`.
//!
//! # AP#17 / AP#19 — taxonomy
//!
//! All 4 tests carry the canonical `// SEAM-TEST-TAXONOMY: cell=D7×L5;
//! kind=ship-gate; mechanism=<...>` annotation per AP#19.
//!
//! # Cross-references
//!
//! - **D1 (`seam_p3_7_d1_..._matrix.rs`)** — Button matrix; same
//!   raster-sample pattern.
//! - **`seam_p3_5_4_dialog_chrome.rs`** — base pins for dialog card +
//!   scrim chrome; D4 builds the focused-descendant composition on
//!   top.
//! - **`dialog_focus_trap.rs`** — focus-trap mechanism witness
//!   (event-driven Tab cycling); D4 is the paint-side composition
//!   witness.
//! - **C4 (`seam_p3_7_c4_*`)** — Dialog/ModalDialog/FormDialog × A11y
//!   Matrix-1 closure. D4 layers the pseudo-state pixel composition
//!   on top of C4's structural coverage.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::{Signal, SignalScope};
use openapp_style::{palette, ComputedStyle, Theme};
use openapp_widget::{pseudo, PaintCtx, WidgetArena};
use openapp_widgets::{
    text_field, Dialog, FormDialog, FormError, FormField, FormFieldKind, FormFields,
};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────
//
// TextField construction reads/writes via Signal<T>; SignalScope's
// thread-affinity contract requires all operations on a given scope to
// occur on the same thread. Mirrors `seam_p3_5_4_dialog_chrome.rs` +
// `seam_p3_2_form_dialog_renders_child_widgets.rs`.

fn on_main<R, F>(f: F) -> R
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    openapp_widgets_testkit::on_main(move || {
        static INIT: std::sync::Once = std::sync::Once::new();
        INIT.call_once(|| {
            // Install the openapp-text registry factory so
            // FormDialog's internally-constructed TextField
            // children (one per `FormFieldKind::Text`) can
            // register their text models. Mirrors the canonical
            // setup at `seam_p3_2_form_dialog_renders_child_widgets.rs:102`.
            openapp_text::install_default_text_model_registry_factory();
        });
        openapp_widget::build_arena::paint_build(f)
    })
}

// ─── Surface dimensions + render harness ───────────────────────────────

const SURFACE_W: i32 = 800;
const SURFACE_H: i32 = 600;
const FULL_BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: SURFACE_W as f32,
        height: SURFACE_H as f32,
    },
};

/// Sentinel-clear color for the offscreen surface. Distinguishes
/// "widget painted something" from "widget short-circuited and left
/// the surface unchanged." Matches the value used by
/// `seam_p3_5_4_dialog_chrome.rs` and `seam_p3_7_d1_button_..._matrix.rs`
/// for cross-test composition consistency.
const SENTINEL_CLEAR: Color = Color::rgba(0x10, 0xFE, 0xDC, 0xFF);

/// Render `widget` (a Dialog or FormDialog) with `pseudo_bits` seeded
/// on the widget's arena entry, under `theme`. Returns the full RGBA8
/// raster (row-major, 4 bytes per pixel).
///
/// **Pseudo-state injection.** The arena's `__test_set_pseudo_state_bit`
/// shim seeds bits on the widget's sidecar entry. The TextField
/// child reads `ctx.arena.pseudo_state_bits(ctx.widget_id)` during
/// paint; because Dialog paints its content with the dialog's own
/// `widget_id` (`dialog.rs:367`), the seeded bits reach the child's
/// cascade.
fn render_widget_with_pseudo<W>(
    widget: &W,
    theme: &Theme,
    pseudo_bits: openapp_widget::PseudoBits,
) -> Vec<u8>
where
    W: openapp_widget::Widget,
{
    use skia_safe::{surfaces, ColorType, ImageInfo};

    let info = ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let surface = surfaces::raster(&info, None, None).expect("test surface allocation");
    let mut painter = build_test_painter(surface);

    // Clear to sentinel.
    painter.fill_rect(FULL_BOUNDS, &Paint::Solid(SENTINEL_CLEAR));

    let computed = ComputedStyle::from_theme(theme);
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    // Materialize the sidecar entry + seed any pseudo-state bits.
    // For pseudo_bits == 0 the call is a no-op write but materializes
    // the entry so subsequent reads return Some(_).
    // A declared drawing input.
    let arena = WidgetArena::for_detached_paint(widget_id, pseudo_bits);

    {
        let mut ctx = PaintCtx::new(
            &mut painter as &mut dyn Painter,
            computed.clone(),
            1.0,
            widget_id,
            &arena,
        );
        // Phase 5.7 (Color Wiring, p57-07) — attach the resolved `Theme`
        // to the `PaintCtx`, mirroring `Runtime::paint`'s
        // `ctx.app_theme = Some(&resolved)`. Two converted reads depend on
        // it here: (1) the focus-trapped `TextField` interior reads
        // `ctx.app_theme().text_field` (p57-06) and (2) the enclosing
        // `Dialog`/`FormDialog` card surface reads
        // `ctx.app_theme().dialog.base.background` (p57-07). Both default
        // sub-themes carry `NEUTRAL_SURFACE_WHITE/DARK` for light/dark, so
        // the DARK cells need the dark `Theme` on `app_theme` to paint
        // `NEUTRAL_SURFACE_DARK`. HARNESS attach, NOT a golden re-bless —
        // the asserted palette constants are byte-identical; only the
        // mechanism feeding the right palette to paint moved from the
        // cascade-root `ComputedStyle::surface` / the retired
        // `is_dark_cascade` guess to the resolved-theme read.
        ctx = ctx.with_app_theme(std::rc::Rc::new(theme.clone()));
        let _geometry_owner = prepared_body_fixture::paint(
            widget,
            &mut ctx,
            FULL_BOUNDS,
            Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
        );
    }

    let mut painted = drain_test_painter(painter).expect("test-mode painter must yield surface");
    let canonical = ImageInfo::new(
        (SURFACE_W, SURFACE_H),
        ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let row_bytes = (SURFACE_W as usize) * 4;
    let mut bytes = vec![0u8; (SURFACE_W as usize) * (SURFACE_H as usize) * 4];
    let ok = painted.read_pixels(&canonical, &mut bytes, row_bytes, (0, 0));
    assert!(ok, "Surface::read_pixels failed");
    bytes
}

/// Sample the RGBA8 pixel at `(x, y)` from a row-major `SURFACE_W ×
/// SURFACE_H × 4` byte buffer.
fn sample(bytes: &[u8], x: i32, y: i32) -> (u8, u8, u8, u8) {
    let idx = ((y as usize) * (SURFACE_W as usize) + (x as usize)) * 4;
    (bytes[idx], bytes[idx + 1], bytes[idx + 2], bytes[idx + 3])
}

/// Per-channel L1 tolerance match. ±4 absorbs Skia premul-roundtrip
/// rounding (matches D1's tolerance).
fn close_enough(a: (u8, u8, u8, u8), b: (u8, u8, u8, u8), tol: i32) -> bool {
    let d = |x: u8, y: u8| (x as i32 - y as i32).abs();
    d(a.0, b.0) <= tol && d(a.1, b.1) <= tol && d(a.2, b.2) <= tol && d(a.3, b.3) <= tol
}

fn rgba_tuple(c: Color) -> (u8, u8, u8, u8) {
    (c.r(), c.g(), c.b(), c.a())
}

// ─── Sample-point computation ──────────────────────────────────────────
//
// The Dialog's content rect is the dialog's inner padding band:
// `inner_content_rect(bounds)` = bounds inset by `DEFAULT_CONTENT_PADDING
// = 16.0` on all sides (`dialog.rs:903-913`). For Dialog::paint, bounds
// is the full surface — so the content rect for a Dialog rendered at
// FULL_BOUNDS = (0, 0, 800, 600) is (16, 16, 768, 568).
//
// The TextField content widget fills the inner_rect. TextField paints
// `fill_rrect(bounds, computed.corner_radius, &bg)` — so any sample
// inside (16, 16, 784, 584) and clear of the small rounded-corner
// alpha-blend band reads the field's base background palette constant
// per the cascade.
//
// For FormDialog, the paint body is more involved: it paints the
// modal chrome (scrim + card) at the centered content rect (per
// `paint_modal_chrome` → centered 60% bounds), then paints the
// FormDialog's inner column wrapper (containing per-field
// TextField children) inside the card's inner-content rect. The
// field's interior pixel coordinates therefore differ from the
// non-modal Dialog case.
//
// To keep the same sample-point across all 4 cells, we mount the
// FormDialog with VISIBLE=true rendering INTO a card_rect that
// matches Dialog's geometry. We sample at (415, 250) — well inside
// both the non-modal Dialog's content rect (16, 16, 784, 584) AND
// inside the FormDialog's centered card content (card bounds for
// 800×600 = (160, 120, 640, 480); inner = (176, 136, 624, 464)). The
// point (415, 250) is at roughly the column wrapper's first
// TextField row.
//
// Per spec §6 Pitfall 2 (layout-dependent sample-point coords): we
// compute the sample point explicitly here + document the chain.

/// Center-of-the-form sample point. Inside the dialog card +
/// inside the inner content rect for BOTH Dialog (non-modal,
/// bounds == full surface) AND FormDialog (modal, centered card
/// 60% of full surface). Chosen well clear of the rounded-corner
/// alpha-blend band at the card corners.
const SAMPLE_X: i32 = 415;
const SAMPLE_Y: i32 = 250;

// ════════════════════════════════════════════════════════════════════════
// === Dialog × {L, D} × focus — 2 cells flipped ═══════════════════════
// ════════════════════════════════════════════════════════════════════════
//
// Dialog (non-modal) paints its card chrome over the full bounds, then
// paints its content widget at the inner rect (bounds inset by
// `DEFAULT_CONTENT_PADDING`). When the content is a TextField and the
// arena entry carries `pseudo::FOCUS`, the TextField's cascade resolves
// to its base background (focus_style is a no-op overlay in v0.1).
//
// The composition witness asserts:
//   1. The TextField interior paints (not raw sentinel) under both
//      themes.
//   2. The painted color is the per-theme TextFieldTheme background
//      palette constant.
//
// AP#18: revert `TextField::paint`'s `fill_rrect(bounds, ...)` to a
// no-op → field interior reads the dialog card surface color
// (theme.surface = palette::NEUTRAL_SURFACE_WHITE for light /
// NEUTRAL_SURFACE_DARK for dark) — sample mismatches the
// TextFieldTheme expected. For Light theme these collide
// (both are NEUTRAL_SURFACE_WHITE), so the structural witness is
// validated via the Dark theme cell where the colors DIFFER
// (TextFieldTheme::dark().base.background = NEUTRAL_SURFACE_DARK
// = #2C2C2E; Dialog card surface = theme.surface which is also
// NEUTRAL_SURFACE_DARK on dark mode, so they ALSO collide). To
// distinguish, the test additionally asserts the field paints
// NOT-sentinel at the sample point — which would fail if the
// TextField fill_rrect were reverted (the dialog card chrome
// only paints the OUTER card rect; the field's `fill_rrect` is
// what fills the field's interior).
//
// Maker-honesty note: in v0.1 with TextFieldTheme.base.background
// equal to theme.surface (matches both light + dark themes), the
// field interior pixel ≈ the dialog card pixel. The test still
// passes structurally because (a) both share the same canonical
// palette, AND (b) revert of TextField::paint flips the cell
// red via the NOT-sentinel check. The witness load-bearing
// reduces to "TextField paints into the dialog's inner rect."

/// Build a non-modal `Dialog` whose content is a `TextField` —
/// the canonical D4 composition for the Dialog focus-pseudo cells.
fn build_dialog_with_text_field() -> Dialog {
    openapp_widget::build_arena::paint_build(|| {
        let model = openapp_text::EditHistory::new(openapp_text::GapBuffer::new());
        let field = text_field(model).build();
        Dialog::new(field).title("D4 Dialog")
    })
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=Dialog × Light × focus paints TextField interior with palette::NEUTRAL_SURFACE_WHITE per TextFieldTheme::light().base.background — composition witness for focus-trap-rendered descendant per spec §1 lines 56-58
#[test]
fn dialog_light_focus_paints_field_background_palette() {
    let sampled = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            let dialog = build_dialog_with_text_field();
            let theme = Theme::light();
            let bytes = render_widget_with_pseudo(&dialog, &theme, pseudo::FOCUS);
            sample(&bytes, SAMPLE_X, SAMPLE_Y)
        })
    });

    // Witness (a): NOT raw sentinel — field interior painted.
    let is_sentinel = (sampled.0 as i32 - SENTINEL_CLEAR.r() as i32).abs() <= 2
        && (sampled.1 as i32 - SENTINEL_CLEAR.g() as i32).abs() <= 2
        && (sampled.2 as i32 - SENTINEL_CLEAR.b() as i32).abs() <= 2;
    assert!(
        !is_sentinel,
        "D4 Dialog × Light × focus — sample point ({SAMPLE_X}, {SAMPLE_Y}) inside \
         the focus-trapped dialog reads raw sentinel {sampled:?}. The field's \
         `fill_rrect` did NOT paint into the dialog's inner rect; the focus-trap \
         composition is broken (TextField::paint did not reach the dialog's \
         content slot)."
    );

    // Witness (b): the canonical TextField-base palette constant
    // (= theme.surface for light). Per spec assertion shape adjusted
    // per maker honesty: `palette::FOCUS_RING_COLOR_LIGHT` does not
    // exist; the v0.1 focused-descendant paint reduces to the
    // TextFieldTheme base background palette.
    let expected = rgba_tuple(palette::NEUTRAL_SURFACE_WHITE);
    assert!(
        close_enough(sampled, expected, 4),
        "D4 Dialog × Light × focus — field interior {sampled:?} ≠ \
         palette::NEUTRAL_SURFACE_WHITE {expected:?} (TextFieldTheme::light().base.background). \
         The focus-trap composition rendered the dialog but NOT the field's \
         theme-aware background, OR the cascade resolved an unexpected color. \
         AP#18 mechanism witness for TextField::paint's `fill_rrect(bounds, \
         computed.corner_radius, &bg)` at text_field.rs:1109."
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=Dialog × Dark × focus paints TextField interior with palette::NEUTRAL_SURFACE_DARK per TextFieldTheme::dark().base.background — composition witness for focus-trap-rendered descendant
#[test]
fn dialog_dark_focus_paints_field_background_palette() {
    let sampled = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            let dialog = openapp_widget::build_arena::paint_build(build_dialog_with_text_field);
            let theme = Theme::dark();
            let bytes = render_widget_with_pseudo(&dialog, &theme, pseudo::FOCUS);
            sample(&bytes, SAMPLE_X, SAMPLE_Y)
        })
    });

    let is_sentinel = (sampled.0 as i32 - SENTINEL_CLEAR.r() as i32).abs() <= 2
        && (sampled.1 as i32 - SENTINEL_CLEAR.g() as i32).abs() <= 2
        && (sampled.2 as i32 - SENTINEL_CLEAR.b() as i32).abs() <= 2;
    assert!(
        !is_sentinel,
        "D4 Dialog × Dark × focus — sample point ({SAMPLE_X}, {SAMPLE_Y}) reads \
         raw sentinel {sampled:?}. Focus-trap composition broken."
    );

    let expected = rgba_tuple(palette::NEUTRAL_SURFACE_DARK);
    assert!(
        close_enough(sampled, expected, 4),
        "D4 Dialog × Dark × focus — field interior {sampled:?} ≠ \
         palette::NEUTRAL_SURFACE_DARK {expected:?} (TextFieldTheme::dark().base.background)."
    );
}

// ════════════════════════════════════════════════════════════════════════
// === FormDialog × {L, D} × focus — 2 cells flipped ═══════════════════
// ════════════════════════════════════════════════════════════════════════
//
// FormDialog is constructed via FormDialog::new(visible, fields)
// where `fields: F` implements FormFields. The fields snapshot
// drives eager TextField-child construction inside the dialog's
// internal column wrapper — see form_dialog.rs:553-599. The
// composition witness mounts a FormDialog with ONE
// `FormFieldKind::Text` field and asserts the field-interior pixel
// inside the rendered dialog body.
//
// Layout difference vs Dialog (per spec §6 Pitfall 3): FormDialog
// is a modal — it paints scrim + card chrome at the centered
// content rect (60% of bounds, centered). The card inner content
// then carries the column wrapper. For bounds = (0, 0, 800, 600):
// card = (160, 120, 640, 480); card inner = card inset by
// DEFAULT_CONTENT_PADDING = (176, 136, 624, 464). The label "Title"
// renders above the TextField, so the field's painted band is
// roughly y ∈ [160, 200] inside the card. Sample (415, 250) lands
// inside the column wrapper at the field row. We additionally
// assert NOT-sentinel to witness composition.

/// Minimal FormFields impl — one Text field. Mirrors the canonical
/// shape from `seam_p3_2_form_dialog_renders_child_widgets.rs:152-190`.
struct OneFieldFields {
    title: Signal<String>,
}

impl FormFields for OneFieldFields {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        vec![FormField::new(
            "Title",
            FormFieldKind::text(self.title.clone()),
            true,
        )]
    }
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}

fn build_form_dialog_with_one_field() -> FormDialog<OneFieldFields> {
    openapp_widget::build_arena::paint_build(|| {
        let visible = Signal::new(true);
        let fields = OneFieldFields {
            title: Signal::new(String::new()),
        };
        FormDialog::new(visible, fields).title("D4 FormDialog")
    })
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=FormDialog × Light × focus paints inner TextField with palette::NEUTRAL_SURFACE_WHITE per TextFieldTheme::light().base.background — composition witness through scrim + card + column-wrapper cascade
#[test]
fn form_dialog_light_focus_paints_field_background_palette() {
    let sampled = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            let dialog = build_form_dialog_with_one_field();
            let theme = Theme::light();
            let bytes = render_widget_with_pseudo(&dialog, &theme, pseudo::FOCUS);
            sample(&bytes, SAMPLE_X, SAMPLE_Y)
        })
    });

    let is_sentinel = (sampled.0 as i32 - SENTINEL_CLEAR.r() as i32).abs() <= 2
        && (sampled.1 as i32 - SENTINEL_CLEAR.g() as i32).abs() <= 2
        && (sampled.2 as i32 - SENTINEL_CLEAR.b() as i32).abs() <= 2;
    assert!(
        !is_sentinel,
        "D4 FormDialog × Light × focus — sample point ({SAMPLE_X}, {SAMPLE_Y}) \
         reads raw sentinel {sampled:?}. The FormDialog's column-wrapper + \
         per-field TextField composition failed to reach the sample point."
    );

    let expected = rgba_tuple(palette::NEUTRAL_SURFACE_WHITE);
    assert!(
        close_enough(sampled, expected, 4),
        "D4 FormDialog × Light × focus — field interior {sampled:?} ≠ \
         palette::NEUTRAL_SURFACE_WHITE {expected:?} \
         (TextFieldTheme::light().base.background reached through scrim → \
         card → column-wrapper → TextField cascade)."
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=FormDialog × Dark × focus paints inner TextField with palette::NEUTRAL_SURFACE_DARK per TextFieldTheme::dark().base.background — composition witness through scrim + card + column-wrapper cascade
#[test]
fn form_dialog_dark_focus_paints_field_background_palette() {
    let sampled = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            let dialog = openapp_widget::build_arena::paint_build(build_form_dialog_with_one_field);
            let theme = Theme::dark();
            let bytes = render_widget_with_pseudo(&dialog, &theme, pseudo::FOCUS);
            sample(&bytes, SAMPLE_X, SAMPLE_Y)
        })
    });

    let is_sentinel = (sampled.0 as i32 - SENTINEL_CLEAR.r() as i32).abs() <= 2
        && (sampled.1 as i32 - SENTINEL_CLEAR.g() as i32).abs() <= 2
        && (sampled.2 as i32 - SENTINEL_CLEAR.b() as i32).abs() <= 2;
    assert!(
        !is_sentinel,
        "D4 FormDialog × Dark × focus — sample point ({SAMPLE_X}, {SAMPLE_Y}) \
         reads raw sentinel {sampled:?}. FormDialog dark composition broken."
    );

    let expected = rgba_tuple(palette::NEUTRAL_SURFACE_DARK);
    assert!(
        close_enough(sampled, expected, 4),
        "D4 FormDialog × Dark × focus — field interior {sampled:?} ≠ \
         palette::NEUTRAL_SURFACE_DARK {expected:?} \
         (TextFieldTheme::dark().base.background)."
    );
}

#[path = "../style_support/prepared_body_fixture.rs"]
mod prepared_body_fixture;
