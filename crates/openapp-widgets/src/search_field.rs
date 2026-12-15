//! SearchField — a single-line search box: magnifier, clear button, live (or debounced) query Signal.
//!
//! # Composition
//!
//! The NumberField shape: the search field is a measured
//! container that paints the field box (the text family's slots, the one
//! field chrome: fill, border, focus ring on ANY focus — the embedded field's
//! included) plus two glyphs, and hosts ONE chromeless, accessibility-hidden
//! [`crate::TextField`] placed between them. The text field owns typing, the
//! caret, selection, IME and the placeholder; this widget owns the rest:
//!
//! - **the query**: the field is bound to the app's `Signal<String>` (live),
//!   or — with `.debounce(d)` — to a private draft whose settled value
//!   ([`openapp_widget::debounce`]) is written to the query once typing has
//!   paused for `d`. An app write to the query shows in the field either way.
//! - **the magnifier** (leading) and **the clear button** (trailing, shown
//!   only while the field holds text). Both sit at the reading side's ends:
//!   under RTL the magnifier is on the right, the clear button on the left.
//! - **keys**: Escape bubbles out of the text field (it never consumes it);
//!   here it clears a non-empty field (focus stays) or, on an empty one,
//!   releases focus. Enter is the text field's submit: the query is written
//!   at once (a pending debounce is flushed) and [`SearchField::submitted`]
//!   fires.
//! - **accessibility**: ONE node, role [`openapp_a11y::AxRole::SearchField`],
//!   value = the field's text, the placeholder as its hint; the clear button
//!   is a synthetic item child (role Button, named from the catalog) whose
//!   press clears and refocuses — the same as a click.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use openapp_geo::space::{Committed, Local, Rect, Visual};
use openapp_geo::{Size, WidgetId};
use openapp_i18n::tr;
use openapp_platform::{Key, MouseButton};
use openapp_signals::{guarded_root_effect, EffectHandle, Event, Signal};
use openapp_text::EditHistory;
use openapp_widget::{
    EventCtx, EventResult, MaybeSignal, PaintCtx, Renderable, StructuralChildPlacement,
    StructuralPlacement, UiEvent, Widget, WidgetArena,
};

use openapp_widget::Accessible as _;

use crate::text_field::{text_field_bound, TextField, TextFieldHandle};

type Field = TextField<EditHistory<openapp_text::GapBuffer>>;
type FieldHandle = TextFieldHandle<EditHistory<openapp_text::GapBuffer>>;

/// The clear button's synthetic accessibility item (the field's one item).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
struct ClearButton;

/// The field's one item key list: the clear button while the field holds text.
struct ClearKeys(bool);

impl openapp_widget::RowKeys<ClearButton> for ClearKeys {
    fn len(&self) -> usize {
        usize::from(self.0)
    }
    fn key_at(&self, position: usize) -> Option<ClearButton> {
        (self.0 && position == 0).then_some(ClearButton)
    }
    fn position(&self, _key: &ClearButton) -> Option<usize> {
        self.0.then_some(0)
    }
}

/// The field box's parts in its own (local, logical-direction) space: the
/// magnifier and the clear button squares, and the text region between them.
#[derive(Clone, Copy, Debug)]
struct Parts {
    /// The content box (the field box inside its frame).
    content: Rect<Local>,
    magnifier: Rect<Local>,
    text: Rect<Local>,
    clear: Rect<Local>,
}

/// The parts of a `size` field box with `frame` insets, glyph squares of
/// `side` and `gap` between parts — left to right as for LTR (the caller maps
/// them through the direction).
fn parts(size: Size, frame: openapp_geo::BoxInsets, side: f32, gap: f32) -> Parts {
    let content = frame.content_rect(Rect::<Local>::new(0.0, 0.0, size.width, size.height));
    let side = side.min(content.size.height).max(0.0);
    let y = content.origin.y + (content.size.height - side) * 0.5;
    let magnifier = Rect::new(content.origin.x + gap, y, side, side);
    let clear = Rect::new(
        (content.origin.x + content.size.width - gap - side).max(magnifier.origin.x),
        y,
        side,
        side,
    );
    let text_x = magnifier.origin.x + side + gap;
    let text = Rect::new(
        text_x,
        content.origin.y,
        (clear.origin.x - gap - text_x).max(0.0),
        content.size.height,
    );
    Parts {
        content,
        magnifier,
        text,
        clear,
    }
}

