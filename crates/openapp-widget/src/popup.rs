//! [`Popup`] + [`PopupAnchor`] — the foundation popup primitive.
//!
//! Every popup-shaped surface in the framework is a [`Popup`] around its
//! content: context menus, the in-canvas menu-bar fallback, the command
//! palette, dropdown and combo-box lists, pickers and popovers. There are no
//! parallel popup implementations per surface. Toasts are NOT popups (they sit
//! on the window-overlay layer with no anchor relationship).
//!
//! # Sanctioned pattern: custom pickers & drag-to-size surfaces
//!
//! A [`Popup`] takes any [`Widget`] as its content, so it is ALSO the
//! sanctioned home for a **bespoke interactive picker that opens like a
//! menu but is not a menu item** — a hoverable/drag NxM cell grid (the
//! Google-Docs / Word "Insert ▸ Table" sizer), a color wheel, a date grid,
//! a mini live-search panel. These do NOT belong in a
//! [`MenuDef`](openapp_platform_services::MenuDef): a `MenuItem` is a data
//! description that lowers to a native `NSMenu` and re-installs on every
//! reactive change, so it has no custom-widget variant by design (see
//! [`openapp_platform_services::MenuItem`]).
//!
//! The recipe:
//!
//! 1. Write an ordinary [`Widget`] with signal state, declarative geometry
//!    and a result Signal or Event.
//! 2. Keep one open Signal and mount a [`crate::PopupWhen`] child whose
//!    factory builds `Popup::new(picker)`. A directional declaration defaults
//!    to the real host parent unless an explicit target is supplied.
//! 3. The trigger and selection routes write that Signal. The shared
//!    controller also resets it on Escape, outside click and owner retirement.
//!
//! A custom picker built this way sits as a **peer** of your
//! `MenuDef`-based menus on the same overlay z-layer, rather than fighting
//! the menu data model. See the `examples/table-size-picker` crate for a
//! complete drag-to-size grid.
//!
//! # Architecture: in-canvas overlay z-layer
//!
//! Popups are tracked on a per-window popup stack, the same shape as the
//! modal-dialog stack. Open: push entry + push focus scope + snapshot prior
//! focus. Dismiss: pop entry + pop focus scope + restore prior focus.
//!
//! The runtime's [`Runtime::dispatch_event`] consults the popup stack
//! BEFORE the dialog stack: MouseDown outside the topmost popup bounds +
//! `dismiss_on_outside_click` → dismiss; KeyDown Escape +
//! `dismiss_on_escape` → dismiss. Inside-clicks fall through to generic
//! dispatch so the popup's content widgets receive their events.
//!
//! # Focus management
//!
//! Reuses [`crate::FocusManager::push_scope`] /
//! [`crate::FocusManager::pop_scope`]. The prior focused widget is
//! snapshotted on push and restored on pop.

use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::{Insets, Point, Rect, Size, WidgetId};
use openapp_platform::{EventResult, UiEvent};
use openapp_signals::{Event, Signal};

use crate::arena::WidgetArena;
use crate::build_arena::Child;
use crate::event::EventCtx;
use crate::paint::PaintCtx;
use crate::widget::{Renderable, Widget};

// ────────────────────────────────────────────────────────────────────────
// PopupAnchor
// ────────────────────────────────────────────────────────────────────────

/// A live region in one mounted owner's local coordinates. Native placement
/// is resolved only by the receiving runtime through that owner's Frame.
/// The reader receives canonical local bounds and must not capture the widget.
#[derive(Clone)]
pub struct PopupRegion {
    bounds: crate::GeometryBounds,
    read: std::rc::Rc<
        dyn Fn(
            openapp_geo::space::Rect<openapp_geo::space::Local>,
        ) -> Option<openapp_geo::space::Rect<openapp_geo::space::Local>>,
    >,
    point: bool,
}
impl std::fmt::Debug for PopupRegion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PopupRegion")
            .field("point", &self.point)
            .finish_non_exhaustive()
    }
}
// Equality is declaration identity, not the current geometry read from its owner.
// Clones preserve that identity; source changes still invalidate their real readers.
impl PartialEq for PopupRegion {
    fn eq(&self, other: &Self) -> bool {
        self.point == other.point && std::rc::Rc::ptr_eq(&self.read, &other.read)
    }
}
impl PopupRegion {
    /// Declare live local attachment geometry owned by `bounds`' mounted node.
    /// The reader receives canonical local bounds on each placement resolution.
    /// It should capture input handles rather than the widget itself. No reader
    /// runs after the binding retires; native placement requires the receiving
    /// runtime's matching window, bounds domain and invertible owner frame.
    pub fn new(
        bounds: crate::GeometryBounds,
        read: impl Fn(
                openapp_geo::space::Rect<openapp_geo::space::Local>,
            ) -> Option<openapp_geo::space::Rect<openapp_geo::space::Local>>
            + 'static,
    ) -> Self {
        Self {
            bounds,
            read: std::rc::Rc::new(read),
            point: false,
        }
    }
    /// Inspect the actual local geometry without claiming a native coordinate.
    pub fn local_rect(&self) -> Option<openapp_geo::space::Rect<openapp_geo::space::Local>> {
        (self.read)(self.bounds.local()?)
    }
    /// Attach to the region's physical trailing top corner as an AtPoint popup.
    /// Direction and geometry are read live when the native placement resolves.
    pub fn trailing_point(self) -> Self {
        let bounds = self.bounds.clone();
        let source = self.clone();
        Self {
            bounds,
            point: true,
            read: std::rc::Rc::new(move |_| {
                let row = source.local_rect()?;
                let rtl = source.bounds.direction()?.is_rtl();
                Some(openapp_geo::space::Rect::new(
                    if rtl {
                        row.origin.x
                    } else {
                        row.origin.x + row.size.width
                    },
                    row.origin.y,
                    0.0,
                    0.0,
                ))
            }),
        }
    }
    pub(crate) fn owner_id(&self) -> Option<WidgetId> {
        Some(self.bounds.popup_owner()?.widget)
    }
    pub(crate) fn resolve(
        &self,
        arena: &WidgetArena,
        bounds: &crate::hit_test::WidgetBounds,
    ) -> Option<(Rect, bool)> {
        let owner = self.bounds.popup_owner()?;
        // An equal numeric WidgetId in another runtime is never authority.
        if arena.owning_window_raw()? != owner.window.raw().get() {
            return None;
        }
        let chain = crate::hit_test::recipient_ancestry(arena, bounds, owner.widget);
        let sticky = arena.mappings.published(owner.widget)?.sticky;
        let frame = crate::Frame::for_mapping(arena, bounds, owner.widget, &chain, sticky)?;
        let local = self.local_rect()?;
        let points = [
            (local.origin.x, local.origin.y),
            (local.origin.x + local.size.width, local.origin.y),
            (local.origin.x, local.origin.y + local.size.height),
            (
                local.origin.x + local.size.width,
                local.origin.y + local.size.height,
            ),
        ]
        .map(|(x, y)| {
            // to_window checks the owner, bounds domain, frame and singularity.
            self.bounds
                .to_window(&frame, openapp_geo::space::Point::new(x, y))
        });
        let [Some(a), Some(b), Some(c), Some(d)] = points else {
            return None;
        };
        let points = [a, b, c, d];
        let left = points.iter().map(|p| p.x).fold(f32::INFINITY, f32::min);
        let top = points.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
        let right = points.iter().map(|p| p.x).fold(f32::NEG_INFINITY, f32::max);
        let bottom = points.iter().map(|p| p.y).fold(f32::NEG_INFINITY, f32::max);
        Some((Rect::new(left, top, right - left, bottom - top), self.point))
    }
}

/// Anchor descriptor for [`Popup`] — describes where the popup positions
/// itself relative to its trigger / pointer.
///
/// `#[non_exhaustive]`, so a corner or other placement can be added without a
/// breaking change. A context menu opens `AtPoint`, a dropdown list `Below`
/// its trigger, the command palette at `WindowCenter`.
///
/// The `offset` field on every directional variant is a [`Point`] used as
/// a 2D vector (logical pixels), the same 2D-offset shape `Rect::offset`
/// takes.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum PopupAnchor {
    /// Popup positioned directly below the trigger's bounds.
    ///
    /// The popup's leading edge aligns with the trigger's leading edge.
    /// LTR origin: `(target.x + offset.x, target.bottom + offset.y)`; RTL
    /// aligns the right edges and applies the horizontal offset toward the left.
    #[non_exhaustive]
    Below {
        /// Per-axis offset applied to the resolved origin. `(0, 0)` is
        /// the canonical "flush against the trigger" placement.
        offset: Point,
    },
    /// Popup positioned directly above the trigger's bounds.
    ///
    /// Leading edges align as for Below. LTR origin: `(target.x + offset.x,
    /// target.top - popup.height + offset.y)`; RTL aligns right edges.
    #[non_exhaustive]
    Above {
        /// Per-axis offset applied to the resolved origin.
        offset: Point,
    },
    /// Popup positioned to the left of the trigger.
    ///
    /// Resolved origin: `(target.left - popup.width + offset.x,
    /// target.y + offset.y)`.
    #[non_exhaustive]
    Left {
        /// Per-axis offset applied to the resolved origin.
        offset: Point,
    },
    /// Popup positioned to the right of the trigger.
    ///
    /// Resolved origin: `(target.right + offset.x, target.y +
    /// offset.y)`.
    #[non_exhaustive]
    Right {
        /// Per-axis offset applied to the resolved origin.
        offset: Point,
    },
    /// Popup attached at its top-leading corner to an explicit window-local point.
    /// In RTL the point is the popup's top-right corner.
    ///
    /// The canonical ContextMenu consumer shape: right-click event
    /// position is captured and the popup opens at the click site
    /// directly. No trigger bounds are consulted; the `target_bounds`
    /// argument to [`resolve_anchor`] is ignored when this variant is
    /// active.
    AtPoint(Point),
    /// Popup centered in the window's content viewport, independent of any
    /// trigger.
    ///
    /// The canonical anchor for a **command-driven** modal — one opened from
    /// a menu item / keyboard shortcut / any `Signal<bool>` flip that has no
    /// triggering widget rect (see [`crate::popup_when`]). Like
    /// [`Self::AtPoint`], the `target_bounds` argument to [`resolve_anchor`]
    /// is ignored; the resolved origin is
    /// `(viewport.center - popup_size/2) + offset`, then clamped so a popup
    /// larger than the viewport pins to the viewport origin rather than
    /// escaping top-left. A `CommandPalette`-style top-biased placement is a
    /// negative-`y` `offset`.
    #[non_exhaustive]
    WindowCenter {
        /// Per-axis offset applied to the centered origin (logical pixels).
        /// `(0, 0)` is the exact viewport center.
        offset: Point,
    },
}

