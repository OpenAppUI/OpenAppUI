//! [`DevToolsRoot`] — DevTools window root Widget (Graphite Rail + Inspector).
//!
//! # Shell / IA
//!
//! The window is a fixed left **rail** of five tool GROUPS selecting ONE
//! **workspace** at a time into the region to its right, a 24px **status bar**
//! carrying the wordmark + event count on the left and the overlay-toggle chips
//! + a Cmd+K hint on the right, and a rail **foot** strip projecting the leak
//! sentinel. There is no bottom band or second selector strip: the extras are
//! not a second navigation axis.
//!
//! RAIL GROUPS → WORKSPACE (`active_group`, `Signal<usize>`):
//!
//! - `0` **Performance** (DEFAULT, the only multi-pane workspace): the four
//!   core panes laid out SIMULTANEOUSLY via [`build_core_split_view`]
//!   — FrameFlameGraph emphasized left,
//!   DirtyDiff / RepaintChain / SignalBacktrace stacked right. `active_tab`
//!   (kept) selects the emphasized core region (Cmd+1..4).
//! - `1` **Signals**: `split_view(SignalGraph, SignalBacktrace)` vertical.
//! - `2` **Input**: `split_view(EventLog, split_view(HitTest, HitTestReplay))`
//!   horizontal (flips to a vertical stack below 768px width).
//! - `3` **Environment**: `split_view(EnvironmentPane, split_view(FaultPane, ShortcutPane))`;
//!   flips vertical below 768px.
//! - `4` **Accessibility**: `split_view(AxTreePane, AxInspectorPane)`.
//!
//! # Workspace swap mechanism — `children()`-gating (NOT reactive rebuild)
//!
//! Every workspace subtree is built + arena-registered ONCE at
//! [`DevToolsRoot::new`] (so [`DevToolsRoot`] HOLDS every primary pane's
//! [`WidgetId`] for synchronous keyboard focus), but [`Widget::children`]
//! returns ONLY the active group's workspace root id (plus the zero-size Cmd+K
//! palette). Because the runtime's structural walk — and `find_widgets` /
//! `find_by_type_name` — descend through `children()`, an inactive workspace is
//! arena-resident yet NOT walked, laid out, measured, or painted: no pane
//! competes for space and no virtualized pane spirals its content-size signal.
//! This is the single-active-child idiom, generalized to five workspaces.
//!
//! Input and Accessibility keep separate horizontal/vertical variants selected
//! by the current width. Environment uses one reactive Splitter whose axis
//! follows the root's existing GeometryBounds, retaining its mounted controls.
//!
//! # The no-feedback-loop rule
//!
//! Panes read the trace ring / bridge snapshots; they never subscribe to
//! inspected-window signals. The overlay toggles write the `overlays.rs` seams
//! (bounds / dirty-region / hit-test / fps / focus) that paint into the
//! INSPECTED window, not the DevTools body.

use openapp_geo::space::{Committed, Point, Rect};
use openapp_geo::{Size, WidgetId};
use openapp_paint::{Color, Paint, PathBuilder};
use openapp_platform::{Key, Modifiers, MouseButton, UiEvent};
use openapp_text::{FontWeight, LaidOutParagraph};
use openapp_widget::{
    AccessibilityNode, EventCtx, EventResult, HairlineStyle, PaintCtx, Renderable, Widget,
    WidgetArena, WidgetHandle,
};

use super::panes_widget::shortcuts::ShortcutPane;
use openapp_widgets::{command_palette, CommandPalette, Orientation, Splitter};

use crate::inner::panes_widget::frame::{VIEW_FLAME, VIEW_FRAMES};
use crate::inner::panes_widget::{
    accessibility_panes_sharing, AxPaneState, DirtyDiffPaneWidget, EnvironmentPane, FaultPane,
    FrameFlameGraphPane, FramePane, RecordReplayToolbar, RepaintChainPaneWidget,
    SignalBacktracePane, SignalGraphPaneWidget,
};

// LIVE-UI (Graphite refresh) — the DevTools self-contained dark tool palette.
use crate::inner::devtools_palette as dp;

use crate::inner::pane_kit;
use crate::inner::window::DevToolsSubject;

// ─── Shell metrics (logical px) ─────────────────────────────────────────────

/// Status-line strip height.
const STATUS_HEIGHT: f32 = 24.0;
/// Status line font size.
const STATUS_FONT_SIZE: f32 = 13.0;
/// Outer padding around the entire chrome.
const OUTER_PADDING: f32 = 6.0;
/// Rail width at width ≥ [`RAIL_WIDE_THRESHOLD`] (icon + label).
const RAIL_WIDE: f32 = 168.0;
/// Rail width below [`RAIL_WIDE_THRESHOLD`] (icon-only).
const RAIL_NARROW: f32 = 52.0;
/// The width at/above which the rail is expanded and the two-pane workspaces
/// keep their horizontal split. Below it the rail collapses to icon-only and
/// those workspaces flip to a vertical stack.
const RAIL_WIDE_THRESHOLD: f32 = 768.0;
/// Height of each of the five rail group rows.
const RAIL_ROW_HEIGHT: f32 = 40.0;
/// Height of the rail foot (leak-sentinel) strip.
const RAIL_FOOT_HEIGHT: f32 = 28.0;
/// Overlay-toggle chip width in the status bar.
const CHIP_WIDTH: f32 = 30.0;
/// Cmd+K hint chip width.
const CMDK_CHIP_WIDTH: f32 = 46.0;
/// Chip height in the status bar.
const CHIP_HEIGHT: f32 = 18.0;
/// Gap between status-bar chips.
const CHIP_GAP: f32 = 6.0;

/// Number of core panes emphasizable via Cmd+1..4 in the Performance
/// workspace.
const CORE_PANE_COUNT: usize = 4;

/// Canonical index of the Frame Flame Graph — the default emphasis.
const FRAME_FLAME_GRAPH_TAB_INDEX: usize = 0;

thread_local! {
    // Session selection outlives a native inspector runtime, without retaining
    // its reactive scope or widgets after close.
    static SESSION_SELECTION: std::cell::Cell<(usize, usize)> = const {
        std::cell::Cell::new((GROUP_PERFORMANCE, FRAME_FLAME_GRAPH_TAB_INDEX))
    };
}

#[cfg_attr(debug_assertions, inline(never))]
fn select_session_group(signal: &openapp_signals::Signal<usize>, idx: usize) {
    if idx < GROUP_COUNT {
        signal.set(idx);
        if crate::devtools_opened_window_id().is_some() {
            SESSION_SELECTION.with(|selection| selection.set((idx, selection.get().1)));
        }
    }
}

/// The five rail groups, in order.
const GROUP_LABELS: [&str; 5] = ["Performance", "Signals", "Input", "Environment", "A11y"];
/// Number of rail groups / workspaces.
const GROUP_COUNT: usize = 5;

// Group indices.
const GROUP_PERFORMANCE: usize = 0;
const GROUP_SIGNALS: usize = 1;
const GROUP_INPUT: usize = 2;
const GROUP_ENVIRONMENT: usize = 3;
const GROUP_ACCESSIBILITY: usize = 4;

/// Is the window narrow (icon-only rail + vertical two-pane stacks)?
#[inline]
fn is_narrow(width: f32) -> bool {
    width < RAIL_WIDE_THRESHOLD
}

/// Rail column width for a window width.
#[inline]
fn rail_width(width: f32) -> f32 {
    if is_narrow(width) {
        RAIL_NARROW
    } else {
        RAIL_WIDE
    }
}

/// The status-bar rect (the 24px band across the top, inside the outer
/// padding).
#[inline]
fn status_bar_rect<S>(bounds: openapp_geo::space::Rect<S>) -> openapp_geo::space::Rect<S> {
    openapp_geo::space::Rect::<S> {
        origin: openapp_geo::space::Point::<S>::new(
            bounds.origin.x + OUTER_PADDING,
            bounds.origin.y + OUTER_PADDING,
        ),
        size: Size {
            width: (bounds.size.width - 2.0 * OUTER_PADDING).max(0.0),
            height: STATUS_HEIGHT,
        },
    }
}

/// The rail column rect (below the status bar, left of the body).
#[inline]
fn rail_rect<S>(bounds: openapp_geo::space::Rect<S>) -> openapp_geo::space::Rect<S> {
    let w = rail_width(bounds.size.width);
    openapp_geo::space::Rect::<S> {
        origin: openapp_geo::space::Point::<S>::new(
            bounds.origin.x + OUTER_PADDING,
            bounds.origin.y + OUTER_PADDING + STATUS_HEIGHT,
        ),
        size: Size {
            width: w,
            height: (bounds.size.height - 2.0 * OUTER_PADDING - STATUS_HEIGHT).max(0.0),
        },
    }
}

/// The rect of rail group row `i` (0-based) within `bounds`.
#[inline]
fn rail_row_rect<S>(bounds: openapp_geo::space::Rect<S>, i: usize) -> openapp_geo::space::Rect<S> {
    let rail = rail_rect(bounds);
    openapp_geo::space::Rect::<S> {
        origin: openapp_geo::space::Point::<S>::new(
            rail.origin.x,
            rail.origin.y + (i as f32) * RAIL_ROW_HEIGHT,
        ),
        size: Size {
            width: rail.size.width,
            height: RAIL_ROW_HEIGHT,
        },
    }
}

