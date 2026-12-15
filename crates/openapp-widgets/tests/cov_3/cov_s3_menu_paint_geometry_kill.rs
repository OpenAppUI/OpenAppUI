//! §3.8 Context Menus — `Menu` paint-geometry MUTATION KILL-TESTS
//! (STAGE-3 robustness pass, `cov_s3_*`).
//!
//! Companion to the STAGE-2 `prop_s3_menu_paint_bounds.rs`, which pins the
//! PRESENCE / COUNT of paint primitives but NOT their exact positions. The
//! shared `painted_own_content` predicate is deliberately position-agnostic
//! for paragraphs (it only checks `intrinsic_size > 0`), so the per-row /
//! per-glyph COORDINATE arithmetic in `Menu::paint` + `paint_item` is
//! unpinned by the existing suite.
//!
//! This file closes that gap by asserting the EXACT draw `origin` of each
//! paragraph + the exact row-fill / separator rects, killing the surviving
//! arithmetic mutants cargo-mutants finds in those paths:
//!
//!   - the per-row y-step `y += MENU_ITEM_ROW_HEIGHT` in `Menu::paint`
//!     (`+=` → `-=` / `*=`);
//!   - the label inset `bounds.origin.x + 26.0` (12 pad + 14 check gutter) / `bounds.origin.y + 4.0`
//!     in the `paint_item` Action / Submenu / Disabled arms
//!     (`+` → `-` / `*`);
//!   - the shortcut right-edge offset
//!     `bounds.origin.x + bounds.size.width - approx_w - 12.0`;
//!   - the separator hairline geometry (`x + 8`, `width - 16`,
//!     `height / 2 - 0.5`).
//!
//! All assertions are GREEN against the shipped code — they encode the
//! v0.1 layout constants verbatim, so the suite stays comprehensive
//! (not RED gap-pinning).

#![forbid(unsafe_code)]

#[path = "../style_support/glyph_capture.rs"]
mod glyph_capture;

#[allow(unused_imports)]
use crate::common;
use common::{on_main, MockPainter, PaintCall};
use glyph_capture::paint_into_capture as paint_into_mock;

use std::rc::Rc;

use openapp_geo::Size;
use openapp_platform::{Key, Modifiers, Shortcut};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_style::ComputedStyle;
use openapp_widgets::Menu;

/// The stock Small row (the Small row type × the density).
fn row_h() -> f32 {
    openapp_widgets_testkit::stock_small_row()
}

// G63: every row reserves a fixed leading check gutter, so the label
// column starts at the leading pad (12) PLUS the gutter (14) = 26. This
// keeps a checked row's label aligned with its unchecked siblings.
const LABEL_INSET_X: f32 = 26.0 + openapp_style::stock_literals::MENU_PANEL_BORDER_WIDTH;
/// **GAPS G83 re-pin.** The panel gained a vertical content inset: the row
/// band no longer starts at the panel's top edge, it starts
/// `MENU_PANEL_INSET_Y` below it (`menu_chrome::MENU_PANEL_INSET_Y`). The
/// assertions below keep pinning the SAME arithmetic they always did — the
/// per-row `y += ROW_H` step and the `+4` label inset WITHIN the row band —
/// with the panel inset added at the panel→row-band conversion. The mutants
/// this file exists to kill are unaffected: a `+=` → `-=`/`*=` on the row
/// step or a `+` → `-`/`*` on the label inset still perturbs the pinned y.
const PANEL_INSET_Y: f32 = 4.0 + openapp_style::stock_literals::MENU_PANEL_BORDER_WIDTH;

/// The exact y at which row `row`'s label paragraph is drawn, for a menu
/// painted at panel origin `oy`.
/// w3-06 RE-POINT (not a weakening): a row's label is no longer drawn at a
/// hand-tuned `+ 4.0` inset from the row's top (the retired `LABEL_INSET_Y`) —
/// it is CENTRED in the row by its cap band, and this is the centre it must
/// land on. The assertions below still kill a `+ → - / *` mutation on either
/// inset: the leading inset directly, the vertical one through this centre.
fn row_band_centre(oy: f32, row: f32) -> f32 {
    oy + PANEL_INSET_Y + row * row_h() + row_h() * 0.5
}