impl PopupAnchor {
    /// Convenience constructor — `Below { offset: Point::ZERO }`.
    pub fn below() -> Self {
        Self::Below {
            offset: Point::ZERO,
        }
    }
    /// Convenience constructor — `Above { offset: Point::ZERO }`.
    pub fn above() -> Self {
        Self::Above {
            offset: Point::ZERO,
        }
    }
    /// Convenience constructor — `Left { offset: Point::ZERO }`.
    pub fn left() -> Self {
        Self::Left {
            offset: Point::ZERO,
        }
    }
    /// Convenience constructor — `Right { offset: Point::ZERO }`.
    pub fn right() -> Self {
        Self::Right {
            offset: Point::ZERO,
        }
    }
    /// Convenience constructor — `AtPoint(point)`.
    pub fn at_point(point: Point) -> Self {
        Self::AtPoint(point)
    }
    /// Convenience constructor — `WindowCenter { offset: Point::ZERO }` (the
    /// exact viewport center). The default anchor for a command-driven modal
    /// with no trigger rect.
    pub fn window_center() -> Self {
        Self::WindowCenter {
            offset: Point::ZERO,
        }
    }

    /// This anchor with its per-axis `offset` (logical pixels): for the
    /// directional anchors (`Below` / `Above` / `Left` / `Right`) and
    /// [`Self::WindowCenter`] the offset replaces the variant's own; for
    /// [`Self::AtPoint`] it moves the explicit point. Chains on a
    /// constructor: `PopupAnchor::below().with_offset(Point::new(8.0, 4.0))`.
    pub fn with_offset(self, offset: Point) -> Self {
        match self {
            Self::Below { .. } => Self::Below { offset },
            Self::Above { .. } => Self::Above { offset },
            Self::Left { .. } => Self::Left { offset },
            Self::Right { .. } => Self::Right { offset },
            Self::AtPoint(p) => Self::AtPoint(Point::new(p.x + offset.x, p.y + offset.y)),
            Self::WindowCenter { .. } => Self::WindowCenter { offset },
        }
    }
}

// ────────────────────────────────────────────────────────────────────────
// resolve_anchor + flip-on-overflow
// ────────────────────────────────────────────────────────────────────────

/// **The rect a directional anchor resolves against: the target's box grown
/// by its armed ink reach along the anchor's own axis**.
///
/// `reach` is the target's [`crate::Widget::paint_overflow`] — the ink it
/// may draw outside its box, the focus ring included, armed whether or not
/// it is drawn this frame (so the popup never jumps when focus moves). A
/// `Below` / `Above` popup clears the reach on BOTH vertical edges (a flip
/// clears it too) and keeps the box's x; a `Left` / `Right` popup clears
/// both horizontal edges and keeps its y. No popup ever covers its
/// trigger's ring, and no picker carries an offset for it. `AtPoint` and
/// `WindowCenter` do not read the target: unchanged.
pub(crate) fn anchor_target_past_reach(anchor: PopupAnchor, target: Rect, reach: Insets) -> Rect {
    let (top, right, bottom, left) = (
        reach.top.max(0.0),
        reach.right.max(0.0),
        reach.bottom.max(0.0),
        reach.left.max(0.0),
    );
    match anchor {
        PopupAnchor::Below { .. } | PopupAnchor::Above { .. } => Rect {
            origin: Point::new(target.origin.x, target.origin.y - top),
            size: Size {
                width: target.size.width,
                height: target.size.height + top + bottom,
            },
        },
        PopupAnchor::Left { .. } | PopupAnchor::Right { .. } => Rect {
            origin: Point::new(target.origin.x - left, target.origin.y),
            size: Size {
                width: target.size.width + left + right,
                height: target.size.height,
            },
        },
        PopupAnchor::AtPoint(_) | PopupAnchor::WindowCenter { .. } => target,
    }
}

/// Resolve a [`PopupAnchor`] descriptor into the popup's window-local
/// rectangle, applying flip-on-overflow when the preferred direction
/// would push the popup past `viewport`'s bounds.
///
/// # Algorithm
///
/// 1. Compute the preferred origin using the variant's per-direction
///    formula (e.g. `Below`: `(target.x, target.bottom)`).
/// 2. Build the candidate rect = preferred origin + `popup_size`.
/// 3. If the candidate rect fits inside `viewport`, return it.
/// 4. Otherwise compute the opposite-direction rect (`Below` ↔ `Above`;
///    `Left` ↔ `Right`). If the flipped rect fits, return it.
/// 5. Otherwise pick the side with more space and clamp the rect's
///    origin so the rect stays inside `viewport`. `AtPoint` clamps
///    directly (no flip).
///
/// This is the CSS-popper-style flip heuristic; the same shape powers
/// `floating-ui` (the web reference). Flip-on-overflow is what keeps a
/// dropdown list near the bottom edge of the window on screen.
///
/// # Parameters
///
/// - `direction`: resolved layout direction for logical leading-edge alignment.
/// - `anchor`: caller-supplied anchor descriptor.
/// - `target_bounds`: trigger widget's bounds in window-local coords.
///   Ignored for [`PopupAnchor::AtPoint`].
/// - `popup_size`: size the popup wants to occupy (from the popup's
///   `Renderable::layout` pass).
/// - `viewport`: window-local viewport bounds (typically the root
///   widget's bounds — i.e. the window's content area).
///
/// # Returns
///
/// The window-local rectangle the popup paints into.
pub fn resolve_anchor(
    direction: openapp_geo::LayoutDirection,
    anchor: PopupAnchor,
    target_bounds: Rect,
    popup_size: Size,
    viewport: Rect,
) -> Rect {
    let preferred = compute_preferred_rect(direction, anchor, target_bounds, popup_size, viewport);
    if rect_fits_in_viewport(preferred, viewport) {
        return preferred;
    }
    // Try the flipped direction.
    if let Some(flipped_anchor) = flip_direction(anchor) {
        let flipped = compute_preferred_rect(
            direction,
            flipped_anchor,
            target_bounds,
            popup_size,
            viewport,
        );
        if rect_fits_in_viewport(flipped, viewport) {
            return flipped;
        }
        // Neither side fits — pick the side with more space and clamp.
        let preferred_space = direction_space(anchor, target_bounds, viewport);
        let flipped_space = direction_space(flipped_anchor, target_bounds, viewport);
        let candidate = if flipped_space > preferred_space {
            flipped
        } else {
            preferred
        };
        return clamp_to_viewport(candidate, viewport);
    }
    // AtPoint or no opposite — clamp.
    clamp_to_viewport(preferred, viewport)
}

/// Compute the candidate rect for the given anchor without considering
/// viewport overflow. `viewport` is consulted only by
/// [`PopupAnchor::WindowCenter`] (the directional variants + `AtPoint`
/// position against `target` / their own point).
fn compute_preferred_rect(
    direction: openapp_geo::LayoutDirection,
    anchor: PopupAnchor,
    target: Rect,
    popup_size: Size,
    viewport: Rect,
) -> Rect {
    let rect = match anchor {
        PopupAnchor::Below { offset } => Rect {
            origin: Point::new(
                target.origin.x + offset.x,
                target.origin.y + target.size.height + offset.y,
            ),
            size: popup_size,
        },
        PopupAnchor::Above { offset } => Rect {
            origin: Point::new(
                target.origin.x + offset.x,
                target.origin.y - popup_size.height + offset.y,
            ),
            size: popup_size,
        },
        PopupAnchor::Left { offset } => Rect {
            origin: Point::new(
                target.origin.x - popup_size.width + offset.x,
                target.origin.y + offset.y,
            ),
            size: popup_size,
        },
        PopupAnchor::Right { offset } => Rect {
            origin: Point::new(
                target.origin.x + target.size.width + offset.x,
                target.origin.y + offset.y,
            ),
            size: popup_size,
        },
        PopupAnchor::AtPoint(p) => Rect {
            origin: p,
            size: popup_size,
        },
        PopupAnchor::WindowCenter { offset } => Rect {
            origin: Point::new(
                viewport.origin.x + (viewport.size.width - popup_size.width) * 0.5 + offset.x,
                viewport.origin.y + (viewport.size.height - popup_size.height) * 0.5 + offset.y,
            ),
            size: popup_size,
        },
    };
    match anchor {
        PopupAnchor::Below { .. } | PopupAnchor::Above { .. } => {
            direction.anchor_window(target, rect)
        }
        PopupAnchor::AtPoint(point) => {
            direction.anchor_window(Rect::new(point.x, point.y, 0.0, 0.0), rect)
        }
        PopupAnchor::Left { .. } | PopupAnchor::Right { .. } | PopupAnchor::WindowCenter { .. } => {
            rect
        }
    }
}