/// Hit-test a window-local point to a rail group index.
#[inline]
fn rail_group_at<S>(
    bounds: openapp_geo::space::Rect<S>,
    p: openapp_geo::space::Point<S>,
) -> Option<usize> {
    let rail = rail_rect(bounds);
    if p.x < rail.origin.x || p.x >= rail.origin.x + rail.size.width {
        return None;
    }
    for i in 0..GROUP_COUNT {
        let r = rail_row_rect(bounds, i);
        if p.y >= r.origin.y && p.y < r.origin.y + r.size.height {
            return Some(i);
        }
    }
    None
}

/// Paint the group `glyph` for rail row `i` inside the 16×16
/// `icon` rect in `color`. Each of the five workspaces gets a DISTINCT mark
/// (readable in the 52px icon-only rail). Built from `fill_rect` / `fill_circle` /
/// `fill_path` primitives so it stays legible at 16px. Local helpers map a
/// unit-ish (0..16) coordinate onto the icon origin.
fn paint_group_glyph(ctx: &mut PaintCtx<'_>, icon: Rect<Committed>, i: usize, color: Color) {
    let ox = icon.origin.x;
    let oy = icon.origin.y;
    let paint = Paint::Solid(color);
    let bar = |ctx: &mut PaintCtx<'_>, x: f32, y: f32, w: f32, h: f32| {
        ctx.painter.fill_rect(
            Rect {
                origin: Point::new(ox + x, oy + y),
                size: Size {
                    width: w,
                    height: h,
                },
            },
            &Paint::Solid(color),
        );
    };
    let dot = |ctx: &mut PaintCtx<'_>, x: f32, y: f32, r: f32| {
        ctx.painter
            .fill_circle(Point::new(ox + x, oy + y), r, &Paint::Solid(color));
    };
    match i {
        // Performance — a bar chart (three columns of different heights).
        0 => {
            bar(ctx, 1.0, 9.0, 3.0, 6.0);
            bar(ctx, 6.5, 3.0, 3.0, 12.0);
            bar(ctx, 12.0, 6.0, 3.0, 9.0);
        }
        // Signals — three connected nodes (a small dependency graph).
        1 => {
            // thin connectors first (behind the nodes)
            bar(ctx, 3.0, 11.5, 8.0, 1.5);
            bar(ctx, 8.0, 4.0, 1.5, 8.0);
            dot(ctx, 3.0, 12.0, 2.3);
            dot(ctx, 9.0, 4.0, 2.3);
            dot(ctx, 13.0, 12.0, 2.3);
        }
        // Input — a pointer / cursor arrow.
        2 => {
            let path = PathBuilder::new()
                .move_to(Point::new(ox + 2.0, oy + 1.5))
                .line_to(Point::new(ox + 2.0, oy + 13.5))
                .line_to(Point::new(ox + 5.5, oy + 10.0))
                .line_to(Point::new(ox + 8.0, oy + 15.0))
                .line_to(Point::new(ox + 10.0, oy + 14.0))
                .line_to(Point::new(ox + 7.5, oy + 9.0))
                .line_to(Point::new(ox + 12.0, oy + 9.0))
                .close()
                .build();
            ctx.painter.fill_path(&path, &paint);
        }
        // Environment — two horizontal sliders with offset knobs.
        3 => {
            bar(ctx, 1.0, 4.5, 14.0, 1.6);
            dot(ctx, 5.0, 5.3, 2.4);
            bar(ctx, 1.0, 10.5, 14.0, 1.6);
            dot(ctx, 11.0, 11.3, 2.4);
        }
        // Accessibility — a person figure (head + body).
        _ => {
            dot(ctx, 8.0, 4.0, 2.6);
            let path = PathBuilder::new()
                .move_to(Point::new(ox + 3.5, oy + 15.0))
                .line_to(Point::new(ox + 5.5, oy + 8.5))
                .line_to(Point::new(ox + 10.5, oy + 8.5))
                .line_to(Point::new(ox + 12.5, oy + 15.0))
                .close()
                .build();
            ctx.painter.fill_path(&path, &paint);
        }
    }
}

/// The pane body's rect — the region right of the rail, below the status bar.
#[inline]
fn compute_body_rect<S>(bounds: openapp_geo::space::Rect<S>) -> openapp_geo::space::Rect<S> {
    let rail_w = rail_width(bounds.size.width);
    openapp_geo::space::Rect::<S> {
        origin: openapp_geo::space::Point::<S>::new(
            bounds.origin.x + OUTER_PADDING + rail_w,
            bounds.origin.y + OUTER_PADDING + STATUS_HEIGHT,
        ),
        size: Size {
            width: (bounds.size.width - 2.0 * OUTER_PADDING - rail_w).max(0.0),
            height: (bounds.size.height - 2.0 * OUTER_PADDING - STATUS_HEIGHT).max(0.0),
        },
    }
}

// ─── Overlay chips (status bar, right-aligned) ──────────────────────────────

/// The five overlay toggles, in status-bar order (left→right after laying out
/// right-to-left). Each carries its label + its `overlays.rs` seam.
#[derive(Clone, Copy)]
enum OverlayChip {
    Bounds,
    Dirty,
    Hit,
    Fps,
    Focus,
}

impl OverlayChip {
    const ALL: [OverlayChip; 5] = [
        OverlayChip::Bounds,
        OverlayChip::Dirty,
        OverlayChip::Hit,
        OverlayChip::Fps,
        OverlayChip::Focus,
    ];

    fn label(self) -> &'static str {
        match self {
            OverlayChip::Bounds => "Bnd",
            OverlayChip::Dirty => "Dty",
            OverlayChip::Hit => "Hit",
            OverlayChip::Fps => "FPS",
            OverlayChip::Focus => "Foc",
        }
    }

    fn enabled(self) -> bool {
        match self {
            OverlayChip::Bounds => openapp_widget::layout_bounds_overlay_enabled(),
            OverlayChip::Dirty => crate::inner::overlays::dirty_region_overlay_enabled(),
            OverlayChip::Hit => crate::inner::overlays::hit_test_overlay_enabled(),
            OverlayChip::Fps => crate::inner::overlays::fps_overlay_enabled(),
            OverlayChip::Focus => crate::inner::overlays::focus_overlay_enabled(),
        }
    }

    fn toggle(self, inspected: openapp_platform::WindowId) {
        match self {
            // The one bounds overlay: the runtime's layout-bounds overlay,
            // the same flag accelerator+Shift+B flips in every window. The
            // flag is thread-wide and changes pixels without dirtying a
            // widget, so wake every window's paint.
            OverlayChip::Bounds => {
                openapp_widget::set_layout_bounds_overlay_enabled(
                    !openapp_widget::layout_bounds_overlay_enabled(),
                );
                openapp_signals::SignalRuntime::mark_pending_paint_broadcast();
            }
            OverlayChip::Dirty => crate::inner::overlays::set_dirty_region_overlay_enabled(
                !crate::inner::overlays::dirty_region_overlay_enabled(),
            ),
            OverlayChip::Hit => crate::inner::overlays::set_hit_test_overlay_enabled(
                !crate::inner::overlays::hit_test_overlay_enabled(),
            ),
            OverlayChip::Fps => crate::inner::overlays::set_fps_overlay_enabled(
                !crate::inner::overlays::fps_overlay_enabled(),
            ),
            OverlayChip::Focus => crate::inner::overlays::set_focus_overlay_enabled(
                inspected,
                !crate::inner::overlays::focus_overlay_enabled(),
            ),
        }
    }
}

/// The rect of overlay chip `i` (0 = Bounds, left-most of the five) laid out
/// right-to-left in the status bar, reserving the right-most slot for the Cmd+K
/// hint chip. Both `paint` and `handle` consume this SAME layout.
fn overlay_chip_rect<S>(
    bounds: openapp_geo::space::Rect<S>,
    i: usize,
) -> openapp_geo::space::Rect<S> {
    let bar = status_bar_rect(bounds);
    let y = bar.origin.y + (STATUS_HEIGHT - CHIP_HEIGHT) * 0.5;
    // Right-most x is the Cmd+K chip; the five overlay chips sit to its left.
    let right = bar.origin.x + bar.size.width - 8.0;
    let cmdk_left = right - CMDK_CHIP_WIDTH;
    // Chip 4 (Focus) is right-most of the overlays, chip 0 (Bounds) left-most.
    let slot_from_right = (OverlayChip::ALL.len() - 1 - i) as f32;
    let x = cmdk_left - CHIP_GAP - (slot_from_right + 1.0) * (CHIP_WIDTH + CHIP_GAP) + CHIP_GAP;
    openapp_geo::space::Rect::<S> {
        origin: openapp_geo::space::Point::<S>::new(x, y),
        size: Size {
            width: CHIP_WIDTH,
            height: CHIP_HEIGHT,
        },
    }
}

/// The Cmd+K hint chip rect (right-most in the status bar).
fn cmdk_chip_rect<S>(bounds: openapp_geo::space::Rect<S>) -> openapp_geo::space::Rect<S> {
    let bar = status_bar_rect(bounds);
    let y = bar.origin.y + (STATUS_HEIGHT - CHIP_HEIGHT) * 0.5;
    let right = bar.origin.x + bar.size.width - 8.0;
    openapp_geo::space::Rect::<S> {
        origin: openapp_geo::space::Point::<S>::new(right - CMDK_CHIP_WIDTH, y),
        size: Size {
            width: CMDK_CHIP_WIDTH,
            height: CHIP_HEIGHT,
        },
    }
}

// ─── Cmd+K palette items ────────────────────────────────────────────────────

/// One discovery-palette row: a tool label, its owning group, and its
/// accelerator hint. `Display` is what the palette filters + renders.
#[derive(Clone)]
struct PaletteTool {
    label: &'static str,
    group: usize,
    accel: &'static str,
}

impl std::fmt::Display for PaletteTool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}   {}   {}",
            self.label, GROUP_LABELS[self.group], self.accel
        )
    }
}

