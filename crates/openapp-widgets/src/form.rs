//! [`Form`] — a two-column label/field layout whose label column is as wide as
//! the widest label.
//!
//! A `Form` lays its rows out as a two-column label/field table where the
//! label column is a SINGLE shared track sized to the widest label across ALL
//! rows, and every field column shares one left edge that begins at
//! `label_column_width + gap`. This shared label column is the point of a
//! form layout — and is exactly what an independent per-row layout (each row its own `Row`) or a
//! vertically stacked `FormDialog` CANNOT produce.
//!
//! # Substrate = `Grid`, NOT a manual Column + Row measure
//!
//! `Form` COMPOSES the shipped [`crate::Grid`] with two columns
//! `[GridTrack::Auto, GridTrack::Fr(1.0)]`:
//!
//! - column 0 = [`openapp_layout::GridTrack::Auto`] resolves to the WIDEST
//!   label's intrinsic content width, SHARED across every row (the form
//!   layout invariant) — proven for the production Runtime path by
//!   `tests/probe_p413_cov_layout_grid_auto_track_intrinsic.rs`;
//! - column 1 = [`openapp_layout::GridTrack::Fr`]`(1.0)` fills the remaining
//!   width, so every field shares one left edge at `col0_width + gap`.
//!
//! `Form` sits on `Grid`, not on Column + Row: only `Grid`'s `Auto` col 0 gives
//! the single shared label-column width across all rows. A literal Column+Row
//! would size each `Row` independently (each label to its OWN intrinsic width),
//! so the two label rects would differ in width and the two field left edges
//! would differ.
//!
//! # Assembly — Option A pass-through inner `Grid`
//!
//! `Form` builds the inner `Grid` eagerly in [`Self::register_children`] and
//! inserts it as `Form`'s single arena child (mirroring [`crate::GroupBox`] /
//! [`crate::Container`]'s single-inline-child + [`FillContainer`] shape), so
//! the runtime drives `Grid`'s existing connected-tree solve. `Form` is a thin
//! pass-through container: it draws no chrome of its own; the inner `Grid`'s
//! [`openapp_widget::TaffyStyleContribution::GridContainer`] governs placement.
//!
//! For each [`Self::row`] call, `Form` places a [`crate::Text`] label at the
//! inner `Grid`'s `child_at(0, i, ...)` (right-aligned via
//! [`crate::Text::text_align`]`(TextAlign::End)`) and the field widget at
//! `child_at(1, i, ...)`, with `rows = [GridTrack::Auto; N]`.
//!
//! # a11y — `Form` is a TRANSPARENT layout container (no `AccessibilityNode`)
//!
//! `Form` publishes NO `AccessibilityNode` (no [`openapp_widget::Widget::
//! accessibility`] override), mirroring `Stack`/`Grid`/`Container`. Label↔field
//! association is declared by the form row through the same helper as
//! `labeled` and FormDialog; composite controls retain their native roles.
//!
//! [`FillContainer`]: openapp_widget::TaffyStyleContribution::FillContainer

use openapp_geo::WidgetId;
use openapp_layout::GridTrack;
use openapp_platform::{MouseButton, UiEvent};
use openapp_widget::{
    EventCtx, EventResult, MaybeSignal, PaintCtx, Renderable, Widget, WidgetArena, WidgetHandle,
};
use openapp_widget::{Sizable, Styled}; // CARD A7 — Text/field style-PROPERTY builders come from this trait

use crate::text::TextAlign;
use crate::{Grid, Text};

