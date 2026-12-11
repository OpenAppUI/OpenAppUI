//! **Heat 3 / U5-1 c — every leaf answers the one door: a childless widget
//! that declares no size door is refused (debug), in every position.**
//!
//! The no-hook leaf fallback (`Renderable::layout` at the viewport, only for a
//! flex child) is gone with `Renderable::layout`. A childless widget that
//! declares none of `intrinsic_size`, `measure_context` or a contribution has
//! no size source; a debug build refuses it at reconcile with a message that
//! names the type and the door, wherever it sits: a Row child (the former
//! fallback position), a Grid cell child, a full-bleed child and the window
//! root (the positions that silently sized it from the parent or to zero).
//!
//! RED at base: the Row child measures through `Renderable::layout`, the other
//! three positions size it silently; nothing is refused.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{Size, WidgetId};
use openapp_widget::{PaintCtx, Renderable, TaffyStyleContribution, Widget, WidgetArena};
use openapp_widgets::{column, grid, row, text};
use openapp_widgets_testkit::{mount, on_main};

const VIEW: Size = Size {
    width: 640.0,
    height: 480.0,
};

/// A childless widget that declares no size door.
struct Undeclared;
impl Renderable for Undeclared {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Undeclared {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "Undeclared"
    }
}

/// A single-child parent declaring the full-bleed fill.
struct FullBleed {
    inline: Option<Box<dyn Widget>>,
    child: Option<WidgetId>,
}
impl Renderable for FullBleed {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FullBleed {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "FullBleed"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.child);
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(child) = self.inline.take() {
            self.child = Some(arena.insert_dyn(child).0);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::fill().with_full_bleed_child(true))
    }
}

/// A position: its name and the root it builds around the leaf.
type Position = (&'static str, fn() -> Box<dyn Widget>);

/// Mount the position; the refusal's message, or `None` when it mounted.
fn refusal(root: fn() -> Box<dyn Widget>) -> Option<String> {
    on_main(move || {
        let mounted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _h = mount(VIEW, root);
        }));
        mounted.err().map(|payload| {
            payload
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| payload.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_else(|| "<non-string panic payload>".to_string())
        })
    })
}

#[test]
fn an_undeclared_childless_leaf_is_refused_in_every_position() {
    let positions: [Position; 4] = [
        ("Row child", || {
            Box::new(row().child(text("x")).child(Undeclared))
        }),
        ("Grid cell child", || Box::new(grid().child(Undeclared))),
        ("full-bleed child", || {
            Box::new(column().child(FullBleed {
                inline: Some(Box::new(Undeclared)),
                child: None,
            }))
        }),
        ("window root", || Box::new(Undeclared)),
    ];
    let mut wrong = Vec::new();
    for (what, root) in positions {
        match refusal(root) {
            None => wrong.push(format!("{what}: mounted without a refusal")),
            Some(msg) if !(msg.contains("Undeclared") && msg.contains("size door")) => {
                wrong.push(format!(
                    "{what}: refused, but the message names neither the type nor the door: {msg}"
                ))
            }
            Some(_) => {}
        }
    }
    assert!(wrong.is_empty(),
        "[U5-1 c] a childless widget declaring no size door (`intrinsic_size`, `measure_context` or a \
         contribution) must be refused in a debug build, naming the type and the door, in every \
         position:\n  {}", wrong.join("\n  "));
}