/// The 13 tools across the five groups, grouped + carrying their accelerators.
fn palette_tools() -> Vec<PaletteTool> {
    vec![
        PaletteTool {
            label: "Frame Flame Graph",
            group: GROUP_PERFORMANCE,
            accel: "⌘1",
        },
        PaletteTool {
            label: "Frames",
            group: GROUP_PERFORMANCE,
            accel: "⌘9",
        },
        PaletteTool {
            label: "Dirty Diff",
            group: GROUP_PERFORMANCE,
            accel: "⌘2",
        },
        PaletteTool {
            label: "Repaint Chain",
            group: GROUP_PERFORMANCE,
            accel: "⌘3",
        },
        PaletteTool {
            label: "Signal Backtrace",
            group: GROUP_PERFORMANCE,
            accel: "⌘4",
        },
        PaletteTool {
            label: "Signal Graph",
            group: GROUP_SIGNALS,
            accel: "⌘8",
        },
        PaletteTool {
            label: "Event Log",
            group: GROUP_INPUT,
            accel: "⌘6",
        },
        PaletteTool {
            label: "Hit Test",
            group: GROUP_INPUT,
            accel: "⌘7",
        },
        PaletteTool {
            label: "Record / Replay",
            group: GROUP_INPUT,
            accel: "⌘R",
        },
        PaletteTool {
            label: "Environment",
            group: GROUP_ENVIRONMENT,
            accel: "⌘E",
        },
        PaletteTool {
            label: "Fault Injection",
            group: GROUP_ENVIRONMENT,
            accel: "",
        },
        PaletteTool {
            label: "Accessibility",
            group: GROUP_ACCESSIBILITY,
            accel: "⌘⌥5",
        },
        PaletteTool {
            label: "Focus Overlay",
            group: GROUP_ACCESSIBILITY,
            accel: "⌘⇧U",
        },
    ]
}

// ─── Core split view (UNCHANGED apart from the divider style) ───────────────

/// Divider style applied to the core `Splitter` and every workspace
/// `split_view`: a 1px `HAIRLINE_STRONG` visible hairline. The grab zone is
/// the split widgets' own (at least 8px, centred on the seam), so the ink no
/// longer has to be widened to be grabbable.
pub(crate) fn workspace_divider() -> HairlineStyle {
    HairlineStyle::new()
        .thickness(1.0)
        .color(dp::HAIRLINE_STRONG)
}

/// Build the flat 2D `Splitter` tree housing the FOUR core panes
/// SIMULTANEOUSLY: an OUTER horizontal split
/// (`[FrameFlameGraph, trailing-column]`) wrapping an INNER vertical stack
/// (`[DirtyDiff, RepaintChain, SignalBacktrace]`), with the
/// [`workspace_divider`] gutter style.
fn build_core_split_view(
    subject: DevToolsSubject,
    outer_split_sizes: openapp_signals::Signal<Vec<f32>>,
    inner_split_sizes: openapp_signals::Signal<Vec<f32>>,
    flame_or_frames: openapp_signals::Signal<usize>,
    active_group: openapp_signals::Signal<usize>,
) -> Splitter {
    let inner_trailing_stack = Splitter::new_boxed(vec![
        Box::new(DirtyDiffPaneWidget::new()) as Box<dyn Widget>,
        Box::new(RepaintChainPaneWidget::new()) as Box<dyn Widget>,
        Box::new(SignalBacktracePane::new()) as Box<dyn Widget>,
    ])
    .orientation(Orientation::Vertical)
    .sizes(inner_split_sizes)
    .divider_style(workspace_divider());
    Splitter::new_boxed(vec![
        // du-04 — the left slot is a `PerformanceLeftSlot` that swaps
        // `FrameFlameGraphPane` ⇄ `FramePane` on `flame_or_frames` through the
        // SAME structural-child path du-03 established for workspaces. With
        // `flame_or_frames == VIEW_FLAME` (the default) the slot mounts the
        // flame graph, byte-identical to the pre-du-04 direct child.
        Box::new(PerformanceLeftSlot::new(
            subject,
            flame_or_frames,
            active_group,
        )) as Box<dyn Widget>,
        Box::new(inner_trailing_stack) as Box<dyn Widget>,
    ])
    .orientation(Orientation::Horizontal)
    .sizes(outer_split_sizes)
    .divider_style(workspace_divider())
}

// ─── Performance left slot — [Flame | Frames] structural swap (du-04) ───────

/// The Performance workspace's LEFT slot: a structural container that mounts
/// EITHER [`FrameFlameGraphPane`] (`flame_or_frames == VIEW_FLAME`, the default
/// — byte-identical to a direct child) OR the
/// [`FramePane`] (`VIEW_FRAMES`), swapping through the SAME
/// `children()`/`structural_placement`-gated path the shell uses for whole
/// workspaces. The `[Flame|Frames]` header switch (painted by whichever pane is
/// mounted) and Cmd+9 both write the shared `flame_or_frames` [`Signal`].
///
/// While the Frames view is the mounted pane AND Performance is the active
/// workspace, the slot turns the bridge's per-frame `FrameReports` demand ON
/// (so the ring fills); otherwise it turns it OFF — the "no cost while hidden"
/// contract. The demand is driven by a reactive `root_effect`
/// (reactive-by-design: a Signal change becomes a bridge request), NOT a paint
/// side effect.
struct PerformanceLeftSlot {
    /// `0` = Flame, `1` = Frames — shared with `DevToolsRoot` (Cmd+9) and the
    /// mounted pane's header switch.
    flame_or_frames: openapp_signals::Signal<usize>,
    flame_pending: Option<Box<dyn Widget>>,
    frames_pending: Option<Box<dyn Widget>>,
    flame_id: Option<WidgetId>,
    frames_id: Option<WidgetId>,
    /// The bridge-demand effect (kept alive for the slot's lifetime; dropping it
    /// disposes the effect). See [`Self::new`].
    _demand_effect: openapp_signals::EffectHandle,
}

impl PerformanceLeftSlot {
    fn new(
        subject: DevToolsSubject,
        flame_or_frames: openapp_signals::Signal<usize>,
        active_group: openapp_signals::Signal<usize>,
    ) -> Self {
        let flame: Box<dyn Widget> = Box::new(FrameFlameGraphPane::new());
        let frames: Box<dyn Widget> = Box::new(FramePane::new(flame_or_frames.clone()));

        // du-04 — drive the inspected window's `FrameReports` demand from the
        // DevTools window's OWN reactive state (never a subscription to an
        // inspected-window signal — ARCH §15.5): demand is ON exactly while the
        // Frames view is showing inside the active Performance workspace.
        let eff_group = active_group;
        let eff_view = flame_or_frames.clone();
        let demand_effect = openapp_signals::guarded_root_effect(move || {
            let enabled = eff_group.get() == GROUP_PERFORMANCE && eff_view.get() == VIEW_FRAMES;
            openapp_widget::devtools_bridge::request(
                openapp_widget::devtools_bridge::InspectRequest::FrameReports {
                    window: subject.inspected,
                    enabled,
                },
            );
        });

        Self {
            flame_or_frames,
            flame_pending: Some(flame),
            frames_pending: Some(frames),
            flame_id: None,
            frames_id: None,
            _demand_effect: demand_effect,
        }
    }

    /// The arena id of the currently-mounted pane (Flame vs Frames). `.get()`
    /// subscribes so a `flame_or_frames` flip re-solves the walk (the same
    /// idiom `DevToolsRoot::active_workspace_id` uses for the workspace swap).
    fn active_id(&self) -> Option<WidgetId> {
        if self.flame_or_frames.get() == VIEW_FRAMES {
            self.frames_id
        } else {
            self.flame_id
        }
    }
}

impl Renderable for PerformanceLeftSlot {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Transparent structural container: the mounted pane fills the slot and
        // paints its own card, so the Flame view is pixel-identical to the
        // pre-du-04 direct child (the flame-graph goldens stay valid).
    }
}

impl Widget for PerformanceLeftSlot {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "PerformanceLeftSlot"
    }

    /// BOTH panes, the inactive one placed hidden: a host reporting only the
    /// active pane would park the other where no geometry walk reaches it
    /// walk reaches it (`geometry::unreachable_invalidated`).
    fn children(&self, out: &mut Vec<WidgetId>) {
        let _ = self.active_id(); // subscribe: a flip re-solves the placement
        out.extend(self.flame_id);
        out.extend(self.frames_id);
    }

    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.active_id()?;
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }

    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        let active = self.active_id()?;
        let rect = openapp_geo::space::Rect::<openapp_geo::space::Local> {
            origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(0.0, 0.0),
            size: own_solved_size,
        };
        Some(openapp_widget::StructuralPlacement::new(
            self.flame_id
                .into_iter()
                .chain(self.frames_id)
                .map(|id| {
                    openapp_widget::StructuralChildPlacement::new(id, rect)
                        .with_hidden(id != active)
                })
                .collect(),
        ))
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(flame) = self.flame_pending.take() {
            let (id, _) = arena.insert_dyn(flame);
            self.flame_id = Some(id);
        }
        if let Some(frames) = self.frames_pending.take() {
            let (id, _) = arena.insert_dyn(frames);
            self.frames_id = Some(id);
        }
    }

    fn accessibility(&self) -> Option<AccessibilityNode> {
        None
    }
}