/// `true` when `rect`'s bounds are fully inside `viewport`.
fn rect_fits_in_viewport(rect: Rect, viewport: Rect) -> bool {
    rect.origin.x >= viewport.origin.x
        && rect.origin.y >= viewport.origin.y
        && rect.origin.x + rect.size.width <= viewport.origin.x + viewport.size.width
        && rect.origin.y + rect.size.height <= viewport.origin.y + viewport.size.height
}

/// Returns the opposite-direction anchor for the four directional
/// variants. [`PopupAnchor::AtPoint`] returns `None` (no opposite —
/// clamp instead).
fn flip_direction(anchor: PopupAnchor) -> Option<PopupAnchor> {
    match anchor {
        PopupAnchor::Below { offset } => Some(PopupAnchor::Above { offset }),
        PopupAnchor::Above { offset } => Some(PopupAnchor::Below { offset }),
        PopupAnchor::Left { offset } => Some(PopupAnchor::Right { offset }),
        PopupAnchor::Right { offset } => Some(PopupAnchor::Left { offset }),
        // No opposite direction — `resolve_anchor` clamps a centered popup
        // that overflows (an oversized popup) instead of flipping.
        PopupAnchor::AtPoint(_) | PopupAnchor::WindowCenter { .. } => None,
    }
}

/// Space available in the anchor's direction (used to break ties when
/// neither preferred nor flipped fits).
fn direction_space(anchor: PopupAnchor, target: Rect, viewport: Rect) -> f32 {
    match anchor {
        PopupAnchor::Below { .. } => {
            (viewport.origin.y + viewport.size.height) - (target.origin.y + target.size.height)
        }
        PopupAnchor::Above { .. } => target.origin.y - viewport.origin.y,
        PopupAnchor::Right { .. } => {
            (viewport.origin.x + viewport.size.width) - (target.origin.x + target.size.width)
        }
        PopupAnchor::Left { .. } => target.origin.x - viewport.origin.x,
        // Never consulted: `flip_direction` returns `None` for these, so
        // `resolve_anchor` clamps rather than reaching the space tie-break.
        PopupAnchor::AtPoint(_) | PopupAnchor::WindowCenter { .. } => 0.0,
    }
}

/// Clamp `rect`'s origin so it stays inside `viewport`. Width/height are
/// unchanged (callers are responsible for sizing popups to fit if
/// necessary).
fn clamp_to_viewport(rect: Rect, viewport: Rect) -> Rect {
    let max_x = (viewport.origin.x + viewport.size.width - rect.size.width).max(viewport.origin.x);
    let max_y =
        (viewport.origin.y + viewport.size.height - rect.size.height).max(viewport.origin.y);
    let x = rect.origin.x.clamp(viewport.origin.x, max_x);
    let y = rect.origin.y.clamp(viewport.origin.y, max_y);
    Rect {
        origin: Point::new(x, y),
        size: rect.size,
    }
}

// ────────────────────────────────────────────────────────────────────────
// Popup
// ────────────────────────────────────────────────────────────────────────

/// Type-erased dismiss callback handle stored on a [`Popup`] and on the
/// runtime's `PopupStackEntry`. `Rc<dyn Fn(PopupDismissReason)>` so the
/// runtime can deliver the
/// already-computed [`PopupDismissReason`] to the user closure — describing
/// WHY the popup dismissed (Escape vs. OutsideClick vs. Programmatic) — while
/// user code retains the original handle.
pub(crate) type PopupDismissHandler = Rc<dyn Fn(PopupDismissReason) + 'static>;

/// A popup's focus ROLE — how it relates to keyboard focus while it is open.
///
/// The role, not the popup's content, decides: a menu has nothing focusable
/// and still owns the keyboard, while a combobox's candidate list has nothing
/// focusable and must leave the keyboard with the field being edited.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[non_exhaustive]
pub enum PopupFocus {
    /// The popup owns the keyboard while it is open — a menu, a picker, a
    /// modal surface. It pushes a TRAPPING focus scope: Tab cycles only inside
    /// it, a widget focused behind it is blurred from the next ring rebuild
    /// on (so typing cannot reach it), and that widget gets focus back when
    /// the popup is dismissed. The default.
    #[default]
    Modal,
    /// The popup is an ACCESSORY of a widget that stays in edit — a
    /// combobox's candidate list. It pushes a NON-trapping scope: the widget
    /// focused behind it keeps focus and its keystrokes, Tab still cycles the
    /// window, and the popup's own focusables (if any) join the ring after the
    /// window's. It never takes focus, so it gives none back on dismiss.
    Accessory,
}

/// What happens to a dismissing OUTSIDE-click — the click that lands beyond an
/// open popup's bounds. Orthogonal to [`Popup::dismiss_on_outside_click`]
/// (whether that click also closes the popup); this decides whether the click
/// is swallowed or reaches the control under the pointer.
///
/// The trade-off is native fidelity vs. form-flow: a *command* surface (menu,
/// context menu, palette) must EAT the click so an accidental press never fires
/// something behind it; a *value picker* in a data-entry flow wants the click
/// to carry through into the next field so filling a form isn't a double-click
/// stutter. [`Self::ToInputs`] threads that needle — it delivers ONLY to
/// text-editing controls, so a picker's dismiss focuses the next field in one
/// click but a click onto a button is still eaten (no accidental activation).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[non_exhaustive]
pub enum OutsideClickDelivery {
    /// EAT the click (NSPopover / NSMenu default). It closes the popup (when
    /// [`Popup::dismiss_on_outside_click`]) and is swallowed — nothing under the
    /// pointer sees it. The right policy for menus, context menus, MenuButton,
    /// the command palette, and transient info popovers.
    #[default]
    Eat,
    /// Deliver the click ONLY when it lands on a **text-editing control** (a
    /// widget with a registered [`crate::CaretView`] — a text field / area, a
    /// Combobox's inner field); otherwise EAT it. The form-flow policy: a
    /// picker's dismiss focuses the next field (and drops the caret where you
    /// clicked) in ONE click, but a click onto a button or empty space is still
    /// eaten, so no action ever fires by accident. The default for the
    /// form-control pickers (`Dropdown` / `Combobox`).
    ToInputs,
    /// Deliver the click to WHATEVER is under the pointer — full fall-through to
    /// the generic dispatch, so a button behind the popup CAN fire. The raw
    /// escape hatch (and the find-bar's "release focus to the document but stay
    /// open" shape, paired with `dismiss_on_outside_click(false)`); spend it
    /// deliberately.
    Anywhere,
}