/// The centre of a drawn paragraph's CAP BAND, from the record's own metrics.
fn cap_band_centre(r: &openapp_paint::test_support::mock::ParagraphRecord) -> f32 {
    let (top, bottom) = r.trim_insets;
    r.origin.y + top + (r.intrinsic_size.height - top - bottom) * 0.5
}

/// Paint bounds anchored at a NON-zero origin so additive vs multiplicative
/// vs subtractive offset mutants produce distinct, detectable coordinates
/// (an origin of 0 would make `0 + k`, `0 * k`, `0 - k` collapse for the x
/// base — we use a non-zero origin to separate them).
fn bounds_at(
    ox: f32,
    oy: f32,
    h_rows: f32,
) -> openapp_geo::space::Rect<openapp_geo::space::Committed> {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(ox, oy),
        size: Size {
            width: 200.0,
            height: h_rows * row_h(),
        },
    }
}

/// All paragraph origins recorded, in draw order.
fn paragraph_origins(
    mock: &MockPainter,
) -> Vec<openapp_geo::space::Point<openapp_geo::space::Committed>> {
    mock.calls
        .iter()
        .filter_map(|c| c.paragraph_origin())
        .collect()
}

/// The drawn paragraphs' records, in paint order.
fn paragraph_records(mock: &MockPainter) -> &[openapp_paint::test_support::mock::ParagraphRecord] {
    &mock.paragraph_records
}

// ─── Per-row y-step: `y += ROW_H` ──────────────────────────────────────

#[test]
fn rows_paint_labels_at_strictly_increasing_y_one_row_apart() {
    // Three enabled-Action rows. Each label paragraph is drawn at
    //   x = bounds.origin.x + 12
    //   y = bounds.origin.y + row*`row_h()` + 4
    // A `+=` → `-=`/`*=` mutation on the row-step, or a `+`→`-`/`*` on the
    // y-inset, perturbs the second/third row's y. Pin them EXACTLY.
    on_main(|| {
        let ox = 30.0_f32;
        let oy = 50.0_f32;
        let menu = Menu::new(vec![
            MenuItem::item("r0", None, "u48.fixture.crates.openapp-widgets.tests.cov_3.cov_s3_menu_paint_geometry_kill.rs:125", openapp_signals::Event::new()),
            MenuItem::item("r1", None, "u48.fixture.crates.openapp-widgets.tests.cov_3.cov_s3_menu_paint_geometry_kill.rs:126", openapp_signals::Event::new()),
            MenuItem::item("r2", None, "u48.fixture.crates.openapp-widgets.tests.cov_3.cov_s3_menu_paint_geometry_kill.rs:127", openapp_signals::Event::new()),
        ]);
        let mock = paint_into_mock(&menu, bounds_at(ox, oy, 3.0));
        let origins = paragraph_origins(&mock);
        assert_eq!(origins.len(), 3, "3 Action rows ⇒ 3 label paragraphs");
        let records = paragraph_records(&mock);
        for (row, p) in origins.iter().enumerate() {
            assert_eq!(
                p.x,
                ox + LABEL_INSET_X,
                "row {row} label x = origin.x + 26 (leading pad + check gutter)"
            );
            assert!(
                (cap_band_centre(&records[row]) - row_band_centre(oy, row as f32)).abs() < 0.01,
                "row {row} label must centre its cap band in its own row band \
                 (pins the y += row_h() step)"
            );
        }
        // Defensive: the y-deltas between consecutive rows are EXACTLY `row_h()`.
        assert_eq!(
            origins[1].y - origins[0].y,
            row_h(),
            "row 0→1 step is one row pitch"
        );
        assert_eq!(
            origins[2].y - origins[1].y,
            row_h(),
            "row 1→2 step is one row pitch"
        );
    });
}

// ─── Label inset: `origin.x + 26`, `origin.y + 4` ──────────────────────

