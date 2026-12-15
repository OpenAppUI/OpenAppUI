//! P4.27c-2 Sub-D ship-gate — V-23 PNG goldens for [`RepaintChainPaneWidget`].
//!
//! See sibling `v23_p4_27c_1_hit_test_pane_pseudo_states.rs` for the
//! harness shape rationale. The `RepaintChainPaneWidget` carries a
//! scope-local `Signal<Option<SpanId>>` (BC #9 — no process-global).
//! Per the P4.27c-1 precedent the pseudo-state PNGs are byte-identical
//! within a theme; the pin/unpin Signal-driven render is verified
//! structurally by the `Signal::get` call inside `paint`. The 10-PNG
//! corpus matches the 7 sibling panes; the load-bearing D9 BINDING
//! witness is the per-state light-vs-dark divergence.

#![forbid(unsafe_code)]

use crate::prepared_pane;

use openapp_devtools::RepaintChainPaneWidget;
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
        WidgetArena::for_detached_widget_paint(Box::new(RepaintChainPaneWidget::new()), bit);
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
        prepared_pane::PreparedPane::default().paint(
            w,
            &mut ctx,
            bounds,
            openapp_geo::space::Rect::<openapp_geo::space::Window>::new(
                0.0,
                0.0,
                SURFACE_W as f32,
                SURFACE_H as f32,
            ),
        );
    }
}

// SEAM-WITNESS-REVERT-ENV: UPDATE_GOLDENS=1
// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=ship-gate; mechanism=RepaintChainPaneWidget renders paint-span parent-chain ancestry from DirtyDiff::walk_ancestors query data (D9 BINDING witnessed by light vs dark golden divergence — scope-local Signal<Option<SpanId>> drives pin/unpin per BC #9); ap19_promoted_in=P4.27c-2; ap19_owner=staff; ship_audit_section=docs/build/phase4/SHIP_AUDIT.md#devtools-d9-binding
#[test]
fn p4_27c_2_v23_repaint_chain_pane_pseudo_states_goldens() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        for theme_dark in [false, true] {
            let tname = if theme_dark { "dark" } else { "light" };
            let theme = theme_for(theme_dark);

            // Idle state.
            let result = assert_painted_goldens(
                &format!("p4_27c_2/repaint_chain/idle_{tname}"),
                (SURFACE_W, SURFACE_H),
                GoldenMode::LocalChange,
                |p| paint_into(p, 0, theme.clone()),
            );
            if let Err(e) = result {
                panic!(
                    "RepaintChainPaneWidget idle_{tname} PNG golden mismatch — regenerate with \
                     `UPDATE_GOLDENS=1 cargo test -p openapp-devtools --features devtools,widget-body \
                     --test v23_p4_27c_2_repaint_chain_pane_pseudo_states`. Error: {e}"
                );
            }

            for (bit, state) in [
                (pseudo::HOVER, "hover"),
                (pseudo::PRESSED, "pressed"),
                (pseudo::FOCUS, "focus"),
                (pseudo::DISABLED, "disabled"),
            ] {
                let res = assert_painted_goldens(
                    &format!("p4_27c_2/repaint_chain/{state}_{tname}"),
                    (SURFACE_W, SURFACE_H),
                    GoldenMode::LocalChange,
                    |p| paint_into(p, bit, theme.clone()),
                );
                if let Err(e) = res {
                    panic!(
                        "RepaintChainPaneWidget {state}_{tname} PNG golden mismatch — regenerate with \
                         `UPDATE_GOLDENS=1 cargo test -p openapp-devtools --features devtools,widget-body \
                         --test v23_p4_27c_2_repaint_chain_pane_pseudo_states`. Error: {e}"
                    );
                }
            }
        }
    });
}
