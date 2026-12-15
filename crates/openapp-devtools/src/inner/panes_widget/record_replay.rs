//! [`RecordReplayToolbar`], the **Input** workspace root: a one-row
//! record/replay toolbar over the EventLog | HitTest(+Replay) split.
//!
//! # What it answers
//!
//! "Capture this live session for a bug report, then replay it." The harness
//! answers this in tests (`OPENAPP_RECORD_INPUT`, `HeadlessHarness::replay`);
//! this surfaces it LIVE. A `Record` chip (a value-bound [`switch`], AX-labelled
//! "Record", with a [`dp::DANGER`] dot while armed), the trace path (elided),
//! a step counter, and custom-painted "Replay" / "Stop" chips drive the
//! [`devtools_bridge`] `Record` / `Replay` requests through the shell's effects.
//!
//! # No feedback loop
//!
//! The toolbar owns its own control Signals (minted by [`DevToolsRoot`]) and
//! POLLS the bridge's published `recording()` / `replay_status()` snapshots in
//! `paint`; it never subscribes to an inspected-window signal. The
//! request-emitting effects live in [`DevToolsRoot`] (shared with the keyboard
//! map), reading the same Signals.
//!
//! # Composition
//!
//! A self-pinned `StructuralContainer` hosting two children: the Record
//! [`switch`] (top strip) and the EventLog | HitTest split (the rest). The
//! toolbar's own `paint` draws the strip chrome; `handle` hit-tests the Replay
//! / Stop chips.

use openapp_geo::space::{Committed, Point};
use openapp_geo::Size;
use openapp_paint::Paint;
use openapp_platform::UiEvent;
use openapp_signals::Signal;
use openapp_widget::Accessible as _;
use openapp_widget::{
    AccessibilityNode, EventCtx, EventResult, PaintCtx, Renderable, StructuralChildPlacement,
    StructuralPlacement, TaffyStyleContribution, Widget, WidgetArena, WidgetId,
};
use openapp_widgets::{switch, Orientation, Splitter};

use super::text_elide::elide_to_chars;
use super::{EventLogPane, HitTestPaneWidget, HitTestReplayPaneWidget};
use crate::inner::chrome_fallback::paint_chip;
use crate::inner::devtools_palette as dp;
use crate::inner::pane_kit;

/// The toolbar strip height (one row).
const STRIP_H: f32 = 30.0;
/// Right/left inset.
const INSET: f32 = pane_kit::INSET;
/// A transport chip's size.
const CHIP_W: f32 = 58.0;
const CHIP_H: f32 = 20.0;
/// Gap between the two transport chips.
const CHIP_GAP: f32 = 6.0;
/// The Record switch's reserved x (past the "REC" label + danger dot).
const SWITCH_X: f32 = INSET + 44.0;
/// The danger dot radius.
const DOT_R: f32 = 3.5;
/// Path label char budget.
const PATH_BUDGET: usize = 40;

/// Child slot indices (declaration order).
const C_RECORD_SWITCH: usize = 0;
const C_SPLIT: usize = 1;

/// DevTools Input workspace root — record/replay toolbar + EventLog|HitTest
/// split.
pub struct RecordReplayToolbar {
    /// The Record arm state (shared with the shell's effect + the keyboard map).
    record_armed: Signal<bool>,
    /// Bumped to request "replay last trace" (shared with Shift+Cmd+R).
    replay_seq: Signal<u64>,
    /// Bumped to request "stop replay" (shared with Cmd+.).
    stop_seq: Signal<u64>,

    /// Children before registration: `[record_switch, split]`.
    pending: Option<Vec<Box<dyn Widget>>>,
    /// Registered child ids (same order).
    child_ids: Vec<WidgetId>,
    /// Last-painted bounds (window-local logical px) for the chip hit-test.
    geometry_bounds: openapp_widget::GeometryBounds,
}

