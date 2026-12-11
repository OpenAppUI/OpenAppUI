//! [`ShortcutPane`], the Environment workspace's shortcut-routing pane: every
//! accelerator the inspected window's menu bar and action registry carry, and
//! what the dispatch resolver does with each candidate.
//!
//! # What it answers
//!
//! "Which command does ⌘S reach, and why not the other one?" The pane projects
//! [`resolve_shortcut`](openapp_platform_services::resolve_shortcut), the same
//! resolver dispatch uses, without running anything. Each chord is a row; each
//! candidate under it is a key/value row: the command's title, then its
//! disposition (receives the key, disabled, shadowed, another window's, or the
//! focused editor's) and whether a menu row or an action registered it.
//!
//! The accelerator tier comes after the focused widget and custom handlers,
//! which may consume a key first; the Input workspace's event log shows the
//! routing a key actually took.
//!
//! # Painted, scrolled like its neighbours
//!
//! The pane paints its surface, header and rows with [`pane_kit`] in the DevTools
//! palette, and scrolls its body through the runtime's scroll viewport, like
//! the Environment and Fault panes beside it. It has no children and no
//! controls: it reads, it never dispatches.

use openapp_geo::space::{Point, Rect};
use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_platform_services::{ShortcutDisposition, ShortcutSource};
use openapp_widget::{AccessibilityNode, PaintCtx, Renderable, Widget};

use super::environment::{pane_extent, pane_offset, pane_viewport};
use crate::inner::pane_kit;

/// Header band pitch.
const HEADER_H: f32 = pane_kit::HEADER_HEIGHT;
/// Section band pitch.
const SEC_H: f32 = pane_kit::SECTION_HEIGHT;
/// A chord row's pitch.
const CHORD_H: f32 = pane_kit::ROW_HEIGHT;
/// A candidate row's pitch.
const CANDIDATE_H: f32 = pane_kit::KV_ROW_HEIGHT;
/// Bottom inset under the last row.
const INSET: f32 = pane_kit::INSET;

/// One accelerator and the candidates the resolver weighs for it.
struct Route {
    /// The chord as the platform spells it.
    chord: String,
    /// `(title, "disposition · source")` per candidate, in precedence order.
    candidates: Vec<(String, String)>,
}

/// Collect the menu bar's accelerators, depth first, without duplicates.
fn menu_chords(
    items: &[openapp_platform_services::MenuItem],
    chords: &mut Vec<openapp_platform::Shortcut>,
) {
    for item in items {
        if let Some(menu) = item.submenu_def() {
            menu_chords(&menu.items, chords);
        } else if let Some(items) = item.submenu_dynamic_snapshot() {
            menu_chords(&items, chords);
        } else if let Some(chord) = item.accelerator() {
            if !chords.contains(&chord) {
                chords.push(chord);
            }
        }
    }
}

/// How the resolver treats a candidate, in words.
fn disposition_word(disposition: ShortcutDisposition) -> &'static str {
    match disposition {
        ShortcutDisposition::Selected => "receives it",
        ShortcutDisposition::Disabled => "disabled",
        ShortcutDisposition::Shadowed => "shadowed",
        ShortcutDisposition::OtherWindow => "another window's",
        ShortcutDisposition::FocusedEditor => "focused editor's",
        ShortcutDisposition::NotAccelerator => "not an accelerator",
    }
}

/// Where a candidate's accelerator was registered, in words.
fn source_word(source: ShortcutSource) -> &'static str {
    match source {
        ShortcutSource::Menu => "menu",
        ShortcutSource::Action => "action",
    }
}