/// The popup widget — the foundation popup primitive.
///
/// Wraps a single content widget rendered in a per-window overlay
/// z-layer after the normal paint pass but before the FindBar / modal
/// dialog overlays. Caller-controlled anchor placement (relative to a
/// trigger widget or an explicit point) + caller-controlled dismiss
/// policies (Esc / outside-click).
///
/// # Construction
///
/// ```ignore
/// use openapp_widget::{Popup, PopupAnchor};
///
/// // Wrap any `Widget` as popup content.
/// let popup = Popup::new(my_menu_widget)
///     .anchor(PopupAnchor::below())
///     .dismiss_on_outside_click(true)
///     .dismiss_on_escape(true);
/// ```
///
/// # Lifecycle (in-canvas overlay)
///
/// 1. **Construction** — `Popup::new(content)` stores the content +
///    default policies. No runtime interaction yet.
/// 2. **Mount** — the canonical production route is the
///    [`crate::Runtime::push_popup`] wrapper (consumes the built
///    `Popup` by value, inserts it into the arena, pushes a focus
///    scope, and snapshots the prior focused widget), reached in
///    production through [`crate::PopupWhen`] for signal-owned popups.
///    Framework point context requests also delegate to this receiving-runtime
///    wrapper. It emits `popup::open` trace events.
/// 3. **Dispatch** — the runtime's [`crate::Runtime::dispatch_event`]
///    consults `popup_stack.last()` BEFORE the dialog-stack arm. Outside
///    MouseDown / Escape KeyDown → [`crate::Runtime::dismiss_topmost_popup`].
/// 4. **Dismiss** — pop entry + pop focus scope + restore prior focus +
///    run the widget-internal dismiss relay, then fire [`Popup::dismissed`].
///
/// # Content
///
/// Any widget can be popup content; [`Popup::new`] erases it to a boxed
/// widget, so `Popup` itself is not generic.
pub struct Popup {
    /// Reactive anchor descriptor. Read each frame via
    /// [`crate::PaintCtx`]'s implicit subscription scope so a
    /// changing a caller-bound source triggers a re-layout. The source is
    /// read-only to the popup observer.
    pub(crate) anchor: crate::MaybeSignal<PopupAnchor>,
    /// An explicit reactive PopupWhen override follows a replacement host's
    /// source through the existing re-pointable observer, without value copies.
    pub(crate) signal_anchor: Option<crate::Attached<Option<crate::MaybeSignal<PopupAnchor>>>>,
    pub(crate) signal_anchor_target: Option<crate::Attached<Option<WidgetId>>>,
    // Explicit declaration or live host binding, plus the one implicit host slot.
    explicit_target: Option<ExplicitTarget>,
    pub(crate) region: Option<crate::MaybeSignal<PopupRegion>>,
    pub(crate) signal_region: Option<crate::Attached<Option<crate::MaybeSignal<PopupRegion>>>>,
    /// PENDING popup content (phase7.3-popup-arena-migration — the
    /// arena-sole-owner dual-mode slot, mirroring [`crate::Dialog`]).
    /// `Some` only while the content is still a value box: [`Self::new`]
    /// value-boxes it (Popup is constructed in an event handler with no
    /// live build cx — the witness `behav_popup_reactive_content_severed`
    /// builds `Popup::new(reactive_content(key))` with NO `scope_run` — so
    /// adopt-at-construction is neither available nor safe here). Drained by
    /// the retained [`Widget::register_children`] compat drain when this
    /// Popup is itself inserted into a [`WidgetArena`] (the canonical
    /// `push_popup` → `insert_dyn_scoped` mount). Boxed as `Box<dyn Widget>`
    /// so any widget can be the content (`Menu`, `List<Item>`, a reactive
    /// `Dynamic`/`ForEach`/`CrossFade`, …).
    content: Option<Box<dyn Widget>>,
    /// The content's canonical arena id (a typed [`Child`]), established by
    /// the drain. `None` only pre-drain (a direct, never-mounted use) or
    /// after [`Widget::forget_child`]. Once realized, the content is a
    /// first-class arena node reached by the live `children()` walk +
    /// painted by the runtime's overlay detached-subtree descent
    /// — NOT by an inline `self.content.paint` severance.
    content_child: Option<Child>,
    /// `true` (default) → outside-click MouseDown dismisses the popup.
    pub dismiss_on_outside_click: bool,
    /// What happens to the dismissing outside-click: [`OutsideClickDelivery::Eat`]
    /// (default — swallow it), [`OutsideClickDelivery::ToInputs`] (deliver only
    /// to a text-editing control under the pointer — the form-flow policy the
    /// pickers use), or [`OutsideClickDelivery::Anywhere`] (full fall-through).
    /// Orthogonal to `dismiss_on_outside_click`. See `Runtime`'s popup-stack
    /// MouseDown arm.
    pub outside_click_delivery: OutsideClickDelivery,
    /// `true` (default) → Escape KeyDown dismisses the popup.
    pub dismiss_on_escape: bool,
    /// Crate-INTERNAL synchronous dismiss relay (fires exactly once per
    /// dismissal, on every path). There is NO builder for it: the
    /// signal-popup controller composes its lifecycle relay here. Cross-crate consumers declare their in-sweep
    /// resets as data via [`Popup::reset_on_dismiss`]
    /// and observe through [`Popup::dismissed`].
    pub(crate) on_dismiss: PopupDismissHandler,
    /// Declarative dismiss resets: each entry is ONE `signal := value` write the runtime relay
    /// performs synchronously on every dismissal path before the internal
    /// binding relay and [`Popup::dismissed`] notification.
    /// Built by [`Popup::reset_on_dismiss`] from a `(Signal<T>, T)` pair — data,
    /// not a handler.
    pub(crate) dismiss_resets: Vec<Rc<dyn Fn()>>,
    /// The consumer-facing dismiss channel:
    /// the lazily-minted [`Event`] behind [`Popup::dismissed`]. `Rc`-shared so
    /// the runtime's popup-stack relay (which owns the popup after
    /// `push_popup` moves it into the arena) can fire it, and so a
    /// [`crate::PopupWhen`] host can hand every popup it mints the SAME slot.
    pub(crate) dismissed: Rc<crate::LazyEvent<PopupDismissReason>>,
    /// **Autofocus opt-in.** When `true`, [`crate::Runtime::push_popup`] places
    /// initial focus on the FIRST focusable descendant of this popup's content
    /// at mount time, so a keyboard-first modal (a dialog with a text field, an
    /// arrow-navigable grid) receives the very first keystroke inside its
    /// trapping scope. `false` (the default) leaves focus unset inside the
    /// popup: **from the next ring rebuild onward** the trapping scope blurs the
    /// widget behind it, so steady-state keystrokes cannot reach it — but note
    /// the scope is pushed by the deferred `push_popup` drain which runs AFTER
    /// this frame's `rebuild_tab_ring`, so a non-autofocus popup leaves a
    /// one-frame window in which a keystroke can still fall through the
    /// (non-blocking) popup body to the still-focused widget behind. For a
    /// keyboard-first or security-sensitive modal use `autofocus`: its
    /// synchronous focus move in `push_popup` closes that window entirely.
    /// No-op when the content has no focusable descendant (a pointer-only
    /// picker).
    pub(crate) autofocus: bool,
    /// The popup's focus role ([`PopupFocus`]); [`PopupFocus::Modal`] unless
    /// [`Self::focus_role`] says otherwise.
    pub(crate) focus_role: PopupFocus,
    pub(crate) restore_focus_target: Option<WidgetId>,
    /// Lazy-init flag — first layout pass after construction may
    /// observe an inconsistent state if `anchor`'s underlying signal
    /// hasn't been subscribed yet. The layout body handles this case
    /// explicitly. Mirrors `ModalDialog::initial_visible_handled`.
    #[allow(dead_code)]
    initial_anchor_handled: Cell<bool>,
}

pub(crate) fn read_effective_anchor(
    attached: Option<&crate::Attached<Option<crate::MaybeSignal<PopupAnchor>>>>,
    fallback: &crate::MaybeSignal<PopupAnchor>,
    tracked: bool,
) -> PopupAnchor {
    let source = attached
        .and_then(|source| if tracked { source.get() } else { source.peek() })
        .flatten();
    match source {
        Some(source) => {
            if tracked {
                source.get()
            } else {
                source.peek()
            }
        }
        None => {
            if tracked {
                fallback.get()
            } else {
                fallback.peek()
            }
        }
    }
}
pub(crate) fn anchor_is_directional(anchor: PopupAnchor) -> bool {
    matches!(
        anchor,
        PopupAnchor::Below { .. }
            | PopupAnchor::Above { .. }
            | PopupAnchor::Left { .. }
            | PopupAnchor::Right { .. }
    )
}
impl Popup {
    /// The declared anchor source, read-only even when the app bound a signal.
    pub fn anchor_source(&self) -> crate::MaybeSignal<PopupAnchor> {
        let attached = self.signal_anchor.clone();
        let fallback = self.anchor.clone();
        crate::MaybeSignal::computed(move || {
            read_effective_anchor(attached.as_ref(), &fallback, true)
        })
    }