/// A single-line search box over the app's query [`Signal<String>`]: a
/// leading magnifier, the query text, and a trailing clear button shown while
/// the query is non-empty. Escape clears a non-empty query, then releases
/// focus; Enter fires [`Self::submitted`].
///
/// ```ignore
/// use openapp::{search_field, Signal};
///
/// let query = Signal::new(String::new());
/// let _w = search_field(query.clone()).debounce(std::time::Duration::from_millis(250));
/// ```
#[must_use = "Dropping this owner cancels its owned work or subscriptions; retain it for their lifetime"]
pub struct SearchField {
    /// The accessibility declaration (`Accessible`: hidden, name, role).
    ax: openapp_widget::AxDecl,
    length_context: crate::typography::LengthContext,
    /// The closed-field row around the hosted field's line box, stamped
    /// wherever a cascade reaches the measure.
    row: Cell<f32>,
    /// The field box's style slots, over `defaults::text_field_slots`.
    slots: openapp_style::StyleSlots<openapp_style::StyleProps>,
    /// The field box's retained shadow / ring reach.
    effects: openapp_widget::SurfacePaintState,
    sizing: openapp_widget::LayoutStyle,
    /// The app's query.
    query: openapp_signals::SignalBinding<String>,
    /// What the text field edits: the query itself (live), or the draft a
    /// debounce settles into the query.
    text: openapp_signals::SignalBinding<String>,
    placeholder: MaybeSignal<String>,
    /// The disabled input ([`SearchField::disabled`]), handed to the runtime's
    /// DISABLED producer and to the embedded field.
    is_disabled: MaybeSignal<bool>,
    debounce: Option<Duration>,
    /// Shared with the embedded field's submit hook.
    submitted: Rc<crate::lazy_event::LazyEvent<String>>,
    geometry_bounds: openapp_widget::GeometryBounds,
    /// The embedded text field (`None` until `register_children`).
    field_id: Cell<Option<WidgetId>>,
    field_handle: Cell<Option<openapp_widget::WidgetHandle<dyn Widget>>>,
    /// The embedded field's handle (clear, focus mirror).
    handle: RefCell<Option<FieldHandle>>,
    /// This node's produced pseudo-state bits (FOCUS_WITHIN repaints the ring).
    node_states: openapp_widget::MountBound<openapp_widget::PseudoBits>,
    /// The bridges between the draft, the debounce and the query (the
    /// settling bridge holds the debounced draft).
    binding_effects: RefCell<Vec<EffectHandle>>,
}

/// A search field bound to `query`: typing writes it (live, or after
/// [`SearchField::debounce`]); an app write shows in the field.
pub fn search_field(query: impl Into<openapp_signals::SignalBinding<String>>) -> SearchField {
    let query = query.into();

    SearchField {
        ax: openapp_widget::AxDecl::default(),
        length_context: Default::default(),
        row: Cell::new(openapp_style::stock_literals::CLOSED_FIELD_ROW),
        slots: openapp_style::StyleSlots::default(),
        effects: openapp_widget::SurfacePaintState::default(),
        sizing: openapp_widget::LayoutStyle::default(),
        text: query.clone(),
        query,
        placeholder: MaybeSignal::computed(|| tr!("search-field-placeholder").into_owned()),
        is_disabled: MaybeSignal::value(false),
        debounce: None,
        submitted: Rc::new(crate::lazy_event::LazyEvent::new()),
        geometry_bounds: Default::default(),
        field_id: Cell::new(None),
        field_handle: Cell::new(None),
        handle: RefCell::new(None),
        node_states: openapp_widget::MountBound::new(),
        binding_effects: RefCell::new(Vec::new()),
    }
}

