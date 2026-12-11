//! [`AboutDialog`] — a templated "About this app" box following the host
//! platform's convention.
//!
//! `AboutDialog` is a thin, NON-generic template over the shipped
//! [`ModalDialog`](crate::ModalDialog) substrate (`dialog.rs`). It shows the
//! application name + version + optional copyright / credits rows with an
//! OK / Close action, inheriting the dialog-role a11y (`is_modal: true`),
//! Esc / outside-click dismiss policy, focus-trap, and the 3-layer panel
//! chrome from the held `ModalDialog` FOR FREE.
//!
//! # Surface
//!
//! - [`about_dialog`] — free-fn builder (`fn(Signal<bool>) -> AboutDialog`).
//! - [`AboutDialog`] — the widget. Consuming builders
//!   `.app_name(..)` / `.version(..)` / `.copyright(..)` / `.credits(..)`;
//!   accessibility comes from the `Accessible` trait.
//!
//! # Arena ownership
//!
//! `AboutDialog` owns its body through the arena, like `Dialog` /
//! `ModalDialog`:
//!
//! - the inner `ModalDialog` and the OK `Button` are held as PENDING value
//!   boxes ([`Self::inner`] and the `ok` slot) until [`Widget::register_children`]
//!   hands them to [`WidgetArena::insert_dyn`];
//! - the templated `Text` rows are drained through the SAME funnel into one
//!   clipped container, stored as an [`openapp_widget::build_arena::Child`]
//!   ([`Self::row_children`]);
//! - [`Widget::children`] reports the realized ids (the inner `ModalDialog`,
//!   the OK button and the rows), so the live `children()` walk / hit-test /
//!   a11y / paint reach them;
//! - [`Widget::taffy_style_contribution`] declares `AboutDialog` a
//!   `StructuralContainer` and [`Widget::structural_placement`] positions the
//!   inner `ModalDialog` at the full dialog box (scrim + centered panel), the
//!   rows above the panel's action row and the OK button at its
//!   bottom-trailing corner — a driver-independent post-solve placement, so
//!   the runtime `paint_subtree` walk paints the arena-resident body;
//! - [`Renderable::paint`] draws NOTHING of the body inline (it only stamps
//!   the content padding) — the body renders under its own arena ids.
//!
//! # Self-managing visibility (REACTIVE-SWAP P0 fence)
//!
//! Visibility is SELF-MANAGING via the caller-owned `visible: Signal<bool>`,
//! read `peek()`/`get()` (NEVER a `dynamic()` / `show` reactive-swap node —
//! those are DEAD on the real prod mount path; see MEMORY react-gap P0).
//! [`Widget::children`] is gated on `visible`: a HIDDEN `AboutDialog` reports
//! NO arena children, so the runtime lays out + paints nothing for the body
//! (and the held `ModalDialog`'s own `!visible` paint gate covers the pre-drain
//! inline fallback) — a hidden About box still renders nothing.
//!
//! # Row reactivity (no staleness on a `Signal`-bound name/version)
//!
//! The rows are drained into the arena ONCE at registration, but each row
//! `Text` is built BOUND to its source `MaybeSignal<String>` (not a `.get()`
//! snapshot), so `Text::paint`'s `MaybeSignal::get` re-read keeps a
//! `Signal`-bound `app_name` / `version` / … live — a later `signal.set(...)`
//! repaints the arena-resident row, exactly as the pre-migration
//! rebuilt-each-frame `rows()` did. The published a11y `value` re-reads the
//! same `MaybeSignal`s on every [`Widget::accessibility`] call.

use openapp_geo::{Size, WidgetId};
use openapp_signals::{derived, EventSubscription, ReadSignal, Signal};
use openapp_widget::{
    AccessibilityNode, AxState, EventCtx, EventResult, MaybeSignal, PaintCtx, Renderable,
    StructuralChildPlacement, StructuralPlacement, TaffyStyleContribution, UiEvent, Widget,
    WidgetArena,
};