    pub(crate) fn effective_anchor(&self, tracked: bool) -> PopupAnchor {
        read_effective_anchor(self.signal_anchor.as_ref(), &self.anchor, tracked)
    }
    pub(crate) fn effective_region(&self, tracked: bool) -> Option<PopupRegion> {
        let source = self.signal_region.as_ref().and_then(|slot| {
            if tracked {
                slot.get().flatten()
            } else {
                slot.peek().flatten()
            }
        });
        source.or_else(|| self.region.clone()).map(|source| {
            if tracked {
                source.get()
            } else {
                source.peek()
            }
        })
    }
    /// An explicit null target remains explicit; only an absent declaration
    /// permits the host's implicit directional anchor.
    pub(crate) fn effective_explicit_target(&self, tracked: bool) -> Option<Option<WidgetId>> {
        let source = self
            .explicit_target
            .as_ref()
            .and_then(|target| match target {
                ExplicitTarget::Declared(source) => Some(source.clone()),
                ExplicitTarget::Bound(slot) => {
                    if tracked {
                        slot.get().flatten()
                    } else {
                        slot.peek().flatten()
                    }
                }
            });
        source.map(|source| if tracked { source.get() } else { source.peek() })
    }
    pub(crate) fn declared_target_source(&self) -> Option<crate::MaybeSignal<Option<WidgetId>>> {
        match &self.explicit_target {
            Some(ExplicitTarget::Declared(source)) => Some(source.clone()),
            _ => None,
        }
    }
    pub(crate) fn bind_explicit_target(
        &mut self,
        source: crate::Attached<Option<crate::MaybeSignal<Option<WidgetId>>>>,
    ) {
        self.explicit_target = Some(ExplicitTarget::Bound(source));
    }
    /// Current effective target, including reactive declarations and implicit host anchoring.
    pub fn anchor_target_id(&self) -> Option<WidgetId> {
        self.effective_anchor_target()
    }
    pub(crate) fn effective_anchor_target(&self) -> Option<WidgetId> {
        if let Some(region) = self.effective_region(false) {
            return region.owner_id();
        }
        if let Some(target) = self.effective_explicit_target(false) {
            return target;
        }
        match &self.signal_anchor_target {
            Some(candidate) => anchor_is_directional(self.effective_anchor(false))
                .then(|| candidate.peek().flatten())
                .flatten(),
            None => None,
        }
    }
    /// Construct a `Popup` with the given content widget.
    ///
    /// Defaults: `anchor = PopupAnchor::below()`; no `anchor_target`
    /// (caller may attach via [`Self::anchor_target`]);
    /// `dismiss_on_outside_click = true`; `dismiss_on_escape = true`.
    ///
    /// To drive the anchor reactively (a context menu following its click
    /// point), pass a signal to [`Self::anchor`].
    ///
    /// **Value-box only.** The content is held by value and drained into the
    /// arena at this Popup's own `insert_dyn` ([`Widget::register_children`]).
    /// Unlike `crate::Dialog::new`, Popup does NOT adopt at construction: a
    /// popup is often built in an event handler with no active build session,
    /// so an eager adopt would panic. Value-boxing is inert and panic-free,
    /// and the `push_popup` → `insert_dyn_scoped` mount brackets the drain in
    /// the reactive-queue + build-arena scopes so reactive content installs
    /// its rebuild trigger on its own id.
    ///
    /// The erasure goes through `WidgetInternals::into_boxed_widget`, NOT a bare
    /// `Box::new(content)`. For a concrete `W` the two are identical
    /// (`into_boxed_widget`'s default IS `Box::new(self)`); the difference is
    /// the [`Box<dyn Widget>`](Widget) case — a caller whose content is already
    /// erased (e.g. [`crate::popup_when`]'s `Fn() -> Box<dyn Widget>` build
    /// closure). `Box::new` would re-wrap it into a `Box<Box<dyn Widget>>`
    /// whose OUTER box binds the blanket `impl Widget for Box<dyn Widget>`; the
    /// drain's `(*child).register_children` then derefs only the outer box and
    /// hits that blanket's NO-OP, silently un-registering the wrapped
    /// container's children (a mounted-but-empty popup). The blanket overrides
    /// `into_boxed_widget` to return `self` unchanged, keeping the REAL widget
    /// as the arena's concrete slot.
    pub fn new(content: impl Widget + 'static) -> Self {
        // api-h3 W: a popup's anchor probes are read before mount (detached fixtures).
        crate::widget_internals::register_widget_probes::<Self>();
        Self {
            anchor: crate::MaybeSignal::value(PopupAnchor::below()),
            signal_anchor: None,
            signal_anchor_target: None,
            explicit_target: None,
            region: None,
            signal_region: None,
            content: Some(content.into_boxed_widget()),
            content_child: None,
            dismiss_on_outside_click: true,
            outside_click_delivery: OutsideClickDelivery::Eat,
            dismiss_on_escape: true,
            on_dismiss: Rc::new(|_| {}),
            dismiss_resets: Vec::new(),
            dismissed: Rc::new(crate::LazyEvent::new()),
            autofocus: false,
            focus_role: PopupFocus::Modal,
            restore_focus_target: None,
            initial_anchor_handled: Cell::new(false),
        }
    }

    /// Set the anchor descriptor. Returns `self` for chaining.
    pub fn anchor(mut self, anchor: impl Into<crate::MaybeSignal<PopupAnchor>>) -> Self {
        self.anchor = anchor.into();
        self
    }

    /// **phase7.3-popup-arena-migration — __test-support content accessor.**
    /// Borrow the still-PENDING content value box as `&dyn Widget`. `Some`
    /// only BEFORE the drain (a constructed-but-not-yet-mounted `Popup`, the
    /// state every consumer `popup()` / `__popup_for_test()` inspects); `None`
    /// once [`Widget::register_children`] has migrated the content into the
    /// arena (the content then lives as a first-class arena node, reached via
    /// the id from [`Widget::children`], not this slot). Replaces the removed
    /// `pub content: W` typed field the consumer tests read pre-collapse.
    #[doc(hidden)]
    pub fn content(&self) -> Option<&dyn Widget> {
        self.content.as_deref()
    }

    /// **phase7.3-popup-arena-migration — typed __test-support content accessor.**
    /// Borrow the still-PENDING content value box downcast to the concrete
    /// content type `T` (via the `Widget: Any` supertrait upcast). `Some` only
    /// BEFORE the drain AND when the content's concrete type is `T` (the exact
    /// typed access the consumer tests had through the removed `pub content: W`
    /// field: `widget.popup().content_as::<Menu>()`,
    /// `content_as::<ComboboxBody<T>>()`, `content_as::<CalendarView>()`, ...).
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn content_as<T: 'static>(&self) -> Option<&T> {
        self.content
            .as_deref()
            .and_then(|w| (w as &dyn std::any::Any).downcast_ref::<T>())
    }

    /// Set the per-axis offset applied to the popup's resolved anchor
    /// origin (logical pixels). Returns `self` for chaining.
    ///
    /// A convenience over rebuilding the whole [`PopupAnchor`] just to nudge
    /// the placement: for the directional anchors (`Below` / `Above` /
    /// `Left` / `Right`) and [`PopupAnchor::WindowCenter`] this replaces the
    /// active variant's `offset` field; for [`PopupAnchor::AtPoint`] the offset
    /// is added to the explicit point. When no directional anchor has been
    /// chosen the default [`PopupAnchor::below`] receives the offset.
    pub fn offset(mut self, offset: Point) -> Self {
        let source = self.anchor.clone();
        self.anchor = crate::MaybeSignal::computed(move || source.get().with_offset(offset));
        self
    }

    /// Bind a trigger widget id whose bounds the runtime resolves at
    /// open time to position the popup (for directional anchors). For
    /// [`PopupAnchor::AtPoint`], this field is unused.
    pub fn anchor_target(
        mut self,
        target: impl Into<crate::MaybeSignal<Option<WidgetId>>>,
    ) -> Self {
        self.explicit_target = Some(ExplicitTarget::Declared(target.into()));
        self
    }

    /// Resolve a live local region through its mounted owner's frame.
    /// A vanished, foreign or singular owner dismisses this popup.
    pub fn anchor_region(mut self, region: impl Into<crate::MaybeSignal<PopupRegion>>) -> Self {
        self.region = Some(region.into());
        self
    }

    /// Configure the outside-click dismiss bit. Default `true`.
    pub fn dismiss_on_outside_click(mut self, dismiss: bool) -> Self {
        self.dismiss_on_outside_click = dismiss;
        self
    }

    /// Set the [`OutsideClickDelivery`] policy for the dismissing outside-click.
    /// Default [`OutsideClickDelivery::Eat`] (swallow). See the enum for the
    /// eat-vs-deliver trade-off.
    pub fn outside_click_delivery(mut self, delivery: OutsideClickDelivery) -> Self {
        self.outside_click_delivery = delivery;
        self
    }

    /// Ergonomic shorthand for
    /// `.outside_click_delivery(OutsideClickDelivery::ToInputs)` — the form-flow
    /// policy: the dismissing click delivers only to a text-editing control
    /// under the pointer (focusing the next field in one click) and is otherwise
    /// eaten. Used by the `Dropdown` / `Combobox` pickers.
    pub fn deliver_outside_click_to_inputs(self) -> Self {
        self.outside_click_delivery(OutsideClickDelivery::ToInputs)
    }

    /// Configure the Escape-key dismiss bit. Default `true`.
    pub fn dismiss_on_escape(mut self, dismiss: bool) -> Self {
        self.dismiss_on_escape = dismiss;
        self
    }

    /// **Declarative dismiss reset.** On EVERY
    /// dismissal path (Escape / outside-click / programmatic / anchor unmount)
    /// the runtime writes `signal := value` SYNCHRONOUSLY inside the dismiss
    /// relay before [`Popup::dismissed`] fires, so bookkeeping is coherent before
    /// the runtime's re-sweep continues (a `MenuButton`'s hot row, a
    /// `CommandPalette`'s mount slot) is declared as DATA, never as a handler.
    /// Repeatable; resets run in declaration order. This is the generalisation
    /// of an in-sweep signal write, replacing the former app dismiss closure.
    /// Owner open state and parent guards belong to [`crate::PopupWhen`].
    ///
    /// App code that only wants to OBSERVE a dismissal subscribes to
    /// [`Popup::dismissed`] (flush-delivered) or watches its bound open flag.
    pub fn reset_on_dismiss<T>(
        mut self,
        signal: impl Into<openapp_signals::SignalBinding<T>>,
        value: T,
    ) -> Self
    where
        T: Clone + std::fmt::Debug + 'static,
    {
        let signal = signal.into();
        self.dismiss_resets
            .push(Rc::new(move || signal.set(value.clone())));
        self
    }

    /// **The dismiss event.** Fires once per
    /// dismissal, on EVERY path (Escape / outside-click / programmatic via a
    /// the bound PopupWhen open Signal / anchor unmount / explicit
    /// `Runtime::dismiss_popup`), carrying the [`PopupDismissReason`] the
    /// runtime computed. Delivered at the next signal flush like every
    /// [`Event`]; the popup's own stack entry is already gone when a
    /// subscriber runs. A PopupWhen binding's open Signal is already false;
    /// consumers may observe that Signal when a reason is unnecessary.
    ///
    /// Every call returns a handle to the SAME event (lazily minted on the
    /// first call), so subscriptions never silently split. Take it BEFORE
    /// handing the popup to [`crate::Runtime::push_popup`] (the accessor is `&self`, so it composes
    /// with the builder chain); `listen` keeps the listener for the life of
    /// the current scope, `subscribe` returns a guard for an earlier end.
    pub fn dismissed(&self) -> Event<PopupDismissReason> {
        self.dismissed.get()
    }

    /// **Autofocus opt-in.** Focus the popup content's FIRST focusable
    /// descendant when the popup mounts (default off). Returns `self` for
    /// chaining.
    ///
    /// For a keyboard-first modal — a dialog with a text field, an
    /// arrow-navigable grid — so the first keystroke lands inside the popup's
    /// trapping focus scope rather than nowhere. From the next ring rebuild
    /// onward the trapping scope blurs the widget behind the popup regardless of
    /// this flag; autofocus additionally moves focus INSIDE at mount, which also
    /// closes the one-frame window (before that first post-mount rebuild) where
    /// a keystroke could otherwise fall through the non-blocking popup body to
    /// the widget behind — so prefer `autofocus` for security-sensitive modals.
    /// No-op when the content has no focusable descendant (a pointer-only picker
    /// like a drag-to-size grid).
    pub fn autofocus(mut self) -> Self {
        self.autofocus = true;
        self
    }

    /// Restore keyboard focus to this live widget when a modal popup dismisses.
    /// Without this override, the previously focused widget is restored. Accessory
    /// popups do not restore focus. A removed target is never resurrected.
    pub fn restore_focus_to<W: ?Sized>(mut self, target: crate::WidgetHandle<W>) -> Self {
        self.restore_focus_target = Some(target.id());
        self
    }

    /// **The popup's focus role** ([`PopupFocus`]; default
    /// [`PopupFocus::Modal`]). [`PopupFocus::Accessory`] declares a popup that
    /// belongs to a widget which stays in edit while it is open — a
    /// combobox's candidate list — so the focused widget keeps focus and its
    /// keystrokes. Returns `self` for chaining.
    pub fn focus_role(mut self, role: PopupFocus) -> Self {
        self.focus_role = role;
        self
    }
}