impl SearchField {
    /// The hint shown while the field is empty (default: the catalog's
    /// "Search", following the language live).
    pub fn placeholder(mut self, text: impl Into<MaybeSignal<String>>) -> Self {
        self.placeholder = text.into();
        self
    }

    /// Disable the field (static or a signal), with the text controls'
    /// contract (`TextField::disabled`): it takes no typed text, is no tab
    /// stop, is announced unavailable, and its clear button, Escape and Enter
    /// do nothing. Default: enabled.
    pub fn disabled(mut self, disabled: impl Into<MaybeSignal<bool>>) -> Self {
        self.is_disabled = disabled.into();
        self
    }

    /// Write the query only once typing has paused for `after` (default:
    /// every keystroke writes it). Enter, Escape and the clear button write at
    /// once.
    pub fn debounce(mut self, after: Duration) -> Self {
        self.debounce = Some(after);
        self.text = Signal::new(self.query.peek()).into();
        self
    }

    /// Enter: the query as submitted (written to the query first, flushing a
    /// pending debounce). The query itself is STATE on the bound Signal; this
    /// event carries the "go" gesture the state does not.
    pub fn submitted(&self) -> Event<String> {
        self.submitted.get()
    }

    /// The field box's frame insets under the captured cascade.
    fn frame_insets(&self) -> openapp_geo::BoxInsets {
        crate::field_chrome::box_insets(&self.slots, &self.length_context.cascade().spacing)
    }

    fn stamp_row(&self, cascade: &openapp_style::ComputedStyle) {
        self.row
            .set(crate::field_chrome::trigger_row(cascade, &self.slots));
    }

    /// The parts of a `size` box under `cascade`.
    fn parts_in(&self, size: Size, cascade: &openapp_style::ComputedStyle) -> Parts {
        let frame = crate::field_chrome::box_insets(&self.slots, &cascade.spacing);
        parts(
            size,
            frame,
            crate::glyph_icon::glyph_side(cascade.font_size),
            cascade.spacing.xs,
        )
    }

    /// Whether the field shows text (the clear button's condition). Tracked.
    fn has_text(&self) -> bool {
        !self.text.get().is_empty()
    }

    /// Clear the field and the query at once (no debounce).
    fn clear(&self) {
        self.query.set_if_changed(String::new());
        self.text.set_if_changed(self.query.peek());
        if self.query.peek().is_empty() {
            if let Some(handle) = self.handle.borrow().as_ref() {
                handle.clear();
            }
        }
    }

    /// Clear, then hand focus to the embedded field. A disabled field's clear
    /// button is inert.
    fn clear_and_refocus(&self, ctx: &mut EventCtx<'_>) {
        if self.is_disabled.get() {
            return;
        }
        self.clear();
        if let Some(field) = self.field_handle.get() {
            ctx.request_focus(field);
        }
    }

    /// A local part's rect, direction-mapped, in committed space.
    fn committed(
        &self,
        ctx: &PaintCtx<'_>,
        region: Rect<Local>,
        rect: Rect<Local>,
    ) -> Rect<Committed> {
        if self.geometry_bounds.is_bound() {
            self.geometry_bounds
                .to_committed_visual_rect(self.geometry_bounds.visual(region, rect))
        } else {
            let frame = ctx
                .detached_frame()
                .expect("transient widget paint requires a detached frame");
            frame.to_committed_visual_rect(ctx.direction.visual(region, rect))
        }
    }

    /// The clear button's visual rect in this node's local space, while shown.
    fn clear_visual(&self) -> Option<Rect<Visual>> {
        if !self.has_text() {
            return None;
        }
        let local = self.geometry_bounds.local()?;
        let style = self.geometry_bounds.style()?;
        let parts = self.parts_in(local.size, &style);
        Some(self.geometry_bounds.visual(parts.content, parts.clear))
    }

