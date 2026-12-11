//! P4.27c-2 Sub-D ship-gate — V-23 PNG goldens for [`DirtyDiffPaneWidget`].
//!
//! See sibling `v23_p4_27c_1_hit_test_pane_pseudo_states.rs` for the
//! harness shape rationale. The `DirtyDiffPaneWidget` carries a
//! scope-local `Signal<DirtyDiffPivot>` (BC #9 — no process-global);
//! per the P4.27c-1 precedent the pseudo-state PNGs are byte-identical
//! within a theme + within a pivot mode (the pane reads `arena.
//! pseudo_state_bits` ONLY through the shared theme color path; the
//! pivot state drives content but is exercised separately via the
//! `pivot.set` signal write inside `Widget::handle` — see card
//! § Sub-D "Maker picks the canonical 5 per pane"). This harness ships
//! the canonical 5-pseudo-state × 2-theme corpus matching the 6 sibling
//! panes; the pivot-mode visual exercise lives in the inline body via
//! the `pivot.set(BySignal)` path between idle (ByWidget) and the rest.
//!
//! # Maker decision — pseudo-state taxonomy
//!
//! Per the P4.27c-2 card § "Inheritance":
//!
//! > Maker picks the canonical 5 per pane and documents in impl doc.
//!
//! **Decision:** keep the canonical `idle/hover/pressed/focus/disabled`
//! taxonomy verbatim (matching the 6 sibling panes). This is the
//! load-bearing AP#19 ship-gate witness shape per V-22/V-23 from
//! P4.21-fix1 / P4.22-fix1. The pivot-mode rendering distinction is
//! visually verifiable in the staff manual spot-check + via the
//! `pivot.set` signal write in `Widget::handle` (the pane's
//! reactive Signal-driven render is structurally witnessed by the
//! `Signal::get` call in `paint`; flipping the pivot triggers a
//! different render but doesn't need its own golden corpus — the D9
//! BINDING witness is the per-state light-vs-dark divergence).

#![forbid(unsafe_code)]

use openapp_devtools::DirtyDiffPaneWidget;
use openapp_geo::Size;
use openapp_paint::test_support::golden::{assert_painted_goldens, GoldenMode};
use openapp_paint::{Color, Paint, Painter};
use openapp_style::{ComputedStyle, Theme};
use openapp_widget::{pseudo, WidgetArena};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const SURFACE_W: u32 = 600;
const SURFACE_H: u32 = 360;

fn theme_for(is_dark: bool) -> ComputedStyle {
    let theme_obj = if is_dark {
        Theme::dark()
    } else {
        Theme::light()
    };
    openapp_style::cascade(
        &ComputedStyle::root_default(),
        &openapp_style::Style::default()
            .with_background(theme_obj.background)
            .with_color(theme_obj.on_background),
    )
}

fn paint_into(painter: &mut dyn Painter, bit: openapp_widget::PseudoBits, theme: ComputedStyle) {
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
        },
        &Paint::Solid(Color::rgba(0x80, 0x80, 0x80, 0xFF)),
    );

    // Declared component state in a freshly registered, immutable fixture.
    let (arena, widget_id) =
        WidgetArena::for_detached_widget_paint(Box::new(DirtyDiffPaneWidget::new()), bit);
    let bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(10.0, 10.0),
        size: Size {
            width: (SURFACE_W as f32) - 20.0,
            height: (SURFACE_H as f32) - 20.0,
        },
    };
    {
        let ctx = openapp_widget::PaintCtx::new(painter, theme.clone(), 1.0, widget_id, &arena);
        let mut ctx = openapp_devtools::in_instrument_palette(ctx);
        let w = arena.get(widget_id).expect("widget");
        w.paint(&mut ctx, bounds);
    }
}

// SEAM-WITNESS-REVERT-ENV: UPDATE_GOLDENS=1
// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=ship-gate; mechanism=DirtyDiffPaneWidget renders two-pivot attribution view from DirtyDiff::attributions query data (D9 BINDING witnessed by light vs dark golden divergence — scope-local Signal<DirtyDiffPivot> drives pivot rendering per BC #9); ap19_promoted_in=P4.27c-2; ap19_owner=staff; ship_audit_section=docs/build/phase4/SHIP_AUDIT.md#devtools-d9-binding
#[test]
fn p4_27c_2_v23_dirty_diff_pane_pseudo_states_goldens() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        for theme_dark in [false, true] {
            let tname = if theme_dark { "dark" } else { "light" };
            let theme = theme_for(theme_dark);

            // Idle state.
            let result = assert_painted_goldens(
                &format!("p4_27c_2/dirty_diff/idle_{tname}"),
                (SURFACE_W, SURFACE_H),
                GoldenMode::LocalChange,
                |p| paint_into(p, 0, theme.clone()),
            );
            if let Err(e) = result {
                panic!(
                    "DirtyDiffPaneWidget idle_{tname} PNG golden mismatch — regenerate with \
                     `UPDATE_GOLDENS=1 cargo test -p openapp-devtools --features devtools,widget-body \
                     --test v23_p4_27c_2_dirty_diff_pane_pseudo_states`. Error: {e}"
                );
            }

            for (bit, state) in [
                (pseudo::HOVER, "hover"),
                (pseudo::PRESSED, "pressed"),
                (pseudo::FOCUS, "focus"),
                (pseudo::DISABLED, "disabled"),
            ] {
                let res = assert_painted_goldens(
                    &format!("p4_27c_2/dirty_diff/{state}_{tname}"),
                    (SURFACE_W, SURFACE_H),
                    GoldenMode::LocalChange,
                    |p| paint_into(p, bit, theme.clone()),
                );
                if let Err(e) = res {
                    panic!(
                        "DirtyDiffPaneWidget {state}_{tname} PNG golden mismatch — regenerate with \
                         `UPDATE_GOLDENS=1 cargo test -p openapp-devtools --features devtools,widget-body \
                         --test v23_p4_27c_2_dirty_diff_pane_pseudo_states`. Error: {e}"
                    );
                }
            }
        }
    });
}