impl Renderable for Popup {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // P4.22 §3.13 AP#11 — pseudo-state-bit read at the top of the
        // paint body (canonical `button.rs:585-590` pattern). Popup is
        // a pass-through wrapper; the read here is the audit-witness
        // surface per AC #4. The wrapped content reads its own bits.
        let _bits = ctx.arena.pseudo_state_bits(ctx.widget_id());
        // Popup is a transparent surface — it does NOT paint its own
        // backdrop. The content widget paints its own backdrop (Menu/List
        // paint their item rows; CommandPalette paints its border + items).
        //
        // phase7.3-popup-arena-migration — POST-migration the content is an
        // arena node painted by the runtime overlay pass's `paint_subtree`
        // descent under its OWN id (SPEC §1b); a MOUNTED Popup has
        // `content == None` so this body is a NO-OP (the transparent
        // wrapper). The branch fires ONLY for a still-PENDING value box (a
        // direct, never-mounted pixel harness) — the local `content`
        // binding (receiver `content`, NOT `self.content`) is the pre-drain
        // fallback that the arena-sole-owner inline-paint guard does not
        // flag (SPEC §Guard).
        //
        // D9 BINDING (theme-cascade): no backdrop owned by Popup itself,
        // so no `ctx.theme.*` consumption is required at this layer.
        if let Some(content) = &self.content {
            content.paint(ctx, bounds);
        }
    }
}

impl Widget for Popup {
    fn mount(&self, _mount: &crate::MountCtx<'_>) {
        crate::widget_internals::register_widget_probes::<Self>();
    }
    fn style_properties(&self) -> Option<&crate::StyleProps> {
        None
    }

    fn handle(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        // Popup's dismissal arms (Esc / outside-click) live in the
        // per-window `Runtime::dispatch_event` BEFORE the dialog-stack
        // arm — see `runtime.rs::dispatch_event`'s popup-stack arm.
        //
        // phase7.3-popup-arena-migration — POST-migration the content is an
        // arena node that receives its own inside-click routing down the
        // dispatch walk; a MOUNTED Popup (`content == None`) ignores here.
        // The branch fires ONLY for a still-PENDING value box (a direct,
        // never-mounted use) — the pre-drain fallback.
        if let Some(content) = &self.content {
            return content.handle(ctx, event);
        }
        EventResult::Ignored
    }

    fn type_name(&self) -> &'static str {
        "Popup"
    }
    /// phase7.2-glass (pane shadow) — Popup is a transparent wrapper; the
    /// content's outward paint reach (e.g. the find bar's pane drop shadow)
    /// is the popup's reach. Without this the popup's damage rect never
    /// inflates and dismissing an overlay with a shadow leaves a stale halo
    /// on a retaining target ([`Widget::paint_overflow`]).
    ///
    /// phase7.3-popup-arena-migration — POST-migration the content is a
    /// SEPARATE arena node whose OWN `paint_overflow` inflates its OWN
    /// damage contribution (the overlay solve commits the content's rect
    /// into `self.bounds`, and `compute_damage_set` inflates it by the
    /// content's overflow). So a MOUNTED Popup (`content == None`) reports
    /// `0.0` — the transparent node adds no reach of its own. The branch
    /// fires ONLY for a still-PENDING value box (pre-drain fallback), which
    /// still forwards the inline content's reach.
    fn paint_overflow(&self) -> Insets {
        match &self.content {
            Some(content) => content.paint_overflow(),
            None => Insets::ZERO,
        }
    }

    /// Forwards [`Widget::ink_overflow`] exactly like `paint_overflow`.
    fn ink_overflow(&self) -> Insets {
        match &self.content {
            Some(content) => content.ink_overflow(),
            None => Insets::ZERO,
        }
    }
    /// Forwards [`Widget::anchor_reach`] exactly like `paint_overflow`.
    fn anchor_reach(&self) -> Insets {
        match &self.content {
            Some(content) => content.anchor_reach(),
            None => Insets::ZERO,
        }
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        // phase7.3-popup-arena-migration — report the realized content id so
        // the live arena `children()` walk reaches it: the runtime overlay
        // pass's detached-subtree solve + `paint_subtree` descent, hit-test,
        // a11y, find, and teardown all traverse this surface (SPEC §1a).
        // Pre-drain (a direct, never-mounted use) `content_child` is `None`
        // and the walk sees a leaf — the historical shape.
        if let Some(child) = &self.content_child {
            out.push(child.id());
        }
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        // phase7.3-popup-arena-migration — the retained compat DRAIN (the
        // Dialog template): hand any still-PENDING value-boxed content to the
        // `WidgetArena::insert_dyn` funnel — which recursively fires the full
        // registration sequence on it (register_children / text-model /
        // findable / own_id-sink / drop-target / drag-source / reactive-
        // trigger) — and store the minted id as a typed `Child`. This fires
        // during the Popup's OWN `insert_dyn` (the `push_popup` →
        // `insert_dyn_scoped` mount), which brackets the funnel in the
        // reactive-queue + build-arena scopes, so a reactive `Dynamic` /
        // `ForEach` / `CrossFade` content installs its rebuild trigger on its
        // OWN id — the exact mechanism the container-hosted GREEN control
        // uses, closing the direct-reactive-content severance (arch-debt
        // Entry 2). Post-drain `content == None` and this visits nothing.
        if let Some(content) = self.content.take() {
            let (id, _handle) = arena.insert_dyn(content);
            self.content_child = Some(Child::new(id));
        }
    }

    fn forget_child(&mut self, id: WidgetId) {
        // Symmetric removal lifecycle (mirrors `Dialog::forget_child`):
        // clear the realized content id when the arena drops its slot, so a
        // post-remove `children()` readback no longer emits the stale id.
        if self.content_child.map(Child::id) == Some(id) {
            self.content_child = None;
        }
    }

    /// **AccessKit accessibility-node override.** Popup is a
    /// positioning/dismissal wrapper, not an AT surface itself. The
    /// contract the wrapper ADDS is `is_modal = true` whenever either
    /// dismiss bit is set — popups that dismiss on outside-click /
    /// Escape are effectively modal from VoiceOver's focus-trap
    /// perspective. Pre-drain (never mounted) that overlay rides the
    /// content's delegated node (#COMP-1 pass-through); MOUNTED
    /// (content drained to the arena) the content publishes its own
    /// node, so the wrapper publishes a minimal `Generic` container
    /// carrying only the modal overlay (capstone B1).
    fn accessibility(&self) -> Option<crate::AccessibilityNode> {
        // Pre-drain fallback (a direct, never-mounted use — the value box is
        // still PENDING): the historical delegate-and-overlay shape.
        if let Some(content) = self.content.as_ref() {
            let mut inner = content.accessibility()?;
            if self.dismiss_on_outside_click || self.dismiss_on_escape {
                inner.state.is_modal = true;
            }
            return Some(inner);
        }
        // phase7.3-popup-arena-migration (capstone B1) — MOUNTED (drained)
        // case: the content is a separate arena node that publishes its OWN
        // AccessKit node down the arena walk, so the wrapper must NOT
        // re-delegate — but `is_modal` was a semantic the wrapper ADDED, not
        // forwarded (P4.23: popups that dismiss on outside-click / Escape are
        // effectively modal from VoiceOver's focus-trap perspective). Publish
        // a minimal container node (AxRole::Generic → accesskit
        // GenericContainer) carrying exactly that overlay; the publish walk's
        // parent links (`record_parent_links_for` + `children_of`) parent the
        // content's node beneath it. A mounted popup with BOTH dismiss bits
        // cleared contributes no semantic → stays a transparent None.
        if self.content_child.is_some() && (self.dismiss_on_outside_click || self.dismiss_on_escape)
        {
            return Some(
                crate::AccessibilityNode::new(crate::AxRole::Generic)
                    .with_state(crate::AxState::default().with_is_modal(true)),
            );
        }
        None
    }
}