    /// Build the embedded text field (after every builder call) and its bridges.
    fn build_embedded_field(&self) -> Field {
        let builder = text_field_bound(self.text.clone())
            .accessibility_hidden()
            // The host paints the chrome; the embedded field must not nest a
            // second pill + border inside it.
            .chromeless()
            .exclude_from_find()
            .placeholder(self.placeholder.clone())
            .disabled(self.is_disabled.clone())
            .submit_hook({
                let text = self.text.clone();
                let query = self.query.clone();
                let submitted = Rc::clone(&self.submitted);
                move |_typed| {
                    let value = text.peek();
                    query.set_if_changed(value);
                    let accepted = query.peek();
                    text.set_if_changed(accepted.clone());
                    submitted.fire(accepted);
                }
            })
            .submit_key(openapp_widget::SubmitKey::Enter);
        *self.handle.borrow_mut() = Some(builder.handle());
        if let Some(after) = self.debounce {
            // The draft settles into the query after the pause; an app write to
            // the query shows in the draft.
            let settled = openapp_widget::debounce(self.text.read_only(), after);
            let query = self.query.clone();
            let text = self.text.clone();
            let settle = guarded_root_effect(move || {
                let value = settled.get();
                // A settled value can lag a newer draft or an external replacement.
                if value != text.peek() {
                    return;
                }
                query.set_if_changed(value);
                // Respect refusal/normalization by the source owner.
                text.set_if_changed(query.peek());
            });
            let text = self.text.clone();
            let query = self.query.clone();
            let follow = guarded_root_effect(move || {
                let value = query.get();
                if text.peek() != value {
                    text.set(value);
                }
            });
            self.binding_effects.borrow_mut().extend([settle, follow]);
        }
        builder.build()
    }
}

/// The magnifier and the clear mark.
const MAGNIFIER: openapp_icons::OpenIcon = openapp_icons::OpenIcon::Search;
const CLEAR: openapp_icons::OpenIcon = openapp_icons::OpenIcon::CloseX;

impl Renderable for SearchField {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect<Committed>) {
        self.length_context.capture(&ctx.theme);
        // The embedded field holds keyboard focus: the host's focus look is
        // focus OR focus inside, read through the node's source.
        let psr = crate::pseudo_state_paint::read_pseudo_state_source(ctx, &self.node_states)
            .with_focus_within();
        let (computed, fallback) = crate::field_chrome::resolve(
            ctx,
            &self.slots,
            openapp_style::defaults::text_field_slots,
            crate::pseudo_state_paint::trigger_states(
                psr,
                crate::pseudo_state_paint::FocusRingOn::AnyFocus,
            ),
        );
        crate::field_chrome::paint(
            ctx,
            &self.effects,
            bounds,
            &self.slots,
            &computed,
            &fallback,
        );

        let parts = self.parts_in(bounds.size, &ctx.theme);
        let ink =
            openapp_style::defaults::muted_ink(ctx.app_theme(), openapp_style::GroundRole::Surface)
                .resolve(ctx.app_theme());
        let side = parts.magnifier.size.width;
        let mut glyphs = vec![(parts.magnifier, MAGNIFIER)];
        if self.has_text() {
            glyphs.push((parts.clear, CLEAR));
        }
        for (rect, glyph) in glyphs {
            let rect = self.committed(ctx, parts.content, rect);
            crate::glyph_icon::draw_glyph_icon(
                ctx.painter,
                ctx.scale_factor,
                glyph,
                openapp_geo::space::Point::new(
                    rect.origin.x + rect.size.width * 0.5,
                    rect.origin.y + rect.size.height * 0.5,
                ),
                side,
                ink,
                false,
            );
        }
    }
}

impl openapp_widget::Sizable for SearchField {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

/// The field box is this widget's primary surface, styled through its slots
/// over [`openapp_style::defaults::text_field_slots`] (the text family).
impl openapp_style::Styleable for SearchField {
    fn style_slots(&self) -> &openapp_style::StyleSlots<openapp_style::StyleProps> {
        &self.slots
    }