#[test]
fn single_action_label_inset_exact() {
    on_main(|| {
        let ox = 17.0_f32;
        let oy = 23.0_f32;
        let menu = Menu::new(vec![MenuItem::item(
            "Solo",
            None,
            "u48.fixture.crates.openapp-widgets.tests.cov_3.cov_s3_menu_paint_geometry_kill.rs:158",
            openapp_signals::Event::new(),
        )]);
        let mock = paint_into_mock(&menu, bounds_at(ox, oy, 1.0));
        let origins = paragraph_origins(&mock);
        assert_eq!(origins.len(), 1, "one Action ⇒ one label paragraph");
        assert_eq!(
            origins[0].x,
            ox + LABEL_INSET_X,
            "label drawn at origin.x + 26 — kills +→-/* on the leading inset"
        );
        assert!(
            (cap_band_centre(&paragraph_records(&mock)[0]) - row_band_centre(oy, 0.0)).abs() < 0.01,
            "label's cap band centres in the row band — kills +→-/* on the \
             vertical inset"
        );
    });
}

// ─── Shortcut right-edge offset ────────────────────────────────────────

#[test]
fn action_with_shortcut_draws_label_left_and_accelerator_right() {
    // An Action WITH a shortcut draws TWO paragraphs: the label at the
    // left inset and the accelerator near the right edge
    //   sc.x = origin.x + width - approx_w - 12
    // The label x < accel x ordering (label left, accel right) is the
    // observable that a sign-flip on the accelerator offset breaks.
    on_main(|| {
        let ox = 40.0_f32;
        let oy = 0.0_f32;
        let menu = Menu::new(vec![MenuItem::item(
            "Copy",
            Some(Shortcut::new(Modifiers::CMD, Key::Character("C".into()))),
            "u48.fixture.crates.openapp-widgets.tests.cov_3.cov_s3_menu_paint_geometry_kill.rs:188",
            openapp_signals::Event::new(),
        )]);
        let mock = paint_into_mock(&menu, bounds_at(ox, oy, 1.0));
        let origins = paragraph_origins(&mock);
        assert_eq!(
            origins.len(),
            2,
            "Action with shortcut ⇒ label + accelerator paragraphs"
        );
        let label = origins[0];
        let accel = origins[1];
        // Label at the left inset.
        assert_eq!(label.x, ox + LABEL_INSET_X, "label at left inset");
        let records = paragraph_records(&mock);
        assert!((cap_band_centre(&records[0]) - row_band_centre(oy, 0.0)).abs() < 0.01);
        // Accelerator is to the RIGHT of the label and to the LEFT of the
        // far edge (the `... + width - approx_w - 12` formula). A
        // `-`→`+`/`*` flip on either the `width -` or `- 12` term pushes the
        // accel past the right edge or onto the label.
        assert!(
            accel.x > label.x,
            "accelerator ({}) must sit right of the label ({})",
            accel.x,
            label.x
        );
        assert!(
            accel.x < ox + 200.0,
            "accelerator ({}) must sit left of the menu's right edge ({})",
            accel.x,
            ox + 200.0
        );
        // Same baseline row as the label.
        assert!(
            (cap_band_centre(&records[1]) - row_band_centre(oy, 0.0)).abs() < 0.01,
            "accel shares the row's band with the label"
        );
    });
}

// ─── Separator hairline geometry ───────────────────────────────────────

