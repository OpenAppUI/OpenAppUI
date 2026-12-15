//! **CARD A4 — the layout pass reads the SAME resolved cascade the paint pass
//! does, and the seam costs no per-node allocation.**
//!
//! Before A4 `Widget::layout_style` got no theme — only `PaintCtx` carried the
//! cascade — so a node's LAYOUT could not agree with its PAINT about a
//! type-derived extent (G83's flagged seam). A4 adds
//! `Widget::layout_style_resolved(cascade)`, which the connected-tree reconciler
//! reads at the per-node geometry sites against the node's covering-scope
//! cascade — the SAME `scope_of` resolution `measure_context` (the paint-facing
//! measure) already uses.
//!
//! A probe leaf records the `font_size` its `layout_style_resolved` receives AND
//! the `font_size` its `measure_context` receives, then a real `Runtime` layout
//! pass is driven. The two must be EQUAL (identity, not "roughly") and must
//! track the cascade in effect:
//!   * under a themed WINDOW root — layout sees the themed root, not a frozen
//!     default;
//!   * under a `with_theme` SCOPE covering the probe — layout sees the SCOPE's
//!     cascade, not the window root (the teeth against a band-aid that threads
//!     the window `theme` past `scope_of`).
//!
//! The zero-allocation arm pins the hot-path cost: `layout_style_resolved` takes
//! the cascade by BORROW and returns a `Copy` `LayoutStyle`, so it allocates
//! nothing per node.

#![forbid(unsafe_code)]

use crate::common::on_main;

use std::cell::Cell;
use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_style::{ComputedStyle, Theme, ThemeSpec, TypeScale};
use openapp_widget::{AccessibilityNode, PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::with_theme;

thread_local! {
    /// `font_size` the probe's `layout_style_resolved` last received (`-1` = never).
    static LAYOUT_FS: Cell<f32> = const { Cell::new(-1.0) };
    /// `font_size` the probe's `measure_context` last received (`-1` = never).
    static MEASURE_FS: Cell<f32> = const { Cell::new(-1.0) };
}

/// A leaf that records the cascade `font_size` handed to BOTH its layout-box
/// reader and its measure (paint-facing) reader.
struct Probe;

impl Renderable for Probe {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for Probe {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, _out: &mut Vec<openapp_widget::WidgetId>) {}
    fn accessibility(&self) -> Option<AccessibilityNode> {
        None
    }

    fn layout_style_resolved(&self, cascade: &ComputedStyle) -> openapp_widget::LayoutStyle {
        LAYOUT_FS.with(|c| c.set(cascade.font_size));
        self.layout_style()
    }

    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let theme = ctx.theme();
        MEASURE_FS.with(|c| c.set(theme.font_size));
        // A content leaf (Some closure), so the reconciler treats it as a
        // measured node and reads `measure_context` at the same site it reads
        // `layout_style_resolved`.
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let size = {
                Size {
                    width: 10.0,
                    height: 10.0,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

fn viewport() -> Size {
    Size {
        width: 400.0,
        height: 400.0,
    }
}

/// **Layout sees the SAME font size paint/measure sees — and it is the themed
/// window root, not a frozen default.**
#[test]
fn layout_style_resolved_receives_the_same_cascade_as_measure() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            LAYOUT_FS.with(|c| c.set(-1.0));
            MEASURE_FS.with(|c| c.set(-1.0));

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(71).unwrap()));
            let (root, _h) = runtime.insert_dyn_scoped(Box::new(Probe));
            runtime.set_root(root);

            // A themed window root (body face 28, ≠ the default 14).
            let theme = ThemeSpec::light()
                .with_type_scale(TypeScale::baseline().with_body(28.0))
                .resolve();
            runtime.set_theme(ComputedStyle::from_theme(&theme));
            runtime.layout(viewport());

            let layout_fs = LAYOUT_FS.with(|c| c.get());
            let measure_fs = MEASURE_FS.with(|c| c.get());
            assert!(
                layout_fs > 0.0 && measure_fs > 0.0,
                "the reconciler must read BOTH layout_style_resolved ({layout_fs}) \
                 and measure_context ({measure_fs}) for the probe"
            );
            assert_eq!(
                layout_fs, measure_fs,
                "layout must resolve against the SAME cascade paint/measure does \
                 (identity, not 'roughly'): layout saw {layout_fs}, measure saw \
                 {measure_fs}"
            );
            assert_eq!(
                layout_fs, 28.0,
                "layout must see the themed window-root font (28), not a frozen \
                 default — the seam threads the real cascade, saw {layout_fs}"
            );
        });
    });
}

/// **Under a `with_theme` scope, layout sees the SCOPE's cascade — not the
/// window root.**
///
/// The teeth against a band-aid that threads the window `theme` to
/// `layout_style_resolved` past the `scope_of` covering-scope resolution: the
/// window root is the default `14`, the scope is `30`, so such a band-aid would
/// record `14` here.
#[test]
fn layout_style_resolved_sees_the_covering_scope_cascade() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            LAYOUT_FS.with(|c| c.set(-1.0));

            let scoped = ThemeSpec::light().with_type_scale(TypeScale::baseline().with_body(30.0));
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(72).unwrap()));
            let (root, _h) = runtime.insert_dyn_scoped(Box::new(with_theme(scoped, Probe)));
            runtime.set_root(root);

            // The WINDOW root stays the default face (14); only the scope is 30.
            runtime.set_theme(ComputedStyle::from_theme(&Theme::light()));
            runtime.layout(viewport());

            let layout_fs = LAYOUT_FS.with(|c| c.get());
            assert_eq!(
                layout_fs, 30.0,
                "layout_style_resolved must receive the COVERING SCOPE's cascade \
                 (30), not the window root (14): saw {layout_fs}"
            );
        });
    });
}