use crate::bundled_i18n::tr;
use crate::button::button;
use crate::dialog::{center_card_in, dialog_content_rect, wrapped_fit_target, ModalDialog};
use crate::spacer::Spacer;
use crate::text::Text;

// Card `padding-defaults`: the inner padding inside the dialog card (retired
// `CONTENT_PADDING`, 16) is the dialog pack `defaults::dialog_padding` — the
// SAME stock inset the held `ModalDialog` chrome reserves — stamped from the
// covering cascade into `AboutDialog::content_padding`.

/// Per-row vertical advance for the stacked template rows. Each row is laid
/// out at `inner.y + i * ROW_ADVANCE`, so consecutive rows paint at DISTINCT
/// y-origins (the band the behavioral witness pins).
const ROW_ADVANCE: f32 = 28.0;

/// Height of the held `ModalDialog`'s OK action row, mirrored from
/// `dialog.rs`'s private `action_h`. Used to locate the action band so the
/// template-row clip stays ABOVE it (bug #20 fix — inline fallback path).
const ACTION_ROW_HEIGHT: f32 = 32.0;

/// A templated "About this app" dialog over the shipped [`ModalDialog`].
///
/// NON-generic: the body type (a small set of [`Text`] rows) and the action
/// type (a single OK / Close [`crate::Button`]) are FIXED, so the public surface
/// carries no `C` / `A` type params (like the now-non-generic `ModalDialog`).
/// This matches the "templated" framing and keeps the prelude re-export
/// trivial (no turbofish for callers).
pub struct AboutDialog {
    geometry_bounds: openapp_widget::GeometryBounds,
    /// The accessibility declaration (`Accessible`), read once at insert.
    ax: openapp_widget::AxDecl,
    /// The panel's uniform content padding, stamped from the covering cascade
    /// by `layout_style_resolved`, layout and paint so the cascade-less
    /// `structural_placement` places the rows inside the same inset.
    content_padding: std::cell::Cell<f32>,
    sizing: openapp_widget::LayoutStyle,
    /// Caller-owned visibility signal. Drives the held `ModalDialog` and gates
    /// [`Widget::children`] (self-managing visibility).
    visible: openapp_signals::SignalBinding<bool>,
    /// The OK button's `clicked()` subscription (an event, not a callback), owned
    /// for exactly this dialog's lifetime.
    _ok_sub: EventSubscription,
    /// The OK button's activation: the about box's DEFAULT action,
    /// run by an unconsumed Return ([`Widget::handle`]).
    ok_activation: crate::button::ButtonActivation,
    /// The panel's fit cache, SHARED with the wrapped inner dialog
    /// ([`ModalDialog::into_wrapped`]): written here from the measured rows
    /// ([`Self::structural_placement`]), read by the inner dialog's panel, by
    /// this box's outside-click surface and by the row placement — one rect.
    fit: Signal<Option<Size>>,
    /// Application name row (always painted).
    app_name: MaybeSignal<String>,
    /// Version row (always painted).
    version: MaybeSignal<String>,
    /// Optional copyright row (painted only when set).
    copyright: Option<MaybeSignal<String>>,
    /// Optional credits row (painted only when set).
    credits: Option<MaybeSignal<String>>,
    /// PENDING held `ModalDialog` substrate (the dual-mode slot). `Some`
    /// only while the dialog
    /// is still a never-inserted value box (the direct-paint pixel harnesses);
    /// emptied by the [`Widget::register_children`] compat drain at this
    /// `AboutDialog`'s own insert. Holds the empty `Spacer` body; owns the
    /// scrim + 3-layer panel chrome, the Esc /
    /// outside-click dismiss policy, the focus-trap.
    inner: openapp_widget::ChildSlot<ModalDialog>,
    /// The OK button, THIS box's own child (not the inner dialog's
    /// action): the box measures it with its rows, so the fitted panel holds
    /// both in the same frame, and places it at the panel's bottom-trailing
    /// corner ([`Self::structural_placement`]).
    ok: openapp_widget::ChildSlot<crate::button::Button>,
    /// The realized inner `ModalDialog`'s arena id (a typed [`openapp_widget::build_arena::Child`]),
    /// established by the drain. `None` only pre-drain (a direct, never-mounted
    /// use) or after [`Widget::forget_child`].
    /// The actual clipped template subtree, whose Column owns declaration-ordered
    /// Text rows (`[app_name, version, copyright?, credits?]`). Populated by the drain.
    row_children: openapp_widget::ChildSlot<crate::container::Container>,
    /// The about box IS the modal: the runtime mounts,
    /// window-anchors and overlay-paints THIS widget off the control the
    /// inner `ModalDialog` handed over ([`ModalDialog::into_wrapped`]), and
    /// the inner dialog no longer answers as one.
    modal: openapp_widget::ModalControl,
    /// The inner dialog's panel sizing, for the outside-click panel rect
    /// ([`Widget::mapping`]'s `surface`) — the one the inner dialog places
    /// and paints its panel at.
    card_sizing: openapp_widget::LayoutStyle,
}