/// A single label/field row captured at construction time (before any arena
/// exists). Drained into the inner `Grid` by [`Form::register_children`].
///
/// **DELIBERATE realize-hook deferral (no cx-live
/// adoption).** Unlike the `InlineChildBuf` containers, `Form`'s single
/// arena child — the inner 2-col `Grid` — is a GENUINELY DEFERRED-BUILD
/// child: its shape (`rows(vec![GridTrack::Auto; n])` sized to the FINAL
/// row count, plus the FINAL [`Form::gap`], which may be set after any
/// number of `row(...)` calls) is only known when the builder chain
/// completes, i.e. at the parent's own insert. Adopting eagerly would
/// require rebuilding the `Grid` on every builder call — under a live cx
/// that orphans one arena node chain per call (the same consuming-rebuild
/// hazard InlineFilePicker avoids). So `register_children`
/// stays the deliberate realize hook:
/// it builds the `Grid` from the finalized rows/gap and inserts it through
/// the `insert_dyn` funnel. Because the hook runs IN-funnel, the `Grid`'s
/// own `child_at` adoptions take the value-box
/// fallback and the funnel's recursion realizes the label
/// `Text` + field leaves.
struct FormRow {
    /// Reactive label, rendered as a right-aligned [`Text`] leaf at col 0.
    label: MaybeSignal<String>,
    /// The field widget, placed at col 1. Boxed because rows are heterogeneous;
    /// `Box<dyn Widget>` itself implements [`Widget`] (the blanket forward), so
    /// it slots straight into [`Grid::child_at`].
    field: Box<dyn Widget>,
    help: Option<MaybeSignal<String>>,
}

/// Two-column label/field aligned layout — a SINGLE shared
/// label column width across all rows, composed over the shipped [`Grid`].
///
/// Build with [`Form::new`] (or the [`form`] free fn), push rows with
/// [`Form::row`], and set the inter-column / inter-row spacing with
/// [`Form::gap`]. `Form` is a11y-transparent (no `AccessibilityNode`); the
/// field widgets own their own accessibility.
///
/// # Examples
///
/// ```no_run
/// use openapp_widgets::{form, text_field};
///
/// let _settings = form()
///     .gap(12.0)
///     .row("Name", text_field(openapp_text::GapBuffer::new()).build())
///     .row("Email Address", text_field(openapp_text::GapBuffer::new()).build());
/// ```
pub struct Form {
    sizing: openapp_widget::LayoutStyle,
    /// Rows captured at construction (before any arena exists). Drained into
    /// the inner `Grid` by [`Self::register_children`]; empty afterward.
    rows: Vec<FormRow>,
    /// Inter-column (label↔field) and inter-row spacing in logical pixels.
    /// Threaded into the inner `Grid`'s `gap` — px or a spacing token.
    /// Defaults to `SpacingStep::Md`.
    gap: openapp_style::Spacing,
    /// Post-registration arena id of the single inner `Grid` child. `None`
    /// until [`Self::register_children`] runs (or the `Form` has no rows).
    grid_id: Option<WidgetId>,
    associations: Vec<(WidgetId, Option<WidgetId>, WidgetId)>,
}

impl Form {
    /// An empty form with the theme’s medium spacing token between columns.
    pub fn new() -> Self {
        Self {
            sizing: openapp_widget::LayoutStyle::default(),
            rows: Vec::new(),
            gap: openapp_style::SpacingStep::Md.into(),
            grid_id: None,
            associations: Vec::new(),
        }
    }

    /// Push a `(label, field)` row.
    ///
    /// `label` is reactive per the house idiom (the `Text::new` / `text()`
    /// `impl Into<MaybeSignal<String>>` coercion — a `&'static str` literal
    /// coerces straight through). `field` is any widget. Rows are captured
    /// inline until this `Form` is inserted into a [`WidgetArena`], at which
    /// point [`Self::register_children`] builds the inner `Grid` placing the
    /// label `Text` at col 0 and the field at col 1.
    pub fn row(
        mut self,
        label: impl Into<MaybeSignal<String>>,
        field: impl Widget + 'static,
    ) -> Self {
        self.rows.push(FormRow {
            label: label.into(),
            field: Box::new(field),
            help: None,
        });
        self
    }