/// Every accelerator of `window` (menu rows first, then actions sorted by id),
/// each with its resolved candidates.
fn routes(window: WindowId) -> Vec<Route> {
    let mut chords = Vec::new();
    if let Some(menu) = openapp_platform_services::menu::registry::get_menu_bar(window) {
        menu_chords(&menu.items, &mut chords);
    }
    let mut actions = openapp_platform_services::registered_actions_in(window);
    actions.sort_by(|a, b| a.id.as_str().cmp(b.id.as_str()));
    for chord in actions.into_iter().filter_map(|action| action.shortcut) {
        if !chords.contains(&chord) {
            chords.push(chord);
        }
    }
    chords
        .into_iter()
        .map(|shortcut| {
            let resolution = openapp_platform_services::resolve_shortcut(
                window,
                &shortcut.key,
                shortcut.modifiers,
            );
            Route {
                chord: shortcut.to_string(),
                candidates: resolution
                    .candidates()
                    .iter()
                    .map(|candidate| {
                        (
                            candidate.title.clone(),
                            format!(
                                "{} · {}",
                                disposition_word(candidate.disposition),
                                source_word(candidate.source)
                            ),
                        )
                    })
                    .collect(),
            }
        })
        .collect()
}

/// The painted content's height: header, section band, then each chord row
/// with its candidate rows.
fn content_height(routes: &[Route]) -> f32 {
    HEADER_H
        + SEC_H
        + routes
            .iter()
            .map(|route| CHORD_H + CANDIDATE_H * route.candidates.len() as f32)
            .sum::<f32>()
        + INSET
}

/// DevTools shortcut-routing pane: the inspected window's accelerators and
/// their resolution.
pub(crate) struct ShortcutPane {
    window: WindowId,
    scroll: openapp_widgets::ScrollController,
    bar_parts: crate::inner::chrome_fallback::GraphiteBar,
}

impl ShortcutPane {
    /// A pane reading `window`'s menu bar and action registry.
    pub(crate) fn new(window: WindowId) -> Self {
        Self {
            window,
            scroll: openapp_widgets::ScrollController::new(),
            bar_parts: crate::inner::chrome_fallback::GraphiteBar::new(),
        }
    }
}

impl Renderable for ShortcutPane {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        pane_kit::paint_pane_surface(ctx, bounds);
        ctx.painter.save();
        ctx.painter.clip_rect(bounds);
        ctx.painter.translate(0.0, -pane_offset(&self.scroll).y);

        let band = |top: f32, height: f32| Rect {
            origin: Point::new(bounds.origin.x, bounds.origin.y + top),
            size: Size {
                width: bounds.size.width,
                height,
            },
        };
        pane_kit::header(
            ctx,
            band(0.0, HEADER_H),
            "Shortcut routing",
            Some("after focus + custom handlers"),
        );
        pane_kit::section(ctx, band(HEADER_H, SEC_H), "Menu + action accelerators");

        let routes = routes(self.window);
        let mut top = HEADER_H + SEC_H;
        if routes.is_empty() {
            let body = band(top, (bounds.size.height - top).max(0.0));
            pane_kit::empty_state(
                ctx,
                body,
                "No accelerators",
                "Menu and action shortcuts appear here",
            );
        }
        for (index, route) in routes.iter().enumerate() {
            pane_kit::row(
                ctx,
                band(top, CHORD_H),
                &route.chord,
                pane_kit::RowState {
                    zebra_odd: index % 2 == 1,
                    ..pane_kit::RowState::default()
                },
            );
            top += CHORD_H;
            for (title, disposition) in &route.candidates {
                pane_kit::kv_row(ctx, band(top, CANDIDATE_H), title, disposition);
                top += CANDIDATE_H;
            }
        }
        ctx.painter.restore();
    }
}

impl Widget for ShortcutPane {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ShortcutPane"
    }

    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        super::size_door::fill()
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        super::size_door::fill_both()
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.scroll_viewport(super::environment::pane_bar(
            pane_viewport(&self.scroll, openapp_widget::ScrollAxes::Vertical).extent(
                |pane: &Self, _ctx, bounds| {
                    pane_extent(bounds, content_height(&routes(pane.window)))
                },
            ),
            openapp_widget::ScrollbarMode::Always,
            |pane: &Self| &pane.bar_parts,
        ));
    }

    fn accessibility(&self) -> Option<AccessibilityNode> {
        // A painted read-out, like the Fault pane's labels.
        None
    }
}