impl RecordReplayToolbar {
    /// Construct the Input workspace root. `orientation` flips the inner split
    /// to Vertical for the narrow window stack.
    ///
    /// Its Event Log reads `selection`, which the other orientation's
    /// workspace shares (a resize across the breakpoint keeps the selected
    /// rows).
    #[must_use]
    pub(crate) fn new(
        record_armed: Signal<bool>,
        replay_seq: Signal<u64>,
        stop_seq: Signal<u64>,
        orientation: Orientation,
        selection: &super::event_log::EventLogSelection,
    ) -> Self {
        // The Record control: a value-bound switch (reactive-by-design), AX
        // NAME "Record" so `find_by_label` + AT reach it; the pane paints the
        // "REC" caption + danger dot itself.
        let record_sw = switch(record_armed.clone()).accessibility_label("Record");

        // All three columns share one conserved model. The narrow view keeps
        // its orthogonal row/column grouping.
        let inner = if orientation == Orientation::Horizontal {
            Splitter::new_boxed(vec![
                EventLogPane::sharing(selection).into_boxed_widget(),
                HitTestPaneWidget::new().into_boxed_widget(),
                HitTestReplayPaneWidget::new().into_boxed_widget(),
            ])
            .sizes(Signal::new(vec![0.45, 0.275, 0.275]))
            .divider_style(crate::inner::window_widget::workspace_divider())
        } else {
            let hit = Splitter::new_boxed(vec![
                HitTestPaneWidget::new().into_boxed_widget(),
                HitTestReplayPaneWidget::new().into_boxed_widget(),
            ])
            .sizes(Signal::new(vec![0.5, 0.5]))
            .divider_style(crate::inner::window_widget::workspace_divider());
            Splitter::new_boxed(vec![
                EventLogPane::sharing(selection).into_boxed_widget(),
                hit.into_boxed_widget(),
            ])
            .orientation(orientation)
            .sizes(Signal::new(vec![0.45, 0.55]))
            .divider_style(crate::inner::window_widget::workspace_divider())
        };

        let pending: Vec<Box<dyn Widget>> = vec![Box::new(record_sw), Box::new(inner)];

        Self {
            record_armed,
            replay_seq,
            stop_seq,
            pending: Some(pending),
            child_ids: Vec::new(),
            geometry_bounds: Default::default(),
        }
    }

    /// The "Stop" chip rect (rightmost in the strip).
    fn stop_chip_rect<S>(
        &self,
        bounds: openapp_geo::space::Rect<S>,
    ) -> openapp_geo::space::Rect<S> {
        let y = bounds.origin.y + (STRIP_H - CHIP_H) * 0.5;
        openapp_geo::space::Rect::<S> {
            origin: openapp_geo::space::Point::<S>::new(
                bounds.origin.x + bounds.size.width - INSET - CHIP_W,
                y,
            ),
            size: Size {
                width: CHIP_W,
                height: CHIP_H,
            },
        }
    }

    /// The "Replay" chip rect (left of the Stop chip).
    fn replay_chip_rect<S>(
        &self,
        bounds: openapp_geo::space::Rect<S>,
    ) -> openapp_geo::space::Rect<S> {
        let stop = self.stop_chip_rect(bounds);
        openapp_geo::space::Rect::<S> {
            origin: openapp_geo::space::Point::<S>::new(
                stop.origin.x - CHIP_GAP - CHIP_W,
                stop.origin.y,
            ),
            size: Size {
                width: CHIP_W,
                height: CHIP_H,
            },
        }
    }
}

impl Renderable for RecordReplayToolbar {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let armed = self.record_armed.get();
        let mid_y = bounds.origin.y + STRIP_H * 0.5;

        // "REC" caption + danger dot (dot lit while armed). Text is routed
        // through `draw_strip_text` — the DevTools chrome is theme-independent
        // (ARCH §15.5: the inspector paints its own dark palette, never the
        // inspected app's theme), so the label color is a `dp::` token, not
        // `ctx.theme`.
        draw_strip_text(
            ctx,
            Point::new(bounds.origin.x + INSET, mid_y),
            "REC",
            dp::TEXT_PRIMARY,
        );
        if armed {
            ctx.painter.fill_circle(
                Point::new(bounds.origin.x + INSET + 30.0, mid_y),
                DOT_R,
                &Paint::Solid(dp::DANGER),
            );
        }

        // Trace path (elided) + step counter while recording, else replay
        // progress.
        let status_label = if let Some(status) = openapp_widget::devtools_bridge::recording() {
            let name = status
                .path
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| status.path.to_string_lossy().into_owned());
            Some(format!(
                "{}  ·  {} steps",
                elide_to_chars(&name, PATH_BUDGET),
                status.steps
            ))
        } else {
            openapp_widget::devtools_bridge::replay_status()
                .map(|rs| format!("replaying {} / {}", rs.step, rs.of))
        };
        if let Some(label) = status_label {
            draw_strip_text(
                ctx,
                Point::new(bounds.origin.x + SWITCH_X + 60.0, mid_y),
                &label,
                dp::TEXT_SECONDARY,
            );
        }

        // Transport chips.
        let replay = self.replay_chip_rect(bounds);
        paint_chip(ctx, replay, false);
        crate::inner::pane_kit::chip_label(ctx, replay, "Replay", dp::TEXT_PRIMARY);
        let stop = self.stop_chip_rect(bounds);
        paint_chip(ctx, stop, false);
        crate::inner::pane_kit::chip_label(ctx, stop, "Stop", dp::TEXT_PRIMARY);
    }
}