    /// Push a label and explanatory help beside a control. Both texts stay
    /// reactive; the control announces the label and describes the help.
    pub fn row_with_help(
        mut self,
        label: impl Into<MaybeSignal<String>>,
        help: impl Into<MaybeSignal<String>>,
        field: impl Widget + 'static,
    ) -> Self {
        self.rows.push(FormRow {
            label: label.into(),
            help: Some(help.into()),
            field: Box::new(field),
        });
        self
    }

    /// Set the inter-column (label↔field) and inter-row spacing: logical
    /// pixels or a spacing token (`SpacingStep`, which follows the covering
    /// cascade's ramp; a px gap does not). The field column begins at
    /// `label_column_width + gap`. Mirrors [`Grid::gap`].
    ///
    /// **FIX (form-1)** — a px value is floored + finitized at ingestion
    /// (`Spacing::from`: `NaN`/`Inf`/negative → `0.0`) BEFORE storing, so a
    /// hostile / computed gap cannot reach the inner `Grid`'s `gap` and from
    /// there the connected-solve `GridContainer` stamp. The root finitize lives
    /// on the shared shadow stamp + the `Grid` builders (grid_gap-4); this is
    /// the belt-and-suspenders boundary guard at `Form`'s own public injection
    /// point (a raw `-40` gap overlaps the field column onto the label column,
    /// a `NaN` non-finite-ifies every cell origin, and a `+Inf` gap would hang
    /// taffy's track-expansion loop — all blocked here at the `Form` edge).
    pub fn gap(mut self, gap: impl Into<openapp_style::Spacing>) -> Self {
        self.gap = gap.into();
        self
    }
}

impl Default for Form {
    fn default() -> Self {
        Self::new()
    }
}

/// Shorthand free fn — equivalent to [`Form::new`]. Mirrors the rest of the
/// `openapp-widgets` convention (`grid()`, `stack()`, `container()`).
pub fn form() -> Form {
    Form::new()
}

impl Renderable for Form {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // A `Form` draws no chrome of its own — the inner `Grid` (and its
        // label/field children) paint themselves via the runtime's
        // `paint_subtree` recursion. No-op (mirrors `Grid::paint` /
        // `Stack::paint`).
        let _ = (ctx, bounds);
    }
}

impl openapp_widget::Sizable for Form {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl Widget for Form {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn type_name(&self) -> &'static str {
        "Form"
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        // Option A pass-through: the single child is the inner `Grid`. The
        // runtime's `paint_subtree` / `layout_subtree` / hit-test traversals
        // descend into the Grid (and its label/field children) via the arena.
        if let Some(id) = self.grid_id {
            out.push(id);
        }
    }