impl AboutDialog {
    /// Stamp the panel's content padding from the covering cascade's ramp.
    fn stamp_content_padding(&self, style: &openapp_style::ComputedStyle) {
        self.content_padding
            .set(openapp_style::defaults::dialog_padding(&style.spacing));
    }

    /// Construct an `AboutDialog` driven by the caller-owned `visible` signal.
    ///
    /// The box is pre-wired with a single OK `Button` (its own child, the
    /// default action) that hides the dialog (`visible.set(false)`). The published dialog node
    /// defaults to `AxRole::Dialog` / `is_modal: true` / the catalog's
    /// `about-dialog-name` ("About" in en-US).
    pub fn new(visible: impl Into<openapp_signals::SignalBinding<bool>>) -> Self {
        let visible = visible.into();
        let ok_visible = visible.clone();
        // w5-62 — OK is the about box's default action: focused on open (a
        // keyboard-opened box shows its ring, a click-opened one none — the
        // runtime stamps the opening modality), and run by an unconsumed Return.
        // w5-155: the catalog's word, live.
        let ok = button(derived(|| tr!("about-dialog-ok").into_owned()));
        let ok_activation = ok.activation();
        // Owner ruling #1: the OK activation is the button's `clicked()`
        // one-shot; the subscription is owned by this dialog for its lifetime.
        let ok_sub = ok.clicked().subscribe(move |_| ok_visible.set(false));
        // The held ModalDialog is a plain chrome + OK-action carrier. Its own
        // AccessKit node is intentionally NOT opted in: the published dialog
        // node (with the combined content `value`) is owned by `AboutDialog`
        // itself (single Dialog node, matching the pre-migration shape) — see
        // `Widget::accessibility`.
        let (inner, modal, card_sizing, fit) =
            ModalDialog::new(visible.clone(), Spacer::new()).into_wrapped();
        // w5-62 — OK, the default action, takes the focus when the box opens.
        let modal = modal.initial_focus({
            let ok = ok_activation.clone();
            std::rc::Rc::new(move |_: &openapp_widget::WidgetArena| ok.focus_target())
        });
        Self {
            geometry_bounds: Default::default(),
            ax: openapp_widget::AxDecl::default(),
            content_padding: std::cell::Cell::new(openapp_style::defaults::dialog_padding(
                &openapp_style::SpacingScale::baseline(),
            )),
            sizing: openapp_widget::LayoutStyle::default(),
            visible,
            _ok_sub: ok_sub,
            ok_activation,
            fit,
            app_name: MaybeSignal::value(String::new()),
            version: MaybeSignal::value(String::new()),
            copyright: None,
            credits: None,
            inner: openapp_widget::ChildSlot::deferred(inner),
            ok: openapp_widget::ChildSlot::deferred(ok),
            row_children: openapp_widget::ChildSlot::default(),
            modal,
            card_sizing,
        }
    }