impl Widget for RecordReplayToolbar {
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.geometry_bounds))
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "RecordReplayToolbar"
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::MouseDown { pos, .. } = event {
            let local_pos = self.geometry_bounds.to_local(*pos);
            let pos = &local_pos;
            let bounds = self
                .geometry_bounds
                .local()
                .expect(openapp_widget::UNPREPARED_GEOMETRY_MSG);
            if bounds.size.width <= 0.0 {
                return EventResult::Ignored;
            }
            if (self.replay_chip_rect(bounds)).contains(*pos) {
                self.replay_seq.update(|n| *n += 1);
                return EventResult::Handled;
            }
            if (self.stop_chip_rect(bounds)).contains(*pos) {
                self.stop_seq.update(|n| *n += 1);
                return EventResult::Handled;
            }
        }
        EventResult::Ignored
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend_from_slice(&self.child_ids);
    }

    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        if self.child_ids.is_empty() {
            return None;
        }
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }

    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        if self.child_ids.len() < 2 {
            return None;
        }
        let size_of = |i: usize| -> Size {
            solved_children
                .get(i)
                .map(|child| child.size)
                .unwrap_or(Size {
                    width: 0.0,
                    height: 0.0,
                })
        };
        let mut children: Vec<StructuralChildPlacement> = Vec::with_capacity(2);

        // Record switch: intrinsic width, height clamped to the strip, at the
        // reserved x, vertically centred in the strip.
        let sw = size_of(C_RECORD_SWITCH);
        let sw_h = sw.height.min(STRIP_H - 8.0);
        children.push(StructuralChildPlacement::new(
            self.child_ids[C_RECORD_SWITCH],
            openapp_geo::space::Rect::<openapp_geo::space::Local> {
                origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(
                    SWITCH_X,
                    (STRIP_H - sw_h) * 0.5,
                ),
                size: Size {
                    width: sw.width,
                    height: sw_h,
                },
            },
        ));

        // The EventLog | HitTest split fills everything below the strip.
        children.push(StructuralChildPlacement::new(
            self.child_ids[C_SPLIT],
            openapp_geo::space::Rect::<openapp_geo::space::Local> {
                origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(0.0, STRIP_H),
                size: Size {
                    width: own_solved_size.width,
                    height: (own_solved_size.height - STRIP_H).max(0.0),
                },
            },
        ));

        // du-10 (V3) — defer OWN size to the parent's placement rect (the
        // workspace body region DevToolsRoot placed us at) exactly like
        // `SplitView`, instead of pinning `own_size` to `own_solved_size` (which
        // resolved to the FULL window height, not the body height, so this
        // toolbar + its nested split ran ~STATUS_HEIGHT px past the window
        // bottom). With `own_size: None` the runtime sizes us to the body rect
        // and `own_solved_size` above is that bounded region.
        Some(StructuralPlacement::new(children))
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(pending) = self.pending.take() {
            for w in pending {
                let (id, _) = arena.insert_dyn(w);
                self.child_ids.push(id);
            }
        }
    }

    fn accessibility(&self) -> Option<AccessibilityNode> {
        // The Record switch + the split's panes publish their own AX; the
        // toolbar is a plain container.
        None
    }
}

/// Draw an 11px `text` left-aligned at `at`, vertically centred on `at.y`, in a
/// fixed `dp::` chrome token. The DevTools chrome is theme-independent (the
/// inspector paints its own dark palette, never `ctx.theme`), so the
/// toolbar's `paint` routes every string through this helper rather than reading
/// the cascade — mirrors [`super::environment`]'s label helpers.
fn draw_strip_text(
    ctx: &mut PaintCtx<'_>,
    at: Point<Committed>,
    text: &str,
    color: openapp_paint::Color,
) {
    let para = openapp_text::LaidOutParagraph::from_simple_string(
        text,
        11.0,
        color,
        crate::inner::DEVTOOLS_TEXT_DIRECTION,
    );
    ctx.painter
        .draw_paragraph(&para, Point::new(at.x, at.y - para.height() * 0.5));
}