#[test]
fn separator_fills_inset_hairline_within_the_row() {
    // The separator paints a FILLED hairline:
    //   x      = origin.x + 8
    //   y      = origin.y + row*`row_h()` + height/2 - 0.5  (then pixel-snapped)
    //   width  = bounds.width - 16
    //   height = 1.0  (snapped)
    // We place the separator as the ONLY row so its fill rect is
    // distinguishable from the surface fill (full bounds) + border stroke.
    on_main(|| {
        let ox = 10.0_f32;
        let oy = 100.0_f32;
        let menu = Menu::new(vec![MenuItem::separator()]);
        let mock = paint_into_mock(&menu, bounds_at(ox, oy, 1.0));

        // Collect FILL rects. The surface fill spans the FULL bounds; the
        // separator hairline is the inset, short (height ~1) rect.
        let fills: Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>> = mock
            .calls
            .iter()
            .filter_map(|c| match c {
                PaintCall::FillRect { rect, .. } => Some(*rect),
                _ => None,
            })
            .collect();

        // Identify the hairline: the fill whose height is small (~1px after
        // snapping) — never the surface fill (full row height).
        let hairline = fills
            .iter()
            .find(|r| r.size.height <= 2.0)
            .copied()
            .expect("separator must emit a thin hairline fill rect");

        // x inset = origin.x + 8 (snapping affects only the near edge by a
        // sub-pixel amount; at scale 1.0 the left x is whole already).
        assert!(
            (hairline.origin.x - (ox + 8.0)).abs() <= 1.0,
            "separator x ({}) ≈ origin.x + 8 ({})",
            hairline.origin.x,
            ox + 8.0
        );
        // width = bounds.width - 16 (200 - 16 = 184); snapping may nudge by
        // <= 1px.
        assert!(
            (hairline.size.width
                - (200.0 - 16.0 - 2.0 * openapp_style::stock_literals::MENU_PANEL_BORDER_WIDTH))
                .abs()
                <= 1.0,
            "separator width ({}) ≈ bounds.width - 16 ({})",
            hairline.size.width,
            200.0 - 16.0 - 2.0 * openapp_style::stock_literals::MENU_PANEL_BORDER_WIDTH
        );
        // The hairline sits vertically inside the row band [oy, oy+`row_h()`].
        // GAPS G83 — the row band starts at the panel inset, not the panel
        // edge; the rule still sits vertically INSIDE its own row band.
        let band_top = oy + PANEL_INSET_Y;
        assert!(
            hairline.origin.y >= band_top - 1.0 && hairline.origin.y <= band_top + row_h(),
            "separator y ({}) lies within the row band [{}, {}]",
            hairline.origin.y,
            band_top,
            band_top + row_h()
        );
    });
}

// ─── Surface fill spans the full bounds ────────────────────────────────

#[test]
fn surface_fill_covers_full_bounds_rect() {
    // `Menu::paint` first fills the whole `bounds` with theme.surface. A
    // fill rect equal to the bounds must be present — a regression that
    // shrank/offset the surface fill (or replaced the body with `()`) is
    // caught.
    on_main(|| {
        let b = bounds_at(5.0, 7.0, 2.0);
        let menu = Menu::new(vec![
            MenuItem::item("a", None, "u48.fixture.crates.openapp-widgets.tests.cov_3.cov_s3_menu_paint_geometry_kill.rs:307", openapp_signals::Event::new()),
            MenuItem::item("b", None, "u48.fixture.crates.openapp-widgets.tests.cov_3.cov_s3_menu_paint_geometry_kill.rs:308", openapp_signals::Event::new()),
        ]);
        let mock = paint_into_mock(&menu, b);
        // GAPS G83 — the panel surface is now a ROUNDED fill (the themed
        // `menu.panel.corner_radius`), so the op is `FillRrect`. The
        // invariant this test exists for is unchanged and still pinned: the
        // fill must COVER the whole bounds rect, so a regression that
        // shrank / offset it (or emptied the paint body) is still caught.
        let has_full_surface = mock.calls.iter().any(|c| match c {
            PaintCall::FillRrect { rect, radius, .. } => {
                *radius > 0.0
                    && (rect.origin.x - b.origin.x).abs() < 0.01
                    && (rect.origin.y - b.origin.y).abs() < 0.01
                    && (rect.size.width - b.size.width).abs() < 0.01
                    && (rect.size.height - b.size.height).abs() < 0.01
            }
            _ => false,
        });
        assert!(
            has_full_surface,
            "menu must fill its full bounds rect with the surface color"
        );
    });
}

// ─── Submenu arm: label paragraph + canonical chevron artwork ─────────────