    /// Set the application name row.
    pub fn app_name(mut self, app_name: impl Into<MaybeSignal<String>>) -> Self {
        self.app_name = app_name.into();
        self
    }

    /// Set the version row.
    pub fn version(mut self, version: impl Into<MaybeSignal<String>>) -> Self {
        self.version = version.into();
        self
    }

    /// Set the optional copyright row.
    pub fn copyright(mut self, copyright: impl Into<MaybeSignal<String>>) -> Self {
        self.copyright = Some(copyright.into());
        self
    }

    /// Set the optional credits row.
    pub fn credits(mut self, credits: impl Into<MaybeSignal<String>>) -> Self {
        self.credits = Some(credits.into());
        self
    }

    /// Returns the visibility signal (owning handle; `clone()` shares the cell).
    pub fn visible_signal(&self) -> ReadSignal<bool> {
        self.visible.read_only()
    }

    /// Build the ordered list of `Text` body rows: app-name, version, then
    /// optional copyright / credits when set. Each row is BOUND to its source
    /// `MaybeSignal<String>` (not a `.get()` snapshot) so a `Signal`-bound
    /// value stays reactive after the row is drained into the arena.
    fn rows(&self) -> Vec<Text> {
        let mut rows: Vec<Text> = Vec::with_capacity(4);
        rows.push(Text::new(self.app_name.clone()));
        rows.push(Text::new(self.version.clone()));
        if let Some(copyright) = &self.copyright {
            rows.push(Text::new(copyright.clone()));
        }
        if let Some(credits) = &self.credits {
            rows.push(Text::new(credits.clone()));
        }
        rows
    }

    /// Build the combined AccessKit `value` string for the published dialog
    /// node — the templated rows (app name, version, then optional copyright /
    /// credits when set) joined by " — ", in the same order they paint. This is
    /// what an AT client (VoiceOver) reads as the dialog's value, so the
    /// content is announced rather than being invisible (bug #19). Empty /
    /// whitespace-only rows are skipped so the value carries no leading /
    /// dangling separators. Returns `None` when every row is empty (nothing to
    /// announce).
    fn ax_value(&self) -> Option<String> {
        let mut parts: Vec<String> = Vec::with_capacity(4);
        for raw in [
            Some(self.app_name.get()),
            Some(self.version.get()),
            self.copyright.as_ref().map(|c| c.get()),
            self.credits.as_ref().map(|c| c.get()),
        ]
        .into_iter()
        .flatten()
        {
            if !raw.trim().is_empty() {
                parts.push(raw);
            }
        }
        if parts.is_empty() {
            None
        } else {
            Some(parts.join(" — "))
        }
    }
}

/// Free-function shorthand — equivalent to [`AboutDialog::new`].
pub fn about_dialog(visible: impl Into<openapp_signals::SignalBinding<bool>>) -> AboutDialog {
    let visible = visible.into();
    AboutDialog::new(visible)
}

impl Renderable for AboutDialog {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.stamp_content_padding(&ctx.theme);
    }
}