/// Signals workspace — `split_view(SignalGraph, SignalBacktrace)` vertical.
fn build_signals_ws(
    subject: DevToolsSubject,
    active_group: openapp_signals::Signal<usize>,
) -> Splitter {
    let enabled = openapp_signals::derived(move || active_group.get() == GROUP_SIGNALS);
    Splitter::new_boxed(vec![
        (SignalGraphPaneWidget::new(subject.inspected, enabled)).into_boxed_widget(),
        (SignalBacktracePane::new()).into_boxed_widget(),
    ])
    .orientation(Orientation::Vertical)
    .sizes(openapp_signals::Signal::new(vec![0.5, 1.0 - (0.5)]))
    .divider_style(workspace_divider())
}

/// Input workspace — a one-row record/replay toolbar over
/// `split_view(EventLog, split_view(HitTest, HitTestReplay))`. `orientation` is
/// Horizontal for the wide layout, Vertical for the narrow stack. The three
/// control Signals are shared with the shell's request-emitting effects + the
/// keyboard map (Cmd+R / Shift+Cmd+R / Cmd+.).
fn build_input_ws(
    orientation: Orientation,
    record_armed: openapp_signals::Signal<bool>,
    replay_seq: openapp_signals::Signal<u64>,
    stop_seq: openapp_signals::Signal<u64>,
    selection: &crate::inner::panes_widget::EventLogSelection,
) -> RecordReplayToolbar {
    RecordReplayToolbar::new(record_armed, replay_seq, stop_seq, orientation, selection)
}

/// The scope-local effects that turn the Input workspace's three
/// control Signals into [`devtools_bridge`] requests targeting the
/// explicitly declared inspected window. Reactive-by-design: the
/// controls (the Record switch + the Replay/Stop chips) + the keyboard map only
/// WRITE the Signals; these effects READ them and PUSH the requests. Kept alive
/// on [`DevToolsRoot`] for the shell's life.
fn build_input_effects(
    subject: DevToolsSubject,
    record_armed: &openapp_signals::Signal<bool>,
    replay_seq: &openapp_signals::Signal<u64>,
    stop_seq: &openapp_signals::Signal<u64>,
) -> Vec<openapp_signals::EffectHandle> {
    use openapp_widget::devtools_bridge::{self, InspectRequest};
    let window = subject.inspected;
    let mut effects = Vec::new();

    // Record arm/disarm → Record { start }. Armed writes a default cwd path;
    // disarmed stops + writes.
    {
        let armed = record_armed.clone();
        effects.push(openapp_signals::guarded_root_effect(move || {
            let start = if armed.get() {
                // The name is painted (the Record toolbar): read the wall clock
                // through the platform door the headless harness pins (w5-68).
                let ts = openapp_platform::clock::system_now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let path = std::env::current_dir()
                    .unwrap_or_default()
                    .join(format!("devtools-input-{ts}.trace"));
                Some(path)
            } else {
                None
            };
            devtools_bridge::request(InspectRequest::Record { window, start });
        }));
    }

    // "Replay last" bump → Replay { last_trace }. Skips the initial value (0)
    // and no-ops when nothing has been recorded yet.
    {
        let seq = replay_seq.clone();
        effects.push(openapp_signals::guarded_root_effect(move || {
            if seq.get() == 0 {
                return;
            }
            if let Some(trace) = devtools_bridge::last_trace() {
                devtools_bridge::request(InspectRequest::Replay { window, trace });
            }
        }));
    }

    // "Stop" bump → Replay { empty } (stops any in-flight replay). Skips 0.
    {
        let seq = stop_seq.clone();
        effects.push(openapp_signals::guarded_root_effect(move || {
            if seq.get() == 0 {
                return;
            }
            devtools_bridge::request(InspectRequest::Replay {
                window,
                trace: openapp_platform::input_trace::InputTrace {
                    window: openapp_geo::Size {
                        width: 0.0,
                        height: 0.0,
                    },
                    scale: 1.0,
                    steps: Vec::new(),
                },
            });
        }));
    }

    effects
}

/// Environment workspace — `split_view(EnvironmentPane, split_view(FaultPane,
/// ShortcutPane))`: the LEADING pane holds the live framework-seam toggles; the
/// trailing slot splits across the other axis into the live fault-injection
/// knobs and the shortcut-routing read-out. `orientation` flips for the narrow
/// stack, and the trailing split always takes the cross axis, so each pane
/// keeps half of one dimension instead of a third of the window.
fn build_environment_ws(
    subject: DevToolsSubject,
    orientation: openapp_signals::ReadSignal<Orientation>,
) -> Splitter {
    let cross = {
        let orientation = orientation.clone();
        openapp_signals::derived(move || match orientation.get() {
            Orientation::Horizontal => Orientation::Vertical,
            Orientation::Vertical => Orientation::Horizontal,
        })
    };
    let trailing = Splitter::new_boxed(vec![
        (FaultPane::new(subject.inspected)).into_boxed_widget(),
        (ShortcutPane::new(subject.inspected)).into_boxed_widget(),
    ])
    .orientation(cross)
    .sizes(openapp_signals::Signal::new(vec![0.5, 1.0 - (0.5)]))
    .divider_style(workspace_divider());
    Splitter::new_boxed(vec![
        (EnvironmentPane::new(subject.inspected)).into_boxed_widget(),
        trailing.into_boxed_widget(),
    ])
    .orientation(orientation)
    .sizes(openapp_signals::Signal::new(vec![0.5, 1.0 - (0.5)]))
    .divider_style(workspace_divider())
}

/// Accessibility workspace — `split_view(AxTreePane, AxInspectorPane)`.
/// The two panes SHARE one `selection` Signal (the tree writes it on
/// click / Up-Down; the inspector reads it); the tree gates its AX-snapshot
/// demand on `active_group`. `orientation` flips to Vertical for the narrow
/// stack. Both panes receive the same inspected subject.
fn build_accessibility_ws(
    subject: DevToolsSubject,
    orientation: Orientation,
    active_group: openapp_signals::Signal<usize>,
    state: &AxPaneState,
) -> Splitter {
    let (tree, inspector) = accessibility_panes_sharing(state, active_group, subject.inspected);
    Splitter::new_boxed(vec![
        (tree).into_boxed_widget(),
        (inspector).into_boxed_widget(),
    ])
    .orientation(orientation)
    .sizes(openapp_signals::Signal::new(vec![0.42, 1.0 - (0.42)]))
    .divider_style(workspace_divider())
}

// ─── DevToolsRoot ───────────────────────────────────────────────────────────

/// DevTools window root — the Graphite Rail shell.
///
/// The root widget of the DevTools window. It paints the 24 px
/// status bar (event count, the five overlay toggle chips, the Cmd+K hint) and
/// the left rail of five tool groups — Performance, Signals, Input, Environment,
/// Accessibility — and mounts exactly ONE workspace subtree at a time in the
/// region beside the rail. Performance is the only multi-pane workspace: it
/// keeps the four co-resident core panes through
/// `build_core_split_view`. Panes read the trace ring and the
/// [`openapp_widget::devtools_bridge`] snapshots, never the inspected window's
/// widget state, so the window cannot feed back into what it inspects.
///
/// Construct it with `DevToolsRoot::new`, or boxed for arena insertion with
/// [`build_devtools_root_widget`] (the shape the per-window body factory wants).
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct DevToolsRoot {
    subject: DevToolsSubject,
    /// The active rail group / workspace (`0..5`).
    active_group: openapp_signals::Signal<usize>,
    /// The emphasized core pane in the Performance workspace (Cmd+1..4).
    active_tab: openapp_signals::Signal<usize>,
    /// The Performance left slot's `[Flame | Frames]` view selector
    /// (`0` = Flame, `1` = Frames). Cmd+9 toggles it; the mounted pane's header
    /// switch writes it too. Shared (same cell) with the `PerformanceLeftSlot`.
    flame_or_frames: openapp_signals::Signal<usize>,
    /// Last-painted bounds (window-local logical px), recorded by `paint` and
    /// read by `handle` (rail / chip hit-test) and by the variant selectors.
    geometry_bounds: openapp_widget::GeometryBounds,
    /// The press target latched on `MouseDown`, consumed on the matching
    /// `MouseUp` (press/release click, deduped across dispatch phases).
    press_latch: std::cell::Cell<Option<PressTarget>>,

    /// Core `Splitter` sizing weights — kept as field-held Signals so a gutter
    /// drag persists across a rebuild (Entry-29-R4 persistence residual).
    #[cfg(any(test, feature = "__test-support"))]
    outer_split_sizes: openapp_signals::Signal<Vec<f32>>,
    #[cfg(any(test, feature = "__test-support"))]
    inner_split_sizes: openapp_signals::Signal<Vec<f32>>,

    /// The workspace subtrees, built pre-registration and drained into the
    /// arena by `register_children`. Index by group; Input/Accessibility hold a
    /// (wide, narrow) pair.
    workspaces_pending: Option<WorkspacePending>,
    /// Arena ids of the registered workspace roots.
    workspace_ids: WorkspaceIds,

    /// Primary pane ids for keyboard focus (Cmd+6/7/8), resolved after
    /// registration. Input panes are per-variant (wide/narrow).
    event_log_ids: (Option<WidgetId>, Option<WidgetId>),
    hit_test_ids: (Option<WidgetId>, Option<WidgetId>),
    signal_graph_id: Option<WidgetId>,

    /// What the status-bar count reads reactively: the ring-growth
    /// publication (the shell repaints when the inspected app's ring grows,
    /// even when the wake reached only the window's root scope) and the
    /// Event Log's pointer-motion setting (the count is the log's projection,
    /// so it follows the toggle).
    count_epoch: std::rc::Rc<crate::inner::window::TraceEpochPublication>,
    count_motion: std::rc::Rc<crate::inner::event_log_view::EventLogSetting>,

    /// The Cmd+K command palette (a zero-size overlay child).
    palette_pending: Option<Box<dyn Widget>>,
    palette_id: Option<WidgetId>,
    /// The palette's visibility (also toggled by the Cmd+K shortcut binding).
    palette_visible: openapp_signals::Signal<bool>,

    /// The Input workspace's record/replay control Signals, shared with
    /// the toolbar chips: `record_armed` (Cmd+R toggles), `replay_seq` bumped by
    /// "Replay last" (Shift+Cmd+R), `stop_seq` bumped by "Stop" (Cmd+.).
    record_armed: openapp_signals::Signal<bool>,
    replay_seq: openapp_signals::Signal<u64>,
    stop_seq: openapp_signals::Signal<u64>,
    /// The scope-local effects that turn the three control Signals into
    /// bridge requests (kept alive for the shell's life).
    _input_effects: Vec<openapp_signals::EffectHandle>,
}