    /// Single-child FILL contribution (mirrors [`crate::GroupBox`] /
    /// [`crate::Container`]): the inner `Grid` fills the box `Form`'s parent
    /// assigns, so the `Fr(1)` field column has the available width to expand
    /// into. Zero padding — `Form` adds no inset of its own.
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(
            openapp_widget::TaffyStyleContribution::fill()
                .with_full_bleed_child(true)
                // `Form` exposes no `.align()` builder — keep the pre-amendment
                // `Start`/`Start` (top-left) child anchor.
                // sizing-ssot-21 (S2): conservative `Some(TopLeft)` — the anchored
                // regime, byte-identical to pre-21; `None`-regime extension is
                // decided per-emitter with framedump evidence (-22/-33).
                // sizing-ssot-33 (S3, D7): KEEP `Some(TopLeft)` — the framedump
                // probe proved the anchor is NOT inert here despite `full_bleed`:
                // flipping to `None` REGRESSED the inner `Grid` (the label/field
                // rows spread apart down the box's full height instead of hugging
                // the top band). `full_bleed` fills the child on the MAIN axis, but
                // the cross-axis `align_items: Stretch` the `None` regime stamps is
                // live and stretches the Grid vertically. dump evidence:
                // 07_form_emitter.png (TopLeft, rows hug top) vs 07b_form_None_probe
                // .png (None, rows spread) — session scratchpad/ssot33. Do not flip.
                // w5-105b (ruling a): the LOGICAL top start — the top-left in a
                // left-to-right window, the top-right in a right-to-left one.
                // Under Ltr byte-identical.
                .with_anchor(openapp_geo::Alignment::StartTop), // sizing-ssot-01 (S1): a DELIBERATE fill container, not a transparent
                                                                // reactive wrapper - grows unconditionally.
        )
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        // Build the inner 2-col `Grid` eagerly (Option A pass-through) and
        // insert it as `Form`'s single arena child. `arena.insert_dyn`'s own
        // pre-insert hook calls the Grid's `register_children` recursively
        // (children-first / post-order), so the Grid's label `Text` + field
        // leaves are registered too.
        //
        // phase7.3 `p7-3-22` — this is a deliberate REALIZE HOOK, not a
        // retire-me compat drain: the Grid's track shape + gap finalize only
        // when the builder chain completes (see the `FormRow` rustdoc), so
        // the grid-build genuinely belongs at insert time and SURVIVES the
        // `p7-3-06a` drain retirement (the same realize-hook class as the
        // reactive nodes' initial mint). The `Grid::child_at` calls below
        // run in-funnel, so they take the caveat-3 value-box fallback and
        // this same insert realizes them recursively.
        let rows = std::mem::take(&mut self.rows);
        if rows.is_empty() {
            return;
        }
        let n = rows.len();
        let mut grid = Grid::new()
            .align_items(openapp_widget::SelfAlign::Baseline)
            .width(openapp_style::Dimension::Percent(1.0))
            .columns(vec![GridTrack::Auto, GridTrack::Fr(1.0)])
            .rows(vec![GridTrack::Auto; n])
            .gap(self.gap);
        let mut with_help = Vec::with_capacity(n);
        for (i, FormRow { label, field, help }) in rows.into_iter().enumerate() {
            with_help.push(help.is_some());
            let label = Text::new(label).text_align(TextAlign::End);
            if let Some(help) = help {
                grid = grid.child_at(
                    0,
                    i,
                    crate::column()
                        .gap(openapp_style::SpacingStep::Xs)
                        .child(label)
                        .child(
                            Text::new(help)
                                .text_align(TextAlign::End)
                                .font_size(openapp_style::TypeStep::Small)
                                .color(openapp_style::ColorRole::OnBackgroundMuted),
                        ),
                );
            } else {
                grid = grid.child_at(0, i, label);
            }
            grid = grid.child_at(1, i, field);
        }
        let (id, _h) = arena.insert_dyn(Box::new(grid));
        let mut kids = Vec::new();
        arena.structural_children(id, &mut kids);
        for (row, &has_help) in kids.chunks_exact(2).zip(&with_help) {
            let (label, help) = if has_help {
                let mut texts = Vec::new();
                arena.structural_children(row[0], &mut texts);
                (texts[0], Some(texts[1]))
            } else {
                (row[0], None)
            };
            let target = crate::labeled::associate_control(arena, Some(label), help, row[1]);
            self.associations.push((label, help, target));
        }
        self.grid_id = Some(id);
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if matches!(
            event,
            UiEvent::MouseDown {
                button: MouseButton::Left,
                ..
            }
        ) {
            if let Some(hit) = ctx.target() {
                if let Some((_, _, control)) = self
                    .associations
                    .iter()
                    .find(|(label, help, _)| *label == hit || *help == Some(hit))
                {
                    ctx.request_focus(WidgetHandle::<dyn Widget>::from_id(*control));
                    return EventResult::Handled;
                }
            }
        }
        EventResult::Ignored
    }

    fn forget_child(&mut self, id: WidgetId) {
        // The inner `Grid` was removed from the arena — drop our reference so
        // `children()` stops yielding the stale id (mirrors
        // `Container::forget_child`).
        if self.grid_id == Some(id) {
            self.grid_id = None;
            self.associations.clear();
        }
    }
}