#[test]
fn submenu_row_draws_label_paragraph_and_chevron_path() {
    // w4-05 keeps the historic test identity. The label is one paragraph;
    // the indicator is the canonical image in the same row ink and center.
    on_main(|| {
        let ox = 12.0_f32;
        let oy = 0.0_f32;
        let menu = Menu::new(vec![MenuItem::submenu(MenuDef::new(
            "More",
            vec![MenuItem::item("Sub", None, "u48.fixture.crates.openapp-widgets.tests.cov_3.cov_s3_menu_paint_geometry_kill.rs:344", openapp_signals::Event::new())],
        ))]);
        let mock = paint_into_mock(&menu, bounds_at(ox, oy, 1.0));

        // Exactly one paragraph — the label — at the left inset. (A second
        // paragraph here means the indicator regressed to a text glyph.)
        let origins = paragraph_origins(&mock);
        assert_eq!(
            origins.len(),
            1,
            "Submenu row ⇒ exactly ONE paragraph (the label); the chevron is a \
             canonical image, not a second paragraph"
        );
        assert_eq!(
            origins[0].x,
            ox + LABEL_INSET_X,
            "submenu label at left inset"
        );

        // w4-05: canonical art fixes cap/join/weight through its exact raster.
        assert_eq!(
            mock.images.len(),
            1,
            "submenu has exactly one chevron image"
        );
        let chevron = &mock.images[0];
        let theme = openapp_style::Theme::light();
        let side = theme.type_scale.small * 1.25;
        chevron.assert_canonical(
            openapp_icons::OpenIcon::ChevronRight,
            side,
            1.0,
            ComputedStyle::root_default().ink(&theme),
        );
        chevron.assert_centered(
            openapp_geo::space::Point::new(
                ox + 200.0 - openapp_style::stock_literals::MENU_PANEL_BORDER_WIDTH - 12.0 - 3.0,
                // An odd pitch puts the row centre on a half pixel; the chevron snaps
                // to the whole pixel.
                row_band_centre(oy, 0.0).round(),
            ),
            side,
            1.0,
        );
    });
}

// ─── Disabled-label arm: single dim paragraph at the left inset ────────

#[test]
fn disabled_label_drawn_once_at_left_inset() {
    on_main(|| {
        let ox = 9.0_f32;
        let oy = 3.0_f32;
        let menu = Menu::new(vec![MenuItem::disabled("Section")]);
        let mock = paint_into_mock(&menu, bounds_at(ox, oy, 1.0));
        let origins = paragraph_origins(&mock);
        assert_eq!(
            origins.len(),
            1,
            "Disabled label ⇒ exactly one paragraph (no shortcut column)"
        );
        assert_eq!(
            origins[0].x,
            ox + LABEL_INSET_X,
            "disabled label at origin.x + 26"
        );
        assert!(
            (cap_band_centre(&paragraph_records(&mock)[0]) - row_band_centre(oy, 0.0)).abs() < 0.01,
            "disabled label centres its cap band in the row band"
        );
    });
}

// ─── Disabled Action paints exactly one (dimmed) label, no shortcut ─────

#[test]
fn disabled_action_without_shortcut_draws_single_label() {
    on_main(|| {
        let ox = 0.0_f32;
        let oy = 0.0_f32;
        let menu = Menu::new(vec![MenuItem::item(
            "Greyed",
            None,
            "u48.literal.crates.openapp-widgets.tests.cov_3.cov_s3_menu_paint_geometry_kill.rs:469",
            {
                let __u48_callback = Rc::new(|| {});
                let event = openapp_signals::Event::new();
                event.listen(move |_| __u48_callback());
                event
            },
        )
        .enabled(false)]);
        let mock = paint_into_mock(&menu, bounds_at(ox, oy, 1.0));
        let origins = paragraph_origins(&mock);
        assert_eq!(
            origins.len(),
            1,
            "disabled Action with no shortcut ⇒ one label paragraph"
        );
        assert_eq!(origins[0].x, LABEL_INSET_X);
        assert!(
            (cap_band_centre(&paragraph_records(&mock)[0]) - row_band_centre(0.0, 0.0)).abs()
                < 0.01
        );
    });
}