/// A pressable chrome target (rail row / overlay chip / Cmd+K hint).
#[derive(Clone, Copy, PartialEq, Eq)]
enum PressTarget {
    RailGroup(usize),
    OverlayChip(usize),
    CmdK,
}

/// The workspace subtrees before arena registration.
struct WorkspacePending {
    performance: Box<dyn Widget>,
    signals: Box<dyn Widget>,
    input_wide: Box<dyn Widget>,
    input_narrow: Box<dyn Widget>,
    environment: Box<dyn Widget>,
    accessibility_wide: Box<dyn Widget>,
    accessibility_narrow: Box<dyn Widget>,
}

/// Arena ids of the registered workspace roots.
#[derive(Default)]
struct WorkspaceIds {
    performance: Option<WidgetId>,
    signals: Option<WidgetId>,
    input_wide: Option<WidgetId>,
    input_narrow: Option<WidgetId>,
    environment: Option<WidgetId>,
    accessibility_wide: Option<WidgetId>,
    accessibility_narrow: Option<WidgetId>,
}

impl WorkspaceIds {
    /// Every registered workspace, in a fixed order.
    fn all(&self) -> impl Iterator<Item = WidgetId> {
        [
            self.performance,
            self.signals,
            self.input_wide,
            self.input_narrow,
            self.environment,
            self.accessibility_wide,
            self.accessibility_narrow,
        ]
        .into_iter()
        .flatten()
    }
}

impl DevToolsRoot {
    /// Project a committed paint observation through this mounted owner's frame.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn native_committed_point_for_test(
        &self,
        frame: &openapp_widget::Frame<'_>,
        point: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) -> Option<openapp_geo::space::Point<openapp_geo::space::Window>> {
        self.geometry_bounds.get()?;
        self.geometry_bounds
            .to_window(frame, self.geometry_bounds.to_local(point))
    }

    /// A DevTools shell for a test fixture that needs the concrete root (its
    /// signals, its geometry) — test builds only. Mount it through
    /// [`with_instrument_palette`] (or in the framework-chrome window): a shell
    /// painted outside the palette fails the palette paint check.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn new_for_test(
        inspected: openapp_platform::WindowId,
        tool: openapp_platform::WindowId,
    ) -> Self {
        Self::new(DevToolsSubject { inspected, tool })
    }

    /// Construct a new DevToolsRoot with all five workspaces + the Cmd+K
    /// palette built (registered lazily by `register_children`).
    #[cfg_attr(debug_assertions, inline(never))]
    fn new(subject: DevToolsSubject) -> Self {
        // Mint `active_group` up front so the SAME cell is both the field AND
        // the palette's jump target.
        let selection = if crate::devtools_opened_window_id().is_some() {
            SESSION_SELECTION.with(std::cell::Cell::get)
        } else {
            (GROUP_PERFORMANCE, FRAME_FLAME_GRAPH_TAB_INDEX)
        };
        let active_group = openapp_signals::Signal::new(selection.0);
        let outer_split_sizes = openapp_signals::Signal::new(vec![0.45, 0.55]);
        let inner_split_sizes = openapp_signals::Signal::new(vec![1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0]);
        // du-04 — the shared [Flame | Frames] selector; Flame is the default so
        // the Performance workspace opens on the flame graph (goldens unchanged).
        let flame_or_frames = openapp_signals::Signal::new(VIEW_FLAME);

        let performance: Box<dyn Widget> = Box::new(build_core_split_view(
            subject,
            outer_split_sizes.clone(),
            inner_split_sizes.clone(),
            flame_or_frames.clone(),
            active_group.clone(),
        ));
        let signals: Box<dyn Widget> = Box::new(build_signals_ws(subject, active_group.clone()));
        // du-07 — the Input workspace's record/replay control Signals, shared by
        // BOTH orientation variants (so a keyboard/chip flip is reflected in
        // whichever variant is mounted) + the shell's request-emitting effects.
        let record_armed = openapp_signals::Signal::new(false);
        let replay_seq = openapp_signals::Signal::new(0u64);
        let stop_seq = openapp_signals::Signal::new(0u64);
        // D-03 — both orientations' Event Logs share the selected rows.
        let event_selection = crate::inner::panes_widget::EventLogSelection::new();
        let input_wide: Box<dyn Widget> = Box::new(build_input_ws(
            Orientation::Horizontal,
            record_armed.clone(),
            replay_seq.clone(),
            stop_seq.clone(),
            &event_selection,
        ));
        let input_narrow: Box<dyn Widget> = Box::new(build_input_ws(
            Orientation::Vertical,
            record_armed.clone(),
            replay_seq.clone(),
            stop_seq.clone(),
            &event_selection,
        ));
        let input_effects = build_input_effects(subject, &record_armed, &replay_seq, &stop_seq);
        let geometry_bounds = openapp_widget::GeometryBounds::default();
        let environment_bounds = geometry_bounds.clone();
        let environment = build_environment_ws(
            subject,
            openapp_signals::derived(move || {
                if environment_bounds
                    .get()
                    .is_some_and(|rect| is_narrow(rect.size.width))
                {
                    Orientation::Vertical
                } else {
                    Orientation::Horizontal
                }
            }),
        )
        .into_boxed_widget();
        // D-12 — the wide and narrow pairs share the selected and collapsed
        // nodes, so a resize across the breakpoint keeps them.
        let ax_state = AxPaneState::new();
        let accessibility_wide: Box<dyn Widget> = Box::new(build_accessibility_ws(
            subject,
            Orientation::Horizontal,
            active_group.clone(),
            &ax_state,
        ));
        let accessibility_narrow: Box<dyn Widget> = Box::new(build_accessibility_ws(
            subject,
            Orientation::Vertical,
            active_group.clone(),
            &ax_state,
        ));

        // Cmd+K discovery palette: a zero-size overlay wrapper. Its activated
        // event jumps to the owning workspace; the palette closes itself
        // before delivering the queued event.
        // Cmd+K is toggled by DevToolsRoot::handle_key writing `palette_visible`
        // (a focused-root chord); the `command_palette` wrapper mounts / unmounts
        // its Popup body from that Signal in its layout reconcile. We deliberately
        // do NOT use `shortcut_palette` (its Tier-3c global binding does not fire
        // through the headless dispatch path and would double-toggle against the
        // focused-root chord).
        let palette_visible = openapp_signals::Signal::new(false);
        let jump_group = active_group.clone();
        let palette: CommandPalette<PaletteTool> = command_palette(palette_visible.clone())
            .items(openapp_signals::Signal::new(palette_tools()))
            .placeholder("Search tools…");
        palette.activated().listen(move |tool: &PaletteTool| {
            select_session_group(&jump_group, tool.group);
        });
        let palette_pending: Box<dyn Widget> = Box::new(palette);

        Self {
            subject,
            active_group,
            active_tab: openapp_signals::Signal::new(selection.1),
            flame_or_frames,
            geometry_bounds,
            press_latch: std::cell::Cell::new(None),
            #[cfg(any(test, feature = "__test-support"))]
            outer_split_sizes,
            #[cfg(any(test, feature = "__test-support"))]
            inner_split_sizes,
            workspaces_pending: Some(WorkspacePending {
                performance,
                signals,
                input_wide,
                input_narrow,
                environment,
                accessibility_wide,
                accessibility_narrow,
            }),
            workspace_ids: WorkspaceIds::default(),
            event_log_ids: (None, None),
            hit_test_ids: (None, None),
            signal_graph_id: None,
            count_epoch: crate::inner::window::trace_epoch_publication(),
            count_motion: crate::inner::event_log_view::event_log_setting(),
            palette_pending: Some(palette_pending),
            palette_id: None,
            palette_visible,
            record_armed,
            replay_seq,
            stop_seq,
            _input_effects: input_effects,
        }
    }

    /// Core OUTER `Splitter` sizing Signal (__test-support — persistence witness).
    #[doc(hidden)]
    #[must_use]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn outer_split_sizes_for_test(&self) -> openapp_signals::ReadSignal<Vec<f32>> {
        self.outer_split_sizes.read_only()
    }

    /// **Test-support writer** for the outer split weights —
    /// stands in for the conserved gutter drag the Splitter writes.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn set_outer_split_sizes_for_test(&self, sizes: Vec<f32>) {
        self.outer_split_sizes.set(sizes);
    }

    /// Core INNER `Splitter` sizing Signal (__test-support — persistence witness).
    #[doc(hidden)]
    #[must_use]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn inner_split_sizes_for_test(&self) -> openapp_signals::ReadSignal<Vec<f32>> {
        self.inner_split_sizes.read_only()
    }

    /// **Test-support writer** for the inner split weights —
    /// stands in for the conserved gutter drag the Splitter writes.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn set_inner_split_sizes_for_test(&self, sizes: Vec<f32>) {
        self.inner_split_sizes.set(sizes);
    }

    /// Rebuild the core `Splitter` reading the current field-held sizing Signals
    /// (__test-support — persistence witness).
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn rebuild_core_split_view_for_test(&self) -> openapp_widgets::Splitter {
        build_core_split_view(
            self.subject,
            self.outer_split_sizes.clone(),
            self.inner_split_sizes.clone(),
            self.flame_or_frames.clone(),
            self.active_group.clone(),
        )
    }

    /// The current `[Flame | Frames]` view index (`0` = Flame, `1` =
    /// Frames). The shell observable is the MOUNTED pane (see the
    /// witnesses' `find_by_type_name`); this getter is a convenience for the
    /// keyboard/switch paths + tests.
    #[must_use]
    pub fn flame_or_frames(&self) -> usize {
        self.flame_or_frames.get()
    }

    /// Toggle the Performance left slot between Flame and Frames (Cmd+9).
    /// Funnels the keyboard + palette paths through one place so the swap always
    /// lands a valid index.
    pub fn toggle_flame_or_frames(&self) {
        let next = if self.flame_or_frames.peek() == VIEW_FRAMES {
            VIEW_FLAME
        } else {
            VIEW_FRAMES
        };
        self.flame_or_frames.set(next);
    }

    /// Read the current active-tab (Performance core emphasis) index.
    #[must_use]
    pub fn active_tab(&self) -> usize {
        self.active_tab.get()
    }

    /// Set the active-tab index. Clamped to `0..CORE_PANE_COUNT`.
    #[track_caller]
    #[cfg_attr(debug_assertions, inline(never))]
    pub fn set_active_tab(&self, idx: usize) {
        if idx < CORE_PANE_COUNT {
            self.active_tab.set(idx);
            if crate::devtools_opened_window_id().is_some() {
                SESSION_SELECTION.with(|selection| selection.set((self.active_group.get(), idx)));
            }
        }
    }

    /// Switch to rail group `idx` (`0..5`). Out-of-range is ignored. The rail
    /// click / keyboard / palette paths funnel through this so the workspace
    /// swap always clamps to a valid group. (No public `active_group` getter:
    /// the shell's observable is the MOUNTED workspace, not the index — see the
    /// workspace witness, which asserts `find_by_type_name`, never the index.)
    #[track_caller]
    pub fn set_active_group(&self, idx: usize) {
        select_session_group(&self.active_group, idx);
    }

    /// The active workspace root id for the current group + last-painted width
    /// (the width-flipping workspaces pick their wide/narrow variant here).
    fn active_workspace_id(&self, width: f32) -> Option<WidgetId> {
        let narrow = is_narrow(width);
        match self.active_group.get() {
            GROUP_PERFORMANCE => self.workspace_ids.performance,
            GROUP_SIGNALS => self.workspace_ids.signals,
            GROUP_INPUT => {
                if narrow {
                    self.workspace_ids.input_narrow
                } else {
                    self.workspace_ids.input_wide
                }
            }
            GROUP_ENVIRONMENT => self.workspace_ids.environment,
            GROUP_ACCESSIBILITY => {
                if narrow {
                    self.workspace_ids.accessibility_narrow
                } else {
                    self.workspace_ids.accessibility_wide
                }
            }
            _ => self.workspace_ids.performance,
        }
    }

    /// Resolve a window-local point to the pressable chrome target under it.
    fn press_target_at(
        &self,
        pos: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) -> Option<PressTarget> {
        let bounds = self.geometry_bounds.local()?;
        let pos = self.geometry_bounds.to_local(pos);
        if let Some(group) = rail_group_at(bounds, pos) {
            return Some(PressTarget::RailGroup(group));
        }
        for i in 0..OverlayChip::ALL.len() {
            if (overlay_chip_rect(bounds, i)).contains(pos) {
                return Some(PressTarget::OverlayChip(i));
            }
        }
        if (cmdk_chip_rect(bounds)).contains(pos) {
            return Some(PressTarget::CmdK);
        }
        None
    }

    /// Perform the click action for a pressed chrome target (called once, on the
    /// matching release).
    fn activate_press_target(&self, target: PressTarget) {
        match target {
            PressTarget::RailGroup(g) => self.set_active_group(g),
            PressTarget::OverlayChip(i) => OverlayChip::ALL[i].toggle(self.subject.inspected),
            PressTarget::CmdK => self.palette_visible.set(!self.palette_visible.peek()),
        }
    }

    /// Request focus for the primary pane owning `group` (Cmd+6/7/8): EventLog
    /// (Input), HitTest (Input), SignalGraph (Signals). No-op for the others.
    fn focus_primary(&self, ctx: &mut EventCtx<'_>, group: usize, hit_test: bool) {
        let narrow = is_narrow(
            self.geometry_bounds
                .local()
                .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG)
                .size
                .width,
        );
        let id = match group {
            GROUP_INPUT if hit_test => {
                if narrow {
                    self.hit_test_ids.1
                } else {
                    self.hit_test_ids.0
                }
            }
            GROUP_INPUT => {
                if narrow {
                    self.event_log_ids.1
                } else {
                    self.event_log_ids.0
                }
            }
            GROUP_SIGNALS => self.signal_graph_id,
            _ => None,
        };
        if let Some(id) = id {
            ctx.request_focus(WidgetHandle::<dyn Widget>::from_id(id));
        }
    }
}