impl crate::widget_internals::WidgetProbes for Popup {
    /// **Popup-overlay paint anchor read.**
    ///
    /// Returns the current value of `self.anchor: Signal<PopupAnchor>`.
    /// The runtime's overlay-paint pass calls this to resolve the
    /// popup's paint rect against the viewport.
    fn popup_anchor_for_overlay_paint(&self) -> Option<PopupAnchor> {
        Some(self.effective_anchor(true))
    }
    /// **Popup-overlay paint anchor-target read.**
    ///
    /// Returns the effective anchor target so the runtime can resolve the
    /// trigger's bounds at overlay-paint time for directional anchors.
    fn popup_anchor_region_for_overlay(&self) -> Option<PopupRegion> {
        self.effective_region(true)
    }
    fn popup_anchor_target_for_overlay_paint(&self) -> Option<WidgetId> {
        self.effective_anchor_target()
    }
}

// Popup has no `Drop` impl. All mount lifecycle state lives on the runtime's
// popup-stack entry (focus scope + prior focus), torn down by
// `Runtime::dismiss_popup`, so a per-widget `Drop` would have nothing to clean
// up — and an explicit `Drop` would forbid builders from moving fields out of
// a `Popup` by value.

// ────────────────────────────────────────────────────────────────────────
// PopupId / OverlayDismissPolicy / PopupDismissReason — public surface
// shared between `Popup` and `Runtime`. Mirrors `DialogId` /
// `OverlayDismissPolicy` / `DialogDismissReason` from P3.12.
// ────────────────────────────────────────────────────────────────────────

/// Opaque identifier for a popup widget on the per-window popup stack.
///
/// Wraps a [`WidgetId`] so the stack stores popup ROOTS, not arbitrary
/// widgets. Mirrors [`crate::DialogId`].
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct PopupId(WidgetId);

impl PopupId {
    /// Crate-internal constructor. Only [`crate::Runtime::push_popup`]
    /// mints values.
    pub(crate) fn from_widget_id(id: WidgetId) -> Self {
        Self(id)
    }

    /// Returns the underlying [`WidgetId`]. Used by trace event
    /// emitters and by test assertions.
    pub fn widget_id(self) -> WidgetId {
        self.0
    }
}

/// Reason emitted in the `popup::close` trace event when dismissing, and
/// carried by the [`Popup::dismissed`] event (the widget-internal relay
/// closure receives it too).
///
/// Mirrors [`crate::DialogDismissReason`]. Used by observability subscribers
/// (DevTools, trace streams) and by `dismissed()` subscribers that branch on
/// WHY the popup closed. Exhaustive: a new reason is a compile error in the
/// app's match.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PopupDismissReason {
    /// Escape key pressed while topmost.
    Escape,
    /// MouseDown outside this popup's bounds.
    OutsideClick,
    /// Caller / binding-driven (external code or the signal controller
    /// unmounted the popup).
    Programmatic,
    /// The popup's `anchor_target` widget was removed from the arena, so
    /// the popup was auto-dismissed by the per-frame anchor-liveness
    /// reconcile ([`crate::Runtime::reconcile_anchor_unmounted_popups`]).
    AnchorUnmounted,
    /// A modal dialog mounted and SUPERSEDED this base-content popup: a modal
    /// must occlude base content, so a popup open BEFORE the modal (e.g. a
    /// combobox left open on the base surface) is dismissed at the top of
    /// [`crate::Runtime::mount_modal`] rather than rendered above the scrim.
    /// (Emitted alongside the `dialog::supersede_popup` trace event.)
    Superseded,
    /// The popup's ROOT was removed (`Runtime::remove_widget`, a paint-time
    /// `PaintCtx::queue_drop`, or its removal with a subtree): the removal of
    /// an owned root runs its owner's one ending, so the popup is dismissed
    /// through the same funnel — the owner's resets run and `dismissed()`
    /// fires with this reason, telling "removed by the app" from "dismissed
    /// by the app" ([`Self::Programmatic`]).
    Removed,
}

impl PopupDismissReason {
    /// Trace-event-friendly string form for the `dismiss_reason`
    /// attribute on `popup::close`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Escape => "escape",
            Self::OutsideClick => "outside_click",
            Self::Programmatic => "programmatic",
            Self::AnchorUnmounted => "anchor_unmounted",
            Self::Superseded => "superseded",
            Self::Removed => "removed",
        }
    }
}

// ────────────────────────────────────────────────────────────────────────
// Tests — flip-on-overflow + anchor resolve unit tests
// ────────────────────────────────────────────────────────────────────────