impl openapp_widget::Sizable for AboutDialog {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl AboutDialog {}

/// The shared accessibility builder (`accessibility_hidden`)
/// writes this widget's declaration; the arena reads it once at insert.
impl openapp_widget::Accessible for AboutDialog {
    fn ax_decl_mut(&mut self) -> &mut openapp_widget::AxDecl {
        &mut self.ax
    }
}

impl Widget for AboutDialog {
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.geometry_bounds))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn ax_decl(&self) -> openapp_widget::AxDecl {
        self.ax.clone()
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        // w5-62 — the DEFAULT action: an unconsumed plain Return runs OK.
        if crate::dialog::is_default_action_key(event)
            && self.visible.peek()
            && self.ok_activation.activate()
        {
            return EventResult::Handled;
        }
        // Pre-drain: delegate to the held ModalDialog (its dismissal arms live
        // in the runtime per-window dispatch; the default returns Ignored).
        // Mounted (inner drained): the OK action Button + dismissal route
        // through the generic per-window dispatch to the arena-resident nodes.
        if let Some(inner) = self.inner.pending() {
            inner.handle(ctx, event)
        } else {
            EventResult::Ignored
        }
    }

    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }

    fn layout_style_resolved(
        &self,
        cascade: &openapp_style::ComputedStyle,
    ) -> openapp_widget::LayoutStyle {
        self.stamp_content_padding(cascade);
        self.layout_style().resolve_spacing(&cascade.spacing)
    }

    fn type_name(&self) -> &'static str {
        "AboutDialog"
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        // phase7.3 `p7-3-12` arena-sole-owner migration: report the realized
        // inner ModalDialog + templated row ids so the live arena `children()`
        // walk reaches them (hit-test / paint / a11y / find / teardown). GATED
        // on visibility (self-managing): a HIDDEN dialog reports NO children so
        // the runtime lays out + paints nothing for the body (the connected
        // tree only wires — and `paint_subtree` only recurses into — the ids
        // returned here). Pre-drain (a direct, never-mounted use) both are
        // `None`/empty and the walk sees a leaf.
        if !self.visible.peek() {
            return;
        }
        if let Some(child) = self.inner.child() {
            out.push(child.id());
        }
        if let Some(child) = self.ok.child() {
            out.push(child.id());
        }
        if let Some(child) = self.row_children.child() {
            out.push(child.id());
        }
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        // phase7.3 `p7-3-12` — the retained compat DRAIN (the Container / Dialog
        // template): hand the still-PENDING inner ModalDialog to the
        // `WidgetArena::insert_dyn` funnel — which RECURSIVELY fires the inner
        // dialog's OWN `register_children` (`p7-3-10`), draining its `Spacer`
        // content + OK action `Button` so the OK `Button` enters the arena two
        // hops down — then drain the templated `Text` rows through the same
        // funnel. Fires during THIS AboutDialog's own `insert_dyn`, so the body
        // exists at ZERO harness ticks.
        if self.inner.pending().is_some() {
            self.inner.realize(arena);
            self.ok.realize(arena);
            // One actual owner clips the whole template band. Individual rows
            // retain their 28px origins but may paint wrapped text across the
            // remaining band; the OK action and modal scrim are siblings.
            let rows = self.rows();
            let group = openapp_widget::build_arena::paint_build(|| {
                use openapp_widget::Sizable;
                let mut column = crate::column::column().gap(0.0);
                for row in rows {
                    column = column.child(
                        row.height(openapp_style::Dimension::Px(ROW_ADVANCE))
                            .min_height(openapp_style::Dimension::Px(ROW_ADVANCE)),
                    );
                }
                crate::container::container().clip_content().body(column)
            });
            self.row_children = openapp_widget::ChildSlot::deferred(group);
            self.row_children.realize(arena);
        }
    }

    fn forget_child(&mut self, id: WidgetId) {
        // Symmetric removal lifecycle (mirrors `Dialog::forget_child`): clear a
        // realized child's id when the arena drops its slot, so a post-remove
        // `children()` readback no longer emits the stale id.
        self.inner.forget(id);
        self.ok.forget(id);
        self.row_children.forget(id);
    }

    /// The about box is the modal, so the runtime
    /// mounts it (focus trap, dialog stack, Esc / outside-click) and commits
    /// it at the window rect. The control is the inner dialog's, handed over
    /// at construction; the inner dialog answers `None`.
    fn as_modal_control(&self) -> Option<openapp_widget::ModalControl> {
        Some(self.modal.clone())
    }

    /// The outside-click panel: the inner dialog's centered panel over this
    /// box (the inner dialog is placed over the whole box, see
    /// [`Self::structural_placement`]); hidden while `visible` is false.
    fn mapping(&self) -> openapp_widget::Mapping {
        // w5-62 — the fitted card (the shared fit cache), else — only on a
        // cold, unmeasured frame — the declared/60% card.
        let surface = openapp_widget::MappingValue::<Option<Size>>::from(self.fit.clone())
            .zip::<openapp_widget::LayoutStyle>(self.card_sizing)
            .with_bounds(|(fit, sizing), bounds| {
                Some(match fit {
                    Some(size) => center_card_in(bounds, size),
                    None => openapp_widget::dialog_panel_rect(bounds, &sizing),
                })
            });
        openapp_widget::Mapping::new()
            .surface(surface)
            .visible(self.visible.read_only())
    }

    /// Stop the cross-axis stretch so `solved_children` reports each
    /// row's TRUE intrinsic width (the fit measures the widest row); inert once
    /// the post-solve pass re-stamps the children `Absolute`.
    fn structural_children_align(&self) -> Option<openapp_widget::AlignItems> {
        Some(openapp_widget::AlignItems::Start)
    }

    /// `WindowRooted`, measured: as the modal, the about box is committed at
    /// the window rect wherever it is mounted
    /// (`behav_22::…::an_about_box_is_its_modal`). In the main tree its
    /// children would floor it at 0 × 14 — no content floor could make that
    /// box window-sized.
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        Some(openapp_widget::ContentFloor::window_rooted(
            "the about box is a modal: the runtime commits its box at the window rect and solves it in its own overlay tree",
        ))
    }

    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        // Heat 3 / U5-1 c — hidden (it then reports no children) or without a
        // body, it fills the box its parent gives it.
        if !self.visible.peek()
            || (self.inner.child().is_none()
                && self.row_children.child().is_none()
                && self.ok.child().is_none())
        {
            return Some(TaffyStyleContribution::IntrinsicFill);
        }
        if self.inner.child().is_none() && self.row_children.child().is_none() {
            return None;
        }
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }

    /// **Driver-independent body placement.** The connected
    /// solve assigns this AboutDialog its own box (`own_solved_size`, the
    /// overlay area, = the viewport when mounted as root); this hook places the
    /// inner `ModalDialog` at the FULL box (its `paint` draws the scrim and
    /// the centered panel chrome), the clipped rows container over the panel's
    /// content band above the action row, and the OK button at the panel's
    /// bottom-trailing corner (mirrored under RTL) — a post-solve absolute
    /// placement. The panel fits the rows (their widest intrinsic width by
    /// their stacked `ROW_ADVANCE`), written into the shared fit cache.
    /// [`Self::children`] reports the same three children.
    fn structural_placement(
        &self,
        direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        own_solved_size: Size,
        solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        if !self.visible.peek() {
            return None;
        }
        if self.inner.child().is_none() && self.row_children.child().is_none() {
            return None;
        }
        let bounds = openapp_geo::space::Rect::<openapp_geo::space::Local> {
            origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(0.0, 0.0),
            size: own_solved_size,
        };
        // w5-62 (R1) — the card FITS the rows: their widest intrinsic width by
        // their stacked advance, grown by the chrome a ModalDialog with an
        // action reserves (`wrapped_fit_target`), clamped like every card
        // (`dialog_fit_panel_rect`). Written into the SHARED fit cache, so the
        // inner dialog's card and this box's outside-click surface are this
        // rect. An unmeasured frame keeps a warm cache (or the 60% card cold).
        let rows: Vec<WidgetId> = self.row_children.id().into_iter().collect();
        let row_count =
            2 + usize::from(self.copyright.is_some()) + usize::from(self.credits.is_some());
        let widest = solved_children
            .iter()
            .filter(|c| rows.contains(&c.id))
            .map(|c| c.size.width)
            .fold(None, |acc: Option<f32>, w| {
                Some(acc.map_or(w, |a| a.max(w)))
            });
        // The OK slot: its measured width, floored like every action slot.
        let ok_w = self
            .ok
            .child()
            .and_then(|ok| solved_children.iter().find(|c| c.id == ok.id()))
            .map(|c| c.size.width)
            .filter(|w| w.is_finite() && *w > 0.0)
            .unwrap_or(crate::dialog::ACTION_MIN_WIDTH)
            .max(crate::dialog::ACTION_MIN_WIDTH);
        let content_rect = match widest {
            Some(width) => {
                let target = wrapped_fit_target(
                    Size {
                        width: width.max(ok_w),
                        height: row_count as f32 * ROW_ADVANCE,
                    },
                    self.content_padding.get(),
                );
                let card = openapp_widget::dialog_fit_panel_rect(bounds, &self.card_sizing, target);
                self.fit.set_if_changed(Some(card.size));
                card
            }
            None => match self.fit.peek() {
                Some(size) => center_card_in(bounds, size),
                None => dialog_content_rect(bounds),
            },
        };
        let inner = openapp_geo::ContentInsets::new(openapp_geo::Insets::uniform(
            self.content_padding.get(),
        ))
        .content_rect(content_rect);
        let (inner_x, inner_y, inner_w) = (inner.origin.x, inner.origin.y, inner.size.width);

        let mut children: Vec<StructuralChildPlacement> = Vec::with_capacity(3);
        // The inner ModalDialog fills the whole dialog box: its own paint draws
        // the scrim across `bounds` + the centered card, and its own
        // `structural_placement` places its OK action inside that card.
        if let Some(inner) = self.inner.child() {
            children.push(StructuralChildPlacement::new(inner.id(), bounds));
        }
        // Clip the actual rows subtree to the available band above the OK
        // action. Its Column preserves declaration order and fixed row advance.
        if let Some(rows) = self.row_children.child() {
            children.push(StructuralChildPlacement::new(
                rows.id(),
                openapp_geo::space::Rect::<openapp_geo::space::Local>::new(
                    inner_x,
                    inner_y,
                    inner_w,
                    (inner.size.height - ACTION_ROW_HEIGHT).max(0.0),
                ),
            ));
        }
        // w5-62 — the OK action at the card's bottom-trailing corner (mirrored
        // under RTL), the slot the inner dialog's action row gave it.
        if let Some(ok) = self.ok.child() {
            let slot = openapp_geo::space::Rect::<openapp_geo::space::Local> {
                origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(
                    inner.origin.x + inner.size.width - ok_w,
                    inner.origin.y + inner.size.height - ACTION_ROW_HEIGHT,
                ),
                size: Size {
                    width: ok_w,
                    height: ACTION_ROW_HEIGHT,
                },
            };
            children.push(StructuralChildPlacement::visual(
                ok.id(),
                direction.visual(inner, slot),
                false,
            ));
        }
        Some(StructuralPlacement::new(children))
    }

    /// AccessKit accessibility-node override — the SOLE published dialog node.
    ///
    /// Carries the templated content in the node's **value** (a combined
    /// "AppName — Version X — Copyright…" string, bug #19 fix). The
    /// `openapp-a11y` translator maps `AccessibilityNode.value` ->
    /// `accesskit::Node::set_value` (openapp-a11y/src/lib.rs:432), so the
    /// content surfaces on the published AX tree and an AT client (VoiceOver)
    /// reads it instead of just the dialog name. The role / name / `is_modal`
    /// flag are stored on `AboutDialog` itself (the held `ModalDialog` — drained
    /// into the arena — is NOT AT-opted, so this is the single Dialog node,
    /// so this is the single Dialog node). Its name is the catalog's
    /// `about-dialog-name`, read in the node's tracked scope (a live language
    /// change republishes it); a declared role / name (`Accessible`)
    /// wins in the runtime's fold.
    fn accessibility(&self) -> Option<AccessibilityNode> {
        let role = openapp_a11y::AxRole::Dialog;
        let state = AxState::default().with_is_modal(true);
        Some(
            AccessibilityNode::new(role)
                .with_name(Some(tr!("about-dialog-name").into_owned()))
                .with_value(self.ax_value())
                .with_state(state),
        )
    }
}