impl Renderable for DevToolsRoot {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        #[cfg(any(test, feature = "__test-support"))]
        crate::inner::chrome_fallback::assert_paints_in_instrument_palette(ctx);

        // Window ground.
        ctx.painter.fill_rrect(bounds, 0.0, &Paint::Solid(dp::BG));

        self.paint_status_bar(ctx, bounds);
        self.paint_rail(ctx, bounds);

        // The active workspace + the palette paint through the runtime's
        // recursive walk (children()); nothing further to paint directly.
    }
}

impl DevToolsRoot {
    fn paint_status_bar(&self, ctx: &mut PaintCtx<'_>, bounds: Rect<Committed>) {
        let bar = status_bar_rect(bounds);
        ctx.painter
            .fill_rect(bar, &Paint::Solid(dp::SURFACE_ELEVATED));
        // Bottom hairline.
        ctx.painter.fill_rect(
            Rect {
                origin: Point::new(bar.origin.x, bar.origin.y + STATUS_HEIGHT - 1.0),
                size: Size {
                    width: bar.size.width,
                    height: 1.0,
                },
            },
            &Paint::Solid(dp::HAIRLINE_STRONG),
        );

        // LEFT — wordmark + event count.
        let wordmark = LaidOutParagraph::from_simple_string_weighted(
            "DevTools",
            STATUS_FONT_SIZE,
            dp::TEXT_PRIMARY,
            FontWeight::SemiBold,
            crate::inner::DEVTOOLS_TEXT_DIRECTION,
        );
        let mark_x = bar.origin.x + 10.0;
        let mark_y = bar.origin.y + 5.0;
        ctx.painter
            .draw_paragraph(&wordmark, Point::new(mark_x, mark_y));
        // D-05 — the Event Log's own projection (and pointer-motion choice),
        // read tracked: a ring growth or a toggle repaints the count.
        let _ = self.count_epoch.get();
        let _ = self.count_motion.shown();
        let event_count = crate::current_subscriber_inspected_event_count();
        let count_text = format!("· {event_count} events");
        let count_para = LaidOutParagraph::from_simple_string(
            &count_text,
            12.0,
            dp::TEXT_SECONDARY,
            crate::inner::DEVTOOLS_TEXT_DIRECTION,
        );
        ctx.painter
            .draw_paragraph(&count_para, Point::new(mark_x + 72.0, mark_y + 1.0));

        // du-09 — the ARMED chip: lit (a `WARN` fill) while any fault is armed
        // on the inspected window, so the perturbed state is visible from every
        // workspace, not only the Environment one. Reads the bridge's `Copy`
        // fault snapshot (never the inspected reactive graph, ARCH §15.5).
        if openapp_widget::devtools_bridge::armed_faults().is_armed() {
            let chip = Rect {
                origin: Point::new(
                    mark_x + 72.0 + 88.0,
                    bar.origin.y + (bar.size.height - CHIP_HEIGHT) * 0.5,
                ),
                size: Size {
                    width: 64.0,
                    height: CHIP_HEIGHT,
                },
            };
            ctx.painter.fill_rrect(chip, 6.0, &Paint::Solid(dp::WARN));
            let para = LaidOutParagraph::from_simple_string(
                "⚠ armed",
                11.0,
                dp::BG,
                crate::inner::DEVTOOLS_TEXT_DIRECTION,
            );
            ctx.painter.draw_paragraph(
                &para,
                Point::new(
                    chip.origin.x + 8.0,
                    chip.origin.y + (chip.size.height - para.height()).max(0.0) * 0.5,
                ),
            );
        }

        // RIGHT — the five overlay chips + a Cmd+K hint.
        for (i, chip) in OverlayChip::ALL.iter().enumerate() {
            let r = overlay_chip_rect(bounds, i);
            pane_kit::paint_chip(ctx, r, chip.enabled());
            crate::inner::pane_kit::chip_label(ctx, r, chip.label(), dp::TEXT_PRIMARY);
        }
        let cmdk = cmdk_chip_rect(bounds);
        pane_kit::paint_chip(ctx, cmdk, self.palette_visible.get());
        crate::inner::pane_kit::chip_label(ctx, cmdk, "⌘K", dp::TEXT_PRIMARY);
    }