/// Framework-internal point context presentation. Its body receives an activation
/// guard minted by the receiving runtime; callers cannot supply an open binding
/// or construct a directional picker through this request.
#[doc(hidden)]
#[cfg(any(test, feature = "__runtime-internal"))]
pub struct ContextPopup {
    pub(crate) point: openapp_geo::Point,
    pub(crate) restore_focus_target: Option<WidgetId>,
    pub(crate) body: Box<dyn FnOnce(Signal<bool>) -> Box<dyn Widget>>,
}
#[cfg(any(test, feature = "__runtime-internal"))]
impl ContextPopup {
    /// Capture point data and a fresh context body, without a caller-owned signal.
    #[doc(hidden)]
    pub fn new<W: Widget + 'static>(
        point: openapp_geo::Point,
        body: impl FnOnce(Signal<bool>) -> W + 'static,
    ) -> Self {
        Self {
            point,
            restore_focus_target: None,
            body: Box::new(move |guard| body(guard).into_boxed_widget()),
        }
    }

    /// Restore a context menu's keyboard focus to its live invoking surface.
    /// The shared popup dismissal path validates the target's mounted lifetime.
    #[doc(hidden)]
    pub fn restore_focus_to<W: ?Sized>(mut self, target: crate::WidgetHandle<W>) -> Self {
        self.restore_focus_target = Some(target.id());
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── P4.25 #LIFE-1 Popup no-explicit-Drop carve-out (capstone B2) ────
    //
    // GENUINE E0509 witness: `on_dismiss` is the NON-Copy pub(crate)
    // `PopupDismissHandler` (an `Rc<dyn Fn(PopupDismissReason)>`), so this
    // partial move out of `Popup` COMPILES ONLY while `Popup` has NO
    // explicit `impl Drop` — adding one turns this function into a hard
    // E0509 ("cannot move out of a type which implements the `Drop`
    // trait"). NOTE: a Copy field does NOT witness this (moving a Copy
    // field out of a Drop-implementing type copies and compiles fine),
    // which is why the old integration-test destructure of
    // `dismiss_on_outside_click` was vacuous and was replaced (see
    // `tests/seam_p4_25_popup_arena_remove_drops_stack_ref.rs`).
    //
    // Compile-time proof — the function never needs to RUN (no runtime /
    // Signal / main-thread machinery); every `cargo test -p openapp-widget`
    // build enforces it. The test below references it so it cannot rot
    // into unreferenced dead code.
    fn p4_25_partial_move_of_non_copy_field(popup: Popup) -> PopupDismissHandler {
        let Popup { on_dismiss, .. } = popup;
        on_dismiss
    }

    // SEAM-TEST-TAXONOMY: cell=D8 × L8; kind=wiring-witness; mechanism=Popup no-explicit-Drop carve-out — partial move of the NON-Copy on_dismiss field compiles (E0509 fires if an explicit `impl Drop for Popup` is ever added)
    #[test]
    fn p4_25_popup_partial_move_out_of_non_copy_field_still_compiles() {
        // The witness IS the function above having compiled; reference it
        // by value so it is live code, without constructing a Popup (which
        // needs the main-thread-pinned Signal runtime).
        let _witness: fn(Popup) -> PopupDismissHandler = p4_25_partial_move_of_non_copy_field;
    }

    fn viewport() -> Rect {
        Rect::new(0.0, 0.0, 800.0, 600.0)
    }

    /// A directional anchor resolves against the target past
    /// its armed reach, on the anchor's own axis only: `Below` drops the popup
    /// past the bottom reach (x kept), a flip to `Above` clears the top reach,
    /// `Left` / `Right` clear the side reach (y kept). The helper reads no
    /// layout direction: a mirrored (RTL) `Below` inflates top and bottom
    /// identically, whatever edge the popup's x resolves from.
    #[test]
    fn a_directional_anchor_clears_the_target_reach_on_its_own_axis() {
        let target = Rect::new(100.0, 100.0, 80.0, 28.0);
        let reach = Insets {
            top: 5.0,
            right: 6.0,
            bottom: 7.0,
            left: 8.0,
        };
        let size = Size {
            width: 120.0,
            height: 60.0,
        };
        let below = anchor_target_past_reach(PopupAnchor::below(), target, reach);
        let r = resolve_anchor(
            openapp_geo::LayoutDirection::Ltr,
            PopupAnchor::below(),
            below,
            size,
            viewport(),
        );
        assert_eq!(
            r.origin,
            Point::new(100.0, 135.0),
            "Below: past the bottom reach, x kept"
        );
        let r = resolve_anchor(
            openapp_geo::LayoutDirection::Ltr,
            PopupAnchor::above(),
            below,
            size,
            viewport(),
        );
        assert_eq!(
            r.origin,
            Point::new(100.0, 35.0),
            "Above: past the top reach, x kept"
        );
        let side = anchor_target_past_reach(PopupAnchor::right(), target, reach);
        let narrow = Size {
            width: 60.0,
            height: 40.0,
        };
        let r = resolve_anchor(
            openapp_geo::LayoutDirection::Ltr,
            PopupAnchor::right(),
            side,
            narrow,
            viewport(),
        );
        assert_eq!(
            r.origin,
            Point::new(186.0, 100.0),
            "Right: past the right reach, y kept"
        );
        let r = resolve_anchor(
            openapp_geo::LayoutDirection::Ltr,
            PopupAnchor::left(),
            side,
            narrow,
            viewport(),
        );
        assert_eq!(
            r.origin,
            Point::new(32.0, 100.0),
            "Left: past the left reach, y kept"
        );
        for anchor in [
            PopupAnchor::at_point(Point::new(3.0, 4.0)),
            PopupAnchor::window_center(),
        ] {
            assert_eq!(
                anchor_target_past_reach(anchor, target, reach),
                target,
                "{anchor:?} does not read the target: unchanged"
            );
        }
        let negative = Insets {
            top: -3.0,
            right: -3.0,
            bottom: -3.0,
            left: -3.0,
        };
        assert_eq!(
            anchor_target_past_reach(PopupAnchor::below(), target, negative),
            target,
            "a negative reach never pulls the popup onto the target"
        );
    }

    // SEAM-TEST-TAXONOMY: cell=D4 × L6; kind=mechanism-witness; mechanism=resolve_anchor Below preferred-fits returns target.bottom origin via compute_preferred_rect
    #[test]
    fn resolve_anchor_below_fits_returns_below_origin() {
        let target = Rect::new(100.0, 100.0, 50.0, 30.0);
        let popup_size = Size {
            width: 200.0,
            height: 100.0,
        };
        let r = resolve_anchor(
            openapp_geo::LayoutDirection::Ltr,
            PopupAnchor::below(),
            target,
            popup_size,
            viewport(),
        );
        assert_eq!(r.origin, Point::new(100.0, 130.0));
        assert_eq!(r.size, popup_size);
    }

    // SEAM-TEST-TAXONOMY: cell=D4 × L6; kind=mechanism-witness; mechanism=resolve_anchor Above preferred-fits returns target.top - popup_size.height origin via compute_preferred_rect
    #[test]
    fn resolve_anchor_above_fits_returns_above_origin() {
        let target = Rect::new(100.0, 200.0, 50.0, 30.0);
        let popup_size = Size {
            width: 200.0,
            height: 100.0,
        };
        let r = resolve_anchor(
            openapp_geo::LayoutDirection::Ltr,
            PopupAnchor::above(),
            target,
            popup_size,
            viewport(),
        );
        assert_eq!(r.origin, Point::new(100.0, 100.0));
    }

    // SEAM-TEST-TAXONOMY: cell=D4 × L6; kind=mechanism-witness; mechanism=resolve_anchor Below would-overflow flips to Above via flip_direction returning fitted rect
    #[test]
    fn resolve_anchor_below_overflows_flips_to_above() {
        // Target near the bottom of viewport — Below would overflow.
        let target = Rect::new(100.0, 550.0, 50.0, 30.0);
        let popup_size = Size {
            width: 200.0,
            height: 100.0,
        };
        let r = resolve_anchor(
            openapp_geo::LayoutDirection::Ltr,
            PopupAnchor::below(),
            target,
            popup_size,
            viewport(),
        );
        // Should flip to Above: origin.y = target.top - popup.height = 550 - 100 = 450.
        assert_eq!(r.origin.y, 450.0);
    }

    // SEAM-TEST-TAXONOMY: cell=D4 × L6; kind=mechanism-witness; mechanism=resolve_anchor neither-side-fits clamps via clamp_to_viewport keeping rect inside viewport
    #[test]
    fn resolve_anchor_no_side_fits_clamps_to_viewport() {
        // ARCHITECTURE.md §3.11 step 4: when neither preferred nor flipped
        // fits, resolve_anchor must pick the side with MORE space and THEN
        // clamp. Construct a case where the two sides have UNEQUAL residual
        // space so the pre-clamp selection is observable after clamping —
        // unlike a popup taller than the viewport (where both sides clamp to
        // origin.y == 0 regardless of which is selected).
        //
        // Viewport 0..600 high. Target at y=400, h=40:
        //   space below = (0+600) - (400+40) = 160
        //   space above = 400 - 0           = 400   (more space)
        // popup height 450 — BOTH directions overflow (forcing step 4):
        //   Below preferred: origin.y = 440, bottom = 890 > 600 → overflows
        //   Above flipped:   origin.y = 400 - 450 = -50 < 0     → overflows
        // Above has more space, so step 4 selects the Above candidate
        // (origin.y = -50) and clamps it into [0, 600 - 450 = 150] → 0.
        // The Below candidate (origin.y = 440) would clamp to 150 instead,
        // so asserting == 0.0 pins the "pick the side with more space"
        // selection: it FAILS (== 150.0) if the direction_space comparison
        // is inverted to pick the smaller-space side.
        let target = Rect::new(100.0, 400.0, 50.0, 40.0);
        let popup_size = Size {
            width: 200.0,
            height: 450.0,
        };
        let r = resolve_anchor(
            openapp_geo::LayoutDirection::Ltr,
            PopupAnchor::below(),
            target,
            popup_size,
            viewport(),
        );
        assert_eq!(
            r.origin.y, 0.0,
            "step 4 must select the Above candidate (more space) then clamp to 0"
        );
    }

    // SEAM-TEST-TAXONOMY: cell=D4 × L6; kind=mechanism-witness; mechanism=resolve_anchor AtPoint returns Point + popup_size without considering target_bounds
    #[test]
    fn resolve_anchor_at_point_returns_explicit_point() {
        let target = Rect::default(); // ignored
        let popup_size = Size {
            width: 100.0,
            height: 50.0,
        };
        let r = resolve_anchor(
            openapp_geo::LayoutDirection::Ltr,
            PopupAnchor::AtPoint(Point::new(300.0, 250.0)),
            target,
            popup_size,
            viewport(),
        );
        assert_eq!(r.origin, Point::new(300.0, 250.0));
    }

    // SEAM-TEST-TAXONOMY: cell=D4 × L6; kind=mechanism-witness; mechanism=resolve_anchor Right preferred-fits returns target.right origin via compute_preferred_rect
    #[test]
    fn resolve_anchor_right_returns_right_origin() {
        let target = Rect::new(100.0, 100.0, 50.0, 30.0);
        let popup_size = Size {
            width: 80.0,
            height: 100.0,
        };
        let r = resolve_anchor(
            openapp_geo::LayoutDirection::Ltr,
            PopupAnchor::right(),
            target,
            popup_size,
            viewport(),
        );
        assert_eq!(r.origin.x, 150.0);
        assert_eq!(r.origin.y, 100.0);
    }

    // SEAM-TEST-TAXONOMY: cell=D4 × L6; kind=mechanism-witness; mechanism=resolve_anchor Left preferred-fits returns target.left - popup_size.width origin via compute_preferred_rect
    #[test]
    fn resolve_anchor_left_returns_left_origin() {
        let target = Rect::new(100.0, 100.0, 50.0, 30.0);
        let popup_size = Size {
            width: 80.0,
            height: 100.0,
        };
        let r = resolve_anchor(
            openapp_geo::LayoutDirection::Ltr,
            PopupAnchor::left(),
            target,
            popup_size,
            viewport(),
        );
        assert_eq!(r.origin.x, 20.0);
        assert_eq!(r.origin.y, 100.0);
    }
}

enum ExplicitTarget {
    Declared(crate::MaybeSignal<Option<WidgetId>>),
    Bound(crate::Attached<Option<crate::MaybeSignal<Option<WidgetId>>>>),
}
mod options;
pub use options::PopupOptions;
impl Popup {
    /// Apply the same sparse options accepted by PopupWhen.
    pub fn options(mut self, options: PopupOptions) -> Self {
        options.apply_behavior(&mut self);
        if let Some(anchor) = options.anchor_override(Some(self.anchor.clone())) {
            self.anchor = anchor;
        }
        if let Some(region) = options.region {
            self.region = Some(region);
        }
        if let Some(target) = options.anchor_target {
            self.explicit_target = Some(ExplicitTarget::Declared(target));
        }
        self
    }
}