    fn style_slots_mut(&mut self) -> &mut openapp_style::StyleSlots<openapp_style::StyleProps> {
        &mut self.slots
    }

    /// Every box target and the focus / disabled rungs; no pointer rungs (the
    /// text family) and no selected state.
    fn supports(&self, target: openapp_style::StyleTarget) -> bool {
        !matches!(
            target,
            openapp_style::StyleTarget::Hover
                | openapp_style::StyleTarget::Active
                | openapp_style::StyleTarget::Selected
        )
    }
}

impl openapp_widget::Accessible for SearchField {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl Widget for SearchField {
    // The storage `.disabled(..)` writes, handed to the runtime's DISABLED
    // producer (focus, input, cursor, accessibility and paint read its bit;
    // the embedded field inherits it).
    fn disabled_source(&self) -> Option<MaybeSignal<bool>> {
        Some(self.is_disabled.clone())
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    fn layout_style_resolved(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        self.length_context.capture(cascade);
        self.stamp_row(cascade);
        self.layout_style().resolve_spacing(&cascade.spacing)
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        if let Some(source) = mount.arena().pseudo_state_source(mount.widget_id()) {
            mount.bind(&self.node_states, source);
        }
    }

    fn paint_overflow(&self) -> openapp_geo::Insets {
        crate::field_chrome::overflow(&self.effects, &self.slots)
    }

    fn ink_overflow(&self) -> openapp_geo::Insets {
        crate::field_chrome::ink_overflow(&self.effects)
    }

    fn prepare_geometry(&self, ctx: &openapp_widget::GeometryCtx<'_>, bounds: Rect<Committed>) {
        self.length_context.capture(ctx.theme);
        self.effects.prepare_box(
            ctx,
            bounds,
            self.frame_insets(),
            openapp_paint::Shadow::NONE,
        );
    }

    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.geometry_bounds))
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.slots.base.as_ref()
    }

    fn state_opacity(
        &self,
        theme: &openapp_style::Theme,
        state: openapp_widget::PseudoStateRead,
    ) -> Option<f32> {
        let psr = state.with_focus_within();
        crate::pseudo_state_paint::state_opacity_of(
            &self.slots,
            &openapp_style::defaults::text_field_slots(theme),
            crate::pseudo_state_paint::trigger_states(
                psr,
                crate::pseudo_state_paint::FocusRingOn::AnyFocus,
            ),
        )
    }

    fn handle(&self, ctx: &mut EventCtx<'_>, event: &UiEvent<Committed>) -> EventResult {
        match event {
            // Escape bubbles out of the text field (it never consumes it).
            UiEvent::KeyDown {
                key: Key::Escape, ..
            } if !self.is_disabled.get() => {
                if self.text.peek().is_empty() {
                    ctx.release_focus();
                } else {
                    self.clear();
                }
                EventResult::Handled
            }
            UiEvent::MouseDown {
                button: MouseButton::Left,
                pos,
                ..
            } => {
                // A press anywhere on the box outside the text (the magnifier,
                // the padding, the clear button) keeps focus on the field.
                if let Some(field) = self.field_handle.get() {
                    ctx.request_focus(field);
                }
                let _ = pos;
                EventResult::Handled
            }
            UiEvent::MouseUp {
                button: MouseButton::Left,
                pos,
                ..
            } => {
                let local = self.geometry_bounds.to_local(*pos);
                match self.clear_visual() {
                    Some(clear)
                        if !self.is_disabled.get()
                            && self.geometry_bounds.visual_contains(clear, local) =>
                    {
                        self.clear_and_refocus(ctx);
                        EventResult::Handled
                    }
                    _ => EventResult::Ignored,
                }
            }
            _ => EventResult::Ignored,
        }
    }

    fn is_focusable(&self) -> bool {
        // The embedded text field is the tab stop.
        self.field_id.get().is_none()
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        let mut ls = openapp_widget::Sizable::into_layout_style(self);
        if ls.min_height.is_none() {
            ls.min_height = Some(openapp_style::Dimension::Px(self.row.get()));
        }
        crate::flex_helper::floor_min_width(ls, crate::flex_helper::FIELD_BAND_FLOOR)
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        if let Some(id) = self.field_id.get() {
            out.push(id);
        }
    }