    fn paint_rail(&self, ctx: &mut PaintCtx<'_>, bounds: Rect<Committed>) {
        let rail = rail_rect(bounds);
        let narrow = is_narrow(bounds.size.width);
        // Column fill.
        ctx.painter.fill_rect(rail, &Paint::Solid(dp::RAIL));
        // Right edge hairline.
        ctx.painter.fill_rect(
            Rect {
                origin: Point::new(rail.origin.x + rail.size.width - 1.0, rail.origin.y),
                size: Size {
                    width: 1.0,
                    height: rail.size.height,
                },
            },
            &Paint::Solid(dp::HAIRLINE_STRONG),
        );

        let active = self.active_group.get();
        for (i, label) in GROUP_LABELS.iter().enumerate() {
            let row = rail_row_rect(bounds, i);
            if i == active {
                // Active-row wash + 2px flush-left ACCENT bar.
                ctx.painter.fill_rect(row, &Paint::Solid(dp::ACCENT_MUTED));
                ctx.painter.fill_rect(
                    Rect {
                        origin: row.origin,
                        size: Size {
                            width: 2.0,
                            height: row.size.height,
                        },
                    },
                    &Paint::Solid(dp::ACCENT),
                );
            }
            // du-10 (V4) — a DISTINCT 16px group glyph per workspace. Active
            // rows lift to
            // TEXT_PRIMARY; the label rides beside it at the wide rail.
            let icon_color = if i == active {
                dp::TEXT_PRIMARY
            } else {
                dp::TEXT_SECONDARY
            };
            let icon = Rect {
                origin: Point::new(
                    row.origin.x + 14.0,
                    row.origin.y + (RAIL_ROW_HEIGHT - 16.0) * 0.5,
                ),
                size: Size {
                    width: 16.0,
                    height: 16.0,
                },
            };
            paint_group_glyph(ctx, icon, i, icon_color);
            if !narrow {
                let text_color = if i == active {
                    dp::TEXT_PRIMARY
                } else {
                    dp::TEXT_SECONDARY
                };
                let para = LaidOutParagraph::from_simple_string(
                    label,
                    13.0,
                    text_color,
                    crate::inner::DEVTOOLS_TEXT_DIRECTION,
                );
                ctx.painter.draw_paragraph(
                    &para,
                    Point::new(
                        icon.origin.x + 16.0 + 8.0,
                        row.origin.y + (RAIL_ROW_HEIGHT - para.height()) * 0.5,
                    ),
                );
            }
        }

        // Foot strip — the leak-sentinel projection (retired pane → rail foot).
        self.paint_rail_foot(ctx, rail, narrow);
    }

    fn paint_rail_foot(&self, ctx: &mut PaintCtx<'_>, rail: Rect<Committed>, narrow: bool) {
        let foot = Rect {
            origin: Point::new(
                rail.origin.x,
                rail.origin.y + rail.size.height - RAIL_FOOT_HEIGHT,
            ),
            size: Size {
                width: rail.size.width,
                height: RAIL_FOOT_HEIGHT,
            },
        };
        // Top hairline.
        ctx.painter.fill_rect(
            Rect {
                origin: foot.origin,
                size: Size {
                    width: foot.size.width,
                    height: 1.0,
                },
            },
            &Paint::Solid(dp::HAIRLINE),
        );
        let leaks = leak_count();
        let dot_color = if leaks == 0 { dp::SUCCESS } else { dp::DANGER };
        let cy = foot.origin.y + foot.size.height * 0.5;
        ctx.painter.fill_circle(
            Point::new(foot.origin.x + 14.0, cy),
            4.0,
            &Paint::Solid(dot_color),
        );
        if !narrow {
            let text = format!("Leak {leaks}");
            let para = LaidOutParagraph::from_simple_string(
                &text,
                12.0,
                dp::TEXT_SECONDARY,
                crate::inner::DEVTOOLS_TEXT_DIRECTION,
            );
            ctx.painter.draw_paragraph(
                &para,
                Point::new(foot.origin.x + 26.0, cy - para.height() * 0.5),
            );
        }
    }
}

impl DevToolsRoot {
    fn apply_ax_item(&self, key: u64, action: openapp_widget::AxItemAction) {
        if action == openapp_widget::AxItemAction::Click && key < GROUP_COUNT as u64 {
            self.set_active_group(key as usize);
        }
    }
}

impl Widget for DevToolsRoot {
    fn mount(&self, ctx: &openapp_widget::MountCtx<'_>) {
        if let Some(actual) = ctx.arena().owning_window_raw() {
            assert_eq!(
                actual,
                self.subject.tool.raw().get(),
                "DevTools subject {:?}: tool mounted in wrong window {actual}",
                self.subject
            );
        }
    }
    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        let openapp_widget::AxActionTarget::Item(key) = target else {
            return openapp_widget::AxActionTable::default();
        };
        openapp_widget::AxActionTable::default()
            .click(move |_ctx| self.apply_ax_item(key, openapp_widget::AxItemAction::Click))
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.geometry_bounds))
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        match event {
            // Press/release click (the Button idiom): a `MouseDown` on the root
            // reaches `handle` in more than one dispatch phase (capture +
            // bubble), so toggling on either edge alone double-fires. Latch the
            // press target on DOWN and act exactly ONCE on the matching UP —
            // duplicate phase invocations re-record the same latch / find it
            // already cleared, so the click fires once.
            UiEvent::MouseDown {
                button: MouseButton::Left,
                pos,
                ..
            } => {
                let target = self.press_target_at(*pos);
                self.press_latch.set(target);
                if target.is_some() {
                    EventResult::Handled
                } else {
                    EventResult::Ignored
                }
            }
            UiEvent::MouseUp {
                button: MouseButton::Left,
                pos,
                ..
            } => {
                let target = self.press_target_at(*pos);
                let latched = self.press_latch.take();
                if let (Some(t), Some(l)) = (target, latched) {
                    if t == l {
                        self.activate_press_target(t);
                        return EventResult::Handled;
                    }
                }
                EventResult::Ignored
            }
            UiEvent::KeyDown { key, modifiers, .. } => self.handle_key(ctx, key, modifiers),
            _ => EventResult::Ignored,
        }
    }

    fn is_focusable(&self) -> bool {
        true
    }

    /// Opt IN to Tab so the runtime delivers Ctrl+Tab / Ctrl+Shift+Tab
    /// (the group-cycle chords) to `handle` instead of consuming them for focus
    /// traversal. A plain Tab this widget ignores falls back to focus-cycle via
    /// the runtime's Tab opt-in fallback.
    fn wants_tab(&self) -> bool {
        true
    }

    fn type_name(&self) -> &'static str {
        "DevToolsRoot"
    }

    /// EVERY workspace, the inactive ones placed hidden: a
    /// host reporting only the active workspace would park the others where
    /// no geometry walk reaches them, and a switch invalidates the workspace it
    /// leaves in the same dispatch (`geometry::unreachable_invalidated`).
    fn children(&self, out: &mut Vec<WidgetId>) {
        let _ = self.active_group.get(); // subscribe: a switch re-solves
        out.extend(self.workspace_ids.all());
        if let Some(id) = self.palette_id {
            out.push(id);
        }
    }

    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.workspace_ids.all().next()?;
        Some(openapp_widget::TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }

    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        let ws = self.active_workspace_id(own_solved_size.width)?;
        let full = openapp_geo::space::Rect::<openapp_geo::space::Local> {
            origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(0.0, 0.0),
            size: own_solved_size,
        };
        let body_rect = compute_body_rect(full);
        let mut children: Vec<_> = self
            .workspace_ids
            .all()
            .map(|id| {
                openapp_widget::StructuralChildPlacement::new(id, body_rect).with_hidden(id != ws)
            })
            .collect();
        // The Cmd+K palette wrapper: placed FULL-WINDOW while open (so its layout
        // gets the real viewport to mount + centre the Popup body, and it
        // captures clicks modally), and ZERO-SIZE while closed (so it does not
        // shadow the workspace panes' own click targets — a full-window closed
        // wrapper would intercept every pane click). `paint` reads
        // `palette_visible` for the Cmd+K chip, so a flip re-solves this
        // placement. The press/release LATCH in `handle` dedupes the capture +
        // bubble invocations a modal full-window wrapper causes.
        if let Some(pid) = self.palette_id {
            let rect = if self.palette_visible.get() {
                full
            } else {
                openapp_geo::space::Rect::<openapp_geo::space::Local> {
                    origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(0.0, 0.0),
                    size: Size {
                        width: 0.0,
                        height: 0.0,
                    },
                }
            };
            children.push(openapp_widget::StructuralChildPlacement::new(pid, rect));
        }
        Some(openapp_widget::StructuralPlacement::new(children))
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(pending) = self.workspaces_pending.take() {
            let (perf, _) = arena.insert_dyn(pending.performance);
            let (signals, _) = arena.insert_dyn(pending.signals);
            let (input_wide, _) = arena.insert_dyn(pending.input_wide);
            let (input_narrow, _) = arena.insert_dyn(pending.input_narrow);
            let (environment, _) = arena.insert_dyn(pending.environment);
            let (a11y_wide, _) = arena.insert_dyn(pending.accessibility_wide);
            let (a11y_narrow, _) = arena.insert_dyn(pending.accessibility_narrow);
            self.workspace_ids = WorkspaceIds {
                performance: Some(perf),
                signals: Some(signals),
                input_wide: Some(input_wide),
                input_narrow: Some(input_narrow),
                environment: Some(environment),
                accessibility_wide: Some(a11y_wide),
                accessibility_narrow: Some(a11y_narrow),
            };
            // Resolve the primary-pane ids for keyboard focus (DFS by type).
            self.event_log_ids = (
                find_in_subtree(arena, input_wide, "EventLogPane"),
                find_in_subtree(arena, input_narrow, "EventLogPane"),
            );
            self.hit_test_ids = (
                find_in_subtree(arena, input_wide, "HitTestPaneWidget"),
                find_in_subtree(arena, input_narrow, "HitTestPaneWidget"),
            );
            self.signal_graph_id = find_in_subtree(arena, signals, "SignalGraphPaneWidget");
        }
        if let Some(palette) = self.palette_pending.take() {
            let (id, _) = arena.insert_dyn(palette);
            self.palette_id = Some(id);
        }
    }

    fn accessibility(&self) -> Option<AccessibilityNode> {
        Some(
            AccessibilityNode::new(openapp_widget::AxRole::Navigation)
                .with_name(Some("Developer tools workspaces".into())),
        )
    }

    fn accessibility_items(&self) -> Option<openapp_widget::AxItemCollection> {
        let bounds = self.geometry_bounds.local()?;
        let local = openapp_geo::space::Rect::<openapp_geo::space::Local> {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: bounds.size,
        };
        Some(openapp_widget::AxItemCollection::new(
            GROUP_COUNT,
            GROUP_LABELS
                .iter()
                .enumerate()
                .map(|(i, label)| {
                    let rect = rail_row_rect(local, i);
                    openapp_widget::AxItem::new(
                        i as u64,
                        i,
                        AccessibilityNode::new(openapp_widget::AxRole::Button)
                            .with_name(Some((*label).into()))
                            .with_state(
                                openapp_widget::AxState::default()
                                    .with_selected(self.active_group.get() == i),
                            ),
                    )
                    .with_rect(Some([
                        rect.origin.x,
                        rect.origin.y,
                        rect.size.width,
                        rect.size.height,
                    ]))
                })
                .collect(),
        ))
    }
}