    /// Build + insert the embedded text field at construction time (the
    /// same realize hook NumberField uses): `register_children` runs after every
    /// builder call, so the field captures the final placeholder / debounce.
    fn register_children(&mut self, arena: &mut WidgetArena) {
        if self.field_id.get().is_some() || arena.text_registry_is_noop() {
            return;
        }
        let field = self.build_embedded_field();
        let (id, handle) = arena.insert_dyn(Box::new(field));
        self.field_id.set(Some(id));
        self.field_handle.set(Some(handle));
    }

    fn forget_child(&mut self, id: WidgetId) {
        if self.field_id.get() == Some(id) {
            self.field_id.set(None);
            self.field_handle.set(None);
        }
    }

    fn type_name(&self) -> &'static str {
        "SearchField"
    }

    /// A fill field measured like a text field: the width the parent proposes
    /// (floored at the field band), the closed-field row tall.
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.field_id.get().is_some().then(|| {
            openapp_widget::TaffyStyleContribution::structural(
                openapp_widget::OwnSize::Measured,
                Vec::new(),
            )
        })
    }

    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let theme = ctx.theme();
        self.length_context.capture(theme);
        self.stamp_row(theme);
        let height = self.row.get();
        let floor = crate::flex_helper::FIELD_BAND_FLOOR;
        Some(Box::new(move |input| {
            openapp_widget::Measured::new(Size {
                width: input.width.map_or(floor, |w| w.max(floor)),
                height,
            })
        }))
    }

    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        None
    }

    /// The embedded field between the magnifier and the clear button,
    /// direction-mapped (RTL: the magnifier leads on the right).
    fn structural_placement(
        &self,
        direction: openapp_geo::LayoutDirection,
        cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        let field_id = self.field_id.get()?;
        let parts = self.parts_in(own_solved_size, cascade);
        Some(StructuralPlacement::new(vec![
            StructuralChildPlacement::visual(
                field_id,
                direction.visual(parts.content, parts.text),
                false,
            ),
        ]))
    }

    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        let placeholder = self.placeholder.peek();
        Some(
            openapp_widget::AccessibilityNode::new(openapp_a11y::AxRole::SearchField)
                .with_value(Some(self.text.peek()))
                .with_state(
                    openapp_widget::AxState::default()
                        .with_placeholder(Some(placeholder).filter(|p| !p.is_empty())),
                ),
        )
    }

    /// The clear button, while shown: a Button item named from the catalog,
    /// at its painted rect.
    fn accessibility_items(&self) -> Option<openapp_a11y::AxItemCollection> {
        let keys = ClearKeys(!self.text.peek().is_empty());
        let frame = self.geometry_bounds.local()?;
        let items = self.clear_visual().and_then(|clear| {
            let rect = self
                .geometry_bounds
                .to_local_rect(self.geometry_bounds.to_committed_visual_rect(clear));
            let node = crate::collection_a11y::item_node_full(
                openapp_a11y::AxRole::Button,
                Some(tr!("search-field-clear").into_owned()),
                false,
                None,
                None,
            );
            openapp_widget::ax_item(
                &keys,
                &ClearButton,
                node,
                crate::collection_a11y::item_rect_local(frame, rect),
            )
        });
        Some(openapp_widget::ax_items(&keys, items))
    }

    fn accessibility_actions(
        &self,
        target: openapp_widget::AxActionTarget,
    ) -> openapp_widget::AxActionTable<'_> {
        match target {
            openapp_widget::AxActionTarget::Item(key)
                if key == openapp_widget::ax_key(&ClearButton) =>
            {
                openapp_widget::AxActionTable::default()
                    .click(move |ctx| self.clear_and_refocus(ctx))
            }
            _ => openapp_widget::AxActionTable::default(),
        }
    }
}