impl DevToolsRoot {
    /// The DevTools keyboard map. Every chord is authored over the accelerator
    /// (Cmd on macOS, Ctrl on Windows and Linux), one contract on every host:
    /// accelerator+Shift+letter toggles an overlay or replays, accelerator+Alt
    /// +1..5 selects a workspace group, plain accelerator+key emphasises a pane
    /// or runs a tool. Branch order is Shift, then Alt, then plain.
    fn handle_key(&self, ctx: &mut EventCtx<'_>, key: &Key, modifiers: &Modifiers) -> EventResult {
        let accel = modifiers.accelerator || modifiers.cmd;

        // Ctrl+Tab / Ctrl+Shift+Tab cycle the five groups (no cmd).
        if let Key::Tab = key {
            if modifiers.ctrl {
                let cur = self.active_group.get();
                let next = if modifiers.shift {
                    (cur + GROUP_COUNT - 1) % GROUP_COUNT
                } else {
                    (cur + 1) % GROUP_COUNT
                };
                self.set_active_group(next);
                return EventResult::Handled;
            }
            return EventResult::Ignored;
        }

        if !accel {
            return EventResult::Ignored;
        }

        let Key::Character(c) = key else {
            return EventResult::Ignored;
        };
        let ch = c.to_lowercase();

        // Cmd+Shift+<letter> — overlay toggles (B/D/H/O/U). O = on-screen FPS,
        // U = Focus tab-order overlay.
        if modifiers.shift && !modifiers.alt {
            let toggled = match ch.as_str() {
                "b" => Some(OverlayChip::Bounds),
                "d" => Some(OverlayChip::Dirty),
                "h" => Some(OverlayChip::Hit),
                "o" => Some(OverlayChip::Fps),
                "u" => Some(OverlayChip::Focus),
                _ => None,
            };
            if let Some(chip) = toggled {
                chip.toggle(self.subject.inspected);
                return EventResult::Handled;
            }
            // Shift+Cmd+R — replay the last recorded trace (du-07): bump the
            // seq the shell's effect turns into a `Replay { last_trace }`.
            if ch == "r" {
                self.replay_seq.update(|n| *n += 1);
                return EventResult::Handled;
            }
            return EventResult::Ignored;
        }

        // Accelerator+Alt+1..5 — select the workspace group (⌘⌥1..5 on macOS,
        // Ctrl+Alt+1..5 on Windows and Linux). The chord is never the
        // accelerator alone plus Ctrl: off macOS the accelerator IS Ctrl, so a
        // Ctrl-keyed group branch would swallow every other DevTools chord.
        if modifiers.alt {
            if !modifiers.shift
                && let Some(digit) = ch.chars().next().and_then(|c| c.to_digit(10))
                && (1..=GROUP_COUNT as u32).contains(&digit)
            {
                self.set_active_group((digit as usize) - 1);
                return EventResult::Handled;
            }
            return EventResult::Ignored;
        }

        // Plain accelerator+<key>.
        if let Some(digit) = ch.chars().next().and_then(|c| c.to_digit(10)) {
            // Cmd+1..4 — emphasize a Performance core pane.
            if (1..=CORE_PANE_COUNT as u32).contains(&digit) {
                self.set_active_tab((digit as usize) - 1);
                return EventResult::Handled;
            }
            // Cmd+6/7/8 — switch to the owning workspace AND focus the pane.
            match digit {
                6 => {
                    self.set_active_group(GROUP_INPUT);
                    self.focus_primary(ctx, GROUP_INPUT, false);
                    return EventResult::Handled;
                }
                7 => {
                    self.set_active_group(GROUP_INPUT);
                    self.focus_primary(ctx, GROUP_INPUT, true);
                    return EventResult::Handled;
                }
                8 => {
                    self.set_active_group(GROUP_SIGNALS);
                    self.focus_primary(ctx, GROUP_SIGNALS, false);
                    return EventResult::Handled;
                }
                // Cmd+9 — toggle the Performance [Flame|Frames] switch, swapping
                // FrameFlameGraphPane ⇄ FramePane in the left slot (du-04). Also
                // ensure the Performance workspace is active so the swap is
                // visible.
                9 => {
                    self.set_active_group(GROUP_PERFORMANCE);
                    self.toggle_flame_or_frames();
                    return EventResult::Handled;
                }
                _ => {}
            }
            return EventResult::Ignored;
        }

        // Cmd+<letter> — workspace + record/replay shortcuts.
        match ch.as_str() {
            "e" => {
                self.set_active_group(GROUP_ENVIRONMENT);
                EventResult::Handled
            }
            // Cmd+K toggles the discovery palette (the `command_palette` wrapper
            // mounts / unmounts its Popup body from `palette_visible`).
            "k" => {
                self.palette_visible.set(!self.palette_visible.peek());
                EventResult::Handled
            }
            // Cmd+R — toggle live input recording (du-07); the shell's effect
            // turns the flip into a `Record { start }` request.
            "r" => {
                self.record_armed.set(!self.record_armed.peek());
                EventResult::Handled
            }
            // Cmd+. — stop any in-flight replay (du-07): bump the stop seq the
            // shell's effect turns into a `Replay { empty }`.
            "." => {
                self.stop_seq.update(|n| *n += 1);
                EventResult::Handled
            }
            _ => EventResult::Ignored,
        }
    }
}

/// Depth-first search for the first descendant of `root` (inclusive) whose
/// [`Widget::type_name`] is `name`.
fn find_in_subtree(arena: &WidgetArena, root: WidgetId, name: &str) -> Option<WidgetId> {
    let mut stack = vec![root];
    let mut kids = Vec::new();
    while let Some(cur) = stack.pop() {
        let Some(w) = arena.get(cur) else { continue };
        if w.type_name() == name {
            return Some(cur);
        }
        kids.clear();
        arena.structural_children(cur, &mut kids);
        stack.extend(kids.iter().rev().copied());
    }
    None
}

/// Count of leak-sentinel sites currently over threshold AND still holding live
/// cells (the rail foot's DANGER-dot condition).
fn leak_count() -> usize {
    openapp_signals::leak_sentinel::site_table()
        .iter()
        .filter(|r| r.warned && r.live_count > 0)
        .count()
}

/// Construct a fresh [`DevToolsRoot`] boxed for arena insertion.
///
/// This is the body `WidgetApp` mounts in the DevTools window when it opens on
/// Cmd+Shift+I — `install_devtools` registers it, so an app routes nothing
/// itself. It also mounts DevTools as an ordinary widget (a test's
/// main body, say).
/// Each call yields an independent shell with its own workspace, splitter and
/// selection signals, so opening DevTools twice never shares mutable state.
///
/// The shell is mounted through [`with_instrument_palette`]: the
/// instrument palette is a property of DevTools' content, so the shell reads
/// the same in any window, not only in the framework-chrome window.
///
/// # Panics
///
/// Outside an explicitly opened inspected / tool DevTools session: the shell reads that session.
#[must_use]
pub fn build_devtools_root_widget() -> Box<dyn Widget> {
    let subject = crate::inner::window::opened_subject()
        .expect("DevTools body requires an explicitly opened inspected/tool session");
    Box::new(with_instrument_palette(DevToolsRoot::new(subject)))
}

/// **The ONE door to DevTools' instrument palette.** Scopes `child`'s
/// whole subtree to [`openapp_style::Theme::devtools_graphite`], so DevTools'
/// stock widgets (a find field, a toggle, a segmented control) resolve from the
/// palette the tool paints with — in whatever window the content is mounted,
/// whatever the host's theme. Every DevTools mount goes through this door;
/// nothing else in DevTools calls `with_theme`.
pub fn with_instrument_palette(child: impl Widget) -> openapp_widgets::ThemeScope {
    openapp_widgets::with_theme(
        openapp_style::ThemeSpec::from_roles(openapp_style::Theme::devtools_graphite(), true),
        child,
    )
}
